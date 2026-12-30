// SPDX-License-Identifier: GPL-2.0-or-later
//! Findet die Zeitzone zu einem Ort, einem Land oder einem Kürzel. Die Orte stehen in einer Datei, siehe `daten/bauen.py`.
use alloc::{format, string::String, vec::Vec};
use nt::zone::PLACES;

pub const FILE: &str = r"C:\Windows\Orte.txt";
/// So viele Treffer passen gut ins Fenster.
pub const MOST: usize = 8;
/// Kürzel, wie man sie auf Webseiten und in Kalendern sieht. Manche gibt es mehrfach auf der Welt, gemeint ist die bekanntere Zone.
const SHORT: [(&str, &str); 16] = [("mez mesz cet cest", "Europe/Berlin"), ("wez wesz wet west bst", "Europe/London"), ("utc gmt", "Etc/UTC"),
    ("oez oesz eet eest", "Europe/Kiev"), ("oez oesz eet eest", "Europe/Kyiv"), ("msk", "Europe/Moscow"), ("est edt", "America/New_York"),
    ("cst cdt", "America/Chicago"), ("mst mdt", "America/Denver"), ("pst pdt", "America/Los_Angeles"), ("jst", "Asia/Tokyo"), ("kst", "Asia/Seoul"),
    ("ist", "Asia/Kolkata"), ("sgt", "Asia/Singapore"), ("aest aedt", "Australia/Sydney"), ("nzst nzdt", "Pacific/Auckland")];
/// So nennt man Länder auch.
const ALSO: [(&str, &str); 4] = [("US", "usa amerika"), ("GB", "uk england grossbritannien schottland wales"), ("NL", "holland"), ("AE", "vae emirate")];

pub struct Hit {
    pub name: String,
    /// Stelle in `PLACES`
    pub zone: usize,
    /// Heißt die Zeit dort auch so? Sonst gelten nur dieselben Regeln.
    pub named: bool,
}
/// Klein und ohne Striche. In der Datei stehen die anderen Schreibweisen schon so.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold(text, &mut out);
    out
}
/// Dasselbe in ein vorhandenes `out`. Bei jedem Buchstaben sind es über 30.000 Namen, die meisten davon nur aus ASCII.
fn fold(text: &str, out: &mut String) {
    out.clear();
    if text.is_ascii() {
        out.push_str(text);
        return out.make_ascii_lowercase();
    }
    for letter in text.chars().flat_map(char::to_lowercase) {
        out.push_str(match letter {
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ạ' | 'ả' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'č' => "c",
            'ð' | 'đ' | 'ď' => "d",
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ế' => "e",
            'ğ' => "g",
            'ì'..='ï' | 'ī' | 'ı' => "i",
            'ł' => "l",
            'ñ' | 'ń' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => "o",
            'ř' => "r",
            'ś' | 'ş' | 'š' | 'ș' => "s",
            'ß' => "ss",
            'ţ' | 'ť' | 'ț' => "t",
            'ù'..='ü' | 'ū' | 'ů' | 'ű' | 'ư' => "u",
            'ý' | 'ÿ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            '’' | '‘' => "'",
            // Punkt, der beim Kleinschreiben von İ übrig bleibt
            '\u{307}' => "",
            _ => {
                out.push(letter);
                continue;
            }
        });
    }
}
/// Beginnt im Text ein Wort so?
fn starts(text: &str, word: &str) -> bool {
    // Den ersten Buchstaben zu suchen ist schneller, als `match_indices` für jeden kurzen Namen neu vorzubereiten.
    let Some(&first) = word.as_bytes().first() else { return true };
    let bytes = text.as_bytes();
    bytes.iter().enumerate().any(|(at, &byte)| byte == first && bytes[at..].starts_with(word.as_bytes()) && text[..at].chars().next_back().is_none_or(|before| !before.is_alphanumeric()))
}
/// Die besten Treffer. `list` ist der Inhalt der Datei.
pub fn find(list: &str, wanted: &str) -> Vec<Hit> {
    let wanted = plain(wanted);
    let words: Vec<&str> = wanted.split([' ', ',']).filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let wanted = words.join(" ");
    let place = |key: &str| PLACES.iter().position(|place| place.key == key);
    // Güte, dann Reihenfolge der Datei: Dort stehen große Orte vorn.
    // Dazu Name, Land, Zone und ob sie auch so heißt. Zusammengesetzt wird erst, was übrig bleibt.
    let mut found: Vec<(u8, usize, &str, &str, usize, bool)> = Vec::new();
    for (zone, place) in PLACES.iter().enumerate() {
        let short = SHORT.iter().any(|(short, key)| *key == place.key && short.split(' ').any(|short| short == wanted));
        let names = plain(&place.names.join(" "));
        if short || words.iter().all(|word| starts(&names, word)) {
            found.push((if short { 0 } else { 3 }, 0, place.cities, "", zone, true));
        }
    }
    let (mut countries, mut zones, mut own) = (Vec::<(&str, &str, String, Vec<bool>)>::new(), Vec::new(), String::new());
    let mut last = usize::MAX;
    for (at, line) in list.lines().enumerate() {
        match line.as_bytes().first() {
            None | Some(b'#') => continue,
            Some(b'=') => zones = line[1..].split('|').map(place).collect(),
            Some(b'@') => if let Some((code, name)) = line[1..].split_once('\t') {
                let also = ALSO.iter().find(|also| also.0 == code).map_or("", |also| also.1);
                let known = format!("{} {also}", plain(name));
                // Welche Wörter schon zum Land passen, gilt für alle seine Orte.
                let hits: Vec<bool> = words.iter().map(|word| starts(&known, word)).collect();
                countries.push((code, name, known, hits));
            },
            _ => {
                let mut cells = line.split('\t');
                let (Some(name), Some(code), Some(zone)) = (cells.next(), cells.next(), cells.next()) else { continue };
                let more = cells.next().unwrap_or("");
                fold(name, &mut own);
                // Orte eines Landes stehen oft hintereinander.
                if countries.get(last).is_none_or(|country| country.0 != code) {
                    last = countries.binary_search_by_key(&code, |country| country.0).unwrap_or(usize::MAX);
                }
                let country = countries.get(last);
                // Kurzes steckt zufällig in vielen fremden Schreibweisen.
                let other = |word: &str| if word.len() < 4 { more.split(',').any(|more| more == word) } else { starts(more, word) };
                if !words.iter().enumerate().all(|(at, word)| country.is_some_and(|country| country.3[at]) || starts(&own, word) || other(word)) {
                    continue;
                }
                let country = country.map_or(("", ""), |country| (country.1, &country.2[..]));
                let (named, zone) = zone.strip_prefix('~').map_or((true, zone), |zone| (false, zone));
                let Some(Some(zone)) = zone.parse::<usize>().ok().and_then(|zone| zones.get(zone).copied()) else { continue };
                let quality = if own == wanted { 0 } else if own.starts_with(&wanted) || country.1.split(' ').any(|word| word == wanted) { 1 }
                    else if more.split(',').any(|more| more == wanted) { 2 } else { 4 };
                found.push((quality, at, name, country.0, zone, named));
            }
        }
    }
    // Wer nur ein paar Buchstaben tippt, trifft Tausende. Etwas mehr bleibt übrig, weil manche Orte gleich heißen.
    if found.len() > 4 * MOST {
        found.select_nth_unstable_by_key(4 * MOST, |one| (one.0, one.1));
        found.truncate(4 * MOST);
    }
    found.sort_by_key(|one| (one.0, one.1));
    let mut hits: Vec<Hit> = Vec::new();
    for (.., name, country, zone, named) in found {
        let name = if country.is_empty() { name.into() } else { format!("{name}, {country}") };
        if hits.len() < MOST && !hits.iter().any(|hit| hit.name == name && hit.zone == zone) {
            hits.push(Hit { name, zone, named });
        }
    }
    hits
}
/// „8 Stunden später“ gegenüber hier
pub fn difference(minutes: i32) -> String {
    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
    let part = match rest { 0 => "", 15 => ",25", 30 => ",5", _ => ",75" };
    match minutes {
        0 => "wie hier".into(),
        _ => format!("{hours}{part} Stunde{} {}", if hours == 1 && rest == 0 { "" } else { "n" }, if minutes > 0 { "später" } else { "früher" }),
    }
}
