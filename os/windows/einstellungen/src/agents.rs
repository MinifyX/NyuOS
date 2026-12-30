// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „KI-Agenten“, ein einzelner davon und das Fenster „Als KI-Agent öffnen“. Entschieden wird im Kernel: Was mehr erlaubt, fragt dort
//! noch einmal nach, hier stehen nur Anzeige und Wünsche.
//!
//! `/agent "PFAD"` öffnet ein Programm als Agenten: Den, den es dafür schon gibt, sonst das Fenster für einen neuen. `/neueragent "PFAD"`
//! zeigt immer das Fenster.
use crate::{disk, face, look::{way, REST, ROW, TITLE}, names::file_name, places, taskbar::{choose_from, line, paint_choice}, *};
use client::ntdll::*;
use grafik::{sign::{self, Stroke}, NORMAL};
use netz::agent::{is_below, read_shown, tidy, Folder, Host, Rules, Target, HERE, LONGEST_NAME, USUAL_MEMORY};
use nt::{agent::*, Status};

/// Der Kernel hat geantwortet, dabei stehen der Status und was gewünscht war.
pub const CHANGED: u32 = 0x8015;
/// Kennung des Felds für ein neues Ziel
const FIELD: u64 = 11;
const LONGEST: u64 = 300;
const OWN: &str = r"C:\Programme\Einstellungen.exe";
const TILE: i32 = 34;
const BUTTON: i32 = 32;
const ADD: i32 = 102;
const ADD_HIGH: i32 = 28;
/// Kopf im Fenster für einen neuen: Symbol, Name und Hersteller
pub const TOP: i32 = 22;
const HEADER: i32 = 50;
const DEVICE: &[Stroke] = &[Stroke::Line(&[(36, 66), (164, 66), (164, 134), (36, 134), (36, 66)]), Stroke::Dot((132, 100), 10)];
const CROSS: &[&[(i32, i32)]] = &[&[(-3, -3), (3, 3)], &[(3, -3), (-3, 3)]];
const RIGHTS: [&str; 2] = ["Ändern", "Nur lesen"];
const ASKS: [&str; 2] = ["Nachfragen", "Ablehnen"];
/// Zur Wahl für den Arbeitsspeicher, in GB
const MEMORIES: [u32; 6] = [1, 2, 4, 8, 16, 32];
const WRONG: &str = "Das ist kein Ziel im Netz. Es geht zum Beispiel example.com, *.example.com, 192.0.2.7 oder 192.0.2.7:8080.";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    One(usize),
    Add,
    StopAll,
    /// Den gezeigten stoppen, oder starten, wenn er nicht läuft
    Turn,
    AddFolder,
    Rights(usize),
    DropFolder(usize),
    /// Feld für ein Ziel zeigen, übernehmen, was dort steht, und es wieder schließen
    AddTarget,
    Take,
    Leave,
    DropTarget(usize),
    Asks,
    Memory,
    Remove,
    Cancel,
    Next,
}
#[derive(Clone, Copy, PartialEq)]
enum Row {
    One(usize),
    Folder(usize),
    Target(usize),
    Typing,
    Asks,
    Memory,
    Empty(&'static str),
}
struct Block {
    title: &'static str,
    /// Knopf neben der Überschrift
    add: Option<Do>,
    rows: Vec<Row>,
}
pub struct Page {
    /// So kam es vom Kernel.
    text: String,
    /// Welche laufen, mit wie vielen Programmen
    running: Vec<(u32, usize)>,
    agents: Vec<(u32, Rules)>,
    chosen: u32,
    /// Einer, den es noch nicht gibt
    draft: Option<Rules>,
    field: u64,
    typing: bool,
}
struct Wish {
    window: u64,
    action: u32,
    number: u32,
    text: String,
}
unsafe fn ask(action: u32, number: u32, text: &str) -> Status {
    NyuChangeAgent(action, number, text.as_ptr(), text.len() as u32)
}
unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let status = ask(wish.action, wish.number, &wish.text);
    PostMessageW(wish.window, CHANGED, status.0.into(), wish.action.into());
    0
}
/// Beim Ändern wartet der Kernel auf den Benutzer, deshalb in einem eigenen Thread. Am Ende kommt `CHANGED`.
unsafe fn change(window: u64, action: u32, number: u32, text: String) {
    let Some(app) = app(window) else { return };
    app.asking = disk::thread(work, Wish { window, action, number, text });
    if !app.asking {
        PostMessageW(window, CHANGED, Status::NO_MEMORY.0.into(), action.into());
    }
}
fn read() -> String {
    let (mut buffer, mut needed) = (vec![0u8; 4096], 0);
    for _ in 0..4 {
        match unsafe { NyuQueryAgents(buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => return String::from_utf8_lossy(&buffer[..needed as usize]).into_owned(),
            // Zwischen zwei Versuchen kann etwas dazukommen.
            Status::BUFFER_TOO_SMALL => buffer.resize(needed as usize + 1024, 0),
            _ => break,
        }
    }
    String::new()
}
fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
/// „Dokumente › Projekte“, oder mit dem Laufwerk vorn, wenn es nicht im Ordner des Benutzers liegt
fn way_to(path: &str) -> String {
    let mut home = [0u16; 300];
    unsafe { GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), home.as_mut_ptr(), 300) };
    let home = String::from_utf16_lossy(unsafe { slice(home.as_ptr()) });
    let above = path.rsplit_once('\\').map_or("", |parts| parts.0);
    let inside = Some(&home).filter(|home| !home.is_empty() && is_below(above, home)).and_then(|home| above.get(home.len()..)).map(|rest| rest.trim_start_matches('\\'));
    match inside {
        Some("") => "Dein Ordner".into(),
        rest => rest.unwrap_or(above).replace('\\', " › "),
    }
}
fn place_of(target: &Target) -> &'static str {
    if target.host == Host::Ip(HERE) { "Dieser PC" } else if target.is_near() { "Dein Netzwerk" } else { "Internet" }
}
fn memory(size: u32) -> String {
    if size % 1024 == 0 { format!("Höchstens {} GB", size / 1024) } else { format!("Höchstens {size} MB") }
}
/// Auswahlfeld rechts in einer Zeile. `beside` ist der Platz für das Kreuz.
fn choice(row: &Rect, text: &str, beside: i32) -> Rect {
    let width = NORMAL.width(text, 14) + 44;
    Rect::sized(row.right - TILE_GAP - beside - width, row.top + (ROW - BUTTON) / 2, width, BUTTON)
}
fn cross(row: &Rect) -> Rect {
    Rect::sized(row.right - TILE_GAP - 22, row.top + (ROW - 28) / 2, 28, 28)
}
/// Das Feld für ein neues Ziel, dahinter der Knopf
fn typed(row: &Rect) -> [Rect; 2] {
    let button = Rect::sized(row.right - TILE_GAP - 36 - 100, row.top + (ROW - BUTTON) / 2, 100, BUTTON);
    [Rect { left: row.left + TILE_GAP, right: button.left - 10, ..button }, button]
}
impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, ES_AUTOHSCROLL
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIELD, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, LONGEST, 0);
        SendMessageW(field, 0x1501, 1, wide("example.com oder 192.0.2.7:8080").as_ptr() as i64);
        Page { text: String::new(), running: Vec::new(), agents: Vec::new(), chosen: 0, draft: None, field, typing: false }
    }
    /// Liest neu und sagt, ob sich etwas geändert hat.
    pub fn refresh(&mut self) -> bool {
        let text = read();
        if text == self.text {
            return false;
        }
        (self.running, self.agents) = read_shown(&text);
        self.text = text;
        true
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    fn programs(&self, number: u32) -> usize {
        self.running.iter().find(|one| one.0 == number).map_or(0, |one| one.1)
    }
    /// Für die Zeile unter „Datenschutz & Sicherheit“
    pub fn stand(&self) -> String {
        match (self.running.len(), self.agents.len()) {
            (0, 0) => "Keine".into(),
            (0, _) => "Aus".into(),
            (1, _) => "1 läuft".into(),
            (count, _) => format!("{count} laufen"),
        }
    }
    /// Der, um den es auf dieser Seite geht
    fn rules(&self, page: usize) -> Option<&Rules> {
        if page == NEW_AGENT { self.draft.as_ref() } else { self.agents.iter().find(|one| one.0 == self.chosen).map(|one| &one.1) }
    }
    pub fn shown(&self) -> u32 {
        self.chosen
    }
    pub fn show(&mut self, agent: u32) {
        self.chosen = agent;
    }
    pub fn has(&self, page: usize) -> bool {
        page == AGENTS || self.rules(page).is_some()
    }
    pub fn title(&self) -> &str {
        self.rules(AGENT).map_or("", |rules| &rules.name)
    }
    /// Die Zeile, aus der die Seite eines Agenten kam
    pub fn opened(&self) -> Action {
        self.agents.iter().position(|one| one.0 == self.chosen).map_or(Action::Back, |at| Action::Agent(Do::One(at)))
    }
    pub fn leave(&mut self) {
        self.typing = false;
    }
    /// Davon will die Seite Namen, Symbol und Hersteller wissen.
    pub fn paths(&self) -> Vec<String> {
        self.draft.iter().map(|rules| rules.program.clone()).collect()
    }
    fn blocks(&self, page: usize) -> Vec<Block> {
        let list = |count: usize, row: fn(usize) -> Row, empty: &'static str| if count == 0 { vec![Row::Empty(empty)] } else { (0..count).map(row).collect() };
        if page == AGENTS {
            return vec![Block { title: "Deine Agenten", add: Some(Do::Add), rows: list(self.agents.len(), Row::One, "Noch keiner") }];
        }
        let Some(rules) = self.rules(page) else { return Vec::new() };
        let mut targets = if rules.targets.is_empty() && self.typing { Vec::new() } else { list(rules.targets.len(), Row::Target, "Noch kein Ziel, er kommt nicht ins Netz") };
        targets.extend(self.typing.then_some(Row::Typing));
        targets.extend((page == AGENT).then_some(Row::Asks));
        let mut blocks = vec![Block { title: "Ordner", add: Some(Do::AddFolder), rows: list(rules.folders.len(), Row::Folder, "Noch kein Ordner") },
            Block { title: if page == AGENT { "Netzwerk" } else { "Internet und Netzwerk" }, add: Some(Do::AddTarget), rows: targets }];
        if page == AGENT {
            blocks.push(Block { title: "Grenzen", add: None, rows: vec![Row::Memory] });
        }
        blocks
    }
    /// Jeder Block mit seiner Karte
    fn cards(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Block, Rect)> {
        let mut top = match page { NEW_AGENT => TOP + HEADER, AGENT => HEAD - 14, _ => HEAD - 10 } - scroll;
        self.blocks(page).into_iter().enumerate().map(|(at, block)| {
            top += if at == 0 { 0 } else { REST - 6 } + TITLE + if block.add.is_some() { 8 } else { 0 };
            let area = whole(client, top, ROW * block.rows.len() as i32);
            top = area.bottom;
            (block, area)
        }).collect()
    }
    fn note(page: usize) -> &'static str {
        match page {
            AGENTS => "Rechtsklick auf ein Programm und „Als KI-Agent öffnen“ geht auch. Startest du es ganz normal, läuft es weiter mit deinen Rechten.",
            NEW_AGENT => "Alles andere bleibt für ihn zu, auch deine übrigen Dateien und Schlüssel. Administratorrechte bekommt er nie.",
            _ => "",
        }
    }
    fn note_area(page: usize, card: &Rect) -> Rect {
        let lines = NORMAL.width(Self::note(page), 14) / (card.width() - 24).max(1) + 1;
        Rect::sized(card.left + 2, card.bottom + 10, card.width() - 4, 20 * lines)
    }
    /// Knöpfe unter allem, von rechts
    fn foot(page: usize, card: &Rect) -> Vec<(Rect, Do)> {
        let top = if page == NEW_AGENT { Self::note_area(page, card).bottom + 14 } else { card.bottom + 16 };
        let put = |right: i32, width: i32| Rect::sized(right - width, top, width, BUTTON);
        match page {
            AGENT => vec![(put(card.right, 142), Do::Remove)],
            NEW_AGENT => vec![(put(card.right - 80, 96), Do::Cancel), (put(card.right, 70), Do::Next)],
            _ => Vec::new(),
        }
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        let last = self.cards(page, client, scroll).last().map_or(Rect::default(), |card| card.1);
        Self::foot(page, &last).last().map_or(Self::note_area(page, &last).bottom, |one| one.0.bottom)
    }
    /// Solange der Kernel auf den Benutzer wartet, lässt sich nichts umstellen.
    pub fn items(&self, page: usize, client: &Rect, scroll: i32, asking: bool) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        let mut put = |area: Rect, what: Do| items.push((area, Action::Agent(what)));
        let cards = self.cards(page, client, scroll);
        if page == AGENT && !cards.is_empty() {
            put(Rect::sized(client.right - EDGE - 82, 18 - scroll, 82, BUTTON), Do::Turn);
        }
        for (block, card) in &cards {
            let add = Rect::sized(card.right - ADD, card.top - 8 - ADD_HIGH, ADD, ADD_HIGH);
            match block.add {
                Some(Do::Add) => {
                    let add = Rect { left: add.right - 152, top: add.bottom - BUTTON, ..add };
                    if !self.running.is_empty() {
                        put(Rect { left: add.left - 8 - 112, right: add.left - 8, ..add }, Do::StopAll);
                    }
                    put(add, Do::Add);
                }
                Some(what) if !asking && !(what == Do::AddTarget && self.typing) => put(add, what),
                _ => {}
            }
            for (at, row) in block.rows.iter().enumerate() {
                let area = Rect::sized(card.left, card.top + ROW * at as i32, card.width(), ROW);
                if let Row::One(at) = *row {
                    put(area, Do::One(at));
                }
                let Some(rules) = self.rules(page).filter(|_| !asking) else { continue };
                match *row {
                    Row::Folder(at) => {
                        put(choice(&area, RIGHTS[usize::from(!rules.folders[at].changes)], 34), Do::Rights(at));
                        put(cross(&area), Do::DropFolder(at));
                    }
                    Row::Target(at) => put(cross(&area), Do::DropTarget(at)),
                    Row::Typing => {
                        put(typed(&area)[1], Do::Take);
                        put(cross(&area), Do::Leave);
                    }
                    Row::Asks => put(choice(&area, ASKS[usize::from(!rules.asks)], 0), Do::Asks),
                    Row::Memory => put(choice(&area, &memory(rules.memory), 0), Do::Memory),
                    Row::One(_) | Row::Empty(_) => {}
                }
            }
        }
        if let Some((_, card)) = cards.last().filter(|_| !asking) {
            Self::foot(page, card).into_iter().for_each(|(area, what)| put(area, what));
        }
        items
    }
    /// Schiebt das Eingabefeld an seinen Platz oder versteckt es.
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let cards = if self.typing && shown && matches!(page, AGENT | NEW_AGENT) { self.cards(page, client, scroll) } else { Vec::new() };
        let row = cards.iter().find_map(|(block, card)| block.rows.iter().position(|row| *row == Row::Typing).map(|at| Rect::sized(card.left, card.top + ROW * at as i32, card.width(), ROW)));
        let area = row.map_or(Rect::sized(0, 0, 10, 10), |row| typed(&row)[0]);
        SetWindowPos(self.field, 0, area.left, area.top, area.width(), area.height(), if row.is_some() { 0x54 } else { 0x94 });
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (normal, section) = (GetStockObject(17), app.fonts[1]);
        if let Some(rules) = self.draft.as_ref().filter(|_| app.page == NEW_AGENT) {
            let area = whole(client, TOP - app.scroll, TILE);
            app.network.tile(dc, area.left, area.top, &rules.program);
            let text = Rect { left: area.left + TILE + 12, ..area };
            write(dc, section, Rect { top: area.top - 2, bottom: area.top + 18, ..text }, INK, file_name(&rules.program), LINE);
            let maker = app.network.maker(&rules.program, false);
            write(dc, normal, Rect { top: area.top + 17, bottom: area.top + 37, ..text }, MUTED, &if maker.starts_with("Hersteller") { maker } else { format!("Hersteller: {maker}") }, LINE);
        }
        let cards = self.cards(app.page, client, app.scroll);
        for (block, area) in &cards {
            let more = if block.add.is_some() { 8 } else { 0 };
            write(dc, section, Rect { top: area.top - TITLE - more, bottom: area.top - 6 - more / 4, ..*area }, INK, block.title, LINE);
            card(dc, area);
            for (at, row) in block.rows.iter().enumerate() {
                let place = Rect::sized(area.left, area.top + ROW * at as i32, area.width(), ROW);
                if place.bottom > 0 && place.top < client.bottom {
                    self.paint_row(app, dc, &place, *row, at == 0);
                }
            }
        }
        if let Some((_, last)) = cards.last().filter(|_| !Self::note(app.page).is_empty()) {
            // DT_WORDBREAK
            write(dc, normal, Self::note_area(app.page, last), MUTED, Self::note(app.page), 0x10);
        }
        let rules = self.rules(app.page);
        for (area, action) in self.items(app.page, client, app.scroll, app.asking) {
            let Action::Agent(what) = action else { continue };
            match what {
                Do::Add => app.button(dc, &area, action, "Agent hinzufügen …"),
                Do::StopAll => app.button(dc, &area, action, "Alles stoppen"),
                Do::Turn => app.button(dc, &area, action, if self.programs(self.chosen) > 0 { "Stoppen" } else { "Starten" }),
                Do::AddFolder | Do::AddTarget => {
                    app.button(dc, &area, action, "");
                    write(dc, app.small, area, INK, "Hinzufügen …", LINE | 1);
                }
                Do::Take => app.button(dc, &area, action, "Hinzufügen"),
                Do::Cancel => app.button(dc, &area, action, "Abbrechen"),
                Do::Remove => {
                    app.button(dc, &area, action, "");
                    write(dc, normal, area, DANGER, "Agent entfernen …", LINE | 1);
                }
                Do::Next => {
                    let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
                    let back = if hot { MUTED } else { ACCENT };
                    round(dc, &area, CONTROL_RADIUS, color(back), color(if focus { INK } else { back }));
                    write(dc, normal, area, ON_ACCENT, "Weiter", LINE | 1);
                }
                Do::DropFolder(_) | Do::DropTarget(_) | Do::Leave => {
                    let focus = app.keys && app.focus == action;
                    if focus || app.hot == Some(action) {
                        round(dc, &area, CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { ELEVATED }));
                    }
                    gallery::icon(dc, area.left + 14, area.top + 14, 16, CROSS, MUTED);
                }
                Do::Rights(at) => paint_choice(app, dc, &area, action, RIGHTS[usize::from(!rules.is_some_and(|rules| rules.folders[at].changes))]),
                Do::Asks => paint_choice(app, dc, &area, action, ASKS[usize::from(!rules.is_some_and(|rules| rules.asks))]),
                Do::Memory => paint_choice(app, dc, &area, action, &memory(rules.map_or(USUAL_MEMORY, |rules| rules.memory))),
                Do::One(_) => {}
            }
        }
    }
    unsafe fn paint_row(&self, app: &App, dc: u64, area: &Rect, row: Row, first: bool) {
        let normal = GetStockObject(17);
        if !first && !matches!(row, Row::One(_)) {
            line(dc, area);
        }
        let tile = Rect::sized(area.left + TILE_GAP, area.top + (ROW - TILE) / 2, TILE, TILE);
        let beside = Rect { left: area.left + TILE + 14, ..*area };
        let sign_on = |strokes: &[Stroke], back: u32| {
            round(dc, &tile, 10, color(back), color(back));
            face::icon(dc, &tile.grown(-7), strokes, INK, back);
        };
        match (row, self.rules(app.page)) {
            (Row::One(at), _) => {
                let (number, rules) = &self.agents[at];
                let lit = way(app, dc, area, Action::Agent(Do::One(at)), first);
                sign_on(sign::BUBBLE, if lit { SURFACE } else { ELEVATED });
                let folders = match rules.folders.len() { 0 => "Noch kein Ordner".into(), 1 => "1 Ordner".into(), count => format!("{count} Ordner") };
                let about = match rules.targets.len() { 0 if rules.folders.is_empty() => folders, 0 => format!("{folders}, kein Netz"), 1 => format!("{folders}, 1 Ziel"), count => format!("{folders}, {count} Ziele") };
                let runs = self.programs(*number) > 0;
                let text = if runs { "Läuft" } else { "Aus" };
                let end = area.right - TILE_GAP - 28;
                let from = end - NORMAL.width(text, 14) - 2;
                write(dc, normal, Rect { left: from, right: end, ..*area }, MUTED, text, LINE | 2);
                let dot = color(if runs { tint().map_or(ON, grafik::readable) } else { CONTROL });
                round(dc, &Rect::sized(from - 16, area.top + ROW / 2 - 4, 8, 8), 4, dot, dot);
                label(dc, &beside, &rules.name, &about, end - from + 60);
            }
            (Row::Folder(at), Some(rules)) => {
                let folder = &rules.folders[at];
                app.shield.folder(dc, &tile.grown(-3));
                label(dc, &beside, file_name(&folder.path), &way_to(&folder.path), choice(area, RIGHTS[usize::from(!folder.changes)], 34).width() + 50);
            }
            (Row::Target(at), Some(rules)) => {
                let target = &rules.targets[at];
                let text = if app.page == NEW_AGENT {
                    sign_on(if target.is_near() { DEVICE } else { sign::GLOBE }, ELEVATED);
                    &beside
                } else { area };
                label(dc, text, &target.shown(), place_of(target), 40);
            }
            (Row::Asks, _) => label(dc, area, "Neue Ziele", "", 150),
            (Row::Memory, _) => label(dc, area, "Arbeitsspeicher", "Für alles zusammen, was er startet", 180),
            (Row::Empty(text), _) => write(dc, normal, Rect { left: area.left + TILE_GAP, ..*area }, MUTED, text, LINE),
            _ => {}
        }
    }
    /// Ein Name, den noch keiner der anderen hat
    fn fresh_name(&self, wanted: &str) -> String {
        let short = |most: usize| wanted.trim().chars().take(most).collect::<String>();
        let taken = |name: &str| self.agents.iter().any(|one| one.1.name.eq_ignore_ascii_case(name));
        let first = Some(short(LONGEST_NAME)).filter(|name| !name.is_empty()).unwrap_or("Agent".into());
        if !taken(&first) { first } else { (2..).map(|count| format!("{} {count}", short(LONGEST_NAME - 4))).find(|name| !taken(name)).unwrap_or(first) }
    }
}

/// Ändert den gezeigten. Bei einem neuen steht es nur hier, sonst fragt der Kernel nach, falls er damit mehr darf.
unsafe fn edit(window: u64, work: impl FnOnce(&mut Rules) -> Result<(), &'static str>) {
    let Some(app) = app(window) else { return };
    let page = &mut app.agents;
    let Some(mut rules) = page.rules(app.page).cloned() else { return };
    let old = rules.clone();
    if let Err(message) = work(&mut rules) {
        return complain(window, Err(message));
    }
    if rules != old {
        if app.page == NEW_AGENT {
            page.draft = Some(rules);
        } else {
            change(window, AGENT_SET, page.chosen, rules.write());
        }
    }
    settle(window);
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let field = app.items(&size(window)).into_iter().find(|item| item.1 == Action::Agent(what)).map(|item| item.0).unwrap_or_default();
    let page = &mut app.agents;
    let rules = page.rules(app.page).cloned();
    match what {
        Do::One(at) => {
            let Some(one) = page.agents.get(at) else { return };
            page.chosen = one.0;
            return crate::act(window, Action::Page(AGENT));
        }
        Do::Add => {
            if let Some(program) = pick::choose(window, "Agent hinzufügen") {
                if !disk::open(OWN, &format!("/neueragent \"{program}\"")) {
                    complain(window, Err("Das Fenster dafür ließ sich nicht öffnen."));
                }
            }
        }
        // Stoppen geht immer, auch wenn gerade eine Karte offen ist.
        Do::StopAll => change(window, AGENT_STOP_ALL, 0, String::new()),
        Do::Turn => {
            let (number, runs) = (page.chosen, page.programs(page.chosen) > 0);
            change(window, if runs { AGENT_STOP } else { AGENT_START }, number, String::new());
        }
        Do::Cancel => _ = PostMessageW(window, 0x10, 0, 0),
        // Die Tastatur erreicht einen Knopf auch, während die Karte noch offen ist.
        _ if app.asking => {}
        Do::AddFolder => {
            let Some(path) = places::browse(window, "In welchen Ordner darf der Agent?") else { return };
            let path = path.trim_end_matches('\\');
            return edit(window, |rules| {
                if path.len() < 4 {
                    return Err("Ein ganzes Laufwerk geht nicht. Wähle einen Ordner darin.");
                }
                // In seinem ersten arbeitet er, in den anderen sieht er meistens nur nach.
                rules.folders.push(Folder { path: path.into(), changes: rules.folders.is_empty() });
                let at = rules.folders.len() - 1;
                tidy(&mut rules.folders, at)
            });
        }
        Do::Rights(at) => {
            let Some(changes) = rules.and_then(|rules| rules.folders.get(at).map(|folder| folder.changes)) else { return };
            let Some(chosen) = choose_from(window, &field, &RIGHTS, Some(usize::from(!changes))) else { return };
            return edit(window, |rules| {
                let Some(folder) = rules.folders.get_mut(at) else { return Ok(()) };
                folder.changes = chosen == 0;
                tidy(&mut rules.folders, at)
            });
        }
        Do::DropFolder(at) => return edit(window, |rules| {
            rules.folders.remove(at);
            Ok(())
        }),
        Do::AddTarget | Do::Leave => {
            page.typing = what == Do::AddTarget;
            SetWindowTextW(page.field, wide("").as_ptr());
            let field = page.field;
            settle(window);
            SetFocus(if what == Do::AddTarget { field } else { window });
            return;
        }
        Do::Take => {
            let text = String::from_utf16_lossy(&window_text(page.field));
            let Some(target) = Target::typed(&text) else { return complain(window, Err(WRONG)) };
            page.typing = false;
            SetFocus(window);
            return edit(window, |rules| {
                if rules.targets.iter().all(|known| !known.covers(&target)) {
                    rules.targets.retain(|known| !target.covers(known));
                    rules.targets.push(target);
                }
                Ok(())
            });
        }
        Do::DropTarget(at) => return edit(window, |rules| {
            rules.targets.remove(at);
            Ok(())
        }),
        Do::Asks => {
            let Some(rules) = rules else { return };
            let Some(chosen) = choose_from(window, &field, &ASKS, Some(usize::from(!rules.asks))) else { return };
            return edit(window, |rules| {
                rules.asks = chosen == 0;
                Ok(())
            });
        }
        Do::Memory => {
            let Some(rules) = rules else { return };
            let names = MEMORIES.map(|size| memory(size * 1024));
            let Some(chosen) = choose_from(window, &field, &names.each_ref().map(|name| &name[..]), MEMORIES.iter().position(|size| size * 1024 == rules.memory)) else { return };
            return edit(window, |rules| {
                rules.memory = MEMORIES[chosen] * 1024;
                Ok(())
            });
        }
        Do::Remove => {
            let (number, Some(rules)) = (page.chosen, rules) else { return };
            let text = format!("Soll „{}“ kein Agent mehr sein? Was er gerade tut, wird beendet. Deine Dateien und sein eigener Ordner bleiben.", rules.name);
            if MessageBoxW(window, wide(&text).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6 {
                change(window, AGENT_REMOVE, number, String::new());
            }
        }
        Do::Next => {
            let Some(mut rules) = rules else { return };
            page.refresh();
            rules.name = page.fresh_name(&app.network.name(&rules.program));
            change(window, AGENT_ADD, 0, rules.write());
        }
    }
    repaint(window);
}
/// Das Fenster für einen neuen ist so hoch wie sein Inhalt. Beim Öffnen steht es in der Mitte, danach bleibt es oben, wo es ist.
unsafe fn fit(window: u64, opens: bool) {
    let Some(app) = app(window).filter(|app| app.page == NEW_AGENT) else { return };
    // GWL_STYLE, WS_MAXIMIZE
    if GetWindowLongPtrW(window, -16) as u32 & 0x100_0000 != 0 {
        return;
    }
    let (mut frame, mut work, client) = (Rect::default(), Rect::default(), size(window));
    GetWindowRect(window, &mut frame);
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let height = (app.agents.bottom(NEW_AGENT, &client, 0) + TOP + frame.height() - client.bottom).min(work.height());
    if height != frame.height() {
        let top = if opens { work.top + (work.height() - height) / 2 } else { frame.top.min(work.bottom - height) };
        // SWP_NOZORDER, SWP_NOACTIVATE
        SetWindowPos(window, 0, frame.left, top, frame.width(), height, 0x14);
    }
}
/// Neuer Stand. Was die Unterseite zeigt, gibt es vielleicht nicht mehr.
pub unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    app.hot = None;
    if !app.agents.has(app.page) {
        return crate::act(window, Action::Back);
    }
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    fit(window, false);
    scroll(window, 0);
    repaint(window);
}
pub unsafe fn changed(window: u64, status: Status, action: u32) {
    let Some(app) = app(window) else { return };
    app.asking = false;
    app.agents.refresh();
    if app.page == NEW_AGENT && status == Status::SUCCESS {
        PostMessageW(window, 0x10, 0, 0);
        return;
    }
    if is_page(app.page) {
        settle(window);
    }
    complain(window, reason(status, action).map_or(Ok(()), Err));
}
fn reason(status: Status, action: u32) -> Option<&'static str> {
    Some(match status {
        // Ein Nein auf der Karte ist kein Fehler.
        Status::SUCCESS | Status::CANCELLED => return None,
        Status::ACCESS_DENIED if action != AGENT_START => "Einen dieser Ordner kann kein Agent bekommen. Darin liegen Dateien des Systems, Einstellungen oder Schlüssel.",
        Status::ELEVATION_REQUIRED => "Das Programm verlangt Administratorrechte. Die bekommt ein Agent nie.",
        Status::INVALID_IMAGE_FORMAT => "Nur Programme (.exe) können ein Agent sein.",
        Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND => "Das Programm oder einen der Ordner gibt es nicht mehr.",
        Status::QUOTA_EXCEEDED => "Mehr Agenten gehen nicht. Entferne zuerst einen.",
        _ if action == AGENT_START => "Der Agent ließ sich nicht starten.",
        _ => "Das hat nicht geklappt.",
    })
}
pub fn is_page(page: usize) -> bool {
    (AGENTS..=NEW_AGENT).contains(&page)
}

/// Was mit einem Programm geschehen soll, das jemand als Agenten öffnen will
pub enum Opened {
    /// Es läuft schon, oder es steht da, warum nicht.
    Done,
    /// Es gibt mehrere dafür, der Benutzer sucht sich einen aus.
    Many,
    New,
}
pub unsafe fn open(path: &str) -> Opened {
    let own: Vec<u32> = read_shown(&read()).1.into_iter().filter(|one| one.1.program.eq_ignore_ascii_case(path)).map(|one| one.0).collect();
    match own[..] {
        [] => Opened::New,
        [number] => {
            let status = ask(AGENT_START, number, "");
            if let Some(message) = reason(status, AGENT_START) {
                MessageBoxW(0, wide(message).as_ptr(), wide(NEW_NAME).as_ptr(), 0x30);
            }
            Opened::Done
        }
        _ => Opened::Many,
    }
}
/// Zeigt in diesem Fenster, was ein neuer für dieses Programm bekommen soll.
pub unsafe fn begin(window: u64, program: String) {
    let Some(app) = app(window) else { return };
    app.agents.draft = Some(Rules { user: 0, name: String::new(), program, folders: Vec::new(), targets: Vec::new(), memory: USUAL_MEMORY, asks: true });
    crate::act(window, Action::Page(NEW_AGENT));
    fit(window, true);
}
