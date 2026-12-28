// SPDX-License-Identifier: GPL-2.0-or-later
//! `for` in all seinen Formen
use crate::{parse::{is_gap, For, Node, Over}, shell::{words, Shell}, sys, text::bare};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};

/// Einstellungen von `for /f`
struct Cut {
    end: Option<char>,
    skip: usize,
    marks: String,
    /// Nummern der gewünschten Teile ab 1
    parts: Vec<usize>,
    /// Alles danach am Stück
    rest: bool,
    back: bool,
}
fn number(text: &str) -> Option<usize> {
    crate::math::number(text).ok().and_then(|number| usize::try_from(number).ok())
}
impl Cut {
    fn read(options: &str) -> Option<Self> {
        let mut cut = Cut { end: Some(';'), skip: 0, marks: " \t".into(), parts: vec![1], rest: false, back: false };
        let mut left = bare(options);
        loop {
            left = left.trim_start();
            if left.is_empty() {
                return Some(cut);
            }
            let low = left.to_ascii_lowercase();
            if low.starts_with("usebackq") {
                cut.back = true;
                left = &left[8..];
            } else if low.starts_with("eol=") {
                cut.end = left[4..].chars().next();
                left = &left[4 + cut.end.map_or(0, char::len_utf8)..];
            } else if low.starts_with("delims=") {
                left = &left[7..];
                // Ein Leerzeichen gehört nur ganz am Ende dazu.
                let end = left.find(' ').filter(|&at| !left[at..].trim().is_empty()).unwrap_or(left.len());
                cut.marks = left[..end].into();
                left = &left[end..];
            } else if low.starts_with("skip=") || low.starts_with("tokens=") {
                let value = low.split_once('=')?.1.split(' ').next()?;
                // Nach dem Stern darf es ohne Leerzeichen weitergehen.
                let value = value.find('*').map_or(value, |star| &value[..=star]);
                left = &left[low.find('=')? + 1 + value.len()..];
                if low.starts_with("skip=") {
                    cut.skip = number(value).filter(|&skip| skip > 0)?;
                    continue;
                }
                let value = match value.strip_suffix('*') {
                    Some(value) => {
                        cut.rest = true;
                        value.trim_end_matches(',')
                    }
                    None => value,
                };
                cut.parts.clear();
                for part in value.split(',').filter(|part| !part.is_empty()) {
                    let (from, to) = part.split_once('-').unwrap_or((part, part));
                    let (from, to) = (number(from).filter(|&from| from > 0)?, number(to)?);
                    cut.parts.extend(from..=to.min(31));
                }
                cut.parts.sort_unstable();
                cut.parts.dedup();
            } else {
                return None;
            }
        }
    }
    /// Teile einer Zeile. `None`: Sie zählt nicht.
    fn cut(&self, line: &str) -> Option<Vec<String>> {
        let is_mark = |c: char| self.marks.contains(c);
        let line = line.trim_start_matches(is_mark);
        if line.is_empty() || self.end.is_some_and(|end| line.starts_with(end)) {
            return None;
        }
        let (mut left, mut at, mut parts) = (line, 0, Vec::new());
        let last = self.parts.last().copied().unwrap_or(0);
        let mut some = false;
        while at < last && !left.is_empty() {
            at += 1;
            let end = left.find(is_mark).unwrap_or(left.len());
            if self.parts.contains(&at) {
                parts.push(left[..end].into());
                some = true;
            }
            left = left[end..].trim_start_matches(is_mark);
        }
        some |= self.rest && !left.is_empty();
        parts.resize(self.parts.len(), String::new());
        if self.rest {
            parts.push(left.into());
        }
        some.then_some(parts)
    }
}

impl Shell {
    fn once(&mut self, name: char, values: Vec<String>, body: &Node) -> bool {
        let depth = self.loops.len();
        self.loops.extend(values.into_iter().enumerate().filter_map(|(at, value)| Some((char::from_u32(name as u32 + at as u32)?, value))));
        if self.in_script() {
            self.announce(body, true);
        }
        self.execute(body);
        self.loops.truncate(depth);
        !self.stop && !self.cancel && self.leave.is_none() && !sys::is_broken()
    }
    pub fn repeat(&mut self, found: &For) {
        let set = self.filled(&found.set);
        let options = self.filled(&found.options);
        match found.over {
            Over::Numbers => {
                let numbers: Vec<i32> = words(&set).iter().map(|word| crate::math::number(word).unwrap_or(0)).collect();
                let [mut at, step, end] = [0, 1, 2].map(|index| i64::from(numbers.get(index).copied().unwrap_or(0)));
                while if step < 0 { at >= end } else { at <= end } {
                    if !self.once(found.name, vec![at.to_string()], &found.body) {
                        break;
                    }
                    at += step;
                }
            }
            Over::Lines => self.lines(found, set.trim(), &options),
            Over::Items | Over::Folders => {
                self.items(found, "", &set);
            }
            Over::Tree | Over::TreeFolders => {
                let root = if options.is_empty() { sys::folder() } else { sys::full(bare(&options)) };
                self.tree(found, &root, &set);
            }
        }
    }
    fn tree(&mut self, found: &For, folder: &str, set: &str) -> bool {
        let folders: Vec<String> = sys::find(&sys::join(folder, "*")).into_iter().filter(|entry| entry.is_folder() && entry.name != "." && entry.name != "..")
            .map(|entry| entry.name).collect();
        self.items(found, folder, set) && folders.iter().all(|name| self.tree(found, &sys::join(folder, name), set))
    }
    /// Falsch: Die Schleife soll aufhören.
    fn items(&mut self, found: &For, folder: &str, set: &str) -> bool {
        let only_folders = matches!(found.over, Over::Folders | Over::TreeFolders);
        for item in words(set) {
            let path = if folder.is_empty() { item.clone() } else { sys::join(folder, bare(&item)) };
            if !item.contains(['*', '?']) {
                let quoted = !folder.is_empty() && item.starts_with('"');
                if !self.once(found.name, vec![if quoted { format!("\"{path}\"") } else { path }], &found.body) {
                    return false;
                }
                continue;
            }
            let path = bare(&path);
            let start = &path[..path.rfind(['\\', '/', ':']).map_or(0, |at| at + 1)];
            for entry in sys::find(path) {
                let hidden = entry.attributes & (sys::HIDDEN | sys::SYSTEM) != 0;
                if entry.is_folder() != only_folders || entry.name == "." || entry.name == ".." || hidden && !only_folders {
                    continue;
                }
                if !self.once(found.name, vec![format!("{start}{}", entry.name)], &found.body) {
                    return false;
                }
            }
        }
        true
    }
    fn lines(&mut self, found: &For, set: &str, options: &str) {
        let Some(cut) = Cut::read(options) else {
            self.complain(&format!("Diese Einstellungen für \"for /f\" stimmen nicht: {options}"));
            (self.level, self.result) = (1, 1);
            return;
        };
        let inner = |quote: char| set.strip_prefix(quote).map(|rest| rest.strip_suffix(quote).unwrap_or(rest));
        let (command, given) = if cut.back { (inner('`'), inner('\'')) } else { (inner('\''), inner('"')) };
        let mut texts = Vec::new();
        if let Some(command) = command {
            texts.push(sys::decode(&self.output_of(command)));
        } else if let Some(given) = given {
            texts.push(given.into());
        } else {
            for name in words(set) {
                match sys::read_file(bare(&name)) {
                    Ok(bytes) => texts.push(match bytes.strip_prefix(&[0xff, 0xfe]) {
                        Some(units) => String::from_utf16_lossy(&units.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect::<Vec<_>>()),
                        None => sys::decode(&bytes),
                    }),
                    Err(_) => {
                        self.complain(&format!("Die Datei \"{}\" lässt sich nicht lesen.", bare(&name)));
                        (self.level, self.result) = (1, 1);
                        return;
                    }
                }
            }
        }
        for text in texts {
            for line in text.split('\n').skip(cut.skip).map(|line| line.trim_end_matches('\r')) {
                if let Some(parts) = cut.cut(line) {
                    if !self.once(found.name, parts, &found.body) {
                        return;
                    }
                }
            }
        }
    }
    /// Führt einen Befehl in einer eigenen Eingabezeile aus und liefert, was er schreibt.
    fn output_of(&mut self, command: &str) -> Vec<u8> {
        let Some((read, write)) = sys::pipe() else { return Vec::new() };
        let (read, old) = (sys::private(read), sys::standard(1));
        sys::set_standard(1, write);
        let own = sys::own_path();
        let started = sys::start(Some(&own), &format!("\"{own}\" /c {}", command.trim_start_matches(is_gap)), None, 0, None);
        sys::set_standard(1, old);
        sys::close(write);
        let output = sys::read_rest(read);
        sys::close(read);
        match started {
            Ok(process) => {
                sys::wait(process);
            }
            Err(error) => {
                self.complain(&sys::message(error));
            }
        }
        output
    }
}
