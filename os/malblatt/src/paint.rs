// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Bild aus Ebenen. Jeder Zug kommt sofort hinein, und was vorher da war, wird aufgehoben, damit er sich zurücknehmen lässt.
use crate::{brush::{Grain, Kind, Pool, Tip, Turn}, change::{self, Filter, PLAIN}, pixel::{atop, blend, channels, faded, ink, over, Ink, Mode}};
use alloc::{rc::Rc, string::String, vec, vec::Vec};
use bildblatt::cover::{around, frame, Cover, Place};
use grafik::{plate::root, Canvas, Color, Path, Rect, Surface, TextCache, BOLD, TURN};

/// So viele Züge lassen sich zurücknehmen, und so viele Bytes dürfen sie zusammen belegen.
const STEPS: usize = 60;
const MOST: usize = 512 << 20;
/// Größere Bilder öffnet „Malen“ nicht.
pub const LARGEST: i32 = 16384;

#[derive(Clone)]
pub struct Layer {
    pub name: String,
    pub inks: Rc<Vec<Ink>>,
    pub shown: bool,
    /// Deckkraft in Prozent
    pub strong: u32,
    pub mode: Mode,
    /// Malen geht nur, wo schon etwas ist.
    pub locked: bool,
    /// Zu sehen ist sie nur auf der Ebene darunter.
    pub clipped: bool,
}
impl Layer {
    pub fn new(name: String, inks: Vec<Ink>) -> Self {
        Layer { name, inks: Rc::new(inks), shown: true, strong: 100, mode: Mode::Normal, locked: false, clipped: false }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Line,
    Arrow,
    Frame,
    Ellipse,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Symmetry {
    None,
    Sides,
    Four,
    Circle,
}
/// Alle Ebenen, die oberste zuletzt, dazu die gewählte und die Größe
#[derive(Clone)]
struct Stack {
    layers: Vec<Layer>,
    now: usize,
    size: (i32, i32),
}
enum Step {
    Part(usize, Rect, Vec<Ink>),
    All(Stack),
}
impl Step {
    fn bytes(&self) -> usize {
        4 * match self {
            Step::Part(_, _, inks) => inks.len(),
            // Geteilte Ebenen kosten hier nichts.
            Step::All(stack) => stack.layers.iter().filter(|layer| Rc::strong_count(&layer.inks) == 1).map(|layer| layer.inks.len()).sum(),
        }
    }
}
struct Stroke {
    tip: Tip,
    erase: bool,
    /// Der Strich allein, noch ohne Körnung und Deckkraft
    ink: Vec<Ink>,
    last: (Place, i32),
    /// Bis hierher geht der Zug schon, gemalt ist er erst bis kurz davor. Was dazwischen liegt, wird eine Kurve, siehe `bend`.
    knee: Place,
    /// Wo der geglättete Zug gerade ist und wo die Maus zuletzt war
    soft: (i64, i64),
    mouse: Place,
    smooth: i32,
    points: Vec<Place>,
    /// Die Form ist begradigt, mehr kommt nicht dazu.
    fixed: bool,
}
enum Work {
    Stroke(Stroke),
    Smear { radius: i64, last: Place, liquid: bool },
    Move { from: Place },
    Gradient { from: Place, to: Place, color: Color },
    Shape { shape: Shape, from: Place, to: Place, color: Color, wide: i32 },
}
struct Live {
    work: Work,
    before: Rc<Vec<Ink>>,
    touched: Rect,
}
pub struct Painting {
    stack: Stack,
    back: Vec<Step>,
    ahead: Vec<Step>,
    live: Option<Live>,
    grain: Grain,
    pub symmetry: Symmetry,
    /// Alle Ebenen zusammen
    flat: Vec<Ink>,
    filter: Filter,
    /// Die gewählte Ebene mit dem Filter, der noch nicht übernommen ist
    preview: Option<Vec<Ink>>,
    /// Was sich seit dem letzten Zeichnen geändert hat
    pub dirty: Rect,
    /// Steigt mit jeder Änderung.
    pub version: u32,
}
fn far(a: Place, b: Place) -> i64 {
    let (x, y) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    root(x * x + y * y)
}
impl Painting {
    pub fn new(size: (i32, i32), layers: Vec<Layer>) -> Self {
        let count = size.0 as usize * size.1 as usize;
        let now = layers.len().saturating_sub(1);
        let mut new = Painting { stack: Stack { layers, now, size }, back: Vec::new(), ahead: Vec::new(), live: None, grain: Grain::default(), symmetry: Symmetry::None, flat: vec![0; count], filter: PLAIN, preview: None,
            dirty: Rect::default(), version: 0 };
        new.compose(&new.bounds());
        new
    }
    pub fn size(&self) -> (i32, i32) {
        self.stack.size
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.stack.size.0, self.stack.size.1)
    }
    pub fn layers(&self) -> &[Layer] {
        &self.stack.layers
    }
    pub fn now(&self) -> usize {
        self.stack.now
    }
    pub fn layer(&self) -> &Layer {
        &self.stack.layers[self.stack.now]
    }
    pub fn choose(&mut self, at: usize) {
        if at < self.stack.layers.len() && at != self.stack.now {
            self.set_filter(PLAIN);
            self.stack.now = at;
        }
    }
    pub fn flat(&self) -> &[Ink] {
        &self.flat
    }
    pub fn has_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn has_ahead(&self) -> bool {
        !self.ahead.is_empty()
    }
    pub fn is_busy(&self) -> bool {
        self.live.is_some()
    }
    pub fn color_at(&self, at: Place) -> Option<Color> {
        let (x, y) = (at.0 >> 8, at.1 >> 8);
        let ink = self.bounds().contains(x, y).then(|| self.flat[y as usize * self.stack.size.0 as usize + x as usize])?;
        (ink >> 24 > 0).then(|| crate::pixel::plain(ink) & 0xff_ffff)
    }
    fn spots(&self, area: &Rect) -> impl Iterator<Item = core::ops::Range<usize>> {
        let (wide, area) = (self.stack.size.0 as usize, *area);
        (area.top..area.bottom).map(move |y| y as usize * wide + area.left as usize..y as usize * wide + area.right as usize)
    }

    /// Rechnet in dieser Fläche alle Ebenen neu zusammen.
    fn compose(&mut self, area: &Rect) {
        let area = area.meet(&self.bounds());
        if area.is_empty() {
            return;
        }
        for line in self.spots(&area).collect::<Vec<_>>() {
            let out = &mut self.flat[line.clone()];
            out.fill(0);
            // Die Ebene, auf der die folgenden vielleicht nur zu sehen sind
            let mut ground: Option<&Layer> = None;
            for (at, layer) in self.stack.layers.iter().enumerate() {
                let mask = if layer.clipped { ground } else { None };
                if !layer.clipped {
                    ground = Some(layer);
                }
                if !layer.shown || mask.is_some_and(|mask| !mask.shown) {
                    continue;
                }
                let inks = match &self.preview {
                    Some(preview) if at == self.stack.now => &preview[line.clone()],
                    _ => &layer.inks[line.clone()],
                };
                let strong = layer.strong * 255 / 100;
                match mask {
                    None if strong == 255 && layer.mode == Mode::Normal => out.iter_mut().zip(inks).for_each(|(to, &new)| *to = over(*to, new)),
                    None => out.iter_mut().zip(inks).for_each(|(to, &new)| *to = blend(layer.mode, *to, faded(new, strong))),
                    Some(mask) => out.iter_mut().zip(inks).zip(&mask.inks[line.clone()]).for_each(|((to, &new), &mask)| *to = blend(layer.mode, *to, faded(faded(new, mask >> 24), strong))),
                }
            }
        }
        self.dirty = self.dirty.join(&area);
    }
    fn compose_all(&mut self) {
        let count = self.stack.size.0 as usize * self.stack.size.1 as usize;
        self.flat.resize(count, 0);
        self.compose(&self.bounds());
    }

    fn done(&mut self, step: Step) {
        self.ahead.clear();
        self.back.push(step);
        self.version += 1;
        while self.back.len() > STEPS || self.back.len() > 1 && self.back.iter().map(Step::bytes).sum::<usize>() > MOST {
            self.back.remove(0);
        }
    }
    /// Stellt etwas wieder her und liefert, was bis eben da war.
    fn swap(&mut self, step: Step) -> Step {
        match step {
            Step::Part(at, area, inks) => {
                let lines: Vec<_> = self.spots(&area).collect();
                let layer = Rc::make_mut(&mut self.stack.layers[at].inks);
                let mut old = Vec::with_capacity(inks.len());
                for (line, new) in lines.into_iter().zip(inks.chunks(area.width().max(1) as usize)) {
                    old.extend_from_slice(&layer[line.clone()]);
                    layer[line].copy_from_slice(new);
                }
                self.stack.now = at;
                self.compose(&area);
                Step::Part(at, area, old)
            }
            Step::All(stack) => {
                let old = core::mem::replace(&mut self.stack, stack);
                self.compose_all();
                Step::All(old)
            }
        }
    }
    pub fn undo(&mut self) {
        self.cancel();
        self.set_filter(PLAIN);
        if let Some(step) = self.back.pop() {
            let step = self.swap(step);
            self.ahead.push(step);
            self.version += 1;
        }
    }
    pub fn redo(&mut self) {
        self.cancel();
        self.set_filter(PLAIN);
        if let Some(step) = self.ahead.pop() {
            let step = self.swap(step);
            self.back.push(step);
            self.version += 1;
        }
    }
    /// Ändert etwas an den Ebenen selbst, als ein Schritt.
    fn change(&mut self, work: impl FnOnce(&mut Stack)) {
        self.cancel();
        self.set_filter(PLAIN);
        let old = self.stack.clone();
        work(&mut self.stack);
        self.stack.now = self.stack.now.min(self.stack.layers.len() - 1);
        self.done(Step::All(old));
        self.compose_all();
    }

    fn turns(&self) -> Vec<Turn> {
        let (wide, high) = (i64::from(self.stack.size.0) * 256, i64::from(self.stack.size.1) * 256);
        let mut all = vec![Turn::NONE];
        match self.symmetry {
            Symmetry::None => {}
            Symmetry::Sides => all.push(Turn([-4096, 0, 0, 4096], [wide, 0])),
            Symmetry::Four => all.extend([Turn([-4096, 0, 0, 4096], [wide, 0]), Turn([4096, 0, 0, -4096], [0, high]), Turn([-4096, 0, 0, -4096], [wide, high])]),
            Symmetry::Circle => all.extend((1..8).map(|at| {
                let (sine, cosine) = grafik::around(at * TURN / 8, 4096);
                let cosine = -cosine;
                Turn([cosine, sine, -sine, cosine], [wide / 2 - (cosine * wide - sine * high >> 13), high / 2 - (sine * wide + cosine * high >> 13)])
            })),
        }
        all
    }
    fn start(&mut self, work: Work) {
        self.cancel();
        self.set_filter(PLAIN);
        self.live = Some(Live { work, before: self.layer().inks.clone(), touched: Rect::default() });
    }
    /// Ein Strich beginnt. `wide` in 1/256 Punkten, `smooth` in Prozent, der Druck bis 1000.
    pub fn stroke(&mut self, kind: &Kind, color: Color, wide: i32, smooth: i32, erase: bool, at: Place, press: i32, seed: u64) {
        let ink = vec![0; self.flat.len()];
        let smooth = if kind.form == crate::brush::Form::Blocks { 0 } else { smooth };
        self.start(Work::Stroke(Stroke { tip: Tip::new(kind, color, wide, seed), erase, ink, last: (at, press), knee: at, soft: (i64::from(at.0) * 256, i64::from(at.1) * 256), mouse: at, smooth, points: vec![at], fixed: false }));
        self.reach(at, press);
    }
    /// Verwischen, oder mit `liquid` verflüssigen
    pub fn smear(&mut self, liquid: bool, radius: i32, at: Place) {
        self.start(Work::Smear { radius: i64::from(radius.max(512)), last: at, liquid });
    }
    pub fn shift(&mut self, at: Place) {
        self.start(Work::Move { from: at });
    }
    pub fn gradient(&mut self, color: Color, at: Place) {
        self.start(Work::Gradient { from: at, to: at, color });
    }
    pub fn shape(&mut self, shape: Shape, color: Color, wide: i32, at: Place) {
        self.start(Work::Shape { shape, from: at, to: at, color, wide });
    }
    /// Zieht den Strich in einem Bogen bis hierhin: Er verlässt die letzte Stelle in Richtung `by` und kommt von dort an. Endet jeder Bogen
    /// in der Mitte zwischen zwei Stellen der Maus, geht einer ohne Knick in den nächsten über.
    fn bend(&mut self, by: Place, to: Place, press: i32) {
        let Some(Live { work: Work::Stroke(stroke), .. }) = &self.live else { return };
        let (from, before) = stroke.last;
        // Ein Stück ist nie kürzer als der Abstand der Tupfer, sonst lägen sie im Bogen dichter als sonst.
        let count = ((far(from, by) + far(by, to)) / stroke.tip.step().max(768)).clamp(1, 64);
        for at in 1..=count {
            let rest = count - at;
            let side = |from: i32, by: i32, to: i32| ((i64::from(from) * rest * rest + 2 * i64::from(by) * rest * at + i64::from(to) * at * at) / (count * count)) as i32;
            self.reach((side(from.0, by.0, to.0), side(from.1, by.1, to.1)), before + (i64::from(press - before) * at / count) as i32);
        }
    }
    /// Zieht den Strich gerade bis hierhin.
    fn reach(&mut self, to: Place, press: i32) {
        let turns = self.turns();
        let size = self.stack.size;
        let Some(Live { work: Work::Stroke(stroke), .. }) = &mut self.live else { return };
        let mut pool = Pool { inks: &mut stroke.ink, size };
        let areas: Vec<Rect> = turns.iter().map(|turn| stroke.tip.line(&mut pool, turn, stroke.last, (to, press))).collect();
        stroke.last = (to, press);
        areas.iter().for_each(|area| self.settle(area));
    }
    /// Legt den Strich in dieser Fläche auf das, was vorher auf der Ebene war.
    fn settle(&mut self, area: &Rect) {
        let (lines, wide) = (self.spots(area).collect::<Vec<_>>(), self.stack.size.0 as usize);
        let Some(Live { work: Work::Stroke(stroke), before, touched }) = &mut self.live else { return };
        let layer = &mut self.stack.layers[self.stack.now];
        let (locked, kind, strong) = (layer.locked, &stroke.tip.kind, stroke.tip.kind.strong as u32 * 255 / 1000);
        let inks = Rc::make_mut(&mut layer.inks);
        for line in lines {
            let y = (line.start / wide) as i32;
            for at in line {
                let new = stroke.ink[at];
                let old = before[at];
                inks[at] = if new == 0 { old } else {
                    let new = faded(faded(new, self.grain.left((at % wide) as i32, y, kind.grain)), strong);
                    if stroke.erase { faded(old, 255 - (new >> 24)) } else if locked { atop(old, new) } else if kind.wet { blend(Mode::Darken, old, new) } else { over(old, new) }
                };
            }
        }
        *touched = touched.join(area);
        self.compose(area);
    }
    /// Die Maus oder der Stift ist weiter. Ohne `press` ergibt er sich aus dem Tempo.
    pub fn drag(&mut self, to: Place, press: Option<i32>) {
        let Some(live) = &mut self.live else { return };
        match &mut live.work {
            Work::Stroke(stroke) => {
                if stroke.fixed || stroke.mouse == to {
                    return;
                }
                let gone = far(stroke.mouse, to) as i32;
                let keep = i64::from(stroke.smooth) * 88 / 100;
                let side = |soft: i64, to: i32| soft + (i64::from(to) * 256 - soft) * (100 - keep) / 100;
                stroke.soft = (side(stroke.soft.0, to.0), side(stroke.soft.1, to.1));
                let press = press.unwrap_or_else(|| stroke.last.1 + ((1000 - gone.min(1 << 20) * 10 / 141).max(300) - stroke.last.1) * 18 / 100);
                (stroke.mouse, live.touched) = (to, live.touched);
                stroke.points.push(to);
                let at = ((stroke.soft.0 >> 8) as i32, (stroke.soft.1 >> 8) as i32);
                let knee = core::mem::replace(&mut stroke.knee, at);
                if stroke.tip.kind.form == crate::brush::Form::Blocks {
                    return self.reach(at, press);
                }
                self.bend(knee, ((knee.0 + at.0) / 2, (knee.1 + at.1) / 2), press);
            }
            Work::Smear { .. } => self.pull(to),
            Work::Move { from } => {
                let by = (to.0 - from.0 + 128 >> 8, to.1 - from.1 + 128 >> 8);
                self.renew(|before, inks, size| {
                    let (wide, all) = (size.0 as usize, Rect::new(0, 0, size.0, size.1));
                    let seen = all.moved(by.0, by.1).meet(&all);
                    for y in seen.top..seen.bottom {
                        let (to, from) = (y as usize * wide + seen.left as usize, (y - by.1) as usize * wide + (seen.left - by.0) as usize);
                        inks[to..to + seen.width() as usize].copy_from_slice(&before[from..from + seen.width() as usize]);
                    }
                });
            }
            Work::Gradient { from, to: end, color } => {
                *end = to;
                let (from, color, locked) = (*from, *color, self.layer().locked);
                let (dx, dy) = (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
                let whole = (dx * dx + dy * dy).max(1);
                self.renew(|before, inks, size| for (at, ink_at) in inks.iter_mut().enumerate() {
                    let (x, y) = ((at % size.0 as usize) as i64 * 256 + 128, (at / size.0 as usize) as i64 * 256 + 128);
                    let part = ((x - i64::from(from.0)) * dx + (y - i64::from(from.1)) * dy) * 255 / whole;
                    let new = ink(color, 255 - part.clamp(0, 255) as u32);
                    *ink_at = if locked { atop(before[at], new) } else { over(before[at], new) };
                });
            }
            Work::Shape { to: end, .. } => {
                *end = to;
                self.outline();
            }
        }
    }
    /// Rechnet die ganze Ebene neu aus dem, was vorher da war.
    fn renew(&mut self, work: impl FnOnce(&[Ink], &mut [Ink], (i32, i32))) {
        let (size, all) = (self.stack.size, self.bounds());
        let Some(live) = &mut self.live else { return };
        live.touched = all;
        let mut inks = vec![0; live.before.len()];
        work(&live.before, &mut inks, size);
        self.stack.layers[self.stack.now].inks = Rc::new(inks);
        self.compose(&all);
    }
    fn pull(&mut self, to: Place) {
        let size = self.stack.size;
        let Some(Live { work: Work::Smear { radius, last, liquid }, touched, .. }) = &mut self.live else { return };
        let (radius, from, liquid) = (*radius, *last, *liquid);
        *last = to;
        let count = ((far(from, to) + (radius * 16 / 100).max(128) - 1) / (radius * 16 / 100).max(128)).min(2000);
        let layer = &mut self.stack.layers[self.stack.now];
        let (locked, inks, bounds) = (layer.locked, Rc::make_mut(&mut layer.inks), Rect::new(0, 0, size.0, size.1));
        let place = |at: i64| (from.0 + ((i64::from(to.0) - i64::from(from.0)) * at / count.max(1)) as i32, from.1 + ((i64::from(to.1) - i64::from(from.1)) * at / count.max(1)) as i32);
        let (inner, reach, mut area) = (if liquid { radius * 45 / 100 } else { 0 }, (radius >> 8) as i32 + 1, Rect::default());
        let mut taken = Vec::new();
        for at in 0..count {
            let (a, b) = (place(at), place(at + 1));
            let (x, y) = (b.0 >> 8, b.1 >> 8);
            let by = (x - (a.0 >> 8), y - (a.1 >> 8));
            if by == (0, 0) {
                continue;
            }
            let here = Rect::new(x - reach, y - reach, x + reach + 1, y + reach + 1).meet(&bounds);
            taken.clear();
            for v in here.top..here.bottom {
                taken.extend((here.left..here.right).map(|u| {
                    let (u, v) = (u - by.0, v - by.1);
                    if bounds.contains(u, v) { inks[v as usize * size.0 as usize + u as usize] } else { 0 }
                }));
            }
            let mut from = taken.iter();
            for v in here.top..here.bottom {
                for (u, &new) in (here.left..here.right).zip(&mut from) {
                    let away = root(i64::from(u - x).pow(2) * 65536 + i64::from(v - y).pow(2) * 65536);
                    let part = ((radius - away) * 255 / (radius - inner).max(1)).clamp(0, 255) as u32 * if liquid { 242 } else { 128 } / 255;
                    let cell = &mut inks[v as usize * size.0 as usize + u as usize];
                    // Beides anteilig, so wandert auch Durchsichtiges mit.
                    *cell = if locked { atop(*cell, faded(new, part)) } else { faded(*cell, 255 - part) + faded(new, part) };
                }
            }
            area = area.join(&here);
        }
        *touched = touched.join(&area);
        self.compose(&area);
    }
    /// Nimmt zurück, was der Zug bis eben geändert hat.
    fn lift(&mut self) {
        let Some(area) = self.live.as_mut().map(|live| core::mem::take(&mut live.touched)).filter(|area| !area.is_empty()) else { return };
        let lines: Vec<_> = self.spots(&area).collect();
        let Some(live) = &self.live else { return };
        let inks = Rc::make_mut(&mut self.stack.layers[self.stack.now].inks);
        lines.into_iter().for_each(|line| inks[line.clone()].copy_from_slice(&live.before[line]));
        self.compose(&area);
    }
    pub fn cancel(&mut self) {
        self.lift();
        self.live = None;
    }
    fn outline(&mut self) {
        self.lift();
        let (turns, bounds) = (self.turns(), self.bounds());
        let Some(Live { work: Work::Shape { shape, from, to, color, wide }, .. }) = &self.live else { return };
        let (shape, a, b, color, wide) = (*shape, *from, *to, *color, *wide);
        let head = (2560 + i64::from(wide) * 24 / 10).min(far(a, b));
        let all: Vec<(Rect, Cover)> = turns.iter().map(|turn| {
            let mut tip = None;
            let line = match shape {
                Shape::Line => vec![a, b],
                Shape::Arrow => {
                    let long = far(a, b).max(1);
                    let (x, y) = (i64::from(b.0 - a.0) * 4096 / long, i64::from(b.1 - a.1) * 4096 / long);
                    let corner = |side: i64| (b.0 + ((-3555 * x - side * 2034 * y) / 4096 * head / 4096) as i32, b.1 + ((side * 2034 * x - 3555 * y) / 4096 * head / 4096) as i32);
                    tip = Some([b, corner(1), corner(-1), b].map(|at| turn.place(at)));
                    vec![a, (b.0 - (x * head * 7 / 40960) as i32, b.1 - (y * head * 7 / 40960) as i32)]
                }
                Shape::Frame => frame(a, b, 6 << 8),
                Shape::Ellipse => ellipse(((a.0 + b.0) / 2, (a.1 + b.1) / 2), (i64::from((a.0 - b.0).abs()) / 2, i64::from((a.1 - b.1).abs()) / 2)),
            };
            let line: Vec<Place> = line.into_iter().map(|at| turn.place(at)).collect();
            let area = around(&line, wide).join(&tip.map_or(Rect::default(), |tip| around(&tip, 512))).meet(&bounds);
            let mut cover = Cover::new(area);
            if !area.is_empty() {
                cover.line(&line, wide, false);
                if let Some(tip) = tip {
                    let mut path = Path::default();
                    path.polygon(tip[..3].iter().copied());
                    cover.path(path);
                    cover.line(&tip, 512, false);
                }
            }
            (area, cover)
        }).collect();
        for (area, cover) in all {
            self.put(&area, &cover.values, color);
            if let Some(live) = &mut self.live {
                live.touched = live.touched.join(&area);
            }
        }
    }
    /// Legt eine Farbe auf die gewählte Ebene, so stark wie `cover` es sagt.
    fn put(&mut self, area: &Rect, cover: &[u8], color: Color) {
        let lines: Vec<_> = self.spots(area).collect();
        let layer = &mut self.stack.layers[self.stack.now];
        let (locked, inks) = (layer.locked, Rc::make_mut(&mut layer.inks));
        for (line, cover) in lines.into_iter().zip(cover.chunks(area.width().max(1) as usize)) {
            for (to, &cover) in inks[line].iter_mut().zip(cover).filter(|one| *one.1 > 0) {
                let new = ink(color, cover.into());
                *to = if locked { atop(*to, new) } else { over(*to, new) };
            }
        }
        self.compose(area);
    }
    /// Wer am Ende einer Form kurz stillhält, bekommt sie sauber: Linie, Rechteck oder Ellipse.
    pub fn straighten(&mut self) -> bool {
        let Some(Live { work: Work::Stroke(stroke), .. }) = &mut self.live else { return false };
        if stroke.fixed || stroke.erase || stroke.points.len() < 8 || stroke.tip.kind.form == crate::brush::Form::Blocks {
            return false;
        }
        let line = clean(&stroke.points);
        (stroke.fixed, stroke.last) = (true, (line[0], 800));
        stroke.ink.fill(0);
        self.lift();
        line[1..].iter().for_each(|&to| self.reach(to, 800));
        true
    }
    pub fn finish(&mut self) {
        if let Some(Live { work: Work::Stroke(stroke), .. }) = &self.live {
            if !stroke.fixed && stroke.points.len() > 1 {
                let (knee, to, press) = (stroke.knee, stroke.mouse, 250.min(stroke.last.1));
                self.bend(knee, to, press);
            }
        }
        let Some(live) = self.live.take() else { return };
        let area = live.touched.meet(&self.bounds());
        if area.is_empty() {
            return;
        }
        let mut old = Vec::with_capacity(area.width() as usize * area.height() as usize);
        self.spots(&area).for_each(|line| old.extend_from_slice(&live.before[line]));
        self.done(Step::Part(self.stack.now, area, old));
    }
    pub fn fill(&mut self, color: Color, at: Place) {
        let at = (at.0 >> 8, at.1 >> 8);
        if !self.bounds().contains(at.0, at.1) {
            return;
        }
        let (size, now, locked) = (self.stack.size, self.stack.now, self.layer().locked);
        self.change(|stack| change::fill(&mut Rc::make_mut(&mut stack.layers[now].inks)[..], size, at, |old| if locked { atop(old, ink(color, 255)) } else { ink(color, 255) }));
    }
    /// Schreibt eine Zeile auf die gewählte Ebene, `x` und `y` sind ihre linke obere Ecke.
    pub fn write(&mut self, cache: &mut TextCache, text: &str, size: i32, (x, y): (i32, i32), color: Color) {
        let area = Rect::sized(x - size, y - size / 2, BOLD.width(text, size) + 2 * size, BOLD.line(size) + size).meet(&self.bounds());
        if area.is_empty() || text.trim().is_empty() {
            return;
        }
        // Weiß auf Schwarz sagt, wie sehr die Schrift jeden Punkt bedeckt.
        let Some(mut image) = Surface::new(area.width(), area.height(), 0) else { return };
        Canvas::new(&mut image).text(cache, &BOLD, size, x - area.left, y - area.top, text, 0xff_ffff);
        let cover: Vec<u8> = (0..area.height()).flat_map(|y| image.read(y).iter().map(|&pixel| (pixel >> 8) as u8).collect::<Vec<_>>()).collect();
        self.start(Work::Move { from: (0, 0) });
        self.put(&area, &cover, color);
        if let Some(live) = &mut self.live {
            live.touched = area;
        }
        self.finish();
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }
    /// Zeigt einen Filter, ohne ihn schon zu übernehmen.
    pub fn set_filter(&mut self, filter: Filter) {
        if self.filter != filter {
            self.filter = filter;
            self.preview = (filter != PLAIN).then(|| change::filtered(&self.layer().inks, self.stack.size.0 as usize, &filter));
            self.compose(&self.bounds());
        }
    }
    pub fn take_filter(&mut self) {
        if let Some(preview) = self.preview.take() {
            self.filter = PLAIN;
            let now = self.stack.now;
            self.change(|stack| stack.layers[now].inks = Rc::new(preview));
        }
    }
    pub fn cut_out(&mut self) {
        let (size, now) = (self.stack.size, self.stack.now);
        self.change(|stack| change::cut_out(&mut Rc::make_mut(&mut stack.layers[now].inks)[..], size));
    }

    /// Eine leere Ebene über der gewählten
    pub fn add(&mut self) {
        let count = self.flat.len();
        self.change(|stack| {
            let name = (stack.layers.len() + 1..).map(|at| alloc::format!("Ebene {at}")).find(|name| stack.layers.iter().all(|layer| layer.name != *name)).unwrap_or_default();
            stack.now += 1;
            stack.layers.insert(stack.now, Layer::new(name, vec![0; count]));
        });
    }
    pub fn double(&mut self, at: usize) {
        self.change(|stack| {
            let copy = Layer { name: alloc::format!("{} 2", stack.layers[at].name), ..stack.layers[at].clone() };
            stack.now = at + 1;
            stack.layers.insert(at + 1, copy);
        });
    }
    pub fn remove(&mut self, at: usize) {
        if self.stack.layers.len() > 1 {
            self.change(|stack| {
                stack.layers.remove(at);
                stack.now = at.saturating_sub(1);
            });
        }
    }
    /// Tauscht eine Ebene mit der darüber oder darunter.
    pub fn raise(&mut self, at: usize, up: bool) {
        let other = if up { at + 1 } else { at.wrapping_sub(1) };
        if other < self.stack.layers.len() {
            self.change(|stack| {
                stack.layers.swap(at, other);
                stack.now = other;
            });
        }
    }
    /// Legt eine Ebene auf die darunter.
    pub fn merge(&mut self, at: usize) {
        if at == 0 {
            return;
        }
        let size = self.stack.size;
        self.change(|stack| {
            let top = stack.layers.remove(at);
            let under = &stack.layers[at - 1];
            // Allein zusammengerechnet kommt dasselbe heraus wie im ganzen Bild.
            let two = Painting::new(size, vec![Layer { shown: true, strong: 100, mode: Mode::Normal, clipped: false, ..under.clone() }, top]);
            stack.layers[at - 1].inks = Rc::new(two.flat);
            stack.now = at - 1;
        });
    }
    pub fn set(&mut self, at: usize, work: impl FnOnce(&mut Layer)) {
        self.change(|stack| work(&mut stack.layers[at]));
    }
    /// Der Regler ist noch in Bewegung, dafür gibt es keinen eigenen Schritt.
    pub fn set_strong(&mut self, strong: u32) {
        let now = self.stack.now;
        if self.stack.layers[now].strong != strong {
            self.stack.layers[now].strong = strong;
            self.version += 1;
            self.compose(&self.bounds());
        }
    }

    /// Der Regler ist losgelassen. `old` galt, bevor ihn jemand zog.
    pub fn keep_strong(&mut self, old: u32) {
        let now = self.stack.now;
        if self.stack.layers[now].strong != old {
            let mut before = self.stack.clone();
            before.layers[now].strong = old;
            self.done(Step::All(before));
        }
    }

    fn change_all(&mut self, size: (i32, i32), work: impl Fn(&[Ink]) -> Vec<Ink>) {
        self.change(|stack| {
            stack.size = size;
            stack.layers.iter_mut().for_each(|layer| layer.inks = Rc::new(work(&layer.inks)));
        });
    }
    pub fn mirror(&mut self, across: bool, down: bool) {
        let size = self.stack.size;
        self.change_all(size, |inks| {
            let mut out = Vec::with_capacity(inks.len());
            let lines = inks.chunks(size.0 as usize);
            let mut add = |line: &[Ink]| if across { out.extend(line.iter().rev()) } else { out.extend(line) };
            if down { lines.rev().for_each(&mut add) } else { lines.for_each(&mut add) }
            out
        });
    }
    /// Eine Vierteldrehung nach rechts
    pub fn turn(&mut self) {
        let (wide, high) = self.stack.size;
        self.change_all((high, wide), |inks| (0..wide).flat_map(|x| (0..high).rev().map(move |y| (x, y))).map(|(x, y)| inks[y as usize * wide as usize + x as usize]).collect());
    }
    pub fn crop(&mut self, area: &Rect) {
        let area = area.meet(&self.bounds());
        if area.is_empty() || area == self.bounds() {
            return;
        }
        let lines: Vec<_> = self.spots(&area).collect();
        self.change_all((area.width(), area.height()), |inks| lines.iter().flat_map(|line| &inks[line.clone()]).copied().collect());
    }
    pub fn resize(&mut self, size: (i32, i32), sharp: bool) {
        let old = self.stack.size;
        if size != old && size.0 > 0 && size.1 > 0 && size.0 <= LARGEST && size.1 <= LARGEST {
            self.change_all(size, |inks| change::resized(inks, old, size, sharp));
        }
    }
    /// Ist an diesem Bild überhaupt etwas durchsichtig?
    pub fn is_clear(&self) -> bool {
        self.flat.iter().any(|&ink| channels(ink)[0] < 255)
    }
}
fn ellipse(middle: Place, (wide, high): (i64, i64)) -> Vec<Place> {
    let steps = (root(wide.max(high)) / 2).clamp(48, 400);
    (0..=steps).map(|at| grafik::around(at * TURN / steps, 4096)).map(|(x, y)| (middle.0 + (x * wide >> 12) as i32, middle.1 + (y * high >> 12) as i32)).collect()
}
/// Was der Zug werden sollte. Endet er nicht nahe am Anfang, ist er eine Linie.
fn clean(points: &[Place]) -> Vec<Place> {
    let (first, last) = (points[0], points[points.len() - 1]);
    let long: i64 = points.windows(2).map(|two| far(two[0], two[1])).sum();
    if far(first, last) * 4 > long {
        return vec![first, last];
    }
    let side = |pick: fn(&Place) -> i32| (points.iter().map(pick).min().unwrap_or(0), points.iter().map(pick).max().unwrap_or(0));
    let (x, y) = (side(|at| at.0), side(|at| at.1));
    let middle = ((x.0 + x.1) / 2, (y.0 + y.1) / 2);
    let (mut wide, mut high) = (i64::from(x.1 - x.0).max(2) / 2, i64::from(y.1 - y.0).max(2) / 2);
    // Wie weit jede Stelle von der Ellipse und wie weit sie vom Rechteck weg ist
    let (mut round, mut square) = (0, 0);
    for at in points {
        let (u, v) = (i64::from(at.0 - middle.0) * 1024 / wide, i64::from(at.1 - middle.1) * 1024 / high);
        round += (root(u * u + v * v) - 1024).abs();
        square += (u.abs().max(v.abs()) - 1024).abs();
    }
    if (wide - high).abs() * 100 < 14 * wide.max(high) {
        wide = (wide + high) / 2;
        high = wide;
    }
    if square < round {
        let (a, b) = ((wide as i32), (high as i32));
        [(-a, -b), (a, -b), (a, b), (-a, b), (-a, -b)].iter().map(|by| (middle.0 + by.0, middle.1 + by.1)).collect()
    } else {
        ellipse(middle, (wide, high))
    }
}
