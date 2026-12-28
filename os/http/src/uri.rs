// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen jeder Art, so wie WinINet und shlwapi sie zerlegen, säubern und zusammensetzen
use alloc::{format, string::String, vec::Vec};
use core::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Kein Protokoll zu erkennen, oder nach `http:` fehlt der Rechner
    Scheme,
    Address,
}
/// `INTERNET_SCHEME_*`, der Reihe nach ab 1, mit dem üblichen Port
const SCHEMES: [(&str, u16); 11] = [("ftp", 21), ("gopher", 0), ("http", 80), ("https", 443), ("file", 0), ("news", 0), ("mailto", 0), ("socks", 1080), ("javascript", 0),
    ("vbscript", 0), ("res", 0)];
pub const FILE: i32 = 5;
const MAIL: i32 = 7;
pub fn kind(scheme: &str) -> i32 {
    SCHEMES.iter().position(|one| one.0.eq_ignore_ascii_case(scheme)).map_or(-1, |at| at as i32 + 1)
}
pub fn scheme(kind: i32) -> Option<(&'static str, u16)> {
    SCHEMES.get(usize::try_from(kind).ok()?.checked_sub(1)?).copied()
}
/// Wo das Protokoll aufhört. Ein einzelner Buchstabe ist ein Laufwerk.
pub fn scheme_end(text: &str) -> Option<usize> {
    let end = text.find(':')?;
    let name = &text[..end];
    (end > 1 && name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))).then_some(end)
}

/// Wo in der Adresse was steht. `None`: gibt es dort nicht.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    pub scheme: Range<usize>,
    pub kind: i32,
    pub user: Option<Range<usize>>,
    pub password: Option<Range<usize>>,
    pub host: Option<Range<usize>>,
    pub port: u16,
    pub path: Range<usize>,
    pub extra: Range<usize>,
}
pub fn split(url: &str) -> Result<Parts, Bad> {
    // Hier darf auch ein einzelnes Zeichen ein Protokoll sein.
    let end = scheme_end(url).or((url.as_bytes().get(1) == Some(&b':') && url.as_bytes()[0].is_ascii_alphanumeric()).then_some(1)).ok_or(Bad::Scheme)?;
    let kind = kind(&url[..end]);
    let mut found = Parts { scheme: 0..end, kind, user: None, password: None, host: None, port: scheme(kind).map_or(0, |one| one.1), path: end + 1..url.len(), extra: url.len()..url.len() };
    let rest = &url[end + 1..];
    if !rest.starts_with("//") {
        return match kind {
            1..=4 => Err(Bad::Scheme),
            MAIL => {
                let at = rest.find('@').map(|at| end + 1 + at);
                found.user = at.map(|at| end + 1..at);
                (found.host, found.path) = (Some(at.map_or(end + 1, |at| at + 1)..url.len()), url.len()..url.len());
                Ok(found)
            }
            9 | 10 => {
                (found.host, found.path) = (Some(end + 1..url.len()), url.len()..url.len());
                Ok(found)
            }
            _ => Ok(found),
        };
    }
    let start = end + 3;
    let stop = start + url[start..].find(['/', '?', '#', '\\']).unwrap_or(url.len() - start);
    let extra = if kind == FILE { url.len() } else { stop + url[stop..].find(['?', '#']).unwrap_or(url.len() - stop) };
    (found.path, found.extra) = (stop..extra, extra..url.len());
    let mut host = start..stop;
    if let Some(at) = url[host.clone()].rfind('@') {
        let colon = url[start..start + at].find(':');
        found.user = Some(start..start + colon.unwrap_or(at)).filter(|_| colon != Some(0));
        found.password = colon.map(|colon| start + colon + 1..start + at);
        host.start = start + at + 1;
    }
    let text = &url[host.clone()];
    let length = match text.starts_with('[') {
        true => text.find(']').ok_or(Bad::Address)? + 1,
        false => text.find(':').unwrap_or(text.len()),
    };
    match text[length..].strip_prefix(':') {
        Some("") => {}
        Some(port) => found.port = Some(port).filter(|port| port.bytes().all(|c| c.is_ascii_digit())).and_then(|port| port.parse().ok()).ok_or(Bad::Address)?,
        None if text.len() > length => return Err(Bad::Address),
        None => {}
    }
    host.end = host.start + length;
    if host.is_empty() && matches!(kind, 1..=4) {
        return Err(Bad::Scheme);
    }
    found.host = (!host.is_empty()).then_some(host);
    Ok(found)
}

#[derive(Clone, Copy, Debug)]
pub struct Clean {
    /// `%XX` wird erst zum Zeichen und dann, wo nötig, neu umgeschrieben.
    pub unescape: bool,
    pub escape: bool,
    /// Nur Leerzeichen, dafür auch in der Abfrage
    pub only_spaces: bool,
    /// Auch Prozentzeichen
    pub percent: bool,
    /// `.` und `..` auflösen
    pub dots: bool,
}
impl Clean {
    pub const USUAL: Clean = Clean { unescape: false, escape: true, only_spaces: false, percent: false, dots: true };

    fn write(&self, text: &str, is_extra: bool, out: &mut String) {
        let plain = if self.unescape { super::url::unescape(text) } else { text.into() };
        let text = &plain[..];
        for c in text.chars() {
            let on = self.escape && match self.only_spaces {
                true => c == ' ',
                false => !is_extra && (c <= ' ' || "<>\"{}|^`".contains(c) || ('\x7f'..='\u{ff}').contains(&c) || c == '%' && self.percent),
            };
            if on { *out += &format!("%{:02X}", u32::from(c)) } else { out.push(c) }
        }
    }
}
/// Löst `.` und `..` auf. Was über den Anfang hinausführt, bleibt mit `keep` stehen.
pub fn simplify(path: &str, keep: bool) -> String {
    let (mut out, last) = (Vec::new(), path.split('/').count() - 1);
    let first = usize::from(path.starts_with('/'));
    for (at, part) in path.split('/').enumerate() {
        match part {
            "." => {}
            ".." if out.len() > first && out.last() != Some(&"..") => drop(out.pop()),
            ".." if !keep => {}
            part => {
                out.push(part);
                if part != ".." {
                    continue;
                }
            }
        }
        if at == last {
            out.push("");
        }
    }
    out.join("/")
}
/// Eine Adresse so, wie ein Browser sie zeigt
pub fn canonical(text: &str, how: Clean) -> String {
    let text: String = text.chars().filter(|c| !"\t\r\n".contains(*c)).collect();
    let mut text = text.trim_matches(|c| c <= ' ');
    while let Some(rest) = text.strip_suffix("%20").filter(|_| how.unescape) {
        text = rest.trim_end_matches(|c| c <= ' ');
    }
    let dots = |path: &str| if how.dots { simplify(path, true) } else { path.into() };
    let mut out = String::new();
    let end = scheme_end(text);
    let own = end.map_or(0, |end| kind(&text[..end]));
    let Some(end) = end.filter(|&end| own != FILE && text[end + 1..].starts_with("//")) else {
        let (head, rest) = text.split_at(end.map_or(0, |end| end + 1));
        out += &head.to_ascii_lowercase();
        // Was nach `mailto:` oder `javascript:` steht, geht uns nichts an.
        let clean = Clean { escape: how.escape && (end.is_none() || own == FILE), ..how };
        let extra = rest.find(['?', '#']).unwrap_or(rest.len());
        clean.write(&if end.is_none() { dots(&rest[..extra]) } else { rest[..extra].into() }, false, &mut out);
        clean.write(&rest[extra..], true, &mut out);
        return out;
    };
    let (name, rest) = (text[..end].to_ascii_lowercase(), &text[end + 3..]);
    let stop = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let (user, host) = rest[..stop].rfind('@').map_or(("", &rest[..stop]), |at| rest[..stop].split_at(at + 1));
    // Bei fremden Protokollen wissen wir nicht, ob es auf Groß und Klein ankommt.
    let host = if matches!(own, 1..=4) {
        let usual = format!(":{}", scheme(own).map_or(0, |one| one.1));
        host.strip_suffix(&usual[..]).or(host.strip_suffix(':')).unwrap_or(host).to_ascii_lowercase()
    } else {
        host.into()
    };
    out = format!("{name}://{user}{host}");
    let extra = stop + rest[stop..].find(['?', '#']).unwrap_or(rest.len() - stop);
    let path = rest[stop..extra].replace('\\', "/");
    how.write(&if path.is_empty() { "/".into() } else { dots(&path) }, false, &mut out);
    how.write(&rest[extra..], true, &mut out);
    out
}
/// Wohin `relative` von `base` aus zeigt
pub fn combine(base: &str, relative: &str, how: Clean) -> String {
    let (base, relative) = (base.trim_matches(|c| c <= ' '), relative.trim_matches(|c| c <= ' '));
    canonical(&join(base, relative).unwrap_or(relative.into()), how)
}
/// Zusammengesetzt, aber noch nicht gesäubert. `None`: `relative` gilt für sich allein.
pub(crate) fn join(base: &str, relative: &str) -> Option<String> {
    let end = scheme_end(base)?;
    // `http:c` meint dasselbe wie `c`, wenn es dasselbe Protokoll ist.
    let relative = match scheme_end(relative) {
        Some(own) if base[..end].eq_ignore_ascii_case(&relative[..own]) && !relative[own + 1..].starts_with("//") => &relative[own + 1..],
        Some(_) => return None,
        None => relative,
    };
    if !base[end + 1..].starts_with("//") {
        return Some(format!("{base}{relative}"));
    }
    let start = end + 3;
    let host = start + base[start..].find(['/', '?', '#', '\\']).unwrap_or(base.len() - start);
    let extra = host + base[host..].find(['?', '#']).unwrap_or(base.len() - host);
    let folder = host + base[host..extra].rfind(['/', '\\']).map_or(0, |at| at + 1);
    let slashed = relative.replace('\\', "/");
    Some(match &slashed {
        text if text.starts_with("//") => return Some(format!("{}:{relative}", &base[..end])),
        text if text.starts_with('?') => return Some(format!("{}{relative}", &base[..extra])),
        text if text.starts_with('#') => return Some(format!("{}{relative}", base.split('#').next().unwrap_or(base))),
        text => {
            let stop = text.find(['?', '#']).unwrap_or(text.len());
            let path = if text.starts_with('/') { text[..stop].into() } else { format!("{}{}", if folder == host { "/" } else { &base[host..folder] }, &text[..stop]) };
            format!("{}{}{}", &base[..host], simplify(&path, false), &relative[stop..])
        }
    })
}
/// Der Pfad auf der Platte zu dem, was nach `file://` steht
pub fn file(path: &str) -> String {
    let path = super::url::unescape(path).replace('/', "\\");
    let bytes: Vec<u8> = path.bytes().take(3).collect();
    if matches!(bytes[..], [b'\\', letter, b':' | b'|'] if letter.is_ascii_alphabetic()) { path[1..].into() } else { path }
}
