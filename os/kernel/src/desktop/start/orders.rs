// SPDX-License-Identifier: GPL-2.0-or-later
//! Befehle in der Suche: „Sperren“, „Dunkel“ oder „Papierkorb leeren“, offene Fenster und kleine Antworten wie die Kalenderwoche oder eine GUID.
//!
//! Was gemeint ist, erkennt die Suche am Text, Kürzel davor braucht niemand. Was ausschaltet, fragt in derselben Zeile noch einmal nach.
use super::*;
use alloc::vec;
use krypto::{hash::{Hash, Sha256}, old::{Md5, Sha1}};
use nt::shortcut::Act;

/// So viele Befehle und Fenster stehen höchstens da, sonst käme man nicht bis zu den Dateien.
const MOST: (usize, usize) = (3, 3);
/// Kürzer steht ein Text in fast jedem Fenstertitel.
const SHORTEST: usize = 2;
/// So schnell hintereinander ist es ein Doppelklick.
const DOUBLE: u64 = 600 * time::MILLISECOND;

#[derive(Clone, PartialEq, Debug)]
pub enum Go {
    Act(Act),
    Dark,
    Quiet,
    Awake,
    Silent,
    /// Wie `wish`, aber erst nach dem zweiten Mal
    Wish(usize),
    EmptyBin,
    Front(u32),
    /// Alle Fenster eines Programms, gefragt wird jedes wie mit dem Kreuz
    Close(Vec<u32>),
    Copy(String),
    Console(String),
}
#[derive(Clone)]
pub struct Order {
    pub title: String,
    pub about: String,
    pub strokes: &'static [Stroke],
    pub color: grafik::Color,
    pub go: Go,
}
impl Order {
    /// Was auf dem Knopf in der Vorschau steht
    pub fn button(&self) -> &'static str {
        match self.go {
            Go::Copy(_) => "Kopieren",
            Go::Front(_) => "Zeigen",
            Go::Close(_) => "Beenden",
            _ => "Ausführen",
        }
    }
}

const BLUE: u32 = 0x4f6bd8;
const GRAY: u32 = 0x6b6a75;
const RED: u32 = 0xd9534f;
const TEAL: u32 = 0x1d8794;
/// Name, andere Wörter dafür, was es tut, Zeichen, Farbe
type Line = (&'static str, &'static str, &'static str, &'static [Stroke], u32, Go);
const ALL: [Line; 21] = [
    ("Sperren", "abschließen lock", "Sperrt den PC, Programme laufen weiter", sign::LOCK, GRAY, Go::Act(Act::Lock)),
    ("Ausschalten", "herunterfahren shutdown", "Beendet alles und schaltet den PC aus", sign::POWER, RED, Go::Wish(1)),
    ("Neu starten", "neustart restart reboot", "Beendet alles und startet den PC neu", sign::RESTART, RED, Go::Wish(0)),
    ("Abmelden", "logout benutzer wechseln", "Beendet deine Programme", sign::SIGN_OUT, RED, Go::Wish(2)),
    ("Papierkorb leeren", "müll endgültig löschen", "Fragt vorher noch einmal", sign::BIN, RED, Go::EmptyBin),
    ("Dunkel einschalten", "darkmode nacht", "Macht NyuOS dunkel", sign::MOON, 0x8457de, Go::Dark),
    ("Hell einschalten", "lightmode darkmode tag", "Macht NyuOS hell", sign::SUN, 0xe0922f, Go::Dark),
    ("Nicht stören", "ruhe fokus mitteilungen", "", sign::BELL, 0x5a5bd4, Go::Quiet),
    ("Wach halten", "awake ruhezustand", "", grafik::care::CUP, 0x9a6240, Go::Awake),
    ("Ton stummschalten", "mute leise lautlos", "", sign::SOUND_OFF, TEAL, Go::Silent),
    ("Bereich aufnehmen", "screenshot ausschneiden", "Bildschirmfoto von einem Teil", sign::SCREEN, 0x2f8fe0, Go::Act(Act::Shot)),
    ("Ganzen Bildschirm aufnehmen", "screenshot", "Bildschirmfoto von allem", sign::SCREEN, 0x2f8fe0, Go::Act(Act::ShotScreen)),
    ("Farbe aufnehmen", "pipette farbcode hex", "Kopiert die Farbe unter dem Zeiger", sign::PEN, 0xc2487e, Go::Act(Act::Dropper)),
    ("Idee festhalten", "notiz zettel merken", "Öffnet das kleine Feld von „Spark“", sign::PEN, 0xe0922f, Go::Act(Act::Note)),
    ("Fenster anheften", "immer vorn lösen", "Bleibt vor allen anderen, noch einmal löst es", sign::PIN, BLUE, Go::Act(Act::Pin)),
    ("Fenster aufteilen", "zonen layout hälfte", "Zeigt die Karte mit Aufteilungen", sign::SCREEN, BLUE, Go::Act(Act::Plans)),
    ("Desktop zeigen", "schreibtisch alle fenster verkleinern", "Alle Fenster weg, noch einmal holt sie zurück", sign::SCREEN, GRAY, Go::Act(Act::HideAll)),
    ("Mitteilungen zeigen", "benachrichtigungen", "Öffnet die Liste mit dem Kalender", sign::BELL, 0x5a5bd4, Go::Act(Act::News)),
    ("Kontrollzentrum öffnen", "schnelleinstellungen lautstärke", "Ton, Netz, Energie und mehr", sign::SLIDERS, GRAY, Go::Act(Act::Control)),
    ("Programme im Hintergrund", "infobereich tray systray symbole taskleiste läuft hintergrund", "Was ohne Fenster weiterläuft", sign::SLIDERS, GRAY, Go::Act(Act::Tray)),
    ("Tastatur wechseln", "layout sprache", "Das nächste Layout", sign::KEYBOARD, GRAY, Go::Act(Act::Layout)),
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn hashed<H: Hash>(text: &str) -> String {
    let mut hash = H::default();
    hash.add(text.as_bytes());
    hex(hash.finish().as_ref())
}
fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for part in bytes.chunks(3) {
        let all = part.iter().fold(0u32, |all, &byte| all << 8 | u32::from(byte)) << (8 * (3 - part.len()));
        for at in 0..4 {
            text.push(if at <= part.len() { SIGNS[(all >> (18 - 6 * at) & 63) as usize].into() } else { '=' });
        }
    }
    text
}
/// Zufällig, Version 4
fn guid() -> String {
    let [high, low] = [crate::random::next(), crate::random::next()];
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", high >> 32, high >> 16 & 0xffff, high & 0xfff, 0x8000 | low >> 48 & 0x3fff, low & 0xffff_ffff_ffff)
}
/// Was sich ohne Suchen beantworten lässt: die Antwort und was sie ist. Genommen wird sie in die Zwischenablage.
fn answer(query: &str, now: SystemTime, ip: Option<&str>) -> Option<(String, String)> {
    let small = query.to_lowercase();
    if let Some((word, rest)) = query.split_once(' ').map(|(word, rest)| (word, rest.trim())).filter(|parts| !parts.1.is_empty()) {
        let (kind, result) = match &word.to_lowercase()[..] {
            "sha256" | "sha-256" => ("SHA-256", hashed::<Sha256>(rest)),
            "sha1" | "sha-1" => ("SHA-1", hashed::<Sha1>(rest)),
            "md5" => ("MD5", hashed::<Md5>(rest)),
            "base64" => ("Base64", base64(rest.as_bytes())),
            _ => ("", String::new()),
        };
        if !kind.is_empty() {
            return Some((result, format!("{kind} von „{rest}“")));
        }
    }
    let [year, month, day, ..] = now.parts();
    Some(match &small[..] {
        "guid" | "uuid" => (guid(), "Neue GUID, zufällig".into()),
        "kw" | "kalenderwoche" | "woche" => (format!("KW {}", calendar::week_of(now)), format!("Kalenderwoche am {day:02}.{month:02}.{year}")),
        "datum" | "heute" => (format!("{day:02}.{month:02}.{year}"), calendar::long_date(now)),
        "ip" | "ip-adresse" | "meine ip" => (ip?.into(), "Adresse dieses PCs im eigenen Netz".into()),
        _ => return None,
    })
}
/// „rechner beenden“ oder „schließe rechner“: welches Programm gemeint ist. Das letzte Wort darf noch halb dastehen. `query` steht in Kleinbuchstaben.
fn ending(query: &str) -> Option<&str> {
    let first = query.split_once(' ').filter(|parts| matches!(parts.0, "beende" | "beenden" | "schließe" | "schließen")).map(|parts| parts.1);
    let last = || query.rsplit_once(' ').filter(|parts| parts.1.chars().count() >= SHORT && ["beenden", "schließen"].iter().any(|word| word.starts_with(parts.1))).map(|parts| parts.0);
    first.or_else(last).map(str::trim).filter(|name| name.chars().count() >= SHORTEST)
}
/// Die passenden Befehle, der beste zuerst
fn known(query: &str) -> Vec<&'static Line> {
    static LINES: [Line; ALL.len()] = ALL;
    let long = query.chars().count() >= SHORT;
    let mut found: Vec<(u8, &Line)> = LINES.iter().filter(|_| !query.is_empty()).filter_map(|line| {
        // Mitten im Wort zählt nicht, sonst stünde bei „ton“ auch, was nur so klingt.
        let name = rank(line.0, query).filter(|&rank| rank == 0 && query.chars().count() >= SHORTEST || rank == 1 && long);
        Some((name.or_else(|| (long && line.1.split(' ').any(|word| word.starts_with(query))).then_some(2))?, line))
    }).collect();
    found.sort_by_key(|found| found.0);
    found.into_iter().map(|found| found.1).collect()
}

impl Desktop {
    /// Alles zu diesem Text: vorn, was eindeutig ist, wie viele das sind, und bis wohin danach die gehen, die so anfangen
    pub fn orders(&self, query: &str) -> (Vec<Order>, usize, usize) {
        let query = query.trim();
        let small = query.to_lowercase();
        let mut all = Vec::new();
        if let Some(line) = query.strip_prefix('>').map(str::trim).filter(|line| !line.is_empty()) {
            all.push(Order { title: line.into(), about: "In der Konsole ausführen".into(), strokes: sign::CONSOLE, color: 0x2b2a33, go: Go::Console(line.into()) });
            return (all, 1, 1);
        }
        if let Some((title, about)) = answer(query, SystemTime::now().local(), self.own_address()) {
            all.push(Order { go: Go::Copy(title.clone()), title, about, strokes: sign::INFO, color: BLUE });
        }
        let first = all.len();
        let on = |on: bool, yes: &'static str, no: &'static str| if on { yes } else { no };
        all.extend(known(&small).into_iter().filter(|line| line.5 != Go::Dark || (line.3 == sign::SUN) == grafik::is_dark()).take(MOST.0).map(|line| {
            let about = match line.5 {
                Go::Quiet => on(self.has_quiet(), "Ist an, Enter schaltet es aus", "Ist aus, Enter schaltet es ein"),
                Go::Awake => on(self.is_kept_awake(), "Ist an, Enter schaltet es aus", "Der Bildschirm bleibt an, bis du es ausschaltest"),
                Go::Silent => on(self.loud(0).1, "Ist stumm, Enter schaltet den Ton ein", "Enter schaltet den Ton aus"),
                _ => line.2,
            };
            Order { title: line.0.into(), about: about.into(), strokes: line.3, color: line.4, go: line.5.clone() }
        }));
        if small.chars().count() >= SHORTEST {
            let mut windows: Vec<(u8, &Window)> = self.windows.iter().rev().filter(|window| window.has(VISIBLE) && window.has(CAPTION) && !window.has(DISABLED | POPUP) && !window.away && !window.is_backdrop())
                .filter_map(|window| Some((rank(&window.title, &small).filter(|&rank| rank < 2)?, window))).collect();
            windows.sort_by_key(|found| found.0);
            all.extend(windows.into_iter().take(MOST.1).map(|(_, window)| Order { title: window.title.clone(), about: "Offenes Fenster".into(), strokes: sign::SCREEN, color: BLUE, go: Go::Front(window.id) }));
        }
        if let Some(name) = ending(&small) {
            // Ein Eintrag je Programm, auch wenn es mehrere Fenster hat
            let mut programs: Vec<(String, Vec<u32>)> = Vec::new();
            for window in self.windows.iter().rev().filter(|window| window.has(VISIBLE) && window.has(CAPTION) && !window.has(POPUP) && window.parent == 0 && !window.away && !window.is_backdrop()) {
                let path = dock::path_of(window);
                match programs.iter_mut().find(|program| program.0 == path) {
                    Some(program) => program.1.push(window.id),
                    None => programs.push((path, vec![window.id])),
                }
            }
            all.extend(programs.into_iter().map(|(path, windows)| (self.start.name_of(&path), path, windows)).filter(|found| rank(&found.0, name).is_some_and(|rank| rank < 2)).take(MOST.1).map(|(title, path, windows)| {
                let about = match windows.len() {
                    // Die Konsole gehört zum System, dort geht nur das Fenster zu.
                    _ if path.is_empty() => "Schließt das Fenster, was darin läuft, läuft weiter".into(),
                    1 => "Wie mit dem Kreuz am Fenster".into(),
                    count => format!("Alle {count} Fenster, wie mit dem Kreuz"),
                };
                Order { title: title + if path.is_empty() { " schließen" } else { " beenden" }, about, strokes: sign::POWER, color: RED, go: Go::Close(windows) }
            }));
        }
        let near = |order: &Order| rank(&order.title, &small) == Some(0);
        all[first..].sort_by_key(|order| !near(order));
        let end = first + all[first..].iter().filter(|order| near(order)).count();
        (all, first, end)
    }
    /// Führt ihn aus. Ausschalten und Ähnliches fragt beim ersten Mal nur nach.
    pub fn obey_order(&mut self, at: usize) {
        let Some(order) = self.start.orders.get(at).cloned() else { return };
        if matches!(order.go, Go::Wish(_)) {
            match self.start.sure {
                // Ein Doppelklick ist noch keine Antwort.
                Some(asked) if time::now() < asked + DOUBLE => return,
                Some(_) => {
                    self.close_start();
                    return self.go_order(order.go);
                }
                None => {}
            }
            self.change_start(|start| {
                start.sure = Some(time::now());
                let order = &mut start.orders[at];
                order.about = "Noch einmal Enter zum Bestätigen".into();
                order.title += "?";
            });
            // Der Titel ist jetzt ein anderer, gewählt bleibt trotzdem diese Zeile.
            if let Some(cell) = self.start.cells.iter().position(|cell| cell.what == What::Order(at)) {
                self.select(cell);
            }
            return self.turn_sight();
        }
        self.close_start();
        self.go_order(order.go);
    }
    fn go_order(&mut self, go: Go) {
        match go {
            Go::Act(act) => self.run_shortcut(act),
            Go::Dark => self.turn_dark(),
            Go::Quiet => self.keep_quiet(!self.has_quiet()),
            Go::Awake => self.stay_awake(if self.is_kept_awake() { None } else { Some(0) }),
            Go::Silent => self.mute_loud(0),
            Go::Wish(wish) => super::wish(wish),
            Go::EmptyBin => run::order(FILES, "/papierkorb /leeren"),
            Go::Front(id) => self.restore(id),
            Go::Close(windows) => windows.into_iter().for_each(|id| self.close(id)),
            Go::Copy(text) => crate::clipboard::set_text(&text),
            // Was aus einem Browser stammt, zeigt erst „Ausführen“ mit seiner Warnung.
            Go::Console(line) if crate::clipboard::is_from_web() => self.offer_run(&format!("cmd /k {line}")),
            Go::Console(line) => self.run_line(false, &line),
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let now = SystemTime(134_278_560_000_000_000);
    let [year, month, day, ..] = now.parts();
    let found = |query: &str| answer(query, now, Some("192.168.1.5")).map(|found| found.0);
    for (query, wanted) in [("md5 abc", "900150983cd24fb0d6963f7d28e17f72"), ("SHA1 abc", "a9993e364706816aba3e25717850c26c9cd0d89d"),
        ("sha256 abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"), ("base64 Ma", "TWE="), ("base64 M", "TQ=="), ("base64 Man", "TWFu"), ("ip", "192.168.1.5")] {
        assert!(found(query).as_deref() == Some(wanted), "{query}: {:?}", found(query));
    }
    assert!(found("heute") == Some(format!("{day:02}.{month:02}.{year}")) && found("kw").is_some_and(|week| week.starts_with("KW ")));
    let (one, two) = (guid(), guid());
    assert!(one != two && one.len() == 36 && one.as_bytes()[14] == b'4' && b"89ab".contains(&one.as_bytes()[19]), "{one}");
    assert!(["", "md5", "md5 ", "base64", "wocher", "guid x"].iter().all(|query| found(query).is_none()) && answer("ip", now, None).is_none());
    for (query, wanted) in [("rechner beenden", Some("rechner")), ("rechner bee", Some("rechner")), ("rechner be", None), ("schließe admin center", Some("admin center")), ("admin center schließen", Some("admin center")), ("beenden", None), ("beende ", None), ("beende x", None), ("rechner", None), ("rechner öffnen", None)] {
        assert!(ending(query) == wanted, "{query}: {:?}", ending(query));
    }
    let first = |query: &str| known(query).first().map(|line| line.0);
    for (query, wanted) in [("sperr", "Sperren"), ("aus", "Ausschalten"), ("neustart", "Neu starten"), ("papierkorb l", "Papierkorb leeren"), ("reboot", "Neu starten"), ("stören", "Nicht stören"), ("ton", "Ton stummschalten")] {
        assert!(first(query) == Some(wanted), "{query}: {:?}", first(query));
    }
    assert!(first("s").is_none() && first("").is_none() && first("alten").is_none());
}
