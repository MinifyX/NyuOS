// SPDX-License-Identifier: GPL-2.0-or-later
//! Archives of other people, all through the same door. Which kind it is shows in the content, never in the name. Every length, place
//! and name in there only counts after a check, and every checksum the format offers is compared.
//!
//! Some archives say at the front what is in them, others only while they are being unpacked. So everything goes to a [`Sink`] in
//! one pass: what comes next, its data, and whether it was good.
use crate::{stream::*, zip::{self, Fault, Source}, Path};
use alloc::{string::String, vec::Vec};

mod bzip;
mod cab;
pub mod crypt;
mod filter;
mod gzip;
mod iso;
mod lzma;
pub mod pack;
mod pkzip;
mod ppmd;
mod rar;
mod rar_new;
mod rar_old;
mod seven;
mod tar;
#[cfg(test)]
mod test;
mod udf;
mod xz;
mod zstd;

/// What we can unpack, by the end of the name. Two endings together come first.
const ENDINGS: [&str; 23] = [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".zip", ".7z", ".tar", ".tgz", ".tbz2", ".tbz", ".txz", ".tzst", ".gz", ".bz2", ".xz", ".zst", ".iso", ".udf", ".cab", ".rar", ".7z.001",
    ".zip.001", ".tar.001"];

fn known(name: &[u16]) -> Option<&[u16]> {
    let stem = ENDINGS.iter().find_map(|end| without(name, end))?;
    // Of several parts only the first one counts.
    match numbered(stem).filter(|_| without(name, ".rar").is_some()) {
        Some((_, number, _)) if number != 1 => None,
        Some((stem, ..)) => Some(stem),
        None => Some(stem),
    }
}
/// The name without this ending
fn without<'a>(name: &'a [u16], end: &str) -> Option<&'a [u16]> {
    let (stem, own) = name.split_at_checked(name.len().checked_sub(end.len())?)?;
    (!stem.is_empty() && own.iter().zip(end.bytes()).all(|(&unit, byte)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte)))).then_some(stem)
}
/// `fotos.part02`: what stands before that, the number, and how many digits it has
fn numbered(stem: &[u16]) -> Option<(&[u16], u32, usize)> {
    let digits = stem.iter().rev().take_while(|&&unit| (48..58).contains(&unit)).count();
    let (front, number) = stem.split_at(stem.len() - digits);
    Some((without(front, ".part")?, crate::names::text(number).parse().ok()?, digits))
}
/// Does the name look like an archive we can unpack?
pub fn is_known(name: &[u16]) -> bool {
    known(name).is_some()
}
/// What the folder for the content is called: the name without its ending, `fotos` for `fotos.tar.gz`
pub fn stem(name: &[u16]) -> &[u16] {
    known(name).unwrap_or(&name[..crate::names::ending(name, false)])
}

/// What a further part of this archive is called, the first further one is 1. `None`: it is all in one file.
pub fn part(name: &[u16], number: u32) -> Option<Path> {
    let join = |front: &[u16], back: String| (number > 0 && number < MOST_PARTS).then(|| [front, &crate::names::units(&back)].concat());
    if let Some(front) = without(name, ".001") {
        return join(front, alloc::format!(".{:03}", number + 1));
    }
    let front = without(name, ".rar")?;
    if let Some((_, first, digits)) = numbered(front) {
        return join(&front[..front.len() - digits], alloc::format!("{:0digits$}.rar", first.checked_add(number)?));
    }
    // The old way: a.rar, a.r00 to a.r99, a.s00
    let number = number.checked_sub(1)?;
    join(front, alloc::format!(".{}{:02}", char::from(b'r' + (number / 100) as u8), number % 100))
}
/// Nobody splits an archive into more files.
const MOST_PARTS: u32 = 500;
/// No sensible archive has more entries.
pub const MOST_ENTRIES: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Time {
    None,
    /// Local time as in DOS, the date in the upper half
    Dos(u32),
    /// UTC, in steps of 100 ns since 1601
    Full(u64),
}
impl Time {
    /// Seconds since 1970
    pub fn unix(seconds: i64) -> Time {
        Self::parts(seconds, 0)
    }
    fn parts(seconds: i64, steps: u32) -> Time {
        seconds.checked_add(11_644_473_600).and_then(|all| u64::try_from(all).ok()?.checked_mul(10_000_000)?.checked_add(steps.into()))
            .filter(|&all| all <= i64::MAX as u64).map_or(Time::None, Time::Full)
    }
    /// A calendar date, `minutes` is how far this place is ahead of UTC.
    fn date([year, month, day, hour, minute, second]: [i64; 6], minutes: i64) -> Time {
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..61).contains(&second) {
            return Time::None;
        }
        // Days since 1970, counting years from March so that the leap day comes last
        let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
        let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (153 * month + 2) / 5 + day - 719_469;
        Self::unix(((days * 24 + hour) * 60 + minute - minutes) * 60 + second)
    }
}
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    /// From the target folder on, with `\` in between and checked with [`zip::inner`]. Empty: the one file in here is called like
    /// the archive itself. With `Fault::Name` it is what stands in the archive.
    pub name: Path,
    pub folder: bool,
    /// `None`: shows at the end
    pub size: Option<u64>,
    pub time: Time,
    /// Why it cannot be unpacked. Then nothing more follows for it.
    pub fault: Option<Fault>,
}
impl Entry {
    fn new(name: &str, folder: bool, size: Option<u64>, time: Time) -> Self {
        let inner = zip::inner(name);
        let fault = inner.is_none().then_some(Fault::Name);
        Entry { name: inner.unwrap_or_else(|| crate::names::units(name)), folder, size, time, fault }
    }
    fn with(mut self, fault: Option<Fault>) -> Self {
        self.fault = self.fault.or(fault);
        self
    }
}
/// What the archive says about itself at the front
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Total {
    pub entries: u64,
    pub bytes: u64,
}
/// Whoever takes what is in the archive. An error from here ends everything.
pub trait Sink {
    /// Comes once before everything else.
    fn begin(&mut self, total: Option<Total>) -> Got;
    fn entry(&mut self, entry: &Entry) -> Got;
    fn data(&mut self, data: &[u8]) -> Got;
    /// Ends a file, never comes for folders and for entries with a fault.
    fn end(&mut self, fault: Option<Fault>) -> Got;
    /// How far into the archive we are. Only comes when there is no total, or when nothing is handed over for a while.
    fn at(&mut self, place: u64) -> Got;
}
/// The sink with everything that holds for all formats
struct Out<'a, 's> {
    sink: &'a mut dyn Sink,
    file: &'a File<'s>,
    /// Does progress count by how much was read?
    by_place: bool,
    entries: u64,
    /// The sink wants no more.
    lost: Option<Fault>,
}
impl Out<'_, '_> {
    fn sent(&mut self, done: Got) -> Got {
        self.lost = self.lost.or(done.err());
        done
    }
    fn begin(&mut self, total: Option<Total>) -> Got {
        if total.is_some_and(|total| total.entries > MOST_ENTRIES) {
            return Err(Fault::Bomb);
        }
        self.by_place = total.is_none();
        let done = self.sink.begin(total);
        self.sent(done)
    }
    fn heard(&mut self) -> Got {
        let done = self.sink.at(self.file.seen());
        self.sent(done)
    }
    /// Hands one entry over. `work` passes on its data and returns an error if they are not good. The result says whether they were.
    /// An error only comes back if it is no use going on.
    fn add(&mut self, entry: &Entry, work: impl FnOnce(&mut dyn FnMut(&[u8]) -> Got) -> Got) -> Got<Result<(), Fault>> {
        self.entries += 1;
        if self.entries > MOST_ENTRIES {
            return Err(Fault::Bomb);
        }
        let done = self.sink.entry(entry);
        self.sent(done)?;
        if let Some(fault) = entry.fault {
            return Ok(Err(fault));
        }
        if entry.folder {
            return Ok(Ok(()));
        }
        let mut size = 0u64;
        let mut done = work(&mut |data| {
            size += data.len() as u64;
            if entry.size.is_some_and(|most| size > most) {
                return Err(Fault::Bomb);
            }
            let done = if data.is_empty() { Ok(()) } else { self.sink.data(data) };
            self.sent(done)?;
            if self.by_place { self.heard() } else { Ok(()) }
        });
        if let Some(fault) = self.lost {
            return Err(fault);
        }
        if done.is_ok() && entry.size.is_some_and(|all| size != all) {
            done = Err(Fault::Broken);
        }
        let sent = self.sink.end(done.err());
        self.sent(sent)?;
        Ok(done)
    }
}
/// Passes a whole stream on.
fn drain(stream: &mut dyn Stream, out: &mut dyn FnMut(&[u8]) -> Got) -> Got {
    let mut part = Vec::new();
    while { part.clear(); stream.next(&mut part)?; !part.is_empty() } {
        out(&part)?;
    }
    Ok(())
}
/// Text without a known encoding: UTF-8 if it is valid, otherwise Latin-1
fn words(raw: &[u8]) -> String {
    core::str::from_utf8(raw).map_or_else(|_| raw.iter().map(|&byte| char::from(byte)).collect(), String::from)
}

/// What comes from outside besides the archive
#[derive(Clone, Copy, Default)]
pub struct Help<'a> {
    /// Where each further part begins, when several files together make the archive
    pub parts: &'a [u64],
    /// In UTF-8
    pub password: Option<&'a [u8]>,
}
/// Unpacks everything. An error means that the archive as a whole is no good or ends too early. What was handed over as good before
/// that is good nevertheless, except with `Fault::Wrong`.
///
/// If something in it needs a password, `Fault::Locked` or `Fault::LockedNames` comes before anything was handed over.
pub fn unpack(source: &mut dyn Source, help: Help, sink: &mut dyn Sink) -> Got {
    let file = File::new(source);
    let head = file.load(0, file.size.min(1024))?;
    let out = &mut Out { sink, file: &file, by_place: true, entries: 0, lost: None };
    let whole = || Ok::<_, Fault>(Input::new(file.piece(0, file.size)?));
    if rar::is_head(&head) {
        return rar::unpack(&file, help, out);
    }
    match *head {
        [0x1f, 0x8b, ..] => return single(gzip::Gzip::new(whole()?), out),
        [b'B', b'Z', b'h', b'1'..=b'9', 0x31 | 0x17, ..] => return single(bzip::Bzip::new(whole()?), out),
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => return single(xz::Xz::new(whole()?), out),
        [0x28, 0xb5, 0x2f, 0xfd, ..] | [0x50..=0x5f, 0x2a, 0x4d, 0x18, ..] => return single(zstd::Zstd::new(whole()?), out),
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] => return seven::unpack(&file, help.password, out),
        [b'M', b'S', b'C', b'F', 0, 0, 0, 0, ..] => return cab::unpack(&file, out),
        _ => {}
    }
    if tar::is_head(&head) || file.size.is_multiple_of(512) && file.size <= 20 * 512 && file.size >= 1024 && file.load(0, file.size)?.iter().all(|&byte| byte == 0) {
        out.begin(None)?;
        return tar::unpack(&mut whole()?, out);
    }
    if let Some(volume) = udf::find(&file) {
        return udf::unpack(&file, volume, out);
    }
    if let Some(volume) = iso::find(&file)? {
        return iso::unpack(&file, volume, out);
    }
    pkzip::unpack(&file, help.password, out)
}
/// One packed stream. Inside there is a TAR archive or just one file.
fn single(stream: impl Stream, out: &mut Out) -> Got {
    let mut input = Input::new(stream);
    // Something is wrong right at the beginning: then it is the whole archive.
    let size = if input.fill(512)? { 512 } else { input.here().len() };
    let is_tar = tar::is_head(&input.here()[..size]);
    out.begin(None)?;
    if is_tar {
        return tar::unpack(&mut input, out);
    }
    let entry = Entry { name: Path::new(), folder: false, size: None, time: Time::None, fault: None };
    out.add(&entry, |put| {
        let mut part = Vec::new();
        while { part.clear(); input.pass(PIECE as u64, &mut part)? } {
            put(&part)?;
        }
        Ok(())
    })?.ok();
    Ok(())
}
