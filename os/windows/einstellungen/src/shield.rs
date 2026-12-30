// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Virenschutz“ mit Quarantäne, Verlauf, Ausnahmen und geschützten Ordnern. Geprüft und entschieden wird im Kernel und im Dienst,
//! hier stehen nur Anzeige und Wünsche.
use crate::{clock, disk, face, look::{way, REST, ROW, TITLE}, names::file_name, places, taskbar::line, *};
use client::ntdll::*;
use grafik::{sign::{self, Stroke}, NORMAL};
use nt::{shield::*, Status};

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetFileInfoW(path: *const u16, attributes: u32, info: *mut FileInfo, size: u32, flags: u32) -> u64;
}
/// SHFILEINFOW
#[repr(C)]
struct FileInfo {
    icon: nt::Word,
    rest: [u16; 340],
}

/// Der Kernel hat geantwortet, dabei steht der Status.
pub const CHANGED: u32 = 0x8014;
/// So viele erlaubte Programme stehen auf der Seite selbst.
const FEW: usize = 3;
const TILE: i32 = 34;
const BUTTON: i32 = 32;
const KINDS: [&str; 3] = ["Schnell", "Alles", "Ordner …"];
const PEACE: &[Stroke] = sign::CHECK;
const SHIELD_SIGN: &[Stroke] = &[Stroke::Line(&[(100, 30), (155, 50), (155, 100), (140, 140), (100, 170), (60, 140), (45, 100), (45, 50), (100, 30)])];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    On,
    Guard,
    /// Was die Prüfung umfasst
    Kind(u64),
    /// Prüfen, oder die laufende abbrechen
    Scan,
    Last,
    /// Nur beim Sammeln: eine andere Seite
    Way(usize),
    AddFolder,
    AddProgram,
    /// Ausnahme für einen Ordner
    Spare,
    /// Ein geschützter Ordner, erlaubtes Programm, eine Ausnahme
    Item(List, usize),
    Folder,
    Remove,
    /// Einen Eintrag im Verlauf öffnen
    Find(usize),
    /// Eine Datei in Quarantäne wählen, und was mit ihr geschehen soll
    Kept(usize),
    Release,
    Restore,
    Delete,
}
#[derive(Clone, Copy, PartialEq, Default)]
pub enum List {
    #[default]
    Folders,
    Programs,
    Spared,
}
#[derive(Clone, PartialEq)]
pub struct Find {
    time: u64,
    origin: u32,
    done: u32,
    name: String,
    path: String,
}
#[derive(Clone, PartialEq)]
struct Kept {
    number: u64,
    time: u64,
    size: u64,
    name: String,
    path: String,
}
/// Welcher Eintrag und welcher Fund auf der Unterseite steht
pub type Shown = ((List, String), Option<Find>);

#[derive(Default)]
pub struct Page {
    /// So kam es vom Kernel.
    text: String,
    state: u32,
    /// Signaturen und wie viele der Dienst nicht versteht
    count: [u64; 2],
    scanning: bool,
    files: u64,
    found: u64,
    scanned: u64,
    guards: bool,
    lists: [Vec<String>; 3],
    kept: Vec<Kept>,
    finds: Vec<Find>,
    /// Symbole nach Endung, `\` für einen Ordner
    icons: Vec<(String, u64)>,
    kind: u64,
    folder: String,
    /// Was eine Unterseite gerade zeigt
    item: (List, String),
    find: Option<Find>,
    chosen: Option<u64>,
}
/// Eine Zeile auf einer dieser Seiten
#[derive(Clone, Copy)]
enum Row {
    State,
    On,
    Guard,
    Kind,
    Last,
    /// Führt zu einer Unterseite.
    Way(usize),
    Find(usize),
    Kept(usize),
    Item(List, usize),
    Empty(&'static str),
    /// Auf der Seite eines Eintrags oder Funds
    Head,
    Folder,
    Remove,
    Fact(usize),
}
struct Block {
    title: &'static str,
    /// Knopf neben der Überschrift
    add: Option<Do>,
    rows: Vec<Row>,
}
struct Wish {
    window: u64,
    action: u32,
    value: u64,
    text: String,
}
unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let status = NyuChangeShield(wish.action, wish.value, wish.text.as_ptr(), wish.text.len() as u64);
    PostMessageW(wish.window, CHANGED, status.0.into(), 0);
    0
}
/// Beim Ändern wartet der Kernel auf den Benutzer, deshalb in einem eigenen Thread. Am Ende kommt `CHANGED`.
unsafe fn change(window: u64, action: u32, value: u64, text: &str) {
    let Some(app) = app(window) else { return };
    app.asking = disk::thread(work, Wish { window, action, value, text: text.into() });
    if !app.asking {
        PostMessageW(window, CHANGED, Status::NO_MEMORY.0.into(), 0);
    }
}
fn read() -> String {
    let (mut buffer, mut needed) = (vec![0u8; 4096], 0);
    for _ in 0..4 {
        match unsafe { NyuQueryShield(buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => return String::from_utf8_lossy(&buffer[..needed as usize]).into_owned(),
            // Zwischen zwei Versuchen kann etwas dazukommen.
            Status::BUFFER_TOO_SMALL => buffer.resize(needed as usize + 1024, 0),
            _ => break,
        }
    }
    String::new()
}
/// „Heute, 14:20“
fn when(time: u64) -> String {
    let (then, days) = unsafe { clock::local(time) };
    let day = match days {
        0 => "Heute".into(),
        1 => "Gestern".into(),
        2..300 => format!("{}. {}", then[3], clock::MONTHS[usize::from(then[1]).clamp(1, 12) - 1]),
        _ => format!("{:02}.{:02}.{}", then[3], then[1], then[0]),
    };
    format!("{day}, {:02}:{:02}", then[4], then[5])
}
fn folder_of(path: &str) -> &str {
    path.rsplit_once('\\').map_or("", |parts| parts.0)
}
fn origin(origin: u32) -> &'static str {
    match origin {
        FOUND_START => "beim Starten",
        FOUND_LOAD => "beim Laden",
        FOUND_WRITTEN => "beim Speichern",
        FOUND_SCAN => "bei einer Prüfung",
        FOUND_CRYPT => "massenhaft geändert",
        FOUND_BUSY => "Dauerlast ohne Fenster",
        FOUND_SPREAD => "viele Geräte angesprochen",
        _ => "",
    }
}
impl Find {
    fn result(&self) -> &'static str {
        match self.done {
            DONE_KEPT => "In Quarantäne",
            DONE_BLOCKED => "Blockiert",
            DONE_TOLD => "Nur gemeldet",
            DONE_RESTORED => "Zurückgeholt",
            DONE_DELETED => "Gelöscht",
            DONE_ENDED => "Beendet",
            DONE_LET => "Lief weiter",
            _ => "",
        }
    }
}
fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
/// Die Felder für den Umfang, von rechts, dahinter der Knopf
fn kinds(row: &Rect) -> ([Rect; 3], Rect) {
    const WIDTHS: [i32; 3] = [74, 60, 84];
    let button = Rect::sized(row.right - TILE_GAP - 94, row.top + 11, 94, BUTTON);
    let mut left = button.left - 13 - WIDTHS.iter().sum::<i32>();
    (WIDTHS.map(|width| {
        left += width;
        Rect::sized(left - width, row.top + 12, width, 30)
    }), button)
}
impl Page {
    /// Liest neu und sagt, ob sich etwas geändert hat.
    pub fn refresh(&mut self) -> bool {
        let text = read();
        if text == self.text {
            return false;
        }
        self.lists = Default::default();
        (self.kept, self.finds) = (Vec::new(), Vec::new());
        for line in text.lines() {
            let mut parts = line.split('\t');
            let word = parts.next().unwrap_or("");
            let rest: Vec<&str> = parts.collect();
            let number = |at: usize| rest.get(at).and_then(|text| text.parse::<u64>().ok()).unwrap_or(0);
            let text = |at: usize| rest.get(at).map_or(String::new(), |&text| text.into());
            match word {
                "Stand" => (self.state, self.count) = (number(0) as u32, [number(1), number(2)]),
                "Prüfung" => (self.scanning, self.files, self.found, self.scanned) = (number(0) != 0, number(1), number(2), number(3)),
                "Ordnerschutz" => self.guards = number(0) != 0,
                "Ordner" => self.lists[List::Folders as usize].push(text(0)),
                "Programm" => self.lists[List::Programs as usize].push(text(0)),
                "Ausnahme" => self.lists[List::Spared as usize].push(text(0)),
                "Haft" => self.kept.push(Kept { number: number(0), time: number(1), size: number(2), name: text(3), path: text(4) }),
                "Fund" => self.finds.push(Find { time: number(0), origin: number(1) as u32, done: number(2) as u32, name: text(3), path: text(4) }),
                _ => {}
            }
        }
        self.text = text;
        if !self.kept.iter().any(|kept| Some(kept.number) == self.chosen) {
            self.chosen = self.kept.first().map(|kept| kept.number);
        }
        let paths: Vec<String> = self.kept.iter().map(|kept| kept.path.clone()).chain(self.finds.iter().map(|find| find.path.clone())).collect();
        paths.iter().for_each(|path| self.load_icon(path));
        self.load_icon("\\");
        true
    }
    /// Für die Zeile unter „Datenschutz & Sicherheit“
    pub fn stand(&self) -> &'static str {
        if self.state == 0 { "Aus" } else { self.state().2 }
    }
    pub fn programs(&self) -> &[String] {
        &self.lists[List::Programs as usize]
    }
    fn ending(path: &str) -> String {
        if path.ends_with('\\') { "\\".into() } else { file_name(path).rsplit_once('.').map_or(String::new(), |parts| format!(".{}", parts.1.to_lowercase())) }
    }
    /// Nur nach der Endung: Die Datei gibt es oft nicht mehr, und ein eigenes Symbol könnte täuschen.
    pub fn load_icon(&mut self, path: &str) {
        let ending = Self::ending(path);
        if self.icons.iter().any(|icon| icon.0 == ending) {
            return;
        }
        let mut info = FileInfo { icon: 0, rest: [0; 340] };
        // SHGFI_ICON, SHGFI_USEFILEATTRIBUTES
        unsafe { SHGetFileInfoW(wide(&format!("x{ending}")).as_ptr(), if ending == "\\" { 0x10 } else { 0x80 }, &mut info, size_of::<FileInfo>() as u32, 0x110) };
        self.icons.push((ending, client::sign(info.icon)));
    }
    /// Nur das Symbol eines Ordners, ohne Feld dahinter
    pub unsafe fn folder(&self, dc: u64, area: &Rect) {
        if let Some(icon) = self.icons.iter().find(|icon| icon.0 == "\\" && icon.1 != 0) {
            network::DrawIconEx(dc, area.left, area.top, icon.1, area.width(), area.height(), 0, 0, 3);
        }
    }
    pub fn shown(&self) -> Shown {
        (self.item.clone(), self.find.clone())
    }
    pub fn show(&mut self, shown: Shown) {
        (self.item, self.find) = shown;
    }
    pub fn title(&self, page: usize) -> &str {
        match &self.find {
            Some(find) if page == FIND => file_name(&find.path),
            _ => file_name(&self.item.1),
        }
    }
    pub fn has(&self, page: usize) -> bool {
        match page {
            ITEM => self.lists[self.item.0 as usize].contains(&self.item.1),
            FIND => self.find.as_ref().is_some_and(|find| self.finds.contains(find)),
            _ => true,
        }
    }
    /// Die Zeile, aus der eine Unterseite kam
    pub fn opened(&self, page: usize) -> Action {
        match page {
            ITEM => self.lists[self.item.0 as usize].iter().position(|one| *one == self.item.1).map(|at| Do::Item(self.item.0, at)),
            _ => self.find.as_ref().and_then(|find| self.finds.iter().position(|one| one == find)).map(Do::Find),
        }.map_or(Action::Back, Action::Shield)
    }
    /// Liegt der gezeigte Fund noch in Quarantäne?
    fn jailed(&self) -> Option<u64> {
        let find = self.find.as_ref().filter(|find| find.done == DONE_KEPT)?;
        self.kept.iter().find(|kept| kept.path == find.path && kept.name == find.name).map(|kept| kept.number)
    }
    fn blocks(&self, page: usize) -> Vec<Block> {
        let block = |title: &'static str, add: Option<Do>, rows: Vec<Row>| Block { title, add, rows };
        let list = |list: List, most: usize, empty: &'static str| {
            let count = self.lists[list as usize].len();
            if count == 0 { vec![Row::Empty(empty)] } else { (0..count.min(most)).map(|at| Row::Item(list, at)).collect() }
        };
        match page {
            GUARDED => {
                let mut programs = list(List::Programs, FEW, "Keine. Die Apps von NyuOS dürfen immer.");
                if self.programs().len() > FEW {
                    programs.push(Row::Way(ALLOWED));
                }
                vec![block("", None, vec![Row::Guard]), block("Ordner", Some(Do::AddFolder), list(List::Folders, usize::MAX, "Keine")),
                    block("Erlaubte Programme", Some(Do::AddProgram), programs)]
            }
            ALLOWED => vec![block("", None, list(List::Programs, usize::MAX, "Keine"))],
            SPARED => vec![block("Hier wird nichts geprüft", Some(Do::Spare), list(List::Spared, usize::MAX, "Keine"))],
            KEPT => vec![block("", None, if self.kept.is_empty() { vec![Row::Empty("Leer")] } else { (0..self.kept.len()).map(Row::Kept).collect() })],
            FINDS => vec![block("", None, if self.finds.is_empty() { vec![Row::Empty("Noch kein Fund")] } else { (0..self.finds.len()).map(Row::Find).collect() })],
            ITEM => vec![block("", None, vec![Row::Head]), block("", None, vec![Row::Folder, Row::Remove])],
            FIND => {
                let mut rows: Vec<Row> = (0..5).map(Row::Fact).collect();
                if self.jailed().is_some() {
                    rows.push(Row::Way(KEPT));
                }
                vec![block("", None, rows)]
            }
            _ => {
                let mut finds: Vec<Row> = self.finds.first().map(|_| Row::Find(0)).into_iter().collect();
                finds.extend([Row::Way(FINDS), Row::Way(KEPT)]);
                let mut blocks = vec![block("", None, vec![Row::State, Row::On])];
                if self.state != 0 {
                    blocks.push(block("Prüfen", None, vec![Row::Kind, Row::Last]));
                }
                blocks.extend([block("Funde", None, finds), block("Mehr", None, vec![Row::Way(GUARDED), Row::Way(SPARED)])]);
                blocks
            }
        }
    }
    /// Jeder Block mit seiner Karte
    fn cards(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Block, Rect)> {
        let mut top = HEAD - scroll;
        self.blocks(page).into_iter().enumerate().map(|(at, block)| {
            top += if at == 0 { 0 } else if block.title.is_empty() { 14 } else { REST - 6 };
            top += if block.title.is_empty() { 0 } else { TITLE + if block.add.is_some() { 8 } else { 0 } };
            let area = whole(client, top, ROW * block.rows.len() as i32);
            top = area.bottom;
            (block, area)
        }).collect()
    }
    fn add_button(card: &Rect) -> Rect {
        Rect::sized(card.right - 116, card.top - 8 - BUTTON, 116, BUTTON)
    }
    /// Ausnahme, Wiederherstellen, Löschen unter der Quarantäne
    fn choices(&self, card: &Rect) -> [Rect; 3] {
        let mut right = card.right;
        let mut areas = [104, 148, 92].iter().rev().map(|width| {
            right -= width + 10;
            Rect::sized(right + 10, card.bottom + 12, *width, BUTTON)
        });
        let [delete, restore, release] = [(); 3].map(|()| areas.next().unwrap_or_default());
        [release, restore, delete]
    }
    /// Text unter der letzten Karte
    fn note(page: usize) -> &'static str {
        match page {
            KEPT => "Dateien in Quarantäne können nicht starten. Gelöscht wird nur, was du selbst löschst.",
            SPARED => "Was hier liegt, startet auch dann, wenn es gefährlich ist.",
            _ => "",
        }
    }
    fn note_area(&self, page: usize, card: &Rect) -> Rect {
        let top = card.bottom + 12 + if page == KEPT && !self.kept.is_empty() { BUTTON + 10 } else { 0 };
        let lines = NORMAL.width(Self::note(page), 14) / (card.width() - 4).max(1) + 1;
        Rect::new(card.left + 2, top, card.right - 2, top + 20 * lines)
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        let last = self.cards(page, client, scroll).last().map_or(Rect::default(), |card| card.1);
        if Self::note(page).is_empty() { last.bottom } else { self.note_area(page, &last).bottom }
    }
    /// Solange der Kernel auf den Benutzer wartet, lässt sich nichts umstellen.
    pub fn items(&self, page: usize, client: &Rect, scroll: i32, asking: bool) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        for (block, card) in self.cards(page, client, scroll) {
            let mut put = |area: Rect, what: Do| items.push((area, if let Do::Way(page) = what { Action::Page(page) } else { Action::Shield(what) }));
            if let Some(add) = block.add.filter(|_| !asking) {
                put(Self::add_button(&card), add);
            }
            for (at, row) in block.rows.iter().enumerate() {
                let area = Rect::sized(card.left, card.top + ROW * at as i32, card.width(), ROW);
                let switch = Rect::sized(area.right - TILE_GAP - 44, area.top + 15, 44, 24);
                let button = |width: i32| Rect::sized(area.right - TILE_GAP - width, area.top + 11, width, BUTTON);
                match *row {
                    Row::On if !asking => put(switch, Do::On),
                    Row::Guard if !asking => put(switch, Do::Guard),
                    Row::Kind => {
                        let (fields, button) = kinds(&area);
                        if !self.scanning {
                            fields.into_iter().zip(0..).for_each(|(field, kind)| put(field, Do::Kind(kind)));
                        }
                        put(button, Do::Scan);
                    }
                    Row::Find(at) => put(area, Do::Find(at)),
                    Row::Kept(at) => put(area, Do::Kept(at)),
                    Row::Item(list, at) => put(area, Do::Item(list, at)),
                    Row::Folder => put(button(116), Do::Folder),
                    Row::Remove if !asking => put(button(96), Do::Remove),
                    Row::Last => put(area, Do::Last),
                    Row::Way(page) => put(area, Do::Way(page)),
                    _ => {}
                }
            }
            if page == KEPT && self.chosen.is_some() && !asking {
                self.choices(&card).into_iter().zip([Do::Release, Do::Restore, Do::Delete]).for_each(|(area, what)| put(area, what));
            }
        }
        items
    }
    unsafe fn tile(&self, dc: u64, area: &Rect, path: &str, back: u32) {
        let tile = Rect::sized(area.left + TILE_GAP, area.top + (ROW - TILE) / 2, TILE, TILE);
        round(dc, &tile, 10, color(back), color(back));
        let ending = Self::ending(path);
        if let Some(icon) = self.icons.iter().find(|icon| icon.0 == ending).filter(|icon| icon.1 != 0) {
            network::DrawIconEx(dc, tile.left + 5, tile.top + 5, icon.1, TILE - 10, TILE - 10, 0, 0, 3);
        }
    }
    /// Farbe, Zeichen, Überschrift, Erklärung
    fn state(&self) -> (u32, &'static [Stroke], &'static str, String) {
        let source = match self.count[0] {
            0 => "Keine Signaturen, es wird nur auf Verhalten geachtet".into(),
            1 => "1 Testsignatur, noch keine Quelle für aktuelle".into(),
            count => format!("{count} Signaturen, noch keine Quelle für aktuelle"),
        };
        let open = self.finds.first().is_some_and(|find| matches!(find.done, DONE_BLOCKED | DONE_TOLD));
        match self.state {
            0 => (MUTED, SHIELD_SIGN, "Ausgeschaltet", "Neue Dateien und Programme werden nicht geprüft".into()),
            1 => (MUTED, SHIELD_SIGN, "Startet gerade", "Bis dahin wird nichts geprüft".into()),
            _ if open => (DANGER, SHIELD_SIGN, "Bedrohung gefunden", "Sie ließ sich nicht wegschließen".into()),
            _ => (tint().map_or(ON, grafik::readable), PEACE, "Keine Bedrohung", source),
        }
    }
    fn fact(&self, at: usize) -> (&'static str, String) {
        let Some(find) = &self.find else { return ("", String::new()) };
        match at {
            0 => ("Erkannt als", find.name.clone()),
            1 => ("Ordner", folder_of(&find.path).into()),
            2 => ("Zeit", when(find.time)),
            3 => ("Anlass", match find.origin {
                FOUND_CRYPT => "Hat massenhaft Dateien geändert".into(),
                FOUND_BUSY => "Lange hohe Last ohne Fenster".into(),
                FOUND_SPREAD => "Hat viele Geräte angesprochen".into(),
                other => { let text = origin(other); format!("{}{}", text[..1].to_uppercase(), &text[1..]) }
            }),
            _ => ("Ergebnis", find.result().into()),
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (normal, section) = (GetStockObject(17), app.fonts[1]);
        let mut last = Rect::default();
        for (block, area) in self.cards(app.page, client, app.scroll) {
            if !block.title.is_empty() {
                write(dc, section, Rect { top: area.top - TITLE - if block.add.is_some() { 8 } else { 0 }, bottom: area.top - 6 - if block.add.is_some() { 2 } else { 0 }, ..area }, INK, block.title, LINE);
            }
            card(dc, &area);
            for (at, row) in block.rows.iter().enumerate() {
                let place = Rect::sized(area.left, area.top + ROW * at as i32, area.width(), ROW);
                if place.bottom > 0 && place.top < client.bottom {
                    self.paint_row(app, dc, &place, *row, at == 0);
                }
            }
            last = area;
        }
        if !Self::note(app.page).is_empty() {
            // DT_WORDBREAK
            write(dc, normal, self.note_area(app.page, &last), MUTED, Self::note(app.page), 0x10);
        }
        for (area, action) in self.items(app.page, client, app.scroll, app.asking) {
            match action {
                Action::Shield(Do::AddFolder | Do::AddProgram | Do::Spare) => app.button(dc, &area, action, "Hinzufügen …"),
                Action::Shield(Do::Release) => app.button(dc, &area, action, "Ausnahme …"),
                Action::Shield(Do::Restore) => app.button(dc, &area, action, "Wiederherstellen …"),
                Action::Shield(Do::Delete) => {
                    app.button(dc, &area, action, "");
                    write(dc, normal, area, DANGER, "Löschen …", LINE | 1);
                }
                _ => {}
            }
        }
    }
    unsafe fn paint_row(&self, app: &App, dc: u64, area: &Rect, row: Row, first: bool) {
        let normal = GetStockObject(17);
        let leads = matches!(row, Row::Way(_) | Row::Find(_) | Row::Item(..) | Row::Last);
        if !first && !leads && !matches!(row, Row::Kept(_)) {
            line(dc, area);
        }
        // Rechts, vor dem Pfeil. Liefert, wie viel Platz es braucht.
        let value = |text: &str| {
            let width = (NORMAL.width(text, 14) + 2).min(area.width() * 3 / 5);
            let end = area.right - TILE_GAP - if leads { 28 } else { 0 };
            write(dc, normal, Rect::sized(end - width, area.top, width, ROW), MUTED, text, LINE | 2);
            width + if leads { 40 } else { 12 }
        };
        let beside = Rect { left: area.left + TILE + 14, ..*area };
        let count = |count: usize, none: &str| if count == 0 { none.into() } else { format!("{count}") };
        match row {
            Row::State => {
                let (fill, strokes, name, about) = self.state();
                let tile = Rect::sized(area.left + TILE_GAP, area.top + (ROW - TILE) / 2, TILE, TILE);
                round(dc, &tile, 10, color(fill), color(fill));
                face::icon(dc, &tile.grown(-6), strokes, WHITE, fill);
                let text = Rect { left: beside.left + TILE_GAP, right: area.right - TILE_GAP, ..*area };
                write(dc, app.fonts[1], Rect { top: area.top + 7, bottom: area.top + 28, ..text }, INK, name, LINE);
                write(dc, normal, Rect { top: area.top + 27, bottom: area.top + 47, ..text }, MUTED, &about, LINE);
            }
            Row::On | Row::Guard => {
                let (what, on, name, about) = match row {
                    Row::On => (Do::On, self.state != 0, "Virenschutz", "Belegt Arbeitsspeicher und bremst neue Programme beim ersten Start"),
                    _ => (Do::Guard, self.guards, "Ordner schützen", "Nur erlaubte Programme dürfen darin etwas ändern"),
                };
                label(dc, area, name, about, 60);
                app.switch(dc, &Rect::sized(area.right - TILE_GAP - 44, area.top + 15, 44, 24), Action::Shield(what), on);
            }
            Row::Kind => {
                let (fields, button) = kinds(area);
                let room = area.right - fields[0].left;
                if fields[0].left > area.left + 90 {
                    label(dc, area, "Umfang", if self.kind == SCAN_FOLDER { &self.folder } else { "" }, room);
                }
                let ground = fields[0].join(&fields[2]).grown(3);
                round(dc, &ground, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
                for (kind, field) in fields.iter().enumerate() {
                    app.segment(dc, field, Action::Shield(Do::Kind(kind as u64)), self.kind == kind as u64, KINDS[kind]);
                }
                let action = Action::Shield(Do::Scan);
                if self.scanning {
                    app.button(dc, &button, action, "Abbrechen");
                } else {
                    let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
                    round(dc, &button, CONTROL_RADIUS, color(if hot { MUTED } else { ACCENT }), color(if focus { INK } else if hot { MUTED } else { ACCENT }));
                    write(dc, normal, button, ON_ACCENT, "Prüfen", LINE | 1);
                }
            }
            Row::Last => {
                let found = match self.found { 0 => "kein Fund".into(), 1 => "1 Fund".into(), count => format!("{count} Funde") };
                let text = match () {
                    _ if self.scanning => format!("Läuft, {} Dateien, {found}", self.files),
                    _ if self.scanned == 0 => "Noch keine".into(),
                    // Wie viele es waren, weiß der Kernel nur bis zum nächsten Hochfahren.
                    _ if self.files == 0 => when(self.scanned),
                    _ => format!("{}, {found}", when(self.scanned)),
                };
                way(app, dc, area, Action::Shield(Do::Last), first);
                label(dc, area, "Letzte Prüfung", "", value(&text));
            }
            Row::Way(page) => {
                way(app, dc, area, Action::Page(page), first);
                let text = match page {
                    FINDS => count(self.finds.len(), "Leer"),
                    KEPT => count(self.kept.len(), "Leer"),
                    GUARDED => if self.guards { "An".into() } else { "Aus".into() },
                    ALLOWED => count(self.programs().len(), "Keine"),
                    _ => count(self.lists[List::Spared as usize].len(), "Keine"),
                };
                let name = match page {
                    ALLOWED => "Alle Programme anzeigen",
                    KEPT if app.page == FIND => "In der Quarantäne zeigen",
                    page => name(page),
                };
                label(dc, area, name, "", value(if app.page == FIND { "" } else { &text }));
            }
            Row::Find(at) => {
                let find = &self.finds[at];
                let lit = way(app, dc, area, Action::Shield(Do::Find(at)), first);
                self.tile(dc, area, &find.path, if lit { SURFACE } else { ELEVATED });
                let room = value(find.result());
                let about = if app.page == SHIELD { when(find.time) } else { format!("{}, {}", when(find.time), origin(find.origin)) };
                label(dc, &beside, file_name(&find.path), &about, room);
            }
            Row::Kept(at) => {
                let (kept, action) = (&self.kept[at], Action::Shield(Do::Kept(at)));
                let (chosen, focus) = (self.chosen == Some(kept.number), app.keys && app.focus == action);
                let lit = chosen || focus || app.hot == Some(action);
                if lit {
                    round(dc, &area.grown(-4), CONTROL_RADIUS, color(if chosen { BORDER } else { ELEVATED }), color(if focus { CONTROL } else if chosen { BORDER } else { ELEVATED }));
                } else if !first {
                    line(dc, area);
                }
                self.tile(dc, area, &kept.path, if lit { SURFACE } else { ELEVATED });
                let time = when(kept.time);
                let time = if time.starts_with("Heute") || time.starts_with("Gestern") { time.to_lowercase() } else { time };
                label(dc, &beside, file_name(&kept.path), &format!("{}, {time}", file_name(folder_of(&kept.path))), value(&kept.name));
            }
            Row::Item(list, at) => {
                let path = &self.lists[list as usize][at];
                way(app, dc, area, Action::Shield(Do::Item(list, at)), first);
                self.entry(app, dc, area, list, path, false);
            }
            Row::Head => self.entry(app, dc, area, self.item.0, &self.item.1, true),
            Row::Empty(text) => write(dc, normal, Rect { left: area.left + TILE_GAP, ..*area }, MUTED, text, LINE),
            Row::Folder => {
                label(dc, area, "Ort", &self.item.1, 132);
                app.button(dc, &Rect::sized(area.right - TILE_GAP - 116, area.top + 11, 116, BUTTON), Action::Shield(Do::Folder), "Ordner öffnen");
            }
            Row::Remove => {
                let (name, about) = match self.item.0 {
                    List::Folders => ("Nicht mehr schützen", "Jedes Programm darf darin wieder etwas ändern"),
                    List::Programs => ("Nicht mehr erlauben", "Geschützte Ordner kann es dann nur noch lesen"),
                    List::Spared => ("Ausnahme entfernen", "Hier wird wieder geprüft"),
                };
                label(dc, area, name, about, 112);
                app.button(dc, &Rect::sized(area.right - TILE_GAP - 96, area.top + 11, 96, BUTTON), Action::Shield(Do::Remove), "Entfernen");
            }
            Row::Fact(at) => {
                let (name, text) = self.fact(at);
                label(dc, area, name, "", value(&text));
            }
        }
    }
    /// Ein Ordner oder Programm aus einer Liste, mit seinem Hersteller
    unsafe fn entry(&self, app: &App, dc: u64, area: &Rect, list: List, path: &str, alone: bool) {
        let text = Rect { left: area.left + TILE + 14, ..*area };
        let room = if alone { 0 } else { 28 };
        if list == List::Programs {
            app.network.tile(dc, area.left + TILE_GAP, area.top + (ROW - TILE) / 2, path);
            return label(dc, &text, app.network.name(path).as_str(), &app.network.maker(path, alone), room);
        }
        self.tile(dc, area, if list == List::Folders || !file_name(path).contains('.') { "\\" } else { path }, ELEVATED);
        let name = file_name(path);
        label(dc, &text, if name.is_empty() { path } else { name }, folder_of(path), room);
    }
}

pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.shield;
    match what {
        Do::Item(list, at) => {
            let Some(path) = page.lists[list as usize].get(at) else { return };
            page.item = (list, path.clone());
            return crate::act(window, Action::Page(ITEM));
        }
        Do::Find(at) => {
            let Some(find) = page.finds.get(at) else { return };
            page.find = Some(find.clone());
            return crate::act(window, Action::Page(FIND));
        }
        Do::Last => return crate::act(window, Action::Page(FINDS)),
        Do::Way(page) => return crate::act(window, Action::Page(page)),
        Do::Kept(at) => page.chosen = page.kept.get(at).map(|kept| kept.number),
        Do::Kind(SCAN_FOLDER) => {
            if let Some(folder) = places::browse(window, "Welchen Ordner prüfen?") {
                let Some(app) = self::app(window) else { return };
                (app.shield.kind, app.shield.folder) = (SCAN_FOLDER, folder);
            }
        }
        Do::Kind(kind) => page.kind = kind,
        Do::Folder => {
            let line = if page.item.0 == List::Folders { format!("\"{}\"", page.item.1) } else { format!("/zeigen \"{}\"", page.item.1) };
            if !disk::open(disk::MANAGER, &line) {
                complain(window, Err("„Dateien“ ließ sich nicht öffnen."));
            }
        }
        // Die Tastatur erreicht einen Schalter auch, während die Karte noch offen ist.
        _ if app.asking => {}
        Do::On => change(window, SHIELD_ON, u64::from(page.state == 0), ""),
        Do::Guard => change(window, SHIELD_GUARD, u64::from(!page.guards), ""),
        Do::Scan if page.scanning => change(window, SHIELD_STOP, 0, ""),
        Do::Scan => {
            let (kind, folder) = (page.kind, page.folder.clone());
            change(window, SHIELD_SCAN, kind, &folder);
        }
        Do::AddFolder | Do::Spare => {
            let (title, action) = if what == Do::Spare { ("Wo soll nichts geprüft werden?", SHIELD_EXCEPT) } else { ("Welchen Ordner schützen?", SHIELD_FOLDER) };
            if let Some(folder) = places::browse(window, title) {
                change(window, action, 1, &folder);
            }
        }
        Do::AddProgram => {
            if let Some(program) = pick::choose(window, "Programm erlauben") {
                change(window, SHIELD_PROGRAM, 1, &program);
            }
        }
        Do::Remove => {
            let action = match page.item.0 { List::Folders => SHIELD_FOLDER, List::Programs => SHIELD_PROGRAM, List::Spared => SHIELD_EXCEPT };
            let path = page.item.1.clone();
            change(window, action, 0, &path);
        }
        Do::Release | Do::Restore | Do::Delete => {
            let Some(number) = page.chosen else { return };
            change(window, if what == Do::Delete { SHIELD_DELETE } else { SHIELD_RESTORE }, number, if what == Do::Release { "Ausnahme" } else { "" });
        }
    }
    repaint(window);
}
/// Neuer Stand. Was die Unterseite zeigt, gibt es vielleicht nicht mehr.
pub unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    app.network.look_at(window, app.shield.programs());
    app.hot = None;
    if !app.shield.has(app.page) {
        return crate::act(window, Action::Back);
    }
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    scroll(window, 0);
    repaint(window);
}
pub unsafe fn changed(window: u64, status: Status) {
    if let Some(app) = app(window) {
        app.asking = false;
        app.shield.refresh();
    }
    if app(window).is_some_and(|app| is_page(app.page)) {
        settle(window);
    }
    let message = match status {
        // Ein Nein auf der Karte ist kein Fehler.
        Status::SUCCESS | Status::ACCESS_DENIED | Status::CANCELLED => return,
        Status::OBJECT_NAME_COLLISION => "Dort liegt inzwischen eine andere Datei mit diesem Namen.",
        Status::OBJECT_PATH_NOT_FOUND => "Den Ordner, aus dem die Datei kam, gibt es nicht mehr.",
        Status::OBJECT_NAME_NOT_FOUND => "Das gibt es nicht mehr.",
        Status::DISK_FULL => "Dafür ist auf dem Laufwerk kein Platz.",
        Status::INVALID_PARAMETER => "Das lässt sich hier nicht eintragen.",
        _ => "Das hat nicht geklappt.",
    };
    complain(window, Err(message));
}
pub fn is_page(page: usize) -> bool {
    (SHIELD..=FIND).contains(&page)
}
