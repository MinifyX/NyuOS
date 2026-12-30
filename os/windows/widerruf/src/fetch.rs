// SPDX-License-Identifier: GPL-2.0-or-later
//! Holt etwas mit HTTP, für die kleinen Helfer des Kernels
use crate::{line::{Line, Patience}, sys};
use alloc::{format, vec::Vec};
use zert::revoked::place;

pub fn left(patience: Patience) -> i32 {
    patience.until.map_or(0, |until| until.saturating_sub(sys::ticks())) as i32
}
/// Holt etwas mit HTTP. Umleitungen folgen wir nicht, das braucht hier niemand.
pub fn fetch(url: &str, body: Option<&[u8]>, most: usize, patience: Patience) -> Option<Vec<u8>> {
    let (host, port, path) = place(url)?;
    let mut line = Line::open(&host, port, 0, (left(patience) / 2).max(1), &|_| {}).ok()?;
    let name = if port == 80 { host } else { format!("{host}:{port}") };
    // Mit 1.0 kommt die Antwort in einem Stück.
    let more = body.map_or_else(alloc::string::String::new, |body| format!("Content-Type: application/ocsp-request\r\nContent-Length: {}\r\n", body.len()));
    let method = if body.is_some() { "POST" } else { "GET" };
    line.send(&[format!("{method} {path} HTTP/1.0\r\nHost: {name}\r\nConnection: close\r\n{more}\r\n").as_bytes(), body.unwrap_or_default()].concat(), patience).ok()?;
    let (start, length) = loop {
        if let Some(end) = line.input.windows(4).position(|four| four == b"\r\n\r\n") {
            let (head, _) = http::head::Head::read(&line.input[..end + 4]).ok()??;
            if head.code != 200 || head.headers.get("Transfer-Encoding").is_some() || head.headers.get("Content-Encoding").is_some() {
                return None;
            }
            let length = head.headers.get("Content-Length").map(|value| value.trim().parse::<usize>());
            break (end + 4, length.transpose().ok()?);
        }
        if line.input.len() > 1 << 16 || !line.fill(patience).ok()? {
            return None;
        }
    };
    if length.is_some_and(|length| length > most) {
        return None;
    }
    while length.is_none_or(|length| line.input.len() < start + length) {
        if line.input.len() > start + most {
            return None;
        }
        if !line.fill(patience).ok()? {
            break;
        }
    }
    let all = line.input.get(start..length.map_or(line.input.len(), |length| start + length))?;
    (all.len() <= most).then(|| all.to_vec())
}
