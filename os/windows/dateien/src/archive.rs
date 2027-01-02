// SPDX-License-Identifier: GPL-2.0-or-later
//! ZIP-Archive packen und entpacken, andere nur entpacken. Ein fremdes Archiv liest nie dieses Programm, sondern ein eigener Prozess: `Dateien.exe
//! /entpacken`. Er läuft in einem AppContainer ohne Fähigkeiten und kommt an keine Datei und kein Netz, er hat nur das geöffnete
//! Archiv und eine Leitung zurück. Geschrieben wird hier, und jeder Name und jede Größe von drüben gilt erst nach einer Prüfung.
use crate::{disk::{self, space, WaitForSingleObject}, fetch::read_all};
use alloc::{boxed::Box, collections::BTreeSet, sync::Arc, vec, vec::Vec};
use client::{kernel32::*, last_error, NO_HANDLE};
use core::{ptr::null, sync::atomic::{AtomicU64, Ordering::SeqCst}};
use krypto::Secret;
use ordner::{archive::{self, crypt, pack, Entry, Help, Sink, Time, Total}, names::*, stream::Got, work::*, zip::{self, Fault, Source, Target}, Path};
use papierkorb::ended;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStdHandle(which: u32) -> u64;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [u64; 3], size: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn InitializeProcThreadAttributeList(list: *mut u64, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut u64, flags: u32, which: u64, value: *const u64, size: u64, old: u64, old_size: u64) -> i32;
    fn SetFilePointerEx(file: u64, to: i64, now: *mut i64, how: u32) -> i32;
    fn SetEndOfFile(file: u64) -> i32;
    fn SetFileTime(file: u64, made: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn LocalFileTimeToFileTime(local: *const nt::Full, time: *mut nt::Full) -> i32;
    fn FileTimeToDosDateTime(time: *const nt::Full, date: *mut u16, clock: *mut u16) -> i32;
    fn DosDateTimeToFileTime(date: u16, clock: u16, time: *mut nt::Full) -> i32;
}
#[bridge::import]
#[link(name = "userenv", kind = "raw-dylib")]
extern "system" {
    fn CreateAppContainerProfile(name: *const u16, title: *const u16, about: *const u16, list: u64, count: u32, sid: *mut nt::Word) -> u32;
    fn DeriveAppContainerSidFromAppContainerName(name: *const u16, sid: *mut nt::Word) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn FreeSid(sid: u64) -> u64;
    /// RtlGenRandom
    fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
}
/// So lange darf der andere Prozess schweigen.
const PATIENCE: u64 = 15_000;
pub const BROKEN: u32 = 1392; // ERROR_FILE_CORRUPT
// These have no number in Windows that says it well, so they are our own.
pub const METHOD: u32 = 0x2000_0001;
pub const LINK: u32 = 0x2000_0002;
pub const MEMORY: u32 = 0x2000_0003;
pub const PART_MISSING: u32 = 0x2000_0004;
pub const CIPHER: u32 = 0x2000_0005;
const PART: usize = 64 << 10;

fn number(fault: Fault) -> u32 {
    match fault {
        Fault::Broken | Fault::Bomb => BROKEN,
        Fault::Locked => LOCKED,
        Fault::LockedNames => LOCKED_NAMES,
        Fault::Wrong => WRONG,
        Fault::Cipher => CIPHER,
        Fault::Method => METHOD,
        Fault::Link => LINK,
        Fault::Memory => MEMORY,
        Fault::Part => PART_MISSING,
        Fault::Name => 123, // ERROR_INVALID_NAME
        Fault::Disk(error) => error.max(1),
    }
}
struct File(u64);
impl File {
    /// GENERIC_READ oder GENERIC_WRITE auf eine neue
    fn open(path: &[u16], new: bool) -> Result<Self, u32> {
        // CREATE_NEW, sonst OPEN_EXISTING und alles teilen
        let (access, share, how) = if new { (0x4000_0000, 0, 1) } else { (0x8000_0000, 7, 3) };
        let file = unsafe { CreateFileW(ended(path).as_ptr(), access, share, 0, how, 0, 0) };
        if file == NO_HANDLE { Err(last_error().max(1)) } else { Ok(File(file)) }
    }
    fn go(&self, at: u64) -> Result<(), u32> {
        if unsafe { SetFilePointerEx(self.0, at as i64, core::ptr::null_mut(), 0) } != 0 { Ok(()) } else { Err(last_error().max(1)) }
    }
}
impl Drop for File {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
fn write_all(file: u64, mut data: &[u8]) -> Result<(), u32> {
    while !data.is_empty() {
        let mut count = 0;
        if unsafe { WriteFile(file, data.as_ptr(), data.len().min(1 << 20) as u32, &mut count, 0) } == 0 || count == 0 {
            return Err(last_error().max(1));
        }
        data = &data[count as usize..];
    }
    Ok(())
}
impl Target for File {
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        self.go(at)?;
        write_all(self.0, data)
    }
}

/// Schreibt eine neue kleine Datei.
pub fn save(path: &[u16], data: &[u8]) -> Result<(), u32> {
    write_all(File::open(path, true)?.0, data)
}
/// Zeit einer Datei, wie sie im Archiv steht: Ortszeit auf zwei Sekunden genau
fn to_dos(time: u64) -> u32 {
    let (mut local, mut date, mut clock) = (0, 0, 0);
    let good = unsafe { FileTimeToLocalFileTime(&time, &mut local) != 0 && FileTimeToDosDateTime(&local, &mut date, &mut clock) != 0 };
    if good { u32::from(date) << 16 | u32::from(clock) } else { 0x21_0000 } // 1.1.1980
}
fn from_dos(time: u32) -> Option<u64> {
    let (mut local, mut found) = (0, 0);
    unsafe { DosDateTimeToFileTime((time >> 16) as u16, time as u16, &mut local) != 0 && LocalFileTimeToFileTime(&local, &mut found) != 0 }.then_some(found)
}
/// Both kinds of archives we write
enum Writer<'a> {
    Zip(zip::Writer<'a>),
    Seven(pack::Writer<'a>),
}
impl Writer<'_> {
    fn add(&mut self, one: &Packed, read: Option<&mut dyn FnMut(&mut Vec<u8>) -> Got>) -> Got {
        match self {
            Writer::Zip(writer) => writer.add(&one.name, to_dos(one.info.written), read),
            Writer::Seven(writer) => writer.add(&one.name, one.info.written, read),
        }
    }
    fn finish(self) -> Got<u64> {
        match self {
            Writer::Zip(writer) => writer.finish(),
            Writer::Seven(writer) => writer.finish(),
        }
    }
}
pub fn pack(all: &[Packed], to: &[u16], seven: bool, lock: Option<&Lock>, go: Go) -> Result<Vec<(Path, u32)>, u32> {
    let mut progress = Progress { all_files: all.len() as u64, all_bytes: all.iter().map(|one| one.info.size).sum(), ..Default::default() };
    // Without real chance an encryption is worth nothing, then better none at all.
    let random = |out: &mut [u8]| unsafe { SystemFunction036(out.as_mut_ptr(), out.len() as u32) } != 0;
    if lock.is_some() && !random(&mut [0; 16]) {
        return Err(31); // ERROR_GEN_FAILURE
    }
    let (mut target, mut failed) = (File::open(to, true)?, Vec::new());
    let end = {
        let mut random = |out: &mut [u8]| assert!(random(out));
        let mut writer = if seven { Writer::Seven(pack::Writer::new(&mut target, lock.map(|lock| (&lock.password, lock.names, &mut random as crypt::Mixer)))) } else {
            let mut writer = zip::Writer::new(&mut target);
            if let Some(lock) = lock {
                writer.lock(lock.password.clone(), &mut random);
            }
            Writer::Zip(writer)
        };
        for one in all {
            let start = progress.bytes;
            if !go(&one.path, &progress) {
                return Err(STOPPED);
            }
            let mut stopped = false;
            let done = if one.info.folder { writer.add(one, None) } else {
                File::open(&one.path, false).map_err(Fault::Disk).and_then(|file| writer.add(one, Some(&mut |part: &mut Vec<u8>| {
                    stopped = !go(&one.path, &progress);
                    let mut count = 0;
                    part.resize(PART, 0);
                    if stopped || unsafe { ReadFile(file.0, part.as_mut_ptr(), PART as u32, &mut count, 0) } == 0 {
                        return Err(Fault::Disk(last_error()));
                    }
                    part.truncate(count as usize);
                    progress.bytes += u64::from(count);
                    Ok(())
                })))
            };
            if stopped {
                return Err(STOPPED);
            }
            if let Err(fault) = done {
                // Ist das Archiv zu groß oder der Datenträger voll, wird auch der Rest nichts.
                if fault == zip::TOO_BIG || fault == Fault::Disk(112) {
                    return Err(number(fault));
                }
                failed.push((one.path.clone(), number(fault)));
            }
            (progress.files, progress.bytes) = (progress.files + 1, start + one.info.size);
        }
        writer.finish().map_err(number)?
    };
    // Dahinter kann noch der Rest einer Datei stehen, die sich nicht ganz lesen ließ.
    target.go(end)?;
    if unsafe { SetEndOfFile(target.0) } == 0 { Err(last_error().max(1)) } else { Ok(failed) }
}

/// Der andere Prozess. `since` sagt, seit wann auf ihn gewartet wird, 0 = gerade nicht.
struct Child {
    process: u64,
    since: AtomicU64,
}
impl Drop for Child {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.process) };
    }
}
/// Dieser Prozess und die Leitung von ihm
struct Reader {
    child: Option<Arc<Child>>,
    pipe: u64,
}
impl Reader {
    unsafe fn start(archive: &[u16], password: Option<&[u8]>) -> Result<Self, u32> {
        // SECURITY_ATTRIBUTES, vererbbar
        let inherit = [3 * size_of::<nt::Word>() as nt::Word, 0, 1];
        let open = |path: &[u16]| {
            let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, inherit.as_ptr() as u64, 3, 0, 0);
            if file == NO_HANDLE { Err(last_error().max(1)) } else { Ok(File(file)) }
        };
        let mut files = vec![open(archive)?];
        // Further parts, up to the first that is not there
        for number in 1.. {
            let Some(part) = archive::part(ordner::names::name(archive), number) else { break };
            match open(&join(&parent(archive).unwrap_or_default(), &part)) {
                Ok(file) => files.push(file),
                Err(2) => break,
                Err(error) => return Err(error),
            }
        }
        let pipe = || {
            let (mut read, mut write) = (0, 0);
            if CreatePipe(&mut read, &mut write, &inherit, 1 << 16) == 0 { Err(last_error().max(1)) } else { Ok((File(read), File(write))) }
        };
        let (order, give) = pipe()?;
        let (read, write) = pipe()?;
        for own in [&give, &read] {
            SetHandleInformation(own.0, 1, 0);
        }
        // What to read, and the password, go through a pipe. Other programs could see a command line. It all fits in there at once.
        let mut words = Secret::default();
        words.extend(&(files.len() as u32).to_le_bytes());
        files.iter().for_each(|file| words.extend(&(file.0 as u32).to_le_bytes()));
        words.extend(&password.map_or(u32::MAX, |password| password.len() as u32).to_le_bytes());
        words.extend(password.unwrap_or_default());
        if words.len() > 1 << 15 {
            return Err(87); // ERROR_INVALID_PARAMETER
        }
        write_all(give.0, &words)?;
        drop((give, words));
        let read = core::mem::ManuallyDrop::new(read).0;
        let mut reader = Reader { child: None, pipe: read };
        let mut sid = 0;
        let (name, title) = (gui::wide("NyuOS.Dateien.Archiv"), gui::wide("Archive lesen"));
        // Beim ersten Mal entsteht das Profil dazu, ohne startet darin nichts. Danach gibt es das schon.
        let new = CreateAppContainerProfile(name.as_ptr(), title.as_ptr(), title.as_ptr(), 0, 0, &mut sid) == 0;
        if !new && DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) != 0 {
            return Err(5);
        }
        // Keine einzige Fähigkeit, und von unseren Handles nur die Leitungen und das Archiv
        let (container, handles) = ([sid, 0, 0], [order.0, write.0].into_iter().chain(files.iter().map(|file| file.0)).collect::<Vec<u64>>());
        let (mut list, mut size) = ([0u64; 64], 512);
        let ready = InitializeProcThreadAttributeList(list.as_mut_ptr(), 2, 0, &mut size) != 0
            && UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0009, container.as_ptr(), 24, 0, 0) != 0
            && UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0002, handles.as_ptr(), 8 * handles.len() as u64, 0, 0) != 0;
        let mut line = gui::wide("Dateien /entpacken");
        // STARTUPINFOEXW mit STARTF_USESTDHANDLES
        let (mut info, mut result) = ([0u64; 14], [0u64; 3]);
        (info[0], info[7], info[10], info[11], info[13]) = (112, 0x100 << 32, order.0, write.0, list.as_ptr() as u64);
        // EXTENDED_STARTUPINFO_PRESENT, CREATE_NO_WINDOW, BELOW_NORMAL_PRIORITY_CLASS
        let started = ready && CreateProcessW(ended(&crate::shell::own_path()).as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0x0808_4000, 0,
            gui::wide("C:\\Windows").as_ptr(), info.as_ptr().cast(), result.as_mut_ptr().cast()) != 0;
        let error = last_error().max(1);
        FreeSid(sid as u64);
        if !started {
            return Err(error);
        }
        CloseHandle(result[1]);
        let child = Arc::new(Child { process: result[0], since: AtomicU64::new(0) });
        let watched = Arc::downgrade(&child);
        reader.child = Some(child);
        disk::spawn(Box::new(move || {
            // Gibt es den Leser nicht mehr, hat er den Prozess schon beendet.
            while let Some(child) = watched.upgrade() {
                if WaitForSingleObject(child.process, 200) == 0 {
                    break;
                }
                let since = child.since.load(SeqCst);
                if since != 0 && GetTickCount64() - since > PATIENCE {
                    TerminateProcess(child.process, 1);
                }
            }
        }));
        Ok(reader)
    }
    fn take(&mut self, target: &mut [u8]) -> Result<(), u32> {
        let since = |time: u64| if let Some(child) = &self.child { child.since.store(time, SeqCst) };
        since(unsafe { GetTickCount64() }.max(1));
        let good = unsafe { read_all(self.pipe, target) };
        since(0);
        if good { Ok(()) } else { Err(BROKEN) }
    }
    fn numbers<const N: usize>(&mut self) -> Result<[u32; N], u32> {
        let mut data = vec![0; 4 * N];
        self.take(&mut data)?;
        Ok(core::array::from_fn(|i| u32::from_le_bytes([data[4 * i], data[4 * i + 1], data[4 * i + 2], data[4 * i + 3]])))
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            if let Some(child) = &self.child {
                TerminateProcess(child.process, 1);
                // Bis er wirklich weg ist, hält er das Archiv offen, und niemand könnte es ersetzen.
                WaitForSingleObject(child.process, PATIENCE as u32);
            }
            CloseHandle(self.pipe);
        }
    }
}
fn both(low: u32, high: u32) -> u64 {
    u64::from(low) | u64::from(high) << 32
}
/// Legt einen Ordner samt denen darüber an, soweit es sie noch nicht gibt.
fn make(to: &[u16], name: &[u16], made: &mut BTreeSet<Path>) -> Result<(), u32> {
    let ends = name.iter().enumerate().filter(|one| *one.1 == 92).map(|one| one.0).chain([name.len()]);
    for end in ends {
        if made.insert(name[..end].to_vec()) {
            match disk::Real.make_folder(&join(to, &name[..end])) {
                Ok(()) => {}
                // Nur anders geschrieben, es ist trotzdem unserer.
                Err(183) if disk::Real.info(&join(to, &name[..end]))?.folder => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}
/// What the other process sends. Each message starts with one of these numbers.
const BEGIN: u32 = 1;
const ENTRY: u32 = 2;
const DATA: u32 = 3;
const END: u32 = 4;
const AT: u32 = 5;
const DONE: u32 = 6;

/// A file that is just being written
struct Open {
    path: Path,
    target: Result<File, u32>,
    size: Option<u64>,
    done: u64,
    time: Option<u64>,
}
pub fn unpack(from: &[u16], to: &[u16], password: Option<&[u8]>, go: Go) -> Result<Vec<(Path, u32)>, u32> {
    let mut reader = unsafe { Reader::start(from, password)? };
    let mut progress = Progress::default();
    let (mut failed, mut made, mut part) = (Vec::new(), BTreeSet::new(), vec![0u8; PART]);
    let (mut begun, mut known, mut open) = (false, false, None::<Open>);
    // Without a size at the front the disk shall never become quite full, otherwise a small file could use it up.
    let free = || space(to).map_or(u64::MAX, |space| space.1);
    let (spare, mut looked) = ((free() / 20).min(256 << 20), 0);
    loop {
        let [kind] = reader.numbers()?;
        match (kind, &mut open) {
            (BEGIN, None) if !begun => {
                let [is_known, count, low, high] = reader.numbers()?;
                (begun, known) = (true, is_known != 0);
                (progress.all_files, progress.all_bytes) = (count.into(), both(low, high));
                // Was angeblich nicht auf den Datenträger passt, fängt gar nicht erst an. Mehr als angekündigt kommt nie an.
                if known && free() < progress.all_bytes {
                    return Err(112); // ERROR_DISK_FULL
                }
            }
            (ENTRY, None) if begun => {
                let [folder, fault, has_size, low, high, clock, early, late, length] = reader.numbers()?;
                let size = (has_size != 0).then_some(both(low, high));
                if length > 0x7fff {
                    return Err(BROKEN);
                }
                let mut name = vec![0; 2 * length as usize];
                reader.take(&mut name)?;
                let mut name: Path = name.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
                if name.is_empty() {
                    name = archive::stem(ordner::names::name(from)).to_vec();
                }
                let path = join(to, &name);
                if !go(&path, &progress) {
                    return Err(STOPPED);
                }
                if known {
                    progress.files += 1;
                }
                if fault != 0 {
                    failed.push((path, fault));
                    continue;
                }
                // Drüben ist das schon geprüft, aber verlassen kann man sich nur auf die eigene Prüfung.
                if zip::inner(&text(&name)).as_ref() != Some(&name) || known && size.is_none_or(|size| size > progress.all_bytes - progress.bytes) {
                    return Err(BROKEN);
                }
                if folder != 0 {
                    if let Err(error) = make(to, &name, &mut made) {
                        failed.push((path, error));
                    }
                    continue;
                }
                let above = name.iter().rposition(|&unit| unit == 92).map_or(Ok(()), |end| make(to, &name[..end], &mut made));
                let time = match clock {
                    1 => from_dos(early),
                    2 => Some(both(early, late)),
                    _ => None,
                };
                let target = above.and_then(|()| File::open(&path, true));
                open = Some(Open { path, target, size, done: 0, time });
            }
            (DATA, Some(open)) => {
                let [length] = reader.numbers()?;
                open.done += u64::from(length);
                if length as usize > PART || open.size.is_some_and(|size| open.done > size) {
                    return Err(BROKEN);
                }
                reader.take(&mut part[..length as usize])?;
                if let Err(error) = open.target.as_ref().map_or(Ok(()), |file| write_all(file.0, &part[..length as usize])) {
                    open.target = Err(error);
                    let _ = disk::Real.remove(&open.path, false);
                }
                if known {
                    progress.bytes += u64::from(length);
                } else {
                    looked += u64::from(length);
                    if looked >= 16 << 20 {
                        looked = 0;
                        if free() < spare {
                            return Err(112);
                        }
                    }
                }
                if !go(&open.path, &progress) {
                    return Err(STOPPED);
                }
            }
            (END, Some(_)) => {
                let [fault] = reader.numbers()?;
                let Some(Open { path, target, size, done, time }) = open.take() else { return Err(BROKEN) };
                let size = size.unwrap_or(done);
                if known {
                    progress.bytes += size - done;
                }
                match target {
                    Err(112) => return Err(112),
                    Err(error) => failed.push((path, error)),
                    Ok(file) if fault != 0 || done != size => {
                        drop(file);
                        let _ = disk::Real.remove(&path, false);
                        failed.push((path, if fault != 0 { fault } else { BROKEN }));
                    }
                    Ok(file) => if let Some(time) = time {
                        unsafe { SetFileTime(file.0, null(), null(), &time) };
                    },
                }
            }
            (AT, _) => {
                let [low, high] = reader.numbers()?;
                if !known {
                    progress.bytes = both(low, high).clamp(progress.bytes, progress.all_bytes);
                }
                let path = open.as_ref().map_or(to, |open| &open.path);
                if !go(path, &progress) {
                    return Err(STOPPED);
                }
            }
            (DONE, None) => {
                let [fault] = reader.numbers()?;
                // What came before that was good is kept, but it is said that something is missing.
                return match fault {
                    0 if begun => Ok(failed),
                    // With another password there is something quite different in it, so nothing of it is good.
                    LOCKED | LOCKED_NAMES | WRONG => Err(fault),
                    _ if !begun || made.is_empty() && disk::Real.list(to)?.is_empty() => Err(fault.max(1)),
                    _ => {
                        failed.push((from.to_vec(), fault));
                        Ok(failed)
                    }
                };
            }
            _ => return Err(BROKEN),
        }
    }
}

/// Der andere Prozess. Er kennt nur die Handles, die er mitbekommen hat.
pub unsafe fn serve() -> u32 {
    /// The files of the archive, each with the place where it ends. Together they are one.
    struct Given(Vec<(u64, u64)>);
    impl Source for Given {
        fn size(&self) -> u64 {
            self.0.last().map_or(0, |last| last.1)
        }
        fn read(&mut self, mut at: u64, mut target: &mut [u8]) -> Result<(), u32> {
            while !target.is_empty() {
                let Some(which) = self.0.iter().position(|one| at < one.1) else { return Err(38) }; // ERROR_HANDLE_EOF
                let (file, end) = self.0[which];
                let start = if which == 0 { 0 } else { self.0[which - 1].1 };
                let (now, rest) = target.split_at_mut((end - at).min(target.len() as u64) as usize);
                let moved = unsafe { SetFilePointerEx(file, (at - start) as i64, core::ptr::null_mut(), 0) } != 0;
                if !moved || !unsafe { read_all(file, now) } {
                    return Err(last_error().max(1));
                }
                at += now.len() as u64;
                target = rest;
            }
            Ok(())
        }
    }
    struct Pipe {
        pipe: u64,
        /// Size of the archive, progress counts by it when nothing better is known.
        size: u64,
    }
    fn halves(value: u64) -> [u32; 2] {
        [value as u32, (value >> 32) as u32]
    }
    impl Pipe {
        fn say(&self, numbers: &[u32], more: &[u8]) -> Got {
            let mut data: Vec<u8> = Vec::with_capacity(4 * numbers.len() + more.len());
            data.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
            data.extend(more);
            write_all(self.pipe, &data).map_err(Fault::Disk)
        }
    }
    impl Sink for Pipe {
        fn begin(&mut self, total: Option<Total>) -> Got {
            let [low, high] = halves(total.map_or(self.size, |total| total.bytes));
            self.say(&[BEGIN, total.is_some().into(), total.map_or(0, |total| total.entries as u32), low, high], &[])
        }
        fn entry(&mut self, entry: &Entry) -> Got {
            let [low, high] = halves(entry.size.unwrap_or(0));
            let (clock, [early, late]) = match entry.time {
                Time::None => (0, [0, 0]),
                Time::Dos(time) => (1, [time, 0]),
                Time::Full(time) => (2, halves(time)),
            };
            let name = &entry.name[..entry.name.len().min(0x7fff)];
            self.say(&[ENTRY, entry.folder.into(), entry.fault.map_or(0, number), entry.size.is_some().into(), low, high, clock, early, late, name.len() as u32],
                &name.iter().flat_map(|unit| unit.to_le_bytes()).collect::<Vec<_>>())
        }
        fn data(&mut self, data: &[u8]) -> Got {
            data.chunks(PART).try_for_each(|part| self.say(&[DATA, part.len() as u32], part))
        }
        fn end(&mut self, fault: Option<Fault>) -> Got {
            self.say(&[END, fault.map_or(0, number)], &[])
        }
        fn at(&mut self, place: u64) -> Got {
            let [low, high] = halves(place);
            self.say(&[AT, low, high], &[])
        }
    }
    let (order, pipe) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
    let word = || {
        let mut data = [0; 4];
        read_all(order, &mut data).then(|| u32::from_le_bytes(data))
    };
    let (mut files, mut end) = (Vec::new(), 0u64);
    for _ in 0..word().unwrap_or(0) {
        let Some(file) = word() else { return 1 };
        let mut size = 0;
        GetFileSizeEx(file.into(), &mut size);
        end = end.saturating_add(size);
        files.push((u64::from(file), end));
    }
    let password = match word() {
        None => return 1,
        Some(u32::MAX) => None,
        Some(length) => {
            let mut password = Secret::zeros(length.min(1 << 16) as usize);
            if !read_all(order, &mut password) {
                return 1;
            }
            Some(password)
        }
    };
    let parts: Vec<u64> = files.iter().map(|file| file.1).take(files.len().saturating_sub(1)).collect();
    let mut pipe = Pipe { pipe, size: end };
    let done = archive::unpack(&mut Given(files), Help { parts: &parts, password: password.as_deref() }, &mut pipe);
    pipe.say(&[DONE, done.err().map_or(0, number)], &[]).is_err().into()
}
