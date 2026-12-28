// SPDX-License-Identifier: GPL-2.0-or-later
//! Konten dieses PCs, gemeinsam für den Systemmonitor und das Admin Center
use crate::ui::*;
use alloc::{format, string::String, vec, vec::Vec};
use client::ntdll::{NyuEndSession, NyuQueryAccounts};
use grafik::{theme::*, Rect};
use nt::{lock::{END_OTHER, END_SIGN_OUT}, Status};

/// Hier laufen der Kernel und die Dienste, anmelden kann sich darunter niemand.
pub const SYSTEM: u32 = 0;

pub struct Account {
    pub id: u32,
    pub admin: bool,
    /// Sitzt gerade am PC.
    pub here: bool,
    pub name: String,
}
/// Eine Zeile je Konto: Nummer, Administrator, mit Kennwort, sitzt am PC, `Name/Ordner`
fn parse(line: &str) -> Option<Account> {
    let mut parts = line.splitn(5, ' ');
    let id = parts.next()?.parse().ok()?;
    let [admin, _, here] = [parts.next()?, parts.next()?, parts.next()?].map(|part| part == "1");
    Some(Account { id, admin, here, name: parts.next()?.split_once('/')?.0.into() })
}
pub fn accounts() -> Vec<Account> {
    let (mut text, mut needed) = (vec![0u8; 1024], 0);
    // Zwischendurch kann eins dazukommen.
    while unsafe { NyuQueryAccounts(text.as_mut_ptr(), text.len() as u32, &mut needed) } == Status::BUFFER_TOO_SMALL {
        text.resize(needed as usize + 256, 0);
    }
    let text = &text[..(needed as usize).min(text.len())];
    core::str::from_utf8(text).unwrap_or_default().lines().filter_map(parse).collect()
}

/// Das Bild eines Kontos: rund, mit dem Anfangsbuchstaben. Hat ein Konto ein eigenes, gehört es nur hierher.
pub fn face(ui: &Ui, area: Rect, id: u32, name: &str) {
    const COLORS: [u32; 6] = [0x4f6bd8, 0x1f9d76, 0xe8628f, 0xe58a2b, 0x1597a5, 0x2f8fe0];
    let own = if id == SYSTEM { MUTED } else { COLORS[id.wrapping_sub(1000) as usize % COLORS.len()] };
    let back = tint().map_or(own, grafik::readable);
    ui.round(&area, area.width() / 2, back, back);
    let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    ui.write(Font::Section, area, ON_ACCENT, &first, CENTER);
}
/// Was vor dem Abmelden zu fragen ist
pub fn question(name: &str, own: bool) -> String {
    if own {
        return "Abmelden?\n\nAlle deine Programme werden geschlossen.".into();
    }
    format!("{name} abmelden?\n\nAlle Programme von {name} werden beendet. Was dort nicht gespeichert ist, geht verloren.")
}
/// Meldet den Benutzer am PC ab, oder einen anderen, der angemeldet geblieben ist. Das erlaubt der Kernel nur einem Administrator.
pub fn sign_out(other: Option<u32>) -> bool {
    unsafe { NyuEndSession(other.map_or(END_SIGN_OUT, |id| END_OTHER | id << 8)) == Status::SUCCESS }
}
