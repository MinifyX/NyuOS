// SPDX-License-Identifier: GPL-2.0-or-later
//! Tests für Datenträger und Dateisystem. Den Inhalt legt `run.py` an.
use super::{programs::{expect, start}, soon, Random};
use crate::{fat::{self, test::memory, Entry, Request, Volume}, println, process::Process,
    scheduler::{sleep_until, spawn, Event, FOREVER, INTERACTIVE}, security::Token, time::{self, MILLISECOND}, virtio::{Disk, TIMEOUT}};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::{arch::asm, sync::atomic::Ordering::Relaxed};
use nt::Status;

pub fn open(path: &str) -> Result<fat::File, Status> {
    fat::open(&path.encode_utf16().collect::<Vec<_>>())
}

fn word(index: u64) -> u32 {
    (index as u32).wrapping_mul(0x9e37_79b1)
}

pub fn run() {
    let file = open(r"C:\Test\muster.bin").expect("Musterdatei fehlt");
    let begin = time::now();
    let mut at = 0u64;
    let count = file.read(0, u64::MAX, |bytes| {
        for (i, &byte) in bytes.iter().enumerate() {
            let at = at + i as u64;
            assert!(byte == word(at / 4).to_le_bytes()[at as usize % 4], "falsch bei {at}");
        }
        at += bytes.len() as u64;
        Ok(())
    });
    assert!(count == Ok(file.size().into()) && at > 4 << 20);
    println!("Test Datenträger: OK ({} KiB in {} ms)", at >> 10, (time::now() - begin) / MILLISECOND);

    let mut count = 0;
    open(r"C:\Test\viele").unwrap().list(|name, entry| {
        assert!(String::from_utf16_lossy(name.text()) == format!("datei{count:03}.txt"));
        assert!(entry.size() == 3);
        count += 1;
        false
    }).unwrap();
    assert!(count == 300, "{count} von 300 Dateien");
    assert!(open(r"C:\Test\leer.bin").unwrap().load().unwrap().is_empty());

    // Ein Lesefehler trifft nur die Datei, in der er steckt.
    for _ in 0..20 {
        let result = open(r"C:\Test\defekt.bin").unwrap().load();
        assert!(result == Err(Status::IO_DEVICE_ERROR), "Lesefehler nicht gemeldet");
    }
    let program = open(r"C:\Programme\pruefung.exe").unwrap();
    let process = Process::start("pruefung", &program, "gross-defekt", Token::user()).ok().unwrap();
    assert!(process.finished.wait(soon(20_000)) && process.status() == Status::IN_PAGE_ERROR, "{:x}", process.status().0);
    println!("Test Lesefehler: OK");

    expect("dateien", Status::SUCCESS);
    let processes: Vec<_> = (0..6).map(|i| start(&format!("muster {i}"))).collect();
    for process in processes {
        assert!(process.finished.wait(soon(20_000)) && process.status() == Status::SUCCESS);
    }
    println!("Test Dateien: OK");

    // Mitten im Lesen beenden darf keinen Platz in der Warteschlange kosten, mitten im Schreiben
    // keinen auf dem Datenträger. Letzteres prüft `run.py` am Ende.
    for round in 0..24 {
        let work = if round % 3 == 0 { "dauerlesen" } else { "dauerschreiben" };
        let processes: Vec<_> = (0..4).map(|i| start(&format!("{work} {i}"))).collect();
        sleep_until(soon(5 + round));
        for process in processes {
            process.terminate(Status(9));
            assert!(process.finished.wait(soon(5000)), "Programm lässt sich nicht beenden");
            assert!(process.status() == Status(9));
        }
    }
    expect("muster 0", Status::SUCCESS);
    println!("Test Abbruch: OK");

    wake_together();

    // Wichtige Dauerleser dürfen niemanden aussperren. Bis zu 2 s sind normal: Bei jedem
    // Schritt kommt ein unwichtigerer Thread erst nach 300 ms wieder an die CPU.
    let greedy = start("platzraub");
    sleep_until(soon(50));
    for round in 1..=3 {
        let before = time::now();
        file.read(round * 1_000_003, 5000, |_| Ok(())).unwrap();
        let passed = (time::now() - before) / MILLISECOND;
        assert!(passed < 5000, "{passed} ms vom Datenträger ausgesperrt");
    }
    greedy.terminate(Status(9));
    assert!(greedy.finished.wait(soon(5000)));
    println!("Test Reihenfolge: OK");

    // Antworten nach Ablauf der Frist: Fehler melden, danach geht es wieder.
    let disk = Disk::system();
    let normal = TIMEOUT.swap(0, Relaxed);
    let late = (0..50).filter(|i| disk.read(i * 100, 256, |_| Ok(())).is_err()).count();
    TIMEOUT.store(normal, Relaxed);
    sleep_until(soon(200));
    assert!(late > 0 && disk.idle(), "{late} verspätet, Plätze verloren");
    disk.read(0, 1, |_| Ok(())).unwrap();
    println!("Test Verspätung: OK ({late} von 50)");

    broken_volumes();
    let empty = open(r"C:\Test\frei.img").unwrap().load().unwrap();
    let seed = time::now() | 1;
    println!("Startwert: {seed}");
    fat::test_partitions();
    fat::test::run(&empty, seed);
    fat::test::deep(&open(r"C:\Test\tief.img").unwrap().load().unwrap());

    // Ziel von Etappe 2: Eines liest, eines stürzt ab, eines rechnet weiter.
    let program = |name: &str, arguments: &str| {
        let file = open(&format!(r"C:\Programme\{name}.exe")).unwrap();
        Process::start(name, &file, arguments, Token::user()).ok().unwrap()
    };
    let busy = program("endlos", "");
    let (reader, crasher) = (program("lesen", r"C:\Willkommen.txt"), program("absturz", ""));
    assert!(reader.finished.wait(soon(5000)) && reader.status() == Status::SUCCESS);
    assert!(crasher.finished.wait(soon(5000)) && crasher.status() == Status::ACCESS_VIOLATION);
    assert!(busy.status() == Status::PENDING);
    busy.terminate(Status(9));
    assert!(busy.finished.wait(soon(5000)));
    crate::input::test();
    crate::accounts::test();
    crate::events::test();
    println!("Test Etappe 2: OK");
}

/// Kommen mehrere Antworten mit einem einzigen Interrupt, müssen alle Wartenden sofort
/// bereit sein, auch wenn der erste danach lange rechnet.
fn wake_together() {
    let interrupts = |on: bool| unsafe {
        if on { asm!("sti", options(nostack)) } else { asm!("cli", options(nostack)) }
    };
    // Neue Threads beginnen mit eingeschalteten Interrupts. Deshalb warten erst alle auf den
    // Start, sonst käme die erste Antwort schon beim Starten des nächsten durch.
    static GO: Event = Event::new(true);
    let readers: Vec<_> = (0..4u64).map(|i| spawn("Leser", INTERACTIVE + 1, move || {
        interrupts(false);
        GO.wait(FOREVER);
        let begin = time::now();
        let result = Disk::system().read(i * 256, 256, |_| Ok(()));
        interrupts(true);
        let end = time::now();
        assert!(result.is_ok() && end - begin < 200 * MILLISECOND, "Leser {i} zu spät geweckt");
        while time::now() < end + 300 * MILLISECOND {
            core::hint::spin_loop();
        }
    }).unwrap()).collect();
    interrupts(false);
    GO.signal();
    // Alle warten jetzt auf den Datenträger. Den Interrupt so lange aufhalten, bis jede Antwort da ist.
    let begin = time::now();
    while time::now() < begin + 20 * MILLISECOND {
        core::hint::spin_loop();
    }
    interrupts(true);
    readers.into_iter().for_each(|reader| reader.join());
}

/// Verfälscht ein kleines Abbild an zufälligen Stellen und liest alles, was noch geht.
/// Der Kernel darf dabei weder abstürzen noch hängen.
fn broken_volumes() {
    let good = open(r"C:\Test\klein.img").unwrap().load().unwrap();
    let (files, bytes) = explore(&good).ok().unwrap();
    assert!(files == 6 && bytes == 3017, "Kleines Abbild: {files} Dateien, {bytes} Bytes");

    let seed = time::now() | 1;
    println!("Startwert: {seed}"); // damit sich ein Fehlschlag wiederholen lässt
    let mut random = Random(seed);
    let (mut readable, mut rejected) = (0, 0);
    let end = time::now() + 1500 * MILLISECOND;
    while time::now() < end {
        let mut image = good.clone();
        for _ in 0..1 + random.below(6) {
            // Startsektor, erste Dateitabelle oder Verzeichnisse und Daten
            let at = match random.below(4) {
                0 => random.below(90),
                1 => 32 * 512 + random.below(80),
                _ => 34 * 512 + random.below(24 * 512),
            };
            image[at] = [0, 1, 2, 0xff, random.below(256) as u8][random.below(5)];
        }
        if random.below(20) == 0 {
            image.truncate(random.below(image.len()));
        }
        match explore(&image) {
            Ok(_) => readable += 1,
            Err(_) => rejected += 1,
        }
    }
    assert!(readable > 50 && rejected > 50, "Zu wenig geprüft: {readable} und {rejected}");

    // Nicht gespiegelt und die zweite Tabelle gilt: Die erste darf keine Rolle spielen.
    let mut image = good.clone();
    let size = u32::from_le_bytes(image[36..40].try_into().unwrap()) as usize * 512;
    image[32 * 512..][..size].fill(0xff);
    assert!(explore(&image).is_err());
    image[40] = 0x81;
    assert!(explore(&image) == Ok((6, 3017)), "Falsche Dateitabelle benutzt");
    image[40] = 0x82;
    assert!(explore(&image).is_err(), "Dritte von zwei Dateitabellen benutzt");

    // Ketten, die auf sich selbst oder auf Nummern außerhalb des Datenträgers zeigen.
    let link = |cluster: u32, next: u32| {
        let mut image = good.clone();
        image[32 * 512 + cluster as usize * 4..][..4].copy_from_slice(&next.to_le_bytes());
        image
    };
    for next in [0, 1, 102, 103, 0x0fff_fff6, 0x0fff_fff7] {
        let results: Vec<_> = (2..20).map(|cluster| explore(&link(cluster, next)).err()).collect();
        assert!(results.contains(&Some(Status::FILE_CORRUPT)), "{next:x} nicht bemerkt");
        assert!(results.iter().flatten().all(|&error| error == Status::FILE_CORRUPT));
    }
    for cluster in 2..20 {
        let _ = explore(&link(cluster, cluster));
    }
    // Volles Hauptverzeichnis ohne Ende
    let root = u32::from(good[44]);
    let mut image = link(root, root);
    for entry in image[(34 + root as usize - 2) * 512..][..512].chunks_exact_mut(32) {
        entry[0] = if entry[0] == 0 { 0xe5 } else { entry[0] };
    }
    let volume = Arc::new(Volume::mount(memory(&image), b'C').ok().unwrap());
    let folder = volume.open(&[b'\\'.into()], None, &Request::reading()).unwrap().0;
    assert!(folder.list(|_, _| false) == Err(Status::FILE_CORRUPT), "Kreis nicht bemerkt");
    println!("Test Beschädigte Datenträger: OK ({readable} lesbar, {rejected} abgelehnt)");
}

/// Liest alle Verzeichnisse und Dateien eines Abbilds. Liefert Anzahl und Bytes.
fn explore(image: &[u8]) -> Result<(usize, u64), Status> {
    let volume = Arc::new(Volume::mount(memory(image), b'C')?);
    let mut waiting = Vec::from([(Vec::new(), 0)]);
    let (mut files, mut total) = (0, 0);
    while let Some((path, depth)) = waiting.pop() {
        let root = if path.is_empty() { &[b'\\'.into()][..] } else { &path };
        let folder = volume.open(root, None, &Request::reading())?.0;
        let mut found: Vec<(Vec<u16>, Entry)> = Vec::new();
        folder.list(|name, entry| {
            found.push(([&path[..], &[b'\\'.into()], name.text()].concat(), entry));
            found.len() >= 50
        })?;
        for (path, entry) in found {
            if entry.directory() && depth < 3 && waiting.len() < 20 {
                waiting.push((path, depth + 1));
            } else if !entry.directory() {
                files += 1;
                let file = volume.open(&path, None, &Request::reading())?.0;
                total += file.read(0, 100_000, |_| Ok(()))?;
                // Auch hinten in einer angeblich riesigen Datei
                file.read(u64::from(entry.size()).saturating_sub(700).min(1 << 20), 700, |_| Ok(()))?;
            }
        }
    }
    Ok((files, total))
}
