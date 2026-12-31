// SPDX-License-Identifier: GPL-2.0-or-later
//! Ogg nach RFC 3533: Seiten, in denen Pakete liegen. Eine Seite nennt, bis zu welcher Stelle im Ton sie reicht, damit lässt sich springen.
use crate::{Pair, Reading, Source};
use alloc::{boxed::Box, vec::Vec};

struct Page<'a> {
    /// Das erste Paket darin fing schon früher an.
    late: bool,
    /// Bis hierhin reicht der Ton, `None`: Kein Paket ist hier zu Ende.
    until: Option<u64>,
    serial: u32,
    sizes: &'a [u8],
    body: &'a [u8],
    long: usize,
}
fn page(data: &[u8], at: usize) -> Option<Page<'_>> {
    let head = data.get(at..at.checked_add(27)?)?;
    if !head.starts_with(b"OggS\0") {
        return None;
    }
    let sizes = data.get(at + 27..at + 27 + usize::from(head[26]))?;
    let long = sizes.iter().map(|&size| usize::from(size)).sum::<usize>();
    let from = at + 27 + sizes.len();
    let until = u64::from_le_bytes(head[6..14].try_into().ok()?);
    Some(Page { late: head[5] & 1 != 0, until: (until >> 63 == 0).then_some(until), serial: u32::from_le_bytes(head[14..18].try_into().ok()?), sizes, body: data.get(from..from + long)?, long: 27 + sizes.len() + long })
}
/// Die Pakete des ersten Tons in der Datei
pub(crate) struct Packets<'a> {
    data: &'a [u8],
    serial: u32,
    at: usize,
    /// Fertige Pakete der letzten Seite, das nächste hinten
    ready: Vec<Vec<u8>>,
    open: Vec<u8>,
    /// Nach einem Sprung fehlt der Anfang des ersten Pakets.
    torn: bool,
}
impl<'a> Packets<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Packets { data, serial: page(data, 0).map_or(0, |page| page.serial), at: 0, ready: Vec::new(), open: Vec::new(), torn: false }
    }
    /// Alle Pakete, die auf der nächsten Seite enden, und bis wohin sie reicht
    fn page(&mut self) -> Option<(Vec<Vec<u8>>, Option<u64>)> {
        loop {
            let Some(page) = page(self.data, self.at) else {
                // Ein Stück fehlt: weiter bei der nächsten heilen Seite
                self.at = (self.at + 1..self.data.len()).find(|&at| self.data[at] == b'O' && page(self.data, at).is_some())?;
                self.torn = true;
                self.open.clear();
                continue;
            };
            self.at += page.long;
            if page.serial != self.serial {
                continue;
            }
            if !page.late {
                self.torn = false;
                self.open.clear();
            }
            let (mut all, mut from) = (Vec::new(), 0);
            for &size in page.sizes {
                self.open.extend(&page.body[from..from + usize::from(size)]);
                from += usize::from(size);
                if size < 255 {
                    let own = core::mem::take(&mut self.open);
                    if !core::mem::take(&mut self.torn) {
                        all.push(own);
                    }
                }
            }
            return Some((all, page.until));
        }
    }
}
impl Iterator for Packets<'_> {
    type Item = Vec<u8>;
    fn next(&mut self) -> Option<Vec<u8>> {
        while self.ready.is_empty() {
            self.ready = self.page()?.0;
            self.ready.reverse();
        }
        self.ready.pop()
    }
}
pub(crate) trait Codec {
    /// Hängt an, was in dem Paket steckt. Ein kaputtes Paket wird zu Stille.
    fn packet(&mut self, data: &[u8], out: &mut Vec<Pair>);
    /// Vergisst alles Frühere.
    fn forget(&mut self);
}
struct Ogg<'a, C> {
    packets: Packets<'a>,
    codec: C,
    about: Reading,
    /// Erste Seite mit Ton
    first: usize,
    /// Stelle des allerersten Paares und die des ersten, das zum Ton gehört
    begin: u64,
    front: u64,
    /// Stelle des nächsten Paares, nach einem Sprung erst am Ende der Seite bekannt
    now: Option<u64>,
    skip: u64,
}
impl<'a, C: Codec> Ogg<'a, C> {
    fn new(packets: Packets<'a>, codec: C, rate: u32, channels: usize, front: u64) -> Option<Self> {
        let from = packets.data.len();
        let last = (0..from).rev().filter(|&at| packets.data[at] == b'O').find_map(|at| page(packets.data, at).filter(|page| page.serial == packets.serial)?.until)?;
        let mut own = Ogg { first: packets.at, packets, codec, about: Reading { rate, channels, length: 0 }, begin: 0, front, now: Some(0), skip: front };
        // Ein Mitschnitt fängt nicht bei null an.
        let (all, until) = own.packets.page()?;
        let mut out = Vec::new();
        all.iter().for_each(|packet| own.codec.packet(packet, &mut out));
        own.begin = Some(until.unwrap_or(0).saturating_sub(out.len() as u64)).filter(|&begin| begin > u64::from(rate) / 10).unwrap_or(0);
        own.front += own.begin;
        own.about.length = last.checked_sub(own.front)?;
        own.seek(0);
        Some(own)
    }
}
impl<C: Codec> Source for Ogg<'_, C> {
    fn about(&self) -> Reading {
        self.about
    }
    fn more(&mut self, out: &mut Vec<Pair>) -> bool {
        let end = self.front + self.about.length;
        while self.now.is_none_or(|now| now < end) {
            let Some((all, until)) = self.packets.page() else { return false };
            let from = out.len();
            all.iter().for_each(|packet| self.codec.packet(packet, out));
            let count = (out.len() - from) as u64;
            let now = match (self.now, until) {
                (Some(now), _) => now,
                (None, Some(until)) => until.saturating_sub(count),
                (None, None) => {
                    out.truncate(from);
                    continue;
                }
            };
            self.now = Some(now + count);
            out.truncate(from + count.min(end.saturating_sub(now)) as usize);
            let early = self.skip.saturating_sub(now).min((out.len() - from) as u64) as usize;
            out.drain(from..from + early);
            if out.len() > from {
                return true;
            }
        }
        false
    }
    fn seek(&mut self, to: u64) {
        self.skip = self.front + to.min(self.about.length);
        self.codec.forget();
        self.packets.open.clear();
        (self.packets.at, self.packets.torn, self.now) = (self.first, false, Some(self.begin));
        // Eine halbe Sekunde früher anfangen: Bis der Ton stimmt, braucht es ein paar Pakete, bei Sprache am längsten.
        let goal = self.skip.saturating_sub(24000);
        let (mut low, mut high) = (self.first, self.packets.data.len());
        let mut found = None;
        while high.saturating_sub(low) > 8192 {
            let middle = low + (high - low) / 2;
            let next = (middle..high).filter(|&at| self.packets.data[at] == b'O').find_map(|at| page(self.packets.data, at).filter(|page| page.serial == self.packets.serial && page.until.is_some()).map(|page| (at, page)));
            match next {
                Some((at, page)) if page.until.is_some_and(|until| until < goal) => {
                    low = at + page.long;
                    found = Some(low);
                }
                _ => high = middle,
            }
        }
        if let Some(at) = found {
            (self.packets.at, self.packets.torn, self.now) = (at, true, None);
        }
    }
}
pub(crate) fn open(data: &[u8]) -> Option<Box<dyn Source + '_>> {
    let mut packets = Packets::new(data);
    let head = packets.next()?;
    if let Some(head) = head.strip_prefix(b"OpusHead") {
        let front = u16::from_le_bytes([*head.get(2)?, *head.get(3)?]);
        packets.next()?;
        let codec = crate::opus::Opus::new(head)?;
        return Some(Box::new(Ogg::new(packets, codec, 48_000, usize::from(head[1]), front.into())?));
    }
    packets.next()?;
    let setup = packets.next()?;
    let codec = crate::vorbis::Vorbis::new(&head, &setup)?;
    let (rate, channels) = codec.about();
    Some(Box::new(Ogg::new(packets, codec, rate, channels, 0)?))
}
