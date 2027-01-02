// SPDX-License-Identifier: GPL-2.0-or-later
//! Absichtliche Abstürze. Nur mit dem Feature `selftest` im Kernel enthalten.
//! `run.py` wählt den Fall über QEMUs `fw_cfg`-Schnittstelle aus.
use crate::{acpi, console, desktop, interrupts, keyboard, mouse, memory::{self, frames, paging, pointer, PAGE}, port, println, random, screen,
    scheduler::{self, sleep_until, spawn, Event, Mutex, FOREVER, INTERACTIVE, NORMAL, REALTIME},
    sync::SpinLock, time::{self, SystemTime, MILLISECOND}};
use bootinfo::BootTime;
use alloc::{alloc::{alloc, dealloc}, boxed::Box, collections::BTreeMap, vec::Vec};
use alloc::sync::Arc;
use core::{sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, alloc::Layout, arch::asm, hint::black_box};

mod cores;
pub mod disk;
mod programs;
mod thirty_two;
mod windows;

/// Schaltet bei den Tests „altecpu“ und „zufall-alt“ alle Umgehungen für CPU-Fehler ein.
pub fn force_protection() -> bool {
    matches!(test_name(&mut [0; 16]), b"altecpu" | b"zufall-alt")
}

static READ_ONLY: u64 = 7;
static mut WRITABLE_CODE: [u8; 1] = [0xc3]; // ret

pub fn run() {
    let mut buffer = [0; 16];
    match test_name(&mut buffer) {
        b"" | b"normal" | b"normal-1" | b"tastatur-1" | b"fein" | b"fenster" | b"ps2maus" => {
            frames_stress();
            heap_stress();
            assert!(random::known_answer(), "Zufallszahlen falsch berechnet");
            memory::test_tidy();
            acpi::test();
            screen::test_crash();
            screen::test_scroll();
            mouse::test();
            crate::usb::test();
            crate::devices::test();
            crate::layouts::test();
            desktop::shortcuts::test();
            desktop::test();
        }
        b"nullzeiger" => unsafe {
            black_box((black_box(0usize) as *const u64).read_volatile());
        },
        b"hintertuer" => {
            let code = paging::translate(paging::kernel_roots().kernel, run as fn() as usize as u64 & !(PAGE - 1)).unwrap();
            unsafe { pointer(code).write_volatile(0xc3) }
        }
        b"altezuordnung" => {
            let code = paging::translate(paging::kernel_roots().kernel, run as fn() as usize as u64 & !(PAGE - 1)).unwrap();
            unsafe { (code as *mut u8).write_volatile(0xc3) }
        }
        b"seitedoppelt" => unsafe {
            let page = frames::allocate(0).unwrap();
            frames::free(page, 0);
            frames::free(page, 0);
        },
        b"heapdoppelt" => unsafe {
            let layout = Layout::new::<[u64; 4]>();
            let _keep = Box::new([1u64; 4]);
            // black_box: sonst streicht der Compiler die ungenutzten Aufrufe.
            let block = black_box(alloc(layout));
            dealloc(black_box(block), layout);
            dealloc(black_box(block), layout);
        },
        b"panic" => panic!("absichtlicher Test"),
        b"division" => unsafe {
            asm!("div {0:e}", in(reg) 0, inout("eax") 1 => _, inout("edx") 0 => _)
        },
        b"befehl" => unsafe { asm!("ud2") },
        b"speicher" => unsafe {
            black_box((0xffff_ffff_7000_0000 as *const u64).read_volatile());
        },
        b"schreibschutz" => unsafe {
            (core::ptr::addr_of!(READ_ONLY) as *mut u64).write_volatile(1)
        },
        b"codeschutz" => unsafe { (run as fn() as usize as *mut u8).write_volatile(0xc3) },
        b"datenausfuehren" => unsafe {
            let code: extern "sysv64" fn() =
                core::mem::transmute(core::ptr::addr_of_mut!(WRITABLE_CODE));
            code()
        },
        b"stapel" => {
            black_box(recurse(0));
        }
        b"panikthread" | b"bildkaputt" | b"zeitsteht" | b"zeitgenau" | b"zeitgenau-2" | b"fein-2" | b"fenster-2" | b"ps2maus-2" | b"leiste-2" | b"erkennen" | b"erkennen-1" | b"vorlage" | b"vorlage-1" | b"fruehtippen" | b"fruehtippen-1" | b"normal-2" | b"tastatur" | b"threadstapel" | b"schlafsperre" | b"programme" | b"datentraeger" | b"windows" | b"oberflaeche" | b"dateien" | b"dateien-2" | b"skripte" | b"dienste" | b"rechte" | b"pakete" | b"msi" | b"agenten" | b"freigaben" | b"freigaben-still" | b"verbinden" | b"schutz" | b"schutz-ausfall" | b"fremde" | b"fremde-2" | b"miteinander" | b"hintergrund" | b"ton" | b"laufzeiten" | b"laufzeiten-32" | b"groessen" | b"grafikkarte" | b"karte-3d" | b"anordnung" | b"anordnung-125" | b"anordnung-misch" | b"entsperren" | b"altecpu" | b"zufall" | b"zufall-alt" | b"smap" | b"smep" | b"kerne" | b"leiste" => {} // siehe with_threads
        _ => panic!("unbekannter Test"),
    }
}

#[inline(never)]
#[allow(unconditional_recursion)]
fn recurse(depth: u64) -> u64 {
    let block = black_box([depth; 32]);
    recurse(depth + 1) + block[3]
}

unsafe fn select(key: u16) {
    asm!("out dx, ax", in("dx") 0x510u16, in("ax") key, options(nomem, nostack));
}
unsafe fn next() -> u8 {
    let value;
    asm!("in al, dx", in("dx") 0x511u16, out("al") value, options(nomem, nostack));
    value
}

fn test_name(buffer: &mut [u8; 16]) -> &[u8] {
    unsafe {
        select(0x19); // Dateiliste
        let count = u32::from_be_bytes([next(), next(), next(), next()]).min(256);
        for _ in 0..count {
            let size = u32::from_be_bytes([next(), next(), next(), next()]) as usize;
            let key = u16::from_be_bytes([next(), next()]);
            next();
            next();
            let mut name = [0u8; 56];
            name.fill_with(|| next());
            if name.starts_with(b"opt/os/test\0") {
                let size = size.min(buffer.len());
                select(key);
                buffer[..size].fill_with(|| next());
                return &buffer[..size];
            }
        }
    }
    b""
}

const DATE: BootTime = BootTime { year: 2026, month: 1, day: 1, hour: 0, minute: 0, second: 0,
    nanosecond: 0, zone: 0, cycles: 0 };

pub struct Random(pub u64);
impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Holt und gibt zufällige Blöcke zurück. Jeder Block trägt seine eigene Nummer,
/// Überschneidungen fallen dadurch auf. Am Ende muss alles wieder frei sein.
fn frames_stress() {
    let mut random = Random(0x1234_5678_9abc_def1);
    let mut blocks: Vec<(u64, usize, u64)> = Vec::with_capacity(512);
    let before = frames::free_pages();
    let words = |address: u64, order: usize| unsafe {
        core::slice::from_raw_parts_mut(pointer(address).cast::<u64>(), 512 << order)
    };
    for number in 1..=5000 {
        if blocks.len() < 200 && random.below(5) < 3 {
            let order = [0, 0, 0, 1, 2, 3, 5, 9][random.below(8)];
            let Some(address) = frames::allocate(order) else { continue };
            assert!(address % (PAGE << order) == 0, "Block falsch ausgerichtet");
            let block = words(address, order);
            assert!(block.iter().all(|&w| w == 0), "Speicher war nicht geleert");
            block.fill(number);
            blocks.push((address, order, number));
        } else if !blocks.is_empty() {
            let (address, order, number) = blocks.swap_remove(random.below(blocks.len()));
            assert!(words(address, order).iter().all(|&w| w == number), "Blöcke überschneiden sich");
            unsafe { frames::free(address, order) };
        }
    }
    for (address, order, number) in blocks.drain(..) {
        assert!(words(address, order).iter().all(|&w| w == number), "Blöcke überschneiden sich");
        unsafe { frames::free(address, order) };
    }
    assert!(frames::free_pages() == before, "Seiten gingen verloren");

    // Alles vergeben, bis nichts mehr da ist, und vollständig zurückgeben.
    let mut chain = 0;
    while let Some(page) = frames::allocate(0) {
        unsafe { pointer(page).cast::<u64>().write(chain) };
        chain = page;
    }
    assert!(frames::free_pages() == 0, "Speicher nicht vollständig nutzbar");
    while chain != 0 {
        let next = unsafe { pointer(chain).cast::<u64>().read() };
        unsafe { frames::free(chain, 0) };
        chain = next;
    }
    assert!(frames::free_pages() == before, "Seiten gingen verloren");
    assert!(frames::allocate(9).map(|b| unsafe { frames::free(b, 9) }).is_some(),
        "Blöcke verschmelzen nicht");
    println!("Test Seiten: OK");
}

/// Freie Seiten, sobald sich nichts mehr ändert. Andere Kerne räumen beendete Threads womöglich gerade noch weg.
fn settled() -> usize {
    crate::events::forget();
    let (mut last, mut same) = (0, 0);
    while interrupts::core_count() > 1 && same < 5 {
        scheduler::clean_up();
        sleep_until(soon(1));
        let now = frames::free_pages();
        same = if now == last { same + 1 } else { 0 };
        last = now;
    }
    frames::free_pages()
}

fn heap_stress() {
    let mut random = Random(0xfeed_beef_1234_5677);
    let work = |random: &mut Random| {
        let mut map: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        for _ in 0..20_000 {
            let key = random.below(500);
            if let Some(old) = map.remove(&key) {
                assert!(old.iter().all(|&b| b == key as u8), "Heap-Daten beschädigt");
            } else {
                let limit = [32, 200, 1500, 9000][random.below(4)];
                let size = 1 + random.below(limit);
                map.insert(key, alloc::vec![key as u8; size]);
            }
        }
        assert!(map.iter().all(|(&k, v)| v.iter().all(|&b| b == k as u8)), "Heap-Daten beschädigt");
    };
    // Der erste Lauf darf pro Größe eine Seite behalten, danach muss es stabil sein.
    work(&mut random);
    let before = frames::free_pages();
    work(&mut random);
    let after = frames::free_pages();
    assert!(before.abs_diff(after) <= 7, "Heap verliert Speicher: {before} zu {after}");
    println!("Test Heap: OK");
}

fn clock(timer_port: u16) {
    let date = |year, month, day| {
        SystemTime::from_parts([year, month, day, 0, 0, 0])
    };
    // Hardware-Uhr, Zeitzone der Firmware und was daraus wird. Umgestellt wird um 1 Uhr UTC.
    // Die Stunde, die es nicht gibt, und die doppelte zählen als Sommerzeit, so gemessen an `TzSpecificLocalTimeToSystemTime`.
    for (month, day, hour, zone, utc) in [(12, 22, 13, 2047, 12), (7, 1, 13, 2047, 11), (7, 1, 13, 0, 11), (7, 1, 13, -60, 12),
        (3, 29, 1, 2047, 0), (3, 29, 2, 2047, 0), (3, 29, 3, 2047, 1), (10, 25, 1, 2047, 23), (10, 25, 2, 2047, 0),
        (10, 25, 3, 2047, 2)] {
        let time = SystemTime::from_date(&BootTime { year: 2026, month, day, hour, minute: 30, second: 0, nanosecond: 0,
            zone, cycles: 0 });
        assert!(time.parts()[3] == utc, "Ortszeit falsch umgerechnet: {day}.{month}. {hour} Uhr zu {time}");
    }
    assert!(alloc::format!("{}", SystemTime(date(2026, 7, 1).0).local()) == "01.07.2026 02:00:00", "Sommerzeit falsch");
    // Eine unsinnige Zeit, etwa aus der Registry eines Programms, darf hier nichts anhalten.
    assert!(SystemTime(u64::MAX).local().parts()[0] > 9999, "Sehr späte Zeit falsch");
    // Bekannter Abstand zwischen Windows- und Unix-Zeitrechnung.
    assert!(date(1970, 1, 1).0 == 116_444_736_000_000_000, "Datum falsch umgerechnet");
    assert!(date(1601, 1, 1).0 == 0, "Datum falsch umgerechnet");
    let day = 24 * 3600 * 10_000_000;
    for (year, days) in [(2024, 2), (2026, 1), (2100, 1), (2000, 2)] {
        assert!(date(year, 3, 1).0 - date(year, 2, 28).0 == days * day, "Schaltjahr falsch");
    }
    for (time, text) in [
        (date(2024, 2, 29), "29.02.2024 00:00:00"),
        (SystemTime(date(2027, 1, 1).0 - 1), "31.12.2026 23:59:59"),
        (date(2000, 3, 1), "01.03.2000 00:00:00"),
    ] {
        assert!(alloc::format!("{time}") == text, "Datum falsch angezeigt: {time}");
    }

    time::test();
    let acpi = || unsafe { port::read32(timer_port) } & 0xff_ffff;
    // Beide Uhren im selben Augenblick lesen: Kommt ein anderer Thread dazwischen, gilt der Versuch nicht.
    let both = || loop {
        let (before, reference, after) = (time::now(), acpi(), time::now());
        if after - before < MILLISECOND / 5 {
            return (before, reference);
        }
    };
    // Was das Ereignisprotokoll zu sagen hat und das erste Bild, kommt vorher. Beides gehört nicht zur Uhr und hielte diesen Thread auf.
    crate::events::save();
    desktop::wait_drawn();
    let (from, reference) = both();
    for _ in 0..20 {
        let deadline = time::now() + 10 * MILLISECOND;
        sleep_until(deadline);
        assert!(time::now() >= deadline, "Zu früh aufgewacht");
    }
    let (to, reference_to) = both();
    let passed = (to - from) / 1000;
    let reference = u64::from(reference_to.wrapping_sub(reference) & 0xff_ffff) * 1_000_000 / 3_579_545;
    assert!(passed.abs_diff(reference) < reference / 50,
        "Uhr geht falsch: {passed} statt {reference} us");
    assert!(passed < 1_000_000, "Zeitgeber weckt viel zu spät: {passed} us");
    println!("Test Uhr: OK (20 x 10 ms: {} ms)", passed / 1000);
}

/// Tests, die laufende Threads brauchen.
pub fn with_threads(timer_port: u16) {
    match test_name(&mut [0; 16]) {
        b"threadstapel" => {
            spawn("Test", NORMAL, || {
                black_box(recurse(0));
            }).unwrap().join();
        }
        // Nach der Meldung darf niemand mehr weiterlaufen, auch wenn das Zeichnen dauert.
        b"panikthread" => {
            for _ in 0..3 {
                spawn("Schreiber", NORMAL + 4, || loop {
                    println!("läuft");
                    sleep_until(soon(1));
                }).unwrap();
            }
            sleep_until(soon(30));
            spawn("Test", NORMAL, || panic!("mitten im Betrieb")).unwrap().join();
        }
        // Die Meldung muss trotzdem auf der seriellen Schnittstelle ankommen.
        b"bildkaputt" => {
            console::move_screen(0xffff_ffff_7000_0000);
            panic!("ohne Bildschirm");
        }
        b"zeitsteht" => unsafe { time::init(0x80, &DATE) },
        b"schlafsperre" => {
            static LOCK: SpinLock<()> = SpinLock::new(());
            let _guard = LOCK.lock();
            sleep_until(time::now() + MILLISECOND);
        }
        b"programme" | b"altecpu" => return programs::run(),
        b"zufall" | b"zufall-alt" => return programs::random(),
        b"kerne" => return cores::run(),
        b"leiste" => {
            desktop::test_moves();
            desktop::news::test(None);
            return desktop::start::test::run(None);
        }
        b"leiste-2" => {
            crate::sound::test();
            crate::alarm::test();
            desktop::sound::test();
            desktop::pill::test(None);
            desktop::pins::test();
            desktop::care::test();
            return desktop::control::test(None);
        }
        b"datentraeger" => return disk::run(),
        b"windows" => return windows::run_own(),
        b"oberflaeche" => return windows::surface(),
        b"dateien" => return windows::files(),
        b"dateien-2" => return windows::files_more(),
        b"skripte" => return windows::scripts(),
        b"dienste" => return windows::services(),
        b"rechte" => return windows::permits(),
        b"pakete" => return crate::packages::test(),
        b"msi" => return windows::installer(),
        b"agenten" => return windows::agents(),
        b"freigaben" => return windows::shares("freigaben"),
        b"freigaben-still" => return windows::shares("freigaben-still"),
        b"verbinden" => return windows::connecting(),
        b"schutz" => return crate::shield::test::run_all(),
        b"schutz-ausfall" => return crate::shield::test::run_trouble(),
        b"fremde" => return windows::foreign(),
        b"fremde-2" => return windows::foreign_more(),
        b"miteinander" => return windows::together(),
        b"hintergrund" => return windows::wallpaper(),
        b"ton" => return windows::sound(),
        b"laufzeiten" => return windows::runtimes(),
        b"laufzeiten-32" => return windows::runtimes_32(),
        b"groessen" => return windows::scaled(),
        b"grafikkarte" => return windows::card(),
        b"karte-3d" => {
            crate::virtio::gpu::test::run();
            return desktop::card::test();
        }
        b"anordnung" => return desktop::test_sides(100),
        b"anordnung-125" => return desktop::test_sides(125),
        b"anordnung-misch" => return desktop::test_mixed(),
        b"entsperren" => return desktop::passage::test(),
        b"smap" => programs::break_barrier(false),
        b"smep" => programs::break_barrier(true),
        _ => {}
    }
    // „-2“: Der zweite Teil läuft in einer eigenen VM, sonst dauert einer davon zu lange.
    let mut buffer = [0; 16];
    let name = test_name(&mut buffer);
    let slow = name.starts_with(b"fein") || name.starts_with(b"zeitgenau");
    // Hier wird danach noch getippt und geklickt, deshalb steht der erste Teil allein.
    let typed = matches!(name, b"erkennen" | b"vorlage" | b"fruehtippen" | b"tastatur");
    let split = slow || name.ends_with(b"-1") || name.starts_with(b"fenster") || name.starts_with(b"ps2maus");
    if !name.ends_with(b"-2") && !typed {
        first_part(timer_port, name, slow);
    }
    if !split || name.ends_with(b"-2") {
        second_part(slow);
    }
}
fn first_part(timer_port: u16, name: &[u8], slow: bool) {
    clock(timer_port);
    threads();
    // Mit genauer Uhr läuft die VM viel langsamer. Dort zählt die Zeit, zufällig gezeichnet wird in den anderen Läufen.
    desktop::test_windows(match name {
        b"zeitgenau" => 8,
        // Jede Runde vergleicht hier 2,25-mal so viele Punkte.
        b"fein" => 16,
        _ => 42,
    });
    desktop::test_fields();
    desktop::test_far();
    desktop::test_pause();
    // Aus denselben Gründen zeichnen diese beiden jedes Mal nur eine zufällige Hälfte der Ansichten, alle anderen Läufe zeichnen alle.
    // Startmenü, Pille und Kontrollzentrum prüfen alle Lagen und Größen in „leiste“ und „leiste-2“, die anderen jedes Mal eine zufällige.
    desktop::lock::test(slow.then(|| crate::random::next() as u32 & 1));
}
fn second_part(slow: bool) {
    desktop::shows::test(slow.then(|| crate::random::next() as u32));
    desktop::rights::test();
    desktop::energy::test();
    crate::clipboard::test();
    desktop::test_bar();
    desktop::popup::test();
    desktop::run::test();
    desktop::news::test(Some(crate::random::next() as usize));
    desktop::pill::test(Some(crate::random::next() as usize));
    desktop::control::test(Some(crate::random::next() as usize));
    desktop::start::test::run(Some(crate::random::next() as usize));
    crate::shell::test();
}

/// Erst danach laufen Programme, von denen kein Test weiß. Sie rechnen, und davor wird der Scheduler gemessen.
pub static MEASURED: Event = Event::new(true);

fn busy_until(end: u64) {
    while time::now() < end {
        core::hint::spin_loop();
    }
}
/// Rechnet so lange, wie die CPU wirklich da ist. Hält der Rechner darunter die VM an, zählt die Lücke kaum mit,
/// sonst wäre die Zeit um, ohne dass der Planer einmal an der Reihe war.
fn busy_for(duration: u64) {
    let (mut worked, mut last) = (0, time::now());
    while worked < duration {
        core::hint::spin_loop();
        let now = time::now();
        worked += (now - last).min(MILLISECOND);
        last = now;
    }
}
fn soon(milliseconds: u64) -> u64 {
    time::now() + milliseconds * MILLISECOND
}

fn threads() {
    // Interrupts ohne eigenen Eintrag werden gezählt und stören sonst nicht.
    unsafe { asm!("int 0x50", "int 0xe7", "int 0xfd") };
    assert!(interrupts::UNEXPECTED_COUNT.load(Relaxed) >= 3, "Interrupt fehlt");
    // Der Desktop holt sich seine Tasten aus demselben Puffer und nähme der Prüfung sonst welche weg.
    crate::desktop::paused(keyboard::test_overflow);
    keyboard::test_layouts();

    // Zwei Sperren: Nach der ersten Freigabe gilt die davon geerbte Priorität nicht mehr.
    let (first, second) = (Arc::new(Mutex::new(())), Arc::new(Mutex::new(())));
    let other = second.clone();
    spawn("Halter", 2, move || {
        let _first = first.lock();
        let guard = second.lock();
        spawn("Wichtig", 14, move || drop(other.lock())).unwrap();
        let ran = Arc::new(AtomicBool::new(false));
        let check = |priority, expected: bool| {
            let flag = ran.clone();
            flag.store(false, Relaxed);
            let handle = spawn("Mittel", priority, move || flag.store(true, Relaxed)).unwrap();
            assert!(ran.load(Relaxed) == expected, "Geerbte Priorität falsch");
            handle
        };
        let waiting = check(12, false); // wir haben gerade 14
        drop(guard);
        check(12, true).join();
        waiting.join();
    }).unwrap().join();

    // Zwei Threads, die nie freiwillig abgeben, müssen sich die CPU gerecht teilen. Gemessen wird, wie lange jede Zeitscheibe dauert, und
    // es gilt die mittlere. Durchläufe zu zählen, wäre falsch: Wie viele in dieselbe Zeit passen, hängt davon ab, was der PC sonst noch rechnet.
    // Oft hält er die ganze VM für 15 ms an, manchmal immer in den Scheiben desselben Threads. Solche Lücken mitten in einer Scheibe zählen
    // nicht, der Scheduler kann nichts dafür.
    const GAP: u64 = MILLISECOND;
    let slices = Arc::new([const { [const { AtomicU64::new(0) }; 128] }; 2]);
    let last = Arc::new(core::sync::atomic::AtomicUsize::new(2));
    let end = soon(400);
    let handles = [0, 1].map(|i| {
        let (slices, last) = (slices.clone(), last.clone());
        spawn("Zähler", NORMAL, move || {
            let (mut turn, mut before) = (0, time::now());
            loop {
                let now = time::now();
                if now >= end {
                    break;
                }
                if last.swap(i, Relaxed) == 1 - i {
                    turn = (turn + 1).min(127);
                } else if now - before < GAP {
                    slices[i][turn].fetch_add(now - before, Relaxed);
                }
                before = now;
            }
        }).unwrap()
    });
    handles.into_iter().for_each(|h| h.join());
    let [(turns, a), (other_turns, b)] = [0, 1].map(|i| {
        let mut work: Vec<u64> = slices[i].iter().map(|time| time.load(Relaxed)).filter(|&time| time > 0).collect();
        work.sort_unstable();
        (work.len(), work.get(work.len() / 2).copied().unwrap_or(0))
    });
    assert!(turns.min(other_turns) >= 5 && turns.abs_diff(other_turns) <= 1, "Zu wenige Wechsel: {turns} und {other_turns}");
    assert!(a.min(b) * 3 > a.max(b) * 2, "CPU ungerecht verteilt: {a} und {b} ns in {turns} Zeitscheiben");

    // Wer dauernd kurz verdrängt wird, bekommt neben zwei anderen trotzdem seinen Anteil. Gerecht wäre ein Drittel. Müsste er sich jedes Mal
    // hinten anstellen, wäre es nur ein Zwanzigstel.
    let end = soon(300);
    let hogs = [0, 1].map(|_| spawn("Rechner", NORMAL, move || busy_until(end)).unwrap());
    let (ring, share) = (Arc::new(Event::new(false)), Arc::new(AtomicU64::new(0)));
    let (bell, own) = (ring.clone(), share.clone());
    let helper = spawn("Fenster", INTERACTIVE, move || while bell.wait(end) {}).unwrap();
    spawn("Verdrängter", NORMAL, move || while time::now() < end {
        let before = scheduler::own_runtime();
        while time::now() < end && scheduler::own_runtime() - before < MILLISECOND {
            core::hint::spin_loop();
        }
        ring.signal();
        own.store(scheduler::own_runtime(), Relaxed);
    }).unwrap().join();
    hogs.into_iter().chain([helper]).for_each(|handle| handle.join());
    let share = share.load(Relaxed) / MILLISECOND;
    assert!(share >= 60, "Verdrängter kommt zu kurz: {share} von 300 ms");

    // Ein Echtzeit-Thread unterbricht normale Arbeit pünktlich.
    let end = soon(300);
    let work = spawn("Arbeit", NORMAL, move || busy_until(end)).unwrap();
    let late = Arc::new(AtomicU64::new(0));
    let worst = late.clone();
    spawn("Audio", REALTIME, move || for _ in 0..10 {
        let deadline = soon(5);
        sleep_until(deadline);
        worst.fetch_max(time::now() - deadline, Relaxed);
    }).unwrap().join();
    assert!(time::now() < end, "Echtzeit wurde von normaler Arbeit aufgehalten");
    work.join();
    println!("Test Echtzeit: OK (höchstens {} us zu spät)", late.load(Relaxed) / 1000);

    // Sperre: Auch bei Wechseln mitten im geschützten Bereich geht nichts verloren.
    let total = Arc::new(Mutex::new(0u32));
    let handles = [(); 4].map(|_| {
        let total = total.clone();
        spawn("Sperre", NORMAL, move || for i in 0..200 {
            let mut total = total.lock();
            let old = *total;
            if i % 50 == 0 {
                sleep_until(soon(1));
            }
            *total = old + 1;
        }).unwrap()
    });
    handles.into_iter().for_each(|h| h.join());
    assert!(*total.lock() == 800, "Sperre hält nicht dicht");

    // Prioritätsvererbung: Der mittlere Thread darf den wichtigen nicht aufhalten.
    let shared = Arc::new(Mutex::new(()));
    let (taken, medium_done) = (Arc::new(Event::new(true)), Arc::new(AtomicBool::new(false)));
    let (lock, signal) = (shared.clone(), taken.clone());
    let low = spawn("Niedrig", 2, move || {
        let _guard = lock.lock();
        signal.signal();
        let mut work = 0u64;
        for i in 0..3_000_000 {
            work = black_box(work + i);
        }
    }).unwrap();
    taken.wait(FOREVER);
    let done = medium_done.clone();
    let end = soon(250);
    spawn("Mittel", 12, move || {
        let high = spawn("Hoch", 14, move || {
            let _guard = shared.lock();
            assert!(!medium_done.load(Relaxed), "Prioritätsumkehr: Wichtiger Thread musste warten");
        }).unwrap();
        busy_until(end);
        done.store(true, Relaxed);
        high.join();
    }).unwrap().join();
    low.join();

    // Wer eine umkämpfte Sperre hält und darin oft kurz wartet, etwa auf den Datenträger, kommt trotz Dauerlast voran.
    // Auch wenn der Wartende selbst unwichtig ist, sonst hielte ein einziges Programm alle anderen auf.
    let shared = Arc::new(Mutex::new(()));
    let (taken, end) = (Arc::new(Event::new(true)), soon(1500));
    let (lock, signal) = (shared.clone(), taken.clone());
    let low = spawn("Schreiber", 5, move || {
        let _guard = lock.lock();
        signal.signal();
        for _ in 0..20 {
            sleep_until(soon(1));
        }
    }).unwrap();
    taken.wait(FOREVER);
    let waiting = spawn("Wartender", 5, move || {
        drop(shared.lock());
        assert!(time::now() < end, "Umkämpfte Sperre kommt gegen Dauerlast nicht voran");
    }).unwrap();
    // Erst wenn der Wartende wirklich wartet, beginnt die Last.
    sleep_until(soon(3));
    let busy = spawn("Dauerlast", NORMAL, move || busy_until(end)).unwrap();
    waiting.join();
    low.join();
    busy.join();

    crate::pipe::test_signals();

    // Unwichtige Threads verhungern nicht.
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let busy = spawn("Dauerlast", 12, || busy_for(900 * MILLISECOND)).unwrap();
    let low = spawn("Unwichtig", 1, move || flag.store(true, Relaxed)).unwrap();
    busy.join();
    assert!(ran.load(Relaxed), "Unwichtiger Thread ist verhungert");
    low.join();

    // Echtzeit geben sie aber nie auf.
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    spawn("Echtzeit", REALTIME, move || {
        let started = flag.clone();
        let low = spawn("Unwichtig", 1, move || started.store(true, Relaxed)).unwrap();
        busy_until(soon(400));
        assert!(!flag.load(Relaxed), "Echtzeit wurde von unwichtigem Thread unterbrochen");
        low.join();
    }).unwrap().join();

    // Ereignisse
    let event = Event::new(false);
    assert!(!event.wait(soon(5)), "Ereignis ohne Signal");
    event.signal();
    assert!(event.wait(soon(5)) && !event.wait(soon(5)), "Signal gilt nicht genau einmal");

    // Viele Threads: Am Ende muss der Speicher wieder frei sein.
    let round = || for _ in 0..10 {
        let handles: Vec<_> = (0..50).map(|i| {
            spawn("Kurz", 1 + i % 12, move || sleep_until(soon(u64::from(i % 3)))).unwrap()
        }).collect();
        handles.into_iter().for_each(|h| h.join());
        sleep_until(soon(2)); // der Leerlauf räumt auf
    };
    round();
    // Endet währenddessen gerade der Zeitabgleich, passt es einmal nicht. Wer wirklich verliert, verliert jedes Mal.
    let balanced = (0..3).any(|_| {
        let before = frames::free_pages();
        round();
        // Auf einem ausgelasteten Rechner kommt der Leerlauf später dran. Was wirklich verloren ist, kommt nie wieder.
        let deadline = soon(2000);
        while before.abs_diff(frames::free_pages()) > 7 && time::now() < deadline {
            sleep_until(soon(2));
        }
        let after = frames::free_pages();
        if before.abs_diff(after) > 7 {
            println!("Speicher vor und nach den Threads: {before} zu {after}");
        }
        before.abs_diff(after) <= 7
    });
    assert!(balanced, "Threads verlieren Speicher");

    // Dauer eines Wechsels: zwei Threads wecken sich gegenseitig.
    const ROUNDS: u64 = 2000;
    let (ping, pong) = (Arc::new(Event::new(false)), Arc::new(Event::new(false)));
    let (theirs, ours) = (ping.clone(), pong.clone());
    let partner = spawn("Partner", scheduler::INTERACTIVE, move || for _ in 0..ROUNDS {
        theirs.wait(FOREVER);
        ours.signal();
    }).unwrap();
    let start = time::now();
    for _ in 0..ROUNDS {
        ping.signal();
        pong.wait(FOREVER);
    }
    println!("Threadwechsel: {} ns", (time::now() - start) / (2 * ROUNDS));
    partner.join();
    println!("Test Threads: OK");
}
