// SPDX-License-Identifier: GPL-2.0-or-later
//! Disc images after ISO 9660 (ECMA-119), with long names from Rock Ridge or Joliet.
use super::*;
use alloc::{collections::BTreeSet, format};

pub const SECTOR: u64 = 2048;
/// One folder, and all folders together, are never larger than this.
const MOST_FOLDER: u64 = 64 << 20;
const MOST_FOLDERS: u64 = 1 << 30;

/// A file from several places in the image. Without a place there are only zeros.
pub struct Spread<'a, 's> {
    pub file: &'a File<'s>,
    pub parts: alloc::vec::IntoIter<Part>,
    pub now: Part,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Part {
    pub at: Option<u64>,
    pub size: u64,
}
impl Stream for Spread<'_, '_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        while self.now.size == 0 {
            let Some(next) = self.parts.next() else { return Ok(()) };
            self.now = next;
        }
        let (size, from) = (self.now.size.min(PIECE as u64), out.len());
        out.resize(from + size as usize, 0);
        if let Some(at) = &mut self.now.at {
            self.file.read(*at, &mut out[from..])?;
            *at += size;
        }
        self.now.size -= size;
        Ok(())
    }
}
/// An entry of an image, its data are only read later.
pub struct Found {
    pub entry: Entry,
    pub parts: Vec<Part>,
    /// Or it has been read already.
    pub inline: Option<Vec<u8>>,
}
pub fn hand_over(file: &File, all: &[Found], out: &mut Out) -> Got {
    let bytes = all.iter().filter(|one| one.entry.fault.is_none()).try_fold(0u64, |sum, one| sum.checked_add(one.entry.size.unwrap_or(0))).ok_or(Fault::Broken)?;
    out.begin(Some(Total { entries: all.len() as u64, bytes }))?;
    for one in all {
        out.add(&one.entry, |put| match &one.inline {
            Some(data) => put(data),
            None => drain(&mut Spread { file, parts: one.parts.clone().into_iter(), now: Part::default() }, put),
        })?.ok();
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Names {
    Plain,
    Joliet,
    /// So many bytes come before the first field.
    Rock(usize),
}
pub struct Volume {
    /// Size of a block
    block: u64,
    root: (u64, u64),
    names: Names,
}
/// `None`: this is no such image.
pub fn find(file: &File) -> Got<Option<Volume>> {
    let (mut plain, mut joliet) = (None, None);
    for sector in 16..16 + 64 {
        let Ok(data) = file.load(sector * SECTOR, SECTOR) else { break };
        if data[1..6] != *b"CD001" {
            break;
        }
        let volume = |names| {
            let root = &data[156..190];
            Ok(Volume { block: word(&data, 128)?.into(), root: (long(root, 2)?.into(), long(root, 10)?.into()), names })
        };
        match data[0] {
            1 if plain.is_none() => plain = Some(volume(Names::Plain)?),
            2 if joliet.is_none() && data[88..90] == *b"%/" && matches!(data[90], b'@' | b'C' | b'E') => joliet = Some(volume(Names::Joliet)?),
            255 => break,
            _ => {}
        }
    }
    let Some(mut plain) = plain else { return Ok(joliet) };
    if ![512, 1024, 2048].contains(&plain.block) {
        return Err(Fault::Broken);
    }
    // Whether the long names of Rock Ridge are there shows in the first entry of the first folder.
    let first = file.load(plain.root.0 * plain.block, 256)?;
    let fields = first.get(34..usize::from(first[0])).unwrap_or(b"");
    if let Some(field) = fields.windows(7).find(|field| field.starts_with(b"SP\x07\x01\xbe\xef")) {
        plain.names = Names::Rock(field[6].into());
        return Ok(Some(plain));
    }
    Ok(joliet.filter(|joliet| [512, 1024, 2048].contains(&joliet.block)).or(Some(plain)))
}
/// What the fields of Rock Ridge say about an entry
#[derive(Default)]
struct Rock {
    name: Option<Vec<u8>>,
    link: bool,
    /// The content is packed by itself.
    packed: bool,
    /// The folder really lies there.
    child: Option<u64>,
    /// It is only here because the depth is limited, its place is elsewhere.
    moved: bool,
}
fn rock(file: &File, block: u64, fields: &[u8]) -> Got<Rock> {
    let (mut found, mut data) = (Rock::default(), fields.to_vec());
    // The list can go on elsewhere, but not without end.
    for _ in 0..32 {
        let (mut rest, mut more) = (&data[..], None);
        while let [a, b, size, _, ..] = *rest {
            let Some(field) = rest.get(4..usize::from(size)) else { break };
            match [a, b] {
                // Bits 1 and 2: this folder and the one above
                [b'N', b'M'] if field.first().is_some_and(|flags| flags & 6 == 0) => found.name.get_or_insert_default().extend(&field[1..]),
                [b'S', b'L'] => found.link = true,
                [b'Z', b'F'] => found.packed = true,
                [b'C', b'L'] => found.child = Some(long(field, 0)?.into()),
                [b'R', b'E'] => found.moved = true,
                // Kind of file: 0 is not given, 4 a folder, 8 a file
                [b'P', b'X'] => found.link |= !matches!(long(field, 0)? >> 12 & 15, 0 | 4 | 8),
                [b'C', b'E'] => more = Some((long(field, 0)?, long(field, 8)?, long(field, 16)?)),
                [b'S', b'T'] => break,
                _ => {}
            }
            rest = &rest[usize::from(size)..];
        }
        let Some((at, from, size)) = more else { break };
        if size > 1 << 16 {
            return Err(Fault::Broken);
        }
        data = file.load(u64::from(at) * block + u64::from(from), size.into())?;
    }
    Ok(found)
}
pub fn unpack(file: &File, volume: Volume, out: &mut Out) -> Got {
    let (mut found, mut seen, mut bytes) = (Vec::<Found>::new(), BTreeSet::new(), 0u64);
    // Folders still to be read: their name, place and size
    let mut open = Vec::from([(String::new(), volume.root.0, volume.root.1)]);
    while let Some((folder, start, size)) = open.pop() {
        bytes = bytes.saturating_add(size);
        if size > MOST_FOLDER || bytes > MOST_FOLDERS || !seen.insert(start) {
            return Err(Fault::Broken);
        }
        let data = file.load(start * volume.block, size)?;
        let mut at = 0;
        // A large file consists of several entries in a row.
        let mut before: Option<Vec<Part>> = None;
        while at < data.len() {
            let length = usize::from(data[at]);
            if length == 0 {
                // No entry crosses a sector.
                at = (at / SECTOR as usize + 1) * SECTOR as usize;
                continue;
            }
            let record = data.get(at..at + length).filter(|record| record.len() >= 34).ok_or(Fault::Broken)?;
            at += length;
            let (flags, name_size) = (record[25], usize::from(record[32]));
            let raw = record.get(33..33 + name_size).ok_or(Fault::Broken)?;
            // This folder, the one above, and what belongs to another file
            if matches!(raw, [0 | 1]) || flags & 4 != 0 {
                continue;
            }
            let mut rock_ridge = Rock::default();
            let name = match volume.names {
                Names::Joliet => String::from_utf16_lossy(&raw.chunks_exact(2).map(|two| u16::from_be_bytes([two[0], two[1]])).collect::<Vec<_>>()),
                Names::Plain => words(raw),
                Names::Rock(skip) => {
                    let fields = record.get(33 + name_size + usize::from(name_size % 2 == 0) + skip..).unwrap_or(b"");
                    rock_ridge = rock(file, volume.block, fields)?;
                    rock_ridge.name.as_deref().map_or_else(|| words(raw), words)
                }
            };
            if rock_ridge.moved {
                continue;
            }
            let mut name = name.as_str();
            if rock_ridge.name.is_none() {
                // `NAME.TXT;1`, and without an ending a dot still stands there.
                name = name.split(';').next().unwrap_or("");
                name = if volume.names == Names::Joliet { name } else { name.strip_suffix('.').unwrap_or(name) };
            }
            let whole = format!("{folder}{name}");
            let [year, month, day, hour, minute, second, zone] = *record[18..25].first_chunk().ok_or(Fault::Broken)?;
            let date = [1900 + i64::from(year), month.into(), day.into(), hour.into(), minute.into(), second.into()];
            let time = Time::date(date, 15 * i64::from(zone as i8));
            let (mut start, mut size) = (u64::from(long(record, 2)?) + u64::from(record[1]), u64::from(long(record, 10)?));
            if flags & 2 != 0 || rock_ridge.child.is_some() {
                if let Some(child) = rock_ridge.child {
                    // Its own size stands in its first entry.
                    start = child;
                    size = long(&file.load(child * volume.block, 34)?, 10)?.into();
                }
                let entry = Entry::new(&whole, true, Some(0), time);
                if entry.fault.is_none() {
                    open.push((whole + "/", start, size));
                }
                // Here deep folders are parked, each of them has its real place elsewhere.
                if !(volume.names != Names::Joliet && folder.is_empty() && matches!(name, "rr_moved" | ".rr_moved" | "RR_MOVED")) {
                    found.push(Found { entry, parts: Vec::new(), inline: None });
                }
            } else {
                let mut parts = before.take().unwrap_or_default();
                parts.push(Part { at: Some(start * volume.block), size });
                // Bit 7: not the last piece yet. Interleaved files never came into use.
                if flags & 0x80 != 0 {
                    before = Some(parts);
                    continue;
                }
                let size = parts.iter().map(|part| part.size).sum();
                let fault = if rock_ridge.link { Some(Fault::Link) } else if rock_ridge.packed || record[26] != 0 || record[27] != 0 { Some(Fault::Method) } else { None };
                let size = if rock_ridge.link { 0 } else { size };
                found.push(Found { entry: Entry::new(&whole, false, Some(size), time).with(fault), parts, inline: None });
            }
            if found.len() as u64 > MOST_ENTRIES {
                return Err(Fault::Bomb);
            }
        }
    }
    hand_over(file, &found, out)
}
