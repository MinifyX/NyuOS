// SPDX-License-Identifier: GPL-2.0-or-later
//! Hell, Gedämpft, Dunkel und nach Uhrzeit: der Block oben auf „Aussehen“ und die Unterseite „Nach Uhrzeit“. Welche Stufe gerade gilt, rechnet der Kernel aus.
use crate::{taskbar::{knob, line}, wallpaper::NyuSetOption, *};
use grafik::{shade::shaded, Pixels};
use nt::{option::*, Status};

const KEY: &str = SHADE_KEY;
const VALUE: &str = "Helligkeit";
const TIMES: &str = "Tageszeiten";
const MODES: [(&str, u32); 4] = [("Hell", SHADE_LIGHT), ("Gedämpft", SHADE_DIM), ("Dunkel", SHADE_DARK), ("Nach Uhrzeit", SHADE_DAY)];
const NAMES: [&str; 4] = ["hell", "ruhiger", "dunkel", "Nacht"];
/// Die beiden Stufen vor „hell“. Sie gehen mit, wenn man es verschiebt.
const MORNING: [&str; 2] = ["dunkel", "ruhiger"];
/// Kleines Fenster in einer Kachel, der Name darunter, und der Abstand der Kacheln
const SMALL: i32 = 72;
const NAME: i32 = 34;
const GAP: i32 = 14;
/// Leiste des Tags, und die Breite eines Griffs
const BAR_TALL: i32 = 46;
const GRIP: i32 = 18;
/// Unter dem Schalter für den Sonnenstand: welcher Ort gilt
const WHERE: i32 = 64;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Mode(u32),
    /// Ein Bit umschalten
    Toggle(u32),
    /// Browser und Webseiten machen mit
    Browsers,
    /// Einer der vier Griffe
    Grip(usize),
}
#[derive(Default)]
pub struct Page {
    held: Option<usize>,
}

fn option() -> u32 {
    store::number(KEY, VALUE).filter(|value| value & !SHADE_ALL == 0).unwrap_or(0)
}
fn times() -> [u32; 4] {
    store::number(KEY, TIMES).and_then(shade_parts).or(shade_parts(SHADE_TIMES_FIRST)).unwrap_or([0; 4])
}
/// Was heute gilt: die eigenen Zeiten oder die der Sonne
fn today() -> [u32; 4] {
    if option() & SHADE_SUN == 0 {
        return times();
    }
    let (place, now) = unsafe { crate::clock::here() };
    nt::sun::times(place, now)
}
fn set(option: u32, name: &str, value: u32) -> Result<(), &'static str> {
    if unsafe { NyuSetOption(option, value) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if store::set_number(KEY, name, value) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}
/// Beim Hochfahren und nach dem Anmelden. Erst die Zeiten, sonst wäre kurz die falsche Stufe da.
pub fn start() {
    unsafe {
        if let Some(times) = store::number(KEY, TIMES) {
            NyuSetOption(OPTION_SHADE_TIMES, times);
        }
        NyuSetOption(OPTION_SHADE, option());
    }
}
/// Merkt sich, was im Kontrollzentrum umgestellt wurde.
pub fn remember() -> bool {
    store::set_number(KEY, VALUE, wallpaper::screen()[27])
}
pub fn act(what: Do) -> Result<(), &'static str> {
    match what {
        Do::Mode(mode) => set(OPTION_SHADE, VALUE, option() & !SHADE_MODE | mode),
        Do::Toggle(bit) => set(OPTION_SHADE, VALUE, option() ^ bit),
        Do::Browsers => {
            let done = store::set_number(KEY, SHADE_BROWSERS, u32::from(!browsers()));
            unsafe { NyuSetOption(OPTION_SHADE_TELL, 0) };
            if done { Ok(()) } else { Err("Das ließ sich nicht merken.") }
        }
        Do::Grip(_) => Ok(()),
    }
}
fn browsers() -> bool {
    store::number(KEY, SHADE_BROWSERS) != Some(0)
}
/// `/hell`, `/gedaempft`, `/dunkel` und `/uhrzeit`
pub fn choose(name: &str) -> Option<bool> {
    let at = ["/hell", "/gedaempft", "/dunkel", "/uhrzeit"].iter().position(|one| *one == name)?;
    Some(act(Do::Mode(MODES[at].1)).is_ok())
}
/// Uhrzeit eines Griffs, so wie der Benutzer Uhrzeiten schreibt
fn clock(step: u32) -> String {
    at_minute(step * 10)
}
fn at_minute(minute: u32) -> String {
    taskbar::time(taskbar::is_twelve(), (minute / 60) as u16, (minute % 60) as u16, None)
}
/// Was in der Zeile auf „Aussehen“ steht
pub fn about() -> String {
    let times = today();
    format!("{} ab {}, dunkel ab {}", if option() & SHADE_MODE == SHADE_DAY { "Hell" } else { "Aus. Hell" }, clock(times[0]), clock(times[2]))
}

/// Für die Ersteinrichtung: welche der vier Stufen gewählt ist, wie sie heißt und wie sie aussieht
pub fn mode() -> usize {
    MODES.iter().position(|mode| mode.1 == option() & SHADE_MODE).unwrap_or(0)
}
pub fn mode_name(at: usize) -> &'static str {
    MODES[at].0
}
pub fn number(at: usize) -> u32 {
    MODES[at].1
}
pub fn choose_mode(at: usize) -> Result<(), &'static str> {
    act(Do::Mode(MODES[at].1))
}

// ---- Oben auf „Aussehen“ ----

/// Die Kacheln, ihre Karte und die Karte darunter
fn block(area: &Rect) -> (Vec<Rect>, Rect, [Rect; 3]) {
    let inner = Rect::sized(area.left + 16, area.top + 16, area.width() - 32, 0);
    let columns = if inner.width() < 480 { 2 } else { 4 };
    let wide = (inner.width() - (columns - 1) * GAP) / columns;
    let tiles: Vec<_> = (0..4).map(|at| Rect::sized(inner.left + at % columns * (wide + GAP), inner.top + at / columns * (SMALL + NAME + 8), wide, SMALL + NAME)).collect();
    let card = Rect { bottom: tiles[3].bottom + 8, ..*area };
    let row = Rect { top: card.bottom + 14, bottom: card.bottom + 14 + RULE, ..*area };
    (tiles, card, [0, 1, 2].map(|at| row.moved(0, at * RULE)))
}
pub fn height(width: i32) -> i32 {
    block(&Rect::sized(0, 0, width, 0)).2[2].bottom
}
pub fn items(area: &Rect) -> Vec<(Rect, Action)> {
    let (tiles, _, [others, web, row]) = block(area);
    let mut items: Vec<_> = tiles.into_iter().zip(MODES).map(|(area, mode)| (area, Action::Shade(Do::Mode(mode.1)))).collect();
    items.extend([(knob(&others), Action::Shade(Do::Toggle(SHADE_CALM_OTHERS))), (knob(&web), Action::Shade(Do::Browsers)), (knob(&row), Action::Shade(Do::Toggle(SHADE_KEEPS_PICTURE)))]);
    items
}
/// Ein Fenster in dieser Stufe, von `from` bis `to` in Spalten
fn window(canvas: &mut Canvas, size: (i32, i32), shade: u32) {
    let own = |color| shaded(color, shade);
    canvas.fill(&Rect::new(0, 0, size.0, size.1), own(if shade >= grafik::shade::DARK { CANVAS } else { grafik::theme::FRAME }));
    canvas.rounded(&Rect::new(12, 12, size.0 - 12, size.1 + 12), 7, own(SURFACE));
    for (top, part) in [(24, 45), (38, 63)] {
        canvas.pill(&Rect::sized(22, top, (size.0 - 24) * part / 100, 6), grafik::mix(own(SURFACE), own(INK), 44));
    }
}
/// Die Vorschau einer Stufe
pub fn tile_picture(size: (i32, i32), mode: u32) -> Option<Surface> {
    let mut image = Surface::scaled(size.0, size.1, wallpaper::scale(), 0)?;
    window(&mut Canvas::new(&mut image), size, [0, 100, 150, 0][mode as usize]);
    if mode == SHADE_DAY {
        // Rechts von einer schrägen Linie ist es dunkel.
        if let Some(mut night) = Surface::scaled(size.0, size.1, wallpaper::scale(), 0) {
            window(&mut Canvas::new(&mut night), size, 150);
            let (wide, high) = (image.bounds().right, image.bounds().bottom);
            for y in 0..high {
                let from = (wide * 56 / 100 - y * wide * 16 / 100 / high.max(1)).clamp(0, wide) as usize;
                image.row(y)[from..].copy_from_slice(&night.read(y)[from..]);
            }
        }
    }
    Some(image)
}
pub unsafe fn paint(app: &App, dc: u64, area: &Rect) {
    let (tiles, whole, [others, web, row]) = block(area);
    let (now, tone) = (option(), page_color(LOOK));
    card(dc, &whole);
    card(dc, &others.join(&row));
    for (tile, (name, mode)) in tiles.iter().zip(MODES) {
        let (action, chosen) = (Action::Shade(Do::Mode(mode)), now & SHADE_MODE == mode);
        let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
        let place = Rect { bottom: tile.top + SMALL, ..*tile };
        if chosen || hot || focus {
            let ring = if focus { color(INK) } else if chosen { gui::color(grafik::readable(tone)) } else { color(CONTROL) };
            round(dc, &place.grown(4), 14, ring, ring);
            round(dc, &place.grown(2), 12, color(SURFACE), color(SURFACE));
        }
        let size = (place.width(), place.height());
        look::framed(dc, &place, 10, SURFACE, tile_picture(size, mode));
        write(dc, if chosen { app.fonts[1] } else { GetStockObject(17) }, Rect { top: place.bottom + 7, ..*tile }, INK, name, LINE | 1);
    }
    let bit = SHADE_CALM_OTHERS;
    mark(dc, grafik::sign::MOON, &Rect::sized(others.left + TILE_GAP - 2, others.top + 15, 30, 30), tone, SURFACE);
    label(dc, &Rect { left: others.left + 42, ..others }, "Fremde Programme dämpfen", "Wer kein dunkles Aussehen hat, blendet abends weniger", 60);
    app.switch(dc, &knob(&others), Action::Shade(Do::Toggle(bit)), now & bit != 0);
    line(dc, &web);
    mark(dc, grafik::sign::GLOBE, &Rect::sized(web.left + TILE_GAP - 2, web.top + 15, 30, 30), page_color(NETWORK), SURFACE);
    label(dc, &Rect { left: web.left + 42, ..web }, "Browser und Webseiten", if browsers() { "Machen mit" } else { "Bleiben hell" }, 60);
    app.switch(dc, &knob(&web), Action::Shade(Do::Browsers), browsers());
    line(dc, &row);
    let bit = SHADE_KEEPS_PICTURE;
    mark(dc, grafik::sign::SCREEN, &Rect::sized(row.left + TILE_GAP - 2, row.top + 15, 30, 30), tone, SURFACE);
    label(dc, &Rect { left: row.left + 42, ..row }, "Hintergrund wechselt mit", "Das Bild wird abends auch dunkler", 60);
    app.switch(dc, &knob(&row), Action::Shade(Do::Toggle(bit)), now & bit == 0);
}

// ---- Nach Uhrzeit ----

struct Parts {
    day: Rect,
    bar: Rect,
    sun: Rect,
    wait: Rect,
}
fn parts(client: &Rect, scroll: i32) -> Parts {
    let day = Rect::sized(side(client) + EDGE, HEAD - scroll, client.right - side(client) - 2 * EDGE, 52 + BAR_TALL + 62);
    let bar = Rect::sized(day.left + 18, day.top + 52, day.width() - 36, BAR_TALL);
    let sun = Rect { top: day.bottom + 14, bottom: day.bottom + 14 + RULE + if option() & SHADE_SUN != 0 { WHERE } else { 0 }, ..day };
    Parts { day, bar, sun, wait: Rect { top: sun.bottom + 14, bottom: sun.bottom + 14 + RULE, ..day } }
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    parts(client, scroll).wait.bottom
}
/// Mitte des Griffs für diese Zeit
fn place(bar: &Rect, step: u32) -> i32 {
    spot(bar, step * 10)
}
fn spot(bar: &Rect, minute: u32) -> i32 {
    bar.left + GRIP / 2 + (bar.width() - GRIP) * minute as i32 / 1440
}
pub fn day_items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let parts = parts(client, scroll);
    let sun = option() & SHADE_SUN != 0;
    // Die Sonne lässt sich nicht verschieben.
    let mut items: Vec<_> = times().iter().enumerate().filter(|_| !sun).map(|(at, &step)| (Rect::sized(place(&parts.bar, step) - GRIP / 2, parts.bar.top - 5, GRIP, BAR_TALL + 10), Action::Shade(Do::Grip(at)))).collect();
    items.push((knob(&Rect { bottom: parts.sun.top + RULE, ..parts.sun }), Action::Shade(Do::Toggle(SHADE_SUN))));
    if sun {
        items.push((change(&parts.sun), Action::Page(ZONES)));
    }
    items.push((knob(&parts.wait), Action::Shade(Do::Toggle(SHADE_AT_ONCE))));
    items
}
/// Schiebt einen Griff dorthin, höchstens bis kurz vor seine Nachbarn.
fn slide(at: usize, to: i32) -> Result<(), &'static str> {
    let old = times();
    let mut new = old;
    let steps = SHADE_STEPS as i32;
    // Vom alten Platz aus Schritt für Schritt, so überspringt er keinen anderen. Über Mitternacht zieht man nicht, dafür gibt es die Tasten.
    let way = to - old[at] as i32;
    for _ in 0..way.abs() {
        let mut next = new;
        next[at] = (new[at] as i32 + way.signum()).rem_euclid(steps) as u32;
        if shade_parts(shade_times(next)).is_none() {
            break;
        }
        new = next;
    }
    if new == old { Ok(()) } else { set(OPTION_SHADE_TIMES, TIMES, shade_times(new)) }
}
fn change(sun: &Rect) -> Rect {
    Rect::sized(sun.right - TILE_GAP - 100, sun.top + RULE + (WHERE - 32) / 2, 100, 32)
}
impl Page {
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
    pub fn grab(&mut self, at: usize) {
        self.held = Some(at);
    }
    pub fn let_go(&mut self) {
        self.held = None;
    }
    pub fn drag(&self, client: &Rect, scroll: i32, x: i32) -> Result<(), &'static str> {
        let (Some(at), bar) = (self.held, parts(client, scroll).bar) else { return Ok(()) };
        let long = (bar.width() - GRIP).max(1);
        let to = ((x - bar.left - GRIP / 2) * SHADE_STEPS as i32 + long / 2) / long;
        slide(at, to.clamp(0, SHADE_STEPS as i32 - 1))
    }
}
/// Pfeiltasten auf einem Griff. `None`, wenn die Taste nichts damit zu tun hat
pub fn slide_key(what: Do, code: u32) -> Option<Result<(), &'static str>> {
    let Do::Grip(at) = what else { return None };
    let old = times()[at] as i32;
    match code {
        0x25 => Some(slide(at, old - 1)),
        0x27 => Some(slide(at, old + 1)),
        _ => None,
    }
}
/// Minuten seit Mitternacht
unsafe fn local_minute() -> u32 {
    let (place, now) = crate::clock::here();
    (nt::zone::PLACES[place].zone().to_local(now) / 600_000_000 % 1440) as u32
}
/// Wartet der Wechsel gerade darauf, dass jemand eine Pause macht?
fn is_waiting() -> bool {
    let dark = |shade: u32| shade >= grafik::shade::DARK;
    option() & (SHADE_MODE | SHADE_AT_ONCE) == SHADE_DAY && dark(shade_at(today(), unsafe { local_minute() })) != dark(wallpaper::screen()[26])
}
/// Der Tag als Streifen, von Mitternacht bis Mitternacht
fn strip(size: (i32, i32), times: [u32; 4], back: u32) -> Option<Surface> {
    let mut image = Surface::scaled(size.0, size.1, wallpaper::scale(), back)?;
    let wide = image.bounds().right;
    let row: Vec<u32> = (0..wide).map(|x| {
        let shade = shade_at(times, (x * 1439 / (wide - 1).max(1)) as u32);
        // Der Verlauf soll zu sehen sein, deshalb geht er hier weiter als auf den Flächen.
        if shade == 0 { 0xf4f5fa } else if shade <= 100 { grafik::mix(0xf4f5fa, 0x9b9dab, shade * 255 / 100) } else { grafik::mix(0x4a4860, 0x12111a, (shade - 101) * 255 / 99) }
    }).collect();
    // Das System wechselt in Stufen. Auf dem Streifen läuft jede weich in die nächste, eine Dreiviertelstunde nach beiden Seiten.
    let (count, reach) = (row.len(), row.len() / 32);
    let row: Vec<u32> = (0..count).map(|x| {
        let around = || (0..=2 * reach).map(|i| row[(x + count + i - reach) % count]);
        [16, 8, 0].iter().fold(0, |all, shift| all | around().map(|color| color >> shift & 255).sum::<u32>() / (2 * reach as u32 + 1) << shift)
    }).collect();
    (0..image.bounds().bottom).for_each(|y| image.row(y).copy_from_slice(&row));
    Some(image)
}
pub fn thumb(size: (i32, i32)) -> Option<Surface> {
    strip(size, times(), 0)
}
pub unsafe fn paint_day(app: &App, dc: u64, client: &Rect) {
    let (Parts { day, bar, sun, wait }, times, tone) = (parts(client, app.scroll), today(), grafik::readable(page_color(LOOK)));
    card(dc, &day);
    write(dc, app.fonts[1], Rect { top: day.top + 14, bottom: day.top + 40, left: bar.left, right: bar.right }, INK, "Dein Tag", LINE);
    if option() & SHADE_MODE != SHADE_DAY {
        write(dc, GetStockObject(17), Rect { top: day.top + 14, bottom: day.top + 40, left: bar.left + 80, right: bar.right }, MUTED, "Gilt, sobald „Nach Uhrzeit“ gewählt ist", LINE | 2);
    }
    look::framed(dc, &bar, 12, SURFACE, strip((bar.width(), bar.height()), times, 0));
    // Rücken zwei Griffe zusammen, weichen ihre Texte aus.
    let marks: Vec<(u32, &str)> = times.iter().map(|step| step * 10).zip(NAMES).chain(shade_morning(times).into_iter().zip(MORNING)).collect();
    let widths: Vec<i32> = marks.iter().map(|&(minute, name)| grafik::BOLD.width(&at_minute(minute), 14).max(grafik::NORMAL.width(name, 14)) + 4).collect();
    let mut order = [0, 1, 2, 3, 4, 5];
    order.sort_by_key(|&at| marks[at].0);
    let mut left = [0; 6];
    let mut free = bar.left - 8;
    for at in order {
        left[at] = (spot(&bar, marks[at].0) - widths[at] / 2).max(free);
        free = left[at] + widths[at];
    }
    let mut most = bar.right + 8;
    for at in order.into_iter().rev() {
        left[at] = left[at].min(most - widths[at]);
        most = left[at];
    }
    let by_sun = option() & SHADE_SUN != 0;
    // Wo der Tag gerade steht
    let minute = unsafe { local_minute() };
    let now = spot(&bar, minute);
    round(dc, &Rect::sized(now - 2, bar.top - 5, 4, BAR_TALL + 10), 2, color(SURFACE), color(SURFACE));
    round(dc, &Rect::sized(now - 1, bar.top - 5, 2, BAR_TALL + 10), 1, color(INK), color(INK));
    round(dc, &Rect::sized(now - 4, bar.top - 9, 8, 8), 4, color(INK), color(INK));
    for (at, &(minute, name)) in marks.iter().enumerate() {
        let action = Action::Shade(Do::Grip(at));
        let lit = app.hot == Some(action) || app.shade.held == Some(at) || app.keys && app.focus == action;
        let grip = Rect::sized(spot(&bar, minute) - GRIP / 2, bar.top - 5, GRIP, BAR_TALL + 10);
        if by_sun || at >= NAMES.len() {
            let line = Rect::sized(spot(&bar, minute) - 1, bar.top, 2, BAR_TALL);
            round(dc, &line, 1, gui::color(tone), gui::color(tone));
        } else {
            round(dc, &grip, GRIP / 2, gui::color(tone), gui::color(tone));
            let inner = grip.grown(if lit { -3 } else { -2 });
            round(dc, &inner, inner.width() / 2, gui::color(0xffffff), gui::color(0xffffff));
        }
        let text = Rect::sized(left[at], bar.bottom + 8, widths[at], 20);
        write(dc, app.fonts[1], text, INK, &at_minute(minute), LINE | 1);
        write(dc, GetStockObject(17), text.moved(0, 19), MUTED, name, LINE | 1);
    }
    card(dc, &sun);
    let row = Rect { bottom: sun.top + RULE, ..sun };
    mark(dc, grafik::sign::SUN, &Rect::sized(row.left + TILE_GAP - 2, row.top + 15, 30, 30), page_color(LOOK), SURFACE);
    label(dc, &Rect { left: row.left + 42, ..row }, "Nach Sonnenstand", "Hell und dunkel, so wie es draußen ist", 60);
    app.switch(dc, &knob(&row), Action::Shade(Do::Toggle(SHADE_SUN)), by_sun);
    if by_sun {
        let place = Rect { top: row.bottom, right: change(&sun).left, ..sun };
        line(dc, &place.join(&Rect { left: sun.right - 1, right: sun.right, ..place }));
        let city = nt::zone::PLACES[crate::clock::here().0].cities.split(',').next().unwrap_or("");
        label(dc, &Rect { left: place.left + 42, ..place }, &format!("Dein Ort: ungefähr {city}"), "Dafür braucht NyuOS deinen Standort. Er bleibt auf diesem PC.", 0);
        app.button(dc, &change(&sun), Action::Page(ZONES), "Ändern");
    }
    card(dc, &wait);
    mark(dc, grafik::sign::KEYBOARD, &Rect::sized(wait.left + TILE_GAP - 2, wait.top + 15, 30, 30), page_color(KEYS), SURFACE);
    label(dc, &Rect { left: wait.left + 42, ..wait }, "Nicht beim Tippen oder im Vollbild", if is_waiting() { "Wartet gerade, bis du eine Pause machst" } else { "Der Wechsel wartet, bis du eine Pause machst" }, 60);
    app.switch(dc, &knob(&wait), Action::Shade(Do::Toggle(SHADE_AT_ONCE)), option() & SHADE_AT_ONCE == 0);
}
