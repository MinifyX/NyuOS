// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte mit Längenangabe (UNICODE_STRING, ANSI_STRING) und ein paar kleine Helfer, die Programme direkt hier holen.
use crate::*;
use core::ptr::{copy_nonoverlapping, null_mut};

/// Letzter Fehler im TEB
const LAST_ERROR: u64 = if size_of::<Word>() == 8 { 0x68 } else { 0x34 };

/// UNICODE_STRING oder ANSI_STRING. Beide Längen zählen Bytes, `most` darf eine Null am Ende einschließen.
#[repr(C)]
pub struct Counted<T> {
    pub length: u16,
    pub most: u16,
    pub text: *mut T,
}
impl Counted<u16> {
    unsafe fn units(&self) -> &[u16] {
        if self.text.is_null() { &[] } else { core::slice::from_raw_parts(self.text, usize::from(self.length) / 2) }
    }
}
/// Längste Angabe, die noch Platz für die Null lässt
unsafe fn init<T: Default + PartialEq>(target: *mut Counted<T>, text: *mut T) {
    let (size, mut count) = (size_of::<T>(), 0);
    while !text.is_null() && text.add(count).read() != T::default() {
        count += 1;
    }
    let length = (count * size).min(0xffff & !(size - 1)).min(0x1_0000 - 2 * size);
    let most = if text.is_null() { 0 } else { length + size };
    target.write(Counted { length: length as u16, most: most as u16, text });
}
#[bridge::export]
pub unsafe extern "system" fn RtlInitUnicodeString(target: *mut Counted<u16>, text: *mut u16) {
    init(target, text);
}
#[bridge::export]
pub unsafe extern "system" fn RtlInitAnsiString(target: *mut Counted<u8>, text: *mut u8) {
    init(target, text);
}
#[bridge::export]
pub unsafe extern "system" fn RtlFreeUnicodeString(text: *mut Counted<u16>) {
    if !(*text).text.is_null() {
        heap::RtlFreeHeap(own_heap(), 0, (*text).text.cast());
    }
    text.write(Counted { length: 0, most: 0, text: null_mut() });
}
fn own_heap() -> *mut heap::Heap {
    &raw mut heap::MAIN
}
use nt::upper;
fn order(one: &[u16], two: &[u16], fold: bool) -> i32 {
    let key = |c: &u16| if fold { upper(*c) } else { *c };
    let differing = one.iter().zip(two).map(|(a, b)| i32::from(key(a)) - i32::from(key(b))).find(|&by| by != 0);
    differing.unwrap_or(one.len() as i32 - two.len() as i32)
}
#[bridge::export]
pub unsafe extern "system" fn RtlCompareUnicodeString(one: *const Counted<u16>, two: *const Counted<u16>, fold: u8) -> i32 {
    order((*one).units(), (*two).units(), fold != 0)
}
#[bridge::export]
pub unsafe extern "system" fn RtlEqualUnicodeString(one: *const Counted<u16>, two: *const Counted<u16>, fold: u8) -> u8 {
    u8::from((*one).length == (*two).length && order((*one).units(), (*two).units(), fold != 0) == 0)
}
/// `flags`: 1 = mit Null am Ende, 2 = auch einen leeren Text anlegen
#[bridge::export]
pub unsafe extern "system" fn RtlDuplicateUnicodeString(flags: u32, from: *const Counted<u16>, to: *mut Counted<u16>) -> Status {
    if flags & !3 != 0 || flags & 3 == 2 || from.is_null() || to.is_null() {
        return Status::INVALID_PARAMETER;
    }
    let units = (*from).units();
    if units.is_empty() && flags & 2 == 0 {
        to.write(Counted { length: 0, most: 0, text: null_mut() });
        return Status::SUCCESS;
    }
    let end = usize::from(flags & 1 != 0);
    let text: *mut u16 = heap::RtlAllocateHeap(own_heap(), 0, 2 * (units.len() + end)).cast();
    if text.is_null() {
        return Status::NO_MEMORY;
    }
    copy_nonoverlapping(units.as_ptr(), text, units.len());
    if end != 0 {
        text.add(units.len()).write(0);
    }
    to.write(Counted { length: 2 * units.len() as u16, most: 2 * (units.len() + end) as u16, text });
    Status::SUCCESS
}
/// Die Zeichenart der Programme ist hier UTF-8, siehe `kernel32`.
#[bridge::export]
pub unsafe extern "system" fn RtlAnsiStringToUnicodeString(to: *mut Counted<u16>, from: *const Counted<u8>, allocate: u8) -> Status {
    let bytes = if (*from).text.is_null() { &[][..] } else { core::slice::from_raw_parts((*from).text, (*from).length.into()) };
    let units: alloc::vec::Vec<u16> = alloc::string::String::from_utf8_lossy(bytes).encode_utf16().collect();
    let needed = 2 * (units.len() + 1);
    if needed > 0xffff {
        return Status(0xc000_00f0); // STATUS_INVALID_PARAMETER_2
    }
    let to = &mut *to;
    if allocate != 0 {
        to.text = heap::RtlAllocateHeap(own_heap(), 0, needed).cast();
        if to.text.is_null() {
            return Status::NO_MEMORY;
        }
        to.most = needed as u16;
    }
    to.length = needed as u16 - 2;
    if usize::from(to.most) < needed {
        return Status::BUFFER_OVERFLOW;
    }
    copy_nonoverlapping(units.as_ptr(), to.text, units.len());
    to.text.add(units.len()).write(0);
    Status::SUCCESS
}

#[bridge::export]
pub extern "system" fn RtlGetLastWin32Error() -> u32 {
    unsafe { base::thread_field::<u32>(LAST_ERROR).read() }
}
#[bridge::export]
pub extern "system" fn RtlSetLastWin32Error(error: u32) {
    unsafe { base::thread_field::<u32>(LAST_ERROR).write(error) }
}
#[bridge::export]
pub unsafe extern "system" fn RtlQueryPerformanceCounter(count: *mut nt::Full) -> i32 {
    NtQueryPerformanceCounter(count, null_mut());
    1
}
/// Wie viele Bytes am Anfang gleich sind
#[bridge::export]
pub unsafe extern "system" fn RtlCompareMemory(one: *const u8, two: *const u8, length: usize) -> usize {
    (0..length).take_while(|&i| one.add(i).read() == two.add(i).read()).count()
}
#[bridge::export]
pub unsafe extern "system" fn RtlRunOnceInitialize(once: *mut usize) {
    once.write(0);
}

/// Aus `C:\datei` wird `\??\C:\datei`. `part` zeigt danach auf den letzten Teil, `relative` bleibt leer: Der Name ist immer vollständig.
#[bridge::export]
pub unsafe extern "system" fn RtlDosPathNameToNtPathName_U_WithStatus(name: *const u16, to: *mut Counted<u16>, part: *mut *mut u16, relative: *mut [usize; 4]) -> Status {
    let units = if name.is_null() { &[][..] } else { core::slice::from_raw_parts(name, (0..).take_while(|&i| name.add(i).read() != 0).count()) };
    // Geräte heißen überall gleich, und Freigaben im Netz liegen unter `UNC`.
    let (start, full) = match units {
        _ if path::same(units, "NUL") => (r"\??\", Some(units.to_vec())),
        [path::BACKSLASH, path::BACKSLASH, first, ..] if ![b'?', b'.'].map(u16::from).contains(first) => (r"\??\UNC\", Some(units[2..].to_vec())),
        _ => (r"\??\", path::full_path(units)),
    };
    let Some(full) = full else { return Status::OBJECT_NAME_INVALID };
    let full: alloc::vec::Vec<u16> = start.encode_utf16().chain(full).collect();
    if 2 * full.len() + 2 > 0xffff {
        return Status(0xc000_0106); // STATUS_NAME_TOO_LONG
    }
    let text: *mut u16 = heap::RtlAllocateHeap(own_heap(), 0, 2 * (full.len() + 1)).cast();
    if text.is_null() {
        return Status::NO_MEMORY;
    }
    copy_nonoverlapping(full.as_ptr(), text, full.len());
    text.add(full.len()).write(0);
    to.write(Counted { length: 2 * full.len() as u16, most: 2 * full.len() as u16 + 2, text });
    if !part.is_null() {
        let at = full.iter().rposition(|&c| c == path::BACKSLASH).map_or(0, |at| at + 1);
        part.write(if at < full.len() && !path::same(units, "NUL") { text.add(at) } else { null_mut() });
    }
    if !relative.is_null() {
        relative.write([0; 4]);
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlDosPathNameToNtPathName_U(name: *const u16, to: *mut Counted<u16>, part: *mut *mut u16, relative: *mut [usize; 4]) -> u8 {
    u8::from(RtlDosPathNameToNtPathName_U_WithStatus(name, to, part, relative).0 >> 31 == 0)
}
/// Ordner für Namen wie `\BaseNamedObjects` kann noch niemand öffnen oder auflisten.
#[bridge::export]
pub extern "system" fn NtOpenDirectoryObject(_handle: *mut Word, _access: u32, _attributes: usize) -> Status {
    Status::NOT_SUPPORTED
}
#[bridge::export]
pub extern "system" fn NtQueryDirectoryObject(_handle: u64, _buffer: usize, _length: u32, _single: u8, _restart: u8, _context: usize, _used: usize) -> Status {
    Status::NOT_SUPPORTED
}

impl Counted<u8> {
    unsafe fn bytes(&self) -> &[u8] {
        if self.text.is_null() { &[] } else { core::slice::from_raw_parts(self.text, self.length.into()) }
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlInitString(target: *mut Counted<u8>, text: *mut u8) {
    init(target, text);
}
#[bridge::export]
pub unsafe extern "system" fn RtlCompareString(one: *const Counted<u8>, two: *const Counted<u8>, fold: u8) -> i32 {
    let key = |c: u8| if fold != 0 { c.to_ascii_uppercase() } else { c };
    let (one, two) = ((*one).bytes(), (*two).bytes());
    let differing = one.iter().zip(two).map(|(&a, &b)| i32::from(key(a)) - i32::from(key(b))).find(|&by| by != 0);
    differing.unwrap_or(one.len() as i32 - two.len() as i32)
}
#[bridge::export]
pub unsafe extern "system" fn RtlEqualString(one: *const Counted<u8>, two: *const Counted<u8>, fold: u8) -> u8 {
    (RtlCompareString(one, two, fold) == 0).into()
}
/// Kopiert in Großbuchstaben, was Platz hat.
#[bridge::export]
pub unsafe extern "system" fn RtlUpperString(target: *mut Counted<u8>, from: *const Counted<u8>) {
    let from = (*from).bytes();
    let count = from.len().min((*target).most.into());
    from[..count].iter().enumerate().for_each(|(i, byte)| (*target).text.add(i).write(byte.to_ascii_uppercase()));
    (*target).length = count as u16;
}
#[bridge::export]
pub extern "system" fn RtlUpcaseUnicodeChar(unit: u16) -> u16 {
    upper(unit)
}
/// Liest ein Zeichen und rückt dahinter.
#[bridge::export]
pub unsafe extern "system" fn RtlAnsiCharToUnicodeChar(text: *mut *const u8) -> u16 {
    let first = (*text).read();
    let length = match first { 0xc0..=0xdf => 2, 0xe0..=0xef => 3, 0xf0..=0xf7 => 4, _ => 1 };
    let count = (1..length).take_while(|&i| (*text).add(i).read() & 0xc0 == 0x80).count() + 1;
    let bytes = core::slice::from_raw_parts(*text, count);
    *text = (*text).add(count);
    base::text::from_ansi(bytes).next().and_then(|c| u16::try_from(u32::from(c)).ok()).unwrap_or(0xfffd)
}
// Was nicht passt, fehlt still. Der Platz zählt in Bytes.
#[bridge::export]
pub unsafe extern "system" fn RtlMultiByteToUnicodeN(target: *mut u16, room: u32, written: *mut u32, from: *const u8, length: u32) -> Status {
    let units = base::text::utf16(base::text::from_ansi(core::slice::from_raw_parts(from, length as usize)));
    let count = units.take(room as usize / 2).enumerate().map(|(i, unit)| target.add(i).write(unit)).count();
    if !written.is_null() {
        written.write(2 * count as u32);
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlUnicodeToMultiByteN(target: *mut u8, room: u32, written: *mut u32, from: *const u16, length: u32) -> Status {
    let mut count = 0;
    for c in base::text::from_utf16(core::slice::from_raw_parts(from, length as usize / 2)) {
        let mut bytes = [0; 4];
        let bytes = c.encode_utf8(&mut bytes).as_bytes();
        // Kein halbes Zeichen
        if count + bytes.len() > room as usize {
            break;
        }
        copy_nonoverlapping(bytes.as_ptr(), target.add(count), bytes.len());
        count += bytes.len();
    }
    if !written.is_null() {
        written.write(count as u32);
    }
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlMultiByteToUnicodeSize(size: *mut u32, from: *const u8, length: u32) -> Status {
    size.write(2 * base::text::utf16(base::text::from_ansi(core::slice::from_raw_parts(from, length as usize))).count() as u32);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlUnicodeToMultiByteSize(size: *mut u32, from: *const u16, length: u32) -> Status {
    size.write(base::text::from_utf16(core::slice::from_raw_parts(from, length as usize / 2)).map(|c| c.len_utf8() as u32).sum());
    Status::SUCCESS
}

/// Passt ein Name zu einem Muster? Außer `*` und `?` gibt es `<`, `>` und `"` für die Regeln von DOS: `<` nimmt alles bis zum letzten Punkt,
/// `>` ein Zeichen, das vor einem Punkt oder am Ende fehlen darf, `"` einen Punkt oder das Ende.
/// Mit allen kurzen Mustern und Namen an echtem Windows verglichen. Verfolgt alle möglichen Stellen im Muster auf einmal, damit kein Muster
/// aus vielen Sternen lange rechnet.
#[bridge::export]
pub unsafe extern "system" fn RtlIsNameInExpression(pattern: *const nt::NativeText, name: *const nt::NativeText, any_case: u8, _table: u64) -> u8 {
    let units = |text: *const nt::NativeText| core::slice::from_raw_parts((*text).start, usize::from((*text).length) / 2);
    let (pattern, name) = (units(pattern), units(name));
    if pattern == [b'*'.into()] {
        return 1;
    }
    let is = |unit: u16, wanted: u8| unit == u16::from(wanted);
    let last_dot = name.iter().rposition(|&unit| is(unit, b'.'));
    let [mut on, mut next] = [(); 2].map(|()| alloc::vec![false; pattern.len() + 1]);
    on[0] = true;
    for at in 0..=name.len() {
        let unit = name.get(at).copied();
        let is_dot = unit.is_some_and(|unit| is(unit, b'.'));
        next.fill(false);
        for (place, &wanted) in pattern.iter().enumerate() {
            if !on[place] {
                continue;
            }
            let [star, old_star, old_one, old_dot] = [b'*', b'<', b'>', b'"'].map(|sign| is(wanted, sign));
            if star || old_star || old_one && (is_dot || unit.is_none()) || old_dot && unit.is_none() {
                on[place + 1] = true;
            }
            let Some(unit) = unit else { continue };
            if star || old_star && last_dot != Some(at) {
                next[place] = true;
            } else if old_star || is(wanted, b'?') || old_dot && is_dot || old_one && (!is_dot || at + 1 == name.len())
                || wanted == unit || any_case != 0 && RtlUpcaseUnicodeChar(wanted) == RtlUpcaseUnicodeChar(unit) {
                next[place + 1] = true;
            }
        }
        if unit.is_none() {
            break;
        }
        core::mem::swap(&mut on, &mut next);
    }
    on[pattern.len()].into()
}
