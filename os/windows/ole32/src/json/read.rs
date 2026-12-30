// SPDX-License-Identifier: GPL-2.0-or-later
//! Text zu Werten. So streng wie Windows: keine Kommentare, kein Komma am Ende, keine Zeichen vor der ersten Klammer.
use super::*;

/// So viele Werte dürfen ineinanderstecken.
const DEEPEST: usize = 512;

struct Reader<'a> {
    text: &'a [u16],
    at: usize,
}
pub fn read(text: &[u16]) -> Result<Held> {
    let mut reader = Reader { text, at: 0 };
    let found = reader.value(1)?;
    reader.space();
    if reader.at == text.len() { Ok(found) } else { Err(BAD_TEXT) }
}
impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).and_then(|&unit| u8::try_from(unit).ok())
    }
    fn skip(&mut self, sign: u8) -> bool {
        let there = self.peek() == Some(sign);
        self.at += usize::from(there);
        there
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }
    fn word(&mut self, word: &str, content: Content) -> Result<Held> {
        if !word.bytes().all(|sign| self.skip(sign)) {
            return Err(BAD_TEXT);
        }
        Ok(value(content))
    }
    fn value(&mut self, depth: usize) -> Result<Held> {
        if depth > DEEPEST {
            return Err(TOO_DEEP);
        }
        self.space();
        match self.peek() {
            Some(b'n') => self.word("null", Content::Null),
            Some(b't') => self.word("true", Content::Truth(1)),
            Some(b'f') => self.word("false", Content::Truth(0)),
            Some(b'"') => Ok(value(Content::Text(self.string()?))),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            _ => self.number(),
        }
    }
    fn array(&mut self, depth: usize) -> Result<Held> {
        self.at += 1;
        let mut list = Vec::new();
        self.space();
        if !self.skip(b']') {
            loop {
                list.push(self.value(depth + 1)?);
                self.space();
                if self.skip(b']') {
                    break;
                }
                if !self.skip(b',') {
                    return Err(BAD_TEXT);
                }
            }
        }
        Ok(value(Content::Array(array(list))))
    }
    fn object(&mut self, depth: usize) -> Result<Held> {
        self.at += 1;
        let made = object();
        let into: &Object = unsafe { &*owner(made.0 as *const Face) };
        self.space();
        if !self.skip(b'}') {
            loop {
                self.space();
                let name = self.string()?;
                self.space();
                if !self.skip(b':') {
                    return Err(BAD_TEXT);
                }
                // Steht ein Name zweimal da, gilt der letzte Wert.
                drop(into.set(&name, self.value(depth + 1)?));
                self.space();
                if self.skip(b'}') {
                    break;
                }
                if !self.skip(b',') {
                    return Err(BAD_TEXT);
                }
            }
        }
        Ok(value(Content::Object(made)))
    }
    fn string(&mut self) -> Result<Vec<u16>> {
        if !self.skip(b'"') {
            return Err(BAD_TEXT);
        }
        let mut made = Vec::new();
        loop {
            let unit = *self.text.get(self.at).ok_or(BAD_TEXT)?;
            self.at += 1;
            made.push(match unit {
                0x22 => return Ok(made),
                0x5c => self.escaped()?,
                0..0x20 => return Err(BAD_TEXT),
                _ => unit,
            });
        }
    }
    /// Halbe Zeichen bleiben, wie sie sind, auch einzeln.
    fn escaped(&mut self) -> Result<u16> {
        let sign = self.peek().ok_or(BAD_TEXT)?;
        self.at += 1;
        Ok(match sign {
            b'"' | b'\\' | b'/' => sign,
            b'b' => 8,
            b'f' => 12,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'u' => {
                let mut unit = 0;
                for _ in 0..4 {
                    let digit = self.peek().and_then(|sign| char::from(sign).to_digit(16)).ok_or(BAD_TEXT)?;
                    self.at += 1;
                    unit = unit << 4 | digit as u16;
                }
                return Ok(unit);
            }
            _ => return Err(BAD_TEXT),
        }
        .into())
    }
    fn digits(&mut self) -> Result<()> {
        let start = self.at;
        while self.peek().is_some_and(|sign| sign.is_ascii_digit()) {
            self.at += 1;
        }
        if self.at == start { Err(BAD_TEXT) } else { Ok(()) }
    }
    fn number(&mut self) -> Result<Held> {
        let start = self.at;
        self.skip(b'-');
        // Nach einer führenden 0 darf keine Ziffer kommen, sie bliebe dann übrig.
        if !self.skip(b'0') {
            self.digits()?;
        }
        if self.skip(b'.') {
            self.digits()?;
        }
        let end = self.at;
        if self.skip(b'e') || self.skip(b'E') {
            let _ = self.skip(b'+') || self.skip(b'-');
            self.digits()?;
        }
        let text: String = self.text[start..self.at].iter().map(|&unit| char::from(unit as u8)).collect();
        let number: f64 = text.parse().map_err(|_| BAD_TEXT)?;
        // Zu groß, oder so klein, dass nichts übrig bleibt
        let nothing = text[..end - start].bytes().all(|sign| matches!(sign, b'-' | b'.' | b'0'));
        if number.is_infinite() || number == 0.0 && !nothing {
            return Err(BAD_NUMBER);
        }
        Ok(value(Content::Number(number)))
    }
}
