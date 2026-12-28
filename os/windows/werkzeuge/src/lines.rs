// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was mit Zeilen arbeitet: find, findstr, sort, more
use crate::{sys, tool::{complain, fail, matches, say, Word, Work}};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Dateien zu einem Namen oder Muster, mit dem Ordner davor
fn files(name: &str) -> Vec<String> {
    if !name.contains(['*', '?']) {
        return [name.into()].into();
    }
    let start = &name[..name.rfind(['\\', '/', ':']).map_or(0, |at| at + 1)];
    sys::find(name).into_iter().filter(|entry| !entry.is_folder()).map(|entry| format!("{start}{}", entry.name)).collect()
}
/// Gibt jede Zeile weiter, mit ihrem Ende. `false` heißt genug.
fn each_line(handle: u64, mut work: impl FnMut(&[u8]) -> bool) {
    let (mut rest, mut piece) = (Vec::new(), alloc::vec![0u8; 65536]);
    loop {
        let used = sys::read(handle, &mut piece);
        rest.extend_from_slice(&piece[..used]);
        let end = if used == 0 { rest.len() } else { rest.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1) };
        if !rest[..end].split_inclusive(|&byte| byte == b'\n').all(&mut work) || used == 0 {
            return;
        }
        rest.drain(..end);
    }
}
fn without_end(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}
/// Sammelt die Ausgabe und schreibt sie in großen Stücken.
struct Out(String);
impl Out {
    fn add(&mut self, text: &str) -> bool {
        self.0 += text;
        self.0.len() < 16384 || self.flush()
    }
    fn flush(&mut self) -> bool {
        say(&core::mem::take(&mut self.0))
    }
}

pub fn find(words: &[Word]) -> Work {
    let (mut fold, mut without, mut count, mut number) = (false, false, false, false);
    let (mut wanted, mut names) = (None, Vec::new());
    for word in words {
        match word.switch() {
            Some(switches) => {
                for switch in switches.split('/') {
                    match switch {
                        "i" => fold = true,
                        "v" => without = true,
                        "c" => count = true,
                        "n" => number = true,
                        "off" | "offline" => {}
                        _ => return None,
                    }
                }
            }
            None if wanted.is_none() => wanted = Some(if fold { word.text.to_lowercase() } else { word.text.clone() }),
            None => names.push(&word.text),
        }
    }
    let mut wanted = wanted?;
    if fold {
        wanted = wanted.to_lowercase();
    }
    let search = |handle: u64| {
        let (mut out, mut found, mut at) = (Out(String::new()), 0, 0);
        each_line(handle, |line| {
            at += 1;
            let line = sys::decode(without_end(line));
            // Ein leerer Text steht wie bei Windows nirgends.
            let has = !wanted.is_empty() && if fold { line.to_lowercase().contains(&wanted) } else { line.contains(&wanted) };
            if has == without {
                return true;
            }
            found += 1;
            count || out.add(&if number { format!("[{at}]{line}\r\n") } else { format!("{line}\r\n") })
        });
        out.flush();
        found
    };
    let mut all = 0;
    if names.is_empty() {
        all = search(sys::standard(0));
        if count {
            say(&format!("{all}\r\n"));
        }
    }
    for name in names {
        let found = files(name);
        if found.is_empty() {
            complain(&format!("{} wurde nicht gefunden.", name.to_uppercase()));
        }
        for path in found {
            let Ok(handle) = sys::open(&path, sys::Open::Read) else {
                complain(&format!("{} wurde nicht gefunden.", path.to_uppercase()));
                continue;
            };
            say(&format!("\r\n---------- {}{}", path.to_uppercase(), if count { "" } else { "\r\n" }));
            let found = search(handle);
            sys::close(handle);
            if count {
                say(&format!(": {found}\r\n"));
            }
            all += found;
        }
    }
    Some(i32::from(all == 0))
}

/// Reihenfolge, nach der `findstr` Bereiche wie `[a-z]` auslegt: aAbBcC. Deshalb enthält `[a-z]` auch fast alle großen.
fn order(c: char) -> (u8, char, bool) {
    let class = if c.is_alphabetic() { 2 } else { u8::from(c.is_ascii_digit()) };
    (class, c.to_lowercase().next().unwrap_or(c), c.is_uppercase())
}
/// Teil eines Musters von `findstr`
enum Part {
    Any,
    One(char),
    /// Eines davon oder, mit `true`, keines davon
    Of(bool, Vec<(char, char)>),
    Start,
    End,
    WordStart,
    WordEnd,
}
struct Pattern(Vec<(Part, bool)>);
impl Pattern {
    fn literal(text: &str) -> Self {
        Pattern(text.chars().map(|c| (Part::One(c), false)).collect())
    }
    fn read(text: &str) -> Self {
        let signs: Vec<char> = text.chars().collect();
        let (mut parts, mut at) = (Vec::new(), 0);
        while at < signs.len() {
            let c = signs[at];
            at += 1;
            let part = match c {
                '.' => Part::Any,
                '^' if parts.is_empty() => Part::Start,
                '$' if at == signs.len() => Part::End,
                '[' => match signs[at..].iter().skip(1).position(|&c| c == ']') {
                    Some(length) => {
                        let inner = &signs[at..at + length + 1];
                        at += length + 2;
                        let (not, inner) = inner.strip_prefix(&['^']).map_or((false, inner), |inner| (true, inner));
                        let (mut ranges, mut i) = (Vec::new(), 0);
                        while i < inner.len() {
                            if inner.get(i + 1) == Some(&'-') && i + 2 < inner.len() {
                                ranges.push((inner[i], inner[i + 2]));
                                i += 3;
                            } else {
                                ranges.push((inner[i], inner[i]));
                                i += 1;
                            }
                        }
                        Part::Of(not, ranges)
                    }
                    None => Part::One(c),
                },
                '\\' if at < signs.len() => {
                    at += 1;
                    match signs[at - 1] {
                        '<' => Part::WordStart,
                        '>' => Part::WordEnd,
                        c => Part::One(c),
                    }
                }
                c => Part::One(c),
            };
            let repeated = signs.get(at) == Some(&'*');
            at += usize::from(repeated);
            parts.push((part, repeated));
        }
        Pattern(parts)
    }
    /// Am Ende der Zeile steht ein `\r`. Fehlt es, passt kein Ende, wie bei Windows.
    fn fits(parts: &[(Part, bool)], line: &[char], at: usize, whole: bool) -> bool {
        let at_end = |at: usize| line.get(at) == Some(&'\r') && at + 1 == line.len();
        let Some(((part, repeated), rest)) = parts.split_first() else { return !whole || at_end(at) };
        let is_word = |at: Option<usize>| at.and_then(|at| line.get(at)).is_some_and(|c| c.is_alphanumeric() || *c == '_');
        let one = |at: usize| line.get(at).is_some_and(|&c| !at_end(at) && match part {
            Part::Any => true,
            Part::One(wanted) => c == *wanted,
            Part::Of(not, ranges) => ranges.iter().any(|&(from, to)| (order(from)..=order(to)).contains(&order(c))) != *not,
            _ => false,
        });
        match part {
            Part::Start => at == 0 && Self::fits(rest, line, at, whole),
            Part::End => at_end(at) && Self::fits(rest, line, at, whole),
            Part::WordStart => !is_word(at.checked_sub(1)) && is_word(Some(at)) && Self::fits(rest, line, at, whole),
            Part::WordEnd => is_word(at.checked_sub(1)) && !is_word(Some(at)) && Self::fits(rest, line, at, whole),
            _ if *repeated => {
                let mut end = at;
                while one(end) {
                    end += 1;
                }
                (at..=end).rev().any(|at| Self::fits(rest, line, at, whole))
            }
            _ => one(at) && Self::fits(rest, line, at + 1, whole),
        }
    }
    fn found(&self, line: &[char], begin: bool, end: bool) -> bool {
        (0..=if begin { 0 } else { line.len() }).any(|at| Self::fits(&self.0, line, at, end))
    }
}

/// Alle Dateien zu einem Muster, auch in den Ordnern darunter
fn deep(folder: &str, pattern: &str, all: &mut Vec<String>) {
    for entry in sys::find(&format!("{folder}*")) {
        if entry.is_folder() && entry.name != "." && entry.name != ".." && entry.attributes & 0x400 == 0 {
            deep(&format!("{folder}{}\\", entry.name), pattern, all);
        } else if !entry.is_folder() && matches(&entry.name, pattern) {
            all.push(format!("{folder}{}", entry.name));
        }
    }
}
pub fn findstr(words: &[Word]) -> Work {
    let (mut begin, mut end, mut plain, mut regular, mut below, mut fold, mut whole, mut without, mut number, mut only, mut offset) =
        (false, false, false, false, false, false, false, false, false, false, false);
    let (mut texts, mut names): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    let mut given = false;
    let (mut whole_text, mut lists) = (false, Vec::new());
    for word in words {
        let Some(switch) = word.text.strip_prefix(['/', '-']).filter(|_| !word.quoted || !given && word.text.len() > 2 && word.text[2..].starts_with(':')) else {
            if given {
                names.push(word.text.clone());
            } else {
                texts.extend(word.text.split(' ').filter(|text| !text.is_empty()).map(String::from));
                given = true;
            }
            continue;
        };
        if let Some((name, value)) = switch.split_once(':') {
            match &name.to_lowercase()[..] {
                "c" if value.is_empty() => return fail("Nach /c: fehlt der Text.", 2),
                "c" => {
                    texts.push(value.into());
                    (given, whole_text) = (true, true);
                }
                "g" => {
                    let Ok(bytes) = sys::read_file(value) else { return fail(&format!("{value} lässt sich nicht öffnen."), 2) };
                    texts.extend(sys::decode(&bytes).lines().map(String::from));
                    given = true;
                }
                "f" => {
                    let Ok(bytes) = sys::read_file(value) else { return fail(&format!("{value} lässt sich nicht öffnen."), 2) };
                    lists.extend(sys::decode(&bytes).lines().map(String::from));
                }
                "a" | "d" => {}
                _ => return None,
            }
            continue;
        }
        for c in switch.to_lowercase().chars() {
            match c {
                'b' => begin = true,
                'e' => end = true,
                'l' => plain = true,
                'r' => regular = true,
                's' => below = true,
                'i' => fold = true,
                'x' => whole = true,
                'v' => without = true,
                'n' => number = true,
                'm' => only = true,
                'o' => offset = true,
                'p' | '/' => {}
                _ => return None,
            }
        }
    }
    if !given {
        return None;
    }
    // Ohne `/l` und `/r` entscheidet das erste Muster, ob alle nur Text sind.
    let plain = plain || !regular && !texts.first().is_some_and(|text| text.contains(['.', '*', '^', '$', '[', ']']) || text.contains("\\<") || text.contains("\\>"));
    let patterns: Vec<Pattern> = texts.iter().map(|text| {
        let text = if fold { text.to_lowercase() } else { text.clone() };
        if plain || whole_text && !regular { Pattern::literal(&text) } else { Pattern::read(&text) }
    }).collect();
    names.extend(lists);
    let several = below || names.len() > 1 || names.iter().any(|name| name.contains(['*', '?']));
    let mut some = false;
    let mut search = |handle: u64, name: Option<&str>| {
        let (mut out, mut at, mut place) = (Out(String::new()), 0u64, 0u64);
        each_line(handle, |line| {
            (at, place) = (at + 1, place + line.len() as u64);
            let text = sys::decode(line);
            let inner = text.strip_suffix('\n').unwrap_or(&text);
            let signs: Vec<char> = if fold { inner.to_lowercase().chars().collect() } else { inner.chars().collect() };
            if patterns.iter().any(|pattern| pattern.found(&signs, begin || whole, end || whole)) == without {
                return true;
            }
            some = true;
            if only {
                out.add(&format!("{}\r\n", name.unwrap_or("")));
                return false;
            }
            let mut start = name.filter(|_| several).map_or(String::new(), |name| format!("{name}:"));
            if number {
                start += &format!("{at}:");
            }
            if offset {
                start += &format!("{}:", place - line.len() as u64);
            }
            out.add(&start) && out.add(&text)
        });
        out.flush();
    };
    if names.is_empty() {
        search(sys::standard(0), None);
    }
    for name in &names {
        let mut found = Vec::new();
        if below {
            let (folder, pattern) = name.split_at(name.rfind(['\\', '/', ':']).map_or(0, |at| at + 1));
            deep(folder, pattern, &mut found);
        } else {
            found = files(name);
        }
        if found.is_empty() {
            complain(&format!("{name} lässt sich nicht öffnen."));
        }
        for path in found {
            match sys::open(&path, sys::Open::Read) {
                Ok(handle) => {
                    search(handle, Some(&path));
                    sys::close(handle);
                }
                Err(_) => complain(&format!("{path} lässt sich nicht öffnen.")),
            }
        }
    }
    Some(i32::from(!some))
}

pub fn sort(words: &[Word]) -> Work {
    let (mut back, mut column, mut unique, mut source, mut target) = (false, 0, false, None, None);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.switch().as_deref() {
            Some(switch) if switch.starts_with('+') => column = switch[1..].parse::<usize>().ok().filter(|&column| column > 0)? - 1,
            Some("o" | "output") => target = Some(&words.next()?.text),
            // Speicher, Zeilenlänge, Sprache und Ordner für Zwischenstände braucht es hier nicht.
            Some("m" | "memory" | "rec" | "record_maximum" | "l" | "locale" | "t" | "temporary") => _ = words.next()?,
            Some("unique" | "uniq") => unique = true,
            Some("c" | "case_sensitive") => {}
            Some(switch) if !switch.is_empty() && "reverse".starts_with(switch) => back = true,
            Some(_) => return None,
            None if source.is_none() => source = Some(&word.text),
            None => return None,
        }
    }
    let bytes = match source {
        Some(name) => match sys::read_file(name) {
            Ok(bytes) => bytes,
            Err(error) => return fail(&format!("{name}: {}", sys::message(error)), 1),
        },
        None => sys::read_rest(sys::standard(0)),
    };
    let text = sys::decode(&bytes);
    let mut lines: Vec<(String, &str)> = text.split_inclusive('\n').map(|line| line.trim_end_matches(['\r', '\n']))
        .map(|line| (line.chars().skip(column).collect::<String>().to_lowercase(), line)).collect();
    // Bei Gleichstand zählt die ganze Zeile. Ganz gleiche behalten ihre Reihenfolge, umgekehrt auch.
    let order = |a: &(String, &str), b: &(String, &str)| a.0.cmp(&b.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    lines.sort_by(|a, b| if back { order(b, a) } else { order(a, b) });
    if unique {
        lines.dedup_by(|a, b| a.0 == b.0);
    }
    let mut all = String::new();
    lines.iter().for_each(|(_, line)| {
        all += line;
        all += "\r\n";
    });
    match target {
        None => _ = say(&all),
        Some(name) => match sys::open(name, sys::Open::Write) {
            Ok(handle) => {
                sys::write_all(handle, all.as_bytes());
                sys::close(handle);
            }
            Err(error) => return fail(&format!("{name}: {}", sys::message(error)), 1),
        },
    }
    Some(0)
}

pub fn more(words: &[Word]) -> Work {
    let (mut skip, mut names) = (0, Vec::new());
    for word in words {
        match (word.text.strip_prefix('+').and_then(|number| number.parse::<usize>().ok()), word.switch()) {
            (Some(number), _) => skip = number,
            (_, Some(_)) => {}
            _ => names.extend(files(&word.text)),
        }
    }
    // An der Konsole hält es nach jeder Seite an. Kommt der Text selbst von dort, kann niemand weiterblättern.
    let pages = sys::is_console(sys::standard(1)) && sys::is_console(sys::standard(0));
    let mut left = 28;
    let mut show = |handle: u64| {
        let mut at = 0;
        each_line(handle, |line| {
            at += 1;
            if at <= skip {
                return true;
            }
            if pages && left == 0 {
                say("-- Weiter mit der Eingabetaste, q beendet --");
                left = 28;
                if sys::read_line().line().is_none_or(|line| line.trim().eq_ignore_ascii_case("q")) {
                    return false;
                }
            }
            left -= i32::from(pages);
            say(&sys::decode(line)) && (line.ends_with(b"\n") || say("\r\n"))
        });
    };
    if names.is_empty() {
        show(sys::standard(0));
        say("\r\n");
    }
    for name in names {
        match sys::open(&name, sys::Open::Read) {
            Ok(handle) => {
                show(handle);
                sys::close(handle);
            }
            Err(error) => return fail(&format!("{}: {}", name.to_string(), sys::message(error)), 1),
        }
    }
    Some(0)
}
