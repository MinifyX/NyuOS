// SPDX-License-Identifier: GPL-2.0-or-later
//! Orte als Kennung (ITEMIDLIST) und der Dialog zum Aussuchen eines Ordners
//!
//! Eine Kennung ist für Programme undurchsichtig. Unsere hat einen Eintrag: Länge, Zeichen, Pfad.
use crate::{folder_path, info, INVALID};
use alloc::{boxed::Box, vec::Vec};
use base::text::slice;
use client::{kernel32::*, ntdll::*, Found, Mutex, NO_HANDLE};
use gui::{template::*, *};

const MARK: [u16; 2] = [0x4e59, 0x5531];
/// Liest den Pfad aus einer unserer Kennungen, andere liefern `None`.
pub unsafe fn path(list: *const u8) -> Option<Vec<u16>> {
    let words = list.cast::<u16>();
    if list.is_null() || words.read_unaligned() < 8 || [1, 2].map(|at| words.add(at).read_unaligned()) != MARK {
        return None;
    }
    let count = usize::from(words.read_unaligned()) / 2 - 3;
    Some((0..count).map(|at| words.add(3 + at).read_unaligned()).collect())
}
/// Der Speicher gehört danach dem Programm (`CoTaskMemFree`).
pub unsafe fn make(path: &[u16]) -> *mut u8 {
    let size = 6 + 2 * path.len();
    let block = RtlAllocateHeap(client::heap(), 8, size + 2);
    if !block.is_null() {
        let words = block.cast::<u16>();
        for (at, unit) in [size as u16].iter().chain(&MARK).chain(path).enumerate() {
            words.add(at).write(*unit);
        }
    }
    block
}
#[bridge::export]
pub unsafe extern "system" fn SHGetSpecialFolderLocation(_owner: u64, number: i32, list: *mut *mut u8) -> i32 {
    list.write(core::ptr::null_mut());
    let Some(mut path) = folder_path(number) else { return INVALID };
    path.pop();
    list.write(make(&path));
    0
}
/// Dasselbe, nur kommt die Liste selbst zurück. Setups von NSIS rufen das über die Nummer 89 und prüfen nicht, ob es sie gibt.
#[bridge::export]
pub unsafe extern "system" fn SHCloneSpecialIDList(owner: u64, number: i32, create: i32) -> *mut u8 {
    let mut list = core::ptr::null_mut();
    SHGetSpecialFolderLocation(owner, number | if create != 0 { 0x8000 } else { 0 }, &mut list);
    list
}
#[bridge::export]
pub unsafe extern "system" fn SHGetPathFromIDListEx(list: *const u8, target: *mut u16, size: u32, _flags: u32) -> i32 {
    match path(list) {
        Some(path) if path.len() < size as usize => {
            core::ptr::copy_nonoverlapping(path.as_ptr(), target, path.len());
            target.add(path.len()).write(0);
            1
        }
        _ => {
            if size > 0 {
                target.write(0);
            }
            0
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn SHGetPathFromIDListW(list: *const u8, target: *mut u16) -> i32 {
    SHGetPathFromIDListEx(list, target, 260, 0)
}
/// Der Speicher gehört danach dem Programm (`CoTaskMemFree`).
#[bridge::export]
pub unsafe extern "system" fn SHGetNameFromIDList(list: *const u8, kind: u32, name: *mut *mut u16) -> i32 {
    const SHOWN: u32 = 0;
    const FULL: [u32; 3] = [0x8002_8000, 0x8004_c000, 0x8005_8000]; // zum Einlesen, zum Bearbeiten, als Pfad
    if name.is_null() {
        return INVALID;
    }
    name.write(core::ptr::null_mut());
    let Some(path) = path(list) else { return INVALID };
    let shown = match path.iter().rposition(|&unit| unit == 92) {
        Some(at) if at + 1 < path.len() => &path[at + 1..],
        _ => &path[..],
    };
    let text = match kind {
        SHOWN => shown,
        _ if FULL.contains(&kind) => &path[..],
        _ => return INVALID,
    };
    let block = RtlAllocateHeap(client::heap(), 8, 2 * text.len() + 2).cast::<u16>();
    if block.is_null() {
        return 0x8007_000e_u32 as i32; // E_OUTOFMEMORY
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), block, text.len());
    name.write(block);
    0
}
/// `null`, wenn es den Pfad nicht gibt, wie unter Windows
#[bridge::export]
pub unsafe extern "system" fn ILCreateFromPathW(name: *const u16) -> *mut u8 {
    if name.is_null() || slice(name).is_empty() {
        return core::ptr::null_mut();
    }
    let mut path = assoc::full(slice(name), &[]);
    if path.len() > 3 && path.last() == Some(&92) {
        path.pop();
    }
    let ended: Vec<u16> = path.iter().copied().chain([0]).collect();
    if GetFileAttributesW(ended.as_ptr()) == u32::MAX { core::ptr::null_mut() } else { make(&path) }
}
#[bridge::export]
pub unsafe extern "system" fn ILFree(list: *mut u8) {
    if !list.is_null() {
        RtlFreeHeap(client::heap(), 0, list);
    }
}
/// Den Schreibtisch als COM-Objekt gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn SHGetDesktopFolder(folder: *mut u64) -> i32 {
    folder.write(0);
    0x8000_4001_u32 as i32 // E_NOTIMPL
}

/// BROWSEINFOW
#[repr(C)]
pub struct Browse {
    owner: nt::Word,
    root: *const u8,
    name: *mut u16,
    title: *const u16,
    flags: u32,
    callback: Option<unsafe extern "system" fn(nt::Word, u32, nt::SignedWord, nt::SignedWord) -> i32>,
    parameter: nt::SignedWord,
    image: i32,
}
struct Chooser {
    given: *mut Browse,
    /// Pfad jedes Knotens, der Baum kennt nur die Nummer.
    paths: Vec<Vec<u16>>,
    tree: u64,
    result: Option<Vec<u16>>,
}
/// Offene Dialoge und ihre Daten
static OPEN: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
unsafe fn chooser(dialog: u64) -> Option<&'static mut Chooser> {
    let found = OPEN.lock().iter().find(|open| open.0 == dialog).map(|open| open.1);
    found.map(|place| &mut *(place as *mut Chooser))
}
/// TVITEMW, davor beim Einfügen Vater und Vorgänger
#[repr(C)]
#[derive(Default)]
struct Node {
    parent: nt::Word,
    after: nt::Word,
    mask: u32,
    item: nt::Word,
    state: u32,
    state_mask: u32,
    text: nt::Word,
    size: i32,
    image: i32,
    selected: i32,
    children: i32,
    data: nt::SignedWord,
}
const TREE: u64 = 100;
/// TVI_LAST
const LAST: nt::Word = -0xfffe as nt::SignedWord as nt::Word;

unsafe fn has_folders(path: &[u16]) -> bool {
    !folders(path, true).is_empty()
}
unsafe fn folders(path: &[u16], first: bool) -> Vec<Vec<u16>> {
    let slash = if path.last() == Some(&92) { None } else { Some(92) };
    let pattern: Vec<u16> = path.iter().copied().chain(slash).chain([42, 0]).collect();
    let mut found = Found::EMPTY;
    let handle = FindFirstFileW(pattern.as_ptr(), &mut found);
    let mut all: Vec<Vec<u16>> = Vec::new();
    if handle == NO_HANDLE {
        return all;
    }
    loop {
        if found.is_folder() && !matches!(found.name(), [46] | [46, 46]) {
            all.push(found.name().to_vec());
            if first {
                break;
            }
        }
        if FindNextFileW(handle, &mut found) == 0 {
            break;
        }
    }
    FindClose(handle);
    all.sort_by_key(|name| base::text::from_utf16(name).flat_map(char::to_lowercase).collect::<Vec<_>>());
    all
}
unsafe fn add(own: &mut Chooser, parent: u64, path: Vec<u16>, image: i32) -> u64 {
    let label: Vec<u16> = info::name(&path).iter().copied().chain([0]).collect();
    let children = has_folders(&path).into();
    own.paths.push(path);
    let node = Node { parent: parent as nt::Word, after: LAST, mask: 0x67, text: (label.as_ptr() as u64) as nt::Word, image, selected: image, children,
        data: (own.paths.len() as i64 - 1) as nt::SignedWord, ..Node::default() };
    SendMessageW(own.tree, 0x1132, 0, &raw const node as i64) as u64
}
unsafe fn next(tree: u64, kind: u64, item: u64) -> u64 {
    SendMessageW(tree, 0x110a, kind, item as i64) as u64
}
unsafe fn node_path(own: &Chooser, item: u64) -> Option<Vec<u16>> {
    if item == 0 {
        return None;
    }
    let mut node = Node { mask: 4, item: item as nt::Word, ..Node::default() };
    SendMessageW(own.tree, 0x113e, 0, &raw mut node.mask as i64);
    own.paths.get(node.data as usize).cloned()
}
/// Ordner darunter erst beim Aufklappen lesen
unsafe fn fill_node(own: &mut Chooser, item: u64) {
    if next(own.tree, 4, item) != 0 {
        return;
    }
    let Some(path) = node_path(own, item) else { return };
    let (_, folder, _) = info::small_images();
    for name in folders(&path, false) {
        let slash = if path.last() == Some(&92) { None } else { Some(92) };
        add(own, item, path.iter().copied().chain(slash).chain(name).collect(), folder);
    }
}
/// Klappt den Weg bis zu einem Ordner auf und wählt ihn.
unsafe fn select(own: &mut Chooser, wanted: &[u16]) {
    let low = |path: &[u16]| base::text::from_utf16(path).flat_map(char::to_lowercase).collect::<Vec<_>>();
    let wanted = low(wanted.strip_suffix(&[92]).unwrap_or(wanted));
    let mut item = next(own.tree, 0, 0);
    let mut best = 0;
    while item != 0 {
        let path = low(&node_path(own, item).unwrap_or_default());
        let path = path.strip_suffix(&['\\']).unwrap_or(&path);
        match wanted.strip_prefix(path) {
            Some([]) => {
                best = item;
                break;
            }
            Some(['\\', ..]) => {
                best = item;
                fill_node(own, item);
                item = next(own.tree, 4, item);
            }
            _ => item = next(own.tree, 1, item),
        }
    }
    if best != 0 {
        SendMessageW(own.tree, 0x110b, 9, best as i64);
        SendMessageW(own.tree, 0x1114, 0, best as i64);
    }
}
unsafe fn call(dialog: u64, own: &Chooser, message: u32, value: i64) {
    let (callback, parameter) = ((*own.given).callback, (*own.given).parameter);
    if let Some(callback) = callback {
        callback(dialog as nt::Word, message, value as nt::SignedWord, parameter);
    }
}
#[bridge::callback]
unsafe extern "system" fn proc(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == 0x110 {
        OPEN.lock().push((dialog, second as u64));
    }
    let Some(own) = chooser(dialog) else { return 0 };
    match message {
        0x110 => {
            let mut area = Rect { left: 7, top: 24, right: 223, bottom: 170 };
            MapDialogRect(dialog, &mut area);
            // Knöpfe zum Aufklappen, Linien, Rahmen
            own.tree = CreateWindowExW(0, wide("SysTreeView32").as_ptr(), core::ptr::null(), TAB | 0x80_0027, area.left, area.top,
                area.width(), area.height(), dialog, TREE, 0, 0);
            let (images, _, drive) = info::small_images();
            SendMessageW(own.tree, 0x1109, 0, images as i64);
            if !(*own.given).title.is_null() {
                SetDlgItemTextW(dialog, 101, (*own.given).title);
            }
            match path((*own.given).root) {
                Some(root) => drop(add(own, 0, root, drive)),
                None => {
                    for letter in b'A'..=b'Z' {
                        let root = [letter.into(), 58, 92, 0];
                        if GetFileAttributesW(root.as_ptr()) != u32::MAX {
                            add(own, 0, root[..3].to_vec(), drive);
                        }
                    }
                }
            }
            let start = next(own.tree, 0, 0);
            SendMessageW(own.tree, 0x110b, 9, start as i64);
            SendMessageW(own.tree, 0x1102, 2, start as i64);
            call(dialog, own, 1, 0);
            SetFocus(own.tree);
            return 0;
        }
        0x4e => {
            // NMTREEVIEW: Kopf, Grund, alter und neuer Knoten
            let words = second as *const nt::Word;
            let (code, item) = (words.add(2).cast::<i32>().read(), u64::from(words.add(if size_of::<nt::Word>() == 8 { 12 } else { 15 }).read()));
            match code {
                -454 => fill_node(own, item),
                -451 => {
                    if let Some(path) = node_path(own, item) {
                        let list = make(&path);
                        call(dialog, own, 2, list as i64);
                        ILFree(list);
                    }
                }
                _ => {}
            }
        }
        0x111 if first as u16 == 1 => {
            own.result = node_path(own, next(own.tree, 9, 0));
            EndDialog(dialog, own.result.is_some().into());
        }
        0x111 if first as u16 == 2 => drop(EndDialog(dialog, 0)),
        0x111 => return 0,
        2 => OPEN.lock().retain(|open| open.0 != dialog),
        // Wünsche des Programms: OK erlauben, Ordner wählen
        0x465 => drop(EnableWindow(GetDlgItem(dialog, 1), i32::from(second != 0))),
        0x467 => {
            let wanted = if first != 0 { slice(second as *const u16).to_vec() } else { path(second as *const u8).unwrap_or_default() };
            select(own, &wanted);
        }
        _ => return 0,
    }
    1
}
use grafik::Rect;
#[bridge::export]
pub unsafe extern "system" fn SHBrowseForFolderW(given: *mut Browse) -> *mut u8 {
    let own = Box::into_raw(Box::new(Chooser { given, paths: Vec::new(), tree: 0, result: None }));
    Template::new("Ordner auswählen", 230, 198).add(STATIC, 101, VISIBLE, [7, 7, 216, 14], "")
        .add(BUTTON, 1, TAB | 1, [115, 177, 52, 14], "OK").add(BUTTON, 2, TAB, [171, 177, 52, 14], "Abbrechen")
        .show(client::sign((*given).owner), proc, own as i64);
    let own = Box::from_raw(own);
    let Some(path) = own.result else { return core::ptr::null_mut() };
    if !(*given).name.is_null() {
        let name = info::name(&path);
        let count = name.len().min(259);
        core::ptr::copy_nonoverlapping(name.as_ptr(), (*given).name, count);
        (*given).name.add(count).write(0);
    }
    make(&path)
}
/// Kennung zu einem Pfad, den es geben muss
#[bridge::export]
pub unsafe extern "system" fn SHParseDisplayName(name: *const u16, _context: u64, list: *mut *mut u8, _wanted: u32, found: *mut u32) -> u32 {
    list.write(core::ptr::null_mut());
    if !found.is_null() {
        found.write(0);
    }
    if name.is_null() || GetFileAttributesW(name) == u32::MAX {
        return 0x8007_0002;
    }
    list.write(make(slice(name)));
    0
}
/// Wie `SHGetSpecialFolderLocation`
#[bridge::export]
pub unsafe extern "system" fn SHGetFolderLocation(_owner: u64, number: i32, _token: u64, _flags: u32, list: *mut *mut u8) -> i32 {
    SHGetSpecialFolderLocation(0, number, list)
}
