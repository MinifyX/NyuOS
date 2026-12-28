// SPDX-License-Identifier: GPL-2.0-or-later
//! Holt Vorschaubilder im Hintergrund. Fremde Dateien liest dabei nicht das Programm, das den Dialog zeigt, sondern „Dateien“ in
//! einem eigenen Prozess, siehe `fetch.rs`.
use crate::fetch::{fetch, Preview};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use client::{kernel32::CloseHandle, Mutex};
use grafik::png::Picture;

/// Es sind neue Vorschaubilder da.
pub const READY: u32 = 0x8001;
const PROGRAM: &str = r"C:\Programme\Dateien.exe";
/// So viele Bilder liest er zugleich.
const HANDS: u32 = 2;
/// Mehr Bilder behält er nicht.
const MOST: usize = 160;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: u64) -> u64;
    fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut u64) -> i32;
}

/// Pfad und Zeit der letzten Änderung: Wird ein Bild ersetzt, gilt das alte nicht mehr.
pub type Key = (Vec<u16>, u64);
pub enum Thumb {
    /// Verkleinert, dazu die wirkliche Größe
    Ready(Picture, (u32, u32)),
    /// Kein Bild, oder ein kaputtes
    Broken,
    /// Der andere Prozess ließ sich nicht starten, oder die Datei nicht öffnen.
    Refused,
}
#[derive(Default)]
struct Jobs {
    /// 0, sobald der Dialog zu ist
    window: u64,
    side: u32,
    wanted: Vec<Key>,
    busy: Vec<Key>,
    done: Vec<(Key, Thumb)>,
    running: u32,
}
pub struct Thumbs {
    jobs: Arc<Mutex<Jobs>>,
    shown: BTreeMap<Key, Thumb>,
}
impl Default for Thumbs {
    fn default() -> Self {
        Thumbs { jobs: Arc::new(Mutex::new(Jobs::default())), shown: BTreeMap::new() }
    }
}
impl Drop for Thumbs {
    fn drop(&mut self) {
        self.close();
    }
}
impl Thumbs {
    /// `side` ist die Kantenlänge, in die ein Bild passen soll, in echten Punkten.
    pub fn open(&mut self, window: u64, side: u32) {
        let mut jobs = self.jobs.lock();
        (jobs.window, jobs.side) = (window, side);
    }
    /// Was gerade gelesen wird, liest er noch zu Ende. Das Ergebnis verfällt.
    pub fn close(&mut self) {
        let mut jobs = self.jobs.lock();
        jobs.window = 0;
        jobs.wanted.clear();
        jobs.done.clear();
    }
    pub fn get(&self, key: &Key) -> Option<&Thumb> {
        self.shown.get(key)
    }
    /// Übernimmt, was fertig ist.
    pub fn collect(&mut self) {
        let done = core::mem::take(&mut self.jobs.lock().done);
        self.shown.extend(done);
    }
    /// Was jetzt zu sehen ist, das Wichtigste zuerst. Alles andere ist nicht mehr gewünscht.
    pub fn want(&mut self, keys: Vec<Key>) {
        if self.shown.len() > MOST {
            self.shown.retain(|key, _| keys.contains(key));
        }
        let mut jobs = self.jobs.lock();
        if jobs.window == 0 {
            return;
        }
        let mut wanted: Vec<Key> = keys.into_iter().filter(|key| !self.shown.contains_key(key) && !jobs.busy.contains(key)
            && !jobs.done.iter().any(|done| done.0 == *key)).collect();
        wanted.reverse(); // Genommen wird von hinten.
        jobs.wanted = wanted;
        while jobs.running < HANDS && jobs.running < jobs.wanted.len() as u32 {
            let own = Arc::into_raw(self.jobs.clone()) as u64;
            let thread = unsafe {
                // Diese Bibliothek bleibt ab jetzt geladen, sonst könnte sie unter dem Thread verschwinden.
                GetModuleHandleExW(5, work as *const () as *const u16, &mut 0);
                CreateThread(0, 0, work as *const () as usize, own, 0, 0)
            };
            if thread == 0 {
                unsafe { drop(Arc::from_raw(own as *const Mutex<Jobs>)) };
                return;
            }
            unsafe { CloseHandle(thread) };
            jobs.running += 1;
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn work(own: u64) -> u32 {
    let jobs = Arc::from_raw(own as *const Mutex<Jobs>);
    let program = gui::wide(PROGRAM);
    loop {
        let (key, side) = {
            let mut jobs = jobs.lock();
            let Some(key) = jobs.wanted.pop() else {
                jobs.running -= 1;
                break;
            };
            jobs.busy.push(key.clone());
            (key, jobs.side)
        };
        let thumb = match fetch(&program, &key.0, side) {
            Some(Preview::Picture { mut pixels, width, height, real }) => {
                pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
                Thumb::Ready(Picture { width, height, pixels }, real)
            }
            Some(_) => Thumb::Broken,
            None => Thumb::Refused,
        };
        let mut jobs = jobs.lock();
        jobs.busy.retain(|busy| *busy != key);
        if jobs.window != 0 {
            jobs.done.push((key, thumb));
            gui::PostMessageW(jobs.window, READY, 0, 0);
        }
    }
    0
}
