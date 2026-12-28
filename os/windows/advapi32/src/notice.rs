// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen bei Änderungen an der Registry. Ein Schlüssel ist ein Ordner, also beobachten wir den.
//!
//! Je Handle gibt es einen Beobachter. Er bleibt, bis das Handle geschlossen wird, und merkt sich auch, was zwischen zwei
//! Aufrufen geschieht. Anders als bei Windows endet das Warten nicht mit dem Thread, der es begonnen hat, immer so wie mit
//! `REG_NOTIFY_THREAD_AGNOSTIC`.
use crate::*;
use alloc::{collections::BTreeMap, sync::Arc};
use client::{kernel32::{CloseHandle, CreateFileW}, last_error, Mutex, NO_HANDLE};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn SetEvent(event: u64) -> i32;
    fn GetCurrentProcess() -> u64;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, result: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn RegisterWaitForSingleObject(wait: *mut u64, handle: u64, callback: unsafe extern "system" fn(nt::Word, u8), context: u64,
        time: u32, flags: u32) -> i32;
    fn UnregisterWaitEx(wait: u64, event: u64) -> i32;
}

#[derive(Default)]
struct State {
    /// Läuft im Hintergrund, 0 = nicht mehr
    wait: u64,
    /// Eigene Handles der Ereignisse, die bei der nächsten Änderung gesetzt werden
    events: Vec<u64>,
    /// Es hat sich etwas geändert, während niemand wartete.
    missed: bool,
    /// Den Schlüssel gibt es nicht mehr.
    gone: bool,
}
impl State {
    unsafe fn fire(&mut self) {
        self.missed = self.events.is_empty();
        for event in self.events.drain(..) {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}
struct Notice {
    /// Wer sein Handle mit `NtClose` schließt, meldet sich nicht ab. Unter derselben Nummer kann dann ein anderer Schlüssel kommen.
    path: Vec<u16>,
    watch: u64,
    state: Mutex<State>,
}
impl Drop for Notice {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.watch) };
    }
}
static NOTICES: Mutex<BTreeMap<u64, Arc<Notice>>> = Mutex::new(BTreeMap::new());

enum News {
    Nothing,
    Something,
    Gone,
}
impl Notice {
    /// Holt alles ab, was sich geändert hat.
    unsafe fn news(&self) -> News {
        let (mut buffer, mut news) = ([0u32; 1024], News::Nothing);
        loop {
            let mut used = 0;
            match NyuReadWatch(self.watch, buffer.as_mut_ptr().cast(), size_of_val(&buffer) as u32, &mut used) {
                Status::PENDING => return news,
                Status::SUCCESS => {}
                Status::NOTIFY_ENUM_DIR => {
                    news = News::Something; // zu viel auf einmal
                    continue;
                }
                _ => return News::Gone,
            }
            // FILE_NOTIFY_INFORMATION: Abstand zum nächsten, Art, Bytes des Namens, Name
            let mut at = 0;
            loop {
                let entry = buffer.as_ptr().add(at / 4);
                let name = core::slice::from_raw_parts(entry.add(3).cast::<u16>(), entry.add(2).read() as usize / 2);
                // Mit `~` beginnt nur die Datei, in der ein neuer Wert entsteht. Fertig ist er erst mit seinem Namen.
                if name.rsplit(|&c| c == u16::from(b'\\')).next().is_some_and(|name| name.first() != Some(&b'~'.into())) {
                    news = News::Something;
                }
                match entry.read() {
                    0 => break,
                    next => at += next as usize,
                }
            }
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn changed(notice: u64, _timed_out: u8) {
    let notice = &*(notice as *const Notice);
    let news = notice.news();
    let mut state = notice.state.lock();
    if matches!(news, News::Nothing) {
        return;
    }
    state.fire();
    if matches!(news, News::Gone) {
        // Der Beobachter meldete sich sonst ohne Ende. Abmelden darf er sich selbst, nur nicht darauf warten.
        state.gone = true;
        let wait = core::mem::take(&mut state.wait);
        drop(state);
        if wait != 0 {
            UnregisterWaitEx(wait, 0);
        }
    }
}

unsafe fn watch(path: &[u16], tree: bool, filter: u32) -> Result<Arc<Notice>, u32> {
    const BACKUP: u32 = 0x200_0000; // auch Ordner öffnen
    let folder = CreateFileW(path.as_ptr(), 1, 7, 0, 3, BACKUP, 0);
    if folder == NO_HANDLE {
        return Err(last_error());
    }
    // Unterschlüssel, Attribute, Werte (neu, ersetzt, geändert), Rechte
    let kinds = [(1, 2), (2, 4), (4, 1 | 8 | 0x10), (8, 0x100)];
    let filter = kinds.iter().filter(|kind| filter & kind.0 != 0).map(|kind| kind.1).sum();
    let mut watch = 0;
    let made = done(NyuWatchDirectory(&mut watch, folder, filter, nt::WATCH_NAMES | if tree { nt::WATCH_TREE } else { 0 }));
    CloseHandle(folder);
    if made == 0 {
        return Err(last_error());
    }
    let notice = Arc::new(Notice { path: path.into(), watch, state: Mutex::new(State::default()) });
    let mut wait = 0;
    if RegisterWaitForSingleObject(&mut wait, watch, changed, Arc::as_ptr(&notice) as u64, u32::MAX, 0) == 0 {
        return Err(last_error());
    }
    notice.state.lock().wait = wait;
    Ok(notice)
}
/// `path` mit 0 am Ende. Wer hier ankommt, darf den Schlüssel lesen. `event` 0 = hier warten.
pub unsafe fn notify(handle: u64, path: &[u16], tree: bool, filter: u32, event: u64) -> Result<(), u32> {
    let known = NOTICES.lock().get(&handle).cloned();
    let notice = match known {
        Some(notice) if notice.path == path && !notice.state.lock().gone => notice,
        old => {
            if old.is_some() {
                close(handle); // Den Schlüssel gab es zwischendurch nicht.
            }
            let new = watch(path, tree, filter)?;
            // War ein anderer Thread schneller, gilt seiner.
            let first = NOTICES.lock().entry(handle).or_insert(new.clone()).clone();
            if !Arc::ptr_eq(&first, &new) {
                end(&new);
            }
            first
        }
    };
    let mut own = 0;
    const SAME_ACCESS: u32 = 2;
    let here = if event == 0 { CreateEventW(0, 1, 0, core::ptr::null()) } else { 0 };
    let from = if event == 0 { here } else { event };
    let made = DuplicateHandle(GetCurrentProcess(), from, GetCurrentProcess(), &mut own, 0, 0, SAME_ACCESS);
    let result = if made == 0 { Err(last_error()) } else { Ok(()) };
    if made != 0 {
        let mut state = notice.state.lock();
        state.events.push(own);
        // Schon geändert, oder inzwischen geschlossen
        if state.missed || state.gone || state.wait == 0 {
            state.fire();
        }
    }
    if here != 0 {
        if made != 0 {
            WaitForSingleObject(here, u32::MAX);
        }
        CloseHandle(here);
    }
    result
}
/// Danach läuft der Beobachter nicht mehr. Wer noch wartet, erfährt es.
unsafe fn end(notice: &Notice) {
    let wait = core::mem::take(&mut notice.state.lock().wait);
    if wait != 0 {
        UnregisterWaitEx(wait, u64::MAX);
    }
    notice.state.lock().fire();
}
/// Der Schlüssel wird geschlossen.
pub unsafe fn close(handle: u64) {
    let notice = NOTICES.lock().remove(&handle);
    if let Some(notice) = notice {
        end(&notice);
    }
}
