// SPDX-License-Identifier: GPL-2.0-or-later
//! `widerruf.exe` fragt für den Kernel, ob Aussteller ihre Zertifikate zurückgezogen haben. Fremde Listen und Auskünfte liest so nie der Kernel selbst.
//!
//! Der Kernel startet es in einem Container, der nur ins Internet darf. Er schickt die Uhrzeit, wie viele Millisekunden Zeit ist, und einen Weg von Zertifikaten und liest für jedes außer dem
//! letzten eine Antwort, siehe `zert::revoked`. Gefragt wird nur, wenn der Weg bei einem Stammzertifikat endet: Sonst könnte ein Programm mit
//! selbst gemachten Zertifikaten Adressen seiner Wahl aufrufen lassen und so an der Firewall vorbei etwas verraten.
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

use alloc::{boxed::Box, format, vec::Vec};
use client::kernel32::*;
use line::{Line, Patience};
use zert::{revoked::{by_answer, by_list, place, question, read_order, Answer, State}, Certificate, Roots};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetStdHandle(which: u32) -> u64;
}
/// Die größten Listen haben ein paar Megabyte.
const LARGEST: usize = 12 << 20;
const MOST_ANSWER: usize = 1 << 16;

fn left(patience: Patience) -> i32 {
    patience.until.map_or(0, |until| until.saturating_sub(sys::ticks())) as i32
}
/// Holt etwas mit HTTP. Umleitungen folgen wir nicht, das braucht hier niemand.
fn fetch(url: &str, body: Option<&[u8]>, most: usize, patience: Patience) -> Option<Vec<u8>> {
    let (host, port, path) = place(url)?;
    let mut line = Line::open(&host, port, 0, (left(patience) / 2).max(1), &|_| {}).ok()?;
    let name = if port == 80 { host } else { format!("{host}:{port}") };
    // Mit 1.0 kommt die Antwort in einem Stück.
    let more = body.map_or_else(alloc::string::String::new, |body| format!("Content-Type: application/ocsp-request\r\nContent-Length: {}\r\n", body.len()));
    let method = if body.is_some() { "POST" } else { "GET" };
    line.send(&[format!("{method} {path} HTTP/1.0\r\nHost: {name}\r\nConnection: close\r\n{more}\r\n").as_bytes(), body.unwrap_or_default()].concat(), patience).ok()?;
    let (start, length) = loop {
        if let Some(end) = line.input.windows(4).position(|four| four == b"\r\n\r\n") {
            let (head, _) = http::head::Head::read(&line.input[..end + 4]).ok()??;
            if head.code != 200 || head.headers.get("Transfer-Encoding").is_some() || head.headers.get("Content-Encoding").is_some() {
                return None;
            }
            let length = head.headers.get("Content-Length").map(|value| value.trim().parse::<usize>());
            break (end + 4, length.transpose().ok()?);
        }
        if line.input.len() > 1 << 16 || !line.fill(patience).ok()? {
            return None;
        }
    };
    if length.is_some_and(|length| length > most) {
        return None;
    }
    while length.is_none_or(|length| line.input.len() < start + length) {
        if line.input.len() > start + most {
            return None;
        }
        if !line.fill(patience).ok()? {
            break;
        }
    }
    let all = line.input.get(start..length.map_or(line.input.len(), |length| start + length))?;
    (all.len() <= most).then(|| all.to_vec())
}
fn ask(own: &Certificate, issuer: &Certificate, now: u64, patience: Patience) -> Answer {
    let lists = own.lists().into_iter().filter_map(|url| by_list(&fetch(url, None, LARGEST, patience)?, own, issuer, now));
    // Gefragt wird nur ohne Liste: Aus der Frage erfährt der Aussteller, wohin jemand geht.
    let answers = own.responders().into_iter().filter(|_| own.lists().is_empty())
        .filter_map(|url| by_answer(&fetch(url, Some(&question(own, issuer)?), MOST_ANSWER, patience)?, own, issuer, now));
    let state = if own.is_listed() { State::Offline } else { State::Unnamed };
    lists.chain(answers).next().unwrap_or(Answer { state, until: 0 })
}

struct Job {
    own: Vec<u8>,
    issuer: Vec<u8>,
    now: u64,
    patience: Patience,
    answer: Option<Answer>,
}
unsafe extern "system" fn work(job: *mut Job) -> u32 {
    let job = &mut *job;
    if let (Ok(own), Ok(issuer)) = (Certificate::read(&job.own), Certificate::read(&job.issuer)) {
        job.answer = Some(ask(&own, &issuer, job.now, job.patience));
    }
    0
}
/// Führt der Weg Schritt für Schritt zu einem Stammzertifikat, dem NyuOS vertraut?
fn is_trusted(path: &[&[u8]]) -> bool {
    let all: Vec<_> = path.iter().filter_map(|raw| Certificate::read(raw).ok()).collect();
    let programs = Roots::new(Vec::new()).with_programs(&secure::program_roots());
    let is_root = path.last().is_some_and(|root| sys::roots().has(root) || programs.has(root));
    is_root && all.len() == path.len() && all.windows(2).all(|two| two[0].issuer() == two[1].subject() && two[0].is_signed_by(&two[1]))
}
/// Alles, was der Kernel schickt
unsafe fn input() -> Vec<u8> {
    let (mut bytes, mut part, mut count) = (Vec::new(), [0; 4096], 0);
    while ReadFile(GetStdHandle(-10i32 as u32), part.as_mut_ptr(), part.len() as u32, &mut count, 0) != 0 && count != 0 {
        bytes.extend_from_slice(&part[..count as usize]);
    }
    bytes
}

#[no_mangle]
unsafe extern "C" fn start() -> ! {
    let bytes = input();
    let order = bytes.split_first_chunk().and_then(|(now, rest)| {
        let (time, rest) = rest.split_first_chunk()?;
        Some((u64::from_le_bytes(*now), u32::from_le_bytes(*time), read_order(rest)?))
    });
    let Some((now, time, path)) = order else { ExitProcess(1) };
    if !is_trusted(&path) {
        ExitProcess(2);
    }
    let patience = Patience::new(0, time.clamp(1, 60_000) as i32);
    let jobs: Vec<*mut Job> = path.windows(2).map(|two| Box::into_raw(Box::new(Job { own: two[0].to_vec(), issuer: two[1].to_vec(), now, patience, answer: None }))).collect();
    // Alle zugleich, sonst bliebe nach einem toten Server keine Zeit mehr für die anderen.
    let threads: Vec<_> = jobs.iter().map(|&job| sys::CreateThread(0, 0, work as *const () as u64, job as u64, 0, &mut 0)).collect();
    let mut out = Vec::new();
    for (&job, &thread) in jobs.iter().zip(&threads) {
        // Namen suchen kennt keine Zeitgrenze. Wer nicht fertig wird, zählt als nicht erreicht, und sein Platz bleibt bis zum Ende stehen.
        let left = left(patience) + 300;
        let is_done = thread != 0 && sys::WaitForMultipleObjects(1, &(thread as nt::Word), 1, left as u32) == 0;
        let answer = if is_done { (*job).answer } else { None };
        out.extend(answer.unwrap_or(Answer { state: State::Offline, until: 0 }).write());
    }
    // In einem Stück, damit nie eine halbe Antwort dasteht.
    WriteFile(GetStdHandle(-11i32 as u32), out.as_ptr(), out.len() as u32, &mut 0, 0);
    ExitProcess(0)
}
