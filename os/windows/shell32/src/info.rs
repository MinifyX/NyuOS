// SPDX-License-Identifier: GPL-2.0-or-later
//! Was eine Datei ist: Symbol, Name und Art (SHGetFileInfo)
use crate::places;
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use base::text::{from_utf16, slice};
use client::{kernel32::*, Mutex};
use core::ptr::null_mut;
use dateiart::Kind;
use grafik::{Canvas, Path, Scale, Surface};

#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn ImageList_Create(width: i32, height: i32, flags: u32, count: i32, grow: i32) -> u64;
    fn ImageList_Add(list: u64, bitmap: u64, mask: u64) -> i32;
    fn ImageList_ReplaceIcon(list: u64, index: i32, icon: u64) -> i32;
    fn ImageList_GetIcon(list: u64, index: i32, flags: u32) -> u64;
}

/// Feste Bilder in dieser Reihenfolge, dahinter steht das Laufwerk, danach kommen die Symbole einzelner Programme.
const KINDS: [Kind; 15] = [Kind::File, Kind::Folder, Kind::Program, Kind::Library, Kind::Archive, Kind::Text, Kind::Picture, Kind::Sound,
    Kind::Video, Kind::Code, Kind::Print, Kind::Disk, Kind::Paper, Kind::Sheet, Kind::Slides];
const DRIVE: i32 = KINDS.len() as i32;
fn index(kind: Kind) -> i32 {
    KINDS.iter().position(|&one| one == kind).unwrap_or(0) as i32
}
/// So viele Programme bekommen ihr eigenes Symbol, jedes weitere das allgemeine.
const PROGRAMS: usize = 2000;

fn drive(canvas: &mut Canvas, side: i32) {
    let at = |value: i32| value * side * 256 / 160;
    for ([left, top, right, bottom], color) in [([8, 50, 152, 114], 0x86858e), ([18, 60, 142, 104], 0xefeff2), ([118, 77, 134, 91], 0x5f5d66)] {
        let mut path = Path::default();
        path.polygon([(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| (at(x), at(y))));
        canvas.path(path, color);
    }
}
/// Zeichnet auf Weiß und auf Schwarz. Der Unterschied ist, wie durchsichtig ein Punkt ist.
fn drawn(side: i32, work: impl Fn(&mut Canvas)) -> Vec<u32> {
    let on = |back: u32| -> Vec<u32> {
        let Some(mut image) = Surface::scaled(side, side, Scale::ONE, back) else { return Vec::new() };
        work(&mut Canvas::new(&mut image));
        (0..side).flat_map(|y| image.read(y).to_vec()).collect()
    };
    on(0xffffff).into_iter().zip(on(0)).map(|(light, dark)| {
        let part = |color: u32, shift: u32| color >> shift & 255;
        let alpha = 255 - part(light, 8).saturating_sub(part(dark, 8)).min(255);
        let color = |shift: u32| (part(dark, shift) * 255 / alpha.max(1)).min(255) << shift;
        if alpha == 0 { 0 } else { alpha << 24 | color(16) | color(8) | color(0) }
    }).collect()
}
struct Lists {
    /// Große und kleine Bilder, dieselben Stellen in beiden
    both: [u64; 2],
    programs: BTreeMap<Vec<u16>, i32>,
}
/// Es gibt sie einmal je Programm, das sie braucht.
static LISTS: Mutex<Lists> = Mutex::new(Lists { both: [0; 2], programs: BTreeMap::new() });
fn lists() -> [u64; 2] {
    let mut lists = LISTS.lock();
    if lists.both[0] == 0 {
        lists.both = [32, 16].map(|side| unsafe {
            let list = ImageList_Create(side, side, 0x20, 0, 0);
            for at in 0..=KINDS.len() {
                let pixels = match KINDS.get(at) {
                    Some(&kind) => drawn(side, |canvas| dateiart::draw(canvas, kind, 0, 0, side, None)),
                    None => drawn(side, |canvas| drive(canvas, side)),
                };
                let bitmap = gui::CreateBitmap(side, side, 1, 32, pixels.as_ptr().cast());
                ImageList_Add(list, bitmap, 0);
                gui::DeleteObject(bitmap);
            }
            list
        });
    }
    lists.both
}
/// Stelle des Symbols, das ein Programm selbst mitbringt
unsafe fn own_icon(path: &[u16]) -> Option<i32> {
    let key: Vec<u16> = path.iter().map(|&unit| if (65..91).contains(&unit) { unit + 32 } else { unit }).collect();
    let both = lists();
    {
        let lists = LISTS.lock();
        if let Some(&found) = lists.programs.get(&key) {
            return (found >= 0).then_some(found);
        }
        if lists.programs.len() >= PROGRAMS {
            return None;
        }
    }
    let (file, mut icons): (Vec<u16>, _) = (path.iter().copied().chain([0]).collect(), [0 as nt::Word; 2]);
    let [large, small] = &mut icons;
    ExtractIconExW(file.as_ptr(), 0, large, small, 1);
    let mut lists = LISTS.lock();
    // Inzwischen kann es ein anderer Thread geholt haben.
    let found = lists.programs.get(&key).copied().unwrap_or_else(|| {
        let found = if icons.contains(&0) { -1 } else {
            let places = [0, 1].map(|i| ImageList_ReplaceIcon(both[i], -1, client::sign(icons[i])));
            if places[0] == places[1] { places[0] } else { -1 }
        };
        lists.programs.insert(key, found);
        found
    });
    drop(lists);
    icons.into_iter().filter(|&icon| icon != 0).for_each(|icon| _ = DestroyIcon(client::sign(icon)));
    (found >= 0).then_some(found)
}
/// Kleine Bilder und die Stellen für Ordner und Laufwerk
pub fn small_images() -> (u64, i32, i32) {
    (lists()[1], index(Kind::Folder), DRIVE)
}

/// Letzter Teil eines Pfads
pub fn name(path: &[u16]) -> &[u16] {
    let end = path.len() - usize::from(path.last() == Some(&92));
    let start = path[..end].iter().rposition(|&unit| unit == 92 || unit == 47).map_or(0, |at| at + 1);
    if start == end { path } else { &path[start..end] }
}
fn describe(path: &[u16], attributes: u32) -> (i32, String) {
    if path.len() <= 3 && path.get(1) == Some(&58) {
        return (DRIVE, "Lokaler Datenträger".into());
    }
    let (folder, name) = (attributes & 0x10 != 0, name(path));
    // Oft kommt nur die Endung an (`.txt`), deshalb ein Zeichen davor. Sonst gälte sie als Name ohne Endung.
    let kind = Kind::of(&[120].iter().chain(name).copied().collect::<Vec<u16>>(), folder);
    if folder {
        return (index(kind), "Dateiordner".into());
    }
    let name: String = from_utf16(name).collect();
    let ending = name.rsplit_once('.').map_or("", |parts| parts.1);
    let text = match ending.to_lowercase().as_str() {
        "exe" | "com" => "Anwendung".into(),
        "dll" => "Anwendungserweiterung".into(),
        "txt" | "log" => "Textdokument".into(),
        "lnk" => "Verknüpfung".into(),
        "" => "Datei".into(),
        _ => alloc::format!("{}-Datei", ending.to_uppercase()),
    };
    (index(kind), text)
}
/// SHFILEINFOW
#[repr(C)]
pub struct Info {
    icon: nt::Word,
    index: i32,
    attributes: u32,
    name: [u16; 260],
    kind: [u16; 80],
}
fn put(target: &mut [u16], text: impl Iterator<Item = u16>) {
    target.fill(0);
    let room = target.len() - 1;
    target.iter_mut().take(room).zip(text).for_each(|(to, from)| *to = from);
}
/// Liefert mit SHGFI_SYSICONINDEX die Bilderliste, sonst nur, ob es geklappt hat.
#[bridge::export]
pub unsafe extern "system" fn SHGetFileInfoW(path: *const u16, attributes: u32, info: *mut Info, size: u32, flags: u32) -> u64 {
    let given = if flags & 8 != 0 { places::path(path.cast()) } else if path.is_null() { None } else { Some(slice(path).to_vec()) };
    let Some(path) = given else { return 0 };
    let attributes = if flags & 0x10 != 0 { attributes } else {
        let full: Vec<u16> = path.iter().copied().chain([0]).collect();
        let found = GetFileAttributesW(full.as_ptr());
        if found == u32::MAX {
            return 0;
        }
        found
    };
    let (mut kind, text) = describe(&path, attributes);
    let list = lists()[usize::from(flags & 1 != 0)];
    // Wie bei Windows auch mit SHGFI_USEFILEATTRIBUTES, wenn es das Programm wirklich gibt.
    if flags & 0x4100 != 0 && (flags & 0x10 == 0 || path.get(1) == Some(&58)) && kind == index(Kind::Program) {
        kind = own_icon(&path).unwrap_or(kind);
    }
    if info.is_null() || size < 688 {
        return u64::from(info.is_null() && flags & 0x4000 != 0) * list;
    }
    let info = &mut *info;
    if flags & 0x4100 != 0 {
        info.index = kind;
    }
    if flags & 0x100 != 0 {
        info.icon = ImageList_GetIcon(list, kind, 0) as nt::Word;
    }
    if flags & 0x200 != 0 {
        put(&mut info.name, name(&path).iter().copied());
    }
    if flags & 0x400 != 0 {
        put(&mut info.kind, text.encode_utf16());
    }
    if flags & 0x800 != 0 {
        // Kopieren, verschieben, umbenennen, löschen, dazu Ordner im Dateisystem
        info.attributes = 0x4000_0033 | if attributes & 0x10 != 0 { 0x2000_0000 } else { 0 };
    }
    if flags & 0x4000 != 0 { list } else { 1 }
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn DestroyIcon(icon: u64) -> i32;
    fn PrivateExtractIconsW(file: *const u16, index: i32, width: i32, height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, flags: u32) -> u32;
}
/// Symbole in 32 und 16 Punkten. Ohne Listen kommt zurück, wie viele es gibt.
#[bridge::export]
pub unsafe extern "system" fn ExtractIconExW(file: *const u16, index: i32, large: *mut nt::Word, small: *mut nt::Word, count: u32) -> u32 {
    let get = |list: *mut nt::Word, side: i32, count: u32| PrivateExtractIconsW(file, index, side, side, list, null_mut(), count, 0);
    // -1 fragt immer nach der Zahl, auch mit Platz für Symbole.
    if index == -1 {
        for list in [large, small].into_iter().filter(|list| !list.is_null()) {
            (0..count as usize).for_each(|i| list.add(i).write(0));
        }
    }
    if large.is_null() && small.is_null() || count == 0 || index == -1 {
        // Gibt es die Datei nicht, ist die Zahl 0. Nur wer Symbole haben will, bekommt dafür einen Fehler.
        return Some(get(null_mut(), 0, 0)).filter(|&count| count != u32::MAX).unwrap_or(0);
    }
    [(large, 32), (small, 16)].into_iter().filter(|list| !list.0.is_null()).map(|(list, side)| get(list, side, count)).max().unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn ExtractIconExA(file: *const u8, index: i32, large: *mut nt::Word, small: *mut nt::Word, count: u32) -> u32 {
    let name = wide_name(file);
    ExtractIconExW(name.as_ptr(), index, large, small, count)
}
unsafe fn wide_name(name: *const u8) -> Vec<u16> {
    if name.is_null() { Vec::from([0]) } else { base::text::utf16(base::text::from_ansi(slice(name))).chain([0]).collect() }
}
/// Ein einzelnes Symbol. Bei -1 kommt zurück, wie viele es gibt, und 1, wenn die Datei gar keine haben kann.
#[bridge::export]
pub unsafe extern "system" fn ExtractIconW(_instance: u64, file: *const u16, index: i32) -> u64 {
    let count = PrivateExtractIconsW(file, 0, 0, 0, null_mut(), null_mut(), 0, 0);
    if index == -1 {
        return if count == u32::MAX { 0 } else { count.into() };
    }
    let mut icon = 0;
    PrivateExtractIconsW(file, index, 32, 32, &mut icon, null_mut(), 1, 0);
    client::sign(icon)
}
#[bridge::export]
pub unsafe extern "system" fn ExtractIconA(instance: u64, file: *const u8, index: i32) -> u64 {
    let name = wide_name(file);
    ExtractIconW(instance, name.as_ptr(), index)
}
/// Das Symbol zu einer Datei, notfalls das ihrer Art
#[bridge::export]
pub unsafe extern "system" fn ExtractAssociatedIconW(_instance: u64, file: *mut u16, index: *mut u16) -> u64 {
    if file.is_null() || index.is_null() {
        return 0;
    }
    match ExtractIconW(0, file, i32::from(index.read())) {
        icon @ 2.. => icon,
        _ => {
            const ICON: u32 = 0x100;
            let mut info: Info = core::mem::zeroed();
            SHGetFileInfoW(file, 0, &mut info, size_of::<Info>() as u32, ICON);
            info.icon as u64
        }
    }
}
