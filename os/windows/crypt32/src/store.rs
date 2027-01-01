// SPDX-License-Identifier: GPL-2.0-or-later
//! Speicher für Zertifikate. Alle leben nur im Speicher des Programms. „ROOT“ enthält am Anfang, wem NyuOS vertraut, die übrigen des Systems sind
//! leer. Dauerhaft etwas hinzufügen kann hier niemand: Wem das ganze System vertraut, entscheidet kein einzelnes Programm.
use crate::{cert::{bytes_of, issued, same_number, Body, Context}, fail, message, names, sys, BAD_ENCODING, INVALID, NOT_FOUND};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use base::text::slice;
use client::Mutex;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use nt::Word;

const ACCESS_DENIED: u32 = 5;
const NO_SUCH_FILE: u32 = 2;
const EXISTS: u32 = 0x8009_2005;

pub struct Store {
    users: AtomicU32,
    /// Gehört dem System und lässt sich darum nur lesen.
    is_system: bool,
    list: Mutex<Vec<Arc<Body>>>,
}
impl Store {
    pub fn new(list: impl IntoIterator<Item = Vec<u8>>, is_system: bool) -> u64 {
        let list = list.into_iter().filter_map(Body::new).collect();
        Box::into_raw(Box::new(Store { users: AtomicU32::new(1), is_system, list: Mutex::new(list) })) as u64
    }
    pub fn hold(&self) -> u64 {
        self.users.fetch_add(1, SeqCst);
        core::ptr::from_ref(self) as u64
    }
    pub unsafe fn release(handle: u64) {
        if (*(handle as *const Store)).users.fetch_sub(1, SeqCst) == 1 {
            drop(Box::from_raw(handle as *mut Store));
        }
    }
    pub unsafe fn of<'a>(handle: u64) -> Option<&'a Store> {
        (handle as *const Store).as_ref()
    }
    /// Alles darin
    pub unsafe fn all(handle: u64) -> Vec<Vec<u8>> {
        Self::of(handle).map_or_else(Vec::new, |store| store.list.lock().iter().map(|body| body.raw.clone()).collect())
    }
    /// Das nächste passende nach `last`, das dabei freigegeben wird
    unsafe fn next(&self, last: *mut Context, fits: impl Fn(&Context) -> bool) -> u64 {
        let list = self.list.lock().clone();
        let start = last.as_ref().map_or(0, |last| list.iter().position(|body| Arc::ptr_eq(body, &last.body)).map_or(list.len(), |at| at + 1));
        // Vielleicht hielt nur noch das den Speicher fest.
        let new = list.into_iter().skip(start).find_map(|body| {
            let new = Context::new(body, Some(self));
            fits(&*new).then_some(new).or_else(|| {
                Context::release(new);
                None
            })
        });
        if !last.is_null() {
            Context::release(last);
        }
        new.map_or_else(|| {
            fail(NOT_FOUND);
            0
        }, |new| new as u64)
    }
    /// `how`: CERT_STORE_ADD_*
    unsafe fn add(&self, body: Arc<Body>, how: u32, result: *mut u64) -> i32 {
        const NEW: u32 = 1;
        const EXISTING: u32 = 2;
        const ALWAYS: u32 = 4;
        if self.is_system {
            return fail(ACCESS_DENIED);
        }
        let mut list = self.list.lock();
        let found = list.iter().position(|one| one.raw == body.raw).filter(|_| how != ALWAYS);
        let body = match (found, how) {
            (Some(_), NEW) => return fail(EXISTS),
            (Some(at), EXISTING) => list[at].clone(),
            (Some(at), _) => {
                list[at] = body.clone();
                body
            }
            (None, _) => {
                list.push(body.clone());
                body
            }
        };
        drop(list);
        if !result.is_null() {
            result.write(Context::new(body, Some(self)) as u64);
        }
        1
    }
}

/// Was in den Speichern des Systems steht
fn system(name: &[u16], flags: u32) -> u64 {
    const OPEN_EXISTING: u32 = 0x4000;
    const KNOWN: [&str; 7] = ["MY", "CA", "AuthRoot", "Disallowed", "Trust", "TrustedPeople", "TrustedPublisher"];
    let is = |wanted: &str| name.len() == wanted.len() && name.iter().zip(wanted.bytes()).all(|(&a, b)| a < 128 && (a as u8).eq_ignore_ascii_case(&b));
    if is("ROOT") {
        return Store::new(sys::roots().iter().map(|root| root.raw().to_vec()), true);
    }
    if flags & OPEN_EXISTING != 0 && !KNOWN.iter().any(|known| is(known)) {
        fail(NO_SUCH_FILE);
        return 0;
    }
    Store::new([], true)
}
/// Der Anbieter ist eine kleine Zahl oder ihr Name.
#[bridge::export]
pub unsafe extern "system" fn CertOpenStore(provider: *const u8, _encoding: u32, _crypt: u64, flags: u32, about: *const u8) -> u64 {
    const NAMES: [(&[u8], u32); 9] = [(b"Memory", 2), (b"Message", 1), (b"PKCS7", 5), (b"File", 8), (b"System", 10), (b"SystemRegistry", 13), (b"Collection", 11),
        (b"Physical", 14), (b"Ldap", 16)];
    let number = if provider as u64 > 0xffff { NAMES.iter().find(|one| one.0.eq_ignore_ascii_case(slice(provider))).map_or(0, |one| one.1) } else { provider as u32 };
    match number {
        1 if !about.is_null() => Store::new(message::certificates(about as u64), false),
        // Eine Sammlung fremder Speicher ist hier einer, der sie beim Hinzufügen übernimmt.
        2 | 11 => Store::new([], false),
        5 | 6 if !about.is_null() => match message::read(bytes_of(about.cast())) {
            Some(message) => Store::new(message.certificates, false),
            None => {
                fail(BAD_ENCODING);
                0
            }
        },
        // Eine Datei mit Zertifikaten, nach PKCS #7 oder einzeln
        8 if !about.is_null() => match message::load(about.cast()) {
            Some(message::Content::Signed(message)) => Store::new(message.certificates, false),
            Some(message::Content::Certificate(raw)) => Store::new([raw], false),
            None => {
                fail(NO_SUCH_FILE);
                0
            }
        },
        9 | 12 if !about.is_null() => system(&slice(about).iter().map(|&c| c.into()).collect::<Vec<_>>(), flags),
        10 | 13 if !about.is_null() => system(slice(about.cast::<u16>()), flags),
        _ => {
            fail(if about.is_null() { INVALID } else { NO_SUCH_FILE });
            0
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn CertOpenSystemStoreW(_crypt: u64, name: *const u16) -> u64 {
    system(slice(name), 0)
}
#[bridge::export]
pub unsafe extern "system" fn CertOpenSystemStoreA(_crypt: u64, name: *const u8) -> u64 {
    system(&slice(name).iter().map(|&c| c.into()).collect::<Vec<_>>(), 0)
}
#[bridge::export]
pub unsafe extern "system" fn CertDuplicateStore(store: u64) -> u64 {
    Store::of(store).map_or(0, Store::hold)
}
#[bridge::export]
pub unsafe extern "system" fn CertCloseStore(store: u64, _flags: u32) -> i32 {
    if store != 0 {
        Store::release(store);
    }
    1
}
/// Abgleichen, sichern und auf Änderungen warten geht nur mit den Speichern des Systems. Dort ändert kein Programm etwas, darum ist nie etwas zu tun,
/// und ein Ereignis für Änderungen bleibt still.
#[bridge::export]
pub unsafe extern "system" fn CertControlStore(store: u64, _flags: u32, what: u32, _about: *const u8) -> i32 {
    const NOT_IMPLEMENTED: u32 = 120;
    // RESYNC, NOTIFY_CHANGE, COMMIT, AUTO_RESYNC, CANCEL_NOTIFY
    if (1..=5).contains(&what) && Store::of(store).is_some_and(|store| store.is_system) { 1 } else { fail(NOT_IMPLEMENTED) }
}
#[bridge::export]
pub unsafe extern "system" fn CertAddStoreToCollection(collection: u64, store: u64, _flags: u32, _priority: u32) -> i32 {
    let (Some(own), Some(other)) = (Store::of(collection), Store::of(store)) else { return 1 };
    let new = other.list.lock().clone();
    own.list.lock().extend(new);
    1
}
#[bridge::export]
pub unsafe extern "system" fn CertEnumCertificatesInStore(store: u64, last: *mut Context) -> u64 {
    match Store::of(store) {
        Some(store) => store.next(last, |_| true),
        None => {
            fail(INVALID);
            0
        }
    }
}
/// Listen gesperrter Zertifikate liegen in keinem Speicher. Ob eines gesperrt ist, fragen wir beim Aussteller.
#[bridge::export]
pub unsafe extern "system" fn CertEnumCRLsInStore(store: u64, _last: u64) -> u64 {
    fail(if Store::of(store).is_some() { NOT_FOUND } else { INVALID });
    0
}
#[bridge::export]
pub unsafe extern "system" fn CertAddEncodedCertificateToStore(store: u64, _encoding: u32, encoded: *const u8, size: u32, how: u32, result: *mut u64) -> i32 {
    let bytes = core::slice::from_raw_parts(encoded, size as usize);
    let Some(body) = Body::new(bytes.to_vec()) else { return fail(crate::trouble(bytes)) };
    match Store::of(store) {
        Some(store) => store.add(body, how, result),
        None => {
            if !result.is_null() {
                result.write(Context::new(body, None) as u64);
            }
            1
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn CertAddCertificateContextToStore(store: u64, context: *const Context, how: u32, result: *mut u64) -> i32 {
    match Store::of(store) {
        Some(store) => store.add((*context).body.copy(), how, result),
        None => {
            if !result.is_null() {
                result.write(Context::new((*context).body.copy(), None) as u64);
            }
            1
        }
    }
}
/// Gibt den Kontext immer frei.
#[bridge::export]
pub unsafe extern "system" fn CertDeleteCertificateFromStore(context: *mut Context) -> i32 {
    let result = match Store::of((*context).store()) {
        Some(store) if store.is_system => fail(ACCESS_DENIED),
        Some(store) => {
            store.list.lock().retain(|body| !Arc::ptr_eq(body, &(*context).body));
            1
        }
        None => 1,
    };
    Context::release(context);
    result
}

/// `how`: oben, was verglichen wird, unten, ob mit Inhaber (7) oder Aussteller (4)
#[bridge::export]
pub unsafe extern "system" fn CertFindCertificateInStore(store: u64, _encoding: u32, _flags: u32, how: u32, about: *const u8, last: *mut Context) -> u64 {
    const ANY: u32 = 0;
    let Some(store) = Store::of(store) else {
        fail(INVALID);
        return 0;
    };
    let what = how >> 16;
    if about.is_null() && ![ANY, 21].contains(&what) {
        // Ohne Text zählt jeder Name.
        return if matches!(what, 7 | 8) { store.next(last, |_| true) } else { store.next(last, |_| false) };
    }
    let whose = |context: &Context| if how & 0xffff == 4 { context.parts().issuer.to_vec() } else { context.parts().subject.to_vec() };
    let has = |context: &Context, property: u32| context.property(property).is_some_and(|found| found == bytes_of(about.cast()));
    let named = |wanted: Vec<u16>| {
        let lower = |text: &[u16]| text.iter().map(|&c| if c < 128 { u16::from((c as u8).to_ascii_lowercase()) } else { c }).collect::<Vec<_>>();
        let wanted = lower(&wanted);
        move |name: &[u8]| {
            let name = lower(&names::text(name, 1).encode_utf16().collect::<Vec<_>>());
            wanted.is_empty() || name.windows(wanted.len()).any(|part| part == wanted)
        }
    };
    match what {
        ANY => store.next(last, |_| true),
        1 => store.next(last, |context| has(context, 3)),
        4 => store.next(last, |context| has(context, 4)),
        14 => store.next(last, |context| has(context, 15)),
        15 => store.next(last, |context| has(context, 20)),
        18 => store.next(last, |context| has(context, 25)),
        22 => store.next(last, |context| has(context, 107)),
        2 => store.next(last, |context| whose(context) == bytes_of(about.cast())),
        5 => store.next(last, |context| context.property(about.cast::<u32>().read()).is_some()),
        6 => store.next(last, |context| names::same_key(context.parts().key, about.cast())),
        7 => {
            let fits = named(slice(about).iter().map(|&c| c.into()).collect());
            store.next(last, |context| fits(&whose(context)))
        }
        8 => {
            let fits = named(slice(about.cast::<u16>()).to_vec());
            store.next(last, |context| fits(&whose(context)))
        }
        11 => {
            let (issuer, serial) = issued(about.cast());
            store.next(last, |context| {
                let parts = context.parts();
                parts.issuer == issuer && same_number(&crate::cert::reversed(parts.serial), serial)
            })
        }
        // Wer hat dieses hier ausgestellt?
        12 => {
            let below = &*about.cast::<Context>();
            store.next(last, |context| context.parts().subject == below.parts().issuer)
        }
        13 => {
            let wanted = &*about.cast::<Context>();
            store.next(last, |context| context.body.raw == wanted.body.raw)
        }
        // Zertifikate mit einem dieser Zwecke. Eins ohne Angabe zählt nur auf Wunsch.
        10 => {
            let (count, list) = (about.cast::<u32>().read() as usize, about.cast::<Word>().add(1).read() as *const Word);
            let wanted: Vec<_> = (0..count).map(|n| slice(list.add(n).read() as *const u8)).collect();
            store.next(last, |context| match context.parts().purposes() {
                Some(own) => wanted.iter().all(|wanted| own.iter().any(|own| crate::layout::oid_text(own).as_bytes() == *wanted)),
                None => how & 1 != 0,
            })
        }
        // Eigene Schlüssel hat noch keins.
        21 => store.next(last, |_| false),
        _ => {
            if !last.is_null() {
                Context::release(last);
            }
            fail(INVALID);
            0
        }
    }
}
/// Das Zertifikat, dessen Aussteller und Nummer in diesem CERT_INFO stehen
#[bridge::export]
pub unsafe extern "system" fn CertGetSubjectCertificateFromStore(store: u64, encoding: u32, info: *const u8) -> u64 {
    CertFindCertificateInStore(store, encoding, 0, 11 << 16, info, core::ptr::null_mut())
}
/// Der Aussteller eines Zertifikats. Dieses hier prüft auch, ob er es wirklich war.
#[bridge::export]
pub unsafe extern "system" fn CertGetIssuerCertificateFromStore(store: u64, context: *const Context, last: *mut Context, flags: *mut u32) -> u64 {
    const SELF_SIGNED: u32 = 0x8009_2007;
    const TIME: u32 = 2;
    const SIGNATURE: u32 = 1;
    let own = &*context;
    let parts = own.parts();
    let wanted = core::mem::take(&mut *flags);
    if parts.issuer == parts.subject {
        if !last.is_null() {
            Context::release(last);
        }
        fail(SELF_SIGNED);
        return 0;
    }
    let found = CertFindCertificateInStore(store, 1, 0, 12 << 16, context.cast(), last);
    if found != 0 {
        let issuer = &*(found as *const Context);
        if wanted & SIGNATURE != 0 && !crate::chain::is_signed(&own.body.raw, &issuer.body.raw) {
            *flags |= SIGNATURE;
        }
        if wanted & TIME != 0 && !(parts.from..=parts.until).contains(&sys::now()) {
            *flags |= TIME;
        }
    }
    found
}
