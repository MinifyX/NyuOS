// SPDX-License-Identifier: GPL-2.0-or-later
//! Der einzige Weg, auf dem der Kernel Programmspeicher liest oder schreibt.
//!
//! Zeiger aus Programmen sind grundsätzlich nicht vertrauenswürdig. Hier wird geprüft,
//! dass sie nicht in den Kernel zeigen. Fehlt der Speicher oder ist er schreibgeschützt,
//! liefert die CPU einen Fehler, der zu `ACCESS_VIOLATION` wird. Jeder Wert wird genau
//! einmal kopiert und danach nur noch die Kopie benutzt.
//!
//! Zeigt eine Adresse in eine eingeblendete Datei, deren Seite noch fehlt, wird sie geholt und weiterkopiert. Das liest
//! vom Datenträger und braucht Sperren, geht also nur, wenn der Thread selbst keine hält. Sonst gilt sie als ungültig.
use crate::{cpu, interrupts::SMAP, process};
use core::{arch::global_asm, mem::{size_of, MaybeUninit}};
use nt::Status;

pub const START: u64 = 0x1_0000;
/// Die letzten 64 KiB bleiben frei. So kann ein Programm nie direkt an der Grenze des
/// gültigen Adressraums laufen, was bei `sysret` auf Intel-CPUs gefährlich wäre.
pub const END: u64 = 0x7fff_ffff_0000;

global_asm!(
    ".global user_copy, user_copy_move, user_copy_failed",
    "user_copy:",
    "mov rcx, rdx",
    "cmp byte ptr [rip + {smap}], 0",
    "je user_copy_move",
    "stac",
    "user_copy_move:",
    "rep movsb",
    "xor eax, eax",
    "2:",
    "cmp byte ptr [rip + {smap}], 0",
    "je 3f",
    "clac",
    "3: ret",
    "user_copy_failed:",
    "mov rax, rcx",
    "jmp 2b",
    smap = sym SMAP,
);
extern "sysv64" {
    fn user_copy(to: *mut u8, from: *const u8, length: usize) -> usize;
    fn user_copy_move();
    fn user_copy_failed();
}

/// Darf eine fehlende Seite einer Datei geholt werden?
#[derive(Clone, Copy, PartialEq)]
pub enum Fetch {
    /// Wenn der Thread gerade keine Sperre hält
    Auto,
    /// Der Aufrufer hält höchstens Sperren, die beim Holen niemand braucht.
    Always,
    /// Der Aufrufer liest oder schreibt selbst gerade eine Datei.
    Never,
}

/// Wo es nach einem Seitenfehler an `instruction` weitergeht, falls der beim Kopieren
/// aus oder in Programmspeicher passiert ist.
pub fn recover(instruction: u64, address: u64) -> Option<u64> {
    (instruction == user_copy_move as *const () as u64 && address < END)
        .then_some(user_copy_failed as *const () as u64)
}

/// Typen, bei denen jedes Bitmuster gültig ist und die keine Lücken haben. Lücken
/// könnten Reste aus dem Kernel verraten.
///
/// # Safety
/// Genau das muss stimmen.
pub unsafe trait Plain: Copy {}
unsafe impl Plain for u8 {}
unsafe impl Plain for u16 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for u64 {}
unsafe impl Plain for i32 {}
unsafe impl Plain for i64 {}
unsafe impl<T: Plain, const N: usize> Plain for [T; N] {}
unsafe impl Plain for nt::afd::PollInfo {}
unsafe impl Plain for nt::clock::ClockInfo {}
unsafe impl Plain for nt::event::EventHead {}
unsafe impl Plain for nt::sound::SoundState {}
unsafe impl Plain for nt::net::SocketAddress {}
unsafe impl Plain for nt::net::SocketInfo {}
unsafe impl Plain for nt::net::SocketPoll {}
unsafe impl Plain for nt::net::NetworkInfo {}
unsafe impl Plain for nt::net::SocketBuffer {}
unsafe impl Plain for nt::net::SocketRequest {}

fn check(address: u64, length: usize) -> Result<(), Status> {
    let end = address.checked_add(length as u64).ok_or(Status::ACCESS_VIOLATION)?;
    if address < START || end > END {
        return Err(Status::ACCESS_VIOLATION);
    }
    cpu::barrier();
    Ok(())
}

/// `write`: Das Ziel gehört dem Programm, sonst die Quelle.
unsafe fn copy(to: *mut u8, from: *const u8, length: usize, write: bool, fetch: Fetch) -> Result<(), Status> {
    let (mut done, mut stuck) = (0, 0);
    loop {
        let left = user_copy(to.add(done), from.add(done), length - done);
        if left == 0 {
            return Ok(());
        }
        // Andere Threads können die Seite sofort wieder verdrängen, aber nicht endlos.
        stuck = if length - left > done { 0 } else { stuck + 1 };
        done = length - left;
        let address = if write { to as u64 } else { from as u64 } + done as u64;
        if fetch == Fetch::Never || stuck > 100 || !process::fetch(address, write, fetch == Fetch::Always)? {
            return Err(Status::ACCESS_VIOLATION);
        }
    }
}

pub fn read<T: Plain>(address: u64) -> Result<T, Status> {
    check(address, size_of::<T>())?;
    let mut value = MaybeUninit::<T>::uninit();
    unsafe {
        copy(value.as_mut_ptr().cast(), address as *const u8, size_of::<T>(), false, Fetch::Auto)?;
        Ok(value.assume_init())
    }
}

pub fn write<T: Plain>(address: u64, value: T) -> Result<(), Status> {
    check(address, size_of::<T>())?;
    unsafe { copy(address as *mut u8, (&value as *const T).cast(), size_of::<T>(), true, Fetch::Auto) }
}

pub fn read_bytes(address: u64, buffer: &mut [u8]) -> Result<(), Status> {
    read_with(address, buffer, Fetch::Auto)
}
pub fn read_with(address: u64, buffer: &mut [u8], fetch: Fetch) -> Result<(), Status> {
    check(address, buffer.len())?;
    unsafe { copy(buffer.as_mut_ptr(), address as *const u8, buffer.len(), false, fetch) }
}

pub fn write_bytes(address: u64, bytes: &[u8]) -> Result<(), Status> {
    write_with(address, bytes, Fetch::Auto)
}
pub fn write_with(address: u64, bytes: &[u8], fetch: Fetch) -> Result<(), Status> {
    check(address, bytes.len())?;
    unsafe { copy(address as *mut u8, bytes.as_ptr(), bytes.len(), true, fetch) }
}
