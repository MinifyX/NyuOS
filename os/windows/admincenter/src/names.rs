// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Bereiche „Umgebungsvariablen“ und „Hosts-Datei“. Beide zeichnet `umgebungsblatt` in einem eigenen Fenster in diesem hier. Gelesen und
//! geschrieben wird in einem Helfer: Ein Ordner im Suchpfad kann auf einem Laufwerk im Netz liegen, und das antwortet manchmal lange nicht.
use alloc::{boxed::Box, collections::VecDeque, format, string::String, sync::Arc, vec, vec::Vec};
use client::Mutex;
use core::ptr::null;
use grafik::{Rect, Surface, TextCache};
use gui::{wide, PostMessageW};
use rahmen::{clip, files, window::{self, Held, Look, Part, Pointer, Program, Setup, Style}, Host};
use umgebungsblatt::{state::{Pair, CHANGED}, Act, Job, Kind, Loaded, Order, State};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn ExpandEnvironmentStringsW(text: *const u16, target: *mut u16, size: u32) -> u32;
    fn GetEnvironmentStringsW() -> *mut u16;
    fn FreeEnvironmentStringsW(all: *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, key: *mut u64) -> u32;
    fn RegCreateKeyExW(parent: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, key: *mut u64, new: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHBrowseForFolderW(request: *const [u64; 8]) -> *mut u8;
    fn SHGetPathFromIDListW(list: *const u8, path: *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(place: *mut u8);
}
const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const READ: u32 = 0x20019;
const WRITE: u32 = 0x20006;
const TEXT: u32 = 1;
const EXPANDED: u32 = 2;
const MISSING: u32 = 2;
const MORE: u32 = 234;
const HOSTS: &str = r"C:\Windows\System32\drivers\etc\hosts";
/// Mehr liest auch die Namensauflösung nicht.
const MOST: u64 = 4 << 20;

fn place(all: bool) -> (u64, Vec<u16>) {
    if all { (MACHINE, wide(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")) } else { (USER, wide("Environment")) }
}
unsafe fn variables(all: bool) -> Vec<(String, String)> {
    let (parent, name) = place(all);
    let mut key = 0;
    if RegOpenKeyExW(parent, name.as_ptr(), 0, READ, &mut key) != 0 {
        return vec![];
    }
    let (mut list, mut data) = (vec![], vec![0u16; 1024]);
    let mut index = 0;
    loop {
        let (mut name, mut length, mut kind, mut size) = ([0u16; 512], 512, 0, 2 * data.len() as u32);
        match RegEnumValueW(key, index, name.as_mut_ptr(), &mut length, 0, &mut kind, data.as_mut_ptr().cast(), &mut size) {
            0 => {
                let text: Vec<u16> = data[..(size as usize / 2).min(data.len())].iter().copied().take_while(|&unit| unit != 0).collect();
                if matches!(kind, TEXT | EXPANDED) && length > 0 {
                    list.push((String::from_utf16_lossy(&name[..length as usize]), String::from_utf16_lossy(&text)));
                }
                index += 1;
            }
            // Zu wenig Platz, derselbe Wert noch einmal
            MORE if data.len() < 1 << 20 => data.resize((2 * data.len()).max(size as usize / 2 + 1), 0),
            _ => break,
        }
    }
    RegCloseKey(key);
    list
}
unsafe fn change(all: bool, old: &Pair, new: &Pair) -> Result<(), u32> {
    let (parent, path) = place(all);
    let mut key = 0;
    let checked = |code: u32| if code == 0 { Ok(()) } else { Err(code) };
    checked(RegCreateKeyExW(parent, path.as_ptr(), 0, 0, 0, WRITE, 0, &mut key, &mut 0))?;
    let mut result = Ok(());
    if let Some((name, value)) = new {
        let data = wide(value);
        result = checked(RegSetValueExW(key, wide(name).as_ptr(), 0, if value.contains('%') { EXPANDED } else { TEXT }, data.as_ptr().cast(), 2 * data.len() as u32));
    }
    // Erst wenn die neue steht, geht die alte. Groß und klein ist dieselbe.
    if let Some((name, _)) = old.as_ref().filter(|old| result.is_ok() && new.as_ref().is_none_or(|new| new.0.to_lowercase() != old.0.to_lowercase())) {
        result = checked(match RegDeleteValueW(key, wide(name).as_ptr()) { MISSING => 0, code => code });
    }
    RegCloseKey(key);
    result
}
/// Alte Dateien sind manchmal nicht in UTF-8. Dann steht jedes Byte für ein Zeichen.
fn decoded(data: Vec<u8>) -> String {
    String::from_utf8(data).unwrap_or_else(|error| error.as_bytes().iter().map(|&byte| char::from(byte)).collect())
}
unsafe fn hosts() -> Result<String, u32> {
    match files::read(HOSTS, MOST) {
        Ok(data) => Ok(decoded(data)),
        // Ohne Datei ist sie leer.
        Err(2 | 3) => Ok(String::new()),
        Err(code) => Err(code),
    }
}
unsafe fn write_hosts(old: &str, new: &str) -> Result<(), u32> {
    if hosts()? != old {
        return Err(CHANGED);
    }
    if !old.is_empty() {
        files::write(&format!("{HOSTS}.sicher"), old.as_bytes())?;
    }
    files::write(HOSTS, new.as_bytes())
}
unsafe fn is_folder(path: &str) -> bool {
    let (from, mut full) = (wide(path), vec![0u16; 4096]);
    let size = ExpandEnvironmentStringsW(from.as_ptr(), full.as_mut_ptr(), full.len() as u32);
    let found = GetFileAttributesW(if size == 0 || size as usize > full.len() { from.as_ptr() } else { full.as_ptr() });
    found != u32::MAX && found & 0x10 != 0
}
unsafe fn known() -> Vec<(String, String)> {
    let all = GetEnvironmentStringsW();
    if all.is_null() {
        return vec![];
    }
    let (mut list, mut at) = (vec![], all);
    while *at != 0 {
        let length = (0..).take_while(|&i| *at.add(i) != 0).count();
        let line = String::from_utf16_lossy(core::slice::from_raw_parts(at, length));
        list.extend(line.split_once('=').map(|(name, value)| (name.into(), value.into())));
        at = at.add(length + 1);
    }
    FreeEnvironmentStringsW(all);
    list
}

enum Done {
    Answer(Order, Result<(), u32>, Option<Loaded>),
    Folder(String, bool),
}
struct Inner {
    kind: Kind,
    tasks: Mutex<VecDeque<Order>>,
    done: Mutex<Vec<Done>>,
    wake: u64,
    window: Mutex<u64>,
}
struct Page {
    state: State,
    inner: Arc<Inner>,
    parent: u64,
}
unsafe fn load(kind: Kind) -> Option<Loaded> {
    Some(match kind {
        Kind::Vars => Loaded { own: variables(false), all: variables(true), hosts: String::new() },
        Kind::Hosts => Loaded { hosts: hosts().ok()?, ..Loaded::default() },
    })
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    loop {
        let task = inner.tasks.lock().pop_front();
        let Some(order) = task else {
            WaitForSingleObject(inner.wake, u32::MAX);
            continue;
        };
        let done = match &order {
            Order::Check(folder) => Done::Folder(folder.clone(), is_folder(folder)),
            _ => {
                let answer = match &order {
                    Order::Var { all, old, new } => change(*all, old, new),
                    Order::Hosts { old, new } => write_hosts(old, new),
                    _ => Ok(()),
                };
                Done::Answer(order, answer, load(inner.kind))
            }
        };
        inner.done.lock().push(done);
        // WM_TIMER: Danach arbeitet das Fenster weiter.
        PostMessageW(*inner.window.lock(), 0x113, 0, 0);
    }
}
unsafe fn ask_folder(window: u64) -> Option<String> {
    let title = wide("Ordner für den Suchpfad");
    // BIF_RETURNONLYFSDIRS, BIF_NEWDIALOGSTYLE
    let list = SHBrowseForFolderW(&[window, 0, 0, title.as_ptr() as u64, 0x41, 0, 0, 0]);
    if list.is_null() {
        return None;
    }
    let mut path = [0u16; 264];
    let good = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
    CoTaskMemFree(list);
    let length = path.iter().position(|&unit| unit == 0).unwrap_or(0);
    (good && length > 0).then(|| String::from_utf16_lossy(&path[..length]))
}
impl Page {
    unsafe fn job(&mut self, window: u64, job: Job) {
        match job {
            Job::Order(order) => {
                let mut tasks = self.inner.tasks.lock();
                // Nachsehen reicht einmal.
                if !tasks.contains(&order) {
                    tasks.push_back(order);
                }
                drop(tasks);
                SetEvent(self.inner.wake);
            }
            Job::Browse => if let Some(folder) = ask_folder(window) {
                self.state.browsed(folder);
            },
            Job::Copy(text) => _ = clip::copy(window, &text),
            Job::Paste => self.state.insert(&clip::paste(window)),
            Job::Leave => _ = PostMessageW(self.parent, crate::firewall::LEAVE, 0, 0),
            Job::Elevate => _ = PostMessageW(self.parent, crate::tasks::ELEVATE, 0, 0),
        }
    }
}
impl Program for Page {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        (self.state.base.scale, self.state.base.tint) = (look.scale, look.tint);
        self.state.draw(image, cache);
    }
    fn part(&self, _x: i32, _y: i32) -> Part {
        Part::Inside
    }
    fn point_at(&mut self, _part: Option<Part>) {}
    fn press(&mut self, x: i32, y: i32, _held: Held) {
        self.state.press(x, y);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.state.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.state.hover(x, y)
    }
    fn leave(&mut self) {
        self.state.base.hot = None::<Act>;
    }
    fn wheel(&mut self, delta: i32, x: i32, _y: i32, _held: Held) {
        self.state.wheel(delta, x);
    }
    fn key(&mut self, code: u32, held: Held) -> bool {
        // Alt gehört dem Fenster darüber.
        !held.alt && self.state.key(code, held.ctrl, held.shift)
    }
    fn letter(&mut self, c: char) {
        self.state.insert(c.encode_utf8(&mut [0; 4]));
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if matches!(self.state.base.at(x, y), Some(Act::Field(_))) && self.state.may_change() { Pointer::Text } else { Pointer::Arrow }
    }
    fn set_time(&mut self, now: u64) {
        self.state.set_time(now);
    }
    fn next(&self) -> u32 {
        self.state.base.next()
    }
    fn work(&mut self, window: u64) {
        unsafe {
            *self.inner.window.lock() = window;
            self.state.alone = gui::size(self.parent).right < crate::ui::NARROW;
            let done = core::mem::take(&mut *self.inner.done.lock());
            for one in done {
                match one {
                    Done::Answer(order, answer, data) => self.state.answered(order, answer, data),
                    Done::Folder(folder, there) => self.state.found(&folder, there),
                }
            }
            for job in core::mem::take(&mut self.state.jobs) {
                self.job(window, job);
            }
        }
    }
}
unsafe fn open(kind: Kind, parent: u64, place: Rect) -> u64 {
    let inner = Arc::new(Inner { kind, tasks: Mutex::new(VecDeque::new()), done: Mutex::new(Vec::new()), wake: CreateEventW(0, 0, 0, null()), window: Mutex::new(0) });
    let own = Box::into_raw(Box::new(inner.clone()));
    let thread = CreateThread(0, 0, run, own as u64, 0, 0);
    if thread == 0 {
        drop(Box::from_raw(own));
        return 0;
    }
    CloseHandle(thread);
    let (class, name) = if kind == Kind::Vars { ("NyuUmgebung", "Umgebungsvariablen") } else { ("NyuHosts", "Hosts-Datei") };
    let setup = Setup { class, name, size: (400, 300), least: (0, 0), drops: false, prepare: |line| line };
    let mut state = State::new(kind, crate::user::is_admin());
    state.known = known();
    window::open(&setup, Host::new(), Style::Inside(parent, place), Box::new(Page { state, inner, parent }), "")
}
/// Legt die Seite in das Fenster, 0 = es ging nicht.
pub unsafe fn open_variables(parent: u64, place: Rect) -> u64 {
    open(Kind::Vars, parent, place)
}
pub unsafe fn open_hosts(parent: u64, place: Rect) -> u64 {
    open(Kind::Hosts, parent, place)
}
