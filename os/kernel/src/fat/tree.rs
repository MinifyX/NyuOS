// SPDX-License-Identifier: GPL-2.0-or-later
//! Pfade und Rechte: Öffnen, Anlegen, Umbenennen, Löschen.
//!
//! Zu jeder offenen Datei und jedem Ordner darüber gibt es genau einen `Node`. Er kennt
//! seinen Ordner und nicht seinen Pfad, dadurch stimmt der Pfad auch nach dem Umbenennen
//! eines Ordners weiter oben.
//!
//! FAT32 kennt keine Rechte. Sie stehen deshalb in einer eigenen Datei, geordnet nach Pfad.
//! Wer keinen Eintrag hat, erbt vom nächsten Ordner darüber, der einen hat.
//!
//! Sperren immer in dieser Reihenfolge: Lesestelle, Inhalt einer Datei, `Volume::tree`,
//! Einzelheiten eines `Node`, Zwischenspeicher.
use super::{file::{Chain, File, Shared, Start}, locks::Locks, name::{entries, short_names, upper, valid_name}, u16_at, u32_at, watch::{name_kind, Watch}, Entry, Slot, Source,
    Volume, DELETED, DIRECTORY, ENTRY, MAX_SEARCH, READ_ONLY};
use crate::{println, shield, trace::Link, scheduler::Mutex, security::{map_file_rights, Descriptor, Partial, Sid, Token, ONLY_INHERIT, TO_FILES, TO_FOLDERS},
    time::{self, SystemTime}, virtio::SECTOR};
use alloc::{collections::BTreeMap, format, string::String, sync::{Arc, Weak}, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use nt::{access::*, *};

const SEPARATOR: u16 = b'\\' as u16;
/// Hier stehen die Rechte, abwechselnd in einer der beiden Dateien. Die andere bleibt gültig,
/// falls beim Schreiben der Strom ausfällt.
/// Auf Laufwerken ohne System heißt der Ordner wie bei Windows.
fn store_folder(letter: u8) -> &'static str {
    if letter == SYSTEM_DRIVE { r"\Windows" } else { r"\System Volume Information" }
}
/// Das Laufwerk mit dem System. Nur für dessen Pfade gilt, was der Kernel über `\Windows` und andere Ordner weiß.
const SYSTEM_DRIVE: u8 = b'C';
const STORES: [&str; 2] = ["Rechte.1", "Rechte.2"];
/// Auch die Regeln der Firewall, die bekannten Netze, eigene Adressen, die Einstellungen der Uhr, die des Virenschutzes und noch nicht verteilte Vertrauenslisten gehören allein dem Kernel. Schon wer sie nur offen hielte, könnte das Speichern verhindern.
const OTHERS: [&str; 22] = ["Firewall-Regeln.txt", "Firewall-Regeln.neu", "Tastaturen.txt", "Tastaturen.neu", "Ausgeschaltet.txt", "Ausgeschaltet.neu", "Firewall.txt", "Firewall.neu", "Netze.txt", "Netze.neu", "Adressen.txt", "Adressen.neu", "Uhr.txt", "Uhr.neu", "Virenschutz.txt", "Virenschutz.neu",
    "Aussteller.neu", "Aussteller.tmp", "Aussteller.sum", "Aussteller.stm", "Gesperrt.neu", "Gesperrt.tmp"];
/// Ebenso alles, was so anfängt: die Konten mit ihren Bildern, die KI-Agenten, das Ereignisprotokoll und mit wem ein Benutzer im Netz gesprochen hat
const STARTS: [&str; 4] = ["Konten.", "Agenten.", "Ereignisse.", "Netzverlauf."];
const MAGIC: &[u8; 8] = b"NyuRecht";
/// Start of the note about a rename, where it is in the reserved sectors before the file tables, and its length: mark, place of the old entry,
/// first cluster of the new folder, old and new entry
const NOTE_MARK: &[u8; 8] = b"NyuMoved";
const NOTE_SECTOR: u64 = 10;
const NOTE: usize = 20 + 2 * ENTRY;
/// Grenzen für eigene Rechte, damit niemand den Kernel-Speicher füllt.
const MAX_RIGHTS: usize = 4096;
const MAX_STORE: usize = 1 << 20;
/// Mehr Zeichen hat kein Pfad, auch nicht nach dem Verschieben.
const LONGEST: usize = 32767;
/// Darin hat jeder seinen Ordner.
const HOMES: &str = r"\Benutzer";
/// Was im Ordner eines Benutzers von Anfang an da ist
const FOLDERS: [&str; 15] = ["Desktop", "Dokumente", "Downloads", "Bilder", "Musik", "Videos", "Wallpaper", "AppData", r"AppData\Roaming", r"AppData\Local", r"AppData\Local\Temp",
    r"AppData\Local\Programs", r"AppData\LocalLow", r"AppData\Roaming\Startmenü", r"AppData\Roaming\Startmenü\Startup"];
/// Diese Schlüssel gibt es unter Windows bei jedem Benutzer. Programme öffnen sie, ohne sie anzulegen.
const KEYS: [&str; 2] = [r"Software\Microsoft\Windows\CurrentVersion\Run", r"Software\Classes"];
/// Eigene Ordner, die sich verlegen lassen, und wie sie in der Registry heißen
pub const PLACES: [(&str, &str); 6] = [("Desktop", "Desktop"), ("Dokumente", "Personal"), ("Downloads", "{374DE290-123F-4565-9164-39C4925E467B}"), ("Bilder", "My Pictures"),
    ("Musik", "My Music"), ("Videos", "My Video")];
/// Hier steht, wo sie liegen, einmal mit Variablen, das gilt, und einmal ausgeschrieben.
pub const PLACE_KEYS: [&str; 2] = [r"Registry\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders", r"Registry\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders"];
/// Papierkörbe, einer je Benutzer, benannt nach seiner Kennung. Wie bei Windows sind sie versteckt.
const BIN: &str = r"\$Recycle.Bin";

/// REG_SZ und REG_EXPAND_SZ
const TEXT: u32 = 1;
const EXPAND: u32 = 2;
const NUMBER: u32 = 4;

type Key = (u32, u32);

pub(super) struct Tree {
    root: Arc<Node>,
    nodes: BTreeMap<Key, Weak<Node>>,
    /// Ab so vielen Einträgen lohnt es sich, tote zu entfernen.
    clean_at: usize,
    /// Freie Cluster, falls schon gezählt
    pub free: Option<u32>,
    /// Hier geht die Suche nach freiem Platz weiter.
    pub search: u32,
    pub summary_gone: bool,
    /// Eigene Rechte nach Pfad in Großbuchstaben
    pub rights: BTreeMap<Vec<u16>, Arc<Descriptor>>,
    /// Wer Änderungen gemeldet haben will
    pub watches: Vec<Weak<Watch>>,
    /// Zählt mit jeder gespeicherten Fassung der Rechte hoch.
    pub generation: u64,
    /// Was der Virenschutz zu Dateien sagte, die gerade niemand offen hat
    marks: BTreeMap<Key, u32>,
}
/// So viele merkt sich jedes Laufwerk. Danach fängt es von vorn an.
const MOST_MARKS: usize = 1 << 15;

struct Place {
    parent: Option<Arc<Node>>,
    slot: Slot,
    name: Vec<u16>,
}

/// Wer eine Datei wie geöffnet hat
#[derive(Default)]
struct Opened {
    count: u32,
    /// So viele lesen, schreiben und löschen. Darunter: So viele erlauben das anderen.
    using: [u32; 3],
    allowing: [u32; 3],
    /// Wer mitzählt
    sharing: u32,
    /// Verschwindet, sobald sie niemand mehr offen hat.
    delete: bool,
}

pub(super) struct Node {
    /// Laufwerk
    letter: u8,
    pub directory: bool,
    /// Gehört dem Kernel, für Programme tabu.
    pub private: bool,
    pub first: AtomicU32,
    pub size: AtomicU32,
    /// Ändert sich, wenn Cluster aus der Kette wegfallen oder sie eine andere wird.
    pub epoch: AtomicU32,
    pub chain: Mutex<Chain>,
    /// Hinter dem Ende hängt noch Platz auf Vorrat.
    pub spare: AtomicBool,
    /// Zählt mit jeder Änderung des Inhalts.
    changes: AtomicU64,
    /// Was der Virenschutz dazu sagte und bei welchem Stand von `changes`. Siehe `shield`, 0 heißt nichts.
    mark: Mutex<(u64, u32)>,
    /// Gelöscht oder ersetzt, während der Virenschutz noch las. Der Eintrag gehört vielleicht schon einer anderen Datei.
    gone: AtomicBool,
    /// Wie viele Abschnitte sie gerade abbilden
    pub mapped: AtomicU32,
    pub content: Shared,
    pub locks: Locks,
    place: Mutex<Place>,
    /// Eintrag im Verzeichnis und ob er noch geschrieben werden muss
    entry: Mutex<(Entry, bool)>,
    opened: Mutex<Opened>,
    rights: Mutex<Option<Arc<Descriptor>>>,
}

/// Eine Datei mit dem Inhalt, den sie gerade hat. Solange es das gibt, bekommt keine andere ihren `Node`.
#[derive(Clone)]
pub struct Version(Arc<Node>, u64);
impl Version {
    pub(super) fn of(node: &Arc<Node>) -> Self {
        Version(node.clone(), node.changes.load(Relaxed))
    }
    pub fn is_of(&self, file: &super::File) -> bool {
        Arc::ptr_eq(&self.0, &file.node)
    }
}
impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) && self.1 == other.1
    }
}

/// Anteil einer Öffnung an `Opened`
#[derive(Clone, Copy, Default)]
pub(super) struct Opening {
    using: [bool; 3],
    allowing: [bool; 3],
    sharing: bool,
    delete_on_close: bool,
}

/// Wie jemand etwas öffnen will. Bedeutung wie bei `NtCreateFile`.
pub struct Request {
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub options: u32,
    pub attributes: u32,
    pub rights: Option<Partial>,
}

/// Neue Merkmale und Zeiten, `None` lässt sie, wie sie sind.
#[derive(Default)]
pub struct Change {
    pub attributes: Option<u32>,
    pub times: [Option<u64>; 3],
}
/// Angelegt, zuletzt gelesen, zuletzt geändert
pub type Times = [u64; 3];

/// FAT-Zeit in Sekundenschritten von 2, FAT-Datum ab 1980. Auf dem Datenträger steht überall Ortszeit.
fn to_fat(time: u64) -> (u16, u16) {
    let [year, month, day, hour, minute, second] = SystemTime(time).local().parts();
    match year {
        ..1980 => (0, 1 << 5 | 1),
        2108.. => (23 << 11 | 59 << 5 | 29, 127 << 9 | 12 << 5 | 31),
        _ => ((hour << 11 | minute << 5 | second / 2) as u16, ((year - 1980) << 9 | month << 5 | day) as u16),
    }
}
fn from_fat(time: u16, date: u16) -> u64 {
    let (time, date) = (u32::from(time), u32::from(date));
    if date == 0 {
        return 0; // nicht vorhanden
    }
    let local = SystemTime::from_parts([1980 + (date >> 9), date >> 5 & 15, date & 31, time >> 11, time >> 5 & 63,
        (time & 31) * 2]);
    time::zone().to_utc(local.0)
}

impl Entry {
    fn new(attributes: u8) -> Self {
        let mut entry = Entry { raw: [0; ENTRY] };
        entry.raw[11] = attributes;
        let now = SystemTime::now().0;
        entry.set_times(&[Some(now); 3]);
        entry
    }
    pub fn attributes(&self) -> u32 {
        match u32::from(self.raw[11] & 0x37) {
            0 => FILE_ATTRIBUTE_NORMAL,
            attributes => attributes,
        }
    }
    pub fn times(&self) -> Times {
        let at = |at: usize| u16_at(&self.raw, at);
        let created = from_fat(at(14), at(16));
        [created + u64::from(self.raw[13].min(199)) * 100_000 * u64::from(created != 0), from_fat(0, at(18)),
            from_fat(at(22), at(24))]
    }
    fn set_times(&mut self, times: &[Option<u64>; 3]) {
        let mut put = |at: usize, value: u16| self.raw[at..at + 2].copy_from_slice(&value.to_le_bytes());
        if let Some(created) = times[0] {
            let (time, date) = to_fat(created);
            put(14, time);
            put(16, date);
        }
        if let Some(accessed) = times[1] {
            put(18, to_fat(accessed).1);
        }
        if let Some(written) = times[2] {
            let (time, date) = to_fat(written);
            put(22, time);
            put(24, date);
        }
        if let Some(created) = times[0] {
            self.raw[13] = (created / 100_000 % 200) as u8;
        }
    }
}

impl Node {
    fn new(parent: Option<Arc<Node>>, name: Vec<u16>, entry: Entry, slot: Slot, letter: u8, private: bool,
        rights: Option<Arc<Descriptor>>) -> Self {
        Node {
            letter,
            directory: entry.directory(),
            private,
            first: AtomicU32::new(entry.first()),
            size: AtomicU32::new(entry.size()),
            epoch: AtomicU32::new(0),
            chain: Mutex::new(Chain::new()),
            spare: AtomicBool::new(false),
            changes: AtomicU64::new(0),
            mark: Mutex::new((0, 0)),
            gone: AtomicBool::new(false),
            mapped: AtomicU32::new(0),
            content: Shared::new(),
            locks: Locks::new(),
            place: Mutex::new(Place { parent, slot, name }),
            entry: Mutex::new((entry, false)),
            opened: Mutex::new(Opened::default()),
            rights: Mutex::new(rights),
        }
    }

    pub fn parent(&self) -> Option<Arc<Node>> {
        self.place.lock().parent.clone()
    }
    pub fn name(&self) -> Vec<u16> {
        self.place.lock().name.clone()
    }

    /// Neuester Stand des Eintrags
    pub fn entry(&self) -> Entry {
        let mut entry = self.entry.lock().0;
        entry.set(self.first.load(Relaxed), self.size.load(Relaxed));
        entry
    }

    /// Der Inhalt hat sich geändert.
    pub fn touch(&self) {
        self.changes.fetch_add(1, Relaxed);
        let mut entry = self.entry.lock();
        entry.0.set_times(&[None, None, Some(SystemTime::now().0)]);
        entry.0.raw[11] |= FILE_ATTRIBUTE_ARCHIVE as u8;
        entry.1 = true;
    }
    pub fn changes(&self) -> u64 {
        self.changes.load(Relaxed)
    }
    pub fn is_changed(&self) -> bool {
        self.entry.lock().1
    }

    /// Schreibt den Eintrag ins Verzeichnis. Nur mit gesperrtem `Volume::tree`.
    pub fn save(&self, volume: &Volume) -> Result<(), Status> {
        let (parent, slot) = {
            let place = self.place.lock();
            let Some(parent) = &place.parent else { return Ok(()) };
            (parent.first.load(Relaxed), place.slot)
        };
        let entry = self.entry();
        volume.store(volume.place(parent, slot.index, None)?, &entry.raw)?;
        self.entry.lock().1 = false;
        Ok(())
    }

    /// Vollständiger Pfad ohne Laufwerk.
    fn path(&self) -> Vec<u16> {
        let mut parts = Vec::new();
        let mut parent = {
            let place = self.place.lock();
            parts.push(place.name.clone());
            place.parent.clone()
        };
        while let Some(node) = parent {
            let place = node.place.lock();
            parts.push(place.name.clone());
            let next = place.parent.clone();
            drop(place);
            parent = next;
        }
        parts.pop(); // das Hauptverzeichnis hat keinen Namen
        if parts.is_empty() {
            return vec![SEPARATOR];
        }
        parts.iter().rev().flat_map(|part| [&[SEPARATOR][..], part].concat()).collect()
    }

    /// Die Rechte, die hier gelten, und ob sie eigene sind.
    fn rights(self: &Arc<Self>) -> Option<Descriptor> {
        let mut at = self.clone();
        for depth in 0.. {
            if let Some(rights) = &*at.rights.lock() {
                return Some(rights.inherited(depth, self.directory));
            }
            let parent = at.parent()?;
            at = parent;
        }
        None
    }

    /// Alles, was `who` hiermit darf. Ohne Rechte darf niemand etwas.
    pub fn allowed(self: &Arc<Self>, who: &Token) -> u32 {
        if self.private {
            return 0;
        }
        match who.agent() {
            Some(agent) => {
                let path: Vec<u16> = self.path().into_iter().map(upper).collect();
                agent.allowed(who, self.letter, &path, |who| self.allowed_usual(who))
            }
            None => self.allowed_usual(who),
        }
    }
    fn allowed_usual(self: &Arc<Self>, who: &Token) -> u32 {
        let own = |node: &Arc<Node>| node.rights().map_or(0, |rights| rights.allowed(who));
        let mut allowed = own(self);
        if let Some(parent) = self.parent() {
            let above = own(&parent);
            if above & FILE_DELETE_CHILD != 0 {
                allowed |= DELETE;
            }
            if above & FILE_READ_DATA != 0 {
                allowed |= FILE_READ_ATTRIBUTES;
            }
        }
        if self.is_system_folder() {
            allowed &= !DELETE; // darin stehen die Rechte
        }
        if self.is_under(&shield::CHOICES_NAMES) {
            allowed &= !shield::withheld_choice(&String::from_utf16_lossy(&self.path()));
        }
        allowed & !shield::withheld(|| format!("{}:{}", char::from(self.letter), String::from_utf16_lossy(&self.path())))
    }

    /// Heißt das wie eins davon oder ein Ordner darüber? Baut keinen Pfad.
    fn is_under(self: &Arc<Self>, names: &[&str]) -> bool {
        let mut at = Some(self.clone());
        while let Some(node) = at {
            let place = node.place.lock();
            if names.iter().any(|name| place.name.len() == name.len() && place.name.iter().zip(name.encode_utf16()).all(|(&a, b)| upper(a) == upper(b))) {
                return true;
            }
            let next = place.parent.clone();
            drop(place);
            at = next;
        }
        false
    }
    /// Ist das `folder` oder etwas darunter?
    fn is_in(self: &Arc<Self>, folder: &Arc<Node>) -> bool {
        let mut at = Some(self.clone());
        while let Some(node) = at {
            if Arc::ptr_eq(&node, folder) {
                return true;
            }
            at = node.parent();
        }
        false
    }

    fn is_system_folder(&self) -> bool {
        self.directory && self.path().iter().map(|&c| upper(c)).eq(store_folder(self.letter).encode_utf16().map(upper))
    }

    pub fn pending_delete(&self) -> bool {
        self.opened.lock().delete
    }

    fn key(&self) -> Option<Key> {
        let place = self.place.lock();
        Some((place.parent.as_ref()?.first.load(Relaxed), place.slot.index))
    }
    fn mark(&self) -> u32 {
        let mark = *self.mark.lock();
        if mark.0 == self.changes.load(Relaxed) { mark.1 } else { 0 }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // Der Reihe nach statt ineinander, sonst reicht bei tiefen Pfaden der Stapel nicht.
        let mut parent = self.place.lock().parent.take();
        while let Some(node) = parent.and_then(Arc::into_inner) {
            parent = node.place.lock().parent.take();
        }
    }
}

impl Tree {
    /// So viele Cluster darf eine Datei höchstens auf Vorrat haben. Wird es eng, bekommt niemand mehr, als er braucht.
    pub fn most_spare(&self) -> u32 {
        self.free.map_or(0, |free| free / 64)
    }
    pub fn new(root: u32, letter: u8) -> Self {
        let mut entry = Entry { raw: [0; ENTRY] };
        entry.raw[11] = DIRECTORY;
        entry.set(root, 0);
        Tree {
            root: Arc::new(Node::new(None, Vec::new(), entry, Slot { index: 0, parts: 0 }, letter, false, None)),
            nodes: BTreeMap::new(),
            clean_at: 64,
            free: None,
            search: 2,
            summary_gone: false,
            rights: BTreeMap::new(),
            watches: Vec::new(),
            generation: 0,
            marks: BTreeMap::new(),
        }
    }

    /// Wie viele Knoten noch jemand benutzt
    #[cfg(feature = "selftest")]
    pub fn nodes_alive(&self) -> usize {
        self.nodes.values().filter(|node| node.strong_count() > 0).count()
    }

    pub fn open_node(&self, key: Key) -> Option<Arc<Node>> {
        self.nodes.get(&key)?.upgrade()
    }

    fn add_node(&mut self, parent: &Arc<Node>, name: &[u16], entry: Entry, slot: Slot) -> Arc<Node> {
        let key = (parent.first.load(Relaxed), slot.index);
        if let Some(node) = self.open_node(key) {
            return node;
        }
        let mut path = parent.path();
        if path.len() > 1 {
            path.push(SEPARATOR);
        }
        path.extend(name);
        path.iter_mut().for_each(|c| *c = upper(*c));
        let rights = self.rights.get(&path).cloned();
        let node = Arc::new(Node::new(Some(parent.clone()), name.into(), entry, slot, parent.letter, is_store(parent.letter, &path), rights));
        node.mark.lock().1 = self.marks.get(&key).copied().unwrap_or(0);
        if self.nodes.len() >= self.clean_at {
            self.nodes.retain(|_, node| node.strong_count() > 0);
            self.clean_at = 2 * self.nodes.len().max(32);
        }
        self.nodes.insert(key, Arc::downgrade(&node));
        node
    }

    /// Merkt sich für später, was der Virenschutz zu dieser Datei sagte, oder dass es nicht mehr gilt.
    fn keep_mark(&mut self, node: &Node) {
        let Some(key) = node.key() else { return };
        match node.mark() {
            0 => { self.marks.remove(&key); }
            mark => {
                if self.marks.len() >= MOST_MARKS {
                    self.marks.clear();
                }
                self.marks.insert(key, mark);
            }
        }
    }
    /// Entfernt die Rechte für einen Pfad und alles darunter.
    fn take_rights(&mut self, path: &[u16]) -> Vec<(Vec<u16>, Arc<Descriptor>)> {
        let mut taken = Vec::new();
        self.rights.retain(|other, rights| {
            let below = is_below(other, path);
            if below {
                taken.push((other.clone(), rights.clone()));
            }
            !below
        });
        taken
    }
}

/// Ist `other` dieser Pfad oder etwas darunter?
fn is_below(other: &[u16], path: &[u16]) -> bool {
    other.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest[0] == SEPARATOR)
}
fn is_store(letter: u8, path: &[u16]) -> bool {
    let folder = store_folder(letter);
    let full = |name: &'static str| folder.encode_utf16().chain([SEPARATOR]).chain(name.encode_utf16()).map(upper);
    STORES.iter().chain(&OTHERS).any(|name| path.iter().copied().eq(full(name)))
        || STARTS.iter().any(|start| path.iter().copied().take(folder.len() + 1 + start.len()).eq(full(start)))
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// Zerlegt einen Pfad. Liefert die Teile und ob er mit einem Trenner endet.
fn split(path: &[u16]) -> Result<(Vec<&[u16]>, bool), Status> {
    let path = path.strip_prefix(&[SEPARATOR]).ok_or(Status::OBJECT_NAME_INVALID)?;
    if path.is_empty() {
        return Ok((Vec::new(), true));
    }
    let (path, folder) = match path.strip_suffix(&[SEPARATOR]) {
        Some(path) => (path, true),
        None => (path, false),
    };
    // Erst den ganzen Pfad prüfen, damit der Fehler nicht vom Inhalt abhängt.
    let parts: Vec<_> = path.split(|&c| c == SEPARATOR).collect();
    if !parts.iter().all(|part| valid_name(part)) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    Ok((parts, folder))
}

impl Volume {
    /// Sucht einen Namen in einem Ordner.
    fn child(&self, tree: &mut Tree, parent: &Arc<Node>, part: &[u16], left: &mut usize)
        -> Result<Option<Arc<Node>>, Status> {
        if !parent.directory {
            return Err(Status::OBJECT_PATH_NOT_FOUND);
        }
        let mut found = None;
        self.list(parent.first.load(Relaxed), 0, left, |name, entry, slot| {
            let same = name.matches(part);
            if same {
                found = Some((name.text().to_vec(), entry, slot));
            }
            same
        })?;
        Ok(found.map(|(name, entry, slot)| tree.add_node(parent, &name, entry, slot)))
    }

    /// Geht alle Ordner eines Pfads entlang, der letzte Teil bleibt übrig.
    fn walk<'a>(&self, tree: &mut Tree, parts: &[&'a [u16]], left: &mut usize)
        -> Result<(Arc<Node>, Option<&'a [u16]>), Status> {
        let mut at = tree.root.clone();
        let Some((last, folders)) = parts.split_last() else { return Ok((at, None)) };
        for part in folders {
            at = self.child(tree, &at, part, left)?.filter(|node| node.directory)
                .ok_or(Status::OBJECT_PATH_NOT_FOUND)?;
        }
        if at.pending_delete() {
            return Err(Status::DELETE_PENDING);
        }
        Ok((at, Some(last)))
    }

    /// Legt eine Datei oder einen Ordner an.
    fn create(&self, tree: &mut Tree, parent: &Arc<Node>, name: &[u16], attributes: u8,
        rights: Option<Descriptor>) -> Result<Arc<Node>, Status> {
        if self.source.read_only() {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        // Punkt oder Leerzeichen am Ende verschluckt Windows, solche Namen wären nicht erreichbar.
        if matches!(name.last(), Some(0x20 | 0x2e)) {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        let mut path = parent.path();
        if path.len() > 1 {
            path.push(SEPARATOR);
        }
        path.extend(name);
        path.iter_mut().for_each(|c| *c = upper(*c));
        // Reste einer früheren Datei mit diesem Pfad dürfen für die neue nicht gelten.
        if !tree.take_rights(&path).is_empty() {
            self.save_rights(tree)?;
        }
        let mut entry = Entry::new(attributes);
        let directory = parent.first.load(Relaxed);
        if entry.directory() {
            let (cluster, _) = self.allocate(tree, 1, None)?;
            entry.set(cluster, 0);
            let mut dots = [0u8; 2 * ENTRY];
            for (raw, (count, first)) in dots.chunks_exact_mut(ENTRY).zip([(1, cluster), (2, self.dots(parent))]) {
                let mut dot = entry;
                dot.set(first, 0);
                raw.copy_from_slice(&dot.raw);
                raw[..11].fill(b' ');
                raw[..count].fill(b'.');
            }
            let start = self.sector(cluster)? * SECTOR as u64;
            self.clear(start, self.cluster_bytes())?;
            self.store(start, &dots)?;
        }
        let slot = self.short_name(directory, name)
            .and_then(|short| {
                entry.raw[..11].copy_from_slice(&short);
                self.insert(tree, directory, &entries(name, &short, &entry.raw))
            });
        let slot = match slot {
            Ok(slot) => slot,
            Err(status) => {
                if entry.directory() {
                    self.release(tree, entry.first())?;
                }
                return Err(status);
            }
        };
        tree.marks.remove(&(directory, slot.index));
        let node = tree.add_node(parent, name, entry, slot);
        if let Some(rights) = rights {
            if let Err(status) = self.set_node_rights(tree, &node, rights) {
                self.remove(tree, &node)?;
                return Err(status);
            }
        }
        tree.notify_node(&node, FILE_ACTION_ADDED, name_kind(&node));
        Ok(node)
    }

    /// Was in `..` steht: der Ordner darüber, für das Hauptverzeichnis 0.
    fn dots(&self, parent: &Node) -> u32 {
        match parent.first.load(Relaxed) {
            first if first == self.root => 0,
            first => first,
        }
    }

    /// Alter Name, den es in diesem Verzeichnis noch nicht gibt.
    fn short_name(&self, directory: u32, name: &[u16]) -> Result<[u8; 11], Status> {
        for round in 0..64 {
            let choices = short_names(name, round);
            let mut taken = 0u32;
            self.list(directory, 0, &mut { MAX_SEARCH }, |_, entry, _| {
                let mut short = [0; 11];
                short.copy_from_slice(&entry.raw[..11]);
                short.make_ascii_uppercase();
                for (i, choice) in choices.iter().enumerate() {
                    if short == *choice {
                        taken |= 1 << i;
                    }
                }
                taken == u32::MAX
            })?;
            if taken != u32::MAX {
                return Ok(choices[taken.trailing_ones() as usize]);
            }
        }
        Err(Status::DISK_FULL)
    }

    /// Notes a rename before it starts. If the power goes out between writing the new entry and erasing the old one, both names would share
    /// their clusters, and replacing one file later would destroy the other. Nothing has to take the note back: as soon as the old entry is
    /// gone it says nothing any more, two entries with the same first cluster only exist in between. Empty files have none and need no note.
    fn note_move(&self, old: u64, directory: u32, new: &Entry) -> Result<(), Status> {
        let Some(sector) = self.note.filter(|_| new.first() != 0) else { return Ok(()) };
        let mut note = [0; NOTE];
        note[..8].copy_from_slice(NOTE_MARK);
        note[8..16].copy_from_slice(&old.to_le_bytes());
        note[16..20].copy_from_slice(&directory.to_le_bytes());
        self.bytes(old, &mut note[20..52])?;
        note[52..].copy_from_slice(&new.raw);
        self.store(sector * SECTOR as u64, &note)
    }
    /// When mounting: takes the old name away if the power went out in the middle of a rename.
    pub(super) fn finish_move(&mut self) -> Result<(), Status> {
        let mut sector = [0; SECTOR];
        self.bytes(NOTE_SECTOR * SECTOR as u64, &mut sector)?;
        let note = &sector[..NOTE];
        if sector.iter().any(|&byte| byte != 0) && !note.starts_with(NOTE_MARK) {
            return Ok(()); // Belongs to someone else.
        }
        self.note = Some(NOTE_SECTOR);
        let (old, directory) = (u64::from(u32_at(note, 8)) | u64::from(u32_at(note, 12)) << 32, u32_at(note, 16));
        let (from, to) = ([self.data, self.data + u64::from(self.end - 2) * u64::from(self.cluster)].map(|at| at * SECTOR as u64), &note[52..]);
        // The note is foreign data as well, a stick may come from anywhere.
        if !(from[0]..from[1]).contains(&old) || old % ENTRY as u64 != 0 || self.sector(directory).is_err() {
            return Ok(());
        }
        let (mut raw, mut found) = ([0; ENTRY], None);
        self.bytes(old, &mut raw)?;
        let first = |raw: &[u8]| u32::from(u16_at(raw, 20)) << 16 | u32::from(u16_at(raw, 26));
        if raw != note[20..52] || first(&raw) == 0 || first(&raw) != first(to) {
            return Ok(());
        }
        let listed = self.list(directory, 0, &mut { MAX_SEARCH }, |_, entry, slot| {
            if entry.raw == *to {
                found = Some(slot);
            }
            found.is_some()
        });
        let Some(slot) = found.filter(|_| listed.is_ok()) else { return Ok(()) };
        if self.place(directory, slot.index, None)? != old {
            self.store(old, &[DELETED])?;
            if to[11] & DIRECTORY != 0 {
                let mut dots = Entry { raw: [0; ENTRY] };
                let place = self.place(first(to), 1, None)?;
                self.bytes(place, &mut dots.raw)?;
                if dots.raw.starts_with(b"..") {
                    dots.set(if directory == self.root { 0 } else { directory }, 0);
                    self.store(place, &dots.raw)?;
                }
            }
        }
        Ok(())
    }

    /// Streicht einen Eintrag und gibt seinen Platz frei.
    fn remove(&self, tree: &mut Tree, node: &Arc<Node>) -> Result<(), Status> {
        let (parent, slot) = {
            let place = node.place.lock();
            let Some(parent) = &place.parent else { return Err(Status::CANNOT_DELETE) };
            (parent.first.load(Relaxed), place.slot)
        };
        let mut path = node.path();
        path.iter_mut().for_each(|c| *c = upper(*c));
        self.erase(parent, slot)?;
        tree.nodes.remove(&(parent, slot.index));
        tree.marks.remove(&(parent, slot.index));
        node.gone.store(true, Relaxed);
        self.release(tree, node.first.load(Relaxed))?;
        if !tree.take_rights(&path).is_empty() {
            self.save_rights(tree)?;
        }
        Ok(())
    }

    fn is_empty(&self, node: &Node) -> Result<bool, Status> {
        let mut empty = true;
        self.list(node.first.load(Relaxed), 0, &mut { MAX_SEARCH }, |_, _, _| {
            empty = false;
            true
        })?;
        Ok(empty)
    }

    /// Eigene Rechte für eine Datei oder einen Ordner. Scheitert das Speichern, bleiben die alten.
    fn set_node_rights(&self, tree: &mut Tree, node: &Arc<Node>, rights: Descriptor) -> Result<(), Status> {
        rights.check()?;
        let mut path = node.path();
        path.iter_mut().for_each(|c| *c = upper(*c));
        if tree.rights.len() >= MAX_RIGHTS && !tree.rights.contains_key(&path) {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let rights = Arc::new(rights);
        let old = tree.rights.insert(path.clone(), rights.clone());
        if let Err(status) = self.save_rights(tree) {
            match old {
                Some(old) => tree.rights.insert(path, old),
                None => tree.rights.remove(&path),
            };
            return Err(status);
        }
        *node.rights.lock() = Some(rights);
        Ok(())
    }

    /// Schreibt alle Rechte in die ältere der beiden Dateien.
    fn save_rights(&self, tree: &mut Tree) -> Result<(), Status> {
        let generation = tree.generation + 1;
        // Erst rechnen, dann Speicher nehmen: Zu viel am Stück hielte den Kernel an.
        let size = 24 + tree.rights.iter().map(|(path, rights)| stored_size(path.len(), rights)).sum::<usize>();
        if size > MAX_STORE || tree.rights.keys().any(|path| path.len() > LONGEST) {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let mut data = Vec::new();
        data.try_reserve_exact(size).map_err(|_| Status::NO_MEMORY)?;
        data.extend(MAGIC);
        data.extend([0; 8]); // Prüfsumme
        data.extend(generation.to_le_bytes());
        for (path, rights) in &tree.rights {
            let rights = rights.bytes(Descriptor::PARTS);
            data.extend((path.len() as u16).to_le_bytes());
            data.extend((rights.len() as u16).to_le_bytes());
            data.extend(path.iter().flat_map(|c| c.to_le_bytes()));
            data.extend(rights);
        }
        debug_assert!(data.len() == size);
        let sum = checksum(&data[16..]);
        data[8..16].copy_from_slice(&sum.to_le_bytes());

        let (folder, _) = self.walk(tree, &[&wide(&store_folder(self.letter)[1..]), &[]], &mut { MAX_SEARCH })?;
        let name = wide(STORES[generation as usize % 2]);
        let node = match self.child(tree, &folder, &name, &mut { MAX_SEARCH })? {
            Some(node) => node,
            None => {
                // Für diesen Pfad gibt es nie Rechte, deshalb ruft sich das hier nicht selbst auf.
                self.create(tree, &folder, &name, (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) as u8, None)?
            }
        };
        // Neue Kette füllen, eintragen, alte freigeben. Niemand sonst hat die Datei offen.
        let (mut chain, mut rest) = (None, &data[..]);
        let written = (|| {
            let mut last = None;
            while !rest.is_empty() {
                let wanted = (rest.len() as u64).div_ceil(self.cluster_bytes()) as u32;
                let (first, count) = self.allocate(tree, wanted, last)?;
                chain.get_or_insert(first);
                last = Some(first + count - 1);
                let start = self.sector(first)? * SECTOR as u64;
                let part = rest.len().min(count as usize * self.cluster_bytes() as usize);
                for (i, bytes) in rest[..part].chunks(4096).enumerate() {
                    self.store(start + 4096 * i as u64, bytes)?;
                }
                rest = &rest[part..];
            }
            self.source.flush()
        })();
        if let Err(status) = written {
            if let Some(chain) = chain {
                self.release(tree, chain)?;
            }
            return Err(status);
        }
        let old = node.first.swap(chain.unwrap_or(0), Relaxed);
        node.epoch.fetch_add(1, Relaxed); // Was über die alte Kette bekannt ist, gilt nicht mehr.
        node.size.store(data.len() as u32, Relaxed);
        node.touch();
        node.save(self)?;
        self.source.flush()?;
        tree.generation = generation;
        self.release(tree, old)
    }

    /// Liest die neuere gültige Fassung der Rechte. `None`, wenn es keine gibt.
    fn load_rights(self: &Arc<Self>) -> Option<(u64, BTreeMap<Vec<u16>, Arc<Descriptor>>)> {
        STORES.iter().filter_map(|name| {
            let path = [&wide(store_folder(self.letter))[..], &[SEPARATOR], &wide(name)].concat();
            let data = self.open(&path, None, &Request::reading()).ok()?.0.load().ok()?;
            parse_rights(&data)
        }).max_by_key(|(generation, _)| *generation)
    }

    /// Öffnet einen Pfad ab dem Hauptverzeichnis oder legt ihn an. `who` ist `None`, wenn der
    /// Kernel selbst es will. Liefert auch die erteilten Rechte und was geschehen ist.
    pub fn open(self: &Arc<Self>, path: &[u16], who: Option<&Token>, request: &Request)
        -> Result<(File, u32, u64), Status> {
        let (parts, folder) = split(path)?;
        let wanted = map_file_rights(request.access) | request.access & 0x1ff_ffff;
        if wanted & !FILE_ALL != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        let everything = request.access & MAXIMUM_ALLOWED != 0;
        let must_be_folder = folder || request.options & FILE_DIRECTORY_FILE != 0;
        let mut tree = self.tree.lock();
        let tree = &mut *tree;
        let mut left = MAX_SEARCH;
        let (parent, last) = self.walk(tree, &parts, &mut left)?;
        let found = match last {
            None => Some(parent.clone()),
            Some(last) => self.child(tree, &parent, last, &mut left)?,
        };
        let delete_on_close = request.options & FILE_DELETE_ON_CLOSE != 0;
        let Some(node) = found else {
            if matches!(request.disposition, FILE_OPEN | FILE_OVERWRITE) {
                return Err(Status::OBJECT_NAME_NOT_FOUND);
            }
            if folder && request.options & FILE_DIRECTORY_FILE == 0 {
                return Err(Status::NOT_A_DIRECTORY);
            }
            let mut rights = None;
            if let Some(who) = who {
                let needed = if must_be_folder { FILE_APPEND_DATA } else { FILE_ADD_FILE };
                if parent.allowed(who) & needed == 0 {
                    return Err(Status::ACCESS_DENIED);
                }
                if let Some(new) = &request.rights {
                    let base = parent.rights().ok_or(Status::ACCESS_DENIED)?.inherited(1, must_be_folder);
                    rights = Some(change_rights(base, new, who)?);
                } else {
                    rights = parent.rights().and_then(|above| above.heir(&who.user, must_be_folder));
                }
                let sunk = match &rights {
                    Some(rights) => rights.sunk(who),
                    None => parent.rights().and_then(|above| above.inherited(1, must_be_folder).sunk(who)),
                };
                rights = sunk.or(rights);
                let path = [&parent.path()[..], &[SEPARATOR], last.unwrap_or(&[])].concat();
                if is_store(self.letter, &path.iter().map(|&c| upper(c)).collect::<Vec<_>>()) {
                    return Err(Status::ACCESS_DENIED);
                }
            }
            let kept = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
            let kind = if must_be_folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE };
            let node = self.create(tree, &parent, last.unwrap_or(&[]), (request.attributes & kept | kind) as u8, rights)?;
            // Wie bei NT darf der, der etwas anlegt, damit alles tun, was er verlangt.
            let granted = if everything { FILE_ALL } else { wanted };
            let opening = node.join(granted, request.share, delete_on_close, true, who.is_some())?;
            return Ok((File::new(self.clone(), node, opening, request.options), granted, FILE_CREATED));
        };

        // Die falsche Art zählt bei Windows vor „gibt es schon“, außer jemand legt ausdrücklich einen Ordner an.
        if folder && request.options & FILE_DIRECTORY_FILE == 0 && !node.directory {
            return Err(Status::NOT_A_DIRECTORY);
        }
        if request.options & FILE_NON_DIRECTORY_FILE != 0 && node.directory {
            return Err(Status::FILE_IS_A_DIRECTORY);
        }
        if request.disposition == FILE_CREATE {
            return Err(Status::OBJECT_NAME_COLLISION);
        }
        if must_be_folder && !node.directory {
            return Err(Status::NOT_A_DIRECTORY);
        }
        let overwrite = !matches!(request.disposition, FILE_OPEN | FILE_OPEN_IF);
        if overwrite && node.directory {
            return Err(Status::OBJECT_NAME_COLLISION);
        }
        let mut allowed = who.map_or(FILE_ALL, |who| node.allowed(who));
        if !node.directory && node.entry().raw[11] & READ_ONLY != 0 && who.is_some() {
            if delete_on_close {
                return Err(Status::CANNOT_DELETE);
            }
            allowed &= !(FILE_WRITE_DATA | FILE_APPEND_DATA);
        }
        let granted = wanted | if everything { allowed } else { 0 };
        let mut needed = granted | if overwrite { FILE_WRITE_DATA } else { 0 };
        if delete_on_close {
            needed |= DELETE;
        }
        if needed & !allowed != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        if delete_on_close && (parts.is_empty() || node.directory && !self.is_empty(&node)?) {
            return Err(if parts.is_empty() { Status::CANNOT_DELETE } else { Status::DIRECTORY_NOT_EMPTY });
        }
        // Andere vom Lesen aussperren darf nur, wer die Datei auch ändern dürfte. Sonst könnte
        // ein Programm die Bibliotheken des Systems für alle unbrauchbar machen.
        let may_lock = allowed & FILE_WRITE_DATA != 0;
        let opening = node.join(granted, request.share, delete_on_close, may_lock, who.is_some())?;
        let file = File::new(self.clone(), node, opening, request.options);
        Ok((file, granted, if overwrite { FILE_OVERWRITTEN } else { FILE_OPENED }))
    }

    /// Ändert Merkmale und Zeiten.
    fn change(&self, node: &Arc<Node>, change: &Change) -> Result<(), Status> {
        if self.source.read_only() {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        let mut tree = self.tree.lock();
        {
            let mut entry = node.entry.lock();
            if let Some(attributes) = change.attributes {
                let kept = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_ARCHIVE;
                entry.0.raw[11] = entry.0.raw[11] & !(kept as u8) | (attributes & kept) as u8;
            }
            entry.0.set_times(&change.times);
        }
        node.save(self)?;
        let kinds = [(change.attributes.is_some(), FILE_NOTIFY_CHANGE_ATTRIBUTES), (change.times[0].is_some(), FILE_NOTIFY_CHANGE_CREATION),
            (change.times[1].is_some(), FILE_NOTIFY_CHANGE_LAST_ACCESS), (change.times[2].is_some(), FILE_NOTIFY_CHANGE_LAST_WRITE)];
        let kind = kinds.into_iter().filter(|(changed, _)| *changed).fold(0, |all, (_, kind)| all | kind);
        tree.notify_node(node, FILE_ACTION_MODIFIED, kind);
        Ok(())
    }
}

/// Setzt neue Teile in `base` ein. Besitzer kann nur werden, wer im Token steht.
fn change_rights(mut base: Descriptor, new: &Partial, who: &Token) -> Result<Descriptor, Status> {
    let mut parts = 0;
    if let Some(owner) = &new.owner {
        if who.user != *owner && !(who.is_admin() && *owner == Sid::admins()) {
            return Err(Status::INVALID_OWNER);
        }
        parts |= OWNER_SECURITY_INFORMATION;
    }
    if new.group.is_some() {
        parts |= GROUP_SECURITY_INFORMATION;
    }
    if new.has_list {
        parts |= DACL_SECURITY_INFORMATION;
    }
    base.replace(parts, new)?;
    base.replace_label(new, who)?;
    Ok(base)
}

/// Platz für einen Eintrag in der Datei mit den Rechten
fn stored_size(path: usize, rights: &Descriptor) -> usize {
    4 + 2 * path + rights.size()
}
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, &b| (sum ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

fn parse_rights(data: &[u8]) -> Option<(u64, BTreeMap<Vec<u16>, Arc<Descriptor>>)> {
    let number = |bytes: &[u8]| Some(u64::from_le_bytes(bytes.try_into().ok()?));
    if data.get(..8)? != MAGIC || number(data.get(8..16)?)? != checksum(&data[16..]) {
        return None;
    }
    let generation = number(data.get(16..24)?)?;
    let mut rest = &data[24..];
    let mut rights = BTreeMap::new();
    while !rest.is_empty() {
        let (path, size) = (2 * usize::from(u16_at(rest.get(..4)?, 0)), usize::from(u16_at(rest, 2)));
        let bytes = rest.get(4..4 + path + size)?;
        let path_units = bytes[..path].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
        // Ein unlesbarer Eintrag sperrt nur seinen Pfad, die anderen gelten weiter.
        rights.insert(path_units, Arc::new(Descriptor::parse(&bytes[path..]).unwrap_or_else(|_| Descriptor::locked())));
        rest = &rest[4 + path + size..];
    }
    // Ohne Rechte für das Hauptverzeichnis wäre alles verboten.
    rights.contains_key(&[SEPARATOR][..]).then_some((generation, rights)).filter(|(g, _)| *g < u64::MAX / 2)
}

/// Rechte eines neuen Datenträgers: Alles gehört dem System, Benutzer dürfen lesen und
/// Programme starten. Schreiben dürfen sie nur in ihrem Ordner, siehe `make_home`.
fn default_rights() -> BTreeMap<Vec<u16>, Arc<Descriptor>> {
    let root = Descriptor::folder(Sid::system(), &[(Sid::system(), FILE_ALL), (Sid::admins(), FILE_ALL), (Sid::users(), FILE_READ_EXECUTE)]);
    // In Container kommt nur, was sie zum Laufen brauchen. Die Registry bleibt den strengen verschlossen.
    let open = |to: &[Sid]| {
        let more = to.iter().map(|sid| (sid.clone(), FILE_READ_EXECUTE));
        let entries: Vec<_> = [(Sid::system(), FILE_ALL), (Sid::admins(), FILE_ALL), (Sid::users(), FILE_READ_EXECUTE)].into_iter().chain(more).collect();
        Arc::new(Descriptor::folder(Sid::system(), &entries))
    };
    let both = [Sid::containers(), Sid::strict_containers()];
    let shared = |entries: &[(u8, u32, Sid)]| {
        let own = [(TO_FILES | TO_FOLDERS, FILE_ALL, Sid::system()), (TO_FILES | TO_FOLDERS, FILE_ALL, Sid::admins())];
        Arc::new(Descriptor::mixed(Sid::system(), own.into_iter().chain(entries.iter().cloned())))
    };
    // Wie bei Windows: Jeder darf dort etwas anlegen und behält es für sich, lesen dürfen es alle.
    let add = FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_EA | FILE_WRITE_ATTRIBUTES;
    let data = shared(&[(TO_FILES | TO_FOLDERS | ONLY_INHERIT, FILE_ALL, Sid::creator()), (TO_FILES | TO_FOLDERS, FILE_READ_EXECUTE, Sid::users()),
        (TO_FOLDERS, add, Sid::users())]);
    // Schlüssel legt dort `ncrypt` im Namen des Benutzers ab. Unter Windows macht das ein Dienst, dort dürfen Benutzer hier nur lesen.
    let keys = shared(&[(0, FILE_READ_EXECUTE | FILE_WRITE_DATA, Sid::users())]);
    BTreeMap::from([(vec![SEPARATOR], Arc::new(root)), (wide(r"\WINDOWS"), open(&both)), (wide(r"\PROGRAMME"), open(&both)),
        (wide(r"\WINDOWS\REGISTRY"), open(&both[..1])), (wide(r"\PROGRAMDATA"), data), (wide(r"\PROGRAMDATA\MICROSOFT"), open(&[])),
        // Was hier liegt, sieht und startet jeder. Hinein legt es deshalb nur, wer den PC verwaltet.
        (wide(r"\PROGRAMDATA\STARTMENÜ"), open(&[])), (wide(r"\PROGRAMDATA\DESKTOP"), open(&[])),
        (wide(r"\PROGRAMDATA\MICROSOFT\CRYPTO\KEYS"), keys)])
}

/// Rechte eines Laufwerks ohne System: Wie bei Windows darf dort jeder, der sich angemeldet hat, alles ablegen und ändern.
/// Container kommen nicht hinein, und den Ordner mit den Rechten sieht nur das System.
fn data_rights() -> BTreeMap<Vec<u16>, Arc<Descriptor>> {
    let change = FILE_ALL & !(WRITE_DAC | WRITE_OWNER | FILE_DELETE_CHILD);
    let root = Descriptor::folder(Sid::system(), &[(Sid::system(), FILE_ALL), (Sid::admins(), FILE_ALL), (Sid::users(), change)]);
    let store = Descriptor::folder(Sid::system(), &[(Sid::system(), FILE_ALL)]);
    let folder: Vec<u16> = wide(store_folder(b'D')).into_iter().map(upper).collect();
    // Im Papierkorb hat jeder seinen eigenen Ordner, und niemand legt sich dort den eines anderen an.
    let bin = Descriptor::folder(Sid::system(), &[(Sid::system(), FILE_ALL), (Sid::admins(), FILE_ALL), (Sid::users(), FILE_READ_EXECUTE)]);
    let bin_folder: Vec<u16> = wide(BIN).into_iter().map(upper).collect();
    BTreeMap::from([(vec![SEPARATOR], Arc::new(root)), (folder, Arc::new(store)), (bin_folder, Arc::new(bin))])
}

impl Node {
    /// Trägt eine Öffnung ein, wenn sie sich mit den anderen verträgt. `counts` ist falsch, wenn
    /// der Kernel selbst liest, dann stört sie niemanden.
    fn join(&self, access: u32, share: u32, delete_on_close: bool, may_lock: bool, counts: bool)
        -> Result<Opening, Status> {
        let mut opened = self.opened.lock();
        if opened.delete {
            return Err(Status::DELETE_PENDING);
        }
        let using = [access & (FILE_READ_DATA | FILE_EXECUTE) != 0,
            access & (FILE_WRITE_DATA | FILE_APPEND_DATA) != 0, access & DELETE != 0];
        let sharing = counts && using.contains(&true);
        let mut allowing = [FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_SHARE_DELETE].map(|kind| share & kind != 0);
        allowing[0] |= !may_lock;
        if sharing {
            for i in 0..3 {
                if using[i] && opened.allowing[i] != opened.sharing || !allowing[i] && opened.using[i] != 0 {
                    return Err(Status::SHARING_VIOLATION);
                }
            }
            for i in 0..3 {
                opened.using[i] += u32::from(using[i]);
                opened.allowing[i] += u32::from(allowing[i]);
            }
            opened.sharing += 1;
        }
        opened.count += 1;
        Ok(Opening { using, allowing, sharing, delete_on_close })
    }
}

impl Drop for File {
    fn drop(&mut self) {
        if self.quiet {
            return;
        }
        self.node.locks.close(self);
        let mut tree = self.volume.tree.lock();
        let (last, delete) = {
            let mut opened = self.node.opened.lock();
            if self.opening.sharing {
                for i in 0..3 {
                    opened.using[i] -= u32::from(self.opening.using[i]);
                    opened.allowing[i] -= u32::from(self.opening.allowing[i]);
                }
                opened.sharing -= 1;
            }
            opened.count -= 1;
            opened.delete |= self.opening.delete_on_close;
            (opened.count == 0, opened.delete)
        };
        // Fehler kann hier niemand mehr melden. Wer sicher sein will, ruft vorher `flush` auf.
        if last && delete {
            if self.volume.remove(&mut tree, &self.node).is_ok() {
                tree.notify_removed(&self.node);
            }
        } else {
            if last && self.node.spare.load(Relaxed) {
                let _ = self.trim_in(&mut tree);
            }
            if last && self.node.is_changed() {
                let _ = self.node.save(&self.volume);
            }
            if last && !self.node.directory {
                tree.keep_mark(&self.node);
            }
            drop(tree);
            if self.written.load(Relaxed) {
                let before = self.before.lock().take();
                if let Some(before) = before {
                    shield::after(self, before);
                }
                shield::written(self);
            }
        }
    }
}

/// Ein Ordner, den jemand im Auge behält, ohne ihn offen zu halten: Er lässt sich weiter löschen und umbenennen.
pub struct Folder {
    volume: Arc<Volume>,
    node: Arc<Node>,
}
impl Folder {
    pub fn is_deleted(&self) -> bool {
        self.node.pending_delete()
    }
    /// Mit Laufwerk
    pub fn full_path(&self) -> Vec<u16> {
        let _tree = self.volume.tree.lock();
        [&[self.volume.letter.into(), b':'.into()], &self.node.path()[..]].concat()
    }
}

impl File {
    pub fn folder(&self) -> Folder {
        Folder { volume: self.volume.clone(), node: self.node.clone() }
    }
    /// Dieselbe Datei für einen Abschnitt. Wie bei Windows hält der nach dem Schließen des Handles nur noch fest, was er selbst
    /// braucht: Schreibt er, muss jeder andere das erlauben, und eine Bibliothek schreibt niemand um.
    pub fn for_section(&self, writes: bool, image: bool) -> Result<Arc<File>, Status> {
        let opening = Opening { using: [false, writes, false], allowing: [true, !image, true], sharing: true, delete_on_close: false };
        {
            let mut opened = self.node.opened.lock();
            for i in 0..3 {
                opened.using[i] += u32::from(opening.using[i]);
                opened.allowing[i] += u32::from(opening.allowing[i]);
            }
            opened.sharing += 1;
            opened.count += 1;
        }
        let mut file = File::new(self.volume.clone(), self.node.clone(), opening, FILE_SYNCHRONOUS_NONALERT);
        file.trace = self.trace.clone();
        Ok(Arc::new(file))
    }
    pub fn entry(&self) -> Entry {
        self.node.entry()
    }
    /// Hat sie gerade jemand zum Schreiben offen?
    pub fn has_writers(&self) -> bool {
        self.node.opened.lock().using[1] != 0
    }
    /// Der jetzige Stand und was der Virenschutz genau dazu sagte, 0: nichts
    pub fn mark(&self) -> (Version, u32) {
        let version = self.version();
        let mark = *self.node.mark.lock();
        let mark = if mark.0 == version.1 { mark.1 } else { 0 };
        (version, mark)
    }
    /// Merkt sich das, wenn die Datei noch dieselbe ist wie bei `version`.
    pub fn set_mark(&self, version: &Version, mark: u32) -> bool {
        let mut tree = self.volume.tree.lock();
        if self.is_gone() || !version.is_of(self) {
            return false;
        }
        *self.node.mark.lock() = (version.1, mark);
        tree.keep_mark(&self.node);
        *version == self.version()
    }
    /// Gelöscht oder ersetzt
    pub fn is_gone(&self) -> bool {
        self.node.gone.load(Relaxed)
    }
    /// Eindeutig, solange die Datei nicht umbenannt wird.
    pub fn number(&self) -> u64 {
        let place = self.node.place.lock();
        let parent = place.parent.as_ref().map_or(0, |parent| parent.first.load(Relaxed));
        u64::from(parent) << 32 | u64::from(place.slot.index)
    }
    /// Vollständiger Pfad. Auf dem Laufwerk mit dem System ohne Buchstaben, auf anderen mit. So kann dort nichts für etwas
    /// aus `\Windows` oder `\Programme` gehalten werden, das sich nur dorthin schreiben lässt, wer es darf.
    pub fn path(&self) -> Vec<u16> {
        let path = self.local_path();
        if self.volume.letter == SYSTEM_DRIVE { path } else { [&[self.volume.letter.into(), b':'.into()], &path[..]].concat() }
    }
    /// Ohne Laufwerk, auf jedem. Nicht geeignet, um zu entscheiden, wem etwas gehört.
    pub fn local_path(&self) -> Vec<u16> {
        let _tree = self.volume.tree.lock();
        self.node.path()
    }
    pub fn change(&self, change: &Change) -> Result<(), Status> {
        self.volume.change(&self.node, change)
    }

    pub fn is_deleted(&self) -> bool {
        self.node.pending_delete()
    }
    /// Löscht die Datei, sobald sie niemand mehr offen hat, oder nimmt das zurück.
    pub fn set_delete(&self, delete: bool) -> Result<(), Status> {
        if let Some(trace) = &self.trace {
            trace.deleting(self, delete)?;
        }
        let tree = self.volume.tree.lock();
        if delete {
            if self.volume.source.read_only() {
                return Err(Status::MEDIA_WRITE_PROTECTED);
            }
            if self.node.parent().is_none() || self.node.entry().raw[11] & READ_ONLY != 0 {
                return Err(Status::CANNOT_DELETE);
            }
            if self.node.directory && !self.volume.is_empty(&self.node)? {
                return Err(Status::DIRECTORY_NOT_EMPTY);
            }
        }
        self.node.opened.lock().delete = delete;
        drop(tree);
        if delete {
            shield::deleting(self);
        }
        Ok(())
    }

    pub fn rights(&self) -> Result<Descriptor, Status> {
        let _tree = self.volume.tree.lock();
        self.node.rights().ok_or(Status::ACCESS_DENIED)
    }
    pub fn set_rights(&self, parts: u32, new: Partial, who: &Token) -> Result<(), Status> {
        let mut tree = self.volume.tree.lock();
        if self.node.pending_delete() {
            return Err(Status::DELETE_PENDING);
        }
        let mut new = new;
        if parts & OWNER_SECURITY_INFORMATION == 0 {
            new.owner = None;
        } else if new.owner.is_none() {
            return Err(Status::INVALID_OWNER);
        }
        if parts & GROUP_SECURITY_INFORMATION == 0 {
            new.group = None;
        }
        new.has_list = parts & DACL_SECURITY_INFORMATION != 0;
        new.has_label = parts & LABEL_SECURITY_INFORMATION != 0;
        let base = self.node.rights().ok_or(Status::ACCESS_DENIED)?;
        let rights = change_rights(base, &new, who)?;
        self.volume.set_node_rights(&mut tree, &self.node, rights)?;
        tree.notify_node(&self.node, FILE_ACTION_MODIFIED, FILE_NOTIFY_CHANGE_SECURITY);
        Ok(())
    }

    /// Verschiebt die Datei oder den Ordner auf einen anderen Pfad desselben Datenträgers.
    pub fn rename(&self, path: &[u16], replace: bool, who: Option<&Token>) -> Result<(), Status> {
        let (volume, node) = (&*self.volume, &self.node);
        let (parts, folder) = split(path)?;
        if volume.source.read_only() {
            return Err(Status::MEDIA_WRITE_PROTECTED);
        }
        let mut tree = volume.tree.lock();
        let tree = &mut *tree;
        let mut left = MAX_SEARCH;
        let (parent, last) = volume.walk(tree, &parts, &mut left)?;
        let (Some(name), Some(old_parent)) = (last, node.parent()) else { return Err(Status::ACCESS_DENIED) };
        if folder && !node.directory || matches!(name.last(), Some(0x20 | 0x2e)) {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        if node.pending_delete() {
            return Err(Status::DELETE_PENDING);
        }
        // Ein Ordner kann nicht in sich selbst liegen.
        if parent.is_in(node) {
            return Err(Status::INVALID_PARAMETER);
        }
        let target = volume.child(tree, &parent, name, &mut left)?.filter(|target| !Arc::ptr_eq(target, node));
        let canonical = |name: &[u16]| -> Vec<u16> {
            let folder = parent.path();
            let folder = if folder.len() > 1 { &folder[..] } else { &[] };
            [folder, &[SEPARATOR], name].concat().iter().map(|&c| upper(c)).collect()
        };
        if let Some(who) = who {
            let needed = if node.directory { FILE_APPEND_DATA } else { FILE_ADD_FILE };
            if parent.allowed(who) & needed == 0 || is_store(volume.letter, &canonical(name)) {
                return Err(Status::ACCESS_DENIED);
            }
            let held = |path: &[u16]| shield::holds_choice(&String::from_utf16_lossy(path));
            if node.directory && (held(&node.path()) || held(&canonical(name))) {
                return Err(Status::ACCESS_DENIED);
            }
        }
        if let Some(target) = &target {
            if !replace {
                return Err(Status::OBJECT_NAME_COLLISION);
            }
            if target.directory || node.directory || target.opened.lock().count != 0
                || target.entry().raw[11] & READ_ONLY != 0
                || who.is_some_and(|who| target.allowed(who) & DELETE == 0) {
                return Err(Status::ACCESS_DENIED);
            }
        }

        let mut old_path = node.path();
        old_path.iter_mut().for_each(|c| *c = upper(*c));
        // Der Ersetzte behält seine Schreibweise, sein Eintrag wird ja weiterbenutzt.
        let final_name = target.as_ref().map_or(name.to_vec(), |target| target.place.lock().name.clone());
        let new_path = canonical(&final_name);
        // Auch was offen ist oder eigene Rechte hat, muss danach noch einen brauchbaren Pfad haben.
        let too_long = |path: usize| path - old_path.len() + new_path.len() > LONGEST;
        if new_path.len() > old_path.len() && tree.nodes.values().filter_map(Weak::upgrade)
            .any(|other| other.is_in(node) && too_long(other.path().len())) {
            return Err(Status::NAME_TOO_LONG);
        }
        let mut size = 24;
        for (path, rights) in &tree.rights {
            size += stored_size(path.len(), rights);
            if is_below(path, &old_path) {
                if too_long(path.len()) {
                    return Err(Status::NAME_TOO_LONG);
                }
                size += stored_size(path.len() - old_path.len() + new_path.len(), rights);
            }
        }
        // Beim Verschieben stehen die Rechte kurz an beiden Pfaden.
        if new_path != old_path && size > MAX_STORE {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        // Die Rechte zuerst an den neuen Pfad. Bricht es danach ab, gehören sie zu einem Pfad, den
        // es nicht gibt, und werden beim Anlegen verworfen.
        let mut moved: Vec<_> = tree.rights.iter().filter(|(path, _)| is_below(path, &old_path))
            .map(|(path, rights)| ([&new_path[..], &path[old_path.len()..]].concat(), rights.clone())).collect();
        // Was bisher nur geerbt hat, gehört in einem Ordner wie `ProgramData` ab jetzt dem, der es dorthin legt.
        // Eine geerbte Schutzstufe geht mit, sonst gälte Heruntergeladenes nach dem Verschieben als gewöhnlich.
        let mut heir = None;
        if !Arc::ptr_eq(&old_parent, &parent) && node.rights.lock().is_none() {
            if let (Some(old), Some(above)) = (node.rights(), parent.rights()) {
                heir = who.and_then(|who| above.heir(&who.user, node.directory));
                let kept = heir.as_ref().unwrap_or(&above.inherited(1, node.directory)).keeping_label(&old);
                heir = kept.or(heir);
            }
        }
        let heir = heir.map(Arc::new);
        if let Some(heir) = &heir {
            if tree.rights.len() >= MAX_RIGHTS {
                return Err(Status::INSUFFICIENT_RESOURCES);
            }
            moved.push((new_path.clone(), heir.clone()));
        }
        let (old_directory, new_directory) = (old_parent.first.load(Relaxed), parent.first.load(Relaxed));
        let old_slot = node.place.lock().slot;
        let old_place = volume.place(old_directory, old_slot.index, None)?;
        let backup = tree.rights.clone();
        if new_path != old_path {
            let replaced = tree.take_rights(&new_path);
            if !moved.is_empty() || !replaced.is_empty() {
                tree.rights.extend(moved.iter().cloned());
                if let Err(status) = volume.save_rights(tree) {
                    tree.rights = backup;
                    return Err(status);
                }
            }
        }

        let mut entry = node.entry();
        let placed = match &target {
            Some(target) => {
                // Ein einziger Sektor macht aus dem alten Eintrag den neuen.
                let slot = target.place.lock().slot;
                let short = target.entry().raw;
                entry.raw[..11].copy_from_slice(&short[..11]);
                entry.raw[12] = short[12];
                volume.note_move(old_place, new_directory, &entry)
                    .and_then(|()| volume.place(new_directory, slot.index, None))
                    .and_then(|place| volume.store(place, &entry.raw)).map(|()| slot)
            }
            None => volume.short_name(new_directory, &final_name).and_then(|short| {
                entry.raw[..11].copy_from_slice(&short);
                volume.note_move(old_place, new_directory, &entry)?;
                volume.insert(tree, new_directory, &entries(&final_name, &short, &entry.raw))
            }),
        };
        let slot = match placed {
            Ok(slot) => slot,
            Err(status) => {
                tree.rights = backup;
                let _ = volume.save_rights(tree);
                return Err(status);
            }
        };
        if let Some(target) = &target {
            tree.nodes.remove(&(new_directory, slot.index));
            target.gone.store(true, Relaxed);
            volume.erase(old_directory, old_slot)?;
            volume.release(tree, target.first.load(Relaxed))?;
        } else {
            volume.erase(old_directory, old_slot)?;
        }
        if node.directory && old_directory != new_directory {
            let place = volume.place(node.first.load(Relaxed), 1, None)?;
            let mut dots = Entry { raw: [0; ENTRY] };
            volume.bytes(place, &mut dots.raw)?;
            if dots.raw.starts_with(b"..") {
                dots.set(volume.dots(&parent), 0);
                volume.store(place, &dots.raw)?;
            }
        }
        tree.nodes.remove(&(old_directory, old_slot.index));
        tree.nodes.insert((new_directory, slot.index), Arc::downgrade(node));
        // Für den neuen Platz trägt sie sich beim Schließen ein.
        tree.marks.remove(&(old_directory, old_slot.index));
        tree.marks.remove(&(new_directory, slot.index));
        *node.entry.lock() = (entry, false);
        if heir.is_some() {
            *node.rights.lock() = heir;
        }
        if let Some(target) = &target {
            tree.notify_removed(target);
        }
        let stays = Arc::ptr_eq(&old_parent, &parent);
        tree.notify_node(node, if stays { FILE_ACTION_RENAMED_OLD_NAME } else { FILE_ACTION_REMOVED }, name_kind(node));
        *node.place.lock() = Place { parent: Some(parent), slot, name: final_name };
        tree.notify_node(node, if stays { FILE_ACTION_RENAMED_NEW_NAME } else { FILE_ACTION_ADDED }, name_kind(node));
        if new_path != old_path && !tree.take_rights(&old_path).is_empty() {
            volume.save_rights(tree)?;
        }
        Ok(())
    }
}

impl Request {
    /// Eine vorhandene Datei lesen, ohne jemanden zu stören.
    pub fn reading() -> Self {
        Request { access: FILE_READ_EXECUTE, share: 7, disposition: FILE_OPEN, options: 0, attributes: 0, rights: None }
    }
}

/// Alle Laufwerke von A bis Z
static DRIVES: Mutex<[Option<Arc<Volume>>; 26]> = Mutex::new([const { None }; 26]);
/// So viele Seiten belegt, was von den Laufwerken gemerkt ist. Mehr als `BLOCKS` je Laufwerk werden es nie.
#[cfg(feature = "selftest")]
pub fn remembered_pages() -> usize {
    let drives: Vec<_> = DRIVES.lock().iter().flatten().cloned().collect();
    drives.iter().map(|volume| volume.cache.lock().data.len()).sum()
}
fn drive(letter: u8) -> Result<Arc<Volume>, Status> {
    let index = letter.to_ascii_uppercase().wrapping_sub(b'A');
    DRIVES.lock().get(usize::from(index)).cloned().flatten().ok_or(Status::OBJECT_PATH_NOT_FOUND)
}
fn system() -> Result<Arc<Volume>, Status> {
    drive(SYSTEM_DRIVE)
}
/// Ein Bit je Laufwerk, wie bei `GetLogicalDrives`
pub fn drives() -> u32 {
    DRIVES.lock().iter().enumerate().map(|(i, drive)| u32::from(drive.is_some()) << i).sum()
}
/// Buchstabe jedes Laufwerks, was frei ist und wie viel es fasst, in Bytes
pub fn rooms() -> Vec<(u8, u64, u64)> {
    let volumes: Vec<_> = DRIVES.lock().iter().flatten().cloned().collect();
    volumes.iter().filter_map(|volume| {
        let (all, free, cluster) = volume.space().ok()?;
        let bytes = |count: u32| u64::from(count) * u64::from(cluster) * 512;
        Some((volume.letter, bytes(free), bytes(all)))
    }).collect()
}
/// Wie das Laufwerk heißt, leer ohne Namen
pub fn label(letter: u8) -> String {
    drive(letter).and_then(|volume| volume.label()).map(|name| String::from_utf16_lossy(&name)).unwrap_or_default()
}
/// Buchstabe jedes Laufwerks, der wievielte Datenträger es ist und wie viele Sektoren der ganze hat
pub fn places() -> Vec<(u8, u32, u64)> {
    let volumes: Vec<_> = DRIVES.lock().iter().flatten().cloned().collect();
    volumes.iter().map(|volume| {
        let (disk, sectors) = volume.source.origin();
        (volume.letter, disk, sectors)
    }).collect()
}

fn mount(source: Source, letter: u8) -> Result<Arc<Volume>, Status> {
    let volume = Arc::new(Volume::mount(source, letter)?);
    volume.set_up();
    DRIVES.lock()[usize::from(letter - b'A')] = Some(volume.clone());
    Ok(volume)
}
pub fn mount_system(source: Source) -> Result<Arc<Volume>, Status> {
    mount(source, SYSTEM_DRIVE)
}
/// Hängt ein weiteres Laufwerk unter dem nächsten freien Buchstaben ab D ein.
pub fn mount_data(source: Source) -> Result<(char, Arc<Volume>), Status> {
    let used = drives() | crate::shares::letters();
    let letter = (b'D'..=b'Z').find(|letter| used >> (letter - b'A') & 1 == 0).ok_or(Status::INSUFFICIENT_RESOURCES)?;
    mount(source, letter).map(|volume| (letter.into(), volume))
}

/// Schreibt alles weg und lässt danach niemanden mehr heran. Eine angefangene Änderung wird vorher fertig.
pub fn shut_down() -> Result<(), Status> {
    let volumes: Vec<_> = DRIVES.lock().iter().flatten().cloned().collect();
    // Auch wenn eines scheitert, kommen die anderen noch dran.
    volumes.iter().fold(Ok(()), |result, volume| {
        core::mem::forget(volume.tree.lock());
        result.and(volume.source.flush())
    })
}

/// Was Programme für alle Benutzer ablegen, unter Windows ebenfalls versteckt
/// Fehlen Startmenü oder Schreibtisch, legen Installer wie der von Firefox ihre Verknüpfungen gar nicht erst an.
const SHARED: [&str; 7] = [r"\ProgramData", r"\ProgramData\Microsoft", r"\ProgramData\Microsoft\Crypto", r"\ProgramData\Microsoft\Crypto\Keys",
    r"\ProgramData\Startmenü", r"\ProgramData\Startmenü\Startup", r"\ProgramData\Desktop"];
impl Volume {
    /// Lädt die Rechte und legt den Ordner für die Benutzer an.
    pub fn set_up(self: &Arc<Self>) {
        // Die Rechte brauchen ihren Ordner. Scheitert es, weil der Datenträger nur lesbar oder voll ist, gelten sie bis zum Neustart.
        if self.letter != SYSTEM_DRIVE {
            let hidden = Change { attributes: Some(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM), ..Change::default() };
            for folder in [store_folder(self.letter), BIN] {
                let _ = self.make_folder(folder).and_then(|folder| folder.change(&hidden));
            }
        }
        let stored = self.load_rights();
        let exists = |name: &&str| {
            let path = [&wide(store_folder(self.letter))[..], &[SEPARATOR], &wide(name)].concat();
            self.open(&path, None, &Request::reading()).is_ok()
        };
        if stored.is_none() && STORES.iter().any(exists) {
            println!("Gespeicherte Rechte sind beschädigt, es gelten die normalen.");
        }
        {
            let mut tree = self.tree.lock();
            (tree.generation, tree.rights) = stored.unwrap_or_default();
        }
        // Scheitert, wenn der Datenträger nur lesbar oder voll ist.
        if self.letter == SYSTEM_DRIVE {
            let _ = self.make_folder(HOMES);
        }
        for folder in SHARED.iter().copied().filter(|_| self.letter == SYSTEM_DRIVE) {
            let hidden = Change { attributes: Some(FILE_ATTRIBUTE_HIDDEN), ..Change::default() };
            let _ = self.make_folder(folder).and_then(|made| if folder == SHARED[0] { made.change(&hidden) } else { Ok(()) });
        }
        // Erst jetzt, denn wer einen Ordner anlegt, verwirft alte Rechte für dessen Pfad.
        let mut tree = self.tree.lock();
        for (path, rights) in if self.letter == SYSTEM_DRIVE { default_rights() } else { data_rights() } {
            tree.rights.entry(path).or_insert(rights);
        }
        *tree.root.rights.lock() = tree.rights.get(&[SEPARATOR][..]).cloned();
    }
    fn make_folder(self: &Arc<Self>, path: &str) -> Result<File, Status> {
        let request = Request { disposition: FILE_OPEN_IF, options: FILE_DIRECTORY_FILE, ..Request::reading() };
        self.open(&wide(path), None, &request).map(|(file, ..)| file)
    }
    /// Ordner, in den nur dieser Benutzer und Administratoren kommen. Hat er schon eigene Rechte, bleiben sie.
    fn make_private(self: &Arc<Self>, path: &str, owner: &Sid) -> Result<File, Status> {
        self.make_guarded(path, owner, &[(Sid::system(), FILE_ALL), (Sid::admins(), FILE_ALL), (owner.clone(), FILE_ALL)])
    }
    fn make_guarded(self: &Arc<Self>, path: &str, owner: &Sid, who: &[(Sid, u32)]) -> Result<File, Status> {
        let folder = self.make_folder(path)?;
        let mut tree = self.tree.lock();
        let path: Vec<u16> = wide(path).into_iter().map(upper).collect();
        if !tree.rights.contains_key(&path) {
            let rights = Descriptor::folder(owner.clone(), who);
            self.set_node_rights(&mut tree, &folder.node, rights)?;
        }
        drop(tree);
        Ok(folder)
    }
    /// Text aus einem Wert der Registry: vorn die Art, dahinter der Text mit einer 0. `None`, wenn es ihn nicht gibt oder er etwas anderes ist
    fn text_value(self: &Arc<Self>, path: &str, who: Option<&Token>) -> Option<String> {
        const LONGEST: u32 = 4 + 2 * 1024;
        let (file, ..) = self.open(&wide(path), who, &Request { access: FILE_READ_DATA, ..Request::reading() }).ok()?;
        text_of(&if file.size() <= LONGEST { file.load().ok()? } else { return None })
    }
    /// Legt so einen Wert an, den Schlüssel gibt es schon.
    fn set_text_value(self: &Arc<Self>, path: &str, kind: u32, text: &str) -> Result<(), Status> {
        let bytes: Vec<u8> = kind.to_le_bytes().into_iter().chain(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)).collect();
        self.set_value(path, &bytes)
    }
    fn set_number_value(self: &Arc<Self>, path: &str, number: u32) -> Result<(), Status> {
        self.set_value(path, &[NUMBER.to_le_bytes(), number.to_le_bytes()].concat())
    }
    fn number_value(self: &Arc<Self>, path: &str) -> Option<u32> {
        let (file, ..) = self.open(&wide(path), None, &Request { access: FILE_READ_DATA, ..Request::reading() }).ok()?;
        let bytes = if file.size() == 8 { file.load().ok()? } else { return None };
        let [kind, number] = [0, 4].map(|at| bytes.get(at..at + 4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])));
        if kind? == NUMBER { number } else { None }
    }
    /// In front the kind, behind it the data
    fn set_value(self: &Arc<Self>, path: &str, bytes: &[u8]) -> Result<(), Status> {
        let (file, ..) = self.open(&wide(path), None, &Request { access: FILE_ALL, share: 0, disposition: FILE_OVERWRITE_IF, ..Request::reading() })?;
        let mut done = 0;
        file.write(Start::At(0), bytes.len() as u64, |place| {
            place.copy_from_slice(&bytes[done..done + place.len()]);
            done += place.len();
            Ok(())
        }).map(drop)
    }
    /// Der Papierkorb eines Benutzers auf diesem Laufwerk
    fn make_bin(self: &Arc<Self>, owner: &Sid) -> Result<(), Status> {
        let hidden = Change { attributes: Some(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM), ..Change::default() };
        self.make_folder(BIN)?.change(&hidden)?;
        self.make_private(&format!("{BIN}\\{owner}"), owner)?.change(&hidden)
    }
    /// Legt an, was im Ordner eines Benutzers und bei seinem Papierkorb fehlt. Hinein kommen nur er und Administratoren, auch wenn es das Konto nicht mehr gibt.
    pub fn make_home(self: &Arc<Self>, name: &str, owner: &Sid) -> Result<(), Status> {
        let home = format!("{HOMES}\\{name}");
        self.make_private(&home, owner)?;
        self.make_bin(owner)?;
        // Die verlegbaren kommen weiter unten.
        FOLDERS.iter().filter(|folder| PLACES.iter().all(|place| place.0 != **folder)).try_for_each(|folder| self.make_folder(&format!("{home}\\{folder}")).map(drop))?;
        // Wie bei Windows dürfen Container die Registry des Benutzers lesen, aber nur, wenn sie nicht streng sind.
        self.make_guarded(&format!("{home}\\Registry"), owner, &[(Sid::system(), FILE_ALL), (Sid::admins(), FILE_ALL), (owner.clone(), FILE_ALL),
            (Sid::containers(), FILE_READ_EXECUTE)])?;
        for key in KEYS {
            for (end, _) in key.match_indices('\\').chain([(key.len(), "")]) {
                self.make_folder(&format!("{home}\\Registry\\{}", &key[..end]))?;
            }
        }
        for key in PLACE_KEYS {
            for (end, _) in key.match_indices('\\').chain([(key.len(), "")]) {
                self.make_folder(&format!("{home}\\{}", &key[..end]))?;
            }
        }
        for (folder, name) in PLACES {
            let usual = format!(r"%USERPROFILE%\{folder}");
            let value = format!(r"{home}\{}\={name}", PLACE_KEYS[0]);
            let now = self.text_value(&value, None);
            // Liegt er woanders, entsteht hier keiner, auch wenn sein Laufwerk gerade fehlt. Nachsehen würde das Anmelden nur aufhalten.
            if now.as_ref().is_none_or(|now| now.eq_ignore_ascii_case(&usual)) {
                self.make_folder(&format!("{home}\\{folder}"))?;
            }
            if now.is_none() {
                // Ist das Laufwerk voll, gilt auch ohne diese Werte dasselbe.
                let whole = format!(r"{}:{home}\{folder}", char::from(self.letter));
                let _ = self.set_text_value(&value, EXPAND, &usual).and_then(|()| self.set_text_value(&format!(r"{home}\{}\={name}", PLACE_KEYS[1]), TEXT, &whole));
            }
        }
        // Git Bash asks here before it runs programs inside a pseudo console. For that it looks into the one Windows makes, and ours is built
        // differently. With this it uses its own pipes instead of reporting an error at every command. Whoever changes it keeps that.
        let value = format!(r"{home}\Registry\Console\=ForceV2");
        if self.number_value(&value).is_none() {
            self.make_folder(&format!(r"{home}\Registry\Console"))?;
            let _ = self.set_number_value(&value, 0);
        }
        // Wie bei Windows: Was Programme sich merken, steht nicht zwischen den eigenen Sachen.
        let hidden = Change { attributes: Some(FILE_ATTRIBUTE_HIDDEN), ..Change::default() };
        self.make_folder(&format!("{home}\\AppData"))?.change(&hidden)
    }
}

/// Was ein KI-Agent statt des Benutzerordners bekommt, `path` mit Laufwerk. Hinein kommen auch der Benutzer selbst und Administratoren.
pub fn make_agent_home(path: &str, owner: &Sid) -> Result<(), Status> {
    let volume = system()?;
    let home = &path[2..];
    for (end, _) in home.match_indices('\\').skip(1) {
        volume.make_folder(&home[..end])?;
    }
    volume.make_private(home, owner)?;
    for folder in [r"AppData", r"AppData\Roaming", r"AppData\Local", r"AppData\Local\Temp", "Registry"] {
        volume.make_folder(&format!("{home}\\{folder}"))?;
    }
    for key in KEYS {
        for (end, _) in key.match_indices('\\').chain([(key.len(), "")]) {
            volume.make_folder(&format!("{home}\\Registry\\{}", &key[..end]))?;
        }
    }
    Ok(())
}

/// Gemeinsamer Ordner für Dienste und alles andere, was als System läuft
pub const SYSTEM_TEMP: &str = r"C:\Windows\Temp";
/// Ordner eines Diensts, `path` mit Laufwerk
pub fn make_service_home(path: &str, owner: &Sid) -> Result<(), Status> {
    let volume = system()?;
    volume.make_folder(&SYSTEM_TEMP[2..])?;
    let path = &path[2..];
    // Alles darüber gehört dem System, wie der ganze Rest von C:\Windows.
    for (end, _) in path.match_indices('\\').skip(1) {
        volume.make_folder(&path[..end])?;
    }
    volume.make_private(path, owner)?;
    ["AppData", r"AppData\Roaming", r"AppData\Local", r"AppData\Local\Temp"].iter().try_for_each(|folder| volume.make_folder(&format!("{path}\\{folder}")).map(drop))
}
pub fn make_home(name: &str, owner: &Sid) -> Result<(), Status> {
    system()?.make_home(name, owner)?;
    let others: Vec<_> = DRIVES.lock().iter().flatten().filter(|volume| volume.letter != SYSTEM_DRIVE).cloned().collect();
    for volume in others {
        // Etwa ein volles Laufwerk. Dort gibt es dann keinen Papierkorb, sonst geht alles.
        if let Err(status) = volume.make_bin(owner) {
            crate::println!("Papierkorb auf {}: fehlt: {}", char::from(volume.letter), status.text());
        }
    }
    Ok(())
}
/// Ein Text aus der Registry auf C:, `path` mit Laufwerk
pub fn text_value(path: &str, who: Option<&Token>) -> Option<String> {
    system().ok()?.text_value(path.get(2..)?, who)
}
/// Alle Texte in einem Schlüssel, nach Namen geordnet. Zu viele oder zu lange zählen nicht.
pub fn text_values(key: &str, who: Option<&Token>) -> Vec<(String, String)> {
    const MOST: usize = 256;
    const LONGEST: u32 = 4 + 2 * 32768;
    let mut names = Vec::new();
    let Ok((folder, ..)) = open_as(&wide(key), who, &Request::reading()) else { return Vec::new() };
    let _ = folder.list(|name, entry| {
        if let ([61, rest @ ..], false) = (name.text(), entry.directory()) {
            names.push(rest.to_vec());
        }
        names.len() == MOST
    });
    let mut all: Vec<(String, String)> = names.into_iter().filter_map(|name| {
        let path = format!(r"{key}\={}", String::from_utf16_lossy(&name));
        let (file, ..) = open_as(&wide(&path), who, &Request { access: FILE_READ_DATA, ..Request::reading() }).ok()?;
        let text = text_of(&(file.size() <= LONGEST).then(|| file.load().ok()).flatten()?)?;
        let mut clear = Vec::new();
        nt::registry::unescape(&name, |c| clear.push(c));
        Some((String::from_utf16_lossy(&clear), text))
    }).collect();
    all.sort();
    all
}
/// Vorn die Art, dahinter der Text mit einer 0
fn text_of(data: &[u8]) -> Option<String> {
    let (kind, text) = data.split_at_checked(4)?;
    if kind != TEXT.to_le_bytes() && kind != EXPAND.to_le_bytes() {
        return None;
    }
    let units: Vec<u16> = text.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).take_while(|&unit| unit != 0).collect();
    Some(String::from_utf16_lossy(&units))
}
/// Schreibt so einen Text, `key` ohne Laufwerk, und legt den Schlüssel dafür an.
pub fn set_text_value(key: &str, name: &str, text: &str) -> Result<(), Status> {
    let volume = system()?;
    for end in key.match_indices('\\').map(|(at, _)| at).filter(|&at| at > 0).chain([key.len()]) {
        volume.make_folder(&key[..end])?;
    }
    volume.set_text_value(&format!(r"{key}\={name}"), TEXT, text)
}
/// The same with a number. The key is there already.
pub fn set_number_value(key: &str, name: &str, number: u32) -> Result<(), Status> {
    system()?.set_number_value(&format!(r"{key}\={name}"), number)
}
pub fn number_value(path: &str) -> Option<u32> {
    system().ok()?.number_value(path.get(2..)?)
}
/// Wem gehört diese Datei oder dieser Ordner?
pub fn owner(path: &str) -> Option<Sid> {
    let (file, ..) = open_as(&wide(path), None, &Request { access: READ_CONTROL, ..Request::reading() }).ok()?;
    Some(file.rights().ok()?.owner)
}
/// Ordner, in den nicht einmal Administratoren hineinsehen
pub fn make_locked(path: &str) -> Result<(), Status> {
    let volume = system()?;
    volume.make_guarded(&path[2..], &Sid::system(), &[(Sid::system(), FILE_ALL)]).map(drop)
}
/// Ein Ordner, in dem jeder liest und nur das System schreibt, auch kein Administrator
pub fn make_shown(path: &str) -> Result<(), Status> {
    let all = [(Sid::system(), FILE_ALL), (Sid::admins(), FILE_READ_EXECUTE), (Sid::users(), FILE_READ_EXECUTE)];
    system()?.make_guarded(&path[2..], &Sid::system(), &all).map(drop)
}
/// Öffnet einen vollständigen Pfad wie `C:\Ordner\Datei`, siehe `Volume::open`.
pub fn open_as(path: &[u16], who: Option<&Token>, request: &Request) -> Result<(File, u32, u64), Status> {
    open_traced(path, who, request, None)
}
/// Dasselbe für ein Programm, das zu einer Installation gehört
pub fn open_traced(path: &[u16], who: Option<&Token>, request: &Request, trace: Option<Link>) -> Result<(File, u32, u64), Status> {
    if who.is_some() {
        shield::prepare();
    }
    let whole = path;
    let (volume, path) = system_path(path)?;
    let opened = volume.open(path, who, request);
    if who.is_some() && matches!(opened, Err(Status::ACCESS_DENIED)) {
        shield::refused(whole);
    }
    let (mut file, granted, action) = opened?;
    if request.options & FILE_DELETE_ON_CLOSE != 0 {
        shield::deleting(&file);
    }
    file.trace = trace;
    if let Some(trace) = &file.trace {
        if action == FILE_CREATED {
            trace.created(&file);
        }
        if request.options & FILE_DELETE_ON_CLOSE != 0 {
            trace.deleting(&file, true)?;
        }
    }
    // Hier und nicht erst beim Aufrufer, sonst bliebe hinter kürzerem Inhalt der alte stehen.
    if action == FILE_OVERWRITTEN {
        file.set_size(0)?;
    }
    Ok((file, granted, action))
}
fn system_path(path: &[u16]) -> Result<(Arc<Volume>, &[u16]), Status> {
    match path {
        [letter, colon, rest @ ..] if *colon == b':'.into() => {
            let letter = u8::try_from(*letter).map_err(|_| Status::OBJECT_PATH_NOT_FOUND)?;
            Ok((drive(letter)?, rest))
        }
        _ => Err(Status::OBJECT_PATH_SYNTAX_BAD),
    }
}

/// Öffnet eine vorhandene Datei für den Kernel.
pub fn open(path: &[u16]) -> Result<File, Status> {
    Ok(open_as(path, None, &Request::reading())?.0)
}

/// Verschiebt auf einen vollständigen Pfad mit Laufwerk.
pub fn rename(file: &File, path: &[u16], replace: bool, who: &Token) -> Result<(), Status> {
    shield::prepare();
    let whole = path;
    let (volume, path) = system_path(path)?;
    if !Arc::ptr_eq(&volume, &file.volume) {
        return Err(Status::NOT_SAME_DEVICE);
    }
    if shield::is_watching() {
        let target = if replace { volume.open(path, None, &Request::reading()).ok().map(|opened| opened.0).filter(|target| !target.is_same(file)) } else { None };
        shield::renaming(file, &String::from_utf16_lossy(whole), target.as_ref());
    }
    let Some(trace) = &file.trace else { return file.rename(path, replace, Some(who)) };
    // Was am Ziel liegt, wird gleich ersetzt. Danach muss es wieder zu sein.
    let target = if replace { volume.open(path, None, &Request::reading()).ok().map(|opened| opened.0) } else { None };
    if let Some(target) = target.filter(|target| !target.is_same(file) && !target.is_directory()) {
        trace.replacing(&target)?;
    }
    let old = file.path();
    file.rename(path, replace, Some(who))?;
    trace.renamed(&old, file);
    Ok(())
}
