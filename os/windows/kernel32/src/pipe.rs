// SPDX-License-Identifier: GPL-2.0-or-later
//! Leitungen zwischen Programmen. Aufträge im Hintergrund (FILE_FLAG_OVERLAPPED) stehen in `background`.
use crate::{file::{finish, Overlapped}, *};
use base::text::slice;
use core::ptr::{null, null_mut};
use nt::{access::*, net::{REQUEST_ACCEPT, REQUEST_RECEIVE}, pipe::*, *};

pub const OVERLAPPED_FLAG: u32 = 0x4000_0000;
const FIRST: u32 = 0x8_0000;
const WAIT_FOREVER: u32 = u32::MAX;

/// What follows `\\.\pipe\`, `\\?\pipe\` or `\??\pipe\`, also written with /
pub fn name_of(name: &[u16]) -> Option<&[u16]> {
    let (start, rest) = name.split_at_checked(9)?;
    let fits = |c: u16, wanted: u8| c == wanted.into() || wanted == b'\\' && c == b'/'.into()
        || wanted.is_ascii_lowercase() && c == wanted.to_ascii_uppercase().into();
    [br"\\.\pipe\", br"\\?\pipe\", br"\??\pipe\"].into_iter().any(|all| start.iter().zip(all).all(|(&c, &wanted)| fits(c, wanted))).then_some(rest)
}
fn path(name: &[u16]) -> Vec<u16> {
    r"\??\pipe\".encode_utf16().chain(name.iter().copied()).collect()
}
unsafe fn control(pipe: u64, code: u32, input: &[u8], output: &mut [u8]) -> (Status, usize) {
    let mut result = [0; 2];
    let status = NtFsControlFile(pipe, 0, 0, 0, &mut result, code, input.as_ptr(), input.len() as u32, output.as_mut_ptr(),
        output.len() as u32);
    (status, result[1] as usize)
}

#[bridge::export]
pub unsafe extern "system" fn CreatePipe(read: *mut u64, write: *mut u64, security: u64, size: u32) -> i32 {
    let (mut from, mut to) = (0, 0);
    if failed(NyuCreatePipe(&mut from, &mut to, sync::inherit(security), size)) {
        return 0;
    }
    read.write(from);
    write.write(to);
    1
}

unsafe fn create(name: &[u16], open: u32, mode: u32, limit: u32, out_size: u32, in_size: u32, timeout: u32, security: u64) -> u64 {
    let refuse = |error| {
        fail(error);
        INVALID_HANDLE
    };
    if name.is_empty() {
        return refuse(3);
    }
    let Some(name) = name_of(name).filter(|name| !name.is_empty()) else { return refuse(123) };
    // 1 = Nachrichten schreiben, 2 = Nachrichten lesen, 4 mal 1 = nie warten, 8 = nur von diesem Rechner (ist immer so)
    let (messages, one, hasty) = (mode >> 2 & 1, mode >> 1 & 1, mode & 1);
    if !(1..=255).contains(&limit) || mode & !15 != 0 || one > messages {
        return refuse(ERROR_INVALID_PARAMETER);
    }
    let (access, share) = match open & 3 {
        1 => (GENERIC_READ, FILE_SHARE_WRITE),
        2 => (GENERIC_WRITE, FILE_SHARE_READ),
        3 => (GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE),
        _ => return refuse(ERROR_INVALID_PARAMETER),
    };
    // Dazu Schreiben am Zwischenspeicher vorbei, das gilt hier immer, und die Rechte, ihre Zugriffsliste zu ändern
    if open & !(3 | FIRST | OVERLAPPED_FLAG | 0x8000_0000 | WRITE_DAC | WRITE_OWNER | 0x100_0000) != 0 {
        return refuse(ERROR_INVALID_PARAMETER);
    }
    let full = path(name);
    let text = Text::new(&full);
    let (mut attributes, mut rights) = (Attributes::new(&text), [0; 5]);
    if security != 0 {
        attributes.security = client::for_kernel(client::descriptor(security), &mut rights);
        attributes.flags |= sync::inherit(security);
    }
    let wait = -10_000 * i64::from(if timeout == 0 { 50 } else { timeout });
    let options = if open & OVERLAPPED_FLAG != 0 { 0 } else { FILE_SYNCHRONOUS_NONALERT };
    let mut pipe = 0;
    let status = NtCreateNamedPipeFile(&mut pipe, access | open & (WRITE_DAC | WRITE_OWNER) | SYNCHRONIZE,
        &attributes, &mut [0; 2], share, if open & FIRST != 0 { FILE_CREATE } else { FILE_OPEN_IF }, options,
        messages, one, hasty, if limit == 255 { u32::MAX } else { limit }, in_size, out_size, &wait);
    if failed(status) { INVALID_HANDLE } else { pipe }
}
#[bridge::export]
pub unsafe extern "system" fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, limit: u32, out_size: u32, in_size: u32,
    timeout: u32, security: u64) -> u64 {
    create(slice(name), open, mode, limit, out_size, in_size, timeout, security)
}
#[bridge::export]
pub unsafe extern "system" fn CreateNamedPipeA(name: *const u8, open: u32, mode: u32, limit: u32, out_size: u32, in_size: u32,
    timeout: u32, security: u64) -> u64 {
    create(&wide(name), open, mode, limit, out_size, in_size, timeout, security)
}
#[bridge::export]
pub unsafe extern "system" fn ConnectNamedPipe(pipe: u64, overlapped: *mut Overlapped) -> i32 {
    if !overlapped.is_null() {
        if let Some(result) = background::start(REQUEST_ACCEPT, pipe, 0, 0, null_mut(), overlapped) {
            return result;
        }
    }
    let (mut status, _) = control(pipe, FSCTL_PIPE_LISTEN, &[], &mut []);
    if status == Status::INVALID_PARAMETER && overlapped.is_null() {
        status = background::complete(REQUEST_ACCEPT, pipe, 0, 0).map_or(status, |(status, _)| status);
    }
    finish(status, [0; 2], null_mut(), overlapped)
}
#[bridge::export]
pub unsafe extern "system" fn DisconnectNamedPipe(pipe: u64) -> i32 {
    done(control(pipe, FSCTL_PIPE_DISCONNECT, &[], &mut []).0)
}
#[bridge::export]
pub unsafe extern "system" fn PeekNamedPipe(pipe: u64, buffer: *mut u8, length: u32, read: *mut u32, available: *mut u32,
    left: *mut u32) -> i32 {
    let room = if buffer.is_null() { 0 } else { length as usize };
    let mut data = alloc::vec![0; PEEK_HEAD + room];
    let (status, used) = control(pipe, FSCTL_PIPE_PEEK, &[], &mut data);
    if status != Status::BUFFER_OVERFLOW && failed(status) {
        return 0;
    }
    let count = used - PEEK_HEAD;
    if count > 0 {
        core::ptr::copy_nonoverlapping(data[PEEK_HEAD..].as_ptr(), buffer, count);
    }
    let number = |i: usize| u32::from_le_bytes([data[4 * i], data[4 * i + 1], data[4 * i + 2], data[4 * i + 3]]);
    // Ohne Nachrichten zählt Windows genauso, von 0 an.
    for (target, value) in [(read, count as u32), (available, number(1)), (left, number(3).wrapping_sub(count as u32))] {
        if !target.is_null() {
            target.write(value);
        }
    }
    1
}

unsafe fn numbers<const N: usize>(pipe: u64, class: u32) -> Option<[u32; N]> {
    let mut data = [0u32; N];
    let mut result = [0; 2];
    // Der Kernel schreibt einzelne Zahlen zu 4 Bytes, ausgerichtet muss der Puffer nur darauf sein.
    let status = NtQueryInformationFile(pipe, &mut result, data.as_mut_ptr().cast(), 4 * N as u32, class);
    (!failed(status)).then_some(data)
}
/// Nachricht für Nachricht lesen (2), nie warten (1)
#[bridge::export]
pub unsafe extern "system" fn SetNamedPipeHandleState(pipe: u64, mode: *const u32, collect: *const u32, delay: *const u32) -> i32 {
    // Sammeln vor dem Senden gibt es nur zwischen zwei Rechnern.
    if !collect.is_null() || !delay.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if mode.is_null() {
        return 1;
    }
    let mode = mode.read();
    if mode & !3 != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let new = u64::from(mode >> 1 & 1) | u64::from(mode & 1) << 32;
    done(NtSetInformationFile(pipe, &mut [0; 2], &new, 8, FILE_PIPE_INFORMATION))
}
unsafe fn state(pipe: u64, mode: *mut u32, count: *mut u32, collect: *mut u32, delay: *mut u32, user: bool) -> i32 {
    if !collect.is_null() || !delay.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if user {
        return fail(ERROR_NOT_SUPPORTED); // Wer am anderen Ende sitzt, verraten wir nicht.
    }
    let (Some([one, hasty]), Some(info)) = (numbers(pipe, FILE_PIPE_INFORMATION), numbers::<10>(pipe, FILE_PIPE_LOCAL_INFORMATION)) else {
        return 0;
    };
    if !mode.is_null() {
        mode.write(one << 1 | hasty);
    }
    if !count.is_null() {
        count.write(info[3]);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeHandleStateW(pipe: u64, mode: *mut u32, count: *mut u32, collect: *mut u32,
    delay: *mut u32, user: *mut u16, _size: u32) -> i32 {
    state(pipe, mode, count, collect, delay, !user.is_null())
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeHandleStateA(pipe: u64, mode: *mut u32, count: *mut u32, collect: *mut u32,
    delay: *mut u32, user: *mut u8, _size: u32) -> i32 {
    state(pipe, mode, count, collect, delay, !user.is_null())
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeInfo(pipe: u64, flags: *mut u32, out_size: *mut u32, in_size: *mut u32,
    limit: *mut u32) -> i32 {
    let Some(info) = numbers::<10>(pipe, FILE_PIPE_LOCAL_INFORMATION) else { return 0 };
    let most = if info[2] == u32::MAX { 255 } else { info[2] };
    for (target, value) in [(flags, info[9] | info[0] << 2), (out_size, info[6]), (in_size, info[4]), (limit, most)] {
        if !target.is_null() {
            target.write(value);
        }
    }
    1
}
unsafe fn process(pipe: u64, which: usize, target: *mut u32) -> i32 {
    if target.is_null() {
        return fail(122); // ERROR_INSUFFICIENT_BUFFER
    }
    let mut data = [0; 8];
    if failed(control(pipe, FSCTL_PIPE_PROCESSES, &[], &mut data).0) {
        return 0;
    }
    target.write(u32::from_le_bytes([data[4 * which], data[4 * which + 1], data[4 * which + 2], data[4 * which + 3]]));
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeServerProcessId(pipe: u64, target: *mut u32) -> i32 {
    process(pipe, 0, target)
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeClientProcessId(pipe: u64, target: *mut u32) -> i32 {
    process(pipe, 1, target)
}

unsafe fn wait(name: &[u16], timeout: u32) -> i32 {
    // Only here the name has to begin with `\\.\`.
    if name_of(name).is_some() && name[2] != b'.'.into() {
        return fail(161); // ERROR_BAD_PATHNAME
    }
    let Some(name) = name_of(name).filter(|name| !name.is_empty() && name.len() <= 256) else { return fail(123) };
    let full = path(&[]);
    let text = Text::new(&full);
    let mut root = 0;
    if failed(NtOpenFile(&mut root, FILE_READ_ATTRIBUTES | SYNCHRONIZE, &Attributes::new(&text), &mut [0; 2], 3, FILE_SYNCHRONOUS_NONALERT)) {
        return 0;
    }
    let time = if timeout == WAIT_FOREVER { i64::MIN } else { -10_000 * i64::from(timeout) };
    // 0 heißt: so lange, wie der Server vorgibt.
    let mut data: Vec<u8> = time.to_le_bytes().into();
    data.extend((2 * name.len() as u32).to_le_bytes());
    data.extend([u8::from(timeout != 0), 0]);
    data.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
    let (status, _) = control(root, FSCTL_PIPE_WAIT, &data, &mut []);
    NtClose(root);
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32 {
    wait(slice(name), timeout)
}
#[bridge::export]
pub unsafe extern "system" fn WaitNamedPipeA(name: *const u8, timeout: u32) -> i32 {
    wait(&wide(name), timeout)
}
/// Eine Nachricht hin, eine zurück
#[bridge::export]
pub unsafe extern "system" fn TransactNamedPipe(pipe: u64, input: *const u8, input_length: u32, output: *mut u8, room: u32,
    read: *mut u32, overlapped: *mut Overlapped) -> i32 {
    match numbers::<2>(pipe, FILE_PIPE_INFORMATION) {
        Some([1, _]) => {}
        Some(_) => return fail(230), // ERROR_BAD_PIPE
        None => return 0,
    }
    let mut waiting = 0;
    if PeekNamedPipe(pipe, null_mut(), 0, null_mut(), &mut waiting, null_mut()) == 0 {
        return 0;
    }
    if waiting > 0 {
        return fail(231); // ERROR_PIPE_BUSY: Es wäre nicht die Antwort.
    }
    // Das Lesen steht immer schon an, bevor etwas hinausgeht. Wer antwortet und gleich trennt, nähme die Antwort sonst wieder mit.
    if !overlapped.is_null() {
        if let Some(started) = background::start(REQUEST_RECEIVE, pipe, output as u64, room, read, overlapped) {
            let error = client::last_error();
            if started == 0 && error != background::RUNNING {
                return 0;
            }
            let data = if input_length == 0 { &[] } else { core::slice::from_raw_parts(input, input_length as usize) };
            if background::send(pipe, data) == Some(0) {
                let error = client::last_error();
                watch::CancelIoEx(pipe, overlapped);
                file::GetOverlappedResult(pipe, overlapped, &mut 0, 1);
                return fail(error);
            }
            client::set_last_error(error);
            return started;
        }
    }
    let mut result = [0; 2];
    let status = NtFsControlFile(pipe, 0, 0, 0, &mut result, FSCTL_PIPE_TRANSCEIVE, input, input_length, output, room);
    if status != Status::INVALID_PARAMETER || !overlapped.is_null() {
        return finish(status, result, read, overlapped);
    }
    // Für den Hintergrund geöffnet, aber ohne OVERLAPPED: Dasselbe mit einem eigenen, und darauf warten
    let event = sync::CreateEventW(0, 1, 0, null());
    if event == 0 {
        return 0;
    }
    let mut own = Overlapped { event: event as Word, ..Overlapped::default() };
    let mut count = 0;
    let mut worked = TransactNamedPipe(pipe, input, input_length, output, room, &mut count, &mut own);
    if worked == 0 && client::last_error() == background::RUNNING {
        worked = file::GetOverlappedResult(pipe, &own, &mut count, 1);
    }
    let error = client::last_error();
    if !read.is_null() {
        read.write(count);
    }
    NtClose(event);
    if worked != 0 { 1 } else { fail(error) }
}
unsafe fn call(name: &[u16], input: *const u8, input_length: u32, output: *mut u8, room: u32, read: *mut u32, timeout: u32) -> i32 {
    let full: Vec<u16> = name.iter().copied().chain([0]).collect();
    let pipe = loop {
        let pipe = file::CreateFileW(full.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, 0, 3, 0, 0);
        if pipe != INVALID_HANDLE {
            break pipe;
        }
        // Zwischen Warten und Öffnen kann ein anderer schneller sein.
        if client::last_error() != 231 || timeout == 1 || wait(name, timeout) == 0 {
            return 0;
        }
    };
    let worked = SetNamedPipeHandleState(pipe, &2, null(), null()) != 0
        && TransactNamedPipe(pipe, input, input_length, output, room, read, null_mut()) != 0;
    let error = client::last_error();
    NtClose(pipe);
    if worked { 1 } else { fail(error) }
}
#[bridge::export]
pub unsafe extern "system" fn CallNamedPipeW(name: *const u16, input: *const u8, input_length: u32, output: *mut u8, room: u32,
    read: *mut u32, timeout: u32) -> i32 {
    call(slice(name), input, input_length, output, room, read, timeout)
}
#[bridge::export]
pub unsafe extern "system" fn CallNamedPipeA(name: *const u8, input: *const u8, input_length: u32, output: *mut u8, room: u32,
    read: *mut u32, timeout: u32) -> i32 {
    call(&wide(name), input, input_length, output, room, read, timeout)
}
unsafe fn session(pipe: u64, which: usize, target: *mut u32) -> i32 {
    let mut id = 0;
    if target.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if process(pipe, which, &mut id) == 0 { 0 } else { inspect::ProcessIdToSessionId(id, target) }
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeServerSessionId(pipe: u64, target: *mut u32) -> i32 {
    session(pipe, 0, target)
}
#[bridge::export]
pub unsafe extern "system" fn GetNamedPipeClientSessionId(pipe: u64, target: *mut u32) -> i32 {
    session(pipe, 1, target)
}
