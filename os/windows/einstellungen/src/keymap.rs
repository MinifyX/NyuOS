// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Tastenkürzel“: die eigene Tastatur mit allem, was darauf liegt, und dasselbe als Liste. Umgelegt wird im Fenster aus `rebind`.
use crate::{editor::{ShellExecuteW, PROGRAM}, face, keys::{self, Grid}, network::whole, taskbar::{self, line}, *};
use client::{ntdll::NyuChangeShortcut, shortcuts::{is_apple, layout, Shortcuts}};
use grafik::{sign::{self, Stroke}, NORMAL};
use nt::{keyboard::{number, Layout, LAYOUTS}, shortcut::{self, about, Act, Group, Key, Keys, Template, What, ACTIONS, ALT, CONTROL, INSIDE, SHIFT, START}, Status};

pub const FIND: u64 = 10;
const ROW: i32 = 44;
const CHIP: i32 = 32;
/// Ab dieser Breite steht auf den Tasten Text statt eines Zeichens, und ab dieser passt auch der Block daneben noch.
const NAMED: i32 = 900;
const BESIDE: i32 = 1200;
/// So viele stehen in der Liste, bevor man alle zeigt.
const FEW: usize = 6;
/// Ebenen in dieser Reihenfolge, andere kommen dahinter.
const LAYERS: [u8; 5] = [START, START | SHIFT, CONTROL | SHIFT, ALT, CONTROL];
const MAC_LAYERS: [u8; 5] = [START, START | SHIFT, START | CONTROL, START | ALT, CONTROL];
/// Wo ein Kürzel gilt, in dieser Reihenfolge auch in der Auswahl
const SCOPES: [(Option<Group>, &str); 5] = [(None, "Überall gültig"), (Some(Group::Console), "In der Konsole"), (Some(Group::Explorer), "In „Dateien“"), (Some(Group::Watch), "Im Systemmonitor"), (Some(Group::Setup), "In den Einstellungen")];
/// Was fast jedes Programm selbst auswertet
const FIXED: [(u8, &str, &str); 5] = [(b'C', "Kopieren", "Kopieren"), (b'X', "Ausschneiden", "Aus-\nschneiden"), (b'V', "Einfügen", "Einfügen"), (b'Z', "Rückgängig", "Rück-\ngängig"), (b'A', "Alles auswählen", "Alles\nwählen")];
/// Tasten neben dem großen Feld: Reihe, Stelle, Nummer, Beschriftung
const BLOCK: [(i32, i32, u8, &str); 13] = [(0, 61, 0x2c, "Druck"), (0, 65, 0, "Rollen"), (0, 69, 0, "Pause"), (1, 61, 0x2d, "Einfg"), (1, 65, 0x24, "Pos1"), (1, 69, 0x21, "Bild ↑"),
    (2, 61, 0x2e, "Entf"), (2, 65, 0x23, "Ende"), (2, 69, 0x22, "Bild ↓"), (4, 65, 0x26, "↑"), (5, 61, 0x25, "←"), (5, 65, 0x28, "↓"), (5, 69, 0x27, "→")];

const CLIP: &[Stroke] = &[Stroke::Line(&[(50, 50), (150, 50), (150, 170), (50, 170), (50, 50)]), Stroke::Line(&[(78, 34), (122, 34), (122, 64), (78, 64), (78, 34)])];
const GLASS: &[Stroke] = &[Stroke::Arc((88, 88), 50, 0, 360), Stroke::Line(&[(126, 126), (166, 166)])];
const FOLDER: &[Stroke] = &[Stroke::Line(&[(30, 50), (80, 50), (98, 70), (170, 70), (170, 155), (30, 155), (30, 50)])];
const PULSE: &[Stroke] = &[Stroke::Line(&[(20, 105), (60, 105), (82, 45), (116, 160), (136, 105), (180, 105)])];
const WINDOW: &[Stroke] = &[Stroke::Line(&[(35, 45), (165, 45), (165, 155), (35, 155), (35, 45)]), Stroke::Line(&[(35, 78), (165, 78)])];
const SMALL: &[Stroke] = &[Stroke::Line(&[(45, 140), (155, 140)])];
const CROSS: &[Stroke] = &[Stroke::Line(&[(55, 55), (145, 145)]), Stroke::Line(&[(145, 55), (55, 145)])];
const PERSON: &[Stroke] = &[Stroke::Dot((100, 40), 16), Stroke::Line(&[(45, 75), (100, 86), (155, 75)]), Stroke::Line(&[(100, 86), (100, 120), (72, 170)]), Stroke::Line(&[(100, 120), (128, 170)])];
const LEFT: &[Stroke] = &[Stroke::Line(&[(165, 100), (35, 100)]), Stroke::Line(&[(85, 50), (35, 100), (85, 150)])];
const RIGHT: &[Stroke] = &[Stroke::Line(&[(35, 100), (165, 100)]), Stroke::Line(&[(115, 50), (165, 100), (115, 150)])];
const UP: &[Stroke] = &[Stroke::Line(&[(100, 165), (100, 35)]), Stroke::Line(&[(50, 85), (100, 35), (150, 85)])];
const DOWN: &[Stroke] = &[Stroke::Line(&[(100, 35), (100, 165)]), Stroke::Line(&[(50, 115), (100, 165), (150, 115)])];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Layer(u8),
    Scope,
    /// Zur Seite „Vorlage“
    Template,
    Key(u8),
    Row(usize),
    Change,
    Off,
    Assign,
    All,
    Reset,
}
/// Was auf einer Taste liegt
#[derive(Clone, Copy, PartialEq)]
enum Entry<'a> {
    Act(Act),
    Program(&'a str),
    Fixed(&'static str, &'static str),
}
/// Farbe einer Gruppe, eigene Programme haben ihre eigene.
pub fn ink(what: What) -> u32 {
    match what {
        What::Act(act) => match about(act).group {
            Group::System => 0x2f8fe0,
            Group::Windows => 0x1f9d76,
            _ => 0xe58a2b,
        },
        _ => 0x8a5ce6,
    }
}
pub fn sign(what: What) -> &'static [Stroke] {
    let What::Act(act) = what else { return WINDOW };
    match act {
        Act::Lock => sign::LOCK,
        Act::News => sign::BELL,
        Act::Control | Act::Settings | Act::Tray => sign::SLIDERS,
        Act::Clips => CLIP,
        Act::Layout => sign::KEYBOARD,
        Act::Search | Act::FileFind | Act::FileCommands | Act::MonitorFind | Act::MonitorFilter | Act::SettingsFind => GLASS,
        Act::Files | Act::FileFolder | Act::FileStart | Act::FileAddress | Act::FilePath => FOLDER,
        Act::Access => PERSON,
        Act::Monitor => PULSE,
        Act::HideAll => sign::SCREEN,
        Act::MinimizeAll | Act::Minimize | Act::Hide => SMALL,
        Act::Left | Act::ScreenLeft | Act::LastTab | Act::FileLast | Act::FileBack => LEFT,
        Act::Right | Act::ScreenRight | Act::NextTab | Act::FileNext | Act::FileForward | Act::FileCopy | Act::FileMove => RIGHT,
        Act::Up | Act::FileUp => UP,
        Act::Down => DOWN,
        Act::Switch | Act::Window(_) => WINDOW,
        Act::Close | Act::Quit | Act::CloseTab | Act::FileClose => CROSS,
        Act::NewTab | Act::FileTab => sign::PLUS,
        Act::FileWindow | Act::FileSplit => WINDOW,
        _ => sign::MORE,
    }
}
/// Name eines Programms aus seinem Pfad
pub fn program(path: &str) -> &str {
    let file = path.rsplit('\\').next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |parts| parts.0)
}
/// So kurz, dass es auf eine Taste passt
fn short(entry: Entry) -> String {
    let act = match entry {
        Entry::Fixed(_, short) => return short.into(),
        Entry::Program(path) => return program(path).into(),
        Entry::Act(act) => act,
    };
    match act {
        Act::News => "Mittei-\nlungen",
        Act::Control => "Kontroll-\nzentrum",
        Act::Tray => "Hinter-\ngrund",
        Act::Clips => "Zwischen-\nablage",
        Act::Settings => "Einstel-\nlungen",
        Act::Access => "Bedien.-\nhilfen",
        Act::Monitor => "Monitor",
        Act::HideAll => "Desktop\nzeigen",
        Act::MinimizeAll => "Alle klein",
        Act::Left | Act::ScreenLeft => "Links",
        Act::Right | Act::ScreenRight => "Rechts",
        Act::Up => "Groß",
        Act::Down => "Klein",
        Act::Switch => "Fenster\nwechseln",
        Act::Close => "Fenster\nzu",
        Act::Quit => "Beenden",
        Act::Minimize => "Klein",
        Act::Hide => "Aus-\nblenden",
        Act::NewTab => "Neuer\nTab",
        Act::CloseTab => "Tab zu",
        Act::NextTab => "Tab vor",
        Act::LastTab => "Tab zurück",
        Act::Window(at) => return format!("Fenster {}", at + 1),
        Act::FilePath => "Pfad\nkopieren",
        Act::FileFolder => "Neuer\nOrdner",
        Act::FileTab => "Neuer\nTab",
        Act::FileClose => "Tab zu",
        Act::FileNext => "Tab vor",
        Act::FileLast => "Tab zurück",
        Act::FileWindow => "Neues\nFenster",
        Act::FileRename => "Umbe-\nnennen",
        Act::FileSplit => "Zwei\nOrdner",
        Act::FileCopy => "Hinüber-\nkopieren",
        Act::FileMove => "Hinüber-\nschieben",
        Act::FileHidden => "Verstecktes",
        Act::FileAddress => "Pfad",
        Act::FileSmall => "Kleine\nKacheln",
        Act::FileMedium => "Mittlere\nKacheln",
        Act::FileLarge => "Große\nKacheln",
        Act::FileStart => "Startseite",
        Act::FileUp => "Darüber",
        Act::FileFind | Act::SettingsFind => "Suchen",
        Act::FileCommands => "Befehl\nsuchen",
        Act::MonitorFind => "Überall\nsuchen",
        Act::MonitorFilter => "In Liste\nsuchen",
        act => about(act).name,
    }.into()
}
fn title_of(entry: Entry<'_>) -> &str {
    match entry {
        Entry::Act(act) => about(act).name,
        Entry::Program(path) => program(path),
        Entry::Fixed(name, _) => name,
    }
}
fn held_name(template: Template, held: u8) -> String {
    let names: Vec<&str> = template.held().iter().filter(|one| held & one.0 != 0).map(|one| one.1).collect();
    if names.is_empty() { "Einzelne Tasten".into() } else { names.join(if template.is_mac() { "" } else { "+" }) }
}

pub struct Page {
    known: Shortcuts,
    layout: &'static Layout,
    apple: bool,
    /// `None`: überall
    scope: Option<Group>,
    /// Gewählte Ebene, und die, die gerade jemand gedrückt hält
    layer: u8,
    pressed: Option<u8>,
    chosen: u8,
    all: bool,
    pub find: u64,
    /// Beschriftung der Tasten und was darauf liegt
    fonts: [u64; 2],
}
struct Places {
    chips: Vec<(Rect, u8, String, String)>,
    scope: Rect,
    template: Rect,
    /// Ganz rechts daneben, wenn dort noch Platz ist
    legend: Option<Rect>,
    grid: Grid,
    detail: Rect,
    title: Rect,
    find: Rect,
    reset: Option<Rect>,
    rows: Vec<Rect>,
    card: Rect,
    more: Option<Rect>,
}
/// Eine Zeile der Liste. Ohne Tasten hat die Aktion gerade kein Kürzel.
type Line<'a> = (Option<Keys>, Entry<'a>);

impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let find = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIND, 0, 0);
        SendMessageW(find, 0x30, GetStockObject(17), 0);
        SendMessageW(find, 0x1501, 1, wide("Aktion suchen").as_ptr() as i64);
        Page { known: Shortcuts::default(), layout: &LAYOUTS[0], apple: false, scope: None, layer: START, pressed: None, chosen: b'E', all: false, find, fonts: [font(13, 600), font(12, 400)] }
    }
    pub unsafe fn open(&mut self) {
        (self.scope, self.layer, self.chosen, self.all, self.pressed) = (None, START, b'E', false, None);
        SetWindowTextW(self.find, wide("").as_ptr());
        self.refresh();
    }
    pub fn refresh(&mut self) -> bool {
        let (known, layout, apple) = (Shortcuts::read(), layout(), is_apple());
        let changed = known != self.known || layout.id != self.layout.id || apple != self.apple;
        (self.known, self.layout, self.apple) = (known, layout, apple);
        changed
    }
    /// Der Kernel sagt, was gerade gehalten wird.
    pub fn held(&mut self, held: u8) {
        self.pressed = (held != 0).then_some(held);
    }
    fn now(&self) -> u8 {
        self.pressed.unwrap_or(self.layer)
    }
    /// Damit kopiert man.
    fn command(&self) -> u8 {
        if self.known.0.is_mac() { START } else { CONTROL }
    }
    fn is_console(&self) -> bool {
        self.scope == Some(Group::Console)
    }
    /// Dieselben Tasten mit dem Bit des gezeigten Programms. Was überall gilt, geht dort vor.
    fn real(&self, keys: Keys) -> Keys {
        let bit = self.scope.map_or(0, Group::inside);
        let inside = self.known.inner(keys, bit);
        if bit != 0 && self.known.is_free(keys) && (self.known.on(inside) != What::Nothing || inside.is_usable(false)) { inside } else { keys }
    }
    /// `keys` ist ohne das Bit des Programms, wie alles, was die Seite zeigt.
    fn on(&self, keys: Keys) -> Option<Entry<'_>> {
        match self.known.on(self.real(keys)) {
            // Was nur in der Konsole gilt, steht auch nur dort.
            What::Act(act) if about(act).group == Group::Console && !self.is_console() => None,
            What::Act(act) => Some(Entry::Act(act)),
            What::Program(path) => Some(Entry::Program(path)),
            What::Nothing if keys.held == self.command() && !self.is_console() => FIXED.iter().find(|one| one.0 == keys.code).map(|one| Entry::Fixed(one.1, one.2)),
            What::Nothing => None,
        }
    }
    fn entries(&self) -> Vec<(Keys, Entry<'_>)> {
        let fixed = FIXED.iter().map(|one| Keys { held: self.command(), code: one.0 });
        self.known.all().into_iter().map(|one| (one.0, self.known.shown(one.0))).map(|one| (one.0, Keys { held: one.1.held & !INSIDE, ..one.1 })).filter(|one| self.real(one.1) == one.0).map(|one| one.1).chain(fixed).filter_map(|keys| Some((keys, self.on(keys)?))).collect()
    }
    /// Ebenen, auf denen etwas liegt, und wie viel
    fn layers(&self) -> Vec<(u8, usize)> {
        let all = self.entries();
        let mut layers: Vec<u8> = if self.known.0.is_mac() { MAC_LAYERS } else { LAYERS }.into();
        for held in all.iter().map(|one| one.0.held).chain([self.now()]) {
            if !layers.contains(&held) {
                layers.push(held);
            }
        }
        let count = |held: u8| all.iter().filter(|one| one.0.held == held).count();
        // In einem Programm nur, wo es selbst etwas hat
        let fits = |held: u8| if self.scope.is_some() { all.iter().any(|one| one.0.held == held && matches!(one.1, Entry::Act(act) if Some(about(act).group) == self.scope)) } else { count(held) > 0 };
        layers.into_iter().filter(|&held| fits(held) || held == self.now()).map(|held| (held, count(held))).collect()
    }
    /// Beim Suchen alles, was passt, sonst nur diese Ebene
    fn lines(&self) -> Vec<Line<'_>> {
        let wanted = String::from_utf16_lossy(&unsafe { window_text(self.find) }).trim().to_lowercase();
        let entries = self.entries();
        if wanted.is_empty() {
            return entries.into_iter().filter(|one| one.0.held == self.now()).map(|(keys, entry)| (Some(keys), entry)).collect();
        }
        let without = ACTIONS.iter().map(|one| one.act).filter(|&act| self.known.of(act).is_none() && (about(act).group.inside() == 0 && about(act).group != Group::Console || Some(about(act).group) == self.scope)).map(|act| (None, Entry::Act(act)));
        entries.iter().map(|&(keys, entry)| (Some(keys), entry)).chain(without).filter(|one| title_of(one.1).to_lowercase().contains(&wanted)).collect()
    }
    fn is_searching(&self) -> bool {
        unsafe { GetWindowTextLengthW(self.find) > 0 }
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let first = whole(client, HEAD - scroll, CHIP);
        let (mut x, mut y) = (first.left, first.top);
        let mut place = |width: i32, gap: i32| {
            if x > first.left && x + gap + width > first.right {
                (x, y) = (first.left, y + CHIP + 8);
            } else {
                x += gap;
            }
            x += width;
            Rect::sized(x - width, y, width, CHIP)
        };
        let chips = self.layers().into_iter().map(|(held, count)| {
            let (name, count) = (held_name(self.known.0, held), format!("{count}"));
            (place(NORMAL.width(&name, 14) + NORMAL.width(&count, 13) + 34, 0), held, name, count)
        }).collect();
        let scope = place(NORMAL.width(self.scope(), 14) + 48, 12);
        let template = place(NORMAL.width(&self.template(), 14) + 48, 8);
        let legend = (first.right - template.right > 380 && template.top == first.top).then_some(Rect { left: template.right + 20, right: first.right, ..template });
        let (named, beside) = (first.width() >= NAMED, first.width() >= BESIDE);
        let (gap, wide) = (if named { 6 } else { 5 }, if beside { 73 } else { 60 });
        let unit = (first.width() + gap) * 4 / wide;
        let grid = Grid { area: Rect { top: template.bottom + 18, ..first }, gap, height: if named { 62.min(unit - gap) } else { (unit + 1).min(54) }, apart: if named { 18 } else { 10 }, wide };
        let detail = whole(client, grid.bottom() + 18, RULE);
        let changed = self.known.is_changed();
        let title = whole(client, detail.bottom + 18, CHIP);
        let split = first.width() < 560;
        let right = if changed { first.right - 146 } else { first.right };
        // Neben dem Titel der Seite, wenn dort Platz ist, sonst über der Liste
        let above = first.width() >= 620;
        let line = if above { Rect::sized(first.left, 21 - scroll, first.width(), CHIP) } else { title };
        let find = if split { Rect::new(first.left, title.bottom + 6, right, title.bottom + 6 + CHIP) } else { Rect { left: right - if first.width() >= NAMED { 220 } else { 180 }, right, ..line } };
        let reset = changed.then(|| Rect { left: first.right - 138, right: first.right, ..find });
        let columns = if first.width() >= NAMED { 3 } else if split { 1 } else { 2 };
        let count = self.lines().len();
        let shown = if self.all || self.is_searching() { count } else { count.min(FEW) };
        let (top, wide) = (find.bottom.max(title.bottom) + 10, (first.width() - 2 * TILE_GAP + 26) / columns);
        let rows: Vec<Rect> = (0..shown as i32).map(|at| Rect::sized(first.left + TILE_GAP + at % columns * wide, top + at / columns * ROW, wide - 26, ROW)).collect();
        let end = top + (shown as i32 + columns - 1) / columns * ROW;
        let more = (count > FEW && !self.is_searching()).then(|| whole(client, end, ROW));
        // Auch wenn nichts passt, steht dort eine Zeile.
        let card = Rect { top, bottom: more.map_or(end, |more| more.bottom).max(top + ROW), ..first };
        Places { chips, scope, template, legend, grid, detail, title, find, reset, rows, card, more }
    }
    fn template(&self) -> String {
        format!("Vorlage: {}", crate::template::name(self.known.0))
    }
    fn scope(&self) -> &'static str {
        SCOPES.iter().find(|one| one.0 == self.scope).map_or("", |one| one.1)
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.places(client, scroll).card.bottom
    }
    /// Alle Tasten mit ihrer Nummer, 0 = darauf lässt sich nichts legen
    fn caps(&self, grid: &Grid) -> Vec<(Rect, u8, keys::Face)> {
        let mut caps = Vec::new();
        for (row, line) in (0..).zip(keys::rows(self.layout, keys::Bottom::of(self.known.0, self.apple))) {
            let mut at = 0;
            for (wide, face) in line {
                let code = match face {
                    keys::Face::Key(scan) => number(self.layout, scan, false).filter(|&code| shortcut::is_key(code)).unwrap_or(0),
                    keys::Face::Text(code, _) => code,
                    _ => 0,
                };
                caps.push((grid.key(row, at, wide), code, face));
                at += wide;
            }
        }
        if grid.wide > 60 {
            caps.extend(BLOCK.iter().map(|&(row, at, code, text)| (grid.key(row, at, 4), code, keys::Face::Text(code, text))));
        }
        caps
    }
    fn selected(&self) -> Keys {
        Keys { held: self.now(), code: self.chosen }
    }
    fn buttons(&self, detail: &Rect) -> Vec<(Rect, Do, &'static str)> {
        let texts: &[(Do, &str)] = match self.on(self.selected()) {
            Some(Entry::Fixed(..)) => &[],
            Some(_) => &[(Do::Change, "Ändern"), (Do::Off, "Ausschalten")],
            None if self.real(self.selected()).is_usable(false) => &[(Do::Assign, "Belegen")],
            None => &[],
        };
        let mut right = detail.right - TILE_GAP;
        let mut buttons: Vec<_> = texts.iter().rev().map(|&(what, text)| {
            let width = NORMAL.width(text, 14) + 28;
            right -= width + 8;
            (Rect::sized(right + 8, detail.top + 14, width, 32), what, text)
        }).collect();
        buttons.reverse();
        buttons
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let places = self.places(client, scroll);
        let mut items: Vec<(Rect, Do)> = places.chips.iter().map(|chip| (chip.0, Do::Layer(chip.1))).collect();
        items.extend([(places.scope, Do::Scope), (places.template, Do::Template)]);
        items.extend(self.buttons(&places.detail).into_iter().map(|one| (one.0, one.1)));
        items.extend(places.reset.map(|area| (area, Do::Reset)));
        items.extend(places.rows.iter().enumerate().map(|(at, row)| (*row, Do::Row(at))));
        items.extend(places.more.map(|area| (area, Do::All)));
        // Die Tasten zuletzt: In der Liste steht dasselbe, und dorthin soll niemand durch siebzig davon müssen.
        items.extend(self.caps(&places.grid).into_iter().filter(|cap| cap.1 != 0).map(|cap| (cap.0, Do::Key(cap.1))));
        items.into_iter().map(|(area, what)| (area, Action::Map(what))).collect()
    }
    pub unsafe fn arrange(&self, client: &Rect, scroll: i32, shown: bool) {
        let find = self.places(client, scroll).find;
        SetWindowPos(self.find, 0, find.left, find.top, find.width(), find.height(), if shown { 0x54 } else { 0x94 });
    }
    unsafe fn cap(&self, app: &App, dc: u64, key: &Rect, code: u8, face: &keys::Face, named: bool) {
        let keys = Keys { held: self.now(), code };
        let entry = if code == 0 { None } else { self.on(keys) };
        let action = Action::Map(Do::Key(code));
        let pressed = matches!(face, keys::Face::Held(held, _) if self.now() & held != 0);
        let hot = code != 0 && (app.hot == Some(action) || app.keys && app.focus == action);
        if code != 0 && code == self.chosen {
            round(dc, &key.grown(2), 8, color(INK), color(INK));
            round(dc, &key.grown(1), 7, color(CANVAS), color(CANVAS));
        }
        let own = entry.map(|entry| match entry {
            Entry::Act(act) => ink(What::Act(act)),
            Entry::Program(path) => ink(What::Program(path)),
            Entry::Fixed(..) => FAINT,
        });
        let (back, border) = match own {
            _ if pressed => (ACCENT, ACCENT),
            Some(own) => (grafik::mix(crate::wash(SURFACE), own, if hot { 70 } else { 36 }), grafik::mix(crate::wash(SURFACE), own, 160)),
            None => (if hot { ELEVATED } else { SURFACE }, BORDER),
        };
        round(dc, key, 6, color(back), color(border));
        let text = match face {
            keys::Face::Key(scan) => guess::printed(self.layout, *scan, false).map_or_else(String::new, String::from),
            keys::Face::Text(_, text) | keys::Face::Held(_, text) => String::from(*text),
            _ => String::new(),
        };
        let front = if pressed { ON_ACCENT } else if entry.is_some() { INK } else { MUTED };
        let inner = Rect::new(key.left + if named { 8 } else { 6 }, key.top + if named { 5 } else { 3 }, key.right - 3, key.bottom - 4);
        let sign_area = Rect::sized(inner.left, inner.top + 2, 14, 14);
        match face {
            keys::Face::Held(held, "") => keys::held(dc, &sign_area, *held, front, back),
            keys::Face::Sign(strokes) => face::icon(dc, &sign_area, strokes, front, back),
            _ => {}
        }
        write(dc, self.fonts[0], Rect { bottom: inner.top + 18, ..inner }, front, &text, LINE);
        let Some(entry) = entry else { return };
        if named || key.width() > 110 {
            let text = short(entry);
            let lines: Vec<&str> = text.split('\n').collect();
            for (at, line) in lines.iter().enumerate() {
                let bottom = inner.bottom - 14 * (lines.len() - 1 - at) as i32;
                write(dc, self.fonts[1], Rect { left: key.left + 5, top: bottom - 16, right: key.right - 1, bottom }, INK, line, LINE);
            }
        } else {
            let what = match entry {
                Entry::Act(act) => What::Act(act),
                _ => What::Nothing,
            };
            face::icon(dc, &Rect::sized(key.right - 18, key.bottom - 18, 14, 14), if matches!(entry, Entry::Fixed(..)) { sign::MORE } else { sign(what) }, own.map_or(INK, |own| grafik::mix(own, INK, 60)), back);
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (places, normal) = (self.places(client, app.scroll), GetStockObject(17));
        let named = places.grid.area.width() >= NAMED;
        // Alle Ebenen einer Reihe liegen auf einem gemeinsamen Feld.
        for row in places.chips.chunk_by(|one, two| one.0.top == two.0.top) {
            let back = Rect { right: row[row.len() - 1].0.right, ..row[0].0 };
            round(dc, &back, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
        }
        for (area, held, text, count) in &places.chips {
            let (chosen, inner) = (*held == self.now(), Rect { left: area.left + 13, right: area.right - 12, ..*area });
            app.segment(dc, &area.grown(-2), Action::Map(Do::Layer(*held)), chosen, "");
            write(dc, normal, inner, if chosen { WHITE } else { INK }, text, LINE);
            write(dc, app.small, inner, if chosen { WHITE } else { MUTED }, count, LINE | 2);
        }
        app.button(dc, &places.scope, Action::Map(Do::Scope), "");
        write(dc, normal, Rect { left: places.scope.left + 14, ..places.scope }, INK, self.scope(), LINE);
        gallery::icon(dc, places.scope.right - 18, (places.scope.top + places.scope.bottom) / 2, 16, &[&[(-4, -2), (0, 2), (4, -2)]], MUTED);
        app.button(dc, &places.template, Action::Map(Do::Template), "");
        write(dc, normal, Rect { left: places.template.left + 14, ..places.template }, INK, &self.template(), LINE);
        gallery::icon(dc, places.template.right - 18, (places.template.top + places.template.bottom) / 2, 16, &[&[(-2, -4), (2, 0), (-2, 4)]], MUTED);
        if let Some(legend) = places.legend {
            let mut right = legend.right;
            for (name, what) in [("Eigene", What::Nothing), ("Programme", What::Act(Act::Files)), ("Fenster", What::Act(Act::HideAll)), ("System", What::Act(Act::Lock))] {
                let left = right - NORMAL.width(name, 13) - 2;
                write(dc, app.small, Rect { left, right, ..legend }, MUTED, name, LINE);
                round(dc, &Rect::sized(left - 18, legend.top + 10, 12, 12), 4, color(grafik::mix(SURFACE, ink(what), 56)), color(ink(what)));
                right = left - 36;
            }
        }
        for (key, code, face) in self.caps(&places.grid) {
            if !matches!(face, keys::Face::Nothing) {
                self.cap(app, dc, &key, code, &face, named);
            }
        }
        if !crate::keys::flat(self.layout) {
            let [upper, lower] = places.grid.enter();
            round(dc, &upper, 6, color(SURFACE), color(BORDER));
            round(dc, &lower, 6, color(SURFACE), color(BORDER));
            fill(dc, &Rect::new(lower.left, upper.top + 1, lower.left + 1, upper.bottom - 1), color(SURFACE));
            face::icon(dc, &Rect::sized(lower.left + 6, lower.top + 5, 14, 14), keys::ENTER, MUTED, SURFACE);
        }
        self.paint_detail(app, dc, &places.detail);
        let lines = self.lines();
        let about = match lines.len() {
            _ if self.is_searching() => format!("{} gefunden", lines.len()),
            0 => held_name(self.known.0, self.now()),
            1 => format!("{}, ein Kürzel", held_name(self.known.0, self.now())),
            count => format!("{}, {count} Kürzel", held_name(self.known.0, self.now())),
        };
        let head = Rect { right: if places.find.top == places.title.top { places.find.left - 10 } else { places.title.right }, ..places.title };
        write(dc, section, head, INK, "Als Liste", LINE);
        write(dc, app.small, Rect { left: head.left + measure(section, &"Als Liste".encode_utf16().collect::<Vec<_>>())[0] + 12, ..head }, MUTED, &about, LINE);
        if let Some(area) = places.reset {
            app.button(dc, &area, Action::Map(Do::Reset), "Alle zurücksetzen");
        }
        card(dc, &places.card);
        if lines.is_empty() {
            let text = if self.is_searching() { "Dazu gibt es keine Aktion" } else { "Hier liegt noch nichts. Klick oben auf eine Taste." };
            write(dc, normal, Rect { left: places.card.left + TILE_GAP, ..places.card }, MUTED, text, LINE);
        }
        for (at, (row, &(keys, entry))) in places.rows.iter().zip(&lines).enumerate() {
            let action = Action::Map(Do::Row(at));
            let focus = app.keys && app.focus == action;
            if focus || app.hot == Some(action) {
                round(dc, &Rect::new(row.left - 8, row.top + 4, row.right + 8, row.bottom - 4), CONTROL_RADIUS, color(ELEVATED), color(if focus { crate::CONTROL } else { ELEVATED }));
            } else if row.top > places.card.top {
                fill(dc, &Rect { bottom: row.top + 1, ..*row }, color(HAIRLINE));
            }
            let left = match keys {
                Some(keys) => self.chips(dc, row.right, (row.top + row.bottom) / 2, keys),
                None => {
                    write(dc, app.small, *row, MUTED, "Kein Kürzel", LINE | 2);
                    row.right - 80
                }
            };
            write(dc, normal, Rect { right: left - 8, ..*row }, INK, title_of(entry), LINE);
        }
        if let Some(row) = places.more {
            line(dc, &row);
            let action = Action::Map(Do::All);
            let focus = app.keys && app.focus == action;
            if focus || app.hot == Some(action) {
                round(dc, &row.grown(-4), CONTROL_RADIUS, color(ELEVATED), color(if focus { crate::CONTROL } else { ELEVATED }));
            }
            write(dc, normal, Rect { left: row.left + TILE_GAP, ..row }, INK, if self.all { "Weniger anzeigen" } else { "Alle anzeigen" }, LINE);
            write(dc, normal, Rect { right: row.right - TILE_GAP - 24, ..row }, MUTED, &format!("{}", lines.len()), LINE | 2);
            let turn = if self.all { -1 } else { 1 };
            gallery::icon(dc, row.right - TILE_GAP - 8, (row.top + row.bottom) / 2, 16, &[&[(-4, -2 * turn), (0, 2 * turn), (4, -2 * turn)]], MUTED);
        }
        // In schmalen Fenstern stehen auf den Tasten nur Zeichen, der Name erscheint unter dem Zeiger.
        if let (false, Some(Action::Map(Do::Key(code)))) = (named, app.hot) {
            if let (Some(entry), Some(cap)) = (self.on(Keys { held: self.now(), code }), self.caps(&places.grid).into_iter().find(|cap| cap.1 == code)) {
                let width = NORMAL.width(title_of(entry), 13) + 22;
                let left = ((cap.0.left + cap.0.right - width) / 2).clamp(places.card.left, (places.card.right - width).max(places.card.left));
                let tip = Rect::sized(left, cap.0.bottom + 6, width, 26);
                round(dc, &tip, 6, color(INK), color(INK));
                write(dc, app.small, tip, SURFACE, title_of(entry), LINE | 1);
            }
        }
    }
    unsafe fn paint_detail(&self, app: &App, dc: u64, detail: &Rect) {
        let keys = self.selected();
        card(dc, detail);
        let named = format!("{}", keys.on(self.layout, self.known.0));
        let own = self.known.0.on(self.real(keys));
        let (name, about) = match self.on(keys) {
            Some(Entry::Fixed(name, _)) => (String::from(name), String::from("Das wertet jedes Programm selbst aus, deshalb bleibt es fest")),
            Some(entry) => {
                let place = match entry {
                    Entry::Act(act) => match shortcut::about(act).group {
                        Group::Console => "Gilt in der Konsole",
                        Group::Explorer => "Gilt in „Dateien“",
                        Group::Watch => "Gilt im Systemmonitor",
                        Group::Setup => "Gilt in den Einstellungen",
                        _ => "Gilt überall",
                    },
                    _ => "Gilt überall",
                };
                let from = match entry {
                    Entry::Act(act) if own == Some(act) => "So ist es ab Werk".into(),
                    Entry::Act(act) => self.known.0.of(act).map_or_else(|| "Ab Werk ohne Kürzel".into(), |keys| format!("Ab Werk {}", self.known.name(keys, self.layout))),
                    _ => "Von dir belegt".into(),
                };
                (title_of(entry).into(), format!("{place}. {from}"))
            }
            None if !self.real(keys).is_usable(false) => (named.clone(), String::from("Gehört den Programmen, hier lässt sich nichts ablegen")),
            None => (format!("{named} ist frei"), own.map_or_else(|| if self.real(keys).held & INSIDE == 0 { "Leg eine Aktion oder ein Programm darauf" } else { "Leg eine Aktion darauf" }.into(), |act| format!("Ab Werk: {}", shortcut::about(act).name))),
        };
        let buttons = self.buttons(detail);
        let mut left = buttons.first().map_or(detail.right - TILE_GAP, |one| one.0.left - 14);
        if self.on(keys).is_some() && detail.width() >= 560 {
            left = self.chips(dc, left, (detail.top + detail.bottom) / 2, keys) - 10;
        }
        label(dc, detail, &name, &about, detail.right - TILE_GAP - left);
        for (area, what, text) in buttons {
            let action = Action::Map(what);
            if what == Do::Off {
                app.button(dc, &area, action, text);
            } else {
                let back = color(if app.hot == Some(action) || app.keys && app.focus == action { MUTED } else { ACCENT });
                round(dc, &area, CONTROL_RADIUS, back, back);
                write(dc, GetStockObject(17), area, ON_ACCENT, text, LINE | 1);
            }
        }
    }
    unsafe fn chips(&self, dc: u64, right: i32, middle: i32, keys: Keys) -> i32 {
        chips(dc, self.fonts[0], (right, middle), (keys, self.known.0), self.layout, 24)
    }
}
/// Beschriftung und Breite der einzelnen Tasten
unsafe fn caps(font: u64, (keys, template): (Keys, Template), layout: &Layout, height: i32) -> Vec<(String, i32)> {
    let mut names: Vec<String> = template.held().iter().filter(|one| keys.held & one.0 != 0).map(|one| one.1.into()).collect();
    if keys.code != 0 {
        names.push(format!("{}", Key(keys.code, layout)));
    }
    names.into_iter().map(|name| {
        let width = (measure(font, &name.encode_utf16().collect::<Vec<_>>())[0] + height * 2 / 3).max(height + 2);
        (name, width)
    }).collect()
}
pub unsafe fn chips_width(font: u64, keys: (Keys, Template), layout: &Layout, height: i32) -> i32 {
    caps(font, keys, layout, height).iter().map(|one| one.1 + 5).sum::<i32>() - 5
}
/// Ein Kürzel als einzelne Tasten, rechtsbündig. Liefert die linke Kante.
pub unsafe fn chips(dc: u64, font: u64, (mut right, middle): (i32, i32), keys: (Keys, Template), layout: &Layout, height: i32) -> i32 {
    for (name, width) in caps(font, keys, layout, height).into_iter().rev() {
        let cap = Rect::sized(right - width, middle - height / 2 - 1, width, height + 2);
        round(dc, &cap, 6, color(BORDER), color(BORDER));
        round(dc, &Rect { bottom: cap.bottom - 1, ..cap }, 6, color(SURFACE), color(BORDER));
        write(dc, font, Rect { bottom: cap.bottom - 2, ..cap }, INK, &name, LINE | 1);
        right -= width + 5;
    }
    right + 5
}
pub unsafe fn listen(window: u64, how: u32) {
    // Der Kernel zählt Fenster ohne die vier Bits, die `user32` anhängt.
    NyuChangeShortcut(shortcut::SHORTCUT_LISTEN, (window >> 4) as u32, how, null(), 0);
}
pub unsafe fn change(action: u32, keys: u32, other: u32, what: &str) -> Result<(), &'static str> {
    match NyuChangeShortcut(action, keys, other, what.as_ptr(), what.len() as u64) {
        Status::SUCCESS => Ok(()),
        Status::INVALID_PARAMETER => Err("Auf diese Tasten lässt sich das nicht legen."),
        Status::NO_MEMORY => Err("Mehr eigene Kürzel merkt sich NyuOS nicht."),
        _ => Err("Das Kürzel ließ sich nicht speichern."),
    }
}
/// Das Fenster aus `rebind`, `what` ist `Keys::number` oder mit einem Plus davor die Stelle einer Aktion ohne Kürzel.
unsafe fn ask(what: &str) {
    ShellExecuteW(0, wide("open").as_ptr(), wide(PROGRAM).as_ptr(), wide(&format!("/kuerzel {what}")).as_ptr(), null(), 1);
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.map;
    let mut result = Ok(());
    match what {
        Do::Layer(held) => {
            page.layer = held;
            page.pressed = None;
            // Dort soll gleich etwas gewählt sein.
            let first = page.entries().iter().find(|one| one.0.held == held).map(|one| one.0.code);
            page.chosen = first.unwrap_or(page.chosen);
        }
        Do::Scope => {
            let area = page.places(&size(window), app.scroll).scope;
            let now = SCOPES.iter().position(|one| one.0 == page.scope);
            let Some(chosen) = taskbar::choose_from(window, &area, &SCOPES.map(|one| one.1), now) else { return };
            let Some(app) = crate::app(window) else { return };
            app.map.scope = SCOPES[chosen].0;
            return act(window, Do::Layer(match app.map.scope {
                None => START,
                Some(Group::Console) => CONTROL | SHIFT,
                _ => app.map.command(),
            }));
        }
        Do::Template => return crate::act(window, Action::Page(TEMPLATE)),
        Do::Key(code) => {
            // Gehalten und geklickt: Dann ist diese Ebene gemeint.
            page.layer = page.now();
            page.chosen = code;
        }
        Do::Row(at) => {
            let Some(&(keys, entry)) = page.lines().get(at) else { return };
            match (keys, entry) {
                (Some(keys), _) => (page.layer, page.chosen, page.pressed) = (keys.held, keys.code, None),
                (None, Entry::Act(act)) => return ask(&format!("+{}", What::Act(act))),
                _ => return,
            }
        }
        Do::Change | Do::Assign => return ask(&format!("{:04x}", page.real(page.selected()).number())),
        Do::Off => {
            result = change(shortcut::SHORTCUT_SET, page.real(page.selected()).number(), 0, "-");
            page.refresh();
        }
        Do::All => page.all = !page.all,
        Do::Reset => {
            // MB_YESNO, MB_ICONQUESTION
            if MessageBoxW(window, wide("Alle Tastenkürzel wie ab Werk einstellen? Deine eigenen gehen dabei verloren.").as_ptr(), wide(NAME).as_ptr(), 0x24) != 6 {
                return;
            }
            result = change(shortcut::SHORTCUT_RESET, 0, 0, "");
            if let Some(app) = crate::app(window) {
                app.map.refresh();
            }
        }
    }
    settle(window);
    complain(window, result);
}
/// Nach jeder Änderung kann die Seite länger oder kürzer sein.
pub unsafe fn settle(window: u64) {
    let client = size(window);
    if let Some(app) = app(window) {
        app.hot = None;
        if !app.items(&client).iter().any(|item| item.1 == app.focus) {
            app.focus = app.home();
        }
        app.arrange(window, &client);
    }
    scroll(window, 0);
    repaint(window);
}
