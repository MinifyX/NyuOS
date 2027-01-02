// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-2-Clause
//! RAR 2.9 to 7, only unpacking. After the public description of the format and the two readers of libarchive, which stand under this
//! license:
//!
//! Copyright (c) 2003-2007 Tim Kientzle
//! Copyright (c) 2011 Andres Mejia
//! Copyright (c) 2018 Grzegorz Antoniak (http://antoniak.org)
//! All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following
//! conditions are met:
//! 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer
//!    in the documentation and/or other materials provided with the distribution.
//!
//! THIS SOFTWARE IS PROVIDED BY THE AUTHOR(S) ``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
//! IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE AUTHOR(S) BE
//! LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
//! PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
//! THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF
//! THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
use super::{crypt::{self, Blake, Cbc, Keys5}, iso::{Part, Spread}, pkzip::Plain, rar_new, rar_old, *};
use alloc::{boxed::Box, vec};
use krypto::{aes::{Aes, Block}, Secret};

const OLD: &[u8] = b"Rar!\x1a\x07\0";
const NEW: &[u8] = b"Rar!\x1a\x07\x01\0";
pub fn is_head(head: &[u8]) -> bool {
    head.starts_with(OLD) || head.starts_with(NEW)
}
/// A header is never larger than this.
const MOST_HEAD: u64 = 2 << 20;

#[derive(Clone, PartialEq)]
enum Lock {
    /// RAR 3 and 4: AES-128, the salt
    Old([u8; 8]),
    /// RAR 5: how long to calculate, salt, start, something to check the password with, and whether the sums depend on it too
    New { power: u8, salt: [u8; 16], start: Block, check: Option<[u8; 8]>, sums: bool },
    Other,
}
struct Member {
    entry: Entry,
    parts: Vec<Part>,
    /// Packed in a way we can read: 0 as it is, 29 or 50 and up
    version: u8,
    reach: u64,
    solid: bool,
    sum: Option<u32>,
    hash: Option<[u8; 32]>,
    lock: Option<Lock>,
    /// It continues in the next part of the archive.
    open: bool,
}
struct Keys<'a> {
    password: Option<&'a [u8]>,
    old: Option<([u8; 8], Secret)>,
    new: Vec<(u8, [u8; 16], Keys5)>,
}
impl Keys<'_> {
    fn old(&mut self, salt: [u8; 8]) -> Got<(Aes, Block)> {
        if self.old.as_ref().is_none_or(|old| old.0 != salt) {
            self.old = Some((salt, crypt::rar(self.password.ok_or(Fault::Locked)?, &salt)));
        }
        let (_, key) = self.old.as_ref().ok_or(Fault::Locked)?;
        let (key, start) = key.split_first_chunk::<16>().ok_or(Fault::Broken)?;
        Ok((Aes::new(key), *start.first_chunk().ok_or(Fault::Broken)?))
    }
    fn new(&mut self, power: u8, salt: [u8; 16], check: Option<[u8; 8]>) -> Got<&Keys5> {
        let at = match self.new.iter().position(|one| one.0 == power && one.1 == salt) {
            Some(at) => at,
            None => {
                // The usual is 15. With more than 24 someone only wants to keep us busy.
                if power > 24 {
                    return Err(Fault::Cipher);
                }
                let keys = Keys5::new(self.password.ok_or(Fault::Locked)?, &salt, 1 << power);
                if self.new.len() >= 4 {
                    self.new.remove(0);
                }
                self.new.push((power, salt, keys));
                self.new.len() - 1
            }
        };
        let keys = &self.new[at].2;
        if check.is_some_and(|check| check != keys.check) { Err(Fault::Wrong) } else { Ok(keys) }
    }
}

/// The fields of a header one after the other
struct Fields<'a>(&'a [u8]);
impl<'a> Fields<'a> {
    fn bytes(&mut self, size: u64) -> Got<&'a [u8]> {
        let (now, rest) = usize::try_from(size).ok().and_then(|size| self.0.split_at_checked(size)).ok_or(Fault::Broken)?;
        self.0 = rest;
        Ok(now)
    }
    fn array<const N: usize>(&mut self) -> Got<[u8; N]> {
        self.bytes(N as u64)?.try_into().map_err(|_| Fault::Broken)
    }
    fn byte(&mut self) -> Got<u8> {
        Ok(self.array::<1>()?[0])
    }
    fn word(&mut self) -> Got<u16> {
        self.array().map(u16::from_le_bytes)
    }
    fn long(&mut self) -> Got<u32> {
        self.array().map(u32::from_le_bytes)
    }
    /// Seven bits in each byte, the lowest come first.
    fn number(&mut self) -> Got<u64> {
        let mut value = 0;
        for at in 0..10 {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f).checked_shl(7 * at).unwrap_or(0);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Fault::Broken)
    }
    /// Password check of RAR 5: it counts only if its own sum is right.
    fn check(&mut self) -> Got<Option<[u8; 8]>> {
        let (check, sum) = (self.array::<8>()?, self.array::<4>()?);
        Ok((crypt::short_sum(&check) == sum).then_some(check))
    }
}
/// What was found in all parts together
#[derive(Default)]
struct Found {
    members: Vec<Member>,
    /// Something is missing at the front or at the end.
    missing: bool,
}
impl Found {
    /// Adds what a header says. `before`: it is the rest of the file that came last.
    fn add(&mut self, member: Member, before: bool) -> Got {
        if !before {
            if self.members.len() as u64 >= MOST_ENTRIES {
                return Err(Fault::Bomb);
            }
            self.members.push(member);
            return Ok(());
        }
        match self.members.last_mut() {
            Some(last) if last.open && last.entry.name == member.entry.name => {
                last.parts.extend(member.parts);
                // The sum over everything stands in the last one.
                (last.sum, last.hash, last.open) = (member.sum, member.hash, member.open);
            }
            // The start is in a part that we do not have.
            _ => {
                self.missing = true;
                let fault = Some(Fault::Part);
                self.members.push(Member { entry: Entry { fault, ..member.entry }, open: false, ..member });
            }
        }
        Ok(())
    }
}

/// A date from the tenth of microseconds since 1601 or from seconds since 1970
fn dos(time: u32) -> Time {
    if time == 0 { Time::None } else { Time::Dos(time) }
}
/// The name in RAR 3 and 4: after the old one there is often one in Unicode, which only says what is different.
fn old_name(raw: &[u8], unicode: bool) -> String {
    let Some(end) = raw.iter().position(|&byte| byte == 0).filter(|_| unicode) else { return words(raw) };
    let (old, mut rest) = (&raw[..end], raw[end + 1..].iter().copied());
    let high = u16::from(rest.next().unwrap_or(0)) << 8;
    let (mut units, mut flags, mut left) = (Vec::<u16>::new(), 0u8, 0);
    let plain = |at: usize| u16::from(old.get(at).copied().unwrap_or(0));
    while units.len() < 0x1000 {
        if left == 0 {
            let Some(next) = rest.next() else { break };
            (flags, left) = (next, 4);
        }
        let Some(next) = rest.next() else { break };
        match flags >> 6 {
            0 => units.push(next.into()),
            1 => units.push(u16::from(next) | high),
            2 => units.push(u16::from(next) | u16::from(rest.next().unwrap_or(0)) << 8),
            _ => {
                let shift = if next & 0x80 != 0 { rest.next() } else { None };
                for _ in 0..(next & 0x7f) + 2 {
                    let letter = plain(units.len());
                    units.push(shift.map_or(letter, |shift| letter.wrapping_add(shift.into()) & 0xff | high));
                }
            }
        }
        (flags, left) = (flags << 2, left - 1);
    }
    String::from_utf16_lossy(&units)
}
/// Reads all headers of one part. `true`: another one follows.
fn old_list(file: &File, mut at: u64, end: u64, keys: &mut Keys, found: &mut Found) -> Got<bool> {
    at += OLD.len() as u64;
    let (mut locked, mut volume) = (false, false);
    while at + 7 <= end {
        // With an encrypted list each header has its own salt in front.
        let (mut head, mut next);
        if locked {
            if keys.password.is_none() {
                return Err(Fault::LockedNames);
            }
            let salt = file.load(at, 8)?.try_into().map_err(|_| Fault::Broken)?;
            let (aes, mut chain) = keys.old(salt)?;
            head = file.load(at + 8, 16)?;
            aes.cbc_decrypt(&mut chain, &mut head);
            let size = u64::from(word(&head, 5)?).max(7).next_multiple_of(16);
            // Who knows a wrong password sees only noise here.
            let mut rest = file.load(at + 24, size - 16).map_err(|fault| if found.members.is_empty() { Fault::Wrong } else { fault })?;
            aes.cbc_decrypt(&mut chain, &mut rest);
            head.extend(rest);
            next = at + 8 + size;
        } else {
            head = file.load(at, 7)?;
            let size = u64::from(word(&head, 5)?).max(7);
            head.extend(file.load(at + 7, size - 7)?);
            next = at + size;
        }
        let size = usize::from(word(&head, 5)?).max(7);
        if zip::sum(0, &head[2..size]) as u16 != word(&head, 0)? {
            return Err(if locked && found.members.is_empty() { Fault::Wrong } else { Fault::Broken });
        }
        let mut fields = Fields(&head[2..size]);
        let (kind, flags, _) = (fields.byte()?, fields.word()?, fields.word()?);
        match kind {
            0x73 => (volume, locked) = (flags & 1 != 0, flags & 0x80 != 0),
            0x74 | 0x7a => {
                let (mut packed, mut size) = (u64::from(fields.long()?), u64::from(fields.long()?));
                let (host, sum, time, version, method) = (fields.byte()?, fields.long()?, fields.long()?, fields.byte()?, fields.byte()?);
                let (length, attributes) = (fields.word()?, fields.long()?);
                if flags & 0x100 != 0 {
                    packed |= u64::from(fields.long()?) << 32;
                    size |= u64::from(fields.long()?) << 32;
                }
                let data = next;
                next = next.checked_add(packed).filter(|&next| next <= end).ok_or(Fault::Broken)?;
                let name = old_name(fields.bytes(length.into())?, flags & 0x200 != 0);
                let salt = if flags & 0x400 != 0 { Some(fields.array()?) } else { None };
                if kind == 0x74 {
                    let folder = flags & 0xe0 == 0xe0 || version < 20 && attributes & 0x10 != 0;
                    let link = matches!(host, 3 | 4 | 5) && attributes >> 12 == 10;
                    let fault = if link { Some(Fault::Link) } else if flags & 4 != 0 && salt.is_none() { Some(Fault::Cipher) } else if method != 0x30 && !matches!(version, 29..=36) { Some(Fault::Method) } else { None };
                    let lock = (flags & 4 != 0).then(|| salt.map_or(Lock::Other, Lock::Old));
                    found.add(Member { entry: Entry::new(&name, folder, Some(size), dos(time)).with(fault.filter(|_| !folder)), parts: vec![Part { at: Some(data), size: packed }], version: if method == 0x30 { 0 } else { 29 },
                        reach: 0, solid: flags & 0x10 != 0, sum: Some(sum), hash: None, lock, open: flags & 2 != 0 }, flags & 1 != 0)?;
                }
            }
            0x7b => return Ok(flags & 1 != 0),
            // What we do not know says itself how much data follow.
            _ => if flags & 0x8000 != 0 {
                next = next.checked_add(fields.long()?.into()).filter(|&next| next <= end).ok_or(Fault::Broken)?;
            },
        }
        at = next;
    }
    Ok(volume && found.members.last().is_some_and(|last| last.open))
}
fn new_list(file: &File, mut at: u64, end: u64, keys: &mut Keys, found: &mut Found) -> Got<bool> {
    at += NEW.len() as u64;
    let mut lock = None::<(u8, [u8; 16], Option<[u8; 8]>)>;
    while at < end {
        let (mut head, mut next);
        if let Some((power, salt, check)) = lock {
            if keys.password.is_none() {
                return Err(Fault::LockedNames);
            }
            let noise = |fault| if found.members.is_empty() && check.is_none() { Fault::Wrong } else { fault };
            let aes = Aes::new(&keys.new(power, salt, check)?.key);
            let mut chain: Block = file.load(at, 16)?.try_into().map_err(|_| Fault::Broken)?;
            head = file.load(at + 16, 16)?;
            aes.cbc_decrypt(&mut chain, &mut head);
            let size = head_size(&head).map_err(noise)?.next_multiple_of(16);
            let mut rest = file.load(at + 32, size - 16).map_err(noise)?;
            aes.cbc_decrypt(&mut chain, &mut rest);
            head.extend(rest);
            next = at + 16 + size;
        } else {
            head = file.load(at, (end - at).min(7))?;
            let size = head_size(&head)?;
            head = file.load(at, size)?;
            next = at + size;
        }
        let size = head_size(&head)? as usize;
        if zip::sum(0, &head[4..size]) != long(&head, 0)? {
            return Err(if lock.is_some_and(|lock| lock.2.is_none()) && found.members.is_empty() { Fault::Wrong } else { Fault::Broken });
        }
        let mut fields = Fields(&head[4..size]);
        let (_, kind, flags) = (fields.number()?, fields.number()?, fields.number()?);
        let more = if flags & 1 != 0 { fields.number()? } else { 0 };
        let packed = if flags & 2 != 0 { fields.number()? } else { 0 };
        let (data, extra) = (next, fields.0.len().checked_sub(more as usize).ok_or(Fault::Broken)?);
        next = next.checked_add(packed).filter(|&next| next <= end).ok_or(Fault::Broken)?;
        let mut extra = Fields(&fields.0[extra..]);
        match kind {
            2 => {
                let about = fields.number()?;
                let size = Some(fields.number()?).filter(|_| about & 8 == 0);
                fields.number()?; // Attributes
                let mut time = if about & 2 != 0 { Time::unix(fields.long()?.into()) } else { Time::None };
                let sum = if about & 4 != 0 { Some(fields.long()?) } else { None };
                let (how, _, length) = (fields.number()?, fields.number()?, fields.number()?);
                let name = String::from_utf8_lossy(fields.bytes(length)?);
                let (mut fault, mut hash, mut lock) = (None, None, None);
                while !extra.0.is_empty() {
                    let size = extra.number()?;
                    let mut record = Fields(extra.bytes(size)?);
                    match record.number()? {
                        1 => {
                            let version = record.number()?;
                            lock = Some(if version == 0 {
                                let flags = record.number()?;
                                let (power, salt, start) = (record.byte()?, record.array()?, record.array()?);
                                Lock::New { power, salt, start, check: if flags & 1 != 0 { record.check()? } else { None }, sums: flags & 2 != 0 }
                            } else {
                                fault = Some(Fault::Cipher);
                                Lock::Other
                            });
                        }
                        2 => if record.number()? == 0 {
                            hash = Some(record.array()?);
                        },
                        3 => {
                            let flags = record.number()?;
                            if flags & 2 != 0 {
                                time = if flags & 1 == 0 { Time::Full(huge(&record.array::<8>()?, 0)?) } else { Time::unix(record.long()?.into()) };
                            }
                        }
                        5 => fault = Some(Fault::Link),
                        _ => {}
                    }
                }
                let (version, method) = (how & 0x3f, how >> 7 & 7);
                let base = (128 << 10) << (how >> 10 & if version == 0 { 15 } else { 31 }).min(40);
                let reach = if version == 0 { base } else { base + base / 32 * (how >> 15 & 31) };
                if method > 0 && version > 1 {
                    fault = Some(Fault::Method);
                }
                let folder = about & 1 != 0;
                let version = if method == 0 { 0 } else if version == 1 && how & 0x10_0000 == 0 { 70 } else { 50 };
                found.add(Member { entry: Entry::new(&name, folder, size, time).with(fault), parts: vec![Part { at: Some(data), size: packed }], version, reach, solid: how & 0x40 != 0, sum, hash, lock, open: flags & 0x10 != 0 },
                    flags & 8 != 0)?;
            }
            4 => {
                if fields.number()? != 0 {
                    return Err(Fault::Cipher);
                }
                let flags = fields.number()?;
                let (power, salt) = (fields.byte()?, fields.array()?);
                lock = Some((power, salt, if flags & 1 != 0 { fields.check()? } else { None }));
            }
            5 => return Ok(fields.number()? & 1 != 0),
            _ => {}
        }
        at = next;
    }
    Ok(found.members.last().is_some_and(|last| last.open))
}
/// How large a header of RAR 5 is altogether
fn head_size(head: &[u8]) -> Got<u64> {
    let mut fields = Fields(head.get(4..).ok_or(Fault::Broken)?);
    let (before, size) = (fields.0.len(), fields.number()?);
    let size = size + 4 + (before - fields.0.len()) as u64;
    if (7..=MOST_HEAD).contains(&size) { Ok(size) } else { Err(Fault::Broken) }
}

pub fn unpack(file: &File, help: Help, out: &mut Out) -> Got {
    let (mut keys, mut found) = (Keys { password: help.password, old: None, new: Vec::new() }, Found::default());
    let starts: Vec<u64> = [0].into_iter().chain(help.parts.iter().copied()).collect();
    let mut more = false;
    for (at, &start) in starts.iter().enumerate() {
        let end = starts.get(at + 1).copied().unwrap_or(file.size);
        let head = file.load(start, 8.min(end.saturating_sub(start)))?;
        more = if head.starts_with(NEW) { new_list(file, start, end, &mut keys, &mut found)? } else if head.starts_with(OLD) { old_list(file, start, end, &mut keys, &mut found)? } else { return Err(Fault::Broken) };
        // What lies next to it with a fitting name does not belong to it.
        if !more {
            break;
        }
    }
    found.missing |= more;
    for member in &mut found.members {
        if member.open {
            member.entry.fault = member.entry.fault.or(Some(Fault::Part));
        }
    }
    let members = &found.members;
    let is_locked = |member: &Member| member.entry.fault.is_none() && member.lock.is_some();
    if let Some(first) = members.iter().find(|member| is_locked(member)) {
        if keys.password.is_none() {
            return Err(Fault::Locked);
        }
        if let Some(Lock::New { power, salt, check, .. }) = first.lock {
            keys.new(power, salt, check)?;
        }
    }
    let good = || members.iter().filter(|member| member.entry.fault.is_none());
    let bytes = good().try_fold(0u64, |sum, member| sum.checked_add(member.entry.size?));
    out.begin(bytes.map(|bytes| Total { entries: members.len() as u64, bytes }))?;
    // No repetition goes back further than there are data.
    let all = members.iter().try_fold(0u64, |sum, member| sum.checked_add(member.entry.size?)).unwrap_or(u64::MAX);
    let reach = members.iter().map(|member| member.reach).max().unwrap_or(0).min(all);
    let (mut old, mut new) = (None, None);
    // In a solid archive a file builds on the ones before. Is one of them lost, so are all behind it.
    let (mut lost, mut proven) = (None::<Fault>, false);
    for (at, member) in members.iter().enumerate() {
        if member.entry.folder {
            out.add(&member.entry, |_| Ok(()))?.ok();
            continue;
        }
        if !member.solid {
            lost = None;
        }
        let packed = member.version != 0;
        let mut work = |put: &mut dyn FnMut(&[u8]) -> Got| {
            if let Some(fault) = lost.filter(|_| packed) {
                return Err(fault);
            }
            let (mut sum, mut hash) = (0, member.hash.map(|_| Blake::new()));
            let mut input = Input::new(Spread { file, parts: member.parts.clone().into_iter(), now: Part::default() });
            let mut sums = None;
            match member.lock {
                None => {}
                Some(Lock::Old(salt)) => {
                    let (aes, chain) = keys.old(salt)?;
                    input = Input::new(Cbc { input, aes, chain });
                }
                Some(Lock::New { power, salt, start, check, sums: with }) => {
                    let keys = keys.new(power, salt, check)?;
                    input = Input::new(Cbc { input, aes: Aes::new(&keys.key), chain: start });
                    sums = with.then_some(keys);
                }
                Some(Lock::Other) => return Err(Fault::Cipher),
            }
            let size = member.entry.size;
            let mut stream: Box<dyn Stream + '_> = match member.version {
                0 => match size {
                    // Encryption fills up to whole blocks.
                    Some(left) => Box::new(Limited { from: input, left }),
                    None => Box::new(Plain(input)),
                },
                29 => {
                    let state = match &mut old {
                        Some(state) => state,
                        none => none.insert(rar_old::Old::new()?),
                    };
                    state.begin(member.solid);
                    Box::new(rar_old::Unpacked::new(input, state, size.unwrap_or(u64::MAX)))
                }
                version => {
                    let state = match &mut new {
                        Some(state) => state,
                        none => none.insert(rar_new::New::new(reach, version == 70)?),
                    };
                    state.begin(member.solid);
                    Box::new(rar_new::Unpacked::new(input, state))
                }
            };
            drain(&mut *stream, &mut |data| {
                sum = zip::sum(sum, data);
                if let Some(hash) = &mut hash {
                    hash.add(data);
                }
                put(data)
            })?;
            let own = hash.map(Blake::finish);
            let fits = match sums {
                None => member.sum.is_none_or(|wanted| wanted == sum) && own == member.hash,
                Some(keys) => member.sum.is_none_or(|wanted| wanted == keys.mixed_sum(sum)) && own.map(|own| keys.mixed_hash(&own)) == member.hash,
            };
            if fits { Ok(()) } else { Err(Fault::Broken) }
        };
        let done = if member.entry.fault.is_some() {
            let fault = out.add(&member.entry, |_| Ok(()))?;
            // Nobody gets it, but the files behind it may need it.
            let needed = packed && members[at + 1..].iter().take_while(|next| next.solid || next.entry.folder || next.version == 0).any(|next| next.solid && next.entry.fault.is_none());
            if needed && !matches!(member.entry.fault, Some(Fault::Method | Fault::Cipher | Fault::Part)) { work(&mut |_| Ok(())) } else { fault }
        } else {
            out.add(&member.entry, work)?
        };
        match done {
            Ok(()) => proven |= member.entry.size != Some(0),
            Err(fault) => {
                // RAR 3 has nothing to check a password with. If the very first file is only noise, it is the password.
                let unsure = matches!(member.lock, Some(Lock::Old(_) | Lock::New { check: None, .. }));
                if unsure && !proven && is_locked(member) && matches!(fault, Fault::Broken | Fault::Bomb | Fault::Memory | Fault::Method) {
                    return Err(Fault::Wrong);
                }
                if packed {
                    lost = Some(fault);
                }
            }
        }
    }
    if found.missing && members.iter().all(|member| member.entry.fault != Some(Fault::Part)) { Err(Fault::Part) } else { Ok(()) }
}
