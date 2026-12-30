// SPDX-License-Identifier: GPL-2.0-or-later
//! Bibliotheken eigener Aktionen laufen in einem eigenen `msiexec`, passend mit 64 oder 32 Bit. Stürzt eine ab, ist nur dieser weg, und die
//! Installation nimmt alles zurück.
//!
//! Beide reden über zwei Leitungen ohne Namen, da kommt kein anderes Programm dazwischen. Eine Nachricht ist ihre Länge, ihre Art und der
//! Inhalt aus `msikern::calls`.
use crate::{files::wide, handles::{self, Item}, machine};
use alloc::{format, string::String, vec, vec::Vec};
use client::{kernel32::*, last_error, Mutex};
use msikern::{calls::{Answer, Ask, Op}, code, install::world::Done};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePipe(read: *mut u64, write: *mut u64, security: u64, size: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
}
const ASK: u8 = 0;
const DONE: u8 = 1;
const FAILED: u8 = 2;
/// Größere Nachrichten schickt niemand.
const MOST: usize = 1 << 28;

/// Lesen und Schreiben
struct Pipes([u64; 2]);
impl Drop for Pipes {
    fn drop(&mut self) {
        self.0.iter().for_each(|&pipe| unsafe {
            CloseHandle(pipe);
        });
    }
}
impl Pipes {
    fn send(&self, kind: u8, body: &[u8]) -> bool {
        let data: Vec<u8> = (body.len() as u32).to_le_bytes().into_iter().chain([kind]).chain(body.iter().copied()).collect();
        let mut rest = &data[..];
        while !rest.is_empty() {
            let mut count = 0;
            if unsafe { WriteFile(self.0[1], rest.as_ptr(), rest.len().min(1 << 16) as u32, &mut count, 0) } == 0 || count == 0 {
                return false;
            }
            rest = &rest[count as usize..];
        }
        true
    }
    fn fill(&self, target: &mut [u8]) -> Option<()> {
        let mut done = 0;
        while done < target.len() {
            let mut count = 0;
            if unsafe { ReadFile(self.0[0], target[done..].as_mut_ptr(), (target.len() - done).min(1 << 16) as u32, &mut count, 0) } == 0 || count == 0 {
                return None;
            }
            done += count as usize;
        }
        Some(())
    }
    fn receive(&self) -> Option<(u8, Vec<u8>)> {
        let mut head = [0; 5];
        self.fill(&mut head)?;
        let size = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let mut body = vec![0; if size <= MOST { size } else { return None }];
        self.fill(&mut body)?;
        Some((head[4], body))
    }
}
/// Läuft die Bibliothek mit 32 Bit?
fn is_narrow(path: &str) -> Option<bool> {
    let head = crate::files::File::open(path, crate::files::READ, crate::files::OPEN).ok().and_then(|file| {
        let mut head = vec![0; 4096];
        let count = verbund::Source::read(&file, 0, &mut head).ok()?;
        head.truncate(count);
        Some(head)
    })?;
    let at = u32::from_le_bytes(head.get(0x3c..0x40)?.try_into().ok()?) as usize;
    match head.get(at..at.checked_add(6)?)? {
        [b'P', b'E', 0, 0, 0x4c, 1] => Some(true),
        [b'P', b'E', 0, 0, 0x64, 0x86] => Some(false),
        _ => None,
    }
}
/// `System32\msiexec.exe`, auch aus einem Prozess mit 32 Bit
pub fn program(narrow: bool) -> &'static str {
    match (narrow, size_of::<Word>()) {
        (true, _) => r"C:\Windows\SysWOW64\msiexec.exe",
        (false, 8) => r"C:\Windows\System32\msiexec.exe",
        _ => r"C:\Windows\Sysnative\msiexec.exe",
    }
}
pub fn call(path: &str, function: &str, serve: &mut dyn FnMut(Ask) -> Answer) -> Done<u32> {
    let narrow = is_narrow(path).ok_or(193u32)?; // ERROR_BAD_EXE_FORMAT
    let (mut to, mut from) = ([0; 2], [0; 2]);
    // SECURITY_ATTRIBUTES: vererbbar
    let inherit = [size_of::<[Word; 3]>() as Word, 0, 1];
    unsafe {
        let security = inherit.as_ptr() as u64;
        let [to_read, to_write] = &mut to;
        if CreatePipe(to_read, to_write, security, 0) == 0 {
            return Err(last_error());
        }
        let [from_read, from_write] = &mut from;
        if CreatePipe(from_read, from_write, security, 0) == 0 {
            let error = last_error();
            drop(Pipes(to));
            return Err(error);
        }
    }
    let (own, other) = (Pipes([from[0], to[1]]), Pipes([to[0], from[1]]));
    own.0.iter().for_each(|&pipe| unsafe {
        SetHandleInformation(pipe, 1, 0);
    });
    let line = format!("\"{}\" /nyu-aktion {} {}", program(narrow), other.0[0] as u32, other.0[1] as u32);
    let process = machine::start(&line, "", true);
    // Erst ohne diese Enden merkt das Lesen, dass der andere weg ist.
    drop(other);
    let process = process?;
    let mut done = None;
    let first = Answer { texts: [path, function].map(String::from).into(), ..Answer::default() };
    if own.send(ASK, &first.pack()) {
        while let Some((kind, body)) = own.receive() {
            let number = || body.get(..4).and_then(|four| four.try_into().ok()).map_or(u32::MAX, u32::from_le_bytes);
            match kind {
                ASK => {
                    let answer = Ask::unpack(&body).map_or(Answer::code(code::INVALID_PARAMETER), &mut *serve);
                    if !own.send(ASK, &answer.pack()) {
                        break;
                    }
                }
                DONE => done = Some(Ok(number())),
                _ => done = Some(Err(number())),
            }
        }
    }
    let end = machine::wait(process);
    done.unwrap_or(Err(end))
}

/// Die Leitung zur Installation, wenn dieser Prozess für sie eine Aktion ausführt
static FAR: Mutex<Option<Pipes>> = Mutex::new(None);
/// Fragt die Installation. Dort hat jedes Objekt seine eigene Nummer.
pub fn ask(ask: &Ask) -> Answer {
    let lost = Answer::code(code::INSTALL_SERVICE_FAILURE);
    let far = FAR.lock();
    let Some(pipes) = &*far else { return Answer::code(code::INVALID_HANDLE) };
    if !pipes.send(ASK, &ask.pack()) {
        return lost;
    }
    pipes.receive().and_then(|(_, body)| Answer::unpack(&body)).unwrap_or(lost)
}
/// Der Prozess auf der anderen Seite: `line` sind die beiden Leitungen.
pub fn serve(line: &str) -> u32 {
    let mut numbers = line.split_whitespace().filter_map(|word| word.parse::<u32>().ok());
    let (Some(read), Some(write)) = (numbers.next(), numbers.next()) else { return code::INVALID_COMMAND_LINE };
    let pipes = Pipes([read.into(), write.into()]);
    let Some(order) = pipes.receive().and_then(|(_, body)| Answer::unpack(&body)).filter(|order| order.texts.len() == 2) else { return code::INVALID_COMMAND_LINE };
    *FAR.lock() = Some(pipes);
    let done = unsafe { run(&order.texts[0], &order.texts[1]) };
    if let Some(pipes) = &*FAR.lock() {
        let (kind, number) = done.map_or_else(|error| (FAILED, error), |code| (DONE, code));
        pipes.send(kind, &number.to_le_bytes());
    }
    0
}
unsafe fn run(path: &str, function: &str) -> Done<u32> {
    // Was sie selbst braucht, liegt vielleicht daneben.
    const OWN_FOLDER: u32 = 8;
    let module = LoadLibraryExW(wide(path).as_ptr(), 0, OWN_FOLDER);
    if module == 0 {
        return Err(last_error());
    }
    let name: Vec<u8> = function.bytes().chain([0]).collect();
    let entry = match function.strip_prefix('#').and_then(|number| number.parse::<u16>().ok()) {
        Some(number) => GetProcAddress(module, usize::from(number) as *const u8),
        None => GetProcAddress(module, name.as_ptr()),
    };
    if entry == 0 {
        return Err(127); // ERROR_PROC_NOT_FOUND
    }
    let work: unsafe extern "system" fn(u32) -> u32 = core::mem::transmute(entry as usize);
    let session = handles::add(Item::Far(0));
    let code = work(session);
    handles::close_all();
    Ok(code)
}
/// Schließt dort, was hier niemand mehr hält.
pub fn close(number: u32) -> u32 {
    if number == 0 { code::SUCCESS } else { ask(&Ask::new(Op::Close, number, &[], &[])).code }
}
