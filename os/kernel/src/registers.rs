// SPDX-License-Identifier: GPL-2.0-or-later
//! Register eines angehaltenen Threads: Aufräumer wie in .NET lesen sie, um zu sehen, was er gerade benutzt, und leiten ihn um.
//! Gelesen wird, was beim Eintritt in den Kernel auf seinem Stapel liegen blieb. Geschrieben wird nie dorthin, denn er steckt
//! vielleicht mitten in einem Aufruf: Neue Werte warten, bis er ins Programm zurückkehrt, und er setzt sie dann selbst ein.
use crate::{cpu::{self, FloatState}, interrupts::Frame, memory::user, process::{self, Thread}, scheduler, time};
use alloc::{boxed::Box, vec, vec::Vec};
use core::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use nt::{context, context_32, Status};

/// Rechenergebnisse und Richtung. Alles andere, etwa ob Interrupts an sind, geht das Programm nichts an.
const OWN_FLAGS: u64 = 0xcd5;
const USUAL_FLAGS: u64 = 0x202;
/// So lange darf er auf einem anderen Kern noch zu tun haben.
const PATIENCE: u64 = 1_000_000_000;

/// Der Zustand im Format von Windows
pub fn describe(frame: &Frame, float: &FloatState, rip: u64) -> [u8; context::SIZE] {
    let mut state = [0u8; context::SIZE];
    let mut put = |at: usize, bytes: &[u8]| state[at..at + bytes.len()].copy_from_slice(bytes);
    put(context::FLAGS, &context::FULL.to_le_bytes());
    put(context::MXCSR, &float.0[24..28]);
    for (i, segment) in [frame.cs, 0x2b, 0x2b, 0x53, 0x2b, frame.ss].into_iter().enumerate() {
        put(context::SEGMENTS + 2 * i, &(segment as u16).to_le_bytes());
    }
    put(context::EFLAGS, &(frame.flags as u32).to_le_bytes());
    let registers = [frame.rax, frame.rcx, frame.rdx, frame.rbx, frame.rsp, frame.rbp, frame.rsi,
        frame.rdi, frame.r8, frame.r9, frame.r10, frame.r11, frame.r12, frame.r13, frame.r14,
        frame.r15, rip];
    for (i, register) in registers.iter().enumerate() {
        put(context::REGISTERS + 8 * i, &register.to_le_bytes());
    }
    put(context::FLOAT, &float.0[..cpu::WIDE_AT]);
    state
}
/// Dasselbe für ein 32-Bit-Programm
pub fn describe_32(frame: &Frame, float: &FloatState, eip: u32) -> [u8; context_32::SIZE] {
    let mut state = [0u8; context_32::SIZE];
    let mut put = |at: usize, bytes: &[u8]| state[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, &context_32::FULL.to_le_bytes());
    let old: &[u8; cpu::WIDE_AT] = float.0.first_chunk().unwrap();
    put(context_32::FLOAT, &old_float(old));
    put(context_32::EXTENDED, old);
    let registers = [0x2b, 0x53, 0x2b, 0x2b, frame.rdi, frame.rsi, frame.rbx, frame.rdx, frame.rcx, frame.rax, frame.rbp,
        eip.into(), frame.cs, frame.flags, frame.rsp, frame.ss];
    for (i, &register) in registers.iter().enumerate() {
        put(context_32::REGISTERS + 4 * i, &(register as u32).to_le_bytes());
    }
    state
}

/// So groß ist der Zustand in diesem Prozess.
pub fn size(thread: &Thread) -> usize {
    if thread.process.block_32.is_some() { context_32::SIZE } else { context::SIZE }
}
/// `own`: Er fragt nach sich selbst, und das sind seine Register.
pub fn read(thread: &Thread, own: Option<&Frame>) -> Result<Vec<u8>, Status> {
    if thread.wanted_waits.load(Acquire) {
        if let Some(wanted) = &*thread.wanted.lock() {
            return Ok(wanted.clone());
        }
    }
    let mut float = Box::new(FloatState::new());
    let mut frame = Frame::EMPTY;
    if let Some(own) = own {
        float.save();
        frame = own.clone();
    } else {
        // Ein eben erst Angehaltener ist auf seinem Kern vielleicht noch unterwegs hierher. Wer frei läuft, bei dem klappt es nur zufällig.
        let until = time::now() + PATIENCE;
        while !scheduler::registers_of(thread, &mut frame, &mut float) {
            if thread.is_ending() || !thread.is_paused() || !thread.entered.load(Acquire) || time::now() > until || process::current().is_ending() {
                return Err(Status::UNSUCCESSFUL);
            }
            scheduler::sleep_until(time::now() + 50_000);
        }
    }
    Ok(if thread.process.block_32.is_some() {
        // Mitten in einem Aufruf steckt er im 64-Bit-Teil unserer `ntdll`. Davon weiß das Programm nichts.
        frame.enter_32();
        let eip = frame.rip as u32;
        describe_32(&frame, &float, eip).to_vec()
    } else {
        let rip = frame.rip;
        describe(&frame, &float, rip).to_vec()
    })
}

/// Merkt sich neue Register, bis er das nächste Mal ins Programm zurückkehrt. Immer alle auf einmal.
pub fn write(thread: &Thread, address: u64) -> Result<(), Status> {
    let mut state = vec![0u8; size(thread)];
    user::read_bytes(address, &mut state)?;
    let places = if thread.process.block_32.is_some() { [EIP, ESP] } else { [context::RIP, context::RSP] };
    if thread.process.block_32.is_none() && places.iter().any(|&at| number(&state, at) >= user::END) {
        return Err(Status::INVALID_PARAMETER);
    }
    if thread.is_ending() {
        return Err(Status::THREAD_IS_TERMINATING);
    }
    if !thread.entered.load(Acquire) {
        return Err(Status::NOT_SUPPORTED);
    }
    let old = thread.wanted.lock().replace(state);
    drop(old);
    thread.wanted_waits.store(true, Release);
    Ok(())
}

const EIP: usize = context_32::REGISTERS + 4 * 11;
const ESP: usize = context_32::REGISTERS + 4 * 14;
fn number(state: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(state[at..at + 8].try_into().unwrap())
}

/// Setzt ein, was `write` hinterlegt hat. Nur auf dem Rückweg ins Programm, mit den Registern des laufenden Threads.
pub fn apply(thread: &Thread, frame: &mut Frame) {
    if !thread.wanted_waits.swap(false, AcqRel) {
        return;
    }
    let Some(state) = thread.wanted.lock().take() else { return };
    let is_32 = state.len() == context_32::SIZE;
    let (flags, new) = if is_32 {
        let word = |index: usize| u64::from(u32::from_le_bytes(state[context_32::REGISTERS + 4 * index..][..4].try_into().unwrap()));
        (frame.rdi, frame.rsi, frame.rbx, frame.rdx) = (word(4), word(5), word(6), word(7));
        (frame.rcx, frame.rax, frame.rbp) = (word(8), word(9), word(10));
        (frame.rip, frame.rsp) = (word(11), word(14));
        frame.enter_32();
        (word(13), &state[context_32::EXTENDED..][..FLOAT_USED])
    } else {
        let word = |index: usize| number(&state, context::REGISTERS + 8 * index);
        (frame.rax, frame.rcx, frame.rdx, frame.rbx) = (word(0), word(1), word(2), word(3));
        (frame.rsp, frame.rbp, frame.rsi, frame.rdi) = (word(4), word(5), word(6), word(7));
        (frame.r8, frame.r9, frame.r10, frame.r11) = (word(8), word(9), word(10), word(11));
        (frame.r12, frame.r13, frame.r14, frame.r15) = (word(12), word(13), word(14), word(15));
        frame.rip = word(16);
        frame.leave_32();
        (number(&state, context::EFLAGS) & 0xffff_ffff, &state[context::FLOAT..][..FLOAT_USED])
    };
    frame.flags = flags & OWN_FLAGS | USUAL_FLAGS;
    // Der kurze Rückweg von `syscall` überschreibt rcx und r11, und `sysret` verträgt nicht jede Adresse.
    frame.vector = 0;
    let mut float = Box::new(FloatState::new());
    float.save();
    float.replace(new);
    float.load();
}
/// Vom alten Format gehört nur dieser Teil den Registern.
const FLOAT_USED: usize = 416;

/// Rechnet den Zustand der alten Gleitkommaeinheit von `fxsave` in das Format von `fnsave` um.
fn old_float(new: &[u8; 512]) -> [u8; 112] {
    let mut old = [0u8; 112];
    let word = |at: usize| u16::from_le_bytes([new[at], new[at + 1]]);
    let (control, status) = (word(0), word(2));
    let top = usize::from(status >> 11 & 7);
    // Statt eines Bits je Register gab es zwei: gültig, null, besonders, leer.
    let mut tags = 0;
    for place in 0..8 {
        let at = 32 + 16 * ((place + 8 - top) % 8);
        let (value, exponent) = (u64::from_le_bytes(new[at..at + 8].try_into().unwrap()), word(at + 8) & 0x7fff);
        let tag = match exponent {
            _ if new[4] >> place & 1 == 0 => 3,
            0 if value == 0 => 1,
            1..=0x7ffe if value >> 63 == 1 => 0,
            _ => 2,
        };
        tags |= tag << (2 * place);
    }
    for (i, value) in [control, status, tags].into_iter().enumerate() {
        old[4 * i..4 * i + 4].copy_from_slice(&(0xffff_0000 | u32::from(value)).to_le_bytes());
    }
    // Letzter Befehl und letzte Adresse
    old[12..16].copy_from_slice(&new[8..12]);
    old[20..24].copy_from_slice(&new[16..20]);
    for i in 0..8 {
        old[28 + 10 * i..38 + 10 * i].copy_from_slice(&new[32 + 16 * i..42 + 16 * i]);
    }
    old
}
