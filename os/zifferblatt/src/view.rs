// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet das ganze Fenster: Grund, Seite, Karteireiter und was sich darüberlegt.
use crate::{paint::{Arc, Palette, Shadow, Ui}, signs, state::{tone_name, tones, Act, Export, Field, Page, State, Typing, DAYS, LAP}, world, HEIGHT, WIDTH};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{around, mix, sign::{self, Stroke}, theme::{CLOSE_COLOR, MAXIMIZE_COLOR, MINIMIZE_COLOR, RESTING_COLOR}, Canvas, Color, Pixels, Rect, Scale, Surface, TextCache, BOLD, NORMAL, TURN};
use uhrwerk::{left_text, long_text, watch_text, Alarm, Timer, PRESETS, SECOND};

const ACCENT: Color = 0x4f6bd8;
const INK: Color = 0x1b1a1f;
/// Mitte und Größe des großen Rings
const RING: ((i32, i32), i32, i32) = ((346, 326), 500, 50);
/// Unten die drei Knöpfe
const BUTTONS: i32 = 660;
/// Dieselben Farben wie im Regenbogen von NyuOS, hier als Kreis
const RAINBOW: [Color; 7] = [0xff4d8d, 0xff9a3c, 0xffd93b, 0x3ddc84, 0x38b6ff, 0x9b5cff, 0xff4d8d];

/// Maßstab und wie weit der Entwurf vom Rand weg ist, in seinen eigenen Punkten
pub fn fit(size: (i32, i32)) -> (Scale, i32, i32) {
    let scale = Scale::small((size.0 * 100 / WIDTH).min(size.1 * 100 / HEIGHT));
    (scale, (scale.from(size.0) - WIDTH).max(0) / 2, (scale.from(size.1) - HEIGHT).max(0) / 2)
}
fn palette(page: Page, dark: bool) -> Palette {
    let night = dark || matches!(page, Page::Alarm | Page::World);
    let (panel, card, text, soft) = if dark { (0x24232c, 0x302f3a, 0xf2f1f5, 0xb0aebb) } else { (0xf5f5fa, 0xffffff, INK, 0x5f6270) };
    if night {
        return Palette { ink: 0xffffff, muted: 196, glass: (0xffffff, 36), glass_hot: (0xffffff, 66), edge: (0xffffff, 48), track: (0xffffff, 31), line: (0xffffff, 40),
            accent: if dark { 0x8197ff } else { ACCENT }, on_accent: if dark { 0x14172b } else { 0xffffff }, shadow: 34, panel, card, text, soft };
    }
    Palette { ink: INK, muted: 176, glass: (0xffffff, 148), glass_hot: (0xffffff, 230), edge: (0xffffff, 90), track: (INK, 20), line: (INK, 23), accent: ACCENT, on_accent: 0xffffff,
        shadow: 30, panel, card, text, soft }
}
/// Bild zu einem Timer. Eigene Namen, in denen eine Vorlage steckt, bekommen ihres.
fn picture(name: &str) -> &'static [Stroke] {
    let name = name.to_lowercase();
    const PICTURES: [(&str, &[Stroke]); 9] = [("pizza", signs::PIZZA), ("tee", signs::TEA), ("nudel", signs::PASTA), ("wäsche", signs::LAUNDRY), ("pause", signs::SOFA),
        ("nickerchen", signs::NAP), ("besprechung", signs::TALK), ("stream", signs::STREAM), ("fokus", signs::HEADPHONES)];
    PICTURES.iter().find(|picture| name.contains(picture.0)).map_or(signs::TIMER, |picture| picture.1)
}
/// Jahr, Monat und Tag aus Sekunden seit 1601
pub fn date(wall: u64) -> (u64, u64, u64) {
    let mut days = wall / 86_400;
    let mut year = 1601;
    let long = |year: u64| if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 366 } else { 365 };
    while days >= long(year) {
        days -= long(year);
        year += 1;
    }
    let mut month = 0;
    let months = [31, long(year) - 337, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while days >= months[month] {
        days -= months[month];
        month += 1;
    }
    (year, month as u64 + 1, days + 1)
}

/// Weiche Farbflecken: Mitte und Reichweite im Entwurf, Farbe
type Spot = ((i32, i32), (i32, i32), Color);
const WARM: ([Spot; 3], Color) = ([((1091, 0), (900, 620), 0xffd7a6), ((0, 275), (800, 760), 0xffc6dc), ((1190, 791), (900, 800), 0xd8d2ff)], 0xfbf6f8);
const FRESH: ([Spot; 3], Color) = ([((372, 0), (900, 700), 0xbdf0dc), ((1215, 731), (900, 800), 0xcfe0ff), ((0, 0), (1, 1), 0)], 0xf5fbf9);
const WARM_NIGHT: ([Spot; 3], Color) = ([((1091, 0), (900, 620), 0x55382c), ((0, 275), (800, 760), 0x4a2742), ((1190, 791), (900, 800), 0x34306b)], 0x17151f);
const FRESH_NIGHT: ([Spot; 3], Color) = ([((372, 0), (900, 700), 0x1b4a41), ((1215, 731), (900, 800), 0x25386b), ((0, 0), (1, 1), 0)], 0x12191c);

fn spots(image: &mut Surface, (spots, base): &([Spot; 3], Color)) {
    let bounds = image.bounds();
    let (wide, high) = (i64::from(bounds.right), i64::from(bounds.bottom));
    // Quadrate der Abstände, eine Reichweite ist 4096
    let part = |at: i64, all: i64, design: i32, middle: i32, reach: i32| {
        let gone = (at * i64::from(design) * 16 / all - i64::from(middle) * 16) * 256 / i64::from(reach);
        gone * gone
    };
    let across: Vec<Vec<i64>> = spots.iter().map(|spot| (0..wide).map(|x| part(x, wide, WIDTH, spot.0 .0, spot.1 .0)).collect()).collect();
    for y in 0..high {
        let down: Vec<i64> = spots.iter().map(|spot| part(y, high, HEIGHT, spot.0 .1, spot.1 .1)).collect();
        for (x, pixel) in image.row(y as i32).iter_mut().enumerate() {
            // Der erste Fleck liegt oben. Gerechnet wird feiner als eine Stufe Farbe und dann gestreut, sonst sähe man Streifen.
            let noise = ((x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77)).wrapping_mul(0xc2b2_ae3d) >> 20;
            let mut sums = [16, 8, 0].map(|shift| i64::from(base >> shift & 255) << 12);
            for at in (0..3).rev() {
                let square = across[at][x] + down[at];
                if square < 4096 * 4096 {
                    let near = 4096 - (square as u64).isqrt() as i64;
                    let color = spots[at].2;
                    for (sum, shift) in sums.iter_mut().zip([16, 8, 0]) {
                        *sum += ((i64::from(color >> shift & 255) << 12) - *sum) * near >> 12;
                    }
                }
            }
            *pixel = sums.iter().fold(0, |all, sum| all << 8 | ((sum + i64::from(noise)) >> 12).clamp(0, 255) as u32);
        }
    }
}
fn copy(to: &mut Surface, from: &Surface) {
    (0..to.bounds().bottom.min(from.bounds().bottom)).for_each(|y| {
        let row = from.read(y);
        to.row(y)[..row.len()].copy_from_slice(row);
    });
}
/// Der Grund der Seite bleibt fertig liegen, bis sich etwas an ihm ändert.
fn ground(state: &mut State, image: &mut Surface) {
    let page = if state.page == Page::New { Page::Timer } else { state.page };
    let key = (page, if page == Page::Alarm { state.hour } else { 0 }, state.dark);
    let size = image.bounds();
    if state.ground.bounds() != size {
        (state.ground, state.grounds) = (Surface::new(size.right, size.bottom, 0).unwrap_or_default(), None);
    }
    // Ohne Speicher dafür geht es direkt ins Bild.
    let spare = state.ground.bounds() == size;
    if !spare || state.grounds != Some(key) {
        let to = if spare { &mut state.ground } else { &mut *image };
        match page {
            Page::Alarm => if !state.land.paint(to, state.hour) {
                spots(to, &WARM_NIGHT);
            },
            Page::Watch => spots(to, if state.dark { &FRESH_NIGHT } else { &FRESH }),
            _ => spots(to, if state.dark { &WARM_NIGHT } else { &WARM }),
        }
        state.grounds = Some(key);
    }
    if spare {
        copy(image, &state.ground);
    }
}

/// Zeichnet in echten Punkten, `image` ist so groß wie das Fenster.
pub fn draw(state: &mut State, image: &mut Surface, cache: &mut TextCache) {
    let size = image.bounds();
    state.size = (size.right, size.bottom);
    let fade = state.fade.now(state.tick);
    if !state.shown && state.fade.goal() > 0 && fade < 4096 {
        if state.old.bounds() != size {
            state.old = Surface::new(size.right, size.bottom, 0).unwrap_or_default();
        }
        if state.old.bounds() == size {
            copy(&mut state.old, image);
        }
    }
    state.step();
    image.set_scale(Scale::ONE);
    if state.page != Page::World {
        ground(state, image);
    }
    let (scale, left, top) = fit(state.size);
    image.set_scale(scale);
    let whole = Rect::sized(-left, -top, scale.covering(size.right) + 1, scale.covering(size.bottom) + 1);
    {
        let mut canvas = Canvas::new(image);
        let mut canvas = canvas.from(left, top);
        let (hot, down, focus) = (state.hot, state.down, state.focus);
        let look = palette(state.page, state.dark);
        if state.page == Page::World {
            world::ground(state, &mut canvas, &whole);
        }
        let mut ui = Ui { canvas: &mut canvas, cache, hits: Vec::new(), hot, down, focus, look };
        match state.page {
            Page::Timer => timer(state, &mut ui),
            Page::New => new_timer(state, &mut ui),
            Page::Alarm => alarm(state, &mut ui),
            Page::Watch => watch(state, &mut ui),
            Page::World => world::draw(state, &mut ui, &whole),
        }
        tabs(state, &mut ui);
        title(state, &mut ui, &whole);
        settings(state, &mut ui, &whole);
        tone_list(state, &mut ui, &whole);
        if let Some(focus) = state.focus {
            if let Some(area) = ui.hits.iter().rev().find(|hit| hit.act == focus).map(|hit| hit.area) {
                let around = area.grown(3);
                ui.plate(&around, around.height().min(around.width()) / 2, (0, 0), (look.accent, 255), None);
                ui.plate(&around.grown(1), around.height().min(around.width()) / 2 + 1, (0, 0), (look.accent, 255), None);
            }
        }
        state.hits = ui.hits;
    }
    image.set_scale(Scale::ONE);
    if state.fade.goal() > 0 && fade < 4096 && state.old.bounds() == size {
        let part = (fade * 255 / 4096) as u32;
        for y in 0..size.bottom {
            image.row(y).iter_mut().zip(state.old.read(y)).for_each(|(new, &old)| *new = mix(old, *new, part));
        }
    } else if state.fade.goal() > 0 {
        (state.fade, state.old) = Default::default();
    }
    state.shown = true;
}

fn title(state: &State, ui: &mut Ui, whole: &Rect) {
    let (ink, middle) = (ui.look.ink, whole.top + 31);
    ui.text(&BOLD, 17, whole.left + 28, middle, "Uhr", ink);
    let right = whole.right;
    let gear = Rect::sized(right - 212, whole.top + 12, 40, 40);
    if ui.is_hot(Act::Gear) {
        let glass = ui.look.glass;
        ui.plate(&gear, 20, glass, (0, 0), None);
    }
    ui.sign(sign::GEAR, (gear.left + 20, gear.top + 20), 27, ink);
    ui.hit(gear, Act::Gear);
    for (at, (act, color)) in [(Act::Minimize, MINIMIZE_COLOR), (Act::Maximize, MAXIMIZE_COLOR), (Act::Close, CLOSE_COLOR)].into_iter().enumerate() {
        let (x, y) = (right - 105 + 39 * at as i32, middle - 1);
        let area = Rect::sized(x - 18, y - 18, 36, 36);
        let color = if state.active { color } else { RESTING_COLOR };
        if ui.hot == Some(act) {
            ui.plate(&area, 11, (color, 60), (0, 0), None);
        }
        match at {
            0 => ui.plate(&Rect::sized(x - 6, y - 1, 13, 3), 1, (color, 255), (0, 0), None),
            1 => {
                ui.plate(&Rect::sized(x - 6, y - 6, 13, 3), 1, (color, 255), (0, 0), None);
                ui.plate(&Rect::sized(x - 6, y + 4, 13, 3), 1, (color, 255), (0, 0), None);
                ui.plate(&Rect::sized(x - 6, y - 6, 3, 13), 1, (color, 255), (0, 0), None);
                ui.plate(&Rect::sized(x + 4, y - 6, 3, 13), 1, (color, 255), (0, 0), None);
            }
            _ => sign::drawn(ui.canvas, signs::CROSS, x - 12, y - 12, 25, color, 24),
        }
        ui.hit(area, act);
    }
}
fn tabs(state: &State, ui: &mut Ui) {
    const TABS: [(&str, &[Stroke]); 4] = [("Timer", signs::COOK), ("Wecker", signs::ALARM), ("Stoppuhr", signs::WATCH), ("Welt", signs::WORLD)];
    let wide = TABS.map(|tab| BOLD.width(tab.0, 16) + 69);
    let all = wide.iter().sum::<i32>() + 14 + 2 * 3;
    let area = Rect::sized((WIDTH - all) / 2, HEIGHT - 90, all, 64);
    ui.glass(&area, 32, None);
    let place = |at: usize| (area.left + 7 + wide[..at].iter().map(|wide| wide + 2).sum::<i32>(), wide[at]);
    // Die Fläche gleitet vom alten zum neuen.
    let now = state.tab.now(state.tick).clamp(0, 3 * 4096);
    let (at, part) = ((now / 4096) as usize, now % 4096);
    let (from, to) = (place(at), place((at + 1).min(3)));
    let slide = |from: i32, to: i32| from + (to - from) * part / 4096;
    let glass = ui.look.glass_hot;
    ui.plate(&Rect::sized(slide(from.0, to.0), area.top + 7, slide(from.1, to.1), 50), 25, glass, (0, 0), Some(Shadow { color: INK, alpha: 36, blur: 8, down: 2 }));
    for (at, (word, picture)) in TABS.into_iter().enumerate() {
        let ((left, wide), act) = (place(at), Act::Tab(Page::TABS[at]));
        let on = at == state.page.tab();
        let (ink, muted) = (ui.look.ink, ui.look.muted);
        let color = if on || ui.is_hot(act) { ink } else { ui.faded(left + 12, area.top + 12, ink, muted) };
        ui.sign(picture, (left + 27, area.top + 32), 23, color);
        ui.text(&BOLD, 16, left + 49, area.top + 32, word, color);
        ui.hit(Rect::sized(left, area.top + 7, wide, 50), act);
    }
}

/// „21:53 fertig“
fn ready_at(state: &State, timer: &Timer) -> String {
    if !timer.is_running() {
        return "Angehalten".into();
    }
    let at = state.wall + timer.left(state.now).div_ceil(SECOND);
    let day = if at / 86_400 > state.wall / 86_400 { "Morgen " } else { "" };
    format!("{day}{} fertig", world::time_text((at / 60) as i64))
}
/// „06:42“, im Ring stehen immer zwei Ziffern.
fn clock_text(left: u64) -> String {
    let text = left_text(left);
    if text.find(':') == Some(1) && text.len() == 4 { format!("0{text}") } else { text }
}
fn rainbow(part: i64) -> Color {
    let at = (part.rem_euclid(TURN) * 6 * 256 / TURN) as usize;
    mix(RAINBOW[at / 256], RAINBOW[at / 256 + 1], (at % 256) as u32)
}
/// Fertig: Der Ring läuft andersherum voll und in derselben Bewegung wieder leer, immer weiter. Der Regenbogen bleibt dabei an seinem Ort.
fn finished_ring(ui: &mut Ui, middle: (i32, i32), size: i32, thick: i32, gone: u64, colorful: bool) {
    let (accent, turn) = (ui.look.accent, (gone % LAP) as i64 * TURN / LAP as i64);
    let long = (4096 + around(turn, 4096).1) * TURN / 8192;
    let end = -2 * turn - long / 2;
    let grown = (gone.min(450) * 4096 / 450) as i64;
    let left = 4096 - grown;
    let half = i64::from(thick) * 128 * (4096 - (left * left >> 12) * left / 4096) / 4096;
    let track = ui.look.track;
    ui.arc(middle, (size - thick) / 2, &Arc { from: 0, length: TURN, half: thick * 128, glow: None }, |_, _| track);
    let glow = Some((0xa9a2ff, 115, thick * 2 / 5));
    ui.arc(middle, (size - thick) / 2, &Arc { from: end.rem_euclid(TURN), length: long, half: half as i32, glow }, |angle, _| (if colorful { rainbow(-angle()) } else { accent }, 255));
}
fn timer(state: &State, ui: &mut Ui) {
    let Some(main) = state.main() else { return };
    let (middle, size, thick) = RING;
    let (look, over) = (ui.look, state.finished());
    if over.is_empty() {
        let part = state.rings.iter().find(|ring| ring.0 == main.id).map_or(0, |ring| ring.1);
        ui.ring(middle, size, thick, part);
    } else {
        finished_ring(ui, middle, size, thick, state.tick.saturating_sub(state.over.unwrap_or(state.tick)), state.clock.options.rainbow);
    }
    if over.len() > 1 {
        let word = format!("{} fertig", over.len());
        ui.center(&NORMAL, 72, (middle.0, middle.1 - 92), &word, look.ink);
        let shown = if over.len() > 3 { 2 } else { over.len() };
        for (at, timer) in over.iter().take(shown).enumerate() {
            let (area, act) = (Rect::sized(middle.0 - 125, middle.1 - 34 + at as i32 * 52, 250, 44), Act::Done(timer.id));
            ui.glass(&area, 22, Some(act));
            ui.sign(picture(&timer.name), (area.left + 27, area.top + 22), 24, look.accent);
            ui.within(&BOLD, 16, (area.left + 49, area.top + 22), 156, &timer.name, look.ink);
            ui.sign(sign::CHECK, (area.right - 25, area.top + 22), 20, look.ink);
            ui.hit(area, act);
        }
        if over.len() > shown {
            let color = ui.faded(middle.0, middle.1 + 88, look.ink, look.muted);
            ui.center(&NORMAL, 15, (middle.0, middle.1 + 88), &format!("und {} weitere", over.len() - shown), color);
        }
    } else {
        ui.sign(picture(&main.name), (middle.0, middle.1 - 97), 60, look.accent);
        let text = if main.is_over() { "Fertig".to_string() } else { clock_text(main.left(state.now)) };
        let mut size = 118;
        while Ui::digits_width(&NORMAL, size, &text) > 376 {
            size -= 2;
        }
        if main.is_over() {
            ui.center(&NORMAL, 104, (middle.0, middle.1 + 3), &text, look.ink);
        } else {
            ui.digits(&NORMAL, size, (middle.0, middle.1 + 3), 1, &text, look.ink);
        }
        let wide = BOLD.width(&main.name, 22).min(330);
        ui.within(&BOLD, 22, (middle.0 - wide / 2, middle.1 + 87), 330, &main.name, look.ink);
        if !main.is_over() {
            let color = ui.faded(middle.0, middle.1 + 116, look.ink, look.muted);
            ui.center(&NORMAL, 17, (middle.0, middle.1 + 116), &ready_at(state, main), color);
        }
    }
    let single = over.len() < 2;
    let running = main.is_running();
    if single {
        let ink = ui.round((middle.0 - 110, BUTTONS), 72, Act::Cancel, false);
        ui.sign(signs::CROSS, (middle.0 - 110, BUTTONS), 28, ink);
        let ink = ui.round((middle.0 + 110, BUTTONS), 72, Act::More, false);
        ui.center(&BOLD, 17, (middle.0 + 110, BUTTONS), "+1", ink);
    }
    let ink = ui.round((middle.0, BUTTONS), 96, Act::Toggle, true);
    if over.is_empty() { play(ui, (middle.0, BUTTONS), running, ink) } else { ui.sign(sign::CHECK, (middle.0, BUTTONS), 40, ink) }

    let (left, right) = (742, 1156);
    ui.soft(15, left, 201, "Danach");
    let others = state.others();
    let shown = 4.min(others.len());
    let first = ((state.list / 60) as usize).min(others.len() - shown);
    let mut top = 218;
    for timer in &others[first..first + shown] {
        let act = Act::Pick(timer.id);
        let (area, shift) = (Rect::sized(left, top, right - left, 95), if ui.is_hot(act) { 8 } else { 0 });
        ui.hit(area, act);
        let part = state.rings.iter().find(|ring| ring.0 == timer.id).map_or(0, |ring| ring.1);
        ui.ring((left + 32 + shift, top + 47), 64, 6, part);
        ui.sign(picture(&timer.name), (left + 32 + shift, top + 47), 28, look.accent);
        ui.within(&BOLD, 18, (left + 84 + shift, top + 36), 200, &timer.name, look.ink);
        ui.soft(15, left + 84 + shift, top + 59, &ready_at(state, timer));
        ui.digits(&NORMAL, 30, (right, top + 47), 2, &clock_text(timer.left(state.now)), look.ink);
        ui.plate(&Rect::new(left, top + 94, right, top + 95), 0, look.line, (0, 0), None);
        top += 95;
    }
    if others.is_empty() {
        ui.soft(16, left, 244, "Sonst läuft nichts.");
        top = 268;
    }
    plus_row(ui, left, top + 47, 32, "Neuer Timer", Act::New);
}
fn plus_row(ui: &mut Ui, left: i32, middle: i32, radius: i32, word: &str, act: Act) {
    let look = ui.look;
    let area = Rect::sized(left, middle - radius, radius * 2, radius * 2);
    ui.glass(&area, radius, Some(act));
    ui.sign(sign::PLUS, (left + radius, middle), 30, if look.ink == INK { look.accent } else { look.ink });
    let end = ui.text(&BOLD, 18, area.right + 20, middle, word, look.ink);
    ui.hit(Rect::new(left, area.top, end + 12, area.bottom), act);
}
/// Pause oder Weiter
fn play(ui: &mut Ui, (x, y): (i32, i32), running: bool, ink: Color) {
    if running {
        for left in [x - 10, x + 4] {
            ui.plate(&Rect::sized(left, y - 13, 6, 26), 3, (ink, 255), (0, 0), None);
        }
        return;
    }
    let mut path = grafik::Path::default();
    path.polygon([(x - 9, y - 14), (x + 15, y), (x - 9, y + 14)].map(|(x, y)| (x * 256, y * 256)));
    ui.canvas.path(path, ink);
    ui.sign(sign::PLAY, (x + 1, y), 46, ink);
}

/// Feld zum Tippen, mit Schreibmarke
#[allow(clippy::too_many_arguments)]
pub(crate) fn field(ui: &mut Ui, state: &State, area: &Rect, field: &Field, which: Typing, (size, color): (i32, Color), hint: &str, center: bool) {
    let typing = state.typing == Some(which);
    let middle = (area.top + area.bottom) / 2;
    let font = if which == Typing::City { &NORMAL } else { &BOLD };
    let (wide, before) = (font.width(&field.text, size), font.width(&field.text[..field.at], size));
    // Passt es nicht, bleibt die Marke zu sehen.
    let room = area.width() - 28;
    let left = if center && wide < room { (area.left + area.right - wide) / 2 } else { area.left + 14 - (before - room).max(0) };
    if field.text.is_empty() {
        let soft = if ui.look.ink == INK || which == Typing::City { mix(color, 0x9a98a4, 160) } else { mix(color, 0x808090, 90) };
        let left = if center { (area.left + area.right - NORMAL.width(hint, 18)) / 2 } else { area.left + 14 };
        ui.text(&NORMAL, 18, left, middle, hint, soft);
    }
    {
        let mut canvas = ui.canvas.clipped(&Rect::new(area.left + 8, area.top, area.right - 8, area.bottom));
        canvas.text(ui.cache, font, size, left, middle - font.line(size) / 2, &field.text, color);
    }
    if typing && state.blinks() {
        ui.plate(&Rect::sized(left + before, middle - size * 5 / 8, 2, size * 5 / 4), 1, (ui.look.accent, 255), (0, 0), None);
    }
}
fn new_timer(state: &State, ui: &mut Ui) {
    let look = ui.look;
    let area = Rect::sized(134, 96, 420, 52);
    let typing = state.typing == Some(Typing::Timer);
    let fill = if typing { (look.panel, 255) } else if ui.is_hot(Act::Name) { look.glass_hot } else { look.glass };
    ui.plate(&area, 26, fill, look.edge, None);
    if typing {
        ui.plate(&area.grown(2), 28, (0, 0), (look.accent, 255), None);
        ui.plate(&area.grown(1), 27, (0, 0), (look.accent, 255), None);
    }
    field(ui, state, &area, &state.name, Typing::Timer, (22, look.ink), "Wofür? Zum Beispiel Kuchen", true);
    ui.hit(area, Act::Name);
    let bar = Rect::sized(84, 311, 520, 92);
    ui.glass(&bar, 30, None);
    for at in 0..3 {
        wheel(state, ui, at, Rect::sized(107 + 162 * at as i32, 192, 150, 330));
        let word = ["Stunden", "Minuten", "Sekunden"][at];
        let x = 182 + 162 * at as i32;
        let color = ui.faded(x, 541, look.ink, look.muted);
        ui.center(&NORMAL, 16, (x, 541), word, color);
    }
    let back = !state.clock.timers.is_empty();
    let word = BOLD.width("Starten", 18) + 108;
    let left = if back { 344 - (72 + 26 + word) / 2 } else { 344 - word / 2 - 98 };
    if back {
        let ink = ui.round((left + 36, 632), 72, Act::Back, false);
        ui.sign(signs::RETURN, (left + 36, 632), 27, ink);
    }
    let go = Rect::sized(left + 98, 601, word, 62);
    let go = if ui.is_hot(Act::Go) { go.grown(1) } else { go };
    ui.plate(&go, 31, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 108, blur: 24, down: 14 }));
    ui.center(&BOLD, 18, ((go.left + go.right) / 2, 632), "Starten", look.on_accent);
    ui.hit(go, Act::Go);

    for (at, (name, total)) in PRESETS.iter().enumerate() {
        let act = Act::Preset(at);
        let (x, y) = (706 + 56 + 116 * (at as i32 % 4), 164 + 46 + 184 * (at as i32 / 4) - if ui.is_hot(act) { 3 } else { 0 });
        let on = state.preset == Some(at);
        let round = Rect::sized(x - 46, y - 46, 92, 92);
        if on {
            ui.plate(&round, 46, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 115, blur: 20, down: 10 }));
        } else {
            ui.glass(&round, 46, Some(act));
        }
        ui.sign(picture(name), (x, y), 46, if on { look.on_accent } else { look.accent });
        ui.center(&BOLD, 16, (x, y + 67), name, look.ink);
        let color = ui.faded(x, y + 89, look.ink, look.muted);
        ui.center(&NORMAL, 15, (x, y + 89), &if *total >= 3_600_000 { format!("{}:{:02} Std.", total / 3_600_000, total / 60_000 % 60) } else { long_text(*total) }, color);
        ui.hit(Rect::new(x - 56, round.top, x + 56, y + 102), act);
    }
}
/// Drei Räder mit Zahlen, die in der Mitte ist groß.
fn wheel(state: &State, ui: &mut Ui, at: usize, area: Rect) {
    let (value, count) = (state.wheels[at], [24, 60, 60][at]);
    let (x, middle) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    for step in -3..=3 {
        let number = ((value + 128) >> 8) + step;
        let away = number * 256 - value;
        let (far, sign) = (away.abs(), away.signum());
        if far > 640 {
            continue;
        }
        let (alpha, shift, size) = if far < 256 { (256 - far * 6 / 10, far * 84 / 256, 100 - far * 42 / 256) }
            else { (102 - (far - 256) * 22 / 100, 84 + (far - 256) * 60 / 256, 58 - (far - 256) * 14 / 256) };
        let number = number.rem_euclid(count);
        let text = if at == 0 { number.to_string() } else { format!("{number:02}") };
        let y = middle + sign * shift;
        let color = ui.faded(area.left + 4, y, ui.look.ink, alpha.clamp(0, 255) as u32);
        ui.digits(if far < 128 { &BOLD } else { &NORMAL }, 76 * size / 100, (x, y), 1, &text, color);
    }
    ui.hit(area, Act::Wheel(at));
}

/// „Morgen, in 9 Std. 13 Min.“
fn next_ring(state: &State) -> String {
    let Some(alarm) = state.chosen() else { return String::new() };
    if alarm.rings.is_some() {
        return "Klingelt gerade".into();
    }
    let Some(at) = alarm.wakes(state.wall) else { return "Ausgeschaltet".into() };
    let (days, minutes) = (at / 86_400 - state.wall / 86_400, (at - state.wall).div_ceil(60));
    let day = match days {
        0 => "Heute".to_string(),
        1 => "Morgen".into(),
        _ => DAYS[(at / 86_400 % 7) as usize].into(),
    };
    let long = if minutes >= 2880 { format!("{} Tagen", minutes / 1440) } else { long_text(minutes * 60 * SECOND) };
    format!("{day}, in {long}")
}
fn days_text(days: u8) -> String {
    let set: Vec<usize> = (0..7).filter(|day| days >> day & 1 != 0).collect();
    let short = |day: usize| &DAYS[day][..2];
    match set[..] {
        [] => "Einmal".into(),
        _ if set.len() == 7 => "Jeden Tag".into(),
        [first, .., last] if set.len() > 2 && last - first == set.len() - 1 => format!("{} bis {}", short(first), short(last)),
        _ => set.iter().map(|&day| short(day)).collect::<Vec<_>>().join(", "),
    }
}
fn alarm(state: &State, ui: &mut Ui) {
    let white = 0xffffff;
    if let Some(alarm) = state.chosen() {
        ui.text(&BOLD, 19, 96, 161, &next_ring(state), white);
        let (hour, minute) = (format!("{}", alarm.minute / 60), format!("{:02}", alarm.minute % 60));
        let (size, middle) = (184, 283);
        let mut x = 88;
        for (text, act) in [(&hour, Act::Hour), (&minute, Act::Minute)] {
            let wide = Ui::digits_width(&NORMAL, size, text);
            let area = Rect::sized(x - 4, middle - 84, wide + 8, 168);
            if ui.is_hot(act) || ui.down == Some(act) {
                ui.plate(&area, 34, (white, 31), (0, 0), None);
            }
            ui.digits(&NORMAL, size, (x, middle), 0, text, white);
            ui.hit(area, act);
            x += wide;
            if act == Act::Hour {
                x = ui.text(&NORMAL, size, x - 8, middle - 8, ":", white) - 8;
            }
        }
        let name = Rect::sized(84, 390, 420, 44);
        let typing = state.typing == Some(Typing::Alarm);
        if typing || ui.is_hot(Act::AlarmName) {
            ui.plate(&name, 14, (white, if typing { 48 } else { 26 }), (0, 0), None);
        }
        field(ui, state, &Rect { left: 82, ..name }, &state.alarm_name, Typing::Alarm, (24, white), "Wecker", false);
        ui.hit(name, Act::AlarmName);
        for day in 0..7u8 {
            let (act, on) = (Act::Day(day), alarm.days >> day & 1 != 0);
            let area = Rect::sized(104 + 65 * i32::from(day), 456, 48, 48);
            if on {
                ui.plate(&area, 24, (white, 255), (0, 0), None);
            } else {
                ui.plate(&area, 24, (white, if ui.is_hot(act) { 60 } else { 34 }), (white, 48), None);
            }
            ui.center(&BOLD, 15, (area.left + 24, area.top + 24), &DAYS[usize::from(day)][..2], if on { INK } else { white });
            ui.hit(area, act);
        }
        let ink = ui.round((132, 566), 72, Act::Earlier, false);
        ui.sign(signs::MINUS, (132, 566), 27, ink);
        let ink = ui.round((216, 566), 72, Act::Later, false);
        ui.sign(sign::PLUS, (216, 566), 34, ink);
        let x = ui.chip(272, 566, 50, signs::SPEAKER, &tone_name(&alarm.sound), Act::Tone);
        ui.chip(x + 12, 566, 50, signs::THROW, "Löschen", Act::Remove);
    } else {
        ui.text(&BOLD, 32, 96, 283, "Kein Wecker gestellt", white);
        ui.text(&NORMAL, 17, 96, 322, "Leg rechts einen an, dann geht hier die Sonne auf.", white);
    }
    let (left, right) = (762, 1184);
    let alarms = &state.clock.alarms;
    let shown = 5.min(alarms.len());
    let first = ((state.list / 60) as usize).min(alarms.len() - shown);
    for (at, alarm) in alarms[first..first + shown].iter().enumerate() {
        let (area, act) = (Rect::sized(left, 130 + 106 * at as i32, right - left, 106), Act::Choose(alarm.id));
        let on = alarm.on || alarm.again.is_some() || alarm.rings.is_some();
        if state.alarm == Some(alarm.id) {
            ui.plate(&area, 20, (white, 38), (white, 46), None);
        } else if ui.is_hot(act) {
            ui.plate(&area, 20, (white, 20), (0, 0), None);
        }
        ui.hit(area, act);
        let row = |ui: &mut Ui| alarm_row(ui, alarm, &area, on);
        if on { row(ui) } else { ui.dim(&area, 165, row) }
    }
    plus_row(ui, left + 14, 130 + 106 * shown as i32 + 44, 26, "Neuer Wecker", Act::NewAlarm);
}
fn alarm_row(ui: &mut Ui, alarm: &Alarm, area: &Rect, on: bool) {
    let (left, right, color) = (area.left, area.right, 0xffffff);
    ui.digits(&NORMAL, 50, (left + 14, area.top + 38), 0, &world::time_text(alarm.minute.into()), color);
    let end = left + 14 + BOLD.width(&alarm.name, 17).min(190);
    ui.within(&BOLD, 17, (left + 14, area.top + 83), 190, &alarm.name, color);
    let below = match (alarm.rings, alarm.again) {
        (Some(_), _) => "klingelt".into(),
        (_, Some(again)) => format!("schlummert bis {}", world::time_text((again / 60) as i64)),
        _ => days_text(alarm.days),
    };
    ui.within(&NORMAL, 15, (end + 10, area.top + 83), right - 76 - end, &below, color);
    ui.switch(right - 14, area.top + 53, on, Act::Flip(alarm.id), (0xffffff, 61));
}

fn watch(state: &State, ui: &mut Ui) {
    let (middle, size, thick) = RING;
    let (look, watch) = (ui.look, &state.clock.watch);
    let time = watch.time(state.now);
    // Ein Umlauf ist eine Minute.
    ui.ring(middle, size, thick, (time % 60_000) as i64 * TURN / 60_000);
    let text = watch_text(time);
    let (whole, part) = text.split_once(',').unwrap_or((&text, "00"));
    let mut size = 122;
    while Ui::digits_width(&NORMAL, size, whole) > 380 {
        size -= 2;
    }
    ui.digits(&NORMAL, size, (middle.0, middle.1 - 28), 1, whole, look.ink);
    let color = ui.faded(middle.0, middle.1 + 64, look.ink, look.muted);
    ui.digits(&NORMAL, 46, (middle.0, middle.1 + 64), 1, &format!(",{part}"), color);
    let ink = ui.round((middle.0 - 110, BUTTONS), 72, Act::Zero, false);
    ui.sign(signs::AGAIN, (middle.0 - 110, BUTTONS), 28, ink);
    let ink = ui.round((middle.0 + 110, BUTTONS), 72, Act::Lap, false);
    ui.center(&BOLD, 15, (middle.0 + 110, BUTTONS), "Runde", ink);
    let ink = ui.round((middle.0, BUTTONS), 96, Act::Run, true);
    play(ui, (middle.0, BUTTONS), watch.since.is_some(), ink);

    let (left, right) = (706, 1156);
    let last = watch.lap(state.now);
    if time == 0 {
        ui.soft(15, left, 220, "Runden");
        ui.soft(16, left, 262, "Mit „Runde“ hältst du Zwischenzeiten fest.");
        return;
    }
    ui.soft(15, left, 220, "Runden");
    let word = state.notice.as_ref().map_or("Exportieren", |notice| &notice.0);
    let wide = BOLD.width(word, 15) + 54;
    let button = Rect::sized(right - wide, 200, wide, 40);
    ui.plate(&button, 20, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 40, blur: 10, down: 3 }));
    ui.sign(signs::SHARE, (button.left + 21, 220), 19, look.accent);
    ui.text(&BOLD, 15, button.left + 38, 220, word, look.text);
    ui.hit(button, Act::Share);
    // Die neueste Runde oben. Der längste Balken ist fast voll.
    let count = watch.laps.len() + 1;
    let longest = watch.laps.iter().copied().max().unwrap_or(0).max(last).max(1);
    let best = watch.best();
    let shown = 8.min(count);
    let first = ((state.list / 60) as usize).min(count - shown);
    for (at, lap) in (0..count).rev().skip(first).take(shown).enumerate() {
        let y = 283 + 58 * at as i32;
        let running = lap == watch.laps.len();
        let time = watch.laps.get(lap).copied().unwrap_or(last);
        let (color, word) = match best {
            _ if running => (look.accent, if watch.since.is_some() { "läuft" } else { "angehalten" }),
            Some((fast, _)) if fast == lap => (0x1f9d76, "schnellste"),
            Some((_, slow)) if slow == lap => (0xe8628f, "langsamste"),
            _ => (0x9aa0b4, ""),
        };
        ui.text(&BOLD, 18, left, y, &(lap + 1).to_string(), look.ink);
        let bar = Rect::sized(left + 44, y - 6, 196, 12);
        ui.plate(&bar, 6, look.track, (0, 0), None);
        let filled = (i64::from(bar.width()) * time as i64 * 96 / 100 / longest as i64).max(12) as i32;
        ui.plate(&Rect { right: bar.left + filled, ..bar }, 6, (color, 255), (0, 0), None);
        ui.soft(15, bar.right + 18, y, word);
        ui.digits(&BOLD, 18, (right, y), 2, &watch_text(time), look.ink);
    }
    let open = state.share.now(state.tick);
    if open > 0 {
        let area = Rect::sized(right - 240, 250 - 10 * (4096 - open) / 4096, 240, 148);
        ui.plate(&area, 20, (look.card, (open * 255 / 4096) as u32), (0, 0), Some(Shadow { color: INK, alpha: (open * 90 / 4096) as u32, blur: 32, down: 14 }));
        if open > 2000 {
            ui.hit(area, Act::Nothing);
            for (at, (word, more, kind)) in [("Excel-Tabelle", ".xlsx", Export::Excel), ("CSV", ".csv", Export::Csv), ("Kopieren", "zum Einfügen", Export::Copy)].into_iter().enumerate() {
                let (row, act) = (Rect::sized(area.left + 8, area.top + 8 + 44 * at as i32, 224, 44), Act::ShareAs(kind));
                if ui.is_hot(act) {
                    ui.plate(&row, 13, (look.accent, 28), (0, 0), None);
                }
                ui.text(&BOLD, 15, row.left + 14, row.top + 22, word, look.text);
                ui.right(&NORMAL, 13, (row.right - 14, row.top + 22), more, look.soft);
                ui.hit(row, act);
            }
        }
    }
}

/// Rundes Kreuz zum Schließen in einer Fläche
fn shut(ui: &mut Ui, x: i32, y: i32, act: Act) {
    let look = ui.look;
    let area = Rect::sized(x - 18, y - 18, 36, 36);
    ui.plate(&area, 18, (look.text, if ui.is_hot(act) { 34 } else { 15 }), (0, 0), None);
    ui.sign(signs::CROSS, (x, y), 21, look.text);
    ui.hit(area, act);
}
/// Legt sich dunkel über alles, was darunter nicht mehr zu bedienen ist.
fn veil(ui: &mut Ui, whole: &Rect, part: i32, act: Act) {
    ui.canvas.blend(whole, 0x0b0d2c, (part * 92 / 4096) as u32);
    ui.hit(*whole, act);
}
/// Mehrere Möglichkeiten nebeneinander, eine gilt.
fn choice(ui: &mut Ui, area: Rect, words: &[(&str, bool, Act)]) {
    let look = ui.look;
    ui.plate(&area, 21, (look.text, 15), (0, 0), None);
    let wide = (area.width() - 8) / words.len() as i32;
    for (at, &(word, on, act)) in words.iter().enumerate() {
        let cell = Rect::sized(area.left + 4 + wide * at as i32, area.top + 4, wide, area.height() - 8);
        if on {
            ui.plate(&cell, 17, (if state_dark(&look) { 0x55536a } else { 0xffffff }, 255), (0, 0), Some(Shadow { color: INK, alpha: 36, blur: 6, down: 2 }));
        }
        ui.center(&BOLD, 15, ((cell.left + cell.right) / 2, (cell.top + cell.bottom) / 2), word, if on { look.text } else { look.soft });
        ui.hit(cell, act);
    }
}
fn state_dark(look: &Palette) -> bool {
    look.text != INK
}
fn settings(state: &State, ui: &mut Ui, whole: &Rect) {
    let open = state.settings.now(state.tick);
    if open == 0 {
        return;
    }
    veil(ui, whole, open, Act::Shut);
    let (look, options) = (ui.look, state.clock.options);
    let left = whole.right - 480 + 510 * (4096 - open) / 4096;
    let area = Rect::new(left, whole.top + 12, left + 468, whole.bottom - 12);
    ui.plate(&area, 24, (look.panel, 255), (0, 0), Some(Shadow { color: 0, alpha: 110, blur: 50, down: 24 }));
    ui.hit(area, Act::Nothing);
    ui.text(&BOLD, 24, left + 28, area.top + 46, "Einstellungen", look.text);
    shut(ui, area.right - 46, area.top + 46, Act::Shut);
    let (inner, right) = (left + 22, area.right - 22);
    let row = |ui: &mut Ui, top: i32, title: &str, below: &str, on: bool, at: u8| {
        ui.text(&BOLD, 16, inner + 20, top + if below.is_empty() { 34 } else { 25 }, title, look.text);
        ui.text(&NORMAL, 13, inner + 20, top + 46, below, look.soft);
        ui.switch(right - 20, top + 34, on, Act::Option(at), (look.text, 38));
    };
    let line = |ui: &mut Ui, y: i32| ui.plate(&Rect::new(inner + 20, y, right - 20, y + 1), 0, (look.text, 18), (0, 0), None);
    let card = |ui: &mut Ui, top: i32, high: i32, title: &str| {
        ui.text(&BOLD, 15, inner + 8, top, title, look.soft);
        ui.plate(&Rect::new(inner, top + 20, right, top + 20 + high), 22, (look.card, 255), (0, 0), Some(Shadow { color: INK, alpha: 18, blur: 14, down: 5 }));
        top + 20
    };
    let top = card(ui, area.top + 100, 108 + 68 * 2, "Timer");
    ui.text(&BOLD, 16, inner + 20, top + 26, "Wenn der Timer fertig ist", look.text);
    choice(ui, Rect::sized(inner + 20, top + 50, right - inner - 40, 42),
        &[("Regenbogen", options.rainbow, Act::Rainbow(true)), ("Akzentfarbe", !options.rainbow, Act::Rainbow(false))]);
    line(ui, top + 107);
    row(ui, top + 108, "Auf dem Sperrbildschirm zeigen", "Groß im NyuOS-Ring", options.on_lock, 4);
    line(ui, top + 175);
    row(ui, top + 176, "In der Taskleiste zeigen", "Restzeit neben der Uhr", options.in_bar, 5);
    let top = card(ui, top + 278, 108 + 68 * 2, "Wecker");
    ui.text(&BOLD, 16, inner + 20, top + 26, "Schlummern", look.text);
    choice(ui, Rect::sized(inner + 20, top + 50, right - inner - 40, 42),
        &[5, 10, 15].map(|minutes| (["5 Min.", "10 Min.", "15 Min."][usize::from(minutes) / 5 - 1], options.snooze == minutes, Act::Snooze(minutes))));
    line(ui, top + 107);
    row(ui, top + 108, "Langsam lauter werden", "Fängt leise an, eine Minute lang", options.grows, 1);
    line(ui, top + 175);
    row(ui, top + 176, "Auch bei „Nicht stören“ klingeln", "", options.despite_quiet, 3);
    let top = card(ui, top + 278, 68, "Welt");
    row(ui, top, "Unterschied zu hier zeigen", "Zum Beispiel „6 Std. früher“", state.difference, 6);
}
fn tone_list(state: &State, ui: &mut Ui, whole: &Rect) {
    let open = state.tones.now(state.tick);
    let Some(alarm) = state.chosen().filter(|_| open > 0) else { return };
    veil(ui, whole, open, Act::ShutTones);
    let look = ui.look;
    let area = Rect::sized((WIDTH - 396) / 2, 66 + 22 * (4096 - open) / 4096, 396, 690);
    ui.plate(&area, 28, (look.panel, (open * 255 / 4096) as u32), (0, 0), Some(Shadow { color: 0, alpha: (open * 128 / 4096) as u32, blur: 50, down: 24 }));
    if open < 2000 {
        return;
    }
    ui.hit(area, Act::Nothing);
    ui.within(&BOLD, 19, (area.left + 24, area.top + 36), 290, &format!("Ton für „{}“", alarm.name), look.text);
    shut(ui, area.right - 36, area.top + 36, Act::ShutTones);
    let own = alarm.sound.contains('\\');
    for (at, (key, name)) in tones().enumerate() {
        let row = Rect::sized(area.left + 12, area.top + 66 + 50 * at as i32, 372, 50);
        let on = !own && (alarm.sound == key || alarm.sound.is_empty() && at == 0);
        let (take, listen, middle) = (Act::Take(at), Act::Listen(at), row.top + 25);
        if on || ui.is_hot(take) {
            ui.plate(&row, 17, (if on { look.accent } else { look.text }, if on { 28 } else { 10 }), (0, 0), None);
        }
        ui.hit(row, take);
        let button = Rect::sized(row.left + 7, middle - 18, 36, 36);
        let (fill, ink) = if on { ((look.accent, 255), look.on_accent) } else { ((look.text, if ui.is_hot(listen) { 30 } else { 15 }), look.accent) };
        ui.plate(&button, 18, fill, (0, 0), None);
        if state.playing == Some(at) {
            for left in [button.left + 12, button.left + 20] {
                ui.plate(&Rect::sized(left, middle - 7, 4, 14), 2, (ink, 255), (0, 0), None);
            }
        } else {
            let (x, y) = (button.left + 18, middle);
            let mut path = grafik::Path::default();
            path.polygon([(x - 4, y - 7), (x + 8, y), (x - 4, y + 7)].map(|(x, y)| (x * 256, y * 256)));
            ui.canvas.path(path, ink);
        }
        ui.hit(button, listen);
        ui.text(&BOLD, 16, row.left + 58, middle, name, look.text);
        if on {
            ui.sign(sign::CHECK, (row.right - 24, middle), 22, look.accent);
        }
    }
    let bottom = area.bottom - 38;
    ui.plate(&Rect::new(area.left + 12, area.bottom - 74, area.right - 12, area.bottom - 73), 0, (look.text, 20), (0, 0), None);
    let word = if own { tone_name(&alarm.sound) } else { "Eigene Datei".into() };
    let wide = BOLD.width(&word, 15).min(280) + 56;
    let chip = Rect::sized(area.left + 24, bottom - 20, wide, 40);
    ui.plate(&chip, 20, if own { (look.accent, 40) } else { (look.text, if ui.is_hot(Act::OwnTone) { 30 } else { 15 }) }, (0, 0), None);
    ui.sign(if own { sign::CHECK } else { sign::PLUS }, (chip.left + 22, bottom), 20, look.accent);
    ui.within(&BOLD, 15, (chip.left + 38, bottom), 282, &word, look.text);
    ui.hit(chip, Act::OwnTone);
}
