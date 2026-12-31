// SPDX-License-Identifier: GPL-2.0-or-later
//! Suchen und Ersetzen mit Bausteinen statt mit regulären Ausdrücken.
//!
//! Man schreibt `GigabitEthernet{Zahl}/{Zahl}` und ersetzt durch `Gi{1}/{2}`. Jeder Baustein, der für Text steht, bekommt der Reihe nach eine
//! Nummer, und `{1}`, `{2}` setzen seinen Text wieder ein. Das Suchfeld zeigt Bausteine als Marken, gespeichert wird immer dieser einfache Text.
//!
//! Eine `{`, hinter der kein Baustein steht, ist nur eine Klammer. Wer in JSON sucht, muss also nie etwas besonders schreiben.
//! Gesucht wird mit den Ausdrücken aus [`regex`]. Alle Stellen sind Bytes im Text.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod regex;
#[cfg(test)]
mod test;

use alloc::{borrow::ToOwned, format, string::String, string::ToString, vec, vec::Vec};
use core::ops::Range;
use regex::{escape, is_word, Captures, Regex};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockId {
    Number,
    Word,
    Anything,
    Space,
    Ip,
    Mac,
    Date,
    Mail,
    OneOf,
    LineStart,
    LineEnd,
    LineBreak,
    EmptyLine,
}

pub struct Block {
    pub id: BlockId,
    /// Steht im Text: `{Zahl}`
    pub name: &'static str,
    /// Steht auf der Marke
    pub label: &'static str,
    /// Steht im Menü darunter
    pub hint: &'static str,
    /// So klingt es im Satz
    pub phrase: &'static str,
    /// Geht auch, klein geschrieben
    pub aliases: &'static [&'static str],
    /// Steht für Text, den das Ersetzen wieder benutzen kann, und bekommt darum eine Nummer
    pub numbered: bool,
    /// Geht über das Zeilenende hinaus
    pub multiline: bool,
}

const fn block(id: BlockId, [name, label, hint, phrase]: [&'static str; 4], aliases: &'static [&'static str], numbered: bool, multiline: bool) -> Block {
    Block { id, name, label, hint, phrase, aliases, numbered, multiline }
}
/// In der Reihenfolge von [`BlockId`]
pub const BLOCKS: [Block; 13] = [
    block(BlockId::Number, ["Zahl", "Zahl", "Eine oder mehrere Ziffern, z. B. 42", "eine Zahl"], &["number", "zahlen", "ziffer"], true, false),
    block(BlockId::Word, ["Wort", "Wort", "Buchstaben, Ziffern, - und _", "ein Wort"], &["word"], true, false),
    block(BlockId::Anything, ["Irgendwas", "Irgendwas", "Beliebiger Text in der Zeile", "irgendwas"], &["anything", "text", "beliebig"], true, false),
    block(BlockId::Space, ["Leerzeichen", "Leerzeichen", "Eins oder mehrere, auch Tabs", "Leerzeichen"], &["space", "spaces", "leer"], true, false),
    block(BlockId::Ip, ["IP", "IP-Adresse", "Zum Beispiel 192.0.2.10", "eine IP-Adresse"], &["ip-adresse", "ipv4"], true, false),
    block(BlockId::Mac, ["MAC", "MAC-Adresse", "Auch als 0011.2233.4455", "eine MAC-Adresse"], &["mac-adresse"], true, false),
    block(BlockId::Date, ["Datum", "Datum", "2026-12-12 oder 12.12.2026", "ein Datum"], &["date"], true, false),
    block(BlockId::Mail, ["E-Mail", "E-Mail", "Eine E-Mail-Adresse", "eine E-Mail-Adresse"], &["email", "mail"], true, false),
    block(BlockId::OneOf, ["Eins von", "Eins von", "Eins aus einer Liste, z. B. INFO, WARN", "eins von"], &["one of", "einsvon", "oder"], true, false),
    block(BlockId::LineStart, ["Zeilenanfang", "Zeilenanfang", "Nur am Anfang einer Zeile", "am Zeilenanfang"], &["line start", "anfang"], false, false),
    block(BlockId::LineEnd, ["Zeilenende", "Zeilenende", "Nur am Ende einer Zeile", "am Zeilenende"], &["line end", "ende"], false, false),
    block(BlockId::LineBreak, ["Zeilenumbruch", "Neue Zeile", "Sucht in der nächsten Zeile weiter", "ein Zeilenumbruch"], &["line break", "umbruch", "newline"], false, true),
    block(BlockId::EmptyLine, ["Leere Zeile", "Leere Zeile", "Eine Zeile ohne Inhalt, samt Umbruch", "eine leere Zeile"], &["empty line", "leerzeile"], false, true),
];
impl BlockId {
    pub fn block(self) -> &'static Block {
        &BLOCKS[self as usize]
    }
}

fn block_named(name: &str) -> Option<&'static Block> {
    let name = name.trim().to_lowercase();
    BLOCKS.iter().find(|block| block.name.to_lowercase() == name || block.aliases.contains(&name.as_str()))
}

/// Ein Baustein, wie er im Muster steht
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: BlockId,
    /// `{Zahl?}`: darf fehlen
    pub optional: bool,
    /// Hinter dem Doppelpunkt: Stellen bei Zahl (`3`, `2-4`), die Auswahl bei Eins von (`a|b`)
    pub extra: String,
    /// Die Nummer für das Ersetzen, 0 bei Bausteinen ohne Text
    pub number: usize,
    pub at: Range<usize>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(Range<usize>),
    Block(Placed),
}

/// Was bei `{` steht: Name, darf fehlen, Zusatz und Länge
fn braces(text: &str) -> Option<(&str, bool, &str, usize)> {
    let inner = text.strip_prefix('{')?;
    let inner = &inner[..inner.find(['{', '}'])?];
    if text.as_bytes()[1 + inner.len()] != b'}' {
        return None;
    }
    let (name, extra) = inner.split_once(':').unwrap_or((inner, ""));
    let (name, optional) = name.strip_suffix('?').map_or((name, false), |name| (name, true));
    (!name.contains('?')).then_some((name, optional, extra, inner.len() + 2))
}

/// Das Muster als Text und Bausteine
pub fn parse(pattern: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let (mut from, mut at, mut number) = (0, 0, 0);
    while let Some(open) = pattern[at..].find('{') {
        at += open;
        let Some((block, optional, extra, len)) = braces(&pattern[at..]).and_then(|(name, optional, extra, len)| Some((block_named(name)?, optional, extra, len))) else {
            at += 1;
            continue;
        };
        if from < at {
            pieces.push(Piece::Text(from..at));
        }
        number += usize::from(block.numbered);
        pieces.push(Piece::Block(Placed { id: block.id, optional, extra: extra.trim().into(), number: if block.numbered { number } else { 0 }, at: at..at + len }));
        at += len;
        from = at;
    }
    if from < pattern.len() {
        pieces.push(Piece::Text(from..pattern.len()));
    }
    pieces
}

/// Ein Baustein als Text
pub fn write(id: BlockId, optional: bool, extra: &str) -> String {
    format!("{{{}{}{}{extra}}}", id.block().name, if optional { "?" } else { "" }, if extra.is_empty() { "" } else { ":" })
}

/// Die Auswahl hinter „Eins von“
pub fn choices(extra: &str) -> Vec<&str> {
    extra.split('|').map(str::trim).filter(|choice| !choice.is_empty()).collect()
}

/// `3` sind genau drei Ziffern, `2-4` zwei bis vier, alles andere beliebig viele.
fn digits(extra: &str) -> String {
    let count = |part: &str| Some(part.trim()).filter(|part| (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))?.parse::<u32>().ok();
    let range = match extra.split_once('-') {
        None => count(extra).map(|one| (one, one)),
        Some((low, high)) => count(low).zip(count(high)),
    };
    match range {
        Some((low, high)) if low == high => format!("[0-9]{{{low}}}"),
        Some((low, high)) => format!("[0-9]{{{},{}}}", low.min(high), low.max(high)),
        None => "[0-9]+".into(),
    }
}

const MAC: &str = "(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}|[0-9A-Fa-f]{4}\\.[0-9A-Fa-f]{4}\\.[0-9A-Fa-f]{4}";
const IP: &str = "[0-9]{1,3}(?:\\.[0-9]{1,3}){3}";
/// Tag und Monat nur, wo es sie gibt, sonst steckte in 192.0.2.10 auch ein Datum.
const DATE: &str = r"\b(?:[0-9]{4}-(?:0?[1-9]|1[0-2])-(?:0?[1-9]|[12][0-9]|3[01])|(?:0?[1-9]|[12][0-9]|3[01])\.(?:0?[1-9]|1[0-2])\.(?:[0-9]{4}|[0-9]{2}))\b";
const MAIL: &str = "[\\p{L}\\p{N}._%+-]+@[\\p{L}\\p{N}-]+(?:\\.[\\p{L}\\p{N}-]+)+";

#[derive(Clone, Debug, PartialEq)]
pub struct Compiled {
    pub source: String,
    /// So viele Nummern gibt es
    pub numbers: usize,
    pub multiline: bool,
}

/// Das Muster als regulärer Ausdruck, auch zum Umschalten im Suchfeld. Ohne Bausteine ist es einfach der Text.
pub fn compile(pattern: &str) -> Result<Compiled, String> {
    let pieces = parse(pattern);
    let mut out = Compiled { source: String::new(), numbers: 0, multiline: false };
    for (i, piece) in pieces.iter().enumerate() {
        let placed = match piece {
            Piece::Text(at) => {
                out.source += &escape(&pattern[at.clone()]);
                continue;
            }
            Piece::Block(placed) => placed,
        };
        let inner = match placed.id {
            BlockId::Number => digits(&placed.extra),
            BlockId::Word => r"[\p{L}\p{N}_-]+".into(),
            // So kurz wie möglich, damit `{Irgendwas}: ` beim ersten Doppelpunkt aufhört. Ganz am Ende wäre das immer nichts.
            BlockId::Anything if pieces[i + 1..].iter().all(|later| matches!(later, Piece::Block(b) if b.id == BlockId::LineEnd)) => ".*".into(),
            BlockId::Anything => ".*?".into(),
            BlockId::Space => r"[ \t]+".into(),
            BlockId::Ip => IP.into(),
            BlockId::Mac => MAC.into(),
            BlockId::Date => DATE.into(),
            BlockId::Mail => MAIL.into(),
            BlockId::OneOf => {
                let mut all = choices(&placed.extra);
                if all.is_empty() {
                    return Err("Bei „Eins von“ fehlt die Auswahl, zum Beispiel {Eins von:INFO|WARN}.".into());
                }
                // Das Längste zuerst, sonst bliebe von `WARNING` nur `WARN`.
                all.sort_by_key(|choice| core::cmp::Reverse(choice.chars().count()));
                all.into_iter().map(escape).collect::<Vec<_>>().join("|")
            }
            BlockId::LineStart => "^".into(),
            BlockId::LineEnd => "$".into(),
            BlockId::LineBreak => r"\r?\n".into(),
            BlockId::EmptyLine => r"^[ \t]*\r?\n".into(),
        };
        out.multiline |= placed.id.block().multiline;
        let optional = if placed.optional { "?" } else { "" };
        if placed.number > 0 {
            out.numbers += 1;
            out.source += &format!("({inner}){optional}");
        } else if placed.optional {
            out.source += &format!("(?:{inner})?");
        } else {
            out.source += &inner;
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Insert {
    Text(String),
    /// `{1}`, `{1+10}`, `{2-1}`. Nummer 0 ist der ganze Treffer.
    Number(usize, i64),
    /// `{Nr}` zählt die Treffer ab 1, `{Nr:10}` ab 10.
    Count(i64),
}

fn number(text: &str, most: usize) -> Option<i64> {
    let text = text.trim();
    ((1..=most).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok())?
}

/// Was in der Klammer beim Ersetzen steht. Eine Nummer, die das Muster nicht hat, bleibt Text, so übersteht `{3}` in einer Vorlage.
fn insert(inner: &str, numbers: usize) -> Option<Insert> {
    let inner = inner.trim();
    let lower = inner.to_lowercase();
    match lower.as_str() {
        "tab" => return Some(Insert::Text("\t".into())),
        "zeilenumbruch" | "umbruch" | "line break" => return Some(Insert::Text("\n".into())),
        _ => {}
    }
    let (name, start) = lower.split_once(':').unwrap_or((&lower, "1"));
    if ["nr", "nummer", "no"].contains(&name.trim_end()) {
        let start = start.trim();
        return Some(Insert::Count(match start.strip_prefix('-') {
            Some(start) => -number(start, 9)?,
            None => number(start, 9)?,
        }));
    }
    let (which, add) = match inner.find(['+', '-']) {
        Some(at) => (&inner[..at], if inner.as_bytes()[at] == b'-' { -number(&inner[at + 1..], 9)? } else { number(&inner[at + 1..], 9)? }),
        None => (inner, 0),
    };
    let which = number(which, 2)? as usize;
    (which <= numbers).then_some(Insert::Number(which, add))
}

/// Das Feld „Ersetzen durch“ als Text und Nummern
pub fn parse_replacement(text: &str, numbers: usize) -> Vec<Insert> {
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        plain += &rest[..open];
        rest = &rest[open + 1..];
        let found = rest.find(['{', '}']).filter(|end| rest.as_bytes()[*end] == b'}').and_then(|end| Some((insert(&rest[..end], numbers)?, end)));
        match found {
            Some((Insert::Text(text), end)) => {
                plain += &text;
                rest = &rest[end + 1..];
            }
            Some((piece, end)) => {
                if !plain.is_empty() {
                    pieces.push(Insert::Text(core::mem::take(&mut plain)));
                }
                pieces.push(piece);
                rest = &rest[end + 1..];
            }
            None => plain.push('{'),
        }
    }
    plain += rest;
    if !plain.is_empty() {
        pieces.push(Insert::Text(plain));
    }
    pieces
}

/// Aus `007` wird mit 1 mehr `008`: Eine Zahl behält ihre Breite. Mehr als 38 Stellen bleiben, wie sie sind.
fn add_to(value: &str, add: i64) -> String {
    let sum = if value.bytes().all(|b| b.is_ascii_digit()) { value.parse::<i128>().ok().and_then(|n| n.checked_add(add.into())) } else { None };
    let Some(sum) = sum else {
        return value.into();
    };
    let width = if value.starts_with('0') { value.len() } else { 0 };
    format!("{}{:0width$}", if sum < 0 { "-" } else { "" }, sum.unsigned_abs())
}

/// Aus `fehler` → `warnung` wird bei `Fehler` auch `Warnung` und bei `FEHLER` auch `WARNUNG`. Gemischtes bleibt, wie es getippt ist.
pub fn match_case(original: &str, replacement: &str) -> String {
    let letters: String = original.chars().filter(|c| c.is_alphabetic()).collect();
    let (small, big) = (letters.to_lowercase(), letters.to_uppercase());
    let Some(first) = letters.chars().next().filter(|_| small != big) else {
        return replacement.into();
    };
    if letters == small {
        return replacement.to_lowercase();
    }
    // Ein einzelner großer Buchstabe ist der Anfang eines Wortes und kein Geschrei.
    if letters == big && letters.chars().count() > 1 {
        return replacement.to_uppercase();
    }
    let rest = &letters[first.len_utf8()..];
    if first.is_uppercase() && rest == rest.to_lowercase() {
        let mut chars = replacement.chars();
        return chars.next().map_or_else(String::new, |head| head.to_uppercase().chain(chars).collect());
    }
    replacement.into()
}

/// `$1` bis `$9`, `${12}`, `$&` und `$$` beim Ersetzen mit einem regulären Ausdruck. Was es nicht gibt, bleibt sichtbar stehen.
fn dollars<'a>(template: &str, count: usize, get: impl Fn(usize) -> &'a str) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        let long = rest.strip_prefix('{').and_then(|inner| Some((number(&inner[..inner.find('}')?], 2)? as usize, inner.find('}')? + 2)));
        let short = rest.chars().next().and_then(|c| if c == '&' { Some(0) } else { c.to_digit(10).filter(|n| *n > 0) });
        let which = long.or(short.map(|n| (n as usize, 1))).filter(|(which, _)| *which < count);
        if let Some((which, len)) = which {
            out += get(which);
            rest = &rest[len..];
        } else {
            out.push('$');
            rest = rest.strip_prefix('$').unwrap_or(rest);
        }
    }
    out + rest
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Schreibweise „Regex“ statt „Einfach“
    pub regex: bool,
    pub match_case: bool,
    pub whole_word: bool,
}

/// Ein ausgefülltes Suchfeld
#[derive(Clone, Debug)]
pub struct Search {
    regex: Regex,
    /// Bei „Einfach“ die Zahl der Nummern
    numbers: Option<usize>,
    whole_word: bool,
}
impl Search {
    /// `Ok(None)`, solange das Feld leer ist. Ein Fehler ist ein Satz für den Benutzer.
    pub fn new(query: &str, options: Options) -> Result<Option<Search>, String> {
        if query.is_empty() {
            return Ok(None);
        }
        let (source, numbers) = if options.regex {
            (query.into(), None)
        } else {
            let compiled = compile(query)?;
            (compiled.source, Some(compiled.numbers))
        };
        // `(?i)` gilt nur in der Schreibweise „Regex“, sonst sind die Klammern schon entschärft.
        Ok(Some(Search { regex: Regex::new(&source, !options.match_case)?, numbers, whole_word: options.whole_word }))
    }

    /// Der nächste Treffer ab `from`. Leere Treffer zählen auch, so nummeriert `{Zeilenanfang}` → `{Nr}. ` alle Zeilen.
    pub fn next(&self, text: &str, mut from: usize) -> Option<Captures> {
        // Auf beiden Seiten einer Kante ein Buchstabe heißt mitten im Wort.
        let inside = |at: usize| text[..at].chars().next_back().is_some_and(is_word) && text[at..].chars().next().is_some_and(is_word);
        loop {
            let found = self.regex.captures_at(text, from)?;
            let Range { start, end } = found.whole();
            if !self.whole_word || start == end || !inside(start) && !inside(end) {
                return Some(found);
            }
            from = after(text, start);
        }
    }

    /// Alle Treffer hintereinander
    pub fn all<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Captures> + 'a {
        let mut from = 0;
        core::iter::from_fn(move || {
            let found = self.next(text, from)?;
            let Range { start, end } = found.whole();
            from = if start == end { after(text, end) } else { end };
            Some(found)
        })
    }

    /// Was aus einem Treffer wird. `index` zählt die Treffer ab 0, für `{Nr}`.
    pub fn expand(&self, template: &str, text: &str, found: &Captures, index: usize, keep_case: bool) -> String {
        let get = |number: usize| found.get(number).map_or("", |at| &text[at]);
        let Some(numbers) = self.numbers else {
            let out = dollars(template, found.len(), get);
            return if keep_case { match_case(get(0), &out) } else { out };
        };
        let mut out = String::new();
        for piece in parse_replacement(template, numbers) {
            match piece {
                Insert::Text(text) if keep_case => out += &match_case(get(0), &text),
                Insert::Text(text) => out += &text,
                Insert::Count(start) => out += &(start + index as i64).to_string(),
                Insert::Number(number, 0) => out += get(number),
                Insert::Number(number, add) => out += &add_to(get(number), add),
            }
        }
        out
    }

    /// Ersetzt alles und sagt, wie oft
    pub fn replace_all(&self, text: &str, template: &str, keep_case: bool) -> (String, usize) {
        let (mut out, mut from, mut count) = (String::new(), 0, 0);
        for found in self.all(text) {
            let at = found.whole();
            out += &text[from..at.start];
            out += &self.expand(template, text, &found, count, keep_case);
            from = at.end;
            count += 1;
        }
        (out + &text[from..], count)
    }
}
fn after(text: &str, at: usize) -> usize {
    at + text[at..].chars().next().map_or(1, char::len_utf8)
}

/// Das Muster als Satz: „Findet „Gi“, dann eine Zahl (1).“
pub fn describe(pattern: &str) -> String {
    let parts: Vec<String> = parse(pattern)
        .iter()
        .map(|piece| {
            let placed = match piece {
                Piece::Text(at) => return format!("„{}“", &pattern[at.clone()]),
                Piece::Block(placed) => placed,
            };
            let mut phrase = match placed.id {
                BlockId::Number if placed.extra == "1" => "eine Ziffer".into(),
                BlockId::Number if !placed.extra.is_empty() => format!("eine Zahl mit {} Stellen", placed.extra.replace('-', " bis ")),
                BlockId::OneOf => format!("eins von {}", if choices(&placed.extra).is_empty() { "…".into() } else { choices(&placed.extra).join(", ") }),
                id => id.block().phrase.to_owned(),
            };
            if placed.optional {
                phrase += " (darf fehlen)";
            }
            if placed.number > 0 {
                phrase += &format!(" ({})", placed.number);
            }
            phrase
        })
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    format!("Findet {}.", parts.join(", dann "))
}

/// Ein markiertes Beispiel als Muster: Aus `ip address 192.0.2.10` wird `ip address {IP}`.
pub fn from_example(example: &str) -> String {
    // Bei Gleichstand gewinnt das Genauere, das weiter vorn steht.
    let known: Vec<(BlockId, Regex)> = [(BlockId::Mail, MAIL), (BlockId::Mac, MAC), (BlockId::Ip, IP), (BlockId::Date, DATE), (BlockId::Number, "[0-9]+")]
        .into_iter()
        .filter_map(|(id, source)| Some((id, Regex::new(source, false).ok()?)))
        .collect();
    let mut out = String::new();
    let mut from = 0;
    while let Some((at, id)) = known.iter().filter_map(|(id, regex)| Some((regex.captures_at(example, from)?.whole(), *id))).min_by_key(|(at, _)| at.start) {
        out += &example[from..at.start];
        out += &write(id, false, "");
        from = at.end;
    }
    out += &example[from..];
    out.replace("\r\n", "\n").replace('\n', "{Zeilenumbruch}")
}

/// Ersetzt durch dasselbe: der Anfang, wenn man nur ein Stück ändern will
pub fn same(pattern: &str) -> String {
    parse(pattern)
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(at) => pattern[at].to_owned(),
            Piece::Block(placed) if placed.number > 0 => format!("{{{}}}", placed.number),
            Piece::Block(placed) if placed.id == BlockId::LineBreak => "{Zeilenumbruch}".into(),
            Piece::Block(_) => String::new(),
        })
        .collect()
}

/// `{1}` als `$1`, beim Umschalten auf „Regex“. `None`, wenn das Ersetzen rechnet oder zählt, denn das kann nur „Einfach“.
pub fn replacement_to_regex(replacement: &str, numbers: usize) -> Option<String> {
    let mut out = String::new();
    for piece in parse_replacement(replacement, numbers) {
        match piece {
            Insert::Text(text) => out += &text.replace('$', "$$"),
            Insert::Number(0, 0) => out += "$&",
            Insert::Number(number, 0) => out += &format!("${{{number}}}"),
            _ => return None,
        }
    }
    Some(out)
}

/// Ein Stück eines regulären Ausdrucks als Baustein, dazu seine Länge
fn token(source: &str) -> Option<(String, usize)> {
    if let Some((inner, _)) = source.strip_prefix(r"\d{").and_then(|rest| rest.split_once('}')) {
        let (low, high) = inner.split_once(',').unwrap_or((inner, inner));
        let (low, high) = (number(low, 3)?, number(high, 3)?);
        let extra = if low == high { low.to_string() } else { format!("{low}-{high}") };
        return Some((write(BlockId::Number, false, &extra), inner.len() + 4));
    }
    const KNOWN: [(&str, BlockId); 19] = [
        (r"\d+", BlockId::Number),
        ("[0-9]+", BlockId::Number),
        (r"\w+", BlockId::Word),
        ("[a-zA-Z0-9_]+", BlockId::Word),
        ("[A-Za-z0-9_]+", BlockId::Word),
        (r"[\w-]+", BlockId::Word),
        (r"[\p{L}\p{N}_-]+", BlockId::Word),
        (".*?", BlockId::Anything),
        (".+?", BlockId::Anything),
        (".*", BlockId::Anything),
        (".+", BlockId::Anything),
        (r"\s+", BlockId::Space),
        (r"[ \t]+", BlockId::Space),
        (" +", BlockId::Space),
        (r"^[ \t]*\r?\n", BlockId::EmptyLine),
        (r"\r?\n", BlockId::LineBreak),
        (r"\n", BlockId::LineBreak),
        ("^", BlockId::LineStart),
        ("$", BlockId::LineEnd),
    ];
    KNOWN.iter().find(|(text, _)| source.starts_with(text)).map(|(text, id)| (write(*id, false, ""), text.len()))
}

/// Ein regulärer Ausdruck als Muster, dazu welche Nummer aus welcher seiner Klammern wurde.
///
/// Es gehen nur die üblichen Stücke. Bei allem anderen kommt `None`, denn falsch übersetzt wäre schlimmer als gar nicht.
pub fn from_regex(source: &str) -> Option<(String, Vec<usize>)> {
    let mut out = String::new();
    let (mut rest, mut numbers, mut blocks, mut groups) = (source, 0, 0, Vec::new());
    while let Some(first) = rest.chars().next() {
        if first == '(' {
            let close = closing(rest)?;
            let optional = rest[close + 1..].starts_with('?');
            let mut block = group(&rest[1..close])?;
            if optional {
                block.insert(block.find([':', '}'])?, '?');
            }
            out += &block;
            numbers += 1;
            blocks += 1;
            groups.push(numbers);
            rest = &rest[close + 1 + usize::from(optional)..];
        } else if let Some((block, len)) = token(rest) {
            numbers += usize::from(numbered(&block));
            blocks += 1;
            out += &block;
            rest = &rest[len..];
        } else if first == '\\' {
            let escaped = rest[1..].chars().next().filter(|c| !c.is_ascii_alphanumeric())?;
            out.push(escaped);
            rest = &rest[1 + escaped.len_utf8()..];
        } else if ".*+?()[]{}|".contains(first) {
            return None;
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    // Ein `\{Zahl\}` meinte nur diese Zeichen und wäre hier plötzlich ein Baustein.
    (parse(&out).iter().filter(|piece| matches!(piece, Piece::Block(_))).count() == blocks).then_some((out, groups))
}
fn numbered(block: &str) -> bool {
    matches!(parse(block).first(), Some(Piece::Block(placed)) if placed.number > 0)
}
fn closing(text: &str) -> Option<usize> {
    let (mut depth, mut skip) = (0, false);
    for (i, byte) in text.bytes().enumerate() {
        match byte {
            _ if skip => {
                skip = false;
                continue;
            }
            b'\\' => skip = true,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}
fn group(inner: &str) -> Option<String> {
    for (source, id) in [(IP, BlockId::Ip), (MAC, BlockId::Mac), (DATE, BlockId::Date), (MAIL, BlockId::Mail)] {
        if inner == source {
            return Some(write(id, false, ""));
        }
    }
    // So schreibt „Einfach“ selbst eine Zahl mit fester Länge.
    let number = inner.strip_prefix("[0-9]{").map(|rest| format!("\\d{{{rest}"));
    if let Some((block, len)) = token(number.as_deref().unwrap_or(inner)) {
        return (len == number.as_deref().unwrap_or(inner).len() && numbered(&block)).then_some(block);
    }
    let plain = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_alphanumeric() || " _-".contains(c));
    inner.split('|').all(plain).then(|| write(BlockId::OneOf, false, inner))
}

/// `$1`, `${2}` und `$&` als `{1}`, `{2}` und `{0}`, mit den Nummern aus [`from_regex`]
pub fn replacement_from_regex(replacement: &str, groups: &[usize]) -> String {
    let numbers: Vec<String> = core::iter::once(0).chain(groups.iter().copied()).map(|number| format!("{{{number}}}")).collect();
    dollars(replacement, numbers.len(), |which| &numbers[which])
}

/// Ein fertiges Beispiel fürs Menü „Vorlagen“
pub struct Template {
    pub name: &'static str,
    pub find: &'static str,
    pub replace: &'static str,
}
const fn template(name: &'static str, find: &'static str, replace: &'static str) -> Template {
    Template { name, find, replace }
}
pub const TEMPLATES: [Template; 9] = [
    template("Leerzeichen am Zeilenende weg", "{Leerzeichen}{Zeilenende}", ""),
    template("Leere Zeilen löschen", "{Leere Zeile}", ""),
    template("Zeilen nummerieren", "{Zeilenanfang}", "{Nr}. "),
    template("Datum: 2026-12-31 wird 31.12.2026", "{Zahl:4}-{Zahl:2}-{Zahl:2}", "{3}.{2}.{1}"),
    template("„Nachname, Vorname“ umdrehen", "{Wort}, {Wort}", "{2} {1}"),
    template("Fehler in einem Protokoll finden", "{Zeilenanfang}{Irgendwas}{Eins von:ERROR|FATAL}{Irgendwas}{Zeilenende}", "{1}{2}{3}"),
    template("Alle IP-Adressen finden", "{IP}", "{1}"),
    template("Cisco: Anschlüsse kürzen", "GigabitEthernet{Zahl}/{Zahl}/{Zahl}", "Gi{1}/{2}/{3}"),
    template("Cisco: VLAN-Nummern um 10 erhöhen", "vlan {Zahl}", "vlan {1+10}"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct NearMiss {
    /// Ab 1
    pub line: usize,
    pub reason: &'static str,
}

/// Wenn nichts passt: Zeilen, die fast passen, und woran es liegt. Das Häufigste zuerst.
pub fn near_misses(pattern: &str, text: &str, case: bool, most: usize) -> Vec<NearMiss> {
    // Gelockert wird nur der getippte Text, sonst wäre aus `{Zahl:3}` etwas Unsinniges geworden.
    let loosen = |fits: fn(char) -> bool, block: &str| -> String {
        let mut out = String::new();
        for piece in parse(pattern) {
            let mut before = false;
            match piece {
                Piece::Block(placed) => out += &pattern[placed.at],
                Piece::Text(at) => {
                    for c in pattern[at].chars() {
                        if !fits(c) {
                            out.push(c);
                        } else if !before {
                            out += block;
                        }
                        before = fits(c);
                    }
                }
            }
        }
        out
    };
    let tries = vec![
        ("Groß und klein ist anders", pattern.to_owned(), false),
        ("Leerzeichen sind anders", loosen(|c| c == ' ' || c == '\t', "{Leerzeichen}"), case),
        ("Zahlen sind anders", loosen(|c| c.is_ascii_digit(), "{Zahl}"), case),
    ];
    for (reason, loose, case_now) in tries {
        if loose == pattern && case_now == case {
            continue;
        }
        let Some(regex) = compile(&loose).ok().filter(|compiled| !compiled.multiline).and_then(|compiled| Regex::new(&compiled.source, !case_now).ok()) else {
            continue;
        };
        let found: Vec<NearMiss> = text.lines().enumerate().filter(|(_, line)| regex.is_match(line)).take(most).map(|(i, _)| NearMiss { line: i + 1, reason }).collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}
