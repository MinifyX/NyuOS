// SPDX-License-Identifier: GPL-2.0-or-later
//! Vom Koordinatensystem des Programms zu den Punkten des Bilds: Abbildungsmodus, Fenster und Bild (Window und Viewport),
//! eigene Umrechnung (World Transform) und Leserichtung.
use crate::{dc::{screen, EVERYWHERE}, *};
use grafik::Point;

/// Abgerundet. In den DLLs gibt es keine Mathematik der CRT.
pub fn floor(value: f64) -> i32 {
    let near = value as i32;
    near.saturating_sub(i32::from(f64::from(near) > value))
}
pub fn round(value: f64) -> i32 {
    floor(value + 0.5)
}
pub fn sqrt(value: f64) -> f64 {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;
    unsafe { _mm_cvtsd_f64(_mm_sqrt_sd(_mm_setzero_pd(), _mm_set_sd(value))) }
}
pub fn abs(value: f64) -> f64 {
    if value < 0.0 { -value } else { value }
}

pub type Spot = (f64, f64);
/// Wie XFORM: x' = a·x + c·y + dx, y' = b·x + d·y + dy
#[derive(Clone, Copy, PartialEq)]
pub struct Change(pub [f64; 6]);
impl Change {
    pub const NONE: Change = Change([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn of(&self, (x, y): Spot) -> Spot {
        let [a, b, c, d, dx, dy] = self.0;
        (a * x + c * y + dx, b * x + d * y + dy)
    }
    /// Erst diese, dann `next`
    pub fn then(&self, next: &Change) -> Change {
        let ([a, b, c, d, x, y], n) = (self.0, next.0);
        let (dx, dy) = next.of((x, y));
        Change([a * n[0] + b * n[2], a * n[1] + b * n[3], c * n[0] + d * n[2], c * n[1] + d * n[3], dx, dy])
    }
    fn size(&self) -> f64 {
        self.0[0] * self.0[3] - self.0[1] * self.0[2]
    }
    pub fn back(&self) -> Option<Change> {
        let ([a, b, c, d, x, y], size) = (self.0, self.size());
        (size != 0.0).then(|| Change([d / size, -b / size, -c / size, a / size, (c * y - d * x) / size, (b * x - a * y) / size]))
    }
    /// Bleiben waagerechte Linien waagerecht?
    pub fn is_straight(&self) -> bool {
        self.0[1] == 0.0 && self.0[2] == 0.0
    }
    fn given(self) -> [f32; 6] {
        self.0.map(|value| value as f32)
    }
}

/// GM_ADVANCED, MM_TEXT, MM_ISOTROPIC, MM_ANISOTROPIC, LAYOUT_RTL
const ADVANCED: i32 = 2;
const TEXT: i32 = 1;
const ISOTROPIC: i32 = 7;
const FREE: i32 = 8;
const MIRRORED: u32 = 1;

#[derive(Clone)]
pub struct Space {
    mode: i32,
    window: (i32, i32),
    window_size: (i32, i32),
    view: (i32, i32),
    view_size: (i32, i32),
    graphics: i32,
    world: Change,
    layout: u32,
    /// So breit ist das Bild, wenn es von rechts nach links zählt.
    width: i32,
    /// `SetVirtualResolution`: Punkte, dann mm
    resolution: [i32; 4],
    /// Beim Abspielen eines Bilds: von seinen Punkten zu denen hier
    pub base: Option<Change>,
    /// Alles davon in einem
    change: Change,
}
/// Bildschirm in Punkten und in mm bei 96 Punkten je Zoll
pub fn resolution() -> [i32; 4] {
    let [width, height] = [screen()[0] as i32, screen()[1] as i32];
    [width, height, share(width, 254, 960), share(height, 254, 960)]
}
/// `value` · `by` / `of`, gerundet
pub fn share(value: i32, by: i32, of: i32) -> i32 {
    round(f64::from(value) * f64::from(by) / f64::from(of))
}
impl Space {
    pub fn new() -> Self {
        Space { mode: TEXT, window: (0, 0), window_size: (1, 1), view: (0, 0), view_size: (1, 1), graphics: 1, world: Change::NONE, layout: 0,
            width: 0, resolution: [0; 4], base: None, change: Change::NONE }
    }
    /// Für ein Bild, das auf einem Gerät mit diesen Punkten und mm entstand. Rechts und unten steht in den Sätzen schon der letzte Punkt.
    pub fn played(base: Change, screen: [i32; 4]) -> Self {
        let resolution = if screen.iter().all(|&value| value > 0) { screen } else { [0; 4] };
        Space { graphics: ADVANCED, base: Some(base), resolution, change: base, ..Self::new() }
    }
    /// Zählen die Ecken rechts und unten mit?
    pub fn is_advanced(&self) -> bool {
        self.graphics == ADVANCED
    }
    pub fn is_mirrored(&self) -> bool {
        self.layout & MIRRORED != 0
    }
    /// Bereiche in Punkten liegen gespiegelt, wenn die Zeichenfläche von rechts nach links zählt.
    pub fn flipped(&self, region: Vec<Rect>) -> Vec<Rect> {
        if !self.is_mirrored() {
            return region;
        }
        region::united(&region.into_iter().map(|r| Rect { left: self.width - r.right, right: self.width - r.left, ..r }).collect::<Vec<_>>())
    }
    /// Von rechts nach links zählt bei Flächen der andere Rand mit.
    pub fn beyond(&self) -> i32 {
        i32::from(self.is_mirrored())
    }
    pub fn change(&self) -> &Change {
        &self.change
    }
    fn page(&self) -> Change {
        let part = |window: i32, window_size: i32, view: i32, view_size: i32| {
            let by = f64::from(view_size) / f64::from(window_size);
            (by, f64::from(view) - f64::from(window) * by)
        };
        let (a, x) = part(self.window.0, self.window_size.0, self.view.0, self.view_size.0);
        let (d, y) = part(self.window.1, self.window_size.1, self.view.1, self.view_size.1);
        Change([a, 0.0, 0.0, d, x, y])
    }
    fn update(&mut self) {
        let page = self.page();
        let mirror = if self.layout & MIRRORED != 0 { Change([-1.0, 0.0, 0.0, 1.0, f64::from(self.width) - 1.0, 0.0]) } else { Change::NONE };
        self.change = self.world.then(&page).then(&mirror);
        if let Some(base) = &self.base {
            self.change = self.change.then(base);
        }
    }
    pub fn to(&self, x: i32, y: i32) -> Spot {
        self.change.of((x.into(), y.into()))
    }
    /// Zurück zu den Koordinaten des Programms. Die Verschiebung rundet Windows für sich.
    pub fn back(&self, (x, y): Spot) -> (i32, i32) {
        let Some(Change([a, b, c, d, dx, dy])) = self.change.back() else { return (0, 0) };
        let near = |value: f64| if value < 0.0 { -round(-value) } else { round(value) };
        (near(a * x + c * y).saturating_add(round(dx)), near(b * x + d * y).saturating_add(round(dy)))
    }
    /// Ein Drucker mit so vielen Punkten und mm
    pub fn set_device(&mut self, resolution: [i32; 4]) {
        self.resolution = resolution;
    }
    fn screen(&self) -> [i32; 4] {
        if self.resolution[0] == 0 { resolution() } else { self.resolution }
    }
    fn set_mode(&mut self, mode: i32) -> bool {
        let [width, height, across, down] = self.screen();
        let inches = |more: i32| (share(across, more * 10, 254), share(down, more * 10, 254));
        let window = match mode {
            TEXT => (1, 1),
            2 | ISOTROPIC => (across * 10, down * 10),
            3 => (across * 100, down * 100),
            4 => inches(100),
            5 => inches(1000),
            6 => inches(1440),
            FREE => self.window_size,
            _ => return false,
        };
        // Von rechts nach links heißt jeder Modus MM_ANISOTROPIC, nur die Größen wechseln.
        (self.mode, self.window_size) = (if self.is_mirrored() { FREE } else { mode }, window);
        match mode {
            TEXT => self.view_size = (1, 1),
            FREE => {}
            _ => self.view_size = (width, -height),
        }
        self.settle();
        true
    }
    /// Bei MM_ISOTROPIC ist eine Einheit in beide Richtungen gleich lang, die längere Seite des Bilds gibt nach.
    fn settle(&mut self) {
        if self.mode == ISOTROPIC {
            let [width, height, across, down] = self.screen().map(f64::from);
            let x = abs(f64::from(self.view_size.0) * across / (width * f64::from(self.window_size.0)));
            let y = abs(f64::from(self.view_size.1) * down / (height * f64::from(self.window_size.1)));
            let less = |size: i32, by: f64| match round(abs(f64::from(size)) * by).max(1) {
                new if size < 0 => -new,
                new => new,
            };
            if x > y {
                self.view_size.0 = less(self.view_size.0, y / x);
            } else if y > x {
                self.view_size.1 = less(self.view_size.1, x / y);
            }
        }
        self.update();
    }
    fn is_free(&self) -> bool {
        matches!(self.mode, ISOTROPIC | FREE)
    }
}

/// Von den Einheiten eines festen Abbildungsmodus zu Punkten und wieder zurück
pub fn unit(mode: i32) -> Option<Change> {
    let mut space = Space::new();
    if space.set_mode(mode) { space.change.back() } else { None }
}
/// Diese Funktionen liefern alle 0, wenn es den DC nicht gibt.
fn with(dc: u64, work: impl FnOnce(&mut Space, i32) -> i32) -> i32 {
    let mut gdi = gdi();
    let Some((bitmap, origin, shown)) = gdi.dc(dc).map(|dc| (dc.bitmap, dc.origin.0, dc.visible.as_deref().map(region::bounds))) else { return 0 };
    let width = match shown {
        Some(area) => area.right - origin,
        None => gdi.bitmap(bitmap).map_or(1, |bitmap| bitmap.logical.0),
    };
    gdi.dc(dc).map_or(0, |dc| work(&mut dc.state.space, width))
}
unsafe fn give(old: *mut Point, value: (i32, i32)) {
    if !old.is_null() {
        old.write(value.into());
    }
}
#[bridge::export]
pub extern "system" fn SetMapMode(dc: u64, mode: i32) -> i32 {
    let done = with(dc, |space, _| {
        let old = space.mode;
        if space.set_mode(mode) { old } else { 0 }
    });
    if done != 0 {
        gdi().note_space(dc, 17, &[mode], (17, &[mode]));
    }
    done
}
#[bridge::export]
pub extern "system" fn GetMapMode(dc: u64) -> i32 {
    with(dc, |space, _| space.mode)
}
#[bridge::export]
pub extern "system" fn SetGraphicsMode(dc: u64, mode: i32) -> i32 {
    with(dc, |space, _| if matches!(mode, 1 | ADVANCED) { core::mem::replace(&mut space.graphics, mode) } else { 0 })
}
#[bridge::export]
pub extern "system" fn GetGraphicsMode(dc: u64) -> i32 {
    with(dc, |space, _| space.graphics)
}

/// Schreibt eine gelungene Änderung mit: in eine EMF den neuen Wert, in eine WMF den Aufruf selbst.
fn noted(dc: u64, done: i32, kind: u32, new: (i32, i32), given: (u32, &[i32])) -> i32 {
    if done != 0 {
        gdi().note_space(dc, kind, &[new.0, new.1], given);
    }
    done
}
/// Lage oder Größe ändern. Die Zahlen sind die Sätze dazu (`meta`).
macro_rules! places {
    ($($get:ident $set:ident $shift:ident => $field:ident, $record:literal $moved:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $get(dc: u64, point: *mut Point) -> i32 {
            with(dc, |space, _| {
                give(point, space.$field);
                1
            })
        }
        #[bridge::export]
        pub unsafe extern "system" fn $set(dc: u64, x: i32, y: i32, old: *mut Point) -> i32 {
            let done = with(dc, |space, _| {
                give(old, space.$field);
                space.$field = (x, y);
                space.update();
                1
            });
            noted(dc, done, $record, (x, y), ($record, &[x, y]))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $shift(dc: u64, x: i32, y: i32, old: *mut Point) -> i32 {
            let mut new = (0, 0);
            let done = with(dc, |space, _| {
                give(old, space.$field);
                space.$field = (space.$field.0.saturating_add(x), space.$field.1.saturating_add(y));
                new = space.$field;
                space.update();
                1
            });
            noted(dc, done, $record, new, ($moved, &[x, y]))
        }
    )* };
}
places! {
    GetViewportOrgEx SetViewportOrgEx OffsetViewportOrgEx => view, 12 meta::MOVE_VIEW;
    GetWindowOrgEx SetWindowOrgEx OffsetWindowOrgEx => window, 10 meta::MOVE_WINDOW;
}
macro_rules! sizes {
    ($($get:ident $set:ident $scale:ident => $field:ident, $empty:expr, $record:literal $scaled:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $get(dc: u64, size: *mut Point) -> i32 {
            with(dc, |space, _| {
                give(size, space.$field);
                1
            })
        }
        #[bridge::export]
        pub unsafe extern "system" fn $set(dc: u64, x: i32, y: i32, old: *mut Point) -> i32 {
            let done = with(dc, |space, _| {
                give(old, space.$field);
                if !space.is_free() {
                    return 1;
                }
                if x == 0 || y == 0 {
                    return $empty;
                }
                space.$field = (x, y);
                space.settle();
                1
            });
            noted(dc, done, $record, (x, y), ($record, &[x, y]))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $scale(dc: u64, a: i32, b: i32, c: i32, d: i32, old: *mut Point) -> i32 {
            let done = with(dc, |space, _| {
                if !space.is_free() {
                    give(old, space.$field);
                    return 1;
                }
                // Beim Bild kommt der alte Wert auch dann, wenn es nicht geht.
                if $empty == 1 {
                    give(old, space.$field);
                }
                if b == 0 || d == 0 {
                    return 0;
                }
                let part = |size: i32, by: i32, of: i32| (i64::from(size) * i64::from(by) / i64::from(of)) as i32;
                let new = (part(space.$field.0, a, b), part(space.$field.1, c, d));
                if new.0 == 0 || new.1 == 0 {
                    return 0;
                }
                give(old, space.$field);
                space.$field = new;
                space.settle();
                1
            });
            if done != 0 {
                gdi().note_space(dc, $scaled, &[a, b, c, d], ($scaled, &[a, b, c, d]));
            }
            done
        }
    )* };
}
sizes! {
    GetViewportExtEx SetViewportExtEx ScaleViewportExtEx => view_size, 1, 11 31;
    GetWindowExtEx SetWindowExtEx ScaleWindowExtEx => window_size, 0, 9 32;
}

unsafe fn read(change: *const [f32; 6]) -> Option<Change> {
    (!change.is_null()).then(|| Change(change.read_unaligned().map(f64::from))).filter(|change| change.size() != 0.0)
}
#[bridge::export]
pub unsafe extern "system" fn SetWorldTransform(dc: u64, change: *const [f32; 6]) -> i32 {
    let given = read(change).filter(|_| gdi().dc(dc).is_some_and(|dc| dc.state.space.is_advanced() && dc.state.space.base.is_none()));
    if let Some(change) = given {
        meta::note(dc, 35, &change.given().map(|value| value.to_bits() as i32));
    }
    ModifyWorldTransform(dc, change, 4)
}
/// 1 alles zurück, 2 davor, 3 danach, 4 ersetzen
#[bridge::export]
pub unsafe extern "system" fn ModifyWorldTransform(dc: u64, change: *const [f32; 6], mode: u32) -> i32 {
    let done = with(dc, |space, _| {
        if !space.is_advanced() {
            return 0;
        }
        let new = match (mode, read(change)) {
            (1, _) => Change::NONE,
            (2, Some(change)) => change.then(&space.world),
            (3, Some(change)) => space.world.then(&change),
            (4, Some(change)) => change,
            _ => return 0,
        };
        space.world = new;
        space.update();
        1
    });
    if done != 0 {
        let mut new = [0; 7];
        read(change).unwrap_or(Change::NONE).given().iter().zip(&mut new).for_each(|(value, to)| *to = value.to_bits() as i32);
        new[6] = mode as i32;
        gdi().note_space(dc, 36, &new, (36, &new));
    }
    done
}
#[bridge::export]
pub unsafe extern "system" fn GetWorldTransform(dc: u64, target: *mut [f32; 6]) -> i32 {
    with(dc, |space, _| {
        if target.is_null() {
            return 0;
        }
        target.write_unaligned(space.world.given());
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn CombineTransform(target: *mut [f32; 6], one: *const [f32; 6], two: *const [f32; 6]) -> i32 {
    if target.is_null() || one.is_null() || two.is_null() {
        return 0;
    }
    let [one, two] = [one, two].map(|change| Change(change.read_unaligned().map(f64::from)));
    target.write_unaligned(one.then(&two).given());
    1
}
/// Nirgends beschrieben: 0x203 eigene Umrechnung, 0x304 Fenster zu Bild, 0x204 beides, 0x402 alles zurück
#[bridge::export]
pub unsafe extern "system" fn GetTransform(dc: u64, which: u32, target: *mut [f32; 6]) -> i32 {
    with(dc, |space, _| {
        let change = match which {
            0x203 => Some(space.world),
            0x304 => Some(space.page()),
            0x204 => Some(space.change),
            0x402 => space.change.back(),
            _ => None,
        };
        change.map_or(0, |change| {
            target.write_unaligned(change.given());
            1
        })
    })
}
/// Auch das steht nur in Tests: So groß soll der Bildschirm für die Abbildungsmodi sein, mit Nullen wieder der echte.
#[bridge::export]
pub extern "system" fn SetVirtualResolution(dc: u64, width: u32, height: u32, across: u32, down: u32) -> i32 {
    let new = [width, height, across, down].map(|value| value.min(1 << 20) as i32);
    let empty = new.iter().filter(|&&value| value == 0).count();
    with(dc, |space, _| {
        if empty != 0 && empty != 4 {
            return 0;
        }
        space.resolution = new;
        1
    })
}
/// Liefert die vorige Leserichtung. Rechts nach links schaltet auf MM_ANISOTROPIC um.
#[bridge::export]
pub extern "system" fn SetLayout(dc: u64, layout: u32) -> u32 {
    let mut old = u32::MAX;
    with(dc, |space, width| {
        old = core::mem::replace(&mut space.layout, layout);
        space.width = width;
        if layout & MIRRORED != 0 {
            space.mode = FREE;
        }
        space.update();
        1
    });
    if old != u32::MAX {
        gdi().note_space(dc, 115, &[layout as i32], (115, &[layout as i32]));
    }
    old
}
#[bridge::export]
pub extern "system" fn GetLayout(dc: u64) -> u32 {
    gdi().dc(dc).map_or(u32::MAX, |dc| dc.state.space.layout)
}

unsafe fn convert(dc: u64, points: *mut Point, count: i32, work: impl Fn(&Space, &Point) -> (i32, i32)) -> i32 {
    with(dc, |space, _| {
        for i in 0..usize::try_from(count).unwrap_or(0) {
            let point = &mut *points.add(i);
            *point = work(space, point).into();
        }
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn DPtoLP(dc: u64, points: *mut Point, count: i32) -> i32 {
    convert(dc, points, count, |space, point| space.back((point.x.into(), point.y.into())))
}
#[bridge::export]
pub unsafe extern "system" fn LPtoDP(dc: u64, points: *mut Point, count: i32) -> i32 {
    convert(dc, points, count, |space, point| {
        let (x, y) = space.to(point.x, point.y);
        (round(x), round(y))
    })
}
/// Ecke der Zeichenfläche auf dem Bildschirm. Wo unser Fenster liegt, weiß nur die `user32`: Sie zählt hier ab dem eigenen Bild.
#[bridge::export]
pub unsafe extern "system" fn GetDCOrgEx(dc: u64, point: *mut Point) -> i32 {
    gdi().dc(dc).map_or(0, |dc| {
        give(point, dc.origin);
        1
    })
}

impl Dc {
    /// Stelle im Bild, noch ungerundet und ohne die Ecke des Fensters
    pub fn spot(&self, x: i32, y: i32) -> Spot {
        self.state.space.to(x, y)
    }
    /// Stelle im Bild, noch in den Punkten des Programms
    pub fn place(&self, x: i32, y: i32) -> (i32, i32) {
        self.at(self.spot(x, y))
    }
    pub fn at(&self, (x, y): Spot) -> (i32, i32) {
        let limit = EVERYWHERE.right;
        (round(x).saturating_add(self.origin.0).clamp(-limit, limit), round(y).saturating_add(self.origin.1).clamp(-limit, limit))
    }
    pub fn area(&self, rect: &Rect) -> Rect {
        let corners = [(rect.left, rect.top), (rect.right, rect.bottom), (rect.right, rect.top), (rect.left, rect.bottom)];
        // Ohne Drehung reichen zwei Ecken.
        let count = if self.state.space.change().is_straight() { 2 } else { 4 };
        let places = || corners[..count].iter().map(|&(x, y)| self.place(x, y));
        let (left, right) = places().fold((i32::MAX, i32::MIN), |(low, high), (x, _)| (low.min(x), high.max(x)));
        let (top, bottom) = places().fold((i32::MAX, i32::MIN), |(low, high), (_, y)| (low.min(y), high.max(y)));
        let more = self.state.space.beyond();
        Rect::new(left + more, top, right + more, bottom)
    }
    /// Um wie viel größer wird etwas, waagerecht und senkrecht?
    pub fn stretch(&self) -> (f64, f64) {
        let [a, b, c, d, ..] = self.state.space.change().0;
        if b == 0.0 && c == 0.0 { (abs(a), abs(d)) } else { (sqrt(a * a + b * b), sqrt(c * c + d * d)) }
    }
}
