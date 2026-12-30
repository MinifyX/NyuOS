// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest FLAC nach RFC 9639. Die Datei kann von irgendwem kommen: Jede Länge wird geprüft, und bei Unsinn ist Schluss.
use alloc::{vec, vec::Vec};
use klang::wave::Slow;

struct Bits<'a> {
    bytes: &'a [u8],
    /// Nächstes Bit
    at: usize,
}
impl Bits<'_> {
    fn take(&mut self, count: u32) -> Option<u64> {
        if self.at + count as usize > self.bytes.len() * 8 {
            return None;
        }
        let mut value = 0;
        let mut left = count;
        while left > 0 {
            let (byte, inside) = (self.bytes[self.at / 8], (self.at % 8) as u32);
            let take = left.min(8 - inside);
            value = value << take | u64::from(byte >> (8 - inside - take)) & ((1 << take) - 1);
            self.at += take as usize;
            left -= take;
        }
        Some(value)
    }
    fn signed(&mut self, count: u32) -> Option<i64> {
        if count == 0 {
            return Some(0);
        }
        Some((self.take(count)? << (64 - count)) as i64 >> (64 - count))
    }
    /// So viele Nullen vor der nächsten Eins
    fn zeros(&mut self) -> Option<u64> {
        let mut count = 0;
        loop {
            let (byte, inside) = (*self.bytes.get(self.at / 8)? << (self.at % 8), 8 - self.at % 8);
            let own = byte.leading_zeros() as usize;
            if own < inside {
                self.at += own + 1;
                return Some(count + own as u64);
            }
            (self.at, count) = (self.at + inside, count + inside as u64);
        }
    }
    fn align(&mut self) {
        self.at = self.at.div_ceil(8) * 8;
    }
}
/// Was über den Rest eines Blocks bekannt ist, wird hier ergänzt.
fn residual(bits: &mut Bits, values: &mut [i64], order: usize) -> Option<()> {
    let wide = match bits.take(2)? { 0 => 4, 1 => 5, _ => return None };
    let parts = 1usize << bits.take(4)?;
    if values.len() % parts != 0 || values.len() / parts < order {
        return None;
    }
    let mut at = order;
    for part in 0..parts {
        let (end, rice) = ((part + 1) * (values.len() / parts), bits.take(wide)? as u32);
        if rice == (1 << wide) - 1 {
            let raw = bits.take(5)? as u32;
            while at < end {
                values[at] = bits.signed(raw)?;
                at += 1;
            }
            continue;
        }
        while at < end {
            let value = bits.zeros()?.checked_shl(rice)? | bits.take(rice)?;
            values[at] = (value >> 1) as i64 ^ -((value & 1) as i64);
            at += 1;
        }
    }
    Some(())
}
fn channel(bits: &mut Bits, count: usize, wide: u32) -> Option<Vec<i64>> {
    if bits.take(1)? != 0 {
        return None;
    }
    let kind = bits.take(6)? as usize;
    // Unten stehen manchmal lauter Nullen.
    let lost = if bits.take(1)? == 1 { bits.zeros()? as u32 + 1 } else { 0 };
    let wide = wide.checked_sub(lost).filter(|&wide| wide > 0)?;
    let mut values = vec![0i64; count];
    match kind {
        0 => values.fill(bits.signed(wide)?),
        1 => for value in &mut values {
            *value = bits.signed(wide)?;
        },
        8..=12 => {
            let order = kind - 8;
            for value in values.get_mut(..order)? {
                *value = bits.signed(wide)?;
            }
            residual(bits, &mut values, order)?;
            const FIXED: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];
            for at in order..count {
                let guess = FIXED[order].iter().enumerate().fold(0i64, |sum, (back, factor)| sum.wrapping_add(factor.wrapping_mul(values[at - 1 - back])));
                values[at] = values[at].wrapping_add(guess);
            }
        }
        32.. => {
            let order = kind - 31;
            for value in values.get_mut(..order)? {
                *value = bits.signed(wide)?;
            }
            let fine = bits.take(4)? as u32 + 1;
            let down = bits.signed(5)?;
            if fine == 16 || down < 0 {
                return None;
            }
            let mut factors = [0i64; 32];
            for factor in &mut factors[..order] {
                *factor = bits.signed(fine)?;
            }
            residual(bits, &mut values, order)?;
            for at in order..count {
                let guess = factors[..order].iter().enumerate().fold(0i64, |sum, (back, factor)| sum.wrapping_add(factor.wrapping_mul(values[at - 1 - back])));
                values[at] = values[at].wrapping_add(guess >> down);
            }
        }
        _ => return None,
    }
    values.iter_mut().for_each(|value| *value = value.wrapping_shl(lost));
    Some(values)
}
/// Höchstens `most` Paare bei 48000 in der Sekunde. Bricht die Datei ab, gilt, was bis dahin da ist.
pub fn read(bytes: &[u8], most: usize) -> Option<Vec<[i16; 2]>> {
    let mut rest = bytes.strip_prefix(b"fLaC")?;
    let mut known = None;
    loop {
        let (kind, long) = (*rest.first()?, u32::from_be_bytes([0, *rest.get(1)?, *rest.get(2)?, *rest.get(3)?]) as usize);
        let body = rest.get(4..4 + long)?;
        if kind & 0x7f == 0 {
            let mut bits = Bits { bytes: body.get(10..18)?, at: 0 };
            known = Some((bits.take(20)?, bits.take(3)? as usize + 1, bits.take(5)? as u32 + 1));
        }
        rest = &rest[4 + long..];
        if kind & 0x80 != 0 {
            break;
        }
    }
    let (rate, channels, wide) = known.filter(|own| (4_000..=384_000).contains(&own.0) && (4..=32).contains(&own.2))?;
    let mut slow = Slow::new(rate, most)?;
    let mut bits = Bits { bytes: rest, at: 0 };
    while !slow.is_full() && frame(&mut bits, channels, wide, &mut slow).is_some() {}
    slow.finish()
}
fn frame(bits: &mut Bits, channels: usize, usual: u32, slow: &mut Slow) -> Option<()> {
    // Erkennungszeichen mit 14 Bit, dann ein reserviertes und die Art der Blöcke
    if bits.take(14)? != 0x3ffe || bits.take(1)? != 0 {
        return None;
    }
    bits.take(1)?;
    let (size, rate, layout, wide) = (bits.take(4)?, bits.take(4)?, bits.take(4)? as usize, bits.take(3)?);
    bits.take(1)?;
    // Nummer des Blocks, geschrieben wie ein Zeichen in UTF-8
    let more = (bits.take(8)? as u8).leading_ones();
    for _ in 1..more.min(7) {
        bits.take(8)?;
    }
    let count = match size {
        1 => 192,
        2..=5 => 576 << (size - 2),
        6 => bits.take(8)? as usize + 1,
        7 => bits.take(16)? as usize + 1,
        8.. => 256 << (size - 8),
        _ => return None,
    };
    match rate {
        12 => _ = bits.take(8)?,
        13 | 14 => _ = bits.take(16)?,
        15 => return None,
        _ => {}
    }
    bits.take(8)?;
    let wide = match wide { 0 => usual, 1 => 8, 2 => 12, 4 => 16, 5 => 20, 6 => 24, 7 => 32, _ => return None };
    let own = if layout < 8 { layout + 1 } else { 2 };
    if own != channels || layout > 10 {
        return None;
    }
    let mut all = Vec::new();
    for at in 0..own {
        // Der Unterschied zwischen links und rechts braucht ein Bit mehr.
        let side = matches!((layout, at), (8, 1) | (9, 0) | (10, 1));
        all.push(channel(bits, count, wide + u32::from(side))?);
    }
    bits.align();
    bits.take(16)?;
    let last = own.min(2) - 1;
    for at in 0..count {
        let (one, two) = (all[0][at], all[last][at]);
        let pair = match layout {
            8 => [one, one.wrapping_sub(two)],
            9 => [one.wrapping_add(two), two],
            10 => {
                let sum = one.wrapping_shl(1) | two & 1;
                [sum.wrapping_add(two) >> 1, sum.wrapping_sub(two) >> 1]
            }
            _ => [one, two],
        };
        slow.add(pair.map(|value| (if wide > 16 { value >> (wide - 16) } else { value << (16 - wide) }).clamp(-32_768, 32_767) as i32));
    }
    Some(())
}
