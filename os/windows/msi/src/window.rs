// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Fenster einer Installation: die Dialoge aus dem Paket und die eigene Fortschrittsanzeige. Was in einem Dialog steht und was seine Knöpfe
//! tun, entscheidet `os/msi/src/install/dialog.rs`. Text, Linien und Bilder malt das Fenster selbst, denn in Paketen liegen sie übereinander.
use crate::files::wide;
use alloc::{boxed::Box, collections::VecDeque, rc::Rc, string::String, vec::Vec};
use core::{cell::{Cell, RefCell}, ptr::null};
use grafik::{theme::{ACCENT, BORDER, CANVAS, INK, MUTED, SURFACE}, Point, Rect};
use gui::*;
use msikern::install::dialog::{Choice, Input, Item, Kind, Page, Screen, Style};
use nt::{window::{INFO_WORDS, TINTED}, SignedWord, Word};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(target: *mut Message, window: u64, from: u32, to: u32) -> i32;
    fn PeekMessageW(target: *mut Message, window: u64, from: u32, to: u32, flags: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> i64;
    fn PostQuitMessage(code: i32);
    fn LookupIconIdFromDirectoryEx(bytes: *const u8, icon: i32, width: i32, height: i32, flags: u32) -> i32;
    fn CreateIconFromResourceEx(bytes: *const u8, size: u32, icon: i32, version: u32, width: i32, height: i32, flags: u32) -> u64;
    fn DrawIconEx(dc: u64, x: i32, y: i32, icon: u64, width: i32, height: i32, step: u32, brush: u64, flags: u32) -> i32;
    fn DestroyIcon(icon: u64) -> i32;
    fn GetSysColorBrush(index: i32) -> u64;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn StretchDIBits(dc: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32, bits: *const u8, info: *const u8, usage: u32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn InitCommonControlsEx(what: *const [u32; 2]) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> u64;
}
#[repr(C)]
struct Message {
    window: Word,
    message: u32,
    first: Word,
    second: SignedWord,
    time: u32,
    place: Point,
}
impl Message {
    const EMPTY: Message = Message { window: 0, message: 0, first: 0, second: 0, time: 0, place: Point { x: 0, y: 0 } };
}
/// TVINSERTSTRUCTW
#[repr(C)]
struct Insert {
    parent: Word,
    after: Word,
    mask: u32,
    item: Word,
    state: u32,
    state_mask: u32,
    text: *const u16,
    room: i32,
    image: i32,
    selected: i32,
    children: i32,
    data: SignedWord,
}
/// EDITSTREAM
#[repr(C, packed(4))]
struct Stream {
    cookie: Word,
    error: u32,
    callback: unsafe extern "system" fn(Word, *mut u8, i32, *mut i32) -> u32,
}

const NORMAL_FONT: i32 = 17;
const BUTTON_FACE: i32 = 15;
const CHILD: u32 = 0x5000_0000;
const VISIBLE: u32 = 0x1000_0000;
const TAB: u32 = 0x1_0000;
/// Je Steuerelement so viele Nummern, für die Knöpfe einer Auswahl
const STEP: usize = 64;
const FIRST: usize = 1000;
/// Nachsehen, ob sich ein Häkchen geändert hat
const LOOK: u32 = 0x8001;
const CLASS: &str = "MsiDialogCloseClass";
const PROGRESS_CLASS: &str = "NyuInstallation";

/// Eine Einheit des Installers ist ein Zwölftel der Schrifthöhe, das sind 4/3 Punkte.
fn scaled(units: i32) -> i32 {
    (units.clamp(-0x7fff, 0x7fff) * 4 + 1) / 3
}
fn place(item: &Item) -> Rect {
    let [left, top, width, height] = item.area;
    Rect::new(scaled(left), scaled(top), scaled(left.saturating_add(width)), scaled(top.saturating_add(height)))
}
struct Control {
    /// Bei einer Auswahl mehrere, bei allem Gemalten keins
    windows: Vec<u64>,
    /// Einträge im Baum
    branches: Vec<u64>,
    font: u64,
    icon: u64,
}
struct Dialog {
    window: u64,
    page: RefCell<Page>,
    controls: RefCell<Vec<Control>>,
    input: RefCell<VecDeque<Input>>,
    /// Solange der Dialog selbst etwas einträgt, ist das keine Eingabe.
    quiet: Cell<bool>,
}
impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.window, -21, 0);
            DestroyWindow(self.window);
            for control in self.controls.get_mut() {
                if control.font != 0 {
                    DeleteObject(control.font);
                }
                if control.icon != 0 {
                    DestroyIcon(control.icon);
                }
            }
        }
    }
}
type Execute = Box<dyn Fn(&[(String, String)]) -> u32>;
pub struct Windows {
    open: RefCell<Vec<Box<Dialog>>>,
    /// Bleibt stehen, bis der nächste da ist, sonst blinkt es.
    old: RefCell<Option<Box<Dialog>>>,
    execute: Execute,
}
unsafe fn register(name: &str, proc: Proc) {
    InitCommonControlsEx(&[8, 0xffff]);
    let name = wide(name);
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: LoadCursorW(0, 32512 as *const u16) as Word, background: (BUTTON_FACE + 1) as Word, menu: null(), name: name.as_ptr(), small_icon: 0 };
    // Beim zweiten Mal gibt es sie schon.
    RegisterClassExW(&class);
}
/// Mittig auf dem Bildschirm, Größe des Inhalts
unsafe fn frame(class: &str, title: &str, size: [i32; 2], at: Option<Point>, owner: u64) -> u64 {
    const STYLE: u32 = 0x00c8_0000; // WS_CAPTION | WS_SYSMENU
    let window = CreateWindowExW(0x1_0001, wide(class).as_ptr(), wide(title).as_ptr(), STYLE, 0, 0, size[0], size[1], owner, 0, 0, 0);
    let (mut outer, mut work) = (Rect::default(), Rect::default());
    GetWindowRect(window, &mut outer);
    let inner = gui::size(window);
    let (width, height) = (outer.width() + size[0] - inner.width(), outer.height() + size[1] - inner.height());
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let at = at.unwrap_or(Point { x: work.left + (work.width() - width).max(0) / 2, y: work.top + (work.height() - height).max(0) / 2 });
    SetWindowPos(window, 0, at.x, at.y, width, height, 0x14);
    window
}
unsafe fn font(style: &Style) -> u64 {
    let mut raw = [0u8; 92];
    // Punkte zu Bildpunkten
    raw[..4].copy_from_slice(&(-(style.size.clamp(4, 72) * 4 + 1) / 3).to_le_bytes());
    raw[16..20].copy_from_slice(&if style.bits & 1 != 0 { 700i32 } else { 400 }.to_le_bytes());
    for (at, bit) in [(20, 2), (21, 4), (22, 8)] {
        raw[at] = u8::from(style.bits & bit != 0);
    }
    raw[23] = 1;
    for (at, unit) in style.face.encode_utf16().take(31).enumerate() {
        raw[28 + 2 * at..][..2].copy_from_slice(&unit.to_le_bytes());
    }
    CreateFontIndirectW(raw.as_ptr())
}
unsafe fn icon(data: &[u8], size: [i32; 2]) -> u64 {
    if data.get(..4) != Some(&[0, 0, 1, 0]) || data.len() < 6 {
        return 0;
    }
    // In einer Datei hat jedes Bild 16 Bytes im Verzeichnis, als Ressource 14 und dort die Nummer statt der Stelle.
    let count = usize::from(u16::from_le_bytes([data[4], data[5]]));
    let mut list = data[..6].to_vec();
    for (at, entry) in data[6..].as_chunks::<16>().0.iter().take(count).enumerate() {
        list.extend(&entry[..12]);
        list.extend((at as u16 + 1).to_le_bytes());
    }
    let found = (list.len() - 6) / 14;
    if found == 0 {
        return 0;
    }
    list[4..6].copy_from_slice(&(found as u16).to_le_bytes());
    let best = LookupIconIdFromDirectoryEx(list.as_ptr(), 1, size[0], size[1], 0).max(1) as usize - 1;
    let entry = &data[6 + 16 * best.min(found - 1)..][..16];
    let number = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize;
    let Some(image) = data.get(number(12)..).and_then(|rest| rest.get(..number(8))).filter(|image| image.len() > 40) else { return 0 };
    CreateIconFromResourceEx(image.as_ptr(), image.len() as u32, 1, 0x3_0000, size[0], size[1], 0)
}
/// Malt eine BMP-Datei. Was nicht zusammenpasst, bleibt weg.
unsafe fn picture(dc: u64, data: &[u8], area: &Rect, keeps_size: bool) {
    let number = |at: usize| data.get(at..at + 4).map_or(0, |four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
    let (start, header, width, height) = (number(10) as usize, number(14) as usize, number(18) as i32, number(22) as i32);
    let (depth, method) = (number(28) as usize & 0xffff, number(30));
    let good = data.starts_with(b"BM") && (40..=124).contains(&header) && (1..8192).contains(&width) && (1..8192).contains(&height.unsigned_abs()) && matches!((depth, method), (1 | 4 | 8 | 16 | 24 | 32, 0));
    // Erst danach rechnen, sonst liefen unsinnige Größen über.
    if !good {
        return;
    }
    let row = (width as usize * depth).div_ceil(32) * 4;
    let colors = if depth <= 8 { let used = number(46) as usize; if used == 0 { 1 << depth } else { used } } else { 0 };
    let Some(bits) = data.get(start..).and_then(|rest| rest.get(..row * height.unsigned_abs() as usize)) else { return };
    if colors > 256 || 14 + header + 4 * colors > start {
        return;
    }
    let words: Vec<u32> = data[14..14 + header + 4 * colors].as_chunks().0.iter().map(|&four| u32::from_le_bytes(four)).collect();
    let (across, down) = if keeps_size { (width, height.abs()) } else { (area.width(), area.height()) };
    StretchDIBits(dc, area.left, area.top, across, down, 0, 0, width, height.abs(), bits.as_ptr(), words.as_ptr().cast(), 0, 0xcc_0020);
}
/// `<a href="…">Text</a>` ohne die Marken
fn without_tags(text: &str) -> String {
    let mut inside = false;
    text.chars().filter(|&c| {
        inside |= c == '<';
        let shown = !inside;
        inside &= c != '>';
        shown
    }).collect()
}
unsafe extern "system" fn feed(cookie: Word, target: *mut u8, room: i32, given: *mut i32) -> u32 {
    let rest = &mut *(cookie as usize as *mut &[u8]);
    let count = rest.len().min(room.max(0) as usize);
    target.copy_from_nonoverlapping(rest.as_ptr(), count);
    *rest = &rest[count..];
    *given = count as i32;
    0
}
unsafe fn create(window: u64, at: usize, item: &Item) -> Control {
    let area = place(item);
    let mut control = Control { windows: Vec::new(), branches: Vec::new(), font: item.style.as_ref().map_or(0, |style| font(style)), icon: 0 };
    let make = |class: &str, style: u32, extra: u32, area: Rect, number: usize| {
        let handle = CreateWindowExW(extra, wide(class).as_ptr(), wide("").as_ptr(), CHILD & !VISIBLE | style, area.left, area.top, area.width(), area.height(), window, (FIRST + at * STEP + number) as u64, 0, 0);
        let face = if control.font != 0 { control.font } else { GetStockObject(NORMAL_FONT) };
        SendMessageW(handle, 0x30, face, 0);
        handle
    };
    const SUNKEN: u32 = 0x200;
    const SCROLLS: u32 = 0x20_0000;
    let one = match item.kind {
        Kind::Text | Kind::Line | Kind::Picture | Kind::Link => {
            control.icon = item.data.as_ref().map_or(0, |data| icon(data, [area.width(), area.height()]));
            return control;
        }
        Kind::Button => {
            let is_picture = item.data.is_some();
            let handle = make("Button", TAB | if is_picture { 0x40 } else { 0 }, 0, area, 0);
            if let Some(data) = &item.data {
                control.icon = icon(data, [16, 16]);
                SendMessageW(handle, 0xf7, 1, control.icon as i64);
            }
            handle
        }
        Kind::Group => make("Button", 7, 0, area, 0),
        Kind::Check => make("Button", TAB | 0x2003, 0, area, 0),
        Kind::Radio => {
            control.windows = item.choices.iter().take(STEP).enumerate().map(|(number, choice)| {
                let [left, top, width, height] = choice.area;
                let inner = Rect::sized(area.left + scaled(left), area.top + scaled(top), scaled(width), scaled(height));
                // Der erste beginnt die Gruppe.
                let handle = make("Button", 0x2009 | if number == 0 { 0x2_0000 | TAB } else { 0 }, 0, inner, number);
                SetWindowTextW(handle, wide(&choice.text).as_ptr());
                handle
            }).collect();
            return control;
        }
        Kind::Edit => {
            const MANY_LINES: i32 = 0x1_0000;
            const SECRET: i32 = 0x20_0000;
            let more = if item.attributes & MANY_LINES != 0 { 0x1044 | SCROLLS } else { 0x80 };
            make("Edit", TAB | more | if item.attributes & SECRET != 0 { 0x20 } else { 0 }, SUNKEN, area, 0)
        }
        // Das Feld ist so hoch wie die Schrift, die Höhe zählt für die Liste.
        Kind::Combo => make("ComboBox", TAB | SCROLLS | 3, 0, Rect { bottom: area.bottom.max(area.top + 160), ..area }, 0),
        Kind::List => make("ListBox", TAB | SCROLLS | 0x101, SUNKEN, area, 0),
        Kind::Features => make("SysTreeView32", TAB | 0x127, SUNKEN, area, 0),
        Kind::Document => {
            LoadLibraryW(wide("riched20.dll").as_ptr());
            let handle = make("RichEdit20W", TAB | SCROLLS | 0x844, SUNKEN, area, 0);
            SendMessageW(handle, 0x435, 0, 1 << 24);
            let mut rest: &[u8] = item.text.as_bytes();
            let mut stream = Stream { cookie: &raw mut rest as usize as Word, error: 0, callback: feed };
            SendMessageW(handle, 0x449, if item.text.starts_with("{\\rtf") { 2 } else { 1 }, &raw mut stream as i64);
            handle
        }
        Kind::Progress => make("msctls_progress32", 0, 0, area, 0),
    };
    control.windows.push(one);
    control
}
unsafe fn fill_list(handle: u64, choices: &[Choice], value: &str, is_combo: bool) {
    let [reset, add, select] = if is_combo { [0x14b, 0x143, 0x14e] } else { [0x184, 0x180, 0x186] };
    SendMessageW(handle, reset, 0, 0);
    for choice in choices {
        SendMessageW(handle, add, 0, wide(&choice.text).as_ptr() as i64);
    }
    let at = choices.iter().position(|choice| choice.value == value);
    SendMessageW(handle, select, at.map_or(u64::MAX, |at| at as u64), 0);
}
impl Dialog {
    unsafe fn new(page: &Page, at: Option<Point>, owner: u64) -> Box<Dialog> {
        register(CLASS, proc);
        let window = frame(CLASS, &page.title, page.size.map(scaled), at, owner);
        let controls = page.items.iter().enumerate().map(|(at, item)| create(window, at, item)).collect();
        let dialog = Box::new(Dialog { window, page: RefCell::new(page.clone()), controls: RefCell::new(controls), input: RefCell::new(VecDeque::new()), quiet: Cell::new(false) });
        SetWindowLongPtrW(window, -21, &raw const *dialog as i64);
        dialog.update(page, true);
        ShowWindow(window, 5);
        let first = dialog.controls.borrow().iter().zip(&page.items).find(|(control, item)| !control.windows.is_empty() && item.visible && item.enabled && !matches!(item.kind, Kind::Group | Kind::Progress)).map(|(control, _)| control.windows[0]);
        if let Some(first) = first {
            SetFocus(first);
        }
        dialog
    }
    unsafe fn update(&self, page: &Page, is_new: bool) {
        self.quiet.set(true);
        let old = self.page.replace(page.clone());
        if old.title != page.title {
            SetWindowTextW(self.window, wide(&page.title).as_ptr());
        }
        let mut painted = false;
        for ((control, item), before) in self.controls.borrow_mut().iter_mut().zip(&page.items).zip(&old.items) {
            // Was im Fenster steht, kann auch anders sein als beim letzten Mal, etwa wenn ein Häkchen nicht geht.
            if !is_new && item == before && control.windows.is_empty() {
                continue;
            }
            painted |= control.windows.is_empty();
            for (number, &handle) in control.windows.iter().enumerate() {
                if is_new || item.enabled != before.enabled {
                    EnableWindow(handle, item.enabled.into());
                }
                if is_new || item.visible != before.visible {
                    ShowWindow(handle, if item.visible { 8 } else { 0 });
                }
                match item.kind {
                    Kind::Button | Kind::Check | Kind::Group => {
                        if (is_new || item.text != before.text) && item.data.is_none() {
                            SetWindowTextW(handle, wide(&item.text).as_ptr());
                        }
                        if item.kind == Kind::Check {
                            SendMessageW(handle, 0xf1, (!item.value.is_empty()).into(), 0);
                        } else if item.kind == Kind::Button && (is_new || item.is_default != before.is_default) {
                            SendMessageW(handle, 0xf4, u64::from(item.is_default) | if item.data.is_some() { 0x40 } else { 0 }, 1);
                        }
                    }
                    Kind::Radio => {
                        let on = item.choices.get(number).is_some_and(|choice| choice.value == item.value);
                        SendMessageW(handle, 0xf1, on.into(), 0);
                    }
                    // Wer schon weiter getippt hat, behält es.
                    Kind::Edit => if self.input.borrow().is_empty() && String::from_utf16_lossy(&window_text(handle)) != item.value {
                        SetWindowTextW(handle, wide(&item.value).as_ptr());
                    },
                    Kind::Combo | Kind::List => if is_new || item.choices != before.choices {
                        fill_list(handle, &item.choices, &item.value, item.kind == Kind::Combo);
                    },
                    Kind::Features => {
                        let same = |one: &Item| one.branches.iter().map(|branch| (branch.name.clone(), branch.depth)).collect::<Vec<_>>();
                        if is_new || same(item) != same(before) {
                            grow(handle, item, &mut control.branches);
                        }
                        for (branch, &entry) in item.branches.iter().zip(&control.branches) {
                            set_state(handle, entry, if branch.on { 0x2000 } else { 0x1000 }, 0xf000);
                        }
                    }
                    _ => {}
                }
            }
        }
        if painted {
            repaint(self.window);
        }
        self.quiet.set(false);
    }
    fn say(&self, input: Input) {
        if !self.quiet.get() {
            self.input.borrow_mut().push_back(input);
            // Schickt ein anderes Programm die Nachricht, wartete `GetMessageW` sonst weiter.
            unsafe { PostMessageW(self.window, 0, 0, 0) };
        }
    }
    unsafe fn paint(&self) {
        let mut paint = Paint::default();
        let dc = BeginPaint(self.window, &mut paint);
        SetBkMode(dc, 1);
        let page = self.page.borrow();
        let controls = self.controls.borrow();
        // Bilder liegen immer unten.
        for (item, control) in page.items.iter().zip(controls.iter()).filter(|(item, _)| item.visible && item.kind == Kind::Picture) {
            let area = place(item);
            const FIXED_SIZE: i32 = 0x10_0000;
            if control.icon != 0 {
                DrawIconEx(dc, area.left, area.top, control.icon, area.width(), area.height(), 0, 0, 3);
            } else if let Some(data) = &item.data {
                picture(dc, data, &area, item.attributes & FIXED_SIZE != 0);
            }
        }
        for (item, control) in page.items.iter().zip(controls.iter()).filter(|(item, _)| item.visible) {
            let mut area = place(item);
            match item.kind {
                Kind::Line => fill(dc, &Rect { bottom: area.top + 1, ..area }, GetSysColor(10)),
                Kind::Text | Kind::Link => {
                    const NO_PREFIX: i32 = 0x2_0000;
                    const NO_WRAP: i32 = 0x4_0000;
                    let old = SelectObject(dc, if control.font != 0 { control.font } else { GetStockObject(NORMAL_FONT) });
                    let color = if item.enabled { item.style.as_ref().map_or(GetSysColor(18), |style| style.color as u32 & 0xff_ffff) } else { GetSysColor(17) };
                    SetTextColor(dc, color);
                    let text = wide(&if item.kind == Kind::Link { without_tags(&item.text) } else { item.text.clone() });
                    let bit = |bit: i32, flag: u32| if item.attributes & bit != 0 { flag } else { 0 };
                    let format = 0x40 | bit(NO_PREFIX, 0x800) | bit(0x40, 2) | if item.attributes & NO_WRAP != 0 { 0x20 } else { 0x10 };
                    DrawTextW(dc, text.as_ptr(), -1, &mut area, format);
                    SelectObject(dc, old);
                }
                _ => {}
            }
        }
        EndPaint(self.window, &paint);
    }
    /// Ein Steuerelement meldet sich.
    unsafe fn command(&self, number: usize, what: u32, handle: u64) {
        let Some(number) = number.checked_sub(FIRST) else {
            // Esc
            if number == 2 {
                self.say(Input::Close);
            }
            return;
        };
        let (at, part) = (number / STEP, number % STEP);
        let page = self.page.borrow();
        let Some(item) = page.items.get(at) else { return };
        let chosen = |message: u32| item.choices.get(SendMessageW(handle, message, 0, 0) as usize).map(|choice| choice.value.clone());
        let input = match (item.kind, what) {
            (Kind::Button, 0) => Some(Input::Press(at)),
            (Kind::Check, 0) => Some(Input::Value(at, if SendMessageW(handle, 0xf0, 0, 0) == 1 { "1".into() } else { String::new() })),
            (Kind::Radio, 0) => item.choices.get(part).filter(|choice| choice.value != item.value).map(|choice| Input::Value(at, choice.value.clone())),
            (Kind::Edit, 0x300) => Some(Input::Value(at, String::from_utf16_lossy(&window_text(handle)))),
            (Kind::Combo, 1) => chosen(0x147).map(|value| Input::Value(at, value)),
            (Kind::List, 1) => chosen(0x188).map(|value| Input::Value(at, value)),
            (Kind::List, 2) => Some(Input::Open(at)),
            _ => None,
        };
        drop(page);
        if let Some(input) = input {
            self.say(input);
        }
    }
    /// Der Baum sagt nur, dass etwas geschah. Welches Häkchen sich geändert hat, steht danach in ihm.
    unsafe fn look(&self) {
        let page = self.page.borrow();
        let controls = self.controls.borrow();
        for (at, (item, control)) in page.items.iter().zip(controls.iter()).enumerate().filter(|(_, (item, _))| item.kind == Kind::Features) {
            let tree = control.windows[0];
            let selected = SendMessageW(tree, 0x110a, 9, 0) as u64;
            for (branch, &entry) in item.branches.iter().zip(&control.branches) {
                let on = SendMessageW(tree, 0x1127, entry, 0xf000) == 0x2000;
                if on != branch.on {
                    return self.say(Input::Feature(at, branch.name.clone(), Some(on)));
                }
                if entry == selected && branch.name != item.value {
                    return self.say(Input::Feature(at, branch.name.clone(), None));
                }
            }
        }
    }
}
unsafe fn set_state(tree: u64, entry: u64, state: u32, mask: u32) {
    let item = [Insert { parent: 0, after: 0, mask: 8, item: entry as Word, state, state_mask: mask, text: null(), room: 0, image: 0, selected: 0, children: 0, data: 0 }];
    // TVITEMW ist der hintere Teil davon.
    SendMessageW(tree, 0x113f, 0, &raw const item[0].mask as i64);
}
unsafe fn grow(tree: u64, item: &Item, entries: &mut Vec<u64>) {
    const ROOT: u64 = -0x1_0000i64 as u64;
    const LAST: u64 = -0xfffei64 as u64;
    SendMessageW(tree, 0x1101, 0, ROOT as i64);
    entries.clear();
    let mut above: Vec<u64> = Vec::new();
    for branch in &item.branches {
        above.truncate(branch.depth);
        let text = wide(&branch.title);
        let parent = above.last().copied().unwrap_or(ROOT);
        let new = Insert { parent: parent as Word, after: LAST as Word, mask: 1, item: 0, state: 0, state_mask: 0, text: text.as_ptr(), room: 0, image: 0, selected: 0, children: 0, data: 0 };
        let entry = SendMessageW(tree, 0x1132, 0, &raw const new as i64) as u64;
        entries.push(entry);
        above.push(entry);
    }
    for (_, &entry) in item.branches.iter().zip(&*entries).filter(|(branch, _)| branch.open) {
        SendMessageW(tree, 0x1102, 2, entry as i64);
    }
}
unsafe extern "system" fn proc(window: Word, message: u32, first: Word, second: SignedWord) -> SignedWord {
    let handle = client::sign(window);
    let dialog = GetWindowLongPtrW(handle, -21) as usize as *const Dialog;
    if let Some(dialog) = dialog.as_ref() {
        match message {
            0xf => {
                dialog.paint();
                return 0;
            }
            0x10 => {
                dialog.say(Input::Close);
                return 0;
            }
            0x111 => {
                dialog.command(first as usize & 0xffff, first as u32 >> 16, client::sign(second as Word));
                return 0;
            }
            0x4e => {
                PostMessageW(handle, LOOK, 0, 0);
                return 0;
            }
            LOOK => {
                dialog.look();
                return 0;
            }
            // Beschriftungen liegen auf der Farbe des Fensters.
            0x135 | 0x138 => {
                SetBkMode(client::sign(first), 1);
                return GetSysColorBrush(BUTTON_FACE) as SignedWord;
            }
            // DM_GETDEFID: Diesen drückt die Eingabetaste.
            0x400 => {
                let at = dialog.page.borrow().items.iter().position(|item| item.is_default && item.visible && item.enabled);
                return at.map_or(0, |at| (0x534b_0000 | (FIRST + at * STEP)) as SignedWord);
            }
            _ => {}
        }
    }
    DefWindowProcW(handle, message, first.into(), second.into()) as SignedWord
}
impl Windows {
    pub fn new(execute: Execute) -> Rc<Windows> {
        Rc::new(Windows { open: RefCell::new(Vec::new()), old: RefCell::new(None), execute })
    }
}
impl Screen for Windows {
    fn ask(&self, page: &Page) -> Input {
        unsafe {
            let is_open = self.open.borrow().last().is_some_and(|one| one.page.borrow().name == page.name);
            if is_open {
                self.open.borrow().last().inspect(|one| one.update(page, false));
            } else {
                let old = self.old.take();
                let owner = self.open.borrow().last().map_or(0, |one| one.window);
                let at = old.as_ref().map(|old| {
                    let mut area = Rect::default();
                    GetWindowRect(old.window, &mut area);
                    Point { x: area.left, y: area.top }
                });
                let new = Dialog::new(page, at, owner);
                if owner != 0 {
                    EnableWindow(owner, 0);
                }
                self.open.borrow_mut().push(new);
            }
            let (window, dialog) = match self.open.borrow().last() {
                Some(one) => (one.window, &raw const **one),
                None => return Input::Close,
            };
            // Er lebt in seiner Kiste, bis `close` ihn holt, und das ruft erst, wer die Eingabe bekommt.
            let dialog = &*dialog;
            let mut message = Message::EMPTY;
            loop {
                if let Some(input) = dialog.input.borrow_mut().pop_front() {
                    return input;
                }
                if GetMessageW(&mut message, 0, 0, 0) <= 0 {
                    // Das Ende gilt für das ganze Programm, also auch für den Dialog darunter.
                    PostQuitMessage(0);
                    return Input::Close;
                }
                if IsDialogMessageW(window, (&raw const message).cast()) == 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
    fn close(&self, name: &str) {
        let mut open = self.open.borrow_mut();
        let Some(at) = open.iter().rposition(|one| one.page.borrow().name == name) else { return };
        let old = open.remove(at);
        if let Some(below) = open.last() {
            // Erst freigeben, sonst käme ein fremdes Fenster nach vorn.
            unsafe { EnableWindow(below.window, 1) };
            return;
        }
        self.old.replace(Some(old));
    }
    fn tell(&self, text: &str) {
        let open = self.open.borrow();
        let (owner, title) = open.last().map_or((0, String::new()), |one| (one.window, one.page.borrow().title.clone()));
        unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(&title).as_ptr(), 0x30) };
    }
    fn execute(&self, properties: &[(String, String)]) -> u32 {
        self.old.take();
        (self.execute)(properties)
    }
}

/// Die eigene Anzeige: was gerade geschieht, ein Balken und „Abbrechen“
pub struct Progress {
    window: u64,
    view: Box<View>,
    total: Cell<i32>,
    done: Cell<i32>,
}
/// Was in der Anzeige steht. Die Fensterfunktion liest es über einen Zeiger.
struct View {
    stopped: Cell<bool>,
    title: String,
    what: String,
    now: RefCell<String>,
    /// Von 1000
    share: Cell<u64>,
    font: u64,
}
const PROGRESS_SIZE: [i32; 2] = [460, 196];
const CARD: Rect = Rect { left: 20, top: 70, right: 440, bottom: 134 };
const BAR: Rect = Rect { left: 36, top: 110, right: 424, bottom: 118 };
/// Ein Pfeil in eine Schale
const ARROW: [&[(i32, i32)]; 3] = [&[(80, 20), (80, 105)], &[(48, 73), (80, 105), (112, 73)], &[(25, 110), (25, 140), (135, 140), (135, 110)]];
impl View {
    unsafe fn paint(&self, window: u64) {
        let mut info = [0; INFO_WORDS];
        client::ntdll::NtUserGetDesktopInfo(&mut info);
        let tint = (info[19] & TINTED != 0).then_some(info[19] & 0xff_ffff);
        let washed = |rgb: u32| grafik::washed(rgb, tint);
        let blue = tint.map_or(0x2f8fe0, grafik::readable);
        let mut paint = Paint::default();
        let dc = BeginPaint(window, &mut paint);
        fill(dc, &gui::size(window), color(washed(CANVAS)));
        let mark = Rect::sized(20, 18, MARK, MARK);
        shine(dc, (mark.left + MARK / 2, mark.top + MARK / 2), washed(CANVAS), blue);
        draw_sign(dc, &mark, blue, &ARROW);
        SetBkMode(dc, 1);
        let write = |font: u64, area: Rect, ink: u32, text: &str| {
            let text: Vec<u16> = text.encode_utf16().collect();
            SelectObject(dc, font);
            SetTextColor(dc, color(washed(ink)));
            // Eine Zeile, ohne Unterstriche, am Ende mit Punkten
            DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut { area }, 0x8824);
        };
        let normal = GetStockObject(NORMAL_FONT);
        write(self.font, Rect::new(68, 14, 440, 38), INK, &self.title);
        write(normal, Rect::new(68, 37, 440, 58), MUTED, &self.what);
        float(dc, &CARD, CARD_RADIUS, washed(SURFACE), Height::Card);
        write(normal, Rect::new(BAR.left, 80, BAR.right, 102), INK, &self.now.borrow());
        SelectObject(dc, normal);
        draw_picture(dc, &BAR, washed(SURFACE), |canvas| grafik::progress(canvas, &Rect::sized(0, 0, BAR.width(), BAR.height()), (self.share.get(), 1000), (washed(ACCENT), washed(BORDER)), None));
        EndPaint(window, &paint);
    }
}
impl Progress {
    pub fn new(title: &str, what: &str, stops: bool) -> Progress {
        unsafe {
            register(PROGRESS_CLASS, progress);
            let window = frame(PROGRESS_CLASS, title, PROGRESS_SIZE, None, 0);
            let bold = Style { face: "Segoe UI".into(), size: 12, bits: 1, color: 0 };
            let view = Box::new(View { stopped: Cell::new(false), title: title.into(), what: what.into(), now: RefCell::new("Bereitet vor".into()), share: Cell::new(0), font: font(&bold) });
            SetWindowLongPtrW(window, -21, &raw const *view as i64);
            if stops {
                let button = CreateWindowExW(0, wide("Button").as_ptr(), wide("Abbrechen").as_ptr(), CHILD | TAB, 330, 148, 110, 32, window, 2, 0, 0);
                SendMessageW(button, 0x30, GetStockObject(NORMAL_FONT), 0);
            }
            ShowWindow(window, 5);
            let new = Progress { window, view, total: Cell::new(0), done: Cell::new(0) };
            new.pump();
            new
        }
    }
    pub fn window(&self) -> u64 {
        self.window
    }
    pub fn name(&self, text: &str) {
        if !text.is_empty() && *self.view.now.borrow() != text {
            self.view.now.replace(text.into());
            unsafe { InvalidateRect(self.window, &CARD, 0) };
        }
    }
    /// `[0, alle, …]` fängt neu an, `[2, Schritte, …]` geht weiter.
    pub fn count(&self, kind: i32, number: i32) {
        match kind {
            0 => {
                self.total.set(number);
                self.done.set(0);
            }
            2 => self.done.set(self.done.get().saturating_add(number)),
            _ => return,
        }
        let part = (i64::from(self.done.get().max(0)) * 1000 / i64::from(self.total.get().max(1))).min(1000) as u64;
        if self.view.share.replace(part) != part {
            unsafe { InvalidateRect(self.window, &BAR, 0) };
        }
    }
    /// Lässt das Fenster zu Wort kommen. `false`: Jemand will abbrechen.
    pub fn pump(&self) -> bool {
        let mut message = Message::EMPTY;
        unsafe {
            while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
                if IsDialogMessageW(self.window, (&raw const message).cast()) == 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
        !self.view.stopped.get()
    }
}
impl Drop for Progress {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.window, -21, 0);
            DestroyWindow(self.window);
            DeleteObject(self.view.font);
        }
    }
}
unsafe extern "system" fn progress(window: Word, message: u32, first: Word, second: SignedWord) -> SignedWord {
    let handle = client::sign(window);
    let view = (GetWindowLongPtrW(handle, -21) as usize as *const View).as_ref();
    // Schließen geht nur, wo es auch den Knopf gibt.
    let stops = message == 0x10 && GetDlgItem(handle, 2) != 0 || message == 0x111 && first as usize & 0xffff == 2;
    match (message, view) {
        (0xf, Some(view)) => view.paint(handle),
        (0x10 | 0x111, Some(view)) if stops => {
            view.stopped.set(true);
            EnableWindow(GetDlgItem(handle, 2), 0);
        }
        // Gemalt wird alles in `paint`, sonst blinkt es.
        (0x14, Some(_)) => return 1,
        (0x10, _) => {}
        _ => return DefWindowProcW(handle, message, first.into(), second.into()) as SignedWord,
    }
    0
}
