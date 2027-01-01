// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Programme, die für den Kernel etwas aus dem Netz holen oder lesen, was er nicht selbst lesen soll
use crate::{fat, firewall, object::Object, pipe, process::{self, Launch, Process}, scheduler::FOREVER, security::Token, time};
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use nt::{access::*, system::SYSTEM_PROCESS, Status};

/// Lässt das Programm höchstens so lange laufen und liefert, was es schreibt. `input` darf nicht größer sein als `room`. `online`: Es darf ins Netz.
pub fn run(name: &str, input: &[u8], token: Token, patience: u64, room: u32, online: bool) -> Result<Vec<u8>, Status> {
    // Was von selbst ins Netz geht, störte sonst die Messungen.
    #[cfg(feature = "selftest")]
    if online {
        crate::selftest::MEASURED.wait(FOREVER);
    }
    let place = String::from(r"C:\Windows\System32\") + name + ".exe";
    let path: Vec<u16> = place.encode_utf16().collect();
    let file = fat::open(&path)?;
    let ([from, order], [result, into]) = (pipe::pair(room, SYSTEM_PROCESS)?, pipe::pair(room, SYSTEM_PROCESS)?);
    let ends = [Some((Object::Pipe(Arc::new(from)), FILE_READ_DATA)), Some((Object::Pipe(Arc::new(into)), FILE_WRITE_DATA)), None];
    let process = Process::launch(Launch { name, path: &place, file: &file, arguments: "", directory: r"C:\Windows\System32", token: Arc::new(token), tab: None,
        session: process::new_session(), ends, chosen: false, starter: None })?;
    // Die Leitung fasst weniger als `room`. Wer erst nach dem Ende läse, wartete auf ein Programm, das auf uns wartet.
    result.set_mode([0, 1])?;
    let (mut all, mut part) = (Vec::new(), vec![0; 4096]);
    let mut take = || loop {
        match result.read(&mut part) {
            Ok((count, _)) => all.extend_from_slice(&part[..count]),
            Err(Status::PIPE_EMPTY | Status::PIPE_BROKEN) => return Ok(()),
            Err(status) => return Err(status),
        }
        if all.len() > room as usize {
            return Err(Status::INVALID_BUFFER_SIZE);
        }
    };
    let work = || {
        // Es wartet auf seinen Auftrag, bis dahin steht die Erlaubnis fest.
        if online {
            firewall::trust(&process)?;
        }
        let mut rest = input;
        order.write(rest.len(), None, |piece| {
            let now;
            (now, rest) = rest.split_at(piece.len());
            piece.copy_from_slice(now);
            Ok(())
        })?;
        drop(order);
        let deadline = time::now() + patience;
        loop {
            let next = deadline.min(time::now() + 10 * time::MILLISECOND);
            // Kommt es früher zurück, wird der Aufrufer gerade beendet.
            if process.finished.wait_program(next) || time::now() < next || next == deadline {
                return Ok(());
            }
            take()?;
        }
    };
    let done = work();
    process.terminate(Status::CANCELLED);
    process.finished.wait(FOREVER);
    done?;
    // Hat jemand eingegriffen, ist es vielleicht nicht, was der Server geschickt hat.
    if !process.touched.lock().is_empty() {
        return Err(Status::ACCESS_DENIED);
    }
    take()?;
    Ok(all)
}
