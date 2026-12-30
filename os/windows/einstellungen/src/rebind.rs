// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster „Tastenkürzel ändern“ und „Taste belegen“. Solange es vorn ist, meldet ihm der Kernel gedrückte Kombinationen, statt sie auszuführen.
use crate::{face, keymap::{change, chips, chips_width, ink, listen, program, sign}, network::DrawIconEx, *};
use client::{kernel32::{FindClose, FindFirstFileW, FindNextFileW}, shortcuts::{layout, Shortcuts}, Found, NO_HANDLE};
use grafik::sign;
use nt::{keyboard::Layout, shortcut::{about, Act, Group, Keys, What, ACTIONS, INSIDE, SHORTCUT_SET, SHORTCUT_SWAP, WM_SHORTCUT}};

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
const CLASS: &str = "NyuTastenkürzel";
const SIDE: i32 = 24;
const ROW: i32 = 52;
/// So viele Treffer passen in das Fenster.
const SHOWN: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Usual,
    Leave,
    Take,
    Hit(usize),
}
struct Hit {
    name: String,
    /// Wie `What` es liest
    what: String,
    kind: String,
    icon: u64,
}
struct State {
    known: Shortcuts,
    layout: &'static Layout,
    /// Diese Kombination wird umgelegt oder belegt. `None`: eine Aktion, die keine mehr hat
    from: Option<Keys>,
    /// Was umgelegt wird, leer beim Belegen
    what: String,
    new: Option<Keys>,
    field: u64,
    hits: Vec<Hit>,
    programs: Vec<(String, String)>,
    /// Welcher Treffer gewählt ist und welcher oben steht
    chosen: usize,
    first: usize,
    hot: Option<Do>,
    focus: Option<Do>,
    section: u64,
    caps: [u64; 2],
}

unsafe fn state<'a>(window: u64) -> Option<&'a mut State> {
    (GetWindowLongPtrW(window, -21) as *mut State).as_mut()
}
/// Alles aus dem Startmenü und die eigenen Programme
pub fn programs() -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut variable = [0u16; 300];
    let length = unsafe { GetEnvironmentVariableW(wide("APPDATA").as_ptr(), variable.as_mut_ptr(), variable.len() as u32) } as usize;
    let own = format!(r"{}\Startmenü", String::from_utf16_lossy(&variable[..length.min(variable.len())]));
    collect(r"C:\Programme", ".exe", 0, &mut found);
    for folder in [r"C:\ProgramData\Startmenü", &own] {
        collect(folder, ".lnk", 4, &mut found);
    }
    found.sort_by_key(|one| one.0.to_lowercase());
    found.dedup_by(|one, two| one.0 == two.0);
    found
}
/// Das Symbol einer Datei, 0 = keins
pub unsafe fn icon(path: &str) -> u64 {
    let mut info = FileInfo { icon: 0, rest: [0; 340] };
    SHGetFileInfoW(wide(path).as_ptr(), 0, &mut info, size_of::<FileInfo>() as u32, 0x100);
    client::sign(info.icon)
}
fn collect(folder: &str, ending: &str, deep: u32, found: &mut Vec<(String, String)>) {
    unsafe {
        let mut data = Found::EMPTY;
        let search = FindFirstFileW(wide(&format!(r"{folder}\*")).as_ptr(), &mut data);
        while search != NO_HANDLE {
            let file = String::from_utf16_lossy(data.name());
            let path = format!(r"{folder}\{file}");
            if data.attributes & 0x10 != 0 {
                if deep > 0 && !file.starts_with('.') {
                    collect(&path, ending, deep - 1, found);
                }
            } else if data.attributes & 2 == 0 && file.to_lowercase().ends_with(ending) && found.len() < 2000 {
                found.push((program(&path).into(), path));
            }
            if FindNextFileW(search, &mut data) == 0 {
                FindClose(search);
                break;
            }
        }
    }
}
impl State {
    fn assigning(&self) -> bool {
        self.what.is_empty()
    }
    fn name(&self) -> String {
        match What::read(&self.what) {
            Some(What::Act(act)) => about(act).name.into(),
            Some(What::Program(path)) => program(path).into(),
            _ => String::new(),
        }
    }
    fn is_console(what: &str) -> bool {
        matches!(What::read(what), Some(What::Act(act)) if about(act).group == Group::Console)
    }
    /// Das Bit des Programms, in dem es gilt, sonst 0
    fn inside(&self) -> u8 {
        match What::read(&self.what) {
            Some(What::Act(act)) => about(act).group.inside(),
            _ => self.from.map_or(0, |from| from.held & INSIDE),
        }
    }
    fn usual(&self) -> Option<Keys> {
        match What::read(&self.what) {
            Some(What::Act(act)) => self.known.0.of(act).filter(|&keys| Some(keys) != self.from),
            _ => None,
        }
    }
    /// Was dort schon liegt
    fn other(&self) -> What<'_> {
        self.new.filter(|&new| Some(new) != self.from).map_or(What::Nothing, |new| self.known.on(new))
    }
    /// Geht das? Sonst steht da, warum nicht.
    fn trouble(&self) -> Option<&'static str> {
        let new = self.new?;
        if self.inside() != 0 {
            // Was überall gilt, kommt im Programm nie an.
            let taken = match self.known.on(Keys { held: new.held & !INSIDE, ..new }) {
                What::Act(act) => about(act).group != Group::Console,
                What::Program(_) => true,
                What::Nothing => false,
            };
            return if taken {
                Some("Diese Kombination gilt schon überall. Nimm eine andere oder leg erst die um.")
            } else if !new.is_usable(false) {
                Some(if self.known.0.is_mac() { "Hier gehen ⌘ oder ⌥ mit einer Taste und F1 bis F12. ⌘C und Ähnliches bleibt fest." } else { "Hier gehen Strg oder Alt mit einer Taste und F1 bis F12. Strg+C und Ähnliches bleibt fest." })
            } else {
                None
            };
        }
        if !new.is_usable(Self::is_console(&self.what)) {
            return Some(if new.is_usable(false) { if self.known.0.is_mac() { "In der Konsole geht das nicht mit ⌘." } else { "In der Konsole geht das nicht mit der Starttaste." } } else if self.known.0.is_mac() { "Diese Tasten wertet jedes Programm selbst aus. Nimm ⌘ dazu oder zwei von ⌃, ⌥ und ⇧." } else { "Diese Tasten wertet jedes Programm selbst aus. Nimm die Starttaste dazu oder zwei von Strg, Alt und Umschalt." });
        }
        if self.known.0.is_fixed(new) {
            return Some("Das wertet jedes Programm selbst aus, deshalb bleibt es fest.");
        }
        let (other, from) = (self.other(), self.from?);
        let console = matches!(other, What::Act(act) if about(act).group == Group::Console);
        (other != What::Nothing && !from.is_usable(console)).then_some("Das lässt sich nicht tauschen, weil die alten Tasten dort nicht gehen.")
    }
    fn can_take(&self) -> bool {
        if self.assigning() { self.chosen < self.hits.len() } else { self.new.is_some() && self.new != self.from && self.trouble().is_none() }
    }
    unsafe fn search(&mut self) {
        let wanted = String::from_utf16_lossy(&window_text(self.field)).trim().to_lowercase();
        let from = self.from.unwrap_or(Keys { held: 0, code: 0 });
        let mut hits: Vec<Hit> = Vec::new();
        for act in ACTIONS.iter().map(|one| one.act).filter(|&act| from.takes(What::Act(act)) && !matches!(act, Act::Window(_)) || from.held & INSIDE == 0 && matches!(act, Act::Window(_)) && !wanted.is_empty()) {
            let kind = self.known.of(act).map_or_else(|| "Aktion".into(), |keys| format!("Aktion, auch {}", self.known.name(keys, self.layout)));
            hits.push(Hit { name: about(act).name.into(), what: format!("{}", What::Act(act)), kind, icon: 0 });
        }
        // Ein Programm startet von überall oder gar nicht.
        hits.extend(self.programs.iter().filter(|_| from.held & INSIDE == 0).map(|(name, path)| Hit { name: name.clone(), what: format!("{}", What::Program(path)), kind: "Programm".into(), icon: 0 }));
        hits.retain(|hit| hit.name.to_lowercase().contains(&wanted) && What::read(&hit.what).is_some());
        // Was so anfängt, steht oben, ohne Suche das, was noch kein Kürzel hat.
        hits.sort_by_key(|hit| if wanted.is_empty() { hit.kind.contains("auch") } else { !hit.name.to_lowercase().starts_with(&wanted) });
        (self.hits, self.chosen, self.first) = (hits, 0, 0);
        self.load();
    }
    /// Symbole braucht nur, was zu sehen ist.
    unsafe fn load(&mut self) {
        for hit in self.hits.iter_mut().skip(self.first).take(SHOWN).filter(|hit| hit.icon == 0) {
            if let Some(What::Program(path)) = What::read(&hit.what) {
                hit.icon = icon(path);
            }
        }
    }
    fn field_place(client: &Rect) -> Rect {
        Rect::new(SIDE, 78, client.right - SIDE, 110)
    }
    fn list(client: &Rect) -> Rect {
        Rect::sized(SIDE, 122, client.right - 2 * SIDE, ROW * SHOWN as i32)
    }
    fn buttons(&self, client: &Rect) -> Vec<(Rect, Do, &'static str)> {
        let take = match self.other() {
            _ if self.assigning() => "Belegen",
            What::Nothing => "Übernehmen",
            _ if self.from.is_some() => "Tauschen",
            _ => "Ersetzen",
        };
        let (top, width) = (client.bottom - 52, |text: &str| grafik::NORMAL.width(text, 14) + 30);
        let right = Rect::sized(client.right - SIDE - width(take), top, width(take), 32);
        let mut buttons = vec![(Rect::sized(right.left - 8 - width("Abbrechen"), top, width("Abbrechen"), 32), Do::Leave, "Abbrechen"), (right, Do::Take, take)];
        if self.usual().is_some() && !self.assigning() {
            buttons.insert(0, (Rect::sized(SIDE, top, width("Wie ab Werk"), 32), Do::Usual, "Wie ab Werk"));
        }
        buttons
    }
    fn items(&self, client: &Rect) -> Vec<(Rect, Do)> {
        let list = Self::list(client);
        let shown = if self.assigning() { self.hits.len().saturating_sub(self.first).min(SHOWN) } else { 0 };
        let rows = (0..shown).map(|at| (Rect::sized(list.left, list.top + ROW * at as i32, list.width(), ROW), Do::Hit(self.first + at)));
        rows.chain(self.buttons(client).into_iter().map(|one| (one.0, one.1))).collect()
    }
    unsafe fn paint(&self, dc: u64, client: &Rect) {
        let normal = GetStockObject(17);
        fill(dc, client, color(CANVAS));
        let title = Rect::new(SIDE, 18, client.right - SIDE, 42);
        let below = Rect { top: 42, bottom: 64, ..title };
        if self.assigning() {
            let keys = self.from.map_or_else(String::new, |keys| self.known.name(keys, self.layout));
            write(dc, self.section, title, INK, &format!("{keys} ist frei"), LINE);
            write(dc, normal, below, MUTED, if self.inside() == 0 { "Such eine Aktion oder ein Programm." } else { "Such eine Aktion." }, LINE);
            self.paint_hits(dc, client);
        } else {
            write(dc, self.section, title, INK, &self.name(), LINE);
            write(dc, normal, below, MUTED, "Drück die neue Kombination.", LINE);
            let frame = Rect::sized(SIDE, 78, client.right - 2 * SIDE, 92);
            round(dc, &frame, 12, color(ACCENT), color(ACCENT));
            round(dc, &frame.grown(-2), 10, color(SURFACE), color(SURFACE));
            match self.new.or(self.from) {
                Some(keys) => {
                    let keys = (self.known.shown(keys), self.known.0);
                    let width = chips_width(self.caps[1], keys, self.layout, 36);
                    chips(dc, self.caps[1], ((client.right + width) / 2, (frame.top + frame.bottom) / 2), keys, self.layout, 36);
                }
                None => write(dc, normal, frame, FAINT, "Noch kein Kürzel", LINE | 1),
            }
            let other = match self.other() {
                What::Act(act) => Some(about(act).name),
                What::Program(path) => Some(program(path)),
                What::Nothing => None,
            };
            let note = match (self.trouble(), other) {
                (Some(trouble), _) => Some(("Das geht nicht".into(), String::from(trouble))),
                (None, Some(other)) => Some((format!("Schon vergeben an „{other}“"), match self.from {
                    Some(from) => format!("Beim Tauschen bekommt „{other}“ dafür {}.", self.known.name(from, self.layout)),
                    None => format!("„{other}“ hat danach kein Kürzel mehr."),
                })),
                _ => None,
            };
            if let Some((head, text)) = note {
                let area = Rect::sized(SIDE, frame.bottom + 12, frame.width(), 84);
                card(dc, &area);
                face::icon(dc, &Rect::sized(area.left + 14, area.top + 13, 20, 20), sign::WARNING, INK, SURFACE);
                write(dc, self.caps[0], Rect::new(area.left + 44, area.top + 11, area.right - 14, area.top + 33), INK, &head, LINE);
                // DT_WORDBREAK
                write(dc, normal, Rect::new(area.left + 44, area.top + 34, area.right - 14, area.bottom - 6), MUTED, &text, 0x10);
            }
        }
        for (area, what, text) in self.buttons(client) {
            let (hot, focus) = (self.hot == Some(what), self.focus == Some(what));
            if what == Do::Take {
                let back = color(if !self.can_take() { FAINT } else if hot || focus { MUTED } else { ACCENT });
                round(dc, &area, CONTROL_RADIUS, back, back);
            } else {
                round(dc, &area, CONTROL_RADIUS, color(if hot { ELEVATED } else { SURFACE }), color(if focus { CONTROL } else { BORDER }));
            }
            write(dc, normal, area, if what == Do::Take { ON_ACCENT } else { INK }, text, LINE | 1);
        }
    }
    unsafe fn paint_hits(&self, dc: u64, client: &Rect) {
        let (list, normal) = (Self::list(client), GetStockObject(17));
        card(dc, &Rect { bottom: list.top + ROW * self.hits.len().clamp(1, SHOWN) as i32, ..list });
        if self.hits.is_empty() {
            write(dc, normal, Rect { bottom: list.top + ROW, ..list }, MUTED, "Nichts gefunden", LINE | 1);
        }
        for (at, hit) in self.hits.iter().enumerate().skip(self.first).take(SHOWN) {
            let row = Rect::sized(list.left, list.top + ROW * (at - self.first) as i32, list.width(), ROW);
            let (chosen, hot) = (at == self.chosen, self.hot == Some(Do::Hit(at)));
            if chosen || hot {
                round(dc, &row.grown(-4), CONTROL_RADIUS, color(ELEVATED), color(if chosen { CONTROL } else { ELEVATED }));
            } else if at > self.first {
                taskbar::line(dc, &row);
            }
            let place = Rect::sized(row.left + 14, row.top + 12, 28, 28);
            if hit.icon != 0 {
                DrawIconEx(dc, place.left, place.top, hit.icon, 28, 28, 0, 0, 3);
            } else if let Some(what) = What::read(&hit.what) {
                round(dc, &place, 7, color(ink(what)), color(ink(what)));
                face::icon(dc, &place.grown(-5), sign(what), WHITE, ink(what));
            }
            let room = grafik::NORMAL.width(&hit.kind, 14) + 2;
            write(dc, normal, Rect { left: row.left + 54, right: row.right - 28 - room, ..row }, INK, &hit.name, LINE);
            write(dc, normal, Rect { left: row.right - TILE_GAP - room, right: row.right - TILE_GAP, ..row }, MUTED, &hit.kind, LINE | 2);
        }
    }
    unsafe fn take(&self) -> Result<(), &'static str> {
        if self.assigning() {
            let (Some(from), Some(hit)) = (self.from, self.hits.get(self.chosen)) else { return Ok(()) };
            return change(SHORTCUT_SET, from.number(), 0, &hit.what);
        }
        let Some(new) = self.new else { return Ok(()) };
        match self.from {
            Some(from) => change(SHORTCUT_SWAP, from.number(), new.number(), ""),
            None => change(SHORTCUT_SET, new.number(), 0, &self.what),
        }
    }
    unsafe fn choose(&mut self, at: usize) {
        self.chosen = at.min(self.hits.len().saturating_sub(1));
        self.first = self.first.clamp((self.chosen + 1).saturating_sub(SHOWN), self.chosen);
        self.load();
    }
}
unsafe fn act(window: u64, what: Do) {
    let Some(state) = state(window) else { return };
    match what {
        Do::Leave => {
            DestroyWindow(window);
            return;
        }
        Do::Usual => state.new = state.usual(),
        Do::Hit(at) => state.choose(at),
        Do::Take if !state.can_take() => {}
        Do::Take => match state.take() {
            Ok(()) => {
                DestroyWindow(window);
                return;
            }
            Err(message) => drop(MessageBoxW(window, wide(message).as_ptr(), wide(NAME).as_ptr(), 0x30)),
        },
    }
    repaint(window);
}
/// Tasten im Fenster und im Suchfeld. `true`: Das Feld bekommt sie nicht.
unsafe fn key(window: u64, code: u64) -> bool {
    let Some(state) = state(window) else { return false };
    match code {
        0x1b => act(window, Do::Leave),
        0x26 | 0x28 if state.assigning() => {
            state.choose(if code == 0x28 { state.chosen + 1 } else { state.chosen.saturating_sub(1) });
            repaint(window);
        }
        0x09 => {
            let all: Vec<Do> = state.buttons(&size(window)).iter().map(|one| one.1).collect();
            let at = state.focus.and_then(|focus| all.iter().position(|&one| one == focus));
            let next = if GetKeyState(0x10) < 0 { at.map_or(Some(all.len() - 1), |at| at.checked_sub(1)) } else { at.map_or(Some(0), |at| (at + 1 < all.len()).then_some(at + 1)) };
            state.focus = next.map(|at| all[at]);
            SetFocus(if state.focus.is_none() && state.assigning() { state.field } else { window });
            repaint(window);
        }
        0x0d => {
            let what = state.focus.unwrap_or(Do::Take);
            act(window, what);
        }
        0x20 if state.focus.is_some() => {
            let what = state.focus.unwrap_or(Do::Take);
            act(window, what);
        }
        _ => return false,
    }
    true
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let over = || {
        let client = size(window);
        state(window)?.items(&client).into_iter().find(|one| one.0.contains(second as i16 as i32, (second >> 16) as i16 as i32)).map(|one| one.1)
    };
    match message {
        0x2 => {
            listen(window, 0);
            PostQuitMessage(0);
        }
        // WM_ACTIVATE
        0x6 => {
            if first & 0xffff != 0 && state(window).is_some_and(|state| !state.assigning()) {
                listen(window, 2);
            }
            return DefWindowProcW(window, message, first, second);
        }
        WM_SHORTCUT => if let (Some(state), Some(keys)) = (state(window).filter(|state| !state.assigning()), Keys::from_number(first as u32)) {
            let bit = state.inside();
            // Mit ⌘ kommt im Programm Strg an.
            let keys = if bit == 0 { keys } else { state.known.inner(keys, bit) };
            (state.new, state.focus) = (Some(keys), None);
            repaint(window);
        },
        0xf => {
            let mut info = Paint::default();
            let screen = BeginPaint(window, &mut info);
            let client = size(window);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, 1);
            state(window).into_iter().for_each(|state| state.paint(dc, &client));
            BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, 0xcc_0020);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            EndPaint(window, &info);
        }
        0x14 => return 1,
        0x100 => drop(key(window, first)),
        // WM_COMMAND, EN_CHANGE
        0x111 if first >> 16 == 0x300 => {
            state(window).into_iter().for_each(|state| state.search());
            repaint(window);
        }
        0x200 => {
            let hot = over();
            if let Some(state) = state(window).filter(|state| state.hot != hot) {
                state.hot = hot;
                repaint(window);
            }
        }
        0x201 => if let Some(what) = over() {
            act(window, what);
        },
        // WM_LBUTTONDBLCLK gibt es ohne CS_DBLCLKS nicht. WM_MOUSEWHEEL
        0x20a => if let Some(state) = state(window).filter(|state| state.assigning()) {
            let at = if (first as i64 >> 16) as i16 > 0 { state.chosen.saturating_sub(1) } else { state.chosen + 1 };
            state.choose(at);
            repaint(window);
        },
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
pub unsafe fn run(order: &str) -> u32 {
    let (known, layout) = (Shortcuts::read(), layout());
    let (from, what) = match order.strip_prefix('+') {
        Some(act) => (None, String::from(act)),
        None => {
            let Some(keys) = u32::from_str_radix(order, 16).ok().and_then(Keys::from_number) else { return 1 };
            (Some(keys), match known.on(keys) {
                What::Nothing => String::new(),
                what => format!("{what}"),
            })
        }
    };
    if !what.is_empty() && What::read(&what).is_none() {
        return 1;
    }
    let assigning = what.is_empty();
    let (class, name) = (wide(CLASS), wide(if assigning { "Taste belegen" } else { "Tastenkürzel ändern" }));
    let old = FindWindowW(class.as_ptr(), null());
    if old != 0 {
        SetForegroundWindow(old);
        return 0;
    }
    let info = wallpaper::screen();
    gui::use_shade(info[26]);
    TINT.store(info[19], Relaxed);
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let (width, height) = (640, if assigning { 440 } else { 376 });
    // WS_CAPTION, WS_SYSMENU, WS_MINIMIZEBOX, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x02ca_0000, work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    let field = if assigning {
        let place = State::field_place(&size(window));
        // WS_CHILD, WS_VISIBLE, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x5401_0080, place.left, place.top, place.width(), place.height(), window, 1, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0x1501, 1, wide("Aktion oder Programm suchen").as_ptr() as i64);
        field
    } else {
        0
    };
    let programs = if assigning { programs() } else { Vec::new() };
    let state = Box::leak(Box::new(State { known, layout, from, what, new: None, field, hits: Vec::new(), programs, chosen: 0, first: 0, hot: None, focus: None, section: font(17, 600), caps: [font(14, 600), font(18, 600)] }));
    if assigning {
        state.search();
    }
    SetWindowLongPtrW(window, -21, state as *mut State as i64);
    ShowWindow(window, 1);
    SetForegroundWindow(window);
    if assigning { SetFocus(field) } else { SetFocus(window) };
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && message[0] != window && key(window, message[2]) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
