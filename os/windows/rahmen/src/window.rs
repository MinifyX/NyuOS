// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster selbst. Das Programm zeichnet alles, auch Titelleiste und Knöpfe, und bekommt Maus und Tasten in echten Punkten.
use crate::{is_dark, tint, Host};
use alloc::{boxed::Box, string::String, vec::Vec};
use base::text::slice;
use client::kernel32::*;
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use grafik::{Point, Rect, Scale, Surface, TextCache};
use gui::{high, low, wide, *};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
    fn IsZoomed(window: u64) -> i32;
    fn IsIconic(window: u64) -> i32;
    fn MonitorFromPoint(point: Point, otherwise: u32) -> u64;
    fn MonitorFromWindow(window: u64, otherwise: u32) -> u64;
    fn GetMonitorInfoW(monitor: u64, info: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn SetDIBitsToDevice(dc: u64, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, start: u32, lines: u32, bits: *const u32,
        info: *const [u32; 10], usage: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn DragAcceptFiles(window: u64, accept: i32);
    fn DragQueryFileW(drop: u64, index: u32, target: *mut u16, size: u32) -> u32;
    fn DragFinish(drop: u64);
}
const TICK: u64 = 1;
/// So viele Fenster sind offen, von denen jedes das Programm am Laufen hält.
static MAIN: AtomicU32 = AtomicU32::new(0);
/// Breite des Rands zum Ziehen unter Windows. Unter NyuOS macht das der Schreibtisch.
const EDGE: i32 = 7;

/// Was an einer Stelle liegt
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Inside,
    /// Zum Verschieben
    Title,
    Minimize,
    Maximize,
    Close,
}
/// Wie das Fenster gerade aussehen soll
#[derive(Clone, Copy)]
pub struct Look {
    pub scale: Scale,
    pub dark: bool,
    pub tint: Option<u32>,
    pub front: bool,
    pub maximized: bool,
}
/// Größe, die sich mit dem Inhalt ändert
#[derive(Clone, Copy, PartialEq)]
pub struct Shape {
    pub size: (i32, i32),
    pub least: (i32, i32),
    /// Bleibt vor allen anderen Fenstern.
    pub above: bool,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Pointer {
    Arrow,
    Text,
    Hand,
}
/// Tasten, die gerade mit gedrückt sind
#[derive(Clone, Copy, Default)]
pub struct Held {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}
/// Ein Programm in diesem Rahmen. Stellen sind echte Punkte ab der linken oberen Ecke, nach jedem Ereignis wird neu gezeichnet.
pub trait Program {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache);
    fn part(&self, x: i32, y: i32) -> Part;
    /// Auf welchen Knopf des Rahmens gezeigt wird
    fn point_at(&mut self, part: Option<Part>);
    fn press(&mut self, x: i32, y: i32, held: Held);
    fn release(&mut self, x: i32, y: i32);
    /// `false`, wenn sich dadurch nichts ändert
    fn hover(&mut self, x: i32, y: i32) -> bool;
    fn leave(&mut self);
    fn wheel(&mut self, delta: i32, x: i32, y: i32, held: Held);
    /// `false`, wenn die Taste hier nichts bedeutet
    fn key(&mut self, code: u32, held: Held) -> bool;
    fn letter(&mut self, c: char);
    /// Erledigt, was sich angesammelt hat. Läuft nach jedem Ereignis und darf eigene Fenster zeigen.
    fn work(&mut self, window: u64);
    fn context(&mut self, _x: i32, _y: i32) {}
    fn middle(&mut self, _x: i32, _y: i32) {}
    fn pointer(&self, _x: i32, _y: i32) -> Pointer {
        Pointer::Arrow
    }
    /// Zeit in Millisekunden, vor jedem Ereignis
    fn set_time(&mut self, _now: u64) {}
    /// In so vielen Millisekunden gibt es wieder etwas zu tun.
    fn next(&self) -> u32 {
        1000
    }
    /// Nach jedem Ereignis gefragt. Ändert sich die Größe, wächst das Fenster um den Unterschied.
    fn shape(&self) -> Option<Shape> {
        None
    }
    /// Soll es den ganzen Bildschirm füllen, auch über der Leiste? Nach jedem Ereignis gefragt
    fn whole(&self) -> bool {
        false
    }
    /// Das Fenster kommt nach vorn.
    fn front(&mut self) {}
    /// Darf das Fenster zugehen? Sonst fragt das Programm erst.
    fn close(&mut self, _window: u64) -> bool {
        true
    }
    /// Was hinter dem Namen des Programms steht, auch wenn es noch einmal gestartet wird
    fn start(&mut self, _line: &str) {}
    fn dropped(&mut self, _paths: Vec<String>) {}
}
pub struct Setup {
    pub class: &'static str,
    pub name: &'static str,
    pub size: (i32, i32),
    pub least: (i32, i32),
    /// Nimmt Dateien an, die man hineinzieht.
    pub drops: bool,
    /// Rückt vor dem Verschicken an ein schon offenes Fenster zurecht, was hinter dem Namen steht.
    pub prepare: fn(String) -> String,
}
struct Frame {
    program: Box<dyn Program>,
    host: Host,
    shape: Shape,
    cache: TextCache,
    surface: Surface,
    pixels: Vec<u32>,
    front: bool,
    /// Meldet Windows, wenn die Maus das Fenster verlässt.
    tracking: bool,
    /// Erste Hälfte eines Zeichens, das zwei Nachrichten braucht
    half: Option<u16>,
    /// Mit dem letzten dieser Fenster endet das Programm.
    last: bool,
    /// Füllt den ganzen Bildschirm. Wo es vorher stand, sein Stil und ob es groß war
    before: Option<(Rect, i64, bool)>,
    /// Es arbeitet schon, etwa in einem Fenster zum Öffnen. Dann fängt es nicht noch einmal an.
    busy: bool,
}
unsafe fn frame<'a>(window: u64) -> Option<&'a mut Frame> {
    (GetWindowLongPtrW(window, -21) as *mut Frame).as_mut()
}
unsafe fn held() -> Held {
    let [shift, ctrl, alt] = [0x10, 0x11, 0x12].map(|key| GetKeyState(key) < 0);
    Held { ctrl, shift, alt }
}
unsafe fn work(window: u64) {
    if let Some(frame) = frame(window).filter(|frame| !frame.busy) {
        frame.busy = true;
        frame.program.work(window);
        frame.busy = false;
        frame.fit(window);
        frame.cover(window);
    }
}
impl Frame {
    unsafe fn fit(&mut self, window: u64) {
        let Some(new) = self.program.shape().filter(|new| *new != self.shape) else { return };
        let old = core::mem::replace(&mut self.shape, new);
        // HWND_TOPMOST oder HWND_NOTOPMOST, SWP_NOACTIVATE
        let (order, mut flags) = (if new.above { -1i64 } else { -2 } as u64, 0x10);
        let mut place = Rect::default();
        GetWindowRect(window, &mut place);
        if new.size == old.size || IsZoomed(window) != 0 || IsIconic(window) != 0 {
            flags |= 3;
        } else {
            let percent = self.host.window_percent();
            let mut info = [40u32, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            GetMonitorInfoW(MonitorFromWindow(window, 2), info.as_mut_ptr());
            let area = Rect::new(info[5] as i32, info[6] as i32, info[7] as i32, info[8] as i32);
            let side = |now: i32, new: i32, old: i32, least: i32, most: i32| (now + (new - old) * percent / 100).max(least * percent / 100).min(most);
            let (width, height) = (side(place.width(), new.size.0, old.size.0, new.least.0, area.width()), side(place.height(), new.size.1, old.size.1, new.least.1, area.height()));
            // Es bleibt oben links stehen, außer es ragte dann aus dem Bild.
            let (x, y) = (place.left.min(area.right - width).max(area.left), place.top.min(area.bottom - height).max(area.top));
            place = Rect::sized(x, y, width, height);
        }
        SetWindowPos(window, order, place.left, place.top, place.width(), place.height(), flags);
    }
    unsafe fn cover(&mut self, window: u64) {
        let wanted = self.program.whole();
        if wanted == self.before.is_some() || IsIconic(window) != 0 {
            return;
        }
        // GWL_STYLE
        if wanted {
            let (mut place, zoomed) = (Rect::default(), IsZoomed(window) != 0);
            if zoomed {
                // SW_RESTORE, sonst rückt das System die Fläche zurecht.
                ShowWindow(window, 9);
            }
            GetWindowRect(window, &mut place);
            let style = GetWindowLongPtrW(window, -16);
            self.before = Some((place, style, zoomed));
            let mut info = [40u32, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            GetMonitorInfoW(MonitorFromWindow(window, 2), info.as_mut_ptr());
            let all = Rect::new(info[1] as i32, info[2] as i32, info[3] as i32, info[4] as i32);
            // WS_OVERLAPPEDWINDOW gegen WS_POPUP, dann HWND_TOP und SWP_FRAMECHANGED
            SetWindowLongPtrW(window, -16, style & !0xcf_0000 | 0x8000_0000);
            SetWindowPos(window, 0, all.left, all.top, all.width(), all.height(), 0x20);
        } else if let Some((place, style, zoomed)) = self.before.take() {
            SetWindowLongPtrW(window, -16, style);
            SetWindowPos(window, 0, place.left, place.top, place.width(), place.height(), 0x20);
            if zoomed {
                ShowWindow(window, 3);
            }
        }
    }
    /// Stelle im Fenster in echte Punkte
    unsafe fn point(&self, window: u64, x: i32, y: i32) -> (i32, i32) {
        let (client, real) = (size(window), self.surface.bounds());
        (x * real.right.max(1) / client.right.max(1), y * real.bottom.max(1) / client.bottom.max(1))
    }
    unsafe fn paint(&mut self, window: u64) {
        let mut paint = Paint::default();
        let dc = BeginPaint(window, &mut paint);
        let client = size(window);
        let percent = self.host.percent(dc);
        let look = Look { scale: Scale::small(percent * self.host.window_percent() / 100), dark: is_dark(), tint: tint(), front: self.front, maximized: IsZoomed(window) != 0 };
        let (width, height) = (client.right * percent / 100, client.bottom * percent / 100);
        if self.surface.bounds() != Rect::new(0, 0, width, height) {
            self.surface = Surface::new(width, height, 0xffffff).unwrap_or_default();
        }
        if width > 0 && height > 0 && !self.surface.bounds().is_empty() {
            self.surface.set_scale(look.scale);
            self.program.draw(&look, &mut self.surface, &mut self.cache);
            self.pixels.clear();
            (0..height).for_each(|y| self.pixels.extend(self.surface.read(y).iter().map(|pixel| pixel | 0xff00_0000)));
            if !self.host.draw(dc, &client, &self.pixels, width, height) {
                // BITMAPINFOHEADER, die Höhe negativ: von oben nach unten
                let info = [40, width as u32, -height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
                SetDIBitsToDevice(dc, 0, 0, width as u32, height as u32, 0, 0, 0, height as u32, self.pixels.as_ptr(), &info, 0);
            }
        }
        EndPaint(window, &paint);
        self.wait(window);
    }
    unsafe fn wait(&self, window: u64) {
        // Klein in der Taskleiste gibt es nichts zu zeichnen.
        SetTimer(window, TICK, if IsIconic(window) != 0 { 500 } else { self.program.next().max(10) }, 0);
    }
}
/// Was von der Fläche Titelleiste ist und was ein Knopf. Den Rest macht das System wie bei jedem Fenster.
unsafe fn border(window: u64, x: i32, y: i32) -> i64 {
    let mut point = Point { x, y };
    ScreenToClient(window, &mut point);
    let (client, Some(frame)) = (size(window), frame(window)) else { return 1 };
    if frame.before.is_some() {
        return 1;
    }
    if !frame.host.is_nyu() && IsZoomed(window) == 0 {
        let across = if point.x < EDGE { 1 } else if point.x >= client.right - EDGE { 2 } else { 0 };
        let code = match (point.y < EDGE, point.y >= client.bottom - EDGE, across) {
            (true, _, across) => 12 + across,
            (_, true, across) => 15 + across,
            (_, _, 0) => 0,
            (_, _, across) => 9 + across,
        };
        if code != 0 {
            return code;
        }
    }
    let (x, y) = frame.point(window, point.x, point.y);
    match frame.program.part(x, y) {
        Part::Inside => 1,
        Part::Title => 2,
        Part::Minimize => 8,
        Part::Maximize => 9,
        Part::Close => 20,
    }
}

#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(frame) = frame(window) else {
        return match message {
            0x83 if first != 0 => 0,
            _ => DefWindowProcW(window, message, first, second),
        };
    };
    let program = &mut frame.program;
    program.set_time(GetTickCount64() as u64);
    match message {
        // WM_DESTROY
        2 => {
            if frame.last && MAIN.fetch_sub(1, Relaxed) == 1 {
                PostQuitMessage(0);
            }
            return 0;
        }
        // WM_NCDESTROY: Danach kommt für dieses Fenster nichts mehr.
        0x82 => {
            drop(Box::from_raw(SetWindowLongPtrW(window, -21, 0) as *mut Frame));
            return DefWindowProcW(window, message, first, second);
        }
        // WM_SIZE, 1 = verkleinert
        5 => {
            frame.wait(window);
            if first == 1 {
                return 0;
            }
        }
        // WM_ACTIVATE
        6 => {
            frame.front = first & 0xffff != 0;
            if frame.front {
                program.front();
                work(window);
            }
            InvalidateRect(window, null(), 0);
            return DefWindowProcW(window, message, first, second);
        }
        // WM_PAINT und WM_ERASEBKGND
        0xf => {
            frame.paint(window);
            return 0;
        }
        0x14 => return 1,
        // WM_CLOSE
        0x10 => if program.close(window) {
            DestroyWindow(window);
            return 0;
        },
        // WM_QUERYENDSESSION: Aufgehalten wird niemand, aber gesichert wird noch.
        0x11 => {
            program.close(window);
            return 1;
        }
        // WM_SETTINGCHANGE und WM_TIMECHANGE: gezeichnet wird unten.
        0x1a | 0x1e => {}
        // WM_SETCURSOR, 1 = im Inhalt
        0x20 if low(second) == 1 => {
            let mut at = Point { x: 0, y: 0 };
            GetCursorPos(&mut at);
            ScreenToClient(window, &mut at);
            let (x, y) = frame.point(window, at.x, at.y);
            let shape = match frame.program.pointer(x, y) { Pointer::Arrow => 32512, Pointer::Text => 32513, Pointer::Hand => 32649 };
            SetCursor(LoadCursorW(0, shape as *const u16));
            return 1;
        }
        // WM_GETMINMAXINFO
        0x24 => {
            let smallest = (second as *mut i32).add(6);
            let percent = frame.host.window_percent();
            smallest.write(frame.shape.least.0 * percent / 100);
            smallest.add(1).write(frame.shape.least.1 * percent / 100);
            return 0;
        }
        // WM_COPYDATA: Noch einmal gestartet
        0x4a => {
            let data = second as *const u64;
            let (length, from) = ((data.add(1).read() as u32) as usize, data.add(2).read() as *const u8);
            if length > 1 << 16 || from.is_null() {
                return 0;
            }
            program.start(&String::from_utf8_lossy(core::slice::from_raw_parts(from, length)));
            // Der andere wartet so lange, darum arbeitet es erst danach weiter.
            SetTimer(window, TICK, 10, 0);
            return 1;
        }
        // WM_DROPFILES
        0x233 => {
            let count = DragQueryFileW(first, u32::MAX, null_mut(), 0);
            let paths = (0..count).map(|at| {
                let mut name = alloc::vec![0u16; DragQueryFileW(first, at, null_mut(), 0) as usize + 1];
                let length = DragQueryFileW(first, at, name.as_mut_ptr(), name.len() as u32) as usize;
                String::from_utf16_lossy(&name[..length.min(name.len())])
            }).collect();
            DragFinish(first);
            program.dropped(paths);
            SetForegroundWindow(window);
        }
        // WM_NCCALCSIZE: Der Inhalt reicht über die Titelleiste.
        0x83 => {
            if first != 0 && !frame.host.is_nyu() && IsZoomed(window) != 0 {
                // Windows schiebt den Rand großer Fenster aus dem Bild.
                let (area, rim) = (&mut *(second as *mut Rect), GetSystemMetrics(32) + GetSystemMetrics(92));
                *area = area.grown(-rim);
            }
            return 0;
        }
        0x84 => return border(window, low(second), high(second)),
        // WM_NCMOUSEMOVE, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCLBUTTONDBLCLK
        0xa0..=0xa3 => {
            program.point_at([(8, Part::Minimize), (9, Part::Maximize), (20, Part::Close)].into_iter().find(|one| one.0 == first).map(|one| one.1));
            TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 0x12, window, time: 0 });
            InvalidateRect(window, null(), 0);
            if !frame.host.is_nyu() && matches!(first, 8 | 9 | 20) && message != 0xa0 {
                // Windows malte sonst seine eigenen Knöpfe darüber. SC_MINIMIZE, SC_MAXIMIZE oder SC_RESTORE, SC_CLOSE
                if message == 0xa2 {
                    let what = match first {
                        8 => 0xf020,
                        9 if IsZoomed(window) != 0 => 0xf120,
                        9 => 0xf030,
                        _ => 0xf060,
                    };
                    PostMessageW(window, 0x112, what, 0);
                }
                return 0;
            }
            return DefWindowProcW(window, message, first, second);
        }
        // WM_NCMOUSELEAVE und WM_MOUSELEAVE
        0x2a2 | 0x2a3 => {
            if message == 0x2a3 {
                frame.tracking = false;
            }
            frame.program.leave();
        }
        // WM_KEYDOWN und WM_SYSKEYDOWN
        0x100 | 0x104 => if !program.key(first as u32, held()) {
            return DefWindowProcW(window, message, first, second);
        },
        // WM_CHAR. Mit Strg kommen nur Steuerzeichen, mit AltGr richtige.
        0x102 => {
            let unit = first as u16;
            let letter = match (frame.half.take(), unit) {
                (_, 0xd800..=0xdbff) => {
                    frame.half = Some(unit);
                    None
                }
                (Some(front), 0xdc00..=0xdfff) => char::decode_utf16([front, unit]).next().and_then(Result::ok),
                _ => char::from_u32(unit.into()),
            };
            match letter.filter(|c| !c.is_control()) {
                Some(c) => program.letter(c),
                None => return 0,
            }
        }
        // WM_SYSCHAR: Sonst piept es bei jeder Taste mit Alt. Alt+Leertaste öffnet das Menü des Fensters.
        0x106 if first != 0x20 => return 0,
        // WM_TIMER
        0x113 => if IsIconic(window) != 0 {
            work(window);
            return 0;
        },
        // WM_MOUSEMOVE
        0x200 => {
            if !core::mem::replace(&mut frame.tracking, true) {
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
            }
            let (x, y) = frame.point(window, low(second), high(second));
            if !frame.program.hover(x, y) {
                return 0;
            }
        }
        // WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK
        0x201 | 0x203 => {
            if GetWindowLongPtrW(window, -16) & 0x4000_0000 != 0 {
                // Ein Teil eines Fensters bekommt die Tasten nicht von selbst.
                SetFocus(window);
            }
            SetCapture(window);
            let (x, y) = frame.point(window, low(second), high(second));
            frame.program.press(x, y, held());
        }
        0x202 => {
            ReleaseCapture();
            let (x, y) = frame.point(window, low(second), high(second));
            frame.program.release(x, y);
            frame.program.hover(x, y);
        }
        // WM_RBUTTONUP und WM_MBUTTONUP
        0x205 | 0x208 => {
            let (x, y) = frame.point(window, low(second), high(second));
            if message == 0x205 { frame.program.context(x, y) } else { frame.program.middle(x, y) }
        }
        // WM_MOUSEWHEEL, die Stelle gilt für den Bildschirm
        0x20a => {
            let mut at = Point { x: low(second), y: high(second) };
            ScreenToClient(window, &mut at);
            let (x, y) = frame.point(window, at.x, at.y);
            frame.program.wheel(high(first as i64), x, y, held());
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    work(window);
    InvalidateRect(window, null(), 0);
    0
}
/// Was hinter dem Namen des Programms steht
pub unsafe fn rest_of_line() -> String {
    let line = String::from_utf16_lossy(slice(GetCommandLineW()));
    match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |parts| parts.1).trim().into(),
        None => line.split_once(' ').map_or("", |parts| parts.1).trim().into(),
    }
}
/// Gibt den Auftrag an ein Fenster weiter, das schon offen ist. `false`: Es gibt keines.
pub unsafe fn pass_on(class: &str, line: &str) -> bool {
    let other = FindWindowW(wide(class).as_ptr(), null());
    if other != 0 {
        let data = [0u64, line.len() as u64, line.as_ptr() as u64];
        SendMessageW(other, 0x4a, 0, &raw const data as i64);
    }
    other != 0
}
/// Holt ein Fenster nach vorn, auch aus der Leiste.
pub unsafe fn raise(window: u64) {
    ShowWindow(window, if IsIconic(window) != 0 { 9 } else { 5 });
    SetForegroundWindow(window);
}
/// Wo ein weiteres Fenster aufgeht, das man aus diesem herausgezogen hat: so groß wie dieses und mit der Titelleiste am Zeiger
pub unsafe fn at_pointer(window: u64, setup: &Setup, host: Host) -> Rect {
    let (mut at, mut old) = (Point { x: 0, y: 0 }, Rect::default());
    GetCursorPos(&mut at);
    GetWindowRect(window, &mut old);
    let percent = host.window_percent();
    let size = if IsZoomed(window) != 0 || IsIconic(window) != 0 { (setup.size.0 * percent / 100, setup.size.1 * percent / 100) } else { (old.width(), old.height()) };
    let mut info = [40u32, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    GetMonitorInfoW(MonitorFromPoint(at, 2), info.as_mut_ptr());
    let area = Rect::new(info[5] as i32, info[6] as i32, info[7] as i32, info[8] as i32);
    let (width, height) = (size.0.min(area.width()), size.1.min(area.height()));
    let (x, y) = (at.x - 110 * percent / 100, at.y - 22 * percent / 100);
    Rect::sized(x.min(area.right - width).max(area.left), y.min(area.bottom - height).max(area.top), width, height)
}
/// Wie ein Fenster aufgeht
pub enum Style {
    /// Mit Rand und Knöpfen, in der Mitte. Mit `true` endet mit ihm das Programm.
    Usual(bool),
    /// Ein weiteres Fenster wie `Usual(true)`, genau hier
    Next(Rect),
    /// Ohne alles, vor allen anderen und genau hier
    Bare(Rect),
    /// Ein kleines Feld mit runden Ecken vor allen anderen, genau hier. Mit ihm endet das Programm.
    Card(Rect),
    /// Mit Rand, aber ohne eigenen Platz in der Leiste, über diesem Fenster und genau hier
    Over(u64, Rect),
    /// Ein Teil dieses Fensters, noch nicht zu sehen
    Inside(u64, Rect),
}
/// Öffnet ein Fenster, 0 = es ging nicht.
pub unsafe fn open(setup: &Setup, host: Host, style: Style, mut program: Box<dyn Program>, line: &str) -> u64 {
    let (class, name) = (wide(setup.class), wide(setup.name));
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    // CS_DBLCLKS fehlt mit Absicht: Doppelte Klicks zählt das Programm selbst. Die Klasse darf es schon geben.
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let owner = if let Style::Over(owner, _) | Style::Inside(owner, _) = style { owner } else { 0 };
    let is_part = matches!(style, Style::Inside(..));
    let (place, kind, last) = match style {
        Style::Usual(last) => {
            let mut area = Rect::default();
            SystemParametersInfoW(0x30, 0, &mut area, 0);
            let percent = host.window_percent();
            let (width, height) = ((setup.size.0 * percent / 100).min(area.width() - 24), (setup.size.1 * percent / 100).min(area.height() - 24));
            // WS_OVERLAPPEDWINDOW
            (Rect::sized(area.left + (area.width() - width) / 2, area.top + (area.height() - height) / 2, width, height), (0, 0xcf_0000), last)
        }
        Style::Next(place) => (place, (0, 0xcf_0000), true),
        // WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_POPUP
        Style::Bare(place) => (place, (0x88, 0x8000_0000), false),
        // WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_CAPTION: Damit hat es Ecken und Schatten wie jedes Fenster.
        Style::Card(place) => (place, (0x88, 0xc0_0000), true),
        // WS_EX_TOOLWINDOW, WS_CAPTION mit WS_SYSMENU und WS_THICKFRAME
        Style::Over(_, place) => (place, (0x80, 0xcc_0000), false),
        // WS_CHILD, WS_CLIPSIBLINGS
        Style::Inside(_, place) => (place, (0, 0x4400_0000), false),
    };
    let window = CreateWindowExW(kind.0, class.as_ptr(), name.as_ptr(), kind.1, place.left, place.top, place.width(), place.height(), owner, 0, module, 0);
    if window == 0 {
        return 0;
    }
    if last {
        MAIN.fetch_add(1, Relaxed);
    }
    program.set_time(GetTickCount64() as u64);
    program.start(line);
    let frame = Frame { program, host, shape: Shape { size: setup.size, least: setup.least, above: matches!(style, Style::Card(_)) }, cache: TextCache::new(), surface: Surface::default(), pixels: Vec::new(), front: true, tracking: false, half: None, last, before: None, busy: false };
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(frame)) as i64);
    if setup.drops {
        DragAcceptFiles(window, 1);
    }
    work(window);
    if is_part {
        return window;
    }
    // SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_FRAMECHANGED: Erst jetzt gilt der eigene Rand.
    SetWindowPos(window, 0, 0, 0, 0, 0, 0x27);
    ShowWindow(window, 5);
    SetForegroundWindow(window);
    window
}
/// Verteilt Nachrichten, bis das Programm endet. Nach jeder kommt `each` dran.
pub unsafe fn pump(mut each: impl FnMut()) {
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
        each();
    }
}
/// Öffnet das Fenster und läuft, bis es zugeht. Ist schon eines offen, bekommt das den Auftrag.
pub unsafe fn run(setup: Setup, make: impl FnOnce() -> Box<dyn Program>) -> u32 {
    run_with(setup, |_| make(), || {})
}
/// Dasselbe mit `after` hinter jeder Nachricht, für alles neben dem Fenster
pub unsafe fn run_with(setup: Setup, make: impl FnOnce(Host) -> Box<dyn Program>, after: impl FnMut()) -> u32 {
    client::glyphs::start();
    let line = (setup.prepare)(rest_of_line());
    let other = FindWindowW(wide(setup.class).as_ptr(), null());
    if other != 0 {
        raise(other);
        pass_on(setup.class, &line);
        return 0;
    }
    let host = Host::new();
    if open(&setup, host, Style::Usual(true), make(host), &line) == 0 {
        MessageBoxW(0, wide("Das Fenster ließ sich nicht öffnen.").as_ptr(), wide(setup.name).as_ptr(), 0x30);
        return 1;
    }
    pump(after);
    0
}
