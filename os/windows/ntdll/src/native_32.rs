// SPDX-License-Identifier: GPL-2.0-or-later
//! Systemaufrufe, wie 32-Bit-Programme sie kennen: gleiche Namen, aber Strukturen mit kürzeren Zeigern. Umgerechnet wird
//! hier, der Kernel sieht nur die langen. Was hier fehlt, gibt es mit 32 Bit nicht.
use crate as real;
use crate::Status;
use alloc::{vec, vec::Vec};
use core::ptr::{null, null_mut};
use nt::{far, system::*, NativeText, Text, Word, FILE_NAME_INFORMATION, FILE_RENAME_INFORMATION, PROCESS_BASIC_INFORMATION, THREAD_BASIC_INFORMATION};

/// IO_STATUS_BLOCK
type Block = [Word; 2];
/// OBJECT_ATTRIBUTES
#[repr(C)]
pub struct Attributes {
    length: u32,
    root: u32,
    name: *const NativeText,
    flags: u32,
    security: u32,
    quality: u32,
}
/// Führt `work` mit den Angaben in der Form des Kernels aus. Der Ordner, ab dem ein Name zählt, bleibt dabei.
unsafe fn with(given: *const Attributes, work: impl FnOnce(*const nt::Attributes) -> Status) -> Status {
    let Some(given) = given.as_ref() else { return work(null()) };
    if given.length != size_of::<Attributes>() as u32 {
        return Status::INVALID_PARAMETER;
    }
    let mut text = Text::new(&[]);
    let mut new = nt::Attributes::new(null());
    if let Some(name) = given.name.as_ref() {
        (text.length, text.capacity, text.start) = (name.length, name.capacity, far(name.start));
        new = nt::Attributes::new(&text);
    }
    new.set_root(long(given.root));
    (new.flags, new.security, new.quality) = (given.flags, given.security.into(), given.quality.into());
    work(&new)
}
/// Mit einem langen IO_STATUS_BLOCK. Den des Programms füllt nur, wer auch bei Windows so weit kommt.
unsafe fn block(result: *mut Block, work: impl FnOnce(*mut [u64; 2]) -> Status) -> Status {
    let mut own = [u64::MAX; 2];
    let status = work(&mut own);
    if own != [u64::MAX; 2] && !result.is_null() {
        result.write([if own[0] == 0 { status.0 } else { own[0] as u32 }, own[1] as u32]);
    }
    status
}
/// Ein Handle behält sein Vorzeichen.
fn long(value: u32) -> u64 {
    value as i32 as i64 as u64
}
/// Schreibt eine umgerechnete Antwort und sagt, wie lang sie ist.
unsafe fn answer(bytes: &[u8], buffer: *mut u8, length: u32, needed: *mut u32, exact: bool) -> Status {
    if !needed.is_null() {
        needed.write(bytes.len() as u32);
    }
    let fits = if exact { length as usize == bytes.len() } else { length as usize >= bytes.len() };
    if !fits {
        return Status::INFO_LENGTH_MISMATCH;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    Status::SUCCESS
}
/// Fragt so lange mit mehr Platz, bis alles hineinpasst.
unsafe fn whole(ask: impl Fn(*mut u64, u32, *mut u32) -> Status) -> Result<Vec<u64>, Status> {
    let mut data = vec![0u64; 512];
    loop {
        let mut needed = 0;
        match ask(data.as_mut_ptr(), 8 * data.len() as u32, &mut needed) {
            Status::SUCCESS => return Ok(data),
            Status::INFO_LENGTH_MISMATCH | Status::BUFFER_TOO_SMALL | Status::BUFFER_OVERFLOW if (needed as usize) > 8 * data.len() => {
                data = vec![0; needed as usize / 8 + 512];
            }
            status => return Err(status),
        }
    }
}
fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// Aufrufe, bei denen `bridge` schon alles umrechnet
macro_rules! same {
    ($(fn $name:ident($($argument:ident: $kind:ty),* $(,)?);)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name($($argument: $kind),*) -> Status {
            real::$name($($argument),*)
        }
    )* };
}
same! {
    fn NtClose(handle: u64);
    fn NtAddAtom(name: *const u16, length: u32, atom: *mut u16);
    fn NtFindAtom(name: *const u16, length: u32, atom: *mut u16);
    fn NtDeleteAtom(atom: u16);
    fn NtAdjustPrivilegesToken(token: u64, all_off: u8, new: *const u32, length: u32, old: *mut u32, needed: *mut u32);
    fn NtQueryInformationAtom(atom: u16, class: u32, buffer: *mut u8, length: u32, needed: *mut u32);
    fn NtTerminateProcess(process: u64, status: Status);
    fn NtTerminateThread(thread: u64, status: Status);
    fn NtAllocateVirtualMemory(process: u64, base: *mut u64, zero_bits: u64, size: *mut u64, kind: u32, protection: u32);
    fn NtFreeVirtualMemory(process: u64, base: *mut u64, size: *mut u64, kind: u32);
    fn NtProtectVirtualMemory(process: u64, base: *mut u64, size: *mut u64, new: u32, old: *mut u32);
    fn NtReadVirtualMemory(process: u64, address: u64, buffer: *mut u8, size: u64, done: *mut u64);
    fn NtWriteVirtualMemory(process: u64, address: u64, buffer: *const u8, size: u64, done: *mut u64);
    fn NtSetEvent(event: u64, previous: *mut u32);
    fn NtResetEvent(event: u64, previous: *mut u32);
    fn NtReleaseSemaphore(handle: u64, count: i32, previous: *mut u32);
    fn NtReleaseMutant(mutant: u64, previous: *mut i32);
    fn NtWaitForSingleObject(handle: u64, alertable: u8, timeout: *const i64);
    fn NtDelayExecution(alertable: u8, interval: *const i64);
    fn NtYieldExecution();
    fn NtSetThreadExecutionState(flags: u32, previous: *mut u32);
    fn NtAccessCheck(descriptor: *const u8, token: u64, access: u32, mapping: *const [u32; 4], privileges: *mut u8, length: *mut u32, granted: *mut u32,
        result: *mut Status);
    fn NyuQueryGuard(which: u32, key: *mut u8);
    fn NtFlushProcessWriteBuffers();
    fn NtQueryEvent(event: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32);
    fn NtQuerySemaphore(semaphore: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32);
    fn NtQueryMutant(mutant: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32);
    fn NtQueryTimer(timer: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32);
    fn NtSetTimer(timer: u64, due: *const i64, routine: u64, context: u64, resume: u8, period: i32, previous: *mut u8);
    fn NtCancelTimer(timer: u64, state: *mut u8);
    fn NtDuplicateObject(from: u64, handle: u64, to: u64, target: *mut u64, access: u32, attributes: u32, options: u32);
    fn NtCompareObjects(first: u64, second: u64);
    fn NtOpenProcessToken(process: u64, access: u32, token: *mut u64);
    fn NtOpenThreadToken(thread: u64, access: u32, as_self: u8, token: *mut u64);
    fn NtOpenProcessTokenEx(process: u64, access: u32, attributes: u32, token: *mut u64);
    fn NtOpenThreadTokenEx(thread: u64, access: u32, as_self: u8, attributes: u32, token: *mut u64);
    fn NtImpersonateAnonymousToken(thread: u64);
    fn NtSuspendProcess(process: u64);
    fn NtResumeProcess(process: u64);
    fn NtSuspendThread(thread: u64, previous: *mut u32);
    fn NtResumeThread(thread: u64, previous: *mut u32);
    fn NtAlertThreadByThreadId(thread: u64);
    fn NtWaitForAlertByThreadId(address: u64, timeout: *const i64);
    fn NtSetInformationThread(thread: u64, class: u32, buffer: *const u32, length: u32);
    fn NtSetInformationProcess(process: u64, class: u32, buffer: *const u8, length: u32);
    fn NtSetInformationObject(handle: u64, class: u32, buffer: *const u8, length: u32);
    fn NtUnmapViewOfSection(process: u64, address: u64);
    fn NtSetIoCompletion(port: u64, key: u64, value: u64, status: Status, information: u64);
}
/// Aufrufe, die nur OBJECT_ATTRIBUTES mitbringen
macro_rules! named {
    ($(fn $name:ident($($more:ident: $kind:ty),*);)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(handle: *mut u64, access: u32, attributes: *const Attributes $(, $more: $kind)*) -> Status {
            with(attributes, |attributes| real::$name(handle, access, attributes $(, $more)*))
        }
    )* };
}
named! {
    fn NtCreateMutant(owned: u8);
    fn NtOpenMutant();
    fn NtOpenEvent();
    fn NtOpenSemaphore();
    fn NtCreateTimer(kind: u32);
    fn NtOpenTimer();
    fn NtOpenSection();
    fn NtCreateDirectoryObject();
    fn NtOpenDirectoryObject();
    fn NtOpenSymbolicLinkObject();
    fn NtOpenKey();
    fn NtOpenKeyEx(options: u32);
    fn NtCreateKey(title: u32, class: u64, options: u32, made: *mut u32);
}
#[bridge::export]
pub unsafe extern "system" fn NtCreateSymbolicLinkObject(handle: *mut u64, access: u32, attributes: *const Attributes, target: *const NativeText) -> Status {
    let mut text = Text::new(&[]);
    (text.length, text.capacity, text.start) = ((*target).length, (*target).capacity, far((*target).start));
    with(attributes, |attributes| real::NtCreateSymbolicLinkObject(handle, access, attributes, &text))
}
#[bridge::export]
pub unsafe extern "system" fn NtQuerySymbolicLinkObject(link: u64, target: *mut NativeText, needed: *mut u32) -> Status {
    let mut text = Text::new(&[]);
    (text.capacity, text.start) = ((*target).capacity, far((*target).start));
    let status = real::NtQuerySymbolicLinkObject(link, &mut text, needed);
    if status == Status::SUCCESS {
        (*target).length = text.length;
    }
    status
}
/// Holt die Einträge einzeln und stellt sie mit kürzeren Zeigern zusammen.
#[bridge::export]
pub unsafe extern "system" fn NtQueryDirectoryObject(folder: u64, buffer: *mut u8, length: u32, single: u8, restart: u8, context: *mut u32, needed: *mut u32) -> Status {
    const PAIR: usize = 16;
    let (mut found, mut used, mut restart) = (Vec::new(), PAIR, restart);
    let mut own = vec![0u64; 512];
    let end = loop {
        let before = if restart != 0 { 0 } else { context.read() };
        let status = real::NtQueryDirectoryObject(folder, own.as_mut_ptr().cast(), 4096, 1, restart, context, null_mut());
        if status.0 >> 30 != 0 {
            break if found.is_empty() { status } else { Status::SUCCESS };
        }
        // Zweimal Länge und Platz, das zweite Paar ist das leere am Ende.
        let texts = [0, 2].map(|at| core::slice::from_raw_parts(own[at + 1] as usize as *const u16, usize::from(own[at] as u16) / 2).to_vec());
        let size = PAIR + texts.iter().map(|text| 2 * text.len() + 2).sum::<usize>();
        if used + size > length as usize {
            context.write(before);
            if found.is_empty() {
                if !needed.is_null() {
                    needed.write((used + size) as u32);
                }
                return Status::BUFFER_TOO_SMALL;
            }
            break Status::MORE_ENTRIES;
        }
        (used, restart) = (used + size, 0);
        found.push(texts);
        if single != 0 {
            break Status::SUCCESS;
        }
    };
    if found.is_empty() {
        return end;
    }
    let mut text = buffer.add(PAIR * (found.len() + 1)).cast::<u16>();
    for (index, units) in found.iter().flatten().enumerate() {
        let size = 2 * units.len() as u32;
        buffer.add(8 * index).cast::<[u32; 2]>().write_unaligned([size | (size + 2) << 16, text as u32]);
        core::ptr::copy_nonoverlapping(units.as_ptr(), text, units.len());
        text.add(units.len()).write(0);
        text = text.add(units.len() + 1);
    }
    buffer.add(PAIR * found.len()).cast::<[u32; 4]>().write_unaligned([0; 4]);
    if !needed.is_null() {
        needed.write(used as u32);
    }
    end
}
#[bridge::export]
pub unsafe extern "system" fn NtCreateEvent(handle: *mut u64, access: u32, attributes: *const Attributes, kind: u32, set: u8) -> Status {
    with(attributes, |attributes| real::NtCreateEvent(handle, access, attributes as usize as u64, kind, set))
}
#[bridge::export]
pub unsafe extern "system" fn NtCreateSemaphore(handle: *mut u64, access: u32, attributes: *const Attributes, count: i32, limit: i32) -> Status {
    with(attributes, |attributes| real::NtCreateSemaphore(handle, access, attributes as usize as u64, count, limit))
}
#[bridge::export]
pub unsafe extern "system" fn NtCreateIoCompletion(handle: *mut u64, access: u32, attributes: *const Attributes, threads: u32) -> Status {
    with(attributes, |attributes| real::NtCreateIoCompletion(handle, access, attributes as usize as u64, threads))
}
#[bridge::export]
pub unsafe extern "system" fn NtRemoveIoCompletion(port: u64, key: *mut u64, value: *mut u64, result: *mut Block, timeout: *const i64) -> Status {
    block(result, |own| real::NtRemoveIoCompletion(port, key, value, own, timeout))
}
#[bridge::export]
pub unsafe extern "system" fn NtWaitForMultipleObjects(count: u32, handles: *const Word, kind: u32, alertable: u8, timeout: *const i64) -> Status {
    if !(1..=64).contains(&count) {
        return Status::INVALID_PARAMETER;
    }
    let mut all = [0; 64];
    all.iter_mut().zip(core::slice::from_raw_parts(handles, count as usize)).for_each(|(to, &from)| *to = long(from));
    real::NtWaitForMultipleObjects(count, all.as_ptr(), kind, alertable, timeout)
}
#[bridge::export]
pub unsafe extern "system" fn NtCreateThreadEx(handle: *mut u64, access: u32, attributes: *const Attributes, process: u64, entry: nt::ThreadEntry,
    argument: u64, flags: u32, zero_bits: u64, commit: u64, reserve: u64, list: u64) -> Status {
    with(attributes, |attributes| real::NtCreateThreadEx(handle, access, attributes as usize as u64, process, entry, argument, flags, zero_bits, commit,
        reserve, list))
}
#[bridge::export]
pub unsafe extern "system" fn NtOpenThread(thread: *mut u64, access: u32, attributes: *const Attributes, id: *const [Word; 2]) -> Status {
    let id = id.as_ref().map(|id| id.map(u64::from));
    with(attributes, |attributes| real::NtOpenThread(thread, access, attributes, id.as_ref().map_or(null(), |id| id)))
}
#[bridge::export]
pub unsafe extern "system" fn NtOpenProcess(process: *mut u64, access: u32, attributes: *const Attributes, id: *const [Word; 2]) -> Status {
    let id = id.as_ref().map(|id| id.map(u64::from));
    with(attributes, |attributes| real::NtOpenProcess(process, access, attributes, id.as_ref().map_or(null(), |id| id)))
}
#[bridge::export]
pub unsafe extern "system" fn NtQuerySystemTime(time: *mut i64) -> Status {
    real::NtQuerySystemTime(time.cast())
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryPerformanceCounter(counter: *mut i64, frequency: *mut i64) -> Status {
    real::NtQueryPerformanceCounter(counter.cast(), frequency.cast())
}

#[bridge::export]
pub unsafe extern "system" fn NtCreateFile(file: *mut u64, access: u32, attributes: *const Attributes, result: *mut Block, size: *const i64,
    file_attributes: u32, share: u32, disposition: u32, options: u32, extended: u64, extended_length: u32) -> Status {
    with(attributes, |attributes| block(result, |own| real::NtCreateFile(file, access, attributes, own, size as usize as u64, file_attributes, share,
        disposition, options, extended, extended_length)))
}
#[bridge::export]
pub unsafe extern "system" fn NtOpenFile(file: *mut u64, access: u32, attributes: *const Attributes, result: *mut Block, share: u32, options: u32) -> Status {
    with(attributes, |attributes| block(result, |own| real::NtOpenFile(file, access, attributes, own, share, options)))
}
#[bridge::export]
pub unsafe extern "system" fn NtReadFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, buffer: *mut u8, length: u32,
    offset: *const i64, key: u64) -> Status {
    block(result, |own| real::NtReadFile(file, event, routine, context, own, buffer, length, offset, key))
}
#[bridge::export]
pub unsafe extern "system" fn NtWriteFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, buffer: *const u8, length: u32,
    offset: *const i64, key: u64) -> Status {
    block(result, |own| real::NtWriteFile(file, event, routine, context, own, buffer, length, offset as usize as u64, key))
}
#[bridge::export]
pub unsafe extern "system" fn NtFsControlFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, code: u32, input: *const u8,
    input_length: u32, output: *mut u8, output_length: u32) -> Status {
    block(result, |own| real::NtFsControlFile(file, event, routine, context, own, code, input, input_length, output, output_length))
}
/// Das Ergebnis kommt erst später, der Kernel schreibt es darum gleich in der kurzen Form.
#[bridge::export]
pub unsafe extern "system" fn NtDeviceIoControlFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, code: u32, input: *const u8,
    input_length: u32, output: *mut u8, output_length: u32) -> Status {
    real::NtDeviceIoControlFile(file, event, routine, context, result.cast(), code, input, input_length, output, output_length)
}
#[bridge::export]
pub unsafe extern "system" fn NtCreateNamedPipeFile(file: *mut u64, access: u32, attributes: *const Attributes, result: *mut Block, share: u32,
    disposition: u32, options: u32, messages: u32, read_messages: u32, hasty: u32, limit: u32, inbound: u32, outbound: u32, timeout: *const i64) -> Status {
    with(attributes, |attributes| block(result, |own| real::NtCreateNamedPipeFile(file, access, attributes, own, share, disposition, options, messages,
        read_messages, hasty, limit, inbound, outbound, timeout)))
}
#[bridge::export]
pub unsafe extern "system" fn NtLockFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, offset: *const u64, length: *const u64,
    key: u32, at_once: u8, exclusive: u8) -> Status {
    block(result, |own| real::NtLockFile(file, event, routine, context, own, offset, length, key, at_once, exclusive))
}
#[bridge::export]
pub unsafe extern "system" fn NtUnlockFile(file: u64, result: *mut Block, offset: *const u64, length: *const u64, key: u32) -> Status {
    block(result, |own| real::NtUnlockFile(file, own, offset, length, key))
}
#[bridge::export]
pub unsafe extern "system" fn NtFlushBuffersFile(file: u64, result: *mut Block) -> Status {
    block(result, |own| real::NtFlushBuffersFile(file, own))
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryDirectoryFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, buffer: *mut u8, length: u32,
    class: u32, single: u8, pattern: *const NativeText, restart: u8) -> Status {
    let mut text = Text::new(&[]);
    let pattern = pattern.as_ref().map_or(null(), |given| {
        (text.length, text.capacity, text.start) = (given.length, given.capacity, far(given.start));
        &raw const text
    });
    block(result, |own| real::NtQueryDirectoryFile(file, event, routine, context, own, buffer, length, class, single, pattern as usize as u64, restart))
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryVolumeInformationFile(file: u64, result: *mut Block, buffer: *mut u32, length: u32, class: u32) -> Status {
    block(result, |own| real::NtQueryVolumeInformationFile(file, own, buffer, length, class))
}
#[bridge::export]
pub unsafe extern "system" fn NtSetVolumeInformationFile(file: u64, result: *mut Block, buffer: *const u32, length: u32, class: u32) -> Status {
    block(result, |own| real::NtSetVolumeInformationFile(file, own, buffer, length, class))
}
/// Diese Strukturen enthalten keine Zeiger. `buffer` muss für den Kernel trotzdem auf 8 ausgerichtet sein, ein Programm mit
/// Name und Art beginnen mit Länge und Zeiger, beide sind hier halb so groß.
#[bridge::export]
pub unsafe extern "system" fn NtQueryObject(handle: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> Status {
    if class != nt::OBJECT_NAME_INFORMATION && class != nt::OBJECT_TYPE_INFORMATION {
        return real::NtQueryObject(handle, class, buffer, length, needed);
    }
    let room = length.min(0x1_0010) + 8;
    let (mut own, mut used) = (vec![0u64; room.div_ceil(8) as usize], 0);
    let mut status = real::NtQueryObject(handle, class, own.as_mut_ptr().cast(), room, &mut used);
    if used == 0 {
        return status;
    }
    used -= 8;
    if status == Status::SUCCESS {
        let from = own.as_ptr().cast::<u8>();
        let most = u32::from(from.add(2).cast::<u16>().read());
        let head = if class == nt::OBJECT_NAME_INFORMATION { 8 } else { 96 };
        if length < used {
            status = Status::INFO_LENGTH_MISMATCH;
        } else {
            used = head + most;
            core::ptr::copy_nonoverlapping(from.add(16), buffer.add(8), used as usize - 8);
            buffer.cast::<u32>().write_unaligned(own[0] as u32);
            buffer.add(4).cast::<u32>().write_unaligned(if most == 0 { 0 } else { buffer.add(head as usize) as u32 });
        }
    }
    if !needed.is_null() {
        needed.write(used);
    }
    status
}
/// 32 Bit hat ihn vielleicht nur auf 4.
#[bridge::export]
pub unsafe extern "system" fn NtQueryInformationFile(file: u64, result: *mut Block, buffer: *mut u8, length: u32, class: u32) -> Status {
    let mut own = vec![0u64; length.min(0x1_0010).div_ceil(8) as usize];
    let mut used = [0; 2];
    let status = real::NtQueryInformationFile(file, &mut used, own.as_mut_ptr(), length.min(0x1_0010), class);
    if status == Status::SUCCESS || status == Status::BUFFER_OVERFLOW && class == FILE_NAME_INFORMATION {
        core::ptr::copy_nonoverlapping(own.as_ptr().cast(), buffer, (used[1] as usize).min(length as usize));
    }
    if !result.is_null() && (status == Status::SUCCESS || status == Status::BUFFER_OVERFLOW) {
        result.write([status.0, used[1] as u32]);
    }
    status
}
#[bridge::export]
pub unsafe extern "system" fn NtSetInformationFile(file: u64, result: *mut Block, buffer: *const u8, length: u32, class: u32) -> Status {
    let given = core::slice::from_raw_parts(buffer, length as usize);
    let mut own = vec![0u64; length.div_ceil(8) as usize + 1];
    let to = core::slice::from_raw_parts_mut(own.as_mut_ptr().cast::<u8>(), 8 * (length.div_ceil(8) as usize + 1));
    let length = if class == FILE_RENAME_INFORMATION {
        // Ersetzen, Ordner, Länge des Namens, Name: Der Ordner ist ein Handle.
        if length < 14 {
            return Status::INFO_LENGTH_MISMATCH;
        }
        to[0] = given[0];
        to[8..16].copy_from_slice(&long(u32::from_le_bytes(given[4..8].try_into().unwrap_or_default())).to_le_bytes());
        to[16..given.len() + 8].copy_from_slice(&given[8..]);
        length + 8
    } else {
        to[..given.len()].copy_from_slice(given);
        length
    };
    block(result, |used| real::NtSetInformationFile(file, used, own.as_ptr(), length, class))
}

/// MEMORY_BASIC_INFORMATION
#[bridge::export]
pub unsafe extern "system" fn NtQueryVirtualMemory(process: u64, address: u64, class: u32, buffer: *mut [u32; 7], length: u64, needed: *mut u64) -> Status {
    if class != 0 {
        return Status::INVALID_INFO_CLASS;
    }
    if length < 28 {
        return Status::INFO_LENGTH_MISMATCH;
    }
    let mut own = [0u64; 6];
    let status = real::NtQueryVirtualMemory(process, address, class, &mut own, 48, null_mut());
    if status == Status::SUCCESS {
        buffer.write([own[0] as u32, own[1] as u32, own[2] as u32, own[3] as u32, own[4] as u32, (own[4] >> 32) as u32, own[5] as u32]);
        if !needed.is_null() {
            needed.write(28);
        }
    }
    status
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryInformationThread(thread: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> Status {
    let mut own = [0; 6];
    if class != THREAD_BASIC_INFORMATION {
        return real::NtQueryInformationThread(thread, class, buffer.cast(), length, needed);
    }
    match real::NtQueryInformationThread(thread, class, &mut own, 48, null_mut()) {
        Status::SUCCESS => {}
        status => return status,
    }
    if own[1] != 0 {
        own[1] += nt::BLOCK_32;
    }
    // Status, TEB, Prozess, Thread, CPUs, Rang jetzt und Abstand zum Prozess
    let words = [own[0], own[1], own[2], own[3], own[4], own[5], own[5] >> 32].map(|word| word as u32);
    answer(&bytes(&words), buffer, length, needed, true)
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryInformationProcess(process: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> Status {
    let ask = |data, size, needed| real::NtQueryInformationProcess(process, class, data, size, needed);
    let words: Vec<u32> = match class {
        PROCESS_BASIC_INFORMATION | PROCESS_WOW64 | PROCESS_AFFINITY_MASK | PROCESS_VM_COUNTERS => {
            let size = match class {
                PROCESS_BASIC_INFORMATION => 48,
                PROCESS_VM_COUNTERS if length == 44 => 88,
                PROCESS_VM_COUNTERS => 96,
                _ => 8,
            };
            let mut own = [0u64; 12];
            match ask(own.as_mut_ptr(), size, null_mut()) {
                Status::SUCCESS => own[..size as usize / 8].iter().map(|&word| word as u32).collect(),
                status => return status,
            }
        }
        // Nur Zahlen, die in beiden Arten gleich aussehen
        nt::system::PROCESS_HANDLE_TABLE => return ask(buffer.cast(), length, needed),
        PROCESS_IMAGE_NAME | PROCESS_IMAGE_NAME_WIN32 | PROCESS_COMMAND_LINE => {
            let data = match whole(ask) {
                Ok(data) => data,
                Err(status) => return status,
            };
            // UNICODE_STRING, der Text dahinter
            let text = core::slice::from_raw_parts(data.as_ptr().add(2).cast::<u8>(), (data[0] >> 16) as usize & 0xffff);
            let mut all = bytes(&[data[0] as u32, buffer as u32 + 8]);
            all.extend(text);
            return answer(&all, buffer, length, needed, false);
        }
        _ => {
            // Eigener Platz, denn der des Programms ist vielleicht nur auf 4 ausgerichtet.
            let (mut own, mut used) = (vec![0u64; length.min(0x1_0000).div_ceil(8) as usize], 0);
            let status = ask(own.as_mut_ptr(), length.min(0x1_0000), &mut used);
            if !needed.is_null() {
                needed.write(used);
            }
            if status == Status::SUCCESS {
                core::ptr::copy_nonoverlapping(own.as_ptr().cast(), buffer, length as usize);
            }
            return status;
        }
    };
    answer(&bytes(&words), buffer, length, needed, true)
}

#[bridge::export]
pub unsafe extern "system" fn NtQuerySystemInformation(class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> Status {
    match class {
        SYSTEM_BASIC => {
            let mut own = [0u64; 8];
            match real::NtQuerySystemInformation(class, own.as_mut_ptr().cast(), 64, null_mut()) {
                Status::SUCCESS => {}
                status => return status,
            }
            let half = |at: usize| (own[at / 8] >> (at % 8 * 8)) as u32;
            // So weit reicht der Speicher eines gewöhnlichen 32-Bit-Programms.
            let words = [half(0), half(4), half(8), half(12), half(16), half(20), half(24), own[4] as u32, own[5].min(0x7ffe_ffff) as u32, own[6] as u32, half(56)];
            answer(&bytes(&words), buffer, length, needed, true)
        }
        SYSTEM_PROCESSES => match whole(|data, size, needed| real::NtQuerySystemInformation(class, data.cast(), size, needed)) {
            Ok(data) => answer(&processes(&data, buffer as u32), buffer, length, needed, false),
            Err(status) => status,
        },
        // Zahlen ohne Zeiger
        SYSTEM_PROCESSOR | SYSTEM_TIME_OF_DAY | SYSTEM_PROCESSOR_TIMES | nt::SYSTEM_MEMORY | nt::SYSTEM_RANDOM => real::NtQuerySystemInformation(class, buffer, length, needed),
        _ => Status::INVALID_INFO_CLASS,
    }
}
/// SYSTEM_PROCESS_INFORMATION aller Prozesse, dahinter jeweils die Threads und der Name. `place`: wo es liegen wird
unsafe fn processes(data: &[u64], place: u32) -> Vec<u8> {
    const HEAD: usize = 184;
    const THREAD: usize = 64;
    let mut out: Vec<u8> = Vec::new();
    let mut at = data.as_ptr().cast::<u8>();
    loop {
        let small = |place: usize| at.add(place).cast::<u32>().read_unaligned();
        let begin = out.len();
        let count = small(4) as usize;
        // Zeiten und Zähler haben in beiden Formen 64 Bit.
        out.extend(core::slice::from_raw_parts(at, 56));
        let (name_length, name) = (small(56) & 0xffff, small(64));
        let name_at = place + (begin + HEAD + THREAD * count) as u32;
        out.extend(bytes(&[name_length | (name_length + 2) << 16, if name == 0 { 0 } else { name_at }]));
        // Rang, Nummer, Elternprozess, Handles, Sitzung, Schlüssel, dann der Speicher
        out.extend(bytes(&[72, 80, 88, 96, 100, 104, 112, 120, 128, 136, 144, 152, 160, 168, 176, 184, 192, 200].map(small)));
        out.extend(core::slice::from_raw_parts(at.add(208), 48));
        for thread in 0..count {
            let from = 256 + 80 * thread;
            out.extend(core::slice::from_raw_parts(at.add(from), 24));
            out.extend(bytes(&[24, 32, 40, 48, 56, 60, 64, 68, 72].map(|place| small(from + place))));
            out.extend([0; 4]);
        }
        if name != 0 {
            out.extend(core::slice::from_raw_parts(name as *const u8, name_length as usize));
            out.extend([0; 2]);
        }
        out.resize(out.len().next_multiple_of(8), 0);
        let next = small(0) as usize;
        let length = if next == 0 { 0 } else { (out.len() - begin) as u32 };
        out[begin..begin + 4].copy_from_slice(&length.to_le_bytes());
        if next == 0 {
            return out;
        }
        at = at.add(next);
    }
}

#[bridge::export]
pub unsafe extern "system" fn NtCreateSection(section: *mut u64, access: u32, attributes: *const Attributes, size: *const i64, protection: u32, kind: u32,
    file: u64) -> Status {
    with(attributes, |attributes| real::NtCreateSection(section, access, attributes, size.cast(), protection, kind, file))
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryAttributesFile(attributes: *const Attributes, facts: *mut u8) -> Status {
    with(attributes, |attributes| real::NtQueryAttributesFile(attributes, facts.cast()))
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryFullAttributesFile(attributes: *const Attributes, facts: *mut u8) -> Status {
    with(attributes, |attributes| real::NtQueryFullAttributesFile(attributes, facts.cast()))
}
#[bridge::export]
pub unsafe extern "system" fn NtMapViewOfSection(section: u64, process: u64, base: *mut u64, zero_bits: u64, commit: u64, offset: *mut i64,
    size: *mut u64, inherit: u32, kind: u32, protection: u32) -> Status {
    real::NtMapViewOfSection(section, process, base, zero_bits, commit, offset.cast(), size, inherit, kind, protection)
}
/// Rechnet die Grenzen für die Adresse um. Wie unter Windows reicht ein Wunsch je Art.
unsafe fn wishing(list: *const nt::Wish, count: u32, work: impl FnOnce(*const nt::Wish) -> Status) -> Status {
    let (mut reach, mut own) = ([0u64; 3], [[0u64; 2]; 2]);
    if list.is_null() || count as usize > own.len() {
        return work(list);
    }
    for i in 0..count as usize {
        own[i] = list.add(i).read_unaligned();
        // Hinter kurzen Angaben steht irgendetwas.
        own[i][1] &= u64::from(u32::MAX);
        if own[i][0] == 1 {
            let given = own[i][1] as usize as *const [u32; 3];
            if given.is_null() {
                return Status::ACCESS_VIOLATION;
            }
            reach = given.read_unaligned().map(u64::from);
            own[i][1] = reach.as_ptr() as usize as u64;
        }
    }
    core::hint::black_box(&reach);
    work(own.as_ptr())
}
#[bridge::export]
pub unsafe extern "system" fn NtAllocateVirtualMemoryEx(process: u64, base: *mut u64, size: *mut u64, kind: u32, protection: u32, wishes: *const nt::Wish, count: u32) -> Status {
    wishing(wishes, count, |wishes| real::NtAllocateVirtualMemoryEx(process, base, size, kind, protection, wishes, count))
}
#[bridge::export]
pub unsafe extern "system" fn NtMapViewOfSectionEx(section: u64, process: u64, base: *mut u64, offset: *mut i64, size: *mut u64, kind: u32, protection: u32,
    wishes: *const nt::Wish, count: u32) -> Status {
    wishing(wishes, count, |wishes| real::NtMapViewOfSectionEx(section, process, base, offset.cast(), size, kind, protection, wishes, count))
}
#[bridge::export]
pub unsafe extern "system" fn NtQuerySection(section: u64, class: u32, target: *mut [u32; 4], length: u32, needed: *mut u32) -> Status {
    const SIZE: u32 = 16;
    if class == 0 && length < SIZE {
        return Status::INFO_LENGTH_MISMATCH;
    }
    let mut own = [0; 3];
    let status = real::NtQuerySection(section, class, &mut own, 24, null_mut());
    if status == Status::SUCCESS {
        target.write([0, own[1] as u32, own[2] as u32, (own[2] >> 32) as u32]);
        if !needed.is_null() {
            needed.write(SIZE);
        }
    }
    status
}
#[bridge::export]
pub unsafe extern "system" fn NtFlushVirtualMemory(process: u64, base: *mut u64, size: *mut u64, result: *mut Block) -> Status {
    block(result, |own| real::NtFlushVirtualMemory(process, base, size, own))
}
