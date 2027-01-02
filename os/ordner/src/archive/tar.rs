// SPDX-License-Identifier: GPL-2.0-or-later
//! TAR: the old form, `ustar`, the long names of GNU and the extra lines of POSIX (pax).
use super::*;

const BLOCK: usize = 512;
/// No name and no list of extra lines is longer than this.
const MOST_EXTRA: u64 = 1 << 20;

/// Is this the head of an entry? The sum over all its bytes stands in there itself.
pub fn is_head(head: &[u8]) -> bool {
    let Some(head) = head.get(..BLOCK) else { return false };
    let Some(wanted) = number(&head[148..156]) else { return false };
    let bytes = || head.iter().enumerate().map(|(at, &byte)| if (148..156).contains(&at) { b' ' } else { byte });
    // Some old programs counted with signs.
    head[0] != 0 && (bytes().map(u64::from).sum::<u64>() == wanted || u64::try_from(bytes().map(|byte| i64::from(byte as i8)).sum::<i64>()) == Ok(wanted))
}
/// Octal with spaces around it, or binary if the top bit is set
fn number(field: &[u8]) -> Option<u64> {
    if field[0] & 0x80 != 0 {
        // Negative ones only occur in times, and there they do not matter.
        return field[1..].iter().try_fold(u64::from(field[0] & 0x3f), |all, &byte| all.checked_mul(256)?.checked_add(byte.into()));
    }
    let digits = field.split(|&byte| matches!(byte, 0 | b' ')).find(|part| !part.is_empty()).unwrap_or(b"");
    digits.iter().try_fold(0u64, |all, &digit| matches!(digit, b'0'..=b'7').then(|| all.checked_mul(8)?.checked_add(u64::from(digit - b'0')))?)
}
fn until_zero(field: &[u8]) -> &[u8] {
    field.split(|&byte| byte == 0).next().unwrap_or(b"")
}
/// What extra heads say about the next entry
#[derive(Clone, Default)]
struct Extra {
    name: Option<Vec<u8>>,
    size: Option<u64>,
    time: Option<Time>,
    sparse: bool,
}
impl Extra {
    /// Lines like `30 mtime=1700000000.123456789`, the length counts the whole line.
    fn read(&mut self, mut data: &[u8]) -> Got {
        while !data.is_empty() && data[0] != 0 {
            let space = data.iter().take(20).position(|&byte| byte == b' ').ok_or(Fault::Broken)?;
            let size: usize = core::str::from_utf8(&data[..space]).ok().and_then(|size| size.parse().ok()).ok_or(Fault::Broken)?;
            let line = data.get(space + 1..size).and_then(|line| line.strip_suffix(b"\n")).ok_or(Fault::Broken)?;
            let equals = line.iter().position(|&byte| byte == b'=').ok_or(Fault::Broken)?;
            let (key, value) = (&line[..equals], &line[equals + 1..]);
            let digits = |value: &[u8]| core::str::from_utf8(value).ok().and_then(|text| text.parse::<i64>().ok());
            match key {
                b"path" => self.name = Some(value.to_vec()),
                b"size" => self.size = Some(digits(value).and_then(|size| u64::try_from(size).ok()).ok_or(Fault::Broken)?),
                b"mtime" => {
                    let (whole, part) = value.split_at(value.iter().position(|&byte| byte == b'.').unwrap_or(value.len()));
                    let steps = (1..8).fold(0, |all, at| all * 10 + part.get(at).filter(|digit| digit.is_ascii_digit()).map_or(0, |digit| u32::from(digit - b'0')));
                    self.time = digits(whole).map(|whole| Time::parts(whole, steps));
                }
                _ => self.sparse |= key.starts_with(b"GNU.sparse."),
            }
            data = &data[size..];
        }
        Ok(())
    }
}
fn blocks(size: u64) -> Got<u64> {
    size.checked_next_multiple_of(BLOCK as u64).ok_or(Fault::Broken)
}
fn small(input: &mut Input, size: u64) -> Got<Vec<u8>> {
    if size > MOST_EXTRA {
        return Err(Fault::Broken);
    }
    let data = input.take_all(size as usize)?;
    input.drop(blocks(size)? - size)?;
    Ok(data)
}

pub fn unpack(input: &mut Input, out: &mut Out) -> Got {
    let (mut always, mut next) = (Extra::default(), None::<Extra>);
    while input.fill(BLOCK)? {
        let head = input.take_all(BLOCK)?;
        if head.iter().all(|&byte| byte == 0) {
            break;
        }
        if !is_head(&head) {
            return Err(Fault::Broken);
        }
        let (kind, mut size) = (head[156], number(&head[124..136]).ok_or(Fault::Broken)?);
        match kind {
            b'x' | b'g' => {
                let lines = small(input, size)?;
                if kind == b'g' { &mut always } else { next.get_or_insert_with(|| always.clone()) }.read(&lines)?;
                continue;
            }
            b'L' => {
                let name = small(input, size)?;
                next.get_or_insert_with(|| always.clone()).name = Some(until_zero(&name).to_vec());
                continue;
            }
            // A long target of a link, or the label of the tape
            b'K' | b'V' => {
                small(input, size)?;
                continue;
            }
            _ => {}
        }
        // A file with holes: the list of what is really there can go on in further blocks.
        let mut more = kind == b'S' && head[482] != 0;
        while more {
            more = input.take_all(BLOCK)?[504] != 0;
        }
        let extra = next.take().unwrap_or_else(|| always.clone());
        let time = extra.time.unwrap_or_else(|| number(&head[136..148]).and_then(|time| i64::try_from(time).ok()).map_or(Time::None, Time::unix));
        let name = extra.name.unwrap_or_else(|| {
            let (name, before) = (until_zero(&head[..100]), until_zero(&head[345..500]));
            if head[257..263] == *b"ustar\0" && !before.is_empty() { [before, b"/", name].concat() } else { name.to_vec() }
        });
        size = extra.size.unwrap_or(size);
        let folder = matches!(kind, b'5' | b'D') || matches!(kind, 0 | b'0') && name.ends_with(b"/");
        let fault = match kind {
            _ if extra.sparse => Some(Fault::Method),
            0 | b'0' | b'5' | b'7' | b'D' => None,
            b'1'..=b'6' => Some(Fault::Link),
            b'M' => Some(Fault::Part),
            _ => Some(Fault::Method),
        };
        // Links carry no data, even if a size stands there. So does a folder in the old form.
        if matches!(kind, b'1'..=b'6') {
            size = 0;
        }
        let all = blocks(size)?;
        // Two slashes in a row mean the same as one.
        let name = words(&name);
        let parts: Vec<&str> = name.split('/').enumerate().filter(|(at, part)| *at == 0 || !matches!(*part, "" | ".")).map(|one| one.1).collect();
        let name = parts.join("/");
        // The folder in which everything was packed
        if folder && matches!(name.as_str(), "." | "./") {
            input.drop(all)?;
            continue;
        }
        let entry = Entry::new(&name, folder, Some(if folder { 0 } else { size }), time).with(fault);
        let mut left = all;
        out.add(&entry, |put| {
            let mut part = Vec::new();
            while left > all - size {
                part.clear();
                if !input.pass(left - (all - size), &mut part)? {
                    return Err(Fault::Broken);
                }
                left -= part.len() as u64;
                put(&part)?;
            }
            Ok(())
        })?.ok();
        // The rest of the block, or everything if it was skipped. If the stream is broken, this says so.
        while left > 0 {
            let now = left.min(PIECE as u64);
            input.drop(now)?;
            left -= now;
            if now == PIECE as u64 {
                out.heard()?;
            }
        }
    }
    // What is packed around it has its checksum at the very end.
    while !input.is_empty()? {
        let here = input.here().len();
        input.skip(here);
        out.heard()?;
    }
    Ok(())
}
