// SPDX-License-Identifier: GPL-2.0-or-later
//! `sc` verwaltet Dienste, `net start` und `net stop` starten und beenden sie. Der Rest von `net` steht in `shares.rs`. Installer rufen beides gern auf.
use crate::{sys, tool::{fail, say, Word, Work}};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenSCManagerW(machine: *const u16, database: *const u16, access: u32) -> u64;
    fn OpenServiceW(manager: u64, name: *const u16, access: u32) -> u64;
    fn CloseServiceHandle(handle: u64) -> i32;
    fn CreateServiceW(manager: u64, name: *const u16, display: *const u16, access: u32, kind: u32, start: u32, error: u32, path: *const u16,
        group: *const u16, tag: *mut u32, needs: *const u16, account: *const u16, password: *const u16) -> u64;
    fn DeleteService(service: u64) -> i32;
    fn ChangeServiceConfigW(service: u64, kind: u32, start: u32, error: u32, path: *const u16, group: *const u16, tag: *mut u32,
        needs: *const u16, account: *const u16, password: *const u16, display: *const u16) -> i32;
    fn ChangeServiceConfig2W(service: u64, level: u32, info: *const nt::Word) -> i32;
    fn QueryServiceConfigW(service: u64, buffer: *mut nt::Word, size: u32, needed: *mut u32) -> i32;
    fn QueryServiceConfig2W(service: u64, level: u32, buffer: *mut nt::Word, size: u32, needed: *mut u32) -> i32;
    fn QueryServiceStatusEx(service: u64, level: u32, status: *mut Status, size: u32, needed: *mut u32) -> i32;
    fn StartServiceW(service: u64, count: u32, words: *const *const u16) -> i32;
    fn ControlService(service: u64, code: u32, status: *mut Status) -> i32;
    fn EnumServicesStatusExW(manager: u64, level: u32, kind: u32, state: u32, buffer: *mut nt::Word, size: u32, needed: *mut u32, count: *mut u32,
        resume: *mut u32, group: *const u16) -> i32;
    fn EnumDependentServicesW(service: u64, state: u32, buffer: *mut nt::Word, size: u32, needed: *mut u32, count: *mut u32) -> i32;
    fn GetServiceKeyNameW(manager: u64, display: *const u16, buffer: *mut u16, size: *mut u32) -> i32;
    fn GetServiceDisplayNameW(manager: u64, name: *const u16, buffer: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn Sleep(milliseconds: u32);
}
/// SERVICE_STATUS_PROCESS
type Status = [u32; 9];
const KEEP: u32 = u32::MAX;
const STOPPED: u32 = 1;
const RUNNING: u32 = 4;

struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}
/// Welcher Aufruf scheiterte und warum
type Failed = (&'static str, u32);
fn handle(value: u64, call: &'static str) -> Result<Handle, Failed> {
    if value != 0 { Ok(Handle(value)) } else { Err((call, sys::last_error())) }
}
fn check(answer: i32, call: &'static str) -> Result<(), Failed> {
    if answer != 0 { Ok(()) } else { Err((call, sys::last_error())) }
}
fn manager(access: u32) -> Result<Handle, Failed> {
    handle(unsafe { OpenSCManagerW(null(), null(), access) }, "OpenSCManager")
}
fn open(name: &str, access: u32) -> Result<Handle, Failed> {
    let manager = manager(1)?;
    handle(unsafe { OpenServiceW(manager.0, sys::wide(name).as_ptr(), access) }, "OpenService")
}
/// So sieht jeder Fehler von `sc` aus. Die Endzahl ist die Fehlernummer.
fn failed((call, error): Failed) -> i32 {
    say(&format!("[SC] {call} FEHLER {error}:\r\n\r\n{}\r\n\r\n", sys::message(error)));
    error as i32
}
fn done(call: &str) -> i32 {
    say(&format!("[SC] {call} ERFOLG\r\n"));
    0
}

const KINDS: [(u32, &str); 6] = [(1, "KERNEL_DRIVER"), (2, "FILE_SYSTEM_DRIVER"), (0x10, "WIN32_OWN_PROCESS"), (0x20, "WIN32_SHARE_PROCESS"), (0x30, "WIN32"), (8, "RECOGNIZER_DRIVER")];
/// `gap` steht vor „(interactive)" und, wenn das fehlt, dahinter
fn kind(kind: u32, gap: &str) -> String {
    const PACKAGED: u32 = 0x200;
    let name = match kind {
        // Mehrere Benutzer teilen sich dieses Programm. Dafür hat `sc` keinen Namen.
        0xf0 => " ERROR",
        0x50 => "USER_OWN_PROCESS TEMPLATE",
        0x60 => "USER_SHARE_PROCESS TEMPLATE",
        0xd0 => "USER_OWN_PROCESS INSTANCE",
        0xe0 => "USER_SHARE_PROCESS INSTANCE",
        kind if kind & PACKAGED != 0 => "WIN32_PACKAGED_PROCESS",
        kind => KINDS.iter().find(|(number, _)| *number == kind & 0x3f).map_or("", |(_, name)| name),
    };
    format!("{kind:x}  {name}{gap}{}", if kind & 0x100 != 0 { "(interactive)" } else { "" })
}
/// Zahlen eines Zustands, wie `sc` sie zeigt. `accepts`: auch, was der Dienst annimmt
fn show_status(status: &Status, accepts: bool) -> String {
    const STATES: [&str; 8] = ["", "STOPPED", "START_PENDING", "STOP_PENDING", "RUNNING", "CONTINUE_PENDING", "PAUSE_PENDING", "PAUSED"];
    let [own, state, takes, error, special, check, hint, ..] = *status;
    let mut text = format!("        TYPE               : {}\r\n        STATE              : {state}  {} \r\n", kind(own, "  "), STATES.get(state as usize).unwrap_or(&""));
    // Wer steht, nimmt nichts an.
    if accepts && state != STOPPED {
        let can = |bit: u32, yes: &'static str, no: &'static str| if takes & bit != 0 { yes } else { no };
        let shutdown = if takes & 0x100 != 0 { "ACCEPTS_PRESHUTDOWN" } else { can(4, "ACCEPTS_SHUTDOWN", "IGNORES_SHUTDOWN") };
        text += &format!("                                ({}, {}, {shutdown})\r\n", can(1, "STOPPABLE", "NOT_STOPPABLE"), can(2, "PAUSABLE", "NOT_PAUSABLE"));
    }
    text += &format!("        WIN32_EXIT_CODE    : {error}  (0x{error:x})\r\n        SERVICE_EXIT_CODE  : {special}  (0x{special:x})\r\n        CHECKPOINT         : 0x{check:x}\r\n        WAIT_HINT          : 0x{hint:x}\r\n");
    text
}
fn show_process(status: &Status) -> String {
    format!("        PID                : {}\r\n        FLAGS              : {}\r\n", status[7], if status[8] & 1 != 0 { "RUNS_IN_SYSTEM_PROCESS" } else { "" })
}
fn status(service: &Handle) -> Result<Status, Failed> {
    let (mut status, mut needed) = ([0; 9], 0);
    check(unsafe { QueryServiceStatusEx(service.0, 0, &mut status, 36, &mut needed) }, "QueryServiceStatusEx")?;
    Ok(status)
}
struct Listed {
    name: String,
    display: String,
    status: Status,
}
/// Je Eintrag zwei Zeiger, dann der Zustand, auf Wunsch mit Prozess
unsafe fn read_list(buffer: &[nt::Word], count: u32, with_process: bool) -> Vec<Listed> {
    let (start, length) = (size_of::<[*const u16; 2]>(), if with_process { 36 } else { 28 });
    let size = (start + length).next_multiple_of(size_of::<usize>());
    (0..count as usize).map(|i| {
        let entry = buffer.as_ptr().cast::<u8>().add(i * size);
        let [name, display] = entry.cast::<[*const u16; 2]>().read();
        let mut status = [0; 9];
        core::ptr::copy_nonoverlapping(entry.add(start), status.as_mut_ptr().cast(), length);
        Listed { name: sys::from_wide(name), display: sys::from_wide(display), status }
    }).collect()
}
fn list(kind: u32, state: u32, group: Option<&str>) -> Result<Vec<Listed>, Failed> {
    const MORE: u32 = 234;
    let manager = manager(4)?;
    let group = group.map(sys::wide);
    let (mut all, mut resume, mut buffer) = (Vec::new(), 0, vec![0 as nt::Word; 65_536 / size_of::<nt::Word>()]);
    loop {
        let (mut needed, mut count) = (0, 0);
        let answer = unsafe { EnumServicesStatusExW(manager.0, 0, kind, state, buffer.as_mut_ptr(), 65_536, &mut needed, &mut count, &mut resume,
            group.as_ref().map_or(null(), |group| group.as_ptr())) };
        let result = check(answer, "EnumServicesStatus");
        if result.is_err_and(|failed| failed.1 != MORE) {
            return Err(result.unwrap_err());
        }
        all.extend(unsafe { read_list(&buffer, count, true) });
        if answer != 0 || count == 0 {
            return Ok(all);
        }
    }
}

/// `name= wert`, auch zusammengeschrieben. `None`: So geht es nicht.
fn options<'a>(words: &'a [Word], known: &[&str]) -> Option<Vec<(String, &'a str)>> {
    let (mut found, mut at) = (Vec::new(), 0);
    while at < words.len() {
        let (name, value) = words[at].text.split_once('=')?;
        let name = name.to_lowercase();
        known.contains(&&name[..]).then_some(())?;
        let value = if value.is_empty() {
            at += 1;
            &words.get(at)?.text[..]
        } else {
            value
        };
        found.push((name, value));
        at += 1;
    }
    Some(found)
}
struct Given {
    kind: u32,
    start: u32,
    error: u32,
    delayed: Option<u32>,
    texts: [Option<Vec<u16>>; 5],
}
impl Given {
    /// Pfad, Gruppe, Abhängigkeiten, Konto, Anzeigename
    fn places(&self) -> [*const u16; 5] {
        self.texts.each_ref().map(|text| text.as_ref().map_or(null(), |text| text.as_ptr()))
    }
}
fn given(words: &[Word]) -> Option<Given> {
    let mut given = Given { kind: KEEP, start: KEEP, error: KEEP, delayed: None, texts: Default::default() };
    for (name, value) in options(words, &["type", "start", "error", "binpath", "group", "tag", "depend", "obj", "displayname", "password"])? {
        let lower = value.to_lowercase();
        let one_of = |list: &[(&str, u32)]| list.iter().find(|(name, _)| *name == lower).map(|(_, value)| *value);
        match &name[..] {
            "type" => {
                let kind = one_of(&[("own", 0x10), ("share", 0x20), ("interact", 0x100), ("kernel", 1), ("filesys", 2), ("rec", 8)])?;
                // „interact" gibt es nur zusammen mit einem anderen.
                given.kind = if given.kind == KEEP { kind } else { given.kind | kind };
            }
            "start" => {
                given.start = one_of(&[("boot", 0), ("system", 1), ("auto", 2), ("demand", 3), ("disabled", 4), ("delayed-auto", 2)])?;
                given.delayed = (given.start == 2).then_some((lower == "delayed-auto").into());
            }
            "error" => given.error = one_of(&[("ignore", 0), ("normal", 1), ("severe", 2), ("critical", 3)])?,
            // Reihenfolgen haben hier nur Treiber, und Konten mit Kennwort lehnt die Verwaltung ab.
            "tag" | "password" => {}
            "depend" => given.texts[2] = Some(value.split('/').filter(|part| !part.is_empty()).flat_map(sys::wide).chain([0]).collect()),
            "binpath" => given.texts[0] = Some(sys::wide(value)),
            "group" => given.texts[1] = Some(sys::wide(value)),
            "obj" => given.texts[3] = Some(sys::wide(value)),
            _ => given.texts[4] = Some(sys::wide(value)),
        }
    }
    Some(given)
}
fn set_delayed(service: &Handle, given: &Given) -> Result<(), Failed> {
    let Some(delayed) = given.delayed else { return Ok(()) };
    check(unsafe { ChangeServiceConfig2W(service.0, 3, &nt::Word::from(delayed)) }, "ChangeServiceConfig2")
}
fn create(name: &str, words: &[Word]) -> Option<Result<i32, Failed>> {
    let given = given(words)?;
    given.texts[0].as_ref()?;
    let usual = |value: u32, usual: u32| if value == KEEP { usual } else { value };
    let [path, group, needs, account, display] = given.places();
    Some((|| {
        let manager = manager(3)?;
        let service = handle(unsafe { CreateServiceW(manager.0, sys::wide(name).as_ptr(), display, 0xf01ff, usual(given.kind, 0x10), usual(given.start, 3),
            usual(given.error, 1), path, group, null_mut(), needs, account, null()) }, "CreateService")?;
        if given.delayed == Some(1) {
            set_delayed(&service, &given)?;
        }
        Ok(done("CreateService"))
    })())
}
fn change(name: &str, words: &[Word]) -> Option<Result<i32, Failed>> {
    let given = given(words).filter(|_| !words.is_empty())?;
    let [path, group, needs, account, display] = given.places();
    Some((|| {
        let service = open(name, 2)?;
        check(unsafe { ChangeServiceConfigW(service.0, given.kind, given.start, given.error, path, group, null_mut(), needs, account, null(), display) }, "ChangeServiceConfig")?;
        set_delayed(&service, &given)?;
        Ok(done("ChangeServiceConfig"))
    })())
}
/// `restart/60000/run/1000`: was zu tun ist und nach wie vielen Millisekunden
fn failure(name: &str, words: &[Word]) -> Option<Result<i32, Failed>> {
    let (mut reset, mut message, mut command, mut steps) = (0, None, None, None);
    for (key, value) in options(words, &["reset", "reboot", "command", "actions"]).filter(|_| !words.is_empty())? {
        match &key[..] {
            "reset" => reset = if value.eq_ignore_ascii_case("infinite") { KEEP } else { value.parse().ok()? },
            "reboot" => message = Some(sys::wide(value)),
            "command" => command = Some(sys::wide(value)),
            _ => {
                let parts: Vec<&str> = value.split('/').collect();
                let step = |pair: &[&str]| {
                    let what = ["", "restart", "reboot", "run"].iter().position(|name| name.eq_ignore_ascii_case(pair[0]))?;
                    Some([what as u32, pair.get(1).filter(|time| !time.is_empty()).map_or(Some(0), |time| time.parse().ok())?])
                };
                let all: Vec<[u32; 2]> = if value.is_empty() { Vec::new() } else { parts.chunks(2).map(step).collect::<Option<_>>()? };
                steps = Some(all);
            }
        }
    }
    let place = |text: &Option<Vec<u16>>| text.as_ref().map_or(0, |text| text.as_ptr() as nt::Word);
    // SERVICE_FAILURE_ACTIONS
    let info = [reset.into(), place(&message), place(&command), steps.as_ref().map_or(0, |steps| steps.len() as nt::Word),
        steps.as_ref().map_or(0, |steps| steps.as_ptr() as nt::Word)];
    Some(open(name, 0x12).and_then(|service| check(unsafe { ChangeServiceConfig2W(service.0, 2, info.as_ptr()) }, "ChangeServiceConfig2")).map(|()| done("ChangeServiceConfig2")))
}

const ROOM: usize = 8192;
/// Die Felder einer Antwort. Texte darin stehen weiter hinten in der Antwort selbst, deshalb bleibt sie dabei.
struct Fields {
    words: Vec<u64>,
    _answer: Vec<nt::Word>,
}
impl core::ops::Deref for Fields {
    type Target = [u64];
    fn deref(&self) -> &[u64] {
        &self.words
    }
}
fn config(service: &Handle) -> Result<Fields, Failed> {
    let (mut buffer, mut needed) = (vec![0 as nt::Word; ROOM / size_of::<nt::Word>()], 0);
    check(unsafe { QueryServiceConfigW(service.0, buffer.as_mut_ptr(), ROOM as u32, &mut needed) }, "QueryServiceConfig")?;
    if size_of::<nt::Word>() == 4 {
        // Die ersten beiden Zahlen teilen sich sonst ein Feld.
        let first = u64::from(buffer[0]) | u64::from(buffer[1]) << 32;
        return Ok(Fields { words: [first].into_iter().chain(buffer[2..].iter().map(|&word| word.into())).collect(), _answer: buffer });
    }
    Ok(Fields { words: buffer.iter().map(|&word| word.into()).collect(), _answer: buffer })
}
fn extra(service: &Handle, level: u32) -> Result<Fields, Failed> {
    let (mut buffer, mut needed) = (vec![0 as nt::Word; ROOM / size_of::<nt::Word>()], 0);
    check(unsafe { QueryServiceConfig2W(service.0, level, buffer.as_mut_ptr(), ROOM as u32, &mut needed) }, "QueryServiceConfig2")?;
    Ok(Fields { words: buffer.iter().map(|&word| word.into()).collect(), _answer: buffer })
}
fn text(place: u64) -> String {
    if place == 0 { String::new() } else { unsafe { sys::from_wide(place as *const u16) } }
}
fn show_config(name: &str) -> Result<i32, Failed> {
    const STARTS: [&str; 5] = ["BOOT_START", "SYSTEM_START", "AUTO_START", "DEMAND_START", "DISABLED"];
    const ERRORS: [&str; 4] = ["IGNORE", "NORMAL", "SEVERE", "CRITICAL"];
    let service = open(name, 1)?;
    let config = config(&service)?;
    let (own, start, error) = (config[0] as u32, (config[0] >> 32) as u32, config[1] as u32);
    let delayed = start == 2 && extra(&service, 3).is_ok_and(|extra| extra[0] as u32 != 0);
    let mut needs = Vec::new();
    let mut at = config[5];
    while !text(at).is_empty() {
        needs.push(text(at));
        at += 2 * text(at).encode_utf16().count() as u64 + 2;
    }
    let row = |name: &str, value: String| format!("        {name:<19}: {value}\r\n");
    say(&["[SC] QueryServiceConfig ERFOLG\r\n\r\n".into(), format!("SERVICE_NAME: {name}\r\n"), row("TYPE", kind(own, " ")),
        row("START_TYPE", format!("{start}   {}{}", STARTS.get(start as usize).unwrap_or(&""), if delayed { "  (DELAYED)" } else { "" })),
        row("ERROR_CONTROL", format!("{error}   {}", ERRORS.get(error as usize).unwrap_or(&""))), row("BINARY_PATH_NAME", text(config[2])),
        row("LOAD_ORDER_GROUP", text(config[3])), row("TAG", format!("{}", config[4] as u32)), row("DISPLAY_NAME", text(config[7])),
        row("DEPENDENCIES", needs.join("\r\n                           : ")), row("SERVICE_START_NAME", text(config[6]))].concat());
    Ok(0)
}
fn show_failure(name: &str) -> Result<i32, Failed> {
    const ACTIONS: [&str; 4] = ["NONE", "RESTART", "REBOOT", "RUN PROCESS"];
    let found = extra(&open(name, 1)?, 2)?;
    let reset = found[0] as u32;
    let reset = if reset == KEEP { "INFINITE".into() } else { format!("{reset}") };
    let mut lines = format!("[SC] QueryServiceConfig2 ERFOLG\r\n\r\nSERVICE_NAME: {name}\r\n        RESET_PERIOD (in Sekunden)   : {reset}\r\n        REBOOT_MESSAGE               : {}\r\n        COMMAND_LINE                 : {}\r\n",
        text(found[1]), text(found[2]));
    let steps = if found[4] == 0 { &[][..] } else { unsafe { core::slice::from_raw_parts(found[4] as *const [u32; 2], found[3] as u32 as usize) } };
    // „Nichts tun" zeigt auch Windows nicht an.
    for (i, [what, time]) in steps.iter().filter(|step| step[0] != 0).enumerate() {
        let front = if i == 0 { "        FAILURE_ACTIONS              : " } else { "                                       " };
        lines += &format!("{front}{} -- Verzögerung = {time} Millisek.\r\n", ACTIONS.get(*what as usize).unwrap_or(&""));
    }
    say(&format!("{lines}{}", if steps.is_empty() { "" } else { "\r\n" }));
    Ok(0)
}
/// Zustand direkt nach einem Auftrag
fn order(name: &str, access: u32, code: u32) -> Result<i32, Failed> {
    let service = open(name, access)?;
    let mut status = [0; 9];
    check(unsafe { ControlService(service.0, code, &mut status) }, "ControlService")?;
    say(&format!("\r\nSERVICE_NAME: {name} \r\n{}", show_status(&status, true)));
    Ok(0)
}
fn query(words: &[Word], process: bool) -> Option<Result<i32, Failed>> {
    let more = |status: &Status| if process { show_process(status) } else { String::new() };
    if let Some(name) = words.first().filter(|word| !word.text.contains('=')) {
        // Ein Name lässt nichts weiter zu.
        (words.len() == 1).then_some(())?;
        return Some(open(&name.text, 4).map_err(|(_, error)| ("EnumQueryServicesStatus:OpenService", error)).and_then(|service| status(&service)).map(|status| {
            say(&format!("\r\nSERVICE_NAME: {} \r\n{}{}", name.text, show_status(&status, true), more(&status)));
            0
        }));
    }
    let (mut kind, mut state, mut group) = (0x30, 1, None);
    for (name, value) in options(words, &["type", "state", "bufsize", "ri", "group"])? {
        match (&name[..], &value.to_lowercase()[..]) {
            ("type", "driver") => kind = 0xb,
            ("type", "service") => kind = 0x30,
            ("type", "all") => kind = 0x3ff,
            ("type", "own") => kind = 0x10,
            ("type", "share") => kind = 0x20,
            ("state", "active") => state = 1,
            ("state", "inactive") => state = 2,
            ("state", "all") => state = 3,
            ("type" | "state", _) => return None,
            ("group", _) => group = Some(value),
            _ => _ = value.parse::<u32>().ok()?,
        }
    }
    Some(list(kind, state, group).map(|all| {
        for entry in all {
            say(&format!("\r\nSERVICE_NAME: {}\r\nDISPLAY_NAME: {}\r\n{}{}", entry.name, entry.display, show_status(&entry.status, true), more(&entry.status)));
        }
        0
    }))
}
/// `None`: falsch aufgerufen
fn run(words: &[Word]) -> Option<Result<i32, Failed>> {
    let (order_name, rest) = words.split_first()?;
    let order_name = order_name.text.to_lowercase();
    if let "query" | "queryex" = &order_name[..] {
        return query(rest, order_name == "queryex");
    }
    let (name, rest) = rest.split_first()?;
    let name = &name.text[..];
    let alone = |work: &dyn Fn() -> Result<i32, Failed>| rest.is_empty().then(work);
    let set = |level: u32, info: u64| -> Result<i32, Failed> {
        let info = info as nt::Word;
        check(unsafe { ChangeServiceConfig2W(open(name, 2)?.0, level, &info) }, "ChangeServiceConfig2").map(|()| done("ChangeServiceConfig2"))
    };
    match &order_name[..] {
        "create" => create(name, rest),
        "config" => change(name, rest),
        "failure" => failure(name, rest),
        "description" => {
            let about = sys::wide(rest.first().map_or("", |word| &word.text));
            Some(set(1, about.as_ptr() as u64))
        }
        "failureflag" => Some(set(4, match rest { [] => 0, [flag] => (flag.text.parse::<u32>().ok()? != 0).into(), _ => return None })),
        "delete" => alone(&|| check(unsafe { DeleteService(open(name, 0x10000)?.0) }, "DeleteService").map(|()| done("DeleteService"))),
        "start" => Some((|| {
            let service = open(name, 0x14)?;
            let words: Vec<Vec<u16>> = rest.iter().map(|word| sys::wide(&word.text)).collect();
            let places: Vec<*const u16> = words.iter().map(|word| word.as_ptr()).collect();
            check(unsafe { StartServiceW(service.0, places.len() as u32, places.as_ptr()) }, "StartService")?;
            let status = status(&service)?;
            say(&format!("\r\nSERVICE_NAME: {name} \r\n{}{}", show_status(&status, true), show_process(&status)));
            Ok(0)
        })()),
        // Der Grund dahinter interessiert hier niemanden.
        "stop" => Some(order(name, 0x20, 1)),
        "pause" => alone(&|| order(name, 0x40, 2)),
        "continue" => alone(&|| order(name, 0x40, 3)),
        "interrogate" => alone(&|| order(name, 0x80, 4)),
        "control" => {
            let [code] = rest else { return None };
            let code = match &code.text.to_lowercase()[..] {
                "paramchange" => 6,
                "netbindadd" => 7,
                "netbindremove" => 8,
                "netbindenable" => 9,
                "netbinddisable" => 10,
                number => number.parse().ok()?,
            };
            Some(order(name, if code >= 128 { 0x100 } else { 0x40 }, code))
        }
        "qc" => alone(&|| show_config(name)),
        "qfailure" => alone(&|| show_failure(name)),
        "qdescription" => alone(&|| {
            let about = extra(&open(name, 1)?, 1)?;
            say(&format!("[SC] QueryServiceConfig2 ERFOLG\r\n\r\nSERVICE_NAME: {name}\r\nBESCHREIBUNG:  {}\r\n", text(about[0])));
            Ok(0)
        }),
        "getdisplayname" | "getkeyname" => alone(&|| {
            let (mut buffer, mut size, manager) = ([0u16; 512], 512, manager(1)?);
            let place = sys::wide(name);
            let call = if order_name == "getkeyname" { "GetServiceKeyName" } else { "GetServiceDisplayName" };
            check(unsafe { match call {
                "GetServiceKeyName" => GetServiceKeyNameW(manager.0, place.as_ptr(), buffer.as_mut_ptr(), &mut size),
                _ => GetServiceDisplayNameW(manager.0, place.as_ptr(), buffer.as_mut_ptr(), &mut size),
            } }, call)?;
            done(call);
            say(&format!("Name = {}\r\n", unsafe { sys::from_wide(buffer.as_ptr()) }));
            Ok(0)
        }),
        "enumdepend" => alone(&|| {
            let (service, mut buffer, mut needed, mut count) = (open(name, 8)?, vec![0 as nt::Word; ROOM], 0, 0);
            check(unsafe { EnumDependentServicesW(service.0, 3, buffer.as_mut_ptr(), size_of_val(&buffer[..]) as u32, &mut needed, &mut count) }, "EnumDependentServices")?;
            say(&format!("[SC] EnumDependentServices: entriesread = {count}\r\n"));
            for entry in unsafe { read_list(&buffer, count, false) } {
                say(&format!("\r\nSERVICE_NAME: {}\r\nDISPLAY_NAME: {}\r\n{}", entry.name, entry.display, show_status(&entry.status, false)));
            }
            Ok(0)
        }),
        _ => None,
    }
}
pub fn sc(words: &[Word]) -> Work {
    // Andere PCs verwaltet es nicht. Den eigenen darf man wie bei Windows nennen.
    let words = match words.first() {
        Some(first) if first.text.starts_with(r"\\") => {
            if !matches!(&first.text[2..], "." | "localhost") {
                return Some(failed(("OpenSCManager", 1722)));
            }
            &words[1..]
        }
        _ => words,
    };
    Some(run(words)?.unwrap_or_else(failed))
}

/// Bei `net` darf es auch der Anzeigename sein. Liefert den richtigen Namen und den zum Anzeigen.
fn resolve(name: &str) -> Option<(String, String)> {
    let all = list(0x30, 3, None).ok()?;
    let lower = name.to_lowercase();
    let found = all.iter().find(|entry| entry.name.to_lowercase() == lower).or(all.iter().find(|entry| entry.display.to_lowercase() == lower))?;
    Some((found.name.clone(), found.display.clone()))
}
/// Wartet, solange der Zustand einer von diesen ist, höchstens eine halbe Minute.
fn settle(service: &Handle, pending: &[u32]) -> Result<Status, Failed> {
    for _ in 0..600 {
        let now = status(service)?;
        if !pending.contains(&now[1]) {
            return Ok(now);
        }
        unsafe { Sleep(50) };
    }
    status(service)
}
fn net_failed(error: u32) -> Work {
    let text = match error {
        1056 => "Der Dienst läuft schon.".into(),
        1062 => "Der Dienst läuft nicht.".into(),
        error => format!("Systemfehler {error}: {}", sys::message(error)),
    };
    fail(&text, 2)
}
pub fn net(words: &[Word]) -> Work {
    let (order, rest) = words.split_first()?;
    let order = order.text.to_lowercase();
    match &order[..] {
        "start" | "stop" => {}
        "use" => return crate::shares::use_share(rest),
        "view" => return crate::shares::view(rest),
        _ => return fail("net kennt hier nur start, stop, use und view.", 1),
    }
    let Some(name) = rest.iter().find(|word| word.switch().is_none()) else {
        if order == "stop" {
            return None;
        }
        return match list(0x30, 1, None) {
            Ok(all) if all.is_empty() => {
                say("Gerade läuft kein Dienst.\r\n");
                Some(0)
            }
            Ok(all) => {
                say("Diese Dienste laufen:\r\n\r\n");
                all.iter().for_each(|entry| _ = say(&format!("   {}\r\n", entry.display)));
                say("\r\n");
                Some(0)
            }
            Err((_, error)) => net_failed(error),
        };
    };
    let Some((name, display)) = resolve(&name.text) else { return fail("Diesen Dienst gibt es nicht.", 2) };
    let result = if order == "start" {
        open(&name, 0x14).and_then(|service| {
            check(unsafe { StartServiceW(service.0, 0, null()) }, "")?;
            say(&format!("{display} wird gestartet.\r\n"));
            settle(&service, &[2])
        }).map(|status| (status[1] == RUNNING, status))
    } else {
        // Was daran hängt, muss zuerst zu sein, sonst lehnt die Verwaltung ab.
        open(&name, 0x24).and_then(|service| {
            check(unsafe { ControlService(service.0, 1, &mut [0; 9]) }, "")?;
            say(&format!("{display} wird beendet.\r\n"));
            // Bis er den Auftrag liest, läuft er noch.
            settle(&service, &[3, RUNNING, 7])
        }).map(|status| (status[1] == STOPPED, status))
    };
    match result {
        Ok((true, _)) => {
            say(&format!("{display} wurde {}.\r\n\r\n", if order == "start" { "gestartet" } else { "beendet" }));
            Some(0)
        }
        Ok((false, status)) if status[3] != 0 => net_failed(status[3]),
        Ok(_) => fail(&format!("{display} ließ sich nicht {}.", if order == "start" { "starten" } else { "beenden" }), 2),
        Err((_, error)) => net_failed(error),
    }
}
