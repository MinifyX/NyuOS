// SPDX-License-Identifier: GPL-2.0-or-later
//! `bcrypt`: Verschlüsselung für Programme, die sie vom System holen. Prüfsummen, AES und ChaCha20, RSA, die Kurven P-256, P-384 und 25519,
//! Schlüssel aus Kennwörtern und Zufall. Gerechnet wird in `krypto`, Verhalten nach der Doku von Microsoft, gemessen an echtem Windows.
//!
//! Was gebrochen ist oder kaum jemand braucht, gibt es nicht: MD2, MD4, DES, RC2, RC4, DSA, dazu SHA-3, P-521 und die neuen Verfahren
//! gegen Quantenrechner. Ein Programm erfährt das schon beim Öffnen, wie auf einem Windows, das ein Verfahren nicht kennt.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod cipher;
mod curves;
mod pairs;
mod sums;

use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};
use client::{ntdll::*, Mutex};
use krypto::Secret;

const OK: u32 = 0;
const INVALID_HANDLE: u32 = 0xc000_0008;
const INVALID: u32 = 0xc000_000d;
const TOO_SMALL: u32 = 0xc000_0023;
const NOT_SUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_0017;
const BAD_LENGTH: u32 = 0xc000_0206;
const NOT_FOUND: u32 = 0xc000_0225;
const BAD_SIGNATURE: u32 = 0xc000_a000;

const HMAC: u32 = 8;
const REUSABLE: u32 = 0x20;

/// Klassen von Verfahren, wie `BCryptEnumAlgorithms` sie nennt
const CIPHER: u32 = 1;
const HASH: u32 = 2;
const ENCRYPTION: u32 = 3;
const AGREEMENT: u32 = 4;
const SIGNATURE: u32 = 5;
const RANDOM: u32 = 6;
const DERIVATION: u32 = 7;

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Sum(sums::Kind),
    Aes,
    ChaCha,
    Rsa,
    Curve(Option<curves::Curve>),
    Random,
    Passwords,
}
struct Algorithm {
    name: &'static str,
    class: u32,
    way: Way,
}
const fn algorithm(name: &'static str, class: u32, way: Way) -> Algorithm {
    Algorithm { name, class, way }
}
static ALGORITHMS: [Algorithm; 18] = [
    algorithm("AES", CIPHER, Way::Aes),
    algorithm("CHACHA20_POLY1305", CIPHER, Way::ChaCha),
    algorithm("SHA256", HASH, Way::Sum(sums::Kind::Sha256)),
    algorithm("SHA384", HASH, Way::Sum(sums::Kind::Sha384)),
    algorithm("SHA512", HASH, Way::Sum(sums::Kind::Sha512)),
    algorithm("SHA1", HASH, Way::Sum(sums::Kind::Sha1)),
    algorithm("MD5", HASH, Way::Sum(sums::Kind::Md5)),
    algorithm("RSA", ENCRYPTION, Way::Rsa),
    algorithm("ECDH_P256", AGREEMENT, Way::Curve(Some(curves::Curve::P256))),
    algorithm("ECDH_P384", AGREEMENT, Way::Curve(Some(curves::Curve::P384))),
    algorithm("ECDH", AGREEMENT, Way::Curve(None)),
    algorithm("RSA_SIGN", SIGNATURE, Way::Rsa),
    algorithm("ECDSA_P256", SIGNATURE, Way::Curve(Some(curves::Curve::P256))),
    algorithm("ECDSA_P384", SIGNATURE, Way::Curve(Some(curves::Curve::P384))),
    algorithm("ECDSA", SIGNATURE, Way::Curve(None)),
    algorithm("RNG", RANDOM, Way::Random),
    algorithm("FIPS186DSARNG", RANDOM, Way::Random),
    algorithm("PBKDF2", DERIVATION, Way::Passwords),
];

#[derive(Clone, Copy)]
struct Provider {
    algorithm: &'static Algorithm,
    flags: u32,
    mode: cipher::Mode,
    /// Bei `ECDH` und `ECDSA` sucht sich das Programm die Kurve selbst aus.
    curve: Option<curves::Curve>,
}
impl Provider {
    fn new(algorithm: &'static Algorithm, flags: u32) -> Self {
        let curve = if let Way::Curve(curve) = algorithm.way { curve } else { None };
        Provider { algorithm, flags, mode: cipher::Mode::Cbc, curve }
    }
    fn property(&self, name: &str) -> Result<Vec<u8>, u32> {
        let class = self.algorithm.class;
        let lengths = |all: [u32; 3]| Ok(all.iter().flat_map(|one| one.to_le_bytes()).collect());
        match (name, self.algorithm.way) {
            ("AlgorithmName", _) => Ok(wide(self.algorithm.name)),
            ("PrimitiveType", _) => number(class),
            // So viel Platz verlangt Windows. Hier liegt alles im Heap, aber ein Programm darf damit rechnen, dass die Zahl nicht 0 ist.
            ("ObjectLength", Way::Sum(kind)) => number(match (kind.block(), self.flags & HMAC != 0) {
                (64, false) => 0x146,
                (64, true) | (_, false) => 0x1a6,
                _ => 0x246,
            }),
            ("ObjectLength", Way::Aes) => number(if self.mode == cipher::Mode::Gcm { 0xcbe } else { 0x28e }),
            ("ObjectLength", Way::ChaCha) => number(0xa6),
            ("ObjectLength", Way::Passwords) => number(0x2be),
            ("HashDigestLength", Way::Sum(kind)) => number(kind.size() as u32),
            ("HashBlockLength", Way::Sum(kind)) => number(kind.block() as u32),
            ("IsKeyedHash", Way::Sum(_)) => number((self.flags & HMAC != 0).into()),
            ("IsReusableHash", Way::Sum(_)) => number((self.flags & REUSABLE != 0).into()),
            ("BlockLength", Way::Aes) => number(16),
            ("BlockLength", Way::ChaCha) => number(1),
            ("KeyLengths", Way::Aes) => lengths([128, 256, 64]),
            ("KeyLengths", Way::ChaCha) => lengths([256, 256, 0]),
            ("KeyLengths", Way::Rsa) => lengths([512, 16384, 8]),
            ("KeyLengths", Way::Passwords) => lengths([0, 16384, 8]),
            ("KeyLengths", Way::Curve(_)) => match self.curve {
                Some(curve) => lengths([curve.bits(), curve.bits(), 0]),
                // Was dazwischen liegt, geht nicht, das sagt dann der Schlüssel.
                None => lengths([255, 384, 1]),
            },
            ("ChainingMode", Way::Aes) => Ok(wide(self.mode.name())),
            ("ChainingMode", Way::ChaCha) => Ok(wide("ChainingModeN/A")),
            ("AuthTagLength", Way::Aes) if self.mode == cipher::Mode::Gcm => lengths([12, 16, 1]),
            ("AuthTagLength", Way::ChaCha) => lengths([16, 16, 0]),
            ("PaddingSchemes", Way::Rsa) => number(if class == ENCRYPTION { 0x1e } else { 0x14 }),
            ("ECCCurveName", Way::Curve(_)) => self.curve.map(|curve| wide(curve.name())).ok_or(INVALID),
            _ => Err(NOT_SUPPORTED),
        }
    }
}

enum Kind {
    Provider(Provider),
    Hash(sums::Running),
    Key(cipher::Key),
    /// Öffentlich, oder mit dem geheimen Teil dazu
    Pair(Arc<pairs::Pair>),
    /// Schon bestellt, aber noch nicht erzeugt
    Ordered(Provider, u32),
    Password(Secret),
    Agreed(Secret),
}
struct Thing {
    mark: u32,
    kind: Mutex<Kind>,
}
const MARK: u32 = u32::from_le_bytes(*b"nyBC");

fn hand_out(kind: Kind, handle: *mut u64) -> u32 {
    unsafe { handle.write(Box::into_raw(Box::new(Thing { mark: MARK, kind: Mutex::new(kind) })) as usize as u64) };
    OK
}
unsafe fn get<'a>(handle: u64) -> Result<&'a Thing, u32> {
    let place = handle as usize as *const Thing;
    if handle < 0x1_0000 || !place.is_aligned() || (*place).mark != MARK {
        return Err(INVALID_HANDLE);
    }
    Ok(&*place)
}
/// Räumt auf, wenn es wirklich so etwas ist. Danach ist das Handle ungültig, und Geheimnisse sind überschrieben.
unsafe fn drop_if(handle: u64, wanted: fn(&Kind) -> bool) -> u32 {
    match get(handle) {
        Ok(thing) if wanted(&thing.kind.lock()) => {
            let place = handle as usize as *mut Thing;
            (&raw mut (*place).mark).write_volatile(0);
            drop(Box::from_raw(place));
            OK
        }
        _ => INVALID_HANDLE,
    }
}
/// Auch die festen Handles, für die niemand etwas öffnen muss
unsafe fn provider(handle: u64) -> Result<Provider, u32> {
    use cipher::Mode;
    let fixed = |name: &str, flags, mode| {
        let algorithm = ALGORITHMS.iter().find(|one| one.name == name).ok_or(INVALID_HANDLE)?;
        Ok(Provider { mode, ..Provider::new(algorithm, flags) })
    };
    match handle {
        0x21 => fixed("MD5", 0, Mode::Cbc),
        0x31 => fixed("SHA1", 0, Mode::Cbc),
        0x41 => fixed("SHA256", 0, Mode::Cbc),
        0x51 => fixed("SHA384", 0, Mode::Cbc),
        0x61 => fixed("SHA512", 0, Mode::Cbc),
        0x81 => fixed("RNG", 0, Mode::Cbc),
        0x91 => fixed("MD5", HMAC, Mode::Cbc),
        0xa1 => fixed("SHA1", HMAC, Mode::Cbc),
        0xb1 => fixed("SHA256", HMAC, Mode::Cbc),
        0xc1 => fixed("SHA384", HMAC, Mode::Cbc),
        0xd1 => fixed("SHA512", HMAC, Mode::Cbc),
        0xe1 => fixed("RSA", 0, Mode::Cbc),
        0xf1 => fixed("ECDSA", 0, Mode::Cbc),
        0x1a1 => fixed("AES", 0, Mode::Cbc),
        0x1b1 => fixed("AES", 0, Mode::Ecb),
        0x1c1 => fixed("AES", 0, Mode::Cfb),
        0x1e1 => fixed("AES", 0, Mode::Gcm),
        0x291 => fixed("ECDH", 0, Mode::Cbc),
        0x2a1 => fixed("ECDH_P256", 0, Mode::Cbc),
        0x2b1 => fixed("ECDH_P384", 0, Mode::Cbc),
        0x2e1 => fixed("ECDSA_P256", 0, Mode::Cbc),
        0x2f1 => fixed("ECDSA_P384", 0, Mode::Cbc),
        0x311 => fixed("RSA_SIGN", 0, Mode::Cbc),
        0x331 => fixed("PBKDF2", 0, Mode::Cbc),
        0x3a1 => fixed("CHACHA20_POLY1305", 0, Mode::Cbc),
        _ => match &*get(handle)?.kind.lock() {
            Kind::Provider(provider) => Ok(*provider),
            _ => Err(INVALID_HANDLE),
        },
    }
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn number(value: u32) -> Result<Vec<u8>, u32> {
    Ok(value.to_le_bytes().to_vec())
}
unsafe fn text(name: *const u16) -> Result<String, u32> {
    if name.is_null() {
        return Err(INVALID);
    }
    // Länger ist hier kein Name.
    let length = (0..64).find(|&at| name.add(at).read_unaligned() == 0).ok_or(NOT_FOUND)?;
    Ok(char::decode_utf16((0..length).map(|at| name.add(at).read_unaligned())).map(|letter| letter.unwrap_or('?')).collect())
}
/// Bytes vom Programm. Ohne Länge darf der Zeiger alles sein.
unsafe fn bytes<'a>(start: *const u8, length: u32) -> Result<&'a [u8], u32> {
    match (length, start.is_null()) {
        (0, _) => Ok(&[]),
        (_, true) => Err(INVALID),
        _ => Ok(core::slice::from_raw_parts(start, length as usize)),
    }
}
/// Schreibt eine Antwort. Ohne Puffer kommt nur die Länge.
unsafe fn give(answer: &[u8], target: *mut u8, room: u32, needed: *mut u32) -> u32 {
    if !needed.is_null() {
        needed.write(answer.len() as u32);
    }
    if target.is_null() {
        return OK;
    }
    if (room as usize) < answer.len() {
        return TOO_SMALL;
    }
    core::ptr::copy_nonoverlapping(answer.as_ptr(), target, answer.len());
    OK
}
fn code(result: Result<u32, u32>) -> u32 {
    result.unwrap_or_else(|error| error)
}
fn random(out: &mut [u8]) {
    for part in out.chunks_mut(256) {
        let status = unsafe { NtQuerySystemInformation(nt::SYSTEM_RANDOM, part.as_mut_ptr(), part.len() as u32, core::ptr::null_mut()) };
        assert!(status == nt::Status::SUCCESS, "Zufallszahlen: {status:?}");
    }
}

#[bridge::export]
pub unsafe extern "system" fn BCryptOpenAlgorithmProvider(handle: *mut u64, name: *const u16, maker: *const u16, flags: u32) -> u32 {
    code((|| {
        const DISPATCH: u32 = 1;
        let name = text(name)?;
        if handle.is_null() || flags & !(HMAC | REUSABLE | DISPATCH) != 0 {
            return Err(INVALID);
        }
        if !maker.is_null() && text(maker)? != "Microsoft Primitive Provider" {
            return Err(NOT_FOUND);
        }
        let Some(algorithm) = ALGORITHMS.iter().find(|one| one.name.eq_ignore_ascii_case(&name)) else { return Err(NOT_FOUND) };
        if algorithm.name != name {
            return Err(NOT_SUPPORTED);
        }
        if flags & HMAC != 0 && algorithm.class > HASH || flags & REUSABLE != 0 && algorithm.class != HASH {
            return Err(INVALID);
        }
        Ok(hand_out(Kind::Provider(Provider::new(algorithm, flags)), handle))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptCloseAlgorithmProvider(handle: u64, _flags: u32) -> u32 {
    if handle < 0x1_0000 {
        return if provider(handle).is_ok() { OK } else { INVALID_HANDLE };
    }
    drop_if(handle, |kind| matches!(kind, Kind::Provider(_)))
}
#[bridge::export]
pub unsafe extern "system" fn BCryptGetProperty(handle: u64, name: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32 {
    code((|| {
        let name = text(name)?;
        if flags != 0 || needed.is_null() {
            return Err(INVALID);
        }
        let found = if handle < 0x1_0000 {
            provider(handle)?.property(&name)?
        } else {
            match &*get(handle)?.kind.lock() {
                Kind::Provider(provider) => provider.property(&name)?,
                Kind::Hash(hash) => hash.property(&name)?,
                Kind::Key(key) => key.property(&name)?,
                Kind::Pair(pair) => pair.property(&name)?,
                Kind::Ordered(provider, bits) => match name.as_str() {
                    "KeyLength" => number(*bits)?,
                    "AlgorithmName" => wide(provider.algorithm.name),
                    _ => return Err(NOT_SUPPORTED),
                },
                Kind::Password(password) => match name.as_str() {
                    "KeyLength" => number(8 * password.len() as u32)?,
                    "AlgorithmName" => wide("PBKDF2"),
                    _ => return Err(NOT_SUPPORTED),
                },
                Kind::Agreed(_) => return Err(NOT_SUPPORTED),
            }
        };
        Ok(give(&found, target, room, needed))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptSetProperty(handle: u64, name: *const u16, value: *const u8, length: u32, flags: u32) -> u32 {
    code((|| {
        let name = text(name)?;
        let given = bytes(value, length)?;
        if flags != 0 || value.is_null() {
            return Err(INVALID);
        }
        // Die festen Handles gehören allen.
        if handle < 0x1_0000 {
            return Err(if provider(handle).is_ok() { NOT_SUPPORTED } else { INVALID_HANDLE });
        }
        match &mut *get(handle)?.kind.lock() {
            Kind::Provider(provider) => match (name.as_str(), provider.algorithm.way) {
                ("ChainingMode", Way::Aes) => provider.mode = cipher::Mode::named(&text(value.cast())?)?,
                ("ECCCurveName", Way::Curve(None)) if provider.curve.is_none() => {
                    provider.curve = Some(curves::Curve::named(&text(value.cast())?, provider.algorithm.class).ok_or(NOT_SUPPORTED)?);
                }
                _ => return Err(NOT_SUPPORTED),
            },
            Kind::Key(key) => key.set(&name, given, value.cast())?,
            _ => return Err(NOT_SUPPORTED),
        }
        Ok(OK)
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptGenRandom(handle: u64, target: *mut u8, length: u32, flags: u32) -> u32 {
    code((|| {
        const FROM_SYSTEM: u32 = 2;
        const WITH_GIVEN: u32 = 1;
        if flags & !(FROM_SYSTEM | WITH_GIVEN) != 0 {
            return Err(INVALID);
        }
        match (handle, flags & FROM_SYSTEM != 0) {
            (0, true) => {}
            (0, false) => return Err(INVALID_HANDLE),
            (_, true) => return Err(INVALID),
            _ if provider(handle)?.algorithm.way == Way::Random => {}
            _ => return Err(INVALID_HANDLE),
        }
        if target.is_null() {
            return Err(INVALID);
        }
        random(core::slice::from_raw_parts_mut(target, length as usize));
        Ok(OK)
    })())
}

/// BCRYPT_ALGORITHM_IDENTIFIER
#[repr(C)]
struct Listed {
    name: *const u16,
    class: u32,
    flags: u32,
}
#[bridge::export]
pub unsafe extern "system" fn BCryptEnumAlgorithms(classes: u32, count: *mut u32, list: *mut *mut u8, flags: u32) -> u32 {
    if count.is_null() || list.is_null() || flags != 0 {
        return INVALID;
    }
    let all: Vec<_> = ALGORITHMS.iter().filter(|one| classes == 0 || classes >> (one.class - 1) & 1 != 0).collect();
    let names: usize = all.iter().map(|one| 2 * one.name.len() + 2).sum();
    let block = RtlAllocateHeap(client::heap(), 0, all.len() * size_of::<Listed>() + names);
    if block.is_null() {
        return NO_MEMORY;
    }
    let mut place = block.add(all.len() * size_of::<Listed>()).cast::<u16>();
    for (at, one) in all.iter().enumerate() {
        block.cast::<Listed>().add(at).write(Listed { name: place, class: one.class, flags: 0 });
        for unit in one.name.encode_utf16().chain([0]) {
            place.write(unit);
            place = place.add(1);
        }
    }
    count.write(all.len() as u32);
    list.write(block);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn BCryptFreeBuffer(block: *mut u8) {
    if !block.is_null() {
        RtlFreeHeap(client::heap(), 0, block);
    }
}
#[bridge::export]
pub unsafe extern "system" fn BCryptGetFipsAlgorithmMode(is_on: *mut u8) -> u32 {
    if is_on.is_null() {
        return INVALID;
    }
    is_on.write(0);
    OK
}

macro_rules! refuse {
    ($($name:ident($words:literal))*) => { $(
        /// Gibt es noch nicht.
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> u32 {
            NOT_SUPPORTED
        }
    )* };
}
refuse! {
    BCryptCreateMultiHash(8) BCryptProcessMultiOperations(5) BCryptEnumProviders(4) BCryptEnumRegisteredProviders(2) BCryptEnumContexts(3)
    BCryptEnumContextFunctions(5) BCryptEnumContextFunctionProviders(6) BCryptResolveProviders(8) BCryptQueryProviderRegistration(5)
    BCryptQueryContextConfiguration(4) BCryptQueryContextFunctionConfiguration(6) BCryptQueryContextFunctionProperty(7) BCryptAddContextFunction(5)
    BCryptRemoveContextFunction(4) BCryptSetContextFunctionProperty(7) BCryptConfigureContext(3) BCryptConfigureContextFunction(5) BCryptCreateContext(3)
    BCryptDeleteContext(2) BCryptRegisterConfigChangeNotify(1) BCryptUnregisterConfigChangeNotify(1) BCryptDeriveKeyCapi(5)
}
