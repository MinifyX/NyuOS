// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Text wird ein Baum, oder eine Folge von Ereignissen (`read`). Fehler tragen Art und Stelle so, wie MSXML sie nennt.
use crate::{begins_name, in_name, is_character, split, Id, Kind, Tree, DOCUMENT};
use alloc::{borrow::Cow, collections::BTreeMap, rc::Rc, string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    /// Hier fehlt `=`, ein Anführungszeichen, ein Leerzeichen, `>` oder `;`.
    Equals,
    Quote,
    Space,
    TagEnd,
    Semicolon,
    /// Leerraum, wo keiner sein darf
    Gap,
    /// Der Name beginnt mit etwas Verbotenem oder enthält es.
    NameStart,
    Name,
    Colons,
    /// Namen, die nur XML selbst benutzt
    Reserved,
    /// `<` in einem Attribut
    Less,
    Character,
    /// Falsche Ziffer in `&#…;`, oder das Zeichen gibt es nicht
    Digit,
    Number,
    /// Unbekannte Entität
    Entity,
    Comment,
    Section,
    /// `]]>` im Text
    SectionEnd,
    /// Unbekanntes nach `<!`
    Markup,
    /// Eine Anweisung heißt `XML`.
    Target,
    /// Die erste Zeile: falscher Aufbau, falsche Stelle, fehlender Abstand, Fassung oder Wert
    Declaration,
    DeclarationPlace,
    DeclarationSpace,
    DeclarationName,
    NoVersion,
    Version,
    Standalone,
    /// Ein Endtag, zu dem nichts offen ist, oder etwas anderes
    Closing,
    Mismatch,
    /// Zweimal dasselbe Attribut
    Twice,
    SecondRoot,
    NoRoot,
    /// Text neben dem äußersten Element
    TopLevel,
    /// Zu Ende, obwohl noch etwas offen ist
    Unclosed,
    OpenTag,
    OpenClosing,
    OpenText,
    OpenComment,
    OpenData,
    OpenInstruction,
    OpenEntity,
    OpenLess,
    /// Vorsilbe ohne Namensraum, oder einer ohne Namen
    Prefix,
    EmptySpace,
    /// Dokumenttypen sind verboten.
    Doctype,
    Encoding,
    /// Zu tief verschachtelt, zu viele Knoten
    Depth,
    Limit,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Error {
    pub problem: Problem,
    /// Abstand vom Anfang in Bytes
    pub at: usize,
}
/// Mehr Knoten und Attribute hat kein Dokument.
const MOST: usize = 4_000_000;

/// Bytes einer Datei als Text, nach der Marke am Anfang oder dem genannten Zeichensatz
pub fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, Error> {
    let wrong = |at| Error { problem: Problem::Encoding, at };
    let wide = |bytes: &[u8], one: fn([u8; 2]) -> u16| {
        let (pairs, rest) = bytes.as_chunks::<2>();
        let text = char::decode_utf16(pairs.iter().map(|&pair| one(pair))).collect::<Result<String, _>>();
        text.ok().filter(|_| rest.is_empty()).map(Cow::Owned).ok_or(wrong(0))
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        [b'<', 0, ..] => return wide(bytes, u16::from_le_bytes),
        [0, b'<', ..] => return wide(bytes, u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let line = bytes.starts_with(b"<?xml").then(|| bytes.windows(2).position(|pair| pair == b"?>")).flatten().map_or(&b""[..], |end| &bytes[..end]);
    let line: String = line.iter().map(|&byte| byte.to_ascii_lowercase() as char).collect();
    let named = line.split_once("encoding").and_then(|(_, rest)| {
        let rest = rest.trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split(quote).next()
    });
    match named {
        Some("iso-8859-1" | "latin1") => Ok(Cow::Owned(bytes.iter().map(|&byte| byte as char).collect())),
        Some("windows-1252") => Ok(Cow::Owned(bytes.iter().map(|&byte| western(byte)).collect())),
        Some("us-ascii") if !bytes.is_ascii() => Err(wrong(bytes.iter().position(|byte| !byte.is_ascii()).unwrap_or(0))),
        None | Some("utf-8" | "us-ascii") => core::str::from_utf8(bytes).map(Cow::Borrowed).map_err(|error| wrong(error.valid_up_to())),
        Some(_) => Err(wrong(0)),
    }
}
fn western(byte: u8) -> char {
    const MIDDLE: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—',
        '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
    if (0x80..0xa0).contains(&byte) { MIDDLE[usize::from(byte - 0x80)] } else { byte as char }
}

pub struct Options {
    /// Leerraum zwischen Elementen behalten
    pub keep: bool,
    /// Zeilenumbrüche in Attributen bleiben, wie MSXML es macht. Sonst werden sie zu Leerzeichen.
    pub raw: bool,
    pub deepest: usize,
}
pub struct Attribute<'a> {
    pub name: &'a str,
    pub value: String,
    /// Namensraum, `None` ohne Vorsilbe und bei den Angaben der Namensräume selbst
    pub space: Option<Rc<str>>,
}
/// Bekommt den Inhalt in der Reihenfolge der Datei.
pub trait Build {
    fn open(&mut self, name: &str, space: &str, attributes: Vec<Attribute>);
    /// `own`: mit eigenem Endtag statt `/>`
    fn close(&mut self, own: bool);
    fn text(&mut self, text: String);
    fn data(&mut self, text: String);
    fn comment(&mut self, text: String);
    fn instruction(&mut self, target: &str, content: String);
    /// Hier stand Leerraum, der nicht behalten wird.
    fn gap(&mut self) {}
}

const GAPS: [char; 4] = [' ', '\t', '\r', '\n'];
struct Reader<'a> {
    text: &'a str,
    at: usize,
    count: usize,
    raw: bool,
    /// Unbekannte Entität in einem Attribut. Die gilt erst, wenn das Tag sonst stimmt.
    later: Option<Problem>,
}
type Found<T> = Result<T, Error>;
impl<'a> Reader<'a> {
    fn fail<T>(&self, problem: Problem) -> Found<T> {
        Err(Error { problem, at: self.at })
    }
    fn fail_at<T>(&self, problem: Problem, at: usize) -> Found<T> {
        Err(Error { problem, at })
    }
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }
    fn is_end(&self) -> bool {
        self.at >= self.text.len()
    }
    fn next_is(&mut self, wanted: &str) -> bool {
        let found = self.rest().starts_with(wanted);
        self.at += if found { wanted.len() } else { 0 };
        found
    }
    /// Überspringt Leerraum und sagt, ob dort welcher war.
    fn gap(&mut self) -> bool {
        let rest = self.rest();
        let length = rest.len() - rest.trim_start_matches(GAPS).len();
        self.at += length;
        length > 0
    }
    /// `end`: was fehlt, wenn der Text gleich nach dem Namen aufhört. Der darf dann noch weitergehen.
    fn name(&mut self, end: Option<Problem>) -> Found<&'a str> {
        let rest = self.rest();
        if rest.starts_with(GAPS) {
            return self.fail(Problem::Gap);
        }
        if rest.starts_with(':') || !rest.starts_with(begins_name) {
            return self.fail(Problem::NameStart);
        }
        let length = rest.find(|c| !in_name(c)).unwrap_or(rest.len());
        let name = &rest[..length];
        if let Some((second, _)) = name.match_indices(':').nth(1) {
            return self.fail_at(Problem::Colons, self.at + second);
        }
        if let Some(problem) = end.filter(|_| length == rest.len()) {
            return self.fail(problem);
        }
        self.at += length;
        Ok(name)
    }
    fn until(&mut self, end: &str, open: Problem) -> Found<&'a str> {
        let rest = self.rest();
        let length = rest.find(end);
        let inside = &rest[..length.unwrap_or(rest.len())];
        if let Some(bad) = inside.find(|c| !is_character(c)) {
            return self.fail_at(Problem::Character, self.at + bad);
        }
        let Some(length) = length else { return self.fail(open) };
        self.at += length + end.len();
        Ok(inside)
    }
    fn count(&mut self) -> Found<()> {
        self.count += 1;
        if self.count > MOST { self.fail(Problem::Limit) } else { Ok(()) }
    }
    /// Text bis vor `end` oder `<`, mit eingesetzten Entitäten und einheitlichen Zeilenenden
    fn content(&mut self, end: Option<char>) -> Found<String> {
        let mut out = String::new();
        let blank = end.is_some() && !self.raw;
        loop {
            let rest = self.rest();
            let length = rest.find(|c| Some(c) == end || matches!(c, '<' | '&' | '\r') || blank && matches!(c, '\t' | '\n') || !is_character(c)).unwrap_or(rest.len());
            out.push_str(&rest[..length]);
            self.at += length;
            match rest[length..].chars().next() {
                Some('&') => match self.entity() {
                    Err(Error { problem: Problem::Entity, .. }) if end.is_some() => {
                        self.later = Some(Problem::Entity);
                        self.at += self.rest().find(';').unwrap_or(0) + 1;
                    }
                    found => out.push(found?),
                },
                Some('\r') => {
                    self.at += if rest[length..].starts_with("\r\n") { 2 } else { 1 };
                    out.push(if blank { ' ' } else { '\n' });
                }
                Some('\t' | '\n') => {
                    self.at += 1;
                    out.push(' ');
                }
                Some(c) if c != '<' && Some(c) != end => return self.fail(Problem::Character),
                _ => return Ok(out),
            }
        }
    }
    fn entity(&mut self) -> Found<char> {
        let start = self.at;
        self.at += 1;
        let found = if self.next_is("#") {
            let base = if self.next_is("x") { 16 } else { 10 };
            let digits = self.rest();
            let length = digits.find(|c: char| !c.is_digit(base)).unwrap_or(digits.len());
            self.at += length;
            if self.is_end() {
                return self.fail_at(Problem::OpenEntity, start);
            }
            if !self.rest().starts_with(';') {
                return self.fail(Problem::Digit);
            }
            // Führende Nullen dürfen sein. Zu lange Zahlen gibt es als Zeichen nicht.
            let number = digits[..length].trim_start_matches('0');
            u32::from_str_radix(number, base).ok().and_then(char::from_u32).filter(|&c| is_character(c)).ok_or(Error { problem: Problem::Number, at: self.at })?
        } else {
            if self.is_end() {
                return self.fail_at(Problem::OpenEntity, start);
            }
            let at = self.at;
            let name = self.name(Some(Problem::OpenEntity)).map_err(|error| if error.problem == Problem::OpenEntity { Error { at: start, ..error } } else { error })?;
            if !self.rest().starts_with(';') {
                return self.fail(Problem::Semicolon);
            }
            match name {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    self.at = at;
                    return self.fail(Problem::Entity);
                }
            }
        };
        self.at += 1;
        Ok(found)
    }
    /// `=` und ein Wert in Anführungszeichen, der bei `self.at` beginnt. Liefert das Zeichen, das ihn beendet.
    fn value_start(&mut self) -> Found<char> {
        self.gap();
        if !self.next_is("=") {
            return self.fail(if self.rest().starts_with(['"', '\'']) { Problem::Equals } else { Problem::Name });
        }
        self.gap();
        if self.next_is("\"") { Ok('"') } else if self.next_is("'") { Ok('\'') } else { self.fail(Problem::Quote) }
    }
    /// Nach dem Namen: Attribute bis `>` oder `/>`. Sagt, ob das Element damit schon zu ist.
    fn attributes(&mut self) -> Found<(Vec<Attribute<'a>>, bool)> {
        let mut all: Vec<Attribute> = Vec::new();
        let mut seen = alloc::collections::BTreeSet::new();
        let mut twice = false;
        loop {
            let gap = self.gap();
            if self.is_end() {
                return self.fail(Problem::OpenTag);
            }
            let closed = self.next_is("/");
            if self.next_is(">") {
                if twice {
                    return self.fail(Problem::Twice);
                }
                return Ok((all, closed));
            }
            if closed {
                return self.fail(if self.rest().starts_with(GAPS) { Problem::Gap } else if self.is_end() { Problem::OpenTag } else { Problem::TagEnd });
            }
            if !gap {
                return self.fail(if all.is_empty() { Problem::Name } else { Problem::Space });
            }
            let start = self.at;
            let name = self.name(None)?;
            twice |= !seen.insert(name);
            if name == "xmlns:xmlns" {
                return self.fail_at(Problem::Reserved, start);
            }
            let quote = self.value_start()?;
            let start = self.at;
            let value = self.content(Some(quote))?;
            if self.rest().starts_with('<') {
                return self.fail(Problem::Less);
            }
            if self.is_end() {
                return self.fail_at(Problem::OpenText, start);
            }
            self.at += 1;
            self.count()?;
            all.push(Attribute { name, value, space: None });
        }
    }
    /// Die erste Zeile nach `<?xml`
    fn declaration(&mut self) -> Found<&'a str> {
        let start = self.at;
        let mut last = 0;
        loop {
            let before = self.at;
            let gap = self.gap();
            if self.is_end() {
                return self.fail_at(Problem::OpenInstruction, before);
            }
            let end = self.at;
            if self.next_is("?>") {
                return if last == 0 { self.fail_at(Problem::Declaration, end) } else { Ok(self.text[start..end].trim_matches(GAPS)) };
            }
            if !gap {
                return self.fail(Problem::DeclarationSpace);
            }
            let at = self.at;
            // Auch ein falscher Name heißt hier nur: falsch aufgebaut.
            let name = self.name(Some(Problem::OpenInstruction)).map_err(|error| match error.problem {
                Problem::NameStart => Error { problem: Problem::Declaration, ..error },
                _ => error,
            })?;
            let order = match name {
                "version" => 1,
                "encoding" => 2,
                "standalone" => 3,
                _ => return self.fail_at(Problem::DeclarationName, at),
            };
            if last == 0 && order != 1 {
                return self.fail_at(Problem::NoVersion, at);
            }
            if order <= last {
                return self.fail_at(Problem::Declaration, at);
            }
            last = order;
            if self.rest().trim_start_matches(GAPS).starts_with('?') {
                self.gap();
                return self.fail(Problem::Equals);
            }
            let quote = self.value_start()?;
            let at = self.at;
            let value = self.until(if quote == '"' { "\"" } else { "'" }, Problem::OpenText)?;
            if order == 1 && value != "1.0" {
                return self.fail_at(Problem::Version, at);
            }
            if order == 3 && !matches!(value, "yes" | "no") {
                return self.fail_at(Problem::Standalone, at);
            }
        }
    }
}

fn is_gap(text: &str) -> bool {
    text.trim_matches(GAPS).is_empty()
}
/// Namensräume, die gerade gelten: je Vorsilbe mit der Tiefe, aus der sie kommen
#[derive(Default)]
struct Spaces<'a> {
    known: BTreeMap<&'a str, Vec<(usize, Rc<str>)>>,
    order: Vec<(usize, &'a str)>,
}
impl<'a> Spaces<'a> {
    /// Trägt die neuen ein und liefert den des Elements.
    fn enter(&mut self, depth: usize, name: &'a str, attributes: &mut [Attribute<'a>]) -> Result<Rc<str>, Problem> {
        const XML: &str = "http://www.w3.org/XML/1998/namespace";
        for attribute in attributes.iter() {
            let prefix = if attribute.name == "xmlns" { "" } else if let Some(prefix) = attribute.name.strip_prefix("xmlns:") { prefix } else { continue };
            if (prefix == "xml") != (attribute.value == XML) {
                return Err(Problem::Reserved);
            }
            if attribute.value.is_empty() && !prefix.is_empty() {
                return Err(Problem::EmptySpace);
            }
            self.known.entry(prefix).or_default().push((depth, attribute.value.as_str().into()));
            self.order.push((depth, prefix));
        }
        let find = |name: &'a str| {
            let (prefix, local) = split(name);
            match prefix {
                "xml" => return Ok(XML.into()),
                "" if !name.contains(':') => return Ok(self.known.get("").and_then(|all| all.last()).map_or_else(|| "".into(), |found| found.1.clone())),
                _ => {}
            }
            if !local.is_empty() && !local.starts_with(begins_name) {
                return Err(Problem::Name);
            }
            let found = self.known.get(prefix).and_then(|all| all.last()).ok_or(Problem::Prefix)?;
            if local.is_empty() { Err(Problem::Prefix) } else { Ok(found.1.clone()) }
        };
        for attribute in attributes.iter_mut().filter(|attribute| attribute.name.contains(':') && split(attribute.name).0 != "xmlns") {
            attribute.space = Some(find(attribute.name)?);
        }
        if matches!(split(name).0, "xml" | "xmlns") { Err(Problem::Reserved) } else { find(name) }
    }
    fn leave(&mut self, depth: usize) {
        while let Some((_, prefix)) = self.order.pop_if(|known| known.0 >= depth) {
            if let Some(all) = self.known.get_mut(prefix) {
                all.pop();
                if all.is_empty() {
                    self.known.remove(prefix);
                }
            }
        }
    }
}

/// Liest ein ganzes Dokument. Bei einem Fehler hat `to` schon alles davor bekommen.
pub fn read(text: &str, options: &Options, to: &mut impl Build) -> Result<(), Error> {
    let start = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut reader = Reader { text, at: start, count: 0, raw: options.raw, later: None };
    let mut spaces = Spaces::default();
    // Offene Elemente, und ob darin jeder Leerraum bleibt
    let mut open: Vec<(&str, bool)> = Vec::new();
    let mut root = false;
    if reader.rest().strip_prefix("<?xml").is_some_and(|rest| rest.is_empty() || rest.starts_with(GAPS) || rest.starts_with("?")) {
        if reader.rest().len() == 5 {
            return reader.fail_at(Problem::OpenInstruction, start + 2);
        }
        reader.at += 5;
        let content = reader.declaration()?;
        to.instruction("xml", content.into());
    }
    loop {
        let keep = open.last().map_or(options.keep, |parent| parent.1);
        let start = reader.at;
        let raw = &reader.rest()[..reader.rest().find('<').unwrap_or(reader.rest().len())];
        if open.is_empty() {
            if let Some(at) = raw.find(|c| !GAPS.contains(&c)) {
                let rest = &raw[at..];
                if rest == "&" {
                    return reader.fail_at(Problem::OpenEntity, start + at);
                }
                return reader.fail_at(Problem::TopLevel, start + at + if rest.starts_with("&#") { 2 } else { usize::from(rest.starts_with('&')) });
            }
            reader.at += raw.len();
        } else if !raw.is_empty() {
            if !keep && is_gap(raw) {
                reader.at += raw.len();
                to.gap();
            } else {
                // Alles davor muss auch stimmen, der erste Fehler zählt.
                let end = raw.find("]]>").map(|at| start + raw[..at].trim_end_matches(']').len());
                let content = Reader { text, at: start, count: 0, raw: true, later: None }.content(None);
                match (end, content) {
                    (Some(end), Ok(_)) => return reader.fail_at(Problem::SectionEnd, end),
                    (Some(end), Err(error)) if error.at > end => return reader.fail_at(Problem::SectionEnd, end),
                    (_, content) => content.map(|content| reader.count().map(|()| to.text(content)))??,
                }
                reader.at += raw.len();
            }
        }
        if reader.is_end() {
            break;
        }
        let start = reader.at;
        reader.at += 1;
        if reader.is_end() {
            return reader.fail_at(Problem::OpenLess, start);
        }
        if reader.next_is("!") {
            reader.markup(open.is_empty(), start, to)?;
        } else if reader.next_is("?") {
            let at = reader.at;
            let target = reader.name(Some(Problem::OpenInstruction))?;
            if target.eq_ignore_ascii_case("xml") {
                return reader.fail_at(if target == "xml" { Problem::DeclarationPlace } else { Problem::Target }, at);
            }
            if !reader.gap() && !reader.rest().starts_with("?>") {
                return reader.fail(Problem::Name);
            }
            let content = reader.until("?>", Problem::OpenInstruction)?;
            to.instruction(target, lines(content));
        } else if reader.next_is("/") {
            let at = reader.at;
            let Some(&(wanted, _)) = open.last() else { return reader.fail(Problem::Closing) };
            let name = reader.name(Some(Problem::OpenClosing))?;
            let gap = reader.at;
            reader.gap();
            if reader.is_end() {
                return reader.fail_at(Problem::OpenClosing, gap);
            }
            if name != wanted {
                return reader.fail_at(Problem::Mismatch, at);
            }
            if !reader.next_is(">") {
                return reader.fail(Problem::Name);
            }
            spaces.leave(open.len());
            open.pop();
            to.close(true);
            continue;
        } else {
            let at = reader.at;
            let name = reader.name(Some(Problem::OpenTag))?;
            if open.is_empty() && root {
                return reader.fail_at(Problem::SecondRoot, at);
            }
            if open.len() >= options.deepest {
                return reader.fail_at(Problem::Depth, at);
            }
            root = true;
            let (mut attributes, closed) = reader.attributes()?;
            let space = spaces.enter(open.len() + 1, name, &mut attributes).or_else(|problem| reader.fail(problem))?;
            if let Some(problem) = reader.later {
                return reader.fail(problem);
            }
            reader.count()?;
            let keep = match attributes.iter().find(|attribute| attribute.name == "xml:space") {
                Some(attribute) => attribute.value == "preserve" || options.keep,
                None => keep,
            };
            to.open(name, &space, attributes);
            if closed {
                spaces.leave(open.len() + 1);
                to.close(false);
            } else {
                open.push((name, keep));
            }
            continue;
        }
        reader.count()?;
    }
    if !open.is_empty() {
        return reader.fail(Problem::Unclosed);
    }
    if root { Ok(()) } else { reader.fail(Problem::NoRoot) }
}
impl Reader<'_> {
    /// Nach `<!`
    fn markup(&mut self, top: bool, start: usize, to: &mut impl Build) -> Found<()> {
        let rest = self.rest();
        // Das erste Zeichen, das nicht passt. `None`: passt oder ist mittendrin zu Ende.
        let differs = |wanted: &str| wanted.bytes().zip(rest.bytes()).position(|(a, b)| a != b);
        if rest.is_empty() {
            return self.fail_at(Problem::OpenLess, start + 1);
        }
        if rest.starts_with('-') {
            if let Some(at) = differs("--") {
                return self.fail_at(Problem::Comment, self.at + at);
            }
            if !self.next_is("--") {
                return self.fail_at(Problem::OpenComment, start + 1);
            }
            let content = self.until("--", Problem::OpenComment)?;
            if !self.next_is(">") {
                return self.fail(Problem::Comment);
            }
            to.comment(lines(content));
        } else if rest.starts_with('[') {
            if let Some(at) = differs("[CDATA[") {
                return self.fail_at(Problem::Section, self.at + at);
            }
            if !self.next_is("[CDATA[") {
                return self.fail_at(Problem::OpenData, start + 1);
            }
            if top {
                return self.fail(Problem::TopLevel);
            }
            let content = self.until("]]>", Problem::OpenData)?;
            to.data(lines(content));
        } else if self.next_is("DOCTYPE") {
            if !self.gap() {
                return if self.rest().starts_with(in_name) { self.fail_at(Problem::Markup, start + 2) } else { self.fail(Problem::Space) };
            }
            return self.fail(Problem::Doctype);
        } else {
            return self.fail(Problem::Markup);
        }
        Ok(())
    }
}
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

struct Growing {
    tree: Tree,
    open: Vec<Id>,
}
impl Growing {
    fn add(&mut self, kind: Kind) -> Id {
        let new = self.tree.create(kind);
        self.tree.append(self.open.last().copied().unwrap_or(DOCUMENT), new);
        new
    }
}
impl Build for Growing {
    fn open(&mut self, name: &str, _space: &str, attributes: Vec<Attribute>) {
        let attributes = attributes.into_iter().map(|attribute| (attribute.name.into(), attribute.value)).collect();
        let new = self.add(Kind::Element { name: name.into(), attributes });
        self.open.push(new);
    }
    fn close(&mut self, _own: bool) {
        self.open.pop();
    }
    fn text(&mut self, text: String) {
        self.add(Kind::Text(text));
    }
    fn data(&mut self, text: String) {
        self.add(Kind::Data(text));
    }
    fn comment(&mut self, text: String) {
        self.add(Kind::Comment(text));
    }
    fn instruction(&mut self, target: &str, content: String) {
        self.add(Kind::Instruction { target: target.into(), content });
    }
}
/// `keep`: Leerraum zwischen Elementen behalten
pub fn parse(text: &str, keep: bool) -> Result<Tree, Error> {
    let mut to = Growing { tree: Tree::new(), open: Vec::new() };
    read(text, &Options { keep, raw: false, deepest: usize::MAX }, &mut to)?;
    Ok(to.tree)
}
