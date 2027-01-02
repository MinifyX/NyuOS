// SPDX-License-Identifier: GPL-2.0-or-later
//! `userenv`: Profile für AppContainer. Ein Profil ist ein Ordner je Container, in den außer dem Benutzer nur dieser Container darf.
//! Angemeldet ist ein Container wie bei Windows in der Registry des Benutzers, dort steht zu seiner Kennung der Name. Rechte gibt das
//! keine: Was drinnen geht, entscheidet allein der Kernel am Token.
use alloc::{format, string::String, vec, vec::Vec};
use base::text::{from_utf16, slice, utf16};
use client::{kernel32::*, ntdll::*, Found, NO_HANDLE};
use core::ptr::{copy_nonoverlapping, null_mut};
use netz::sha256::Sha256;
use nt::{access::*, Status, CURRENT_PROCESS, TOKEN_ENVIRONMENT, TOKEN_ENVIRONMENT_FOR_ALL, TOKEN_IS_APP_CONTAINER, TOKEN_USER};

const INVALID: u32 = 0x8007_0057;
const NOT_FOUND: u32 = 0x8007_0002;
const PATH_NOT_FOUND: u32 = 0x8007_0003;
const EXISTS: u32 = 0x8007_00b7;
const OUT_OF_MEMORY: u32 = 0x8007_000e;
const MOST_NAME: usize = 64;

/// Fehler von Windows als HRESULT
fn last() -> u32 {
    0x8007_0000 | client::last_error()
}
/// Der Name in Kleinbuchstaben
unsafe fn name_of(name: *const u16) -> Result<String, u32> {
    if name.is_null() || !(1..=MOST_NAME).contains(&slice(name).len()) {
        return Err(INVALID);
    }
    Ok(from_utf16(slice(name)).flat_map(char::to_lowercase).collect())
}
/// Taugt der Name für einen Ordner? Nichts darf aus `Packages` herausführen.
fn is_folder_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c)) && !name.ends_with(['.', ' '])
}
/// `S-1-15-2-` und die ersten sieben Teile der Prüfsumme des Namens
fn sid_of(name: &str) -> Vec<u8> {
    let mut hash = Sha256::default();
    hash.add(&name.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    let mut sid = vec![1, 8, 0, 0, 0, 0, 0, 15, 2, 0, 0, 0];
    sid.extend(&hash.finish()[..28]);
    sid
}
fn show(sid: &[u8]) -> String {
    sid[8..].chunks_exact(4).fold(format!("S-1-{}", sid[7]), |line, part| line + &format!("-{}", u32::from_le_bytes([part[0], part[1], part[2], part[3]])))
}
unsafe fn give(data: &[u8]) -> *mut u8 {
    let place = RtlAllocateHeap(client::heap(), 0, data.len());
    if !place.is_null() {
        copy_nonoverlapping(data.as_ptr(), place, data.len());
    }
    place
}
fn wide(text: &str) -> Vec<u16> {
    utf16(text.chars()).chain([0]).collect()
}
/// Der Ordner mit allen Profilen
unsafe fn packages() -> Result<String, u32> {
    let mut place = [0u16; 512];
    let length = GetEnvironmentVariableW(wide("LOCALAPPDATA").as_ptr(), place.as_mut_ptr(), 512) as usize;
    if length == 0 || length >= 512 {
        return Err(NOT_FOUND);
    }
    Ok(from_utf16(&place[..length]).chain("\\Packages".chars()).collect())
}
unsafe fn exists(path: &str) -> bool {
    GetFileAttributesW(wide(path).as_ptr()) != u32::MAX
}
unsafe fn list(folder: &str) -> Vec<Found> {
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(wide(&format!("{folder}\\*")).as_ptr(), &mut found);
    let mut all = Vec::new();
    if search == NO_HANDLE {
        return all;
    }
    loop {
        if !matches!(found.name(), [0x2e] | [0x2e, 0x2e]) {
            all.push(found);
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    all
}

// ---- angemeldete Container ----
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegCreateKeyExW(key: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, made: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteKeyW(key: u64, name: *const u16) -> u32;
    fn RegCloseKey(key: u64) -> u32;
}
const USER: u64 = 0x8000_0001;
const NOT_APPCONTAINER: u32 = 0x8007_109a;
const NAME_TOO_LONG: u32 = 0x8007_2023;

fn result(error: u32) -> Result<(), u32> {
    if error == 0 { Ok(()) } else { Err(0x8007_0000 | error) }
}
fn mapping(sid: &str) -> Vec<u16> {
    wide(&format!(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppContainer\Mappings\{sid}"))
}
unsafe fn sid_at<'a>(sid: *const u8) -> Result<&'a [u8], u32> {
    if sid.is_null() || sid.read() != 1 || sid.add(1).read() > 15 {
        return Err(INVALID);
    }
    Ok(core::slice::from_raw_parts(sid, 8 + 4 * usize::from(sid.add(1).read())))
}
unsafe fn register(sid: &[u8], name: &[u16], title: &[u16]) -> Result<(), u32> {
    const WRITE: u32 = 0x2_0006;
    const MADE: u32 = 1;
    let (place, mut key, mut made) = (mapping(&show(sid)), 0, 0);
    result(RegCreateKeyExW(USER, place.as_ptr(), 0, 0, 0, WRITE, 0, &mut key, &mut made))?;
    if made != MADE {
        RegCloseKey(key);
        return Err(EXISTS);
    }
    // Der Name zuletzt, erst mit ihm gilt der Container als angemeldet.
    let written = [("DisplayName", title), ("Moniker", name)].into_iter().try_for_each(|(which, value)| {
        let value: Vec<u16> = value.iter().copied().chain([0]).collect();
        result(RegSetValueExW(key, wide(which).as_ptr(), 0, 1, value.as_ptr().cast(), 2 * value.len() as u32))
    });
    RegCloseKey(key);
    if written.is_err() {
        RegDeleteKeyW(USER, place.as_ptr());
    }
    written
}
unsafe fn unregister(sid: &str) -> Result<(), u32> {
    result(RegDeleteKeyW(USER, mapping(sid).as_ptr()))
}
/// Unter welchem Namen er angemeldet ist
unsafe fn moniker(sid: &str) -> Result<Vec<u16>, u32> {
    const TEXT_ONLY: u32 = 2;
    let (place, which) = (mapping(sid), wide("Moniker"));
    let mut size = 0;
    result(RegGetValueW(USER, place.as_ptr(), which.as_ptr(), TEXT_ONLY, null_mut(), null_mut(), &mut size))?;
    let mut name = vec![0u16; size as usize / 2 + 1];
    size = 2 * name.len() as u32;
    result(RegGetValueW(USER, place.as_ptr(), which.as_ptr(), TEXT_ONLY, null_mut(), name.as_mut_ptr().cast(), &mut size))?;
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    name.truncate(end);
    if name.len() > MOST_NAME { Err(NAME_TOO_LONG) } else { Ok(name) }
}
/// Aus einem Container heraus lehnt Windows An- und Abmelden als falsche Angabe ab. Schreiben dürfte er dort ohnehin nicht.
unsafe fn from_outside() -> Result<(), u32> {
    let (mut token, mut inside, mut needed) = (0, 1u32, 0);
    if NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, &mut token) != Status::SUCCESS {
        return Err(INVALID);
    }
    let status = NtQueryInformationToken(token, TOKEN_IS_APP_CONTAINER, (&raw mut inside).cast(), 4, &mut needed);
    NtClose(token);
    if status == Status::SUCCESS && inside == 0 { Ok(()) } else { Err(INVALID) }
}
/// Merkt sich zu einer Kennung Namen und Anzeige. Wie bei Windows prüft das weder, ob sie zusammengehören, noch entsteht ein Ordner.
#[bridge::export]
pub unsafe extern "system" fn AppContainerRegisterSid(sid: *const u8, name: *const u16, title: *const u16) -> u32 {
    if name.is_null() || title.is_null() || slice(name).is_empty() || slice(title).is_empty() {
        return INVALID;
    }
    from_outside().and_then(|()| sid_at(sid)).and_then(|sid| register(sid, slice(name), slice(title))).err().unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn AppContainerUnregisterSid(sid: *const u8) -> u32 {
    from_outside().and_then(|()| sid_at(sid)).and_then(|sid| unregister(&show(sid))).err().unwrap_or(0)
}
/// Den Namen gibt der Aufrufer mit `AppContainerFreeMemory` frei.
#[bridge::export]
pub unsafe extern "system" fn AppContainerLookupMoniker(sid: *const u8, name: *mut *mut u16) -> u32 {
    let sid = match sid_at(sid) {
        Ok(sid) if !name.is_null() => sid,
        _ => return INVALID,
    };
    // Ein Container hat acht Teile, einer in einem anderen zwölf.
    if !matches!(sid[1], 8 | 12) || sid[2..12] != [0, 0, 0, 0, 0, 15, 2, 0, 0, 0] {
        return NOT_APPCONTAINER;
    }
    match moniker(&show(sid)) {
        Ok(mut text) => {
            text.push(0);
            let place = give(core::slice::from_raw_parts(text.as_ptr().cast(), 2 * text.len()));
            if place.is_null() {
                return OUT_OF_MEMORY;
            }
            name.write(place.cast());
            0
        }
        Err(error) => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn AppContainerFreeMemory(memory: *mut u8) {
    RtlFreeHeap(client::heap(), 0, memory);
}

#[bridge::export]
pub unsafe extern "system" fn DeriveAppContainerSidFromAppContainerName(name: *const u16, sid: *mut *mut u8) -> u32 {
    if sid.is_null() {
        return INVALID;
    }
    match name_of(name) {
        Ok(name) => {
            sid.write(give(&sid_of(&name)));
            if (*sid).is_null() { OUT_OF_MEMORY } else { 0 }
        }
        Err(error) => error,
    }
}
/// Hinein dürfen das System, Administratoren, der Benutzer und der Container, auch in alles darunter.
unsafe fn protect(path: &str, container: &[u8]) -> Result<(), u32> {
    let (mut token, mut user, mut needed) = (0, [0u64; 16], 0);
    let ok = |status: Status| if status == Status::SUCCESS { Ok(()) } else { Err(0x8007_0000 | RtlNtStatusToDosError(status)) };
    ok(NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, &mut token))?;
    let status = NtQueryInformationToken(token, TOKEN_USER, user.as_mut_ptr().cast(), 128, &mut needed);
    NtClose(token);
    ok(status)?;
    let user = user[0] as *const u8;
    let user = core::slice::from_raw_parts(user, 8 + 4 * usize::from(user.add(1).read()));
    let system = [1u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
    let admins = [1u8, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];
    let mut entries = Vec::new();
    for sid in [&system[..], &admins, user, container] {
        entries.extend([0, 3]); // erlauben, an Dateien und Ordner darunter weitergeben
        entries.extend((8 + sid.len() as u16).to_le_bytes());
        entries.extend(FILE_ALL.to_le_bytes());
        entries.extend(sid);
    }
    // Beschreibung mit nur der Zugriffsliste, sie beginnt bei 20
    let mut whole = vec![1u8, 0, 4, 0x90];
    whole.extend([0; 12]);
    whole.extend(20u32.to_le_bytes());
    whole.extend([2, 0]);
    whole.extend((8 + entries.len() as u16).to_le_bytes());
    whole.extend([4, 0, 0, 0]);
    whole.extend(entries);
    let folder = CreateFileW(wide(path).as_ptr(), WRITE_DAC, 7, 0, 3, 0x200_0000, 0);
    if folder == NO_HANDLE {
        return Err(last());
    }
    let status = NtSetSecurityObject(folder, nt::DACL_SECURITY_INFORMATION, whole.as_ptr());
    CloseHandle(folder);
    ok(status)
}
unsafe fn create(name: &str, title: &[u16], sid: &[u8]) -> Result<(), u32> {
    let all = packages()?;
    let own = format!("{all}\\{name}");
    let registered = match register(sid, &wide(name)[..name.len()], title) {
        Err(EXISTS) => false,
        result => result.map(|()| true)?,
    };
    // Angemeldet ohne Ordner oder umgekehrt, dann kommt das Fehlende dazu.
    let made = match exists(&own) {
        true if registered => Ok(()),
        true => return Err(EXISTS),
        false => create_folder(&all, &own, sid),
    };
    if made.is_err() && registered {
        let _ = unregister(&show(sid));
    }
    made
}
unsafe fn create_folder(all: &str, own: &str, sid: &[u8]) -> Result<(), u32> {
    CreateDirectoryW(wide(all).as_ptr(), 0);
    if CreateDirectoryW(wide(own).as_ptr(), 0) == 0 {
        return Err(last());
    }
    let made = protect(own, sid).and_then(|()| match ["AC", r"AC\Temp"].iter().all(|part| CreateDirectoryW(wide(&format!("{own}\\{part}")).as_ptr(), 0) != 0) {
        true => Ok(()),
        false => Err(last()),
    });
    // Ein halbes Profil hielte jedes spätere auf.
    if made.is_err() {
        let _ = remove(own);
    }
    made
}
#[bridge::export]
pub unsafe extern "system" fn CreateAppContainerProfile(name: *const u16, title: *const u16, about: *const u16, _list: *const [nt::Word; 2], _count: u32,
    sid: *mut *mut u8) -> u32 {
    let short = |text: *const u16, most: usize| !text.is_null() && (1..=most).contains(&slice(text).len());
    if sid.is_null() || !short(title, 512) || !short(about, 2048) {
        return INVALID;
    }
    let name = match name_of(name) {
        Ok(name) => name,
        Err(error) => return error,
    };
    if name.contains('\\') {
        return PATH_NOT_FOUND;
    }
    // Der Name wird zum Ordner.
    if !is_folder_name(&name) {
        return INVALID;
    }
    let own = sid_of(&name);
    if let Err(error) = create(&name, slice(title), &own) {
        return error;
    }
    sid.write(give(&own));
    if (*sid).is_null() { OUT_OF_MEMORY } else { 0 }
}
/// Löscht einen Ordner mit allem darin.
unsafe fn remove(folder: &str) -> Result<(), u32> {
    for found in list(folder) {
        let path = format!("{folder}\\{}", from_utf16(found.name()).collect::<String>());
        if found.is_folder() {
            remove(&path)?;
        } else if DeleteFileW(wide(&path).as_ptr()) == 0 {
            return Err(last());
        }
    }
    if RemoveDirectoryW(wide(folder).as_ptr()) == 0 { Err(last()) } else { Ok(()) }
}
/// Gibt es keines, ist das auch gut.
#[bridge::export]
pub unsafe extern "system" fn DeleteAppContainerProfile(name: *const u16) -> u32 {
    let name = match name_of(name) {
        Ok(name) if name.contains(['\\', '/', ':', '*', '?']) || name.ends_with(['.', ' ']) => return INVALID,
        Ok(name) => name,
        Err(error) => return error,
    };
    match packages().and_then(|all| {
        let own = format!("{all}\\{name}");
        if exists(&own) {
            remove(&own)?;
        }
        match unregister(&show(&sid_of(&name))) {
            Err(NOT_FOUND) => Ok(()),
            result => result,
        }
    }) {
        Ok(()) => 0,
        Err(error) => error,
    }
}
/// `sid` als Text. Den Pfad gibt der Aufrufer mit `CoTaskMemFree` frei.
#[bridge::export]
pub unsafe extern "system" fn GetAppContainerFolderPath(sid: *const u16, path: *mut *mut u16) -> u32 {
    if sid.is_null() || path.is_null() {
        return INVALID;
    }
    path.write(null_mut());
    let Ok(all) = packages() else { return NOT_FOUND };
    let wanted: String = from_utf16(slice(sid)).collect();
    // Der Text wird Teil eines Schlüssels.
    if !wanted.starts_with("S-1-15-2-") || !wanted[4..].bytes().all(|byte| byte.is_ascii_digit() || byte == b'-') {
        return NOT_FOUND;
    }
    let name: String = match moniker(&wanted) {
        Ok(name) => from_utf16(&name).collect(),
        Err(error) => return error,
    };
    if !is_folder_name(&name) {
        return NOT_FOUND;
    }
    let full = wide(&format!("{all}\\{name}\\AC"));
    path.write(give(core::slice::from_raw_parts(full.as_ptr().cast(), 2 * full.len())).cast());
    if (*path).is_null() { OUT_OF_MEMORY } else { 0 }
}
/// Eigene Schlüssel für Container gibt es in der Registry noch nicht.
#[bridge::export]
pub unsafe extern "system" fn GetAppContainerRegistryLocation(_access: u32, key: *mut u64) -> u32 {
    if !key.is_null() {
        key.write(0);
    }
    0x8007_0032
}
/// Ordner des Benutzers. Fremde Konten gibt es hier nur für den Kernel.
#[bridge::export]
pub unsafe extern "system" fn GetUserProfileDirectoryW(_token: u64, buffer: *mut u16, size: *mut u32) -> i32 {
    let name = wide("USERPROFILE");
    let needed = GetEnvironmentVariableW(name.as_ptr(), null_mut(), 0);
    if size.is_null() || needed == 0 {
        client::set_last_error(if size.is_null() { 87 } else { 2 });
        return 0;
    }
    let room = core::mem::replace(&mut *size, needed);
    if buffer.is_null() || room < needed {
        client::set_last_error(122);
        return 0;
    }
    (GetEnvironmentVariableW(name.as_ptr(), buffer, room) != 0).into()
}

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetEnvironmentStringsW() -> *mut u16;
    fn FreeEnvironmentStringsW(strings: *mut u16) -> i32;
}
/// Die Variablen, mit denen ein neues Programm für diesen Benutzer anfängt, je Zeile `NAME=WERT`
unsafe fn fresh(token: u64, own: bool) -> Result<Vec<Vec<u16>>, u32> {
    let (class, mut text, mut needed) = (if own { TOKEN_ENVIRONMENT } else { TOKEN_ENVIRONMENT_FOR_ALL }, vec![0u16; 4096], 0);
    loop {
        let status = NtQueryInformationToken(token, class, text.as_mut_ptr().cast(), 2 * text.len() as u32, &mut needed);
        if status == Status::BUFFER_TOO_SMALL && needed as usize > 2 * text.len() {
            text.resize(needed as usize / 2 + 256, 0);
            continue;
        }
        if status != Status::SUCCESS {
            return Err(RtlNtStatusToDosError(status));
        }
        return Ok(text[..needed as usize / 2].split(|&unit| unit == 0).filter(|line| !line.is_empty()).map(Vec::from).collect());
    }
}
/// Umgebung für ein neues Programm. Ohne Token kommt nur, was für alle gilt. Die eines anderen Kontos gibt der Kernel nur Administratoren.
#[bridge::export]
pub unsafe extern "system" fn CreateEnvironmentBlock(block: *mut u64, token: u64, inherit: i32) -> i32 {
    /// Gehört einem Benutzer
    const PERSONAL: [&str; 12] = ["USERNAME", "USERDOMAIN", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "HOMEDRIVE", "HOMEPATH", "TEMP", "TMP", "LOGONSERVER",
        "SESSIONNAME", "USERDOMAIN_ROAMINGPROFILE"];
    let failed = |error: u32| {
        client::set_last_error(error);
        0
    };
    if block.is_null() {
        return failed(87);
    }
    block.write(0);
    let name_of = |line: &[u16]| from_utf16(line.split(|&c| c == u16::from(b'=')).next().unwrap_or_default()).collect::<String>();
    let mut lines = if token != 0 {
        fresh(token, true)
    } else {
        let mut own = 0;
        if NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, &mut own) != Status::SUCCESS {
            return failed(5);
        }
        let all = fresh(own, false);
        NtClose(own);
        all
    };
    let lines = match &mut lines {
        Ok(lines) => lines,
        Err(error) => return failed(*error),
    };
    if inherit != 0 {
        // Was nur dieses Programm hier kennt, kommt dazu. Bei gleichem Namen gilt das Gespeicherte.
        let strings = GetEnvironmentStringsW();
        let mut at = strings;
        while *at != 0 {
            let line = slice(at);
            at = at.add(line.len() + 1);
            if !lines.iter().any(|known| name_of(known).eq_ignore_ascii_case(&name_of(line))) {
                lines.push(line.to_vec());
            }
        }
        FreeEnvironmentStringsW(strings);
    }
    if token == 0 {
        lines.retain(|line| !PERSONAL.iter().any(|personal| personal.eq_ignore_ascii_case(&name_of(line))));
        lines.push("USERNAME=SYSTEM".encode_utf16().collect());
    }
    let mut all: Vec<u16> = lines.iter().flat_map(|line| line.iter().copied().chain([0])).collect();
    all.push(0);
    let place = give(core::slice::from_raw_parts(all.as_ptr().cast(), 2 * all.len()));
    block.write(place as u64);
    if place.is_null() { failed(8) } else { 1 }
}
#[bridge::export]
pub unsafe extern "system" fn DestroyEnvironmentBlock(block: *mut u8) -> i32 {
    if block.is_null() {
        client::set_last_error(87);
        return 0;
    }
    i32::from(RtlFreeHeap(client::heap(), 0, block) != 0)
}
/// Wie `ExpandEnvironmentStringsW`, mit den Variablen dieses Benutzers. Ohne Token sind es die des Systems.
#[bridge::export]
pub unsafe extern "system" fn ExpandEnvironmentStringsForUserW(token: u64, text: *const u16, target: *mut u16, size: u32) -> i32 {
    if text.is_null() || target.is_null() || size == 0 {
        client::set_last_error(87);
        return 0;
    }
    let mut block = 0;
    if CreateEnvironmentBlock(&mut block, token, 0) == 0 {
        return 0;
    }
    let lower = |c: u16| if (65..=90).contains(&c) { c + 32 } else { c };
    let value = |name: &[u16]| {
        let mut at = block as *const u16;
        while *at != 0 {
            let line = slice(at);
            at = at.add(line.len() + 1);
            if line.len() > name.len() && line[name.len()] == u16::from(b'=') && line.iter().zip(name).all(|(&a, &b)| lower(a) == lower(b)) {
                return Some(line[name.len() + 1..].to_vec());
            }
        }
        None
    };
    let (mut rest, mut full) = (slice(text), Vec::new());
    while let Some((&first, after)) = rest.split_first() {
        let found = (first == u16::from(b'%')).then(|| after.iter().position(|&c| c == first)).flatten().filter(|&end| end > 0)
            .and_then(|end| Some((value(&after[..end])?, end)));
        match found {
            Some((new, end)) => {
                full.extend(new);
                rest = &after[end + 1..];
            }
            None => {
                full.push(first);
                rest = after;
            }
        }
    }
    DestroyEnvironmentBlock(block as *mut u8);
    full.push(0);
    if full.len() > size as usize {
        client::set_last_error(122);
        return 0;
    }
    core::ptr::copy_nonoverlapping(full.as_ptr(), target, full.len());
    1
}

/// Who wants to know when group policies change. Nothing in NyuOS applies any yet, so they never change and nobody is ever woken. What a
/// program reads from `Software\Policies` at its start holds until it ends.
static WATCHING: client::Mutex<Vec<u64>> = client::Mutex::new(Vec::new());

#[bridge::export]
pub unsafe extern "system" fn RegisterGPNotification(event: u64, _machine: i32) -> i32 {
    if event == 0 {
        return refused(87); // ERROR_INVALID_PARAMETER
    }
    let mut state = [0u32; 2];
    if NtQueryEvent(event, 0, state.as_mut_ptr().cast(), 8, null_mut()) != Status::SUCCESS {
        return refused(6); // ERROR_INVALID_HANDLE
    }
    WATCHING.lock().push(event);
    1
}
#[bridge::export]
pub unsafe extern "system" fn UnregisterGPNotification(event: u64) -> i32 {
    let mut watching = WATCHING.lock();
    let Some(at) = watching.iter().position(|&known| known == event) else { return refused(2) }; // ERROR_FILE_NOT_FOUND
    watching.swap_remove(at);
    1
}
fn refused(error: u32) -> i32 {
    client::set_last_error(error);
    0
}
