// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Energie“: wann der Bildschirm ausgeht und gesperrt wird, die Ausnahme für Videos und die Ein/Aus-Taste
use crate::{face, taskbar::{choose_from, line, paint_choice}, wallpaper::{self, NyuSetOption}, *};
use grafik::{sign::{self, Stroke}, Color, Path, NORMAL};
use nt::{energy::*, option::*, Status};

const KEY: &str = r"Software\NyuOS\Energie";
const PLAN: &str = "Fristen";
const BUTTON: &str = "Taste";
/// Minuten, 0 = nie
const TIMES: [(&str, u32); 13] = [("Nach 1 Minute", 1), ("Nach 2 Minuten", 2), ("Nach 3 Minuten", 3), ("Nach 5 Minuten", 5), ("Nach 10 Minuten", 10), ("Nach 15 Minuten", 15), ("Nach 20 Minuten", 20),
    ("Nach 30 Minuten", 30), ("Nach 1 Stunde", 60), ("Nach 2 Stunden", 120), ("Nach 3 Stunden", 180), ("Nach 5 Stunden", 300), ("Nie", 0)];
const PRESSES: [(&str, u32); 5] = [("Fragen", BUTTON_ASK), ("Ausschalten", BUTTON_OFF), ("Bildschirm ausschalten", BUTTON_DARK), ("Sperren", BUTTON_LOCK), ("Nichts tun", BUTTON_NOTHING)];
/// Überschrift über einer Karte
const TITLE: i32 = 32;
/// So viel höher ist eine Zeile, wenn das Feld unter dem Text steht.
const BELOW: i32 = 42;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Dark,
    Lock,
    Videos,
    Press,
}

fn plan() -> u32 {
    store::number(KEY, PLAN).filter(|plan| plan & !ENERGY_ALL == 0).unwrap_or(ENERGY_FIRST)
}
fn press() -> u32 {
    store::number(KEY, BUTTON).filter(|press| *press <= BUTTON_NOTHING).unwrap_or(BUTTON_ASK)
}
/// Beim Hochfahren und nach dem Anmelden
pub fn start() {
    unsafe {
        if store::number(KEY, PLAN).is_some() {
            NyuSetOption(OPTION_ENERGY, plan());
        }
        NyuSetOption(OPTION_BUTTON, press());
    }
}
/// Im Kontrollzentrum umgestellt. Dort gilt es schon, leer heißt, dass sich daran nichts geändert hat.
pub fn remember(plan: &str) -> bool {
    plan.is_empty() || plan.parse().is_ok_and(|plan: u32| plan & !ENERGY_ALL == 0 && store::set_number(KEY, PLAN, plan))
}
/// Hat dieser PC eine Taste, die wir hören? Der Kernel weiß es und lehnt sonst ab.
fn has_button() -> bool {
    static KNOWN: AtomicU32 = AtomicU32::new(0);
    if KNOWN.load(Relaxed) == 0 {
        KNOWN.store(if unsafe { NyuSetOption(OPTION_BUTTON, press()) } == Status::NOT_SUPPORTED { 1 } else { 2 }, Relaxed);
    }
    KNOWN.load(Relaxed) == 2
}
fn set(option: u32, name: &str, value: u32) -> Result<(), &'static str> {
    if unsafe { NyuSetOption(option, value) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if store::set_number(KEY, name, value) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}
/// Auswahl eines Felds und was davon gilt
fn choices(what: Do) -> (&'static [(&'static str, u32)], u32) {
    match what {
        Do::Dark => (&TIMES, plan() & ENERGY_DARK),
        Do::Lock => (&TIMES, (plan() & ENERGY_LOCK) / ENERGY_LOCK_ONE),
        _ => (&PRESSES, press()),
    }
}
fn chosen(what: Do) -> &'static str {
    let (all, now) = choices(what);
    all.iter().find(|one| one.1 == now).map_or("", |one| one.0)
}
/// `area` ist das Feld, an dem ein Menü aufgeht.
pub unsafe fn act(window: u64, area: &Rect, what: Do) -> Result<(), &'static str> {
    if what == Do::Videos {
        return set(OPTION_ENERGY, PLAN, plan() ^ ENERGY_VIDEOS);
    }
    let (all, now) = choices(what);
    let names: Vec<&str> = all.iter().map(|one| one.0).collect();
    let Some(at) = choose_from(window, area, &names, all.iter().position(|one| one.1 == now)) else { return Ok(()) };
    match what {
        Do::Dark => set(OPTION_ENERGY, PLAN, plan() & !ENERGY_DARK | all[at].1),
        Do::Lock => set(OPTION_ENERGY, PLAN, plan() & !ENERGY_LOCK | all[at].1 * ENERGY_LOCK_ONE),
        _ => set(OPTION_BUTTON, BUTTON, all[at].1),
    }
}

/// Bildschirm, Sperren, Ruhezustand, dann Videos und Kopieren, dann die Taste. Je drei Abschnitte
fn rows(client: &Rect, scroll: i32) -> [Rect; 6] {
    let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
    let tall = RULE + if width < 420 { BELOW } else { 0 };
    let mut top = HEAD + TITLE - scroll;
    [(tall, 0), (tall, 0), (RULE, 0), (RULE, TITLE + 22), (RULE, 0), (tall, TITLE + 22)].map(|(height, above)| {
        let row = Rect::sized(left, top + above, width, height);
        top = row.bottom;
        row
    })
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    rows(client, scroll)[5].bottom
}
fn field(row: &Rect, what: Do) -> Rect {
    let width = NORMAL.width(chosen(what), 14) + 12 + 32;
    if row.height() == RULE { Rect::sized(row.right - TILE_GAP - width, row.top + 14, width, 32) } else { Rect::sized(row.left + TILE_GAP + if what == Do::Press { 0 } else { 32 }, row.top + 56, width, 32) }
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let [dark, lock, _, videos, _, press] = rows(client, scroll);
    let mut items = vec![(field(&dark, Do::Dark), Do::Dark), (field(&lock, Do::Lock), Do::Lock), (Rect::sized(videos.right - TILE_GAP - 44, videos.top + 18, 44, 24), Do::Videos)];
    items.extend(has_button().then(|| (field(&press, Do::Press), Do::Press)));
    items.into_iter().map(|(area, what)| (area, Action::Energy(what))).collect()
}
pub unsafe fn paint(app: &App, dc: u64, client: &Rect, section: u64) {
    let places = rows(client, app.scroll);
    for (first, last, title) in [(0, 2, "Wenn du nichts tust"), (3, 4, "Ausnahmen"), (5, 5, "Ein-/Aus-Taste am Rechner")] {
        write(dc, section, Rect { top: places[first].top - TITLE, bottom: places[first].top - 6, ..places[first] }, INK, title, LINE);
        card(dc, &places[first].join(&places[last]));
        places[first + 1..=last].iter().for_each(|row| line(dc, row));
    }
    let signs: [&[Stroke]; 3] = [sign::SUN, sign::LOCK, sign::MOON];
    for (row, strokes) in places.iter().zip(signs) {
        face::icon(dc, &Rect::sized(row.left + TILE_GAP, row.top + 20, 20, 20), strokes, MUTED, SURFACE);
    }
    let room = |what: Do| NORMAL.width(chosen(what), 14) + 60;
    let text = |at: usize, left: i32, name: &str, about: &str, room: i32| {
        let row = &places[at];
        label(dc, &Rect { left: row.left + left, bottom: row.top + RULE, ..*row }, name, about, if row.height() == RULE { room } else { 0 });
    };
    text(0, 32, "Bildschirm ausschalten", "Bewegen oder Tippen weckt ihn sofort", room(Do::Dark));
    text(1, 32, "Sperren", "Danach ist PIN oder Kennwort nötig", room(Do::Lock));
    text(2, 32, "Ruhezustand", "Den beherrscht NyuOS noch nicht", 120);
    text(3, 0, "Bei Videos anlassen", "Solange ein Programm etwas abspielt, geht nichts aus", 60);
    text(4, 0, "Solange kopiert oder geladen wird", "Der Bildschirm darf ausgehen, der Rechner arbeitet weiter", 60);
    text(5, 0, "Beim Drücken", if has_button() { "" } else { "Dieser Rechner meldet seine Taste nicht" }, if has_button() { room(Do::Press) } else { 0 });
    // Beides ist keine Wahl: Ohne Ruhezustand arbeitet der Rechner immer weiter.
    for (at, text) in [(2, "Nicht verfügbar"), (4, "Immer")] {
        write(dc, GetStockObject(17), Rect { left: places[at].right - TILE_GAP - 110, right: places[at].right - TILE_GAP, ..places[at] }, MUTED, text, LINE | 2);
    }
    for (area, action) in items(client, app.scroll) {
        match action {
            Action::Energy(Do::Videos) => app.switch(dc, &area, action, plan() & ENERGY_VIDEOS != 0),
            Action::Energy(what) => paint_choice(app, dc, &area, action, chosen(what)),
            _ => {}
        }
    }
}
/// Weißer Blitz auf der Farbe der Seite, 24 mal 24 mit Rand
pub unsafe fn bolt(dc: u64, x: i32, y: i32, back: Color) {
    badge(dc, x, y, back, |canvas, side| {
        let mut path = Path::default();
        // In Zehnteln, die Ecke liegt bei 4
        path.polygon([(130, 45), (70, 130), (115, 130), (110, 195), (170, 110), (125, 110)].map(|(x, y)| ((x - 40) * side * 256 / 160, (y - 40) * side * 256 / 160)));
        canvas.real().path(path, 0xffffff);
    });
}
/// Zeichen in der Mitte eines solchen Felds, 16 mal 16. `work` bekommt auch, wie viele echte Punkte das sind.
pub unsafe fn badge(dc: u64, x: i32, y: i32, back: Color, work: impl FnOnce(&mut Canvas, i32)) {
    let (scale, size) = (wallpaper::scale(), 16);
    let Some(mut image) = Surface::scaled(size, size, scale, back) else { return };
    let side = image.bounds().right;
    work(&mut Canvas::new(&mut image), side);
    let pixels: Vec<u32> = (0..side).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, &Rect::sized(x + 4, y + 4, size, size), pixels.as_ptr(), side, side);
}
