// SPDX-License-Identifier: GPL-2.0-or-later
//! Andere Programme finden und starten.
use crate::*;
use crate::container::Capabilities;
use client::{sign, Started, Startup};
use base::parameters;
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use nt::{access::*, offset::*, Attributes, Text, NativeText, PROCESS_CREATE_INHERIT_HANDLES, PS_ATTRIBUTE_CLIENT_ID,
    PS_ATTRIBUTE_HANDLE_LIST, PS_ATTRIBUTE_IMAGE_NAME, PS_ATTRIBUTE_JOB_LIST, PS_ATTRIBUTE_MITIGATION, PS_ATTRIBUTE_CHILDREN, PS_ATTRIBUTE_PSEUDO, PS_ATTRIBUTE_TOKEN, PROCESS_CREATE_BREAKAWAY, PS_ATTRIBUTE_STD_HANDLE_INFO, THREAD_CREATE_SUSPENDED};

const BACKSLASH: u16 = b'\\' as u16;
const QUOTE: u16 = b'"' as u16;
const DOT: u16 = b'.' as u16;
const SPACE: u16 = b' ' as u16;
const NOT_FOUND: u32 = 2;
const FOLDER: u32 = 0x10;
const NOTHING: u32 = u32::MAX;

unsafe fn attributes(path: &[u16]) -> u32 {
    let path: Vec<u16> = path.iter().copied().chain([0]).collect();
    file::GetFileAttributesW(path.as_ptr())
}
/// Vollständiger Pfad, falls es dort eine Datei gibt
unsafe fn existing(path: &[u16]) -> Option<Vec<u16>> {
    let full = file::full_path(path)?;
    let found = attributes(&full);
    (found != NOTHING && found & FOLDER == 0).then_some(full)
}

/// Sucht eine Datei wie Windows: beim Programm selbst, im aktuellen Ordner, bei Windows, dann in `Path`.
/// `folders` ersetzt diese Liste.
unsafe fn search(name: &[u16], ending: &[u16], folders: Option<&[u16]>) -> Option<Vec<u16>> {
    let last = name.rsplit(|&c| c == BACKSLASH || c == b'/'.into()).next().unwrap_or(name);
    let mut full = name.to_vec();
    if !last.contains(&DOT) {
        full.extend_from_slice(ending);
    }
    // Mit Ordner oder Laufwerk ist schon gesagt, wo die Datei liegt.
    if last.len() != name.len() || name.contains(&b':'.into()) {
        return existing(&full);
    }
    let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let mut places = Vec::new();
    match folders {
        Some(folders) => places.push(folders.to_vec()),
        None => {
            let own = &*parameters::<NativeText>(PARAMETERS_IMAGE);
            let own = core::slice::from_raw_parts(own.start, usize::from(own.length) / 2);
            let end = own.iter().rposition(|&c| c == BACKSLASH).unwrap_or(0);
            places.push(own[..end].to_vec());
            places.extend([wide("."), wide(r"C:\Windows\System32"), wide(r"C:\Windows")]);
            if SEARCH_MODE.load(Relaxed) & SAFE != 0 {
                places[1..].rotate_left(1);
            }
            places.extend(process::variable(&wide("Path")));
        }
    }
    places.iter().flat_map(|list| list.split(|&c| c == b';'.into())).filter(|folder| !folder.is_empty())
        .find_map(|folder| existing(&[folder, &[BACKSLASH], &full].concat()))
}
fn is_blank(name: &[u16]) -> bool {
    name.iter().all(|&unit| unit == SPACE)
}
#[bridge::export]
pub unsafe extern "system" fn SearchPathW(folders: *const u16, name: *const u16, ending: *const u16, size: u32,
    buffer: *mut u16, last: *mut *mut u16) -> u32 {
    let text = |text: *const u16| (!text.is_null()).then(|| text::slice(text));
    if is_blank(text(name).unwrap_or(&[])) {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    let Some(path) = search(text::slice(name), text(ending).unwrap_or(&[]), text(folders)) else {
        return fail(NOT_FOUND) as u32;
    };
    let used = give(&path, buffer, size);
    if used as usize == path.len() && !last.is_null() {
        last.write(buffer.add(path.iter().rposition(|&c| c == BACKSLASH).map_or(0, |at| at + 1)));
    }
    used
}
#[bridge::export]
pub unsafe extern "system" fn SearchPathA(folders: *const u8, name: *const u8, ending: *const u8, size: u32,
    buffer: *mut u8, last: *mut *mut u8) -> u32 {
    let text = |text: *const u8| (!text.is_null()).then(|| wide(text));
    let name = text(name).unwrap_or_default();
    if is_blank(&name) {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    let Some(path) = search(&name, &text(ending).unwrap_or_default(), text(folders).as_deref()) else {
        return fail(NOT_FOUND) as u32;
    };
    let path = narrow(&path);
    let used = give(&path, buffer, size);
    if used as usize == path.len() && !last.is_null() {
        last.write(buffer.add(path.iter().rposition(|&c| c == b'\\').map_or(0, |at| at + 1)));
    }
    used
}

/// Small files with the names by which programs in packages start, see `ALIASES` in `paket`. Only the system writes there.
const PACKAGES: &str = r"C:\Programme\WindowsApps\";
const NAMES: &str = r"C:\Programme\WindowsApps\Namen\";
/// The program behind such a name. `None` for every other path.
unsafe fn behind_name(path: &[u16]) -> Option<Vec<u16>> {
    const READ: u32 = 0x8000_0000;
    let (folder, name) = path.split_at_checked(NAMES.len())?;
    if !file::same(folder, NAMES) || name.contains(&BACKSLASH) {
        return None;
    }
    let whole: Vec<u16> = path.iter().copied().chain([0]).collect();
    let file = file::CreateFileW(whole.as_ptr(), READ, 7, 0, 3, 0, 0);
    if file == INVALID_HANDLE {
        return None;
    }
    let (mut text, mut count) = ([0u8; 1024], 0);
    let done = file::ReadFile(file, text.as_mut_ptr(), text.len() as u32, &mut count, null_mut());
    NtClose(file);
    let target = core::str::from_utf8(&text[..count as usize]).ok().filter(|text| done != 0 && !text.is_empty())?;
    existing(&PACKAGES.encode_utf16().chain(target.encode_utf16()).collect::<Vec<_>>())
}

/// Programm am Anfang einer Befehlszeile. Ohne Anführungszeichen gilt der kürzeste Anfang bis zu einem
/// Leerzeichen, zu dem es eine Datei gibt.
unsafe fn program_of(line: &[u16]) -> Option<Vec<u16>> {
    let exe: Vec<u16> = ".exe".encode_utf16().collect();
    if let Some(rest) = line.strip_prefix(&[QUOTE]) {
        let name = rest.split(|&c| c == QUOTE).next()?;
        let name = &name[..name.iter().rposition(|&c| c != SPACE).map_or(0, |at| at + 1)];
        return if name.is_empty() { None } else { search(name, &exe, None) };
    }
    let line = &line[line.iter().take_while(|&&c| c == SPACE).count()..];
    let ends = line.iter().enumerate().filter(|(_, &c)| c == SPACE || c == 9).map(|(at, _)| at).chain([line.len()]);
    ends.filter(|&end| end > 0).find_map(|end| search(&line[..end], &exe, None))
}

const DEBUG: u32 = 3;
const SUSPENDED: u32 = 4;
const DETACHED: u32 = 8;
const NO_WINDOW: u32 = 0x800_0000;
/// Heraus aus dem Job des Aufrufers
const BREAKAWAY: u32 = 0x100_0000;
const WIDE_ENVIRONMENT: u32 = 0x400;
const EXTENDED: u32 = 0x8_0000;
const USE_HANDLES: u32 = 0x100;

/// PROC_THREAD_ATTRIBUTE_LIST, für Programme undurchsichtig: Platz, belegt, dann je Eintrag Art, Größe und Zeiger
const LIST_HEAD: usize = 2;
const WORD: usize = size_of::<Word>();
/// In welchen AppContainer, und ob dort auch nicht gilt, was allen Containern erlaubt ist. Beides kennt der Kernel nur als Token.
const SECURITY_CAPABILITIES: u64 = 0x2_0009;
const ALL_PACKAGES: u64 = 0x2_000f;
/// Ob die Kinder eines Programms aus einem Paket im Paket bleiben. Für alle anderen ändert das nichts. WebView2 startet nur damit.
const PACKAGE_TREE: u64 = 0x2_0012;
/// Was Windows beim Start zu dieser Regel sagt. Bekannt sind die unteren vier Bits.
fn package_tree(rule: u32) -> Result<(), u32> {
    match rule {
        _ if rule & 3 == 3 => Err(ERROR_INVALID_PARAMETER), // bleiben und gehen zugleich
        _ if rule & 8 != 0 => Err(1314), // ERROR_PRIVILEGE_NOT_HELD
        _ => Ok(()),
    }
}
unsafe fn extras(list: *const Word) -> Vec<[u64; 3]> {
    core::slice::from_raw_parts(list.add(LIST_HEAD).cast::<[Word; 3]>(), list.add(1).read() as usize).iter().map(|entry| entry.map(u64::from)).collect()
}
#[bridge::export]
pub unsafe extern "system" fn InitializeProcThreadAttributeList(list: *mut Word, count: u32, flags: u32, size: *mut u64) -> i32 {
    if flags != 0 || size.is_null() || count > 64 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let needed = (WORD * LIST_HEAD) as u64 + 3 * WORD as u64 * u64::from(count);
    let room = core::mem::replace(&mut *size, needed);
    if list.is_null() || room < needed {
        return fail(122);
    }
    list.write(count.into());
    list.add(1).write(0);
    1
}
/// Bisher gehen die Handles, die ein neues Programm bekommen soll, die Jobs, in die es gleich kommt, Schutzregeln und ein AppContainer.
#[bridge::export]
pub unsafe extern "system" fn UpdateProcThreadAttribute(list: *mut Word, flags: u32, kind: u64, value: u64, size: u64,
    old: u64, old_size: u64) -> i32 {
    if flags != 0 || old != 0 || old_size != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let fits = match kind {
        PS_ATTRIBUTE_HANDLE_LIST | PS_ATTRIBUTE_JOB_LIST => size != 0 && size % WORD as u64 == 0,
        PS_ATTRIBUTE_PSEUDO => size == WORD as u64,
        PS_ATTRIBUTE_MITIGATION => matches!(size, 4 | 8 | 16),
        PS_ATTRIBUTE_CHILDREN | ALL_PACKAGES | PACKAGE_TREE => size == 4,
        SECURITY_CAPABILITIES => size == size_of::<Capabilities>() as u64,
        _ => return fail(ERROR_NOT_SUPPORTED),
    };
    if value == 0 || !fits {
        return fail(24); // ERROR_BAD_LENGTH
    }
    let used = list.add(1).read();
    if used >= list.read() {
        return fail(31); // ERROR_GEN_FAILURE, kein Platz mehr in der Liste
    }
    if extras(list).iter().any(|entry| entry[0] == kind) {
        return fail(698); // ERROR_OBJECT_NAME_EXISTS
    }
    list.add(LIST_HEAD).cast::<[Word; 3]>().add(used as usize).write([kind as Word, size as Word, value as Word]);
    list.add(1).write(used + 1);
    1
}
#[bridge::export]
pub extern "system" fn DeleteProcThreadAttributeList(_list: *mut Word) {}

struct Order {
    /// In wessen Namen, 0 = im eigenen
    token: u64,
    name: Option<Vec<u16>>,
    line: Option<Vec<u16>>,
    security: [u64; 2],
    inherit: bool,
    flags: u32,
    /// Einträge mit je einer 0
    environment: Vec<u16>,
    folder: Option<Vec<u16>>,
    title: Option<Vec<u16>>,
    /// `Desktop` oder `Station\Desktop`
    desktop: Option<Vec<u16>>,
}

/// Umgebung aus einem Block von Einträgen, der mit einer leeren Zeile endet
unsafe fn block<T: Copy + PartialEq + Default>(start: *const T) -> &'static [T] {
    let mut length = 0;
    while start.add(length).read() != T::default() {
        while start.add(length).read() != T::default() {
            length += 1;
        }
        length += 1;
    }
    core::slice::from_raw_parts(start, length)
}
unsafe fn environment_of(start: u64, flags: u32) -> Vec<u16> {
    match start {
        0 => {
            let _guard = process::ENVIRONMENT.lock();
            process::environment().into()
        }
        _ if flags & WIDE_ENVIRONMENT != 0 => block(start as *const u16).into(),
        _ => text::utf16(text::from_utf8(block(start as *const u8))).collect(),
    }
}

/// Das Programm soll in einen Container: Token dafür, und die Ordner in der Umgebung zeigen in dessen Profil.
unsafe fn contain(order: &mut Order, extra: &[[u64; 3]]) -> Result<Option<u64>, u32> {
    let find = |kind| extra.iter().find(|entry| entry[0] == kind);
    let Some(&[_, _, wanted]) = find(SECURITY_CAPABILITIES) else {
        return if find(ALL_PACKAGES).is_some() { Err(ERROR_INVALID_PARAMETER) } else { Ok(None) };
    };
    let wanted = (wanted as *const Capabilities).read();
    // Wie bei Windows macht jeder Wert dort streng.
    let token = container::contain(order.token, &wanted, find(ALL_PACKAGES).is_some())?;
    if token == 0 {
        return Err(5); // In diesem Container läuft es schon.
    }
    let folder = match container::folder(wanted.container) {
        Ok(folder) => folder,
        Err(error) => {
            NtClose(token);
            return Err(error);
        }
    };
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let changed = [("LOCALAPPDATA", ""), ("TEMP", "\\Temp"), ("TMP", "\\Temp")].map(|(name, inner)| (wide(name), [&folder[..], &wide(inner)].concat()));
    let mut environment = Vec::new();
    for entry in order.environment.split(|&c| c == 0).filter(|entry| !entry.is_empty()) {
        if !changed.iter().any(|(name, _)| process::is_name(entry, name)) {
            environment.extend_from_slice(entry);
            environment.push(0);
        }
    }
    for (name, value) in &changed {
        environment.extend([&name[..], &wide("="), value, &[0]].concat());
    }
    environment.push(0);
    order.environment = environment;
    order.token = token;
    Ok(Some(token))
}

unsafe fn start(mut order: Order, startup: &Startup, result: *mut Started) -> i32 {
    if order.flags & DEBUG != 0 {
        return fail(ERROR_NOT_SUPPORTED);
    }
    let extra = match order.flags & EXTENDED != 0 {
        true => (startup as *const Startup).add(1).cast::<*const Word>().read(),
        false => null(),
    };
    let extra = if extra.is_null() { Vec::new() } else { extras(extra) };
    if let Some(Err(error)) = extra.iter().find(|entry| entry[0] == PACKAGE_TREE).map(|entry| package_tree((entry[2] as *const u32).read())) {
        return fail(error);
    }
    let own_token = match contain(&mut order, &extra) {
        Ok(token) => token,
        Err(error) => return fail(error),
    };
    let result = start_in(order, startup, &extra, result);
    if let Some(token) = own_token {
        NtClose(token);
    }
    result
}
unsafe fn start_in(order: Order, startup: &Startup, extra: &[[u64; 3]], result: *mut Started) -> i32 {
    let extra: Vec<_> = extra.iter().filter(|entry| !matches!(entry[0], SECURITY_CAPABILITIES | ALL_PACKAGES | PACKAGE_TREE)).collect();
    result.write(Started::default());
    let folder = match order.folder {
        None => file::current_directory().to_vec(),
        Some(folder) => match file::full_path(&folder) {
            Some(full) if attributes(&full) != NOTHING && attributes(&full) & FOLDER != 0 => full,
            _ => return fail(267), // ERROR_DIRECTORY
        },
    };
    let path = match (&order.name, &order.line) {
        (Some(name), _) if name.is_empty() => return fail(3), // ERROR_PATH_NOT_FOUND
        // Wie bei Windows darf die Befehlszeile nicht mit einem Leerzeichen anfangen.
        (None, Some(line)) if matches!(line.first(), None | Some(&SPACE) | Some(&9)) || line.first() == Some(&QUOTE)
            && is_blank(line[1..].split(|&c| c == QUOTE).next().unwrap_or(&[])) => return fail(ERROR_INVALID_PARAMETER),
        (Some(name), _) => {
            let exe: Vec<u16> = ".exe".encode_utf16().collect();
            existing(name).or_else(|| existing(&[&name[..], &exe].concat()))
        }
        (None, Some(line)) => program_of(line),
        (None, None) => return fail(ERROR_INVALID_PARAMETER),
    };
    let Some(mut path) = path else { return fail(NOT_FOUND) };
    if let Some(program) = behind_name(&path) {
        path = program;
    }
    let mut line = order.line.unwrap_or_else(|| [&[QUOTE], &order.name.unwrap_or_default()[..], &[QUOTE]].concat());
    // Skripte führt die Eingabezeile aus.
    let ending: alloc::string::String = char::decode_utf16(path[path.len().saturating_sub(4)..].iter().copied()).map(|c| c.unwrap_or('?')).collect();
    if ending.eq_ignore_ascii_case(".bat") || ending.eq_ignore_ascii_case(".cmd") {
        const SHELL: &str = r"C:\Windows\System32\cmd.exe";
        path = SHELL.encode_utf16().collect();
        line = [&alloc::format!("\"{SHELL}\" /s /c \"").encode_utf16().collect::<Vec<_>>()[..], &line, &[QUOTE]].concat();
    }
    if line.len() > 32_766 {
        return fail(206);
    }
    let image = match file::kernel_path(&path) {
        Ok(image) => image,
        Err(status) => return done(status),
    };

    // RTL_USER_PROCESS_PARAMETERS, nur was der Kernel liest, und der immer mit 64 Bit
    use nt::offset_64::*;
    let mut data = alloc::vec![0u64; PARAMETERS_SIZE as usize / 8];
    let mut set = |offset: u64, value: u64| data[offset as usize / 8] = value;
    let desktop = order.desktop.unwrap_or_default();
    let title = order.title.unwrap_or(path);
    let (line, folder, desktop, title) = (Text::new(&line), Text::new(&folder), Text::new(&desktop), Text::new(&title));
    set(0, PARAMETERS_SIZE << 32 | PARAMETERS_SIZE);
    set(PARAMETERS_FLAGS, 1);
    for (offset, text) in [(PARAMETERS_COMMAND_LINE, &line), (PARAMETERS_DIRECTORY, &folder), (PARAMETERS_DESKTOP, &desktop), (PARAMETERS_TITLE, &title)] {
        set(offset, u64::from(text.length) | u64::from(text.capacity) << 16);
        set(offset + 8, (&raw const text.start).cast::<u64>().read());
    }
    if startup.more_data != 0 {
        set(PARAMETERS_RUNTIME, u64::from(startup.more) | u64::from(startup.more) << 16);
        set(PARAMETERS_RUNTIME + 8, startup.more_data as usize as u64);
    }
    set(PARAMETERS_ENVIRONMENT, order.environment.as_ptr() as u64);
    set(PARAMETERS_ENVIRONMENT_SIZE, size_of_val(&order.environment[..]) as u64);
    for (i, pair) in startup.window.chunks(2).enumerate() {
        set(PARAMETERS_WINDOW + 8 * i as u64, u64::from(pair[0]) | u64::from(pair[1]) << 32);
    }
    set(PARAMETERS_WINDOW + 32, startup.show.into());
    // Entweder nennt das Programm die drei Handles selbst, dann müssen sie vererbbar sein, oder ein Programm
    // an der Eingabezeile bekommt unsere.
    let alone = order.flags & (DETACHED | NO_WINDOW) != 0;
    let own = startup.window[7] & USE_HANDLES != 0;
    let standard = match own {
        true => startup.standard.map(sign),
        false if alone => [0; 3],
        false => parameters::<[Word; 3]>(nt::offset::PARAMETERS_STDIN).read().map(sign),
    };
    for (i, handle) in standard.into_iter().enumerate() {
        set(PARAMETERS_STDIN + 8 * i as u64, handle);
    }
    const REQUEST_COPY: u32 = 1;
    let console = [if own || alone { 0 } else { REQUEST_COPY }, 3];
    let mut ids = [0u64; 2];
    let mut list = alloc::vec![8 + 32 * (3 + extra.len() as u64),
        PS_ATTRIBUTE_IMAGE_NAME, size_of_val(&image[..]) as u64, image.as_ptr() as u64, 0,
        PS_ATTRIBUTE_CLIENT_ID, 16, &raw mut ids as u64, 0,
        PS_ATTRIBUTE_STD_HANDLE_INFO, 8, console.as_ptr() as u64, 0];
    if order.token != 0 {
        list[0] += 32;
        list.extend([PS_ATTRIBUTE_TOKEN, 8, order.token, 0]);
    }
    // Handles stehen beim Kernel immer in voller Breite.
    let own: Vec<(&[u64; 3], Vec<u64>)> = extra.iter().map(|&entry| (entry, match entry[0] {
        PS_ATTRIBUTE_HANDLE_LIST | PS_ATTRIBUTE_JOB_LIST if WORD != 8 =>
            core::slice::from_raw_parts(entry[2] as *const Word, entry[1] as usize / WORD).iter().map(|&handle| sign(handle)).collect(),
        _ => Vec::new(),
    })).collect();
    list.extend(own.iter().flat_map(|(&[kind, size, value], long)| match long.len() {
        0 if kind == PS_ATTRIBUTE_PSEUDO => [kind, 8, value, 0],
        0 => [kind, size, value, 0],
        count => [kind, 8 * count as u64, long.as_ptr() as u64, 0],
    }));

    let [process_attributes, thread_attributes] = order.security.map(|security| {
        let mut attributes = Attributes::new(null());
        attributes.flags = sync::inherit(security);
        attributes
    });
    let (mut process, mut thread) = (0, 0);
    let status = NtCreateUserProcess(&mut process, &mut thread, PROCESS_ALL, THREAD_ALL, &process_attributes,
        &thread_attributes, if order.inherit { PROCESS_CREATE_INHERIT_HANDLES } else { 0 }
            | if order.flags & BREAKAWAY != 0 { PROCESS_CREATE_BREAKAWAY } else { 0 },
        if order.flags & SUSPENDED != 0 { THREAD_CREATE_SUSPENDED } else { 0 }, data.as_ptr().cast(), null_mut(),
        list.as_ptr());
    if failed(status) {
        return 0;
    }
    result.write(Started { process: process as Word, thread: thread as Word, process_id: ids[0] as u32, thread_id: ids[1] as u32 });
    1
}

#[bridge::export]
pub unsafe extern "system" fn CreateProcessW(name: *const u16, line: *const u16, process: u64, thread: u64,
    inherit: i32, flags: u32, environment: u64, folder: *const u16, startup: *const Startup, result: *mut Started) -> i32 {
    let text = |text: *const u16| (!text.is_null()).then(|| text::slice(text).to_vec());
    start(Order { token: 0, name: text(name), line: text(line), security: [process, thread], inherit: inherit != 0, flags,
        environment: environment_of(environment, flags), folder: text(folder), title: text((*startup).title as *const _),
        desktop: text((*startup).desktop as *const _) }, &*startup, result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateProcessA(name: *const u8, line: *const u8, process: u64, thread: u64,
    inherit: i32, flags: u32, environment: u64, folder: *const u8, startup: *const Startup, result: *mut Started) -> i32 {
    let text = |text: *const u8| (!text.is_null()).then(|| wide(text));
    start(Order { token: 0, name: text(name), line: text(line), security: [process, thread], inherit: inherit != 0, flags,
        environment: environment_of(environment, flags), folder: text(folder), title: text((*startup).title as *const _),
        desktop: text((*startup).desktop as *const _) }, &*startup, result)
}
/// Ohne besondere Erlaubnis geht das nur mit einem Token, das höchstens so viel darf wie das eigene.
#[bridge::export]
pub unsafe extern "system" fn CreateProcessAsUserW(token: u64, name: *const u16, line: *const u16, process: u64, thread: u64,
    inherit: i32, flags: u32, environment: u64, folder: *const u16, startup: *const Startup, result: *mut Started) -> i32 {
    let text = |text: *const u16| (!text.is_null()).then(|| text::slice(text).to_vec());
    start(Order { token, name: text(name), line: text(line), security: [process, thread], inherit: inherit != 0, flags,
        environment: environment_of(environment, flags), folder: text(folder), title: text((*startup).title as *const _),
        desktop: text((*startup).desktop as *const _) }, &*startup, result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateProcessAsUserA(token: u64, name: *const u8, line: *const u8, process: u64, thread: u64,
    inherit: i32, flags: u32, environment: u64, folder: *const u8, startup: *const Startup, result: *mut Started) -> i32 {
    let text = |text: *const u8| (!text.is_null()).then(|| wide(text));
    start(Order { token, name: text(name), line: text(line), security: [process, thread], inherit: inherit != 0, flags,
        environment: environment_of(environment, flags), folder: text(folder), title: text((*startup).title as *const _),
        desktop: text((*startup).desktop as *const _) }, &*startup, result)
}
/// Windows startet hier über einen Dienst, bei uns gelten dieselben Grenzen wie bei `CreateProcessAsUserW`. Handles erbt so ein Programm nie.
#[bridge::export]
pub unsafe extern "system" fn CreateProcessWithTokenW(token: u64, logon: u32, name: *const u16, line: *const u16, flags: u32, environment: u64,
    folder: *const u16, startup: *const Startup, result: *mut Started) -> i32 {
    const NETWORK_ONLY: u32 = 2;
    if logon & NETWORK_ONLY != 0 {
        return fail(ERROR_NOT_SUPPORTED);
    }
    CreateProcessAsUserW(token, name, line, 0, 0, 0, flags, environment, folder, startup, result)
}
/// Aus Windows 3.1. Über 31 heißt Erfolg.
#[bridge::export]
pub unsafe extern "system" fn WinExec(line: *const u8, show: u32) -> u32 {
    let mut startup = Startup { show: show as u16, ..Startup::EMPTY };
    startup.window[7] = 1; // STARTF_USESHOWWINDOW
    let mut result = Started::default();
    if CreateProcessA(null(), line, 0, 0, 0, 0, 0, null(), &startup, &mut result) == 0 {
        return client::last_error().min(31);
    }
    NtClose(result.process.into());
    NtClose(result.thread.into());
    33
}
/// Sucht `SearchPath` im Arbeitsordner erst nach den Ordnern von Windows?
static SEARCH_MODE: AtomicU32 = AtomicU32::new(0);
const SAFE: u32 = 1;
/// Mit 0x8000 lässt es sich danach nicht mehr ändern.
#[bridge::export]
pub extern "system" fn SetSearchPathMode(mode: u32) -> i32 {
    const UNSAFE: u32 = 0x1_0000;
    const PERMANENT: u32 = 0x8000;
    if !matches!(mode, SAFE | UNSAFE) && mode != SAFE | PERMANENT {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let change = SEARCH_MODE.try_update(Relaxed, Relaxed, |old| (old & PERMANENT == 0 || mode == old).then_some(mode));
    if change.is_ok() { 1 } else { fail(5) }
}
unsafe fn needs_current(has_folder: bool) -> i32 {
    let name: Vec<u16> = "NoDefaultCurrentDirectoryInExePath".encode_utf16().collect();
    (has_folder || process::variable(&name).is_none()).into()
}
/// Gehört der Arbeitsordner zu den Orten, an denen nach diesem Programm gesucht wird?
#[bridge::export]
pub unsafe extern "system" fn NeedCurrentDirectoryForExePathW(name: *const u16) -> i32 {
    needs_current(text::slice(name).contains(&BACKSLASH))
}
#[bridge::export]
pub unsafe extern "system" fn NeedCurrentDirectoryForExePathA(name: *const u8) -> i32 {
    needs_current(text::slice(name).contains(&b'\\'))
}
/// Passt ein Name in die alte Form mit acht und drei Zeichen?
unsafe fn short_name(name: Option<Vec<u16>>, has_space: *mut i32, is_legal: *mut i32) -> i32 {
    let Some(name) = name.filter(|_| !is_legal.is_null()) else { return fail(ERROR_INVALID_PARAMETER) };
    let is_bad = |&c: &u16| c < 32 || br#""*+,/:;<=>?[\]|"#.iter().any(|&bad| c == bad.into());
    let mut parts = name.splitn(2, |&c| c == DOT);
    let (stem, ending) = (parts.next().unwrap_or(&[]), parts.next());
    let special = matches!(name[..], [] | [DOT] | [DOT, DOT]);
    let fits = !stem.is_empty() && stem.len() <= 8 && ending.is_none_or(|ending| (1..=3).contains(&ending.len()) && !ending.contains(&DOT));
    let legal = !name.iter().any(is_bad) && (special || fits);
    is_legal.write(legal.into());
    if legal && !has_space.is_null() {
        has_space.write(name.contains(&SPACE).into());
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn CheckNameLegalDOS8Dot3W(name: *const u16, _old: *mut u8, _size: u32, has_space: *mut i32, is_legal: *mut i32) -> i32 {
    short_name((!name.is_null()).then(|| text::slice(name).to_vec()), has_space, is_legal)
}
#[bridge::export]
pub unsafe extern "system" fn CheckNameLegalDOS8Dot3A(name: *const u8, _old: *mut u8, _size: u32, has_space: *mut i32, is_legal: *mut i32) -> i32 {
    short_name((!name.is_null()).then(|| wide(name)), has_space, is_legal)
}
