// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen zerlegen und zusammensetzen, so wie WinHTTP
use alloc::{format, string::String};
use core::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// Weder http noch https noch ftp
    Scheme,
    Address,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http = 1,
    Https = 2,
    Ftp = 3,
}
impl Scheme {
    pub fn read(text: &str) -> Option<Self> {
        [("http", Scheme::Http), ("https", Scheme::Https), ("ftp", Scheme::Ftp)].into_iter().find(|one| one.0.eq_ignore_ascii_case(text)).map(|one| one.1)
    }
    pub fn port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
            Scheme::Ftp => 0, // Das meldet auch Windows so.
        }
    }
}
/// Wo in der Adresse was steht. Was fehlt, ist leer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    pub scheme: Range<usize>,
    pub kind: Scheme,
    pub user: Range<usize>,
    pub password: Range<usize>,
    pub host: Range<usize>,
    pub port: u16,
    pub path: Range<usize>,
    /// Ab dem Fragezeichen oder der Raute
    pub extra: Range<usize>,
}
pub fn split(url: &str) -> Result<Parts, Bad> {
    let end = url.find(':').ok_or(Bad::Scheme)?;
    let kind = Scheme::read(&url[..end]).ok_or(Bad::Scheme)?;
    let start = end + 3;
    let rest = url[end + 1..].strip_prefix("//").ok_or(Bad::Address)?;
    let stop = start + rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let extra = stop + url[stop..].find(['?', '#']).unwrap_or(url.len() - stop);
    let (mut user, mut password, mut host) = (start..start, start..start, start..stop);
    if let Some(at) = url[host.clone()].find('@') {
        let colon = url[start..start + at].find(':').unwrap_or(at);
        user = start..start + colon;
        password = (start + colon + 1).min(start + at)..start + at;
        host.start = start + at + 1;
    }
    let text = &url[host.clone()];
    let length = match text.starts_with('[') {
        true => text.find(']').ok_or(Bad::Address)? + 1,
        false => text.find(':').unwrap_or(text.len()),
    };
    let port = match text[length..].strip_prefix(':') {
        Some("") => kind.port(),
        Some(port) if port.bytes().all(|c| c.is_ascii_digit()) => port.parse().map_err(|_| Bad::Address)?,
        None if length == text.len() => kind.port(),
        _ => return Err(Bad::Address),
    };
    if length == 0 {
        return Err(Bad::Address);
    }
    host.end = host.start + length;
    Ok(Parts { scheme: 0..end, kind, user, password, host, port, path: stop..extra, extra: extra..url.len() })
}

/// Ein Ziel, das wir ansprechen können
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub secure: bool,
    /// Klein geschrieben, IPv6 ohne Klammern
    pub host: String,
    pub port: u16,
    /// Pfad samt Abfrage, mindestens `/`
    pub path: String,
}
impl Target {
    /// `None` auch bei Adressen, die nichts mit HTTP zu tun haben
    pub fn read(url: &str) -> Option<Target> {
        let parts = split(url).ok().filter(|parts| parts.kind != Scheme::Ftp)?;
        let host = &url[parts.host.clone()];
        if !is_host(host) {
            return None;
        }
        let path = &url[parts.path.start..];
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(Target { secure: parts.kind == Scheme::Https, host: plain(host), port: parts.port, path: format!("{slash}{}", escape(path, Escape::ALL)) })
    }
    /// `host:port`, wenn der Port nicht der übliche ist
    pub fn authority(&self) -> String {
        let host = bracket(&self.host);
        if self.port == if self.secure { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }
    pub fn url(&self) -> String {
        format!("http{}://{}{}", if self.secure { "s" } else { "" }, self.authority(), self.path)
    }
    /// Wohin `location` von hier aus zeigt (RFC 3986, 5.2)
    pub fn follow(&self, location: &str) -> Option<Target> {
        let location = location.split('#').next().unwrap_or_default().trim();
        if location.find(':').is_some_and(|colon| !location[..colon].contains(['/', '?'])) {
            return Target::read(location);
        }
        if location.starts_with("//") {
            return Target::read(&format!("http{}:{location}", if self.secure { "s" } else { "" }));
        }
        let base = self.path.split('?').next().unwrap_or("/");
        let path = match location.chars().next() {
            None => self.path.clone(),
            Some('/') => location.into(),
            Some('?') => format!("{base}{location}"),
            _ => format!("{}{location}", &base[..base.rfind('/').map_or(0, |at| at + 1)]),
        };
        Some(Target { path: escape(&dots(&path), Escape::ALL), ..self.clone() })
    }
}
/// Löst `.` und `..` auf.
pub fn dots(path: &str) -> String {
    let end = path.find('?').unwrap_or(path.len());
    let (mut out, last) = (alloc::vec::Vec::new(), path[..end].split('/').count() - 1);
    for (at, part) in path[..end].split('/').enumerate() {
        match part {
            "." | ".." => {
                if part == ".." && out.len() > 1 {
                    out.pop();
                }
                if at == last {
                    out.push("");
                }
            }
            part => out.push(part),
        }
    }
    let joined = out.join("/");
    format!("{}{joined}{}", if joined.starts_with('/') { "" } else { "/" }, &path[end..])
}
/// Name oder Adresse eines Rechners, wie ihn eine Verbindung braucht
pub fn is_host(host: &str) -> bool {
    match host.strip_prefix('[').and_then(|host| host.strip_suffix(']')) {
        Some(address) => address.split('%').next().is_some_and(|address| address.parse::<core::net::Ipv6Addr>().is_ok()),
        None => host.parse::<core::net::Ipv6Addr>().is_ok()
            || !host.is_empty() && !host.chars().any(|c| c.is_control() || " \"#%/:<>?@[\\]^`{|}".contains(c)),
    }
}
/// Namen mit Umlauten so, wie sie im Netz heißen: `xn--...` (RFC 3492)
pub fn ascii(host: &str) -> Option<String> {
    let parts: Option<alloc::vec::Vec<_>> = host.to_lowercase().split(['.', '\u{3002}']).map(|part| if part.is_ascii() { Some(part.into()) } else { puny(part) }).collect();
    parts.map(|parts| parts.join("."))
}
fn puny(part: &str) -> Option<String> {
    const BASE: u32 = 36;
    if part.chars().count() > 63 || part.contains(char::is_control) {
        return None;
    }
    let basic: String = part.chars().filter(char::is_ascii).collect();
    let mut out = format!("xn--{basic}{}", if basic.is_empty() { "" } else { "-" });
    let (mut n, mut delta, mut bias, mut done) = (128, 0u32, 72, basic.len() as u32);
    while (done as usize) < part.chars().count() {
        let next = part.chars().map(u32::from).filter(|&c| c >= n).min()?;
        delta += (next - n) * (done + 1);
        n = next;
        for c in part.chars().map(u32::from) {
            delta += u32::from(c < n);
            if c == n {
                let (mut rest, mut step) = (delta, BASE);
                loop {
                    let limit = step.saturating_sub(bias).clamp(1, 26);
                    let digit = if rest < limit { rest } else { limit + (rest - limit) % (BASE - limit) };
                    out.push(char::from(if digit < 26 { b'a' + digit as u8 } else { b'0' + digit as u8 - 26 }));
                    if rest < limit {
                        break;
                    }
                    (rest, step) = ((rest - limit) / (BASE - limit), step + BASE);
                }
                // Wie weit es zum nächsten Zeichen ist, hängt davon ab, wie weit es bisher war.
                delta /= if done == basic.len() as u32 { 700 } else { 2 };
                delta += delta / (done + 1);
                bias = 0;
                while delta > 35 * 26 / 2 {
                    (delta, bias) = (delta / 35, bias + BASE);
                }
                bias += 36 * delta / (delta + 38);
                (delta, done) = (0, done + 1);
            }
        }
        (delta, n) = (delta + 1, n + 1);
    }
    Some(out).filter(|out| out.len() <= 63)
}
/// Klein und ohne Klammern
pub fn plain(host: &str) -> String {
    host.trim_start_matches('[').trim_end_matches(']').to_lowercase()
}
pub fn bracket(host: &str) -> String {
    if host.contains(':') { format!("[{host}]") } else { host.into() }
}

/// Was in Pfad und Abfrage umgeschrieben wird
#[derive(Clone, Copy)]
pub struct Escape {
    pub path: bool,
    pub query: bool,
    /// Auch Prozentzeichen
    pub percent: bool,
    /// Auch die Raute
    pub hash: bool,
}
impl Escape {
    pub const ALL: Self = Escape { path: true, query: true, percent: false, hash: false };
}
/// Schreibt Zeichen, die in einer Anfrage nichts zu suchen haben, als `%XX`. Was die Anfrage zerreißen könnte, immer.
pub fn escape(text: &str, what: Escape) -> String {
    let (mut out, mut in_query) = (String::new(), false);
    for c in text.chars() {
        in_query |= c == '?';
        let on = if in_query { what.query } else { what.path };
        if c <= ' ' && (on || c != ' ') || c == '\x7f' || !c.is_ascii() || on && "\"<>[\\]^`{|}".contains(c) || c == '%' && what.percent || c == '#' && what.hash {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| out += &format!("%{byte:02X}"));
        } else {
            out.push(c);
        }
    }
    out
}
/// Macht aus `%XX` wieder Zeichen. Was kein Text ergibt, bleibt stehen.
pub fn unescape(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), alloc::vec::Vec::new(), 0);
    while let Some(&byte) = bytes.get(at) {
        let value = text.get(at + 1..at + 3).filter(|hex| byte == b'%' && hex.bytes().all(|c| c.is_ascii_hexdigit())).and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(value.unwrap_or(byte));
        at += if value.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| text.into())
}
