// SPDX-License-Identifier: GPL-2.0-or-later
use super::{history::told, *};
use crate::agent::*;
use alloc::{string::String, vec};

fn target(text: &str) -> Target {
    Target::read(text).unwrap_or_else(|| panic!("{text}"))
}
#[test]
fn targets_are_read_and_written() {
    for text in ["example.com", "example.com:443", "*.example.com", "192.0.2.7", "192.0.2.7:8080", "2001:db8::7", "[2001:db8::7]:443", "nas", "127.0.0.1:3000"] {
        assert_eq!(target(text).write(), text);
    }
    assert_eq!(target("Example.COM.").write(), "example.com");
    assert_eq!(target("localhost:3000"), target("127.0.0.1:3000"));
    assert_eq!(target("[::1]:3000"), target("127.0.0.1:3000"));
    for text in ["", ".", "*", "*.com", "*.", "a..b", "example.com:", "example.com:0", "example.com:+1", "example.com:70000", "192.0.2", "192.0.2.07", "192.0.2.7.1", "3232235777",
        "https://example.com", "example.com/a", "a b", "a.*.com", "[example.com]:1", "[2001:db8::7", "exämple.com", "a\nziel b"] {
        assert_eq!(Target::read(text), None, "{text}");
    }
}
#[test]
fn typed_targets_may_be_web_addresses() {
    for (text, wanted) in [(" example.com ", "example.com"), ("https://Example.com/a?b#c", "example.com:443"), ("HTTP://example.com:8080/", "example.com:8080"),
        ("http://[2001:db8::7]/a", "[2001:db8::7]:80"), ("example.com/", "example.com"), ("nas:22", "nas:22")] {
        assert_eq!(Target::typed(text), Some(target(wanted)), "{text}");
    }
    for text in ["", "https://", "ftp://example.com", "example.com/a", "https://user@example.com/"] {
        assert_eq!(Target::typed(text), None, "{text}");
    }
    assert_eq!((target("*.example.com").shown(), target("[2001:db8::7]:443").shown()), ("*.example.com".into(), "2001:db8::7, Port 443".into()));
    for (text, near) in [("nas:22", true), ("drucker.fritz.box", true), ("127.0.0.1:3000", true), ("192.168.1.1", true), ("192.0.2.7", false), ("example.com", false), ("*.example.org", false)] {
        assert_eq!(target(text).is_near(), near, "{text}");
    }
}
#[test]
fn a_name_counts_only_as_far_as_it_was_heard() {
    let (one, two, router) = (v4(0xc000_0201), v4(0xc000_0202), v4(0xc0a8_0101));
    let targets = [target("example.com:443"), target("*.example.org"), target("192.0.2.9:22")];
    let mut heard = Heard::default();
    let may = |heard: &Heard, ip, port, near| may_reach(targets.iter(), heard, Address { ip, port }, near);
    assert!(!may(&heard, one, 443, false));
    heard.add("example.com", &[one]);
    heard.add("example.net", &[two]);
    heard.add("example.org", &[two]);
    assert!(may(&heard, one, 443, false) && !may(&heard, one, 80, false));
    assert!(!may(&heard, two, 443, false));
    heard.add("a.example.org", &[two]);
    assert!(may(&heard, two, 80, false));
    assert!(may(&heard, v4(0xc000_0209), 22, true) && !may(&heard, v4(0xc000_0209), 23, true));
    // Ein fremder Name, der auf den Router zeigt, öffnet ihn nicht.
    heard.add("a.example.org", &[router]);
    assert!(!may(&heard, router, 80, true));
    heard.clear();
    assert!(!may(&heard, one, 443, false));
    // `notexample.org` gehört jemand anderem.
    assert!(!target("*.example.org").names("notexample.org") && !target("*.example.org").names("example.org") && !target("*.example.org").names(".example.org"));
}
#[test]
fn heard_names_do_not_grow_forever() {
    let mut heard = Heard::default();
    (0..3000).for_each(|ip| heard.add("example.com", &[v4(ip)]));
    let targets = [target("example.com")];
    let may = |ip| may_reach(targets.iter(), &heard, Address { ip: v4(ip), port: 1 }, false);
    assert!(may(2999) && may(2000) && !may(100));
}

fn rules() -> Rules {
    Rules {
        user: 2,
        name: "Claude Code".into(),
        program: r"C:\Programme\Claude\claude.exe".into(),
        folders: vec![Folder { path: r"C:\Benutzer\Test\Projekte\App".into(), changes: true }, Folder { path: r"D:\Vorlagen".into(), changes: false }],
        targets: vec![target("api.example.com:443"), target("*.example.org")],
        memory: 4096,
        asks: true,
    }
}
#[test]
fn rules_survive_the_file() {
    let all = [(1, rules()), (7, Rules { name: "Mello agent 2".into(), asks: false, folders: Vec::new(), ..rules() })];
    let text = write_all(all.iter().map(|(number, rules)| (*number, rules)));
    assert_eq!(read_all(&text), all);
    assert_eq!(read_shown(&write_shown(&[(7, 3)], all.iter().map(|(number, rules)| (*number, rules)))), (vec![(7, 3)], all.to_vec()));
    assert_eq!((read_shown("läuft x 1\nläuft 1"), read_all("")), ((vec![], vec![]), vec![]));
    assert_eq!(read_all(&text.replacen("Agenten 1", "Agenten 2", 1)), []);
    // Ein verdorbener Agent fehlt ganz, der andere bleibt.
    assert_eq!(read_all(&text.replacen("ziel *.example.org", "ziel *", 1)), [all[1].clone()]);
    assert_eq!(read_all(&text.replacen("agent 7", "agent 1", 1)), [all[0].clone()]);
    assert_eq!(read_all(&text.replacen("agent 1", "agent 0", 1)), [all[1].clone()]);
}
#[test]
fn bad_rules_are_refused() {
    let bad = |change: fn(&mut Rules)| {
        let mut rules = rules();
        change(&mut rules);
        !rules.is_fine()
    };
    assert!(rules().is_fine());
    assert!(bad(|rules| rules.name = "a\nziel *.example.com".into()) && bad(|rules| rules.name = " ".into()) && bad(|rules| rules.name = "a".repeat(65)));
    assert!(bad(|rules| rules.program = "claude.exe".into()) && bad(|rules| rules.memory = 0));
    for path in [r"C:\", "C:", r"C:\a\..\b", r"C:\a\\b", r"C:\a\", r"\\?\C:\a", r"C:\a:b", "C:/a", "C:\\a\nb", r"C:\a. ", r"c:\a"] {
        let mut rules = rules();
        rules.folders[0].path = path.into();
        assert!(!rules.is_fine(), "{path}");
    }
}
#[test]
fn only_more_needs_a_yes() {
    let with = |change: fn(&mut Rules)| {
        let mut new = rules();
        change(&mut new);
        new.is_more_than(&rules())
    };
    assert!(!with(|_| ()) && !with(|new| new.folders.clear()) && !with(|new| new.targets.clear()) && !with(|new| new.memory = 100) && !with(|new| new.name = "x".into()));
    assert!(!with(|new| new.folders[0].changes = false) && !with(|new| new.folders[0].path += r"\src"));
    assert!(!with(|new| new.targets[1] = target("a.example.org:80")) && !with(|new| new.targets[1] = target("*.a.example.org")));
    assert!(with(|new| new.folders[1].changes = true) && with(|new| new.folders[0].path = r"C:\Benutzer\Test\Projekte".into()));
    assert!(with(|new| new.folders[0].path += "2"));
    assert!(with(|new| new.targets[0].port = None) && with(|new| new.targets[1] = target("example.org")) && with(|new| new.targets[1] = target("192.0.2.1")));
    assert!(with(|new| new.memory += 1) && with(|new| new.program = r"C:\a.exe".into()) && with(|new| new.user = 1));
}
#[test]
fn folders_end_at_their_name() {
    assert!(is_below(r"C:\Projekte", r"c:\projekte") && is_below(r"C:\PROJEKTE\ä", r"C:\Projekte") && is_below(r"C:\Projekte\ä\x", r"C:\Projekte\ä"));
    assert!(!is_below(r"C:\Projekte2", r"C:\Projekte") && !is_below(r"C:\", r"C:\Projekte") && !is_below(r"C:\Strasse", r"C:\Straße"));
}
#[test]
fn folders_in_folders_are_tidied() {
    let after = |list: &[(&str, bool)], at| {
        let mut folders: Vec<_> = list.iter().map(|(path, changes)| Folder { path: (*path).into(), changes: *changes }).collect();
        tidy(&mut folders, at).map(|()| folders.iter().map(|folder| folder.path.clone()).collect::<Vec<_>>())
    };
    let (outer, inner, other) = (r"C:\a", r"C:\a\b", r"C:\ab");
    assert_eq!(after(&[(inner, false), (other, false), (outer, false)], 2).unwrap(), [other, outer]);
    // Ändern im inneren Ordner bleibt, wenn der äußere nur gelesen wird.
    assert_eq!(after(&[(inner, true), (outer, false)], 1).unwrap(), [inner, outer]);
    assert_eq!(after(&[(outer, false), (inner, true)], 1).unwrap(), [outer, inner]);
    assert!(after(&[(outer, true), (inner, false)], 1).is_err() && after(&[(outer, false), (outer, false)], 1).is_err());
}

fn query(name: &str, flags: u16, extra: &[u8], additional: u8) -> Vec<u8> {
    let mut out = vec![0x12, 0x34, (flags >> 8) as u8, flags as u8, 0, 1, 0, 0, 0, 0, 0, additional];
    for part in name.split('.') {
        out.push(part.len() as u8);
        out.extend(part.as_bytes());
    }
    out.extend([0, 0, 1, 0, 1]);
    out.extend(extra);
    out
}
#[test]
fn only_plain_questions_count() {
    let name = Some(String::from("www.example.com"));
    assert_eq!(dns::asked(&query("www.Example.com", 0x0100, &[], 0)), name);
    assert_eq!(dns::asked(&query("www.example.com", 0x0100, &[0, 0, 41, 4, 208, 0, 0, 0, 0, 0, 0], 1)), name);
    // Alles, was außer der Frage noch etwas mitnähme
    assert_eq!(dns::asked(&query("www.example.com", 0x0100, b"geheim", 0)), None);
    assert_eq!(dns::asked(&query("www.example.com", 0x0100, &[0, 0, 41, 4, 208, 0, 0, 0, 0, 0, 2, 65, 66], 1)), None);
    assert_eq!(dns::asked(&query("www.example.com", 0x0100, &[0, 0, 16, 4, 208, 0, 0, 0, 0, 0, 0], 1)), None);
    assert_eq!(dns::asked(&query("www.example.com", 0x8100, &[], 0)), None);
    assert_eq!(dns::asked(&query("www.example.com", 0x2900, &[], 0)), None);
    assert_eq!(dns::asked(&query("a b.example.com", 0x0100, &[], 0)), None);
    let fine = query("www.example.com", 0x0100, &[], 0);
    (0..fine.len()).for_each(|end| assert_eq!(dns::asked(&fine[..end]), None));
    // Ein Verweis auf sich selbst
    assert_eq!(dns::asked(&[0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 192, 12, 0, 1, 0, 1]), None);
}

/// Zwei Agenten (1 und 2) und ein gewöhnliches Programm (0) an einem Netz
fn rooms(first: &[&str]) -> Stack {
    let mut stack = stack();
    stack.set_room(1, first.iter().map(|text| target(text)).collect());
    stack.set_room(2, vec![target("127.0.0.1")]);
    stack
}
fn socket(stack: &mut Stack, kind: Kind, room: u32) -> Id {
    let id = stack.open(kind, Family::Four, 10 + room, Permission::Unknown).unwrap();
    if room != 0 {
        stack.confine(id, room).unwrap();
    }
    id
}
fn serve(stack: &mut Stack, room: u32, port: u16) -> Id {
    let id = socket(stack, Kind::Stream, room);
    stack.bind(id, address(0, port)).unwrap();
    stack.listen(id, 99).unwrap();
    id
}
/// Fragt nach `name` und bekommt vom Nameserver `ip` genannt.
fn look_up(stack: &mut Stack, id: Id, name: &str, ip: u32) -> Result<usize, Error> {
    let sent = stack.send_to(id, &query(name, 0x0100, &[], 0), address(GATEWAY, 53), 0)?;
    let port = stack.local(id)?.port;
    deliver(stack, 0, GATEWAY, OWN, UDP, &udp(address(GATEWAY, 53), address(OWN, port), &told(&name.split('.').collect::<Vec<_>>(), ip)));
    Ok(sent)
}
const NO: Result<(), Error> = Err(Error::Denied);

#[test]
fn an_agent_reaches_only_its_targets() {
    let mut stack = rooms(&["example.com:443", "192.0.2.9:22"]);
    let udp = socket(&mut stack, Kind::Datagram, 1);
    let connect = |stack: &mut Stack, ip, port| {
        let id = socket(stack, Kind::Stream, 1);
        (id, stack.connect(id, address(ip, port)))
    };
    assert_eq!(connect(&mut stack, FAR, 443).1, NO);
    // Auch wer ausdrücklich noch gefragt werden will, bekommt keine halbe Verbindung.
    let soon = socket(&mut stack, Kind::Stream, 1);
    assert_eq!(stack.connect_soon(soon, address(FAR, 443), true), Err(Error::Denied));
    assert_eq!(stack.send_to(udp, b"x", address(FAR, 443), 0), Err(Error::Denied));
    stack.connect(udp, address(FAR, 443)).unwrap();
    assert_eq!(stack.send(udp, b"x", 0), Err(Error::Denied));
    stack.connect(udp, Address::default()).unwrap();
    assert!(wire(&mut stack, 0).is_empty(), "etwas ging hinaus");

    look_up(&mut stack, udp, "example.com", FAR).unwrap();
    assert_eq!(connect(&mut stack, FAR, 80).1, NO);
    let (open, result) = connect(&mut stack, FAR, 443);
    assert_eq!((result, connect(&mut stack, 0xc000_0209, 22).1, connect(&mut stack, 0xc000_0209, 23).1), (Ok(()), Ok(()), NO));
    stack.run(0);
    assert_eq!(wire(&mut stack, 0).len(), 3); // Frage und zwei Verbindungen
    // Andere Programme fragen weiter den Benutzer, für einen Raum, den es nicht gibt, gilt nichts.
    let other = socket(&mut stack, Kind::Stream, 0);
    assert_eq!(stack.connect(other, address(FAR, 443)), Err(Error::Asking));
    let lost = socket(&mut stack, Kind::Stream, 9);
    assert_eq!((stack.connect(lost, address(FAR, 443)), stack.connect(lost, address(LOCAL, 443))), (NO, NO));
    // Kein Ja und kein Nein der Firewall ändert etwas daran, und herein kommt auch niemand.
    stack.permit(11, Permission::Allowed);
    stack.admit(11, true);
    assert_eq!(connect(&mut stack, FAR, 81).1, NO);
    serve(&mut stack, 1, 80);
    deliver(&mut stack, 0, GATEWAY, OWN, TCP, &tcp(GATEWAY, OWN, &Segment { from: 9, to: 80, flags: SYN, window: 1000, ..Default::default() }));
    stack.run(0);
    assert!(wire(&mut stack, 0).is_empty());

    assert_eq!(stack.missed(1).iter().map(Target::write).collect::<Vec<_>>(),
        ["203.0.113.7:443", "example.com:80", "192.0.2.9:23", "example.com:81"]);
    assert!(stack.missed(1).is_empty());
    // Entzogen: Die Verbindung endet sofort.
    assert_eq!(stack.error(open), Ok(None));
    stack.set_room(1, vec![target("192.0.2.9:22")]);
    assert_eq!(stack.error(open), Ok(Some(Error::Denied)));
    stack.drop_room(1);
    assert_eq!(connect(&mut stack, 0xc000_0209, 22).1, NO);
}
/// Durch Fragen an den Nameserver kommt nichts hinaus.
#[test]
fn questions_carry_nothing_out() {
    let mut stack = rooms(&["example.com", "192.0.2.1"]);
    let udp = socket(&mut stack, Kind::Datagram, 1);
    let ask = |stack: &mut Stack, bytes: &[u8]| stack.send_to(udp, bytes, address(GATEWAY, 53), 0);
    // Auch nicht, wenn der Benutzer den Router selbst erlaubt hat, der hier zugleich der Nameserver ist
    for bytes in [query("geheim.example.net", 0x0100, &[], 0), query("geheim.example.com", 0x0100, &[], 0), b"geheim".to_vec(), query("example.com", 0x0100, b"geheim", 0)] {
        assert_eq!(ask(&mut stack, &bytes), Err(Error::Denied));
    }
    let tcp = socket(&mut stack, Kind::Stream, 1);
    assert_eq!(stack.connect(tcp, address(GATEWAY, 53)), NO);
    assert!(wire(&mut stack, 0).is_empty());
    assert!(ask(&mut stack, &query("example.com", 0x0100, &[], 0)).is_ok());
    assert_eq!(stack.connect(tcp, address(GATEWAY, 80)), Ok(()));
    assert_eq!(stack.missed(1).iter().map(Target::write).collect::<Vec<_>>(), ["geheim.example.net", "geheim.example.com"]);
}
/// Ein erlaubter Name, der plötzlich auf den Router oder diesen Rechner zeigt, öffnet nichts.
#[test]
fn names_do_not_open_home() {
    let mut stack = rooms(&["example.com"]);
    let udp = socket(&mut stack, Kind::Datagram, 1);
    for ip in [GATEWAY, 0xc000_0220, 0xc0a8_b201, 0x0a00_0001, 0x6440_0001, 0xa9fe_a9fe, OWN, LOCAL] {
        serve(&mut stack, 0, 1000 + (ip % 1000) as u16);
        look_up(&mut stack, udp, "example.com", ip).unwrap();
        let id = socket(&mut stack, Kind::Stream, 1);
        assert_eq!(stack.connect(id, address(ip, 1000 + (ip % 1000) as u16)), NO, "{ip:x}");
    }
    // Eine Antwort, die nicht vom Nameserver kommt, zählt nicht.
    stack.set_room(1, vec![target("example.com"), target("192.0.2.9")]);
    stack.send_to(udp, b"x", address(0xc000_0209, 53), 0).unwrap();
    let port = stack.local(udp).unwrap().port;
    deliver(&mut stack, 0, 0xc000_0209, OWN, UDP, &super::udp(address(0xc000_0209, 53), address(OWN, port), &told(&["example", "com"], FAR)));
    let id = socket(&mut stack, Kind::Stream, 1);
    assert_eq!(stack.connect(id, address(FAR, 443)), NO);
}
/// Auf diesem Rechner: der eigene Testserver ja, fremde Dienste nein, andere Agenten nie.
#[test]
fn rooms_are_apart() {
    let mut stack = rooms(&[]);
    let own = serve(&mut stack, 1, 3000);
    let service = serve(&mut stack, 0, 5000);
    let other = serve(&mut stack, 2, 4000);
    let connect = |stack: &mut Stack, room, ip, port| {
        let id = socket(stack, Kind::Stream, room);
        let result = stack.connect(id, address(ip, port));
        stack.run(0);
        (result, stack.state(id).unwrap() & CONNECTED != 0)
    };
    for ip in [LOCAL, OWN, 0x7f01_0203] {
        assert_eq!(connect(&mut stack, 1, ip, 3000), (Ok(()), true));
        assert_eq!(connect(&mut stack, 1, ip, 5000), (NO, false));
        assert_eq!(connect(&mut stack, 1, ip, 4000), (NO, false));
        // Der zweite darf an diesen Rechner, an den Raum des ersten trotzdem nicht.
        assert_eq!(connect(&mut stack, 2, ip, 5000), (Ok(()), true));
        assert_eq!(connect(&mut stack, 2, ip, 3000), (NO, false));
        // Der Benutzer sieht sich im Browser an, was der Agent gebaut hat.
        assert_eq!(connect(&mut stack, 0, ip, 3000), (Ok(()), true));
        // Wo niemand wartet, steht das auch da, sonst könnte er nicht auf seinen Server warten.
        assert_eq!(connect(&mut stack, 1, ip, 6000), (Ok(()), false));
    }
    assert!(stack.accept(own).is_ok() && stack.accept(service).is_ok() && stack.accept(other) == Err(Error::WouldBlock));
    // Ein zweiter Lauscher auf demselben Port unter anderer Adresse macht den Weg nicht frei.
    let narrow = socket(&mut stack, Kind::Stream, 0);
    assert_eq!(stack.bind(narrow, address(LOCAL, 3000)), Err(Error::InUse));

    // Dasselbe mit UDP
    let ports = [(1, 3000), (0, 5000), (2, 4000)].map(|(room, port)| {
        let id = socket(&mut stack, Kind::Datagram, room);
        stack.bind(id, address(0, port)).unwrap();
        id
    });
    let [first, plain, second] = ports;
    assert_eq!(stack.send_to(first, b"x", address(LOCAL, 5000), 0), Err(Error::Denied));
    assert_eq!(stack.send_to(first, b"x", address(LOCAL, 4000), 0), Err(Error::Denied));
    assert_eq!(stack.send_to(second, b"x", address(LOCAL, 3000), 0), Err(Error::Denied));
    assert_eq!(stack.send_to(plain, b"frage", address(LOCAL, 3000), 0), Ok(5));
    stack.run(0);
    let (_, from) = stack.receive(first, &mut [0; 9], false).unwrap();
    // Wer ihn gefragt hat, bekommt seine Antwort.
    assert_eq!(stack.send_to(first, b"antwort", from, 0), Ok(7));
    stack.run(0);
    assert_eq!(stack.receive(plain, &mut [0; 9], false).map(|(count, _)| count), Ok(7));
    assert_eq!(stack.send_to(first, b"antwort", from, ANSWER_TIME), Err(Error::Denied));
}
/// Auch wer erst nach dem Verbinden anfängt zu warten, ist nicht zu erreichen.
#[test]
fn late_listeners_are_out_of_reach() {
    let mut stack = rooms(&[]);
    let id = socket(&mut stack, Kind::Stream, 1);
    assert_eq!(stack.connect(id, address(LOCAL, 5000)), Ok(()));
    let late = serve(&mut stack, 0, 5000);
    (0..5).for_each(|now| _ = stack.run(now * 1000));
    assert_eq!((stack.accept(late), stack.state(id).unwrap() & CONNECTED), (Err(Error::WouldBlock), 0));
}
/// Angenommene und erneuerte Anschlüsse bleiben im Raum.
#[test]
fn sockets_stay_in_their_room() {
    let mut stack = rooms(&[]);
    let server = serve(&mut stack, 1, 3000);
    let client = socket(&mut stack, Kind::Stream, 1);
    stack.connect(client, address(LOCAL, 3000)).unwrap();
    stack.run(0);
    let (accepted, _) = stack.accept(server).unwrap();
    // Neue Regeln trennen nicht, was andere bei ihm begonnen haben.
    stack.set_room(1, Vec::new());
    assert_eq!(stack.error(accepted), Ok(None));
    for id in [client, accepted] {
        stack.renew(id, false, 0).unwrap();
        assert_eq!(stack.connect(id, address(FAR, 80)), NO);
    }
}
