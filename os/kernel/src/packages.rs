// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete (MSIX): Der Kernel gibt nur den Auftrag, die Arbeit macht `pakete.exe`. Was dabei gilt, steht in `paket::install`.
//!
//! Ein Programm kann nur bitten. Dann sieht `pakete.exe` das Paket an, der Kernel zeigt, was es ist und was es dann darf, und erst ein Ja
//! installiert genau dieses. Entfernen gilt für alle an diesem PC und braucht deshalb einen Administrator.
use crate::{desktop::{notice::{plain, tell}, rights::{Card, Package, Right, WINDOW}}, fat, helper, println, process::Process, rights, scheduler::Mutex, security::Token, time::SECOND};
use alloc::{borrow::Cow, format, string::String, vec, vec::Vec};
use grafik::sign::{self, Stroke};
use nt::{package::*, Status};

/// Hier liest jeder, und nur das System schreibt.
const FOLDER: &str = r"C:\Programme\WindowsApps";
/// Ein großes Spiel braucht auf einem langsamen Laufwerk so lange.
const PATIENCE: u64 = 3600 * SECOND;
/// Ab dieser Größe dauert es so lange, dass jemand wissen will, ob etwas passiert.
const LARGE: u64 = 64 << 20;
/// Mehr Zeilen passen auf einem kleinen Bildschirm nicht auf die Karte.
const MOST_RIGHTS: usize = 4;
/// Immer nur einer, sonst räumte der eine weg, was der andere gerade ablegt.
static BUSY: Mutex<()> = Mutex::new(());

const PERSON: &[Stroke] = &[Stroke::Arc((100, 65), 32, 0, 360), Stroke::Curve([(38, 170), (44, 134), (68, 116), (100, 116)]), Stroke::Curve([(100, 116), (132, 116), (156, 134), (162, 170)])];
const HOUSE: &[Stroke] = &[Stroke::Line(&[(35, 90), (100, 35), (165, 90), (165, 165), (35, 165), (35, 90)]), Stroke::Line(&[(80, 165), (80, 120), (120, 120), (120, 165)])];
const PLACE: &[Stroke] = &[Stroke::Arc((100, 85), 52, 270, 180), Stroke::Curve([(48, 85), (48, 110), (64, 135), (100, 175)]), Stroke::Curve([(152, 85), (152, 110), (136, 135), (100, 175)]),
    Stroke::Arc((100, 85), 19, 0, 360)];
const CAMERA: &[Stroke] = &[Stroke::Line(&[(30, 62), (68, 62), (80, 44), (120, 44), (132, 62), (170, 62), (170, 156), (30, 156), (30, 62)]), Stroke::Arc((100, 106), 28, 0, 360)];
const MICROPHONE: &[Stroke] = &[Stroke::Arc((100, 58), 24, 270, 180), Stroke::Line(&[(124, 58), (124, 96)]), Stroke::Arc((100, 96), 24, 90, 180), Stroke::Line(&[(76, 96), (76, 58)]),
    Stroke::Arc((100, 96), 48, 90, 180), Stroke::Line(&[(100, 144), (100, 172)])];
/// Der Buchstabe aus `paket::install::rights`, Zeichen, Zeile und Erklärung, und wie es in einer Aufzählung heißt
const RIGHTS: [(char, &[Stroke], &str, &str, &str); 10] = [
    ('a', PERSON, "Alles, was du darfst", "Auch deine Dateien lesen, ändern und löschen", ""),
    ('t', sign::CHIP, "Von allein nichts", "Andere Programme brauchen diesen Teil", ""),
    ('d', sign::DIRECTORY, "Zu Dokumenten, Bildern, Musik oder Videos", "Lesen, ändern und löschen", "deine Dateien"),
    ('k', CAMERA, "Deine Kamera benutzen", "Fotos und Videos aufnehmen", "Kamera"),
    ('m', MICROPHONE, "Dein Mikrofon benutzen", "Ton aufnehmen", "Mikrofon"),
    ('o', PLACE, "Deinen Standort erfahren", "Wo dieser PC gerade steht", "Standort"),
    ('c', PERSON, "Zu Kontakten und Terminen", "Lesen und ändern", "Kontakte und Termine"),
    ('i', sign::GLOBE, "Ins Internet", "Daten senden und abrufen", "Internet"),
    ('n', HOUSE, "Zu Geräten in deinem Netzwerk", "Etwa Drucker und andere Rechner", "Geräte im Netzwerk"),
    ('g', sign::CHIP, "Zu angeschlossenen Geräten", "Etwa über USB oder Bluetooth", "angeschlossene Geräte"),
];

/// Was herauskam, oder warum es nicht ging
fn ask(order: &str, patience: u64) -> Result<Vec<u8>, String> {
    const ROOM: u32 = 1 << 17;
    let _busy = BUSY.lock();
    let mut answer = helper::run("pakete", order.as_bytes(), Token::system(), patience, ROOM, false).map_err(|status| String::from(status.text()))?;
    match answer.first() {
        Some(b'+') => Ok(answer.split_off(1)),
        Some(b'-') => Err(String::from_utf8_lossy(&answer[1..]).into_owned()),
        _ => Err("Das wurde abgebrochen.".into()),
    }
}
fn ask_text(order: &str, patience: u64) -> Result<String, String> {
    ask(order, patience).map(|text| String::from_utf8_lossy(&text).into_owned())
}
/// Nach dem Einschalten: Vielleicht ging mitten im Installieren der Strom aus.
#[cfg_attr(feature = "selftest", allow(dead_code))]
pub fn clean_up() {
    if fat::owner(FOLDER).is_none() {
        return;
    }
    if let Err(reason) = ask_text("aufräumen", PATIENCE) {
        println!("Reste von Paketen bleiben liegen: {reason}");
    }
}
/// `seal` ist die Prüfsumme aus `look`. Ist sie leer, ist jedes Paket recht.
fn install(path: &str, seal: &str, patience: u64) -> Result<String, String> {
    fat::make_shown(FOLDER).map_err(|status| String::from(status.text()))?;
    ask_text(&format!("installieren\n{seal}\n{path}"), patience)
}
fn remove(full: &str) -> Result<String, String> {
    ask_text(&format!("entfernen\n{full}"), PATIENCE)
}

/// Was `pakete.exe` über ein Paket sagt
struct Look {
    seal: String,
    title: String,
    version: String,
    size: u64,
    company: String,
    issuer: String,
    rights: String,
    /// Namen von Rechten, die niemand kennt
    others: Vec<String>,
    picture: Option<(i32, Vec<u32>)>,
}
impl Look {
    /// Neun Zeilen, dann eine 0 und die Punkte des Bilds
    fn read(answer: &[u8]) -> Option<Self> {
        let end = answer.iter().position(|&byte| byte == 0)?;
        let mut lines = core::str::from_utf8(&answer[..end]).ok()?.split('\n');
        let mut next = || lines.next().map(plain);
        let (seal, title, version, size, company, issuer, rights) = (next()?, next()?, next()?, next()?.parse().ok()?, next()?, next()?, next()?);
        let others = lines.next()?.split('\t').filter(|name| !name.is_empty()).map(plain).collect();
        let side: i32 = lines.next()?.parse().ok()?;
        let pixels: Vec<u32> = answer[end + 1..].as_chunks().0.iter().map(|&pixel| u32::from_le_bytes(pixel)).collect();
        let picture = ((1..=256).contains(&side) && pixels.len() == (side * side) as usize).then_some((side, pixels));
        Some(Look { seal, title, version, size, company, issuer, rights, others, picture })
    }
    /// Verlangt es gar nichts, darf es trotzdem etwas: laufen.
    fn rights(&self) -> Vec<Right> {
        let known: Vec<_> = self.rights.chars().filter_map(|sign| RIGHTS.iter().find(|one| one.0 == sign)).collect();
        let whole = |&&(_, sign, title, about, _): &&(char, &'static [Stroke], &'static str, &'static str, &'static str)| Right { sign, title: title.into(), about: about.into() };
        let fits = known.len() + usize::from(!self.others.is_empty()) <= MOST_RIGHTS;
        let first = if fits { known.len() } else { MOST_RIGHTS - 1 };
        let mut all: Vec<Right> = known.iter().take(first).map(whole).collect();
        // Was nicht mehr passt, steht zusammen in der letzten Zeile. Verschweigen darf die Karte nichts.
        let mut rest: Vec<Cow<str>> = known.iter().skip(first).map(|one| one.4.into()).collect();
        if !self.others.is_empty() {
            const SHOWN: usize = 3;
            let mut names: Vec<String> = self.others.iter().take(SHOWN).map(|name| format!("„{}“", name.chars().take(40).collect::<String>())).collect();
            if self.others.len() > SHOWN {
                names.push(format!("{} weitere", self.others.len() - SHOWN));
            }
            rest.push(names.join(", ").into());
        }
        if !rest.is_empty() {
            all.push(Right { sign: sign::MORE, title: if first == 0 { "Etwas, das NyuOS nicht kennt" } else { "Außerdem" }.into(), about: rest.join(", ").into() });
        }
        if all.is_empty() {
            all.push(Right { sign: WINDOW, title: "Fenster zeigen".into(), about: "Mehr verlangt es nicht".into() });
        }
        all
    }
    fn card(&mut self) -> Card {
        let size = if self.size < 1 << 20 { "weniger als 1 MB".into() } else { format!("{} MB", self.size.div_ceil(1 << 20)) };
        let mut rows = vec![("Hersteller", self.company.clone())];
        if !self.issuer.is_empty() {
            rows.push(("Bestätigt von", self.issuer.clone()));
        }
        Card { name: self.title.clone(), rows, buttons: Some(["Abbrechen", "Installieren"]), hint: if self.is_confined() { "An deine Dateien und andere Programme kommt es sonst nicht." } else { "" },
            package: Some(Package { about: format!("Fassung {}, belegt {size}", self.version), picture: self.picture.take(), rights: self.rights() }), ..Card::default() }
    }
    /// Eine App, die nur darf, was auf der Karte steht
    fn is_confined(&self) -> bool {
        !matches!(&*self.rights, "a" | "t")
    }
}
fn look(path: &str) -> Result<Look, String> {
    Look::read(&ask(&format!("ansehen\n{path}"), PATIENCE)?).ok_or_else(|| "Das Paket ließ sich nicht lesen.".into())
}
/// Ein Programm bittet darum. Was daraus wurde, erfährt der Benutzer als Mitteilung.
pub fn change(caller: &Process, action: u32, text: &str) -> Result<(), Status> {
    if text.contains(char::is_control) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    match action {
        PACKAGE_INSTALL => offer(caller, text),
        PACKAGE_REMOVE => take_away(caller, text),
        _ => Err(Status::INVALID_PARAMETER),
    }
}
fn failed(title: &str, reason: &str) -> Status {
    println!("{title}: {reason}");
    tell(title.into(), reason);
    Status::UNSUCCESSFUL
}
fn offer(caller: &Process, path: &str) -> Result<(), Status> {
    // Geöffnet wird es gleich im Namen des Systems, deshalb muss der Aufrufer es selbst lesen dürfen.
    let units: Vec<u16> = path.encode_utf16().collect();
    let size = fat::open_as(&units, Some(&caller.token), &fat::Request::reading())?.0.size();
    let file = plain(path.rsplit('\\').next().unwrap_or(path));
    if size as u64 >= LARGE {
        tell("Paket wird geprüft".into(), &file);
    }
    const NO: &str = "Paket lässt sich nicht installieren";
    let mut look = look(path).map_err(|reason| failed(NO, &reason))?;
    // Eingesperrt starten kann NyuOS sie noch nicht. Installiert dürfte sie also mehr, als auf der Karte steht.
    if look.is_confined() {
        return Err(failed(NO, "Apps mit begrenzten Rechten kann NyuOS noch nicht starten."));
    }
    rights::for_agent(caller, look.card())?;
    if look.size >= LARGE {
        tell(format!("{} wird installiert", look.title), "Das dauert einen Moment.");
    }
    let full = install(path, &look.seal, PATIENCE).map_err(|reason| failed(NO, &reason))?;
    println!("Paket installiert: {full}");
    let place = if look.rights == "a" { "Im Startmenü steht es noch nicht. Es liegt in Programme\\WindowsApps." } else { "Andere Programme können es jetzt benutzen." };
    tell(format!("{} ist installiert", look.title), place);
    Ok(())
}
fn take_away(caller: &Process, full: &str) -> Result<(), Status> {
    if full.contains(['\\', '/', ':']) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    fat::owner(&format!(r"{FOLDER}\{full}.fertig")).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let name = plain(full);
    rights::for_removal(caller, Card { name: name.split('_').next().unwrap_or(&name).into(), kind: "Installiertes Paket".into(), sign: sign::BIN, question: "Paket entfernen?".into(),
        about: "Danach ist es für alle an diesem PC weg.".into(), rows: vec![("Paket", name.clone())], buttons: Some(["Abbrechen", "Entfernen"]), ..Card::default() })?;
    remove(full).map_err(|reason| failed("Paket lässt sich nicht entfernen", &reason))?;
    println!("Paket entfernt: {full}");
    tell("Paket ist entfernt".into(), &name);
    Ok(())
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::{selftest::disk::open, time::MILLISECOND};
    use nt::access::*;
    let put = |name: &str| install(&format!(r"C:\Test\{name}.msix"), "", PATIENCE);
    let names = || {
        let mut all = Vec::new();
        open(FOLDER).unwrap().list(|name, _| {
            all.push(String::from_utf16_lossy(name.text()));
            false
        }).unwrap();
        all.retain(|name| name != "." && name != "..");
        all
    };
    let refused = |result: Result<String, String>, wanted: &str| assert!(result.as_ref().is_err_and(|text| text.contains(wanted)), "{wanted}: {result:?}");

    let old = put("gut").unwrap();
    assert!(old.starts_with("NyuOS.Pruefung_1.2.3.4_x64__") && names().len() == 2, "{old}: {:?}", names());
    let program = format!(r"{FOLDER}\{old}\Programm.exe");
    assert!(open(&program).unwrap().load().unwrap() == b"kein Programm, nur Text. ".repeat(8000));
    // Lesen darf jeder, ändern nicht einmal ein Administrator, und die Marke fälscht auch niemand.
    let path = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    for who in [Token::user(), Token::admin()] {
        let ask = |text: &str, access: u32, disposition: u32| {
            fat::open_as(&path(text), Some(&who), &fat::Request { access, disposition, ..fat::Request::reading() }).map(drop)
        };
        assert!(ask(&program, FILE_READ_DATA, nt::FILE_OPEN).is_ok());
        for (text, access, disposition) in [(&*program, FILE_WRITE_DATA, nt::FILE_OPEN), (&program, DELETE, nt::FILE_OPEN), (&program, WRITE_DAC, nt::FILE_OPEN),
            (&format!(r"{FOLDER}\{old}.fertig"), DELETE, nt::FILE_OPEN), (&format!(r"{FOLDER}\Fremd.fertig"), FILE_WRITE_DATA, nt::FILE_CREATE)] {
            assert!(ask(text, access, disposition) == Err(Status::ACCESS_DENIED), "{text} {access:x}: {:?}", ask(text, access, disposition));
        }
    }
    refused(put("gut"), "schon installiert");
    refused(put("ohne"), "nicht unterschrieben");
    refused(put("neu"), "NyuOS.Rahmen");
    refused(put("fehlt"), "");
    let frame = put("rahmen").unwrap();
    let new = put("neu").unwrap();
    assert!(names().len() == 4 && !names().iter().any(|name| name.starts_with(&*old)), "{:?}", names());
    refused(put("gut"), "neuere Fassung 1.3.0.0");
    refused(remove(&frame), "braucht dieses Paket noch");
    remove(&new).unwrap();
    remove(&frame).unwrap();
    refused(remove(&frame), "nicht installiert");
    assert!(names().is_empty(), "{:?}", names());

    // Mittendrin beendet: Danach ist es ganz da oder gar nicht.
    let mut cut = 0;
    for step in 0.. {
        let result = install(r"C:\Test\bund.msixbundle", "", (20 + step * 15) * MILLISECOND);
        let left = names().len();
        clean_up();
        let after = names().len();
        assert!(after == 0 || after == 2, "{:?}", names());
        if let Ok(full) = result {
            assert!(after == 2 && open(&format!(r"{FOLDER}\{full}\Programm.exe")).unwrap().size() == 200_000);
            break;
        }
        cut += usize::from(left == 1);
        assert!(step < 1000, "Es kommt nie ans Ende");
        if after == 2 {
            remove(names().iter().find(|name| !name.ends_with(".fertig")).unwrap()).unwrap();
        }
    }
    remove(names().iter().find(|name| !name.ends_with(".fertig")).unwrap()).unwrap();
    assert!(names().is_empty());
    asked(&names);
    println!("Pakete: OK ({cut} halbe weggeräumt)");
}

/// So öffnet es jemand mit einem Doppelklick: Der Kernel fragt, und nur ein Ja installiert genau das gezeigte.
#[cfg(feature = "selftest")]
fn asked(names: &dyn Fn() -> Vec<String>) {
    use crate::{desktop::rights::{open as show, close, test_key, test_picture}, selftest::disk::open, scheduler, time::{self, MILLISECOND}};
    use nt::{access::*, FILE_OVERWRITE_IF};
    use alloc::sync::Arc;
    const TRY: &str = r"C:\Test\versuch.msix";
    let start = |order: &str, name: &str| {
        let file = open(r"C:\Windows\System32\oeffnen.exe").unwrap();
        Process::start("oeffnen", &file, &format!("{order} \"{name}\""), Token::user()).ok().unwrap()
    };
    let press = |process: &Arc<Process>, keys: &[(u8, Option<char>)]| {
        let end = time::now() + 60 * SECOND;
        for &(code, c) in keys {
            while !test_key(code, c) {
                assert!(time::now() < end && !process.finished.is_set(), "Keine Frage, Ergebnis 0x{:x}", process.status().0);
                scheduler::sleep_until(time::now() + 2 * MILLISECOND);
            }
        }
    };
    let ended = |process: &Arc<Process>, wanted: u32| {
        assert!(process.finished.wait(time::now() + 60 * SECOND) && process.status() == Status(wanted), "0x{:x} statt {wanted}", process.status().0);
    };
    let write = |from: &str| {
        let content = open(&format!(r"C:\Test\{from}")).unwrap().load().unwrap();
        let path: Vec<u16> = TRY.encode_utf16().collect();
        let file = fat::open_as(&path, None, &fat::Request { access: FILE_WRITE_DATA, disposition: FILE_OVERWRITE_IF, ..fat::Request::reading() }).unwrap().0;
        let mut rest = &content[..];
        file.write(fat::Start::At(0), content.len() as u64, |piece| {
            let now;
            (now, rest) = rest.split_at(piece.len());
            piece.copy_from_slice(now);
            Ok(())
        }).unwrap();
    };
    const RIGHT: (u8, Option<char>) = (0x27, None);
    const ENTER: (u8, Option<char>) = (0x0d, None);
    crate::rights::forget_refusals();
    write("gut.msix");
    // Vorausgewählt ist „Abbrechen“.
    for keys in [&[(0x1b, None)][..], &[ENTER]] {
        let process = start("/paket", TRY);
        press(&process, keys);
        ended(&process, 1);
        assert!(names().is_empty(), "{:?}", names());
    }
    crate::rights::forget_refusals();
    // Während die Karte steht, liegt dort plötzlich ein anderes mit demselben Namen.
    let process = start("/paket", TRY);
    press(&process, &[RIGHT]);
    write("lang.msix");
    press(&process, &[ENTER]);
    ended(&process, 1);
    assert!(names().is_empty(), "Ein anderes als das gezeigte: {:?}", names());
    write("gut.msix");
    let process = start("/paket", TRY);
    press(&process, &[RIGHT, ENTER]);
    ended(&process, 0);
    assert!(names().len() == 2, "{:?}", names());
    // Das zweite Mal und ohne Unterschrift kommt gar keine Frage.
    ended(&start("/paket", TRY), 1);
    ended(&start("/paket", r"C:\Test\ohne.msix"), 1);
    let full = names().into_iter().find(|name| !name.ends_with(".fertig")).unwrap();
    let process = start("/paket-entfernen", &full);
    press(&process, &[(0x1b, None)]);
    ended(&process, 1);
    assert!(names().len() == 2);
    let process = start("/paket-entfernen", &full);
    press(&process, &[RIGHT, ENTER]);
    ended(&process, 0);
    assert!(names().is_empty(), "{:?}", names());
    crate::rights::forget_refusals();

    // Auch mit allem, was es gibt, bleibt jede Karte auf einem kleinen Bildschirm, und nichts fehlt darauf.
    let long = "W".repeat(200);
    for (rights, others, lines) in [("a", 0, 1), ("t", 0, 1), ("", 0, 1), ("", 100, 1), ("dkmo", 0, 4), ("dkmo", 1, 4), ("dkmocing", 100, 4)] {
        let mut answer = format!("00\n{long}\n1.2.3.4\n{}\n{long}\n{long}\n{rights}\n{}\n2\0", u64::MAX, vec![&*long; others].join("\t")).into_bytes();
        answer.extend([255; 16]);
        let mut look = Look::read(&answer).unwrap();
        assert!(look.picture.is_some() && look.others.len() == others && look.rights().len() == lines, "{rights}: {}", look.rights().len());
        show(None, look.card(), Vec::new(), false).unwrap();
        assert!(test_picture() <= 600, "{rights}: {} hoch", test_picture());
        close();
    }
    for bad in [&b""[..], b"\0", b"00\n\n\nx\n\n\na\n\n0\0", b"00\n\n\n1\n\n\na\n\n0"] {
        assert!(Look::read(bad).is_none());
    }
}
