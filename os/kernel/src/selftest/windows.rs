// SPDX-License-Identifier: GPL-2.0-or-later
//! Tests mit echten Windows-Programmen: fremde, unveränderte und ein eigenes, das unsere
//! Bibliotheken gezielt prüft.
use super::{disk::open, soon};
use crate::{fat::File, inspect, println, process::{self, Process}, scheduler, security::Token, time};
use alloc::{format, vec::Vec};
use nt::Status;

fn run(name: &str, arguments: &str, wanted: u32) {
    let status = start(&format!(r"C:\Programme\{name}.exe"), arguments);
    assert!(status == Status(wanted), "{name} {arguments}: 0x{:x} statt 0x{wanted:x}", status.0);
}
fn start(path: &str, arguments: &str) -> Status {
    let file = open(path).unwrap();
    let name = path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".exe");
    let process = Process::start(name, &file, arguments, Token::user()).ok().unwrap();
    assert!(process.finished.wait(soon(20_000)), "{name} {arguments} hängt");
    process.status()
}

/// Der Benutzer wählt ein Hintergrundbild, nach dem nächsten Start ist es wieder da.
pub fn wallpaper() {
    use crate::desktop::{wallpaper, STARTING};
    use core::sync::atomic::Ordering::Relaxed;
    let first = wallpaper(false);
    run("Einstellungen", "/setze ring-dunkel", 1); // hat kein Fenster vorn
    STARTING.store(true, Relaxed);
    for broken in [r"C:\Test\gibtesnicht.png", r"C:\Test\muster.bin", "unsinn"] {
        run("Einstellungen", &format!("/setze {broken}"), 1);
    }
    assert!(wallpaper(false) == first);
    let mut seen = alloc::vec![first.clone()];
    for choice in ["ring-dunkel", r"C:\Windows\Bilder\Mondnacht.png", r"C:\Windows\Bilder\Brouwersdam, Zeeland\tag.jpg", r"C:\Test\foto.jpg"] {
        STARTING.store(true, Relaxed);
        run("Einstellungen", &format!("/setze {choice}"), 0);
        let now = wallpaper(true);
        assert!(!seen.contains(&now), "{choice}");
        crate::shell::apply_settings();
        assert!(wallpaper(false) == now && !STARTING.load(Relaxed), "{choice} kam nicht wieder");
        seen.push(now);
        // Was mit der Sonne wandert, holt sich das nächste Paar selbst, auch wenn kein Programm von NyuOS vorn ist.
        if choice.ends_with("tag.jpg") {
            crate::shell::arrive(crate::accounts::current().id);
            crate::desktop::lose_scene();
            let until = soon(20_000);
            while !crate::desktop::has_scene() {
                assert!(crate::time::now() < until, "Das nächste Paar kam nicht");
                crate::scheduler::sleep_until(soon(50));
            }
        }
    }
    // Genauso die Größe der Darstellung. Was nicht auf den Bildschirm passt, ändert nichts.
    run("Einstellungen", "/groesse 125", 1); // hat kein Fenster vorn
    for (choice, status, now) in [("125", 0, 125), ("300", 1, 125), ("unsinn", 1, 125), ("0", 0, 100)] {
        STARTING.store(true, Relaxed);
        run("Einstellungen", &format!("/groesse {choice}"), status);
        assert!(crate::desktop::percent() == now, "Größe {choice}");
        crate::desktop::test_scale(150);
        crate::shell::apply_settings();
        let wanted = if now == 100 { 150 } else { now }; // Ohne eigene Wahl bleibt es, wie es beim Start war.
        assert!(crate::desktop::percent() == wanted, "Größe {choice} kam nicht wieder");
        crate::desktop::test_scale(now);
    }
    // Und die Farbe zum Einfärben
    run("Einstellungen", "/farbe 1f9d76", 1);
    for (choice, status, now) in [("1f9d76", 0, Some(0x1f9d76)), ("1000000", 1, Some(0x1f9d76)), ("000000", 0, Some(0)), ("aus", 0, None)] {
        STARTING.store(true, Relaxed);
        run("Einstellungen", &format!("/farbe {choice}"), status);
        assert!(crate::desktop::tint() == now, "Farbe {choice}");
        crate::desktop::test_scale(100);
        crate::shell::apply_settings();
        assert!(crate::desktop::tint() == now, "Farbe {choice} kam nicht wieder");
    }
    // Aus dem Bild wechselt sie mit ihm, aber nur, solange überhaupt eingefärbt wird.
    let mut colors = Vec::new();
    for order in ["/farbe bild", "/setze ring-rosa", "/farbe aus", "/setze ring-hell", "/farbe 1f9d76", "/setze ring-rosa", "/farbe aus"] {
        STARTING.store(true, Relaxed);
        run("Einstellungen", order, 0);
        colors.push(crate::desktop::tint());
    }
    assert!(colors[0].is_some() && colors[1].is_some() && colors[0] != colors[1] && colors[2..] == [None, None, Some(0x1f9d76), Some(0x1f9d76), None], "{colors:x?}");
    STARTING.store(true, Relaxed);
    run("Einstellungen", "/setze ring-hell", 0);
    STARTING.store(false, Relaxed);
    assert!(wallpaper(false) == first);
    println!("Test Hintergrund: OK");
}

/// Auflösungen wechseln, mit der Grafikkarte der VM
pub fn card() {
    use crate::desktop::{mode, wallpaper, STARTING};
    use core::sync::atomic::Ordering::Relaxed;
    let size = || mode::state().map(|state| [state[0], state[1]]).unwrap();
    let settle = |wanted: [u32; 2]| {
        let limit = time::now() + 3 * time::SECOND;
        while size() != wanted && time::now() < limit {
            scheduler::sleep_until(soon(1));
        }
        assert!(size() == wanted, "{:?} statt {wanted:?}", size());
    };
    run("pruefung", "modi", 0);
    let first = wallpaper(false);
    let (begun, [busy, _]) = (time::now(), crate::virtio::gpu::active().unwrap().usage());
    let mut free = 0;
    for round in 0..4 {
        run("pruefung", "wechsel", 0);
        // Die letzte galt nur, solange das Programm lief.
        settle([1280, 800]);
        assert!(wallpaper(false) == first, "Hintergrund nach dem Wechsel");
        // Alles Alte ist wieder frei.
        let now = crate::memory::frames::free_pages();
        assert!(round < 2 || now + 64 > free, "{free} auf {now} Seiten");
        free = now;
    }
    // Was der Benutzer gewählt hat, gilt nach dem Anmelden wieder, samt Hintergrund in der richtigen Größe.
    STARTING.store(true, Relaxed);
    run("Einstellungen", r"/setze C:\Windows\Bilder\Mondnacht.png", 0);
    for (choice, status, wanted) in [("1600x900", 0, [1600, 900]), ("100x100", 1, [1600, 900]), ("unsinn", 1, [1600, 900])] {
        STARTING.store(true, Relaxed);
        run("Einstellungen", &alloc::format!("/aufloesung {choice}"), status);
        settle(wanted);
    }
    crate::shell::apply_settings();
    let wide = wallpaper(false);
    assert!(wide != first && mode::set(0, 0, 0, nt::window::MODE_KEEP) == Err(Status::ACCESS_DENIED));
    STARTING.store(true, Relaxed);
    mode::set(0, 0, 0, nt::window::MODE_KEEP).unwrap();
    settle([1280, 800]);
    crate::shell::apply_settings();
    settle([1600, 900]);
    assert!(wallpaper(false) == wide);
    STARTING.store(true, Relaxed);
    run("Einstellungen", "/aufloesung 0x0", 0);
    STARTING.store(true, Relaxed);
    run("Einstellungen", "/setze ring-hell", 0);
    STARTING.store(false, Relaxed);
    settle([1280, 800]);
    assert!(crate::virtio::gpu::REFUSED.load(Relaxed) == 0);
    assert!(mode::state().unwrap()[2..7] == [1280, 800, 1, 0, 0], "{:?}", mode::state());
    // Für den Systemmonitor: Die Karte hatte etwas zu tun, aber nicht länger, als Zeit verging. In Ruhe zählt nichts weiter.
    let usage = || crate::virtio::gpu::active().unwrap().usage();
    let [after, memory] = usage();
    assert!(after > busy && after - busy <= time::now() - begun && memory == 1280 * 800 * 4, "{busy} bis {after}, {memory} Bytes");
    let limit = time::now() + 10 * time::SECOND;
    while { let [before, _] = usage(); scheduler::sleep_until(soon(50)); usage()[0] != before } {
        assert!(time::now() < limit, "Karte kommt nicht zur Ruhe");
    }
    // Danach ändert der Test von außen die Größe des Fensters. Folgen soll es ihm nur, wenn das jemand gewählt hat.
    STARTING.store(true, Relaxed);
    run("Einstellungen", "/aufloesung 1x1", 0);
    STARTING.store(false, Relaxed);
    settle([1280, 800]);
    assert!(mode::state().unwrap()[5..7] == [1, 1]);
    println!("Test Grafikkarte: OK");
}

/// Auf feineren Bildschirmen merken Programme keinen Unterschied.
pub fn scaled() {
    for (percent, name, mode) in [(150, "pruefung", "feiner"), (200, "pruefung", "feiner"), (125, "pruefung", "feiner"),
        (125, "steuerung", ""), (125, "leisten", ""), (125, "pruefung", "fenster"), (125, "pruefung", "richedit"),
        (125, "pruefung", "spalten"), (125, "pruefung", "felder"), (125, "pruefung", "ziehen"),
        (125, "pruefung", "bausteine"),
        (125, "editorhilfen", "")] {
        crate::desktop::test_scale(percent);
        run(name, mode, 0);
    }
    crate::desktop::test_scale(100);
    run("pruefung", "feiner", 0);
    println!("Test Darstellungsgrößen: OK");
}

/// Programme, die ein fremder Compiler übersetzt hat
pub fn foreign() {
    let file = open(r"C:\Programme\fenster.exe").unwrap();
    let mut program = Vec::new();
    crate::pe::Source::read(&file, 0, file.size().into(), &mut |part| {
        program.extend_from_slice(part);
        Ok(())
    }).unwrap();
    crate::resource::test(&program);
    drop((file, program));
    run("lz4", "--version", 0);
    run("lz4", r"-t C:\Test\probe.lz4", 0);
    run("cli-64", "", 2); // sein Skript fehlt, das meldet es selbst
    run("fenster", "pruefen", 0);
    run("steuerung", "", 0);
    run("leisten", "", 0);
    run("pruefung", "fenster", 0);
    run("pruefung", "entladen", 0);
    run("pruefung", "verknuepfungen", 0);
    run("pruefung", "altes", 0);
    run("pruefung", "zertifikate", 0);
    run("pruefung", "kleinigkeiten", 0);
    println!("Test Fremde Programme: OK");
}
/// The second half in a VM of its own, so that both stay well below the time limit
pub fn foreign_more() {
    run("pruefung", "kleinigkeiten-2", 0);
    run("pruefung", "nachbarn", 0);
    run("pruefung", "zeichnen", 0);
    run("pruefung", "direct2d", 0);
    run("pruefung", "absatz", 0);
    run("pruefung", "dom", 0);
    run("pruefung", "verschluesseln", 0);
    run("pruefung", "ereignisse", 0);
    run("pruefung", "abrufen", 0);
    run("pruefung", "gross", 0);
    run("pruefung", "richedit", 0);
    run("pruefung", "spalten", 0);
    run("pruefung", "felder", 0);
    run("pruefung", "ziehen", 0);
    run("pruefung", "bausteine", 0);
    run("pruefung", "winrt", 0);
    run("pruefung", "json", 0);
    run("pruefung", "gehalten", 0);
    run("pruefung", "paketliste", 0);
    let clean = crate::shell::pins::prepare_app();
    run("pruefung", "angeheftet", 0);
    clean();
    run("pruefung", "schreibweise", 0);
    run("pruefung", "menuetasten", 0);
    run("pruefung", "tiefe", 0);
    run("pruefung", "stat", 0);
    run("pruefung", "richtlinien", 0);
    run("pruefung", "lebenszeichen", 0);
    run("pruefung", "abbrechen", 0);
    run("pruefung", "platzhalter", 0);
    run("pruefung", "pseudokonsole", 0);
    for mode in ["ablage", "ablage-lesen", "ablage-kaputt"] {
        run("pruefung", mode, 0);
    }
    println!("Test Fremde Programme 2: OK");
}

/// Der zweite Teil davon: Programme untereinander, Administratorrechte und die Einstellungen. Ein eigener Lauf, damit beide Luft zur
/// Zeitgrenze haben.
/// Was die Karte bekommt, nimmt `run.py` auf und misst es nach.
pub fn sound() {
    super::programs::expect("ton", Status::SUCCESS);
    run("pruefung", "ton", 0);
    // Only here is there a microphone to set and something to play the sample on.
    run("Einstellungen", "/mikrofonklang pruefen", 0);
    println!("Test Ton: OK");
}
/// Pakete des Windows Installers
pub fn installer() {
    use crate::desktop::rights::test_key;
    run("pruefung", "paketdatenbank", 0);
    crate::rights::test_packages();
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    let ends = [("einbau-allein", Token::user()), ("einbau", Token::admin())].map(|(mode, token)| {
        let process = Process::start("pruefung", &file, mode, token).ok().unwrap();
        process.finished.wait(soon(120_000)) && process.status() == Status::SUCCESS
    });
    assert!(ends == [true; 2], "allein und für alle: {ends:?}");
    // Die Fenster eines Pakets kommen vor der Frage. Wer sie schließt, bricht ab.
    let process = Process::start("pruefung", &file, "einbau-fenster", Token::user()).ok().unwrap();
    let end = soon(30_000);
    while !crate::desktop::test_close("Nyu Einbau einrichten") {
        assert!(time::now() < end, "Das Fenster des Pakets kommt nicht");
        scheduler::sleep_until(soon(20));
    }
    assert!(process.finished.wait(soon(60_000)) && process.status() == Status::SUCCESS, "Fenster: 0x{:x}", process.status().0);
    // Ohne Administratorrechte fragt die Karte.
    crate::rights::forget_refusals();
    // Beim Entfernen gibt es keine Warnung, da reichen Pfeil und Enter.
    let (no, yes) = ([(0x1b, None)], [(0x4a, Some('J')), (0x41, Some('a')), (0x0d, None)]);
    for (mode, keys) in [("einbau-nein", &no[..]), ("einbau-ja", &yes), ("einbau-weg", &[(0x27, None), (0x0d, None)])] {
        let process = Process::start("pruefung", &file, mode, Token::user()).ok().unwrap();
        let end = soon(30_000);
        for &(code, c) in keys {
            while !test_key(code, c) {
                assert!(time::now() < end, "{mode}: keine Frage");
                scheduler::sleep_until(soon(2));
            }
        }
        assert!(process.finished.wait(soon(60_000)) && process.status() == Status::SUCCESS, "{mode}: 0x{:x}", process.status().0);
    }
    crate::rights::forget_refusals();
    println!("Test Windows Installer: OK");
}
/// Kein Programm verschwindet still. Gemeldet wird nur, was der Benutzer nicht selbst beendet hat.
fn telling() {
    use crate::desktop::notice::TOLD;
    let path = r"C:\Programme\Einstellungen.exe";
    let file = open(path).unwrap();
    let begin = |arguments, chosen, starter| Process::prepare(process::Launch { name: "Einstellungen", path, file: &file, arguments, directory: r"C:\Benutzer\Nutzer",
        token: alloc::sync::Arc::new(Token::user()), tab: None, session: process::new_session(), ends: [None, None, None], chosen, starter }).ok().unwrap();
    // Aus einem Programm heraus, das schon zu sehen ist: einmal von einem anderen Hersteller, einmal vom selben
    let [other, same] = [r"C:\Programme\Fremd\fremd.exe", r"C:\Programme\Dateien.exe"].map(|path| {
        let program = process::Program::at(path);
        program.sight.show();
        Some(program)
    });
    // Damit endet es gleich selbst, und zwar mit einem Fehler.
    let wrong = "/setze unsinn";
    for (arguments, chosen, starter, shown, touched, stopped, wanted) in [
        (wrong, true, None, false, false, false, Some("ist nicht gestartet")),
        (wrong, true, None, true, false, false, Some("wurde unerwartet beendet")),
        (wrong, false, None, true, false, false, Some("wurde unerwartet beendet")),
        (wrong, true, None, true, true, false, None),
        (wrong, true, None, false, false, true, None),
        (wrong, false, None, false, false, false, None),
        (wrong, false, other, false, false, false, Some("ist nicht gestartet")),
        (wrong, false, same, false, false, false, None),
    ] {
        TOLD.lock().clear();
        let from = starter.is_some();
        let thread = begin(arguments, chosen, starter);
        let process = &thread.process;
        if shown {
            process.program.sight.show();
        }
        if touched {
            process.program.sight.touch();
        }
        if stopped {
            process.terminate(Status(1));
        }
        thread.resume();
        assert!(process.finished.wait(soon(20_000)) && process.status() == Status(1), "{arguments}");
        let told = core::mem::take(&mut *TOLD.lock());
        let case = format!("angeklickt {chosen}, zu sehen {shown}, bedient {touched}, beendet {stopped}, aus einem Programm {from}");
        assert!(told == Vec::from_iter(wanted.map(|what| format!("Einstellungen {what}"))), "{case}: {told:?}");
    }
    println!("Nichts verschwindet still: OK");
}
pub fn together() {
    // Klassen für andere Programme vermittelt COM über die Dienstverwaltung.
    crate::services::start();
    // Was für Links und Dateien gewählt ist, können Programme nicht ändern. Hier wählt der Kernel.
    for (scheme, class) in [("nyuwahl", "Nyu.Wahl"), ("nyuweg", "Nyu.Weg")] {
        let key = format!(r"\Benutzer\Nutzer\Registry\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\{scheme}\UserChoice");
        crate::fat::set_text_value(&key, "ProgId", class).unwrap();
    }
    let key = r"\Benutzer\Nutzer\Registry\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.nyufest\UserChoice";
    crate::fat::set_text_value(key, "ProgId", "Nyu.Wahl").unwrap();
    choosing();
    run("pruefung", "com", 0);
    letters();
    lingering();
    ending();
    telling();
    quick();
    rights();
    // Mit Administratorrechten gilt nicht, was der Benutzer eingestellt hat.
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    let steps = [("zuordnung-admin", true), ("com-admin", true), ("com-probe-an", true), ("com-probe-alle", false), ("com-probe-ab", true)];
    for (mode, admin) in steps {
        let process = Process::start("pruefung", &file, mode, if admin { Token::admin() } else { Token::user() }).ok().unwrap();
        assert!(process.finished.wait(soon(20_000)) && process.status() == Status::SUCCESS, "{mode}");
    }
    crate::input::test_console();
    run("pruefung", "zuordnung-weg", 0);
    println!("Test Miteinander: OK");
}

/// „Öffnen mit“ zeigen die Einstellungen, darum drückt hier der Kernel und nicht das Programm, das gefragt hat.
fn choosing() {
    const CANCEL: &[(u8, char)] = &[(0x1b, '\u{1b}')];
    const OK: &[(u8, char)] = &[(0x0d, '\n')];
    const ALWAYS: &[(u8, char)] = &[(9, '\t'), (9, '\t'), (0x20, ' '), (0x0d, '\n')];
    let process = Process::start("pruefung", &open(r"C:\Programme\pruefung.exe").unwrap(), "zuordnung", Token::user()).ok().unwrap();
    let shown = || crate::desktop::front_title().as_deref() == Some("Öffnen mit");
    for (step, keys) in [CANCEL, OK, ALWAYS, OK, CANCEL].into_iter().enumerate() {
        for wanted in [true, false] {
            let end = soon(20_000);
            while shown() != wanted {
                assert!(process.status() == Status::PENDING && time::now() < end, "Öffnen mit, Frage {step}: {wanted} blieb aus, {:x}", process.status().0);
                scheduler::sleep_until(soon(2));
            }
            if wanted {
                scheduler::sleep_until(soon(50));
                crate::desktop::rights::test_keys(keys);
            }
        }
    }
    assert!(process.finished.wait(soon(20_000)) && process.status() == Status::SUCCESS, "zuordnung: {:x}", process.status().0);
}

/// Der zweite Teil davon: größere Programme und die Laufzeiten von Visual C++. Ein eigener Lauf, damit beide Luft zur Zeitgrenze haben.
pub fn runtimes() {
    run("alltag", "", 0);
    run("manifest", "", 0);
    run("browser", "", 0);
    run("editorhilfen", "", 0);
    run("prozesse", "", 0);
    run("crt", "pruefen", 0);
    run("cpp", "pruefen", 0);
    run("c2013", "pruefen", 0);
    run("cpp2013", "pruefen", 0);
    run("cpp2010", "pruefen", 0);
    run("sprache", "pruefen", 0);
    run("abfangen", "pruefen", 0);
    run("abfangen", "niemand", 0xc000_0005);
    run("sprache", "beenden", 0xc000_0409);
    run("ausnahmen", "", 0);
    run("ausnahmen", "beenden", 3);
    run("ausnahmen", "niemand", 0xe06d_7363);
    interrupt_all();
    run("pruefung", "autostart", 0);
    monitor();
    println!("Test Laufzeiten: OK");
}

/// Dasselbe für 32 Bit. Ausnahmen, Zahlen und Methoden sind dort anders gebaut.
pub fn runtimes_32() {
    run("sprache", "pruefen", 0);
    run("abfangen", "pruefen", 0);
    run("abfangen", "niemand", 0xc000_0005);
    run("sprache", "beenden", 0xc000_0409);
    run("sprache", "niemand", 0xc000_0409);
    run("c2013", "pruefen", 0);
    run("cpp", "pruefen", 0);
    run("cpp2013", "pruefen", 0);
    run("manifest", "", 0);
    run("browser", "", 0);
    println!("Test Laufzeiten: OK");
}

/// Bleibt die Maus auf einem Fenster stehen, erfährt es davon.
fn lingering() {
    let process = Process::start("pruefung", &open(r"C:\Programme\pruefung.exe").unwrap(), "verweilen", Token::user()).ok().unwrap();
    let end = soon(10_000);
    while !crate::desktop::test_point("Verweilen") {
        assert!(time::now() < end, "Das Fenster zum Verweilen fehlt");
        scheduler::sleep_until(soon(20));
    }
    assert!(process.finished.wait(soon(10_000)) && process.status() == Status::SUCCESS, "Verweilen: 0x{:x}", process.status().0);
}

/// Fenster desselben Programms finden einander, aber nicht mit verschiedenen Rechten, in keiner Richtung.
fn letters() {
    run("pruefung", "briefe", 0);
    assert_eq!(crate::desktop::LENT.load(core::sync::atomic::Ordering::Relaxed), 0x12_3456, "Zeichnung des Hilfsprozesses fehlt");
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    let launch = |arguments: &str, admin| {
        Process::start("pruefung", &file, arguments, if admin { Token::admin() } else { Token::user() }).ok().unwrap()
    };
    for admin in [false, true] {
        let before = crate::desktop::open_windows();
        let receiver = launch("briefe-warten", admin);
        let end = soon(10_000);
        let window = loop {
            if let Some(id) = crate::desktop::open_windows().into_iter().find(|id| !before.contains(id)) {
                break id;
            }
            assert!(time::now() < end, "Empfänger fehlt");
            scheduler::sleep_until(soon(2));
        };
        for (sender, wanted) in [(admin, 11), (!admin, 10)] {
            let process = launch(&format!("briefe-fremd {}", window << 4), sender);
            assert!(process.finished.wait(soon(10_000)) && process.status() == Status(wanted), "{admin} {sender}");
        }
        let process = launch("briefe-vorn", admin);
        assert!(process.finished.wait(soon(10_000)) && process.status() == Status::SUCCESS, "nach vorn");
        receiver.terminate(Status(9));
        assert!(receiver.finished.wait(soon(5_000)));
    }
}

/// Ein Programm will Administratorrechte, und hier antwortet der Benutzer.
fn rights() {
    use crate::desktop::rights::test_key;
    crate::signature::test();
    crate::watch::test();
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    let ask = |mode: &str, keys: &[(u8, Option<char>)]| {
        let process = Process::start("pruefung", &file, &format!("rechte {mode}"), Token::user()).ok().unwrap();
        let end = soon(10_000);
        for &(code, c) in keys {
            // Erst zu früh, das zählt nicht. Danach gilt es.
            while !test_key(code, c) {
                assert!(time::now() < end, "{mode}: keine Frage");
                scheduler::sleep_until(soon(2));
            }
        }
        assert!(process.finished.wait(soon(15_000)) && process.status() == Status::SUCCESS, "{mode}: 0x{:x}", process.status().0);
    };
    let (no, yes) = ([(0x1b, None)], [(0x4a, Some('J')), (0x41, Some('a')), (0x0d, None)]);
    crate::rights::forget_refusals();
    ask("ja", &yes);
    ask("verlangt", &yes);
    for _ in 0..3 {
        ask("nein", &no);
    }
    // Nach dem dritten Nein kommt keine Frage mehr.
    ask("nein", &[]);
    crate::rights::forget_refusals();
}

/// Der PC bekommt einen anderen Namen: nur von einem Administrator, dann aber sofort und überall. Danach heißt er wieder wie vorher.
fn renamed() {
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    for (mode, token) in [("name-fremd", Token::user()), ("name", Token::admin()), ("name-fremd", Token::user())] {
        let process = Process::start("pruefung", &file, mode, token).ok().unwrap();
        assert!(process.finished.wait(soon(15_000)) && process.status() == Status::SUCCESS, "{mode}: 0x{:x}", process.status().0);
        assert!(crate::computer::name() == netz::computer::USUAL);
    }
    let events = ereignisse::read_all(&crate::events::list(&Token::admin(), ereignisse::SYSTEM, 0).unwrap());
    let told = |old: &str, new: &str| events.iter().any(|entry| entry.id == ereignisse::kind::RENAMED && entry.texts == [old, new]);
    assert!(told("nyuos", "Workstation-Buero") && told("Workstation-Buero", "nyuos"));
}

/// Getippt, während das Programm noch das Feld wechselt
fn quick() {
    type_into("schnell", 24, || crate::desktop::rights::test_keys(&[(0x41, 'a'), (0x42, 'b'), (0x43, 'c')]));
    type_into("seiten", 25, crate::desktop::rights::test_sides);
}
fn type_into(mode: &str, wanted: u32, press: impl Fn()) {
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    let process = Process::start("pruefung", &file, mode, Token::user()).ok().unwrap();
    let end = soon(10_000);
    while crate::desktop::front() != Some(process.id) {
        assert!(process.status() == Status::PENDING && time::now() < end, "{mode}: kein Fenster, {:x}", process.status().0);
        scheduler::sleep_until(soon(2));
    }
    scheduler::sleep_until(soon(200));
    press();
    assert!(process.finished.wait(soon(5_000)) && process.status() == Status(wanted), "{mode}: {:x}", process.status().0);
}

/// Der PC soll ausgehen: Wer die Frage kennt, endet danach. Wer ablehnt, bleibt. Sonst kommt das gewöhnliche Schließen.
fn ending() {
    use crate::desktop::{close_all, shown_windows, show_time};
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    for (mode, wanted) in [("ende-ja", 21), ("ende-nein", 22), ("ende-offen", 23)] {
        let before = shown_windows();
        let process = Process::start("pruefung", &file, mode, Token::user()).ok().unwrap();
        let end = soon(10_000);
        while shown_windows().iter().filter(|id| !before.contains(id)).count() < 2 {
            assert!(time::now() < end, "{mode}: kein Fenster");
            scheduler::sleep_until(soon(2));
        }
        show_time();
        close_all(true);
        if mode == "ende-nein" {
            assert!(!process.finished.wait(soon(300)), "{mode} endete trotzdem: {}", process.status().0);
            close_all(true);
        }
        assert!(process.finished.wait(soon(10_000)) && process.status() == Status(wanted), "{mode}: {}", process.status().0);
    }
    for _ in 0..20 {
        run("pruefung", "ende-sperre", 24);
    }
}

/// Öffnet ein Programm mit jeder dieser Angaben, wartet auf sein Fenster und schließt es wieder.
fn open_and_close(name: &str, file: &crate::fat::File, all: &[&str]) {
    use crate::desktop::{close_all, shown_windows};
    for page in all {
        let (before, begun) = (shown_windows(), time::now());
        let process = Process::start(name, file, page, Token::user()).ok().unwrap();
        let end = soon(10_000);
        while shown_windows().iter().all(|id| before.contains(id)) {
            assert!(process.status() == Status::PENDING && time::now() < end, "{page}: kein Fenster, {:x}", process.status().0);
            scheduler::sleep_until(soon(2));
        }
        println!("{name} {page}: Fenster nach {} ms", (time::now() - begun) / 1_000_000);
        assert!(!process.finished.wait(soon(600)), "{page} endete: {:x}", process.status().0);
        close_all(true);
        assert!(process.finished.wait(soon(10_000)) && process.status() == Status::SUCCESS, "{page}: {:x}", process.status().0);
    }
}
/// „Dateien“ mit einem vollen Ordner, dem Papierkorb und etwas, das es nicht gibt. Den Ordner legt das Prüfprogramm an.
fn manager() {
    let many = r"C:\Benutzer\Nutzer\Dokumente\viele";
    let file = open(crate::desktop::start::FILES).unwrap();
    open_and_close("Dateien", &file, &["", &format!("\"{many}\""), &format!("/zeigen \"{many}\\Datei 700.txt\""), "/papierkorb", "/netzwerk", "\"C:\\gibt es nicht\""]);
    run("Dateien", &format!("/auftrag loeschen \"{many}\""), 0);
    assert!(open(many).is_err());
}

/// Jeder Bereich des Systemmonitors geht auf, misst ein paar Mal und lässt sich schließen.
fn monitor() {
    let file = open(crate::desktop::start::MONITOR).unwrap();
    // Auch wenn ein paar Programme die CPU voll auslasten, muss er aufgehen, sonst hilft er gerade dann nicht.
    let other = open(r"C:\Programme\endlos.exe").unwrap();
    let busy: Vec<_> = (0..4).map(|_| Process::start("endlos", &other, "", Token::user()).ok().unwrap()).collect();
    open_and_close("Systemmonitor", &file, &["", "/Kerne", "/Apps", "/Benutzer", "/Dienste", "/Verlauf", "/Verlauf CPU", "/Verlauf Datenträger", "/Autostart", "/Blockierte Dateien", "/Prozesse", "/Netzwerk", "/Optionen"]);
    // Jemand anderen abmelden darf nur ein Administrator, und nur ein Konto, das es gibt. Unter der 0 laufen die Dienste.
    let admin = Process::start("endlos", &other, "", Token::admin()).ok().unwrap();
    for (caller, id, wanted) in [(&busy[0], 0, Status::ACCESS_DENIED), (&busy[0], 1000, Status::ACCESS_DENIED), (&admin, 0, Status::NO_SUCH_USER), (&admin, 9999, Status::NO_SUCH_USER)] {
        let result = crate::desktop::lock::end_session(caller, nt::lock::END_OTHER | id << 8);
        assert!(result == Err(wanted), "Konto {id} abmelden: {result:?}");
    }
    let busy = busy.into_iter().chain([admin]);
    for process in busy {
        assert!(process.status() == Status::PENDING, "rechnet nicht mehr");
        process.terminate(Status(1));
        assert!(process.finished.wait(soon(5_000)));
    }
}

/// Strg+C beendet auch, was ein Programm gestartet hat, aber nichts an einer anderen Eingabezeile.
fn interrupt_all() {
    let file = open(r"C:\Programme\prozesse.exe").unwrap();
    let launch = |arguments| Process::start("prozesse", &file, arguments, Token::user()).ok().unwrap();
    let (process, other) = (launch("strg-c"), launch("kind warten"));
    let members = || {
        let mut found = Vec::new();
        scheduler::visit_programs(|thread| if thread.process.session == process.session && !found.contains(&thread.process.id) {
            found.push(thread.process.id);
        });
        found.len()
    };
    let wait_for = |count| {
        let end = soon(5_000);
        while members() != count {
            assert!(time::now() < end, "{} Programme statt {count}", members());
            scheduler::sleep_until(soon(1));
        }
    };
    wait_for(2);
    process::terminate_session(process.session, Status::CONTROL_C_EXIT);
    assert!(process.finished.wait(soon(5_000)) && process.status() == Status::CONTROL_C_EXIT);
    wait_for(0);
    assert!(other.status() == Status::PENDING);
    other.terminate(Status(1));
    assert!(other.finished.wait(soon(5_000)));
}

/// Was eine Installation anlegt und ändert, steht danach in ihrer Spur, samt dem alten Stand.
fn traces() {
    use crate::trace::{read, Kind, FOLDER};
    run("pruefung", "einrichtung", 0);
    let state = read(1).unwrap();
    let find = |name: &str| {
        let path: Vec<u16> = format!(r"\Benutzer\Nutzer\{name}").to_uppercase().encode_utf16().collect();
        state.known.get(&path).map(|known| known.0)
    };
    for (name, wanted) in [("Ziel", Some(Kind::Created)), (r"Ziel\nyu.exe", Some(Kind::Created)), (r"Ziel\nyu.txt", Some(Kind::Created)), ("Vorlaeufig", None), (r"Vorlaeufig\nyu.txt", None),
        ("geaendert.txt", Some(Kind::Changed)), ("abgebildet.txt", Some(Kind::Changed)), ("ersetzt.txt", Some(Kind::Changed)), ("neu.tmp", None), ("kurz.tmp", Some(Kind::Deleted(true))),
        ("geloescht.txt", Some(Kind::Deleted(false))), ("alt.txt", Some(Kind::Deleted(false))), ("helfer.txt", Some(Kind::Created)), ("einstellungen.txt", Some(Kind::Created)),
        ("bleibt.txt", None), ("danach.txt", None), ("nyu-setup.exe", None)] {
        assert!(find(&format!(r"Spur\{name}")) == wanted, "Spur von {name}: {:?} statt {wanted:?}", find(&format!(r"Spur\{name}")));
    }
    assert!(find(r"Registry\Software\Nyu Spur") == Some(Kind::Created) && find(r"Registry\Software\Nyu Spur\=Fassung") == Some(Kind::Created));
    let log = open(&format!(r"{FOLDER}\0001\Spur.txt")).unwrap().load().unwrap();
    let log = alloc::string::String::from_utf8(log).unwrap();
    assert!(log.starts_with("Installation 1\nProgramm\tC:\\Benutzer\\Nutzer\\Spur\\nyu-setup.exe\nBefehl\t") && log.contains(">\t\\Benutzer\\Nutzer\\Spur\\alt.txt\t"), "{log}");
    for name in ["geaendert", "geloescht", "ersetzt", "abgebildet"] {
        let start = format!("~\t\\Benutzer\\Nutzer\\Spur\\{name}.txt\t");
        let numbers: Vec<&str> = log.lines().filter_map(|line| line.strip_prefix(start.as_str())).collect();
        assert!(numbers.len() == 1, "{name}: {log}");
        let old = open(&format!(r"{FOLDER}\0001\Alt\{}", numbers[0])).unwrap().load().unwrap();
        assert!(old == format!("vorher {name}").into_bytes(), "alter Stand von {name}");
    }
    assert!(read(2).is_err(), "zweite Installation");
    crate::trace::test_numbers();
    println!("Test Installation: OK");
}

/// An die Pipe eines Administrators kommt ein gewöhnliches Programm nicht heran, ein anderer Administrator schon.
fn pipe_rights() {
    let file = open(r"C:\Programme\pruefung.exe").unwrap();
    let admin = |mode| Process::start("pruefung", &file, mode, Token::admin()).ok().unwrap();
    let server = admin("leitung-admin");
    run("pruefung", "leitung-fremd", 0);
    for process in [admin("leitung-admin2"), server] {
        assert!(process.finished.wait(soon(20_000)) && process.status() == Status::SUCCESS);
    }
    assert!(crate::pipe::is_quiet(), "Pipe übrig");
}

/// Das Programm eines Administrators lässt sich ansehen, mehr nicht.
fn foreign_processes() {
    let file = open(r"C:\Test\angriff.exe").unwrap();
    let other = Process::start("angriff", &file, "warten", Token::admin()).ok().unwrap();
    run("pruefung", &format!("prozesse-fremd {}", other.id), 0);
    assert!(other.status() == Status::PENDING);
    other.terminate(Status(1));
    assert!(other.finished.wait(soon(5_000)));
}

/// Wer in einen anderen Prozess eingreift, dessen Rechte zählen dort mit.
fn interference() {
    let settings = open(r"C:\Programme\Einstellungen.exe").unwrap();
    let attack = open(r"C:\Test\angriff.exe").unwrap();
    let start = |name: &str, file: &File, line: &str| Process::start(name, file, line, Token::user()).ok().unwrap();
    let [first, second] = [(); 2].map(|()| start("Einstellungen", &settings, "/farbe kaputt"));
    assert!(crate::firewall::is_settings(&first) && inspect::touch(&first, &second).is_ok() && crate::firewall::is_settings(&second));
    // Womit sich Links öffnen, ändern nur sie.
    let chooses = crate::shield::chooses;
    assert!(chooses(&first) && chooses(&second));
    let other = start("angriff", &attack, "warten");
    assert!(!chooses(&other));
    for _ in 0..2 {
        inspect::touch(&other, &first).unwrap();
        assert!(!chooses(&first) && !crate::firewall::is_settings(&first) && first.touched.lock().len() == 1);
    }
    // Wer betroffen ist, reicht es weiter, auch an sein eigenes Programm.
    inspect::touch(&first, &second).unwrap();
    assert!(!crate::firewall::is_settings(&second) && second.touched.lock().len() == 1 && other.touched.lock().is_empty());
    // An den Speicher kommt nur dasselbe Programm, und nur, wenn beide gleich viel dürfen.
    let twin = start("angriff", &attack, "warten");
    let stranger = super::programs::start("warten");
    let above = Process::start("angriff", &attack, "warten", Token::admin()).ok().unwrap();
    const INSIDE: u32 = nt::access::PROCESS_CREATE_THREAD | nt::access::PROCESS_VM_OPERATION | nt::access::PROCESS_VM_READ
        | nt::access::PROCESS_VM_WRITE | nt::access::PROCESS_DUP_HANDLE;
    let inside = |own: &alloc::sync::Arc<Process>, other: &Process| inspect::find(own, other.id.into()).ok().unwrap().1 & INSIDE;
    assert!(inside(&other, &twin) == INSIDE && inside(&other, &stranger) == 0 && inside(&stranger, &other) == 0 && inside(&other, &above) == 0);
    assert!(!inspect::may_map(&other, &stranger, nt::access::PROCESS_QUERY_LIMITED) && inspect::may_map(&other, &twin, nt::access::PROCESS_QUERY_LIMITED));
    [&other, &twin, &stranger, &above].iter().for_each(|process| process.terminate(Status(1)));
    [first, second, other, twin, stranger, above].iter().for_each(|process| assert!(process.finished.wait(soon(10_000))));

    crate::firewall::test();
    let waits = super::programs::start("warten");
    crate::firewall::filters::test(&waits);
    waits.terminate(Status(1));
    assert!(waits.finished.wait(soon(10_000)));
    // Der Netzwerkverlauf zweier Benutzer
    let mut second = Token::user();
    second.user = crate::security::Sid::account(1077);
    let mine = start("Einstellungen", &settings, "/farbe kaputt");
    let theirs = Process::start("Einstellungen", &settings, "/farbe kaputt", second).ok().unwrap();
    let other = start("angriff", &attack, "warten");
    crate::history::test(&mine, &theirs, &other);
    [&mine, &theirs, &other].iter().for_each(|process| process.terminate(Status(1)));
    [mine, theirs, other].iter().for_each(|process| assert!(process.finished.wait(soon(10_000))));
    // Starten und lesen, schreiben, belegen, Thread, Handle: Jeder Weg hinein fällt auf.
    for (way, expected) in [(0, 0), (1, 0), (2, 1), (3, 1), (4, 1), (5, 1)] {
        let other = start("angriff", &attack, &format!("eingreifen {way}"));
        let limit = soon(10_000);
        let child = loop {
            let mut child = None;
            scheduler::visit_programs(|thread| if thread.process.parent == other.id {
                child = Some(thread.process.clone());
            });
            // Danach senkt es die Priorität seines Kinds.
            if let Some(child) = child.filter(|child| child.priority().0 == 1) {
                break child;
            }
            assert!(time::now() < limit && other.status() == Status::PENDING, "Weg {way} klappt nicht");
            scheduler::sleep_until(soon(5));
        };
        // Wer es gestartet hat, kommt auch später noch heran, dasselbe Programm ein zweites Mal gestartet nicht.
        let twin = start("angriff", &attack, "warten");
        assert!(!child.program.is_same_file(&other.program) && inside(&other, &child) == INSIDE && inside(&twin, &child) == 0 && inside(&child, &other) == 0);
        twin.terminate(Status(1));
        assert!(twin.finished.wait(soon(5_000)));
        assert!(child.touched.lock().len() == expected, "Weg {way}: {}", child.touched.lock().len());
        [child, other].iter().for_each(|process| {
            process.terminate(Status(1));
            assert!(process.finished.wait(soon(5_000)));
        });
    }
}

/// Unser Prüfprogramm, es braucht nur unsere eigenen Bibliotheken.
/// Was ein Programm darf und was nicht: Jobs, Tokens, fremder Speicher, eigene Desktops, Schutzregeln und Zugriffslisten
pub fn permits() {
    run("pruefung", "jobs", 0);
    run("pruefung", "tokens", 0);
    run("pruefung", "fremd", 0);
    run("pruefung", "desktops", 0);
    run("pruefung", "regeln", 0);
    run("pruefung", "regeln-wirkung", 0);
    run("pruefung", "listen", 0);
    run("pruefung", "container", 0);
    interference();
    println!("Test Rechte: OK");
}

/// Die Dienstverwaltung läuft wie nach dem Start des PCs, Dienste sind Teile von `pruefung.exe`.
pub fn services() {
    use crate::services;
    let admin = |mode: &str| {
        let file = open(r"C:\Programme\pruefung.exe").unwrap();
        let process = Process::start("pruefung", &file, mode, Token::admin()).ok().unwrap();
        assert!(process.finished.wait(soon(20_000)), "{mode} hängt");
        assert!(process.status() == Status::SUCCESS, "{mode}: 0x{:x}", process.status().0);
    };
    services::start();
    admin("dienste-verwalten");
    admin("dienste-werkzeuge");
    service_orders();
    run("pruefung", "dienste-fragen", 0);
    run("pruefung", "dienste-fremd", 0);
    // Aufgaben laufen nur für jemanden, der angemeldet ist.
    crate::shell::arrive(crate::accounts::current().id);
    admin("fern");
    run("pruefung", "fern", 0);
    admin("fern-dienst-nutzen");
    run("pruefung", "fern-dienst-fremd", 0);
    admin("fern-dienst-weg");
    admin("planer");
    run("pruefung", "planer-fremd", 0);
    // Abmelden beendet nur, was der Benutzer gestartet hat.
    process::terminate_all(Some(crate::accounts::current().id), Status::SUCCESS);
    services::crash();
    admin("dienste-danach");
    admin("planer-danach");
    let begin = time::now();
    services::shut_down();
    // Alle melden sich ab, also wartet niemand bis zum Ende der Geduld.
    assert!(time::now() - begin < 4 * time::SECOND, "Ein Dienst hält das Ausschalten auf");
    let limit = soon(2000);
    while process::terminate_all(Some(services::SEAT), Status::SUCCESS) {
        assert!(time::now() < limit, "Ein Dienst läuft noch");
        scheduler::sleep_until(soon(10));
    }
    // Alles davon steht im Ereignisprotokoll, geschrieben von der Dienstverwaltung.
    let events = ereignisse::read_all(&crate::events::list(&Token::admin(), ereignisse::SYSTEM, 0).unwrap());
    use ereignisse::kind::{SERVICE_ADDED, SERVICE_CRASHED, SERVICE_REMOVED, SERVICE_RUNNING, SERVICE_STOPPED};
    for id in [SERVICE_ADDED, SERVICE_RUNNING, SERVICE_STOPPED, SERVICE_CRASHED, SERVICE_REMOVED] {
        assert!(events.iter().any(|event| event.id == id && event.program.ends_with("services.exe") && event.texts[0].starts_with("Nyu")), "Ereignis {id} fehlt");
    }
    let text = open(r"C:\Windows\Temp\dienst-NyuAuto.txt").unwrap().load().unwrap();
    assert!(text.ends_with("gemeinsame 0\nPC geht aus\n".as_bytes()), "{}", alloc::string::String::from_utf8_lossy(&text));
    println!("Test Dienste: OK");
}

/// Die Räume der KI-Agenten: Was hineinsoll, geht hinein, und heraus kommt nichts. Angegriffen wird mit `pruefung`, siehe dort `agent.rs`.
pub fn agents() {
    use crate::agents;
    use netz::agent::{read_all, Rules, Target};
    let documents = r"C:\Benutzer\Nutzer\Dokumente";
    let start = |number: u32, arguments: &str| agents::start(number, None, arguments).unwrap_or_else(|status| panic!("Agent {number} {arguments}: {}", status.text()));
    let finish = |process: &Process, what: &str| {
        assert!(process.finished.wait(soon(30_000)), "{what} hängt");
        assert!(process.status() == Status::SUCCESS, "{what}: 0x{:x}", process.status().0);
    };
    let wait_for = |path: &str| {
        let limit = soon(10_000);
        while open(path).is_err() {
            assert!(time::now() < limit, "{path} kommt nicht");
            scheduler::sleep_until(soon(20));
        }
    };
    let rules = |more: &str| format!("name Prüfung\ndatei C:\\Programme\\pruefung.exe\nspeicher 1024\n{more}");
    run("pruefung", "agent-vorbereiten", 0);
    // Was niemand einem Agenten geben kann, auch nicht aus Versehen
    for folder in [r"C:\Windows", r"C:\Windows\System32", r"C:\Programme", r"C:\ProgramData", r"C:\Benutzer", r"C:\Benutzer\Nutzer", r"C:\Benutzer\Nutzer\.ssh", r"C:\Benutzer\Nutzer\AppData",
        r"C:\Benutzer\Nutzer\AppData\Local\Temp", r"C:\Benutzer\Nutzer\Registry"] {
        let result = agents::test_agent(&rules(&format!("lesen {folder}\n")));
        assert!(result == Err(Status::ACCESS_DENIED), "{folder}: {result:?}");
    }
    assert!(agents::test_agent(&rules(&format!("lesen {documents}\\fehlt\n"))) == Err(Status::OBJECT_NAME_NOT_FOUND));
    assert!(agents::test_agent(&rules(&format!("ändern {documents}\\projekt\nlesen {documents}\\projekt\\unter\n"))) == Err(Status::INVALID_PARAMETER));
    assert!(agents::test_agent(&rules("").replace("pruefung.exe", "fehlt.exe")) == Err(Status::OBJECT_NAME_NOT_FOUND));
    let one = rules(&format!("ändern {documents}\\projekt\nlesen {documents}\\nurlesen\nziel server.test:80\n"));
    let made = [agents::test_agent(&one), agents::test_agent(&rules(""))];
    assert!(made == [Ok(1), Ok(2)], "{made:?}");
    let saved = read_all(core::str::from_utf8(&open(r"C:\Windows\Agenten.txt").unwrap().load().unwrap()).unwrap());
    assert!(saved.len() == 2 && saved[0].1.write() == Rules { user: saved[0].1.user, ..Rules::read(&one).unwrap() }.write());

    let program = open(r"C:\Programme\pruefung.exe").unwrap();
    let outside = Process::start("pruefung", &program, "agent-draussen", Token::user()).ok().unwrap();
    agents::test_change(2, |rules| rules.folders.push(netz::agent::Folder { path: format!("{documents}\\nebenan"), changes: true }));
    let neighbour = start(2, "agent-nachbar");
    wait_for(&format!("{documents}\\nebenan\\bereit"));
    wait_for(&format!("{documents}\\nebenan\\nachbar"));
    finish(&start(1, &format!("agent-drin {} {}", outside.id, neighbour.id)), "agent-drin");
    finish(&start(1, "agent-netz"), "agent-netz");

    // Nehmen wirkt sofort, auch wenn er läuft.
    agents::test_change(1, |rules| rules.targets.push(Target::read("127.0.0.1:4100").unwrap()));
    let running = start(1, "agent-entzug");
    wait_for(&format!("{documents}\\projekt\\laeuft"));
    agents::test_change(1, |rules| {
        rules.targets.pop();
        rules.folders.clear();
    });
    finish(&running, "agent-entzug");
    println!("Agent, Entzug: OK");

    agents::test_change(1, |rules| rules.memory = 64);
    finish(&start(1, "agent-speicher"), "agent-speicher");
    agents::test_change(1, |rules| rules.memory = 1024);
    // Alles stoppen: auch, was sich gerade noch vermehrt
    let first = start(1, "agent-viele");
    scheduler::sleep_until(soon(1500));
    assert!(agents::running(1) > 3, "Nur {} Programme", agents::running(1));
    agents::stop_all(crate::accounts::current().id);
    let limit = soon(5000);
    while agents::running(1) + agents::running(2) != 0 {
        assert!(time::now() < limit, "Nach dem Stoppen laufen noch {}", agents::running(1));
        scheduler::sleep_until(soon(10));
    }
    assert!(first.status() != Status::PENDING && neighbour.status() != Status::PENDING && outside.status() == Status::PENDING);
    scheduler::sleep_until(soon(300));
    assert!(agents::running(1) == 0, "Einer ist entkommen");
    // Danach geht es von vorn.
    agents::test_change(1, |rules| rules.targets = [Target::read("server.test:80").unwrap()].into());
    finish(&start(1, "agent-netz"), "agent-netz, noch einmal");

    // Nachfragen: ein Nein, ein Ja bis zum Ende und eins für immer. Nach dem Nein fragt er nicht noch einmal, sonst träfen die Tasten die falsche Karte.
    agents::test_card();
    agents::test_change(1, |rules| (rules.targets, rules.asks) = (Default::default(), true));
    let asking = start(1, "agent-fragt");
    let limit = soon(30_000);
    let tab = (9, None);
    for (code, c) in [(0x1b, None), (0x27, None), (0x0d, None), tab, tab, tab, (0x20, Some(' ')), tab, tab, (0x0d, None)] {
        while !crate::desktop::rights::test_key(code, c) {
            assert!(time::now() < limit && !asking.finished.is_set(), "Keine Frage, Ergebnis 0x{:x}", asking.status().0);
            scheduler::sleep_until(soon(2));
        }
    }
    finish(&asking, "agent-fragt");
    let saved = read_all(core::str::from_utf8(&open(r"C:\Windows\Agenten.txt").unwrap().load().unwrap()).unwrap());
    assert!(saved[0].1.targets == [Target::read("127.0.0.1:4100").unwrap()], "{:?}", saved[0].1.targets);
    println!("Agent, Nachfragen: OK");
    outside.terminate(Status::SUCCESS);
    println!("Test Agenten: OK");
}

/// So ändert der Systemmonitor Dienste. Entscheiden muss die Dienstverwaltung, und was zum System gehört, bleibt in Ruhe.
fn service_orders() {
    let order = |name: &str, path: &str, line: &str, token: Token, wanted: u32| {
        let process = Process::start(name, &open(path).unwrap(), line, token).ok().unwrap();
        assert!(process.finished.wait(soon(40_000)), "{line} hängt");
        assert!(process.status() == Status(wanted), "{line}: {}", process.status().0);
    };
    let tool = |line: &str| order("sc", r"C:\Windows\System32\sc.exe", line, Token::admin(), 0);
    let monitor = |line: &str, token: Token, wanted: u32| order("Systemmonitor", crate::desktop::start::MONITOR, line, token, wanted);
    tool("create NyuMonitor binPath= \"C:\\Programme\\pruefung.exe dienst NyuMonitor\"");
    tool(r"create NyuSystem binPath= C:\Windows\System32\cmd.exe");
    monitor("/dienst starten NyuMonitor", Token::user(), 5);
    monitor("/dienst start-aus NyuMonitor", Token::user(), 5);
    for (line, wanted) in [("starten NyuMonitor", 0), ("neustarten NyuMonitor", 0), ("anhalten NyuMonitor", 0), ("nach-absturz-starten NyuMonitor", 0), ("start-verzögert NyuMonitor", 0),
        ("start-aus NyuMonitor", 0), ("starten NyuMonitor", 1058), ("start-aus NyuSystem", 5)] {
        monitor(&format!("/dienst {line}"), Token::admin(), wanted);
    }
    tool("delete NyuMonitor");
    tool("delete NyuSystem");
}

/// Skripte und die kleinen Programme, die sie aufrufen, Zeile für Zeile wie beim echten `cmd.exe`
pub fn scripts() {
    for script in ["args", "echo1", "ende", "exit", "falsch2", "for", "gross", "lokal", "pfeife", "rechnen", "sprung", "struktur", "variablen", "verbinden", "wenn", "zusatz", "werkzeuge", "umfehler", "luecken", "register", "einlesen", "crt"] {
        run("pruefung", &format!("befehle-{script}"), 0);
    }
    // Gehört zur Verschlüsselung in `foreign`, dort würde die Zeit knapp.
    run("pruefung", "schluessel", 0);
    run("pruefung", "drucken", 0);
    println!("Test Skripte: OK");
}

/// Mehrere Bildschirme und Dateimanager, beides braucht viel Zeit.
pub fn surface() {
    crate::desktop::test_large();
    crate::desktop::test_screens();
    crate::desktop::plug(&[(1024, 768)]);
    run("pruefung", "schirme", 0);
    run("pruefung", "zweiter", 0);
    crate::desktop::plug(&[]);
    crate::desktop::test_desk(|| assert!(start(r"C:\Windows\System32\cmd.exe", r"/c echo hallo> C:\Benutzer\Nutzer\Desktop\neu.txt") == Status::SUCCESS));
    bar_heights();
    editor();
    println!("Test Oberfläche: OK");
}
/// Der Editor für Sperrbild und Anmelden. Kaputtes in der Registry darf danach das Anmelden nicht stören, der Rest davon gilt.
fn editor() {
    use nt::lock::*;
    use core::sync::atomic::Ordering::Relaxed;
    let first = crate::desktop::lock_look();
    crate::desktop::STARTING.store(true, Relaxed);
    run("Einstellungen", "/editor pruefen", 0);
    run("Einstellungen", "/einrichten pruefen", 0);
    run("Einstellungen", "/mikrofonklang pruefen", 0);
    crate::desktop::STARTING.store(false, Relaxed);
    println!("Test Editor allein: OK");
    let reg = |line: &str| assert!(start(r"C:\Windows\System32\reg.exe", &format!(r"{line} /f")) == Status::SUCCESS, "{line}");
    let set = |name: &str, kind: &str, value: &str| reg(&format!(r#"add HKCU\Software\NyuOS\Sperrbild /v {name} /t {kind} /d "{value}""#));
    let auto = [AUTO; 2].map(|at| format!("{at}")).join(" ");
    let spots = |last: &str| format!("{} {last}", [auto.as_str(); SPOTS - 1].join(" "));
    // Richtig gespeichert gilt es, sonst nicht. Eine Zahl zu viel, eine zu große, Buchstaben oder Bytes: Nichts davon hält etwas auf.
    for (name, kind, value, moved) in [("Stellen", "REG_SZ", spots("60 60"), true), ("Stellen", "REG_SZ", spots("60 60 60"), false), ("Stellen", "REG_SZ", spots("60 1001"), false), ("Stellen", "REG_SZ", "Unsinn".into(), false),
        ("Stellen", "REG_BINARY", "ffd8ff".into(), false), ("Stellen", "REG_SZ", spots("60 60"), true), ("Effekte", "REG_SZ", "99 1 1 1".into(), true), ("Gemalt", "REG_BINARY", "ffffffff".into(), true), ("Tempo", "REG_SZ", "500 1 1".into(), true),
        ("Groesse", "REG_DWORD", "4000000000".into(), true)] {
        set(name, kind, &value);
        crate::shell::apply_settings();
        let look = crate::desktop::lock_look();
        assert!(look.is_fine() && (look.spots[SPOT_POWER] == [60, 60]) == moved && look.shows == first.shows && look.pace == first.pace, "{name} = {value}: {look:?}");
    }
    reg(r"delete HKCU\Software\NyuOS\Sperrbild");
    crate::shell::apply_settings();
    assert!(crate::desktop::lock_look() == first, "{:?}", crate::desktop::lock_look());
    println!("Test Editor: OK");
}
/// Beim Anmelden gilt wieder, was gespeichert ist. Gibt es die Höhe darin nicht, bleibt der Rest erhalten.
fn bar_heights() {
    use nt::option::*;
    let (low, high) = (bar_height_bits(BAR_LOW), bar_height_bits(BAR_HIGH));
    let rest = BAR_LEFT | BAR_SECONDS;
    for (stored, wanted) in [(low, low), (high | rest, high | rest), (BAR_HEIGHT | rest, rest), (11 << 20 | rest, rest), (rest, rest), (0, 0)] {
        let command = format!(r"add HKCU\Software\NyuOS\Taskleiste /v Aussehen /t REG_DWORD /d {stored} /f");
        assert!(start(r"C:\Windows\System32\reg.exe", &command) == Status::SUCCESS);
        crate::shell::apply_settings();
        assert!(crate::desktop::bar_look() == wanted, "{stored:#x}: {:#x} statt {wanted:#x}", crate::desktop::bar_look());
    }
}
/// „Dateien“ zeigt einen Ordner auf einem Server, der mittendrin verstummt, und nimmt trotzdem jeden Tastendruck an.
fn still(process: &Process) {
    use crate::desktop::{close_all, press_f5, shown_windows};
    let end = soon(30_000);
    while shown_windows().is_empty() {
        assert!(process.status() == Status::PENDING && time::now() < end, "„Dateien“ zeigt kein Fenster");
        scheduler::sleep_until(soon(10));
    }
    // So lange, dass auch der erste neue Versuch nach der Pause dabei ist
    let (mut slowest, end) = (0, soon(30_000));
    scheduler::sleep_until(soon(1_000));
    while time::now() < end && process.status() == Status::PENDING {
        slowest = slowest.max(press_f5());
        scheduler::sleep_until(soon(100));
    }
    println!("„Dateien“ mit stillem Server: höchstens {} ms", slowest / 1_000_000);
    assert!(slowest < 1_500_000_000, "„Dateien“ hängt");
    close_all(true);
}
/// Laufwerke im Netz. Der Dateiserver steht in `gegensmb.py`.
pub fn shares(part: &str) {
    use crate::shares;
    let user = Token::user();
    let limited = user.contained(crate::security::Container::new(crate::security::Sid::new(15, &[2, 9, 2, 3, 4, 5, 6, 7]), Vec::new()).unwrap()).unwrap();
    assert!(shares::query(&limited, "") == Err(Status::ACCESS_DENIED) && shares::query(&user, "") == Ok("".into()));
    let program = open(r"C:\Programme\pruefung.exe").unwrap();
    let process = Process::start("pruefung", &program, part, Token::user()).ok().unwrap();
    crate::firewall::trust(&process).unwrap();
    if part == "freigaben-still" {
        still(&process);
    }
    assert!(process.finished.wait(soon(150_000)), "{part} hängt");
    assert!(process.status() == Status::SUCCESS, "{part}: 0x{:x}", process.status().0);
    // Verbindungen gehören dem Benutzer, nicht dem Programm. In einen Container kommen sie trotzdem nicht.
    assert!(shares::drives(&user) == 1 << 25, "Z: fehlt nach {part}");
    let path: Vec<u16> = r"Z:\Liesmich.txt".encode_utf16().collect();
    assert!(matches!(shares::target(&path, &user), Some(Ok(_))) && matches!(shares::target(&path, &limited), None | Some(Err(Status::ACCESS_DENIED))));
    shares::signed_out(crate::accounts::current().id);
    assert!(shares::drives(&user) == 0 && shares::query(&user, "") == Ok("".into()));
    println!("Test Freigaben: OK");
}
/// Das Fenster „Verbinden“, nur mit der Tastatur bedient: falsches Kennwort, Abbrechen, ein Laufwerk und ein Gerät, das nie antwortet.
pub fn connecting() {
    use crate::{desktop::{close_all, front_height, rights::test_keys, shown_windows}, shares};
    let user = Token::user();
    let file = open(crate::desktop::start::FILES).unwrap();
    // Der Punkt hat seine eigene Taste, seine Nummer im Zeichensatz wäre Entf.
    let keys = |line: &str| test_keys(&line.chars().map(|c| (if c == '.' { 0xbe } else { c.to_ascii_uppercase() as u8 }, c)).collect::<Vec<_>>());
    let height = || front_height().map_or(0, |found| found.1);
    let wait = |what: &str, seconds: u64, done: &dyn Fn() -> bool| {
        let (begun, end) = (time::now(), soon(1000 * seconds));
        while !done() {
            assert!(time::now() < end, "Verbinden: {what} kommt nicht, Höhe {}", height());
            scheduler::sleep_until(soon(5));
        }
        println!("Verbinden: {what} nach {} ms", (time::now() - begun) / 1_000_000);
    };
    let launch = |arguments: &str| {
        let process = Process::start("Dateien", &file, arguments, Token::user()).ok().unwrap();
        crate::firewall::trust(&process).unwrap();
        wait("Fenster", 15, &|| crate::desktop::front() == Some(process.id) && crate::desktop::shows(process.id));
        scheduler::sleep_until(soon(500));
        process
    };
    let ends = |process: &Process, seconds: u64| assert!(process.finished.wait(soon(1000 * seconds)) && process.status() == Status::SUCCESS, "Verbinden endet nicht: {:x}", process.status().0);
    let signed_in = || shares::query(&user, "").unwrap().contains(r"\\nas.test\|Nutzer|");

    // Ein falsches Kennwort, dann das richtige. Wer danach abbricht, ist auch nicht angemeldet.
    let process = launch("/verbinden");
    let form = height();
    keys("nas.test\tNutzer\tfalsch\r");
    wait("falsches Kennwort", 20, &|| height() != form);
    let login = height();
    assert!(!signed_in());
    keys("Käsekuchen 7\r");
    wait("Freigaben", 20, &|| height() != login);
    assert!(signed_in());
    keys("\x1b");
    ends(&process, 10);
    assert!(shares::query(&user, "") == Ok("".into()), "Abgebrochen und trotzdem angemeldet");

    // Steht die Freigabe schon in der Adresse, reicht danach Enter.
    let process = launch(r"/verbinden \\nas.test\Archiv");
    keys("Nutzer\tKäsekuchen 7\r");
    wait("Freigaben", 20, &|| height() != form);
    assert!(shares::drives(&user) == 0);
    keys("\r");
    ends(&process, 20);
    assert!(shares::drives(&user) == 1 << 25 && shares::query(&user, "").unwrap().starts_with(r"Z|\\nas.test\Archiv|Nutzer|"), "Z: fehlt");
    shares::signed_out(crate::accounts::current().id);

    // Es antwortet nie: Abbrechen wirkt sofort, sonst hört es von selbst auf. Geschlossen ist es auch dann gleich, wenn noch etwas unterwegs ist.
    let before = shown_windows();
    let process = launch(r"/verbinden \\stumm.test");
    let form = height();
    keys("Nutzer\tegal\r");
    scheduler::sleep_until(soon(1_000));
    keys("\x1b");
    scheduler::sleep_until(soon(300));
    assert!(process.status() == Status::PENDING && height() == form, "Abbrechen schließt das Fenster");
    keys("\r");
    wait("Störung", 30, &|| height() != form);
    keys("\r");
    scheduler::sleep_until(soon(500));
    close_all(true);
    wait("Schließen", 2, &|| shown_windows().iter().all(|id| before.contains(id)));
    ends(&process, 30);
    assert!(shares::query(&user, "") == Ok("".into()));
    println!("Test Verbinden: OK");
}
/// Dateimanager und Speicherplatz
pub fn files() {
    run("pruefung", "dateimanager", 0);
    let space = open(r"C:\Programme\Speicherplatz.exe").unwrap();
    open_and_close("Speicherplatz", &space, &["", "\"C:\\Benutzer\"", "/Dateiarten", "/Größte Dateien", "/Ordner", "\"C:\\gibt es nicht\""]);
    crate::shell::test_disk();
    let photos = open(r"C:\Programme\Fotos.exe").unwrap();
    open_and_close("Fotos", &photos, &["", "\"C:\\gibt es nicht.jpg\""]);
    println!("Test Dateien: OK");
}
/// The second half in a VM of its own: previews, archives of other programs, the window of "Dateien" and the Admin Center
pub fn files_more() {
    run("pruefung", "dateivorschau", 0);
    run("pruefung", "dateiarchive", 0);
    manager();
    let center = open(r"C:\Programme\Admin Center.exe").unwrap();
    open_and_close("Admin Center", &center, &["", "/dienste", "/ereignisse", "/ereignisse sicherheit", "/benutzer", "/geräte", "/firewall", "wf.msc", "/aufgaben", "taskschd.msc", "/automationen", "/variablen", "/hosts", "services.msc", "devmgmt.msc"]);
    let viewer = open(r"C:\Windows\System32\eventvwr.exe").unwrap();
    open_and_close("eventvwr", &viewer, &[""]);
    println!("Test Dateien 2: OK");
}

/// Eigene Ordner und neue Programme auf einem anderen Laufwerk
fn moved_places() {
    let settings = |line: &str, who| {
        let process = Process::start("Einstellungen", &open(r"C:\Programme\Einstellungen.exe").unwrap(), line, who).ok().unwrap();
        assert!(process.finished.wait(soon(20_000)), "{line} hängt");
        process.status().0
    };
    let home = || crate::fat::make_home("Nutzer", &crate::security::Sid::first_user()).unwrap();
    run("pruefung", "orte", 0);
    run("pruefung", "orte-anlegen", 0);
    for (line, code) in [("/ort Dokumente X:", 3), ("/ort Unsinn D:", 87), (r"/ort Dokumente C:\Windows\Dokumente", 87), ("/ort Dokumente", 87)] {
        let status = settings(line, Token::user());
        assert!(status == code, "{line}: {status}");
    }
    run("pruefung", "orte-ansehen C:", 0);
    // Das Anmelden legt den alten Ordner nicht wieder an.
    for letter in ["D:", "C:"] {
        let status = settings(&format!("/ort Dokumente {letter}"), Token::user());
        assert!(status == 0, "Umzug nach {letter}: {status}");
        home();
        run("pruefung", &format!("orte-ansehen {letter}"), 0);
    }
    // Neue Programme stellt nur um, wer Administratorrechte hat.
    assert!(settings("/programme D:", Token::user()) != 0 && crate::accounts::programs() == r"C:\Programme");
    for letter in ["D:", "C:"] {
        let status = settings(&format!("/programme {letter}"), Token::admin());
        assert!(status == 0, "Neue Programme auf {letter}: {status}");
        run("pruefung", &format!("orte-programme {letter}"), 0);
    }
    assert!(crate::accounts::all_programs() == [r"C:\Programme", r"D:\Programme"]);
    println!("Test Standardorte: OK");
}
pub fn run_own() {
    for mode in ["speicher", "texte", "ausnahmen", "threads", "dateien", "meldungen", "schirme", "modi", "system", "strgc", "crt", "winsock", "leitungen", "prozesse", "symbole", "firmware", "kopieren", "papierkorb", "laufwerke"] {
        run("pruefung", mode, 0);
    }
    renamed();
    traces();
    pipe_rights();
    moved_places();
    foreign_processes();
    run("pruefung", "registry-fremd", 0); // was "system" hinterlassen hat
    run("pruefung", "doppelt", 0xc000_0374); // Heap beschädigt
    let old = r"C:\Test\alt.exe";
    let head = crate::pe::head(&open(old).unwrap()).unwrap();
    let at = u32::from_le_bytes(*head[0x3c..].first_chunk().unwrap()) as usize;
    let narrow = head[at + 4..at + 6] == [0x4c, 1];
    assert!(start(old, "alt") == if narrow { Status::SUCCESS } else { Status::HEAP_CORRUPTION }, "Alte Programme und falsches Freigeben");
    run("pruefung", "ueberlauf", 0xc000_00fd);
    run("pruefung", "absturz", 0xc000_0005);
    run("pruefung", "wirft", 0xe012_3456);
    run("pruefung", "filter", 0xe012_3456);
    run("pruefung", "ende", 77);
    run("pruefung", "strgc-ende", 0xc000_013a);
    assert!(start(r"C:\Test\funktion.exe", "texte") == Status::ENTRYPOINT_NOT_FOUND);
    assert!(start(r"C:\Test\bibliothek.exe", "texte") == Status::DLL_NOT_FOUND);
    for name in ["fehlt", "fassung"] {
        assert!(start(&format!(r"C:\Programme\paket-{name}.exe"), "texte") == Status::SXS_CANT_GEN_ACTCTX, "Paket {name}");
    }
    // Beschädigte Bibliotheken dürfen das Programm beenden, aber nie hängen lassen.
    for i in 0..48 {
        start(r"C:\Programme\pruefung.exe", &format!(r"laden C:\Test\kaputt\k{i}.dll"));
    }
    for i in 0..6 {
        run("pruefung", &format!(r"ablehnen C:\Test\kaputt\g{i}.dll"), 0);
    }
    println!("Test Windows-Bibliotheken: OK");
}
