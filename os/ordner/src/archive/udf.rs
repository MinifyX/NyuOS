// SPDX-License-Identifier: GPL-2.0-or-later
//! Disc images with UDF (ECMA-167 and the rules of OSTA), up to version 2.60 as on DVD and Blu-ray. Many images carry ISO 9660 next to
//! it, but that one often only holds a note that one needs UDF. So this comes first.
use super::{iso::{hand_over, Found, Part, SECTOR}, *};
use alloc::{collections::BTreeSet, format, vec};

const MOST_FOLDER: u64 = 64 << 20;
const MOST_FOLDERS: u64 = 1 << 30;
/// So many pieces of a file are plausible.
const MOST_PARTS: usize = 1 << 20;

/// CRC-16 with 0x1021, starts at 0
fn check(data: &[u8]) -> u16 {
    data.iter().fold(0, |sum, &byte| (0..8).fold(sum ^ u16::from(byte) << 8, |sum: u16, _| sum << 1 ^ if sum & 0x8000 != 0 { 0x1021 } else { 0 }))
}
/// The kind of a descriptor, if its sums are right
fn tag(data: &[u8]) -> Option<u16> {
    let sum = data.get(..16)?.iter().enumerate().filter(|one| one.0 != 4).fold(0u8, |sum, one| sum.wrapping_add(*one.1));
    let size = usize::from(word(data, 10).ok()?);
    (sum == data[4] && check(data.get(16..16 + size)?) == word(data, 8).ok()?).then(|| word(data, 0).ok()).flatten()
}
/// An address inside the volume: block and partition
type Place = (u32, u16);

enum Map {
    /// Lies there in one piece.
    Plain(u64),
    /// The blocks are those of a file, in this order.
    Inside(Vec<Part>),
}
pub struct Volume {
    block: u64,
    maps: Vec<Map>,
    root: Place,
}
impl Volume {
    /// Where so many bytes from this block on lie in the image
    fn place(&self, (block, partition): Place, size: u64, parts: &mut Vec<Part>) -> Got {
        let from = u64::from(block) * self.block;
        match self.maps.get(usize::from(partition)).ok_or(Fault::Broken)? {
            Map::Plain(start) => parts.push(Part { at: Some(start + from), size }),
            Map::Inside(all) => {
                let (mut skip, mut left) = (from, size);
                for part in all {
                    if left == 0 {
                        break;
                    }
                    if skip >= part.size {
                        skip -= part.size;
                        continue;
                    }
                    let now = (part.size - skip).min(left);
                    parts.push(Part { at: part.at.map(|at| at + skip), size: now });
                    (skip, left) = (0, left - now);
                }
                if left > 0 {
                    return Err(Fault::Broken);
                }
            }
        }
        Ok(())
    }
    fn read(&self, file: &File, place: Place, size: u64) -> Got<Vec<u8>> {
        let mut parts = Vec::new();
        self.place(place, size, &mut parts)?;
        read(file, &parts)
    }
    /// The head of a file or folder and where its data lie
    fn node(&self, file: &File, place: Place) -> Got<Node> {
        let data = self.read(file, place, self.block)?;
        let (time, fields) = match tag(&data) {
            Some(261) => (84, 168),
            Some(266) => (92, 208),
            _ => return Err(Fault::Broken),
        };
        let (size, extra, list) = (huge(&data, 56)?, long(&data, fields)? as usize, long(&data, fields + 4)? as usize);
        let start = (fields + 8).checked_add(extra).ok_or(Fault::Broken)?;
        let mut list = start.checked_add(list).and_then(|end| data.get(start..end)).ok_or(Fault::Broken)?.to_vec();
        let (kind, form) = (data[27], word(&data, 34)? & 7);
        let node = |parts, inline| Ok(Node { kind, size, time: stamp(&data[time..time + 12]), parts, inline });
        if form == 3 {
            list.truncate(usize::try_from(size).unwrap_or(usize::MAX));
            return if list.len() as u64 == size { node(Vec::new(), Some(list)) } else { Err(Fault::Broken) };
        }
        let width = match form { 0 => 8, 1 => 16, _ => return Err(Fault::Method) };
        let (mut parts, mut left, mut rounds) = (Vec::new(), size, 0);
        'all: loop {
            let mut next = None;
            for one in list.chunks_exact(width) {
                let (length, block) = (long(one, 0)?, long(one, 4)?);
                let at = (block, if form == 0 { place.1 } else { word(one, 8)? });
                let now = u64::from(length & 0x3fff_ffff).min(left);
                match length >> 30 {
                    _ if length & 0x3fff_ffff == 0 => break,
                    0 => self.place(at, now, &mut parts)?,
                    // Reserved, but never written
                    1 | 2 => parts.push(Part { at: None, size: now }),
                    _ => {
                        next = Some(at);
                        break;
                    }
                }
                left -= now;
                if left == 0 || parts.len() > MOST_PARTS {
                    break 'all;
                }
            }
            let Some(at) = next else { break };
            rounds += 1;
            let more = self.read(file, at, self.block)?;
            if tag(&more) != Some(258) || rounds > MOST_PARTS / 16 {
                return Err(Fault::Broken);
            }
            list = more.get(24..24 + long(&more, 20)? as usize).ok_or(Fault::Broken)?.to_vec();
        }
        if left > 0 { Err(Fault::Broken) } else { node(parts, None) }
    }
}
struct Node {
    /// 4 is a folder, 5 a file, 12 a link
    kind: u8,
    size: u64,
    time: Time,
    parts: Vec<Part>,
    /// Small things stand right in the head.
    inline: Option<Vec<u8>>,
}
fn read(file: &File, parts: &[Part]) -> Got<Vec<u8>> {
    let mut data = Vec::new();
    for part in parts {
        match part.at {
            Some(at) => data.append(&mut file.load(at, part.size)?),
            None => data.resize(data.len() + part.size as usize, 0),
        }
    }
    Ok(data)
}
fn stamp(data: &[u8]) -> Time {
    let (Ok(kind), Ok(year)) = (word(data, 0), word(data, 2)) else { return Time::None };
    // Twelve bits with a sign, -2047 means not given.
    let zone = i64::from((kind << 4) as i16 >> 4);
    Time::date([i64::from(year as i16), data[4].into(), data[5].into(), data[6].into(), data[7].into(), data[8].into()], if zone.abs() > 1440 { 0 } else { zone })
}
/// The first byte says how wide the characters are.
fn name(raw: &[u8]) -> Option<String> {
    match raw.split_first()? {
        (8 | 254, rest) => Some(rest.iter().map(|&byte| char::from(byte)).collect()),
        (16 | 255, rest) => Some(String::from_utf16_lossy(&rest.chunks_exact(2).map(|two| u16::from_be_bytes([two[0], two[1]])).collect::<Vec<_>>())),
        _ => None,
    }
}
/// `None` too if it is a kind we do not know. Then ISO 9660 may still help.
pub fn find(file: &File) -> Option<Volume> {
    let last = (file.size / SECTOR).checked_sub(1)?;
    let anchor = [Some(256), Some(last), last.checked_sub(256)].into_iter().flatten().filter_map(|sector| file.load(sector * SECTOR, SECTOR).ok())
        .find(|data| tag(data) == Some(2))?;
    // The main list, and the same once more as a reserve
    [16, 24].into_iter().find_map(|at| volume(file, long(&anchor, at + 4).ok()?, long(&anchor, at).ok()?))
}
fn volume(file: &File, start: u32, size: u32) -> Option<Volume> {
    let (mut partitions, mut logical) = (Vec::<(u32, u16, u64)>::new(), None::<(u32, Vec<u8>)>);
    for sector in 0..(u64::from(size) / SECTOR).min(256) {
        let data = file.load((u64::from(start) + sector) * SECTOR, SECTOR).ok()?;
        let number = long(&data, 16).ok()?;
        match tag(&data) {
            Some(5) => partitions.push((number, word(&data, 22).ok()?, long(&data, 188).ok()?.into())),
            Some(6) if logical.as_ref().is_none_or(|old| old.0 <= number) => logical = Some((number, data)),
            Some(8) => break,
            _ => {}
        }
    }
    let data = logical?.1;
    let block = u64::from(long(&data, 212).ok()?);
    if ![512, 1024, 2048, 4096].contains(&block) {
        return None;
    }
    // The newest description of a partition counts.
    let start = |number: u16| partitions.iter().filter(|one| one.1 == number).max_by_key(|one| one.0).map(|one| one.2 * SECTOR);
    let mut volume = Volume { block, maps: Vec::new(), root: (0, 0) };
    let mut rest = data.get(440..440 + long(&data, 264).ok()? as usize)?;
    for _ in 0..long(&data, 268).ok()? {
        let (one, after) = rest.split_at_checked(usize::from(*rest.get(1)?))?;
        rest = after;
        match *one.first()? {
            1 => volume.maps.push(Map::Plain(start(word(one, 4).ok()?)?)),
            2 if one.get(5..28)? == b"*UDF Metadata Partition" => {
                // The list of all folders is itself a file, and there is a second copy of it.
                let number = word(one, 38).ok()?;
                let plain = Volume { block, maps: vec![Map::Plain(start(number)?)], root: (0, 0) };
                let node = [40, 44].into_iter().find_map(|at| plain.node(file, (long(one, at).ok()?, 0)).ok())?;
                volume.maps.push(Map::Inside(node.parts));
            }
            // Discs for writing in pieces, where a block can have moved
            _ => return None,
        }
    }
    let set = volume.read(file, (long(&data, 252).ok()?, word(&data, 256).ok()?), block).ok()?;
    if tag(&set)? != 256 {
        return None;
    }
    volume.root = (long(&set, 404).ok()?, word(&set, 408).ok()?);
    // If not even the first folder can be read, it is no use.
    volume.node(file, volume.root).ok().filter(|node| node.kind == 4)?;
    Some(volume)
}
pub fn unpack(file: &File, volume: Volume, out: &mut Out) -> Got {
    let (mut found, mut seen, mut bytes) = (Vec::<Found>::new(), BTreeSet::new(), 0u64);
    let mut open = Vec::from([(String::new(), volume.root)]);
    while let Some((folder, place)) = open.pop() {
        let node = volume.node(file, place)?;
        bytes = bytes.saturating_add(node.size);
        if node.size > MOST_FOLDER || bytes > MOST_FOLDERS || !seen.insert(place) {
            return Err(Fault::Broken);
        }
        let data = match node.inline {
            Some(data) => data,
            None => read(file, &node.parts)?,
        };
        let mut rest = &data[..];
        while !rest.is_empty() {
            let (name_size, extra) = (usize::from(*rest.get(19).ok_or(Fault::Broken)?), usize::from(word(rest, 36)?));
            let size = (38 + extra + name_size).next_multiple_of(4);
            let record = rest.get(..size).filter(|record| tag(record) == Some(257)).ok_or(Fault::Broken)?;
            rest = &rest[size..];
            // Deleted, or the folder above
            if record[18] & 0xc != 0 {
                continue;
            }
            let own = name(&record[38 + extra..][..name_size]).ok_or(Fault::Broken)?;
            let (whole, place) = (format!("{folder}{own}"), (long(record, 24)?, word(record, 28)?));
            let node = match volume.node(file, place) {
                Ok(node) => node,
                Err(fault @ Fault::Disk(_)) => return Err(fault),
                Err(fault) => {
                    found.push(Found { entry: Entry::new(&whole, false, Some(0), Time::None).with(Some(fault)), parts: Vec::new(), inline: None });
                    continue;
                }
            };
            let folder = node.kind == 4;
            let fault = if matches!(node.kind, 0 | 4 | 5 | 249) { None } else { Some(Fault::Link) };
            let entry = Entry::new(&whole, folder, Some(if folder || fault.is_some() { 0 } else { node.size }), node.time).with(fault);
            if folder && entry.fault.is_none() {
                open.push((whole + "/", place));
            }
            found.push(Found { entry, parts: node.parts, inline: node.inline });
            if found.len() as u64 > MOST_ENTRIES {
                return Err(Fault::Bomb);
            }
        }
    }
    hand_over(file, &found, out)
}
