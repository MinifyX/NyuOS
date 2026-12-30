// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Netzwerk“: Zustand des Netzes und die Programme, über die die Firewall etwas weiß. Entschieden wird im Kernel, hier stehen
//! nur Wünsche. Mehr zu erlauben oder die Art des Netzes zu ändern, bestätigt der Benutzer auf einer Karte des Kernels.
use crate::{disk, face, guard, load, look::{way, ROW}, names::{cleaned, file_name, is_setup, pick}, taskbar::line, traffic, *};
use client::ntdll::*;
use grafik::{sign, NORMAL};
use nt::{net::*, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetFileAttributesExW(name: *const u16, level: u32, found: *mut [u32; 9]) -> i32;
}
#[bridge::import]
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, zero: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, zero: u32, size: u32, data: *mut u8) -> i32;
    fn VerQueryValueW(data: *const u8, name: *const u16, value: *mut *const u16, length: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    pub fn PrivateExtractIconsW(file: *const u16, index: i32, width: i32, height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, flags: u32) -> u32;
    pub fn DestroyIcon(icon: u64) -> i32;
    pub fn DrawIconEx(dc: u64, x: i32, y: i32, icon: u64, width: i32, height: i32, step: u32, brush: u64, flags: u32) -> i32;
}
#[derive(PartialEq)]
pub struct Rule {
    pub path: String,
    /// In diesen Netzen erlaubt, 0 = nirgends
    pub nets: u8,
    /// Verbindungen von anderen Geräten statt Verbindungen nach außen
    pub incoming: bool,
    /// Gilt nur für eine Datei mit diesem Inhalt
    hash: String,
    /// Wer sie bei der Antwort unterschrieben hatte, und das Programm, das sie gestartet hat. Leer: nicht bekannt
    maker: String,
    from: String,
}
struct Wish {
    window: u64,
    path: Vec<u16>,
    actions: Vec<u32>,
}

const PRIVATE: u8 = (RULE_PRIVATE >> RULE_NETS) as u8;
const DOMAIN: u8 = (RULE_DOMAIN >> RULE_NETS) as u8;
const PUBLIC: u8 = (RULE_PUBLIC >> RULE_NETS) as u8;
const EVERYWHERE: u8 = PRIVATE | DOMAIN | PUBLIC;
const NETS: [(u8, &str); 3] = [(PRIVATE, "Privat"), (DOMAIN, "Domäne"), (PUBLIC, "Öffentlich")];

/// Wie der PC gerade am Netz hängt
#[derive(Clone, Default, PartialEq)]
pub struct State {
    word: &'static str,
    about: String,
    /// Es dauert noch.
    pub waits: bool,
    /// Lässt er sich trennen (`true`) oder verbinden?
    line: Option<bool>,
    /// Die Art des Netzes, 0 = noch nicht erkannt
    kind: u8,
    name: String,
    guard: guard::State,
}
fn state() -> State {
    let mut info = NetworkInfo::default();
    unsafe { NyuQueryNetwork(&mut info) };
    let name = info.name.as_flattened();
    let name = String::from_utf8_lossy(&name[..name.iter().position(|&byte| byte == 0).unwrap_or(name.len())]).into_owned();
    let known = State { line: Some(info.line != 0), kind: info.kind as u8, name, guard: guard::State::from(&info), ..State::default() };
    match info {
        NetworkInfo { card: 0, .. } => State { word: "Nicht verbunden", about: "Keine Netzwerkkarte gefunden".into(), ..State::default() },
        NetworkInfo { line: 0, .. } => State { about: "Getrennt, bis du ihn wieder verbindest oder neu startest".into(), ..known },
        NetworkInfo { ip: 0, .. } => State { about: "Wartet auf eine Adresse vom Router".into(), waits: true, line: None, ..known },
        NetworkInfo { ip, .. } => {
            let [a, b, c, d] = ip.to_be_bytes();
            State { about: format!("Verbunden, Adresse {a}.{b}.{c}.{d}"), ..known }
        }
    }
}
/// Eine Zeile je Regel: `ja`, `nein` oder `ja:` mit den Netzen, Prüfsumme, Pfad, danach vielleicht Hersteller und Herkunft hinter Tabulatoren. Zuletzt steht, was zuletzt gebraucht wurde.
pub fn rules() -> Vec<Rule> {
    let (mut buffer, mut needed) = (vec![0u8; 4096], 0);
    // Zwischen zwei Versuchen kann eine Regel dazukommen.
    for _ in 0..4 {
        match unsafe { NyuQueryFirewall(buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => {
                let text = core::str::from_utf8(&buffer[..needed as usize]).unwrap_or("");
                return text.lines().skip(1).filter_map(|line| {
                    let mut parts = line.splitn(3, ' ');
                    let (answer, hash, path) = (parts.next()?, parts.next()?, parts.next()?);
                    let mut parts = path.split('\t').map(String::from);
                    let (path, maker, from) = (parts.next()?, parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
                    let bare = answer.trim_start_matches("herein-");
                    let nets = if bare == "ja" { EVERYWHERE } else { bare.strip_prefix("ja:").and_then(|nets| nets.parse().ok()).unwrap_or(0) };
                    Some(Rule { path, nets, incoming: bare != answer, hash: hash.into(), maker, from })
                }).collect();
            }
            Status::BUFFER_TOO_SMALL => buffer.resize(needed as usize + 512, 0),
            _ => break,
        }
    }
    Vec::new()
}
/// Beim Erlauben wartet der Kernel auf den Benutzer, deshalb in einem eigenen Thread. Am Ende kommt `CHANGED`.
unsafe fn change(window: u64, path: &str, actions: Vec<u32>) -> bool {
    disk::thread(work, Wish { window, path: wide(path), actions })
}
unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let mut result = Status::SUCCESS;
    for &action in &wish.actions {
        let status = NyuChangeFirewall(wish.path.as_ptr(), wish.path.len() as u64 - 1, action);
        if status != Status::SUCCESS {
            result = status;
        }
    }
    PostMessageW(wish.window, CHANGED, result.0.into(), 0);
    0
}

/// Der andere Thread weiß etwas über ein Programm (`News`).
pub const KNOWN: u32 = 0x8011;
/// So viele stehen auf der Seite selbst, die übrigen eine Ebene tiefer.
const FEW: usize = 3;
pub const TILE: i32 = 34;
/// Zeile ganz oben auf der Seite
const STATE_ROW: i32 = 60;
/// Hier steht das Ereignisprotokoll.
const CENTER: &str = r"C:\Programme\Admin Center.exe";
/// Tabelle mit den Netzen: Platz für ihre Überschrift, Kopfzeile, Zeile, Spalte und Kästchen
const CAPTION: i32 = 44;
const TABLE_HEAD: i32 = 40;
const TABLE_ROW: i32 = 52;
const COLUMN: i32 = 120;
const TICK: i32 = 20;
/// So viel steht auf der Einzelseite über dem Verkehr.
pub const ABOVE: i32 = 2 * ROW + CAPTION + TABLE_HEAD + 3 * TABLE_ROW + 12 + 32;
/// Was NyuOS selbst mitbringt und ins Netzwerk kann. In diese Ordner schreiben nur Administratoren.
const OURS: [&str; 8] = [r"c:\programme\einstellungen.exe", r"c:\programme\systemmonitor.exe", r"c:\programme\dateien.exe", r"c:\windows\system32\ssh.exe",
    r"c:\windows\system32\scp.exe", r"c:\windows\system32\curl.exe", r"c:\windows\system32\zeitabgleich.exe",
    r"c:\windows\system32\widerruf.exe"];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Ein Programm der Liste
    Open(usize),
    /// Darf es in diesem Netz hinaus, darf jemand herein (`true`)?
    Allow(bool, u8),
    Folder,
    /// Den PC trennen oder verbinden
    Line,
    /// Die Art des Netzes ändern
    Kind,
    /// Mit welcher Adresse sich der PC hier zeigt oder in allen anderen Netzen (`true`), eins von `MAC_AUTO` und so weiter
    Mac(bool, u32),
    /// Bei einem Anzeichen fürs Mithören: sofort trennen, oder im Ereignisprotokoll nachlesen
    Leave,
    Details,
    Forget,
}
/// Ein Programm mit seinen Regeln für beide Richtungen
struct Program {
    path: String,
    out: Option<u8>,
    enter: Option<u8>,
    hashes: Vec<String>,
    /// Siehe `Rule`
    maker: String,
    from: String,
}
/// Wer es gemacht hat
#[derive(Clone, PartialEq)]
pub enum Maker {
    /// Wird noch geprüft.
    Asking,
    Ours,
    Signed(String),
    Unknown,
}
/// Größe und Zeit einer Datei. `None`: Es gibt sie nicht.
type Stamp = Option<[u32; 4]>;
/// Was die Datei selbst sagt, und was davon stimmt
struct Fact {
    path: String,
    stamp: Stamp,
    name: String,
    icon: u64,
    maker: Maker,
    hash: Option<String>,
}
pub enum News {
    Look { path: String, stamp: Stamp, name: String, icon: u64 },
    Maker { path: String, maker: Maker, hash: Option<String> },
    Done,
}
#[derive(Default)]
pub struct Page {
    pub state: State,
    rules: Vec<Rule>,
    programs: Vec<Program>,
    facts: Vec<Fact>,
    /// Aus dem Verlauf, vielleicht ohne Regel
    others: Vec<String>,
    chosen: String,
    /// Von welcher Seite der Benutzer zu diesem Programm kam
    from: Option<usize>,
    looking: bool,
    /// Was in der Zeile „Adapter“ steht
    adapter: String,
    /// Programme, nach denen eine andere Seite fragt
    asked: Vec<String>,
}

/// `ProductName` und `FileDescription`
unsafe fn described(path: &[u16]) -> [Option<String>; 2] {
    let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut()).min(1 << 20);
    let mut data = vec![0u64; size.div_ceil(8) as usize];
    if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
        return [None, None];
    }
    let get = |name: &str| {
        let (mut value, mut length) = (null(), 0);
        (VerQueryValueW(data.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length) != 0).then_some((value, length))
    };
    let Some((languages, 4..)) = get(r"\VarFileInfo\Translation") else { return [None, None] };
    let (language, page) = (languages.read_unaligned(), languages.add(1).read_unaligned());
    ["ProductName", "FileDescription"].map(|name| {
        let (value, units) = get(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"))?;
        cleaned(&String::from_utf16_lossy(core::slice::from_raw_parts(value, units as usize)))
    })
}
unsafe fn stamp(path: &str) -> Stamp {
    let mut found = [0; 9];
    // Merkmale, drei Zeiten, Größe. Ein Ordner ist kein Programm.
    (GetFileAttributesExW(wide(path).as_ptr(), 0, &mut found) != 0 && found[0] & 0x10 == 0).then(|| [found[5], found[6], found[7], found[8]])
}
/// Sieht sich Programme nebenher an: erst alle Namen und Symbole, dann die Unterschriften, denn dafür liest es jede Datei ganz.
unsafe extern "system" fn study(argument: u64) -> u32 {
    let (window, side, paths) = *Box::from_raw(argument as *mut (u64, i32, Vec<String>));
    let tell = |news: News| {
        let news = Box::into_raw(Box::new(news));
        if PostMessageW(window, KNOWN, 0, news as i64) == 0 {
            drop(Box::from_raw(news));
        }
    };
    for path in &paths {
        let (stamp, file, mut icon) = (stamp(path), wide(path), 0);
        let mut name = pick(path, None, None);
        if stamp.is_some() {
            let [product, about] = described(&file);
            name = pick(path, product, about);
            if PrivateExtractIconsW(file.as_ptr(), 0, side, side, &mut icon, null_mut(), 1, 0) != 1 {
                icon = 0;
            }
        }
        tell(News::Look { path: path.clone(), stamp, name, icon: client::sign(icon) });
    }
    for path in paths {
        let (hash, signer) = load::examine(&path).map_or((None, None), |(hash, signer)| (Some(hash.iter().map(|byte| format!("{byte:02x}")).collect()), signer));
        let maker = match signer.as_deref().and_then(cleaned) {
            Some(name) => Maker::Signed(name),
            None if OURS.contains(&&path.to_lowercase()[..]) => Maker::Ours,
            None => Maker::Unknown,
        };
        tell(News::Maker { path, maker, hash });
    }
    tell(News::Done);
    0
}

impl Program {
    /// Alle Regeln galten einem anderen Inhalt.
    fn is_changed(&self, fact: Option<&Fact>) -> bool {
        fact.and_then(|fact| fact.hash.as_ref()).is_some_and(|hash| !self.hashes.contains(hash))
    }
    fn state(&self, fact: Option<&Fact>) -> &'static str {
        match (self.out, self.enter) {
            _ if self.is_changed(fact) => "Wird neu gefragt",
            (None | Some(0), None | Some(0)) => "Blockiert",
            (Some(EVERYWHERE), _) | (None, _) => "Erlaubt",
            _ => "Teils erlaubt",
        }
    }
}
pub fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
impl Page {
    /// Hat sich an der Verbindung etwas geändert?
    pub fn look(&mut self) -> bool {
        let new = state();
        let changed = new != self.state;
        self.state = new;
        changed
    }
    /// Nach dem Öffnen und jeder Änderung. Wer zuletzt dran war, steht oben.
    unsafe fn read(&mut self) {
        self.rules = rules();
        self.programs.clear();
        for rule in self.rules.iter().rev() {
            let at = self.programs.iter().position(|one| one.path.to_lowercase() == rule.path.to_lowercase()).unwrap_or_else(|| {
                self.programs.push(Program { path: rule.path.clone(), out: None, enter: None, hashes: Vec::new(), maker: rule.maker.clone(), from: rule.from.clone() });
                self.programs.len() - 1
            });
            let one = &mut self.programs[at];
            *(if rule.incoming { &mut one.enter } else { &mut one.out }) = Some(rule.nets);
            one.hashes.push(rule.hash.clone());
        }
    }
    pub unsafe fn open(&mut self, window: u64) {
        self.adapter = adapter::about();
        self.look();
        self.read();
        self.study(window, true);
    }
    /// Lässt nachsehen, was über die Programme noch nicht bekannt ist, mit `again` auch, was sich an ihren Dateien geändert hat.
    unsafe fn study(&mut self, window: u64, again: bool) {
        if self.looking {
            return;
        }
        let wanted = |path: &str| self.fact(path).is_none_or(|fact| again && fact.stamp != stamp(path));
        let mut paths: Vec<String> = self.programs.iter().map(|one| &one.path).filter(|path| wanted(path)).cloned().collect();
        for path in self.others.iter().chain(&self.asked).filter(|path| wanted(path)) {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        self.looking = !paths.is_empty() && disk::thread(study, (window, wallpaper::scale().size(TILE), paths));
    }
    /// Auch über diese soll etwas zu lesen sein, siehe `name`, `maker` und `tile`.
    pub unsafe fn look_at(&mut self, window: u64, paths: &[String]) {
        self.asked = paths.into();
        self.study(window, true);
    }
    pub fn is_old(&self) -> bool {
        rules() != self.rules
    }
    /// Auch von diesen Programmen will jemand Namen und Symbol wissen.
    pub unsafe fn also(&mut self, window: u64, paths: Vec<String>) {
        self.others = paths;
        self.study(window, false);
    }
    pub fn choose(&mut self, path: String, from: usize) {
        (self.chosen, self.from) = (path, Some(from));
    }
    pub fn chosen(&self) -> &str {
        &self.chosen
    }
    pub fn name(&self, path: &str) -> String {
        self.fact(path).map_or_else(|| pick(path, None, None), |fact| fact.name.clone())
    }
    /// Was heute für ein Programm gilt, falls es eine Regel gibt
    pub fn state_of(&self, path: &str) -> Option<&'static str> {
        self.programs.iter().find(|one| one.path == path).map(|one| one.state(self.fact(path)))
    }
    fn fact(&self, path: &str) -> Option<&Fact> {
        self.facts.iter().find(|fact| fact.path == path)
    }
    fn program(&self) -> Option<&Program> {
        self.programs.iter().find(|one| one.path == self.chosen)
    }
    pub fn has_chosen(&self) -> bool {
        self.program().is_some()
    }
    pub fn from(&self) -> usize {
        self.from.unwrap_or(NETWORK)
    }
    pub fn title(&self) -> &str {
        self.fact(&self.chosen).map_or(file_name(&self.chosen), |fact| &fact.name)
    }
    /// Die Zeile, aus der die Einzelseite kam
    pub fn opened(&self, page: usize) -> Action {
        self.programs.iter().position(|one| one.path == self.chosen).map_or(Action::Page(page), |at| Action::Network(Do::Open(at)))
    }
    /// So viele stehen auf dieser Seite.
    fn shown(&self, page: usize) -> usize {
        if page == NETWORK { self.programs.len().min(FEW) } else { self.programs.len() }
    }
    fn row(&self, page: usize, at: usize, client: &Rect, scroll: i32) -> Rect {
        whole(client, HEAD - scroll + if page == NETWORK { self.state.guard.bottom(client, self.lines(client, 0)[3].bottom) - HEAD + 60 } else { 0 } + ROW * at as i32, ROW)
    }
    /// Oben auf der Seite „Netzwerk“: Verbindung, Art des Netzes, sobald sie feststeht, Firewall und Adapter
    fn lines(&self, client: &Rect, scroll: i32) -> [Rect; 4] {
        let first = whole(client, HEAD - scroll, STATE_ROW);
        let second = Rect { top: first.bottom, bottom: first.bottom + if self.state.kind == 0 { 0 } else { STATE_ROW }, ..first };
        let third = Rect { top: second.bottom, bottom: second.bottom + STATE_ROW, ..first };
        [first, second, third, third.moved(0, STATE_ROW)]
    }
    /// Die Einzelseite bis zum Verkehr: Karte mit Hersteller und Datei, Tabelle, Knopf
    fn cards(&self, client: &Rect, scroll: i32) -> [Rect; 3] {
        let file = whole(client, traffic::top(PROGRAM, client, scroll), 2 * ROW);
        let table = whole(client, file.bottom + CAPTION, TABLE_HEAD + 3 * TABLE_ROW);
        [file, table, Rect::sized(table.right - 128, table.bottom + 12, 128, 32)]
    }
    /// Mitte der Spalte für hinaus, herein
    fn column(table: &Rect, incoming: bool) -> i32 {
        table.right - TILE_GAP - COLUMN / 2 - if incoming { 0 } else { COLUMN }
    }
    /// Hinweis, dass die Datei nicht mehr die ist, nach der gefragt wurde
    fn note(&self) -> Option<&'static str> {
        let (one, fact) = (self.program()?, self.fact(&self.chosen)?);
        if fact.stamp.is_none() {
            Some("Diese Datei gibt es nicht mehr. Die Regel kannst du entfernen.")
        } else {
            one.is_changed(Some(fact)).then_some("Die Datei hat sich seit deiner Antwort geändert. Deshalb gilt die Regel nicht mehr, und NyuOS fragt beim nächsten Mal neu.")
        }
    }
    fn note_area(&self, client: &Rect, scroll: i32, traffic: &traffic::Page) -> Rect {
        let last = whole(client, traffic.bottom(PROGRAM, client, scroll), 0);
        let area = Rect { left: last.left + 32, top: last.bottom + 14, right: last.right - 4, bottom: 0 };
        Rect { bottom: area.top + self.note().map_or(0, |note| 20 * (NORMAL.width(note, 14) / area.width().max(1) + 2)), ..area }
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32, traffic: &traffic::Page) -> i32 {
        match page {
            PROGRAM => self.note_area(client, scroll, traffic).bottom,
            NETWORK => traffic.section_bottom(client, self.list_bottom(page, client, scroll)),
            _ => self.list_bottom(page, client, scroll),
        }
    }
    fn list_bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        self.row(page, self.shown(page).max(1) + usize::from(page == NETWORK && self.programs.len() > FEW), client, scroll).top
    }
    /// Solange der Kernel auf den Benutzer wartet, lässt sich nichts umstellen.
    pub fn items(&self, page: usize, client: &Rect, scroll: i32, asking: bool, traffic: &traffic::Page) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        if page != PROGRAM {
            if page == NETWORK {
                let [line, kind, _, adapters] = self.lines(client, scroll);
                let button = |row: &Rect, width: i32| Rect::sized(row.right - TILE_GAP - width, row.top + 14, width, 32);
                items.extend(self.state.line.map(|_| (button(&line, 100), Action::Network(Do::Line))));
                items.extend((self.state.kind != 0).then(|| (button(&kind, 100), Action::Network(Do::Kind))));
                items.push((adapters, Action::Page(ADAPTERS)));
                items.extend(self.state.guard.items(client, adapters.bottom, asking));
            }
            items.extend((0..self.shown(page)).map(|at| (self.row(page, at, client, scroll), Action::Network(Do::Open(at)))));
            if page == NETWORK && self.programs.len() > FEW {
                items.push((self.row(page, FEW, client, scroll), Action::Page(PROGRAMS)));
            }
            if page == NETWORK {
                items.extend(traffic.section_items(client, self.list_bottom(page, client, scroll)));
            }
            return items;
        }
        items.extend(traffic::span_items(client, scroll));
        let (rule, [file, table, forget]) = (self.program(), self.cards(client, scroll));
        if self.fact(&self.chosen).is_some_and(|fact| fact.stamp.is_some()) {
            items.push((Rect::sized(file.right - TILE_GAP - 116, file.top + ROW + 11, 116, 32), Action::Network(Do::Folder)));
        }
        if let Some(one) = rule.filter(|_| !asking) {
            for (at, (net, _)) in NETS.iter().enumerate() {
                let middle = table.top + TABLE_HEAD + TABLE_ROW * at as i32 + TABLE_ROW / 2;
                for (incoming, answer) in [(false, one.out), (true, one.enter)] {
                    if answer.is_some() {
                        items.push((Rect::sized(Self::column(&table, incoming) - TICK / 2, middle - TICK / 2, TICK, TICK).grown(6), Action::Network(Do::Allow(incoming, *net))));
                    }
                }
            }
            items.push((forget, Action::Network(Do::Forget)));
        }
        items.extend(traffic.items(PROGRAM, client, scroll).into_iter().filter(|item| matches!(item.1, Action::Page(_))));
        items
    }
    pub fn maker(&self, path: &str, checked: bool) -> String {
        let one = self.programs.iter().find(|one| one.path == path);
        // Installationsprogramme löschen sich gern selbst. Dann hilft nur, was bei der Antwort bekannt war.
        let from = one.map_or("", |one| file_name(&one.from));
        let started = |text: String| if from.is_empty() { text } else { format!("{text} · gestartet von {from}") };
        match self.fact(path) {
            Some(Fact { stamp: None, .. }) => match one.map_or("", |one| &one.maker[..]) {
                "" if from.is_empty() => "Die Datei gibt es nicht mehr".into(),
                "" => format!("Gestartet von {from} · inzwischen gelöscht"),
                maker => format!("{} · inzwischen gelöscht", started(maker.into())),
            },
            None | Some(Fact { maker: Maker::Asking, .. }) => "Hersteller wird geprüft …".into(),
            Some(Fact { maker: Maker::Ours, .. }) => "Teil von NyuOS".into(),
            Some(Fact { maker: Maker::Signed(name), .. }) => started(if checked { format!("{name}, Unterschrift geprüft") } else { name.clone() }),
            Some(Fact { maker: Maker::Unknown, .. }) => started("Hersteller unbekannt".into()),
        }
    }
    pub unsafe fn tile(&self, dc: u64, x: i32, y: i32, path: &str) {
        match self.fact(path) {
            Some(fact) if fact.icon != 0 => _ = DrawIconEx(dc, x, y, fact.icon, TILE, TILE, 0, 0, 3),
            fact => {
                let area = Rect::sized(x, y, TILE, TILE);
                round(dc, &area, 10, color(ELEVATED), color(ELEVATED));
                if fact.is_some() {
                    let setup = is_setup(file_name(path));
                    face::icon(dc, &area.grown(-8), if setup { sign::LOAD } else { sign::PROMPT }, MUTED, ELEVATED);
                }
            }
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        if app.page == PROGRAM {
            return self.paint_one(app, dc, client, section);
        }
        let normal = GetStockObject(17);
        let first = self.row(app.page, 0, client, app.scroll);
        if app.page == NETWORK {
            self.paint_state(app, dc, client);
            self.state.guard.paint(app, dc, client, self.lines(client, app.scroll)[3].bottom, section);
            write(dc, section, Rect { top: first.top - 38, bottom: first.top - 12, ..first }, INK, "Programme mit Netzwerkzugriff", LINE);
        }
        let end = self.list_bottom(app.page, client, app.scroll);
        card(dc, &Rect { bottom: end, ..first });
        if self.programs.is_empty() {
            write(dc, normal, Rect { left: first.left + TILE_GAP, ..first }, MUTED, "Noch hat kein Programm gefragt.", LINE);
        }
        if app.page == NETWORK {
            app.traffic.paint_section(app, dc, client, end, section);
        }
        for (area, action) in self.items(app.page, client, app.scroll, app.asking, &app.traffic) {
            if !matches!(action, Action::Network(Do::Open(_)) | Action::Page(PROGRAMS)) || area.bottom < 0 || area.top > client.bottom {
                continue;
            }
            way(app, dc, &area, action, area.top == first.top);
            let value = |text: &str| {
                let width = NORMAL.width(text, 14) + 2;
                write(dc, normal, Rect::sized(area.right - TILE_GAP - 28 - width, area.top, width, ROW), MUTED, text, LINE | 2);
                width + 40
            };
            let Action::Network(Do::Open(at)) = action else {
                let room = value(&format!("{}", self.programs.len()));
                label(dc, &area, "Alle Programme anzeigen", "", room);
                continue;
            };
            let (one, fact) = (&self.programs[at], self.fact(&self.programs[at].path));
            self.tile(dc, area.left + TILE_GAP, area.top + (ROW - TILE) / 2, &one.path);
            let room = value(one.state(fact));
            label(dc, &Rect { left: area.left + TILE + 14, ..area }, &self.name(&one.path), &self.maker(&one.path, false), room);
        }
    }
    unsafe fn paint_state(&self, app: &App, dc: u64, client: &Rect) {
        let [line, kind, firewall, adapters] = self.lines(client, app.scroll);
        card(dc, &Rect { bottom: adapters.bottom, ..line });
        let state = &self.state;
        let value = |area: &Rect, text: &str| {
            write(dc, GetStockObject(17), Rect { right: area.right - TILE_GAP, ..*area }, MUTED, text, LINE | 2);
            NORMAL.width(text, 14) + 16
        };
        let room = if state.line.is_some() { 112 } else { value(&line, state.word).max(40) };
        label(dc, &line, "Verbindung", &state.about, room);
        if state.kind != 0 {
            taskbar::line(dc, &kind);
            let name = if state.name.is_empty() { "Dieses Netzwerk" } else { &state.name };
            let about = match state.kind {
                PRIVATE => "Privat, du kennst die anderen Geräte",
                DOMAIN => "Domäne, das Netzwerk deiner Firma oder Schule",
                _ => "Öffentlich, hier können auch Fremde sein",
            };
            label(dc, &kind, name, about, 112);
        }
        taskbar::line(dc, &firewall);
        label(dc, &firewall, "Firewall", "Hinaus und herein darf nur, was du erlaubst.", value(&firewall, "Immer an"));
        way(app, dc, &adapters, Action::Page(ADAPTERS), false);
        label(dc, &adapters, "Adapter", &self.adapter, 28);
        for (area, action) in self.items(NETWORK, client, app.scroll, app.asking, &app.traffic) {
            match action {
                Action::Network(Do::Line) => app.button(dc, &area, action, if state.line == Some(true) { "Trennen" } else { "Verbinden" }),
                Action::Network(Do::Kind) => app.button(dc, &area, action, "Ändern"),
                _ => {}
            }
        }
    }
    unsafe fn paint_one(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (rule, normal) = (self.program(), GetStockObject(17));
        let [file, table, forget] = self.cards(client, app.scroll);
        app.traffic.paint_spans(app, dc, client);
        card(dc, &file);
        let place = Rect { top: file.top + ROW, ..file };
        self.tile(dc, file.left + TILE_GAP, file.top + (ROW - TILE) / 2, &self.chosen);
        label(dc, &Rect { left: file.left + TILE + 14, bottom: file.top + ROW, ..file }, "Hersteller", &self.maker(&self.chosen, true), 0);
        line(dc, &place);
        label(dc, &place, "Datei", &self.chosen, 132);

        write(dc, section, Rect { top: table.top - 34, bottom: table.top - 8, ..table }, INK, "Erlaubt", LINE);
        card(dc, &table);
        let cell = |incoming: bool, top: i32, height: i32| Rect::sized(Self::column(&table, incoming) - COLUMN / 2, top, COLUMN, height);
        for (incoming, text) in [(false, "Ins Netzwerk"), (true, "Von außen")] {
            write(dc, normal, cell(incoming, table.top, TABLE_HEAD), MUTED, text, LINE | 1);
        }
        for (at, (net, name)) in NETS.iter().enumerate() {
            let row = Rect::sized(table.left, table.top + TABLE_HEAD + TABLE_ROW * at as i32, table.width(), TABLE_ROW);
            line(dc, &row);
            let here = match () {
                _ if self.state.kind != *net => String::new(),
                _ if self.state.name.is_empty() => "Gerade verbunden".into(),
                _ => format!("Gerade verbunden: {}", self.state.name),
            };
            label(dc, &row, name, &here, 2 * COLUMN);
            for (incoming, answer) in [(false, rule.and_then(|one| one.out)), (true, rule.and_then(|one| one.enter))] {
                let cell = cell(incoming, row.top, TABLE_ROW);
                let Some(nets) = answer else {
                    write(dc, normal, cell, MUTED, "–", LINE | 1);
                    continue;
                };
                let action = Action::Network(Do::Allow(incoming, *net));
                let tick = Rect::sized((cell.left + cell.right - TICK) / 2, (cell.top + cell.bottom - TICK) / 2, TICK, TICK);
                if app.keys && app.focus == action {
                    round(dc, &tick.grown(4), 10, color(SURFACE), color(INK));
                } else if app.hot == Some(action) {
                    round(dc, &tick.grown(6), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
                }
                if nets & net != 0 {
                    round(dc, &tick, 6, color(ACCENT), color(ACCENT));
                    gui::tick(dc, &tick, grafik::washed(ON_ACCENT, crate::tint()));
                } else {
                    round(dc, &tick, 6, color(SURFACE), color(CONTROL));
                }
            }
        }
        if rule.is_none_or(|one| one.out.is_none() || one.enter.is_none()) {
            write(dc, normal, Rect { left: table.left + 4, right: forget.left - 12, ..forget }, MUTED, "– heißt: Danach hat das Programm noch nicht gefragt.", LINE);
        }
        app.traffic.paint_chart(app, dc, client, section);
        app.traffic.paint_list(app, dc, client, section);
        for (area, action) in self.items(PROGRAM, client, app.scroll, app.asking, &app.traffic) {
            match action {
                Action::Network(Do::Folder) => app.button(dc, &area, action, "Ordner öffnen"),
                Action::Network(Do::Forget) => {
                    app.button(dc, &area, action, "");
                    write(dc, normal, area, DANGER, "Regel entfernen", LINE | 1);
                }
                _ => {}
            }
        }
        if let Some(note) = self.note() {
            let area = self.note_area(client, app.scroll, &app.traffic);
            face::icon(dc, &Rect::sized(area.left - 30, area.top, 20, 20), sign::INFO, MUTED, CANVAS);
            // DT_WORDBREAK
            write(dc, normal, area, MUTED, note, 0x10);
        }
    }
}

pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    if let Do::Open(at) = what {
        let Some(one) = app.network.programs.get(at) else { return };
        let path = one.path.clone();
        app.network.choose(path, app.page);
        return crate::act(window, Action::Page(PROGRAM));
    }
    if what == Do::Folder {
        if !disk::open(disk::MANAGER, &format!("/zeigen \"{}\"", app.network.chosen)) {
            complain(window, Err("„Dateien“ ließ sich nicht öffnen."));
        }
        return;
    }
    if what == Do::Details {
        if !disk::open(CENTER, "/ereignisse") {
            complain(window, Err("Das Admin Center ließ sich nicht öffnen."));
        }
        return;
    }
    if let Do::Mac(all, choice) = what {
        if !app.asking {
            app.asking = change(window, &guard::wish(all, choice), vec![NETWORK_MAC]);
            repaint(window);
        }
        return;
    }
    if matches!(what, Do::Line | Do::Kind | Do::Leave) {
        let action = match (what, app.network.state.line) {
            (Do::Kind, _) => NETWORK_KIND,
            (Do::Leave, _) => NETWORK_OFF,
            (_, Some(true)) => NETWORK_OFF,
            _ => NETWORK_ON,
        };
        let done = crate::adapter::switched(NyuChangeFirewall(null(), 0, action));
        renew(window);
        return complain(window, done);
    }
    let Some(one) = app.network.program() else { return };
    // Die Tastatur erreicht einen Schalter auch, während die Karte noch offen ist.
    if app.asking {
        return;
    }
    let actions = match what {
        Do::Allow(incoming, net) => {
            let Some(nets) = (if incoming { one.enter } else { one.out }) else { return };
            // Der Haken kommt erst nach dem Ja auf der Karte.
            if let Some((area, _)) = app.items(&size(window)).into_iter().find(|item| item.1 == Action::Network(what)) {
                gui::write_tick(window, &area, 60_000);
            }
            let nets = u32::from(nets ^ net);
            vec![if nets == 0 { RULE_DENY } else { RULE_ALLOW | nets << RULE_NETS } | if incoming { RULE_INCOMING } else { 0 }]
        }
        Do::Forget => one.out.map(|_| RULE_FORGET).into_iter().chain(one.enter.map(|_| RULE_FORGET | RULE_INCOMING)).collect(),
        _ => return,
    };
    app.asking = change(window, &one.path, actions);
    let failed = !app.asking;
    repaint(window);
    if failed {
        PostMessageW(window, CHANGED, Status::NO_MEMORY.0.into(), 0);
    }
}
/// Sieht nach, wie der PC jetzt am Netz hängt. Ist eine Zeile mehr oder weniger da, rutscht der Rest.
pub unsafe fn renew(window: u64) {
    let Some(app) = app(window) else { return };
    if !app.network.look() {
        return;
    }
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    app.hot = None;
    scroll(window, 0);
    repaint(window);
}
/// Die Regeln haben sich geändert. Vielleicht gibt es das gezeigte Programm nicht mehr, und in der Liste steht ein anderes an der Stelle.
pub unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    app.network.read();
    app.network.study(window, false);
    app.hot = None;
    if matches!(app.page, PROGRAM | PEERS) && !app.has_program() {
        return crate::act(window, Action::Page(app.network.from()));
    }
    if matches!(app.focus, Action::Network(Do::Open(_))) || !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    scroll(window, 0);
    repaint(window);
}
pub unsafe fn learned(window: u64, news: News) {
    let Some(app) = app(window) else { return };
    let page = &mut app.network;
    match news {
        News::Look { path, stamp, name, icon } => {
            if let Some(at) = page.facts.iter().position(|fact| fact.path == path) {
                let old = page.facts.swap_remove(at);
                if old.icon != 0 {
                    DestroyIcon(old.icon);
                }
            }
            page.facts.push(Fact { path, stamp, name, icon, maker: Maker::Asking, hash: None });
        }
        News::Maker { path, maker, hash } => {
            if let Some(fact) = page.facts.iter_mut().find(|fact| fact.path == path) {
                (fact.maker, fact.hash) = (maker, hash);
            }
        }
        News::Done => {
            page.looking = false;
            // Inzwischen kann ein Programm dazugekommen sein.
            page.study(window, false);
        }
    }
    if is_network(app.page) {
        traffic::filter(window);
    } else if shield::is_page(app.page) || agents::is_page(app.page) || app.page == MICROPHONE {
        scroll(window, 0);
        repaint(window);
    }
}
