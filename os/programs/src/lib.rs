// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Grundlage für eigene Programme, die ohne Bibliotheken direkt mit dem Kernel sprechen.
#![no_std]

use core::{arch::asm, fmt};
pub use nt::{Attributes, Text};
use nt::{access::*, offset::*, Status, CURRENT_PROCESS, FILE_NON_DIRECTORY_FILE,
    FILE_SYNCHRONOUS_NONALERT};

nt::syscalls!(nt::call_stubs);

nt::calls!();

/// Öffnet eine Datei wie `C:\\Ordner\\Datei` zum Lesen der Reihe nach.
pub fn open(path: &[u16]) -> Result<u64, Status> {
    let mut full = [0; 512];
    let prefix = [b'\\', b'?', b'?', b'\\'].map(u16::from);
    let full = full.get_mut(..4 + path.len()).ok_or(Status::NAME_TOO_LONG)?;
    full[..4].copy_from_slice(&prefix);
    full[4..].copy_from_slice(path);
    let (mut file, name) = (0, Text::new(full));
    let status = unsafe {
        NtOpenFile(&mut file, GENERIC_READ | SYNCHRONIZE, &Attributes::new(&name), &mut [0; 2], 1,
            FILE_SYNCHRONOUS_NONALERT | FILE_NON_DIRECTORY_FILE)
    };
    if status == Status::SUCCESS { Ok(file) } else { Err(status) }
}

/// Liest ab der aktuellen Stelle.
pub fn read(file: u64, buffer: &mut [u8]) -> Result<usize, Status> {
    let mut result = [0; 2];
    let status = unsafe {
        NtReadFile(file, 0, 0, 0, &mut result, buffer.as_mut_ptr(), buffer.len() as u32,
            core::ptr::null(), 0)
    };
    if status == Status::SUCCESS { Ok(result[1] as usize) } else { Err(status) }
}

/// Wert aus dem TEB, wie bei Windows über das GS-Register.
pub fn thread_block(offset: u64) -> u64 {
    let value;
    unsafe { asm!("mov {}, gs:[{}]", out(reg) value, in(reg) offset, options(readonly, nostack)) };
    value
}
pub fn process_block() -> u64 {
    thread_block(TEB_PEB)
}
pub fn parameters() -> u64 {
    unsafe { ((process_block() + PEB_PARAMETERS) as *const u64).read() }
}
pub fn input() -> u64 {
    unsafe { ((parameters() + PARAMETERS_STDIN) as *const u64).read() }
}
pub fn output() -> u64 {
    unsafe { ((parameters() + PARAMETERS_STDOUT) as *const u64).read() }
}
/// Dorthin gehören Fehlermeldungen.
pub fn errors() -> u64 {
    unsafe { ((parameters() + PARAMETERS_STDERR) as *const u64).read() }
}

/// Alles hinter dem Programmnamen.
pub fn arguments() -> &'static [u16] {
    let line = parameters() + PARAMETERS_COMMAND_LINE;
    let text = unsafe {
        let length = (line as *const u16).read() / 2;
        let start = ((line + 8) as *const *const u16).read();
        core::slice::from_raw_parts(start, length.into())
    };
    let name = text.iter().position(|&c| c == u16::from(b' ')).map_or(text.len(), |i| i + 1);
    &text[name..]
}

struct Output(u64);
impl fmt::Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let mut result = [0; 2];
        let status = unsafe {
            NtWriteFile(self.0, 0, 0, 0, &mut result, text.as_ptr(), text.len() as u32, 0, 0)
        };
        if status == Status::SUCCESS { Ok(()) } else { Err(fmt::Error) }
    }
}
pub fn print(text: fmt::Arguments) {
    let _ = fmt::Write::write_fmt(&mut Output(output()), text);
}
pub fn complain(text: fmt::Arguments) {
    let _ = fmt::Write::write_fmt(&mut Output(errors()), text);
}
#[macro_export]
macro_rules! println {
    ($($text:tt)*) => { $crate::print(format_args!("{}\n", format_args!($($text)*))) };
}

pub fn exit(status: Status) -> ! {
    unsafe { NtTerminateProcess(CURRENT_PROCESS, status) };
    unreachable!()
}

/// Wartet so viele Millisekunden.
pub fn sleep(milliseconds: i64) {
    unsafe { NtDelayExecution(0, &(-milliseconds * 10_000)) };
}

/// Legt den Einsprungpunkt fest. Kehrt `$main` zurück, endet das Programm erfolgreich.
#[macro_export]
macro_rules! entry {
    ($main:path) => {
        #[no_mangle]
        extern "win64" fn start(_process_block: u64) -> ! {
            $main();
            $crate::exit(nt::Status::SUCCESS)
        }
    };
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("Programmfehler: {info}");
    unsafe { NtTerminateProcess(CURRENT_PROCESS, Status(0xe000_0001)) };
    loop {}
}
