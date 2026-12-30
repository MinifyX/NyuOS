// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechnen in der Suche: „12*3,5“ oder „149 € - 19 %“. Prozent zählt wie auf dem Taschenrechner, nach Plus und Minus vom Wert davor.
//!
//! Gerechnet wird mit festen neun Stellen hinter dem Komma, der Kernel benutzt keine Gleitkommazahlen. Was nicht hineinpasst, ist kein Ergebnis.
use alloc::{format, string::String};

const ONE: i128 = 1_000_000_000;
/// So viele Klammern ineinander, danach ist es keine Rechnung mehr. Jede braucht Platz auf dem Stapel.
const DEEP: u32 = 20;

struct Reader<'a> {
    rest: &'a [u8],
    deep: u32,
}
impl Reader<'_> {
    fn eat(&mut self, all: &[u8]) -> Option<u8> {
        let (&first, rest) = self.rest.split_first()?;
        all.contains(&first).then(|| {
            self.rest = rest;
            first
        })
    }
    /// Der ganze Ausdruck bis zur schließenden Klammer
    fn sum(&mut self) -> Option<i128> {
        let mut value = self.product()?.0;
        while let Some(sign) = self.eat(b"+-") {
            let (part, percent) = self.product()?;
            let part = if percent { times(value, part)? } else { part };
            value = if sign == b'+' { value.checked_add(part)? } else { value.checked_sub(part)? };
        }
        Some(value)
    }
    /// `true`: Es war nur eine Zahl mit Prozentzeichen.
    fn product(&mut self) -> Option<(i128, bool)> {
        let (mut value, mut percent) = self.part()?;
        while let Some(sign) = self.eat(b"*/") {
            let part = self.part()?.0;
            value = if sign == b'*' { times(value, part)? } else { value.checked_mul(ONE)?.checked_div(part)? };
            percent = false;
        }
        Some((value, percent))
    }
    fn part(&mut self) -> Option<(i128, bool)> {
        let value = self.value()?;
        Some(if self.eat(b"%").is_some() { (value / 100, true) } else { (value, false) })
    }
    fn value(&mut self) -> Option<i128> {
        let minus = self.eat(b"-").is_some();
        let value = if self.eat(b"(").is_some() {
            self.deep += 1;
            let value = if self.deep <= DEEP { self.sum()? } else { return None };
            self.deep -= 1;
            self.eat(b")")?;
            value
        } else {
            self.number()?
        };
        Some(if minus { -value } else { value })
    }
    fn number(&mut self) -> Option<i128> {
        const DIGITS: &[u8] = b"0123456789";
        let (mut value, mut count) = (0i128, 0);
        while let Some(digit) = self.eat(DIGITS) {
            value = value.checked_mul(10)?.checked_add(i128::from(digit - b'0') * ONE)?;
            count += 1;
        }
        if self.eat(b",").is_some() {
            let mut worth = ONE / 10;
            while let Some(digit) = self.eat(DIGITS) {
                value += i128::from(digit - b'0') * worth;
                worth /= 10;
                count += 1;
            }
        }
        (count > 0).then_some(value)
    }
}
fn times(a: i128, b: i128) -> Option<i128> {
    a.checked_mul(b).map(|value| value / ONE)
}
/// Mit Komma und Punkten zwischen den Tausendern. `euro`: immer zwei Stellen und das Zeichen dahinter
fn text(value: i128, euro: bool) -> String {
    let unit = if euro { ONE / 100 } else { 10 };
    let round = (value.unsigned_abs() + unit as u128 / 2) / unit as u128 * unit as u128;
    let (whole, part) = (round / ONE as u128, round % ONE as u128);
    let digits = format!("{whole}");
    let mut all = String::from(if value < 0 && round > 0 { "-" } else { "" });
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            all.push('.');
        }
        all.push(digit);
    }
    let part = format!("{part:09}");
    let part = if euro { &part[..2] } else { part.trim_end_matches('0') };
    if !part.is_empty() {
        all.push(',');
        all += part;
    }
    if euro { all + " €" } else { all }
}
/// Das Ergebnis, wenn `query` eine Rechnung ist. Eine Zahl allein ist keine, und „12-3-2026“ rechnet niemand, das sucht man.
pub fn result(query: &str) -> Option<String> {
    let mut plain: String = String::new();
    for c in query.chars().filter(|c| !matches!(c, '€' | '=') && !c.is_whitespace()) {
        plain.push(match c {
            '0'..='9' | '+' | '-' | '*' | '/' | '(' | ')' | '%' | ',' => c,
            '×' | 'x' | 'X' | '·' => '*',
            '÷' | ':' => '/',
            '−' | '–' => '-',
            '.' => '.',
            _ => return None,
        });
    }
    // Ein Punkt trennt Tausender, wenn genau drei Ziffern folgen. Sonst steht er für das Komma.
    let bytes = plain.as_bytes();
    let mut clean = String::new();
    for (at, c) in plain.char_indices() {
        if c != '.' {
            clean.push(c);
            continue;
        }
        let digits = bytes[at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits != 3 {
            clean.push(',');
        }
    }
    let sign = |c: char| matches!(c, '+' | '-' | '*' | '/');
    if !clean.trim_start_matches(['-', '(']).contains(sign) || is_date(&clean) {
        return None;
    }
    let mut reader = Reader { rest: clean.as_bytes(), deep: 0 };
    let value = reader.sum()?;
    reader.rest.is_empty().then(|| text(value, query.contains('€')))
}
/// „12-3-2026“, „2026-12-30“ und „12/3/2026“
fn is_date(text: &str) -> bool {
    ['-', '/'].into_iter().any(|sign| {
        let mut parts = text.split(sign);
        let parts = [parts.next(), parts.next(), parts.next(), parts.next()];
        let [Some(first), Some(middle), Some(last), None] = parts else { return false };
        let small = |part: &str| part.parse::<u32>().is_ok_and(|part| (1..=31).contains(&part));
        let year = |part: &str| part.len() == 4 && part.parse::<u32>().is_ok_and(|part| (1900..2200).contains(&part));
        small(middle) && (small(first) && year(last) || year(first) && small(last))
    })
}

#[cfg(feature = "selftest")]
pub fn test() {
    for (query, wanted) in [("12*3,5", Some("42")), ("149 € - 19 %", Some("120,69 €")), ("84 x 1,19", Some("99,96")), ("1/3", Some("0,33333333")), ("2/3", Some("0,66666667")), ("(2+3)*4 =", Some("20")),
        ("1.000*1.000", Some("1.000.000")), ("2.5*2", Some("5")), ("-4+1", Some("-3")), ("50%*80", Some("40")), ("100+10%", Some("110")), ("3*-2", Some("-6")), ("5 € / 3", Some("1,67 €")), ("0-0,000000001", Some("0")),
        ("42", None), ("-42", None), ("1/0", None), ("12-3-2026", None), ("2026-12-30", None), ("12/3/2026", None), ("7-zip", None), ("5+", None), ("(1+2", None), ("1+2)", None), ("", None), ("%", None), ("+", None),
        ("999999999999999999999*999999999999999999999", None), ("99999999999999999999999999999999999999999999+1", None)] {
        assert!(result(query).as_deref() == wanted, "{query}: {:?}", result(query));
    }
    assert!(result(&("(".repeat(5000) + "1+1")).is_none());
}
