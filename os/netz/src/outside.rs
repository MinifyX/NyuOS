// SPDX-License-Identifier: GPL-2.0-or-later
//! Antwortet das Internet? Gemerkt wird nur, wann von dort zuletzt etwas kam und seit wann eine Antwort aussteht. Eigene Pakete schickt das hier nie.
use crate::{agent::is_home, wire::{self, is_host}};

/// So lange darf eine Antwort dauern, bevor es verdächtig wird.
pub const SLOW: u64 = 6000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outside {
    /// Zuletzt kam etwas von dort
    pub heard: Option<u64>,
    /// Seit dem ging etwas hinaus, worauf eine Antwort gehört, und nichts kam.
    pub waiting: Option<u64>,
}
impl Outside {
    /// Ein Paket von dieser Adresse kam über die Leitung.
    pub fn hear(&mut self, now: u64, from: u128) {
        if is_host(from) && !is_home(from) {
            *self = Outside { heard: Some(now), waiting: None };
        }
    }
    /// Dieses Paket geht dorthin.
    pub fn ask(&mut self, now: u64, to: u128, packet: &[u8]) {
        if self.waiting.is_none() && is_host(to) && !is_home(to) && wants_answer(packet) {
            self.waiting = Some(now);
        }
    }
    /// `None`: Noch ist nichts belegt.
    pub fn answers(&self, now: u64) -> Option<bool> {
        match (self.heard, self.waiting) {
            (_, Some(since)) if now >= since + SLOW => Some(false),
            (Some(_), _) => Some(true),
            _ => None,
        }
    }
}
/// Auf eine bloße Bestätigung antwortet niemand.
fn wants_answer(packet: &[u8]) -> bool {
    let (head, protocol) = match packet.first().map(|first| first >> 4) {
        Some(4) if packet.len() >= 20 => (usize::from(packet[0] & 15) * 4, packet[9]),
        Some(6) if packet.len() >= 40 => (40, packet[6]),
        _ => return false,
    };
    match protocol {
        wire::UDP => true,
        wire::TCP => packet.get(head + 12..head + 14).is_some_and(|part| part[1] & (wire::SYN | wire::FIN) != 0 || packet.len() > head + usize::from(part[0] >> 4) * 4),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::v4;

    fn packet(protocol: u8, rest: &[u8]) -> Vec<u8> {
        let mut packet = vec![0; 20];
        (packet[0], packet[9]) = (0x45, protocol);
        packet.extend(rest);
        packet
    }
    fn segment(flags: u8, data: usize) -> Vec<u8> {
        let mut head = vec![0; 20 + data];
        (head[12], head[13]) = (0x50, flags);
        packet(wire::TCP, &head)
    }
    #[test]
    fn only_the_internet_counts() {
        let (far, near) = (v4(0x0808_0808), v4(0xc0a8_0001));
        let mut outside = Outside::default();
        assert_eq!(outside.answers(0), None);
        // Der Router zu Hause belegt nichts, weder gefragt noch gehört.
        outside.hear(1, near);
        outside.ask(1, near, &packet(wire::UDP, &[0; 8]));
        assert_eq!((outside, outside.answers(99_999)), (Outside::default(), None));
        outside.ask(10, far, &segment(2, 0));
        outside.ask(5000, far, &segment(2, 0)); // Die erste Frage zählt.
        assert_eq!((outside.answers(10 + SLOW - 1), outside.answers(10 + SLOW)), (None, Some(false)));
        outside.hear(7000, far);
        assert_eq!(outside.answers(1_000_000), Some(true));
        // Danach gilt eine frische Frage erst nach einer Weile als unbeantwortet.
        outside.ask(8000, far, &packet(wire::UDP, &[0; 8]));
        assert_eq!((outside.answers(8001), outside.answers(8000 + SLOW)), (Some(true), Some(false)));
    }
    #[test]
    fn acknowledgements_want_nothing() {
        assert!(!wants_answer(&segment(16, 0)) && wants_answer(&segment(16, 1)) && wants_answer(&segment(17, 0)) && wants_answer(&segment(2, 0)));
        assert!(!wants_answer(&[]) && !wants_answer(&[0x45]) && !wants_answer(&packet(wire::TCP, &[0; 5])) && !wants_answer(&packet(1, &[0; 8])));
        let mut six = vec![0; 60];
        (six[0], six[6], six[52], six[53]) = (0x60, wire::TCP, 0x50, 16);
        assert!(!wants_answer(&six));
        six.push(1);
        assert!(wants_answer(&six));
    }
}
