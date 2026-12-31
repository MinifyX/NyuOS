// SPDX-License-Identifier: GPL-2.0-or-later
//! Einheiten umrechnen, mit den genauen Festlegungen: Ein Zoll ist 2,54 cm, ein Pfund 0,45359237 kg.
use crate::{show::{number, pasted}, Ratio, Trouble};
use alloc::{string::String, vec::Vec};

pub struct Unit {
    pub name: &'static str,
    pub sign: &'static str,
    /// So viel ist eines davon in der ersten Einheit der Gruppe.
    size: &'static str,
    /// Wo null liegt, nur bei Temperaturen
    zero: &'static str,
}
const fn unit(name: &'static str, sign: &'static str, size: &'static str) -> Unit {
    Unit { name, sign, size, zero: "0" }
}
pub struct Kind {
    pub name: &'static str,
    pub units: &'static [Unit],
}
/// In dieser Reihenfolge stehen sie da. Währungen kommen von `rates`.
pub const KINDS: [Kind; 9] = [
    Kind { name: "Länge", units: &[unit("Meter", "m", "1"), unit("Zentimeter", "cm", "0.01"), unit("Millimeter", "mm", "0.001"), unit("Kilometer", "km", "1000"), unit("Zoll", "in", "0.0254"), unit("Fuß", "ft", "0.3048"),
        unit("Yard", "yd", "0.9144"), unit("Meile", "mi", "1609.344"), unit("Seemeile", "sm", "1852")] },
    Kind { name: "Gewicht", units: &[unit("Kilogramm", "kg", "1"), unit("Gramm", "g", "0.001"), unit("Milligramm", "mg", "0.000001"), unit("Tonne", "t", "1000"), unit("Pfund (lb)", "lb", "0.45359237"), unit("Unze", "oz", "0.028349523125"),
        unit("Stone", "st", "6.35029318")] },
    Kind { name: "Fläche", units: &[unit("Quadratmeter", "m²", "1"), unit("Quadratzentimeter", "cm²", "0.0001"), unit("Hektar", "ha", "10000"), unit("Quadratkilometer", "km²", "1000000"), unit("Quadratzoll", "in²", "0.00064516"),
        unit("Quadratfuß", "ft²", "0.09290304"), unit("Acre", "ac", "4046.8564224"), unit("Quadratmeile", "mi²", "2589988.110336")] },
    Kind { name: "Volumen", units: &[unit("Liter", "l", "1"), unit("Milliliter", "ml", "0.001"), unit("Kubikmeter", "m³", "1000"), unit("Gallone (USA)", "gal", "3.785411784"), unit("Pint (USA)", "pt", "0.473176473"),
        unit("Tasse (USA)", "cup", "0.2365882365"), unit("Flüssigunze (USA)", "fl oz", "0.0295735295625"), unit("Pint (GB)", "pt", "0.56826125")] },
    // Knoten und Meter pro Sekunde sind in km/h glatt.
    Kind { name: "Tempo", units: &[unit("Kilometer pro Stunde", "km/h", "1"), unit("Meilen pro Stunde", "mph", "1.609344"), unit("Meter pro Sekunde", "m/s", "3.6"), unit("Knoten", "kn", "1.852")] },
    Kind { name: "Temperatur", units: &[unit("Celsius", "°C", "1"), Unit { name: "Fahrenheit", sign: "°F", size: "5/9", zero: "32" }, Unit { name: "Kelvin", sign: "K", size: "1", zero: "273.15" }] },
    Kind { name: "Daten", units: &[unit("Megabyte", "MB", "1000000"), unit("Kilobyte", "KB", "1000"), unit("Gigabyte", "GB", "1000000000"), unit("Terabyte", "TB", "1000000000000"), unit("Kibibyte", "KiB", "1024"), unit("Mebibyte", "MiB", "1048576"),
        unit("Gibibyte", "GiB", "1073741824"), unit("Tebibyte", "TiB", "1099511627776"), unit("Byte", "B", "1"), unit("Megabit", "Mbit", "125000")] },
    Kind { name: "Zeit", units: &[unit("Minuten", "min", "60"), unit("Sekunden", "s", "1"), unit("Millisekunden", "ms", "0.001"), unit("Stunden", "h", "3600"), unit("Tage", "Tage", "86400"), unit("Wochen", "Wochen", "604800")] },
    Kind { name: "Energie", units: &[unit("Kilowattstunde", "kWh", "3600"), unit("Kilojoule", "kJ", "1"), unit("Kilokalorie", "kcal", "4.184"), unit("Wattstunde", "Wh", "3.6")] },
];
fn read(text: &str) -> Result<Ratio, Trouble> {
    let (over, under) = text.split_once('/').unwrap_or((text, "1"));
    let one = |text| Ratio::read(text).ok_or(Trouble::Unclear);
    one(over)?.div(&one(under)?)
}
pub fn convert(value: &Ratio, from: &Unit, to: &Unit) -> Result<Ratio, Trouble> {
    value.sub(&read(from.zero)?)?.mul(&read(from.size)?)?.div(&read(to.size)?)?.add(&read(to.zero)?)
}

/// Wie man es sonst noch schreibt, und das Zeichen dazu
const OTHERS: [(&str, &str); 19] = [("fuss", "ft"), ("feet", "ft"), ("inch", "in"), ("\"", "in"), ("lbs", "lb"), ("kilo", "kg"), ("qm", "m²"), ("m2", "m²"), ("qkm", "km²"), ("km2", "km²"), ("m3", "m³"), ("kmh", "km/h"),
    ("kt", "kn"), ("c", "°C"), ("f", "°F"), ("std", "h"), ("sek", "s"), ("fl. oz", "fl oz"), ("mbyte", "MB")];
/// `text` ist klein geschrieben, `typed` so, wie es dasteht: „MB“ und „Mbit“ gehen auch klein, erst zählt aber das genaue Zeichen.
fn find(kind: &'static Kind, typed: &str) -> Option<&'static Unit> {
    let lower = typed.to_lowercase();
    let lower = lower.strip_prefix("grad ").or(lower.strip_prefix('°')).unwrap_or(&lower).trim();
    let sign = OTHERS.iter().find(|other| other.0 == lower).map_or(typed, |other| other.1);
    // Mehrzahl und Einzahl: „Meilen“, „Tag“, „Yards“
    let stem = |name: &str| String::from(name.trim_end_matches(['e', 'n', 's']));
    let long = lower.chars().count() >= 3;
    let units = kind.units.iter();
    units.clone().find(|unit| unit.sign == sign).or_else(|| units.clone().find(|unit| unit.sign.to_lowercase() == lower)).or_else(|| units.clone().find(|unit| {
        let name = unit.name.to_lowercase();
        long && stem(name.split(" (").next().unwrap_or("")) == stem(lower)
    }))
}
/// „5 km in Meilen“ oder „20 °C = °F“. `None`: So eine Frage ist es nicht.
pub fn asked(text: &str) -> Option<String> {
    let text = text.trim();
    let end = text.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.' | '-' | '−' | '–'))?;
    let (amount, rest) = text.split_at(end);
    // Mehr Stellen braucht niemand, und die Suche rechnet bei jedem Buchstaben.
    if !amount.contains(|c: char| c.is_ascii_digit()) || amount.len() > 24 || rest.len() > 60 {
        return None;
    }
    let amount = Ratio::read(&pasted(amount)?.replace(',', "."))?;
    let words: Vec<&str> = rest.split_whitespace().collect();
    // „in“ ist auch das Zeichen für Zoll, deshalb zählt jede Stelle, an der es passt.
    (1..words.len().saturating_sub(1)).filter(|&at| matches!(words[at].to_lowercase().as_str(), "in" | "nach" | "zu" | "=" | "to")).find_map(|at| {
        let [from, to] = [&words[..at], &words[at + 1..]].map(|words| words.join(" "));
        KINDS.iter().find_map(|kind| {
            let (from, to) = (find(kind, &from)?, find(kind, &to)?);
            Some(number(&convert(&amount, from, to).ok()?, 7) + " " + to.sign)
        })
    })
}
