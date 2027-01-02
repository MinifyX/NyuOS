// SPDX-License-Identifier: GPL-2.0-or-later
//! Leitungen zwischen Programmen, ohne und mit Namen
use crate::{api::*, say, wide};
use alloc::{format, string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, limit: u32, out_size: u32, in_size: u32, timeout: u32,
        security: *const [nt::Word; 3]) -> u64;
    fn ConnectNamedPipe(pipe: u64, overlapped: u64) -> i32;
    fn DisconnectNamedPipe(pipe: u64) -> i32;
    fn PeekNamedPipe(pipe: u64, buffer: *mut u8, length: u32, read: *mut u32, available: *mut u32, left: *mut u32) -> i32;
    fn SetNamedPipeHandleState(pipe: u64, mode: *const u32, collect: *const u32, delay: *const u32) -> i32;
    fn GetNamedPipeHandleStateW(pipe: u64, mode: *mut u32, count: *mut u32, collect: *mut u32, delay: *mut u32, user: *mut u16,
        size: u32) -> i32;
    fn GetNamedPipeInfo(pipe: u64, flags: *mut u32, out_size: *mut u32, in_size: *mut u32, limit: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: u64, id: *mut u32) -> i32;
    fn GetNamedPipeClientProcessId(pipe: u64, id: *mut u32) -> i32;
    fn TransactNamedPipe(pipe: u64, input: *const u8, input_length: u32, output: *mut u8, room: u32, read: *mut u32, overlapped: u64) -> i32;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn CallNamedPipeW(name: *const u16, input: *const u8, input_length: u32, output: *mut u8, room: u32, read: *mut u32, timeout: u32) -> i32;
    fn FlushFileBuffers(file: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetFileType(file: u64) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const u8, size: u64, old: u64, old_size: u64) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut nt::Word);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ImpersonateNamedPipeClient(pipe: u64) -> i32;
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn _pipe(ends: *mut [i32; 2], size: u32, mode: i32) -> i32;
    fn _read(number: i32, buffer: *mut u8, length: u32) -> i32;
    fn _write(number: i32, buffer: *const u8, length: u32) -> i32;
    fn _close(number: i32) -> i32;
    fn _dup(number: i32) -> i32;
    fn _dup2(from: i32, to: i32) -> i32;
    fn _isatty(number: i32) -> i32;
    fn _get_osfhandle(number: i32) -> nt::Word;
    fn _lseek(number: i32, distance: i32, from: i32) -> i32;
    fn _errno() -> *mut i32;
    fn _spawnv(mode: i32, name: *const u8, values: *const *const u8) -> i64;
    fn _cwait(code: *mut i32, process: i64, action: i32) -> i64;
}
const PROGRAM: &str = r"C:\Programme\pruefung.exe";
const NAME: &str = r"\\.\pipe\Prüfung";
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const INVALID: u64 = u64::MAX;
/// Vererbbar
const INHERIT: [nt::Word; 3] = [size_of::<[nt::Word; 3]>() as nt::Word, 0, 1];
const MESSAGES: u32 = 6;

macro_rules! fails {
    ($call:expr, $error:literal) => { {
        let result = $call as i64;
        let error = GetLastError();
        assert!((result == 0 || result == -1) && error == $error, "{}: {result}, Fehler {error} statt {}", stringify!($call), $error);
    } };
}

mod overlapped; // nach dem Makro

unsafe fn put(pipe: u64, bytes: &[u8]) -> i32 {
    let mut used = 0;
    let worked = WriteFile(pipe, bytes.as_ptr(), bytes.len() as u32, &mut used, 0);
    assert!(worked == 0 || used as usize == bytes.len(), "{used} statt {}", bytes.len());
    worked
}
/// Liest höchstens `room` Bytes auf einmal.
unsafe fn get(pipe: u64, room: usize) -> Option<Vec<u8>> {
    let (mut buffer, mut used) = (vec![0; room], 0);
    let worked = ReadFile(pipe, buffer.as_mut_ptr(), room as u32, &mut used, 0);
    buffer.truncate(used as usize);
    (worked != 0).then_some(buffer)
}
/// Bis zum Ende
unsafe fn all(pipe: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while let Some(part) = get(pipe, 1000) {
        bytes.extend(part);
    }
    assert!(GetLastError() == 109);
    bytes
}
unsafe fn thread(work: Entry, argument: u64) -> u64 {
    let thread = CreateThread(0, 0, work, argument, 0, null_mut());
    assert!(thread != 0);
    thread
}
unsafe fn finished(handle: u64) -> bool {
    let done = WaitForSingleObject(handle, 10_000) == 0;
    CloseHandle(handle);
    done
}
unsafe fn open(access: u32) -> u64 {
    CreateFileW(wide(NAME).as_ptr(), access, 0, 0, 3, 0, 0)
}
unsafe fn offer(open: u32, mode: u32, limit: u32) -> u64 {
    CreateNamedPipeW(wide(NAME).as_ptr(), open, mode, limit, 65536, 65536, 0, null())
}
unsafe fn close(handles: &[u64]) {
    handles.iter().for_each(|&handle| assert!(CloseHandle(handle) != 0));
}

/// Startet dieses Programm mit umgeleiteter Ein- und Ausgabe.
unsafe fn child(mode: &str, input: u64, output: u64, only: Option<&[u64]>) -> u64 {
    let mut startup = [0u64; 14];
    startup[0] = 104;
    startup[7] = 0x100 << 32; // STARTF_USESTDHANDLES
    (startup[10], startup[11], startup[12]) = (input, output, output);
    let mut list = [0 as nt::Word; 8];
    let mut size = 0;
    let only = only.map(narrow_all);
    if let Some(only) = &only {
        fails!(InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size), 122);
        assert!(size <= size_of_val(&list) as u64 && InitializeProcThreadAttributeList(list.as_mut_ptr(), 1, 0, &mut size) != 0);
        fails!(UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0000, only.as_ptr().cast(), 8, 0, 0), 50);
        assert!(UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0002, only.as_ptr().cast(), size_of_val(&only[..]) as u64, 0, 0) != 0);
        startup[0] = 112;
        startup[13] = list.as_ptr() as u64;
        // Jede Art geht nur einmal, und eine volle Liste nimmt nichts mehr an.
        let (mut other, mut room, rule) = ([0 as nt::Word; 16], 0, 0u64);
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut room);
        assert!(room <= size_of_val(&other) as u64 && InitializeProcThreadAttributeList(other.as_mut_ptr(), 2, 0, &mut room) != 0);
        let list = other.as_mut_ptr();
        assert!(UpdateProcThreadAttribute(list, 0, 0x2_0007, (&raw const rule).cast(), 8, 0, 0) != 0);
        fails!(UpdateProcThreadAttribute(list, 0, 0x2_0007, (&raw const rule).cast(), 8, 0, 0), 698);
        assert!(UpdateProcThreadAttribute(list, 0, 0x2_0002, only.as_ptr().cast(), size_of_val(&only[..]) as u64, 0, 0) != 0);
        fails!(UpdateProcThreadAttribute(list, 0, 0x2_0007, (&raw const rule).cast(), 8, 0, 0), 31);
    }
    let mut result = [0; 3];
    let line = &mut wide(&format!("{PROGRAM} {mode}"));
    let flags = if only.is_some() { 0x8_0000 } else { 0 };
    let started = CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 1, flags, 0, null(), (&raw const startup).cast(), &mut result);
    DeleteProcThreadAttributeList(list.as_mut_ptr());
    if started == 0 {
        return 0;
    }
    CloseHandle(result[1]);
    result[0]
}
unsafe fn ended(process: u64) -> u32 {
    let mut code = 0;
    assert!(WaitForSingleObject(process, 10_000) == 0 && GetExitCodeProcess(process, &mut code) != 0);
    CloseHandle(process);
    code
}
/// Kind: gibt groß zurück, was es liest, und hört am Ende der Eingabe auf. Die genannten Handles darf es nicht haben.
pub unsafe fn echo(missing: &str) -> u32 {
    assert!(_isatty(0) == 0 && GetFileType(GetStdHandle(-10i32 as u32)) == 3);
    for handle in missing.split_whitespace() {
        fails!(GetFileType(handle.parse().unwrap()), 6);
    }
    let mut buffer = [0; 100];
    loop {
        let count = _read(0, buffer.as_mut_ptr(), 100);
        if count <= 0 {
            assert!(count == 0);
            return 5;
        }
        let part = &mut buffer[..count as usize];
        part.make_ascii_uppercase();
        crate::print(String::from_utf8(part.to_vec()).unwrap());
    }
}
/// Child: output and errors are the same handle. Git puts a pipe to `less` in place of both and closes it again, and only then `less` sees the end.
pub unsafe fn shared() -> u32 {
    let mut ends = [0; 2];
    assert!(_pipe(&mut ends, 4096, 0x8080) == 0);
    let first = _dup(1);
    let mut said = format!("{} {}", first > 2, _dup2(ends[1], 1));
    let second = _dup(2);
    said += &format!(" {} {} {}", second > 2, _dup2(ends[1], 2), _close(ends[1]));
    said += &format!(" {} {}", _close(1), _close(2));
    let mut left = 7;
    PeekNamedPipe(_get_osfhandle(ends[0]) as u64, null_mut(), 0, null_mut(), &mut left, null_mut());
    said += &format!(" {} {left}", GetLastError());
    // The other way round, and without a pipe in between
    said += &format!(" {} {}", _dup2(first, 1), _dup2(second, 2));
    said += &format!(" {} {}", _close(1), _write(2, b"!".as_ptr(), 1));
    _write(second, said.as_ptr(), said.len() as u32);
    0
}
/// Child: closes the output and goes on writing errors.
pub unsafe fn halved() -> u32 {
    let said = format!("{} {} {}", _close(1), _write(2, b"2".as_ptr(), 1), _close(2));
    u32::from(said != "0 1 0")
}
/// Kind: wartet auf etwas, das nie kommt.
pub unsafe fn hang() -> u32 {
    let server = offer(3, 0, 1);
    assert!(server != INVALID);
    say!("bereit");
    ConnectNamedPipe(server, 0);
    1
}

/// 300000 Bytes in ungleichen Stücken, das passt nie auf einmal hinein.
#[bridge::callback]
unsafe extern "system" fn pump(pipe: u64) -> u32 {
    let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    for part in bytes.chunks(70_001) {
        assert!(put(pipe, part) != 0);
    }
    CloseHandle(pipe);
    0
}
/// Zwei davon schreiben zugleich. Ihre Stücke dürfen sich nicht mischen.
#[bridge::callback]
unsafe extern "system" fn shout(argument: u64) -> u32 {
    let (pipe, letter) = (argument >> 8, argument as u8);
    for _ in 0..5 {
        assert!(put(pipe, &vec![letter; 20_000]) != 0);
    }
    0
}
#[bridge::callback]
unsafe extern "system" fn stuck(pipe: u64) -> u32 {
    // Liest niemand mehr, endet auch ein angefangenes Schreiben.
    let bytes = vec![1; 200_000];
    let worked = WriteFile(pipe, bytes.as_ptr(), 200_000, &mut 0, 0);
    if worked == 0 { GetLastError() } else { 0 }
}
unsafe fn anonymous() {
    let (mut read, mut write) = (0, 0);
    assert!(CreatePipe(&mut read, &mut write, null(), 0) != 0);
    assert!(GetFileType(read) == 3 && GetFileType(write) == 3);
    assert!(put(write, b"Hallo Welt") != 0 && put(write, b"!") != 0);
    let (mut buffer, mut seen, mut available) = ([0; 4], 0, 0);
    assert!(PeekNamedPipe(read, buffer.as_mut_ptr(), 4, &mut seen, &mut available, null_mut()) != 0);
    assert!(&buffer == b"Hall" && (seen, available) == (4, 11));
    assert!(get(read, 6).as_deref() == Some(b"Hallo ") && get(read, 100).as_deref() == Some(b"Welt!"));
    assert!(PeekNamedPipe(read, null_mut(), 0, null_mut(), &mut available, null_mut()) != 0 && available == 0);
    // Jede Seite kann nur eines.
    fails!(WriteFile(read, b"x".as_ptr(), 1, &mut 0, 0), 5);
    fails!(ReadFile(write, buffer.as_mut_ptr(), 1, &mut 0, 0), 5);
    fails!(ConnectNamedPipe(read, 0), 535);
    // Nie warten
    assert!(SetNamedPipeHandleState(read, &1, null(), null()) != 0);
    fails!(ReadFile(read, buffer.as_mut_ptr(), 1, &mut 0, 0), 232);
    fails!(SetNamedPipeHandleState(read, &2, null(), null()), 87);
    let mut used = 0;
    assert!(SetNamedPipeHandleState(write, &1, null(), null()) != 0);
    // Alles oder nichts, am echten Windows gemessen
    assert!(WriteFile(write, vec![7; 5000].as_ptr(), 5000, &mut used, 0) != 0 && used == 0);
    assert!(WriteFile(write, vec![7; 4096].as_ptr(), 4096, &mut used, 0) != 0 && used == 4096);
    assert!(WriteFile(write, buffer.as_ptr(), 1, &mut used, 0) != 0 && used == 0);
    // Was schon drin ist, kommt auch nach dem Schließen noch an.
    CloseHandle(write);
    assert!(get(read, 5000).unwrap() == [7; 4096]);
    fails!(ReadFile(read, buffer.as_mut_ptr(), 1, &mut 0, 0), 109);
    fails!(PeekNamedPipe(read, null_mut(), 0, null_mut(), &mut available, null_mut()), 109);
    CloseHandle(read);

    assert!(CreatePipe(&mut read, &mut write, null(), 0) != 0);
    CloseHandle(read);
    fails!(put(write, b"x"), 232);
    CloseHandle(write);

    assert!(CreatePipe(&mut read, &mut write, null(), 1000) != 0);
    let writer = thread(pump, write);
    assert!(all(read).iter().enumerate().all(|(i, &byte)| byte == (i % 251) as u8));
    assert!(finished(writer));
    CloseHandle(read);

    assert!(CreatePipe(&mut read, &mut write, null(), 0) != 0);
    let writers = [b'a', b'b'].map(|letter| thread(shout, write << 8 | u64::from(letter)));
    let mut bytes = Vec::new();
    while bytes.len() < 200_000 {
        bytes.extend(get(read, 3333).unwrap());
    }
    assert!(writers.into_iter().all(|writer| finished(writer)));
    assert!(bytes.chunks(20_000).all(|part| part.iter().all(|&byte| byte == part[0])), "Vermischt");
    let writer = thread(stuck, write);
    Sleep(50);
    CloseHandle(read);
    let mut code = 0;
    assert!(WaitForSingleObject(writer, 10_000) == 0 && GetExitCodeThread(writer, &mut code) != 0 && code == 109, "{code}");
    close(&[writer, write]);
}

unsafe fn children() {
    let [mut in_read, mut in_write, mut out_read, mut out_write, mut extra, mut extra_write] = [0; 6];
    let mut start = |only: bool, more: bool| {
        assert!(CreatePipe(&mut in_read, &mut in_write, &INHERIT, 0) != 0 && CreatePipe(&mut out_read, &mut out_write, &INHERIT, 0) != 0);
        assert!(CreatePipe(&mut extra, &mut extra_write, if more { null() } else { &INHERIT }, 0) != 0);
        let list = [in_read, out_write, extra];
        // Ohne Liste erbt es auch die eigenen Enden und merkt nie, dass die Eingabe zu Ende ist.
        let child = child(&format!("leitung-kind {in_write} {out_read} {extra_write}"), in_read, out_write,
            only.then_some(&list[..2 + usize::from(more)]));
        close(&[in_read, out_write, extra, extra_write]);
        (child, in_write, out_read)
    };
    let (process, to, from) = start(true, false);
    assert!(process != 0, "Fehler {}", GetLastError());
    assert!(put(to, b"erste zeile\n") != 0);
    let mut answer = Vec::new();
    while answer.len() < 12 {
        answer.extend(get(from, 100).unwrap());
    }
    assert!(answer == b"ERSTE ZEILE\n");
    assert!(put(to, b"und noch eine") != 0);
    CloseHandle(to);
    assert!(all(from) == b"UND NOCH EINE" && ended(process) == 5);
    CloseHandle(from);
    // Ein Handle in der Liste, das gar nicht vererbbar ist
    let (process, to, from) = start(true, true);
    let error = GetLastError();
    assert!(process == 0, "gestartet, {error}");
    close(&[to, from]);

    for (mode, wanted) in [("leitung-gemeinsam", "!true 0 true 0 0 0 0 109 7 0 0 0 1"), ("leitung-halb", "2")] {
        let (mut read, mut write) = (0, 0);
        assert!(CreatePipe(&mut read, &mut write, &INHERIT, 0) != 0);
        let process = child(mode, write, write, Some(&[write]));
        CloseHandle(write);
        let answer = String::from_utf8_lossy(&all(read)).into_owned();
        let code = ended(process);
        assert!(answer == wanted && code == 0, "{mode}: {answer}, {code}");
        CloseHandle(read);
    }
    // Endet ein Programm mitten im Warten, ist auch seine Pipe weg.
    let (mut read, mut write) = (0, 0);
    assert!(CreatePipe(&mut read, &mut write, &INHERIT, 0) != 0);
    let process = child("leitung-haengt", write, write, Some(&[write]));
    CloseHandle(write);
    assert!(process != 0 && get(read, 100).as_deref() == Some(b"bereit\n") && WaitNamedPipeW(wide(NAME).as_ptr(), 1000) != 0);
    Sleep(20);
    assert!(TerminateProcess(process, 9) != 0 && all(read).is_empty() && ended(process) == 9);
    fails!(open(READ), 2);
    CloseHandle(read);
}

static STEP: AtomicU32 = AtomicU32::new(0);
/// Antwortet auf jede Nachricht mit ihrer Länge, ein Client nach dem anderen. Eine leere beendet ihn.
#[bridge::callback]
unsafe extern "system" fn serve(pipe: u64) -> u32 {
    loop {
        let connected = ConnectNamedPipe(pipe, 0) != 0 || GetLastError() == 535;
        assert!(connected, "Fehler {}", GetLastError());
        while let Some(text) = get(pipe, 65_000) {
            if text.is_empty() {
                return 0;
            }
            STEP.fetch_add(1, SeqCst);
            assert!(put(pipe, format!("{} Bytes", text.len()).as_bytes()) != 0);
        }
        assert!(GetLastError() == 109 && DisconnectNamedPipe(pipe) != 0);
    }
}
#[bridge::callback]
unsafe extern "system" fn wait_later(_: u64) -> u32 {
    if WaitNamedPipeW(wide(NAME).as_ptr(), u32::MAX) == 0 { GetLastError() } else { 0 }
}
#[bridge::callback]
unsafe extern "system" fn disconnect_later(pipe: u64) -> u32 {
    Sleep(30);
    DisconnectNamedPipe(pipe) as u32
}
/// Antwortet und trennt sofort, wie der Absturzhelfer der Browser.
#[bridge::callback]
unsafe extern "system" fn answer_and_cut(pipe: u64) -> u32 {
    for _ in 0..40 {
        assert!(ConnectNamedPipe(pipe, 0) != 0 || GetLastError() == 535, "Fehler {}", GetLastError());
        assert!(get(pipe, 10).as_deref() == Some(b"hallo") && put(pipe, b"antwort") != 0);
        put(pipe, b"mehr"); // Vielleicht ist der Client da schon fertig und weg.
        assert!(DisconnectNamedPipe(pipe) != 0);
    }
    0
}
/// Wer schon auf die Antwort wartet, bekommt sie, auch wenn der Server danach gleich trennt. An echtem Windows gemessen.
unsafe fn hurried() {
    let name = wide(r"\\.\pipe\NyuPruefungEilig");
    let server = CreateNamedPipeW(name.as_ptr(), 3, 6, 1, 512, 512, 0, null());
    let worker = thread(answer_and_cut, server);
    for i in 0..40 {
        // Jedes vierte Mal mit zu wenig Platz, jedes zweite Mal für den Hintergrund geöffnet
        let (room, flags) = (if i % 4 == 3 { 3 } else { 20 }, if i % 2 == 1 { 0x4000_0000 } else { 0 });
        assert!(WaitNamedPipeW(name.as_ptr(), 5000) != 0);
        let client = CreateFileW(name.as_ptr(), 0xc000_0000, 0, 0, 3, flags, 0);
        assert!(client != u64::MAX && SetNamedPipeHandleState(client, &2, null(), null()) != 0, "Fehler {}", GetLastError());
        let (mut buffer, mut seen) = ([0; 20], 0);
        let worked = TransactNamedPipe(client, b"hallo".as_ptr(), 5, buffer.as_mut_ptr(), room, &mut seen, 0);
        let error = if worked != 0 { 0 } else { GetLastError() };
        assert!((error, &buffer[..seen as usize]) == if room == 3 { (234, &b"ant"[..]) } else { (0, &b"antwort"[..]) }, "Runde {i}: Fehler {error}, {seen} Bytes");
        CloseHandle(client);
    }
    assert!(code(worker) == 0);
    CloseHandle(server);
}
#[bridge::callback]
unsafe extern "system" fn read_later(pipe: u64) -> u32 {
    Sleep(50);
    get(pipe, 100).map_or(0, |bytes| bytes.len() as u32)
}
unsafe fn code(thread: u64) -> u32 {
    let mut code = 0;
    assert!(WaitForSingleObject(thread, 10_000) == 0 && GetExitCodeThread(thread, &mut code) != 0);
    CloseHandle(thread);
    code
}

unsafe fn named() {
    let name = wide(NAME);
    fails!(open(READ), 2);
    fails!(WaitNamedPipeW(name.as_ptr(), 10), 2);
    for wrong in ["Prüfung", r"\\.\pipe\", r"C:\pipe\x"] {
        fails!(CreateNamedPipeW(wide(wrong).as_ptr(), 3, 0, 1, 0, 0, 0, null()), 123);
    }
    for (how, mode, limit) in [(0, 0, 1), (3, 0, 0), (3, 0, 256), (3, 2, 1), (0x103, 0, 1)] {
        fails!(offer(how, mode, limit), 87);
    }

    // Nachrichten bleiben ganz.
    let server = offer(3 | 0x8_0000, MESSAGES, 2);
    assert!(server != INVALID);
    fails!(offer(3 | 0x8_0000, MESSAGES, 2), 5); // soll der erste sein, ist es aber nicht
    fails!(offer(1, MESSAGES, 2), 5); // andere Richtung
    let other = offer(3, 0, 2); // eine andere Art ist erlaubt, am echten Windows gemessen
    assert!(other != INVALID && CloseHandle(other) != 0);
    let second = offer(3, MESSAGES, 2);
    assert!(second != INVALID);
    fails!(offer(3, MESSAGES, 2), 231);
    CloseHandle(second);
    fails!(put(server, b"x"), 536);
    fails!(ReadFile(server, null_mut(), 0, &mut 0, 0), 536);
    // Groß- und Kleinschreibung ist egal, und der Client darf vor `ConnectNamedPipe` da sein.
    let client = CreateFileW(wide(r"\\.\PIPE\pRÜFUNG").as_ptr(), READ | WRITE, 0, 0, 3, 0, 0);
    assert!(client != INVALID, "Fehler {}", GetLastError());
    fails!(ConnectNamedPipe(server, 0), 535);
    fails!(open(READ), 231);
    fails!(WaitNamedPipeW(name.as_ptr(), 20), 121);
    fails!(WaitNamedPipeW(name.as_ptr(), 0), 121);
    fails!(ImpersonateNamedPipeClient(server), 1368);
    let mut ids = [0; 2];
    assert!(GetNamedPipeServerProcessId(client, &mut ids[0]) != 0 && GetNamedPipeClientProcessId(server, &mut ids[1]) != 0);
    assert!(ids == [GetCurrentProcessId(); 2]);
    let mut info = [0; 4];
    let [flags, out, input, limit] = &mut info;
    assert!(GetNamedPipeInfo(server, flags, out, input, limit) != 0 && info == [5, 65536, 65536, 2]);
    let (mut mode, mut count) = (9, 0);
    assert!(GetNamedPipeHandleStateW(client, &mut mode, &mut count, null_mut(), null_mut(), null_mut(), 0) != 0 && (mode, count) == (0, 1));

    assert!(put(client, b"eins") != 0 && put(client, b"") != 0 && put(client, b"zweite") != 0);
    let (mut buffer, mut seen, mut available, mut left) = ([0; 2], 0, 0, 0);
    assert!(PeekNamedPipe(server, buffer.as_mut_ptr(), 2, &mut seen, &mut available, &mut left) != 0);
    assert!(&buffer == b"ei" && (seen, available, left) == (2, 10, 2));
    fails!(ReadFile(server, buffer.as_mut_ptr(), 2, &mut seen, 0), 234);
    assert!(&buffer == b"ei" && seen == 2);
    assert!(PeekNamedPipe(server, null_mut(), 0, null_mut(), &mut available, &mut left) != 0 && (available, left) == (8, 2));
    assert!(get(server, 100).as_deref() == Some(b"ns") && get(server, 100).as_deref() == Some(b"") && get(server, 100).as_deref() == Some(b"zweite"));
    // Der Client liest einzelne Bytes, bis er es anders will. Dann verschwinden die Grenzen.
    assert!(put(server, b"ab") != 0 && put(server, b"") != 0 && put(server, b"cd") != 0 && get(client, 3).as_deref() == Some(b"abc"));
    assert!(get(client, 9).as_deref() == Some(b"d"));
    assert!(SetNamedPipeHandleState(client, &2, null(), null()) != 0 && put(server, b"ef") != 0 && put(server, b"gh") != 0);
    assert!(get(client, 9).as_deref() == Some(b"ef") && get(client, 9).as_deref() == Some(b"gh"));
    // Die größte passt genau, eine größere lehnt ab, statt zu zerfallen.
    let large = vec![3; 65_533];
    assert!(put(client, &large[1..]) != 0 && get(server, 65_532).as_deref() == Some(&large[1..]));
    fails!(WriteFile(client, large.as_ptr(), 65_533, &mut 0, 0), 1784);
    // `FlushFileBuffers` wartet auf den Leser, und wer trennt, weckt den anderen.
    let reader = thread(read_later, client);
    assert!(put(server, b"warten") != 0 && FlushFileBuffers(server) != 0);
    assert!(PeekNamedPipe(client, null_mut(), 0, null_mut(), &mut available, null_mut()) != 0 && available == 0 && code(reader) == 6);
    let cutter = thread(disconnect_later, server);
    fails!(ReadFile(client, null_mut(), 0, &mut 0, 0), 233);
    assert!(code(cutter) == 1);
    fails!(put(client, b"x"), 233);
    fails!(put(server, b"x"), 233);
    fails!(DisconnectNamedPipe(server), 233);
    fails!(open(READ), 231);
    CloseHandle(client);

    hurried();
    // Jetzt mit einem Server, der immer wieder annimmt.
    let waiting = thread(wait_later, 0);
    Sleep(20);
    let worker = thread(serve, server);
    assert!(code(waiting) == 0);
    for i in 1..=20u32 {
        let mut answer = [0; 20];
        let text = vec![b'x'; 3 * i as usize];
        assert!(CallNamedPipeW(name.as_ptr(), text.as_ptr(), text.len() as u32, answer.as_mut_ptr(), 20, &mut seen, 5000) != 0, "Fehler {}", GetLastError());
        assert!(answer[..seen as usize] == *format!("{} Bytes", 3 * i).as_bytes());
    }
    assert!(STEP.load(SeqCst) == 20);
    assert!(WaitNamedPipeW(name.as_ptr(), 5000) != 0);
    let client = open(READ | WRITE);
    assert!(client != INVALID && put(client, b"") != 0 && finished(worker));
    // Der Client geht, bevor der Server nachsieht.
    CloseHandle(client);
    fails!(ConnectNamedPipe(server, 0), 232);
    // Wer auf einen freien Anschluss wartet, erfährt auch, dass es keinen mehr geben wird.
    let waiting = thread(wait_later, 0);
    Sleep(20);
    CloseHandle(server);
    assert!(code(waiting) == 2);

    // Nur in eine Richtung
    let server = offer(1, 0, 1);
    fails!(open(READ), 5);
    fails!(open(READ | WRITE), 5);
    let client = open(WRITE);
    assert!(client != INVALID && put(client, b"hin") != 0 && get(server, 9).as_deref() == Some(b"hin"));
    fails!(WriteFile(server, b"x".as_ptr(), 1, &mut 0, 0), 5);
    close(&[client, server]);

    // Eigene Rechte: eine leere Liste lässt niemanden hinein, eine fehlende jeden.
    let mut empty = [0x8004_0001u32, 0, 0, 0, 20, 0x8_0002, 0, 0];
    for (list, wanted) in [(20, false), (0, true)] {
        empty[4] = list;
        let server = CreateNamedPipeW(name.as_ptr(), 3, 0, 5, 0, 0, 0, &[INHERIT[0], empty.as_ptr() as nt::Word, 0]);
        assert!(server != INVALID, "Fehler {}", GetLastError());
        if wanted {
            let client = open(READ | WRITE);
            assert!(client != INVALID);
            CloseHandle(client);
        } else {
            fails!(open(READ), 5);
            fails!(offer(3, 0, 5), 5);
        }
        CloseHandle(server);
    }
}

unsafe fn library() {
    let mut ends = [0; 2];
    assert!(_pipe(&mut ends, 256, 0x8000) == 0 && _isatty(ends[0]) == 0);
    let mut buffer = [0; 40];
    assert!(_write(ends[1], b"a\r\nb".as_ptr(), 4) == 4 && _read(ends[0], buffer.as_mut_ptr(), 40) == 4 && buffer.starts_with(b"a\r\nb"));
    assert!(_lseek(ends[0], 0, 0) == -1 && *_errno() == 29);
    // Wie es Programme aus der Unix-Welt tun: die eigene Ausgabe umleiten, starten, zurückstellen
    let (old, name) = (_dup(1), format!("{PROGRAM}\0"));
    assert!(old > 2 && _dup2(ends[1], 1) == 0 && _close(ends[1]) == 0);
    let process = _spawnv(1, name.as_ptr(), [name.as_ptr(), c"leitung-gruss".as_ptr().cast(), null()].as_ptr());
    assert!(_dup2(old, 1) == 0 && _close(old) == 0 && process > 0);
    let mut text = Vec::new();
    loop {
        let count = _read(ends[0], buffer.as_mut_ptr(), 40);
        if count <= 0 {
            assert!(count == 0);
            break;
        }
        text.extend_from_slice(&buffer[..count as usize]);
    }
    assert!(text == b"Gruss aus dem Kind\n", "{}", String::from_utf8_lossy(&text));
    let mut code = 0;
    assert!(_cwait(&mut code, process, 0) == process && code == 0 && _close(ends[0]) == 0);
    assert!(_pipe(&mut ends, 256, 0x8000) == 0 && _close(ends[0]) == 0);
    assert!(_write(ends[1], buffer.as_ptr(), 1) == -1 && *_errno() == 32 && _close(ends[1]) == 0);
}

pub unsafe fn run() {
    anonymous();
    named();
    children();
    library();
    overlapped::run();
}

/// Als Administrator: ohne eigene Angaben bleibt der Name den anderen Administratoren vorbehalten.
pub unsafe fn admin() {
    let server = offer(3, 0, 5);
    assert!(server != INVALID);
    ConnectNamedPipe(server, 0);
    // Es meldet sich nur der Test, wenn der Benutzer fertig ist.
    CloseHandle(server);
}
pub unsafe fn not_admin() {
    for _ in 0..500 {
        if WaitNamedPipeW(wide(NAME).as_ptr(), 1000) != 0 {
            break;
        }
        Sleep(10);
    }
    fails!(open(READ | WRITE), 5);
    fails!(offer(3, 0, 5), 5);
}
pub unsafe fn other_admin() {
    let client = open(READ | WRITE);
    assert!(client != INVALID, "Fehler {}", GetLastError());
    CloseHandle(client);
}
