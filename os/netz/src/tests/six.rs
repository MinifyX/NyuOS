// SPDX-License-Identifier: GPL-2.0-or-later
//! IPv6: Adressen, Nachbarn, Router und dieselbe Firewall wie bei IPv4
use super::*;
use crate::Config6;

const NET: u128 = 0x2001_0db8_0005_0000 << 64;
const FAR6: u128 = 0x2001_0db8_ffff_0000 << 64 | 7;
const ROUTER: u128 = 0xfe80 << 112 | 1;
const RIVAL: u128 = 0xfe80 << 112 | 0x66;
const NAMES: u128 = NET | 0x53;
const ALL: u128 = 0xff02 << 112 | 1;
const ALL_MAC: Mac = [0x33, 0x33, 0, 0, 0, 1];
const RIVAL_MAC: Mac = [2, 0, 0, 0, 0, 0x66];

fn at(ip: u128, port: u16) -> Address {
    Address { ip, port }
}
/// Ansage eines Routers: Lebensdauer, dann Netz mit gültig und bevorzugt
fn says(life: u16, front: u128, valid: u32, preferred: u32) -> Vec<u8> {
    let mut out = vec![134, 0, 0, 0, 64, 0];
    out.extend(life.to_be_bytes());
    out.extend([0; 8]);
    out.extend([3, 4, 64, 0xc0]);
    out.extend(valid.to_be_bytes());
    out.extend(preferred.to_be_bytes());
    out.extend([0; 4]);
    out.extend(front.to_be_bytes());
    out.extend([5, 1, 0, 0]);
    out.extend(1492u32.to_be_bytes());
    out.extend([25, 3, 0, 0]);
    out.extend(600u32.to_be_bytes());
    out.extend(NAMES.to_be_bytes());
    out
}
fn neighbour(kind: u8, target: u128, option: u8, mac: Mac) -> Vec<u8> {
    let mut out = vec![kind, 0, 0, 0, 0x60, 0, 0, 0];
    out.extend(target.to_be_bytes());
    out.extend([option, 1]);
    out.extend(mac);
    out
}
fn give(stack: &mut Stack, now: u64, mac: Mac, packet: &[u8]) {
    stack.receive_frame(now, &frame(mac, OTHER, IPV6, packet));
}
fn announce(stack: &mut Stack, now: u64, from: u128, content: &[u8]) {
    give(stack, now, ALL_MAC, &icmp6(from, ALL, 255, content));
}
/// Nimmt alles von der Leitung, beantwortet Fragen nach dem Router und liefert Pakete der Programme.
fn wire6(stack: &mut Stack, now: u64) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    loop {
        let all = frames(stack);
        if all.is_empty() {
            return packets;
        }
        for bytes in all {
            let (to, from, kind, content) = read_frame(&bytes).unwrap();
            assert!(from == MAC && kind == IPV6);
            let packet = read_ip6(content).unwrap();
            if packet.protocol != ICMP6 {
                assert!(to == OTHER && packet.hops == 64);
                packets.push(content.to_vec());
                continue;
            }
            assert!(is_icmp6(&packet) && to[..2] == [0x33; 2] && packet.hops == if packet.content[0] == 143 { 1 } else { 255 });
            if packet.content[0] == 135 && packet.from != 0 {
                let target = u128::from_be_bytes(packet.content[8..24].try_into().unwrap());
                assert!(target == ROUTER || target == NAMES, "{target:x}");
                give(stack, now, MAC, &icmp6(target, packet.from, 255, &neighbour(136, target, 2, OTHER)));
            }
        }
    }
}
fn quiet() -> Stack {
    let mut stack = Stack::new(MAC, random, true);
    stack.dhcp_off();
    stack
}
/// Mit Adresse und Router, Zeit 2100
fn ready() -> (Stack, u128) {
    let mut stack = quiet();
    stack.run(0);
    stack.run(1000);
    announce(&mut stack, 1000, ROUTER, &says(1800, NET, 86400, 14400));
    stack.run(1000);
    assert!(stack.config6().addresses.is_empty(), "noch nicht geprüft");
    stack.run(2100);
    wire6(&mut stack, 2100);
    let own = stack.config6().addresses[0];
    (stack, own)
}
fn open6(stack: &mut Stack, kind: Kind, family: Family, permission: Permission) -> Id {
    stack.open(kind, family, 1, permission).unwrap()
}

/// Auch bei IPv6 öffnet die Erlaubnis nur das eigene Netz, obwohl jede Adresse von überall erreichbar wäre.
#[test]
fn admitted_nearby() {
    let (mut stack, own) = ready();
    let server = open6(&mut stack, Kind::Datagram, Family::Six, Permission::Unknown);
    stack.bind(server, Address { ip: 0, port: 53 }).unwrap();
    stack.admit(1, true);
    let near = (NET >> 64 << 64) | 0x77;
    for (from, count) in [(FAR6, 0), (NAMES, 5), (near, 5), (ROUTER, 5)] {
        let to = if from == ROUTER { stack.config6().link } else { own };
        let (from, to) = (Address { ip: from, port: 9 }, Address { ip: to, port: 53 });
        give(&mut stack, 2100, MAC, &ip6(from.ip, to.ip, UDP, 64, &udp(from, to, b"hallo")));
        assert_eq!(stack.available(server), Ok(count), "{:x}", from.ip);
        let _ = stack.receive(server, &mut [0; 9], false);
    }
}

#[test]
fn finds_its_address() {
    let mut stack = quiet();
    assert_eq!(stack.run(0), 1000);
    let all = frames(&mut stack);
    let kinds: Vec<_> = all.iter().map(|bytes| read_ip6(read_frame(bytes).unwrap().3).unwrap()).map(|packet| (packet.from, packet.content[0])).collect();
    assert_eq!(kinds, [(0, 143), (0, 135)]);
    // Vor der Prüfung gibt es weder Adresse noch Frage nach einem Router.
    announce(&mut stack, 10, ROUTER, &says(1800, NET, 86400, 14400));
    assert_eq!(stack.config6(), Config6::default());
    stack.run(1000);
    let link = stack.config6().link;
    assert!(is_link(link));
    let asks = frames(&mut stack);
    let packet = read_ip6(read_frame(&asks[0]).unwrap().3).unwrap();
    assert_eq!((asks.len(), packet.content[0], packet.from), (1, 133, link));
    for (from, hops, content) in [(ROUTER, 64, says(1800, NET, 86400, 14400)), (FAR6, 255, says(1800, NET, 86400, 14400)), (link, 255, says(1800, NET, 86400, 14400))] {
        give(&mut stack, 1000, ALL_MAC, &icmp6(from, ALL, hops, &content));
    }
    let mut broken = icmp6(ROUTER, ALL, 255, &says(1800, NET, 86400, 14400));
    broken[60] ^= 1;
    give(&mut stack, 1000, ALL_MAC, &broken);
    assert_eq!(stack.config6().gateway, 0);
    announce(&mut stack, 1000, ROUTER, &says(1800, NET, 86400, 14400));
    stack.run(2000);
    let config = stack.config6();
    assert_eq!((config.gateway, config.names, config.addresses.len()), (ROUTER, [NAMES, 0], 1));
    let own = config.addresses[0];
    assert!(own >> 64 == NET >> 64 && own as u64 != link as u64);
    // Die Nummer der Karte steht nirgends in der Adresse.
    assert!(own.to_be_bytes()[8..] != [0, 0, 0, 0xff, 0xfe, 0, 0, 5]);

    // Ein anderer Router ändert nichts, solange dieser da ist, und keiner nimmt die Adresse sofort weg.
    announce(&mut stack, 2000, RIVAL, &says(1800, 0x2001_0db8_0bad << 80, 86400, 14400));
    announce(&mut stack, 2000, ROUTER, &says(1800, NET, 0, 0));
    stack.run(3000);
    assert_eq!((stack.config6().gateway, stack.config6().addresses), (ROUTER, vec![own]));
    stack.run(2000 + 7_200_000);
    assert!(stack.config6().addresses.is_empty() && stack.config6().gateway == 0);
}

/// Hat jemand anderes schon dieselbe Adresse, gibt es eine neue, aber nicht endlos.
#[test]
fn taken_address() {
    for asks in [false, true] {
        let mut stack = quiet();
        let mut seen = Vec::new();
        for now in 0..4 {
            stack.run(now);
            let Some(bytes) = frames(&mut stack).into_iter().find(|bytes| bytes[54] == 135) else { break };
            let target = u128::from_be_bytes(bytes[62..78].try_into().unwrap());
            assert!(!seen.contains(&target));
            seen.push(target);
            if asks {
                let content = &neighbour(135, target, 1, OTHER)[..24];
                give(&mut stack, now, [0x33, 0x33, 0xff, bytes[75], bytes[76], bytes[77]], &icmp6(0, 0xff02 << 112 | 0x1_ff00_0000 | target & 0xff_ffff, 255, content));
            } else {
                announce(&mut stack, now, target, &neighbour(136, target, 2, OTHER));
            }
        }
        stack.run(5000);
        assert_eq!((seen.len(), stack.config6()), (3, Config6::default()));
    }
}

#[test]
fn goes_out_and_answers_come_back() {
    let (mut stack, own) = ready();
    let udp_socket = open6(&mut stack, Kind::Datagram, Family::Six, Permission::Unknown);
    assert_eq!(stack.send_to(udp_socket, b"x", at(FAR6, 53), 2100), Err(Error::Asking));
    let denied = open6(&mut stack, Kind::Stream, Family::Both, Permission::Unknown);
    assert_eq!(stack.connect(denied, at(FAR6, 80)), Err(Error::Asking));
    stack.run(2100);
    assert!(frames(&mut stack).is_empty(), "etwas ging ohne Erlaubnis hinaus");
    stack.permit(1, Permission::Allowed);
    stack.send_to(udp_socket, b"frage", at(FAR6, 53), 2100).unwrap();
    let packets = wire6(&mut stack, 2100);
    let packet = read_any(&packets[0]).unwrap();
    assert_eq!((packet.from, packet.to), (own, FAR6));
    let (port, 53, b"frage") = read_udp(&packet).unwrap() else { panic!() };
    let answer = |from, to, data: &[u8]| ip6(from, to, UDP, 60, &udp(at(from, 53), at(to, port), data));
    give(&mut stack, 2200, MAC, &answer(NAMES, own, b"fremd"));
    // Ohne Prüfsumme gilt bei IPv6 nichts.
    let mut bare = answer(FAR6, own, b"ohne");
    bare[46..48].copy_from_slice(&[0, 0]);
    give(&mut stack, 2200, MAC, &bare);
    assert_eq!(stack.available(udp_socket), Ok(0));
    give(&mut stack, 2200, MAC, &answer(FAR6, own, b"gut"));
    assert_eq!(stack.receive(udp_socket, &mut [0; 9], false), Ok((3, at(FAR6, 53))));
    // Größe laut Router, für Gruppen und fremde Arten gibt es keinen Weg.
    assert_eq!(stack.send_to(udp_socket, &[0; 1445], at(FAR6, 53), 2200), Err(Error::TooLong));
    assert_eq!(stack.send_to(udp_socket, &[0; 1444], at(FAR6, 53), 2200), Ok(1444));
    for to in [ALL, 0, v4(FAR), v4(LOCAL)] {
        assert_eq!(stack.send_to(udp_socket, b"x", at(to, 53), 2200), Err(Error::Unreachable), "{to:x}");
    }
    let four = open(&mut stack, Kind::Datagram, Permission::Allowed);
    assert_eq!(stack.send_to(four, b"x", at(FAR6, 53), 2200), Err(Error::Unreachable));

    // TCP mit Stücken, die überall durchkommen
    wire6(&mut stack, 2200);
    stack.connect(denied, at(FAR6, 80)).unwrap();
    stack.run(2200);
    let packets = wire6(&mut stack, 2200);
    let packet = read_any(&packets[0]).unwrap();
    let syn = read_tcp(&packet).unwrap();
    assert_eq!((syn.flags, syn.most), (SYN, Some(1220)));
    let reply = Segment { from: 80, to: syn.from, number: 9, ack: syn.number + 1, flags: SYN | ACK, window: 60000, most: Some(1440), ..Default::default() };
    give(&mut stack, 2210, MAC, &ip6(FAR6, own, TCP, 60, &crate::wire::tcp(FAR6, own, &reply)));
    assert_eq!(stack.send(denied, &[1; 5000], 2210), Ok(5000));
    stack.run(2210);
    let packets = wire6(&mut stack, 2210);
    assert!(packets.len() >= 4 && packets.iter().all(|packet| packet.len() <= 1280));
    assert_eq!(stack.local(denied).unwrap(), at(own, syn.from));
    // Läuft die Adresse ab, endet auch die Verbindung.
    stack.run(2000 + 86_400_000);
    assert_eq!(stack.error(denied).unwrap().is_some(), true);
}

/// Von außen geht nichts, auch nicht bei wartenden Programmen, und niemand bekommt eine Antwort.
#[test]
fn closed_from_outside_6() {
    let (mut stack, own) = ready();
    let link = stack.config6().link;
    let server = open6(&mut stack, Kind::Stream, Family::Both, Permission::Allowed);
    stack.bind(server, at(0, 80)).unwrap();
    stack.listen(server, 5).unwrap();
    let packets = open6(&mut stack, Kind::Datagram, Family::Both, Permission::Allowed);
    stack.bind(packets, at(0, 53)).unwrap();
    let mut sent = 0;
    for from in [FAR6, ROUTER, NET | 9, 1, own, link, 0, ALL, v4(FAR), v4(LOCAL)] {
        for to in [own, link, 1, ALL, v4(LOCAL), v4(OWN)] {
            for mac in [MAC, ALL_MAC, EVERYONE] {
                for flags in [SYN, ACK, SYN | ACK, RST, FIN | ACK] {
                    let segment = Segment { from: 1234, to: 80, number: 5, flags, window: 1000, ..Default::default() };
                    give(&mut stack, 2200, mac, &ip6(from, to, TCP, 64, &crate::wire::tcp(from, to, &segment)));
                }
                give(&mut stack, 2200, mac, &ip6(from, to, UDP, 64, &udp(at(from, 9), at(to, 53), b"hallo")));
                give(&mut stack, 2200, mac, &icmp6(from, to, 255, &[128, 0, 0, 0, 0, 0, 0, 1])); // Ping
                // Zerteilt, mit Zusätzen und mit Wegangabe
                for next in [0, 43, 44, 60] {
                    let mut content = vec![TCP, 0, 1, 4, 0, 0, 0, 0];
                    content.extend(crate::wire::tcp(from, to, &Segment { from: 1, to: 80, flags: SYN, ..Default::default() }));
                    give(&mut stack, 2200, mac, &ip6(from, to, next, 64, &content));
                }
                sent += 1;
            }
        }
    }
    stack.run(2200);
    assert!(sent > 0 && frames(&mut stack).is_empty(), "Antwort nach außen");
    assert_eq!((stack.accept(server), stack.available(packets)), (Err(Error::WouldBlock), Ok(0)));
    assert!(stack.refused > 0);
}

/// Nachbarn erfahren, wo wir sind, andere nicht. Und untergeschobene Auskünfte zählen nicht.
#[test]
fn neighbours() {
    let (mut stack, own) = ready();
    let group = 0xff02 << 112 | 0x1_ff00_0000 | own & 0xff_ffff;
    let ask = |stack: &mut Stack, from, to, target, hops| {
        give(stack, 2200, ALL_MAC, &icmp6(from, to, hops, &neighbour(135, target, 1, RIVAL_MAC)));
        stack.run(2200);
        frames(stack)
    };
    for from in [ROUTER, NET | 9] {
        let answers = ask(&mut stack, from, group, own, 255);
        let (to, _, _, content) = read_frame(&answers[0]).unwrap();
        let packet = read_ip6(content).unwrap();
        assert_eq!((answers.len(), to, packet.from, packet.to, packet.content[0]), (1, RIVAL_MAC, own, from, 136));
        assert!(packet.content[8..24] == own.to_be_bytes() && packet.content[24..] == [2, 1, 2, 0, 0, 0, 0, 5]);
    }
    assert!(ask(&mut stack, FAR6, group, own, 255).is_empty(), "nicht aus diesem Netz");
    assert!(ask(&mut stack, ROUTER, group, own, 254).is_empty(), "kam über einen Router");
    assert!(ask(&mut stack, ROUTER, group, NET | 0x77, 255).is_empty(), "nicht unsere");
    assert!(ask(&mut stack, own, group, own, 255).is_empty(), "angeblich von uns");

    let socket = open6(&mut stack, Kind::Datagram, Family::Six, Permission::Allowed);
    announce(&mut stack, 2200, ROUTER, &neighbour(136, ROUTER, 2, RIVAL_MAC)); // ungefragt
    stack.send_to(socket, b"x", at(FAR6, 5), 2200).unwrap();
    announce(&mut stack, 2200, RIVAL, &neighbour(136, RIVAL, 2, RIVAL_MAC)); // danach hat niemand gefragt
    announce(&mut stack, 2200, ROUTER, &neighbour(136, ROUTER, 2, ALL_MAC)); // kein einzelnes Gerät
    assert_eq!(wire6(&mut stack, 2200).len(), 1);

    // Schweigt der Router, erfährt es das Programm schnell, und ein anderer darf übernehmen.
    let (mut stack, _) = ready();
    let tcp = open6(&mut stack, Kind::Stream, Family::Six, Permission::Allowed);
    stack.connect(tcp, at(FAR6, 80)).unwrap();
    for now in 0..6 {
        stack.run(2200 + now * 1000);
    }
    assert_eq!((stack.error(tcp), stack.config6().gateway), (Ok(Some(Error::Unreachable)), 0));
    announce(&mut stack, 9000, RIVAL, &says(1800, NET, 86400, 14400));
    assert_eq!(stack.config6().gateway, RIVAL);
}

/// Ein Anschluss für beide Arten, auf demselben Rechner
#[test]
fn both_kinds_inside() {
    let mut stack = stack();
    let server = open6(&mut stack, Kind::Stream, Family::Both, Permission::Denied);
    stack.bind(server, at(0, 80)).unwrap();
    assert_eq!(stack.set_both(server, false), Err(Error::Invalid));
    stack.listen(server, 5).unwrap();
    let four = open(&mut stack, Kind::Stream, Permission::Denied);
    assert_eq!(stack.bind(four, at(V4, 80)), Err(Error::InUse));
    assert_eq!(stack.bind(four, at(LOOPBACK, 81)), Err(Error::Unreachable));
    stack.connect(four, address(LOCAL, 80)).unwrap();
    stack.run(0);
    let (new, from) = stack.accept(server).unwrap();
    assert_eq!((from, stack.local(new), stack.family(new)), (stack.local(four).unwrap(), Ok(address(LOCAL, 80)), Ok(Family::Both)));
    let six = open6(&mut stack, Kind::Stream, Family::Six, Permission::Denied);
    assert_eq!(stack.connect(six, address(LOCAL, 80)), Err(Error::Unreachable));
    stack.connect(six, at(LOOPBACK, 80)).unwrap();
    stack.run(0);
    let (new, from) = stack.accept(server).unwrap();
    assert_eq!((from.ip, stack.send(new, b"hallo", 0)), (LOOPBACK, Ok(5)));
    stack.run(0);
    assert_eq!(stack.receive(six, &mut [0; 9], false).unwrap().0, 5);
    // Getrennt haben beide Arten ihre eigenen Ports.
    for (family, ip) in [(Family::Six, 0), (Family::Four, V4)] {
        let id = open6(&mut stack, Kind::Datagram, family, Permission::Denied);
        stack.bind(id, at(ip, 90)).unwrap();
    }
    let both = open6(&mut stack, Kind::Datagram, Family::Both, Permission::Denied);
    assert_eq!(stack.bind(both, at(0, 90)), Err(Error::InUse));
    assert_eq!(stack.send_to(both, b"6", at(LOOPBACK, 90), 0), Ok(1));
    assert_eq!(stack.send_to(both, b"4", address(LOCAL, 90), 0), Ok(1));
    assert_eq!(stack.connect(both, at(FAR6, 80)), Err(Error::Unreachable));
}

#[test]
fn names_6() {
    let mut answer = dns::question(7, "www.example.com", true).unwrap();
    assert_eq!(answer[answer.len() - 4..], [0, 28, 0, 1]);
    answer[2] = 0x81;
    answer[7] = 2;
    for ip in [v4(LOCAL), FAR6] {
        answer.extend([0xc0, 12, 0, 28, 0, 1, 0, 0, 0, 9, 0, 16]);
        answer.extend(ip.to_be_bytes());
    }
    assert_eq!(dns::answer(7, "www.example.com", true, &answer), Some(dns::Answer::Found(vec![FAR6])));
    assert_eq!(dns::answer(7, "www.example.com", false, &answer), None);
}

/// Beliebiger Unsinn und halb richtige Nachrichten dürfen nichts umwerfen und keinen Speicher sammeln.
#[test]
fn random_frames_6() {
    let (mut stack, own) = ready();
    let socket = open6(&mut stack, Kind::Datagram, Family::Both, Permission::Allowed);
    let mut now = 2200;
    for _ in 0..200_000 {
        let places = [own, stack.config6().link, ROUTER, RIVAL, NET | u128::from(random() % 4), FAR6, ALL, 0, 1, v4(FAR)];
        let pick = || places[random() as usize % places.len()];
        let (from, to, target) = (pick(), pick(), pick());
        let mut content = match random() % 5 {
            0 => says(random() as u16, NET + (u128::from(random() % 9) << 64), random() >> (random() % 32), random() >> (random() % 32)),
            1 => neighbour(135 + (random() % 2) as u8, target, 1 + (random() % 2) as u8, OTHER),
            _ => (0..random() % 90).map(|_| random() as u8).collect(),
        };
        content.resize(content.len().max(4), 0);
        for _ in 0..random() % 3 {
            let at = random() as usize % content.len();
            content[at] = random() as u8;
        }
        content[2..4].copy_from_slice(&[0; 2]);
        let mut packet = icmp6(from, to, [255, 255, 1, 64][random() as usize % 4], &content);
        if random() % 8 == 0 {
            let at = random() as usize % packet.len();
            packet[at] = random() as u8;
            packet.truncate(random() as usize % 200);
        }
        give(&mut stack, now, [MAC, ALL_MAC][random() as usize % 2], &packet);
        let _ = stack.send_to(socket, b"x", at(target, 9), now);
        if random() % 16 == 0 {
            now += u64::from(random() % 3000);
            assert!(stack.run(now) >= now);
            frames(&mut stack);
        }
        assert!(stack.config6().addresses.len() <= 5);
    }
}
