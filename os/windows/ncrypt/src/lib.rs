// SPDX-License-Identifier: GPL-2.0-or-later
//! `ncrypt`: Schlüssel, die das System für ein Programm aufhebt. Browser und Mailprogramme legen darin ihre geheimen Schlüssel ab, ohne sie
//! selbst zu sehen. Gerechnet wird in `bcrypt`, gespeichert verschlossen mit dem Schlüssel des Kontos. Verhalten nach der Doku von
//! Microsoft, gemessen an echtem Windows.
//!
//! Es gibt nur den Anbieter in Software. Schlüssel in einem Sicherheitschip und auf Karten fehlen noch, das Öffnen sagt das.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod engine;
mod files;
mod key;
mod numbers;
mod pkcs8;

use alloc::{boxed::Box, string::String, sync::Arc, vec, vec::Vec};
use client::{ntdll::*, Mutex};
use core::ptr::{null, null_mut};
use engine::{check, Agreed};
use key::{as_bytes, Curve, Key, Place, Way, ALGORITHMS};
use krypto::Secret;

/// Die Fehler heißen in `winerror.h` NTE_…
const BAD_DATA: u32 = 0x8009_0005;
const BAD_SIGNATURE: u32 = 0x8009_0006;
const WRONG_WAY: u32 = 0x8009_0008;
const BAD_FLAGS: u32 = 0x8009_0009;
const WRONG_KIND: u32 = 0x8009_000a;
const OTHER_STATE: u32 = 0x8009_000b;
const NO_KEY: u32 = 0x8009_000d;
const NO_MEMORY: u32 = 0x8009_000e;
const EXISTS: u32 = 0x8009_000f;
const NOT_ALLOWED: u32 = 0x8009_0010;
const NO_VALUE: u32 = 0x8009_0011;
const NOT_THERE: u32 = 0x8009_0016;
const INTERNAL: u32 = 0x8009_0020;
const WRONG_HANDLE: u32 = 0x8009_0026;
const INVALID: u32 = 0x8009_0027;
const TOO_SMALL: u32 = 0x8009_0028;
const NOT_SUPPORTED: u32 = 0x8009_0029;
const NO_MORE: u32 = 0x8009_002a;
/// CRYPT_E_BAD_ENCODE
const BAD_ENCODING: u32 = 0x8009_2002;
/// Diese drei kommen unter Windows vom Weg zum Dienst dahinter: kein Zeiger, kein Puffer, und den Anbieter gibt es nicht.
const NO_POINTER: u32 = 0x8007_06f4;
const NO_BUFFER: u32 = 0x8007_06f7;
const NO_PROVIDER: u32 = 0xc000_0225;
/// STATUS_INVALID_BUFFER_SIZE, das reicht Windows so weiter.
const BAD_LENGTH: u32 = 0xc000_0206;

const MACHINE: u32 = 0x20;
const SILENT: u32 = 0x40;
const OVERWRITE: u32 = 0x80;
const NOT_YET: u32 = 0x400;
const PERSIST: u32 = 0x8000_0000;
const NO_CHECK: u32 = 8;
const PROVIDER: &str = "Microsoft Software Key Storage Provider";
/// Länger darf ein Name nicht sein.
const LONGEST: usize = 260;

enum Kind {
    Provider,
    Key(Box<Mutex<Key>>),
    Agreed(Agreed),
}
struct Thing {
    mark: u32,
    kind: Kind,
}
const MARK: u32 = u32::from_le_bytes(*b"nyNC");

unsafe fn hand_out(kind: Kind, handle: *mut u64) {
    handle.write(Box::into_raw(Box::new(Thing { mark: MARK, kind })) as usize as u64);
}
unsafe fn get<'a>(handle: u64) -> Result<&'a Kind, u32> {
    let place = handle as usize as *const Thing;
    if handle < 0x1_0000 || !place.is_aligned() || (*place).mark != MARK {
        return Err(WRONG_HANDLE);
    }
    Ok(&(*place).kind)
}
unsafe fn key<'a>(handle: u64) -> Result<&'a Mutex<Key>, u32> {
    if let Kind::Key(key) = get(handle)? { Ok(key) } else { Err(WRONG_HANDLE) }
}
unsafe fn provider(handle: u64) -> Result<(), u32> {
    if let Kind::Provider = get(handle)? { Ok(()) } else { Err(WRONG_HANDLE) }
}
fn code(result: Result<(), u32>) -> u32 {
    result.err().unwrap_or(0)
}
fn allow(flags: u32, known: u32) -> Result<(), u32> {
    if flags & !known == 0 { Ok(()) } else { Err(BAD_FLAGS) }
}
/// Ein Name vom Programm. Länger als erlaubt ist er ungültig.
unsafe fn text(name: *const u16) -> Result<String, u32> {
    if name.is_null() {
        return Err(NO_POINTER);
    }
    let length = (0..=LONGEST).find(|&at| name.add(at).read_unaligned() == 0).ok_or(INVALID)?;
    Ok(char::decode_utf16((0..length).map(|at| name.add(at).read_unaligned())).map(|letter| letter.unwrap_or('?')).collect())
}
unsafe fn bytes<'a>(start: *const u8, length: u32) -> &'a [u8] {
    if start.is_null() || length == 0 { &[] } else { core::slice::from_raw_parts(start, length as usize) }
}
/// Schreibt eine Antwort. Ohne Puffer kommt nur die Länge.
unsafe fn give(answer: &[u8], target: *mut u8, room: u32, needed: *mut u32) -> Result<(), u32> {
    needed.write(answer.len() as u32);
    if target.is_null() {
        return Ok(());
    }
    if (room as usize) < answer.len() {
        return Err(TOO_SMALL);
    }
    core::ptr::copy_nonoverlapping(answer.as_ptr(), target, answer.len());
    Ok(())
}

/// Ein Block, den das Programm mit `NCryptFreeBuffer` freigibt: erst die Struktur, dahinter ihre Texte
unsafe fn block<T>(count: usize, texts: &[&str], fill: impl FnOnce(&mut [T], &[*const u16])) -> Result<*mut T, u32> {
    let head = count * size_of::<T>();
    let whole: Vec<u16> = texts.iter().flat_map(|text| text.encode_utf16().chain([0])).collect();
    let place = RtlAllocateHeap(client::heap(), 8, head + 2 * whole.len());
    if place.is_null() {
        return Err(NO_MEMORY);
    }
    let start = place.add(head).cast::<u16>();
    start.copy_from_nonoverlapping(whole.as_ptr(), whole.len());
    let mut at = 0;
    let places: Vec<*const u16> = texts.iter().map(|text| {
        let own = start.add(at).cast_const();
        at += text.encode_utf16().count() + 1;
        own
    }).collect();
    fill(core::slice::from_raw_parts_mut(place.cast(), count), &places);
    Ok(place.cast())
}

#[bridge::export]
pub unsafe extern "system" fn NCryptOpenStorageProvider(out: *mut u64, name: *const u16, flags: u32) -> u32 {
    code((|| {
        if out.is_null() {
            return Err(INVALID);
        }
        allow(flags, SILENT)?;
        if !name.is_null() && !["", PROVIDER].iter().any(|own| text(name).is_ok_and(|name| name.eq_ignore_ascii_case(own))) {
            return Err(NO_PROVIDER);
        }
        hand_out(Kind::Provider, out);
        Ok(())
    })())
}
/// NCryptAlgorithmName
#[repr(C)]
pub struct Listed {
    name: *const u16,
    class: u32,
    operations: u32,
    flags: u32,
}
#[bridge::export]
pub unsafe extern "system" fn NCryptEnumAlgorithms(own: u64, operations: u32, count: *mut u32, list: *mut *mut Listed, flags: u32) -> u32 {
    code((|| {
        provider(own)?;
        if count.is_null() || list.is_null() {
            return Err(INVALID);
        }
        allow(flags, SILENT)?;
        let fitting: Vec<_> = ALGORITHMS.iter().filter(|one| operations == 0 || one.operations & operations != 0).collect();
        if fitting.is_empty() {
            return Err(NOT_SUPPORTED);
        }
        let names: Vec<&str> = fitting.iter().map(|one| one.name).collect();
        list.write(block(names.len(), &names, |rows, names| for ((row, one), &name) in rows.iter_mut().zip(&fitting).zip(names) {
            *row = Listed { name, class: one.class, operations: one.operations, flags: 0 };
        })?);
        count.write(names.len() as u32);
        Ok(())
    })())
}
/// NCryptProviderName
#[repr(C)]
pub struct Provided {
    name: *const u16,
    about: *const u16,
}
#[bridge::export]
pub unsafe extern "system" fn NCryptEnumStorageProviders(count: *mut u32, list: *mut *mut Provided, flags: u32) -> u32 {
    code((|| {
        if count.is_null() || list.is_null() {
            return Err(INVALID);
        }
        allow(flags, SILENT)?;
        list.write(block(1, &[PROVIDER, ""], |rows, texts| rows[0] = Provided { name: texts[0], about: texts[1] })?);
        count.write(1);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptIsAlgSupported(own: u64, name: *const u16, flags: u32) -> u32 {
    code((|| {
        provider(own)?;
        let name = text(name)?;
        allow(flags, SILENT)?;
        key::named(&name).map(|_| ()).ok_or(NOT_SUPPORTED)
    })())
}
/// NCryptKeyName
#[repr(C)]
pub struct Named {
    name: *const u16,
    algorithm: *const u16,
    old_kind: u32,
    flags: u32,
}
/// Zwischen zwei Aufrufen: an welcher Stelle es weitergeht. Die Namen stehen dahinter, damit gelöschte die Zählung nicht verschieben.
#[repr(C)]
pub struct Search {
    next: u32,
    count: u32,
    texts: *const u16,
}
#[bridge::export]
pub unsafe extern "system" fn NCryptEnumKeys(own: u64, _scope: *const u16, found: *mut *mut Named, state: *mut *mut Search, flags: u32) -> u32 {
    code((|| {
        provider(own)?;
        if found.is_null() || state.is_null() {
            return Err(INVALID);
        }
        allow(flags, SILENT | MACHINE)?;
        let machine = flags & MACHINE != 0;
        if (*state).is_null() {
            let keys: Vec<(String, &str)> = files::all(machine).into_iter().filter_map(|(name, content)| {
                let key = Key::read(name.clone(), machine, &content)?;
                Some((name, key.algorithm.name))
            }).collect();
            let texts: Vec<&str> = keys.iter().flat_map(|(name, algorithm)| [name.as_str(), *algorithm]).collect();
            state.write(block(1, &texts, |rows, places| {
                rows[0] = Search { next: 0, count: keys.len() as u32, texts: places.first().copied().unwrap_or(null()) };
            })?);
        }
        let search = &mut **state;
        if search.next >= search.count {
            return Err(NO_MORE);
        }
        let mut place = search.texts;
        let mut next = || {
            let length = (0..).take_while(|&at| *place.add(at) != 0).count();
            let text = String::from_utf16_lossy(core::slice::from_raw_parts(place, length));
            place = place.add(length + 1);
            text
        };
        (0..2 * search.next).for_each(|_| drop(next()));
        let (name, algorithm) = (next(), next());
        found.write(block(1, &[&name, &algorithm], |rows, texts| {
            rows[0] = Named { name: texts[0], algorithm: texts[1], old_kind: 0, flags: flags & MACHINE };
        })?);
        search.next += 1;
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptFreeBuffer(block: *mut u8) -> u32 {
    files::free(block);
    0
}

#[bridge::export]
pub unsafe extern "system" fn NCryptOpenKey(own: u64, out: *mut u64, name: *const u16, _old_kind: u32, flags: u32) -> u32 {
    code((|| {
        provider(own)?;
        if out.is_null() {
            return Err(INVALID);
        }
        let name = text(name)?;
        allow(flags, SILENT | MACHINE)?;
        if name.is_empty() {
            return Err(NOT_THERE);
        }
        let key = Key::load(&name, flags & MACHINE != 0)?;
        hand_out(Kind::Key(Box::new(Mutex::new(key))), out);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptCreatePersistedKey(own: u64, out: *mut u64, algorithm: *const u16, name: *const u16, _old_kind: u32, flags: u32) -> u32 {
    code((|| {
        provider(own)?;
        if out.is_null() {
            return Err(INVALID);
        }
        let algorithm = text(algorithm)?;
        allow(flags, SILENT | MACHINE | OVERWRITE)?;
        let algorithm = key::named(&algorithm).ok_or(NOT_SUPPORTED)?;
        let place = if name.is_null() { None } else { place(&text(name)?, flags)? };
        hand_out(Kind::Key(Box::new(Mutex::new(Key::new(algorithm, place)))), out);
        Ok(())
    })())
}
/// Wo ein Schlüssel hinsoll. Ohne Namen bleibt er nur, solange das Programm ihn offen hat.
fn place(name: &str, flags: u32) -> Result<Option<Place>, u32> {
    let (machine, replace) = (flags & MACHINE != 0, flags & OVERWRITE != 0);
    if name.is_empty() {
        return Ok(None);
    }
    if !replace && files::exists(name, machine)? {
        return Err(EXISTS);
    }
    Ok(Some(Place { name: name.into(), machine, replace }))
}
#[bridge::export]
pub unsafe extern "system" fn NCryptFinalizeKey(own: u64, flags: u32) -> u32 {
    code((|| {
        let mut key = key(own)?.lock();
        allow(flags, SILENT | NO_CHECK)?;
        key.finish()
    })())
}
unsafe fn close(handle: u64) {
    let place = handle as usize as *mut Thing;
    (&raw mut (*place).mark).write_volatile(0);
    drop(Box::from_raw(place));
}
#[bridge::export]
pub unsafe extern "system" fn NCryptFreeObject(handle: u64) -> u32 {
    code(get(handle).map(|_| close(handle)))
}
/// Danach ist auch das Handle weg, außer es ging schief.
#[bridge::export]
pub unsafe extern "system" fn NCryptDeleteKey(own: u64, flags: u32) -> u32 {
    code((|| {
        let key = key(own)?;
        allow(flags, SILENT)?;
        key.lock().delete()?;
        close(own);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptIsKeyHandle(handle: u64) -> i32 {
    key(handle).is_ok().into()
}

#[bridge::export]
pub unsafe extern "system" fn NCryptGetProperty(handle: u64, name: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32 {
    code((|| {
        let kind = get(handle)?;
        if name.is_null() || needed.is_null() {
            return Err(INVALID);
        }
        allow(flags, SILENT | PERSIST)?;
        let name = text(name)?;
        let value = match kind {
            Kind::Provider => match name.as_str() {
                "Name" => as_bytes(PROVIDER),
                // Nur in Software, mit dem Zufall des Systems
                "Impl Type" => 0x22u32.to_le_bytes().to_vec(),
                "Version" => 0x1_0000u32.to_le_bytes().to_vec(),
                "Max Name Length" => (LONGEST as u32).to_le_bytes().to_vec(),
                "Security Descr Support" => 1u32.to_le_bytes().to_vec(),
                "Use Context" => return Err(NO_VALUE),
                _ => return Err(NOT_SUPPORTED),
            },
            // Das ist ein eigenes Handle, der Aufrufer gibt es selbst wieder her.
            Kind::Key(_) if name == "Provider Handle" => {
                needed.write(size_of::<nt::Word>() as u32);
                if target.is_null() {
                    return Ok(());
                }
                if (room as usize) < size_of::<nt::Word>() {
                    return Err(TOO_SMALL);
                }
                let mut own = 0;
                hand_out(Kind::Provider, &mut own);
                target.cast::<nt::Word>().write_unaligned(own as nt::Word);
                return Ok(());
            }
            Kind::Key(key) => key.lock().property(&name)?,
            Kind::Agreed(_) => return Err(NOT_SUPPORTED),
        };
        give(&value, target, room, needed)
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptSetProperty(handle: u64, name: *const u16, value: *const u8, length: u32, flags: u32) -> u32 {
    code((|| {
        let kind = get(handle)?;
        if name.is_null() {
            return Err(INVALID);
        }
        if value.is_null() {
            return Err(NO_BUFFER);
        }
        allow(flags, SILENT | PERSIST)?;
        let Kind::Key(key) = kind else { return Err(NOT_SUPPORTED) };
        let mut key = key.lock();
        key.set(&text(name)?, bytes(value, length))?;
        if flags & PERSIST != 0 { key.save_again() } else { Ok(()) }
    })())
}

/// NCryptBuffer und NCryptBufferDesc
#[repr(C)]
pub struct Buffer {
    length: u32,
    kind: u32,
    data: *const u8,
}
#[repr(C)]
pub struct Buffers {
    version: u32,
    count: u32,
    list: *const Buffer,
}
#[bridge::export]
pub unsafe extern "system" fn NCryptImportKey(own: u64, wrapping: u64, kind: *const u16, parameters: *const Buffers, out: *mut u64, data: *const u8,
    length: u32, flags: u32) -> u32 {
    /// NCRYPTBUFFER_PKCS_KEY_NAME
    const NAME: u32 = 45;
    code((|| {
        provider(own)?;
        if out.is_null() || data.is_null() {
            return Err(INVALID);
        }
        let kind = text(kind)?;
        allow(flags, SILENT | MACHINE | OVERWRITE | NOT_YET)?;
        // Mit einem Kennwort oder einem anderen Schlüssel verschlossene gehen noch nicht.
        if wrapping != 0 {
            return Err(NOT_SUPPORTED);
        }
        let mut place = None;
        for buffer in parameters.as_ref().filter(|all| !all.list.is_null()).map_or(&[][..], |all| core::slice::from_raw_parts(all.list, all.count as usize)) {
            match buffer.kind {
                NAME => place = self::place(&text(buffer.data.cast())?, flags)?,
                _ => return Err(NOT_SUPPORTED),
            }
        }
        let mut key = Key::import(&kind, bytes(data, length), place)?;
        if flags & NOT_YET == 0 {
            key.finish()?;
        }
        hand_out(Kind::Key(Box::new(Mutex::new(key))), out);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptExportKey(own: u64, wrapping: u64, kind: *const u16, parameters: *const Buffers, target: *mut u8, room: u32,
    needed: *mut u32, flags: u32) -> u32 {
    code((|| {
        let key = key(own)?;
        if needed.is_null() {
            return Err(INVALID);
        }
        let kind = text(kind)?;
        allow(flags, SILENT)?;
        // Wer ihn verschlossen haben will, bekommt ihn nicht offen.
        if wrapping != 0 || parameters.as_ref().is_some_and(|all| all.count > 0) {
            return Err(NOT_SUPPORTED);
        }
        let blob = key.lock().export(&kind)?;
        give(&blob, target, room, needed)
    })())
}

/// NCRYPT_CIPHER_PADDING_INFO
#[repr(C)]
struct Chain {
    size: u32,
    flags: u32,
    iv: *mut u8,
    iv_length: u32,
    other: *mut u8,
    other_length: u32,
}
const PKCS1: u32 = 2;
const OAEP: u32 = 4;
const PSS: u32 = 8;
const CHAINED: u32 = 0x10;

#[bridge::export]
pub unsafe extern "system" fn NCryptSignHash(own: u64, info: *const u8, hash: *const u8, hash_length: u32, target: *mut u8, room: u32, needed: *mut u32,
    flags: u32) -> u32 {
    code((|| {
        let key = key(own)?;
        if needed.is_null() {
            return Err(NO_POINTER);
        }
        if hash.is_null() {
            return Err(NO_BUFFER);
        }
        let flags = signing(info, flags)?;
        let engine = {
            let key = key.lock();
            let Some(engine) = key.engine() else {
                return Err(match key.algorithm.way {
                    Way::Aes => NO_KEY,
                    Way::Signs(_) | Way::Agrees(None) => INVALID,
                    _ => WRONG_HANDLE,
                });
            };
            let is_rsa = key.algorithm.way == Way::Rsa;
            if key.algorithm.way == Way::Aes {
                return Err(NOT_SUPPORTED);
            }
            if !key.has_secret {
                return Err(NO_KEY);
            }
            if key.usage & key::MAY_SIGN == 0 {
                return Err(NOT_ALLOWED);
            }
            if info.is_null() == is_rsa {
                return Err(INVALID);
            }
            key.signer(engine, true)?
        };
        check(engine::BCryptSignHash(engine.0, info, hash, hash_length, target, room, needed, if info.is_null() { 0 } else { flags }))
    })())
}
/// Wie aufgefüllt wird. Zu einer Angabe gehört auch die passende Art.
fn signing(info: *const u8, flags: u32) -> Result<u32, u32> {
    allow(flags, SILENT | PKCS1 | PSS)?;
    match flags & !SILENT {
        0 if !info.is_null() => Err(BAD_FLAGS),
        way @ (0 | PKCS1 | PSS) => Ok(way),
        _ => Err(BAD_FLAGS),
    }
}
#[bridge::export]
pub unsafe extern "system" fn NCryptVerifySignature(own: u64, info: *const u8, hash: *const u8, hash_length: u32, signature: *const u8, length: u32,
    flags: u32) -> u32 {
    code((|| {
        let key = key(own)?;
        if hash.is_null() || signature.is_null() {
            return Err(NO_BUFFER);
        }
        let flags = signing(info, flags)?;
        let engine = {
            let key = key.lock();
            if key.algorithm.way == Way::Aes {
                return Err(WRONG_WAY);
            }
            let engine = key.engine().ok_or(WRONG_HANDLE)?;
            if info.is_null() == (key.algorithm.way == Way::Rsa) {
                return Err(INVALID);
            }
            key.signer(engine, false)?
        };
        check(engine::BCryptVerifySignature(engine.0, info, hash, hash_length, signature, length, if info.is_null() { 0 } else { flags }))
    })())
}

struct Job {
    input: *const u8,
    length: u32,
    info: *const u8,
    output: *mut u8,
    room: u32,
    needed: *mut u32,
    flags: u32,
}
unsafe fn crypt(own: u64, job: &Job, seals: bool) -> Result<(), u32> {
    let key = key(own)?;
    if job.needed.is_null() {
        return Err(NO_POINTER);
    }
    let known = SILENT | 1 | PKCS1 | OAEP | CHAINED;
    let mut key = key.lock();
    // Die beiden Richtungen prüfen unter Windows in verschiedener Reihenfolge.
    if !seals {
        allow(job.flags, known)?;
    }
    let is_curve = matches!(key.algorithm.way, Way::Signs(_) | Way::Agrees(_));
    let engine = match key.engine() {
        None if seals => return Err(OTHER_STATE),
        _ if !seals && is_curve => return Err(WRONG_WAY),
        None => return Err(if key.algorithm.way == Way::Aes { NO_KEY } else { WRONG_HANDLE }),
        Some(engine) => engine,
    };
    allow(job.flags, known)?;
    if is_curve {
        return Err(WRONG_WAY);
    }
    if !seals && !key.has_secret {
        return Err(NO_KEY);
    }
    if !seals && key.usage & key::MAY_DECRYPT == 0 {
        return Err(NOT_ALLOWED);
    }
    if key.algorithm.way == Way::Aes {
        // Die Verkettung geht am Schlüssel weiter, deshalb bleibt er so lange gesperrt.
        return crypt_blocks(&mut key, engine.0, job, seals);
    }
    let size = u32::from_le_bytes(key.property("Length")?.try_into().map_err(|_| INTERNAL)?).div_ceil(8);
    drop(key);
    let (work, way) = (if seals { engine::BCryptEncrypt } else { engine::BCryptDecrypt }, job.flags & !SILENT);
    match way {
        PKCS1 | OAEP => check(work(engine.0, job.input, job.length, job.info.cast_mut(), null_mut(), 0, job.output, job.room, job.needed, way)),
        // Ohne Auffüllen. Zu wenig Platz ist hier ein falscher Wert.
        0 | 1 => match check(work(engine.0, job.input, job.length, null_mut(), null_mut(), 0, job.output, job.room, job.needed, 1)) {
            Ok(()) => Ok(()),
            Err(error) => {
                if seals {
                    job.needed.write(size);
                }
                Err(if error == TOO_SMALL { INVALID } else { error })
            }
        },
        _ => Err(BAD_FLAGS),
    }
}
unsafe fn crypt_blocks(key: &mut Key, engine: u64, job: &Job, seals: bool) -> Result<(), u32> {
    let info = job.info.cast::<Chain>();
    // Ohne eigene Angaben füllt Windows beim Verschlüsseln nie auf. Beim Entschlüsseln nimmt es Schalter 1 trotzdem ernst.
    let (mut pads, mut given) = (!seals && job.flags & 1 != 0, None);
    match job.flags & !SILENT {
        CHAINED => {
            let info = info.as_ref().filter(|info| info.size as usize >= size_of::<Chain>()).ok_or(INVALID)?;
            pads = info.flags & 1 != 0;
            given = Some((info.iv, info.iv_length));
        }
        0 if !info.is_null() => return Err(BAD_FLAGS),
        0..=2 => {}
        _ => return Err(BAD_FLAGS),
    }
    if job.length == 0 {
        return Err(INVALID);
    }
    let (iv, length) = match given {
        Some((iv, length)) if length > 0 => (iv, length),
        _ if key.mode == "ChainingModeECB" => (null_mut(), 0),
        _ => (key.chain.as_mut_ptr(), 16),
    };
    let work = if seals { engine::BCryptEncrypt } else { engine::BCryptDecrypt };
    if job.output.is_null() {
        job.needed.write(if pads && seals { (job.length / 16 + 1) * 16 } else { job.length });
        // Die Länge steht dann trotzdem da.
        let is_uneven = !pads && key.mode != "ChainingModeCFB" && job.length % 16 != 0;
        return if is_uneven { Err(BAD_LENGTH) } else { Ok(()) };
    }
    check(work(engine, job.input, job.length, null_mut(), iv, length, job.output, job.room, job.needed, pads.into()))?;
    if length == 16 && !iv.is_null() {
        key.chain = iv.cast::<[u8; 16]>().read_unaligned();
    }
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptEncrypt(own: u64, input: *const u8, length: u32, info: *const u8, output: *mut u8, room: u32, needed: *mut u32,
    flags: u32) -> u32 {
    code(crypt(own, &Job { input, length, info, output, room, needed, flags }, true))
}
#[bridge::export]
pub unsafe extern "system" fn NCryptDecrypt(own: u64, input: *const u8, length: u32, info: *const u8, output: *mut u8, room: u32, needed: *mut u32,
    flags: u32) -> u32 {
    code(crypt(own, &Job { input, length, info, output, room, needed, flags }, false))
}

#[bridge::export]
pub unsafe extern "system" fn NCryptSecretAgreement(own: u64, theirs: u64, secret: *mut u64, flags: u32) -> u32 {
    code((|| {
        let (own, theirs) = (key(own)?, key(theirs)?);
        if secret.is_null() {
            return Err(INVALID);
        }
        allow(flags, SILENT)?;
        // Beides kann derselbe Schlüssel sein, deshalb nacheinander.
        let side = |key: &Mutex<Key>, is_own: bool| {
            let key = key.lock();
            match (key.algorithm.way, key.engine()) {
                (Way::Agrees(_), None) => Err(WRONG_HANDLE),
                (Way::Aes, None) => Err(NO_KEY),
                (Way::Agrees(_), Some(_)) if is_own && !key.has_secret => Err(NO_KEY),
                (Way::Agrees(_), Some(_)) if is_own && key.usage & key::MAY_AGREE == 0 => Err(NOT_ALLOWED),
                (Way::Agrees(_), Some(engine)) => Ok(engine),
                _ => Err(WRONG_WAY),
            }
        };
        let agreed = side(own, true)?.agree(&*side(theirs, false)?)?;
        hand_out(Kind::Agreed(agreed), secret);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn NCryptDeriveKey(secret: u64, way: *const u16, parameters: *const u8, target: *mut u8, room: u32, done: *mut u32, flags: u32) -> u32 {
    code((|| {
        let Kind::Agreed(agreed) = get(secret)? else { return Err(WRONG_HANDLE) };
        if way.is_null() || done.is_null() {
            return Err(INVALID);
        }
        // KDF_USE_SECRET_AS_HMAC_KEY_FLAG
        allow(flags, SILENT | 1)?;
        check(engine::BCryptDeriveKey(agreed.0, way, parameters, target, room, done, flags & 1))
    })())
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
// Alte Handles aus dem CryptoAPI, Nachrichten über geänderte Schlüssel, Nachweise und Daten für Gruppen im Firmennetz
refuse! {
    NCryptTranslateHandle(6) NCryptNotifyChangeKey(3) NCryptKeyDerivation(6) NCryptCreateClaim(8) NCryptVerifyClaim(8)
    NCryptCreateProtectionDescriptor(3) NCryptCloseProtectionDescriptor(1) NCryptGetProtectionDescriptorInfo(5) NCryptQueryProtectionDescriptorName(4)
    NCryptRegisterProtectionDescriptorName(3) NCryptProtectSecret(8) NCryptUnprotectSecret(8) NCryptStreamOpenToProtect(5) NCryptStreamOpenToUnprotect(4)
    NCryptStreamOpenToUnprotectEx(4) NCryptStreamUpdate(4) NCryptStreamClose(1)
}
