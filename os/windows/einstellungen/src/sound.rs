// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Ton“: Kanäle des Mixers und was NyuOS an Gesprächen und Spielen ändert. Merken tut es sich der Kernel, wie auch die Regler.
use crate::{energy, taskbar::line, *};
use client::ntdll::{NyuControlSound, NyuQuerySound};
use grafik::{sign, Color};
use nt::{sound::*, Status};

/// Überschrift über einer Karte
const TITLE: i32 = 32;
/// Was sich umschalten lässt, `Do` ist die Stelle darin. Die erste Zeile steht allein, dann kommen zwei für Gespräche und zwei für Spiele.
const ROWS: [(&str, &str, u32); 5] = [
    ("Kanäle", "Programme zu Spiel, Gespräch, Musik und System zusammenfassen", HELP_CHANNELS),
    ("Alle gleich laut", "Leise Stimmen werden lauter, laute leiser", HELP_EVEN),
    ("Scharfe S-Laute dämpfen", "Auch als De-Esser bekannt", HELP_SOFT),
    ("Schritte und leise Geräusche anheben", "Nur leicht, der Rest bleibt, wie er ist", HELP_STEPS),
    ("Laute Knalle abfangen", "Schont die Ohren, Schritte bleiben hörbar", HELP_BANGS),
];
pub type Do = usize;

fn help() -> u32 {
    let mut state = SoundState::default();
    if unsafe { NyuQuerySound(0, &mut state) } == Status::SUCCESS { state.help } else { 0 }
}
pub fn act(what: Do) -> Result<(), &'static str> {
    let new = help() ^ ROWS[what].2;
    if unsafe { NyuControlSound(0, SOUND_HELP, new.into()) } == Status::SUCCESS { Ok(()) } else { Err("Das lässt sich gerade nicht ändern.") }
}
/// Ohne Kanäle steht nur die erste Zeile da, der Rest hätte keine Wirkung.
fn rows(client: &Rect, scroll: i32, help: u32) -> Vec<Rect> {
    let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
    let mut top = HEAD - scroll;
    let count = if help & HELP_CHANNELS != 0 { ROWS.len() } else { 1 };
    [0, TITLE + 22, 0, TITLE + 22, 0][..count].iter().map(|above| {
        let row = Rect::sized(left, top + above, width, RULE);
        top = row.bottom;
        row
    }).collect()
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    rows(client, scroll, help()).last().map_or(0, |row| row.bottom)
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    rows(client, scroll, help()).iter().enumerate().map(|(at, row)| (Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24), Action::Sound(at))).collect()
}
pub unsafe fn paint(app: &App, dc: u64, client: &Rect, section: u64) {
    let help = help();
    let places = rows(client, app.scroll, help);
    card(dc, &places[0]);
    for (first, title) in [(1, "Gespräch"), (3, "Spiel")] {
        let Some(pair) = places.get(first..first + 2) else { break };
        write(dc, section, Rect { top: pair[0].top - TITLE, bottom: pair[0].top - 6, ..pair[0] }, INK, title, LINE);
        card(dc, &pair[0].join(&pair[1]));
        line(dc, &pair[1]);
    }
    for (at, row) in places.iter().enumerate() {
        label(dc, row, ROWS[at].0, ROWS[at].1, 60);
    }
    for (area, action) in items(client, app.scroll) {
        if let Action::Sound(at) = action {
            app.switch(dc, &area, action, help & ROWS[at].2 != 0);
        }
    }
}
/// Zeichen der Seite in der Liste
pub unsafe fn speaker(dc: u64, x: i32, y: i32, back: Color) {
    energy::badge(dc, x, y, back, |canvas, _| sign::drawn(canvas, sign::SOUND_LOUD, -4, -4, 24, 0xffffff, 14));
}
