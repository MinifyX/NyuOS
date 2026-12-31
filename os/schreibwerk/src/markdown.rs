// SPDX-License-Identifier: GPL-2.0-or-later
//! Markdown für die Vorschau: Überschriften, Listen, Zitate, Code, Tabellen, Links. HTML darin bleibt einfach Text, Skripte gibt es also nie.
use crate::colors::Ink;
use alloc::{string::{String, ToString}, vec, vec::Vec};
use core::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    /// Ein Bild, `text` ist seine Beschreibung
    pub image: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Bullet,
    Number(u32),
    Check(bool),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Title(u8, Vec<Span>),
    Text(Vec<Span>),
    /// Wie tief die Liste steckt, ab 0
    Item(u8, Mark, Vec<Span>),
    Quote(Vec<Span>),
    Code(Vec<String>),
    Table(Vec<Vec<Vec<Span>>>),
    Line,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// Bei welcher Zeile im Text er anfängt, damit beides zusammen rollt
    pub line: usize,
    pub kind: Kind,
}

/// Wie lang das Zeichen einer Liste ist: `-`, `*`, `+` oder `12.`, dahinter muss etwas Abstand sein.
pub fn marker(line: &str) -> Option<usize> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let len = match line.as_bytes().get(digits) {
        Some(b'-' | b'*' | b'+') if digits == 0 => 1,
        Some(b'.' | b')') if (1..=9).contains(&digits) => digits + 1,
        _ => return None,
    };
    line.get(len..).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t'])).then_some(len)
}

#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Bold,
    Italic,
    Strike,
    Code,
}
/// Findet ab `at` das Paar, das dort anfängt: wie lang sein Zeichen ist und wo es zugeht.
fn pair(text: &str, at: usize) -> Option<(Sign, usize, usize)> {
    let rest = &text[at..];
    let first = rest.chars().next()?;
    if first == '`' {
        let len = rest.bytes().take_while(|byte| *byte == b'`').count();
        let mut from = len;
        // Genauso viele Striche müssen es am Ende sein.
        while let Some(found) = rest[from..].find('`').map(|found| from + found) {
            let run = rest[found..].bytes().take_while(|byte| *byte == b'`').count();
            if run == len {
                return Some((Sign::Code, len, at + found));
            }
            from = found + run;
        }
        return None;
    }
    let (sign, mark) = [(Sign::Bold, "**"), (Sign::Bold, "__"), (Sign::Strike, "~~"), (Sign::Italic, "*"), (Sign::Italic, "_")].into_iter().find(|(_, mark)| rest.starts_with(mark))?;
    let len = mark.len();
    // `ein_langer_name` ist nicht schräg, und `2 * 3` auch nicht.
    let inside = mark.starts_with('_') && text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
    if inside || rest[len..].starts_with(char::is_whitespace) {
        return None;
    }
    let mut from = len;
    while let Some(found) = rest[from..].find(mark).map(|found| from + found) {
        let mut end = found;
        // `**fett *beides***` geht mit den letzten beiden zu.
        while len == 2 && rest[end + 1..].starts_with(mark) {
            end += 1;
        }
        let tail = rest[end + len..].chars().next();
        let double = len == 1 && (tail == Some(first) || rest[..end].ends_with(first));
        let word = first == '_' && tail.is_some_and(char::is_alphanumeric);
        if end > len && !rest[..end].ends_with(char::is_whitespace) && !double && !word {
            return Some((sign, len, at + end));
        }
        from = end + len + usize::from(double);
        if from > rest.len() || !rest.is_char_boundary(from) {
            return None;
        }
    }
    None
}

/// Für die Farben im Text
pub fn signs(text: &str) -> Vec<(Range<usize>, Ink)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if c == '\\' {
            at += 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
        } else if let Some((sign, len, end)) = pair(text, at) {
            let ink = match sign {
                Sign::Bold => Ink::Bold,
                Sign::Italic => Ink::Italic,
                Sign::Code => Ink::Text,
                Sign::Strike => Ink::Comment,
            };
            out.push((at..end + len, ink));
            at = end + len;
        } else if let Some((_, _, end)) = link(text, at) {
            out.push((at..end, Ink::Name));
            at = end;
        } else {
            at += c.len_utf8();
        }
    }
    out
}

/// `[Text](Ziel)` und `![Text](Ziel)`: Text, Ziel, Ende
fn link(text: &str, at: usize) -> Option<(Range<usize>, Range<usize>, usize)> {
    let open = at + usize::from(text[at..].starts_with('!'));
    if !text[open..].starts_with('[') {
        return None;
    }
    let (mut depth, mut skip) = (0, false);
    let close = text[open..].bytes().position(|byte| {
        match byte {
            _ if skip => skip = false,
            b'\\' => skip = true,
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        depth == 0
    })? + open;
    let inner = text[close + 1..].strip_prefix('(')?;
    let mut depth = 1;
    let end = inner.bytes().position(|byte| {
        depth += i32::from(byte == b'(') - i32::from(byte == b')');
        depth == 0
    })?;
    // Dahinter kann noch ein Titel stehen: `(Ziel "Titel")`.
    let target = inner[..end].split_once(" \"").map_or(&inner[..end], |(target, _)| target);
    let from = close + 2;
    Some((open + 1..close, from..from + target.len(), from + end + 1))
}

fn is_web(target: &str) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|start| target.get(..start.len()).is_some_and(|head| head.eq_ignore_ascii_case(start)))
}

/// Der Text einer Zeile in Stücken mit gleichem Aussehen
pub fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    write(text, &Span::default(), 0, &mut out);
    out
}
fn write(text: &str, look: &Span, depth: u8, out: &mut Vec<Span>) {
    let mut plain = String::new();
    let mut at = 0;
    let flush = |plain: &mut String, out: &mut Vec<Span>| {
        if !plain.is_empty() {
            out.push(Span { text: core::mem::take(plain), ..look.clone() });
        }
    };
    while let Some(c) = text[at..].chars().next() {
        let next = text[at + c.len_utf8()..].chars().next();
        if c == '\\' && next.is_some_and(|c| c.is_ascii_punctuation()) {
            plain.extend(next);
            at += 2;
            continue;
        }
        // Tiefer als ein Dutzend schreibt niemand, und so geht der Stapel nie aus.
        if let Some((sign, len, end)) = pair(text, at).filter(|_| depth < 12) {
            flush(&mut plain, out);
            let inner = &text[at + len..end];
            let mut look = look.clone();
            match sign {
                Sign::Bold => look.bold = true,
                Sign::Italic => look.italic = true,
                Sign::Strike => look.strike = true,
                Sign::Code => {
                    let trimmed = inner.strip_prefix(' ').and_then(|inner| inner.strip_suffix(' ')).filter(|inner| !inner.trim().is_empty());
                    out.push(Span { text: trimmed.unwrap_or(inner).into(), code: true, ..look });
                    at = end + len;
                    continue;
                }
            }
            write(inner, &look, depth + 1, out);
            at = end + len;
            continue;
        }
        if let Some((name, target, end)) = link(text, at).filter(|_| depth < 12) {
            flush(&mut plain, out);
            let target = text[target].trim_matches(['<', '>']).to_string();
            if c == '!' {
                out.push(Span { text: text[name].into(), image: Some(target), ..look.clone() });
            } else {
                write(&text[name], &Span { link: Some(target), ..look.clone() }, depth + 1, out);
            }
            at = end;
            continue;
        }
        // Nackte Adressen und `<https://…>`
        let fresh = !text[..at].ends_with(char::is_alphanumeric);
        if fresh && look.link.is_none() && (c == '<' || c == 'h' || c == 'm') {
            let angle = usize::from(c == '<');
            let rest = &text[at + angle..];
            if is_web(rest) && (angle == 1 || !rest.starts_with("mailto:")) {
                let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>')).unwrap_or(rest.len());
                let address = if angle == 1 { &rest[..end] } else { rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'', '*', '_']) };
                if angle == 0 || rest[end..].starts_with('>') {
                    flush(&mut plain, out);
                    out.push(Span { text: address.into(), link: Some(address.into()), ..look.clone() });
                    at += angle * 2 + address.len();
                    continue;
                }
            }
        }
        plain.push(c);
        at += c.len_utf8();
    }
    flush(&mut plain, out);
}

fn cells(line: &str) -> Vec<&str> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let mut out = vec![];
    let (mut start, mut skip) = (0, false);
    for (i, byte) in line.bytes().enumerate() {
        match byte {
            _ if skip => skip = false,
            b'\\' => skip = true,
            b'|' => {
                out.push(line[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(line[start..].trim());
    out
}
/// Die Zeile unter dem Kopf einer Tabelle: `|---|:--:|`
fn is_rule(line: &str) -> bool {
    line.contains('|') && line.contains('-') && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    // Zeilen eines Absatzes gehören zusammen, bis etwas anderes kommt.
    let mut open: Option<(usize, String)> = None;
    fn close(open: &mut Option<(usize, String)>, out: &mut Vec<Block>) {
        if let Some((line, text)) = open.take() {
            out.push(Block { line, kind: Kind::Text(spans(&text)) });
        }
    }
    let mut i = 0;
    while i < lines.len() {
        let (full, line) = (lines[i], lines[i].trim());
        let at = i;
        i += 1;
        if line.is_empty() {
            close(&mut open, &mut out);
            continue;
        }
        if let Some(fence) = ["```", "~~~"].into_iter().find(|fence| line.starts_with(fence)) {
            close(&mut open, &mut out);
            let end = lines[i..].iter().position(|line| line.trim_start().starts_with(fence)).map_or(lines.len(), |end| i + end);
            let indent = full.len() - full.trim_start().len();
            let code = lines[i..end].iter().map(|line| line[line.bytes().take(indent).take_while(|byte| *byte == b' ').count()..].to_string()).collect();
            out.push(Block { line: at, kind: Kind::Code(code) });
            i = (end + 1).min(lines.len());
            continue;
        }
        let signs = line.bytes().take_while(|byte| *byte == b'#').count();
        if (1..=6).contains(&signs) && line[signs..].starts_with([' ', '\t']) {
            close(&mut open, &mut out);
            out.push(Block { line: at, kind: Kind::Title(signs as u8, spans(line[signs..].trim().trim_end_matches('#').trim_end())) });
            continue;
        }
        let bare: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        let same = bare.chars().all(|c| Some(c) == bare.chars().next());
        // Unter Text ist ein Strich aus `=` oder `-` eine Überschrift, sonst eine Linie.
        if same && (bare.starts_with('=') || bare.starts_with('-')) && bare.len() == line.len() {
            if let Some((line, text)) = open.take() {
                out.push(Block { line, kind: Kind::Title(if bare.starts_with('=') { 1 } else { 2 }, spans(&text)) });
                continue;
            }
        }
        if same && bare.len() >= 3 && bare.starts_with(['-', '*', '_']) {
            close(&mut open, &mut out);
            out.push(Block { line: at, kind: Kind::Line });
            continue;
        }
        if let Some(rest) = line.strip_prefix('>') {
            close(&mut open, &mut out);
            let rest = rest.trim_start_matches('>').trim();
            // Mehrere Zeilen nacheinander sind ein Zitat.
            let mut text = rest.to_string();
            while let Some(more) = lines.get(i).and_then(|line| line.trim_start().strip_prefix('>')) {
                text.push(' ');
                text += more.trim();
                i += 1;
            }
            out.push(Block { line: at, kind: Kind::Quote(spans(text.trim())) });
            continue;
        }
        if let Some(len) = marker(line) {
            close(&mut open, &mut out);
            let wide: usize = full.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum();
            let mut rest = line[len..].trim();
            let mut mark = line[..len - 1].parse().map_or(Mark::Bullet, Mark::Number);
            for (check, on) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
                if let Some(text) = rest.strip_prefix(check).filter(|text| text.is_empty() || text.starts_with(' ')) {
                    (mark, rest) = (Mark::Check(on), text.trim());
                }
            }
            // Weiter geht es, solange eingerückt ist und nichts Neues anfängt.
            let mut text = rest.to_string();
            while let Some(more) = lines.get(i).filter(|line| line.starts_with([' ', '\t'])).map(|line| line.trim()) {
                if more.is_empty() || marker(more).is_some() || more.starts_with("```") || more.starts_with('>') {
                    break;
                }
                text.push(' ');
                text += more;
                i += 1;
            }
            let deep = match out.last() {
                Some(Block { kind: Kind::Item(..), .. }) => (wide / 2).min(8) as u8,
                _ => 0,
            };
            // Tiefer als eins unter dem davor geht nicht, sonst entstünden Lücken.
            let deep = match out.last() {
                Some(Block { kind: Kind::Item(before, ..), .. }) => deep.min(before + 1),
                _ => deep,
            };
            out.push(Block { line: at, kind: Kind::Item(deep, mark, spans(&text)) });
            continue;
        }
        if open.is_none() && line.contains('|') && lines.get(i).is_some_and(|next| is_rule(next)) {
            let mut rows = vec![line];
            i += 1;
            while let Some(row) = lines.get(i).filter(|row| row.contains('|')) {
                rows.push(row);
                i += 1;
            }
            let count = cells(line).len();
            let rows = rows.into_iter().map(|row| (0..count).map(|n| spans(cells(row).get(n).copied().unwrap_or(""))).collect()).collect();
            out.push(Block { line: at, kind: Kind::Table(rows) });
            continue;
        }
        match &mut open {
            Some((_, text)) => {
                text.push(if text.ends_with('\n') { '\u{200b}' } else { ' ' });
                text.push_str(line);
            }
            None => open = Some((at, line.into())),
        }
        // Zwei Leerzeichen am Ende brechen die Zeile wirklich um.
        if full.ends_with("  ") {
            if let Some((_, text)) = &mut open {
                text.push('\n');
            }
        }
    }
    close(&mut open, &mut out);
    out
}
