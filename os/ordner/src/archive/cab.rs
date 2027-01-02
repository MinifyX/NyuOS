// SPDX-License-Identifier: GPL-2.0-or-later
//! Cabinet files of Windows, after Microsoft's open description (MS-CAB). The blocks themselves are unpacked by [`cabinet`].
use super::*;
use crate::cabinet::{checksum, Unpacker};

/// One after the other, all blocks of a folder
struct Blocks<'a, 's> {
    file: &'a File<'s>,
    at: u64,
    left: u16,
    /// So many bytes stand in front of each block for others.
    extra: u64,
    unpacker: Unpacker,
}
impl Stream for Blocks<'_, '_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let from = out.len();
        while self.left > 0 && out.len() == from {
            let head = self.file.load(self.at, 8 + self.extra)?;
            let (sum, length, size) = (long(&head, 0)?, word(&head, 4)?, word(&head, 6)?);
            let data = self.file.load(self.at + head.len() as u64, length.into())?;
            // Some packers leave the sum out.
            if sum != 0 && sum != checksum(&head[4..], checksum(&data, 0)) {
                return Err(Fault::Broken);
            }
            // A block that ends in the next archive has no size yet.
            if size == 0 {
                return Err(Fault::Part);
            }
            out.extend_from_slice(self.unpacker.block(&data, size.into()).ok_or(Fault::Broken)?);
            self.at += head.len() as u64 + data.len() as u64;
            self.left -= 1;
        }
        Ok(())
    }
}
struct Item {
    entry: Entry,
    folder: u16,
    at: u64,
    size: u64,
}
pub fn unpack(file: &File, out: &mut Out) -> Got {
    let head = file.load(0, 36)?;
    let (folders, files, flags) = (word(&head, 26)?, word(&head, 28)?, word(&head, 30)?);
    let (mut at, mut extra, mut each) = (36, 0, 0);
    if flags & 4 != 0 {
        let more = file.load(36, 4)?;
        (extra, each) = (u64::from(more[3]), u64::from(more[2]));
        at += 4 + u64::from(word(&more, 0)?);
    }
    // Names of the archives before and after this one, two texts for each
    for _ in 0..2 * ((flags & 1) + (flags >> 1 & 1)) {
        let text = file.load(at, (file.size - at.min(file.size)).min(257))?;
        at += text.iter().position(|&byte| byte == 0).ok_or(Fault::Broken)? as u64 + 1;
    }
    let list = file.load(at, u64::from(folders) * (8 + each))?;
    let list: Vec<&[u8]> = list.chunks_exact(8 + each as usize).collect();
    let (mut at, mut items) = (u64::from(long(&head, 16)?), Vec::with_capacity(files.into()));
    for _ in 0..files {
        let data = file.load(at, (file.size - at.min(file.size)).min(16 + 257))?;
        let (size, start, folder) = (long(&data, 0)?, long(&data, 4)?, word(&data, 8)?);
        let (date, clock, attributes) = (word(&data, 10)?, word(&data, 12)?, word(&data, 14)?);
        let raw = &data[16..][..data[16..].iter().position(|&byte| byte == 0).ok_or(Fault::Broken)?];
        at += 17 + raw.len() as u64;
        let name = if attributes & 0x80 != 0 { String::from_utf8_lossy(raw).into_owned() } else { words(raw) };
        let fault = match folder {
            // Begins in the archive before this one or goes on in the next
            0xfffd.. => Some(Fault::Part),
            _ => None,
        };
        let time = Time::Dos(u32::from(date) << 16 | u32::from(clock));
        items.push(Item { entry: Entry::new(&name, false, Some(size.into()), time).with(fault), folder, at: start.into(), size: size.into() });
    }
    let methods = list.iter().map(|folder| Ok(Unpacker::new(word(folder, 6)?).is_some())).collect::<Got<Vec<bool>>>()?;
    for item in items.iter_mut().filter(|item| item.entry.fault.is_none()) {
        item.entry.fault = match methods.get(usize::from(item.folder)) {
            Some(true) => None,
            Some(false) => Some(Fault::Method),
            None => return Err(Fault::Broken),
        };
    }
    items.sort_by_key(|item| (item.folder, item.at));
    let good = || items.iter().filter(|item| item.entry.fault.is_none());
    // Nobody lays two files over each other, except to make much out of little.
    if good().zip(good().skip(1)).any(|(a, b)| a.folder == b.folder && a.at + a.size > b.at) {
        return Err(Fault::Bomb);
    }
    out.begin(Some(Total { entries: items.len() as u64, bytes: good().map(|item| item.size).sum() }))?;
    let mut now: Option<(u16, Input)> = None;
    for item in &items {
        if item.entry.fault.is_none() && now.as_ref().is_none_or(|now| now.0 != item.folder) {
            let folder = list[usize::from(item.folder)];
            let unpacker = Unpacker::new(word(folder, 6)?).ok_or(Fault::Method)?;
            now = Some((item.folder, Input::new(Blocks { file, at: long(folder, 0)?.into(), left: word(folder, 4)?, extra, unpacker })));
        }
        out.add(&item.entry, |put| {
            let (_, input) = now.as_mut().ok_or(Fault::Broken)?;
            take(input, item.at, item.size, put)
        })?.ok();
    }
    Ok(())
}
/// Passes on `size` bytes from this place in the stream, what lies before is left out.
pub fn take(input: &mut Input, at: u64, size: u64, put: &mut dyn FnMut(&[u8]) -> Got) -> Got {
    input.drop(at.checked_sub(input.count).ok_or(Fault::Broken)?)?;
    let (mut left, mut part) = (size, Vec::new());
    while left > 0 {
        part.clear();
        if !input.pass(left.min(PIECE as u64), &mut part)? {
            return Err(Fault::Broken);
        }
        left -= part.len() as u64;
        put(&part)?;
    }
    Ok(())
}
