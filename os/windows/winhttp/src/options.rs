// SPDX-License-Identifier: GPL-2.0-or-later
//! `WinHttpSetOption` und `WinHttpQueryOption`
use crate::{errors::*, node::*, proxy_of, put, request::Stage, sys, yes};
use alloc::{string::String, vec::Vec};

/// Wofür eine Einstellung gilt
const SESSION: u8 = 1;
const CONNECT: u8 = 2;
const REQUEST: u8 = 4;
const ALL: u8 = 7;
fn kind(node: &Node) -> u8 {
    match node.kind {
        Kind::Session(_) => SESSION,
        Kind::Connect(..) => CONNECT,
        Kind::Request(_) => REQUEST,
    }
}
/// WINHTTP_PROXY_INFO
#[repr(C)]
struct ProxyInfo {
    access: u32,
    servers: nt::Word,
    bypass: nt::Word,
}
/// Einfache Zahlen: Nummer, wofür, und wo sie steht
fn number(options: &mut Options, option: u32) -> Option<(u8, &mut u32)> {
    Some(match option {
        4 => (ALL, &mut options.retries),
        73 => (SESSION, &mut options.lines[0]),
        74 => (SESSION, &mut options.lines[1]),
        77 => (SESSION | REQUEST, &mut options.logon),
        88 => (SESSION | REQUEST, &mut options.policy),
        89 => (SESSION | REQUEST, &mut options.redirects),
        90 => (SESSION | REQUEST, &mut options.continues),
        91 => (SESSION | REQUEST, &mut options.longest_head),
        92 => (SESSION | REQUEST, &mut options.drain),
        _ => return None,
    })
}
/// Millisekunden: Nummer der Einstellung und Platz in `times`
const TIMES: [(u32, usize); 5] = [(2, 0), (3, 1), (5, 2), (6, 3), (7, 4)];

#[bridge::export]
pub unsafe extern "system" fn WinHttpSetOption(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32 {
    yes(set(handle, option, buffer, length))
}
unsafe fn set(handle: u64, option: u32, buffer: *const u8, length: u32) -> Result<(), u32> {
    let node = find(handle)?;
    let whose = kind(&node);
    let needs = |kinds: u8| if whose & kinds != 0 { Ok(()) } else { Err(INCORRECT_HANDLE_TYPE) };
    let value = || if length < 4 { Err(INSUFFICIENT_BUFFER) } else if buffer.is_null() { Err(INVALID_PARAMETER) } else { Ok(buffer.cast::<u32>().read_unaligned()) };
    let text = || if buffer.is_null() { Err(INVALID_PARAMETER) } else { Ok(sys::text(buffer.cast(), length).trim_end_matches('\0').into()) };
    let known = |value: u32, all: u32| if value & !all == 0 { Ok(value) } else { Err(INVALID_PARAMETER) };
    let mut options = node.options.lock();
    if let Some(&(_, at)) = TIMES.iter().find(|one| one.0 == option) {
        options.times[at] = value()? as i32;
        return Ok(());
    }
    if let Some((kinds, place)) = number(&mut options, option) {
        needs(kinds)?;
        let new = value()?;
        if option == 88 && new > 2 || option == 77 && new > 3 {
            return Err(INVALID_PARAMETER);
        }
        *place = new;
        return Ok(());
    }
    match option {
        // Nur zum Lesen
        9 | 21 | 24 | 34 | 36 | 78 | 93 | 134 | 147 | 151 => return Err(OPTION_NOT_SETTABLE),
        31 => {
            needs(REQUEST)?;
            options.ignore = known(value()?, 0x3300)?;
        }
        38 => {
            needs(SESSION | REQUEST)?;
            if (length as usize) < size_of::<ProxyInfo>() || buffer.is_null() {
                return Err(INSUFFICIENT_BUFFER);
            }
            let info = buffer.cast::<ProxyInfo>().read_unaligned();
            let proxy = proxy_of(info.access, info.servers as *const u16, info.bypass as *const u16);
            if info.access == crate::NAMED_PROXY && proxy.is_none() {
                return Err(INVALID_PARAMETER);
            }
            options.proxy = proxy;
        }
        41 => options.agent = text()?,
        45 => {
            if (length as usize) < size_of::<nt::Word>() || buffer.is_null() {
                return Err(INSUFFICIENT_BUFFER);
            }
            options.context = buffer.cast::<nt::Word>().read_unaligned().into();
        }
        47 => {
            needs(REQUEST)?;
            // Leer heißt: ohne Ausweis weitermachen. So machen wir es immer.
            if !buffer.is_null() {
                return Err(NOT_SUPPORTED);
            }
        }
        63 => {
            needs(REQUEST)?;
            options.disable |= known(value()?, 15)?;
        }
        // Bei 2 geht es um geliehene Rechte, die nutzt hier ohnehin niemand.
        79 => options.revocation |= known(value()?, 3)? & 1 != 0,
        // Ist nichts herauszufinden, geht es trotzdem weiter.
        155 => options.certain = value()? == 0,
        84 => {
            let wanted = known(value()?, 0x2aa8)?;
            if sys::versions(wanted).is_none() || wanted == 0 {
                return Err(INVALID_PARAMETER);
            }
            options.protocols = wanted;
        }
        118 => {
            needs(SESSION | REQUEST)?;
            options.unpack = known(value()?, 3)?;
        }
        133 => {
            known(value()?, 3)?; // Der Server entscheidet, und mit uns spricht er 1.1.
        }
        // Mit HTTP/2 geht es nicht, also auch nicht nur damit.
        145 if value()? == 0 => {}
        114 | 145 => return Err(NOT_SUPPORTED),
        0x1000..=0x1003 => {
            needs(CONNECT | REQUEST)?;
            let text: String = text()?;
            let user = &mut options.users[(option as usize - 0x1000) / 2];
            *if option & 1 == 0 { &mut user.0 } else { &mut user.1 } = Some(text);
        }
        NYU_HEADERS => {
            let text: String = text()?;
            let mut lines = text.split("\r\n");
            let method = lines.next().unwrap_or_default().into();
            let lines = lines.filter_map(|line| line.split_once(": ")).map(|(name, value)| (name.into(), value.into())).collect();
            let mut state = node.request()?.state.lock();
            let state = state.as_mut().ok_or(INCORRECT_HANDLE_STATE)?;
            (state.method, state.exact) = (method, Some(http::head::Headers(lines)));
        }
        // Hinweise, wie etwas schneller geht oder strenger wird. Am Ergebnis ändern sie nichts.
        12 | 13 | 58 | 80 | 110 | 111 | 122 | 123 | 128 | 139 | 140 | 144 | 152..=155 | 158 | 160 | 161 | 164 | 170 | 172 | 183 | 195 => {}
        _ => return Err(INVALID_OPTION),
    }
    Ok(())
}

#[bridge::export]
pub unsafe extern "system" fn WinHttpQueryOption(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(query(handle, option, buffer, length))
}
unsafe fn query(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> Result<(), u32> {
    let node = find(handle)?;
    if length.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let whose = kind(&node);
    let needs = |kinds: u8| if whose & kinds != 0 { Ok(()) } else { Err(INCORRECT_HANDLE_TYPE) };
    let give = |bytes: &[u8]| {
        if buffer.is_null() || (length.read() as usize) < bytes.len() {
            length.write(bytes.len() as u32);
            return Err(INSUFFICIENT_BUFFER);
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
        length.write(bytes.len() as u32);
        Ok(())
    };
    let mut options = node.options.lock().clone();
    if let Some(&(_, at)) = TIMES.iter().find(|one| one.0 == option) {
        return give(&options.times[at].to_le_bytes());
    }
    if let Some((kinds, place)) = number(&mut options, option) {
        needs(kinds)?;
        return give(&place.to_le_bytes());
    }
    let word = |value: u64| give(&(value as nt::Word).to_le_bytes());
    match option {
        1 => word(options.callback),
        9 => give(&match whose {
            SESSION => 1u32,
            CONNECT => 2,
            _ => 3,
        }.to_le_bytes()),
        12 | 13 => {
            needs(REQUEST)?;
            give(&0x2000u32.to_le_bytes())
        }
        21 => word(node.parent.as_ref().ok_or(INCORRECT_HANDLE_TYPE)?.id),
        31 => {
            const SECURE: u32 = 1;
            const STRONG: u32 = 0x2000_0000;
            let shown = node.request()?.shown.lock();
            let flags = if shown.strength.is_some() && shown.target.secure { SECURE | STRONG } else { 0 };
            give(&(options.ignore | flags).to_le_bytes())
        }
        34 => {
            let url = node.request()?.shown.lock().target.url();
            put(&url, buffer.cast(), length)
        }
        36 => {
            let strength = node.request()?.shown.lock().strength.ok_or(INCORRECT_HANDLE_STATE)?;
            give(&strength.to_le_bytes())
        }
        38 => {
            needs(SESSION | REQUEST)?;
            if options.proxy.is_some() {
                // Die Texte dazu müsste das Programm wieder freigeben.
                return Err(NOT_SUPPORTED);
            }
            let info = ProxyInfo { access: 1, servers: 0, bypass: 0 };
            give(core::slice::from_raw_parts((&raw const info).cast(), size_of::<ProxyInfo>()))
        }
        41 => {
            needs(SESSION)?;
            put(&options.agent, buffer.cast(), length)
        }
        45 => word(options.context),
        134 => {
            node.request()?;
            give(&0u32.to_le_bytes())
        }
        // Nur NyuOS: alle Zertifikate des Servers, vor jedem die Länge. Ein Fenster kann sie damit zeigen.
        NYU_CERTIFICATES => {
            let bytes: Vec<u8> = node.request()?.shown.lock().chain.iter().flat_map(|one| (one.len() as u32).to_le_bytes().into_iter().chain(one.iter().copied())).collect();
            give(&bytes)
        }
        NYU_HEADERS => {
            let text = node.request()?.shown.lock().head.as_ref().ok_or(INCORRECT_HANDLE_STATE)?.received.text("\r\n");
            put(&text, buffer.cast(), length)
        }
        NYU_READY => {
            if buffer.is_null() || length.read() != 4 {
                return Err(INVALID_PARAMETER);
            }
            let wanted = buffer.cast::<u32>().read_unaligned() as usize;
            let is_ready = node.request()?.state.lock().as_mut().is_some_and(|state| state.is_ready(wanted));
            give(&u32::from(is_ready).to_le_bytes())
        }
        78 => {
            let is_new = node.request()?.state.lock().as_ref().is_none_or(|state| state.stage == Stage::New);
            Err(if is_new { INCORRECT_HANDLE_STATE } else { NOT_SUPPORTED })
        }
        _ => Err(INVALID_PARAMETER),
    }
}
const NYU_CERTIFICATES: u32 = 0x4e79_0001;
/// Nur NyuOS, für WinINet: Beim Setzen Methode und Kopfzeilen genau so schicken, beim Lesen die der Antwort in der Reihenfolge des Servers
const NYU_HEADERS: u32 = 0x4e79_0002;
/// Nur NyuOS, für WinINet: hinein, wie viel zu lesen ist, heraus 1, wenn das ohne Warten geht
const NYU_READY: u32 = 0x4e79_0003;
