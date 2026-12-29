// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was mit dem System arbeitet: hostname, whoami, timeout, tasklist, taskkill, shutdown
use crate::{sys, tool::{complain, fail, grouped, matches, say, Word, Work}};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// PROCESS_MEMORY_COUNTERS
#[repr(C)]
#[derive(Default)]
struct Counters {
    size: u32,
    faults: u32,
    peak: usize,
    working: usize,
    rest: [usize; 6],
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetComputerNameW(buffer: *mut u16, size: *mut u32) -> i32;
    fn GetComputerNameExW(kind: u32, buffer: *mut u16, size: *mut u32) -> i32;
    fn Sleep(milliseconds: u32);
    fn CreateToolhelp32Snapshot(flags: u32, id: u32) -> u64;
    fn Process32FirstW(snapshot: u64, entry: *mut Process) -> i32;
    fn Process32NextW(snapshot: u64, entry: *mut Process) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn ProcessIdToSessionId(id: u32, session: *mut u32) -> i32;
    fn K32GetProcessMemoryInfo(process: u64, target: *mut Counters, size: u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn ExitWindowsEx(flags: u32, reason: u32) -> i32;
}

/// PROCESSENTRY32W
#[repr(C)]
#[derive(Clone, Copy)]
struct Process {
    size: u32,
    usage: u32,
    id: u32,
    heap: nt::Word,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}
const _: () = assert!(size_of::<Process>() == if size_of::<usize>() == 8 { 568 } else { 556 });

fn name_from(work: impl Fn(*mut u16, *mut u32) -> i32) -> String {
    let (mut buffer, mut size) = ([0u16; 300], 300);
    if work(buffer.as_mut_ptr(), &mut size) == 0 {
        return String::new();
    }
    String::from_utf16_lossy(buffer.split(|&unit| unit == 0).next().unwrap_or(&[]))
}
fn computer() -> String {
    name_from(|buffer, size| unsafe { GetComputerNameW(buffer, size) })
}
/// Wie bei Windows der ganze Name, nicht der kurze für alte Programme
const DNS_HOSTNAME: u32 = 1;
pub fn hostname(words: &[Word]) -> Work {
    if !words.is_empty() {
        return fail("Den Namen änderst du in den Einstellungen.", 1);
    }
    say(&format!("{}\r\n", name_from(|buffer, size| unsafe { GetComputerNameExW(DNS_HOSTNAME, buffer, size) })));
    Some(0)
}
pub fn whoami(words: &[Word]) -> Work {
    if !words.is_empty() {
        return fail("Das zeigt whoami noch nicht.", 1);
    }
    say(&format!("{}\\{}\r\n", computer(), name_from(|buffer, size| unsafe { GetUserNameW(buffer, size) })).to_lowercase());
    Some(0)
}

pub fn timeout(words: &[Word]) -> Work {
    let (mut seconds, mut strict) = (None, false);
    for word in words {
        match word.switch().as_deref() {
            Some("t") => {}
            Some("nobreak") => strict = true,
            Some(_) => return None,
            None => seconds = word.text.parse::<i32>().ok().filter(|seconds| (-1..=99_999).contains(seconds)),
        }
    }
    let seconds = seconds?;
    if !sys::is_console(sys::standard(0)) {
        return fail("timeout geht nur an der Konsole, nicht mit umgeleiteter Eingabe.", 1);
    }
    if seconds < 0 {
        say("Weiter mit der Eingabetaste ... ");
        sys::read_line();
        return Some(0);
    }
    say("\r\n");
    let end = sys::ticks() + seconds as u64 * 1000;
    // Einzelne Tasten kann die Konsole noch nicht melden, abbrechen geht mit Strg+C.
    loop {
        let left = end.saturating_sub(sys::ticks());
        say(&format!("\rNoch {:>5} Sekunden{}", left.div_ceil(1000), if strict { "" } else { ", Strg+C bricht ab" }));
        if left == 0 {
            break;
        }
        unsafe { Sleep((left % 1000).max(20) as u32) };
    }
    say("\r\n");
    Some(0)
}

struct Task {
    name: String,
    id: u32,
    parent: u32,
    session: u32,
    memory: u64,
}
fn tasks() -> Vec<Task> {
    let mut all = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(2, 0);
        if snapshot == sys::NONE {
            return all;
        }
        let mut entry: Process = core::mem::zeroed();
        entry.size = size_of::<Process>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let (mut session, mut memory) = (0, Counters::default());
            memory.size = size_of::<Counters>() as u32;
            ProcessIdToSessionId(entry.id, &mut session);
            let process = OpenProcess(0x1000, 0, entry.id);
            if process != 0 {
                K32GetProcessMemoryInfo(process, &mut memory, memory.size);
                CloseHandle(process);
            }
            let name = match entry.id {
                0 => "System Idle Process".into(),
                _ => String::from_utf16_lossy(entry.name.split(|&unit| unit == 0).next().unwrap_or(&[])),
            };
            all.push(Task { name, id: entry.id, parent: entry.parent, session, memory: memory.working as u64 });
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    all
}
/// Filter wie `imagename eq *.exe`. `None`: So einen gibt es nicht.
fn passes(task: &Task, filter: &str) -> Option<bool> {
    let mut parts = filter.split_whitespace();
    let (what, how) = (parts.next()?.to_lowercase(), parts.next()?.to_lowercase());
    let value = parts.collect::<Vec<_>>().join(" ");
    let number = match &what[..] {
        "imagename" => {
            let same = matches(&task.name, &value);
            return match &how[..] {
                "eq" => Some(same),
                "ne" => Some(!same),
                _ => None,
            };
        }
        "pid" => u64::from(task.id),
        "session" => task.session.into(),
        "memusage" => task.memory / 1024,
        // Hängt ein Programm, weiß das nur der Systemmonitor.
        "status" => return Some(value.eq_ignore_ascii_case("running") == (how == "eq")),
        _ => return None,
    };
    let order = number.cmp(&value.parse().ok()?);
    Some(match &how[..] {
        "eq" => order.is_eq(),
        "ne" => order.is_ne(),
        "gt" => order.is_gt(),
        "lt" => order.is_lt(),
        "ge" => order.is_ge(),
        "le" => order.is_le(),
        _ => return None,
    })
}
pub fn tasklist(words: &[Word]) -> Work {
    let (mut format, mut head, mut filters) = (String::from("table"), true, Vec::new());
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.switch().as_deref() {
            Some("fo") => format = words.next()?.text.to_lowercase(),
            Some("nh") => head = false,
            Some("fi") => filters.push(&words.next()?.text),
            Some("v") => {}
            _ => return None,
        }
    }
    let mut all = tasks();
    for filter in filters {
        if passes(&Task { name: String::new(), id: 0, parent: 0, session: 0, memory: 0 }, filter).is_none() {
            return fail(&format!("Diesen Filter gibt es nicht: {filter}"), 1);
        }
        all.retain(|task| passes(task, filter) == Some(true));
    }
    if all.is_empty() {
        say("INFORMATION: Dazu läuft kein Programm.\r\n");
        return Some(0);
    }
    const NAMES: [&str; 5] = ["Abbildname", "PID", "Sitzungsname", "Sitz.-Nr.", "Speichernutzung"];
    let rows = all.iter().map(|task| [task.name.clone(), task.id.to_string(), String::from(if task.session == 0 { "Services" } else { "Console" }),
        task.session.to_string(), format!("{} K", grouped(task.memory / 1024))]);
    let quoted = |row: [&str; 5]| format!("\"{}\"\r\n", row.join("\",\""));
    match &format[..] {
        "table" => {
            let line = |row: [&str; 5]| format!("{:<25.25} {:>8} {:<16} {:>11} {:>15}\r\n", row[0], row[1], row[2], row[3], row[4]);
            say("\r\n");
            if head {
                say(&format!("Abbildname                     PID Sitzungsname       Sitz.-Nr. Speichernutzung\r\n{} {} {} {} {}\r\n",
                    "=".repeat(25), "=".repeat(8), "=".repeat(16), "=".repeat(11), "=".repeat(15)));
            }
            rows.for_each(|row| _ = say(&line(row.each_ref().map(|text| &text[..]))));
        }
        "csv" => {
            if head {
                say(&quoted(NAMES));
            }
            rows.for_each(|row| _ = say(&quoted(row.each_ref().map(|text| &text[..]))));
        }
        "list" => rows.for_each(|row| {
            say("\r\n");
            NAMES.iter().zip(row).for_each(|(name, value)| _ = say(&format!("{:<17}{value}\r\n", format!("{name}:"))));
        }),
        _ => return None,
    }
    Some(0)
}

/// Beendet Programme. Ob das erlaubt ist, entscheidet der Kernel.
pub fn taskkill(words: &[Word]) -> Work {
    let (mut below, mut filters, mut wanted) = (false, Vec::new(), Vec::new());
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.switch().as_deref() {
            Some("f") => {}
            Some("t") => below = true,
            Some("fi") => filters.push(&words.next()?.text),
            Some("im" | "pid") => wanted.push(words.next()?),
            _ => return None,
        }
    }
    if wanted.is_empty() && filters.is_empty() {
        return None;
    }
    let all = tasks();
    let mut targets: Vec<&Task> = Vec::new();
    let mut result = 0;
    for word in &wanted {
        let fits = |task: &&Task| word.text.parse() == Ok(task.id) || word.text.parse::<u32>().is_err() && matches(&task.name, &word.text);
        let found: Vec<&Task> = all.iter().filter(fits).collect();
        if found.is_empty() {
            complain(&format!("\"{}\" läuft nicht.", word.text));
            result = 128;
        }
        targets.extend(found);
    }
    if wanted.is_empty() {
        targets.extend(&all);
    }
    for filter in filters {
        targets.retain(|task| passes(task, filter) == Some(true));
    }
    if below {
        let mut at = 0;
        while let Some(parent) = targets.get(at).map(|task| task.id) {
            let more: Vec<&Task> = all.iter().filter(|task| task.parent == parent && !targets.iter().any(|other| other.id == task.id)).collect();
            targets.extend(more);
            at += 1;
        }
        targets.reverse();
    }
    let own = unsafe { GetCurrentProcessId() };
    for task in targets.into_iter().filter(|task| task.id != own) {
        let done = unsafe {
            let process = OpenProcess(1, 0, task.id);
            let done = process != 0 && TerminateProcess(process, 1) != 0;
            let error = sys::last_error();
            CloseHandle(process);
            if done { Ok(()) } else { Err(error) }
        };
        match done {
            Ok(()) => _ = say(&format!("{} ({}) wurde beendet.\r\n", task.name, task.id)),
            Err(error) => {
                complain(&format!("{} ({}) lässt sich nicht beenden: {}", task.name, task.id, sys::message(error)));
                result = 1;
            }
        }
    }
    Some(result)
}

pub fn shutdown(words: &[Word]) -> Work {
    const WAITING: &str = "/warten";
    let (mut flags, mut seconds, mut waiting, mut stop) = (None, 30, false, false);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        // Hier nimmt Windows auch `-s`.
        let switch = word.text.strip_prefix(['/', '-'])?.to_lowercase();
        match &switch[..] {
            "s" | "p" | "sg" => flags = Some(8),
            "r" | "g" => flags = Some(2),
            "l" => flags = Some(0),
            "a" => stop = true,
            "t" => seconds = words.next()?.text.parse::<u32>().ok().filter(|&seconds| seconds <= 315_360_000)?,
            "f" | "hybrid" => {}
            "c" | "d" => _ = words.next()?,
            "warten" => waiting = true,
            _ => return None,
        }
        if switch == "p" {
            seconds = 0;
        }
    }
    let own = unsafe { GetCurrentProcessId() };
    let others: Vec<u32> = tasks().iter().filter(|task| task.id != own && task.name.eq_ignore_ascii_case("shutdown.exe")).map(|task| task.id).collect();
    if stop {
        if others.is_empty() {
            return fail("Es ist nichts geplant.", 1116);
        }
        for id in others {
            unsafe {
                let process = OpenProcess(1, 0, id);
                TerminateProcess(process, 1);
                CloseHandle(process);
            }
        }
        return Some(0);
    }
    let flags = flags?;
    if waiting || seconds == 0 || flags == 0 {
        if flags != 0 {
            (0..seconds).for_each(|_| unsafe { Sleep(1000) });
        }
        return if unsafe { ExitWindowsEx(flags, 0) } != 0 { Some(0) } else { fail(&sys::message(sys::last_error()), 1) };
    }
    if !others.is_empty() {
        return fail("Das ist schon geplant. Mit /a brichst du es ab.", 1190);
    }
    // Gewartet wird nebenher, die Eingabezeile ist sofort wieder frei.
    let own = sys::own_path();
    let line = format!("\"{own}\" {WAITING} {} /t {seconds}", if flags == 2 { "/r" } else { "/s" });
    match sys::start(Some(&own), &line, None, 0x800_0000, None) {
        Ok(process) => {
            sys::close(process);
            say(&format!("Der PC {} in {seconds} Sekunden. shutdown /a bricht ab.\r\n", if flags == 2 { "startet neu" } else { "geht aus" }));
            Some(0)
        }
        Err(error) => fail(&sys::message(error), 1),
    }
}
