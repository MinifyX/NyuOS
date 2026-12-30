// SPDX-License-Identifier: GPL-2.0-or-later
//! Abschnitte „Zwischenablage“ und „Dateien“ unter „Datenschutz & Sicherheit“: Verlauf an oder aus, wie lange er hält, und leeren, dazu „Zuletzt benutzt“
use crate::{wallpaper::NyuSetOption, *};
use nt::{option::*, Status};

const KEY: &str = r"Software\NyuOS\Zwischenablage";
/// Name und Sekunden, 0 = bis zum Abmelden. Das zweite gilt, solange niemand etwas anderes wählt.
const TIMES: [(&str, u32); 4] = [("1 Minute", 60), ("5 Minuten", 300), ("1 Stunde", 3600), ("Bis zum Abmelden", 0)];
/// Breite eines Felds der Auswahl. Im schmalen Fenster steht sie unter dem Text.
const FIELD: i32 = 126;
const TALL: i32 = 104;
/// Hier stehen die zuletzt benutzten Dateien. „Dateien“, `shell32` und das Startmenü lesen dasselbe.
const FILES: &str = r"Software\NyuOS\Startmenü";
const RECENT: &str = "Zuletzt benutzt";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    History,
    Lasts(usize),
    Clear,
    /// Zuletzt benutzte Dateien merken oder nicht
    Recent,
}

fn chosen() -> (bool, u32) {
    let lasts = store::number(KEY, "Ablauf").filter(|lasts| TIMES.iter().any(|time| time.1 == *lasts));
    (store::number(KEY, "Verlauf") != Some(0), lasts.unwrap_or(TIMES[1].1))
}
fn keeps_recent() -> bool {
    store::number(FILES, RECENT) != Some(0)
}
/// Beim Ausschalten ist auch weg, was schon in der Liste stand.
pub fn keep_recent(on: bool) -> bool {
    if on {
        store::remove(FILES, RECENT);
        return keeps_recent();
    }
    // Erst der Schalter, sonst schriebe `shell32` dazwischen wieder etwas hinein.
    store::set_number(FILES, RECENT, 0) && (store::lines(FILES, "Dateien").is_empty() || store::set_lines(FILES, "Dateien", &[]))
}
/// Beim Hochfahren und nach dem Anmelden
pub fn start() {
    let (on, lasts) = chosen();
    unsafe {
        NyuSetOption(OPTION_HISTORY_LASTS, lasts);
        NyuSetOption(OPTION_HISTORY, on.into());
    }
}
pub fn act(what: Do) -> Result<(), &'static str> {
    let (option, value, name) = match what {
        Do::History => (OPTION_HISTORY, u32::from(!chosen().0), "Verlauf"),
        Do::Lasts(at) => (OPTION_HISTORY_LASTS, TIMES[at].1, "Ablauf"),
        Do::Clear => (OPTION_HISTORY_CLEAR, 0, ""),
        Do::Recent => return if keep_recent(!keeps_recent()) { Ok(()) } else { Err("Das ließ sich nicht ändern.") },
    };
    if unsafe { NyuSetOption(option, value) } != Status::SUCCESS {
        return Err("Das lässt sich gerade nicht ändern.");
    }
    if name.is_empty() || store::set_number(KEY, name, value) { Ok(()) } else { Err("Das gilt jetzt, ließ sich aber nicht merken. Nach dem nächsten Anmelden ist es wieder wie vorher.") }
}

/// Zeilen für Verlauf, Ablauf und Leeren, darunter „Zuletzt benutzt“
fn rows(client: &Rect, scroll: i32) -> [Rect; 4] {
    let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
    let top = HEAD + PROTECT + 32 + 2 * RULE + 48 - scroll;
    let middle = if is_wide(width) { RULE } else { TALL };
    [Rect::sized(left, top, width, RULE), Rect::sized(left, top + RULE, width, middle), Rect::sized(left, top + RULE + middle, width, RULE),
        Rect::sized(left, top + 2 * RULE + middle + 48, width, RULE)]
}
fn is_wide(width: i32) -> bool {
    width > 4 * FIELD + 220
}
pub fn bottom(client: &Rect, scroll: i32) -> i32 {
    rows(client, scroll)[3].bottom
}
fn field(row: &Rect, at: usize) -> Rect {
    if is_wide(row.width()) {
        return Rect::sized(row.right - TILE_GAP - 3 - (4 - at as i32) * FIELD, row.top + 15, FIELD, 30);
    }
    let width = FIELD.min((row.width() - 2 * TILE_GAP - 6) / 4);
    Rect::sized(row.left + TILE_GAP + 3 + at as i32 * width, row.top + 60, width, 30)
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let [history, lasts, clear, recent] = rows(client, scroll);
    let knob = |row: &Rect| Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24);
    let mut items = vec![(knob(&history), Action::Clips(Do::History)), (knob(&recent), Action::Clips(Do::Recent))];
    if chosen().0 {
        items.extend((0..TIMES.len()).map(|at| (field(&lasts, at), Action::Clips(Do::Lasts(at)))));
    }
    items.push((Rect::sized(clear.right - TILE_GAP - 100, clear.top + 14, 100, 32), Action::Clips(Do::Clear)));
    items
}
pub unsafe fn paint(app: &App, dc: u64, client: &Rect, section: u64) {
    let places = rows(client, app.scroll);
    let (on, lasts) = chosen();
    write(dc, section, Rect { top: places[0].top - 32, bottom: places[0].top - 6, ..places[0] }, INK, "Zwischenablage", LINE);
    card(dc, &places[0].join(&places[2]));
    for row in &places[1..3] {
        fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
    }
    let name = client::shortcuts::text(nt::shortcut::Act::Clips).map_or_else(|| "Verlauf".into(), |keys| format!("Verlauf mit {keys}"));
    label(dc, &places[0], &name, "Zeigt, was du zuletzt kopiert hast. Was nach Kennwort aussieht, ist verdeckt.", 60);
    let head = Rect { bottom: places[1].top + RULE, ..places[1] };
    label(dc, &head, "Vergessen nach", if on { "Steht nur im Arbeitsspeicher" } else { "Der Verlauf ist aus." }, if is_wide(head.width()) { 4 * FIELD + 20 } else { 0 });
    label(dc, &places[2], "Zwischenablage leeren", "Löscht auch den Verlauf", 114);
    let recent = places[3];
    write(dc, section, Rect { top: recent.top - 32, bottom: recent.top - 6, ..recent }, INK, "Dateien", LINE);
    card(dc, &recent);
    label(dc, &recent, RECENT, "Merkt sich geöffnete Dateien für „Dateien“ und das Startmenü. Ausschalten leert die Liste.", 60);
    if on {
        let ground = field(&places[1], 0).join(&field(&places[1], 3)).grown(3);
        round(dc, &ground, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
    }
    for (area, action) in items(client, app.scroll) {
        match action {
            Action::Clips(Do::History) => app.switch(dc, &area, action, on),
            Action::Clips(Do::Recent) => app.switch(dc, &area, action, keeps_recent()),
            Action::Clips(Do::Clear) => app.button(dc, &area, action, "Leeren"),
            Action::Clips(Do::Lasts(at)) => {
                app.segment(dc, &area, action, TIMES[at].1 == lasts, TIMES[at].0);
            }
            _ => {}
        }
    }
}
