// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Netzwerkverlauf eines Benutzers: welches Programm wann wie viel mit wem ausgetauscht hat, und wann es zum ersten Mal
//! ins Netz wollte. Je älter, desto gröber, und nie mehr als ein fester Platz. Dieselbe Form liegt auf dem Datenträger und geht
//! an die Einstellungen.
use alloc::{string::String, vec, vec::Vec};

pub const MOST_CELLS: usize = 8192;
/// Mehr Programme oder Gegenstellen bekommen keine eigene Zeile, ihre Mengen zählen unter der Nummer 0 weiter.
pub const MOST_PROGRAMS: usize = 256;
pub const MOST_PEERS: usize = 2048;
pub const MOST_FIRSTS: usize = 256;
const LONGEST: usize = 1024;
const HEAD: &[u8] = b"NyuOS Netzverlauf 1\n";

pub const HOUR: u32 = 60;
pub const DAY: u32 = 24 * HOUR;
/// So fein bleibt es, bis das Stück so alt ist. Beides in Minuten
const STEPS: [(u32, u32); 4] = [(15, HOUR), (HOUR, DAY + HOUR), (DAY, 7 * DAY), (7 * DAY, 31 * DAY)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Week,
    Month,
    Year,
}
impl Keep {
    pub const ALL: [Keep; 3] = [Keep::Week, Keep::Month, Keep::Year];
    fn minutes(self) -> u32 {
        [7, 31, 366][self as usize] * DAY
    }
}
/// Ein Stück Zeit. Zeiten zählen in Minuten seit 1601, Weltzeit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub time: u32,
    /// Stelle in `programs` und in `peers`
    pub program: u16,
    pub peer: u16,
    /// Empfangen, gesendet
    pub moved: [u64; 2],
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    /// Leer, wenn keiner bekannt ist
    pub name: String,
    /// Bei mehreren die letzte
    pub ip: u128,
}
/// Dieses Programm wollte zum ersten Mal ins Netz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct First {
    pub path: String,
    pub time: u32,
    pub allowed: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    pub on: bool,
    pub keep: Keep,
    /// Pfade. Stelle 0 steht für alle, die keinen Platz hatten, auch bei `peers`.
    pub programs: Vec<String>,
    pub peers: Vec<Peer>,
    /// Älteste zuerst
    pub firsts: Vec<First>,
    pub cells: Vec<Cell>,
}
impl Default for History {
    fn default() -> Self {
        History { on: true, keep: Keep::Month, programs: vec![String::new()], peers: vec![Peer::default()], firsts: Vec::new(), cells: Vec::new() }
    }
}
fn sum(into: &mut [u64; 2], more: [u64; 2]) {
    into.iter_mut().zip(more).for_each(|(all, more)| *all = all.saturating_add(more));
}
/// Beginn des Stücks von `step` Minuten. `zone`: so viele Minuten ist die Ortszeit voraus, damit Tage um Mitternacht beginnen.
fn start(time: u32, step: u32, zone: i32) -> u32 {
    time - (i64::from(time) + i64::from(zone)).rem_euclid(step.into()).min(time.into()) as u32
}
impl History {
    /// Vergisst alles, die Einstellungen bleiben.
    pub fn clear(&mut self) {
        *self = History { on: self.on, keep: self.keep, ..History::default() };
    }
    pub fn add(&mut self, time: u32, path: &str, name: &str, ip: u128, moved: [u64; 2]) {
        let program = match self.programs.iter().position(|known| known == path) {
            Some(at) => at,
            None if self.programs.len() < MOST_PROGRAMS && path.len() <= LONGEST => {
                self.programs.push(path.into());
                self.programs.len() - 1
            }
            None => 0,
        };
        let same = |peer: &Peer| if name.is_empty() { peer.name.is_empty() && peer.ip == ip } else { peer.name == name };
        let peer = match self.peers.iter().position(same) {
            Some(at) => {
                self.peers[at].ip = ip;
                at
            }
            None if self.peers.len() < MOST_PEERS && name.len() <= LONGEST => {
                self.peers.push(Peer { name: name.into(), ip });
                self.peers.len() - 1
            }
            None => 0,
        };
        let (program, peer) = (program as u16, peer as u16);
        match self.cells.iter_mut().rev().take_while(|cell| cell.time == time).find(|cell| (cell.program, cell.peer) == (program, peer)) {
            Some(cell) => sum(&mut cell.moved, moved),
            None => self.cells.push(Cell { time, program, peer, moved }),
        }
    }
    /// Merkt sich das erste Mal. Kennt es das Programm schon, ändert sich nichts.
    pub fn first(&mut self, time: u32, path: &str, allowed: bool) {
        if path.len() > LONGEST || self.firsts.iter().any(|first| first.path == path) {
            return;
        }
        if self.firsts.len() >= MOST_FIRSTS {
            self.firsts.remove(0);
        }
        self.firsts.push(First { path: path.into(), time, allowed });
    }
    /// Ginge etwas verloren, wenn es nur noch so lange aufbewahrt würde?
    pub fn loses(&self, keep: Keep, now: u32) -> bool {
        let oldest = now.saturating_sub(keep.minutes());
        self.cells.iter().map(|cell| cell.time).chain(self.firsts.iter().map(|first| first.time)).any(|time| time < oldest)
    }
    pub fn is_full(&self) -> bool {
        self.cells.len() >= MOST_CELLS || self.programs.len() >= MOST_PROGRAMS || self.peers.len() >= MOST_PEERS
    }
    /// Fasst Älteres zusammen, wirft weg, was zu alt ist, und macht Platz.
    pub fn tidy(&mut self, now: u32, zone: i32) {
        let oldest = now.saturating_sub(self.keep.minutes());
        self.firsts.retain(|first| first.time >= oldest);
        for cell in &mut self.cells {
            // War die Uhr falsch gestellt, läge es für immer in der Zukunft.
            cell.time = cell.time.min(now);
            for (step, age) in STEPS {
                let start = start(cell.time, step, zone);
                if start.saturating_add(step + age) <= now {
                    cell.time = start;
                }
            }
        }
        self.cells.retain(|cell| cell.time >= oldest);
        self.join();
        // Erst verlieren die kleinsten Gegenstellen ihre Zeile, die Mengen bleiben. Reicht das nicht, fällt das Älteste weg.
        const ENOUGH: usize = MOST_CELLS / 4 * 3;
        while self.cells.len() > ENOUGH || self.used().1 > MOST_PEERS / 4 * 3 {
            let mut sums = vec![0u64; self.peers.len()];
            self.cells.iter().for_each(|cell| sums[usize::from(cell.peer)] = sums[usize::from(cell.peer)].saturating_add(cell.moved[0].saturating_add(cell.moved[1])));
            let mut order: Vec<usize> = (1..sums.len()).filter(|&at| sums[at] > 0).collect();
            if order.is_empty() {
                self.cells.drain(..self.cells.len() - ENOUGH);
                break;
            }
            order.sort_unstable_by_key(|&at| sums[at]);
            let mut small = vec![false; sums.len()];
            order[..order.len().div_ceil(4)].iter().for_each(|&at| small[at] = true);
            self.cells.iter_mut().filter(|cell| small[usize::from(cell.peer)]).for_each(|cell| cell.peer = 0);
            self.join();
        }
        self.shrink();
    }
    fn join(&mut self) {
        self.cells.sort_unstable_by_key(|cell| (cell.time, cell.program, cell.peer));
        self.cells.dedup_by(|next, cell| {
            let same = (next.time, next.program, next.peer) == (cell.time, cell.program, cell.peer);
            if same {
                sum(&mut cell.moved, next.moved);
            }
            same
        });
    }
    /// Wie viele Programme und Gegenstellen noch vorkommen
    fn used(&self) -> (usize, usize) {
        let (mut programs, mut peers) = (vec![false; self.programs.len()], vec![false; self.peers.len()]);
        self.cells.iter().for_each(|cell| (programs[usize::from(cell.program)], peers[usize::from(cell.peer)]) = (true, true));
        let count = |all: &[bool]| all.iter().filter(|&&used| used).count();
        (count(&programs), count(&peers))
    }
    /// Wirft Pfade und Gegenstellen weg, zu denen es nichts mehr gibt.
    fn shrink(&mut self) {
        fn keep<T: Default>(all: &mut Vec<T>, cells: &mut [Cell], number: fn(&mut Cell) -> &mut u16) {
            let mut places = vec![0u16; all.len()];
            cells.iter_mut().for_each(|cell| places[usize::from(*number(cell))] = 1);
            places[0] = 1;
            let mut next = 0;
            for (at, place) in places.iter_mut().enumerate() {
                if *place != 0 {
                    all.swap(next, at);
                    *place = next as u16;
                    next += 1;
                }
            }
            all.truncate(next);
            cells.iter_mut().for_each(|cell| *number(cell) = places[usize::from(*number(cell))]);
        }
        keep(&mut self.programs, &mut self.cells, |cell| &mut cell.program);
        keep(&mut self.peers, &mut self.cells, |cell| &mut cell.peer);
    }

    // Für die Anzeige

    /// Mengen ab `from`, in `count` Stücken zu `step` Minuten, für ein Programm oder alle
    pub fn curve(&self, program: Option<u16>, from: u32, step: u32, count: usize) -> Vec<[u64; 2]> {
        let mut all = vec![[0; 2]; count];
        for cell in self.cells.iter().filter(|cell| cell.time >= from && program.is_none_or(|program| cell.program == program)) {
            if let Some(place) = all.get_mut(((cell.time - from) / step) as usize) {
                sum(place, cell.moved);
            }
        }
        all
    }
    fn sums(&self, from: u32, count: usize, number: impl Fn(&Cell) -> Option<u16>) -> Vec<(u16, [u64; 2])> {
        let mut sums = vec![[0; 2]; count];
        self.cells.iter().filter(|cell| cell.time >= from).for_each(|cell| if let Some(at) = number(cell) { sum(&mut sums[usize::from(at)], cell.moved) });
        let mut all: Vec<_> = sums.into_iter().enumerate().filter(|(_, moved)| *moved != [0; 2]).map(|(at, moved)| (at as u16, moved)).collect();
        // Was keine eigene Zeile hat, steht am Ende.
        all.sort_by_key(|&(at, [received, sent])| (at == 0, core::cmp::Reverse(received.saturating_add(sent))));
        all
    }
    /// Programme mit Verkehr ab `from`, das größte zuerst
    pub fn by_program(&self, from: u32) -> Vec<(u16, [u64; 2])> {
        self.sums(from, self.programs.len(), |cell| Some(cell.program))
    }
    pub fn by_peer(&self, program: u16, from: u32) -> Vec<(u16, [u64; 2])> {
        self.sums(from, self.peers.len(), |cell| (cell.program == program).then_some(cell.peer))
    }

    // Auf dem Datenträger

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::from(HEAD);
        let number = |out: &mut Vec<u8>, mut value: u64| {
            while value > 0x7f {
                out.push(value as u8 | 0x80);
                value >>= 7;
            }
            out.push(value as u8);
        };
        let text = |out: &mut Vec<u8>, text: &str| {
            number(out, text.len() as u64);
            out.extend_from_slice(text.as_bytes());
        };
        out.extend([u8::from(self.on), self.keep as u8]);
        for count in [self.programs.len(), self.peers.len(), self.firsts.len(), self.cells.len()] {
            number(&mut out, count as u64);
        }
        self.programs.iter().for_each(|path| text(&mut out, path));
        for peer in &self.peers {
            text(&mut out, &peer.name);
            out.extend(peer.ip.to_be_bytes());
        }
        for first in &self.firsts {
            text(&mut out, &first.path);
            number(&mut out, first.time.into());
            out.push(first.allowed.into());
        }
        for cell in &self.cells {
            for value in [cell.time.into(), cell.program.into(), cell.peer.into(), cell.moved[0], cell.moved[1]] {
                number(&mut out, value);
            }
        }
        out
    }
    /// `None`: Das ist kein Verlauf, oder er ist beschädigt.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut from = Reader(bytes.strip_prefix(HEAD)?);
        let on = from.flag()?;
        let keep = *Keep::ALL.get(usize::from(from.bytes(1)?[0]))?;
        let mut counts = [0; 4];
        for (count, most) in counts.iter_mut().zip([MOST_PROGRAMS, MOST_PEERS, MOST_FIRSTS, 2 * MOST_CELLS]) {
            *count = usize::try_from(from.number()?).ok().filter(|&count| count <= most)?;
        }
        let [programs, peers, firsts, cells] = counts;
        let programs = (0..programs).map(|_| from.text()).collect::<Option<Vec<_>>>()?;
        let peers = (0..peers).map(|_| Some(Peer { name: from.text()?, ip: u128::from_be_bytes(from.bytes(16)?.try_into().ok()?) })).collect::<Option<Vec<_>>>()?;
        let firsts = (0..firsts).map(|_| Some(First { path: from.text()?, time: from.small()?, allowed: from.flag()? })).collect::<Option<Vec<_>>>()?;
        let cells = (0..cells).map(|_| {
            let cell = Cell { time: from.small()?, program: from.small()?, peer: from.small()?, moved: [from.number()?, from.number()?] };
            (usize::from(cell.program) < programs.len() && usize::from(cell.peer) < peers.len()).then_some(cell)
        }).collect::<Option<Vec<_>>>()?;
        (from.0.is_empty() && !programs.is_empty() && !peers.is_empty()).then_some(History { on, keep, programs, peers, firsts, cells })
    }
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(now)
    }
    fn flag(&mut self) -> Option<bool> {
        match self.bytes(1)?[0] {
            value @ 0..=1 => Some(value == 1),
            _ => None,
        }
    }
    fn number(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.bytes(1)?[0];
            let part = u64::from(byte & 0x7f);
            if part << shift >> shift != part {
                return None;
            }
            value |= part << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }
    fn small<T: TryFrom<u64>>(&mut self) -> Option<T> {
        self.number()?.try_into().ok()
    }
    fn text(&mut self) -> Option<String> {
        let length = self.number()?;
        let bytes = self.bytes(usize::try_from(length).ok().filter(|&length| length <= LONGEST)?)?;
        core::str::from_utf8(bytes).ok().map(String::from)
    }
}
