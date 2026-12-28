// SPDX-License-Identifier: GPL-2.0-or-later
//! Auflösungen: abfragen und wechseln. Hier zählen echte Punkte, anders als überall sonst.
use crate::*;
use alloc::{format, string::String};
use nt::window::*;

/// Name eines Bildschirms, gezählt ab 0
pub fn name(at: usize) -> String {
    format!(r"\\.\DISPLAY{}", at + 1)
}
/// So oft wird gezeigt, und so viele Bit hat ein Punkt.
const RATE: u32 = 60;
const DEPTH: u32 = 32;
/// Welche Felder gelten: Farbtiefe, Breite, Höhe, Art, Bildrate
const FIELDS: u32 = 0x7c_0000;
const HAS_DEPTH: u32 = 0x4_0000;
const HAS_WIDTH: u32 = 0x8_0000;
const HAS_HEIGHT: u32 = 0x10_0000;
const HAS_RATE: u32 = 0x40_0000;
/// DISP_CHANGE_…
const FAILED: i32 = -1;
const BAD_MODE: i32 = -2;
const BAD_PARAMETER: i32 = -5;

fn state() -> [u32; MODE_WORDS] {
    let mut state = [0; MODE_WORDS];
    unsafe { NyuQueryMode(&mut state) };
    state
}
/// Alle zur Auswahl, von klein nach groß. Ohne Grafikkarte, die wir ansprechen können, nur die jetzige. Umstellen lässt sich
/// bisher nur der Hauptbildschirm.
fn modes(at: usize) -> Vec<[u32; 2]> {
    if at > 0 {
        return system::screens().get(at).map(|screen| screen.size).into_iter().collect();
    }
    let [width, height, best_width, best_height, free, ..] = state();
    let mut all = Vec::from([[width, height]]);
    if free != 0 {
        all.push([best_width, best_height]);
        all.extend(MODES);
    }
    all.sort();
    all.dedup();
    all
}

/// DEVMODE. Bei der alten Fassung sind die beiden Namen kürzer, die Zahlen dahinter rücken vor.
struct Mode {
    start: *mut u8,
    wide: bool,
}
impl Mode {
    fn name(&self) -> usize {
        if self.wide { 64 } else { 32 }
    }
    /// Stelle der Zahlen hinter dem zweiten Namen
    fn numbers(&self) -> usize {
        2 * self.name() + 40 - 2
    }
    unsafe fn get(&self, at: usize) -> u32 {
        self.start.add(at).cast::<u32>().read_unaligned()
    }
    unsafe fn set(&self, at: usize, value: u32) {
        self.start.add(at).cast::<u32>().write_unaligned(value);
    }
    unsafe fn half(&self, at: usize, value: u16) {
        self.start.add(at).cast::<u16>().write_unaligned(value);
    }
    /// Größe ohne die Felder für Drucker. So meldet es auch Windows.
    fn size(&self) -> u16 {
        self.numbers() as u16 + 22
    }
    unsafe fn fields(&self) -> u32 {
        self.get(self.name() + 8)
    }
    /// Breite, Höhe, Art und Bildrate stehen hinter der Farbtiefe.
    unsafe fn screen(&self, at: usize) -> u32 {
        self.get(self.numbers() + 2 + 4 * at)
    }
    unsafe fn fill(&self, [width, height]: [u32; 2], now: bool, left: u32) {
        self.start.write_bytes(0, self.size().into());
        if self.wide {
            give(&encode("CDD"), self.start.cast::<u16>(), 32);
        } else {
            give(b"CDD", self.start, 32);
        }
        let head = self.name();
        self.half(head, 0x401);
        self.half(head + 2, 0x401);
        self.half(head + 4, self.size());
        // Bei der jetzigen zählen auch Lage und Drehung.
        self.set(head + 8, FIELDS | if now { 0x2000_00a0 } else { 0x80 });
        if now {
            self.set(head + 12, left);
        }
        self.half(self.numbers(), if now { 96 } else { 0 });
        for (i, value) in [DEPTH, width, height, 0, RATE].into_iter().enumerate() {
            self.set(self.numbers() + 2 + 4 * i, value);
        }
    }
}

/// Welcher Bildschirm so heißt. Ohne Namen ist es der erste.
fn which(device: Option<Vec<u16>>) -> Option<usize> {
    let Some(device) = device else { return Some(0) };
    let device = String::from_utf16_lossy(&device);
    (0..system::screens().len()).find(|&at| device.eq_ignore_ascii_case(&name(at)))
}
unsafe fn wide_name(name: *const u16) -> Option<Vec<u16>> {
    (!name.is_null()).then(|| slice(name).to_vec())
}
unsafe fn short_name(name: *const u8) -> Option<Vec<u16>> {
    (!name.is_null()).then(|| wide(name))
}

unsafe fn find(device: Option<Vec<u16>>, number: u32, mode: Mode) -> i32 {
    let Some(at) = which(device).filter(|_| !mode.start.is_null()) else { return 0 };
    let now = state();
    // In echten Punkten beginnt jeder rechts neben dem vorigen.
    let screens = system::screens();
    let left = screens.iter().take(at).map(|screen| screen.size[0]).sum();
    // -1 die jetzige, -2 die gewählte
    let (size, now) = match number {
        0xffff_fffe.. if at > 0 => (screens[at].size, true),
        u32::MAX => ([now[0], now[1]], true),
        0xffff_fffe => (match now[5] {
            0 => [now[2], now[3]],
            nt::window::MODE_FOLLOW => [now[0], now[1]],
            width => [width, now[6]],
        }, true),
        _ => match modes(at).get(number as usize) {
            Some(&size) => (size, false),
            None => return 0,
        },
    };
    mode.fill(size, now, left);
    1
}
unsafe fn change(device: Option<Vec<u16>>, mode: Option<Mode>, flags: u32) -> i32 {
    const KEEP: u32 = 1;
    const TEST: u32 = 2;
    const FULLSCREEN: u32 = 4;
    let Some(at) = which(device) else { return BAD_PARAMETER };
    let kind = if flags & TEST != 0 {
        MODE_TEST
    } else if flags & KEEP != 0 {
        MODE_KEEP
    } else if flags & FULLSCREEN != 0 {
        MODE_BRIEF
    } else {
        MODE_SESSION
    };
    let Some(mode) = mode.filter(|mode| !mode.start.is_null()) else {
        // Zurück zu dem, was der Benutzer gewählt hat
        return if at > 0 || flags & TEST != 0 || NyuSetMode(0, 0, MODE_SESSION) == nt::Status::SUCCESS { 0 } else { FAILED };
    };
    let given = mode.start.add(mode.name() + 4).cast::<u16>().read_unaligned();
    if usize::from(given) < mode.numbers() + 2 + 20 {
        return BAD_MODE;
    }
    let (fields, mut now) = (mode.fields(), state());
    if at > 0 {
        [now[0], now[1]] = modes(at).first().copied().unwrap_or_default();
    }
    let wanted = |bit: u32, at: usize, now: u32| if fields & bit != 0 { mode.screen(at) } else { now };
    let size = [wanted(HAS_WIDTH, 1, now[0]), wanted(HAS_HEIGHT, 2, now[1])];
    if wanted(HAS_DEPTH, 0, DEPTH) != DEPTH || wanted(HAS_RATE, 4, RATE) != RATE || !modes(at).contains(&size) {
        return BAD_MODE;
    }
    if at > 0 {
        return 0; // Es gibt nur die eine, und die gilt schon.
    }
    if NyuSetMode(size[0], size[1], kind) == nt::Status::SUCCESS { 0 } else { FAILED }
}

#[bridge::export]
pub unsafe extern "system" fn EnumDisplaySettingsW(device: *const u16, number: u32, mode: *mut u8) -> i32 {
    find(wide_name(device), number, Mode { start: mode, wide: true })
}
#[bridge::export]
pub unsafe extern "system" fn EnumDisplaySettingsA(device: *const u8, number: u32, mode: *mut u8) -> i32 {
    find(short_name(device), number, Mode { start: mode, wide: false })
}
#[bridge::export]
pub unsafe extern "system" fn EnumDisplaySettingsExW(device: *const u16, number: u32, mode: *mut u8, _flags: u32) -> i32 {
    EnumDisplaySettingsW(device, number, mode)
}
#[bridge::export]
pub unsafe extern "system" fn EnumDisplaySettingsExA(device: *const u8, number: u32, mode: *mut u8, _flags: u32) -> i32 {
    EnumDisplaySettingsA(device, number, mode)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeDisplaySettingsW(mode: *mut u8, flags: u32) -> i32 {
    change(None, Some(Mode { start: mode, wide: true }), flags)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeDisplaySettingsA(mode: *mut u8, flags: u32) -> i32 {
    change(None, Some(Mode { start: mode, wide: false }), flags)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeDisplaySettingsExW(device: *const u16, mode: *mut u8, _window: u64, flags: u32, _parameter: u64) -> i32 {
    change(wide_name(device), Some(Mode { start: mode, wide: true }), flags)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeDisplaySettingsExA(device: *const u8, mode: *mut u8, _window: u64, flags: u32, _parameter: u64) -> i32 {
    change(short_name(device), Some(Mode { start: mode, wide: false }), flags)
}

/// DISPLAY_DEVICE: Größe, Name (32), Beschreibung (128), Zustand, Kennung (128), Schlüssel (128). Die Kennung fehlt, weil es keine Treiber
/// gibt, die sie nennen könnte.
unsafe fn device(parent: Option<Vec<u16>>, number: u32, target: *mut u8, wide: bool) -> i32 {
    let monitor = parent.is_some();
    let at = if monitor { which(parent).filter(|_| number == 0) } else { Some(number as usize).filter(|&at| at < system::screens().len()) };
    let Some(at) = at.filter(|_| !target.is_null()) else { return 0 };
    let unit = if wide { 2 } else { 1 };
    // Ältere Programme kennen nur den Anfang.
    if (target.cast::<u32>().read_unaligned() as usize) < 8 + 160 * unit {
        return 0;
    }
    let put = |text: &str, at: usize, room: usize| if wide {
        give(&encode(text), target.add(at).cast::<u16>(), room)
    } else {
        give(text.as_bytes(), target.add(at), room)
    };
    put(&if monitor { format!(r"{}\Monitor0", name(at)) } else { name(at) }, 4, 32);
    put(if monitor { "Bildschirm" } else if state()[4] != 0 { "VirtIO-Grafikkarte" } else { "Bildspeicher der Firmware" }, 4 + 32 * unit, 128);
    // Aktiv, dazu Hauptbildschirm oder angeschlossen
    target.add(4 + 160 * unit).cast::<u32>().write_unaligned(if monitor { 3 } else if at == 0 { 5 } else { 1 });
    if target.cast::<u32>().read_unaligned() as usize >= 8 + 416 * unit {
        put("", 8 + 160 * unit, 128);
        put("", 8 + 288 * unit, 128);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn EnumDisplayDevicesW(parent: *const u16, number: u32, target: *mut u8, _flags: u32) -> i32 {
    device(wide_name(parent), number, target, true)
}
#[bridge::export]
pub unsafe extern "system" fn EnumDisplayDevicesA(parent: *const u8, number: u32, target: *mut u8, _flags: u32) -> i32 {
    device(short_name(parent), number, target, false)
}
