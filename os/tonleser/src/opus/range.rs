// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-3-Clause
//! Der Bereichsdecoder aus RFC 6716: Von vorn kommen Symbole, die je nach Wahrscheinlichkeit nur Bruchteile eines Bits kosten, von hinten
//! rohe Bits. Nach dem Ende kommen Nullen.

pub struct Range<'a> {
    data: &'a [u8],
    front: usize,
    back: usize,
    window: u32,
    ready: u32,
    total: i32,
    pub wide: u32,
    value: u32,
    unit: u32,
    rest: u32,
}
impl<'a> Range<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let mut own = Range { data, front: 0, back: 0, window: 0, ready: 0, total: 9, wide: 128, value: 0, unit: 0, rest: 0 };
        own.rest = own.byte();
        own.value = 127 - (own.rest >> 1);
        own.refill();
        own
    }
    fn byte(&mut self) -> u32 {
        self.front += 1;
        self.data.get(self.front - 1).map_or(0, |&byte| byte.into())
    }
    fn refill(&mut self) {
        while self.wide <= 1 << 23 {
            self.total += 8;
            self.wide <<= 8;
            let last = core::mem::replace(&mut self.rest, 0);
            self.rest = self.byte();
            self.value = (self.value << 8).wrapping_add(255 & !((last << 8 | self.rest) >> 1)) & 0x7fff_ffff;
        }
    }
    /// So viele Bits sind da, und so viele sind weg.
    pub fn bits(&self) -> i32 {
        8 * self.data.len() as i32
    }
    pub fn used(&self) -> i32 {
        self.total - (32 - self.wide.leading_zeros() as i32)
    }
    /// In Achteln eines Bits
    pub fn used_fine(&self) -> i32 {
        const STEPS: [u32; 8] = [35733, 38967, 42495, 46340, 50535, 55109, 60097, 65535];
        let long = 32 - self.wide.leading_zeros();
        let top = self.wide >> (long - 16);
        let part = (top >> 12) - 8;
        8 * self.total - (8 * long + part + u32::from(top > STEPS[part as usize])) as i32
    }
    /// Der Rest gilt als gelesen.
    pub fn finish(&mut self) {
        self.total += self.bits() - self.used();
    }
    /// Die letzten Bytes gehören nicht dazu.
    pub fn shorten(&mut self, by: usize) {
        self.data = &self.data[..self.data.len() - by];
    }
    pub fn pick(&mut self, of: u32) -> u32 {
        self.unit = self.wide / of;
        of - of.min(self.value / self.unit + 1)
    }
    pub fn take(&mut self, from: u32, to: u32, of: u32) {
        let above = self.unit.wrapping_mul(of - to);
        self.value = self.value.wrapping_sub(above);
        self.wide = if from > 0 { self.unit.wrapping_mul(to - from) } else { self.wide.wrapping_sub(above) }.max(1);
        self.refill();
    }
    /// Ja oder nein, „ja“ hat die Wahrscheinlichkeit eins zu 2 hoch `power`.
    pub fn flag(&mut self, power: u32) -> bool {
        let part = self.wide >> power;
        let yes = self.value < part;
        if yes {
            self.wide = part;
        } else {
            self.value -= part;
            self.wide -= part;
        }
        self.refill();
        yes
    }
    /// Ein Symbol aus einer Tabelle, die fällt und mit null endet.
    pub fn symbol(&mut self, table: &[u8], power: u32) -> i32 {
        let unit = self.wide >> power;
        let (mut above, mut at) = (self.wide, 0);
        loop {
            let below = unit * u32::from(table[at]);
            if self.value >= below {
                self.value -= below;
                self.wide = above - below;
                self.refill();
                return at as i32;
            }
            above = below;
            at += 1;
        }
    }
    /// Eine Zahl unter `of`, alle gleich wahrscheinlich
    pub fn even(&mut self, of: u32) -> u32 {
        if of < 2 {
            return 0;
        }
        let less = (32 - (of - 1).leading_zeros()).saturating_sub(8);
        let top = ((of - 1) >> less) + 1;
        let found = self.pick(top);
        self.take(found, found + 1, top);
        (found << less | self.raw(less)).min(of - 1)
    }
    pub fn raw(&mut self, count: u32) -> u32 {
        while self.ready < count {
            self.back += 1;
            let byte = self.data.len().checked_sub(self.back).map_or(0, |at| self.data[at].into());
            self.window |= byte << self.ready;
            self.ready += 8;
        }
        let found = self.window & ((1 << count) - 1);
        self.window >>= count;
        self.ready -= count;
        self.total += count as i32;
        found
    }
    /// Eine Zahl um null herum. `zero` ist die Wahrscheinlichkeit der Null, `fall` sagt, wie schnell es danach seltener wird.
    pub fn around(&mut self, zero: u32, fall: i32) -> i32 {
        let found = self.pick(1 << 15);
        let (mut from, mut wide, mut value) = (0, zero, 0);
        if found >= wide {
            value = 1;
            from = wide;
            wide = (((32736 - wide) as i32 * (16384 - fall)) >> 15) as u32 + 1;
            while wide > 1 && found >= from + 2 * wide {
                wide *= 2;
                from += wide;
                wide = (((wide as i32 - 2) * fall) >> 15) as u32 + 1;
                value += 1;
            }
            if wide <= 1 {
                let more = (found - from) >> 1;
                value += more as i32;
                from += 2 * more;
            }
            if found < from + wide { value = -value } else { from += wide }
        }
        self.take(from, from + wide.min(32768 - from), 1 << 15);
        value
    }
}
