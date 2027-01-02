// SPDX-License-Identifier: GPL-2.0-or-later
//! 7z, after the description of the format in the LZMA SDK by Igor Pavlov, which is in the public domain. What lies together in a
//! "folder" is packed as one stream through a chain of methods.
use super::{cab::take, crypt::{self, Cbc}, filter::{Bcj2, Filter, Filtered, Kind}, lzma::{Lzma, Lzma2}, pkzip::Plain, *};
use crate::deflate::Inflate;
use alloc::{boxed::Box, vec};
use krypto::{aes::Aes, Secret};

/// The list of contents is never larger than this.
const MOST_LIST: u64 = 256 << 20;
const AES: u64 = 0x06f1_0701;

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn bytes(&mut self, size: u64) -> Got<&'a [u8]> {
        let (now, rest) = usize::try_from(size).ok().and_then(|size| self.0.split_at_checked(size)).ok_or(Fault::Broken)?;
        self.0 = rest;
        Ok(now)
    }
    fn byte(&mut self) -> Got<u8> {
        Ok(self.bytes(1)?[0])
    }
    /// The first byte says with its highest bits how many more follow.
    fn number(&mut self) -> Got<u64> {
        let first = self.byte()?;
        let more = first.leading_ones();
        let low = self.bytes(more.into())?.iter().rev().fold(0, |all, &byte| all << 8 | u64::from(byte));
        let high = if more >= 7 { 0 } else { u64::from(first) & ((1 << (7 - more)) - 1) };
        Ok(low | if more < 8 { high << (8 * more) } else { 0 })
    }
    /// A number of things, never more than makes sense
    fn count(&mut self, most: u64) -> Got<usize> {
        let count = self.number()?;
        if count > most { Err(Fault::Broken) } else { Ok(count as usize) }
    }
    fn flags(&mut self, count: usize) -> Got<Vec<bool>> {
        let bytes = self.bytes(count.div_ceil(8) as u64)?;
        Ok((0..count).map(|at| bytes[at / 8] << (at % 8) & 0x80 != 0).collect())
    }
    fn flags_or_all(&mut self, count: usize) -> Got<Vec<bool>> {
        if self.byte()? != 0 { Ok(vec![true; count]) } else { self.flags(count) }
    }
    fn sums(&mut self, count: usize) -> Got<Vec<Option<u32>>> {
        let there = self.flags_or_all(count)?;
        there.into_iter().map(|there| there.then(|| long(self.bytes(4)?, 0)).transpose()).collect()
    }
    fn expect(&mut self, kind: u8) -> Got {
        if self.byte()? == kind { Ok(()) } else { Err(Fault::Broken) }
    }
}
struct Coder {
    id: u64,
    settings: Vec<u8>,
    /// Number of its first input, and how many it has
    first: usize,
    inputs: usize,
}
#[derive(Default)]
struct Folder {
    coders: Vec<Coder>,
    /// Which input takes the output of which coder
    binds: Vec<(usize, usize)>,
    /// Which input comes from the archive, in the order of the packed streams
    packed: Vec<usize>,
    sizes: Vec<u64>,
    sum: Option<u32>,
    /// Number of its first packed stream
    first: usize,
    /// Size and sum of every file in it
    files: Vec<(u64, Option<u32>)>,
}
impl Folder {
    fn read(reader: &mut Reader) -> Got<Self> {
        let (mut folder, mut inputs) = (Folder::default(), 0);
        for _ in 0..reader.count(32)? {
            let flags = reader.byte()?;
            if flags & 0xc0 != 0 || flags & 15 > 8 {
                return Err(Fault::Broken);
            }
            let id = reader.bytes(u64::from(flags & 15))?.iter().fold(0, |all, &byte| all << 8 | u64::from(byte));
            let count = if flags & 0x10 == 0 { 1 } else {
                let count = reader.count(32)?;
                if reader.number()? != 1 {
                    return Err(Fault::Method);
                }
                count
            };
            let settings = if flags & 0x20 == 0 { Vec::new() } else {
                let size = reader.number()?;
                reader.bytes(size)?.to_vec()
            };
            folder.coders.push(Coder { id, settings, first: inputs, inputs: count });
            inputs += count;
        }
        let binds = folder.coders.len().checked_sub(1).ok_or(Fault::Broken)?;
        for _ in 0..binds {
            folder.binds.push((reader.number()? as usize, reader.number()? as usize));
        }
        let packed = inputs.checked_sub(binds).ok_or(Fault::Broken)?;
        folder.packed = if packed == 1 { (0..inputs).filter(|at| folder.binds.iter().all(|bind| bind.0 != *at)).collect() } else {
            (0..packed).map(|_| Ok(reader.number()? as usize)).collect::<Got<_>>()?
        };
        // Every input exactly once, every output but the last exactly once
        let mut all: Vec<usize> = folder.packed.iter().copied().chain(folder.binds.iter().map(|bind| bind.0)).collect();
        all.sort_unstable();
        let mut outputs: Vec<usize> = folder.binds.iter().map(|bind| bind.1).collect();
        outputs.sort_unstable();
        outputs.dedup();
        if !all.into_iter().eq(0..inputs) || outputs.len() != binds || outputs.iter().any(|&at| at >= folder.coders.len()) {
            return Err(Fault::Broken);
        }
        Ok(folder)
    }
    /// The coder whose output nobody takes
    fn last(&self) -> usize {
        (0..self.coders.len()).find(|at| self.binds.iter().all(|bind| bind.1 != *at)).unwrap_or(0)
    }
    fn size(&self) -> u64 {
        self.sizes.get(self.last()).copied().unwrap_or(0)
    }
    fn is_locked(&self) -> bool {
        self.coders.iter().any(|coder| coder.id == AES)
    }
    /// Does a method occur in it that we do not know?
    fn fault(&self) -> Option<Fault> {
        self.coders.iter().find_map(|coder| match (coder.id, coder.inputs) {
            (0 | 3..=0xa | 0x21 | 0x30101 | 0x30401 | 0x303_0103 | 0x303_0205 | 0x303_0401 | 0x303_0501 | 0x303_0701 | 0x303_0805 | 0x40108 | 0x40109 | 0x40202 | 0x4f7_1101 | AES, 1) | (0x303_011b, 4) => None,
            // Everything in this group is encryption.
            (id, _) if id >> 24 == 6 || id >> 16 == 0x6f1 => Some(Fault::Cipher),
            _ => Some(Fault::Method),
        })
    }
}
/// What stands at the front about the packed data
#[derive(Default)]
struct Streams {
    packed: Vec<(u64, u64)>,
    folders: Vec<Folder>,
}
impl Streams {
    fn read(reader: &mut Reader, file: &File) -> Got<Self> {
        let mut streams = Streams::default();
        let mut kind = reader.byte()?;
        if kind == 6 {
            let (start, count) = (reader.number()?, reader.count(reader.0.len() as u64)?);
            let mut at = start.checked_add(32).ok_or(Fault::Broken)?;
            loop {
                match reader.byte()? {
                    0 => break,
                    9 => for _ in 0..count {
                        let size = reader.number()?;
                        streams.packed.push((at, size));
                        at = at.checked_add(size).filter(|&at| at <= file.size).ok_or(Fault::Broken)?;
                    },
                    0xa => {
                        reader.sums(count)?;
                    }
                    _ => return Err(Fault::Broken),
                }
            }
            kind = reader.byte()?;
        }
        if kind == 7 {
            reader.expect(0xb)?;
            let count = reader.count(reader.0.len() as u64)?;
            // The list could also stand elsewhere, but nobody does that.
            reader.expect(0)?;
            let mut first = 0;
            for _ in 0..count {
                let mut folder = Folder::read(reader)?;
                folder.first = first;
                first += folder.packed.len();
                streams.folders.push(folder);
            }
            if first > streams.packed.len() {
                return Err(Fault::Broken);
            }
            reader.expect(0xc)?;
            for folder in &mut streams.folders {
                folder.sizes = (0..folder.coders.len()).map(|_| reader.number()).collect::<Got<_>>()?;
            }
            kind = reader.byte()?;
            if kind == 0xa {
                let sums = reader.sums(count)?;
                streams.folders.iter_mut().zip(sums).for_each(|(folder, sum)| folder.sum = sum);
                kind = reader.byte()?;
            }
            if kind != 0 {
                return Err(Fault::Broken);
            }
            streams.folders.iter_mut().for_each(|folder| folder.files = vec![(folder.size(), folder.sum)]);
            kind = reader.byte()?;
        }
        if kind == 8 {
            kind = reader.byte()?;
            if kind == 0xd {
                let mut all = 0u64;
                for folder in &mut streams.folders {
                    let count = reader.number()?;
                    all = all.saturating_add(count);
                    if all > MOST_ENTRIES {
                        return Err(Fault::Bomb);
                    }
                    if count != 1 {
                        folder.files = vec![(0, None); count as usize];
                    }
                }
                kind = reader.byte()?;
            }
            // Only the last size in each folder is left out.
            for folder in &mut streams.folders {
                let mut left = folder.size();
                if let Some((last, others)) = folder.files.split_last_mut() {
                    for one in others {
                        one.0 = if kind == 9 { reader.number()? } else { return Err(Fault::Broken) };
                        left = left.checked_sub(one.0).ok_or(Fault::Broken)?;
                    }
                    last.0 = left;
                }
            }
            if kind == 9 {
                kind = reader.byte()?;
            }
            while kind != 0 {
                if kind == 0xa {
                    // Here stand the sums that were not known for a whole folder yet.
                    let mut missing: Vec<&mut Option<u32>> = streams.folders.iter_mut().flat_map(|folder| {
                        let single = folder.files.len() == 1;
                        folder.files.iter_mut().map(|one| &mut one.1).filter(move |sum| !single || sum.is_none())
                    }).collect();
                    let sums = reader.sums(missing.len())?;
                    missing.iter_mut().zip(sums).for_each(|(to, sum)| **to = sum);
                } else {
                    let size = reader.number()?;
                    reader.bytes(size)?;
                }
                kind = reader.byte()?;
            }
            kind = reader.byte()?;
        }
        if kind == 0 { Ok(streams) } else { Err(Fault::Broken) }
    }
}
/// The password and the last key from it. To make one takes a while, and all folders usually share it.
struct Keys<'a> {
    password: Option<&'a [u8]>,
    last: Option<(Vec<u8>, Secret)>,
}
impl Keys<'_> {
    /// `settings`: how long to calculate, then salt and start value
    fn unlock<'b>(&mut self, input: Input<'b>, settings: &[u8]) -> Got<Cbc<'b>> {
        let first = *settings.first().ok_or(Fault::Broken)?;
        let (mut salt, mut start) = (&[][..], &[][..]);
        if first & 0xc0 != 0 {
            let second = *settings.get(1).ok_or(Fault::Broken)?;
            let size = usize::from((first >> 7) + (second >> 4));
            (salt, start) = settings[2..].split_at_checked(size).ok_or(Fault::Broken)?;
            start = start.get(..usize::from((first >> 6 & 1) + (second & 15))).ok_or(Fault::Broken)?;
        }
        let power = first & 0x3f;
        // The usual is 19. With more than 24 someone only wants to keep us busy.
        if power > 24 && power != 0x3f {
            return Err(Fault::Cipher);
        }
        let about = [&[power], salt].concat();
        if self.last.as_ref().is_none_or(|last| last.0 != about) {
            self.last = Some((about, crypt::seven(self.password.ok_or(Fault::Locked)?, salt, power)));
        }
        let (_, key) = self.last.as_ref().ok_or(Fault::Locked)?;
        let mut chain = [0; 16];
        chain[..start.len()].copy_from_slice(start);
        Ok(Cbc { input, aes: Aes::new(key), chain })
    }
}
/// What comes out of a coder, with everything in front of it. `depth` stops chains that bite their own tail.
fn open<'a>(file: &'a File, streams: &Streams, folder: &Folder, at: usize, keys: &mut Keys, depth: usize) -> Got<Box<dyn Stream + 'a>> {
    if depth > folder.coders.len() {
        return Err(Fault::Broken);
    }
    let (coder, size) = (&folder.coders[at], *folder.sizes.get(at).ok_or(Fault::Broken)?);
    let mut inputs = Vec::with_capacity(coder.inputs);
    for input in coder.first..coder.first + coder.inputs {
        inputs.push(if let Some(bind) = folder.binds.iter().find(|bind| bind.0 == input) {
            Input::new(Boxed(open(file, streams, folder, bind.1, keys, depth + 1)?))
        } else {
            let place = folder.packed.iter().position(|&one| one == input).ok_or(Fault::Broken)?;
            let &(at, size) = streams.packed.get(folder.first + place).ok_or(Fault::Broken)?;
            Input::new(file.piece(at, size)?)
        });
    }
    if coder.id == 0x303_011b {
        let inputs = inputs.try_into().map_err(|_| Fault::Broken)?;
        return Ok(Box::new(Bcj2::new(inputs, size)));
    }
    let input = inputs.pop().ok_or(Fault::Broken)?;
    let settings = &coder.settings[..];
    let kind = match coder.id {
        0 => return limited(Plain(input), size),
        0x21 => return limited(Chunks { input, lzma: Lzma2::new(*settings.first().ok_or(Fault::Broken)?, size)? }, size),
        0x30101 => return limited(Lzma::new(input, settings, size)?, size),
        0x30401 => return limited(ppmd::Seven::new(input, settings, size)?, size),
        0x40108 => return limited(Inflate::new(input, false)?, size),
        0x40109 => return limited(Inflate::new(input, true)?, size),
        0x40202 => return limited(bzip::Bzip::new(input), size),
        0x4f7_1101 => return limited(zstd::Zstd::new(input), size),
        AES => return limited(keys.unlock(input, settings)?, size),
        3 => Kind::Delta(usize::from(*settings.first().ok_or(Fault::Broken)?) + 1),
        4 | 0x303_0103 => Kind::X86,
        5 | 0x303_0205 => Kind::Ppc,
        6 | 0x303_0401 => Kind::Ia64,
        7 | 0x303_0501 => Kind::Arm,
        8 | 0x303_0701 => Kind::Thumb,
        9 | 0x303_0805 => Kind::Sparc,
        0xa => Kind::Arm64,
        _ => return Err(folder.fault().unwrap_or(Fault::Method)),
    };
    let start = if matches!(kind, Kind::Delta(_)) || settings.is_empty() { 0 } else { long(settings, 0)? };
    limited(Filtered { from: Box::new(Plain(input)), filter: Filter::new(kind, start) }, size)
}
/// Every coder says how much comes out of it. Encryption for example fills up to whole blocks.
fn limited<'a>(stream: impl Stream + 'a, size: u64) -> Got<Box<dyn Stream + 'a>> {
    Ok(Box::new(Limited { from: Input::new(stream), left: size }))
}
struct Boxed<'a>(Box<dyn Stream + 'a>);
impl Stream for Boxed<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        self.0.next(out)
    }
}
struct Chunks<'a> {
    input: Input<'a>,
    lzma: Lzma2,
}
impl Stream for Chunks<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        self.lzma.next(&mut self.input, out)
    }
}

/// The list of contents, unpacked
fn list(file: &File, keys: &mut Keys) -> Got<Vec<u8>> {
    let head = file.load(0, 32)?;
    if zip::sum(0, &head[12..]) != long(&head, 8)? {
        return Err(Fault::Broken);
    }
    let (at, size) = (huge(&head, 12)?, huge(&head, 20)?);
    if size == 0 {
        return Ok(Vec::new());
    }
    // The list stands at the very end. If that is missing, the archive was cut off.
    let data = file.load(at.checked_add(32).ok_or(Fault::Broken)?, if size > MOST_LIST { return Err(Fault::Memory) } else { size })?;
    if zip::sum(0, &data) != long(&head, 28)? {
        return Err(Fault::Broken);
    }
    let mut data = data;
    // Usually the list is packed itself, rarely more than once.
    for _ in 0..4 {
        if data.first() != Some(&0x17) {
            return Ok(data);
        }
        let streams = Streams::read(&mut Reader(&data[1..]), file)?;
        let [folder] = &streams.folders[..] else { return Err(Fault::Broken) };
        if let Some(fault) = folder.fault() {
            return Err(fault);
        }
        if folder.is_locked() && keys.password.is_none() {
            return Err(Fault::LockedNames);
        }
        if folder.size() > MOST_LIST {
            return Err(Fault::Memory);
        }
        let (mut plain, mut sum) = (Vec::new(), 0);
        let done = open(file, &streams, folder, folder.last(), keys, 0).and_then(|mut stream| drain(&mut *stream, &mut |part| {
            sum = zip::sum(sum, part);
            plain.extend_from_slice(part);
            Ok(())
        })).and_then(|()| if folder.sum.is_some_and(|wanted| wanted != sum) { Err(Fault::Broken) } else { Ok(()) });
        match done {
            // The format has no check for the password alone. The list itself was fine until here, so it is the password.
            Err(Fault::Broken | Fault::Memory) if folder.is_locked() => return Err(Fault::Wrong),
            done => done?,
        }
        data = plain;
    }
    Err(Fault::Broken)
}
/// All entries in their order. `true`: it has data in a folder.
fn entries(reader: &mut Reader) -> Got<Vec<(Entry, bool)>> {
    let count = reader.count(MOST_ENTRIES)?;
    let (mut empty, mut is_file, mut anti) = (vec![false; count], Vec::new(), Vec::new());
    let (mut names, mut times, mut attributes) = (Vec::<String>::new(), vec![Time::None; count], vec![0u32; count]);
    loop {
        let kind = reader.byte()?;
        if kind == 0 {
            break;
        }
        let size = reader.number()?;
        let mut reader = Reader(reader.bytes(size)?);
        let without = empty.iter().filter(|&&empty| empty).count();
        match kind {
            0xe => empty = reader.flags(count)?,
            0xf => is_file = reader.flags(without)?,
            0x10 => anti = reader.flags(without)?,
            0x11 => {
                reader.expect(0)?;
                let units: Vec<u16> = reader.0.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
                names = units.split(|&unit| unit == 0).take(count).map(String::from_utf16_lossy).collect();
            }
            0x14 => {
                let there = reader.flags_or_all(count)?;
                reader.expect(0)?;
                for (time, _) in times.iter_mut().zip(there).filter(|one| one.1) {
                    *time = Time::Full(huge(reader.bytes(8)?, 0)?);
                }
            }
            0x15 => {
                let there = reader.flags_or_all(count)?;
                reader.expect(0)?;
                for (value, _) in attributes.iter_mut().zip(there).filter(|one| one.1) {
                    *value = long(reader.bytes(4)?, 0)?;
                }
            }
            _ => {}
        }
    }
    if names.len() != count {
        return Err(Fault::Broken);
    }
    let mut without = 0;
    let mut all = Vec::with_capacity(count);
    for (at, name) in names.iter().enumerate() {
        let (mut folder, mut skip) = (false, false);
        if empty[at] {
            (folder, skip) = (!is_file.get(without).copied().unwrap_or(false), anti.get(without).copied().unwrap_or(false));
            without += 1;
        }
        // Such an entry says that something is to be deleted when unpacking. We never do that.
        if skip {
            continue;
        }
        // Links come from Windows (bit 10) or from Unix, then its rights stand in the upper half.
        let link = attributes[at] & 0x400 != 0 || attributes[at] & 0x8000 != 0 && attributes[at] >> 28 == 10;
        all.push((Entry::new(name, folder, Some(0), times[at]).with(link.then_some(Fault::Link)), !empty[at]));
    }
    Ok(all)
}
pub fn unpack(file: &File, password: Option<&[u8]>, out: &mut Out) -> Got {
    let mut keys = Keys { password, last: None };
    let data = list(file, &mut keys)?;
    let (mut streams, mut all) = (Streams::default(), Vec::new());
    if !data.is_empty() {
        let mut reader = Reader(&data);
        reader.expect(1)?;
        loop {
            match reader.byte()? {
                0 => break,
                // Notes on the archive, which nobody writes
                2 => while reader.byte()? != 0 {
                    let size = reader.number()?;
                    reader.bytes(size)?;
                },
                4 => streams = Streams::read(&mut reader, file)?,
                5 => all = entries(&mut reader)?,
                _ => return Err(Fault::Method),
            }
        }
    }
    if streams.folders.iter().any(|folder| folder.is_locked() && folder.fault().is_none()) && password.is_none() {
        return Err(Fault::Locked);
    }
    // To which folder each file belongs, and where in it
    let mut places = streams.folders.iter().enumerate().flat_map(|(at, folder)| {
        folder.files.iter().scan(0, move |start, &(size, sum)| {
            let place = (at, *start, size, sum);
            *start += size;
            Some(place)
        })
    });
    let mut list = Vec::with_capacity(all.len());
    for (mut entry, has_data) in all {
        let place = if has_data { Some(places.next().ok_or(Fault::Broken)?) } else { None };
        if let Some((folder, _, size, _)) = place {
            entry.size = Some(size);
            entry = entry.with(streams.folders[folder].fault());
        }
        list.push((entry, place));
    }
    let bytes = list.iter().filter(|one| one.0.fault.is_none()).try_fold(0u64, |sum, one| sum.checked_add(one.0.size.unwrap_or(0))).ok_or(Fault::Broken)?;
    out.begin(Some(Total { entries: list.len() as u64, bytes }))?;
    // One open stream: the next file usually follows in the same one.
    let (mut now, mut proven) = (None::<(usize, Got<Input>)>, false);
    for (entry, place) in &list {
        let Some(&(at, start, size, wanted)) = place.as_ref().filter(|_| entry.fault.is_none()) else {
            out.add(entry, |_| Ok(()))?.ok();
            continue;
        };
        let folder = &streams.folders[at];
        if now.as_ref().is_none_or(|now| now.0 != at) {
            now = Some((at, open(file, &streams, folder, folder.last(), &mut keys, 0).map(|stream| Input::new(Boxed(stream)))));
        }
        let done = out.add(entry, |put| {
            let input = now.as_mut().ok_or(Fault::Broken)?.1.as_mut().map_err(|fault| *fault)?;
            let mut sum = 0;
            take(input, start, size, &mut |part| {
                sum = zip::sum(sum, part);
                put(part)
            })?;
            if wanted.is_none_or(|wanted| wanted == sum) { Ok(()) } else { Err(Fault::Broken) }
        })?;
        if folder.is_locked() {
            match done {
                Ok(()) => proven |= size > 0,
                // Nothing was right yet, then it is the password as good as always.
                Err(Fault::Broken | Fault::Memory) if !proven => return Err(Fault::Wrong),
                _ => {}
            }
        }
    }
    Ok(())
}
