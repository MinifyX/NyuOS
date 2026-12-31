// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Standardorte“: auf welchem Laufwerk Dokumente, Bilder, Musik, Videos, Downloads und neue Programme liegen. Umgezogen wird
//! in einem eigenen Thread, siehe `ordner::relocate`: erst kopieren und vergleichen, dann umstellen, zuletzt am alten Ort löschen.
use crate::{disk::{self, Drive}, look::{way, REST, ROW, TITLE}, taskbar::line, *};
use alloc::{string::ToString, sync::Arc};
use client::{kernel32::{CloseHandle, CreateFileW, ReadFile}, Mutex, NO_HANDLE};
use core::sync::atomic::AtomicBool;
use grafik::sign::Stroke;
use ordner::{names::{inside, number, rounded, same, text, units}, relocate, work::{self, Control, Disk, Info, Progress, Thrown}, Path};

#[path = "../../dateien/src/real.rs"]
pub mod real;

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetKnownFolderPath(kind: *const [u8; 16], flags: u32, token: u64, path: *mut *mut u16) -> u32;
    fn SHSetKnownFolderPath(kind: *const [u8; 16], flags: u32, token: u64, path: *const u16) -> u32;
    fn SHBrowseForFolderW(request: *const [u64; 8]) -> *mut u8;
    fn SHGetPathFromIDListW(list: *const u8, path: *mut u16) -> i32;
    fn ShellExecuteExW(order: *mut [u64; 14]) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(block: *mut u8);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn LocalFree(block: u64) -> u64;
    fn FlushFileBuffers(file: u64) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetFileSecurityW(name: *const u16, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut u8, size: *mut u32) -> i32;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
}

/// Der echte Datenträger. In den Papierkorb kommt hier nichts.
pub struct Real;
impl Disk for Real {
    fn info(&mut self, path: &[u16]) -> Result<Info, u32> {
        real::info(path)
    }
    fn list(&mut self, path: &[u16]) -> Result<Vec<(Path, Info)>, u32> {
        real::list(path)
    }
    fn make_folder(&mut self, path: &[u16]) -> Result<(), u32> {
        real::make_folder(path)
    }
    fn copy(&mut self, from: &[u16], to: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<(), u32> {
        real::copy(from, to, go)
    }
    fn rename(&mut self, from: &[u16], to: &[u16]) -> Result<(), u32> {
        real::rename(from, to)
    }
    fn remove(&mut self, path: &[u16], folder: bool) -> Result<(), u32> {
        real::remove(path, folder)
    }
    fn throw(&mut self, _path: &[u16]) -> Result<Thrown, u32> {
        Err(work::NO_BIN)
    }
    fn restore(&mut self, _thrown: &Thrown, _to: &[u16]) -> Result<(), u32> {
        Err(work::NO_BIN)
    }
}
impl relocate::Exact for Real {
    fn same(&mut self, a: &[u16], b: &[u16], go: &mut dyn FnMut(u64) -> bool) -> Result<bool, u32> {
        unsafe {
            // Verglichen wird erst, wenn die Kopie wirklich auf dem Datenträger liegt. Eine schreibgeschützte lässt sich dazu nicht zwingen.
            let mut files = [Open::new(a, READ)?, Open::new(b, READ | WRITE).or_else(|_| Open::new(b, READ))?];
            FlushFileBuffers(files[1].0);
            let mut parts = [vec![0u8; PIECE], vec![0u8; PIECE]];
            let mut done = 0;
            loop {
                let mut counts = [0; 2];
                for ((file, part), count) in files.iter_mut().zip(&mut parts).zip(&mut counts) {
                    *count = file.fill(part)?;
                }
                if parts[0][..counts[0]] != parts[1][..counts[1]] {
                    return Ok(false);
                }
                done += counts[0] as u64;
                if !go(done) {
                    return Err(work::STOPPED);
                }
                if counts[0] < PIECE {
                    return Ok(true);
                }
            }
        }
    }
}
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
/// So viel vergleicht er auf einmal.
const PIECE: usize = 256 << 10;
struct Open(u64);
impl Open {
    unsafe fn new(path: &[u16], access: u32) -> Result<Self, u32> {
        let file = CreateFileW(papierkorb::ended(path).as_ptr(), access, 7, 0, 3, 0, 0);
        if file == NO_HANDLE { Err(client::last_error().max(1)) } else { Ok(Open(file)) }
    }
    /// Liest, bis der Platz voll oder die Datei zu Ende ist.
    unsafe fn fill(&mut self, part: &mut [u8]) -> Result<usize, u32> {
        let mut done = 0;
        while done < part.len() {
            let mut count = 0;
            if ReadFile(self.0, part[done..].as_mut_ptr(), (part.len() - done) as u32, &mut count, 0) == 0 {
                return Err(client::last_error().max(1));
            }
            if count == 0 {
                break;
            }
            done += count as usize;
        }
        Ok(done)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Der Thread ist weiter, oder er ist fertig, dann steht dabei sein Ergebnis.
pub const MOVED: u32 = 0x8012;
/// Alle Ordner sind gezählt.
pub const SIZED: u32 = 0x8013;
/// Hier merkt sich die Seite, wie ein Laufwerk hieß, falls es einmal fehlt.
const NAMES: &str = r"Software\NyuOS\Standardorte";
/// Was der Dateimanager links anheftet
const PINS: &str = r"Software\NyuOS\Dateien\Angeheftet";
const MACHINE: u64 = 0xffff_ffff_8000_0002;
/// Für Programme mit 64 und mit 32 Bit
const PROGRAMS_KEYS: [&str; 2] = [r"Software\Microsoft\Windows\CurrentVersion", r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion"];
const PROGRAMS_VALUE: &str = "ProgramFilesDir";
/// Wie bei `C:\Programme`: Nur Administratoren und das System ändern etwas, alle anderen und Container lesen. Gehören darf er keinem
/// einzelnen Benutzer, der könnte die Rechte sonst ändern.
const PROGRAMS_RIGHTS: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FRFX;;;BU)(A;OICI;FRFX;;;AC)(A;OICI;FRFX;;;S-1-15-2-2)";
/// Endet das Programm mit Administratorrechten so, gibt es dort schon einen fremden Ordner.
const TAKEN: u32 = 2;
/// Kennzeichen für ein Nein auf der Karte
const REFUSED: u32 = 1223;

const TILE: i32 = 36;
/// Eine Zeile mit Fortschrittsbalken
const BUSY: i32 = 74;
const FOOT: i32 = 44;

const PAGE: &[Stroke] = &[Stroke::Line(&[(60, 35), (115, 35), (145, 65), (145, 160), (140, 165), (60, 165), (55, 160), (55, 40), (60, 35)]), Stroke::Line(&[(80, 100), (120, 100)]),
    Stroke::Line(&[(80, 130), (120, 130)])];
const PICTURE_SIGN: &[Stroke] = &[Stroke::Line(&[(40, 45), (160, 45), (170, 55), (170, 145), (160, 155), (40, 155), (30, 145), (30, 55), (40, 45)]),
    Stroke::Line(&[(35, 140), (75, 100), (105, 130), (125, 110), (165, 145)]), Stroke::Arc((130, 80), 10, 0, 360)];
const NOTE: &[Stroke] = &[Stroke::Line(&[(80, 140), (80, 50), (150, 35), (150, 125)]), Stroke::Arc((62, 140), 18, 0, 360), Stroke::Arc((132, 125), 18, 0, 360)];
const FILM: &[Stroke] = &[Stroke::Line(&[(40, 50), (160, 50), (170, 60), (170, 140), (160, 150), (40, 150), (30, 140), (30, 60), (40, 50)]),
    Stroke::Line(&[(85, 78), (85, 122), (122, 100), (85, 78)])];
const DOWN: &[Stroke] = &[Stroke::Line(&[(100, 35), (100, 130)]), Stroke::Line(&[(65, 95), (100, 130), (135, 95)]), Stroke::Line(&[(40, 165), (160, 165)])];
const FOUR: &[Stroke] = &[Stroke::Line(&[(40, 40), (90, 40), (90, 90), (40, 90), (40, 40)]), Stroke::Line(&[(110, 40), (160, 40), (160, 90), (110, 90), (110, 40)]),
    Stroke::Line(&[(40, 110), (90, 110), (90, 160), (40, 160), (40, 110)]), Stroke::Line(&[(110, 110), (160, 110), (160, 160), (110, 160), (110, 110)])];
const DRIVE: &[Stroke] = &[Stroke::Line(&[(42, 65), (158, 65), (170, 77), (170, 123), (158, 135), (42, 135), (30, 123), (30, 77), (42, 65)]), Stroke::Line(&[(122, 103), (142, 103)])];

struct Kind {
    name: &'static str,
    /// Kennung (KNOWNFOLDERID)
    guid: [u8; 16],
    sign: &'static [Stroke],
    color: u32,
}
const KINDS: [Kind; 6] = [
    Kind { name: "Dokumente", guid: [0xd0, 0x9a, 0xd3, 0xfd, 0x8f, 0x23, 0xaf, 0x46, 0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7], sign: PAGE, color: 0x4f6bd8 },
    Kind { name: "Bilder", guid: [0x30, 0x81, 0xe2, 0x33, 0x1e, 0x4e, 0x76, 0x46, 0x83, 0x5a, 0x98, 0x39, 0x5c, 0x3b, 0xc3, 0xbb], sign: PICTURE_SIGN, color: 0x8a5ce6 },
    Kind { name: "Musik", guid: [0x71, 0xd5, 0xd8, 0x4b, 0x19, 0x6d, 0xd3, 0x48, 0xbe, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0e, 0x43], sign: NOTE, color: 0xe0528a },
    Kind { name: "Videos", guid: [0x1d, 0x9b, 0x98, 0x18, 0xb5, 0x99, 0x5b, 0x45, 0x84, 0x1c, 0xab, 0x7c, 0x74, 0xe4, 0xdd, 0xfc], sign: FILM, color: 0xb07a2a },
    Kind { name: "Downloads", guid: [0x90, 0xe2, 0x4d, 0x37, 0x3f, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b], sign: DOWN, color: 0x1f9d76 },
    Kind { name: "Neue Programme", guid: [0; 16], sign: FOUR, color: 0x5f5d66 },
];
/// So viele davon sind eigene Ordner, dahinter kommen die Programme.
const OWN: usize = 5;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Einen Ort öffnen
    One(usize),
    Drive(u8),
    /// Einen anderen Ordner aussuchen
    Other,
    /// Vorhandene Dateien mitnehmen
    Take(bool),
    Cancel,
    Go,
    /// Den laufenden Umzug abbrechen
    Stop,
}
/// Wohin es soll
#[derive(Clone, PartialEq, Debug)]
enum Goal {
    Drive(u8),
    Folder(String),
}
#[derive(Clone, Copy, PartialEq)]
enum Lack {
    Nothing,
    Drive,
    Folder,
}
struct Spot {
    path: String,
    lack: Lack,
}
/// Dateien und Bytes je Ordner, `None` = noch nicht gezählt
type Counts = [Option<(u64, u64)>; OWN];
struct Job {
    at: usize,
    /// „Daten (D:)“ oder der Ordner
    to: String,
    stop: AtomicBool,
    progress: Mutex<Progress>,
}
/// Was der Thread am Ende meldet
pub struct Done {
    at: usize,
    to: String,
    from: String,
    path: String,
    result: Result<relocate::Left, relocate::Trouble>,
}
pub struct Page {
    spots: Vec<Spot>,
    drives: Vec<Drive>,
    counts: Arc<Mutex<Counts>>,
    /// Um welchen es auf der Unterseite geht
    at: usize,
    goal: Goal,
    take: bool,
    job: Option<Arc<Job>>,
    /// Das Fenster soll zu, sobald der Umzug steht.
    closing: bool,
}

fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
fn letter_of(path: &str) -> u8 {
    path.bytes().next().unwrap_or(b'C').to_ascii_uppercase()
}
fn amount(bytes: u64) -> String {
    rounded(bytes, 1024)
}
unsafe fn exists(path: &str) -> bool {
    GetFileAttributesW(wide(path).as_ptr()) != u32::MAX
}
unsafe fn variable(name: &str) -> String {
    let mut value = [0u16; 300];
    let length = GetEnvironmentVariableW(wide(name).as_ptr(), value.as_mut_ptr(), 300) as usize;
    String::from_utf16_lossy(value.get(..length).unwrap_or(&[]))
}
/// Ordner des Benutzers und wie er heißt
unsafe fn home() -> (String, String) {
    let home = variable("USERPROFILE");
    let name = home.rsplit('\\').next().unwrap_or("").into();
    (home, name)
}
unsafe fn path_of(at: usize) -> String {
    if at >= OWN {
        let (mut value, mut size) = ([0u16; 300], 600);
        let code = RegGetValueW(MACHINE, wide(PROGRAMS_KEYS[0]).as_ptr(), wide(PROGRAMS_VALUE).as_ptr(), 2, null_mut(), value.as_mut_ptr().cast(), &mut size);
        return if code == 0 { String::from_utf16_lossy(slice(value.as_ptr())) } else { r"C:\Programme".into() };
    }
    // KF_FLAG_DONT_VERIFY: auch, wenn er gerade fehlt
    let mut path = null_mut();
    if SHGetKnownFolderPath(&KINDS[at].guid, 0x4000, 0, &mut path) != 0 {
        return String::new();
    }
    let found = String::from_utf16_lossy(slice(path));
    CoTaskMemFree(path.cast());
    found
}
/// Der übliche Ordner auf einem Laufwerk. Auf anderen als C: hat jeder Benutzer dort seinen eigenen.
unsafe fn usual(at: usize, letter: u8) -> String {
    let (home, own) = home();
    match (at < OWN, letter) {
        (false, letter) => format!(r"{}:\Programme", char::from(letter)),
        (true, b'C') => format!(r"{home}\{}", KINDS[at].name),
        (true, letter) => format!(r"{}:\{own}\{}", char::from(letter), KINDS[at].name),
    }
}
impl Page {
    pub fn new() -> Self {
        Page { spots: Vec::new(), drives: Vec::new(), counts: Arc::new(Mutex::new([None; 5])), at: 0, goal: Goal::Drive(b'C'), take: true, job: None, closing: false }
    }
    /// Sieht nach, wo alles liegt.
    unsafe fn look(&mut self) {
        // Von einer CD lässt sich nur lesen.
        self.drives = disk::drives().into_iter().filter(|drive| GetDriveTypeW(wide(&format!("{}:\\", char::from(drive.letter))).as_ptr()) != 5).collect();
        self.spots = (0..KINDS.len()).map(|at| {
            let path = path_of(at);
            let drive = self.drives.iter().any(|drive| drive.letter == letter_of(&path));
            Spot { lack: if !drive { Lack::Drive } else if exists(&path) { Lack::Nothing } else { Lack::Folder }, path }
        }).collect();
    }
    pub unsafe fn open(&mut self, window: u64, page: usize) {
        self.look();
        if page == PLACES && self.job.is_none() {
            // Bis gezählt ist, steht noch die alte Größe da.
            let paths: Vec<String> = self.spots.iter().take(OWN).map(|spot| if spot.lack == Lack::Nothing { spot.path.clone() } else { String::new() }).collect();
            disk::thread(count, (window, paths, self.counts.clone()));
        }
    }
    pub fn title(&self) -> &'static str {
        KINDS[self.at].name
    }
    pub fn shown(&self) -> usize {
        self.at
    }
    pub fn show(&mut self, at: usize) {
        if at != self.at {
            unsafe { self.choose(at) };
        }
    }
    pub fn opened(&self) -> Do {
        Do::One(self.at)
    }
    pub fn is_ready(&self) -> bool {
        !self.spots.is_empty()
    }
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }
    unsafe fn choose(&mut self, at: usize) {
        self.at = at;
        self.look();
        self.goal = self.now();
        if !self.drives.iter().any(|drive| self.goal == Goal::Drive(drive.letter)) && self.spots[at].lack != Lack::Nothing {
            self.goal = Goal::Drive(b'C'); // Das gibt es immer.
        }
        self.take = true;
    }
    /// Wo es jetzt liegt
    unsafe fn now(&self) -> Goal {
        let path = &self.spots[self.at].path;
        let letter = letter_of(path);
        if same(&units(path), &units(&usual(self.at, letter))) { Goal::Drive(letter) } else { Goal::Folder(path.clone()) }
    }
    fn is_new(&self) -> bool {
        self.spots.get(self.at).is_some_and(|_| unsafe { self.now() } != self.goal)
    }
    /// Gibt es Dateien, die mitkommen könnten?
    fn has_files(&self) -> bool {
        self.at < OWN && self.spots.get(self.at).is_some_and(|spot| spot.lack == Lack::Nothing) && self.counts.lock()[self.at].is_none_or(|count| count.0 > 0)
    }
    /// „Daten (D:)“, auch wenn es gerade fehlt
    fn drive_name(&self, letter: u8) -> String {
        match self.drives.iter().find(|drive| drive.letter == letter) {
            Some(drive) => drive.title(),
            None => store::text(NAMES, &char::from(letter).to_string()).unwrap_or_else(|| format!("Laufwerk ({}:)", char::from(letter))),
        }
    }

    /// Die Zeilen der Übersicht
    fn rows(&self, client: &Rect, scroll: i32) -> [Rect; 6] {
        let mut top = HEAD + TITLE - 6 - scroll;
        core::array::from_fn(|at| {
            if at == OWN {
                top += REST + TITLE;
            }
            let height = if self.job.as_ref().is_some_and(|job| job.at == at && at < OWN) { BUSY } else { ROW };
            let area = whole(client, top, height);
            top += height;
            area
        })
    }
    fn lacks_drive(&self) -> bool {
        self.spots.iter().any(|spot| spot.lack == Lack::Drive)
    }
    /// Alles auf der Unterseite: Karte der Laufwerke, „Anderer Ordner“, vorhandene Dateien, Text darunter, Knöpfe
    fn parts(&self, client: &Rect, scroll: i32) -> Parts {
        let drives = whole(client, HEAD + TITLE - 6 - scroll, ROW * self.drives.len() as i32);
        let other = whole(client, drives.bottom + 14, if self.at < OWN { ROW } else { -14 });
        let files = whole(client, other.bottom + if self.has_files() && self.is_new() { REST + TITLE } else { 0 }, if self.has_files() && self.is_new() { 2 * ROW } else { 0 });
        let hint = whole(client, files.bottom + 10, if self.at < OWN { -10 } else { 24 });
        let top = hint.bottom + 16;
        let go = Rect::sized(hint.right - 106, top, 106, 32);
        Parts { drives, other, files, hint, go, cancel: Rect::sized(go.left - 10 - 98, top, 98, 32) }
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        if page == PLACES {
            return self.rows(client, scroll)[OWN].bottom + if self.lacks_drive() { FOOT + 8 } else { 0 };
        }
        let parts = self.parts(client, scroll);
        if self.is_new() { parts.go.bottom } else { parts.hint.bottom }
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let act = |area: Rect, what: Do| (area, Action::Place(what));
        if !self.is_ready() {
            return Vec::new();
        }
        if page == PLACES {
            return self.rows(client, scroll).into_iter().enumerate().map(|(at, area)| match &self.job {
                // Neue Programme umzustellen dauert nicht, da gibt es nichts abzubrechen.
                Some(job) if job.at == at && at < OWN => act(button(&area, 98), Do::Stop),
                _ if self.spots[at].lack != Lack::Nothing => act(button(&area, 142), Do::One(at)),
                _ => act(area, Do::One(at)),
            }).collect();
        }
        let parts = self.parts(client, scroll);
        let mut items: Vec<_> = self.drives.iter().enumerate().map(|(at, drive)| act(whole(client, parts.drives.top + ROW * at as i32, ROW), Do::Drive(drive.letter))).collect();
        if self.at < OWN {
            items.push(act(parts.other, Do::Other));
        }
        if self.is_new() {
            if self.has_files() {
                items.extend([true, false].iter().enumerate().map(|(at, &take)| act(whole(client, parts.files.top + ROW * at as i32, ROW), Do::Take(take))));
            }
            items.extend([act(parts.cancel, Do::Cancel), act(parts.go, Do::Go)]);
        }
        items
    }

    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        if !self.is_ready() {
            return;
        }
        if app.page == PLACES { self.paint_all(app, dc, client) } else { self.paint_one(app, dc, client) }
    }
    unsafe fn paint_all(&self, app: &App, dc: u64, client: &Rect) {
        let (rows, normal, counts) = (self.rows(client, app.scroll), GetStockObject(17), *self.counts.lock());
        title(app, dc, &rows[0], "Eigene Ordner");
        title(app, dc, &rows[OWN], "Programme");
        card(dc, &Rect { bottom: rows[OWN - 1].bottom, ..rows[0] });
        card(dc, &rows[OWN]);
        for (at, (area, spot)) in rows.iter().zip(&self.spots).enumerate() {
            let (kind, letter) = (&KINDS[at], letter_of(&spot.path));
            let job = self.job.as_ref().filter(|job| job.at == at);
            let text = Rect { left: area.left + TILE + 12, ..*area };
            if job.is_none() && spot.lack == Lack::Nothing {
                way(app, dc, area, Action::Place(Do::One(at)), at == 0 || at == OWN);
                let drive = self.drive_name(letter);
                let wide = measure(normal, &units(&drive))[0] + 8;
                let end = area.right - TILE_GAP - 26;
                write(dc, normal, Rect { left: end - wide, right: end, ..*area }, MUTED, &drive, LINE | 2);
                let about = match counts.get(at) {
                    None => "Installierte bleiben, wo sie sind".into(),
                    Some(None) => "Wird gezählt …".into(),
                    Some(Some((0, _))) => "Leer".into(),
                    Some(Some((_, bytes))) => amount(*bytes),
                };
                label(dc, &text, kind.name, &about, wide + 26);
                tile(dc, area, kind.sign, kind.color);
                continue;
            }
            if at > 0 && at != OWN {
                line(dc, area);
            }
            tile(dc, &Rect { bottom: area.top + if job.is_some() && at < OWN { ROW + 4 } else { ROW }, ..*area }, kind.sign, kind.color);
            let Some(job) = job else {
                let lack = if spot.lack == Lack::Drive { format!("{} ist nicht angeschlossen", self.drive_name(letter)) } else { format!("{} gibt es nicht mehr", spot.path) };
                label(dc, &text, kind.name, " ", 160); // Die zweite Zeile kommt in Rot dazu.
                write(dc, normal, Rect { left: text.left + TILE_GAP, top: area.top + 27, right: area.right - TILE_GAP - 154, bottom: area.top + 47 }, DANGER, &lack, LINE);
                app.button(dc, &button(area, 142), Action::Place(Do::One(at)), "Neuen Ort wählen");
                continue;
            };
            if at == OWN {
                label(dc, &text, kind.name, &format!("Wird auf {} umgestellt", job.to), 0);
                continue;
            }
            let progress = *job.progress.lock();
            let done = if progress.all_bytes > 0 { format!("Wird nach {} verschoben, {} von {}", job.to, amount(progress.bytes), amount(progress.all_bytes)) } else { format!("Wird nach {} verschoben", job.to) };
            label(dc, &Rect { bottom: area.top + ROW + 4, ..text }, kind.name, &done, 110);
            let place = Rect::new(text.left + TILE_GAP, area.top + 54, area.right - TILE_GAP - 122, area.top + 62);
            bar(dc, &place, color(HAIRLINE), &[(progress.bytes, color(page_color(STORAGE)))], progress.all_bytes.max(1));
            app.button(dc, &button(area, 98), Action::Place(Do::Stop), "Abbrechen");
        }
        if self.lacks_drive() {
            let foot = whole(client, rows[OWN].bottom + 8, FOOT);
            // DT_WORDBREAK
            write(dc, normal, foot, MUTED, "Fehlt ein Laufwerk, legt NyuOS nichts heimlich woanders ab. Der Ordner bleibt so stehen, bis das Laufwerk zurück ist oder du einen anderen Ort wählst.", 0x10);
        }
    }
    unsafe fn paint_one(&self, app: &App, dc: u64, client: &Rect) {
        let (parts, normal) = (self.parts(client, app.scroll), GetStockObject(17));
        title(app, dc, &parts.drives, "Laufwerk");
        card(dc, &parts.drives);
        for (at, drive) in self.drives.iter().enumerate() {
            let area = whole(client, parts.drives.top + ROW * at as i32, ROW);
            option(app, dc, &area, Do::Drive(drive.letter), self.goal == Goal::Drive(drive.letter), at == 0);
            tile(dc, &Rect { left: area.left + 32, ..area }, DRIVE, 0x5f5d66);
            label(dc, &Rect { left: area.left + 32 + TILE + 12, ..area }, &drive.title(), &format!("{} frei", amount(drive.free())), 0);
        }
        if self.at < OWN {
            card(dc, &parts.other);
            way(app, dc, &parts.other, Action::Place(Do::Other), true);
            let about = match &self.goal {
                Goal::Folder(path) => path.clone(),
                Goal::Drive(_) => format!(r"Zum Beispiel {}:\Arbeit\{}", char::from(self.drives.last().map_or(b'C', |drive| drive.letter)), KINDS[self.at].name),
            };
            label(dc, &parts.other, "Anderer Ordner", &about, 30);
        } else {
            write(dc, normal, parts.hint, MUTED, "Installierte bleiben, wo sie sind. Zum Umstellen braucht es Administratorrechte.", LINE);
        }
        if !self.is_new() {
            return;
        }
        if self.has_files() {
            title(app, dc, &parts.files, "Vorhandene Dateien");
            card(dc, &parts.files);
            let count = match self.counts.lock()[self.at] {
                Some((files, bytes)) => format!("{}, {}. ", if files == 1 { "1 Datei".into() } else { format!("{} Dateien", number(files)) }, amount(bytes)),
                None => String::new(),
            };
            for (at, (take, name, about)) in [(true, "Mitnehmen (Empfohlen)", format!("{count}Am alten Ort gelöscht wird erst ganz am Ende.")),
                (false, "Hier lassen", "Nur Neues kommt an den neuen Ort".into())].into_iter().enumerate() {
                let area = whole(client, parts.files.top + ROW * at as i32, ROW);
                option(app, dc, &area, Do::Take(take), self.take == take, at == 0);
                label(dc, &Rect { left: area.left + 32, ..area }, name, &about, 0);
            }
        }
        app.button(dc, &parts.cancel, Action::Place(Do::Cancel), "Abbrechen");
        if app.keys && app.focus == Action::Place(Do::Go) {
            round(dc, &parts.go.grown(3), 10, color(CANVAS), color(INK));
        }
        round(dc, &parts.go, CONTROL_RADIUS, color(ACCENT), color(ACCENT));
        write(dc, normal, parts.go, ON_ACCENT, if self.has_files() && self.take { "Verschieben" } else { "Übernehmen" }, LINE | 1);
    }

    /// Fängt an. Den Rest macht der Thread.
    unsafe fn go(&mut self, window: u64) -> Result<(), String> {
        if let Some(job) = &self.job {
            return Err(format!("Gerade zieht noch „{}“ um. Danach geht es weiter.", KINDS[job.at].name));
        }
        let at = self.at;
        let to = match &self.goal {
            Goal::Drive(letter) => self.drive_name(*letter),
            Goal::Folder(path) => path.clone(),
        };
        if let Goal::Folder(path) = &self.goal {
            self.check(path)?;
        }
        let take = self.take && self.has_files();
        let letter = if let Goal::Drive(letter) = &self.goal { *letter } else { letter_of(&to) };
        let from = self.spots[at].path.clone();
        if let (true, Some(Some((_, bytes))), Some(drive)) = (take && letter != letter_of(&from), self.counts.lock().get(at).copied(), self.drives.iter().find(|drive| drive.letter == letter)) {
            if bytes > drive.free() {
                return Err(format!("Auf {} ist dafür zu wenig Platz. Es fehlen {}.", drive.title(), amount(bytes - drive.free())));
            }
        }
        store::set_text(NAMES, &char::from(letter).to_string(), &self.drive_name(letter));
        let job = Arc::new(Job { at, to, stop: AtomicBool::new(false), progress: Mutex::new(Progress::default()) });
        if !disk::thread(work, (window, job.clone(), self.goal.clone(), from, take)) {
            return Err("Dafür ist gerade kein Platz im Arbeitsspeicher.".into());
        }
        self.job = Some(job);
        Ok(())
    }
    /// Taugt dieser Ordner?
    fn check(&self, path: &str) -> Result<(), String> {
        let new = units(path);
        if path.len() <= 3 {
            return Err("Nimm einen Ordner auf dem Laufwerk, nicht das ganze Laufwerk.".into());
        }
        if inside(&units(r"C:\Windows"), &new) || inside(&units(r"C:\Programme"), &new) {
            return Err("In diesen Ordner gehören keine eigenen Dateien.".into());
        }
        for (at, spot) in self.spots.iter().enumerate() {
            let old = units(&spot.path);
            if at != self.at && (inside(&old, &new) || inside(&new, &old)) {
                return Err(format!("Dort liegt schon „{}“. Nimm einen eigenen Ordner.", KINDS[at].name));
            }
        }
        let old = units(&self.spots[self.at].path);
        if !same(&old, &new) && (inside(&old, &new) || inside(&new, &old)) {
            return Err("Der neue Ort darf nicht im alten liegen und auch nicht umgekehrt.".into());
        }
        if inside(&new, &units(&unsafe { home() }.0)) {
            return Err("In diesem Ordner liegt schon alles von dir. Nimm einen eigenen darin.".into());
        }
        Ok(())
    }
    pub fn stop(&mut self, closing: bool) {
        self.closing |= closing;
        self.job.iter().for_each(|job| job.stop.store(true, Relaxed));
    }
}
struct Parts {
    drives: Rect,
    other: Rect,
    files: Rect,
    hint: Rect,
    go: Rect,
    cancel: Rect,
}
/// Knopf rechts in einer Zeile
fn button(area: &Rect, width: i32) -> Rect {
    Rect::sized(area.right - TILE_GAP - width, (area.top + area.bottom) / 2 - 16, width, 32)
}
unsafe fn title(app: &App, dc: u64, card: &Rect, text: &str) {
    write(dc, app.fonts[1], Rect { top: card.top - TITLE, bottom: card.top - 6, ..*card }, INK, text, LINE);
}
/// Zeichen in einem Feld, das nur einen Hauch seiner Farbe hat
unsafe fn tile(dc: u64, row: &Rect, strokes: &[Stroke], ink: u32) {
    let ink = tint().map_or(ink, grafik::readable);
    let back = grafik::mix(SURFACE, ink, 28);
    let area = Rect::sized(row.left + TILE_GAP, row.top + (row.height() - TILE) / 2, TILE, TILE);
    round(dc, &area, CONTROL_RADIUS, color(back), color(back));
    face::icon(dc, &area.grown(-8), strokes, ink, back);
}
/// Zeile mit einem Kreis vorn
unsafe fn option(app: &App, dc: u64, area: &Rect, what: Do, on: bool, first: bool) {
    if !first {
        line(dc, area);
    }
    // `radio` zeichnet rechts in seinem Feld.
    app.radio(dc, &Rect { right: area.left + 2 * TILE_GAP + 20, ..*area }, Action::Place(what), on);
}

/// Zählt die Dateien in allen eigenen Ordnern.
unsafe extern "system" fn count(argument: u64) -> u32 {
    let (window, paths, counts) = *Box::from_raw(argument as *mut (u64, Vec<String>, Arc<Mutex<Counts>>));
    for (at, path) in paths.iter().enumerate() {
        let (mut files, mut bytes, mut open) = (0, 0, Vec::new());
        if !path.is_empty() {
            open.push(units(path));
        }
        while let Some(folder) = open.pop() {
            for (name, info) in Real.list(&folder).unwrap_or_default() {
                match (info.folder, info.link) {
                    (true, false) => open.push(ordner::names::join(&folder, &name)),
                    (_, true) => {}
                    _ => (files, bytes) = (files + 1, bytes + info.size),
                }
            }
        }
        counts.lock()[at] = Some((files, bytes));
        PostMessageW(window, SIZED, 0, 0);
    }
    0
}
/// Meldet dem Fenster höchstens zehnmal in der Sekunde, wie weit es ist.
struct Teller<'a> {
    window: u64,
    job: &'a Job,
    last: u64,
}
impl Control for Teller<'_> {
    fn go(&mut self, _now: &[u16], progress: &Progress) -> bool {
        *self.job.progress.lock() = *progress;
        let now = unsafe { GetTickCount64() };
        if now - self.last >= 100 {
            self.last = now;
            unsafe { PostMessageW(self.window, MOVED, 0, 0) };
        }
        !self.job.stop.load(Relaxed)
    }
    fn ask(&mut self, _clash: &work::Clash) -> work::Choice {
        work::Choice::Skip // Gleiche Namen löst `relocate` selbst.
    }
}
unsafe extern "system" fn work(argument: u64) -> u32 {
    let (window, job, goal, from, take) = *Box::from_raw(argument as *mut (u64, Arc<Job>, Goal, String, bool));
    let (mut path, at) = (String::new(), job.at);
    let result = if let (Goal::Drive(letter), true) = (&goal, at >= OWN) {
        ask_programs(*letter).map(|()| Vec::new()).map_err(|error| relocate::Trouble { path: Vec::new(), error })
    } else {
        prepare(at, &goal).map_err(|error| relocate::Trouble { path: Vec::new(), error }).and_then(|(to, made)| {
            path = to;
            let done = shift(at, &from, &path, take, &mut Teller { window, job: &job, last: 0 });
            if done.is_err() {
                // Der Reihe nach von innen. Liegt etwas darin, bleibt er.
                made.iter().rev().for_each(|folder| _ = Real.remove(&units(folder), true));
            }
            done
        })
    };
    PostMessageW(window, MOVED, 1, Box::into_raw(Box::new(Done { at, to: job.to.clone(), from, path, result })) as i64);
    0
}
/// Zieht um oder stellt nur um.
unsafe fn shift(at: usize, from: &str, to: &str, take: bool, control: &mut dyn Control) -> Result<relocate::Left, relocate::Trouble> {
    let mut switch = || match SHSetKnownFolderPath(&KINDS[at].guid, 0, 0, wide(to).as_ptr()) {
        0 => {
            repin(from, to);
            Ok(())
        }
        error => Err(error & 0xffff),
    };
    if take {
        return relocate::relocate(&mut Real, control, &units(from), &units(to), &mut switch);
    }
    switch().map(|()| Vec::new()).map_err(|error| relocate::Trouble { path: units(to), error })
}
/// Der neue Ordner und welche dafür neu entstanden sind
unsafe fn prepare(at: usize, goal: &Goal) -> Result<(String, Vec<String>), u32> {
    let (letter, mut made) = match goal {
        Goal::Folder(path) if exists(path) => return Ok((path.clone(), Vec::new())),
        Goal::Folder(_) => return Err(work::NOT_FOUND),
        Goal::Drive(letter) => (*letter, Vec::new()),
    };
    let (home, own) = home();
    let base = if letter == b'C' { home } else { private(&home, &format!(r"{}:\{own}", char::from(letter)), &mut made)? };
    let path = format!(r"{base}\{}", KINDS[at].name);
    if !exists(&path) {
        Real.make_folder(&units(&path))?;
        made.push(path.clone());
    }
    Ok((path, made))
}
/// Besitzer und Rechte eines Ordners. Ob er sie von oben übernimmt, zählt beim Vergleichen nicht.
unsafe fn rights(path: &str) -> Option<Vec<u8>> {
    // OWNER_SECURITY_INFORMATION, DACL_SECURITY_INFORMATION
    let (name, mut all, mut size) = (wide(path), vec![0; 4096], 0);
    if GetFileSecurityW(name.as_ptr(), 5, all.as_mut_ptr(), all.len() as u32, &mut size) == 0 {
        return None;
    }
    all.truncate(size as usize);
    // SE_DACL_PROTECTED im Steuerwort: Vom Laufwerk kommt nichts dazu.
    all.get_mut(3).map(|control| *control |= 0x10)?;
    Some(all)
}
unsafe fn make_guarded(path: &str, rights: *const u8) -> Result<(), u32> {
    let security = [size_of::<[u64; 3]>() as u64, rights as u64, 0];
    if CreateDirectoryW(wide(path).as_ptr(), &raw const security as u64) != 0 { Ok(()) } else { Err(client::last_error().max(1)) }
}
/// Auf einem anderen Laufwerk darf jeder überall hinein. Der eigene Ordner bekommt deshalb dieselben Rechte wie der auf C:. Einen, der
/// schon da ist und anderen offen steht, nehmen wir nicht.
unsafe fn private(home: &str, wanted: &str, made: &mut Vec<String>) -> Result<String, u32> {
    let own = rights(home).ok_or_else(client::last_error)?;
    for turn in 1..100 {
        let path = if turn == 1 { wanted.into() } else { format!("{wanted} ({turn})") };
        if !exists(&path) {
            make_guarded(&path, own.as_ptr())?;
            made.push(path.clone());
        }
        if rights(&path).as_ref() == Some(&own) {
            return Ok(path);
        }
        if made.pop().is_some() {
            // Das Laufwerk merkt sich keine Rechte.
            let _ = Real.remove(&units(&path), true);
            return Err(5);
        }
    }
    Err(work::EXISTS)
}
/// Was im Dateimanager angeheftet ist, zieht mit um.
unsafe fn repin(from: &str, to: &str) {
    for at in 0..store::number(PINS, "Anzahl").unwrap_or(0).min(1000) {
        let name = at.to_string();
        if store::text(PINS, &name).is_some_and(|pin| same(&units(&pin), &units(from))) {
            store::set_text(PINS, &name, to);
        }
    }
}

/// Lässt sich mit Administratorrechten noch einmal starten.
unsafe fn ask_programs(letter: u8) -> Result<(), u32> {
    let mut program = [0u16; 300];
    GetModuleFileNameW(0, program.as_mut_ptr(), 300);
    let (verb, arguments) = (wide("runas"), wide(&format!("/programme {}:", char::from(letter))));
    // SEE_MASK_NOCLOSEPROCESS, SEE_MASK_FLAG_NO_UI
    let mut order = [0u64; 14];
    (order[0], order[2], order[3], order[4]) = (112 | 0x440 << 32, verb.as_ptr() as u64, program.as_ptr() as u64, arguments.as_ptr() as u64);
    if ShellExecuteExW(&mut order) == 0 {
        return Err(client::last_error().max(1));
    }
    let mut code = 1;
    WaitForSingleObject(order[13], u32::MAX);
    GetExitCodeProcess(order[13], &mut code);
    CloseHandle(order[13]);
    if code == 0 { Ok(()) } else { Err(code) }
}
/// `/programme D:`, läuft mit Administratorrechten.
pub unsafe fn set_programs(drive: &str) -> u32 {
    let letter = match drive.as_bytes() {
        [letter, b':'] if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase(),
        _ => return 87,
    };
    let (path, mut rights_wanted) = (format!(r"{}:\Programme", char::from(letter)), null_mut());
    if letter != b'C' {
        // DRIVE_FIXED
        if GetDriveTypeW(wide(&format!("{}:\\", char::from(letter))).as_ptr()) != 3 {
            return 3;
        }
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(PROGRAMS_RIGHTS).as_ptr(), 1, &mut rights_wanted, null_mut()) == 0 {
            return client::last_error().max(1);
        }
        // Einen leeren Ordner kann irgendwer angelegt haben, der entsteht neu. In einem vollen könnten untergeschobene Programme liegen, der geht nur, wenn er schon so geschützt ist.
        let _ = Real.remove(&units(&path), true);
        let made = if exists(&path) { Ok(false) } else { make_guarded(&path, rights_wanted).map(|()| true) };
        LocalFree(rights_wanted as u64);
        match made {
            Ok(_) if is_guarded(&path) => {}
            Ok(_) => return TAKEN,
            Err(error) => return error,
        }
    }
    let value = wide(&path);
    for key in PROGRAMS_KEYS {
        let code = RegSetKeyValueW(MACHINE, wide(key).as_ptr(), wide(PROGRAMS_VALUE).as_ptr(), 1, value.as_ptr().cast(), 2 * value.len() as u32);
        if code != 0 {
            return code;
        }
    }
    0
}
/// Hat dieser Ordner genau die Rechte, die wir ihm geben? Verglichen wird mit einem, den es nur dafür kurz gibt.
unsafe fn is_guarded(path: &str) -> bool {
    let (mut wanted, probe) = (null_mut(), format!("{path}{}", GetTickCount64()));
    if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(PROGRAMS_RIGHTS).as_ptr(), 1, &mut wanted, null_mut()) == 0 {
        return false;
    }
    let made = make_guarded(&probe, wanted).is_ok();
    LocalFree(wanted as u64);
    let right = made.then(|| rights(&probe)).flatten();
    if made {
        let _ = Real.remove(&units(&probe), true);
    }
    right.is_some() && right == rights(path)
}
/// `/ort Dokumente D:` oder mit einem Ordner statt des Laufwerks. Zieht samt Dateien um und wartet darauf.
pub unsafe fn set_place(line: &str) -> u32 {
    struct Go;
    impl Control for Go {
        fn go(&mut self, _now: &[u16], _progress: &Progress) -> bool {
            true
        }
        fn ask(&mut self, _clash: &work::Clash) -> work::Choice {
            work::Choice::Skip
        }
    }
    let Some((name, to)) = line.split_once(' ') else { return 87 };
    let Some(at) = KINDS[..OWN].iter().position(|kind| kind.name.eq_ignore_ascii_case(name)) else { return 87 };
    let mut page = Page::new();
    page.choose(at);
    let goal = match to.trim().as_bytes() {
        [letter, b':'] => Goal::Drive(letter.to_ascii_uppercase()),
        _ => Goal::Folder(to.trim().into()),
    };
    if let Goal::Folder(path) = &goal {
        if page.check(path).is_err() {
            return 87;
        }
    }
    let from = page.spots[at].path.clone();
    match prepare(at, &goal).and_then(|(to, _)| shift(at, &from, &to, page.spots[at].lack == Lack::Nothing && !same(&units(&from), &units(&to)), &mut Go).map_err(|trouble| trouble.error)) {
        Ok(left) if left.is_empty() => 0,
        Ok(_) => 1,
        Err(error) => error,
    }
}

fn reason(error: u32) -> &'static str {
    match error {
        3 | 21 | 1167 => "Das Laufwerk ist nicht mehr da.",
        5 => "Dafür fehlen die Rechte.",
        32 | 33 => "Ein Programm hat etwas davon offen.",
        39 | 112 => "Auf dem Laufwerk ist zu wenig Platz.",
        work::CHANGED => "Die Datei hat sich beim Kopieren geändert.",
        work::NO_BIN => "Das ist ein Verweis auf einen anderen Ort, der lässt sich nicht mitnehmen.",
        work::INTO_ITSELF => "Der neue Ort liegt im alten oder umgekehrt.",
        work::NOT_FOUND => "Den Ordner oder die Datei gibt es nicht mehr.",
        _ => "Das Laufwerk hat einen Fehler gemeldet.",
    }
}
/// Eine Meldung vom Thread. `None`, wenn es nichts zu sagen gibt
fn say(done: &Done) -> Option<String> {
    let name = KINDS[done.at].name;
    match &done.result {
        Ok(left) if left.is_empty() => None,
        Ok(left) => Some(format!("„{name}“ liegt jetzt hier: {}\n\n{} noch am alten Ort, weil etwas davon offen ist oder sich gerade geändert hat, zum Beispiel:\n{}", done.path,
            if left.len() == 1 { "1 Datei liegt".into() } else { format!("{} Dateien liegen", number(left.len() as u64)) }, text(&left[0]))),
        Err(trouble) if matches!(trouble.error, work::STOPPED | REFUSED) => None,
        Err(trouble) if done.at >= OWN => Some(if trouble.error == TAKEN {
            format!("Auf {} gibt es schon einen Ordner „Programme“, in den nicht nur Administratoren schreiben dürfen. Benenne ihn um, dann geht es.", done.to)
        } else {
            format!("Neue Programme kommen weiter an den alten Ort. {}", reason(trouble.error))
        }),
        Err(trouble) => {
            let file = if trouble.path.is_empty() { String::new() } else { format!("\n\n{}", text(&trouble.path)) };
            Some(format!("„{name}“ ist nicht umgezogen. {}{file}\n\nAm alten Ort ist alles noch da: {}", reason(trouble.error), done.from))
        }
    }
}
/// `MOVED`: neu zeichnen, und am Ende sagen, was nicht ging
pub unsafe fn moved(window: u64, last: bool, done: i64) {
    let Some(app) = app(window) else { return };
    if !last {
        if app.page == PLACES {
            repaint(window);
        }
        return;
    }
    let done = Box::from_raw(done as *mut Done);
    app.places.job = None;
    if app.places.closing {
        gui::DestroyWindow(window);
        return;
    }
    if matches!(app.page, PLACES | PLACE) {
        app.places.open(window, PLACES);
        settle(window);
    }
    if let Some(message) = say(&done) {
        MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
}
unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    app.hot = None;
    scroll(window, 0);
    repaint(window);
}
/// Das Fenster soll zu. `false`, wenn es noch offen bleibt
pub unsafe fn may_close(window: u64) -> bool {
    let Some(name) = app(window).and_then(|app| app.places.job.as_ref().map(|job| KINDS[job.at].name)) else { return true };
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
    let message = format!("„{name}“ zieht gerade um. Abbrechen und schließen? Verloren geht nichts.");
    let yes = MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6;
    let Some(app) = app(window) else { return false };
    if yes && app.places.is_busy() {
        app.places.stop(true); // Zu geht es, wenn der Thread aufgeräumt hat.
        return false;
    }
    yes || !app.places.is_busy()
}
/// Fragt nach einem Ordner.
pub unsafe fn browse(window: u64, title: &str) -> Option<String> {
    let title = wide(title);
    let list = SHBrowseForFolderW(&[window, 0, 0, title.as_ptr() as u64, 0, 0, 0, 0]);
    if list.is_null() {
        return None;
    }
    let mut path = [0u16; 260];
    let good = SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
    CoTaskMemFree(list);
    good.then(|| String::from_utf16_lossy(slice(path.as_ptr())))
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.places;
    let result = match what {
        Do::One(at) => {
            page.choose(at);
            return crate::act(window, Action::Page(PLACE));
        }
        Do::Drive(letter) => {
            page.goal = Goal::Drive(letter);
            Ok(())
        }
        Do::Other => match browse(window, "Wo soll der Ordner liegen?") {
            Some(path) => {
                // Während der Dialog offen war, kann sich alles geändert haben.
                let Some(app) = self::app(window) else { return };
                let result = app.places.check(&path);
                if result.is_ok() {
                    app.places.goal = Goal::Folder(path);
                    app.places.goal = app.places.tidy();
                }
                result
            }
            None => Ok(()),
        },
        Do::Take(take) => {
            page.take = take;
            Ok(())
        }
        Do::Cancel => return crate::act(window, Action::Back),
        Do::Go => match page.go(window) {
            Ok(()) => return crate::act(window, Action::Back),
            result => result,
        },
        Do::Stop => {
            page.stop(false);
            Ok(())
        }
    };
    settle(window);
    if let Err(message) = result {
        MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
}
impl Page {
    /// Wer den üblichen Ordner von Hand aussucht, meint das Laufwerk.
    unsafe fn tidy(&self) -> Goal {
        match &self.goal {
            Goal::Folder(path) if same(&units(path), &units(&usual(self.at, letter_of(path)))) => Goal::Drive(letter_of(path)),
            goal => goal.clone(),
        }
    }
}
/// Wo die Bilder liegen
pub unsafe fn pictures() -> String {
    path_of(1)
}
