// SPDX-License-Identifier: GPL-2.0-or-later
//! Dienste. Verwaltet werden sie von `services.exe`, hier stehen die Aufrufe von Windows dafür. Jeder Handle ist eine eigene
//! Verbindung dorthin. Was sie darf, prüft allein die andere Seite.
use crate::{wire::*, *};
use alloc::{sync::Arc, vec};
use client::{kernel32::{CloseHandle, CreateFileW, GetTickCount64, Sleep}, last_error, Mutex};
use core::ptr::{null, null_mut};

const DENIED: u32 = 5;
const INVALID_HANDLE: u32 = 6;
const NOT_SUPPORTED: u32 = 50;
const INVALID_PARAMETER: u32 = 87;
const TOO_SMALL: u32 = 122;
const INVALID_NAME: u32 = 123;
const INVALID_LEVEL: u32 = 124;
const MORE_DATA: u32 = 234;
const INVALID_ADDRESS: u32 = 487;
const NOT_THERE: u32 = 1060;
const NO_CONNECTION: u32 = 1063;
const UNREACHABLE: u32 = 1722;
const BAD_STUB: u32 = 1783;

struct Handle {
    pipe: Mutex<u64>,
    manager: bool,
    access: u32,
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(*self.pipe.lock()) };
    }
}
/// Was gerade offen ist. Der Handle ist die Adresse, gültig ist er nur, wenn er hier steht.
static HANDLES: Mutex<Vec<Arc<Handle>>> = Mutex::new(Vec::new());

fn connect() -> Result<u64, u32> {
    const READ_WRITE: u32 = 0xc000_0000;
    const EXISTING: u32 = 3;
    const BUSY: u32 = 231;
    let name: Vec<u16> = PIPE.encode_utf16().chain([0]).collect();
    let begin = unsafe { GetTickCount64() };
    loop {
        let pipe = unsafe { CreateFileW(name.as_ptr(), READ_WRITE, 0, 0, EXISTING, 0, 0) };
        if pipe != u64::MAX {
            return Ok(pipe);
        }
        // Kurz nach dem Start gibt es die Verwaltung vielleicht noch nicht, und zwischen zwei Anmeldungen ist sie kurz besetzt.
        let patience = if last_error() == BUSY { 30_000 } else { 2000 };
        if unsafe { GetTickCount64() } - begin > patience {
            return Err(UNREACHABLE);
        }
        unsafe { Sleep(5) };
    }
}
/// Fehler und was sonst in der Antwort steht
fn ask(pipe: u64, message: Writer) -> Result<(u32, Vec<u8>), u32> {
    if message.0.len() > LONGEST {
        return Err(INVALID_PARAMETER);
    }
    let answer = send(pipe, &message.0).then(|| receive(pipe)).flatten().ok_or(UNREACHABLE)?;
    let mut answer = Reader(&answer);
    let error = answer.number().ok_or(UNREACHABLE)?;
    Ok((error, answer.0.to_vec()))
}
fn good(answer: Result<(u32, Vec<u8>), u32>) -> Result<Vec<u8>, u32> {
    match answer? {
        (0, rest) => Ok(rest),
        (error, _) => Err(error),
    }
}
/// `manager`: Soll es die Verwaltung sein oder ein Dienst?
fn find(handle: u64, manager: bool) -> Result<Arc<Handle>, u32> {
    HANDLES.lock().iter().find(|own| Arc::as_ptr(own) as u64 == handle && own.manager == manager).cloned().ok_or(INVALID_HANDLE)
}
fn call(handle: u64, manager: bool, message: Writer) -> Result<Vec<u8>, u32> {
    let handle = find(handle, manager)?;
    let pipe = handle.pipe.lock();
    good(ask(*pipe, message))
}
fn open(message: Writer, manager: bool) -> Result<u64, u32> {
    let pipe = connect()?;
    let access = good(ask(pipe, message)).and_then(|answer| Reader(&answer).number().ok_or(UNREACHABLE)).inspect_err(|_| {
        unsafe { CloseHandle(pipe) };
    })?;
    let handle = Arc::new(Handle { pipe: Mutex::new(pipe), manager, access });
    let value = Arc::as_ptr(&handle) as u64;
    HANDLES.lock().push(handle);
    Ok(value)
}
/// Kaputte Antworten gibt es nicht, solange beide Seiten zusammenpassen.
fn whole<T>(value: Option<T>) -> Result<T, u32> {
    value.ok_or(UNREACHABLE)
}
fn truth(result: Result<(), u32>) -> i32 {
    result.map_or_else(fail, |()| 1)
}
fn opened(result: Result<u64, u32>) -> u64 {
    result.unwrap_or_else(|error| fail(error) as u64)
}

/// Texte kommen und gehen in zwei Fassungen, mit `A` in Bytes.
#[derive(Clone, Copy)]
struct Form {
    bytes: bool,
}
const W: Form = Form { bytes: false };
const A: Form = Form { bytes: true };
impl Form {
    /// Mit einer 0 am Ende
    fn encode(self, text: &[u16]) -> Vec<u8> {
        match self.bytes {
            true => narrow(text).into_iter().chain([0]).collect(),
            false => text.iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect(),
        }
    }
    unsafe fn read(self, text: *const u16) -> Option<Vec<u16>> {
        (!text.is_null()).then(|| if self.bytes { wide(text.cast()) } else { slice(text).to_vec() })
    }
    /// Viele Texte hintereinander, der letzte ist leer. Heraus kommt jeder mit einer 0.
    unsafe fn read_many(self, text: *const u16) -> Option<Vec<u16>> {
        if text.is_null() {
            return None;
        }
        let (mut all, mut at) = (Vec::new(), text.cast::<u8>());
        loop {
            let one = self.read(at.cast())?;
            if one.is_empty() {
                return Some(all);
            }
            at = at.add(if self.bytes { slice(at).len() + 1 } else { 2 * one.len() + 2 });
            all.extend(one.iter().chain(&[0]));
        }
    }
    unsafe fn read_words(self, count: u32, words: *const *const u16) -> Vec<Vec<u16>> {
        if words.is_null() { Vec::new() } else { (0..count as usize).map(|i| self.read(words.add(i).read()).unwrap_or_default()).collect() }
    }
}
/// Eine Stelle in einer Struktur mit 64 und mit 32 Bit
const fn place(wide: usize, narrow: usize) -> usize {
    if size_of::<nt::Word>() == 8 { wide } else { narrow }
}
/// Eine Struktur und dahinter die Texte, auf die sie zeigt
struct Sheet {
    form: Form,
    base: u64,
    bytes: Vec<u8>,
}
impl Sheet {
    fn new(form: Form, base: *mut u8, head: usize) -> Self {
        Sheet { form, base: base as u64, bytes: vec![0; head] }
    }
    fn set(&mut self, at: usize, value: &[u8]) {
        self.bytes[at..at + value.len()].copy_from_slice(value);
    }
    fn number(&mut self, at: usize, value: u32) {
        self.set(at, &value.to_le_bytes());
    }
    fn data(&mut self, at: usize, data: &[u8]) {
        self.set(at, &((self.base + self.bytes.len() as u64) as nt::Word).to_le_bytes());
        self.bytes.extend_from_slice(data);
    }
    /// Beginnt immer an einer geraden Stelle, ein Text davor aus Bytes kann ungerade lang sein.
    fn text(&mut self, at: usize, text: Option<&[u16]>) {
        if let Some(text) = text {
            let data = self.form.encode(text);
            self.data(at, &data);
        }
    }
    unsafe fn give(self, room: u32, needed: *mut u32) -> Result<(), u32> {
        if needed.is_null() {
            return Err(INVALID_ADDRESS);
        }
        needed.write(self.bytes.len() as u32);
        if self.base == 0 || (room as usize) < self.bytes.len() {
            return Err(TOO_SMALL);
        }
        core::ptr::copy_nonoverlapping(self.bytes.as_ptr(), self.base as *mut u8, self.bytes.len());
        Ok(())
    }
}
/// Mehr nimmt auch Windows nicht an.
const MOST_CONFIG: u32 = 8192;

unsafe fn open_manager(form: Form, machine: *const u16, database: *const u16, access: u32) -> Result<u64, u32> {
    let machine = from_utf16(&form.read(machine).unwrap_or_default()).collect::<alloc::string::String>();
    if !["", ".", "localhost"].contains(&machine.trim_start_matches('\\')) {
        return Err(UNREACHABLE);
    }
    match form.read(database).map(|name| from_utf16(&name).collect::<alloc::string::String>().to_lowercase()).as_deref() {
        None | Some("servicesactive") => {}
        Some("servicesfailed") => return Err(1065),
        Some(_) => return Err(INVALID_NAME),
    }
    open(Writer::new(MANAGER).number(access), true)
}
#[bridge::export]
pub unsafe extern "system" fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> u64 {
    opened(open_manager(W, machine, database, access))
}
#[bridge::export]
pub unsafe extern "system" fn OpenSCManagerA(machine: *const u8, database: *const u8, access: u32) -> u64 {
    opened(open_manager(A, machine.cast(), database.cast(), access))
}
#[bridge::export]
pub unsafe extern "system" fn CloseServiceHandle(handle: u64) -> i32 {
    let found = {
        let mut handles = HANDLES.lock();
        handles.iter().position(|own| Arc::as_ptr(own) as u64 == handle).map(|at| handles.swap_remove(at))
    };
    let Some(handle) = found else { return fail(INVALID_HANDLE) };
    // Danach ist ein gelöschter Dienst wirklich weg, und derselbe Name geht gleich wieder.
    let _ = ask(*handle.pipe.lock(), Writer::new(CLOSE));
    1
}

unsafe fn open_service(form: Form, manager: u64, name: *const u16, access: u32) -> Result<u64, u32> {
    find(manager, true)?;
    let name = form.read(name).ok_or(INVALID_ADDRESS)?;
    if name.len() > 256 {
        return Err(BAD_STUB);
    }
    open(Writer::new(OPEN).text(&name).number(access), false)
}
#[bridge::export]
pub unsafe extern "system" fn OpenServiceW(manager: u64, name: *const u16, access: u32) -> u64 {
    opened(open_service(W, manager, name, access))
}
#[bridge::export]
pub unsafe extern "system" fn OpenServiceA(manager: u64, name: *const u8, access: u32) -> u64 {
    opened(open_service(A, manager, name.cast(), access))
}

/// Pfad, Gruppe, Abhängigkeiten, Konto und Anzeigename in dieser Reihenfolge
unsafe fn read_config(form: Form, numbers: [u32; 3], [path, group, needs, account, display]: [*const u16; 5]) -> Config {
    let [kind, start, error] = numbers;
    Config { kind, start, error, path: form.read(path), group: form.read(group), needs: form.read_many(needs), account: form.read(account),
        display: form.read(display) }
}
unsafe fn create(form: Form, manager: u64, name: *const u16, access: u32, config: Config, tag: *mut u32) -> Result<u64, u32> {
    let manager = find(manager, true)?;
    let name = form.read(name).ok_or(INVALID_ADDRESS)?;
    if manager.access & 2 == 0 {
        return Err(DENIED);
    }
    if !tag.is_null() {
        // Reihenfolgen innerhalb einer Gruppe haben nur Treiber.
        if config.group.as_ref().is_none_or(|group| group.is_empty()) {
            return Err(INVALID_PARAMETER);
        }
        tag.write(0);
    }
    open(config.write(Writer::new(CREATE).number(access).text(&name)), false)
}
#[bridge::export]
pub unsafe extern "system" fn CreateServiceW(manager: u64, name: *const u16, display: *const u16, access: u32, kind: u32, start: u32, error: u32,
    path: *const u16, group: *const u16, tag: *mut u32, needs: *const u16, account: *const u16, _password: *const u16) -> u64 {
    opened(create(W, manager, name, access, read_config(W, [kind, start, error], [path, group, needs, account, display]), tag))
}
#[bridge::export]
pub unsafe extern "system" fn CreateServiceA(manager: u64, name: *const u16, display: *const u16, access: u32, kind: u32, start: u32, error: u32,
    path: *const u16, group: *const u16, tag: *mut u32, needs: *const u16, account: *const u16, _password: *const u16) -> u64 {
    opened(create(A, manager, name, access, read_config(A, [kind, start, error], [path, group, needs, account, display]), tag))
}
#[bridge::export]
pub unsafe extern "system" fn DeleteService(service: u64) -> i32 {
    truth(call(service, false, Writer::new(DELETE)).map(drop))
}

unsafe fn change(service: u64, config: Config, tag: *mut u32) -> i32 {
    if !tag.is_null() {
        return fail(INVALID_PARAMETER);
    }
    truth(call(service, false, config.write(Writer::new(CHANGE))).map(drop))
}
#[bridge::export]
pub unsafe extern "system" fn ChangeServiceConfigW(service: u64, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16,
    tag: *mut u32, needs: *const u16, account: *const u16, _password: *const u16, display: *const u16) -> i32 {
    change(service, read_config(W, [kind, start, error], [path, group, needs, account, display]), tag)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeServiceConfigA(service: u64, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16,
    tag: *mut u32, needs: *const u16, account: *const u16, _password: *const u16, display: *const u16) -> i32 {
    change(service, read_config(A, [kind, start, error], [path, group, needs, account, display]), tag)
}

unsafe fn query_config(form: Form, service: u64, buffer: *mut u8, room: u32, needed: *mut u32) -> Result<(), u32> {
    if room > MOST_CONFIG {
        return Err(BAD_STUB);
    }
    let answer = call(service, false, Writer::new(CONFIG))?;
    let config = whole(Config::read(&mut Reader(&answer)))?;
    // QUERY_SERVICE_CONFIG
    let mut sheet = Sheet::new(form, buffer, place(64, 36));
    sheet.number(0, config.kind);
    sheet.number(4, config.start);
    sheet.number(8, config.error);
    let filled = |text: Option<Vec<u16>>| text.unwrap_or_default();
    for (at, text) in [(place(16, 12), config.path), (place(24, 16), config.group), (place(40, 24), config.needs),
        (place(48, 28), config.account), (place(56, 32), config.display)] {
        sheet.text(at, Some(&filled(text)));
    }
    sheet.give(room, needed)
}
#[bridge::export]
pub unsafe extern "system" fn QueryServiceConfigW(service: u64, buffer: *mut u8, room: u32, needed: *mut u32) -> i32 {
    truth(query_config(W, service, buffer, room, needed))
}
#[bridge::export]
pub unsafe extern "system" fn QueryServiceConfigA(service: u64, buffer: *mut u8, room: u32, needed: *mut u32) -> i32 {
    truth(query_config(A, service, buffer, room, needed))
}

unsafe fn query_extra(form: Form, service: u64, level: u32, buffer: *mut u8, room: u32, needed: *mut u32) -> Result<(), u32> {
    if room > MOST_CONFIG {
        return Err(BAD_STUB);
    }
    let answer = call(service, false, Writer::new(EXTRA).number(level))?;
    let mut from = Reader(&answer);
    let mut sheet;
    match level {
        1 | 6 => {
            sheet = Sheet::new(form, buffer, size_of::<nt::Word>());
            sheet.text(0, whole(from.maybe())?.as_deref());
        }
        2 => {
            // SERVICE_FAILURE_ACTIONS
            sheet = Sheet::new(form, buffer, place(40, 20));
            sheet.number(0, whole(from.number())?);
            let (message, command, count) = (whole(from.maybe())?, whole(from.maybe())?, whole(from.number())?);
            sheet.number(place(24, 12), count);
            if count > 0 {
                sheet.data(place(32, 16), from.0);
            }
            sheet.text(place(8, 4), message.as_deref());
            sheet.text(place(16, 8), command.as_deref());
        }
        8 => sheet = Sheet::new(form, buffer, place(24, 12)),
        11 => sheet = Sheet::new(form, buffer, 1),
        12 => sheet = Sheet::new(form, buffer, 4),
        _ => {
            sheet = Sheet::new(form, buffer, 4);
            sheet.number(0, whole(from.number())?);
        }
    }
    sheet.give(room, needed)
}
#[bridge::export]
pub unsafe extern "system" fn QueryServiceConfig2W(service: u64, level: u32, buffer: *mut u8, room: u32, needed: *mut u32) -> i32 {
    truth(query_extra(W, service, level, buffer, room, needed))
}
#[bridge::export]
pub unsafe extern "system" fn QueryServiceConfig2A(service: u64, level: u32, buffer: *mut u8, room: u32, needed: *mut u32) -> i32 {
    truth(query_extra(A, service, level, buffer, room, needed))
}
unsafe fn change_extra(form: Form, service: u64, level: u32, info: *const nt::Word) -> Result<(), u32> {
    let message = Writer::new(CHANGE_EXTRA).number(level);
    if info.is_null() {
        // Nichts angegeben heißt nichts ändern.
        return find(service, false).map(drop);
    }
    let message = match level {
        1 => {
            // Kein Text heißt so lassen, ein leerer löscht.
            let Some(text) = form.read(info.read() as *const u16) else { return find(service, false).map(drop) };
            message.maybe(Some(&text))
        }
        6 => message.maybe(form.read_many(info.read() as *const u16).as_deref()),
        2 => {
            let numbers = info.cast::<u32>();
            let steps = info.add(4).read() as *const u32;
            let message = message.number(numbers.read()).maybe(form.read(info.add(1).read() as *const u16).as_deref())
                .maybe(form.read(info.add(2).read() as *const u16).as_deref());
            match (steps.is_null(), info.add(3).cast::<u32>().read()) {
                (true, _) => message.number(NO_CHANGE),
                (_, count) if count > 64 => return Err(INVALID_PARAMETER),
                (_, count) => (0..2 * count as usize).fold(message.number(count), |message, i| message.number(steps.add(i).read())),
            }
        }
        _ => message.number(info.cast::<u32>().read()),
    };
    call(service, false, message).map(drop)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeServiceConfig2W(service: u64, level: u32, info: *const nt::Word) -> i32 {
    truth(change_extra(W, service, level, info))
}
#[bridge::export]
pub unsafe extern "system" fn ChangeServiceConfig2A(service: u64, level: u32, info: *const nt::Word) -> i32 {
    truth(change_extra(A, service, level, info))
}

/// SERVICE_STATUS und die Nummer des Prozesses
fn read_status(from: &mut Reader) -> Option<[u32; 9]> {
    let mut status = [0; 9];
    for number in &mut status[..8] {
        *number = from.number()?;
    }
    Some(status)
}
fn status_of(service: u64) -> Result<[u32; 9], u32> {
    let answer = call(service, false, Writer::new(STATUS))?;
    whole(read_status(&mut Reader(&answer)))
}
#[bridge::export]
pub unsafe extern "system" fn QueryServiceStatus(service: u64, target: *mut [u32; 7]) -> i32 {
    truth(status_of(service).map(|status| target.write(status[..7].try_into().unwrap_or_default())))
}
#[bridge::export]
pub unsafe extern "system" fn QueryServiceStatusEx(service: u64, level: u32, buffer: *mut [u32; 9], room: u32, needed: *mut u32) -> i32 {
    if level != 0 {
        return fail(INVALID_LEVEL);
    }
    if needed.is_null() {
        return fail(INVALID_ADDRESS);
    }
    needed.write(36);
    if room < 36 {
        return fail(TOO_SMALL);
    }
    truth(status_of(service).map(|status| buffer.write_unaligned(status)))
}

unsafe fn start(form: Form, service: u64, count: u32, words: *const *const u16) -> i32 {
    let words = form.read_words(count, words);
    truth(call(service, false, Writer::new(START).texts(words.iter().map(|word| &word[..]))).map(drop))
}
#[bridge::export]
pub unsafe extern "system" fn StartServiceW(service: u64, count: u32, words: *const *const u16) -> i32 {
    start(W, service, count, words)
}
#[bridge::export]
pub unsafe extern "system" fn StartServiceA(service: u64, count: u32, words: *const *const u16) -> i32 {
    start(A, service, count, words)
}
unsafe fn control(service: u64, code: u32, target: impl FnOnce([u32; 9])) -> Result<(), u32> {
    let handle = find(service, false)?;
    let pipe = handle.pipe.lock();
    let (error, answer) = ask(*pipe, Writer::new(CONTROL).number(code))?;
    // Auch wenn der Dienst den Auftrag nicht annimmt, sagt Windows, wie es um ihn steht.
    if matches!(error, 0 | 1052 | 1061 | 1062) {
        if let Some(status) = read_status(&mut Reader(&answer)) {
            target(status);
        }
    }
    if error == 0 { Ok(()) } else { Err(error) }
}
#[bridge::export]
pub unsafe extern "system" fn ControlService(service: u64, code: u32, target: *mut [u32; 7]) -> i32 {
    if target.is_null() {
        return fail(INVALID_ADDRESS);
    }
    truth(control(service, code, |status| target.write(status[..7].try_into().unwrap_or_default())))
}
/// `target` ist SERVICE_CONTROL_STATUS_REASON_PARAMS, ab 16 steht darin der Zustand. Den Grund merkt sich hier niemand.
#[bridge::export]
pub unsafe extern "system" fn ControlServiceExW(service: u64, code: u32, level: u32, target: *mut u8) -> i32 {
    if level != 1 {
        return fail(INVALID_LEVEL);
    }
    if target.is_null() {
        return fail(INVALID_PARAMETER);
    }
    truth(control(service, code, |status| target.add(16).cast::<[u32; 9]>().write_unaligned(status)))
}
#[bridge::export]
pub unsafe extern "system" fn ControlServiceExA(service: u64, code: u32, level: u32, target: *mut u8) -> i32 {
    ControlServiceExW(service, code, level, target)
}

/// Ein Dienst in einer Liste: Name, Anzeigename, Zustand
type Listed = (Vec<u16>, Vec<u16>, [u32; 9]);
fn read_list(answer: &[u8]) -> Option<Vec<Listed>> {
    let mut from = Reader(answer);
    (0..from.number()?).map(|_| Some((from.text()?, from.text()?, read_status(&mut from)?))).collect()
}
/// ENUM_SERVICE_STATUS und ENUM_SERVICE_STATUS_PROCESS: zwei Zeiger, dann 7 oder 9 Zahlen
const BRIEF: usize = 7;
const FULL: usize = 9;
/// Schreibt so viele, wie passen: vorn die Strukturen, die Texte von hinten her. `numbers` ist `BRIEF` oder `FULL`.
unsafe fn give_list(form: Form, list: &[Listed], numbers: usize, buffer: *mut u8, room: u32, needed: *mut u32, count: *mut u32) -> (usize, Result<(), u32>) {
    const WORD: usize = size_of::<nt::Word>();
    let size = (2 * WORD + 4 * numbers).next_multiple_of(WORD);
    let (mut front, mut back, mut done, mut rest) = (0, room as usize, 0, 0);
    for (name, display, status) in list {
        let texts = [form.encode(name), form.encode(display)];
        let length = size + texts[0].len() + texts[1].len();
        if rest > 0 || buffer.is_null() || front + length > back {
            rest += length;
            continue;
        }
        let entry = buffer.add(front);
        for (i, text) in texts.iter().enumerate() {
            back -= text.len();
            core::ptr::copy_nonoverlapping(text.as_ptr(), buffer.add(back), text.len());
            entry.cast::<*const u8>().add(i).write_unaligned(buffer.add(back));
        }
        core::ptr::copy_nonoverlapping(status.as_ptr().cast::<u8>(), entry.add(2 * WORD), 4 * numbers);
        front += size;
        back &= !1;
        done += 1;
    }
    needed.write(rest as u32);
    count.write(done as u32);
    (done, if rest > 0 { Err(MORE_DATA) } else { Ok(()) })
}
unsafe fn list(form: Form, manager: u64, [kind, state]: [u32; 2], group: *const u16, numbers: usize, buffer: *mut u8, room: u32,
    [needed, count, resume]: [*mut u32; 3]) -> Result<(), u32> {
    if needed.is_null() || count.is_null() {
        return Err(INVALID_ADDRESS);
    }
    needed.write(0);
    count.write(0);
    if find(manager, true)?.access & 4 == 0 {
        return Err(DENIED);
    }
    if kind & 0x3f == 0 || kind & !0x1ff != 0 || !(1..=3).contains(&state) {
        return Err(INVALID_PARAMETER);
    }
    let group = form.read(group);
    let answer = call(manager, true, Writer::new(LIST).number(kind).number(state).maybe(group.as_deref()))?;
    let all = whole(read_list(&answer))?;
    let from = if resume.is_null() { 0 } else { (resume.read() as usize).min(all.len()) };
    let (done, result) = give_list(form, &all[from..], numbers, buffer, room, needed, count);
    if !resume.is_null() {
        resume.write(if result.is_ok() { 0 } else { (from + done) as u32 });
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn EnumServicesStatusW(manager: u64, kind: u32, state: u32, buffer: *mut u8, room: u32, needed: *mut u32,
    count: *mut u32, resume: *mut u32) -> i32 {
    truth(list(W, manager, [kind, state], null(), BRIEF, buffer, room, [needed, count, resume]))
}
#[bridge::export]
pub unsafe extern "system" fn EnumServicesStatusA(manager: u64, kind: u32, state: u32, buffer: *mut u8, room: u32, needed: *mut u32,
    count: *mut u32, resume: *mut u32) -> i32 {
    truth(list(A, manager, [kind, state], null(), BRIEF, buffer, room, [needed, count, resume]))
}
#[bridge::export]
pub unsafe extern "system" fn EnumServicesStatusExW(manager: u64, level: u32, kind: u32, state: u32, buffer: *mut u8, room: u32,
    needed: *mut u32, count: *mut u32, resume: *mut u32, group: *const u16) -> i32 {
    if level != 0 {
        return fail(INVALID_LEVEL);
    }
    truth(list(W, manager, [kind, state], group, FULL, buffer, room, [needed, count, resume]))
}
#[bridge::export]
pub unsafe extern "system" fn EnumServicesStatusExA(manager: u64, level: u32, kind: u32, state: u32, buffer: *mut u8, room: u32,
    needed: *mut u32, count: *mut u32, resume: *mut u32, group: *const u16) -> i32 {
    if level != 0 {
        return fail(INVALID_LEVEL);
    }
    truth(list(A, manager, [kind, state], group, FULL, buffer, room, [needed, count, resume]))
}
unsafe fn dependents(form: Form, service: u64, state: u32, buffer: *mut u8, room: u32, needed: *mut u32, count: *mut u32) -> i32 {
    if needed.is_null() || count.is_null() {
        return fail(INVALID_ADDRESS);
    }
    needed.write(0);
    count.write(0);
    if !(1..=3).contains(&state) {
        return fail(INVALID_PARAMETER);
    }
    truth(call(service, false, Writer::new(DEPENDENTS).number(state)).and_then(|answer| whole(read_list(&answer)))
        .and_then(|all| give_list(form, &all, BRIEF, buffer, room, needed, count).1))
}
#[bridge::export]
pub unsafe extern "system" fn EnumDependentServicesW(service: u64, state: u32, buffer: *mut u8, room: u32, needed: *mut u32, count: *mut u32) -> i32 {
    dependents(W, service, state, buffer, room, needed, count)
}
#[bridge::export]
pub unsafe extern "system" fn EnumDependentServicesA(service: u64, state: u32, buffer: *mut u8, room: u32, needed: *mut u32, count: *mut u32) -> i32 {
    dependents(A, service, state, buffer, room, needed, count)
}

/// Übersetzt zwischen Name und Anzeigename. `size` zählt Zeichen, ohne die 0 am Ende.
unsafe fn translate(form: Form, manager: u64, kind: u32, name: *const u16, buffer: *mut u8, size: *mut u32) -> i32 {
    let Some(name) = form.read(name) else { return fail(INVALID_ADDRESS) };
    let answer = call(manager, true, Writer::new(kind).text(&name)).and_then(|answer| whole(Reader(&answer).text()));
    let unit = if form.bytes { 1 } else { 2 };
    let text = match &answer {
        Ok(text) => form.encode(text),
        Err(_) => vec![0; unit],
    };
    let room = if buffer.is_null() { 0 } else { size.read() as usize * unit };
    if answer.is_ok() {
        size.write((text.len() / unit) as u32 - 1);
    }
    if room >= unit {
        core::ptr::write_bytes(buffer, 0, unit);
    }
    match answer {
        Err(error) => fail(error),
        Ok(_) if room < text.len() => fail(TOO_SMALL),
        Ok(_) => {
            core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
            1
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetServiceKeyNameW(manager: u64, display: *const u16, buffer: *mut u8, size: *mut u32) -> i32 {
    translate(W, manager, KEY_NAME, display, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetServiceKeyNameA(manager: u64, display: *const u16, buffer: *mut u8, size: *mut u32) -> i32 {
    translate(A, manager, KEY_NAME, display, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetServiceDisplayNameW(manager: u64, name: *const u16, buffer: *mut u8, size: *mut u32) -> i32 {
    translate(W, manager, DISPLAY_NAME, name, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetServiceDisplayNameA(manager: u64, name: *const u16, buffer: *mut u8, size: *mut u32) -> i32 {
    translate(A, manager, DISPLAY_NAME, name, buffer, size)
}

/// Alle Dienste haben dieselben Rechte: das System fast alles, Administratoren alles, sonst jeder nachsehen.
#[bridge::export]
pub unsafe extern "system" fn QueryServiceObjectSecurity(service: u64, parts: u32, buffer: *mut u8, room: u32, needed: *mut u32) -> i32 {
    const READ_CONTROL: u32 = 0x20000;
    const SELF_RELATIVE: u16 = 0x8000;
    const HAS_LIST: u16 = 4;
    if needed.is_null() {
        return fail(INVALID_ADDRESS);
    }
    needed.write(0);
    let handle = match find(service, false) {
        Ok(handle) => handle,
        Err(error) => return fail(error),
    };
    if parts & !7 != 0 || handle.access & READ_CONTROL == 0 {
        return fail(DENIED);
    }
    let system = account::sid(5, &[18]);
    let mut list: Vec<u8> = Vec::new();
    for (sid, mask) in [(system.clone(), 0x2_01fdu32), (account::sid(5, &[32, 544]), 0xf_01ff), (account::sid(5, &[11]), 0x2_018d)] {
        list.extend([0, 0, 8 + sid.len() as u8, 0]);
        list.extend(mask.to_le_bytes());
        list.extend(sid);
    }
    let mut sheet = vec![0u8; 20];
    let mut place = |at: usize, data: &[u8]| {
        let place = sheet.len() as u32;
        sheet[at..at + 4].copy_from_slice(&place.to_le_bytes());
        sheet.extend_from_slice(data);
    };
    if parts & 4 != 0 {
        let head = [2, 0, 8 + list.len() as u8, 0, 3, 0, 0, 0];
        place(16, &[&head[..], &list].concat());
    }
    for (bit, at) in [(1, 4), (2, 8)] {
        if parts & bit != 0 {
            place(at, &system);
        }
    }
    sheet[0] = 1;
    sheet[2..4].copy_from_slice(&(SELF_RELATIVE | if parts & 4 != 0 { HAS_LIST } else { 0 }).to_le_bytes());
    truth(Sheet { form: W, base: buffer as u64, bytes: sheet }.give(room, needed))
}
/// Eigene Rechte für einzelne Dienste gibt es noch nicht.
#[bridge::export]
pub extern "system" fn SetServiceObjectSecurity(service: u64, _parts: u32, _descriptor: *const u8) -> i32 {
    match find(service, false) {
        Ok(handle) => fail(if handle.access & 0x4_0000 == 0 { DENIED } else { NOT_SUPPORTED }),
        Err(error) => fail(error),
    }
}
/// Das Sperren hat auch bei Windows seit langem keine Wirkung mehr.
#[bridge::export]
pub extern "system" fn LockServiceDatabase(manager: u64) -> u64 {
    match find(manager, true) {
        Ok(handle) if handle.access & 8 != 0 => 1,
        Ok(_) => fail(DENIED) as u64,
        Err(error) => fail(error) as u64,
    }
}
#[bridge::export]
pub extern "system" fn UnlockServiceDatabase(lock: u64) -> i32 {
    if lock == 1 { 1 } else { fail(INVALID_HANDLE) }
}
#[bridge::export]
pub extern "system" fn NotifyServiceStatusChangeW(_service: u64, _mask: u32, _buffer: *mut u8) -> u32 {
    NOT_SUPPORTED
}

/// Ein Dienst in diesem Programm
struct Own {
    name: Vec<u16>,
    /// Funktion, Angabe dazu und ob sie die lange Fassung ist
    handler: Option<(u64, u64, bool)>,
}
#[derive(PartialEq, Clone, Copy)]
enum Stage {
    Fresh,
    Failed,
    Serving,
}
static STAGE: Mutex<Stage> = Mutex::new(Stage::Fresh);
static OWN: Mutex<Vec<Own>> = Mutex::new(Vec::new());
/// Für Zustände gibt es eine eigene Verbindung, die andere wartet auf den nächsten Auftrag.
static REPORTS: Mutex<u64> = Mutex::new(0);

/// Was ein neuer Dienst zum Loslegen braucht
struct Begin {
    entry: u64,
    words: Vec<Vec<u8>>,
}
unsafe extern "system" fn begin(begin: *mut Begin) -> u32 {
    let Begin { entry, words } = *alloc::boxed::Box::from_raw(begin);
    let places: Vec<nt::Word> = words.iter().map(|word| word.as_ptr() as nt::Word).chain([0]).collect();
    core::mem::transmute::<nt::Word, extern "system" fn(u32, *const nt::Word)>(entry as nt::Word)(words.len() as u32, places.as_ptr());
    0
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: *mut u32) -> u64;
}
/// Wartet auf Aufträge der Verwaltung, bis in diesem Programm kein Dienst mehr läuft.
unsafe fn dispatch(form: Form, table: *const [nt::Word; 2]) -> Result<(), u32> {
    {
        let mut stage = STAGE.lock();
        if *stage != Stage::Fresh {
            return Err(1056);
        }
        *stage = Stage::Failed;
    }
    let mut entries = Vec::new();
    while !table.is_null() && table.add(entries.len()).read()[1] != 0 {
        let [name, entry] = table.add(entries.len()).read();
        entries.push((form.read(name as *const u16).unwrap_or_default(), u64::from(entry)));
    }
    if entries.is_empty() {
        return Err(INVALID_PARAMETER);
    }
    let pipe = connect().map_err(|_| NO_CONNECTION)?;
    if good(ask(pipe, Writer::new(SERVE))).is_err() {
        CloseHandle(pipe);
        return Err(NO_CONNECTION);
    }
    *STAGE.lock() = Stage::Serving;
    let mut result = 0;
    while let Ok(order) = good(ask(pipe, Writer::new(NEXT).number(result))) {
        match obey(form, &entries, &order) {
            Some(answer) => result = answer,
            None => break,
        }
    }
    CloseHandle(pipe);
    Ok(())
}
/// `None`: Es gibt nichts mehr zu tun.
unsafe fn obey(form: Form, entries: &[(Vec<u16>, u64)], order: &[u8]) -> Option<u32> {
    const NOT_IN_PROGRAM: u32 = 1083;
    let mut from = Reader(order);
    match from.number()? {
        DO_START => {
            let (name, shared, words) = (from.text()?, from.number()? != 0, from.texts()?);
            // Wohnt der Dienst allein, ist es immer der erste, egal wie er dort heißt.
            let found = if shared { entries.iter().find(|entry| same(&entry.0, &name)) } else { entries.first() };
            let Some(&(_, entry)) = found else { return Some(NOT_IN_PROGRAM) };
            {
                let mut own = OWN.lock();
                match own.iter_mut().find(|own| same(&own.name, &name)) {
                    Some(own) => own.handler = None,
                    None => own.push(Own { name, handler: None }),
                }
            }
            let work = Begin { entry, words: words.iter().map(|word| form.encode(word)).collect() };
            let work = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(work));
            let thread = CreateThread(0, 0, begin as *const () as usize, work as u64, 0, null_mut());
            if thread == 0 {
                drop(alloc::boxed::Box::from_raw(work));
                return Some(1054); // ERROR_SERVICE_NO_THREAD
            }
            CloseHandle(thread);
            Some(0)
        }
        DO_CONTROL => {
            let (name, code) = (from.text()?, from.number()?);
            let handler = OWN.lock().iter().find(|own| same(&own.name, &name)).and_then(|own| own.handler);
            let Some((function, argument, long)) = handler else { return Some(1061) };
            if long {
                core::mem::transmute::<nt::Word, extern "system" fn(u32, u32, nt::Word, nt::Word) -> u32>(function as nt::Word)(code, 0, 0, argument as nt::Word);
            } else {
                core::mem::transmute::<nt::Word, extern "system" fn(u32)>(function as nt::Word)(code);
            }
            Some(0)
        }
        _ => None,
    }
}
fn same(one: &[u16], other: &[u16]) -> bool {
    from_utf16(one).flat_map(char::to_lowercase).eq(from_utf16(other).flat_map(char::to_lowercase))
}
#[bridge::export]
pub unsafe extern "system" fn StartServiceCtrlDispatcherW(table: *const [nt::Word; 2]) -> i32 {
    truth(dispatch(W, table))
}
#[bridge::export]
pub unsafe extern "system" fn StartServiceCtrlDispatcherA(table: *const [nt::Word; 2]) -> i32 {
    truth(dispatch(A, table))
}
/// Der Handle für `SetServiceStatus` ist die Stelle in `OWN`, ab 1.
fn register(name: Option<Vec<u16>>, handler: (u64, u64, bool)) -> u64 {
    match *STAGE.lock() {
        Stage::Serving => {}
        Stage::Failed => return fail(INVALID_HANDLE) as u64,
        Stage::Fresh => return fail(NO_CONNECTION) as u64,
    }
    let mut own = OWN.lock();
    let name = name.unwrap_or_default();
    // Gibt es nur einen, zählt sein Name nicht.
    let at = own.iter().position(|own| same(&own.name, &name)).or((own.len() == 1).then_some(0));
    let Some(at) = at else { return fail(NOT_THERE) as u64 };
    own[at].handler = (handler.0 != 0).then_some(handler);
    at as u64 + 1
}
#[bridge::export]
pub unsafe extern "system" fn RegisterServiceCtrlHandlerW(name: *const u16, handler: u64) -> u64 {
    register(W.read(name), (handler, 0, false))
}
#[bridge::export]
pub unsafe extern "system" fn RegisterServiceCtrlHandlerA(name: *const u16, handler: u64) -> u64 {
    register(A.read(name), (handler, 0, false))
}
#[bridge::export]
pub unsafe extern "system" fn RegisterServiceCtrlHandlerExW(name: *const u16, handler: u64, argument: u64) -> u64 {
    register(W.read(name), (handler, argument, true))
}
#[bridge::export]
pub unsafe extern "system" fn RegisterServiceCtrlHandlerExA(name: *const u16, handler: u64, argument: u64) -> u64 {
    register(A.read(name), (handler, argument, true))
}
#[bridge::export]
pub unsafe extern "system" fn SetServiceStatus(handle: u64, status: *const [u32; 7]) -> i32 {
    let name = OWN.lock().get((handle as usize).wrapping_sub(1)).map(|own| own.name.clone());
    let Some(name) = name else { return fail(INVALID_HANDLE) };
    if status.is_null() {
        return fail(INVALID_ADDRESS);
    }
    let message = status.read().iter().fold(Writer::new(SET_STATUS).text(&name), |message, &number| message.number(number));
    let mut pipe = REPORTS.lock();
    if *pipe == 0 {
        match connect() {
            Ok(new) => *pipe = new,
            Err(error) => return fail(error),
        }
    }
    truth(good(ask(*pipe, message)).map(drop))
}
