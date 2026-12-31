// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Vorlagen unter „Neu“: Es sind einfach die Dateien und Ordner in einem Ordner. In ihren Namen dürfen Bausteine stehen, die beim
//! Anlegen ausgefüllt werden. „Dateien“ zeigt und kopiert sie, in den Einstellungen verwaltet man sie.
use crate::{names::{check, ending, order, same, text, units}, Path};
use alloc::{format, string::String, vec::Vec};

/// Hier steht, was eingestellt ist.
pub const KEY: &str = r"Software\NyuOS\Dateien\Vorlagen";
/// Eigener Ordner. Fehlt der Wert, gilt `USUAL`.
pub const FOLDER: &str = "Ordner";
pub const USUAL: &str = r"%APPDATA%\Microsoft\Windows\Templates";
/// Namen in der Reihenfolge, in der sie im Menü stehen
pub const ORDER: &str = "Reihenfolge";
/// 1 = Dateiendungen zeigen
pub const ENDINGS: &str = "Endungen";
/// 1 = diesen üblichen Eintrag nicht zeigen
pub const NO_FOLDER: &str = "Ohne Ordner";
pub const NO_TEXT: &str = "Ohne Textdatei";
/// So viele stehen höchstens im Menü.
pub const MOST: usize = 40;
/// Bausteine: wie sie heißen und was dafür im Namen steht
pub const PARTS: [(&str, &str); 4] = [("Datum", "{Datum}"), ("Uhrzeit", "{Uhrzeit}"), ("Ordner", "{Ordner}"), ("Benutzer", "%USERNAME%")];

/// Womit die Bausteine gefüllt werden
pub struct Now<'a> {
    /// SYSTEMTIME: Jahr, Monat, Wochentag, Tag, Stunde, Minute
    pub time: [u16; 8],
    /// Name des Ordners, in dem es entsteht
    pub folder: &'a str,
    pub variable: &'a dyn Fn(&str) -> Option<String>,
}
/// Füllt die Bausteine aus. Was keiner ist, bleibt stehen, wie es ist.
pub fn fill(name: &str, now: &Now) -> String {
    let (mut all, mut rest) = (String::new(), name);
    while let Some(at) = rest.find(['{', '%']) {
        all += &rest[..at];
        rest = &rest[at..];
        let end = if rest.starts_with('{') { '}' } else { '%' };
        let found = rest[1..].find(end).and_then(|length| {
            let word = &rest[1..1 + length];
            let value = if end == '%' { (now.variable)(word) } else { part(word, now) }?;
            Some((value, length + 2))
        });
        match found {
            Some((value, length)) => {
                // Ein Wert kann Zeichen haben, die in einem Namen nicht gehen, etwa ein Pfad.
                all.extend(value.trim_end_matches(['\\', ':']).chars().map(|c| if c < ' ' || "\\/:*?\"<>|".contains(c) { '-' } else { c }));
                rest = &rest[length..];
            }
            None => {
                all += &rest[..1];
                rest = &rest[1..];
            }
        }
    }
    all + rest
}
fn part(word: &str, now: &Now) -> Option<String> {
    let [year, month, _, day, hour, minute, ..] = now.time;
    match word.to_lowercase().as_str() {
        "datum" => Some(format!("{year:04}-{month:02}-{day:02}")),
        "jahr" => Some(format!("{year:04}")),
        "monat" => Some(format!("{month:02}")),
        "tag" => Some(format!("{day:02}")),
        // Ein Doppelpunkt geht in einem Namen nicht.
        "uhrzeit" => Some(format!("{hour:02}-{minute:02}")),
        "ordner" => Some(now.folder.into()),
        _ => None,
    }
}
/// So heißt, was aus einer Vorlage entsteht, oder warum es so nicht geht
pub fn made(name: &[u16], now: &Now) -> Result<Path, &'static str> {
    let new = fill(&text(name), now);
    check(&new).map(|()| units(&new))
}
/// So steht sie im Menü. Bei Verknüpfungen fehlt die Endung immer.
pub fn title(name: &[u16], folder: bool, endings: bool) -> String {
    let end = ending(name, folder);
    text(if endings && !same(&name[end..], &units(".lnk")) { name } else { &name[..end] })
}
/// Die gemerkte Reihenfolge, Neues kommt danach wie im Explorer.
pub fn sort<T>(all: &mut [T], known: &[String], name: impl Fn(&T) -> &[u16]) {
    let known: Vec<Path> = known.iter().map(|one| units(one)).collect();
    let place = |one: &[u16]| known.iter().position(|other| same(other, one)).unwrap_or(known.len());
    all.sort_by(|a, b| place(name(a)).cmp(&place(name(b))).then_with(|| order(name(a), name(b))));
}
#[cfg(test)]
mod test {
    use super::*;
    fn filled(name: &str, folder: &str) -> String {
        let variable = |name: &str| match name.to_uppercase().as_str() { "USERNAME" => Some("Alex".into()), "PFAD" => Some(r"C:\a\b".into()), _ => None };
        fill(name, &Now { time: [2026, 12, 4, 31, 9, 5, 0, 0], folder, variable: &variable })
    }
    #[test]
    fn parts_are_filled() {
        assert_eq!(filled("Bericht {Datum} {UHRZEIT}.docx", "x"), "Bericht 2026-12-31 09-05.docx");
        assert_eq!(filled("{Ordner} von %username%, {Jahr}{Monat}{Tag}", "Kunde & Co"), "Kunde & Co von Alex, 20261231");
        assert_eq!(filled("{Ordner}.txt", r"C:\"), "C.txt");
        assert_eq!(filled("%PFAD%.txt", ""), "C--a-b.txt");
    }
    #[test]
    fn everything_else_stays() {
        for name in ["100 %", "50 % von 80 %.txt", "{", "}", "{}", "%%", "{was} %gibtesnicht%", "{Datum", "ä{ö}ü%ß"] {
            assert_eq!(filled(name, "x"), name);
        }
        // Was eingesetzt wird, füllt es nicht noch einmal aus.
        assert_eq!(filled("{Ordner}", "{Datum} %USERNAME%"), "{Datum} %USERNAME%");
        assert_eq!(filled("{{Datum}}", "x"), "{2026-12-31}");
    }
    #[test]
    fn bad_names_are_refused() {
        let now = Now { time: [0; 8], folder: "", variable: &|_| None };
        assert!(made(&units("{Ordner}"), &now).is_err());
        let long = "ä".repeat(250);
        assert!(made(&units("{Ordner} Bericht.txt"), &Now { folder: &long, ..now }).is_err());
    }
    #[test]
    fn titles_and_order() {
        assert_eq!(title(&units("Brief.docx"), false, false), "Brief");
        assert_eq!(title(&units("Brief.docx"), false, true), "Brief.docx");
        assert_eq!(title(&units("Seite.LNK"), false, true), "Seite");
        assert_eq!(title(&units("Projekt 1.2"), true, false), "Projekt 1.2");
        let mut all: Vec<Path> = ["b10", "Neu", "b2", "Alt"].map(units).into();
        sort(&mut all, &["alt".into(), "weg".into(), "NEU".into()], |one| one);
        assert_eq!(all, ["Alt", "Neu", "b2", "b10"].map(units));
    }
}
