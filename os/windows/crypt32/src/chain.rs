// SPDX-License-Identifier: GPL-2.0-or-later
//! Ketten von Zertifikaten bis zu einem, dem NyuOS vertraut, und was daran nicht stimmt
use crate::{cert::{Body, Context, Parts}, fail, layout::oid_text, names, store::Store, sys, INVALID, NOT_SUPPORTED};
use alloc::{boxed::Box, string::String, vec::Vec};
use base::text::slice;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use krypto::hash::{Hash, Sha256};
use nt::Word;
use zert::{revoked::State, Certificate, Fault};

const OUT_OF_TIME: u32 = 1;
const REVOKED: u32 = 4;
const BAD_SIGNATURE: u32 = 8;
const WRONG_USAGE: u32 = 0x10;
const UNTRUSTED_ROOT: u32 = 0x20;
const REVOCATION_UNKNOWN: u32 = 0x40;
const BAD_LIMITS: u32 = 0x400;
const PARTIAL: u32 = 0x1_0000;
const BAD_BASICS: u32 = 0x8009_6019;
const REVOCATION_OFFLINE: u32 = 0x100_0000;
const DISTRUSTED: u32 = 0x400_0000;

/// CERT_CHAIN_ELEMENT
#[repr(C)]
struct Element {
    size: u32,
    context: Word,
    error: u32,
    info: u32,
    revocation: Word,
    issuance: Word,
    application: Word,
    text: Word,
}
/// CERT_SIMPLE_CHAIN
#[repr(C)]
struct Simple {
    size: u32,
    error: u32,
    info: u32,
    count: u32,
    elements: Word,
    list: Word,
    has_freshness: i32,
    freshness: u32,
}
/// CERT_CHAIN_CONTEXT, dahinter unser Teil
#[repr(C)]
pub struct Chain {
    size: u32,
    pub error: u32,
    info: u32,
    count: u32,
    chains: Word,
    lower_count: u32,
    lower: Word,
    has_freshness: i32,
    freshness: u32,
    flags: u32,
    id: [u32; 4],
    users: AtomicU32,
    chain: Word,
    simple: Simple,
    pointers: Vec<Word>,
    elements: Vec<Element>,
}
const SIZE: u32 = core::mem::offset_of!(Chain, users) as u32;
impl Chain {
    /// `path`: vom eigenen Zertifikat nach oben. `each` gehört zu einzelnen davon und zählt auch für alle zusammen.
    pub fn new(path: &[Vec<u8>], error: u32, each: &[u32]) -> *mut Self {
        const PREFERRED: u32 = 0x100;
        const KEY_MATCH: u32 = 2;
        const NAME_MATCH: u32 = 4;
        const SELF_SIGNED: u32 = 8;
        let last = path.len().saturating_sub(1);
        let elements: Vec<Element> = path.iter().enumerate().filter_map(|(n, raw)| {
            let is_own_issuer = Parts::read(raw).is_some_and(|parts| parts.issuer == parts.subject);
            // Fehler am Ende der Kette gehören zum letzten, alle anderen zum ersten.
            let own = if n == last { error & (UNTRUSTED_ROOT | PARTIAL) } else { 0 } | if n == 0 { error & !(UNTRUSTED_ROOT | PARTIAL) } else { 0 } | each.get(n).unwrap_or(&0);
            Some(Element { size: size_of::<Element>() as u32, context: Context::new(Body::new(raw.clone())?, None) as Word, error: own,
                info: PREFERRED | if is_own_issuer { SELF_SIGNED | NAME_MATCH } else { KEY_MATCH }, revocation: 0, issuance: 0, application: 0, text: 0 })
        }).collect();
        let error = each.iter().fold(error, |all, one| all | one);
        let pointers = elements.iter().map(|element| core::ptr::from_ref(element) as Word).collect::<Vec<_>>();
        let simple = Simple { size: size_of::<Simple>() as u32, error, info: PREFERRED, count: elements.len() as u32, elements: pointers.as_ptr() as Word, list: 0,
            has_freshness: 0, freshness: 0 };
        let new = Box::into_raw(Box::new(Chain { size: SIZE, error, info: PREFERRED, count: 1, chains: 0, lower_count: 0, lower: 0, has_freshness: 0, freshness: 0, flags: 0,
            id: [0; 4], users: AtomicU32::new(1), chain: 0, simple, pointers, elements }));
        // Die Zeiger auf sich selbst stehen erst fest, wenn alles an seinem Platz liegt.
        unsafe {
            (*new).chain = &raw const (*new).simple as Word;
            (*new).chains = &raw const (*new).chain as Word;
        }
        new
    }
    pub fn elements(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.pointers.iter().zip(&self.elements).map(|(&element, one)| (element as u64, one.context as u64))
    }
    pub unsafe fn release(this: *mut Self) {
        if (*this).users.fetch_sub(1, SeqCst) == 1 {
            for element in &Box::from_raw(this).elements {
                Context::release(element.context as *mut Context);
            }
        }
    }
    fn own(&self) -> Option<&Context> {
        self.elements.first().map(|element| unsafe { &*(element.context as *const Context) })
    }
}
/// Fehler einer Kette in der Schreibweise von Windows
pub fn errors(faults: &[Fault], path: &[Vec<u8>]) -> u32 {
    let ends_with_root = path.last().and_then(|raw| Parts::read(raw)).is_some_and(|parts| parts.issuer == parts.subject);
    faults.iter().fold(0, |sum, fault| sum | match fault {
        Fault::Unknown => if ends_with_root { UNTRUSTED_ROOT } else { PARTIAL },
        Fault::Expired | Fault::Early => OUT_OF_TIME,
        Fault::Purpose => WRONG_USAGE,
        Fault::Forbidden => BAD_LIMITS,
        Fault::Broken => BAD_SIGNATURE,
        Fault::Name => 0,
        Fault::Revoked => REVOKED,
        Fault::Blocked => DISTRUSTED,
    })
}
/// Was auf diesem Weg zurückgezogen ist, für jedes Zertifikat außer dem letzten. `then` ist die bestätigte Zeit einer Unterschrift.
pub fn revoked(path: &[Vec<u8>], cached: bool, then: Option<u64>) -> Vec<u32> {
    secure::revoked(path, cached).into_iter().map(|state| match state {
        State::Good => 0,
        State::Revoked(since) if then.is_some_and(|then| then < since) => 0,
        State::Revoked(_) => REVOKED,
        State::Unnamed => REVOCATION_UNKNOWN,
        State::Offline => REVOCATION_UNKNOWN | REVOCATION_OFFLINE,
    }).collect()
}
/// Hat der zweite den ersten unterschrieben?
pub fn is_signed(own: &[u8], issuer: &[u8]) -> bool {
    Certificate::read(own).is_ok_and(|own| Certificate::read(issuer).is_ok_and(|issuer| own.is_signed_by(&issuer)))
}
/// `1.3.6` als Bytes
fn oid(text: &[u8]) -> Option<Vec<u8>> {
    let mut numbers = text.split(|&c| c == b'.').map(|part| core::str::from_utf8(part).ok()?.parse::<u32>().ok());
    let first = numbers.next()??.checked_mul(40)?.checked_add(numbers.next()??)?;
    let mut bytes = Vec::new();
    for number in core::iter::once(Some(first)).chain(numbers) {
        let number = number?;
        let parts = (1..5).rev().filter(|n| number >> (7 * n) != 0).map(|n| (number >> (7 * n)) as u8 | 0x80);
        bytes.extend(parts);
        bytes.push(number as u8 & 0x7f);
    }
    Some(bytes)
}

/// Das übliche Vorgehen von Windows genügt. Eigene Regeln, etwa andere Stammzertifikate, versteht das hier nicht.
#[bridge::export]
pub unsafe extern "system" fn CertCreateCertificateChainEngine(_rules: *const u8, engine: *mut u64) -> i32 {
    engine.write(0);
    fail(NOT_SUPPORTED)
}
#[bridge::export]
pub unsafe extern "system" fn CertFreeCertificateChainEngine(_engine: u64) {}
#[bridge::export]
pub unsafe extern "system" fn CertGetCertificateChain(_engine: u64, context: *const Context, time: *const [u32; 2], more: u64, wishes: *const Word, flags: u32, _reserved: u64,
    result: *mut u64) -> i32 {
    const OF_OWN: u32 = 0x1000_0000;
    const OF_ALL: u32 = 0x6000_0000;
    const ONLY_KNOWN: u32 = 0x8000_0000;
    const ANY_OF_THEM: u32 = 1;
    let Some(own) = context.as_ref().filter(|_| !result.is_null()) else { return fail(INVALID) };
    let now = if time.is_null() { sys::now() } else { sys::seconds(time.cast::<u64>().read_unaligned()) };
    let given = [Store::all(more), Store::all(own.store())].concat();
    // CERT_CHAIN_PARA: Größe, dann ob einer der Zwecke genügt oder alle nötig sind, Anzahl und Kennungen
    let (any, wanted) = if wishes.is_null() { (false, Vec::new()) } else {
        let (count, list) = (wishes.add(2).cast::<u32>().read() as usize, wishes.add(3).read() as *const Word);
        (wishes.add(1).cast::<u32>().read() == ANY_OF_THEM, (0..count).map(|n| oid(slice(list.add(n).read() as *const u8)).unwrap_or_default()).collect())
    };
    let roots = sys::roots();
    let raw = &own.body.raw;
    let (path, error) = match Certificate::read(raw) {
        Ok(certificate) => {
            let trace = |purpose: Option<&[u8]>| zert::describe(certificate, &given, &roots, purpose, now);
            let mut all: Vec<_> = wanted.iter().map(|purpose| trace(Some(purpose))).collect();
            if all.is_empty() {
                all.push(trace(None));
            }
            // Bei „einer genügt“ zählt der beste, sonst alles, was an irgendeinem nicht stimmt.
            all.sort_by_key(|one| if any { one.faults.len() } else { usize::MAX - one.faults.len() });
            let count = if any { 1 } else { all.len() };
            let error = all[..count].iter().fold(0, |sum, one| sum | errors(&one.faults, &one.path));
            (all.swap_remove(0).path, error)
        }
        // Damit können wir nichts anfangen, also führt von hier auch kein Weg weiter.
        Err(_) => (alloc::vec![raw.clone()], PARTIAL),
    };
    let mut each = Vec::new();
    if flags & (OF_OWN | OF_ALL) != 0 {
        // Bürgt niemand dafür, lässt sich auch niemand fragen.
        each = if error & (UNTRUSTED_ROOT | PARTIAL) == 0 { revoked(&path, flags & ONLY_KNOWN != 0, None) } else { alloc::vec![REVOCATION_UNKNOWN | REVOCATION_OFFLINE] };
        each.truncate(if flags & OF_ALL != 0 { usize::MAX } else { 1 });
    }
    result.write(Chain::new(&path, error, &each) as u64);
    1
}
#[bridge::export]
pub unsafe extern "system" fn CertDuplicateCertificateChain(chain: *const Chain) -> u64 {
    if let Some(chain) = chain.as_ref() {
        chain.users.fetch_add(1, SeqCst);
    }
    chain as u64
}
#[bridge::export]
pub unsafe extern "system" fn CertFreeCertificateChain(chain: *mut Chain) {
    if !chain.is_null() {
        Chain::release(chain);
    }
}
/// Was der Fehler dieser Kette für jemanden heißt, der nur eine Antwort will
pub fn verdict(error: u32) -> u32 {
    const TABLE: [(u32, u32); 10] = [(DISTRUSTED, 0x800b_0111), (BAD_SIGNATURE, 0x8009_6004), (REVOKED, 0x8009_2010), (UNTRUSTED_ROOT, 0x800b_0109), (PARTIAL, 0x800b_010a), (OUT_OF_TIME, 0x800b_0101), (WRONG_USAGE, 0x800b_0110),
        (BAD_LIMITS, BAD_BASICS), (REVOCATION_OFFLINE, 0x8009_2013), (REVOCATION_UNKNOWN, 0x8009_2012)];
    TABLE.iter().find(|one| error & one.0 != 0).map_or(0, |one| one.1)
}
/// SHA-256 der Schlüssel, die bei Windows als die von Microsoft gelten, an echtem Windows gemessen
const MICROSOFT: [[u8; 32]; 6] = [
    // Root Authority, 1997
    [0xee, 0x09, 0xb0, 0x7a, 0x85, 0xe8, 0xf2, 0x4a, 0x01, 0xef, 0x63, 0x1a, 0xe6, 0x71, 0xfe, 0xf8, 0xde, 0xa8, 0x01, 0x5a, 0x09, 0xa7, 0x15, 0xe6, 0xa6, 0x73, 0x90, 0x11, 0x90, 0x92, 0xb8, 0x16],
    // Root Certificate Authority, 2001
    [0x60, 0xbd, 0xed, 0x75, 0xc5, 0xfd, 0x11, 0x90, 0x10, 0xd6, 0x83, 0x2f, 0x76, 0xde, 0xfc, 0x39, 0x34, 0x73, 0xd7, 0xa0, 0xce, 0x64, 0xfb, 0xd6, 0x8d, 0xab, 0xa2, 0x9b, 0xfd, 0x0b, 0x2f, 0x7c],
    // Root Certificate Authority 2010
    [0x12, 0xeb, 0x31, 0xfd, 0xc8, 0x92, 0x49, 0xa0, 0xeb, 0x67, 0xeb, 0x65, 0xc2, 0x97, 0x7d, 0xbe, 0x2a, 0xd9, 0x6a, 0x90, 0x9c, 0xcb, 0xd1, 0x80, 0xf7, 0xe2, 0xe1, 0x6b, 0x27, 0x82, 0xca, 0xee],
    // Time Stamp Root Certificate Authority 2014
    [0x29, 0x94, 0x70, 0xb8, 0xbb, 0x26, 0x78, 0x78, 0x0c, 0xf0, 0x20, 0xa3, 0x32, 0x2f, 0x69, 0xb4, 0x0a, 0x11, 0x62, 0x24, 0x05, 0x71, 0xaf, 0xd5, 0x3a, 0x80, 0x5b, 0x9b, 0x03, 0xf2, 0xeb, 0x5d],
    // ECC Product Root Certificate Authority 2018
    [0x9a, 0xb5, 0xe4, 0xc6, 0x11, 0x55, 0xa9, 0x39, 0x6e, 0xa1, 0xc8, 0xbf, 0x48, 0x29, 0xd3, 0xe1, 0x08, 0x53, 0x52, 0x57, 0xb7, 0x1b, 0xe3, 0x80, 0x97, 0x21, 0x62, 0x32, 0x0f, 0xfb, 0x13, 0x3b],
    // ECC TS Root Certificate Authority 2018
    [0x8b, 0x24, 0xff, 0x56, 0x20, 0xc8, 0x19, 0x1f, 0xd9, 0x6d, 0x52, 0xec, 0xb6, 0xb6, 0x0c, 0x55, 0xe8, 0x2b, 0xa8, 0x49, 0x04, 0x3f, 0xea, 0x27, 0x39, 0x27, 0xdb, 0xf4, 0x35, 0x53, 0xe6, 0x59],
];
/// Root Certificate Authority 2011, der für Programme, die nicht zu Windows gehören
const MICROSOFT_PROGRAMS: [u8; 32] =
    [0x4a, 0xbb, 0x05, 0x94, 0xd3, 0x03, 0xef, 0x70, 0x77, 0x13, 0x88, 0x34, 0xab, 0x31, 0x5e, 0x94, 0x1e, 0x96, 0x30, 0x93, 0xe0, 0x5b, 0x4b, 0x14, 0xaf, 0x5d, 0xcb, 0x52, 0x77, 0x12, 0xc0, 0x0a];
/// Endet die Kette bei Microsoft? Alles andere prüfen die anderen Regeln.
fn microsoft(chain: &Chain, wishes: u32) -> u32 {
    const TEST_ROOTS: u32 = 0x1_0000;
    const PROGRAMS: u32 = 0x2_0000;
    let Some(root) = chain.elements.last().map(|element| unsafe { &*(element.context as *const Context) }) else { return 0x800b_0109 };
    let key = Sha256::of(&[root.parts().key_bits()]);
    // Die Wurzeln für Versuche hat hier niemand.
    let is_known = match wishes & (TEST_ROOTS | PROGRAMS) {
        PROGRAMS => key == MICROSOFT_PROGRAMS,
        0 | TEST_ROOTS => MICROSOFT.contains(&key),
        _ => return 0x8007_0057,
    };
    if is_known { 0 } else { 0x800b_0109 }
}
/// Entscheidet, ob eine Kette für diesen Zweck genügt. Die Antwort steht in `status`, das Ergebnis sagt nur, ob es die Regel gibt.
#[bridge::export]
pub unsafe extern "system" fn CertVerifyCertificateChainPolicy(policy: *const u8, chain: *const Chain, wishes: *const u32, status: *mut u32) -> i32 {
    const SERVERS: u64 = 4;
    const NO_NAME_CHECK: u32 = 0x40;
    const WRONG_NAME: u32 = 0x800b_010f;
    const WRONG_ROLE: u32 = 0x800b_0103;
    const NOT_THERE: u32 = 2;
    const OF_MICROSOFT: u64 = 7;
    let policy = policy as u64;
    if policy == OF_MICROSOFT {
        let chain = &*chain;
        let result = microsoft(chain, if wishes.is_null() { 0 } else { wishes.add(1).read() });
        let last = if result == 0x800b_0109 { chain.elements.len() as u32 - 1 } else { 0 };
        for (n, value) in [result, 0, last].into_iter().enumerate() {
            status.add(1 + n).write(value);
        }
        return 1;
    }
    if !(1..=SERVERS + 1).contains(&policy) {
        return fail(NOT_THERE);
    }
    let chain = &*chain;
    let mut ignore = if wishes.is_null() { 0 } else { wishes.add(1).read() };
    let more = if wishes.is_null() { 0 } else { wishes.cast::<Word>().add(if size_of::<Word>() == 8 { 1 } else { 2 }).read() as u64 };
    let mut error = chain.error;
    let mut name = None;
    if policy == SERVERS && more != 0 {
        // HTTPSPolicyCallbackData: Größe, Seite, Ausnahmen, Name
        const SERVER: u32 = 2;
        let wishes = more as *const u32;
        let except = wishes.add(2).read();
        if except & 0x80 != 0 {
            error &= !REVOKED;
        }
        for (bit, same) in [(0x80, 0xf00), (0x100, 0x10), (0x200, 0x20), (0x1000, NO_NAME_CHECK), (0x2000, 7)] {
            if except & bit != 0 {
                ignore |= same;
            }
        }
        let text = wishes.cast::<Word>().add(if size_of::<Word>() == 8 { 2 } else { 3 }).read() as *const u16;
        name = (wishes.add(1).read() == SERVER && !text.is_null()).then(|| String::from_utf16_lossy(slice(text)));
    }
    for (bits, what) in [(7, OUT_OF_TIME), (8, BAD_LIMITS), (0x10, UNTRUSTED_ROOT | PARTIAL), (0x20, WRONG_USAGE), (0xf00, REVOCATION_UNKNOWN | REVOCATION_OFFLINE)] {
        if ignore & bits != 0 {
            error &= !what;
        }
    }
    // Ob Aussteller und nur sie andere ausstellen, prüft die letzte Regel für sich allein.
    let mut result = verdict(if policy == SERVERS + 1 { error & BAD_LIMITS } else { error });
    if policy == SERVERS && result == BAD_BASICS {
        result = WRONG_ROLE;
    }
    let is_named = |name: &str| chain.own().is_some_and(|own| {
        let name = name.trim_end_matches('.');
        // Steht nirgends, für welche Rechner es gilt, zählt bei Windows noch der eigene Name.
        match own.parts().extension(&[0x55, 0x1d, 17]) {
            Some(_) => Certificate::read(&own.body.raw).is_ok_and(|own| own.is_named(name)),
            None => names::common(own.parts().subject).is_some_and(|own| {
                let rest = |name: &str| name.split_once('.').map(|(_, rest)| String::from(rest));
                own.eq_ignore_ascii_case(name) || own.strip_prefix("*.").zip(rest(name)).is_some_and(|(own, name)| own.contains('.') && own.eq_ignore_ascii_case(&name))
            }),
        }
    });
    if result == 0 && ignore & NO_NAME_CHECK == 0 && name.is_some_and(|name| !is_named(&name)) {
        result = WRONG_NAME;
    }
    // CERT_CHAIN_POLICY_STATUS: Größe, Fehler, welche Kette, welches Glied
    let last = chain.elements.len() as u32 - 1;
    let place = match result {
        0 => [u32::MAX; 2],
        0x800b_0109 | 0x800b_010a => [0, last],
        _ => [0, 0],
    };
    for (n, value) in [result, place[0], place[1]].into_iter().enumerate() {
        status.add(1 + n).write(value);
    }
    1
}
/// Wofür alle diese Zertifikate zusammen gelten. Minus eins heißt: für alles.
#[bridge::export]
pub unsafe extern "system" fn CertGetValidUsages(count: u32, contexts: *const Word, usages: *mut i32, texts: *mut u8, size: *mut u32) -> i32 {
    let mut common: Option<Vec<Vec<u8>>> = None;
    for n in 0..count as usize {
        let own = (*(contexts.add(n).read() as *const Context)).parts().purposes().map(|list| list.into_iter().map(<[u8]>::to_vec).collect::<Vec<_>>());
        common = match (common, own) {
            (Some(common), Some(own)) => Some(common.into_iter().filter(|one| own.contains(one)).collect()),
            (common, own) => common.or(own),
        };
    }
    usages.write(common.as_ref().map_or(-1, |list| list.len() as i32));
    let list = common.unwrap_or_default();
    crate::layout::give(texts, size, |out| {
        let table = out.space(list.len() * crate::layout::W);
        for (n, one) in list.iter().enumerate() {
            let place = out.raw(&[oid_text(one).as_bytes(), &[0]].concat());
            out.pointer(table + n * crate::layout::W, place);
        }
    })
}
