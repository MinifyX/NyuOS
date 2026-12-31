// SPDX-License-Identifier: GPL-2.0-or-later
//! Werte, die von Schritt zu Schritt wandern. In Texten stehen sie als `{Name}`.
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Wohin ein Wert eingesetzt wird. Er kommt oft von außen, etwa aus einem Dateinamen, und darf dort nie zum Befehl werden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Into {
    Text,
    /// Teil eines Dateinamens
    Name,
    /// Angaben für ein Programm oder eine Befehlszeile: immer in Anführungszeichen
    Command,
    /// Teil einer Adresse
    Web,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bag(pub Vec<(String, String)>);

impl Bag {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|one| one.0 == name).map(|one| &one.1[..])
    }
    pub fn set(&mut self, name: &str, value: impl ToString) {
        let value = value.to_string();
        match self.0.iter_mut().find(|one| one.0 == name) {
            Some(one) => one.1 = value,
            None => self.0.push((name.into(), value)),
        }
    }
    pub fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.set(name, value);
        self
    }
    pub fn add(&mut self, more: Bag) {
        more.0.into_iter().for_each(|(name, value)| self.set(&name, value));
    }
    pub fn number(&self, name: &str) -> Option<i64> {
        self.get(name)?.trim().parse().ok()
    }
    /// Setzt die Werte in einen Text ein. Fehlt einer, steht sein Name im Fehler.
    pub fn fill(&self, text: &str, to: Into) -> Result<String, String> {
        let (mut out, mut rest) = (String::new(), text);
        while let Some(at) = rest.find('{') {
            let Some(end) = rest[at..].find('}').map(|end| at + end) else { break };
            let name = &rest[at + 1..end];
            out += &rest[..at];
            rest = &rest[end + 1..];
            if name.is_empty() || !name.chars().all(char::is_alphanumeric) {
                out += &format!("{{{name}}}");
                continue;
            }
            let value = self.get(name).ok_or_else(|| format!("Den Wert „{name}“ gibt es an dieser Stelle nicht."))?;
            match to {
                Into::Text => out += &shown(name, value),
                Into::Name => out.extend(shown(name, value).chars().map(|c| if c < ' ' || "\\/:*?\"<>|".contains(c) { '_' } else { c })),
                Into::Command => {
                    let plain: String = value.chars().map(|c| if c < ' ' { ' ' } else { c }).filter(|c| *c != '"').collect();
                    // Ein `\` vor dem Anführungszeichen höbe es auf.
                    let tail = &plain[plain.trim_end_matches('\\').len()..];
                    let has = out.matches('"').count() % 2 == 1;
                    out += &if has { plain } else { format!("\"{plain}{tail}\"") };
                }
                Into::Web => for byte in value.bytes() {
                    if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) { out.push(byte.into()) } else { out += &format!("%{byte:02X}") }
                },
            }
        }
        Ok(out + rest)
    }
}
/// Die Werte, die in einem Text vorkommen
pub fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split('{').skip(1).filter_map(|part| part.split_once('}').map(|parts| parts.0)).filter(|name| !name.is_empty() && name.chars().all(char::is_alphanumeric))
}
/// Größe und Alter stehen in Bytes und Tagen darin, lesen will man sie anders.
pub fn shown(name: &str, value: &str) -> String {
    let Ok(number) = value.parse::<i64>() else { return value.into() };
    match name {
        "Größe" => size(number.max(0) as u64),
        "Alter" => match number {
            0 => "von heute".into(),
            1 => "1 Tag".into(),
            days => format!("{days} Tage"),
        },
        _ => value.into(),
    }
}
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["Byte", "KB", "MB", "GB", "TB"];
    let (mut unit, mut tenths) = (0, bytes.saturating_mul(10));
    while tenths >= 10_240 && unit < 4 {
        tenths /= 1024;
        unit += 1;
    }
    if unit == 0 || tenths >= 1000 || tenths % 10 == 0 { format!("{} {}", tenths / 10, UNITS[unit]) } else { format!("{},{} {}", tenths / 10, tenths % 10, UNITS[unit]) }
}
/// `1 GB`, `2,5 MB`, `30 Tage` oder nur eine Zahl
pub fn read_amount(text: &str) -> Option<i64> {
    let text = text.trim().to_lowercase();
    let end = text.find(|c: char| !c.is_ascii_digit() && !",.".contains(c)).unwrap_or(text.len());
    let (whole, part) = text[..end].split_once([',', '.']).unwrap_or((&text[..end], ""));
    let by: i64 = match text[end..].trim() {
        "" | "b" | "byte" | "bytes" | "tag" | "tage" | "tagen" => 1,
        "kb" => 1 << 10,
        "mb" => 1 << 20,
        "gb" => 1 << 30,
        "tb" => 1 << 40,
        _ => return None,
    };
    let part = part.get(..part.len().min(3))?;
    let small = if part.is_empty() { 0 } else { part.parse::<i64>().ok()?.checked_mul(by)? / 10i64.pow(part.len() as u32) };
    whole.parse::<i64>().ok()?.checked_mul(by)?.checked_add(small)
}
