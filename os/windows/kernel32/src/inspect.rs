// SPDX-License-Identifier: GPL-2.0-or-later
//! Was läuft gerade? Listen aus `toolhelp32` und `psapi`, dazu Priorität, Speicher und Zähler einzelner Programme.
//!
//! Die Bibliotheken anderer Programme stehen in deren Speicher. Ob man den lesen darf, entscheidet allein der Kernel.
use crate::*;
use alloc::vec;
use core::ptr::null_mut;
use nt::{access::*, system::*, Attributes, CURRENT_PROCESS, MEMORY_WORKING_SET_EX, MITIGATIONS, POLICY_DATA, POLICY_MASK, PROCESS_MITIGATION_POLICY, PAGE_READWRITE, SEC_COMMIT};
use process::{GetCurrentProcessId, GetProcessId};

const ERROR_NO_MORE_FILES: u32 = 18;
const ERROR_BAD_LENGTH: u32 = 24;
const ERROR_PARTIAL_COPY: u32 = 299;

fn number(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
fn long(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

/// Fragt so lange mit mehr Platz nach, bis die Antwort hineinpasst. Zeiger darin gelten, solange es sie gibt.
unsafe fn ask(mut call: impl FnMut(*mut u8, u32, *mut u32) -> Status) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = Vec::new();
    loop {
        let mut needed = 0;
        let status = call(data.as_mut_ptr(), data.len() as u32, &mut needed);
        if status == Status::INFO_LENGTH_MISMATCH && needed as usize > data.len() {
            // Bis zum nächsten Versuch kommt vielleicht noch etwas dazu.
            data = vec![0; needed as usize + 0x1000];
            continue;
        }
        if failed(status) {
            return None;
        }
        data.truncate(needed as usize);
        return Some(data);
    }
}
unsafe fn system(class: u32) -> Option<Vec<u8>> {
    ask(|data, size, needed| NtQuerySystemInformation(class, data, size, needed))
}
unsafe fn about(process: u64, class: u32) -> Option<Vec<u8>> {
    ask(|data, size, needed| NtQueryInformationProcess(process, class, data.cast(), size, needed))
}
/// Teilt die Liste in ihre Prozesse auf.
fn processes(list: &[u8]) -> Vec<&[u8]> {
    let (mut at, mut found) = (0, Vec::new());
    while at + PROCESS_ENTRY <= list.len() {
        let next = number(list, at) as usize;
        found.push(&list[at..if next == 0 { list.len() } else { at + next }]);
        if next == 0 {
            break;
        }
        at += next;
    }
    found
}
/// UNICODE_STRING in einer Antwort, die noch an ihrer Stelle liegt
unsafe fn text_at(data: &[u8], at: usize) -> &[u16] {
    let length = number(data, at) as usize & 0xffff;
    if length == 0 { &[] } else { core::slice::from_raw_parts(long(data, at + 8) as *const u16, length / 2) }
}

#[bridge::export]
pub unsafe extern "system" fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64 {
    let mut handle = 0;
    let attributes = Attributes::unnamed(inherit != 0);
    if failed(NtOpenProcess(&mut handle, access, &attributes, &[id.into(), 0])) { 0 } else { handle }
}

#[bridge::export]
pub unsafe extern "system" fn OpenThread(access: u32, inherit: i32, id: u32) -> u64 {
    let mut handle = 0;
    let attributes = Attributes::unnamed(inherit != 0);
    if failed(NtOpenThread(&mut handle, access, &attributes, &[0, id.into()])) { 0 } else { handle }
}

// ---- toolhelp32 ----
/// Die Listen liegen in einem Abschnitt, damit CloseHandle genügt. Vorn steht je Liste, wo sie anfängt, wie viele es sind und
/// welcher als Nächster kommt.
const LISTS: usize = 3;
const PROCESSES: usize = 0;
const THREADS: usize = 1;
const MODULES: usize = 2;
const WORD: usize = size_of::<Word>();
const HEAD: usize = LISTS * 3 * 4;
/// Größen der Einträge auf "W"
const SIZES: [usize; LISTS] = [(PROCESS_NAME + 520).next_multiple_of(WORD), 28, MODULE_NAME + 1032];
/// Ab hier unterscheiden sich 32 und 64 Bit: hinter dem ersten Zeiger.
const PROCESS_NAME: usize = if size_of::<Word>() == 8 { 44 } else { 36 };
const MODULE_NAME: usize = if size_of::<Word>() == 8 { 48 } else { 32 };
const _: () = assert!(SIZES[PROCESSES] == if size_of::<Word>() == 8 { 568 } else { 556 });

unsafe fn modules() -> Vec<[u64; 2]> {
    let mut found = vec![[0; 2]; 64];
    let count = NyuGetModules(found.as_mut_ptr(), found.len());
    found.truncate(count);
    found
}
unsafe fn read_other(process: u64, address: u64, size: usize) -> Option<Vec<u8>> {
    let (mut data, mut done) = (vec![0; size], 0);
    (address != 0 && !failed(NtReadVirtualMemory(process, address, data.as_mut_ptr(), size as u64, &mut done))).then_some(data)
}
/// Eine Bibliothek: Adresse, Größe und Pfad
type Module = (u64, u64, Vec<u16>);
/// Die Bibliotheken eines anderen Programms, aus den Listen seines Laders. `only_32`: bei einem mit 32 Bit
unsafe fn modules_of(process: u64, only_32: bool) -> Option<Vec<Module>> {
    const MOST: usize = 4096; // Das Programm könnte seine Liste im Kreis führen.
    // Ohne Umweg: Beide haben eine feste Größe, und nach der falschen fragt man besser gar nicht erst.
    let ask = |class, size: usize| {
        let mut data = [0u8; 48];
        (!failed(NtQueryInformationProcess(process, class, data.as_mut_ptr().cast(), size as u32, null_mut()))).then_some(data)
    };
    let narrow_block = long(&ask(PROCESS_WOW64, WORD as usize)?, 0);
    if WORD == 4 && narrow_block == 0 {
        fail(ERROR_PARTIAL_COPY);
        return None;
    }
    let is_32 = WORD == 4 || only_32;
    let block = if is_32 { narrow_block } else { long(&ask(0, 48)?, 8) };
    if block == 0 {
        return Some(Vec::new());
    }
    // Wo im PEB die Listen stehen, wo darin die erste, und Basis, Größe und Pfad eines Eintrags
    let (lists, first, [base, size, path], word) = if is_32 { (0x0c, 0x0c, [0x18, 0x20, 0x24], 4) } else { (0x18, 0x10, [0x30, 0x40, 0x48], 8) };
    let pointer = |data: &[u8], at: usize| if word == 4 { number(data, at).into() } else { long(data, at) };
    let start = pointer(&read_other(process, block + lists, word)?, 0);
    let (mut found, mut at) = (Vec::new(), start + first);
    if start == 0 {
        return Some(found);
    }
    let end = at;
    while found.len() < MOST {
        at = pointer(&read_other(process, at, word)?, 0);
        if at == end || at == 0 {
            break;
        }
        let entry = read_other(process, at, 0x58)?;
        let length = number(&entry, path) as usize & 0xfffe;
        let text = if length == 0 { Vec::new() } else { read_other(process, pointer(&entry, path + word), length)? };
        found.push((pointer(&entry, base), number(&entry, size).into(), text.as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect()));
    }
    Some(found)
}
unsafe fn own_modules() -> Vec<Module> {
    modules().into_iter().filter_map(|[base, size]| Some((base, size, module::path(base)?))).collect()
}
fn put(entry: &mut [u8], at: usize, value: u32) {
    entry[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
/// Text mit 0 am Ende, höchstens so lang, wie Platz ist
fn put_text(entry: &mut [u8], at: usize, room: usize, text: &[u16]) {
    for (i, unit) in text.iter().take(room - 1).enumerate() {
        entry[at + 2 * i..at + 2 * i + 2].copy_from_slice(&unit.to_le_bytes());
    }
}
fn last_part(path: &[u16]) -> &[u16] {
    path.rsplit(|&unit| unit == u16::from(b'\\')).next().unwrap_or(path)
}

#[bridge::export]
pub unsafe extern "system" fn CreateToolhelp32Snapshot(flags: u32, id: u32) -> u64 {
    const PROCESS: u32 = 2;
    const THREAD: u32 = 4;
    const MODULE: u32 = 8;
    const MODULE_32: u32 = 0x10; // allein erlaubt, aber dann ist die Liste leer
    const INHERIT: u32 = 0x8000_0000;
    let refuse = |error| {
        fail(error);
        INVALID_HANDLE
    };
    if flags & 1 != 0 {
        return refuse(ERROR_NOT_SUPPORTED); // Was im Heap liegt, zählt niemand mit.
    }
    if flags & (PROCESS | THREAD | MODULE | MODULE_32) == 0 {
        return refuse(ERROR_INVALID_PARAMETER);
    }
    let mut lists: [Vec<u8>; LISTS] = Default::default();
    if flags & (PROCESS | THREAD) != 0 {
        let Some(list) = system(SYSTEM_PROCESSES) else { return INVALID_HANDLE };
        for process in processes(&list) {
            let (id, threads) = (number(process, 80), number(process, 4));
            if flags & PROCESS != 0 {
                let mut entry = [0; SIZES[PROCESSES]];
                for (at, value) in [(0, SIZES[PROCESSES] as u32), (8, id), (PROCESS_NAME - 16, threads), (PROCESS_NAME - 12, number(process, 88)), (PROCESS_NAME - 8, number(process, 72))] {
                    put(&mut entry, at, value);
                }
                let name: Vec<u16> = if id == 0 { "[System Process]".encode_utf16().collect() } else { text_at(process, 56).to_vec() };
                put_text(&mut entry, PROCESS_NAME, 260, &name);
                lists[PROCESSES].extend(entry);
            }
            if flags & THREAD != 0 {
                for thread in (0..threads as usize).map(|i| &process[PROCESS_ENTRY + i * THREAD_ENTRY..]) {
                    let mut entry = [0; SIZES[THREADS]];
                    for (at, value) in [(0, SIZES[THREADS] as u32), (8, number(thread, 48)), (12, id), (16, number(thread, 60))] {
                        put(&mut entry, at, value);
                    }
                    lists[THREADS].extend(entry);
                }
            }
        }
    }
    if flags & MODULE != 0 {
        let id = if id == 0 { GetCurrentProcessId() } else { id };
        let found = if id == GetCurrentProcessId() {
            Some(own_modules())
        } else {
            let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, id);
            if process == 0 {
                return INVALID_HANDLE;
            }
            let mut found = modules_of(process, false);
            if WORD == 8 && flags & MODULE_32 != 0 {
                if let (Some(found), Some(more)) = (&mut found, modules_of(process, true)) {
                    found.extend(more);
                }
            }
            NtClose(process);
            found
        };
        let Some(found) = found else { return INVALID_HANDLE };
        for (base, size, path) in found {
            let mut entry = vec![0; SIZES[MODULES]];
            for (at, value) in [(0, SIZES[MODULES] as u32), (4, 1), (8, id), (12, 0xffff), (16, 0xffff), (MODULE_NAME - 2 * WORD, size as u32)] {
                put(&mut entry, at, value);
            }
            for at in [MODULE_NAME - 3 * WORD, MODULE_NAME - WORD] {
                entry[at..at + WORD].copy_from_slice(&base.to_le_bytes()[..WORD]);
            }
            put_text(&mut entry, MODULE_NAME, 256, last_part(&path));
            put_text(&mut entry, MODULE_NAME + 512, 260, &path);
            lists[MODULES].extend(entry);
        }
    }
    let size = (HEAD + lists.iter().map(Vec::len).sum::<usize>()) as u64;
    let attributes = Attributes::unnamed(flags & INHERIT != 0);
    let mut section = 0;
    if failed(NtCreateSection(&mut section, SECTION_ALL, &attributes, &size, PAGE_READWRITE, SEC_COMMIT, 0)) {
        return INVALID_HANDLE;
    }
    let view = mapping::MapViewOfFile(section, SECTION_MAP_WRITE, 0, 0, 0);
    if view == 0 {
        NtClose(section);
        return INVALID_HANDLE;
    }
    let mut at = HEAD;
    for (i, list) in lists.iter().enumerate() {
        (view as *mut [u32; 3]).add(i).write([at as u32, (list.len() / SIZES[i]) as u32, 0]);
        core::ptr::copy_nonoverlapping(list.as_ptr(), (view as *mut u8).add(at), list.len());
        at += list.len();
    }
    mapping::UnmapViewOfFile(view);
    section
}
/// Der nächste Eintrag einer Liste, `first`: wieder von vorn
unsafe fn next(snapshot: u64, list: usize, first: bool) -> Option<Vec<u8>> {
    let view = mapping::MapViewOfFile(snapshot, SECTION_MAP_WRITE, 0, 0, 0);
    if view == 0 {
        return None;
    }
    let head = (view as *mut [u32; 3]).add(list);
    let [start, count, now] = head.read();
    let now = if first { 0 } else { now };
    let found = (now < count).then(|| {
        head.write([start, count, now + 1]);
        let at = start as usize + now as usize * SIZES[list];
        core::slice::from_raw_parts((view as *const u8).add(at), SIZES[list]).to_vec()
    });
    mapping::UnmapViewOfFile(view);
    if found.is_none() {
        fail(ERROR_NO_MORE_FILES);
    }
    found
}
/// `texts`: Stelle und Platz in Zeichen. Auf "A" ist jedes davon nur halb so lang.
unsafe fn give_next(snapshot: u64, list: usize, first: bool, target: *mut u8, texts: &[(usize, usize)], is_narrow: bool) -> i32 {
    let mut size = SIZES[list];
    if is_narrow {
        size = (texts[0].0 + texts.iter().map(|text| text.1).sum::<usize>()).next_multiple_of(WORD);
    }
    if target.is_null() || (target.cast::<u32>().read() as usize) < size {
        return fail(ERROR_BAD_LENGTH);
    }
    let Some(entry) = next(snapshot, list, first) else { return 0 };
    if !is_narrow {
        core::ptr::copy_nonoverlapping(entry.as_ptr(), target, size);
        return 1;
    }
    let mut result = entry[..texts[0].0].to_vec();
    result[..4].copy_from_slice(&(size as u32).to_le_bytes());
    for &(at, room) in texts {
        let wide: Vec<u16> = entry[at..at + 2 * room].as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).take_while(|&unit| unit != 0).collect();
        let mut text = narrow(&wide);
        text.truncate(room - 1);
        text.resize(room, 0);
        result.extend(text);
    }
    core::ptr::copy_nonoverlapping(result.as_ptr(), target, result.len());
    1
}
macro_rules! steps {
    ($($name:ident = $list:expr, $first:expr, $texts:expr, $narrow:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(snapshot: u64, entry: *mut u8) -> i32 {
            give_next(snapshot, $list, $first, entry, &$texts, $narrow)
        }
    )* };
}
steps! {
    Process32FirstW = PROCESSES, true, [(PROCESS_NAME, 260)], false;
    Process32NextW = PROCESSES, false, [(PROCESS_NAME, 260)], false;
    Process32First = PROCESSES, true, [(PROCESS_NAME, 260)], true;
    Process32Next = PROCESSES, false, [(PROCESS_NAME, 260)], true;
    Thread32First = THREADS, true, [], false;
    Thread32Next = THREADS, false, [], false;
    Module32FirstW = MODULES, true, [(MODULE_NAME, 256), (MODULE_NAME + 512, 260)], false;
    Module32NextW = MODULES, false, [(MODULE_NAME, 256), (MODULE_NAME + 512, 260)], false;
    Module32First = MODULES, true, [(MODULE_NAME, 256), (MODULE_NAME + 512, 260)], true;
    Module32Next = MODULES, false, [(MODULE_NAME, 256), (MODULE_NAME + 512, 260)], true;
}

// ---- psapi ----
/// `list` hat je Seite die Adresse und Platz für die Antwort.
#[bridge::export]
pub unsafe extern "system" fn K32QueryWorkingSetEx(process: u64, list: *mut [nt::Word; 2], size: u32) -> i32 {
    const TOGETHER: usize = 64;
    let count = size as usize / size_of::<[nt::Word; 2]>();
    if count == 0 {
        return fail(24);
    }
    if list.is_null() {
        return fail(998);
    }
    // Der Kernel rechnet auch mit 32 Bit in breiten Feldern.
    for part in core::slice::from_raw_parts_mut(list, count).chunks_mut(TOGETHER) {
        let mut own = [[0u64; 2]; TOGETHER];
        part.iter().zip(&mut own).for_each(|(entry, own)| own[0] = entry[0] as u64);
        let status = NtQueryVirtualMemory(process, 0, MEMORY_WORKING_SET_EX, own.as_mut_ptr().cast(), 16 * part.len() as u64, null_mut());
        if done(status) == 0 {
            return 0;
        }
        part.iter_mut().zip(&own).for_each(|(entry, own)| entry[1] = own[1] as nt::Word);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn K32EnumProcesses(ids: *mut u32, size: u32, used: *mut u32) -> i32 {
    let Some(list) = system(SYSTEM_PROCESSES) else { return 0 };
    let mut count = 0;
    for process in processes(&list).into_iter().take(size as usize / 4) {
        ids.add(count).write(number(process, 80));
        count += 1;
    }
    used.write(4 * count as u32);
    1
}
#[bridge::export]
pub unsafe extern "system" fn K32GetProcessMemoryInfo(process: u64, target: *mut u8, size: u32) -> i32 {
    // PROCESS_MEMORY_COUNTERS, mit PrivateUsage, und mit PrivateWorkingSetSize und SharedCommitUsage
    let Some(counters) = about(process, PROCESS_VM_COUNTERS) else { return 0 };
    // Größe und Seitenfehler, dann so breite Zahlen wie ein Zeiger, ganz hinten eine mit 64 Bit
    const WORD: u32 = size_of::<Word>() as u32;
    let count = match size {
        size if size >= 8 + 9 * WORD + 16 => 11,
        size if size >= 8 + 9 * WORD => 9,
        size if size >= 8 + 8 * WORD => 8,
        _ => return fail(ERROR_INSUFFICIENT_BUFFER),
    };
    target.cast::<[u32; 2]>().write_unaligned([if count == 11 { 8 + 9 * WORD + 16 } else { 8 + count * WORD }, number(&counters, 16)]);
    for (i, from) in [24, 32, 40, 48, 56, 64, 72, 80, 88].into_iter().enumerate().take(count as usize) {
        target.add(8).cast::<Word>().add(i).write_unaligned(long(&counters, from) as Word);
    }
    if count == 11 {
        target.add(8 + 9 * WORD as usize).cast::<[u64; 2]>().write_unaligned([long(&counters, 88), 0]);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn K32GetPerformanceInfo(target: *mut u8, size: u32) -> i32 {
    // Größe, zehn Zahlen so breit wie ein Zeiger, drei mit 32 Bit
    const WHOLE: u32 = (size_of::<[Word; 11]>() + 12).next_multiple_of(size_of::<Word>()) as u32;
    if size < WHOLE {
        return fail(ERROR_BAD_LENGTH);
    }
    let (Some(basic), Some(load), Some(list)) = (system(SYSTEM_BASIC), system(SYSTEM_PERFORMANCE), system(SYSTEM_PROCESSES)) else { return 0 };
    let field = |at| u64::from(number(&load, at));
    let all = processes(&list);
    let sum = |at| all.iter().map(|process| number(process, at)).sum::<u32>();
    // Belegt, Grenze, Spitze, vorhanden, frei, dann der Kernel, über den es nichts zu sagen gibt, und die Seitengröße
    let sizes = [field(48), field(52), field(56), number(&basic, 12).into(), field(44), 0, 0, 0, 0, 4096];
    target.cast::<Word>().write(WHOLE as Word);
    sizes.iter().enumerate().for_each(|(i, &size)| target.cast::<Word>().add(1 + i).write(size as Word));
    target.add(size_of::<[Word; 11]>()).cast::<[u32; 3]>().write([sum(96), all.len() as u32, sum(4)]);
    1
}
unsafe fn is_own(process: u64) -> bool {
    process == CURRENT_PROCESS || GetProcessId(process) == GetCurrentProcessId()
}
#[bridge::export]
pub unsafe extern "system" fn K32EnumProcessModules(process: u64, target: *mut nt::Word, size: u32, needed: *mut u32) -> i32 {
    list_modules(process, target, size, needed, false)
}
unsafe fn list_modules(process: u64, target: *mut nt::Word, size: u32, needed: *mut u32, only_32: bool) -> i32 {
    let found = if is_own(process) { Some(own_modules()) } else { modules_of(process, only_32) };
    let Some(found) = found else { return 0 };
    for (i, module) in found.iter().take(size as usize / size_of::<Word>()).enumerate() {
        target.add(i).write(module.0 as Word);
    }
    needed.write((size_of::<Word>() * found.len()) as u32);
    1
}
#[bridge::export]
pub unsafe extern "system" fn K32EnumProcessModulesEx(process: u64, target: *mut nt::Word, size: u32, needed: *mut u32, which: u32) -> i32 {
    const ONLY_32: u32 = 1;
    if which > 3 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    list_modules(process, target, size, needed, which == ONLY_32)
}
#[bridge::export]
pub unsafe extern "system" fn K32GetModuleInformation(process: u64, module: u64, target: *mut [nt::Word; 3], size: u32) -> i32 {
    if (size as usize) < size_of::<[Word; 3]>() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    let found = if is_own(process) { Some(own_modules()) } else { all_modules_of(process) };
    let Some(found) = found else { return 0 };
    let Some((base, size, _)) = found.into_iter().find(|found| found.0 == module) else { return fail(6) };
    // Der Einsprung steht im Kopf der Datei.
    let read = |at| read_other(process, at, 4).map(|data| number(&data, 0));
    let Some(entry) = read(base + 0x3c).and_then(|header| read(base + u64::from(header) + 40)) else { return 0 };
    target.write([base, size, if entry == 0 { 0 } else { base + u64::from(entry) }].map(|value| value as Word));
    1
}
unsafe fn all_modules_of(process: u64) -> Option<Vec<Module>> {
    let mut found = modules_of(process, false)?;
    if WORD == 8 {
        found.extend(modules_of(process, true)?);
    }
    Some(found)
}
/// Pfad eines Moduls. Das Programm selbst (0) kennt man auch bei anderen.
unsafe fn module_path(process: u64, module: u64) -> Option<Vec<u16>> {
    if is_own(process) {
        return module::path(module);
    }
    if module != 0 {
        let found = all_modules_of(process)?.into_iter().find(|found| found.0 == module);
        if found.is_none() {
            fail(6);
        }
        return found.map(|found| found.2);
    }
    image_name(process, PROCESS_IMAGE_NAME_WIN32)
}
unsafe fn image_name(process: u64, class: u32) -> Option<Vec<u16>> {
    about(process, class).map(|answer| text_at(&answer, 0).to_vec())
}
#[bridge::export]
pub unsafe extern "system" fn K32GetModuleFileNameExW(process: u64, module: u64, buffer: *mut u16, size: u32) -> u32 {
    module_path(process, module).map_or(0, |path| module::give_cut(&path, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn K32GetModuleFileNameExA(process: u64, module: u64, buffer: *mut u8, size: u32) -> u32 {
    module_path(process, module).map_or(0, |path| module::give_cut(&narrow(&path), buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn K32GetModuleBaseNameW(process: u64, module: u64, buffer: *mut u16, size: u32) -> u32 {
    module_path(process, module).map_or(0, |path| module::give_cut(last_part(&path), buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn K32GetModuleBaseNameA(process: u64, module: u64, buffer: *mut u8, size: u32) -> u32 {
    module_path(process, module).map_or(0, |path| module::give_cut(&narrow(last_part(&path)), buffer, size))
}
unsafe fn give_image<T: Copy + Default>(text: &[T], buffer: *mut T, size: u32) -> u32 {
    if give(text, buffer, size) as usize == text.len() { text.len() as u32 } else { fail(ERROR_INSUFFICIENT_BUFFER) as u32 }
}
#[bridge::export]
pub unsafe extern "system" fn K32GetProcessImageFileNameW(process: u64, buffer: *mut u16, size: u32) -> u32 {
    image_name(process, PROCESS_IMAGE_NAME).map_or(0, |path| give_image(&path, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn K32GetProcessImageFileNameA(process: u64, buffer: *mut u8, size: u32) -> u32 {
    image_name(process, PROCESS_IMAGE_NAME).map_or(0, |path| give_image(&narrow(&path), buffer, size))
}
/// Welche Datei hinter einer Adresse steckt, mit dem Gerät statt des Laufwerks. Bekannt ist das nur von eigenen Bibliotheken.
unsafe fn mapped_name(process: u64, address: u64) -> Option<Vec<u16>> {
    let refuse = |error| {
        fail(error);
        None
    };
    if !is_own(process) {
        return refuse(ERROR_NOT_SUPPORTED);
    }
    let module = RtlPcToFileHeader(address, &mut 0);
    if module == 0 {
        return refuse(ERROR_NOT_SUPPORTED);
    }
    let path = module::path(module)?;
    match path[..] {
        [letter, colon, ..] if colon == u16::from(b':') => {
            let number = (letter & !0x20).wrapping_sub(b'A'.into()).wrapping_add(1);
            Some(alloc::format!(r"\Device\HarddiskVolume{number}").encode_utf16().chain(path[2..].iter().copied()).collect())
        }
        _ => refuse(ERROR_NOT_SUPPORTED),
    }
}
#[bridge::export]
pub unsafe extern "system" fn K32GetMappedFileNameW(process: u64, address: u64, buffer: *mut u16, size: u32) -> u32 {
    mapped_name(process, address).map_or(0, |path| module::give_cut(&path, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn K32GetMappedFileNameA(process: u64, address: u64, buffer: *mut u8, size: u32) -> u32 {
    mapped_name(process, address).map_or(0, |path| module::give_cut(&narrow(&path), buffer, size))
}
/// Seiten hergeben muss niemand, das macht der Kernel selbst, wenn es eng wird.
#[bridge::export]
pub unsafe extern "system" fn K32EmptyWorkingSet(process: u64) -> i32 {
    i32::from(GetProcessId(process) != 0)
}

unsafe fn image_path(process: u64, flags: u32) -> Option<Vec<u16>> {
    match flags {
        0 => image_name(process, PROCESS_IMAGE_NAME_WIN32),
        1 => image_name(process, PROCESS_IMAGE_NAME),
        _ => {
            fail(ERROR_INVALID_PARAMETER);
            None
        }
    }
}
unsafe fn give_path<T: Copy + Default>(path: &[T], buffer: *mut T, size: *mut u32) -> i32 {
    if give(path, buffer, size.read()) as usize != path.len() {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    size.write(path.len() as u32);
    1
}
#[bridge::export]
pub unsafe extern "system" fn QueryFullProcessImageNameW(process: u64, flags: u32, buffer: *mut u16, size: *mut u32) -> i32 {
    image_path(process, flags).map_or(0, |path| give_path(&path, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn QueryFullProcessImageNameA(process: u64, flags: u32, buffer: *mut u8, size: *mut u32) -> i32 {
    image_path(process, flags).map_or(0, |path| give_path(&narrow(&path), buffer, size))
}

// ---- Zähler und Priorität ----
/// Leerlauf, Kernel samt Leerlauf, Programme
#[bridge::export]
pub unsafe extern "system" fn GetSystemTimes(idle: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32 {
    let Some(times) = system(SYSTEM_PROCESSOR_TIMES) else { return 0 };
    for (i, target) in [idle, kernel, user].into_iter().enumerate().filter(|(_, target)| !target.is_null()) {
        target.write_unaligned(times.chunks(48).map(|cpu| long(cpu, 8 * i)).sum());
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessIoCounters(process: u64, target: *mut [nt::Full; 6]) -> i32 {
    done(NtQueryInformationProcess(process, PROCESS_IO_COUNTERS, target.cast(), 48, null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessHandleCount(process: u64, count: *mut u32) -> i32 {
    done(NtQueryInformationProcess(process, PROCESS_HANDLE_COUNT, count.cast(), 4, null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessAffinityMask(process: u64, own: *mut u64, system: *mut u64) -> i32 {
    system.write(crate::system::processors().1);
    done(NtQueryInformationProcess(process, PROCESS_AFFINITY_MASK, own, 8, null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn SetProcessAffinityMask(process: u64, mask: u64) -> i32 {
    done(NtSetInformationProcess(process, PROCESS_AFFINITY_MASK, (&raw const mask).cast(), 8))
}
/// Die Sitzung dieses Programms. Eine andere kann ein Programm nicht sehen.
#[bridge::export]
pub unsafe extern "system" fn WTSGetActiveConsoleSessionId() -> u32 {
    let mut session = u32::MAX;
    ProcessIdToSessionId(process::GetCurrentProcessId(), &mut session);
    session
}
#[bridge::export]
pub unsafe extern "system" fn ProcessIdToSessionId(id: u32, session: *mut u32) -> i32 {
    let process = OpenProcess(PROCESS_QUERY_LIMITED, 0, id);
    if process == 0 {
        return 0;
    }
    let status = NtQueryInformationProcess(process, PROCESS_SESSION, session.cast(), 4, null_mut());
    NtClose(process);
    done(status)
}

/// Prioritätsklasse bei Win32 und beim Kernel
const CLASSES: [(u32, u8); 6] = [(0x40, 1), (0x4000, 5), (0x20, 2), (0x8000, 6), (0x80, 3), (0x100, 4)];
#[bridge::export]
pub unsafe extern "system" fn GetPriorityClass(process: u64) -> u32 {
    let mut class = [0u8; 2];
    if failed(NtQueryInformationProcess(process, PROCESS_PRIORITY_CLASS, class.as_mut_ptr().cast(), 2, null_mut())) {
        return 0;
    }
    CLASSES.iter().find(|known| known.1 == class[1]).map_or(0, |known| known.0)
}
#[bridge::export]
pub unsafe extern "system" fn SetPriorityClass(process: u64, class: u32) -> i32 {
    // Im Hintergrund arbeiten und wieder zurück: nur für sich selbst
    const BACKGROUND_BEGIN: u32 = 0x10_0000;
    const BACKGROUND_END: u32 = 0x20_0000;
    let set = |process, class| {
        done(NtSetInformationProcess(process, PROCESS_PRIORITY_CLASS, [0u8, class].as_ptr(), 2))
    };
    match class {
        BACKGROUND_BEGIN | BACKGROUND_END if process != CURRENT_PROCESS => fail(ERROR_INVALID_PARAMETER),
        BACKGROUND_BEGIN => set(process, 1),
        BACKGROUND_END => set(process, 2),
        _ => {
            let Some(&(_, wanted)) = CLASSES.iter().find(|known| known.0 & class != 0) else { return fail(ERROR_INVALID_PARAMETER) };
            // Ohne die Erlaubnis für Echtzeit wird es wie bei Windows die höchste gewöhnliche.
            let status = NtSetInformationProcess(process, PROCESS_PRIORITY_CLASS, [0, wanted].as_ptr(), 2);
            if status == Status::PRIVILEGE_NOT_HELD { set(process, 3) } else { done(status) }
        }
    }
}
/// So viel über oder unter der Klasse des Prozesses
#[bridge::export]
pub unsafe extern "system" fn SetThreadPriority(thread: u64, priority: i32) -> i32 {
    match NtSetInformationThread(thread, nt::THREAD_BASE_PRIORITY, (&raw const priority).cast(), 4) {
        Status::OBJECT_NAME_COLLISION if priority as u32 == nt::THREAD_BACKGROUND_BEGIN => fail(400), // ERROR_THREAD_MODE_ALREADY_BACKGROUND
        Status::NOT_FOUND if priority as u32 == nt::THREAD_BACKGROUND_END => fail(401), // ERROR_THREAD_MODE_NOT_BACKGROUND
        status => done(status),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetThreadPriority(thread: u64) -> i32 {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if failed(status) { i32::MAX } else { (basic[5] >> 32) as i32 }
}

/// Läuft das Programm mit 32 Bit? `None`: Das darf der Aufrufer nicht wissen, der Fehler steht schon fest.
unsafe fn is_32(process: u64) -> Option<bool> {
    let mut block = 0;
    let status = NtQueryInformationProcess(process, PROCESS_WOW64, &mut block, 8, null_mut());
    (!failed(status)).then_some(block != 0)
}
#[bridge::export]
pub unsafe extern "system" fn IsWow64Process(process: u64, answer: *mut i32) -> i32 {
    let Some(is_32) = is_32(process) else { return 0 };
    answer.write(is_32.into());
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsWow64Process2(process: u64, machine: *mut u16, native: *mut u16) -> i32 {
    let Some(is_32) = is_32(process) else { return 0 };
    machine.write(if is_32 { 0x014c } else { 0 });
    if !native.is_null() {
        native.write(0x8664);
    }
    1
}

/// Tabellen der Firmware. Das Ergebnis ist ihre Länge, auch wenn der Platz nicht reicht. 0 = gibt es nicht
unsafe fn firmware(provider: u32, action: u32, table: u32, buffer: *mut u8, size: u32) -> u32 {
    let mut data = vec![0u8; 16];
    for (i, value) in [provider, action, table].into_iter().enumerate() {
        data[4 * i..4 * i + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mut needed = 0;
    let mut status = NtQuerySystemInformation(SYSTEM_FIRMWARE, data.as_mut_ptr(), 16, &mut needed);
    if status == Status::BUFFER_TOO_SMALL {
        data.resize(needed as usize, 0);
        status = NtQuerySystemInformation(SYSTEM_FIRMWARE, data.as_mut_ptr(), needed, &mut needed);
    }
    if failed(status) {
        return 0;
    }
    let content = &data[16..];
    if size < content.len() as u32 {
        SetLastError(122); // ERROR_INSUFFICIENT_BUFFER
    } else {
        buffer.copy_from_nonoverlapping(content.as_ptr(), content.len());
    }
    content.len() as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemFirmwareTable(provider: u32, table: u32, buffer: *mut u8, size: u32) -> u32 {
    firmware(provider, FIRMWARE_GET, table, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn EnumSystemFirmwareTables(provider: u32, buffer: *mut u8, size: u32) -> u32 {
    firmware(provider, FIRMWARE_LIST, 0, buffer, size)
}

/// Schutzregeln, siehe `rules` im Kernel. Setzen geht nur für sich selbst, und nie wieder zurück.
#[bridge::export]
pub unsafe extern "system" fn SetProcessMitigationPolicy(policy: u32, buffer: *const u32, size: u64) -> i32 {
    if size != 4 || policy == POLICY_MASK {
        return fail(ERROR_INVALID_PARAMETER);
    }
    done(NtSetInformationProcess(CURRENT_PROCESS, PROCESS_MITIGATION_POLICY, [policy, buffer.read_unaligned()].as_ptr().cast(), 8))
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessMitigationPolicy(process: u64, policy: u32, buffer: *mut u32, size: u64) -> i32 {
    if policy == POLICY_MASK {
        if size < 8 {
            return fail(ERROR_INVALID_PARAMETER);
        }
        core::ptr::copy_nonoverlapping(MITIGATIONS.as_ptr(), buffer.cast(), if size < 16 { 1 } else { 2 });
        return 1;
    }
    if size != if policy == POLICY_DATA { 8 } else { 4 } {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut answer = [policy, 0];
    let status = NtQueryInformationProcess(process, PROCESS_MITIGATION_POLICY, answer.as_mut_ptr().cast(), 8, null_mut());
    if failed(status) {
        return 0;
    }
    // Stark verwürfelte Adressen brauchen 64 Bit.
    if cfg!(target_arch = "x86") && policy == 1 {
        answer[1] &= !4;
    }
    buffer.write_unaligned(answer[1]);
    if policy == POLICY_DATA {
        buffer.add(1).write_unaligned(1); // für immer
    }
    1
}

/// THREAD_INFORMATION_CLASS. The others are about memory priority and saving power, there is nothing like that here.
const THREAD_CODE: u32 = 2;
/// One thread asks to make code although its process gave that up. That works only where the rule allows such exceptions.
#[bridge::export]
pub unsafe extern "system" fn SetThreadInformation(thread: u64, kind: u32, value: *const u32, size: u32) -> i32 {
    match kind {
        THREAD_CODE => done(NtSetInformationThread(thread, nt::THREAD_DYNAMIC_CODE, value.cast(), size)),
        _ => fail(ERROR_NOT_SUPPORTED),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetThreadInformation(thread: u64, kind: u32, value: *mut u32, size: u32) -> i32 {
    if kind != THREAD_CODE {
        return fail(ERROR_NOT_SUPPORTED);
    }
    let mut answer = [0u64; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_DYNAMIC_CODE, &mut answer, size, null_mut());
    if status == Status::SUCCESS {
        value.write_unaligned(answer[0] as u32);
    }
    done(status)
}

/// Was ein Programm sich wünscht. Seiten holt sich der Kernel hier nie zurück, es ändert also nichts.
static WISHES: client::Mutex<[usize; 2]> = client::Mutex::new([50 << 12, 345 << 12]);
#[bridge::export]
pub unsafe extern "system" fn GetProcessWorkingSetSize(process: u64, least: *mut usize, most: *mut usize) -> i32 {
    if GetProcessId(process) == 0 {
        return 0;
    }
    let wishes = *WISHES.lock();
    least.write(wishes[0]);
    most.write(wishes[1]);
    1
}
/// Fest sind die Grenzen nie: 2 und 8 sagen das für die untere und die obere.
#[bridge::export]
pub unsafe extern "system" fn GetProcessWorkingSetSizeEx(process: u64, least: *mut usize, most: *mut usize, flags: *mut u32) -> i32 {
    if GetProcessWorkingSetSize(process, least, most) == 0 {
        return 0;
    }
    flags.write(2 | 8);
    1
}
/// `flags`: ob die Grenzen fest sein sollen, je Grenze zwei Bits für ja und nein
#[bridge::export]
pub unsafe extern "system" fn SetProcessWorkingSetSizeEx(process: u64, least: usize, most: usize, flags: u32) -> i32 {
    if flags > 15 || flags & 3 == 3 || flags & 12 == 12 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    SetProcessWorkingSetSize(process, least, most)
}
#[bridge::export]
pub unsafe extern "system" fn SetProcessWorkingSetSize(process: u64, least: usize, most: usize) -> i32 {
    const SMALLEST: usize = 20 << 12;
    if GetProcessId(process) == 0 {
        return 0;
    }
    // Zweimal -1 heißt: jetzt alles hergeben.
    if least == usize::MAX && most == usize::MAX {
        return 1;
    }
    if least == 0 || least > most {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if GetProcessId(process) == process::GetCurrentProcessId() {
        *WISHES.lock() = [least, most].map(|size| size.max(SMALLEST));
    }
    1
}
