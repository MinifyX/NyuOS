// SPDX-License-Identifier: GPL-2.0-or-later
//! Ersetzt Variablen: `%NAME%`, `%1`, `%~dp0`, `!NAME!` und die von `for`, auch mit Ausschnitt und Ersetzung.
use crate::sys;
use alloc::{format, string::String, vec::Vec};

/// Woher die Werte kommen
pub trait Names {
    fn value(&self, name: &str) -> Option<String>;
    /// `%0` bis `%9`. `None`: Es läuft kein Skript.
    fn argument(&self, number: usize) -> Option<String>;
    /// `%*`
    fn arguments(&self) -> Option<String>;
    /// Pfad des laufenden Skripts
    fn script(&self) -> Option<String>;
}

fn fold(text: &[char]) -> Vec<char> {
    text.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect()
}
fn number(text: &str) -> (i64, &str) {
    let text = text.trim_start();
    let (negative, digits) = text.strip_prefix('-').map_or((false, text.strip_prefix('+').unwrap_or(text)), |rest| (true, rest));
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let value = digits[..end].parse::<i64>().unwrap_or(0);
    (if negative { -value } else { value }, &digits[end..])
}
/// Was hinter dem Doppelpunkt steht: `~2,3` oder `alt=neu`
fn modified(value: &str, how: &str) -> String {
    let value: Vec<char> = value.chars().collect();
    let length = value.len() as i64;
    if let Some(how) = how.strip_prefix('~') {
        let (start, rest) = number(how);
        let start = if start < 0 { (length + start).max(0) } else { start.min(length) };
        let end = match rest.trim_start().strip_prefix(',') {
            Some(rest) => {
                let (count, _) = number(rest);
                if count < 0 { length + count } else { start.saturating_add(count) }
            }
            None => length,
        };
        return value[start as usize..end.clamp(start, length) as usize].iter().collect();
    }
    let Some((old, new)) = how.split_once('=') else { return value.into_iter().collect() };
    let (all_before, old) = old.strip_prefix('*').map_or((false, old), |old| (true, old));
    let old = fold(&old.chars().collect::<Vec<_>>());
    if old.is_empty() {
        return value.into_iter().collect();
    }
    let low = fold(&value);
    let (mut result, mut at) = (String::new(), 0);
    while at < value.len() {
        if low[at..].starts_with(&old) {
            if all_before {
                return format!("{new}{}", value[at + old.len()..].iter().collect::<String>());
            }
            result.push_str(new);
            at += old.len();
        } else {
            result.push(value[at]);
            at += 1;
        }
    }
    result
}

/// Zeichen hinter `~`, die etwas bedeuten
fn is_modifier(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'f' | 'd' | 'p' | 'n' | 'x' | 's' | 'a' | 't' | 'z')
}
/// Ohne Anführungszeichen
pub fn bare(text: &str) -> &str {
    let text = text.strip_prefix('"').unwrap_or(text);
    text.strip_suffix('"').unwrap_or(text)
}
/// Wendet `~dpnx…` an. `search` sind die Ordner von `$PATH:`.
fn of_file(value: &str, how: &str, search: Option<&str>) -> String {
    let mut value = String::from(bare(value));
    let how = how.to_ascii_lowercase();
    if let Some(folders) = search {
        match folders.split(';').filter(|folder| !folder.is_empty()).map(|folder| sys::join(folder, &value)).find(|path| sys::attributes(path).is_some()) {
            Some(path) => value = path,
            None => return String::new(),
        }
    }
    if how.is_empty() || value.is_empty() {
        return value;
    }
    let full = sys::full(&value);
    let found = sys::find(&full).into_iter().next().filter(|_| !full.contains(['*', '?']));
    let (drive, rest) = full.split_at(full.find(':').map_or(0, |at| at + 1));
    let cut = rest.rfind('\\').map_or(0, |at| at + 1);
    let (folder, last) = rest.split_at(cut);
    // Der Name so, wie er auf dem Laufwerk steht
    let last = found.as_ref().map_or(last, |found| &found.name);
    let dot = last.rfind('.').unwrap_or(last.len());
    let mut parts = Vec::new();
    let has = |c: char| how.contains(c);
    if has('a') {
        parts.extend(found.as_ref().map(|found| sys::marks(found.attributes)));
    }
    if has('t') {
        parts.extend(found.as_ref().map(|found| sys::moment(found.written)));
    }
    if has('z') {
        parts.extend(found.as_ref().map(|found| format!("{}", found.size)));
    }
    let all = has('f') || !how.contains(['d', 'p', 'n', 'x']) && has('s');
    let mut path = String::new();
    for (wanted, part) in [('d', drive), ('p', folder), ('n', &last[..dot]), ('x', &last[dot..])] {
        if all || has(wanted) {
            path.push_str(part);
        }
    }
    if !path.is_empty() {
        parts.push(path);
    }
    parts.join(" ")
}
/// Liest ab `~` die Angaben bis zum Namen, für den `known` einen Wert kennt. Liefert den fertigen Text und wo es weitergeht.
fn tilde(line: &[char], mut at: usize, names: &dyn Names, known: &dyn Fn(char) -> Option<String>) -> Option<(String, usize)> {
    let start = at;
    while line.get(at).is_some_and(|&c| is_modifier(c)) {
        at += 1;
    }
    if line.get(at) == Some(&'$') {
        let colon = line[at..].iter().position(|&c| c == ':')? + at;
        let folders = names.value(&line[at + 1..colon].iter().collect::<String>()).unwrap_or_default();
        let value = known(*line.get(colon + 1)?)?;
        return Some((of_file(&value, &line[start..at].iter().collect::<String>(), Some(&folders)), colon + 2));
    }
    // Der Name kann selbst wie eine Angabe aussehen.
    (start..=at).rev().find_map(|at| {
        let mut value = known(*line.get(at)?)?;
        // `%0` ist so geschrieben wie beim Aufruf, `%~f0` immer das Skript.
        if line[at] == '0' && at > start {
            value = names.script().unwrap_or(value);
        }
        Some((of_file(&value, &line[start..at].iter().collect::<String>(), None), at + 1))
    })
}

/// Ersetzt alles in `%`. In einem Skript verschwindet Unbekanntes, an der Eingabezeile bleibt es stehen.
pub fn percent(line: &str, names: &dyn Names) -> String {
    let batch = names.arguments().is_some();
    let line: Vec<char> = line.chars().collect();
    let (mut result, mut at) = (String::new(), 0);
    while at < line.len() {
        if line[at] != '%' {
            result.push(line[at]);
            at += 1;
            continue;
        }
        at += 1;
        if batch {
            match line.get(at) {
                Some('%') => {
                    result.push('%');
                    at += 1;
                    continue;
                }
                Some('*') => {
                    result.push_str(&names.arguments().unwrap_or_default());
                    at += 1;
                    continue;
                }
                Some(c) if c.is_ascii_digit() => {
                    result.push_str(&names.argument(c.to_digit(10).unwrap_or(0) as usize).unwrap_or_default());
                    at += 1;
                    continue;
                }
                Some('~') => {
                    let known = |c: char| c.to_digit(10).and_then(|digit| names.argument(digit as usize));
                    if let Some((text, next)) = tilde(&line, at + 1, names, &known) {
                        result.push_str(&text);
                        at = next;
                        continue;
                    }
                }
                _ => {}
            }
        }
        let rest = &line[at..];
        let Some(end) = rest.iter().position(|&c| c == '%') else {
            if !batch {
                result.push('%');
            }
            continue;
        };
        let colon = rest[..end].iter().position(|&c| c == ':').filter(|&colon| colon + 1 < end);
        let name: String = rest[..colon.unwrap_or(end)].iter().collect();
        match (names.value(&name).filter(|_| !name.is_empty()), colon) {
            (Some(value), Some(colon)) => {
                result.push_str(&modified(&value, &rest[colon + 1..end].iter().collect::<String>()));
                at += end + 1;
            }
            (Some(value), None) => {
                result.push_str(&value);
                at += end + 1;
            }
            // Was nach dem Doppelpunkt kommt, bleibt stehen.
            (None, Some(colon)) if batch => at += colon + 1,
            (None, None) if batch => at += end + 1,
            _ => result.push('%'),
        }
    }
    result
}

/// Setzt die Variablen von `for` ein.
pub fn looped(text: &str, variables: &[(char, String)], names: &dyn Names) -> String {
    if variables.is_empty() || !text.contains('%') {
        return text.into();
    }
    let known = |c: char| variables.iter().rev().find(|(name, _)| *name == c).map(|(_, value)| value.clone());
    let line: Vec<char> = text.chars().collect();
    let (mut result, mut at) = (String::new(), 0);
    while at < line.len() {
        if line[at] == '%' {
            let found = match line.get(at + 1) {
                Some('~') => tilde(&line, at + 2, names, &known),
                Some(&c) => known(c).map(|value| (value, at + 2)),
                None => None,
            };
            if let Some((value, next)) = found {
                result.push_str(&value);
                at = next;
                continue;
            }
        }
        result.push(line[at]);
        at += 1;
    }
    result
}

/// Setzt ein, was in `!` steht. Gibt es darin ein `!`, gilt auch `^` noch einmal.
pub fn delayed(text: &str, names: &dyn Names) -> String {
    if !text.contains('!') {
        return text.into();
    }
    let line: Vec<char> = text.chars().collect();
    let (mut result, mut at) = (String::new(), 0);
    while at < line.len() {
        match line[at] {
            '^' => {
                at += 1;
                result.extend(line.get(at));
                at += 1;
            }
            '!' => {
                at += 1;
                let rest = &line[at..];
                let Some(end) = rest.iter().position(|&c| c == '!') else { continue };
                let colon = rest[..end].iter().position(|&c| c == ':').filter(|&colon| colon + 1 < end);
                let name: String = rest[..colon.unwrap_or(end)].iter().collect();
                match (names.value(&name).filter(|_| !name.is_empty()), colon) {
                    (Some(value), Some(colon)) => result.push_str(&modified(&value, &rest[colon + 1..end].iter().collect::<String>())),
                    (Some(value), None) => result.push_str(&value),
                    (None, Some(colon)) => {
                        at += colon + 1;
                        continue;
                    }
                    (None, None) => {}
                }
                at += end + 1;
            }
            c => {
                result.push(c);
                at += 1;
            }
        }
    }
    result
}
