// SPDX-License-Identifier: GPL-2.0-or-later
//! Kopfzeilen
use crate::{body::Body, Broken};
use alloc::{format, string::String, vec::Vec};

/// Bekannte Kopfzeilen. In dieser Reihenfolge verschickt und zeigt sie auch Windows, alle anderen stehen dahinter.
const KNOWN: [&str; 51] = ["Cache-Control", "Connection", "Date", "Keep-Alive", "Pragma", "Trailer", "Transfer-Encoding", "Upgrade", "Via", "Warning", "Allow",
    "Content-Length", "Content-Type", "Content-Encoding", "Content-Language", "Content-Location", "Content-MD5", "Content-Range", "Expires", "Last-Modified",
    // Nur Anfragen
    "Accept", "Accept-Charset", "Accept-Encoding", "Accept-Language", "Authorization", "Cookie", "Expect", "From", "Host", "If-Match", "If-Modified-Since",
    "If-None-Match", "If-Range", "If-Unmodified-Since", "Max-Forwards", "Proxy-Authorization", "Referer", "Range", "TE", "Translate", "User-Agent",
    // Nur Antworten
    "Accept-Ranges", "Age", "ETag", "Location", "Proxy-Authenticate", "Retry-After", "Server", "Set-Cookie", "Vary", "WWW-Authenticate"];

/// So viel darf vor dem Rumpf höchstens stehen.
pub const LONGEST: usize = 1 << 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Headers(pub Vec<(String, String)>);
fn place(name: &str) -> usize {
    KNOWN.iter().position(|known| known.eq_ignore_ascii_case(name)).unwrap_or(KNOWN.len())
}
/// Name einer Kopfzeile, ohne Zeichen, die sie zerreißen könnten
pub fn is_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}
pub fn is_value(value: &str) -> bool {
    !value.contains(['\r', '\n', '\0'])
}
impl Headers {
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |one| one.0.eq_ignore_ascii_case(name)).map(|one| &one.1[..])
    }
    pub fn get<'a>(&'a self, name: &'a str) -> Option<&'a str> {
        self.all(name).next()
    }
    /// Hinten an die gleichnamigen, sonst an ihren Platz
    pub fn add(&mut self, name: &str, value: &str) {
        let place = place(name);
        let at = self.0.iter().rposition(|one| self::place(&one.0) <= place).map_or(0, |at| at + 1);
        self.0.insert(at, (name.into(), value.into()));
    }
    /// Ganz ans Ende, egal wie bekannt der Name ist
    pub fn push(&mut self, name: &str, value: &str) {
        self.0.push((name.into(), value.into()));
    }
    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|one| !one.0.eq_ignore_ascii_case(name));
        self.0.len() < before
    }
    pub fn set(&mut self, name: &str, value: &str) {
        self.remove(name);
        self.add(name, value);
    }
    /// An dieselbe Stelle wie bisher, sonst ans Ende
    pub fn put(&mut self, name: &str, value: &str) {
        match self.0.iter_mut().find(|one| one.0.eq_ignore_ascii_case(name)) {
            Some(one) => one.1 = value.into(),
            None => self.push(name, value),
        }
    }
    /// Steht dieses Wort in der Liste einer Kopfzeile?
    pub fn says(&self, name: &str, word: &str) -> bool {
        self.all(name).flat_map(|value| value.split(',')).any(|one| one.trim().eq_ignore_ascii_case(word))
    }
    /// Alle Zeilen, jede mit diesem Ende
    pub fn text(&self, end: &str) -> String {
        self.0.iter().map(|(name, value)| format!("{name}: {value}{end}")).collect()
    }
}

fn base64(text: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    text.as_bytes().chunks(3).flat_map(|part| {
        let bits = (0..3).fold(0, |bits, at| bits << 8 | usize::from(*part.get(at).unwrap_or(&0)));
        (0..4).map(move |at| if at <= part.len() { char::from(LETTERS[bits >> (18 - 6 * at) & 63]) } else { '=' })
    }).collect()
}
/// Anmeldung mit Name und Kennwort, der Wert für `Authorization`
pub fn basic(name: &str, password: &str) -> String {
    format!("Basic {}", base64(&format!("{name}:{password}")))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// `HTTP/1.1`
    pub version: String,
    pub code: u16,
    pub reason: String,
    pub headers: Headers,
    /// Dieselben Zeilen in der Reihenfolge des Servers
    pub received: Headers,
}
impl Head {
    /// Liest den Kopf einer Antwort. Liefert auch, wie viele Bytes er hatte. `None`: Es fehlt noch etwas.
    pub fn read(bytes: &[u8]) -> Result<Option<(Head, usize)>, Broken> {
        // Schon am Anfang zu sehen, ob da ein HTTP-Server spricht.
        if !bytes.iter().zip(b"HTTP/").all(|(a, b)| a == b) {
            return Err(Broken);
        }
        // Manche Server beenden Zeilen nur mit \n.
        let end = bytes.windows(2).take(LONGEST).enumerate().find_map(|(at, two)| match two {
            b"\n\n" => Some(at + 2),
            b"\n\r" if bytes.get(at + 2) == Some(&b'\n') => Some(at + 3),
            _ => None,
        });
        let Some(end) = end else { return if bytes.len() > LONGEST { Err(Broken) } else { Ok(None) } };
        // Jedes Byte ein Zeichen, dann geht nichts verloren.
        let text: String = bytes[..end].iter().map(|&byte| byte as char).collect();
        let mut lines = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line));
        let mut first = lines.next().unwrap_or_default().splitn(3, ' ');
        let version = first.next().unwrap_or_default();
        let code = first.next().filter(|code| code.len() == 3).and_then(|code| code.parse().ok()).filter(|code| (100..=999).contains(code)).ok_or(Broken)?;
        if !matches!(version.as_bytes(), [b'H', b'T', b'T', b'P', b'/', b'0'..=b'9', b'.', b'0'..=b'9']) {
            return Err(Broken);
        }
        let mut head = Head { version: version.into(), code, reason: first.next().unwrap_or_default().trim().into(), ..Head::default() };
        for line in lines.filter(|line| !line.is_empty()) {
            let (name, value) = line.split_once(':').ok_or(Broken)?;
            // Auch mit Leerzeichen davor: Damit ließen sich Zeilen an Prüfungen vorbeischmuggeln.
            if !is_name(name) || !is_value(value) {
                return Err(Broken);
            }
            head.headers.add(name, value.trim());
            head.received.push(name, value.trim());
        }
        Ok(Some((head, end)))
    }
    /// Wie der Rumpf danach endet (RFC 9112, 6.3)
    pub fn body(&self, method: &str) -> Result<Body, Broken> {
        if method == "HEAD" || self.code < 200 || matches!(self.code, 204 | 304) {
            return Ok(Body::length(0));
        }
        if let Some(coding) = self.headers.get("Transfer-Encoding") {
            // Beides zugleich ist ein Angriff oder ein Fehler. Die Stücke gelten.
            return if coding.trim().eq_ignore_ascii_case("chunked") && self.headers.all("Transfer-Encoding").count() == 1 { Ok(Body::chunks()) } else { Err(Broken) };
        }
        let mut lengths = self.headers.all("Content-Length").flat_map(|value| value.split(',')).map(str::trim);
        let Some(length) = lengths.next() else { return Ok(Body::until_end()) };
        if length.is_empty() || !length.bytes().all(|c| c.is_ascii_digit()) || lengths.any(|other| other != length) {
            return Err(Broken);
        }
        length.parse().map(Body::length).map_err(|_| Broken)
    }
    /// Bleibt die Verbindung danach offen?
    pub fn keeps(&self) -> bool {
        if self.version == "HTTP/1.0" { self.headers.says("Connection", "keep-alive") } else { !self.headers.says("Connection", "close") }
    }
    pub fn text(&self, end: &str) -> String {
        format!("{} {} {}{end}{}{end}", self.version, self.code, self.reason, self.headers.text(end))
    }
}
