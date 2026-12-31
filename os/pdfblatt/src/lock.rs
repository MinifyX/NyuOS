// SPDX-License-Identifier: GPL-2.0-or-later
//! Viele Dateien sind verschlüsselt, aber mit einem leeren Kennwort: Ansehen darf sie jeder, nur ändern nicht. Die öffnen sich hier. Wo
//! wirklich eins nötig ist, geht nichts auf.
use crate::object::{Dict, Object};
use alloc::{rc::Rc, vec::Vec};
use krypto::{aes::{Aes, Block}, hash::{Hash, Sha256, Sha384, Sha512}, old::Md5};

const PAD: [u8; 32] = [0x28, 0xbf, 0x4e, 0x5e, 0x4e, 0x75, 0x8a, 0x41, 0x64, 0x00, 0x4e, 0x56, 0xff, 0xfa, 0x01, 0x08, 0x2e, 0x2e, 0x00, 0xb6, 0xd0, 0x68, 0x3e, 0x80, 0x2f, 0x0c, 0xa9, 0xfe, 0x64, 0x53, 0x69, 0x7a];

#[derive(Clone, Copy, PartialEq)]
enum How {
    Plain,
    Rc4,
    Aes,
}
pub struct Key {
    key: Vec<u8>,
    texts: How,
    streams: How,
    /// Der Schlüssel gilt für alles gleich.
    whole: bool,
}
fn rc4(key: &[u8], data: &mut [u8]) {
    let mut box_: [u8; 256] = core::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(box_[i]).wrapping_add(key[i % key.len()]);
        box_.swap(i, j.into());
    }
    let (mut i, mut j) = (0u8, 0u8);
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(box_[usize::from(i)]);
        box_.swap(i.into(), j.into());
        *byte ^= box_[usize::from(box_[usize::from(i)].wrapping_add(box_[usize::from(j)]))];
    }
}
/// Vorn steht der Anfangswert, hinten die Füllung.
fn cbc(key: &[u8], data: &[u8]) -> Vec<u8> {
    let Some((first, rest)) = data.split_first_chunk::<16>() else { return Vec::new() };
    let mut chain: Block = *first;
    let mut out = rest[..rest.len() / 16 * 16].to_vec();
    Aes::new(key).cbc_decrypt(&mut chain, &mut out);
    if let Some(&fill) = out.last().filter(|&&fill| (1..=16).contains(&fill)) {
        out.truncate(out.len() - usize::from(fill));
    }
    out
}
/// So rechnet Fassung 6 aus Kennwort und Salz einen Schlüssel. Das Kennwort ist leer.
fn slow(salt: &[u8]) -> [u8; 32] {
    let mut key: Vec<u8> = Sha256::of(&[salt]).to_vec();
    for turn in 0.. {
        let mut data: Vec<u8> = key.repeat(64);
        let mut chain: Block = [0; 16];
        chain.copy_from_slice(&key[16..32]);
        Aes::new(&key[..16]).cbc_encrypt(&mut chain, &mut data);
        let kind = data[..16].iter().map(|&byte| u32::from(byte)).sum::<u32>() % 3;
        key = match kind {
            0 => Sha256::of(&[&data]).to_vec(),
            1 => Sha384::of(&[&data]).as_ref().to_vec(),
            _ => Sha512::of(&[&data]).as_ref().to_vec(),
        };
        if turn >= 63 && u32::from(*data.last().unwrap_or(&0)) <= turn - 32 {
            break;
        }
    }
    let mut out = [0; 32];
    out.copy_from_slice(&key[..32]);
    out
}
impl Key {
    /// Das Verzeichnis `Encrypt`, darin stehen alle Werte selbst. `None`: Es braucht ein Kennwort oder ist unbekannt.
    pub fn open(lock: &Dict, id: &[u8]) -> Option<Key> {
        let whole = |name: &str| lock.get(name).and_then(Object::whole);
        let text = |name: &str| lock.get(name).and_then(Object::text);
        if lock.get("Filter").and_then(Object::name) != Some("Standard") {
            return None;
        }
        let (version, turn) = (whole("V").unwrap_or(0), whole("R")?);
        let (owner, user) = (text("O")?, text("U")?);
        let named = |name: &str| {
            let Some(name) = lock.get(name).and_then(Object::name).filter(|&name| name != "Identity") else { return How::Plain };
            let filter = lock.get("CF").and_then(Object::dict).and_then(|all| all.get(name)?.dict()?.get("CFM")?.name());
            match filter { Some("V2") => How::Rc4, Some("AESV2" | "AESV3") => How::Aes, _ => How::Plain }
        };
        let (texts, streams) = if version >= 4 { (named("StrF"), named("StmF")) } else { (How::Rc4, How::Rc4) };
        if version >= 5 {
            let (check, salt) = (user.get(..32)?, user.get(32..48)?);
            let hash = |salt: &[u8]| if turn >= 6 { slow(salt) } else { Sha256::of(&[salt]) };
            if hash(&salt[..8]) != check {
                return None;
            }
            let mut key = text("UE")?.get(..32)?.to_vec();
            Aes::new(&hash(&salt[8..])).cbc_decrypt(&mut [0; 16], &mut key);
            return Some(Key { key, texts, streams, whole: true });
        }
        let size = if version == 1 { 5 } else { (whole("Length").unwrap_or(if version == 4 { 128 } else { 40 }) / 8).clamp(5, 16) as usize };
        let open = lock.get("EncryptMetadata") == Some(&Object::Bool(false)) && turn >= 4;
        let rights = (whole("P")? as u32).to_le_bytes();
        let mut key = Md5::of(&[&PAD, owner.get(..32)?, &rights, id, if open { &[0xff; 4] } else { &[] }]);
        if turn >= 3 {
            for _ in 0..50 {
                key = Md5::of(&[&key[..size]]);
            }
        }
        let key = key[..size].to_vec();
        let fits = if turn >= 3 {
            let mut check = Md5::of(&[&PAD, id]);
            for i in 0..20u8 {
                rc4(&key.iter().map(|byte| byte ^ i).collect::<Vec<_>>(), &mut check);
            }
            user.get(..16)? == check
        } else {
            let mut check = PAD;
            rc4(&key, &mut check);
            user.get(..32)? == check
        };
        fits.then_some(Key { key, texts, streams, whole: false })
    }
    fn plain(&self, how: How, data: &[u8], number: u32, turn: u32) -> Vec<u8> {
        if how == How::Plain {
            return data.to_vec();
        }
        if self.whole {
            return cbc(&self.key, data);
        }
        let (number, turn) = (number.to_le_bytes(), turn.to_le_bytes());
        let key = Md5::of(&[&self.key, &number[..3], &turn[..2], if how == How::Aes { b"sAlT" } else { b"" }]);
        let key = &key[..(self.key.len() + 5).min(16)];
        if how == How::Aes {
            return cbc(key, data);
        }
        let mut data = data.to_vec();
        rc4(key, &mut data);
        data
    }
    pub fn stream(&self, data: &[u8], number: u32, turn: u32) -> Vec<u8> {
        self.plain(self.streams, data, number, turn)
    }
    /// Alle Texte in einem Stück
    pub fn object(&self, object: Object, number: u32, turn: u32) -> Object {
        match object {
            Object::Text(text) => Object::Text(self.plain(self.texts, &text, number, turn)),
            Object::List(all) => Object::List(Rc::new(all.iter().map(|one| self.object(one.clone(), number, turn)).collect())),
            Object::Dict(dict) => Object::Dict(Rc::new(dict.iter().map(|(name, value)| (name.clone(), self.object(value.clone(), number, turn))).collect())),
            other => other,
        }
    }
}
