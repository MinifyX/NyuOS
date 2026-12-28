// SPDX-License-Identifier: GPL-2.0-or-later
//! WinHTTP: HTTP/1.1 mit und ohne TLS, für Programme und für NyuOS selbst. Verhalten und Fehler sind an Windows 11 gemessen.
//!
//! HTTP/2, WebSockets, Zertifikate des Benutzers, Anmelden mit NTLM oder Kerberos und Skripte für Vermittler gibt es nicht, sie werden
//! abgelehnt. Ob ein Zertifikat zurückgezogen wurde, prüfen wir wie Windows nur, wenn das Programm es will.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod errors;
mod line;
mod node;
mod options;
mod refused;
mod request;
mod sys;
mod url;

use alloc::{string::String, sync::Arc, vec::Vec};
use client::set_last_error;
use core::{ptr::null, sync::atomic::Ordering::SeqCst};
use errors::*;
use http::{cookies::Jar, date::Date, head::{is_name, is_value, Head, Headers}, url::{ascii, escape, is_host, plain, Escape, Target}};
use node::*;
use request::{Done, Job, Stage, State, Work};

/// 1 oder 0, den Fehler merkt sich der Thread.
fn yes(result: Result<(), u32>) -> i32 {
    result.map_or_else(|error| { set_last_error(error); 0 }, |()| 1)
}
fn handle(result: Result<Arc<Node>, u32>) -> u64 {
    match result {
        Ok(node) => {
            const CREATED: u32 = 0x400;
            let id = node.id as nt::Word;
            node.tell(CREATED, (&raw const id).cast(), size_of::<nt::Word>() as u32);
            node.id
        }
        Err(error) => {
            set_last_error(error);
            0
        }
    }
}
/// Schreibt Text mit Null am Ende. Reicht der Platz nicht, steht danach da, wie viele Bytes es braucht.
unsafe fn put(text: &str, buffer: *mut u16, length: *mut u32) -> Result<(), u32> {
    let text = sys::wide(text);
    let need = 2 * text.len() as u32;
    if buffer.is_null() || length.read() < need {
        length.write(need);
        return Err(INSUFFICIENT_BUFFER);
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
    length.write(need - 2);
    Ok(())
}

const NAMED_PROXY: u32 = 3;
#[bridge::export]
pub unsafe extern "system" fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64 {
    const ASYNC: u32 = 0x1000_0000;
    const SECURE_DEFAULTS: u32 = 0x3000_0000;
    let proxy = proxy_of(access, proxy, bypass);
    if flags & !SECURE_DEFAULTS != 0 || !matches!(access, 0 | 1 | NAMED_PROXY | 4) || access == NAMED_PROXY && proxy.is_none() {
        return handle(Err(INVALID_PARAMETER));
    }
    let mut options = Options::new(sys::text(agent, u32::MAX), proxy);
    if flags & SECURE_DEFAULTS == SECURE_DEFAULTS {
        const NEW: u32 = 0x2800; // TLS 1.2 und 1.3
        options.protocols = NEW;
    }
    let kind = Kind::Session(Session { is_async: flags & ASYNC != 0, idle: client::Mutex::new(Vec::new()), jar: client::Mutex::new(Jar::default()) });
    handle(Ok(add(None, options, kind)))
}
unsafe fn proxy_of(access: u32, servers: *const u16, bypass: *const u16) -> Option<Proxy> {
    let servers = sys::text(servers, u32::MAX);
    (access == NAMED_PROXY && !servers.is_empty()).then(|| Proxy { servers, bypass: sys::text(bypass, u32::MAX) })
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpConnect(session: u64, host: *const u16, port: u16, reserved: u32) -> u64 {
    handle((|| {
        let session = find(session)?;
        if !matches!(session.kind, Kind::Session(_)) {
            return Err(INCORRECT_HANDLE_TYPE);
        }
        if host.is_null() || reserved != 0 {
            return Err(INVALID_PARAMETER);
        }
        let host = ascii(&sys::text(host, u32::MAX)).filter(|host| is_host(host)).ok_or(INVALID_URL)?;
        let options = session.options.lock().clone();
        Ok(add(Some(session), options, Kind::Connect(plain(&host), port)))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpOpenRequest(connect: u64, method: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const nt::Word, flags: u32) -> u64 {
    const SECURE: u32 = 0x80_0000;
    const PERCENT: u32 = 4;
    const NULL_PAGE: u32 = 8;
    const RAW: u32 = 0x40;
    const RAW_QUERY: u32 = 0x80;
    const REFRESH: u32 = 0x100;
    handle((|| {
        let connect = find(connect)?;
        let Kind::Connect(host, port) = &connect.kind else { return Err(INCORRECT_HANDLE_TYPE) };
        let text = |text: *const u16, usual: &str| Some(sys::text(text, u32::MAX)).filter(|text| !text.is_empty()).unwrap_or_else(|| usual.into());
        let mut method = text(method, "GET");
        // Die bekannten schreibt Windows groß, andere bleiben, wie sie sind.
        if ["GET", "HEAD", "POST", "PUT", "DELETE", "OPTIONS", "TRACE", "CONNECT"].iter().any(|known| method.eq_ignore_ascii_case(known)) {
            method.make_ascii_uppercase();
        }
        if flags & !(SECURE | PERCENT | NULL_PAGE | RAW | RAW_QUERY | REFRESH) != 0 || !is_name(&method) {
            return Err(INVALID_PARAMETER);
        }
        let secure = flags & SECURE != 0;
        let port = match (port, secure) {
            (0, true) => 443,
            (0, false) => 80,
            (&port, _) => port,
        };
        let path = escape(&text(path, "/"), Escape { path: flags & RAW == 0, query: flags & (RAW | RAW_QUERY) == 0, percent: flags & PERCENT != 0, hash: true });
        let path = if path.starts_with('/') { path } else { alloc::format!("/{path}") };
        // Alles außer 1.0 heißt bei uns 1.1.
        let version = if sys::text(version, u32::MAX).eq_ignore_ascii_case("HTTP/1.0") { "HTTP/1.0" } else { "HTTP/1.1" };
        let mut headers = Headers::default();
        let mut accepts = Vec::new();
        while !accept.is_null() && accepts.len() < 100 && accept.add(accepts.len()).read() != 0 {
            accepts.push(sys::text(accept.add(accepts.len()).read() as *const u16, u32::MAX));
        }
        for (name, value) in [("Accept", accepts.join(", ")), ("Referer", sys::text(referrer, u32::MAX))] {
            if !value.is_empty() && is_value(&value) {
                headers.add(name, &value);
            }
        }
        if flags & REFRESH != 0 {
            headers.add("Cache-Control", "no-cache");
            headers.add("Pragma", "no-cache");
        }
        let target = Target { secure, host: host.clone(), port, path };
        let options = connect.options.lock().clone();
        let shown = Shown { target: target.clone(), line: alloc::format!("{method} {} {version}", target.path), sent: Headers::default(), head: None, chain: Vec::new(), strength: None };
        let request = Request::new(State::new(method, version.into(), headers, target), shown);
        if request.cancel == 0 {
            return Err(NOT_ENOUGH_MEMORY);
        }
        Ok(add(Some(connect.clone()), options, Kind::Request(request)))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpCloseHandle(handle: u64) -> i32 {
    yes(close(handle))
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpSetStatusCallback(handle: u64, callback: u64, filter: u32, _reserved: u64) -> u64 {
    let Ok(node) = find(handle) else {
        set_last_error(INCORRECT_HANDLE_TYPE);
        return u64::MAX; // WINHTTP_INVALID_STATUS_CALLBACK
    };
    let mut options = node.options.lock();
    options.filter = filter;
    core::mem::replace(&mut options.callback, callback)
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpSetTimeouts(handle: u64, resolve: i32, connect: i32, send: i32, receive: i32) -> i32 {
    yes((|| {
        let node = find(handle)?;
        let times = [resolve, connect, send, receive];
        if times.iter().any(|&time| time < -1) {
            return Err(INVALID_PARAMETER);
        }
        node.options.lock().times[..4].copy_from_slice(&times);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpSetCredentials(request: u64, target: u32, scheme: u32, name: *const u16, password: *const u16, _reserved: u64) -> i32 {
    const BASIC: u32 = 1;
    yes((|| {
        let node = find(request)?;
        node.request()?;
        if target > 1 || !scheme.is_power_of_two() || scheme > 0x10 || name.is_null() {
            return Err(INVALID_PARAMETER);
        }
        if scheme != BASIC {
            return Err(NOT_SUPPORTED);
        }
        node.options.lock().users[target as usize] = (Some(sys::text(name, u32::MAX)), (!password.is_null()).then(|| sys::text(password, u32::MAX)));
        Ok(())
    })())
}

const NEW_ONLY: u32 = 0x1000_0000;
const ADD: u32 = 0x2000_0000;
const COMMA: u32 = 0x4000_0000;
const SEMICOLON: u32 = 0x0100_0000;
const REPLACE: u32 = 0x8000_0000;
fn add_headers(headers: &mut Headers, text: &str, flags: u32) -> Result<(), u32> {
    let mut lines = text.split("\r\n").filter(|line| !line.is_empty()).peekable();
    if lines.peek().is_none() {
        return Err(INVALID_PARAMETER);
    }
    for line in lines {
        let (name, value) = line.split_once(':').map(|(name, value)| (name.trim_end(), value.trim())).ok_or(INVALID_PARAMETER)?;
        if !is_name(name) || !is_value(value) {
            return Err(INVALID_PARAMETER);
        }
        let old = headers.get(name).map(String::from);
        match old {
            Some(_) if flags & NEW_ONLY != 0 => return Err(HEADER_ALREADY_EXISTS),
            Some(_) if flags & REPLACE != 0 => {
                headers.remove(name);
                if !value.is_empty() {
                    headers.add(name, value);
                }
            }
            Some(old) if flags & (COMMA | SEMICOLON) != 0 => {
                let place = headers.0.iter_mut().find(|one| one.0.eq_ignore_ascii_case(name));
                place.into_iter().for_each(|one| one.1 = alloc::format!("{old}{} {value}", if flags & COMMA != 0 { ',' } else { ';' }));
            }
            None if flags & REPLACE != 0 && flags & ADD == 0 => return Err(HEADER_NOT_FOUND),
            _ => headers.add(name, value),
        }
    }
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpAddRequestHeaders(request: u64, headers: *const u16, length: u32, flags: u32) -> i32 {
    yes((|| {
        let node = find(request)?;
        let request = node.request()?;
        if headers.is_null() || length == 0 {
            return Err(INVALID_PARAMETER);
        }
        let text = sys::text(headers, length);
        let mut state = request.state.lock();
        let state = state.as_mut().filter(|state| state.stage == Stage::New).ok_or(INCORRECT_HANDLE_STATE)?;
        add_headers(&mut state.headers, &text, flags)
    })())
}

/// Führt einen Auftrag aus, bei einer asynchronen Sitzung im Hintergrund.
unsafe fn start(handle: u64, job: Job, count: *mut u32) -> Result<(), u32> {
    let node = find(handle)?;
    let request = node.request()?;
    let is_async = node.session().is_some_and(|session| session.is_async);
    let taken = request.state.lock().take();
    let mut state = taken.ok_or(INCORRECT_HANDLE_STATE)?;
    let fits = state.takes(&job);
    if fits.is_ok() && is_async {
        request.jobs.lock().push_back((state, job));
        return wake(&node, request);
    }
    let result = fits.and_then(|()| work(&node, request, &mut state, &job));
    *request.state.lock() = Some(state);
    if request.closed.load(SeqCst) {
        node.say_goodbye();
    }
    let number = match result? {
        Done::Available(number) | Done::Read(number) | Done::Written(number) => number,
        Done::Sent | Done::Received => 0,
    };
    if !count.is_null() {
        count.write(number);
    }
    Ok(())
}
fn work(node: &Arc<Node>, request: &Request, state: &mut State, job: &Job) -> Result<Done, u32> {
    let session = node.session().ok_or(INVALID_HANDLE)?;
    let options = node.options.lock().clone();
    Work { node, request, session, options, state }.run(job)
}
unsafe fn wake(node: &Arc<Node>, request: &Request) -> Result<(), u32> {
    let mut wake = request.wake.lock();
    if *wake == 0 {
        sys::stay();
        *wake = sys::CreateEventW(0, 0, 0, null());
        let argument = Arc::into_raw(node.clone());
        let thread = if *wake == 0 { 0 } else { sys::CreateThread(0, 0, serve as *const () as u64, argument as u64, 0, &mut 0) };
        if thread == 0 {
            drop(Arc::from_raw(argument));
            if *wake != 0 {
                client::kernel32::CloseHandle(core::mem::take(&mut *wake));
            }
            let taken = request.jobs.lock().pop_back();
            *request.state.lock() = taken.map(|one| one.0);
            return Err(NOT_ENOUGH_MEMORY);
        }
        client::kernel32::CloseHandle(thread);
    }
    sys::SetEvent(*wake);
    Ok(())
}
/// Erledigt die Aufträge einer Anfrage der Reihe nach, bis das Programm sie schließt.
#[bridge::callback]
unsafe extern "system" fn serve(node: u64) -> u32 {
    let node = Arc::from_raw(node as *const Node);
    if let Kind::Request(request) = &node.kind {
        let handles = [*request.wake.lock() as nt::Word, request.cancel as nt::Word];
        loop {
            sys::WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX);
            loop {
                let next = request.jobs.lock().pop_front();
                let Some((mut state, job)) = next else { break };
                let result = work(&node, request, &mut state, &job);
                // Schon in der Meldung darf das Programm den nächsten Auftrag geben.
                *request.state.lock() = Some(state);
                report(&node, &job, result);
            }
            if request.closed.load(SeqCst) && request.jobs.lock().is_empty() {
                node.say_goodbye();
                break;
            }
        }
    }
    0
}
fn report(node: &Node, job: &Job, result: Result<Done, u32>) {
    match result {
        Ok(Done::Sent) => node.tell(0x40_0000, null(), 0),
        Ok(Done::Received) => node.tell(0x2_0000, null(), 0),
        Ok(Done::Available(count)) => node.tell_number(0x4_0000, count),
        Ok(Done::Read(count)) => if let Job::Read { buffer, .. } = job { node.tell(0x8_0000, *buffer as *const u8, count) },
        Ok(Done::Written(count)) => node.tell_number(0x10_0000, count),
        Err(error) => {
            /// WINHTTP_ASYNC_RESULT
            #[repr(C)]
            struct Failure(nt::Word, u32);
            let which = match job {
                Job::Receive => 1,
                Job::Available => 2,
                Job::Read { .. } => 3,
                Job::Write { .. } => 4,
                Job::Send { .. } => 5,
            };
            node.tell(0x20_0000, (&raw const *&Failure(which, error)).cast(), size_of::<Failure>() as u32);
        }
    }
}

#[bridge::export]
pub unsafe extern "system" fn WinHttpSendRequest(request: u64, headers: *const u16, length: u32, optional: *const u8, optional_length: u32, total: u32, context: u64) -> i32 {
    yes((|| {
        let node = find(request)?;
        let own = node.request()?;
        if !headers.is_null() && length != 0 {
            let text = sys::text(headers, length);
            let mut state = own.state.lock();
            let state = state.as_mut().filter(|state| state.stage == Stage::New).ok_or(INCORRECT_HANDLE_STATE)?;
            if !text.is_empty() {
                add_headers(&mut state.headers, &text, ADD | REPLACE)?;
            }
        }
        if context != 0 {
            node.options.lock().context = context;
        }
        let optional = if optional.is_null() { Vec::new() } else { core::slice::from_raw_parts(optional, optional_length as usize).to_vec() };
        start(request, Job::Send { optional, total: total.into() }, core::ptr::null_mut())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpReceiveResponse(request: u64, _reserved: u64) -> i32 {
    yes(start(request, Job::Receive, core::ptr::null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpQueryDataAvailable(request: u64, count: *mut u32) -> i32 {
    yes(start(request, Job::Available, count))
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpReadData(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32 {
    yes(start(request, Job::Read { buffer: buffer as u64, length, fill: true }, count))
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpReadDataEx(request: u64, buffer: *mut u8, length: u32, count: *mut u32, flags: nt::Full, _size: u32, _property: u64) -> u32 {
    start(request, Job::Read { buffer: buffer as u64, length, fill: flags & 1 != 0 }, count).err().unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpWriteData(request: u64, buffer: *const u8, length: u32, count: *mut u32) -> i32 {
    yes(start(request, Job::Write { buffer: buffer as u64, length }, count))
}

/// Namen zu `WINHTTP_QUERY_*`, der Reihe nach ab 0
const QUERIES: [&str; 79] = ["Mime-Version", "Content-Type", "Content-Transfer-Encoding", "Content-ID", "Content-Description", "Content-Length", "Content-Language", "Allow", "Public",
    "Date", "Expires", "Last-Modified", "Message-ID", "URI", "Derived-From", "Cost", "Link", "Pragma", "", "", "", "", "", "Connection", "Accept", "Accept-Charset", "Accept-Encoding",
    "Accept-Language", "Authorization", "Content-Encoding", "Forwarded", "From", "If-Modified-Since", "Location", "Orig-URI", "Referer", "Retry-After", "Server", "Title", "User-Agent",
    "WWW-Authenticate", "Proxy-Authenticate", "Accept-Ranges", "Set-Cookie", "Cookie", "", "Refresh", "Content-Disposition", "Age", "Cache-Control", "Content-Base", "Content-Location",
    "Content-MD5", "Content-Range", "ETag", "Host", "If-Match", "If-None-Match", "If-Range", "If-Unmodified-Since", "Max-Forwards", "Proxy-Authorization", "Range", "Transfer-Encoding",
    "Upgrade", "Vary", "Via", "Warning", "Expect", "Proxy-Connection", "Unless-Modified-Since", "", "", "", "", "Proxy-Support", "Authentication-Info", "PassportURLs", "PassportConfig"];
#[bridge::export]
pub unsafe extern "system" fn WinHttpQueryHeaders(request: u64, level: u32, name: *const u16, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32 {
    const VERSION: u32 = 18;
    const STATUS_CODE: u32 = 19;
    const STATUS_TEXT: u32 = 20;
    const RAW: u32 = 21;
    const RAW_LINES: u32 = 22;
    const METHOD: u32 = 45;
    const CUSTOM: u32 = 0xffff;
    const OF_REQUEST: u32 = 0x8000_0000;
    const TIME: u32 = 0x4000_0000;
    const NUMBER: u32 = 0x2000_0000;
    const NUMBER_64: u32 = 0x0800_0000;
    yes((|| {
        let node = find(request)?;
        let request = node.request()?;
        if length.is_null() || level & 0x17ff_0000 != 0 {
            return Err(INVALID_PARAMETER);
        }
        let of_request = level & OF_REQUEST != 0;
        let (first, headers) = {
            // Erst die eigene Sperre, dann die andere, nie beide.
            let own = request.state.lock().as_ref().filter(|state| state.stage == Stage::New).map(|state| state.headers.clone());
            let shown = request.shown.lock();
            match &shown.head {
                _ if of_request => (Head { version: shown.line.clone(), ..Head::default() }, own.unwrap_or_else(|| shown.sent.clone())),
                Some(head) => (head.clone(), head.headers.clone()),
                None => return Err(INCORRECT_HANDLE_STATE),
            }
        };
        let raw = |end: &str| match of_request {
            true => alloc::format!("{}{end}{}{end}", first.version, headers.text(end)),
            false => first.text(end),
        };
        let mut at = if index.is_null() { 0 } else { index.read() };
        let word = |at: usize| first.version.split(' ').nth(at).map(String::from);
        let value = match level & 0xffff {
            VERSION => if of_request { word(2) } else { Some(first.version.clone()) },
            STATUS_CODE if !of_request => Some(alloc::format!("{}", first.code)),
            STATUS_TEXT if !of_request => Some(first.reason.clone()),
            METHOD if of_request => word(0),
            RAW => Some(raw("\0")).map(|text| text.trim_end_matches('\0').into()).map(|text: String| text + "\0"),
            RAW_LINES => Some(raw("\r\n")),
            level => {
                let name = match level {
                    CUSTOM if name.is_null() => return Err(INVALID_PARAMETER),
                    CUSTOM => sys::text(name, u32::MAX),
                    level => QUERIES.get(level as usize).filter(|name| !name.is_empty()).map(|&name| name.into()).ok_or(INVALID_PARAMETER)?,
                };
                at += 1;
                let found = headers.all(&name).nth(at as usize - 1).map(String::from);
                found
            }
        }.ok_or(HEADER_NOT_FOUND)?;
        let give = |bytes: &[u8]| {
            if buffer.is_null() || (length.read() as usize) < bytes.len() {
                return Err(INSUFFICIENT_BUFFER);
            }
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
            length.write(bytes.len() as u32);
            Ok(())
        };
        if level & (NUMBER | NUMBER_64) != 0 {
            let number: u64 = value.trim().parse().map_err(|_| INVALID_QUERY_REQUEST)?;
            if level & NUMBER_64 != 0 {
                give(&number.to_le_bytes())?;
            } else {
                give(&u32::try_from(number).map_err(|_| INVALID_QUERY_REQUEST)?.to_le_bytes())?;
            }
        } else if level & TIME != 0 {
            let date = Date::read(&value).ok_or(INVALID_QUERY_REQUEST)?;
            let parts = [date.year, date.month, date.weekday(), date.day, date.hour, date.minute, date.second, 0];
            give(&parts.iter().flat_map(|part| part.to_le_bytes()).collect::<Vec<_>>())?;
        } else {
            put(&value, buffer.cast(), length)?;
        }
        if !index.is_null() {
            index.write(at);
        }
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpQueryAuthSchemes(request: u64, supported: *mut u32, first: *mut u32, target: *mut u32) -> i32 {
    yes((|| {
        let node = find(request)?;
        let shown = node.request()?.shown.lock();
        let head = shown.head.as_ref().ok_or(INCORRECT_HANDLE_STATE)?;
        let (name, whose) = match head.code {
            401 => ("WWW-Authenticate", 0),
            407 => ("Proxy-Authenticate", 1),
            _ => return Err(INVALID_PARAMETER),
        };
        let kinds: Vec<u32> = head.headers.all(name).filter_map(|value| {
            let kind = value.split([' ', ',']).next().unwrap_or_default();
            [("Basic", 1), ("NTLM", 2), ("Passport1.4", 4), ("Digest", 8), ("Negotiate", 0x10)].iter().find(|one| one.0.eq_ignore_ascii_case(kind)).map(|one| one.1)
        }).collect();
        for (place, value) in [(supported, kinds.iter().fold(0, |all, kind| all | kind)), (first, *kinds.first().ok_or(INVALID_PARAMETER)?), (target, whose)] {
            if place.is_null() {
                return Err(INVALID_PARAMETER);
            }
            place.write(value);
        }
        Ok(())
    })())
}
