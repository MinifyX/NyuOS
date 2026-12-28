// SPDX-License-Identifier: GPL-2.0-or-later
//! Prüfsummen, auch mit Schlüssel (HMAC), und Schlüssel aus Kennwörtern
use crate::*;
use krypto::{hash::{Hash, Hmac, Sha256, Sha384, Sha512}, old::{Md5, Sha1}};

macro_rules! sums {
    ($($name:ident = $text:literal, $code:expr;)*) => {
        #[derive(Clone, Copy, PartialEq)]
        pub enum Kind {
            $($name,)*
        }
        #[derive(Clone)]
        pub enum Sum {
            $($name($name),)*
        }
        #[derive(Clone)]
        pub enum Keyed {
            $($name(Hmac<$name>),)*
        }
        impl Kind {
            pub fn named(name: &str) -> Option<Kind> {
                match name {
                    $($text => Some(Kind::$name),)*
                    _ => None,
                }
            }
            pub fn name(self) -> &'static str {
                match self { $(Kind::$name => $text,)* }
            }
            pub fn size(self) -> usize {
                match self { $(Kind::$name => <$name as Hash>::SIZE,)* }
            }
            pub fn block(self) -> usize {
                match self { $(Kind::$name => <$name as Hash>::BLOCK,)* }
            }
            /// Name des Verfahrens, wie er in Unterschriften mit RSA vor der Prüfsumme steht
            pub fn oid(self) -> &'static [u8] {
                match self { $(Kind::$name => $code,)* }
            }
            pub fn sum(self) -> Sum {
                match self { $(Kind::$name => Sum::$name($name::default()),)* }
            }
            pub fn keyed(self, key: &[u8]) -> Keyed {
                match self { $(Kind::$name => Keyed::$name(Hmac::new(key)),)* }
            }
        }
        impl Sum {
            pub fn add(&mut self, bytes: &[u8]) {
                match self { $(Sum::$name(sum) => Hash::add(sum, bytes),)* }
            }
            pub fn finish(self) -> Secret {
                match self { $(Sum::$name(sum) => Secret::new(Hash::finish(sum).as_ref()),)* }
            }
        }
        impl Keyed {
            pub fn add(&mut self, bytes: &[u8]) {
                match self { $(Keyed::$name(sum) => sum.add(bytes),)* }
            }
            pub fn finish(self) -> Secret {
                match self { $(Keyed::$name(sum) => Secret::new(sum.finish().as_ref()),)* }
            }
        }
    };
}
sums! {
    Md5 = "MD5", &[6, 8, 0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 2, 5];
    Sha1 = "SHA1", &[6, 5, 0x2b, 14, 3, 2, 26];
    Sha256 = "SHA256", &[6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1];
    Sha384 = "SHA384", &[6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 2];
    Sha512 = "SHA512", &[6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 3];
}
impl Kind {
    pub fn of(self, parts: &[&[u8]]) -> Secret {
        let mut sum = self.sum();
        parts.iter().for_each(|part| sum.add(part));
        sum.finish()
    }
    pub fn mac(self, key: &[u8], parts: &[&[u8]]) -> Secret {
        let mut sum = self.keyed(key);
        parts.iter().for_each(|part| sum.add(part));
        sum.finish()
    }
    /// PBKDF2 (RFC 8018)
    pub fn stretch(self, password: &[u8], salt: &[u8], rounds: u64, out: &mut [u8]) {
        let start = self.keyed(password);
        let with = |parts: &[&[u8]]| {
            let mut sum = start.clone();
            parts.iter().for_each(|part| sum.add(part));
            sum.finish()
        };
        for (at, part) in out.chunks_mut(self.size()).enumerate() {
            let mut last = with(&[salt, &(at as u32 + 1).to_be_bytes()]);
            let mut all = last.clone();
            for _ in 1..rounds {
                last = with(&[&last]);
                all.iter_mut().zip(&*last).for_each(|(all, one)| *all ^= one);
            }
            part.copy_from_slice(&all[..part.len()]);
        }
    }
}

#[derive(Clone)]
enum State {
    Plain(Sum),
    Keyed(Keyed),
}
#[derive(Clone)]
pub struct Running {
    kind: Kind,
    /// Für die, die man nach dem Ende gleich wieder benutzen darf
    fresh: Option<State>,
    /// `None`: schon fertig
    now: Option<State>,
}
impl Running {
    fn new(kind: Kind, flags: u32, key: &[u8]) -> Self {
        let state = if flags & HMAC != 0 { State::Keyed(kind.keyed(key)) } else { State::Plain(kind.sum()) };
        Running { kind, fresh: (flags & REUSABLE != 0).then(|| state.clone()), now: Some(state) }
    }
    pub fn property(&self, name: &str) -> Result<Vec<u8>, u32> {
        match name {
            "HashDigestLength" => number(self.kind.size() as u32),
            "AlgorithmName" => Ok(wide(self.kind.name())),
            _ => Err(NOT_SUPPORTED),
        }
    }
    fn add(&mut self, bytes: &[u8]) -> Result<(), u32> {
        match self.now.as_mut().ok_or(INVALID_HANDLE)? {
            State::Plain(sum) => sum.add(bytes),
            State::Keyed(sum) => sum.add(bytes),
        }
        Ok(())
    }
    fn finish(&mut self, length: usize) -> Result<Secret, u32> {
        if self.now.is_none() {
            return Err(INVALID_HANDLE);
        }
        if length != self.kind.size() {
            return Err(INVALID);
        }
        let state = core::mem::replace(&mut self.now, self.fresh.clone());
        Ok(match state.ok_or(INVALID_HANDLE)? {
            State::Plain(sum) => sum.finish(),
            State::Keyed(sum) => sum.finish(),
        })
    }
}
unsafe fn hash_of(handle: u64) -> Result<(Kind, u32), u32> {
    let provider = provider(handle)?;
    if let Way::Sum(kind) = provider.algorithm.way { Ok((kind, provider.flags)) } else { Err(NOT_SUPPORTED) }
}
/// Den Platz, den ein Programm mitbringt, braucht hier niemand. Zu klein darf er trotzdem nicht sein, sonst fiele der Fehler erst unter Windows auf.
pub unsafe fn check_room(handle: u64, place: *const u8, room: u32) -> Result<(), u32> {
    let wanted = provider(handle)?.property("ObjectLength")?;
    if !place.is_null() && u32::from_le_bytes([wanted[0], wanted[1], wanted[2], wanted[3]]) > room { Err(TOO_SMALL) } else { Ok(()) }
}

#[bridge::export]
pub unsafe extern "system" fn BCryptCreateHash(algorithm: u64, hash: *mut u64, place: *mut u8, room: u32, key: *const u8, key_length: u32, flags: u32) -> u32 {
    code((|| {
        let (kind, own) = hash_of(algorithm)?;
        if hash.is_null() || flags & !REUSABLE != 0 || !key.is_null() && own & HMAC == 0 {
            return Err(INVALID);
        }
        check_room(algorithm, place, room)?;
        Ok(hand_out(super::Kind::Hash(Running::new(kind, own | flags, bytes(key, key_length)?)), hash))
    })())
}
unsafe fn with<T>(handle: u64, work: impl FnOnce(&mut Running) -> Result<T, u32>) -> Result<T, u32> {
    match &mut *get(handle)?.kind.lock() {
        super::Kind::Hash(hash) => work(hash),
        _ => Err(INVALID_HANDLE),
    }
}
#[bridge::export]
pub unsafe extern "system" fn BCryptHashData(hash: u64, data: *const u8, length: u32, flags: u32) -> u32 {
    code((|| {
        let data = bytes(data, length)?;
        if flags != 0 {
            return Err(INVALID);
        }
        with(hash, |hash| hash.add(data)).map(|_| OK)
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptFinishHash(hash: u64, target: *mut u8, length: u32, flags: u32) -> u32 {
    code((|| {
        let found = with(hash, |hash| if target.is_null() || flags != 0 { Err(INVALID) } else { hash.finish(length as usize) })?;
        Ok(give(&found, target, length, core::ptr::null_mut()))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDuplicateHash(hash: u64, new: *mut u64, _place: *mut u8, _room: u32, flags: u32) -> u32 {
    code((|| {
        let copy = with(hash, |hash| if new.is_null() || flags != 0 { Err(INVALID) } else { Ok(hash.clone()) })?;
        Ok(hand_out(super::Kind::Hash(copy), new))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDestroyHash(hash: u64) -> u32 {
    match drop_if(hash, |kind| matches!(kind, super::Kind::Hash(_))) {
        OK => OK,
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn BCryptHash(algorithm: u64, key: *const u8, key_length: u32, data: *const u8, length: u32, target: *mut u8, room: u32) -> u32 {
    code((|| {
        let (kind, flags) = hash_of(algorithm)?;
        if target.is_null() || room as usize != kind.size() || !key.is_null() && flags & HMAC == 0 {
            return Err(INVALID);
        }
        let mut hash = Running::new(kind, flags, bytes(key, key_length)?);
        hash.add(bytes(data, length)?)?;
        Ok(give(&hash.finish(room as usize)?, target, room, core::ptr::null_mut()))
    })())
}

#[bridge::export]
pub unsafe extern "system" fn BCryptDeriveKeyPBKDF2(algorithm: u64, password: *const u8, password_length: u32, salt: *const u8, salt_length: u32,
    rounds: nt::Full, target: *mut u8, length: u32, flags: u32) -> u32 {
    code((|| {
        if rounds == 0 || length == 0 || target.is_null() || flags != 0 {
            return Err(INVALID);
        }
        let (kind, _) = hash_of(algorithm).ok().filter(|(_, own)| own & HMAC != 0).ok_or(INVALID_HANDLE)?;
        let mut out = Secret::zeros(length as usize);
        kind.stretch(bytes(password, password_length)?, bytes(salt, salt_length)?, rounds, &mut out);
        Ok(give(&out, target, length, core::ptr::null_mut()))
    })())
}

/// BCryptBuffer
#[repr(C)]
struct Buffer {
    length: u32,
    kind: u32,
    data: *const u8,
}
/// BCryptBufferDesc
#[repr(C)]
pub struct Buffers {
    version: u32,
    count: u32,
    list: *const Buffer,
}
impl Buffers {
    pub unsafe fn all<'a>(list: *const Buffers) -> Result<Vec<(u32, &'a [u8])>, u32> {
        let Some(list) = list.as_ref() else { return Ok(Vec::new()) };
        if list.version != 0 || list.count > 0 && list.list.is_null() {
            return Err(INVALID);
        }
        (0..list.count as usize).map(|at| {
            let one = &*list.list.add(at);
            Ok((one.kind, bytes(one.data, one.length)?))
        }).collect()
    }
    /// Der Name eines Prüfsummen-Verfahrens mit der 0 am Ende
    pub fn hash(bytes: &[u8]) -> Result<Kind, u32> {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect();
        let end = units.iter().position(|&unit| unit == 0).ok_or(INVALID)?;
        Kind::named(&String::from_utf16_lossy(&units[..end])).ok_or(NOT_SUPPORTED)
    }
}
#[bridge::export]
pub unsafe extern "system" fn BCryptKeyDerivation(key: u64, parameters: *const Buffers, target: *mut u8, length: u32, done: *mut u32, flags: u32) -> u32 {
    code((|| {
        const HASH_NAME: u32 = 0;
        const SALT: u32 = 15;
        const ROUNDS: u32 = 16;
        let password = match &*get(key)?.kind.lock() {
            super::Kind::Password(password) => password.clone(),
            _ => return Err(INVALID_HANDLE),
        };
        if target.is_null() || length == 0 || done.is_null() || flags != 0 {
            return Err(INVALID);
        }
        let (mut kind, mut salt, mut rounds) = (None, &[][..], 10_000);
        for (what, given) in Buffers::all(parameters)? {
            match what {
                HASH_NAME => kind = Some(Buffers::hash(given)?),
                SALT => salt = given,
                ROUNDS => rounds = u64::from_le_bytes(given.try_into().map_err(|_| INVALID)?),
                _ => return Err(INVALID),
            }
        }
        if rounds == 0 {
            return Err(INVALID);
        }
        let mut out = Secret::zeros(length as usize);
        kind.ok_or(INVALID)?.stretch(&password, salt, rounds, &mut out);
        Ok(give(&out, target, length, done))
    })())
}
