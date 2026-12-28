// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Befehl `curl`, bedient wie das Vorbild, das auch Windows mitbringt. Die Zahlen am Ende sind dieselben. Das Netz macht unsere WinHTTP.
#![no_std]
#![no_main]
extern crate alloc;
use client as _; // Speicher und Panik

mod options;
#[allow(dead_code)]
#[path = "../../cmd/src/sys.rs"]
mod sys;
mod web;
#[path = "../../ssh/src/words.rs"]
mod words;

use alloc::{format, string::{String, ToString}, vec::Vec};
use core::sync::atomic::Ordering::Relaxed;
use http::url::{split as parts, unescape, Target};
use options::{Options, HELP};
use web::{Handle, FAULTS};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
/// Endzahl und was dazu zu sagen ist
pub struct Fail(pub i32, pub String);
pub fn fail<T>(code: i32, text: impl Into<String>) -> Result<T, Fail> {
    Err(Fail(code, text.into()))
}

/// Macht aus einem Fehler von WinHTTP den von curl.
fn explain(error: u32, target: &Target) -> Fail {
    let host = &target.host;
    let (code, text) = match error {
        12002 => (28, "Der Server hat zu lange gebraucht.".into()),
        12005 | 12006 => (3, "Diese Adresse ist nicht gültig.".into()),
        12007 => (6, format!("{host} ist nicht zu finden.")),
        12029 => (7, format!("Keine Verbindung zu {host} auf Port {}.", target.port)),
        12030 => (56, "Die Verbindung ist abgebrochen.".into()),
        12152 => (52, "Der Server hat nichts Brauchbares geantwortet.".into()),
        12156 => (47, "Zu viele Umleitungen.".into()),
        12175 => match FAULTS.load(Relaxed) {
            0 | 0x8000_0000 => (35, format!("{host} und dieser PC finden keine gemeinsame sichere Verschlüsselung.")),
            faults => {
                let known = [(0x10, "Es gilt für einen anderen Server."), (0x20, "Es ist abgelaufen oder gilt noch nicht."), (0x40, "Es ist nicht für Server gedacht."),
                    (4, "Der Aussteller hat es zurückgezogen, vielleicht wurde es gestohlen."), (8, "Niemand, dem dieser PC vertraut, bürgt dafür."), (2, "Es ist beschädigt oder seine Unterschrift stimmt nicht.")];
                let why = known.iter().filter(|one| faults & one.0 != 0).map(|one| one.1).collect::<Vec<_>>().join(" ");
                (60, format!("Das Zertifikat von {host} ist ungültig. {why}\r\nVielleicht liest jemand mit. Mit -k geht es trotzdem."))
            }
        },
        error => (56, sys::message(error)),
    };
    Fail(code, text)
}

/// Wohin die Antwort geht
struct Output {
    handle: u64,
    is_file: bool,
    is_console: bool,
    /// Anfang eines Zeichens, dessen Rest noch kommt
    rest: Vec<u8>,
}
impl Output {
    fn give(&mut self, bytes: &[u8]) -> Result<(), Fail> {
        if !self.is_console {
            return if sys::write_all(self.handle, bytes) { Ok(()) } else { fail(23, format!("Das lässt sich nicht speichern: {}", sys::message(sys::last_error()))) };
        }
        if bytes.contains(&0) {
            return fail(23, "Das ist kein Text. Mit -o DATEI landet es in einer Datei.");
        }
        self.rest.extend_from_slice(bytes);
        let whole = match core::str::from_utf8(&self.rest) {
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            _ => self.rest.len(),
        };
        sys::write(1, &String::from_utf8_lossy(&self.rest[..whole]), false);
        self.rest.drain(..whole);
        Ok(())
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        if self.is_file {
            sys::close(self.handle);
        }
    }
}

fn one(options: &Options, session: &Handle, url: &str, file: Option<&Option<String>>) -> Result<i32, Fail> {
    let url = if url.contains("://") { url.into() } else { format!("http://{url}") };
    let Some(target) = Target::read(&url) else {
        let is_other = url.split_once("://").is_some_and(|(kind, _)| !matches!(&kind.to_lowercase()[..], "http" | "https"));
        return if is_other { fail(1, "Hier gehen nur Adressen mit http und https.") } else { fail(3, format!("{url} ist keine gültige Adresse.")) };
    };
    let why = |error| explain(error, &target);
    let bad = |what: &str| { let text = format!("So geht das nicht: {what}"); move |_| Fail(2, text) };
    let name = match file {
        Some(None) => {
            let name = target.path.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
            // Der Server darf nicht bestimmen, in welchem Ordner etwas landet.
            if name.is_empty() || name.contains(['\\', ':']) {
                return fail(23, "In der Adresse steht kein Dateiname. Mit -o DATEI geht es.");
            }
            Some(String::from(name))
        }
        Some(Some(name)) => Some(name.clone()).filter(|name| name != "-"),
        None => None,
    };
    let method = options.method.as_deref().unwrap_or(if options.head { "HEAD" } else if options.data.is_some() { "POST" } else { "GET" });
    let connect = session.connect(&target.host, target.port).map_err(why)?;
    let request = connect.request(method, &target.path, if options.old { "HTTP/1.0" } else { "HTTP/1.1" }, target.secure).map_err(bad(method))?;
    const IGNORE: u32 = 31;
    const DISABLE: u32 = 63;
    const REVOCATION: u32 = 79;
    const MAY_BE_UNKNOWN: u32 = 155;
    const UNPACK: u32 = 118;
    const POLICY: u32 = 88;
    const REDIRECTS: u32 = 89;
    const NAME: u32 = 0x1000;
    const PASSWORD: u32 = 0x1001;
    let set = |option, value| request.set(option, value).map_err(why);
    // Kekse behält das Vorbild auch nicht von selbst.
    set(DISABLE, if options.follow { 1 } else { 3 })?;
    set(POLICY, 2)?;
    set(REDIRECTS, options.redirects.unwrap_or(50))?;
    if options.insecure {
        set(IGNORE, 0x3300)?;
    } else {
        // Zurückgezogene Zertifikate gelten nicht. Ist darüber nichts herauszufinden, geht es weiter.
        set(REVOCATION, 1)?;
        set(MAY_BE_UNKNOWN, 1)?;
    }
    if options.compressed {
        set(UNPACK, 3)?;
    }
    let given = parts(&url).ok().filter(|parts| parts.user.end > parts.user.start).map(|parts| (unescape(&url[parts.user]), unescape(&url[parts.password])));
    let user = options.user.as_ref().map(|user| user.split_once(':').map_or((user.clone(), String::new()), |(name, password)| (name.into(), password.into()))).or(given);
    if let Some((name, password)) = user {
        request.set_text(NAME, &name).map_err(why)?;
        request.set_text(PASSWORD, &password).map_err(why)?;
    }
    request.add("Accept: */*").map_err(why)?;
    if options.data.is_some() {
        request.add("Content-Type: application/x-www-form-urlencoded").map_err(why)?;
    }
    for line in &options.headers {
        request.add(line).map_err(bad(line))?;
    }
    let start = sys::ticks();
    FAULTS.store(0, Relaxed);
    request.send(options.data.as_deref().unwrap_or_default()).map_err(why)?;

    const CODE: u32 = 19;
    const LENGTH: u32 = 5;
    const ENCODING: u32 = 29;
    const LINES: u32 = 22;
    const KIND: u32 = 1;
    let code: u32 = request.header(CODE).and_then(|code| code.parse().ok()).unwrap_or(0);
    let length: Option<u64> = request.header(LENGTH).filter(|_| method != "HEAD" && code != 304).and_then(|length| length.trim().parse().ok());
    if options.fail && code >= 400 {
        return fail(22, format!("Der Server antwortet mit Fehler {code}."));
    }
    let mut output = match &name {
        Some(name) => {
            let handle = sys::open(name, sys::Open::Write).map_err(|error| Fail(23, format!("{name}: {}", sys::message(error))))?;
            Output { handle, is_file: true, is_console: false, rest: Vec::new() }
        }
        None => Output { handle: sys::standard(1), is_file: false, is_console: sys::is_console(sys::standard(1)), rest: Vec::new() },
    };
    if options.head || options.include {
        output.give(request.header(LINES).unwrap_or_default().as_bytes())?;
    }
    let shows = output.is_file && !options.silent && sys::is_console(sys::standard(2));
    let (mut total, mut buffer, mut told) = (0u64, Vec::new(), 0);
    let mut result = Ok(0);
    loop {
        if let Err(error) = request.read(&mut buffer) {
            result = Err(why(error));
            break;
        }
        if buffer.is_empty() {
            break;
        }
        output.give(&buffer)?;
        total += buffer.len() as u64;
        if options.longest.is_some_and(|longest| sys::ticks() - start > longest as u64) {
            result = fail(28, "Es hat zu lange gedauert.");
            break;
        }
        if shows && sys::ticks() - told > 200 {
            told = sys::ticks();
            let size = format!("{},{} MB", total / 1_000_000, total / 100_000 % 10);
            sys::write(2, &length.filter(|&length| length > 0).map_or(format!("\r{size}    "), |length| format!("\r{} %, {size}    ", total * 100 / length)), false);
        }
    }
    if shows && told > 0 {
        sys::write(2, "\r                              \r", false);
    }
    // WinHTTP meldet nicht, wenn etwas fehlt.
    if result.is_ok() && request.header(ENCODING).is_none() && length.is_some_and(|length| total < length) {
        result = fail(18, format!("Die Verbindung ist zu früh zu Ende, es fehlen {} Bytes.", length.unwrap_or(0) - total));
    }
    if let Some(format) = &options.format {
        let text = format.replace("%{http_code}", &format!("{code:03}")).replace("%{response_code}", &format!("{code:03}")).replace("%{size_download}", &total.to_string())
            .replace("%{url_effective}", &request.url().unwrap_or_default()).replace("%{content_type}", &request.header(KIND).unwrap_or_default())
            .replace("\\n", "\r\n").replace("\\r", "\r").replace("\\t", "\t").replace("%%", "%");
        sys::write(1, &text, false);
    }
    result
}
fn work() -> Result<i32, Fail> {
    let words = words::words(&sys::command_line());
    let options = Options::read(&words)?;
    if options.help {
        sys::write(1, HELP, false);
        return Ok(0);
    }
    if options.urls.is_empty() {
        return fail(2, "Es fehlt die Adresse. Mehr mit curl --help");
    }
    let start = |error| Fail(2, sys::message(error));
    let agent = options.agent.clone().unwrap_or_else(|| format!("NyuOS-curl/{}", env!("CARGO_PKG_VERSION")));
    let session = Handle::session(&agent, options.proxy.as_deref()).map_err(start)?;
    session.set_times(options.connect.or(options.longest).unwrap_or(0), options.longest.unwrap_or(0)).map_err(start)?;
    if options.protocols != 0 {
        const PROTOCOLS: u32 = 84;
        session.set(PROTOCOLS, options.protocols).map_err(start)?;
    }
    let mut code = 0;
    for (at, url) in options.urls.iter().enumerate() {
        code = one(&options, &session, url, options.files.get(at)).unwrap_or_else(|Fail(code, text)| {
            if !options.silent || options.show_errors {
                sys::write(2, &format!("curl: ({code}) {text}\r\n"), false);
            }
            code
        });
    }
    Ok(code)
}
#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let code = work().unwrap_or_else(|Fail(code, text)| {
        sys::write(2, &format!("curl: {text}\r\n"), false);
        code
    });
    ExitProcess(code as u32)
}
