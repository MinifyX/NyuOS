// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein offener Ordner oder der Papierkorb: Inhalt, Reihenfolge, Auswahl, Verlauf. Gelesen wird in einem eigenen Thread,
//! damit ein großer oder langsamer Ordner nie das Fenster aufhält.
use crate::{art::Kind, disk, net, start, view};
use alloc::{boxed::Box, collections::BTreeSet, format, string::String, vec::Vec};
use core::cmp::Ordering;
use ordner::{exif, group, link::{self, is_link, Link}, names::*, tags::{Query, Tag, Tags}, work::{leftovers, Thrown}, Path};

/// Ein Ordner ist gelesen (`Listing`).
pub const LISTED: u32 = 0x8002;
/// So oft liest ein Ordner auf einem anderen Rechner neu, solange er vorn ist.
pub const FAR_EVERY: u64 = 15_000;

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// Laufwerke, zuletzt Benutztes und Favoriten
    Start,
    /// Verbundene Laufwerke und Geräte im Netz
    Network,
    Folder(Path),
    Bin,
    /// Alles mit diesen Tags, egal in welchem Ordner: `#rechnung router`
    Tagged(String),
}
impl Place {
    pub fn title(&self) -> String {
        match self {
            Place::Start => "Start".into(),
            Place::Bin => "Papierkorb".into(),
            Place::Network => "Netzwerk".into(),
            Place::Folder(path) if path.len() <= 3 && path.get(1) == Some(&58) => if disk::is_far(path) { disk::title(path) } else { format!("Laufwerk {}", text(&path[..2])) },
            Place::Folder(path) => text(name(path)),
            Place::Tagged(query) => ordner::tags::title(query),
        }
    }
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Place::Folder(path) => Some(path),
            Place::Start | Place::Network | Place::Bin | Place::Tagged(_) => None,
        }
    }
    /// Ein Rechner im Netz. Darin liegen nur seine Freigaben.
    pub fn is_server(&self) -> bool {
        self.folder().is_some_and(|path| net::is_server(path))
    }
    pub fn same(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::Folder(a), Place::Folder(b)) => same(a, b),
            (a, b) => a == b,
        }
    }
}
/// Was nur ein Eintrag der Startseite oder aus dem Netz hat
#[derive(Clone, PartialEq, Debug)]
pub enum Extra {
    None,
    /// Ganzer und freier Platz
    Drive { all: u64, free: u64 },
    /// Wo die Datei liegt, zum Lesen
    Listed(String),
    /// Verbundenes Netzlaufwerk: ganzer und freier Platz, soweit bekannt, `SHARE_…` und die Freigabe
    Share { space: Option<(u64, u64)>, state: u32, remote: String },
    /// Rechner im Netz. Ohne `state` ist der Benutzer dort nicht angemeldet.
    Device { user: String, state: Option<u32>, sealed: bool },
    /// Freigabe, die ein Rechner anbietet
    Offer,
}
#[derive(Clone)]
pub struct Entry {
    pub name: Path,
    /// Wo es liegt
    pub path: Path,
    /// Im Papierkorb: woher es kam
    pub from: Option<Path>,
    pub folder: bool,
    pub hidden: bool,
    pub size: u64,
    /// Geändert, im Papierkorb gelöscht
    pub time: u64,
    /// Erstellt, aufgenommen, zuletzt geöffnet, 0 = unbekannt
    pub more: [u64; 3],
    pub attributes: u32,
    pub kind: Kind,
    pub selected: bool,
    /// Wohin eine Verknüpfung zeigt
    pub link: Option<Link>,
    pub labels: Vec<Tag>,
    pub extra: Extra,
}
impl Entry {
    /// Der Papierkorb auf dem Schreibtisch. Er ist keine Datei.
    pub fn is_bin(&self) -> bool {
        matches!(self.kind, Kind::Bin | Kind::FullBin)
    }
    /// Ein Laufwerk auf der Startseite
    pub fn is_drive(&self) -> bool {
        matches!(self.extra, Extra::Drive { .. })
    }
    pub fn is_net(&self) -> bool {
        matches!(self.extra, Extra::Share { .. } | Extra::Device { .. } | Extra::Offer)
    }
    /// So steht es da. Die Endung einer Verknüpfung zeigt auch Windows nie.
    pub fn title(&self) -> String {
        text(if is_link(&self.name) && !self.folder { &self.name[..self.name.len() - 4] } else { &self.name })
    }
    pub fn thrown(&self) -> Option<Thrown> {
        Some(Thrown { now: self.path.clone(), from: self.from.clone()? })
    }
    pub fn time_of(&self, sort: Sort) -> u64 {
        match sort {
            Sort::Created => self.more[0],
            Sort::Taken => self.more[1],
            Sort::Opened => self.more[2],
            _ => self.time,
        }
    }
    /// Schreibgeschützt, versteckt, System, Archiv, komprimiert, verschlüsselt, mit denselben Buchstaben wie bei Windows
    pub fn marks(&self) -> String {
        [(1, 'R'), (2, 'H'), (4, 'S'), (0x20, 'A'), (0x400, 'L'), (0x800, 'C'), (0x4000, 'E')].iter().filter(|one| self.attributes & one.0 != 0).map(|one| one.1).collect()
    }
    /// Wo es liegt, zum Lesen
    pub fn origin(&self) -> &str {
        if let Extra::Listed(origin) = &self.extra { origin } else { "" }
    }
    /// Endung ohne Punkt
    pub fn ending(&self) -> &[u16] {
        self.name.get(ending(&self.name, self.folder) + 1..).unwrap_or(&[])
    }
}
/// Wonach sortiert und gruppiert wird, und welche Spalten es gibt. Die Stelle in `SORTS` steht so auch in der Registry.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    Name,
    Time,
    Kind,
    Size,
    Created,
    Taken,
    Opened,
    Ending,
    Marks,
    Tags,
    /// In welchem Ordner es liegt, nur bei Treffern aus allen Ordnern
    Folder,
}
pub const SORTS: [(Sort, &str); 11] = [(Sort::Name, "Name"), (Sort::Time, "Geändert"), (Sort::Kind, "Art"), (Sort::Size, "Größe"), (Sort::Created, "Erstellt"),
    (Sort::Taken, "Aufnahmedatum"), (Sort::Opened, "Zuletzt geöffnet"), (Sort::Ending, "Endung"), (Sort::Marks, "Merkmale"), (Sort::Tags, "Tags"), (Sort::Folder, "Ordner")];
/// So viele davon stehen direkt im Menü, der Rest unter „Weitere Spalten“.
pub const USUAL: usize = 6;
impl Sort {
    pub fn number(self) -> u32 {
        SORTS.iter().position(|one| one.0 == self).unwrap_or(0) as u32
    }
    pub fn is_time(self) -> bool {
        matches!(self, Sort::Time | Sort::Created | Sort::Taken | Sort::Opened)
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    List,
    Small,
    Medium,
    Large,
}
pub const LOOKS: [(Look, &str); 4] = [(Look::List, "Liste"), (Look::Small, "Kleine Kacheln"), (Look::Medium, "Mittlere Kacheln"), (Look::Large, "Große Kacheln")];

/// Wie ein Ordner aussieht. Jeder merkt es sich.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub look: Look,
    pub sort: Sort,
    pub down: bool,
    pub group: Option<Sort>,
    /// Ein Bit je Eintrag in `SORTS`. Tags und Ordner stehen von selbst da, wenn es etwas zu zeigen gibt. Dort heißt das Bit „ausgeblendet“.
    pub columns: u32,
}
impl View {
    pub const fn new(look: Look, sort: Sort, down: bool) -> Self {
        View { look, sort, down, group: None, columns: 0xf }
    }
    pub fn pack(&self) -> u32 {
        let look = LOOKS.iter().position(|one| one.0 == self.look).unwrap_or(0) as u32;
        look | self.sort.number() << 4 | u32::from(self.down) << 8 | self.group.map_or(0, |group| group.number() + 1) << 12 | self.columns << 16
    }
    pub fn unpack(value: u32) -> Self {
        let sort = |at: u32| SORTS.get(at as usize).map(|one| one.0);
        // Früher standen die Spalten nicht dabei. Der Name ist immer eine.
        let columns = if value >> 16 == 0 { 0xf } else { value >> 16 & ((1 << SORTS.len()) - 1) | 1 };
        View { look: LOOKS.get((value & 0xf) as usize).map_or(Look::List, |one| one.0), sort: sort(value >> 4 & 0xf).unwrap_or(Sort::Name), down: value & 0x100 != 0,
            group: (value >> 12 & 0xf).checked_sub(1).and_then(sort), columns }
    }
    pub fn has(&self, sort: Sort) -> bool {
        (self.columns & 1 << sort.number() != 0) != matches!(sort, Sort::Tags | Sort::Folder)
    }
    fn needs(&self, sort: Sort) -> bool {
        self.has(sort) || self.sort == sort || self.group == Some(sort)
    }
}
/// Einträge mit gemeinsamer Überschrift. Von einer zugeklappten ist keiner in `shown`.
pub struct Group {
    pub title: String,
    pub count: usize,
    /// Stelle des ersten in `shown`
    pub start: usize,
    pub closed: bool,
}
pub struct Listing {
    pub pane: u32,
    pub generation: u32,
    pub result: Result<Vec<Entry>, u32>,
}
pub struct Pane {
    pub id: u32,
    pub place: Place,
    pub generation: u32,
    pub loading: bool,
    pub error: Option<u32>,
    pub entries: Vec<Entry>,
    /// Was zu sehen ist, in dieser Reihenfolge
    pub shown: Vec<u32>,
    /// Stelle in `shown`, die die Tasten bewegen, und von wo aus mit Umschalt ausgewählt wird
    pub cursor: usize,
    pub anchor: usize,
    pub scroll: i32,
    pub view: View,
    pub groups: Vec<Group>,
    /// Überschriften der zugeklappten
    pub closed: BTreeSet<String>,
    pub filter: String,
    /// Auf der Startseite: Favoriten statt zuletzt Benutztem
    pub favorites: bool,
    /// Ist „Zuletzt benutzt“ an? Sonst stehen dort immer die Favoriten.
    pub recent: bool,
    /// Wann zuletzt gelesen wurde, siehe `start::EVERY`
    pub read: u64,
    pub back: Vec<(Place, i32)>,
    pub forward: Vec<(Place, i32)>,
    /// Nach dem Lesen auswählen und zeigen
    pub want: Vec<Path>,
    pub show: bool,
    pub watch: u64,
    /// Liegt der Ordner auf einem anderen Rechner?
    pub far: bool,
    /// Der Schreibtisch zeigt auch den für alle Benutzer und den Papierkorb, geachtet wird dann auf alle drei.
    pub desk: bool,
    /// Trägt hier etwas einen Tag? Sonst gibt es keine Spalte dafür.
    pub labelled: bool,
    more: Vec<u64>,
}
impl Pane {
    pub fn new(place: Place) -> Self {
        static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);
        Pane { id: NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed), place, generation: 0, loading: false, error: None, entries: Vec::new(), shown: Vec::new(),
            cursor: 0, anchor: 0, scroll: 0, view: View::new(Look::List, Sort::Name, false), groups: Vec::new(), closed: BTreeSet::new(), filter: String::new(), favorites: false, recent: true, read: 0, back: Vec::new(), forward: Vec::new(),
            want: Vec::new(), show: false, watch: u64::MAX, far: false, desk: false, labelled: false, more: Vec::new() }
    }
    pub fn shows_favorites(&self) -> bool {
        self.favorites || !self.recent
    }
    /// Liest neu. Was da ist, bleibt bis dahin stehen.
    pub fn load(&mut self, window: u64) {
        self.generation += 1;
        self.loading = true;
        self.read = unsafe { client::kernel32::GetTickCount64() };
        if self.place == Place::Start {
            self.recent = start::keeps_recent();
        }
        let (pane, generation, place, desk, photos, favorites) = (self.id, self.generation, self.place.clone(), self.desk, self.view.needs(Sort::Taken), self.shows_favorites());
        disk::spawn(Box::new(move || {
            let listing = Box::into_raw(Box::new(Listing { pane, generation, result: if desk { list_desk(&place) } else if place == Place::Start { Ok(start::list(favorites)) } else if place == Place::Network { Ok(net::list(window)) } else if let Place::Tagged(query) = &place { start::tagged(query) } else { list(&place, photos) } }));
            unsafe {
                if gui::PostMessageW(window, LISTED, 0, listing as i64) == 0 {
                    drop(Box::from_raw(listing));
                }
            }
        }));
    }
    pub fn watch(&mut self) {
        self.unwatch();
        self.far = self.place.folder().is_some_and(|path| disk::is_far(path));
        let path = match &self.place {
            Place::Folder(_) if self.far => None, // Der Kernel erfährt nicht, was dort geschieht.
            Place::Folder(path) => Some(path.clone()),
            Place::Bin => unsafe { papierkorb::folders() }.into_iter().next(),
            Place::Start | Place::Network | Place::Tagged(_) => None,
        };
        if let Some(path) = path {
            // Namen, Ordner, Merkmale, Größe und Änderungszeit
            self.watch = unsafe { disk::FindFirstChangeNotificationW(papierkorb::ended(&path).as_ptr(), 0, 0x1f) };
        }
        // Der Papierkorb ist auf jedem Laufwerk ein eigener Ordner.
        let bins = if self.desk || matches!(self.place, Place::Bin) { unsafe { papierkorb::folders() } } else { Vec::new() };
        if self.desk || bins.len() > 1 {
            let common = if self.desk { crate::shell::special(COMMON) } else { None };
            self.more = common.into_iter().chain(bins.into_iter().skip(usize::from(!self.desk)))
                .map(|path| unsafe { disk::FindFirstChangeNotificationW(papierkorb::ended(&path).as_ptr(), 0, 0x1f) }).filter(|&watch| watch != u64::MAX).collect();
        }
    }
    pub fn unwatch(&mut self) {
        if self.watch != u64::MAX {
            unsafe { disk::FindCloseChangeNotification(self.watch) };
            self.watch = u64::MAX;
        }
        self.more.drain(..).for_each(|watch| _ = unsafe { disk::FindCloseChangeNotification(watch) });
    }
    pub fn watches(&self) -> impl Iterator<Item = u64> + '_ {
        [self.watch].into_iter().filter(|&watch| watch != u64::MAX).chain(self.more.iter().copied())
    }
    /// Hat sich seit dem letzten Mal etwas getan?
    pub fn changed(&mut self) -> bool {
        if self.loading {
            return false;
        }
        let fired: Vec<u64> = self.watches().filter(|&watch| unsafe { disk::WaitForSingleObject(watch, 0) } == 0).collect();
        fired.iter().for_each(|&watch| _ = unsafe { disk::FindNextChangeNotification(watch) });
        !fired.is_empty()
    }
    pub fn take(&mut self, listing: Listing, hidden: bool, tags: &Tags) {
        if listing.generation != self.generation {
            return; // Inzwischen ist etwas anderes gefragt.
        }
        self.loading = false;
        // Auf der Startseite können zwei aus verschiedenen Ordnern gleich heißen, bei Tags auch.
        let start = matches!(self.place, Place::Start | Place::Network | Place::Tagged(_));
        let key = |entry: &Entry| if start { entry.path.clone() } else { entry.name.clone() };
        let chosen: BTreeSet<Path> = if self.want.is_empty() { self.selected().map(key).collect() } else {
            core::mem::take(&mut self.want).iter().map(|path| if start { path.clone() } else { name(path).to_vec() }).collect()
        };
        let cursor = self.at(self.cursor).map(key);
        match listing.result {
            Ok(all) => (self.entries, self.error) = (all, None),
            Err(error) => (self.entries, self.error) = (Vec::new(), Some(error)),
        }
        for entry in &mut self.entries {
            entry.selected = chosen.contains(&key(entry));
        }
        self.label(tags);
        self.arrange(hidden);
        let first = self.shown.iter().position(|&at| self.entries[at as usize].selected);
        let old = cursor.and_then(|name| self.shown.iter().position(|&at| key(&self.entries[at as usize]) == name));
        self.cursor = if self.show { first.or(old) } else { old.or(first) }.unwrap_or(self.cursor.min(self.shown.len().saturating_sub(1)));
        self.anchor = self.cursor;
    }
    /// Sortiert und lässt weg, was nicht zur Suche passt.
    pub fn arrange(&mut self, hidden: bool) {
        let wanted = folded(&units(self.filter.trim()));
        let entries = &self.entries;
        // Mit `#` geht es um Tags, ohne findet es beides.
        let query = Query::read(&self.filter);
        let holds = |name: &[u16]| folded(name).windows(wanted.len()).any(|part| part == wanted);
        let found = |entry: &Entry| match &query {
            Some(query) => query.passes(&text(&entry.name), entry.labels.iter().map(|tag| tag.name.as_str())),
            None => wanted.is_empty() || wanted == ['#'] || holds(&entry.name) || entry.labels.iter().any(|tag| holds(&units(&tag.name))),
        };
        let fits = |entry: &Entry| (hidden || !entry.hidden) && found(entry);
        let mut shown: Vec<u32> = (0..entries.len() as u32).filter(|&at| fits(&entries[at as usize])).collect();
        let View { sort, down, group, .. } = self.view;
        let now = view::day(disk::now()).unwrap_or_default();
        let kin: Vec<(usize, String)> = if group.is_some() { entries.iter().map(|entry| kin(entry, group, now)).collect() } else { Vec::new() };
        // Die Startseite hat ihre eigene Reihenfolge.
        if self.place == Place::Start {
            shown.sort_by_key(|&at| !entries[at as usize].is_drive());
            return self.settle(shown);
        }
        if self.place == Place::Network {
            shown.sort_by_key(|&at| !matches!(entries[at as usize].extra, Extra::Share { .. }));
            return self.settle(shown);
        }
        // Ordner stehen immer oben, bei Gleichstand entscheidet der Name.
        shown.sort_by(|&a, &b| {
            let group = match (kin.get(a as usize), kin.get(b as usize)) {
                (Some(a), Some(b)) => a.0.cmp(&b.0).then_with(|| order(&units(&a.1), &units(&b.1))),
                _ => Ordering::Equal,
            };
            let (a, b) = (&entries[a as usize], &entries[b as usize]);
            let by = match sort {
                Sort::Name => Ordering::Equal,
                Sort::Time => a.time.cmp(&b.time),
                Sort::Kind | Sort::Ending => order(a.ending(), b.ending()),
                Sort::Size => a.size.cmp(&b.size),
                Sort::Created | Sort::Taken | Sort::Opened => a.time_of(sort).cmp(&b.time_of(sort)),
                Sort::Marks => a.marks().cmp(&b.marks()),
                // Ohne Tag kommt es zuletzt.
                Sort::Tags => match (a.labels.first(), b.labels.first()) {
                    (Some(a), Some(b)) => order(&units(&a.name), &units(&b.name)),
                    (a, b) => b.is_some().cmp(&a.is_some()),
                },
                Sort::Folder => order(&units(a.origin()), &units(b.origin())),
            };
            let by = by.then_with(|| order(&a.name, &b.name));
            group.then(b.is_bin().cmp(&a.is_bin())).then(b.folder.cmp(&a.folder)).then(if down { by.reverse() } else { by })
        });
        self.groups.clear();
        if !kin.is_empty() {
            let all = core::mem::take(&mut shown);
            for some in all.chunk_by(|&a, &b| kin[a as usize].1 == kin[b as usize].1) {
                let title = kin[some[0] as usize].1.clone();
                let closed = self.closed.contains(&title);
                self.groups.push(Group { count: some.len(), start: shown.len(), closed, title });
                if !closed {
                    shown.extend(some);
                }
            }
        }
        self.settle(shown);
    }
    fn settle(&mut self, shown: Vec<u32>) {
        self.shown = shown;
        // Was nicht zu sehen ist, darf auch nicht mit gelöscht werden.
        let mut visible = alloc::vec![false; self.entries.len()];
        self.shown.iter().for_each(|&at| visible[at as usize] = true);
        self.entries.iter_mut().zip(visible).for_each(|(entry, visible)| entry.selected &= visible);
        self.cursor = self.cursor.min(self.shown.len().saturating_sub(1));
        self.anchor = self.anchor.min(self.cursor);
    }
    pub fn at(&self, at: usize) -> Option<&Entry> {
        self.entries.get(*self.shown.get(at)? as usize)
    }
    pub fn selected(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|&at| &self.entries[at as usize]).filter(|entry| entry.selected)
    }
    pub fn paths(&self) -> Vec<Path> {
        self.selected().filter(|entry| !entry.is_bin()).map(|entry| entry.path.clone()).collect()
    }
    /// Worum es im Rechtsklick geht: die Auswahl, sonst der Ordner selbst
    pub fn meant(&self) -> Vec<Path> {
        let paths = self.paths();
        if paths.is_empty() { self.place.folder().cloned().into_iter().collect() } else { paths }
    }
    /// Der eine ausgewählte Eintrag
    pub fn only(&self) -> Option<&Entry> {
        let mut all = self.selected();
        all.next().filter(|_| all.next().is_none())
    }
    pub fn select(&mut self, work: impl Fn(usize, bool) -> bool) {
        for (at, &entry) in self.shown.iter().enumerate() {
            let entry = &mut self.entries[entry as usize];
            entry.selected = work(at, entry.selected);
        }
    }
    /// Klick oder Taste auf eine Stelle. `add` = Strg, `range` = Umschalt
    pub fn choose(&mut self, at: usize, add: bool, range: bool) {
        if at >= self.shown.len() {
            return;
        }
        if range {
            let (first, last) = (self.anchor.min(at), self.anchor.max(at));
            self.select(|at, old| (first..=last).contains(&at) || add && old);
        } else {
            self.select(|one, old| if add { old ^ (one == at) } else { one == at });
            self.anchor = at;
        }
        self.cursor = at;
    }
}
/// Zu welcher Gruppe es gehört: ihre Stelle und ihr Name
fn kin(entry: &Entry, by: Option<Sort>, now: group::Day) -> (usize, String) {
    let named = |all: &[&str], at: usize| (at, String::from(all[at]));
    match by {
        None => (0, String::new()),
        Some(Sort::Name) => named(&group::LETTERS, group::letter(&entry.name)),
        Some(Sort::Size) if entry.folder => (group::SIZES.len(), "Ordner".into()),
        Some(Sort::Size) => named(&group::SIZES, group::size(entry.size)),
        Some(Sort::Kind) if entry.folder => (0, "Ordner".into()),
        Some(Sort::Kind) => (1, entry.kind.text(&entry.name)),
        Some(Sort::Ending) => Some(text(entry.ending()).to_lowercase()).filter(|ending| !ending.is_empty()).map_or((1, "Ohne Endung".into()), |ending| (0, ending)),
        Some(Sort::Marks) => Some(entry.marks()).filter(|marks| !marks.is_empty()).map_or((1, "Ohne Merkmale".into()), |marks| (0, marks)),
        Some(Sort::Tags) => entry.labels.first().map_or((1, "Ohne Tags".into()), |tag| (0, tag.name.clone())),
        Some(Sort::Folder) => (0, entry.origin().into()),
        Some(time) => named(&group::AGES, group::age(view::day(entry.time_of(time)), now)),
    }
}
/// Ordner mit dem Schreibtisch für alle Benutzer
const COMMON: i32 = 0x19;
/// Eine Verknüpfung sieht aus wie ihr Ziel.
pub fn resolve(entry: &mut Entry) {
    let Some(mut found) = disk::load(&entry.path, link::MOST).and_then(|data| link::read(&data, &entry.path)) else { return };
    found.target = disk::expanded(&found.target);
    // Nur ansehen darf kein anderer Rechner auslösen: Was im Netz liegt, wird erst beim Öffnen gefragt.
    let remote = |path: &[u16]| path.starts_with(&[92, 92]);
    found.icon = found.icon.filter(|icon| !remote(&disk::expanded(&icon.0)));
    let attributes = if remote(&found.target) { u32::MAX } else { unsafe { client::kernel32::GetFileAttributesW(papierkorb::ended(&found.target).as_ptr()) } };
    entry.kind = Kind::of(name(&found.target), attributes != u32::MAX && attributes & disk::FOLDER != 0);
    entry.link = Some(found);
}
/// Eigener Schreibtisch, der für alle und der Papierkorb
fn list_desk(place: &Place) -> Result<Vec<Entry>, u32> {
    let mut all = list(place, false)?;
    if let Some(Ok(common)) = crate::shell::special(COMMON).map(|path| list(&Place::Folder(path), false)) {
        all.extend(common);
    }
    let kind = if unsafe { papierkorb::is_empty() } { Kind::Bin } else { Kind::FullBin };
    // Einen Pfad mit Doppelpunkt vorn kann keine Datei haben.
    all.push(Entry { name: units("Papierkorb"), path: units(":Papierkorb"), from: None, folder: true, hidden: false, size: 0, time: 0, more: [0; 3], attributes: 0, kind, selected: false, labels: Vec::new(), link: None, extra: Extra::None });
    Ok(all)
}
/// `photos`: auch nachsehen, wann Fotos aufgenommen wurden. Dafür geht jede Datei einmal auf.
fn list(place: &Place, photos: bool) -> Result<Vec<Entry>, u32> {
    let Place::Folder(path) = place else {
        return Ok(unsafe { papierkorb::items() }.into_iter().map(|item| {
            let name = name(&item.from).to_vec();
            Entry { kind: Kind::of(&name, item.folder), name, path: item.now, from: Some(item.from), folder: item.folder, hidden: false, size: item.size, time: item.when, more: [0; 3], attributes: 0, selected: false, labels: Vec::new(), link: None, extra: Extra::None }
        }).collect());
    };
    if net::is_server(path) {
        return net::folders(path);
    }
    let found = disk::read(path)?;
    let mut all: Vec<Entry> = Vec::with_capacity(found.len());
    all.extend(found.iter().map(|one| {
        let (name, folder) = (one.name().to_vec(), one.is_folder());
        let time = |at: usize| u64::from(one.times[at + 1]) << 32 | u64::from(one.times[at]);
        Entry { kind: Kind::of(&name, folder), path: join(path, &name), from: None, folder, hidden: one.attributes & disk::HIDDEN != 0,
            size: if folder { 0 } else { papierkorb::size_of(one) }, time: time(4), more: [time(0), 0, time(2)], attributes: one.attributes, selected: false, labels: Vec::new(), link: None, extra: Extra::None, name }
    }));
    all.iter_mut().filter(|entry| !entry.folder && is_link(&entry.name)).for_each(resolve);
    if photos {
        for entry in all.iter_mut().filter(|entry| entry.kind == Kind::Picture && entry.link.is_none()) {
            entry.more[1] = disk::load(&entry.path, exif::MOST).and_then(|data| exif::taken(&data)).map_or(0, view::time);
        }
    }
    // Halbe Kopien gehören nicht zum Inhalt. Sie verschwinden, sobald sie fertig sind.
    let partial = leftovers(&all.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>());
    let (now, day) = (disk::now(), 24 * 3600 * 10_000_000);
    let old: Vec<Path> = found.iter().filter(|one| partial.iter().any(|name| name == one.name()))
        .filter(|one| (u64::from(one.times[1]) << 32 | u64::from(one.times[0])) + day < now).map(|one| join(path, one.name())).collect();
    all.iter_mut().filter(|entry| partial.contains(&entry.name)).for_each(|entry| entry.hidden = true);
    // Nach einem Tag wird daraus nichts mehr. In den Papierkorb statt weg, falls sie doch jemand braucht.
    for path in old {
        if unsafe { papierkorb::throw(&path) }.is_ok() {
            all.retain(|entry| entry.path != path);
        }
    }
    Ok(all)
}
