// SPDX-License-Identifier: GPL-2.0-or-later
//! `InternetQueryOption` und `InternetSetOption`
use crate::{cookies, errors::*, node::*, proxy_of, sys::{Letters, Letters::*}, web, yes};
use alloc::{sync::Arc, vec::Vec};

const SESSION: u8 = 1;
const CONNECT: u8 = 2;
const REQUEST: u8 = 4;
fn kind(node: &Node) -> u8 {
    match node.kind {
        Kind::Session { .. } => SESSION,
        Kind::Connect { .. } => CONNECT,
        Kind::Request(_) => REQUEST,
    }
}
/// INTERNET_PROXY_INFO
#[repr(C)]
struct ProxyInfo {
    access: u32,
    servers: nt::Word,
    bypass: nt::Word,
}
/// INTERNET_PER_CONN_OPTION_LIST
#[repr(C)]
struct List {
    size: u32,
    connection: nt::Word,
    count: u32,
    error: u32,
    options: nt::Word,
}
/// INTERNET_PER_CONN_OPTION, der Wert ist eine Zahl, ein Zeiger oder eine Zeit.
#[repr(C)]
struct Entry {
    option: u32,
    value: Value,
}
/// Liegt bei 64 Bit an einer Stelle für Zeiger, sonst gleich dahinter.
#[cfg_attr(target_pointer_width = "64", repr(C, align(8)))]
#[cfg_attr(not(target_pointer_width = "64"), repr(C))]
struct Value([u32; 2]);

/// 0 heißt: gilt für das ganze Programm.
fn whose(handle: u64) -> Result<Option<Arc<Node>>, u32> {
    if handle == 0 { Ok(None) } else { find(handle).map(Some) }
}
unsafe fn set(letters: Letters, handle: u64, option: u32, buffer: *const u8, length: u32) -> Result<(), u32> {
    let node = whose(handle)?;
    let needs = |kinds: u8| if node.as_ref().is_some_and(|node| kind(node) & kinds != 0) { Ok(()) } else { Err(INCORRECT_HANDLE_TYPE) };
    let value = || if buffer.is_null() { Err(INVALID_PARAMETER) } else if length != 4 { Err(BAD_OPTION_LENGTH) } else { Ok(buffer.cast::<u32>().read_unaligned()) };
    let text = || letters.read(buffer, Some(length)).ok_or(INVALID_PARAMETER);
    let options = node.as_ref().map_or(&COMMON, |node| &node.options);
    match option {
        2..=8 => {
            let value = value()?;
            options.lock().times[option as usize - 2] = value;
        }
        9 | 21 | 24 | 36 | 50 | 67 => return Err(OPTION_NOT_SETTABLE),
        28 | 29 => {
            needs(CONNECT | REQUEST)?;
            let text = Some(text()?);
            let mut options = options.lock();
            *if option == 28 { &mut options.user } else { &mut options.password } = text;
        }
        // Anmelden bei einem Vermittler
        43 | 44 => return Err(NOT_SUPPORTED),
        31 => {
            needs(REQUEST)?;
            let value = value()?;
            options.lock().ignore = value & 0x3f80;
        }
        38 => {
            let Some(Node { kind: Kind::Session { inner, .. }, .. }) = node.as_deref() else { return Err(INCORRECT_HANDLE_TYPE) };
            if (length as usize) < size_of::<ProxyInfo>() || buffer.is_null() {
                return Err(BAD_OPTION_LENGTH);
            }
            let info = buffer.cast::<ProxyInfo>().read_unaligned();
            // Die Texte darin sind auch bei „W“ auf „A“.
            web::set_proxy(*inner, proxy_of(A, info.access, info.servers as *const u8, info.bypass as *const u8)?.as_ref())?;
        }
        41 => {
            // Die Länge zählt hier nicht, es gilt der Text bis zu seinem Ende.
            let text = letters.read(buffer, None).ok_or(INVALID_PARAMETER)?;
            options.lock().agent = text;
        }
        42 => cookies::JAR.lock().end_session(),
        45 => {
            if length as usize != size_of::<nt::Word>() || buffer.is_null() {
                return Err(BAD_OPTION_LENGTH);
            }
            let context = buffer.cast::<nt::Word>().read_unaligned();
            options.lock().context = context.into();
        }
        65 => {
            let value = value()?;
            options.lock().unpack = value;
        }
        // Zugriff auf die Einstellungen aller Programme gibt es hier nicht.
        75 => return Err(NOT_SUPPORTED),
        // Neu einlesen müssen wir nichts, und wie viele Verbindungen es höchstens gibt, wie groß Puffer sind oder ob Fehler
        // Fenster öffnen, ändert am Ergebnis nichts.
        10..=13 | 37 | 39 | 49 | 57 | 58 | 62..=64 | 73 | 74 | 80 | 81 | 85 | 88 | 91 | 95..=100 | 118 | 148 => {}
        _ => return Err(INVALID_OPTION),
    }
    Ok(())
}
unsafe fn query(letters: Letters, handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> Result<(), u32> {
    if length.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let node = whose(handle).inspect_err(|_| length.write(0))?;
    let needs = |kinds: u8| if node.as_ref().is_some_and(|node| kind(node) & kinds != 0) { Ok(()) } else {
        length.write(0);
        Err(INCORRECT_HANDLE_TYPE)
    };
    let give = |bytes: &[u8]| {
        let fits = !buffer.is_null() && length.read() as usize >= bytes.len();
        length.write(bytes.len() as u32);
        if !fits {
            return Err(INSUFFICIENT_BUFFER);
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
        Ok(())
    };
    // Bei Erfolg zählt die Länge Zeichen ohne Null, sonst die Bytes, die es braucht.
    let give_text = |text: &str| {
        let (bytes, fits) = letters.write(text, buffer, length.read() as usize);
        length.write(if fits { bytes / letters.size() as u32 - 1 } else { bytes });
        if fits { Ok(()) } else { Err(INSUFFICIENT_BUFFER) }
    };
    let number = |value: u32| give(&value.to_le_bytes());
    let word = |value: u64| give(&(value as nt::Word).to_le_bytes());
    let options = node.as_ref().map_or(&COMMON, |node| &node.options).lock().clone();
    let request = node.as_ref().and_then(|node| node.request().ok());
    match option {
        1 => word(options.callback),
        2..=8 => number(options.times[option as usize - 2]),
        9 => {
            needs(SESSION | CONNECT | REQUEST)?;
            number(match node.as_deref().map_or(SESSION, kind) {
                SESSION => 1,
                CONNECT => 4,
                _ => 13,
            })
        }
        12 | 13 => {
            needs(REQUEST)?;
            number(0x1000)
        }
        21 => word(node.as_ref().and_then(|node| node.parent.as_ref()).map_or(0, |parent| parent.id)),
        28 | 29 => {
            needs(CONNECT | REQUEST)?;
            give_text(&if option == 28 { options.user } else { options.password }.unwrap_or_default())
        }
        31 => {
            needs(REQUEST)?;
            const IS_SECURE: u32 = 1;
            const STRONG: u32 = 0x2000_0000;
            let is_secure = request.is_some_and(|request| request.now.lock().secure && web::answered(request).is_some());
            number(options.ignore | if is_secure { IS_SECURE | STRONG } else { 0 })
        }
        34 => {
            needs(REQUEST)?;
            let url = request.map(|request| request.now.lock().url() + &request.fragment).unwrap_or_default();
            give_text(&url)
        }
        36 => {
            needs(REQUEST)?;
            number(request.and_then(web::answered).and_then(|line| line.strength()).unwrap_or(0))
        }
        38 => {
            let proxy = match node.as_deref() {
                None => &None,
                Some(Node { kind: Kind::Session { proxy, .. }, .. }) => proxy,
                _ => return needs(SESSION),
            };
            // Erst die Angaben, dahinter die Texte, auf die sie zeigen
            let head = size_of::<ProxyInfo>();
            let texts = proxy.as_ref().map(|(servers, bypass)| (A.bytes(servers), A.bytes(bypass)));
            let place = |at: usize| (buffer as usize + head + at) as nt::Word;
            let info = texts.as_ref().map_or(ProxyInfo { access: 1, servers: 0, bypass: 0 }, |(servers, _)| ProxyInfo { access: 3, servers: place(0), bypass: place(servers.len()) });
            let mut bytes: Vec<u8> = core::slice::from_raw_parts((&raw const info).cast(), head).to_vec();
            if let Some((servers, bypass)) = texts {
                bytes.extend(servers);
                bytes.extend(bypass);
            }
            give(&bytes)
        }
        41 => {
            needs(SESSION)?;
            give_text(&options.agent)
        }
        45 => word(options.context),
        50 => number(1), // INTERNET_STATE_CONNECTED
        65 => number(options.unpack),
        // Angaben zur Leitung selbst geben wir nicht heraus.
        67 => {
            needs(REQUEST)?;
            length.write(0);
            Err(INVALID_OPTION)
        }
        77 => {
            length.write(0);
            Err(INVALID_PARAMETER)
        }
        73 | 74 if node.is_none() => number(if option == 73 { 6 } else { 4 }),
        75 => connection(buffer, length),
        _ => {
            length.write(0);
            Err(INVALID_OPTION)
        }
    }
}
/// Wie das System ins Netz geht: ohne Vermittler
unsafe fn connection(buffer: *mut u8, length: *mut u32) -> Result<(), u32> {
    if buffer.is_null() || (length.read() as usize) < size_of::<List>() {
        length.write(size_of::<List>() as u32);
        return Err(INSUFFICIENT_BUFFER);
    }
    let list = buffer.cast::<List>().read_unaligned();
    if list.options == 0 || list.count > 100 {
        return Err(INVALID_PARAMETER);
    }
    for at in 0..list.count as usize {
        let entry = (list.options as *mut Entry).add(at);
        const FLAGS: u32 = 1;
        const FLAGS_SHOWN: u32 = 10;
        const DIRECT: u32 = 1;
        let value = match (*entry).option {
            FLAGS | FLAGS_SHOWN => DIRECT,
            2..=9 => 0,
            _ => {
                (*buffer.cast::<List>()).error = at as u32;
                return Err(INVALID_PARAMETER);
            }
        };
        (*entry).value = Value([value, 0]);
    }
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetOptionA(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32 {
    yes(set(A, handle, option, buffer, length))
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetOptionW(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32 {
    yes(set(W, handle, option, buffer, length))
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetOptionExA(handle: u64, option: u32, buffer: *const u8, length: u32, flags: u32) -> i32 {
    yes(if flags != 0 { Err(INVALID_PARAMETER) } else { set(A, handle, option, buffer, length) })
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetOptionExW(handle: u64, option: u32, buffer: *const u8, length: u32, flags: u32) -> i32 {
    yes(if flags != 0 { Err(INVALID_PARAMETER) } else { set(W, handle, option, buffer, length) })
}
#[bridge::export]
pub unsafe extern "system" fn InternetQueryOptionA(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(query(A, handle, option, buffer, length))
}
#[bridge::export]
pub unsafe extern "system" fn InternetQueryOptionW(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(query(W, handle, option, buffer, length))
}
/// Liefert, wer vorher zurückgerufen wurde, oder -1.
unsafe fn call_back(letters: Letters, handle: u64, callback: u64) -> u64 {
    let Ok(node) = find(handle) else {
        client::set_last_error(INVALID_HANDLE);
        return client::sign(nt::Word::MAX);
    };
    let mut options = node.options.lock();
    options.letters = letters;
    core::mem::replace(&mut options.callback, callback)
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetStatusCallbackA(handle: u64, callback: u64) -> u64 {
    call_back(A, handle, callback)
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetStatusCallback(handle: u64, callback: u64) -> u64 {
    call_back(A, handle, callback)
}
#[bridge::export]
pub unsafe extern "system" fn InternetSetStatusCallbackW(handle: u64, callback: u64) -> u64 {
    call_back(W, handle, callback)
}
