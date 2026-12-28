// SPDX-License-Identifier: GPL-2.0-or-later
//! Messwerte: Was läuft, wie viel es braucht und wie es in der letzten Zeit war. Alles kommt aus Abfragen, die auch andere
//! Programme stellen können, hier steht nichts Erfundenes.
use crate::past::{self, History};
use alloc::{collections::{BTreeMap, VecDeque}, format, string::{String, ToString}, vec, vec::Vec};
use client::{kernel32::*, ntdll::*};
use gui::wide;
use nt::{system::*, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn QueryFullProcessImageNameW(process: u64, flags: u32, buffer: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ExtractIconExW(file: *const u16, index: i32, large: *mut nt::Word, small: *mut nt::Word, count: u32) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn DestroyIcon(icon: u64) -> i32;
}
#[bridge::import]
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, unused: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, unused: u32, size: u32, data: *mut u8) -> i32;
    fn VerQueryValueW(data: *const u8, name: *const u16, value: *mut *const u16, length: *mut u32) -> i32;
}
const QUERY: u32 = 0x1000;
/// Rechte zum Beenden, Anhalten und Ändern der Priorität. Fehlt eins davon, gehört der Prozess jemand anderem.
pub const CONTROL: u32 = 0xa01 | QUERY;

/// So viele Werte stehen in einem Verlauf.
pub const POINTS: usize = 61;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    App,
    Background,
    System,
}
/// Was sich an einem Prozess nicht ändert
#[derive(Clone)]
struct Fixed {
    path: String,
    command: String,
    user: String,
    ours: bool,
}
/// Was zu einer Programmdatei gehört
struct File {
    name: String,
    icon: u64,
}
pub struct Thread {
    pub id: u32,
    pub time: u64,
    pub priority: i32,
    pub state: &'static str,
}
pub struct Process {
    pub id: u32,
    pub parent: u32,
    pub name: String,
    pub path: String,
    pub command: String,
    pub user: String,
    /// Konto, an dessen Schreibtisch er läuft, 0 = System
    pub seat: u32,
    pub group: u64,
    pub started: u64,
    /// Verbrauchte CPU-Zeit in 100 ns
    pub time: u64,
    /// In Tausendsteln der ganzen CPU
    pub cpu: u32,
    pub memory: u64,
    pub handles: u32,
    pub base: i32,
    moved: u64,
    /// Bytes je Sekunde
    pub disk: u64,
    pub net: u64,
    pub threads: Vec<Thread>,
    pub paused: bool,
    pub hung: bool,
    pub window: bool,
    /// Lässt sich von diesem Benutzer beenden.
    pub ours: bool,
}
pub struct Group {
    pub key: u64,
    pub name: String,
    pub path: String,
    pub icon: u64,
    pub kind: Kind,
    pub members: Vec<u32>,
    pub cpu: u32,
    pub memory: u64,
    pub disk: u64,
    pub net: u64,
    pub hung: bool,
    pub paused: bool,
    pub ours: bool,
}
#[derive(Default)]
pub struct Now {
    pub cpu: u32,
    /// Davon das System selbst
    pub kernel: u32,
    pub memory: [u64; 2],
    pub disk: [u64; 2],
    /// In Tausendsteln der Zeit
    pub disk_busy: u32,
    pub net: [u64; 2],
    /// Wie lange die Grafikkarte etwas zu tun hatte, in Tausendsteln der Zeit
    pub card: u32,
    pub switches: u64,
    pub threads: usize,
    pub handles: u32,
    pub running_for: u64,
}
/// Was ein Kern in der letzten Zeit getan hat, in Tausendsteln
#[derive(Default)]
pub struct Core {
    /// Alles, und davon das System
    pub series: [VecDeque<u64>; 2],
    /// Vom letzten Mal: Leerlauf, Kernel samt Leerlauf und Programme
    last: [u64; 3],
}
impl Core {
    pub fn now(&self) -> u32 {
        self.series[0].back().map_or(0, |&value| value as u32)
    }
}
pub struct Data {
    pub now: Now,
    pub devices: DeviceUsage,
    pub processors: u32,
    pub processes: Vec<Process>,
    pub groups: Vec<Group>,
    /// CPU, Systemanteil, Speicher in Tausendsteln, Datenträger und Netzwerk in Bytes je Sekunde, Grafikkarte in Tausendsteln
    pub series: [VecDeque<u64>; 6],
    pub cores: Vec<Core>,
    pub past: History,
    /// Uhrzeit der letzten Messung in 100 ns
    clock: u64,
    fixed: BTreeMap<(u32, u64), Fixed>,
    files: BTreeMap<u64, File>,
    /// Vom letzten Mal: Zeitpunkt, Zeiten der CPU, Wechsel, Netz je Prozess
    last: (u64, [u64; 3], u32, BTreeMap<u32, u64>),
}
/// Antwort einer Abfrage, deren Länge vorher niemand kennt
fn ask(mut query: impl FnMut(*mut u8, u32, *mut u32) -> Status) -> Vec<u64> {
    let mut answer = vec![0u64; 4096];
    for _ in 0..6 {
        let mut needed = 0;
        match query(answer.as_mut_ptr().cast(), 8 * answer.len() as u32, &mut needed) {
            Status::SUCCESS => {
                answer.truncate((needed as usize).div_ceil(8));
                return answer;
            }
            Status::INFO_LENGTH_MISMATCH | Status::BUFFER_TOO_SMALL | Status::BUFFER_OVERFLOW => answer.resize(needed as usize / 8 + 1024, 0),
            _ => break,
        }
    }
    Vec::new()
}
fn system(class: u32) -> Vec<u64> {
    ask(|buffer, length, needed| unsafe { NtQuerySystemInformation(class, buffer, length, needed) })
}
/// Bytes einer Antwort als Zahlen
struct View<'a>(&'a [u64]);
impl View<'_> {
    fn big(&self, at: usize) -> u64 {
        self.0.get(at / 8).copied().unwrap_or(0)
    }
    fn small(&self, at: usize) -> u32 {
        (self.big(at & !7) >> (8 * (at & 4))) as u32
    }
}
/// UNICODE_STRING, dessen Text mit in der Antwort liegt
unsafe fn text(answer: &[u64], at: usize) -> String {
    let view = View(answer);
    let (length, address) = ((view.small(at) & 0xffff) as usize, view.big(at + 8));
    let start = answer.as_ptr() as u64;
    if length == 0 || address < start || address + length as u64 > start + 8 * answer.len() as u64 {
        return String::new();
    }
    String::from_utf16_lossy(core::slice::from_raw_parts(address as *const u16, length / 2))
}
fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
/// Name des Programms, wie es ihn selbst angibt
unsafe fn description(path: &[u16]) -> Option<String> {
    let size = GetFileVersionInfoSizeW(path.as_ptr(), &mut 0);
    let mut data = vec![0u64; (size as usize).div_ceil(8)];
    if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
        return None;
    }
    let (mut value, mut length) = (core::ptr::null(), 0);
    let mut get = |name: &str| (VerQueryValueW(data.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length) != 0).then_some((value, length));
    let (languages, bytes) = get(r"\VarFileInfo\Translation")?;
    if bytes < 4 {
        return None;
    }
    let (language, page) = (languages.read_unaligned(), languages.add(1).read_unaligned());
    let (name, units) = get(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
    let name = String::from_utf16_lossy(core::slice::from_raw_parts(name, units as usize));
    let name = name.trim_end_matches('\0').trim();
    (!name.is_empty()).then(|| name.into())
}
unsafe fn file(path: &str) -> File {
    let wide = wide(path);
    let mut icon = 0;
    ExtractIconExW(wide.as_ptr(), 0, &mut icon, core::ptr::null_mut(), 1);
    let name = description(&wide).unwrap_or_else(|| {
        let bare = file_name(path);
        let bare = bare.get(..bare.len().saturating_sub(4)).filter(|_| bare.to_ascii_lowercase().ends_with(".exe")).unwrap_or(bare);
        let mut chars = bare.chars();
        chars.next().map_or(String::new(), |first| first.to_uppercase().chain(chars).collect())
    });
    File { name, icon }
}
unsafe fn fixed(id: u32) -> Fixed {
    let mut new = Fixed { path: String::new(), command: String::new(), user: String::new(), ours: false };
    let process = OpenProcess(QUERY, 0, id);
    if process == 0 {
        return new;
    }
    let (mut path, mut size) = ([0u16; 1024], 1024);
    if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) != 0 {
        new.path = String::from_utf16_lossy(&path[..size as usize]);
    }
    let command = ask(|buffer, length, needed| NtQueryInformationProcess(process, PROCESS_COMMAND_LINE, buffer.cast(), length, needed));
    new.command = text(&command, 0);
    new.user = crate::user::name_of(process);
    CloseHandle(process);
    let control = OpenProcess(CONTROL, 0, id);
    if control != 0 {
        new.ours = true;
        CloseHandle(control);
    }
    new
}
fn push(line: &mut VecDeque<u64>, value: u64) {
    line.push_back(value);
    while line.len() > POINTS {
        line.pop_front();
    }
}

impl Data {
    pub fn new() -> Self {
        let basic = system(SYSTEM_BASIC);
        let mut new = Data { now: Now::default(), devices: DeviceUsage::default(), processors: View(&basic).small(56) & 0xff, processes: Vec::new(),
            groups: Vec::new(), series: Default::default(), cores: Vec::new(), past: History::default(), clock: 0, fixed: BTreeMap::new(),
            files: BTreeMap::new(), last: Default::default() };
        new.refresh();
        new
    }
    pub fn group(&self, key: u64) -> Option<&Group> {
        self.groups.iter().find(|group| group.key == key)
    }
    pub fn process(&self, id: u32) -> Option<&Process> {
        self.processes.iter().find(|process| process.id == id)
    }
    /// Alle Kerne ab 0, die mit der meisten Arbeit in der letzten Minute zuerst
    pub fn busiest(&self) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.cores.len()).collect();
        all.sort_by_key(|&at| core::cmp::Reverse(self.cores[at].series[0].iter().sum::<u64>()));
        all
    }
    /// Misst jeden Kern für sich. Ohne einen früheren Wert gibt es noch keinen Punkt im Verlauf.
    fn measure_cores(&mut self, times: &[u64]) {
        let known = self.cores.len() == times.len() / 6;
        if !known {
            self.cores = (0..times.len() / 6).map(|_| Core::default()).collect();
        }
        for (one, now) in self.cores.iter_mut().zip(times.chunks_exact(6)) {
            let [idle, kernel, programs] = [0, 1, 2].map(|i| now[i].saturating_sub(one.last[i]));
            one.last = [now[0], now[1], now[2]];
            if known {
                let all = (kernel + programs).max(1);
                let share = |part: u64| part.min(all) * 1000 / all;
                push(&mut one.series[0], share(all.saturating_sub(idle)));
                push(&mut one.series[1], share(kernel.saturating_sub(idle)));
            }
        }
    }
    /// So viele Sekunden läuft er schon.
    pub fn age(&self, process: &Process) -> u64 {
        (self.clock.saturating_sub(process.started)) / 10_000_000
    }
    /// Symbol und Name eines Programms, auch wenn es nicht mehr läuft
    pub fn icon(&self, key: u64) -> u64 {
        self.files.get(&key).map_or(0, |file| file.icon)
    }
    pub fn name(&self, key: u64) -> &str {
        self.files.get(&key).map_or("NyuOS", |file| &file.name)
    }
    /// Verrät die Grafikkarte, wie viel sie zu tun hat? Das geht nur mit eigenem Treiber.
    pub fn has_card(&self) -> bool {
        self.devices.card_memory > 0
    }
    /// Misst neu. Raten entstehen aus dem Abstand zum letzten Mal.
    pub fn refresh(&mut self) {
        let clock = unsafe { GetTickCount64() };
        let past = (clock - self.last.0).max(1);
        let first = self.last.0 == 0;
        let rate = |new: u64, old: u64| if first { 0 } else { new.saturating_sub(old) * 1000 / past };

        let cpu = system(SYSTEM_PROCESSOR_TIMES);
        // Zur Zeit im Kernel zählt der Leerlauf. Je Prozessor sind es 48 Bytes.
        let sum = |at: usize| cpu.chunks(6).map(|one| one.get(at).copied().unwrap_or(0)).sum::<u64>();
        let times = [sum(0), sum(1), sum(2)];
        let [idle, kernel, programs] = [0, 1, 2].map(|i| times[i].saturating_sub(self.last.1[i]));
        let all = (kernel + programs).max(1);
        let share = |part: u64| (part.min(all) * 1000 / all) as u32;
        self.measure_cores(&cpu);
        let performance = system(SYSTEM_PERFORMANCE);
        let switches = View(&performance).small(296);
        let free = u64::from(View(&performance).small(44)) << 12;
        let total = u64::from(View(&system(SYSTEM_BASIC)).small(12)) << 12;
        let used = total.saturating_sub(free);
        let boot = system(SYSTEM_TIME_OF_DAY);
        self.clock = View(&boot).big(8);

        let raw = system(SYSTEM_DEVICES);
        let old = self.devices;
        let mut devices = DeviceUsage::default();
        for (target, &value) in [&mut devices.disk_size, &mut devices.disk_read, &mut devices.disk_written, &mut devices.disk_busy,
            &mut devices.received, &mut devices.sent, &mut devices.card_busy, &mut devices.card_memory].into_iter().zip(&raw) {
            *target = value;
        }
        self.devices = devices;

        let net: BTreeMap<u32, u64> = system(SYSTEM_NETWORK_USE).chunks_exact(3).map(|row| (row[0] as u32, row[1] + row[2])).collect();
        let windows: BTreeMap<u32, bool> = system(SYSTEM_WINDOWS).iter().fold(BTreeMap::new(), |mut all, row| {
            *all.entry(*row as u32).or_default() |= row >> 32 != 0;
            all
        });
        let list = system(SYSTEM_PROCESSES);
        let mut processes = Vec::new();
        let mut at = 0;
        while let Some(entry) = list.get(at / 8..).filter(|entry| entry.len() >= PROCESS_ENTRY / 8) {
            let view = View(entry);
            let (next, id) = (view.small(0) as usize, view.big(80) as u32);
            if id != 0 {
                processes.push(self.read(&list, at, id, all, &rate, (&net, &windows)));
            }
            if next == 0 {
                break;
            }
            at += next;
        }
        self.processes = processes;
        let alive: Vec<_> = self.processes.iter().map(|process| (process.id, process.started)).collect();
        self.fixed.retain(|key, _| alive.contains(key));

        let busy = |new: u64, old: u64| if first { 0 } else { (new.saturating_sub(old) / 10 / past).min(1000) as u32 };
        self.now = Now {
            cpu: if first { 0 } else { share(all.saturating_sub(idle)) },
            kernel: if first { 0 } else { share(kernel.saturating_sub(idle)) },
            memory: [used, total],
            disk: [rate(devices.disk_read, old.disk_read), rate(devices.disk_written, old.disk_written)],
            disk_busy: busy(devices.disk_busy, old.disk_busy),
            card: busy(devices.card_busy, old.card_busy),
            net: [rate(devices.received, old.received), rate(devices.sent, old.sent)],
            switches: rate(switches.wrapping_sub(self.last.2).into(), 0),
            threads: self.processes.iter().map(|process| process.threads.len()).sum(),
            handles: self.processes.iter().map(|process| process.handles).sum(),
            running_for: View(&boot).big(8).saturating_sub(View(&boot).big(0)) / 10_000_000,
        };
        // Was kein Programm belegt, gehört dem Kernel.
        let programs: u64 = self.processes.iter().map(|process| process.memory).sum();
        if let Some(system) = self.processes.iter_mut().find(|process| process.id == SYSTEM_PROCESS) {
            system.memory += used.saturating_sub(programs);
        }
        self.last = (clock, times, switches, net);
        self.collect();
        if !first {
            let values = [self.now.cpu.into(), self.now.kernel.into(), used * 1000 / total.max(1), self.now.disk.iter().sum(), self.now.net.iter().sum(), self.now.card.into()];
            self.series.iter_mut().zip(values).for_each(|(line, value)| push(line, value));
            self.remember(clock, past);
        }
    }
    fn read(&mut self, list: &[u64], at: usize, id: u32, all: u64, rate: &dyn Fn(u64, u64) -> u64,
        (net, windows): (&BTreeMap<u32, u64>, &BTreeMap<u32, bool>)) -> Process {
        let view = View(&list[at / 8..]);
        let started = view.big(32);
        let time = view.big(40) + view.big(48);
        let moved = view.big(232) + view.big(240);
        let before = self.processes.iter().find(|old| old.id == id && old.started == started);
        let (old_time, old_moved) = before.map_or((time, moved), |old| (old.time, old.moved));
        let threads: Vec<Thread> = (0..view.small(4) as usize).map(|i| {
            let at = PROCESS_ENTRY + i * THREAD_ENTRY;
            let state = match (view.small(at + 68), view.small(at + 72)) {
                (2, _) => "Rechnet",
                (1, _) => "Ist gleich dran",
                (5, 5) => "Angehalten",
                _ => "Wartet",
            };
            Thread { id: view.big(at + 48) as u32, time: view.big(at) + view.big(at + 8), priority: view.small(at + 56) as i32, state }
        }).collect();
        let name = unsafe { text(list, at + 56) };
        let fixed = match self.fixed.get(&(id, started)) {
            Some(fixed) => fixed.clone(),
            None if id == SYSTEM_PROCESS => Fixed { path: String::new(), command: String::new(), user: "System".into(), ours: false },
            None => {
                let new = unsafe { fixed(id) };
                self.fixed.insert((id, started), new.clone());
                new
            }
        };
        let group = crate::common::key(if id == SYSTEM_PROCESS { "NyuOS" } else if fixed.path.is_empty() { &name } else { &fixed.path });
        if id != SYSTEM_PROCESS {
            self.files.entry(group).or_insert_with(|| unsafe { file(if fixed.path.is_empty() { &name } else { &fixed.path }) });
        }
        let net_rate = net.get(&id).map_or(0, |&new| rate(new, self.last.3.get(&id).copied().unwrap_or(new)));
        Process { id, parent: view.big(88) as u32, seat: view.small(100), group, started, time, cpu: (time.saturating_sub(old_time).min(all) * 1000 / all) as u32, memory: view.big(8),
            handles: view.small(96), base: view.small(72) as i32, moved, disk: rate(moved, old_moved), net: net_rate, paused: !threads.is_empty() && threads.iter().all(|thread| thread.state == "Angehalten"),
            threads, hung: windows.get(&id).copied().unwrap_or(false), window: windows.contains_key(&id), ours: fixed.ours, name, path: fixed.path, command: fixed.command, user: fixed.user }
    }
    /// Fasst zusammen, was aus derselben Datei läuft.
    fn collect(&mut self) {
        let mut groups: Vec<Group> = Vec::new();
        for process in &self.processes {
            let at = groups.iter().position(|group| group.key == process.group).unwrap_or_else(|| {
                let system = process.id == SYSTEM_PROCESS || process.path.to_ascii_lowercase().starts_with(r"c:\windows\");
                let file = self.files.get(&process.group);
                groups.push(Group { key: process.group, name: file.map_or("NyuOS".into(), |file| file.name.clone()), path: process.path.clone(), icon: file.map_or(0, |file| file.icon),
                    kind: if system { Kind::System } else { Kind::Background }, members: Vec::new(), cpu: 0, memory: 0, disk: 0, net: 0, hung: false,
                    paused: true, ours: true });
                groups.len() - 1
            });
            let group = &mut groups[at];
            group.members.push(process.id);
            group.cpu += process.cpu;
            group.memory += process.memory;
            group.disk += process.disk;
            group.net += process.net;
            group.hung |= process.hung;
            group.paused &= process.paused;
            group.ours &= process.ours;
            if process.window && group.kind == Kind::Background {
                group.kind = Kind::App;
            }
        }
        self.groups = groups;
    }
    /// Sammelt für den langen Verlauf.
    fn remember(&mut self, clock: u64, lasted: u64) {
        let now = &self.now;
        let mut values = past::Values::default();
        for (at, value) in [(past::CPU, now.cpu.into()), (past::KERNEL, now.kernel.into()), (past::MEMORY, now.memory[0]), (past::CARD, now.card.into()),
            (past::CARD_MEMORY, self.devices.card_memory), (past::READ, now.disk[0]), (past::WRITTEN, now.disk[1]), (past::DISK_BUSY, now.disk_busy.into()),
            (past::RECEIVED, now.net[0]), (past::SENT, now.net[1])] {
            values[at] = value;
        }
        let programs = self.groups.iter().map(|group| (group.key, [group.cpu.into(), group.memory, group.disk, group.net]));
        if self.past.add(clock, lasted, values, self.cores.iter().map(Core::now), programs) {
            // Name und Symbol braucht nur, was läuft oder im Verlauf steht.
            let (groups, past) = (&self.groups, &self.past);
            self.files.retain(|&key, file| {
                let keep = groups.iter().any(|group| group.key == key) || past.mentions(key);
                if !keep && file.icon != 0 {
                    unsafe { DestroyIcon(file.icon) };
                }
                keep
            });
        }
    }
}

/// 12,3 %
pub fn percent(thousandths: u32) -> String {
    format!("{},{} %", thousandths / 10, thousandths % 10)
}
pub fn bytes(count: u64) -> String {
    let tenths = |unit: u64, name: &str| format!("{},{} {name}", count / unit, count % unit * 10 / unit);
    match count {
        0..1_048_576 => format!("{} KB", count >> 10),
        1_048_576..1_048_576_000 => format!("{} MB", count >> 20),
        1_048_576_000..1_099_511_627_776 => tenths(1 << 30, "GB"),
        _ => tenths(1 << 40, "TB"),
    }
}
pub fn rate(bytes: u64) -> String {
    match bytes {
        0..1024 => "0 KB/s".into(),
        1024..1_048_576 => format!("{} KB/s", bytes >> 10),
        _ => format!("{},{} MB/s", bytes >> 20, (bytes & 0xf_ffff) * 10 >> 20),
    }
}
/// 12.345
pub fn count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(digit);
    }
    out
}
/// 1:02:03
pub fn duration(seconds: u64) -> String {
    format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}
