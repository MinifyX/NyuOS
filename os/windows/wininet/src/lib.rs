// SPDX-License-Identifier: GPL-2.0-or-later
//! WinINet: HTTP und HTTPS so, wie es ältere Programme und viele Installer benutzen. Verhalten und Fehler sind an Windows 11 gemessen.
//!
//! Die Leitung macht `winhttp`. Hier liegt, was anders ist: Kekse gelten für das ganze Programm, Umleitungen folgen eigenen Regeln, es gibt jede
//! Funktion auch für Text auf „A“, und Rückrufe haben andere Nummern.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod cookies;
mod errors;
mod node;
mod options;
mod refused;
mod sys;
mod url;
mod web;

use alloc::{format, string::String, sync::Arc, vec, vec::Vec};
use client::{set_last_error, Mutex};
use core::sync::atomic::{AtomicBool, AtomicU32};
use errors::*;
use http::{head::{is_name, is_value, Headers}, uri, url::{ascii, escape, is_host, plain, Escape, Target}};
use node::*;
use sys::{Letters, Letters::*};

/// 1 oder 0, den Fehler merkt sich der Thread. Nach einem Erfolg steht dort wie bei Windows 0.
fn yes(result: Result<(), u32>) -> i32 {
    set_last_error(result.err().unwrap_or(0));
    result.is_ok().into()
}
fn handle(result: Result<u64, u32>) -> u64 {
    result.unwrap_or_else(|error| { set_last_error(error); 0 })
}

const DIRECT: u32 = 1;
const NAMED_PROXY: u32 = 3;
unsafe fn proxy_of(letters: Letters, access: u32, servers: *const u8, bypass: *const u8) -> Result<Option<(String, String)>, u32> {
    match access {
        0 | DIRECT | 4 => Ok(None),
        NAMED_PROXY => {
            let servers = letters.read(servers, None).filter(|text| !text.is_empty()).ok_or(INVALID_PARAMETER)?;
            Ok(Some((servers, letters.read(bypass, None).unwrap_or_default())))
        }
        _ => Err(INVALID_PARAMETER),
    }
}
unsafe fn open(letters: Letters, agent: *const u8, access: u32, proxy: *const u8, bypass: *const u8, flags: u32) -> Result<u64, u32> {
    const ASYNC: u32 = 0x1000_0000;
    const OFFLINE: u32 = 0x0100_0000;
    let proxy = proxy_of(letters, access, proxy, bypass)?;
    if flags & OFFLINE != 0 {
        return Err(NOT_SUPPORTED);
    }
    let inner = web::open(proxy.as_ref())?;
    let options = Options { agent: letters.read(agent, None).unwrap_or_default(), letters, ..COMMON.lock().clone() };
    Ok(add(None, options, Kind::Session { inner, is_async: flags & ASYNC != 0, proxy }).id)
}
unsafe fn connect(letters: Letters, session: u64, host: *const u8, port: u16, user: *const u8, password: *const u8, service: u32, context: u64) -> Result<u64, u32> {
    const FTP: u32 = 1;
    const GOPHER: u32 = 2;
    const HTTP: u32 = 3;
    let session = find(session)?;
    if !matches!(session.kind, Kind::Session { .. }) {
        return Err(INCORRECT_HANDLE_TYPE);
    }
    match service {
        HTTP => {}
        FTP | GOPHER => return Err(NOT_SUPPORTED),
        _ => return Err(INVALID_PARAMETER),
    }
    let host = letters.read(host, None).and_then(|host| ascii(&host)).filter(|host| is_host(host)).ok_or(INVALID_PARAMETER)?;
    let options = Options { context, user: letters.read(user, None).filter(|user| !user.is_empty()), password: letters.read(password, None), ..session.options.lock().clone() };
    Ok(add(Some(session), options, Kind::Connect { host: plain(&host), port }).id)
}
/// Legt eine Anfrage an, geschickt wird noch nichts.
fn prepare(parent: Arc<Node>, options: Options, method: String, (target, object): (Target, String), fragment: String, headers: Headers, flags: u32) -> Arc<Node> {
    const IGNORE: u32 = 0x3000;
    let options = Options { ignore: options.ignore | flags & IGNORE, ..options };
    let request = Request { method, flags, now: Mutex::new(target.clone()), start: target, object, headers: Mutex::new(headers), own: Mutex::new(Own::default()), quiet: AtomicBool::new(false), fragment, line: Mutex::new(None), stage: Mutex::new(Stage::New), faults: AtomicU32::new(0) };
    add(Some(parent), options, Kind::Request(request))
}
unsafe fn open_request(letters: Letters, connect: u64, method: *const u8, object: *const u8, referrer: *const u8, accept: *const nt::Word, flags: u32, context: u64) -> Result<u64, u32> {
    let connect = find(connect)?;
    let Kind::Connect { host, port } = &connect.kind else { return Err(INCORRECT_HANDLE_TYPE) };
    let method = letters.read(method, None).filter(|method| !method.is_empty()).unwrap_or_else(|| "GET".into());
    if !is_name(&method) {
        return Err(INVALID_PARAMETER);
    }
    let object = letters.read(object, None).unwrap_or_default();
    let (path, fragment) = object.split_at(object.find('#').unwrap_or(object.len()));
    let slash = if path.starts_with('/') { "" } else { "/" };
    let object = format!("{slash}{path}");
    let path = escape(&object, Escape::ALL);
    let secure = flags & web::SECURE != 0;
    // Auch verschlüsselt: Den Dienst wählt schon die Verbindung, und das ist HTTP.
    let port = if *port == 0 { 80 } else { *port };
    let target = Target { secure, host: host.clone(), port, path };
    let mut accepts = Vec::new();
    while !accept.is_null() && accepts.len() < 100 && accept.add(accepts.len()).read() != 0 {
        accepts.push(letters.read(accept.add(accepts.len()).read() as *const u8, None).unwrap_or_default());
    }
    let mut headers = Headers::default();
    for (name, value) in [("Referer", letters.read(referrer, None).unwrap_or_default()), ("Accept", accepts.join(", "))] {
        if !value.is_empty() && is_value(&value) {
            headers.push(name, &value);
        }
    }
    let options = Options { context, ..connect.options.lock().clone() };
    Ok(prepare(connect.clone(), options, method, (target, object), fragment.into(), headers, flags).id)
}
unsafe fn open_url(letters: Letters, session: u64, url: *const u8, headers: *const u8, length: u32, flags: u32, context: u64) -> Result<u64, u32> {
    let session = find(session)?;
    if !matches!(session.kind, Kind::Session { .. }) {
        return Err(INCORRECT_HANDLE_TYPE);
    }
    let url = letters.read(url, None).ok_or(INVALID_PARAMETER)?;
    let url = url.trim();
    let parts = uri::split(url).map_err(url::bad)?;
    let target = Target::read(url).ok_or(UNRECOGNIZED_SCHEME)?;
    let part = |range: Option<core::ops::Range<usize>>| range.map(|range| http::url::unescape(&url[range]));
    let options = Options { context, user: part(parts.user), password: part(parts.password), ..session.options.lock().clone() };
    let fragment = url.find('#').map_or("", |at| &url[at..]);
    let target = Target { path: target.path.split('#').next().unwrap_or("/").into(), ..target };
    let mut list = Headers::default();
    if let Some(text) = head_text(letters, headers, length) {
        add_headers(&mut list, &text, ADD | REPLACE)?;
    }
    let node = prepare(session, options, "GET".into(), (target.clone(), target.path), fragment.into(), list, flags);
    let own = node.clone();
    let result = node.run(move || match web::exchange(&own, &[]) {
        Ok(()) => Ok(own.id),
        Err(error) => {
            let _ = close(own.id);
            Err(error)
        }
    });
    result
}
#[bridge::export]
pub unsafe extern "system" fn InternetOpenA(agent: *const u8, access: u32, proxy: *const u8, bypass: *const u8, flags: u32) -> u64 {
    handle(open(A, agent, access, proxy, bypass, flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetOpenW(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64 {
    handle(open(W, agent.cast(), access, proxy.cast(), bypass.cast(), flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetConnectA(session: u64, host: *const u8, port: u16, user: *const u8, password: *const u8, service: u32, _flags: u32, context: u64) -> u64 {
    handle(connect(A, session, host, port, user, password, service, context))
}
#[bridge::export]
pub unsafe extern "system" fn InternetConnectW(session: u64, host: *const u16, port: u16, user: *const u16, password: *const u16, service: u32, _flags: u32, context: u64) -> u64 {
    handle(connect(W, session, host.cast(), port, user.cast(), password.cast(), service, context))
}
#[bridge::export]
pub unsafe extern "system" fn HttpOpenRequestA(connect: u64, method: *const u8, object: *const u8, _version: *const u8, referrer: *const u8, accept: *const nt::Word, flags: u32, context: u64) -> u64 {
    handle(open_request(A, connect, method, object, referrer, accept, flags, context))
}
#[bridge::export]
pub unsafe extern "system" fn HttpOpenRequestW(connect: u64, method: *const u16, object: *const u16, _version: *const u16, referrer: *const u16, accept: *const nt::Word, flags: u32, context: u64) -> u64 {
    handle(open_request(W, connect, method.cast(), object.cast(), referrer.cast(), accept, flags, context))
}
#[bridge::export]
pub unsafe extern "system" fn InternetOpenUrlA(session: u64, url: *const u8, headers: *const u8, length: u32, flags: u32, context: u64) -> u64 {
    handle(open_url(A, session, url, headers, length, flags, context))
}
#[bridge::export]
pub unsafe extern "system" fn InternetOpenUrlW(session: u64, url: *const u16, headers: *const u16, length: u32, flags: u32, context: u64) -> u64 {
    handle(open_url(W, session, url.cast(), headers.cast(), length, flags, context))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCloseHandle(handle: u64) -> i32 {
    yes(close(handle))
}

const NEW_ONLY: u32 = 0x1000_0000;
const ADD: u32 = 0x2000_0000;
const COMMA: u32 = 0x4000_0000;
const SEMICOLON: u32 = 0x0100_0000;
const REPLACE: u32 = 0x8000_0000;
/// Zeilen für den Kopf, `None` ohne welche. -1 heißt: bis zur Null.
unsafe fn head_text(letters: Letters, headers: *const u8, length: u32) -> Option<String> {
    if length == 0 { None } else { letters.read(headers, (length != u32::MAX).then_some(length)).filter(|text| !text.is_empty()) }
}
fn add_headers(headers: &mut Headers, text: &str, flags: u32) -> Result<(), u32> {
    for line in text.split(['\r', '\n']).filter(|line| !line.is_empty()) {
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
                    headers.push(name, value);
                }
            }
            Some(old) if flags & (COMMA | SEMICOLON) != 0 => headers.put(name, &format!("{old}{} {value}", if flags & COMMA != 0 { ',' } else { ';' })),
            _ => headers.push(name, value),
        }
    }
    Ok(())
}
unsafe fn more_headers(letters: Letters, request: u64, headers: *const u8, length: u32, flags: u32) -> Result<(), u32> {
    let node = find(request)?;
    let request = node.request()?;
    let text = head_text(letters, headers, length).ok_or(INVALID_PARAMETER)?;
    let mut list = request.headers.lock();
    let mut new = list.clone();
    add_headers(&mut new, &text, flags)?;
    *list = new;
    Ok(())
}
unsafe fn bytes_of(at: *const u8, length: u32) -> Vec<u8> {
    if at.is_null() { Vec::new() } else { core::slice::from_raw_parts(at, length as usize).to_vec() }
}
unsafe fn send(letters: Letters, request: u64, headers: *const u8, length: u32, body: *const u8, body_length: u32) -> Result<(), u32> {
    let node = find(request)?;
    node.request()?;
    if let Some(text) = head_text(letters, headers, length) {
        add_headers(&mut node.request()?.headers.lock(), &text, ADD | REPLACE)?;
    }
    let body = bytes_of(body, body_length);
    let own = node.clone();
    node.run(move || web::exchange(&own, &body).map(|()| 1)).map(|_| ())
}
/// INTERNET_BUFFERS
#[repr(C)]
pub struct Buffers {
    size: u32,
    next: nt::Word,
    headers: nt::Word,
    headers_length: u32,
    headers_total: u32,
    buffer: nt::Word,
    length: u32,
    total: u32,
    offset: [u32; 2],
}
unsafe fn send_part(letters: Letters, request: u64, given: *const Buffers) -> Result<(), u32> {
    let node = find(request)?;
    node.request()?;
    let (mut body, mut total) = (Vec::new(), 0);
    if let Some(given) = given.as_ref() {
        if given.size as usize != size_of::<Buffers>() {
            return Err(INVALID_PARAMETER);
        }
        if let Some(text) = head_text(letters, given.headers as *const u8, given.headers_length) {
            add_headers(&mut node.request()?.headers.lock(), &text, ADD | REPLACE)?;
        }
        (body, total) = (bytes_of(given.buffer as *const u8, given.length), given.total);
    }
    let own = node.clone();
    node.run(move || web::begin(&own, &body, total).map(|()| 1)).map(|_| ())
}
unsafe fn end_request(request: u64) -> Result<(), u32> {
    let node = find(request)?;
    let own = node.clone();
    node.run(move || web::end(&own).map(|()| 1)).map(|_| ())
}
#[bridge::export]
pub unsafe extern "system" fn HttpAddRequestHeadersA(request: u64, headers: *const u8, length: u32, flags: u32) -> i32 {
    yes(more_headers(A, request, headers, length, flags))
}
#[bridge::export]
pub unsafe extern "system" fn HttpAddRequestHeadersW(request: u64, headers: *const u16, length: u32, flags: u32) -> i32 {
    yes(more_headers(W, request, headers.cast(), length, flags))
}
#[bridge::export]
pub unsafe extern "system" fn HttpSendRequestA(request: u64, headers: *const u8, length: u32, body: *const u8, body_length: u32) -> i32 {
    yes(send(A, request, headers, length, body, body_length))
}
#[bridge::export]
pub unsafe extern "system" fn HttpSendRequestW(request: u64, headers: *const u16, length: u32, body: *const u8, body_length: u32) -> i32 {
    yes(send(W, request, headers.cast(), length, body, body_length))
}
#[bridge::export]
pub unsafe extern "system" fn HttpSendRequestExA(request: u64, given: *const Buffers, _out: u64, _flags: u32, _context: u64) -> i32 {
    yes(send_part(A, request, given))
}
#[bridge::export]
pub unsafe extern "system" fn HttpSendRequestExW(request: u64, given: *const Buffers, _out: u64, _flags: u32, _context: u64) -> i32 {
    yes(send_part(W, request, given))
}
#[bridge::export]
pub unsafe extern "system" fn HttpEndRequestA(request: u64, _out: u64, _flags: u32, _context: u64) -> i32 {
    yes(end_request(request))
}
#[bridge::export]
pub unsafe extern "system" fn HttpEndRequestW(request: u64, _out: u64, _flags: u32, _context: u64) -> i32 {
    yes(end_request(request))
}
#[bridge::export]
pub unsafe extern "system" fn InternetWriteFile(request: u64, buffer: *const u8, length: u32, count: *mut u32) -> i32 {
    yes((|| {
        let node = find(request)?;
        let own = node.request()?;
        let line = own.line.lock().clone();
        let line = line.filter(|_| *own.stage.lock() == Stage::Writing).ok_or(INCORRECT_HANDLE_STATE)?;
        let bytes = bytes_of(buffer, length);
        let (own, place) = (node.clone(), count as u64);
        node.run(move || {
            let written = line.write(&bytes).map_err(|error| web::check(error, &own))?;
            if place != 0 {
                (place as *mut u32).write(written);
            }
            Ok(1)
        }).map(|_| ())
    })())
}

/// Liest in `buffer` und schreibt nach `count`, wie viel es war. Vor der Antwort gibt es nichts, und das ist kein Fehler.
unsafe fn read(request: u64, buffer: u64, length: u32, count: u64) -> Result<(), u32> {
    let node = find(request)?;
    let own = node.request()?;
    if count == 0 || buffer == 0 && length != 0 {
        return Err(INVALID_PARAMETER);
    }
    let Some(line) = web::answered(own).filter(|_| length != 0) else {
        (count as *mut u32).write(0);
        return Ok(());
    };
    if web::is_ready(&line, length) {
        // Es liegt schon alles da: gleich fertig, auch in einer Sitzung im Hintergrund, und ohne Meldung
        (count as *mut u32).write(web::read_quietly(&node, &line, buffer, length)?);
        return Ok(());
    }
    let own = node.clone();
    node.run(move || {
        let got = line.read(buffer as *mut u8, length).map_err(|error| web::check(error, &own))?;
        (count as *mut u32).write(got);
        Ok(1)
    }).map(|_| ())
}
#[bridge::export]
pub unsafe extern "system" fn InternetReadFile(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32 {
    yes(read(request, buffer as u64, length, count as u64))
}
unsafe fn read_more(request: u64, given: *mut Buffers) -> Result<(), u32> {
    let Some(given) = given.as_mut().filter(|given| given.size as usize == size_of::<Buffers>()) else { return Err(INVALID_PARAMETER) };
    read(request, given.buffer as u64, given.length, &raw mut given.length as u64)
}
#[bridge::export]
pub unsafe extern "system" fn InternetReadFileExA(request: u64, given: *mut Buffers, _flags: u32, _context: u64) -> i32 {
    yes(read_more(request, given))
}
#[bridge::export]
pub unsafe extern "system" fn InternetReadFileExW(request: u64, given: *mut Buffers, _flags: u32, _context: u64) -> i32 {
    yes(read_more(request, given))
}
#[bridge::export]
pub unsafe extern "system" fn InternetQueryDataAvailable(request: u64, count: *mut u32, _flags: u32, _context: u64) -> i32 {
    yes((|| {
        let node = find(request)?;
        let own = node.request()?;
        if count.is_null() {
            return Err(INVALID_PARAMETER);
        }
        let Some(line) = web::answered(own) else {
            count.write(0);
            return Ok(());
        };
        if web::is_ready(&line, 1) {
            count.write(line.available().map_err(|error| web::check(error, &node))?);
            return Ok(());
        }
        let (own, place) = (node.clone(), count as u64);
        node.run(move || {
            let there = line.available().map_err(|error| web::check(error, &own))?;
            (place as *mut u32).write(there);
            // Hier ist das Ergebnis die Zahl selbst.
            Ok(there.into())
        }).map(|_| ())
    })())
}

unsafe fn info(letters: Letters, request: u64, level: u32, buffer: *mut u8, length: *mut u32, index: *mut u32) -> Result<(), u32> {
    const STATUS: u32 = 19;
    const RAW: u32 = 21;
    const RAW_LINES: u32 = 22;
    const METHOD: u32 = 45;
    const CUSTOM: u32 = 0xffff;
    const OF_REQUEST: u32 = 0x8000_0000;
    const NOT_TEXT: u32 = 0x6800_0000;
    let node = find(request)?;
    let request = node.request()?;
    if length.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let name = match level & 0xffff {
        CUSTOM => Some(letters.read(buffer, None).filter(|name| !name.is_empty()).ok_or(HEADER_NOT_FOUND)?),
        _ => None,
    };
    let mut at = if index.is_null() { 0 } else { index.read() };
    let line = web::answered(request);
    let missing = |error| if matches!(error, INVALID_PARAMETER | INCORRECT_HANDLE_STATE) { HEADER_NOT_FOUND } else { error };
    let is_early = line.is_none() && level & !NOT_TEXT == STATUS;
    if level & NOT_TEXT != 0 && (line.is_some() || is_early) {
        let bytes = match &line {
            Some(line) => line.query(level, name.as_deref(), &mut at).map_err(missing)?,
            None => vec![0; 4],
        };
        let fits = length.read() as usize >= bytes.len() && !buffer.is_null();
        length.write(bytes.len() as u32);
        if !fits {
            return Err(INSUFFICIENT_BUFFER);
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    } else {
        let text = match (level & 0xffff, &line) {
            (METHOD, _) => request.method.clone(),
            (raw @ (RAW | RAW_LINES), _) if level & OF_REQUEST != 0 => {
                let end = if raw == RAW { "\0" } else { "\r\n" };
                let object = if line.is_some() { request.now.lock().path.clone() } else { request.object.clone() };
                format!("{} {object} HTTP/1.1{end}{}{end}", request.method, request.headers.lock().text(end))
            }
            (raw @ (RAW | RAW_LINES), Some(line)) => line.raw_answer(if raw == RAW { "\0" } else { "\r\n" })?,
            (CUSTOM, _) if level & OF_REQUEST != 0 => {
                at += 1;
                let headers = request.headers.lock();
                let found = headers.all(name.as_deref().unwrap_or_default()).nth(at as usize - 1).map(String::from);
                found.ok_or(HEADER_NOT_FOUND)?
            }
            (_, Some(line)) => line.text(level, name.as_deref(), &mut at).map_err(missing)?,
            (STATUS, None) if level & (OF_REQUEST | NOT_TEXT) == 0 => "0".into(),
            (RAW, None) => "\0".into(),
            (RAW_LINES, None) => "\r\n\r\n".into(),
            _ => return Err(HEADER_NOT_FOUND),
        };
        let (bytes, fits) = letters.write(&text, buffer, length.read() as usize);
        length.write(if fits { bytes - letters.size() as u32 } else { bytes });
        if !fits {
            return Err(INSUFFICIENT_BUFFER);
        }
    }
    if !index.is_null() {
        index.write(at);
    }
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn HttpQueryInfoA(request: u64, level: u32, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32 {
    yes(info(A, request, level, buffer, length, index))
}
#[bridge::export]
pub unsafe extern "system" fn HttpQueryInfoW(request: u64, level: u32, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32 {
    yes(info(W, request, level, buffer, length, index))
}

/// Antworten im Klartext gibt es nur bei FTP.
unsafe fn last_response(error: *mut u32, buffer: *mut u8, length: *mut u32, size: usize) -> Result<(), u32> {
    if error.is_null() || length.is_null() {
        return Err(INVALID_PARAMETER);
    }
    if !buffer.is_null() && length.read() != 0 {
        buffer.write_bytes(0, size);
    }
    error.write(0);
    length.write(0);
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetLastResponseInfoA(error: *mut u32, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(last_response(error, buffer, length, 1))
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetLastResponseInfoW(error: *mut u32, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(last_response(error, buffer, length, 2))
}
/// Fenster zu Fehlern zeigen wir nicht. Niemand hat also etwas erlaubt.
#[bridge::export]
pub extern "system" fn InternetErrorDlg(window: u64, _request: u64, _error: u32, _flags: u32, _data: u64) -> u32 {
    if window == 0 { INVALID_HANDLE } else { CANCELLED }
}
#[bridge::export]
pub extern "system" fn InternetConfirmZoneCrossing(_window: u64, _from: u64, _to: u64, _post: i32) -> u32 {
    0
}
#[bridge::export]
pub extern "system" fn InternetConfirmZoneCrossingA(_window: u64, _from: u64, _to: u64, _post: i32) -> u32 {
    0
}
#[bridge::export]
pub extern "system" fn InternetConfirmZoneCrossingW(_window: u64, _from: u64, _to: u64, _post: i32) -> u32 {
    0
}

#[bridge::import]
#[link(name = "iphlpapi", kind = "raw-dylib")]
extern "system" {
    fn GetBestInterface(address: u32, index: *mut u32) -> u32;
}
/// Ob ein Weg nach draußen führt. Gefragt wird nur die eigene Karte, verschickt wird nichts.
fn is_online() -> bool {
    const OUTSIDE: u32 = u32::from_le_bytes([192, 0, 2, 1]);
    unsafe { GetBestInterface(OUTSIDE, &mut 0) == 0 }
}
unsafe fn connected(letters: Letters, flags: *mut u32, name: *mut u8, room: u32, reserved: u32) -> i32 {
    const LAN: u32 = 2;
    const OFFLINE: u32 = 0x20;
    let is_online = is_online();
    if reserved != 0 {
        return yes(Err(INVALID_PARAMETER));
    }
    if !flags.is_null() {
        flags.write(if is_online { LAN } else { OFFLINE });
    }
    letters.write(if is_online { "LAN" } else { "" }, name, room as usize * letters.size());
    is_online.into()
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetConnectedState(flags: *mut u32, reserved: u32) -> i32 {
    connected(A, flags, core::ptr::null_mut(), 0, reserved)
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetConnectedStateEx(flags: *mut u32, name: *mut u8, room: u32, reserved: u32) -> i32 {
    connected(A, flags, name, room, reserved)
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetConnectedStateExA(flags: *mut u32, name: *mut u8, room: u32, reserved: u32) -> i32 {
    connected(A, flags, name, room, reserved)
}
#[bridge::export]
pub unsafe extern "system" fn InternetGetConnectedStateExW(flags: *mut u32, name: *mut u16, room: u32, reserved: u32) -> i32 {
    connected(W, flags, name.cast(), room, reserved)
}
#[bridge::export]
pub extern "system" fn InternetAttemptConnect(_reserved: u32) -> u32 {
    if is_online() { 0 } else { NOT_CONNECTED }
}
#[bridge::export]
pub extern "system" fn InternetAutodial(_flags: u32, _window: u64) -> i32 {
    yes(if is_online() { Ok(()) } else { Err(NOT_CONNECTED) })
}
#[bridge::export]
pub extern "system" fn InternetGoOnlineA(_url: u64, _window: u64, _flags: u32) -> i32 {
    yes(if is_online() { Ok(()) } else { Err(NOT_CONNECTED) })
}
#[bridge::export]
pub extern "system" fn InternetGoOnlineW(_url: u64, _window: u64, _flags: u32) -> i32 {
    yes(if is_online() { Ok(()) } else { Err(NOT_CONNECTED) })
}
/// Fragt den Server wirklich, irgendeine Antwort genügt.
unsafe fn check_connection(letters: Letters, url: *const u8) -> Result<(), u32> {
    if url.is_null() {
        return if is_online() { Ok(()) } else { Err(NOT_CONNECTED) };
    }
    let target = letters.read(url, None).and_then(|url| Target::read(&url)).ok_or(INVALID_URL)?;
    let session = add(None, Options { context: 0, callback: 0, ..COMMON.lock().clone() }, Kind::Session { inner: web::open(None)?, is_async: false, proxy: None });
    let options = session.options.lock().clone();
    let request = prepare(session.clone(), options, "HEAD".into(), (target.clone(), target.path), String::new(), Headers::default(), web::RELOAD);
    let result = web::exchange(&request, &[]);
    let _ = close(session.id);
    result
}
#[bridge::export]
pub unsafe extern "system" fn InternetCheckConnectionA(url: *const u8, _flags: u32, _reserved: u32) -> i32 {
    yes(check_connection(A, url))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCheckConnectionW(url: *const u16, _flags: u32, _reserved: u32) -> i32 {
    yes(check_connection(W, url.cast()))
}
