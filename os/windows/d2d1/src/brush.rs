// SPDX-License-Identifier: GPL-2.0-or-later
//! Pinsel: eine Farbe, Verläufe und Bilder. Zum Malen wird daraus `Paint`, das zu jedem Bildpunkt die Farbe kennt.
use crate::{bitmap::{Bitmap, Pixels}, factory::*, hand, math::*, mix::{self, Color}};
use alloc::{sync::Arc, vec::Vec};
use com::{guid, kind, object::{Kind, Ref, This}, Guid, INVALID};
use core::cell::{Cell, RefCell};

const fn own(first: u32) -> Guid {
    guid(first, 0x12e2, 0x11dc, [0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9])
}
const BRUSH: Guid = own(0x2cd9_06a8);

#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn pow(x: f64, y: f64) -> f64;
}
/// Vom Wert für den Bildschirm zur Lichtmenge und zurück
fn to_light(value: f32) -> f32 {
    let value = f64::from(value);
    (if value <= 0.04045 { value / 12.92 } else { unsafe { pow((value + 0.055) / 1.055, 2.4) } }) as f32
}
fn from_light(value: f32) -> f32 {
    let value = f64::from(value);
    (if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * unsafe { pow(value, 1.0 / 2.4) } - 0.055 }) as f32
}

/// Eine Stelle im Verlauf: wo, dann Rot, Grün, Blau, Deckkraft
type Stop = [f32; 5];
const CLAMP: u32 = 0;
const WRAP: u32 = 1;
const MIRROR: u32 = 2;
pub struct Stops {
    factory: Ref<Factory>,
    stops: Vec<Stop>,
    gamma: u32,
    extend: u32,
    ramp: RefCell<Option<Arc<Ramp>>>,
}
kind!(Stops, [RESOURCE, own(0x2cd9_06a7)], 8, [factory_of::<Stops>, stop_count, stops_get, stops_gamma, stops_extend]);
impl Owned for Stops {
    fn factory(&self) -> &Ref<Factory> {
        &self.factory
    }
}
pub unsafe fn stops(factory: Ref<Factory>, stops: *const Stop, count: u32, gamma: u32, extend: u32) -> Result<Ref<Stops>, u32> {
    if stops.is_null() || count == 0 || gamma > 1 || extend > MIRROR {
        return Err(INVALID);
    }
    let stops: Vec<Stop> = core::slice::from_raw_parts(stops, count as usize).into();
    Ok(Ref::new(Stops { factory, stops, gamma, extend, ramp: RefCell::new(None) }))
}
unsafe extern "system" fn stop_count(this: This<Stops>) -> u32 {
    (*this).inner.stops.len() as u32
}
unsafe extern "system" fn stops_get(this: This<Stops>, to: *mut Stop, count: u32) {
    (*this).inner.stops.iter().take(count as usize).enumerate().for_each(|(i, stop)| to.add(i).write(*stop));
}
unsafe extern "system" fn stops_gamma(this: This<Stops>) -> u32 {
    (*this).inner.gamma
}
unsafe extern "system" fn stops_extend(this: This<Stops>) -> u32 {
    (*this).inner.extend
}
/// Die Farben eines Verlaufs in Schritten, jeder ist der Mittelwert über sein Stück. Wie viele es sind, richtet sich nach der Länge auf dem Bildschirm, so wie bei
/// Direct2D. Deshalb sind Spitzen in kurzen Verläufen leicht abgerundet.
pub struct Ramp {
    steps: Vec<Color>,
    extend: u32,
    /// So viele Schritte liegen schon vor dem Anfang, und so viele hat der Verlauf von Anfang bis Ende.
    before: f32,
    length: f32,
}
impl Ramp {
    fn new(stops: &[Stop], linear: bool, extend: u32, count: usize, [before, after]: [usize; 2]) -> Ramp {
        let mut stops: Vec<Stop> = stops.iter().map(|stop| {
            let mut stop = [stop[0].clamp(0.0, 1.0), stop[1], stop[2], stop[3], stop[4].clamp(0.0, 1.0)];
            stop[1..4].iter_mut().for_each(|part| *part = if linear { to_light(part.clamp(0.0, 1.0)) } else { part.clamp(0.0, 1.0) });
            stop
        }).collect();
        stops.sort_by(|one, other| one[0].total_cmp(&other[0]));
        // Fläche unter dem Verlauf von ganz links bis `t`. Damit ist der Mittelwert über jeden Schritt schnell da.
        let ends = [stops[0], stops[stops.len() - 1]];
        let sum = |t: f32| -> [f32; 4] {
            let mut sum = [0.0; 4];
            let mut add = |one: &Stop, other: &Stop, from: f32, to: f32| if to > from {
                let wide = other[0] - one[0];
                let middle = if wide > 0.0 { ((from + to) / 2.0 - one[0]) / wide } else { 0.0 };
                sum.iter_mut().enumerate().for_each(|(i, sum)| *sum += (one[i + 1] + (other[i + 1] - one[i + 1]) * middle) * (to - from));
            };
            add(&ends[0], &ends[0], -1.0, t.min(ends[0][0]));
            stops.windows(2).for_each(|pair| add(&pair[0], &pair[1], pair[0][0], t.min(pair[1][0])));
            add(&ends[1], &ends[1], ends[1][0], t);
            sum
        };
        let (outside, length) = (before as f32, (count - before - after) as f32);
        let size = 1.0 / length;
        let mut last = sum(-outside * size);
        let steps = (0..count).map(|i| {
            let next = sum((i as f32 + 1.0 - outside) * size);
            let [red, green, blue, alpha]: [f32; 4] = core::array::from_fn(|i| (next[i] - last[i]) / size);
            last = next;
            let color = |part: f32| (if linear { from_light(part) } else { part }) * alpha;
            [color(blue), color(green), color(red), alpha]
        }).collect();
        Ramp { steps, extend, before: outside, length }
    }
    fn color(&self, t: f32) -> Color {
        let count = self.steps.len() as i32;
        let far = match self.extend {
            CLAMP => t.clamp(-1.0, 2.0) * self.length + self.before - 0.5,
            WRAP => (t - down(t.into()) as f32) * count as f32 - 0.5,
            _ => {
                let half = t / 2.0;
                (1.0 - ((half - down(half.into()) as f32) * 2.0 - 1.0).abs()) * count as f32 - 0.5
            }
        };
        let at = down(far.into());
        let share = far - at as f32;
        let step = |at: i32| self.steps[if self.extend == WRAP { at.rem_euclid(count) } else { at.clamp(0, count - 1) } as usize];
        let (one, other) = (step(at), step(at + 1));
        core::array::from_fn(|i| one[i] + (other[i] - one[i]) * share)
    }
}
impl Stops {
    /// `length`: So lang ist der Verlauf in Bildpunkten.
    fn ramp(&self, length: f64, is_round: bool) -> Arc<Ramp> {
        // Ohne Wiederholung liegt an jedem Ende ein Schritt schon außerhalb. Ein Kreis hat nur außen ein Ende.
        let more = if self.extend == CLAMP { [usize::from(!is_round), 1] } else { [0, 0] };
        let count = (length.clamp(1.0, 1022.0) as usize + more[0] + more[1]).next_power_of_two().clamp(4, 1024);
        let mut kept = self.ramp.borrow_mut();
        match &*kept {
            Some(ramp) if ramp.steps.len() == count && ramp.before == more[0] as f32 => ramp.clone(),
            _ => {
                let ramp = Arc::new(Ramp::new(&self.stops, self.gamma == 1, self.extend, count, more));
                *kept = Some(ramp.clone());
                ramp
            }
        }
    }
    /// Die Farbe ganz am Ende
    fn last(&self, opacity: f32) -> Paint {
        let ramp = Ramp::new(&self.stops, self.gamma == 1, CLAMP, 4, [1, 1]);
        Paint::Solid(ramp.steps[3].map(|part| part * opacity))
    }
}

enum Fill {
    Solid(Cell<[f32; 4]>),
    /// Anfang und Ende
    Linear(Cell<[Spot; 2]>, Ref<Stops>),
    /// Mitte, Versatz des Ursprungs, halbe Breite und halbe Höhe
    Radial(Cell<[Spot; 3]>, Ref<Stops>),
    /// Fortsetzung in beide Richtungen, weich vergrößern
    Picture(Cell<[u32; 3]>, RefCell<Option<Ref<Bitmap>>>),
}
pub struct Brush {
    factory: Ref<Factory>,
    opacity: Cell<f32>,
    turn: Cell<[f32; 6]>,
    fill: Fill,
}
macro_rules! brushes {
    ($($name:ident $guid:literal $count:literal [$($more:expr),*];)*) => { $(
        #[repr(transparent)]
        pub struct $name(pub Brush);
        kind!($name, [RESOURCE, BRUSH, own($guid)], $count, [any_factory, set_opacity, set_turn, opacity, turn $(, $more)*]);
    )*
    fn is_brush(table: *const *const ()) -> bool {
        [$($name::table()),*].contains(&table)
    } };
}
brushes! {
    Solid 0x2cd9_06a9 10 [set_color, color];
    Linear 0x2cd9_06ab 13 [set_point::<0>, set_point::<1>, point::<0>, point::<1>, brush_stops];
    Radial 0x2cd9_06ac 17 [set_point::<0>, set_point::<1>, set_radius::<0>, set_radius::<1>, point::<0>, point::<1>, radius::<0>, radius::<1>, brush_stops];
    Picture 0x2cd9_06aa 16 [set_about::<0>, set_about::<1>, set_about::<2>, set_bitmap, about::<0>, about::<1>, about::<2>, brush_bitmap];
}
type Any = This<Solid>;
/// D2D1_BRUSH_PROPERTIES
#[repr(C)]
#[derive(Clone, Copy)]
pub struct About {
    opacity: f32,
    turn: [f32; 6],
}
unsafe fn brush(factory: Ref<Factory>, about: *const About, fill: Fill) -> Brush {
    let about = if about.is_null() { About { opacity: 1.0, turn: M::SAME.small() } } else { *about };
    Brush { factory, opacity: Cell::new(about.opacity), turn: Cell::new(about.turn), fill }
}
pub unsafe fn solid(factory: Ref<Factory>, color: *const [f32; 4], about: *const About) -> Result<Ref<Solid>, u32> {
    if color.is_null() {
        return Err(INVALID);
    }
    Ok(Ref::new(Solid(brush(factory, about, Fill::Solid(Cell::new(*color))))))
}
pub unsafe fn linear(factory: Ref<Factory>, ends: *const [Spot; 2], about: *const About, stops: *mut ()) -> Result<Ref<Linear>, u32> {
    let stops = Ref::known(stops).filter(|_| !ends.is_null()).ok_or(INVALID)?;
    Ok(Ref::new(Linear(brush(factory, about, Fill::Linear(Cell::new(*ends), stops)))))
}
pub unsafe fn radial(factory: Ref<Factory>, form: *const [Spot; 3], about: *const About, stops: *mut ()) -> Result<Ref<Radial>, u32> {
    let stops = Ref::known(stops).filter(|_| !form.is_null()).ok_or(INVALID)?;
    Ok(Ref::new(Radial(brush(factory, about, Fill::Radial(Cell::new(*form), stops)))))
}
pub unsafe fn picture(factory: Ref<Factory>, bitmap: *mut (), own: *const [u32; 3], about: *const About) -> Result<Ref<Picture>, u32> {
    // Ohne Angabe endet das Bild am Rand und wird weich vergrößert.
    let own = if own.is_null() { [CLAMP, CLAMP, 1] } else { *own };
    let bitmap = if bitmap.is_null() { None } else { Some(Ref::known(bitmap).ok_or(INVALID)?) };
    Ok(Ref::new(Picture(brush(factory, about, Fill::Picture(Cell::new(own), RefCell::new(bitmap))))))
}
/// Ein Pinsel, den ein Programm uns gibt, egal welcher
pub unsafe fn known(object: *mut ()) -> Option<Ref<Solid>> {
    let ours = !object.is_null() && is_brush(object.cast::<*const *const ()>().read());
    ours.then(|| Ref::of(object.cast()))
}

unsafe extern "system" fn any_factory(this: Any, result: *mut *mut ()) {
    (*this).inner.0.factory.clone().give(result);
}
unsafe extern "system" fn set_opacity(this: Any, opacity: f32) {
    (*this).inner.0.opacity.set(opacity);
}
unsafe extern "system" fn opacity(this: Any) -> f32 {
    (*this).inner.0.opacity.get()
}
unsafe extern "system" fn set_turn(this: Any, turn: *const [f32; 6]) {
    (*this).inner.0.turn.set(M::read(turn).small());
}
unsafe extern "system" fn turn(this: Any, to: *mut [f32; 6]) {
    to.write((*this).inner.0.turn.get());
}
unsafe extern "system" fn set_color(this: Any, color: *const [f32; 4]) {
    if let Fill::Solid(own) = &(*this).inner.0.fill {
        own.set(*color);
    }
}
unsafe extern "system" fn color(this: Any, to: *mut [f32; 4]) -> *mut [f32; 4] {
    if let Fill::Solid(own) = &(*this).inner.0.fill {
        to.write(own.get());
    }
    to
}
/// Punkt Nummer `at` ändern. Beide Verläufe haben zwei, die ein Programm als Punkt setzt.
unsafe extern "system" fn set_point<const AT: usize>(this: Any, spot: Spot) {
    match &(*this).inner.0.fill {
        Fill::Linear(own, _) => {
            let mut all = own.get();
            all[AT] = spot;
            own.set(all);
        }
        Fill::Radial(own, _) => {
            let mut all = own.get();
            all[AT] = spot;
            own.set(all);
        }
        _ => {}
    }
}
unsafe extern "system" fn point<const AT: usize>(this: Any, to: *mut Spot) -> *mut Spot {
    hand(to, match &(*this).inner.0.fill {
        Fill::Linear(own, _) => own.get()[AT],
        Fill::Radial(own, _) => own.get()[AT],
        _ => Spot::default(),
    })
}
unsafe extern "system" fn set_radius<const AT: usize>(this: Any, value: f32) {
    if let Fill::Radial(own, _) = &(*this).inner.0.fill {
        let mut all = own.get();
        if AT == 0 {
            all[2].x = value;
        } else {
            all[2].y = value;
        }
        own.set(all);
    }
}
unsafe extern "system" fn radius<const AT: usize>(this: Any) -> f32 {
    let Fill::Radial(own, _) = &(*this).inner.0.fill else { return 0.0 };
    let all = own.get();
    if AT == 0 { all[2].x } else { all[2].y }
}
unsafe extern "system" fn brush_stops(this: Any, result: *mut *mut ()) {
    if let Fill::Linear(_, stops) | Fill::Radial(_, stops) = &(*this).inner.0.fill {
        stops.clone().give(result);
    }
}
unsafe extern "system" fn set_about<const AT: usize>(this: Any, value: u32) {
    if let Fill::Picture(own, _) = &(*this).inner.0.fill {
        let mut all = own.get();
        all[AT] = value;
        own.set(all);
    }
}
unsafe extern "system" fn about<const AT: usize>(this: Any) -> u32 {
    if let Fill::Picture(own, _) = &(*this).inner.0.fill { own.get()[AT] } else { 0 }
}
unsafe extern "system" fn set_bitmap(this: Any, bitmap: *mut ()) {
    if let Fill::Picture(_, own) = &(*this).inner.0.fill {
        *own.borrow_mut() = Ref::known(bitmap);
    }
}
unsafe extern "system" fn brush_bitmap(this: Any, result: *mut *mut ()) {
    result.write(core::ptr::null_mut());
    if let Fill::Picture(_, own) = &(*this).inner.0.fill {
        if let Some(bitmap) = &*own.borrow() {
            bitmap.clone().give(result);
        }
    }
}

/// Womit gemalt wird, vom Bildpunkt aus gesehen
pub enum Paint {
    Solid(Color),
    /// `t` = x·a + y·b + c
    Linear([f64; 3], Arc<Ramp>, f32),
    /// Matrix in den Raum des Einheitskreises, darin der Ursprung
    Radial(M, V, Arc<Ramp>, f32),
    Picture(Texture, f32),
}
impl Paint {
    /// `world` führt vom Raum des Programms zu den Bildpunkten. `None`: Damit gibt es nichts zu sehen.
    pub fn new(brush: &Brush, world: &M) -> Option<Paint> {
        let opacity = brush.opacity.get().clamp(0.0, 1.0);
        let forth = M(brush.turn.get().map(f64::from)).then(world);
        let inverse = || forth.inverse();
        Some(match &brush.fill {
            Fill::Solid(color) => {
                let [red, green, blue, alpha] = color.get();
                let alpha = alpha.clamp(0.0, 1.0) * opacity;
                let part = |value: f32| value.clamp(0.0, 1.0) * alpha;
                Paint::Solid([part(blue), part(green), part(red), alpha])
            }
            Fill::Linear(ends, stops) => {
                let [from, to] = ends.get().map(V::from);
                let (way, back) = (to - from, inverse()?);
                let size = way.dot(way);
                if size == 0.0 {
                    return Some(stops.last(opacity));
                }
                let (a, b, c) = (v(back.0[0], back.0[1]).dot(way) / size, v(back.0[2], back.0[3]).dot(way) / size, (v(back.0[4], back.0[5]) - from).dot(way) / size);
                Paint::Linear([a, b, c], stops.ramp(forth.way(way).length(), false), opacity)
            }
            Fill::Radial(form, stops) => {
                let [middle, offset, radius] = form.get().map(V::from);
                if radius.x == 0.0 || radius.y == 0.0 {
                    return Some(stops.last(opacity));
                }
                let unit = M([1.0 / radius.x, 0.0, 0.0, 1.0 / radius.y, -middle.x / radius.x, -middle.y / radius.y]);
                let mut origin = v(offset.x / radius.x, offset.y / radius.y);
                // Außerhalb der Ellipse gibt es keinen Strahl zum Rand.
                if origin.length() > 0.999 {
                    origin = origin.unit() * 0.999;
                }
                let length = forth.way(v(radius.x, 0.0)).length().max(forth.way(v(0.0, radius.y)).length());
                Paint::Radial(inverse()?.then(&unit), origin, stops.ramp(length, true), opacity)
            }
            Fill::Picture(own, bitmap) => {
                let ([across, down, soft], bitmap) = (own.get(), bitmap.borrow());
                let bitmap = bitmap.as_ref()?;
                let scale = M::scale(f64::from(bitmap.dpi[0]) / 96.0, f64::from(bitmap.dpi[1]) / 96.0);
                Paint::Picture(Texture::new(bitmap.pixels.clone(), inverse()?.then(&scale), [across, down], soft == 1)?, opacity)
            }
        })
    }
    /// Farben ab `x`, eine je Bildpunkt. Gefragt wird in der Mitte.
    pub fn row(&self, x: i32, y: i32, out: &mut [Color]) {
        let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        match self {
            Paint::Solid(color) => out.fill(*color),
            Paint::Linear([a, b, c], ramp, opacity) => {
                let start = x * a + y * b + c;
                out.iter_mut().enumerate().for_each(|(i, out)| *out = ramp.color((start + i as f64 * a) as f32).map(|part| part * opacity));
            }
            Paint::Radial(back, origin, ramp, opacity) => {
                let left = 1.0 - origin.dot(*origin);
                for (i, out) in out.iter_mut().enumerate() {
                    let way = back.apply(v(x + i as f64, y)) - *origin;
                    let along = way.dot(*origin);
                    let t = (along + root(along * along + way.dot(way) * left)) / left;
                    *out = ramp.color(t as f32).map(|part| part * opacity);
                }
            }
            Paint::Picture(texture, opacity) => {
                texture.row(x, y, out);
                if *opacity != 1.0 {
                    out.iter_mut().for_each(|color| *color = color.map(|part| part * opacity));
                }
            }
        }
    }
}

/// Ein Bild mit der Matrix vom Bildpunkt der Fläche zu seinen Punkten
pub struct Texture {
    pixels: Arc<Pixels>,
    back: M,
    extend: [u32; 2],
    soft: bool,
}
impl Texture {
    pub fn new(pixels: Arc<Pixels>, back: M, extend: [u32; 2], soft: bool) -> Option<Texture> {
        (!pixels.area().is_empty()).then_some(Texture { pixels, back, extend, soft })
    }
    fn row(&self, x: f64, y: f64, out: &mut [Color]) {
        let start = self.back.apply(v(x, y));
        let step = self.back.way(v(1.0, 0.0));
        let place = |extend: u32, at: i32, size: i32| {
            match extend {
                CLAMP => at.clamp(0, size - 1),
                WRAP => at.rem_euclid(size),
                _ => {
                    let at = at.rem_euclid(2 * size);
                    if at < size { at } else { 2 * size - 1 - at }
                }
            }
        };
        let color = |x: i32, y: i32| {
            let (x, y) = (place(self.extend[0], x, self.pixels.width), place(self.extend[1], y, self.pixels.height));
            // `place` bleibt immer im Bild.
            mix::unpack(unsafe { self.pixels.data().add(y as usize * self.pixels.width as usize + x as usize).read() })
        };
        // Punkt auf Punkt braucht kein Mischen.
        let whole = |value: f64| (value - below(value + 0.5)).abs() < 1.0 / 512.0;
        let is_exact = !self.soft || step.x == 1.0 && step.y == 0.0 && whole(start.x - 0.5) && whole(start.y - 0.5);
        for (i, out) in out.iter_mut().enumerate() {
            let spot = start + step * i as f64;
            if is_exact {
                *out = color(down(spot.x), down(spot.y));
                continue;
            }
            let (x, y) = (spot.x - 0.5, spot.y - 0.5);
            let (left, top) = (down(x), down(y));
            let (across, along) = ((x - f64::from(left)) as f32, (y - f64::from(top)) as f32);
            let [a, b, c, d] = [color(left, top), color(left + 1, top), color(left, top + 1), color(left + 1, top + 1)];
            *out = core::array::from_fn(|i| {
                let (one, other) = (a[i] + (b[i] - a[i]) * across, c[i] + (d[i] - c[i]) * across);
                one + (other - one) * along
            });
        }
    }
}
