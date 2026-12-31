// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Bedienungshilfen“. Einen Schalter hat nur, was NyuOS schon kann. Beim Rest steht, dass es das noch nicht gibt.
use crate::{look::{ROW, TITLE}, taskbar::{self, knob, line, Do}, *};
use client::ntdll::NyuSetOption;
use nt::{option::{BAR_CALM, OPTION_CARET}, Status};

/// Was rechts in einer Zeile steht
#[derive(Clone, Copy, PartialEq)]
enum Right {
    /// Dieselbe Größe wie bei „Aussehen“
    Size,
    /// Dasselbe wie bei „Startmenü und Bewegung“
    Calm,
    /// Tropfen am Schreibstrich
    Drops,
    Missing,
}
/// Name, Erklärung und rechts
type Row = (&'static str, &'static str, Right);
const PARTS: [(&str, &[Row]); 3] = [
    ("Sehen", &[("Text und Fenster größer", "Dieselbe Größe wie bei „Aussehen“", Right::Size),
        ("Schreibstelle zeigen", "Zwei farbige Tropfen zeigen, wo du gerade schreibst", Right::Drops),
        ("Mehr Kontrast", "Kräftige Ränder, kein Durchscheinen", Right::Missing), ("Lupe", "Vergrößert einen Teil des Bildschirms", Right::Missing), ("Zeiger größer", "", Right::Missing), ("Weniger Bewegung", "Fenster und Menüs sind sofort da", Right::Calm)]),
    ("Tastatur und Maus", &[("Tasten nacheinander drücken", "Strg, dann C, statt beides zugleich", Right::Missing), ("Versehentliches Tippen übergehen", "Eine Taste zählt erst nach kurzem Halten", Right::Missing),
        ("Zeiger mit dem Ziffernblock bewegen", "", Right::Missing)]),
    ("Hören und Vorlesen", &[("Vorlesen", "Sagt, was unter der Eingabemarke steht", Right::Missing), ("Bei Tönen aufblinken", "", Right::Missing)]),
];
const KEY: &str = r"Software\NyuOS\Bedienungshilfen";
const DROPS: &str = "Schreibstelle";
/// Ab Werk an
fn has_drops() -> bool {
    store::number(KEY, DROPS) != Some(0)
}
pub fn switch_drops() -> Result<(), &'static str> {
    let on = u32::from(!has_drops());
    if unsafe { NyuSetOption(OPTION_CARET, on) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if store::set_number(KEY, DROPS, on) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}
/// Beim Hochfahren und nach dem Anmelden
pub fn start() {
    if !has_drops() {
        unsafe { NyuSetOption(OPTION_CARET, 0) };
    }
}
const MISSING: &str = "Noch nicht verfügbar";

/// Die Karten der drei Abschnitte
fn cards(client: &Rect, scroll: i32) -> [Rect; 3] {
    let mut top = HEAD - 6 - scroll;
    PARTS.map(|(_, rows)| {
        let card = Rect::sized(side(client) + EDGE, top + TITLE, client.right - side(client) - 2 * EDGE, ROW * rows.len() as i32);
        top = card.bottom + look::REST;
        card
    })
}
fn rows(client: &Rect, scroll: i32) -> impl Iterator<Item = (Rect, usize, Row)> {
    cards(client, scroll).into_iter().zip(PARTS).flat_map(|(card, (_, rows))|
        rows.iter().enumerate().map(move |(at, row)| (Rect::sized(card.left, card.top + ROW * at as i32, card.width(), ROW), at, *row)))
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    cards(client, scroll)[2].bottom
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let mut items = Vec::new();
    for (area, _, (.., right)) in rows(client, scroll) {
        match right {
            Right::Size => {
                let info = wallpaper::screen();
                for (up, right) in [(false, 144), (true, 44)] {
                    if wallpaper::step(&info, up).is_some() {
                        items.push((Rect::sized(area.right - TILE_GAP - right, area.top + 11, 44, 32), Action::Size(up)));
                    }
                }
            }
            Right::Calm => items.push((knob(&area).moved(0, (ROW - RULE) / 2), Action::Bar(Do::Toggle(BAR_CALM)))),
            Right::Drops => items.push((knob(&area).moved(0, (ROW - RULE) / 2), Action::Drops)),
            Right::Missing => {}
        }
    }
    items
}
pub unsafe fn paint(app: &App, dc: u64, client: &Rect, section: u64) {
    for (area, (title, _)) in cards(client, app.scroll).into_iter().zip(PARTS) {
        write(dc, section, Rect { top: area.top - TITLE, bottom: area.top - 6, ..area }, INK, title, LINE);
        card(dc, &area);
    }
    let normal = GetStockObject(17);
    for (area, at, (name, about, right)) in rows(client, app.scroll) {
        if at > 0 {
            line(dc, &area);
        }
        let inner = Rect { right: area.right - TILE_GAP, ..area };
        let room = match right {
            Right::Size => {
                write(dc, normal, Rect { left: inner.right - 100, right: inner.right - 44, ..area }, INK, &format!("{} %", wallpaper::screen()[7]), LINE | 1);
                156
            }
            Right::Calm | Right::Drops => 60,
            Right::Missing => {
                let width = grafik::NORMAL.width(MISSING, 14) + 2;
                write(dc, normal, Rect { left: inner.right - width, ..inner }, MUTED, MISSING, LINE | 2);
                width + 12
            }
        };
        label(dc, &area, name, about, room);
    }
    for (area, action) in items(client, app.scroll) {
        match action {
            Action::Size(up) => app.button(dc, &area, action, if up { "+" } else { "−" }),
            Action::Drops => app.switch(dc, &area, action, has_drops()),
            _ => app.switch(dc, &area, action, taskbar::look() & BAR_CALM != 0),
        }
    }
}
