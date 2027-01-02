// SPDX-License-Identifier: GPL-2.0-or-later
//! ZIP with everything that occurs in it. [`zip`] alone knows only the two most common ways to pack and no password.
use super::{crypt::{Old, WinZip}, lzma::Lzma, *};
use crate::{deflate::Inflate, zip::Item};
use alloc::boxed::Box;

/// Which method it is in the end, and why it does not work
fn method(item: &Item) -> (u16, Option<Fault>) {
    let method = item.aes.map_or(item.method, |aes| aes.2);
    (method, match item.fault {
        Some(Fault::Name) => Some(Fault::Name),
        // Bits 6 and 13: the strong encryption of PKWARE, closed and hardly in use
        _ if item.flags & 0x2040 != 0 || item.method == 99 && item.aes.is_none_or(|aes| !(1..=3).contains(&aes.1)) => Some(Fault::Cipher),
        _ if !matches!(method, 0 | 8 | 9 | 12 | 14 | 93 | 95) => Some(Fault::Method),
        Some(Fault::Broken) => Some(Fault::Broken),
        _ => None,
    })
}
fn stream<'a>(file: &'a File, item: &Item, password: Option<&[u8]>) -> Got<Box<dyn Stream + 'a>> {
    let at = file.with(|source| zip::data_at(source, item))?;
    let mut input = Input::new(file.piece(at, item.packed)?);
    if item.flags & 1 != 0 {
        let password = password.ok_or(Fault::Locked)?;
        input = match item.aes {
            Some((_, strength, _)) => Input::new(WinZip::new(input, password, strength, item.packed)?),
            // If the sum was not known yet at the front, the time stands in for it.
            None => Input::new(Old::new(input, password, if item.flags & 8 != 0 { (item.time >> 8) as u8 } else { (item.sum >> 24) as u8 })?),
        };
    }
    Ok(match method(item).0 {
        0 => Box::new(Plain(input)),
        8 | 9 => Box::new(Inflate::new(input, item.method == 9 || item.aes.is_some_and(|aes| aes.2 == 9))?),
        12 => Box::new(bzip::Bzip::new(input)),
        14 => {
            let [_, _, a, b] = input.take()?;
            let settings = input.take_all(u16::from_le_bytes([a, b]).into())?;
            Box::new(Lzma::new(input, &settings, item.size)?)
        }
        93 => Box::new(zstd::Zstd::new(input)),
        95 => Box::new(xz::Xz::new(input)),
        _ => return Err(Fault::Method),
    })
}
/// As it is
pub struct Plain<'a>(pub Input<'a>);
impl Stream for Plain<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        self.0.pass(u64::MAX, out).map(|_| ())
    }
}
pub fn unpack(file: &File, password: Option<&[u8]>, out: &mut Out) -> Got {
    let items = file.with(zip::list)?;
    let faults: Vec<Option<Fault>> = items.iter().map(|item| method(item).1).collect();
    let is_locked = |at: usize| items[at].flags & 1 != 0 && faults[at].is_none() && !items[at].folder;
    let mut spelled = password.map(crypt::spelled).unwrap_or_default();
    if let Some(at) = (0..items.len()).find(|&at| is_locked(at)) {
        password.ok_or(Fault::Locked)?;
        // Better to learn now that the password does not fit than after the first large file.
        while let Some(one) = spelled.first() {
            match stream(file, &items[at], Some(one)) {
                Err(Fault::Wrong) => drop(spelled.remove(0)),
                Err(fault @ Fault::Disk(_)) => return Err(fault),
                _ => break,
            }
        }
        if spelled.is_empty() {
            return Err(Fault::Wrong);
        }
    }
    let password = spelled.first().map(|one| &one[..]);
    let bytes = items.iter().zip(&faults).filter(|one| one.1.is_none()).try_fold(0u64, |sum, one| sum.checked_add(one.0.size)).ok_or(Fault::Broken)?;
    out.begin(Some(Total { entries: items.len() as u64, bytes }))?;
    // Did the password fit somewhere already?
    let mut proven = false;
    for (at, item) in items.iter().enumerate() {
        let entry = Entry { name: item.name.clone(), folder: item.folder, size: Some(item.size), time: Time::Dos(item.time), fault: faults[at] };
        let done = out.add(&entry, |put| {
            let (mut sum, mut stream) = (0, stream(file, item, password)?);
            let mut input = Limited { from: Input::new(Whole(&mut *stream)), left: item.size };
            drain(&mut input, &mut |part| {
                sum = zip::sum(sum, part);
                put(part)
            })?;
            // More than announced? And only when everything is read, the sum of AES is checked.
            if !input.from.is_empty()? {
                return Err(Fault::Bomb);
            }
            // The second version of AES leaves the sum out, it would tell something about the content.
            if sum == item.sum || item.aes.is_some_and(|aes| aes.0 == 2) { Ok(()) } else { Err(Fault::Broken) }
        })?;
        if is_locked(at) {
            match done {
                Ok(()) => proven = true,
                Err(Fault::Broken | Fault::Bomb | Fault::Wrong) if !proven && item.aes.is_none() => return Err(Fault::Wrong),
                _ => {}
            }
        }
    }
    Ok(())
}
/// Only so that a borrowed stream can be read as an input
struct Whole<'a, 'b>(&'a mut (dyn Stream + 'b));
impl Stream for Whole<'_, '_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        self.0.next(out)
    }
}
