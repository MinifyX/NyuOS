// SPDX-License-Identifier: GPL-2.0-or-later
//! Ressourcen in einer fertigen Programmdatei austauschen. Geschrieben wird erst am Ende, und dann in eine neue Datei,
//! die an die Stelle der alten tritt.
use crate::{profile::Wide, *};
use alloc::{boxed::Box, collections::BTreeMap, vec};
use client::resource::Id;
use core::ptr::null_mut;
use nt::{access::*, FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_SHARE_READ};

const BAD_FILE: u32 = 193; // ERROR_BAD_EXE_FORMAT
const NO_MEMORY: u32 = 8;
const HIGH: u32 = 1 << 31;

/// Namen stehen in einem Verzeichnis vor den Nummern.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    Text(Vec<u16>),
    Number(u16),
}
impl Name {
    unsafe fn new(name: *const u16) -> Name {
        match Id::from(name) {
            Id::Number(number) => Name::Number(number),
            Id::Text(text) => Name::Text(text.iter().map(|&c| nt::upper(c)).collect()),
        }
    }
}
/// Je Sprache Zeichensatz und Inhalt
type Languages = BTreeMap<u16, (u32, Vec<u8>)>;
type Items = BTreeMap<Name, BTreeMap<Name, Languages>>;
/// Das Handle. An der siebten Stelle steht wie bei Windows der Name der Datei, danach sehen manche Programme.
#[repr(C)]
pub struct Update {
    items: *mut Items,
    unused: [Word; 5],
    file: *mut u16,
}

fn short(file: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(file.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn long(file: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(file.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
fn put(file: &mut [u8], at: usize, value: u32) -> Option<()> {
    file.get_mut(at..at.checked_add(4)?)?.copy_from_slice(&value.to_le_bytes());
    Some(())
}

/// Wo in der Datei steht, was sich ändert
struct Layout {
    /// Die Angaben ab „Magic“
    optional: usize,
    /// Verzeichnisse: Anfang und Größe von Importen, Ressourcen und so weiter
    tables: usize,
    table_count: usize,
    sections: usize,
    count: usize,
    memory_step: u32,
    file_step: u32,
}
const RESOURCES: usize = 2;
const SIGNATURE: usize = 4;
// Plätze in der Beschreibung eines Abschnitts
const VIRTUAL_SIZE: usize = 8;
const ADDRESS: usize = 12;
const RAW_SIZE: usize = 16;
const RAW: usize = 20;
const SECTION: usize = 40;

impl Layout {
    fn of(file: &[u8]) -> Option<Layout> {
        let header = long(file, 60)? as usize;
        if short(file, 0)? != 0x5a4d || long(file, header)? != 0x4550 {
            return None;
        }
        let optional = header + 24;
        let tables = optional + match short(file, optional)? {
            0x10b => 96,
            0x20b => 112,
            _ => return None,
        };
        let layout = Layout { optional, tables, table_count: long(file, tables - 4)?.min(16) as usize,
            sections: optional + usize::from(short(file, header + 20)?), count: short(file, header + 6)?.into(),
            memory_step: long(file, optional + 32)?, file_step: long(file, optional + 36)? };
        let is_step = |step: u32| step.is_power_of_two() && step <= 1 << 20;
        let fits = file.len() >= layout.section(layout.count) && layout.tables + 8 * layout.table_count <= layout.sections;
        (fits && layout.table_count > RESOURCES && is_step(layout.memory_step) && is_step(layout.file_step)).then_some(layout)
    }
    fn section(&self, index: usize) -> usize {
        self.sections + SECTION * index
    }
    /// Abschnitt mit den Ressourcen. Enthält er noch anderes, bleibt er liegen, und es kommt ein neuer dazu.
    fn resources(&self, file: &[u8]) -> Option<usize> {
        let place = long(file, self.tables + 8 * RESOURCES)?;
        (0..self.count).find(|&i| {
            let at = self.section(i);
            let field = |field| long(file, at + field).unwrap_or(0);
            let inside = place.checked_sub(field(ADDRESS)).is_some_and(|inside| inside < field(VIRTUAL_SIZE).max(field(RAW_SIZE)));
            inside && file[at..at + 8] == *b".rsrc\0\0\0"
        })
    }
    /// Stelle in der Datei zu einer Adresse im Speicher
    fn stored(&self, file: &[u8], address: u32) -> Option<usize> {
        (0..self.count).find_map(|i| {
            let at = self.section(i);
            let inside = address.checked_sub(long(file, at + ADDRESS)?)?;
            (inside < long(file, at + RAW_SIZE)?).then_some(long(file, at + RAW)?.checked_add(inside)? as usize)
        })
    }
}

/// Alles, was schon da ist. Kaputte Einträge machen die ganze Datei ungültig, sonst gingen sie still verloren.
fn existing(file: &[u8], layout: &Layout) -> Option<Items> {
    let mut items = Items::new();
    let place = long(file, layout.tables + 8 * RESOURCES)?;
    // Hinter dem Ende der Datei sind nur Nullen, also nichts.
    let Some(tree) = layout.stored(file, place).filter(|_| place != 0).and_then(|start| file.get(start..)).filter(|tree| tree.len() >= 16) else {
        return Some(items);
    };
    let entries = |at: u32| -> Option<Vec<(Name, u32)>> {
        let at = (at & !HIGH) as usize;
        let count = usize::from(short(tree, at + 12)?) + usize::from(short(tree, at + 14)?);
        (0..count).map(|i| {
            let (name, target) = (long(tree, at + 16 + 8 * i)?, long(tree, at + 20 + 8 * i)?);
            if name & HIGH == 0 {
                return Some((Name::Number(name as u16), target));
            }
            let text = (name & !HIGH) as usize;
            let length = usize::from(short(tree, text)?);
            Some((Name::Text((0..length).map(|i| short(tree, text + 2 + 2 * i)).collect::<Option<_>>()?), target))
        }).collect()
    };
    for (kind, names) in entries(0)? {
        for (name, languages) in entries(names)? {
            for (language, data) in entries(languages)? {
                let (Name::Number(language), 0) = (language, data & HIGH) else { return None };
                let data = data as usize;
                let (start, size) = (layout.stored(file, long(tree, data)?)?, long(tree, data + 4)? as usize);
                let content = file.get(start..start.checked_add(size)?)?.to_vec();
                items.entry(kind.clone()).or_default().entry(name.clone()).or_default().insert(language, (long(tree, data + 8)?, content));
            }
        }
    }
    Some(items)
}

/// Schreibt ein Verzeichnis: für jeden Namen, wohin er zeigt. Namen aus Text landen bei `text`.
fn folder<'a>(out: &mut [u8], at: usize, text: &mut usize, entries: impl Iterator<Item = (&'a Name, u32)>) -> Option<()> {
    let mut counts = [0u16; 2];
    for (i, (name, target)) in entries.enumerate() {
        let id = match name {
            Name::Number(number) => {
                counts[1] += 1;
                u32::from(*number)
            }
            Name::Text(name) => {
                counts[0] += 1;
                let start = *text as u32;
                for unit in core::iter::once(name.len() as u16).chain(name.iter().copied()) {
                    out.get_mut(*text..*text + 2)?.copy_from_slice(&unit.to_le_bytes());
                    *text += 2;
                }
                start | HIGH
            }
        };
        put(out, at + 16 + 8 * i, id)?;
        put(out, at + 20 + 8 * i, target)?;
    }
    put(out, at + 8, 4)?; // Fassung 4.0
    put(out, at + 12, u32::from(counts[0]) | u32::from(counts[1]) << 16)
}
/// Verzeichnisse aller drei Stufen, dann die Namen, dann wo der Inhalt liegt, dann der Inhalt. `address`: wo das im Speicher anfängt
fn tree(items: &Items, address: u32) -> Option<Vec<u8>> {
    let size = |count: usize| 16 + 8 * count;
    let text_size = |name: &Name| if let Name::Text(text) = name { 2 + 2 * text.len() } else { 0 };
    let second = size(items.len());
    let third = second + items.values().map(|names| size(names.len())).sum::<usize>();
    let all_names = || items.values().flatten();
    let mut text = third + all_names().map(|(_, languages)| size(languages.len())).sum::<usize>();
    let places = (text + items.keys().chain(all_names().map(|(name, _)| name)).map(text_size).sum::<usize>()).next_multiple_of(8);
    let mut out = vec![0; places + 16 * all_names().map(|(_, languages)| languages.len()).sum::<usize>()];

    let (mut at_second, mut at_third, mut place) = (second, third, places);
    folder(&mut out, 0, &mut text, items.iter().map(|(kind, names)| {
        let target = at_second as u32 | HIGH;
        at_second += size(names.len());
        (kind, target)
    }))?;
    at_second = second;
    for names in items.values() {
        let mut target_third = at_third;
        folder(&mut out, at_second, &mut text, names.iter().map(|(name, languages)| {
            let target = target_third as u32 | HIGH;
            target_third += size(languages.len());
            (name, target)
        }))?;
        at_second += size(names.len());
        for languages in names.values() {
            let numbers: Vec<Name> = languages.keys().map(|&language| Name::Number(language)).collect();
            folder(&mut out, at_third, &mut text, numbers.iter().enumerate().map(|(i, name)| (name, (place + 16 * i) as u32)))?;
            at_third += size(languages.len());
            for (code_page, data) in languages.values() {
                let start = u32::try_from(out.len()).ok()?;
                put(&mut out, place, address.checked_add(start)?)?;
                put(&mut out, place + 4, u32::try_from(data.len()).ok()?)?;
                put(&mut out, place + 8, *code_page)?;
                place += 16;
                out.extend_from_slice(data);
                out.resize(out.len().next_multiple_of(8), 0);
            }
        }
    }
    (out.len() < HIGH as usize).then_some(out)
}

/// Die ganze Datei mit neuen Ressourcen. Was danach liegt, rückt weiter, wenn sie mehr Platz brauchen.
fn rebuilt(mut file: Vec<u8>, items: &Items) -> Option<Vec<u8>> {
    let layout = Layout::of(&file)?;
    // Eine Unterschrift stimmt danach nicht mehr. Sie steht am Ende und fällt weg.
    if layout.table_count > SIGNATURE {
        let table = layout.tables + 8 * SIGNATURE;
        let start = long(&file, table)? as usize;
        if start > layout.section(layout.count) && start < file.len() {
            file.truncate(start);
        }
        put(&mut file, table, 0)?;
        put(&mut file, table + 4, 0)?;
    }
    let found = layout.resources(&file);
    let (index, count) = (found.unwrap_or(layout.count), layout.count + usize::from(found.is_none()));
    let section = layout.section(index);
    if found.is_none() {
        let ends = |file: &[u8], start: usize, size: usize| (0..layout.count).filter_map(|i| {
            long(file, layout.section(i) + start)?.checked_add(long(file, layout.section(i) + size)?)
        }).max().unwrap_or(0);
        // Dafür braucht es eine freie Stelle vor dem ersten Abschnitt.
        let first = (0..layout.count).filter_map(|i| long(&file, layout.section(i) + RAW)).filter(|&raw| raw != 0).min()?;
        if section + SECTION > first as usize || file.get(section..section + SECTION)?.iter().any(|&byte| byte != 0) {
            return None;
        }
        let address = ends(&file, ADDRESS, VIRTUAL_SIZE).max(ends(&file, ADDRESS, RAW_SIZE)).checked_next_multiple_of(layout.memory_step)?;
        let raw = ends(&file, RAW, RAW_SIZE).checked_next_multiple_of(layout.file_step)?;
        file[section..section + 5].copy_from_slice(b".rsrc");
        put(&mut file, section + ADDRESS, address)?;
        put(&mut file, section + RAW, raw)?;
        put(&mut file, section + 36, 0x4000_0040)?; // Daten, nur lesen
        let place = layout.optional - 18;
        file[place..place + 2].copy_from_slice(&(count as u16).to_le_bytes());
    }
    let (address, raw) = (long(&file, section + ADDRESS)?, long(&file, section + RAW)?);
    let (old_raw, old_size) = (long(&file, section + RAW_SIZE)?, long(&file, section + VIRTUAL_SIZE)?);
    let content = tree(items, address)?;
    let length = content.len() as u32;
    // Mitten in der Datei wird der Abschnitt nie kleiner, dann bleibt alles andere, wo es ist.
    let is_last = (0..count).all(|i| long(&file, layout.section(i) + ADDRESS).is_some_and(|other| other <= address));
    let least = |old: u32| if is_last { 0 } else { old };
    let new_raw = length.max(least(old_raw)).checked_next_multiple_of(layout.file_step)?;
    let new_size = length.max(least(old_size));
    let pages = |size: u32| size.checked_next_multiple_of(layout.memory_step);
    let more_pages = pages(new_size.max(new_raw))?.saturating_sub(pages(old_size.max(old_raw))?);
    let more_raw = new_raw.saturating_sub(old_raw);

    // Was hinter dem Abschnitt steht, auch wenn kein Abschnitt es nennt, bleibt erhalten.
    file.resize(file.len().max(raw as usize), 0);
    let rest = file.split_off((raw.checked_add(old_raw)? as usize).min(file.len()));
    file.truncate(raw as usize);
    file.extend_from_slice(&content);
    file.resize(raw as usize + new_raw as usize, 0);
    file.extend_from_slice(&rest);

    put(&mut file, section + VIRTUAL_SIZE, new_size)?;
    put(&mut file, section + RAW_SIZE, new_raw)?;
    for at in (0..count).filter(|&i| i != index).map(|i| layout.section(i)) {
        let (other, other_raw) = (long(&file, at + ADDRESS)?, long(&file, at + RAW)?);
        if other > address {
            put(&mut file, at + ADDRESS, other.checked_add(more_pages)?)?;
        }
        if other_raw > raw {
            put(&mut file, at + RAW, other_raw.checked_add(more_raw)?)?;
        }
    }
    for at in (0..layout.table_count).filter(|&i| i != RESOURCES && i != SIGNATURE).map(|i| layout.tables + 8 * i) {
        let place = long(&file, at)?;
        if place > address {
            put(&mut file, at, place.checked_add(more_pages)?)?;
        }
    }
    put(&mut file, layout.tables + 8 * RESOURCES, address)?;
    put(&mut file, layout.tables + 8 * RESOURCES + 4, length)?;
    // Größe des Ganzen im Speicher. Die Prüfsumme gilt nicht mehr, 0 heißt „keine“.
    let end = (0..count).filter_map(|i| {
        long(&file, layout.section(i) + ADDRESS)?.checked_add(long(&file, layout.section(i) + VIRTUAL_SIZE)?)
    }).max()?;
    put(&mut file, layout.optional + 56, pages(end)?)?;
    put(&mut file, layout.optional + 64, 0)?;
    Some(file)
}

unsafe fn load(name: &[u16]) -> Result<Vec<u8>, u32> {
    const FILE_INVALID: u32 = 1006;
    const CUT_OFF: u32 = 38;
    let file = file::open(name, GENERIC_READ, FILE_SHARE_READ, FILE_OPEN, FILE_NON_DIRECTORY_FILE).map_err(|status| {
        done(status);
        client::last_error()
    })?;
    let (mut size, mut count, mut data) = (0, 0, Vec::new());
    let result = if file::GetFileSizeEx(file, &mut size) == 0 {
        Err(client::last_error())
    } else if size == 0 {
        Err(FILE_INVALID)
    } else if size >= u64::from(HIGH) || data.try_reserve_exact(size as usize).is_err() {
        Err(NO_MEMORY)
    } else {
        data.resize(size as usize, 0u8);
        match file::ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, null_mut()) {
            0 => Err(client::last_error()),
            _ if u64::from(count) != size => Err(CUT_OFF),
            _ => Ok(()),
        }
    };
    NtClose(file);
    result.map(|()| data)
}
unsafe fn store(name: *const u16, data: &[u8]) -> i32 {
    let path = text::slice(name);
    let end = path.iter().rposition(|&c| c == b'\\'.into() || c == b'/'.into());
    let mut folder = end.map_or_else(|| vec![b'.'.into()], |end| path[..=end].to_vec());
    folder.push(0);
    let prefix = [b'R', b'C', b'X', 0].map(u16::from);
    let mut other = [0u16; 261];
    if change::GetTempFileNameW(folder.as_ptr(), prefix.as_ptr(), 0, other.as_mut_ptr()) == 0 {
        return 0;
    }
    let (mut count, mut result) = (0, 0);
    let file = file::CreateFileW(other.as_ptr(), GENERIC_WRITE, 0, 0, 3, 0, 0);
    if file != INVALID_HANDLE {
        result = file::WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, null_mut());
        NtClose(file);
    }
    if result == 0 || change::MoveFileExW(other.as_ptr(), name, 1) == 0 {
        let error = client::last_error();
        change::DeleteFileW(other.as_ptr());
        return fail(error);
    }
    1
}

#[bridge::export]
pub unsafe extern "system" fn BeginUpdateResourceW(name: *const u16, forget_old: i32) -> *mut Update {
    let name = text::slice(name);
    let items = load(name).and_then(|file| {
        let layout = Layout::of(&file).ok_or(BAD_FILE)?;
        if forget_old != 0 { Ok(Items::new()) } else { existing(&file, &layout).ok_or(BAD_FILE) }
    });
    let items = match items {
        Ok(items) => items,
        Err(error) => {
            fail(error);
            return null_mut();
        }
    };
    let update = memory::GlobalAlloc(0x40, size_of::<Update>()).cast::<Update>();
    let file = memory::GlobalAlloc(0x40, 2 * name.len() + 2).cast::<u16>();
    if update.is_null() || file.is_null() {
        for place in [update.cast(), file.cast()].into_iter().filter(|place: &*mut u8| !place.is_null()) {
            memory::GlobalFree(place);
        }
        fail(NO_MEMORY);
        return null_mut();
    }
    core::ptr::copy_nonoverlapping(name.as_ptr(), file, name.len());
    update.write(Update { items: Box::into_raw(Box::new(items)), unused: [0; 5], file });
    update
}
#[bridge::export]
pub unsafe extern "system" fn BeginUpdateResourceA(name: *const u8, forget_old: i32) -> *mut Update {
    BeginUpdateResourceW(Wide::new(name).at(), forget_old)
}
/// Ohne Inhalt verschwindet der Eintrag.
#[bridge::export]
pub unsafe extern "system" fn UpdateResourceW(update: *mut Update, kind: *const u16, name: *const u16, language: u16,
    data: *const u8, size: u32) -> i32 {
    if update.is_null() {
        return fail(6);
    }
    let items = &mut *(*update).items;
    let (kind, name) = (Name::new(kind), Name::new(name));
    if !data.is_null() && size != 0 {
        let content = core::slice::from_raw_parts(data, size as usize).to_vec();
        items.entry(kind).or_default().entry(name).or_default().insert(language, (0, content));
        return 1;
    }
    let removed = items.get_mut(&kind).and_then(|names| names.get_mut(&name)?.remove(&language));
    if removed.is_none() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    items.retain(|_, names| {
        names.retain(|_, languages| !languages.is_empty());
        !names.is_empty()
    });
    1
}
#[bridge::export]
pub unsafe extern "system" fn UpdateResourceA(update: *mut Update, kind: *const u8, name: *const u8, language: u16,
    data: *const u8, size: u32) -> i32 {
    let (kind, name) = (resource::widen(kind), resource::widen(name));
    UpdateResourceW(update, kind.1, name.1, language, data, size)
}
#[bridge::export]
pub unsafe extern "system" fn EndUpdateResourceW(update: *mut Update, discard: i32) -> i32 {
    if update.is_null() {
        return fail(6);
    }
    let Update { items, file, .. } = update.read();
    let items = Box::from_raw(items);
    let result = if discard != 0 {
        1
    } else {
        match load(text::slice(file)).and_then(|old| rebuilt(old, &items).ok_or(BAD_FILE)) {
            Ok(new) => store(file, &new),
            Err(error) => fail(error),
        }
    };
    memory::GlobalFree(file.cast());
    memory::GlobalFree(update.cast());
    result
}
#[bridge::export]
pub unsafe extern "system" fn EndUpdateResourceA(update: *mut Update, discard: i32) -> i32 {
    EndUpdateResourceW(update, discard)
}
