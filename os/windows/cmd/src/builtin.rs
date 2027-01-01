// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingebaute Befehle, außer denen für Dateien
use crate::{math::{Math, Problem}, parse::is_gap, nyu::is_address, shell::{locate, split_name, words, Batch, Scope, Shell}, sys::{self, Typed}, text::{self, bare}};
use alloc::{format, string::{String, ToString}, vec::Vec};

pub const VERSION: &str = "NyuOS [Version 10.0.19045]";
pub const ABOUT: &str = "Führt Befehle und Skripte aus.\r\n\r\ncmd [/c | /k] [/s] [/q] [/d] [/u | /a] [/v:on | /v:off] [BEFEHL]\r\n\r\n\
    /c  führt den Befehl aus und endet\r\n/k  führt den Befehl aus und wartet auf weitere\r\n\
    /s  entfernt immer das erste und das letzte Anführungszeichen\r\n/q  zeigt Befehle aus Skripten nicht an\r\n\
    /u  schreibt in Dateien und Leitungen UTF-16\r\n/v  setzt ein, was zwischen Ausrufezeichen steht\r\n";
pub const NAMES: [&str; 48] = ["assoc", "break", "call", "cd", "chcp", "chdir", "cls", "color", "copy", "date", "del", "dir", "echo", "endlocal", "erase", "exit",
    "ftype", "goto", "keys", "md", "mkdir", "mklink", "move", "path", "pause", "popd", "prompt", "pushd", "rd", "rem", "ren", "rename", "rmdir", "set",
    "setlocal", "shift", "start", "time", "title", "type", "ver", "verify", "vol", "else", "in", "do", "if", "for"];
/// Setzen `errorlevel` auf 0, wenn sie gelingen
const CLEAN: [&str; 13] = ["cd", "chdir", "color", "copy", "date", "dir", "md", "mkdir", "move", "pushd", "ver", "verify", "vol"];
/// Diese nur in Skripten mit der Endung `.cmd`
const CLEAN_CMD: [&str; 5] = ["assoc", "ftype", "path", "prompt", "set"];

/// Eingebauter Befehl am Anfang dieser Zeile und alles dahinter
fn split(line: &str) -> Option<(&'static str, &str)> {
    let length = line.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(line.len());
    let (name, rest) = line.split_at(length);
    let name = NAMES.iter().find(|other| other.eq_ignore_ascii_case(name))?;
    let next = rest.chars().next();
    if !next.is_none_or(|c| is_gap(c) || ".:\\/([]+\"".contains(c)) {
        return None;
    }
    // `date.exe` und `echo.bat` meinen das Programm, wenn es das gibt.
    if next == Some('.') && rest.len() > 1 && !rest.starts_with("..") && locate(bare(split_name(line).0)).is_some() {
        return None;
    }
    Some((name, rest))
}
pub fn is_builtin(line: &str) -> bool {
    split(line.trim_start_matches(is_gap)).is_some()
}
/// Öffnet eine Datei mit dem Programm, das für sie eingestellt ist.
pub fn open_with(path: &str, rest: &str) -> Result<u64, u32> {
    sys::start(None, &format!("\"C:\\Windows\\System32\\oeffnen.exe\" \"{path}\"{rest}"), None, 0, None)
}

/// Wo ein Programm laut Registry liegt, zum Beispiel `msedge`
fn app_path(name: &str) -> Option<String> {
    if name.contains(['\\', '/', ':']) {
        return None;
    }
    let file = if name.contains('.') { name.into() } else { format!("{name}.exe") };
    unsafe { assoc::app_path(&file) }.map(|path| String::from_utf16_lossy(&path))
}

/// Schalter (klein, mit `/`) und alles andere
pub fn arguments(rest: &str) -> (Vec<String>, Vec<String>) {
    let (mut switches, mut names) = (Vec::new(), Vec::new());
    for word in words(rest) {
        let (mut current, mut quoted) = (String::new(), false);
        let mut add = |word: String| match word.strip_prefix('/') {
            Some(_) => switches.push(word.to_ascii_lowercase()),
            None if !word.is_empty() => names.push(word),
            None => {}
        };
        for c in word.chars() {
            quoted ^= c == '"';
            if c == '/' && !quoted {
                add(core::mem::take(&mut current));
            }
            current.push(c);
        }
        add(current);
    }
    (switches, names)
}

impl Shell {
    /// Falsch: Das ist kein eingebauter Befehl.
    pub fn builtin(&mut self, line: &str) -> bool {
        if let [letter, b':'] = *line.trim_matches(is_gap).as_bytes() {
            if letter.is_ascii_alphabetic() {
                self.result = self.change_drive(letter.to_ascii_uppercase().into());
                self.level = self.result;
                return true;
            }
        }
        let Some((name, rest)) = split(line) else { return false };
        let trimmed = rest.trim_start_matches(is_gap).trim_end();
        let script = self.in_script();
        if trimmed == "/?" && name != "echo" {
            self.say(&format!("{name} ist in die Eingabezeile eingebaut. Eine ausführliche Hilfe gibt es noch nicht.\r\n"));
            (self.level, self.result) = (1, 1);
            return true;
        }
        let result = match name {
            "echo" => self.echo(rest),
            "rem" | "break" | "keys" | "verify" => 0,
            "cd" | "chdir" => self.change_folder(rest),
            "set" => self.set(rest),
            "call" => return self.call(rest.trim_start_matches(is_gap)),
            "goto" => self.go(trimmed),
            "exit" => return self.exit(trimmed),
            "setlocal" => self.keep(trimmed),
            "endlocal" => {
                self.end_scope();
                0
            }
            "shift" => self.shift(trimmed),
            "pause" => self.pause(),
            "cls" => {
                self.say("\u{c}");
                0
            }
            "chcp" => self.code_page(trimmed),
            "ver" => {
                self.say(&format!("\r\n{VERSION}\r\n"));
                0
            }
            "title" => {
                self.title = Some(trimmed.into());
                sys::title(trimmed);
                0
            }
            "prompt" => {
                sys::set_env("PROMPT", Some(if trimmed.is_empty() { "$P$G" } else { trimmed }));
                0
            }
            "path" => self.path(trimmed),
            "date" | "time" => self.clock(name, trimmed),
            "start" => return self.start(rest),
            "vol" => self.volume(trimmed),
            "color" => self.complain("Farben kann die Konsole noch nicht."),
            "assoc" | "ftype" => self.complain("Welches Programm welche Datei öffnet, steht in den Einstellungen."),
            "mklink" => self.complain("Verknüpfungen kann dieses Laufwerk nicht."),
            "else" | "in" | "do" | "if" | "for" => {
                self.complain(&format!("\"{name}\" kann hier nicht stehen."));
                self.level = 255;
                255
            }
            _ => self.file_command(name, rest),
        };
        self.result = result;
        let cmd = || self.batches.last().is_some_and(|batch| batch.path.to_ascii_lowercase().ends_with(".cmd"));
        if result != 0 && !matches!(name, "rd" | "rmdir") {
            self.level = result;
        } else if result == 0 && (CLEAN.contains(&name) || CLEAN_CMD.contains(&name) && script && cmd()) {
            self.level = 0;
        }
        true
    }

    fn echo(&mut self, rest: &str) -> i32 {
        let mut text = rest.chars();
        let first = text.next();
        let text = text.as_str();
        match (&text.trim_matches(is_gap).to_ascii_lowercase()[..], first) {
            ("", None) => self.echo_state(),
            ("", Some(c)) if is_gap(c) => self.echo_state(),
            ("on", Some(c)) if is_gap(c) => self.echo = true,
            ("off", Some(c)) if is_gap(c) => self.echo = false,
            _ => self.say(&format!("{text}\r\n")),
        }
        0
    }
    fn echo_state(&self) {
        self.say(if self.echo { "Befehle werden angezeigt (echo on).\r\n" } else { "Befehle werden nicht angezeigt (echo off).\r\n" });
    }

    fn list(&self, start: &str) -> bool {
        let mut all: Vec<_> = sys::all_env().into_iter().filter(|(name, _)| !name.starts_with('=')
            && name.get(..start.len()).is_some_and(|head| head.eq_ignore_ascii_case(start))).collect();
        all.sort_by_key(|(name, _)| name.to_uppercase());
        all.iter().for_each(|(name, value)| self.say(&format!("{name}={value}\r\n")));
        !all.is_empty()
    }
    fn set(&mut self, rest: &str) -> i32 {
        let rest = rest.trim_start_matches(is_gap);
        let low = rest.get(..2).map(str::to_ascii_lowercase);
        match low.as_deref() {
            Some("/a") => return self.calculate(&rest[2..]),
            Some("/p") => return self.ask(rest[2..].trim_start_matches(is_gap)),
            _ => {}
        }
        // Mit Anführungszeichen vorn gilt alles bis zum letzten.
        let rest = match rest.strip_prefix('"') {
            Some(inner) => inner.rfind('"').map_or(inner, |end| &inner[..end]),
            None => rest,
        };
        if rest.is_empty() {
            self.list("");
            return 0;
        }
        match rest.char_indices().skip(1).find(|(_, c)| *c == '=') {
            Some((cut, _)) => {
                let value = &rest[cut + 1..];
                // Löschen, was es nicht gibt, zählt als Fehler.
                let fine = sys::set_env(&rest[..cut], Some(value).filter(|value| !value.is_empty()));
                i32::from(!fine)
            }
            None if rest.starts_with('=') => self.complain("Vor dem \"=\" fehlt ein Name."),
            None => {
                let name = rest.trim_end();
                if self.list(name) { 0 } else { self.complain(&format!("Eine Variable \"{name}\" gibt es nicht.")) }
            }
        }
    }
    fn calculate(&mut self, line: &str) -> i32 {
        let mut set = |name: &str, value: i32| {
            sys::set_env(name, Some(&value.to_string()));
        };
        match Math::run(line, &|name| sys::env(name), &mut set) {
            Ok(value) => {
                if !self.in_script() {
                    self.say(&value.to_string());
                }
                0
            }
            Err(problem) => {
                let (text, code) = match problem {
                    Problem::Syntax => ("In der Rechnung fehlt etwas.", 1_073_750_988),
                    Problem::Operand => ("In der Rechnung fehlt eine Zahl.", 1_073_750_989),
                    Problem::ByZero => ("Durch 0 lässt sich nicht teilen.", 1_073_750_993),
                    Problem::Number => ("Das ist keine Zahl. Erlaubt sind 17, 0x11 und 021.", 1_073_750_991),
                    Problem::TooLarge => ("Diese Zahl ist zu groß.", 1_073_750_992),
                };
                self.complain(text);
                code
            }
        }
    }
    fn ask(&mut self, rest: &str) -> i32 {
        let rest = match rest.strip_prefix('"') {
            Some(inner) => inner.rfind('"').map_or(inner, |end| &inner[..end]),
            None => rest,
        };
        let Some((name, prompt)) = rest.split_once('=') else { return self.complain("So geht es: set /p NAME=Frage") };
        self.say(bare(prompt.trim_start_matches(is_gap)).trim_start());
        match sys::read_line() {
            Typed::Line(line) if !line.is_empty() => i32::from(!sys::set_env(name, Some(&line))),
            _ => 1,
        }
    }

    /// Zeile hinter diesem Sprungziel, erst weiter unten gesucht, dann von vorn
    fn label(&self, name: &str) -> Option<usize> {
        let batch = self.batches.last()?;
        let matches = |line: &String| line.trim_start_matches(is_gap).strip_prefix(':').is_some_and(|rest| {
            let rest = rest.trim_start_matches(is_gap);
            let end = rest.find(|c: char| is_gap(c) || matches!(c, ':' | '+' | '&' | '|' | '<' | '>')).unwrap_or(rest.len());
            rest[..end].eq_ignore_ascii_case(name)
        });
        let at = batch.at.min(batch.lines.len());
        batch.lines[at..].iter().position(matches).map(|found| at + found + 1).or_else(|| batch.lines[..at].iter().position(matches).map(|found| found + 1))
    }
    fn go(&mut self, rest: &str) -> i32 {
        if !self.in_script() {
            return 0;
        }
        let name = rest.strip_prefix(':').unwrap_or(rest).trim_start_matches(is_gap);
        let name = &name[..name.find(|c: char| is_gap(c) || matches!(c, ':' | '+')).unwrap_or(name.len())];
        let end = rest.len() >= 4 && rest[..4].eq_ignore_ascii_case(":eof");
        let target = if end { self.batches.last().map(|batch| batch.lines.len()) } else { self.label(name) };
        self.stop = true;
        let found = target.is_some();
        if let Some(batch) = self.batches.last_mut() {
            batch.at = target.unwrap_or(batch.lines.len());
        }
        if found { 0 } else { self.complain(&format!("Das Sprungziel \"{name}\" gibt es in diesem Skript nicht.")) }
    }
    fn call(&mut self, line: &str) -> bool {
        // Hier wird noch einmal eingesetzt: `call echo %%NAME%%`
        let line = text::percent(line, self);
        if line.trim().is_empty() {
            return true;
        }
        if !line.starts_with(':') {
            if !is_builtin(&line) {
                self.external(&line, true);
            } else {
                self.builtin(&line);
            }
            return true;
        }
        if !self.in_script() {
            (self.level, self.result) = (1, self.complain("Sprungziele gibt es nur in Skripten."));
            return true;
        }
        let (name, rest) = line.split_at(line.find(is_gap).unwrap_or(line.len()));
        let end = name.eq_ignore_ascii_case(":eof");
        let target = if end { return true } else { self.label(&name[1..]) };
        match (target, self.batches.last()) {
            (Some(at), Some(batch)) => {
                let part = Batch { path: batch.path.clone(), words: Vec::new(), rest: String::new(), lines: batch.lines.clone(), at, scopes: Vec::new() };
                self.enter(part, name, rest);
            }
            _ => (self.level, self.result) = (1, self.complain(&format!("Das Sprungziel \"{}\" gibt es in diesem Skript nicht.", &name[1..]))),
        }
        true
    }
    fn exit(&mut self, rest: &str) -> bool {
        let part = rest.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("/b"));
        let rest = if part { rest[2..].trim() } else { rest };
        if !rest.is_empty() {
            let end = rest.char_indices().find(|&(at, c)| !(c.is_ascii_alphanumeric() || at == 0 && c == '-')).map_or(rest.len(), |(at, _)| at);
            self.level = crate::math::number(&rest[..end]).unwrap_or(0);
        }
        // Ohne Zahl bleibt der letzte Fehler stehen, als Ergebnis gilt das Ende trotzdem als gelungen.
        self.result = if part && rest.is_empty() { 0 } else { self.level };
        self.stop = true;
        match self.batches.last_mut().filter(|_| part) {
            Some(batch) => batch.at = batch.lines.len(),
            None => self.leave = Some(self.level),
        }
        true
    }
    fn keep(&mut self, rest: &str) -> i32 {
        let scope = Scope { names: sys::all_env(), folder: sys::folder(), delayed: self.delayed };
        let Some(batch) = self.batches.last_mut() else { return 0 };
        batch.scopes.push(scope);
        for word in words(rest) {
            match &word.to_ascii_lowercase()[..] {
                "enabledelayedexpansion" => self.delayed = true,
                "disabledelayedexpansion" => self.delayed = false,
                "enableextensions" | "disableextensions" => {}
                _ => return self.complain(&format!("setlocal kennt \"{word}\" nicht.")),
            }
        }
        self.level = 0;
        0
    }
    fn shift(&mut self, rest: &str) -> i32 {
        let from = rest.strip_prefix('/').and_then(|digit| digit.parse::<usize>().ok()).unwrap_or(0);
        if from > 8 {
            return self.complain("shift geht nur von /0 bis /8.");
        }
        if let Some(batch) = self.batches.last_mut().filter(|batch| from < batch.words.len()) {
            batch.words.remove(from);
        }
        0
    }
    /// Die Konsole spricht immer UTF-8. Viele Skripte stellen nur das ein.
    fn code_page(&mut self, rest: &str) -> i32 {
        if !rest.is_empty() && rest.parse() != Ok(65001) {
            return self.complain("Die Konsole benutzt immer UTF-8, das ist die Codepage 65001.");
        }
        self.say("Aktive Codepage: 65001.\r\n");
        0
    }
    fn pause(&mut self) -> i32 {
        self.say("Weiter mit der Eingabetaste . . . ");
        // In einer Leitung reicht ein Zeichen, der Rest gehört dem nächsten Befehl.
        let handle = sys::standard(0);
        if sys::is_console(handle) {
            sys::read_line();
        } else {
            sys::read(handle, &mut [0]);
        }
        self.say("\r\n");
        0
    }
    fn path(&mut self, rest: &str) -> i32 {
        let rest = rest.trim_start_matches('=');
        match rest {
            "" => self.say(&format!("PATH={}\r\n", sys::env("Path").unwrap_or_default())),
            ";" => _ = sys::set_env("Path", None),
            _ => _ = sys::set_env("Path", Some(rest)),
        }
        0
    }
    /// Zeigt Tag oder Uhrzeit. Gestellt wird die Uhr in den Einstellungen.
    fn clock(&mut self, name: &str, rest: &str) -> i32 {
        if !rest.is_empty() && !rest.eq_ignore_ascii_case("/t") {
            return self.complain("Die Uhr stellst du in den Einstellungen.");
        }
        let [year, month, _, day, hour, minute, second, part] = sys::now();
        self.say(&match (name, rest) {
            ("date", "") => format!("Heute ist der {day:02}.{month:02}.{year:04}.\r\n"),
            ("date", _) => format!("{day:02}.{month:02}.{year:04} \r\n"),
            (_, "") => format!("Es ist {hour:2}:{minute:02}:{second:02},{:02}.\r\n", part / 10),
            _ => format!("{hour:02}:{minute:02}\r\n"),
        });
        0
    }
    pub fn volume(&mut self, rest: &str) -> i32 {
        let drive = if rest.is_empty() { sys::folder() } else { rest.into() };
        let Some(letter) = drive.chars().next().filter(|_| drive.get(1..2) == Some(":")).map(|c| c.to_ascii_uppercase()) else {
            return self.complain("So geht es: vol C:");
        };
        match sys::volume(&format!("{letter}:\\")) {
            Some((name, serial)) => {
                let name = if name.is_empty() { "hat keine Bezeichnung.".into() } else { format!("ist {name}") };
                self.say(&format!(" Volume in Laufwerk {letter}: {name}\r\n Volumeseriennummer: {:04X}-{:04X}\r\n", serial >> 16, serial & 0xffff));
                0
            }
            None => self.failed(),
        }
    }

    /// `start "Titel" [Schalter] Programm …`
    fn start(&mut self, rest: &str) -> bool {
        let mut rest = rest.trim_start_matches(is_gap);
        // Der Titel in Anführungszeichen darf auch hinter Schaltern stehen, es zählt aber nur der erste.
        let mut titled = false;
        let (mut folder, mut wait, mut show, mut flags, mut cores) = (None, false, None, 0x10, None);
        loop {
            if let Some((_, after)) = rest.strip_prefix('"').and_then(|inner| inner.split_once('"')).filter(|_| !titled) {
                (rest, titled) = (after.trim_start_matches(is_gap), true);
                continue;
            }
            let Some(after) = rest.strip_prefix('/') else { break };
            let (word, next) = after.split_at(after.find(|c: char| is_gap(c) || c == '/').unwrap_or(after.len()));
            rest = next.trim_start_matches(is_gap);
            match &word.to_ascii_lowercase()[..] {
                "wait" | "w" => wait = true,
                "b" => flags = 0x200,
                "min" => show = Some(7),
                "max" => show = Some(3),
                "low" => flags |= 0x40,
                "normal" => flags |= 0x20,
                "high" => flags |= 0x80,
                "abovenormal" => flags |= 0x8000,
                "belownormal" => flags |= 0x4000,
                "realtime" => flags |= 0x100,
                "i" | "separate" | "shared" => {}
                "d" | "affinity" | "node" => {
                    let (value, next) = split_name(rest);
                    if word.eq_ignore_ascii_case("d") {
                        folder = Some(String::from(bare(value)));
                    }
                    // Als Zahl zur Basis 16, ein Bit je Kern
                    if word.eq_ignore_ascii_case("affinity") {
                        let value = bare(value);
                        cores = u64::from_str_radix(value.trim_start_matches("0x").trim_start_matches("0X"), 16).ok().filter(|&cores| cores != 0);
                        if cores.is_none() {
                            (self.level, self.result) = (1, self.complain(&format!("\"{value}\" ist keine Auswahl von Prozessoren.")));
                            return true;
                        }
                    }
                    rest = next.trim_start_matches(is_gap);
                }
                word if word.starts_with('d') && word.len() > 1 => folder = Some(bare(&after[1..word.len()]).into()),
                _ => {
                    (self.level, self.result) = (1, self.complain(&format!("start kennt \"/{word}\" nicht.")));
                    return true;
                }
            }
        }
        let own = sys::own_path();
        // In einer Adresse trennt nur ein Leerzeichen etwas ab.
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (name, after) = if !rest.starts_with('"') && is_address(&rest[..end]) { rest.split_at(end) } else { split_name(rest) };
        let started = if rest.is_empty() || is_builtin(rest) {
            sys::start_on(Some(&own), &format!("\"{own}\" {}", if rest.is_empty() { String::new() } else { format!("/k \"{rest}\"") }), folder.as_deref(), flags, show, cores)
        } else {
            // Browser und andere stehen oft nicht im Suchpfad, sondern nur unter `App Paths`.
            match locate(bare(name)).or_else(|| app_path(bare(name))) {
                Some(path) if crate::shell::is_script(&path) => sys::start_on(Some(&own), &format!("\"{own}\" /k \"\"{path}\"{after}\""), folder.as_deref(), flags, show, cores),
                Some(path) if path.get(path.len() - 4..).is_some_and(|end| end.eq_ignore_ascii_case(".exe")) =>
                    sys::start_on(Some(&path), &format!("{name}{after}"), folder.as_deref(), flags, show, cores),
                Some(path) => open_with(&path, after),
                // Ordner und Adressen
                None if sys::is_folder(bare(name)) => open_with(&sys::full(bare(name)), after),
                None if is_address(bare(name)) => open_with(bare(name), after),
                None => Err(sys::FILE_NOT_FOUND),
            }
        };
        match started {
            Ok(process) if wait => {
                self.result = sys::wait(process);
                self.level = self.result;
            }
            Ok(process) => {
                sys::close(process);
                self.result = 0;
            }
            Err(error) => {
                self.complain(&format!("\"{}\" lässt sich nicht starten: {}", bare(name), sys::message(error)));
                (self.level, self.result) = (9059, 9059);
            }
        }
        true
    }
}
