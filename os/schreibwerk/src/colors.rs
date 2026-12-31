// SPDX-License-Identifier: GPL-2.0-or-later
//! Farben für JSON, XML, INI, Batch und Markdown. Immer eine Zeile, dazu eine Zahl, was aus der Zeile davor noch offen ist.
use alloc::vec::Vec;
use core::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Language {
    Json,
    Xml,
    Ini,
    Batch,
    Markdown,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    /// Namen: Schlüssel, Tags, Befehle, die Zeichen von Markdown
    Name,
    /// Überschriften und Abschnitte, fett
    Title,
    /// Text in Anführungszeichen und Code in Markdown
    Text,
    Number,
    Comment,
    Bold,
    Italic,
}
/// Nichts mehr offen
pub const START: u8 = 0;
const COMMENT: u8 = 1;
const TAG: u8 = 2;
const FENCE: u8 = 3;

pub fn language(name: &str) -> Option<Language> {
    let ending = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ending.as_str() {
        "json" | "jsonc" | "webmanifest" => Language::Json,
        "xml" | "html" | "htm" | "svg" | "xaml" | "xhtml" | "xsd" | "xsl" | "csproj" | "vcxproj" | "props" | "config" | "manifest" => Language::Xml,
        "ini" | "inf" | "cfg" | "conf" | "reg" | "toml" | "properties" | "url" | "desktop" => Language::Ini,
        "bat" | "cmd" => Language::Batch,
        "md" | "markdown" => Language::Markdown,
        _ => return None,
    })
}

type Inks = Vec<(Range<usize>, Ink)>;

/// Welche Teile der Zeile eine Farbe haben, der Reihe nach, und was danach offen ist
pub fn line(language: Language, open: u8, text: &str) -> (Inks, u8) {
    let mut out = Vec::new();
    let open = match language {
        Language::Json => json(text, open, &mut out),
        Language::Xml => xml(text, open, &mut out),
        Language::Ini => {
            ini(text, &mut out);
            START
        }
        Language::Batch => {
            batch(text, &mut out);
            START
        }
        Language::Markdown => markdown(text, open, &mut out),
    };
    out.retain(|(range, _)| !range.is_empty());
    (out, open)
}

/// Wo das `"` oder `'` wieder zugeht, auch am Ende der Zeile
fn quoted(text: &str, start: usize, escapes: bool) -> usize {
    let bytes = text.as_bytes();
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' if escapes => at += 1,
            byte if byte == bytes[start] => return at + 1,
            _ => {}
        }
        at += 1;
    }
    text.len()
}
fn while_in(text: &str, start: usize, fits: impl Fn(char) -> bool) -> usize {
    text[start..].find(|c| !fits(c)).map_or(text.len(), |end| start + end)
}
fn number(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_')
}

fn json(text: &str, open: u8, out: &mut Inks) -> u8 {
    let mut at = 0;
    if open == COMMENT {
        let Some(end) = text.find("*/") else {
            out.push((0..text.len(), Ink::Comment));
            return COMMENT;
        };
        at = end + 2;
        out.push((0..at, Ink::Comment));
    }
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let end = match c {
            '"' => {
                let end = quoted(text, at, true);
                let key = text[end..].trim_start().starts_with(':');
                out.push((at..end, if key { Ink::Name } else { Ink::Text }));
                end
            }
            '/' if rest.starts_with("//") => {
                out.push((at..text.len(), Ink::Comment));
                return START;
            }
            '/' if rest.starts_with("/*") => match rest[2..].find("*/") {
                Some(end) => {
                    out.push((at..at + end + 4, Ink::Comment));
                    at + end + 4
                }
                None => {
                    out.push((at..text.len(), Ink::Comment));
                    return COMMENT;
                }
            },
            '-' | '0'..='9' => {
                let end = while_in(text, at, number);
                out.push((at..end, Ink::Number));
                end
            }
            c if c.is_alphabetic() => {
                let end = while_in(text, at, char::is_alphanumeric);
                if ["true", "false", "null"].contains(&&text[at..end]) {
                    out.push((at..end, Ink::Number));
                }
                end
            }
            c => at + c.len_utf8(),
        };
        at = end;
    }
    START
}

fn xml(text: &str, mut open: u8, out: &mut Inks) -> u8 {
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if open == COMMENT || rest.starts_with("<!--") {
            // `<!-->` ist noch nicht zu Ende.
            let skip = if open == COMMENT { 0 } else { 4 };
            let end = rest[skip..].find("-->").map(|end| at + skip + end + 3);
            out.push((at..end.unwrap_or(text.len()), Ink::Comment));
            open = if end.is_some() { START } else { COMMENT };
            at = end.unwrap_or(text.len());
        } else if open == TAG {
            let c = rest.chars().next().unwrap_or(' ');
            at = match c {
                '>' => {
                    out.push((at..at + 1, Ink::Name));
                    open = START;
                    at + 1
                }
                '"' | '\'' => {
                    let end = quoted(text, at, false);
                    out.push((at..end, Ink::Text));
                    end
                }
                '/' | '?' => {
                    out.push((at..at + 1, Ink::Name));
                    at + 1
                }
                c => at + c.len_utf8(),
            };
        } else if let Some(start) = rest.find(['<', '&']) {
            at += start;
            if text[at..].starts_with("<!--") {
                continue;
            }
            if text.as_bytes()[at] == b'&' {
                let end = while_in(text, at + 1, |c| c.is_ascii_alphanumeric() || c == '#');
                let done = text[end..].starts_with(';');
                if done {
                    out.push((at..end + 1, Ink::Number));
                }
                at = end + usize::from(done);
            } else {
                let end = while_in(text, at + 1, |c| !c.is_whitespace() && !matches!(c, '>' | '<' | '"'));
                out.push((at..end, Ink::Name));
                open = TAG;
                at = end;
            }
        } else {
            break;
        }
    }
    open
}

fn ini(text: &str, out: &mut Inks) {
    let start = text.len() - text.trim_start().len();
    let line = &text[start..];
    if line.starts_with([';', '#']) {
        out.push((start..text.len(), Ink::Comment));
    } else if line.starts_with('[') {
        out.push((start..line.find(']').map_or(text.len(), |end| start + end + 1), Ink::Title));
    } else {
        // In einer `.reg` steht der Name in Anführungszeichen und darf ein `=` haben.
        let from = if line.starts_with('"') { quoted(text, start, true) } else { start };
        let Some(sign) = text[from..].find(['=', ':']).map(|at| from + at) else {
            return;
        };
        out.push((start..text[..sign].trim_end().len().max(start), Ink::Name));
        let value = while_in(text, sign + 1, char::is_whitespace);
        let ink = match text[value..].chars().next() {
            Some('"' | '\'') => Ink::Text,
            Some(c) if (c.is_ascii_digit() || c == '-') && text[value..].trim_end().chars().all(number) => Ink::Number,
            _ => return,
        };
        out.push((value..text.len(), ink));
    }
}

const COMMANDS: [&str; 44] = ["assoc", "attrib", "break", "call", "cd", "chcp", "chdir", "choice", "cls", "copy", "date", "defined", "del", "dir", "do", "echo", "else", "endlocal", "erase", "errorlevel", "exist", "exit", "for", "goto", "if",
    "in", "md", "mkdir", "move", "not", "pause", "popd", "pushd", "rd", "ren", "rename", "rmdir", "robocopy", "set", "setlocal", "shift", "start", "title", "xcopy"];
fn batch(text: &str, out: &mut Inks) {
    let start = text.len() - text.trim_start_matches([' ', '\t', '@']).len();
    let line = &text[start..];
    let is = |word: &str| line.get(..word.len()).is_some_and(|head| head.eq_ignore_ascii_case(word)) && !line[word.len()..].starts_with(char::is_alphanumeric);
    if line.starts_with("::") || is("rem") {
        return out.push((start..text.len(), Ink::Comment));
    }
    if line.starts_with(':') {
        return out.push((start..text.len(), Ink::Title));
    }
    let mut at = start;
    // Hinter `echo` ist alles Text, nur Variablen nicht.
    let mut quiet = false;
    while let Some(c) = text[at..].chars().next() {
        at = match c {
            '%' | '!' => {
                let inner = while_in(text, at + 1, |c| c != '%' && c != '!' && !c.is_whitespace());
                let short = while_in(text, at, |c| c == '%');
                let end = if text[inner..].starts_with(c) && inner > at + 1 {
                    inner + 1
                } else if c == '%' {
                    // `%1`, `%~dp0` und `%%i`
                    while_in(text, short, |c| c == '~') + while_in(text, while_in(text, short, |c| c == '~'), |c| c.is_ascii_alphanumeric()) - while_in(text, short, |c| c == '~')
                } else {
                    at + 1
                };
                if end > at + 1 {
                    out.push((at..end, Ink::Number));
                }
                end
            }
            '"' => {
                // Variablen gelten auch in Anführungszeichen, darum nur bis zur nächsten.
                let end = quoted(text, at, false);
                let end = text[at + 1..end].find('%').map_or(end, |stop| at + 1 + stop);
                out.push((at..end, Ink::Text));
                end
            }
            '&' | '|' | '(' | ')' => {
                quiet = false;
                at + 1
            }
            c if c.is_alphanumeric() => {
                let end = while_in(text, at, |c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '\\'));
                let word = text[at..end].to_ascii_lowercase();
                if !quiet && COMMANDS.binary_search(&word.as_str()).is_ok() {
                    out.push((at..end, Ink::Name));
                    quiet = matches!(word.as_str(), "echo" | "title");
                }
                end
            }
            c => at + c.len_utf8(),
        };
    }
}

fn markdown(text: &str, open: u8, out: &mut Inks) -> u8 {
    let start = text.len() - text.trim_start().len();
    let line = &text[start..];
    if line.starts_with("```") || line.starts_with("~~~") {
        out.push((start..text.len(), Ink::Text));
        return if open == FENCE { START } else { FENCE };
    }
    if open == FENCE {
        out.push((0..text.len(), Ink::Text));
        return FENCE;
    }
    let signs = line.bytes().take_while(|byte| *byte == b'#').count();
    if (1..=6).contains(&signs) && line[signs..].starts_with([' ', '\t']) {
        out.push((start..text.len(), Ink::Title));
        return START;
    }
    let mut at = start;
    if line.starts_with('>') {
        out.push((start..start + 1, Ink::Name));
        at += 1;
    } else if let Some(len) = super::markdown::marker(line) {
        out.push((start..start + len, Ink::Name));
        at += len;
        if [" [ ] ", " [x] ", " [X] "].iter().any(|check| text[at..].starts_with(check)) {
            out.push((at + 1..at + 4, Ink::Name));
            at += 4;
        }
    }
    for (range, kind) in super::markdown::signs(&text[at..]) {
        out.push((range.start + at..range.end + at, kind));
    }
    START
}
