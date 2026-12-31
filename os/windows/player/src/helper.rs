// SPDX-License-Identifier: GPL-2.0-or-later
//! Was dauert, passiert nebenher: Ordner durchsuchen, Angaben und Bilder lesen, die Wellenform eines Lieds ausrechnen.
use crate::sound::MOST;
use alloc::{boxed::Box, collections::{BTreeMap, VecDeque}, format, string::String, sync::Arc, vec, vec::Vec};
use client::{kernel32::*, Found, Mutex};
use grafik::{jpeg, png};
use gui::wide;
use klangblatt::{art::Art, state::{Kind, Track, FORMATS}};
use rahmen::files;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, start: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn SetFilePointerEx(file: u64, to: i64, now: *mut i64, from: u32) -> i32;
}
pub enum Task {
    Look(String),
    /// Schlüssel und Datei
    Cover(String, String),
    /// Dateien und Ordner, gleich abspielen?
    Files(Vec<String>, bool),
    /// Ordner der Mediathek und was über sie schon bekannt ist
    Library(Vec<String>, Vec<Track>),
    Picture(Kind, String),
}
pub enum Done {
    Details { track: Track, words: String, gain: f32, art: Option<Art> },
    Wave(String, Vec<u8>),
    Cover(String, Option<Art>),
    Files(Vec<Track>, bool),
    Library(Vec<Track>, bool),
    Picture(Kind, Option<Art>),
}
struct Inner {
    tasks: Mutex<VecDeque<Task>>,
    done: Mutex<Vec<Done>>,
    wake: u64,
}
/// Ein Helfer nimmt eins nach dem anderen.
pub struct Helper(Arc<Inner>);

impl Helper {
    pub unsafe fn start() -> Helper {
        let inner = Arc::new(Inner { tasks: Mutex::new(VecDeque::new()), done: Mutex::new(Vec::new()), wake: CreateEventW(0, 0, 0, core::ptr::null()) });
        let own = Box::into_raw(Box::new(inner.clone()));
        let thread = CreateThread(0, 0, run, own as u64, 0, core::ptr::null_mut());
        if thread == 0 { drop(Box::from_raw(own)) } else { CloseHandle(thread); }
        Helper(inner)
    }
    pub unsafe fn give(&self, task: Task) {
        let mut tasks = self.0.tasks.lock();
        match task {
            // Nur das aktuelle Lied zählt, und zwar zuerst.
            Task::Look(_) => {
                tasks.retain(|old| !matches!(old, Task::Look(_)));
                tasks.push_front(task);
            }
            // Wer schnell rollt, will die neuesten Bilder zuerst.
            Task::Cover(..) => {
                let at = tasks.iter().position(|old| !matches!(old, Task::Look(_))).unwrap_or(tasks.len());
                tasks.insert(at, task);
            }
            _ => tasks.push_back(task),
        }
        drop(tasks);
        SetEvent(self.0.wake);
    }
    pub fn take(&self) -> Vec<Done> {
        core::mem::take(&mut *self.0.done.lock())
    }
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    loop {
        let task = inner.tasks.lock().pop_front();
        let say = |done: Done| inner.done.lock().push(done);
        match task {
            None => _ = WaitForSingleObject(inner.wake, u32::MAX),
            Some(Task::Look(path)) => look(&path, &say, &|| matches!(inner.tasks.lock().front(), Some(Task::Look(_)))),
            Some(Task::Cover(key, path)) => say(Done::Cover(key, front(&path).and_then(|(data, _)| cover(&data, &path, 192)))),
            Some(Task::Files(paths, play)) => {
                let mut all = Vec::new();
                for path in paths {
                    let mut own = Vec::new();
                    if is_folder(&path) { collect(&path, 0, &mut own) } else { own.push((path.clone(), files::stamp(&path).unwrap_or(0))) }
                    own.sort();
                    all.extend(own.into_iter().filter_map(|(path, stamp)| glance(&path, stamp)));
                }
                say(Done::Files(all, play));
            }
            Some(Task::Library(folders, known)) => library(folders, known, &say),
            Some(Task::Picture(kind, path)) => say(Done::Picture(kind, files::read(&path, 1 << 27).ok().and_then(|data| picture(&data, 1024)))),
        }
    }
}
unsafe fn library(folders: Vec<String>, known: Vec<Track>, say: &dyn Fn(Done)) {
    let mut paths = Vec::new();
    folders.iter().for_each(|folder| collect(folder, 0, &mut paths));
    let mut known: BTreeMap<String, Track> = known.into_iter().map(|track| (track.path.clone(), track)).collect();
    let (mut all, mut last) = (Vec::new(), GetTickCount64() as u64);
    for (path, stamp) in paths {
        // Was sich nicht geändert hat, muss niemand noch einmal lesen.
        if let Some(track) = known.remove(&path).filter(|old| old.stamp == stamp).or_else(|| glance(&path, stamp)) {
            all.push(track);
        }
        if GetTickCount64() as u64 > last + 1500 {
            say(Done::Library(all.clone(), false));
            last = GetTickCount64() as u64;
        }
    }
    say(Done::Library(all, true));
}
pub unsafe fn is_folder(path: &str) -> bool {
    let kind = GetFileAttributesW(wide(path).as_ptr());
    kind != u32::MAX && kind & 0x10 != 0
}
/// Alle Lieder in einem Ordner und darunter, mit der Zeit der letzten Änderung
unsafe fn collect(folder: &str, deep: u32, out: &mut Vec<(String, u64)>) {
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(wide(&format!(r"{folder}\*")).as_ptr(), &mut found);
    if search == u64::MAX {
        return;
    }
    let mut below = vec![];
    loop {
        let name = String::from_utf16_lossy(found.name());
        let path = format!(r"{}\{name}", folder.trim_end_matches('\\'));
        // Verweise können im Kreis führen.
        if found.attributes & 0x10 != 0 && found.attributes & 0x400 == 0 && name != "." && name != ".." {
            below.push(path);
        } else if found.attributes & 0x10 == 0 && is_song(&name) {
            out.push((path, u64::from(found.times[5]) << 32 | u64::from(found.times[4])));
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    if deep < 16 {
        below.iter().for_each(|path| collect(path, deep + 1, out));
    }
}
fn is_song(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| FORMATS.iter().any(|own| own.eq_ignore_ascii_case(ending)))
}
/// Anfang und Ende einer Datei und ihre Größe
unsafe fn ends(path: &str, front: usize, back: usize) -> Option<(Vec<u8>, Vec<u8>, u64)> {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let mut size = 0u64;
    let read = |from: u64, count: usize| {
        let (mut data, mut got) = (vec![0u8; count], 0);
        let good = SetFilePointerEx(file, from as i64, core::ptr::null_mut(), 0) != 0 && ReadFile(file, data.as_mut_ptr(), count as u32, &mut got, 0) != 0;
        data.truncate(if good { got as usize } else { 0 });
        data
    };
    let result = (GetFileSizeEx(file, (&raw mut size).cast()) != 0).then(|| (read(0, front.min(size as usize)), read(size.saturating_sub(back as u64), back.min(size as usize)), size));
    CloseHandle(file);
    result
}
unsafe fn glance(path: &str, stamp: u64) -> Option<Track> {
    let (front, back, size) = ends(path, 256 << 10, 64 << 10)?;
    let (tags, seconds) = tonleser::glance(&front, &back, size)?;
    Some(Track::new(path, &tags, seconds, stamp))
}
/// Weit genug für ein Bild am Anfang, ohne ein ganzes Lied zu lesen
unsafe fn front(path: &str) -> Option<(Vec<u8>, u64)> {
    ends(path, 6 << 20, 0).map(|(front, _, size)| (front, size))
}
fn picture(data: &[u8], side: i32) -> Option<Art> {
    let picture = if jpeg::is_jpeg(data) { jpeg::read_at_least(data, 12_000, 2 * side as u32)?.0 } else if png::is_png(data) { png::read_up_to(data, 8192)? } else { return None };
    Art::new(&picture, side)
}
/// Das Bild in der Datei, sonst eins, das daneben im Ordner liegt
unsafe fn cover(data: &[u8], path: &str, side: i32) -> Option<Art> {
    picture(&tonleser::tags(data).picture, side).or_else(|| {
        let folder = path.rsplit_once('\\')?.0;
        ["cover.jpg", "folder.jpg", "front.jpg", "cover.png", "folder.png"].iter().find_map(|name| picture(&files::read(&format!(r"{folder}\{name}"), 1 << 26).ok()?, side))
    })
}
unsafe fn look(path: &str, say: &dyn Fn(Done), outdated: &dyn Fn() -> bool) {
    let Ok(data) = files::read(path, MOST) else { return };
    let tags = tonleser::tags(&data);
    let Some(mut source) = tonleser::open(&data) else { return };
    let about = source.about();
    let seconds = about.length as f64 / f64::from(about.rate.max(1));
    say(Done::Details { track: Track::new(path, &tags, seconds, files::stamp(path).unwrap_or(0)), words: tags.words.clone(), gain: tags.gain.unwrap_or(0.0) as f32, art: cover(&data, path, 512) });
    // Aus je einem Zehntel einer Sekunde wird ein Wert, daraus dann 600 fürs ganze Lied.
    let (each, mut loud, mut most, mut count, mut new) = ((about.rate / 10).max(1), Vec::new(), 0.0f32, 0, Vec::new());
    loop {
        new.clear();
        let more = source.more(&mut new);
        for pair in &new {
            most = most.max(pair[0].abs()).max(pair[1].abs());
            count += 1;
            if count == each {
                loud.push(core::mem::take(&mut most));
                count = 0;
            }
        }
        if !more {
            break;
        }
        if outdated() {
            return;
        }
    }
    let top = loud.iter().fold(0.05f32, |a, &b| a.max(b));
    let count = loud.len().min(600);
    let wave = (0..count).map(|at| {
        let range = at * loud.len() / count..((at + 1) * loud.len() / count).max(at * loud.len() / count + 1);
        let part = &loud[range];
        // Quadriert, sonst ist bei lauter Musik alles gleich hoch.
        let mean = part.iter().sum::<f32>() / part.len() as f32 / top;
        (mean * mean * 255.0) as u8
    }).collect();
    say(Done::Wave(path.into(), wave));
}
