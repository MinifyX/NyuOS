// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein Programm erfährt, wenn der PC ausgehen soll oder jemand die Uhr stellt, und wohin schnell getippte Tasten gehen
use crate::api::{CreateThread, DispatchMessageW, FlsAlloc, FlsSetValue, GetMessageW, TranslateMessage, WaitOnAddress, WakeByAddressAll};
use crate::wide;
use core::{ptr::null, sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};
use gui::*;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn Sleep(milliseconds: u32);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetKeyState(key: i32) -> i16;
}
/// 1 = einverstanden, 0 = beim ersten Mal nicht, 2 = kennt die Frage nicht
static HOW: AtomicU32 = AtomicU32::new(0);
static ASKED: AtomicU32 = AtomicU32::new(0);
static TOLD: AtomicU32 = AtomicU32::new(0);
static CLOCK: AtomicU32 = AtomicU32::new(0);
static CLOSED: AtomicU32 = AtomicU32::new(0);

#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let how = HOW.load(SeqCst);
    let clock = || assert!(CLOCK.load(SeqCst) == 2, "WM_TIMECHANGE: {}", CLOCK.load(SeqCst));
    match message {
        0x1e => drop(CLOCK.fetch_add(1, SeqCst)),
        0x11 if how != 2 => {
            let count = ASKED.fetch_add(1, SeqCst);
            return i64::from(how == 1 || count > 0);
        }
        // Erst alle fragen, dann allen Bescheid geben
        0x16 if how == 1 => {
            clock();
            assert!(first == 1 && ASKED.load(SeqCst) == 2);
            if TOLD.fetch_add(1, SeqCst) == 1 {
                ExitProcess(21);
            }
        }
        0x16 if how == 0 => {
            // Nach dem Nein des ersten Fensters braucht das zweite keiner mehr zu fragen.
            match TOLD.fetch_add(1, SeqCst) {
                0 => assert!(first == 0 && ASKED.load(SeqCst) == 1),
                1 => assert!(first == 1 && ASKED.load(SeqCst) == 3),
                _ => ExitProcess(22),
            }
        }
        0x16 => assert!(first == 0),
        // WM_CLOSE nur, wer die Frage nicht kennt
        0x10 => {
            clock();
            assert!(how == 2);
            if CLOSED.fetch_add(1, SeqCst) == 1 {
                ExitProcess(23);
            }
        }
        _ => {}
    }
    DefWindowProcW(window, message, first, second)
}
pub unsafe fn run(how: u32) {
    HOW.store(how, SeqCst);
    let class = wide("PruefungEnde");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: null(), name: class.as_ptr(), small_icon: 0 });
    for x in [50, 400] {
        assert!(CreateWindowExW(0, class.as_ptr(), null(), 0x10cf_0000, x, 50, 300, 200, 0, 0, 0, 0) != 0);
    }
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        DispatchMessageW(&message);
    }
}

static FIELD: AtomicU64 = AtomicU64::new(0);

#[bridge::callback]
unsafe extern "system" fn typed(window: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == 0x100 {
        assert!(first == 0x41, "Taste {first:x} beim falschen Fenster");
        SetFocus(FIELD.load(SeqCst));
    }
    DefWindowProcW(window, message, first, second)
}
/// Die erste Taste wechselt ins Feld. Alle danach gehören dorthin, auch wenn sie schon gewartet haben.
pub unsafe fn quick() {
    let class = wide("PruefungSchnell");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: typed, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: null(), name: class.as_ptr(), small_icon: 0 });
    let window = CreateWindowExW(0, class.as_ptr(), null(), 0x10cf_0000, 50, 50, 300, 200, 0, 0, 0, 0);
    let field = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), 0x5000_0000, 0, 0, 200, 30, window, 1, 0, 0);
    FIELD.store(field, SeqCst);
    SetFocus(window);
    Sleep(1000); // Inzwischen kommen alle Tasten an.
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
        let mut text = [0; 8];
        if GetWindowTextW(field, text.as_mut_ptr(), 8) == 2 {
            assert!(text[..2] == [b'b'.into(), b'c'.into()], "{text:?}");
            ExitProcess(24);
        }
    }
}

/// Which of Shift, Ctrl and Alt are down after each message, and on which side
pub unsafe fn sides() {
    const ASKED: [i32; 9] = [0x10, 0x11, 0x12, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5];
    // Both Shift keys one after the other, AltGr with a key, the right Ctrl. AltGr is the left Ctrl and the right Alt.
    const WANTED: [u32; 12] = [0b000_001_001, 0b000_011_001, 0b000_010_001, 0, 0b000_100_010, 0b100_100_110, 0b100_100_110, 0b100_100_110, 0b100_000_100, 0, 0b001_000_010, 0];
    let class = wide("PruefungSeiten");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: typed, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: null(), name: class.as_ptr(), small_icon: 0 });
    CreateWindowExW(0, class.as_ptr(), null(), 0x10cf_0000, 50, 50, 300, 200, 0, 0, 0, 0);
    let (mut message, mut at) = ([0; 6], 0);
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if !(0x100..=0x105).contains(&(message[1] as u32)) {
            DispatchMessageW(&message);
            continue;
        }
        let found = ASKED.iter().enumerate().fold(0, |all, (bit, &key)| all | u32::from(GetKeyState(key) < 0) << bit);
        assert!(found == WANTED[at], "{at}: {found:09b}");
        at += 1;
        if at == WANTED.len() {
            ExitProcess(25);
        }
    }
}

/// Trifft jede der Listen, in denen Wartende stehen.
static PLACES: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];

unsafe fn touch_all() {
    for place in PLACES.iter().step_by(4) {
        WakeByAddressAll(place.as_ptr());
    }
}
#[bridge::callback]
unsafe extern "system" fn waking(sleeps: nt::Word) -> u32 {
    loop {
        if sleeps != 0 {
            let place = &PLACES[sleeps as usize * 4];
            WaitOnAddress(place.as_ptr(), &0, 4, u32::MAX);
        } else {
            touch_all();
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn at_end(_value: usize) {
    touch_all();
    ExitProcess(24);
}
/// Das Programm endet, während andere Threads mitten im Wecken und Warten stecken. Danach geht beides noch.
pub unsafe fn while_waking() {
    FlsSetValue(FlsAlloc(at_end as *const () as usize), 1);
    for sleeps in [0, 0, 0, 5, 9, 13] {
        CreateThread(0, 0, waking, sleeps, 0, core::ptr::null_mut());
    }
    Sleep(3);
    ExitProcess(24);
}
