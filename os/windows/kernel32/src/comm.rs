// SPDX-License-Identifier: GPL-2.0-or-later
//! Einstellungen für serielle Anschlüsse als Text, wie sie auch `mode` versteht. Anschlüsse selbst gibt es keine.
//!
//! Die alte Form zählt nur Werte auf (`9600,n,8,1,x`), die neue nennt sie beim Namen (`baud=9600 parity=n`).
use crate::*;

/// DCB
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Settings {
    size: u32,
    speed: u32,
    flags: u32,
    unused: [u16; 3],
    bits: u8,
    parity: u8,
    stop: u8,
    rest: [u8; 7],
}
/// COMMTIMEOUTS
type Timeouts = [u32; 5];

const CTS: u32 = 1 << 2;
const DSR: u32 = 1 << 3;
const DTR_SHIFT: u32 = 4;
const SENSE_DSR: u32 = 1 << 6;
const XON: u32 = 3 << 8;
const RTS_SHIFT: u32 = 12;

impl Settings {
    fn flag(&mut self, mask: u32, on: bool) {
        self.flags = if on { self.flags | mask } else { self.flags & !mask };
    }
    /// 0 = aus, 1 = an, 2 = als Quittung
    fn line(&mut self, shift: u32, how: u32) {
        self.flags = self.flags & !(3 << shift) | how << shift;
    }
    fn speed(&mut self, text: &[u8]) -> Option<()> {
        if text.is_empty() || !text.iter().all(u8::is_ascii_digit) {
            return None;
        }
        // Für die üblichen Geschwindigkeiten reichen zwei Ziffern.
        self.speed = match text.iter().fold(0u32, |sum, &c| sum.wrapping_mul(10).wrapping_add(u32::from(c - b'0'))) {
            11 => 110,
            15 => 150,
            30 => 300,
            60 => 600,
            12 => 1200,
            24 => 2400,
            48 => 4800,
            96 => 9600,
            19 => 19200,
            speed => speed,
        };
        Some(())
    }
    fn parity(&mut self, text: &[u8]) -> Option<()> {
        let [letter] = text else { return None };
        self.parity = b"NOEMS".iter().position(|known| known == letter)? as u8;
        Some(())
    }
    fn bits(&mut self, text: &[u8]) -> Option<()> {
        let [digit @ b'5'..=b'8'] = text else { return None };
        self.bits = digit - b'0';
        Some(())
    }
    fn stop(&mut self, text: &[u8]) -> Option<()> {
        self.stop = [&b"1"[..], b"1.5", b"2"].iter().position(|&known| known == text)? as u8;
        Some(())
    }
}
fn switch(text: &[u8]) -> Option<bool> {
    match text {
        b"ON" => Some(true),
        b"OFF" => Some(false),
        _ => None,
    }
}
/// Vorn darf der Anschluss stehen: `COM1:`
fn without_port(text: &[u8]) -> &[u8] {
    match text {
        [b'C', b'O', b'M', b'1'..=b'9', rest @ ..] => {
            let rest = rest.trim_ascii_start();
            rest.strip_prefix(b":").unwrap_or(rest).trim_ascii_start()
        }
        _ => text,
    }
}
fn read(text: &[u8], settings: &mut Settings, timeouts: &mut Timeouts) -> Option<()> {
    let text = text.to_ascii_uppercase();
    let text = without_port(&text);
    let mut has_stop = false;
    if text.first().is_some_and(u8::is_ascii_digit) {
        let mut parts = text.split(|&c| c == b',').map(<[u8]>::trim_ascii);
        settings.speed(parts.next()?)?;
        let mut how = &b""[..];
        for (i, part) in parts.enumerate().filter(|(_, part)| !part.is_empty()) {
            match i {
                0 => settings.parity(part)?,
                1 => settings.bits(part)?,
                2 => {
                    settings.stop(part)?;
                    has_stop = true;
                }
                3 if matches!(part, b"X" | b"P") => how = part,
                _ => return None,
            }
        }
        let by_line = how == b"P";
        settings.flag(XON, how == b"X");
        settings.flag(CTS | DSR, by_line);
        settings.line(DTR_SHIFT, 1 + u32::from(by_line));
        settings.line(RTS_SHIFT, 1 + u32::from(by_line));
    } else {
        // Ein Leerzeichen vor dem ersten Namen erlaubt auch Windows nicht.
        if text.first() == Some(&b' ') {
            return None;
        }
        for part in text.split(|&c| c == b' ').filter(|part| !part.is_empty()) {
            let at = part.iter().position(|&c| c == b'=')?;
            let value = &part[at + 1..];
            match &part[..at] {
                b"BAUD" => settings.speed(value)?,
                b"PARITY" => settings.parity(value)?,
                b"DATA" => settings.bits(value)?,
                b"STOP" => {
                    settings.stop(value)?;
                    has_stop = true;
                }
                b"TO" => *timeouts = [0, 0, 0, 0, if switch(value)? { 60_000 } else { 0 }],
                b"XON" => settings.flag(XON, switch(value)?),
                b"ODSR" => settings.flag(DSR, switch(value)?),
                b"OCTS" => settings.flag(CTS, switch(value)?),
                b"IDSR" => settings.flag(SENSE_DSR, switch(value)?),
                b"DTR" => settings.line(DTR_SHIFT, switch(value)?.into()),
                b"RTS" => settings.line(RTS_SHIFT, switch(value)?.into()),
                _ => return None,
            }
        }
    }
    if !has_stop {
        settings.stop = if settings.speed == 110 { 2 } else { 0 };
    }
    Some(())
}
/// Nur was ganz stimmt, ändert etwas.
unsafe fn build(text: &[u8], settings: *mut Settings, timeouts: *mut Timeouts) -> i32 {
    let mut new = settings.read_unaligned();
    let mut times = if timeouts.is_null() { [0; 5] } else { timeouts.read_unaligned() };
    if read(text, &mut new, &mut times).is_none() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    settings.write_unaligned(new);
    if !timeouts.is_null() {
        timeouts.write_unaligned(times);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn BuildCommDCBA(text: *const u8, settings: *mut Settings) -> i32 {
    build(text::slice(text), settings, core::ptr::null_mut())
}
#[bridge::export]
pub unsafe extern "system" fn BuildCommDCBW(text: *const u16, settings: *mut Settings) -> i32 {
    build(&narrow(text::slice(text)), settings, core::ptr::null_mut())
}
#[bridge::export]
pub unsafe extern "system" fn BuildCommDCBAndTimeoutsA(text: *const u8, settings: *mut Settings, timeouts: *mut Timeouts) -> i32 {
    build(text::slice(text), settings, timeouts)
}
#[bridge::export]
pub unsafe extern "system" fn BuildCommDCBAndTimeoutsW(text: *const u16, settings: *mut Settings, timeouts: *mut Timeouts) -> i32 {
    build(&narrow(text::slice(text)), settings, timeouts)
}
