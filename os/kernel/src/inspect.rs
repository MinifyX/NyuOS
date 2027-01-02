// SPDX-License-Identifier: GPL-2.0-or-later
//! Auskunft darüber, was läuft: Prozesse, Threads, CPU-Zeit, Speicher und Anschlüsse, soweit es geht in den Formaten von NT.
//!
//! Jeder sieht die Programme an seinem Schreibtisch, Administratoren sehen alle. Eingreifen darf nur derselbe Benutzer, und nie
//! bei einem Programm mit mehr Rechten, und nicht gegen die Zugriffsliste, die es sich selbst gegeben hat. An Speicher und Handles eines fremden Programms führt hierüber kein Weg, auch nicht für
//! Administratoren: Sonst könnte eines im Namen des anderen ins Netz.
use crate::{desktop, fat::File, firewall, interrupts::core_count, memory::{frames, paging, user, PAGE}, network, object, pci, process::{Process, Thread}, scheduler::{self, Mutex, Seen}, shield, time::{self, SystemTime}, virtio};
use alloc::{sync::Arc, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use nt::{device::GearRow, layout::LayoutRow, window::MOST_SCREENS};
use nt::{access::*, net::SocketAddress, system::*, Status};

/// Lesen, Schreiben und alles andere an Dateien, Leitungen und Geräten: wie oft und wie viele Bytes
#[derive(Default)]
pub struct Traffic([[AtomicU64; 3]; 2]);
pub const READ: usize = 0;
pub const WRITE: usize = 1;
pub const OTHER: usize = 2;
impl Traffic {
    pub fn add(&self, kind: usize, bytes: u64) {
        self.0[0][kind].fetch_add(1, Relaxed);
        self.0[1][kind].fetch_add(bytes, Relaxed);
    }
    /// IO_COUNTERS
    pub fn numbers(&self) -> [[u64; 3]; 2] {
        self.0.each_ref().map(|row| row.each_ref().map(|number| number.load(Relaxed)))
    }
}

/// Speicher eines Prozesses. Steht neben dem Adressraum, damit niemand auf dessen Sperre warten muss.
#[derive(Default)]
pub struct Usage {
    /// Seiten nur für ihn, Seiten aus Dateien und gemeinsamen Abschnitten, reservierte Bytes, und das Meiste davon
    private: AtomicUsize,
    shared: AtomicUsize,
    size: AtomicU64,
    most: [AtomicU64; 3],
    /// So oft fehlte eine Seite.
    pub faults: AtomicU64,
    /// Er liest die Uhr aus `memory::shared`.
    pub clock: AtomicBool,
}
impl Usage {
    pub fn set(&self, private: usize, shared: usize, size: u64) {
        self.private.store(private, Relaxed);
        self.shared.store(shared, Relaxed);
        self.size.store(size, Relaxed);
        for (most, now) in self.most.iter().zip([private as u64, (private + shared) as u64, size]) {
            most.fetch_max(now, Relaxed);
        }
    }
    #[cfg(feature = "selftest")]
    pub fn private_bytes(&self) -> u64 {
        self.bytes()[0][0]
    }
    /// Eigener Speicher, alles Eingeblendete und die Größe des Adressraums in Bytes: jetzt und höchstens
    fn bytes(&self) -> [[u64; 3]; 2] {
        let (private, shared) = (self.private.load(Relaxed) as u64, self.shared.load(Relaxed) as u64);
        let most = self.most.each_ref().map(|most| most.load(Relaxed));
        [[private * PAGE, (private + shared) * PAGE, self.size.load(Relaxed)], [most[0] * PAGE, most[1] * PAGE, most[2]]]
    }
}

/// Darf er überhaupt wissen, dass es den anderen gibt?
fn may_see(own: &Process, other: &Process) -> bool {
    if !own.token.limits.is_empty() || own.token.container.is_some() {
        return own.id == other.id || own.token == other.token;
    }
    own.id == other.id || own.token.is_admin() || own.program.seat == other.program.seat || own.token.user == other.token.user
}
/// Darf er ihn beenden, anhalten, bremsen und genau ansehen?
pub fn may_control(own: &Process, other: &Process) -> bool {
    if own.token.is_confined() {
        // Eingesperrte haben nur über ihresgleichen etwas zu sagen.
        return own.id == other.id || own.token == other.token;
    }
    own.id == other.id || own.token.is_admin() || own.token.user == other.token.user && !other.token.is_admin()
}
/// Läuft dort dasselbe Programm, über das er auch sonst bestimmt? Eingesperrte haben an fremdem Speicher nie von sich aus etwas zu suchen.
fn is_own_kind(own: &Process, other: &Process) -> bool {
    // In den Raum eines KI-Agenten greift auch dasselbe Programm von draußen nicht hinein, sonst hätte es seine Ziele im Netz.
    !own.token.is_confined() && other.token.agent().is_none() && may_control(own, other) && own.program.is_same_file(&other.program)
}
/// Hat er ihn selbst gestartet? Dann bekam er schon beim Start ein Handle mit allen Rechten, WebView2 öffnet sich später noch eines.
/// Kinder von Eingesperrten, eines KI-Agenten und solche mit mehr Rechten gehören nicht dazu.
fn is_starter(own: &Process, other: &Process) -> bool {
    !own.token.is_confined() && other.token.agent().is_none() && may_control(own, other) && other.parent == own.id
}
/// Darf er wissen, was wo im Speicher des anderen liegt? `granted`: die Rechte seines Handles
pub fn may_map(own: &Process, other: &Process, granted: u32) -> bool {
    const WRITE: u32 = PROCESS_VM_OPERATION | PROCESS_VM_WRITE;
    own.id == other.id || granted & WRITE == WRITE || granted & PROCESS_QUERY_LIMITED != 0 && is_own_kind(own, other)
}
/// So viele verschiedene Programme dürfen in denselben Prozess eingreifen.
const MOST_TOUCHED: usize = 8;
/// Vor jedem Eingriff in Speicher, Threads oder Handles eines anderen Prozesses: Ist es ein anderes Programm, gilt dort ab
/// jetzt nur noch, was auch ihm erlaubt ist, siehe `firewall`. Wer selbst betroffen ist, reicht das weiter.
pub fn touch(own: &Process, other: &Process) -> Result<(), Status> {
    if own.id == other.id {
        return Ok(());
    }
    // Wer das Programm hier schon eingetragen sieht, soll sich auch darauf verlassen können, dass die Firewall davon weiß.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock();
    let mut by = own.touched.lock().clone();
    by.push(own.program.clone());
    let new = {
        let mut touched = other.touched.lock();
        by.retain(|program| !program.is_same_file(&other.program)
            && !touched.iter().any(|known| Arc::ptr_eq(known, program) || known.is_same_file(program)));
        if touched.len() + by.len() > MOST_TOUCHED {
            return Err(Status::ACCESS_DENIED);
        }
        touched.extend_from_slice(&by);
        !by.is_empty()
    };
    if new {
        other.pass.store(0, Relaxed);
        other.chooses.store(0, Relaxed);
        // Für einen KI-Agenten gelten keine Regeln einzelner Programme.
        if other.token.agent().is_none() {
            firewall::touched(other.id);
        }
        crate::hearing::touched(other.id);
    }
    Ok(())
}
/// Ansehen darf jeder, was er überhaupt sieht.
pub const LOOK: u32 = PROCESS_QUERY_LIMITED | SYNCHRONIZE;
/// Findet einen Prozess und die Rechte, die der Aufrufer daran höchstens bekommt.
pub fn find(own: &Arc<Process>, id: u64) -> Result<(Arc<Process>, u32), Status> {
    const CONTROL: u32 = LOOK | PROCESS_QUERY_INFORMATION | PROCESS_TERMINATE | PROCESS_SUSPEND_RESUME | PROCESS_SET_INFORMATION | READ_CONTROL;
    if id == own.id.into() {
        return Ok((own.clone(), PROCESS_ALL));
    }
    // Aus einem Container ist alles andere tabu, auch die Auskunft, ob es das überhaupt gibt.
    let hidden = if own.token.container.is_some() { Status::ACCESS_DENIED } else { Status::INVALID_CID };
    if id == SYSTEM_PROCESS.into() {
        return Err(Status::ACCESS_DENIED); // der Kernel
    }
    let mut found = None;
    scheduler::visit_programs(|thread| if found.is_none() && u64::from(thread.process.id) == id {
        found = Some(thread.process.clone());
    });
    // Ob es ein unsichtbarer ist oder keiner, verrät die Antwort nicht.
    let found = found.filter(|other| may_see(own, other)).ok_or(hidden)?;
    let most = match may_control(own, &found) {
        // Wie bei Windows. Bei fremden Programmen ist NyuOS strenger: Deren Speicher und Handles gehen nur die an, die sie gestartet haben.
        true if is_own_kind(own, &found) || is_starter(own, &found) => PROCESS_ALL,
        true => CONTROL,
        false => LOOK,
    };
    let most = shield::limit(&found, most) & found.openable(&own.token);
    Ok((found, most))
}

/// The console of a program and who else is in it, as far as the program may see them
pub fn console(own: &Arc<Process>) -> Vec<u32> {
    let Some(tab) = own.tab() else { return vec![0] };
    let mut all: Vec<u32> = Vec::new();
    scheduler::visit_programs(|thread| {
        let other = &thread.process;
        if other.tab() == Some(tab) && !all.contains(&other.id) && may_see(own, other) {
            all.push(other.id);
        }
    });
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.insert(0, tab.wrapping_add(1).max(1));
    all
}

type Listed = (Arc<Process>, Vec<(Arc<Thread>, Seen)>);
/// Alle Programme, die der Aufrufer sehen darf
fn programs(own: &Process) -> Vec<Listed> {
    let mut all: Vec<Listed> = Vec::new();
    for (thread, seen) in scheduler::seen() {
        match all.iter_mut().find(|(process, _)| process.id == thread.process.id) {
            Some((_, threads)) => threads.push((thread, seen)),
            None => all.push((thread.process.clone(), vec![(thread, seen)])),
        }
    }
    all.retain(|(process, _)| may_see(own, process));
    all.sort_unstable_by_key(|(process, _)| process.id);
    all
}

/// Baut eine Antwort aus einzelnen Feldern.
struct Answer(Vec<u8>);
impl Answer {
    fn new(size: usize) -> Self {
        Answer(vec![0; size])
    }
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn small(&mut self, at: usize, value: u32) {
        self.put(at, &value.to_le_bytes());
    }
    fn big(&mut self, at: usize, values: &[u64]) {
        values.iter().enumerate().for_each(|(i, value)| self.put(at + 8 * i, &value.to_le_bytes()));
    }
    /// Liefert, wo es anfängt.
    fn grow(&mut self, by: usize) -> usize {
        let at = self.0.len();
        self.0.resize(at + by, 0);
        at
    }
    /// UNICODE_STRING an der Stelle `at`, der Text kommt ans Ende. `base` ist die Adresse der ganzen Antwort im Programm.
    fn text(&mut self, at: usize, text: &[u16], base: u64) {
        let length = (2 * text.len()).min(0xfffc);
        let start = self.grow((length + 2).next_multiple_of(8));
        for (i, unit) in text[..length / 2].iter().enumerate() {
            self.put(start + 2 * i, &unit.to_le_bytes());
        }
        self.small(at, length as u32 | (length as u32 + 2) << 16);
        self.big(at + 8, &[base.wrapping_add(start as u64)]);
    }
}

/// Je Kern Leerlauf, Kernel samt Leerlauf und Programme, alles in 100 ns
fn core_times() -> impl Iterator<Item = [u64; 3]> {
    scheduler::core_times().into_iter().map(|[all, idle, programs]| [idle / 100, all.saturating_sub(programs) / 100, programs / 100])
}
/// Dasselbe zusammen
fn cpu_times() -> [u64; 3] {
    core_times().fold([0; 3], |sum, one| [0, 1, 2].map(|i| sum[i] + one[i]))
}

/// SYSTEM_PROCESS_INFORMATION für jeden Prozess, vorn der Leerlauf und der Kernel
fn processes(own: &Process, base: u64) -> Vec<u8> {
    let [idle, kernel, _] = cpu_times();
    let mut answer = Answer::new(0);
    let kernel_time = kernel.saturating_sub(idle);
    for (id, time, name) in [(0, idle, ""), (SYSTEM_PROCESS, kernel_time, "System")] {
        let at = answer.grow(PROCESS_ENTRY);
        answer.big(at + 48, &[time]);
        answer.big(at + 80, &[id.into()]);
        if !name.is_empty() {
            answer.small(at + 72, scheduler::NORMAL.into());
            answer.text(at + 56, &name.encode_utf16().collect::<Vec<_>>(), base);
        }
        let next = answer.0.len() - at;
        answer.small(at, next as u32);
    }
    let mut last = 0;
    for (process, threads) in programs(own) {
        let at = answer.grow(PROCESS_ENTRY + threads.len() * THREAD_ENTRY);
        last = at;
        let used = process.runtime.load(Relaxed) + threads.iter().map(|(_, seen)| seen.runtime).sum::<u64>();
        let [[private, resident, size], [most_private, most_resident, most_size]] = process.usage.bytes();
        let [counts, bytes] = process.traffic.numbers();
        answer.small(at + 4, threads.len() as u32);
        answer.big(at + 8, &[private]);
        answer.small(at + 20, threads.len() as u32);
        answer.big(at + 32, &[process.started.0, used / 100, 0]);
        answer.small(at + 72, process.priority().1.into());
        answer.big(at + 80, &[process.id.into(), process.parent.into()]);
        answer.small(at + 96, process.handles.lock().count() as u32);
        answer.small(at + 100, process.program.seat);
        answer.big(at + 112, &[most_size, size]);
        answer.small(at + 128, process.usage.faults.load(Relaxed) as u32);
        answer.big(at + 136, &[most_resident, resident]);
        answer.big(at + 184, &[private, most_private, private]);
        answer.big(at + 208, counts.as_slice());
        answer.big(at + 232, bytes.as_slice());
        for (i, (thread, seen)) in threads.iter().enumerate() {
            let at = at + PROCESS_ENTRY + i * THREAD_ENTRY;
            answer.big(at + 8, &[seen.runtime / 100]);
            // Wo er anfing, verriete etwas über die Lage im Speicher.
            answer.big(at + 40, &[process.id.into(), thread.id.into()]);
            answer.small(at + 56, seen.priority.into());
            answer.small(at + 60, seen.base.into());
            // Bereit, läuft, wartet. Angehalten heißt: wartet, Grund 5.
            let (state, reason) = match seen.state {
                scheduler::State::Running => (2, 0),
                _ if thread.is_paused() => (5, 5),
                scheduler::State::Ready => (1, 0),
                _ => (5, 6),
            };
            answer.small(at + 68, state);
            answer.small(at + 72, reason);
        }
        let name = process.program.path.rsplit(|&unit| unit == u16::from(b'\\')).next().unwrap_or(&[]);
        let plain: Vec<u16> = process.name.encode_utf16().collect();
        answer.text(at + 56, if name.is_empty() { &plain } else { name }, base);
        let next = answer.0.len() - at;
        answer.small(at, next as u32);
    }
    answer.small(last, 0); // Danach kommt keiner mehr.
    answer.0
}

/// Was die Firmware über den PC sagt: erst acht Bytes mit Fassung und Länge, wie Windows sie davorstellt, dann ihre Tabelle
static SMBIOS: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// Wie sich die Bildschirme beschreiben, je Ausgang der Karte
static SCREEN: Mutex<[[u8; 128]; MOST_SCREENS]> = Mutex::new([[0; 128]; MOST_SCREENS]);
/// Die Grafikkarte weiß es genauer als das Startprogramm, und auch von den weiteren.
pub fn screens(all: [[u8; 128]; MOST_SCREENS]) {
    for (known, new) in SCREEN.lock().iter_mut().zip(all).enumerate().filter(|(at, (_, new))| *at > 0 || *new != [0; 128]).map(|one| one.1) {
        *known = new;
    }
}
/// Der Bus wird einmal abgesucht, das dauert.
static CARDS: Mutex<Vec<CardRow>> = Mutex::new(Vec::new());

/// Beim Start: hebt auf, was nur das Startprogramm weiß.
///
/// # Safety
/// `smbios` muss 0 sein oder auf einen Einsprung der Firmware zeigen.
pub unsafe fn init(smbios: u64, edid: [u8; 128]) {
    SCREEN.lock()[0] = edid;
    if smbios != 0 {
        *SMBIOS.lock() = firmware(smbios).unwrap_or_default();
    }
}
unsafe fn firmware(entry: u64) -> Option<Vec<u8>> {
    const MOST: usize = 256 * 1024;
    let bytes = |address: u64, length: usize| core::slice::from_raw_parts(paging::map(address, length as u64, paging::Access::Read), length);
    let head = bytes(entry, 32);
    let number = |at: usize, count: usize| head[at..at + count].iter().rev().fold(0u64, |all, &byte| all << 8 | u64::from(byte));
    let (version, length, table) = if head.starts_with(b"_SM3_") {
        ([head[7], head[8], head[9]], number(12, 4) as usize, number(16, 8))
    } else if head.starts_with(b"_SM_") {
        ([head[6], head[7], head[30]], number(22, 2) as usize, number(24, 4))
    } else {
        return None;
    };
    if table == 0 || length == 0 || length > MOST {
        return None;
    }
    let table = bytes(table, length);
    // Die neuere Fassung nennt nur eine Obergrenze. Zu Ende ist es nach dem Eintrag 127.
    let (mut at, mut end) = (0, 0);
    while let Some(&[kind, size]) = table.get(at..at + 2) {
        let Some(texts) = table.get(at + usize::from(size)..).filter(|_| size >= 4) else { break };
        let Some(gap) = texts.windows(2).position(|two| two == [0, 0]) else { break };
        at += usize::from(size) + gap + 2;
        end = at;
        if kind == 127 {
            break;
        }
    }
    let mut kept = vec![0, version[0], version[1], version[2]];
    kept.extend((end as u32).to_le_bytes());
    kept.extend_from_slice(&table[..end]);
    Some(kept)
}
/// Tabellen der Firmware, Aufbau wie SYSTEM_FIRMWARE_TABLE_INFORMATION. `question` = Sammlung, Auftrag, Tabelle
pub fn tables([provider, action, table]: [u32; 3]) -> Result<Vec<u8>, Status> {
    if provider != FIRMWARE_SMBIOS {
        return Err(Status::NOT_IMPLEMENTED);
    }
    let content = match action {
        FIRMWARE_LIST => vec![0; 4], // eine einzige, mit der Nummer 0
        // Windows liefert sie unter jeder Nummer.
        FIRMWARE_GET => SMBIOS.lock().clone(),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    if content.is_empty() {
        return Err(Status::NOT_FOUND);
    }
    let mut answer = Answer::new(16);
    for (i, value) in [provider, action, table, content.len() as u32].into_iter().enumerate() {
        answer.small(4 * i, value);
    }
    answer.0.extend(content);
    Ok(answer.0)
}
fn cards() -> Vec<CardRow> {
    let mut cards = CARDS.lock();
    if cards.is_empty() {
        *cards = pci::devices().map(|(device, id)| CardRow { id, class: device.read(8) >> 8, link: device.link() }).collect();
    }
    cards.clone()
}

/// `None`: Diese Auskunft gibt es nicht. `base` ist die Adresse, an der die Antwort im Programm landet.
pub fn system(own: &Arc<Process>, class: u32, base: u64) -> Option<Vec<u8>> {
    let pages = || (frames::all_pages(), frames::user_pages());
    Some(match class {
        SYSTEM_BASIC => {
            let mut answer = Answer::new(64);
            let all = pages().0 as u32;
            // Takt des Zeitgebers, Größe einer Seite, Seiten insgesamt, erste und letzte, Schritt beim Reservieren
            for (i, value) in [0, 10_000, PAGE as u32, all, 1, all, 0x1_0000].into_iter().enumerate() {
                answer.small(4 * i, value);
            }
            answer.big(32, &[user::START, user::END - 1, scheduler::online()]);
            answer.put(56, &[core_count() as u8]);
            answer.0
        }
        SYSTEM_PROCESSOR => {
            let id = core::arch::x86_64::__cpuid(1);
            let family = (id.eax >> 8 & 15) + if id.eax >> 8 & 15 == 15 { id.eax >> 20 & 0xff } else { 0 };
            let model = id.eax >> 4 & 15 | if matches!(id.eax >> 8 & 15, 6 | 15) { id.eax >> 12 & 0xf0 } else { 0 };
            let mut answer = Answer::new(12);
            answer.small(0, 9 | family << 16);
            answer.small(4, model << 8 | id.eax & 15 | 1 << 16);
            answer.small(8, id.edx);
            answer.0
        }
        SYSTEM_PERFORMANCE => {
            let mut answer = Answer::new(312);
            let (all, free) = pages();
            let devices = devices(own);
            answer.big(0, &[cpu_times()[0], devices.disk_read, devices.disk_written]);
            for (i, value) in [free, all - free, all, all - free].into_iter().enumerate() {
                answer.small(44 + 4 * i, value as u32);
            }
            answer.small(296, scheduler::switches() as u32); // Wechsel zwischen Threads
            answer.0
        }
        SYSTEM_TIME_OF_DAY => {
            let mut answer = Answer::new(48);
            let now = SystemTime::now();
            answer.big(0, &[now.0 - time::now() / 100, now.0, now.0.wrapping_sub(now.local().0)]);
            answer.0
        }
        SYSTEM_PROCESSES => processes(own, base),
        SYSTEM_PROCESSOR_TIMES => {
            let mut answer = Answer::new(0);
            for times in core_times() {
                let at = answer.grow(48);
                answer.big(at, &times);
            }
            answer.0
        }
        SYSTEM_DEVICES => {
            let devices = devices(own);
            let mut answer = Answer::new(size_of_val(&devices));
            answer.big(0, &[devices.disk_size, devices.disk_read, devices.disk_written, devices.disk_busy, devices.received, devices.sent,
                devices.card_busy, devices.card_memory]);
            answer.0
        }
        SYSTEM_SOCKETS => {
            let shown = shown(own);
            let mut answer = Answer::new(0);
            for row in network::sockets().into_iter().filter(|row| shown.contains(&row.process)) {
                let at = answer.grow(size_of::<SocketRow>());
                answer.small(at, row.process);
                answer.small(at + 4, row.state);
                for (at, SocketAddress { ip, port, zone }) in [(at + 8, row.local), (at + 32, row.peer)] {
                    answer.put(at, &ip);
                    answer.small(at + 16, port);
                    answer.small(at + 20, zone);
                }
            }
            answer.0
        }
        SYSTEM_NETWORK_USE => {
            let shown = shown(own);
            let mut answer = Answer::new(0);
            for (id, [received, sent]) in network::passed().into_iter().filter(|(id, _)| shown.contains(id)) {
                let at = answer.grow(size_of::<NetworkUse>());
                answer.big(at, &[id.into(), received, sent]);
            }
            answer.0
        }
        SYSTEM_CARDS => {
            let mut answer = Answer::new(0);
            for card in cards() {
                let at = answer.grow(size_of::<CardRow>());
                for (i, value) in [card.id, card.class, card.link].into_iter().enumerate() {
                    answer.small(at + 4 * i, value);
                }
            }
            answer.0
        }
        SYSTEM_LAYOUTS => {
            let mut answer = Answer::new(0);
            for row in crate::layouts::all() {
                let at = answer.grow(size_of::<LayoutRow>());
                for (i, value) in [row.kind, row.board, row.bus, row.layout, row.known].into_iter().enumerate() {
                    answer.small(at + 4 * i, value);
                }
            }
            answer.0
        }
        // Darin stehen Pfade von Programmen, ein abgeschottetes sieht sie nicht.
        SYSTEM_SHORTCUTS => if own.token.is_confined() { Vec::new() } else { crate::desktop::shortcuts::list().into_bytes() },
        SYSTEM_GEAR => {
            let mut answer = Answer::new(0);
            for row in crate::devices::all() {
                let at = answer.grow(size_of::<GearRow>());
                for (i, value) in [row.key[0], row.key[1], row.id, row.class, row.link, row.place, row.bus, row.state, row.flags].into_iter().enumerate() {
                    answer.small(at + 4 * i, value);
                }
            }
            answer.0
        }
        SYSTEM_DRIVES => {
            let mut answer = Answer::new(0);
            for (letter, disk, sectors) in crate::fat::places() {
                let at = answer.grow(size_of::<DriveRow>());
                for (i, value) in [letter.into(), disk, sectors as u32, (sectors >> 32) as u32].into_iter().enumerate() {
                    answer.small(at + 4 * i, value);
                }
            }
            answer.0
        }
        SYSTEM_SCREEN => SCREEN.lock().as_flattened().to_vec(),
        SYSTEM_WINDOWS => {
            let shown = shown(own);
            let mut answer = Answer::new(0);
            for (process, stuck) in desktop::window_owners().into_iter().filter(|(id, _)| shown.contains(id)) {
                let at = answer.grow(8);
                answer.small(at, process);
                answer.small(at + 4, stuck.into());
            }
            answer.0
        }
        _ => return None,
    })
}
fn devices(own: &Process) -> DeviceUsage {
    let [disk_size, disk_read, disk_written, disk_busy] = virtio::usage();
    let [received, sent] = network::moved();
    // Die Karte arbeitet bei jedem Tastendruck, der etwas zeichnet. Wann getippt wird, geht andere Programme nichts an.
    let card = virtio::gpu::active().filter(|_| own.token.is_admin() || firewall::is_monitor(own));
    let [card_busy, card_memory] = card.map_or([0; 2], |card| card.usage());
    DeviceUsage { disk_size, disk_read, disk_written, disk_busy: disk_busy / 100, received, sent, card_busy: card_busy / 100, card_memory }
}
/// Mit wem ein Programm spricht, geht andere Programme nichts an. Nur der Systemmonitor und Administratoren sehen mehr als das eigene.
fn shown(own: &Arc<Process>) -> Vec<u32> {
    if !own.token.is_admin() && !firewall::is_monitor(own) {
        return vec![own.id];
    }
    let mut all = Vec::new();
    let threads = scheduler::seen();
    for process in threads.iter().map(|(thread, _)| &thread.process).filter(|process| may_see(own, process)) {
        if !all.contains(&process.id) {
            all.push(process.id);
        }
    }
    all
}

/// Dasselbe für einen Prozess. `whole`: Der Aufrufer darf ihn auch verändern und bekommt alles zu sehen.
pub fn process(process: &Process, class: u32, whole: bool, base: u64) -> Result<Option<Vec<u8>>, Status> {
    let plain = |path: &[u16]| path.strip_prefix(&[b'\\', b'?', b'?', b'\\'].map(u16::from)).unwrap_or(path).to_vec();
    let text = |text: &[u16]| {
        let mut answer = Answer::new(16);
        answer.text(0, text, base);
        answer.0
    };
    Ok(Some(match class {
        PROCESS_IO_COUNTERS => {
            let mut answer = Answer::new(48);
            answer.big(0, process.traffic.numbers().as_flattened());
            answer.0
        }
        PROCESS_VM_COUNTERS => {
            let mut answer = Answer::new(96);
            let [[private, resident, size], [most_private, most_resident, most_size]] = process.usage.bytes();
            answer.big(0, &[most_size, size, process.usage.faults.load(Relaxed) & 0xffff_ffff, most_resident, resident]);
            answer.big(72, &[private, most_private, private]);
            answer.0
        }
        nt::PROCESS_CYCLE_TIME => {
            let used = process.runtime.load(Relaxed) + scheduler::runtime(process.id);
            [crate::time::to_cycles(used), 0].map(u64::to_le_bytes).as_flattened().to_vec()
        }
        PROCESS_PRIORITY_CLASS => vec![0, process.priority().0],
        PROCESS_HANDLE_COUNT => (process.handles.lock().count() as u32).to_le_bytes().to_vec(),
        PROCESS_AFFINITY_MASK => (process.affinity.load(Relaxed) & scheduler::online()).to_le_bytes().to_vec(),
        PROCESS_DEVICE_MAP => {
            const FIXED: u8 = 3;
            const REMOTE: u8 = 4;
            let (own, far) = (crate::fat::drives(), crate::shares::drives(&process.token));
            let kind = |bit: u32| if own >> bit & 1 != 0 { FIXED } else if far >> bit & 1 != 0 { REMOTE } else { 0 };
            (own | far).to_le_bytes().into_iter().chain((0..32).map(kind)).collect()
        }
        PROCESS_SESSION => process.program.seat.to_le_bytes().to_vec(),
        // Wo der PEB liegt, erfährt nur, wer mehr darf als ansehen.
        PROCESS_WOW64 => process.block_32.map_or(0, |block| if whole { block.into() } else { 1u64 }).to_le_bytes().to_vec(),
        PROCESS_IMAGE_NAME => text(&[&[b'\\', b'?', b'?', b'\\'].map(u16::from)[..], &plain(&process.program.path)].concat()),
        PROCESS_IMAGE_NAME_WIN32 => text(&plain(&process.program.path)),
        // Dort stehen manchmal Kennwörter.
        PROCESS_COMMAND_LINE if !whole => return Err(Status::ACCESS_DENIED),
        PROCESS_COMMAND_LINE => {
            let (start, length) = process.command_line;
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(length as usize).map_err(|_| Status::NO_MEMORY)?;
            bytes.resize(length as usize, 0);
            process.space.lock().as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?.get(start, &mut bytes)?;
            text(&bytes.as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect::<Vec<_>>())
        }
        _ => return Ok(None),
    }))
}

/// Hält alle Threads an. Einer, der gerade noch neue startet, bekommt die auch angehalten.
pub fn suspend(process: &Arc<Process>) -> Result<(), Status> {
    let mut done: Vec<Arc<Thread>> = Vec::new();
    for _ in 0..8 {
        let new: Vec<_> = threads(process).into_iter().filter(|thread| !done.iter().any(|old| Arc::ptr_eq(old, thread))).collect();
        if new.is_empty() {
            break;
        }
        for thread in new {
            match thread.pause() {
                Ok(_) | Err(Status::THREAD_IS_TERMINATING) => done.push(thread),
                Err(status) => {
                    done.iter().for_each(|thread| { thread.resume(); });
                    return Err(status);
                }
            }
        }
    }
    if done.is_empty() { Err(Status::PROCESS_IS_TERMINATING) } else { Ok(()) }
}
pub fn resume(process: &Arc<Process>) {
    threads(process).iter().for_each(|thread| { thread.resume(); });
}
fn threads(process: &Arc<Process>) -> Vec<Arc<Thread>> {
    scheduler::seen().into_iter().map(|(thread, _)| thread).filter(|thread| Arc::ptr_eq(&thread.process, process)).collect()
}

/// Welche Prozesse benutzen diese Datei: offen, als Programm oder eingeblendet? Das Handle, mit dem jemand fragt, zählt nicht.
pub fn users(own: &Process, file: &File, asking: u64) -> Vec<u32> {
    let except = |id| if id == own.id { object::number(asking) } else { None };
    programs(own).into_iter().map(|(process, _)| process).filter(|process| {
        // Nacheinander, nie zwei Sperren zugleich
        let open = process.handles.lock().uses(file, except(process.id));
        let shown = process.space.lock().as_ref().is_some_and(|space| space.uses(file));
        open || shown || process.program.runs(file)
    }).map(|process| process.id).collect()
}
