// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufbau der Pakete: Ethernet, ARP (RFC 826), IPv4 (RFC 791), IPv6 (RFC 8200), UDP (RFC 768) und TCP (RFC 9293)
use alloc::vec::Vec;

pub type Mac = [u8; 6];
pub const EVERYONE: Mac = [0xff; 6];
pub const IPV4: u16 = 0x0800;
pub const IPV6: u16 = 0x86dd;
pub const ARP: u16 = 0x0806;
pub const TCP: u8 = 6;
pub const UDP: u8 = 17;
pub const ICMP6: u8 = 58;
/// Größtes IP-Paket
pub const MTU: usize = 1500;
/// So viel muss jede Leitung bei IPv6 können.
pub const LEAST_MTU: usize = 1280;
/// Größter Rahmen samt Ethernet-Kopf
pub const FRAME: usize = MTU + 14;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address {
    /// IPv6 oder IPv4 als `::ffff:a.b.c.d` (RFC 4291, 2.5.5.2). Auf der Leitung gibt es diese Schreibweise nicht.
    pub ip: u128,
    pub port: u16,
}
impl Address {
    pub fn is_v4(&self) -> bool {
        as_v4(self.ip).is_some()
    }
}
/// Vorderer Teil aller IPv4-Adressen, zugleich „jede eigene IPv4-Adresse“
pub const V4: u128 = 0xffff << 32;
/// Dieser Rechner bei IPv6
pub const LOOPBACK: u128 = 1;
pub const fn v4(ip: u32) -> u128 {
    V4 | ip as u128
}
pub fn as_v4(ip: u128) -> Option<u32> {
    (ip >> 32 == V4 >> 32).then_some(ip as u32)
}
/// Keine bestimmte
pub fn is_any(ip: u128) -> bool {
    ip == 0 || ip == V4
}
/// Gilt nur im eigenen Netz.
pub fn is_link(ip: u128) -> bool {
    ip >> 118 == 0xfe80 >> 6
}

pub fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
pub fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
fn mac_at(bytes: &[u8], at: usize) -> Option<Mac> {
    bytes.get(at..at.checked_add(6)?)?.try_into().ok()
}

/// Dieser Rechner selbst
pub fn is_loopback(ip: u128) -> bool {
    as_v4(ip).map_or(ip == LOOPBACK, |ip| ip >> 24 == 127)
}
/// Eigenes Netz statt Internet: private Adressen, solche nur für ein Kabel und alles an mehrere (RFC 1918, 3927, 4193, 4291)
pub fn is_private(ip: u128) -> bool {
    match as_v4(ip) {
        Some(ip) => {
            let [a, b, ..] = ip.to_be_bytes();
            matches!((a, b), (10 | 0, _) | (172, 16..=31) | (192, 168) | (169, 254) | (224..=255, _))
        }
        None => matches!(ip >> 120, 0xfc | 0xfd | 0xff) || ip >> 118 == 0xfe80 >> 6 || ip == 0,
    }
}

/// Eine Adresse, die ein einzelner anderer Rechner haben kann
pub fn is_host(ip: u128) -> bool {
    match as_v4(ip) {
        Some(ip) => !matches!(ip >> 24, 0 | 127 | 224..=255),
        // Ganz vorn liegen nur Sonderfälle, darunter IPv4 in IPv6 verpackt, ganz hinten Gruppen.
        None => ip >> 112 != 0 && ip >> 120 != 0xff,
    }
}

/// Prüfsumme nach RFC 1071 über mehrere Stücke. Nur das letzte darf eine ungerade Länge haben.
pub fn checksum(parts: &[&[u8]]) -> u16 {
    let mut sum = 0u64;
    for pair in parts.iter().flat_map(|part| part.chunks(2)) {
        sum += u64::from(u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]));
    }
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}
/// Die Adressen gehen in die Prüfsummen von TCP und UDP mit ein.
fn pseudo(from: u128, to: u128, protocol: u8, length: usize) -> [u8; 36] {
    let mut head = [0; 36];
    head[35] = protocol;
    head[32..34].copy_from_slice(&(length as u16).to_be_bytes());
    // Die Reihenfolge ist der Summe gleich, und was bei IPv4 fehlt, ist 0.
    match (as_v4(from), as_v4(to)) {
        (Some(from), Some(to)) => {
            head[..4].copy_from_slice(&from.to_be_bytes());
            head[4..8].copy_from_slice(&to.to_be_bytes());
        }
        _ => {
            head[..16].copy_from_slice(&from.to_be_bytes());
            head[16..32].copy_from_slice(&to.to_be_bytes());
        }
    }
    head
}

/// Ziel, Absender, Art, Inhalt
pub fn read_frame(frame: &[u8]) -> Option<(Mac, Mac, u16, &[u8])> {
    Some((mac_at(frame, 0)?, mac_at(frame, 6)?, u16_at(frame, 12)?, frame.get(14..)?))
}
pub fn frame(to: Mac, from: Mac, kind: u16, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(60.max(14 + content.len()));
    out.extend(to);
    out.extend(from);
    out.extend(kind.to_be_bytes());
    out.extend(content);
    // Kürzere Rahmen gibt es auf dem Kabel nicht.
    out.resize(out.len().max(60), 0);
    out
}

pub struct Arp {
    pub asks: bool,
    pub from: (Mac, u32),
    pub to: (Mac, u32),
}
pub fn read_arp(bytes: &[u8]) -> Option<Arp> {
    if bytes.get(..6)? != [0, 1, 8, 0, 6, 4] {
        return None;
    }
    let asks = match u16_at(bytes, 6)? {
        1 => true,
        2 => false,
        _ => return None,
    };
    Some(Arp { asks, from: (mac_at(bytes, 8)?, u32_at(bytes, 14)?), to: (mac_at(bytes, 18)?, u32_at(bytes, 24)?) })
}
pub fn arp(arp: &Arp) -> Vec<u8> {
    let mut out = Vec::with_capacity(28);
    out.extend([0, 1, 8, 0, 6, 4, 0, if arp.asks { 1 } else { 2 }]);
    for (mac, ip) in [arp.from, arp.to] {
        out.extend(mac);
        out.extend(ip.to_be_bytes());
    }
    out
}

pub struct Ip<'a> {
    pub from: u128,
    pub to: u128,
    pub protocol: u8,
    pub content: &'a [u8],
}
/// Beide Arten, je nach Kopf
pub fn read_any(bytes: &[u8]) -> Option<Ip<'_>> {
    match bytes.first()? >> 4 {
        4 => read_ip(bytes),
        _ => read_ip6(bytes).map(|Ip6 { from, to, protocol, content, .. }| Ip { from, to, protocol, content }),
    }
}
pub fn read_ip(bytes: &[u8]) -> Option<Ip<'_>> {
    let first = *bytes.first()?;
    let (head, length) = (usize::from(first & 15) * 4, usize::from(u16_at(bytes, 2)?));
    if first >> 4 != 4 || head < 20 || length < head || length > bytes.len() || checksum(&[&bytes[..head]]) != 0 {
        return None;
    }
    // Teile eines größeren Pakets: noch einer kommt, oder dieses beginnt mittendrin
    if u16_at(bytes, 6)? & 0x3fff != 0 {
        return None;
    }
    Some(Ip { from: v4(u32_at(bytes, 12)?), to: v4(u32_at(bytes, 16)?), protocol: bytes[9], content: &bytes[head..length] })
}
pub fn ip(from: u32, to: u32, protocol: u8, number: u16, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(20 + content.len());
    out.extend([0x45, 0]);
    out.extend((20 + content.len() as u16).to_be_bytes());
    out.extend(number.to_be_bytes());
    out.extend([0, 0, 64, protocol, 0, 0]);
    out.extend(from.to_be_bytes());
    out.extend(to.to_be_bytes());
    let sum = checksum(&[&out]);
    out[10..12].copy_from_slice(&sum.to_be_bytes());
    out.extend(content);
    out
}

pub struct Ip6<'a> {
    pub from: u128,
    pub to: u128,
    pub protocol: u8,
    /// So viele Router dürfte es noch durchlaufen.
    pub hops: u8,
    pub content: &'a [u8],
}
pub fn read_ip6(bytes: &[u8]) -> Option<Ip6<'_>> {
    let head = bytes.get(..40)?;
    let mut content = bytes.get(40..40 + usize::from(u16_at(bytes, 4)?))?;
    let address = |at: usize| Some(u128::from_be_bytes(head.get(at..at + 16)?.try_into().ok()?));
    let (from, to, mut protocol) = (address(8)?, address(24)?, head[6]);
    // Eine IPv4-Adresse hat hier nichts zu suchen, sonst ließe sich ein Absender aus dem anderen Netz vortäuschen.
    if head[0] >> 4 != 6 || as_v4(from).is_some() || as_v4(to).is_some() || from >> 120 == 0xff {
        return None;
    }
    // Vor Fragen an Gruppen steht der Hinweis „auch für Router“. Andere Zusätze und zerteilte Pakete gibt es hier nicht.
    if protocol == 0 {
        let length = 8 + 8 * usize::from(*content.get(1)?);
        let (options, rest) = content.split_at_checked(length)?;
        if length != 8 || options[0] != ICMP6 || options[2..] != ROUTER_ALERT[2..] {
            return None;
        }
        (protocol, content) = (ICMP6, rest);
    }
    Some(Ip6 { from, to, protocol, hops: head[7], content })
}
pub fn ip6(from: u128, to: u128, protocol: u8, hops: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + content.len());
    out.extend([0x60, 0, 0, 0]);
    out.extend((content.len() as u16).to_be_bytes());
    out.extend([protocol, hops]);
    out.extend(from.to_be_bytes());
    out.extend(to.to_be_bytes());
    out.extend(content);
    out
}
const ROUTER_ALERT: [u8; 8] = [ICMP6, 0, 5, 2, 0, 0, 1, 0];
fn icmp6_content(from: u128, to: u128, content: &[u8]) -> Vec<u8> {
    let mut out = content.to_vec();
    let sum = checksum(&[&pseudo(from, to, ICMP6, out.len()), &out]);
    out[2..4].copy_from_slice(&sum.to_be_bytes());
    out
}
/// `content` samt Kopf, darin 0 als Prüfsumme
pub fn icmp6(from: u128, to: u128, hops: u8, content: &[u8]) -> Vec<u8> {
    ip6(from, to, ICMP6, hops, &icmp6_content(from, to, content))
}
/// Anmeldung bei einer Gruppe, mit dem Hinweis für Router
pub fn icmp6_group(from: u128, to: u128, content: &[u8]) -> Vec<u8> {
    let mut out = ROUTER_ALERT.to_vec();
    out.extend(icmp6_content(from, to, content));
    ip6(from, to, 0, 1, &out)
}
/// Stimmt die Prüfsumme?
pub fn is_icmp6(packet: &Ip6) -> bool {
    packet.protocol == ICMP6 && checksum(&[&pseudo(packet.from, packet.to, ICMP6, packet.content.len()), packet.content]) == 0
}

/// Port des Absenders, eigener Port, Inhalt
pub fn read_udp<'a>(packet: &Ip<'a>) -> Option<(u16, u16, &'a [u8])> {
    let bytes = packet.content;
    let length = usize::from(u16_at(bytes, 4)?);
    let whole = bytes.get(..length).filter(|_| length >= 8)?;
    // 0 heißt: ohne Prüfsumme. Bei IPv6 ist das verboten.
    if (u16_at(bytes, 6)? != 0 || as_v4(packet.from).is_none()) && checksum(&[&pseudo(packet.from, packet.to, UDP, length), whole]) != 0 {
        return None;
    }
    Some((u16_at(bytes, 0)?, u16_at(bytes, 2)?, &whole[8..]))
}
pub fn udp(from: Address, to: Address, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + content.len());
    out.extend(from.port.to_be_bytes());
    out.extend(to.port.to_be_bytes());
    out.extend((8 + content.len() as u16).to_be_bytes());
    out.extend([0, 0]);
    out.extend(content);
    let sum = match checksum(&[&pseudo(from.ip, to.ip, UDP, out.len()), &out]) {
        0 => 0xffff,
        sum => sum,
    };
    out[6..8].copy_from_slice(&sum.to_be_bytes());
    out
}

pub const FIN: u8 = 1;
pub const SYN: u8 = 2;
pub const RST: u8 = 4;
pub const PSH: u8 = 8;
pub const ACK: u8 = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segment<D> {
    pub from: u16,
    pub to: u16,
    pub number: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    /// Nur mit `SYN`: größtes Stück, das der Absender nimmt
    pub most: Option<u16>,
    /// Nur mit `SYN`: um so viele Stellen ist sein Fenster später verschoben.
    pub shift: Option<u8>,
    pub data: D,
}
impl<D> Segment<D> {
    pub fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}
pub fn read_tcp<'a>(packet: &Ip<'a>) -> Option<Segment<&'a [u8]>> {
    let bytes = packet.content;
    let head = usize::from(*bytes.get(12)? >> 4) * 4;
    if head < 20 || head > bytes.len() || checksum(&[&pseudo(packet.from, packet.to, TCP, bytes.len()), bytes]) != 0 {
        return None;
    }
    let (mut most, mut shift, mut rest) = (None, None, &bytes[20..head]);
    while let [kind, tail @ ..] = rest {
        rest = match kind {
            0 => break,
            1 => tail,
            _ => {
                let length = usize::from(*tail.first()?);
                let value = rest.get(2..length)?;
                match (kind, value) {
                    (2, &[high, low]) => most = Some(u16::from_be_bytes([high, low])),
                    (3, &[value]) => shift = Some(value.min(14)),
                    _ => {}
                }
                &rest[length..]
            }
        };
    }
    Some(Segment { from: u16_at(bytes, 0)?, to: u16_at(bytes, 2)?, number: u32_at(bytes, 4)?, ack: u32_at(bytes, 8)?,
        flags: bytes[13] & 0x1f, window: u16_at(bytes, 14)?, most, shift, data: &bytes[head..] })
}
pub fn tcp(from: u128, to: u128, segment: &Segment<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::with_capacity(28 + segment.data.len());
    out.extend(segment.from.to_be_bytes());
    out.extend(segment.to.to_be_bytes());
    out.extend(segment.number.to_be_bytes());
    out.extend(segment.ack.to_be_bytes());
    out.extend([0, segment.flags]);
    out.extend(segment.window.to_be_bytes());
    out.extend([0; 4]);
    if let Some(most) = segment.most {
        out.extend([2, 4]);
        out.extend(most.to_be_bytes());
    }
    if let Some(shift) = segment.shift {
        out.extend([1, 3, 3, shift]);
    }
    out[12] = (out.len() as u8 / 4) << 4;
    out.extend(&segment.data);
    let sum = checksum(&[&pseudo(from, to, TCP, out.len()), &out]);
    out[16..18].copy_from_slice(&sum.to_be_bytes());
    out
}
