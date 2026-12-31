// SPDX-License-Identifier: GPL-2.0-or-later
//! Zahlen so, wie eine Zelle in Excel sie zeigt. Ergebnisse stehen schon in der Datei, hier geht es nur um ihr Aussehen.
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Die Formate, die nur eine Nummer haben
pub fn built_in(number: u32) -> &'static str {
    match number {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 | 6 => "#,##0 €",
        7 | 8 | 44 => "#,##0.00 €",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        14 => "dd.mm.yyyy",
        15 => "d. mmm yy",
        16 => "d. mmm",
        17 => "mmm yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "hh:mm",
        21 => "hh:mm:ss",
        22 => "dd.mm.yyyy hh:mm",
        37 | 38 => "#,##0",
        39 | 40 | 43 => "#,##0.00",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}
#[derive(PartialEq, Debug)]
enum Part {
    Text(String),
    /// Ein Buchstabe einer Zeit und wie oft
    Time(char, usize),
    /// Vergangene Stunden, Minuten oder Sekunden im Ganzen
    Whole(char, usize),
    Half,
    Digits(String),
    Percent,
    Text2,
}
fn parts(code: &str) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    let mut letters = code.chars().peekable();
    let text = |out: &mut Vec<Part>, new: &str| match out.last_mut() {
        Some(Part::Text(old)) => *old += new,
        _ => out.push(Part::Text(new.into())),
    };
    while let Some(c) = letters.next() {
        match c {
            '"' => {
                let inner: String = letters.by_ref().take_while(|&c| c != '"').collect();
                text(&mut out, &inner);
            }
            '\\' => if let Some(c) = letters.next() {
                text(&mut out, c.encode_utf8(&mut [0; 4]));
            },
            // Platz so breit wie das nächste Zeichen, oder bis zum Rand gefüllt
            '_' => if letters.next().is_some() {
                text(&mut out, " ");
            },
            '*' => _ = letters.next(),
            '[' => {
                let inner: String = letters.by_ref().take_while(|&c| c != ']').collect();
                let first = inner.chars().next().unwrap_or(' ').to_ascii_lowercase();
                if let Some(money) = inner.strip_prefix('$') {
                    text(&mut out, money.split('-').next().unwrap_or(""));
                } else if matches!(first, 'h' | 'm' | 's') && inner.chars().all(|c| c.to_ascii_lowercase() == first) {
                    out.push(Part::Whole(first, inner.len()));
                }
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let small = c.to_ascii_lowercase();
                let mut count = 1;
                while letters.next_if(|c| c.to_ascii_lowercase() == small).is_some() {
                    count += 1;
                }
                out.push(Part::Time(small, count));
            }
            'A' | 'a' if ["M/PM", "m/pm", "/P", "/p"].iter().any(|rest| letters.clone().collect::<String>().starts_with(rest)) => {
                let long = letters.peek().is_some_and(|&c| c != '/');
                (0..if long { 4 } else { 2 }).for_each(|_| _ = letters.next());
                out.push(Part::Half);
            }
            '0' | '#' | '?' | '.' | ',' | 'E' | 'e' | '+' | '-' | '/' if matches!(c, '0' | '#' | '?' | '.' | ',') || matches!(c, 'E' | 'e' | '/') && matches!(out.last(), Some(Part::Digits(_))) => {
                let mut inner = String::from(c);
                while let Some(c) = letters.next_if(|&next| matches!(next, '0' | '#' | '?' | '.' | ',' | 'E' | 'e' | '/') || matches!(next, '+' | '-') && inner.ends_with(['E', 'e'])) {
                    inner.push(c);
                }
                // Bei `# ?/?` gehört auch das Ganze vor der Lücke zum Bruch.
                if inner.contains('/') && matches!(&out[..], [.., Part::Digits(_), Part::Text(gap)] if gap.trim().is_empty()) {
                    out.pop();
                }
                match out.last_mut() {
                    Some(Part::Digits(old)) => *old += &inner,
                    _ => out.push(Part::Digits(inner)),
                }
            }
            '%' => out.push(Part::Percent),
            '@' => out.push(Part::Text2),
            _ => text(&mut out, c.encode_utf8(&mut [0; 4])),
        }
    }
    out
}
/// Ganze Zahl mit einem Punkt nach je drei Stellen
fn grouped(digits: &str) -> String {
    let mut out = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}
/// Auf so viele Stellen gerundet: vor und nach dem Komma. `value` ist nicht negativ.
fn rounded(value: f64, digits: usize) -> (String, String) {
    let text = format!("{value:.*}", digits.min(15));
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    (whole.into(), rest.into())
}
/// So kurz wie möglich, höchstens elf Zeichen wie in Excel
pub fn general(value: f64) -> String {
    let positive = if value < 0.0 { -value } else { value };
    if positive != 0.0 && !(1e-5..1e11).contains(&positive) {
        return format!("{value:.5E}").replace('.', ",").replace('E', "E+").replace("E+-", "E-");
    }
    let whole = rounded(positive, 0).0.len();
    let (first, rest) = rounded(positive, 10usize.saturating_sub(whole).min(9));
    let rest = rest.trim_end_matches('0');
    let minus = if value < 0.0 && (first != "0" || !rest.is_empty()) { "-" } else { "" };
    if rest.is_empty() { format!("{minus}{first}") } else { format!("{minus}{first},{rest}") }
}
fn digits(value: f64, code: &str) -> String {
    if let Some((base, power)) = code.split_once(['E', 'e']) {
        let mut exponent = 0;
        let mut value = value;
        while value >= 10.0 && exponent < 400 {
            (value, exponent) = (value / 10.0, exponent + 1);
        }
        while value != 0.0 && value < 1.0 && exponent > -400 {
            (value, exponent) = (value * 10.0, exponent - 1);
        }
        let least = power.chars().filter(|&c| c == '0').count();
        let sign = if exponent < 0 { "-" } else if power.starts_with('+') { "+" } else { "" };
        return format!("{}E{sign}{:0least$}", digits(value, base), i32::abs(exponent));
    }
    if let Some((before, below)) = code.split_once('/') {
        return fraction(value, before.contains('#') || before.contains('0'), below);
    }
    let (whole, rest) = code.split_once('.').unwrap_or((code, ""));
    // Kommas am Ende teilen durch tausend.
    let thousands = whole.len() - whole.trim_end_matches(',').len();
    let value = (0..thousands.min(6)).fold(value, |value, _| value / 1000.0);
    let whole = whole.trim_end_matches(',');
    let count = |text: &str, c: &[char]| text.chars().filter(|one| c.contains(one)).count();
    let (first, mut second) = rounded(value, count(rest, &['0', '#', '?']));
    let needed = count(rest, &['0', '?']);
    while second.len() > needed && second.ends_with('0') {
        second.pop();
    }
    let least = count(whole, &['0']);
    let first = if first == "0" && least == 0 { String::new() } else { format!("{first:0>least$}") };
    let first = if whole.contains(',') { grouped(&first) } else { first };
    if second.is_empty() { first } else { format!("{first},{second}") }
}
/// Der nächste Bruch, dessen Nenner so viele Stellen hat
fn fraction(value: f64, apart: bool, below: &str) -> String {
    let most = if below.len() > 1 { 99 } else { 9 };
    let whole = value as u64;
    let rest = value - whole as f64;
    let far = |top: u64, under: u64| { let by = rest - top as f64 / under as f64; if by < 0.0 { -by } else { by } };
    let best = (1..=most).map(|under| ((rest * under as f64 + 0.5) as u64, under)).min_by(|a, b| far(a.0, a.1).total_cmp(&far(b.0, b.1))).unwrap_or((0, 1));
    match best {
        (0, _) => whole.to_string(),
        (top, under) if top == under => (whole + 1).to_string(),
        (top, under) if apart && whole > 0 => format!("{whole} {top}/{under}"),
        (top, under) => format!("{}/{under}", whole * under + top),
    }
}
/// Jahr, Monat, Tag und Wochentag (0 Montag) nach der Zählung von Excel. Tag 60 ist der 29.2.1900, den es nie gab.
fn day(number: i64, from_1904: bool) -> (i64, i64, i64, usize) {
    if number == 60 && !from_1904 {
        return (1900, 2, 29, 2);
    }
    let days = number + if from_1904 { 1462 } else if number < 60 { 1 } else { 0 };
    // Tage seit dem 1.3.0000, nach Howard Hinnants Verfahren
    let from = days - 25_569 + 719_468;
    let era = from.div_euclid(146_097);
    let inside = from.rem_euclid(146_097);
    let year = (inside - inside / 1460 + inside / 36_524 - inside / 146_096) / 365;
    let in_year = inside - (365 * year + year / 4 - year / 100);
    let month = (5 * in_year + 2) / 153;
    let (day, month) = (in_year - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    (year + era * 400 + i64::from(month <= 2), month, day, (from - 5).rem_euclid(7) as usize)
}
const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const DAYS: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];

fn time(value: f64, parts: &[Part], from_1904: bool) -> String {
    // Zehntel zählen nur, wenn das Format sie zeigt. Sonst rundet Excel auf ganze Sekunden.
    let tenths = parts.iter().filter_map(|part| if let Part::Digits(code) = part { code.strip_prefix('.') } else { None }).map(str::len).next().unwrap_or(0).min(3);
    let unit = [1, 10, 100, 1000][tenths];
    let all = (value * 86_400.0 * unit as f64 + 0.5) as i64;
    let (seconds, part) = (all / unit, all % unit);
    let (year, month, day_, weekday) = day(seconds / 86_400, from_1904);
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    let half = parts.contains(&Part::Half);
    let mut out = String::new();
    for (at, one) in parts.iter().enumerate() {
        let two = |number: i64, count: usize| if count > 1 { format!("{number:02}") } else { number.to_string() };
        out += &match one {
            Part::Text(text) => text.clone(),
            Part::Whole('h', count) => format!("{:0count$}", seconds / 3600),
            Part::Whole('m', count) => format!("{:0count$}", seconds / 60),
            Part::Whole(_, count) => format!("{seconds:0count$}"),
            Part::Time('y', count) => if *count > 2 { format!("{year:04}") } else { format!("{:02}", year % 100) },
            Part::Time('d', count) => match count {
                1 | 2 => two(day_, *count),
                3 => DAYS[weekday][..2].into(),
                _ => DAYS[weekday].into(),
            },
            Part::Time('h', count) => two(if half { (hour + 11) % 12 + 1 } else { hour }, *count),
            Part::Time('s', count) => two(second, *count),
            Part::Time(_, count) => {
                // Ein m neben Stunden oder Sekunden sind Minuten, sonst Monate.
                let near = |part: &&Part| matches!(part, Part::Time(..) | Part::Whole(..));
                let before = parts[..at].iter().rev().find(near);
                let after = parts[at + 1..].iter().find(near);
                if matches!(before, Some(Part::Time('h', _) | Part::Whole('h', _))) || matches!(after, Some(Part::Time('s', _))) {
                    two(minute, *count)
                } else {
                    let name = MONTHS[(month - 1).clamp(0, 11) as usize];
                    match count {
                        1 | 2 => two(month, *count),
                        3 => name.chars().take(3).collect(),
                        _ => name.into(),
                    }
                }
            }
            Part::Half => if hour < 12 { "AM" } else { "PM" }.into(),
            Part::Digits(code) if code.starts_with('.') && tenths > 0 => format!(",{part:0tenths$}"),
            Part::Digits(code) => code.clone(),
            Part::Percent => "%".into(),
            Part::Text2 => String::new(),
        };
    }
    out
}
pub fn show(value: f64, code: &str, from_1904: bool) -> String {
    if !value.is_finite() {
        return "#ZAHL!".into();
    }
    // Bis zu vier Teile: über null, unter null, null und Text. Strichpunkte in Anführungszeichen trennen nicht.
    let mut quoted = false;
    let sections: Vec<&str> = code.split(|c| { quoted ^= c == '"'; c == ';' && !quoted }).collect();
    let (code, own) = match sections[..] {
        [_, below, ..] if value < 0.0 => (below, true),
        [_, _, zero, ..] if value == 0.0 => (zero, false),
        _ => (sections[0], false),
    };
    let positive = if value < 0.0 { -value } else { value };
    if code.is_empty() {
        return String::new();
    }
    if code.trim().eq_ignore_ascii_case("general") || code.trim().eq_ignore_ascii_case("standard") || code == "@" {
        return general(if own { positive } else { value });
    }
    let parts = parts(code);
    if parts.iter().any(|part| matches!(part, Part::Time(..) | Part::Whole(..) | Part::Half)) {
        return if value < 0.0 || value > 2_958_466.0 { general(value) } else { time(value, &parts, from_1904) };
    }
    let percent = parts.iter().filter(|part| **part == Part::Percent).count();
    let scaled = (0..percent.min(3)).fold(positive, |value, _| value * 100.0);
    let mut out = String::new();
    let mut shown = false;
    for part in &parts {
        match part {
            Part::Text(text) => out += text,
            Part::Percent => out.push('%'),
            Part::Digits(code) if !shown => {
                out += &digits(scaled, code);
                shown = true;
            }
            Part::Text2 => out += &general(positive),
            _ => {}
        }
    }
    // Was auf null rundet, hat kein Minus.
    if value < 0.0 && !own && out.chars().any(|c| ('1'..='9').contains(&c)) {
        out.insert(0, '-');
    }
    out.trim().into()
}
