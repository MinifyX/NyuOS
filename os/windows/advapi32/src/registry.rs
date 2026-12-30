// SPDX-License-Identifier: GPL-2.0-or-later
//! Registry. Ein Schlüssel ist ein Ordner, ein Wert eine Datei darin, deren Name mit `=` beginnt.
//! Damit gelten die Rechte des Dateisystems, andere Programme sehen Änderungen sofort, und
//! ersetzt wird ein Wert immer in einem Schritt.
//!
//! Anders als bei Windows überlebt auch ein flüchtiger Schlüssel den Neustart.
use crate::*;
use alloc::{collections::BTreeSet, string::String, sync::Arc, vec};
use client::{kernel32::*, last_error, Found, Mutex, NO_HANDLE};
use core::{ptr::null_mut, sync::atomic::{AtomicBool, Ordering::Relaxed}};

const MACHINE: &str = r"C:\Windows\Registry";
const CLASSES: &str = r"C:\Windows\Registry\Software\Classes";

const NOT_FOUND: u32 = 2;
const DENIED: u32 = 5;
const INVALID_HANDLE: u32 = 6;
const INVALID_PARAMETER: u32 = 87;
const EXISTS: u32 = 183;
const MORE_DATA: u32 = 234;
const NO_MORE_ITEMS: u32 = 259;
const KEY_DELETED: u32 = 1018;

const QUERY: u32 = 1;
const SET: u32 = 2;
const ENUMERATE: u32 = 8;
const ALL: u32 = 0xf_003f;

const SZ: u32 = 1;
const EXPAND: u32 = 2;
const MULTI: u32 = 7;

struct Key {
    /// Hier landet, was geschrieben wird.
    path: Vec<u16>,
    rights: u32,
    /// Unter HKEY_CLASSES_ROOT liegen zwei Zweige übereinander: der des Benutzers und darunter der für alle.
    both: Option<[Vec<u16>; 2]>,
}
fn escape(name: &[u16], path: &mut Vec<u16>) {
    nt::registry::escape(name, |c| path.push(c));
}
fn unescape(name: &[u16]) -> Vec<u16> {
    let mut plain = Vec::new();
    nt::registry::unescape(name, |c| plain.push(c));
    plain
}
fn zero(mut path: Vec<u16>) -> Vec<u16> {
    path.push(0);
    path
}

/// Der Zweig des Benutzers liegt in seinem Ordner. Der ändert sich nicht, solange ein Programm läuft.
static BRANCH: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static REMEMBERS: AtomicBool = AtomicBool::new(true);
/// Ab jetzt wird HKEY_CURRENT_USER jedes Mal neu nachgesehen. Browser wollen das, bevor sie sich Rechte nehmen.
#[bridge::export]
pub extern "system" fn RegDisablePredefinedCache() -> u32 {
    REMEMBERS.store(false, Relaxed);
    BRANCH.lock().clear();
    0
}
/// Der Zweig des Systems liegt unter `System32`. 32-Bit-Programme landen unter diesem Namen woanders, den echten Ordner erreichen sie als `Sysnative`.
fn direct(path: Vec<u16>) -> Vec<u16> {
    match rest_of(&path, &encode(r"C:\Windows\System32")) {
        Some(rest) if size_of::<usize>() == 4 => [&encode(r"C:\Windows\Sysnative\"), rest].concat(),
        _ => path,
    }
}
fn user_branch() -> Result<Vec<u16>, u32> {
    let known = BRANCH.lock().clone();
    if !known.is_empty() {
        return Ok(known);
    }
    let folder = unsafe { account::own_folder() }.ok_or(NOT_FOUND)?;
    let path = direct([folder, encode(r"\Registry")].concat());
    let mut known = BRANCH.lock();
    if REMEMBERS.load(Relaxed) {
        known.clone_from(&path);
    }
    drop(known);
    Ok(path)
}
/// Hat das Programm Administratorrechte? Das steht beim Start fest. Im Zweifel ja.
fn elevated() -> bool {
    static KNOWN: Mutex<Option<bool>> = Mutex::new(None);
    *KNOWN.lock().get_or_insert_with(|| unsafe {
        let (mut token, mut answer, mut size) = (0, 1u32, 0);
        if NtOpenProcessToken(nt::CURRENT_PROCESS, 8, &mut token) == Status::SUCCESS {
            NtQueryInformationToken(token, nt::TOKEN_ELEVATION, (&raw mut answer).cast(), 4, &mut size);
            NtClose(token);
        }
        answer != 0
    })
}
/// Wurzeln, die das Programm für sich allein umgeleitet hat. Installer tun das, um ihre Klassen woanders einzutragen.
static DETOURS: Mutex<[Option<Arc<Key>>; 8]> = Mutex::new([const { None }; 8]);
/// Die wievielte Wurzel ist das?
fn root_number(handle: u64) -> Option<usize> {
    match (handle >> 32, handle as u32) {
        (0 | 0xffff_ffff, root @ 0x8000_0000..=0x8000_0007) => Some((root & 7) as usize),
        _ => None,
    }
}
fn key(handle: u64) -> Result<Arc<Key>, u32> {
    if let Some(key) = root_number(handle).and_then(|root| DETOURS.lock()[root].clone()) {
        return Ok(key);
    }
    let root = match (handle >> 32, handle as u32) {
        (0 | 0xffff_ffff, 0x8000_0000) => {
            // Mit Administratorrechten zählt nur, was für alle gilt. Den Zweig des Benutzers kann jedes Programm ändern.
            let user = if elevated() { Err(DENIED) } else { user_branch() };
            let both = user.ok().map(|user| [[user, encode(r"\Software\Classes")].concat(), encode(CLASSES)]);
            return Ok(Arc::new(Key { path: encode(CLASSES), rights: ALL, both }));
        }
        (0 | 0xffff_ffff, 0x8000_0001) => return Ok(Arc::new(Key { path: user_branch()?, rights: ALL, both: None })),
        (0 | 0xffff_ffff, 0x8000_0002) => MACHINE,
        _ => return unsafe { known(handle) }.map(Arc::new),
    };
    Ok(Arc::new(Key { path: encode(root), rights: ALL, both: None }))
}
fn with_right(handle: u64, right: u32) -> Result<Arc<Key>, u32> {
    key(handle).and_then(|key| if key.rights & right == right { Ok(key) } else { Err(DENIED) })
}
/// Ordner für jede Ebene unter `path`
fn levels(path: &[u16], below: &[u16]) -> Vec<Vec<u16>> {
    let mut path = path.to_vec();
    below.split(|&c| c == u16::from(b'\\')).filter(|part| !part.is_empty()).map(|part| {
        path.push(b'\\'.into());
        escape(part, &mut path);
        path.clone()
    }).collect()
}
fn below(path: &[u16], name: &[u16]) -> Vec<u16> {
    levels(path, name).pop().unwrap_or_else(|| path.into())
}
/// Unter Windows sehen 32-Bit-Programme einen Teil der Registry an anderer Stelle: `Software` heißt für sie `Software\\WOW6432Node`.
/// So überschreiben sich zwei Fassungen desselben Programms nicht. `access` sagt, welche Sicht gewünscht ist.
const VIEW_64: u32 = 0x100;
const VIEW_32: u32 = 0x200;
fn is_narrow(access: u32) -> bool {
    access & VIEW_32 != 0 || access & VIEW_64 == 0 && size_of::<usize>() == 4
}
/// Der Rest von `path`, wenn er unter `start` liegt oder genau das ist
fn rest_of<'a>(path: &'a [u16], start: &[u16]) -> Option<&'a [u16]> {
    let lower = |c: u16| if (65..=90).contains(&c) { c + 32 } else { c };
    let (first, rest) = path.split_at_checked(start.len())?;
    if first.iter().zip(start).any(|(&a, &b)| lower(a) != lower(b)) {
        return None;
    }
    if rest.is_empty() { Some(rest) } else { rest.strip_prefix(&[u16::from(b'\\')]) }
}
fn view(parent: &[u16], path: Vec<u16>, access: u32) -> Vec<u16> {
    const NODE: &str = "WOW6432Node";
    /// Die sind für beide gleich.
    const SHARED: [&str; 24] = ["Classes", "Clients", "Policies", r"Microsoft\COM3", r"Microsoft\EventSystem", r"Microsoft\Notepad\DefaultFonts",
        r"Microsoft\OLE", r"Microsoft\RPC", r"Microsoft\Software\Microsoft\Shared Tools\MSInfo", r"Microsoft\SystemCertificates",
        r"Microsoft\TermServLicensing", r"Microsoft\Transaction Server", r"Microsoft\Windows\CurrentVersion\App Paths",
        r"Microsoft\Windows\CurrentVersion\Control Panel\Cursors\Schemes", r"Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers",
        r"Microsoft\Windows\CurrentVersion\Explorer\DriveIcons", r"Microsoft\Windows\CurrentVersion\Explorer\KindMap",
        r"Microsoft\Windows\CurrentVersion\Group Policy", r"Microsoft\Windows\CurrentVersion\Policies",
        r"Microsoft\Windows\CurrentVersion\PreviewHandlers", r"Microsoft\Windows\CurrentVersion\Setup",
        r"Microsoft\Windows NT\CurrentVersion\Fonts", r"Microsoft\Windows NT\CurrentVersion\Time Zones", r"Microsoft\Windows NT\CurrentVersion\Print"];
    /// Unter `Classes` sind es nur diese, die es doppelt gibt.
    const SPLIT: [&str; 5] = ["CLSID", "DirectShow", "Interface", "Media Type", "MediaFoundation"];
    if !is_narrow(access) {
        return path;
    }
    let join = |a: &[u16], b: &[u16]| if b.is_empty() { a.to_vec() } else { [a, &[u16::from(b'\\')], b].concat() };
    let is_in = |rest: &[u16], names: &[&str]| names.iter().any(|name| rest_of(rest, &encode(name)).is_some());
    let software = [encode(MACHINE), encode(r"\Software")].concat();
    let node = join(&software, &encode(NODE));
    let mut path = path;
    if let Some(rest) = rest_of(&path, &node) {
        if is_in(rest, &SHARED) {
            path = join(&software, rest);
        }
    } else if let Some(rest) = rest_of(&path, &software) {
        if parent.len() <= software.len() && !is_in(rest, &SHARED) {
            path = join(&node, rest);
        }
    }
    let user = user_branch().map(|user| [user, encode(r"\Software\Classes")].concat()).unwrap_or_default();
    for classes in [encode(CLASSES), user] {
        match rest_of(&path, &classes) {
            Some(rest) if !classes.is_empty() && rest_of(parent, &classes).is_none_or(<[u16]>::is_empty) && is_in(rest, &SPLIT) => {
                path = join(&join(&classes, &encode(NODE)), rest);
                break;
            }
            _ => {}
        }
    }
    path
}
/// Ein Schlüssel darunter. Gibt es ihn beim Benutzer, gilt er dort, sonst der für alle.
unsafe fn child(key: &Key, name: &[u16], access: u32) -> Key {
    let below = |path: &[u16], name: &[u16]| view(path, below(path, name), access);
    let both = key.both.as_ref().map(|both| both.each_ref().map(|path| below(path, name)));
    let path = match &both {
        // Die Wurzel selbst ist immer die für alle.
        Some(both) if both[1] != encode(CLASSES) => both.iter().find(|path| exists(path)).cloned(),
        _ => None,
    };
    Key { path: path.unwrap_or_else(|| below(&key.path, name)), rights: ALL, both }
}
unsafe fn exists(path: &[u16]) -> bool {
    let attributes = GetFileAttributesW(zero(path.into()).as_ptr());
    attributes != u32::MAX && attributes & 0x10 != 0
}
unsafe fn may(path: &[u16], access: u32) -> Result<(), u32> {
    CloseHandle(open_folder(path, access)?);
    Ok(())
}
unsafe fn open_folder(path: &[u16], access: u32) -> Result<u64, u32> {
    const BACKUP: u32 = 0x200_0000;
    match CreateFileW(zero(path.into()).as_ptr(), access, 7, 0, 3, BACKUP, 0) {
        NO_HANDLE => Err(last_error()),
        folder => Ok(folder),
    }
}
pub fn may_handle(handle: u64, right: u32) -> Result<(), u32> {
    with_right(handle, right).map(drop)
}
/// Der Ordner hinter einem Schlüssel, für seine Rechte
pub unsafe fn folder_of(handle: u64, access: u32) -> Result<u64, u32> {
    open_folder(&key(handle)?.path, access)
}
/// Dasselbe mit einem Namen wie `CURRENT_USER\\Software`
pub unsafe fn named(name: *const u16, view: u32, access: u32) -> Result<u64, u32> {
    let name = slice(name);
    let end = name.iter().position(|&c| c == u16::from(b'\\')).unwrap_or(name.len());
    let first = String::from_utf16_lossy(&name[..end]).to_ascii_uppercase();
    let root = match &*first {
        "CLASSES_ROOT" => 0x8000_0000,
        "CURRENT_USER" => 0x8000_0001,
        "MACHINE" => 0x8000_0002,
        "USERS" => 0x8000_0003,
        _ => return Err(INVALID_PARAMETER),
    };
    let key = child(&*key(root)?, &name[end..], view);
    if exists(&key.path) { open_folder(&key.path, access) } else { Err(NOT_FOUND) }
}
fn check(status: Status) -> Result<(), u32> {
    if status == Status::SUCCESS { Ok(()) } else { Err(unsafe { RtlNtStatusToDosError(status) }) }
}
/// So heißt der Schlüssel zu einem Ordner beim Kernel.
fn full_name(path: &[u16]) -> Result<Vec<u16>, u32> {
    let (start, rest) = match rest_of(path, &encode(MACHINE)) {
        Some(rest) => (encode(r"\REGISTRY\MACHINE"), rest),
        None => {
            let user = unsafe { account::own_text() }.ok_or(NOT_FOUND)?;
            ([encode(r"\REGISTRY\USER\"), user].concat(), rest_of(path, &user_branch()?).ok_or(NOT_FOUND)?)
        }
    };
    Ok(rest.split(|&c| c == u16::from(b'\\')).filter(|part| !part.is_empty()).fold(start, |mut name, part| {
        name.push(b'\\'.into());
        name.extend(unescape(part));
        name
    }))
}
/// Wie bei Windows trägt ein Handle unter HKEY_CLASSES_ROOT dieses Kennzeichen. Der Kernel sieht darüber hinweg.
const MERGED: u64 = 2;
unsafe fn give_handle(parent: u64, key: Key, wanted: u32, result: *mut u64) -> Result<(), u32> {
    if result.is_null() {
        return Err(INVALID_PARAMETER);
    }
    let (name, root) = match full_name(&key.path) {
        Ok(name) => (name, 0),
        // Im Zweig eines anderen Benutzers, dort zählt der Name ab dem Schlüssel darüber.
        Err(error) if root_number(parent).is_none() => {
            let above = known(parent)?;
            let rest = rest_of(&key.path, &above.path).ok_or(error)?;
            let parts: Vec<Vec<u16>> = rest.split(|&c| c == u16::from(b'\\')).map(unescape).collect();
            (parts.join(&u16::from(b'\\')), parent)
        }
        Err(error) => return Err(error),
    };
    let handle = open_named(&name, root, wanted)?;
    result.write(handle | if key.both.is_some() { MERGED } else { 0 });
    Ok(())
}
unsafe fn open_named(name: &[u16], root: u64, wanted: u32) -> Result<u64, u32> {
    let (mut handle, text) = (0, nt::Text::new(name));
    let mut attributes = nt::Attributes::new(&text);
    attributes.set_root(root);
    check(NtOpenKey(&mut handle, wanted & !(VIEW_64 | VIEW_32), &attributes))?;
    Ok(handle)
}
/// HKEY_USERS: Darunter liegen die Zweige der Benutzer, benannt nach ihrer Kennung. Liefert den Zweig und den Rest des Namens.
unsafe fn user_of<'a>(parent: u64, name: &'a [u16], wanted: u32) -> Option<Result<(u64, &'a [u16]), u32>> {
    const USERS: usize = 3;
    match root_number(parent) {
        Some(USERS) => if DETOURS.lock()[USERS].is_some() { return None },
        Some(_) => return None,
        // Auch ein echtes Handle kann für HKEY_USERS stehen, es hat keinen Ordner.
        None => if NtQueryObject(parent, nt::registry::FOLDER_INFORMATION, null_mut(), 0, null_mut()) != nt::Status::NOT_SUPPORTED { return None },
    }
    let Some(start) = name.iter().position(|&c| c != u16::from(b'\\')) else {
        return Some(open_named(&encode(r"\REGISTRY\USER"), 0, wanted).map(|handle| (handle, &[][..])));
    };
    let end = name[start..].iter().position(|&c| c == u16::from(b'\\')).map_or(name.len(), |length| start + length);
    let user = [&encode(r"\REGISTRY\USER\"), &name[start..end]].concat();
    let rest = &name[end..];
    let is_last = rest.iter().all(|&c| c == u16::from(b'\\'));
    Some(open_named(&user, 0, if is_last { wanted } else { QUERY }).map(|handle| (handle, if is_last { &[] } else { rest })))
}
/// Der Schlüssel zu einem Handle, auch zu einem von `ntdll` oder einem anderen Programm
unsafe fn known(handle: u64) -> Result<Key, u32> {
    let mut path = vec![0u16; 1024];
    let mut used = 0;
    check(NtQueryObject(handle, nt::registry::FOLDER_INFORMATION, path.as_mut_ptr().cast(), 2 * path.len() as u32, &mut used))?;
    path.truncate(used as usize / 2);
    let path = direct(path);
    let mut facts = [0u32; 14];
    check(NtQueryObject(handle, 0, facts.as_mut_ptr().cast(), 56, null_mut()))?;
    let both = if handle & MERGED == 0 { None } else {
        let branches = [[user_branch()?, encode(r"\Software\Classes")].concat(), encode(CLASSES)];
        let rest = branches.iter().find_map(|branch| rest_of(&path, branch)).ok_or(INVALID_HANDLE)?;
        Some(branches.each_ref().map(|branch| if rest.is_empty() { branch.clone() } else { [&branch[..], &[u16::from(b'\\')], rest].concat() }))
    };
    Ok(Key { path, rights: facts[1], both })
}
fn code(result: Result<(), u32>) -> u32 {
    result.err().unwrap_or(0)
}

unsafe fn hand_over(handle: u64, result: *mut u64) -> Result<(), u32> {
    if result.is_null() {
        NtClose(handle);
        return Err(INVALID_PARAMETER);
    }
    result.write(handle);
    Ok(())
}
unsafe fn open(parent: u64, name: &[u16], wanted: u32, result: *mut u64) -> Result<(), u32> {
    // Ohne Namen kommt bei diesen drei Wurzeln wie bei Windows sie selbst zurück.
    if name.is_empty() && !result.is_null() && root_number(parent).is_some_and(|root| [0, 1, 3].contains(&root) && DETOURS.lock()[root].is_none()) {
        result.write(parent);
        return Ok(());
    }
    if let Some(user) = user_of(parent, name, wanted) {
        let (user, rest) = user?;
        if rest.is_empty() {
            return hand_over(user, result);
        }
        let opened = open(user, rest, wanted, result);
        NtClose(user);
        return opened;
    }
    let above = key(parent)?;
    let key = child(&above, name, wanted);
    if !exists(&key.path) {
        // Wer dort nicht hineinsehen darf, erfährt auch nicht, dass es ihn nicht gäbe.
        return Err(if GetFileAttributesW(zero(key.path.clone()).as_ptr()) == u32::MAX && last_error() == DENIED { DENIED } else { NOT_FOUND });
    }
    give_handle(parent, key, wanted, result)
}
unsafe fn create(parent: u64, name: &[u16], wanted: u32, result: *mut u64, action: *mut u32) -> Result<(), u32> {
    if let Some(user) = user_of(parent, name, wanted) {
        let (user, rest) = user?;
        if rest.is_empty() {
            if !action.is_null() {
                action.write(2);
            }
            return hand_over(user, result);
        }
        let made = create(user, rest, wanted, result, action);
        NtClose(user);
        return made;
    }
    let above = key(parent)?;
    let key = child(&above, name, wanted);
    let mut new = false;
    if !exists(&key.path) {
        // Ob das erlaubt ist, entscheidet wie bei Windows die Liste am Schlüssel darüber, nicht das Handle.
        // Auch der Ordner der ganzen Registry entsteht erst mit dem ersten Eintrag.
        let folders: Vec<Vec<u16>> = key.path.iter().enumerate().filter(|(i, &c)| *i > 2 && c == u16::from(b'\\'))
            .map(|(i, _)| key.path[..i].to_vec()).chain([key.path.clone()]).collect();
        for folder in folders {
            if exists(&folder) {
                continue;
            }
            new = CreateDirectoryW(zero(folder).as_ptr(), 0) != 0;
            if !new && last_error() != EXISTS {
                return Err(last_error());
            }
        }
    }
    give_handle(parent, key, wanted, result)?;
    if !action.is_null() {
        action.write(if new { 1 } else { 2 });
    }
    Ok(())
}

fn value_path(path: &[u16], name: &[u16]) -> Vec<u16> {
    let mut path = path.to_vec();
    path.extend([u16::from(b'\\'), b'='.into()]);
    escape(name, &mut path);
    path
}
unsafe fn read(key: &Key, name: &[u16]) -> Result<(u32, Vec<u8>), u32> {
    if let Some([user, _]) = key.both.as_ref().filter(|both| both[0] != key.path) {
        if let Ok(value) = read_at(key, user, name) {
            return Ok(value);
        }
    }
    match (read_at(key, &key.path, name), &key.both) {
        (Err(NOT_FOUND), Some([_, everyone])) if *everyone != key.path => read_at(key, everyone, name),
        (value, _) => value,
    }
}
unsafe fn read_at(key: &Key, path: &[u16], name: &[u16]) -> Result<(u32, Vec<u8>), u32> {
    let path = zero(value_path(path, name));
    let file = CreateFileW(path.as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return Err(match last_error() {
            NOT_FOUND | 3 if !exists(&key.path) && key.rights != ALL => KEY_DELETED,
            NOT_FOUND | 3 | 123 | 206 => NOT_FOUND,
            error => error,
        });
    }
    let (mut size, mut count) = (0, 0);
    GetFileSizeEx(file, &mut size);
    let mut data = vec![0; size.min(1 << 26) as usize];
    let good = ReadFile(file, data.as_mut_ptr(), data.len() as u32, &mut count, 0) != 0;
    CloseHandle(file);
    if !good || (count as usize) < 4 {
        return Err(if good { 1009 } else { last_error() }); // beschädigt
    }
    data.truncate(count as usize);
    let kind = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    data.drain(..4);
    Ok((kind, data))
}
unsafe fn write(key: &Key, name: &[u16], kind: u32, data: &[u8]) -> Result<(), u32> {
    if name.len() > 16_383 {
        return Err(INVALID_PARAMETER);
    }
    let mut new = key.path.clone();
    new.extend(alloc::format!("\\~{:x}-{:x}", GetCurrentProcessId(), GetCurrentThreadId()).encode_utf16());
    let (new, target) = (zero(new), zero(value_path(&key.path, name)));
    let file = CreateFileW(new.as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    if file == NO_HANDLE {
        return Err(if last_error() == 3 { KEY_DELETED } else { last_error() });
    }
    let (whole, mut count) = ([&kind.to_le_bytes(), data].concat(), 0);
    let mut good = WriteFile(file, whole.as_ptr(), whole.len() as u32, &mut count, 0) != 0;
    CloseHandle(file);
    if good {
        // Liest gerade jemand den alten Wert, dauert das nur einen Augenblick. Lesen ihn viele abwechselnd, kann es länger dauern.
        let begin = GetTickCount64();
        good = loop {
            if MoveFileExW(new.as_ptr(), target.as_ptr(), 1) != 0 {
                break true;
            }
            if !matches!(last_error(), DENIED | 32) || GetTickCount64() - begin > 5_000 {
                break false;
            }
            Sleep(1);
        };
    }
    if !good {
        let error = last_error();
        DeleteFileW(new.as_ptr());
        return Err(error);
    }
    Ok(())
}

/// Unterschlüssel oder Werte in fester Reihenfolge, mit ihrer Größe
unsafe fn list(path: &[u16], folders: bool) -> Vec<(Vec<u16>, u32)> {
    let mut found = Found::EMPTY;
    let mut pattern = path.to_vec();
    pattern.extend([u16::from(b'\\'), b'*'.into(), 0]);
    let search = FindFirstFileW(pattern.as_ptr(), &mut found);
    let mut all = Vec::new();
    if search == NO_HANDLE {
        return all;
    }
    loop {
        let name = found.name();
        let dots = name.iter().all(|&c| c == u16::from(b'.'));
        if folders && found.is_folder() && !dots {
            all.push((unescape(name), 0));
        } else if !folders && !found.is_folder() && name.first() == Some(&b'='.into()) {
            all.push((unescape(&name[1..]), found.size_low.saturating_sub(4)));
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    all
}
/// Dasselbe für einen Schlüssel. Liegen zwei Zweige übereinander, zählt jeder Name nur einmal.
unsafe fn content(key: &Key, folders: bool) -> Vec<(Vec<u16>, u32)> {
    let Some([user, everyone]) = &key.both else { return list(&key.path, folders) };
    let mut all = list(user, folders);
    let lower = |name: &[u16]| String::from_utf16_lossy(name).to_lowercase();
    let known: BTreeSet<_> = all.iter().map(|(name, _)| lower(name)).collect();
    all.extend(list(everyone, folders).into_iter().filter(|(name, _)| !known.contains(&lower(name))));
    all
}
unsafe fn delete_values(path: &[u16]) {
    let mut found = Found::EMPTY;
    let mut pattern = path.to_vec();
    pattern.extend([u16::from(b'\\'), b'*'.into(), 0]);
    let search = FindFirstFileW(pattern.as_ptr(), &mut found);
    let mut names = Vec::new();
    while search != NO_HANDLE {
        if !found.is_folder() {
            names.push([path, &[b'\\'.into()], found.name(), &[0]].concat());
        }
        if FindNextFileW(search, &mut found) == 0 {
            FindClose(search);
            break;
        }
    }
    for name in names {
        DeleteFileW(name.as_ptr());
    }
}
unsafe fn delete_key(path: &[u16], tree: bool) -> Result<(), u32> {
    if !exists(path) {
        return Err(NOT_FOUND);
    }
    let children = list(path, true);
    if !children.is_empty() && !tree {
        return Err(DENIED); // so steht es in der Doku
    }
    for (name, _) in children {
        delete_key(&levels(path, &name).pop().unwrap_or_default(), true)?;
    }
    may(path, 0x1_0000)?;
    delete_values(path);
    if RemoveDirectoryW(zero(path.into()).as_ptr()) == 0 { Err(last_error()) } else { Ok(()) }
}

/// Schreibt Daten nach den Regeln von `RegQueryValueEx`: ohne Platz nur die Größe.
unsafe fn give(data: &[u8], buffer: *mut u8, size: *mut u32) -> Result<(), u32> {
    if size.is_null() {
        return if buffer.is_null() { Ok(()) } else { Err(INVALID_PARAMETER) };
    }
    let room = size.read();
    size.write(data.len() as u32);
    if buffer.is_null() {
        return Ok(());
    }
    if (room as usize) < data.len() {
        return Err(MORE_DATA);
    }
    core::ptr::copy_nonoverlapping(data.as_ptr(), buffer, data.len());
    Ok(())
}
/// Schreibt einen Namen samt 0, `size` zählt Zeichen.
unsafe fn give_name<T: Copy + Default>(name: &[T], buffer: *mut T, size: *mut u32) -> Result<(), u32> {
    if buffer.is_null() || size.is_null() {
        return Err(INVALID_PARAMETER);
    }
    if size.read() as usize <= name.len() {
        return Err(MORE_DATA);
    }
    core::ptr::copy_nonoverlapping(name.as_ptr(), buffer, name.len());
    buffer.add(name.len()).write(T::default());
    size.write(name.len() as u32);
    Ok(())
}
fn is_text(kind: u32) -> bool {
    matches!(kind, SZ | EXPAND | MULTI)
}
fn units(data: &[u8]) -> Vec<u16> {
    data.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect()
}
fn to_narrow(kind: u32, data: Vec<u8>) -> Vec<u8> {
    if is_text(kind) { narrow(&units(&data)) } else { data }
}
fn to_wide(kind: u32, data: &[u8]) -> Vec<u8> {
    if is_text(kind) { utf16(from_utf8(data)).flat_map(u16::to_le_bytes).collect() } else { data.into() }
}
unsafe fn bytes<'a>(data: *const u8, size: u32) -> &'a [u8] {
    if data.is_null() { &[] } else { core::slice::from_raw_parts(data, size as usize) }
}
unsafe fn put<T>(place: *mut T, value: T) {
    if !place.is_null() {
        place.write(value);
    }
}

/// Das Ziel muss ein geöffneter Schlüssel sein, keine Wurzel. Danach darf ihn das Programm schließen. 0 macht es rückgängig.
#[bridge::export]
pub extern "system" fn RegOverridePredefKey(root: u64, new: u64) -> u32 {
    let Some(root) = root_number(root) else { return INVALID_HANDLE };
    let target = match new {
        0 => None,
        _ => match key(new) {
            Ok(key) if root_number(new).is_none() => Some(key),
            _ => return INVALID_HANDLE,
        },
    };
    let old = core::mem::replace(&mut DETOURS.lock()[root], target);
    drop(old); // erst nach dem Entsperren
    0
}
/// Eine Wurzel zu schließen hebt wie bei Windows nur ihre Umleitung auf.
#[bridge::export]
pub unsafe extern "system" fn RegCloseKey(handle: u64) -> u32 {
    if root_number(handle).is_some() {
        return RegOverridePredefKey(handle, 0);
    }
    notice::close(handle);
    code(check(NtClose(handle)))
}
#[bridge::export]
pub unsafe extern "system" fn RegOpenKeyExW(parent: u64, name: *const u16, _options: u32, access: u32, result: *mut u64)
    -> u32 {
    code(open(parent, slice(name), access, result))
}
#[bridge::export]
pub unsafe extern "system" fn RegOpenKeyExA(parent: u64, name: *const u8, _options: u32, access: u32, result: *mut u64)
    -> u32 {
    code(open(parent, &wide(name), access, result))
}
const MAXIMUM: u32 = 0x200_0000;
#[bridge::export]
pub unsafe extern "system" fn RegOpenKeyW(parent: u64, name: *const u16, result: *mut u64) -> u32 {
    RegOpenKeyExW(parent, name, 0, MAXIMUM, result)
}
#[bridge::export]
pub unsafe extern "system" fn RegOpenKeyA(parent: u64, name: *const u8, result: *mut u64) -> u32 {
    RegOpenKeyExA(parent, name, 0, MAXIMUM, result)
}
#[bridge::export]
pub unsafe extern "system" fn RegOpenCurrentUser(access: u32, result: *mut u64) -> u32 {
    code(create(0x8000_0001, &[], access, result, null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn RegCreateKeyExW(parent: u64, name: *const u16, _reserved: u32, _class: u64, _options: u32,
    access: u32, _security: u64, result: *mut u64, action: *mut u32) -> u32 {
    code(create(parent, slice(name), access, result, action))
}
#[bridge::export]
pub unsafe extern "system" fn RegCreateKeyExA(parent: u64, name: *const u8, _reserved: u32, _class: u64, _options: u32,
    access: u32, _security: u64, result: *mut u64, action: *mut u32) -> u32 {
    code(create(parent, &wide(name), access, result, action))
}
#[bridge::export]
pub unsafe extern "system" fn RegCreateKeyW(parent: u64, name: *const u16, result: *mut u64) -> u32 {
    code(create(parent, slice(name), MAXIMUM, result, null_mut()))
}
#[bridge::export]
pub unsafe extern "system" fn RegCreateKeyA(parent: u64, name: *const u8, result: *mut u64) -> u32 {
    code(create(parent, &wide(name), MAXIMUM, result, null_mut()))
}

unsafe fn query(handle: u64, name: &[u16]) -> Result<(u32, Vec<u8>), u32> {
    read(&*with_right(handle, QUERY)?, name)
}
#[bridge::export]
pub unsafe extern "system" fn RegQueryValueExW(handle: u64, name: *const u16, _reserved: u64, kind: *mut u32,
    data: *mut u8, size: *mut u32) -> u32 {
    code(query(handle, slice(name)).and_then(|(found, value)| {
        put(kind, found);
        give(&value, data, size)
    }))
}
#[bridge::export]
pub unsafe extern "system" fn RegQueryValueExA(handle: u64, name: *const u8, _reserved: u64, kind: *mut u32,
    data: *mut u8, size: *mut u32) -> u32 {
    code(query(handle, &wide(name)).and_then(|(found, value)| {
        put(kind, found);
        give(&to_narrow(found, value), data, size)
    }))
}
/// Wie `RegQueryValueEx`, prüft aber die Art, beendet Texte sicher und setzt Umgebungsvariablen ein.
unsafe fn get_value(handle: u64, below: &[u16], name: &[u16], flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32,
    ansi: bool) -> Result<(), u32> {
    const NO_EXPAND: u32 = 0x1000_0000;
    let parent = key(handle)?;
    // Hier stehen die beiden Sichten an anderer Stelle.
    let key = child(&parent, below, flags >> 8 & (VIEW_64 | VIEW_32));
    let (mut found, mut value) = read(&key, name)?;
    if is_text(found) {
        let mut text = units(&value);
        let ends = if found == MULTI { 2 } else { 1 };
        while text.len() < ends || text[text.len() - ends..].iter().any(|&c| c != 0) {
            text.push(0);
        }
        if found == EXPAND && flags & NO_EXPAND == 0 {
            let mut full = vec![0; ExpandEnvironmentStringsW(text.as_ptr(), null_mut(), 0) as usize];
            ExpandEnvironmentStringsW(text.as_ptr(), full.as_mut_ptr(), full.len() as u32);
            (text, found) = (full, SZ);
        }
        value = text.into_iter().flat_map(u16::to_le_bytes).collect();
    }
    // Bit je Art: 1 keine, 2 Text, 4 mit Variablen, 8 Bytes, 16 u32, 32 mehrere Texte, 64 u64
    let bit = match found {
        0..=4 => 1 << found,
        MULTI => 32,
        11 => 64,
        _ => 0,
    };
    if flags & 0xffff & bit == 0 && flags & 0xffff != 0xffff {
        return Err(1630); // ERROR_UNSUPPORTED_TYPE
    }
    put(kind, found);
    give(&if ansi { to_narrow(found, value) } else { value }, data, size)
}
#[bridge::export]
pub unsafe extern "system" fn RegGetValueW(handle: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32,
    data: *mut u8, size: *mut u32) -> u32 {
    code(get_value(handle, slice(below), slice(name), flags, kind, data, size, false))
}
#[bridge::export]
pub unsafe extern "system" fn RegGetValueA(handle: u64, below: *const u8, name: *const u8, flags: u32, kind: *mut u32,
    data: *mut u8, size: *mut u32) -> u32 {
    code(get_value(handle, &wide(below), &wide(name), flags, kind, data, size, true))
}
#[bridge::export]
pub unsafe extern "system" fn RegSetValueExW(handle: u64, name: *const u16, _reserved: u32, kind: u32, data: *const u8,
    size: u32) -> u32 {
    code(with_right(handle, SET).and_then(|key| write(&key, slice(name), kind, bytes(data, size))))
}
#[bridge::export]
pub unsafe extern "system" fn RegSetValueExA(handle: u64, name: *const u8, _reserved: u32, kind: u32, data: *const u8,
    size: u32) -> u32 {
    code(with_right(handle, SET).and_then(|key| write(&key, &wide(name), kind, &to_wide(kind, bytes(data, size)))))
}
/// Legt den Schlüssel an, wenn es ihn noch nicht gibt.
#[bridge::export]
pub unsafe extern "system" fn RegSetKeyValueW(handle: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8,
    size: u32) -> u32 {
    let mut key = 0;
    match RegCreateKeyExW(handle, below, 0, 0, 0, SET, 0, &mut key, null_mut()) {
        0 => {
            let result = RegSetValueExW(key, name, 0, kind, data, size);
            RegCloseKey(key);
            result
        }
        error => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn RegSetKeyValueA(handle: u64, below: *const u8, name: *const u8, kind: u32, data: *const u8, size: u32) -> u32 {
    let below = (!below.is_null()).then(|| zero(wide(below)));
    let mut key = 0;
    match RegCreateKeyExW(handle, below.as_ref().map_or(core::ptr::null(), |below| below.as_ptr()), 0, 0, 0, SET, 0, &mut key, null_mut()) {
        0 => {
            let result = RegSetValueExA(key, name, 0, kind, data, size);
            RegCloseKey(key);
            result
        }
        error => error,
    }
}
unsafe fn delete_value(handle: u64, name: &[u16]) -> Result<(), u32> {
    let path = zero(value_path(&with_right(handle, SET)?.path, name));
    match DeleteFileW(path.as_ptr()) {
        0 if last_error() == 3 => Err(NOT_FOUND),
        0 => Err(last_error()),
        _ => Ok(()),
    }
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteValueW(handle: u64, name: *const u16) -> u32 {
    code(delete_value(handle, slice(name)))
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteValueA(handle: u64, name: *const u8) -> u32 {
    code(delete_value(handle, &wide(name)))
}
/// Löscht einen Wert in einem Schlüssel darunter.
#[bridge::export]
pub unsafe extern "system" fn RegDeleteKeyValueW(handle: u64, below: *const u16, name: *const u16) -> u32 {
    let mut key = 0;
    match RegOpenKeyExW(handle, below, 0, SET, &mut key) {
        0 => {
            let result = RegDeleteValueW(key, name);
            RegCloseKey(key);
            result
        }
        error => error,
    }
}
unsafe fn delete(handle: u64, name: &[u16], access: u32, tree: bool) -> Result<(), u32> {
    let key = key(handle)?;
    let path = child(&key, name, access).path;
    if name.iter().any(|&c| c != u16::from(b'\\')) {
        return delete_key(&path, tree);
    }
    if !tree {
        return if name.is_empty() { delete_key(&path, false) } else { Err(INVALID_PARAMETER) };
    }
    // Ohne Namen nur den Inhalt
    for (name, _) in list(&path, true) {
        delete_key(&below(&path, &name), true)?;
    }
    delete_values(&path);
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteKeyW(handle: u64, name: *const u16) -> u32 {
    RegDeleteKeyExW(handle, name, 0, 0)
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteKeyA(handle: u64, name: *const u8) -> u32 {
    RegDeleteKeyExA(handle, name, 0, 0)
}
/// Ein leerer Name meint den Schlüssel selbst.
#[bridge::export]
pub unsafe extern "system" fn RegDeleteKeyExW(handle: u64, name: *const u16, access: u32, _reserved: u32) -> u32 {
    if name.is_null() { INVALID_PARAMETER } else { code(delete(handle, slice(name), access, false)) }
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteKeyExA(handle: u64, name: *const u8, access: u32, _reserved: u32) -> u32 {
    if name.is_null() { INVALID_PARAMETER } else { code(delete(handle, &wide(name), access, false)) }
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteTreeW(handle: u64, name: *const u16) -> u32 {
    code(delete(handle, slice(name), 0, true))
}
#[bridge::export]
pub unsafe extern "system" fn RegDeleteTreeA(handle: u64, name: *const u8) -> u32 {
    code(delete(handle, &wide(name), 0, true))
}

unsafe fn entry(handle: u64, index: u32, folders: bool) -> Result<(Arc<Key>, Vec<u16>), u32> {
    let key = with_right(handle, if folders { ENUMERATE } else { QUERY })?;
    let name = content(&key, folders).into_iter().nth(index as usize).ok_or(NO_MORE_ITEMS)?.0;
    Ok((key, name))
}
/// Klassennamen gibt es bei uns nicht, sie sind immer leer.
unsafe fn no_class<T: Default>(class: *mut T, size: *mut u32) {
    if !class.is_null() && !size.is_null() && size.read() > 0 {
        class.write(T::default());
    }
    put(size, 0);
}
#[bridge::export]
pub unsafe extern "system" fn RegEnumKeyExW(handle: u64, index: u32, name: *mut u16, size: *mut u32, _reserved: u64,
    class: *mut u16, class_size: *mut u32, written: *mut nt::Full) -> u32 {
    code(entry(handle, index, true).and_then(|(key, found)| {
        no_class(class, class_size);
        put(written, changed(&child(&key, &found, 0).path));
        give_name(&found, name, size)
    }))
}
#[bridge::export]
pub unsafe extern "system" fn RegEnumKeyExA(handle: u64, index: u32, name: *mut u8, size: *mut u32, _reserved: u64,
    class: *mut u8, class_size: *mut u32, written: *mut nt::Full) -> u32 {
    code(entry(handle, index, true).and_then(|(key, found)| {
        no_class(class, class_size);
        put(written, changed(&child(&key, &found, 0).path));
        give_name(&narrow(&found), name, size)
    }))
}
#[bridge::export]
pub unsafe extern "system" fn RegEnumKeyW(handle: u64, index: u32, name: *mut u16, mut size: u32) -> u32 {
    code(entry(handle, index, true).and_then(|(_, found)| give_name(&found, name, &mut size)))
}
#[bridge::export]
pub unsafe extern "system" fn RegEnumKeyA(handle: u64, index: u32, name: *mut u8, mut size: u32) -> u32 {
    code(entry(handle, index, true).and_then(|(_, found)| give_name(&narrow(&found), name, &mut size)))
}
#[bridge::export]
pub unsafe extern "system" fn RegEnumValueW(handle: u64, index: u32, name: *mut u16, size: *mut u32, _reserved: u64,
    kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32 {
    code(entry(handle, index, false).and_then(|(key, found)| {
        let (type_, value) = read(&key, &found)?;
        give_name(&found, name, size)?;
        put(kind, type_);
        give(&value, data, data_size)
    }))
}
#[bridge::export]
pub unsafe extern "system" fn RegEnumValueA(handle: u64, index: u32, name: *mut u8, size: *mut u32, _reserved: u64,
    kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32 {
    code(entry(handle, index, false).and_then(|(key, found)| {
        let (type_, value) = read(&key, &found)?;
        give_name(&narrow(&found), name, size)?;
        put(kind, type_);
        give(&to_narrow(type_, value), data, data_size)
    }))
}
unsafe fn changed(path: &[u16]) -> u64 {
    let folder = CreateFileW(zero(path.into()).as_ptr(), 0x80, 7, 0, 3, 0x200_0000, 0);
    let mut time = 0;
    if folder != NO_HANDLE {
        GetFileTime(folder, null_mut(), null_mut(), &mut time);
        CloseHandle(folder);
    }
    time
}
unsafe fn information(handle: u64, numbers: [*mut u32; 7], written: *mut u64) -> Result<(), u32> {
    let key = with_right(handle, QUERY)?;
    let (keys, values) = (content(&key, true), content(&key, false));
    let longest = |all: &[(Vec<u16>, u32)]| all.iter().map(|(name, _)| name.len()).max().unwrap_or(0) as u32;
    let largest = values.iter().map(|value| value.1).max().unwrap_or(0);
    let found = [keys.len() as u32, longest(&keys), 0, values.len() as u32, longest(&values), largest, 0];
    for (place, value) in numbers.into_iter().zip(found) {
        put(place, value);
    }
    put(written, changed(&key.path));
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn RegQueryInfoKeyW(handle: u64, class: *mut u16, class_size: *mut u32, _reserved: u64,
    keys: *mut u32, key_length: *mut u32, class_length: *mut u32, values: *mut u32, value_length: *mut u32,
    data_size: *mut u32, security: *mut u32, written: *mut nt::Full) -> u32 {
    no_class(class, class_size);
    code(information(handle, [keys, key_length, class_length, values, value_length, data_size, security], written))
}
#[bridge::export]
pub unsafe extern "system" fn RegQueryInfoKeyA(handle: u64, class: *mut u8, class_size: *mut u32, _reserved: u64,
    keys: *mut u32, key_length: *mut u32, class_length: *mut u32, values: *mut u32, value_length: *mut u32,
    data_size: *mut u32, security: *mut u32, written: *mut nt::Full) -> u32 {
    no_class(class, class_size);
    code(information(handle, [keys, key_length, class_length, values, value_length, data_size, security], written))
}
#[bridge::export]
pub extern "system" fn RegFlushKey(_handle: u64) -> u32 {
    0 // Geschrieben ist immer schon alles.
}
#[bridge::export]
pub unsafe extern "system" fn RegNotifyChangeKeyValue(handle: u64, tree: i32, filter: u32, event: u64, later: i32) -> u32 {
    const NOTIFY: u32 = 0x10;
    const THREAD_AGNOSTIC: u32 = 0x1000_0000;
    code(with_right(handle, NOTIFY).and_then(|key| {
        if filter & 0xf == 0 || filter & !(0xf | THREAD_AGNOSTIC) != 0 {
            return Err(INVALID_PARAMETER);
        }
        if later != 0 && event == 0 {
            return Err(INVALID_HANDLE);
        }
        if !exists(&key.path) {
            return Err(KEY_DELETED);
        }
        notice::notify(handle, &zero(key.path.clone()), tree != 0, filter, if later != 0 { event } else { 0 })
    }))
}
