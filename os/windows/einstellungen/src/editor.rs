// SPDX-License-Identifier: GPL-2.0-or-later
//! Editor für Schreibtisch, Sperrbild und Anmelden (`/editor anmelden`): In der Mitte steht der Bildschirm, verkleinert, aber sonst wie in
//! echt, auf dem Rand liegt alles, was sich darauf ziehen lässt. Bis „Fertig“ ändert sich nur das Abbild.
//!
//! Alles ist ein einziges Bild. `Page` zeichnet den Rand und merkt sich dabei, was wo anzuklicken ist, `Editor::show` das Abbild darüber.
//! Bewegt sich nur etwas im Abbild, wird auch nur das neu gezeichnet.
use crate::{lock::{self, Choice}, parcel::{self, Made}, slider::{self, Moving}, stage::{self, Back, People}, taskbar, thumbs::{self, Thumb}, tint, wallpaper};
use alloc::{boxed::Box, format, rc::Rc, string::String, vec, vec::Vec};
use client::kernel32::{GetModuleHandleW, GetTickCount64};
use core::{mem, ptr::null};
use grafik::{mix, passage::Arc, png::Picture, scene::{Scene, Stand, FIELD, FIELD_DOWN, GO}, show, sign::{self, Stroke}, theme::*, trail::{self, Anchor, Scenery, Shape, Trail}, wand, Canvas, Color, Font, Path, Pixels, Rect, Scale, Soft, Surface, TextCache, BOLD, NORMAL, RINGS};
use gui::*;
use nt::{lock::*, option::BAR_CALM};

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    pub fn ShellExecuteW(window: u64, verb: *const u16, file: *const u16, line: *const u16, folder: *const u16, show: i32) -> i64;
}
const CLASS: &str = "NyuEditor";
const NAME: &str = "Gestalten";
pub const PROGRAM: &str = r"C:\Programme\Einstellungen.exe";
const TABS: [&str; 3] = ["Schreibtisch", "Sperrbild", "Anmelden"];
const ADDRESSES: [&str; 3] = ["schreibtisch", "sperrbild", "anmelden"];
const SIDES: [&str; 3] = ["Bausteine", "Effekte", "Pinsel"];
/// „Zeig diesen Teil“ von einem zweiten Start
const SHOW_TAB: u64 = 0x4e79_4544;
/// The same with a wallpaper file, its path follows
const TAKE_FILE: u64 = SHOW_TAB + 1;
/// The editor is there, now `Editor::waiting` can be imported.
const WAITING: u32 = 0x8020;
/// Zeitgeber für Effekte und für die Uhr
const MOVE: u64 = 1;
const CLOCK: u64 = 2;
/// Und solange ein Regler sich bewegt
const SLIDE: u64 = 3;
/// Spalten links und rechts, Rand und Abstand zur Mitte
const COLUMN: i32 = 216;
const EDGE: i32 = 24;
const TOP: i32 = 78;
/// Was unter dem Abbild noch Platz braucht: Raster, Überschrift, Bilder
const BELOW: i32 = 194;
const ROW_HIGH: i32 = 46;
const SLIDE_HIGH: i32 = 65;
const MOST_STEPS: usize = 100;
/// Vorschau eines Bilds, daraus entstehen alle Größen.
const TILE: (i32, i32) = (320, 200);
const UNDO: &[Stroke] = &[Stroke::Line(&[(70, 40), (36, 74), (70, 108)]), Stroke::Line(&[(36, 74), (120, 74)]), Stroke::Arc((120, 114), 40, 0, 180), Stroke::Line(&[(120, 154), (76, 154)])];
const REDO: &[Stroke] = &[Stroke::Line(&[(130, 40), (164, 74), (130, 108)]), Stroke::Line(&[(164, 74), (80, 74)]), Stroke::Arc((80, 114), 40, 180, 180), Stroke::Line(&[(80, 154), (124, 154)])];
/// Name, was es tut, `SHOW_…`, und ob Wind darauf wirkt
const SHOWS: [(&str, &str, u32, bool); 8] = [("Schnee", "fällt und weht", SHOW_SNOW, true), ("Regen", "in feinen Strichen", SHOW_RAIN, true), ("Sterne", "funkeln, Schnuppen", SHOW_STARS, false),
    ("Glühwürmchen", "schweben umher", SHOW_FIREFLIES, false), ("Staub", "schwebt im Licht", SHOW_DUST, true), ("Nebel", "zieht langsam", SHOW_FOG, true), ("Blätter", "fallen im Herbst", SHOW_LEAVES, true),
    ("Funken", "steigen auf", SHOW_SPARKS, true)];
/// Der Radierer hat die 0.
const BRUSHES: [(&str, &str, u8, Color); 8] = [("Nebel", "zieht langsam", BRUSH_FOG, 0xc8d0ff), ("Staub", "schwebt im Licht", BRUSH_DUST, 0xffdca0), ("Glitzern", "kleine Lichter", BRUSH_GLITTER, 0xffffff),
    ("Feuer", "flackert", BRUSH_FIRE, 0xff8a2a), ("Schnee", "fällt nur hier", BRUSH_SNOW, 0xdff2ff), ("Regen", "fällt nur hier", BRUSH_RAIN, 0x7fb4ff), ("Glühwürmchen", "bleiben in der Nähe", BRUSH_FIREFLIES, 0xffe27a),
    ("Radierer", "nimmt weg", 0, 0xff8fb0)];
/// Zauberstab, Pinsel und Füller
const WAND: usize = 0;
const BRUSH: usize = 1;
const PEN: usize = 2;
const TOOLS: [&str; 3] = ["Zauberstab", "Pinsel", "Füller"];
/// Was sich ziehen und auf ein Ding legen lässt
const DRAWN: [(&str, u8); 8] = [("Prisma", trail::PRISM), ("Wind", trail::WIND), ("Wellen", trail::WAVES), ("Sterne", trail::STARS), ("Blätter", trail::LEAVES), ("Funken", trail::SPARKS), ("Schnee", trail::SNOW), ("Schein", trail::GLOW)];
const GRIDS: [(&str, i32); 4] = [("Aus", 0), ("Grob", 16), ("Mittel", 32), ("Fein", 64)];

/// Etwas auf dem Bildschirm
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Clock,
    Date,
    Ring,
    Seconds,
    /// Ab hier lässt sich nichts entfernen.
    Person,
    Input,
    List,
    Power,
    Bar,
}
use Part::*;
impl Part {
    fn is_fixed(self) -> bool {
        matches!(self, Person | Input | List | Power)
    }
    fn name(self) -> &'static str {
        match self {
            Clock => "Uhr",
            Date => "Datum",
            Ring => "Ring",
            Seconds => "Sekunden",
            Person => "Konto",
            Input => "Kennwortfeld",
            List => "Benutzer wechseln",
            Power => "Ein und Aus",
            Bar => "Taskleiste",
        }
    }
    /// Seine eigene Stelle, die Uhr auf dem Sperrbild hat `place`
    fn spot(self, tab: usize) -> Option<usize> {
        Some(match (self, tab == ON_LOGIN) {
            (Date, false) => SPOT_DATE,
            (Ring, false) => SPOT_RING,
            (Clock, true) => SPOT_LOGIN_CLOCK,
            (Ring, true) => SPOT_LOGIN_RING,
            (Person, true) => SPOT_PERSON,
            (Input, true) => SPOT_INPUT,
            (List, true) => SPOT_LIST,
            (Power, true) => SPOT_POWER,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Slide {
    Amount,
    Wind,
    Speed,
    Brush,
    Soft,
    Strong,
    Pace,
    /// Stärke, Breite und Biegung von Gezogenem
    Force,
    Wide,
    Bend,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Cancel,
    Done,
    Undo,
    Redo,
    Reset,
    Tab(usize),
    Side(usize),
    Part(Part),
    Show(u32),
    Brush(u8),
    Grid(usize),
    Snap,
    Tile(usize),
    SameAsDesk,
    OwnPicture,
    AllPictures,
    Export,
    Import,
    Size(u32),
    Bold,
    Motif,
    /// Steht wieder dort, wo es ohne eigene Wahl hingehört.
    Usual,
    With,
    Remove,
    Template(usize),
    Slide(Slide),
    On(usize),
    Layer(u8),
    Painted,
    BarSettings,
    Tool(usize),
    Drawn(u8),
    Mirror,
    /// Eins von denen, die schon auf dem Bild liegen
    Trail(usize),
    /// Mehr geht nicht.
    Full,
}
/// Was gerade ausgewählt ist
#[derive(Clone, Copy, PartialEq, Debug)]
enum Pick {
    Nothing,
    Part(Part),
    Show(u32),
}
/// Was der Füller angefasst hat
#[derive(Clone, Copy, PartialEq, Debug)]
enum Grip {
    /// Dabei steht, wie weit daneben die Maus liegt.
    Point((i32, i32)),
    Into,
    Out,
    /// Ein neuer Punkt: Zieht man jetzt, bekommt er Griffe.
    New,
}
/// Womit die Maus gerade beschäftigt ist
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    Nothing,
    /// Ein Teil im Abbild. Dabei stehen die Maus am Anfang und seine Mitte, in Punkten des Bildschirms, und ob es sich schon bewegt hat.
    Part(Part, (i32, i32), (i32, i32), bool),
    /// Eine Karte vom Rand
    Card(Act, (i32, i32), bool),
    Paint((i32, i32)),
    Slide(Slide),
    /// Ein Punkt der ausgewählten Linie
    Pen(usize, Grip),
    /// Mit dem Pinsel wird eine neue Linie gezogen, siehe `Editor::track`.
    Draw,
    /// Alles ist schon getan, es fehlt nur das Loslassen.
    Click,
}
/// Alles, was „Fertig“ übernimmt
#[derive(Clone, PartialEq)]
struct Draft {
    lock: Choice,
    /// Bild auf dem Schreibtisch
    desk: String,
    /// The own picture for the evening. Only an import changes it here.
    evening: Option<String>,
}
struct Tile {
    choice: wallpaper::Choice,
    /// `TILE` groß, leer = nicht lesbar
    pixels: Option<Vec<Color>>,
}

/// Zeichnet den Rand und merkt sich, was anzuklicken ist.
struct Page<'a> {
    canvas: Canvas<'a>,
    cache: &'a mut TextCache,
    hits: Vec<(Rect, Act)>,
    hot: Option<Act>,
    focus: Option<Act>,
    /// Nur was darin liegt, ist zu sehen und zu treffen.
    room: Rect,
    moving: &'a Moving<Slide>,
}
fn own(color: Color) -> Color {
    grafik::washed(color, tint())
}
fn accent() -> Color {
    grafik::accent(tint())
}
impl Page<'_> {
    fn hit(&mut self, area: Rect, act: Act) {
        let area = area.meet(&self.room);
        if !area.is_empty() {
            self.hits.push((area, act));
        }
        if self.focus == Some(act) {
            self.canvas.rounded(&area.grown(4), CONTROL_RADIUS + 4, own(INK));
            self.canvas.rounded(&area.grown(2), CONTROL_RADIUS + 2, own(HAIRLINE));
        }
    }
    /// Text in der Höhe mittig. `side`: 0 links, 1 Mitte, 2 rechts
    fn text(&mut self, font: &'static Font, size: i32, area: &Rect, side: i32, text: &str, color: Color) {
        let left = area.left + side * (area.width() - font.width(text, size)).max(0) / 2;
        let top = area.top + (area.height() - font.line(size)) / 2;
        self.canvas.text_within(self.cache, font, size, left, top, area.width(), text, own(color));
    }
    fn card(&mut self, area: &Rect) {
        self.canvas.field(area, WINDOW_RADIUS, own(BORDER), own(SURFACE));
    }
    fn button(&mut self, area: Rect, act: Act, text: &str, main: bool) {
        self.hit(area, act);
        let hot = self.hot == Some(act);
        if main {
            self.canvas.rounded(&area, 10, if hot { mix(accent(), 0, 40) } else { accent() });
        } else {
            self.canvas.field(&area, 10, own(BORDER), own(if hot { ELEVATED } else { SURFACE }));
        }
        self.text(&NORMAL, 14, &area, 1, text, if main { ON_ACCENT } else { INK });
    }
    fn icon(&mut self, area: Rect, act: Act, strokes: &[Stroke], can: bool) {
        if can {
            self.hit(area, act);
        }
        self.canvas.field(&area, 10, own(BORDER), own(if can && self.hot == Some(act) { ELEVATED } else { SURFACE }));
        sign::sign(&mut self.canvas, strokes, area.left + (area.width() - 18) / 2, area.top + (area.height() - 18) / 2, 18, own(if can { INK } else { FAINT }));
    }
    /// Mehrere zur Auswahl nebeneinander, `area` ist die gemeinsame Fläche.
    fn choice(&mut self, area: &Rect, back: Color, all: &[(&str, Act)], chosen: usize) {
        self.canvas.rounded(area, CONTROL_RADIUS, back);
        let inner = area.grown(-3);
        // Jeder bekommt so viel, wie sein Name braucht, und vom Rest gleich viel.
        let wide: Vec<i32> = all.iter().map(|one| NORMAL.width(one.0, 14)).collect();
        let rest = (inner.width() - wide.iter().sum::<i32>()).max(0);
        let mut left = inner.left;
        for (i, &(name, act)) in all.iter().enumerate() {
            let right = if i + 1 == all.len() { inner.right } else { left + wide[i] + rest / all.len() as i32 };
            let one = Rect { left, right, ..inner };
            self.hit(one, act);
            if i == chosen {
                self.canvas.rounded(&one, 6, accent());
            } else if self.hot == Some(act) {
                self.canvas.rounded(&one, 6, own(HAIRLINE));
            }
            self.text(&NORMAL, 14, &one, 1, name, if i == chosen { ON_ACCENT } else { INK });
            left = right;
        }
    }
    fn switch(&mut self, row: &Rect, act: Act, name: &str, on: bool) {
        let area = Rect::sized(row.right - 14 - 44, (row.top + row.bottom) / 2 - 12, 44, 24);
        self.text(&NORMAL, 14, &Rect { left: row.left + 14, right: area.left - 6, ..*row }, 0, name, INK);
        self.knob(area, act, on);
    }
    fn knob(&mut self, area: Rect, act: Act, on: bool) {
        self.hit(area, act);
        self.canvas.pill(&area, if on { accent() } else { own(CONTROL) });
        self.canvas.pill(&Rect::sized(if on { area.right - 22 } else { area.left + 2 }, area.top + 2, 20, 20), 0xffffff);
    }
    fn line(&mut self, row: &Rect) {
        self.canvas.fill(&Rect::new(row.left + 14, row.top, row.right - 14, row.top + 1), own(HAIRLINE));
    }
    fn slider(&mut self, row: &Rect, slide: Slide, name: &str, value: u32, word: &str) {
        let line = Rect { bottom: row.top + 40, ..*row };
        self.text(&NORMAL, 14, &Rect { left: line.left + 14, ..line }, 0, name, INK);
        self.text(&NORMAL, 13, &Rect { right: line.right - 14, ..line }, 2, word, MUTED);
        let area = Rect::new(row.left + 14, row.top + 38, row.right - 14, row.top + 58);
        self.hit(area, Act::Slide(slide));
        slider::draw(&mut self.canvas, &area, &self.moving.shown(slide, area.width(), (value.min(100) as i32, 100)), SURFACE);
    }
    fn head(&mut self, column: &Rect, top: i32, name: &str, about: &str) -> i32 {
        self.text(&BOLD, 15, &Rect { top, bottom: top + 22, ..*column }, 0, name, INK);
        self.text(&NORMAL, 13, &Rect { top: top + 23, bottom: top + 43, ..*column }, 0, about, MUTED);
        top + 54
    }
    /// Karte vom Rand: Bildchen, Name und was damit ist
    fn block(&mut self, area: Rect, act: Act, thumb: Thumb, (name, about): (&str, &str), chosen: bool, faint: bool) {
        self.hit(area, act);
        block(&mut self.canvas, self.cache, &area, thumb, (name, about), chosen, faint, self.hot == Some(act));
    }
}
#[allow(clippy::too_many_arguments)]
fn block(canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, thumb: Thumb, (name, about): (&str, &str), chosen: bool, faint: bool, hot: bool) {
    let back = own(if hot { ELEVATED } else { SURFACE });
    if chosen {
        canvas.rounded(area, WINDOW_RADIUS, accent());
        canvas.rounded(&area.grown(-2), WINDOW_RADIUS - 2, back);
    } else {
        canvas.field(area, WINDOW_RADIUS, own(BORDER), back);
    }
    let high = (area.height() - 14).min(50);
    let picture = Rect::sized(area.left + 14, area.top + (area.height() - high) / 2, 58, high);
    thumbs::draw(canvas, cache, &picture, 8, thumb);
    if faint {
        // Schon drauf: blasser, aber immer noch zu lesen
        canvas.blend(&picture, back, 128);
    }
    let (left, middle) = (picture.right + 14, (area.top + area.bottom) / 2);
    canvas.text_within(cache, &NORMAL, 14, left, middle - 20, area.right - 8 - left, name, own(if faint { MUTED } else { INK }));
    canvas.text_within(cache, &NORMAL, 12, left, middle + 2, area.right - 8 - left, about, own(MUTED));
}
fn word(value: u32, words: [&'static str; 3]) -> &'static str {
    words[(value.min(99) / 34) as usize]
}

struct Editor {
    window: u64,
    /// Bildschirm in Punkten und wie fein er ist
    size: (i32, i32),
    scale: Scale,
    /// Wie stark das Abbild verkleinert ist, und wo es in echten Punkten liegt
    small: Scale,
    place: Rect,
    draft: Draft,
    first: Draft,
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    tab: usize,
    side: usize,
    pick: Pick,
    grid: usize,
    snap: bool,
    brush: u8,
    /// Größe, weiche Kante, Stärke
    set: [u32; 3],
    /// Konto und Feld bewegen sich zusammen.
    with: bool,
    tool: usize,
    /// Was als Nächstes gezogen wird, mit der Stärke, Breite und Biegung dafür
    tune: Trail,
    /// Der Pinsel malt Felder wie Nebel und Feuer, sonst zieht er `tune`.
    cells: bool,
    /// Welcher von `Choice::trails` ausgewählt ist, und welcher Punkt davon
    trail: Option<usize>,
    anchor: Option<usize>,
    /// Der nächste Klick mit dem Füller setzt die Linie fort.
    open: bool,
    /// Wo der Pinsel seit dem Drücken war
    track: Vec<(i32, i32)>,
    /// Fertig gerechnet. Was leuchtet, jedes für sich, denn das dauert und ändert sich selten.
    scenes: Vec<(Vec<Trail>, Scenery)>,
    /// Zu welchem Bild die Flächen gehören, und die unter der Maus
    regions: Option<(String, bool, Vec<u16>)>,
    under: Option<(u16, Vec<u8>)>,
    people: People,
    time: [String; 2],
    cache: TextCache,
    page: Surface,
    frame: Surface,
    /// Der Rand muss neu gezeichnet werden.
    stale: bool,
    /// Beim nächsten WM_PAINT ist zu zeichnen, siehe `later`.
    due: bool,
    hits: Vec<(Rect, Act)>,
    hot: Option<Act>,
    focus: Option<Act>,
    /// Dazu dasselbe weichgezeichnet. Das dauert, und beim Ziehen bleibt es gleich.
    ground: Option<(String, bool, Rc<Soft>, Surface)>,
    /// Für welche Einstellung der Schleier gerechnet ist
    back: Option<(LockLook, Back)>,
    tiles: Vec<Tile>,
    asking: bool,
    /// What imports have written so far
    made: Vec<Made>,
    waiting: Option<String>,
    /// Alle Bilder stehen statt dem Abbild da, so weit gescrollt.
    all: Option<i32>,
    slid: i32,
    hold: Hold,
    moving: Moving<Slide>,
    /// So war es, bevor die Maus etwas angefasst hat.
    first_of_drag: Option<Draft>,
    mouse: (i32, i32),
    /// Zeit der Effekte in Millisekunden
    clock: u64,
    last: u64,
    period: u32,
}

/// Öffnet ihn als eigenes Programm.
pub unsafe fn open(tab: usize) {
    ShellExecuteW(0, wide("open").as_ptr(), wide(PROGRAM).as_ptr(), wide(&format!("/editor {}", ADDRESSES[tab.min(2)])).as_ptr(), null(), 1);
}
unsafe fn editor<'a>(window: u64) -> Option<&'a mut Editor> {
    (GetWindowLongPtrW(window, -21) as *mut Editor).as_mut()
}
pub unsafe fn run(address: &str, file: Option<&str>) -> u32 {
    if address == "pruefen" {
        check().unwrap_or_else(|message| panic!("{message}"));
        return 0;
    }
    let tab = ADDRESSES.iter().position(|one| *one == address).unwrap_or(ON_DESKTOP);
    let (class, name) = (wide(CLASS), wide(NAME));
    let old = crate::FindWindowW(class.as_ptr(), null());
    if old != 0 {
        crate::SetForegroundWindow(old);
        if let Some(file) = file {
            let path: Vec<u16> = file.encode_utf16().collect();
            SendMessageW(old, 0x4a, 0, &[TAKE_FILE, 2 * path.len() as u64, path.as_ptr() as u64] as *const _ as i64);
            return 0;
        }
        let number = tab as u32;
        SendMessageW(old, 0x4a, 0, &[SHOW_TAB, 4, &raw const number as u64] as *const _ as i64);
        return 0;
    }
    let info = wallpaper::screen();
    gui::use_shade(info[26]);
    crate::TINT.store(info[19], core::sync::atomic::Ordering::Relaxed);
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32), cursor: LoadCursorW(0, 32512 as *const u16),
        background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    // WS_POPUP, ohne Rand über den ganzen Bildschirm
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x8000_0000, 0, 0, GetSystemMetrics(0), GetSystemMetrics(1), 0, 0, module, 0);
    let Some(new) = Editor::new(window, tab).filter(|_| window != 0) else {
        MessageBoxW(0, wide("Für den Editor reicht der Speicher nicht.").as_ptr(), name.as_ptr(), 0x30);
        return 1;
    };
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
    if let Some(editor) = editor(window) {
        editor.waiting = file.map(String::from);
        editor.redraw();
    }
    ShowWindow(window, 5);
    crate::SetForegroundWindow(window);
    SetTimer(window, CLOCK, 1000, 0);
    PostMessageW(window, crate::NEXT, 0, 0);
    PostMessageW(window, WAITING, 0, 0);
    let mut message = [0; 6];
    while crate::GetMessageW(&mut message, 0, 0, 0) > 0 {
        crate::TranslateMessage(&message);
        crate::DispatchMessageW(&message);
    }
    0
}

impl Editor {
    fn new(window: u64, tab: usize) -> Option<Self> {
        let draft = Draft { lock: Choice::load(), desk: wallpaper::chosen(), evening: wallpaper::evening() };
        let mut new = Editor { window, size: (0, 0), scale: Scale::ONE, small: Scale::ONE, place: Rect::default(), first: draft.clone(), draft, undo: Vec::new(), redo: Vec::new(), tab, side: 0,
            pick: Pick::Nothing, grid: 0, snap: true, brush: BRUSH_FOG, set: [34, 50, 60], with: true, tool: BRUSH,
            tune: Trail { on: 0, kind: trail::PRISM, mirrored: false, strength: 50, bend: 100, width: 100, number: 0, shape: Shape::Path { anchors: Vec::new(), closed: false } },
            cells: true, trail: None, anchor: None, open: false, track: Vec::new(), scenes: Vec::new(), regions: None, under: None, people: People::read(), time: Default::default(), cache: TextCache::default(), page: Surface::new(1, 1, 0)?,
            frame: Surface::new(1, 1, 0)?, stale: true, due: false, hits: Vec::new(), hot: None, focus: None, ground: None, back: None, tiles: Vec::new(), asking: false, made: Vec::new(), waiting: None, all: None, slid: 0, hold: Hold::Nothing, moving: Moving::default(), first_of_drag: None,
            mouse: (-1, -1), clock: 60_000, last: 0, period: 0 };
        new.measure()?;
        new.look_around();
        new.tick();
        new.pick = if tab == ON_LOCK { Pick::Part(Clock) } else { Pick::Nothing };
        Some(new)
    }
    /// Der Bildschirm ist jetzt so groß.
    fn measure(&mut self) -> Option<()> {
        let info = wallpaper::screen();
        self.scale = Scale::new(info[7] as i32);
        self.size = (self.scale.covering(info[16] as i32), self.scale.covering(info[17] as i32));
        let (width, height) = self.size;
        self.page = Surface::scaled(width, height, self.scale, 0)?;
        self.frame = Surface::scaled(width, height, self.scale, 0)?;
        let room = (width - 2 * (EDGE + COLUMN + EDGE), height - TOP - BELOW);
        let percent = (self.scale.to(room.0) * 100 / width).min(self.scale.to(room.1) * 100 / height);
        self.small = Scale::small(percent);
        let (wide, high) = (self.small.to(width), self.small.to(height));
        self.place = Rect::sized((self.scale.to(width) - wide) / 2, self.scale.to(TOP), wide, high);
        (self.ground, self.back, self.stale) = (None, None, true);
        Some(())
    }
    fn look_around(&mut self) {
        let mut old = mem::take(&mut self.tiles);
        let wanted = [self.draft.desk.as_str(), self.draft.lock.picture.as_deref().unwrap_or("")];
        self.tiles = wallpaper::all(&wanted).into_iter().map(|choice| {
            let same = old.iter_mut().find(|tile| tile.choice.key == choice.key && tile.choice.stamp == choice.stamp);
            Tile { pixels: same.and_then(|tile| tile.pixels.take()).filter(|pixels| !pixels.is_empty()), choice }
        }).collect();
    }
    fn tick(&mut self) -> bool {
        let new = lock::now(self.draft.lock.look.flags & LOCK_SECONDS != 0);
        let changed = new != self.time;
        self.time = new;
        changed
    }
    /// Bild hinter dem gerade gezeigten Bildschirm
    fn key(&self) -> String {
        if self.tab == ON_DESKTOP { self.draft.desk.clone() } else { self.draft.lock.picture.clone().unwrap_or_else(|| self.draft.desk.clone()) }
    }
    fn scene<T>(&self, look: &LockLook, work: impl FnOnce(&Scene) -> T) -> T {
        work(&Scene { look, size: self.size, scale: self.small, clock: &self.time[0], date: &self.time[1], arc: Arc::REST, part: Stand::all(if self.tab == ON_LOGIN { 1024 } else { 0 }), crew: self.people.crew() })
    }

    // ---- Was wo steht -------------------------------------------------------------------------------------------------------------

    /// Fläche eines Teils in Punkten des Bildschirms, `None` = steht gerade nicht da
    fn area(&self, part: Part) -> Option<Rect> {
        let look = &self.draft.lock.look;
        self.scene(look, |scene| {
            let ([clock, date], places) = (scene.shown(), scene.places());
            let areas = scene.areas(&places.fixed);
            match part {
                Bar => return (self.tab == ON_DESKTOP).then(|| stage::bar_area(self.size.0, self.size.1)),
                _ if self.tab == ON_DESKTOP => return None,
                Clock | Seconds if clock > 0 && (part == Clock || look.flags & LOCK_SECONDS != 0) => Some(if date > 0 { scene.words() } else { places.clock }.grown(10)),
                Date if date > 0 && self.tab == ON_LOCK => Some(scene.date_area().grown(6)),
                Ring => places.ring.map(|ring| self.small.around(&ring.area()).grown(4)),
                _ if self.tab != ON_LOGIN => None,
                Person => Some(areas[0].grown(6)),
                Input => {
                    let wide = if scene.crew.named || self.people.accounts.own().is_none_or(|own| own.secret) { FIELD.0 } else { GO };
                    let (left, top) = places.fixed.input;
                    Some(Rect::sized(left + (FIELD.0 - wide) / 2, top, wide, FIELD_DOWN[usize::from(scene.crew.named)] + FIELD.1))
                }
                List => Some(areas[2]).filter(|area| !area.is_empty()),
                Power => Some(areas[3]),
                _ => None,
            }
        })
    }
    /// Die Stelle, an der ein Teil gerade steht, so wie sie gespeichert würde: in Punkten
    fn middle(&self, part: Part) -> (i32, i32) {
        let look = &self.draft.lock.look;
        let at = |[x, y]: [u32; 2]| (x as i32 * self.size.0 / 1000, y as i32 * self.size.1 / 1000);
        if part == Clock && self.tab == ON_LOCK {
            return at(look.place);
        }
        if let Some(spot) = part.spot(self.tab).map(|spot| look.spots[spot]).filter(|spot| *spot != [AUTO; 2] && !part.is_fixed()) {
            return at(spot);
        }
        let area = self.area(part).unwrap_or_default();
        match part {
            Person => self.scene(look, |scene| {
                let fixed = scene.fixed();
                (fixed.person.0 + fixed.face / 2, fixed.person.1 + fixed.face / 2)
            }),
            Clock => self.scene(look, |scene| {
                let places = scene.places();
                ((places.clock.left + places.clock.right) / 2, places.clock.top + places.clock_size * if look.flags & LOCK_DATE != 0 { 64 } else { 50 } / 100)
            }),
            _ => ((area.left + area.right) / 2, (area.top + area.bottom) / 2),
        }
    }
    /// Stellt es an die Stelle, wenn es dort hinpasst. Feste Teile dürfen nichts verdecken, sonst bleiben sie, wo sie waren.
    fn put(&mut self, part: Part, (x, y): (i32, i32)) {
        let to = |at: i32, whole: i32| ((at * 1000 + whole / 2) / whole.max(1)).clamp(0, 1000) as u32;
        let spot = [to(x, self.size.0), to(y, self.size.1)];
        let mut look = self.draft.lock.look;
        if part == Clock && self.tab == ON_LOCK {
            look.place = spot;
        } else if let Some(at) = part.spot(self.tab) {
            if self.with && matches!(part, Person | Input) {
                let other = if part == Person { Input } else { Person };
                let (own, beside) = (self.middle(part), self.middle(other));
                look.spots[other.spot(self.tab).unwrap_or(at)] = [to(beside.0 + x - own.0, self.size.0), to(beside.1 + y - own.1, self.size.1)];
            }
            look.spots[at] = spot;
        }
        if self.is_usable(&look) {
            self.draft.lock.look = look;
        }
    }
    /// Passt das Anmelden so auf den Bildschirm, für jedes Konto?
    fn is_usable(&self, look: &LockLook) -> bool {
        if look.spots[SPOT_PERSON..].iter().all(|spot| *spot == [AUTO; 2]) {
            return true;
        }
        let names: Vec<&str> = self.people.accounts.list.iter().map(|one| one.name.as_str()).collect();
        self.scene(look, |scene| names.iter().all(|name| !Scene { crew: self.people.crew_of(name), ..*scene }.fixed().usual))
    }
    /// Auf das Raster, von der Mitte aus gezählt. Ohne Raster rastet nur die Mitte selbst ein.
    fn snapped(&self, at: (i32, i32)) -> (i32, i32) {
        let free = unsafe { GetKeyState(0x12) } < 0;
        let near = |at: i32, middle: i32| if (at - middle).abs() < 14 { middle } else { at };
        let middle = (self.size.0 / 2, self.size.1 / 2);
        if free || self.grid > 0 && !self.snap {
            return at;
        }
        let Some(count) = Some(GRIDS[self.grid].1).filter(|&count| count > 0) else { return (near(at.0, middle.0), near(at.1, middle.1)) };
        let step = |at: i32, middle: i32| {
            let away = (at - middle) * count;
            let half = if away < 0 { -self.size.0 / 2 } else { self.size.0 / 2 };
            middle + (away + half) / self.size.0 * self.size.0 / count
        };
        (step(at.0, middle.0), step(at.1, middle.1))
    }
    /// Von der Maus im Fenster zur Stelle auf dem gezeigten Bildschirm
    fn onto(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let to = |at: i32, first: i32| (self.scale.to(at) - first) * 100 / self.small.percent();
        (to(x, self.place.left), to(y, self.place.top))
    }
    fn is_over(&self, (x, y): (i32, i32)) -> bool {
        self.all.is_none() && self.place.contains(self.scale.to(x), self.scale.to(y))
    }
    fn under(&self, at: (i32, i32)) -> Option<Part> {
        let (x, y) = self.onto(at);
        [Power, List, Input, Person, Bar, Date, Clock, Ring].into_iter().find(|&part| self.area(part).is_some_and(|area| area.contains(x, y)))
    }

    // ---- Ändern -------------------------------------------------------------------------------------------------------------------

    /// Merkt sich, wie es vor einer Änderung war.
    fn keep(&mut self, old: Draft) {
        if old == self.draft {
            return;
        }
        if self.undo.len() >= MOST_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(old);
        self.redo.clear();
        self.stale = true;
    }
    fn change(&mut self, work: impl FnOnce(&mut Self)) {
        let old = self.draft.clone();
        work(self);
        self.keep(old);
    }
    fn go_back(&mut self, forward: bool) {
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some(draft) = from.pop() {
            to.push(mem::replace(&mut self.draft, draft));
        }
        self.stale = true;
        self.settle_pick();
        self.tick();
    }
    /// Ausgewählt bleibt nur, was es noch gibt.
    fn settle_pick(&mut self) {
        let gone = match self.pick {
            Pick::Part(part) => self.area(part).is_none(),
            Pick::Show(kind) => !self.shows(self.tab).iter().any(|show| show.kind == kind),
            Pick::Nothing => false,
        };
        if gone {
            self.pick = Pick::Nothing;
        }
        // Ein einzelner Punkt ist eine Linie, die gerade erst anfängt.
        let first = self.draft.lock.trails.iter().position(|one| usize::from(one.on) == self.tab && one.anchors().len() == 1);
        if first.is_some() {
            (self.trail, self.open, self.tool) = (first, true, PEN);
        }
        let own = self.chosen_trail().map(|one| one.anchors().len());
        self.anchor = self.anchor.filter(|&at| own.is_some_and(|count| at < count));
        if self.open {
            self.anchor = own.and_then(|count| count.checked_sub(1));
        }
        if own.is_none() {
            (self.trail, self.open) = (None, false);
        }
    }

    // ---- Ziehen, Füller und Zauberstab ----------------------------------------------------------------------------------------------

    fn chosen_trail(&self) -> Option<&Trail> {
        self.draft.lock.trails.get(self.trail?).filter(|one| usize::from(one.on) == self.tab)
    }
    fn chosen_trail_mut(&mut self) -> Option<&mut Trail> {
        let tab = self.tab;
        self.draft.lock.trails.get_mut(self.trail?).filter(|one| usize::from(one.on) == tab)
    }
    fn anchors_mut(&mut self) -> Option<&mut Vec<Anchor>> {
        if let Shape::Path { anchors, .. } = &mut self.chosen_trail_mut()?.shape { Some(anchors) } else { None }
    }
    /// Malt der Pinsel gerade Felder?
    fn uses_cells(&self) -> bool {
        self.side == 2 && self.tool == BRUSH && self.cells
    }
    /// Beendet die Linie. Aus nur einem Punkt wird nichts.
    fn end_path(&mut self) {
        (self.open, self.anchor) = (false, None);
        self.draft.lock.trails.retain(|one| one.anchors().len() != 1);
        if self.chosen_trail().is_none() {
            self.trail = None;
        }
    }
    /// Zu einem anderen Bildschirm, Reiter oder Werkzeug. Was angefangen ist, ist damit fertig.
    fn go(&mut self, tab: usize, side: usize, tool: usize) {
        if self.open {
            self.change(Self::end_path);
        }
        (self.trail, self.anchor, self.pick) = (None, None, Pick::Nothing);
        (self.tab, self.side, self.tool, self.slid) = (tab, side, tool, 0);
    }
    fn add_trail(&mut self, shape: Shape) -> bool {
        if self.draft.lock.trails.len() >= trail::MOST {
            return false;
        }
        let number = self.draft.lock.trails.iter().map(|one| one.number).max().map_or(1, |most| most.wrapping_add(1));
        self.draft.lock.trails.push(Trail { on: self.tab as u8, number, shape, ..self.tune.clone() });
        self.trail = Some(self.draft.lock.trails.len() - 1);
        true
    }
    /// So viele Punkte des Abbilds, in Punkten des Bildschirms
    fn seen(&self, points: i32) -> i32 {
        (self.scale.to(points) * 100 / self.small.percent()).max(1)
    }
    /// Ein Punkt der Linie oder das Ende eines Griffs auf dem Bildschirm
    fn spot(&self, one: &Trail, at: usize, grip: Grip) -> (i32, i32) {
        let anchor = one.anchors()[at];
        let (dx, dy) = match grip {
            Grip::Into => anchor.into,
            Grip::Out => anchor.out,
            _ => (0, 0),
        };
        let bent = |part: i32| part * i32::from(one.bend) / 100;
        let (x, y) = trail::onto((anchor.at.0 + bent(dx), anchor.at.1 + bent(dy)), self.size);
        ((x / 256) as i32, (y / 256) as i32)
    }
    /// Welchen Punkt oder Griff der ausgewählten Linie die Maus trifft
    fn grip(&self, at: (i32, i32)) -> Option<(usize, Grip)> {
        let one = self.chosen_trail()?;
        let near = |place: (i32, i32), far: i32| (place.0 - at.0).abs().max((place.1 - at.1).abs()) <= self.seen(far);
        if let Some((i, anchor)) = self.anchor.and_then(|i| Some((i, one.anchors().get(i)?))) {
            for (grip, there) in [(Grip::Out, anchor.out), (Grip::Into, anchor.into)] {
                if there != (0, 0) && near(self.spot(one, i, grip), 10) {
                    return Some((i, grip));
                }
            }
        }
        (0..one.anchors().len()).rev().find(|&i| near(self.spot(one, i, Grip::New), 10)).map(|i| {
            let place = self.spot(one, i, Grip::New);
            (i, Grip::Point((place.0 - at.0, place.1 - at.1)))
        })
    }
    /// Schließt ein Klick hier die Linie?
    fn closes(&self, at: (i32, i32)) -> bool {
        self.open && self.chosen_trail().is_some_and(|one| one.anchors().len() > 1) && {
            let first = self.chosen_trail().map_or((0, 0), |one| self.spot(one, 0, Grip::New));
            (first.0 - at.0).abs().max((first.1 - at.1).abs()) <= self.seen(11)
        }
    }
    /// Der Füller geht hinunter, wie in Photoshop und Illustrator.
    fn press_pen(&mut self, at: (i32, i32)) -> Option<Act> {
        let (alt, control) = unsafe { (GetKeyState(0x12) < 0, GetKeyState(0x11) < 0) };
        self.hold = Hold::Click;
        let grip = self.grip(at);
        let place = trail::from(at, self.size);
        if self.open && !control {
            if self.closes(at) {
                if let Some(Shape::Path { closed, .. }) = self.chosen_trail_mut().map(|one| &mut one.shape) {
                    *closed = true;
                }
                (self.open, self.anchor, self.hold) = (false, Some(0), Hold::Pen(0, Grip::New));
                return None;
            }
            let last = self.chosen_trail().map_or(0, |one| one.anchors().len()).saturating_sub(1);
            match grip {
                Some((i, Grip::Point(_))) if i == last => self.end_path(),
                Some((i, grip @ (Grip::Into | Grip::Out))) => self.hold = Hold::Pen(i, grip),
                _ => if let Some(anchors) = self.anchors_mut().filter(|anchors| anchors.len() < trail::MOST_ANCHORS) {
                    anchors.push(Anchor { at: place, ..Anchor::default() });
                    (self.anchor, self.hold) = (Some(last + 1), Hold::Pen(last + 1, Grip::New));
                },
            }
            return None;
        }
        if let Some((i, grip)) = grip {
            self.anchor = Some(i);
            match grip {
                Grip::Point(_) if alt => _ = self.chosen_trail_mut().map(|one| one.turn(i)),
                _ => self.hold = Hold::Pen(i, grip),
            }
            return None;
        }
        // Auf einer Linie: Ist es die ausgewählte, kommt dort ein Punkt dazu.
        let own = self.trail;
        let all = &self.draft.lock.trails;
        let hit = own.into_iter().chain((0..all.len()).rev()).filter(|&i| usize::from(all[i].on) == self.tab)
            .find_map(|i| Some((i, all[i].nearest(at, self.size).filter(|near| near.0 <= self.seen(9))?.1)));
        if let Some((i, piece)) = hit {
            (self.trail, self.anchor, self.open) = (Some(i), None, false);
            self.tune.kind = self.draft.lock.trails[i].kind;
            if own == Some(i) {
                self.anchor = self.chosen_trail_mut().and_then(|one| one.split(piece));
                if let Some(new) = self.anchor {
                    self.hold = Hold::Pen(new, Grip::Point((0, 0)));
                }
            }
            return None;
        }
        if !self.add_trail(Shape::Path { anchors: vec![Anchor { at: place, ..Anchor::default() }], closed: false }) {
            self.hold = Hold::Nothing;
            return Some(Act::Full);
        }
        (self.open, self.anchor, self.hold) = (true, Some(0), Hold::Pen(0, Grip::New));
        None
    }
    fn drag_pen(&mut self, i: usize, grip: Grip, (x, y): (i32, i32)) {
        let (alt, shift) = unsafe { (GetKeyState(0x12) < 0, GetKeyState(0x10) < 0) };
        let (size, least) = (self.size, self.seen(5));
        let Some(one) = self.chosen_trail().filter(|one| i < one.anchors().len()) else { return };
        let (middle, bend) = (self.spot(one, i, Grip::New), i32::from(one.bend.max(5)));
        let Some(anchor) = self.anchors_mut().and_then(|anchors| anchors.get_mut(i)) else { return };
        if let Grip::Point((dx, dy)) = grip {
            anchor.at = trail::from((x + dx, y + dy), size);
            return;
        }
        let (mut dx, mut dy) = (x - middle.0, y - middle.1);
        if grip == Grip::New && dx.abs().max(dy.abs()) < least {
            return;
        }
        if shift {
            // Nur gerade und schräg
            let (wide, high) = (dx.abs(), dy.abs());
            if wide > 2 * high {
                dy = 0;
            } else if high > 2 * wide {
                dx = 0;
            } else {
                let both = wide.max(high);
                (dx, dy) = (both * dx.signum(), both * dy.signum());
            }
        }
        let to = |part: i32| (i64::from(part) * 1_000_000 / i64::from(size.1.max(1) * bend)).clamp(-30_000, 30_000) as i32;
        let new = (to(dx), to(dy));
        let length = |(x, y): (i32, i32)| (i64::from(x) * i64::from(x) + i64::from(y) * i64::from(y)).isqrt().max(1);
        let (own, other) = if grip == Grip::Into { (&mut anchor.into, &mut anchor.out) } else { (&mut anchor.out, &mut anchor.into) };
        let old = mem::replace(own, new);
        if grip == Grip::New {
            if !alt {
                *other = (-new.0, -new.1);
            }
            return;
        }
        // Liegen beide Griffe auf einer Geraden, dreht der andere mit und behält seine Länge. Mit Alt bewegt sich nur dieser.
        let cross = (i64::from(old.0) * i64::from(other.1) - i64::from(old.1) * i64::from(other.0)).abs();
        let straight = *other != (0, 0) && i64::from(old.0) * i64::from(other.0) + i64::from(old.1) * i64::from(other.1) < 0 && cross * 50 < length(old) * length(*other);
        if straight && !alt {
            let (long, now) = (length(*other), length(new));
            *other = ((-i64::from(new.0) * long / now) as i32, (-i64::from(new.1) * long / now) as i32);
        }
    }
    /// Legt den Effekt auf die Fläche unter der Maus oder nimmt ihn dort wieder weg.
    fn press_wand(&mut self, at: (i32, i32)) -> Option<Act> {
        let number = self.regions.as_ref().and_then(|regions| wand::at(&regions.2, at, self.size))?;
        let new = wand::mask(&self.regions.as_ref()?.2, number);
        let (tab, kind) = (self.tab, self.tune.kind);
        self.hold = Hold::Click;
        let there = self.draft.lock.trails.iter().position(|one| usize::from(one.on) == tab && one.kind == kind && matches!(one.shape, Shape::Mask(_)));
        let Some(i) = there else {
            if !self.add_trail(Shape::Mask(new)) {
                self.hold = Hold::Nothing;
                return Some(Act::Full);
            }
            return None;
        };
        self.trail = Some(i);
        if let Shape::Mask(mask) = &mut self.draft.lock.trails[i].shape {
            let covered = mask.iter().zip(&new).all(|(old, new)| old & new == *new);
            mask.iter_mut().zip(&new).for_each(|(old, new)| if covered { *old &= !new } else { *old |= new });
            if mask.iter().all(|&byte| byte == 0) {
                self.draft.lock.trails.remove(i);
                self.trail = None;
            }
        }
        None
    }
    fn press_draw(&mut self, at: (i32, i32)) -> Option<Act> {
        self.track = vec![at];
        let place = trail::from(at, self.size);
        if !self.add_trail(Shape::Path { anchors: vec![Anchor { at: place, ..Anchor::default() }; 2], closed: false }) {
            return Some(Act::Full);
        }
        self.hold = Hold::Draw;
        None
    }
    fn drag_draw(&mut self, at: (i32, i32)) {
        let last = self.track[self.track.len() - 1];
        if (at.0 - last.0).abs().max((at.1 - last.1).abs()) < self.size.1 / 45 {
            return;
        }
        self.track.push(at);
        let anchors = trail::smoothed(&self.track.iter().map(|&at| trail::from(at, self.size)).collect::<Vec<_>>());
        if let Some(own) = self.anchors_mut() {
            *own = anchors;
        }
    }
    /// Rechnet neu, was sich an Gezogenem geändert hat.
    fn fit_scenes(&mut self) {
        let tab = self.tab;
        let (light, rest): (Vec<Trail>, Vec<Trail>) = self.draft.lock.trails.iter().filter(|one| usize::from(one.on) == tab).cloned().partition(|one| matches!(one.kind, trail::PRISM | trail::GLOW));
        let mut old = mem::take(&mut self.scenes);
        self.scenes = light.into_iter().map(|one| vec![one]).chain(Some(rest).filter(|rest| !rest.is_empty())).map(|group| match old.iter().position(|one| one.0 == group && one.1.is_for(self.size)) {
            Some(at) => old.swap_remove(at),
            None => {
                let scene = Scenery::new(&group, tab, self.size);
                (group, scene)
            }
        }).collect();
    }
    /// Teilt das Bild für den Zauberstab in Flächen und sieht nach, welche unter der Maus liegt.
    fn fit_wand(&mut self) {
        if self.side != 2 || self.tool != WAND {
            self.under = None;
            return;
        }
        let Some((key, lock, _, ground)) = &self.ground else { return };
        if self.regions.as_ref().is_none_or(|regions| regions.0 != *key || regions.1 != *lock) {
            let size = (ground.bounds().right, ground.bounds().bottom);
            // Im Dunkeln lägen seine Farben zu nah beieinander.
            let Some(ground) = stage::ground(key, *lock, size) else { return };
            self.regions = Some((key.clone(), *lock, wand::regions(&wand::shrunk(size, |y| &ground.read(y)[..size.0 as usize]))));
            self.under = None;
        }
        let number = if self.is_over(self.mouse) { self.regions.as_ref().and_then(|regions| wand::at(&regions.2, self.onto(self.mouse), self.size)) } else { None };
        if number != self.under.as_ref().map(|under| under.0) {
            self.under = number.zip(self.regions.as_ref()).map(|(number, regions)| (number, wand::mask(&regions.2, number)));
        }
    }
    /// Linie, Punkte und Griffe. Alles bleibt gleich groß, egal wie klein das Abbild ist.
    fn draw_pen(&self, canvas: &mut Canvas) {
        let Some(one) = self.chosen_trail().filter(|one| !one.anchors().is_empty()) else { return };
        let to = |part: i32| self.seen(1) * part / 4;
        let mut line = |points: &[(i32, i32)], half: i32, color: Color| {
            grafik::stroke(canvas, points, half + to(200), 0x1b1d40, false);
            grafik::stroke(canvas, points, half, color, false);
        };
        let points = one.outline(self.size);
        if points.len() > 1 {
            line(&points, to(260), 0xffffff);
        }
        let fine = |(x, y): (i32, i32)| (x * 256, y * 256);
        let count = one.anchors().len();
        if self.open && self.hold == Hold::Nothing && self.is_over(self.mouse) {
            // So ginge es mit dem nächsten Klick weiter.
            let mouse = self.onto(self.mouse);
            let goal = if self.closes(mouse) { Anchor { out: (0, 0), ..one.anchors()[0] } } else { Anchor { at: trail::from(mouse, self.size), ..Anchor::default() } };
            let next = Trail { shape: Shape::Path { anchors: vec![Anchor { into: (0, 0), ..one.anchors()[count - 1] }, goal], closed: false }, ..one.clone() };
            line(&next.outline(self.size), to(200), 0xa9bcff);
            if self.closes(mouse) {
                let at = (mouse.0 + self.seen(14), mouse.1 + self.seen(14));
                canvas.dot(fine(at), self.seen(5) * 256, 0x1b1d40, 200);
                canvas.dot(fine(at), self.seen(4) * 256, 0xffffff, 255);
            }
        }
        if let Some((i, anchor)) = self.anchor.and_then(|i| Some((i, one.anchors().get(i)?))) {
            let middle = self.spot(one, i, Grip::New);
            for (grip, there) in [(Grip::Into, anchor.into), (Grip::Out, anchor.out)] {
                if there != (0, 0) {
                    let end = self.spot(one, i, grip);
                    grafik::stroke(canvas, &[fine(middle), fine(end)], to(420), 0x1b1d40, false);
                    grafik::stroke(canvas, &[fine(middle), fine(end)], to(220), 0xa9bcff, false);
                    canvas.dot(fine(end), self.seen(6) * 256, accent(), 255);
                    canvas.dot(fine(end), self.seen(4) * 256, 0xffffff, 255);
                }
            }
        }
        for i in 0..count {
            let (x, y) = self.spot(one, i, Grip::New);
            let own = self.anchor == Some(i);
            for (half, color) in [(6, 0x1b1d40), (5, if own { 0xffffff } else { accent() }), (3, if own { accent() } else { 0xffffff })] {
                let half = self.seen(half);
                canvas.fill(&Rect::new(x - half, y - half, x + half, y + half), color);
            }
        }
    }
    /// Alle Effekte zum Malen, zwei nebeneinander
    fn draw_kinds(&self, page: &mut Page, column: &Rect) {
        page.choice(&Rect { bottom: column.top + 32, ..*column }, own(BORDER), &core::array::from_fn::<_, 3, _>(|i| (TOOLS[i], Act::Tool(i))), self.tool);
        let mut all: Vec<(Thumb, &str, Act, bool)> = Vec::new();
        if self.tool == BRUSH {
            all.extend(BRUSHES.iter().map(|&(name, _, brush, _)| (Thumb::Brush(brush), name, Act::Brush(brush), self.cells && self.brush == brush)));
        }
        // Schnee malt der Pinsel schon als Feld.
        all.extend(DRAWN.iter().filter(|one| self.tool != BRUSH || one.1 != trail::SNOW).map(|&(name, kind)| (Thumb::Drawn(kind), name, Act::Drawn(kind), !self.uses_cells() && self.tune.kind == kind)));
        let top = column.top + 44;
        let step = ((column.bottom - top + 8) / all.len().div_ceil(2) as i32).clamp(48, 86);
        let wide = (column.width() - 10) / 2;
        for ((thumb, name, act, chosen), i) in all.into_iter().zip(0..) {
            let area = Rect::sized(column.left + i % 2 * (wide + 10), top + i / 2 * step, wide, step - 6);
            page.hit(area, act);
            let picture = Rect { bottom: area.bottom - 20, ..area };
            if chosen || page.hot == Some(act) {
                page.canvas.rounded(&picture.grown(3), CONTROL_RADIUS + 3, if chosen { accent() } else { own(CONTROL) });
                page.canvas.rounded(&picture.grown(1), CONTROL_RADIUS + 1, own(HAIRLINE));
            }
            thumbs::draw(&mut page.canvas, page.cache, &picture, CONTROL_RADIUS, thumb);
            page.text(&NORMAL, 13, &Rect { top: area.bottom - 18, ..area }, 1, name, if chosen { INK } else { MUTED });
        }
    }
    /// Regler für das Ausgewählte oder für das, was als Nächstes kommt. Sie stehen neben dem Bild, damit dort jede Stelle frei bleibt.
    fn draw_tuning(&self, page: &mut Page, column: &Rect, top: i32) -> i32 {
        let one = self.chosen_trail();
        let kind = one.unwrap_or(&self.tune).kind;
        let name = DRAWN.iter().find(|drawn| drawn.1 == kind).map_or("", |drawn| drawn.0);
        let is_mask = one.map_or(self.tool == WAND, |one| matches!(one.shape, Shape::Mask(_)));
        let about = match (self.tool, one) {
            (PEN, Some(_)) if self.open => "Enter beendet die Linie",
            (_, Some(_)) if is_mask => "Liegt auf dem Bild",
            (_, Some(_)) => "Linie ausgewählt",
            (WAND, None) => "Klick etwas im Bild an",
            (PEN, None) => "Klick: Ecke, Ziehen: Kurve",
            _ => "Zieh damit über das Bild",
        };
        let mut top = page.head(column, top, name, about);
        let slides: &[(Slide, &str)] = if is_mask { &[(Slide::Force, "Stärke")] } else { &[(Slide::Force, "Stärke"), (Slide::Wide, "Breite"), (Slide::Bend, "Biegung")] };
        let row = |top: i32, high: i32| Rect::sized(column.left, top, column.width(), high);
        let high = SLIDE_HIGH * slides.len() as i32 + 6;
        page.card(&row(top, high + if is_mask { 0 } else { ROW_HIGH }));
        for (&(slide, name), i) in slides.iter().zip(0..) {
            let area = row(top + SLIDE_HIGH * i, SLIDE_HIGH);
            if i > 0 {
                page.line(&area);
            }
            let value = self.slide_value(slide);
            let about = match slide {
                Slide::Force => word(value, ["Leicht", "Mittel", "Kräftig"]).into(),
                Slide::Wide => word(value, ["Schmal", "Mittel", "Breit"]).into(),
                _ => format!("{} %", one.unwrap_or(&self.tune).bend),
            };
            page.slider(&area, slide, name, value, &about);
        }
        top += high;
        if !is_mask {
            page.line(&row(top, ROW_HIGH));
            page.switch(&row(top, ROW_HIGH), Act::Mirror, "Spiegeln", one.unwrap_or(&self.tune).mirrored);
            top += ROW_HIGH;
        }
        top + 12
    }
    /// Was schon auf diesem Bildschirm liegt, zum Auswählen
    fn draw_trails(&self, page: &mut Page, column: &Rect, top: i32) -> i32 {
        let all: Vec<(usize, &Trail)> = self.draft.lock.trails.iter().enumerate().filter(|one| usize::from(one.1.on) == self.tab).collect();
        if all.is_empty() {
            return top;
        }
        let top = page.head(column, top + 12, "Auf dem Bild", "Anklicken zum Ändern");
        let card = Rect::sized(column.left, top, column.width(), ROW_HIGH * all.len() as i32);
        page.card(&card);
        for (&(i, one), at) in all.iter().zip(0..) {
            let (row, act) = (Rect::sized(card.left, card.top + ROW_HIGH * at, card.width(), ROW_HIGH), Act::Trail(i));
            page.hit(row, act);
            if self.trail == Some(i) || page.hot == Some(act) {
                page.canvas.rounded(&Rect::new(row.left + 4, row.top + 4, row.right - 4, row.bottom - 3), CONTROL_RADIUS, own(if self.trail == Some(i) { BORDER } else { ELEVATED }));
            } else if at > 0 {
                page.line(&row);
            }
            thumbs::draw(&mut page.canvas, page.cache, &Rect::sized(row.left + 14, row.top + 7, 38, 32), 6, Thumb::Drawn(one.kind));
            let name = DRAWN.iter().find(|drawn| drawn.1 == one.kind).map_or("", |drawn| drawn.0);
            page.text(&NORMAL, 14, &Rect { left: row.left + 62, right: row.right - 60, ..row }, 0, name, INK);
            page.text(&NORMAL, 13, &Rect { right: row.right - 14, ..row }, 2, if one.anchors().is_empty() { "Fläche" } else { "Linie" }, MUTED);
        }
        card.bottom + 12
    }
    fn shows(&self, tab: usize) -> &[Show; MOST_SHOWS] {
        &self.draft.lock.look.shows[tab]
    }
    fn show_now(&self, kind: u32) -> Option<Show> {
        // Auf jedem Bildschirm ist er gleich eingestellt.
        [self.tab, 0, 1, 2].into_iter().flat_map(|tab| self.shows(tab)).find(|show| show.kind == kind).copied()
    }
    /// Schaltet einen Effekt auf einem der Bildschirme an oder aus. `false`: Dort laufen schon drei.
    fn set_show(&mut self, tab: usize, kind: u32, on: bool) -> bool {
        let new = self.show_now(kind).unwrap_or(Show { kind, amount: 50, wind: 25, speed: 50 });
        let shows = &mut self.draft.lock.look.shows[tab];
        match shows.iter().position(|show| show.kind == kind) {
            Some(at) if !on => {
                shows[at] = Show::default();
                shows.sort_by_key(|show| show.kind == 0);
            }
            None if on => match shows.iter_mut().find(|show| show.kind == 0) {
                Some(free) => *free = new,
                None => return false,
            },
            _ => {}
        }
        true
    }
    fn has(&self, flag: u32) -> bool {
        self.draft.lock.look.flags & flag != 0
    }
    fn is_on(&self, part: Part) -> bool {
        match part {
            Clock => if self.tab == ON_LOGIN { self.has(LOCK_LOGIN_CLOCK) } else { !self.has(LOCK_NO_CLOCK) },
            Date => self.has(LOCK_DATE),
            Ring => self.has(if self.tab == ON_LOGIN { LOCK_LOGIN_RING } else { LOCK_RING }),
            Seconds => self.has(LOCK_SECONDS),
            _ => true,
        }
    }
    fn turn(&mut self, part: Part, on: bool) {
        let login = self.tab == ON_LOGIN;
        let (flag, set) = match part {
            Clock if login => (LOCK_LOGIN_CLOCK, on),
            Clock => (LOCK_NO_CLOCK, !on),
            Date => (LOCK_DATE, on),
            Ring => (if login { LOCK_LOGIN_RING } else { LOCK_RING }, on),
            Seconds => (LOCK_SECONDS, on),
            _ => return,
        };
        let look = &mut self.draft.lock.look;
        look.flags = look.flags & !flag | if set { flag } else { 0 };
        if let Some(spot) = part.spot(self.tab) {
            look.spots[spot] = [AUTO; 2];
        }
        self.tick();
    }
    fn remove(&mut self) {
        if self.side == 2 && self.chosen_trail().is_some() {
            return self.change(|editor| {
                let (at, count) = (editor.anchor.filter(|_| editor.tool == PEN), editor.chosen_trail().map_or(0, |one| one.anchors().len()));
                match (at, editor.trail) {
                    (Some(at), _) if count > 2 => {
                        let left = editor.anchors_mut().map_or(0, |anchors| {
                            anchors.remove(at);
                            anchors.len()
                        });
                        if let Some(Shape::Path { closed, .. }) = editor.chosen_trail_mut().filter(|_| left < 3).map(|one| &mut one.shape) {
                            *closed = false;
                        }
                        editor.anchor = Some(at.min(left - 1));
                    }
                    (_, Some(i)) => {
                        editor.draft.lock.trails.remove(i);
                        (editor.trail, editor.anchor, editor.open) = (None, None, false);
                    }
                    _ => {}
                }
            });
        }
        let pick = mem::replace(&mut self.pick, Pick::Nothing);
        let (tab, brush) = (self.tab, self.brush);
        self.change(|editor| match pick {
            Pick::Part(part) if part.is_fixed() || part == Bar => editor.pick = pick,
            Pick::Part(part) => editor.turn(part, false),
            Pick::Show(kind) => {
                editor.set_show(tab, kind, false);
            }
            Pick::Nothing if editor.uses_cells() && brush != 0 => editor.painted_here().iter_mut().filter(|cell| **cell >> 5 == brush).for_each(|cell| *cell = 0),
            Pick::Nothing => {}
        });
    }
    fn painted_here(&mut self) -> &mut [u8] {
        &mut self.draft.lock.cells[self.tab * CELLS..][..CELLS]
    }
    fn has_layer(&self, brush: u8) -> bool {
        self.draft.lock.cells[self.tab * CELLS..][..CELLS].iter().any(|&cell| cell >> 5 == brush && cell & 31 != 0)
    }
    /// Malt von der letzten Stelle bis hierher.
    fn paint(&mut self, from: (i32, i32), to: (i32, i32)) {
        let [size, soft, strong] = self.set.map(|value| value.min(100) as i32);
        let (brush, size_of) = (self.brush, self.size);
        // In 1/16 Feldern
        let cell = |(x, y): (i32, i32)| (x * CELL_COLUMNS as i32 * 16 / size_of.0, y * CELL_ROWS as i32 * 16 / size_of.1);
        let (from, to) = (cell(from), cell(to));
        let radius = 10 + size * 3;
        let steps = ((to.0 - from.0).abs().max((to.1 - from.1).abs()) / 8).clamp(1, 400);
        let cells = self.painted_here();
        for step in 0..=steps {
            let (x, y) = (from.0 + (to.0 - from.0) * step / steps, from.1 + (to.1 - from.1) * step / steps);
            let range = |at: i32, most: usize| ((at - radius) / 16 - 1).clamp(0, most as i32)..((at + radius) / 16 + 2).clamp(0, most as i32);
            for row in range(y, CELL_ROWS) {
                for column in range(x, CELL_COLUMNS) {
                    let (dx, dy) = (column * 16 + 8 - x, row * 16 + 8 - y);
                    let far = (dx * dx + dy * dy).isqrt();
                    if far > radius {
                        continue;
                    }
                    // Bis hierhin gilt die volle Stärke, danach wird es weniger.
                    let hard = radius * (100 - soft) / 100;
                    let part = if far <= hard { 100 } else { (radius - far) * 100 / (radius - hard).max(1) };
                    let new = (part * if brush == 0 { 100 } else { strong.max(5) } * 31 / 10_000).clamp(i32::from(far <= hard), 31) as u8;
                    let cell = &mut cells[row as usize * CELL_COLUMNS + column as usize];
                    let old = *cell & 31;
                    *cell = if brush == 0 {
                        let left = old.min(31 - new);
                        if left == 0 { 0 } else { *cell & 0xe0 | left }
                    } else if *cell >> 5 == brush || old == 0 {
                        if new.max(old) == 0 { 0 } else { brush << 5 | new.max(old) }
                    } else if new >= old / 2 && new > 0 {
                        brush << 5 | new
                    } else {
                        *cell
                    };
                }
            }
        }
    }
    fn slide_to(&mut self, slide: Slide, value: u32) {
        let tab = self.tab;
        match slide {
            Slide::Force | Slide::Wide | Slide::Bend => {
                let set = |one: &mut Trail| match slide {
                    Slide::Force => one.strength = value.min(100) as u8,
                    Slide::Wide => one.width = 10 + value.min(100) as u16 * 3,
                    _ => one.bend = (value.min(100) * 3 / 2) as u8,
                };
                // Das Nächste wird wieder so.
                set(&mut self.tune);
                self.chosen_trail_mut().into_iter().for_each(set);
            }
            Slide::Brush => self.set[0] = value,
            Slide::Soft => self.set[1] = value,
            Slide::Strong => self.set[2] = value,
            Slide::Pace => self.draft.lock.look.pace[tab] = value,
            _ => if let Pick::Show(kind) = self.pick {
                for show in self.draft.lock.look.shows.iter_mut().flatten().filter(|show| show.kind == kind) {
                    *match slide {
                        Slide::Amount => &mut show.amount,
                        Slide::Wind => &mut show.wind,
                        _ => &mut show.speed,
                    } = value;
                }
            },
        }
        self.stale = true;
    }
    fn slide_value(&self, slide: Slide) -> u32 {
        let show = if let Pick::Show(kind) = self.pick { self.show_now(kind).unwrap_or_default() } else { Show::default() };
        let drawn = self.chosen_trail().unwrap_or(&self.tune);
        match slide {
            Slide::Force => drawn.strength.into(),
            Slide::Wide => u32::from(drawn.width.saturating_sub(10)) / 3,
            Slide::Bend => u32::from(drawn.bend).div_ceil(3) * 2,
            Slide::Brush => self.set[0],
            Slide::Soft => self.set[1],
            Slide::Strong => self.set[2],
            Slide::Pace => self.draft.lock.look.pace[self.tab],
            Slide::Amount => show.amount,
            Slide::Wind => show.wind,
            Slide::Speed => show.speed,
        }
    }
    fn set_picture(&mut self, key: Option<String>) {
        self.change(|editor| {
            if editor.tab == ON_DESKTOP {
                editor.draft.desk = key.unwrap_or(mem::take(&mut editor.draft.desk));
                // The evening of an imported wallpaper belongs to that one.
                editor.draft.evening = editor.first.evening.clone();
            } else {
                editor.draft.lock.picture = key;
            }
            let desk = editor.draft.desk.clone();
            editor.draft.lock.dodge(&desk);
        });
        self.all = None;
    }
    /// Puts an imported wallpaper on the screen that is shown. Takes effect with „Fertig“, like everything else.
    fn import(&mut self, path: &str) -> Result<(), &'static str> {
        let others = self.draft.lock.trails.iter().filter(|one| usize::from(one.on) != self.tab).count();
        let new = parcel::load(path)?;
        self.made.push(new.made);
        let all = new.all;
        if others + all.trails.len() > trail::MOST {
            return Err("Mit den gezogenen Effekten der anderen Bildschirme wären es mehr als 24. Lösch dort erst welche.");
        }
        let tab = self.tab;
        self.change(|editor| {
            if tab == ON_DESKTOP {
                (editor.draft.desk, editor.draft.evening) = (new.key, new.evening);
            } else {
                editor.draft.lock.picture = Some(new.key);
            }
            editor.painted_here().fill(0);
            editor.painted_here().iter_mut().zip(&all.cells).for_each(|(cell, &new)| *cell = new);
            let lock = &mut editor.draft.lock;
            (lock.look.shows[tab], lock.look.pace[tab], lock.hidden[tab]) = (all.shows, all.pace, all.hidden);
            lock.trails.retain(|one| usize::from(one.on) != tab);
            lock.trails.extend(all.trails.into_iter().map(|one| Trail { on: tab as u8, ..one }));
            if let Some(clock) = all.clock.filter(|_| tab == ON_LOCK) {
                let look = &mut lock.look;
                look.flags = look.flags & !grafik::parcel::CLOCK_FLAGS | clock.flags;
                (look.size, look.bold, look.place) = (clock.size, clock.bold, clock.place);
                look.spots[SPOT_DATE..=SPOT_RING].copy_from_slice(&clock.spots);
            } else {
                let desk = editor.draft.desk.clone();
                editor.draft.lock.dodge(&desk);
            }
        });
        (self.trail, self.anchor, self.all) = (None, None, None);
        self.settle_pick();
        self.tick();
        Ok(())
    }
    /// Throws away what imports have written, unless the wallpaper uses it.
    fn tidy(&mut self, used: &Draft) {
        let keys = [Some(&used.desk), used.evening.as_ref(), used.lock.picture.as_ref()];
        mem::take(&mut self.made).iter().filter(|made| !keys.iter().flatten().any(|key| made.is_used(key))).for_each(Made::remove);
    }
    /// Alles auf diesem Bildschirm wie am ersten Tag. Das Bild bleibt.
    fn reset(&mut self) {
        let tab = self.tab;
        self.change(|editor| {
            let (look, new) = (&mut editor.draft.lock.look, LockLook::FIRST);
            let (flags, spots) = match tab {
                ON_LOCK => {
                    (look.place, look.size, look.bold) = (new.place, new.size, new.bold);
                    (LOCK_RING | LOCK_DATE | LOCK_SECONDS | LOCK_NO_CLOCK, 0..SPOT_LOGIN_CLOCK)
                }
                ON_LOGIN => (LOCK_LOGIN_RING | LOCK_LOGIN_CLOCK, SPOT_LOGIN_CLOCK..SPOTS),
                _ => (0, 0..0),
            };
            look.flags = look.flags & !flags | new.flags & flags;
            look.spots[spots].fill([AUTO; 2]);
            (look.shows[tab], look.pace[tab], editor.draft.lock.hidden[tab]) = (new.shows[tab], new.pace[tab], 0);
            editor.painted_here().fill(0);
            editor.draft.lock.trails.retain(|one| usize::from(one.on) != tab);
        });
        self.settle_pick();
        self.tick();
    }

    // ---- Zeichnen -----------------------------------------------------------------------------------------------------------------

    /// Zeichnet, was sich geändert hat, und bringt es ins Fenster.
    fn redraw(&mut self) {
        let whole = self.render();
        self.invalidate(whole);
    }
    /// Zeichnet erst, wenn die Schlange leer ist. Die Maus meldet sich öfter, als ein Bild fertig wird, sonst hinkt es hinterher.
    fn later(&mut self) {
        self.due = true;
        self.invalidate(self.stale || self.has_ghost());
    }
    fn invalidate(&self, whole: bool) {
        let area = self.scale.around(&self.place);
        unsafe { InvalidateRect(self.window, if whole { null() } else { &area }, 0) };
    }
    fn has_ghost(&self) -> bool {
        matches!(self.hold, Hold::Card(_, _, true)) || self.is_out()
    }
    /// Zeichnet und sagt, ob sich mehr als das Abbild geändert hat.
    fn render(&mut self) -> bool {
        self.due = false;
        let ghost = self.has_ghost();
        let whole = self.stale || ghost;
        if self.stale {
            self.draw_page();
            self.stale = false;
        }
        if whole {
            let bottom = self.page.bounds().bottom;
            (0..bottom).for_each(|y| self.frame.row(y).copy_from_slice(self.page.read(y)));
        }
        if self.all.is_none() {
            // Die runden Ecken werden sonst mit jedem Bild dunkler.
            let place = self.place;
            for y in (place.top..place.bottom).filter(|_| !whole) {
                let row = place.left as usize..place.right as usize;
                self.frame.row(y)[row.clone()].copy_from_slice(&self.page.read(y)[row]);
            }
            self.draw_screen();
        }
        if ghost {
            self.draw_ghost();
            // Beim nächsten Mal ist sie woanders.
            self.stale = true;
        }
        self.pace();
        whole
    }
    /// Zieht die Maus gerade etwas vom Bildschirm herunter?
    fn is_out(&self) -> bool {
        matches!(self.hold, Hold::Part(part, _, _, true) if !part.is_fixed()) && !self.is_over(self.mouse)
    }
    /// Wie oft das Abbild sich bewegt. Steht alles, läuft auch kein Zeitgeber.
    fn pace(&mut self) {
        let shows = &self.draft.lock.look.shows[self.tab];
        let period = if self.all.is_some() || taskbar::look() & BAR_CALM != 0 { 0 } else { 
            show::pause(shows, &self.draft.lock.painted()[self.tab * CELLS..][..CELLS]).into_iter().chain(self.scenes.iter().filter_map(|one| one.1.pause())).min().unwrap_or(0) as u32
        };
        if period != self.period {
            self.period = period;
            self.last = unsafe { GetTickCount64() };
            unsafe { if period > 0 { SetTimer(self.window, MOVE, period, 0); } else { KillTimer(self.window, MOVE); } }
        }
    }
    fn draw_screen(&mut self) {
        let (key, lock) = (self.key(), self.tab != ON_DESKTOP);
        let (size, place) = ((self.place.width(), self.place.height()), self.place);
        if self.ground.as_ref().is_none_or(|ground| ground.0 != key || ground.1 != lock) {
            // Lässt es sich nicht lesen, sagt das „Fertig“. Bis dahin steht eine leere Fläche da.
            let mut image = stage::ground(&key, lock, size).or_else(|| Surface::new(size.0, size.1, own(BORDER)));
            image.iter_mut().for_each(crate::look::at_night);
            (self.ground, self.back) = (image.and_then(|image| Some((key.clone(), lock, Soft::new(&image)?.into(), image))), None);
        }
        let look = self.draft.lock.look;
        let part = self.tab == ON_LOGIN;
        if lock && self.back.as_ref().is_none_or(|(of, back)| !(is_same_veil(of, &look) && back.is_for(&key, part, size))) {
            self.back = self.ground.as_ref().and_then(|ground| self.scene(&look, |scene| Back::new(&key, &ground.3, ground.2.clone(), scene))).map(|back| (look, back));
        }
        self.fit_scenes();
        self.fit_wand();
        let Some(mut image) = Surface::new(size.0, size.1, 0) else { return };
        image.set_scale(self.small);
        let canvas = &mut Canvas::new(&mut image);
        match (&self.back, &self.ground) {
            (Some((_, back)), _) if lock => back.onto(canvas),
            (_, Some((.., ground))) => canvas.real().rows(&ground.bounds(), |y, first, row| row.copy_from_slice(&ground.read(y)[first as usize..][..row.len()])),
            _ => {}
        }
        let calm = taskbar::look() & BAR_CALM != 0;
        let under = match (&self.back, &self.ground) {
            (Some((_, back)), _) if lock => Some(&back.image),
            (_, Some((.., ground))) => Some(ground),
            _ => None,
        };
        if let Some(under) = under.filter(|_| !calm) {
            for drift in self.scenes.iter().filter_map(|one| one.1.drift(self.clock, 255)) {
                drift.draw(canvas, &|y, first, row| row.copy_from_slice(&under.read(y)[first as usize..][..row.len()]));
            }
        }
        self.scenes.iter().for_each(|one| one.1.light_into(canvas, 255));
        if !calm {
            let mut flakes = Vec::new();
            self.scenes.iter().for_each(|one| one.1.flakes(self.clock, 255, 900, &mut flakes));
            show::flakes(self.shows(self.tab), &self.draft.lock.painted()[self.tab * CELLS..][..CELLS], look.pace[self.tab], self.size, self.clock, 255, &mut flakes);
            flakes.iter().for_each(|flake| flake.draw(canvas));
        }
        if lock {
            let mut people = mem::take(&mut self.people);
            let crew = people.crew();
            let mut cache = mem::take(&mut self.cache);
            // Was gerade heruntergezogen wird, fehlt schon.
            let mut shown = look;
            if self.is_out() {
                if let Hold::Part(part, ..) = self.hold {
                    // Der Rest steht wieder so da wie vor dem Ziehen.
                    let kept = mem::replace(&mut self.draft.lock.look, self.first_of_drag.as_ref().map_or(look, |old| old.lock.look));
                    self.turn(part, false);
                    shown = mem::replace(&mut self.draft.lock.look, kept);
                }
            }
            if let Some((_, back)) = &self.back {
                let scene = Scene { look: &shown, size: self.size, scale: self.small, clock: &self.time[0], date: &self.time[1], arc: Arc::REST, part: Stand::all(if part { 1024 } else { 0 }), crew };
                stage::front(canvas, &mut cache, &scene, back, &mut people);
            }
            (self.people, self.cache) = (people, cache);
        } else {
            stage::desk(canvas, self.size);
        }
        self.draw_grid(canvas);
        if self.side == 2 {
            self.draw_painted(canvas);
            if let Some((_, mask)) = &self.under {
                // Immer blau: Die Farbe der Bedienung kann grau sein, auf einem grauen Bild sähe man sie nicht.
                trail::wash(canvas, mask, size, 0x4f7cff, 130);
            }
            if self.tool == PEN {
                self.draw_pen(canvas);
            }
        } else if let (Pick::Part(part), false) = (self.pick, self.is_out()) {
            if let Some(area) = self.area(part) {
                // Was übersteht, bekommt den Rahmen am Rand.
                frame(canvas, &area.meet(&Rect::new(4, 4, self.size.0 - 4, self.size.1 - 4)), self.small);
            }
        }
        let mut pixels = Vec::with_capacity((size.0 * size.1) as usize);
        (0..size.1).for_each(|y| pixels.extend_from_slice(&image.read(y)[..size.0 as usize]));
        stage::stamp(&mut Canvas::new(&mut self.frame), &place, self.scale.size(WINDOW_RADIUS), &pixels, size);
    }
    /// Das Raster und die Mitte, wenn beim Ziehen etwas darauf steht
    fn draw_grid(&self, canvas: &mut Canvas) {
        let (width, height) = self.size;
        let (count, middle) = (GRIDS[self.grid].1, (width / 2, height / 2));
        let thin = (100 / self.small.percent()).max(1);
        let mut line = |upright: bool, at: i32, wide: i32, amount: u32| {
            let area = if upright { Rect::sized(at - wide / 2, 0, wide, height) } else { Rect::sized(0, at - wide / 2, width, wide) };
            canvas.blend(&area, 0xffffff, amount);
        };
        if count > 0 {
            let amount = [0, 86, 66, 51][self.grid];
            for (upright, middle, whole) in [(true, middle.0, width), (false, middle.1, height)] {
                for step in 1.. {
                    let away = width * step / count;
                    if away > whole / 2 {
                        break;
                    }
                    line(upright, middle + away, thin, amount);
                    line(upright, middle - away, thin, amount);
                }
                line(upright, middle, 2 * thin, 216);
            }
        } else if let Hold::Part(part, _, _, true) = self.hold {
            let at = self.middle(part);
            if (at.0 - middle.0).abs() < 2 {
                line(true, middle.0, thin, 200);
            }
            if (at.1 - middle.1).abs() < 2 {
                line(false, middle.1, thin, 200);
            }
        }
    }
    /// Wo gemalt ist, liegt ein Hauch der Farbe des Pinsels. Um die Maus herum steht ein Kreis in seiner Größe.
    fn draw_painted(&self, canvas: &mut Canvas) {
        let cells = &self.draft.lock.painted()[self.tab * CELLS..][..CELLS];
        // Ein Hauch Farbe zeigt nur beim Malen, wo schon etwas liegt. Danach zeigt es der Effekt selbst, außer wenn sich nichts bewegen soll.
        let calm = taskbar::look() & BAR_CALM != 0;
        let is_seen = |brush: u8| calm || brush != BRUSH_GLITTER && matches!(self.hold, Hold::Paint(_));
        let strong = |x: i32, y: i32| {
            let cell = cells[y.clamp(0, CELL_ROWS as i32 - 1) as usize * CELL_COLUMNS + x.clamp(0, CELL_COLUMNS as i32 - 1) as usize];
            if cell >> 5 == 0 || !is_seen(cell >> 5) { (0, 0) } else { (cell >> 5, u32::from(cell & 31)) }
        };
        let whole = Rect::sized(0, 0, self.place.width(), self.place.height());
        if cells.iter().any(|&cell| cell >> 5 != 0 && is_seen(cell >> 5)) {
            canvas.real().rows(&whole, |y, _, row| {
                // In 1/16 Feldern, zwischen den vier nächsten Mitten gemittelt
                let down = (2 * y + 1) * CELL_ROWS as i32 * 8 / whole.bottom - 8;
                let (top, low) = (down.div_euclid(16), down.rem_euclid(16) as u32);
                for (x, pixel) in (0..).zip(row) {
                    let across = (2 * x + 1) * CELL_COLUMNS as i32 * 8 / whole.right - 8;
                    let (left, right) = (across.div_euclid(16), across.rem_euclid(16) as u32);
                    let near = [(left, top, (16 - right) * (16 - low)), (left + 1, top, right * (16 - low)), (left, top + 1, (16 - right) * low), (left + 1, top + 1, right * low)];
                    let (mut sum, mut most) = (0, (0, 0));
                    for (x, y, weight) in near {
                        let (brush, amount) = strong(x, y);
                        sum += amount * weight;
                        if amount * weight > most.1 {
                            most = (brush, amount * weight);
                        }
                    }
                    if most.0 != 0 {
                        *pixel = mix(*pixel, BRUSHES[usize::from(most.0) - 1].3, sum * 90 / (31 * 256));
                    }
                }
            });
        }
        if self.is_over(self.mouse) && self.tool == BRUSH {
            let (x, y) = self.onto(self.mouse);
            let radius = if self.cells { (10 + self.set[0].min(100) as i32 * 3) * self.size.0 / (16 * CELL_COLUMNS as i32) } else { i32::from(self.tune.width) * self.size.1 / 2000 }.max(self.seen(5));
            let thick = (200 / self.small.percent()).max(2);
            let mut path = Path::default();
            path.rounded(Rect::new(x - radius, y - radius, x + radius, y + radius), radius, radius);
            path.hole(Rect::new(x - radius, y - radius, x + radius, y + radius).grown(-thick), radius - thick, radius - thick);
            canvas.path(path, 0xffffff);
        }
    }
    /// Die Karte unter der Maus
    fn draw_ghost(&mut self) {
        // Beide sind solange ausgeliehen, der Rest wird nur gelesen.
        let mut frame = mem::replace(&mut self.frame, Surface::new(1, 1, 0).unwrap_or_else(|| unreachable!()));
        let mut cache = mem::take(&mut self.cache);
        self.draw_card(&mut Canvas::new(&mut frame), &mut cache);
        (self.frame, self.cache) = (frame, cache);
    }
    fn draw_card(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let (thumb, name) = match self.hold {
            Hold::Card(act, ..) => match self.card_of(act) {
                Some((thumb, name)) => (thumb, name),
                None => return,
            },
            Hold::Part(part, ..) => (Thumb::Part(part_thumb(part), &self.time), part.name()),
            _ => return,
        };
        let about = match self.hold {
            Hold::Part(..) => "loslassen entfernt",
            _ if self.is_over(self.mouse) => "loslassen",
            _ => "auf den Bildschirm ziehen",
        };
        let area = Rect::sized(self.mouse.0 - 60, self.mouse.1 - 40, 190, 72);
        shadow(canvas, &area, WINDOW_RADIUS, 8);
        block(canvas, cache, &area, thumb, (name, about), false, false, false);
    }
    fn card_of(&self, act: Act) -> Option<(Thumb<'_>, &'static str)> {
        Some(match act {
            Act::Part(part) => (Thumb::Part(part_thumb(part), &self.time), part.name()),
            Act::Show(kind) => (Thumb::Show(kind), SHOWS.iter().find(|show| show.2 == kind)?.0),
            _ => return None,
        })
    }

    fn draw_page(&mut self) {
        let mut surface = mem::replace(&mut self.page, Surface::new(1, 1, 0).unwrap_or_else(|| unreachable!()));
        let mut cache = mem::take(&mut self.cache);
        let (width, height) = self.size;
        let whole = Rect::new(0, 0, width, height);
        let mut page = Page { canvas: Canvas::new(&mut surface), cache: &mut cache, hits: Vec::new(), hot: self.hot, focus: self.focus, room: whole, moving: &self.moving };
        page.canvas.fill(&whole, own(HAIRLINE));
        page.button(Rect::sized(EDGE, 18, 105, 36), Act::Cancel, "Abbrechen", false);
        page.icon(Rect::sized(EDGE + 113, 18, 36, 36), Act::Undo, UNDO, !self.undo.is_empty());
        page.icon(Rect::sized(EDGE + 153, 18, 36, 36), Act::Redo, REDO, !self.redo.is_empty());
        page.button(Rect::sized(width - EDGE - 74, 18, 74, 36), Act::Done, "Fertig", true);
        page.button(Rect::sized(width - EDGE - 74 - 8 - 124, 18, 124, 36), Act::Reset, "Zurücksetzen", false);
        let tabs = Rect::sized((width - 364) / 2, 17, 364, 38);
        page.canvas.rounded(&tabs.grown(1), CONTROL_RADIUS + 1, own(BORDER));
        page.choice(&tabs, own(SURFACE), &core::array::from_fn::<_, 3, _>(|i| (TABS[i], Act::Tab(i))), self.tab);

        let left = Rect::new(EDGE, TOP, EDGE + COLUMN, height - EDGE);
        let screen = self.scale.around(&self.place);
        if self.all.is_some() {
            self.draw_all(&mut page, &Rect::new(left.right + EDGE, TOP, width - EDGE, height));
        } else {
            page.choice(&Rect { bottom: TOP + 32, ..left }, own(BORDER), &core::array::from_fn::<_, 3, _>(|i| (SIDES[i], Act::Side(i))), self.side);
            self.draw_left(&mut page, &Rect { top: TOP + 46, ..left });
            shadow(&mut page.canvas, &screen, WINDOW_RADIUS, 14);
            self.draw_below(&mut page, &screen);
            let right = Rect::new(width - EDGE - COLUMN, TOP, width - EDGE, height - 8);
            let bottom = {
                let mut inner = Page { canvas: page.canvas.clipped(&right.grown(6)), cache: page.cache, hits: Vec::new(), hot: page.hot, focus: page.focus, room: right.grown(6), moving: page.moving };
                let bottom = self.draw_right(&mut inner, &right.moved(0, -self.slid));
                page.hits.append(&mut inner.hits);
                bottom + self.slid
            };
            let most = (bottom - right.bottom).max(0);
            if self.slid > most {
                self.slid = most;
            }
        }
        self.hits = page.hits;
        (self.page, self.cache) = (surface, cache);
    }
    fn draw_left(&self, page: &mut Page, column: &Rect) {
        let fit = |count: i32, most: i32| ((column.height() + 8) / count.max(1)).clamp(52, most);
        let place = |i: i32, step: i32| Rect::sized(column.left, column.top + i * step, column.width(), step - if step > 80 { 10 } else { 8 });
        match self.side {
            0 if self.tab == ON_DESKTOP => {
                let row = place(0, 88);
                page.block(row, Act::BarSettings, Thumb::Bar, ("Taskleiste", "zu ihren Einstellungen"), false, false);
            }
            0 => {
                let parts: &[(Part, &str)] = if self.tab == ON_LOCK { &[(Clock, "groß und lesbar"), (Date, "Wochentag und Tag"), (Ring, "Milchglas um die Uhr"), (Seconds, "neben der Uhrzeit")] } else { &[(Clock, "mit dem Datum"), (Ring, "dreht sich beim Warten")] };
                for (&(part, about), i) in parts.iter().zip(0..) {
                    let on = self.is_on(part);
                    page.block(place(i, 88), Act::Part(part), Thumb::Part(part_thumb(part), &self.time), (part.name(), if on { "ist drauf" } else { about }), self.pick == Pick::Part(part), on);
                }
                if self.tab == ON_LOGIN {
                    let top = page.head(column, place(2, 88).top + 8, "Immer da", "Verschieben ja, entfernen nein");
                    let fixed: Vec<Part> = [Person, Input, List, Power].into_iter().filter(|&part| self.area(part).is_some()).collect();
                    let card = Rect::sized(column.left, top, column.width(), ROW_HIGH * fixed.len() as i32);
                    page.card(&card);
                    for (&part, i) in fixed.iter().zip(0..) {
                        let row = Rect::sized(card.left, card.top + ROW_HIGH * i, card.width(), ROW_HIGH);
                        let act = Act::Part(part);
                        page.hit(row, act);
                        if page.hot == Some(act) || self.pick == Pick::Part(part) {
                            page.canvas.rounded(&Rect::new(row.left + 4, row.top + 4, row.right - 4, row.bottom - 3), CONTROL_RADIUS, own(ELEVATED));
                        } else if i > 0 {
                            page.line(&row);
                        }
                        page.text(&NORMAL, 14, &Rect { left: row.left + 14, right: row.right - 40, ..row }, 0, part.name(), INK);
                        sign::sign(&mut page.canvas, sign::LOCK, row.right - 32, row.top + 14, 18, own(MUTED));
                    }
                }
            }
            1 => for ((name, about, kind, _), i) in SHOWS.into_iter().zip(0..) {
                let on = self.shows(self.tab).iter().any(|show| show.kind == kind);
                page.block(place(i, fit(8, 88)), Act::Show(kind), Thumb::Show(kind), (name, if on { "läuft" } else { about }), on, false);
            },
            _ => self.draw_kinds(page, column),
        }
    }
    /// Raster und Hintergründe unter dem Abbild
    fn draw_below(&self, page: &mut Page, screen: &Rect) {
        let top = screen.bottom + 10;
        page.text(&NORMAL, 14, &Rect::sized(screen.left, top, 48, 32), 0, "Raster", INK);
        let choice = Rect::sized(screen.left + 50, top, 208, 32);
        page.choice(&choice, own(BORDER), &core::array::from_fn::<_, 4, _>(|i| (GRIDS[i].0, Act::Grid(i))), self.grid);
        if self.grid > 0 {
            page.text(&NORMAL, 14, &Rect::sized(choice.right + 24, top, 64, 32), 0, "Einrasten", INK);
            page.knob(Rect::sized(choice.right + 94, top + 4, 44, 24), Act::Snap, self.snap);
        }
        let title = Rect::new(screen.left, top + 44, screen.right, top + 68);
        page.text(&BOLD, 15, &title, 0, "Hintergrund", INK);
        let more = Rect { left: title.right - 96, ..title };
        page.hit(more, Act::AllPictures);
        page.text(&NORMAL, 13, &more, 2, "Alle Bilder ›", if page.hot == Some(Act::AllPictures) { INK } else { MUTED });
        for (act, name, left) in [(Act::Export, "Exportieren …", 196), (Act::Import, "Importieren …", 296)] {
            let area = Rect { left: title.right - left, right: title.right - left + 96, ..title };
            page.hit(area, act);
            page.text(&NORMAL, 13, &area, 2, name, if page.hot == Some(act) { INK } else { MUTED });
        }
        let lock = self.tab != ON_DESKTOP;
        let count = (screen.width() / 112).clamp(4, 7);
        let words: &[(&str, Act)] = if lock { &[("Wie Schreibtisch", Act::SameAsDesk), ("Eigenes Bild …", Act::OwnPicture)] } else { &[("Eigenes Bild …", Act::OwnPicture)] };
        let place = |i: i32| Rect::new(screen.left + i * (screen.width() + 11) / count, top + 74, screen.left + (i + 1) * (screen.width() + 11) / count - 11, (top + 74 + 88).min(self.size.1 - 12));
        let chosen = self.chosen();
        // Das gewählte ist immer dabei, davor die mit dem Ring.
        let room = count as usize - words.len();
        let rings = self.tiles.iter().enumerate().filter(|(_, tile)| RINGS.iter().any(|ring| ring.key == tile.choice.key)).map(|(i, _)| i);
        let mut some: Vec<usize> = rings.chain((0..self.tiles.len()).filter(|&i| !RINGS.iter().any(|ring| ring.key == self.tiles[i].choice.key))).collect();
        let kept = chosen.and_then(|chosen| some.iter().position(|&i| i == chosen)).filter(|&at| at >= room);
        if let Some(at) = kept {
            let picture = some.remove(at);
            some.insert(room - 1, picture);
        }
        some.truncate(room);
        for (&i, at) in some.iter().zip(0..) {
            self.draw_tile(page, place(at), i, chosen == Some(i));
        }
        for (&(name, act), i) in words.iter().zip(some.len() as i32..) {
            let area = place(i);
            page.hit(area, act);
            if act == Act::SameAsDesk && self.draft.lock.picture.is_none() {
                page.canvas.rounded(&area.grown(4), 12, accent());
                page.canvas.rounded(&area.grown(2), 10, own(HAIRLINE));
            }
            page.canvas.field(&area, CONTROL_RADIUS, own(BORDER), own(if page.hot == Some(act) { ELEVATED } else { SURFACE }));
            page.text(&NORMAL, 13, &area.grown(-4), 1, name, INK);
        }
    }
    fn chosen(&self) -> Option<usize> {
        let key = if self.tab == ON_DESKTOP { &self.draft.desk } else { self.draft.lock.picture.as_ref()? };
        self.tiles.iter().position(|tile| tile.choice.key.eq_ignore_ascii_case(key))
    }
    fn draw_tile(&self, page: &mut Page, area: Rect, i: usize, chosen: bool) {
        page.hit(area, Act::Tile(i));
        if chosen || page.hot == Some(Act::Tile(i)) {
            page.canvas.rounded(&area.grown(4), 12, if chosen { accent() } else { own(BORDER) });
            page.canvas.rounded(&area.grown(2), 10, own(HAIRLINE));
        }
        page.canvas.rounded(&area, CONTROL_RADIUS, own(BORDER));
        let real = self.scale.rect(&area);
        let size = (real.width(), real.height());
        match self.tiles[i].pixels.as_ref() {
            Some(pixels) if !pixels.is_empty() => {
                let pixels = grafik::cover(&Picture { width: TILE.0, height: TILE.1, pixels: pixels.clone() }, size.0, size.1);
                stage::stamp(&mut page.canvas, &real, self.scale.size(CONTROL_RADIUS), &pixels, size);
            }
            Some(_) => page.text(&NORMAL, 13, &area.grown(-4), 1, "Nicht lesbar", MUTED),
            None => {}
        }
    }
    fn draw_all(&self, page: &mut Page, area: &Rect) {
        let head = Rect { bottom: area.top + 32, ..*area };
        let back = Rect::sized(head.left - 4, head.top, 160, 32);
        page.hit(back, Act::AllPictures);
        sign::sign(&mut page.canvas, sign::BACK, back.left, back.top + 7, 18, own(INK));
        page.text(&BOLD, 16, &Rect { left: back.left + 24, ..head }, 0, "Alle Bilder", INK);
        page.text(&NORMAL, 13, &Rect { left: back.left + 122, ..head }, 0, &format!("{}", self.tiles.len()), MUTED);
        let room = Rect { top: head.bottom + 6, ..*area };
        let mut inner = Page { canvas: page.canvas.clipped(&room), cache: page.cache, hits: Vec::new(), hot: page.hot, focus: page.focus, room, moving: page.moving };
        for (area, i) in self.grid_of(&room) {
            self.draw_tile(&mut inner, area, i, self.chosen() == Some(i));
            inner.text(&NORMAL, 13, &Rect::sized(area.left, area.bottom + 6, area.width(), 20), 0, &self.tiles[i].choice.name, INK);
        }
        page.hits.append(&mut inner.hits);
    }
    fn grid_of(&self, room: &Rect) -> Vec<(Rect, usize)> {
        let columns = ((room.width() + 16) / 226).max(1);
        let width = (room.width() - 8 + 16) / columns - 16;
        let high = width * 10 / 16;
        (0..self.tiles.len()).map(|i| {
            let (column, row) = (i as i32 % columns, i as i32 / columns);
            (Rect::sized(room.left + 5 + column * (width + 16), room.top + 6 + row * (high + 42) - self.all.unwrap_or(0), width, high), i)
        }).collect()
    }
    /// Rechte Spalte: was ausgewählt ist und was sich daran ändern lässt. Liefert ihre Unterkante.
    fn draw_right(&self, page: &mut Page, column: &Rect) -> i32 {
        let look = &self.draft.lock.look;
        let row = |top: i32, high: i32| Rect::sized(column.left, top, column.width(), high);
        let mut top = column.top;
        let remove = |page: &mut Page, top: i32, name: &str| {
            let area = row(top, 52);
            page.hit(area, Act::Remove);
            page.canvas.field(&area, WINDOW_RADIUS, own(BORDER), own(if page.hot == Some(Act::Remove) { ELEVATED } else { SURFACE }));
            page.text(&NORMAL, 14, &Rect { left: area.left + 14, ..area }, 0, name, INK);
            sign::sign(&mut page.canvas, sign::BIN, area.right - 34, area.top + 16, 20, own(INK));
            area.bottom + 32
        };
        if taskbar::look() & BAR_CALM != 0 && self.side > 0 {
            top = page.head(column, top, "Weniger Bewegung ist an", "Effekte sind deshalb nicht zu sehen.") + 8;
        }
        if self.side == 2 && !self.uses_cells() {
            top = self.draw_tuning(page, column, top);
            if self.chosen_trail().is_some() {
                top = remove(page, top, "Löschen") - 20;
            }
            return self.draw_trails(page, column, top);
        }
        if self.side == 2 {
            let (name, _, brush, _) = *BRUSHES.iter().find(|one| one.2 == self.brush).unwrap_or(&BRUSHES[0]);
            top = page.head(column, top, name, "Pinsel ausgewählt");
            let mut slides = vec![(Slide::Brush, "Pinselgröße"), (Slide::Soft, "Weiche Kante")];
            if brush != 0 {
                slides.extend([(Slide::Strong, "Stärke"), (Slide::Pace, "Tempo")]);
            }
            let card = row(top, SLIDE_HIGH * slides.len() as i32 + 6);
            page.card(&card);
            for (&(slide, name), i) in slides.iter().zip(0..) {
                let value = self.slide_value(slide);
                let about = match slide {
                    Slide::Brush => format!("{}", value.max(1)),
                    Slide::Pace => word(value, ["Ruhig", "Mittel", "Schnell"]).into(),
                    Slide::Soft => word(value, ["Hart", "Mittel", "Weich"]).into(),
                    _ => word(value, ["Leicht", "Mittel", "Kräftig"]).into(),
                };
                let area = row(top + SLIDE_HIGH * i, SLIDE_HIGH);
                if i > 0 {
                    page.line(&area);
                }
                page.slider(&area, slide, name, value, &about);
            }
            top = card.bottom + 24;
            let layers: Vec<_> = BRUSHES.iter().filter(|one| one.2 != 0 && self.has_layer(one.2)).collect();
            if layers.is_empty() {
                top = page.head(column, top, "Gemalt", "Noch nichts. Mal auf das Bild.");
                return self.draw_trails(page, column, top - 12);
            }
            top = page.head(column, top, "Gemalt", "Jede Schicht einzeln");
            let high = 46;
            page.card(&row(top, high * layers.len() as i32));
            for (&&(name, _, brush, _), i) in layers.iter().zip(0..) {
                let area = row(top + high * i, high);
                if i > 0 {
                    page.line(&area);
                }
                thumbs::draw(&mut page.canvas, page.cache, &Rect::sized(area.left + 14, area.top + 7, 38, 32), 6, Thumb::Brush(brush));
                page.switch(&Rect { left: area.left + 46, ..area }, Act::Layer(brush), name, self.draft.lock.hidden[self.tab] >> brush & 1 == 0);
            }
            top += high * layers.len() as i32 + 12;
            page.card(&row(top, 52));
            page.switch(&row(top, 52), Act::Painted, "Gemaltes zeigen", layers.iter().any(|one| self.draft.lock.hidden[self.tab] >> one.2 & 1 == 0));
            top += 64;
            if brush != 0 && self.has_layer(brush) {
                top = remove(page, top, "Schicht entfernen");
            }
            return self.draw_trails(page, column, top);
        }
        match self.pick {
            Pick::Show(kind) => {
                let (name, _, _, windy) = *SHOWS.iter().find(|show| show.2 == kind).unwrap_or(&SHOWS[0]);
                top = page.head(column, top, name, "Ausgewählt");
                let mut slides = vec![(Slide::Amount, "Menge", ["Leicht", "Mittel", "Viel"])];
                if windy {
                    slides.push((Slide::Wind, "Wind", ["Leicht", "Mittel", "Stark"]));
                }
                slides.push((Slide::Speed, "Tempo", ["Ruhig", "Mittel", "Schnell"]));
                let card = row(top, SLIDE_HIGH * slides.len() as i32 + 6);
                page.card(&card);
                for (&(slide, name, words), i) in slides.iter().zip(0..) {
                    let area = row(top + SLIDE_HIGH * i, SLIDE_HIGH);
                    if i > 0 {
                        page.line(&area);
                    }
                    let value = self.slide_value(slide);
                    page.slider(&area, slide, name, value, word(value, words));
                }
                top = page.head(column, card.bottom + 24, "Zeigen auf", "Für diesen Effekt");
                page.card(&row(top, 3 * ROW_HIGH));
                for (tab, i) in (0..3).zip(0..) {
                    let area = row(top + ROW_HIGH * i, ROW_HIGH);
                    if i > 0 {
                        page.line(&area);
                    }
                    page.switch(&area, Act::On(tab), TABS[tab], self.shows(tab).iter().any(|show| show.kind == kind));
                }
                return remove(page, top + 3 * ROW_HIGH + 12, "Entfernen");
            }
            Pick::Part(Bar) => {
                top = page.head(column, top, "Taskleiste", "Ausgewählt");
                page.button(row(top, 40), Act::BarSettings, "Einstellungen öffnen", false);
                return top + 40;
            }
            Pick::Part(part) => {
                top = page.head(column, top, part.name(), "Ausgewählt");
                let moved = part.spot(self.tab).is_some_and(|spot| look.spots[spot] != [AUTO; 2]);
                let mut rows: Vec<(&str, Act, bool)> = Vec::new();
                if part == Clock {
                    rows.push(("Kräftige Schrift", Act::Bold, look.bold != 0));
                    if self.tab == ON_LOCK {
                        rows.push(("Weicht Motiv aus", Act::Motif, self.draft.lock.motif));
                    }
                }
                if matches!(part, Date | Ring) && self.tab == ON_LOCK {
                    rows.push(("Folgt der Uhr", Act::Usual, !moved));
                }
                if matches!(part, Person | Input) {
                    rows.push(("Zusammen bewegen", Act::With, self.with));
                }
                let sized = part == Clock && self.tab == ON_LOCK;
                let count = rows.len() as i32 + i32::from(sized);
                if count > 0 {
                    page.card(&row(top, count * ROW_HIGH));
                    if sized {
                        let area = row(top, ROW_HIGH);
                        page.text(&NORMAL, 14, &Rect { left: area.left + 14, ..area }, 0, "Größe", INK);
                        page.choice(&Rect::sized(area.right - 14 - 93, area.top + 7, 93, 32), own(ELEVATED), &[("S", Act::Size(0)), ("M", Act::Size(1)), ("L", Act::Size(2))], look.size as usize);
                    }
                    for (&(name, act, on), i) in rows.iter().zip(i32::from(sized)..) {
                        let area = row(top + ROW_HIGH * i, ROW_HIGH);
                        if i > 0 {
                            page.line(&area);
                        }
                        page.switch(&area, act, name, on);
                    }
                    top += count * ROW_HIGH + 12;
                }
                if part.is_fixed() {
                    let card = row(top, 64);
                    page.card(&card);
                    sign::sign(&mut page.canvas, sign::LOCK, card.left + 14, card.top + 23, 18, own(MUTED));
                    let text = Rect { left: card.left + 44, right: card.right - 8, ..card };
                    page.text(&NORMAL, 13, &Rect { bottom: card.top + 32, top: card.top + 12, ..text }, 0, "Gehört zum Anmelden", INK);
                    page.text(&NORMAL, 13, &Rect { top: card.top + 32, bottom: card.top + 52, ..text }, 0, "und bleibt immer da.", INK);
                    top = card.bottom + 12;
                }
                if moved && !(matches!(part, Date | Ring) && self.tab == ON_LOCK) {
                    page.button(row(top, 40), Act::Usual, "An die übliche Stelle", false);
                    top += 52;
                }
                if !part.is_fixed() {
                    top = remove(page, top, "Entfernen");
                }
            }
            Pick::Nothing if self.side == 1 => return page.head(column, top, "Effekte", "Bis zu drei zugleich"),
            Pick::Nothing => {}
        }
        if self.tab == ON_LOCK {
            top = page.head(column, top, "Vorlagen", "Fertig angeordnet");
            for (i, (at, _)) in (0..4).zip(lock::TEMPLATES).enumerate() {
                let area = Rect::sized(column.left + at % 2 * 113, top + at / 2 * 70, 103, 60);
                let act = Act::Template(i);
                page.hit(area, act);
                if lock::with_template(look, i) == *look || page.hot == Some(act) {
                    page.canvas.rounded(&area.grown(3), 11, if page.hot == Some(act) { own(CONTROL) } else { accent() });
                }
                thumbs::draw(&mut page.canvas, page.cache, &area, 8, Thumb::Template(i));
            }
            top += 140;
        } else if self.pick == Pick::Nothing {
            let (name, about) = if self.tab == ON_LOGIN { ("Anmelden", "Zieh etwas im Bild an seine Stelle.") } else { ("Schreibtisch", "Bild, Effekte und Gemaltes") };
            top = page.head(column, top, name, about);
        }
        top
    }
}
/// Ohne Unterschied für den Schleier? Dann reicht der alte.
fn is_same_veil(old: &LockLook, new: &LockLook) -> bool {
    LockLook { shows: old.shows, pace: old.pace, ..*new } == *old
}
fn part_thumb(part: Part) -> thumbs::Kind {
    match part {
        Date => thumbs::Kind::Date,
        Ring => thumbs::Kind::Ring,
        Seconds => thumbs::Kind::Seconds,
        _ => thumbs::Kind::Clock,
    }
}
/// Weicher Schatten um eine Fläche, nach außen schwächer
fn shadow(canvas: &mut Canvas, area: &Rect, radius: i32, wide: i32) {
    let scale = canvas.scale();
    for i in 0..wide {
        let mut path = Path::default();
        path.rounded(area.grown(i).moved(0, wide / 3), radius + i, radius + i);
        path.stretch(scale);
        let mut mask = path.fill(&canvas.real().visible());
        mask.cover.iter_mut().for_each(|cover| *cover /= 5 * wide as u8);
        canvas.mask(&mask, 0, 0, INK);
    }
}
/// Weißer Rahmen mit vier runden Griffen, auf jedem Maßstab gleich dick
fn frame(canvas: &mut Canvas, area: &Rect, small: Scale) {
    let to = |value: i32| (value * 100 / small.percent()).max(1);
    let (thick, radius) = (to(2), to(8));
    // Auf hellen Bildern hebt ihn ein dunkler Hauch ab.
    for (wide, color, amount) in [(to(1), INK, 5), (0, 0xffffff, 1)] {
        let mut path = Path::default();
        path.rounded(area.grown(wide), radius + wide, radius + wide);
        path.hole(area.grown(-thick - wide), radius - thick - wide, radius - thick - wide);
        path.stretch(small);
        let mut mask = path.fill(&canvas.real().visible());
        mask.cover.iter_mut().for_each(|cover| *cover /= amount);
        canvas.mask(&mask, 0, 0, color);
    }
    let half = thick / 2;
    for (x, y) in [(area.left + half, area.top + half), (area.right - half, area.top + half), (area.left + half, area.bottom - half), (area.right - half, area.bottom - half)] {
        canvas.dot((x * 256, y * 256), to(7) * 256, 0, 40);
        canvas.dot((x * 256, y * 256), to(6) * 256, 0xffffff, 255);
    }
}

// ---- Bedienen ---------------------------------------------------------------------------------------------------------------------

unsafe fn tell(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
/// Übernimmt alles. Klappt etwas nicht, bleibt der Editor offen und sagt es.
unsafe fn finish(window: u64) {
    let Some(editor) = editor(window) else { return };
    if editor.open {
        editor.change(Editor::end_path);
    }
    let (draft, desk, evening) = (editor.draft.clone(), editor.draft.desk != editor.first.desk, editor.draft.evening != editor.first.evening);
    let done = (|| {
        if evening {
            wallpaper::choose_evening(draft.evening.as_deref())?;
        }
        if desk {
            wallpaper::choose(&draft.desk)?;
        }
        draft.lock.apply()?;
        if draft.lock.save() { Ok(()) } else { Err("Es gilt jetzt, ließ sich aber nicht merken. Nach einem Neustart ist wieder das alte da.") }
    })();
    match done {
        Ok(()) => {
            editor.first = draft;
            DestroyWindow(window);
        }
        Err(message) => tell(window, message),
    }
}
unsafe fn cancel(window: u64) {
    let changed = editor(window).is_some_and(|editor| editor.draft != editor.first);
    // MB_YESNO, MB_ICONQUESTION, MB_DEFBUTTON2: Ein Druck auf Enter soll nichts wegwerfen. 6 = IDYES
    if !changed || MessageBoxW(window, wide("Sollen deine Änderungen verworfen werden?").as_ptr(), wide(NAME).as_ptr(), 0x124) == 6 {
        DestroyWindow(window);
    }
}
unsafe fn import(window: u64, path: &str) {
    let Some(editor) = editor(window) else { return };
    if editor.open {
        editor.change(Editor::end_path);
    }
    let done = editor.import(path);
    editor.look_around();
    editor.stale = true;
    editor.redraw();
    PostMessageW(window, crate::NEXT, 0, 0);
    if let Err(message) = done {
        tell(window, message);
    }
}
unsafe fn export(window: u64) {
    let Some(editor) = editor(window) else { return };
    if editor.open {
        editor.change(Editor::end_path);
        editor.redraw();
    }
    let (key, draft, tab) = (editor.key(), editor.draft.clone(), editor.tab);
    let Some(path) = save_as(window, &wallpaper::name(&key)) else { return };
    let own = parcel::pack(&draft.lock, tab, &key, draft.evening.as_deref()).and_then(|all| parcel::save(&path, &all).map(|()| parcel::has_own(&all)));
    match own {
        Ok(true) => {
            let text = "Gespeichert. Dein Bild steckt mit in der Datei, aber ohne Ort und Kamera.\n\nIst es nicht von dir? Dann frag, bevor du die Datei weitergibst.";
            MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x40);
        }
        Ok(false) => {}
        Err(message) => tell(window, message),
    }
}
unsafe fn save_as(window: u64, name: &str) -> Option<String> {
    let mut file = [0u16; 1024];
    let name = wide(&format!("{}{}", name.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).take(60).collect::<String>(), parcel::ENDING));
    file[..name.len()].copy_from_slice(&name);
    let (folder, filter, caption, ending) = (wide(&crate::places::pictures()), wide(parcel::FILTER), wide("Hintergrund exportieren"), wide(&parcel::ENDING[1..]));
    // OFN_OVERWRITEPROMPT, OFN_HIDEREADONLY, OFN_PATHMUSTEXIST
    let mut request = crate::Request::new(window, &filter, &mut file, &folder, &caption, 0x806);
    request.rest[0] = ending.as_ptr() as u64;
    (crate::about::GetSaveFileNameW(&mut request) != 0).then(|| String::from_utf16_lossy(crate::slice(file.as_ptr())))
}
unsafe fn act(window: u64, what: Act) {
    let Some(editor) = editor(window) else { return };
    editor.stale = true;
    let tab = editor.tab;
    match what {
        Act::Cancel => return cancel(window),
        Act::Done => return finish(window),
        Act::Undo => editor.go_back(false),
        Act::Redo => editor.go_back(true),
        Act::Reset => editor.reset(),
        Act::Tab(to) => {
            editor.go(to, editor.side, editor.tool);
            if editor.all.is_some() {
                editor.all = None;
            }
        }
        Act::Side(to) => editor.go(tab, to, editor.tool),
        Act::Part(part) => {
            editor.pick = Pick::Part(part);
            if !editor.is_on(part) {
                editor.change(|editor| editor.turn(part, true));
            }
        }
        Act::Show(kind) => {
            let (is_on, is_picked) = (editor.shows(tab).iter().any(|show| show.kind == kind), editor.pick == Pick::Show(kind));
            let mut fits = true;
            // Der erste Klick wählt aus, was läuft, der zweite schaltet es ab.
            if !is_on || is_picked {
                editor.change(|editor| fits = editor.set_show(tab, kind, !is_on));
            }
            editor.pick = if is_on && is_picked { Pick::Nothing } else if fits { Pick::Show(kind) } else { editor.pick };
            if !fits {
                editor.redraw();
                return tell(window, "Mehr als drei Effekte zugleich gehen nicht. Nimm erst einen anderen weg.");
            }
        }
        Act::Brush(brush) => {
            editor.go(tab, editor.side, BRUSH);
            (editor.brush, editor.cells) = (brush, true);
        }
        Act::Tool(tool) => editor.go(tab, editor.side, tool),
        Act::Drawn(kind) => {
            // Ist etwas ausgewählt, wird es dazu.
            if editor.chosen_trail().is_some() {
                editor.change(|editor| editor.chosen_trail_mut().into_iter().for_each(|one| one.kind = kind));
            }
            (editor.tune.kind, editor.cells) = (kind, false);
        }
        Act::Mirror => {
            let on = !editor.chosen_trail().unwrap_or(&editor.tune).mirrored;
            editor.tune.mirrored = on;
            editor.change(|editor| editor.chosen_trail_mut().into_iter().for_each(|one| one.mirrored = on));
        }
        Act::Trail(i) => {
            let Some((is_line, kind)) = editor.draft.lock.trails.get(i).map(|one| (!one.anchors().is_empty(), one.kind)) else { return };
            if editor.trail != Some(i) {
                editor.go(tab, editor.side, if is_line { PEN } else { WAND });
                (editor.trail, editor.tune.kind) = (Some(i), kind);
            }
        }
        Act::Full => {
            editor.redraw();
            return tell(window, "Mehr als 24 gezogene Effekte gehen nicht. Lösch erst einen anderen.");
        }
        Act::Grid(grid) => editor.grid = grid,
        Act::Snap => editor.snap = !editor.snap,
        Act::Tile(i) => {
            if let Some(key) = editor.tiles.get(i).filter(|tile| tile.pixels.as_ref().is_none_or(|pixels| !pixels.is_empty())).map(|tile| tile.choice.key.clone()) {
                editor.set_picture(Some(key));
            }
        }
        Act::SameAsDesk => editor.set_picture(None),
        Act::OwnPicture => {
            if let Some(path) = crate::pick(window) {
                editor.set_picture(Some(path));
                editor.look_around();
                PostMessageW(window, crate::NEXT, 0, 0);
            }
        }
        Act::Import => {
            let folder = wide(&crate::places::pictures());
            if let Some(path) = crate::open_file(window, "Hintergrund importieren", parcel::FILTER, &folder) {
                return import(window, &path);
            }
        }
        Act::Export => return export(window),
        Act::AllPictures => {
            editor.all = if editor.all.is_some() { None } else { Some(0) };
            PostMessageW(window, crate::NEXT, 0, 0);
        }
        Act::Size(size) => editor.change(|editor| editor.draft.lock.look.size = size),
        Act::Bold => editor.change(|editor| editor.draft.lock.look.bold ^= 1),
        Act::Motif => editor.change(|editor| {
            editor.draft.lock.motif = !editor.draft.lock.motif;
            let desk = editor.draft.desk.clone();
            editor.draft.lock.dodge(&desk);
        }),
        Act::Usual => if let Pick::Part(part) = editor.pick {
            let Some(spot) = part.spot(tab) else { return };
            if editor.draft.lock.look.spots[spot] == [AUTO; 2] {
                // „Folgt der Uhr“ aus: Von jetzt an bleibt es hier stehen.
                let at = editor.middle(part);
                editor.change(|editor| editor.put(part, at));
            } else {
                editor.change(|editor| {
                    let mut look = editor.draft.lock.look;
                    look.spots[spot] = [AUTO; 2];
                    if editor.with && matches!(part, Person | Input) {
                        (look.spots[SPOT_PERSON], look.spots[SPOT_INPUT]) = ([AUTO; 2], [AUTO; 2]);
                    }
                    if editor.is_usable(&look) {
                        editor.draft.lock.look = look;
                    }
                });
            }
        },
        Act::With => editor.with = !editor.with,
        Act::Remove => editor.remove(),
        Act::Template(i) => {
            editor.change(|editor| editor.draft.lock.look = lock::with_template(&editor.draft.lock.look, i));
            editor.tick();
            editor.settle_pick();
        }
        Act::On(to) => if let Pick::Show(kind) = editor.pick {
            let on = editor.shows(to).iter().any(|show| show.kind == kind);
            let mut fits = true;
            editor.change(|editor| fits = editor.set_show(to, kind, !on));
            editor.settle_pick();
            if !fits {
                return tell(window, "Dort laufen schon drei Effekte. Nimm erst einen anderen weg.");
            }
        },
        Act::Layer(brush) => editor.change(|editor| editor.draft.lock.hidden[tab] ^= 1 << brush),
        Act::Painted => editor.change(|editor| {
            let there = (BRUSH_FOG..=BRUSH_FIREFLIES).filter(|&brush| editor.has_layer(brush)).fold(0, |all, brush| all | 1 << brush);
            let hidden = &mut editor.draft.lock.hidden[tab];
            *hidden = if *hidden & there == there { *hidden & !there } else { *hidden | there };
        }),
        Act::BarSettings => {
            ShellExecuteW(0, wide("open").as_ptr(), wide(PROGRAM).as_ptr(), wide("ms-settings:taskbar").as_ptr(), null(), 1);
        }
        Act::Slide(_) => {}
    }
    editor.redraw();
}
impl Editor {
    fn hit(&self, (x, y): (i32, i32)) -> Option<(Rect, Act)> {
        self.hits.iter().rev().find(|hit| hit.0.contains(x, y)).copied()
    }
    fn slide_area(&self, slide: Slide) -> Option<Rect> {
        self.hits.iter().find(|hit| hit.1 == Act::Slide(slide)).map(|hit| hit.0)
    }
    fn follow_slide(&mut self, slide: Slide, x: i32) {
        if let Some(area) = self.slide_area(slide) {
            self.slide_to(slide, self.moving.value(x - area.left, area.width(), 100) as u32);
            self.move_slide();
        }
    }
    /// Nächstes Bild des Reglers, der sich bewegt. Ist sonst alles gezeichnet, dann nur er.
    fn move_slide(&mut self) {
        let Some(slide) = self.moving.what() else {
            unsafe { KillTimer(self.window, SLIDE) };
            return;
        };
        let Some(area) = self.slide_area(slide) else {
            // Er ist nicht mehr zu sehen.
            self.moving = Moving::default();
            return;
        };
        let value = (self.slide_value(slide).min(100) as i32, 100);
        let changed = self.moving.advance(value, taskbar::look() & BAR_CALM != 0);
        unsafe { SetTimer(self.window, SLIDE, 15, 0) };
        // Halb hinausgescrollt oder mit einem Rahmen darum wird alles neu.
        let whole = area.height() < 20 || self.focus == Some(Act::Slide(slide));
        if !changed || self.stale || whole {
            self.stale |= changed;
            return;
        }
        let band = slider::band(&area);
        let mut canvas = Canvas::new(&mut self.page);
        canvas.fill(&band, own(SURFACE));
        slider::draw(&mut canvas, &area, &self.moving.shown(slide, area.width(), value), SURFACE);
        let real = self.scale.rect(&band);
        for y in real.top..real.bottom {
            let row = real.left as usize..real.right as usize;
            self.frame.row(y)[row.clone()].copy_from_slice(&self.page.read(y)[row]);
        }
        unsafe { InvalidateRect(self.window, &band, 0) };
    }
    /// Die Taste geht hinunter. Was sich ziehen lässt, tut erst beim Loslassen etwas.
    fn press(&mut self, at: (i32, i32)) -> Option<Act> {
        (self.focus, self.mouse) = (None, at);
        self.stale = true;
        self.first_of_drag = Some(self.draft.clone());
        if self.is_over(at) {
            if self.side == 2 && !self.uses_cells() {
                let here = self.onto(at);
                return match self.tool {
                    WAND => self.press_wand(here),
                    PEN => self.press_pen(here),
                    _ => self.press_draw(here),
                };
            }
            if self.side == 2 {
                let here = self.onto(at);
                self.paint(here, here);
                self.hold = Hold::Paint(here);
            } else {
                let part = self.under(at);
                self.pick = part.map_or(Pick::Nothing, Pick::Part);
                if let Some(part) = part.filter(|&part| part != Bar) {
                    self.hold = Hold::Part(part, at, self.middle(part), false);
                }
                return part.filter(|&part| part == Bar).map(|_| Act::BarSettings);
            }
            return None;
        }
        let (_, act) = self.hit(at)?;
        match act {
            Act::Slide(slide) => {
                self.hold = Hold::Slide(slide);
                if let Some(area) = self.slide_area(slide) {
                    let value = (self.slide_value(slide).min(100) as i32, 100);
                    self.moving.grab(slide, at.0 - area.left, area.width(), value);
                }
                self.follow_slide(slide, at.0);
                None
            }
            Act::Part(part) if !part.is_fixed() => {
                self.hold = Hold::Card(act, at, false);
                None
            }
            Act::Show(_) => {
                self.hold = Hold::Card(act, at, false);
                None
            }
            _ => Some(act),
        }
    }
    fn drag(&mut self, at: (i32, i32)) {
        self.mouse = at;
        let far = |from: (i32, i32)| (at.0 - from.0).abs() + (at.1 - from.1).abs() > 4;
        match self.hold {
            Hold::Part(part, from, middle, moved) if moved || far(from) => {
                self.hold = Hold::Part(part, from, middle, true);
                if part != Seconds && !self.is_out() {
                    let (now, first) = (self.onto(at), self.onto(from));
                    let to = self.snapped((middle.0 + now.0 - first.0, middle.1 + now.1 - first.1));
                    self.put(part, to);
                }
            }
            Hold::Card(act, from, moved) if moved || far(from) => self.hold = Hold::Card(act, from, true),
            Hold::Paint(last) => {
                let here = self.onto(at);
                self.paint(last, here);
                self.hold = Hold::Paint(here);
            }
            Hold::Slide(slide) => self.follow_slide(slide, at.0),
            Hold::Pen(i, grip) => self.drag_pen(i, grip, self.onto(at)),
            Hold::Draw => self.drag_draw(self.onto(at)),
            _ => {}
        }
    }
    /// Losgelassen. Was als Klick zählt, kommt zurück.
    fn release(&mut self, at: (i32, i32)) -> Option<Act> {
        self.mouse = at;
        let (hold, out) = (self.hold, self.is_out());
        self.hold = Hold::Nothing;
        self.stale = true;
        let old = self.first_of_drag.take();
        let mut click = None;
        match hold {
            Hold::Part(part, _, _, true) if out => {
                self.pick = Pick::Nothing;
                if let Some(old) = &old {
                    self.draft = old.clone();
                }
                self.turn(part, false);
            }
            Hold::Slide(slide) => {
                self.moving.let_go((self.slide_value(slide).min(100) as i32, 100));
                self.move_slide();
            }
            Hold::Draw if self.track.len() < 2 => {
                // Nur angetippt
                if let Some(i) = self.trail.take().filter(|&i| i < self.draft.lock.trails.len()) {
                    self.draft.lock.trails.remove(i);
                }
            }
            Hold::Card(act, _, false) => click = Some(act),
            Hold::Card(act, _, true) if self.is_over(at) => match act {
                Act::Part(part) => {
                    if !self.is_on(part) {
                        self.turn(part, true);
                    }
                    let to = self.snapped(self.onto(at));
                    if part != Seconds {
                        self.put(part, to);
                    }
                    self.pick = Pick::Part(part);
                }
                Act::Show(kind) => if self.set_show(self.tab, kind, true) {
                    self.pick = Pick::Show(kind);
                },
                _ => {}
            },
            _ => {}
        }
        if let Some(old) = old {
            self.keep(old);
        }
        click
    }
    /// Verschiebt das Ausgewählte mit den Pfeiltasten.
    fn nudge(&mut self, (x, y): (i32, i32)) {
        let Pick::Part(part) = self.pick else { return };
        if matches!(part, Bar | Seconds) {
            return;
        }
        let step = if self.grid > 0 && self.snap { self.size.0 / GRIDS[self.grid].1 } else { (self.size.0 / 500).max(2) };
        let at = self.middle(part);
        let to = (at.0 + x * step, at.1 + y * step);
        let to = if self.grid > 0 && self.snap { self.snapped(to) } else { to };
        self.change(|editor| editor.put(part, to));
    }
}
unsafe fn key(window: u64, code: u32) {
    let Some(editor) = editor(window) else { return };
    let (control, shift) = (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0);
    let way = match code {
        0x25 => (-1, 0),
        0x26 => (0, -1),
        0x27 => (1, 0),
        0x28 => (0, 1),
        _ => (0, 0),
    };
    match code {
        0x1b if editor.hold != Hold::Nothing => {
            if let Some(old) = editor.first_of_drag.take() {
                editor.draft = old;
            }
            editor.hold = Hold::Nothing;
            editor.settle_pick();
            ReleaseCapture();
        }
        // Mitten im Ziehen verschwindet nichts unter der Maus.
        _ if editor.hold != Hold::Nothing => return,
        0x1b if editor.all.is_some() => editor.all = None,
        0x0d | 0x1b if editor.open && editor.focus.is_none() => editor.change(Editor::end_path),
        0x1b if editor.side == 2 && editor.trail.is_some() => (editor.trail, editor.anchor) = (None, None),
        0x1b => return cancel(window),
        0x5a if control => return act(window, if shift { Act::Redo } else { Act::Undo }),
        0x59 if control => return act(window, Act::Redo),
        0x2e => return act(window, Act::Remove),
        0x08 if editor.side == 2 && editor.trail.is_some() => return act(window, Act::Remove),
        // Tabulator: das nächste zum Anklicken
        0x09 if !editor.hits.is_empty() => {
            let count = editor.hits.len();
            let now = editor.focus.and_then(|focus| editor.hits.iter().position(|hit| hit.1 == focus));
            let next = match now {
                None => if shift { count - 1 } else { 0 },
                Some(at) => (at + if shift { count - 1 } else { 1 }) % count,
            };
            editor.focus = Some(editor.hits[next].1);
        }
        0x0d | 0x20 => if let Some(focus) = editor.focus {
            return act(window, focus);
        },
        0x25..=0x28 => match editor.focus {
            Some(Act::Slide(slide)) => {
                let value = editor.slide_value(slide) as i32 + 5 * (way.0 - way.1);
                let (old, value) = (editor.slide_value(slide).min(100) as i32, value.clamp(0, 100));
                editor.change(|editor| editor.slide_to(slide, value as u32));
                if let Some(area) = editor.slide_area(slide) {
                    editor.moving.step(slide, area.width(), old, (value, 100));
                    editor.move_slide();
                }
            }
            _ => editor.nudge(way),
        },
        _ => return,
    }
    editor.stale = true;
    editor.redraw();
}
/// Rechnet die nächste Vorschau, die gerade zu sehen ist.
unsafe fn next_tile(window: u64) {
    let Some(editor) = editor(window) else { return };
    let seen: Vec<usize> = editor.hits.iter().filter_map(|hit| if let Act::Tile(i) = hit.1 { Some(i) } else { None }).collect();
    let mut fresh = false;
    for i in seen {
        let Some(tile) = editor.tiles.get_mut(i).filter(|tile| tile.pixels.is_none()) else { continue };
        if RINGS.iter().any(|ring| ring.key == tile.choice.key) {
            tile.pixels = Some(wallpaper::picture(&tile.choice.key, TILE.0, TILE.1).unwrap_or_default().into_iter().map(|pixel| pixel | 0xff00_0000).collect());
            fresh = true;
        } else if !editor.asking {
            editor.asking = wallpaper::ask_small(window, &tile.choice.key, tile.choice.stamp, TILE);
        }
    }
    if fresh {
        editor.stale = true;
        editor.redraw();
    }
}
unsafe fn paint(window: u64) {
    if let Some(editor) = editor(window).filter(|editor| editor.due) {
        if editor.render() {
            editor.invalidate(true);
        }
    }
    let mut paint = Paint::default();
    let dc = BeginPaint(window, &mut paint);
    if let Some(editor) = editor(window) {
        let area = paint.area.meet(&Rect::new(0, 0, editor.size.0, editor.size.1));
        let real = editor.scale.rect(&area).meet(&editor.frame.bounds());
        if !real.is_empty() {
            let mut pixels = Vec::with_capacity((real.width() * real.height()) as usize);
            (real.top..real.bottom).for_each(|y| pixels.extend(editor.frame.read(y)[real.left as usize..real.right as usize].iter().map(|pixel| pixel | 0xff00_0000)));
            NyuDrawPixels(dc, &area, pixels.as_ptr(), real.width(), real.height());
        }
    }
    EndPaint(window, &paint);
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let at = (low(second), high(second));
    match message {
        0x2 => {
            KillTimer(window, MOVE);
            KillTimer(window, CLOCK);
            KillTimer(window, SLIDE);
            let old = SetWindowLongPtrW(window, -21, 0) as *mut Editor;
            if !old.is_null() {
                let mut old = Box::from_raw(old);
                // „Fertig“ has made the draft the first one, otherwise all stays as it was.
                let used = old.first.clone();
                old.tidy(&used);
            }
            crate::PostQuitMessage(0);
        }
        // WM_CLOSE
        0x10 => cancel(window),
        0xf => paint(window),
        0x14 => return 1,
        // WM_ACTIVATE: Die Taskleiste sieht jetzt vielleicht anders aus.
        0x6 => {
            if let Some(editor) = editor(window).filter(|_| first & 0xffff != 0) {
                let info = wallpaper::screen();
                if info[26] != grafik::shade::shade() {
                    (editor.ground, editor.back) = (None, None);
                }
                gui::use_shade(info[26]);
                crate::TINT.store(info[19], core::sync::atomic::Ordering::Relaxed);
                editor.look_around();
                editor.stale = true;
                editor.redraw();
                PostMessageW(window, crate::NEXT, 0, 0);
            }
            return DefWindowProcW(window, message, first, second);
        }
        // WM_DISPLAYCHANGE
        0x7e => if let Some(editor) = editor(window) {
            SetWindowPos(window, 0, 0, 0, GetSystemMetrics(0), GetSystemMetrics(1), 0x14);
            if editor.measure().is_none() {
                // Ohne Speicher für das Bild geht es nicht weiter.
                DestroyWindow(window);
                return 0;
            }
            editor.redraw();
        },
        // WM_COPYDATA
        0x4a => {
            let data = &*(second as *const [u64; 3]);
            if data[0] == SHOW_TAB && data[1] as u32 == 4 {
                let tab = (data[2] as *const u32).read_unaligned() as usize;
                if tab < 3 {
                    act(window, Act::Tab(tab));
                }
                return 1;
            }
            // The other side waits until this returns, so the work comes later.
            if data[0] == TAKE_FILE && data[1] as u32 % 2 == 0 && data[1] as u32 <= 2048 {
                if let Some(editor) = editor(window) {
                    let path = core::slice::from_raw_parts(data[2] as *const u16, data[1] as u32 as usize / 2);
                    editor.waiting = Some(String::from_utf16_lossy(path));
                    PostMessageW(window, WAITING, 0, 0);
                }
                return 1;
            }
        }
        WAITING => if let Some(path) = editor(window).filter(|editor| editor.hold == Hold::Nothing).and_then(|editor| editor.waiting.take()) {
            import(window, &path);
        },
        crate::NEXT => next_tile(window),
        wallpaper::READY => {
            let mut small = *Box::from_raw(second as *mut wallpaper::Small);
            // `cover` nimmt es noch einmal, und ohne Deckkraft ist dort alles weiß.
            small.pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
            if let Some(editor) = editor(window) {
                editor.asking = false;
                if let Some(tile) = editor.tiles.iter_mut().find(|tile| tile.choice.key == small.key && tile.choice.stamp == small.stamp) {
                    tile.pixels = Some(small.pixels);
                }
                editor.stale = true;
                editor.redraw();
                PostMessageW(window, crate::NEXT, 0, 0);
            }
        }
        // WM_TIMER
        0x113 => if let Some(editor) = editor(window) {
            if first == CLOCK {
                if editor.tick() {
                    editor.redraw();
                }
                return 0;
            }
            if first == SLIDE {
                editor.move_slide();
                if editor.stale {
                    editor.redraw();
                }
                return 0;
            }
            let now = GetTickCount64();
            editor.clock += now.saturating_sub(editor.last).min(200);
            editor.last = now;
            editor.redraw();
        },
        0x100 => key(window, first as u32),
        // WM_SYSKEYDOWN: Alt+F4 bleibt, alles andere hat hier nichts zu tun.
        0x201 | 0x203 => {
            SetFocus(window);
            let Some(editor) = editor(window) else { return 0 };
            let again = message == 0x203 && editor.side == 2 && editor.tool == PEN && !editor.open && editor.is_over(at);
            if let Some((i, Grip::Point(_))) = Some(editor.onto(at)).filter(|_| again).and_then(|here| editor.grip(here)) {
                // Doppelt geklickt: Aus der Ecke wird eine Kurve und umgekehrt.
                editor.change(|editor| editor.chosen_trail_mut().into_iter().for_each(|one| one.turn(i)));
                (editor.anchor, editor.stale) = (Some(i), true);
                editor.redraw();
                return 0;
            }
            let what = editor.press(at);
            if editor.hold != Hold::Nothing {
                SetCapture(window);
            }
            match what {
                Some(what) => act(window, what),
                None => editor.redraw(),
            }
        }
        0x200 => {
            let Some(editor) = editor(window) else { return 0 };
            TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
            if editor.hold != Hold::Nothing {
                editor.drag(at);
                editor.later();
                return 0;
            }
            let was = editor.is_over(editor.mouse);
            editor.mouse = at;
            let over = editor.is_over(at);
            let hot = if over { None } else { editor.hit(at).map(|hit| hit.1) };
            let hand = hot.is_some() || over && editor.side != 2 && editor.under(at).is_some();
            if hot != editor.hot {
                editor.hot = hot;
                editor.stale = true;
            }
            // Im Abbild ändert die Maus nur beim Malen etwas.
            if editor.stale || editor.side == 2 && (over || was) {
                editor.later();
            }
            // Beim Zeichnen ein Fadenkreuz, auf einem Punkt oder Griff die Hand
            let cross = over && editor.side == 2 && !editor.uses_cells() && editor.grip(editor.onto(at)).is_none();
            let hand = hand || over && editor.side == 2 && editor.tool == PEN && !cross;
            SetCursor(LoadCursorW(0, if hand { 32649 } else if cross { 32515 } else { 32512 } as *const u16));
        }
        // WM_SETCURSOR: Das macht die Mausbewegung.
        0x20 if low(second) == 1 => return 1,
        0x2a3 => if let Some(editor) = editor(window).filter(|editor| editor.hold == Hold::Nothing) {
            (editor.hot, editor.mouse, editor.stale) = (None, (-1, -1), true);
            editor.redraw();
        },
        0x202 => {
            let Some(editor) = editor(window).filter(|editor| editor.hold != Hold::Nothing) else { return 0 };
            let click = editor.release(at);
            ReleaseCapture();
            PostMessageW(window, WAITING, 0, 0);
            match click {
                Some(what) => act(window, what),
                None => editor.redraw(),
            }
        }
        // WM_CAPTURECHANGED: Jemand anderes hat die Maus. Es bleibt, wie es gerade ist.
        0x215 => if let Some(editor) = editor(window).filter(|editor| editor.hold != Hold::Nothing) {
            editor.hold = Hold::Nothing;
            if let Some(old) = editor.first_of_drag.take() {
                editor.keep(old);
            }
            editor.stale = true;
            editor.redraw();
        },
        0x20a => if let Some(editor) = editor(window) {
            let by = -high(first as i64) / 2;
            if let Some(all) = editor.all {
                let bottom = editor.grid_of(&Rect::new(EDGE + COLUMN + EDGE, TOP + 38, editor.size.0 - EDGE, editor.size.1)).last().map_or(0, |last| last.0.bottom + 40 + all - editor.size.1);
                editor.all = Some((all + by).clamp(0, bottom.max(0)));
            } else {
                editor.slid = (editor.slid + by).max(0);
            }
            editor.stale = true;
            editor.redraw();
            PostMessageW(window, crate::NEXT, 0, 0);
        },
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}

// ---- Prüfen -----------------------------------------------------------------------------------------------------------------------

/// `/editor pruefen`, für den Test des Systems: Klickt, zieht und malt ohne Fenster wild herum. Was zum Anmelden nötig ist, muss dabei
/// immer zu sehen sein, Rückgängig muss alles zurücknehmen, und was „Fertig“ merkt, muss genauso wiederkommen.
fn check() -> Result<(), String> {
    let before = Choice::load();
    let mut editor = Editor::new(0, ON_LOGIN).ok_or("Speicher")?;
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |most: i32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 33) as i32 % most.max(1)
    };
    let (width, height) = editor.size;
    let whole = Rect::new(0, 0, width, height);
    for round in 0..200 {
        let (first, steps) = (editor.draft.clone(), editor.undo.len());
        match next(12) {
            0 => editor.go(next(3) as usize, editor.side, editor.tool),
            1 => editor.go(editor.tab, next(3) as usize, next(3) as usize),
            2 => (editor.grid, editor.snap, editor.with) = (next(4) as usize, next(2) == 0, next(2) == 0),
            3 => (editor.brush, editor.cells, editor.tune.kind) = (next(8) as u8, next(3) == 0, 1 + next(8) as u8),
            4 => {
                let (tab, kind, on) = (next(3) as usize, 1 + next(8) as u32, next(3) > 0);
                editor.change(|editor| _ = editor.set_show(tab, kind, on));
            }
            5 => editor.remove(),
            6 => editor.nudge((next(3) - 1, next(3) - 1)),
            7 if next(4) == 0 => editor.reset(),
            7 if editor.tab == ON_LOCK => {
                let i = next(4) as usize;
                editor.change(|editor| editor.draft.lock.look = lock::with_template(&editor.draft.lock.look, i));
            }
            8 if editor.trail.is_some() => {
                let (slide, value) = ([Slide::Force, Slide::Wide, Slide::Bend][next(3) as usize], next(101) as u32);
                editor.change(|editor| editor.slide_to(slide, value));
            }
            _ => {
                let mut at = || (next(width + 200) - 100, next(height + 200) - 100);
                editor.press(at());
                (0..3).for_each(|_| editor.drag(at()));
                editor.release(at());
            }
        }
        editor.settle_pick();
        if !editor.draft.lock.look.is_fine() {
            return Err(format!("{round}: Das nähme der Kernel nicht: {:?}", editor.draft.lock.look));
        }
        let tab = mem::replace(&mut editor.tab, ON_LOGIN);
        for part in [Person, Input, Power] {
            if editor.area(part).is_none_or(|area| area.meet(&whole.grown(8)) != area) {
                return Err(format!("{round}: {} fehlt", part.name()));
            }
        }
        if !editor.is_usable(&editor.draft.lock.look) {
            return Err(format!("{round}: Beim Anmelden verdeckt etwas"));
        }
        editor.tab = tab;
        // Jede Änderung ist ein Schritt, und der führt genau zurück.
        if editor.draft != first {
            if editor.undo.len() != (steps + 1).min(MOST_STEPS) {
                return Err(format!("{round}: ohne Schritt geändert"));
            }
            let now = editor.draft.clone();
            editor.go_back(false);
            let old = editor.draft == first;
            editor.go_back(true);
            if !old || editor.draft != now {
                return Err(format!("{round}: Rückgängig stimmt nicht"));
            }
        }
        if round % 25 == 0 {
            editor.draw_page();
            editor.draw_screen();
        }
    }
    if editor.draft.lock.trails.is_empty() {
        return Err("Nichts gezogen".into());
    }
    if editor.open {
        editor.change(Editor::end_path);
    }
    check_parcel(&mut editor)?;
    // Die Taskleiste und das Bild gehören nicht zum Sperrbild, alles andere kommt wieder.
    editor.draft.lock.look.spots[SPOT_POWER] = [60, 60];
    let choice = &editor.draft.lock;
    choice.apply()?;
    if !choice.save() || Choice::load() != *choice {
        return Err("Gemerkt ist etwas anderes".into());
    }
    if before.apply().is_err() || !before.save() {
        return Err("Das alte kommt nicht wieder".into());
    }
    Ok(())
}
/// Out and in again on every screen: everything has to look as before, also with an own picture and with five that follow the sun, and
/// nothing may stay behind when it is thrown away.
fn check_parcel(editor: &mut Editor) -> Result<(), String> {
    /// 32 x 18, all blue. A photo would only take longer.
    const SMALL: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x20\x00\x00\x00\x12\x08\x02\x00\x00\x00\xb5\xaa\x4b\
        \x05\x00\x00\x00\x1f\x49\x44\x41\x54\x78\xda\x63\xd0\x88\x5a\x40\x53\xc4\x30\x6a\xc1\xa8\x05\xa3\x16\x8c\x5a\x30\x6a\xc1\xa8\x05\
        \xf4\xb0\x00\x00\x9b\xa2\x8c\x9f\xd9\xa4\x52\x07\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";
    let path = format!(r"{}\pruefung{}", unsafe { crate::places::pictures() }, parcel::ENDING);
    let photo = r"C:\Windows\Bilder\Brouwersdam, Zeeland\tag.jpg";
    let home = wallpaper::make_own_folder().ok_or("Ordner „Wallpaper“ fehlt")?;
    let own = format!(r"{home}\pruefung.png");
    if !parcel::write(&own, SMALL, true) {
        return Err("Eigenes Bild".into());
    }
    let there = |path: &str| unsafe { client::kernel32::GetFileAttributesW(wide(path).as_ptr()) } != u32::MAX;
    let start = editor.draft.clone();
    for (tab, key, evening) in [(ON_DESKTOP, photo, None), (ON_DESKTOP, own.as_str(), Some("ring-nacht")), (ON_LOCK, RINGS[1].key, None), (ON_LOGIN, own.as_str(), None)] {
        editor.go(tab, 0, BRUSH);
        editor.set_picture(Some(key.into()));
        editor.draft.evening = evening.map(String::from);
        let before = editor.draft.clone();
        let all = parcel::pack(&before.lock, tab, key, evening)?;
        if parcel::has_own(&all) != (key == own) {
            return Err(format!("{tab}: Steckt das Bild darin?"));
        }
        parcel::save(&path, &all)?;
        // Without what was there, as on another PC
        if key == own {
            unsafe { client::kernel32::DeleteFileW(wide(&own).as_ptr()) };
        }
        editor.reset();
        editor.set_picture(Some(RINGS[0].key.into()));
        editor.import(&path)?;
        let now = &editor.draft;
        // Trails of this screen may come back in another place of the list.
        let trails = |draft: &Draft| draft.lock.trails.iter().filter(|one| usize::from(one.on) == tab).cloned().collect::<Vec<_>>();
        if (now.desk != before.desk || now.evening != before.evening) && tab == ON_DESKTOP || now.lock.picture != before.lock.picture && tab != ON_DESKTOP
            || now.lock.look.shows != before.lock.look.shows || now.lock.look.pace != before.lock.look.pace || now.lock.cells != before.lock.cells
            || now.lock.hidden != before.lock.hidden || trails(now) != trails(&before) || now.lock.trails.len() != before.lock.trails.len() {
            return Err(format!("{tab}: Nach dem Importieren ist etwas anders"));
        }
        if tab == ON_LOCK && (now.lock.look.place, now.lock.look.size, now.lock.look.flags) != (before.lock.look.place, before.lock.look.size, before.lock.look.flags) {
            return Err("Die Uhr steht anders".into());
        }
        if key == own && !there(&own) {
            return Err(format!("{tab}: Das eigene Bild fehlt"));
        }
    }
    // Not taken: the picture goes again.
    editor.tidy(&start);
    if there(&own) {
        return Err("Das importierte Bild bleibt liegen".into());
    }
    // Five of a kind, in a folder with a name nobody should be able to choose
    let mut five = parcel::pack(&start.lock, ON_LOGIN, RINGS[0].key, None)?;
    five.pictures = Default::default();
    five.pictures[grafik::parcel::SERIES..].fill(Some(grafik::parcel::Picture { name: r"..\..\Ort:1".into(), source: grafik::parcel::Source::File(SMALL.to_vec()) }));
    parcel::save(&path, &five)?;
    editor.import(&path)?;
    let key = editor.key();
    if key != format!(r"{home}\Ort1\tag.png") || wallpaper::Series::of(&key).is_none() {
        return Err(format!("Fünf Bilder liegen falsch: {key}"));
    }
    editor.tidy(&start);
    if there(&format!(r"{home}\Ort1")) {
        return Err("Der Ordner bleibt liegen".into());
    }
    // A picture that would lie outside, and no such file at all
    five.pictures = Default::default();
    five.pictures[0] = Some(grafik::parcel::Picture { name: "x".into(), source: grafik::parcel::Source::Shipped(r"..\Logo.png".into()) });
    parcel::save(&path, &five)?;
    if editor.import(&path).is_ok() || editor.import(photo).is_ok() {
        return Err("Das hätte es ablehnen müssen".into());
    }
    unsafe { client::kernel32::DeleteFileW(wide(&path).as_ptr()) };
    editor.draft = start;
    Ok(())
}
