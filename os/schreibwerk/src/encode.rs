// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Bytes wird Text und wieder zurück. Was nur geöffnet und gespeichert wird, bleibt Byte für Byte gleich.
use alloc::{borrow::Cow, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Charset {
    Utf8,
    Utf16Le,
    Utf16Be,
    /// Windows-1252, das übliche „ANSI“ in Westeuropa
    Ansi,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Encoding {
    pub kind: Charset,
    /// Steht am Anfang der Datei eine Marke, woran man sie erkennt?
    pub mark: bool,
}
pub const UTF8: Encoding = Encoding { kind: Charset::Utf8, mark: false };
/// Was sich unten in der Leiste auswählen lässt
pub const ENCODINGS: [Encoding; 5] = [
    UTF8,
    Encoding { kind: Charset::Utf8, mark: true },
    Encoding { kind: Charset::Utf16Le, mark: true },
    Encoding { kind: Charset::Utf16Be, mark: true },
    Encoding { kind: Charset::Ansi, mark: false },
];
impl Encoding {
    pub fn name(self) -> &'static str {
        match (self.kind, self.mark) {
            (Charset::Utf8, false) => "UTF-8",
            (Charset::Utf8, true) => "UTF-8 mit BOM",
            (Charset::Utf16Le, _) => "UTF-16 LE",
            (Charset::Utf16Be, _) => "UTF-16 BE",
            (Charset::Ansi, _) => "ANSI",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ending {
    /// Windows
    CrLf,
    /// Linux und macOS
    Lf,
    /// Alte Macs
    Cr,
}
impl Ending {
    pub fn text(self) -> &'static str {
        match self {
            Ending::CrLf => "\r\n",
            Ending::Lf => "\n",
            Ending::Cr => "\r",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Ending::CrLf => "Windows",
            Ending::Lf => "Linux",
            Ending::Cr => "Mac (alt)",
        }
    }
    /// Das häufigere gewinnt. Ohne eine einzige Zeile gilt das übliche von Windows.
    pub fn of(text: &str) -> Ending {
        let (mut both, mut feed, mut lone, mut before) = (0, 0, 0, 0);
        for byte in text.bytes() {
            match byte {
                b'\n' if before == b'\r' => {
                    both += 1;
                    lone -= 1;
                }
                b'\n' => feed += 1,
                b'\r' => lone += 1,
                _ => {}
            }
            before = byte;
        }
        // Einzelne `\r` neben richtigen Zeilen sind nur Zeichen im Text.
        if both + feed == 0 && lone > 0 {
            Ending::Cr
        } else if feed > both {
            Ending::Lf
        } else {
            Ending::CrLf
        }
    }
}

const SPECIAL: [u16; 32] = [0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122,
    0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178];
fn from_ansi(byte: u8) -> char {
    match byte {
        0x80..0xa0 => char::from_u32(SPECIAL[usize::from(byte - 0x80)].into()).unwrap_or('?'),
        _ => byte.into(),
    }
}
fn to_ansi(c: char) -> Option<u8> {
    match u32::from(c) {
        code @ (0..0x80 | 0xa0..0x100) => Some(code as u8),
        code => SPECIAL.iter().position(|special| u32::from(*special) == code).map(|i| 0x80 + i as u8),
    }
}

/// Was in einer Datei steht
#[derive(Debug, PartialEq)]
pub struct Read<'a> {
    pub text: Cow<'a, str>,
    pub encoding: Encoding,
    /// Etwas ließ sich nicht lesen und ist jetzt ein �. Speichern würde die Datei verändern.
    pub damaged: bool,
}

/// Erkennt den Zeichensatz: zuerst an der Marke, dann daran, was gültig ist
pub fn detect(bytes: &[u8]) -> Encoding {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Encoding { kind: Charset::Utf8, mark: true };
    }
    for (mark, kind) in [([0xff, 0xfe], Charset::Utf16Le), ([0xfe, 0xff], Charset::Utf16Be)] {
        if bytes.starts_with(&mark) {
            return Encoding { kind, mark: true };
        }
    }
    // UTF-16 ohne Marke: In westlichem Text ist fast jedes zweite Byte eine Null.
    let start = &bytes[..bytes.len().min(4096) & !1];
    let zeros = |odd: usize| start.iter().skip(odd).step_by(2).filter(|byte| **byte == 0).count();
    let (even, odd) = (zeros(0), zeros(1));
    if bytes.len() % 2 == 0 && start.len() >= 4 && (even + odd) * 4 > start.len() {
        if even * 10 < odd {
            return Encoding { kind: Charset::Utf16Le, mark: false };
        }
        if odd * 10 < even {
            return Encoding { kind: Charset::Utf16Be, mark: false };
        }
    }
    if core::str::from_utf8(bytes).is_ok() {
        UTF8
    } else {
        Encoding { kind: Charset::Ansi, mark: false }
    }
}

/// Liest mit genau diesem Zeichensatz, auch wenn jemand ihn von Hand wählt.
pub fn read(bytes: &[u8], encoding: Encoding) -> Read<'_> {
    let mark: &[u8] = match encoding.kind {
        Charset::Utf8 => &[0xef, 0xbb, 0xbf],
        Charset::Utf16Le => &[0xff, 0xfe],
        Charset::Utf16Be => &[0xfe, 0xff],
        Charset::Ansi => &[],
    };
    let found = !mark.is_empty() && bytes.starts_with(mark);
    let encoding = Encoding { mark: found, ..encoding };
    let bytes = &bytes[if found { mark.len() } else { 0 }..];
    let (text, damaged) = match encoding.kind {
        Charset::Utf8 => match String::from_utf8_lossy(bytes) {
            Cow::Borrowed(text) => (Cow::Borrowed(text), false),
            Cow::Owned(text) => (Cow::Owned(text), true),
        },
        Charset::Ansi => (Cow::Owned(bytes.iter().map(|byte| from_ansi(*byte)).collect()), false),
        kind => {
            let units = bytes.chunks_exact(2).map(|pair| if kind == Charset::Utf16Le { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) });
            let mut damaged = bytes.len() % 2 != 0;
            let mut text = String::with_capacity(bytes.len() / 2);
            for c in char::decode_utf16(units) {
                damaged |= c.is_err();
                text.push(c.unwrap_or('\u{fffd}'));
            }
            (Cow::Owned(text), damaged)
        }
    };
    Read { text, encoding, damaged }
}

/// Was sich in „ANSI“ nicht schreiben lässt, zum Beispiel ein Emoji. Danach fragt der Editor, ob es UTF-8 werden soll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unknown(pub char);

pub fn write<'a>(parts: impl Iterator<Item = &'a str>, encoding: Encoding) -> Result<Vec<u8>, Unknown> {
    let mut out = Vec::new();
    let mark = encoding.mark.then_some("\u{feff}");
    for part in mark.into_iter().chain(parts) {
        match encoding.kind {
            Charset::Utf8 => out.extend_from_slice(part.as_bytes()),
            Charset::Utf16Le => part.encode_utf16().for_each(|unit| out.extend(unit.to_le_bytes())),
            Charset::Utf16Be => part.encode_utf16().for_each(|unit| out.extend(unit.to_be_bytes())),
            Charset::Ansi => {
                for c in part.chars() {
                    out.push(to_ansi(c).ok_or(Unknown(c))?);
                }
            }
        }
    }
    Ok(out)
}
