// SPDX-License-Identifier: GPL-2.0-or-later
//! Writes 7z: each file on its own with Deflate, with a password also AES-256. So a file that cannot be read does not spoil the others.
use super::{crypt::{self, Mixer}, *};
use crate::{deflate::Deflate, zip::Target};
use krypto::{aes::{Aes, Block}, Secret};

const HEAD: u64 = 32;
/// As everyone does it: 2^19 rounds to make the key
const POWER: u8 = 19;
const AES: [u8; 4] = [6, 0xf1, 7, 1];
const DEFLATE: [u8; 3] = [4, 1, 8];

/// How good this password is, roughly by how much there is to try
pub fn strength(password: &str) -> &'static str {
    let mut all: Vec<char> = password.chars().collect();
    let has = |fits: fn(char) -> bool| password.chars().any(fits);
    let letters = [(26u64, has(char::is_lowercase)), (26, has(char::is_uppercase)), (10, has(|c| c.is_ascii_digit())), (30, has(|c| !c.is_alphabetic() && !c.is_ascii_digit()))];
    let choice: u64 = letters.iter().filter(|one| one.1).map(|one| one.0).sum::<u64>().max(1);
    let known = ["passwor", "kennwor", "1234", "qwert", "abcd"].iter().any(|word| all.windows(word.len()).any(|part| part.iter().zip(word.chars()).all(|(one, other)| one.eq_ignore_ascii_case(&other))));
    all.sort_unstable();
    let different = all.chunk_by(|a, b| a == b).count() as u64;
    // Binary logarithm in sixteenths, from the 9th power
    let bits = u64::from(choice.pow(9).ilog2()) * 16 / 9;
    let worth = (10 * all.len() as u64).min(16 * different) * bits / 160 * if known { 35 } else { 100 } / 100;
    krypto::wipe(&mut all);
    match worth {
        0..30 => "sehr schwach",
        30..48 => "schwach",
        48..64 => "in Ordnung",
        64..88 => "stark",
        _ => "sehr stark",
    }
}

struct Item {
    name: String,
    time: u64,
    folder: bool,
    /// Size, size when packed, size with the blocks filled up, sum, and the start of the encryption
    data: Option<(u64, u64, u64, u32, Block)>,
}
struct Lock<'a> {
    aes: Aes,
    names: bool,
    random: &'a mut dyn FnMut(&mut [u8]),
}
pub struct Writer<'a> {
    target: &'a mut dyn Target,
    at: u64,
    items: Vec<Item>,
    lock: Option<Lock<'a>>,
}
fn number(out: &mut Vec<u8>, value: u64) {
    // So many bytes follow the first one, which takes the highest bits if there is room.
    let more = (0..8).find(|&more| value < 1 << (7 * (more + 1))).unwrap_or(8);
    let high = if more < 8 { (value >> (8 * more)) as u8 } else { 0 };
    out.push(!(0xffu16 >> more) as u8 | high);
    out.extend_from_slice(&value.to_le_bytes()[..more as usize]);
}
fn flags(out: &mut Vec<u8>, all: impl Iterator<Item = bool>) {
    let all: Vec<bool> = all.collect();
    out.extend(all.chunks(8).map(|eight| eight.iter().enumerate().fold(0, |byte, (at, &on)| byte | u8::from(on) << (7 - at))));
}
fn aes_coder(out: &mut Vec<u8>, start: &Block) {
    out.push(0x24);
    out.extend(AES);
    // No salt, 16 bytes of start
    number(out, 18);
    out.extend([POWER | 0x40, 0x0f]);
    out.extend(start);
}
impl<'a> Writer<'a> {
    pub fn new(target: &'a mut dyn Target, lock: Option<(&Secret, bool, Mixer<'a>)>) -> Self {
        let lock = lock.map(|(password, names, random)| Lock { aes: Aes::new(&crypt::seven(password, &[], POWER)), names, random });
        Writer { target, at: HEAD, items: Vec::new(), lock }
    }
    /// As in `zip::Writer`, only that the time is the full one.
    pub fn add(&mut self, name: &[u16], time: u64, read: Option<&mut dyn FnMut(&mut Vec<u8>) -> Got>) -> Got {
        let mut item = Item { name: crate::names::text(name).replace('\\', "/"), time, folder: read.is_none(), data: None };
        if let Some(read) = read {
            let (mut packer, mut part, mut next) = (Deflate::default(), Vec::new(), Vec::new());
            let (mut size, mut sum, mut at, mut packed, mut start) = (0u64, 0, self.at, 0u64, [0; 16]);
            if let Some(lock) = &mut self.lock {
                (lock.random)(&mut start);
            }
            let mut chain = start;
            read(&mut part)?;
            while !part.is_empty() {
                next.clear();
                read(&mut next)?;
                size += part.len() as u64;
                sum = zip::sum(sum, &part);
                let before = packer.out.len();
                packer.add(&part, next.is_empty());
                packed += (packer.out.len() - before) as u64;
                let mut ready = packer.out.len();
                if let Some(lock) = &self.lock {
                    if next.is_empty() {
                        packer.out.resize(ready.next_multiple_of(16), 0);
                    }
                    ready = packer.out.len() / 16 * 16;
                    lock.aes.cbc_encrypt(&mut chain, &mut packer.out[..ready]);
                }
                self.target.write(at, &packer.out[..ready]).map_err(Fault::Disk)?;
                at += ready as u64;
                packer.out.drain(..ready);
                core::mem::swap(&mut part, &mut next);
            }
            if size > 0 {
                item.data = Some((size, packed, at - self.at, sum, start));
                self.at = at;
            }
        }
        self.items.push(item);
        Ok(())
    }
    fn list(&self) -> Vec<u8> {
        let mut out = alloc::vec![1];
        let full: Vec<_> = self.items.iter().filter_map(|item| item.data.as_ref()).collect();
        if !full.is_empty() {
            out.extend([4, 6, 0]);
            number(&mut out, full.len() as u64);
            out.push(9);
            full.iter().for_each(|data| number(&mut out, data.2));
            out.extend([0, 7, 0xb]);
            number(&mut out, full.len() as u64);
            out.push(0);
            for data in &full {
                out.push(1 + u8::from(self.lock.is_some()));
                out.push(DEFLATE.len() as u8);
                out.extend(DEFLATE);
                if self.lock.is_some() {
                    aes_coder(&mut out, &data.4);
                    // Deflate takes what comes out of AES.
                    out.extend([0, 1]);
                }
            }
            out.push(0xc);
            for data in &full {
                number(&mut out, data.0);
                if self.lock.is_some() {
                    number(&mut out, data.1);
                }
            }
            out.extend([0xa, 1]);
            full.iter().for_each(|data| out.extend(data.3.to_le_bytes()));
            out.extend([0, 0]);
        }
        out.push(5);
        number(&mut out, self.items.len() as u64);
        let mut part = |kind: u8, write: &mut dyn FnMut(&mut Vec<u8>)| {
            let mut inner = Vec::new();
            write(&mut inner);
            out.push(kind);
            number(&mut out, inner.len() as u64);
            out.extend(inner);
        };
        if self.items.iter().any(|item| item.data.is_none()) {
            part(0xe, &mut |out| flags(out, self.items.iter().map(|item| item.data.is_none())));
            part(0xf, &mut |out| flags(out, self.items.iter().filter(|item| item.data.is_none()).map(|item| !item.folder)));
        }
        part(0x11, &mut |out| {
            out.push(0);
            self.items.iter().flat_map(|item| item.name.encode_utf16().chain([0])).for_each(|unit| out.extend(unit.to_le_bytes()));
        });
        part(0x14, &mut |out| {
            out.extend([1, 0]);
            self.items.iter().for_each(|item| out.extend(item.time.to_le_bytes()));
        });
        part(0x15, &mut |out| {
            out.extend([1, 0]);
            self.items.iter().for_each(|item| out.extend(if item.folder { 0x10u32 } else { 0x20 }.to_le_bytes()));
        });
        out.extend([0, 0]);
        out
    }
    /// Writes the list. Returns the whole size.
    pub fn finish(mut self) -> Got<u64> {
        if self.items.len() as u64 >= MOST_ENTRIES {
            return Err(zip::TOO_BIG);
        }
        let mut list = self.list();
        if let Some(lock) = self.lock.as_mut().filter(|lock| lock.names) {
            let (mut start, size, sum, place) = ([0; 16], list.len() as u64, zip::sum(0, &list), self.at - HEAD);
            (lock.random)(&mut start);
            list.resize(list.len().next_multiple_of(16), 0);
            lock.aes.cbc_encrypt(&mut { start }, &mut list);
            self.target.write(self.at, &list).map_err(Fault::Disk)?;
            self.at += list.len() as u64;
            let mut outer = alloc::vec![0x17, 6];
            number(&mut outer, place);
            outer.extend([1, 9]);
            number(&mut outer, list.len() as u64);
            outer.extend([0, 7, 0xb, 1, 0, 1]);
            aes_coder(&mut outer, &start);
            outer.push(0xc);
            number(&mut outer, size);
            outer.extend([0xa, 1]);
            outer.extend(sum.to_le_bytes());
            outer.extend([0, 0]);
            list = outer;
        }
        self.target.write(self.at, &list).map_err(Fault::Disk)?;
        let mut about = Vec::new();
        about.extend((self.at - HEAD).to_le_bytes());
        about.extend((list.len() as u64).to_le_bytes());
        about.extend(zip::sum(0, &list).to_le_bytes());
        let head = [&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, 0, 4][..], &zip::sum(0, &about).to_le_bytes(), &about].concat();
        self.target.write(0, &head).map_err(Fault::Disk)?;
        Ok(self.at + list.len() as u64)
    }
}
