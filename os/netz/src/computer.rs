// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Name des PCs: was erlaubt ist, der kurze Name dazu und Vorschläge für die Einrichtung.
//!
//! Es gibt nur einen Namen. Den kurzen für alte Programme (NetBIOS) leitet NyuOS immer davon ab, so können beide nie auseinanderlaufen.
use alloc::{format, string::String};

/// So heißt ein PC, dem noch niemand einen Namen gegeben hat.
pub const USUAL: &str = "nyuos";
/// Länger darf ein Name im Netz nicht sein (RFC 1035).
pub const LONGEST: usize = 63;
/// Länger darf der kurze nicht sein. Dahinter käme bei NetBIOS noch ein Zeichen für die Art.
pub const LONGEST_SHORT: usize = 15;

/// Namen, die sich jeder merken kann. Passt keiner, tippt man selbst einen.
pub const SUGGESTIONS: [&str; 10] = ["Wohnzimmer", "Laptop", "Workstation-Buero", "Arbeitszimmer", "Schlafzimmer", "Kinderzimmer", "Kueche", "Werkstatt", "Gaming-PC", "Familien-PC"];

/// Buchstaben ohne Umlaute, Ziffern und Bindestriche, aber keinen am Rand. Nur Ziffern sähen aus wie eine Adresse.
pub fn is_valid(name: &str) -> bool {
    let fits = !name.is_empty() && name.len() <= LONGEST && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    fits && !name.starts_with('-') && !name.ends_with('-') && !name.bytes().take(LONGEST_SHORT).all(|byte| byte.is_ascii_digit())
}
/// Der kurze Name zu einem gültigen
pub fn short(name: &str) -> String {
    name.chars().take(LONGEST_SHORT).collect::<String>().to_ascii_uppercase()
}
/// `NYUOS-4711`. Aus jeder Zahl wird eine mit vier Stellen.
pub fn numbered(random: u32) -> String {
    format!("NYUOS-{}", 1000 + random % 9000)
}
/// `NYUOS-291226`, nach dem Tag der Einrichtung
pub fn dated(year: u32, month: u32, day: u32) -> String {
    format!("NYUOS-{day:02}{month:02}{:02}", year % 100)
}
