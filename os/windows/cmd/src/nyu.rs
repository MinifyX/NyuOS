// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es nur bei NyuOS gibt: eigene Befehle an der Konsole, `admin` und das Ergänzen mit der Tabulatortaste.
//! Alles davon gilt nur, wenn jemand tippt. In Skripten gilt, was auch Windows kennt.
use nt::clock::{ClockInfo, SYNC_DONE, SYNC_NEVER, SYNC_NO_NETWORK, SYNC_RUNNING};
use crate::{guess, shell::{locate, split_name, Shell}, sys::{self, Typed}, text::bare};
use alloc::{format, string::String, vec::Vec};

const PROGRAMS: &str = "C:\\Programme";
const PACKAGES: &str = "C:\\Programme\\WindowsApps";
/// Alle Befehle aus `own_command`
const OWN: [&str; 24] = ["hilfe", "help", "ls", "dateien", "programme", "pakete", "cat", "cp", "mv", "rm", "clear", "aufgaben", "beenden", "ausschalten", "neustart", "reboot", "abmelden", "logoff",
    "sperren", "zeit", "speicher", "rechte", "admin", "ver"];
const HELP: &str = "\
Ordner      cd ORDNER, dir [ORDNER], mkdir, rmdir\r\n\
Dateien     type, copy, move, ren, del, echo, rechte\r\n\
Programme   programme, NAME, DATEI (öffnet sie), start NAME (im Hintergrund), aufgaben, beenden NUMMER\r\n\
Pakete      DATEI.msix installiert eins, pakete zeigt alle, pakete entfernen NAME\r\n\
Verbinden   BEFEHL | NAME gibt die Ausgabe weiter, etwa dir | find \"txt\"\r\n\
\u{20}           BEFEHL > DATEI schreibt sie in eine Datei, >> ans Ende, NAME < DATEI liest daraus\r\n\
\u{20}           2> DATEI schreibt nur die Fehlermeldungen, 2>&1 zur Ausgabe dazu\r\n\
System      zeit, speicher, ver, cls, hilfe, sperren, abmelden, neustart, ausschalten, exit\r\n\
Skripte     .bat und .cmd laufen wie bei Windows, mit if, for, call, set und goto.\r\n\
Mit den Rechten eines Administrators: admin BEFEHL\r\n";

/// `ms-settings:about` und Ähnliches. Vor dem Doppelpunkt steht mehr als ein Buchstabe, sonst wäre es ein Laufwerk.
pub fn is_address(text: &str) -> bool {
    text.split_once(':').is_some_and(|(kind, _)| kind.len() > 1 && kind.starts_with(|c: char| c.is_ascii_alphabetic())
        && kind.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)))
}

/// Zeitzone und Zeitabgleich in Worten. `None` unter dem echten Windows
fn clock() -> Option<String> {
    let found = sys::function("ntdll.dll", c"NyuQueryClock")?;
    let mut info = ClockInfo::default();
    let query = unsafe { core::mem::transmute::<unsafe extern "system" fn(), unsafe extern "system" fn(*mut ClockInfo) -> u32>(found) };
    if unsafe { query(&mut info) } != 0 {
        return None;
    }
    let state = match info.state {
        _ if info.automatic == 0 => "von Hand gestellt".into(),
        SYNC_NEVER | SYNC_RUNNING => "wird gerade abgeglichen".into(),
        SYNC_DONE => {
            let [year, month, _, day, hour, minute, second, _] = sys::parts(info.last);
            format!("{}abgeglichen um {day:02}.{month:02}.{year:04} {hour:02}:{minute:02}:{second:02}", if info.secured != 0 { "gesichert " } else { "" })
        }
        SYNC_NO_NETWORK => "ohne Netz nicht abgeglichen".into(),
        _ => "der letzte Abgleich ging schief".into(),
    };
    Some(format!("{}, {state}", nt::zone::PLACES.get(info.zone as usize)?.cities))
}

impl Shell {
    /// Führt einen Befehl aus, den es nur hier gibt. `None`: Das ist keiner.
    pub fn own_command(&mut self, line: &str) -> Option<i32> {
        let (name, rest) = split_name(line);
        let rest = rest.trim();
        let mut run = |line: &str| {
            self.command(line);
            self.result
        };
        Some(match &name.to_lowercase()[..] {
            "hilfe" | "help" => {
                self.say(HELP);
                0
            }
            "ls" | "dateien" => run(&format!("dir {rest}")),
            "programme" => run(&format!("dir {PROGRAMS}")),
            "pakete" if rest.is_empty() => {
                // Beside the packages lies the folder with their names for the console. Only full names have four underscores.
                let all: Vec<_> = sys::find(&format!("{PACKAGES}\\*")).into_iter().filter(|entry| entry.is_folder() && entry.name.matches('_').count() == 4).collect();
                if all.is_empty() {
                    self.say("Es sind keine Pakete installiert.\r\n");
                }
                all.iter().for_each(|package| self.say(&format!("{}\r\n", package.name)));
                0
            }
            "pakete" => {
                let (order, full) = split_name(rest);
                let full = bare(full.trim());
                if !order.eq_ignore_ascii_case("entfernen") || full.is_empty() {
                    return Some(self.complain("Beispiel: pakete entfernen NAME (die Namen zeigt pakete)"));
                }
                if sys::attributes(&format!("{PACKAGES}\\{full}")).is_none() {
                    return Some(self.complain("Dieses Paket ist nicht installiert."));
                }
                run(&format!("C:\\Windows\\System32\\oeffnen.exe /paket-entfernen \"{full}\""))
            }
            "cat" => run(&format!("type {rest}")),
            "cp" => run(&format!("copy {rest}")),
            "mv" => run(&format!("move {rest}")),
            "rm" => run(&format!("del {rest}")),
            "clear" => run("cls"),
            "aufgaben" => run("tasklist"),
            "beenden" if rest.is_empty() => self.complain("Beispiel: beenden 4 (Nummern stehen unter aufgaben) oder beenden hallo.exe"),
            "beenden" if rest.chars().all(|c| c.is_ascii_digit()) => run(&format!("taskkill /f /pid {rest}")),
            "beenden" => run(&format!("taskkill /f /im {rest}")),
            "ausschalten" => run("shutdown /s /t 0"),
            "neustart" | "reboot" => run("shutdown /r /t 0"),
            "abmelden" | "logoff" => run("shutdown /l"),
            "sperren" => i32::from(!sys::lock()),
            "zeit" => {
                let ([year, month, _, day, hour, minute, second, _], up) = (sys::now(), sys::ticks() / 1000);
                self.say(&format!("{day:02}.{month:02}.{year:04} {hour:02}:{minute:02}:{second:02}, läuft seit {up} s\r\n"));
                if let Some(clock) = clock() { self.say(&format!("{clock}\r\n")); }
                0
            }
            "speicher" => {
                self.say(&format!("{} MiB frei\r\n", sys::free_memory() >> 20));
                0
            }
            "rechte" if rest.is_empty() => self.complain("Beispiel: rechte Willkommen.txt"),
            "rechte" => match sys::rights(bare(rest)) {
                Ok(lines) => {
                    lines.iter().for_each(|line| self.say(&format!("{line}\r\n")));
                    0
                }
                Err(error) => self.complain(&sys::message(error)),
            },
            "admin" if rest.is_empty() => self.complain("Beispiel: admin mkdir C:\\Programme\\Neu"),
            "admin" => self.admin(rest),
            _ => return self.opened(line),
        })
    }
    /// Schlägt nach einem Tippfehler den ähnlichsten Befehl vor.
    pub fn suggest(&mut self, wrong: &str) {
        // Mit einem Ordner davor ist es kein Befehl mehr.
        if wrong.contains(['\\', '/', ':', '"', '.', '*', '?']) {
            return;
        }
        let mut names: Vec<String> = crate::builtin::NAMES.iter().copied().filter(|name| !matches!(*name, "assoc" | "ftype" | "color" | "mklink" | "keys" | "break" | "else" | "in" | "do"))
            .chain(OWN).map(String::from).collect();
        for folder in sys::env("Path").unwrap_or_default().split(';').map(bare).filter(|folder| !folder.is_empty()) {
            for ending in ["exe", "com", "bat", "cmd"] {
                names.extend(sys::find(&sys::join(folder, &format!("*.{ending}"))).into_iter().filter(|entry| !entry.is_folder())
                    .map(|entry| entry.name[..entry.name.len() - 4].to_lowercase()).filter(|name| !name.contains(' ')));
            }
        }
        let Some(right) = guess::nearest(wrong, names.iter().map(String::as_str)) else { return };
        self.meant = guess::repaired(&self.last, wrong, right);
        match &self.meant {
            Some(line) => _ = self.complain(&format!("Meintest du \"{line}\"? Enter nimmt es.")),
            None => _ = self.complain(&format!("Meintest du \"{right}\"?")),
        }
    }
    /// Der Kernel fragt nach und zeigt dabei den ganzen Befehl.
    fn admin(&mut self, line: &str) -> i32 {
        const REFUSED: u32 = 995;
        match sys::start_elevated(&format!("\"{}\" /s /c \"{line}\"", sys::own_path())) {
            Ok(process) => sys::wait(process),
            Err(REFUSED) => self.complain("Ohne die Rechte eines Administrators geht das nicht."),
            Err(error) => self.complain(&sys::message(error)),
        }
    }
    /// Eine Adresse, einen Ordner oder eine Datei mit Leerzeichen im Namen öffnet das Programm, das dazugehört.
    fn opened(&mut self, line: &str) -> Option<i32> {
        let whole = bare(line.trim_end());
        if !is_address(whole) && sys::attributes(whole).is_none() {
            return None;
        }
        let target = if is_address(whole) { whole.into() } else { sys::full(whole) };
        Some(match crate::builtin::open_with(&target, "") {
            Ok(process) => {
                sys::close(process);
                0
            }
            Err(error) => self.complain(&sys::message(error)),
        })
    }
    /// Liest eine getippte Zeile. Mit der Tabulatortaste blättert man durch passende Namen, mit der Umschalttaste zurück.
    pub fn typed_line(&mut self) -> Typed {
        let (mut line, mut found, mut at) = (String::new(), Vec::<String>::new(), 0);
        loop {
            let (typed, back) = match sys::read_typed(&line) {
                Ok(done) => return done,
                Err(woken) => woken,
            };
            // Auf der leeren Zeile setzt die Tabulatortaste erst den Vorschlag ein, zum Nachbessern.
            if let Some(meant) = self.meant.take().filter(|_| typed.is_empty()) {
                (found, at) = (alloc::vec![meant], 0);
            // Was wir zuletzt eingesetzt haben, steht noch da: weiterblättern
            } else if found.is_empty() || found[at] != typed {
                found = self.completions(&typed);
                at = if back { found.len().saturating_sub(1) } else { 0 };
            } else {
                at = (at + if back { found.len() - 1 } else { 1 }) % found.len();
            }
            line = found.get(at).cloned().unwrap_or_else(|| typed.clone());
            let same = typed.chars().zip(line.chars()).take_while(|(a, b)| a == b).count();
            let gone = typed.chars().skip(same).map(|c| if c == '\u{1a}' { 2 } else { 1 }).sum();
            let new: String = core::iter::repeat_n('\u{8}', gone).chain(line.chars().skip(same)).collect();
            self.say(&new);
        }
    }
    /// Alle Zeilen, die daraus werden könnten
    fn completions(&self, line: &str) -> Vec<String> {
        let (mut start, mut quoted) = (0, false);
        for (at, c) in line.char_indices() {
            quoted ^= c == '"';
            if !quoted && (c.is_whitespace() || "=,;&|<>()".contains(c)) {
                start = at + c.len_utf8();
            }
        }
        let word: String = line[start..].chars().filter(|&c| c != '"').collect();
        let (place, name) = word.split_at(word.rfind(['\\', '/', ':']).map_or(0, |at| at + 1));
        let before = line[..start].trim_end();
        let command = split_name(before.rsplit(['&', '|', '(']).next().unwrap_or("").trim_start()).0.to_ascii_lowercase();
        let only_folders = matches!(&command[..], "cd" | "chdir" | "md" | "mkdir" | "rd" | "rmdir" | "pushd");
        let list = |folder: &str, pattern: &str| {
            let mut all: Vec<sys::Entry> = sys::find(&format!("{folder}{pattern}")).into_iter()
                .filter(|entry| entry.name != "." && entry.name != ".." && entry.attributes & (sys::HIDDEN | sys::SYSTEM) == 0).collect();
            all.sort_by_cached_key(|entry| entry.name.to_lowercase());
            all
        };
        let pattern = if name.contains(['*', '?']) { name.into() } else { format!("{name}*") };
        let mut names: Vec<String> = list(place, &pattern).into_iter().filter(|entry| entry.is_folder() || !only_folders).map(|entry| entry.name).collect();
        // Vorn steht meist ein Programm.
        let first = before.is_empty() || before.ends_with(['&', '|', '(']);
        if first && place.is_empty() && !name.is_empty() {
            for program in list("C:\\Programme\\", &format!("{pattern}.exe")) {
                if !names.iter().any(|name| name.eq_ignore_ascii_case(&program.name)) && locate(&program.name).is_some() {
                    names.push(program.name);
                }
            }
        }
        names.iter().map(|name| {
            let path = format!("{place}{name}");
            let quote = if path.contains([' ', '&', '(', ')', '^', ';', ',', '=', '+', '\'', '`', '~', '%', '!', '[', ']', '{', '}']) { "\"" } else { "" };
            format!("{}{quote}{path}{quote}", &line[..start])
        }).collect()
    }
}
