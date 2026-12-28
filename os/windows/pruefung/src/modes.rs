// SPDX-License-Identifier: GPL-2.0-or-later
//! Auflösungen abfragen und wechseln. `modi` läuft genauso auf Windows und wechselt nichts, `wechsel` nur bei uns.
use crate::{say, wide};
use alloc::{vec, vec::Vec};
use core::ptr::{null, null_mut};
use gui::*;
use nt::window::*;

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn EnumDisplaySettingsW(device: *const u16, number: u32, mode: *mut u8) -> i32;
    fn EnumDisplaySettingsA(device: *const u8, number: u32, mode: *mut u8) -> i32;
    fn ChangeDisplaySettingsW(mode: *mut u8, flags: u32) -> i32;
    fn ChangeDisplaySettingsExW(device: *const u16, mode: *mut u8, window: u64, flags: u32, parameter: u64) -> i32;
    fn SetForegroundWindow(window: u64) -> i32;
    fn EnumDisplayDevicesW(parent: *const u16, number: u32, target: *mut u8, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn EnumDisplayMonitors(dc: u64, clip: *const [i32; 4], work: unsafe extern "system" fn(nt::Word, nt::Word, *mut [i32; 4], nt::SignedWord) -> i32, parameter: i64) -> i32;
    fn GetMonitorInfoW(monitor: u64, info: *mut u32) -> i32;
    fn MonitorFromRect(rect: *const [i32; 4], flags: u32) -> u64;
    fn MonitorFromWindow(window: u64, flags: u32) -> u64;
    fn GetSystemMetrics(index: i32) -> i32;
}
const NOW: u32 = u32::MAX;
const TEST: u32 = 2;

#[derive(Clone)]
struct Mode([u32; 55]);
impl Mode {
    unsafe fn get(number: u32) -> Option<Self> {
        let mut mode = Mode([0; 55]);
        mode.0[17] = 220;
        (EnumDisplaySettingsW(null(), number, mode.0.as_mut_ptr().cast()) != 0).then_some(mode)
    }
    fn size(&self) -> [u32; 2] {
        [self.0[43], self.0[44]]
    }
    unsafe fn with(&self, fields: u32, changes: &[(usize, u32)], flags: u32) -> i32 {
        let mut mode = self.clone();
        mode.0[18] = fields;
        changes.iter().for_each(|&(at, value)| mode.0[at] = value);
        ChangeDisplaySettingsW(mode.0.as_mut_ptr().cast(), flags)
    }
}
const SIZE: u32 = 0x18_0000;

pub fn run() {
    unsafe {
        let now = Mode::get(NOW).unwrap();
        // Größe und Zusatz, Felder, Punkte je Zoll, Farbtiefe
        assert!(now.0[16] == 0x401_0401 && now.0[17] == 188 && now.0[18] & 0x7c_0080 == 0x7c_0080 && now.0[41] >> 16 == 96 && now.0[42] == 32);
        assert!(now.0[46] >= 24 && now.size()[0] >= 640);
        let mut sizes = Vec::new();
        while let Some(mode) = Mode::get(sizes.len() as u32) {
            assert!(mode.0[17] == 188 && mode.0[18] & !0x2000_0000 == 0x7c_0080 && mode.0[41] >> 16 == 0);
            sizes.push(mode.size());
        }
        assert!(sizes.contains(&now.size()));
        assert!(Mode::get(100_000).is_none());
        let mut mode = vec![0u8; 220];
        assert!(EnumDisplaySettingsW(wide("quatsch").as_ptr(), 0, mode.as_mut_ptr()) == 0);
        assert!(EnumDisplaySettingsW(wide(r"\\.\DISPLAY1").as_ptr(), NOW, mode.as_mut_ptr()) == 1);
        // Die alte Fassung hat kürzere Namen.
        let mut short = [0xaau8; 128];
        assert!(EnumDisplaySettingsA(null(), NOW, short.as_mut_ptr()) == 1 && short[36] == 124 && short[108..112] == now.size()[0].to_le_bytes() && short[124..] == [0xaa; 4]);

        assert!(now.with(SIZE, &[], TEST) == 0 && now.with(0, &[(43, 641)], TEST) == 0);
        let last = *sizes.first().unwrap();
        assert!(now.with(SIZE, &[(43, last[0]), (44, last[1])], TEST) == 0);
        for (fields, change) in [(SIZE, (43, 641)), (SIZE, (17, 0)), (SIZE | 0x4_0000, (42, 13)), (SIZE | 0x40_0000, (46, 13)), (SIZE | 0x40_0000, (46, 0))] {
            assert!(now.with(fields, &[change], TEST) == -2, "{change:?}");
        }
        assert!(ChangeDisplaySettingsExW(wide("quatsch").as_ptr(), null_mut(), 0, TEST, 0) == -5 && ChangeDisplaySettingsW(null_mut(), TEST) == 0);

        let mut device = [0u32; 210];
        device[0] = 840;
        assert!(EnumDisplayDevicesW(null(), 0, device.as_mut_ptr().cast(), 0) == 1 && device[81] & 5 == 5);
        let name: Vec<u16> = device[1..17].iter().flat_map(|&two| [two as u16, (two >> 16) as u16]).collect();
        assert!(name[..13] == wide(r"\\.\DISPLAY1")[..]);
        assert!(EnumDisplayDevicesW(name.as_ptr(), 0, device.as_mut_ptr().cast(), 0) == 1 && EnumDisplayDevicesW(null(), 1000, device.as_mut_ptr().cast(), 0) == 0);
    }
    say!("Auflösungen gelesen");
}

struct Found {
    handle: u64,
    area: [i32; 4],
    work: [i32; 4],
    primary: bool,
    name: Vec<u16>,
}
#[bridge::callback]
unsafe extern "system" fn note(monitor: u64, _dc: u64, area: *mut [i32; 4], target: i64) -> i32 {
    let mut info = [0u32; 26];
    info[0] = 104;
    assert!(GetMonitorInfoW(monitor, info.as_mut_ptr()) == 1);
    let rect = |at: usize| core::array::from_fn(|i| info[at + i] as i32);
    let name: Vec<u16> = info[10..].iter().flat_map(|&two| [two as u16, (two >> 16) as u16]).take_while(|&unit| unit != 0).chain([0]).collect();
    assert!(rect(1) == *area);
    (*(target as *mut Vec<Found>)).push(Found { handle: monitor, area: *area, work: rect(5), primary: info[9] & 1 != 0, name });
    1
}
/// Alle Bildschirme, für Programme. Läuft genauso auf Windows und verschiebt dort nichts.
pub fn screens() {
    unsafe {
        let mut all: Vec<Found> = Vec::new();
        assert!(EnumDisplayMonitors(0, null(), note, &raw mut all as i64) == 1);
        let metric = |index: i32| GetSystemMetrics(index);
        assert!(all.len() as i32 == metric(80) && all.iter().filter(|found| found.primary).count() == 1);
        let first = all.iter().find(|found| found.primary).unwrap();
        assert!(first.area == [0, 0, metric(0), metric(1)]);
        let edge = |at: usize, most: bool| all.iter().map(|found| found.area[at]).reduce(|a, b| if most { a.max(b) } else { a.min(b) }).unwrap();
        assert!([metric(76), metric(77), metric(76) + metric(78), metric(77) + metric(79)] == [edge(0, false), edge(1, false), edge(2, true), edge(3, true)]);
        for found in &all {
            let [left, top, right, bottom] = found.area;
            assert!(found.work[0] >= left && found.work[1] >= top && found.work[2] <= right && found.work[3] <= bottom);
            // Ein Punkt ohne Fläche zählt auch.
            for spot in [[left, top, left, top], [right - 1, bottom - 1, right, bottom], [left + 10, top + 10, right - 10, bottom - 10]] {
                assert!(MonitorFromRect(&spot, 0) == found.handle);
            }
            let mut mode = Mode([0; 55]);
            mode.0[17] = 220;
            assert!(EnumDisplaySettingsW(found.name.as_ptr(), NOW, mode.0.as_mut_ptr().cast()) == 1 && mode.size()[0] >= (right - left) as u32);
            // Die Lage steht dabei, der Hauptbildschirm liegt im Nullpunkt.
            assert!((mode.0[19..21] == [0, 0]) == found.primary);
        }
        let far = [-30000, -30000, -29000, -29000];
        assert!(MonitorFromRect(&far, 0) == 0 && MonitorFromRect(&far, 1) == first.handle && all.iter().any(|found| found.handle == MonitorFromRect(&far, 2)));
        assert!(MonitorFromWindow(0, 0) == 0 && MonitorFromWindow(0, 1) == first.handle);
        // Nur die, die das Stück berühren
        let mut some: Vec<Found> = Vec::new();
        assert!(EnumDisplayMonitors(0, &far, note, &raw mut some as i64) == 1 && some.is_empty());
        say!("Bildschirme: {}", all.len());
    }
}
/// Fenster auf dem zweiten Bildschirm: Vergrößern bleibt dort. Nur bei uns.
pub fn second() {
    unsafe {
        let mut all: Vec<Found> = Vec::new();
        EnumDisplayMonitors(0, null(), note, &raw mut all as i64);
        assert!(all.len() == 2 && all[1].area == [1280, 0, 2304, 768] && all[0].work != all[0].area);
        // Beide haben eine Leiste, gleich hoch.
        assert!(all[1].work == [1280, 0, 2304, 768 - (all[0].area[3] - all[0].work[3])], "{:?}", all[1].work);
        let window = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("Zweiter").as_ptr(), 0x10cf_0000, 1400, 100, 500, 300, 0, 0, 0, 0);
        assert!(MonitorFromWindow(window, 0) == all[1].handle);
        let frame = || {
            let mut frame = grafik::Rect::default();
            GetWindowRect(window, &mut frame);
            [frame.left, frame.top, frame.right, frame.bottom]
        };
        let old = frame();
        ShowWindow(window, 3);
        assert!(frame() == all[1].work, "{:?}", frame());
        ShowWindow(window, 9);
        assert!(frame() == old, "{:?}", frame());
        // Umstellen geht dort noch nicht, das sagt es ehrlich.
        let mut mode = Mode([0; 55]);
        mode.0[17] = 220;
        assert!(EnumDisplaySettingsW(all[1].name.as_ptr(), NOW, mode.0.as_mut_ptr().cast()) == 1 && mode.size() == [1024, 768] && mode.0[19..21] == [1280, 0]);
        let change = |mode: &mut Mode| ChangeDisplaySettingsExW(all[1].name.as_ptr(), mode.0.as_mut_ptr().cast(), 0, 0, 0);
        assert!(change(&mut mode) == 0);
        mode.0[43] = 800;
        assert!(change(&mut mode) == -2);
        // In den Einstellungen dagegen schon, mit eigenem Grafiktreiber: ausprobieren, zurücknehmen, behalten
        if state()[4] == 0 {
            SetForegroundWindow(window);
            assert!([MODE_BRIEF, MODE_KEEP].iter().all(|&kind| NyuSetMode(1280, 720, kind | 1 << MODE_OUTPUT) != nt::Status::SUCCESS));
            assert!(NyuSetMode(SIDE_LEFT, 1, MODE_PLACE) != nt::Status::SUCCESS);
            DestroyWindow(window);
            return say!("Zweiter Bildschirm geprüft");
        }
        SetForegroundWindow(window);
        let size = || {
            let mut list = [[0; SCREEN_WORDS]; MOST_SCREENS];
            NyuQueryScreens(&mut list);
            [list[1][8], list[1][9]]
        };
        let set = |width: u32, height: u32, kind: u32| assert!(NyuSetMode(width, height, kind | 1 << MODE_OUTPUT) == nt::Status::SUCCESS, "{width} {height} {kind}");
        let other = mode_other(1);
        assert!(state()[other..other + 5] == [1024, 768, 0, 0, SIDE_RIGHT]);
        set(1280, 720, MODE_BRIEF);
        assert!(size() == [1280, 720] && state()[..2] == [1280, 800] && state()[other + 2..other + 4] == [0, 0]);
        set(0, 0, MODE_BRIEF);
        assert!(size() == [1024, 768]);
        set(1600, 900, MODE_KEEP);
        assert!(size() == [1600, 900] && state()[other + 2..other + 4] == [1600, 900]);
        set(0, 0, MODE_KEEP);
        assert!(size() == [1024, 768]);
        for (side, area) in [(SIDE_LEFT, [-1024, 0, 0, 768]), (SIDE_ABOVE, [0, -768, 1024, 0]), (SIDE_BELOW, [0, 800, 1024, 1568]),
            // Frei verschoben, einmal nach unten und einmal nach links
            (SIDE_RIGHT | 333 << 16, [1280, 333, 2304, 1101]), (SIDE_ABOVE | (-200i32 as u32) << 16, [-200, -768, 824, 0]), (SIDE_RIGHT, [1280, 0, 2304, 768])] {
            assert!(NyuSetMode(side, 1, MODE_PLACE) == nt::Status::SUCCESS && state()[other + 4] == side);
            let mut now: Vec<Found> = Vec::new();
            EnumDisplayMonitors(0, null(), note, &raw mut now as i64);
            assert!(now[1].area == area && [GetSystemMetrics(76), GetSystemMetrics(77)] == [area[0].min(0), area[1].min(0)], "{side}: {:?}", now[1].area);
            // Das Fenster geht mit.
            assert!(MonitorFromWindow(window, 0) == now[1].handle, "{side}: {:?}", frame());
        }
        DestroyWindow(window);
    }
    say!("Zweiter Bildschirm geprüft");
}

unsafe fn state() -> [u32; MODE_WORDS] {
    let mut state = [0; MODE_WORDS];
    assert!(NyuQueryMode(&mut state) == nt::Status::SUCCESS);
    state
}
/// Wechselt durch alle Auflösungen. Fenster bleiben dabei ganz auf dem Bildschirm und behalten, was auf ihnen steht.
pub fn change() {
    unsafe {
        // Umstellen darf nur das Programm im Vordergrund.
        let window = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("Modi").as_ptr(), 0x10cf_0000, 300, 200, 600, 400, 0, 0, 0, 0);
        SetForegroundWindow(window);
        let start = state();
        assert!(start[4] == 1, "keine Grafikkarte");
        let mode = Mode::get(NOW).unwrap();
        for size in [[1024u32, 768], [1920, 1080], [800, 600], [3840, 2160], [1280, 800]] {
            assert!(mode.with(SIZE, &[(43, size[0]), (44, size[1])], 0) == 0, "{size:?}");
            let now = state();
            assert!(now[..2] == size && now[5..7] == [0, 0] && Mode::get(NOW).unwrap().size() == size);
        }
        // Merken, zurück
        assert!(mode.with(SIZE, &[(43, 1680), (44, 1050)], 1) == 0 && state()[5..7] == [1680, 1050]);
        assert!(mode.with(SIZE, &[(43, 1024), (44, 768)], 0) == 0 && state()[..2] == [1024, 768]);
        assert!(ChangeDisplaySettingsW(null_mut(), 0) == 0 && state()[..2] == [1680, 1050]);
        assert!(NyuSetMode(0, 0, MODE_KEEP) == nt::Status::SUCCESS && state()[..2] == start[2..4]);
        // Nur für dieses Programm: Nach seinem Ende gilt wieder die alte.
        assert!(mode.with(SIZE, &[(43, 1024), (44, 768)], 4) == 0 && state()[..2] == [1024, 768]);
    }
    say!("Auflösung gewechselt");
}
