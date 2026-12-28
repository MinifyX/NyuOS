// SPDX-License-Identifier: GPL-2.0-or-later
//! `zeitabgleich.exe` holt für den Kernel Schlüssel bei den Zeitservern (NTS). TLS und fremde Zertifikate liest so nie der Kernel selbst.
//!
//! Der Kernel startet es in einem Container, der nur ins Internet darf. Er schickt die Uhrzeit und die Namen und liest, was dabei
//! herauskam, siehe `nts::write_report`. Die Uhr stellen kann dieses Programm nicht.
#![no_std]
#![no_main]
extern crate alloc;

#[allow(dead_code)]
#[path = "../../winhttp/src/errors.rs"]
mod errors;
#[allow(dead_code)]
#[path = "../../winhttp/src/line.rs"]
mod line;
#[allow(dead_code, unused_imports)]
#[path = "../../winhttp/src/sys.rs"]
mod sys;

use alloc::{boxed::Box, string::{String, ToString}, vec, vec::Vec};
use client::kernel32::*;
use line::{Line, Patience};
use nts::{Deal, Report};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetStdHandle(which: u32) -> u64;
}
/// Etwas kürzer, als der Kernel wartet
const TIME: i32 = 6000;

struct Job {
    at: u8,
    host: String,
    now: u64,
}

fn ask(host: &str, now: u64) -> Option<Report> {
    let patience = Patience::new(0, TIME);
    let mut line = Line::open(host, nts::PORT, 0, TIME / 2, &|_| {}).ok()?;
    let setup = tls::Setup { random: sys::random, roots: sys::roots(), now, versions: tls::V13..=tls::V13, forgive: Vec::new(), protocols: vec![nts::PROTOCOL.to_vec()] };
    if let Err((_, _, complaints)) = line.secure(host, setup, patience) {
        let is_time = |fault: &zert::Fault| matches!(fault, zert::Fault::Expired | zert::Fault::Early);
        return (!complaints.is_empty() && complaints.iter().all(is_time)).then_some(Report::Time);
    }
    let keys = {
        let tls = line.tls().filter(|tls| tls.protocol() == Some(nts::PROTOCOL))?;
        let [there, back] = nts::CONTEXTS.map(|context| tls.export(nts::LABEL, &context, 32));
        [there?, back?]
    };
    line.send(&nts::REQUEST, patience).ok()?;
    loop {
        if let Some(answer) = nts::read_answer(&line.input) {
            return answer.map(|deal| Report::Deal(Deal { keys, ..deal }));
        }
        if !line.fill(patience).ok()? {
            return None;
        }
    }
}
unsafe extern "system" fn work(job: *mut Job) -> u32 {
    let job = Box::from_raw(job);
    if let Some(report) = ask(&job.host, job.now) {
        let bytes = nts::write_report(job.at, &report);
        let mut count = 0;
        // In einem Stück, sonst gerieten die Ergebnisse durcheinander.
        WriteFile(GetStdHandle(-11i32 as u32), bytes.as_ptr(), bytes.len() as u32, &mut count, 0);
    }
    0
}
/// Alles, was der Kernel schickt
unsafe fn input() -> String {
    let (mut text, mut part, mut count) = (Vec::new(), [0; 512], 0);
    while ReadFile(GetStdHandle(-10i32 as u32), part.as_mut_ptr(), part.len() as u32, &mut count, 0) != 0 && count != 0 {
        text.extend_from_slice(&part[..count as usize]);
    }
    String::from_utf8(text).unwrap_or_default()
}

#[no_mangle]
unsafe extern "C" fn start() -> ! {
    let text = input();
    let Some((now, names)) = text.split_once(' ').and_then(|(now, names)| Some((now.parse().ok()?, names))) else { ExitProcess(1) };
    let mut threads = Vec::new();
    for (at, host) in names.split(' ').enumerate().take(4) {
        let job = Box::into_raw(Box::new(Job { at: at as u8, host: host.to_string(), now }));
        let thread = sys::CreateThread(0, 0, work as *const () as u64, job as u64, 0, &mut 0);
        if thread == 0 {
            drop(Box::from_raw(job));
        } else {
            threads.push(thread as nt::Word);
        }
    }
    if !threads.is_empty() {
        sys::WaitForMultipleObjects(threads.len() as u32, threads.as_ptr(), 1, 2 * TIME as u32);
    }
    ExitProcess(0)
}
