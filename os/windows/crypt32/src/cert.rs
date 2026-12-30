// SPDX-License-Identifier: GPL-2.0-or-later
//! Einzelne Zertifikate: zerlegt so, wie Programme sie sehen wollen (CERT_INFO), und ihre Eigenschaften
use crate::{answer, fail, trouble, layout::{self, give, Out, W}, store::Store, BAD_ENCODING, INVALID, NOT_FOUND, NOT_SUPPORTED, X509};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, old::{Md5, Sha1}};
use nt::Word;
use zert::der::*;

/// Was in einem Zertifikat steht. Anders als `zert` versteht das hier nichts davon und lehnt darum auch nichts Unbekanntes ab.
#[derive(Clone, Copy)]
pub struct Parts<'a> {
    pub body: &'a [u8],
    pub version: u32,
    pub serial: &'a [u8],
    pub method: &'a [u8],
    pub issuer: &'a [u8],
    pub from: u64,
    pub until: u64,
    pub subject: &'a [u8],
    pub key: &'a [u8],
    issuer_id: &'a [u8],
    subject_id: &'a [u8],
    extensions: &'a [u8],
}
impl<'a> Parts<'a> {
    pub fn read(raw: &'a [u8]) -> Option<Self> {
        let mut outer = Der(raw);
        let mut all = outer.inside(SEQUENCE)?;
        let (SEQUENCE, content, body) = all.any()? else { return None };
        all.take(SEQUENCE)?;
        all.take(BITS)?;
        let mut fields = Der(content);
        let version = fields.maybe(0xa0)?.map_or(Some(0), |version| Der(version).take(INTEGER)?.last().copied())?.into();
        let serial = fields.take(INTEGER)?;
        let mut whole = || fields.any().filter(|part| part.0 == SEQUENCE).map(|part| part.2);
        let (method, issuer, times, subject, key) = (whole()?, whole()?, whole()?, whole()?, whole()?);
        let mut times = Der(times).inside(SEQUENCE)?;
        let (from, until) = (times.time()?, times.time()?);
        let [issuer_id, subject_id] = [0x81, 0x82].map(|tag| fields.maybe(tag));
        let extensions = fields.maybe(0xa3)?.unwrap_or_default();
        Some(Parts { body, version, serial, method, issuer, from, until, subject, key, issuer_id: issuer_id?.unwrap_or_default(), subject_id: subject_id?.unwrap_or_default(),
            extensions })
    }
    /// Kennung, ob sie wichtig ist, und der Inhalt
    pub fn extensions(&self) -> impl Iterator<Item = (&'a [u8], bool, &'a [u8])> {
        let mut list = Der(self.extensions).inside(SEQUENCE).unwrap_or(Der(&[]));
        core::iter::from_fn(move || {
            let mut one = list.inside(SEQUENCE)?;
            Some((one.take(OID)?, one.flag()?, one.take(BYTES)?))
        })
    }
    pub fn extension(&self, oid: &[u8]) -> Option<&'a [u8]> {
        self.extensions().find(|one| one.0 == oid).map(|one| one.2)
    }
    /// Die Bits des öffentlichen Schlüssels
    pub fn key_bits(&self) -> &'a [u8] {
        bits(self.key).1
    }
    /// Wofür es ausdrücklich gilt
    pub fn purposes(&self) -> Option<Vec<&'a [u8]>> {
        let mut list = Der(self.extension(&[0x55, 0x1d, 37])?).inside(SEQUENCE)?;
        Some(core::iter::from_fn(|| list.take(OID)).collect())
    }
    /// CERT_INFO ab der Stelle `at`
    pub fn write(&self, out: &mut Out, at: usize) {
        out.number(at, self.version);
        out.blob(at + W, &reversed(self.serial));
        algorithm(out, at + 3 * W, self.method);
        out.blob(at + 6 * W, self.issuer);
        out.time(at + 8 * W, self.from);
        out.time(at + 8 * W + 8, self.until);
        let at = at + 8 * W + 16;
        out.blob(at, self.subject);
        let mut key = Der(self.key).inside(SEQUENCE).unwrap_or(Der(&[]));
        algorithm(out, at + 2 * W, key.any().map_or(&[], |part| part.2));
        let (unused, content) = bits(self.key);
        out.blob(at + 5 * W, content);
        out.number(at + 7 * W, unused.into());
        for (n, id) in [self.issuer_id, self.subject_id].into_iter().enumerate() {
            if let Some((&unused, id)) = id.split_first() {
                out.blob(at + (8 + 3 * n) * W, id);
                out.number(at + (10 + 3 * n) * W, unused.into());
            }
        }
        let count = self.extensions().count();
        out.number(at + 14 * W, count as u32);
        if count > 0 {
            let list = out.space(count * 4 * W);
            let place = out.place(list);
            out.pointer(at + 15 * W, place);
            for (n, (oid, critical, value)) in self.extensions().enumerate() {
                out.oid(list + 4 * n * W, oid);
                out.number(list + (4 * n + 1) * W, critical.into());
                out.blob(list + (4 * n + 2) * W, value);
            }
        }
    }
}
/// Nur für Bytes, die `Body::new` schon gelesen hat
pub fn parts(raw: &[u8]) -> Parts<'_> {
    Parts::read(raw).unwrap_or(Parts { body: &[], version: 0, serial: &[], method: &[], issuer: &[], from: 0, until: 0, subject: &[], key: &[], issuer_id: &[],
        subject_id: &[], extensions: &[] })
}
pub const INFO: usize = 24 * W + 16;
/// Windows schreibt Nummern mit dem niedrigsten Byte zuerst.
pub fn reversed(number: &[u8]) -> Vec<u8> {
    number.iter().rev().copied().collect()
}
/// Wie viele Bits hinten nicht zählen, und die Bits selbst
fn bits(key: &[u8]) -> (u8, &[u8]) {
    let read = || {
        let mut key = Der(key).inside(SEQUENCE)?;
        key.take(SEQUENCE)?;
        key.take(BITS)?.split_first().map(|(&unused, bits)| (unused, bits))
    };
    read().unwrap_or_default()
}
/// CRYPT_ALGORITHM_IDENTIFIER
pub fn algorithm(out: &mut Out, at: usize, whole: &[u8]) {
    let mut parts = Der(whole).inside(SEQUENCE).unwrap_or(Der(&[]));
    out.oid(at, parts.take(OID).unwrap_or_default());
    out.blob(at + W, parts.0);
}

/// Ein Zertifikat und was sich Programme dazu gemerkt haben. Alle Kontexte dazu teilen sich das.
pub struct Body {
    pub raw: Vec<u8>,
    pub properties: Mutex<Vec<(u32, Vec<u8>)>>,
}
impl Body {
    pub fn new(raw: Vec<u8>) -> Option<Arc<Self>> {
        Parts::read(&raw)?;
        Some(Arc::new(Body { raw, properties: Mutex::new(Vec::new()) }))
    }
    pub fn copy(&self) -> Arc<Self> {
        Arc::new(Body { raw: self.raw.clone(), properties: Mutex::new(self.properties.lock().clone()) })
    }
}
/// CERT_CONTEXT, dahinter unser Teil
#[repr(C)]
pub struct Context {
    encoding: u32,
    encoded: Word,
    size: u32,
    info: Word,
    store: Word,
    users: AtomicU32,
    pub body: Arc<Body>,
    _memory: Vec<u64>,
}
impl Context {
    /// `store`: ein Speicher, dem es gehört. Der bleibt so lange bestehen.
    pub fn new(body: Arc<Body>, store: Option<&Store>) -> *mut Self {
        let memory = layout::own(|out| {
            let at = out.space(INFO);
            parts(&body.raw).write(out, at);
        });
        let store = store.map_or(0, |store| store.hold());
        Box::into_raw(Box::new(Context { encoding: X509, encoded: body.raw.as_ptr() as Word, size: body.raw.len() as u32, info: memory.as_ptr() as Word,
            store: store as Word, users: AtomicU32::new(1), body, _memory: memory }))
    }
    pub fn parts(&self) -> Parts<'_> {
        parts(&self.body.raw)
    }
    pub fn hold(&self) -> *mut Self {
        self.users.fetch_add(1, SeqCst);
        core::ptr::from_ref(self).cast_mut()
    }
    pub unsafe fn release(this: *mut Self) {
        if (*this).users.fetch_sub(1, SeqCst) == 1 {
            let own = Box::from_raw(this);
            if own.store != 0 {
                Store::release(own.store as u64);
            }
        }
    }
    /// Der Speicher, aus dem es kommt, oder 0
    pub fn store(&self) -> u64 {
        self.store as u64
    }
    pub fn property(&self, what: u32) -> Option<Vec<u8>> {
        if let Some(found) = self.body.properties.lock().iter().find(|one| one.0 == what) {
            return Some(found.1.clone());
        }
        let parts = self.parts();
        Some(match what {
            3 => Sha1::of(&[&self.body.raw]).to_vec(),
            4 => Md5::of(&[&self.body.raw]).to_vec(),
            107 => <Sha256 as Hash>::of(&[&self.body.raw]).to_vec(),
            // Die Prüfsumme, die der Aussteller unterschrieben hat
            15 => match Der(parts.method).inside(SEQUENCE)?.take(OID)? {
                [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 5] | [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 1] => Sha1::of(&[parts.body]).to_vec(),
                [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 11] | [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 2] => <Sha256 as Hash>::of(&[parts.body]).to_vec(),
                [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 12] | [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 3] => Sha384::of(&[parts.body]).to_vec(),
                [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 13] | [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 4] => Sha512::of(&[parts.body]).to_vec(),
                _ => return None,
            },
            // Kennung des Schlüssels: Steht keine da, ist es die Prüfsumme über ihn.
            20 => match parts.extension(&[0x55, 0x1d, 14]) {
                Some(id) => Der(id).take(BYTES)?.to_vec(),
                None => Sha1::of(&[parts.key]).to_vec(),
            },
            25 => Md5::of(&[parts.key_bits()]).to_vec(),
            28 => Md5::of(&[parts.issuer, &reversed(parts.serial)]).to_vec(),
            29 => Md5::of(&[parts.subject]).to_vec(),
            _ => return None,
        })
    }
}

#[bridge::export]
pub unsafe extern "system" fn CertCreateCertificateContext(encoding: u32, encoded: *const u8, size: u32) -> u64 {
    if encoding & X509 == 0 || encoded.is_null() {
        fail(INVALID);
        return 0;
    }
    let bytes = core::slice::from_raw_parts(encoded, size as usize);
    Der(bytes).any().and_then(|(_, _, raw)| Body::new(raw.to_vec())).map_or_else(|| {
        fail(trouble(bytes));
        0
    }, |body| Context::new(body, None) as u64)
}
#[bridge::export]
pub unsafe extern "system" fn CertDuplicateCertificateContext(context: *const Context) -> u64 {
    context.as_ref().map_or(0, |context| context.hold() as u64)
}
#[bridge::export]
pub unsafe extern "system" fn CertFreeCertificateContext(context: *mut Context) -> i32 {
    if !context.is_null() {
        Context::release(context);
    }
    1
}
/// Sperrlisten und Listen vertrauter Zertifikate geben wir nie heraus, also gibt es auch nichts freizugeben.
#[bridge::export]
pub extern "system" fn CertFreeCRLContext(_context: u64) -> i32 {
    1
}
#[bridge::export]
pub extern "system" fn CertFreeCTLContext(_context: u64) -> i32 {
    1
}
/// Zertifikate mit Schlüssel aus einer Datei mit Kennwort. Das können wir noch nicht.
#[bridge::export]
pub extern "system" fn PFXImportCertStore(_data: u64, _password: u64, _flags: u32) -> u64 {
    fail(crate::NOT_SUPPORTED) as u64
}
#[bridge::export]
pub unsafe extern "system" fn CertGetCertificateContextProperty(context: *const Context, what: u32, data: *mut u8, size: *mut u32) -> i32 {
    match (*context).property(what) {
        Some(found) => answer(&found, data, size),
        None => {
            if !size.is_null() {
                size.write(0);
            }
            fail(NOT_FOUND)
        }
    }
}
/// Gemerkt wird nur, was aus Bytes besteht. Ein Verweis auf einen privaten Schlüssel führte ins Leere.
#[bridge::export]
pub unsafe extern "system" fn CertSetCertificateContextProperty(context: *const Context, what: u32, _flags: u32, data: *const Word) -> i32 {
    const KEYS: [u32; 7] = [1, 2, 5, 6, 78, 99, 159];
    if KEYS.contains(&what) && !data.is_null() {
        return fail(crate::NOT_SUPPORTED);
    }
    let value = (!data.is_null()).then(|| bytes_of(data));
    let context = &*context;
    let mut all = context.body.properties.lock();
    all.retain(|one| one.0 != what);
    all.extend(value.map(|value| (what, value.to_vec())));
    1
}
/// Ein CRYPT_DATA_BLOB des Programms: Länge und Zeiger
pub unsafe fn bytes_of<'a>(blob: *const Word) -> &'a [u8] {
    let (length, start) = (blob.cast::<u32>().read(), blob.add(1).read() as *const u8);
    if start.is_null() { &[] } else { core::slice::from_raw_parts(start, length as usize) }
}

/// CERT_ENHKEY_USAGE
#[bridge::export]
pub unsafe extern "system" fn CertGetEnhancedKeyUsage(context: *const Context, _flags: u32, usage: *mut u8, size: *mut u32) -> i32 {
    let parts = (*context).parts();
    let list = parts.purposes().unwrap_or_default();
    let result = give(usage, size, |out| usages(out, &list));
    if result != 0 {
        // Eine Liste ohne Einträge heißt mit diesem Fehler: Es gilt für alles. Windows meldet ihn, weil keine Eigenschaft gesetzt ist.
        client::set_last_error(NOT_FOUND);
    }
    result
}
fn usages(out: &mut Out, list: &[&[u8]]) {
    let head = out.space(2 * W);
    out.number(head, list.len() as u32);
    let texts = out.space(list.len() * W);
    if !list.is_empty() {
        let place = out.place(texts);
        out.pointer(head + W, place);
    }
    for (n, oid) in list.iter().enumerate() {
        out.oid(texts + n * W, oid);
    }
}

/// Überflüssige Nullen und Einsen am oberen Ende zählen nicht.
pub fn same_number(one: &[u8], two: &[u8]) -> bool {
    fn short(mut number: &[u8]) -> &[u8] {
        while let [rest @ .., next, last] = number {
            if !matches!((*last, *next), (0, 0..=127) | (255, 128..)) {
                break;
            }
            number = &number[..=rest.len()];
        }
        number
    }
    short(one) == short(two)
}
/// Aussteller und Nummer aus einem CERT_INFO
pub unsafe fn issued<'a>(info: *const Word) -> (&'a [u8], &'a [u8]) {
    (bytes_of(info.add(6)), bytes_of(info.add(1)))
}
#[bridge::export]
pub unsafe extern "system" fn CertCompareCertificate(_encoding: u32, one: *const Word, two: *const Word) -> i32 {
    let (one, two) = (issued(one), issued(two));
    i32::from(one.0 == two.0 && same_number(one.1, two.1))
}
#[bridge::export]
pub unsafe extern "system" fn CertCompareCertificateName(_encoding: u32, one: *const Word, two: *const Word) -> i32 {
    i32::from(bytes_of(one) == bytes_of(two))
}
#[bridge::export]
pub unsafe extern "system" fn CertCompareIntegerBlob(one: *const Word, two: *const Word) -> i32 {
    i32::from(same_number(bytes_of(one), bytes_of(two)))
}
/// Vor, in oder nach der Zeit, in der es gilt? Ohne Uhrzeit zählt jetzt.
#[bridge::export]
pub unsafe extern "system" fn CertVerifyTimeValidity(time: *const [u32; 2], info: *const u8) -> i32 {
    let [from, until] = [0, 8].map(|more| info.add(8 * W + more).cast::<u64>().read_unaligned());
    let time = if time.is_null() { crate::sys::file_time(crate::sys::now()) } else { time.cast::<u64>().read_unaligned() };
    if time < from { -1 } else { i32::from(time > until) }
}
/// Sucht eine Erweiterung in der Liste eines CERT_INFO.
#[bridge::export]
pub unsafe extern "system" fn CertFindExtension(oid: *const u8, count: u32, list: *const Word) -> u64 {
    (0..count as usize).map(|n| list.add(4 * n)).find(|&one| base::text::slice(one.read() as *const u8) == base::text::slice(oid)).map_or(0, |one| one as u64)
}

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn CryptImportKey(provider: u64, blob: *const u8, length: u32, with: u64, flags: u32, result: *mut u64) -> i32;
}
/// Macht aus dem Schlüssel eines Zertifikats einen für das alte CryptoAPI. Das kennt nur RSA.
#[bridge::export]
pub unsafe extern "system" fn CryptImportPublicKeyInfoEx(provider: u64, _encoding: u32, info: *const Word, kind: u32, _flags: u32, _more: u64, key: *mut u64) -> i32 {
    const RSA: &[u8] = b"1.2.840.113549.1.1.1";
    let blob = || {
        let mut outer = Der(bytes_of(info.add(3)));
        let mut parts = (base::text::slice(info.read() as *const u8) == RSA).then(|| outer.inside(SEQUENCE)).flatten()?;
        let (n, e) = (parts.number()?, parts.number()?);
        let e = e.iter().try_fold(0u32, |sum, &byte| (sum < 1 << 24).then_some(sum << 8 | u32::from(byte)))?;
        let mut blob = alloc::vec![6, 2, 0, 0];
        for word in [if kind == 0 { 0xa400 } else { kind }, 0x3141_5352, 8 * n.len() as u32, e] {
            blob.extend(word.to_le_bytes());
        }
        blob.extend(n.iter().rev());
        Some(blob)
    };
    match blob() {
        Some(blob) => CryptImportKey(provider, blob.as_ptr(), blob.len() as u32, 0, 0, key),
        None => fail(BAD_ENCODING),
    }
}
#[bridge::export]
pub unsafe extern "system" fn CryptImportPublicKeyInfo(provider: u64, encoding: u32, info: *const Word, key: *mut u64) -> i32 {
    CryptImportPublicKeyInfoEx(provider, encoding, info, 0, 0, 0, key)
}
#[bridge::import]
#[link(name = "bcrypt", kind = "raw-dylib")]
extern "system" {
    fn BCryptImportKeyPair(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, input: *const u8, length: u32, flags: u32) -> u32;
}
/// Dasselbe für `bcrypt`, dort gehen auch Kurven. Ohne besonderen Wunsch ist ein Punkt zum Prüfen von Unterschriften da.
#[bridge::export]
pub unsafe extern "system" fn CryptImportPublicKeyInfoEx2(_encoding: u32, info: *const Word, flags: u32, _more: u64, key: *mut u64) -> i32 {
    const FOR_SECRETS: u32 = 0x4000_0000;
    const CUT_OFF: u32 = 0x8009_3102;
    const BAD_KEY: u32 = 0x8009_0015;
    const UNKNOWN: u32 = 0x8009_1002;
    // BCRYPT_*_ALG_HANDLE
    const RSA: u64 = 0xe1;
    if info.is_null() || key.is_null() {
        return fail(INVALID);
    }
    let raw = bytes_of(info.add(3));
    let (algorithm, kind, blob) = match base::text::slice(info.read() as *const u8) {
        b"1.2.840.113549.1.1.1" => {
            let mut outer = Der(raw);
            let numbers = || {
                let mut parts = outer.inside(SEQUENCE)?;
                Some((parts.number()?, parts.number()?))
            };
            let Some((n, e)) = { numbers }() else { return fail(CUT_OFF) };
            let Some(first) = n.first() else { return fail(CUT_OFF) };
            // BCRYPT_RSAKEY_BLOB
            let head = [u32::from_le_bytes(*b"RSA1"), 8 * n.len() as u32 - first.leading_zeros(), e.len() as u32, n.len() as u32, 0, 0];
            (RSA, "RSAPUBLICBLOB", [&head.map(u32::to_le_bytes).concat()[..], e, n].concat())
        }
        b"1.2.840.10045.2.1" => {
            let for_secrets = flags & FOR_SECRETS != 0;
            let (algorithm, mark, size) = match (bytes_of(info.add(1)), for_secrets) {
                ([6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7], false) => (0x2e1, b"ECS1", 32),
                ([6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7], true) => (0x2a1, b"ECK1", 32),
                ([6, 5, 0x2b, 0x81, 4, 0, 0x22], false) => (0x2f1, b"ECS3", 48),
                ([6, 5, 0x2b, 0x81, 4, 0, 0x22], true) => (0x2b1, b"ECK3", 48),
                _ => return fail(UNKNOWN),
            };
            let [4, point @ ..] = raw else { return fail(BAD_KEY) };
            if point.len() != 2 * size {
                return fail(BAD_KEY);
            }
            (algorithm, "ECCPUBLICBLOB", [&mark[..], &(size as u32).to_le_bytes(), point].concat())
        }
        _ => return fail(UNKNOWN),
    };
    let kind: Vec<u16> = kind.encode_utf16().chain([0]).collect();
    // Windows reicht den Fehler von `bcrypt` so weiter, wie er ist.
    match BCryptImportKeyPair(algorithm, 0, kind.as_ptr(), key, blob.as_ptr(), blob.len() as u32, 0) {
        0 => 1,
        status => fail(status),
    }
}
/// Wozu der Schlüssel laut Zertifikat da ist, als Bits. Steht nichts darin, gibt es 0 ohne Fehler.
#[bridge::export]
pub unsafe extern "system" fn CertGetIntendedKeyUsage(_encoding: u32, info: *const Word, usage: *mut u8, size: u32) -> i32 {
    let (count, list) = (info.add(INFO / W - 2).cast::<u32>().read(), info.add(INFO / W - 1).read());
    let found = CertFindExtension(c"2.5.29.15".as_ptr().cast(), count, list as *const Word);
    core::ptr::write_bytes(usage, 0, size as usize);
    if found == 0 {
        client::set_last_error(0);
        return 0;
    }
    let Some((_, bits)) = Der(bytes_of((found as *const Word).add(2))).take(BITS).and_then(<[u8]>::split_first) else { return fail(BAD_ENCODING) };
    core::ptr::copy_nonoverlapping(bits.as_ptr(), usage, bits.len().min(size as usize));
    1
}
/// Hat das zweite Zertifikat das erste unterschrieben? Anderes als Zertifikate prüfen wir hier noch nicht.
#[bridge::export]
pub unsafe extern "system" fn CryptVerifyCertificateSignatureEx(_provider: u64, _encoding: u32, subject_kind: u32, subject: u64, issuer_kind: u32, issuer: u64,
    flags: u32, _more: u64) -> i32 {
    const BLOB: u32 = 1;
    const CERTIFICATE: u32 = 2;
    const BAD_SIGNATURE: u32 = 0x8009_0006;
    let encoded = |context: u64| {
        let context = &*(context as *const Context);
        core::slice::from_raw_parts(context.encoded as *const u8, context.size as usize)
    };
    if flags != 0 || issuer_kind != CERTIFICATE {
        return fail(NOT_SUPPORTED);
    }
    if subject == 0 || issuer == 0 {
        return fail(INVALID);
    }
    let own = match subject_kind {
        BLOB => bytes_of(subject as *const Word),
        CERTIFICATE => encoded(subject),
        _ => return fail(NOT_SUPPORTED),
    };
    match (zert::Certificate::read(own), zert::Certificate::read(encoded(issuer))) {
        (Ok(own), Ok(issuer)) if own.is_signed_by(&issuer) => 1,
        (Ok(_), Ok(_)) => fail(BAD_SIGNATURE),
        _ => fail(BAD_ENCODING),
    }
}
