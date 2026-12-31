// SPDX-License-Identifier: GPL-2.0-or-later
//! Lesen, Rechnen und Speichern neben dem Fenster her. Beim Rechnen helfen alle Prozessoren mit, jeder nimmt sich Streifen des Bilds.
use alloc::{boxed::Box, collections::VecDeque, format, rc::Rc, string::String, sync::Arc, vec, vec::Vec};
use client::{kernel32::*, Mutex};
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use groesse::{file::{self, Extras, Source}, job::{self, Fault}, plan::plan, scale::BAND, Format, Method, Settings, Wish, Work};
use groessenblatt::{Item, Job, Shot};
use gui::wide;
use rahmen::files;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, start: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetActiveProcessorCount(group: u16) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PostMessageW(window: u64, message: u32, first: u64, second: u64) -> i32;
}
/// Größere Dateien liest es nicht.
const MOST: u64 = 1 << 30;
/// So lang ist die längere Seite eines Bilds zum Ansehen höchstens.
const VIEW: i32 = 1600;

pub enum Task {
    Load(Vec<String>),
    Job(Job),
}
/// `Rc` bleibt beim Fenster, deshalb kommen die Punkte einzeln.
pub struct Pixels(pub (i32, i32), pub Vec<u32>);
impl Pixels {
    pub fn shot(self) -> Rc<Shot> {
        Rc::new(Shot { size: self.0, pixels: self.1 })
    }
}
pub struct Loaded {
    pub path: String,
    pub size: (i32, i32),
    pub bytes: u64,
    pub format: Format,
    pub clear: bool,
    pub moves: bool,
    pub dpi: i32,
    pub view: Pixels,
}
impl Loaded {
    pub fn item(self) -> Item {
        Item { path: self.path, size: self.size, bytes: self.bytes, format: self.format, clear: self.clear, moves: self.moves, dpi: self.dpi, shot: self.view.shot() }
    }
}
pub enum Done {
    /// Zu jedem Pfad eins, in dieser Reihenfolge
    Loaded(Result<Box<Loaded>, (String, String)>),
    Weighed(Job, u64),
    Zoomed { job: Job, before: Pixels, after: Pixels, weight: [u64; 2] },
    Progress(usize, usize),
    Finished { saved: usize, failed: Vec<(String, String)>, place: Option<String> },
}
struct Inner {
    tasks: Mutex<VecDeque<Task>>,
    done: Mutex<Vec<Done>>,
    wake: u64,
    stop: AtomicBool,
    window: Mutex<u64>,
}
pub struct Helper(Arc<Inner>);

impl Helper {
    pub unsafe fn start() -> Helper {
        let inner = Arc::new(Inner { tasks: Mutex::new(VecDeque::new()), done: Mutex::new(vec![]), wake: CreateEventW(0, 0, 0, core::ptr::null()), stop: AtomicBool::new(false), window: Mutex::new(0) });
        let own = Box::into_raw(Box::new(inner.clone()));
        let thread = CreateThread(0, 0, run, own as u64, 0, core::ptr::null_mut());
        if thread == 0 { drop(Box::from_raw(own)) } else { CloseHandle(thread); }
        Helper(inner)
    }
    pub unsafe fn give(&self, window: u64, task: Task) {
        *self.0.window.lock() = window;
        let mut tasks = self.0.tasks.lock();
        match &task {
            Task::Job(Job::Stop) => {
                self.0.stop.store(true, Relaxed);
                return;
            }
            // Von zweien zählt nur das neuere.
            Task::Job(Job::Weigh(..) | Job::Zoom { .. }) => tasks.retain(|old| !matches!(old, Task::Job(Job::Weigh(..) | Job::Zoom { .. }))),
            Task::Job(Job::Save { .. }) => {
                tasks.retain(|old| matches!(old, Task::Load(_)));
                self.0.stop.store(false, Relaxed);
            }
            _ => {}
        }
        tasks.push_back(task);
        drop(tasks);
        SetEvent(self.0.wake);
    }
    pub fn take(&self) -> Vec<Done> {
        core::mem::take(&mut *self.0.done.lock())
    }
}
impl Inner {
    unsafe fn say(&self, done: Done) {
        self.done.lock().push(done);
        // WM_TIMER weckt das Fenster.
        let window = *self.window.lock();
        PostMessageW(window, 0x113, 0, 0);
    }
    fn is_waiting(&self) -> bool {
        !self.tasks.lock().is_empty()
    }
}
/// Das zuletzt gelesene Bild, denn oft kommt dasselbe gleich noch einmal
#[derive(Default)]
struct Last(Option<(String, u64, Source)>);
impl Last {
    unsafe fn get(&mut self, path: &str) -> Result<&Source, String> {
        let stamp = files::stamp(path).unwrap_or(0);
        if !self.0.as_ref().is_some_and(|last| last.0 == path && last.1 == stamp) {
            // Zwei große Bilder zugleich brauchen zu viel Speicher.
            self.0 = None;
            let source = open(path)?.1;
            self.0 = Some((path.into(), stamp, source));
        }
        self.0.as_ref().map(|last| &last.2).ok_or_else(String::new)
    }
}
unsafe fn open(path: &str) -> Result<(u64, Source), String> {
    let data = files::read(path, MOST).map_err(reason)?;
    let source = file::read(&data).ok_or(if Format::of(&data).is_some() { "Das Bild ist beschädigt oder zu groß." } else { "Das ist kein Bild, das ich kenne." })?;
    Ok((data.len() as u64, source))
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    let mut last = Last::default();
    loop {
        let task = inner.tasks.lock().pop_front();
        match task {
            None => _ = WaitForSingleObject(inner.wake, u32::MAX),
            Some(Task::Load(paths)) => for path in paths {
                let loaded = open(&path).and_then(|(bytes, source)| {
                    let view = shrunk(&source).ok_or("Das Bild ist zu klein.")?;
                    let loaded = Loaded { path: path.clone(), size: source.size, bytes, format: source.format, clear: source.clear, moves: source.moves, dpi: source.dpi(), view };
                    last.0 = Some((path.clone(), files::stamp(&path).unwrap_or(0), source));
                    Ok(Box::new(loaded))
                });
                inner.say(Done::Loaded(loaded.map_err(|why| (path, why))));
            },
            Some(Task::Job(job)) => work(&inner, &mut last, job),
        }
    }
}
unsafe fn shrunk(source: &Source) -> Option<Pixels> {
    let plan = plan(source.size, source.dpi(), Wish::Longest(VIEW))?;
    let work = Work::new(&source.pixels, source.size, plan, Method::Sharp)?;
    Some(Pixels(plan.size, spread(&work, &|| false)))
}
unsafe fn work(inner: &Inner, last: &mut Last, job: Job) {
    match &job {
        Job::Weigh(path, settings) => {
            let Ok(source) = last.get(path) else { return };
            // Kommt etwas Neueres, ist das hier egal.
            if let Ok(made) = job::make(source, settings, &|work| unsafe { spread(work, &|| inner.is_waiting()) }) {
                inner.say(Done::Weighed(job, made.data.len() as u64));
            }
        }
        Job::Zoom { path, part, times, method, quality } => {
            let Ok(source) = last.get(path) else { return };
            let shot = |times: i32| job::sample(source, part, times, *method).map(|pixels| Pixels((part.width() * times, part.height() * times), pixels));
            let (Some(before), Some(after)) = (shot(1), shot(*times)) else { return };
            let points = after.1.len() as u64;
            let weigh = |format| file::write(&after.1, after.0, format, *quality, Extras::default()).map_or(0, |data| data.len() as u64 * 1000 / points.max(1));
            let weight = [weigh(Format::Jpeg), weigh(Format::Png)];
            inner.say(Done::Zoomed { job, before, after, weight });
        }
        Job::Save { paths, settings, copy } => {
            let (mut saved, mut failed, mut place) = (0, vec![], None);
            for (at, path) in paths.iter().enumerate() {
                if inner.stop.load(Relaxed) {
                    break;
                }
                inner.say(Done::Progress(at, paths.len()));
                match save(inner, last, path, settings, *copy) {
                    Ok(Some(new)) => (saved, place) = (saved + 1, Some(new)),
                    Ok(None) => break,
                    Err(why) => failed.push((path.rsplit('\\').next().unwrap_or(path).into(), why)),
                }
            }
            last.0 = None;
            inner.say(Done::Finished { saved, failed, place });
        }
        _ => {}
    }
}
/// `None`: abgebrochen
unsafe fn save(inner: &Inner, last: &mut Last, path: &str, settings: &Settings, copy: bool) -> Result<Option<String>, String> {
    let source = last.get(path)?;
    let made = job::make(source, settings, &|work| unsafe { spread(work, &|| inner.stop.load(Relaxed)) });
    if inner.stop.load(Relaxed) {
        return Ok(None);
    }
    let made = made.map_err(|fault| match fault {
        Fault::Wish => "Die Größe geht so nicht.",
        Fault::TooLarge => "Das Bild würde zu groß.",
        Fault::Write => "In diesem Format geht die Größe nicht.",
    })?;
    let (folder, name) = path.rsplit_once('\\').unwrap_or((".", path));
    let taken = |name: &str| unsafe { GetFileAttributesW(wide(&format!(r"{folder}\{name}")).as_ptr()) } != u32::MAX;
    if copy {
        let to = format!(r"{folder}\{}", job::copy_name(name, made.size, made.format, &taken));
        files::write(&to, &made.data).map_err(reason)?;
        return Ok(Some(to));
    }
    // Erst liegt das neue Bild sicher da, dann geht das alte in den Papierkorb.
    let stem = name.rsplit_once('.').map_or(name, |parts| parts.0);
    let new = format!("{stem}.{}", job::ending(name, made.format));
    if !new.eq_ignore_ascii_case(name) && taken(&new) {
        return Err(format!("{new} gibt es hier schon."));
    }
    let spare = format!(r"{folder}\{}", job::copy_name(name, made.size, made.format, &taken));
    files::write(&spare, &made.data).map_err(reason)?;
    let units: Vec<u16> = path.encode_utf16().collect();
    if papierkorb::throw(&units).is_err() {
        files::remove(&spare);
        return Err("Hier gibt es keinen Papierkorb. Speichere es als Kopie.".into());
    }
    let to = format!(r"{folder}\{new}");
    // Bleibt der alte Name belegt, liegt das Bild unter dem neuen da, verloren ist nichts.
    Ok(Some(if MoveFileExW(wide(&spare).as_ptr(), wide(&to).as_ptr(), 0) != 0 { to } else { spare }))
}
fn reason(code: u32) -> String {
    match code {
        2 | 3 => "Die Datei gibt es nicht mehr.",
        5 => "Dafür fehlen die Rechte.",
        8 => "Der Speicher reicht nicht.",
        19 => "Der Datenträger lässt sich nur lesen.",
        32 | 33 => "Die Datei ist noch geöffnet.",
        112 => "Der Datenträger ist voll.",
        223 => "Die Datei ist zu groß.",
        _ => return format!("Das ging nicht. Fehler {code}"),
    }.into()
}

/// Was alle Prozessoren zusammen abarbeiten
struct Share<'a> {
    work: &'a Work<'a>,
    next: AtomicI32,
    bands: Mutex<Vec<(i32, Vec<u32>)>>,
    stop: &'a dyn Fn() -> bool,
}
impl Share<'_> {
    fn take(&self) {
        loop {
            let from = self.next.fetch_add(BAND, Relaxed);
            if from >= self.work.size().1 || (self.stop)() {
                return;
            }
            let band = self.work.band(from, from + BAND);
            self.bands.lock().push((from, band));
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn help(share: u64) -> u32 {
    (*(share as *const Share)).take();
    0
}
/// Rechnet das ganze Bild. Bricht jemand ab, kommt weniger zurück.
unsafe fn spread(work: &Work, stop: &dyn Fn() -> bool) -> Vec<u32> {
    let share = Share { work, next: AtomicI32::new(0), bands: Mutex::new(vec![]), stop };
    let bands = (work.size().1 / BAND) as u32;
    let threads: Vec<u64> = (0..GetActiveProcessorCount(0xffff).clamp(1, 32).min(bands + 1) - 1)
        .map(|_| CreateThread(0, 0, help, &raw const share as u64, 0, core::ptr::null_mut())).filter(|&thread| thread != 0).collect();
    share.take();
    // Vorher darf hier nichts verschwinden, die anderen lesen noch daraus.
    for thread in threads {
        WaitForSingleObject(thread, u32::MAX);
        CloseHandle(thread);
    }
    let mut bands = core::mem::take(&mut *share.bands.lock());
    bands.sort_unstable_by_key(|band| band.0);
    let mut all = Vec::with_capacity(bands.iter().map(|band| band.1.len()).sum());
    for (_, band) in bands {
        all.extend_from_slice(&band);
    }
    all
}
