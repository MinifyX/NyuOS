// SPDX-License-Identifier: GPL-2.0-or-later
//! `ssh`: ein Befehl oder eine Sitzung auf dem Server
use crate::{complain, console::{self, Output}, fail, login, net::Session, options::{switches, Options, Target}, sys, Fail, FAILED};
use alloc::{format, string::String, vec::Vec};
use ssh::Event;

const USAGE: &str = "ssh [-p PORT] [-l NAME] [-i SCHLÜSSELDATEI] [-o NAME=WERT] [-t] [-T] [-n] [-q] [-v] [NAME@]SERVER [BEFEHL]\r\n\
    In einer Sitzung beendet ~. am Anfang einer Zeile die Verbindung.";
const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";

pub fn main(words: &[String]) -> Result<i32, Fail> {
    let mut options = Options::DEFAULT;
    // `terminal`: immer, nie oder von selbst
    let (mut terminal, mut no_input) = (None, false);
    let mut read = |words: &[String], options: &mut Options| switches(words, WITH_VALUE, |c, value| {
        match c {
            'p' => options.set_port(value)?,
            'l' => drop(options.user.get_or_insert(value.into())),
            't' => terminal = Some(true),
            'T' => terminal = Some(false),
            'n' => no_input = true,
            'V' => return fail("ssh von NyuOS, Protokoll 2.0"),
            'L' | 'R' | 'D' | 'W' | 'w' => return fail(format!("Weiterleitungen (-{c}) gehen noch nicht.")),
            'A' | 'X' | 'Y' => return fail(format!("Den Server auf diesen Computer zugreifen zu lassen (-{c}) geht nicht.")),
            'a' | 'x' | 'k' => {} // Das ist ohnehin aus.
            _ if options.switch(c, value)? => {}
            _ => return fail(format!("-{c} gibt es hier nicht.\r\n{USAGE}")),
        }
        Ok(())
    });
    let mut at = read(words, &mut options)?;
    let Some(place) = words.get(at) else { return fail(USAGE) };
    let target = match place.strip_prefix("ssh://") {
        Some(rest) => Target::read(rest.trim_end_matches('/'), true)?,
        None => Target::read(place, false)?,
    };
    at += 1;
    at += read(&words[at..], &mut options)?;
    let command = words[at..].join(" ");
    let keyboard = sys::is_console(sys::standard(0));
    let terminal = terminal.unwrap_or(command.is_empty()) && keyboard;
    let mut session = login::enter(&target, &options)?;
    let code = run(&mut session, &command, terminal, no_input);
    console::restore();
    if terminal && !options.quiet && code.is_ok() {
        complain(&format!("Verbindung zu {} beendet.", target.host));
    }
    session.close();
    code
}

/// `~` am Anfang einer Zeile spricht mit uns und nicht mit dem Server.
#[derive(Default)]
struct Escape {
    inside: bool,
    waiting: bool,
}
enum Said {
    Nothing,
    Bye,
    Help,
}
impl Escape {
    fn filter(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Said {
        let mut said = Said::Nothing;
        for &byte in bytes {
            if core::mem::take(&mut self.waiting) {
                match byte {
                    b'.' => return Said::Bye,
                    b'?' => {
                        said = Said::Help;
                        self.inside = false;
                        continue;
                    }
                    b'~' => {}
                    _ => out.push(b'~'),
                }
            } else if byte == b'~' && !self.inside {
                self.waiting = true;
                continue;
            }
            out.push(byte);
            self.inside = !matches!(byte, b'\r' | b'\n');
        }
        said
    }
}

fn run(session: &mut Session, command: &str, terminal: bool, no_input: bool) -> Result<i32, Fail> {
    session.client.open();
    let mut size = console::size().unwrap_or((80, 24));
    // Auf diese Fragen antwortet der Server der Reihe nach.
    let mut asked = Vec::new();
    let mut raw = false;
    let (mut out, mut errors) = (Output::new(1), Output::new(2));
    let (mut input, mut pending, mut input_over, mut escape) = (None, Vec::new(), false, Escape::default());
    let mut code = FAILED;
    loop {
        while let Some(event) = session.client.next()? {
            match event {
                Event::Opened => {
                    if terminal {
                        session.client.pty("xterm-256color", size);
                        asked.push("pty");
                    }
                    if command.is_empty() { session.client.shell() } else { session.client.command(command) }
                    asked.push("");
                }
                Event::NotOpened(why) => return fail(format!("Der Server nimmt keine Sitzung an. {why}")),
                Event::Answer(good) => match (asked.is_empty(), good) {
                    (true, _) => {}
                    (false, good) => match (asked.remove(0), good) {
                        ("pty", true) => {
                            raw = true;
                            if !console::raw() {
                                complain("Diese Konsole versteht keine Steuerfolgen, manches sieht deshalb falsch aus.");
                            }
                        }
                        ("pty", false) => complain("Der Server gibt kein Terminal her."),
                        (_, true) if no_input => session.client.write_end(),
                        (_, true) => input = Some(console::listen()),
                        (_, false) => return fail("Der Server führt das nicht aus."),
                    },
                },
                Event::Output(bytes) => {
                    if !out.write(&bytes) {
                        // Niemand liest mehr mit, etwa hinter `| more`.
                        return Ok(FAILED);
                    }
                    session.client.taken(bytes.len());
                }
                Event::Errors(bytes) => {
                    errors.write(&bytes);
                    session.client.taken(bytes.len());
                }
                Event::ExitCode(value) => code = value as i32,
                Event::Killed(signal) => complain(&format!("Das Programm auf dem Server wurde beendet (Signal {signal}).")),
                Event::Closed => return Ok(code),
                _ => {}
            }
        }
        // Eingabe, soweit der Server gerade welche nimmt
        if input.is_some() && !input_over {
            let room = session.client.room();
            if pending.is_empty() && room > 0 {
                let (bytes, over) = console::take(room);
                match if raw { escape.filter(&bytes, &mut pending) } else {
                    pending = bytes;
                    Said::Nothing
                } {
                    Said::Bye => return Ok(FAILED),
                    Said::Help => drop(out.write("\r\n~.  Verbindung beenden\r\n~~  eine Tilde senden\r\n".as_bytes())),
                    Said::Nothing => {}
                }
                if over {
                    input_over = true;
                }
            }
            let sent = session.client.write(&pending);
            pending.drain(..sent);
            if input_over {
                // Vom Rest passt immer alles hinein, es waren höchstens `room` Bytes.
                session.client.write_end();
            }
        }
        if raw {
            if let Some(new) = console::size().filter(|new| *new != size) {
                size = new;
                session.client.resize(size);
            }
        }
        let waiting = input.filter(|_| !input_over && pending.is_empty() && session.client.room() > 0);
        session.step(waiting, raw.then_some(250))?;
    }
}
