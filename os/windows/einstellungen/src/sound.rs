// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Ton“: Kanäle des Mixers und was NyuOS an Gesprächen und Spielen ändert. Merken tut es sich der Kernel, wie auch die Regler.
use crate::{taskbar::line, *};
use client::ntdll::{NyuControlSound, NyuQuerySound};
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
    let mut top = HEAD - scroll + 3 * RULE + 22;
    let count = if help & HELP_CHANNELS != 0 { ROWS.len() } else { 1 };
    [0, TITLE + 22, 0, TITLE + 22, 0][..count].iter().map(|above| {
        let row = Rect::sized(left, top + above, width, RULE);
        top = row.bottom;
        row
    }).collect()
}
/// Führt zu den Klängen des Systems.
fn tones(client: &Rect, scroll: i32) -> Rect {
    Rect::sized(side(client) + EDGE, HEAD - scroll, client.right - side(client) - 2 * EDGE, RULE)
}
/// Darunter, in derselben Karte: Wer zuhören darf
fn microphone(client: &Rect, scroll: i32) -> Rect {
    tones(client, scroll).moved(0, RULE)
}
/// How it sounds to others, in a window of its own
fn voice(client: &Rect, scroll: i32) -> Rect {
    microphone(client, scroll).moved(0, RULE)
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    rows(client, scroll, help()).last().map_or(0, |row| row.bottom)
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let mut items = vec![(tones(client, scroll), Action::Page(TONES)), (microphone(client, scroll), Action::Page(MICROPHONE)), (voice(client, scroll), Action::Voice)];
    items.extend(rows(client, scroll, help()).iter().enumerate().map(|(at, row)| (Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24), Action::Sound(at))));
    items
}
pub unsafe fn paint(app: &App, dc: u64, client: &Rect, section: u64) {
    let help = help();
    let places = rows(client, app.scroll, help);
    let first = tones(client, app.scroll);
    let second = microphone(client, app.scroll);
    let third = voice(client, app.scroll);
    card(dc, &first.join(&third));
    for (row, page, about) in [(&first, TONES, tones::about()), (&second, MICROPHONE, hearing::about())] {
        crate::look::way(app, dc, row, Action::Page(page), page == TONES);
        write(dc, GetStockObject(17), Rect { right: row.right - TILE_GAP - 28, ..*row }, MUTED, &about, LINE | 2);
    }
    crate::look::way(app, dc, &third, Action::Voice, false);
    line(dc, &second);
    line(dc, &third);
    label(dc, &first, "Klänge", "Was NyuOS wann spielt, einzeln einstellbar", 170);
    label(dc, &second, "Mikrofon", "Welche Programme zuhören dürfen", 230);
    label(dc, &third, "Klang vom Mikrofon", "Equalizer mit Vorlagen, du hörst dich vorher und nachher", 60);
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
