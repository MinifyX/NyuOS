// SPDX-License-Identifier: GPL-2.0-or-later
//! Einzelne Auskünfte über den Rechner: Strom, Prozessoren, Laufwerke und der Name im Netz
use crate::{system::processors, *};
use alloc::{string::String, vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use nt::THREAD_BASIC_INFORMATION;

/// SYSTEM_POWER_STATUS: Einen Akku lesen wir noch nicht aus, darum steht überall „unbekannt“.
#[bridge::export]
pub unsafe extern "system" fn GetSystemPowerStatus(status: *mut u8) -> i32 {
    status.cast::<[u8; 12]>().write([255, 255, 255, 0, 255, 255, 255, 255, 255, 255, 255, 255]);
    1
}

// ---- Prozessoren ----
/// So viele Threads teilen sich einen Kern. Die CPU sagt es selbst.
/// Gilt nur, wenn alle Kerne gleich sind und die Nummern der Reihe nach vergeben wurden. Sonst zählt jeder Thread als eigener Kern.
fn threads_per_core(count: u32) -> u32 {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::{__cpuid, __cpuid_count};
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    let each = if __cpuid(0).eax >= 0xb { __cpuid_count(0xb, 0).ebx & 0xffff } else { 1 };
    if each > 0 && count % each == 0 { each } else { 1 }
}
/// SYSTEM_LOGICAL_PROCESSOR_INFORMATION: Maske, Art, 16 Bytes je nach Art. Die Größen der Zwischenspeicher fehlen noch.
#[bridge::export]
pub unsafe extern "system" fn GetLogicalProcessorInformation(buffer: *mut Word, size: *mut u32) -> i32 {
    const CORE: Word = 0;
    const NODE: Word = 1;
    const PACKAGE: Word = 3;
    let (count, all) = processors();
    let each = threads_per_core(count);
    let shared = Word::from(each > 1);
    let mut list: Vec<(u64, Word, Word)> = (0..count / each).map(|core| (((1 << each) - 1) << (core * each), CORE, shared)).collect();
    list.extend([(all, NODE, 0), (all, PACKAGE, 0)]);
    // Bei 64 Bit sind es drei Wörter und noch eins für die zweite Hälfte, bei 32 Bit sechs.
    const WORDS: usize = 2 + 16 / size_of::<Word>();
    let needed = (list.len() * WORDS * size_of::<Word>()) as u32;
    let room = size.read();
    size.write(needed);
    if room < needed || buffer.is_null() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    for (i, (mask, kind, detail)) in list.into_iter().enumerate() {
        let entry = buffer.add(i * WORDS);
        entry.write_bytes(0, WORDS);
        entry.write(mask as Word);
        entry.add(1).write(kind);
        entry.add(2).write(detail);
    }
    1
}
/// SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX: Art und Größe, dann je nach Art. Alle Prozessoren sind in einer Gruppe.
#[bridge::export]
pub unsafe extern "system" fn GetLogicalProcessorInformationEx(wanted: u32, buffer: *mut u8, size: *mut u32) -> i32 {
    const WORD: usize = size_of::<Word>();
    const CORE: u32 = 0;
    const NODE: u32 = 1;
    const CACHE: u32 = 2;
    const PACKAGE: u32 = 3;
    const GROUP: u32 = 4;
    const ALL: u32 = 0xffff;
    if size.is_null() || !matches!(wanted, CORE..=GROUP | ALL) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if wanted == CACHE {
        return fail(ERROR_NOT_SUPPORTED); // Die Größen der Zwischenspeicher fehlen noch.
    }
    let (count, all) = processors();
    let each = threads_per_core(count);
    let mut out: Vec<u8> = Vec::new();
    let mut add = |kind: u32, body: &[u8]| {
        if wanted == kind || wanted == ALL {
            out.extend(kind.to_le_bytes());
            out.extend((8 + body.len() as u32).to_le_bytes());
            out.extend(body);
        }
    };
    // 24 Bytes mit den Angaben, die letzten zwei davon zählen die Gruppen, dann Maske und Nummer der Gruppe
    let with_mask = |start: u8, mask: u64| {
        let mut body = [0u8; 24 + WORD + 8];
        (body[0], body[22]) = (start, 1);
        body[24..24 + WORD].copy_from_slice(&(mask as Word).to_le_bytes());
        body
    };
    for core in 0..count / each {
        add(CORE, &with_mask((each > 1).into(), ((1 << each) - 1) << (core * each)));
    }
    add(NODE, &with_mask(0, all));
    add(PACKAGE, &with_mask(0, all));
    let mut group = [0u8; 24 + 40 + WORD];
    (group[0], group[2], group[24], group[25]) = (1, 1, count as u8, count as u8);
    group[64..].copy_from_slice(&(all as Word).to_le_bytes());
    add(GROUP, &group);
    let room = size.read() as usize;
    size.write(out.len() as u32);
    if room < out.len() || buffer.is_null() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    core::ptr::copy_nonoverlapping(out.as_ptr(), buffer, out.len());
    1
}
/// SYSTEM_CPU_SET_INFORMATION: je Prozessor 32 Bytes. Alle gelten als gleich schnell.
#[bridge::export]
pub unsafe extern "system" fn GetSystemCpuSetInformation(buffer: *mut [u32; 8], size: u32, needed: *mut u32, _process: u64, flags: u32) -> i32 {
    if flags != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let count = processors().0;
    needed.write(count * 32);
    if size < count * 32 || buffer.is_null() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    let each = threads_per_core(count);
    for i in 0..count {
        // Länge, Art, Nummer ab 256, dann Gruppe (2 Bytes), Prozessor, erster Prozessor desselben Kerns
        buffer.add(i as usize).write_unaligned([32, 0, 0x100 + i, i << 16 | (i / each * each) << 24, 0, 0, 0, 0]);
    }
    1
}
/// GROUP_AFFINITY
#[bridge::export]
pub unsafe extern "system" fn GetThreadGroupAffinity(thread: u64, group: *mut Word) -> i32 {
    let mut basic = [0; 6];
    if failed(NtQueryInformationThread(thread, THREAD_BASIC_INFORMATION, &mut basic, 48, core::ptr::null_mut())) {
        return 0;
    }
    group.write_bytes(0, 1 + 8 / size_of::<Word>());
    group.write(basic[4] as Word);
    1
}
/// Ein Wunsch, an den sich auch Windows nicht halten muss. Unser Kernel verteilt selbst.
#[bridge::export]
pub unsafe extern "system" fn SetThreadIdealProcessor(_thread: u64, processor: u32) -> u32 {
    /// Damit fragt man nur.
    const ASK: u32 = Word::BITS;
    if processor == ASK || processor < processors().0 { 0 } else { fail(ERROR_INVALID_PARAMETER); u32::MAX }
}

// ---- Fehlerfenster ----
/// Solche Fenster zeigt das System nie. Programme fragen aber ab, was sie eingestellt haben.
static MODE: AtomicU32 = AtomicU32::new(0);
#[bridge::export]
pub extern "system" fn SetErrorMode(mode: u32) -> u32 {
    MODE.swap(mode, Relaxed)
}
#[bridge::export]
pub extern "system" fn GetErrorMode() -> u32 {
    MODE.load(Relaxed)
}
/// `HardErrorMode` im TEB
const TEB_MODE: u64 = if size_of::<Word>() == 8 { 0x16b0 } else { 0xf28 };
#[bridge::export]
pub extern "system" fn GetThreadErrorMode() -> u32 {
    unsafe { base::thread_field::<u32>(TEB_MODE).read() }
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32 {
    if mode & !0x8003 != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let place = base::thread_field::<u32>(TEB_MODE);
    if !old.is_null() {
        old.write(place.read());
    }
    place.write(mode);
    1
}

// ---- Laufwerke ----
/// Laufwerke hängen nie in einem Ordner, darum steht am Ende immer etwas wie `C:\`.
#[bridge::export]
pub unsafe extern "system" fn GetVolumePathNameW(name: *const u16, buffer: *mut u16, size: u32) -> i32 {
    let given = text::slice(name);
    let Some(path) = file::full_path(given) else { return fail(123) };
    if crate::path::is_share(&path) {
        let root: Vec<u16> = path[..crate::path::root_length(&path)].iter().copied().chain([92]).collect();
        return if give(&root, buffer, size) as usize == root.len() { 1 } else { fail(206) };
    }
    let ended: Vec<u16> = path.iter().copied().chain([0]).collect();
    let Some(letter) = crate::drive_of(ended.as_ptr()).filter(|_| path.get(1) == Some(&58)) else { return fail(2) };
    let mut root = if given.starts_with(&[92, 92, 63, 92]) { given[..4].to_vec() } else { Vec::new() };
    root.extend([letter, 58, 92]);
    if give(&root, buffer, size) as usize == root.len() { 1 } else { fail(206) }
}
/// Wie ein Laufwerk im Kernel heißt. Genauso fangen dort die Pfade der Programme an.
#[bridge::export]
pub unsafe extern "system" fn QueryDosDeviceW(name: *const u16, buffer: *mut u16, size: u32) -> u32 {
    let drives = crate::drives();
    let mut all: Vec<String> = (0..26u8).filter(|bit| drives >> bit & 1 != 0).map(|bit| alloc::format!("{}:", char::from(65 + bit))).collect();
    let list = if name.is_null() {
        all.push("NUL".into());
        all.join("\0") + "\0\0"
    } else {
        let name = String::from_utf16_lossy(text::slice(name)).to_ascii_uppercase();
        match name.as_str() {
            "NUL" => "\\Device\\Null\0\0".into(),
            _ if all.contains(&name) && crate::drive_kind(name.as_bytes()[0]) == 4 => alloc::format!("\\Device\\LanmanRedirector\\;{name}\0\0"),
            _ if all.contains(&name) => alloc::format!("\\Device\\HarddiskVolume{}\0\0", name.as_bytes()[0] - 64),
            _ => return fail(2) as u32,
        }
    };
    if buffer.is_null() || (size as usize) < list.len() {
        return fail(ERROR_INSUFFICIENT_BUFFER) as u32;
    }
    (0..).zip(list.encode_utf16()).for_each(|(i, unit)| buffer.add(i).write(unit));
    list.len() as u32
}
/// Dieselbe Datei noch einmal, mit anderen Rechten. Geprüft wird wie bei jedem Öffnen.
#[bridge::export]
pub unsafe extern "system" fn ReOpenFile(old: u64, access: u32, share: u32, flags: u32) -> u64 {
    let mut name = vec![0u16; 0x8000];
    if change::GetFinalPathNameByHandleW(old, name.as_mut_ptr(), name.len() as u32, 0) == 0 {
        return INVALID_HANDLE;
    }
    const OPEN_EXISTING: u32 = 3;
    file::CreateFileW(name.as_ptr(), access, share, 0, OPEN_EXISTING, flags, 0)
}

// ---- Name ----
/// Nur 0 bis 7 gibt es. Einer Domäne gehört der Rechner nicht an, ihr Name ist leer.
fn computer(kind: u32) -> Option<&'static str> {
    match kind {
        0 | 4 => Some("NYUOS"),
        1 | 3 | 5 | 7 => Some("nyuos"),
        2 | 6 => Some(""),
        _ => None,
    }
}
macro_rules! computer {
    ($($name:ident $unit:ty: $convert:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(kind: u32, buffer: *mut $unit, size: *mut u32) -> i32 {
            let Some(name) = computer(kind) else { return fail(ERROR_INVALID_PARAMETER) };
            let name: Vec<$unit> = $convert(name).collect();
            let used = give(&name, buffer, size.read());
            size.write(used);
            if used as usize == name.len() { 1 } else { fail(234) }
        }
    )* };
}
computer! {
    GetComputerNameExW u16: str::encode_utf16;
    GetComputerNameExA u8: str::bytes;
}
