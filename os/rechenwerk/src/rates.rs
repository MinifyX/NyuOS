// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Referenzkurse der Europäischen Zentralbank, so wie sie dort jeden Tag stehen
use crate::Ratio;
use alloc::{string::String, vec::Vec};

/// Kennung, Name und Zeichen. Nur diese kommen in die Auswahl, in dieser Reihenfolge.
const MONEY: [(&str, &str, &str); 30] = [("USD", "US-Dollar", "$"), ("GBP", "Britisches Pfund", "£"), ("CHF", "Schweizer Franken", "CHF"), ("JPY", "Yen", "¥"), ("PLN", "Zloty", "zł"), ("CZK", "Tschechische Krone", "Kč"),
    ("DKK", "Dänische Krone", "kr"), ("SEK", "Schwedische Krone", "kr"), ("NOK", "Norwegische Krone", "kr"), ("HUF", "Forint", "Ft"), ("RON", "Rumänischer Leu", "lei"), ("BGN", "Lew", "лв"), ("ISK", "Isländische Krone", "kr"),
    ("TRY", "Türkische Lira", "₺"), ("AUD", "Australischer Dollar", "A$"), ("CAD", "Kanadischer Dollar", "C$"), ("NZD", "Neuseeland-Dollar", "NZ$"), ("CNY", "Renminbi", "CN¥"), ("HKD", "Hongkong-Dollar", "HK$"), ("SGD", "Singapur-Dollar", "S$"),
    ("KRW", "Südkoreanischer Won", "₩"), ("INR", "Indische Rupie", "₹"), ("IDR", "Rupiah", "Rp"), ("MYR", "Ringgit", "RM"), ("PHP", "Philippinischer Peso", "₱"), ("THB", "Baht", "฿"), ("BRL", "Real", "R$"), ("MXN", "Mexikanischer Peso", "MX$"),
    ("ZAR", "Rand", "R"), ("ILS", "Schekel", "₪")];

pub struct Money {
    pub name: &'static str,
    pub sign: &'static str,
    /// So viele davon gibt es für einen Euro.
    pub rate: Ratio,
}
pub struct Rates {
    /// „2026-12-30“
    pub day: String,
    /// Der Euro steht vorn.
    pub list: Vec<Money>,
}
/// Liest nur, was hier gebraucht wird, und nur Kurse größer als null.
pub fn read(text: &str) -> Option<Rates> {
    let value = |part: &str, name: &str| {
        let rest = &part[part.find(name)? + name.len()..];
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        rest[1..].split_once(quote).map(|parts| String::from(parts.0)).filter(|value| value.len() < 24)
    };
    let mut found: Vec<(String, Ratio)> = Vec::new();
    let mut day = None;
    for part in text.split("<Cube").skip(1).take(200) {
        let part = part.split('>').next().unwrap_or("");
        day = day.or_else(|| value(part, "time"));
        if let (Some(code), Some(rate)) = (value(part, "currency"), value(part, "rate")) {
            let rate = Some(rate).filter(|rate| rate.bytes().all(|c| c.is_ascii_digit() || c == b'.')).and_then(|rate| Ratio::read(&rate)).filter(|rate| !rate.is_zero());
            found.extend(rate.map(|rate| (code, rate)));
        }
    }
    let day = day.filter(|day| day.len() == 10 && day.bytes().all(|c| c.is_ascii_digit() || c == b'-'))?;
    let mut list = alloc::vec![Money { name: "Euro", sign: "€", rate: Ratio::from(1) }];
    list.extend(MONEY.iter().filter_map(|&(code, name, sign)| Some(Money { name, sign, rate: found.iter().find(|one| one.0 == code)?.1.clone() })));
    (list.len() > 1).then_some(Rates { day, list })
}
