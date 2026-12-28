// SPDX-License-Identifier: GPL-2.0-or-later
//! Der PC geht aus: WM_QUERYENDSESSION und WM_ENDSESSION.
//!
//! Bei Windows endet ein Programm danach auch dann, wenn es die Frage gar nicht kennt, und Ungespeichertes ist weg.
//! Hier bekommt so ein Programm ein gewöhnliches WM_CLOSE und kann noch nach dem Speichern fragen.
use crate::{message::*, window::WS_VISIBLE, *};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

const WM_QUERYENDSESSION: u32 = 0x11;
const WM_ENDSESSION: u32 = 0x16;
const WS_DISABLED: u32 = 0x800_0000;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
/// Der Kernel meldet sich bei jedem Fenster, gefragt wird das Programm einmal.
static ROUND: AtomicU64 = AtomicU64::new(0);
/// Die Frage landete bei `DefWindowProc`.
static UNKNOWN: AtomicBool = AtomicBool::new(false);

pub fn unknown() {
    UNKNOWN.store(true, SeqCst);
}
pub unsafe fn ask(round: u64) {
    if ROUND.swap(round, SeqCst) == round {
        return;
    }
    let windows: Vec<u64> = state().windows.iter().filter(|(_, window)| window.kernel != 0).map(|(&handle, _)| handle).collect();
    let (mut asked, mut open) = (Vec::new(), false);
    for &window in &windows {
        // Wer schon gefragt wurde, kann das nächste Fenster geschlossen haben.
        if !state().windows.contains_key(&window) {
            continue;
        }
        UNKNOWN.store(false, SeqCst);
        let fine = send(window, WM_QUERYENDSESSION, 0, 0) != 0;
        asked.push(window);
        if !fine {
            asked.into_iter().for_each(|window| { send(window, WM_ENDSESSION, 0, 0); });
            return;
        }
        let shown = state().windows.get(&window).is_some_and(|window| window.has(WS_VISIBLE));
        open |= UNKNOWN.load(SeqCst) && shown;
    }
    if !open {
        asked.into_iter().for_each(|window| { send(window, WM_ENDSESSION, 1, 0); });
        ExitProcess(0);
    }
    for window in asked {
        send(window, WM_ENDSESSION, 0, 0);
        let ready = state().windows.get(&window).is_some_and(|window| window.has(WS_VISIBLE) && !window.has(WS_DISABLED));
        if ready {
            post(window, WM_SYSCOMMAND, 0xf060, 0); // SC_CLOSE
        }
    }
}
