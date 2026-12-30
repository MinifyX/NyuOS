// SPDX-License-Identifier: GPL-2.0-or-later
//! Auflisten: was verbunden ist, was gemerkt ist, und welche Freigaben ein verbundener Server hat
use crate::*;
use alloc::{boxed::Box, collections::VecDeque};

const CONNECTED: u32 = 1;
const EVERYTHING: u32 = 2;
const REMEMBERED: u32 = 3;
const DISK: u32 = 1;
const PRINTER: u32 = 2;
const SERVER: u32 = 2; // Darstellung
const SHARE: u32 = 3;
const CONNECTABLE: u32 = 1; // Verwendung
const CONTAINER: u32 = 2;
const INVALID_HANDLE: u32 = 6;
const NO_MORE: u32 = 259;
/// Steht am Anfang jeder Liste. Etwas Fremdes fällt so auf.
const MARK: u32 = 0x4e65_744c;

struct Entry {
    scope: u32,
    kind: u32,
    shown: u32,
    usage: u32,
    local: Option<String>,
    remote: String,
    about: Option<String>,
}
struct List {
    mark: u32,
    all: VecDeque<Entry>,
}
unsafe fn begin(scope: u32, kind: u32, below: Option<String>, handle: *mut u64) -> u32 {
    if handle.is_null() {
        return INVALID_PARAMETER;
    }
    let all: VecDeque<Entry> = match (scope, below) {
        // Ein Server: seine Freigaben. Dafür muss man dort angemeldet sein, sonst gäbe schon das Ansehen etwas preis.
        (EVERYTHING, Some(server)) => {
            let Some((server, ..)) = split(&server) else { return BAD_NETPATH };
            let shares = match ask(server) {
                Ok(shares) => shares,
                Err(status) => return error_of(status),
            };
            shares.lines().filter_map(|line| {
                let mut parts = line.splitn(4, '|');
                let (name, own, about) = (parts.next()?, parts.next()?.parse::<u32>().ok()?, parts.nth(1)?);
                // Verwaltungsfreigaben zeigt auch Windows nicht.
                let kind = match own { 0 => DISK, 1 => PRINTER, _ => return None };
                (!name.ends_with('$')).then(|| Entry { scope, kind, shown: SHARE, usage: CONNECTABLE, local: None, remote: format!("\\\\{server}\\{name}"), about: Some(about.into()) })
            }).collect()
        }
        (EVERYTHING, None) => {
            let mut servers: Vec<String> = known().iter().filter_map(|known| split(&known.remote).map(|(server, ..)| format!("\\\\{server}"))).collect();
            servers.sort();
            servers.dedup();
            servers.into_iter().map(|remote| Entry { scope, kind: 0, shown: SERVER, usage: CONTAINER, local: None, remote, about: None }).collect()
        }
        (CONNECTED, _) => known().into_iter().filter(|known| split(&known.remote).is_some_and(|(_, share, _)| !share.is_empty()))
            .map(|known| Entry { scope, kind: DISK, shown: SHARE, usage: CONNECTABLE, local: known.letter.map(|letter| format!("{letter}:")), remote: known.remote, about: None }).collect(),
        (REMEMBERED, _) => saved::all().into_iter()
            .map(|saved| Entry { scope, kind: DISK, shown: SHARE, usage: CONNECTABLE, local: Some(format!("{}:", saved.letter)), remote: saved.remote, about: None }).collect(),
        _ => return INVALID_PARAMETER,
    };
    let all = all.into_iter().filter(|entry| kind == 0 || entry.kind == 0 || kind & entry.kind != 0).collect();
    handle.write(Box::into_raw(Box::new(List { mark: MARK, all })) as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn WNetOpenEnumW(scope: u32, kind: u32, _usage: u32, below: *const Resource<u16>, handle: *mut u64) -> u32 {
    end(begin(scope, kind, below.as_ref().and_then(|below| from_wide(below.remote)), handle))
}
#[bridge::export]
pub unsafe extern "system" fn WNetOpenEnumA(scope: u32, kind: u32, _usage: u32, below: *const Resource<u8>, handle: *mut u64) -> u32 {
    end(begin(scope, kind, below.as_ref().and_then(|below| from_narrow(below.remote)), handle))
}
unsafe fn list<'a>(handle: u64) -> Option<&'a mut List> {
    let list = (handle as *mut List).as_mut().filter(|_| handle % 8 == 0 && handle != u64::MAX)?;
    (list.mark == MARK).then_some(list)
}
/// Vorne stehen die Einträge, ihre Texte von hinten her am Ende des Puffers. Was nicht mehr passt, kommt beim nächsten Mal.
unsafe fn next<T>(handle: u64, count: *mut u32, buffer: *mut u8, size: *mut u32, letters: Letters) -> u32 {
    let Some(list) = list(handle) else { return INVALID_HANDLE };
    if count.is_null() || buffer.is_null() || size.is_null() {
        return INVALID_PARAMETER;
    }
    if list.all.is_empty() {
        return NO_MORE;
    }
    let (wanted, mut end, mut done) = (count.read() as usize, size.read() as usize & !1, 0);
    while let Some(entry) = list.all.front().filter(|_| done < wanted) {
        let texts = [entry.local.as_deref(), Some(&entry.remote[..]), entry.about.as_deref(), Some(PROVIDER)].map(|text| text.map(|text| letters.bytes(text)));
        let start = (done + 1) * size_of::<Resource<T>>();
        let needed: usize = texts.iter().flatten().map(Vec::len).sum();
        if start + needed > end {
            if done == 0 {
                size.write((start + needed) as u32 + 1);
                return MORE_DATA;
            }
            break;
        }
        let places = texts.map(|text| text.map_or(core::ptr::null(), |text| {
            end -= text.len();
            core::ptr::copy_nonoverlapping(text.as_ptr(), buffer.add(end), text.len());
            buffer.add(end).cast::<T>().cast_const()
        }));
        buffer.cast::<Resource<T>>().add(done).write_unaligned(Resource { scope: entry.scope, kind: entry.kind, shown: entry.shown, usage: entry.usage,
            local: places[0], remote: places[1], about: places[2], provider: places[3] });
        list.all.pop_front();
        done += 1;
    }
    count.write(done as u32);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn WNetEnumResourceW(handle: u64, count: *mut u32, buffer: *mut u8, size: *mut u32) -> u32 {
    end(next::<u16>(handle, count, buffer, size, Letters::W))
}
#[bridge::export]
pub unsafe extern "system" fn WNetEnumResourceA(handle: u64, count: *mut u32, buffer: *mut u8, size: *mut u32) -> u32 {
    end(next::<u8>(handle, count, buffer, size, Letters::A))
}
#[bridge::export]
pub unsafe extern "system" fn WNetCloseEnum(handle: u64) -> u32 {
    let Some(list) = list(handle) else { return end(INVALID_HANDLE) };
    list.mark = 0;
    drop(Box::from_raw(list));
    end(OK)
}
/// Trennt bei einem Pfad die Freigabe vom Rest. Der Eintrag und seine Texte stehen im Puffer.
#[bridge::export]
pub unsafe extern "system" fn WNetGetResourceInformationW(resource: *const Resource<u16>, buffer: *mut u8, size: *mut u32, rest: *mut *const u16) -> u32 {
    let Some(remote) = resource.as_ref().and_then(|resource| from_wide(resource.remote)) else { return end(INVALID_PARAMETER) };
    let Some((server, share, below)) = split(&remote) else { return end(BAD_NET_NAME) };
    if buffer.is_null() || size.is_null() {
        return end(INVALID_PARAMETER);
    }
    let is_server = share.is_empty();
    let name = if is_server { format!("\\\\{server}") } else { format!("\\\\{server}\\{share}") };
    let below = if below.is_empty() { String::new() } else { format!("\\{below}") };
    let texts = [name, PROVIDER.into(), below].map(|text| Letters::W.bytes(&text));
    let start = size_of::<Resource<u16>>();
    let needed = start + texts.iter().map(Vec::len).sum::<usize>();
    if (size.read() as usize) < needed {
        size.write(needed as u32);
        return end(MORE_DATA);
    }
    let mut at = start;
    let places = texts.map(|text| {
        core::ptr::copy_nonoverlapping(text.as_ptr(), buffer.add(at), text.len());
        at += text.len();
        buffer.add(at - text.len()).cast::<u16>().cast_const()
    });
    buffer.cast::<Resource<u16>>().write_unaligned(Resource { scope: EVERYTHING, kind: if is_server { 0 } else { DISK }, shown: if is_server { SERVER } else { SHARE },
        usage: if is_server { CONTAINER } else { CONNECTABLE }, local: core::ptr::null(), remote: places[0], about: core::ptr::null(), provider: places[1] });
    if !rest.is_null() {
        rest.write(places[2]);
    }
    end(OK)
}
