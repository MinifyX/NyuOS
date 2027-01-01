// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Aussehen“: oben das Wichtigste, darunter die Wege zu den Unterseiten. Hier stehen auch „Startmenü und Bewegung“ und
//! „Symbole und Farben“ und das Feld mit Vorschau, aus dem jede Auswahl besteht.
use crate::{preview::{self, Show}, taskbar::{self, Do, PICK}, *};
use grafik::Pixels;
use nt::option::*;

/// Höhe der Vorschau oben und der Karte daneben
const TOP: i32 = 150;
pub const ROW: i32 = 54;
/// Bild am Anfang einer Zeile
const THUMB: (i32, i32) = (62, 39);
/// Abstand zwischen zwei Feldern, ihr Rand bis zum Bild, und Platz für den Namen darunter
const GAP: i32 = 10;
const FRAME: i32 = 9;
const NAME: i32 = 34;
const SMALL: i32 = 18;
/// Höhe einer Überschrift samt Abstand
pub const TITLE: i32 = 32;
/// Abstand zum nächsten Abschnitt
pub const REST: i32 = 22;
const MOTIONS: [(&str, &str, u32); 5] = [("Keine", "Sofort da", BAR_MOTION_NONE), ("Aufklappen", "Wächst heraus", BAR_MOTION_ONE), ("Hochgleiten", "Von unten", 2 * BAR_MOTION_ONE),
    ("Nacheinander", "Zeile für Zeile", 0), ("Kreis", "Vom Knopf aus", 3 * BAR_MOTION_ONE)];
/// Vom Sperrbild zum Schreibtisch, siehe `BAR_UNLOCK`
const UNLOCKS: [(&str, &str, u32); 6] = [("Keine", "Sofort da", BAR_UNLOCK_NONE), ("Überblenden", "Ruhig", 2 * BAR_UNLOCK_ONE), ("Hochgleiten", "Wie ein Vorhang", 3 * BAR_UNLOCK_ONE),
    ("Nacheinander", "Teil für Teil", 4 * BAR_UNLOCK_ONE), ("Durch den Ring", "Der Ring öffnet sich", 0), ("Zum Startknopf", "Der Ring fliegt", BAR_UNLOCK_ONE)];
const PANES: [(&str, u32); 3] = [("Fest", BAR_SOLID), ("Milchglas", 0), ("Glas", BAR_GLASS)];
/// Auf den ruhigen Bildern mit dem Ring sähe jedes Material gleich aus.
const COLORFUL: &str = r"C:\Windows\Bilder\Mondnacht.png";

/// Felder mit einem Bild von dieser Höhe
pub fn ops(area: &Rect, count: i32, least: i32, tall: i32, about: bool) -> Vec<Rect> {
    fields(area, count, least, FRAME + tall + NAME + if about { SMALL } else { 0 })
}
/// Felder nebeneinander. Werden sie zu schmal, stehen sie in mehreren Reihen.
fn fields(area: &Rect, count: i32, least: i32, height: i32) -> Vec<Rect> {
    let mut columns = count;
    while columns > 1 && (area.width() + GAP) / columns - GAP < least {
        columns = (columns + 1) / 2;
    }
    let edge = |at: i32| area.left + at * (area.width() + GAP) / columns;
    (0..count).map(|at| {
        let (column, top) = (at % columns, area.top + at / columns * (height + GAP));
        Rect::new(edge(column), top, edge(column + 1) - GAP, top + height)
    }).collect()
}
/// Das Bild in einem Feld
fn inside(op: &Rect, about: bool) -> Rect {
    Rect::new(op.left + FRAME, op.top + FRAME, op.right - FRAME, op.bottom - NAME - if about { SMALL } else { 0 })
}
fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}

/// Vorschau, Karte daneben und Karte mit den Zeilen
fn parts(client: &Rect, scroll: i32) -> [Rect; 3] {
    let all = whole(client, HEAD - scroll + shade::height(whole(client, 0, 0).width()) + 14, TOP);
    // Schmal steht die Karte unter der Vorschau.
    let (desk, first) = if all.width() < 500 { (all, all.moved(0, TOP + 14)) } else { (Rect { right: all.left + 228, ..all }, Rect { left: all.left + 228 + 14, ..all }) };
    [desk, first, whole(client, first.bottom + 14, ROW * subs().count() as i32)]
}
fn subs() -> impl Iterator<Item = usize> {
    (SUB..SUB + SUBS.len()).filter(|&page| parent(page) == LOOK)
}
/// Zeile einer Karte, die weiterführt: Linie darüber, Fläche unter dem Zeiger und rechts der Pfeil. Liegt der Zeiger darauf?
pub unsafe fn way(app: &App, dc: u64, area: &Rect, action: Action, first: bool) -> bool {
    let focus = app.keys && app.focus == action;
    let lit = focus || app.hot == Some(action);
    if lit {
        round(dc, &area.grown(-4), CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { ELEVATED }));
    } else if !first {
        taskbar::line(dc, area);
    }
    gallery::icon(dc, area.right - TILE_GAP - 10, (area.top + area.bottom) / 2, 16, &[&[(-2, -4), (2, 0), (-2, 4)]], MUTED);
    lit
}
/// Feld mit der Größe
fn size_field(card: &Rect) -> Rect {
    Rect::sized(card.left + TILE_GAP, card.top + 52, card.width() - 2 * TILE_GAP, 34)
}
/// Alles auf „Startmenü und Bewegung“
struct Motion {
    kinds: Vec<Rect>,
    unlocks: Vec<Rect>,
    pace: Rect,
    panes: Vec<Rect>,
    calm: Rect,
}
fn motion(client: &Rect, scroll: i32) -> Motion {
    let kinds = ops(&whole(client, HEAD + TITLE - 6 - scroll, 0), 5, 108, 84, true);
    let hint = kinds[4].bottom + 8;
    let unlocks = ops(&whole(client, hint + 24 + REST + TITLE, 0), 6, 108, 84, true);
    let pace = whole(client, unlocks[5].bottom + 14, PICK);
    let panes = ops(&whole(client, pace.bottom + REST + TITLE, 0), 3, 150, 74, false);
    let calm = whole(client, panes[2].bottom + 14, RULE);
    Motion { kinds, unlocks, pace, panes, calm }
}
/// Beide Arten und die Karte mit den Farben, darunter der Schalter fürs Hintergrundbild
fn tints(client: &Rect, scroll: i32) -> (Vec<Rect>, Rect) {
    let ways = ops(&whole(client, HEAD - scroll, 0), 2, 150, 74, true);
    let card = whole(client, ways[1].bottom + REST + TITLE, 2 * RULE);
    (ways, card)
}
pub fn bottom(page: usize, client: &Rect, scroll: i32) -> i32 {
    match page {
        MOTION => motion(client, scroll).calm.bottom,
        DAY => shade::bottom(client, scroll),
        TINTS => {
            let (ways, card) = tints(client, scroll);
            if tint().is_some() { card.bottom } else { ways[1].bottom }
        }
        _ => parts(client, scroll)[2].bottom,
    }
}
pub fn items(page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let choose = |bits: u32, value: u32| Action::Bar(Do::Choose(bits, value));
    match page {
        MOTION => {
            let motion = motion(client, scroll);
            let mut items: Vec<_> = motion.kinds.into_iter().zip(MOTIONS).map(|(area, kind)| (area, choose(BAR_MOTION, kind.2))).collect();
            items.extend(motion.unlocks.into_iter().zip(UNLOCKS).map(|(area, kind)| (area, choose(BAR_UNLOCK, kind.2))));
            items.extend(taskbar::pick_items(&motion.pace, BAR_PACE));
            items.extend(motion.panes.into_iter().zip(PANES).map(|(area, pane)| (area, choose(BAR_PANE, pane.1))));
            items.push((taskbar::knob(&motion.calm), Action::Bar(Do::Toggle(BAR_CALM))));
            items
        }
        DAY => shade::day_items(client, scroll),
        TINTS => {
            let (ways, card) = tints(client, scroll);
            let mut items: Vec<_> = ways.into_iter().zip([false, true]).map(|(area, on)| (area, Action::Tint(on))).collect();
            if tint().is_some() {
                let place = |i: usize| Rect::sized(card.left + TILE_GAP + 38 * i as i32, card.top + 15, 30, 30);
                items.extend((0..wallpaper::SWATCHES.len()).map(|i| (place(i), Action::Color(i))));
                items.push((place(wallpaper::SWATCHES.len()), Action::OwnColor));
                items.push((taskbar::knob(&Rect { top: card.top + RULE, ..card }), Action::PictureColor));
            }
            items
        }
        _ => {
            let ([_, first, rows], info) = (parts(client, scroll), wallpaper::screen());
            let field = size_field(&first);
            let mut items = shade::items(&whole(client, HEAD - scroll, 0));
            for (up, left) in [(false, field.left), (true, field.right - 44)] {
                if wallpaper::step(&info, up).is_some() {
                    items.push((Rect::sized(left, field.top, 44, field.height()), Action::Size(up)));
                }
            }
            items.extend((0..).zip(subs()).map(|(at, page)| (Rect::sized(rows.left, rows.top + ROW * at, rows.width(), ROW), Action::Page(page))));
            items
        }
    }
}
/// Was eine Auswahl vorführt, solange der Zeiger darauf steht
pub fn show_of(action: Action) -> Option<Show> {
    Some(match action {
        Action::Bar(Do::Choose(BAR_MOTION, value)) => Show::Menu(value / BAR_MOTION_ONE),
        Action::Bar(Do::Choose(BAR_UNLOCK, value)) => Show::Unlock(value / BAR_UNLOCK_ONE, taskbar::look()),
        _ => return None,
    })
}

/// Rand und Fläche eines Felds
unsafe fn field(app: &App, dc: u64, area: &Rect, action: Action, chosen: bool) {
    let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
    if focus {
        round(dc, &area.grown(3), 15, color(CANVAS), color(INK));
    }
    let edge = color(if chosen { ACCENT } else if hot { CONTROL } else { BORDER });
    round(dc, area, 12, if chosen { edge } else { color(SURFACE) }, edge);
    if chosen {
        round(dc, &area.grown(-2), 10, color(SURFACE), color(SURFACE));
    }
}
/// Feld einer Auswahl: Karte, Bild, Name und vielleicht eine Zeile dazu. Das Bild kommt von `work`.
#[allow(clippy::too_many_arguments)]
pub unsafe fn op(app: &App, dc: u64, area: &Rect, action: Action, chosen: bool, name: &str, about: &str, work: impl FnOnce((i32, i32)) -> Option<Surface>) {
    field(app, dc, area, action, chosen);
    let place = inside(area, !about.is_empty());
    framed(dc, &place, 10, SURFACE, work((place.width(), place.height())));
    let line = Rect { top: place.bottom + 6, bottom: place.bottom + 27, left: area.left + 4, right: area.right - 4 };
    write(dc, GetStockObject(17), line, INK, name, LINE | 1);
    write(dc, GetStockObject(17), line.moved(0, 19), MUTED, about, LINE | 1);
}
/// Bild mit dünnem Rand. Fehlt der Speicher dafür, bleibt die Fläche leer.
pub unsafe fn framed(dc: u64, area: &Rect, radius: i32, behind: u32, image: Option<Surface>) {
    let own = |color| grafik::washed(color, tint());
    if let Some(image) = image {
        preview::show(dc, area, &image, radius, own(behind), Some(own(BORDER)));
    }
}
unsafe fn head(app: &App, dc: u64, client: &Rect, top: i32, text: &str) {
    write(dc, app.fonts[1], whole(client, top - TITLE, TITLE - 6), INK, text, LINE);
}
/// Das Startmenü auf dem eigenen Hintergrund
fn menu(app: &App, action: Action, at: u32, size: (i32, i32)) -> Option<Surface> {
    let mut image = preview::screen(app.grounds.borrow_mut(), &app.chosen, size, false)?;
    preview::menu(&mut image, size, taskbar::look(), at, app.playing(action));
    Some(image)
}
/// Vom Sperrbild zum Schreibtisch, ebenso
fn unlock(app: &App, action: Action, at: u32, size: (i32, i32)) -> Option<Surface> {
    let ground = |key: &str| preview::screen(app.grounds.borrow_mut(), key, size, false);
    let (desk, lock) = (ground(&app.chosen)?, ground(app.lock.picture().unwrap_or(&app.chosen))?);
    preview::unlock(desk, lock, size, taskbar::look(), at, app.playing(action))
}
/// Nächstes Bild einer Vorschau, ohne den Rest neu zu zeichnen
pub unsafe fn frame(app: &App, dc: u64, client: &Rect, action: Action) {
    let Action::Bar(Do::Choose(bits, value)) = action else { return };
    if let Some((area, _)) = items(app.page, client, app.scroll).into_iter().find(|item| item.1 == action) {
        let place = inside(&area, true);
        let size = (place.width(), place.height());
        framed(dc, &place, 10, SURFACE, if bits == BAR_UNLOCK { unlock(app, action, value / BAR_UNLOCK_ONE, size) } else { menu(app, action, value / BAR_MOTION_ONE, size) });
    }
}

pub unsafe fn paint(app: &App, dc: u64, client: &Rect) {
    match app.page {
        MOTION => paint_motion(app, dc, client),
        TINTS => paint_tints(app, dc, client),
        DAY => shade::paint_day(app, dc, client),
        _ => paint_first(app, dc, client),
    }
}
unsafe fn paint_first(app: &App, dc: u64, client: &Rect) {
    let ([desk, first, rows], info, look, normal) = (parts(client, app.scroll), wallpaper::screen(), taskbar::look(), GetStockObject(17));
    let size = (desk.width(), desk.height());
    shade::paint(app, dc, &whole(client, HEAD - app.scroll, 0));
    framed(dc, &desk, 10, CANVAS, self::desk(app, size).map(|mut image| {
        let part = |left: i32, top: i32, width: i32, height: i32| Rect::sized(size.0 * left / 100, size.1 * top / 100, size.0 * width / 100, size.1 * height / 100);
        let canvas = &mut Canvas::new(&mut image);
        preview::window(canvas, &part(14, 14, 46, 52));
        preview::window(canvas, &part(46, 26, 40, 48));
        preview::bar(canvas, &Rect::new(0, 0, size.0, size.1).grown(-8), look, 16, true);
        image
    }));
    card(dc, &first);
    let field = size_field(&first);
    write(dc, app.fonts[1], Rect { top: first.top + 16, bottom: first.top + 42, ..field }, INK, "Größe von Text und Fenstern", LINE);
    round(dc, &field, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
    write(dc, normal, field, INK, &format!("{} %", info[7]), LINE | 1);
    let about = match (wallpaper::step(&info, false), wallpaper::step(&info, true)) {
        (None, None) => "Mehr als 100 % passt auf diesen Bildschirm nicht.".into(),
        _ => format!("Für diesen Bildschirm empfohlen: {} %", info[18]),
    };
    // DT_WORDBREAK
    write(dc, normal, Rect { top: field.bottom + 8, bottom: first.bottom - 6, ..field }, MUTED, &about, 0x10);
    card(dc, &rows);
    for (area, action) in items(LOOK, client, app.scroll) {
        match action {
            Action::Size(up) => app.button(dc, &area, action, if up { "+" } else { "−" }),
            Action::Page(page) => {
                let lit = way(app, dc, &area, action, page == SUB);
                let thumb = Rect::sized(area.left + TILE_GAP, area.top + (ROW - THUMB.1) / 2, THUMB.0, THUMB.1);
                framed(dc, &thumb, 7, if lit { ELEVATED } else { SURFACE }, small(app, page, THUMB));
                label(dc, &Rect { left: thumb.right - TILE_GAP + 12, ..area }, name(page), &state(app, page), 28);
            }
            _ => {}
        }
    }
}
/// So dunkel, wie der Hintergrund gerade wirklich ist
pub fn at_night(image: &mut Surface) {
    if wallpaper::screen()[27] & SHADE_KEEPS_PICTURE == 0 {
        let night = grafik::shade::night(grafik::shade::shade());
        (0..image.bounds().bottom).for_each(|y| grafik::shade::darken(image.row(y), night));
    }
}
/// Der Schreibtisch, so wie er gerade aussieht: mit dem Bild für den Abend, wenn es eines gibt
fn desk(app: &App, size: (i32, i32)) -> Option<Surface> {
    if let Some(series) = wallpaper::Series::of(&app.chosen) {
        let (from, to, share) = wallpaper::scene();
        let [first, second] = [from, to].map(|at| preview::screen(app.grounds.borrow_mut(), &series.at(at), size, false));
        let (mut image, second) = (first?, second?);
        (0..image.bounds().bottom).for_each(|y| image.row(y).iter_mut().zip(second.read(y)).for_each(|(pixel, &other)| *pixel = grafik::mix(*pixel, other, share)));
        return Some(image);
    }
    let share = if wallpaper::screen()[27] & SHADE_KEEPS_PICTURE == 0 { grafik::shade::share(grafik::shade::shade()) } else { 0 };
    let mut image = preview::screen(app.grounds.borrow_mut(), &app.chosen, size, false)?;
    match wallpaper::evening_of(&app.chosen).and_then(|key| preview::screen(app.grounds.borrow_mut(), &key, size, false)) {
        Some(evening) => (0..image.bounds().bottom).for_each(|y| image.row(y).iter_mut().zip(evening.read(y)).for_each(|(pixel, &other)| *pixel = grafik::mix(*pixel, other, share))),
        None => at_night(&mut image),
    }
    Some(image)
}
/// Links von einer schrägen Linie der Tag, rechts davon die Nacht
pub fn day_and_night(app: &App, size: (i32, i32)) -> Option<Surface> {
    let mut image = preview::screen(app.grounds.borrow_mut(), &app.chosen, size, false)?;
    let evening = wallpaper::evening_of(&app.chosen).and_then(|key| preview::screen(app.grounds.borrow_mut(), &key, size, false));
    let (wide, high) = (image.bounds().right, image.bounds().bottom);
    for y in 0..high {
        let from = (wide * 58 / 100 - y * wide * 16 / 100 / high.max(1)).clamp(0, wide) as usize;
        match &evening {
            Some(evening) => image.row(y)[from..].copy_from_slice(&evening.read(y)[from..]),
            None => grafik::shade::darken(&mut image.row(y)[from..], grafik::shade::night(grafik::shade::NIGHT)),
        }
    }
    Some(image)
}
/// Das kleine Bild am Anfang der Zeile
fn small(app: &App, page: usize, size: (i32, i32)) -> Option<Surface> {
    let all = Rect::new(0, 0, size.0, size.1);
    let own = |color: u32| grafik::washed(color, tint());
    if page == CONSOLE {
        return console::thumb(size);
    }
    if page == DAY {
        return shade::thumb(size);
    }
    if matches!(page, PICTURE | LOCK) {
        let mut image = match app.lock.picture().filter(|_| page == LOCK) {
            Some(key) => {
                let mut image = preview::screen(app.grounds.borrow_mut(), key, size, false)?;
                at_night(&mut image);
                image
            }
            None => desk(app, size)?,
        };
        if page == LOCK {
            let (text, ink) = (taskbar::time(taskbar::is_twelve(), 13, 42, None), if grafik::is_light(&image, &image.bounds()) { INK } else { 0xffffff });
            let text = text.trim_end_matches(" PM");
            let left = (size.0 - grafik::BOLD.width(text, 12)) / 2;
            Canvas::new(&mut image).text(&mut grafik::TextCache::new(), &grafik::BOLD, 12, left, (size.1 - grafik::BOLD.line(12)) / 2, text, ink);
        }
        return Some(image);
    }
    let mut image = Surface::scaled(size.0, size.1, wallpaper::scale(), own(if page == TINTS { SURFACE } else { HAIRLINE }))?;
    let canvas = &mut Canvas::new(&mut image);
    match page {
        // Zwei Karten übereinander
        NEWS => for (top, wide) in [(5, 40), (20, 40)] {
            canvas.field(&Rect::sized((size.0 - wide) / 2, top, wide, 13), 4, own(SURFACE), own(SURFACE));
            canvas.rounded(&Rect::sized((size.0 - wide) / 2 + 4, top + 3, 7, 7), 2, own(ACCENT));
        },
        BAR => preview::bar(canvas, &all.grown(-4), taskbar::look(), 9, false),
        MOTION => canvas.field(&Rect::sized(6, 6, 22, 25), 4, own(BORDER), own(SURFACE)),
        _ => for (i, color) in (0..).zip([0xff4d8d, 0xffd93b, 0x38b6ff]) {
            canvas.rounded(&Rect::sized(size.0 / 2 - 17 + 13 * i, size.1 / 2 - 4, 9, 9), 4, tint().map_or(color, grafik::readable));
        },
    }
    Some(image)
}
/// Was dort gerade gilt
fn state(app: &App, page: usize) -> String {
    match page {
        PICTURE => wallpaper::name(&app.chosen),
        LOCK => app.lock.about(),
        BAR => taskbar::about(),
        CONSOLE => console::about(),
        DAY => shade::about(),
        NEWS => app.news.about().into(),
        MOTION if taskbar::look() & BAR_CALM != 0 => "Weniger Bewegung".into(),
        MOTION => MOTIONS.iter().find(|kind| kind.2 == taskbar::look() & BAR_MOTION).map_or("", |kind| kind.0).into(),
        _ => if tint().is_some() { "Alles in deiner Farbe" } else { "Eigene Farben der Programme" }.into(),
    }
}
unsafe fn paint_motion(app: &App, dc: u64, client: &Rect) {
    let (motion, look) = (motion(client, app.scroll), taskbar::look());
    head(app, dc, client, motion.kinds[0].top, "Animation beim Öffnen");
    let hint = Rect::sized(motion.kinds[0].left, motion.kinds[4].bottom + 8, client.right, 22);
    let hint = Rect { right: motion.calm.right, ..hint };
    write(dc, GetStockObject(17), hint, MUTED, if look & BAR_CALM != 0 { "„Weniger Bewegung“ ist an, deshalb ist alles sofort da." } else { "Unter dem Zeiger läuft die Animation im Feld ab." }, LINE);
    head(app, dc, client, motion.unlocks[0].top, "Entsperren und Sperren");
    card(dc, &motion.pace);
    taskbar::paint_pick(app, dc, &motion.pace, BAR_PACE);
    head(app, dc, client, motion.panes[0].top, "Material");
    card(dc, &motion.calm);
    label(dc, &motion.calm, "Weniger Bewegung", "Menüs, Fenster und Sperrbild sind sofort da", 60);
    for (area, action) in items(MOTION, client, app.scroll) {
        match action {
            Action::Bar(Do::Choose(BAR_MOTION, value)) => {
                let (name, about, _) = MOTIONS[MOTIONS.iter().position(|kind| kind.2 == value).unwrap_or(0)];
                op(app, dc, &area, action, look & BAR_MOTION == value, name, about, |size| menu(app, action, value / BAR_MOTION_ONE, size));
            }
            Action::Bar(Do::Choose(BAR_UNLOCK, value)) => {
                let (name, about, _) = UNLOCKS[UNLOCKS.iter().position(|kind| kind.2 == value).unwrap_or(0)];
                op(app, dc, &area, action, look & BAR_UNLOCK == value, name, about, |size| unlock(app, action, value / BAR_UNLOCK_ONE, size));
            }
            // Das hat die Zeile schon gezeichnet.
            Action::Bar(Do::Choose(BAR_PACE, _)) => {}
            Action::Bar(Do::Choose(_, value)) => {
                let name = PANES.iter().find(|pane| pane.1 == value).map_or("", |pane| pane.0);
                op(app, dc, &area, action, look & BAR_PANE == value, name, "", |size| {
                    let key = if grafik::RINGS.iter().any(|ring| ring.key == app.chosen) { COLORFUL } else { &app.chosen };
                    let mut image = preview::screen(app.grounds.borrow_mut(), key, size, true)?;
                    let wide = (size.0 - 24).min(190);
                    preview::clock(&mut image, &Rect::sized((size.0 - wide) / 2, (size.1 - 40) / 2, wide, 40), look & !(BAR_PANE | BAR_HEIGHT) | value);
                    Some(image)
                });
            }
            _ => app.switch(dc, &area, action, look & BAR_CALM != 0),
        }
    }
}
unsafe fn paint_tints(app: &App, dc: u64, client: &Rect) {
    let field = tints(client, app.scroll).1;
    if tint().is_some() {
        head(app, dc, client, field.top, "Deine Farbe");
        card(dc, &field);
        let row = Rect { top: field.top + RULE, ..field };
        taskbar::line(dc, &row);
        label(dc, &row, "Aus dem Hintergrundbild", "Nimmt die kräftigste Farbe und wechselt mit dem Bild", 60);
    }
    let own = tint().filter(|color| !wallpaper::SWATCHES.contains(color));
    for (area, action) in items(TINTS, client, app.scroll) {
        match action {
            Action::Tint(on) => {
                let (name, about) = if on { ("Eine Farbe", "Alles in deiner Farbe") } else { ("Eigene Farben", "Jedes Symbol behält seine") };
                op(app, dc, &area, action, tint().is_some() == on, name, about, |size| {
                    let color = wallpaper::tint().0;
                    let mut image = Surface::scaled(size.0, size.1, wallpaper::scale(), grafik::washed(ELEVATED, on.then_some(color)))?;
                    preview::badges(&mut image, size, on.then_some(color));
                    Some(image)
                });
            }
            Action::Color(i) => app.swatch(dc, &area, action, Some(wallpaper::SWATCHES[i])),
            Action::PictureColor => app.switch(dc, &area, action, wallpaper::is_from_picture()),
            _ => app.swatch(dc, &area, action, own),
        }
    }
}
