// SPDX-License-Identifier: GPL-2.0-or-later
//! Abbild von Sperrbild und Anmelden, mit denselben Teilen gezeichnet wie das echte. Die Seite „Sperrbild“ und der Editor zeigen es.
use crate::{accounts::{self, Accounts}, lock, taskbar, tint, wallpaper};
use alloc::{rc::Rc, string::String, vec::Vec};
use grafik::{mix, png::Picture, scene::{self, way, way_width, Crew, Edge, Scene, FIELD, FIELD_DOWN, GO, INSIDE, LABEL, NAME, POWER, ROW, WAYS}, sign::{self, sign}, theme::*, Canvas, Color, Path, Pixels, Rect, Soft, Surface, TextCache, BOLD, NORMAL};
use nt::account::FACE_SIDE;

pub const ELSE: &str = "Jemand anderes";
const VIEW_ALL: u32 = 0;
const VIEW_NONE: u32 = 2;

/// Die Konten mit ihren Bildern
#[derive(Default)]
pub struct People {
    pub accounts: Accounts,
    /// Bild in der Größe, in der es zuletzt gebraucht wurde, leer = hat keins
    faces: Vec<((u32, i32), Vec<Color>)>,
}
impl People {
    pub fn read() -> Self {
        People { accounts: Accounts::read(), faces: Vec::new() }
    }
    pub fn crew(&self) -> Crew {
        self.crew_of(self.accounts.own().map_or("", |own| &own.name))
    }
    /// Wer beim Anmelden dasteht, wenn dieser Name gewählt ist. Genauso rechnet der Kernel.
    pub fn crew_of(&self, name: &str) -> Crew {
        if self.accounts.view == VIEW_NONE {
            return Crew { name: BOLD.width("Anmelden", NAME), named: true, ..Crew::default() };
        }
        let (all, others) = (self.accounts.view == VIEW_ALL, self.accounts.list.len() as i32 - 1);
        Crew { name: BOLD.width(name, NAME), named: false, others: if all { others.max(0) } else { 0 }, else_wide: if all || others < 1 { 0 } else { NORMAL.width(ELSE, 16) + 12 }, below: if self.accounts.pin.is_some() { WAYS.2 } else { 0 } }
    }
    fn face(&mut self, id: u32, side: i32) -> &[Color] {
        let at = self.faces.iter().position(|face| face.0 == (id, side)).unwrap_or_else(|| {
            let pixels = accounts::face(id).map(|pixels| pixels.into_iter().map(|pixel| pixel | 0xff00_0000).collect());
            let pixels = pixels.map(|pixels| grafik::cover(&Picture { width: FACE_SIDE as i32, height: FACE_SIDE as i32, pixels }, side, side));
            self.faces.push(((id, side), pixels.unwrap_or_default()));
            self.faces.len() - 1
        });
        &self.faces[at].1
    }
    /// Bild eines Kontos oder sein Anfangsbuchstabe
    fn draw(&mut self, canvas: &mut Canvas, cache: &mut TextCache, (left, top): (i32, i32), side: i32, (id, name): (u32, &str), light: bool, large: bool) {
        let area = Rect::sized(left, top, side, side);
        let real = canvas.scale().rect(&area);
        let wide = real.width().max(real.height());
        let pixels = self.face(id, wide);
        if !pixels.is_empty() {
            return stamp(canvas, &real, wide, pixels, (wide, wide));
        }
        let middle = ((2 * left + side) * 128, (2 * top + side) * 128);
        let color = match (light, large) {
            (true, true) => {
                canvas.rounded(&area, side / 2, tint().map_or(ACCENT, grafik::readable));
                ON_ACCENT
            }
            (false, true) => {
                canvas.rounded(&area, side / 2, 0xffffff);
                tint().map_or(ACCENT, grafik::readable)
            }
            (true, false) => {
                canvas.field(&area, side / 2, BORDER, SURFACE);
                ACCENT
            }
            (false, false) => {
                canvas.dot(middle, side * 128, 0xffffff, 56);
                0xffffff
            }
        };
        let (first, size) = (name.chars().next().unwrap_or(' ').to_uppercase().collect::<String>(), side * 34 / 76);
        canvas.text(cache, &BOLD, size, left + (side - BOLD.width(&first, size)) / 2, top + (side - BOLD.line(size)) / 2, &first, color);
    }
}
/// Legt ein fertiges Bild mit runden Ecken hin. Alles in echten Punkten
pub fn stamp(canvas: &mut Canvas, real: &Rect, radius: i32, pixels: &[Color], (width, height): (i32, i32)) {
    let mut path = Path::default();
    path.rounded(*real, radius, radius);
    let canvas = &mut canvas.real();
    let mask = path.fill(&canvas.visible());
    if pixels.len() < (width * height) as usize || width < 1 || height < 1 {
        return;
    }
    canvas.rows(&mask.bounds, |y, first, row| {
        let line = &pixels[((y - real.top).clamp(0, height - 1) * width) as usize..][..width as usize];
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        for ((x, pixel), &cover) in (first..).zip(row).zip(cover) {
            *pixel = mix(*pixel, line[(x - real.left).clamp(0, width - 1) as usize], cover.into());
        }
    });
}

/// Alles, was hinter Ring und Uhr liegt
pub struct Back {
    key: String,
    login: bool,
    pub image: Surface,
    soft: Rc<Soft>,
    pub light: bool,
}
impl Back {
    /// Legt den Schleier über den Hintergrund. `soft` ist derselbe Hintergrund, weichgezeichnet. `None`, wenn der Speicher nicht reicht.
    pub fn new(key: &str, ground: &Surface, soft: Rc<Soft>, scene: &Scene) -> Option<Self> {
        let size = ground.bounds();
        let mut image = Surface::new(size.right, size.bottom, 0)?;
        (0..size.bottom).for_each(|y| image.row(y).copy_from_slice(ground.read(y)));
        let light = light(ground, scene);
        scene.veil(&mut Canvas::new(&mut image), light);
        Some(Back { key: key.into(), login: scene.part.veil > 512, soft, image, light })
    }
    pub fn is_for(&self, key: &str, login: bool, size: (i32, i32)) -> bool {
        self.key == key && self.login == login && (self.image.bounds().right, self.image.bounds().bottom) == size
    }
    pub fn onto(&self, canvas: &mut Canvas) {
        let area = self.image.bounds();
        canvas.real().rows(&area, |y, first, row| row.copy_from_slice(&self.image.read(y)[first as usize..][..row.len()]));
    }
}
/// Ist es dort hell, wo Uhr und Anmelden stehen? Für beide zusammen, damit die Farbe auf dem Weg dazwischen nicht springt
fn light(ground: &Surface, scene: &Scene) -> bool {
    use grafik::scene::Stand;
    let at = |part: i32| Scene { part: Stand::all(part), ..*scene }.places();
    grafik::is_light(ground, &scene.scale.rect(&at(0).clock).join(&scene.scale.rect(&scene.written())))
}

/// Ring, Uhr, Datum und beim Anmelden alles dafür. `canvas` zeichnet im Maßstab von `scene`.
pub fn front(canvas: &mut Canvas, cache: &mut TextCache, scene: &Scene, back: &Back, people: &mut People) {
    if let Some(ring) = scene.places().ring {
        ring.draw(&mut canvas.real(), &back.soft, back.light, 255);
    }
    let [clock, date] = scene.shown();
    if clock > 0 {
        scene.clock(canvas, cache, back.light);
    }
    if date > 0 {
        scene.date(canvas, cache, back.light);
    }
    if scene.part.veil > 512 {
        login(canvas, cache, scene, people, back);
    }
}
/// So steht der Benutzer beim Anmelden da, Maße wie im Kernel
fn login(canvas: &mut Canvas, cache: &mut TextCache, scene: &Scene, people: &mut People, back: &Back) {
    let light = back.light;
    let (fixed, (ink, quiet), accent) = (scene.places().fixed, Scene::inks(light), tint().map_or(ACCENT, grafik::readable));
    let named = scene.crew.named;
    let own = people.accounts.own().cloned();
    let (id, name, secret) = own.map_or((0, String::new(), true), |own| (own.id, own.name, own.secret));
    let ((left, top), side) = (fixed.person, fixed.face);
    if named {
        scene::pale(canvas, &Rect::sized(left, top, side, side), side / 2, if light { 0xffffff } else { 0xe8e6ee }, if light { 200 } else { 46 });
        sign(canvas, sign::PERSON, left + side / 4, top + side / 4, side / 2, ink);
    } else {
        people.draw(canvas, cache, (left, top), side, (id, &name), light, true);
    }
    let name = if named { "Anmelden" } else { &name };
    let wide = BOLD.width(name, NAME).min(fixed.name);
    canvas.text_within(cache, &BOLD, NAME, (left + (side - wide) / 2).clamp(12, (scene.size.0 - 12 - wide).max(12)), top + side + side / 6 + 8, fixed.name, name, ink);
    let (left, top) = fixed.input;
    let down = top + FIELD_DOWN[usize::from(named)];
    let area = Rect::sized(left, down, FIELD.0, FIELD.1);
    let pin = scene.crew.below > 0 && !named;
    if named {
        canvas.text(cache, &NORMAL, 15, left + 22, top - LABEL, "Benutzername", quiet);
        scene::glass_field(canvas, Some(&back.soft), &Rect::sized(left, top, FIELD.0, FIELD.1), light, Edge::Focus);
        canvas.text(cache, &NORMAL, 15, left + 22, down - LABEL, "Kennwort", quiet);
    }
    if named || secret {
        scene::glass_field(canvas, Some(&back.soft), &area, light, if named { Edge::Quiet } else { Edge::Focus });
        let inside = |at: i32| Rect::sized(area.right - INSIDE.1 - INSIDE.0 - at * (INSIDE.0 + 4), area.top + INSIDE.1, INSIDE.0, INSIDE.0);
        let taken = if pin {
            scene::round(canvas, &inside(0), sign::PIN, light, false, false);
            0
        } else {
            scene::round(canvas, &inside(1), sign::EYE, light, false, false);
            scene::round(canvas, &inside(0), sign::FORWARD, light, true, false);
            2 * (INSIDE.0 + 4)
        };
        let text = if pin { "PIN eingeben" } else { "Kennwort eingeben" };
        canvas.text(cache, &NORMAL, 17, left + (FIELD.0 - taken - NORMAL.width(text, 17)) / 2, down + (FIELD.1 - NORMAL.line(17)) / 2, text, mix(ink, if light { 0xffffff } else { 0x2a2e59 }, 70));
    } else {
        canvas.rounded(&Rect::sized(left + (FIELD.0 - GO) / 2, down, GO, FIELD.1), FIELD.1 / 2, accent);
        canvas.text(cache, &BOLD, 17, left + (FIELD.0 - BOLD.width("Anmelden", 17)) / 2, down + (FIELD.1 - BOLD.line(17)) / 2, "Anmelden", ON_ACCENT);
    }
    if scene.crew.below > 0 {
        let ways = [(sign::PIN, "PIN"), (sign::KEYBOARD, "Kennwort")];
        let mut left = left + (FIELD.0 - 8 - ways.iter().map(|way| way_width(way.1)).sum::<i32>()) / 2;
        for (at, (strokes, name)) in ways.into_iter().enumerate() {
            let area = Rect::sized(left, down + FIELD.1 + WAYS.0, way_width(name), WAYS.1);
            way(canvas, cache, &area, (strokes, name), (at == 0, false), light, accent);
            left = area.right + 8;
        }
    }
    let (left, top) = fixed.list;
    if scene.crew.else_wide > 0 {
        canvas.text(cache, &NORMAL, 16, left, top + (36 - NORMAL.line(16)) / 2, ELSE, quiet);
    }
    let others: Vec<(u32, String)> = people.accounts.list.iter().skip(1).take(fixed.rows.max(0) as usize).map(|other| (other.id, other.name.clone())).collect();
    for ((id, name), row) in others.iter().zip(0..) {
        let top = top + ROW * row;
        people.draw(canvas, cache, (left, top + 6), 48, (*id, name), light, false);
        canvas.text_within(cache, &NORMAL, 17, left + 62, top + 2 + (56 - NORMAL.line(17)) / 2, fixed.wide - 70, name, ink);
    }
    sign(canvas, sign::MORE, fixed.power.0 + (POWER - 20) / 2, fixed.power.1 + (POWER - 20) / 2, 20, ink);
}
/// Der Schreibtisch: nur die Leiste, so groß wie in echt
pub fn desk(canvas: &mut Canvas, (width, height): (i32, i32)) {
    crate::preview::bar(canvas, &bar_room(width, height), taskbar::look(), taskbar::thick(), true);
}
fn bar_room(width: i32, height: i32) -> Rect {
    Rect::new(BAR_BESIDE, BAR_BELOW, width - BAR_BESIDE, height - BAR_BELOW)
}
pub fn bar_area(width: i32, height: i32) -> Rect {
    crate::preview::bar_area(&bar_room(width, height), taskbar::look(), taskbar::thick())
}
/// Hintergrund in echten Punkten, für den Schreibtisch oder das Sperren
pub fn ground(key: &str, lock: bool, (width, height): (i32, i32)) -> Option<Surface> {
    if lock {
        return lock::base(key, width, height);
    }
    let mut image = Surface::new(width, height, 0)?;
    lock::copy(&mut image, &wallpaper::picture(key, width, height)?);
    Some(image)
}
