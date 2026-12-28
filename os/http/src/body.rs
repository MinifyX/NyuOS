// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo der Rumpf einer Antwort aufhört: nach einer Länge, nach Stücken oder mit der Verbindung
use crate::Broken;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Noch so viele Bytes
    Length(u64),
    /// Zeile mit der Größe eines Stücks
    Size,
    Chunk(u64),
    /// Zeilenende hinter einem Stück
    Gap,
    /// Kopfzeilen hinter dem letzten Stück
    Trailer,
    UntilEnd,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    stage: Stage,
    /// Angefangene Zeile
    line: Vec<u8>,
    extra: usize,
}
impl Body {
    pub fn length(length: u64) -> Self {
        Body { stage: Stage::Length(length), line: Vec::new(), extra: 0 }
    }
    pub fn chunks() -> Self {
        Body { stage: Stage::Size, ..Body::length(0) }
    }
    pub fn until_end() -> Self {
        Body { stage: Stage::UntilEnd, ..Body::length(0) }
    }
    pub fn is_done(&self) -> bool {
        self.stage == Stage::Length(0)
    }
    /// Endet erst mit der Verbindung
    pub fn is_open_end(&self) -> bool {
        self.stage == Stage::UntilEnd
    }
    /// Hängt an `out`, was zum Rumpf gehört. Liefert, wie viele Bytes davon verbraucht sind.
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<usize, Broken> {
        let mut at = 0;
        while at < bytes.len() && !self.is_done() {
            let rest = &bytes[at..];
            match &mut self.stage {
                Stage::UntilEnd => {
                    out.extend_from_slice(rest);
                    at = bytes.len();
                }
                Stage::Length(left) | Stage::Chunk(left) => {
                    let count = rest.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
                    out.extend_from_slice(&rest[..count]);
                    *left -= count as u64;
                    at += count;
                    if self.stage == Stage::Chunk(0) {
                        self.stage = Stage::Gap;
                    }
                }
                Stage::Size | Stage::Gap | Stage::Trailer => {
                    let end = rest.iter().position(|&byte| byte == b'\n');
                    let count = end.map_or(rest.len(), |end| end + 1);
                    self.line.extend_from_slice(&rest[..count]);
                    at += count;
                    self.extra += count;
                    if self.line.len() > 4096 || self.stage == Stage::Trailer && self.extra > crate::head::LONGEST {
                        return Err(Broken);
                    }
                    if end.is_some() {
                        self.line()?;
                    }
                }
            }
        }
        Ok(at)
    }
    fn line(&mut self) -> Result<(), Broken> {
        let line = core::mem::take(&mut self.line);
        let line = line.strip_suffix(b"\n").unwrap_or(&line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        self.stage = match self.stage {
            Stage::Gap if line.is_empty() => Stage::Size,
            Stage::Gap => return Err(Broken),
            Stage::Trailer if line.is_empty() => Stage::Length(0),
            Stage::Trailer => Stage::Trailer,
            _ => {
                // Hinter einem Strichpunkt stehen Angaben, die niemand braucht.
                let size = line.split(|&byte| byte == b';').next().unwrap_or_default().trim_ascii_end();
                if size.is_empty() || size.len() > 15 || !size.iter().all(u8::is_ascii_hexdigit) {
                    return Err(Broken);
                }
                self.extra = 0;
                match size.iter().fold(0, |sum, &digit| sum << 4 | u64::from((digit as char).to_digit(16).unwrap_or(0))) {
                    0 => Stage::Trailer,
                    size => Stage::Chunk(size),
                }
            }
        };
        Ok(())
    }
}
