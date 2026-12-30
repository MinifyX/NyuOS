// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Programme, die im Container etwas aus dem Netz holen und lesen, was der Kernel nicht selbst lesen soll
use crate::{fat, firewall, object::Object, pipe, process::{self, Launch, Process}, scheduler::FOREVER, security::Token, time::{self, SECOND}};
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use nt::{access::*, system::SYSTEM_PROCESS, Status};

/// Lässt das Programm höchstens so lange laufen und liefert, was es schreibt. `input` darf nicht größer sein als `room`.
pub fn run(name: &str, input: &[u8], token: Token, patience: u64, room: u32) -> Result<Vec<u8>, Status> {
    #[cfg(feature = "selftest")]
    crate::selftest::MEASURED.wait(FOREVER);
    let place = String::from(r"C:\Windows\System32\") + name + ".exe";
    let path: Vec<u16> = place.encode_utf16().collect();
    let file = fat::open(&path)?;
    let ([from, order], [result, into]) = (pipe::pair(room, SYSTEM_PROCESS)?, pipe::pair(room, SYSTEM_PROCESS)?);
    let ends = [Some((Object::Pipe(Arc::new(from)), FILE_READ_DATA)), Some((Object::Pipe(Arc::new(into)), FILE_WRITE_DATA)), None];
    let process = Process::launch(Launch { name, path: &place, file: &file, arguments: "", directory: r"C:\Windows\System32", token: Arc::new(token), tab: None,
        session: process::new_session(), ends, chosen: false })?;
    let work = || {
        // Es wartet auf seinen Auftrag, bis dahin steht die Erlaubnis fest.
        firewall::trust(&process)?;
        let mut rest = input;
        order.write(rest.len(), None, |piece| {
            let now;
            (now, rest) = rest.split_at(piece.len());
            piece.copy_from_slice(now);
            Ok(())
        })?;
        drop(order);
        // In die Leitung passt weniger, als manche schicken. Also schon lesen, während es läuft.
        let (end, mut all) = (time::now() + patience, Vec::new());
        while !process.finished.wait_program(end.min(time::now() + SECOND / 50)) && time::now() < end && all.len() <= room as usize {
            drain(&result, &mut all, room, true)?;
        }
        Ok(all)
    };
    let done = work();
    process.terminate(Status::CANCELLED);
    process.finished.wait(FOREVER);
    let mut all = done?;
    // Hat jemand eingegriffen, ist es vielleicht nicht, was der Server geschickt hat.
    if !process.touched.lock().is_empty() {
        return Err(Status::ACCESS_DENIED);
    }
    drain(&result, &mut all, room, false)?;
    if all.len() > room as usize { Err(Status::INVALID_BUFFER_SIZE) } else { Ok(all) }
}
/// Liest, bis das Programm nichts mehr schreiben kann oder es zu viel wird. Mit `hasty` nur, was schon da ist.
fn drain(result: &pipe::End, all: &mut Vec<u8>, room: u32, hasty: bool) -> Result<(), Status> {
    result.set_mode([0, hasty.into()])?;
    let mut part = vec![0; 4096];
    while all.len() <= room as usize {
        match result.read(&mut part) {
            Ok((count, _)) => all.extend_from_slice(&part[..count]),
            Err(Status::PIPE_BROKEN | Status::PIPE_EMPTY) => break,
            Err(status) => return Err(status),
        }
    }
    Ok(())
}
