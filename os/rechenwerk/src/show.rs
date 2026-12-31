// SPDX-License-Identifier: GPL-2.0-or-later
//! Zahlen und Rechnungen zum Lesen: Punkt alle drei Stellen, Komma vor den Nachkommastellen, ein richtiges Minus
use crate::{big::Big, Ratio};
use alloc::{format, string::{String, ToString}, vec::Vec};

fn grouped(digits: &str, by: usize, between: char) -> String {
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at != 0 && (digits.len() - at) % by == 0 {
            out.push(between);
        }
        out.push(digit);
    }
    out
}
/// Vor und hinter dem Komma, mit höchstens `digits` Stellen. Dazu die Zehnerpotenz, wenn es ohne zu lang würde.
fn parts(value: &Ratio, digits: u32) -> (String, String, i32) {
    if value.is_zero() {
        return ("0".into(), String::new(), 0);
    }
    // Wo die erste Stelle steht: 1234 hat 3, 0,05 hat −2.
    let size = value.size();
    let mut first = ((value.over.bits() as i64 - value.under.bits() as i64) * 30103).div_euclid(100_000) as i32 - 1;
    let ten = |power: i32| {
        let ten = Big::ten(power.unsigned_abs());
        if power < 0 { Ratio { minus: false, over: Big::one(), under: ten } } else { Ratio { minus: false, over: ten, under: Big::one() } }
    };
    while size >= ten(first + 1) {
        first += 1;
    }
    let whole = |first: i32| {
        let places = digits as i32 - 1 - first;
        let (over, under) = if places < 0 { (size.over.clone(), size.under.mul(&Big::ten(places.unsigned_abs()))) } else { (size.over.mul(&Big::ten(places as u32)), size.under.clone()) };
        over.left(1).add(&under).divide(&under.left(1)).map_or(Big::ZERO, |parts| parts.0).text(10)
    };
    let mut text = whole(first);
    if text.len() > digits as usize {
        // 9,99… wurde beim Runden zu 10.
        first += 1;
        text.pop();
    }
    let text = text.trim_end_matches('0');
    if first >= digits as i32 || first < -9 && text.len() as i32 - first > digits as i32 {
        return (text[..1].into(), text[1..].into(), first);
    }
    if first < 0 {
        return ("0".into(), format!("{}{text}", "0".repeat((-1 - first) as usize)), 0);
    }
    let front = first as usize + 1;
    (format!("{text:0<front$}")[..front].into(), text.get(front..).unwrap_or("").into(), 0)
}
/// „1.234,5“, sehr Großes und sehr Kleines als „1,5 × 10^20“
pub fn number(value: &Ratio, digits: u32) -> String {
    let (whole, part, power) = parts(value, digits);
    let mut out = if value.minus { String::from("−") } else { String::new() };
    out += &grouped(&whole, 3, '.');
    if !part.is_empty() {
        out = out + "," + &part;
    }
    if power != 0 {
        out = format!("{out} × 10^{power}").replace("^-", "^−");
    }
    out
}
/// Dieselbe Zahl so, wie man sie tippt: „1234,5“
pub fn typed(value: &Ratio, digits: u32) -> String {
    number(value, digits).replace(['.', ' '], "").replace('−', "-")
}
/// Mit fester Zahl von Nachkommastellen, für Geld
pub fn fixed(value: &Ratio, places: u32) -> String {
    let rounded = value.rounded(places);
    let digits = rounded.over.mul(&Big::ten(places)).divide(&rounded.under).map_or(Big::ZERO, |parts| parts.0).text(10);
    let digits = format!("{digits:0>width$}", width = places as usize + 1);
    let (whole, part) = digits.split_at(digits.len() - places as usize);
    format!("{}{}{}{part}", if rounded.minus { "−" } else { "" }, grouped(whole, 3, '.'), if places > 0 { "," } else { "" })
}
/// Ganze Zahl zu einer Basis. Negatives steht bei 16, 8 und 2 als Zweierkomplement da.
pub fn based(value: i64, base: u32) -> String {
    if base == 10 {
        return format!("{}{}", if value < 0 { "−" } else { "" }, grouped(&value.unsigned_abs().to_string(), 3, '.'));
    }
    grouped(&Big::from(u128::from(value as u64)).text(base), 4, ' ')
}
/// Eine getippte Rechnung mit Luft um die Rechenzeichen
pub fn tidy(text: &str) -> String {
    let mut out = String::new();
    let letters: Vec<char> = text.chars().filter(|c| *c != ' ').collect();
    let mut at = 0;
    while at < letters.len() {
        let c = letters[at];
        let before = at.checked_sub(1).map(|at| letters[at]);
        let alone = before.is_none_or(|c| "(+-−×÷^√".contains(c));
        match c {
            _ if c.is_ascii_digit() => {
                let end = letters[at..].iter().position(|c| !c.is_ascii_digit()).map_or(letters.len(), |count| at + count);
                let digits: String = letters[at..end].iter().collect();
                // Hinter dem Komma steht kein Punkt.
                out += &if before == Some(',') { digits } else { grouped(&digits, 3, '.') };
                at = end;
                continue;
            }
            '-' | '−' if alone => out.push('−'),
            '-' | '−' => out += " − ",
            '+' | '×' | '÷' => {
                out.push(' ');
                out.push(c);
                out.push(' ');
            }
            '%' => out += " %",
            _ => out.push(c),
        }
        at += 1;
    }
    out.trim_end().into()
}
/// Macht aus Eingefügtem eine Rechnung, mit Komma oder Punkt und auch mit dem Ergebnis dahinter. `None`, wenn es keine ist.
pub fn pasted(text: &str) -> Option<String> {
    let text = text.trim().lines().next()?.split('=').next()?.trim();
    let mut out = String::new();
    let letters: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && *c != '€' && *c != '$').collect();
    let mut at = 0;
    while at < letters.len() {
        let c = letters[at];
        if c.is_ascii_digit() || c == '.' || c == ',' {
            let end = letters[at..].iter().position(|c| !c.is_ascii_digit() && *c != '.' && *c != ',').map_or(letters.len(), |count| at + count);
            out += &one_number(&letters[at..end].iter().collect::<String>());
            at = end;
            continue;
        }
        out.push(match c {
            '*' | '·' | 'x' | 'X' => '×',
            '/' | ':' => '÷',
            '−' | '–' => '-',
            _ => c.to_ascii_lowercase(),
        });
        at += 1;
    }
    Some(out).filter(|out| !out.is_empty() && out.len() < 1000)
}
/// Das letzte Zeichen von beiden ist das Komma. Steht nur eines da, zählt es als Punkt alle drei Stellen, wenn es öfter vorkommt.
fn one_number(text: &str) -> String {
    let (dot, comma) = (text.rfind('.'), text.rfind(','));
    let point = match (dot, comma) {
        (Some(dot), Some(comma)) => Some(dot.max(comma)),
        (Some(at), None) | (None, Some(at)) => {
            let sign = &text[at..at + 1];
            // „1.000“ ist hier tausend, „1,000“ ist eins.
            let thousands = text.matches(sign).count() > 1 || sign == "." && text.len() - at == 4 && at <= 3 && !text.starts_with('0');
            Some(at).filter(|_| !thousands)
        }
        (None, None) => None,
    };
    text.char_indices().filter_map(|(at, c)| if Some(at) == point { Some(',') } else { Some(c).filter(char::is_ascii_digit) }).collect()
}
