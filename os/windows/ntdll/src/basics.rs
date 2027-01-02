// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Helfer, die Programme direkt aus der `ntdll` holen: Kennungen, Zeiten, Zufall, Prüfsummen, Programmköpfe. Eigene Umsetzungen
//! nach der öffentlichen Beschreibung, geprüft gegen echtes Windows.
use crate::{strings::Counted, *};
use core::ptr::null_mut;

// ---- Kennungen von Konten (SID): Fassung, Anzahl, Herkunft in 6 Bytes, dann die Zahlen ----
const MOST_PARTS: u8 = 15;
#[bridge::export]
pub extern "system" fn RtlLengthRequiredSid(parts: u32) -> u32 {
    8 + 4 * parts
}
#[bridge::export]
pub unsafe extern "system" fn RtlLengthSid(sid: *const u8) -> u32 {
    8 + 4 * u32::from(sid.add(1).read())
}
#[bridge::export]
pub unsafe extern "system" fn RtlSubAuthorityCountSid(sid: *mut u8) -> *mut u8 {
    sid.add(1)
}
#[bridge::export]
pub unsafe extern "system" fn RtlSubAuthoritySid(sid: *mut u8, part: u32) -> *mut u32 {
    sid.add(8 + 4 * part as usize).cast()
}
#[bridge::export]
pub unsafe extern "system" fn RtlInitializeSid(sid: *mut u8, authority: *const [u8; 6], parts: u8) -> Status {
    if parts > MOST_PARTS {
        return Status::INVALID_PARAMETER;
    }
    sid.cast::<[u8; 2]>().write([1, parts]);
    sid.add(2).cast::<[u8; 6]>().write(*authority);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlCopySid(room: u32, target: *mut u8, sid: *const u8) -> Status {
    let length = RtlLengthSid(sid);
    if room < length {
        return Status::BUFFER_TOO_SMALL;
    }
    core::ptr::copy(sid, target, length as usize);
    Status::SUCCESS
}
/// Fähigkeiten mit festen Nummern, ab 1
const FIXED: [&str; 12] = ["INTERNETCLIENT", "INTERNETCLIENTSERVER", "PRIVATENETWORKCLIENTSERVER", "PICTURESLIBRARY", "VIDEOSLIBRARY", "MUSICLIBRARY",
    "DOCUMENTSLIBRARY", "ENTERPRISEAUTHENTICATION", "SHAREDUSERCERTIFICATES", "REMOVABLESTORAGE", "APPOINTMENTS", "CONTACTS"];
/// Aus dem Namen einer Fähigkeit die Kennung und die der Gruppe dazu, die nur Dienste brauchen. Beide Plätze fassen 68 Bytes.
#[bridge::export]
pub unsafe extern "system" fn RtlDeriveCapabilitySidsFromName(name: *const Counted<u16>, group: *mut u8, sid: *mut u8) -> Status {
    let units = || (0..usize::from((*name).length) / 2).map(|at| crate::strings::RtlUpcaseUnicodeChar((*name).text.add(at).read()));
    let mut hash = crate::sha256::Sha256::default();
    units().for_each(|unit| hash.add(&unit.to_le_bytes()));
    let hash = hash.finish();
    let write = |place: *mut u8, authority: u8, first: &[u32], rest: &[u8]| {
        let parts = first.len() + rest.len() / 4;
        core::ptr::copy_nonoverlapping([1, parts as u8, 0, 0, 0, 0, 0, authority].as_ptr(), place, 8);
        first.iter().enumerate().for_each(|(at, part)| core::ptr::copy_nonoverlapping(part.to_le_bytes().as_ptr(), place.add(8 + 4 * at), 4));
        core::ptr::copy_nonoverlapping(rest.as_ptr(), place.add(8 + 4 * first.len()), rest.len());
    };
    write(group, 5, &[32], &hash);
    match FIXED.iter().position(|fixed| fixed.encode_utf16().eq(units())) {
        Some(at) => write(sid, 15, &[3, 1 + at as u32], &[]),
        None => write(sid, 15, &[3, 1024], &hash),
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlAllocateAndInitializeSid(authority: *const [u8; 6], parts: u8, a: u32, b: u32, c: u32, d: u32, e: u32, f: u32,
    g: u32, h: u32, sid: *mut *mut u8) -> Status {
    const INVALID_SID: Status = Status(0xc000_0078);
    if parts > 8 {
        return INVALID_SID;
    }
    let new = heap::RtlAllocateHeap(&raw mut heap::MAIN, 0, 8 + 4 * usize::from(parts)).cast::<u8>();
    if new.is_null() {
        return Status::NO_MEMORY;
    }
    RtlInitializeSid(new, authority, parts);
    for (i, part) in [a, b, c, d, e, f, g, h].into_iter().take(parts.into()).enumerate() {
        RtlSubAuthoritySid(new, i as u32).write_unaligned(part);
    }
    sid.write(new);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlFreeSid(sid: *mut u8) -> *mut u8 {
    heap::RtlFreeHeap(&raw mut heap::MAIN, 0, sid.cast());
    null_mut()
}
#[bridge::export]
pub extern "system" fn RtlAreAllAccessesGranted(granted: u32, wanted: u32) -> u8 {
    (granted & wanted == wanted).into()
}
#[bridge::export]
pub extern "system" fn RtlAreAnyAccessesGranted(granted: u32, wanted: u32) -> u8 {
    (granted & wanted != 0).into()
}

// ---- Texte ----
#[bridge::export]
pub unsafe extern "system" fn RtlCreateUnicodeString(target: *mut Counted<u16>, text: *const u16) -> u8 {
    let mut given = core::mem::MaybeUninit::uninit();
    strings::RtlInitUnicodeString(given.as_mut_ptr(), text.cast_mut());
    (strings::RtlDuplicateUnicodeString(3, given.as_ptr(), target) == Status::SUCCESS).into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlCreateUnicodeStringFromAsciiz(target: *mut Counted<u16>, text: *const u8) -> u8 {
    let wide: alloc::vec::Vec<u16> = base::text::from_ansi(base::text::slice(text)).collect::<alloc::string::String>().encode_utf16().chain([0]).collect();
    RtlCreateUnicodeString(target, wide.as_ptr())
}

// ---- Programmköpfe ----
/// Beginn der Angaben hinter dem alten Kopf, wenn dort wirklich ein Programm liegt
#[bridge::export]
pub unsafe extern "system" fn RtlImageNtHeader(image: *const u8) -> *const u8 {
    if image.is_null() || image as usize == usize::MAX || image.cast::<u16>().read_unaligned() != 0x5a4d {
        return core::ptr::null();
    }
    let at = image.add(60).cast::<u32>().read_unaligned() as usize;
    let head = image.wrapping_add(at);
    if at >= 0x1000_0000 || head.cast::<u32>().read_unaligned() != 0x4550 { core::ptr::null() } else { head }
}
/// Eine der Tabellen im Programm. Ist es noch nicht eingeblendet, zählt ihre Stelle in der Datei.
#[bridge::export]
pub unsafe extern "system" fn RtlImageDirectoryEntryToData(image: *const u8, mapped: u8, which: u16, size: *mut u32) -> *const u8 {
    // Kleine Zahlen unten in der Adresse sagen: bloß als Daten geladen.
    let (image, mapped) = if image as usize & 1 != 0 { ((image as usize & !3) as *const u8, false) } else { (image, mapped != 0) };
    let head = RtlImageNtHeader(image);
    if head.is_null() {
        return head;
    }
    let read = |at: usize| head.add(at).cast::<u32>().read_unaligned();
    let table = match read(24) as u16 {
        0x20b => 24 + 112,
        0x10b => 24 + 96,
        _ => return core::ptr::null(),
    };
    if u32::from(which) >= read(table - 4) {
        return core::ptr::null();
    }
    let (at, length) = (read(table + 8 * usize::from(which)), read(table + 8 * usize::from(which) + 4));
    if at == 0 {
        return core::ptr::null();
    }
    size.write(length);
    if mapped || at < read(24 + 60) {
        return image.add(at as usize);
    }
    let (count, first) = (read(4) >> 16, 24 + (read(20) as u16 as usize));
    (0..count as usize).map(|i| first + 40 * i).find_map(|section| {
        let (start, length, file) = (read(section + 12), read(section + 16), read(section + 20));
        (start..start.saturating_add(length)).contains(&at).then(|| image.add((at - start + file) as usize))
    }).unwrap_or(core::ptr::null())
}
#[bridge::export]
pub extern "system" fn RtlGetCurrentPeb() -> *mut u8 {
    base::process_field(0)
}

// ---- Zeiten, Zufall, Prüfsummen ----
/// TIME_FIELDS: Jahr, Monat, Tag, Stunde, Minute, Sekunde, Millisekunde, Wochentag
#[bridge::export]
pub unsafe extern "system" fn RtlTimeToTimeFields(time: *const nt::Full, fields: *mut [u16; 8]) {
    let millis = time.cast::<u64>().read_unaligned() / 10_000;
    let (days, rest) = (millis / 86_400_000, millis % 86_400_000);
    // Tage seit dem 1. März 1600, so liegt der Schalttag am Ende.
    let since = days + 306;
    let ages = since / 146_097;
    let day = since % 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (month, extra) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    let all = [1600 + 400 * ages + year + extra, month, date, rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000, (days + 1) % 7];
    fields.write(all.map(|value| value as u16));
}
/// Der gewöhnliche CRC-32
#[bridge::export]
pub unsafe extern "system" fn RtlComputeCrc32(start: u32, data: *const u8, length: u32) -> u32 {
    let mut sum = !start;
    for i in 0..length as usize {
        sum ^= u32::from(data.add(i).read());
        for _ in 0..8 {
            sum = sum >> 1 ^ if sum & 1 != 0 { 0xedb8_8320 } else { 0 };
        }
    }
    !sum
}
/// Vergleicht in Vierergruppen und sagt, wie viele Bytes stimmen.
#[bridge::export]
pub unsafe extern "system" fn RtlCompareMemoryUlong(data: *const u32, length: usize, pattern: u32) -> usize {
    4 * (0..length / 4).take_while(|&i| data.add(i).read() == pattern).count()
}
/// Zufallszahl unter 2³¹-1 nach der öffentlich beschriebenen Formel (Lehmer, 0x7fffffed · s + 0x7fffffc3)
#[bridge::export]
pub unsafe extern "system" fn RtlUniform(seed: *mut u32) -> u32 {
    const PRIME: u64 = 0x7fff_ffff;
    let next = ((u64::from(seed.read()) * 0x7fff_ffed + 0x7fff_ffc3) % PRIME) as u32;
    seed.write(next);
    next
}
#[bridge::export]
pub extern "system" fn RtlDllShutdownInProgress() -> u8 {
    loader::is_ending().into()
}

// ---- Zeiger verschleiern, genauso wie `EncodePointer` in der `kernel32` ----
fn secret() -> u64 {
    base::thread_block(TEB_PEB).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}
#[bridge::export]
pub extern "system" fn RtlEncodePointer(pointer: u64) -> u64 {
    ((pointer ^ secret()) as Word).rotate_right(17) as u64
}
#[bridge::export]
pub extern "system" fn RtlDecodePointer(pointer: u64) -> u64 {
    (pointer as Word).rotate_left(17) as u64 ^ secret()
}

// ---- Was es bei uns noch nicht gibt ----
/// Briefkästen, an die jeder kurze Nachrichten schicken kann
#[bridge::export]
pub extern "system" fn NtCreateMailslotFile(_: nt::Values<8>) -> Status {
    Status::NOT_SUPPORTED
}
/// Ein Token aus freien Stücken. Das Privileg dafür hat hier niemand.
#[bridge::export]
pub extern "system" fn NtCreateToken(_: nt::Values<13>) -> Status {
    Status::PRIVILEGE_NOT_HELD
}
/// Für welche Prozessoren es Programme gibt: der eigene, und der, den ein Prozess mit 32 Bit sieht. Andere Klassen gibt es nicht.
#[bridge::export]
pub unsafe extern "system" fn NtQuerySystemInformationEx(class: u32, query: *const u64, query_length: u32, buffer: *mut u32, length: u32,
    needed: *mut u32) -> Status {
    const ARCHITECTURES: u32 = 181;
    const ARCHITECTURES_TOO: u32 = 230;
    const KERNEL: u32 = 1 << 16;
    const USER: u32 = 1 << 17;
    const NATIVE: u32 = 1 << 18;
    /// So läuft der genannte Prozess.
    const PROCESS: u32 = 1 << 19;
    const BESIDE: u32 = 1 << 20;
    if query.is_null() || query_length == 0 {
        return Status::INVALID_PARAMETER;
    }
    if !matches!(class, ARCHITECTURES | ARCHITECTURES_TOO) {
        return Status::INVALID_INFO_CLASS;
    }
    if query_length as usize != size_of::<Word>() {
        return Status::INVALID_PARAMETER;
    }
    let process = query.read();
    let mut narrow = 0u64;
    if process != 0 {
        let status = NtQueryInformationProcess(process, nt::system::PROCESS_WOW64, (&raw mut narrow).cast(), size_of::<Word>() as u32, null_mut());
        if status != Status::SUCCESS {
            return status;
        }
    }
    let mark = |is_it: bool| if process != 0 && is_it { PROCESS } else { 0 };
    let list = [0x8664 | KERNEL | USER | NATIVE | mark(narrow == 0), 0x14c | USER | BESIDE | mark(narrow != 0), 0];
    if !needed.is_null() {
        needed.write(12);
    }
    if length < 12 {
        return Status::BUFFER_TOO_SMALL;
    }
    buffer.cast::<[u32; 3]>().write(list);
    Status::SUCCESS
}
/// Gibt frei, was `LdrGetDllPath` und Verwandte geliefert haben.
#[bridge::export]
pub unsafe extern "system" fn RtlReleasePath(path: *mut u16) {
    heap::RtlFreeHeap(&raw mut heap::MAIN, 0, path.cast());
}
/// Like `NtUnmapViewOfSection`, but the view can leave the placeholder behind whose place it took.
#[bridge::export]
pub unsafe extern "system" fn NtUnmapViewOfSectionEx(process: u64, address: u64, flags: u32) -> Status {
    const WITH_BOOST: u32 = 1;
    if flags & !(WITH_BOOST | nt::MEM_PRESERVE_PLACEHOLDER) != 0 {
        return Status::INVALID_PARAMETER;
    }
    if flags & nt::MEM_PRESERVE_PLACEHOLDER == 0 {
        return crate::NtUnmapViewOfSection(process, address);
    }
    let (mut address, mut size) = (address, 0);
    crate::NtFreeVirtualMemory(process, &mut address, &mut size, nt::MEM_PRESERVE_PLACEHOLDER)
}
