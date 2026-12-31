// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Bedienungshilfen“. Einen Schalter hat nur, was NyuOS schon kann. Beim Rest steht, dass es das noch nicht gibt.
use crate::{look::{ROW, TITLE}, taskbar::{self, knob, line, Do}, *};
use client::ntdll::NyuSetOption;
use nt::{option::{BAR_CALM, OPTION_CARET, OPTION_GRAB, OPTION_SNAP}, Status};

/// Was rechts in einer Zeile steht
#[derive(Clone, Copy, PartialEq)]
enum Right {
    /// Dieselbe Größe wie bei „Aussehen“
    Size,
    /// Dasselbe wie bei „Startmenü und Bewegung“
    Calm,
    /// Tropfen am Schreibstrich
    Drops,
    /// Fenster rasten am Rand ein
    Snap,
    /// Starttaste und Maus
    Grab,
    Missing,
}
/// Name, Erklärung und rechts
type Row = (&'static str, &'static str, Right);
const PARTS: [(&str, &[Row]); 3] = [
    ("Sehen", &[("Text und Fenster größer", "Dieselbe Größe wie bei „Aussehen“", Right::Size),
        ("Schreibstelle zeigen", "Zwei farbige Tropfen zeigen, wo du gerade schreibst", Right::Drops),
        ("Mehr Kontrast", "Kräftige Ränder, kein Durchscheinen", Right::Missing), ("Lupe", "Vergrößert einen Teil des Bildschirms", Right::Missing), ("Zeiger größer", "", Right::Missing), ("Weniger Bewegung", "Fenster und Menüs sind sofort da", Right::Calm)]),
    ("Tastatur und Maus", &[("Tasten nacheinander drücken", "Strg, dann C, statt beides zugleich", Right::Missing), ("Versehentliches Tippen übergehen", "Eine Taste zählt erst nach kurzem Halten", Right::Missing),
        ("Zeiger mit dem Ziffernblock bewegen", "", Right::Missing), ("Fenster am Rand einrasten", "Beim Ziehen an Rand oder Ecke passt sich die Größe an", Right::Snap),
        ("Fenster überall anfassen", "Starttaste halten: links verschieben, rechts Größe ändern", Right::Grab)]),
    ("Hören und Vorlesen", &[("Vorlesen", "Sagt, was unter der Eingabemarke steht", Right::Missing), ("Bei Tönen aufblinken", "", Right::Missing)]),
];
const KEY: &str = r"Software\NyuOS\Bedienungshilfen";
/// Name in der Registrierung und Option des Kernels, beides ist ab Werk an.
pub const DROPS: (&str, u32) = ("Schreibstelle", OPTION_CARET);
pub const SNAP: (&str, u32) = ("Einrasten", OPTION_SNAP);
pub const GRAB: (&str, u32) = ("Anfassen", OPTION_GRAB);
fn is_on((name, _): (&str, u32)) -> bool {
    store::number(KEY, name) != Some(0)
}
pub fn switch(what: (&str, u32)) -> Result<(), &'static str> {
    let on = u32::from(!is_on(what));
    if unsafe { NyuSetOption(what.1, on) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if store::set_number(KEY, what.0, on) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}
/// Beim Hochfahren und nach dem Anmelden
pub fn start() {
    for (_, option) in [DROPS, SNAP, GRAB].into_iter().filter(|&what| !is_on(what)) {
        unsafe { NyuSetOption(option, 0) };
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
            Right::Grab => items.push((knob(&area).moved(0, (ROW - RULE) / 2), Action::Grab)),
            Right::Snap => items.push((knob(&area).moved(0, (ROW - RULE) / 2), Action::Snap)),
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
            Right::Calm | Right::Drops | Right::Snap | Right::Grab => 60,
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
            Action::Drops => app.switch(dc, &area, action, is_on(DROPS)),
            Action::Grab => app.switch(dc, &area, action, is_on(GRAB)),
            Action::Snap => app.switch(dc, &area, action, is_on(SNAP)),
            _ => app.switch(dc, &area, action, taskbar::look() & BAR_CALM != 0),
        }
    }
}
