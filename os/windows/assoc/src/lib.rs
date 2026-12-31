// SPDX-License-Identifier: GPL-2.0-or-later
//! Welches Programm zu einer Dateiart gehört, gemeinsam für `shell32` und `shlwapi`.
//!
//! Es steht wie bei Windows in der Registry: `.txt` nennt eine Klasse, und die unter `shell\open\command` den Befehl.
//! Was der Benutzer einstellt, geht dem System vor. Mit Administratorrechten zählt nur das System, sonst könnte jedes
//! Programm des Benutzers dort einen Befehl hinterlegen und so an diese Rechte kommen.
#![no_std]
extern crate alloc;
pub mod handler;

use alloc::vec::Vec;
use base::text::slice;
use client::kernel32::*;
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32)
        -> u32;
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32;
    fn RegEnumKeyW(key: u64, index: u32, name: *mut u16, size: u32) -> u32;
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn CheckTokenMembership(token: u64, group: *const u8, member: *mut i32) -> i32;
}
const CLASSES: u64 = 0x8000_0000;
const USER: u64 = 0x8000_0001;
const MACHINE: u64 = 0x8000_0002;
/// Dahinter stehen die Art der Adresse und `\UserChoice`, genau wie bei Windows.
const CHOICES: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\";
const CHOICE: &str = r"\UserChoice";
/// Dasselbe für Dateien, dahinter steht die Endung mit dem Punkt.
const FILES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\";
/// Hier melden sich Programme an, die sich als Standard wählen lassen.
const REGISTERED: &str = r"Software\RegisteredApplications";
const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\";
const SLASH: u16 = b'\\' as u16;
const QUOTE: u16 = b'"' as u16;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
unsafe fn is_admin() -> bool {
    // S-1-5-32-544, im Zweifel ja
    const ADMINS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];
    let mut member = 0;
    CheckTokenMembership(0, ADMINS.as_ptr(), &mut member) == 0 || member != 0
}
/// Text ohne 0 aus einem Schlüssel, Variablen sind schon eingesetzt.
unsafe fn text(root: u64, path: &[u16], name: &[u16]) -> Option<Vec<u16>> {
    let [path, name] = [path, name].map(|text| text.iter().copied().chain([0]).collect::<Vec<u16>>());
    let mut buffer = alloc::vec![0u16; 4096];
    let mut size = 8190;
    let good = RegGetValueW(root, path.as_ptr(), name.as_ptr(), 2, null_mut(), buffer.as_mut_ptr().cast(), &mut size) == 0;
    good.then(|| slice(buffer.as_ptr()).to_vec())
}
/// Dasselbe unter den Klassen
unsafe fn read(class: &[u16], below: &str, name: &str) -> Option<Vec<u16>> {
    let path = [class, &wide(below)].concat();
    let own = || text(USER, &[&wide(r"Software\Classes\"), &path[..]].concat(), &wide(name));
    (!is_admin()).then(own).flatten().or_else(|| text(CLASSES, &path, &wide(name)))
}
/// Namen aller Werte eines Schlüssels
unsafe fn values(root: u64, path: &[u16]) -> Vec<Vec<u16>> {
    let (mut key, mut all) = (0, Vec::new());
    let path: Vec<u16> = path.iter().copied().chain([0]).collect();
    // KEY_QUERY_VALUE
    if RegOpenKeyExW(root, path.as_ptr(), 0, 1, &mut key) != 0 {
        return all;
    }
    for index in 0.. {
        let (mut name, mut size) = ([0u16; 256], 256);
        match RegEnumValueW(key, index, name.as_mut_ptr(), &mut size, 0, null_mut(), null_mut(), null_mut()) {
            0 => all.push(slice(name.as_ptr()).to_vec()),
            234 => {} // ERROR_MORE_DATA: Mit so einem Namen meldet sich niemand an.
            _ => break,
        }
    }
    RegCloseKey(key);
    all
}
/// Was für alle gilt, und ohne Administratorrechte zuerst, was der Benutzer hat
unsafe fn roots() -> impl Iterator<Item = u64> {
    [USER, MACHINE].into_iter().skip(is_admin().into())
}
/// Gibt es diese Datei?
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn is_there(path: &[u16]) -> bool {
    GetFileAttributesW(path.iter().copied().chain([0]).collect::<Vec<_>>().as_ptr()) != u32::MAX
}

/// Unterschlüssel beider Seiten, jeder einmal
unsafe fn keys(below: &str) -> Vec<Vec<u16>> {
    let mut all: Vec<Vec<u16>> = Vec::new();
    let roots = [(USER, wide(r"Software\Classes\")), (CLASSES, Vec::new())];
    for (root, start) in roots.into_iter().skip(is_admin().into()) {
        for name in keys_in(root, &[start, wide(below)].concat()) {
            if !all.iter().any(|other| same(other, &name)) {
                all.push(name);
            }
        }
    }
    all
}
unsafe fn keys_in(root: u64, path: &[u16]) -> Vec<Vec<u16>> {
    let mut path = path.to_vec();
    while path.last() == Some(&SLASH) {
        path.pop();
    }
    path.push(0);
    let mut key = 0;
    const READ: u32 = 0x2_0019;
    if RegOpenKeyExW(root, path.as_ptr(), 0, READ, &mut key) != 0 {
        return Vec::new();
    }
    let mut name = [0u16; 256];
    let all = (0..).map_while(|index| (RegEnumKeyW(key, index, name.as_mut_ptr(), 256) == 0).then(|| slice(name.as_ptr()).to_vec())).collect();
    RegCloseKey(key);
    all
}
/// Vergleicht ohne Groß- und Kleinschreibung.
pub fn same(a: &[u16], b: &[u16]) -> bool {
    let low = |text: &[u16]| base::text::from_utf16(text).flat_map(char::to_lowercase).collect::<Vec<_>>();
    low(a) == low(b)
}

/// Ein Programm, das Dateien öffnen kann
pub struct Application {
    pub class: Vec<u16>,
    pub name: Vec<u16>,
    pub program: Vec<u16>,
}
const APPLICATIONS: &str = r"Applications\";
/// Name zum Anzeigen
unsafe fn name_of(class: &[u16], program: &[u16]) -> Vec<u16> {
    read(class, "", "FriendlyAppName").filter(|name| !name.is_empty()).unwrap_or_else(|| stem(program).to_vec())
}
/// Dateiname ohne Endung
fn stem(program: &[u16]) -> &[u16] {
    let file = program.rsplit(|&c| c == SLASH).next().unwrap_or(program);
    file.iter().rposition(|&c| c == b'.'.into()).map_or(file, |dot| &file[..dot])
}
/// Alle Programme unter `Applications`, die es noch gibt
///
/// # Safety
/// Ruft nur `advapi32` und `kernel32` auf, wie alles Weitere hier.
pub unsafe fn applications() -> Vec<Application> {
    let mut all: Vec<_> = keys(APPLICATIONS).into_iter().filter_map(|key| {
        let class: Vec<u16> = wide(APPLICATIONS).into_iter().chain(key).collect();
        let command = command(Target::Class(&class), &[])?;
        let program = program(&command).to_vec();
        is_there(&program).then(|| Application { name: name_of(&class, &program), class, program })
    }).collect();
    all.sort_by_key(|one| base::text::from_utf16(&one.name).flat_map(char::to_lowercase).collect::<Vec<_>>());
    all
}
/// Programme, die sich selbst für diese Dateien oder Adressen angemeldet haben. Die Klasse ist die, die sie dafür nennen.
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn registered(target: Target) -> Vec<Application> {
    let Some((below, name)) = part_of(target) else { return Vec::new() };
    let mut all: Vec<Application> = Vec::new();
    for root in roots() {
        for one in values(root, &wide(REGISTERED)) {
            let Some(place) = text(root, &wide(REGISTERED), &one) else { continue };
            let Some(class) = text(root, &[&place[..], &wide(below)].concat(), name).filter(|class| !class.is_empty()) else { continue };
            let Some(command) = command(Target::Class(&class), &[]) else { continue };
            let program = program(&command).to_vec();
            if !is_there(&program) || all.iter().any(|one| same(&one.program, &program)) {
                continue;
            }
            // Mit `@` steht der Name in einer Bibliothek, dann reicht der des Programms.
            let shown = text(root, &place, &wide("ApplicationName")).filter(|name| !matches!(name.first(), None | Some(64)));
            all.push(Application { name: shown.unwrap_or_else(|| name_of(&class, &program)), class, program });
        }
    }
    all
}
fn part_of<'a>(target: Target<'a>) -> Option<(&'static str, &'a [u16])> {
    match target {
        Target::File(ending) => Some((r"\FileAssociations", ending)),
        Target::Scheme(scheme) => Some((r"\URLAssociations", scheme)),
        _ => None,
    }
}
/// Die Klasse, die für solche Dateien oder Adressen gerade gilt
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn current_class(target: Target) -> Option<Vec<u16>> {
    match target {
        Target::File(ending) => chosen(FILES, ending).or_else(|| read(ending, "", "")).filter(|class| !class.is_empty()),
        Target::Scheme(scheme) => match chosen(CHOICES, scheme) {
            Some(class) => Some(class),
            None => read(scheme, "", "URL Protocol").map(|_| scheme.to_vec()),
        },
        _ => None,
    }
}
/// Wofür sich ein Programm unter diesem Namen angemeldet hat: Name der Dateiart oder Adresse, dazu seine Klasse. `None`: So heißt keines.
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn capabilities(application: &[u16]) -> Option<Vec<(Vec<u16>, Vec<u16>)>> {
    let (root, place) = roots().find_map(|root| Some((root, text(root, &wide(REGISTERED), application)?)))?;
    let mut all = Vec::new();
    for target in [Target::File(&[]), Target::Scheme(&[])] {
        let Some((below, _)) = part_of(target) else { continue };
        let path = [&place[..], &wide(below)].concat();
        all.extend(values(root, &path).into_iter().filter_map(|name| text(root, &path, &name).map(|class| (name, class))));
    }
    Some(all)
}
/// Nennt ein Programm selbst, welche Dateien es kann, gilt das. Sonst kann es vielleicht alles.
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn fits(class: &[u16], ending: &[u16]) -> bool {
    let path = [class, &wide(r"\SupportedTypes")].concat();
    let own = if is_admin() { Vec::new() } else { values(USER, &[&wide(r"Software\Classes\"), &path[..]].concat()) };
    let all = [own, values(CLASSES, &path)].concat();
    all.is_empty() || all.iter().any(|one| same(one, ending))
}
/// Wo ein Programm laut `App Paths` liegt, zum Beispiel `firefox.exe`
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn app_path(file: &str) -> Option<Vec<u16>> {
    let path = [wide(APP_PATHS), wide(file)].concat();
    roots().filter_map(|root| text(root, &path, &[])).map(|path| program(&path).to_vec()).find(|path| is_there(path))
}
/// Das Programm, das gerade gilt und das es noch gibt
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn current(target: Target) -> Option<Application> {
    let command = command(target, &[])?;
    let program = program(&command);
    if !is_there(program) {
        return None;
    }
    let known = registered(target).into_iter().chain(applications()).find(|one| same(&one.program, program));
    Some(known.unwrap_or_else(|| Application { class: Vec::new(), name: stem(program).to_vec(), program: program.to_vec() }))
}
unsafe fn write(class: &[u16], below: &str, text: &[u16]) -> bool {
    set(&[&wide(r"Software\Classes\"), class, &wide(below)].concat(), "", text)
}
unsafe fn set(path: &[u16], name: &str, text: &[u16]) -> bool {
    let [path, name, text] = [path, &wide(name), text].map(|text| text.iter().copied().chain([0]).collect::<Vec<u16>>());
    RegSetKeyValueW(USER, path.as_ptr(), name.as_ptr(), 1, text.as_ptr().cast(), 2 * text.len() as u32) == 0
}
/// Solche Adressen öffnet ab jetzt diese Klasse. Der Kernel lässt das nur die Einstellungen ändern, siehe `shield::guard` dort.
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn choose_scheme(scheme: &[u16], class: &[u16]) -> bool {
    let whole = [scheme, &[b':'.into()]].concat();
    self::scheme(&whole) == Some(scheme) && set(&[&wide(CHOICES), scheme, &wide(CHOICE)].concat(), "ProgId", class)
}
/// Was der Benutzer für solche Adressen (`CHOICES`) oder Dateien (`FILES`) gewählt hat, solange es das Programm noch gibt
unsafe fn chosen(place: &str, name: &[u16]) -> Option<Vec<u16>> {
    if is_admin() {
        return None;
    }
    let class = text(USER, &[&wide(place), name, &wide(CHOICE)].concat(), &wide("ProgId"))?;
    let command = command(Target::Class(&class), &[])?;
    is_there(program(&command)).then_some(class)
}
/// Merkt sich ein Programm für den Benutzer.
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn add_application(program: &[u16]) -> Option<Application> {
    if let Some(known) = applications().into_iter().find(|one| same(&one.program, program)) {
        return Some(known);
    }
    // Ein `%` wäre im Befehl ein Platzhalter.
    if program.contains(&b'%'.into()) || program.contains(&QUOTE) {
        return None;
    }
    let file = program.rsplit(|&c| c == SLASH).next()?;
    // Heißt schon ein anderes so, kommt eine Nummer davor.
    let class = (1..100).map(|i| {
        let number = if i == 1 { Vec::new() } else { wide(&alloc::format!("{i} ")) };
        wide(APPLICATIONS).into_iter().chain(number).chain(file.iter().copied()).collect::<Vec<u16>>()
    }).find(|class| command(Target::Class(class), &[]).is_none())?;
    let line: Vec<u16> = [QUOTE].into_iter().chain(program.iter().copied()).chain(wide("\" \"%1\"")).collect();
    write(&class, r"\shell\open\command", &line).then(|| Application { name: name_of(&class, program), class, program: program.to_vec() })
}
/// Endung einer Datei mit dem Punkt, falls sich dafür ein Programm wählen lässt
pub fn ending(name: &[u16]) -> Option<&[u16]> {
    let name = name.rsplit(|&c| c == SLASH || c == b'/'.into()).next()?;
    let ending = &name[name.iter().rposition(|&c| c == b'.'.into())?..];
    // Programme starten immer selbst.
    (ending.len() > 1 && !same(ending, &wide(".exe"))).then_some(ending)
}
/// Diese Dateien öffnet ab jetzt dieses Programm, `None` = wieder das übliche. Auch das lässt der Kernel nur die Einstellungen ändern.
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn choose(ending: &[u16], class: Option<&[u16]>) -> bool {
    if self::ending(ending) != Some(ending) {
        return false;
    }
    if let Some(class) = class {
        return set(&[&wide(FILES), ending, &wide(CHOICE)].concat(), "ProgId", class);
    }
    let path = [&wide(FILES), ending, &wide(CHOICE), &[0]].concat();
    let mut key = 0;
    const SET: u32 = 2;
    match RegOpenKeyExW(USER, path.as_ptr(), 0, SET, &mut key) {
        0 => {}
        error => return matches!(error, 2 | 3), // Es war nichts gewählt.
    }
    let done = matches!(RegDeleteValueW(key, wide("ProgId\0").as_ptr()), 0 | 2);
    RegCloseKey(key);
    done
}
/// Eine Dateiart und was sie öffnet
#[derive(PartialEq)]
pub struct Kind {
    pub ending: Vec<u16>,
    pub program: Vec<u16>,
    /// Vom Benutzer gewählt
    pub own: bool,
}
/// Alle Dateiarten, für die es ein Programm gibt
///
/// # Safety
/// Siehe `applications`.
pub unsafe fn kinds() -> Vec<Kind> {
    let applications = applications();
    let mut endings = keys("");
    for ending in keys_in(USER, &wide(FILES)) {
        if !is_admin() && !endings.iter().any(|one| same(one, &ending)) {
            endings.push(ending);
        }
    }
    let mut all: Vec<_> = endings.into_iter().filter(|key| key.first() == Some(&b'.'.into())).filter_map(|ending| {
        let command = command(Target::File(&ending), &[])?;
        let program = program(&command);
        let known = applications.iter().find(|one| same(&one.program, program));
        let name = known.map_or_else(|| stem(program).to_vec(), |one| one.name.clone());
        let own = chosen(FILES, &ending).is_some();
        Some(Kind { ending, program: name, own })
    }).collect();
    all.sort_by(|a, b| a.ending.cmp(&b.ending));
    all
}

/// Was geöffnet werden soll
#[derive(Clone, Copy)]
pub enum Target<'a> {
    /// Name oder Pfad einer Datei, auch nur `.txt`
    File(&'a [u16]),
    Folder,
    /// Name einer Klasse
    Class(&'a [u16]),
    /// Alles vor dem Doppelpunkt einer Adresse
    Scheme(&'a [u16]),
}
/// Befehl für eine Tätigkeit wie `open`, leer = die übliche. Die Platzhalter ersetzt `fill`.
///
/// # Safety
/// Ruft nur die Registry auf.
pub unsafe fn command(target: Target, verb: &[u16]) -> Option<Vec<u16>> {
    let classes = match target {
        Target::File(name) => {
            let name = name.rsplit(|&c| c == SLASH || c == b'/'.into()).next()?;
            let ending = &name[name.iter().rposition(|&c| c == b'.'.into())?..];
            if ending.len() < 2 {
                return None;
            }
            [chosen(FILES, ending), read(ending, "", "").filter(|class| !class.is_empty()), Some(ending.to_vec())]
        }
        Target::Folder => [Some(wide("Directory")), Some(wide("Folder")), None],
        Target::Class(name) => [Some(name.to_vec()), None, None],
        Target::Scheme(name) => match chosen(CHOICES, name) {
            Some(class) => [Some(class), None, None],
            None => {
                read(name, "", "URL Protocol")?;
                [Some(name.to_vec()), None, None]
            }
        },
    };
    classes.into_iter().flatten().filter(|class| !class.is_empty()).find_map(|class| {
        let usual = if verb.is_empty() { read(&class, r"\shell", "").filter(|verb| !verb.is_empty()) } else { None };
        let verb = usual.unwrap_or_else(|| if verb.is_empty() { wide("open") } else { verb.to_vec() });
        let class: Vec<u16> = class.into_iter().chain(wide(r"\shell\")).chain(verb).collect();
        read(&class, r"\command", "").filter(|command| !command.is_empty())
    })
}
/// Was ein Programm im Menü zu einer Datei anbietet
pub struct Verb {
    /// Mit `&` vor dem Buchstaben, der ihn auswählt
    pub title: Vec<u16>,
    pub command: Vec<u16>,
    /// Rechnet eine Bibliothek aus, siehe `handler`. Der Befehl bekommt dann alle Dateien auf einmal.
    pub together: bool,
    pub enabled: bool,
}
/// Einträge anderer Programme für das Menü. Mit `all` auch die, die Windows nur mit der Umschalttaste zeigt.
///
/// # Safety
/// Ruft nur die Registry auf.
pub unsafe fn verbs(target: Target, all: bool) -> Vec<Verb> {
    let classes = match target {
        Target::File(name) => {
            let ending = ending(name).unwrap_or(&[]);
            let class = if ending.is_empty() { None } else { current_class(Target::File(ending)) };
            let shared: Vec<u16> = wide(r"SystemFileAssociations\").into_iter().chain(ending.iter().copied()).collect();
            [class, Some(ending.to_vec()), Some(shared).filter(|_| !ending.is_empty()), Some(wide("*")), Some(wide("AllFilesystemObjects"))]
        }
        Target::Folder => [Some(wide("Directory")), Some(wide("Folder")), Some(wide("AllFilesystemObjects")), None, None],
        Target::Class(name) => [Some(name.to_vec()), None, None, None, None],
        Target::Scheme(_) => return Vec::new(),
    };
    let mut found: Vec<(Vec<u16>, Verb)> = Vec::new();
    for class in classes.into_iter().flatten().filter(|class| !class.is_empty()) {
        for key in keys(&(alloc::string::String::from_utf16_lossy(&class) + r"\shell")) {
            let is = |wanted: &str| same(&key, &wide(wanted));
            // Das Übliche steht schon im Menü.
            if ["open", "openas", "opennew", "explore", "find", "runas", "printto"].into_iter().any(is) || found.iter().any(|one| same(&one.0, &key)) {
                continue;
            }
            let path: Vec<u16> = class.iter().copied().chain(wide(r"\shell\")).chain(key.iter().copied()).collect();
            let has = |name: &str| read(&path, "", name).is_some();
            if has("LegacyDisable") || has("ProgrammaticAccessOnly") || has("Extended") && !all {
                continue;
            }
            let class = read(&path, "", "ExplorerCommandHandler").filter(|class| class.first() == Some(&b'{'.into()) && !class.contains(&b' '.into()));
            let together = class.is_some();
            let Some(command) = class.map(|class| handler::command(&class)).or_else(|| read(&path, r"\command", "").filter(|command| !command.is_empty())) else { continue };
            // Ein Verweis in eine Bibliothek (`@`) ist kein Text.
            let title = ["MUIVerb", ""].into_iter().filter_map(|name| read(&path, "", name)).find(|title| !title.is_empty() && title[0] != b'@'.into())
                .unwrap_or_else(|| if is("edit") { wide("Bearbeiten") } else if is("print") { wide("Drucken") } else { key.clone() });
            found.push((key, Verb { title, command, together, enabled: true }));
        }
    }
    found.into_iter().map(|one| one.1).collect()
}
/// Setzt Datei und Parameter ein. Nennt der Befehl die Datei nicht, kommt sie ans Ende.
pub fn fill(command: &[u16], file: &[u16], parameters: &[u16]) -> Vec<u16> {
    let (mut line, mut named, mut at) = (Vec::new(), false, 0);
    while at < command.len() {
        let next = command.get(at + 1).and_then(|&c| u8::try_from(c).ok());
        at += 2;
        match (command[at - 2] == b'%'.into(), next) {
            (true, Some(b'1' | b'l' | b'L' | b'v' | b'V')) => {
                line.extend(file);
                named = true;
            }
            (true, Some(b'*')) => line.extend(parameters),
            (true, Some(b'2'..=b'9')) => {}
            (true, Some(b'%')) => line.push(b'%'.into()),
            _ => {
                line.push(command[at - 2]);
                at -= 1;
            }
        }
    }
    if !named {
        line.extend([b' '.into(), QUOTE]);
        line.extend(file);
        line.push(QUOTE);
    }
    line
}
/// Das Programm am Anfang eines Befehls
pub fn program(command: &[u16]) -> &[u16] {
    match command.strip_prefix(&[QUOTE]) {
        Some(rest) => rest.split(|&c| c == QUOTE).next().unwrap_or(rest),
        None => {
            // Ohne Anführungszeichen darf der Pfad Leerzeichen haben, dann reicht er bis zur Endung.
            let exe = |four: &[u16]| four.iter().zip(b".exe").all(|(&c, &w)| c | 0x20 == u16::from(w) || c == u16::from(w));
            let end = command.windows(4).position(exe).map(|at| at + 4);
            &command[..end.or_else(|| command.iter().position(|&c| c == b' '.into())).unwrap_or(command.len())]
        }
    }
}
/// Alles vor dem Doppelpunkt, wenn es eine Adresse ist und kein Laufwerk
pub fn scheme(name: &[u16]) -> Option<&[u16]> {
    let start = &name[..name.iter().position(|&c| c == b':'.into())?];
    let fits = |&c: &u16| u8::try_from(c).is_ok_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c));
    (start.len() > 1 && start.iter().all(fits)).then_some(start)
}
/// Die Seite hinter einer Adresse mit `microsoft-edge:`. Programme öffnen Links so, damit immer Edge aufgeht, egal was gewählt ist.
/// Sie steht gleich dahinter oder verschlüsselt in `url=`. Nur `http` und `https` zählen, alles andere bleibt, wie es ist.
pub fn page(address: &[u16]) -> Option<Vec<u16>> {
    const FORCED: &str = "microsoft-edge";
    if !same(scheme(address)?, &wide(FORCED)) {
        return None;
    }
    let is_page = |text: &[u16]| scheme(text).is_some_and(|kind| same(kind, &wide("http")) || same(kind, &wide("https")))
        && text.split(|&c| c == b':'.into()).nth(1).is_some_and(|rest| rest.len() > 2 && rest.starts_with(&[b'/'.into(); 2]));
    let rest = &address[FORCED.len() + 1..];
    if is_page(rest) {
        return Some(rest.to_vec());
    }
    let asked = &rest[rest.iter().position(|&c| c == b'?'.into())? + 1..];
    let value = asked.split(|&c| c == b'&'.into()).find_map(|part| {
        let at = part.iter().position(|&c| c == b'='.into())?;
        same(&part[..at], &wide("url")).then(|| &part[at + 1..])
    })?;
    let page: Vec<u16> = base::text::utf16(base::text::from_utf8(&decoded(value))).collect();
    is_page(&page).then_some(page)
}
/// Macht aus `%3A` wieder `:`.
fn decoded(text: &[u16]) -> Vec<u8> {
    let digit = |at: usize| text.get(at).and_then(|&c| char::from_u32(c.into())).and_then(|c| c.to_digit(16));
    let (mut all, mut at) = (Vec::new(), 0);
    while let Some(&c) = text.get(at) {
        if let (true, Some(high), Some(low)) = (c == b'%'.into(), digit(at + 1), digit(at + 2)) {
            all.push((high << 4 | low) as u8);
            at += 3;
        } else {
            all.extend(base::text::utf8(base::text::from_utf16(&[c])));
            at += 1;
        }
    }
    all
}
/// Vollständiger Pfad. Was nicht mit einem Laufwerk oder `\` beginnt, liegt in `folder`.
///
/// # Safety
/// Ruft nur `kernel32` auf.
pub unsafe fn full(name: &[u16], folder: &[u16]) -> Vec<u16> {
    let fixed = name.get(1) == Some(&b':'.into()) || name.first().is_some_and(|&c| c == SLASH || c == b'/'.into());
    let mut path = if fixed || folder.is_empty() { Vec::new() } else { [folder, &[SLASH]].concat() };
    path.extend(name.iter().copied().chain([0]));
    let mut buffer = alloc::vec![0u16; 32_768];
    let length = GetFullPathNameW(path.as_ptr(), 32_768, buffer.as_mut_ptr(), null_mut()) as usize;
    if length == 0 || length >= buffer.len() {
        path.pop();
        return path;
    }
    buffer.truncate(length);
    buffer
}
