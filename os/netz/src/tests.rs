// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{dns, firewall::*, manual::{self, Manual}, sha256::Sha256, tcp::{Connection, State}, wire::*, Address, Config, Error, Family, Id, Kind, Stack,
    CONNECTED, FAILED, MOST_SOCKETS, READABLE, TRIAL, UNOPENED, WRITABLE};
use std::{cell::Cell, vec::Vec};

mod agent;
mod filter;
mod history;
mod identity;
mod six;

const OWN: u32 = 0xc000_0205; // 192.0.2.5
const GATEWAY: u32 = 0xc000_0201;
const FAR: u32 = 0xcb00_7107; // 203.0.113.7
const MAC: Mac = [2, 0, 0, 0, 0, 5];
const OTHER: Mac = [2, 0, 0, 0, 0, 1];
const LOCAL: u32 = 0x7f00_0001;
const NO_ID: Id = Id(0);

thread_local!(static SEED: Cell<u64> = const { Cell::new(1) });
fn random() -> u32 {
    SEED.with(|seed| {
        let next = seed.get().wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        seed.set(next);
        (next >> 32) as u32
    })
}
fn stack() -> Stack {
    let mut stack = Stack::new(MAC, random, false);
    stack.set_config(Some(Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [GATEWAY, 0] }));
    stack
}
fn frames(stack: &mut Stack) -> Vec<Vec<u8>> {
    core::iter::from_fn(|| stack.frame()).collect()
}
/// Beantwortet Fragen nach Adressen und liefert die IP-Pakete.
fn wire(stack: &mut Stack, now: u64) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    loop {
        let all = frames(stack);
        if all.is_empty() {
            return packets;
        }
        for bytes in all {
            let (to, from, kind, content) = read_frame(&bytes).unwrap();
            assert_eq!(from, MAC);
            if kind == ARP {
                let question = read_arp(content).unwrap();
                assert!(question.asks && to == EVERYONE);
                let answer = Arp { asks: false, from: (OTHER, question.to.1), to: question.from };
                stack.receive_frame(now, &frame(MAC, OTHER, ARP, &arp(&answer)));
            } else {
                assert_eq!(to, OTHER);
                packets.push(content.to_vec());
            }
        }
    }
}
fn deliver(stack: &mut Stack, now: u64, from: u32, to: u32, protocol: u8, content: &[u8]) {
    stack.receive_frame(now, &frame(MAC, OTHER, IPV4, &ip(from, to, protocol, 1, content)));
}
fn address(ip: u32, port: u16) -> Address {
    Address { ip: v4(ip), port }
}
fn ip(from: u32, to: u32, protocol: u8, number: u16, content: &[u8]) -> Vec<u8> {
    crate::wire::ip(from, to, protocol, number, content)
}
fn tcp(from: u32, to: u32, segment: &Segment<Vec<u8>>) -> Vec<u8> {
    crate::wire::tcp(v4(from), v4(to), segment)
}
fn open(stack: &mut Stack, kind: Kind, permission: Permission) -> Id {
    stack.open(kind, Family::Four, 1, permission).unwrap()
}

#[test]
fn sha() {
    let hash = |bytes: &[u8]| {
        let mut hash = Sha256::default();
        bytes.chunks(7).for_each(|part| hash.add(part));
        hash.finish().iter().map(|byte| format!("{byte:02x}")).collect::<String>()
    };
    assert_eq!(hash(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hash(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(hash(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    assert_eq!(hash(&[b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
}

#[test]
fn rules() {
    let mut rules = Vec::new();
    assert!(set_rule(&mut rules, r"\Programme\A b.exe", false, Some(([1; 32], EVERYWHERE))));
    assert!(set_rule(&mut rules, r"\x.exe", false, Some(([2; 32], 0))));
    assert!(!set_rule(&mut rules, "\\x\nja", false, Some(([2; 32], EVERYWHERE))));
    assert_eq!(read_rules(&write_rules(&rules)), rules);
    assert_eq!(decide(&rules, r"\programme\a B.EXE", &[1; 32], false, PUBLIC), Permission::Allowed);
    // Ausgetauschtes Programm
    assert_eq!(decide(&rules, r"\Programme\A b.exe", &[3; 32], false, PUBLIC), Permission::Unknown);
    assert_eq!(decide(&rules, r"\x.exe", &[2; 32], false, PRIVATE), Permission::Denied);
    assert!(set_rule(&mut rules, r"\X.exe", false, Some(([2; 32], PRIVATE | DOMAIN))));
    assert_eq!((rules.len(), decide(&rules, r"\x.exe", &[2; 32], false, PRIVATE)), (2, Permission::Allowed));
    // Erlaubt ist es nur zu Hause und in der Firma.
    assert_eq!([DOMAIN, PUBLIC].map(|net| decide(&rules, r"\x.exe", &[2; 32], false, net)), [Permission::Allowed, Permission::Denied]);
    assert_eq!(read_rules(&write_rules(&rules)), rules);
    // Was zuletzt gebraucht wurde, steht am Ende, sonst ändert sich nichts.
    used(&mut rules, r"\PROGRAMME\a b.exe", false);
    used(&mut rules, r"\programme\a b.exe", true);
    used(&mut rules, r"\fehlt.exe", false);
    assert_eq!(rules.iter().map(|rule| (&rule.path[..], rule.hash[0], rule.nets)).collect::<Vec<_>>(), [(r"\X.exe", 2, 3), (r"\Programme\A b.exe", 1, 7)]);
    assert!(set_rule(&mut rules, r"\x.exe", false, None) && !set_rule(&mut rules, r"\x.exe", false, None));
    assert!(read_rules("ja 00 x").is_empty() && read_rules("NyuOS Firewall 1\nja äöü x\nja\n\nnein 12 \\x").is_empty());
    // Aus der Zeit vor den Arten: Herein ging es nur aus dem eigenen Netz. Unbekannte Zahlen zählen nicht.
    let line = |head: &str, answer: &str| read_rules(&format!("NyuOS Firewall {head}\n{answer} {} \\x", "ab".repeat(32))).first().map(|rule| (rule.nets, rule.incoming));
    for (head, answer, expected) in [("1", "ja", Some((7, false))), ("1", "herein-ja", Some((3, true))), ("2", "herein-ja", Some((7, true))), ("2", "herein-ja:4", Some((4, true))),
        ("2", "ja:0", None), ("2", "ja:7", None), ("2", "ja:8", None), ("2", "ja:", None), ("2", "nein", Some((0, false))), ("3", "ja", Some((7, false))), ("4", "ja", None)] {
        assert_eq!(line(head, answer), expected, "{head} {answer}");
    }
    // Wer es war, steht auch dann noch da, wenn die Regel sich ändert, aber nicht bei einer anderen Datei. Teilen kann es die Zeile nicht.
    let about = About::new("Firma\t\nja GmbH", r"C:\Laden\Setup.exe");
    assert_eq!(about.maker, "Firmaja GmbH");
    describe(&mut rules, r"\programme\a B.exe", &[1; 32], &about);
    let known = |rules: &[Rule]| rules.iter().find(|rule| rule.path == r"\Programme\A b.exe").unwrap().about.clone();
    assert_eq!((known(&rules), read_rules(&write_rules(&rules))), (about.clone(), rules.clone()));
    assert!(set_rule(&mut rules, r"\Programme\A b.exe", false, Some(([1; 32], 0))) && known(&rules) == about);
    assert!(set_rule(&mut rules, r"\Programme\A b.exe", true, Some(([1; 32], 0))) && rules.iter().all(|rule| rule.path != r"\Programme\A b.exe" || rule.about == about));
    describe(&mut rules, r"\Programme\A b.exe", &[7; 32], &About::default());
    assert_eq!(known(&rules), about);
    assert!(set_rule(&mut rules, r"\Programme\A b.exe", false, Some(([7; 32], 0))) && rules.last().unwrap().about == About::default());
}

#[test]
fn places() {
    let place = |last: u8, kind: u8| Place { router: [2, 0, 0, 0, 0, last], kind, name: format!("Netz {last}") };
    let mut all = Vec::new();
    (0..=255).for_each(|last| set_place(&mut all, place(last, PUBLIC)));
    set_place(&mut all, place(3, PRIVATE));
    assert!(all.len() == MOST_PLACES && all.last() == Some(&place(3, PRIVATE)) && read_places(&write_places(&all)) == all);
    set_place(&mut all, Place { router: [9; 6], ..place(1, PRIVATE) });
    assert!(all.len() == MOST_PLACES && all[0].router[5] == 1);
    assert!(["", "privat 020000000001 x", "NyuOS Netze 1\nprivat 02 x\nfirma 020000000001 x\nprivat +20000000001 x\nprivat 020000000001"].iter().all(|text| read_places(text).is_empty()));
}

/// Von außen geht nichts, auch nicht bei wartenden Programmen.
#[test]
fn closed_from_outside() {
    let mut stack = stack();
    let server = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.bind(server, address(0, 80)).unwrap();
    stack.listen(server, 5).unwrap();
    let udp_server = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.bind(udp_server, address(0, 53)).unwrap();
    for from in [FAR, GATEWAY, LOCAL, OWN, 0, u32::MAX] {
        for flags in [SYN, ACK, SYN | ACK, RST, FIN | ACK] {
            for to in [OWN, LOCAL, u32::MAX, 0xc000_02ff] {
                let segment = Segment { from: 1234, to: 80, number: 5, flags, window: 1000, ..Default::default() };
                deliver(&mut stack, 0, from, to, TCP, &tcp(from, to, &segment));
                deliver(&mut stack, 0, from, to, UDP, &udp(address(from, 9), address(to, 53), b"hallo"));
            }
        }
        deliver(&mut stack, 0, from, OWN, 1, &[8, 0, 0xf7, 0xff, 0, 0, 0, 0]); // Ping
    }
    stack.run(0);
    assert!(frames(&mut stack).is_empty(), "Antwort nach außen");
    assert_eq!(stack.accept(server), Err(Error::WouldBlock));
    assert_eq!(stack.available(udp_server), Ok(0));
    assert_eq!(stack.refused, 6 * 41);
}

/// Mit Erlaubnis kommt herein, was aus dem eigenen Netz kommt, sonst nichts. Hinaus darf das Programm deshalb noch nicht.
#[test]
fn admitted() {
    let near = GATEWAY + 8;
    let mut stack = stack();
    let server = open(&mut stack, Kind::Stream, Permission::Denied);
    stack.bind(server, address(0, 80)).unwrap();
    stack.listen(server, 5).unwrap();
    let udp_server = open(&mut stack, Kind::Datagram, Permission::Denied);
    stack.bind(udp_server, address(0, 53)).unwrap();
    let send = |stack: &mut Stack, from, to, segment: Segment<Vec<u8>>| {
        deliver(stack, 0, from, OWN, TCP, &tcp(from, OWN, &Segment { from: 1234, to, window: 1000, ..segment }));
        stack.run(0);
        wire(stack, 0)
    };
    let syn = || Segment { flags: SYN, number: 5, ..Default::default() };
    assert!(send(&mut stack, near, 80, syn()).is_empty(), "ohne Erlaubnis");
    stack.admit(2, true); // ein anderes Programm
    assert!(send(&mut stack, near, 80, syn()).is_empty());
    stack.admit(1, true);
    for (from, port, flags) in [(FAR, 80, SYN), (near, 81, SYN), (near, 80, ACK), (near, 80, RST), (near, 80, SYN | FIN), (near, 80, SYN | ACK)] {
        assert!(send(&mut stack, from, port, Segment { flags, number: 5, ..Default::default() }).is_empty(), "{from:x} {port} {flags}");
    }
    deliver(&mut stack, 0, FAR, OWN, UDP, &udp(address(FAR, 9), address(OWN, 53), b"fern"));
    assert_eq!(stack.available(udp_server), Ok(0));

    let packets = send(&mut stack, near, 80, syn());
    let packet = read_ip(&packets[0]).unwrap();
    let answer = read_tcp(&packet).unwrap();
    assert_eq!((answer.flags, answer.ack), (SYN | ACK, 6));
    let ack = answer.number.wrapping_add(1);
    send(&mut stack, near, 80, Segment { flags: ACK, number: 6, ack, data: b"hallo".to_vec(), ..Default::default() });
    let (connection, from) = stack.accept(server).unwrap();
    assert_eq!(from, address(near, 1234));
    let mut bytes = [0; 9];
    assert_eq!(stack.receive(connection, &mut bytes, false).unwrap().0, 5);
    // Eine neue Entscheidung über den Weg hinaus lässt angenommene Verbindungen in Ruhe.
    stack.permit(1, Permission::Denied);
    stack.send(connection, b"zurueck", 0).unwrap();
    stack.run(0);
    assert!(wire(&mut stack, 0).iter().any(|bytes| read_tcp(&read_ip(bytes).unwrap()).unwrap().data == b"zurueck"));

    // UDP: Wer gefragt hat, bekommt Antwort, sonst niemand.
    assert_eq!(stack.send_to(udp_server, b"x", address(near, 9), 0), Err(Error::Denied));
    deliver(&mut stack, 0, near, OWN, UDP, &udp(address(near, 9), address(OWN, 53), b"nah"));
    assert_eq!(stack.receive(udp_server, &mut bytes, false), Ok((3, address(near, 9))));
    assert_eq!(stack.send_to(udp_server, b"x", address(near, 9), 0), Ok(1));
    assert_eq!(stack.send_to(udp_server, b"x", address(near, 10), 0), Err(Error::Denied));
    assert_eq!(stack.send_to(udp_server, b"x", address(near, 9), ANSWER_TIME), Err(Error::Denied));
    wire(&mut stack, 0);

    // Entzogen: Alles endet sofort und still.
    stack.admit(1, false);
    assert_eq!(stack.error(connection), Ok(Some(Error::Denied)));
    assert_eq!(stack.send_to(udp_server, b"x", address(near, 9), 0), Err(Error::Denied));
    assert!(send(&mut stack, near, 80, syn()).is_empty());
    for now in 0..100 {
        stack.run(now * 1000);
    }
    assert!(frames(&mut stack).is_empty());
}

/// Regeln für beide Richtungen stehen nebeneinander, alte Dateien gelten weiter.
#[test]
fn rules_both_ways() {
    let mut rules = Vec::new();
    assert!(set_rule(&mut rules, r"C:\a.exe", false, Some(([1; 32], 0))));
    assert!(set_rule(&mut rules, r"C:\a.exe", true, Some(([1; 32], PRIVATE))));
    assert_eq!(read_rules(&write_rules(&rules)), rules);
    assert_eq!(decide(&rules, r"c:\A.exe", &[1; 32], false, PRIVATE), Permission::Denied);
    assert_eq!(decide(&rules, r"c:\A.exe", &[1; 32], true, PRIVATE), Permission::Allowed);
    // In einem anderen Netz gilt das Ja nicht, und gefragt wird dort auch nicht noch einmal.
    assert_eq!((decide(&rules, r"C:\a.exe", &[1; 32], true, PUBLIC), nets_of(&rules, r"C:\A.exe", &[1; 32], true)), (Permission::Denied, Some(PRIVATE)));
    assert!(set_rule(&mut rules, r"C:\a.exe", true, None));
    assert_eq!(decide(&rules, r"C:\a.exe", &[1; 32], true, PRIVATE), Permission::Unknown);
    assert_eq!(rules.len(), 1);
}

/// Ohne Erlaubnis verlässt kein Paket den Rechner, auch keine Frage nach einer Adresse.
#[test]
fn asks_before_leaving() {
    for (permission, error) in [(Permission::Unknown, Error::Asking), (Permission::Denied, Error::Denied)] {
        let mut stack = stack();
        let tcp = open(&mut stack, Kind::Stream, permission);
        let udp = open(&mut stack, Kind::Datagram, permission);
        assert_eq!(stack.connect(tcp, address(FAR, 80)), Err(error));
        // Bei UDP legt das nur das Ziel fest, geschickt wird dabei nichts.
        assert_eq!(stack.connect(udp, address(FAR, 80)), Ok(()));
        assert_eq!(stack.send(udp, b"x", 0), Err(error));
        assert_eq!(stack.send_to(udp, b"x", address(FAR, 80), 0), Err(error));
        stack.run(0);
        assert!(frames(&mut stack).is_empty());
        stack.permit(2, Permission::Allowed); // ein anderes Programm
        assert_eq!(stack.connect(tcp, address(FAR, 80)), Err(error));
        stack.permit(1, Permission::Allowed);
        assert_eq!(stack.connect(tcp, address(FAR, 80)), Ok(()));
        stack.run(0);
        assert_eq!(wire(&mut stack, 0).len(), 1);
        // Und wieder verboten: Die Verbindung endet, und es kommt nichts mehr hinaus.
        stack.permit(1, Permission::Denied);
        assert_eq!(stack.error(tcp), Ok(Some(Error::Denied)));
        assert_eq!(stack.send_to(udp, b"x", address(FAR, 80), 0), Err(Error::Denied));
        for now in 0..100 {
            stack.run(now * 1000);
        }
        assert!(frames(&mut stack).is_empty());
    }
}

/// Wer nicht warten will, bekommt seine Verbindung und seine Pakete zurückgehalten, bis der Benutzer antwortet.
#[test]
fn holds_until_answered() {
    for answer in [Permission::Allowed, Permission::Denied, Permission::Unknown] {
        let mut stack = stack();
        let tcp = open(&mut stack, Kind::Stream, Permission::Unknown);
        let udp = open(&mut stack, Kind::Datagram, Permission::Unknown);
        assert_eq!(stack.connect_soon(tcp, address(FAR, 80), true), Ok(true));
        assert_eq!(stack.hold(udp, b"x", None), Err(Error::NotConnected));
        for _ in 0..100 {
            assert_eq!(stack.hold(udp, b"x", Some(address(FAR, 80))), Ok(1));
        }
        assert_ne!(stack.local(udp).unwrap().port, 0);
        for now in 0..200 {
            stack.run(now * 1000);
        }
        assert!(frames(&mut stack).is_empty(), "etwas ging ohne Erlaubnis hinaus");
        assert_eq!(stack.state(tcp), Ok(0));
        stack.permit(1, answer);
        stack.run(200_000);
        let sent = wire(&mut stack, 200_000).len();
        if answer == Permission::Allowed {
            assert_eq!((sent, stack.error(tcp)), (17, Ok(None)));
            stack.run(200_000);
            assert!(frames(&mut stack).is_empty());
        } else {
            assert_eq!((sent, stack.error(tcp)), (0, Ok(Some(Error::Denied))));
            stack.permit(1, Permission::Allowed);
            stack.run(200_000);
            assert!(frames(&mut stack).is_empty(), "Abgelehntes ging später doch hinaus");
        }
    }
    // Steht das Nein schon fest, beginnt gar nichts, und im eigenen Rechner braucht es keine Frage.
    let mut stack = stack();
    let [denied, inside] = [Permission::Denied, Permission::Unknown].map(|permission| open(&mut stack, Kind::Stream, permission));
    assert_eq!(stack.connect_soon(denied, address(FAR, 80), true), Err(Error::Denied));
    assert_eq!(stack.connect_soon(inside, address(0x7f00_0001, 80), true), Ok(false));
}

#[test]
fn udp_answers_only() {
    let mut stack = stack();
    let own = open(&mut stack, Kind::Datagram, Permission::Allowed);
    assert_eq!(stack.send_to(own, b"frage", address(FAR, 53), 0), Ok(5));
    let packets = wire(&mut stack, 0);
    let packet = read_ip(&packets[0]).unwrap();
    let (port, 53, b"frage") = read_udp(&packet).unwrap() else { panic!() };
    let answer = |stack: &mut Stack, now, from, data: &[u8]| {
        deliver(stack, now, from, OWN, UDP, &udp(address(from, 53), address(OWN, port), data));
        stack.receive(own, &mut [0; 100], false)
    };
    assert_eq!(answer(&mut stack, 1, GATEWAY, b"falsch"), Err(Error::WouldBlock));
    assert_eq!(answer(&mut stack, 1, FAR, b"richtig"), Ok((7, address(FAR, 53))));
    assert_eq!(answer(&mut stack, ANSWER_TIME + 1, FAR, b"zu spaet"), Err(Error::WouldBlock));
    assert_eq!(stack.send_to(own, &[0; 1473], address(FAR, 53), 0), Err(Error::TooLong));
    assert_eq!(stack.send_to(own, b"alle", address(u32::MAX, 53), 0), Err(Error::Unreachable));
    assert_eq!(stack.send_to(own, b"alle", address(0xc000_02ff, 53), 0), Err(Error::Unreachable));
}

/// Zwei Programme auf demselben Rechner, ohne Erlaubnis und ohne Netz
#[test]
fn inside() {
    let mut stack = Stack::new(MAC, random, false);
    let server = open(&mut stack, Kind::Stream, Permission::Denied);
    let client = open(&mut stack, Kind::Stream, Permission::Unknown);
    stack.bind(server, address(LOCAL, 0)).unwrap();
    let port = stack.local(server).unwrap().port;
    assert_eq!(stack.connect(client, address(FAR, 80)), Err(Error::Unreachable));
    let refused = open(&mut stack, Kind::Stream, Permission::Unknown);
    stack.connect(refused, address(LOCAL, port)).unwrap();
    stack.run(0);
    assert_eq!(stack.error(refused), Ok(Some(Error::Refused)));
    stack.close(refused, 0);
    stack.listen(server, 1).unwrap();
    assert_eq!(stack.bind(refused, address(LOCAL, port)), Err(Error::Invalid));
    let second = open(&mut stack, Kind::Stream, Permission::Unknown);
    assert_eq!(stack.bind(second, address(0, port)), Err(Error::InUse));
    stack.close(second, 0);
    stack.connect(client, address(LOCAL, port)).unwrap();
    stack.run(0);
    let (peer, from) = stack.accept(server).unwrap();
    assert_eq!(from, stack.local(client).unwrap());
    // Viel mehr, als in die Puffer passt, in beide Richtungen
    let (mut sent, mut got) = ([0usize; 2], [0usize; 2]);
    let total = 3_000_000;
    let pairs = [(client, peer), (peer, client)];
    let mut now = 0;
    while got != [total; 2] {
        now += 1;
        for (i, &(from, to)) in pairs.iter().enumerate() {
            let bytes: Vec<u8> = (sent[i]..total.min(sent[i] + 1 + random() as usize % 100_000)).map(|at| (at % 251) as u8).collect();
            match stack.send(from, &bytes, now) {
                Ok(count) => sent[i] += count,
                Err(Error::WouldBlock) => {}
                Err(error) => panic!("{error:?}"),
            }
            stack.run(now);
            let mut buffer = vec![0; 1 + random() as usize % 100_000];
            match stack.receive(to, &mut buffer, false) {
                Ok((count, _)) => {
                    assert!(count > 0 && buffer[..count].iter().enumerate().all(|(at, &byte)| byte == ((got[i] + at) % 251) as u8));
                    got[i] += count;
                }
                Err(Error::WouldBlock) => {}
                Err(error) => panic!("{error:?}"),
            }
        }
        stack.run(now);
        assert!(now < 100_000, "hängt bei {got:?}");
    }
    stack.shut(client, false, true).unwrap();
    stack.run(now);
    assert_eq!(stack.receive(peer, &mut [0; 9], false).unwrap().0, 0);
    assert_eq!(stack.send(client, b"x", now), Err(Error::Shut));
    assert_eq!(stack.send(peer, b"noch da", now), Ok(7));
    stack.run(now);
    assert_eq!(stack.receive(client, &mut [0; 9], false).unwrap().0, 7);
    for id in [peer, client, server] {
        stack.close(id, now);
    }
    stack.run(now);
    stack.run(now + 1);
    assert_eq!(stack.sockets_alive(), 0);
    assert!(frames(&mut stack).is_empty());
}

/// Eine Gegenseite im Internet, die alles zurückschickt, hinter einer schlechten Leitung
struct Echo {
    connection: Option<Connection>,
}
impl Echo {
    fn receive(&mut self, now: u64, bytes: &[u8]) {
        let Some(packet) = read_ip(bytes) else { return };
        assert_eq!((packet.from, packet.to), (v4(OWN), v4(FAR)));
        let Some(segment) = read_tcp(&packet) else { return };
        match &mut self.connection {
            Some(connection) => connection.segment(now, &segment, 50_000),
            None if segment.flags == SYN => {
                let (own, other) = (address(FAR, segment.to), address(OWN, segment.from));
                self.connection = Some(Connection::accept(own, other, false, random(), &segment, 50_000));
            }
            None => {}
        }
    }
    fn run(&mut self, now: u64) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let Some(connection) = &mut self.connection else { return out };
        connection.timers(now);
        let mut buffer = [0; 5000];
        while connection.space(50_000) >= 5000 {
            match connection.receive(&mut buffer, false, 50_000) {
                Ok(0) => {
                    connection.finish();
                    break;
                }
                Ok(count) => assert_eq!(connection.send(&buffer[..count], 50_000), Ok(count)),
                Err(_) => break,
            }
        }
        connection.output(now, 50_000, |segment| out.push(ip(FAR, OWN, TCP, 0, &tcp(FAR, OWN, &segment))));
        out
    }
}
fn over_bad_line(seed: u64, loss: u32, total: usize) -> u64 {
    SEED.with(|cell| cell.set(seed));
    let mut stack = stack();
    let client = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.connect(client, address(FAR, 80)).unwrap();
    let mut echo = Echo { connection: None };
    // Ankunftszeit, zum Rechner?, Paket
    let mut line: Vec<(u64, bool, Vec<u8>)> = Vec::new();
    let (mut sent, mut got, mut now, mut over) = (0, 0, 0, None);
    while over.is_none_or(|over| now < over + 80_000) {
        now += if over.is_some() { 100 } else { 1 + u64::from(random() % 5) };
        assert!(now < 40_000_000, "Saat {seed}: hängt bei {sent}/{got}");
        let mut arrived = Vec::new();
        line.retain_mut(|(at, inward, packet)| *at > now || { arrived.push((*inward, core::mem::take(packet))); false });
        for (inward, packet) in arrived {
            if inward {
                stack.receive_frame(now, &frame(MAC, OTHER, IPV4, &packet));
            } else {
                echo.receive(now, &packet);
            }
        }
        if over.is_none() {
            assert_eq!(stack.error(client), Ok(None), "Saat {seed}");
            if stack.state(client).unwrap() & CONNECTED != 0 {
                let bytes: Vec<u8> = (sent..total.min(sent + 1 + random() as usize % 20_000)).map(|at| (at % 251) as u8).collect();
                if let (false, Ok(count)) = (bytes.is_empty(), stack.send(client, &bytes, now)) {
                    sent += count;
                    if sent == total {
                        stack.shut(client, false, true).unwrap();
                    }
                }
                let mut buffer = vec![0; 1 + random() as usize % 20_000];
                match stack.receive(client, &mut buffer, false) {
                    Ok((0, _)) => {
                        assert_eq!(got, total);
                        stack.close(client, now);
                        over = Some(now);
                    }
                    Ok((count, _)) => {
                        assert!(buffer[..count].iter().enumerate().all(|(at, &byte)| byte == ((got + at) % 251) as u8));
                        got += count;
                    }
                    Err(error) => assert_eq!(error, Error::WouldBlock),
                }
            }
        }
        stack.run(now);
        let outward = wire(&mut stack, now).into_iter().map(|packet| (false, packet));
        let packets: Vec<_> = outward.chain(echo.run(now).into_iter().map(|packet| (true, packet))).collect();
        for (inward, mut packet) in packets {
            for _ in 0..if random() % 100 < loss / 2 { 2 } else { 1 } {
                if random() % 100 < loss {
                    continue;
                }
                if random() % 100 < loss / 2 {
                    let at = random() as usize % packet.len();
                    packet[at] ^= 1 << (random() % 8);
                }
                line.push((now + 10 + u64::from(random() % if loss > 0 { 20 } else { 1 }), inward, packet.clone()));
            }
        }
    }
    let end = echo.connection.unwrap();
    assert!(end.peer_finished && end.state != State::Dead);
    assert_eq!(stack.sockets_alive(), 0, "Saat {seed}");
    over.unwrap()
}
/// Schickt 150 000 Bytes an eine einfache Gegenstelle und zurück. Sie hebt nichts auf, was außer der Reihe ankommt, und fängt
/// alle 250 ms von vorn an. Liefert die Dauer und die längste Zeit, in der keine Seite weiterkam.
fn simple_peer(seed: u64, loss: u32, delay: impl Fn(u64) -> u64) -> (u64, u64, usize) {
    const TOTAL: usize = 150_000;
    SEED.with(|cell| cell.set(seed));
    let (own, far) = (address(OWN, 5000), address(FAR, 7));
    let mut connection = Connection::connect(own, far, false, random());
    let mut line: Vec<(u64, bool, Vec<u8>)> = Vec::new();
    let (mut expected, mut first, mut sent, mut out, mut ended, mut again) = (None, 0u32, 0usize, Vec::new(), false, 0);
    let (mut given, mut got, mut progress, mut longest, mut all) = (0, 0, (0, 0), (0, 0), 0);
    for now in 0..3_000_000u64 {
        let mut arrived = Vec::new();
        line.retain_mut(|(at, inward, packet)| *at > now || { arrived.push((*inward, core::mem::take(packet))); false });
        let mut answers: Vec<Segment<Vec<u8>>> = Vec::new();
        let reply = |number: u32, ack: u32, flags: u8, data: &[u8]| Segment { from: 7, to: 5000, number, ack, flags, window: 60_000, data: data.to_vec(), ..Default::default() };
        let mut push = false;
        for (inward, packet) in arrived {
            let packet = read_ip(&packet).unwrap();
            let segment = read_tcp(&packet).unwrap();
            if inward {
                connection.segment(now, &segment, 65536);
                continue;
            }
            if segment.has(SYN) {
                first = 1000;
                expected = Some(segment.number.wrapping_add(1));
                answers.push(Segment { most: Some(1400), ..reply(999, expected.unwrap(), SYN | ACK, b"") });
                continue;
            }
            let next = expected.as_mut().unwrap();
            let done = segment.ack.wrapping_sub(first) as usize;
            if done > 0 && done <= out.len() {
                out.drain(..done);
                (first, sent, again) = (segment.ack, sent.saturating_sub(done), now);
            }
            if segment.number == *next && out.len() < 200_000 {
                out.extend(segment.data);
                *next = next.wrapping_add(segment.data.len() as u32);
                if segment.has(FIN) {
                    (*next, ended) = (next.wrapping_add(1), true);
                }
            }
            push = true;
            if !segment.data.is_empty() || segment.has(FIN) {
                answers.push(reply(first.wrapping_add(sent as u32), *next, ACK, b""));
            }
        }
        if (sent > 0 || ended) && now > again + 250 {
            (sent, push) = (0, true);
        }
        if push {
            while sent < out.len().min(20_000) {
                if sent == 0 {
                    again = now;
                }
                let count = (out.len() - sent).min(1400);
                answers.push(reply(first.wrapping_add(sent as u32), expected.unwrap(), ACK | PSH, &out[sent..sent + count]));
                sent += count;
            }
            if ended && sent == out.len() {
                again = if sent > 0 { again } else { now };
                answers.push(reply(first.wrapping_add(sent as u32), expected.unwrap(), ACK | FIN, b""));
            }
        }
        connection.timers(now);
        assert_eq!(connection.error, None, "Saat {seed} bei {now} ms: {given}/{got}");
        if connection.state == State::Open {
            let bytes: Vec<u8> = (given..TOTAL.min(given + 9000)).map(|at| (at % 251) as u8).collect();
            given += if bytes.is_empty() { 0 } else { connection.send(&bytes, 65536).unwrap_or(0) };
            if given == TOTAL {
                connection.finish();
            }
            let mut buffer = [0; 5000];
            while let Ok(count) = connection.receive(&mut buffer, false, 65536) {
                assert!(buffer[..count].iter().enumerate().all(|(at, &byte)| byte == ((got + at) % 251) as u8));
                got += count;
                if count == 0 {
                    assert_eq!(got, TOTAL);
                    return (now, longest.0, all);
                }
            }
        }
        let state = (expected.unwrap_or(0), got);
        if state != progress {
            (progress, longest) = (state, (longest.0.max(now - longest.1), now));
        }
        connection.output(now, 65536, |segment| {
            all += segment.data.len();
            if random() % 100 >= loss {
                line.push((now + delay(now), false, ip(OWN, FAR, TCP, 0, &tcp(OWN, FAR, &segment))));
            }
        });
        for segment in answers {
            if segment.has(SYN) || random() % 100 >= loss {
                line.push((now + delay(now), true, ip(FAR, OWN, TCP, 0, &tcp(FAR, OWN, &segment))));
            }
        }
    }
    panic!("Saat {seed} hängt");
}
/// Die Wartezeit darf nicht mit jedem Verlust weiter wachsen, bis die Verbindung minutenlang steht. Bei den Saaten am Ende ging
/// schon das erste Paket verloren.
#[test]
fn waits_not_forever() {
    for seed in (1..300).chain([836, 1396, 2159]) {
        let (time, still, _) = simple_peer(seed, 5, |_| 1);
        assert!(time < 30_000 && still < 15_000, "Saat {seed}: {time} ms, stand {still} ms");
    }
}
/// Wird nur die Leitung langsamer, bleibt die Wartezeit lang. Sonst ginge alles mehrmals hinaus.
#[test]
fn slower_line() {
    for late in [500, 2000] {
        let (_, _, sent) = simple_peer(1, 0, |now| if now < 35 { 10 } else { late });
        assert!(sent < 200_000, "{sent} Bytes gesendet");
    }
}
#[test]
fn good_line() {
    let time = over_bad_line(1, 0, 2_000_000);
    assert!(time < 30_000, "{time} ms sind viel zu langsam");
}
#[test]
fn bad_line() {
    for seed in 1..60 {
        over_bad_line(seed, (seed % 4 * 5) as u32, 60_000);
    }
}

/// Wer die Nummern nicht kennt, kann eine Verbindung weder beenden noch etwas unterschieben.
#[test]
fn blind_attacks() {
    let mut stack = stack();
    let client = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.connect(client, address(FAR, 80)).unwrap();
    stack.run(0);
    let packets = wire(&mut stack, 0);
    let port = stack.local(client).unwrap().port;
    let send = |stack: &mut Stack, segment: Segment<Vec<u8>>| {
        deliver(stack, 1, FAR, OWN, TCP, &tcp(FAR, OWN, &Segment { from: 80, to: port, window: 5000, ..segment }));
        stack.run(1);
    };
    // Absage ohne oder mit falscher Bestätigung
    send(&mut stack, Segment { flags: RST, ..Default::default() });
    send(&mut stack, Segment { flags: RST | ACK, ack: 77, ..Default::default() });
    assert_eq!(stack.error(client), Ok(None));
    let packet = read_ip(&packets[0]).unwrap();
    let syn = read_tcp(&packet).unwrap();
    send(&mut stack, Segment { flags: SYN | ACK, number: 1000, ack: syn.number.wrapping_add(1), ..Default::default() });
    assert!(stack.state(client).unwrap() & CONNECTED != 0);
    frames(&mut stack);
    send(&mut stack, Segment { flags: RST, number: 1500, ..Default::default() });
    assert_eq!(frames(&mut stack).len(), 1, "Nachfrage nach RFC 5961");
    send(&mut stack, Segment { flags: SYN, number: 1001, ..Default::default() });
    send(&mut stack, Segment { flags: ACK, number: 1001, ack: syn.number.wrapping_add(9000), data: b"boese".to_vec(), ..Default::default() });
    send(&mut stack, Segment { flags: ACK, number: 1001, ack: syn.number.wrapping_sub(1 << 30), data: b"boese".to_vec(), ..Default::default() });
    assert_eq!((stack.error(client), stack.available(client)), (Ok(None), Ok(0)));
    send(&mut stack, Segment { flags: RST, number: 1001, ..Default::default() });
    assert_eq!(stack.error(client), Ok(Some(Error::Reset)));
    assert!(stack.state(client).unwrap() & (FAILED | READABLE) == FAILED | READABLE);
}
#[test]
fn nobody_there() {
    let mut stack = stack();
    let far = open(&mut stack, Kind::Stream, Permission::Allowed);
    let near = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.connect(near, address(0xc000_0263, 80)).unwrap();
    let (mut now, mut next) = (0, 0);
    while stack.error(near) == Ok(None) {
        now = next;
        next = stack.run(now);
        frames(&mut stack);
    }
    assert_eq!((stack.error(near), now), (Ok(Some(Error::Unreachable)), 3000));
    stack.connect(far, address(FAR, 80)).unwrap();
    let mut packets = 0;
    while stack.error(far) == Ok(None) {
        now = stack.run(now);
        packets += wire(&mut stack, now).len();
    }
    assert_eq!((stack.error(far), packets), (Ok(Some(Error::TimedOut)), 6));
}

#[test]
fn address_by_dhcp() {
    let mut stack = Stack::new(MAC, random, true);
    stack.six = None;
    let answer_from = |stack: &mut Stack, now, kind: u8, ask: &[u8], mask: u32, from: u32| {
        let mut out = vec![0; 240];
        out[..4].copy_from_slice(&[2, 1, 6, 0]);
        out[4..8].copy_from_slice(&ask[4..8]);
        out[16..20].copy_from_slice(&OWN.to_be_bytes());
        out[28..34].copy_from_slice(&MAC);
        out[236..].copy_from_slice(&0x6382_5363u32.to_be_bytes());
        out.extend([53, 1, kind]);
        for (option, value) in [(1, mask), (3, GATEWAY), (6, FAR), (51, 100), (54, GATEWAY)] {
            out.extend([option, 4]);
            out.extend(value.to_be_bytes());
        }
        out.extend([15, 9]);
        out.extend(b"heim.test");
        out.push(255);
        let udp = udp(address(from, 67), address(u32::MAX, 68), &out);
        stack.receive_frame(now, &frame(EVERYONE, OTHER, IPV4, &ip(from, u32::MAX, UDP, 1, &udp)));
    };
    let answer = |stack: &mut Stack, now, kind, ask: &[u8], mask| answer_from(stack, now, kind, ask, mask, GATEWAY);
    let asked = |stack: &mut Stack, now| {
        stack.run(now);
        let all = frames(stack);
        assert_eq!(all.len(), 1);
        let packet = read_ip(&all[0][14..]).unwrap();
        let (68, 67, data) = read_udp(&packet).unwrap() else { panic!() };
        data.to_vec()
    };
    let first = asked(&mut stack, 0);
    assert_eq!(first[242], 1);
    answer(&mut stack, 5, 5, &first, 0xffff_ff00); // Zusage ohne Frage
    assert_eq!(stack.config, None);
    answer(&mut stack, 5, 2, &first, 0xffff_ff00);
    let second = asked(&mut stack, 5);
    assert_eq!(second[242], 3);
    answer(&mut stack, 9, 5, &second, 0xff00_ff00);
    assert_eq!(stack.config, None, "Netzmaske mit Lücke");
    answer(&mut stack, 9, 5, &second, 0xffff_ff00);
    assert_eq!(stack.config, Some(Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [FAR, 0] }));
    assert_eq!(stack.run(10), 50_009);
    // Am Router ist das Netz wiederzuerkennen. Dafür fragt der Rechner einmal nach ihm.
    assert_eq!(stack.place(10), None);
    assert_eq!(stack.place(10), None);
    assert!(wire(&mut stack, 10).is_empty());
    assert_eq!(stack.place(11), Some((OTHER, "heim.test")));
    // Ungefragt stellt niemand mehr etwas um oder nimmt die Adresse weg, auch mit der bekannten Nummer nicht.
    let config = stack.config;
    answer(&mut stack, 11, 6, &second, 0xffff_ff00);
    answer(&mut stack, 11, 5, &second, 0xffff_0000);
    assert_eq!(stack.config, config);
    // Verlängert wird beim Server selbst, mit neuer Nummer.
    stack.run(50_009);
    let packets = wire(&mut stack, 50_009);
    let packet = read_ip(&packets[0]).unwrap();
    let (68, 67, renew) = read_udp(&packet).unwrap() else { panic!() };
    assert!((packet.from, packet.to) == (v4(OWN), v4(GATEWAY)) && renew[4..8] != second[4..8] && renew[12..16] == OWN.to_be_bytes());
    answer(&mut stack, 50_010, 6, &second, 0xffff_ff00);
    answer_from(&mut stack, 50_010, 6, renew, 0xffff_ff00, 0xc000_0209);
    assert_eq!(stack.config, config);
    // Ohne Antwort läuft die Adresse ab, und es beginnt von vorn.
    stack.run(100_009);
    assert_eq!((stack.config, stack.place(100_009)), (None, None));
    assert_eq!(read_udp(&read_ip(&frames(&mut stack).pop().unwrap()[14..]).unwrap()).unwrap().2[242], 1);
}

/// Getrennt geht nichts hinaus und nichts herein, danach beginnt es von vorn.
#[test]
fn line_off_and_on() {
    let mut stack = Stack::new(MAC, random, true);
    stack.run(0);
    assert!(stack.has_line() && !frames(&mut stack).is_empty());
    stack.set_config(Some(Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [GATEWAY, 0] }));
    let id = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.connect(id, address(FAR, 80)).unwrap();
    stack.run(1);
    assert!(!wire(&mut stack, 1).is_empty());
    stack.set_line(false, 2);
    assert_eq!((stack.has_line(), stack.config, stack.place(2)), (false, None, None));
    assert_eq!(stack.error(id), Ok(Some(Error::Unreachable)));
    let packet = tcp(FAR, OWN, &Segment { from: 80, to: 1, number: 5, flags: SYN | ACK, window: 1000, ..Default::default() });
    for now in 0..100 {
        deliver(&mut stack, now * 1000, FAR, OWN, TCP, &packet);
        stack.run(now * 1000);
    }
    assert!(frames(&mut stack).is_empty(), "Getrennt, und trotzdem kommt etwas heraus");
    // Noch einmal dasselbe ändert nichts.
    stack.set_line(false, 100_000);
    stack.set_line(true, 100_000);
    stack.run(100_000);
    let first = frames(&mut stack);
    assert!(stack.has_line() && first.iter().any(|bytes| read_ip(&bytes[14..]).is_some_and(|packet| matches!(read_udp(&packet), Some((68, 67, _))))), "Keine Frage nach einer Adresse");
    stack.set_line(true, 100_001);
    stack.run(100_001);
    assert!(frames(&mut stack).is_empty());
}

/// Steckt das Kabel woanders, antwortet unter derselben Adresse ein anderer Router. Der Name kommt von einem Fremden.
#[test]
fn own_addresses_file() {
    use manual::{find, read, read_config, read_ip, set, write, write_config, Entry};
    let config = |last: u32| Config { ip: 0xc0a8_0100 + last, mask: 0xffff_ff00, gateway: 0xc0a8_0101, names: [0x0909_0909, 0] };
    let (home, work) = (Some([2, 0, 0, 0, 0, 1]), Some([2, 0, 0, 0, 0, 2]));
    assert_eq!(write_config(&config(5)), "192.168.1.5 255.255.255.0 192.168.1.1 9.9.9.9 0.0.0.0");
    assert!(["", "1.2.3", "1.2.3.4.5", "1.2.3.256", "01.2.3.4", "1..2.3", "+1.2.3.4", "1.2.3.4 "].iter().all(|text| read_ip(text).is_none()));
    assert!(["192.168.1.5 255.255.255.0 192.168.1.1 9.9.9.9", "192.168.1.5 255.255.255.0 192.168.2.1 9.9.9.9 0.0.0.0", "192.168.1.5 255.255.255.0 192.168.1.1 9.9.9.9 0.0.0.0 1.1.1.1"]
        .iter().all(|text| read_config(text).is_none()));
    let mut all = Vec::new();
    set(&mut all, home, Some(Manual { config: config(5), here: true }));
    set(&mut all, work, Some(Manual { config: config(6), here: true }));
    assert!(read(&write(&all)) == all && all.len() == 2);
    assert!(find(&all, None).is_none() && find(&all, home) == Some(Manual { config: config(5), here: true }));
    // Für alle, auch hier. Das andere Netz behält seinen eigenen.
    set(&mut all, home, Some(Manual { config: config(7), here: false }));
    assert_eq!(read(&write(&all)), [Entry { router: work, config: config(6) }, Entry { router: None, config: config(7) }]);
    assert!(find(&all, home) == find(&all, None) && find(&all, None).is_some_and(|found| !found.here) && find(&all, work).is_some_and(|found| found.here));
    set(&mut all, home, None);
    assert_eq!(all, [Entry { router: work, config: config(6) }]);
    for last in 0..200u8 {
        set(&mut all, Some([4, 0, 0, 0, 0, last]), Some(Manual { config: config(5), here: true }));
    }
    assert!(all.len() == 64 && read(&write(&all)) == all);
    assert!(read("NyuOS Adressen 1\nalle x\n+20000000001 192.168.1.5 255.255.255.0 192.168.1.1 9.9.9.9 0.0.0.0\n\nalle").is_empty() && read("alle").is_empty());
}

/// Selbst Eingetragenes gilt erst dauerhaft, wenn der Router darunter antwortet.
#[test]
fn own_address() {
    let mut stack = Stack::new(MAC, random, true);
    let old = Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [GATEWAY, 0] };
    let new = Config { ip: OWN + 35, ..old };
    let all = |config| Some(Manual { config, here: false });
    for wrong in [Config { mask: 0xff00_ff00, ..old }, Config { mask: u32::MAX, ..old }, Config { ip: 0xc000_02ff, ..old }, Config { ip: 0xc000_0200, ..old }, Config { ip: LOCAL, ..old },
        Config { gateway: FAR, ..old }, Config { gateway: OWN, ..old }, Config { gateway: 0xc000_02ff, ..old }, Config { names: [u32::MAX, 0], ..old }] {
        assert_eq!(stack.set_manual(all(wrong), true, 0), Err(Error::Invalid), "{wrong:x?}");
    }
    assert!(stack.manual().is_none() && stack.config.is_none());
    // Der Router antwortet.
    stack.set_manual(all(old), true, 0).unwrap();
    assert!(stack.trial(5000) == Some(TRIAL - 5000) && stack.run(0) <= 1000);
    let asks = frames(&mut stack).iter().any(|bytes| read_frame(bytes).filter(|frame| frame.2 == ARP).and_then(|frame| read_arp(frame.3)).is_some_and(|arp| arp.asks && arp.to.1 == GATEWAY));
    let answer = Arp { asks: false, from: (OTHER, GATEWAY), to: (MAC, OWN) };
    stack.receive_frame(10, &frame(MAC, OTHER, ARP, &arp(&answer)));
    stack.run(20);
    assert!(asks && stack.trial(20).is_none() && stack.config == Some(old) && stack.has_line());
    // Es fragt keinen Server mehr nach einer Adresse.
    stack.run(100_000);
    assert!(stack.manual() == all(old) && frames(&mut stack).iter().all(|bytes| read_frame(bytes).unwrap().2 != IPV4));
    // Niemand antwortet, auch der alte Router zählt nicht als Antwort. Bis zum Schluss wird gefragt.
    stack.set_manual(all(new), true, 200_000).unwrap();
    assert_eq!(stack.config, Some(new));
    let mut asked = 0;
    for now in (200_000..200_000 + TRIAL).step_by(500) {
        stack.run(now);
        asked += frames(&mut stack).iter().filter(|bytes| read_frame(bytes).unwrap().2 == ARP).count();
    }
    assert!(asked >= 10 && stack.config == Some(new), "{asked}");
    // Ein zweiter Versuch mittendrin macht den ersten nicht zum alten Stand.
    stack.set_manual(all(Config { ip: OWN + 36, ..old }), true, 214_900).unwrap();
    stack.run(214_900 + TRIAL);
    assert!(stack.config == Some(old) && stack.manual() == all(old) && stack.trial(230_000).is_none());
    // Ohne Router gibt es nichts zu prüfen, und ohne Leitung gilt gerade nichts.
    let alone = Config { gateway: 0, ..new };
    stack.set_manual(all(alone), true, 300_000).unwrap();
    assert!(stack.trial(300_000).is_none());
    stack.set_line(false, 300_000);
    assert!(stack.config.is_none() && stack.manual() == all(alone) && !stack.has_line());
    stack.set_line(true, 301_000);
    assert_eq!(stack.config, Some(alone));
    // Zieht jemand während der Probe das Kabel, gilt wieder das Alte.
    stack.set_manual(all(new), true, 302_000).unwrap();
    stack.set_line(false, 303_000);
    stack.set_line(true, 304_000);
    assert!(stack.config == Some(alone) && stack.trial(304_000).is_none());
    // Gilt es nur in einem Netz und dessen Router schweigt später, holt er sich wieder selbst eine Adresse.
    stack.set_manual(Some(Manual { config: old, here: true }), true, 310_000).unwrap();
    stack.run(310_000);
    stack.receive_frame(310_010, &frame(MAC, OTHER, ARP, &arp(&answer)));
    stack.run(310_020);
    assert!(stack.trial(310_020).is_none() && stack.place(310_020).is_some());
    let id = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.connect(id, address(FAR, 9)).unwrap();
    stack.send(id, b"x", 380_000).unwrap();
    for now in (380_000..390_000).step_by(500) {
        stack.run(now);
    }
    assert!(stack.manual().is_none() && stack.config.is_none() && stack.place(390_000).is_none());
    // Zurück zu DHCP
    stack.set_manual(all(alone), false, 395_000).unwrap();
    stack.set_manual(None, true, 400_000).unwrap();
    frames(&mut stack);
    stack.run(400_000);
    assert!(stack.config.is_none() && frames(&mut stack).iter().any(|bytes| read_frame(bytes).unwrap().2 == IPV4));
}

#[test]
fn other_router() {
    let mut stack = stack();
    assert_eq!(stack.place(0), None);
    wire(&mut stack, 0);
    assert_eq!(stack.place(0), Some((OTHER, "")), "ohne DHCP ohne Namen");
    // Ein anderer Router unter derselben Adresse ist ein anderes Netz.
    stack.run(200_000);
    let id = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.send_to(id, b"x", address(FAR, 9), 200_000).unwrap();
    stack.run(200_000);
    let ask = frames(&mut stack).into_iter().find_map(|bytes| read_frame(&bytes).filter(|found| found.2 == ARP).and_then(|found| read_arp(found.3))).expect("fragt nicht noch einmal nach dem Router");
    let answer = Arp { asks: false, from: ([2, 0, 0, 0, 0, 9], GATEWAY), to: ask.from };
    stack.receive_frame(200_001, &frame(MAC, [2, 0, 0, 0, 0, 9], ARP, &arp(&answer)));
    assert_eq!(stack.place(200_001).map(|place| place.0[5]), Some(9));
    for (name, shown) in [(&b"fritz.box"[..], "fritz.box"), (b"fritz.box\0\0", "fritz.box"), (b"", ""), (b"a b", ""), ("Büro".as_bytes(), ""), (b"\xe2\x80\xaex", ""), (&[b'a'; 41], "")] {
        assert_eq!(crate::dhcp::name(name), shown);
    }
}

#[test]
fn names() {
    let question = dns::question(7, "www.Example.com", false).unwrap();
    assert_eq!(&question[12..], b"\x03www\x07example\x03com\0\0\x01\0\x01");
    for bad in ["", ".", "a..b", "a b", "ä.test", &"a.".repeat(130), &"a".repeat(64)] {
        assert_eq!(dns::question(7, bad, false), None, "{bad}");
    }
    let mut answer = question.clone();
    (answer[2], answer[3], answer[7]) = (0x81, 0x80, 2);
    // Anderer Name, dann dessen Adresse. Beide mit Verweisen auf früher.
    answer.extend(b"\xc0\x0c\0\x05\0\x01\0\0\0\x09\0\x04\x01a\xc0\x10");
    let alias = answer.len() as u8 - 4;
    answer.extend([0xc0, alias, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 192, 0, 2, 1]);
    let read = |id, bytes: &[u8]| dns::answer(id, "www.example.com", false, bytes);
    assert_eq!(read(7, &answer), Some(dns::Answer::Found(vec![v4(GATEWAY)])));
    assert_eq!(read(8, &answer), None);
    assert_eq!(dns::answer(7, "example.com", false, &answer), None);
    assert_eq!(read(7, &question), None);
    answer[3] = 0x83;
    assert_eq!(read(7, &answer), Some(dns::Answer::Unknown));
    // Erst die Adresse, dann der andere Name. Und ein Kreis aus Namen.
    let mut turned = question.clone();
    (turned[2], turned[3], turned[7]) = (0x81, 0x80, 2);
    turned.extend(b"\x01a\xc0\x10\0\x01\0\x01\0\0\0\x09\0\x04\xc0\0\x02\x01\xc0\x0c\0\x05\0\x01\0\0\0\x09\0\x04\x01a\xc0\x10");
    assert_eq!(read(7, &turned), Some(dns::Answer::Found(vec![v4(GATEWAY)])));
    let mut circle = question.clone();
    (circle[2], circle[3], circle[7]) = (0x81, 0x80, 1);
    circle.extend(b"\xc0\x0c\0\x05\0\x01\0\0\0\x09\0\x02\xc0\x0c");
    assert_eq!(read(7, &circle), Some(dns::Answer::Empty));
    // Verweis auf sich selbst
    let mut looped = answer[..12].to_vec();
    looped.extend([0xc0, 12, 0, 1, 0, 1]);
    assert_eq!(read(7, &looped), None);
}

/// Beliebiger und fast richtiger Müll von der Leitung, während Programme arbeiten
#[test]
fn garbage() {
    SEED.with(|seed| seed.set(99));
    let mut stack = Stack::new(MAC, random, true);
    stack.set_config(Some(Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [0; 2] }));
    let mut ids = Vec::new();
    let mut last: Vec<Vec<u8>> = Vec::new();
    let (mut now, mut connected, mut read) = (0, 0u32, 0u32);
    for _ in 0..1_000_000 {
        now += u64::from(random() % 30);
        let id = *ids.get(random() as usize % ids.len().max(1)).unwrap_or(&NO_ID);
        let ips = [FAR, GATEWAY, OWN, LOCAL, random()];
        let target = address(ips[random() as usize % 5], [80, 53, random() as u16][random() as usize % 3]);
        match random() % 16 {
            0 if ids.len() < 40 => {
                let kind = if random() % 2 == 0 { Kind::Stream } else { Kind::Datagram };
                ids.extend(stack.open(kind, Family::Four, random() % 3, [Permission::Unknown, Permission::Allowed, Permission::Allowed][random() as usize % 3]));
            }
            1 if ids.len() > 20 => stack.close(ids.swap_remove(random() as usize % ids.len()), now),
            2 | 3 => drop(stack.connect(id, target)),
            4 => drop((stack.bind(id, target), stack.listen(id, 5))),
            5 => ids.extend(stack.accept(id).map(|(id, _)| id)),
            6 => drop(stack.send_to(id, &vec![1; random() as usize % 3000], target, now)),
            7 => read += u32::from(stack.receive(id, &mut vec![0; random() as usize % 3000], random() % 4 == 0).is_ok()),
            8 => drop(stack.shut(id, random() % 8 == 0, random() % 4 == 0)),
            9 if random() % 50 == 0 => stack.permit(random() % 3, Permission::Denied),
            9 => stack.permit(random() % 3, Permission::Allowed),
            10 => {
                let bytes: Vec<u8> = (0..random() % 1600).map(|_| random() as u8).collect();
                stack.receive_frame(now, &bytes);
                let kind = if random() % 2 == 0 { IPV4 } else { ARP };
                stack.receive_frame(now, &frame(MAC, OTHER, kind, &bytes));
                deliver(&mut stack, now, FAR, OWN, [TCP, UDP, 1][random() as usize % 3], &bytes[..bytes.len().min(1480)]);
                drop(dns::answer(7, "example.com", false, &bytes));
            }
            11 => {
                let config = Config { ip: OWN + random() % 100 / 99, mask: 0xffff_ff00, gateway: GATEWAY, names: [0; 2] };
                stack.set_config(if random() % 100 == 0 { None } else { Some(config) });
            }
            _ => {
                // Antwort, wie sie passen könnte, mit beliebigen Schaltern und Nummern in der Nähe
                let Some(bytes) = last.get(random() as usize % last.len().max(1)) else { continue };
                let Some(packet) = read_ip(bytes) else { continue };
                let near = |number: u32| number.wrapping_add([0, 1, random() % 3000, 0u32.wrapping_sub(random() % 3000), random()][random() as usize % 5]);
                if let Some(segment) = read_tcp(&packet) {
                    let answer = Segment { from: segment.to, to: segment.from, number: near(segment.ack), ack: near(segment.number),
                        flags: if random() % 3 == 0 { SYN | ACK } else { ACK | random() as u8 & 0x1f }, window: random() as u16, most: Some(random() as u16),
                        shift: Some(random() as u8), data: vec![2; (random() % 1400) as usize * (random() % 2) as usize] };
                    deliver(&mut stack, now, packet.to as u32, packet.from as u32, TCP, &tcp(packet.to as u32, packet.from as u32, &answer));
                } else if let Some((from, to, _)) = read_udp(&packet) {
                    deliver(&mut stack, now, packet.to as u32, packet.from as u32, UDP, &udp(address(packet.to as u32, to), address(packet.from as u32, from), &[3; 500]));
                }
            }
        }
        let next = stack.run(now);
        assert!(next >= now || next == 0);
        stack.changes(|_, state| if state & CONNECTED != 0 { connected += 1 });
        let new: Vec<_> = frames(&mut stack);
        for bytes in &new {
            if let Some((_, _, ARP, content)) = read_frame(bytes) {
                if let Some(question) = read_arp(content).filter(|question| question.asks) {
                    let answer = Arp { asks: false, from: (OTHER, question.to.1), to: question.from };
                    stack.receive_frame(now, &frame(MAC, OTHER, ARP, &arp(&answer)));
                }
            } else if let Some((_, _, IPV4, content)) = read_frame(bytes) {
                last.push(content.to_vec());
            }
        }
        last.drain(..last.len().saturating_sub(20));
    }
    assert!(connected > 1000 && read > 1000, "{connected} {read}");
    // Danach bleibt nichts liegen.
    ids.into_iter().for_each(|id| stack.close(id, now));
    for _ in 0..200 {
        now += 1000;
        stack.run(now);
        frames(&mut stack);
    }
    assert_eq!(stack.sockets_alive(), 0);
}

thread_local!(static PLENTY: Cell<bool> = const { Cell::new(true) });

/// Bringt eine Verbindung nach `FAR` zustande. Dahinter: eigener Port und die Nummer nach unserem SYN
fn opened(stack: &mut Stack, id: Id) -> (u16, u32) {
    stack.connect(id, address(FAR, 80)).unwrap();
    stack.run(0);
    let packets = wire(stack, 0);
    let packet = read_ip(packets.last().unwrap()).unwrap();
    let syn = read_tcp(&packet).unwrap();
    from_far(stack, syn.from, Segment { flags: SYN | ACK, number: 1000, ack: syn.number.wrapping_add(1), most: Some(1460), ..Default::default() });
    (syn.from, syn.number.wrapping_add(1))
}
fn from_far(stack: &mut Stack, port: u16, segment: Segment<Vec<u8>>) -> Vec<Vec<u8>> {
    let segment = Segment { from: 80, to: port, window: 5000, ..segment };
    deliver(stack, 1, FAR, OWN, TCP, &tcp(FAR, OWN, &segment));
    stack.run(1);
    wire(stack, 1)
}

/// Wer nur die Ports kennt, darf mit einer erratenen Bestätigung nichts verschwinden lassen.
#[test]
fn blind_ack() {
    let mut stack = stack();
    let client = open(&mut stack, Kind::Stream, Permission::Allowed);
    let (port, first) = opened(&mut stack, client);
    stack.send(client, b"wichtig", 1).unwrap();
    stack.run(1);
    wire(&mut stack, 1);
    from_far(&mut stack, port, Segment { flags: ACK, number: 500_000_000, ack: first.wrapping_add(7), ..Default::default() });
    stack.run(5000);
    let again = wire(&mut stack, 5000);
    assert!(again.iter().any(|bytes| read_tcp(&read_ip(bytes).unwrap()).unwrap().data == b"wichtig"), "Daten verschwunden");
}

/// Stücke in jeder Reihenfolge und Überlappung kommen richtig an, ohne mehr zu belegen als das Fenster.
#[test]
fn overlapping_pieces() {
    SEED.with(|seed| seed.set(5));
    for round in 0..300 {
        let mut stack = stack();
        let client = open(&mut stack, Kind::Stream, Permission::Allowed);
        let (port, first) = opened(&mut stack, client);
        let total = 20_000;
        let byte = |at: usize| (at % 251) as u8;
        let (mut got, mut tries) = (Vec::<u8>::new(), 0);
        let mut done = false;
        while !done {
            tries += 1;
            assert!(tries < 5000, "Runde {round}: hängt bei {}", got.len());
            // Meistens beliebig, manchmal genau das Fehlende
            let start = if random() % 4 == 0 { got.len() } else { random() as usize % (total + 1) };
            let end = total.min(start + random() as usize % 1400);
            let fin = if end == total { FIN } else { 0 };
            from_far(&mut stack, port, Segment { flags: ACK | fin, number: 1001 + start as u32, ack: first, data: (start..end).map(byte).collect(),
                ..Default::default() });
            let mut buffer = vec![0; 3000];
            match stack.receive(client, &mut buffer, false) {
                Ok((0, _)) => done = true,
                Ok((count, _)) => got.extend(&buffer[..count]),
                Err(error) => assert_eq!(error, Error::WouldBlock),
            }
        }
        assert!(got.len() == total && got.iter().enumerate().all(|(at, &have)| have == byte(at)));
    }
}

/// Bei drei gleichen Bestätigungen geht nur noch einmal hinaus, was schon unterwegs war.
#[test]
fn repeats_only_sent() {
    let mut stack = stack();
    let client = open(&mut stack, Kind::Stream, Permission::Allowed);
    let (port, first) = opened(&mut stack, client);
    stack.send(client, b"abc", 1).unwrap();
    stack.run(1);
    wire(&mut stack, 1);
    stack.send(client, b"def", 1).unwrap(); // wartet noch, siehe Nagle
    let mut sent = Vec::new();
    for _ in 0..4 {
        sent.extend(from_far(&mut stack, port, Segment { flags: ACK, number: 1001, ack: first, ..Default::default() }));
    }
    let data: Vec<_> = sent.iter().map(|bytes| read_tcp(&read_ip(bytes).unwrap()).unwrap().data.to_vec()).filter(|data| !data.is_empty()).collect();
    assert_eq!(data, [b"abc"]);
}

/// Ist der Speicher knapp, fallen Pakete weg, und niemand sammelt beliebig viel an.
#[test]
fn little_memory() {
    let mut stack = Stack::new(MAC, random, false);
    stack.plenty = || PLENTY.with(Cell::get);
    let (a, b) = (open(&mut stack, Kind::Datagram, Permission::Unknown), open(&mut stack, Kind::Datagram, Permission::Unknown));
    stack.bind(a, address(LOCAL, 5)).unwrap();
    let count = |stack: &mut Stack| core::iter::from_fn(|| stack.receive(a, &mut [0; 9], false).ok()).count();
    let fill = |stack: &mut Stack| (0..500).map(|_| { let sent = stack.send_to(b, &[1; 1400], address(LOCAL, 5), 0); stack.run(0); sent }).last();
    assert_eq!(fill(&mut stack), Some(Ok(1400)));
    assert_eq!(count(&mut stack), 64); // 256 KiB in ganzen Seiten
    PLENTY.with(|plenty| plenty.set(false));
    assert_eq!((fill(&mut stack), count(&mut stack)), (Some(Err(Error::Full)), 0));
    // Danach geht es weiter, als wäre nichts gewesen.
    let (server, client) = (open(&mut stack, Kind::Stream, Permission::Unknown), open(&mut stack, Kind::Stream, Permission::Unknown));
    stack.bind(server, address(LOCAL, 6)).unwrap();
    stack.listen(server, 1).unwrap();
    stack.connect(client, address(LOCAL, 6)).unwrap();
    stack.run(0);
    let (other, _) = stack.accept(server).unwrap();
    assert_eq!(stack.send(client, &[1; 1400], 0), Err(Error::Full));
    PLENTY.with(|plenty| plenty.set(true));
    assert_eq!(stack.send(client, &[1; 1400], 0), Ok(1400));
    PLENTY.with(|plenty| plenty.set(false));
    stack.run(0);
    assert_eq!(stack.available(other), Ok(0));
    PLENTY.with(|plenty| plenty.set(true));
    (1..20).for_each(|now| { stack.run(now * 1000); });
    assert_eq!(stack.available(other), Ok(1400));
}

#[test]
fn enough_places() {
    let mut stack = stack();
    // Einige Programme nehmen, was sie bekommen. Für andere bleibt trotzdem etwas übrig.
    let taken: usize = (10..14).map(|owner| core::iter::from_fn(|| stack.open(Kind::Datagram, Family::Four, owner, Permission::Unknown).ok()).count()).sum();
    assert!(taken < MOST_SOCKETS);
    for _ in 0..20 {
        stack.open(Kind::Stream, Family::Four, 1, Permission::Unknown).unwrap();
    }
    // Viele kurze Verbindungen hintereinander: Geschlossene stehen nicht im Weg.
    let mut stack = self::stack();
    for _ in 0..3 * MOST_SOCKETS {
        let id = open(&mut stack, Kind::Stream, Permission::Allowed);
        opened(&mut stack, id);
        stack.close(id, 1);
        stack.run(1);
        frames(&mut stack);
    }
}

#[test]
fn small_rules() {
    let mut stack = stack();
    // Nach einem Fehlschlag noch einmal verbinden
    let (server, client) = (open(&mut stack, Kind::Stream, Permission::Unknown), open(&mut stack, Kind::Stream, Permission::Unknown));
    stack.bind(server, address(LOCAL, 7)).unwrap();
    stack.connect(client, address(LOCAL, 7)).unwrap();
    stack.run(0);
    assert_eq!((stack.error(client), stack.state(client).unwrap() & UNOPENED), (Ok(Some(Error::Refused)), UNOPENED));
    stack.listen(server, 5).unwrap();
    stack.connect(client, address(LOCAL, 7)).unwrap();
    stack.run(0);
    let (other, _) = stack.accept(server).unwrap();
    assert!(stack.state(client).unwrap() & CONNECTED != 0);
    // Der Server fängt neu an, während seine alte Verbindung noch besteht.
    stack.close(server, 0);
    let server = open(&mut stack, Kind::Stream, Permission::Unknown);
    stack.bind(server, address(LOCAL, 7)).unwrap();
    // Abgeschaltet: Wer darauf wartet, wacht auf.
    stack.shut(other, true, true).unwrap();
    assert_eq!(stack.state(other).unwrap() & (READABLE | WRITABLE), READABLE | WRITABLE);
    assert_eq!(stack.receive(other, &mut [0; 9], false).err(), Some(Error::Shut));
    // UDP mit festem Ziel kennt seine Adresse und nimmt nur noch von dort.
    let udp = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.connect(udp, address(FAR, 53)).unwrap();
    assert_eq!(stack.local(udp).unwrap().ip, v4(OWN));
    stack.shut(udp, false, true).unwrap();
    assert_eq!(stack.send(udp, b"x", 0), Err(Error::Shut));
    // Eine Adresse, die es nicht mehr gibt, ist auch kein Absender mehr.
    let bound = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.bind(bound, address(OWN, 9)).unwrap();
    stack.set_config(Some(Config { ip: OWN + 1, mask: 0xffff_ff00, gateway: GATEWAY, names: [0; 2] }));
    assert_eq!(stack.send_to(bound, b"x", address(FAR, 9), 0), Err(Error::Unreachable));
}

/// Ein weitergegebener Anschluss kommt nach dem Ende seines Programms nicht mehr nach außen.
#[test]
fn owner_gone() {
    let mut stack = stack();
    let (tcp, sent, udp) = (open(&mut stack, Kind::Stream, Permission::Allowed), open(&mut stack, Kind::Stream, Permission::Allowed),
        open(&mut stack, Kind::Datagram, Permission::Allowed));
    opened(&mut stack, tcp);
    opened(&mut stack, sent);
    stack.send(sent, b"noch schnell", 1).unwrap();
    stack.close(sent, 1);
    stack.ended(1);
    stack.permit(1, Permission::Allowed); // ein neuer Prozess mit derselben Nummer
    assert_eq!(stack.error(tcp), Ok(Some(Error::Denied)));
    assert_eq!(stack.send_to(udp, b"x", address(FAR, 53), 1), Err(Error::Denied));
    stack.run(1);
    let packets = wire(&mut stack, 1);
    assert!(packets.iter().any(|bytes| read_tcp(&read_ip(bytes).unwrap()).unwrap().data == b"noch schnell"));
}

#[test]
fn time_servers() {
    use crate::ntp::{agree, answer, question, sample, servers, Answer, Sample};
    const S: u64 = 10_000_000;
    let unix = |seconds: u64| (11_644_473_600 + seconds) * S;
    let asked = question(0x1234_5678_9abc_def0);
    assert!(asked[0] == 0x23 && asked[1..40] == [0; 39]);
    // Antwort zu 2026-01-01 00:00:00,5 und 1/4 Sekunde später
    let mut good = [0u8; 48];
    (good[0], good[1]) = (0x24, 1);
    good[24..32].copy_from_slice(&asked[40..]);
    let start = 1_767_225_600 + 2_208_988_800u32;
    good[32..36].copy_from_slice(&start.to_be_bytes());
    good[36] = 0x80;
    good[40..44].copy_from_slice(&start.to_be_bytes());
    good[44] = 0xc0;
    let number = 0x1234_5678_9abc_def0;
    let time = unix(1_767_225_600);
    assert_eq!(answer(number, &good), Some(Answer::Time(time + S / 2, time + S * 3 / 4)));
    // Nach dem Überlauf 2036 geht es weiter: Sekunde 0 der neuen Runde
    let mut later = good;
    later[32..48].fill(0);
    (later[35], later[43]) = (1, 1);
    assert_eq!(answer(number, &later), Some(Answer::Time(unix(2_085_978_497), unix(2_085_978_497))));
    // Nicht für uns: andere Nummer, zu kurz, selbst eine Frage, andere Fassung
    assert_eq!(answer(number ^ 1, &good), None);
    assert_eq!(answer(number, &good[..47]), None);
    for first in [0x23, 0x25, 0x14, 0x2c] {
        let mut bad = good;
        bad[0] = first;
        assert_eq!(answer(number, &bad), None, "{first:x}");
    }
    // Für uns, aber nicht zu gebrauchen
    for (at, value, wanted) in [(0, 0xe4, Answer::Unsure), (1, 0, Answer::Refused), (1, 16, Answer::Unsure), (5, 9, Answer::Unsure),
        (8, 0xff, Answer::Unsure), (43, 0, Answer::Unsure)] {
        let mut bad = good;
        bad[at] = value;
        assert_eq!(answer(number, &bad), Some(wanted), "{at}");
    }
    // Die Uhr geht 10 Sekunden nach, der Weg dauert je 0,1 Sekunden, der Server braucht 0,2.
    let ours = time - 10 * S;
    assert_eq!(sample(ours, time + S / 10, time + 3 * S / 10, ours + 4 * S / 10), Some(Sample { behind: 10 * S as i64, delay: S as i64 / 5 }));
    assert_eq!(sample(ours, time, time, ours + 3 * S), None);
    assert_eq!(sample(ours, time, time + S, ours), None);
    assert!(sample(0, u64::MAX, u64::MAX, 0).is_none_or(|sample| sample.behind.abs() <= 1));
    // Ein Lügner unter dreien fällt auf, bei zweien weiß niemand, wer lügt.
    let all = [(5, 9), (3600 * S as i64, 0), (7, 3)].map(|(behind, delay)| Sample { behind, delay });
    assert_eq!(agree(&all), Some(all[2]));
    assert_eq!((agree(&all[..2]), agree(&all[..1]), agree(&[])), (None, Some(all[0]), None));
    assert_eq!(servers("zeit.test b.example.com"), Some(vec!["zeit.test", "b.example.com"]));
    for bad in ["", " ", "a  b", "a b c d e", "a\nb", "zeit.test.", "ä.test", &"a".repeat(64)] {
        assert_eq!(servers(bad), None, "{bad}");
    }
    // Zufälliges bringt nichts zum Absturz.
    SEED.with(|seed| seed.set(11));
    for _ in 0..200_000 {
        let mut bytes = good;
        for _ in 0..random() % 6 {
            bytes[random() as usize % 48] = random() as u8;
        }
        if let Some(Answer::Time(received, sent)) = answer(number, &bytes) {
            assert!(received <= sent && received >= unix(1_577_836_800));
            if let Some(one) = sample(u64::from(random()) << 32, received, sent, u64::from(random()) << 32) {
                agree(&[one, all[1], one]);
            }
        }
    }
}
/// Nach dem Trennen nimmt derselbe Anschluss eine neue Verbindung auf, die alte läuft daneben aus.
#[test]
fn used_again() {
    let mut stack = stack();
    let [server, other, client, place] = [0; 4].map(|_| open(&mut stack, Kind::Stream, Permission::Unknown));
    for (id, port) in [(server, 80), (other, 81)] {
        stack.bind(id, address(LOCAL, port)).unwrap();
        stack.listen(id, 5).unwrap();
    }
    assert_eq!(stack.renew(client, true, 0), Err(Error::NotConnected));
    assert_eq!(stack.renew(server, true, 0), Err(Error::NotConnected));
    stack.connect(client, address(LOCAL, 80)).unwrap();
    stack.run(0);
    stack.accept_into(server, place).unwrap();
    let own = stack.local(client).unwrap();
    // Was schon geschickt ist, kommt noch an, und dann das Ende.
    assert_eq!(stack.send(client, b"letztes", 0), Ok(7));
    stack.renew(client, true, 0).unwrap();
    assert_eq!((stack.state(client), stack.local(client).unwrap().port), (Ok(0), own.port));
    assert_eq!(stack.receive(client, &mut [0; 8], false), Err(Error::NotConnected));
    stack.run(1);
    let mut buffer = [0; 16];
    assert_eq!(stack.receive(place, &mut buffer, false).unwrap().0, 7);
    assert_eq!(stack.receive(place, &mut buffer, false).unwrap().0, 0);
    // Dieselbe Verbindung noch einmal ginge durcheinander, solange die alte ausläuft.
    assert_eq!(stack.connect(client, address(LOCAL, 80)), Err(Error::InUse));
    stack.connect(client, address(LOCAL, 81)).unwrap();
    stack.renew(place, false, 1).unwrap();
    stack.run(2);
    assert_eq!(stack.local(place).unwrap(), Address::default());
    assert_eq!(stack.accept_into(other, place).unwrap().port, own.port);
    assert_eq!(stack.send(client, b"neu", 2), Ok(3));
    stack.run(3);
    assert_eq!(stack.receive(place, &mut buffer, false).unwrap().0, 3);
    assert_eq!(&buffer[..3], b"neu");
}
/// Auch wenn alles voll ist, lässt sich ein Anschluss wieder freimachen.
#[test]
fn used_again_when_full() {
    let mut stack = stack();
    let [server, client] = [0; 2].map(|_| open(&mut stack, Kind::Stream, Permission::Unknown));
    stack.bind(server, address(LOCAL, 80)).unwrap();
    stack.listen(server, 5).unwrap();
    stack.connect(client, address(LOCAL, 80)).unwrap();
    stack.run(0);
    let mut owner = 2;
    let mut count = 3; // samt der wartenden Verbindung
    while count < MOST_SOCKETS {
        match stack.open(Kind::Stream, Family::Four, owner, Permission::Unknown) {
            Ok(_) => count += 1,
            Err(_) => owner += 1,
        }
    }
    stack.renew(client, false, 0).unwrap();
    assert_eq!(stack.state(client), Ok(0));
}

/// Was Antworten ohne Unterschrift an der Uhr noch ändern dürfen
#[test]
fn plain_time() {
    use crate::ntp::Trust;
    const SECOND: i64 = 10_000_000;
    const DAY: i64 = 86_400 * SECOND;
    let now = 135_000_000_000_000_000u64;
    let at = |by: i64| now.saturating_add_signed(by);
    // Noch nie gesichert: wie bei Windows
    let new = Trust::default();
    assert!(new.allows(now, -900 * DAY, false) && new.allows(now, 900 * DAY, false));
    // Neu gestartet, und jemand blockiert NTS
    let known = Trust { worked: true, sure: false, floor: at(-DAY), moved: 0 };
    for (behind, plain, by_hand) in [(200 * SECOND, true, true), (-300 * SECOND, true, true), (301 * SECOND, false, true), (DAY, false, true),
        (-DAY, false, true), (-DAY - 1, false, false), (i64::MIN, false, false), (i64::MAX, false, true)] {
        assert_eq!((known.allows(now, behind, false), known.allows(now, behind, true)), (plain, by_hand), "{behind}");
    }
    // Viele kleine Schritte zählen zusammen.
    let mut slow = known;
    slow.corrected(at(200 * SECOND), 200 * SECOND, false);
    assert!(!slow.allows(now, 101 * SECOND, false) && slow.allows(now, 100 * SECOND, false) && slow.allows(now, -500 * SECOND, false));
    // Nach einem gesicherten Abgleich nur noch zwei Sekunden, und auch das in Summe
    slow.corrected(now, -7 * SECOND, true);
    assert_eq!(slow, Trust { worked: true, sure: true, floor: now, moved: 0 });
    assert!(slow.allows(at(DAY), 2 * SECOND, false) && !slow.allows(at(DAY), 2 * SECOND + 1, false) && !slow.allows(at(DAY), -3 * SECOND, false));
    slow.corrected(at(DAY), 3 * SECOND / 2, false);
    assert!(!slow.allows(at(DAY), SECOND, false) && slow.allows(at(DAY), -SECOND, false));
    // Leere Batterie: nach vorn ja, aber nicht vor die letzte gesicherte Zeit. Der Sprung zählt nicht, danach gilt die Grenze.
    let old = at(-900 * DAY);
    assert!(known.allows(old, 900 * DAY, false) && known.allows(old, 950 * DAY, false) && !known.allows(old, 898 * DAY, false) && !known.allows(old, 898 * DAY, true));
    let mut woken = known;
    woken.corrected(now, 900 * DAY, false);
    assert!(woken.moved == 0 && !woken.allows(now, DAY, false) && woken.allows(now, 300 * SECOND, false));
}

/// Der Name des PCs folgt den Regeln von Windows, und jeder Vorschlag auch.
#[test]
fn computer_names() {
    use crate::computer::*;
    for good in ["a", "nyuos", "Wohnzimmer", "PC-1", "1a", "123456789012345678a".get(4..).unwrap(), &"x".repeat(63)] {
        assert!(is_valid(good), "{good}");
    }
    for bad in ["", "-a", "a-", "-", "a b", "a.b", "a_b", "Büro", "123", "123456789012345a", "a\0", "a/b", &"x".repeat(64)] {
        assert!(!is_valid(bad), "{bad}");
    }
    assert_eq!((short("nyuos"), short("Workstation-Buero")), ("NYUOS".into(), "WORKSTATION-BUE".into()));
    for name in SUGGESTIONS.into_iter().chain([USUAL]) {
        assert!(is_valid(name), "{name}");
    }
    for number in [0, 1, 8999, 9000, u32::MAX] {
        let name = numbered(number);
        assert!(is_valid(&name) && name.len() == 10 && name.len() <= LONGEST_SHORT, "{name}");
    }
    assert_eq!(dated(2026, 12, 29), "NYUOS-291226");
    assert!(dated(2027, 1, 5).len() <= LONGEST_SHORT && is_valid(&dated(2027, 1, 5)));
}

/// A silent peer is asked whether it is still there. Without an answer the connection ends, with one it goes on.
#[test]
fn signs_of_life() {
    let mut stack = stack();
    let client = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.set_alive(client, |alive| *alive = crate::Alive { on: true, after: 5000, every: 1000, tries: 3 }).unwrap();
    let (port, first) = opened(&mut stack, client);
    let questions = |stack: &mut Stack, now: u64| {
        stack.run(now);
        wire(stack, now).iter().map(|bytes| read_tcp(&read_ip(bytes).unwrap()).unwrap().number.wrapping_sub(first)).collect::<Vec<_>>()
    };
    let early = u32::MAX;
    assert_eq!((questions(&mut stack, 4900), questions(&mut stack, 5001), questions(&mut stack, 5900)), (vec![], vec![early], vec![]));
    deliver(&mut stack, 5950, FAR, OWN, TCP, &tcp(FAR, OWN, &Segment { from: 80, to: port, window: 5000, flags: ACK, number: 1001, ack: first, ..Default::default() }));
    assert_eq!((questions(&mut stack, 10_900), stack.run(10_900)), (vec![], 10_950));
    assert_eq!([10_950, 11_950, 12_950].map(|now| questions(&mut stack, now)), [vec![early], vec![early], vec![early]]);
    assert_eq!(stack.error(client), Ok(None));
    stack.run(13_950);
    assert_eq!(stack.error(client), Ok(Some(Error::TimedOut)));
    // Our own answer to such a question
    let client = open(&mut stack, Kind::Stream, Permission::Allowed);
    let (port, first) = opened(&mut stack, client);
    let answers = from_far(&mut stack, port, Segment { flags: ACK, number: 1000, ack: first, ..Default::default() });
    let answer = read_tcp(&read_ip(&answers[0]).unwrap()).unwrap();
    assert_eq!((answers.len(), answer.number, answer.ack, answer.flags), (1, first, 1001, ACK));
}
