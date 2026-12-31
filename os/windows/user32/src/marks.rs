// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster, die immer vorn bleiben, und solche, die auf Aufnahmen des Bildschirms fehlen
use crate::*;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use nt::window::{CAPTURE_BLACK, CAPTURE_GONE, CAPTURE_SHOWN, MARK_ASK, MARK_CAPTURE, MARK_FRONT, MARK_ZOOM};

pub const WS_EX_TOPMOST: u32 = 8;
const TOPMOST: u64 = -1i64 as u64;
const NOT_TOPMOST: u64 = -2i64 as u64;
const BOTTOM: u64 = 1;

/// Sagt dem Kernel, ob das Fenster vor allen anderen bleibt. Menüs und Listen liegen ohnehin über ihrem Fenster.
pub fn set_front(handle: u64, front: bool) {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return };
    if window.is_child() {
        return;
    }
    window.ex_style = if front { window.ex_style | WS_EX_TOPMOST } else { window.ex_style & !WS_EX_TOPMOST };
    let kernel = window.kernel;
    drop(state);
    unsafe { NyuMarkWindow(kernel, MARK_FRONT, front.into(), &mut 0) };
}
/// Auf dem Knopf für Vergrößern klappt der Schreibtisch die Karte mit den Aufteilungen auf. Zeichnet ein Programm ihn selbst, verrät es uns
/// nur mit HTMAXBUTTON, wo er liegt.
pub fn over_zoom(handle: u64, over: bool) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let new = if over { handle } else { 0 };
    let old = LAST.swap(new, Relaxed);
    if old == new {
        return;
    }
    for (handle, on) in [(old, 0), (new, 1)] {
        let kernel = state().windows.get(&handle).filter(|window| !window.is_child()).map(|window| window.kernel);
        if let Some(kernel) = kernel {
            unsafe { NyuMarkWindow(kernel, MARK_ZOOM, on, &mut 0) };
        }
    }
}
/// Was `SetWindowPos` hinter `after` stellt. Wen das Fenster besitzt, der geht mit.
pub fn place(handle: u64, after: u64) {
    let (now, is_front) = {
        let state = state();
        let is_front = |handle| state.windows.get(&handle).is_some_and(|window| window.ex_style & WS_EX_TOPMOST != 0);
        (is_front(handle), match after {
            TOPMOST => true,
            NOT_TOPMOST | BOTTOM => false,
            0 => is_front(handle),
            other => is_front(other),
        })
    };
    let owned: Vec<u64> = state().windows.iter().filter(|(_, window)| window.parent == handle && !window.is_child()).map(|one| *one.0).collect();
    if now != is_front {
        set_front(handle, is_front);
    }
    for one in owned {
        if state().windows.get(&one).is_some_and(|window| (window.ex_style & WS_EX_TOPMOST != 0) != is_front) {
            set_front(one, is_front);
        }
    }
}
/// Soll das neue Fenster vorn bleiben?
pub fn created(handle: u64) {
    if state().windows.get(&handle).is_some_and(|window| window.ex_style & WS_EX_TOPMOST != 0) {
        set_front(handle, true);
    }
}

#[bridge::export]
pub extern "system" fn SetWindowDisplayAffinity(handle: u64, how: u32) -> i32 {
    let own = state().windows.get(&handle).map(|window| window.kernel);
    match own {
        Some(0) => fail(ERROR_INVALID_PARAMETER),
        Some(_) if !matches!(how, CAPTURE_SHOWN | CAPTURE_BLACK | 0x10 | CAPTURE_GONE) => fail(ERROR_INVALID_PARAMETER),
        Some(kernel) => done(unsafe { NyuMarkWindow(kernel, MARK_CAPTURE, how, &mut 0) }),
        None => match ask(handle) {
            Some(_) => fail(ERROR_ACCESS_DENIED),
            None => fail(ERROR_INVALID_WINDOW),
        },
    }
}
fn ask(handle: u64) -> Option<u32> {
    let mut found = 0;
    let known = handle & 15 == 0 && handle >> 4 <= u32::MAX.into();
    (known && unsafe { NyuMarkWindow((handle >> 4) as u32, MARK_CAPTURE, MARK_ASK, &mut found) } == Status::SUCCESS).then_some(found)
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowDisplayAffinity(handle: u64, how: *mut u32) -> i32 {
    if state().windows.get(&handle).is_some_and(|window| window.is_child()) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(found) = ask(handle) else { return fail(ERROR_INVALID_WINDOW) };
    if how.is_null() {
        return fail(998); // ERROR_NOACCESS
    }
    how.write(found);
    1
}
