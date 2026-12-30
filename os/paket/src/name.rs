// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie ein Paket heißt: sein Name, die Fassung und der Herausgeber, zusammengesetzt wie bei Windows
use crate::Architecture;
use alloc::{format, string::String, vec::Vec};
use krypto::hash::{Hash, Sha256};
use zert::der::{Der, OID, SEQUENCE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u16; 4]);
impl Version {
    /// Vier Zahlen mit Punkten dazwischen, ohne Nullen davor
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut all = [0; 4];
        for one in &mut all {
            let part = parts.next().filter(|part| part.bytes().all(|byte| byte.is_ascii_digit()) && (*part == "0" || !part.starts_with('0')))?;
            *one = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Version(all))
    }
}
impl core::fmt::Display for Version {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}.{d}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Identity {
    pub name: String,
    pub version: Version,
    /// Wie im Zertifikat, etwa `CN=Firma, O=Firma, C=DE`
    pub publisher: String,
    pub architecture: Architecture,
    /// Für welche Sprache oder Größe ein Teil da ist, meist leer
    pub resource: String,
}
impl Identity {
    /// Aus Namen wird ein Ordner auf der Platte, deshalb geht nur, was auch Windows erlaubt.
    pub(crate) fn is_fine(&self) -> bool {
        let plain = |text: &str| text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.')) && !text.ends_with('.');
        (3..=50).contains(&self.name.len()) && plain(&self.name) && self.resource.len() <= 30 && plain(&self.resource) && (1..=8192).contains(&self.publisher.len())
    }
    /// `Name_1.2.3.4_x64__abcdefghjkmnp`: genau dieses Paket
    pub fn full(&self) -> String {
        format!("{}_{}_{}_{}_{}", self.name, self.version, self.architecture.name(), self.resource, publisher_id(&self.publisher))
    }
    /// `Name_abcdefghjkmnp`: alle Fassungen davon
    pub fn family(&self) -> String {
        format!("{}_{}", self.name, publisher_id(&self.publisher))
    }
}
/// Der Herausgeber in 13 Zeichen: die ersten 64 Bit seiner Prüfsumme, immer fünf Bit ein Zeichen, am Ende eine Null dazu
pub fn publisher_id(publisher: &str) -> String {
    const SIGNS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let bytes: Vec<u8> = publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let sum = <Sha256 as Hash>::of(&[&bytes]);
    let bits = sum[..8].iter().fold(0u128, |all, &byte| all << 8 | u128::from(byte)) << 1;
    (0..13).rev().map(|at| char::from(SIGNS[(bits >> (5 * at) & 31) as usize])).collect()
}

/// Kurznamen in der Schreibweise von Windows und ihre Nummern. `S` ist das Bundesland, `ST` geht auch.
const KEYS: [(&str, &str); 17] = [("CN", "2.5.4.3"), ("O", "2.5.4.10"), ("OU", "2.5.4.11"), ("L", "2.5.4.7"), ("S", "2.5.4.8"), ("ST", "2.5.4.8"), ("C", "2.5.4.6"),
    ("STREET", "2.5.4.9"), ("SERIALNUMBER", "2.5.4.5"), ("SN", "2.5.4.4"), ("T", "2.5.4.12"), ("TITLE", "2.5.4.12"), ("G", "2.5.4.42"), ("I", "2.5.4.43"),
    ("DC", "0.9.2342.19200300.100.1.25"), ("E", "1.2.840.113549.1.9.1"), ("POSTALCODE", "2.5.4.17")];

/// Nummer und Wert
type Part = (String, String);
/// Zerlegt `CN=Firma, O="Firma, Inc."`. Anführungszeichen im Wert stehen doppelt.
fn parts(text: &str) -> Option<Vec<Part>> {
    let (mut all, mut rest) = (Vec::new(), text.trim());
    loop {
        let (key, after) = rest.split_once('=')?;
        let key = key.trim().to_ascii_uppercase();
        let key = match key.strip_prefix("OID.") {
            Some(number) => number.into(),
            None => KEYS.iter().find(|one| one.0 == key).map_or(key, |one| one.1.into()),
        };
        let after = after.trim_start();
        let mut value = String::new();
        rest = if let Some(quoted) = after.strip_prefix('"') {
            let mut at = 0;
            loop {
                let end = at + quoted[at..].find('"')?;
                value.push_str(&quoted[at..end]);
                if !quoted[end + 1..].starts_with('"') {
                    break quoted[end + 1..].trim_start();
                }
                value.push('"');
                at = end + 2;
            }
        } else {
            let end = after.find([',', '+', ';']).unwrap_or(after.len());
            value.push_str(after[..end].trim_end());
            &after[end..]
        };
        all.push((key, value));
        match rest.chars().next() {
            None => return Some(all),
            Some(',' | '+' | ';') => rest = &rest[1..],
            Some(_) => return None,
        }
    }
}
/// Dasselbe aus einem Zertifikat. Dort steht das Größte vorn, im Text das Kleinste.
fn subject(name: &[u8]) -> Option<Vec<Part>> {
    const SET: u8 = 0x31;
    let (mut sets, mut all) = (Der(name), Vec::new());
    while !sets.is_empty() {
        let mut set = sets.inside(SET)?;
        let mut group = Vec::new();
        while !set.is_empty() {
            let mut one = set.inside(SEQUENCE)?;
            let key = number(one.take(OID)?)?;
            let (tag, bytes, _) = one.any()?;
            let value: String = match tag {
                // UTF8String, PrintableString, IA5String
                12 | 19 | 22 => core::str::from_utf8(bytes).ok()?.into(),
                // TeletexString, so wie ihn alle verwenden
                20 => bytes.iter().map(|&byte| char::from(byte)).collect(),
                // BMPString
                30 if bytes.len() % 2 == 0 => char::decode_utf16(bytes.as_chunks().0.iter().map(|&two| u16::from_be_bytes(two))).collect::<Result<_, _>>().ok()?,
                _ => return None,
            };
            group.push((key, value));
        }
        all.push(group);
    }
    Some(all.into_iter().rev().flatten().collect())
}
/// `2.5.4.3`
fn number(oid: &[u8]) -> Option<String> {
    let (mut text, mut value) = (String::new(), 0u64);
    for &byte in oid {
        value = value.checked_mul(128)? | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            text += &if text.is_empty() {
                let first = (value / 40).min(2);
                format!("{first}.{}", value - 40 * first)
            } else {
                format!(".{value}")
            };
            value = 0;
        }
    }
    (oid.last()? & 0x80 == 0).then_some(text)
}
/// Meint der Text im Manifest den Besitzer dieses Zertifikats?
pub fn is_same(publisher: &str, name: &[u8]) -> bool {
    parts(publisher).is_some_and(|parts| Some(parts) == subject(name))
}

#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn versions() {
        assert_eq!(Version::read("1.2.3.65535"), Some(Version([1, 2, 3, 65535])));
        for bad in ["", "1.2.3", "1.2.3.4.5", "1.2.3.65536", "01.2.3.4", "1.2.3.", "+1.2.3.4", "1.2.3.-4", "a.b.c.d"] {
            assert_eq!(Version::read(bad), None, "{bad}");
        }
        assert!(Version([1, 10, 0, 0]) > Version([1, 9, 9, 9]));
    }
    /// Diese Kennungen stehen in den Namen von Paketen, die auf jedem Windows liegen.
    #[test]
    fn known_publishers() {
        assert_eq!(publisher_id("CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"), "8wekyb3d8bbwe");
        assert_eq!(publisher_id("CN=Microsoft Windows, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"), "cw5n1h2txyewy");
    }
    #[test]
    fn publishers() {
        let one = |key: &str, value: &str| (String::from(key), String::from(value));
        assert_eq!(parts(r#"CN=A B, O="B, ""C"" + D" , C=DE"#), Some(vec![one("2.5.4.3", "A B"), one("2.5.4.10", "B, \"C\" + D"), one("2.5.4.6", "DE")]));
        assert_eq!(parts("OID.2.5.4.15=Private, ST=Bayern"), Some(vec![one("2.5.4.15", "Private"), one("2.5.4.8", "Bayern")]));
        for bad in ["", "CN", "CN=\"offen", "CN=\"a\"b, C=DE", "CN=a,"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
        assert_eq!(number(&[0x55, 4, 3]).as_deref(), Some("2.5.4.3"));
        assert_eq!(number(&[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 1]).as_deref(), Some("1.2.840.113549.1.9.1"));
        assert_eq!(number(&[0x55, 0x84]), None);
    }
}
