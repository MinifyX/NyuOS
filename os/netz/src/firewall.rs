// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Firewall. Alle Pakete kommen hier vorbei, in beiden Richtungen, und es gibt genau zwei Fragen.
//!
//! - Von außen ist alles zu. Herein kommen Antworten: auf eigene Verbindungen und auf Pakete, die ein Programm kurz vorher
//!   dorthin geschickt hat. Mehr nur zu einem Programm, dem der Benutzer das eigens erlaubt hat, und nur aus dem eigenen Netz.
//! - Beides gilt je Art des Netzes: privat, Domäne, öffentlich. Welche Art das Netz hat, sagt der Benutzer beim ersten Verbinden.
//! - Nach außen darf ein Programm erst, wenn der Benutzer es erlaubt hat. Wer nur Verbindungen annehmen darf, antwortet auf
//!   ihnen, mehr nicht.
//!
//! Programme auf demselben Rechner dürfen miteinander reden. Was von einem anderen Rechner kommt und so tut, als käme es von
//! hier, fällt vorher weg: Entscheidend ist der Weg, nicht die Adresse.
use crate::wire::Mac;
use alloc::{string::String, vec::Vec};

/// Arten von Netzen, in einer Regel auch mehrere zusammen
pub const PRIVATE: u8 = 1;
pub const DOMAIN: u8 = 2;
pub const PUBLIC: u8 = 4;
pub const EVERYWHERE: u8 = PRIVATE | DOMAIN | PUBLIC;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Noch nicht gefragt oder noch keine Antwort
    Unknown,
    Allowed,
    Denied,
}
/// Wie lange nach dem letzten eigenen Paket eine UDP-Antwort noch als solche gilt, in Millisekunden
pub const ANSWER_TIME: u64 = 120_000;

/// Darf ein Paket dieses Programms hinaus? `inside` = es verlässt den Rechner gar nicht.
pub fn may_leave(permission: Permission, inside: bool) -> bool {
    inside || permission == Permission::Allowed
}
/// Darf ein Paket zu diesem Programm? `asked` = es gehört zu einer eigenen Verbindung oder antwortet auf ein eigenes Paket.
/// `open` = der Benutzer lässt dieses Programm Verbindungen annehmen, `near` = es kommt aus dem eigenen Netz.
pub fn may_enter(inside: bool, asked: bool, open: bool, near: bool) -> bool {
    inside || asked || open && near
}

/// Was der Benutzer zu einem Programm gesagt hat
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub path: String,
    /// SHA-256 der Datei. Tauscht jemand das Programm aus, gilt die Regel nicht mehr.
    pub hash: [u8; 32],
    /// In diesen Netzen ist es erlaubt. 0 = nirgends
    pub nets: u8,
    /// Für Verbindungen von außen statt nach außen
    pub incoming: bool,
    pub about: About,
}
/// Was bei der Antwort über das Programm bekannt war. Ein Installationsprogramm ist hinterher oft gelöscht, und dann wüsste niemand mehr, wer das war.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    /// Wer es unterschrieben hat, nur geprüft. Leer: niemand
    pub maker: String,
    /// Das Programm, das es gestartet hat. Leer: der Benutzer oder NyuOS selbst
    pub from: String,
}
impl About {
    /// Zeichen, die eine Zeile teilen könnten, fallen weg.
    pub fn new(maker: &str, from: &str) -> About {
        let clean = |text: &str| text.chars().filter(|c| !c.is_control()).take(MOST_ABOUT).collect();
        About { maker: clean(maker), from: clean(from) }
    }
}
const MOST_ABOUT: usize = 260;
pub const MOST_RULES: usize = 1000;
const HEAD: &str = "NyuOS Firewall 3";
/// Wusste noch nichts über die Programme.
const PLAIN: &str = "NyuOS Firewall 2";
/// Kannte noch keine Arten von Netzen.
const OLD: &str = "NyuOS Firewall 1";

/// Eine Zeile je Regel: `ja`, `nein` oder `ja:` mit der Zahl der erlaubten Netze, Prüfsumme, Pfad, dahinter nach je einem Tabulator Hersteller und
/// Herkunft, wenn etwas davon bekannt ist. Für Verbindungen von außen steht `herein-` davor.
pub fn write_rules(rules: &[Rule]) -> String {
    let mut out = String::from(HEAD);
    out.push('\n');
    for rule in rules {
        out.push_str(if rule.incoming { "herein-" } else { "" });
        match rule.nets {
            0 => out.push_str("nein "),
            EVERYWHERE => out.push_str("ja "),
            nets => out.push_str(&alloc::format!("ja:{nets} ")),
        }
        rule.hash.iter().for_each(|byte| out.push_str(&alloc::format!("{byte:02x}")));
        out.push(' ');
        out.push_str(&rule.path);
        if rule.about != About::default() {
            out.push_str(&alloc::format!("\t{}\t{}", rule.about.maker, rule.about.from));
        }
        out.push('\n');
    }
    out
}
/// Was unverständlich ist, zählt nicht. Dann wird eben wieder gefragt.
pub fn read_rules(text: &str) -> Vec<Rule> {
    let mut lines = text.lines();
    let old = match lines.next() {
        Some(HEAD | PLAIN) => false,
        Some(OLD) => true,
        _ => return Vec::new(),
    };
    lines.filter_map(|line| {
        let mut parts = line.splitn(3, ' ');
        let (answer, digits, path) = (parts.next()?, parts.next()?.as_bytes(), parts.next()?);
        let digit = |at: usize| char::from(*digits.get(at)?).to_digit(16).map(|digit| digit as u8);
        let mut hash = [0; 32];
        for (i, byte) in hash.iter_mut().enumerate() {
            *byte = digit(2 * i)? << 4 | digit(2 * i + 1)?;
        }
        let (answer, incoming) = answer.strip_prefix("herein-").map_or((answer, false), |rest| (rest, true));
        let nets = match answer {
            // Gefragt war früher nur nach dem eigenen Netz. Unter Fremden gilt das nicht.
            "ja" if old && incoming => PRIVATE | DOMAIN,
            "ja" => EVERYWHERE,
            "nein" => 0,
            _ => answer.strip_prefix("ja:")?.parse().ok().filter(|nets| (1..EVERYWHERE).contains(nets))?,
        };
        let mut parts = path.split('\t');
        let (path, maker, from) = (parts.next()?, parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        (digits.len() == 64 && !path.is_empty()).then(|| Rule { path: path.into(), hash, nets, incoming, about: About::new(maker, from) })
    }).take(MOST_RULES).collect()
}
/// Ein geändertes Programm ist unbekannt, auch wenn es vorher verboten war.
/// `net` ist das Netz, in dem der Rechner gerade steckt.
pub fn decide(rules: &[Rule], path: &str, hash: &[u8; 32], incoming: bool, net: u8) -> Permission {
    match nets_of(rules, path, hash, incoming) {
        Some(nets) if nets & net != 0 => Permission::Allowed,
        Some(_) => Permission::Denied,
        None => Permission::Unknown,
    }
}
/// Wo der Benutzer es erlaubt hat. `None`: noch nie gefragt
pub fn nets_of(rules: &[Rule], path: &str, hash: &[u8; 32], incoming: bool) -> Option<u8> {
    rules.iter().find(|rule| rule.incoming == incoming && rule.path.to_lowercase() == path.to_lowercase() && rule.hash == *hash).map(|rule| rule.nets)
}
/// Dieses Programm hat seine Regel gerade gebraucht. Am Ende stehen die neuesten, entschieden wird dadurch nichts.
pub fn used(rules: &mut [Rule], path: &str, incoming: bool) {
    if let Some(at) = rules.iter().position(|rule| rule.incoming == incoming && rule.path.to_lowercase() == path.to_lowercase()) {
        rules[at..].rotate_left(1);
    }
}
/// Ersetzt, was über diesen Pfad und diese Richtung schon dasteht. `None` vergisst es.
pub fn set_rule(rules: &mut Vec<Rule>, path: &str, incoming: bool, new: Option<([u8; 32], u8)>) -> bool {
    let before = rules.len();
    // Was über dieselbe Datei schon bekannt war, bleibt.
    let same = |rule: &&Rule| rule.path.to_lowercase() == path.to_lowercase() && new.is_some_and(|new| new.0 == rule.hash);
    let about = rules.iter().find(same).map(|rule| rule.about.clone()).unwrap_or_default();
    rules.retain(|rule| rule.incoming != incoming || rule.path.to_lowercase() != path.to_lowercase());
    if let Some((hash, nets)) = new {
        // Ein Zeilenende im Pfad gäbe eine zweite Regel. Bei Dateien ist es verboten, hier trotzdem geprüft.
        if rules.len() >= MOST_RULES || path.is_empty() || path.chars().any(char::is_control) {
            return false;
        }
        rules.push(Rule { path: path.into(), hash, nets: nets & EVERYWHERE, incoming, about });
        return true;
    }
    rules.len() < before
}

/// Merkt sich zu allen Regeln dieser Datei, wer sie gemacht und gestartet hat.
pub fn describe(rules: &mut [Rule], path: &str, hash: &[u8; 32], about: &About) {
    rules.iter_mut().filter(|rule| rule.path.to_lowercase() == path.to_lowercase() && rule.hash == *hash).for_each(|rule| rule.about = about.clone());
}

/// Ein Netz, dessen Art der Benutzer genannt hat. Erkannt wird es an seinem Router. Den kann jemand nachmachen, wie bei Windows auch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub router: Mac,
    /// `PRIVATE` oder `PUBLIC`
    pub kind: u8,
    pub name: String,
}
/// Mehr merkt er sich nicht, das älteste fällt weg.
pub const MOST_PLACES: usize = 256;
const PLACES: &str = "NyuOS Netze 1";

/// Eine Zeile je Netz: Art, Router, Name
pub fn write_places(places: &[Place]) -> String {
    let mut out = String::from(PLACES);
    out.push('\n');
    for place in places {
        out.push_str(if place.kind == PRIVATE { "privat " } else { "öffentlich " });
        place.router.iter().for_each(|byte| out.push_str(&alloc::format!("{byte:02x}")));
        out.push_str(&alloc::format!(" {}\n", place.name));
    }
    out
}
/// Was unverständlich ist, zählt nicht. Dann wird eben wieder gefragt.
pub fn read_places(text: &str) -> Vec<Place> {
    let mut lines = text.lines();
    if lines.next() != Some(PLACES) {
        return Vec::new();
    }
    lines.filter_map(|line| {
        let mut parts = line.splitn(3, ' ');
        let kind = match parts.next()? {
            "privat" => PRIVATE,
            "öffentlich" => PUBLIC,
            _ => return None,
        };
        let number = parts.next().filter(|digits| digits.len() == 12 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
        let number = u64::from_str_radix(number, 16).ok()?.to_be_bytes();
        let mut router = Mac::default();
        router.copy_from_slice(&number[2..]);
        Some(Place { router, kind, name: parts.next()?.into() })
    }).take(MOST_PLACES).collect()
}
/// Merkt sich die Antwort. Das zuletzt genannte steht am Ende.
pub fn set_place(places: &mut Vec<Place>, new: Place) {
    places.retain(|place| place.router != new.router);
    if places.len() >= MOST_PLACES {
        places.remove(0);
    }
    places.push(new);
}
