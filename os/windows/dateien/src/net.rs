// SPDX-License-Identifier: GPL-2.0-or-later
//! „Netzwerk“: verbundene Laufwerke und die Geräte, bei denen sich der Benutzer selbst angemeldet hat. Gesucht wird im Netz nichts, und
//! das Fenster fragt nie selbst einen anderen Rechner, das geschieht immer in einem eigenen Thread.
use crate::{art, disk, folder::{Entry, Extra, Pane, Place}, menu::Line, start::Page, store, ui::{self, Font, Ui, LEFT}, view::{self, Grid}, *};
use alloc::string::ToString;
use art::{Kind, Lines};
use client::ntdll::{NyuQueryShares, RtlNtStatusToDosError};
use grafik::theme::*;
use gui::Height;
use krypto::Secret;
use nt::{share::*, Status};

/// Der freie Platz einer Freigabe ist gemessen.
pub const MEASURED: u32 = 0x8010;
/// Das Abmelden ist fertig (`Left`).
pub const LEFT_DEVICE: u32 = 0x8011;
/// So oft liest die Seite neu, solange sie vorn ist.
pub const EVERY: u64 = 5000;
/// So alt darf eine Messung werden, bevor der Server noch einmal gefragt wird. Danach versucht es der Kernel auch bei einem stillen wieder.
const FRESH: u64 = 15_000;
/// Farbe von allem, was im Netz liegt
pub const COLOR: u32 = 0x1f9d76;
pub const DRIVE_COLOR: u32 = 0x2f8fe0;
pub const NET: Lines = &[&[(55, 12), (105, 12), (105, 52), (55, 52), (55, 12)], &[(8, 108), (58, 108), (58, 148), (8, 148), (8, 108)], &[(102, 108), (152, 108), (152, 148), (102, 148), (102, 108)],
    &[(80, 52), (80, 80)], &[(33, 108), (33, 80), (127, 80), (127, 108)]];
pub const NAS: Lines = &[&[(20, 14), (140, 14), (140, 146), (20, 146), (20, 14)], &[(20, 58), (140, 58)], &[(20, 102), (140, 102)], &[(112, 36), (114, 36)], &[(112, 80), (114, 80)], &[(112, 124), (114, 124)]];
pub const LOCK: Lines = &[&[(40, 72), (120, 72), (120, 132), (40, 132), (40, 72)], &[(55, 72), (55, 50), (62, 36), (80, 30), (98, 36), (105, 50), (105, 72)]];

#[bridge::import]
#[link(name = "mpr", kind = "raw-dylib")]
extern "system" {
    fn WNetCancelConnection2W(name: *const u16, flags: u32, force: i32) -> u32;
    fn WNetGetConnectionW(local: *const u16, remote: *mut u16, size: *mut u32) -> u32;
}
/// DATA_BLOB
#[repr(C)]
struct Blob {
    size: u32,
    data: *mut u8,
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptProtectData(data: *const Blob, about: *const u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
    fn CryptUnprotectData(data: *const Blob, about: *mut *mut u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(place: u64) -> u64;
}
/// Dort sind noch Dateien offen.
const OPEN_FILES: u32 = 2401;
/// Auch nach dem nächsten Anmelden nicht mehr verbinden
const UPDATE_PROFILE: u32 = 1;

/// Eine Verbindung, wie der Kernel sie nennt. Ohne `share` ist es nur die Anmeldung.
#[derive(Clone)]
pub struct Known {
    pub letter: Option<u16>,
    pub server: String,
    pub share: String,
    pub user: String,
    pub state: u32,
    pub sealed: bool,
}
/// Ohne Namen die Verbindungen des Benutzers, das kostet nichts. Mit Namen die Freigaben dieses Servers, das kann dauern.
fn ask(server: &str) -> Result<String, u32> {
    let name: Vec<u16> = server.encode_utf16().collect();
    let mut buffer = vec![0u16; 2048];
    loop {
        let mut needed = 0;
        match unsafe { NyuQueryShares(name.as_ptr(), name.len() as u64, buffer.as_mut_ptr(), 2 * buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => return Ok(String::from_utf16_lossy(&buffer[..needed as usize / 2])),
            Status::BUFFER_TOO_SMALL if needed < 1 << 24 => buffer = vec![0; needed as usize],
            status => return Err(unsafe { RtlNtStatusToDosError(status) }.max(1)),
        }
    }
}
/// Ändert sich, sobald etwas verbunden oder getrennt wird oder ein Server verstummt.
pub fn state() -> String {
    ask("").unwrap_or_default()
}
pub fn known() -> Vec<Known> {
    state().lines().filter_map(|line| {
        let parts: Vec<&str> = line.split('|').collect();
        let [letter, remote, user, state, _, _, sealed] = parts[..] else { return None };
        let (server, share) = remote.strip_prefix(r"\\")?.split_once('\\')?;
        Some(Known { letter: letter.encode_utf16().next(), server: server.into(), share: share.into(), user: user.into(), state: state.parse().ok()?, sealed: sealed == "1" })
    }).collect()
}
/// Ist der Benutzer bei diesem Rechner angemeldet?
pub fn is_known(server: &str) -> bool {
    known().iter().any(|one| same(&units(&one.server), &units(server)))
}
/// Eine Freigabe, die ein Server anbietet
pub struct Offer {
    pub name: String,
    /// `w` schreiben, `r` nur lesen, `-` kein Zutritt, leer unbekannt
    pub rights: String,
    pub about: String,
}
pub fn offers(server: &str) -> Result<Vec<Offer>, u32> {
    Ok(ask(server)?.lines().filter_map(|line| {
        let mut parts = line.splitn(4, '|');
        let (name, kind, rights, about) = (parts.next()?, parts.next()?.parse::<u32>().ok()?, parts.next()?, parts.next()?);
        // Nur Ordner, und nicht die der Verwaltung
        (kind == 0 && !name.ends_with('$')).then(|| Offer { name: name.into(), rights: rights.into(), about: about.into() })
    }).collect())
}
/// Der Rechner aus `\\nas` oder `\\nas\Fotos\…`
pub fn server_of(path: &[u16]) -> Option<String> {
    let rest = path.strip_prefix(&[92, 92])?;
    let server = rest.split(|&unit| unit == 92).next().filter(|server| !matches!(server, [] | [63] | [46]))?;
    Some(text(server))
}
/// Nur der Rechner, ohne Freigabe
pub fn is_server(path: &[u16]) -> bool {
    server_of(path).is_some() && !path[2..].strip_suffix(&[92]).unwrap_or(&path[2..]).contains(&92)
}
/// Eine Ebene höher. Über einem Netzlaufwerk liegt sein Rechner, darüber „Netzwerk“.
pub fn above(place: &Place) -> Option<Place> {
    let path = place.folder()?;
    if is_server(path) {
        return Some(Place::Network);
    }
    if path.len() <= 3 && disk::is_far(path) {
        let server = known().into_iter().find(|one| one.letter == path.first().copied());
        return Some(server.map_or(Place::Network, |one| Place::Folder(units(&format!(r"\\{}", one.server)))));
    }
    Some(parent(path).map_or(Place::Start, Place::Folder))
}
/// Was ein Server anbietet, als Ordner. Gefragt wird nur einer, bei dem der Benutzer angemeldet ist.
pub fn folders(path: &[u16]) -> Result<Vec<Entry>, u32> {
    let server = server_of(path).ok_or(53u32)?;
    Ok(offers(&server)?.into_iter().map(|offer| {
        let name = units(&offer.name);
        entry(name.clone(), join(path, &name), Extra::Offer)
    }).collect())
}
fn entry(name: Path, path: Path, extra: Extra) -> Entry {
    Entry { name, path, from: None, folder: true, hidden: false, size: 0, time: 0, more: [0; 3], attributes: 0, kind: Kind::Folder, selected: false, labels: Vec::new(), link: None, extra }
}

/// Gemessener Platz einer Freigabe
struct Space {
    found: Option<(u64, u64)>,
    when: u64,
    asking: bool,
}
static SPACES: client::Mutex<BTreeMap<Path, Space>> = client::Mutex::new(BTreeMap::new());
/// Laufwerk oder Freigabe, auf der das liegt
fn root(path: &[u16]) -> Option<Path> {
    match path {
        [letter, 58, ..] => Some(vec![*letter, 58, 92]),
        [92, 92, rest @ ..] => {
            let mut parts = rest.split(|&unit| unit == 92).filter(|part| !part.is_empty());
            let (server, share) = (parts.next()?, parts.next()?);
            Some([&[92, 92], server, &[92], share, &[92]].concat())
        }
        _ => None,
    }
}
/// Ganzer und freier Platz einer Freigabe, so wie er zuletzt war. Ist das eine Weile her, fragt ein Thread nach, danach kommt `MEASURED`.
pub fn space(window: u64, path: &[u16]) -> Option<(u64, u64)> {
    let root = root(path)?;
    let now = unsafe { GetTickCount64() };
    let mut spaces = SPACES.lock();
    let space = spaces.entry(root.clone()).or_insert(Space { found: None, when: 0, asking: false });
    let found = space.found;
    if !space.asking && (space.when == 0 || now - space.when > FRESH) {
        space.asking = true;
        drop(spaces);
        disk::spawn(Box::new(move || {
            let found = disk::space(&root);
            let changed = SPACES.lock().get_mut(&root).is_some_and(|space| {
                let changed = space.found != found;
                *space = Space { found, when: unsafe { GetTickCount64() }.max(1), asking: false };
                changed
            });
            if changed {
                unsafe { PostMessageW(window, MEASURED, 0, 0) };
            }
        }));
    }
    found
}

const KEY: &str = r"Software\NyuOS\Dateien\Netzwerk";
const DEVICES: &str = "Geräte";
const LOGINS: &str = r"Software\NyuOS\Dateien\Netzwerk\Anmeldungen";
/// Ein Gerät, bei dem der Benutzer schon einmal angemeldet war
#[derive(Clone)]
pub struct Device {
    pub server: String,
    pub user: String,
    /// Wann zuletzt
    pub time: u64,
}
pub fn devices() -> Vec<Device> {
    store::lines(KEY, DEVICES).iter().filter_map(|line| {
        let mut parts = line.splitn(3, '|');
        Some(Device { time: parts.next()?.parse().ok()?, server: parts.next()?.into(), user: parts.next()?.into() })
    }).collect()
}
fn keep(all: &[Device]) -> bool {
    let lines: Vec<String> = all.iter().map(|one| format!("{}|{}|{}", one.time, one.server, one.user)).collect();
    store::set_lines(KEY, DEVICES, &lines)
}
fn is(device: &Device, server: &str) -> bool {
    same(&units(&device.server), &units(server))
}
/// Merkt sich das Gerät, damit es auch ohne Verbindung in der Liste steht.
pub fn remember(server: &str, user: &str) {
    let mut all = devices();
    // Einmal in der Stunde reicht.
    let recent = |one: &Device| one.user == user && disk::now().saturating_sub(one.time) < 3600 * 10_000_000;
    if all.iter().any(|one| is(one, server) && recent(one)) {
        return;
    }
    all.retain(|one| !is(one, server));
    all.push(Device { server: server.into(), user: user.into(), time: disk::now() });
    keep(&all);
}
/// Nimmt das Gerät aus der Liste, samt gemerkter Anmeldung.
pub fn forget(server: &str) -> bool {
    forget_login(server);
    let mut all = devices();
    all.retain(|one| !is(one, server));
    keep(&all)
}
fn cross(bytes: &[u8], server: &str, protect: bool) -> Option<Secret> {
    // Wer den Namen des Geräts austauscht, bekommt das Kennwort damit nicht auf.
    let bound = format!(r"NyuOS \\{}", server.to_lowercase());
    let blob = |bytes: &[u8]| Blob { size: bytes.len() as u32, data: bytes.as_ptr().cast_mut() };
    let (more, mut out) = (blob(bound.as_bytes()), Blob { size: 0, data: core::ptr::null_mut() });
    unsafe {
        let good = match protect {
            true => CryptProtectData(&blob(bytes), null(), &more, 0, 0, 0, &mut out),
            false => CryptUnprotectData(&blob(bytes), core::ptr::null_mut(), &more, 0, 0, 0, &mut out),
        };
        if good == 0 || out.data.is_null() {
            return None;
        }
        let found = core::slice::from_raw_parts_mut(out.data, out.size as usize);
        let copy = Secret::new(found);
        krypto::wipe(found);
        LocalFree(out.data as u64);
        Some(copy)
    }
}
/// Die gemerkte Anmeldung, verschlüsselt mit dem Schlüssel des Kontos
pub fn login(server: &str) -> Option<Secret> {
    store::bytes(LOGINS, &server.to_lowercase(), 4096).and_then(|sealed| cross(&sealed, server, false))
}
pub fn keep_login(server: &str, password: &[u8]) -> bool {
    cross(password, server, true).is_some_and(|sealed| store::set_bytes(LOGINS, &server.to_lowercase(), &sealed))
}
pub fn forget_login(server: &str) {
    store::remove(LOGINS, &server.to_lowercase());
}

pub struct Left {
    server: String,
    error: u32,
}
/// Buchstaben, die nach dem Anmelden wieder zu diesem Rechner führen sollen, auch wenn sie gerade nicht verbunden sind
pub fn saved_letters(server: &str) -> Vec<u16> {
    (65..=90u16).filter(|&letter| behind(letter).is_some_and(|remote| server_of(&units(&remote)).is_some_and(|other| same(&units(&other), &units(server))))).collect()
}
/// Die Freigabe hinter einem Buchstaben, verbunden oder nur gemerkt
pub fn behind(letter: u16) -> Option<String> {
    const UNAVAILABLE: u32 = 1201;
    let (mut buffer, mut size) = ([0u16; 600], 600);
    let error = unsafe { WNetGetConnectionW([letter, 58, 0].as_ptr(), buffer.as_mut_ptr(), &mut size) };
    matches!(error, 0 | UNAVAILABLE).then(|| text(buffer.split(|&unit| unit == 0).next().unwrap_or(&[])))
}
/// Trennt alles von diesem Rechner. Das kann zwei Sekunden dauern, also nie im Fenster.
pub fn leave(server: &str, force: bool) -> u32 {
    let letters = saved_letters(server);
    unsafe {
        // Erst alles auf einmal: Ist dort noch etwas offen, bleibt so auch alles verbunden.
        let error = WNetCancelConnection2W(wide(&format!(r"\\{server}")).as_ptr(), 0, force.into());
        if error == OPEN_FILES {
            return error;
        }
        letters.iter().for_each(|&letter| _ = WNetCancelConnection2W([letter, 58, 0].as_ptr(), UPDATE_PROFILE, force.into()));
    }
    0
}
fn sign_out(window: u64, server: String, force: bool) {
    disk::spawn(Box::new(move || {
        let error = leave(&server, force);
        let left = Box::into_raw(Box::new(Left { server, error }));
        unsafe {
            if PostMessageW(window, LEFT_DEVICE, 0, left as i64) == 0 {
                drop(Box::from_raw(left));
            }
        }
    }));
}
pub unsafe fn left(window: u64, left: Left) {
    if left.error == OPEN_FILES {
        if act::sure(window, &format!("Auf „{}“ sind noch Dateien offen. Trotzdem abmelden?", left.server)) {
            sign_out(window, left.server, true);
        }
        return;
    }
    // Wer sich abmeldet, will auch nicht, dass ein Klick wieder hineinführt.
    forget_login(&left.server);
    changed(window);
}
/// Etwas ist verbunden, getrennt, verstummt oder gemessen.
pub unsafe fn changed(window: u64) {
    let Some(app) = app(window) else { return };
    app.measure(window);
    app.tabs.iter_mut().flat_map(|tab| &mut tab.panes).filter(|pane| matches!(pane.place, Place::Start | Place::Network)).for_each(|pane| pane.load(window));
    update(window);
}

/// Was die Seite zeigt: erst die Laufwerke, dann die Geräte. Läuft in einem eigenen Thread, wartet aber auf keinen Server.
pub fn list(window: u64) -> Vec<Entry> {
    let known = known();
    let mut all: Vec<Entry> = known.iter().filter_map(|one| {
        let path = vec![one.letter?, 58, 92];
        let space = space(window, &path).filter(|_| one.state != SHARE_LOST);
        let remote = format!(r"\\{}\{}", one.server, one.share);
        Some(entry(units(&disk::title(&path)), path, Extra::Share { space, state: one.state, remote }))
    }).collect();
    let mut devices = devices();
    for one in &known {
        if one.state == SHARE_READY {
            remember(&one.server, &one.user);
        }
        if !devices.iter().any(|device| is(device, &one.server)) {
            devices.push(Device { server: one.server.clone(), user: one.user.clone(), time: disk::now() });
        }
    }
    devices.sort_by(|a, b| ordner::names::order(&units(&a.server), &units(&b.server)));
    all.extend(devices.into_iter().map(|device| {
        let now = known.iter().find(|one| is(&device, &one.server));
        // Ohne Laufwerk fragt sonst niemand, ob es ihn wieder gibt.
        if let Some(one) = now.filter(|one| one.state == SHARE_LOST && !known.iter().any(|other| other.letter.is_some() && other.server == one.server)) {
            retry(one.server.clone());
        }
        let path = units(&format!(r"\\{}", device.server));
        Entry { time: device.time, ..entry(units(&device.server), path, Extra::Device { user: now.map_or(device.user, |one| one.user.clone()), state: now.map(|one| one.state), sealed: now.is_some_and(|one| one.sealed) }) }
    }));
    all
}
fn retry(server: String) {
    static ASKING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !ASKING.swap(true, Relaxed) {
        disk::spawn(Box::new(move || {
            let _ = ask(&server);
            ASKING.store(false, Relaxed);
        }));
    }
}
/// Für die Zeile unten
pub fn summary(pane: &Pane) -> String {
    let drives = pane.entries.iter().filter(|entry| matches!(entry.extra, Extra::Share { .. })).count();
    format!("{}, {}", view::count(drives, "Laufwerk", "Laufwerke"), view::count(pane.entries.len() - drives, "Gerät", "Geräte"))
}
/// Was in der Liste der Freigaben eines Rechners geht. Anlegen und löschen lassen sie sich von hier aus nicht.
pub fn can_server(action: Action) -> bool {
    !matches!(action, Action::Cut | Action::Paste | Action::PasteInto | Action::OpenWith | Action::RunAsAdmin | Action::RunAsAgent | Action::Rename | Action::Across(_) | Action::Zip | Action::Extract | Action::Link | Action::Resize
        | Action::Delete | Action::Destroy | Action::Restore | Action::NewFolder | Action::NewFile | Action::Fresh(_) | Action::Console | Action::Properties)
}
/// Trennt ein Netzlaufwerk, auch für das nächste Anmelden.
pub unsafe fn unplug(window: u64, path: &[u16]) {
    let Some(&letter) = path.first() else { return };
    let cut = |force: i32| WNetCancelConnection2W([letter, 58, 0].as_ptr(), UPDATE_PROFILE, force);
    let mut error = cut(0);
    if error == OPEN_FILES && act::sure(window, "Dort sind noch Dateien offen. Trotzdem trennen?") {
        error = cut(1);
    }
    if !matches!(error, 0 | OPEN_FILES) {
        act::tell(window, "Das Laufwerk ließ sich nicht trennen.");
    }
    tree::refresh(window);
    changed(window);
}
/// Öffnet das Fenster „Verbinden“, mit `path` gleich für dieses Gerät.
pub unsafe fn connect(path: &[u16]) {
    shell::window(&format!("/verbinden \"{}\"", text(path)));
}
/// Der Rechner in dieser Zeile
unsafe fn device_at(window: u64, pane: usize, at: usize) -> Option<String> {
    app(window)?.tab().panes.get(pane)?.at(at).and_then(|entry| server_of(&entry.path))
}
pub unsafe fn run(window: u64, action: Action) {
    match action {
        Action::Connect => connect(&[]),
        Action::SignIn(pane, at) => {
            if let Some(server) = device_at(window, pane, at) {
                connect(&units(&format!(r"\\{server}")));
            }
        }
        Action::SignOut(pane, at) => {
            if let Some(server) = device_at(window, pane, at) {
                sign_out(window, server, false);
            }
        }
        Action::Shares(pane, at) => {
            if let Some(server) = device_at(window, pane, at) {
                if let Some(app) = app(window) {
                    app.tab_mut().active = pane;
                }
                act::go(window, Place::Folder(units(&format!(r"\\{server}"))));
            }
        }
        Action::Unplug => {
            if let Some(path) = app(window).and_then(|app| app.pane().only()).map(|entry| entry.path.clone()) {
                unplug(window, &path);
            }
        }
        Action::Attach => {
            if let Some(entry) = app(window).and_then(|app| app.pane().only()) {
                connect(&entry.path);
            }
        }
        Action::ForgetDevice => {
            let server = app(window).and_then(|app| app.pane().only()).and_then(|entry| server_of(&entry.path));
            if server.is_some_and(|server| !forget(&server)) {
                act::tell(window, "Das ließ sich nicht merken.");
            }
            changed(window);
        }
        _ => {}
    }
}

const EDGE: i32 = 24;
const GAP: i32 = 14;
const CARD: i32 = 108;
const HEAD: i32 = 32;
const ROW: i32 = 62;
/// Wo die Überschrift der Laufwerke anfängt, darüber steht der Name der Seite.
const TOP: i32 = 84;
const TWO: i32 = 560;
const TITLE: &str = "Netzwerk";
const FOOT: &str = "NyuOS meldet sich nur bei Geräten an, die du selbst verbunden hast.";
/// Ein gefüllter Knopf für das, worum es geht
pub fn main_button(ui: &mut Ui, area: Rect, action: Action, text: &str) {
    filled_button(ui, area, action, text, COLOR);
}
pub fn filled_button(ui: &mut Ui, area: Rect, action: Action, text: &str, color: u32) {
    ui.item(area, action);
    let back = grafik::readable(ui::tint().unwrap_or(color));
    let back = if ui.hot(action) { grafik::mix(back, 0, 24) } else { back };
    if ui.focused(action) {
        ui.round(&area.grown(3), gui::BUTTON_RADIUS + 3, CANVAS, INK);
    }
    ui.round(&area, gui::BUTTON_RADIUS, back, back);
    ui.write(Font::Normal, area, ON_ACCENT, text, LEFT | 1);
}
/// Wo auf der Seite was liegt
pub fn page(pane: &Pane, width: i32) -> Page {
    let room = (width - 2 * EDGE).max(80);
    let columns = if room >= TWO { 2 } else { 1 };
    let card = (room - (columns - 1) * GAP) / columns;
    let cards = (0..pane.shown.len()).take_while(|&at| pane.at(at).is_some_and(|entry| matches!(entry.extra, Extra::Share { .. }))).count();
    let top = TOP + HEAD + 6;
    let mut cells: Vec<Rect> = (0..cards as i32).map(|at| Rect::sized(EDGE + at % columns * (card + GAP), top + at / columns * (CARD + GAP), card, CARD)).collect();
    let choice = cells.last().map_or(top + 30, |last| last.bottom) + 18;
    let rows = choice + HEAD + 6;
    cells.extend((0..(pane.shown.len() - cards) as i32).map(|at| Rect::sized(EDGE, rows + at * ROW, room, ROW)));
    let height = if cells.len() > cards { rows + (cells.len() - cards) as i32 * ROW } else { choice } + 56;
    Page { cells, cards, choice, height }
}
impl App {
    pub fn draw_network(&self, ui: &mut Ui, index: usize, grid: &Grid, page: &Page, active: bool) {
        let pane = &self.tab().panes[index];
        let (left, right, top) = (grid.body.left + EDGE, grid.body.right - EDGE, grid.body.top - pane.scroll);
        ui.fill(grid.body, CANVAS);
        ui.mark(left, top + 20, COLOR, NET);
        let wide = ui.button_width("Verbinden …") + 6;
        ui.write(Font::Title, Rect::new(left + 58, top + 20, right - wide - 10, top + 64), INK, TITLE, LEFT);
        main_button(ui, Rect::sized(right - wide, top + 26, wide, 32), Action::Connect, "Verbinden …");
        ui.write(Font::Section, Rect::new(left, top + TOP, right, top + TOP + HEAD), INK, "Verbundene Laufwerke", LEFT);
        if page.cards == 0 {
            let words = if pane.filter.is_empty() { "Noch keins. Mit „Verbinden …“ kommt ein NAS oder ein anderer PC dazu." } else { "Nichts gefunden." };
            ui.text(Rect::new(left, top + TOP + HEAD, right, top + TOP + HEAD + 30), MUTED, words);
        }
        let rows = page.cells.len() - page.cards;
        if rows > 0 {
            ui.write(Font::Section, Rect::new(left, top + page.choice, right, top + page.choice + HEAD), INK, "Geräte", LEFT);
            let first = page.cells[page.cards];
            ui.card(&Rect::new(left, top + first.top, right, top + first.top + rows as i32 * ROW));
        }
        for at in grid.visible(pane.scroll) {
            let (Some(entry), area) = (pane.at(at), grid.cell(at).moved(0, -pane.scroll)) else { continue };
            match &entry.extra {
                Extra::Share { space, state, remote } => self.draw_share(ui, index, at, entry, area, active, (*space, *state, remote)),
                Extra::Device { user, state, sealed } => self.draw_device(ui, index, at, entry, area, active, (user, *state, *sealed), at > page.cards),
                _ => {}
            }
        }
        let foot = top + page.height - 46;
        ui.picture(Rect::sized(left + 1, foot + 3, 18, 18), CANVAS, |canvas| art::lines(canvas, LOCK, 0, 0, 18, ui::washed(MUTED)));
        ui.text(Rect::new(left + 28, foot, right, foot + 24), MUTED, FOOT);
    }
    /// Farbe eines Eintrags, je nachdem, was mit ihm los ist
    fn shade_of(&self, ui: &Ui, action: Action, entry: &Entry, active: bool) -> u32 {
        match (entry.selected, active) {
            (true, true) => SELECTED,
            (true, false) => ELEVATED,
            _ if ui.hot(action) => CANVAS,
            _ => SURFACE,
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn draw_share(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool, (space, state, remote): (Option<(u64, u64)>, u32, &str)) {
        let action = Action::Row(index, at);
        ui.item(area, action);
        let back = self.shade_of(ui, action, entry, active);
        ui.lift(&area, gui::CARD_RADIUS, back, Height::Card);
        if self.keys && active && self.tab().panes[index].cursor == at {
            ui.round(&area, gui::CARD_RADIUS, back, CONTROL);
        }
        ui.sign_in(&Rect::sized(area.left + 16, area.top + 15, 44, 44), COLOR, NAS);
        let (left, right) = (area.left + 74, area.right - 16);
        let line = |y: i32| Rect::new(left, area.top + y, right, area.top + y + 20);
        ui.write(Font::Section, line(14), INK, &text(&entry.name), LEFT);
        match space {
            _ if state == SHARE_LOST => {
                ui.text(line(36), DANGER, "Nicht erreichbar");
                ui.text(line(56), MUTED, "Versucht es von selbst wieder");
            }
            Some((all, free)) if all > 0 => {
                let tone = grafik::readable(ui::tint().unwrap_or(COLOR));
                let tone = match nt::space::room(free, all) { nt::space::Room::Full => DANGER, nt::space::Room::Tight => 0xe58a2b, _ => tone };
                ui.bar(&Rect::new(left, area.top + 41, right, area.top + 49), all - free.min(all), all, tone);
                ui.text(line(55), MUTED, &format!("{} frei von {}", ordner::names::size(free), ordner::names::size(all)));
            }
            _ => ui.text(line(36), MUTED, if state == SHARE_READY { "Verbunden" } else { "Verbindet sich gerade" }),
        }
        ui.text(line(75), MUTED, remote);
    }
    #[allow(clippy::too_many_arguments)]
    fn draw_device(&self, ui: &mut Ui, index: usize, at: usize, entry: &Entry, area: Rect, active: bool, (user, state, sealed): (&str, Option<u32>, bool), line: bool) {
        let action = Action::Row(index, at);
        // Die Knöpfe zuerst: Was zuerst kommt, gilt.
        let buttons: &[(&str, Action, bool)] = match state {
            Some(_) if area.width() >= 470 => &[("Freigaben zeigen", Action::Shares(index, at), false), ("Abmelden", Action::SignOut(index, at), false)],
            Some(_) => &[("Abmelden", Action::SignOut(index, at), false)],
            None => &[("Anmelden …", Action::SignIn(index, at), false)],
        };
        let widths: i32 = buttons.iter().map(|one| ui.button_width(one.0) + 8).sum();
        let before = ui.items.len();
        ui.item(area, action);
        let back = self.shade_of(ui, action, entry, active);
        let ring = self.keys && active && self.tab().panes[index].cursor == at;
        if back != SURFACE || ring {
            ui.round(&Rect { left: area.left + 5, right: area.right - 5, top: area.top + 5, bottom: area.bottom - 4 }, 12, back, if ring { CONTROL } else { back });
        }
        if line {
            ui.fill(Rect::new(area.left + 16, area.top, area.right - 16, area.top + 1), HAIRLINE);
        }
        ui.sign_in(&Rect::sized(area.left + 16, area.top + 9, 44, 44), COLOR, NAS);
        let about = match state {
            Some(SHARE_LOST) => "Nicht erreichbar, versucht es von selbst wieder".to_string(),
            Some(_) => format!("Angemeldet als {user}{}", if sealed { ", verschlüsselt" } else { "" }),
            None => format!("Zuletzt am {}, nicht angemeldet", view::date(entry.time).split(' ').next().unwrap_or("")),
        };
        let (left, right) = (area.left + 73, area.right - 16 - widths);
        ui.write(Font::Section, Rect::new(left, area.top + 11, right, area.top + 31), INK, &text(&entry.name), LEFT);
        ui.text(Rect::new(left, area.top + 31, right, area.top + 51), if state == Some(SHARE_LOST) { DANGER } else { MUTED }, &about);
        ui.buttons(area.right - 16, area.top + 15, buttons);
        ui.items[before..].rotate_left(1);
    }
    /// Was auf dieser Seite geht
    pub fn can_network(&self, action: Action) -> bool {
        let pane = self.pane();
        let (any, only) = (pane.selected().next().is_some(), pane.only());
        let share = only.is_some_and(|entry| matches!(entry.extra, Extra::Share { .. }));
        let device = only.and_then(|entry| if let Extra::Device { state, .. } = &entry.extra { Some(state.is_some()) } else { None });
        match action {
            Action::Open => only.is_some(),
            Action::CopyPath => any,
            Action::OpenTab => share || device == Some(true),
            Action::Console | Action::Properties | Action::Unplug => share,
            Action::ForgetDevice => device == Some(false),
            Action::Undo => !self.undo.is_empty(),
            Action::Copy | Action::Cut | Action::Paste | Action::PasteInto | Action::Favor | Action::Forget | Action::Reveal | Action::Clean(_) | Action::OpenWith | Action::RunAsAdmin | Action::RunAsAgent
                | Action::Rename | Action::Across(_) | Action::Zip | Action::Extract | Action::Link | Action::Resize | Action::Delete | Action::Destroy | Action::Restore | Action::NewFolder | Action::NewFile | Action::Fresh(_)
                | Action::Look | Action::As(_) | Action::Sort(_) | Action::GroupBy(_) | Action::Show(_) | Action::MoreColumns | Action::Everywhere => false,
            _ => true,
        }
    }
}
/// Rechtsklick auf der Seite oder auf eine Freigabe eines Rechners
pub fn context(app: &App) -> Vec<Line> {
    let line = |action: Action| Line::new(app, action);
    let plain = |action: Action, name: &str| Line::on(action, name, "", false);
    let index = app.tab().active;
    let pane = app.pane();
    let Some(entry) = pane.only() else { return vec![plain(Action::Connect, "Verbinden …"), Line::GAP, line(Action::Refresh)] };
    let at = pane.cursor;
    match &entry.extra {
        Extra::Offer => vec![line(Action::Open).sign(NAS), line(Action::OpenTab), plain(Action::Attach, "Als Laufwerk verbinden …"), Line::GAP, line(Action::Copy), line(Action::CopyPath), start::favorite(app)],
        Extra::Device { state: Some(_), .. } => vec![plain(Action::Shares(index, at), "Freigaben zeigen").sign(NAS), line(Action::OpenTab), plain(Action::SignIn(index, at), "Laufwerk verbinden …"), Line::GAP,
            line(Action::CopyPath), Line::GAP, plain(Action::SignOut(index, at), "Abmelden")],
        Extra::Device { .. } => vec![plain(Action::SignIn(index, at), "Anmelden …").sign(NAS), Line::GAP, line(Action::CopyPath), Line::GAP, plain(Action::ForgetDevice, "Aus der Liste entfernen")],
        _ => vec![line(Action::Open).sign(NAS), line(Action::OpenTab), line(Action::Console), Line::GAP, line(Action::CopyPath), Line::GAP, plain(Action::Unplug, "Trennen"), line(Action::Properties).sign(art::LIST)],
    }
}
