// SPDX-License-Identifier: GPL-2.0-or-later
//! Laufwerke und was darauf wie viel Platz braucht, gemeinsam für „Speicherplatz“ und die Einstellungen.
//!
//! Gezählt wird in einem eigenen Thread mit den Rechten des Benutzers. Was er nicht lesen darf, fehlt.
use alloc::{boxed::Box, format, string::String, sync::Arc, vec::Vec};
use client::{kernel32::{CloseHandle, FindClose, FindFirstFileW, FindNextFileW}, last_error, Found, Mutex, NO_HANDLE};
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use gui::{wide, PostMessageW};
use nt::space::Room;
use base::text::slice;
use ordner::{names::{join, units}, usage::{Entry, Tree}};
use papierkorb::{ended, size_of};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
        folder: *const u16, startup: *const [u64; 13], result: *mut [u64; 3]) -> i32;
    fn GetCurrentThread() -> u64;
    fn SetThreadPriority(thread: u64, priority: i32) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceW(root: *const u16, sectors: *mut u32, bytes: *mut u32, free: *mut u32, all: *mut u32) -> i32;
    fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut u64, all: *mut u64, free: *mut u64) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_size: u32, serial: u64, longest: u64, flags: u64, system: *mut u16, system_size: u32) -> i32;
}

/// Fertig gezählt, dabei steht die Nummer der Zählung.
pub const COUNTED: u32 = 0x8003;
pub const MANAGER: &str = r"C:\Programme\Dateien.exe";
const FOLDER: u32 = 0x10;
const LINK: u32 = 0x400;
/// Versteckt oder vom System
const QUIET: u32 = 6;
/// So viele Einträge merkt sich der Baum, das sind höchstens etwa 35 MB. Weitere Dateien zählen nur noch zusammen.
const MOST: usize = 500_000;

/// Läuft gerade diese Zählung? Eine neue Nummer beendet die alte.
static TURN: AtomicU32 = AtomicU32::new(0);

pub struct Drive {
    pub letter: u8,
    label: String,
    /// Dateisystem
    #[allow(dead_code)] // Das steht nur in den Einstellungen.
    pub system: String,
    pub all: u64,
    pub used: u64,
}
impl Drive {
    pub fn name(&self) -> String {
        format!("{}: {}", char::from(self.letter), if self.label.is_empty() { "Laufwerk" } else { &self.label })
    }
    /// Wie bei Windows, „Daten (D:)“
    #[allow(dead_code)] // Das steht nur in den Einstellungen.
    pub fn title(&self) -> String {
        format!("{} ({}:)", if self.label.is_empty() { "Laufwerk" } else { &self.label }, char::from(self.letter))
    }
    pub fn free(&self) -> u64 {
        self.all - self.used
    }
    /// Reicht der Platz noch?
    pub fn room(&self) -> Room {
        nt::space::room(self.free(), self.all)
    }
    /// Farbe des Balkens, wenn es knapp wird
    #[allow(dead_code)] // Das Admin Center hat keine Balken.
    pub fn alarm(&self) -> Option<u32> {
        match self.room() {
            Room::Enough => None,
            Room::Tight => Some(0xe58a2b),
            Room::Full => Some(grafik::theme::DANGER),
        }
    }
}
pub unsafe fn drives() -> Vec<Drive> {
    let set = GetLogicalDrives();
    (0..26u8).filter(|bit| set & 1 << bit != 0).filter_map(|bit| {
        let root = wide(&format!("{}:\\", char::from(b'A' + bit)));
        if GetDriveTypeW(root.as_ptr()) == 4 {
            return None; // Auf einem anderen Rechner räumt hier niemand auf.
        }
        let (mut usable, mut all, mut free) = (0, 0, 0);
        if GetDiskFreeSpaceExW(root.as_ptr(), &mut usable, &mut all, &mut free) == 0 {
            return None; // etwa ein leeres CD-Laufwerk
        }
        let (mut label, mut system) = ([0u16; 64], [0u16; 64]);
        GetVolumeInformationW(root.as_ptr(), label.as_mut_ptr(), 64, 0, 0, 0, system.as_mut_ptr(), 64);
        Some(Drive { letter: b'A' + bit, label: String::from_utf16_lossy(slice(label.as_ptr())), system: String::from_utf16_lossy(slice(system.as_ptr())), all, used: all - free.min(all) })
    }).collect()
}
/// Zählt das Laufwerk neu und meldet sich dann mit `COUNTED`. `false`: Es ließ sich nicht anfangen.
pub unsafe fn count(window: u64, letter: u8) -> (Arc<Mutex<Tree>>, bool) {
    let turn = TURN.fetch_add(1, Relaxed) + 1;
    let tree = Arc::new(Mutex::new(Tree::new(&units(&format!("{}:\\", char::from(letter))), MOST)));
    let started = thread(work, (window, turn, letter, tree.clone()));
    (tree, started)
}
pub fn stop() {
    TURN.fetch_add(1, Relaxed);
}
pub fn is_current(turn: u64) -> bool {
    turn == u64::from(TURN.load(Relaxed))
}
/// Zählt ein Laufwerk und meldet sich mit `COUNTED`.
unsafe extern "system" fn work(argument: u64) -> u32 {
    let (window, turn, letter, tree) = *Box::from_raw(argument as *mut (u64, u32, u8, Arc<Mutex<Tree>>));
    // THREAD_PRIORITY_BELOW_NORMAL: Das Fenster geht vor.
    SetThreadPriority(GetCurrentThread(), -1);
    let (mut sectors, mut bytes, mut free, mut all) = (0, 0, 0, 0);
    GetDiskFreeSpaceW(wide(&format!("{}:\\", char::from(letter))).as_ptr(), &mut sectors, &mut bytes, &mut free, &mut all);
    let block = (u64::from(sectors) * u64::from(bytes)).max(1);
    loop {
        let Some((folder, path)) = tree.lock().next() else { break };
        if !read(&tree, folder, &path, block, turn) {
            return 0;
        }
    }
    PostMessageW(window, COUNTED, turn.into(), 0);
    0
}
/// Liest einen Ordner. `block` ist die kleinste Menge, die das Laufwerk vergibt. `false`, wenn diese Zählung nicht mehr gilt
unsafe fn read(tree: &Mutex<Tree>, folder: u32, path: &[u16], block: u64, turn: u32) -> bool {
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(ended(&join(path, &[42])).as_ptr(), &mut found);
    let mut more = search != NO_HANDLE;
    while more {
        if TURN.load(Relaxed) != turn {
            FindClose(search);
            return false;
        }
        if !matches!(found.name(), [46] | [46, 46]) {
            let is_folder = found.attributes & FOLDER != 0;
            tree.lock().put(folder, Entry {
                name: found.name(), folder: is_folder, link: found.attributes & LINK != 0, quiet: found.attributes & QUIET != 0,
                size: if is_folder { block } else { size_of(&found).next_multiple_of(block) },
            });
        }
        more = FindNextFileW(search, &mut found) != 0;
    }
    // ERROR_FILE_NOT_FOUND und ERROR_NO_MORE_FILES heißen nur, dass nichts mehr kommt.
    let whole = matches!(last_error(), 2 | 18);
    if search != NO_HANDLE {
        FindClose(search);
    }
    if !whole {
        tree.lock().fail(folder);
    }
    TURN.load(Relaxed) == turn
}
/// Startet ein eigenes Programm. Zurück kommt sein Prozess.
pub unsafe fn launch(program: &str, line: &str) -> Option<u64> {
    let (mut startup, mut result) = ([0u64; 13], [0u64; 3]);
    startup[0] = 104;
    let done = CreateProcessW(wide(program).as_ptr(), wide(&format!("\"{program}\" {line}")).as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut result);
    if done == 0 {
        return None;
    }
    CloseHandle(result[1]);
    Some(result[0])
}
/// Dasselbe, ohne darauf zu warten
pub unsafe fn open(program: &str, line: &str) -> bool {
    launch(program, line).map(|process| CloseHandle(process)).is_some()
}
pub unsafe fn thread<T>(entry: unsafe extern "system" fn(u64) -> u32, argument: T) -> bool {
    let argument = Box::into_raw(Box::new(argument));
    let thread = CreateThread(0, 0, entry, argument as u64, 0, 0);
    if thread == 0 {
        drop(Box::from_raw(argument));
        return false;
    }
    CloseHandle(thread);
    true
}
