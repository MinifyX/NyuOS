// SPDX-License-Identifier: GPL-2.0-or-later
//! Tasten in Zeichen umrechnen und zurück
use crate::*;
use nt::{keyboard::{alone, character, combine, number, scan, Layout, Shift, LAYOUTS}, shortcut::{ALT, CONTROL, HOTKEY_GONE, HOTKEY_ONCE, SHIFT, START}};

/// Was der Kernel gerade für die Tastatur benutzt
pub fn current() -> &'static Layout {
    Layout::find(system::desktop()[nt::window::INFO_WORDS - 1]).unwrap_or(&LAYOUTS[0])
}
pub fn handle(layout: &Layout) -> u64 {
    layout.hkl().into()
}
/// `None`: kein Layout von uns, dann gilt das aktuelle.
fn known(handle: u64) -> &'static Layout {
    LAYOUTS.iter().find(|layout| self::handle(layout) == handle).unwrap_or_else(|| current())
}
#[bridge::export]
pub extern "system" fn GetKeyboardLayout(_thread: u32) -> u64 {
    handle(current())
}
#[bridge::export]
pub unsafe extern "system" fn GetKeyboardLayoutList(size: i32, list: *mut nt::Word) -> i32 {
    if size > 0 && !list.is_null() {
        list.write(handle(current()) as nt::Word);
    }
    1
}
/// Umstellen darf ein Programm es nicht, das gälte sonst für alle.
#[bridge::export]
pub extern "system" fn ActivateKeyboardLayout(_layout: u64, _flags: u32) -> u64 {
    handle(current())
}
/// 0: Taste zu einer Nummer, 1 und 3: Nummer zu einer Taste, 2: Zeichen, 4: wie 0 mit 0xe0
#[bridge::export]
pub extern "system" fn MapVirtualKeyW(code: u32, kind: u32) -> u32 {
    MapVirtualKeyExW(code, kind, 0)
}
#[bridge::export]
pub extern "system" fn MapVirtualKeyExW(code: u32, kind: u32, layout: u64) -> u32 {
    let layout = known(layout);
    match kind {
        0 | 4 => scan(layout, code as u8).map_or(0, |(scan, extended)| {
            u32::from(scan) | if extended && kind == 4 { 0xe000 } else { 0 }
        }),
        1 | 3 => number(layout, code as u8, code >> 8 == 0xe0).unwrap_or(0).into(),
        2 => match scan(layout, code as u8).and_then(|(scan, extended)| character(layout, scan, extended, Shift::default())) {
            Some('\n') => 13,
            // Das oberste Bit heißt Tottaste.
            Some(c) => alone(c).map_or_else(|| c.to_uppercase().next().unwrap_or(c).into(), |c| 0x8000_0000 | u32::from(c)),
            None => 0,
        },
        _ => 0,
    }
}
#[bridge::export]
pub extern "system" fn MapVirtualKeyA(code: u32, kind: u32) -> u32 {
    MapVirtualKeyW(code, kind)
}
#[bridge::export]
pub extern "system" fn MapVirtualKeyExA(code: u32, kind: u32, layout: u64) -> u32 {
    MapVirtualKeyExW(code, kind, layout)
}
/// Nummer der Taste, darüber die Umschalttasten: 1 Umschalt, 2 Strg, 4 Alt
#[bridge::export]
pub extern "system" fn VkKeyScanW(c: u16) -> i16 {
    VkKeyScanExW(c, 0)
}
#[bridge::export]
pub extern "system" fn VkKeyScanExW(c: u16, layout: u64) -> i16 {
    let layout = known(layout);
    let wanted = if c == 13 { Some('\n') } else { char::from_u32(c.into()) };
    for (bits, shift, alt_gr) in [(0, false, false), (1, true, false), (6, false, true)] {
        let found = (1..=0x58).find(|&scan| character(layout, scan, false, Shift { shift, caps: false, alt_gr }).map(|c| alone(c).unwrap_or(c)) == wanted);
        if let Some(number) = found.and_then(|scan| number(layout, scan, false)) {
            return bits << 8 | i16::from(number);
        }
    }
    -1
}
#[bridge::export]
pub extern "system" fn VkKeyScanA(c: u8) -> i16 {
    if c < 128 { VkKeyScanW(c.into()) } else { -1 }
}
#[bridge::export]
pub extern "system" fn VkKeyScanExA(c: u8, layout: u64) -> i16 {
    if c < 128 { VkKeyScanExW(c.into(), layout) } else { -1 }
}

/// Was die Taste mit diesen gedrückten Tasten schreibt
unsafe fn typed(code: u32, scan_code: u32, keys: *const u8, layout: u64) -> Option<char> {
    let layout = known(layout);
    let down = |key: usize| !keys.is_null() && keys.add(key).read() & 0x80 != 0;
    let (control, alt) = (down(0x11), down(0x12));
    if scan_code & 0x8000 != 0 {
        return None; // losgelassen
    }
    if control && !alt {
        return u8::try_from(code).ok().filter(u8::is_ascii_uppercase).map(|code| char::from(code - b'A' + 1));
    }
    let (scan, extended) = scan(layout, code as u8)?;
    let caps = !keys.is_null() && keys.add(0x14).read() & 1 != 0;
    match character(layout, scan, extended, Shift { shift: down(0x10), caps, alt_gr: control && alt })? {
        '\n' => Some('\r'),
        c => Some(c),
    }
}
#[bridge::export]
pub unsafe extern "system" fn ToUnicodeEx(code: u32, scan: u32, keys: *const u8, buffer: *mut u16, size: i32,
    flags: u32, layout: u64) -> i32 {
    let Some(c) = typed(code, scan, keys, layout) else { return 0 };
    // Mit diesem Bit darf die Frage nichts verändern.
    let keep = flags & 4 != 0;
    let waiting = {
        let mut state = state();
        let dead = &mut state.queue().dead;
        let waiting = if keep { *dead } else { dead.take() };
        if waiting.is_none() && alone(c).is_some() && !keep {
            *dead = Some(c);
        }
        waiting
    };
    let single = alone(c).unwrap_or(c);
    let text = match waiting {
        None => [Some(single), None],
        Some(dead) => match combine(dead, c) {
            Some(both) => [Some(both), None],
            None => [alone(dead), Some(single)],
        },
    };
    let units: Vec<u16> = utf16(text.into_iter().flatten()).collect();
    if size < units.len() as i32 {
        return 0;
    }
    core::ptr::copy_nonoverlapping(units.as_ptr(), buffer, units.len());
    if size > units.len() as i32 {
        buffer.add(units.len()).write(0);
    }
    if waiting.is_none() && alone(c).is_some() { -1 } else { units.len() as i32 }
}
#[bridge::export]
pub unsafe extern "system" fn ToUnicode(code: u32, scan: u32, keys: *const u8, buffer: *mut u16, size: i32, flags: u32)
    -> i32 {
    ToUnicodeEx(code, scan, keys, buffer, size, flags, 0)
}
/// Höchstens zwei Bytes passen hinein, längere Zeichen gibt es hier nicht.
#[bridge::export]
pub unsafe extern "system" fn ToAsciiEx(code: u32, scan: u32, keys: *const u8, buffer: *mut u8, _flags: u32,
    layout: u64) -> i32 {
    let Some(c) = typed(code, scan, keys, layout).map(|c| alone(c).unwrap_or(c)).filter(|c| c.len_utf8() <= 2) else { return 0 };
    let mut bytes = [0; 4];
    let bytes = c.encode_utf8(&mut bytes);
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    bytes.len() as i32
}
#[bridge::export]
pub unsafe extern "system" fn ToAscii(code: u32, scan: u32, keys: *const u8, buffer: *mut u8, flags: u32) -> i32 {
    ToAsciiEx(code, scan, keys, buffer, flags, 0)
}
/// Ändert nur, was dieser Thread über die Tasten denkt.
#[bridge::export]
pub unsafe extern "system" fn SetKeyboardState(keys: *const u8) -> i32 {
    let bits = |bit: u8| core::array::from_fn(|word| {
        (0..64).fold(0u64, |all, i| all | u64::from(keys.add(64 * word + i).read() & bit != 0) << i)
    });
    let (down, toggled) = (bits(0x80), bits(1));
    let mut state = state();
    let queue = state.queue();
    (queue.keys, queue.toggled) = (down, toggled);
    1
}
fn name(details: i32) -> Vec<u16> {
    let layout = current();
    let (scan, extended) = ((details >> 16) as u8, details >> 24 & 1 != 0);
    let fixed = match number(layout, scan, extended).unwrap_or(0) {
        0x08 => "Rücktaste", 0x09 => "Tab", 0x0d => "Eingabe", 0x10 => "Umschalt", 0x11 => "Strg", 0x12 => "Alt",
        0x14 => "Feststelltaste", 0x1b => "Esc", 0x20 => "Leertaste", 0x21 => "Bild auf", 0x22 => "Bild ab",
        0x23 => "Ende", 0x24 => "Pos 1", 0x25 => "Links", 0x26 => "Auf", 0x27 => "Rechts", 0x28 => "Ab",
        0x2d => "Einfg", 0x2e => "Entf", 0x90 => "Num", 0x91 => "Rollen",
        key @ 0x70..=0x7b => return encode(&alloc::format!("F{}", key - 0x6f)),
        _ => "",
    };
    if !fixed.is_empty() {
        return encode(fixed);
    }
    let c = character(layout, scan, extended, Shift::default()).map_or(' ', |c| alone(c).unwrap_or(c));
    let upper = if c == 'ß' { c } else { c.to_uppercase().next().unwrap_or(c) };
    utf16(core::iter::once(upper)).collect()
}
#[bridge::export]
pub unsafe extern "system" fn GetKeyNameTextW(details: i32, buffer: *mut u16, size: i32) -> i32 {
    give(&name(details), buffer, size.max(0) as usize) as i32
}
#[bridge::export]
pub unsafe extern "system" fn GetKeyNameTextA(details: i32, buffer: *mut u8, size: i32) -> i32 {
    give(&narrow(&name(details)), buffer, size.max(0) as usize) as i32
}

/// Tasten, die das Programm auch hört, wenn ein anderes vorn ist. Die Nachricht `WM_HOTKEY` schickt der Kernel.
#[bridge::export]
pub extern "system" fn RegisterHotKey(window: u64, id: i32, modifiers: u32, code: u32) -> i32 {
    const NO_REPEAT: u32 = 0x4000;
    if modifiers & !(NO_REPEAT | 0xf) != 0 {
        return fail(1004); // ERROR_INVALID_FLAGS
    }
    if code > 0xff {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // Alt und die Starttaste zählen bei uns andersherum.
    let held = [(1, ALT), (2, CONTROL), (4, SHIFT), (8, START)].into_iter().filter(|bit| modifiers & bit.0 != 0).fold(0, |all, bit| all | bit.1);
    let once = if modifiers & NO_REPEAT != 0 { HOTKEY_ONCE } else { 0 };
    hot_key(window, id, u32::from(held) << 8 | code | once)
}
#[bridge::export]
pub extern "system" fn UnregisterHotKey(window: u64, id: i32) -> i32 {
    hot_key(window, id, HOTKEY_GONE)
}
fn hot_key(window: u64, id: i32, keys: u32) -> i32 {
    if window != 0 {
        match state().windows.get(&window).map(|one| one.thread) {
            None => return fail(ERROR_INVALID_WINDOW),
            Some(owner) if owner != thread() => return fail(1408), // ERROR_WINDOW_OF_OTHER_THREAD
            _ => {}
        }
    }
    match unsafe { NyuHotKey((window >> 4) as u32, id as u32, keys) } {
        Status::OBJECT_NAME_COLLISION => fail(1409), // ERROR_HOTKEY_ALREADY_REGISTERED
        Status::NOT_FOUND => fail(1419),             // ERROR_HOTKEY_NOT_REGISTERED
        status => done(status),
    }
}
