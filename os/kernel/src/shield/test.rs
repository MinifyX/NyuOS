// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Virenschutz mit dem echten Dienst, aber nur mit harmlosen Mustern. Die Prüfdatei EICAR entsteht erst hier und nur im
//! Arbeitsspeicher, damit sie auf keinem Datenträger des Rechners liegt, auf dem die Tests laufen.
use super::*;
use crate::{fat::Request, scheduler::sleep_until, selftest::disk::open};
use nt::{access::FILE_ALL, FILE_OPEN_IF};

/// Die 68 Zeichen von EICAR, jedes mit 0x5a verrechnet
const EICAR: [u8; 68] = [2, 111, 21, 123, 10, 127, 26, 27, 10, 1, 110, 6, 10, 0, 2, 111, 110, 114, 10, 4, 115, 109, 25, 25, 115, 109, 39, 126, 31, 19, 25, 27, 8, 119, 9, 14, 27, 20, 30, 27, 8, 30, 119, 27, 20,
    14, 19, 12, 19, 8, 15, 9, 119, 14, 31, 9, 14, 119, 28, 19, 22, 31, 123, 126, 18, 113, 18, 112];

/// So viele Aufträge gab es bisher.
pub static ORDERS: AtomicU32 = AtomicU32::new(0);
fn soon(milliseconds: u64) -> u64 {
    time::now() + milliseconds * MILLISECOND
}
fn until(what: &str, milliseconds: u64, mut done: impl FnMut() -> bool) {
    let limit = soon(milliseconds);
    while !done() {
        assert!(time::now() < limit, "Virenschutz: {what} dauert zu lange");
        sleep_until(soon(5));
    }
}
fn start_as(path: &str, arguments: &str, token: Token) -> Result<Arc<Process>, Status> {
    let name = path.rsplit('\\').next().unwrap().trim_end_matches(".exe");
    let file = open(path)?;
    Process::launch(Launch { name, path, file: &file, arguments, directory: r"C:\Benutzer\Nutzer", token: Arc::new(token), tab: None, session: process::new_session(),
        ends: [None, None, None], chosen: false, starter: None })
}
fn run(path: &str, arguments: &str, token: Token) {
    let process = start_as(path, arguments, token).unwrap_or_else(|status| panic!("{path} {arguments}: {}", status.text()));
    assert!(process.finished.wait(soon(20_000)), "{path} {arguments} hängt");
    assert!(process.status() == Status::SUCCESS, "{path} {arguments}: 0x{:x}", process.status().0);
}
fn write(path: &str, bytes: &[u8]) {
    put(&create(path), 0, bytes);
}
fn create(path: &str) -> File {
    let (file, ..) = fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), None, &Request { access: FILE_ALL, share: 0, disposition: FILE_OPEN_IF, ..Request::reading() }).ok().unwrap();
    file
}
fn put(file: &File, at: u64, bytes: &[u8]) {
    let mut done = 0;
    file.write(fat::Start::At(at), bytes.len() as u64, |place| {
        place.copy_from_slice(&bytes[done..done + place.len()]);
        done += place.len();
        Ok(())
    }).unwrap_or_else(|status| panic!("Schreiben: {}", status.text()));
}
fn copy(from: &str, to: &str) {
    const PIECE: u64 = 1 << 20;
    let (file, new) = (open(from).unwrap(), create(to));
    for at in (0..file.size().into()).step_by(PIECE as usize) {
        let mut piece = Vec::with_capacity(PIECE as usize);
        file.read(at, PIECE, |bytes| { piece.extend_from_slice(bytes); Ok(()) }).ok().unwrap();
        put(&new, at, &piece);
    }
}
fn guard() -> Arc<Process> {
    until("Start des Dienstes", 5000, || READY.lock().is_some());
    GUARD.lock().clone().unwrap()
}
fn exists(path: &str) -> bool {
    open(path).is_ok()
}
/// Mittlere Dauer eines Starts in Mikrosekunden
fn cost() -> u64 {
    const HELLO: &str = r"C:\Programme\hallo.exe";
    run(HELLO, "", Token::user());
    let begin = time::now();
    for _ in 0..8 {
        run(HELLO, "", Token::user());
    }
    (time::now() - begin) / 8 / 1000
}

const PROGRAM: &str = r"C:\Programme\pruefung.exe";
pub fn run_trouble() {
    start();
    guard();
    test_halt();
    test_trouble(PROGRAM);
    println!("Test Ausfall des Virenschutzes: OK");
}
pub fn run_all() {
    const BAD: &str = r"C:\Test\muster.exe";
    // Im Test startet sonst nichts, also auch er nicht. Ohne ihn läuft alles.
    let before = cost();
    run(PROGRAM, "signaturen", Token::user());
    start();
    let first = guard();
    let [count, _, memory] = READY.lock().unwrap();
    println!("Dienst: {count} Signaturen, {} KiB für sie, {} KiB insgesamt", memory / 1024, first.usage.private_bytes() / 1024);
    println!("Vor dem Start des Dienstes: {before} us");
    // Abwechselnd, denn mit der Zeit werden alle Starts langsamer.
    let [mut with, mut without] = [0; 2];
    for _ in 0..4 {
        ON.store(true, Relaxed);
        with += cost();
        ON.store(false, Relaxed);
        without += cost();
    }
    ON.store(true, Relaxed);
    println!("Ein Start dauert {} us ohne und {} us mit Virenschutz, {} Dateien geprüft", without / 4, with / 4, ORDERS.load(Relaxed));

    // Beim Starten und Laden, nach dem Schreiben, nach jeder Änderung, und wer sich als Dienst ausgibt
    run(PROGRAM, "schutz", Token::user());
    for token in [Token::user(), Token::admin()] {
        run(PROGRAM, &format!("schutz-fremd {}", first.id), token);
    }
    assert!(first.touched.lock().is_empty() && GUARD.lock().as_ref().unwrap().id == first.id, "Der Dienst ist nicht mehr derselbe");
    test_marks();
    test_vault(BAD);
    test_eicar();
    test_switch();
    behavior::test();
    test_guard();
    test_crypt();
    test_reach();
    test_load();
    println!("Test Virenschutz: OK");
}
/// Jede Datei kommt nur einmal dran, bis sie sich ändert.
fn test_marks() {
    let path = r"C:\Benutzer\Nutzer\Desktop\merken.exe";
    copy(r"C:\Programme\hallo.exe", path);
    let known = || verdict(open(path).unwrap().mark().1);
    assert!(known().is_none());
    run(path, "", Token::user());
    assert!(known() == Some(false), "Das Ergebnis ist schon vergessen");
    write(path, b"MZ");
    assert!(known().is_none(), "Es gilt noch, obwohl sich die Datei geändert hat");
    run(path, "", Token::user());
    // Unter einem neuen Namen und mit dem alten Platz darf nichts Falsches gelten.
    let name: Vec<u16> = r"\Benutzer\Nutzer\Desktop\umbenannt.exe".encode_utf16().collect();
    fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), None, &Request { access: FILE_ALL, ..Request::reading() }).ok().unwrap().0.rename(&name, true, None).ok().unwrap();
    copy(r"C:\Programme\hallo.exe", path);
    assert!(known().is_none(), "Eine neue Datei erbt das Ergebnis einer alten");
    ROUND.fetch_add(1, Relaxed);
    assert!(verdict(open(r"C:\Benutzer\Nutzer\Desktop\umbenannt.exe").unwrap().mark().1).is_none(), "Es gilt über die Runde hinaus");
}
/// In Quarantäne, zurück, erlaubt, wieder hinein, gelöscht
fn test_vault(bad: &str) {
    let find = |path: &str| vault::all().into_iter().find(|kept| kept.path.eq_ignore_ascii_case(path));
    until("Quarantäne", 5000, || find(bad).is_some() && !exists(bad));
    let kept = find(bad).unwrap();
    assert!(kept.name == "Nyu.Pruefmuster" && kept.size > 1000, "{} {}", kept.name, kept.size);
    // Verschlüsselt, und niemand kommt heran, auch kein Administrator.
    let place = format!(r"C:\Windows\Virenschutz\Quarantäne\{:016x}.haft", kept.number);
    let mut hidden = true;
    open(&place).unwrap().read(0, 4096, |bytes| { hidden &= !bytes.windows(4).any(|four| four == b"MZ\x90\0" || four == b"Test"); Ok(()) }).ok().unwrap();
    assert!(hidden, "In der Quarantäne steht Klartext");
    let wide: Vec<u16> = place.encode_utf16().collect();
    assert!(fat::open_as(&wide, Some(&Token::admin()), &Request { access: nt::access::FILE_READ_DATA, ..Request::reading() }).is_err(), "Ein Administrator liest in der Quarantäne");
    // Ein neuer Start liest sie wieder ein, und zwar jeden Fund, nicht nur den, der im Ordner zuerst steht.
    let numbers = || { let mut all: Vec<u64> = vault::all().iter().map(|one| one.number).collect(); all.sort_unstable(); all };
    let before = numbers();
    vault::init();
    assert!(before.len() > 1 && numbers() == before, "Nach dem Neustart: {:x?} statt {before:x?}", numbers());
    assert!(find(bad).is_some_and(|again| again.number == kept.number && again.size == kept.size));
    apply(SHIELD_RESTORE, kept.number, "", &Token::admin()).ok().unwrap();
    assert!(find(bad).is_none() && open(bad).unwrap().size() as u64 == kept.size);
    run(bad, "leitung-gruss", Token::user());
    // Verboten ist wieder, was jemand nicht mehr erlaubt.
    SETTINGS.lock().allowed.clear();
    ROUND.fetch_add(1, Relaxed);
    assert!(start_as(bad, "", Token::user()).is_err_and(|status| status == Status::VIRUS_INFECTED));
    until("Zweite Quarantäne", 5000, || find(bad).is_some());
    let kept = find(bad).unwrap();
    apply(SHIELD_DELETE, kept.number, "", &Token::admin()).ok().unwrap();
    assert!(find(bad).is_none() && !exists(bad) && !exists(&place));
    // Eine Ausnahme gilt für alles in diesem Ordner, aber nicht für einen, der nur so ähnlich heißt.
    let folder = r"C:\Test\Ausnahme";
    apply(SHIELD_EXCEPT, 1, folder, &Token::admin()).ok().unwrap();
    assert!(is_excepted(&open(r"C:\Test\Ausnahme\muster.exe").unwrap()) && !is_excepted(&open(r"C:\Test\Ausnahme2\muster.exe").unwrap()));
    run(r"C:\Test\Ausnahme\muster.exe", "leitung-gruss", Token::user());
    assert!(start_as(r"C:\Test\Ausnahme2\muster.exe", "", Token::user()).is_err());
    apply(SHIELD_EXCEPT, 0, folder, &Token::admin()).ok().unwrap();
    assert!(start_as(r"C:\Test\Ausnahme\muster.exe", "", Token::user()).is_err(), "Die Ausnahme gilt noch");
    // Alles davon überlebt einen Neustart.
    let mut settings = SETTINGS.lock().clone();
    let text = settings.text();
    (settings.finds, settings.exceptions) = (Vec::new(), Vec::new());
    settings.read(&text);
    assert!(settings.text() == text && settings.finds.len() >= 4);
}
/// Die übliche Prüfdatei, auf einem Laufwerk im Arbeitsspeicher. Gefunden wird sie über ihre Prüfsumme.
fn test_eicar() {
    let (letter, _volume) = fat::mount_data(fat::test::memory(&open(r"C:\Test\frei.img").unwrap().load().unwrap())).ok().unwrap();
    let path = format!(r"{letter}:\eicar.com");
    write(&path, &EICAR.map(|byte| byte ^ 0x5a));
    write(&format!(r"{letter}:\harmlos.txt"), &[b'x'; 68]);
    scan::begin(SCAN_FOLDER, &format!("{letter}:\\"), &Token::user()).ok().unwrap();
    until("Prüfung", 5000, || !scan::state().0);
    assert!(scan::state() == (false, 2, 1), "{:?}", scan::state());
    until("EICAR", 5000, || !exists(&path));
    assert!(vault::all().iter().any(|kept| kept.path == path && kept.name == "Eicar-Test-Signature"));
    until("Eintrag im Protokoll", 2000, || {
        let events = ereignisse::read_all(&events::list(&Token::admin(), ereignisse::SECURITY, 0).ok().unwrap());
        events.iter().any(|event| event.id == events::kind::THREAT && event.texts[1] == path)
    });
}
/// Der Dienst nimmt keine Aufträge mehr an, auch kein neu gestarteter.
pub static STUCK: AtomicBool = AtomicBool::new(false);
/// Der Dienst lässt sich nicht starten.
pub static MISSING: AtomicBool = AtomicBool::new(false);
/// Liest der Dienst aus dieser Datei, stürzt er ab. In Kleinbuchstaben
static POISON: Mutex<String> = Mutex::new(String::new());
pub fn is_poison(file: &File) -> bool {
    let poison = POISON.lock().clone();
    !poison.is_empty() && path_of(file) == poison
}
/// Wartet auf einen anderen Dienst als `old`.
fn renewed(old: &Process) -> Arc<Process> {
    until("Neustart", 15_000, || GUARD.lock().as_ref().is_some_and(|guard| guard.id != old.id) && READY.lock().is_some());
    guard()
}
/// Ein angehaltener Prozess steht ganz still, auch wenn er gerade einen Thread anlegt.
fn test_halt() {
    const ROUNDS: u64 = 300;
    let process = start_as(PROGRAM, "schutz-faeden", Token::user()).ok().unwrap();
    let threads = || scheduler::seen().into_iter().map(|(thread, _)| thread).filter(|thread| Arc::ptr_eq(&thread.process, &process)).collect::<Vec<_>>();
    until("Zweiter Thread", 5000, || threads().len() > 1);
    for round in 0..ROUNDS {
        inspect::suspend(&process).ok().unwrap();
        sleep_until(soon(2));
        assert!(threads().iter().all(|thread| thread.is_paused() || thread.is_ending()), "Runde {round}: Ein Thread läuft weiter");
        inspect::resume(&process);
        // Jedes Mal an einer anderen Stelle
        sleep_until(time::now() + MILLISECOND + round * MILLISECOND / 100);
    }
    process.terminate(Status::CANCELLED);
    assert!(process.finished.wait(soon(5000)));
}
/// Der Dienst hängt, stürzt ab oder fehlt: Ungeprüft startet nichts Fremdes, NyuOS selbst immer.
fn test_trouble(program: &str) {
    const OWN: &str = r"C:\Programme\Dateien.exe";
    const FRESH: &str = r"C:\Test\frisch.exe";
    let late = r"C:\Test\spaet.exe";
    let fresh = || copy(r"C:\Programme\hallo.exe", FRESH);
    let refused = |path: &str| {
        let begin = time::now();
        let result = start_as(path, "", Token::user());
        assert!(result.as_ref().is_err_and(|status| *status == Status::ACCESS_DISABLED_BY_POLICY_DEFAULT), "{path}: {:x?}", result.err().map(|status| status.0));
        (time::now() - begin) / MILLISECOND
    };
    // Nur bis dahin, wo es um den Virenschutz geht. Starten soll das Programm hier nicht.
    let own = || {
        let begin = time::now();
        assert!(check(&open(OWN).unwrap(), Some(&Arc::new(Token::user()))).is_ok(), "Ein Programm von NyuOS startet nicht mehr");
        (time::now() - begin) / MILLISECOND
    };
    for (path, wanted) in [(OWN, true), (r"D:\Programme\Dateien.exe", false), (r"C:\Windows\System32\ntdll.dll", true), (r"D:\Windows\System32\ntdll.dll", false), (r"C:\Windows\System32x\a.dll", false)] {
        assert!(is_needed(&path.to_lowercase()) == wanted, "{path}");
    }

    // Er hängt. Der Kernel merkt es, startet ihn neu, und erst dann steht fest, ob das Programm startet.
    let old = guard();
    inspect::suspend(&old).ok().unwrap();
    let begin = time::now();
    assert!(start_as(late, "schutz-warten", Token::user()).is_err_and(|status| status == Status::VIRUS_INFECTED), "Ungeprüft gestartet");
    println!("Der Dienst hing, nach {} ms stand das Ergebnis fest", (time::now() - begin) / MILLISECOND);
    until("Späte Quarantäne", 5000, || !exists(late));
    let new = renewed(&old);
    // Ein Start genau zwischen Absturz und Neustart wartet einfach mit.
    fresh();
    new.terminate(Status::ACCESS_VIOLATION);
    run(program, "leitung-gruss", Token::user());
    run(FRESH, "", Token::user());
    let new = renewed(&new);

    // An dieser Datei stürzt er jedes Mal ab. Dann startet sie nicht, aber alles andere weiter.
    fresh();
    *POISON.lock() = FRESH.to_lowercase();
    refused(FRESH);
    let again = refused(FRESH);
    assert!(again < 1000, "Er versucht es noch einmal: {again} ms");
    until("Eintrag im Protokoll", 2000, || {
        let events = ereignisse::read_all(&events::list(&Token::admin(), ereignisse::SECURITY, 0).ok().unwrap());
        events.iter().any(|event| event.id == events::kind::SHIELD_SKIPPED && event.texts[0].eq_ignore_ascii_case(FRESH))
    });
    let new = renewed(&new);
    run(program, "leitung-gruss", Token::user());
    // Mit neuem Inhalt ist sie eine andere.
    POISON.lock().clear();
    fresh();
    run(FRESH, "", Token::user());

    // Er lässt sich nicht mehr starten: Der Schutz ist damit nicht abgeschaltet.
    fresh();
    MISSING.store(true, Relaxed);
    new.terminate(Status::ACCESS_VIOLATION);
    until("Fehlstart", 5000, || BROKEN.load(Relaxed));
    let waited = refused(FRESH);
    assert!(waited < 5000 && ON.load(Relaxed), "{waited} ms");
    ROUND.fetch_add(1, Relaxed);
    let first = own();
    assert!(first < 5000, "NyuOS wartet auf einen Dienst, den es nicht gibt: {first} ms");
    MISSING.store(false, Relaxed);
    WAKE.signal();
    let new = renewed(&new);
    run(FRESH, "", Token::user());

    // Er läuft, tut aber nie etwas, auch nach jedem Neustart. Ewig wartet darauf niemand.
    fresh();
    STUCK.store(true, Relaxed);
    new.terminate(Status::ACCESS_VIOLATION);
    renewed(&new);
    let waited = refused(FRESH);
    assert!((SILENCE / MILLISECOND..SILENCE / MILLISECOND + 3000).contains(&waited), "{waited} ms");
    ROUND.fetch_add(1, Relaxed);
    let (first, second) = (own(), own());
    println!("NyuOS selbst startet ohne Antwort nach {first} und {second} ms, Fremdes gar nicht ({waited} ms)");
    assert!(first < 5000 && second < 1000);
    // Abschalten hilft immer, und wer gerade wartet, muss nicht weiter warten.
    let waiting = scheduler::spawn("Wartet", NORMAL, || run(FRESH, "", Token::user())).unwrap();
    sleep_until(soon(100));
    let begin = time::now();
    apply(SHIELD_ON, 0, "", &Token::admin()).ok().unwrap();
    waiting.join();
    assert!(time::now() - begin < 3 * SECOND, "Nach dem Abschalten wartet noch jemand");
    STUCK.store(false, Relaxed);
    apply(SHIELD_ON, 1, "", &Token::admin()).ok().unwrap();
    guard();
}
/// Wonach der Virenschutz gefragt hat. Im Test antwortet niemand, das übernimmt `GO_ON`.
static ASKED: Mutex<Vec<(u32, String, Vec<String>)>> = Mutex::new(Vec::new());
static GO_ON: AtomicBool = AtomicBool::new(false);
pub fn asked(origin: u32, text: &str, files: &[String]) -> Option<bool> {
    println!("Gefragt: {text}");
    ASKED.lock().push((origin, text.into(), files.to_vec()));
    Some(GO_ON.load(Relaxed))
}
/// Jeder Fall bekommt sein eigenes Programm, denn gezählt wird je Programm.
fn suspect(name: &str) -> String {
    // Auf dem Testlaufwerk ist nicht viel Platz.
    static LAST: Mutex<String> = Mutex::new(String::new());
    let path = format!(r"C:\Benutzer\Nutzer\Desktop\{name}.exe");
    let last = core::mem::replace(&mut *LAST.lock(), path.clone());
    if !last.is_empty() {
        let _ = fat::discard(&last);
    }
    copy(r"C:\Programme\pruefung.exe", &path);
    ASKED.lock().clear();
    path
}
const PLACE_TEST: &str = r"C:\Benutzer\Nutzer\Dokumente\Probe";
/// 40 Texte in einem Ordner, der nur dafür da ist
fn fill() {
    let folder: Vec<u16> = PLACE_TEST.encode_utf16().collect();
    let _ = fat::open_as(&folder, None, &Request { disposition: FILE_OPEN_IF, options: nt::FILE_DIRECTORY_FILE, ..Request::reading() });
    (0..40).for_each(|at| write(&format!(r"{PLACE_TEST}\{at}.txt"), "Ein ganz gewöhnlicher Text. ".repeat(200).as_bytes()));
}
fn untouched() -> usize {
    (0..40).filter(|at| open(&format!(r"{PLACE_TEST}\{at}.txt")).is_ok_and(|file| {
        let mut plain = false;
        file.read(0, 64, |bytes| { plain = bytes.starts_with(b"Ein ganz"); Ok(()) }).is_ok() && plain
    })).count()
}
/// Unlesbar machen auf drei Wegen, mit Nein und mit Ja, und was Fehlalarm wäre
fn test_crypt() {
    for (at, mode) in ["ueberschreiben", "ersetzen", "umbenennen", "tauschen"].into_iter().enumerate() {
        let path = suspect(mode);
        fill();
        GO_ON.store(false, Relaxed);
        crate::desktop::notice::TOLD.lock().clear();
        let process = start_as(&path, &format!("schutz-dateien {mode}"), Token::user()).ok().unwrap();
        assert!(process.finished.wait(soon(20_000)), "{mode} hängt");
        assert!(process.status() == Status::VIRUS_INFECTED, "{mode}: 0x{:x}", process.status().0);
        // The user chose to end it, so nobody says that it crashed.
        let told = crate::desktop::notice::TOLD.lock().clone();
        assert!(!told.iter().any(|words| words.starts_with(mode)), "{mode}: {told:?}");
        let left = untouched();
        assert!(left >= 10, "{mode}: Nur {left} Dateien sind noch heil");
        let asked = ASKED.lock().clone();
        assert!(asked.len() == 1 && asked[0].0 == FOUND_CRYPT && asked[0].2.len() >= 20 && asked[0].2.iter().all(|file| file.starts_with(PLACE_TEST)), "{mode}: {asked:?}");
        until("Eintrag im Verlauf", 2000, || SETTINGS.lock().finds.iter().any(|find| find.done == DONE_ENDED && find.path == path));
        if at == 0 {
            // „Weiterlaufen lassen“ gilt bis zum nächsten Hochfahren.
            fill();
            GO_ON.store(true, Relaxed);
            run(&path, "schutz-dateien ueberschreiben", Token::user());
            until("Eintrag im Verlauf 2", 2000, || SETTINGS.lock().finds.iter().any(|find| find.done == DONE_LET && find.path == path));
            assert!(untouched() == 0 && ASKED.lock().len() == 2);
            fill();
            run(&path, "schutz-dateien ueberschreiben", Token::user());
            assert!(untouched() == 0 && ASKED.lock().len() == 2);
        }
    }
    for mode in ["packen", "kopieren", "bearbeiten", "eigene"] {
        let path = suspect(mode);
        fill();
        run(&path, &format!("schutz-dateien {mode}"), Token::user());
        assert!(ASKED.lock().is_empty(), "Fehlalarm bei {mode}");
    }
}
fn test_guard() {
    let program = suspect("ordner");
    fill();
    let place = |action, value, text: &str| apply(action, value, text, &Token::admin());
    run(&program, "schutz-ordner frei", Token::user());
    place(SHIELD_FOLDER, 1, &PLACE_TEST.to_uppercase()).ok().unwrap();
    assert!(SETTINGS.lock().folders == [PLACE_TEST], "{:?}", SETTINGS.lock().folders.clone());
    assert!(place(SHIELD_FOLDER, 1, r"C:\Gibt\es\nicht").is_err() && place(SHIELD_FOLDER, 1, &program).is_err() && place(SHIELD_PROGRAM, 1, PLACE_TEST).is_err());
    run(&program, "schutz-ordner frei", Token::user());
    place(SHIELD_GUARD, 1, "").ok().unwrap();
    for token in [Token::user(), Token::admin()] {
        run(&program, "schutz-ordner zu", token);
    }
    assert!(untouched() == 40);
    place(SHIELD_PROGRAM, 1, &program).ok().unwrap();
    run(&program, "schutz-ordner frei", Token::user());
    // Ein anderer Inhalt unter demselben Namen ist ein anderes Programm.
    let whole = open(&program).unwrap().size();
    copy(r"C:\Programme\pruefung.exe", &program);
    run(&program, "schutz-ordner frei", Token::user());
    let (file, ..) = fat::open_as(&program.encode_utf16().collect::<Vec<_>>(), None, &Request { access: FILE_ALL, ..Request::reading() }).ok().unwrap();
    file.write(fat::Start::At(whole.into()), 1, |byte| { byte[0] = 0; Ok(()) }).ok().unwrap();
    drop(file);
    run(&program, "schutz-ordner zu", Token::user());
    place(SHIELD_GUARD, 0, "").ok().unwrap();
    run(&program, "schutz-ordner frei", Token::user());
    place(SHIELD_FOLDER, 0, PLACE_TEST).ok().unwrap();
    assert!(SETTINGS.lock().folders.is_empty());
    // Ohne Ordner fängt er mit den üblichen an.
    place(SHIELD_GUARD, 1, "").ok().unwrap();
    let folders = SETTINGS.lock().folders.clone();
    assert!(folders.iter().any(|folder| folder.ends_with(r"\Dokumente")), "{folders:?}");
    place(SHIELD_GUARD, 0, "").ok().unwrap();
    folders.iter().for_each(|folder| place(SHIELD_FOLDER, 0, folder).ok().unwrap());
}
/// Diese VM hat keine Netzwerkkarte. Was das Programm schickt, kommt nirgends an, und für den Rest fragt der Test nur den Zähler.
fn test_reach() {
    GO_ON.store(false, Relaxed);
    let path = suspect("netz");
    let process = start_as(&path, "schutz-netz", Token::user()).ok().unwrap();
    assert!(process.finished.wait(soon(20_000)), "schutz-netz hängt");
    assert!(process.status() == Status::VIRUS_INFECTED && ASKED.lock()[0].0 == FOUND_SPREAD, "0x{:x}", process.status().0);
    let v4 = |last: u32| 0xffff_0000_0000 | u128::from(last);
    // Browser: hundert Server an einem Port. Tauschbörse: viele Adressen, jede mit einem anderen. FTP: ein Server, viele hohe Ports.
    let count = |name: &str, all: &mut dyn Iterator<Item = (u128, u16, bool)>| -> Option<usize> {
        let process = start_as(&suspect(name), "schutz-warten", Token::user()).ok().unwrap();
        let found = all.enumerate().find(|&(_, (ip, port, near))| behavior::reaching(&process, ip, port, near).is_err()).map(|(at, _)| at);
        if found.is_none() {
            process.terminate(Status::SUCCESS);
        }
        assert!(process.finished.wait(soon(10_000)) && ASKED.lock().len() == usize::from(found.is_some()));
        found
    };
    let far = |at: u32| v4(0xc000_0200 + at);
    assert!(count("browser", &mut (0..100).map(|at| (far(at), 443, false))).is_none());
    assert!(count("tausch", &mut (0..600).map(|at| (far(at), 1000 + at as u16, false))).is_none());
    assert!(count("ftp", &mut (0..200).map(|at| (far(1), 50_000 + at as u16, false))).is_none());
    assert!(count("wurm", &mut (0..100).map(|at| (v4(0x0a00_0001 + at), 445, true))) == Some(29));
}
fn test_load() {
    GO_ON.store(false, Relaxed);
    let process = start_as(&suspect("last"), "schutz-last", Token::user()).ok().unwrap();
    let begin = time::now();
    assert!(process.finished.wait(soon(15_000)) && process.status() == Status::VIRUS_INFECTED, "0x{:x}", process.status().0);
    assert!(time::now() - begin >= 3 * SECOND && ASKED.lock()[0].0 == FOUND_BUSY);
}
fn test_switch() {
    let last = r"C:\Test\aus.exe";
    let old = guard();
    apply(SHIELD_ON, 0, "", &Token::admin()).ok().unwrap();
    until("Ausschalten", 3000, || GUARD.lock().is_none() && !ON.load(Relaxed));
    assert!(old.finished.is_set());
    run(last, "leitung-gruss", Token::user());
    apply(SHIELD_ON, 1, "", &Token::admin()).ok().unwrap();
    guard();
    assert!(start_as(last, "", Token::user()).is_err_and(|status| status == Status::VIRUS_INFECTED));
    until("Letzte Quarantäne", 5000, || !exists(last));
}
