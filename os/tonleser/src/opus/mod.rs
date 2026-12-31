// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-3-Clause
//! Opus nach RFC 6716, 7845 und 8251, wie es in Ogg liegt. Sprache macht `voice`, Musik `music`, dazwischen teilen sie sich die Höhen.
//!
//! Der Weg folgt libopus und der Rust-Fassung opus-pure (beide BSD-3-Clause, siehe `docs/Fremde-Teile.md`). Verlorene Pakete gibt es in
//! Dateien nicht, darum fehlt hier alles, was sie verdeckt: Ein leerer Rahmen ist Stille.
mod music;
mod music_tables;
mod range;
mod voice;
mod voice_tables;
use crate::{math, ogg::Codec, Pair};
use alloc::{vec, vec::Vec};
use music::Music;
use range::Range;
use voice::Voice;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Voice,
    Both,
    Music,
}
/// Was das erste Byte eines Pakets sagt
#[derive(Clone, Copy)]
struct Kind {
    mode: Mode,
    khz: usize,
    /// Bis zu diesem Band geht die Musik.
    last: usize,
    /// Werte je Rahmen
    size: usize,
    stereo: bool,
}
fn kind(byte: u8) -> Kind {
    let (code, stereo) = (usize::from(byte >> 3), byte & 4 != 0);
    match code {
        0..=11 => Kind { mode: Mode::Voice, khz: [8, 12, 16][code / 4], last: [13, 17, 17][code / 4], size: [480, 960, 1920, 2880][code % 4], stereo },
        12..=15 => Kind { mode: Mode::Both, khz: 16, last: [19, 21][(code - 12) / 2], size: [480, 960][code % 2], stereo },
        _ => Kind { mode: Mode::Music, khz: 16, last: [13, 17, 19, 21][(code - 16) / 4], size: 120 << (code % 4), stereo },
    }
}
fn length(data: &[u8], at: &mut usize) -> Option<usize> {
    let first = usize::from(*data.get(*at)?);
    *at += 1;
    if first < 252 {
        return Some(first);
    }
    *at += 1;
    Some(first + 4 * usize::from(*data.get(*at - 1)?))
}
/// Die Rahmen eines Pakets und wie lang es ist. `inner`: Danach kommt noch eines, die Länge des letzten Rahmens steht dann dabei.
fn frames(data: &[u8], inner: bool) -> Option<(Kind, Vec<&[u8]>, usize)> {
    let first = *data.first()?;
    let kind = kind(first);
    let (mut at, mut end, mut sizes, mut same) = (1, data.len(), Vec::new(), true);
    let count = match first & 3 {
        0 => 1,
        1 => 2,
        2 => {
            same = false;
            sizes.push(length(data, &mut at)?);
            2
        }
        _ => {
            let more = *data.get(1)?;
            at = 2;
            let count = usize::from(more & 63);
            if count == 0 || count * kind.size > 5760 {
                return None;
            }
            if more & 64 != 0 {
                loop {
                    let own = *data.get(at)?;
                    at += 1;
                    end = end.checked_sub(usize::from(own.min(254)))?;
                    if own != 255 {
                        break;
                    }
                }
            }
            same = more & 128 == 0;
            if !same {
                for _ in 1..count {
                    sizes.push(length(data, &mut at)?);
                }
            }
            count
        }
    };
    let filler = data.len() - end;
    if inner {
        let last = length(data, &mut at)?;
        if same {
            sizes = vec![last; count];
        } else {
            sizes.push(last);
        }
    } else {
        let left = end.checked_sub(at)?;
        if same {
            if left % count != 0 {
                return None;
            }
            sizes = vec![left / count; count];
        } else {
            sizes.push(left.checked_sub(sizes.iter().sum())?);
        }
    }
    let mut all = Vec::with_capacity(count);
    for size in sizes {
        all.push(data.get(at..at + size)?);
        at += size;
    }
    Some((kind, all, at + filler))
}
/// Ein Strom mit einem oder zwei Kanälen
struct Stream {
    voice: Voice,
    music: Music,
    last: Option<Mode>,
    /// Am Ende des letzten Rahmens stand schon Musik zum Überblenden.
    ready: bool,
    /// Die letzten 5 ms
    end: [Pair; 240],
    window: [f32; 120],
}
impl Stream {
    fn new() -> Stream {
        let window = core::array::from_fn(|i| {
            let inner = math::sin(math::PI * (i as f64 + 0.5) / 240.0);
            let outer = math::sin(math::PI / 2.0 * inner * inner);
            (outer * outer) as f32
        });
        Stream { voice: Voice::new(), music: Music::new(), last: None, ready: false, end: [[0.0; 2]; 240], window }
    }
    fn frame(&mut self, data: &[u8], kind: Kind, out: &mut [Pair]) {
        let hard = self.last.is_some_and(|last| (last == Mode::Music) != (kind.mode == Mode::Music)) && !self.ready;
        let front = self.decode(data, kind, out);
        if hard && !front {
            // Ohne Hilfe vom Paket geht das Alte rückwärts weiter und blendet aus, sonst knackt es.
            let count = 240.min(out.len());
            for (i, out) in out[..count].iter_mut().enumerate() {
                let share = if count == 120 { self.window[i] } else if i < 120 { 0.0 } else { self.window[i - 120] };
                *out = core::array::from_fn(|side| share * out[side] + (1.0 - share) * self.end[239 - i][side]);
            }
        }
        let count = 240.min(out.len());
        self.end.copy_within(count.., 0);
        self.end[240 - count..].copy_from_slice(&out[out.len() - count..]);
    }
    /// Sagt, ob vorn schon übergeblendet ist.
    fn decode(&mut self, data: &[u8], kind: Kind, out: &mut [Pair]) -> bool {
        // Pause: Es kommt nichts, und danach fängt alles neu an.
        if data.len() < 2 {
            return false;
        }
        let mut range = Range::new(data);
        let last = self.last.replace(kind.mode);
        if kind.mode == Mode::Music {
            if last.is_some_and(|last| last != Mode::Music) && !self.ready {
                self.music.forget();
            }
            self.ready = false;
            self.music.frame(&mut range, kind.size, 0, kind.last, kind.stereo, out);
            return false;
        }
        if last == Some(Mode::Music) {
            self.voice.forget();
        }
        let mut both = [Vec::with_capacity(kind.size), Vec::with_capacity(kind.size)];
        self.voice.frame(&mut range, kind.khz, 1 + usize::from(kind.stereo), kind.size / 48, &mut both);
        for (i, out) in out.iter_mut().enumerate() {
            *out = [both[0][i], both[1][i]];
        }
        // Beim Wechsel zwischen Sprache und Musik liegen 5 ms Musik zum Überblenden dabei.
        let (mut extra, mut front) = (0, false);
        if kind.mode == Mode::Both {
            if range.used() + 37 <= range.bits() && range.flag(12) {
                front = range.flag(1);
                extra = range.even(256) as usize + 2;
                if extra > data.len() || 8 * (data.len() - extra) as i32 <= range.used() {
                    extra = 0;
                }
            }
        } else if range.used() + 17 <= range.bits() {
            front = range.flag(1);
            extra = data.len().saturating_sub((range.used() as usize).div_ceil(8));
            extra = if extra < 2 { 0 } else { extra };
        }
        let mut soft = [[0.0; 2]; 240];
        let fade = |own: &mut Self, soft: &mut [Pair; 240]| own.music.frame(&mut Range::new(&data[data.len() - extra..]), 240, 0, kind.last, kind.stereo, soft);
        if extra > 0 {
            range.shorten(extra);
            if front {
                fade(self, &mut soft);
            }
        }
        if kind.mode == Mode::Both {
            if last != Some(Mode::Both) && !self.ready {
                self.music.forget();
            }
            self.music.frame(&mut range, kind.size, 17, kind.last, kind.stereo, out);
        } else if last == Some(Mode::Both) && !(extra > 0 && front && self.ready) {
            // Die Höhen klingen aus.
            self.music.frame(&mut Range::new(&[255, 255]), 120, 0, kind.last, kind.stereo, out);
        }
        if extra > 0 {
            if !front {
                self.music.forget();
                fade(self, &mut soft);
            }
            let from = if front { 0 } else { kind.size - 240 };
            for i in 0..240 {
                let share = if i < 120 { 0.0 } else { self.window[i - 120] };
                let share = if front { share } else { 1.0 - share };
                for side in 0..2 {
                    let own = &mut out[from + i][side];
                    *own = share * *own + (1.0 - share) * soft[i][side];
                }
            }
        }
        self.ready = extra > 0 && !front;
        extra > 0 && front
    }
}
pub(crate) struct Opus {
    streams: Vec<Stream>,
    /// So viele Ströme haben zwei Kanäle.
    pairs: usize,
    /// Woher jeder Kanal kommt
    map: Vec<u8>,
    gain: f32,
}
impl Opus {
    /// `head` ist das Paket nach `OpusHead`.
    pub fn new(head: &[u8]) -> Option<Opus> {
        let channels = usize::from(*head.get(1)?);
        if *head.first()? > 15 || channels == 0 {
            return None;
        }
        let gain = i16::from_le_bytes([*head.get(8)?, *head.get(9)?]);
        let gain = math::power(10.0, f64::from(gain) / 5120.0) as f32;
        let (count, pairs, map) = match *head.get(10)? {
            0 if channels < 3 => (1, channels - 1, if channels == 1 { vec![0] } else { vec![0, 1] }),
            1 if channels < 9 => {
                let (count, pairs) = (usize::from(*head.get(11)?), usize::from(*head.get(12)?));
                (count, pairs, head.get(13..13 + channels)?.to_vec())
            }
            _ => return None,
        };
        if count == 0 || pairs > count || count > 8 || map.iter().any(|&from| from != 255 && usize::from(from) >= count + pairs) {
            return None;
        }
        Some(Opus { streams: (0..count).map(|_| Stream::new()).collect(), pairs, map, gain })
    }
}
impl Codec for Opus {
    fn packet(&mut self, data: &[u8], out: &mut Vec<Pair>) {
        let Some(first) = data.first().map(|&byte| kind(byte)) else { return };
        // Auch wenn etwas nicht stimmt, bleibt die Länge richtig.
        let count = match data[0] & 3 { 0 => 1, 3 => usize::from(data.get(1).unwrap_or(&1) & 63), _ => 2 } * first.size;
        if count > 5760 {
            return;
        }
        let mut all = vec![vec![[0.0f32; 2]; count]; self.streams.len()];
        let (mut at, last) = (0, self.streams.len() - 1);
        for (i, (stream, all)) in self.streams.iter_mut().zip(&mut all).enumerate() {
            let Some((kind, parts, long)) = data.get(at..).and_then(|data| frames(data, i < last)) else { break };
            if parts.len() * kind.size != count {
                break;
            }
            at += long;
            for (data, out) in parts.into_iter().zip(all.chunks_exact_mut(kind.size)) {
                stream.frame(data, kind, out);
            }
        }
        // Reihenfolge wie bei Vorbis: Die Mitte steht zwischen links und rechts, der Bass am Ende.
        let order: &[usize] = match self.map.len() { 3 => &[0, 2, 1], 5 => &[0, 2, 1, 3, 4], 6 => &[0, 2, 1, 5, 3, 4], 7 => &[0, 2, 1, 6, 5, 3, 4], 8 => &[0, 2, 1, 7, 5, 6, 3, 4], _ => &[0, 1, 2, 3] };
        out.extend((0..count).map(|i| {
            let mut values = [0.0; 8];
            for (value, &from) in values.iter_mut().zip(order).take(self.map.len()) {
                let from = usize::from(self.map[from]);
                *value = self.gain * if from == 255 {
                    0.0
                } else if from < 2 * self.pairs {
                    all[from / 2][i][from % 2]
                } else {
                    let [left, right] = all[from - self.pairs][i];
                    0.5 * (left + right)
                };
            }
            crate::mixed(&values[..self.map.len()])
        }));
    }
    fn forget(&mut self) {
        self.streams.iter_mut().for_each(|stream| *stream = Stream::new());
    }
}
