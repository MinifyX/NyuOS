// SPDX-License-Identifier: GPL-2.0-or-later
//! `ITaskService`, Ordner, angelegte und laufende Aufgaben. Gemerkt wird hier nichts, jede Frage geht an die Dienstverwaltung.
//! Was der Aufrufer darf, entscheidet allein sie.
use crate::{parts::*, wire::{receive, send, Reader, Writer, LONGEST, PIPE}, *};
use alloc::{format, vec};
use client::{kernel32::{CloseHandle, CreateFileW, GetTickCount64, Sleep}, last_error};
use com::{refuse, Table};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetUserNameW(name: *mut u16, size: *mut u32) -> i32;
    fn LookupAccountNameW(system: *const u16, name: *const u16, sid: *mut u8, sid_size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32;
    fn LookupAccountSidW(system: *const u16, sid: *const u8, name: *mut u16, size: *mut u32, domain: *mut u16, domain_size: *mut u32, kind: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
    fn ConvertStringSidToSidW(text: *const u16, sid: *mut *mut u8) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetComputerNameW(name: *mut u16, size: *mut u32) -> i32;
    fn LocalFree(memory: *mut u8) -> *mut u8;
}

// Aufträge, siehe `dienste/src/tasks.rs`
const LIST: u32 = 100;
const GET: u32 = 101;
const SET: u32 = 102;
const DELETE: u32 = 103;
const NEW_FOLDER: u32 = 104;
const DELETE_FOLDER: u32 = 105;
const RUN: u32 = 106;
const STOP: u32 = 107;
const ENABLE: u32 = 108;

/// So antwortet Windows vor `Connect`.
const NOT_CONNECTED: u32 = 0x8007_04e3;
const UNREACHABLE: u32 = 0x8007_06ba;
const NO_ACCOUNT: u32 = 0x8007_0534;
const NOT_FOUND: u32 = 0x8007_0002;
const BAD_NAME: u32 = 0x8007_007b;

const EMPTY: &str = r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><RegistrationInfo/><Triggers/><Settings>
<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>
<AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>false</StartWhenAvailable><RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
<IdleSettings><StopOnIdleEnd>true</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
<AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden><RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun>
<ExecutionTimeLimit>PT72H</ExecutionTimeLimit><Priority>7</Priority></Settings><Actions/></Task>"#;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn ask(message: Writer) -> Result<Vec<u8>, u32> {
    const READ_WRITE: u32 = 0xc000_0000;
    const EXISTING: u32 = 3;
    const BUSY: u32 = 231;
    if message.0.len() > LONGEST {
        return Err(INVALID);
    }
    let begin = unsafe { GetTickCount64() };
    let pipe = loop {
        let pipe = unsafe { CreateFileW(wide(PIPE).as_ptr(), READ_WRITE, 0, 0, EXISTING, 0, 0) };
        if pipe != u64::MAX {
            break pipe;
        }
        // Wie bei den Diensten: kurz nach dem Start warten, zwischen zwei Anfragen anderer länger.
        if unsafe { GetTickCount64() } - begin > if last_error() == BUSY { 30_000 } else { 2000 } {
            return Err(UNREACHABLE);
        }
        unsafe { Sleep(5) };
    };
    let answer = send(pipe, &message.0).then(|| receive(pipe)).flatten();
    unsafe { CloseHandle(pipe) };
    let answer = answer.ok_or(UNREACHABLE)?;
    let mut answer = Reader(&answer);
    match answer.number().ok_or(UNREACHABLE)? {
        0 => Ok(answer.0.to_vec()),
        error => Err(error),
    }
}
fn to(kind: u32, path: &str) -> Writer {
    Writer::new(kind).text(&path.encode_utf16().collect::<Vec<u16>>())
}
fn code<T>(result: Result<T, u32>) -> u32 {
    result.map_or_else(|error| error, |_| OK)
}
/// Pfade stehen immer von ganz oben. Der oberste Ordner ist leer.
fn join(folder: &str, path: &str) -> String {
    let path = path.trim_matches('\\');
    if path.is_empty() { folder.into() } else { format!("{folder}\\{path}") }
}
fn last(path: &str) -> &str {
    path.rsplit_once('\\').map_or(path, |(_, name)| name)
}
/// Ordner und Aufgaben darin
fn list(folder: &str, hidden: bool) -> Result<[Vec<String>; 2], u32> {
    let answer = ask(to(LIST, folder).number(hidden.into()))?;
    let mut answer = Reader(&answer);
    let mut texts = || answer.texts().map(|all| all.iter().map(|text| String::from_utf16_lossy(text)).collect()).ok_or(UNREACHABLE);
    Ok([texts()?, texts()?])
}
struct State {
    path: String,
    text: String,
    state: u32,
    result: u32,
    /// Sekunden seit 1970 an der Wand, 0 heißt nie
    last: i64,
    next: i64,
}
fn state(path: &str) -> Result<State, u32> {
    let answer = ask(to(GET, path))?;
    let mut answer = Reader(&answer);
    let mut read = || {
        let mut text = || Some(String::from_utf16_lossy(&answer.text()?));
        let (path, text) = (text()?, text()?);
        let (state, result) = (answer.number()?, answer.number()?);
        let mut time = || Some(i64::from(answer.number()?) | i64::from(answer.number()?) << 32);
        Some(State { path, text, state, result, last: time()?, next: time()? })
    };
    read().ok_or(UNREACHABLE)
}

/// Kennung eines Kontos. Eine Kennung selbst bleibt, wie sie ist.
unsafe fn sid(name: &str) -> Option<String> {
    let name = wide(name);
    let mut direct = core::ptr::null_mut();
    if ConvertStringSidToSidW(name.as_ptr(), &mut direct) != 0 {
        LocalFree(direct);
        return Some(String::from_utf16_lossy(&name[..name.len() - 1]));
    }
    let (mut sid, mut size, mut domain, mut domain_size, mut kind) = ([0u32; 17], 68, [0u16; 256], 256, 0);
    if LookupAccountNameW(core::ptr::null(), name.as_ptr(), sid.as_mut_ptr().cast(), &mut size, domain.as_mut_ptr(), &mut domain_size, &mut kind) == 0 {
        return None;
    }
    let mut text = core::ptr::null_mut();
    if ConvertSidToStringSidW(sid.as_ptr().cast(), &mut text) == 0 {
        return None;
    }
    let result = String::from_utf16_lossy(base::text::slice(text));
    LocalFree(text.cast());
    Some(result)
}
/// Name zu einer Kennung
pub unsafe fn name(sid: &str) -> Option<String> {
    let mut direct = core::ptr::null_mut();
    if !sid.starts_with("S-1-") || ConvertStringSidToSidW(wide(sid).as_ptr(), &mut direct) == 0 {
        return None;
    }
    let (mut name, mut size, mut domain, mut domain_size, mut kind) = ([0u16; 257], 257, [0u16; 257], 257, 0);
    let good = LookupAccountSidW(core::ptr::null(), direct, name.as_mut_ptr(), &mut size, domain.as_mut_ptr(), &mut domain_size, &mut kind) != 0;
    LocalFree(direct);
    good.then(|| String::from_utf16_lossy(base::text::slice(name.as_ptr())))
}
/// Legt eine Aufgabe an. Namen von Konten werden zu Kennungen, die Verwaltung kennt nur sie.
unsafe fn register(path: String, xml: &str, flags: i32, user: Variant, password: Variant, logon: i32, result: *mut usize) -> Result<(), u32> {
    const LOGONS: [&str; 7] = ["", "Password", "S4U", "InteractiveToken", "", "", "InteractiveTokenOrPassword"];
    if !result.is_null() {
        result.write(0);
    }
    let mut tree = xml::parse(xml, false).map_err(|_| 0x8004_131au32)?;
    let root = tree.root().ok_or(0x8004_131au32)?;
    let user = user.text().ok_or(INVALID)?;
    let wanted = LOGONS.get(logon as usize).ok_or(INVALID)?;
    // Ohne dass jemand angemeldet ist, läuft hier nichts, und Kennwörter nimmt niemand entgegen.
    if matches!(logon, 1 | 2) || !password.text().ok_or(INVALID)?.is_empty() {
        return Err(NOT_SUPPORTED);
    }
    if !user.is_empty() || !wanted.is_empty() {
        let principals = child(&mut tree, root, "Principals");
        let principal = child(&mut tree, principals, "Principal");
        if !user.is_empty() {
            let name = if logon == 4 { "GroupId" } else { "UserId" };
            if let Some(other) = tree.child(principal, if logon == 4 { "UserId" } else { "GroupId" }) {
                tree.detach(other);
            }
            let id = child(&mut tree, principal, name);
            tree.set_text(id, &user);
        }
        if !wanted.is_empty() {
            let id = child(&mut tree, principal, "LogonType");
            tree.set_text(id, wanted);
        }
    }
    let all: Vec<_> = tree.below(root).collect();
    for id in all {
        if tree.local(id) == "LogonType" && matches!(tree.text(id).trim(), "Password" | "S4U") {
            return Err(NOT_SUPPORTED);
        }
        if matches!(tree.local(id), "UserId" | "GroupId") {
            let known = sid(tree.text(id).trim()).ok_or(NO_ACCOUNT)?;
            tree.set_text(id, &known);
        }
    }
    let text: Vec<u16> = tree.write(root, None).encode_utf16().collect();
    ask(to(SET, &path).text(&text).number(flags as u32))?;
    // Beim bloßen Prüfen gibt es nichts herauszugeben.
    if result.is_null() || flags & 1 != 0 {
        return Ok(());
    }
    good(hand_out((&raw const TASK_TABLE).cast(), &TASK, Thing::Task(path), result))
}
fn good(error: u32) -> Result<(), u32> {
    if error == OK { Ok(()) } else { Err(error) }
}

macro_rules! things {
    ($($name:ident $thing:ident $type:ty;)*) => { $(
        // Diese Tabellen bekommen nur Objekte dieser Art, siehe `hand_out`.
        unsafe fn $name<'a>(this: *const Object) -> &'a $type {
            let Thing::$thing(inner) = &(*this).thing else { unreachable!() };
            inner
        }
    )* };
}
things! { service Service AtomicBool; folder Folder String; folders Folders Vec<String>; tasks Tasks Vec<String>; runs Runs Vec<String>; task Task String; run Run String; }

static SERVICE: [Guid; 1] = [guid(0x2fab_a4c7, 0x4da9, 0x4013, [0x96, 0x97, 0x20, 0xcc, 0x3f, 0xd4, 0x0f, 0x85])];
static SERVICE_TABLE: Table<16> = table(&[&[service_folder as *const (), service_running as *const (), service_new as *const (), service_connect as *const (),
    service_connected as *const (), service_server as *const (), service_user as *const (), service_server as *const (), service_version as *const ()]]);
pub unsafe fn object(kind: *const Guid, result: *mut u64) -> u32 {
    let mut made = 0;
    let error = hand_out((&raw const SERVICE_TABLE).cast(), &SERVICE, Thing::Service(AtomicBool::new(false)), &mut made);
    if error != OK {
        return error;
    }
    let mut found = 0;
    let error = find(made as *mut Object, kind, &mut found);
    release(made as *mut Object);
    result.write(found as u64);
    error
}
unsafe extern "system" fn service_connect(this: *const Object, server: Variant, user: Variant, domain: Variant, password: Variant) -> u32 {
    // Fremde Computer und fremde Konten gibt es hier nicht.
    for value in [server, user, domain, password] {
        match value.text() {
            None => return INVALID,
            Some(text) if !text.is_empty() => return NOT_SUPPORTED,
            _ => {}
        }
    }
    let answer = code(list("", false));
    service(this).store(answer == OK, Relaxed);
    answer
}
unsafe extern "system" fn service_connected(this: *const Object, result: *mut i16) -> u32 {
    tell(-i16::from(service(this).load(Relaxed)), result)
}
unsafe extern "system" fn service_folder(this: *const Object, path: *const u16, result: *mut usize) -> u32 {
    if !service(this).load(Relaxed) {
        return NOT_CONNECTED;
    }
    open_folder(join("", &text(path)), result)
}
unsafe extern "system" fn service_new(_this: *const Object, flags: u32, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    match xml::parse(EMPTY, false) {
        Ok(tree) if flags == 0 => definition(tree, result),
        _ => INVALID,
    }
}
unsafe extern "system" fn service_running(this: *const Object, flags: i32, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if !service(this).load(Relaxed) {
        return NOT_CONNECTED;
    }
    let (mut open, mut found) = (vec![String::new()], Vec::new());
    while let Some(folder) = open.pop() {
        // Ein Ordner kann inzwischen weg sein.
        let Ok([folders, tasks]) = list(&folder, flags & 1 != 0) else { continue };
        open.extend(folders);
        found.extend(tasks.into_iter().filter(|task| state(task).is_ok_and(|state| state.state == 4)));
    }
    hand_out((&raw const RUNS_TABLE).cast(), &RUNS, Thing::Runs(found), result)
}
unsafe extern "system" fn service_version(this: *const Object, result: *mut u32) -> u32 {
    if service(this).load(Relaxed) { tell(0x1_0006, result) } else { NOT_CONNECTED }
}
unsafe fn named(this: *const Object, get: unsafe fn(*mut u16, *mut u32) -> i32, result: *mut *mut u16) -> u32 {
    if !service(this).load(Relaxed) {
        return NOT_CONNECTED;
    }
    let (mut name, mut size) = ([0; 257], 257);
    get(name.as_mut_ptr(), &mut size);
    give(Some(&String::from_utf16_lossy(base::text::slice(name.as_ptr()))), result)
}
unsafe extern "system" fn service_server(this: *const Object, result: *mut *mut u16) -> u32 {
    named(this, |name, size| unsafe { GetComputerNameW(name, size) }, result)
}
unsafe extern "system" fn service_user(this: *const Object, result: *mut *mut u16) -> u32 {
    named(this, |name, size| unsafe { GetUserNameW(name, size) }, result)
}

static FOLDER: [Guid; 1] = [guid(0x8cfa_c062, 0xa080, 0x4c15, [0x9a, 0x88, 0xaa, 0x7c, 0x2a, 0xf8, 0x0d, 0xfc])];
static FOLDER_TABLE: Table<20> = table(&[&[folder_name as *const (), folder_path as *const (), folder_folder as *const (), folder_folders as *const (),
    folder_create as *const (), folder_delete as *const (), folder_task as *const (), folder_tasks as *const (), folder_delete_task as *const (),
    folder_register as *const (), folder_register_definition as *const (), refuse::<3> as *const (), refuse::<3> as *const ()]]);
unsafe fn open_folder(path: String, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    match list(&path, false) {
        Ok(_) => hand_out((&raw const FOLDER_TABLE).cast(), &FOLDER, Thing::Folder(path), result),
        // Einen Ordner mit unmöglichem Namen gibt es nicht, sagt Windows.
        Err(BAD_NAME) => NOT_FOUND,
        Err(error) => error,
    }
}
unsafe extern "system" fn folder_name(this: *const Object, result: *mut *mut u16) -> u32 {
    let path = folder(this);
    give(Some(if path.is_empty() { "\\" } else { last(path) }), result)
}
unsafe extern "system" fn folder_path(this: *const Object, result: *mut *mut u16) -> u32 {
    let path = folder(this);
    give(Some(if path.is_empty() { "\\" } else { path }), result)
}
unsafe extern "system" fn folder_folder(this: *const Object, path: *const u16, result: *mut usize) -> u32 {
    open_folder(join(folder(this), &text(path)), result)
}
unsafe extern "system" fn folder_folders(this: *const Object, _flags: i32, result: *mut usize) -> u32 {
    match list(folder(this), false) {
        Ok([folders, _]) => hand_out((&raw const FOLDERS_TABLE).cast(), &FOLDERS, Thing::Folders(folders), result),
        Err(error) => error,
    }
}
unsafe extern "system" fn folder_create(this: *const Object, name: *const u16, rights: Variant, result: *mut usize) -> u32 {
    // Eigene Rechte je Ordner gibt es nicht.
    if rights.text().is_none_or(|rights| !rights.is_empty()) {
        return NOT_SUPPORTED;
    }
    let path = join(folder(this), &text(name));
    match ask(to(NEW_FOLDER, &path)) {
        Ok(_) if result.is_null() => OK,
        Ok(_) => open_folder(path, result),
        Err(error) => error,
    }
}
unsafe extern "system" fn folder_delete(this: *const Object, name: *const u16, _flags: i32) -> u32 {
    code(ask(to(DELETE_FOLDER, &join(folder(this), &text(name)))))
}
unsafe extern "system" fn folder_task(this: *const Object, path: *const u16, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let path = text(path);
    if path.is_empty() {
        return INVALID;
    }
    match state(&join(folder(this), &path)) {
        Err(BAD_NAME) => NOT_FOUND,
        Ok(state) => hand_out((&raw const TASK_TABLE).cast(), &TASK, Thing::Task(state.path), result),
        Err(error) => error,
    }
}
unsafe extern "system" fn folder_tasks(this: *const Object, flags: i32, result: *mut usize) -> u32 {
    match list(folder(this), flags & 1 != 0) {
        Ok([_, tasks]) => hand_out((&raw const TASKS_TABLE).cast(), &TASKS, Thing::Tasks(tasks), result),
        Err(error) => error,
    }
}
unsafe extern "system" fn folder_delete_task(this: *const Object, name: *const u16, _flags: i32) -> u32 {
    code(ask(to(DELETE, &join(folder(this), &text(name)))))
}
unsafe extern "system" fn folder_register(this: *const Object, path: *const u16, xml: *const u16, flags: i32, user: Variant, password: Variant, logon: i32,
    _rights: Variant, result: *mut usize) -> u32 {
    code(register(join(folder(this), &text(path)), &text(xml), flags, user, password, logon, result))
}
unsafe extern "system" fn folder_register_definition(this: *const Object, path: *const u16, what: *const Object, flags: i32, user: Variant, password: Variant, logon: i32,
    _rights: Variant, result: *mut usize) -> u32 {
    let Some(xml) = definition_text(what) else { return INVALID };
    code(register(join(folder(this), &text(path)), &xml, flags, user, password, logon, result))
}

/// Listen. Gezählt wird ab 1, oder ein Name sucht aus.
unsafe fn pick(all: &[String], index: Variant) -> Option<&String> {
    match index.number() {
        Some(number) => all.get(usize::try_from(number).ok()?.wrapping_sub(1)),
        None => {
            let name = index.text().filter(|name| !name.is_empty())?;
            all.iter().find(|path| last(path).to_lowercase() == name.to_lowercase())
        }
    }
}
macro_rules! lists {
    ($($table:ident $kinds:ident $get:ident $count:ident $item:ident $thing:ident $item_table:ident $item_kinds:ident, $a:literal $b:literal $c:literal $d:expr;)*) => { $(
        static $kinds: [Guid; 1] = [guid($a, $b, $c, $d)];
        static $table: Table<10> = table(&[&[$count as *const (), $item as *const (), NO]]);
        unsafe extern "system" fn $count(this: *const Object, result: *mut i32) -> u32 {
            tell($get(this).len() as i32, result)
        }
        unsafe extern "system" fn $item(this: *const Object, index: Variant, result: *mut usize) -> u32 {
            if result.is_null() {
                return NULL_POINTER;
            }
            result.write(0);
            let Some(path) = pick($get(this), index) else { return INVALID };
            hand_out((&raw const $item_table).cast(), &$item_kinds, Thing::$thing(path.clone()), result)
        }
    )* };
}
lists! {
    FOLDERS_TABLE FOLDERS folders folders_count folders_item Folder FOLDER_TABLE FOLDER, 0x7918_4a66 0x8664 0x423f [0x97, 0xf1, 0x63, 0x73, 0x56, 0xa5, 0xd8, 0x12];
    TASKS_TABLE TASKS tasks tasks_count tasks_item Task TASK_TABLE TASK, 0x8662_7eb4 0x42a7 0x41e4 [0xa4, 0xd9, 0xac, 0x33, 0xa7, 0x2f, 0x2d, 0x52];
    RUNS_TABLE RUNS runs runs_count runs_item Run RUN_TABLE RUN_KIND, 0x6a67_614b 0x6828 0x4fec [0xaa, 0x54, 0x6d, 0x52, 0xe8, 0xf1, 0xf2, 0xdb];
}

static TASK: [Guid; 1] = [guid(0x9c86_f320, 0xdee3, 0x4dd1, [0xb9, 0x72, 0xa3, 0x03, 0xf2, 0x6b, 0x06, 0x1e])];
static TASK_TABLE: Table<25> = table(&[&[task_name as *const (), task_path as *const (), task_state as *const (), task_enabled as *const (), task_enable as *const (),
    task_run as *const (), task_run_more as *const (), task_runs as *const (), task_last as *const (), task_result as *const (), task_missed as *const (), task_next as *const (),
    task_definition as *const (), task_text as *const (), refuse::<3> as *const (), refuse::<3> as *const (), task_stop as *const (), refuse::<5> as *const ()]]);
unsafe extern "system" fn task_name(this: *const Object, result: *mut *mut u16) -> u32 {
    give(Some(last(task(this))), result)
}
unsafe extern "system" fn task_path(this: *const Object, result: *mut *mut u16) -> u32 {
    give(Some(task(this)), result)
}
/// Fragt nach dem Stand und gibt etwas davon heraus.
unsafe fn from_state<T>(path: &str, result: *mut T, get: impl FnOnce(&State) -> T) -> u32 {
    match state(path) {
        Ok(state) => tell(get(&state), result),
        Err(error) => error,
    }
}
unsafe extern "system" fn task_state(this: *const Object, result: *mut u32) -> u32 {
    from_state(task(this), result, |state| state.state)
}
unsafe extern "system" fn task_enabled(this: *const Object, result: *mut i16) -> u32 {
    from_state(task(this), result, |state| {
        let tree = xml::parse(&state.text, false).ok();
        let off = tree.and_then(|tree| tree.child(tree.child(tree.root()?, "Settings")?, "Enabled").map(|id| matches!(tree.text(id).trim(), "false" | "0")));
        -i16::from(off != Some(true))
    })
}
unsafe extern "system" fn task_enable(this: *const Object, on: i16) -> u32 {
    code(ask(to(ENABLE, task(this)).number((on != 0).into())))
}
unsafe extern "system" fn task_run(this: *const Object, words: Variant, result: *mut usize) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    task_start(this, words, 0, result)
}
/// `force` 1: auch wenn Strom, Netz oder Leerlauf gerade nicht passen
unsafe fn task_start(this: *const Object, words: Variant, force: u32, result: *mut usize) -> u32 {
    let Some(words) = words.text() else { return NOT_SUPPORTED };
    match ask(to(RUN, task(this)).text(&words.encode_utf16().collect::<Vec<u16>>()).number(force)) {
        Ok(_) if result.is_null() => OK,
        Ok(_) => hand_out((&raw const RUN_TABLE).cast(), &RUN_KIND, Thing::Run(task(this).clone()), result),
        Err(error) => error,
    }
}
unsafe extern "system" fn task_run_more(this: *const Object, words: Variant, flags: i32, _session: i32, user: *const u16, result: *mut usize) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    // Es läuft immer für das Konto, das in der Aufgabe steht. 2 ist TASK_RUN_IGNORE_CONSTRAINTS.
    if flags & !2 != 0 || !text(user).is_empty() { NOT_SUPPORTED } else { task_start(this, words, u32::from(flags & 2 != 0), result) }
}
unsafe extern "system" fn task_runs(this: *const Object, _flags: i32, result: *mut usize) -> u32 {
    match state(task(this)) {
        Ok(state) => hand_out((&raw const RUNS_TABLE).cast(), &RUNS, Thing::Runs(if state.state == 4 { vec![state.path] } else { Vec::new() }), result),
        Err(error) => error,
    }
}
/// DATE: Tage seit dem 30. Dezember 1899
fn days(seconds: i64) -> f64 {
    seconds as f64 / 86400.0 + 25569.0
}
unsafe extern "system" fn task_last(this: *const Object, result: *mut f64) -> u32 {
    /// Der 30. November 1999. So sagt Windows „nie“.
    const NEVER: f64 = 36494.0;
    from_state(task(this), result, |state| if state.last == 0 { NEVER } else { days(state.last) })
}
unsafe extern "system" fn task_next(this: *const Object, result: *mut f64) -> u32 {
    from_state(task(this), result, |state| if state.next == 0 { 0.0 } else { days(state.next) })
}
unsafe extern "system" fn task_result(this: *const Object, result: *mut u32) -> u32 {
    from_state(task(this), result, |state| state.result)
}
unsafe extern "system" fn task_missed(this: *const Object, result: *mut i32) -> u32 {
    from_state(task(this), result, |_| 0)
}
unsafe extern "system" fn task_definition(this: *const Object, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    match state(task(this)) {
        Ok(state) => xml::parse(&state.text, false).map_or(0x8004_131a, |tree| definition(tree, result)),
        Err(error) => error,
    }
}
unsafe extern "system" fn task_text(this: *const Object, result: *mut *mut u16) -> u32 {
    match state(task(this)) {
        Ok(state) => give(Some(&state.text), result),
        Err(error) => error,
    }
}
unsafe extern "system" fn task_stop(this: *const Object, _flags: i32) -> u32 {
    stop(task(this))
}
/// Läuft gerade nichts, ist auch nichts anzuhalten, und das ist kein Fehler.
fn stop(path: &str) -> u32 {
    match ask(to(STOP, path)) {
        Err(0x8004_130b) => OK,
        answer => code(answer),
    }
}

static RUN_KIND: [Guid; 1] = [guid(0x6537_58fb, 0x7b9a, 0x4f1e, [0xa4, 0x71, 0xbe, 0xeb, 0x8e, 0x9b, 0x83, 0x4e])];
static RUN_TABLE: Table<15> = table(&[&[run_name as *const (), NO, run_path as *const (), run_state as *const (), NO, run_stop as *const (), run_refresh as *const (), NO]]);
unsafe extern "system" fn run_name(this: *const Object, result: *mut *mut u16) -> u32 {
    give(Some(last(run(this))), result)
}
unsafe extern "system" fn run_path(this: *const Object, result: *mut *mut u16) -> u32 {
    give(Some(run(this)), result)
}
unsafe extern "system" fn run_state(this: *const Object, result: *mut u32) -> u32 {
    from_state(run(this), result, |state| state.state)
}
unsafe extern "system" fn run_stop(this: *const Object) -> u32 {
    stop(run(this))
}
unsafe extern "system" fn run_refresh(this: *const Object) -> u32 {
    code(state(run(this)))
}
