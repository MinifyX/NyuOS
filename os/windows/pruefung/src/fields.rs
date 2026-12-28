// SPDX-License-Identifier: GPL-2.0-or-later
//! Kalender, Datumsfeld, IP-Adresse, Tastenkürzel und Assistent
use crate::api::{notice, word_at, GetMessageW, DispatchMessageW, TranslateMessage, HEAD};
use crate::{wide, LoadLibraryA};
use alloc::{format, string::String, vec, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use grafik::Rect;
use gui::{template::*, *};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn UpdateWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn InitCommonControlsEx(wanted: *const [u32; 2]) -> i32;
    fn PropertySheetW(head: *const Head) -> i64;
}
type Time = [u16; 8];

/// Meldungen: Absender und Art, bei WM_COMMAND die Art aus dem oberen Teil
static SEEN: Mutex<Vec<(u64, i32)>> = Mutex::new(Vec::new());
#[bridge::callback]
unsafe extern "system" fn outer(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x4e => {
            let (from, code) = notice(second);
            // Der 24. und 25. sind fett.
            if code == -747 {
                let states = word_at(second, if HEAD == 24 { 48 } else { 32 }) as *mut u32;
                states.add(1).write(3 << 23);
            }
            // DTN_USERSTRING: „morgen“ versteht das Programm, „nie“ ist kein Datum.
            if code == -745 {
                let at = |bytes: usize| (second as *mut u8).add(bytes);
                match String::from_utf16_lossy(&utf16_at(word_at(second, HEAD) as *const u16)).as_str() {
                    "morgen" => at(HEAD + size_of::<nt::Word>()).cast::<Time>().write(date(2026, 12, 24)),
                    _ => at(HEAD + size_of::<nt::Word>() + 16).cast::<u32>().write(1),
                }
            }
            SEEN.lock().push((from, code));
            0
        }
        0x111 => {
            SEEN.lock().push((second as u64, (first >> 16) as i32));
            0
        }
        _ => DefWindowProcW(handle, message, first, second),
    }
}
unsafe fn utf16_at(mut text: *const u16) -> Vec<u16> {
    let mut all = Vec::new();
    while *text != 0 {
        all.push(*text);
        text = text.add(1);
    }
    all
}
fn seen() -> Vec<(u64, i32)> {
    core::mem::take(&mut SEEN.lock())
}
unsafe fn window(title: &str, width: i32, height: i32) -> u64 {
    assert!(LoadLibraryA(c"comctl32.dll".as_ptr().cast()) != 0);
    // Datum, Internet und Tastenkürzel gibt es, eine Schrift für eigene Programme nicht.
    assert!(InitCommonControlsEx(&[8, 0x940]) != 0 && InitCommonControlsEx(&[8, 0x2000]) == 0);
    let name = wide("PruefungFelder");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: outer, class_extra: 0, window_extra: 0, instance: 0, icon: 0,
        cursor: LoadCursorW(0, 32512 as *const u16) as nt::Word, background: 16, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
    CreateWindowExW(0, name.as_ptr(), wide(title).as_ptr(), 0x00cf_0000, 40, 20, width, height, 0, 0, 0, 0)
}
unsafe fn child(parent: u64, class: &str, style: u32, [x, y, width, height]: [i32; 4]) -> u64 {
    let handle = CreateWindowExW(0, wide(class).as_ptr(), core::ptr::null(), 0x5001_0000 | style, x, y, width, height, parent, 7, 0, 0);
    assert!(handle != 0, "{class}");
    handle
}
fn date(year: u16, month: u16, day: u16) -> Time {
    [year, month, 0, day, 0, 0, 0, 0]
}
fn text(handle: u64) -> String {
    String::from_utf16_lossy(&unsafe { window_text(handle) })
}
unsafe fn click(handle: u64, x: i32, y: i32, keys: u64) {
    let place = i64::from(y) << 16 | i64::from(x);
    SendMessageW(handle, 0x201, 1 | keys, place);
    SendMessageW(handle, 0x202, keys, place);
}
unsafe fn press(handle: u64, keys: &[u64]) {
    for &key in keys {
        SendMessageW(handle, 0x100, key, 0);
    }
}
unsafe fn letters(handle: u64, text: &str) {
    for c in text.chars() {
        SendMessageW(handle, 0x102, c as u64, 0);
    }
}

pub unsafe fn run() {
    let outside = window("Felder", 700, 500);
    calendar(outside);
    several(outside);
    months(outside);
    years(outside);
    picker(outside);
    parse(outside);
    popup(outside);
    address(outside);
    shortcut(outside);
    DestroyWindow(outside);
    wizard();
    modeless();
}
unsafe fn chosen(calendar: u64) -> (u16, u16, u16, u16) {
    let mut time = [0; 8];
    assert!(SendMessageW(calendar, 0x1001, 0, &raw mut time as i64) == 1);
    (time[0], time[1], time[3], time[2])
}
/// MCM_HITTEST an einer Stelle: Teil und Datum
unsafe fn hit(calendar: u64, x: i32, y: i32) -> (u32, u16, u16) {
    let mut info = [0i32; 16];
    (info[0], info[1], info[2]) = (64, x, y);
    let part = SendMessageW(calendar, 0x100e, 0, info.as_mut_ptr() as i64) as u32;
    let time = (&raw const info[4]).cast::<Time>().read();
    (part, time[1], time[3])
}
/// Mitte des Kästchens mit diesem Tag
unsafe fn place_of(calendar: u64, month: u16, day: u16) -> (i32, i32) {
    let area = size(calendar);
    (0..area.bottom).step_by(7).flat_map(|y| (0..area.right).step_by(8).map(move |x| (x, y)))
        .find(|&(x, y)| matches!(hit(calendar, x, y), (part, m, d) if part & 0xffff == 1 && part & 0xf0000 == 0x20000 && (m, d) == (month, day)))
        .expect("Tag nicht zu sehen")
}
unsafe fn calendar(outside: u64) {
    let calendar = child(outside, "SysMonthCal32", 4, [0, 0, 300, 290]);
    let mut least = Rect::default();
    assert!(SendMessageW(calendar, 0x1009, 0, &raw mut least as i64) == 1 && least.width() == 289 && least.height() > 200);
    assert!(SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 23) as *const _ as i64) == 1);
    assert!(chosen(calendar) == (2026, 12, 23, 3)); // ein Mittwoch
    for wrong in [date(2026, 2, 29), date(2026, 13, 1), date(1600, 1, 1), date(0, 0, 0)] {
        assert!(SendMessageW(calendar, 0x1002, 0, &wrong as *const _ as i64) == 0);
    }
    assert!(chosen(calendar) == (2026, 12, 23, 3) && seen().iter().all(|event| event.1 == -7 || event.1 == -8));
    // Klick auf einen Tag, dann auf einen aus dem nächsten Monat
    let (x, y) = place_of(calendar, 12, 11);
    click(calendar, x, y, 0);
    let events: Vec<i32> = seen().iter().map(|event| event.1).filter(|code| *code < -100).collect();
    assert!(chosen(calendar) == (2026, 12, 11, 5) && events == [-749, -746], "{events:?}");
    let (x, y) = place_of(calendar, 1, 2);
    click(calendar, x, y, 0);
    assert!(chosen(calendar) == (2027, 1, 2, 6));
    // Zurückblättern lässt die Auswahl, wo sie ist.
    let back = (0..60).find(|&x| hit(calendar, x, 24).0 == 0x201_0003).unwrap();
    click(calendar, back, 24, 0);
    assert!(chosen(calendar) == (2027, 1, 2, 6));
    place_of(calendar, 12, 1);
    // Tasten: ein Monat weiter, vom 31. auf den letzten im Februar, dann im Schaltjahr
    SendMessageW(calendar, 0x1002, 0, &date(2027, 1, 31) as *const _ as i64);
    press(calendar, &[0x22]);
    assert!(chosen(calendar) == (2027, 2, 28, 0));
    press(calendar, &[0x27, 0x26, 0x24]);
    assert!(chosen(calendar) == (2027, 2, 1, 1));
    SendMessageW(calendar, 0x1002, 0, &date(2028, 2, 1) as *const _ as i64);
    press(calendar, &[0x23]);
    assert!(chosen(calendar) == (2028, 2, 29, 2));
    // Grenzen
    let range = [date(2026, 12, 10), date(2026, 12, 20)];
    assert!(SendMessageW(calendar, 0x1012, 3, range.as_ptr() as i64) == 1 && chosen(calendar).2 == 20);
    press(calendar, &[0x28, 0x22]);
    assert!(chosen(calendar).2 == 20 && SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 9) as *const _ as i64) == 0);
    let (x, y) = place_of(calendar, 12, 9);
    click(calendar, x, y, 0);
    assert!(chosen(calendar).2 == 20);
    let mut given = [[0u16; 8]; 2];
    assert!(SendMessageW(calendar, 0x1011, 0, given.as_mut_ptr() as i64) == 3 && given[1][3] == 20);
    assert!(SendMessageW(calendar, 0x1012, 3, [range[1], range[0]].as_ptr() as i64) == 0);
    // Die übliche Woche der Region, und eine ab Sonntag
    assert!(SendMessageW(calendar, 0x1010, 0, 0) == 0);
    assert!(SendMessageW(calendar, 0x100f, 0, 6) == 0 && SendMessageW(calendar, 0x1010, 0, 0) == 0x1_0006);
    let first = (0..300).map(|x| hit(calendar, x, 60)).find(|hit| hit.0 == 0x2_0002).unwrap();
    assert!((first.1, first.2) == (11, 29));
    DestroyWindow(calendar);
}
unsafe fn several(outside: u64) {
    let calendar = child(outside, "SysMonthCal32", 3, [0, 0, 300, 290]);
    seen();
    let range = [date(2026, 12, 5), date(2026, 12, 7)];
    assert!(SendMessageW(calendar, 0x1006, 0, range.as_ptr() as i64) == 1 && seen().contains(&(calendar, -747)));
    // Höchstens sieben Tage, wenn das Programm nichts anderes sagt
    assert!(SendMessageW(calendar, 0x1006, 0, [range[0], date(2026, 12, 12)].as_ptr() as i64) == 0);
    let (x, y) = place_of(calendar, 12, 8);
    click(calendar, x, y, 0);
    let (x, y) = place_of(calendar, 12, 30);
    click(calendar, x, y, 4);
    let mut now = [[0u16; 8]; 2];
    assert!(SendMessageW(calendar, 0x1005, 0, now.as_mut_ptr() as i64) == 1 && (now[0][3], now[1][3]) == (8, 14));
    let mut single = [0u16; 8];
    assert!(SendMessageW(calendar, 0x1001, 0, &raw mut single as i64) == 0);
    DestroyWindow(calendar);
}
/// Mehrere Monate nebeneinander
unsafe fn months(outside: u64) {
    let calendar = child(outside, "SysMonthCal32", 1, [0, 0, 500, 290]);
    let (mut now, mut around) = ([[0u16; 8]; 2], Rect { left: 5, top: 7, right: 505, bottom: 900 });
    SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 23) as *const _ as i64);
    // Zu schmal für zwei, die passen erst in 504.
    assert!(SendMessageW(calendar, 0x1017, 0, 0) == 1);
    assert!(SendMessageW(calendar, 0x101d, 0, &raw mut around as i64) == 1 && around.width() == 253 && around.left == 5 && around.height() > 700);
    seen();
    SetWindowPos(calendar, 0, 0, 0, 504, 290, 0x16);
    assert!(SendMessageW(calendar, 0x1017, 0, 0) == 2 && seen().contains(&(calendar, -747)));
    let range = |all: u64, now: &mut [Time; 2]| {
        let count = SendMessageW(calendar, 0x1007, all, now.as_mut_ptr() as i64);
        (count, (now[0][1], now[0][3]), (now[1][1], now[1][3]))
    };
    // Die Tage davor stehen nur im ersten Monat, die danach nur im letzten.
    assert!(range(0, &mut now) == (2, (12, 1), (1, 31)), "{now:?}");
    assert!(range(1, &mut now) == (4, (11, 30), (2, 7)), "{now:?}");
    let (x, y) = place_of(calendar, 1, 31);
    assert!(x > 252);
    click(calendar, x, y, 0);
    assert!(chosen(calendar) == (2027, 1, 31, 0) && range(0, &mut now).1 == (12, 1));
    let day = |x: i32, y: i32| hit(calendar, x, y).0;
    let beside: Vec<u32> = (0..504).step_by(8).flat_map(|x| (60..230).step_by(9).map(move |y| (x, y))).filter(|&(x, _)| x < 252)
        .map(|(x, y)| day(x, y)).collect();
    assert!(beside.contains(&0x202_0001) && !beside.contains(&0x102_0001));
    // Blättern um beide, mit MCM_SETMONTHDELTA nur um einen
    let forward = (440..504).find(|&x| day(x, 24) == 0x101_0003).unwrap();
    click(calendar, forward, 24, 0);
    assert!(range(0, &mut now).1 == (2, 1));
    SendMessageW(calendar, 0x1014, 1, 0);
    click(calendar, forward, 24, 0);
    assert!(range(0, &mut now).1 == (3, 1));
    let states = [0u32; 4];
    SetWindowLongPtrW(calendar, -16, i64::from(style(calendar) | 1));
    assert!(SendMessageW(calendar, 0x1008, 4, states.as_ptr() as i64) == 1 && SendMessageW(calendar, 0x1008, 3, states.as_ptr() as i64) == 0);
    // Ganz am Ende bleibt der letzte Monat rechts.
    SendMessageW(calendar, 0x1002, 0, &date(9999, 12, 31) as *const _ as i64);
    assert!(range(0, &mut now) == (2, (11, 1), (12, 31)));
    UpdateWindow(calendar);
    SetWindowPos(calendar, 0, 0, 0, 30000, 30000, 0x16);
    assert!(SendMessageW(calendar, 0x1017, 0, 0) == 12);
    SetWindowPos(calendar, 0, 0, 0, 3, 3, 0x16);
    assert!(SendMessageW(calendar, 0x1017, 0, 0) == 1);
    DestroyWindow(calendar);
}
/// Vom Monat hinauf bis zu den Jahrzehnten und zurück
unsafe fn years(outside: u64) {
    let calendar = child(outside, "SysMonthCal32", 0, [0, 0, 260, 290]);
    SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 23) as *const _ as i64);
    let view = || SendMessageW(calendar, 0x1016, 0, 0);
    let changes = || seen().iter().filter(|event| event.1 == -750).count();
    // MCGRIDINFO: Stelle und Beschriftung eines Kästchens
    let grid = |part: u32, row: i32, column: i32| {
        let mut name = [0u16; 40];
        let mut info = [0u32; 24];
        let (size, name_at) = if HEAD == 24 { (96, 20) } else { (84, 19) };
        (info[0], info[1], info[2], info[4], info[5]) = (size, part, 6, row as u32, column as u32);
        info.as_mut_ptr().add(name_at).cast::<*mut u16>().write_unaligned(name.as_mut_ptr());
        info[name_at + size_of::<nt::Word>() / 4] = 40;
        assert!(SendMessageW(calendar, 0x1018, 0, info.as_mut_ptr() as i64) == 1);
        let area = info.as_ptr().add(15).cast::<Rect>().read();
        (String::from_utf16_lossy(&utf16_at(name.as_ptr())), (area.left + area.right) / 2, (area.top + area.bottom) / 2, info[6])
    };
    assert!(grid(5, 0, 0).0 == "Dezember 2026" && grid(8, 0, 0).0 == "30" && grid(8, -1, 0).0 == "Mo" && grid(8, 3, 2).3 == 1);
    seen();
    for (wanted, title) in [(1, "2026"), (2, "2020–2029"), (3, "2000–2099")] {
        let (_, x, y, _) = grid(5, 0, 0);
        click(calendar, x, y, 0);
        assert!(view() == wanted && changes() == 1 && grid(5, 0, 0).0 == title, "{}", grid(5, 0, 0).0);
        UpdateWindow(calendar);
    }
    // Höher geht es nicht. Hinunter über 2030–2039, 2031 und den Mai
    let (_, x, y, _) = grid(5, 0, 0);
    click(calendar, x, y, 0);
    assert!(view() == 3 && changes() == 0 && grid(8, 0, 3).3 == 1);
    for ((row, column), text) in [((1, 0), "2030–\n2039"), ((0, 2), "2031"), ((1, 0), "Mai")] {
        let (name, x, y, _) = grid(8, row, column);
        assert!(name == text, "{name}");
        click(calendar, x, y, 0);
    }
    assert!(view() == 0 && changes() == 3 && grid(5, 0, 0).0 == "Mai 2031" && chosen(calendar) == (2026, 12, 23, 3));
    // Vom Programm aus und mit Tasten: November, dann vier Kästchen zurück
    assert!(SendMessageW(calendar, 0x1020, 0, 4) == 0 && SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 23) as *const _ as i64) == 1);
    assert!(SendMessageW(calendar, 0x1020, 0, 1) == 1 && view() == 1 && grid(8, 2, 3).3 == 1);
    press(calendar, &[0x25, 0x26]);
    assert!(grid(8, 1, 2).3 == 1 && chosen(calendar) == (2026, 12, 23, 3));
    press(calendar, &[0x22]);
    assert!(grid(5, 0, 0).0 == "2027");
    press(calendar, &[13]);
    assert!(view() == 0 && grid(5, 0, 0).0 == "Juli 2027");
    // Außerhalb der Grenzen lässt sich nichts öffnen.
    let range = [date(2026, 3, 10), date(2026, 5, 20)];
    SendMessageW(calendar, 0x1012, 3, range.as_ptr() as i64);
    SendMessageW(calendar, 0x1020, 0, 1);
    let (_, x, y, _) = grid(8, 0, 0);
    click(calendar, x, y, 0);
    assert!(view() == 1);
    // Bis an beide Enden
    SendMessageW(calendar, 0x1012, 0, range.as_ptr() as i64);
    for to in 1..4 {
        for day in [date(1601, 1, 1), date(9999, 12, 31)] {
            SendMessageW(calendar, 0x1020, 0, 0);
            SendMessageW(calendar, 0x1002, 0, &day as *const _ as i64);
            SendMessageW(calendar, 0x1020, 0, to);
            for key in [0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x22, 0x22] {
                press(calendar, &[key]);
                UpdateWindow(calendar);
                hit(calendar, 120, 100);
                grid(8, 2, 3);
            }
        }
    }
    DestroyWindow(calendar);
}
/// Mit F2 tippt man in das Datumsfeld, was man will.
unsafe fn parse(outside: u64) {
    ShowWindow(outside, 5);
    let picker = child(outside, "SysDateTimePick32", 0x12, [10, 10, 200, 32]);
    set(picker, date(2026, 12, 23));
    SetFocus(picker);
    let write = |text: &str, last: u64| {
        press(picker, &[0x71]);
        let edit = GetFocus();
        assert!(edit != picker && GetParent(edit) == picker);
        SetWindowTextW(edit, wide(text).as_ptr());
        SendMessageW(edit, 0x100, last, 0);
        assert!(IsWindow(edit) == 0 && GetFocus() == picker);
    };
    seen();
    write("morgen", 27);
    assert!(text(picker) == "23.12.2026" && !seen().contains(&(picker, -745)));
    write("morgen", 13);
    assert!(text(picker) == "24.12.2026");
    let events: Vec<i32> = seen().iter().filter(|event| event.0 == picker && event.1 < -700).map(|event| event.1).collect();
    assert!(events == [-745, -759], "{events:?}");
    write("nie", 13);
    assert!(get(picker).0 == 1);
    // Ein Klick woandershin nimmt den Text auch.
    press(picker, &[0x71]);
    let edit = GetFocus();
    SetWindowTextW(edit, wide("morgen").as_ptr());
    SetFocus(outside);
    assert!(IsWindow(edit) == 0 && get(picker).0 == 0 && get(picker).1[3] == 24);
    // Offen verschwindet es mit dem Feld.
    press(picker, &[0x71]);
    DestroyWindow(picker);
    ShowWindow(outside, 0);
}
unsafe fn get(picker: u64) -> (i64, Time) {
    let mut time = [0; 8];
    (SendMessageW(picker, 0x1001, 0, &raw mut time as i64), time)
}
unsafe fn set(picker: u64, time: Time) -> i64 {
    SendMessageW(picker, 0x1002, 0, &time as *const _ as i64)
}
unsafe fn picker(outside: u64) {
    let picker = child(outside, "SysDateTimePick32", 0, [0, 0, 200, 32]);
    assert!(set(picker, [2026, 1, 0, 31, 18, 54, 7, 0]) == 1 && set(picker, [2026, 2, 0, 30, 0, 0, 0, 0]) == 0);
    assert!(text(picker) == "31.01.2026", "{}", text(picker));
    click(picker, 14, 16, 0);
    seen();
    // Vom Tag zum Monat: Den 31. gibt es im Februar nicht.
    press(picker, &[0x27, 0x26]);
    assert!(text(picker) == "28.02.2026" && seen() == [(picker, -759)]);
    // Jahr tippen, zwei Ziffern reichen
    press(picker, &[0x27]);
    letters(picker, "28");
    assert!(text(picker) == "28.02.28" && get(picker).1[0] == 2028);
    assert!(text(picker) == "28.02.2028");
    // Einen Tag, den es nicht gibt, nimmt es nicht.
    press(picker, &[0x27]);
    letters(picker, "45");
    assert!(get(picker).1[3] == 28);
    letters(picker, "7.");
    assert!(get(picker).1[3] == 7);
    letters(picker, "12");
    assert!(text(picker) == "07.12.2028" && get(picker).1[2] == 4 && get(picker).1[4] == 18);
    // Grenzen
    let range = [date(2028, 12, 5), date(2028, 12, 8)];
    assert!(SendMessageW(picker, 0x1004, 3, range.as_ptr() as i64) == 1);
    press(picker, &[0x25, 0x26, 0x26, 0x26]);
    assert!(text(picker) == "08.12.2028" && set(picker, date(2028, 12, 9)) == 0);
    SendMessageW(picker, 0x1004, 0, range.as_ptr() as i64);
    // Eigenes Bild mit festem Text
    assert!(SendMessageW(picker, 0x1032, 0, wide("ddd d. MMM yy' um 'HH:mm").as_ptr() as i64) == 1);
    set(picker, [2026, 12, 0, 23, 9, 5, 0, 0]);
    assert!(text(picker) == "Mi 23. Dez 26 um 09:05", "{}", text(picker));
    DestroyWindow(picker);
    // Uhrzeit mit Pfeilen: Hinter 59 kommt 0, die Stunde bleibt.
    let clock = child(outside, "SysDateTimePick32", 9, [0, 0, 200, 32]);
    set(clock, [2026, 12, 0, 23, 18, 59, 7, 0]);
    click(clock, 14, 16, 0);
    press(clock, &[0x27]);
    click(clock, 190, 6, 0);
    assert!(text(clock) == "18:00:07");
    click(clock, 190, 26, 0);
    assert!(text(clock) == "18:59:07" && SendMessageW(clock, 0x1008, 0, 0) == 0);
    DestroyWindow(clock);
    // Ohne Häkchen gibt es kein Datum.
    let optional = child(outside, "SysDateTimePick32", 2, [0, 0, 200, 32]);
    seen();
    click(optional, 14, 16, 0);
    assert!(get(optional).0 == 1 && seen().contains(&(optional, -759)));
    click(optional, 14, 16, 0);
    assert!(get(optional).0 == 0 && SendMessageW(optional, 0x1002, 1, 0) == 1 && get(optional).0 == 1);
    DestroyWindow(optional);
}
unsafe fn popup(outside: u64) {
    ShowWindow(outside, 5);
    let picker = child(outside, "SysDateTimePick32", 0, [10, 10, 200, 32]);
    set(picker, [2026, 12, 0, 23, 9, 5, 0, 0]);
    let open = || SendMessageW(picker, 0x1008, 0, 0) as u64;
    click(picker, 190, 16, 0);
    let calendar = open();
    assert!(calendar != 0 && GetCapture() == calendar && seen().contains(&(picker, -754)));
    let (x, y) = place_of(calendar, 12, 11);
    click(calendar, x, y, 0);
    assert!(open() == 0 && IsWindow(calendar) == 0 && text(picker) == "11.12.2026" && get(picker).1[4] == 9);
    assert!(seen().contains(&(picker, -753)));
    // Mit F4 auf, blättern, und Esc oder Eingabe
    for (last, wanted) in [(27, "11.12.2026"), (13, "12.12.2026")] {
        press(picker, &[0x73, 0x27]);
        assert!(open() != 0);
        press(picker, &[last]);
        assert!(open() == 0 && text(picker) == wanted);
    }
    // Der Titel führt zu den Monaten. Die Eingabetaste öffnet dort einen, statt den Kalender zu schließen.
    press(picker, &[0x73]);
    let calendar = open();
    click(calendar, 126, 24, 0);
    assert!(SendMessageW(calendar, 0x1016, 0, 0) == 1 && GetCapture() == calendar);
    press(picker, &[0x25, 13]);
    assert!(open() == calendar && SendMessageW(calendar, 0x1016, 0, 0) == 0);
    let (x, y) = place_of(calendar, 11, 9);
    click(calendar, x, y, 0);
    assert!(open() == 0 && text(picker) == "09.11.2026", "{}", text(picker));
    set(picker, date(2026, 12, 12));
    // Ein Klick daneben schließt.
    press(picker, &[0x73]);
    let calendar = open();
    click(calendar, 2000, 5, 0);
    assert!(open() == 0 && text(picker) == "12.12.2026" && GetCapture() == 0);
    // Weg ist auch der Kalender, wenn das Feld verschwindet.
    press(picker, &[0x73]);
    let calendar = open();
    DestroyWindow(picker);
    assert!(IsWindow(calendar) == 0);
    ShowWindow(outside, 0);
}
unsafe fn address(outside: u64) {
    let field = child(outside, "SysIPAddress32", 0, [0, 0, 200, 32]);
    let get = || {
        let mut value = 0u32;
        (SendMessageW(field, 0x466, 0, &raw mut value as i64), value)
    };
    assert!(SendMessageW(field, 0x469, 0, 0) == 1 && get() == (0, 0));
    SendMessageW(field, 0x465, 0, 0xc000_020f);
    assert!(text(field) == "192.0.2.15" && get() == (4, 0xc000_020f) && SendMessageW(field, 0x469, 0, 0) == 0);
    SendMessageW(field, 0x464, 0, 0);
    assert!(get() == (0, 0));
    SetFocus(field);
    seen();
    // Nach drei Ziffern geht es von selbst weiter, sonst mit dem Punkt.
    letters(field, "1920.2.7");
    assert!(text(field) == "192.0.2.7" && seen().iter().filter(|event| **event == (field, 0x300)).count() == 6);
    letters(field, "\u{8}\u{8}");
    letters(field, "999");
    assert!(text(field) == "192.0.255.0", "{}", text(field));
    // Grenzen je Teil, unten steht die kleinste
    assert!(SendMessageW(field, 0x467, 0, 0xdf01) == 1 && SendMessageW(field, 0x467, 0, 0x01df) == 0);
    SendMessageW(field, 0x468, 0, 0);
    letters(field, "255");
    assert!(text(field) == "223.0.255.0");
    // Kopieren und einfügen, aber nur ganze Adressen
    letters(field, "\u{3}");
    SendMessageW(field, 0x464, 0, 0);
    letters(field, "\u{16}");
    assert!(text(field) == "223.0.255.0");
    assert!(SetWindowTextW(field, wide("300.1.1.1").as_ptr()) == 0 && text(field) == "223.0.255.0");
    DestroyWindow(field);
}
unsafe fn shortcut(outside: u64) {
    let field = child(outside, "msctls_hotkey32", 0x80_0000, [0, 0, 200, 32]);
    assert!(text(field) == "Keine" && SendMessageW(field, 0x402, 0, 0) == 0);
    SendMessageW(field, 0x401, 0x64e, 0);
    assert!(text(field) == "Strg + Alt + N" && SendMessageW(field, 0x402, 0, 0) == 0x64e, "{}", text(field));
    seen();
    // Ohne Zusatztaste nicht erlaubt, stattdessen mit Strg und Alt
    SendMessageW(field, 0x403, 1, 6);
    press(field, &[0x42]);
    assert!(text(field) == "Strg + Alt + B" && seen() == [(field, 0x300)]);
    press(field, &[8]);
    assert!(text(field) == "Keine");
    DestroyWindow(field);
}

// ---- Assistent ----

/// PROPSHEETPAGEW
#[repr(C)]
struct Page {
    size: u32,
    flags: u32,
    instance: nt::Word,
    template: *const u32,
    icon: nt::Word,
    title: *const u16,
    proc: Proc,
    parameter: nt::SignedWord,
    callback: nt::Word,
    references: nt::Word,
    heading: *const u16,
    note: *const u16,
    context: nt::Word,
    bitmap: nt::Word,
}
/// PROPSHEETHEADERW
#[repr(C)]
struct Head {
    size: u32,
    flags: u32,
    owner: nt::Word,
    instance: nt::Word,
    icon: nt::Word,
    title: *const u16,
    count: u32,
    start: nt::Word,
    pages: *const Page,
    callback: nt::Word,
    bitmaps: [nt::Word; 3],
}
/// Was die Seiten hörten: Seite und Meldung
static HEARD: Mutex<Vec<(i64, i32)>> = Mutex::new(Vec::new());
/// Drückt die Knöpfe selbst.
static DRIVE: AtomicBool = AtomicBool::new(false);

#[bridge::callback]
unsafe extern "system" fn page_proc(dialog: u64, message: u32, _first: u64, second: i64) -> i64 {
    if message == 0x110 {
        SetWindowLongPtrW(dialog, -21, i64::from((*(second as *const Page)).parameter));
        return 1;
    }
    if message != 0x4e {
        return 0;
    }
    let (number, code) = (GetWindowLongPtrW(dialog, -21), notice(second).1);
    let sheet = GetParent(dialog);
    let count = {
        let mut heard = HEARD.lock();
        heard.push((number, code));
        heard.len()
    };
    let shown = |button: i32| style(GetDlgItem(sheet, button)) & 0x1000_0000 != 0;
    let mut answer = 0;
    if code == -200 {
        SendMessageW(sheet, 0x470, 0, [2, 3, 5][number as usize - 1]);
        if !DRIVE.load(Relaxed) {
            return 0;
        }
        assert!(shown(0x3023) && shown(0x3024) == (number < 3) && shown(0x3025) == (number == 3));
        assert!((IsWindowEnabled(GetDlgItem(sheet, 0x3023)) != 0) == (number > 1));
        // Die zweite Seite lässt sich beim ersten Mal überspringen.
        if number == 2 && count < 6 {
            answer = -1;
        } else {
            // 1 weiter, 3 zurück, 2 weiter, 3 fertig
            let button = match (number, count) { (3, ..9) => 0, (3, _) => 2, _ => 1 };
            PostMessageW(sheet, 0x471, button, 0);
        }
    }
    SetWindowLongPtrW(dialog, 0, answer);
    1
}
unsafe fn show_wizard(flags: u32, start: u64) -> i64 {
    let texts = [("Start", "Willkommen", "Hier geht es los."), ("Ordner", "Wohin soll das Programm?", "Der Ordner wird angelegt, wenn es ihn noch nicht gibt."),
        ("Ende", "Alles bereit", "")].map(|(title, heading, note)| [wide(title), wide(heading), wide(note)]);
    let templates: Vec<Vec<u32>> = (0..3).map(|at| {
        let page = Template::new("", 300, 70);
        if at == 1 {
            page.add(STATIC, 9, VISIBLE, [0, 0, 100, 10], "Ordner").add(EDIT, 10, TAB | 0x80_0080, [0, 11, 300, 17], r"C:\Programme\Beispiel")
        } else {
            page
        }.finish()
    }).collect();
    let pages: Vec<Page> = (0..3).map(|at| Page { size: size_of::<Page>() as u32, flags: 1 | 8 | 0x3000, instance: 0,
        template: templates[at].as_ptr(), icon: 0, title: texts[at][0].as_ptr(), proc: page_proc, parameter: (at as i64 + 1) as nt::SignedWord, callback: 0,
        references: 0, heading: texts[at][1].as_ptr(), note: texts[at][2].as_ptr(), context: 0, bitmap: 0 }).collect();
    let title = wide("Beispiel einrichten");
    // Ohne Warten müssen die Vorlagen bleiben, bis das Fenster weg ist.
    core::mem::forget(templates);
    PropertySheetW(&Head { size: size_of::<Head>() as u32, flags: 8 | flags, owner: 0, instance: 0, icon: 0, title: title.as_ptr(), count: 3,
        start: start as nt::Word, pages: pages.as_ptr(), callback: 0, bitmaps: [0; 3] })
}
/// Seiten, auf die niemand wartet
unsafe fn modeless() {
    DRIVE.store(false, Relaxed);
    let page = |sheet: u64| SendMessageW(sheet, 0x476, 0, 0) as u64;
    for (button, code, result) in [(1, -202, 1), (2, -203, 0)] {
        HEARD.lock().clear();
        let sheet = show_wizard(0x400, 0) as u64;
        assert!(IsWindow(sheet) == 1 && page(sheet) != 0 && GetParent(page(sheet)) == sheet);
        // Die Schleife des Programms reicht Tasten weiter.
        assert!(SendMessageW(sheet, 0x475, 0, [0u64; 6].as_ptr() as i64) == 0);
        SendMessageW(sheet, 0x111, button, 0);
        assert!(IsWindow(sheet) == 1 && page(sheet) == 0 && SendMessageW(sheet, 0x487, 0, 0) == result);
        let heard = HEARD.lock().clone();
        assert!(heard.contains(&(1, code)), "{heard:?}");
        // Ein zweiter Klick ändert nichts mehr.
        SendMessageW(sheet, 0x111, 3 - button, 0);
        assert!(SendMessageW(sheet, 0x487, 0, 0) == result);
        DestroyWindow(sheet);
        assert!(IsWindow(sheet) == 0);
    }
}
unsafe fn wizard() {
    DRIVE.store(true, Relaxed);
    for flags in [0x20, 0x100_0000] {
        HEARD.lock().clear();
        assert!(show_wizard(flags, 0) == 1);
        let heard = core::mem::take(&mut *HEARD.lock());
        // Seite 2 wollte erst nicht, beim Zurückgehen dann schon.
        let wanted = vec![(1, -200), (1, -207), (1, -201), (2, -200), (3, -200), (3, -206), (3, -201), (2, -200), (2, -207), (2, -201),
            (3, -200), (3, -208)];
        assert!(heard == wanted, "{heard:?}");
    }
    DRIVE.store(false, Relaxed);
}

unsafe fn wait(window: u64) {
    let mut message = [0; 6];
    while IsWindow(window) != 0 && GetMessageW(&mut message, 0, 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}
/// Alle Felder zum Ansehen und Ausprobieren
pub unsafe fn show() {
    let outside = window("Felder", 860, 420);
    let now = [2026, 12, 0, 23, 18, 54, 7, 0];
    for (style, place) in [(0, [16, 16, 254, 32]), (9, [610, 16, 200, 32]), (2, [610, 160, 200, 32]), (4, [610, 208, 230, 32])] {
        set(child(outside, "SysDateTimePick32", style, place), now);
    }
    let calendar = child(outside, "SysMonthCal32", 5, [294, 16, 290, 284]);
    SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 11) as *const _ as i64);
    SendMessageW(child(outside, "SysIPAddress32", 0, [610, 64, 200, 32]), 0x465, 0, 0xc000_020f);
    SendMessageW(child(outside, "msctls_hotkey32", 0, [610, 112, 200, 32]), 0x401, 0x64e, 0);
    ShowWindow(outside, 5);
    wait(outside);
}
/// Mehrere Monate oder die Ansicht eines Jahrs, Jahrzehnts oder Jahrhunderts
pub unsafe fn show_calendar(view: i64) {
    let outside = window("Kalender", if view == 0 { 820 } else { 570 }, 380);
    let calendar = child(outside, "SysMonthCal32", 0, [16, 16, if view == 0 { 772 } else { 522 }, 300]);
    if view != 0 {
        SetWindowPos(calendar, 0, 16, 16, 253, 283, 0x14);
        let second = child(outside, "SysMonthCal32", 0, [285, 16, 253, 283]);
        SendMessageW(second, 0x1002, 0, &date(2026, 12, 23) as *const _ as i64);
        SendMessageW(second, 0x1020, 0, view + 1);
    }
    SendMessageW(calendar, 0x1002, 0, &date(2026, 12, 23) as *const _ as i64);
    SendMessageW(calendar, 0x1020, 0, view);
    ShowWindow(outside, 5);
    wait(outside);
}
pub unsafe fn show_wizard_page() {
    assert!(LoadLibraryA(c"comctl32.dll".as_ptr().cast()) != 0);
    crate::say!("{}", format!("Ergebnis {}", show_wizard(0x100_0000, 1)));
}
