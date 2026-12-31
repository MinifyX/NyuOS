// SPDX-License-Identifier: GPL-2.0-or-later
//! Was um den Inhalt eines Fensters liegt und nicht dem Kernel gehört: Menüleiste,
//! Bildlaufleisten und der Rand von Kindfenstern.
use crate::{class::Class, gdi::*, message::*, window::*, *};
use grafik::theme::*;

/// Dicke einer Bildlaufleiste
pub const BAR: i32 = 16;
/// Kleinster Schieber
const THUMB: i32 = 28;

pub const HORIZONTAL: usize = 0;
pub const VERTICAL: usize = 1;
const STYLES: [u32; 2] = [WS_HSCROLL, WS_VSCROLL];

/// Antworten auf WM_NCHITTEST
pub const HIT_NOTHING: i64 = 0;
pub const HIT_CLIENT: i64 = 1;
pub const HIT_MENU: i64 = 5;
const HIT_BARS: [i64; 2] = [6, 7];
const HIT_BORDER: i64 = 18;

const LINE_BACK: u32 = 0;
const PAGE_BACK: u32 = 2;
const PAGE_ON: u32 = 3;
const DROPPED: u32 = 4;
const TRACKING: u32 = 5;
const ENDED: u32 = 8;

/// Zustand einer Bildlaufleiste
#[derive(Clone, Copy)]
pub struct Bar {
    min: i32,
    max: i32,
    page: u32,
    pub position: i32,
    /// Beim Ziehen, solange das Programm noch nicht nachgezogen hat
    track: i32,
    dragged: bool,
    disabled: bool,
}
impl Bar {
    pub const NEW: Self = Bar { min: 0, max: 100, page: 0, position: 0, track: 0, dragged: false, disabled: false };
    /// Letzte Stelle. Die Seite steht dann am Ende.
    fn last(&self) -> i32 {
        let page = i64::from(self.page).max(1) - 1;
        (i64::from(self.max) - page).max(self.min.into()) as i32
    }
    fn needed(&self) -> bool {
        self.last() > self.min
    }
    /// Anfang und Länge des Schiebers auf einer Bahn dieser Länge
    pub fn thumb(&self, length: i32) -> Option<(i32, i32)> {
        if !self.needed() || self.disabled || length < THUMB {
            return None;
        }
        let range = i64::from(self.max) - i64::from(self.min) + 1;
        let size = match self.page {
            0 => THUMB,
            page => (i64::from(length) * i64::from(page) / range) as i32,
        }.clamp(THUMB, length);
        let position = if self.dragged { self.track } else { self.position };
        let far = i64::from(position) - i64::from(self.min);
        let whole = i64::from(self.last()) - i64::from(self.min);
        Some(((i64::from(length - size) * far.clamp(0, whole) / whole) as i32, size))
    }
    /// Stelle, wenn der Schieber hier anfängt
    fn position_at(&self, start: i32, length: i32) -> i32 {
        let Some((_, size)) = self.thumb(length) else { return self.position };
        let (free, whole) = (i64::from(length - size).max(1), i64::from(self.last()) - i64::from(self.min));
        (i64::from(self.min) + (i64::from(start).clamp(0, free) * whole + free / 2) / free) as i32
    }
}

/// Ränder, die `user32` um den Inhalt legt: links, oben, rechts, unten
pub fn border(class: &Class, style: u32, ex_style: u32) -> i32 {
    if style & (WS_CHILD | WS_POPUP) != WS_CHILD {
        return 0;
    }
    let sunken = ex_style & WS_EX_CLIENTEDGE != 0;
    match class.atom {
        class::EDIT | class::LIST if sunken || style & WS_BORDER != 0 => ROUND_BORDER,
        class::BUTTON | class::COMBO => 0,
        _ if sunken => ROUND_BORDER,
        _ if style & WS_BORDER != 0 || ex_style & 0x2_0000 != 0 => 1,
        _ => 0,
    }
}
/// So breit ist der Rand eines runden Felds: Dann ragt der eckige Inhalt nicht über die Rundung.
pub const ROUND_BORDER: i32 = 3;

impl Window {
    /// Ganzes Fenster ohne den Rahmen des Kernels, im selben Bezug wie `client`
    pub fn outer(&self) -> Rect {
        if self.is_child() { self.frame } else { self.surface }
    }
}
impl State {
    /// Berechnet den Inhalt neu. Liefert, ob sich seine Größe geändert hat.
    pub fn arrange(&mut self, handle: u64) -> bool {
        let Some(window) = self.windows.get(&handle) else { return false };
        let (outer, old, menu) = (window.outer(), window.client, window.menu);
        let border = border(&window.class, window.style, window.ex_style);
        let style = window.style;
        let mut client = Rect::new(outer.left + border, outer.top + border, outer.right - border, outer.bottom - border);
        if menu != 0 && !self.windows[&handle].is_child() {
            client.top += self.menu_height(menu, client.width());
        }
        if style & WS_VSCROLL != 0 && client.width() >= BAR {
            client.right -= BAR;
        }
        if style & WS_HSCROLL != 0 && client.height() >= BAR {
            client.bottom -= BAR;
        }
        client = Rect { right: client.right.max(client.left), bottom: client.bottom.max(client.top), ..client };
        let window = self.windows.get_mut(&handle).unwrap();
        window.client = client;
        window.framed = client != outer;
        window.frame_dirty |= window.framed;
        self.guide();
        (client.width(), client.height()) != (old.width(), old.height())
    }
    /// Fläche einer Bildlaufleiste, ab der Ecke des ganzen Fensters
    pub fn bar_area(&self, handle: u64, which: usize) -> Option<Rect> {
        let window = self.windows.get(&handle)?;
        if window.class.atom == class::SCROLLBAR {
            return Some(window.size());
        }
        let outer = window.outer();
        let inner = window.client.moved(-outer.left, -outer.top);
        (window.style & STYLES[which] != 0).then_some(match which {
            VERTICAL => Rect::new(inner.right, inner.top, inner.right + BAR, inner.bottom),
            _ => Rect::new(inner.left, inner.bottom, inner.right, inner.bottom + BAR),
        })
    }
    /// Was liegt an dieser Stelle des Bildschirms?
    fn hit(&self, handle: u64, x: i32, y: i32) -> i64 {
        let (Some(corner), Some(window)) = (self.on_screen(handle), self.windows.get(&handle)) else { return HIT_NOTHING };
        let (x, y) = (x - corner.0, y - corner.1);
        if window.size().contains(x, y) {
            return HIT_CLIENT;
        }
        let (dx, dy) = (window.client.left - window.outer().left, window.client.top - window.outer().top);
        for which in [HORIZONTAL, VERTICAL] {
            if self.bar_area(handle, which).is_some_and(|area| area.contains(x + dx, y + dy)) {
                return HIT_BARS[which];
            }
        }
        if window.menu != 0 && !window.is_child() && y < 0 { HIT_MENU } else { HIT_BORDER }
    }
}

/// Ordnet neu an. `true`: Der Inhalt hat eine andere Größe.
pub fn relayout(handle: u64) -> bool {
    let mut state = state();
    let resized = state.arrange(handle);
    if resized {
        state.invalidate_tree(handle);
    }
    resized
}
/// Dasselbe, und das Fenster erfährt es.
pub unsafe fn rearrange(handle: u64) {
    if relayout(handle) {
        position::after(handle, 0, position::BY_ITSELF | position::SWP_FRAMECHANGED);
    }
}
pub fn dirty(handle: u64) {
    if let Some(window) = state().windows.get_mut(&handle) {
        window.frame_dirty = window.framed;
    }
}

unsafe fn paint_bar(dc: u64, area: &Rect, bar: &Bar, vertical: bool, hot: bool, back: u32) {
    fill(dc, area, back);
    let length = if vertical { area.height() } else { area.width() };
    let Some((start, size)) = bar.thumb(length - 4) else { return };
    let (start, wide) = (start + 2, if hot || bar.dragged { 8 } else { 6 });
    let thumb = if vertical {
        Rect::sized(area.left + (area.width() - wide) / 2, area.top + start, wide, size)
    } else {
        Rect::sized(area.left + start, area.top + (area.height() - wide) / 2, size, wide)
    };
    let color = if bar.dragged { system::accent() } else if hot { CONTROL } else if grafik::is_dark() { 0x5a5968 } else { 0xc3c3cb };
    NyuFillPill(dc, &thumb, gdi::color(color));
}

/// WM_NCPAINT
pub unsafe fn paint(handle: u64) {
    let (outer, client, border, bars, hot, enabled, menu, class, parent, plain) = {
        let state = state();
        let Some(window) = state.windows.get(&handle).filter(|window| window.framed) else { return };
        let outer = window.outer();
        (Rect::sized(0, 0, outer.width(), outer.height()), window.client.moved(-outer.left, -outer.top),
            border(&window.class, window.style, window.ex_style),
            [HORIZONTAL, VERTICAL].map(|which| state.bar_area(handle, which).map(|area| (area, window.bars[which]))),
            window.hot, !window.has(WS_DISABLED), window.menu, window.class.atom, window.parent, window.style & 0x800 != 0)
    };
    let focus = input::GetFocus() == handle;
    let dc = paint::open(handle, None, true);
    if dc == 0 {
        return;
    }
    // Ein Textfeld, in das man nicht schreiben kann, sieht auch so aus.
    let back = if enabled && !(class == class::EDIT && plain) { SURFACE } else { CANVAS };
    match border {
        0 => {}
        ROUND_BORDER => {
            // Hinter den runden Ecken liegt das Elternfenster.
            SaveDC(dc);
            NyuFillRect(dc, &outer, draw::control_colors(behind(handle).unwrap_or(parent), WM_CTLCOLORSTATIC, dc, handle));
            RestoreDC(dc, -1);
            let line = if !enabled { BORDER } else if focus { INK } else { CONTROL };
            field(dc, &outer, CONTROL_RADIUS, line, back);
        }
        _ => {
            draw::FrameRect(dc, &outer, 17);
        }
    }
    for (which, bar) in bars.iter().enumerate() {
        if let Some((area, bar)) = bar {
            paint_bar(dc, area, bar, which == VERTICAL, hot == HIT_BARS[which], back);
        }
    }
    if let [Some((across, _)), Some((down, _))] = bars {
        fill(dc, &Rect::new(down.left, across.top, down.right, across.bottom), back);
    }
    if menu != 0 && client.top > 0 && parent_is_none(handle) {
        menu::paint_bar(handle, menu, dc, Rect { bottom: client.top, ..outer });
    }
    paint::ReleaseDC(handle, dc);
}
/// Liegt das Fenster ganz auf einer Reiterleiste daneben, sieht man hinter den Ecken sie und nicht das Elternfenster.
fn behind(handle: u64) -> Option<u64> {
    let state = state();
    let window = state.windows.get(&handle)?;
    let frame = window.frame;
    state.windows.get(&window.parent)?.children.iter().copied().find(|child| *child != handle && state.windows.get(child).is_some_and(|child| {
        child.has(WS_VISIBLE) && child.class.key == "systabcontrol32" && child.frame.meet(&frame) == frame
    }))
}
fn parent_is_none(handle: u64) -> bool {
    state().windows.get(&handle).is_some_and(|window| !window.is_child())
}

pub fn hit(handle: u64, x: i32, y: i32) -> i64 {
    state().hit(handle, x, y)
}
/// Die Maus ist über diesem Teil des Rahmens, 0 = über keinem.
pub fn set_hot(handle: u64, hot: i64) {
    let mut state = state();
    if let Some(window) = state.windows.get_mut(&handle).filter(|window| window.hot != hot) {
        window.hot = hot;
        window.frame_dirty |= window.framed;
    }
    if hot != HIT_MENU {
        state.menu_hot(handle, None);
    }
}

/// NCCALCSIZE_PARAMS: neuer Rahmen, alter Rahmen und alter Inhalt, dazu WINDOWPOS
#[repr(C)]
struct Sizes {
    areas: [Rect; 3],
    place: *const position::Place,
}
/// Fragt das Programm mit WM_NCCALCSIZE, ob es den Rahmen selbst zeichnet. Dann geht sein Inhalt bis an die obere Kante. Andere
/// Ränder als unsere oder keine gibt es nicht. `true`, wenn sich etwas geändert hat.
pub unsafe fn ask(handle: u64, first: bool) -> bool {
    let Some((id, frame, client, style, Some(old))) = state().windows.get(&handle)
        .map(|window| (window.kernel, window.frame, window.surface, window.style, window.bare)) else { return false };
    let place = position::Place { window: handle as nt::Word, after: 0, area: [frame.left, frame.top, frame.width(), frame.height()], flags: 0x20 };
    let mut sizes = Sizes { areas: [frame, frame, client], place: &place };
    send(handle, WM_NCCALCSIZE, (!first).into(), &raw mut sizes as i64);
    // Vergrößerte Fenster ragen bei Windows ein paar Punkte aus dem Bild, das rechnen Programme heraus.
    let bare = style & WS_CAPTION != WS_CAPTION || sizes.areas[0].top - frame.top < nt::window::TITLE_BAR / 2;
    let none = style & (WS_CAPTION | WS_THICKFRAME) == 0;
    let flag = if none { nt::window::SET_BARE | nt::window::SET_PLAIN } else if bare { nt::window::SET_BARE } else { nt::window::SET_FRAMED };
    if flag == old || NtUserSetWindowPos(id, &[0; 4], flag) != nt::Status::SUCCESS {
        return false;
    }
    if let Some(window) = state().windows.get_mut(&handle) {
        window.bare = Some(flag);
    }
    true
}
/// Antwort auf WM_NCCALCSIZE, wenn das Programm nichts Eigenes will
pub unsafe fn calculate(handle: u64, area: *mut Rect) {
    let borders = state().windows.get(&handle).map_or([0; 4], |window| match window.bare {
        Some(_) if window.has(WS_CAPTION) => nt::window::borders(nt::window::CAPTION | if window.has(WS_MAXIMIZE) { nt::window::MAXIMIZED } else { 0 }),
        Some(_) => [0; 4],
        None => [border(&window.class, window.style, window.ex_style); 4],
    });
    if let Some(area) = area.as_mut() {
        *area = Rect::new(area.left + borders[0], area.top + borders[1], area.right - borders[2], area.bottom - borders[3]);
    }
}
/// Kanten zu HTLEFT bis HTBOTTOMRIGHT: 1 links, 2 rechts, 4 oben, 8 unten
const EDGES: [u32; 8] = [1, 2, 4, 5, 6, 8, 9, 10];
/// Zeiger über einer Stelle, die das Programm zum Rand erklärt hat
pub fn cursor(hit: i64) -> Option<u64> {
    let edges = EDGES.get(usize::try_from(hit - 10).ok()?)?;
    Some(match edges {
        1 | 2 => 32644,
        4 | 8 => 32645,
        5 | 10 => 32642,
        _ => 32643,
    })
}
/// SC_MOVE und SC_SIZE: Der Benutzer zieht mit der gedrückten Taste. Anders als bei Windows wartet der Aufruf nicht auf das Ende.
pub unsafe fn drag(handle: u64, command: u64) {
    let edges = match command {
        0xf010..=0xf01f => 0,
        0xf001..=0xf008 => EDGES[command as usize - 0xf001],
        _ => return, // Mit den Pfeiltasten geht es noch nicht.
    };
    let id = {
        let state = state();
        state.root(handle).and_then(|(root, _)| state.windows.get(&root)).map_or(0, |window| window.kernel)
    };
    if NyuDragWindow(id, edges) == nt::Status::SUCCESS {
        // Vom Loslassen erfährt das Programm nichts.
        state().queue().keys[0] &= !2;
    }
}
/// Klicks auf Stellen, die das Programm selbst zu Titelleiste, Rand oder Knopf erklärt hat. `true`: erledigt
pub unsafe fn own_part(handle: u64, message: u32, hit: i64) -> bool {
    const TITLE: i64 = 2;
    const BUTTONS: [(i64, u64); 3] = [(8, 0xf020), (9, 0xf030), (20, 0xf060)];
    let Some((style, pressed)) = state().windows.get_mut(&handle).map(|window| (window.style, core::mem::take(&mut window.pressed))) else { return true };
    let grow = if style & WS_MAXIMIZE != 0 { 0xf120 } else { 0xf030 };
    let command = match (message, hit) {
        (WM_NCLBUTTONDBLCLK, TITLE) if style & WS_MAXIMIZEBOX != 0 => grow,
        (WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK, TITLE) => 0xf012,
        (WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK, 10..=17) => 0xf000 + hit as u64 - 9,
        (WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK, 8 | 9 | 20) => {
            // Wie bei Windows wartet schon das Drücken auf das Loslassen. Das bekommt das Programm nicht mehr, sonst macht es dasselbe noch einmal.
            if input::GetKeyState(1) < 0 {
                if !released_on(handle, hit) {
                    return true;
                }
                match hit {
                    8 => 0xf020,
                    9 => grow,
                    _ => 0xf060,
                }
            } else {
                // Die Taste ist gar nicht gedrückt, ein Programm schickt die Nachrichten selbst.
                if let Some(window) = state().windows.get_mut(&handle) {
                    window.pressed = hit;
                }
                return true;
            }
        }
        // Erst beim Loslassen auf demselben Knopf
        (WM_NCLBUTTONUP, _) if hit == pressed => match BUTTONS.iter().find(|button| button.0 == hit) {
            Some((9, _)) => grow,
            Some(button) => button.1,
            None => return false,
        },
        _ => return false,
    };
    send(handle, WM_SYSCOMMAND, command, 0);
    true
}

/// Wartet, bis die Maustaste losgelassen wird. War das noch auf demselben Teil des Rahmens?
unsafe fn released_on(handle: u64, hit: i64) -> bool {
    let mut same = false;
    input::SetCapture(handle);
    modal(|message| {
        if input::GetCapture() != handle {
            return Next::End;
        }
        match message.message {
            WM_LBUTTONUP => {
                let ((x, y), corner) = (unpack(i64::from(message.second)), state().on_screen(handle).unwrap_or((0, 0)));
                same = send(handle, WM_NCHITTEST, 0, pack(x + corner.0, y + corner.1)) == hit;
                Next::End
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_KEYDOWN..=WM_SYSKEYUP => Next::Taken,
            _ => Next::Pass,
        }
    });
    if input::GetCapture() == handle {
        input::ReleaseCapture();
    }
    same && state().windows.contains_key(&handle)
}

/// Ein Klick in den Rahmen
pub unsafe fn press(handle: u64, hit: i64, x: i32, y: i32) {
    if hit == HIT_MENU {
        return menu::track_bar(handle, Some((x, y)), None);
    }
    let Some(which) = HIT_BARS.iter().position(|&bar| bar == hit) else { return };
    let Some((corner, client)) = ({
        let state = state();
        state.on_screen(handle).zip(state.windows.get(&handle).map(|w| (w.client.left - w.outer().left, w.client.top - w.outer().top)))
    }) else { return };
    let offset = (corner.0 - client.0, corner.1 - client.1);
    track(handle, which, handle, 0, (x, y), offset);
}

/// Mit der Maus blättern oder ziehen, bis die Taste losgelassen wird. `target` bekommt die Meldungen.
unsafe fn track(handle: u64, which: usize, target: u64, control: i64, start: (i32, i32), corner: (i32, i32)) {
    let vertical = which == VERTICAL;
    let message = if vertical { WM_VSCROLL } else { WM_HSCROLL };
    let look = || {
        let state = state();
        let area = state.bar_area(handle, which)?;
        Some((area, state.windows.get(&handle)?.bars[which]))
    };
    let along = |(x, y): (i32, i32), area: &Rect| if vertical { y - corner.1 - area.top - 2 } else { x - corner.0 - area.left - 2 };
    let tell = |code: u32, position: i32| {
        send(target, message, u64::from(code) | u64::from(position as u16) << 16, control);
    };
    let change = |work: &dyn Fn(&mut Bar)| {
        let mut state = state();
        let Some(window) = state.windows.get_mut(&handle) else { return };
        work(&mut window.bars[which]);
        if window.framed {
            window.frame_dirty = true;
        } else {
            let size = window.size();
            state.invalidate(handle, &size, true);
        }
    };
    let Some((area, bar)) = look() else { return };
    let length = if vertical { area.height() } else { area.width() } - 4;
    let Some((from, size)) = bar.thumb(length) else { return };
    let at = along(start, &area);
    input::SetCapture(handle);
    let grip = (from..from + size).contains(&at).then_some(at - from);
    let page = |at: i32| {
        let Some((_, bar)) = look() else { return };
        match bar.thumb(length) {
            Some((from, _)) if at < from => tell(PAGE_BACK, 0),
            Some((from, size)) if at >= from + size => tell(PAGE_ON, 0),
            _ => {}
        }
    };
    let mut at = at;
    if grip.is_some() {
        change(&|bar| (bar.dragged, bar.track) = (true, bar.position));
    } else {
        page(at);
        input::SetTimer(handle, REPEAT, 350, 0);
    }
    let mut last = bar.position;
    modal(|message| {
        if input::GetCapture() != handle {
            return Next::End;
        }
        let place = (message.place.x, message.place.y);
        match message.message {
            WM_MOUSEMOVE => {
                at = along(place, &area);
                if let Some(grip) = grip {
                    let now = bar.position_at(at - grip, length);
                    if now != last {
                        last = now;
                        change(&|bar| bar.track = now);
                        tell(TRACKING, now);
                    }
                }
                Next::Taken
            }
            WM_LBUTTONUP => Next::End,
            WM_TIMER if message.first == REPEAT as nt::Word => {
                input::SetTimer(handle, REPEAT, 60, 0);
                page(at);
                Next::Taken
            }
            WM_KEYDOWN..=WM_SYSKEYUP | WM_LBUTTONDOWN => Next::Taken,
            _ => Next::Pass,
        }
    });
    input::KillTimer(handle, REPEAT);
    if input::GetCapture() == handle {
        input::ReleaseCapture();
    }
    if grip.is_some() {
        tell(DROPPED, last);
        change(&|bar| bar.dragged = false);
    }
    tell(ENDED, 0);
}
const REPEAT: u64 = 0xffff_fff0;

/// SCROLLINFO
#[repr(C)]
pub struct Info {
    size: u32,
    mask: u32,
    min: i32,
    max: i32,
    page: u32,
    position: i32,
    track: i32,
}
const RANGE: u32 = 1;
const PAGE: u32 = 2;
const POSITION: u32 = 4;
const KEEP: u32 = 8;
const TRACK: u32 = 0x10;

/// Leiste und ihr Fenster: 0 waagerecht, 1 senkrecht, 2 das Fenster ist selbst eine
fn choose(handle: u64, bar: i32) -> Option<usize> {
    match bar {
        0 | 1 => Some(bar as usize),
        2 => {
            let state = state();
            let window = state.windows.get(&handle).filter(|window| window.class.atom == class::SCROLLBAR)?;
            Some(if window.style & 1 != 0 { VERTICAL } else { HORIZONTAL })
        }
        _ => None,
    }
}
/// Ändert eine Leiste und liefert die neue Stelle.
unsafe fn change(handle: u64, bar: i32, keep: bool, own: bool, work: impl FnOnce(&mut Bar)) -> i32 {
    let Some(which) = choose(handle, bar) else { return 0 };
    let (position, shown, wanted) = {
        let mut state = state();
        let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
        let bar = &mut window.bars[which];
        let before = (bar.min, bar.max, bar.page, bar.position, bar.disabled);
        work(bar);
        bar.max = bar.max.max(bar.min);
        bar.page = bar.page.min((i64::from(bar.max) - i64::from(bar.min) + 1).min(u32::MAX.into()) as u32);
        bar.position = bar.position.clamp(bar.min, bar.last());
        if keep {
            bar.disabled = !bar.needed();
        }
        let after = (bar.min, bar.max, bar.page, bar.position, bar.disabled);
        let (position, needed) = (bar.position, bar.needed());
        let (shown, control) = (window.style & STYLES[which] != 0, bar_is_control(window));
        if before != after {
            if control {
                let size = window.size();
                state.invalidate(handle, &size, false);
            } else {
                window.frame_dirty |= window.framed;
            }
        }
        (position, shown, if control || !own { shown } else { needed || keep })
    };
    if shown != wanted {
        ShowScrollBar(handle, which as i32, wanted.into());
    }
    position
}
fn bar_is_control(window: &Window) -> bool {
    window.class.atom == class::SCROLLBAR
}
#[bridge::export]
pub unsafe extern "system" fn SetScrollInfo(handle: u64, bar: i32, info: *const Info, _redraw: i32) -> i32 {
    let info = &*info;
    change(handle, bar, info.mask & KEEP != 0, info.mask & (RANGE | PAGE) != 0, |bar| {
        if info.mask & RANGE != 0 {
            (bar.min, bar.max) = (info.min, info.max);
        }
        if info.mask & PAGE != 0 {
            bar.page = info.page;
        }
        if info.mask & POSITION != 0 {
            bar.position = info.position;
        }
    })
}
/// Für unsere eigenen Steuerelemente: alles auf einmal
pub unsafe fn set_bar(handle: u64, which: usize, max: i32, page: i32, position: i32, keep: bool) {
    let info = Info { size: 28, mask: RANGE | PAGE | POSITION | if keep { KEEP } else { 0 }, min: 0, max: max.max(0),
        page: page.max(0) as u32, position, track: 0 };
    SetScrollInfo(handle, which as i32, &info, 1);
}
#[bridge::export]
pub unsafe extern "system" fn GetScrollInfo(handle: u64, bar: i32, info: *mut Info) -> i32 {
    let Some(which) = choose(handle, bar) else { return fail(ERROR_INVALID_PARAMETER) };
    let state = state();
    let Some(window) = state.windows.get(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    let (bar, info) = (window.bars[which], &mut *info);
    if info.mask & RANGE != 0 {
        (info.min, info.max) = (bar.min, bar.max);
    }
    if info.mask & PAGE != 0 {
        info.page = bar.page;
    }
    if info.mask & POSITION != 0 {
        info.position = bar.position;
    }
    if info.mask & TRACK != 0 {
        info.track = if bar.dragged { bar.track } else { bar.position };
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetScrollPos(handle: u64, bar: i32, position: i32, _redraw: i32) -> i32 {
    let old = GetScrollPos(handle, bar);
    change(handle, bar, false, false, |bar| bar.position = position);
    old
}
#[bridge::export]
pub extern "system" fn GetScrollPos(handle: u64, bar: i32) -> i32 {
    let which = choose(handle, bar);
    which.and_then(|which| Some(state().windows.get(&handle)?.bars[which].position)).unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn SetScrollRange(handle: u64, bar: i32, min: i32, max: i32, _redraw: i32) -> i32 {
    change(handle, bar, false, true, |bar| (bar.min, bar.max) = (min, max));
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetScrollRange(handle: u64, bar: i32, min: *mut i32, max: *mut i32) -> i32 {
    let which = choose(handle, bar);
    let Some(bar) = which.and_then(|which| Some(state().windows.get(&handle)?.bars[which])) else { return 0 };
    min.write(bar.min);
    max.write(bar.max);
    1
}
#[bridge::export]
pub unsafe extern "system" fn ShowScrollBar(handle: u64, bar: i32, show: i32) -> i32 {
    let styles = match bar {
        0 => WS_HSCROLL,
        1 => WS_VSCROLL,
        3 => WS_HSCROLL | WS_VSCROLL,
        2 => {
            window::ShowWindow(handle, if show != 0 { 8 } else { 0 });
            return 1;
        }
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    {
        let mut state = state();
        let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
        let new = window.style & !styles | if show != 0 { styles } else { 0 };
        if new == window.style {
            return 1;
        }
        window.style = new;
    }
    rearrange(handle);
    1
}
#[bridge::export]
pub unsafe extern "system" fn EnableScrollBar(handle: u64, bar: u32, arrows: u32) -> i32 {
    for which in if bar == 3 { 0..2 } else { bar as i32..bar as i32 + 1 } {
        change(handle, which, false, false, |bar| bar.disabled = arrows == 3);
    }
    1
}

/// Bildlaufleiste als eigenes Steuerelement
#[bridge::callback]
pub unsafe extern "system" fn bar_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let look = || state().windows.get(&handle).map(|w| (w.style & 1 != 0, w.bars[(w.style & 1) as usize], w.parent, w.size(), w.hot));
    let Some((vertical, bar, parent, size, hot)) = look() else { return 0 };
    match message {
        WM_PAINT => {
            let mut paint = paint::Paint::default();
            let dc = paint::BeginPaint(handle, &mut paint);
            paint_bar(dc, &size, &bar, vertical, hot != 0, CANVAS);
            paint::EndPaint(handle, &paint);
        }
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (mut place, corner) = (Point::from(unpack(second)), state().on_screen(handle).unwrap_or((0, 0)));
            input::ClientToScreen(handle, &mut place);
            track(handle, vertical.into(), parent, handle as i64, place.into(), corner);
        }
        WM_GETDLGCODE => return 1,
        WM_KEYDOWN => {
            let code = match first {
                0x25 | 0x26 => LINE_BACK,
                0x27 | 0x28 => 1,
                0x21 => PAGE_BACK,
                0x22 => PAGE_ON,
                0x24 => 6,
                0x23 => 7,
                _ => return 0,
            };
            for code in [code, ENDED] {
                send(parent, if vertical { WM_VSCROLL } else { WM_HSCROLL }, code.into(), handle as i64);
            }
        }
        // SBM_SETPOS, GETPOS, SETRANGE, GETRANGE, ENABLE_ARROWS, SETSCROLLINFO, GETSCROLLINFO
        0xe0 => return SetScrollPos(handle, 2, first as i32, 1).into(),
        0xe1 => return bar.position.into(),
        0xe2 | 0xe6 => {
            SetScrollRange(handle, 2, first as i32, second as i32, 1);
            return bar.position.into();
        }
        0xe3 => {
            (first as *mut i32).write(bar.min);
            (second as *mut i32).write(bar.max);
        }
        0xe4 => return EnableScrollBar(handle, 2, first as u32).into(),
        0xe9 => return SetScrollInfo(handle, 2, second as *const Info, 1).into(),
        0xea => return GetScrollInfo(handle, 2, second as *mut Info).into(),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
