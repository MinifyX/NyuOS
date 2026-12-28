// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien aus anderen Programmen, siehe `NyuDropFiles` im Kernel. Fenster nehmen sie mit `DragAcceptFiles` oder über
//! `ole32` mit `RegisterDragDrop`. Die drei Aufrufe mit „Files“ am Ende sind nur für unsere eigenen Bibliotheken da.
use crate::{window::{Window, WS_VISIBLE}, *};
use grafik::Point;
use nt::window::DROP_REFUSES;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

const WS_EX_ACCEPTFILES: u32 = 0x10;
const WM_DROPFILES: u32 = 0x233;
/// Länge von DROPFILES, danach kommen die Namen
const HEAD: usize = 20;
/// So lange darf der Empfänger brauchen, bis er etwas dazu sagt.
const PATIENCE: u32 = 5000;

/// Bekommt Fenster, Dateiliste, Stelle auf dem Bildschirm und die erlaubten Wirkungen. Liefert die gewählte, 0 = will sie
/// nicht, oder Bit 31, wenn das Ziel sie zwar bekam, aber nichts damit tat.
type Handler = unsafe extern "system" fn(nt::Word, nt::Word, Point, u32) -> u32;
static HANDLER: AtomicU64 = AtomicU64::new(0);

fn wants(window: &Window) -> bool {
    window.takes_files || window.ex_style & WS_EX_ACCEPTFILES != 0
}
/// Sagt dem Kernel Bescheid, wenn sich an einem Fenster geändert hat, ob es Dateien nimmt.
pub fn changed(handle: u64) {
    let state = state();
    let Some((root, _)) = state.root(handle) else { return };
    let any = state.windows.iter().any(|(&one, window)| wants(window) && state.root(one).is_some_and(|(of, _)| of == root));
    let id = state.windows[&root].kernel;
    drop(state);
    unsafe { NyuAcceptFiles(id, any.into()) };
}
/// Fenster an dieser Stelle, die Dateien nehmen, vom innersten nach außen: Fenster, über den Handler, Stelle darin
fn takers(root: u64, place: Point) -> Vec<(u64, bool, Point)> {
    let state = state();
    let mut path = Vec::from([root]);
    loop {
        let window = path[path.len() - 1];
        let Some((x, y)) = state.on_screen(window) else { return Vec::new() };
        let inside = |child: &&u64| state.windows.get(child).is_some_and(|c| c.has(WS_VISIBLE) && c.frame.contains(place.x - x, place.y - y));
        match state.windows.get(&window).and_then(|window| window.children.iter().find(inside)) {
            Some(&child) => path.push(child),
            None => break,
        }
    }
    path.iter().rev().filter(|&window| wants(&state.windows[window])).filter_map(|&window| {
        let (x, y) = state.on_screen(window)?;
        Some((window, state.windows[&window].takes_files, Point { x: place.x - x, y: place.y - y }))
    }).collect()
}
/// Prüft eine Liste aus einem anderen Programm. Sie endet danach genau mit ihrem Abschluss, darauf verlassen sich
/// Programme, die die Namen selbst lesen (7-Zip nimmt eine Liste mit mehr dahinter nicht an).
fn tidy(data: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (start, unit) = (number(0)? as usize, if number(16)? != 0 { 2 } else { 1 });
    let names = data.get(start.max(HEAD)..).filter(|_| start >= HEAD)?;
    let mut length = 0;
    // Bis zum ersten leeren Namen
    while let Some(end) = names[length..].chunks_exact(unit).position(|unit| unit.iter().all(|&byte| byte == 0)) {
        if end == 0 {
            break;
        }
        length += (end + 1) * unit;
    }
    if length == 0 {
        return None;
    }
    let mut list = data[..start + length].to_vec();
    list.extend([0, 0].iter().take(unit));
    Some(list)
}
/// Eine Liste ist angekommen. Liefert, was mit den Dateien geschieht: 0 nichts, 1 kopieren, 2 verschieben.
pub unsafe fn receive(root: u64, place: u64, allowed: u32, data: &[u8]) -> u32 {
    let place = Point { x: place as i32, y: (place >> 32) as i32 };
    let Some(data) = tidy(data) else { return 0 };
    // Ein Textfeld nimmt oft nur Text. Dann ist das Fenster darum herum dran, wenn es Dateien möchte.
    for (window, handled, inner) in takers(root, place) {
        let Some(block) = crate::clipboard::block(&data, 0) else { return 0 };
        let head = block as *mut i32;
        head.add(1).write_unaligned(inner.x);
        head.add(2).write_unaligned(inner.y);
        head.add(3).write_unaligned(0);
        let handler = HANDLER.load(Relaxed);
        if handled && handler != 0 {
            let effect = core::mem::transmute::<usize, Handler>(handler as usize)(window as nt::Word, block as nt::Word, place, allowed);
            if effect != 0 {
                RtlFreeHeap(client::heap(), 0, block as *mut u8);
                return effect & allowed;
            }
        }
        // Freigeben muss es das Programm mit `DragFinish`.
        let old = state().windows.get(&window).is_some_and(|window| window.ex_style & WS_EX_ACCEPTFILES != 0);
        if old && allowed & 1 != 0 && message::PostMessageW(window, WM_DROPFILES, block, 0) != 0 {
            return 1;
        }
        RtlFreeHeap(client::heap(), 0, block as *mut u8);
    }
    0
}
/// Nimmt das Fenster Dateien über den Handler? 0 = nicht mehr
#[bridge::export]
pub unsafe extern "system" fn NyuTakeFiles(window: u64, handler: u64) {
    if handler != 0 {
        HANDLER.store(handler, Relaxed);
    }
    if let Some(found) = state().windows.get_mut(&window) {
        found.takes_files = handler != 0;
    }
    changed(window);
}
/// Worüber die Maus beim Ziehen steht, siehe `nt::window::DROP_OWN`
#[bridge::export]
pub unsafe extern "system" fn NyuOverFiles() -> u32 {
    let mut over = DROP_REFUSES;
    NyuQueryDrop(&mut over);
    over
}
/// Nach dem Loslassen: gibt die Dateiliste (`DROPFILES` mit Namen) an das Programm unter der Maus. Liefert, was daraus wurde.
#[bridge::export]
pub unsafe extern "system" fn NyuGiveFiles(list: *const u8, length: u32, allowed: u32) -> u32 {
    let mut reply = 0;
    if NyuDropFiles(&mut reply, list, length, allowed) != Status::SUCCESS {
        return 0;
    }
    message::await_answer(reply, PATIENCE).unwrap_or(0) as u32
}
