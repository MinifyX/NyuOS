// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel für AES und ChaCha20, und die Funktionen für alle Arten von Schlüsseln
use crate::*;
use krypto::{aes::{Aes, Block}, chacha, gcm::{Gcm, Parts}, same};

const PADDING: u32 = 1;
const BAD_DATA: u32 = 0xc000_003e;
const BAD_TAG: u32 = 0xc000_a002;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Cbc,
    Ecb,
    Cfb,
    Gcm,
}
impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Cbc => "ChainingModeCBC",
            Mode::Ecb => "ChainingModeECB",
            Mode::Cfb => "ChainingModeCFB",
            Mode::Gcm => "ChainingModeGCM",
        }
    }
    pub fn named(name: &str) -> Result<Mode, u32> {
        match [Mode::Cbc, Mode::Ecb, Mode::Cfb, Mode::Gcm].into_iter().find(|mode| mode.name() == name) {
            Some(mode) => Ok(mode),
            None if matches!(name, "ChainingModeCCM" | "ChainingModeN/A") => Err(NOT_SUPPORTED),
            None => Err(INVALID),
        }
    }
}

enum Engine {
    Aes(Box<Aes>, Mode),
    Gcm(Box<Gcm>),
    ChaCha,
}
pub struct Key {
    secret: Secret,
    engine: Engine,
    /// So viele Bytes rechnet CFB auf einmal: 1 oder 16
    segment: usize,
}
impl Clone for Key {
    fn clone(&self) -> Self {
        let engine = self.mode().map_or(Engine::ChaCha, |mode| Engine::aes(&self.secret, mode));
        Key { secret: self.secret.clone(), engine, segment: self.segment }
    }
}
impl Engine {
    fn aes(secret: &[u8], mode: Mode) -> Self {
        if mode == Mode::Gcm { Engine::Gcm(Box::new(Gcm::new(secret))) } else { Engine::Aes(Box::new(Aes::new(secret)), mode) }
    }
}
impl Key {
    fn new(provider: &Provider, secret: &[u8]) -> Result<Self, u32> {
        let engine = match (provider.algorithm.way, secret.len()) {
            (Way::Aes, 16 | 24 | 32) => Engine::aes(secret, provider.mode),
            (Way::ChaCha, 32) => Engine::ChaCha,
            (Way::Aes | Way::ChaCha, _) => return Err(INVALID),
            _ => return Err(NOT_SUPPORTED),
        };
        Ok(Key { secret: Secret::new(secret), engine, segment: 1 })
    }
    fn mode(&self) -> Option<Mode> {
        match &self.engine {
            Engine::Aes(_, mode) => Some(*mode),
            Engine::Gcm(_) => Some(Mode::Gcm),
            Engine::ChaCha => None,
        }
    }
    pub fn property(&self, name: &str) -> Result<Vec<u8>, u32> {
        let mode = self.mode();
        match name {
            "KeyLength" | "KeyStrength" => number(8 * self.secret.len() as u32),
            "AlgorithmName" => Ok(wide(if mode.is_some() { "AES" } else { "CHACHA20_POLY1305" })),
            "ChainingMode" => Ok(wide(mode.map_or("ChainingModeN/A", Mode::name))),
            "BlockLength" => number(if mode.is_some() { 16 } else { 1 }),
            "MessageBlockLength" if mode.is_some() => number(if mode == Some(Mode::Cfb) { self.segment as u32 } else { 16 }),
            _ => Err(NOT_SUPPORTED),
        }
    }
    pub unsafe fn set(&mut self, name: &str, given: &[u8], value: *const u16) -> Result<(), u32> {
        match (name, self.mode()) {
            ("ChainingMode", Some(_)) => self.engine = Engine::aes(&self.secret, Mode::named(&text(value)?)?),
            ("MessageBlockLength", Some(Mode::Cfb)) => self.segment = match given {
                [size @ (1 | 16), 0, 0, 0] => usize::from(*size),
                _ => return Err(INVALID),
            },
            _ => return Err(NOT_SUPPORTED),
        }
        Ok(())
    }

    unsafe fn crypt(&self, job: &mut Job, seals: bool) -> Result<u32, u32> {
        match &self.engine {
            Engine::Aes(aes, mode) => self.blocks(aes, *mode, job, seals),
            _ => self.authentic(job, seals),
        }
    }
    unsafe fn blocks(&self, aes: &Aes, mode: Mode, job: &mut Job, seals: bool) -> Result<u32, u32> {
        let pads = job.flags & PADDING != 0;
        let unit = if mode == Mode::Cfb { self.segment } else { 16 };
        let length = job.input.len();
        let whole = if pads && seals { (length / 16 + 1) * 16 } else { length };
        job.needed.write(whole as u32);
        if whole % unit != 0 {
            return Err(BAD_LENGTH);
        }
        let mut chain: Block = [0; 16];
        match (mode, job.iv_length) {
            (_, 0) => {}
            (Mode::Ecb, _) => return Err(INVALID),
            (_, 16) if !job.iv.is_null() => chain = job.iv.cast::<Block>().read(),
            (_, 16) => return Err(INVALID),
            _ => return Err(BAD_LENGTH),
        }
        // Beim Entschlüsseln steht erst danach fest, wie viel es wird. Gefragt nach der Länge kommt darum die obere Grenze.
        if job.output.is_null() && whole > 0 {
            return Ok(OK);
        }
        if seals && (job.room as usize) < whole {
            return Err(TOO_SMALL);
        }
        let mut data = Secret::zeros(whole);
        data[..length].copy_from_slice(job.input);
        if pads && seals {
            data[length..].fill((whole - length) as u8);
        }
        match (mode, seals) {
            (Mode::Cbc, true) => aes.cbc_encrypt(&mut chain, &mut data),
            (Mode::Cbc, false) => aes.cbc_decrypt(&mut chain, &mut data),
            (Mode::Cfb, _) => {
                for part in data.chunks_mut(unit) {
                    let stream = aes.encrypt_one(chain);
                    chain.copy_within(unit.., 0);
                    let tail = &mut chain[16 - unit..];
                    if !seals {
                        tail.copy_from_slice(part);
                    }
                    part.iter_mut().zip(stream).for_each(|(byte, stream)| *byte ^= stream);
                    if seals {
                        tail.copy_from_slice(part);
                    }
                }
            }
            _ => for part in data.as_chunks_mut::<16>().0.chunks_mut(8) {
                let mut eight = [[0; 16]; 8];
                eight[..part.len()].copy_from_slice(part);
                if seals {
                    aes.encrypt(&mut eight);
                } else {
                    aes.decrypt(&mut eight);
                }
                part.copy_from_slice(&eight[..part.len()]);
                krypto::wipe(&mut eight);
            },
        }
        if pads && !seals && whole > 0 {
            let count = usize::from(data[whole - 1]);
            if !(1..=16).contains(&count) || count > whole || data[whole - count..].iter().any(|&byte| usize::from(byte) != count) {
                return Err(BAD_DATA);
            }
            data.truncate(whole - count);
        }
        let status = give(&data, job.output, job.room, job.needed);
        if status == OK && mode != Mode::Ecb && job.iv_length == 16 {
            job.iv.cast::<Block>().write(chain);
        }
        Ok(status)
    }
    /// GCM und ChaCha20 mit Poly1305: Dazu gehört eine Prüfsumme. Stimmt sie nicht, bekommt das Programm nichts zu sehen. Windows gibt den
    /// falschen Text trotzdem heraus.
    unsafe fn authentic(&self, job: &mut Job, seals: bool) -> Result<u32, u32> {
        const CHAINS: u32 = 1;
        const RUNNING: u32 = 2;
        let info = job.info.cast::<Authentic>();
        let length = job.input.len();
        job.needed.write(length as u32);
        if info.is_null() || !info.is_aligned() || (*info).size != size_of::<Authentic>() as u32 || (*info).version != 1 || job.flags & PADDING != 0 {
            return Err(INVALID);
        }
        let info = &mut *info;
        if job.output.is_null() && length > 0 {
            return Ok(OK);
        }
        if (job.room as usize) < length {
            return Err(TOO_SMALL);
        }
        let extra = bytes(info.extra, info.extra_length)?;
        let mut data = Secret::new(job.input);
        let nonce = bytes(info.nonce, info.nonce_length)?;
        let (chains, runs) = (info.flags & CHAINS != 0, info.flags & RUNNING != 0);
        let tag_length = info.tag_length as usize;
        let fits = |least| !info.tag.is_null() && (least..=16).contains(&tag_length);
        let tag = match &self.engine {
            Engine::Gcm(gcm) => {
                if !chains && !fits(12) {
                    return Err(INVALID);
                }
                let (mut parts, start) = if runs {
                    if job.iv.is_null() || job.iv_length != 16 || info.sum.is_null() || info.sum_length < 16 {
                        return Err(INVALID);
                    }
                    // Nach den Daten kommt nichts Offenes mehr, und nur das letzte Stück davon darf ungerade sein.
                    if !extra.is_empty() && (info.data_done > 0 || info.extra_done % 16 != 0) || info.data_done % 16 != 0 {
                        return Err(INVALID);
                    }
                    let sum = u128::from_be_bytes(info.sum.cast::<Block>().read());
                    (Parts { sum, extra: info.extra_done.into(), data: info.data_done }, job.iv.cast::<Block>().read())
                } else {
                    if nonce.is_empty() || chains && (job.iv.is_null() || job.iv_length != 16 || info.sum.is_null() || info.sum_length < 16) {
                        return Err(INVALID);
                    }
                    (Parts::default(), gcm.start(nonce))
                };
                if chains && length % 16 != 0 {
                    return Err(BAD_LENGTH);
                }
                gcm.extra(&mut parts, extra);
                let extra_done = u32::try_from(parts.extra).map_err(|_| INVALID)?;
                if !gcm.step(&start, &mut parts, &mut data, seals) {
                    return Err(INVALID);
                }
                if chains {
                    info.sum.cast::<Block>().write(parts.sum.to_be_bytes());
                    job.iv.cast::<Block>().write(start);
                    (info.extra_done, info.data_done) = (extra_done, parts.data);
                    info.flags |= RUNNING;
                    None
                } else {
                    if runs {
                        (info.extra_done, info.data_done) = (0, 0);
                    }
                    info.flags &= !RUNNING;
                    Some(gcm.end(&start, &parts))
                }
            }
            _ => {
                let key: &[u8; 32] = (*self.secret).try_into().map_err(|_| INVALID)?;
                let nonce = nonce.try_into().map_err(|_| INVALID)?;
                if chains || runs || !fits(16) {
                    return Err(INVALID);
                }
                if seals {
                    Some(chacha::seal(key, nonce, extra, &mut data))
                } else if chacha::open(key, nonce, extra, &mut data, &info.tag.cast::<Block>().read()) {
                    None
                } else {
                    return Err(BAD_TAG);
                }
            }
        };
        match tag {
            Some(tag) if seals => core::ptr::copy_nonoverlapping(tag.as_ptr(), info.tag, tag_length),
            Some(tag) if !same(&tag[..tag_length], core::slice::from_raw_parts(info.tag, tag_length)) => return Err(BAD_TAG),
            _ => {}
        }
        Ok(give(&data, job.output, job.room, job.needed))
    }
}

/// Was `BCryptEncrypt` und `BCryptDecrypt` bekommen haben
pub struct Job<'a> {
    pub input: &'a [u8],
    pub info: *mut u8,
    iv: *mut u8,
    iv_length: u32,
    pub output: *mut u8,
    pub room: u32,
    pub needed: *mut u32,
    pub flags: u32,
}
/// BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO
#[repr(C)]
struct Authentic {
    size: u32,
    version: u32,
    nonce: *const u8,
    nonce_length: u32,
    extra: *const u8,
    extra_length: u32,
    tag: *mut u8,
    tag_length: u32,
    /// Hier hebt das Programm zwischen zwei Stücken den Zwischenstand für uns auf.
    sum: *mut u8,
    sum_length: u32,
    extra_done: u32,
    data_done: u64,
    flags: u32,
}

unsafe fn crypt(key: u64, mut job: Job, seals: bool) -> Result<u32, u32> {
    if job.needed.is_null() {
        return Err(INVALID);
    }
    let pair = match &*get(key)?.kind.lock() {
        Kind::Key(key) => return key.crypt(&mut job, seals),
        Kind::Pair(pair) => pair.clone(),
        Kind::Password(_) => return Err(NOT_SUPPORTED),
        _ => return Err(INVALID_HANDLE),
    };
    pair.crypt(&job, seals)
}
#[bridge::export]
pub unsafe extern "system" fn BCryptEncrypt(key: u64, input: *const u8, length: u32, info: *mut u8, iv: *mut u8, iv_length: u32, output: *mut u8,
    room: u32, needed: *mut u32, flags: u32) -> u32 {
    code(bytes(input, length).and_then(|input| crypt(key, Job { input, info, iv, iv_length, output, room, needed, flags }, true)))
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDecrypt(key: u64, input: *const u8, length: u32, info: *mut u8, iv: *mut u8, iv_length: u32, output: *mut u8,
    room: u32, needed: *mut u32, flags: u32) -> u32 {
    code(bytes(input, length).and_then(|input| crypt(key, Job { input, info, iv, iv_length, output, room, needed, flags }, false)))
}

#[bridge::export]
pub unsafe extern "system" fn BCryptGenerateSymmetricKey(algorithm: u64, key: *mut u64, place: *mut u8, room: u32, secret: *const u8, length: u32,
    flags: u32) -> u32 {
    code((|| {
        let provider = provider(algorithm)?;
        let secret = bytes(secret, length)?;
        if key.is_null() || flags != 0 {
            return Err(INVALID);
        }
        let made = match provider.algorithm.way {
            Way::Passwords => Kind::Password(Secret::new(secret)),
            _ => Kind::Key(Key::new(&provider, secret)?),
        };
        sums::check_room(algorithm, place, room)?;
        Ok(hand_out(made, key))
    })())
}
/// Kopf von KeyDataBlob: Kennung, Fassung und Länge
const DATA_BLOB: [u32; 2] = [u32::from_le_bytes(*b"KDBM"), 1];
#[bridge::export]
pub unsafe extern "system" fn BCryptImportKey(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, place: *mut u8, room: u32, input: *const u8,
    length: u32, flags: u32) -> u32 {
    code((|| {
        let provider = provider(algorithm)?;
        let input = bytes(input, length)?;
        if key.is_null() || flags != 0 {
            return Err(INVALID);
        }
        if wrapped != 0 || text(kind)? != "KeyDataBlob" {
            return Err(NOT_SUPPORTED);
        }
        let (head, secret) = input.split_at_checked(12).ok_or(INVALID)?;
        let head: Vec<u32> = head.as_chunks().0.iter().map(|part| u32::from_le_bytes(*part)).collect();
        if head[..2] != DATA_BLOB || head[2] as usize != secret.len() {
            return Err(INVALID);
        }
        let made = Key::new(&provider, secret)?;
        sums::check_room(algorithm, place, room)?;
        Ok(hand_out(Kind::Key(made), key))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptExportKey(key: u64, wrapping: u64, kind: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32 {
    code((|| {
        let kind = text(kind)?;
        if needed.is_null() || flags != 0 {
            return Err(INVALID);
        }
        if wrapping != 0 {
            return Err(NOT_SUPPORTED);
        }
        let blob = match &*get(key)?.kind.lock() {
            Kind::Key(key) if kind == "KeyDataBlob" => {
                let mut out = Secret::default();
                [DATA_BLOB[0], DATA_BLOB[1], key.secret.len() as u32].iter().for_each(|part| out.extend(&part.to_le_bytes()));
                out.extend(&key.secret);
                out
            }
            Kind::Key(_) | Kind::Password(_) => return Err(NOT_SUPPORTED),
            Kind::Pair(pair) => pair.export(&kind)?,
            _ => return Err(INVALID_HANDLE),
        };
        Ok(give(&blob, target, room, needed))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDuplicateKey(key: u64, new: *mut u64, _place: *mut u8, _room: u32, flags: u32) -> u32 {
    code((|| {
        if new.is_null() || flags != 0 {
            return Err(INVALID);
        }
        let copy = match &*get(key)?.kind.lock() {
            Kind::Key(key) => Kind::Key(key.clone()),
            Kind::Password(password) => Kind::Password(password.clone()),
            Kind::Pair(_) => return Err(NOT_SUPPORTED),
            _ => return Err(INVALID_HANDLE),
        };
        Ok(hand_out(copy, new))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDestroyKey(key: u64) -> u32 {
    drop_if(key, |kind| matches!(kind, Kind::Key(_) | Kind::Pair(_) | Kind::Ordered(..) | Kind::Password(_)))
}
