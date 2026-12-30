// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingebaute Befehle für Dateien und Ordner
use crate::{builtin::arguments, parse::is_gap, shell::Shell, sys::{self, Entry, HIDDEN, SYSTEM}, text::bare};
use alloc::{format, string::{String, ToString}, vec::Vec};

fn has_wild(name: &str) -> bool {
    name.contains(['*', '?'])
}
/// Ordner mit dem Trennzeichen am Ende, dann der Name
fn cut(path: &str) -> (&str, &str) {
    path.split_at(path.rfind(['\\', '/', ':']).map_or(0, |at| at + 1))
}
fn is_dots(name: &str) -> bool {
    name == "." || name == ".."
}
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            text.push('.');
        }
        text.push(c);
    }
    text
}
/// Setzt den alten Namen in ein Muster wie `*.bak` ein.
fn renamed(old: &str, pattern: &str) -> String {
    let old: Vec<char> = old.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let (mut new, mut at) = (String::new(), 0);
    for (index, &c) in pattern.iter().enumerate() {
        match c {
            '?' => {
                if let Some(&c) = old.get(at).filter(|&&c| c != '.') {
                    new.push(c);
                    at += 1;
                }
            }
            '*' => {
                // Bis zum letzten Zeichen, das im Muster als Nächstes kommt
                let end = match pattern.get(index + 1) {
                    Some(next) => old.iter().rposition(|c| c == next).filter(|&end| end >= at).unwrap_or(old.len()),
                    None => old.len(),
                };
                new.extend(&old[at.min(end)..end]);
                at = end;
            }
            '.' => {
                at = old[at.min(old.len())..].iter().position(|&c| c == '.').map_or(old.len(), |found| at + found + 1);
                new.push('.');
            }
            c => {
                new.push(c);
                if old.get(at).is_some_and(|&c| c != '.') {
                    at += 1;
                }
            }
        }
    }
    new.trim_end_matches(['.', ' ']).into()
}
/// Welche Merkmale bei `/a:` verlangt sind: gesetzt, nicht gesetzt
fn wanted(how: &str) -> (u32, u32) {
    let (mut with, mut without, mut not) = (0, 0, false);
    for c in how.chars() {
        let bit = match c {
            '-' => {
                not = true;
                continue;
            }
            'd' => sys::FOLDER,
            'r' => sys::READ_ONLY,
            'h' => HIDDEN,
            's' => SYSTEM,
            'a' => 0x20,
            'l' => 0x400,
            'i' => 0x2000,
            _ => 0,
        };
        *(if not { &mut without } else { &mut with }) |= bit;
        not = false;
    }
    (with, without)
}
/// Was hinter diesem Schalter steht, ohne Doppelpunkt
fn value<'a>(switches: &'a [String], name: &str) -> Option<&'a str> {
    switches.iter().rev().find_map(|switch| switch[1..].strip_prefix(name)).map(|rest| rest.strip_prefix(':').unwrap_or(rest))
}

struct Listing {
    bare: bool,
    deep: bool,
    low: bool,
    broad: bool,
    with: u32,
    without: u32,
    order: Option<String>,
}
#[derive(Default)]
struct Sum {
    files: u64,
    bytes: u64,
    folders: u64,
}

impl Shell {
    /// `D:` wechselt das Laufwerk, dort gilt wieder der Ordner von zuletzt.
    pub fn change_drive(&mut self, letter: char) -> i32 {
        let last = sys::env(&format!("={letter}:"));
        if last.is_some_and(|folder| self.enter_and_keep(&folder)) || self.enter_and_keep(&format!("{letter}:\\")) {
            return 0;
        }
        self.complain("Das System kann das angegebene Laufwerk nicht finden.")
    }
    /// Wechselt den Ordner und merkt ihn sich für sein Laufwerk, auch für die Programme, die von hier aus starten.
    fn enter_and_keep(&self, folder: &str) -> bool {
        let before = sys::folder();
        let done = sys::set_folder(folder);
        // Auch den alten: In ihm hat die Konsole vielleicht angefangen, ohne je hineinzuwechseln.
        for folder in [before, sys::folder()].iter().filter(|folder| done && folder.get(1..2) == Some(":")) {
            sys::set_env(&format!("={}", folder[..2].to_ascii_uppercase()), Some(folder));
        }
        done
    }
    pub fn change_folder(&mut self, rest: &str) -> i32 {
        let mut rest = rest.trim_matches(is_gap);
        let mut switch = false;
        if rest.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("/d")) {
            rest = rest[2..].trim_matches(is_gap);
            switch = true;
        }
        // Leerzeichen brauchen hier keine Anführungszeichen.
        let target = rest.replace('"', "");
        if target.is_empty() {
            self.say(&format!("{}\r\n", sys::folder()));
            return 0;
        }
        if target.len() == 2 && target.ends_with(':') {
            self.say(&format!("{}\r\n", sys::full(&target)));
            return 0;
        }
        // Ohne `/d` bleibt es beim Laufwerk von jetzt, nur der Ordner auf dem anderen ändert sich.
        let before = sys::folder();
        let result = self.enter_folder(&target);
        if result == 0 && !switch && !sys::folder().get(..2).is_some_and(|drive| before.get(..2).is_some_and(|old| old.eq_ignore_ascii_case(drive))) {
            sys::set_folder(&before);
        }
        result
    }
    fn enter_folder(&self, target: &str) -> i32 {
        // Ein Muster meint den ersten Ordner, der passt.
        let mut target = String::from(target);
        if has_wild(&target) {
            if let Some(found) = sys::find(&target).into_iter().find(|entry| entry.is_folder() && !is_dots(&entry.name)) {
                target = format!("{}{}", cut(&target).0, found.name);
            }
        }
        if self.enter_and_keep(&target) { 0 } else { self.failed() }
    }

    pub fn file_command(&mut self, name: &str, rest: &str) -> i32 {
        match name {
            "dir" => self.dir(rest),
            "type" => self.show_files(rest),
            "copy" => self.copy(rest),
            "move" => self.move_files(rest),
            "ren" | "rename" => self.rename(rest),
            "del" | "erase" => self.delete(rest),
            "md" | "mkdir" => self.make(rest),
            "rd" | "rmdir" => self.remove(rest),
            "pushd" => self.push(rest),
            "popd" => match self.pushed.pop() {
                Some(folder) => i32::from(!self.enter_and_keep(&folder)),
                None => 1,
            },
            _ => 1,
        }
    }
    fn push(&mut self, rest: &str) -> i32 {
        let target = rest.trim_matches(is_gap).replace('"', "");
        if target.is_empty() {
            self.pushed.iter().rev().for_each(|folder| self.say(&format!("{folder}\r\n")));
            return 0;
        }
        let before = sys::folder();
        let result = self.enter_folder(&target);
        if result == 0 {
            self.pushed.push(before);
        }
        result
    }
    fn usage(&self) -> i32 {
        self.complain("Da fehlt ein Name, oder es sind zu viele.")
    }
    /// Fragt nach. Wer nichts antwortet, lehnt ab.
    fn agrees(&self, question: &str) -> bool {
        self.say(&format!("{question} (J/N) "));
        let answer = sys::read_line();
        if !sys::is_console(sys::standard(0)) {
            self.say("\r\n");
        }
        answer.line().is_some_and(|line| matches!(line.trim().chars().next(), Some('j' | 'J' | 'y' | 'Y')))
    }

    fn show_files(&mut self, rest: &str) -> i32 {
        let names = arguments(rest).1;
        if names.is_empty() {
            return self.usage();
        }
        let many = names.len() > 1 || names.iter().any(|name| has_wild(name));
        let mut result = 0;
        for name in &names {
            let name = bare(name);
            let folder = cut(name).0;
            let found: Vec<String> = if has_wild(name) {
                sys::find(name).into_iter().filter(|entry| !entry.is_folder()).map(|entry| format!("{folder}{}", entry.name)).collect()
            } else {
                [String::from(name)].into()
            };
            if found.is_empty() {
                result = self.complain(&sys::message(sys::FILE_NOT_FOUND));
            }
            for path in found {
                let handle = match sys::open(&path, sys::Open::Read) {
                    Ok(handle) => handle,
                    Err(error) => {
                        result = self.complain(&sys::message(error));
                        if many {
                            self.complain(&format!("Fehler bei {path}."));
                        }
                        continue;
                    }
                };
                if many {
                    self.complain(&format!("\r\n{path}\r\n\r\n"));
                }
                let (output, mut piece) = (sys::standard(1), alloc::vec![0u8; 65536]);
                let mut first = true;
                loop {
                    let used = sys::read(handle, &mut piece);
                    // UTF-16 zeigt sich lesbar, alles andere geht unverändert durch.
                    let start = core::mem::take(&mut first);
                    if start && piece[..used].starts_with(&[0xff, 0xfe]) {
                        let mut bytes = piece[2..used].to_vec();
                        bytes.extend(sys::read_rest(handle));
                        let units: Vec<u16> = bytes.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect();
                        self.say(&String::from_utf16_lossy(&units));
                        break;
                    }
                    // Die drei Bytes, an denen man UTF-8 erkennt, sind in der Konsole nur ein leeres Kästchen.
                    let skip = if start && sys::is_console(output) && piece[..used].starts_with(b"\xef\xbb\xbf") { 3 } else { 0 };
                    if used == 0 || sys::is_broken() || !sys::write_all(output, &piece[skip..used]) {
                        break;
                    }
                }
                sys::close(handle);
            }
        }
        result
    }

    /// Fragt bei `/-y` oder an der Eingabezeile, bevor etwas ersetzt wird.
    fn may_replace(&self, path: &str, switches: &[String]) -> bool {
        let yes = switches.iter().any(|switch| switch == "/y");
        let ask = switches.iter().any(|switch| switch == "/-y") || self.typed && !self.in_script();
        yes || !ask || sys::attributes(path).is_none() || self.agrees(&format!("{path} ersetzen?"))
    }
    fn copy(&mut self, rest: &str) -> i32 {
        // Das `+` verbindet auch ohne Leerzeichen.
        let mut quoted = false;
        let spaced: String = rest.chars().map(|c| {
            quoted ^= c == '"';
            if c == '+' && !quoted { " + ".to_string() } else { c.to_string() }
        }).collect();
        let (switches, names) = arguments(&spaced);
        let mut groups: Vec<Vec<String>> = Vec::new();
        let mut joins = false;
        for name in names {
            match (&name[..], joins, groups.last_mut()) {
                ("+", ..) => joins = true,
                (_, true, Some(group)) => {
                    group.push(bare(&name).into());
                    joins = false;
                }
                _ => groups.push([bare(&name).into()].into()),
            }
        }
        let (sources, target) = match &groups[..] {
            [sources] => (sources, String::from(if sources.len() > 1 { "" } else { "." })),
            [sources, target] if target.len() == 1 => (sources, target[0].clone()),
            _ => return self.usage(),
        };
        let mut found = Vec::new();
        for source in sources {
            let folder = sys::is_folder(source);
            let pattern = if folder { sys::join(source, "*") } else { source.clone() };
            // Geräte wie `nul` findet die Suche nicht.
            if source.eq_ignore_ascii_case("nul") || source.eq_ignore_ascii_case("con") {
                found.push(source.clone());
                continue;
            }
            let start = String::from(cut(&pattern).0);
            let files: Vec<_> = sys::find(&pattern).into_iter().filter(|entry| !entry.is_folder()).map(|entry| format!("{start}{}", entry.name)).collect();
            if files.is_empty() && sources.len() == 1 {
                return self.complain(&format!("{source}: {}", sys::message(sys::FILE_NOT_FOUND)));
            }
            found.extend(files);
        }
        let into_folder = target.ends_with('\\') || sys::is_folder(&target);
        let listed = sources.len() > 1 || has_wild(&sources[0]) || sys::is_folder(&sources[0]);
        let one = sources.len() > 1 || !into_folder && !has_wild(&target);
        let mut count = 0;
        let name_for = |path: &str| {
            let name = cut(path).1;
            if into_folder {
                sys::join(&target, name)
            } else if has_wild(&target) {
                format!("{}{}", cut(&target).0, renamed(name, cut(&target).1))
            } else {
                target.clone()
            }
        };
        if one && (found.len() > 1 || sources.len() > 1) {
            let Some(first) = found.first() else { return self.complain(&sys::message(sys::FILE_NOT_FOUND)) };
            let goal = if target.is_empty() { first.clone() } else { name_for(first) };
            if !target.is_empty() && !self.may_replace(&goal, &switches) {
                return 0;
            }
            let binary = switches.iter().any(|switch| switch == "/b");
            let mut all = Vec::new();
            for path in &found {
                match sys::read_file(path) {
                    Ok(bytes) => all.extend_from_slice(if binary { &bytes } else { bytes.split(|&byte| byte == 0x1a).next().unwrap_or(&[]) }),
                    Err(error) => return self.complain(&sys::message(error)),
                }
                if listed {
                    self.say(&format!("{path}\r\n"));
                }
            }
            if !binary {
                all.push(0x1a);
            }
            match sys::open(&goal, sys::Open::Write) {
                Ok(handle) => {
                    let fine = sys::write_all(handle, &all);
                    sys::close(handle);
                    if !fine {
                        return self.failed();
                    }
                }
                Err(error) => return self.complain(&sys::message(error)),
            }
            count = 1;
        } else {
            let mut result = 0;
            for path in &found {
                if sys::is_broken() {
                    break;
                }
                let goal = name_for(path);
                if listed {
                    self.say(&format!("{path}\r\n"));
                }
                if sys::full(path).eq_ignore_ascii_case(&sys::full(&goal)) {
                    result = self.complain("Eine Datei lässt sich nicht auf sich selbst kopieren.");
                    break;
                }
                if !self.may_replace(&goal, &switches) {
                    continue;
                }
                if path.eq_ignore_ascii_case("nul") || path.eq_ignore_ascii_case("con") || goal.eq_ignore_ascii_case("nul") || goal.eq_ignore_ascii_case("con") {
                    let bytes = if path.eq_ignore_ascii_case("con") { sys::read_rest(sys::standard(0)) } else { sys::read_file(path).unwrap_or_default() };
                    let fine = if goal.eq_ignore_ascii_case("con") {
                        sys::write_all(sys::standard(1), &bytes)
                    } else {
                        sys::open(&goal, sys::Open::Write).is_ok_and(|handle| {
                            let fine = sys::write_all(handle, &bytes);
                            sys::close(handle);
                            fine
                        })
                    };
                    if !fine {
                        result = self.failed();
                        break;
                    }
                } else if !sys::copy(path, &goal) {
                    result = self.failed();
                    break;
                }
                count += 1;
            }
            self.say(&format!("{count:9} Datei(en) kopiert.\r\n"));
            return result;
        }
        self.say(&format!("{count:9} Datei(en) kopiert.\r\n"));
        0
    }
    fn move_files(&mut self, rest: &str) -> i32 {
        let (switches, names) = arguments(rest);
        let (source, target) = match &names[..] {
            [source] => (bare(source), "."),
            [source, target] => (bare(source), bare(target)),
            _ => return self.usage(),
        };
        let start = cut(source).0;
        let found: Vec<Entry> = sys::find(source.trim_end_matches('\\')).into_iter().filter(|entry| !is_dots(&entry.name) && (!has_wild(source) || !entry.is_folder())).collect();
        if found.is_empty() {
            return self.complain(&sys::message(sys::FILE_NOT_FOUND));
        }
        let into_folder = sys::is_folder(target);
        if found.len() > 1 && !into_folder {
            return self.complain("Mehrere Dateien brauchen einen Ordner als Ziel.");
        }
        let (mut files, mut folders) = (0, 0);
        for entry in &found {
            let from = format!("{start}{}", entry.name);
            let to = if into_folder { sys::join(target, &entry.name) } else { target.into() };
            if !entry.is_folder() && !self.may_replace(&to, &switches) {
                continue;
            }
            if has_wild(source) {
                self.say(&format!("{}\r\n", sys::full(&from)));
            }
            if !sys::rename(&from, &to, !entry.is_folder()) {
                return self.failed();
            }
            *(if entry.is_folder() { &mut folders } else { &mut files }) += 1;
        }
        if folders > 0 {
            self.say(&format!("{folders:9} Verzeichnis(se) verschoben.\r\n"));
        }
        if files > 0 {
            self.say(&format!("{files:9} Datei(en) verschoben.\r\n"));
        }
        0
    }
    fn rename(&mut self, rest: &str) -> i32 {
        let names = arguments(rest).1;
        let [old, new] = &names[..] else { return self.usage() };
        let (old, new) = (bare(old), bare(new));
        if new.contains(['\\', '/', ':']) {
            return self.complain("Der neue Name darf keinen Ordner enthalten.");
        }
        let start = cut(old).0;
        let found: Vec<Entry> = sys::find(old).into_iter().filter(|entry| !is_dots(&entry.name) && (!has_wild(old) || !entry.is_folder())).collect();
        if found.is_empty() {
            return self.complain(&sys::message(sys::FILE_NOT_FOUND));
        }
        let mut result = 0;
        for entry in found {
            let goal = if has_wild(new) { renamed(&entry.name, new) } else { new.into() };
            if !sys::rename(&format!("{start}{}", entry.name), &format!("{start}{goal}"), false) {
                result = self.complain("Den Namen gibt es schon, oder die Datei wird gerade benutzt.");
            }
        }
        result
    }

    fn delete(&mut self, rest: &str) -> i32 {
        let (switches, names) = arguments(rest);
        if names.is_empty() {
            return self.usage();
        }
        let has = |name: &str| switches.iter().any(|switch| switch == name);
        let kind = value(&switches, "a").map(wanted);
        let mut result = 0;
        for name in &names {
            let name = bare(name);
            let pattern = if sys::is_folder(name) { sys::join(name, "*") } else { name.into() };
            let (folder, last) = cut(&pattern);
            if (last == "*" || last == "*.*") && !has("/q") && !self.agrees(&format!("{}: Alles darin löschen?", sys::full(&pattern))) {
                continue;
            }
            let mut any = false;
            if !self.sweep(folder, last, kind, has("/f"), has("/s"), has("/p"), &mut any) {
                result = 1;
            }
            // Was es nicht gibt, meldet Windows, zählt es aber nicht als Fehler.
            if !any {
                self.level = 0;
                self.complain(&format!("{} wurde nicht gefunden.", sys::full(&pattern)));
                if sys::attributes(if folder.is_empty() { "." } else { folder }).is_none() {
                    result = 1;
                }
            }
        }
        result
    }
    #[allow(clippy::too_many_arguments)]
    fn sweep(&self, folder: &str, pattern: &str, kind: Option<(u32, u32)>, force: bool, deep: bool, ask: bool, any: &mut bool) -> bool {
        let mut fine = true;
        for entry in sys::find(&format!("{folder}{pattern}")) {
            let fits = match kind {
                Some((with, without)) => entry.attributes & with == with && entry.attributes & without == 0,
                None => entry.attributes & (HIDDEN | SYSTEM) == 0,
            };
            if entry.is_folder() || !fits {
                continue;
            }
            *any = true;
            let path = format!("{folder}{}", entry.name);
            if ask && !self.agrees(&format!("{path} löschen?")) {
                continue;
            }
            if force && entry.attributes & sys::READ_ONLY != 0 {
                sys::set_attributes(&path, entry.attributes & !sys::READ_ONLY);
            }
            if sys::delete(&path) {
                if deep {
                    self.say(&format!("Gelöscht: {}\r\n", sys::full(&path)));
                }
            } else {
                let error = sys::last_error();
                self.say(&format!("{}\r\n", sys::full(&path)));
                self.complain(&sys::message(error));
                fine = false;
            }
        }
        if deep {
            for entry in sys::find(&format!("{folder}*")) {
                if !sys::is_broken() && entry.is_folder() && !is_dots(&entry.name) && entry.attributes & 0x400 == 0 {
                    fine &= self.sweep(&format!("{folder}{}\\", entry.name), pattern, kind, force, deep, ask, any);
                }
            }
        }
        fine
    }
    fn make(&mut self, rest: &str) -> i32 {
        let names = arguments(rest).1;
        if names.is_empty() {
            return self.usage();
        }
        let mut result = 0;
        for name in &names {
            let full = sys::full(bare(name));
            let full = full.trim_end_matches('\\');
            if sys::attributes(full).is_some() {
                result = self.complain(&format!("{} gibt es schon.", bare(name)));
                continue;
            }
            // Auch alle Ordner davor
            for (at, _) in full.match_indices('\\').skip(1) {
                if sys::attributes(&full[..at]).is_none() {
                    sys::make_folder(&full[..at]);
                }
            }
            if !sys::make_folder(full) {
                result = self.failed();
            }
        }
        result
    }
    fn remove(&mut self, rest: &str) -> i32 {
        let (switches, names) = arguments(rest);
        if names.is_empty() {
            return self.usage();
        }
        let has = |name: &str| switches.iter().any(|switch| switch == name);
        let mut result = 0;
        for name in &names {
            let path = bare(name);
            if !sys::is_folder(path) {
                let error = if sys::attributes(path).is_some() { 267 } else { sys::FILE_NOT_FOUND };
                self.complain(&sys::message(error));
                result = error as i32;
                continue;
            }
            if has("/s") {
                if !has("/q") && !self.agrees(&format!("{path}: Alles darin löschen?")) {
                    continue;
                }
                self.clear_out(path);
            }
            if !sys::remove_folder(path) {
                result = sys::last_error() as i32;
                self.failed();
            }
        }
        result
    }
    fn clear_out(&self, folder: &str) {
        for entry in sys::find(&sys::join(folder, "*")) {
            if is_dots(&entry.name) || sys::is_broken() {
                continue;
            }
            let path = sys::join(folder, &entry.name);
            if entry.attributes & sys::READ_ONLY != 0 {
                sys::set_attributes(&path, entry.attributes & !sys::READ_ONLY);
            }
            // Ein Verweis auf einen anderen Ordner geht, der Ordner dahinter bleibt.
            let done = if entry.is_folder() {
                if entry.attributes & 0x400 == 0 {
                    self.clear_out(&path);
                }
                sys::remove_folder(&path)
            } else {
                sys::delete(&path)
            };
            if !done {
                self.complain(&format!("{path}: {}", sys::message(sys::last_error())));
            }
        }
    }

    fn dir(&mut self, rest: &str) -> i32 {
        // Voreinstellungen aus DIRCMD
        let (mut switches, _) = arguments(&sys::env("DIRCMD").unwrap_or_default());
        let (more, mut names) = arguments(rest);
        switches.extend(more);
        let has = |name: &str| switches.iter().any(|switch| switch == name);
        let (with, without) = value(&switches, "a").map_or((0, HIDDEN | SYSTEM), wanted);
        let how = Listing { bare: has("/b"), deep: has("/s"), low: has("/l"), broad: has("/w") || has("/d"), with, without, order: value(&switches, "o").map(String::from) };
        if names.is_empty() {
            names.push(".".into());
        }
        let mut result = 0;
        // Muster aus demselben Ordner kommen in eine Liste.
        let mut places: Vec<(String, Vec<String>)> = Vec::new();
        for name in &names {
            let name = bare(name);
            let full = sys::full(name);
            let (folder, pattern) = if sys::is_folder(name) || name.ends_with('\\') { (full, "*".into()) } else {
                let full = if has_wild(name) || sys::attributes(name).is_some() || !cut(name).1.is_empty() { full } else { sys::full(".") };
                let (folder, last) = cut(&full);
                (String::from(folder), String::from(last))
            };
            match places.last_mut() {
                Some((before, patterns)) if before.trim_end_matches('\\').eq_ignore_ascii_case(folder.trim_end_matches('\\')) => patterns.push(pattern),
                _ => places.push((folder, [pattern].into())),
            }
        }
        for (folder, patterns) in &places {
            if !how.bare {
                self.volume(folder);
            }
            let mut sum = Sum::default();
            let trimmed = if folder.len() > 3 { folder.trim_end_matches('\\') } else { folder };
            let found = self.dir_of(trimmed, patterns, &how, &mut sum);
            if !found {
                if !how.bare && !sys::is_folder(folder) {
                    result = self.complain(&sys::message(sys::PATH_NOT_FOUND));
                    continue;
                }
                result = self.complain("Datei nicht gefunden");
                continue;
            }
            if !how.bare {
                if how.deep {
                    self.say(&format!("\r\n     Anzahl der angezeigten Dateien:\r\n{:>16} Datei(en), {:>14} Bytes\r\n", grouped(sum.files), grouped(sum.bytes)));
                }
                self.say(&format!("{:>16} Verzeichnis(se), {:>14} Bytes frei\r\n", grouped(sum.folders), grouped(sys::free_space(folder))));
            }
        }
        result
    }
    fn dir_of(&self, folder: &str, patterns: &[String], how: &Listing, sum: &mut Sum) -> bool {
        let (mut files, mut bytes, mut found) = (0, 0, false);
        for pattern in patterns {
            let mut all: Vec<Entry> = sys::find(&sys::join(folder, pattern)).into_iter()
                .filter(|entry| entry.attributes & how.with == how.with && entry.attributes & how.without == 0 && !(how.bare && is_dots(&entry.name))).collect();
            if let Some(order) = &how.order {
                sort(&mut all, order);
            }
            found |= !all.is_empty();
            if (!all.is_empty() || !how.deep && sys::is_folder(folder)) && !how.bare {
                self.say(&format!("\r\n Verzeichnis von {folder}\r\n\r\n"));
            }
            let broad = all.iter().map(|entry| entry.name.chars().count() + 2 * usize::from(entry.is_folder())).max().unwrap_or(0) + 3;
            let columns = (80 / broad).max(1);
            for (at, entry) in all.iter().enumerate() {
                if sys::is_broken() {
                    return found;
                }
                let name = if how.low { entry.name.to_lowercase() } else { entry.name.clone() };
                if entry.is_folder() {
                    sum.folders += 1;
                } else {
                    (files, bytes) = (files + 1, bytes + entry.size);
                }
                let moment = sys::moment(entry.written).replace(' ', "  ");
                self.say(&if how.bare && how.deep {
                    format!("{}\r\n", sys::join(folder, &name))
                } else if how.bare {
                    format!("{name}\r\n")
                } else if how.broad {
                    let name = if entry.is_folder() { format!("[{name}]") } else { name };
                    match (at + 1) % columns {
                        0 => format!("{name}\r\n"),
                        _ => format!("{name:broad$}{}", if at + 1 == all.len() { "\r\n" } else { "" }),
                    }
                } else if entry.is_folder() {
                    format!("{moment}    {} {name}\r\n", if entry.attributes & 0x400 != 0 { "<JUNCTION>    " } else { "<DIR>         " })
                } else {
                    format!("{moment}  {:>16} {name}\r\n", grouped(entry.size))
                });
            }
        }
        if found && !how.bare {
            self.say(&format!("{:>16} Datei(en), {:>14} Bytes\r\n", grouped(files), grouped(bytes)));
        }
        (sum.files, sum.bytes) = (sum.files + files, sum.bytes + bytes);
        if how.deep {
            let mut folders: Vec<Entry> = sys::find(&sys::join(folder, "*")).into_iter()
                .filter(|entry| entry.is_folder() && !is_dots(&entry.name) && entry.attributes & (0x400 | how.without & !sys::FOLDER) == 0).collect();
            if let Some(order) = &how.order {
                sort(&mut folders, order);
            }
            for entry in folders {
                found |= self.dir_of(&sys::join(folder, &entry.name), patterns, how, sum);
            }
        }
        found
    }
}
/// Reihenfolge von `/o`: N Name, E Endung, S Größe, D Zeit, G Ordner zuerst, `-` umgekehrt
fn sort(all: &mut [Entry], order: &str) {
    let ending = |entry: &Entry| entry.name.rfind('.').map_or(String::new(), |at| entry.name[at..].to_lowercase());
    all.sort_by(|a, b| {
        let mut back = false;
        for c in if order.is_empty() { "gn" } else { order }.chars() {
            let how = match c {
                '-' => {
                    back = true;
                    continue;
                }
                'n' => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                'e' => ending(a).cmp(&ending(b)),
                's' => a.size.cmp(&b.size),
                'd' => a.written.cmp(&b.written),
                'g' => b.is_folder().cmp(&a.is_folder()),
                _ => core::cmp::Ordering::Equal,
            };
            if how.is_ne() {
                return if back { how.reverse() } else { how };
            }
            back = false;
        }
        core::cmp::Ordering::Equal
    });
}
