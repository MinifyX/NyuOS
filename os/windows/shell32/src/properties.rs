// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster „Eigenschaften“ für Dateien, Ordner und Laufwerke. Jedes läuft in einem eigenen Thread, das Programm macht so lange weiter.
//! Fehlt für eine Änderung ein Recht, erledigt sie „Dateien“ als Administrator, vorher fragt NyuOS nach.
use crate::{art, info, rights::{self, Rights}, ui::{self, Font, Ui, LEFT}, with};
use alloc::{boxed::Box, format, string::String, sync::Arc, vec::Vec};
use base::text::{from_utf16, slice};
use client::{kernel32::*, last_error, NO_HANDLE};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}};
use dateiart::Kind;
use grafik::{theme::*, Rect};
use gui::*;
use ordner::{exif, names::{self, number, same, size as bytes_text}};
use papierkorb::{delete, ended, join, search, size_of, Path};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn SetVolumeLabelW(root: *const u16, name: *const u16) -> i32;
    fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
    fn GetDiskFreeSpaceW(root: *const u16, sectors: *mut u32, bytes: *mut u32, free: *mut u32, all: *mut u32) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_size: u32, serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u16,
        system_size: u32) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: u64) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [nt::Word; 7], window: u64, first: u32, last: u32) -> i32;
    fn TranslateMessage(message: *const [nt::Word; 7]) -> i32;
    fn DispatchMessageW(message: *const [nt::Word; 7]) -> i64;
    fn PostQuitMessage(code: i32);
    fn CreatePopupMenu() -> u64;
    fn AppendMenuW(menu: u64, flags: u32, number: u64, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, reserved: i32, window: u64, area: *const Rect) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
    fn NyuSetMenuLook(menu: u64, tiles: u32) -> i32;
    fn ClientToScreen(window: u64, point: *mut grafik::Point) -> i32;
    fn SetForegroundWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn BitBlt(target: u64, x: i32, y: i32, width: i32, height: i32, source: u64, from_x: i32, from_y: i32, mode: u32) -> i32;
}
#[bridge::import]
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, unused: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, unused: u32, size: u32, data: *mut u8) -> i32;
    fn VerQueryValueW(data: *const u8, name: *const u16, value: *mut *const u16, length: *mut u32) -> i32;
}

const CLASS: &str = "NyuOS.Eigenschaften";
/// Etwas aus dem Hintergrund ist da.
const FOUND: u32 = 0x8001;
const PROGRAM: &str = r"C:\Programme\Dateien.exe";
const READ_ONLY: u32 = 1;
const HIDDEN: u32 = 2;
const FOLDER: u32 = 0x10;
const LINK: u32 = 0x400;
const ACCESS_DENIED: u32 = 5;
const PAGES: [&str; 3] = ["Allgemein", "Details", "Rechte"];
const EDGE: i32 = 22;
const LINE: i32 = 35;
const BLUE: u32 = 0x2f8fe0;
pub static TINT: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Name,
    Page(usize),
    /// Mit welchem Programm es aufgeht
    With,
    /// Schreibgeschützt, versteckt
    Flag(usize),
    /// Zeile und Spalte der Rechte
    Right(usize, usize),
    Add,
    More,
    Own,
    Clean,
    Check,
    Cancel,
    Save,
}
#[derive(Default, Clone, Copy)]
struct Sum {
    bytes: u64,
    used: u64,
    files: u64,
    folders: u64,
    /// Ordner, die sich nicht lesen ließen
    closed: u64,
}
enum Found {
    Sum(Sum, bool),
    /// Was unter den Knöpfen eines Laufwerks steht
    Note(String, bool),
}
pub struct App {
    pub hot: Option<Action>,
    pub focus: Action,
    pub keys: bool,
    pub fonts: [u64; 3],
    field: u64,
    paths: Vec<Path>,
    drive: bool,
    folder: bool,
    kind: Kind,
    icon: u64,
    title: String,
    /// Name, wie er jetzt ist. Bei mehreren leer
    name: String,
    page: usize,
    /// `None`: bei manchen ja, bei manchen nein
    flags: [Option<bool>; 2],
    first: [Option<bool>; 2],
    general: Vec<(&'static str, String)>,
    details: Vec<(&'static str, String)>,
    with: Option<String>,
    sum: Sum,
    counted: bool,
    space: (u64, u64),
    rights: Option<Rights>,
    scroll: i32,
    more: bool,
    note: String,
    working: bool,
    stop: Arc<AtomicBool>,
}

fn text(path: &[u16]) -> String {
    from_utf16(path).collect()
}
fn date(time: u64) -> String {
    let (mut local, mut parts) = (0, [0u16; 8]);
    if time == 0 || unsafe { FileTimeToLocalFileTime(&time, &mut local) == 0 || FileTimeToSystemTime(&local, &mut parts) == 0 } {
        return "Unbekannt".into();
    }
    let [year, month, _, day, hour, minute, ..] = parts;
    format!("{day:02}.{month:02}.{year}, {hour:02}:{minute:02}")
}
fn count(count: u64, one: &str, many: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{} {many}", number(count)) }
}
fn reason(error: u32) -> &'static str {
    match error {
        2 | 3 => "Das gibt es nicht mehr.",
        5 => "Dafür fehlen die Rechte.",
        19 => "Der Datenträger lässt sich nur lesen.",
        32 | 33 => "Es ist noch geöffnet.",
        80 | 183 => "Den Namen gibt es schon.",
        87 | 123 | 154 => "Der Name geht nicht.",
        111 | 206 => "Der Pfad wird zu lang.",
        _ => "Das ließ sich nicht ändern.",
    }
}
unsafe fn found(path: &[u16]) -> Option<client::Found> {
    let mut found = client::Found::EMPTY;
    let handle = FindFirstFileW(ended(path).as_ptr(), &mut found);
    if handle == NO_HANDLE {
        return None;
    }
    FindClose(handle);
    Some(found)
}
fn spawn(work: Box<dyn FnOnce() + Send>) {
    unsafe extern "system" fn run(work: nt::Word) -> u32 {
        Box::from_raw(work as *mut Box<dyn FnOnce() + Send>)();
        0
    }
    let work = Box::into_raw(Box::new(work));
    let thread = unsafe { CreateThread(0, 0, run, work as u64, 0, 0) };
    if thread == 0 {
        drop(unsafe { Box::from_raw(work) });
    } else {
        unsafe { CloseHandle(thread) };
    }
}
/// `false`: Das Fenster gibt es nicht mehr.
fn post(window: u64, found: Found) -> bool {
    let found = Box::into_raw(Box::new(found));
    let good = unsafe { PostMessageW(window, FOUND, 0, found as i64) } != 0;
    if !good {
        drop(unsafe { Box::from_raw(found) });
    }
    good
}

/// Eine Änderung. Als Befehlszeile sind es immer drei Teile: was, wo und der Wert.
enum Step {
    /// Diese Merkmale setzen, diese wegnehmen
    Attributes(Path, u32, u32),
    Rename(Path, Path),
    Label(Path, Path),
    /// Nur wer sich ändert, mit den neuen Rechten
    Rights(Path, Vec<(Vec<u8>, u32)>),
    Owner(Path, Vec<u8>),
}
/// Merkmale, wie sie auf der Karte stehen: `+versteckt` setzt eines, `-versteckt` nimmt es weg.
const FLAGS: [(&str, u32); 2] = [("schreibgeschützt", READ_ONLY), ("versteckt", HIDDEN)];
impl Step {
    fn line(&self) -> String {
        let (what, path, value) = match self {
            Step::Attributes(path, set, clear) => ("merkmale", path, FLAGS.iter().filter_map(|(name, flag)| match (set & flag, clear & flag) {
                (0, 0) => None,
                (0, _) => Some(format!("-{name}")),
                _ => Some(format!("+{name}")),
            }).collect::<Vec<_>>().join(" ")),
            Step::Rename(path, to) => ("name", path, text(to)),
            Step::Label(path, to) => ("laufwerk", path, text(to)),
            Step::Rights(path, list) => ("rechte", path, rights::describe(list)),
            Step::Owner(path, sid) => ("besitzer", path, rights::who(sid)),
        };
        format!(" {what} \"{}\" \"{value}\"", text(path))
    }
    fn read(what: &[u16], path: &[u16], value: &[u16]) -> Option<Step> {
        let path = path.to_vec();
        Some(match text(what).as_str() {
            "merkmale" => {
                let (mut set, mut clear) = (0, 0);
                for word in text(value).split(' ') {
                    let flag = FLAGS.iter().find(|flag| word.get(1..) == Some(flag.0))?.1;
                    *(match word.as_bytes()[0] {
                        b'+' => &mut set,
                        b'-' => &mut clear,
                        _ => return None,
                    }) |= flag;
                }
                Step::Attributes(path, set, clear)
            }
            "name" => Step::Rename(path, value.to_vec()),
            "laufwerk" => Step::Label(path, value.to_vec()),
            "rechte" => Step::Rights(path, rights::parse(&text(value))?),
            "besitzer" => Step::Owner(path, rights::sid_from(&text(value))?),
            _ => return None,
        })
    }
    unsafe fn run(&self) -> Result<(), u32> {
        let check = |done: i32| if done != 0 { Ok(()) } else { Err(last_error().max(1)) };
        match self {
            Step::Attributes(path, set, clear) => {
                let old = GetFileAttributesW(ended(path).as_ptr());
                if old == u32::MAX {
                    return Err(last_error().max(1));
                }
                check(SetFileAttributesW(ended(path).as_ptr(), old & !clear | set))
            }
            Step::Rename(path, to) => check(MoveFileExW(ended(path).as_ptr(), ended(to).as_ptr(), 0)),
            Step::Label(path, to) => check(SetVolumeLabelW(ended(path).as_ptr(), ended(to).as_ptr())),
            Step::Rights(path, list) => {
                let attributes = GetFileAttributesW(ended(path).as_ptr());
                rights::apply(path, attributes != u32::MAX && attributes & 0x10 != 0, list)
            },
            Step::Owner(path, sid) => rights::set_owner(path, sid),
        }
    }
}
/// Führt Änderungen aus, die „Dateien“ mit höheren Rechten übergeben bekam. Zurück kommt, warum die erste nicht ging, oder 0.
#[bridge::export]
pub unsafe extern "system" fn NyuChangeProperties(line: *const u16) -> u32 {
    let parts = quoted(slice(line));
    if parts.is_empty() || parts.len() % 3 != 0 {
        return 87;
    }
    let Some(steps) = parts.chunks_exact(3).map(|part| Step::read(&part[0], &part[1], &part[2])).collect::<Option<Vec<_>>>() else { return 87 };
    steps.iter().find_map(|step| step.run().err()).unwrap_or(0)
}
/// Teile, die Anführungszeichen zusammenhalten. Ein `\` davor bedeutet nichts, anders als in `split`, denn hier stehen Pfade wie `C:\`.
fn quoted(line: &[u16]) -> Vec<Path> {
    let (mut all, mut part, mut inside, mut any) = (Vec::new(), Vec::new(), false, false);
    for &c in line.iter().chain(&[32]) {
        match c {
            34 => (inside, any) = (!inside, true),
            32 if !inside => {
                if any || !part.is_empty() {
                    all.push(core::mem::take(&mut part));
                }
                any = false;
            }
            c => part.push(c),
        }
    }
    all
}
/// Als Administrator. `None`: Der Benutzer wollte nicht.
unsafe fn elevated(window: u64, steps: &[Step]) -> Option<Result<(), u32>> {
    let line: String = core::iter::once("/eigenschaften".into()).chain(steps.iter().map(Step::line)).collect();
    if line.encode_utf16().count() > 32_000 {
        return Some(Err(206));
    }
    let started = crate::open(Some(window), wide("runas").as_ptr(), wide(PROGRAM).as_ptr(), wide(&line).as_ptr(), null(), 1);
    let process = match started {
        Ok(process) => process,
        Err(with::CANCELLED) => return None,
        Err(error) => return Some(Err(error)),
    };
    WaitForSingleObject(process, u32::MAX);
    let mut code = 1;
    GetExitCodeProcess(process, &mut code);
    CloseHandle(process);
    Some(if code == 0 { Ok(()) } else { Err(code) })
}

/// Zählt alles in diesen Ordnern. `false`: Das Fenster ist zu.
unsafe fn sum(window: u64, paths: &[Path], cluster: u64, stop: &AtomicBool) {
    let (mut sum, mut last) = (Sum::default(), GetTickCount64());
    let mut open: Vec<Path> = Vec::new();
    let add = |sum: &mut Sum, open: &mut Vec<Path>, path: Path, one: &client::Found| {
        if one.attributes & FOLDER == 0 {
            sum.files += 1;
            sum.bytes += size_of(one);
            sum.used += size_of(one).next_multiple_of(cluster);
        } else {
            sum.folders += 1;
            // Hinter einem Verweis liegt etwas, das woanders schon zählt.
            if one.attributes & LINK == 0 {
                open.push(path);
            }
        }
    };
    for path in paths {
        if let Some(one) = found(path) {
            add(&mut sum, &mut open, path.clone(), &one);
        }
    }
    while let Some(folder) = open.pop() {
        if stop.load(Relaxed) {
            return;
        }
        let all = search(&join(&folder, &[42]));
        // Auch ein leerer Ordner nennt sich selbst.
        if all.is_empty() && last_error() == ACCESS_DENIED {
            sum.closed += 1;
        }
        for one in &all {
            add(&mut sum, &mut open, join(&folder, one.name()), one);
        }
        if GetTickCount64() - last > 250 {
            last = GetTickCount64();
            if !post(window, Found::Sum(sum, false)) {
                return;
            }
        }
    }
    post(window, Found::Sum(sum, true));
}
/// Liest jeden Ordner und jede Datei einmal ganz. Was dabei scheitert, ist beschädigt. Repariert wird nichts.
unsafe fn verify(window: u64, root: Path, stop: &AtomicBool) {
    let (mut open, mut buffer) = (alloc::vec![root], alloc::vec![0u8; 1 << 18]);
    let (mut files, mut closed, mut last) = (0u64, 0u64, 0);
    let mut broken: Vec<Path> = Vec::new();
    while let Some(folder) = open.pop() {
        let mut one = client::Found::EMPTY;
        let handle = FindFirstFileW(ended(&join(&folder, &[42])).as_ptr(), &mut one);
        if handle == NO_HANDLE {
            match last_error() {
                ACCESS_DENIED => closed += 1,
                2 => {}
                _ => broken.push(folder),
            }
            continue;
        }
        loop {
            let path = join(&folder, one.name());
            if matches!(one.name(), [46] | [46, 46]) || one.attributes & LINK != 0 {
            } else if one.attributes & FOLDER != 0 {
                open.push(path);
            } else {
                files += 1;
                // GENERIC_READ, alles erlaubt, OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN
                let file = CreateFileW(ended(&path).as_ptr(), 0x8000_0000, 7, 0, 3, 0x800_0000, 0);
                if file == NO_HANDLE {
                    // Kein Recht, oder jemand anderes hat sie gerade für sich.
                    if matches!(last_error(), ACCESS_DENIED | 32) { closed += 1 } else { broken.push(path) }
                } else {
                    loop {
                        if stop.load(Relaxed) {
                            CloseHandle(file);
                            FindClose(handle);
                            return;
                        }
                        let mut count = 0;
                        if ReadFile(file, buffer.as_mut_ptr(), buffer.len() as u32, &mut count, 0) == 0 {
                            if matches!(last_error(), 33) { closed += 1 } else { broken.push(path) }
                            break;
                        }
                        if count == 0 {
                            break;
                        }
                    }
                    CloseHandle(file);
                }
                if GetTickCount64() - last > 200 {
                    last = GetTickCount64();
                    post(window, Found::Note(format!("{} geprüft …", count_files(files)), false));
                }
            }
            if FindNextFileW(handle, &mut one) == 0 {
                if last_error() != 18 {
                    broken.push(folder);
                }
                break;
            }
        }
        FindClose(handle);
    }
    let mut note = match &broken[..] {
        [] => format!("Keine Fehler gefunden, {} gelesen.", count_files(files)),
        [one] => format!("Beschädigt: {}", text(one)),
        [one, rest @ ..] => format!("Beschädigt: {} und {}", text(one), count(rest.len() as u64, "weiterer Eintrag", "weitere Einträge")),
    };
    if closed > 0 {
        note += &format!(" {} nicht zugänglich.", if closed == 1 { "1 Eintrag war".into() } else { format!("{} Einträge waren", number(closed)) });
    }
    post(window, Found::Note(note, true));
}
fn count_files(files: u64) -> String {
    count(files, "Datei", "Dateien")
}
/// Alte Dateien im eigenen Ordner für Vorübergehendes. Was jünger als ein Tag ist, braucht vielleicht noch jemand.
unsafe fn clean(folder: &[u16], remove: bool) -> u64 {
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    let mut freed = 0;
    for one in search(&join(folder, &[42])) {
        let path = join(folder, one.name());
        if one.attributes & (FOLDER | LINK) == FOLDER {
            freed += clean(&path, remove);
            if remove {
                RemoveDirectoryW(ended(&path).as_ptr()); // geht nur, wenn er leer ist
            }
        } else if one.attributes & LINK == 0 && now.saturating_sub(stamp(&one, 4)) > 24 * 3600 * 10_000_000 && (!remove || delete(&path).is_ok()) {
            freed += size_of(&one);
        }
    }
    freed
}
/// Zeit ab dieser Stelle: 0 erstellt, 2 geöffnet, 4 geändert
fn stamp(one: &client::Found, at: usize) -> u64 {
    u64::from(one.times[at + 1]) << 32 | u64::from(one.times[at])
}
/// Angaben, die in einem Programm selbst stehen
unsafe fn version(path: &[u16]) -> Vec<(&'static str, String)> {
    let name = ended(path);
    let size = GetFileVersionInfoSizeW(name.as_ptr(), null_mut()).min(1 << 20);
    let mut data = alloc::vec![0u64; size.div_ceil(8) as usize];
    if size == 0 || GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
        return Vec::new();
    }
    let get = |name: &str| {
        let (mut value, mut length) = (null(), 0);
        (VerQueryValueW(data.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length) != 0).then_some((value, length))
    };
    let Some((languages, 4..)) = get(r"\VarFileInfo\Translation") else { return Vec::new() };
    let (language, page) = (languages.read_unaligned(), languages.add(1).read_unaligned());
    [("Beschreibung", "FileDescription"), ("Version", "FileVersion"), ("Produkt", "ProductName"), ("Firma", "CompanyName"), ("Copyright", "LegalCopyright")].iter()
        .filter_map(|&(shown, name)| {
            let (value, units) = get(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"))?;
            let value = text(core::slice::from_raw_parts(value, units as usize));
            let value = value.trim_end_matches('\0').trim();
            (!value.is_empty()).then(|| (shown, value.into()))
        }).collect()
}
/// Mit welchem Programm es aufgeht
unsafe fn opener(path: &[u16]) -> String {
    let Some(command) = assoc::command(assoc::Target::File(path), &[]) else { return "Noch keins gewählt".into() };
    let program = assoc::program(&command);
    if let Some(known) = assoc::applications().into_iter().find(|one| assoc::same(&one.program, program)) {
        return text(&known.name);
    }
    text(info::name(program))
}
fn marks(attributes: u32) -> String {
    let all: Vec<&str> = [(READ_ONLY, "Schreibgeschützt"), (HIDDEN, "Versteckt"), (4, "System"), (0x20, "Archiv"), (LINK, "Verweis"), (0x800, "Komprimiert"),
        (0x4000, "Verschlüsselt")].iter().filter(|one| attributes & one.0 != 0).map(|one| one.1).collect();
    if all.is_empty() { "Keine".into() } else { all.join(", ") }
}

impl App {
    /// `None`: Das gibt es nicht.
    unsafe fn new(paths: Vec<Path>, page: usize) -> Option<App> {
        let mut app = App { hot: None, focus: Action::Name, keys: false, fonts: [font(15, 600), font(20, 600), font(22, 600)], field: 0, drive: false, folder: false, kind: Kind::File,
            icon: 0, title: String::new(), name: String::new(), page, flags: [Some(false); 2], first: [Some(false); 2], general: Vec::new(), details: Vec::new(), with: None,
            sum: Sum::default(), counted: false, space: (0, 0), rights: None, scroll: 0, more: false, note: String::new(), working: false,
            stop: Arc::new(AtomicBool::new(false)), paths };
        app.read().then_some(app)
    }
    /// Liest alles neu, auch nach dem Speichern.
    unsafe fn read(&mut self) -> bool {
        (self.general, self.details, self.with, self.rights) = (Vec::new(), Vec::new(), None, None);
        match &self.paths[..] {
            [path] if path.len() == 3 && path[1..] == [58, 92] => {
                let path = path.clone();
                return self.read_drive(&path);
            }
            [path] => {
                let path = path.clone();
                self.read_one(&path)
            }
            _ => self.read_several(),
        }
    }
    unsafe fn read_drive(&mut self, path: &[u16]) -> bool {
        let root = ended(path);
        let (mut name, mut system, mut free, mut all) = ([0u16; 64], [0u16; 32], 0, 0);
        if GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), 64, null_mut(), null_mut(), null_mut(), system.as_mut_ptr(), 32) == 0
            || GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut all, null_mut()) == 0 {
            return false;
        }
        (self.drive, self.folder, self.kind) = (true, true, Kind::Disk);
        self.name = text(slice(name.as_ptr()));
        self.title = format!("Laufwerk {}", text(&path[..2]));
        self.space = (all, free);
        let kind = match GetDriveTypeW(root.as_ptr()) {
            2 => "Wechseldatenträger",
            4 => "Netzlaufwerk",
            5 => "CD oder DVD",
            6 => "Im Arbeitsspeicher",
            _ => "Eingebauter Datenträger",
        };
        self.general = alloc::vec![("Dateisystem", text(slice(system.as_ptr()))), ("Art", kind.into()), ("Frei", bytes_text(free))];
        true
    }
    unsafe fn read_one(&mut self, path: &[u16]) -> bool {
        let Some(one) = found(path) else { return false };
        let name = names::name(path).to_vec();
        (self.folder, self.kind) = (one.attributes & FOLDER != 0, Kind::of(&name, one.attributes & FOLDER != 0));
        (self.name, self.title) = (text(&name), text(&name));
        self.first = [Some(one.attributes & READ_ONLY != 0), Some(one.attributes & HIDDEN != 0)];
        self.flags = self.first;
        let link = (!self.folder && ordner::link::is_link(&name)).then(|| crate::read_link(path)).flatten();
        let program = matches!(self.kind, Kind::Program | Kind::Library);
        if let Some(link) = &link {
            self.general.push(("Ziel", [text(&link.target), text(&link.arguments)].join(" ").trim().into()));
        } else if self.folder || program {
            self.general.push(("Art", self.kind.text(&name)));
        } else {
            self.with = Some(opener(path));
            self.general.push(("Öffnen mit", String::new()));
        }
        self.general.push(("Ort", text(&names::parent(path).unwrap_or_default())));
        self.general.push(("Größe", String::new()));
        if self.folder {
            self.general.push(("Inhalt", String::new()));
        }
        self.general.extend([("Erstellt", date(stamp(&one, 0))), ("Geändert", date(stamp(&one, 4)))]);
        self.details = alloc::vec![("Art", if link.is_some() { "Verknüpfung".into() } else { self.kind.text(&name) })];
        if program {
            self.details.extend(version(path));
        }
        if self.kind == Kind::Picture {
            self.details.extend(taken(path).map(|taken| ("Aufgenommen", taken)));
        }
        // Davon merkt sich FAT nur den Tag.
        let opened = date(stamp(&one, 2)).split(',').next().unwrap_or_default().into();
        self.details.extend([("Zuletzt geöffnet", opened), ("Merkmale", marks(one.attributes))]);
        self.rights = Rights::read(path, self.folder);
        self.details.extend(self.rights.as_ref().map(|rights| ("Besitzer", rights.owner_name())));
        if self.kind == Kind::Program && self.icon == 0 {
            let mut icon: nt::Word = 0;
            info::ExtractIconExW(ended(path).as_ptr(), 0, &mut icon, null_mut(), 1);
            self.icon = client::sign(icon);
        }
        true
    }
    unsafe fn read_several(&mut self) -> bool {
        let all: Vec<_> = self.paths.iter().filter_map(|path| found(path)).collect();
        if all.is_empty() {
            return false;
        }
        self.title = count(all.len() as u64, "Eintrag", "Einträgen");
        self.first = [READ_ONLY, HIDDEN].map(|bit| {
            let on = all.iter().filter(|one| one.attributes & bit != 0).count();
            if on == 0 { Some(false) } else if on == all.len() { Some(true) } else { None }
        });
        self.flags = self.first;
        let folders = all.iter().filter(|one| one.attributes & FOLDER != 0).count();
        self.kind = if folders == all.len() { Kind::Folder } else { Kind::File };
        let mut kinds: Vec<String> = all.iter().map(|one| Kind::of(one.name(), one.attributes & FOLDER != 0).text(one.name())).collect();
        kinds.dedup();
        let parent = names::parent(&self.paths[0]).unwrap_or_default();
        let together = self.paths.iter().all(|path| names::parent(path).is_some_and(|other| same(&other, &parent)));
        self.general = alloc::vec![("Art", if let [one] = &kinds[..] { one.clone() } else { "Verschiedene".into() }),
            ("Ort", if together { text(&parent) } else { "Verschiedene Ordner".into() }), ("Größe", String::new()), ("Inhalt", String::new())];
        true
    }
    fn pages(&self) -> usize {
        if self.drive || self.paths.len() > 1 { 0 } else { PAGES.len() }
    }
    fn size_text(&self) -> String {
        let mut line = format!("{}, belegt {}", bytes_text(self.sum.bytes), bytes_text(self.sum.used));
        if !self.counted {
            line += " …";
        }
        line
    }
    fn inside_text(&self) -> String {
        // Der Ordner selbst zählt nicht zu seinem Inhalt, bei mehreren gehören sie alle dazu.
        let folders = self.sum.folders.saturating_sub(u64::from(self.paths.len() == 1));
        let mut line = format!("{}, {folders} Ordner", count_files(self.sum.files));
        if self.sum.closed > 0 {
            line += &format!(", {} nicht lesbar", self.sum.closed);
        }
        line
    }
    /// Platz des Felds für den Namen
    fn name_place(&self, client: Rect) -> Option<Rect> {
        (self.paths.len() == 1).then_some(Rect { left: 80, top: 26, right: client.right - EDGE, bottom: 58 })
    }

    fn view(&self, client: Rect, dc: u64) -> Ui<'_> {
        let mut ui = Ui::new(self, dc, client);
        (ui.left, ui.right) = (EDGE, client.right - EDGE);
        ui.fill(client, CANVAS);
        let sign = Rect::sized(EDGE, 20, 44, 44);
        if self.icon != 0 {
            ui.icon(self.icon, sign.left + 2, sign.top + 2, 40);
        } else if self.drive {
            ui.picture(sign, CANVAS, |canvas| art::lines(canvas, art::DRIVE, 0, 0, 44, BLUE));
        } else {
            ui.picture(sign, CANVAS, |canvas| dateiart::draw(canvas, self.kind, 0, 0, 44, ui::tint()));
        }
        if let Some(place) = self.name_place(client) {
            ui.item(place, Action::Name);
            ui.round(&place, CONTROL_RADIUS, SURFACE, if self.focus == Action::Name { ACCENT } else { CONTROL });
        } else {
            ui.write(Font::Title, Rect { left: 80, right: ui.right, ..sign }, INK, &count(self.paths.len() as u64, "Eintrag", "Einträge"), LEFT);
        }
        ui.y = 80;
        if self.pages() > 0 {
            let all: Vec<_> = PAGES.iter().enumerate().map(|(at, name)| (*name, Action::Page(at), at == self.page)).collect();
            let width: i32 = all.iter().map(|one| ui.measure(Font::Normal, one.0) + 24).sum();
            ui.segments(EDGE + width + 6, ui.y, &all);
            ui.y += 50;
        }
        if self.drive {
            self.view_space(&mut ui);
        }
        match if self.pages() > 0 { self.page } else { 0 } {
            0 => self.view_general(&mut ui),
            1 => self.facts(&mut ui, &self.details),
            _ => self.view_rights(&mut ui),
        }
        // Speichern und Abbrechen
        let save = Rect::sized(client.right - EDGE - ui.button_width("Speichern"), client.bottom - 52, ui.button_width("Speichern"), 32);
        ui.buttons(save.left - 8, save.top, &[("Abbrechen", Action::Cancel, false)]);
        ui.item(save, Action::Save);
        if ui.focused(Action::Save) {
            ui.round(&save.grown(3), CONTROL_RADIUS + 3, CANVAS, ACCENT);
        }
        ui.round(&save, CONTROL_RADIUS, if ui.hot(Action::Save) { grafik::mix(ACCENT, INK, 40) } else { ACCENT }, ACCENT);
        ui.write(Font::Normal, save, ON_ACCENT, "Speichern", ui::CENTER);
        ui
    }
    fn view_space(&self, ui: &mut Ui) {
        let (all, free) = self.space;
        let line = Rect::sized(EDGE, ui.y, ui.width(), 20);
        ui.write(Font::Section, line, INK, &format!("{} belegt", bytes_text(all - free.min(all))), LEFT);
        ui.write(Font::Normal, line, MUTED, &format!("von {}", bytes_text(all)), ui::RIGHT);
        let bar = Rect::sized(EDGE, ui.y + 28, ui.width(), 12);
        ui.round(&bar, 6, ELEVATED, ELEVATED);
        let part = ((all - free.min(all)) as u128 * bar.width() as u128 / all.max(1) as u128) as i32;
        if part > 0 {
            ui.round(&Rect { right: bar.left + part.max(12), ..bar }, 6, BLUE, BLUE);
        }
        ui.y += 56;
    }
    fn facts(&self, ui: &mut Ui, all: &[(&str, String)]) {
        for (at, (name, value)) in all.iter().enumerate() {
            let row = Rect::sized(EDGE, ui.y, ui.width(), LINE);
            if at > 0 {
                ui.fill(Rect { bottom: row.top + 1, ..row }, HAIRLINE);
            }
            ui.text(Rect { right: row.left + 126, ..row }, MUTED, name);
            let mut right = row.right;
            let value = match *name {
                "Größe" => self.size_text(),
                "Inhalt" => self.inside_text(),
                "Öffnen mit" => {
                    let width = ui.measure(Font::Normal, "Ändern") + 2;
                    ui.link(row.right - width, row.top + 3, Action::With, "Ändern");
                    right -= width + 12;
                    self.with.clone().unwrap_or_default()
                }
                _ => value.clone(),
            };
            ui.text(Rect { left: row.left + 130, right, ..row }, INK, &value);
            ui.y += LINE;
        }
    }
    fn view_general(&self, ui: &mut Ui) {
        self.facts(ui, &self.general);
        ui.y += 14;
        if self.drive {
            let clean = Rect::sized(EDGE, ui.y, ui.button_width("Aufräumen"), 32);
            ui.button(clean, Action::Clean, "Aufräumen", INK);
            let check = Rect::sized(clean.right + 8, ui.y, ui.button_width("Auf Fehler prüfen"), 32);
            ui.button(check, Action::Check, if self.working { "Prüfung beenden" } else { "Auf Fehler prüfen" }, INK);
            ui.y += 42;
            let width = ui.width();
            for line in ui.wrapped(&self.note, width).into_iter().take(3) {
                ui.text(Rect::sized(EDGE, ui.y, width, 21), MUTED, &line);
                ui.y += 21;
            }
            return;
        }
        let mut x = EDGE;
        for (at, name) in ["Schreibgeschützt", "Versteckt"].into_iter().enumerate() {
            let width = 27 + ui.measure(Font::Normal, name);
            let place = Rect::sized(x, ui.y, width + 2, 20);
            ui.item(place, Action::Flag(at));
            self.check(ui, x, ui.y + 1, Action::Flag(at), self.flags[at]);
            ui.text(Rect { left: x + 27, ..place }, INK, name);
            x += width + 22;
        }
    }
    /// Kästchen, 18 Punkte groß. Bei `None` steht ein Strich darin.
    fn check(&self, ui: &Ui, x: i32, y: i32, action: Action, on: Option<bool>) {
        let place = Rect::sized(x, y, 18, 18);
        if ui.focused(action) {
            ui.round(&place.grown(3), 8, SURFACE, ACCENT);
        }
        let full = on != Some(false);
        ui.round(&place, 5, if full { ACCENT } else { SURFACE }, if full { ACCENT } else { CONTROL });
        if on == Some(true) {
            ui.tick(&place);
        } else if full {
            const DASH: art::Lines = &[&[(45, 80), (115, 80)]];
            ui.picture(Rect::sized(x + 2, y + 2, 14, 14), ACCENT, |canvas| art::lines(canvas, DASH, 0, 0, 14, ON_ACCENT));
        }
    }
    fn view_rights(&self, ui: &mut Ui) {
        let Some(rights) = &self.rights else {
            return ui.paragraph("Wer das benutzen darf, lässt sich hier nicht sehen. Dafür fehlen die Rechte.");
        };
        let columns: &[&str] = if self.more { &["Lesen", "Ändern", "Vollzugriff"] } else { &["Lesen", "Ändern"] };
        let card = self.rights_card(ui.client, rights);
        ui.card(&card);
        let center = |at: usize| card.right - 62 - 90 * (columns.len() - 1 - at) as i32;
        let row = |y: i32| Rect { left: card.left + 16, right: card.right - 16, top: y, bottom: y + 36 };
        ui.text(row(card.top), MUTED, "Benutzer");
        for (at, name) in columns.iter().enumerate() {
            ui.write(Font::Normal, Rect { left: center(at) - 45, right: center(at) + 45, ..row(card.top) }, MUTED, name, ui::CENTER);
        }
        let list = Rect { top: card.top + 37, bottom: card.bottom - 1, ..card };
        ui.clip(Some(list));
        for (at, one) in rights.rows.iter().enumerate() {
            let line = row(card.top + 37 + 36 * at as i32 - self.scroll);
            ui.fill(Rect { bottom: line.top + 1, ..line }, HAIRLINE);
            ui.text(Rect { right: center(0) - 40, ..line }, INK, &one.name);
            for column in 0..columns.len() {
                let action = Action::Right(at, column);
                ui.item(Rect { left: center(column) - 20, right: center(column) + 20, ..line }, action);
                self.check(ui, center(column) - 9, line.top + 9, action, Some(one.has(column)));
            }
        }
        ui.clip(None);
        let mut x = EDGE;
        let more = if self.more { "Weniger" } else { "Erweitert" };
        for (name, action) in [("Benutzer hinzufügen", Action::Add), (more, Action::More), ("Besitz übernehmen", Action::Own)] {
            if action == Action::Own && (!self.more || rights.is_mine()) {
                continue;
            }
            let place = Rect::sized(x, card.bottom + 14, ui.button_width(name), 32);
            ui.button(place, action, name, INK);
            x = place.right + 8;
        }
    }
    /// So hoch wie ihr Inhalt, aber nie bis über die Knöpfe
    fn rights_card(&self, client: Rect, rights: &Rights) -> Rect {
        let height = (38 + 36 * rights.rows.len() as i32).min(client.bottom - 130 - 52 - 66).max(76);
        Rect::sized(EDGE, 130, client.right - 2 * EDGE, height)
    }
}

unsafe fn font(height: i32, weight: i32) -> u64 {
    let mut bytes = [0u8; 92];
    bytes[..4].copy_from_slice(&(-height).to_le_bytes());
    bytes[16..20].copy_from_slice(&weight.to_le_bytes());
    CreateFontIndirectW(bytes.as_ptr())
}
unsafe fn taken(path: &[u16]) -> Option<String> {
    let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return None;
    }
    let (mut data, mut count) = (alloc::vec![0u8; exif::MOST], 0);
    let good = ReadFile(file, data.as_mut_ptr(), data.len() as u32, &mut count, 0) != 0;
    CloseHandle(file);
    let [year, month, day, hour, minute, _] = exif::taken(data.get(..count as usize).filter(|_| good)?)?;
    Some(format!("{day:02}.{month:02}.{year}, {hour:02}:{minute:02}"))
}
unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn tell(window: u64, line: &str) {
    MessageBoxW(window, wide(line).as_ptr(), wide("Eigenschaften").as_ptr(), 0x30);
}
unsafe fn update(window: u64) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    if let Some(rights) = &app.rights {
        let card = app.rights_card(client, rights);
        app.scroll = app.scroll.clamp(0, (38 + 36 * rights.rows.len() as i32 - card.height()).max(0));
    }
    if let Some(place) = app.name_place(client) {
        SetWindowPos(app.field, 0, place.left + 8, place.top + 6, place.width() - 14, place.height() - 10, 0x54);
    }
    repaint(window);
}
unsafe fn count_all(window: u64) {
    let Some(app) = app(window) else { return };
    if app.drive {
        return;
    }
    let (paths, stop) = (app.paths.clone(), app.stop.clone());
    let (mut sectors, mut bytes) = (0, 0);
    let root: Path = paths[0].iter().copied().take(3).collect();
    let known = GetDiskFreeSpaceW(ended(&root).as_ptr(), &mut sectors, &mut bytes, null_mut(), null_mut()) != 0;
    let cluster = if known { u64::from(sectors) * u64::from(bytes) } else { 1 }.max(1);
    spawn(Box::new(move || unsafe { sum(window, &paths, cluster, &stop) }));
}
/// Speichert alles, was sich geändert hat. `false`: Etwas ging nicht, das Fenster bleibt offen.
unsafe fn save(window: u64) -> bool {
    let Some(app) = app(window) else { return false };
    let mut steps = Vec::new();
    if !app.drive {
        let changed = |on: bool| (0..2).filter(|&at| app.flags[at] != app.first[at] && app.flags[at] == Some(on)).map(|at| [READ_ONLY, HIDDEN][at]).sum::<u32>();
        let (set, clear) = (changed(true), changed(false));
        if set | clear != 0 {
            steps.extend(app.paths.iter().map(|path| Step::Attributes(path.clone(), set, clear)));
        }
    }
    if let [path] = &app.paths[..] {
        let name = text(&window_text(app.field));
        let name = name.trim();
        if app.drive && name != app.name {
            let short = name.encode_utf16().count() <= 11 && name.chars().all(|c| (' '..='~').contains(&c) && !"\"*+,./:;<=>?[\\]|".contains(c));
            if !short {
                tell(window, "Der Name eines Laufwerks hat höchstens 11 Zeichen, ohne Umlaute und Sonderzeichen.");
                return false;
            }
            steps.push(Step::Label(path.clone(), names::units(name)));
        }
        let mut now = path.clone();
        if !app.drive && name != app.name {
            if let Err(why) = names::check(name) {
                tell(window, why);
                return false;
            }
            now = join(&names::parent(path).unwrap_or_default(), &names::units(name));
            steps.push(Step::Rename(path.clone(), now.clone()));
        }
        if let Some(rights) = &app.rights {
            steps.extend(rights.new_owner().map(|sid| Step::Owner(now.clone(), sid)));
            let changes = rights.changes();
            if !changes.is_empty() {
                steps.push(Step::Rights(now.clone(), changes));
            }
        }
    }
    let mut result = Ok(());
    for (at, step) in steps.iter().enumerate() {
        result = step.run();
        if result == Err(ACCESS_DENIED) {
            match elevated(window, &steps[at..]) {
                Some(outcome) => result = outcome,
                None => return false,
            }
            break;
        }
        if result.is_err() {
            break;
        }
        let Some(app) = self::app(window) else { return false };
        // Scheitert danach noch etwas, geht es beim nächsten Versuch mit dem neuen Namen weiter.
        if let Step::Rename(_, to) = step {
            (app.paths[0], app.name) = (to.clone(), text(names::name(to)));
        }
    }
    match result {
        Ok(()) => true,
        Err(error) => {
            tell(window, reason(error));
            false
        }
    }
}
unsafe fn add_user(window: u64) {
    let Some(app) = app(window) else { return };
    let Some(rights) = &app.rights else { return };
    let others = rights.others();
    let place = app.view(size(window), 0).items.iter().find(|item| item.1 == Action::Add).map_or(Rect::default(), |item| item.0);
    let mut point = grafik::Point { x: place.left, y: place.bottom + 4 };
    ClientToScreen(window, &mut point);
    let menu = CreatePopupMenu();
    for (at, one) in others.iter().enumerate() {
        AppendMenuW(menu, 0, at as u64 + 1, wide(&one.name.replace('&', "&&")).as_ptr());
    }
    if others.is_empty() {
        AppendMenuW(menu, 1, 0, wide("Alle stehen schon da").as_ptr());
    }
    NyuSetMenuLook(menu, 0);
    // TPM_RETURNCMD, TPM_NONOTIFY
    let chosen = TrackPopupMenu(menu, 0x180, point.x, point.y, 0, window, null());
    DestroyMenu(menu);
    let Some(rights) = self::app(window).and_then(|app| app.rights.as_mut()) else { return };
    if let Some(one) = usize::try_from(chosen - 1).ok().and_then(|at| others.into_iter().nth(at)) {
        rights.add(one);
        if let Some(app) = self::app(window) {
            app.scroll = i32::MAX / 2; // `update` kürzt es auf das Ende
        }
    }
}
unsafe fn act(window: u64, action: Action) {
    let Some(app) = app(window) else { return };
    if matches!(action, Action::Flag(_) | Action::Right(..)) {
        if let Some((area, _)) = app.view(size(window), 0).items.into_iter().find(|item| item.1 == action) {
            write_tick(window, &area, 500);
        }
    }
    match action {
        Action::Name => {}
        Action::Page(at) => (app.page, app.scroll) = (at, 0),
        Action::With => {
            let path = app.paths[0].clone();
            with::choose(window, &path);
            let now = opener(&path);
            if let Some(app) = self::app(window) {
                app.with = Some(now);
            }
        }
        Action::Flag(at) => app.flags[at] = Some(app.flags[at] != Some(true)),
        Action::Right(at, column) => {
            if let Some(rights) = &mut app.rights {
                rights.toggle(at, column);
            }
        }
        Action::Add => add_user(window),
        Action::More => app.more = !app.more,
        Action::Own => {
            if let Some(rights) = &mut app.rights {
                rights.take();
            }
        }
        Action::Check => {
            if app.working {
                app.stop.store(true, Relaxed);
                (app.working, app.note, app.stop) = (false, String::new(), Arc::new(AtomicBool::new(false)));
            } else {
                app.working = true;
                let (root, stop) = (app.paths[0].clone(), app.stop.clone());
                spawn(Box::new(move || unsafe { verify(window, root, &stop) }));
            }
        }
        Action::Clean => tidy(window),
        Action::Cancel => drop(DestroyWindow(window)),
        Action::Save => {
            if save(window) {
                DestroyWindow(window);
            }
        }
    }
    update(window);
}
unsafe fn tidy(window: u64) {
    let mut folder = [0u16; 512];
    let length = GetTempPathW(512, folder.as_mut_ptr()) as usize;
    let mut folder = folder[..length.min(511)].to_vec();
    if folder.last() == Some(&92) {
        folder.pop();
    }
    // Der Ordner muss dem Namen nach wirklich für Vorübergehendes sein, die Variable kann jeder umstellen.
    let ours = folder.len() > 3 && matches!(text(names::name(&folder)).to_lowercase().as_str(), "temp" | "tmp");
    let old = if ours { clean(&folder, false) } else { 0 };
    let bin = papierkorb::items();
    let thrown: u64 = bin.iter().map(|item| item.size).sum();
    if old == 0 && bin.is_empty() {
        if let Some(app) = app(window) {
            app.note = "Es gibt nichts aufzuräumen.".into();
        }
        return;
    }
    let question = format!("Alte temporäre Dateien ({}) und den Papierkorb ({}, {}) endgültig löschen?", bytes_text(old), count(bin.len() as u64, "Eintrag", "Einträge"), bytes_text(thrown));
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
    if MessageBoxW(window, wide(&question).as_ptr(), wide("Aufräumen").as_ptr(), 0x134) != 6 {
        return;
    }
    let mut freed = if ours { clean(&folder, true) } else { 0 };
    if papierkorb::empty().is_ok() {
        freed += thrown;
    }
    if let Some(app) = app(window) {
        app.read();
        app.note = format!("{} sind wieder frei.", bytes_text(freed));
    }
}
fn hit(app: &App, client: Rect, x: i32, y: i32) -> Option<Action> {
    app.view(client, 0).items.into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1)
}
/// Fokus auf den nächsten Punkt
unsafe fn step(window: u64, back: bool) {
    let client = size(window);
    let Some(app) = app(window) else { return };
    let mut all: Vec<Action> = app.view(client, 0).items.iter().map(|item| item.1).collect();
    // Von den Seiten hält nur die offene, mit den Pfeilen geht es zu den anderen.
    all.retain(|one| !matches!(one, Action::Page(at) if *at != app.page));
    let at = all.iter().position(|&one| one == app.focus);
    let next = match at {
        Some(at) => (at + if back { all.len() - 1 } else { 1 }) % all.len(),
        None => 0,
    };
    (app.focus, app.keys) = (all[next], true);
    // Was in einer langen Liste weiter unten steht, kommt in Sicht.
    if let Action::Right(at, _) = app.focus {
        app.scroll = app.scroll.min(36 * at as i32);
    }
    let field = if app.focus == Action::Name { app.field } else { window };
    if field == app.field {
        SendMessageW(field, 0xb1, 0, -1);
    }
    SetFocus(field);
    update(window);
}
/// `true`: Die Taste ist verbraucht.
unsafe fn key(window: u64, code: u32) -> bool {
    let Some(app) = app(window) else { return false };
    let (shift, control) = (GetKeyState(0x10) < 0, GetKeyState(0x11) < 0);
    let typing = GetFocus() == app.field;
    match code {
        0x09 if control && app.pages() > 0 => {
            let page = (app.page + if shift { PAGES.len() - 1 } else { 1 }) % PAGES.len();
            act(window, Action::Page(page));
        }
        0x09 => step(window, shift),
        0x1b => act(window, Action::Cancel),
        0x0d => act(window, if typing || matches!(app.focus, Action::Name | Action::Page(_) | Action::Flag(_) | Action::Right(..)) { Action::Save } else { app.focus }),
        0x20 if !typing => {
            app.keys = true;
            act(window, app.focus);
        }
        0x25 | 0x27 if !typing && matches!(app.focus, Action::Page(_)) => {
            let page = (app.page + if code == 0x25 { PAGES.len() - 1 } else { 1 }) % PAGES.len();
            (app.focus, app.keys) = (Action::Page(page), true);
            act(window, Action::Page(page));
        }
        _ => return false,
    }
    true
}
unsafe fn paint(window: u64) {
    let mut paint = Paint::default();
    let screen = BeginPaint(window, &mut paint);
    let client = size(window);
    let info = ui::screen();
    gui::follow_shade();
    TINT.store(info[19], Relaxed);
    // Erst im Speicher, sonst flackert es.
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
    let old = SelectObject(dc, bitmap);
    SetBkMode(dc, 1);
    if let Some(app) = app(window) {
        app.view(client, dc);
    }
    BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, 0x00cc_0020);
    SelectObject(dc, old);
    DeleteDC(dc);
    DeleteObject(bitmap);
    EndPaint(window, &paint);
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x2 => {
            let app = SetWindowLongPtrW(window, -21, 0) as *mut App;
            if !app.is_null() {
                let app = Box::from_raw(app);
                app.stop.store(true, Relaxed);
                for font in app.fonts {
                    DeleteObject(font);
                }
            }
            PostQuitMessage(0);
        }
        0x5 if first != 1 => update(window),
        0x1a | 0x7e => update(window),
        0xf => paint(window),
        0x14 => return 1,
        // WM_GETMINMAXINFO
        0x24 => {
            let limits = second as *mut [i32; 10];
            ((*limits)[6], (*limits)[7]) = (460, 400);
        }
        // EN_SETFOCUS, EN_KILLFOCUS
        0x111 if matches!(first >> 16, 0x100 | 0x200) => {
            if let Some(app) = app(window) {
                if first >> 16 == 0x100 {
                    app.focus = Action::Name;
                }
                repaint(window);
            }
        }
        0x200 => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            let hot = hit(app, client, low(second), high(second));
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: core::mem::size_of::<Track>() as u32, flags: 2, window: window as nt::Word, time: 0 });
                repaint(window);
            }
            SetCursor(LoadCursorW(0, match hot { None => 32512, Some(Action::Name) => 32513, _ => 32649 } as *const u16));
        }
        0x2a3 => {
            if let Some(app) = app(window) {
                app.hot = None;
            }
            repaint(window);
        }
        0x201 | 0x203 => {
            let client = size(window);
            let Some(app) = app(window) else { return 0 };
            app.keys = false;
            match hit(app, client, low(second), high(second)) {
                Some(Action::Name) => drop(SetFocus(app.field)),
                Some(action) => {
                    app.focus = action;
                    SetFocus(window);
                    act(window, action);
                }
                None => drop(SetFocus(window)),
            }
        }
        0x20a => {
            if let Some(app) = app(window) {
                app.scroll -= high(first as i64) / 3;
                update(window);
            }
        }
        FOUND => {
            let found = Box::from_raw(second as *mut Found);
            let Some(app) = app(window) else { return 0 };
            match *found {
                Found::Sum(sum, done) => (app.sum, app.counted) = (sum, done),
                // Eine beendete Prüfung darf noch etwas in der Warteschlange haben.
                Found::Note(note, done) if app.working => (app.note, app.working) = (note, !done),
                Found::Note(..) => {}
            }
            repaint(window);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
unsafe fn run(owner: u64, app: App) {
    let (class, title) = (wide(CLASS), wide(&format!("Eigenschaften von {}", app.title)));
    let module = GetModuleHandleW(null());
    // CS_DBLCLKS. Gibt es die Klasse schon, bleibt sie.
    let new = Class { size: core::mem::size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module as nt::Word, icon: 0,
        cursor: LoadCursorW(0, 32512 as *const u16) as nt::Word,
        background: 0, menu: null(), name: class.as_ptr(), small_icon: 0 };
    RegisterClassExW(&new);
    let (mut work, mut above) = (Rect::default(), Rect::default());
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    if owner == 0 || GetWindowRect(owner, &mut above) == 0 || above.width() > work.width() - 40 {
        above = work;
    }
    // Bei Ordnern steht eine Zeile mehr darin.
    let (width, height) = (538, if app.folder && !app.drive { 468 + LINE } else { 468 });
    let x = ((above.left + above.right - width) / 2).clamp(work.left, (work.right - width).max(work.left));
    let y = ((above.top + above.bottom - height) / 2).clamp(work.top, (work.bottom - height).max(work.top));
    // WS_OVERLAPPEDWINDOW, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0x02cf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        return;
    }
    let (one, name) = (app.paths.len() == 1, app.name.clone());
    // Ausgewählt ist wie beim Umbenennen nur der Name, nicht die Endung.
    let chosen = if app.drive { app.name.encode_utf16().count() } else { names::ending(&names::units(&app.name), app.folder) };
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(app)) as i64);
    if one {
        // WS_CHILD, WS_VISIBLE, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let field = CreateWindowExW(0, wide("EDIT").as_ptr(), wide(&name).as_ptr(), 0x5401_0080, 0, 0, 10, 10, window, 10, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 255, 0);
        SendMessageW(field, 0xb1, 0, chosen as i64);
        if let Some(app) = self::app(window) {
            app.field = field;
        }
        SetFocus(field);
    } else if let Some(app) = self::app(window) {
        app.focus = Action::Save;
    }
    update(window);
    ShowWindow(window, 5);
    SetForegroundWindow(window);
    count_all(window);
    let mut message = [0; 7];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && key(window, message[2] as u32) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}
/// Öffnet das Fenster für alle diese Pfade zusammen. `false`: Davon gibt es nichts.
pub unsafe fn show(owner: u64, paths: Vec<Path>, page: usize) -> bool {
    if paths.is_empty() {
        return false;
    }
    let Some(app) = App::new(paths, page) else { return false };
    spawn(Box::new(move || unsafe { run(owner, app) }));
    true
}
/// Pfad ohne `\` am Ende, nur `C:\` behält ihn.
unsafe fn full(path: &[u16]) -> Path {
    let mut path = assoc::full(path, &[]);
    while path.len() > 3 && path.last() == Some(&92) {
        path.pop();
    }
    if path.len() == 2 && path[1] == 58 {
        path.push(92);
    }
    path
}
/// Für das Verb „properties“
pub unsafe fn for_file(owner: u64, file: *const u16) -> bool {
    !file.is_null() && !slice(file).is_empty() && show(owner, alloc::vec![full(slice(file))], 0)
}
#[bridge::export]
pub unsafe extern "system" fn SHObjectProperties(owner: u64, kind: u32, name: *const u16, page: *const u16) -> i32 {
    // SHOP_FILEPATH. Drucker und Datenträger nach ihrer Kennung gibt es nicht.
    if kind & 7 != 2 || name.is_null() || slice(name).is_empty() {
        crate::fail(87);
        return 0;
    }
    let page = if page.is_null() { String::new() } else { text(slice(page)).to_lowercase() };
    let page = match page.as_str() {
        "details" => 1,
        "rechte" | "sicherheit" | "security" => 2,
        _ => 0,
    };
    let done = show(owner, alloc::vec![full(slice(name))], page);
    if !done {
        crate::fail(crate::NO_FILE);
    }
    done.into()
}
/// Mehrere Pfade, jeder mit 0 am Ende, nach dem letzten noch eine
#[bridge::export]
pub unsafe extern "system" fn NyuShowProperties(owner: u64, mut paths: *const u16) -> i32 {
    let mut all = Vec::new();
    while !paths.is_null() && paths.read() != 0 {
        let one = slice(paths);
        paths = paths.add(one.len() + 1);
        all.push(full(one));
    }
    show(owner, all, 0).into()
}
