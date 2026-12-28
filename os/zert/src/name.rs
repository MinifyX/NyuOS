// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen von Rechnern: passt einer zum Zertifikat, und durfte der Aussteller ihn vergeben?
use crate::{der::*, Certificate, Fault};

/// Arten von Namen (RFC 5280, 4.2.1.6)
const DNS: u8 = 0x82;
const DIRECTORY: u8 = 0xa4;
const ADDRESS: u8 = 0x87;

/// Wen wir erreichen wollen
pub enum Host<'a> {
    Name(&'a str),
    Address([u8; 16], usize),
}
impl<'a> Host<'a> {
    pub fn read(text: &'a str) -> Option<Host<'a>> {
        if let Ok(address) = text.trim_start_matches('[').trim_end_matches(']').parse::<core::net::IpAddr>() {
            let mut bytes = [0; 16];
            return Some(match address {
                core::net::IpAddr::V4(address) => {
                    bytes[..4].copy_from_slice(&address.octets());
                    Host::Address(bytes, 4)
                }
                core::net::IpAddr::V6(address) => Host::Address(address.octets(), 16),
            });
        }
        let name = text.strip_suffix('.').unwrap_or(text);
        is_name(name.as_bytes()).then_some(Host::Name(name))
    }
    /// Der Name `area` selbst oder einer darunter
    pub fn is_below(&self, area: &str) -> bool {
        matches!(self, Host::Name(name) if is_within(DNS, name.as_bytes(), area.as_bytes()) == Some(true))
    }
}
pub fn is_host(text: &str) -> bool {
    Host::read(text).is_some()
}
pub fn is_address(text: &str) -> bool {
    matches!(Host::read(text), Some(Host::Address(..)))
}
/// Nur Buchstaben, Ziffern, Bindestrich und Unterstrich. Umlaute müssen schon umgeschrieben sein (`xn--`).
fn is_name(name: &[u8]) -> bool {
    let label = |label: &[u8]| (1..=63).contains(&label.len()) && label.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'));
    name.len() <= 253 && name.split(|&c| c == b'.').all(label) && !name.iter().all(|c| c.is_ascii_digit() || *c == b'.')
}
/// Der Stern steht für genau einen Teil, nur ganz vorn, und dahinter kommen mindestens zwei.
fn fits(pattern: &[u8], host: &[u8]) -> bool {
    let same = |a: &[u8], b: &[u8]| is_name(a) && a.eq_ignore_ascii_case(b);
    match pattern.strip_prefix(b"*.") {
        None => same(pattern, host),
        Some(rest) => rest.contains(&b'.') && host.iter().position(|&c| c == b'.').is_some_and(|dot| same(rest, &host[dot + 1..])),
    }
}
pub fn check(certificate: &Certificate, host: &Host) -> Result<(), Fault> {
    let mut names = Der(certificate.names.ok_or(Fault::Name)?);
    while !names.is_empty() {
        let (kind, name, _) = names.any().ok_or(Fault::Broken)?;
        if match host {
            Host::Name(host) => kind == DNS && fits(name, host.as_bytes()),
            Host::Address(bytes, length) => kind == ADDRESS && *name == bytes[..*length],
        } {
            return Ok(());
        }
    }
    Err(Fault::Name)
}

/// Liegt der Name im Bereich? `None`, wenn wir diese Art nicht vergleichen können.
fn is_within(kind: u8, name: &[u8], area: &[u8]) -> Option<bool> {
    match kind {
        DNS => {
            let name = name.strip_prefix(b"*.").unwrap_or(name);
            let area = area.strip_prefix(b".").unwrap_or(area);
            let Some(start) = name.len().checked_sub(area.len()) else { return Some(false) };
            Some(area.is_empty() || name[start..].eq_ignore_ascii_case(area) && (start == 0 || name[start - 1] == b'.'))
        }
        ADDRESS => {
            let (area, mask) = area.split_at_checked(name.len()).filter(|(_, mask)| mask.len() == name.len())?;
            Some(name.iter().zip(area.iter().zip(mask)).all(|(name, (area, mask))| name & mask == area & mask))
        }
        // Der Inhalt eines Verzeichnisnamens fängt mit dem des Bereichs an.
        DIRECTORY => {
            let mut outer = Der(area);
            outer.take(SEQUENCE).filter(|_| outer.is_empty()).map(|area| name.starts_with(area))
        }
        _ => None,
    }
}
/// Prüft alle Namen gegen die Grenzen eines Ausstellers (RFC 5280, 4.2.1.10).
pub fn is_allowed(certificate: &Certificate, limits: &[u8]) -> Option<bool> {
    let mut limits = Der(limits);
    let (allowed, denied) = (limits.maybe(0xa0)?, limits.maybe(0xa1)?);
    if !limits.is_empty() {
        return None;
    }
    let one = |kind: u8, name: &[u8]| -> Option<bool> {
        let (mut limited, mut inside) = (false, false);
        for (areas, is_denied) in [(allowed, false), (denied, true)] {
            let mut areas = Der(areas.unwrap_or_default());
            while !areas.is_empty() {
                let mut area = areas.inside(SEQUENCE)?;
                let (area_kind, area_name, _) = area.any()?;
                // Mindest- und Höchstabstand kommen nicht vor.
                if !area.is_empty() {
                    return None;
                }
                if area_kind != kind {
                    continue;
                }
                // Eine Adresse der anderen Länge liegt nicht drin.
                let within = if kind == ADDRESS && area_name.len() != 2 * name.len() { false } else { is_within(kind, name, area_name)? };
                // Ein Stern träfe auch einen verbotenen Namen darunter.
                let within = within || is_denied && kind == DNS && name.starts_with(b"*.") && is_within(kind, area_name, &name[2..])?;
                if is_denied && within {
                    return Some(false);
                }
                (limited, inside) = (limited | !is_denied, inside | (within && !is_denied));
            }
        }
        Some(!limited || inside)
    };
    if !certificate.subject.is_empty() && !one(DIRECTORY, certificate.subject)? {
        return Some(false);
    }
    let mut names = Der(certificate.names.unwrap_or_default());
    while !names.is_empty() {
        let (kind, name, _) = names.any()?;
        let name = if kind == DIRECTORY { Der(name).take(SEQUENCE)? } else { name };
        if !one(kind, name)? {
            return Some(false);
        }
    }
    Some(true)
}
