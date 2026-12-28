// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen so, wie shlwapi und urlmon mit ihnen umgehen: Auch Pfade und Adressen ohne Rechner sind welche.
use crate::uri::{self, simplify};
use alloc::{format, string::String, vec::Vec};

pub const UNESCAPE: u32 = 0x1000_0000;
pub const ESCAPE: u32 = 0x2000_0000;
const DONT_SIMPLIFY: u32 = 0x0800_0000;
pub const ONLY_SPACES: u32 = 0x0400_0000;
const NOT_EXTRA: u32 = 0x0200_0000;
const PERCENT: u32 = 0x1000;
const SEGMENT: u32 = 0x2000;
const UTF8: u32 = 0x4_0000;
const PATH_URL: u32 = 0x1_0000;

/// `URL_SCHEME_*`, der Reihe nach ab 1. Adressen ohne Rechner und Ordner erkennt man an `true`.
const SCHEMES: [(&str, bool); 26] = [("ftp", false), ("http", false), ("gopher", false), ("mailto", true), ("news", false), ("nntp", false), ("telnet", false), ("wais", false),
    ("file", false), ("mk", false), ("https", false), ("shell", true), ("snews", false), ("local", false), ("javascript", true), ("vbscript", true), ("about", true), ("res", false),
    ("ms-shell-rooted", false), ("ms-shell-idlist", false), ("hcp", false), ("ms-shell-device", false), ("*", false), ("search-ms", false), ("search", false),
    ("knownfolder", false)];
const FILE: u32 = 9;
const JAVASCRIPT: u32 = 15;
const VBSCRIPT: u32 = 16;

/// Wo das Protokoll aufhört. Hier darf es auch mit einer Ziffer anfangen, anders als bei WinINet.
pub fn end(text: &str) -> Option<usize> {
    let end = text.find(':')?;
    (end > 1 && text[..end].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))).then_some(end)
}
pub fn kind(scheme: &str) -> u32 {
    SCHEMES.iter().position(|one| one.0.eq_ignore_ascii_case(scheme)).map_or(0, |at| at as u32 + 1)
}
fn kind_of(text: &str) -> Option<u32> {
    end(text).map(|end| kind(&text[..end]))
}
pub fn is_opaque(text: &str) -> bool {
    kind_of(text).is_some_and(|kind| kind > 0 && SCHEMES[kind as usize - 1].1)
}
fn is_drive(text: &str) -> bool {
    matches!(text.as_bytes(), [letter, b':' | b'|', ..] if letter.is_ascii_alphabetic())
}
pub fn is_path(text: &str) -> bool {
    is_drive(text) || text.starts_with("\\\\")
}
/// Wo Abfrage oder Raute anfangen. Bei Dateien gehört die Raute zum Namen, und ohne Rechner gibt es beides nicht.
fn extra(text: &str, kind: Option<u32>) -> usize {
    match kind {
        Some(FILE) => text.find('?'),
        Some(kind) if kind > 0 && SCHEMES[kind as usize - 1].1 => None,
        _ => text.find(['?', '#']),
    }
    .unwrap_or(text.len())
}

#[derive(Clone, Copy, PartialEq)]
enum Set {
    /// Pfad bei http und Verwandten
    Path,
    /// Pfad bei fremden Protokollen
    Strange,
    /// Pfad ohne Protokoll davor
    Relative,
    /// Abfrage und Raute
    Extra,
    Opaque,
    /// Dasselbe, aber `/` bleibt
    Script,
    /// Ein einzelner Name zwischen zwei `/`
    Segment,
    /// Nach `file:`, auch die Abfrage
    File,
    /// Aus einem Pfad auf der Platte
    Disk,
}
fn put(text: &str, set: Set, flags: u32, out: &mut String) {
    for c in text.chars() {
        let on = match c {
            ' ' => true,
            _ if flags & ONLY_SPACES != 0 => false,
            '%' => flags & PERCENT != 0 || set == Set::Disk,
            '/' => matches!(set, Set::Opaque | Set::Segment),
            '\\' if matches!(set, Set::Path | Set::File) => {
                out.push('/');
                continue;
            }
            '#' => matches!(set, Set::Segment | Set::File | Set::Disk),
            '?' => matches!(set, Set::Segment | Set::Opaque | Set::Script),
            '[' | ']' | '&' | '\\' => true,
            '\u{80}'.. if flags & UTF8 != 0 => {
                c.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| *out += &format!("%{byte:02X}"));
                continue;
            }
            _ => c < ' ' || "<>\"{}|^`".contains(c) || ('\x7f'..='\u{ff}').contains(&c),
        };
        if on { *out += &format!("%{:02X}", u32::from(c)) } else { out.push(c) }
    }
}
/// `%XX` wird zum Zeichen, je nach Wunsch in Latin-1 oder UTF-8.
pub fn unescape(text: &str, flags: u32) -> String {
    let (text, rest) = text.split_at(if flags & NOT_EXTRA != 0 { extra(text, None) } else { text.len() });
    let (mut out, mut bytes, mut at) = (String::new(), Vec::new(), 0);
    let done = |bytes: &mut Vec<u8>, out: &mut String| {
        match flags & UTF8 != 0 {
            true => *out += &String::from_utf8_lossy(bytes),
            false => out.extend(bytes.iter().map(|&byte| char::from(byte))),
        }
        bytes.clear();
    };
    while let Some(c) = text[at..].chars().next() {
        let value = text.get(at + 1..at + 3).filter(|hex| c == '%' && hex.bytes().all(|c| c.is_ascii_hexdigit())).and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(value) = value {
            bytes.push(value);
            at += 3;
            continue;
        }
        done(&mut bytes, &mut out);
        out.push(c);
        at += c.len_utf8();
    }
    done(&mut bytes, &mut out);
    out + rest
}

/// Ein Pfad als Adresse
pub fn from_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut out = String::from(if is_drive(&path) { "file:///" } else if path.starts_with('/') && !path.starts_with("//") { "file://" } else { "file:" });
    put(&path, Set::Disk, 0, &mut out);
    out
}
/// Der Pfad zu einer Adresse mit `file:`
pub fn to_path(url: &str) -> Option<String> {
    let rest = &url[end(url).filter(|_| kind_of(url) == Some(FILE))? + 1..];
    let rest = rest[..extra(rest, Some(FILE))].replace('/', "\\");
    let local = |path: &str| match path.strip_prefix('\\') {
        Some(drive) if is_drive(drive) => format!("{}:{}", &drive[..1], &drive[2..]),
        _ => path.into(),
    };
    let path = match rest.strip_prefix("\\\\") {
        Some("\\") => String::new(),
        Some(drive) if is_drive(drive) => format!("{}:{}", &drive[..1], &drive[2..]),
        Some(path) if path.starts_with('\\') => local(path),
        Some(path) if path.get(..10).is_some_and(|host| host.eq_ignore_ascii_case("localhost\\")) => local(&path[9..]),
        Some(_) => rest,
        None => local(&rest),
    };
    Some(unescape(&path, 0)).filter(|path| !path.contains('\0'))
}
fn trimmed(text: &str) -> String {
    let text: String = text.chars().filter(|c| !"\t\r\n".contains(*c)).collect();
    text.trim_matches(|c| c <= ' ').into()
}
/// `file:` braucht drei Schrägstriche, auch wenn einer fehlt.
fn file(text: &str) -> String {
    let rest = &text[5..];
    let path = rest.trim_start_matches(['/', '\\']);
    if is_drive(path) { format!("file:///{path}") } else { format!("file:{rest}") }
}
pub fn canonical(text: &str, flags: u32) -> String {
    let text = trimmed(text);
    if is_path(&text) {
        // Umgeschrieben ist er dann schon.
        return finish(&from_path(&text), Set::File, flags & (UNESCAPE | DONT_SIMPLIFY));
    }
    let kind = kind_of(&text);
    let text = if kind == Some(FILE) { file(&text) } else { text };
    if kind == Some(FILE) && flags & PATH_URL != 0 {
        return format!("file://{}", to_path(&text).unwrap_or_default());
    }
    let Some(end) = end(&text) else { return finish(&text, Set::Relative, flags) };
    let (head, rest) = (text[..=end].to_ascii_lowercase(), &text[end + 1..]);
    if kind == Some(FILE) {
        return finish(&format!("{head}{rest}"), Set::File, flags);
    }
    if !is_opaque(&text) && rest.starts_with("//") {
        let stop = 2 + rest[2..].find(['/', '?', '#', '\\']).unwrap_or(rest.len() - 2);
        let is_known = is_usual(&text[..end]);
        let (own, path) = (host(&text[..end], &rest[2..stop]), &rest[stop..]);
        let slash = if path.starts_with(['/', '\\']) { "" } else { "/" };
        return finish(&format!("{head}//{own}{slash}{path}"), if is_known { Set::Path } else { Set::Strange }, flags);
    }
    let is_script = matches!(kind, Some(JAVASCRIPT | VBSCRIPT));
    // Hier hilft es nicht, nur die Leerzeichen zu wollen.
    let flags = if is_opaque(&text) { flags & !ONLY_SPACES } else { flags };
    finish(&format!("{head}{rest}"), if is_script { Set::Script } else { Set::Opaque }, flags)
}
/// ftp, gopher, http und https
fn is_usual(scheme: &str) -> bool {
    matches!(uri::kind(scheme), 1..=4)
}
/// Der Rechner klein und ohne den üblichen Port. Bei fremden Protokollen wissen wir nicht, ob es darauf ankommt.
fn host(scheme: &str, host: &str) -> String {
    if !is_usual(scheme) {
        return host.into();
    }
    let (user, host) = host.split_at(host.rfind('@').map_or(0, |at| at + 1));
    let usual = format!(":{}", uri::scheme(uri::kind(scheme)).map_or(0, |one| one.1));
    let host = host.strip_suffix(&usual[..]).or(host.strip_suffix(':')).unwrap_or(host);
    format!("{user}{}", host.to_ascii_lowercase())
}
/// Ordner auflösen, dann umschreiben
fn finish(text: &str, set: Set, flags: u32) -> String {
    let after = end(text).map_or(0, |end| end + 1);
    let start = match set {
        Set::Relative => 0,
        Set::Opaque | Set::Script => after,
        // Über das Laufwerk führt kein `..` hinaus.
        Set::File if text.get(8..).is_some_and(is_drive) => 10,
        Set::File => 7,
        _ => after + 2 + text[after + 2..].find('/').or(text[after + 2..].find('\\')).unwrap_or(0),
    };
    let (head, rest) = text.split_at(start.min(text.len()));
    let (path, extra) = rest.split_at(extra(rest, kind_of(text)));
    let is_opaque = matches!(set, Set::Opaque | Set::Script);
    let path = if matches!(set, Set::Path | Set::File) { path.replace('\\', "/") } else { path.into() };
    let path = if is_opaque || flags & DONT_SIMPLIFY != 0 && path != ".." { path } else { simplify(&path, set != Set::Path) };
    let plain = |text: &str, is_extra: bool| if flags & UNESCAPE != 0 && !(is_extra && flags & NOT_EXTRA != 0) { unescape(text, flags) } else { text.into() };
    let (path, extra) = (plain(&path, false), plain(extra, true));
    let mut out = String::from(head);
    if flags & (ESCAPE | ONLY_SPACES) == 0 {
        return out + &path + &extra;
    }
    put(&path, set, flags, &mut out);
    if set == Set::File || flags & ONLY_SPACES != 0 { put(&extra, if set == Set::File { Set::File } else { Set::Extra }, flags, &mut out) } else { out += &extra }
    out
}
pub fn combine(base: &str, relative: &str, flags: u32) -> String {
    let (base, relative) = (trimmed(base), trimmed(relative));
    let base = if is_path(&base) { from_path(&base) } else if kind_of(&base) == Some(FILE) { file(&base) } else { base };
    if is_path(&relative) {
        return canonical(&relative, flags);
    }
    // Hier steht das Laufwerk da, wo sonst der Rechner steht: Beides verlässt man mit `..` nicht.
    let base = if base.starts_with("file:///") && is_drive(&base[8..]) { format!("file://{}", &base[8..]) } else { base };
    canonical(&uri::join(&base, &relative).unwrap_or(relative), flags)
}
/// Nur umschreiben, sonst nichts anfassen
pub fn escape(text: &str, flags: u32) -> String {
    let mut out = String::new();
    if flags & SEGMENT != 0 {
        put(text, Set::Segment, flags, &mut out);
        return out;
    }
    let Some(end) = end(text) else {
        let path = if text == ".." { "../".into() } else { text.strip_prefix("\\\\").map_or(text.into(), |rest| format!("/\\{rest}")) };
        let stop = extra(&path, None);
        put(&path[..stop], Set::Relative, flags, &mut out);
        return out + &path[stop..];
    };
    let text = if kind_of(text) == Some(FILE) { file(text) } else { format!("{}{}", text[..end].to_ascii_lowercase(), &text[end..]) };
    let is_hierarchy = !is_opaque(&text) && (text[end + 1..].starts_with("//") || kind_of(&text) == Some(FILE));
    if !is_hierarchy {
        out += &text[..=end];
        put(&text[end + 1..], Set::Opaque, flags, &mut out);
        return out;
    }
    let kind = kind_of(&text);
    let host = end + 3;
    let start = host + text[host..].find(['/', '?', '#', '\\']).unwrap_or(text.len() - host);
    let stop = start + extra(&text[start..], kind);
    out += &text[..start];
    if start == stop {
        out.push('/');
    }
    put(&text[start..stop], if kind == Some(FILE) { Set::File } else if is_usual(&text[..end]) { Set::Path } else { Set::Strange }, flags, &mut out);
    if flags & ONLY_SPACES != 0 { put(&text[stop..], Set::Extra, flags, &mut out) } else { out += &text[stop..] }
    out
}
/// `UrlIs`
pub fn is(text: &str, what: u32) -> bool {
    // mk, javascript, vbscript, about und res
    const NO_HISTORY: [u32; 5] = [10, JAVASCRIPT, VBSCRIPT, 17, 18];
    let Some((kind, end)) = kind_of(text).zip(end(text)) else { return false };
    match what {
        0 => true,
        1 => is_opaque(text),
        2 => NO_HISTORY.contains(&kind),
        3 => kind == FILE,
        5 => {
            let rest = &text[end + 1..extra(text, None)];
            let path = rest.strip_prefix("//").map_or(rest, |rest| &rest[rest.find('/').unwrap_or(rest.len())..]);
            path.is_empty() || path.ends_with('/')
        }
        6 => text.split('#').next().is_some_and(|text| text.contains('?')),
        _ => false,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// Solche Adressen haben diesen Teil nie.
    Never,
    Here,
    /// Nach so einem Teil kann man nicht fragen.
    Unknown,
}
/// `UrlGetPart`
pub fn part(text: &str, which: u32) -> Result<String, Missing> {
    let end = end(text);
    let extra = || {
        let query = text[extra(text, None)..].strip_prefix('?').unwrap_or_default();
        query.split('#').next().unwrap_or_default().into()
    };
    match which {
        1 => return Ok(end.map_or(String::new(), |end| text[..end].to_ascii_lowercase())),
        2..=5 => {}
        6 => return Ok(extra()),
        _ => return Err(Missing::Unknown),
    }
    let end = end.filter(|end| text[end + 1..].starts_with("//")).ok_or(Missing::Never)?;
    let is_file = kind(&text[..end]) == FILE;
    if is_file && which != 2 || !is_file && !is_usual(&text[..end]) {
        return Err(Missing::Never);
    }
    let found = uri::split(text).map_err(|_| Missing::Never)?;
    let range = match which {
        2 if is_file => Some(found.host.unwrap_or_default()),
        2 => found.host,
        3 => found.user,
        4 => found.password,
        _ => return found.host.and_then(|host| text[host.end..found.path.start].strip_prefix(':')).map(Into::into).ok_or(Missing::Here),
    };
    range.map(|range| text[range].into()).ok_or(Missing::Here)
}
/// `UrlApplyScheme`. `None`: Es steht schon eins davor, oder keins passt.
pub fn apply(text: &str, flags: u32) -> Option<String> {
    const DEFAULT: u32 = 1;
    const GUESS: u32 = 2;
    const GUESS_FILE: u32 = 4;
    const FORCE: u32 = 8;
    if end(text).is_some() && flags & FORCE == 0 {
        return None;
    }
    if flags & GUESS_FILE != 0 && is_path(text) {
        return Some(from_path(text));
    }
    let starts = |start: &str| text.get(..start.len()).is_some_and(|text| text.eq_ignore_ascii_case(start));
    match flags & GUESS != 0 {
        true if starts("www.") => return Some(format!("http://{text}")),
        true if starts("ftp.") => return Some(format!("ftp://{text}")),
        _ => {}
    }
    (flags & DEFAULT != 0 || flags == 0).then(|| format!("http://{text}"))
}
