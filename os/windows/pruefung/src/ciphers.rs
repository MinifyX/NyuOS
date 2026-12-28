// SPDX-License-Identifier: GPL-2.0-or-later
//! Verschlüsselung über `bcrypt`. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
//! Was mit Zufall entsteht, steht hier nur als „passt“ oder „passt nicht“. Der RSA-Schlüssel ist nur für diese Prüfung da.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "bcrypt", kind = "raw-dylib")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(handle: *mut u64, name: *const u16, maker: *const u16, flags: u32) -> u32;
    fn BCryptCloseAlgorithmProvider(handle: u64, flags: u32) -> u32;
    fn BCryptGetProperty(handle: u64, name: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptSetProperty(handle: u64, name: *const u16, value: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptGenRandom(handle: u64, target: *mut u8, length: u32, flags: u32) -> u32;
    fn BCryptCreateHash(algorithm: u64, hash: *mut u64, place: *mut u8, room: u32, key: *const u8, key_length: u32, flags: u32) -> u32;
    fn BCryptHashData(hash: u64, data: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptFinishHash(hash: u64, target: *mut u8, length: u32, flags: u32) -> u32;
    fn BCryptDuplicateHash(hash: u64, new: *mut u64, place: *mut u8, room: u32, flags: u32) -> u32;
    fn BCryptDestroyHash(hash: u64) -> u32;
    fn BCryptHash(algorithm: u64, key: *const u8, key_length: u32, data: *const u8, length: u32, target: *mut u8, room: u32) -> u32;
    fn BCryptDeriveKeyPBKDF2(algorithm: u64, password: *const u8, password_length: u32, salt: *const u8, salt_length: u32, rounds: nt::Full, target: *mut u8,
        length: u32, flags: u32) -> u32;
    fn BCryptGenerateSymmetricKey(algorithm: u64, key: *mut u64, place: *mut u8, room: u32, secret: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptEncrypt(key: u64, input: *const u8, length: u32, info: *mut u8, iv: *mut u8, iv_length: u32, output: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptDecrypt(key: u64, input: *const u8, length: u32, info: *mut u8, iv: *mut u8, iv_length: u32, output: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptImportKey(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, place: *mut u8, room: u32, input: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptExportKey(key: u64, wrapping: u64, kind: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptDuplicateKey(key: u64, new: *mut u64, place: *mut u8, room: u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: u64) -> u32;
    fn BCryptKeyDerivation(key: u64, parameters: *const Buffers, target: *mut u8, length: u32, done: *mut u32, flags: u32) -> u32;
    fn BCryptGenerateKeyPair(algorithm: u64, key: *mut u64, bits: u32, flags: u32) -> u32;
    fn BCryptFinalizeKeyPair(key: u64, flags: u32) -> u32;
    fn BCryptImportKeyPair(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, input: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptSignHash(key: u64, info: *const u8, hash: *const u8, hash_length: u32, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptVerifySignature(key: u64, info: *const u8, hash: *const u8, hash_length: u32, signature: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptSecretAgreement(own: u64, theirs: u64, secret: *mut u64, flags: u32) -> u32;
    fn BCryptDeriveKey(secret: u64, way: *const u16, parameters: *const Buffers, target: *mut u8, room: u32, done: *mut u32, flags: u32) -> u32;
    fn BCryptDestroySecret(secret: u64) -> u32;
    fn BCryptEnumAlgorithms(classes: u32, count: *mut u32, list: *mut *mut u8, flags: u32) -> u32;
    fn BCryptFreeBuffer(block: *mut u8);
}
/// BCryptBuffer und BCryptBufferDesc
#[repr(C)]
struct Buffer {
    length: u32,
    kind: u32,
    data: *const u8,
}
#[repr(C)]
struct Buffers {
    version: u32,
    count: u32,
    list: *const Buffer,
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
    sum: *mut u8,
    sum_length: u32,
    extra_done: u32,
    data_done: u64,
    flags: u32,
}
/// BCRYPT_PSS_PADDING_INFO, vorn wie BCRYPT_PKCS1_PADDING_INFO
#[repr(C)]
struct Padding {
    hash: *const u16,
    salt: u32,
}
#[repr(C)]
struct Sealing {
    hash: *const u16,
    label: *const u8,
    length: u32,
}
const PAIR: &str = "525341320004000003000000800000004000000040000000010001b3c8b403fa9f786c09ecb4f6f5b4709f749d2f3fb82e66b7bb014068bff8cc4477a00c165bb1b6891be863\
    0b0982ce5a30f5cf6a558cc159bb44111c37c4674544afe9584e03ee40173c4278a6ad90792ce61407297b02cd199db4b442c2bf7f95ce22f348e60c755d55bb0dcafc495a87\
    b59dabda88dd6102ab9a1be77ac81be2584463422279844e6b23002c9802c642c5384e2b3bd6cade5da9793e8ca17e707dd50e37dd88e413559d9b6bdb73289cd57051202433\
    a4cc3b2b39264e9535cb56c2afc46cfe61e203ea455e163abb8f2a335a7eb78854cceb5f789930920fcf07170d164d2c6c8ac25766c58839bf1888414713e17c6c482b8197f1\
    b3220f";
/// „Hallo NyuOS“, von OpenSSL verschlüsselt: OAEP mit SHA-256 und dem Zusatz „x“, dann PKCS #1
const SEALED: &str = "5280a30a8e80bb4cd0b85b41ddfeb4abc92ff7dde7aaa9891029bd44707c8dad0a2be03b11577196e519d12c6d3484bdafc9955fd774c4285903621397647cf17711ca12b66a\
    89f1444f9d232fcc933b75ca2cb2744cf792abcd82043bdcf2847a826a4cc2e5d3c1f49515548dec6a9512f842bcc9fc585477ecfa55f2375e3e";
const SEALED_OLD: &str = "3fa0e77321784a9053012a1fc3bc1c8fee533dba5dec16223a9e987c7aa3dbbbabd62d0e412c8595d97ed288498be5c99b19184765684411fd29d79b6dc871b34b737964c75f\
    1425b9a1c4d25fa8c97d200b9ff2aa8d27f6055dff9ec57cc4324f7e59f93891a5415146960c18b90f6b8173e9bfd3cd80be15c936108e6dc862";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes().chunks(2).map(|two| u8::from_str_radix(core::str::from_utf8(two).unwrap(), 16).unwrap()).collect()
}
unsafe fn open(name: &str, flags: u32) -> u64 {
    let mut handle = 0;
    BCryptOpenAlgorithmProvider(&mut handle, wide(name).as_ptr(), null(), flags);
    handle
}
unsafe fn property(handle: u64, name: &str) -> String {
    let (mut found, mut count) = ([0u8; 64], 0);
    match BCryptGetProperty(handle, wide(name).as_ptr(), found.as_mut_ptr(), 64, &mut count, 0) {
        0 => hex(&found[..count as usize]),
        error => format!("{error:x}"),
    }
}
unsafe fn set(handle: u64, name: &str, value: &str) -> u32 {
    let value = wide(value);
    BCryptSetProperty(handle, wide(name).as_ptr(), value.as_ptr().cast(), 2 * value.len() as u32, 0)
}

const HASHES: [&str; 5] = ["MD5", "SHA1", "SHA256", "SHA384", "SHA512"];
unsafe fn providers(out: &mut String) {
    let names = ["MD5", "SHA1", "SHA256", "SHA384", "SHA512", "AES", "CHACHA20_POLY1305", "RSA", "RSA_SIGN", "ECDSA_P256", "ECDSA_P384", "ECDH_P256", "ECDH_P384", "PBKDF2", "RNG"];
    for name in names {
        let mut handle = 0;
        let status = [0, 8, 0x20, 0x1000].map(|flags| BCryptOpenAlgorithmProvider(&mut handle, wide(name).as_ptr(), null(), flags));
        let handle = open(name, 0);
        *out += &format!("{name} {status:x?}");
        for what in ["AlgorithmName", "PrimitiveType", "HashDigestLength", "HashBlockLength", "IsKeyedHash", "IsReusableHash", "BlockLength", "KeyLengths", "ChainingMode",
            "PaddingSchemes", "ECCCurveName", "SignatureLength", "quatsch"] {
            *out += &format!(" {}", property(handle, what));
        }
        *out += &format!(" zu {:x}\n", BCryptCloseAlgorithmProvider(handle, 0));
    }
    let mut handle = 0;
    let maker = |text: &str, handle: &mut u64| BCryptOpenAlgorithmProvider(handle, wide("SHA256").as_ptr(), wide(text).as_ptr(), 0);
    *out += &format!("öffnen {:x} {:x} {:x}", BCryptOpenAlgorithmProvider(&mut handle, wide("quatsch").as_ptr(), null(), 0),
        BCryptOpenAlgorithmProvider(&mut handle, null(), null(), 0), BCryptOpenAlgorithmProvider(null_mut(), wide("AES").as_ptr(), null(), 0));
    *out += &format!(" {:x} {:x}", maker("Microsoft Primitive Provider", &mut handle), maker("quatsch", &mut handle));
    let mut count = 0;
    let aes = open("AES", 0);
    let name = wide("ChainingMode");
    *out += &format!(" fragen {:x} {count}", BCryptGetProperty(aes, name.as_ptr(), null_mut(), 0, &mut count, 0));
    *out += &format!(" {:x} {count}", BCryptGetProperty(aes, name.as_ptr(), [0u8; 9].as_mut_ptr(), 9, &mut count, 0));
    for pseudo in [0x21, 0x31, 0x41, 0x51, 0x61, 0x81, 0xc1, 0xe1, 0xf1, 0x1a1, 0x1e1, 0x2a1, 0x2e1, 0x331, 0x3a1] {
        *out += &format!(" {}", property(pseudo, "AlgorithmName"));
    }
    let (mut list, mut classes) = (null_mut(), Vec::new());
    for class in 0..7 {
        classes.push(BCryptEnumAlgorithms(1 << class, &mut count, &mut list, 0));
        BCryptFreeBuffer(list);
    }
    *out += &format!("\nauflisten {classes:x?} {:x} {:x}\n", BCryptEnumAlgorithms(0x80, &mut count, &mut list, 0), BCryptEnumAlgorithms(1, null_mut(), &mut list, 0));
}
unsafe fn hashes(out: &mut String) {
    for name in HASHES {
        for keyed in [0, 8] {
            let algorithm = open(name, keyed);
            let size = u32::from_str_radix(&property(algorithm, "HashDigestLength")[..2], 16).unwrap();
            let (key, data) = (b"geheim", b"Franz jagt im komplett verwahrlosten Taxi quer durch Bayern, und das gleich noch einmal, damit es laenger wird.");
            let (key, key_length) = if keyed != 0 { (key.as_ptr(), 6) } else { (null(), 0) };
            for flags in [0, 0x20] {
                let (mut hash, mut copy) = (0, 0);
                let mut status = Vec::from([BCryptCreateHash(algorithm, &mut hash, null_mut(), 0, key, key_length, flags)]);
                let mut found = [[0u8; 64]; 3];
                status.push(BCryptHashData(hash, data.as_ptr(), 50, 0));
                status.push(BCryptDuplicateHash(hash, &mut copy, null_mut(), 0, 0));
                status.push(BCryptHashData(hash, data[50..].as_ptr(), data.len() as u32 - 50, 0));
                status.push(BCryptHashData(hash, null(), 0, 0));
                status.push(BCryptFinishHash(hash, found[0].as_mut_ptr(), size - 1, 0));
                status.push(BCryptFinishHash(hash, found[0].as_mut_ptr(), size, 0));
                status.push(BCryptHashData(hash, data.as_ptr(), 3, 0));
                status.push(BCryptFinishHash(hash, found[1].as_mut_ptr(), size, 0));
                status.push(BCryptFinishHash(copy, found[2].as_mut_ptr(), size, 0));
                *out += &format!("{name} {keyed} {flags:x} {status:x?}");
                found.iter().for_each(|found| *out += &format!(" {}", hex(&found[..size as usize])));
                *out += &format!(" weg {:x} {:x}\n", BCryptDestroyHash(hash), BCryptDestroyHash(copy));
            }
            let mut found = [0; 64];
            let once = BCryptHash(algorithm, key, key_length, data.as_ptr(), 9, found.as_mut_ptr(), size);
            *out += &format!("{name} auf einmal {once:x} {}", hex(&found[..size as usize]));
            *out += &format!(" kurz {:x}", BCryptHash(algorithm, null(), 0, data.as_ptr(), 9, found.as_mut_ptr(), size - 1));
            let mut key = [0; 70];
            *out += &format!(" gestreckt {:x}", BCryptDeriveKeyPBKDF2(algorithm, b"wort".as_ptr(), 4, b"salz".as_ptr(), 4, 7, key.as_mut_ptr(), 70, 0));
            *out += &format!(" {} ohne Runden {:x}\n", hex(&key), BCryptDeriveKeyPBKDF2(algorithm, b"wort".as_ptr(), 4, b"salz".as_ptr(), 4, 0, key.as_mut_ptr(), 70, 0));
        }
    }
    let mut hash = 0;
    let plain = [1, 0].map(|length| BCryptCreateHash(0x41, &mut hash, null_mut(), 0, b"x".as_ptr(), length, 0));
    *out += &format!("Schlüssel ohne HMAC {plain:x?} falsch {:x} {:x} kein Verfahren {:x}\n", BCryptHashData(0, null(), 0, 0), BCryptDestroyHash(0),
        BCryptCreateHash(0x1a1, &mut hash, null_mut(), 0, null(), 0, 0));
}

struct Sent {
    status: u32,
    count: u32,
    data: Vec<u8>,
    iv: Vec<u8>,
}
/// Einmal durch `BCryptEncrypt` oder `BCryptDecrypt`
unsafe fn crypt(key: u64, seals: bool, input: &[u8], info: *mut u8, iv: &[u8], room: u32, flags: u32) -> Sent {
    let (mut data, mut iv, mut count) = (alloc::vec![0xee; 300], iv.to_vec(), 99);
    let call = if seals { BCryptEncrypt } else { BCryptDecrypt };
    let status = call(key, input.as_ptr(), input.len() as u32, info, if iv.is_empty() { null_mut() } else { iv.as_mut_ptr() }, iv.len() as u32,
        if room == 0 { null_mut() } else { data.as_mut_ptr() }, room, &mut count, flags);
    data.truncate(if status == 0 && room > 0 { count as usize } else { 0 });
    Sent { status, count, data, iv }
}
unsafe fn ciphers(out: &mut String) {
    let bytes: Vec<u8> = (0..64).map(|at: u8| at.wrapping_mul(7) ^ 3).collect();
    for size in [16u32, 24, 32] {
        let aes = open("AES", 0);
        let mut key = 0;
        *out += &format!("AES {size} {:x} {:x}", BCryptGenerateSymmetricKey(aes, &mut key, null_mut(), 0, bytes.as_ptr(), size - 1, 0),
            BCryptGenerateSymmetricKey(aes, &mut key, null_mut(), 0, bytes.as_ptr(), size, 0));
        for what in ["KeyLength", "KeyStrength", "BlockLength", "AlgorithmName", "ChainingMode"] {
            *out += &format!(" {}", property(key, what));
        }
        *out += "\n";
        for (mode, segment) in [("CBC", 0u32), ("ECB", 0), ("CFB", 1), ("CFB", 16)] {
            *out += &format!("{mode} {segment} {:x}", set(key, "ChainingMode", &format!("ChainingMode{mode}")));
            if segment > 0 {
                *out += &format!(" {:x} {}", BCryptSetProperty(key, wide("MessageBlockLength").as_ptr(), (&raw const segment).cast(), 4, 0), property(key, "MessageBlockLength"));
            }
            let iv = [0x5a; 16];
            let iv = if mode == "ECB" { &[][..] } else { &iv[..] };
            for (length, room, flags) in [(48, 300, 0), (0, 300, 0), (32, 31, 0), (32, 0, 0), (7, 300, 0)] {
                let sent = crypt(key, true, &bytes[..length], null_mut(), iv, room, flags);
                *out += &format!("\n  {length} {room} {flags}: {:x} {} {} iv {}", sent.status, sent.count, hex(&sent.data), hex(&sent.iv));
                if sent.status == 0 && room > 0 {
                    let back = crypt(key, false, &sent.data, null_mut(), iv, 300, flags);
                    *out += &format!(" zurück {:x} {} iv {}", back.status, back.data == bytes[..length], hex(&back.iv));
                }
            }
            if mode != "CFB" {
                for length in [0, 5, 16, 33] {
                    let sent = crypt(key, true, &bytes[..length], null_mut(), iv, 300, 1);
                    let back = [300, 0, length as u32].map(|room| crypt(key, false, &sent.data, null_mut(), iv, room, 1));
                    *out += &format!("\n  voll {length}: {:x} {} {}", sent.status, sent.count, hex(&sent.data));
                    back.iter().take(if length == 0 { 2 } else { 3 }).for_each(|back| *out += &format!(" {:x} {}", back.status, back.count));
                    let mut broken = sent.data.clone();
                    *broken.last_mut().unwrap() ^= 0x55;
                    *out += &format!(" {} kaputt {:x}", back[0].data == bytes[..length], crypt(key, false, &broken, null_mut(), iv, 300, 1).status);
                }
            }
            *out += "\n";
        }
        *out += &format!("mit IV von 8 Bytes {:x}", { set(key, "ChainingMode", "ChainingModeCBC"); crypt(key, true, &bytes[..16], null_mut(), &[1; 8], 300, 0).status });
        *out += &format!(" ECB mit IV {:x}", { set(key, "ChainingMode", "ChainingModeECB"); crypt(key, true, &bytes[..16], null_mut(), &[1; 16], 300, 0).status });
        let (mut blob, mut count, mut copy) = ([0u8; 60], 0, 0);
        let kind = wide("KeyDataBlob");
        *out += &format!(" ausgeben {:x} {count}", BCryptExportKey(key, 0, kind.as_ptr(), blob.as_mut_ptr(), 60, &mut count, 0));
        *out += &format!(" {} einlesen {:x}", hex(&blob[..count as usize]), BCryptImportKey(aes, 0, kind.as_ptr(), &mut copy, null_mut(), 0, blob.as_ptr(), count, 0));
        *out += &format!(" {}", property(copy, "KeyLength"));
        let mut other = 0;
        *out += &format!(" verdoppeln {:x} {} weg {:x} {:x} {:x}\n", BCryptDuplicateKey(key, &mut other, null_mut(), 0, 0), property(other, "ChainingMode"),
            BCryptDestroyKey(key), BCryptDestroyKey(other), BCryptDestroyKey(copy));
    }
}
fn info(nonce: &[u8], extra: &[u8], tag: &mut [u8]) -> Authentic {
    Authentic { size: size_of::<Authentic>() as u32, version: 1, nonce: nonce.as_ptr(), nonce_length: nonce.len() as u32, extra: extra.as_ptr(), extra_length: extra.len() as u32,
        tag: tag.as_mut_ptr(), tag_length: tag.len() as u32, sum: null_mut(), sum_length: 0, extra_done: 0, data_done: 0, flags: 0 }
}
unsafe fn authentic(out: &mut String) {
    let bytes: Vec<u8> = (0..200).map(|at| 11 * (at % 23) + 5).collect();
    for (name, size) in [("AES", 16), ("AES", 32), ("CHACHA20_POLY1305", 32)] {
        let algorithm = open(name, 0);
        if name == "AES" {
            *out += &format!("GCM {:x} ", set(algorithm, "ChainingMode", "ChainingModeGCM"));
        }
        let mut key = 0;
        *out += &format!("{name} {size} {:x} {}", BCryptGenerateSymmetricKey(algorithm, &mut key, null_mut(), 0, bytes.as_ptr(), size, 0), property(algorithm, "AuthTagLength"));
        for (nonce, extra, length, tag_length) in [(12, 0, 0, 16), (12, 20, 0, 16), (12, 0, 100, 16), (12, 13, 170, 16), (12, 5, 17, 12), (8, 5, 17, 16), (0, 5, 17, 16),
            (12, 5, 17, 11), (12, 5, 17, 17), (60, 3, 40, 13)] {
            let mut tag = [0u8; 17];
            let mut about = info(&bytes[9..9 + nonce], &bytes[40..40 + extra], &mut tag[..tag_length]);
            let sent = crypt(key, true, &bytes[..length], (&raw mut about).cast(), &[], 300, 0);
            *out += &format!("\n  {nonce} {extra} {length} {tag_length}: {:x} {} {} {}", sent.status, sent.count, hex(&sent.data), hex(&tag));
            if sent.status == 0 {
                let mut about = info(&bytes[9..9 + nonce], &bytes[40..40 + extra], &mut tag[..tag_length]);
                let back = crypt(key, false, &sent.data, (&raw mut about).cast(), &[], 300, 0);
                *about.tag.add(3) ^= 1;
                let bad = crypt(key, false, &sent.data, (&raw mut about).cast(), &[], 300, 0);
                *out += &format!(" zurück {:x} {} falsch {:x}", back.status, back.data == bytes[..length], bad.status);
            }
        }
        let mut tag = [0; 16];
        let mut about = info(&bytes[..12], &[], &mut tag);
        about.version = 2;
        *out += &format!("\n  ohne Angaben {:x} falsche Fassung {:x}", crypt(key, true, &bytes[..16], null_mut(), &[], 300, 0).status,
            crypt(key, true, &bytes[..16], (&raw mut about).cast(), &[], 300, 0).status);
        about.version = 1;
        let asked = crypt(key, true, &bytes[..20], (&raw mut about).cast(), &[], 0, 0);
        let small = crypt(key, true, &bytes[..20], (&raw mut about).cast(), &[], 19, 0);
        *out += &format!(" fragen {:x} {} klein {:x} {}\n", asked.status, asked.count, small.status, small.count);
        if name != "AES" {
            continue;
        }
        // In Stücken: erst nur Zusätzliches, dann 64 Bytes, dann der Rest
        let mut texts = [bytes[..100].to_vec(), Vec::new()];
        for seals in [true, false] {
            let mut sum = [0; 16];
            let mut iv = [0; 16].to_vec();
            let mut about = Authentic { sum: sum.as_mut_ptr(), sum_length: 16, flags: 1, ..info(&bytes[20..32], &bytes[..32], &mut tag) };
            let mut whole = Vec::new();
            for (part, extra, last) in [(0..0, 32, false), (0..0, 7, false), (0..64, 0, false), (64..100, 0, true)] {
                about.extra_length = extra;
                about.flags = about.flags & !1 | u32::from(!last);
                let sent = crypt(key, seals, &texts[usize::from(!seals)][part], (&raw mut about).cast(), &iv, 300, 0);
                iv = sent.iv;
                whole.extend(sent.data);
                *out += &format!("  Stück {:x} {} {:x} {} {}", sent.status, sent.count, about.flags, about.extra_done, about.data_done);
            }
            *out += &format!(" {} {}\n", if seals { hex(&whole) } else { format!("{}", whole == texts[0]) }, hex(&tag));
            if seals {
                texts[1] = whole;
            }
        }
    }
}

unsafe fn export(key: u64, kind: &str) -> Result<Vec<u8>, u32> {
    let (mut blob, mut count) = (alloc::vec![0; 2000], 0);
    let status = BCryptExportKey(key, 0, wide(kind).as_ptr(), blob.as_mut_ptr(), 2000, &mut count, 0);
    blob.truncate(count as usize);
    if status == 0 { Ok(blob) } else { Err(status) }
}
unsafe fn import(algorithm: u64, kind: &str, blob: &[u8]) -> (u32, u64) {
    let mut key = 0;
    (BCryptImportKeyPair(algorithm, 0, wide(kind).as_ptr(), &mut key, blob.as_ptr(), blob.len() as u32, 0), key)
}
unsafe fn sign(key: u64, info: *const Padding, hash: &[u8], flags: u32) -> Result<Vec<u8>, u32> {
    let (mut found, mut count) = (alloc::vec![0; 300], 0);
    let status = BCryptSignHash(key, info.cast(), hash.as_ptr(), hash.len() as u32, found.as_mut_ptr(), 300, &mut count, flags);
    found.truncate(count as usize);
    if status == 0 { Ok(found) } else { Err(status) }
}
unsafe fn verify(key: u64, info: *const Padding, hash: &[u8], signature: &[u8], flags: u32) -> u32 {
    BCryptVerifySignature(key, info.cast(), hash.as_ptr(), hash.len() as u32, signature.as_ptr(), signature.len() as u32, flags)
}
fn show(found: &Result<Vec<u8>, u32>) -> String {
    match found {
        Ok(found) => hex(found),
        Err(error) => format!("{error:x}"),
    }
}
unsafe fn rsa(out: &mut String) {
    let algorithm = open("RSA", 0);
    let blob = unhex(PAIR);
    let (status, key) = import(algorithm, "RSAPRIVATEBLOB", &blob);
    *out += &format!("RSA {status:x}");
    for what in ["KeyLength", "KeyStrength", "SignatureLength", "BlockLength", "AlgorithmName"] {
        *out += &format!(" {}", property(key, what));
    }
    for kind in ["RSAPUBLICBLOB", "RSAPRIVATEBLOB", "RSAFULLPRIVATEBLOB", "CAPIPUBLICBLOB", "PUBLICBLOB", "quatsch"] {
        *out += &format!("\n  {kind} {}", show(&export(key, kind)));
    }
    let public = export(key, "RSAPUBLICBLOB").unwrap();
    let (status, open_key) = import(algorithm, "RSAPUBLICBLOB", &public);
    let old = export(key, "CAPIPUBLICBLOB").unwrap();
    *out += &format!("\n  einlesen {status:x} geheim {} {} alt {:x} ganz {:x}", show(&export(open_key, "RSAPRIVATEBLOB")), show(&export(open_key, "ECCPUBLICBLOB")),
        import(algorithm, "CAPIPUBLICBLOB", &old).0, import(algorithm, "RSAFULLPRIVATEBLOB", &export(key, "RSAFULLPRIVATEBLOB").unwrap()).0);
    let mut wrong = blob.clone();
    wrong[200] ^= 4;
    *out += &format!(" kurz {:x} {:x} leer {:x} vertauscht {:x} verändert {:x}", import(algorithm, "RSAPRIVATEBLOB", &blob[..blob.len() - 1]).0,
        import(algorithm, "RSAPUBLICBLOB", &public[..public.len() - 1]).0, import(algorithm, "RSAPUBLICBLOB", &[]).0, import(algorithm, "RSAPUBLICBLOB", &blob).0,
        import(algorithm, "RSAPRIVATEBLOB", &wrong).0);
    let hash = [0x42u8; 64];
    let names = HASHES.map(wide);
    for (name, size) in names.iter().zip([16, 20, 32, 48, 64]) {
        for (salt, flags) in [(0, 2), (0, 8), (size as u32, 8)] {
            let about = Padding { hash: name.as_ptr(), salt };
            let made = sign(key, &about, &hash[..size], flags);
            *out += &format!("\n  {size} {salt} {flags} {}", if salt == 0 { show(&made) } else { format!("{:?}", made.as_ref().map(Vec::len)) });
            if let Ok(made) = made {
                let mut wrong = made.clone();
                wrong[50] ^= 1;
                *out += &format!(" {:x} {:x} {:x} andere {:x}", verify(open_key, &about, &hash[..size], &made, flags), verify(open_key, &about, &hash[..size], &wrong, flags),
                    verify(open_key, &about, &hash[..size], &made[1..], flags), verify(open_key, &about, &[1; 64][..size], &made, flags));
            }
        }
    }
    let about = Padding { hash: null(), salt: 0 };
    let wrong = wide("quatsch");
    *out += &format!("\n  ohne Namen {} lang {} falscher Name {} ohne Angabe {} öffentlich {}", show(&sign(key, &about, &hash[..36], 2)), show(&sign(key, &about, &[1; 118], 2)),
        show(&sign(key, &Padding { hash: wrong.as_ptr(), salt: 0 }, &hash[..32], 2)), show(&sign(key, null(), &hash[..32], 2)), show(&sign(open_key, &about, &hash[..36], 2)));
    let text = b"Hallo NyuOS";
    for name in ["SHA1", "SHA256"] {
        let name = wide(name);
        let about = Sealing { hash: name.as_ptr(), label: b"x".as_ptr(), length: 1 };
        for flags in [2, 4] {
            let place = if flags == 4 { (&raw const about).cast_mut().cast() } else { null_mut() };
            let sent = crypt(open_key, true, text, place, &[], 300, flags);
            let back = crypt(key, false, &sent.data, place, &[], 300, flags);
            let fixed = crypt(key, false, &unhex(if flags == 4 { SEALED } else { SEALED_OLD }), place, &[], 300, flags);
            *out += &format!("\n  verschlüsseln {flags} {:x} {} zurück {:x} {} fest {:x} {}", sent.status, sent.count, back.status, hex(&back.data), fixed.status, hex(&fixed.data));
        }
    }
    let mut number = [7; 128];
    number[0] = 0;
    let raw = crypt(open_key, true, &number, null_mut(), &[], 300, 1);
    let back = crypt(key, false, &raw.data, null_mut(), &[], 300, 1);
    *out += &format!("\n  roh {:x} {} zurück {:x} {} kurz {:x} zu groß {:x}", raw.status, hex(&raw.data), back.status, back.data == number,
        crypt(open_key, true, &number[1..], null_mut(), &[], 300, 1).status, crypt(open_key, true, &[0xff; 128], null_mut(), &[], 300, 1).status);
    let asked = crypt(open_key, true, text, null_mut(), &[], 0, 2);
    *out += &format!(" fragen {:x} {} klein {:x} zu lang {:x} öffentlich zurück {:x}\n", asked.status, asked.count, crypt(open_key, true, text, null_mut(), &[], 100, 2).status,
        crypt(open_key, true, &[1; 118], null_mut(), &[], 300, 2).status, crypt(open_key, false, &raw.data, null_mut(), &[], 300, 1).status);
    let mut made = 0;
    let bad = [0, 504, 1001, 16392].map(|bits| BCryptGenerateKeyPair(algorithm, &mut made, bits, 0));
    let start = BCryptGenerateKeyPair(algorithm, &mut made, 1024, 0);
    let early = show(&export(made, "RSAPUBLICBLOB"));
    let end = [BCryptFinalizeKeyPair(made, 0), BCryptFinalizeKeyPair(made, 0)];
    let (_, copy) = import(algorithm, "RSAPUBLICBLOB", &export(made, "RSAPUBLICBLOB").unwrap());
    let about = Padding { hash: names[2].as_ptr(), salt: 0 };
    *out += &format!("  erzeugen {bad:x?} {start:x} zu früh {early} {end:x?} passt {:x} weg {:x} {:x}\n", verify(copy, &about, &hash[..32], &sign(made, &about, &hash[..32], 2).unwrap(), 2),
        BCryptDestroyKey(made), BCryptDestroyKey(copy));
}
unsafe fn curves(out: &mut String) {
    // RFC 6979 A.2.5, unterschrieben mit SHA-256 von „sample“
    let secret = "60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb67903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299\
c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721";
    let made = "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8";
    let mut hash = [0; 32];
    BCryptHash(0x41, null(), 0, b"sample".as_ptr(), 6, hash.as_mut_ptr(), 32);
    let blob = |mark: &[u8; 4], size: u8, rest: &str| [&mark[..], &[size, 0, 0, 0], &unhex(rest)].concat();
    for (name, curve) in [("ECDSA_P256", ""), ("ECDSA", "nistP256"), ("ECDSA", "")] {
        let algorithm = open(name, 0);
        *out += &format!("{name}");
        if !curve.is_empty() {
            *out += &format!(" {:x}", set(algorithm, "ECCCurveName", curve));
        }
        for mark in [b"ECS2", b"ECDV"] {
            let (status, key) = import(algorithm, "ECCPRIVATEBLOB", &blob(mark, 32, secret));
            *out += &format!(" einlesen {status:x}");
            if status != 0 {
                continue;
            }
            for what in ["AlgorithmName", "KeyLength", "SignatureLength", "ECCCurveName", "PublicKeyLength"] {
                *out += &format!(" {}", property(key, what));
            }
            *out += &format!("\n  {} {}", show(&export(key, "ECCPRIVATEBLOB")), show(&export(key, "ECCPUBLICBLOB")));
            *out += &format!(" fest {:x}", verify(key, null(), &hash, &unhex(made), 0));
            for length in [1, 20, 32, 48] {
                let made = sign(key, null(), &[9; 48][..length], 0).unwrap();
                *out += &format!(" {} {:x} {:x}", made.len(), verify(key, null(), &[9; 48][..length], &made, 0), verify(key, null(), &[8; 48][..length], &made, 0));
            }
            *out += &format!(" kurz {:x} Flagge {}", verify(key, null(), &hash, &unhex(made)[1..], 0), sign(key, null(), &hash, 2).is_ok());
        }
        *out += "\n";
    }
    // RFC 5903 8.1 und 8.2: beide Seiten mit fester Zahl
    let (p256, p384) = (["c88f01f510d9ac3f70a292daa2316de544e9aab8afe84049c62a9c57862d1433", "c6ef9c5d78ae012a011164acb397ce2088685d8f06bf9be0b283ab46476bee53"],
        ["099f3c7034d4a2c699884d73a375a67f7624ef7c6b3c0f160647b67414dce655e35b538041e649ee3faef896783ab194",
        "41cb0779b4bdb85d47846725fbec3c9430fab46cc8dc5060855cc9bda0aa2942e0308312916b8ed2960e4bd55a7448fc"]);
    let x25519 = ["70076d0a7318a57d3c16c17251b26645df4c2f92ebc0992ac177fba51db92c6a", "58ab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e06b"];
    for (name, curve, size, mark, secrets) in [("ECDH_P256", "", 32, b"ECK2", p256), ("ECDH_P384", "", 48, b"ECK4", p384), ("ECDH", "nistP384", 48, b"ECK4", p384),
        ("ECDH", "curve25519", 32, b"ECKV", x25519)] {
        let algorithm = open(name, 0);
        if !curve.is_empty() {
            *out += &format!("{:x} {:x} ", set(algorithm, "ECCCurveName", curve), set(algorithm, "ECCCurveName", "nistP256"));
        }
        let keys = secrets.map(|secret| import(algorithm, "ECCPRIVATEBLOB", &blob(mark, size, &format!("{}{secret}", "00".repeat(2 * usize::from(size))))));
        *out += &format!("{name} {curve} {:x} {:x}", keys[0].0, keys[1].0);
        let keys = keys.map(|key| key.1);
        for what in ["KeyLength", "ECCCurveName"] {
            *out += &format!(" {}", property(keys[0], what));
        }
        *out += &format!("\n  {} {}", show(&export(keys[0], "ECCPUBLICBLOB")), show(&export(keys[1], "ECCPRIVATEBLOB")));
        let (mut agreed, mut other) = (0, 0);
        *out += &format!("\n  einig {:x} {:x}", BCryptSecretAgreement(keys[0], keys[1], &mut agreed, 0), BCryptSecretAgreement(keys[1], keys[0], &mut other, 0));
        let names = HASHES.map(wide);
        let buffer = |kind, data: &[u8]| Buffer { length: data.len() as u32, kind, data: data.as_ptr() };
        let named = |at: usize| Buffer { length: 2 * names[at].len() as u32, kind: 0, data: names[at].as_ptr().cast() };
        for (way, list, flags) in [("TRUNCATE", Vec::new(), 0), ("HASH", Vec::new(), 0), ("HASH", Vec::from([named(2), buffer(1, b"vor"), buffer(2, b"nach"), buffer(1, b"noch")]), 0),
            ("HASH", Vec::from([named(4)]), 0), ("HMAC", Vec::from([named(3), buffer(3, b"wort"), buffer(1, b"vor")]), 0), ("HMAC", Vec::from([named(2)]), 1), ("HMAC", Vec::new(), 0),
            ("quatsch", Vec::new(), 0)] {
            for secret in [agreed, other] {
                let (mut found, mut count) = ([0u8; 80], 0);
                let all = Buffers { version: 0, count: list.len() as u32, list: list.as_ptr() };
                let status = BCryptDeriveKey(secret, wide(way).as_ptr(), &all, found.as_mut_ptr(), 80, &mut count, flags);
                *out += &format!("\n  {way} {flags} {status:x} {}", if status == 0 { hex(&found[..count as usize]) } else { String::new() });
            }
        }
        let mut made = 0;
        let bad = [128, 521].map(|bits| BCryptGenerateKeyPair(algorithm, &mut made, bits, 0));
        let fine = [BCryptGenerateKeyPair(algorithm, &mut made, 0, 0), BCryptFinalizeKeyPair(made, 0), BCryptFinalizeKeyPair(made, 0)];
        let public = export(made, "ECCPUBLICBLOB").unwrap();
        let (_, open_key) = import(algorithm, "ECCPUBLICBLOB", &public);
        // Andersherum, mit nur dem öffentlichen Teil als eigenem Schlüssel, stürzt Windows ab.
        let mut agreed = [0; 2];
        let status = [BCryptSecretAgreement(made, keys[0], &mut agreed[0], 0), BCryptSecretAgreement(keys[0], open_key, &mut agreed[1], 0)];
        let found = [agreed[0], agreed[1]].map(|secret| {
            let (mut found, mut count) = ([0u8; 80], 0);
            BCryptDeriveKey(secret, wide("TRUNCATE").as_ptr(), null(), found.as_mut_ptr(), 80, &mut count, 0);
            (found, count)
        });
        let mut wrong = public.clone();
        wrong[20] ^= 1;
        let point = if curve == "curve25519" { 0 } else { import(algorithm, "ECCPUBLICBLOB", &wrong).0 };
        *out += &format!("\n  erzeugen {bad:x?} {fine:x?} {} einig {status:x?} {} {} geheim {} kein Punkt {point:x} kurz {:x} lang {:x} weg {:x} {:x}\n", hex(&public[..8]), found[0] == found[1], found[0].1,
            show(&export(open_key, "ECCPRIVATEBLOB")), import(algorithm, "ECCPUBLICBLOB", &public[..public.len() - 1]).0,
            import(algorithm, "ECCPUBLICBLOB", &[&public[..], &[0]].concat()).0, BCryptDestroySecret(agreed[0]), BCryptDestroyKey(made));
    }
}
unsafe fn passwords(out: &mut String) {
    let algorithm = open("PBKDF2", 0);
    let mut key = 0;
    *out += &format!("Kennwort {:x} {}", BCryptGenerateSymmetricKey(algorithm, &mut key, null_mut(), 0, b"geheim".as_ptr(), 6, 0), property(key, "KeyLength"));
    let (name, rounds) = (wide("SHA256"), 3u64);
    let list = [Buffer { length: 14, kind: 0, data: name.as_ptr().cast() }, Buffer { length: 4, kind: 15, data: b"salz".as_ptr() },
        Buffer { length: 8, kind: 16, data: (&raw const rounds).cast() }];
    for count in (0..=3).rev() {
        let (mut found, mut done) = ([0u8; 40], 0);
        let status = BCryptKeyDerivation(key, &Buffers { version: 0, count, list: list.as_ptr() }, found.as_mut_ptr(), 40, &mut done, 0);
        *out += &format!(" {status:x} {}", if status == 0 { hex(&found[..done as usize]) } else { String::new() });
    }
    let mut bytes = [[0u8; 40]; 2];
    let status = [BCryptGenRandom(0, bytes[0].as_mut_ptr(), 40, 2), BCryptGenRandom(0x81, bytes[1].as_mut_ptr(), 40, 0), BCryptGenRandom(0, bytes[0].as_mut_ptr(), 40, 0),
        BCryptGenRandom(0x41, bytes[0].as_mut_ptr(), 40, 0), BCryptGenRandom(0x81, null_mut(), 0, 0)];
    *out += &format!("\nZufall {status:x?} {}\n", bytes[0] != bytes[1] && bytes[0] != [0; 40]);
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    providers(&mut out);
    hashes(&mut out);
    ciphers(&mut out);
    authentic(&mut out);
    rsa(&mut out);
    curves(&mut out);
    passwords(&mut out);
    out
}
