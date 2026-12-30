// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster „Programm auswählen“: alle Programme mit Symbol und einem Suchfeld. Steht eins nicht darin, führt „Datei auswählen …“ in den
//! gewohnten Dialog.
use crate::{network::{DestroyIcon, DrawIconEx}, rebind, *};
use grafik::{sign, NORMAL};
use ordner::names::units;

const CLASS: &str = "NyuProgrammwahl";
const SIDE: i32 = 24;
const ROW: i32 = 52;
/// So viele passen in das Fenster.
const SHOWN: usize = 6;

#[derive(Clone, Copy, PartialEq)]
enum Do {
    File,
    Leave,
    Take,
    Hit(usize),
}
struct One {
    name: String,
    path: String,
    /// `None`: noch nicht nachgesehen
    icon: Option<u64>,
}
struct State {
    all: Vec<One>,
    /// Was zur Suche passt, Stellen in `all`
    hits: Vec<usize>,
    chosen: usize,
    first: usize,
    field: u64,
    hot: Option<Do>,
    focus: Option<Do>,
    section: u64,
    title: String,
    /// Das Fenster ist fertig, und das kam heraus.
    done: bool,
    result: Option<String>,
}
unsafe fn state<'a>(window: u64) -> Option<&'a mut State> {
    (GetWindowLongPtrW(window, -21) as *mut State).as_mut()
}
/// Die Programme selbst, nicht die Verknüpfungen auf sie
fn programs() -> Vec<One> {
    let mut found: Vec<One> = Vec::new();
    for (name, path) in rebind::programs() {
        let path = if path.to_lowercase().ends_with(".lnk") {
            let Some(link) = wallpaper::read_file(&path).and_then(|bytes| ordner::link::read(&bytes, &units(&path))) else { continue };
            let (from, mut full) = ([&link.target[..], &[0]].concat(), [0u16; 1024]);
            let length = unsafe { ExpandEnvironmentStringsW(from.as_ptr(), full.as_mut_ptr(), 1024) } as usize;
            String::from_utf16_lossy(&full[..length.clamp(1, 1024) - 1])
        } else {
            path
        };
        let is_there = path.to_lowercase().ends_with(".exe") && unsafe { GetFileAttributesW(wide(&path).as_ptr()) } != u32::MAX;
        if is_there && !found.iter().any(|one| one.path.eq_ignore_ascii_case(&path)) {
            found.push(One { name, path, icon: None });
        }
    }
    found
}
impl State {
    unsafe fn search(&mut self) {
        let wanted = String::from_utf16_lossy(&window_text(self.field)).trim().to_lowercase();
        self.hits = (0..self.all.len()).filter(|&at| wanted.split_whitespace().all(|word| self.all[at].name.to_lowercase().contains(word))).collect();
        // Was so anfängt, steht oben.
        self.hits.sort_by_key(|&at| !self.all[at].name.to_lowercase().starts_with(&wanted));
        (self.chosen, self.first) = (0, 0);
        self.load();
    }
    /// Symbole braucht nur, was zu sehen ist.
    unsafe fn load(&mut self) {
        for &at in self.hits.iter().skip(self.first).take(SHOWN) {
            let one = &mut self.all[at];
            one.icon.get_or_insert_with(|| rebind::icon(&one.path));
        }
    }
    unsafe fn choose(&mut self, at: usize) {
        self.chosen = at.min(self.hits.len().saturating_sub(1));
        self.first = self.first.clamp((self.chosen + 1).saturating_sub(SHOWN), self.chosen);
        self.load();
    }
    /// Rollt, ohne etwas anderes zu wählen.
    unsafe fn roll(&mut self, by: i32) {
        self.first = self.first.saturating_add_signed(by as isize).min(self.hits.len().saturating_sub(SHOWN));
        self.load();
    }
    fn list(client: &Rect) -> Rect {
        Rect::sized(SIDE, 104, client.right - 2 * SIDE, ROW * SHOWN as i32)
    }
    fn buttons(client: &Rect) -> [(Rect, Do, &'static str); 3] {
        let (top, width) = (client.bottom - 52, |text: &str| NORMAL.width(text, 14) + 30);
        let take = Rect::sized(client.right - SIDE - width("Auswählen"), top, width("Auswählen"), 32);
        let leave = Rect::sized(take.left - 8 - width("Abbrechen"), top, width("Abbrechen"), 32);
        [(Rect::sized(SIDE, top, width("Datei auswählen …"), 32), Do::File, "Datei auswählen …"), (leave, Do::Leave, "Abbrechen"), (take, Do::Take, "Auswählen")]
    }
    fn items(&self, client: &Rect) -> Vec<(Rect, Do)> {
        let (list, shown) = (Self::list(client), self.hits.len().saturating_sub(self.first).min(SHOWN));
        let rows = (0..shown).map(|at| (Rect::sized(list.left, list.top + ROW * at as i32, list.width(), ROW), Do::Hit(self.first + at)));
        rows.chain(Self::buttons(client).into_iter().map(|one| (one.0, one.1))).collect()
    }
    unsafe fn paint(&self, dc: u64, client: &Rect) {
        let (list, normal) = (Self::list(client), GetStockObject(17));
        fill(dc, client, color(CANVAS));
        write(dc, self.section, Rect::new(SIDE, 16, client.right - SIDE, 42), INK, &self.title, LINE);
        card(dc, &Rect { bottom: list.top + ROW * self.hits.len().clamp(1, SHOWN) as i32, ..list });
        if self.hits.is_empty() {
            write(dc, normal, Rect { bottom: list.top + ROW, ..list }, MUTED, "Nichts gefunden. Unten kannst du die Datei selbst auswählen.", LINE | 1);
        }
        for (i, one) in self.hits.iter().map(|&at| &self.all[at]).enumerate().skip(self.first).take(SHOWN) {
            let row = Rect::sized(list.left, list.top + ROW * (i - self.first) as i32, list.width(), ROW);
            let (chosen, hot) = (i == self.chosen, self.hot == Some(Do::Hit(i)));
            if chosen || hot {
                round(dc, &row.grown(-4), CONTROL_RADIUS, color(ELEVATED), color(if chosen { CONTROL } else { ELEVATED }));
            } else if i > self.first {
                taskbar::line(dc, &row);
            }
            let place = Rect::sized(row.left + 14, row.top + 10, 32, 32);
            match one.icon {
                Some(icon) if icon != 0 => drop(DrawIconEx(dc, place.left, place.top, icon, 32, 32, 0, 0, 3)),
                _ => face::icon(dc, &place.grown(-6), sign::DIRECTORY, MUTED, if chosen || hot { ELEVATED } else { SURFACE }),
            }
            let text = Rect { left: row.left + 60, right: row.right - 22, ..row };
            write(dc, normal, Rect { top: row.top + 6, bottom: row.top + 27, ..text }, INK, &one.name, LINE);
            write(dc, normal, Rect { top: row.top + 26, bottom: row.top + 46, ..text }, MUTED, &one.path, LINE);
        }
        // Wo man in der Liste ist
        if self.hits.len() > SHOWN {
            let (all, long) = (list.height() - 16, (list.height() - 16) * SHOWN as i32 / self.hits.len() as i32);
            let top = list.top + 8 + (all - long.max(24)) * self.first as i32 / (self.hits.len() - SHOWN) as i32;
            pill(dc, &Rect::sized(list.right - 10, top, 4, long.max(24)), color(CONTROL));
        }
        for (area, what, text) in Self::buttons(client) {
            let (hot, focus) = (self.hot == Some(what), self.focus == Some(what));
            if what == Do::Take {
                let back = color(if self.hits.is_empty() { FAINT } else if hot || focus { MUTED } else { ACCENT });
                round(dc, &area, CONTROL_RADIUS, back, back);
            } else {
                round(dc, &area, CONTROL_RADIUS, color(if hot { ELEVATED } else { SURFACE }), color(if focus { CONTROL } else { BORDER }));
            }
            write(dc, normal, area, if what == Do::Take { ON_ACCENT } else { INK }, text, LINE | 1);
        }
    }
}
unsafe fn act(window: u64, what: Do) {
    let Some(state) = state(window) else { return };
    match what {
        Do::Leave => state.done = true,
        Do::Hit(at) => state.choose(at),
        Do::Take => if let Some(&at) = state.hits.get(state.chosen) {
            (state.result, state.done) = (Some(state.all[at].path.clone()), true);
        },
        Do::File => if let Some(path) = open_file(window, &state.title, "Programme (*.exe)\0*.exe\0", &wide(r"C:\Programme")) {
            (state.result, state.done) = (Some(path), true);
        },
    }
    repaint(window);
}
/// Tasten im Fenster und im Suchfeld. `true`: Das Feld bekommt sie nicht.
unsafe fn key(window: u64, code: u64) -> bool {
    let Some(state) = state(window) else { return false };
    match code {
        0x1b => act(window, Do::Leave),
        0x26 | 0x28 | 0x21 | 0x22 => {
            let by = if code < 0x23 { SHOWN } else { 1 };
            state.choose(if matches!(code, 0x28 | 0x22) { state.chosen + by } else { state.chosen.saturating_sub(by) });
            repaint(window);
        }
        9 => {
            const ALL: [Do; 3] = [Do::File, Do::Leave, Do::Take];
            let at = state.focus.map_or(0, |focus| 1 + ALL.iter().position(|&one| one == focus).unwrap_or(0));
            let next = (at + if GetKeyState(0x10) < 0 { ALL.len() } else { 1 }) % (ALL.len() + 1);
            state.focus = next.checked_sub(1).map(|at| ALL[at]);
            SetFocus(if state.focus.is_none() { state.field } else { window });
            repaint(window);
        }
        0x0d => act(window, state.focus.unwrap_or(Do::Take)),
        0x20 if state.focus.is_some() => act(window, state.focus.unwrap_or(Do::Take)),
        _ => return false,
    }
    true
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let over = || state(window)?.items(&size(window)).into_iter().find(|one| one.0.contains(second as i16 as i32, (second >> 16) as i16 as i32)).map(|one| one.1);
    match message {
        0x10 => act(window, Do::Leave),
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
        0x201 => over().into_iter().for_each(|what| act(window, what)),
        // WM_LBUTTONDBLCLK: Der erste Klick hat ihn schon gewählt.
        0x203 => over().into_iter().for_each(|what| act(window, if matches!(what, Do::Hit(_)) { Do::Take } else { what })),
        0x20a => if let Some(state) = state(window) {
            state.roll(if (first as i64 >> 16) as i16 > 0 { -1 } else { 1 });
            repaint(window);
        },
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
/// `None`, wenn der Benutzer abgebrochen hat. Solange es offen ist, ruht das Fenster dahinter.
pub unsafe fn choose(owner: u64, title: &str) -> Option<String> {
    let (class, name, module) = (wide(CLASS), wide(title), GetModuleHandleW(null()));
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    // CS_DBLCLKS. Ab dem zweiten Mal gibt es sie schon.
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 8, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) });
    let (mut around, mut work) = (Rect::default(), Rect::default());
    GetWindowRect(owner, &mut around);
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    let (width, height) = (600, 104 + ROW * SHOWN as i32 + 72 + 32);
    let x = ((around.left + around.right - width) / 2).clamp(work.left, (work.right - width).max(work.left));
    let y = ((around.top + around.bottom - height) / 2).clamp(work.top, (work.bottom - height).max(work.top));
    // WS_CAPTION, WS_SYSMENU, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x02c8_0000, x, y, width, height, owner, 0, module, 0);
    if window == 0 {
        return None;
    }
    // WS_CHILD, WS_VISIBLE, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
    let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x5401_0080, SIDE, 56, size(window).right - 2 * SIDE, 32, window, 1, 0, 0);
    SendMessageW(field, 0x30, GetStockObject(17), 0);
    SendMessageW(field, 0x1501, 1, wide("Programm suchen").as_ptr() as i64);
    let mut own = Box::new(State { all: programs(), hits: Vec::new(), chosen: 0, first: 0, field, hot: None, focus: None, section: font(17, 600), title: title.into(), done: false, result: None });
    own.search();
    let own = Box::into_raw(own);
    SetWindowLongPtrW(window, -21, own as i64);
    EnableWindow(owner, 0);
    ShowWindow(window, 1);
    SetFocus(field);
    let mut message = [0; 6];
    while !(*own).done {
        if GetMessageW(&mut message, 0, 0, 0) <= 0 {
            // Das ganze Programm hört auf, das muss auch die Schleife draußen erfahren.
            PostQuitMessage(0);
            break;
        }
        if message[1] as u32 == 0x100 && (message[0] == window || message[0] == field) && key(window, message[2]) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    // Erst das Fenster dahinter wecken, sonst kommt ein fremdes nach vorn.
    EnableWindow(owner, 1);
    SetWindowLongPtrW(window, -21, 0);
    DestroyWindow(window);
    SetForegroundWindow(owner);
    let own = Box::from_raw(own);
    DeleteObject(own.section);
    own.all.iter().filter_map(|one| one.icon).filter(|&icon| icon != 0).for_each(|icon| _ = DestroyIcon(icon));
    own.result
}
