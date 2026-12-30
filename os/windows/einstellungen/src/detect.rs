// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster „Tastatur erkennen“: Es zeigt ein Zeichen, und die Lage der gedrückten Taste verrät das Layout. Danach gilt es auf Probe, bis
//! jemand es übernimmt oder das Fenster schließt.
use crate::{face, guess, editor::{ShellExecuteW, PROGRAM}, keys::{picture, picture_height, read}, *};
use client::ntdll::NyuChangeLayout;
use grafik::sign;
use nt::{keyboard::{Layout, LAYOUTS}, layout::*, Status};

const CLASS: &str = "NyuTastaturErkennen";
const NAME: &str = "Tastatur erkennen";
const HEADER: i32 = 76;
const CAP: i32 = 104;
const SIDE: i32 = 24;

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Choose,
    Missing,
    Wrong,
    Take,
}
struct State {
    left: Vec<&'static Layout>,
    /// Gefragt und gedrückt
    asked: Vec<(char, Option<u8>)>,
    /// Die Tastatur, auf der gedrückt wurde
    board: Option<u32>,
    done: Option<&'static Layout>,
    /// Die letzte Taste passte zu nichts.
    odd: bool,
    /// Zum Ausprobieren
    field: u64,
    hot: Option<Do>,
    /// Mit der Tabulatortaste gewählt
    focus: Option<Do>,
    large: u64,
    section: u64,
    small: u64,
}

unsafe fn state<'a>(window: u64) -> Option<&'a mut State> {
    (GetWindowLongPtrW(window, -21) as *mut State).as_mut()
}
/// Auf welcher wurde zuletzt getippt?
fn last() -> Option<u32> {
    let boards = read().0;
    boards.iter().find(|board| board.known & LAYOUT_LAST != 0).or(boards.first()).map(|board| board.board)
}
impl State {
    fn restart(&mut self) {
        self.leave();
        (self.left, self.odd, self.focus) = (LAYOUTS.iter().collect(), false, None);
        self.asked.clear();
    }
    /// Die Probe ist vorbei.
    fn leave(&mut self) {
        if let (Some(_), Some(board)) = (self.done.take(), self.board) {
            unsafe { NyuChangeLayout(LAYOUT_BACK, board, 0) };
        }
    }
    fn answer(&mut self, scan: Option<u8>) {
        let Some(c) = guess::question(&self.left).filter(|_| self.done.is_none()) else { return };
        let left = guess::answer(&self.left, c, scan);
        self.odd = left.is_empty();
        if self.odd {
            return;
        }
        self.board = last();
        self.asked.push((c, scan));
        self.left = left;
        if guess::question(&self.left).is_none() {
            let (layout, Some(board)) = (self.left[0], self.board) else { return };
            // Klappt das nicht, sagt es „Übernehmen“.
            unsafe { NyuChangeLayout(LAYOUT_TRY, board, layout.id) };
            (self.done, self.focus) = (Some(layout), None);
        }
    }
    fn buttons(&self, client: &Rect) -> [(Rect, Do, &'static str); 2] {
        let texts = if self.done.is_some() { [(Do::Wrong, "Stimmt nicht"), (Do::Take, "Übernehmen")] } else { [(Do::Choose, "Selbst auswählen"), (Do::Missing, "Diese Taste gibt es nicht")] };
        let top = client.bottom - 32 - 20;
        texts.map(|(what, text)| {
            let width = grafik::NORMAL.width(text, 14) + 30;
            (Rect::sized(if matches!(what, Do::Choose | Do::Wrong) { SIDE } else { client.right - SIDE - width }, top, width, 32), what, text)
        })
    }
    fn picture(&self, client: &Rect) -> Rect {
        let width = (client.right - 2 * SIDE).min(690);
        Rect::sized((client.right - width) / 2, HEADER + 18, width, picture_height(width))
    }
    unsafe fn arrange(&self, client: &Rect) {
        let picture = self.picture(client);
        let width = picture.width().min(420);
        // SWP_NOZORDER, SWP_NOACTIVATE und Zeigen oder Verstecken
        SetWindowPos(self.field, 0, (client.right - width) / 2, picture.bottom + 14, width, 32, if self.done.is_some() { 0x54 } else { 0x94 });
    }
    unsafe fn paint(&self, dc: u64, client: &Rect) {
        let normal = GetStockObject(17);
        fill(dc, client, color(CANVAS));
        fill(dc, &Rect { bottom: HEADER, ..*client }, color(SURFACE));
        fill(dc, &Rect { top: HEADER - 1, bottom: HEADER, ..*client }, color(HAIRLINE));
        let title = Rect::new(SIDE, 14, client.right - SIDE, 40);
        let about = Rect { top: 38, bottom: 60, ..title };
        if let Some(layout) = self.done {
            face::icon(dc, &Rect::sized(SIDE, 18, 18, 18), sign::CHECK, ON, SURFACE);
            write(dc, self.section, Rect { left: SIDE + 26, ..title }, INK, layout.name, LINE);
            // Finnisch und Schwedisch etwa sind Taste für Taste gleich.
            let same: Vec<&str> = self.left.iter().map(|layout| layout.name).filter(|name| *name != layout.name).collect();
            let with: Vec<String> = self.asked.iter().filter(|one| one.1.is_some()).map(|one| String::from(one.0)).collect();
            let text = match with.split_last() {
                None => "Erkannt, weil Tasten fehlen".into(),
                Some((last, [])) => format!("Erkannt mit {last}"),
                Some((last, more)) => format!("Erkannt mit {} und {last}", more.join(", ")),
            };
            let text = if same.is_empty() { text } else { format!("{text}. Genauso beschriftet: {}", same.join(", ")) };
            write(dc, normal, about, MUTED, &text, LINE);
            let marks: Vec<u8> = self.asked.iter().filter_map(|one| one.1).collect();
            picture(self.small, dc, &self.picture(client), layout, &marks);
        } else if let Some(c) = guess::question(&self.left) {
            write(dc, self.section, title, INK, "Welche Tastatur hast du?", LINE);
            let (ink, text) = if self.odd { (DANGER, "Dazu kennt NyuOS kein Layout. Drück die Taste noch einmal oder wähl selbst.") } else { (MUTED, "Drück die Taste, auf der dieses Zeichen steht.") };
            write(dc, normal, about, ink, text, LINE);
            let cap = Rect::sized((client.right - CAP) / 2, (HEADER + client.bottom - 52 - CAP) / 2 - 10, CAP, CAP);
            round(dc, &cap.moved(0, 5), 14, color(BORDER), color(BORDER));
            round(dc, &cap, 14, color(SURFACE), color(BORDER));
            write(dc, self.large, cap, INK, c.encode_utf8(&mut [0; 4]), LINE | 1);
            let (now, all) = (self.asked.len() as i32, (self.asked.len() + guess::remaining(&self.left)) as i32);
            for at in 0..all {
                let ink = color(if at <= now { ACCENT } else { BORDER });
                round(dc, &Rect::sized(client.right / 2 - (all * 15 - 7) / 2 + 15 * at, cap.bottom + 20, 8, 8), 4, ink, ink);
            }
        }
        for (area, what, text) in self.buttons(client) {
            let (hot, focus) = (self.hot == Some(what), self.focus == Some(what));
            if what == Do::Take {
                let back = color(if hot || focus { MUTED } else { ACCENT });
                round(dc, &area, CONTROL_RADIUS, back, back);
            } else {
                round(dc, &area, CONTROL_RADIUS, color(if hot { ELEVATED } else { SURFACE }), color(if focus { CONTROL } else { BORDER }));
            }
            write(dc, normal, area, if what == Do::Take { ON_ACCENT } else { INK }, text, LINE | 1);
        }
    }
}
unsafe fn show(window: u64) {
    let Some(state) = state(window) else { return };
    state.arrange(&size(window));
    repaint(window);
    SetFocus(if state.done.is_some() { state.field } else { window });
}
unsafe fn act(window: u64, what: Do) {
    let Some(state) = state(window) else { return };
    match what {
        Do::Choose => {
            ShellExecuteW(0, wide("open").as_ptr(), wide(PROGRAM).as_ptr(), wide("ms-settings:keyboard").as_ptr(), null(), 1);
            DestroyWindow(window);
            return;
        }
        Do::Missing => state.answer(None),
        Do::Wrong => {
            state.restart();
            SetWindowTextW(state.field, wide("").as_ptr());
        }
        Do::Take => {
            let (Some(layout), Some(board)) = (state.done, state.board) else { return };
            if NyuChangeLayout(LAYOUT_SET, board, layout.id) == Status::SUCCESS {
                state.done = None; // Beim Schließen gibt es nichts mehr zurückzunehmen.
                DestroyWindow(window);
                return;
            }
            MessageBoxW(window, wide("Das Layout ließ sich nicht speichern.").as_ptr(), wide(NAME).as_ptr(), 0x30);
        }
    }
    show(window);
}
unsafe fn key(window: u64, code: u64, details: i64) {
    let Some(state) = state(window) else { return };
    let (scan, extended, again) = ((details >> 16) as u8, details >> 24 & 1 != 0, details >> 30 & 1 != 0);
    let buttons = state.buttons(&size(window)).map(|one| one.1);
    match code {
        _ if again => {}
        0x1b => drop(DestroyWindow(window)),
        0x09 => {
            state.focus = Some(if state.focus == Some(buttons[0]) { buttons[1] } else { buttons[0] });
            repaint(window);
        }
        0x0d | 0x20 => if let Some(what) = state.focus {
            act(window, what);
        },
        // Mit Strg oder AltGr ist es ein Kürzel und keine Antwort.
        _ if !extended && GetKeyState(0x11) >= 0 && guess::keys().any(|one| one == scan) && state.done.is_none() => {
            state.answer(Some(scan));
            show(window);
        }
        _ => {}
    }
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let over = || {
        let client = size(window);
        state(window)?.buttons(&client).into_iter().find(|one| one.0.contains(second as i16 as i32, (second >> 16) as i16 as i32)).map(|one| one.1)
    };
    match message {
        0x1 => {
            // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
            let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, 1, 0, 0);
            SendMessageW(field, 0x30, GetStockObject(17), 0);
            SendMessageW(field, 0xc5, 200, 0);
            SendMessageW(field, 0x1501, 1, wide("Zum Ausprobieren hier tippen").as_ptr() as i64);
            let new = State { left: LAYOUTS.iter().collect(), asked: Vec::new(), board: None, done: None, odd: false, field, hot: None, focus: None, large: font(52, 600), section: font(17, 600), small: font(13, 400) };
            SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
        }
        0x2 => {
            state(window).into_iter().for_each(|state| state.leave());
            PostQuitMessage(0);
        }
        0x5 => {
            state(window).into_iter().for_each(|state| state.arrange(&size(window)));
            repaint(window);
        }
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
        0x100 => key(window, first, second),
        0x200 => {
            let hot = over();
            if let Some(state) = state(window).filter(|state| state.hot != hot) {
                state.hot = hot;
                repaint(window);
            }
        }
        0x201 => {
            SetFocus(window);
            if let Some(what) = over() {
                act(window, what);
            }
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
pub unsafe fn run() -> u32 {
    let (class, name) = (wide(CLASS), wide(NAME));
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
    let (width, height) = (822.min(work.width() - 40), 520.min(work.height() - 20));
    // WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0x12cf_0000, work.left + (work.width() - width) / 2, work.top + (work.height() - height) / 2, width, height, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    SetForegroundWindow(window);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        // Im Feld gehören diese Tasten dem Fenster.
        if message[1] as u32 == 0x100 && message[0] != window && matches!(message[2], 0x09 | 0x0d | 0x1b) {
            match message[2] {
                0x0d => act(window, Do::Take),
                0x1b => drop(DestroyWindow(window)),
                _ => {
                    SetFocus(window);
                    key(window, 0x09, 0);
                }
            }
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
