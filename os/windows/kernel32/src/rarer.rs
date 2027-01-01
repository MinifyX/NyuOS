// SPDX-License-Identifier: GPL-2.0-or-later
//! Seltenere Funktionen, ohne die Git, Node.js, VLC und Discord gar nicht erst starten. Gemessen ist das Verhalten an echtem Windows,
//! siehe `pruefung/src/rarer.rs`.
use crate::{lands::Land, profile::Wide, *};
use alloc::string::String;
use core::ptr::null;

const ERROR_INVALID_NAME: u32 = 123;
const ERROR_BAD_EXE_FORMAT: u32 = 193;
const ERROR_INVALID_FLAGS: u32 = 1004;

// ---- Rechner ----
/// In 100 Nanosekunden. Niemand stellt die Uhr nach, sie geht von selbst richtig.
#[bridge::export]
pub unsafe extern "system" fn GetSystemTimeAdjustment(change: *mut u32, each: *mut u32, off: *mut i32) -> i32 {
    change.write(156_250);
    each.write(156_250);
    off.write(1);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessGroupAffinity(_process: u64, count: *mut u16, groups: *mut u16) -> i32 {
    if count.replace(1) == 0 {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    groups.write(0);
    1
}
/// GROUP_AFFINITY: Maske, Gruppe, Rest
#[bridge::export]
pub unsafe extern "system" fn SetThreadGroupAffinity(thread: u64, new: *const Word, old: *mut Word) -> i32 {
    if new.add(1).cast::<u16>().read() != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let before = system::SetThreadAffinityMask(thread, new.read() as u64);
    if before != 0 && !old.is_null() {
        old.write(before as Word);
        old.add(1).cast::<[u16; 4]>().write([0; 4]);
    }
    (before != 0).into()
}
/// PROCESSOR_NUMBER: Gruppe, Nummer darin, Rest. Wie `SetThreadIdealProcessor` nur ein Wunsch, unser Kernel verteilt selbst.
#[bridge::export]
pub unsafe extern "system" fn GetThreadIdealProcessorEx(_thread: u64, processor: *mut [u8; 4]) -> i32 {
    processor.write([0; 4]);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadIdealProcessorEx(_thread: u64, new: *const [u8; 4], old: *mut [u8; 4]) -> i32 {
    let [group, high, number, _] = new.read();
    if group != 0 || high != 0 || u32::from(number) >= system::processors().0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if !old.is_null() {
        old.write([0; 4]);
    }
    1
}
/// Es gibt nur einen Knoten.
#[bridge::export]
pub unsafe extern "system" fn VirtualAllocExNuma(process: u64, address: u64, size: u64, kind: u32, protection: u32, _node: u32) -> u64 {
    memory::VirtualAllocEx(process, address, size, kind, protection)
}
/// Kein Programm gehört hier zu einem installierten Paket.
#[bridge::export]
pub extern "system" fn GetPackageFullName(_process: u64, _length: *mut u32, _name: *mut u16) -> u32 {
    15700 // APPMODEL_ERROR_NO_PACKAGE
}

// ---- Dateien ----
/// Ist das ein Programm, und für wie viele Bit?
#[bridge::export]
pub unsafe extern "system" fn GetBinaryTypeW(name: *const u16, kind: *mut u32) -> i32 {
    const READ: u32 = 0x8000_0000;
    let file = file::CreateFileW(name, READ, 7, 0, 3, 0, 0);
    if file == INVALID_HANDLE {
        return 0;
    }
    let mut start = [0u8; 4096];
    let mut count = 0;
    let done = file::ReadFile(file, start.as_mut_ptr(), start.len() as u32, &mut count, core::ptr::null_mut());
    NtClose(file);
    let start = &start[..if done == 0 { 0 } else { count as usize }];
    let word = |at: usize| start.get(at..at + 2).map(|two| u16::from_le_bytes([two[0], two[1]]));
    let found = word(0).filter(|&sign| sign == 0x5a4d).and_then(|_| {
        let at = usize::from(word(0x3c)?);
        // Programme ja, Bibliotheken nicht
        (start.get(at..at + 4)? == b"PE\0\0" && word(at + 22)? & 0x2002 == 2).then(|| word(at + 4)).flatten()
    });
    kind.write(match found {
        Some(0x8664) => 6,
        Some(0x14c) => 0,
        _ => return fail(ERROR_BAD_EXE_FORMAT),
    });
    1
}
/// Ein Ordner nach dem Vorbild eines anderen. Besonderes, das mitkäme, haben unsere Ordner nicht.
#[bridge::export]
pub unsafe extern "system" fn CreateDirectoryExW(model: *const u16, name: *const u16, security: u64) -> i32 {
    const DIRECTORY: u32 = 0x10;
    match file::GetFileAttributesW(model) {
        u32::MAX => 0,
        about if about & DIRECTORY == 0 => fail(267), // ERROR_DIRECTORY
        _ => change::CreateDirectoryW(name, security),
    }
}
/// Die alte `win.ini`
#[bridge::export]
pub unsafe extern "system" fn GetProfileStringW(name: *const u16, key: *const u16, default: *const u16, buffer: *mut u16, size: u32) -> u32 {
    profile::GetPrivateProfileStringW(name, key, default, buffer, size, null())
}
#[bridge::export]
pub unsafe extern "system" fn WriteProfileStringW(name: *const u16, key: *const u16, value: *const u16) -> i32 {
    profile::WritePrivateProfileStringW(name, key, value, null())
}

// ---- Ressourcen und Sprachen ----
#[bridge::export]
pub unsafe extern "system" fn EnumResourceLanguagesA(module: u64, kind: *const u8, name: *const u8, work: resource::Languages, parameter: i64) -> i32 {
    let (wide_kind, wide_name) = (resource::widen(kind), resource::widen(name));
    resource::each_language(module, wide_kind.1, wide_name.1, [kind as u64, name as u64], work, parameter)
}
#[bridge::export]
pub unsafe extern "system" fn EnumSystemLocalesA(work: unsafe extern "system" fn(*const u8) -> i32, _flags: u32) -> i32 {
    for (id, _) in language::all() {
        if work(alloc::format!("{id:08x}\0").as_ptr()) == 0 {
            break;
        }
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsValidLocaleName(name: *const u16) -> i32 {
    (!name.is_null() && language::named(name).is_some()).into()
}
/// Gruppen verwandter Schriften, von 1 (Westeuropa) bis 17 (Armenisch). Alles steht in einer Schrift, also fehlt keine.
#[bridge::export]
pub extern "system" fn IsValidLanguageGroup(group: u32, flags: u32) -> i32 {
    ((1..=17).contains(&group) && flags <= 2).into()
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemDefaultLocaleName(buffer: *mut u16, size: i32) -> i32 {
    locale::write_names(buffer, size, "de-DE")
}
unsafe fn with_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Windows nennt danach noch weitere Schreibweisen, wir nur die, die gilt.
unsafe fn picture(name: *const u16, kind: Option<u32>) -> Result<Vec<u16>, u32> {
    let kind = kind.ok_or(ERROR_INVALID_FLAGS)?;
    let land = Land::with_name(name).ok_or(ERROR_INVALID_PARAMETER)?;
    Ok(with_nul(&locale::information(&land, kind, false).ok_or(ERROR_INVALID_FLAGS)?))
}
#[bridge::export]
pub unsafe extern "system" fn EnumTimeFormatsEx(work: unsafe extern "system" fn(*const u16, nt::SignedWord) -> i32, name: *const u16, flags: u32, value: i64) -> i32 {
    match picture(name, match flags { 0 => Some(0x1003), 2 => Some(0x79), _ => None }) {
        Ok(text) => {
            work(text.as_ptr(), value as nt::SignedWord);
            1
        }
        Err(error) => fail(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn EnumDateFormatsExEx(work: unsafe extern "system" fn(*const u16, u32, nt::SignedWord) -> i32, name: *const u16, flags: u32, value: i64) -> i32 {
    match picture(name, match flags { 1 => Some(0x1f), 2 => Some(0x20), 8 => Some(0x1006), 0x80 => Some(0x78), _ => None }) {
        Ok(text) => {
            work(text.as_ptr(), 1, value as nt::SignedWord);
            1
        }
        Err(error) => fail(error),
    }
}
const ALL_CALENDARS: u32 = u32::MAX;
unsafe fn calendar(land: Option<Land>, calendar: u32, kind: u32) -> Result<Vec<u16>, u32> {
    let calendar = if calendar == ALL_CALENDARS { 1 } else { calendar };
    let text = locale::calendar_info(land, calendar, kind, true, 1, core::ptr::null_mut())?;
    Ok(with_nul(&text.ok_or(ERROR_INVALID_FLAGS)?))
}
#[bridge::export]
pub unsafe extern "system" fn EnumCalendarInfoExEx(work: unsafe extern "system" fn(*const u16, u32, *const u16, nt::SignedWord) -> i32, name: *const u16, which: u32,
    _reserved: u64, kind: u32, value: i64) -> i32 {
    match calendar(Land::with_name(name), which, kind) {
        Ok(text) => {
            work(text.as_ptr(), 1, null(), value as nt::SignedWord);
            1
        }
        Err(error) => fail(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn EnumCalendarInfoW(work: unsafe extern "system" fn(*const u16) -> i32, locale: u32, which: u32, kind: u32) -> i32 {
    match calendar(Land::of(locale), which, kind) {
        Ok(text) => {
            work(text.as_ptr());
            1
        }
        Err(error) => fail(error),
    }
}

// ---- Suchen ----
const AT_START: u32 = 0x10_0000;
const AT_END: u32 = 0x20_0000;
const FROM_START: u32 = 0x40_0000;
const FROM_END: u32 = 0x80_0000;
const WAYS: u32 = AT_START | AT_END | FROM_START | FROM_END;
/// Wo `part` steht und wie lang die Stelle ist. `fits` vergleicht ein Stück mit `part`.
fn search(way: u32, text: &[u16], lengths: &[usize], fits: impl Fn(&[u16]) -> bool) -> Option<(usize, usize)> {
    let at = |start: usize| lengths.iter().find(|&&long| text.get(start..start + long).is_some_and(&fits)).map(|&long| (start, long));
    match way {
        AT_START => at(0),
        AT_END => lengths.iter().filter(|&&long| long <= text.len()).find(|&&long| fits(&text[text.len() - long..])).map(|&long| (text.len() - long, long)),
        FROM_END => (0..=text.len()).rev().find_map(at),
        _ => (0..=text.len()).find_map(at),
    }
}
unsafe fn both<'a>(a: *const u16, a_length: i32, b: *const u16, b_length: i32) -> Option<(&'a [u16], &'a [u16])> {
    let get = |text: *const u16, length: i32| core::slice::from_raw_parts(text, if length < 0 { text::length(text) } else { length as usize });
    (!a.is_null() && !b.is_null() && a_length >= -1 && b_length >= -1).then(|| (get(a, a_length), get(b, b_length)))
}
#[bridge::export]
pub unsafe extern "system" fn FindStringOrdinal(way: u32, text: *const u16, length: i32, part: *const u16, part_length: i32, ignore: i32) -> i32 {
    let error = match both(text, length, part, part_length) {
        _ if !matches!(way, 0 | AT_START | AT_END | FROM_START | FROM_END) => ERROR_INVALID_FLAGS,
        None => ERROR_INVALID_PARAMETER,
        Some((text, part)) => {
            let same = |a: &u16, b: &u16| a == b || ignore != 0 && locale::upper(*a) == locale::upper(*b);
            set_last_error(0);
            return search(way, text, &[part.len()], |piece| piece.iter().zip(part).all(|(a, b)| same(a, b))).map_or(-1, |found| found.0 as i32);
        }
    };
    fail(error);
    -1
}
/// Sucht wie `CompareString` vergleicht: „SS“ steht ohne Groß und klein auch in „Straße“.
#[bridge::export]
pub unsafe extern "system" fn FindNLSStringEx(_locale: *const u16, flags: u32, text: *const u16, length: i32, part: *const u16, part_length: i32, found: *mut i32,
    _version: u64, _reserved: u64, _handle: i64) -> i32 {
    let way = flags & WAYS;
    let error = match both(text, length, part, part_length) {
        _ if way.count_ones() > 1 => ERROR_INVALID_FLAGS,
        None => ERROR_INVALID_PARAMETER,
        Some((text, part)) => {
            set_last_error(0);
            // Gleich lang ist am wahrscheinlichsten, kürzer oder länger wird es durch ß oder einzelne Akzente.
            let mut lengths: Vec<usize> = (0..=2 * part.len()).filter(|&long| (long == 0) == part.is_empty()).collect();
            lengths.sort_by_key(|&long| long.abs_diff(part.len()));
            let Some((at, long)) = search(way, text, &lengths, |piece| order::compare(flags & !WAYS, piece, part).is_eq()) else { return -1 };
            if !found.is_null() {
                found.write(long as i32);
            }
            return at as i32;
        }
    };
    fail(error);
    -1
}

// ---- Adressen mit Umlauten (IDN) ----
const PREFIX: &str = "xn--";
const MOST_LABEL: usize = 63;
/// Wie weit die nächste Zahl springen darf, RFC 3492
struct Bias(u32);
impl Bias {
    fn threshold(&self, at: u32) -> u32 {
        at.saturating_sub(self.0).clamp(1, 26)
    }
    fn adapt(&mut self, delta: u32, count: u32, first: bool) {
        let mut delta = if first { delta / 700 } else { delta / 2 };
        delta += delta / count;
        let mut steps = 0;
        while delta > 455 {
            delta /= 35;
            steps += 36;
        }
        self.0 = steps + 36 * delta / (delta + 38);
    }
}
fn encode(label: &[char]) -> Option<String> {
    let mut out: String = label.iter().filter(|c| c.is_ascii()).collect();
    let basic = out.len() as u32;
    if basic > 0 {
        out.push('-');
    }
    let (mut next, mut delta, mut bias, mut done) = (128u32, 0u32, Bias(72), basic);
    while (done as usize) < label.len() {
        let lowest = label.iter().map(|&c| c as u32).filter(|&c| c >= next).min()?;
        delta = delta.checked_add((lowest - next).checked_mul(done + 1)?)?;
        next = lowest;
        for &c in label {
            if (c as u32) < next {
                delta = delta.checked_add(1)?;
            }
            if c as u32 == next {
                let (mut rest, mut at) = (delta, 36);
                loop {
                    let limit = bias.threshold(at);
                    let digit = if rest < limit { rest } else { limit + (rest - limit) % (36 - limit) };
                    out.push(char::from(if digit < 26 { b'a' + digit as u8 } else { b'0' + (digit - 26) as u8 }));
                    if rest < limit {
                        break;
                    }
                    (rest, at) = ((rest - limit) / (36 - limit), at + 36);
                }
                bias.adapt(delta, done + 1, done == basic);
                (delta, done) = (0, done + 1);
            }
        }
        (delta, next) = (delta.checked_add(1)?, next + 1);
    }
    Some(out)
}
fn decode(text: &str) -> Option<Vec<char>> {
    let (basic, rest) = text.rsplit_once('-').unwrap_or(("", text));
    let mut out: Vec<char> = basic.chars().collect();
    let (mut next, mut place, mut bias, mut digits) = (128u32, 0u32, Bias(72), rest.bytes());
    while digits.len() > 0 {
        let (before, mut weight, mut at) = (place, 1u32, 36);
        loop {
            let digit = match digits.next()? {
                c @ b'a'..=b'z' => c - b'a',
                c @ b'A'..=b'Z' => c - b'A',
                c @ b'0'..=b'9' => c - b'0' + 26,
                _ => return None,
            };
            place = place.checked_add(u32::from(digit).checked_mul(weight)?)?;
            let limit = bias.threshold(at);
            if u32::from(digit) < limit {
                break;
            }
            (weight, at) = (weight.checked_mul(36 - limit)?, at + 36);
        }
        let count = out.len() as u32 + 1;
        bias.adapt(place - before, count, before == 0);
        next = next.checked_add(place / count)?;
        place %= count;
        out.insert(place as usize, char::from_u32(next)?);
        place += 1;
    }
    Some(out)
}
/// Alles klein und ohne Zeichen, die man nicht sieht. Einzelne Akzente setzt hier noch niemand zusammen, damit gibt es keine Adresse.
fn prepared(text: &str) -> Option<Vec<char>> {
    let mut out = Vec::new();
    for c in text.chars() {
        match c {
            '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' => {}
            'ß' | 'ẞ' => out.extend(['s', 's']),
            'ς' => out.push('σ'),
            '\u{300}'..='\u{36f}' => return None,
            '\u{ff01}'..='\u{ff5e}' => out.extend(char::from_u32(c as u32 - 0xfee0)?.to_lowercase()),
            _ => out.extend(c.to_lowercase()),
        }
    }
    Some(out)
}
const ONLY_HOSTS: u32 = 2;
fn is_host(label: &[char]) -> bool {
    label.iter().all(|&c| !c.is_ascii() || c.is_ascii_alphanumeric() || c == '-') && label.first() != Some(&'-') && label.last() != Some(&'-')
}
fn to_ascii(label: &str, flags: u32) -> Option<String> {
    let ready: Vec<char> = label.chars().collect();
    // Coded already, or it only pretends to be.
    if !label.is_ascii() && label.to_lowercase().starts_with(PREFIX) {
        return None;
    }
    if flags & ONLY_HOSTS != 0 && !is_host(&ready) {
        return None;
    }
    let out = if ready.iter().all(char::is_ascii) { ready.iter().collect() } else { String::from(PREFIX) + &encode(&ready)? };
    (1..=MOST_LABEL).contains(&out.len()).then_some(out)
}
fn to_unicode(label: &str, flags: u32) -> Option<String> {
    if !label.is_ascii() {
        return None;
    }
    let ready = to_ascii(label, flags)?;
    if !ready.get(..4).is_some_and(|start| start.eq_ignore_ascii_case(PREFIX)) {
        return Some(ready);
    }
    let found: String = decode(&ready[4..])?.iter().map(char::to_ascii_lowercase).collect();
    // Was sich nicht genauso zurückschreiben lässt, täuscht etwas vor.
    to_ascii(&found, flags).filter(|back| back.eq_ignore_ascii_case(&ready)).map(|_| found)
}
unsafe fn address(from: *const u16, length: i32, to: *mut u16, size: i32, prepares: bool, each: impl Fn(&str) -> Option<String>) -> i32 {
    if from.is_null() || length < -1 || size < 0 || to.is_null() && size != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let with_end = length == -1;
    let units = core::slice::from_raw_parts(from, if with_end { text::length(from) } else { length as usize });
    let Ok(mut whole) = String::from_utf16(units) else { return fail(ERROR_INVALID_NAME) };
    // One letter outside ASCII, and all of it is prepared, even the parts without.
    if prepares && !whole.is_ascii() {
        let Some(ready) = prepared(&whole) else { return fail(ERROR_INVALID_NAME) };
        whole = ready.into_iter().collect();
    }
    let parts: Vec<&str> = whole.split(['.', '。', '．', '｡']).collect();
    let last = parts.len() - 1;
    let mut out = String::new();
    for (at, part) in parts.iter().enumerate() {
        // Der letzte darf leer sein, dann endet die Adresse mit einem Punkt.
        match each(part).or_else(|| (at > 0 && at == last && part.is_empty()).then(String::new)) {
            Some(part) => out += &part,
            None => return fail(ERROR_INVALID_NAME),
        }
        if at < last {
            out.push('.');
        }
    }
    let mut out: Vec<u16> = out.encode_utf16().collect();
    if with_end {
        out.push(0);
    }
    if size != 0 {
        if out.len() > size as usize {
            return fail(ERROR_INSUFFICIENT_BUFFER);
        }
        core::ptr::copy_nonoverlapping(out.as_ptr(), to, out.len());
    }
    out.len() as i32
}
#[bridge::export]
pub unsafe extern "system" fn IdnToAscii(flags: u32, from: *const u16, length: i32, to: *mut u16, size: i32) -> i32 {
    address(from, length, to, size, true, |label| to_ascii(label, flags))
}
#[bridge::export]
pub unsafe extern "system" fn IdnToUnicode(flags: u32, from: *const u16, length: i32, to: *mut u16, size: i32) -> i32 {
    address(from, length, to, size, false, |label| to_unicode(label, flags))
}

/// Die Fassungen für Text in UTF-8
#[bridge::export]
pub unsafe extern "system" fn GetBinaryTypeA(name: *const u8, kind: *mut u32) -> i32 {
    GetBinaryTypeW(Wide::new(name).at(), kind)
}
