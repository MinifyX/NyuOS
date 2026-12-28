// SPDX-License-Identifier: GPL-2.0-or-later
//! Lesen und Schreiben der Nachrichten: Zahlen mit dem höchsten Byte zuerst, vor jeder Liste ihre Länge
use crate::Fault;
use alloc::vec::Vec;

#[derive(Clone, Copy)]
pub struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn take(&mut self, count: usize) -> Result<&'a [u8], Fault> {
        let (now, later) = self.0.split_at_checked(count).ok_or(Fault::Protocol)?;
        self.0 = later;
        Ok(now)
    }
    /// Zahl aus so vielen Bytes
    pub fn number(&mut self, bytes: usize) -> Result<usize, Fault> {
        Ok(self.take(bytes)?.iter().fold(0, |sum, &byte| sum << 8 | usize::from(byte)))
    }
    pub fn short(&mut self) -> Result<u16, Fault> {
        Ok(self.number(2)? as u16)
    }
    /// Etwas, vor dem seine Länge in so vielen Bytes steht
    pub fn list(&mut self, bytes: usize) -> Result<Reader<'a>, Fault> {
        let length = self.number(bytes)?;
        self.take(length).map(Reader)
    }
    pub fn end(&self) -> Result<(), Fault> {
        if self.0.is_empty() { Ok(()) } else { Err(Fault::Protocol) }
    }
}
/// Schreibt etwas und trägt danach seine Länge davor ein.
pub fn list(out: &mut Vec<u8>, bytes: usize, fill: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.resize(start + bytes, 0);
    fill(out);
    let length = out.len() - start - bytes;
    assert!(length >> (8 * bytes) == 0);
    (0..bytes).for_each(|at| out[start + at] = (length >> (8 * (bytes - 1 - at))) as u8);
}
pub fn short(out: &mut Vec<u8>, number: u16) {
    out.extend(number.to_be_bytes());
}
/// Erweiterungen, jede nur einmal
pub fn extensions<'a>(mut from: Reader<'a>) -> Result<Vec<(u16, Reader<'a>)>, Fault> {
    let mut found: Vec<(u16, Reader)> = Vec::new();
    if from.0.is_empty() {
        return Ok(found);
    }
    let mut all = from.list(2)?;
    from.end()?;
    while !all.0.is_empty() {
        let (kind, content) = (all.short()?, all.list(2)?);
        if found.iter().any(|one| one.0 == kind) || found.len() >= 64 {
            return Err(Fault::Protocol);
        }
        found.push((kind, content));
    }
    Ok(found)
}
