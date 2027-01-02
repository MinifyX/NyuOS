// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Programme es gibt. Gesucht wird mit den Rechten des Benutzers, nicht mit denen des Kernels.
use crate::{desktop::start::{groups, Entry}, fat::{self, File, Request}, pe, resource, scheduler::Mutex, security::Token};
use alloc::{collections::BTreeMap, format, string::String, sync::Arc, vec::Vec};
use nt::{access::*, *};
use ordner::link;

pub fn open(path: &str, who: &Token) -> Option<File> {
    let request = Request { access: FILE_READ_DATA, ..Request::reading() };
    fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(who), &request).map(|found| found.0).ok()
}
/// Großes Symbol fürs Dock, leer = keines
pub fn icon(path: &str, who: &Token) -> Vec<u32> {
    open(path, who).map(|file| resource::large(&file, crate::desktop::dock::ICON)).unwrap_or_default()
}
struct Found {
    name: String,
    folder: bool,
    size: u32,
    changed: u64,
}
/// Ordner und Dateien mit dieser Endung darin, ohne Verstecktes, Ordner zuerst
fn list(folder: &str, ending: &str, who: &Token) -> Vec<Found> {
    let mut all = Vec::new();
    let Some(open) = open(folder, who) else { return all };
    let _ = open.list(|name, entry| {
        let name = String::from_utf16_lossy(name.text());
        let hidden = entry.attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
        if name != "." && name != ".." && !hidden && (entry.directory() || name.to_ascii_lowercase().ends_with(ending)) {
            if all.try_reserve(1).is_err() {
                return true;
            }
            all.push(Found { folder: entry.directory(), size: entry.size(), changed: entry.times()[2], name });
        }
        false
    });
    all.sort_by_cached_key(|found| (!found.folder, found.name.to_lowercase()));
    all
}
/// Größe und Änderungszeit einer Programmdatei, für welche Größen ihre Symbole sind und ihr Eintrag im Menü. Für die Konsole gibt es keinen.
type Known = (u32, u64, [i32; 3], Option<Entry>);
/// Was beim letzten Mal schon gelesen wurde, nach Pfad
static KNOWN: Mutex<BTreeMap<String, Known>> = Mutex::new(BTreeMap::new());

const MOST: usize = 500;
/// Ordner und Datei am Ende eines Pfads. Mehr vergleichen wir nicht, denn vorn steht mal `%ProgramFiles%` und mal `C:\Program Files`.
fn tail(path: &str) -> String {
    let start = path.rmatch_indices('\\').nth(1).map_or(0, |found| found.0 + 1);
    path[start..].to_lowercase()
}
/// Setzt Variablen wie `%LOCALAPPDATA%` ein, soweit es sie gibt. `all` ist die Umgebung eines Programms.
pub fn expand(path: &str, all: &str) -> String {
    let mut full = String::from(path);
    for (name, value) in all.split('\0').filter_map(|one| one.split_once('=')) {
        let name = format!("%{name}%");
        if full.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(&name)) {
            full = format!("{value}{}", &full[name.len()..]);
        }
    }
    full
}
/// Worauf eine Verknüpfung zeigt: ihr Name und der ganze Pfad des Ziels
type Links = BTreeMap<String, (String, String)>;
/// Worauf die Verknüpfungen in diesen Startmenüs zeigen, nach dem Ende des Pfads. Was mit dem Anmelden startet, zählt nicht.
fn links(menus: &[String], who: &Token) -> Links {
    let all = crate::accounts::environment(who, true);
    let mut found = BTreeMap::new();
    each_link(menus, who, |name, link, _| {
        let target = expand(&String::from_utf16_lossy(&link.target), &all);
        found.entry(tail(&target)).or_insert_with(|| (name.into(), target));
        found.len() < MOST
    });
    found
}
/// Calls `work` with every shortcut in these Start menus: its name, what it says and its data. Until that returns `false`.
fn each_link(menus: &[String], who: &Token, mut work: impl FnMut(&str, link::Link, Vec<u8>) -> bool) {
    let (mut folders, mut at) = (menus.to_vec(), 0);
    while let Some(folder) = folders.get(at).filter(|_| at < MOST).cloned() {
        at += 1;
        for one in list(&folder, ".lnk", who) {
            let path = format!("{folder}\\{}", one.name);
            if one.folder {
                if !one.name.eq_ignore_ascii_case("Startup") {
                    folders.push(path);
                }
            } else if one.size as usize <= link::MOST {
                let data = open(&path, who).and_then(|file| file.load().ok()).unwrap_or_default();
                if let Some(link) = link::read(&data, &path.encode_utf16().collect::<Vec<_>>()) {
                    if !work(&one.name[..one.name.len() - 4], link, data) {
                        return;
                    }
                }
            }
        }
    }
}
/// Where a file really is, for example in `C:\Programme` instead of `C:\Program Files`. What is not there stays as it is.
fn real(path: String, who: &Token) -> String {
    open(&path, who).and_then(|file| String::from_utf16(&file.path()).ok()).map_or(path, |path| fat::with_drive(&path))
}
/// The shortcut of a program in these Start menus: its name and its data. One without arguments comes first.
pub fn shortcut_to(program: &str, menus: &[String], who: &Token) -> Option<(String, Vec<u8>)> {
    let (all, mut best) = (crate::accounts::environment(who, true), None);
    each_link(menus, who, |name, link, data| {
        let target = expand(&String::from_utf16_lossy(&link.target), &all);
        let plain = link.arguments.is_empty();
        if tail(&target) == tail(program) && (plain || best.is_none()) && real(target, who).eq_ignore_ascii_case(program) {
            best = Some((String::from(name), data));
            return !plain;
        }
        true
    });
    best
}
/// What lies directly in this folder: the path of each shortcut, where it leads and what it says
pub fn shortcuts(folder: &str, who: &Token) -> Vec<(String, String, link::Link)> {
    let all = crate::accounts::environment(who, true);
    list(folder, ".lnk", who).into_iter().filter(|one| !one.folder && one.size as usize <= link::MOST).filter_map(|one| {
        let path = format!("{folder}\\{}", one.name);
        let link = link::read(&open(&path, who)?.load().ok()?, &path.encode_utf16().collect::<Vec<_>>())?;
        let target = real(expand(&String::from_utf16_lossy(&link.target), &all), who);
        Some((path, target, link))
    }).collect()
}
const KEY: &str = r"C:\Windows\Registry\System\CurrentControlSet\Services";
/// Was die Dienste starten, in Kleinbuchstaben
fn services(who: &Token) -> Vec<String> {
    // Es gibt dort nur Schlüssel, also Ordner.
    list(KEY, ".exe", who).iter().filter_map(|key| fat::text_value(&format!(r"{KEY}\{}\=ImagePath", key.name), Some(who))).map(|path| path.to_lowercase()).collect()
}
/// Verknüpfungen und Dienste, gelesen mit den Rechten eines Benutzers. Sie gelten, bis sich in den Ordnern etwas ändert.
struct Hints {
    /// Ohne Beobachter: Den Ordner gab es noch nicht.
    folders: Vec<(String, Option<Arc<fat::Watch>>)>,
    links: Links,
    services: Vec<String>,
}
static HINTS: Mutex<Option<Arc<Hints>>> = Mutex::new(None);

// shortcut: Wird ein Ordner aus `menus` selbst umbenannt, fällt das erst nach der nächsten Änderung darin auf. Das tut kein Installationsprogramm.
fn hints(menus: &[String], who: &Arc<Token>) -> Arc<Hints> {
    const KINDS: u32 = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SECURITY;
    let mut known = HINTS.lock();
    let folders = || menus.iter().map(|menu| &**menu).chain([KEY]);
    // Die Ordner im Startmenü gehören zum Benutzer, ein anderer hat also andere.
    if let Some(known) = known.as_ref().filter(|known| known.folders.iter().map(|folder| &*folder.0).eq(folders())) {
        if known.folders.iter().all(|(path, watch)| watch.as_ref().map_or_else(|| open(path, who).is_none(), |watch| !watch.event.wait(0))) {
            return known.clone();
        }
    }
    // Erst beobachten, dann lesen. So geht nichts verloren, was sich dazwischen ändert.
    let folders = folders().map(|path| (path.into(), open(path, who).and_then(|folder| folder.watch(0, who.clone(), KINDS, WATCH_TREE).ok()))).collect();
    known.insert(Arc::new(Hints { folders, links: links(menus, who), services: services(who) })).clone()
}
/// Nennt sich die Datei wie etwas, das nur ein anderes Programm startet?
// shortcut: nur diese Wörter, mehr erst, wenn ein Programm ohne Verknüpfung andere Helfer mitbringt
fn sounds_like_helper(file: &str) -> bool {
    let file = file.to_lowercase();
    ["crash", "updat", "helper", "agent", "service", "plugin-container"].iter().any(|word| file.contains(word))
}
/// Kennzeichnet, was im Ordner eines Programms nur mithilft. Zuerst zählt, was es selbst ins Startmenü gelegt hat, dann ob es ein Dienst
/// ist. Ohne Verknüpfung sagt es der Name, aber nur neben einem anderen Programm. Was lose in `folders` liegt, bleibt immer.
fn mark_helpers(entries: &mut [Entry], folders: &[String], links: &Links, services: &[String]) {
    fn parent(path: &str) -> &str {
        path.rsplit_once('\\').map_or("", |parts| parts.0)
    }
    // (verknüpft, klingt nach einem richtigen Programm) je Ordner
    let mut kinds: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    let is_service = |entry: &Entry| services.iter().any(|path| path.contains(&format!("\\{}", tail(&entry.path))));
    for entry in entries.iter() {
        let kind = kinds.entry(parent(&entry.path).into()).or_default();
        kind.0 |= links.contains_key(&tail(&entry.path));
        kind.1 |= !sounds_like_helper(&entry.file) && !is_service(entry);
    }
    for entry in entries {
        let folder = parent(&entry.path);
        let (linked, real) = kinds[folder];
        // Firefox legt manchmal nur seinen privaten Modus ins Startmenü. Es selbst gehört trotzdem dorthin.
        let known = groups::is_known(&entry.file) && !entry.file.eq_ignore_ascii_case("private_browsing");
        entry.helper = !known && !folders.iter().any(|own| own == folder) && !links.contains_key(&tail(&entry.path))
            && (linked || is_service(entry) || real && sounds_like_helper(&entry.file));
    }
}

/// Programme aus installierten Paketen: Pfad und Titel. `paketdienst.exe` schreibt sie auf, siehe `PROGRAMS` in `paket`.
// shortcut: Ein Paket heißt nach jeder Aktualisierung anders, angeheftet ist es danach nicht mehr. Erst wenn sich Pakete selbst aktualisieren.
pub fn packed(who: &Token) -> Vec<(String, String)> {
    use crate::packages::FOLDER;
    const MARK: &str = ".fertig";
    let mut all = Vec::new();
    for mark in list(FOLDER, MARK, who).into_iter().filter(|one| !one.folder).take(MOST) {
        let folder = format!("{FOLDER}\\{}", &mark.name[..mark.name.len() - MARK.len()]);
        let text = open(&format!("{folder}\\NyuOS.Programme"), who).filter(|file| file.size() < 1 << 16).and_then(|file| file.load().ok()).unwrap_or_default();
        let lines = core::str::from_utf8(&text).unwrap_or("").lines().filter_map(|line| line.split_once('\t'));
        all.extend(lines.map(|(path, title)| (format!("{folder}\\{path}"), title.into())));
    }
    all
}

/// Programme mit Fenstern in diesen Ordnern und denen darin, nach Namen, Helfer zuletzt. Alles für die Konsole bleibt weg, ebenso was nur
/// etwas installiert oder entfernt: Das braucht man einmal, und danach stünde es für immer hier. `menus` sind die Ordner mit Verknüpfungen.
pub fn programs(folders: &[String], menus: &[String], who: &Arc<Token>) -> Vec<Entry> {
    let sides = crate::desktop::icon_sides();
    let mut known = KNOWN.lock();
    let mut now = BTreeMap::new();
    let mut add = |folder: &str, inner: Vec<Found>| {
        for file in inner.into_iter().filter(|file| !file.folder) {
            let name = file.name.len().checked_sub(4).and_then(|at| file.name.split_at_checked(at))
                .filter(|(_, ending)| ending.eq_ignore_ascii_case(".exe")).map(|(name, _)| name);
            let Some(name) = name.filter(|_| now.len() < MOST) else { continue };
            let path = format!("{folder}\\{}", file.name);
            let old = known.remove(&path).filter(|old| (old.0, old.1, old.2) == (file.size, file.changed, sides));
            let new = old.unwrap_or_else(|| {
                let open = open(&path, who).filter(|file| pe::is_console(file) == Ok(false) && !resource::is_installer(file, name));
                let entry = open.map(|open| {
                    let own = resource::describe(&open, name, sides);
                    let (group, what) = groups::guess(name, &own.words);
                    let about = if what.is_empty() { own.about } else { what.into() };
                    Entry { name: own.name, file: name.into(), path: path.clone(), about, group, helper: false, icons: own.icons.map(Into::into) }
                });
                (file.size, file.changed, sides, entry)
            });
            now.insert(path, new);
        }
    };
    for folder in folders {
        let all = list(folder, ".exe", who);
        for inner in all.iter().filter(|found| found.folder).take(MOST) {
            let path = format!("{folder}\\{}", inner.name);
            add(&path, list(&path, ".exe", who));
        }
        add(folder, all);
    }
    let hints = hints(menus, who);
    // Manche liegen tiefer oder beim Benutzer selbst, wie Chrome und Zen. Von denen weiß nur ihre Verknüpfung.
    let deep = |path: &str| folders.iter().any(|folder| path.get(..folder.len()).is_some_and(|start| start.eq_ignore_ascii_case(folder)) && path[folder.len()..].matches('\\').count() <= 2);
    for (_, target) in hints.links.values() {
        let Some(target) = open(target, who).and_then(|file| String::from_utf16(&file.path()).ok()).map(|path| fat::with_drive(&path)) else { continue };
        let Some((folder, file)) = target.rsplit_once('\\').filter(|_| !deep(&target)) else { continue };
        add(folder, list(folder, ".exe", who).into_iter().filter(|found| !found.folder && found.name.eq_ignore_ascii_case(file)).collect());
    }
    let packed = packed(who);
    for (folder, file) in packed.iter().filter_map(|one| one.0.rsplit_once('\\')) {
        add(folder, list(folder, ".exe", who).into_iter().filter(|found| !found.folder && found.name.eq_ignore_ascii_case(file)).collect());
    }
    let mut found: Vec<Entry> = now.values().filter_map(|known| known.3.clone()).collect();
    *known = now;
    mark_helpers(&mut found, folders, &hints.links, &hints.services);
    for entry in &mut found {
        // Was ein Paket fürs Startmenü nennt, gehört dorthin, und zwar unter diesem Namen.
        let Some((_, title)) = packed.iter().find(|one| one.0.eq_ignore_ascii_case(&entry.path)) else { continue };
        entry.helper = false;
        if !title.is_empty() {
            entry.name = title.clone();
        }
    }
    found.sort_by_cached_key(|entry| (entry.helper, entry.name.to_lowercase(), entry.path.clone()));
    // Nennen sich mehrere gleich, sagt es die Verknüpfung oder nur die Datei, welches welches ist.
    let names: Vec<(bool, String)> = found.iter().map(|entry| (entry.helper, entry.name.clone())).collect();
    for (i, entry) in found.iter_mut().enumerate() {
        if i > 0 && names[i - 1] == names[i] || names.get(i + 1) == Some(&names[i]) {
            entry.name = hints.links.get(&tail(&entry.path)).map(|link| link.0.clone()).unwrap_or_else(|| format!("{} ({})", entry.name, entry.file));
        }
    }
    found
}

/// Wie Firefox: ein Programm mit Verknüpfung zwischen Helfern, dazu Ordner ohne Verknüpfung und ein Dienst
#[cfg(feature = "selftest")]
pub fn test() {
    let entry = |path: &str| Entry { name: String::new(), file: path.rsplit('\\').next().unwrap().trim_end_matches(".exe").into(), path: path.into(), about: String::new(),
        group: groups::Group::Other, helper: false, icons: Default::default() };
    let shown = [r"C:\Programme\Crash Helper.exe", r"C:\Programme\Mozilla Firefox\firefox.exe", r"C:\Programme\Tragbar\Tragbar.exe", r"C:\Programme\Tragbar\Editor.exe",
        r"C:\Programme\Allein\Updater.exe", r"D:\Programme\Paket\service.exe"];
    let hidden = [r"C:\Programme\Mozilla Firefox\crashreporter.exe", r"C:\Programme\Mozilla Firefox\private_browsing.exe", r"C:\Programme\Tragbar\crashpad.exe",
        r"C:\Programme\Wartung\wartung.exe"];
    let mut all: Vec<Entry> = shown.iter().chain(&hidden).map(|path| entry(path)).collect();
    let links = [r"%ProgramFiles%\Mozilla Firefox\Firefox.exe", r"D:\Program Files\Paket\service.exe", r"C:\Programme\Tragbar\Hilfe.html"].map(|path| (tail(path), (String::new(), path.into())));
    mark_helpers(&mut all, &[r"C:\Programme".into(), r"D:\Programme".into()], &links.into(), &["\"c:\\program files\\wartung\\wartung.exe\" /dienst".into()]);
    for (at, entry) in all.iter().enumerate() {
        assert!(entry.helper == (at >= shown.len()), "{}", entry.path);
    }
    // Nur der private Modus hat eine Verknüpfung.
    let mut all = [r"C:\Programme\Mozilla Firefox\firefox.exe", r"C:\Programme\Mozilla Firefox\private_browsing.exe", r"C:\Programme\Mozilla Firefox\updater.exe"].map(entry);
    let path = r"C:\Programme\Mozilla Firefox\private_browsing.exe";
    mark_helpers(&mut all, &[r"C:\Programme".into()], &[(tail(path), (String::new(), path.into()))].into(), &[]);
    assert!(all.each_ref().map(|entry| entry.helper) == [false, false, true]);
}
/// Mit echten Verknüpfungen im Startmenü, auch in einem Ordner darin
#[cfg(feature = "selftest")]
pub fn test_disk() {
    let user = crate::accounts::current();
    let (menu, who) = (format!(r"{}\Menüprobe", user.home()), Arc::new(user.token()));
    let make = |path: &str, who: Option<&Token>, data: Option<&[u8]>| {
        let options = if data.is_none() { FILE_DIRECTORY_FILE } else { 0 };
        let request = Request { access: FILE_READ_DATA | FILE_WRITE_DATA, disposition: FILE_OPEN_IF, options, ..Request::reading() };
        let file = fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), who, &request).unwrap().0;
        if let Some(data) = data {
            file.write(fat::Start::At(0), data.len() as u64, |place| { place.copy_from_slice(&data[..place.len()]); Ok(()) }).unwrap();
        }
    };
    for folder in ["", r"\Ordner", r"\Startup"] {
        make(&format!("{menu}{folder}"), Some(&who), None);
    }
    for (name, target) in [("Notizen", r"C:\Programme\npp\notepad++.exe"), (r"Ordner\Archive", r"C:\Programme\7zip\7zFM.exe"), (r"Startup\Dienst", r"C:\Programme\npp\dienst.exe")] {
        let target: Vec<u16> = target.encode_utf16().collect();
        let data = link::write(&link::Link { target: target.clone(), ..Default::default() }, &target, false).unwrap();
        make(&format!(r"{menu}\{name}.lnk"), Some(&who), Some(&data));
    }
    let menus = [menu, format!(r"{}\Menüprobe 2", user.home())];
    let first = hints(&menus, &who);
    let found = &first.links;
    assert!(found.iter().map(|(target, name)| (&**target, &*name.0)).eq([(r"7zip\7zfm.exe", "Archive"), (r"npp\notepad++.exe", "Notizen")]), "{found:?}");
    // Ein Dienst wie aus einem Installationsprogramm. Lesen darf ihn auch der Benutzer.
    let key = r"C:\Windows\Registry\System\CurrentControlSet\Services\Menüprobe";
    let path = "\"C:\\Programme\\Probe\\Dienst.exe\" /los\0";
    let value: Vec<u8> = 2u32.to_le_bytes().into_iter().chain(path.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    make(key, None, None);
    make(&format!(r"{key}\=ImagePath"), None, Some(&value));
    let second = hints(&menus, &who);
    assert!(second.services.iter().any(|path| path.contains(r"\probe\dienst.exe")), "{:?}", second.services);
    // Ohne Änderung wird nichts neu gelesen, mit einem neuen Ordner schon.
    assert!(!Arc::ptr_eq(&first, &second) && Arc::ptr_eq(&second, &hints(&menus, &who)));
    make(&menus[1], Some(&who), None);
    assert!(!Arc::ptr_eq(&second, &hints(&menus, &who)));
}
