// SPDX-License-Identifier: GPL-2.0-or-later
//! Tests mit echten Programmen: Jedes darf nur sich selbst schaden.
use super::{settled, disk::open, soon, test_name};
use crate::{cpu, desktop, fat, interrupts, memory::{frames, kept, paging::{self, Rights}, pointer, section::Section, space::{Reach, Space}, stacks::Stack, PAGE},
    pe, println, process::Process, scheduler::{sleep_until, spawn, NORMAL}, security::Token, syscall,
    time::{self, MILLISECOND}};
use alloc::{format, sync::Arc, vec::Vec};
use core::sync::atomic::Ordering::Relaxed;
use nt::{access::{FILE_READ_DATA, FILE_WRITE_DATA, SYNCHRONIZE}, number::*, Status, SYSCALLS};

/// Greift das System auf alle erdenklichen Arten an, siehe `programs/src/bin/angriff.rs`.
/// Eingebaut, damit es auch ohne Datenträger da ist.
const ATTACK: &[u8] = include_bytes!(env!("PROGRAM_ANGRIFF"));

pub fn start(arguments: &str) -> Arc<Process> {
    Process::start("angriff", &ATTACK, arguments, Token::user())
        .unwrap_or_else(|status| panic!("{arguments} startet nicht: {}", status.text()))
}
pub fn expect(arguments: &str, expected: Status) {
    let process = start(arguments);
    assert!(process.finished.wait(soon(20_000)), "{arguments} hängt");
    let status = process.status();
    assert!(status == expected, "{arguments}: 0x{:x} statt 0x{:x}", status.0, expected.0);
}

/// Absichtlicher Zugriff des Kernels auf Programmspeicher.
pub fn break_barrier(execute: bool) {
    let mut space = Space::new().unwrap();
    let rights = if execute { Rights::Execute } else { Rights::Write };
    space.reserve_at(0x10_0000, 4096).unwrap();
    space.commit(0x10_0000, 0x10_1000, rights).unwrap();
    space.write(0x10_0000, &[0xc3]).unwrap();
    unsafe {
        interrupts::set_roots(space.roots());
        if execute {
            let code: extern "sysv64" fn() = core::mem::transmute(0x10_0000u64);
            code();
        } else {
            core::hint::black_box((0x10_0000 as *const u64).read_volatile());
        }
    }
}

pub fn run() {
    let modern = test_name(&mut [0; 16]) == b"programme";
    assert!(cpu::isolate_kernel() != modern, "Meltdown-Schutz falsch gewählt");
    match cpu::test() {
        Some(()) => println!("Test SSBD: OK"),
        None => println!("Test SSBD: diese CPU braucht oder kann es nicht"),
    }
    if cpu::isolate_kernel() {
        let space = Space::new().unwrap();
        let (visible, expected) = paging::visible_kernel_pages(space.roots());
        // Jeder weitere Kern braucht eigene für Stapel und Tabellen.
        assert!(visible == expected && visible - crate::cores::entry_bytes() / PAGE < 40, "Programme sehen {visible} Kernel-Seiten");
        println!("Test Meltdown-Schutz: OK ({visible} Seiten sichtbar)");
    }

    let file = open(r"C:\Programme\hallo.exe").ok().unwrap();
    let process = Process::start("hallo", &file, "Grüße 1 2", Token::user()).ok().unwrap();
    assert!(process.finished.wait(soon(5000)) && process.status() == Status::SUCCESS);
    // Viel größer, als der Heap am Stück hergibt
    let file = open(r"C:\Test\gross.exe").ok().unwrap();
    assert!(file.size() > 9 << 20);
    let process = Process::start("gross", &file, "", Token::user()).ok().unwrap();
    assert!(process.finished.wait(soon(5000)) && process.status() == Status::SUCCESS);
    use Status as S;
    for (name, status) in [
        ("kernel-lesen", S::ACCESS_VIOLATION),
        ("kernel-schreiben", S::ACCESS_VIOLATION),
        ("kernel-springen", S::ACCESS_VIOLATION),
        ("kein-kanonisch", S::ACCESS_VIOLATION),
        ("code-schreiben", S::ACCESS_VIOLATION),
        ("stapel-ausfuehren", S::ACCESS_VIOLATION),
        ("nullzeiger", S::ACCESS_VIOLATION),
        ("stapel", S::STACK_OVERFLOW),
        ("cli", S::PRIVILEGED_INSTRUCTION),
        ("hlt", S::PRIVILEGED_INSTRUCTION),
        ("cr3", S::PRIVILEGED_INSTRUCTION),
        ("port", S::PRIVILEGED_INSTRUCTION),
        ("msr", S::PRIVILEGED_INSTRUCTION),
        ("swapgs", S::PRIVILEGED_INSTRUCTION),
        ("sysret", S::ACCESS_VIOLATION),
        ("interrupt", S::ACCESS_VIOLATION),
        ("geraet", S::ACCESS_VIOLATION),
        ("int3", S::BREAKPOINT),
        ("schnellende", S::STACK_BUFFER_OVERRUN),
        ("einzelschritt", S::SINGLE_STEP),
        ("division", S::INTEGER_DIVIDE_BY_ZERO),
        ("befehl", S::ILLEGAL_INSTRUCTION),
        ("richtung", S::ILLEGAL_INSTRUCTION),
        ("avx", if cpu::has_wide() { S::SUCCESS } else { S::ILLEGAL_INSTRUCTION }),
        ("ausrichtung", S::SUCCESS),
        ("ausgang 1234", S(1234)),
        ("pruefen", S::SUCCESS),
        ("flaggen", S::SUCCESS),
        ("threads", S(77)),
        ("dienste", S::SUCCESS),
        ("teilen", S::SUCCESS),
        ("alleine", S(5)),
        ("tempo", S::SUCCESS),
    ] {
        expect(name, status);
    }
    if modern {
        expect("sgdt", S::PRIVILEGED_INSTRUCTION);
    }
    println!("Test Grenzen: OK");
    super::thirty_two::run();

    // Gleichzeitig laufende Programme sehen nichts voneinander.
    let processes: Vec<_> = (1..=4).map(|i| start(&format!("rechner {i}"))).collect();
    for process in processes {
        assert!(process.finished.wait(soon(20_000)) && process.status() == Status::SUCCESS);
    }
    // Auch nicht an derselben Adresse.
    let processes: Vec<_> = (1..=4).map(|i| start(&format!("gleiche-adresse {i}"))).collect();
    for process in processes {
        assert!(process.finished.wait(soon(20_000)) && process.status() == Status::SUCCESS);
    }
    println!("Test Trennung: OK");
    println!("Test AVX: {}", if cpu::has_wide() { "OK" } else { "diese CPU kann es nicht" });

    let process = Process::start("angriff", &ATTACK, "echtzeit", Token::system()).ok().unwrap();
    assert!(process.finished.wait(soon(5000)) && process.status() == Status::SUCCESS);

    // Was ein Administrator benennt, bekommt ein gewöhnliches Programm nicht.
    let holder = Process::start("angriff", &ATTACK, "namen-halten", Token::admin()).ok().unwrap();
    sleep_until(soon(50));
    expect("namen-fremd 0", S::SUCCESS);
    holder.terminate(Status(9));
    assert!(holder.finished.wait(soon(5000)));
    drop(holder);
    expect("namen-fremd 1", S::SUCCESS);

    broken_files();
    // Nebenher holt sich der Fenster-Thread für ein neues Bild kurz rund 30 Seiten, etwa wenn die Uhr eine Minute
    // weiterspringt oder eine Mitteilung sich bewegt. Solange eine Runde misst, zeichnet deshalb niemand. Sie muss genau
    // aufgehen. Ginge etwas verloren, fiele es in jeder auf.
    kept_libraries();
    large_libraries();
    kept_places();
    let failed: Vec<_> = (0..3).map_while(|_| {
        settled(); // Was schon zu Ende ist, geht vorher weg. Danach kommt niemand mehr an den Schreibtisch.
        desktop::hold(address_space).err()
    }).collect();
    assert!(failed.len() < 3, "Adressräume: {failed:?}");
    println!("Test Adressräume: OK");

    // Weder viele unwichtige noch ständig schreibende wichtige Threads dürfen andere
    // aussperren. Sonst ließe sich das Programm nicht einmal mehr beenden.
    for (name, limit) in [("draengeln", 200), ("reden", 2000)] {
        let process = start(name);
        let (begin, mut rounds) = (time::now(), 0);
        while rounds < 3 || time::now() < begin + 600 * MILLISECOND {
            let before = time::now();
            sleep_until(soon(5));
            println!();
            let passed = (time::now() - before) / MILLISECOND;
            assert!(passed < limit, "{name}: {passed} ms ausgesperrt");
            rounds += 1;
        }
        assert!(process.status() == Status::PENDING, "{name} lief nicht");
        process.terminate(Status(9));
        assert!(process.finished.wait(soon(5000)));
    }
    println!("Test Gerechtigkeit: OK");

    // Ein Programm hält allen Speicher fest, der Kernel hat trotzdem noch welchen.
    let greedy = start("speicher-halten");
    let deadline = soon(10_000);
    while frames::user_pages() >= 64 && time::now() < deadline {
        sleep_until(soon(5));
    }
    sleep_until(soon(20));
    assert!(frames::user_pages() < 64 && frames::free_pages() > 1500, "Keine Reserve");
    spawn("Reserve", NORMAL, || {}).expect("Kernel hat keinen Speicher mehr").join();
    let stacks: Vec<_> = core::iter::from_fn(|| Stack::new(true)).collect();
    assert!(frames::free_pages() > 1500, "Stapel für Programme aus der Reserve");
    assert!(Stack::new(false).is_some());
    drop(stacks);
    greedy.terminate(Status(9));
    assert!(greedy.finished.wait(soon(5000)));
    println!("Test Reserve: OK");

    windows();

    // Danach muss aller Speicher zurück sein.
    every_state();
    let before = settled();
    every_state();
    let after = settled();
    assert!(before.abs_diff(after) <= 16, "Programme verlieren Speicher: {before} zu {after}");
    println!("Test Aufräumen: OK");
    println!("Test Programme: OK");
}

/// Beendet Programme in jedem Zustand.
fn every_state() {
    for name in ["ewig", "warten", "viele"] {
        let process = start(name);
        sleep_until(soon(5));
        assert!(process.status() == Status::PENDING, "{name} lief nicht");
        process.terminate(Status(9));
        assert!(process.finished.wait(soon(5000)), "{name} lässt sich nicht beenden");
        assert!(process.status() == Status(9));
    }
    for name in ["netzflut", "speicher", "handles", "thread-flut", "teilen"] {
        expect(name, Status::SUCCESS);
    }
    for _ in 0..50 {
        expect("ausgang 0", Status::SUCCESS);
    }
    sleep_until(soon(20)); // der Leerlauf räumt auf
}

/// Zufällige Aufrufe. Was aus den Programmen wird, ist egal, der Kernel muss leben. Ein eigener Lauf, damit er Luft zur Zeitgrenze hat.
pub fn random() {
    let modern = test_name(&mut [0; 16]) == b"zufall";
    assert!(cpu::isolate_kernel() != modern, "Meltdown-Schutz falsch gewählt");
    every_state(); // füllt die Vorräte, sonst sähe es nach verlorenem Speicher aus
    // Was vom Datenträger gemerkt ist, wächst mit jeder Runde bis zu seiner Grenze und ist nicht verloren.
    let unused = || frames::free_pages() + crate::fat::remembered_pages();
    settled();
    let before = unused();
    let count = |number: u32| [0, 1].map(|i| syscall::COUNT[number as usize][i].load(Relaxed));
    let first: Vec<_> = (0..=SYSCALLS).map(count).collect();
    // Beenden den Aufrufer, oder die Ausgabe ist zu, weil sie das Protokoll füllen würde. Firewall, Uhr, Konten und KI-Agenten ändern nur die Einstellungen (und nur sie sehen die Bilder), Geräte nur das Admin Center,
    // für eine Freigabe im Netz braucht es einen Server (siehe `freigaben`), für den Virenschutz arbeitet nur sein Dienst, ein Paket fragt erst den Benutzer, das Ereignisprotokoll leert nur ein Administrator,
    // Fenster und Dateien zieht nur, wer die Maustaste gedrückt hält, wer sich anhält, kommt nicht weiter, abmelden soll hier niemanden etwas,
    // die Konsole liest nur, wer an ihr sitzt (ihre Einstellungen prüft `angriff` gezielt), den Schreibtisch zeichnet nur, wen der Kernel dafür gestartet hat, und aufnehmen darf ihn nur das Bildschirmfoto.
    let ends = |number| [NtTerminateProcess, NtTerminateThread, NtWriteFile, NtRaiseException, NyuChangeFirewall, NyuOrderFirewall, NyuChangeClock, NyuChangeDevice, NyuChangeLayout, NyuChangeShortcut, NyuShieldWork, NyuChangeShield,
        NyuChangeAccount, NyuChangePackage, NyuChangeShare, NyuChangeAgent, NyuDragWindow, NyuQueryDrop, NyuDropFiles, NyuEndSession, NyuClearEvents, NtSuspendProcess,
        NyuReadConsole, NyuControlConsole, NyuConsoleKeys, NyuSetConsoleTitle, NyuOpenConsole, NtSetVolumeInformationFile, NyuBackdrop, NyuSetCarried, NyuSetFace, NyuQueryFace, NyuCapture].contains(&number);
    // Wie oft jeder Aufruf gelang und scheiterte
    let done = || (0..SYSCALLS).map(|number| {
        let ([worked, failed], first) = (count(number), first[number as usize]);
        (number, worked - first[0], failed - first[1])
    });
    let least = || done().filter(|&(number, ..)| !ends(number)).map(|(n, worked, _)| (worked, n)).min().unwrap();
    // Auf einem ausgelasteten PC braucht es mehr Runden, bis alles oft genug dran war.
    let mut rounds = 0;
    let mut free = Vec::new();
    for seed in 0..24 {
        let (worked, number) = least();
        if seed >= 4 && worked >= 3 {
            break;
        }
        // Erst vier Runden ganz zufällig, danach kommt der seltenste Aufruf öfter dran.
        let lacking = if seed >= 4 { 1000 * (number + 1) } else { 0 };
        rounds += 1;
        let processes: Vec<_> = (1..=6)
            .map(|i| start(&format!("zufall {}", lacking + seed * 6 + i))).collect();
        sleep_until(soon(300));
        for process in processes {
            process.terminate(Status(9));
            assert!(process.finished.wait(soon(5000)), "Zufallstest lässt sich nicht beenden");
        }
        desktop::test_scale(100); // Andere Größen brauchen andere Bilder.
        desktop::test_forget_images(); // Die Leiste kann verstellt sein.
        sleep_until(soon(150)); // Bis alles aufgeräumt ist, dauert es etwas.
        desktop::test_forget_images(); // Inzwischen kann ein Symbol gekommen sein, 16 Seiten für jedes.
        free.push(unused());
    }
    // Die erste Runde füllt Vorräte wie den für Schriftzeichen, danach darf es nicht weiter weniger werden. Einzelne
    // Runden schwanken, deshalb zählt die beste der zweiten Hälfte.
    let best = |rounds: &[usize]| *rounds.iter().max().unwrap();
    let (early, late) = (best(&free[1..3]), best(&free[free.len() / 2..]));
    assert!(late + 32 >= early && before.abs_diff(late) <= 256, "Zufallstest verliert Speicher: {before}, dann {free:?}");
    let (good, bad) = done().fold((0, 0), |(good, bad), (_, worked, failed)| (good + worked, bad + failed));
    for (wanted, what) in [(NyuDragWindow, "Fenster ziehen"), (NyuDropFiles, "Dateien ablegen"), (NyuSetCarried, "Bild am Zeiger"), (NyuBackdrop, "Schreibtisch sein")] {
        let (_, pulled, refused) = done().find(|&(number, ..)| number == wanted).unwrap();
        assert!(pulled == 0 && refused > 0, "{what} ohne Maustaste: {pulled} mal gelungen, {refused} mal nicht");
    }
    for (number, worked, failed) in done().filter(|&(number, worked, _)| !ends(number) && worked < 3) {
        println!("Selten gelungen: {number} {worked} Mal, {failed} Mal nicht");
    }
    let least = least();
    let wanted = done().find(|&(number, ..)| number == least.1).unwrap();
    assert!(least.0 >= 3, "Zufallstest: Aufruf {} gelang nur {} Mal und scheiterte {} Mal, {rounds} Runden", least.1, least.0, wanted.2);
    assert!(good > 1000 && bad > 1000, "Zufallstest tut zu wenig: {good} und {bad}");
    println!("Test Zufall: OK ({good} erfolgreiche, {bad} abgelehnte Aufrufe, jeder mindestens {}, {rounds} Runden, Seiten frei: {before}, dann {free:?})", least.0);
}

/// Angriffe über Fenster, während ein anderes Programm eines offen hat.
fn windows() {
    let before = desktop::open_windows();
    let holder = start("fenster-halten");
    let deadline = soon(5000);
    let foreign = loop {
        let new = desktop::open_windows().into_iter().find(|id| !before.contains(id));
        match new {
            Some(id) => break id,
            None => assert!(time::now() < deadline, "Fenster fehlt"),
        }
        sleep_until(soon(2));
    };
    expect(&format!("fenster {foreign}"), Status::SUCCESS);
    assert!(holder.status() == Status::PENDING && desktop::open_windows().len() == before.len() + 1);
    holder.terminate(Status(9));
    assert!(holder.finished.wait(soon(5000)) && desktop::open_windows() == before, "Fenster bleiben liegen");
    println!("Test Fensterangriffe: OK");
}

/// Verschiebt die letzte feste Adresse einer Seite so, dass sie erst in der nächsten endet, wie es bei Firefox eine gibt. Liefert die Seite.
fn add_edge(file: &mut [u8]) -> u64 {
    let short = |file: &[u8], at: usize| usize::from(u16::from_le_bytes([file[at], file[at + 1]]));
    let long = |file: &[u8], at: usize| short(file, at) | short(file, at + 2) << 16;
    let header = long(file, 0x3c);
    let sections = header + 24 + short(file, header + 20);
    let sections: Vec<[usize; 5]> = (0..short(file, header + 6)).map(|i| [8, 12, 16, 20, 36].map(|at| long(file, sections + 40 * i + at))).collect();
    let (table, length) = (long(file, header + 24 + 152), long(file, header + 24 + 156));
    let place = sections.iter().find(|[size, start, ..]| (*start..start + size).contains(&table)).map(|[_, start, _, raw, _]| raw + table - start).unwrap();
    let mut at = place;
    while at < place + length {
        let (page, next) = (long(file, at), at + long(file, at + 4));
        // Der letzte Eintrag kann ein Füllwert sein.
        let last = (at + 8..next).step_by(2).rev().find(|&entry| short(file, entry) >> 12 == 10).unwrap();
        let fits = sections.iter().any(|[size, start, _, _, flags]| flags >> 31 == 0 && *start <= page && page + 2 * PAGE as usize <= start + size);
        if fits && (next >= place + length || long(file, next) != page + PAGE as usize || short(file, next + 8) & 0xfff >= 8) {
            file[last..last + 2].copy_from_slice(&0xaffcu16.to_le_bytes());
            return page as u64;
        }
        at = next;
    }
    panic!("Keine passende Seite");
}

/// Kommt eine Bibliothek erst nach und nach, steht darin am Ende genau dasselbe wie am Stück geladen, mit denselben Rechten.
fn large_libraries() {
    const PLACE: &str = r"C:\Windows\System32\gross.dll";
    let mut original = fat::open(&r"C:\Windows\System32\ntdll.dll".encode_utf16().collect::<Vec<u16>>()).unwrap().load().unwrap();
    let edge = add_edge(&mut original);
    fat::replace(PLACE, r"C:\Windows\System32\gross.neu", &original).unwrap();
    let place: Vec<u16> = PLACE.encode_utf16().collect();
    let pages = settled();
    let section = || Section::of_image(Arc::new(fat::open(&place).unwrap()));
    let (mut late, mut whole) = (Space::new().unwrap(), Space::new().unwrap());
    let section_1 = section();
    let before = frames::free_pages();
    let image = pe::load_section(&section_1, &mut late, 0).unwrap();
    let used = before.saturating_sub(frames::free_pages());
    let end = late.region_end(image.base).unwrap();
    let all = ((end - image.base) / PAGE) as usize;
    assert!(used * 2 < all, "Schon beim Laden {used} von {all} Seiten");
    assert!(late.is_lazy(image.base, PAGE) && late.page(image.base + edge).is_err());
    // Die zweite liegt an derselben Stelle, also müssen auch die festen Adressen übereinstimmen.
    let second = pe::load(&&original[..], &mut whole, pe::Kind::First { entry: Some(image.entry) }).unwrap();
    assert!(second.base == image.base && second.entry == image.entry);
    let same_rights = |late: &Space, whole: &Space| {
        let mut at = image.base;
        while at < end {
            let (one, two) = (late.query(at), whole.query(at));
            assert!(one.rights == two.rights && one.end == two.end && one.state == two.state && one.image && two.image,
                "Rechte bei {:x}: {:?} bis {:x} statt {:?} bis {:x}", at - image.base, one.rights, one.end - image.base, two.rights, two.end - image.base);
            at = one.end;
        }
    };
    same_rights(&late, &whole);
    // Schreiben darf darin auch dann niemand, wenn die Seite noch fehlt, und was nicht da ist, kommt auf Verlangen.
    let code = image.entry & !(PAGE - 1);
    assert!(late.page(code).is_err() && late.is_lazy(code, 1) && late.load(code, true) == Ok(false) && late.page(code).is_err());
    assert!(late.protect(code, code + PAGE, Rights::Write) == Ok(Rights::Execute) && late.put(code, &[0x90; 3]) == Ok(()));
    assert!(late.protect(code, code + PAGE, Rights::Execute) == Ok(Rights::Write) && late.load(code, false) == Ok(true));
    whole.write(code, &[0x90; 3]).unwrap();
    let (mut one, mut two) = ([0u8; PAGE as usize], [0u8; PAGE as usize]);
    for i in 0..all {
        // Quer durcheinander, jede genau einmal
        let at = image.base + ((i * 7919) % all) as u64 * PAGE;
        if whole.query(at).rights.is_none() {
            assert!(late.load(at, false) == Ok(false));
            continue;
        }
        late.get(at, &mut one).unwrap();
        whole.read(at, &mut two).unwrap();
        assert!(one == two, "Anderer Inhalt bei {:x}", at - image.base);
    }
    same_rights(&late, &whole);
    let other = late.unmap(image.base + PAGE).unwrap();
    assert!(other.is_some() && late.region_end(image.base).is_none());
    drop((other, whole));

    // Was nach dem Prüfen geändert wurde, kommt nie in ein Programm.
    let image = pe::load_section(&section_1, &mut late, 0).unwrap();
    let request = fat::Request { access: FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE, ..fat::Request::reading() };
    assert!(late.load(image.entry, false) == Ok(true));
    drop(section_1);
    let (writer, ..) = fat::open_as(&place, Some(&Token::system()), &request).unwrap();
    writer.write(fat::Start::At(u64::from(writer.size()) - 1), 1, |to| { to.fill(1); Ok(()) }).unwrap();
    let missing = (image.base..late.region_end(image.base).unwrap()).step_by(PAGE as usize)
        .find(|&at| late.page(at).is_err() && late.query(at).rights.is_some()).unwrap();
    assert!(late.load(missing, false) == Err(Status::SHARING_VIOLATION) && late.page(missing).is_err(), "Geänderte Bibliothek geladen");
    assert!(late.load(image.entry, false) == Ok(true));
    // Und solange jemand schreiben könnte, kommt sie gleich ganz.
    let mut space = Space::new().unwrap();
    let image = pe::load_section(&section(), &mut space, 0).unwrap();
    assert!(!space.is_lazy(image.base, PAGE));
    drop((writer, late, space, one, two));
    fat::discard(PLACE).unwrap();
    assert!(settled().abs_diff(pages) <= 64, "Seiten gingen verloren: {pages} zu {}", settled());
    println!("Test große Bibliotheken: OK ({used} von {all} Seiten beim Laden)");
}

/// Bibliotheken des Systems bleiben im Speicher, zeigen aber immer den Inhalt der Datei und weichen jedem anderen.
fn kept_libraries() {
    const PLACE: &str = r"C:\Windows\System32\merken.dll";
    let fill = |seed: usize| (0..3 * PAGE as usize + 77).map(|i| (i * seed >> 3) as u8).collect::<Vec<u8>>();
    let first = fill(7);
    fat::replace(PLACE, r"C:\Windows\System32\merken.neu", &first).unwrap();
    let place: Vec<u16> = PLACE.encode_utf16().collect();
    let request = fat::Request { access: FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE, ..fat::Request::reading() };
    let (file, ..) = fat::open_as(&place, None, &request).unwrap();
    let show = |start: usize, length: usize| {
        pe::Source::keep(&file);
        let mut all = Vec::new();
        pe::Source::read(&file, start as u64, length as u64, &mut |bytes| {
            all.extend_from_slice(bytes);
            Ok(())
        }).map(|()| all)
    };
    for (start, length) in [(0, first.len()), (0, 1), (4095, 2), (5000, 7000), (first.len() - 1, 1), (3, 0)] {
        assert!(show(start, length).unwrap() == first[start..start + length], "Gemerkte Bibliothek: {length} Bytes ab {start}");
    }
    assert!(show(first.len(), 1).is_err() && show(1, first.len()).is_err(), "Gemerkte Bibliothek über das Ende hinaus");
    assert!(kept::holds(&file), "Bibliothek nicht gemerkt");
    // An Ort und Stelle geändert, auch mit gleicher Länge
    let second = fill(11);
    let mut at = 0;
    file.write(fat::Start::At(0), second.len() as u64, |to| {
        to.copy_from_slice(&second[at..at + to.len()]);
        at += to.len();
        Ok(())
    }).unwrap();
    assert!(!kept::holds(&file) && show(0, second.len()).unwrap() == second, "Alter Inhalt einer geänderten Bibliothek");
    // Jede Seite, die jemand braucht, geht vor.
    let (mut chain, free) = (0, settled());
    while let Some(page) = frames::allocate_user() {
        unsafe { pointer(page).cast::<u64>().write(chain) };
        chain = page;
    }
    assert!(frames::user_pages() == 0, "Noch {} Seiten frei", frames::user_pages());
    let answer = show(0, second.len());
    while chain != 0 {
        let next = unsafe { pointer(chain).cast::<u64>().read() };
        unsafe { frames::free(chain, 0) };
        chain = next;
    }
    assert!(answer.unwrap() == second, "Bibliothek ohne freien Speicher");
    assert!(settled().abs_diff(free) <= 64, "Seiten gingen verloren: {free} zu {}", settled());
    file.set_size(100).unwrap();
    assert!(show(0, 100).unwrap() == second[..100] && show(0, 101).is_err(), "Gekürzte Bibliothek");
    drop(file);
    fat::discard(PLACE).unwrap();
    println!("Test gemerkte Bibliotheken: OK");
}

/// What a starter has loaded keeps its place in the program it starts, whatever gets a place before. With 32 bits everything lies
/// close together, and without this it went wrong now and then.
fn kept_places() {
    const SIZE: u64 = 3 << 16;
    for is_32 in [true, false] {
        let (mut maker, mut child) = (Space::new().unwrap(), Space::new().unwrap());
        let images: Vec<u64> = {
            if is_32 { maker.restrict(false) }
            (0..40).map(|_| maker.reserve_random(SIZE).unwrap()).collect()
        };
        images.iter().for_each(|&start| maker.set_image(start, None));
        child.place_like(&maker);
        if is_32 { child.restrict(false) }
        let free = |start: u64, size: u64| images.iter().all(|&image| start + size <= image || image + SIZE <= start);
        for round in 0..300 {
            let size = (1 + round % 40) << 12;
            let start = match round % 3 {
                0 => child.reserve_random(size),
                1 => child.reserve(size),
                _ => child.find(size, Reach { low: 0, high: u64::MAX, step: 1 << 16 }).ok_or(Status::NO_MEMORY).and_then(|start| child.reserve_at(start, size).map(|()| start)),
            };
            assert!(free(start.unwrap(), size), "Platz einer Bibliothek vergeben");
        }
        images.iter().for_each(|&start| child.reserve_at(start, SIZE).unwrap());
    }
    // If nothing else is left, they do not hold it up.
    let (mut maker, mut child) = (Space::new().unwrap(), Space::new().unwrap());
    (maker.restrict(false), child.restrict(false));
    let start = maker.reserve(1 << 30).unwrap();
    maker.set_image(start, None);
    child.place_like(&maker);
    child.reserve(3 << 29).unwrap();
}
/// Adressräume: Nichts geht verloren, auch nicht bei weit verstreuten Seiten oder wenn
/// mitten im Belegen der Speicher ausgeht.
fn address_space() -> Result<(), alloc::string::String> {
    let exact = |pages: usize, message| {
        let now = frames::free_pages();
        if now == pages { Ok(()) } else { Err(format!("{message}: {} Seiten", now as i64 - pages as i64)) }
    };
    let mut space = Space::new().unwrap();
    let before = settled();
    for _ in 0..300 {
        let start = space.reserve_random(3 * PAGE).unwrap();
        space.commit(start, start + 3 * PAGE, Rights::Write).unwrap();
        space.decommit(start + PAGE, start + 2 * PAGE);
        assert!(space.write(start + 2 * PAGE, &[1]).is_ok());
        space.release(start).unwrap();
        assert!(space.write(start, &[1]).is_err());
    }
    exact(before, "Leere Seitentabellen bleiben liegen")?;

    // Mehr als die Hälfte belegen und das Belegen wiederholen: Inhalt und Speicher bleiben.
    let most = frames::user_pages() as u64 * 6 / 10 * PAGE;
    let start = space.reserve(2 * most).unwrap();
    space.commit(start, start + most, Rights::Write).unwrap();
    space.write(start, &[42]).unwrap();
    let used = frames::free_pages();
    space.commit(start, start + most, Rights::Read).unwrap();
    assert!(space.commit(start, start + 2 * most, Rights::Write) == Err(Status::NO_MEMORY));
    let mut byte = [0];
    space.read(start, &mut byte).unwrap();
    assert!(byte == [42], "Erneutes Belegen verändert den Inhalt");
    exact(used, "Erneutes Belegen verändert den Speicher")?;
    assert!(space.protect(start, start + PAGE, Rights::Read) == Ok(Rights::Read));
    space.release(start).unwrap();

    // Genau so viel, dass für die Tabellen selbst nichts mehr übrig ist.
    let all = frames::user_pages() as u64 * PAGE;
    let start = space.reserve(all).unwrap();
    space.commit(start + PAGE, start + 2 * PAGE, Rights::Read).unwrap();
    let used = frames::free_pages();
    let all = frames::user_pages() as u64 * PAGE;
    assert!(space.commit(start, start + all, Rights::Write) == Err(Status::NO_MEMORY));
    exact(used, "Abgebrochenes Belegen behält Speicher")?;
    assert!(space.protect(start + PAGE, start + 2 * PAGE, Rights::Read) == Ok(Rights::Read));
    space.release(start).unwrap();
    exact(before, "Speicher bleibt liegen")
}

/// Beschädigte Programmdateien werden mit dem richtigen Grund abgelehnt.
fn broken_files() {
    let load = |file: &[u8]| pe::load(&file, &mut Space::new().unwrap(), pe::Kind::Program { fixed: true, base: None });
    let get = |at: usize| u32::from_le_bytes(ATTACK[at..at + 4].try_into().unwrap()) as usize;
    let header = get(0x3c);
    let (optional, directories) = (header + 24, header + 24 + 112);
    let sections = optional + (get(header + 20) & 0xffff);
    let count = get(header + 6) & 0xffff;
    let section = |i: usize| sections + 40 * i;
    let code = (0..count).find(|&i| get(section(i) + 36) & 0x2000_0000 != 0).unwrap();
    let relocations = get(directories + 5 * 8);
    // Stelle der Relokationen in der Datei
    let holder = (0..count).rev().find(|&i| get(section(i) + 12) <= relocations).unwrap();
    let table = relocations - get(section(holder) + 12) + get(section(holder) + 20);
    let length = get(directories + 5 * 8 + 4);
    let pages = settled();

    assert!(load(ATTACK).is_ok());
    use Status as S;
    for (what, at, value, expected) in [
        ("Kennung", 0, 0, S::INVALID_IMAGE_FORMAT),
        ("Prozessor", header + 4, 0x014c, S::INVALID_IMAGE_FORMAT),
        ("Kopf weit weg", 0x3c, 0x7fff_fff0, S::INVALID_IMAGE_FORMAT),
        ("Größe", optional + 56, 0, S::INVALID_IMAGE_FORMAT),
        ("Einstieg im Kopf", optional + 16, 0x10, S::INVALID_IMAGE_FORMAT),
        ("Importe", directories + 8 + 4, 40, S::DLL_NOT_FOUND),
        (".NET", directories + 14 * 8 + 4, 40, S::NOT_SUPPORTED),
        ("Code beschreibbar", section(code) + 36, 0xe000_0020, S::SUCCESS),
        ("Code nicht ausführbar", section(code) + 36, 0x4000_0020, S::INVALID_IMAGE_FORMAT),
        ("Überschneidung", section(1) + 12, get(section(0) + 12) as u32, S::INVALID_IMAGE_FORMAT),
        ("Abschnitt zu groß", section(count - 1) + 8, 0x4000_0000, S::INVALID_IMAGE_FORMAT),
        ("Inhalt hinter dem Ende", section(0) + 20, ATTACK.len() as u32, S::INVALID_IMAGE_FORMAT),
        ("Relokationen zu lang", directories + 5 * 8 + 4, 0x7fff_ffff, S::INVALID_IMAGE_FORMAT),
        ("Block zu kurz", table + 4, 4, S::INVALID_IMAGE_FORMAT),
        ("Block zu lang", table + 4, length as u32 + 2, S::INVALID_IMAGE_FORMAT),
        ("Ziel außerhalb", table, 0x7fff_f000, S::INVALID_IMAGE_FORMAT),
        ("Unbekannte Art", table + 8, 0x3000_3000, S::INVALID_IMAGE_FORMAT),
    ] {
        let mut file = Vec::from(ATTACK);
        file[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        let status = load(&file).map_or_else(|status| status, |_| S::SUCCESS);
        assert!(status == expected, "{what}: 0x{:x} statt 0x{:x}", status.0, expected.0);
    }
    // Ohne Relokationen nur an der Wunschadresse, sonst jedes Mal woanders.
    let preferred = u64::from_le_bytes(ATTACK[optional + 24..optional + 32].try_into().unwrap());
    let mut fixed = Vec::from(ATTACK);
    fixed[directories + 5 * 8..directories + 6 * 8].fill(0);
    assert!(load(&fixed).ok().unwrap().base == preferred);
    let mut space = Space::new().unwrap();
    space.reserve_at(preferred, PAGE).unwrap();
    assert!(pe::load(&&fixed[..], &mut space, pe::Kind::Program { fixed: true, base: None }).err() == Some(S::CONFLICTING_ADDRESSES));
    // Und wer zufällige Adressen verlangt, bekommt so eines gar nicht erst.
    assert!(pe::load(&&fixed[..], &mut Space::new().unwrap(), pe::Kind::Program { fixed: false, base: None }).err() == Some(S::CONFLICTING_ADDRESSES));
    drop(space);
    assert!(load(ATTACK).ok().unwrap().base != load(ATTACK).ok().unwrap().base);

    // Zufällige Schäden: Das Ergebnis ist egal, der Kernel darf nur nicht stolpern.
    for length in (0..1024).chain((1024..ATTACK.len()).step_by(997)) {
        let _ = load(&ATTACK[..length]);
    }
    let mut file = Vec::from(ATTACK);
    for i in (0..0x400).chain(table..table + length.min(0x100)) {
        for value in [0, 0x7f, 0xff, ATTACK[i] ^ 0x80] {
            file[i] = value;
            let _ = load(&file);
        }
        file[i] = ATTACK[i];
    }
    drop((file, fixed));
    assert!(settled().abs_diff(pages) <= 16, "Abgelehnte Programme behalten Speicher");
    println!("Test Programmdateien: OK");
}
