// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::filter::{decide, *};

const NEAR: u32 = GATEWAY + 8;
fn rule(id: u32, incoming: bool, blocks: bool) -> Filter {
    Filter { id, name: "Regel".into(), on: true, blocks, incoming, nets: EVERYWHERE, ..Filter::default() }
}
fn syn(stack: &mut Stack, from: u32, port: u16) -> bool {
    deliver(stack, 0, from, OWN, TCP, &tcp(from, OWN, &Segment { from: 1234, to: port, window: 1000, flags: SYN, number: 5, ..Default::default() }));
    stack.run(0);
    !wire(stack, 0).is_empty()
}
fn listening(stack: &mut Stack, port: u16) -> Id {
    let server = open(stack, Kind::Stream, Permission::Unknown);
    stack.bind(server, address(0, port)).unwrap();
    stack.listen(server, 5).unwrap();
    server
}

#[test]
fn text_and_back() {
    for (text, expected) in [("", ""), (" 80 ,443; 8000 - 8100", "80, 443, 8000-8100"), ("9-3", "3-9"), ("65535", "65535")] {
        assert_eq!(write_ports(&read_ports(text).unwrap()), expected);
    }
    for text in ["65536", "a", "-1", "1-", "+5", "1-2-3"] {
        assert_eq!(read_ports(text), None, "{text}");
    }
    for (text, expected) in [("", ""), ("Eigenes Netz", "eigenes Netz"), ("192.168.1.20", "192.168.1.20"), ("203.0.113.9/24", "203.0.113.0/24"), ("0.0.0.0/0", "0.0.0.0/0"), ("10.0.0.9-10.0.0.1", "10.0.0.1-10.0.0.9"),
        ("2001:db8::1/32; eigenes netz,10.0.0.0/31", "eigenes Netz, 2001:db8::/32, 10.0.0.0/31"), ("::/0", "::/0"), ("127.0.0.1", "127.0.0.1")] {
        assert_eq!(write_peers(&read_peers(text).unwrap()), expected);
    }
    for text in ["1.2.3", "1.2.3.4/33", "::1/129", "1.2.3.4-::1", "beispiel.de", "1.2.3.4/x", "/8"] {
        assert_eq!(read_peers(text), None, "{text}");
    }

    let all = [Filter { protocol: Protocol::Tcp, ports: vec![(80, 90)], peers: read_peers("eigenes Netz, 10.0.0.0/8").unwrap(), path: r"C:\Spiele\java.exe".into(), hash: [0xa5; 32], last: 7, until: Until::Time(99), ..rule(3, true, false) },
        Filter { until: Until::Restart, protocol: Protocol::Udp, on: false, nets: PRIVATE, ..rule(4, false, true) }];
    let defaults = [Preset { closed: true, strict: false }, Preset::default(), Preset { closed: true, strict: true }];
    assert_eq!(read_filters(&write_filters(&all, &defaults, false)), Some((all.to_vec(), defaults)));
    assert_eq!(read_filters(&write_filters(&all, &defaults, true)).unwrap().0, all[..1]);
    assert_eq!(read_filters("Unsinn"), None);
    // Eine kaputte Zeile fällt ganz weg, und dieselbe Nummer gibt es nur einmal.
    let line = write_line(&all[0]);
    let text = format!("NyuOS Firewall-Regeln 1\nvorgabe\t00\t00\t00\n{line}\n{line}\n{}\n\n", line.replace("tcp", "xyz"));
    assert_eq!(read_filters(&text).unwrap().0.len(), 1);
    for bad in [line.replace("80-90", "80-"), line.replace('\t', " "), line.replace("a5a5", "ä5a5"), line.replace("java", "ja\u{1}va")] {
        assert_eq!(read_line(&bad), None, "{bad}");
    }
}

#[test]
fn said_in_words() {
    let java = Filter { path: r"C:\Spiele\java.exe".into(), protocol: Protocol::Tcp, ports: vec![(25565, 25565)], peers: Peers { near: true, ranges: vec![] }, nets: PRIVATE | DOMAIN, ..rule(1, true, false) };
    assert_eq!(said(&java), "java.exe darf aus dem eigenen Netz angesprochen werden, TCP-Port 25565, im Netz „Privat“ und „Domäne“.");
    let far = Filter { protocol: Protocol::Tcp, ports: vec![(443, 443)], peers: read_peers("203.0.113.0/24").unwrap(), ..rule(1, false, true) };
    assert_eq!(said(&far), "Kein Programm darf zu 203.0.113.0/24 verbinden, TCP-Port 443, in jedem Netz.");
    assert_eq!(said(&Filter { path: r"C:\spiel.exe".into(), nets: PUBLIC, ..rule(1, false, true) }), "spiel.exe darf nirgendwohin verbinden, im Netz „Öffentlich“.");
    assert_eq!(said(&Filter { path: r"C:\spiel.exe".into(), ..far.clone() }), "spiel.exe darf nicht zu 203.0.113.0/24 verbinden, TCP-Port 443, in jedem Netz.");
    assert_eq!(said(&Filter { peers: Peers::default(), ports: vec![], ..far.clone() }), "Kein Programm darf irgendwohin verbinden, nur TCP, in jedem Netz.");
}

/// Blockieren geht vor Erlauben, ein Nein zum Programm vor einer erlaubenden Regel, und ohne Regel gilt die Voreinstellung.
#[test]
fn order_of_decisions() {
    let [allow, block] = [rule(1, true, false), rule(2, true, true)];
    let flow = Flow { incoming: true, tcp: true, own: 80, peer: address(FAR, 5), near: false };
    let ask = |filters: &[Filter], preset, answer, flow: &Flow| decide(filters.iter(), preset, PRIVATE, answer, flow, |_| true);
    let closed = Preset { closed: true, strict: false };
    assert_eq!(ask(&[allow.clone(), block.clone()], Preset::default(), Permission::Allowed, &flow), Verdict::Block(Why::Filter(2)));
    assert_eq!(ask(&[allow.clone()], Preset::default(), Permission::Unknown, &flow), Verdict::Pass(Why::Filter(1)));
    assert_eq!(ask(&[allow.clone()], Preset::default(), Permission::Denied, &flow), Verdict::Block(Why::No));
    assert_eq!(ask(&[allow.clone()], closed, Permission::Allowed, &flow), Verdict::Block(Why::Default));
    assert_eq!(ask(&[], Preset::default(), Permission::Allowed, &flow), Verdict::Block(Why::Nothing));
    assert_eq!(ask(&[], Preset::default(), Permission::Allowed, &Flow { near: true, ..flow }), Verdict::Pass(Why::Yes));
    let out = Flow { incoming: false, ..flow };
    assert_eq!(ask(&[allow, block], Preset::default(), Permission::Unknown, &out), Verdict::Ask);
    assert_eq!(ask(&[], Preset { closed: false, strict: true }, Permission::Unknown, &out), Verdict::Block(Why::Default));
    assert_eq!(ask(&[], Preset { closed: false, strict: true }, Permission::Allowed, &out), Verdict::Pass(Why::Yes));
}

#[test]
fn what_loosens() {
    let [allow, block] = [rule(1, true, false), rule(1, true, true)];
    let off = |filter: &Filter| Filter { on: false, ..filter.clone() };
    for (new, old, expected) in [(Some(&allow), None, true), (Some(&block), None, false), (Some(&off(&allow)), None, false), (None, Some(&allow), false), (None, Some(&block), true), (Some(&off(&block)), Some(&block), true),
        (Some(&off(&allow)), Some(&allow), false), (Some(&allow), Some(&allow), false), (Some(&Filter { name: "Anders".into(), ..block.clone() }), Some(&block), false),
        (Some(&Filter { ports: vec![(1, 2)], ..block.clone() }), Some(&block), true), (Some(&block), Some(&allow), false)] {
        assert_eq!(Filter::loosens(new, old), expected, "{new:?} {old:?}");
    }
    // Zum Blockieren reicht eins der Programme, erlaubt sein müssen alle, und zwar mit demselben Inhalt.
    let file = |name: &str, byte: u8| (String::from(name), [byte; 32]);
    let [allow, block] = [allow, block].map(|filter| Filter { path: r"C:\a.exe".into(), hash: [1; 32], ..filter });
    assert!(allow.is_for(&[file(r"c:\A.exe", 1)]) && !allow.is_for(&[file(r"C:\a.exe", 2)]) && !allow.is_for(&[file(r"C:\a.exe", 1), file(r"C:\b.exe", 1)]) && !allow.is_for(&[]));
    assert!(block.is_for(&[file(r"C:\a.exe", 2)]) && block.is_for(&[file(r"C:\b.exe", 1), file(r"C:\a.exe", 9)]) && !block.is_for(&[file(r"C:\b.exe", 1)]));
}

/// Eine Regel öffnet genau ihren Port, auch über das eigene Netz hinaus, und nur für ihr Programm.
#[test]
fn opens_a_port() {
    let mut stack = stack();
    listening(&mut stack, 80);
    listening(&mut stack, 81);
    assert!(!syn(&mut stack, FAR, 80));
    let own = Filter { ports: vec![(80, 80)], protocol: Protocol::Tcp, path: r"C:\a.exe".into(), ..rule(7, true, false) };
    stack.guard.set(vec![own.clone()], Defaults::default(), PRIVATE);
    assert!(!syn(&mut stack, FAR, 80), "gilt noch für keinen Prozess");
    stack.guard.enroll(1, r"C:\a.exe", vec![7]);
    assert!(stack.guard.is_settled(1, 80) && !stack.guard.is_settled(1, 81) && !stack.guard.is_settled(2, 80));
    assert!(syn(&mut stack, FAR, 80) && !syn(&mut stack, FAR, 81) && !syn(&mut stack, NEAR, 81));
    assert_eq!(stack.guard.hits().into_keys().collect::<Vec<_>>(), [7]);
    // Der Benutzer hat dem Programm Nein gesagt.
    stack.guard.bar(1, true);
    assert!(!syn(&mut stack, NEAR, 80));
    stack.guard.bar(1, false);
    // Im öffentlichen Netz gilt sie nicht, und „alles zu“ geht vor.
    stack.guard.set(vec![Filter { nets: PRIVATE, ..own.clone() }], Defaults::default(), PUBLIC);
    assert!(!syn(&mut stack, FAR, 80));
    stack.guard.set(vec![own], [Preset { closed: true, strict: false }; 3], PRIVATE);
    stack.admit(1, true);
    assert!(!syn(&mut stack, NEAR, 80) && !syn(&mut stack, NEAR, 81));
}

/// Eine neue Regel trifft auch, was schon läuft, in beiden Richtungen, und lässt alles andere in Ruhe.
#[test]
fn ends_what_is_running() {
    let mut stack = stack();
    let [bad, good] = [443, 80].map(|port| {
        let id = open(&mut stack, Kind::Stream, Permission::Allowed);
        stack.connect(id, address(FAR, port)).unwrap();
        id
    });
    let udp = open(&mut stack, Kind::Datagram, Permission::Allowed);
    assert_eq!(stack.send_to(udp, b"x", address(FAR, 443), 0), Ok(1));
    stack.run(0);
    wire(&mut stack, 0);
    stack.guard.set(vec![Filter { ports: vec![(443, 443)], ..rule(2, false, true) }], Defaults::default(), PRIVATE);
    stack.rejudge(None, true);
    assert_eq!((stack.error(bad), stack.error(good)), (Ok(Some(Error::Denied)), Ok(None)));
    assert_eq!(stack.send_to(udp, b"x", address(FAR, 443), 0), Err(Error::Denied));
    assert_eq!(stack.send_to(udp, b"x", address(FAR, 53), 0), Ok(1));
    // Auch keine Antwort mehr auf das, was vorher hinausging
    let own = stack.local(udp).unwrap().port;
    deliver(&mut stack, 0, FAR, OWN, UDP, &udp_packet(443, own));
    assert_eq!(stack.available(udp), Ok(0));
    deliver(&mut stack, 0, FAR, OWN, UDP, &udp_packet(53, own));
    assert_ne!(stack.available(udp), Ok(0));
}
fn udp_packet(from: u16, to: u16) -> Vec<u8> {
    udp(address(FAR, from), address(OWN, to), b"antwort")
}

/// Wofür es eine Regel gibt, danach fragt niemand mehr. Alles andere wartet weiter auf die Antwort.
#[test]
fn asks_only_without_a_rule() {
    let mut stack = stack();
    let [first, second] = [443, 80].map(|port| {
        let id = open(&mut stack, Kind::Stream, Permission::Unknown);
        assert_eq!(stack.connect_soon(id, address(FAR, port), true), Ok(true));
        id
    });
    let udp = open(&mut stack, Kind::Datagram, Permission::Unknown);
    stack.hold(udp, b"x", Some(address(FAR, 443))).unwrap();
    stack.run(0);
    assert!(wire(&mut stack, 0).is_empty() && stack.is_asking(1));
    stack.guard.set(vec![Filter { ports: vec![(443, 443)], ..rule(2, false, false) }], Defaults::default(), PRIVATE);
    stack.rejudge(None, true);
    stack.run(0);
    assert_eq!(wire(&mut stack, 0).len(), 2);
    assert!(stack.is_asking(1) && stack.error(second) == Ok(None));
    stack.close(second, 0);
    assert!(!stack.is_asking(1) && stack.error(first) == Ok(None));
    // Streng: Es wird nicht gefragt, sondern gleich abgelehnt.
    stack.guard.set(Vec::new(), [Preset { closed: false, strict: true }; 3], PRIVATE);
    stack.rejudge(None, true);
    let third = open(&mut stack, Kind::Stream, Permission::Unknown);
    assert_eq!(stack.connect_soon(third, address(FAR, 443), true), Err(Error::Denied));
    assert_eq!(stack.error(first), Ok(Some(Error::Denied)));
}

/// Festgehalten wird nur, solange jemand hinsieht, dasselbe nur einmal und nie unbegrenzt viel.
#[test]
fn shows_what_was_blocked() {
    let mut stack = stack();
    assert!(!syn(&mut stack, FAR, 3389));
    assert_eq!(stack.guard.blocked(0), []);
    (0..5).for_each(|_| assert!(!syn(&mut stack, FAR, 3389)));
    stack.guard.enroll(1, r"C:\a.exe", Vec::new());
    let id = open(&mut stack, Kind::Stream, Permission::Denied);
    assert_eq!(stack.connect(id, address(FAR, 443)), Err(Error::Denied));
    let all = stack.guard.blocked(0);
    assert_eq!(all.iter().map(|one| (&one.path[..], one.flow.port, one.why, one.count)).collect::<Vec<_>>(), [(r"C:\a.exe", 443, Why::No, 1), ("", 3389, Why::Nothing, 5)]);
    (1..300).for_each(|port| assert!(!syn(&mut stack, FAR, port)));
    assert_eq!(stack.guard.blocked(0).len(), 100);
    assert_eq!(stack.guard.blocked(60_000), []);
}
