// SPDX-License-Identifier: GPL-2.0-or-later
//! Ketten aus `pruef/ketten.bin`, erzeugt mit openssl
use crate::{check, is_address, is_host, Certificate, Fault, Roots};

/// 1. Juli 2026
const NOW: u64 = 1_782_864_000;

fn chain(name: &str) -> Vec<Vec<u8>> {
    let mut rest = &include_bytes!("../pruef/ketten.bin")[..];
    let mut take = |count: usize| {
        let (now, later) = rest.split_at(count);
        rest = later;
        now
    };
    loop {
        let length = take(1)[0];
        let found = take(length.into()) == name.as_bytes();
        let count = take(1)[0];
        let parts = (0..count).map(|_| {
            let length = u32::from_le_bytes(take(4).try_into().unwrap());
            take(length as usize).to_vec()
        }).collect();
        if found {
            return parts;
        }
    }
}
fn roots() -> Roots {
    Roots::new(chain("wurzeln").iter().flat_map(|one| [&(one.len() as u32).to_le_bytes()[..], one].concat()).collect())
}
#[test]
fn good() {
    let roots = roots();
    for name in ["gut", "verkehrt", "rsa", "pss", "ed25519", "p384", "begrenzt"] {
        for host in ["www.example.test", "WWW.Example.TEST.", "a.stern.test", "192.0.2.7", "2001:db8::7", "[2001:db8::7]"] {
            assert_eq!(check(&chain(name), &roots, host, NOW), Ok(()), "{name} {host}");
        }
        for host in ["example.test", "stern.test", "a.b.stern.test", ".stern.test", "www.example.test.boese.test", "192.0.2.8", "2001:db8::8", "", "*.stern.test"] {
            assert_eq!(check(&chain(name), &roots, host, NOW), Err(Fault::Name), "{name} {host}");
        }
    }
}
#[test]
fn bad() {
    let roots = roots();
    for (name, fault) in [("luecke", Fault::Unknown), ("fremder", Fault::Unknown), ("selbst", Fault::Unknown), ("sha1", Fault::Unknown), ("abgelaufen", Fault::Expired),
        ("alte-mitte", Fault::Expired), ("zu-frueh", Fault::Early), ("kein-aussteller", Fault::Forbidden), ("stummer", Fault::Forbidden), ("zu-tief", Fault::Forbidden),
        ("ausserhalb", Fault::Forbidden), ("verboten", Fault::Forbidden), ("stern-verboten", Fault::Forbidden), ("client", Fault::Purpose), ("ohne-namen", Fault::Name),
        ("unbekanntes", Fault::Broken)] {
        assert_eq!(check(&chain(name), &roots, "www.example.test", NOW), Err(fault), "{name}");
    }
    assert_eq!(check(&[], &roots, "www.example.test", NOW), Err(Fault::Broken));
    assert_eq!(check(&chain("gut"), &Roots::new(Vec::new()), "www.example.test", NOW), Err(Fault::Unknown));
}
/// Manche Wurzeln gelten nur für einen Namen und alles darunter.
#[test]
fn limited() {
    let bytes: Vec<u8> = chain("wurzeln").iter().flat_map(|one| [&(one.len() as u32).to_le_bytes()[..], one].concat()).collect();
    let only = |area| Roots::new(Vec::new()).with_limited(bytes.clone(), area);
    for area in ["www.example.test", "example.test", "EXAMPLE.test", "test"] {
        assert_eq!(check(&chain("gut"), &only(area), "www.example.test", NOW), Ok(()), "{area}");
        assert_eq!(check(&chain("gut"), &only(area), "WWW.Example.TEST.", NOW), Ok(()), "{area}");
    }
    for area in ["ww.example.test", "w.example.test", "ample.test", "a.www.example.test", "stern.test", "www.example", "example"] {
        assert_eq!(check(&chain("gut"), &only(area), "www.example.test", NOW), Err(Fault::Unknown), "{area}");
    }
    // Nur der Name zählt, nie eine Adresse, und das Zertifikat muss trotzdem auf ihn lauten.
    for host in ["192.0.2.7", "2001:db8::7", "a.stern.test", "www.example.test.stern.test", ""] {
        assert_eq!(check(&chain("gut"), &only("example.test"), host, NOW), Err(Fault::Unknown), "{host}");
    }
    assert_eq!(check(&chain("gut"), &only("example.test"), "example.test", NOW), Err(Fault::Name));
    assert_eq!(check(&chain("abgelaufen"), &only("example.test"), "www.example.test", NOW), Err(Fault::Expired));
    assert_eq!(check(&chain("luecke"), &only("example.test"), "www.example.test", NOW), Err(Fault::Unknown));
    // In der allgemeinen Liste taucht sie nicht auf.
    assert_eq!(only("example.test").iter().count(), 0);
}
#[test]
fn borders_in_time() {
    let (gut, roots) = (chain("gut"), roots());
    let (from, until) = Certificate::read(&gut[0]).unwrap().times();
    assert_eq!((from, until), (1_767_225_600, 2_082_758_400));
    for (now, wanted) in [(from - 1, Err(Fault::Early)), (from, Ok(())), (until, Ok(())), (until + 1, Err(Fault::Expired))] {
        assert_eq!(check(&gut, &roots, "www.example.test", now), wanted);
    }
}
/// Kein verändertes Byte im eigenen Zertifikat und kein abgeschnittenes darf durchkommen, und nichts darf abstürzen.
#[test]
fn damaged() {
    let (gut, roots) = (chain("gut"), roots());
    for at in 0..gut[0].len() {
        for flip in [1, 0x80, 0xff] {
            let mut bad = gut.clone();
            bad[0][at] ^= flip;
            assert!(check(&bad, &roots, "www.example.test", NOW).is_err(), "Byte {at}");
        }
        assert_eq!(check(&[gut[0][..at].to_vec(), gut[1].clone()], &roots, "www.example.test", NOW), Err(Fault::Broken));
    }
    let long = [&gut[0][..], &[0]].concat();
    assert_eq!(check(&[long, gut[1].clone()], &roots, "www.example.test", NOW), Err(Fault::Broken));
    for at in 0..gut[1].len() {
        let mut bad = gut.clone();
        bad[1][at] ^= 1;
        assert!(check(&bad, &roots, "www.example.test", NOW).is_err(), "Aussteller, Byte {at}");
    }
}
#[test]
fn names() {
    for good in ["a", "example.test", "xn--bcher-kva.example", "a_b.test", "1a.test", "127.0.0.1", "::1"] {
        assert!(is_host(good), "{good}");
    }
    let long = "a".repeat(64);
    for bad in ["", ".", "a..b", " a", "a b", "bücher.example", "a\0.test", "a/b", "1.2.3", "256.1.1.1", &long] {
        assert!(!is_host(bad), "{bad}");
    }
    assert!(is_address("192.0.2.1") && is_address("[::1]") && !is_address("example.test"));
}

mod programs {
    use super::NOW;
    use crate::{revoked::State, Fault, Roots};

    fn signer(file: &[u8], roots: &Roots, now: u64) -> Result<String, Fault> {
        crate::signer(file, roots, now, &mut |_| State::Unnamed)
    }

    fn parts() -> Vec<Vec<u8>> {
        split(include_bytes!("../pruef/programme.bin"))
    }
    fn split(mut rest: &[u8]) -> Vec<Vec<u8>> {
        let mut parts = Vec::new();
        while let Some((length, after)) = rest.split_first_chunk() {
            let (one, after) = after.split_at(u32::from_le_bytes(*length) as usize);
            parts.push(one.to_vec());
            rest = after;
        }
        parts
    }
    fn roots(one: &[u8]) -> Roots {
        Roots::new([&(one.len() as u32).to_le_bytes()[..], one].concat())
    }
    #[test]
    fn good_and_bad() {
        let parts = parts();
        let trusted = roots(&parts[0]);
        for file in &parts[1..3] {
            assert_eq!(signer(file, &trusted, NOW).as_deref(), Ok("Beispiel GmbH"));
            assert_eq!(signer(file, &trusted, NOW * 2), Err(Fault::Expired));
            assert_eq!(signer(file, &trusted, 1_600_000_000), Err(Fault::Early));
            assert_eq!(signer(file, &Roots::new(Vec::new()), NOW), Err(Fault::Unknown));
        }
        assert_eq!(signer(&parts[3], &trusted, NOW), Err(Fault::Purpose));
        assert_eq!(signer(&parts[4], &trusted, NOW), Err(Fault::Purpose));
        // Abgelaufen, aber nur beim ersten bestätigt jemand, dass es rechtzeitig unterschrieben wurde.
        assert_eq!(signer(&parts[5], &trusted, NOW).as_deref(), Ok("Beispiel GmbH"));
        assert_eq!(signer(&parts[5], &trusted, 1_580_000_000).as_deref(), Ok("Beispiel GmbH"));
        for file in &parts[6..11] {
            assert_eq!(signer(file, &trusted, NOW), Err(Fault::Expired));
        }
        // Ein Stammzertifikat aus der Datei selbst zählt nicht.
        assert_eq!(signer(&parts[1], &roots(&crate::tests::chain("wurzeln")[0]), NOW), Err(Fault::Unknown));
    }
    /// Wem das System nur bei Zeitstempeln vertraut, der bestätigt die Zeit und sonst nichts.
    #[test]
    fn only_stamps() {
        let parts = split(include_bytes!("../pruef/zeitstempel.bin"));
        let [root, clock, good, swapped] = &parts[..] else { panic!() };
        let list = |one: &[u8]| [&(one.len() as u32).to_le_bytes()[..], one].concat();
        assert_eq!(signer(good, &roots(root), NOW), Err(Fault::Expired));
        let trusted = roots(root).with_stamps(list(clock));
        assert_eq!(signer(good, &trusted, NOW).as_deref(), Ok("Beispiel GmbH"));
        // Auch als es noch galt, war das Programm vom Falschen bestätigt.
        for now in [NOW, 1_590_000_000] {
            assert_eq!(signer(swapped, &trusted, now), Err(Fault::Unknown));
        }
        assert!(trusted.has(root) && !trusted.has(clock));
        let own = crate::Certificate::read(clock).unwrap();
        assert!(!crate::trace(own, &[], &trusted, None, NOW).is_trusted);
        assert!(crate::path_to(std::slice::from_ref(clock), &trusted, "microsoft.com", NOW).is_none());
    }
    /// Certificates of the Microsoft Store name their purposes a second time, in a critical extension of their own. Both lists have to allow programs.
    #[test]
    fn application_policies() {
        let parts = split(include_bytes!("../pruef/policies.bin"));
        let [root, both, any, store, other, empty, broken, below, old, short] = &parts[..] else { panic!() };
        let trusted = roots(root);
        for (name, file, wanted) in [("both", both, Ok("Beispiel GmbH")), ("any", any, Ok("Beispiel GmbH")), ("only the store", store, Err(Fault::Purpose)), ("only the second", other, Err(Fault::Purpose)),
            ("empty", empty, Err(Fault::Broken)), ("broken", broken, Err(Fault::Broken)), ("issuer", below, Err(Fault::Purpose)), ("stamped", old, Ok("Beispiel GmbH")), ("lifetime", short, Err(Fault::Expired))] {
            assert_eq!(signer(file, &trusted, NOW).as_deref(), wanted.as_ref().copied(), "{name}");
            // The store names itself in both lists, here it is only in the second one.
            if wanted.is_ok() {
                let layout = crate::Layout::read(file, file.len()).unwrap();
                let mut sum = |_| Some(<krypto::hash::Sha256 as krypto::hash::Hash>::of(&layout.parts.clone().map(|part| &file[part])).to_vec());
                let found = crate::examine(&file[layout.signature.clone()], &mut sum, &trusted, NOW).unwrap();
                assert!(!crate::Certificate::read(&found.path[0]).unwrap().is_from_store());
            }
        }
    }
    #[test]
    fn nothing_may_change() {
        let parts = parts();
        let trusted = roots(&parts[0]);
        for (which, at) in [2, 5].into_iter().flat_map(|which| (0..parts[which].len()).map(move |at| (which, at))) {
            let mut other = parts[which].clone();
            other[at] ^= 1;
            let result = signer(&other, &trusted, NOW);
            // Die Prüfsumme im Kopf rechnet Windows selbst nach, sie ist nicht unterschrieben.
            if (152..156).contains(&at) {
                assert!(result.is_ok());
            } else if at < 1024 || (1028..1032).contains(&at) {
                assert!(result.is_err(), "{at}");
            }
        }
        let file = &parts[2];
        for end in 0..file.len() {
            assert!(signer(&file[..end], &trusted, NOW).is_err());
        }
        assert!(signer(&[&file[..], b"mehr"].concat(), &trusted, NOW).is_err());
    }
    /// `PROGRAMM=setup.exe LISTEN=daten cargo test -- --ignored --nocapture real`
    #[test]
    #[ignore = "braucht eine echte Datei"]
    fn real() {
        let read = |name: &str| std::fs::read(std::path::Path::new(&std::env::var("LISTEN").unwrap()).join(name)).unwrap();
        let roots = Roots::for_programs(read("aussteller.bin")).with_blocked(read("gesperrt.bin"));
        let now = std::env::var("ZEIT").ok().map(|time| time.parse().unwrap()).unwrap_or(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs());
        for name in std::env::var("PROGRAMM").unwrap().split(';') {
            println!("{name}: {:?}", signer(&std::fs::read(name).unwrap(), &roots, now));
        }
    }
}

mod withdrawn {
    use super::NOW;
    use crate::{revoked::{by_answer, by_list, name_of, place, question, read_order, worst, write_order, Answer, State}, Certificate, Fault};

    /// Der 1. März und der 1. Februar 2026
    const TOLD: u64 = 1_772_323_200;
    const LOST: u64 = 1_769_904_000;

    fn piece(name: &str) -> &'static [u8] {
        let mut rest = &include_bytes!("../pruef/widerruf.bin")[..];
        loop {
            let (own, after) = rest[1..].split_at(rest[0].into());
            let (length, after) = after.split_first_chunk().unwrap();
            let (piece, after) = after.split_at(u32::from_le_bytes(*length) as usize);
            if own == name.as_bytes() {
                return piece;
            }
            rest = after;
        }
    }
    fn read(name: &str) -> Certificate<'static> {
        Certificate::read(piece(&format!("{name}.der"))).unwrap()
    }
    fn listed(list: &str, own: &str, issuer: &str, now: u64) -> Option<State> {
        by_list(piece(&format!("{list}.crl")), &read(own), &read(issuer), now).map(|answer| answer.state)
    }
    #[test]
    fn lists() {
        assert_eq!(read("gut").lists(), ["http://www.example.test/mitte.crl"]);
        assert_eq!(read("gefragt-gut").responders(), ["http://www.example.test/gefragt-gut.ocsp"]);
        assert!(read("gut").responders().is_empty() && !read("ohne").is_listed());
        for list in ["mitte", "ort", "benutzer"] {
            assert_eq!(listed(list, "gut", "mitte", NOW), Some(State::Good), "{list}");
            assert_eq!(listed(list, "gesperrt", "mitte", NOW), Some(State::Revoked(LOST)), "{list}");
        }
        assert_eq!(listed("wurzel", "mitte", "wurzel", NOW), Some(State::Good));
        assert_eq!(listed("wurzel", "tote-mitte", "wurzel", NOW), Some(State::Revoked(LOST)));
        // Nur für andere, nur zum Teil, ergänzt eine andere oder enthält etwas Wichtiges, das wir nicht kennen
        for list in ["woanders", "aussteller", "gruende", "fremde", "ergaenzung", "unbekannt", "alt", "fremd", "sha1", "stumm", "wurzel"] {
            for own in ["gut", "gesperrt"] {
                assert_eq!(listed(list, own, "mitte", NOW), None, "{list}");
            }
        }
        // Dieser Aussteller darf keine Listen unterschreiben, und ein fremder hat das Zertifikat nicht ausgestellt.
        assert_eq!(listed("stumm", "unter-stumm", "stumm", NOW), None);
        assert_eq!(listed("mitte", "gut", "fremd", NOW), None);
        assert_eq!(listed("fremd", "gut", "fremd", NOW), None);
        // Vor dem Anfang und nach dem Ende
        for now in [1_767_225_600 - 301, 2_808_691_200 + 1] {
            assert_eq!(listed("mitte", "gut", "mitte", now), None, "{now}");
        }
    }
    #[test]
    fn answers() {
        // openssl schreibt die Zeit der Aufnahme hinein.
        const THEN: u64 = 1_830_000_000;
        let ask = |answer: &str, own: &str, now| by_answer(piece(&format!("{answer}.ocsp")), &read(own), &read("mitte"), now).map(|answer| answer.state);
        for answer in ["gefragt-gut", "selbst"] {
            assert_eq!(ask(answer, "gefragt-gut", THEN), Some(State::Good), "{answer}");
        }
        assert_eq!(ask("gefragt-gesperrt", "gefragt-gesperrt", THEN), Some(State::Revoked(TOLD)));
        for (answer, own, now) in [("gefragt-gut", "gefragt-gesperrt", THEN), ("gefragt-gesperrt", "gefragt-gut", THEN), ("anmassend", "gefragt-gut", THEN), ("unbekannt", "gut", THEN),
            ("gefragt-gut", "gefragt-gut", NOW), ("gefragt-gut", "gefragt-gut", 2 * THEN)] {
            assert_eq!(ask(answer, own, now), None, "{answer} {own} {now}");
        }
        for own in ["gefragt-gut", "gefragt-gesperrt"] {
            assert_eq!(question(&read(own), &read("mitte")).as_deref(), Some(piece(&format!("{own}.frage"))));
        }
    }
    /// Kein verändertes und kein abgeschnittenes Byte darf durchkommen, und nichts darf abstürzen.
    #[test]
    fn damaged() {
        let (own, issuer) = (read("gesperrt"), read("mitte"));
        let list = piece("mitte.crl");
        for at in 0..list.len() {
            for flip in [1, 0x80, 0xff] {
                let mut bad = list.to_vec();
                bad[at] ^= flip;
                assert_eq!(by_list(&bad, &own, &issuer, NOW), None, "Byte {at}");
            }
            assert_eq!(by_list(&list[..at], &own, &issuer, NOW), None);
        }
        let (own, answer) = (read("gefragt-gesperrt"), piece("gefragt-gesperrt.ocsp"));
        for at in 0..answer.len() {
            let mut bad = answer.to_vec();
            bad[at] ^= 1;
            // Am mitgeschickten Zertifikat darf sich nichts ändern, was etwas ausmacht. Falsch herum wird die Auskunft nie.
            assert!(!by_answer(&bad, &own, &issuer, 1_830_000_000).is_some_and(|answer| answer.state != State::Revoked(TOLD)), "Byte {at}");
            assert_eq!(by_answer(&answer[..at], &own, &issuer, 1_830_000_000), None);
        }
    }
    #[test]
    fn programs() {
        let root = piece("wurzel.der");
        let roots = crate::Roots::new([&(root.len() as u32).to_le_bytes()[..], root].concat());
        let ask = |path: &[Vec<u8>]| {
            let all: Vec<_> = path.iter().map(|raw| Certificate::read(raw).unwrap()).collect();
            let states: Vec<_> = all.windows(2).zip(["mitte.crl", "wurzel.crl"]).map(|(two, list)| by_list(piece(list), &two[0], &two[1], NOW).unwrap().state).collect();
            worst(&states)
        };
        for (name, wanted) in [("gut", Ok("Beispiel GmbH")), ("gesperrt", Err(Fault::Revoked)), ("vorher", Ok("Beispiel GmbH")), ("nachher", Err(Fault::Revoked))] {
            let file = piece(&format!("{name}.exe"));
            assert_eq!(crate::signer(file, &roots, NOW, &mut { ask }).as_deref(), wanted.as_ref().copied(), "{name}");
            // Wer nichts erfährt, sieht nur die Unterschrift.
            assert!(crate::signer(file, &roots, NOW, &mut |_| State::Offline).is_ok());
        }
    }
    #[test]
    fn orders() {
        let path = vec![vec![1; 300], vec![2; 5], Vec::new()];
        let bytes = write_order(&path);
        let parts = read_order(&bytes).unwrap();
        assert_eq!(parts, path);
        assert!(read_order(&bytes[1..]).is_none() && read_order(&bytes[..bytes.len() - 1]).is_none() && read_order(&[0; 44]).is_none());
        assert!(name_of(&parts) != name_of(&parts[1..]) && name_of(&parts) != name_of(&parts[..2]));
        for state in [State::Good, State::Revoked(7), State::Offline, State::Unnamed] {
            let answer = Answer { state, until: 9 };
            assert_eq!(Answer::read(&answer.write()), Some(answer));
        }
        assert!(Answer::read(&[9; 24]).is_none());
        assert_eq!(worst(&[State::Good, State::Offline, State::Revoked(9), State::Revoked(3), State::Unnamed]), State::Revoked(3));
        assert_eq!(worst(&[State::Good, State::Unnamed]), State::Unnamed);
        let put = |url| place(url).map(|(host, port, path)| format!("{host} {port} {path}"));
        assert_eq!(put("http://a.test/b?c#d").as_deref(), Some("a.test 80 /b?c"));
        assert_eq!(put("http://a.test/crl/Code Signing 2024.crl").as_deref(), Some("a.test 80 /crl/Code%20Signing%202024.crl"));
        assert_eq!(put("HTTP://a.test:81").as_deref(), Some("a.test 81 /"));
        for bad in ["https://a.test/", "ldap://a.test/", "http://", "http://a b/", "http://nutzer@a.test/", "http://a.test:x/", "http://a.test/\r\nX: 1"] {
            assert!(put(bad).is_none(), "{bad}");
        }
    }
}

mod lists {
    use super::NOW;
    use crate::{check, judge, lists::*, trace, Certificate, Fault, Roots, PROGRAMS, STAMPS};

    fn piece(wanted: &str) -> &'static [u8] {
        let mut rest = &include_bytes!("../pruef/listen.bin")[..];
        loop {
            let (name, after) = rest[1..].split_at(rest[0].into());
            let (length, after) = after.split_first_chunk().unwrap();
            let (one, after) = after.split_at(u32::from_le_bytes(*length) as usize);
            if name == wanted.as_bytes() {
                return one;
            }
            rest = after;
        }
    }
    fn make(name: &str, old: &[u8]) -> Option<Vec<u8>> {
        authorities(piece(name), old, &[piece("wurzel")], piece("anker"), NOW)
    }
    fn block(name: &str) -> Option<Vec<u8>> {
        blocked(piece(name), &[], piece("anker"), NOW)
    }
    fn faults(roots: &Roots, purpose: &[u8]) -> Vec<Fault> {
        trace(Certificate::read(piece("eigenes")).unwrap(), &[], roots, Some(purpose), NOW).faults
    }
    #[test]
    fn rules() {
        for (name, programs, stamps) in [("frei", true, true), ("beides", true, true), ("nur-zeit", false, true), ("verboten", false, true), ("server-verboten", true, true),
            ("zu-ende", false, false), ("endet", true, true), ("keine-neuen", false, false), ("neue-ab", true, true), ("aufgehoben", true, true), ("aussteller-zu-ende", false, false), ("keine-neuen-server", true, true),
            ("keine-neuen-programme", false, true)] {
            let roots = Roots::for_programs(make(&format!("liste-{name}"), &[]).unwrap());
            assert_eq!(faults(&roots, PROGRAMS).is_empty(), programs, "{name}");
            // Für Zeitstempel ist das eigene Zertifikat nicht gedacht. Hier zählt nur, ob der Aussteller dafür bürgt.
            assert_eq!(!faults(&roots, STAMPS).contains(&Fault::Unknown), stamps, "{name}");
        }
        assert_eq!(make("liste-nur-server", &[]).map(|list| Roots::for_programs(list).iter().count()), Some(0));
        assert_eq!(make("liste-kaputt", &[]), None);
    }
    /// Für Server bürgt aus dieser Liste niemand, auch wenn er es bei Windows darf.
    #[test]
    fn never_for_servers() {
        let roots = Roots::for_programs(make("liste-nur-zeit", &[]).unwrap());
        assert_eq!(check(&[piece("server").to_vec()], &roots, "www.example.test", NOW), Err(Fault::Unknown));
        let roots = Roots::for_programs(make("liste-endet", &[]).unwrap());
        assert_eq!(check(&[piece("server").to_vec()], &roots, "www.example.test", NOW), Err(Fault::Unknown));
        let roots = Roots::for_programs(make("liste-beides", &[]).unwrap());
        assert_eq!(check(&[piece("server").to_vec()], &roots, "www.example.test", NOW), Err(Fault::Unknown));
    }
    #[test]
    fn only_from_microsoft() {
        for name in ["von-programm", "falscher-zweck", "von-fremdem", "zu-spaet", "unvollstaendig", "ohne-summe", "sperre-andere"] {
            assert_eq!(make(name, &[]), None, "{name}");
        }
        for name in ["sperre-falscher-zweck", "sperre-leer", "sperre-zu-kurz", "liste-frei"] {
            assert_eq!(block(name), None, "{name}");
        }
        let list = piece("liste-frei");
        let new = |list: &[u8], more: &[&[u8]], anchor: &str, now| authorities(list, &[], more, piece(anchor), now);
        assert!(new(list, &[piece("wurzel")], "anker", NOW).is_some());
        // Falscher Anker, fehlendes oder vertauschtes Zertifikat, Liste aus der Zukunft
        assert!(new(list, &[piece("wurzel")], "wurzel", NOW).is_none());
        assert!(new(list, &[], "anker", NOW).is_none() && new(list, &[piece("eigenes")], "anker", NOW).is_none());
        assert!(new(list, &[piece("wurzel")], "anker", 1_770_000_000).is_none());
        assert!(authorities(list, &[], &[piece("wurzel")], ANCHOR, NOW).is_none());
    }
    #[test]
    fn nothing_may_change() {
        let good = make("liste-endet", &[]);
        let list = piece("liste-endet");
        for at in 0..list.len() {
            let mut other = list.to_vec();
            other[at] ^= 1;
            let result = authorities(&other, &[], &[piece("wurzel")], piece("anker"), NOW);
            assert!(result.is_none() || result == good, "Byte {at}");
            assert!(authorities(&list[..at], &[], &[piece("wurzel")], piece("anker"), NOW).is_none());
        }
        let good = block("sperre-eigenes");
        let list = piece("sperre-eigenes");
        for at in 0..list.len() {
            let mut other = list.to_vec();
            other[at] ^= 1;
            let result = blocked(&other, &[], piece("anker"), NOW);
            assert!(result.is_none() || result == good, "Byte {at}");
        }
    }
    /// Der schnelle Blick auf den Inhaber sieht bei jedem Aussteller aus der echten Liste dasselbe wie das ganze Lesen.
    #[test]
    fn subjects() {
        let roots = Roots::for_programs(include_bytes!("../../daten/aussteller.bin").to_vec());
        assert!(roots.iter().count() > 300 && roots.iter().count() == roots.raw().count());
        assert!(roots.iter().all(|one| Certificate::subject_of(one.raw()) == Some(one.subject())));
    }
    #[test]
    fn only_newer() {
        let old = make("liste-frei", &[]).unwrap();
        // Das Zertifikat kommt jetzt aus der alten Liste.
        let new = authorities(piece("neuer"), &old, &[], piece("anker"), NOW).unwrap();
        assert!(time_of(&new) > time_of(&old));
        assert_eq!(make("liste-frei", &old), None);
        assert_eq!(make("liste-frei", &new), None);
        // Mit einer kaputten alten geht es von vorn los.
        assert!(make("liste-frei", b"NyuListe kaputt").is_some());
    }
    #[test]
    fn blocked_everywhere() {
        let plain = [&(piece("wurzel").len() as u32).to_le_bytes()[..], piece("wurzel")].concat();
        let server = [piece("server").to_vec()];
        let programs = |name: &str| Roots::for_programs(make("liste-frei", &[]).unwrap()).with_blocked(block(name).unwrap());
        let servers = |name: &str| Roots::new(plain.clone()).with_blocked(block(name).unwrap());
        for (name, wanted) in [("eigenes", true), ("schluessel", true), ("wurzel", true), ("andere", false), ("server", false), ("gekuerzt", false)] {
            assert_eq!(faults(&programs(&format!("sperre-{name}")), PROGRAMS).contains(&Fault::Blocked), wanted, "{name}");
        }
        for (name, wanted) in [("server", true), ("wurzel", true), ("andere", false), ("eigenes", false)] {
            let found = judge(&server, &servers(&format!("sperre-{name}")), "www.example.test", NOW).unwrap();
            assert_eq!((found.contains(&Fault::Blocked), found.is_empty()), (wanted, !wanted), "{name}");
        }
    }
    #[test]
    fn broken_files_vouch_for_nobody() {
        for bytes in [&b""[..], b"NyuListe", &[7; 100]] {
            assert_eq!(Roots::for_programs(bytes.to_vec()).iter().count(), 0);
            // Ohne lesbare Sperrliste gilt gar nichts mehr, auch nicht bei Verbindungen.
            let roots = Roots::for_programs(make("liste-frei", &[]).unwrap()).with_blocked(bytes.to_vec());
            assert!(roots.iter().count() == 0 && faults(&roots, PROGRAMS).contains(&Fault::Unknown));
        }
        let good = make("liste-frei", &[]).unwrap();
        for end in 0..good.len() {
            assert_eq!(Roots::for_programs(good[..end].to_vec()).iter().count(), 0);
        }
    }
}
