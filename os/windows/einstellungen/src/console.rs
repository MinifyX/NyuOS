// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterseite „Konsole“ mit Schrift, Farben und Eingabemarke, dahinter die eigenen Farben. Alles gilt sofort, auch in offenen
//! Konsolen. Strg und Mausrad ändern dort dieselbe Größe, die hält dann `/merken` fest.
use crate::{look::{op, ops, way, ROW, REST, TITLE}, taskbar::{self, line, paint_choice}, *};
use grafik::{theme::SCHEMES, TextCache, CONSOLE as FONT};
use nt::{option::*, Status};
use client::ntdll::NyuSetOption;

const KEY: &str = r"Software\NyuOS\Konsole";
const VALUE: &str = "Aussehen";
const BACK: usize = 16;
const TEXT: usize = 17;
/// Höhe der Vorschau in einem Feld
const TALL: i32 = 64;
const SIZES: [u32; 11] = [8, 10, 11, 12, 13, 14, 16, 18, 20, 24, 28];
const CURSORS: [(&str, u32, i32); 3] = [("Strich", 0, 72), ("Block", CONSOLE_BLOCK, 70), ("Unterstrich", CONSOLE_LINE, 98)];
/// Kreis für eine der 16 Farben und Abstand bis zum nächsten
const SPOT: i32 = 30;
const STEP: i32 = 38;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Scheme(u32),
    Size,
    Cursor(u32),
    /// Eigene Farben an oder aus
    Own,
    Color(usize),
}

pub fn look() -> u32 {
    wallpaper::screen()[24]
}
fn size() -> u32 {
    (look() & CONSOLE_SIZE) / CONSOLE_SIZE_ONE
}
fn is_own() -> bool {
    look() & CONSOLE_COLORS == CONSOLE_OWN
}
fn color_name(at: usize) -> String {
    format!("Farbe{at}")
}
/// Die Farben, die gerade gelten
fn colors() -> [u32; 18] {
    let scheme = SCHEMES.get((look() & CONSOLE_COLORS) as usize).map(|scheme| scheme.1);
    scheme.unwrap_or_else(|| core::array::from_fn(|at| store::number(KEY, &color_name(at)).unwrap_or(SCHEMES[0].1[at]) & 0xff_ffff))
}
/// Kurz, was gilt
pub fn about() -> String {
    format!("{}, Größe {}", SCHEMES.get((look() & CONSOLE_COLORS) as usize).map_or("Eigene Farben", |scheme| scheme.0), size())
}
/// Beim Hochfahren und nach dem Anmelden
pub fn start() {
    for at in 0..18 {
        if let Some(color) = store::number(KEY, &color_name(at)) {
            unsafe { NyuSetOption(OPTION_CONSOLE_COLOR, (at as u32) << 24 | color & 0xff_ffff) };
        }
    }
    if let Some(look) = store::number(KEY, VALUE) {
        unsafe { NyuSetOption(OPTION_CONSOLE, look) };
    }
}
/// Merkt sich, was in der Konsole selbst umgestellt wurde. Wer nie etwas gewählt hat, braucht keinen Eintrag.
pub fn remember() -> bool {
    store::number(KEY, VALUE).unwrap_or(CONSOLE_FIRST) == look() || store::set_number(KEY, VALUE, look())
}
fn set(option: u32, name: &str, value: u32) -> Result<(), &'static str> {
    if unsafe { NyuSetOption(option, value) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if store::set_number(KEY, name, value & 0xff_ffff) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}
pub unsafe fn act(window: u64, field: &Rect, what: Do) -> Result<(), &'static str> {
    let choose = |bits: u32, value: u32| set(OPTION_CONSOLE, VALUE, look() & !bits | value);
    match what {
        Do::Scheme(scheme) => choose(CONSOLE_COLORS, scheme),
        Do::Cursor(cursor) => choose(CONSOLE_CURSOR, cursor),
        Do::Size => {
            let names = SIZES.map(|size| format!("{size}"));
            let chosen = taskbar::choose_from(window, field, &names.each_ref().map(String::as_str), SIZES.iter().position(|&size| size == self::size()));
            chosen.map_or(Ok(()), |at| choose(CONSOLE_SIZE, SIZES[at] * CONSOLE_SIZE_ONE))
        }
        Do::Own if is_own() => choose(CONSOLE_COLORS, 0),
        Do::Own => {
            // Beim ersten Mal fangen sie so an, wie es gerade aussieht.
            for (at, color) in colors().into_iter().enumerate().filter(|(at, _)| store::number(KEY, &color_name(*at)).is_none()) {
                set(OPTION_CONSOLE_COLOR, &color_name(at), (at as u32) << 24 | color)?;
            }
            choose(CONSOLE_COLORS, CONSOLE_OWN)
        }
        Do::Color(at) => pick_color(window, colors()[at]).map_or(Ok(()), |color| set(OPTION_CONSOLE_COLOR, &color_name(at), (at as u32) << 24 | color & 0xff_ffff)),
    }
}

fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
/// Die Vorschau zeigt drei Zeilen in der gewählten Größe.
fn preview(client: &Rect, scroll: i32) -> Rect {
    whole(client, HEAD - scroll, 3 * FONT.line(size() as i32) + 28)
}
struct Parts {
    schemes: Vec<Rect>,
    rows: [Rect; 4],
}
fn parts(client: &Rect, scroll: i32) -> Parts {
    let schemes = ops(&whole(client, preview(client, scroll).bottom + 14, 0), 4, 110, TALL, false);
    let first = whole(client, schemes[3].bottom + 14, ROW);
    let cursor = first.moved(0, 2 * ROW);
    // Im schmalen Fenster steht die Auswahl unter dem Text.
    let cursor = Rect { bottom: cursor.bottom + if first.width() < 400 { 40 } else { 0 }, ..cursor };
    Parts { schemes, rows: [first, first.moved(0, ROW), cursor, Rect::sized(first.left, cursor.bottom, first.width(), ROW)] }
}
/// Schalter und darunter die Karte mit den Farben: Hintergrund, Text, die 16 der Programme
fn own_parts(client: &Rect, scroll: i32) -> [Rect; 4] {
    let switch = whole(client, preview(client, scroll).bottom + 14, ROW);
    let back = whole(client, switch.bottom + REST + TITLE, ROW);
    let text = back.moved(0, ROW);
    [switch, back, text, whole(client, text.bottom, 46 + 2 * STEP + 8)]
}
pub fn bottom(page: usize, client: &Rect, scroll: i32) -> i32 {
    if page == CONSOLE {
        return parts(client, scroll).rows[3].bottom;
    }
    own_parts(client, scroll)[if is_own() { 3 } else { 0 }].bottom
}
pub fn items(page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    if page == CONSOLE {
        let Parts { schemes, rows } = parts(client, scroll);
        let mut items: Vec<_> = schemes.into_iter().zip(0..).map(|(area, at)| (area, Action::Console(Do::Scheme(at)))).collect();
        items.push((Rect::sized(rows[1].right - TILE_GAP - 64, rows[1].top + 11, 64, 32), Action::Console(Do::Size)));
        let mut right = if rows[2].height() == ROW { rows[2].right - TILE_GAP - 3 } else { rows[2].left + TILE_GAP + 243 };
        for (_, cursor, width) in CURSORS.into_iter().rev() {
            items.push((Rect::sized(right - width, rows[2].bottom - 41, width, 28), Action::Console(Do::Cursor(cursor))));
            right -= width;
        }
        items[5..].reverse();
        items.push((rows[3], Action::Page(COLORS)));
        return items;
    }
    let [switch, back, text, all] = own_parts(client, scroll);
    let mut items = vec![(taskbar::knob(&switch).moved(0, (ROW - RULE) / 2), Action::Console(Do::Own))];
    if is_own() {
        let right = |row: Rect| Rect::sized(row.right - TILE_GAP - SPOT, row.top + 12, SPOT, SPOT);
        items.extend([(right(back), Action::Console(Do::Color(BACK))), (right(text), Action::Console(Do::Color(TEXT)))]);
        items.extend((0..16).map(|at| (Rect::sized(all.left + TILE_GAP + STEP * (at % 8), all.top + 46 + STEP * (at / 8), SPOT, SPOT), Action::Console(Do::Color(at as usize)))));
    }
    items
}
/// Drei Zeilen, wie sie in der Konsole stehen
fn show((width, height): (i32, i32)) -> Option<Surface> {
    let (colors, size, look) = (colors(), size() as i32, look());
    let mut image = Surface::scaled(width, height, wallpaper::scale(), colors[BACK])?;
    let (canvas, cache) = (&mut Canvas::new(&mut image), &mut TextCache::new());
    let home = format!("{}>", home());
    let (line, cell) = (FONT.line(size), FONT.advance('0', size));
    let mut write = |x: i32, row: i32, text: &str, color: usize| {
        canvas.text(cache, &FONT, size, 16 + x * cell, 14 + row * line, text, colors[color]);
    };
    let end = home.chars().count() as i32;
    write(0, 0, &home, TEXT);
    write(end, 0, "dir Projekte", TEXT);
    write(0, 1, "24.12.2026  13:42", 4);
    write(19, 1, "Webseite", 3);
    write(0, 2, &home, TEXT);
    let place = Rect::sized(16 + end * cell, 14 + 2 * line, cell, line);
    canvas.fill(&match look & CONSOLE_CURSOR {
        CONSOLE_BLOCK => place,
        CONSOLE_LINE => Rect { top: place.bottom - 2, ..place },
        _ => Rect { top: place.top + 2, right: place.left + 2, bottom: place.bottom - 2, ..place },
    }, colors[TEXT]);
    Some(image)
}
/// Ordner, in dem eine neue Konsole steht
fn home() -> String {
    let mut home = [0u16; 300];
    let length = unsafe { GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), home.as_mut_ptr(), 300) } as usize;
    String::from_utf16_lossy(home.get(..length).unwrap_or(&[]))
}
/// Das kleine Bild eines Schemas
fn sample((width, height): (i32, i32), colors: &[u32; 18]) -> Option<Surface> {
    let mut image = Surface::scaled(width, height, wallpaper::scale(), colors[BACK])?;
    let canvas = &mut Canvas::new(&mut image);
    canvas.text(&mut TextCache::new(), &FONT, 13, 10, 9, "C:\\>dir", colors[TEXT]);
    for (i, at) in (0..).zip([1, 3, 2, if colors == &SCHEMES[2].1 { 12 } else { 4 }]) {
        canvas.rounded(&Rect::sized(10 + 14 * i, height - 19, 10, 10), 5, colors[at]);
    }
    Some(image)
}
/// Fürs kleine Bild in der Zeile bei „Aussehen“
pub fn thumb((width, height): (i32, i32)) -> Option<Surface> {
    let colors = colors();
    let mut image = Surface::scaled(width, height, wallpaper::scale(), colors[BACK])?;
    Canvas::new(&mut image).text(&mut TextCache::new(), &FONT, 14, 10, (height - FONT.line(14)) / 2, ">_", colors[TEXT]);
    Some(image)
}
pub unsafe fn paint(app: &App, dc: u64, client: &Rect, section: u64) {
    let place = preview(client, app.scroll);
    look::framed(dc, &place, 10, CANVAS, show((place.width(), place.height())));
    if app.page == COLORS {
        return paint_own(app, dc, client, section);
    }
    let (rows, look) = (parts(client, app.scroll).rows, look());
    card(dc, &rows[0].join(&rows[3]));
    rows[1..3].iter().for_each(|row| line(dc, row));
    label(dc, &rows[0], "Schrift", "Nur Schriften mit gleich breiten Zeichen", 110);
    write(dc, GetStockObject(17), Rect { right: rows[0].right - TILE_GAP, left: rows[0].right - TILE_GAP - 110, ..rows[0] }, MUTED, "UwU Console", LINE | 2);
    label(dc, &rows[1], "Größe", "In der Konsole auch mit Strg und Mausrad", 76);
    label(dc, &Rect { bottom: rows[2].top + ROW, ..rows[2] }, "Eingabemarke", "", if rows[2].height() == ROW { 260 } else { 0 });
    let items = items(CONSOLE, client, app.scroll);
    let bar = items[5].0.join(&items[7].0).grown(3);
    round(dc, &bar, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
    for (area, action) in items {
        match action {
            Action::Console(Do::Scheme(at)) => {
                let (name, colors) = &SCHEMES[at as usize];
                op(app, dc, &area, action, look & CONSOLE_COLORS == at, name, "", |size| sample(size, colors));
            }
            Action::Console(Do::Cursor(cursor)) => app.segment(dc, &area, action, look & CONSOLE_CURSOR == cursor, CURSORS.iter().find(|one| one.1 == cursor).map_or("", |one| one.0)),
            Action::Console(_) => paint_choice(app, dc, &area, action, &format!("{}", size())),
            _ => {
                way(app, dc, &area, action, false);
                label(dc, &area, "Eigene Farben", "Hintergrund, Text und die 16 Farben der Programme", 28);
            }
        }
    }
}
unsafe fn paint_own(app: &App, dc: u64, client: &Rect, section: u64) {
    let ([switch, back, text, all], colors) = (own_parts(client, app.scroll), colors());
    card(dc, &switch);
    label(dc, &switch, "Eigene Farben benutzen", "Sie fangen so an, wie die Konsole gerade aussieht", 60);
    if is_own() {
        write(dc, section, Rect { top: back.top - TITLE, bottom: back.top - 6, ..back }, INK, "Deine Farben", LINE);
        card(dc, &back.join(&all));
        line(dc, &text);
        line(dc, &all);
        label(dc, &back, "Hintergrund", "", 40);
        label(dc, &text, "Text", "", 40);
        label(dc, &Rect { top: all.top + 8, bottom: all.top + 40, ..all }, "Farben der Programme, unten die helleren", "", 0);
    }
    for (area, action) in items(COLORS, client, app.scroll) {
        let Action::Console(Do::Color(at)) = action else {
            app.switch(dc, &area, action, is_own());
            continue;
        };
        let ring = color(if app.keys && app.focus == action { INK } else if app.hot == Some(action) { CONTROL } else { SURFACE });
        round(dc, &area, 15, color(SURFACE), ring);
        round(dc, &area.grown(-4), 11, gui::color(colors[at]), color(BORDER));
    }
}
