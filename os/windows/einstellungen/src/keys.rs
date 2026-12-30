// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Tastatur“ mit allen angeschlossenen und ihrem Layout, und „Layout“, wo man eins wählt
use crate::{editor::{ShellExecuteW, PROGRAM}, face, guess, look::way, network::whole, taskbar::line, *};
use client::ntdll::NyuChangeLayout;
use grafik::{sign::{self, Stroke}, Color};
use nt::{device::GEAR_USB, keyboard::{Layout, LAYOUTS}, layout::*, shortcut::{self, Act, Template}, system::SYSTEM_LAYOUTS, Status};

const TITLE: i32 = 32;
/// Breite von „Neu erkennen“
const DETECT: i32 = 124;
const FIELD: i32 = 34;
/// Höhe von „Alle anzeigen“
const MORE: i32 = 44;
/// Kommt aus dem Suchfeld über den Layouts.
pub const FIND: u64 = 12;
/// So viele stehen da, bevor jemand sucht.
const FEW: usize = 3;
/// Abstand zwischen zwei Tasten, und so viel mehr unter der obersten Reihe
const GAP: i32 = 4;
const APART: i32 = 8;
/// So breit sind alle Reihen, in Vierteln einer Taste.
const WIDE: i32 = 60;
pub const LEFT: &[Stroke] = &[Stroke::Line(&[(30, 100), (170, 100)]), Stroke::Line(&[(80, 50), (30, 100), (80, 150)])];
pub const ENTER: &[Stroke] = &[Stroke::Line(&[(165, 50), (165, 110), (35, 110)]), Stroke::Line(&[(75, 70), (35, 110), (75, 150)])];
const SHIFT: &[Stroke] = &[Stroke::Line(&[(100, 30), (170, 100), (130, 100), (130, 160), (70, 160), (70, 100), (30, 100), (100, 30)])];
const MENU: &[Stroke] = &[Stroke::Line(&[(40, 60), (160, 60)]), Stroke::Line(&[(40, 100), (160, 100)]), Stroke::Line(&[(40, 140), (160, 140)])];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Ein anderes Layout für diese Tastatur
    Board(usize),
    Remove(usize),
    /// Das Fenster aus `detect` öffnen
    Detect,
    Add,
    Pick(usize),
    /// Alle zeigen oder wieder nur wenige
    All,
    Take,
    Leave,
    Shortcuts,
    Template,
}
#[derive(Default)]
pub struct Page {
    boards: Vec<LayoutRow>,
    more: Vec<u32>,
    /// Zum Ausprobieren
    field: u64,
    /// Für welche Tastatur gerade gewählt wird, `None` = ein weiteres
    target: Option<usize>,
    pick: u32,
    /// Sucht ein Layout.
    find: u64,
    all: bool,
    /// Steht ohne Suche ganz oben.
    top: u32,
}
pub fn read() -> (Vec<LayoutRow>, Vec<u32>) {
    let words: Vec<u32> = about::ask(SYSTEM_LAYOUTS).chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).collect();
    let rows = words.chunks_exact(size_of::<LayoutRow>() / 4).map(|row| LayoutRow { kind: row[0], board: row[1], bus: row[2], layout: row[3], known: row[4] });
    let (boards, more): (Vec<_>, Vec<_>) = rows.partition(|row| row.kind == LAYOUT_BOARD);
    (boards, more.into_iter().map(|row| row.layout).collect())
}
pub fn find(id: u32) -> &'static Layout {
    Layout::find(id).unwrap_or(&LAYOUTS[0])
}

pub enum Face {
    Key(u8),
    /// Nummer (0 = ohne Kürzel) und Beschriftung
    Text(u8, &'static str),
    /// Gehaltene Taste wie in `nt::shortcut`. Ohne Text bekommt sie ihr Zeichen.
    Held(u8, &'static str),
    Sign(&'static [Stroke]),
    Nothing,
}
/// Zeichen einer gehaltenen Taste ohne Text. Auf der Starttaste steht das Logo.
pub unsafe fn held(dc: u64, area: &Rect, held: u8, ink: Color, back: Color) {
    if held == shortcut::START { face::logo(dc, area, ink, back) } else { face::icon(dc, area, SHIFT, ink, back) }
}
/// Wo welche Taste liegt
pub struct Grid {
    pub area: Rect,
    pub gap: i32,
    pub height: i32,
    /// So viel mehr unter der obersten Reihe
    pub apart: i32,
    /// Breite in Vierteln einer Taste
    pub wide: i32,
}
impl Grid {
    fn edge(&self, at: i32) -> i32 {
        self.area.left + at * (self.area.width() + self.gap) / self.wide
    }
    pub fn key(&self, row: i32, at: i32, wide: i32) -> Rect {
        let top = self.area.top + row * (self.height + self.gap) + if row > 0 { self.apart } else { 0 };
        Rect::new(self.edge(at), top, self.edge(at + wide) - self.gap, top + self.height)
    }
    /// Die Eingabetaste über zwei Reihen
    pub fn enter(&self) -> [Rect; 2] {
        let (upper, lower) = (self.key(2, 54, 6), self.key(3, 55, 5));
        [upper, Rect { top: upper.top, ..lower }]
    }
    pub fn bottom(&self) -> i32 {
        self.key(5, 0, 4).bottom
    }
}
/// Was in der untersten Reihe steht
#[derive(Clone, Copy, PartialEq)]
pub enum Bottom {
    Windows,
    /// ⌘ auf Alt, ⌥ auf der Starttaste
    Swapped,
    Straight,
    Apple,
}
impl Bottom {
    pub fn of(template: Template, apple: bool) -> Self {
        match template {
            Template::Windows => Bottom::Windows,
            _ if apple => Bottom::Apple,
            Template::Mac(true) => Bottom::Swapped,
            Template::Mac(false) => Bottom::Straight,
        }
    }
}
/// Eine Taste weniger und eine flache Eingabetaste, so sind Tastaturen in den USA und in Polen.
pub fn flat(layout: &Layout) -> bool {
    matches!(layout.id & 0xffff, 0x409 | 0x415)
}
/// Reihen von oben nach unten, Breiten in Vierteln
pub fn rows(layout: &Layout, bottom: Bottom) -> [Vec<(i32, Face)>; 6] {
    use Face::*;
    let flat = flat(layout);
    let keys = |from: u8, to: u8| (from..=to).map(|scan| (4, Key(scan)));
    let mut top = vec![(4, Text(0x1b, "Esc")), (4, Nothing)];
    for (at, name) in ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"].into_iter().enumerate() {
        if at == 4 || at == 8 {
            top.push((2, Nothing));
        }
        top.push((4, Text(0x70 + at as u8, name)));
    }
    let numbers = [(4, Key(0x29))].into_iter().chain(keys(0x02, 0x0d)).chain([(8, Sign(LEFT))]).collect();
    let mut upper: Vec<_> = [(6, Text(9, "Tab"))].into_iter().chain(keys(0x10, 0x1b)).collect();
    let mut middle: Vec<_> = [(7, Text(0, "Feststell"))].into_iter().chain(keys(0x1e, 0x28)).collect();
    let mut lower = Vec::new();
    if flat {
        upper.push((6, Key(0x2b)));
        middle.push((9, Sign(ENTER)));
        lower.push((9, Held(shortcut::SHIFT, "")));
    } else {
        // Die Eingabetaste geht über zwei Reihen und kommt zum Schluss.
        middle.push((4, Key(0x2b)));
        lower.extend([(5, Held(shortcut::SHIFT, "")), (4, Key(0x56))]);
    }
    lower.extend(keys(0x2c, 0x35).chain([(11, Held(shortcut::SHIFT, "Umschalt"))]));
    let right = if layout.has_alt_gr() { Text(0, "AltGr") } else { Held(shortcut::ALT, "Alt") };
    let (control, alt, command) = (|| Held(shortcut::CONTROL, "^ ctrl"), || Held(shortcut::ALT, "⌥ alt"), || Held(shortcut::START, "⌘ cmd"));
    let other = if layout.has_alt_gr() { Text(0, "⌥ alt") } else { alt() };
    let last = match bottom {
        Bottom::Windows => vec![(5, Held(shortcut::CONTROL, "Strg")), (5, Held(shortcut::START, "")), (5, Held(shortcut::ALT, "Alt")), (25, Text(0x20, "Leertaste")), (5, right), (5, Held(shortcut::START, "")), (5, Sign(MENU)), (5, Held(shortcut::CONTROL, "Strg"))],
        // AltGr bleibt, wo es ist, sonst fehlten @ und €.
        Bottom::Swapped => vec![(5, control()), (5, alt()), (5, command()), (25, Text(0x20, "Leertaste")), (5, if layout.has_alt_gr() { right } else { command() }), (5, alt()), (5, Sign(MENU)), (5, control())],
        Bottom::Straight => vec![(5, control()), (5, command()), (5, alt()), (25, Text(0x20, "Leertaste")), (5, right), (5, command()), (5, Sign(MENU)), (5, control())],
        Bottom::Apple => vec![(4, Text(0, "fn")), (4, control()), (5, alt()), (6, command()), (21, Text(0x20, "Leertaste")), (6, command()), (5, other), (3, Text(0x25, "←")), (3, Text(0, "↑↓")), (3, Text(0x27, "→"))],
    };
    [top, numbers, upper, middle, lower, last]
}
/// Höhe einer Taste bei dieser Breite des Bildes
fn tall(width: i32) -> i32 {
    ((width + GAP) * 4 / WIDE * 3 / 4).max(16)
}
pub fn picture_height(width: i32) -> i32 {
    6 * (tall(width) + GAP) - GAP + APART
}
/// Zeichnet eine Tastatur mit diesem Layout. Die Tasten in `marks` fallen auf.
pub unsafe fn picture(font: u64, dc: u64, area: &Rect, layout: &Layout, marks: &[u8]) {
    let grid = Grid { area: *area, gap: GAP, height: tall(area.width()), apart: APART, wide: WIDE };
    let cap = |key: &Rect| round(dc, key, 5, color(SURFACE), color(BORDER));
    let middle = |key: &Rect| Rect::sized((key.left + key.right) / 2 - 7, (key.top + key.bottom) / 2 - 7, 14, 14);
    for (row, keys) in (0..).zip(rows(layout, Bottom::Windows)) {
        let mut at = 0;
        for (wide, face) in keys {
            let key = grid.key(row, at, wide);
            at += wide;
            let marked = matches!(face, Face::Key(scan) if marks.contains(&scan));
            let text = match face {
                Face::Nothing => continue,
                Face::Held(held, "") => {
                    cap(&key);
                    self::held(dc, &middle(&key), held, MUTED, SURFACE);
                    continue;
                }
                Face::Text(_, text) | Face::Held(_, text) => text.into(),
                Face::Key(scan) => guess::printed(layout, scan, false).map_or_else(String::new, String::from),
                Face::Sign(strokes) => {
                    cap(&key);
                    face::icon(dc, &middle(&key), strokes, MUTED, SURFACE);
                    continue;
                }
            };
            if marked { round(dc, &key, 5, color(ACCENT), color(ACCENT)) } else { cap(&key) }
            if measure(font, &text.encode_utf16().collect::<Vec<_>>())[0] <= key.width() - 2 {
                write(dc, font, key, if marked { ON_ACCENT } else { MUTED }, &text, LINE | 1);
            }
        }
    }
    if !flat(layout) {
        let [upper, lower] = grid.enter();
        cap(&upper);
        cap(&lower);
        // Dazwischen gehört keine Linie.
        fill(dc, &Rect::new(lower.left, upper.top + 1, lower.left + 1, upper.bottom - 1), color(SURFACE));
        face::icon(dc, &middle(&lower), ENTER, MUTED, SURFACE);
    }
}
/// Alles auf der ersten Seite
struct Places {
    boards: Vec<Rect>,
    picture: Rect,
    card: Rect,
    field: Rect,
    more: Vec<Rect>,
    /// Führt zu den Tastenkürzeln.
    shortcuts: Rect,
    template: Rect,
}
impl Page {
    pub fn shown(&self) -> Option<usize> {
        self.target
    }
    pub fn show(&mut self, board: Option<usize>) {
        self.target = board;
    }
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), wide("").as_ptr(), 0x4401_0080, 0, 0, 10, 10, window, 1, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 200, 0);
        SendMessageW(field, 0x1501, 1, wide("Zum Ausprobieren hier tippen").as_ptr() as i64);
        let find = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIND, 0, 0);
        SendMessageW(find, 0x30, GetStockObject(17), 0);
        SendMessageW(find, 0xc5, 60, 0);
        SendMessageW(find, 0x1501, 1, wide("Sprache oder Land suchen").as_ptr() as i64);
        Page { field, find, ..Page::default() }
    }
    pub unsafe fn open(&mut self, page: usize) {
        self.refresh();
        if page == LAYOUT {
            self.target = self.target.filter(|&at| at < self.boards.len());
            self.pick = match self.target {
                Some(at) => self.boards[at].layout,
                None => self.open_to().next().map_or(0, |layout| layout.id),
            };
            (self.top, self.all) = (self.pick, false);
            SetWindowTextW(self.find, wide("").as_ptr());
        } else {
            SetWindowTextW(self.field, wide("").as_ptr());
        }
    }
    /// Hat jemand eine Tastatur an- oder abgesteckt?
    pub fn refresh(&mut self) -> bool {
        let same = |one: &LayoutRow, two: &LayoutRow| (one.board, one.bus, one.layout, one.known & !LAYOUT_LAST) == (two.board, two.bus, two.layout, two.known & !LAYOUT_LAST);
        let (boards, more) = read();
        let changed = more != self.more || boards.len() != self.boards.len() || !boards.iter().zip(&self.boards).all(|(one, two)| same(one, two));
        (self.boards, self.more) = (boards, more);
        changed
    }
    /// Zur Wahl steht alles, als weiteres nur, was noch fehlt.
    fn open_to(&self) -> impl Iterator<Item = &'static Layout> + '_ {
        LAYOUTS.iter().filter(|layout| self.target.is_some() || !self.more.contains(&layout.id))
    }
    fn searched(&self) -> String {
        String::from_utf16_lossy(&unsafe { window_text(self.find) }).trim().to_lowercase()
    }
    /// Was gerade dasteht: die Treffer, alle, oder das gewählte und ein paar häufige
    fn choices(&self) -> Vec<&'static Layout> {
        let wanted = self.searched();
        if !wanted.is_empty() {
            let fits = |layout: &&Layout| {
                let all = format!("{} {} {}", layout.name, layout.kind, layout.short).to_lowercase();
                wanted.split_whitespace().all(|word| all.contains(word))
            };
            let mut found: Vec<_> = self.open_to().filter(fits).collect();
            // Zuerst, was so heißt. Bei „usa“ steht sonst Dvorak oben.
            found.sort_by_key(|layout| !wanted.split_whitespace().all(|word| layout.name.to_lowercase().contains(word)));
            return found;
        }
        if self.all {
            return self.open_to().collect();
        }
        const COMMON: [u32; 3] = [0x407, 0x409, 0x809];
        let top = self.open_to().filter(|layout| layout.id == self.top);
        top.chain(self.open_to().filter(|layout| layout.id != self.top && COMMON.contains(&layout.id))).take(FEW).collect()
    }
    pub fn is_find(&self, field: u64) -> bool {
        field == self.find
    }
    /// Zu wenige, um etwas wegzulassen
    fn has_all(&self) -> bool {
        self.open_to().count() > FEW && self.searched().is_empty()
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let first = whole(client, HEAD - scroll, RULE);
        let inner = first.width() - 2 * TILE_GAP;
        let picture = Rect::sized(first.left + TILE_GAP, first.bottom + 14, inner, if self.boards.is_empty() { -14 } else { picture_height(inner) });
        let below = |at: i32| Rect::sized(first.left, picture.bottom + if self.boards.is_empty() { 0 } else { 14 } + RULE * at, first.width(), RULE);
        let boards: Vec<Rect> = [first].into_iter().chain((0..self.boards.len().saturating_sub(1)).map(|at| below(at as i32))).collect();
        let card = Rect { bottom: below(boards.len() as i32 - 1).top, ..first };
        let field = whole(client, card.bottom + 14, FIELD);
        let more: Vec<Rect> = (0..=self.more.len()).map(|at| whole(client, field.bottom + look::REST + TITLE + RULE * at as i32, RULE)).collect();
        let shortcuts = whole(client, more[self.more.len()].bottom + look::REST + TITLE, RULE);
        let template = shortcuts.moved(0, RULE);
        Places { boards, picture, card, field, more, shortcuts, template }
    }
    /// Auf „Layout“: die Karte mit der Auswahl unter dem Suchfeld, das Bild darunter und die Knöpfe
    fn picking(&self, client: &Rect, scroll: i32) -> (Rect, Rect, [Rect; 2]) {
        let rows = self.choices().len().max(1) as i32;
        let list = whole(client, HEAD + FIELD + 12 - scroll, RULE * rows + if self.has_all() { MORE } else { 0 });
        let card = whole(client, list.bottom + 14, picture_height(list.width() - 2 * TILE_GAP) + 2 * TILE_GAP);
        let take = Rect::sized(card.right - 116, card.bottom + 14, 116, 32);
        (list, card, [take.moved(-124, 0), take])
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        if page == LAYOUT { self.picking(client, scroll).2[0].bottom } else { self.places(client, scroll).template.bottom }
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let mut items = Vec::new();
        if page == LAYOUT {
            let (list, _, [leave, take]) = self.picking(client, scroll);
            items.extend((0..self.choices().len()).map(|at| (Rect::sized(list.left, list.top + RULE * at as i32, list.width(), RULE), Do::Pick(at))));
            items.extend(self.has_all().then(|| (Rect { top: list.bottom - MORE, ..list }, Do::All)));
            items.extend([(leave, Do::Leave), (take, Do::Take)]);
        } else {
            let places = self.places(client, scroll);
            items.extend((!self.boards.is_empty()).then(|| (Rect::sized(places.card.right - DETECT, places.field.top, DETECT, FIELD), Do::Detect)));
            items.extend(places.boards.iter().take(self.boards.len()).enumerate().map(|(at, row)| (*row, Do::Board(at))));
            let button = |row: &Rect| Rect::sized(row.right - TILE_GAP - 110, row.top + 14, 110, 32);
            items.extend(places.more.iter().take(self.more.len()).enumerate().map(|(at, row)| (button(row), Do::Remove(at))));
            if self.more.len() < LAYOUTS.len() {
                items.push((button(&places.more[self.more.len()]), Do::Add));
            }
            items.extend([(places.shortcuts, Do::Shortcuts), (places.template, Do::Template)]);
        }
        items.into_iter().map(|(area, what)| (area, Action::Keys(what))).collect()
    }
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let field = self.places(client, scroll).field;
        SetWindowPos(self.field, 0, field.left, field.top, field.width() - DETECT - 8, field.height(), if shown && page == KEYS { 0x54 } else { 0x94 });
        let find = whole(client, HEAD - scroll, FIELD);
        SetWindowPos(self.find, 0, find.left, find.top, find.width(), find.height(), if shown && page == LAYOUT { 0x54 } else { 0x94 });
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let items = self.items(app.page, client, app.scroll);
        if app.page == LAYOUT {
            let (list, card, _) = self.picking(client, app.scroll);
            crate::card(dc, &list);
            let choices = self.choices();
            if choices.is_empty() {
                write(dc, GetStockObject(17), Rect { left: list.left + TILE_GAP, ..list }, MUTED, "Nichts gefunden", LINE);
            }
            for (at, (layout, (row, action))) in choices.into_iter().zip(&items).enumerate() {
                if at > 0 {
                    line(dc, row);
                }
                label(dc, row, layout.name, layout.kind, 40);
                app.radio(dc, row, *action, layout.id == self.pick);
            }
            crate::card(dc, &card);
            picture(app.small, dc, &card.grown(-TILE_GAP), find(self.pick), &[]);
            for (area, action) in items {
                match action {
                    Action::Keys(Do::Leave) => app.button(dc, &area, action, "Abbrechen"),
                    Action::Keys(Do::All) => {
                        if app.hot == Some(action) || app.keys && app.focus == action {
                            round(dc, &area.grown(-4), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
                        } else {
                            line(dc, &area);
                        }
                        write(dc, GetStockObject(17), Rect { left: area.left + TILE_GAP, ..area }, INK, if self.all { "Weniger anzeigen" } else { "Alle anzeigen" }, LINE);
                    }
                    Action::Keys(Do::Take) => {
                        let back = if app.hot == Some(action) || app.keys && app.focus == action { MUTED } else { ACCENT };
                        round(dc, &area, CONTROL_RADIUS, color(back), color(back));
                        write(dc, GetStockObject(17), area, ON_ACCENT, "Übernehmen", LINE | 1);
                    }
                    _ => {}
                }
            }
            return;
        }
        let places = self.places(client, app.scroll);
        crate::card(dc, &places.card);
        if self.boards.is_empty() {
            label(dc, &places.boards[0], "Keine Tastatur gefunden", "Sobald eine angeschlossen ist, steht sie hier", 0);
        }
        for (at, (board, row)) in self.boards.iter().zip(&places.boards).enumerate() {
            let lit = way(app, dc, row, Action::Keys(Do::Board(at)), at == 0);
            let tile = Rect::sized(row.left + TILE_GAP, row.top + (row.height() - 36) / 2, 36, 36);
            let back = if lit { BORDER } else { ELEVATED };
            round(dc, &tile, 10, color(back), color(back));
            face::icon(dc, &tile.grown(-8), sign::KEYBOARD, INK, back);
            let name = if board.bus == GEAR_USB { "USB-Tastatur" } else { "Eingebaute Tastatur" };
            let mut about = String::from(match board.known {
                known if known & LAYOUT_KNOWN != 0 => "Von dir gewählt",
                known if known & LAYOUT_SAID != 0 => "Von selbst erkannt",
                _ => "Noch nichts gewählt",
            });
            // Sonst wüsste niemand, welche gemeint ist.
            if self.boards.iter().filter(|other| other.bus == GEAR_USB).count() > 1 && board.bus == GEAR_USB {
                about = format!("{about}, Kennung {:04x}:{:04x}", board.board & 0xffff, board.board >> 16);
            }
            let layout = find(board.layout).name;
            let width = grafik::NORMAL.width(layout, 14) + 2;
            label(dc, &Rect { left: row.left + 48, ..*row }, name, &about, width + 36);
            write(dc, GetStockObject(17), Rect { left: row.right - TILE_GAP - 28 - width, right: row.right - TILE_GAP - 28, ..*row }, MUTED, layout, LINE | 2);
            if at == 0 {
                picture(app.small, dc, &places.picture, find(board.layout), &[]);
            }
        }
        let last = places.more[self.more.len()];
        write(dc, section, Rect { top: places.more[0].top - TITLE, bottom: places.more[0].top - 6, ..last }, INK, "Weitere Layouts", LINE);
        crate::card(dc, &places.more[0].join(&last));
        places.more[1..].iter().for_each(|row| line(dc, row));
        for (row, id) in places.more.iter().zip(&self.more) {
            label(dc, row, find(*id).name, "", 120);
        }
        let how = client::shortcuts::text(Act::Layout).map_or_else(|| "Zum Wechseln ist kein Kürzel eingestellt".into(), |keys| format!("Mit {keys} wechseln"));
        label(dc, &last, &how, "Gilt bis zum Ausschalten, auch beim Anmelden", 120);
        let below = places.shortcuts;
        write(dc, section, Rect { top: below.top - TITLE, bottom: below.top - 6, ..below }, INK, "Bedienung", LINE);
        crate::card(dc, &below.join(&places.template));
        way(app, dc, &below, Action::Keys(Do::Shortcuts), true);
        label(dc, &below, "Tastenkürzel", "Alle ansehen und selbst umlegen", 36);
        let (row, name) = (places.template, crate::template::name(client::shortcuts::Shortcuts::read().0));
        way(app, dc, &row, Action::Keys(Do::Template), false);
        let width = grafik::NORMAL.width(name, 14) + 2;
        label(dc, &row, "Vorlage", "Griffe wie bei Windows oder macOS", width + 36);
        write(dc, GetStockObject(17), Rect { left: row.right - TILE_GAP - 28 - width, right: row.right - TILE_GAP - 28, ..row }, MUTED, name, LINE | 2);
        for (area, action) in items {
            match action {
                Action::Keys(Do::Remove(_)) => app.button(dc, &area, action, "Entfernen"),
                Action::Keys(Do::Detect) => app.button(dc, &area, action, "Neu erkennen"),
                Action::Keys(Do::Add) => app.button(dc, &area, action, "Hinzufügen"),
                _ => {}
            }
        }
    }
}
unsafe fn change(action: u32, board: u32, layout: u32) -> Result<(), &'static str> {
    match NyuChangeLayout(action, board, layout) {
        Status::SUCCESS => Ok(()),
        _ => Err("Das Layout ließ sich nicht speichern."),
    }
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.keyboards;
    let mut result = Ok(());
    match what {
        Do::Board(at) => {
            page.target = Some(at);
            return crate::act(window, Action::Page(LAYOUT));
        }
        Do::Add => {
            page.target = None;
            return crate::act(window, Action::Page(LAYOUT));
        }
        Do::Detect => {
            ShellExecuteW(0, wide("open").as_ptr(), wide(PROGRAM).as_ptr(), wide("/erkennen").as_ptr(), null(), 1);
            return;
        }
        Do::Shortcuts => return crate::act(window, Action::Page(KEYMAP)),
        Do::Template => return crate::act(window, Action::Page(TEMPLATE)),
        Do::Leave => return crate::act(window, Action::Back),
        Do::Pick(at) => {
            page.pick = page.choices().get(at).map_or(page.pick, |layout| layout.id);
            // Aus der langen Liste kommt es nach oben, sonst stünden Bild und Knöpfe weit darunter.
            if page.all && page.searched().is_empty() {
                (page.all, page.top) = (false, page.pick);
                return settle(window, Do::Pick(0));
            }
        }
        Do::All => {
            page.all = !page.all;
            return settle(window, Do::All);
        }
        Do::Remove(at) => {
            if let Some(&id) = page.more.get(at) {
                result = change(LAYOUT_REMOVE, 0, id);
            }
            page.refresh();
        }
        Do::Take => {
            result = match page.target.map(|at| page.boards.get(at)) {
                Some(Some(board)) => change(LAYOUT_SET, board.board, page.pick),
                // Gerade abgesteckt
                Some(None) => Err("Diese Tastatur ist nicht mehr angeschlossen."),
                None => change(LAYOUT_ADD, 0, page.pick),
            };
            crate::act(window, Action::Back);
        }
    }
    let Some(app) = crate::app(window) else { return };
    app.arrange(window, &size(window));
    scroll(window, 0);
    repaint(window);
    complain(window, result);
}
/// Die Liste ist jetzt länger oder kürzer. `focus`: wo die Tastatur steht, wenn sie benutzt wird
unsafe fn settle(window: u64, focus: Do) {
    let Some(app) = app(window) else { return };
    (app.hot, app.focus, app.scroll) = (None, Action::Keys(focus), 0);
    app.arrange(window, &size(window));
    scroll(window, 0);
    repaint(window);
}
/// Im Suchfeld steht etwas anderes. Gewählt ist immer etwas, das dasteht.
pub unsafe fn found(window: u64) {
    let Some(app) = app(window) else { return };
    let page = &mut app.keyboards;
    let choices = page.choices();
    if app.page != LAYOUT || choices.is_empty() {
        return repaint(window);
    }
    if !choices.iter().any(|layout| layout.id == page.pick) {
        page.pick = choices[0].id;
    }
    settle(window, Do::Pick(0));
}
/// Von der Suche in die Liste. `take`: gleich das erste wählen
pub unsafe fn leave_find(window: u64, take: bool) {
    let Some(app) = app(window) else { return };
    let any = !app.keyboards.choices().is_empty();
    (app.keys, app.focus) = (true, Action::Keys(if !any { Do::Leave } else if take { Do::Take } else { Do::Pick(0) }));
    SetFocus(window);
    repaint(window);
}
