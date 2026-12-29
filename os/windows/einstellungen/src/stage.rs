// SPDX-License-Identifier: GPL-2.0-or-later
//! Abbild von Sperrbild und Anmelden, mit denselben Teilen gezeichnet wie das echte. Die Seite „Sperrbild“ und der Editor zeigen es.
use crate::{accounts::{self, Accounts}, lock, taskbar, tint, wallpaper};
use alloc::{rc::Rc, string::String, vec::Vec};
use grafik::{mix, png::Picture, scene::{way, way_width, Crew, Scene, FACE, FIELD, FIELD_DOWN, POWER, ROW, WAYS}, sign::{self, sign}, theme::*, Canvas, Color, Path, Pixels, Rect, Soft, Surface, TextCache, BOLD, NORMAL};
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
            return Crew { name: BOLD.width("Anmelden", 32), named: true, ..Crew::default() };
        }
        let (all, others) = (self.accounts.view == VIEW_ALL, self.accounts.list.len() as i32 - 1);
        Crew { name: BOLD.width(name, 32), named: false, others: if all { others.max(0) } else { 0 }, else_wide: if all || others < 1 { 0 } else { NORMAL.width(ELSE, 16) + 12 }, below: if self.accounts.pin.is_some() { WAYS.2 } else { 0 } }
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
                canvas.rounded(&area, side / 2, grafik::accent(tint()));
                ON_ACCENT
            }
            (false, true) => {
                canvas.rounded(&area, side / 2, 0xffffff);
                grafik::accent(tint())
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
    let (first, last) = (at(0), at(1024));
    let login = if last.fixed.usual { last.clock } else { Rect::sized(last.fixed.input.0, last.fixed.input.1, FIELD.0, FIELD_DOWN[0] + FIELD.1) };
    grafik::is_light(ground, &scene.scale.rect(&first.clock).join(&scene.scale.rect(&login)))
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
        login(canvas, cache, scene, people, back.light);
    }
}
/// So steht der Benutzer beim Anmelden da, Maße wie im Kernel
fn login(canvas: &mut Canvas, cache: &mut TextCache, scene: &Scene, people: &mut People, light: bool) {
    let (fixed, (ink, quiet), accent) = (scene.places().fixed, Scene::inks(light), grafik::accent(tint()));
    let named = scene.crew.named;
    let own = people.accounts.own().cloned();
    let (id, name, secret) = own.map_or((0, String::new(), true), |own| (own.id, own.name, own.secret));
    let (left, top) = fixed.person;
    if named {
        canvas.text(cache, &BOLD, 32, left, top - 2, "Anmelden", ink);
    } else {
        people.draw(canvas, cache, (left, top), FACE, (id, &name), light, true);
        canvas.text_within(cache, &BOLD, 32, left + FACE + 20, top + (FACE - BOLD.line(32)) / 2, 560, &name, ink);
    }
    let (left, top) = fixed.input;
    let field = |canvas: &mut Canvas, top: i32| canvas.field(&Rect::sized(left, top, FIELD.0, FIELD.1), CONTROL_RADIUS, CONTROL, SURFACE);
    if named {
        canvas.text(cache, &NORMAL, 15, left, top + 64, "Benutzername", quiet);
        field(canvas, top + 90);
        canvas.text(cache, &NORMAL, 15, left, top + 152, "Kennwort", quiet);
    }
    let down = top + FIELD_DOWN[usize::from(named)];
    if named || secret {
        field(canvas, down);
        sign(canvas, sign::EYE, left + FIELD.0 - 72, down + 12, 20, MUTED);
        canvas.rounded(&Rect::sized(left + FIELD.0 - 40, down + 4, 36, 36), 6, accent);
        sign(canvas, sign::FORWARD, left + FIELD.0 - 32, down + 12, 20, ON_ACCENT);
    } else {
        canvas.rounded(&Rect::sized(left, down, 140, FIELD.1), CONTROL_RADIUS, accent);
        canvas.text(cache, &BOLD, 16, left + (140 - BOLD.width("Anmelden", 16)) / 2, down + (FIELD.1 - BOLD.line(16)) / 2, "Anmelden", ON_ACCENT);
    }
    if scene.crew.below > 0 {
        let mut left = left;
        for (at, (strokes, name)) in [(sign::PIN, "PIN"), (sign::KEYBOARD, "Kennwort")].into_iter().enumerate() {
            let area = Rect::sized(left, down + FIELD.1 + WAYS.0, way_width(name), WAYS.1);
            way(canvas, cache, &area, (strokes, name), (at == 0, false), light, accent);
            left = area.right + 8;
        }
    }
    let (left, top) = fixed.list;
    if scene.crew.else_wide > 0 {
        canvas.text(cache, &NORMAL, 16, left, top - 8 + (36 - NORMAL.line(16)) / 2, ELSE, quiet);
    }
    let others: Vec<(u32, String)> = people.accounts.list.iter().skip(1).take(fixed.rows.max(0) as usize).map(|other| (other.id, other.name.clone())).collect();
    for ((id, name), row) in others.iter().zip(0..) {
        let top = top + ROW * row;
        people.draw(canvas, cache, (left, top), 48, (*id, name), light, false);
        canvas.text_within(cache, &NORMAL, 17, left + 62, top - 4 + (56 - NORMAL.line(17)) / 2, 250, name, ink);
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
