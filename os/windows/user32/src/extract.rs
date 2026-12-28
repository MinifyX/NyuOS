// SPDX-License-Identifier: GPL-2.0-or-later
//! Symbole aus Dateien: Programme, Bibliotheken und `.ico`. Die Datei wird nur gelesen, nie geladen, und jede Stelle darin
//! geprüft. Sie kann beschädigt oder böse sein.
use crate::{image, resource, *};
use client::kernel32::*;
use core::{ptr::null, slice::from_raw_parts};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetFileSizeEx(file: u64, size: *mut nt::Full) -> i32;
    fn CreateFileMappingW(file: u64, security: u64, protect: u32, high: u32, low: u32, name: *const u16) -> u64;
    fn MapViewOfFile(mapping: u64, access: u32, high: u32, low: u32, size: usize) -> *const u8;
    fn UnmapViewOfFile(address: *const u8) -> i32;
}
const HIGH: u32 = 1 << 31;
/// So viele Einträge hat eine Ebene höchstens, die wir ansehen.
const MOST: usize = 4096;

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
struct Program<'a> {
    file: &'a [u8],
    /// Erster Abschnitt und wie viele es sind
    sections: (usize, usize),
    /// Ressourcen in der Datei
    start: usize,
}
impl<'a> Program<'a> {
    fn of(file: &'a [u8]) -> Option<Self> {
        let header = long(file, 0x3c)? as usize;
        if !file.starts_with(b"MZ") || long(file, header)? != 0x4550 {
            return None;
        }
        let first = header + 24 + word(file, header + 20)?;
        // Auch aus 32-Bit-Programmen, dort ist der Kopf 16 Bytes kürzer.
        let directory = header + 24 + if word(file, header + 24)? == 0x20b { 112 } else { 96 };
        let mut all = Program { file, sections: (first, word(file, header + 6)?), start: 0 };
        all.start = all.place(long(file, directory + 16).filter(|&address| address != 0)?)?;
        Some(all)
    }
    fn place(&self, address: u32) -> Option<usize> {
        (0..self.sections.1).find_map(|i| {
            let at = self.sections.0 + 40 * i;
            let inside = address.checked_sub(long(self.file, at + 12)?).filter(|&inside| long(self.file, at + 16).is_some_and(|size| inside < size))?;
            Some(long(self.file, at + 20)? as usize + inside as usize)
        })
    }
    /// Name und Ziel aller Einträge einer Ebene
    fn entries(&self, level: u32) -> impl Iterator<Item = (u32, u32)> + 'a {
        let (file, at) = (self.file, self.start + (level & !HIGH) as usize);
        let count = word(file, at + 12).unwrap_or(0) + word(file, at + 14).unwrap_or(0);
        (0..count.min(MOST)).map_while(move |i| Some((long(file, at + 16 + 8 * i)?, long(file, at + 20 + 8 * i)?)))
    }
    fn names(&self, kind: u16) -> impl Iterator<Item = (u32, u32)> + 'a {
        let level = self.entries(0).find(|entry| entry.0 == kind.into() && entry.1 & HIGH != 0).map(|entry| entry.1);
        level.map(|level| self.entries(level)).into_iter().flatten()
    }
    /// Die Daten unter einem Namen, in der ersten Sprache
    fn data(&self, languages: u32) -> Option<&'a [u8]> {
        let target = self.entries(languages).next().filter(|entry| languages & HIGH != 0 && entry.1 & HIGH == 0)?.1;
        let about = self.start + target as usize;
        let at = self.place(long(self.file, about)?)?;
        self.file.get(at..at.checked_add(long(self.file, about + 4)? as usize)?)
    }
}
/// Gibt den Inhalt der Datei an `work`. `None`: Es gibt sie nicht.
unsafe fn with_file<R>(name: *const u16, work: impl FnOnce(&[u8]) -> R) -> Option<R> {
    if name.is_null() {
        return None;
    }
    // GENERIC_READ, alles teilen, OPEN_EXISTING
    let file = CreateFileW(name, 0x8000_0000, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let mut size = 0;
    GetFileSizeEx(file, &mut size);
    // PAGE_READONLY, FILE_MAP_READ
    let mapping = if size == 0 { 0 } else { CreateFileMappingW(file, 0, 2, 0, 0, null()) };
    let view = if mapping == 0 { null() } else { MapViewOfFile(mapping, 4, 0, 0, 0) };
    let result = work(if view.is_null() { &[] } else { from_raw_parts(view, size as usize) });
    if !view.is_null() {
        UnmapViewOfFile(view);
    }
    if mapping != 0 {
        CloseHandle(mapping);
    }
    CloseHandle(file);
    Some(result)
}
/// Symbole einer Datei in dieser Größe, dazu ihre Nummern. Ohne `icons` nur, wie viele es gibt.
/// Eine negative Stelle ist eine Nummer in den Ressourcen.
unsafe fn extract(bytes: &[u8], index: i32, size: i32, icons: *mut nt::Word, numbers: *mut u32, count: usize) -> u32 {
    // Eine .ico ist eine einzige Gruppe, ihre Einträge sind aber 16 statt 14 Bytes lang.
    if bytes.starts_with(&[0, 0, 1, 0]) {
        if icons.is_null() || count == 0 || index > 0 {
            return icons.is_null().into();
        }
        let all = word(bytes, 4).unwrap_or(0).min(MOST);
        let mut group = bytes[..6.min(bytes.len())].to_vec();
        for i in 0..all {
            let Some(entry) = bytes.get(6 + 16 * i..18 + 16 * i) else { break };
            group.extend_from_slice(entry);
            group.extend((i as u16).to_le_bytes());
        }
        let icon = image::from_file(&group, size, &|number| {
            let at = 6 + 16 * usize::from(number);
            let start = long(bytes, at + 12)? as usize;
            bytes.get(start..start.checked_add(long(bytes, at + 8)? as usize)?)
        });
        return icon.map_or(0, |(icon, number)| {
            icons.write(icon as nt::Word);
            if !numbers.is_null() {
                numbers.write(number.into());
            }
            1
        });
    }
    let Some(all) = Program::of(bytes) else { return 0 };
    let groups = all.names(resource::GROUP_ICON);
    if icons.is_null() {
        return groups.count() as u32;
    }
    let skip = |entry: &(u32, u32)| index < 0 && entry.0 != index.unsigned_abs();
    let mut done = 0;
    for (_, target) in groups.skip_while(skip).skip(index.max(0) as usize).take(count) {
        let found = all.data(target).and_then(|group| image::from_file(group, size, &|number| {
            all.names(resource::ICON).find(|entry| entry.0 == number.into()).and_then(|entry| all.data(entry.1))
        }));
        let Some((icon, number)) = found else { break };
        icons.add(done).write(icon as nt::Word);
        if !numbers.is_null() {
            numbers.add(done).write(number.into());
        }
        done += 1;
    }
    done as u32
}
#[bridge::export]
pub unsafe extern "system" fn PrivateExtractIconsW(file: *const u16, index: i32, width: i32, _height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, _flags: u32) -> u32 {
    if !icons.is_null() {
        (0..count as usize).for_each(|i| icons.add(i).write(0));
    }
    // In der oberen Hälfte kann eine zweite Größe stehen, die gibt es hier nicht.
    let size = if width & 0xffff == 0 { 32 } else { (width & 0xffff).min(1024) };
    match with_file(file, |bytes| extract(bytes, index, size, icons, numbers, count as usize)) {
        Some(count) => count,
        None => u32::MAX,
    }
}
#[bridge::export]
pub unsafe extern "system" fn PrivateExtractIconsA(file: *const u8, index: i32, width: i32, height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, flags: u32) -> u32 {
    if file.is_null() {
        return u32::MAX;
    }
    let mut name = wide(file);
    name.push(0);
    PrivateExtractIconsW(name.as_ptr(), index, width, height, icons, numbers, count, flags)
}
