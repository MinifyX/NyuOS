// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Anfrage samt Umleitungen und Keksen. Die Leitung selbst macht WinHTTP.
use crate::{cookies, errors::*, node::*, sys, sys::{wide, Letters}};
use alloc::{format, string::String, sync::Arc, vec, vec::Vec};
use client::last_error;
use core::{ptr::null, sync::atomic::Ordering::SeqCst};
use http::{head::{basic, Headers}, url::Target};

#[bridge::import]
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, host: *const u16, port: u16, reserved: u32) -> u64;
    fn WinHttpOpenRequest(connect: u64, method: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const nt::Word, flags: u32) -> u64;
    fn WinHttpCloseHandle(handle: u64) -> i32;
    fn WinHttpSetOption(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32;
    fn WinHttpQueryOption(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32;
    fn WinHttpSetTimeouts(handle: u64, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSetStatusCallback(handle: u64, callback: u64, filter: u32, reserved: u64) -> u64;
    fn WinHttpSendRequest(request: u64, headers: *const u16, length: u32, optional: *const u8, optional_length: u32, total: u32, context: u64) -> i32;
    fn WinHttpReceiveResponse(request: u64, reserved: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, level: u32, name: *const u16, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32;
    fn WinHttpQueryDataAvailable(request: u64, count: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
    fn WinHttpWriteData(request: u64, buffer: *const u8, length: u32, count: *mut u32) -> i32;
}
pub const SECURE: u32 = 0x80_0000;
pub const RELOAD: u32 = 0x8000_0000;
pub const NO_CACHE: u32 = 0x100;
const NO_COOKIES: u32 = 0x8_0000;
const NO_REDIRECT: u32 = 0x20_0000;
const RESYNC: u32 = 0x800;
/// Eigene Einstellungen unseres WinHTTP
const EXACT_HEADERS: u32 = 0x4e79_0002;
const READY: u32 = 0x4e79_0003;
const KEEP: u32 = 0x40_0000;
const NO_AUTH: u32 = 0x4_0000;
const MOST_HOPS: u32 = 10;
/// `SECURITY_FLAG_IGNORE_REVOCATION`
const NO_REVOCATION: u32 = 0x80;

pub fn open(proxy: Option<&(String, String)>) -> Result<u64, u32> {
    const NAMED: u32 = 3;
    const DIRECT: u32 = 1;
    let texts = proxy.map(|(servers, bypass)| (wide(servers), wide(bypass)));
    let (servers, bypass) = texts.as_ref().map_or((null(), null()), |(servers, bypass)| (servers.as_ptr(), bypass.as_ptr()));
    match unsafe { WinHttpOpen(null(), if proxy.is_some() { NAMED } else { DIRECT }, servers, bypass, 0) } {
        0 => Err(last_error()),
        session => {
            unsafe { WinHttpSetStatusCallback(session, news as *const () as u64, u32::MAX, 0) };
            Ok(session)
        }
    }
}
pub fn close(session: u64) {
    unsafe { WinHttpCloseHandle(session) };
}

/// Verbindung und Anfrage bei WinHTTP
pub struct Line {
    connect: u64,
    request: u64,
}
impl Drop for Line {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.request);
            WinHttpCloseHandle(self.connect);
        }
    }
}
fn did(result: i32) -> Result<(), u32> {
    if result == 0 { Err(last_error()) } else { Ok(()) }
}
impl Line {
    fn new(session: u64, method: &str, to: &Target) -> Result<Line, u32> {
        unsafe {
            let connect = WinHttpConnect(session, wide(&to.host).as_ptr(), to.port, 0);
            if connect == 0 {
                return Err(last_error());
            }
            let request = WinHttpOpenRequest(connect, wide(method).as_ptr(), wide(&to.path).as_ptr(), null(), null(), null(), if to.secure { SECURE } else { 0 });
            if request == 0 {
                let error = last_error();
                WinHttpCloseHandle(connect);
                return Err(error);
            }
            Ok(Line { connect, request })
        }
    }
    /// Wer gerade darauf wartet, bekommt einen Fehler.
    pub fn cancel(&self) {
        unsafe { WinHttpCloseHandle(self.request) };
    }
    fn set(&self, option: u32, value: u32) -> Result<(), u32> {
        did(unsafe { WinHttpSetOption(self.request, option, (&raw const value).cast(), 4) })
    }
    fn set_text(&self, option: u32, text: &str) -> Result<(), u32> {
        let text = wide(text);
        did(unsafe { WinHttpSetOption(self.request, option, text.as_ptr().cast(), text.len() as u32 - 1) })
    }
    /// Der Kopf der Antwort, wie ihn der Server geschickt hat. WinHTTP ordnet ihn sonst um.
    pub fn raw_answer(&self, end: &str) -> Result<String, u32> {
        let mut units = vec![0u16; 512];
        loop {
            let mut length = units.len() as u32 * 2;
            match did(unsafe { WinHttpQueryOption(self.request, EXACT_HEADERS, units.as_mut_ptr().cast(), &mut length) }) {
                Err(INSUFFICIENT_BUFFER) if length as usize > units.len() * 2 => units.resize(length as usize / 2, 0),
                Err(error) => return Err(error),
                Ok(()) => break,
            }
        }
        let text = unsafe { Letters::W.read(units.as_ptr().cast(), None) }.unwrap_or_default();
        let first = format!("{} {} {}", self.text(18, None, &mut 0)?, self.status(), self.text(20, None, &mut 0)?);
        // Mit Nullen getrennt steht am Ende keine zweite.
        Ok(format!("{first}{end}{}{}", text.replace("\r\n", end), if end == "\0" { "" } else { end }))
    }
    /// Angaben zur Antwort oder zur Anfrage als Bytes, Text in UTF-16 samt Null
    pub fn query(&self, level: u32, name: Option<&str>, index: &mut u32) -> Result<Vec<u8>, u32> {
        let name = name.map(wide);
        let mut bytes = vec![0; 256];
        loop {
            let mut length = bytes.len() as u32;
            let done = did(unsafe { WinHttpQueryHeaders(self.request, level, name.as_ref().map_or(null(), |name| name.as_ptr()), bytes.as_mut_ptr(), &mut length, index) });
            match done {
                Err(INSUFFICIENT_BUFFER) if length as usize > bytes.len() => bytes.resize(length as usize, 0),
                Err(error) => return Err(error),
                Ok(()) => {
                    bytes.truncate(length as usize);
                    return Ok(bytes);
                }
            }
        }
    }
    pub fn text(&self, level: u32, name: Option<&str>, index: &mut u32) -> Result<String, u32> {
        let bytes = self.query(level, name, index)?;
        let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        Ok(String::from_utf16_lossy(&units))
    }
    pub fn status(&self) -> u32 {
        self.text(19, None, &mut 0).ok().and_then(|text| text.parse().ok()).unwrap_or(0)
    }
    /// Schlüssellänge in Bits
    pub fn strength(&self) -> Option<u32> {
        let mut bits = 0u32;
        did(unsafe { WinHttpQueryOption(self.request, 36, (&raw mut bits).cast(), &mut 4) }).ok().map(|()| bits)
    }
    /// # Safety
    /// `buffer` muss `length` Bytes aufnehmen.
    pub unsafe fn read(&self, buffer: *mut u8, length: u32) -> Result<u32, u32> {
        let mut count = 0;
        match did(WinHttpReadData(self.request, buffer, length, &mut count)) {
            // Hört der Server mittendrin auf, gilt das unter Windows als Ende.
            Err(CONNECTION_ABORTED | INVALID_SERVER_RESPONSE) => Ok(count),
            result => result.map(|()| count),
        }
    }
    pub fn available(&self) -> Result<u32, u32> {
        let mut count = 0;
        match did(unsafe { WinHttpQueryDataAvailable(self.request, &mut count) }) {
            Err(CONNECTION_ABORTED | INVALID_SERVER_RESPONSE) => Ok(0),
            result => result.map(|()| count),
        }
    }
    pub fn write(&self, bytes: &[u8]) -> Result<u32, u32> {
        let mut count = 0;
        did(unsafe { WinHttpWriteData(self.request, bytes.as_ptr(), bytes.len() as u32, &mut count) }).map(|()| count)
    }
}

/// Was WinHTTP meldet, mit den Nummern von WinINet
#[bridge::callback]
unsafe extern "system" fn news(_handle: u64, context: u64, status: u32, about: *const u8, length: u32) {
    const INSECURE: u32 = 0x1_0000;
    const NAMES: [(u32, u32); 8] = [(1, 10), (2, 11), (4, 20), (8, 21), (0x10, 30), (0x20, 31), (0x40, 40), (0x80, 41)];
    let Ok(node) = find(context) else { return };
    let Ok(request) = node.request() else { return };
    if status == INSECURE && !about.is_null() {
        request.faults.fetch_or(about.cast::<u32>().read_unaligned(), SeqCst);
    }
    if request.quiet.load(SeqCst) {
        return;
    }
    let Some(&(_, status)) = NAMES.iter().find(|one| one.0 == status) else { return };
    if status < 30 && !about.is_null() {
        let text = Letters::W.read(about, None).unwrap_or_default();
        // IPv6 steht in Klammern.
        let text = if status != 10 && text.contains(':') { format!("[{text}]") } else { text };
        // Nur der Name ist beim Text auf „W“ wirklich einer.
        let letters = if status == 10 { node.options.lock().letters } else { Letters::A };
        node.tell_text(status, &text, letters);
    } else {
        node.tell(status, about, length);
    }
}

fn explain(node: &Node, request: &Request, error: u32) -> u32 {
    let faults = request.faults.load(SeqCst);
    match error {
        _ if node.closed.load(SeqCst) => OPERATION_CANCELLED,
        SECURE_FAILURE => [(4, REVOKED), (8, INVALID_CA), (0x10, NAME_INVALID), (0x20, DATE_INVALID), (2, INVALID_CERTIFICATE)].into_iter()
            .find(|&(fault, _)| faults & fault != 0).map_or(SECURITY_CHANNEL_ERROR, |one| one.1),
        error => error,
    }
}
/// Ergänzt die Kopfzeilen, die nicht vom Programm kommen, in der Reihenfolge von Windows.
fn compose(request: &Request, options: &Options, to: &Target, method: &str, total: u32) -> Headers {
    // Was nur für den ersten Rechner gedacht war, bekommt kein anderer.
    let is_home = (to.secure, &to.host, to.port) == (request.start.secure, &request.start.host, request.start.port);
    let mut jar = if request.flags & NO_COOKIES == 0 { cookies::JAR.lock().give(to, sys::now()) } else { None };
    let mut own = request.own.lock();
    let Own { added, dropped, is_again } = &mut *own;
    let mut headers = request.headers.lock();
    let mut put = |headers: &mut Headers, name: &'static str, value: Option<String>| {
        let old = added.iter().position(|one| one.0 == name).map(|at| added.remove(at).1);
        let is_ours = headers.get(name).is_none_or(|now| Some(now) == old.as_deref());
        match value {
            Some(value) if is_ours => {
                headers.put(name, &value);
                added.push((name, value));
            }
            None if is_ours => { headers.remove(name); }
            _ => {}
        }
    };
    // Diese beiden stehen immer hinten.
    put(&mut headers, "Cookie", None);
    put(&mut headers, "Authorization", None);
    let mut drop_line = |name: &str| dropped.extend(headers.0.extract_if(.., |one| one.0.eq_ignore_ascii_case(name)));
    if !is_home {
        ["Cookie", "Authorization"].into_iter().for_each(&mut drop_line);
    }
    if jar.is_some() {
        drop_line("Cookie");
    }
    if method != request.method {
        headers.0.iter().filter(|one| one.0.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("content-"))).map(|one| one.0.clone()).collect::<Vec<_>>()
            .iter().for_each(|name| dropped.extend(headers.0.extract_if(.., |one| one.0 == *name)));
    }
    let has_length = headers.get("Transfer-Encoding").is_none() && (total > 0 || !matches!(method, "GET" | "HEAD"));
    let is_fresh = request.flags & (RELOAD | NO_CACHE) != 0 || !matches!(method, "GET" | "HEAD") && request.flags & RESYNC == 0;
    put(&mut headers, "User-Agent", Some(options.agent.clone()).filter(|agent| !agent.is_empty()));
    put(&mut headers, "Host", Some(to.authority()));
    put(&mut headers, "Accept-Encoding", (options.unpack != 0).then(|| "gzip, deflate".into()));
    put(&mut headers, "Content-Length", has_length.then(|| format!("{total}")));
    put(&mut headers, "Connection", (request.flags & KEEP != 0 || *is_again).then(|| "Keep-Alive".into()));
    put(&mut headers, "Cache-Control", is_fresh.then(|| "no-cache".into()));
    put(&mut headers, "Cookie", jar.take());
    let login = options.user.as_ref().filter(|_| is_home && request.flags & NO_AUTH == 0);
    put(&mut headers, "Authorization", login.map(|user| basic(user, options.password.as_deref().unwrap_or_default())));
    *is_again = true;
    headers.clone()
}
/// Schickt den Kopf und den Anfang des Inhalts.
fn start(node: &Arc<Node>, request: &Request, to: &Target, method: &str, body: &[u8], total: u32) -> Result<Arc<Line>, u32> {
    let options = node.options.lock().clone();
    request.faults.store(0, SeqCst);
    let line = Arc::new(Line::new(node.session().0, method, to)?);
    {
        let mut place = request.line.lock();
        *request.now.lock() = to.clone();
        *place = Some(line.clone());
    }
    if node.closed.load(SeqCst) {
        line.cancel();
        return Err(OPERATION_CANCELLED);
    }
    // Umleitungen und Kekse sind hier unsere Sache.
    line.set(63, 3)?;
    // Windows sieht nur alle vier Sekunden nach.
    let wait = |time: u32| i32::try_from(time).map_or(-1, |time| if time == 0 { 0 } else { (time.saturating_sub(1) / 4000).saturating_add(1).saturating_mul(4000) });
    let [connect, _, _, send, receive, ..] = options.times;
    did(unsafe { WinHttpSetTimeouts(line.request, wait(connect), wait(connect), wait(send), wait(receive)) })?;
    line.set(7, wait(receive) as u32)?;
    // Wie Windows: Zurückgezogenes gilt nicht. Ist darüber nichts herauszufinden, geht es weiter.
    if to.secure && options.ignore & NO_REVOCATION == 0 {
        line.set(79, 1)?;
        line.set(155, 1)?;
    }
    if options.ignore & 0x3300 != 0 {
        line.set(31, options.ignore & 0x3300)?;
    }
    if options.unpack != 0 {
        line.set(118, 3)?;
    }
    let headers = compose(request, &options, to, method, total);
    line.set_text(EXACT_HEADERS, &format!("{method}\r\n{}", headers.text("\r\n")))?;
    did(unsafe { WinHttpSendRequest(line.request, null(), 0, body.as_ptr(), body.len() as u32, total, node.id) })?;
    Ok(line)
}
/// Holt die Antwort und geht Umleitungen nach.
fn finish(node: &Arc<Node>, request: &Request, mut line: Arc<Line>, body: &[u8]) -> Result<(), u32> {
    let mut method = request.method.clone();
    for hop in 0.. {
        did(unsafe { WinHttpReceiveResponse(line.request, 0) })?;
        let here = request.now.lock().clone();
        if request.flags & NO_COOKIES == 0 {
            let mut index = 0;
            while let Ok(cookie) = line.text(43, None, &mut index) {
                cookies::JAR.lock().take(&here, &cookie, sys::now());
            }
        }
        let status = line.status();
        let place = line.text(33, None, &mut 0).ok().filter(|_| matches!(status, 301 | 302 | 303 | 307 | 308) && request.flags & NO_REDIRECT == 0);
        let Some(place) = place else { break };
        if hop == MOST_HOPS {
            return Err(REDIRECT_FAILED);
        }
        let to = here.follow(&place).ok_or(REDIRECT_FAILED)?;
        if !matches!(&method[..], "GET" | "HEAD") {
            if status >= 307 {
                // Den Inhalt woanders noch einmal hinzuschicken, müsste jemand erlauben.
                return Err(REDIRECT_NEEDS_CONFIRMATION);
            }
            method = "GET".into();
        }
        // Erst die alte Leitung weglegen, dann kann die nächste Anfrage sie benutzen.
        request.line.lock().take();
        drop(line);
        let letters = node.options.lock().letters;
        node.tell_text(110, &to.url(), letters);
        let body = if method == request.method { body } else { &[] };
        line = start(node, request, &to, &method, body, body.len() as u32)?;
    }
    *request.stage.lock() = Stage::Answered;
    Ok(())
}
fn begin_anew(node: &Node) -> Result<&Request, u32> {
    let request = node.request()?;
    *request.stage.lock() = Stage::New;
    request.line.lock().take();
    let dropped = core::mem::take(&mut request.own.lock().dropped);
    request.headers.lock().0.extend(dropped);
    Ok(request)
}
/// `HttpSendRequest`: hin und zurück
pub fn exchange(node: &Arc<Node>, body: &[u8]) -> Result<(), u32> {
    let request = begin_anew(node)?;
    start(node, request, &request.start, &request.method, body, body.len() as u32).and_then(|line| finish(node, request, line, body)).map_err(|error| explain(node, request, error))
}
/// `HttpSendRequestEx`: Den Rest des Inhalts schreibt das Programm danach selbst.
pub fn begin(node: &Arc<Node>, body: &[u8], total: u32) -> Result<(), u32> {
    let request = begin_anew(node)?;
    start(node, request, &request.start, &request.method, body, total.max(body.len() as u32)).map_err(|error| explain(node, request, error))?;
    *request.stage.lock() = Stage::Writing;
    Ok(())
}
pub fn end(node: &Arc<Node>) -> Result<(), u32> {
    let request = node.request()?;
    let line = request.line.lock().clone();
    let line = line.filter(|_| *request.stage.lock() == Stage::Writing).ok_or(OPERATION_CANCELLED)?;
    finish(node, request, line, &[]).map_err(|error| explain(node, request, error))
}
/// Die Leitung, wenn schon eine Antwort da ist
pub fn answered(request: &Request) -> Option<Arc<Line>> {
    let is_answered = *request.stage.lock() == Stage::Answered;
    request.line.lock().clone().filter(|_| is_answered)
}
/// Lässt sich so viel lesen, ohne auf den Server zu warten?
pub fn is_ready(line: &Line, wanted: u32) -> bool {
    let mut value = wanted;
    did(unsafe { WinHttpQueryOption(line.request, READY, (&raw mut value).cast(), &mut 4) }).is_ok() && value == 1
}
/// Liest, was schon da ist. Windows meldet dabei weder Empfangen noch Empfangenes.
///
/// # Safety
/// `buffer` muss `length` Bytes aufnehmen.
pub unsafe fn read_quietly(node: &Node, line: &Line, buffer: u64, length: u32) -> Result<u32, u32> {
    let request = node.request()?;
    request.quiet.store(true, SeqCst);
    let result = line.read(buffer as *mut u8, length);
    request.quiet.store(false, SeqCst);
    result.map_err(|error| explain(node, request, error))
}
pub fn check(error: u32, node: &Node) -> u32 {
    node.request().map_or(error, |request| explain(node, request, error))
}
/// Ein anderer Vermittler für die ganze Sitzung
pub fn set_proxy(session: u64, proxy: Option<&(String, String)>) -> Result<(), u32> {
    /// WINHTTP_PROXY_INFO
    #[repr(C)]
    struct Info(u32, nt::Word, nt::Word);
    let texts = proxy.map(|(servers, bypass)| (wide(servers), wide(bypass)));
    let info = texts.as_ref().map_or(Info(1, 0, 0), |(servers, bypass)| Info(3, servers.as_ptr() as nt::Word, bypass.as_ptr() as nt::Word));
    did(unsafe { WinHttpSetOption(session, 38, (&raw const info).cast(), size_of::<Info>() as u32) })
}
