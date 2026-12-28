// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was mit Dateien arbeitet: attrib, where, xcopy
use crate::{sys::{self, Entry}, tool::{complain, fail, say, Word, Work}};
use alloc::{format, string::String, vec::Vec};

/// Ordner mit dem Trennzeichen am Ende, dann der Name
fn cut(path: &str) -> (&str, &str) {
    path.split_at(path.rfind(['\\', '/', ':']).map_or(0, |at| at + 1))
}
fn is_dots(entry: &Entry) -> bool {
    entry.name == "." || entry.name == ".."
}

pub fn attrib(words: &[Word]) -> Work {
    let (mut set, mut clear, mut below, mut folders, mut names) = (0, 0, false, false, Vec::new());
    for word in words {
        match (&word.text.to_lowercase()[..], word.switch().as_deref()) {
            (_, Some("s")) => below = true,
            (_, Some("d")) => folders = true,
            (_, Some("l")) => {}
            (_, Some(_)) => return None,
            (text, _) if text.len() == 2 && text.starts_with(['+', '-']) => {
                let bit = match &text[1..] {
                    "r" => sys::READ_ONLY,
                    "h" => sys::HIDDEN,
                    "s" => sys::SYSTEM,
                    "a" => 0x20,
                    // Kennt Windows auch, dieses Laufwerk nicht.
                    "o" | "i" | "x" | "p" | "u" | "b" => 0,
                    _ => return None,
                };
                *(if text.starts_with('+') { &mut set } else { &mut clear }) |= bit;
            }
            _ => names.push(word.text.clone()),
        }
    }
    let change = words.iter().any(|word| word.text.len() == 2 && word.text.starts_with(['+', '-']));
    if names.is_empty() {
        names.push("*".into());
    }
    let mut result = 0;
    for name in names {
        let full = sys::full(&name);
        let (folder, pattern) = cut(&full);
        if !walk(folder, pattern, below, folders, &mut |path, entry| {
            let hidden = entry.attributes & (sys::HIDDEN | sys::SYSTEM);
            if !change {
                let sign = |bit, c| if entry.attributes & bit != 0 { c } else { ' ' };
                say(&format!("{}  {}{}{}               {path}\r\n", sign(0x20, 'A'), sign(sys::SYSTEM, 'S'), sign(sys::HIDDEN, 'H'), sign(sys::READ_ONLY, 'R')));
            } else if hidden & !(set | clear) != 0 {
                // Verstecktes und Systemdateien ändert Windows nur, wenn das dabeisteht.
                say(&format!("Versteckt oder vom System, bleibt so: {path}\r\n"));
            } else if !sys::set_attributes(path, entry.attributes & !sys::FOLDER & !clear | set) {
                complain(&format!("{path}: {}", sys::message(sys::last_error())));
                result = 1;
            }
        }) {
            say(&format!("{name} wurde nicht gefunden.\r\n"));
        }
    }
    Some(result)
}
/// Zeigt `work` alles, was passt, erst die Ordner darunter (so macht es `attrib`). Falsch: Es gab nichts.
fn walk(folder: &str, pattern: &str, below: bool, folders: bool, work: &mut dyn FnMut(&str, &Entry)) -> bool {
    let mut any = false;
    if below {
        for entry in sys::find(&format!("{folder}*")).into_iter().filter(|entry| entry.is_folder() && !is_dots(entry) && entry.attributes & 0x400 == 0) {
            any |= walk(&format!("{folder}{}\\", entry.name), pattern, below, folders, work);
        }
    }
    let one = !pattern.contains(['*', '?']);
    for entry in sys::find(&format!("{folder}{pattern}")).into_iter().filter(|entry| !is_dots(entry) && (folders || one || !entry.is_folder())) {
        any = true;
        work(&format!("{folder}{}", entry.name), &entry);
    }
    any
}

/// Alles, was passt, erst dieser Ordner, dann die darunter
fn deep(folder: &str, pattern: &str, all: &mut Vec<String>) {
    all.extend(sys::find(&format!("{folder}{pattern}")).into_iter().filter(|entry| !entry.is_folder()).map(|entry| format!("{folder}{}", entry.name)));
    for entry in sys::find(&format!("{folder}*")).into_iter().filter(|entry| entry.is_folder() && !is_dots(entry) && entry.attributes & 0x400 == 0) {
        deep(&format!("{folder}{}\\", entry.name), pattern, all);
    }
}
pub fn find(words: &[Word]) -> Work {
    let (mut quiet, mut root, mut patterns) = (false, None, Vec::new());
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.switch().as_deref() {
            Some("q") => quiet = true,
            Some("r") => root = Some(sys::full(&words.next()?.text)),
            Some("f" | "t") => {}
            Some(_) => return None,
            None => patterns.push(&word.text),
        }
    }
    if patterns.is_empty() {
        return None;
    }
    let mut result = 0;
    for pattern in patterns {
        let mut found = Vec::new();
        if let Some(root) = &root {
            deep(&format!("{}\\", root.trim_end_matches('\\')), pattern, &mut found);
        } else {
            // `$NAME:muster` sucht in den Ordnern einer Variablen, sonst gilt erst der aktuelle Ordner.
            let (folders, pattern) = match pattern.strip_prefix('$').and_then(|rest| rest.split_once(':')) {
                Some((name, pattern)) => (sys::env(name).unwrap_or_default(), pattern),
                None => (format!(".;{}", sys::env("Path").unwrap_or_default()), &pattern[..]),
            };
            let endings = sys::env("PATHEXT").unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into());
            for folder in folders.split(';').filter(|folder| !folder.is_empty()) {
                let folder = format!("{}\\", sys::full(folder.trim_matches('"')).trim_end_matches('\\'));
                for ending in [""].into_iter().chain(endings.split(';').filter(|ending| !ending.is_empty())) {
                    for entry in sys::find(&format!("{folder}{pattern}{ending}")).into_iter().filter(|entry| !entry.is_folder()) {
                        let path = format!("{folder}{}", entry.name);
                        if !found.contains(&path) {
                            found.push(path);
                        }
                    }
                }
            }
        }
        if found.is_empty() {
            result = 1;
            if !quiet {
                complain(&format!("Nichts passt zu \"{pattern}\"."));
            }
        }
        if !quiet {
            found.iter().for_each(|path| _ = say(&format!("{path}\r\n")));
        }
    }
    Some(result)
}

#[derive(Default)]
struct Copy {
    below: bool,
    empty: bool,
    yes: bool,
    quiet: bool,
    full: bool,
    list: bool,
    hidden: bool,
    over: bool,
    keep: bool,
    newer: bool,
    go_on: bool,
    only_folders: bool,
    known: bool,
    leave_out: Vec<String>,
    count: u64,
    failed: bool,
}
impl Copy {
    fn ask(&self, question: &str) -> char {
        say(question);
        let answer = sys::read_line().line();
        answer.and_then(|line| line.trim().chars().next()).map_or('\0', |c| c.to_ascii_uppercase())
    }
    fn run(&mut self, shown: &str, from: &str, pattern: &str, to: &str, name: Option<&str>) {
        if self.failed && !self.go_on {
            return;
        }
        let mut found = if self.only_folders { Vec::new() } else { sys::find(&format!("{from}{pattern}")) };
        found.retain(|entry| !entry.is_folder() && (self.hidden || entry.attributes & (sys::HIDDEN | sys::SYSTEM) == 0));
        for entry in found {
            let (source, target) = (format!("{from}{}", entry.name), format!("{to}{}", name.unwrap_or(&entry.name)));
            if self.leave_out.iter().any(|part| source.to_lowercase().contains(part)) {
                continue;
            }
            let there = sys::find(&target).into_iter().next();
            if self.newer && there.as_ref().is_some_and(|there| there.written >= entry.written) || self.known && there.is_none() {
                continue;
            }
            if there.is_some() && !self.yes && !self.list {
                match self.ask(&format!("{target} ersetzen? (Ja/Nein/Alle) ")) {
                    'J' | 'Y' => {}
                    'A' => self.yes = true,
                    _ => continue,
                }
            }
            if !self.quiet {
                say(&if self.full { format!("{source} -> {target}\r\n") } else { format!("{shown}{}\r\n", entry.name) });
            }
            self.count += 1;
            if self.list {
                continue;
            }
            make_folders(to);
            if self.over && there.as_ref().is_some_and(|there| there.attributes & sys::READ_ONLY != 0) {
                sys::set_attributes(&target, 0x80);
            }
            if !sys::copy(&source, &target) {
                complain(&format!("{target}: {}", sys::message(sys::last_error())));
                self.count -= 1;
                self.failed = true;
                if !self.go_on {
                    return;
                }
            } else if !self.keep && entry.attributes & sys::READ_ONLY != 0 {
                sys::set_attributes(&target, 0x20);
            }
        }
        if !self.below {
            return;
        }
        for entry in sys::find(&format!("{from}*")).into_iter().filter(|entry| entry.is_folder() && !is_dots(entry) && entry.attributes & 0x400 == 0) {
            let (source, target) = (format!("{from}{}\\", entry.name), format!("{to}{}\\", entry.name));
            if to.to_lowercase().starts_with(&source.to_lowercase()) || self.leave_out.iter().any(|part| source.to_lowercase().contains(part)) {
                continue; // Das Ziel liegt in der Quelle.
            }
            if !self.list && (self.empty || self.only_folders && has_files(&source, pattern)) {
                make_folders(&target);
            }
            self.run(&format!("{shown}{}\\", entry.name), &source, pattern, &target, name);
        }
    }
}
/// Liegt dort oder darunter etwas, das passt?
fn has_files(folder: &str, pattern: &str) -> bool {
    let mut found = Vec::new();
    deep(folder, pattern, &mut found);
    !found.is_empty()
}
fn make_folders(path: &str) {
    let path = path.trim_end_matches('\\');
    if sys::attributes(path).is_some() || path.len() < 3 {
        return;
    }
    make_folders(cut(path).0);
    sys::make_folder(path);
}
pub fn xcopy(words: &[Word]) -> Work {
    let (mut how, mut names, mut is_folder) = (Copy::default(), Vec::new(), false);
    for word in words {
        let Some(switches) = word.switch() else {
            names.push(word.text.clone());
            continue;
        };
        for switch in switches.split('/') {
            match switch {
                "s" => how.below = true,
                "e" => (how.below, how.empty) = (true, true),
                "y" => how.yes = true,
                "-y" => how.yes = false,
                "i" => is_folder = true,
                "q" => how.quiet = true,
                "f" => how.full = true,
                "l" => how.list = true,
                "h" => how.hidden = true,
                "r" => how.over = true,
                "k" => how.keep = true,
                "c" => how.go_on = true,
                "d" => how.newer = true,
                "t" => (how.below, how.only_folders) = (true, true),
                "u" => how.known = true,
                "g" | "j" | "v" | "z" | "o" | "x" | "b" | "n" | "a" | "m" | "w" | "p" | "compress" => {}
                _ => match switch.split_once(':') {
                    Some(("exclude", lists)) => {
                        for list in lists.split('+') {
                            let Ok(bytes) = sys::read_file(list) else { return fail(&format!("{list} lässt sich nicht lesen."), 4) };
                            how.leave_out.extend(sys::decode(&bytes).lines().filter(|line| !line.is_empty()).map(str::to_lowercase));
                        }
                    }
                    Some(("d", _)) => return fail("Ein Datum geht bei /d noch nicht.", 4),
                    _ => return fail(&format!("xcopy kennt \"/{switch}\" nicht."), 4),
                },
            }
        }
    }
    let (source, target) = match &names[..] {
        [source] => (source.clone(), String::from(".")),
        [source, target] => (source.clone(), target.clone()),
        _ => {
            say("0 Datei(en) kopiert\r\n");
            return fail("xcopy braucht eine Quelle und höchstens ein Ziel.", 4);
        }
    };
    let whole = sys::is_folder(source.trim_end_matches('\\')) || source.ends_with('\\');
    let shown = if whole { format!("{}\\", source.trim_end_matches('\\')) } else { String::from(cut(&source).0) };
    let full = sys::full(&source);
    // Ohne Ordner davor nennt Windows das Laufwerk.
    let shown = if shown.is_empty() { String::from(&full[..full.find(':').map_or(0, |at| at + 1)]) } else { shown };
    let (from, pattern) = if whole { (format!("{}\\", full.trim_end_matches('\\')), "*") } else { (String::from(cut(&full).0), cut(&full).1) };
    if !whole && sys::find(&source).is_empty() {
        complain(&format!("{source} wurde nicht gefunden."));
        say("0 Datei(en) kopiert\r\n");
        return Some(4);
    }
    let one = !whole && !pattern.contains(['*', '?']);
    let mut name = None;
    if !(is_folder && !one || target.ends_with('\\') || sys::is_folder(&target)) {
        if one && sys::attributes(&target).is_some() {
            name = Some(());
        } else {
            match how.ask(&format!("Ist {target} eine Datei oder ein Ordner?\r\n(D = Datei, V = Ordner) ")) {
                'D' | 'F' => name = Some(()),
                'V' | 'O' => {}
                _ => return Some(2),
            }
        }
    }
    let goal = sys::full(&target);
    let (to, name) = match name {
        Some(()) => (String::from(cut(&goal).0), Some(cut(&goal).1)),
        None => (format!("{}\\", goal.trim_end_matches('\\')), None),
    };
    // Verzeichnisse legt es auch an, wenn nichts zu kopieren ist und `/e` das verlangt.
    if how.empty && !how.list {
        make_folders(&to);
    }
    how.run(&shown, &from, pattern, &to, name);
    if !how.only_folders {
        say(&format!("{} Datei(en) kopiert\r\n", how.count));
    }
    Some(if how.failed { 4 } else { 0 })
}
