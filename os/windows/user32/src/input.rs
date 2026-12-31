// SPDX-License-Identifier: GPL-2.0-or-later
//! Maus, Tastatur, Fokus, Timer, Schreibmarke und Zwischenablage
use crate::{message::*, *};
use nt::window::{CURSOR_CROSS, CURSOR_NONE, CURSOR_TEXT, CURSOR_WAIT};

#[derive(Clone, Copy)]
pub struct Timer {
    pub window: u64,
    pub number: u64,
    pub period: u64,
    pub next: u64,
    pub work: u64,
}
/// Nummer des Timers, der die Schreibmarke blinken lässt
pub const BLINK: u64 = u64::MAX;

#[bridge::export]
pub extern "system" fn SetTimer(window: u64, number: u64, period: u32, work: u64) -> u64 {
    let mut state = state();
    let owner = match state.windows.get(&window) {
        Some(window) => window.thread,
        None if window == 0 => thread(),
        None => return fail(ERROR_INVALID_WINDOW) as u64,
    };
    let period = u64::from(period.clamp(10, i32::MAX as u32));
    let timers = &mut state.threads.entry(owner).or_default().timers;
    let old = timers.iter().position(|timer| (timer.window, timer.number) == (window, number));
    // Ohne Fenster vergibt das System die Nummer, außer der Timer besteht schon.
    let number = match old {
        None if window == 0 => (1..).find(|n| timers.iter().all(|t| t.window != 0 || t.number != *n)).unwrap(),
        _ => number,
    };
    if let Some(old) = old {
        timers.remove(old);
    }
    timers.push(Timer { window, number, period, next: now() + period, work });
    drop(state);
    if owner != thread() {
        wake(owner);
    }
    number.max(1)
}
#[bridge::export]
pub extern "system" fn KillTimer(window: u64, number: u64) -> i32 {
    let mut state = state();
    let mut found = false;
    for queue in state.threads.values_mut() {
        queue.timers.retain(|timer| {
            let this = (timer.window, timer.number) == (window, number);
            found |= this;
            !this
        });
    }
    found.into()
}

/// Handles der eingebauten Mauszeiger
pub const fn cursor(kind: u32) -> u64 {
    0x10000 + kind as u64
}
#[bridge::export]
pub unsafe extern "system" fn LoadCursorW(instance: u64, name: u64) -> u64 {
    match name {
        // Mit Datei ist immer das gemeint, was darin steht, auch unter den Nummern von Windows.
        _ if instance != 0 => image::load_cursor(instance, name),
        32512 => cursor(0),
        32513 => cursor(CURSOR_TEXT),
        32514 => cursor(CURSOR_WAIT),
        32650 => cursor(nt::window::CURSOR_BUSY),
        32648 => cursor(nt::window::CURSOR_NO),
        32651 => cursor(nt::window::CURSOR_HELP),
        32516 => cursor(nt::window::CURSOR_UP),
        32515 => cursor(CURSOR_CROSS),
        32649 => cursor(nt::window::CURSOR_HAND),
        32644 => cursor(nt::window::CURSOR_LEFT_RIGHT),
        32645 => cursor(nt::window::CURSOR_UP_DOWN),
        32642 => cursor(nt::window::CURSOR_DIAGONAL),
        32643 => cursor(nt::window::CURSOR_OTHER_DIAGONAL),
        32646 => cursor(nt::window::CURSOR_MOVE),
        _ => cursor(0),
    }
}
#[bridge::export]
pub unsafe extern "system" fn LoadCursorA(instance: u64, name: u64) -> u64 {
    if name < 0x10000 {
        return LoadCursorW(instance, name);
    }
    LoadCursorW(instance, zero(wide(name as *const u8)).as_ptr() as u64)
}
#[bridge::export]
pub extern "system" fn DestroyCursor(_cursor: u64) -> i32 {
    1
}
static CURSOR: Mutex<(u64, i32)> = Mutex::new((cursor(0), 0));
/// Zeigt den eingestellten Zeiger über dem Fenster unter der Maus.
fn apply_cursor(hidden: bool, cursor_handle: u64) {
    let own = (cursor(0)..=cursor(CURSOR_NONE)).contains(&cursor_handle);
    let kind = if hidden || cursor_handle == 0 || image::is_blank(cursor_handle) { CURSOR_NONE } else if own { (cursor_handle - cursor(0)) as u32 } else { 0 };
    let mut state = state();
    let hover = state.queue().hover;
    if let Some((root, _)) = state.root(hover) {
        unsafe { NtUserSetCursor(state.windows[&root].kernel, kind) };
    }
}
#[bridge::export]
pub extern "system" fn SetCursor(new: u64) -> u64 {
    if new != 0 && !(cursor(0)..=cursor(CURSOR_NONE)).contains(&new) && !image::is_cursor(new) {
        return fail(1402) as u64;
    }
    let (old, count) = {
        let mut current = CURSOR.lock();
        (core::mem::replace(&mut current.0, new), current.1)
    };
    apply_cursor(count < 0, new);
    old
}
pub fn is_cursor_shown() -> bool {
    CURSOR.lock().1 >= 0
}
#[bridge::export]
pub extern "system" fn GetCursor() -> u64 {
    CURSOR.lock().0
}
#[bridge::export]
pub extern "system" fn ShowCursor(show: i32) -> i32 {
    let (cursor, count) = {
        let mut current = CURSOR.lock();
        current.1 += if show != 0 { 1 } else { -1 };
        *current
    };
    apply_cursor(count < 0, cursor);
    count
}

#[bridge::export]
pub unsafe extern "system" fn GetCursorPos(place: *mut Point) -> i32 {
    let info = system::desktop();
    place.write(Point { x: info[3] as i32, y: info[4] as i32 });
    1
}
/// Zustand beim Stand der zuletzt geholten Nachricht
#[bridge::export]
pub extern "system" fn GetKeyState(key: i32) -> i16 {
    let key = key as usize & 255;
    let mut state = state();
    let queue = state.queue();
    let bit = |keys: &[u64; 4]| (keys[key / 64] >> (key % 64) & 1) as i16;
    -(bit(&queue.keys) << 7) << 8 | bit(&queue.toggled)
}
#[bridge::export]
pub extern "system" fn GetAsyncKeyState(key: i32) -> i16 {
    let (info, key) = (system::desktop(), key as usize & 255);
    // Tasten der Maus: links 1, rechts 2, Mitte 4
    let down = match key {
        1 => info[6] & 1 != 0,
        2 => info[6] & 2 != 0,
        4 => info[6] & 4 != 0,
        _ => info[8 + key / 32] >> (key % 32) & 1 != 0,
    };
    if down { i16::MIN } else { 0 }
}
#[bridge::export]
pub unsafe extern "system" fn GetKeyboardState(keys: *mut u8) -> i32 {
    for key in 0..256 {
        let state = GetKeyState(key);
        keys.add(key as usize).write((state >> 8 & 0x80 | state & 1) as u8);
    }
    1
}

#[bridge::export]
pub extern "system" fn GetFocus() -> u64 {
    state().queue().focus
}
#[bridge::export]
pub unsafe extern "system" fn SetFocus(window: u64) -> u64 {
    let old = {
        let mut state = state();
        if window != 0 && state.windows.get(&window).is_none_or(|w| w.thread != thread() || w.has(window::WS_DISABLED)) {
            return fail(ERROR_INVALID_WINDOW) as u64;
        }
        if let Some((root, _)) = state.root(window) {
            state.windows.get_mut(&root).unwrap().focus = window;
        }
        // Mit einem Gast im selben äußeren Fenster geht die Tastatur zwischen zwei Prozessen hin und her.
        let outer = state.root(window).map(|(root, _)| &state.windows[&root]);
        if let Some(outer) = outer.filter(|outer| outer.home != 0 || !state.guests.is_empty()) {
            NyuGiveKeys(outer.kernel);
        }
        core::mem::replace(&mut state.queue().focus, window)
    };
    if old != window {
        if old != 0 {
            send(old, WM_KILLFOCUS, window, 0);
        }
        // Der Empfänger kann den Fokus gerade weitergegeben haben.
        if window != 0 && GetFocus() == window {
            send(window, WM_SETFOCUS, old, 0);
        }
    }
    old
}
/// Ein anderer Prozess im selben äußeren Fenster hat jetzt die Tastatur.
pub unsafe fn lose_focus() {
    let old = {
        let mut state = state();
        let old = core::mem::take(&mut state.queue().focus);
        if let Some((root, _)) = state.root(old) {
            state.windows.get_mut(&root).unwrap().focus = 0;
        }
        old
    };
    if old != 0 {
        send(old, WM_KILLFOCUS, 0, 0);
    }
}
#[bridge::export]
pub extern "system" fn GetCapture() -> u64 {
    state().capture
}
#[bridge::export]
pub unsafe extern "system" fn SetCapture(window: u64) -> u64 {
    let old = {
        let mut state = state();
        let Some((root, _)) = state.root(window) else { return fail(ERROR_INVALID_WINDOW) as u64 };
        NtUserSetCapture(state.windows[&root].kernel);
        core::mem::replace(&mut state.capture, window)
    };
    if old != 0 && old != window {
        send(old, 0x215, 0, window as i64);
    }
    old
}
#[bridge::export]
pub unsafe extern "system" fn ReleaseCapture() -> i32 {
    let old = core::mem::take(&mut state().capture);
    if old != 0 {
        NtUserSetCapture(0);
        send(old, 0x215, 0, 0); // WM_CAPTURECHANGED
    }
    1
}
/// TRACKMOUSEEVENT
#[repr(C)]
pub struct Track {
    size: u32,
    flags: u32,
    window: nt::Word,
    time: u32,
}
/// Die Maus bleibt in einem Fenster fast stehen. Nach der Zeit bekommt es einmal WM_MOUSEHOVER.
#[derive(Clone, Copy)]
pub struct Hover {
    pub window: u64,
    place: (i32, i32),
    period: u64,
    pub next: u64,
}
/// Seite des Quadrats, in dem sie bleiben muss, und Zeit in Millisekunden, wie bei Windows
pub const HOVER_AREA: i32 = 4;
pub const HOVER_TIME: u32 = 400;
impl Hover {
    /// Die Maus ist jetzt hier. Zu weit weg fängt die Zeit von vorn an.
    pub fn moved(&mut self, place: (i32, i32)) {
        if (place.0 - self.place.0).abs() > HOVER_AREA / 2 || (place.1 - self.place.1).abs() > HOVER_AREA / 2 {
            (self.place, self.next) = (place, now() + self.period);
        }
    }
    /// Gedrückte Tasten und Stelle, wie sie in der Nachricht stehen
    pub fn message(&self, keys: &[u64; 4], corner: (i32, i32)) -> (u64, i64) {
        // Links, rechts, Umschalt, Strg, Mitte
        let held = [(1, 1), (2, 2), (0x10, 4), (0x11, 8), (4, 0x10)].into_iter().filter(|(code, _)| keys[0] & 1 << code != 0);
        (held.map(|(_, bit)| bit).sum(), pack(self.place.0 - corner.0, self.place.1 - corner.1))
    }
}
#[bridge::export]
pub unsafe extern "system" fn TrackMouseEvent(track: *mut Track) -> i32 {
    const HOVER: u32 = 1;
    const LEAVE: u32 = 2;
    const FRAME: u32 = 0x10;
    const QUERY: u32 = 0x4000_0000;
    const CANCEL: u32 = 0x8000_0000;
    let Track { size, flags, window, time } = track.read();
    if size as usize != size_of::<Track>() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut state = state();
    if flags & QUERY != 0 {
        let (over, hovers) = (state.queue().hover, state.queue().hovers);
        let leaves = state.windows.get(&over).is_some_and(|window| window.track);
        let hovers = hovers.filter(|hovers| hovers.window == over);
        let flags = if leaves { LEAVE } else { 0 } | if hovers.is_some() { HOVER } else { 0 };
        track.write(Track { size, flags, window: if flags != 0 { over as nt::Word } else { 0 }, time: hovers.map_or(0, |hovers| hovers.period as u32) });
        return 1;
    }
    if flags & !(HOVER | LEAVE | FRAME | CANCEL) != 0 {
        return fail(1004); // ERROR_INVALID_FLAGS
    }
    let handle = client::sign(window);
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    if flags & (HOVER | FRAME) == HOVER | FRAME && flags & CANCEL == 0 {
        return fail(station::ERROR_NOT_SUPPORTED); // Im Rahmen gibt es das noch nicht.
    }
    if flags & LEAVE != 0 {
        window.track = flags & CANCEL == 0;
    }
    if flags & HOVER != 0 {
        let queue = state.queue();
        if flags & CANCEL != 0 {
            queue.hovers = queue.hovers.filter(|hovers| hovers.window != handle);
        } else if queue.hover == handle {
            let period = if matches!(time, 0 | u32::MAX) { HOVER_TIME } else { time }.into();
            queue.hovers = Some(Hover { window: handle, place: (queue.last.place.x, queue.last.place.y), period, next: now() + period });
        }
    }
    1
}

unsafe fn shift(window: u64, points: *mut Point, count: usize, sign: i32) -> Option<(i32, i32)> {
    let own = state().on_screen(window);
    let corner = match own {
        _ if window == 0 || window == window::GetDesktopWindow() => (0, 0),
        Some(corner) => corner,
        None => window::elsewhere(window).map(|(_, inner, ..)| (inner.left, inner.top))?,
    };
    for i in 0..count {
        let point = points.add(i);
        point.write(Point { x: (*point).x + sign * corner.0, y: (*point).y + sign * corner.1 });
    }
    Some(corner)
}
#[bridge::export]
pub unsafe extern "system" fn ClientToScreen(window: u64, point: *mut Point) -> i32 {
    shift(window, point, 1, 1).map_or_else(|| fail(ERROR_INVALID_WINDOW), |_| 1)
}
#[bridge::export]
pub unsafe extern "system" fn ScreenToClient(window: u64, point: *mut Point) -> i32 {
    shift(window, point, 1, -1).map_or_else(|| fail(ERROR_INVALID_WINDOW), |_| 1)
}
#[bridge::export]
pub unsafe extern "system" fn MapWindowPoints(from: u64, to: u64, points: *mut Point, count: u32) -> i32 {
    let (Some(a), Some(b)) = (shift(from, points, count as usize, 1), shift(to, points, count as usize, -1)) else {
        return fail(ERROR_INVALID_WINDOW);
    };
    pack(a.0 - b.0, a.1 - b.1) as i32
}
#[bridge::export]
pub extern "system" fn ChildWindowFromPoint(parent: u64, point: Point) -> u64 {
    let state = state();
    let Some(window) = state.windows.get(&parent).filter(|w| w.size().contains(point.x, point.y)) else { return 0 };
    window.children.iter().copied()
        .find(|child| state.windows.get(child).is_some_and(|child| child.covers(point.x, point.y)))
        .unwrap_or(parent)
}

/// So breit ist die Schreibmarke mindestens. Ein einzelner Punkt geht auf großen Bildschirmen unter, deshalb gilt das auch, wenn ein Programm nur einen verlangt.
pub const CARET_WIDTH: i32 = 2;
/// Schreibmarke. Sie kehrt die Farben um, zweimal zeichnen stellt also alles wieder her.
#[derive(Clone, Copy, Default)]
pub struct Caret {
    pub window: u64,
    place: (i32, i32),
    size: (i32, i32),
    /// So oft versteckt
    hidden: i32,
    /// Gerade zu sehen
    drawn: bool,
    /// War schon einmal zu sehen. Browser und Editoren zeichnen ihren Strich selbst und zeigen diesen hier nie, er sagt nur, wo sie sind.
    seen: bool,
}
impl Caret {
    /// Fenster, Fläche darin und ob sie sich gerade zeigt
    pub fn info(&self) -> (u64, Rect, bool) {
        let ((x, y), (width, height)) = (self.place, self.size);
        (self.window, Rect::new(x, y, x + width, y + height), self.window != 0 && self.drawn)
    }
}
unsafe fn flip(state: &mut State) {
    let caret = &mut state.queue().caret;
    caret.drawn = !caret.drawn;
    let Caret { window, place, size, .. } = *caret;
    let Some((bitmap, corner)) = state.root(window).map(|(root, corner)| (state.windows[&root].bitmap, corner)) else {
        return;
    };
    let window = &state.windows[&window];
    let visible = window.size().moved(corner.0, corner.1);
    let dc = gdi::NyuCreateWindowDC(bitmap, corner.0, corner.1, &visible, 1);
    gdi::PatBlt(dc, place.0, place.1, size.0, size.1, 0x55_0009);
    let (mut unused, mut area) = (0, Rect::default());
    gdi::NyuTakeChanged(dc, &mut unused, &mut area);
    gdi::DeleteDC(dc);
    let caret = state.queue().caret.window;
    if let Some((root, _)) = state.root(caret) {
        let root = state.windows.get_mut(&root).unwrap();
        root.dirty = root.dirty.join(&area);
    }
}
pub unsafe fn blink(state: &mut State) {
    let caret = state.queue().caret;
    if caret.window != 0 && caret.hidden == 0 {
        flip(state);
    }
}
/// Ändert die Schreibmarke, während sie nicht zu sehen ist.
unsafe fn change(work: impl FnOnce(&mut Caret)) {
    let mut state = state();
    if state.queue().caret.drawn {
        flip(&mut state);
    }
    let queue = state.queue();
    work(&mut queue.caret);
    let show = queue.caret.window != 0 && queue.caret.hidden == 0;
    queue.timers.retain(|timer| timer.number != BLINK);
    if show {
        queue.timers.push(Timer { window: 0, number: BLINK, period: 530, next: now() + 530, work: 0 });
        flip(&mut state);
    }
}
/// Sagt dem Schreibtisch, wo gerade geschrieben wird. Er zeigt darauf, siehe `NyuCaret`.
unsafe fn tell_place() {
    let mut state = state();
    let Caret { window, place, size, hidden, seen, .. } = state.queue().caret;
    let Some((root, corner)) = state.root(window) else { return };
    let line = Rect::sized(place.0, place.1, size.0, size.1);
    // Aus dem Feld herausgerollt oder vom Programm wieder versteckt
    let shown = (hidden == 0 || !seen) && state.is_visible(window) && state.windows[&window].size().contains(place.0, place.1 + size.1 / 2);
    let line = line.moved(corner.0, corner.1);
    let kernel = state.windows[&root].kernel;
    drop(state);
    let sides = [line.left, line.top, line.right, line.bottom];
    NyuCaret(kernel, if shown { &raw const sides } else { core::ptr::null() });
}
/// Beim Zeichnen des Fensters darf sie nicht im Bild sein.
pub unsafe fn pause_caret(window: u64, pause: bool) {
    let has = state().queue().caret.window == window;
    if has {
        change(|caret| caret.hidden += if pause { 1 } else { -1 });
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreateCaret(window: u64, _bitmap: u64, width: i32, height: i32) -> i32 {
    change(|caret| *caret = Caret { window, size: (width.max(CARET_WIDTH), height.max(1)), hidden: 1, ..Caret::default() });
    1
}
#[bridge::export]
pub unsafe extern "system" fn DestroyCaret() -> i32 {
    let kernel = {
        let mut state = state();
        let window = state.queue().caret.window;
        state.root(window).map(|(root, _)| state.windows[&root].kernel)
    };
    if let Some(kernel) = kernel {
        NyuCaret(kernel, core::ptr::null());
    }
    change(|caret| *caret = Caret::default());
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetCaretPos(x: i32, y: i32) -> i32 {
    change(|caret| caret.place = (x, y));
    tell_place();
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetCaretPos(place: *mut Point) -> i32 {
    place.write(state().queue().caret.place.into());
    1
}
unsafe fn show_caret(window: u64, by: i32) -> i32 {
    let mine = {
        let mut state = state();
        let caret = state.queue().caret.window;
        caret != 0 && (window == 0 || window == caret)
    };
    if mine {
        change(|caret| {
            caret.hidden = (caret.hidden + by).max(0);
            caret.seen |= caret.hidden == 0;
        });
        tell_place();
    }
    mine.into()
}
#[bridge::export]
pub unsafe extern "system" fn ShowCaret(window: u64) -> i32 {
    show_caret(window, -1)
}
#[bridge::export]
pub unsafe extern "system" fn HideCaret(window: u64) -> i32 {
    show_caret(window, 1)
}
/// `flags`: 1 Versteckte übergehen, 2 Gesperrte, 4 Durchsichtige
#[bridge::export]
pub extern "system" fn ChildWindowFromPointEx(parent: u64, point: Point, flags: u32) -> u64 {
    let state = state();
    let Some(window) = state.windows.get(&parent).filter(|w| w.size().contains(point.x, point.y)) else { return 0 };
    let counts = |child: &Window| child.covers(point.x, point.y)
        && !(flags & 1 != 0 && !child.has(window::WS_VISIBLE) || flags & 2 != 0 && child.has(window::WS_DISABLED)
            || flags & 4 != 0 && child.ex_style & 0x20 != 0);
    window.children.iter().copied().find(|child| state.windows.get(child).is_some_and(counts)).unwrap_or(parent)
}
/// Findet nur eigene Fenster, über andere erfährt ein Programm nichts.
#[bridge::export]
pub extern "system" fn WindowFromPoint(point: Point) -> u64 {
    let state = state();
    let mut found = 0;
    // Das zuletzt angelegte liegt meist oben, vorn ist auf jeden Fall das aktive.
    let active = state.threads.values().map(|queue| queue.active).find(|&active| active != 0);
    let tops = state.windows.iter().rev().filter(|(_, window)| !window.is_child()).map(|(&handle, _)| handle);
    for top in active.into_iter().chain(tops) {
        // Was durchsichtig für Klicks ist (WS_EX_LAYERED und WS_EX_TRANSPARENT), zählt nicht.
        if state.windows.get(&top).is_some_and(|w| w.has(window::WS_VISIBLE) && w.ex_style & 0x8_0020 != 0x8_0020 && w.covers(point.x, point.y)) {
            found = top;
            break;
        }
    }
    while let Some(window) = state.windows.get(&found) {
        let Some(corner) = state.on_screen(found) else { break };
        let (x, y) = (point.x - corner.0, point.y - corner.1);
        let hit = window.children.iter().copied().find(|child| {
            state.windows.get(child).is_some_and(|w| w.has(window::WS_VISIBLE) && w.covers(x, y))
        });
        match hit {
            Some(child) => found = child,
            None => break,
        }
    }
    found
}
#[bridge::export]
pub extern "system" fn GetCaretBlinkTime() -> u32 {
    530
}
#[bridge::export]
pub extern "system" fn SetCaretBlinkTime(_milliseconds: u32) -> i32 {
    1
}
