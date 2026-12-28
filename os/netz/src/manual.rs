// SPDX-License-Identifier: GPL-2.0-or-later
//! Selbst eingetragene IPv4-Adressen: für ein Netz, erkannt an seinem Router, oder für alle.
use crate::{wire::Mac, Config};
use alloc::{format, string::String, vec::Vec};

/// Mehr merkt er sich nicht, die älteste fällt weg.
const MOST: usize = 64;
const HEAD: &str = "NyuOS Adressen 1";

/// Was gerade gelten soll
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manual {
    pub config: Config,
    /// Nur in diesem Netz. Meldet sich sein Router nicht mehr, kommt die Adresse wieder von selbst.
    pub here: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `None`: gilt in allen Netzen
    pub router: Option<Mac>,
    pub config: Config,
}

fn write_ip(ip: u32) -> String {
    let [a, b, c, d] = ip.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}
/// Vier Zahlen ohne führende Nullen, sonst läse sie mancher als Oktalzahl.
pub fn read_ip(text: &str) -> Option<u32> {
    let mut ip = 0;
    let mut parts = text.split('.');
    for _ in 0..4 {
        let part = parts.next().filter(|part| (1..=3).contains(&part.len()) && part.bytes().all(|digit| digit.is_ascii_digit()) && (part.len() == 1 || !part.starts_with('0')))?;
        ip = ip << 8 | u32::from(part.parse::<u8>().ok()?);
    }
    parts.next().is_none().then_some(ip)
}
/// Adresse, Maske, Router und zwei Nameserver, mit Leerzeichen dazwischen. 0.0.0.0 heißt: gibt es nicht.
pub fn write_config(config: &Config) -> String {
    [config.ip, config.mask, config.gateway, config.names[0], config.names[1]].map(write_ip).join(" ")
}
/// `None` auch dann, wenn die Werte nicht zusammenpassen
pub fn read_config(text: &str) -> Option<Config> {
    let mut parts = text.split(' ').map(read_ip);
    let mut next = || parts.next().flatten();
    let config = Config { ip: next()?, mask: next()?, gateway: next()?, names: [next()?, next()?] };
    (parts.next().is_none() && config.is_good()).then_some(config)
}

/// Eine Zeile je Eintrag: `alle` oder der Router, dann die Werte
pub fn write(entries: &[Entry]) -> String {
    let mut out = format!("{HEAD}\n");
    for Entry { router, config } in entries {
        match router {
            None => out.push_str("alle"),
            Some(mac) => mac.iter().for_each(|byte| out.push_str(&format!("{byte:02x}"))),
        }
        out.push_str(&format!(" {}\n", write_config(config)));
    }
    out
}
/// Was unverständlich ist, zählt nicht. Dann kommt die Adresse eben von selbst.
pub fn read(text: &str) -> Vec<Entry> {
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return Vec::new();
    }
    lines.filter_map(|line| {
        let (place, config) = line.split_once(' ')?;
        let router = match place {
            "alle" => None,
            _ if place.len() == 12 && place.bytes().all(|digit| digit.is_ascii_hexdigit()) => {
                let number = u64::from_str_radix(place, 16).ok()?.to_be_bytes();
                Some([number[2], number[3], number[4], number[5], number[6], number[7]])
            }
            _ => return None,
        };
        Some(Entry { router, config: read_config(config)? })
    }).take(MOST).collect()
}
/// Was in diesem Netz gilt. Ein eigener Eintrag geht vor.
pub fn find(entries: &[Entry], router: Option<Mac>) -> Option<Manual> {
    let own = router.and_then(|_| entries.iter().find(|entry| entry.router == router));
    own.or_else(|| entries.iter().find(|entry| entry.router.is_none())).map(|entry| Manual { config: entry.config, here: entry.router.is_some() })
}
/// Trägt für das Netz mit diesem Router etwas ein, oder für alle. Mit `None` kommt die Adresse dort wieder von selbst.
pub fn set(entries: &mut Vec<Entry>, router: Option<Mac>, new: Option<Manual>) {
    // Ein Eintrag für alle verdrängt den für dieses Netz, sonst gälte er ausgerechnet hier nicht. Ein Zurück räumt beide weg.
    entries.retain(|entry| entry.router != router && (entry.router.is_some() || new.is_some_and(|new| new.here)));
    if let Some(Manual { config, here }) = new {
        if entries.len() >= MOST {
            entries.remove(0);
        }
        entries.push(Entry { router: router.filter(|_| here), config });
    }
}
