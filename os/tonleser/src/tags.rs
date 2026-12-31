// SPDX-License-Identifier: GPL-2.0-or-later
//! Titel, Interpret, Album und Bild: ID3 in allen Fassungen, die Kommentare von Vorbis (auch in FLAC und Opus) und die Angaben in WAV.
use alloc::{borrow::Cow, string::String, vec::Vec};

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: String,
    /// Nummer auf dem Album, 0 heißt unbekannt
    pub track: u32,
    /// JPEG oder PNG, wie es in der Datei liegt
    pub picture: Vec<u8>,
    /// Text zum Mitlesen
    pub words: String,
    /// Lauter oder leiser in Dezibel, damit alle Titel gleich laut sind
    pub gain: Option<f32>,
}
fn big(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}
fn small(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}
/// Vier mal sieben Bit, so schreibt ID3 Längen.
fn seven(data: &[u8], at: usize) -> Option<usize> {
    let four = data.get(at..at + 4)?;
    four.iter().all(|&byte| byte < 128).then(|| four.iter().fold(0, |all, &byte| all << 7 | usize::from(byte)))
}
/// So lang ist ein ID3-Kopf ganz vorn, samt allen, die direkt dahinter kommen.
pub(crate) fn front(data: &[u8]) -> usize {
    ahead(data).min(data.len())
}
/// Dasselbe, auch wenn von `data` hinten etwas fehlt
pub(crate) fn ahead(data: &[u8]) -> usize {
    let mut at = 0;
    while data.get(at..at + 3) == Some(b"ID3") {
        let Some(long) = seven(data, at + 6) else { break };
        at += 10 + long + if data[at + 5] & 0x10 != 0 { 10 } else { 0 };
    }
    at
}
pub(crate) fn read(data: &[u8]) -> Tags {
    let mut tags = Tags::default();
    if data.starts_with(b"ID3") {
        three(data, &mut tags);
    }
    let rest = &data[front(data)..];
    match rest.get(..4) {
        Some(b"fLaC") => _ = flac(rest, &mut tags),
        Some(b"OggS") => {
            if let Some(packet) = crate::ogg::Packets::new(rest).nth(1) {
                let body = packet.strip_prefix(b"\x03vorbis").or(packet.strip_prefix(b"OpusTags"));
                body.and_then(|body| comments(body, &mut tags));
            }
        }
        Some(b"RIFF") => riff(rest, &mut tags),
        _ => {}
    }
    if let Some(old) = data.len().checked_sub(128).map(|at| &data[at..]).filter(|old| old.starts_with(b"TAG")) {
        let text = |range: core::ops::Range<usize>| latin(&old[range]).trim_end_matches([' ', '\0']).into();
        let fill = |own: &mut String, new: String| if own.is_empty() { *own = new };
        fill(&mut tags.title, text(3..33));
        fill(&mut tags.artist, text(33..63));
        fill(&mut tags.album, text(63..93));
        fill(&mut tags.year, text(93..97));
        if tags.track == 0 && old[125] == 0 {
            tags.track = old[126].into();
        }
    }
    tags
}
fn latin(data: &[u8]) -> String {
    data.iter().take_while(|&&byte| byte != 0).map(|&byte| char::from(byte)).collect()
}
/// Text mit der Schreibweise, die das erste Byte nennt. Liefert ihn und was dahinter steht.
fn text(kind: u8, data: &[u8]) -> (String, &[u8]) {
    if kind == 1 || kind == 2 {
        let end = data.chunks_exact(2).position(|two| two == [0, 0]).map_or(data.len(), |at| 2 * at);
        let (own, rest) = data.split_at(end);
        let turned = kind == 2 || own.starts_with(&[0xfe, 0xff]);
        let own = if own.starts_with(&[0xfe, 0xff]) || own.starts_with(&[0xff, 0xfe]) { &own[2..] } else { own };
        let units = own.chunks_exact(2).map(|two| if turned { u16::from_be_bytes([two[0], two[1]]) } else { u16::from_le_bytes([two[0], two[1]]) });
        return (char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect(), rest.get(2..).unwrap_or(&[]));
    }
    let end = data.iter().position(|&byte| byte == 0).unwrap_or(data.len());
    let own = if kind == 3 { String::from_utf8_lossy(&data[..end]).into_owned() } else { latin(&data[..end]) };
    (own, data.get(end + 1..).unwrap_or(&[]))
}
/// Manche Programme schreiben hinter jedes 0xff eine 0, damit es nicht wie Ton aussieht.
fn plain(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut last = 0;
    for &byte in data {
        if !(last == 0xff && byte == 0) {
            out.push(byte);
        }
        last = byte;
    }
    out
}
fn three(data: &[u8], tags: &mut Tags) -> Option<()> {
    let (version, flags) = (*data.get(3)?, *data.get(5)?);
    let body = data.get(10..(10 + seven(data, 6)?).min(data.len()))?;
    let body: Cow<[u8]> = if flags & 0x80 != 0 && version < 4 { plain(body).into() } else { body.into() };
    let mut at = 0;
    if flags & 0x40 != 0 && version > 2 {
        at = if version == 3 { big(&body, 0)? + 4 } else { seven(&body, 0)? };
    }
    let short = version == 2;
    loop {
        let (name, long, start, marks);
        if short {
            name = body.get(at..at + 3)?;
            long = usize::from(*body.get(at + 3)?) << 16 | usize::from(*body.get(at + 4)?) << 8 | usize::from(*body.get(at + 5)?);
            (start, marks) = (at + 6, 0);
        } else {
            name = body.get(at..at + 4)?;
            long = if version == 4 { seven(&body, at + 4).or(big(&body, at + 4))? } else { big(&body, at + 4)? };
            (start, marks) = (at + 10, *body.get(at + 9)?);
        }
        if name[0] == 0 {
            return Some(());
        }
        let own = body.get(start..start.checked_add(long)?)?;
        at = start + long;
        // Gepackt oder verschlüsselt kommt praktisch nicht vor.
        if version == 4 && marks & 0x0c != 0 || version == 3 && marks & 0xc0 != 0 {
            continue;
        }
        let own = if version == 4 && marks & 1 != 0 { own.get(4..).unwrap_or(&[]) } else { own };
        let own: Cow<[u8]> = if version == 4 && marks & 2 != 0 { plain(own).into() } else { own.into() };
        let Some((&kind, rest)) = own.split_first() else { continue };
        let read = || text(kind, rest).0.trim().into();
        match name {
            b"TIT2" | b"TT2" => tags.title = read(),
            b"TPE1" | b"TP1" => tags.artist = read(),
            b"TALB" | b"TAL" => tags.album = read(),
            b"TCON" | b"TCO" => tags.genre = read(),
            b"TDRC" | b"TYER" | b"TYE" => tags.year = text(kind, rest).0.chars().take(4).collect(),
            b"TRCK" | b"TRK" => tags.track = count(&text(kind, rest).0),
            b"TXXX" | b"TXX" => {
                let (name, rest) = text(kind, rest);
                if name.eq_ignore_ascii_case("replaygain_track_gain") {
                    tags.gain = gain(&text(kind, rest).0);
                }
            }
            b"USLT" | b"ULT" if rest.len() > 3 => tags.words = text(kind, text(kind, &rest[3..]).1).0.replace("\r\n", "\n").replace('\r', "\n"),
            b"APIC" if tags.picture.is_empty() => {
                let rest = text(0, rest).1;
                tags.picture = rest.split_first().map(|(_, rest)| text(kind, rest).1.to_vec()).unwrap_or_default();
            }
            b"PIC" if rest.len() > 4 && tags.picture.is_empty() => tags.picture = text(kind, &rest[4..]).1.to_vec(),
            _ => {}
        }
    }
}
fn count(text: &str) -> u32 {
    text.trim().chars().take_while(char::is_ascii_digit).take(6).fold(0, |all, c| 10 * all + (c as u32 - 48))
}
/// `-7.25 dB`
fn gain(text: &str) -> Option<f32> {
    let own: f32 = text.trim().split(' ').next()?.parse().ok()?;
    (own.abs() < 60.0).then_some(own)
}
/// Paare wie `TITLE=…`, davor je die Länge
fn comments(data: &[u8], tags: &mut Tags) -> Option<()> {
    let mut at = 4usize.checked_add(small(data, 0)?)?;
    let all = small(data, at)?;
    at += 4;
    for _ in 0..all.min(10_000) {
        let long = small(data, at)?;
        let own = data.get(at + 4..(at + 4).checked_add(long)?)?;
        at += 4 + long;
        let Some(cut) = own.iter().position(|&byte| byte == b'=') else { continue };
        let (name, value) = (String::from_utf8_lossy(&own[..cut]).to_ascii_uppercase(), &own[cut + 1..]);
        let read = || String::from_utf8_lossy(value).trim().into();
        let join = |own: &mut String| {
            let new: String = read();
            if !own.is_empty() {
                own.push_str(", ");
            }
            own.push_str(&new);
        };
        match name.as_str() {
            "TITLE" => tags.title = read(),
            "ARTIST" => join(&mut tags.artist),
            "ALBUM" => tags.album = read(),
            "GENRE" => tags.genre = read(),
            "DATE" | "YEAR" => tags.year = String::from_utf8_lossy(value).chars().take(4).collect(),
            "TRACKNUMBER" => tags.track = count(&String::from_utf8_lossy(value)),
            "LYRICS" | "UNSYNCEDLYRICS" => tags.words = read(),
            "REPLAYGAIN_TRACK_GAIN" => tags.gain = gain(&String::from_utf8_lossy(value)),
            "METADATA_BLOCK_PICTURE" if tags.picture.is_empty() => _ = picture(&unpack(value), tags),
            _ => {}
        }
    }
    Some(())
}
/// Das Bild, wie FLAC es ablegt
fn picture(data: &[u8], tags: &mut Tags) -> Option<()> {
    let kind = 8usize.checked_add(big(data, 4)?)?;
    let words = kind.checked_add(4)?.checked_add(big(data, kind)?)?;
    let long = big(data, words + 16)?;
    tags.picture = data.get(words + 20..(words + 20).checked_add(long)?)?.to_vec();
    Some(())
}
/// Base64
fn unpack(text: &[u8]) -> Vec<u8> {
    let (mut out, mut store, mut count) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for &c in text {
        let value = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, b'/' => 63, _ => continue };
        store = store << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((store >> count) as u8);
        }
    }
    out
}
fn flac(data: &[u8], tags: &mut Tags) -> Option<()> {
    let mut rest = &data[4..];
    loop {
        let head = big(rest, 0)?;
        let (kind, long) = (head >> 24, head & 0xff_ffff);
        let body = rest.get(4..4 + long)?;
        match kind & 0x7f {
            4 => _ = comments(body, tags),
            6 if tags.picture.is_empty() => _ = picture(body, tags),
            _ => {}
        }
        rest = &rest[4 + long..];
        if kind & 0x80 != 0 {
            return Some(());
        }
    }
}
fn riff(data: &[u8], tags: &mut Tags) {
    for (name, body) in crate::wave::parts(data) {
        if name == b"LIST" && body.starts_with(b"INFO") {
            let mut at = 4;
            while let (Some(name), Some(long)) = (body.get(at..at + 4), small(body, at + 4)) {
                let own = &body[at + 8..(at + 8).saturating_add(long).min(body.len())];
                let read = || core::str::from_utf8(own).map_or_else(|_| latin(own), |own| own.trim_end_matches('\0').into());
                match name {
                    b"INAM" => tags.title = read(),
                    b"IART" => tags.artist = read(),
                    b"IPRD" => tags.album = read(),
                    b"IGNR" => tags.genre = read(),
                    b"ICRD" => tags.year = read().chars().take(4).collect(),
                    b"ITRK" | b"IPRT" => tags.track = count(&read()),
                    _ => {}
                }
                at = (at + 8).saturating_add(long).saturating_add(long & 1);
            }
        } else if name == b"id3 " || name == b"ID3 " {
            three(body, tags);
        }
    }
}
