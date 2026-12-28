// SPDX-License-Identifier: GPL-2.0-or-later
//! Große Fragefenster (TaskDialogIndirect)
use crate::wide;
use alloc::{vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use gui::*;

#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn TaskDialogIndirect(config: *const Config, button: *mut i32, radio: *mut i32, checked: *mut i32) -> u32;
    fn TaskDialog(owner: u64, instance: u64, title: *const u16, heading: *const u16, content: *const u16, common: u32, icon: u64,
        button: *mut i32) -> u32;
}
/// TASKDIALOGCONFIG
#[repr(C, packed)]
struct Config {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    flags: u32,
    common: u32,
    title: *const u16,
    icon: nt::Word,
    heading: *const u16,
    content: *const u16,
    button_count: u32,
    buttons: *const Choice,
    default: i32,
    radio_count: u32,
    radios: *const Choice,
    default_radio: i32,
    check: *const u16,
    details: *const u16,
    labels: [*const u16; 2],
    footer_icon: nt::Word,
    footer: *const u16,
    callback: Option<unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord, nt::SignedWord) -> u32>,
    data: nt::SignedWord,
    width: u32,
}
#[repr(C, packed)]
struct Choice(i32, *const u16);

/// Bits der Meldungen, die ankamen
static SEEN: AtomicU32 = AtomicU32::new(0);
static ROUND: AtomicU32 = AtomicU32::new(0);

unsafe fn say(window: u64, message: u32, first: u64, second: i64) -> i64 {
    SendMessageW(window, 0x400 + message, first, second)
}
/// Kinder mit ihrem Text, soweit sie zu sehen sind
unsafe fn texts(window: u64) -> Vec<(u64, Vec<u16>)> {
    let mut found = Vec::new();
    let mut child = GetWindow(window, 5);
    while child != 0 {
        if style(child) & 0x1000_0000 != 0 {
            found.push((child, window_text(child)));
        }
        child = GetWindow(child, 2);
    }
    found
}
unsafe fn find(window: u64, text: &str) -> Option<u64> {
    let text: Vec<u16> = text.encode_utf16().collect();
    texts(window).into_iter().find(|entry| entry.1 == text).map(|entry| entry.0)
}
#[bridge::callback]
unsafe extern "system" fn work(window: u64, code: u32, first: u64, second: i64, data: i64) -> u32 {
    SEEN.fetch_or(1 << code, SeqCst);
    let height = || {
        let mut area = grafik::Rect::default();
        GetWindowRect(window, &mut area);
        area.height()
    };
    match code {
        0 => {
            assert!(data == 4711 && find(window, "Nachgesehen").is_none());
            // Nichts überdeckt sich, und alles liegt im Fenster.
            let places: Vec<_> = texts(window).iter().map(|entry| {
                let mut area = grafik::Rect::default();
                GetWindowRect(entry.0, &mut area);
                area
            }).collect();
            let mut outside = grafik::Rect::default();
            GetWindowRect(window, &mut outside);
            for (i, one) in places.iter().enumerate() {
                assert!(one.meet(&outside) == *one, "ragt hinaus: {i}");
                assert!(places[..i].iter().all(|other| one.meet(other).is_empty()), "überdeckt: {i}");
            }
            let before = height();
            SendMessageW(find(window, "Mehr").unwrap(), 0xf5, 0, 0);
            assert!(height() > before && find(window, "Nachgesehen").is_some() && find(window, "Weniger").is_some());
            say(window, 108, 0, wide("Ein\nviel\nlängerer\nText").as_ptr() as i64);
            assert!(find(window, "Ein\nviel\nlängerer\nText").is_some());
            say(window, 105, 0, 200 << 16);
            say(window, 106, 50, 0);
            say(window, 110, 21, 0);
            say(window, 113, 1, 0);
            say(window, 111, 100_001, 0);
            assert!(IsWindowEnabled(find(window, "Zweiter\nmit Erklärung").unwrap()) == 0);
            // Schildchen: Der gewöhnliche Knopf wird breiter. Dazu die Zustände des Balkens
            let wide = |window| size(window).width();
            let cancel = find(window, "Abbrechen").unwrap();
            let before = wide(cancel);
            say(window, 115, 2, 1);
            assert!(wide(cancel) == before + 20);
            say(window, 115, 2, 0);
            assert!(wide(cancel) == before);
            say(window, 115, 100_000, 1);
            assert!([2, 3, 9, 1].map(|state| say(window, 104, state, 0)) == [1, 2, 0, 3]);
            say(window, 102, 100_000, 0);
        }
        2 if first == 100_000 => return 1, // bleibt offen, dann kommt die Uhr dran
        3 => assert!(base::text::slice(second as *const u16) == &wide("https://example.com/a")[..21]),
        4 => {
            let link = texts(window).into_iter().find(|entry| entry.1.starts_with(&wide("Mehr <a")[..7])).unwrap().0;
            SetFocus(link);
            SendMessageW(link, 0x100, 0xd, 0);
            // Neue Seite: Alles Alte ist weg.
            if ROUND.fetch_add(1, SeqCst) == 0 {
                let mut next = config(Some(work));
                (next.heading, next.flags) = (null(), 8);
                let content = wide("Zweite Seite");
                next.content = content.as_ptr();
                say(window, 101, 0, &raw const next as i64);
            }
        }
        1 => {
            assert!(find(window, "Zweite Seite").is_some() && find(window, "Mehr").is_none() && texts(window).len() == 2);
            PostMessageW(window, 0x10, 0, 0); // WM_CLOSE
        }
        6 => assert!(first == 21),
        8 | 10 => assert!(first == 1),
        _ => {}
    }
    0
}
fn config(callback: Option<unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord, nt::SignedWord) -> u32>) -> Config {
    Config { size: size_of::<Config>() as u32, owner: 0, instance: 0, flags: 0, common: 0, title: null(), icon: 0, heading: null(), content: null(),
        button_count: 0, buttons: null(), default: 0, radio_count: 0, radios: null(), default_radio: 0, check: null(),
        details: null(), labels: [null(); 2], footer_icon: 0, footer: null(), callback, data: 4711, width: 0 }
}

pub unsafe fn run(owner: u64) {
    let t = ["Prüfung", "Überschrift", "Kurzer Text", "Nachgesehen", "Weniger", "Mehr", "Merken",
        "Mehr <a href=\"https://example.com/a\">hier</a>.", "Erster", "Zweiter\nmit Erklärung", "So", "Oder so"].map(wide);
    let buttons = [Choice(100_000, t[8].as_ptr()), Choice(100_001, t[9].as_ptr())];
    let radios = [Choice(20, t[10].as_ptr()), Choice(21, t[11].as_ptr())];
    let mut all = config(Some(work));
    all.owner = owner as nt::Word;
    all.flags = 1 | 0x10 | 0x200 | 0x800; // Verweise, breite Knöpfe, Fortschritt, Uhr
    (all.common, all.icon, all.footer_icon) = (8, 0xffff, 0xfffd);
    (all.title, all.heading, all.content, all.details) = (t[0].as_ptr(), t[1].as_ptr(), t[2].as_ptr(), t[3].as_ptr());
    (all.labels, all.check, all.footer) = ([t[4].as_ptr(), t[5].as_ptr()], t[6].as_ptr(), t[7].as_ptr());
    (all.button_count, all.buttons, all.radio_count, all.radios) = (2, buttons.as_ptr(), 2, radios.as_ptr());
    let (mut button, mut radio, mut checked) = (0, 9, 9);
    assert!(TaskDialogIndirect(&all, &mut button, &mut radio, &mut checked) == 0);
    // Auf der zweiten Seite gab es weder Auswahl noch Kästchen.
    assert!((button, radio, checked) == (2, 0, 0) && SEEN.load(SeqCst) == 0b101_1111_1111, "{:b}", SEEN.load(SeqCst));
    assert!(IsWindowEnabled(owner) == 1);

    all.size = 159;
    assert!(TaskDialogIndirect(&all, &mut button, null_mut(), null_mut()) == 0x8007_0057);
    assert!(TaskDialogIndirect(null(), null_mut(), null_mut(), null_mut()) == 0x8007_0057);
}
#[bridge::callback]
unsafe extern "system" fn decorate(window: u64, code: u32, _: u64, _: i64, _: i64) -> u32 {
    if code == 0 {
        say(window, 115, 101, 1);
        say(window, 115, 7, 1);
        say(window, 106, 60, 0);
        say(window, 104, 3, 0);
    }
    0
}
/// Zum Ansehen
pub unsafe fn show() {
    let t = ["Beispiel", "Änderungen an „brief.txt“ speichern?", "Die Datei wurde geändert, seit sie zuletzt gespeichert wurde.",
        "Zuletzt gespeichert vor 12 Minuten. Ohne Speichern gehen 34 geänderte Zeilen verloren.", "Weniger anzeigen", "Mehr anzeigen",
        "Nicht mehr fragen", "Mehr dazu in der <a href=\"https://example.com/\">Hilfe</a>.",
        "Speichern\nSchreibt die Änderungen in die Datei.", "Als neue Datei speichern\nDie alte Fassung bleibt, wie sie ist.",
        "Mit Zeilenenden von Windows", "Mit Zeilenenden von Linux"].map(wide);
    let buttons = vec![Choice(100, t[8].as_ptr()), Choice(101, t[9].as_ptr())];
    let radios = [Choice(20, t[10].as_ptr()), Choice(21, t[11].as_ptr())];
    let mut all = config(Some(decorate));
    all.flags = 1 | 0x10 | 0x200;
    (all.common, all.icon, all.footer_icon) = (4 | 8, 0xffff, 0xfffd);
    (all.title, all.heading, all.content, all.details) = (t[0].as_ptr(), t[1].as_ptr(), t[2].as_ptr(), t[3].as_ptr());
    (all.labels, all.check, all.footer) = ([t[4].as_ptr(), t[5].as_ptr()], t[6].as_ptr(), t[7].as_ptr());
    (all.button_count, all.buttons, all.radio_count, all.radios) = (2, buttons.as_ptr(), 2, radios.as_ptr());
    let (mut button, mut radio, mut checked) = (0, 0, 0);
    TaskDialogIndirect(&all, &mut button, &mut radio, &mut checked);
    crate::say!("Knopf {button}, Auswahl {radio}, Kästchen {checked}");
    TaskDialog(0, 0, t[0].as_ptr(), wide("Fertig").as_ptr(), wide("Es wurde nichts gespeichert, das war nur ein Beispiel.").as_ptr(), 1,
        0xfffd, &mut button);
}
