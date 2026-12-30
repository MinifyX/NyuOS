// SPDX-License-Identifier: GPL-2.0-or-later
//! Weltzeit: eine Spalte je Ort mit dem Himmel, der dort gerade ist, und der Streifen, auf dem man durch die Zeitzonen fährt.
use grafik::clocks as signs;
use crate::{paint::{Shadow, Ui}, sky, state::{Act, State, Typing}, view, HEIGHT, WIDTH};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{around, mix, sign, Canvas, Color, Rect, BOLD, NORMAL, TURN};
use nt::zone::PLACES;

/// So viele Orte passen nebeneinander, der hier zählt mit.
pub const MOST: usize = 6;
/// Der Streifen: wo er anfängt, wie breit er ist, und welche Minuten vor UTC er zeigt
pub const LEFT: i32 = 84;
pub const WIDE: i32 = 1072;
pub const FIRST: i32 = -690;
pub const RANGE: i32 = 1560;
const TOP: i32 = 676;
const CARD: (i32, i32) = (560, 158);

#[derive(Clone, PartialEq, Debug)]
pub struct City {
    /// Dahinter kann nach einem Komma das Land stehen.
    pub name: String,
    pub zone: usize,
}
impl City {
    /// Der Ort, nach dem eine Zeitzone heißt
    pub fn at(zone: usize) -> Self {
        City { name: PLACES[zone].cities.split(", ").next().unwrap_or("").into(), zone }
    }
    pub fn of(key: &str) -> Option<Self> {
        PLACES.iter().position(|place| place.key == key).map(City::at)
    }
    pub fn short(&self) -> &str {
        self.name.split(", ").next().unwrap_or("")
    }
}
/// Alle Zeiten, die es gerade gibt, in Minuten vor UTC
pub fn offsets(state: &State) -> Vec<i32> {
    let mut all: Vec<i32> = (0..PLACES.len()).map(|zone| state.minutes(zone)).collect();
    all.sort_unstable();
    all.dedup();
    all
}
pub fn nearest(state: &State, minutes: i32) -> i32 {
    offsets(state).into_iter().min_by_key(|zone| (zone - minutes).abs()).unwrap_or(0)
}
/// Die bekanntesten Orte in der Zeitzone, über der der Griff steht
pub fn near(state: &State) -> Vec<City> {
    let wanted = nearest(state, state.slide.goal());
    let zones = (0..PLACES.len()).filter(|&zone| state.minutes(zone) == wanted);
    let mut all: Vec<City> = zones.flat_map(|zone| PLACES[zone].cities.split(", ").map(move |name| City { name: name.into(), zone })).collect();
    // Der Ort hier geht vor, sonst fragt man sich, wo er ist.
    all.sort_by_key(|city| city.zone != state.home);
    let mut wide = 0;
    all.into_iter().take(4).take_while(|city| {
        wide += BOLD.width(&city.name, 15) + 60;
        wide < CARD.0 - 40
    }).collect()
}
/// „9“ oder „5:30“ Stunden
fn hours(minutes: i32) -> String {
    let minutes = minutes.abs();
    if minutes % 60 == 0 { (minutes / 60).to_string() } else { format!("{}:{:02}", minutes / 60, minutes % 60) }
}
fn difference(minutes: i32) -> String {
    if minutes == 0 { "gleiche Zeit".into() } else { format!("{} Std. {}", hours(minutes), if minutes < 0 { "früher" } else { "später" }) }
}
/// „7:05“
pub fn time_text(minute: i64) -> String {
    let minute = minute.rem_euclid(1440);
    format!("{}:{:02}", minute / 60, minute % 60)
}

/// Sonne oder Mond ziehen im Bogen von links nach rechts. `None`, wenn er untergegangen ist, sonst Stelle in der Spalte
fn walk(minute: i64, rise: i64, long: i64, width: i32) -> Option<(i32, i32)> {
    let part = (minute - rise).rem_euclid(1440);
    (part <= long).then(|| {
        let up = around(part * (TURN / 2) / long, 4096).0 as i32;
        (width * 12 / 100 + (i64::from(width) * 76 * part / long / 100) as i32, 285 - 175 * up / 4096)
    })
}
fn disc(canvas: &mut Canvas, (x, y): (i32, i32), radius: i32, color: Color, alpha: u32) {
    canvas.dot((x * 256, y * 256), radius * 256, color, alpha);
}
/// Malt die Spalten über das ganze Fenster.
pub fn ground(state: &State, canvas: &mut Canvas, whole: &Rect) {
    let columns = state.columns();
    let (count, wide) = (columns.len() as i32, whole.width());
    let scale = canvas.scale();
    for (at, (city, _)) in columns.iter().enumerate() {
        let (left, right) = (whole.left + wide * at as i32 / count, whole.left + wide * (at as i32 + 1) / count);
        let minute = state.minute_at(state.minutes(city.zone));
        let colors = sky::colors(minute);
        let area = Rect::new(left, whole.top, right, whole.bottom);
        let real = scale.rect(&area);
        // Unten wird es dunkel, dort liegt der Streifen.
        let shade = |y: i32| {
            let y = scale.from(y);
            let part = (y - (HEIGHT - 390)).clamp(0, 390) * 100 / 390;
            (part.min(62) * 230 / 62) as u32
        };
        canvas.real().rows(&real, |y, _, row| {
            let color = sky::at(&colors, (y - real.top) * 1000 / real.height().max(1));
            row.fill(mix(color, 0x0d1026, shade(y)));
        });
        let night = sky::night(minute);
        let mut part = canvas.clipped(&area);
        if night > 0 {
            // Immer dieselben Sterne am selben Ort
            let mut seed = (city.zone as u64 * 911 + 7) | 1;
            let mut next = |most: i32| {
                seed = seed * 16_807 % 2_147_483_647;
                (seed % most.max(1) as u64) as i32
            };
            for _ in 0..34 {
                let (x, y, size, alpha) = (next(right - left), next(520), 180 + next(330), 76 + next(150));
                // Zwischen der Schrift sähen sie aus wie Punkte und Kommas.
                if (310..480).contains(&y) {
                    continue;
                }
                part.dot(((left + x) * 256, y * 256), size, 0xffffff, (i64::from(alpha) * night >> 8) as u32);
            }
        }
        if let Some((x, y)) = walk(minute, 360, 762, right - left) {
            disc(&mut part, (left + x, y), 72, 0xfff2c8, 70);
            disc(&mut part, (left + x, y), 40, 0xfff2c8, 255);
        }
        if let Some((x, y)) = walk(minute, 1122, 678, right - left).filter(|_| night > 0) {
            crescent(&mut part, (left + x, y), night as u32);
        }
    }
}
/// Eine Sichel, die nach rechts oben offen ist
fn crescent(canvas: &mut Canvas, (x, y): (i32, i32), alpha: u32) {
    let scale = canvas.scale();
    let real = |value: i32| i64::from(value) * 256 * i64::from(scale.percent()) / 100;
    let (cx, cy, radius) = (real(x), real(y), real(26));
    let (hx, hy, hole) = (cx + real(13), cy - real(13), real(24));
    let away = |x: i64, y: i64| ((x * x + y * y) as u64).isqrt() as i64;
    canvas.real().rows(&scale.rect(&Rect::new(x - 28, y - 28, x + 28, y + 28)), |y, first, row| {
        let y = i64::from(y) * 256 + 128;
        for (x, pixel) in (first..).zip(row) {
            let x = i64::from(x) * 256 + 128;
            let gone = (away(x - cx, y - cy) - radius).max(hole - away(x - hx, y - hy));
            let cover = (128 - gone).clamp(0, 256) as u32;
            *pixel = mix(*pixel, 0xf4efd9, (cover * alpha >> 8).min(255));
        }
    });
}

pub fn draw(state: &State, ui: &mut Ui, whole: &Rect) {
    let columns = state.columns();
    let (count, here) = (columns.len() as i32, state.minutes(state.home));
    for (at, (city, own)) in columns.iter().enumerate() {
        let (left, right) = (whole.left + whole.width() * at as i32 / count, whole.left + whole.width() * (at as i32 + 1) / count);
        let part = ((right - left) * 100 / 285).min(100);
        let (zone, start) = (state.minutes(city.zone), left + 28 * part / 100);
        let minute = state.minute_at(zone);
        ui.digits(&NORMAL, 82 * part / 100, (start - 3, 361), 0, &time_text(minute), 0xffffff);
        ui.within(&BOLD, (24 * part / 100).max(17), (start, 433), right - start - 6, city.short(), 0xffffff);
        let day = ["Gestern", "Heute", "Morgen"][(minute.div_euclid(1440) + 1).clamp(0, 2) as usize];
        let below = match own {
            None => "Hier".to_string(),
            _ if state.difference => format!("{day}, {}", difference(zone - here)),
            _ => day.into(),
        };
        ui.within(&NORMAL, 15, (start, 460), right - start - 4, &below, 0xffffff);
        if let Some(own) = own {
            // Das Kreuz erscheint erst, wenn die Maus in der Spalte ist, für die Tastatur ist es immer da.
            let area = Rect::sized(right - 48, 142, 34, 34);
            let act = Act::City(*own);
            ui.hit(Rect::new(left, 70, right, 640), Act::Column(*own));
            if ui.is_hot(act) || ui.hot == Some(Act::Column(*own)) {
                ui.plate(&area, 17, (0, if ui.is_hot(act) { 120 } else { 60 }), (0, 0), None);
                ui.sign(signs::CROSS, (area.left + 17, area.top + 17), 18, 0xffffff);
            }
            ui.hit(area.grown(4), act);
        }
    }
    strip(state, ui);
    let right = WIDTH - 84;
    let wide = Ui::chip_width("Ort");
    if let Some((text, _)) = &state.notice {
        let wide = BOLD.width(text, 15) + 36;
        let area = Rect::sized(right - wide - 104, 78, wide, 46);
        ui.glass(&area, 23, None);
        ui.center(&BOLD, 15, ((area.left + area.right) / 2, 101), text, 0xffffff);
    }
    ui.chip(right - wide, 101, 46, sign::PLUS, "Ort", Act::AddCity);
    search(state, ui);
}
fn strip(state: &State, ui: &mut Ui) {
    let area = Rect::sized(LEFT, TOP, WIDE, 44);
    let base = state.minute_at(0);
    // Eine Farbe je Punkt, von den Sekunden her ändert sich daran nichts.
    let scale = ui.canvas.scale();
    let real = scale.rect(&area);
    let wide = real.width().max(1);
    let colors: Vec<Color> = (0..wide).map(|x| sky::colors(base + i64::from(FIRST) + i64::from(x) * i64::from(RANGE) / i64::from(wide))[1]).collect();
    ui.plate(&area, 22, (0, 0), (0, 0), Some(Shadow { color: 0, alpha: 64, blur: 16, down: 6 }));
    let radius = i64::from(real.height()) * 128;
    ui.canvas.real().rows(&real, |y, first, row| {
        let dy = i64::from(y - real.top) * 256 + 128 - radius;
        for (x, pixel) in (first..).zip(row) {
            let x = x - real.left;
            let across = i64::from(x) * 256 + 128;
            let dx = (radius - across).max(across - (i64::from(wide) * 256 - radius)).max(0);
            let gone = ((dx * dx + dy * dy) as u64).isqrt() as i64 - radius;
            let color = mix(colors[x as usize], 0xffffff, if gone > -256 { 76 } else { 0 });
            *pixel = mix(*pixel, color, (128 - gone).clamp(0, 256) as u32);
        }
    });
    ui.hit(area.grown(8), Act::Slide);
    let now = state.slide.now(state.tick);
    let at = LEFT + (now - FIRST) * WIDE / RANGE;
    let zone = nearest(state, now);
    let open = state.card.now(state.tick);
    if open > 0 {
        card(state, ui, at, zone, open);
    }
    let knob = Rect::sized(at - 52, TOP - 8, 104, 60);
    ui.plate(&knob, 30, (0xffffff, 255), (0, 0), Some(Shadow { color: 0, alpha: 115, blur: 14, down: 5 }));
    ui.digits(&BOLD, 19, (at, TOP + 22), 1, &time_text(state.minute_at(zone)), 0x1b1a1f);
}
/// Was in dieser Zeitzone gilt und welche Orte dort liegen
fn card(state: &State, ui: &mut Ui, at: i32, zone: i32, open: i32) {
    let left = (at - CARD.0 / 2).clamp(LEFT, LEFT + WIDE - CARD.0);
    let area = Rect::sized(left, TOP - 28 - CARD.1 + 16 * (4096 - open) / 4096, CARD.0, CARD.1);
    let alpha = (open * 235 / 4096) as u32;
    ui.plate(&area, 26, (0x20244a, alpha), (0xffffff, alpha / 5), Some(Shadow { color: 0, alpha: alpha / 2, blur: 30, down: 14 }));
    if open < 1600 {
        return;
    }
    ui.hit(area, Act::Nothing);
    let place = (0..PLACES.len()).find(|&place| state.minutes(place) == zone && place == state.home).or_else(|| (0..PLACES.len()).find(|&place| state.minutes(place) == zone)).unwrap_or(0);
    let middle = area.top + 52;
    ui.digits(&NORMAL, 66, (left + 24, middle), 0, &time_text(state.minute_at(zone)), 0xffffff);
    let start = left + 236;
    let name = PLACES[place].names[usize::from(PLACES[place].zone().is_summer(state.utc))];
    ui.within(&BOLD, 19, (start, middle - 13), area.right - start - 16, name, 0xffffff);
    let away = match zone - state.minutes(state.home) {
        0 => "gleiche Zeit wie hier".into(),
        other => difference(other),
    };
    let below = format!("UTC{}{}, {away}", if zone < 0 { '−' } else { '+' }, hours(zone));
    let soft = ui.faded(start, middle + 12, 0xffffff, 190);
    ui.within(&NORMAL, 15, (start, middle + 12), area.right - start - 16, &below, soft);
    let mut x = left + 24;
    for (at, city) in near(state).iter().enumerate() {
        let own = city.zone == state.home && city.name == City::at(state.home).name;
        let there = own || state.cities.contains(city);
        let act = Act::Near(at);
        let wide = BOLD.width(&city.name, 15) + 48;
        let chip = Rect::sized(x, area.bottom - 58, wide, 40);
        let (fill, ink) = if there { ((0xffffff, 255), 0x1b1a1f) } else if ui.is_hot(act) { ((0xffffff, 66), 0xffffff) } else { ((0xffffff, 36), 0xffffff) };
        ui.plate(&chip, 20, fill, (0xffffff, 48), None);
        ui.sign(if there { sign::CHECK } else { sign::PLUS }, (x + 20, chip.top + 20), 18, ink);
        ui.text(&BOLD, 15, x + 34, chip.top + 20, &city.name, ink);
        if !own {
            ui.hit(chip, act);
        }
        x += wide + 8;
    }
}
fn search(state: &State, ui: &mut Ui) {
    let open = state.search.now(state.tick);
    if open == 0 {
        return;
    }
    let look = ui.look;
    let rows = state.found.len().max(1) as i32;
    let area = Rect::sized(WIDTH - 84 - 400, 136 - 14 * (4096 - open) / 4096, 400, 72 + rows * 56);
    ui.plate(&area, 26, (look.panel, (open * 255 / 4096) as u32), (0, 0), Some(Shadow { color: 0, alpha: (open * 150 / 4096) as u32, blur: 40, down: 20 }));
    if open < 2000 {
        return;
    }
    ui.hit(area, Act::Nothing);
    ui.sign(sign::LENS, (area.left + 31, area.top + 36), 22, look.text);
    let field = Rect::sized(area.left + 50, area.top + 14, 330, 44);
    view::field(ui, state, &field, &state.query, Typing::City, (19, look.text), "Stadt oder Land", false);
    ui.hit(field, Act::Search);
    if state.found.is_empty() {
        ui.text(&NORMAL, 16, area.left + 26, area.top + 94, "Diesen Ort kenne ich nicht.", look.soft);
    }
    for (at, city) in state.found.iter().enumerate() {
        let row = Rect::sized(area.left + 12, area.top + 64 + at as i32 * 56, 376, 54);
        let (act, middle) = (Act::Found(at), row.top + 27);
        if ui.is_hot(act) || at == 0 && !state.query.text.is_empty() {
            ui.plate(&row, 16, (look.accent, 28), (0, 0), None);
        }
        let zone = state.minutes(city.zone);
        ui.within(&BOLD, 16, (row.left + 14, middle - 10), 230, city.short(), look.text);
        let away = difference(zone - state.minutes(state.home));
        let below = match city.name.split_once(", ") {
            Some((_, land)) => format!("{land}, {away}"),
            None => away,
        };
        ui.within(&NORMAL, 13, (row.left + 14, middle + 11), 240, &below, look.soft);
        ui.digits(&BOLD, 18, (row.right - 46, middle), 2, &time_text(state.minute_at(zone)), look.text);
        ui.sign(if state.cities.contains(city) { sign::CHECK } else { sign::PLUS }, (row.right - 22, middle), 20, look.accent);
        ui.hit(row, act);
    }
}
