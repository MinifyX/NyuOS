// SPDX-License-Identifier: GPL-2.0-or-later
//! Archives with a password. Everything secret is overwritten after use.
use super::*;
use krypto::{aes::{Aes, Block}, hash::{Hash, Hmac, Sha256}, old::Sha1, Secret};

/// The password as most formats want it, in UTF-16. It comes as UTF-8.
pub fn wide(password: &[u8]) -> Secret {
    let mut all = Secret::default();
    for letter in String::from_utf8_lossy(password).chars() {
        let mut units = [0; 2];
        letter.encode_utf16(&mut units).iter().for_each(|unit| all.extend(&unit.to_le_bytes()));
    }
    all
}
/// How a program may have written this password into a ZIP: nobody ever agreed on that. As UTF-8, as in Windows, and as in its console
pub fn spelled(password: &[u8]) -> Vec<Secret> {
    let mut all = alloc::vec![Secret::new(password)];
    if !password.is_ascii() {
        let old = |letter: char| zip::OLD.chars().position(|other| other == letter).map(|at| at as u8 + 0x80);
        let windows = |letter: char| u8::try_from(letter).ok().filter(|&byte| byte >= 0xa0);
        for spell in [&windows as &dyn Fn(char) -> Option<u8>, &old] {
            let (mut secret, mut fits) = (Secret::default(), true);
            for letter in String::from_utf8_lossy(password).chars() {
                match if letter.is_ascii() { Some(letter as u8) } else { spell(letter) } {
                    Some(byte) => secret.extend(&[byte]),
                    None => fits = false,
                }
            }
            if fits {
                all.push(secret);
            }
        }
    }
    all
}
/// AES in CBC over a whole stream. What does not fill a block at the end is broken.
pub struct Cbc<'a> {
    pub input: Input<'a>,
    pub aes: Aes,
    pub chain: Block,
}
impl Stream for Cbc<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        if self.input.is_empty()? {
            return Ok(());
        }
        if !self.input.fill(16)? {
            return Err(Fault::Broken);
        }
        let from = out.len();
        self.input.pass(self.input.here().len() as u64 / 16 * 16, out)?;
        self.aes.cbc_decrypt(&mut self.chain, &mut out[from..]);
        Ok(())
    }
}
/// The key of 7z: one long SHA-256 over salt, password and a counter, 2^`power` times
pub fn seven(password: &[u8], salt: &[u8], power: u8) -> Secret {
    let mut all = Secret::new(salt);
    all.extend(&wide(password));
    if power == 0x3f {
        let mut key = Secret::zeros(32);
        key.iter_mut().zip(all.iter()).for_each(|(to, from)| *to = *from);
        return key;
    }
    let (mut sum, size) = (Sha256::default(), all.len());
    all.extend(&[0; 8]);
    for round in 0..1u64 << power {
        all[size..].copy_from_slice(&round.to_le_bytes());
        sum.add(&all);
    }
    Secret::new(&sum.finish())
}
/// Key and start value of RAR 3 and 4: a long SHA-1 over password, salt and a counter
pub fn rar(password: &[u8], salt: &[u8; 8]) -> Secret {
    const ROUNDS: u32 = 1 << 18;
    let mut all = wide(password);
    all.extend(salt);
    let (mut sum, mut length, mut start) = (Sha1::default(), 0, [0; 16]);
    for round in 0..ROUNDS {
        sum.add(&all);
        // RAR calculated in place. Whole blocks behind the first one were overwritten by that, and it has to stay like this.
        for at in (64 - length % 64..all.len().saturating_sub(63)).step_by(64) {
            let mut words = [0u32; 80];
            words.iter_mut().zip(all[at..at + 64].as_chunks().0).for_each(|(word, bytes)| *word = u32::from_be_bytes(*bytes));
            for i in 16..80 {
                words[i] = (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
            }
            all[at..at + 64].as_chunks_mut().0.iter_mut().zip(&words[64..]).for_each(|(bytes, word)| *bytes = word.to_le_bytes());
            krypto::wipe(&mut words);
        }
        let [a, b, c, _] = round.to_le_bytes();
        sum.add(&[a, b, c]);
        length += all.len() + 3;
        if round % (ROUNDS / 16) == 0 {
            start[(round / (ROUNDS / 16)) as usize] = sum.clone().finish()[19];
        }
    }
    let mut key = Secret::new(&sum.finish()[..16]);
    key.as_chunks_mut::<4>().0.iter_mut().for_each(|word| word.reverse());
    key.extend(&start);
    key
}
/// What RAR 5 makes from a password
pub struct Keys5 {
    pub key: Secret,
    /// The sums are mixed with this, so that they do not give away what is in the files.
    sums: Secret,
    pub check: [u8; 8],
}
impl Keys5 {
    pub fn new(password: &[u8], salt: &[u8; 16], rounds: u32) -> Self {
        // One PBKDF2 with a few more rounds: on the way three values are taken.
        let start = Hmac::<Sha256>::new(password);
        let mut mac = start.clone();
        mac.add(salt);
        mac.add(&1u32.to_be_bytes());
        let mut now = mac.finish();
        let (mut all, mut found) = (now, [[0; 32]; 3]);
        for round in 1..=rounds + 32 {
            match round.checked_sub(rounds) {
                Some(0) => found[0] = all,
                Some(16) => found[1] = all,
                Some(32) => found[2] = all,
                _ => {}
            }
            let mut mac = start.clone();
            mac.add(&now);
            now = mac.finish();
            all.iter_mut().zip(now).for_each(|(all, now)| *all ^= now);
        }
        let mut check = [0; 8];
        found[2].iter().enumerate().for_each(|(at, byte)| check[at % 8] ^= byte);
        let keys = Keys5 { key: Secret::new(&found[0]), sums: Secret::new(&found[1]), check };
        krypto::wipe(&mut found);
        krypto::wipe(&mut all);
        krypto::wipe(&mut now);
        keys
    }
    pub fn mixed_hash(&self, hash: &[u8; 32]) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new(&self.sums);
        mac.add(hash);
        mac.finish()
    }
    pub fn mixed_sum(&self, sum: u32) -> u32 {
        let mut mac = Hmac::<Sha256>::new(&self.sums);
        mac.add(&sum.to_le_bytes());
        mac.finish().as_chunks().0.iter().fold(0, |all, four| all ^ u32::from_le_bytes(*four))
    }
}
/// The sum over the password check itself
pub fn short_sum(check: &[u8; 8]) -> [u8; 4] {
    let [a, b, c, d, ..] = Sha256::of(&[check]);
    [a, b, c, d]
}

const ORDER: [[u8; 16]; 10] = [[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3], [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8], [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13], [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11], [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10], [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5], [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0]];
const FIRST: [u32; 8] = [0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19];
/// BLAKE2s (RFC 7693) as a leaf or the root of a small tree
#[derive(Clone)]
struct Leaf {
    state: [u32; 8],
    held: Vec<u8>,
    all: u64,
}
impl Leaf {
    /// `place` and `depth` in the tree
    fn new(place: u32, depth: u32) -> Self {
        let mut state = FIRST;
        // 32 bytes come out, no key, eight leaves, two levels
        state[0] ^= 0x0208_0020;
        state[2] ^= place;
        state[3] ^= depth << 16 | 32 << 24;
        Leaf { state, held: Vec::new(), all: 0 }
    }
    /// `last`: nothing follows, and for a tree whether it is the last one on its level
    fn mix(&mut self, block: &[u8; 64], size: usize, last: Option<bool>) {
        self.all += size as u64;
        let mut words = [0u32; 16];
        words.iter_mut().zip(block.as_chunks().0).for_each(|(word, bytes)| *word = u32::from_le_bytes(*bytes));
        let mut v = [0; 16];
        v[..8].copy_from_slice(&self.state);
        v[8..].copy_from_slice(&FIRST);
        v[12] ^= self.all as u32;
        v[13] ^= (self.all >> 32) as u32;
        if let Some(edge) = last {
            v[14] = !v[14];
            v[15] ^= if edge { u32::MAX } else { 0 };
        }
        for order in &ORDER {
            for (i, [a, b, c, d]) in [[0, 4, 8, 12], [1, 5, 9, 13], [2, 6, 10, 14], [3, 7, 11, 15], [0, 5, 10, 15], [1, 6, 11, 12], [2, 7, 8, 13], [3, 4, 9, 14]].into_iter().enumerate() {
                for (word, turn, turn_more) in [(order[2 * i], 16, 12), (order[2 * i + 1], 8, 7)] {
                    v[a] = v[a].wrapping_add(v[b]).wrapping_add(words[usize::from(word)]);
                    v[d] = (v[d] ^ v[a]).rotate_right(turn);
                    v[c] = v[c].wrapping_add(v[d]);
                    v[b] = (v[b] ^ v[c]).rotate_right(turn_more);
                }
            }
        }
        for i in 0..8 {
            self.state[i] ^= v[i] ^ v[i + 8];
        }
    }
    fn add(&mut self, block: &[u8]) {
        // The very last block has to wait for the end.
        if let Ok(held) = <[u8; 64]>::try_from(&self.held[..]) {
            self.mix(&held, 64, None);
            self.held.clear();
        }
        self.held.extend_from_slice(block);
    }
    fn finish(mut self, edge: bool) -> [u8; 32] {
        let (mut block, size) = ([0; 64], self.held.len());
        block[..size].copy_from_slice(&self.held);
        self.mix(&block, size, Some(edge));
        let mut out = [0; 32];
        out.as_chunks_mut().0.iter_mut().zip(self.state).for_each(|(bytes, word)| *bytes = word.to_le_bytes());
        out
    }
}
/// BLAKE2sp: eight of them side by side, each gets every eighth block
pub struct Blake {
    leaves: [Leaf; 8],
    held: Vec<u8>,
    next: usize,
}
impl Blake {
    pub fn new() -> Self {
        Blake { leaves: core::array::from_fn(|at| Leaf::new(at as u32, 0)), held: Vec::new(), next: 0 }
    }
    pub fn add(&mut self, data: &[u8]) {
        self.held.extend_from_slice(data);
        let whole = self.held.len() / 64 * 64;
        for block in self.held[..whole].chunks(64) {
            self.leaves[self.next].add(block);
            self.next = (self.next + 1) % 8;
        }
        self.held.drain(..whole);
    }
    pub fn finish(mut self) -> [u8; 32] {
        if !self.held.is_empty() {
            self.leaves[self.next].add(&self.held);
        }
        let mut root = Leaf::new(0, 1);
        for (at, leaf) in self.leaves.into_iter().enumerate() {
            let sum = leaf.finish(at == 7);
            if at % 2 == 0 { root.add(&sum) } else { root.held.extend_from_slice(&sum) }
        }
        root.finish(true)
    }
}

/// PBKDF2 (RFC 8018)
pub fn stretched<H: Hash>(password: &[u8], salt: &[u8], rounds: u32, size: usize) -> Secret {
    let (start, mut key) = (Hmac::<H>::new(password), Secret::default());
    for number in 1u32.. {
        if key.len() >= size {
            break;
        }
        let mut mac = start.clone();
        mac.add(salt);
        mac.add(&number.to_be_bytes());
        let mut now = mac.finish();
        let mut all = now;
        for _ in 1..rounds {
            let mut mac = start.clone();
            mac.add(now.as_ref());
            now = mac.finish();
            all.as_mut().iter_mut().zip(now.as_ref()).for_each(|(all, now)| *all ^= now);
        }
        key.extend(all.as_ref());
        krypto::wipe(all.as_mut());
        krypto::wipe(now.as_mut());
    }
    key.truncate(size);
    key
}

/// The old encryption of ZIP. It is weak, but still the most common one.
pub struct Old<'a> {
    input: Input<'a>,
    keys: [u32; 3],
}
impl<'a> Old<'a> {
    /// `check` is the last byte of the head, if the password is right. In one of 256 cases a wrong one passes too.
    pub fn new(input: Input<'a>, password: &[u8], check: u8) -> Got<Self> {
        let mut old = Old { input, keys: [0x1234_5678, 0x2345_6789, 0x3456_7890] };
        password.iter().for_each(|&byte| old.turn(byte));
        let mut head: [u8; 12] = old.input.take()?;
        head.iter_mut().for_each(|byte| *byte = old.plain(*byte));
        if head[11] == check { Ok(old) } else { Err(Fault::Wrong) }
    }
    fn turn(&mut self, byte: u8) {
        // One step of CRC-32 without the turning around at both ends
        let step = |sum: u32, byte: u8| !zip::sum(!sum, &[byte]);
        self.keys[0] = step(self.keys[0], byte);
        self.keys[1] = self.keys[1].wrapping_add(self.keys[0] & 0xff).wrapping_mul(134_775_813).wrapping_add(1);
        self.keys[2] = step(self.keys[2], (self.keys[1] >> 24) as u8);
    }
    fn plain(&mut self, byte: u8) -> u8 {
        let value = self.keys[2] as u16 | 2;
        let plain = byte ^ (value.wrapping_mul(value ^ 1) >> 8) as u8;
        self.turn(plain);
        plain
    }
}
impl Stream for Old<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let from = out.len();
        self.input.pass(u64::MAX, out)?;
        for at in from..out.len() {
            out[at] = self.plain(out[at]);
        }
        Ok(())
    }
}
impl Drop for Old<'_> {
    fn drop(&mut self) {
        krypto::wipe(&mut self.keys);
    }
}

/// Fills bytes with chance, for salts and starts.
pub type Mixer<'a> = &'a mut dyn FnMut(&mut [u8]);
/// The same for writing, always with 256 bits. `new` also returns what stands in front of the data, `finish` what stands behind.
pub struct Seal {
    aes: Aes,
    mac: Hmac<Sha1>,
    counter: u128,
    /// The rest of the last block of the key stream
    left: Vec<u8>,
}
impl Seal {
    pub fn new(password: &[u8], random: Mixer) -> (Self, Vec<u8>) {
        let mut head = alloc::vec![0; 16];
        random(&mut head);
        let keys = stretched::<Sha1>(password, &head, 1000, 66);
        head.extend_from_slice(&keys[64..]);
        (Seal { aes: Aes::new(&keys[..32]), mac: Hmac::new(&keys[32..64]), counter: 1, left: Vec::new() }, head)
    }
    pub fn pass(&mut self, data: &mut [u8]) {
        let mut at = 0;
        while at < data.len() {
            if self.left.is_empty() {
                let mut blocks: [Block; 8] = core::array::from_fn(|i| (self.counter + i as u128).to_le_bytes());
                self.counter += 8;
                self.aes.encrypt(&mut blocks);
                self.left.extend_from_slice(blocks.as_flattened());
            }
            let count = self.left.len().min(data.len() - at);
            data[at..at + count].iter_mut().zip(self.left.drain(..count)).for_each(|(byte, key)| *byte ^= key);
            at += count;
        }
        self.mac.add(data);
    }
    pub fn finish(self) -> [u8; 10] {
        *self.mac.finish().first_chunk().unwrap_or(&[0; 10])
    }
}
/// ZIP with AES, after the description of WinZip: counter mode, and at the end a sum over what is encrypted
pub struct WinZip<'a> {
    input: Input<'a>,
    aes: Aes,
    mac: Option<Hmac<Sha1>>,
    counter: u128,
    left: u64,
}
impl<'a> WinZip<'a> {
    /// `strength` 1 to 3 is 128, 192 and 256 bits, `size` is everything together.
    pub fn new(mut input: Input<'a>, password: &[u8], strength: u8, size: u64) -> Got<Self> {
        if !(1..=3).contains(&strength) {
            return Err(Fault::Cipher);
        }
        let width = 8 + 8 * usize::from(strength);
        let salt = input.take_all(width / 2)?;
        let keys = stretched::<Sha1>(password, &salt, 1000, 2 * width + 2);
        // Two bytes say right away that a password is wrong, nearly always.
        if input.take::<2>()? != keys[2 * width..] {
            return Err(Fault::Wrong);
        }
        let left = size.checked_sub(width as u64 / 2 + 12).ok_or(Fault::Broken)?;
        Ok(WinZip { input, aes: Aes::new(&keys[..width]), mac: Some(Hmac::new(&keys[width..2 * width])), counter: 1, left })
    }
}
impl Stream for WinZip<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let Some(mac) = &mut self.mac else { return Ok(()) };
        if self.left == 0 {
            let sum = self.input.take::<10>()?;
            let fits = self.mac.take().is_some_and(|mac| krypto::same(&mac.finish()[..10], &sum));
            return if fits { Ok(()) } else { Err(Fault::Broken) };
        }
        // Whole blocks, only the last one can be shorter.
        if !self.input.fill(self.left.min(16) as usize)? {
            return Err(Fault::Broken);
        }
        let here = self.input.here().len() as u64;
        let (size, from) = (if here >= self.left { self.left } else { here / 16 * 16 }, out.len());
        self.input.pass(size, out)?;
        self.left -= size;
        mac.add(&out[from..]);
        for part in out[from..].chunks_mut(128) {
            let mut blocks = [[0; 16]; 8];
            for block in &mut blocks {
                *block = self.counter.to_le_bytes();
                self.counter += 1;
            }
            self.aes.encrypt(&mut blocks);
            part.iter_mut().zip(blocks.as_flattened()).for_each(|(byte, key)| *byte ^= key);
        }
        Ok(())
    }
}
