// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie sich der PC in fremden und in eigenen Netzen zeigt
use super::*;
use crate::{identity::*, watch::Sign};

const REAL: Mac = [0x52, 0x54, 0, 0x12, 0x34, 0x56];
const DRAWN: Mac = [0x4e, 1, 2, 3, 4, 5];

/// Alles, was an Rahmen herauskommt: Absender, Art, Inhalt
fn sent(stack: &mut Stack) -> Vec<(Mac, u16, Vec<u8>)> {
    frames(stack).iter().map(|bytes| read_frame(bytes).map(|(_, from, kind, content)| (from, kind, content.to_vec())).unwrap()).collect()
}
/// Die Nachrichten an den DHCP-Server: Art, Adresse der Karte, Name, und die ganze
fn asked(all: &[(Mac, u16, Vec<u8>)]) -> Vec<(u8, Mac, Option<String>, Vec<u8>)> {
    all.iter().filter(|sent| sent.1 == IPV4).filter_map(|sent| {
        let packet = read_ip(&sent.2)?;
        let (68, 67, data) = read_udp(&packet)? else { return None };
        let (mut at, mut kind, mut name) = (240, 0, None);
        while data[at] != 255 {
            let value = &data[at + 2..at + 2 + usize::from(data[at + 1])];
            match data[at] {
                53 => kind = value[0],
                12 => name = Some(String::from_utf8(value.to_vec()).unwrap()),
                _ => {}
            }
            at += 2 + value.len();
        }
        Some((kind, data[28..34].try_into().unwrap(), name, data.to_vec()))
    }).collect()
}
fn answer(stack: &mut Stack, now: u64, kind: u8, ask: &[u8]) {
    let mut out = vec![0; 240];
    out[..4].copy_from_slice(&[2, 1, 6, 0]);
    out[4..8].copy_from_slice(&ask[4..8]);
    out[16..20].copy_from_slice(&OWN.to_be_bytes());
    out[28..34].copy_from_slice(&ask[28..34]);
    out[236..].copy_from_slice(&0x6382_5363u32.to_be_bytes());
    out.extend([53, 1, kind]);
    for (option, value) in [(1, 0xffff_ff00), (3, GATEWAY), (6, GATEWAY), (51, 1000), (54, GATEWAY)] {
        out.extend([option, 4]);
        out.extend(value.to_be_bytes());
    }
    out.push(255);
    let udp = udp(address(GATEWAY, 67), address(u32::MAX, 68), &out);
    stack.receive_frame(now, &frame(EVERYONE, OTHER, IPV4, &ip(GATEWAY, u32::MAX, UDP, 1, &udp)));
}
/// Holt eine Adresse und liefert, was der Server dabei erfahren hat.
fn lease(stack: &mut Stack, now: u64) -> Vec<(u8, Mac, Option<String>, Vec<u8>)> {
    stack.run(now);
    let first = asked(&sent(stack));
    answer(stack, now, 2, &first[0].3);
    stack.run(now);
    let second = asked(&sent(stack));
    answer(stack, now, 5, &second[0].3);
    assert!(stack.config.is_some() && (first[0].0, second[0].0) == (1, 3));
    [first, second].concat()
}
fn known(mac: Mac, named: bool) -> Vec<Known> {
    vec![Known { gateway: GATEWAY, router: OTHER, mac, named }]
}
fn says(stack: &mut Stack, now: u64, router: Mac, to: Mac) {
    stack.receive_frame(now, &frame(to, router, ARP, &arp(&Arp { asks: false, from: (router, GATEWAY), to: (to, 0) })));
}

/// In einem fremden Netz erfährt niemand die echte Adresse oder den Namen. Wird es privat, beginnt alles mit der echten von vorn.
#[test]
fn unknown_network() {
    let mut stack = Stack::new(REAL, random, false);
    stack.called = "Wohnzimmer".into();
    stack.connect_line(DRAWN, Vec::new(), 0);
    let told = lease(&mut stack, 0);
    assert!(told.iter().all(|told| told.1 == DRAWN && told.2.is_none()));
    for now in 0..5000 {
        stack.run(now);
        assert!(sent(&mut stack).iter().all(|sent| sent.0 == DRAWN && !sent.2.windows(6).any(|part| part == REAL) && !sent.2.windows(10).any(|part| part == b"Wohnzimmer")));
    }
    let id = open(&mut stack, Kind::Stream, Permission::Allowed);
    stack.connect(id, address(FAR, 80)).unwrap();
    // Derselbe Auftritt noch einmal ändert nichts.
    let config = stack.config;
    stack.show_as(DRAWN, None, 5000);
    assert!(stack.config == config && stack.error(id) == Ok(None));
    stack.show_as(REAL, Some("Wohnzimmer".into()), 5000);
    assert!(stack.config.is_none() && stack.error(id) == Ok(Some(Error::Unreachable)) && stack.mac() == REAL && stack.is_named());
    let told = lease(&mut stack, 5001);
    assert!(told.iter().all(|told| told.1 == REAL && told.2.as_deref() == Some("Wohnzimmer")));
    // Was noch an die alte Adresse geht, ist nicht mehr für ihn.
    let before = stack.refused;
    stack.receive_frame(5002, &frame(DRAWN, OTHER, IPV4, &ip(GATEWAY, OWN, 1, 1, &[8, 0, 0xf7, 0xff, 0, 0, 0, 0])));
    assert_eq!(stack.refused, before);
    // Ein neuer Name kommt gleich beim Server an, ohne dass Verbindungen enden. Soll er weg, erfährt der Server beim nächsten Mal keinen mehr.
    for name in [Some("Laptop"), None] {
        stack.show_as(REAL, name.map(String::from), 6000);
        assert!(stack.config.is_some());
        stack.run(6000);
        // Verlängert wird beim Server selbst, dafür fragt der PC erst nach dessen Adresse.
        stack.receive_frame(6000, &frame(REAL, OTHER, ARP, &arp(&Arp { asks: false, from: (OTHER, GATEWAY), to: (REAL, OWN) })));
        let told = asked(&sent(&mut stack));
        assert!(told.len() == 1 && told[0].0 == 3 && told[0].2.as_deref() == name, "{name:?}");
        answer(&mut stack, 6001, 5, &told[0].3);
    }
}
/// Einen bekannten Router erkennt er, bevor er sich eine Adresse holt, und zeigt sich gleich so wie zuletzt.
#[test]
fn known_network() {
    let mut stack = Stack::new(REAL, random, false);
    stack.called = "Wohnzimmer".into();
    let fresh = [0x4e, 9, 9, 9, 9, 9];
    stack.connect_line(fresh, known(REAL, true), 0);
    assert!(stack.run(0) <= 250);
    // Gefragt wird mit der zufälligen Adresse und ohne eigene IP-Adresse. Sonst geht noch nichts hinaus.
    let all = sent(&mut stack);
    let question = read_arp(&all[0].2).unwrap();
    assert!(all.len() == 1 && all[0].0 == fresh && question.asks && question.from == (fresh, 0) && question.to.1 == GATEWAY);
    // Ein anderer Router unter derselben Adresse zählt nicht, und eine Antwort an jemand anderen auch nicht.
    says(&mut stack, 1, [2, 0, 0, 0, 0, 9], fresh);
    stack.receive_frame(1, &frame(fresh, OTHER, ARP, &arp(&Arp { asks: false, from: (OTHER, GATEWAY), to: (DRAWN, 0) })));
    assert_eq!(stack.mac(), fresh);
    says(&mut stack, 2, OTHER, fresh);
    assert!(stack.mac() == REAL && stack.is_named());
    let told = lease(&mut stack, 2);
    assert!(told.iter().all(|told| told.1 == REAL && told.2.as_deref() == Some("Wohnzimmer")));

    // Bekannt, aber öffentlich: wieder dieselbe zufällige wie vorhin, und kein Name
    stack.set_line(false, 10_000);
    stack.connect_line(fresh, known(DRAWN, false), 10_000);
    assert!(stack.mac() == fresh && !stack.is_named());
    stack.run(10_000);
    says(&mut stack, 10_001, OTHER, fresh);
    let told = lease(&mut stack, 10_001);
    assert!(told.iter().all(|told| told.1 == DRAWN && told.2.is_none()));

    // Woanders antwortet niemand. Dreimal wird gefragt, dann geht es als Fremder weiter.
    stack.set_line(false, 20_000);
    frames(&mut stack);
    stack.connect_line(fresh, known(REAL, true), 20_000);
    let (mut questions, mut now) = (0, 20_000);
    while now < 20_750 {
        let next = stack.run(now);
        let all = sent(&mut stack);
        assert!(all.iter().all(|sent| sent.0 == fresh && sent.1 == ARP) && next > now);
        questions += all.len();
        now = next;
    }
    assert_eq!((questions, now), (3, 20_750));
    let told = lease(&mut stack, now);
    assert!(told.iter().all(|told| told.1 == fresh && told.2.is_none()));
    // Und danach nützt die richtige Antwort nichts mehr.
    says(&mut stack, now + 1, OTHER, fresh);
    assert_eq!(stack.mac(), fresh);
}
/// Eine von Hand eingetragene Adresse bleibt, egal wie sich der PC zeigt.
#[test]
fn keeps_own_address() {
    let manual = Manual { config: Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [GATEWAY, 0] }, here: false };
    let mut stack = Stack::new(REAL, random, false);
    stack.set_manual(Some(manual), false, 0).unwrap();
    stack.connect_line(DRAWN, known(REAL, true), 0);
    assert!(stack.config.is_none(), "noch nicht entschieden");
    stack.run(0);
    says(&mut stack, 1, OTHER, DRAWN);
    assert!(stack.config == Some(manual.config) && stack.mac() == REAL);
    stack.show_as(DRAWN, None, 5);
    assert!(stack.config == Some(manual.config) && stack.manual() == Some(manual));
    frames(&mut stack);
    stack.place(6);
    assert!(sent(&mut stack).iter().all(|sent| sent.0 == DRAWN));
}

#[test]
fn remembers_networks() {
    for number in [0, 1, u64::MAX, 0x0302_0100_ffff_ffff] {
        let mac = random_mac(number);
        assert!(mac[0] & 3 == 2, "{mac:x?}");
    }
    let (home, cafe, work) = ([4, 0, 0, 0, 0, 1], [4, 0, 0, 0, 0, 2], [4, 0, 0, 0, 0, 3]);
    let is_home = |router: Mac| router == home;
    let mac = |last| [0x4e, 0, 0, 0, 0, last];
    let mut all = Identities::default();
    // Der erste Besuch nimmt die Adresse, mit der er gekommen ist. Am selben Tag bleibt sie, am nächsten ist es eine andere.
    assert_eq!(all.arrive(cafe, GATEWAY, 7, mac(1)), mac(1));
    assert_eq!(all.arrive(home, GATEWAY, 7, mac(2)), mac(2));
    assert_eq!(all.arrive(cafe, GATEWAY, 7, mac(3)), mac(1));
    assert_eq!(all.known(7, REAL, is_home), [Known { gateway: GATEWAY, router: cafe, mac: mac(1), named: false }, Known { gateway: GATEWAY, router: home, mac: REAL, named: true }]);
    // Am nächsten Tag verrät er dem Café nicht einmal, dass er es kennt.
    assert_eq!(all.known(8, REAL, is_home), [Known { gateway: GATEWAY, router: home, mac: REAL, named: true }]);
    assert_eq!(all.arrive(cafe, 0, 8, mac(4)), mac(4));
    assert_eq!(all.find(cafe).unwrap().gateway, GATEWAY);
    assert_eq!([all.rename(cafe, [GATEWAY, 0]), all.rename(cafe, [GATEWAY, 0]), all.rename(cafe, [FAR, 0]), all.rename(work, [FAR, 0])], [Some([0; 2]), None, Some([GATEWAY, 0]), None]);
    // Die eigene Wahl geht vor, dann die für alle, dann die Art des Netzes.
    let choose = |all: &mut Identities, router, choice| all.entries.iter_mut().find(|entry| entry.router == router).unwrap().choice = choice;
    assert!(all.is_real(home, true) && !all.is_real(cafe, false) && !all.is_real(work, false));
    all.all = Choice::Real;
    choose(&mut all, home, Choice::Random);
    assert!(!all.is_real(home, true) && all.is_real(cafe, false) && all.is_real(work, false));
    // Mit echter Adresse in einem fremden Netz nennt er seinen Namen trotzdem nicht, und mit zufälliger im eigenen auch nicht.
    assert!(all.known(8, REAL, is_home).iter().all(|known| !known.named));
    all.all = Choice::Random;
    assert!(!all.is_real(work, true));
    assert_eq!(Identities::read(&all.write()), all);
    assert_eq!(Identities::default().write(), "NyuOS Netzadressen 1\nalle automatisch\n");
    for last in 0..=255 {
        all.arrive([6, 0, 0, 0, 1, last], GATEWAY, 8, mac(last));
    }
    assert!(all.entries.len() == MOST && all.find(home).is_some() && all.find(cafe).is_none() && all.known(8, REAL, is_home).len() == MOST_ASKED);
    // Unverständliches zählt nicht, auch keine Adresse, die jemandem gehören könnte.
    let good = "040000000001 192.0.2.1 echt 5 4e0000000001 9.9.9.9 0.0.0.0";
    let read = |line: &str| Identities::read(&format!("NyuOS Netzadressen 1\n{line}\n")).entries.len();
    assert_eq!(read(good), 1);
    for bad in ["alle", "alle echt ", &good[1..], "040000000001 192.0.2.1 echt 5 4e000000000x 9.9.9.9 0.0.0.0", "040000000001 192.0.2.1 echt 5 4d0000000001 9.9.9.9 0.0.0.0", "040000000001 192.0.2 echt 5 4e0000000001 9.9.9.9 0.0.0.0",
        "040000000001 192.0.2.1 falsch 5 4e0000000001 9.9.9.9 0.0.0.0", "040000000001 192.0.2.1 echt -5 4e0000000001 9.9.9.9 0.0.0.0", "040000000001 192.0.2.1 echt 5 4e0000000001 9.9.9.9", "040000000001 192.0.2.1 echt 5 4e0000000001 9.9.9.9 0.0.0.0 6"] {
        assert_eq!(read(bad), 0, "{bad}");
    }
    assert_eq!(Identities::read(good), Identities::default());
}

/// Jemand gibt sich als Router aus. Das fällt auf, auch wenn er nur ungefragt behauptet, es zu sein.
#[test]
fn notices_other_router() {
    let mut stack = Stack::new(REAL, random, true);
    stack.set_config(Some(Config { ip: OWN, mask: 0xffff_ff00, gateway: GATEWAY, names: [GATEWAY, 0] }));
    let claim = |stack: &mut Stack, now: u64, mac: Mac| {
        stack.receive_frame(now, &frame(REAL, mac, ARP, &arp(&Arp { asks: false, from: (mac, GATEWAY), to: (REAL, OWN) })));
    };
    let evil = [2, 6, 6, 6, 6, 6];
    claim(&mut stack, 0, OTHER);
    claim(&mut stack, 1, OTHER);
    // Der eigene Nachbar mit einer anderen Adresse ist nicht der Router.
    stack.receive_frame(1, &frame(REAL, evil, ARP, &arp(&Arp { asks: false, from: (evil, OWN + 1), to: (REAL, OWN) })));
    stack.run(1);
    assert!(!stack.watch.has_signs());
    frames(&mut stack);
    claim(&mut stack, 2, evil);
    stack.run(2);
    let asks = sent(&mut stack).iter().filter(|sent| sent.1 == ARP).filter_map(|sent| read_arp(&sent.2)).filter(|arp| arp.asks && arp.to.1 == GATEWAY).count();
    assert_eq!(asks, 1, "fragt nicht nach");
    claim(&mut stack, 3, OTHER);
    claim(&mut stack, 1003, evil);
    assert_eq!(stack.watch.take(), [Sign::TwoRouters { ip: v4(GATEWAY), known: OTHER, other: evil }]);
    // Getrennt beginnt alles von vorn.
    claim(&mut stack, 1004, OTHER);
    stack.set_line(false, 1005);
    assert!(!stack.watch.has_signs() && stack.watch.deadline() == u64::MAX);
}
/// Ein zweiter Server, der Adressen verteilt
#[test]
fn notices_second_server() {
    let evil = GATEWAY + 5;
    let offer = |ask: &[u8], kind: u8, server: u32, gateway: u32, name: u32, proxy: &[u8]| {
        let mut out = vec![0; 240];
        out[..4].copy_from_slice(&[2, 1, 6, 0]);
        out[4..8].copy_from_slice(&ask[4..8]);
        out[16..20].copy_from_slice(&OWN.to_be_bytes());
        out[28..34].copy_from_slice(&ask[28..34]);
        out[236..].copy_from_slice(&0x6382_5363u32.to_be_bytes());
        out.extend([53, 1, kind]);
        for (option, value) in [(1, 0xffff_ff00), (3, gateway), (6, name), (51, 1000), (54, server)] {
            out.extend([option, 4]);
            out.extend(value.to_be_bytes());
        }
        out.extend([252, proxy.len() as u8]);
        out.extend(proxy);
        out.push(255);
        frame(EVERYONE, OTHER, IPV4, &ip(server, u32::MAX, UDP, 1, &udp(address(server, 67), address(u32::MAX, 68), &out)))
    };
    let found = |gateway, name, proxy: &[u8], late: bool| {
        let mut stack = Stack::new(REAL, random, true);
        stack.run(0);
        let first = asked(&sent(&mut stack));
        stack.receive_frame(1, &offer(&first[0].3, 2, GATEWAY, GATEWAY, GATEWAY, proxy));
        if !late {
            stack.receive_frame(2, &offer(&first[0].3, 2, evil, gateway, name, b""));
        }
        stack.run(2);
        let second = asked(&sent(&mut stack));
        stack.receive_frame(3, &offer(&second[0].3, 5, GATEWAY, GATEWAY, GATEWAY, proxy));
        if late {
            stack.receive_frame(4, &offer(&second[0].3, 2, evil, gateway, name, b""));
        }
        assert_eq!(stack.config.unwrap().gateway, GATEWAY);
        stack.watch.take()
    };
    for late in [false, true] {
        assert_eq!(found(evil, evil, b"", late), [Sign::TwoServers { server: GATEWAY, other: evil, router: true }]);
        // Derselbe Router, nur ein eigener Nameserver: So steht ein Pi-hole neben dem Router. Zu Hause zählt das nicht.
        let own = found(GATEWAY, evil, b"", late);
        assert_eq!(own, [Sign::TwoServers { server: GATEWAY, other: evil, router: false }]);
        assert!(!own[0].counts(true));
        assert!(found(GATEWAY, GATEWAY, b"", late).is_empty() && found(0, 0, b"", late).is_empty());
    }
    assert_eq!(found(GATEWAY, GATEWAY, b"http://192.0.2.9/wpad.dat\0", false), [Sign::Proxy("http://192.0.2.9/wpad.dat".into())]);
    assert!([&b"\n"[..], b"", b"file:///c:/x", b"\xff"].iter().all(|proxy| found(GATEWAY, GATEWAY, proxy, false).is_empty()));
}
