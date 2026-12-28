// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::{history::*, meter::*};

const NOW: u32 = 425 * 365 * DAY + 3 * HOUR + 39;
const EDITOR: &str = r"C:\Programme\editor.exe";

fn all(history: &History) -> [u64; 2] {
    history.curve(None, 0, u32::MAX, 1)[0]
}
/// Antwort eines Nameservers: `name` hat diese Adresse, über einen Umweg.
pub fn told(name: &[&str], ip: u32) -> Vec<u8> {
    let mut out = vec![0, 7, 0x81, 0x80, 0, 1, 0, 2, 0, 0, 0, 0];
    for part in name {
        out.push(part.len() as u8);
        out.extend(part.as_bytes());
    }
    out.extend([0, 0, 1, 0, 1]);
    out.extend([0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 4, 1, b'x', 0xc0, 12]);
    let at = out.len() as u8 - 4;
    out.extend([0xc0, at, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
    out.extend(ip.to_be_bytes());
    out
}

/// Gezählt wird nur, wer aufgezeichnet wird, je Gegenstelle, und nichts, was den Rechner nicht verlässt.
#[test]
fn counted() {
    let mut stack = stack();
    let id = open(&mut stack, Kind::Datagram, Permission::Allowed);
    let server = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.bind(server, address(LOCAL, 5000)).unwrap();
    stack.send_to(id, b"unbeobachtet", address(FAR, 9), 0).unwrap();
    assert!(stack.meter.take().is_empty());
    stack.meter.watch(1);
    let port = stack.local(id).unwrap().port;
    let name = told(&["WWW", "example", "com"], FAR);
    stack.send_to(id, b"frage", address(GATEWAY, 53), 0).unwrap();
    deliver(&mut stack, 0, GATEWAY, OWN, UDP, &udp(address(GATEWAY, 53), address(OWN, port), &name));
    stack.receive(id, &mut [0; 512], true).unwrap();
    stack.receive(id, &mut [0; 512], false).unwrap();
    stack.send_to(id, b"hallo", address(FAR, 9), 0).unwrap();
    stack.send_to(id, b"du", address(FAR, 10), 0).unwrap();
    stack.send_to(id, b"innen", address(LOCAL, 5000), 0).unwrap();
    stack.run(0);
    let mut moved = stack.meter.take();
    moved.sort_by_key(|one| one.ip);
    let one = |ip, name: &str, moved| Moved { owner: 1, ip: v4(ip), name: name.into(), moved };
    assert_eq!(moved, [one(GATEWAY, "", [name.len() as u64, 5]), one(FAR, "www.example.com", [0, 7])]);
    assert_eq!(stack.passed[&1], [name.len() as u64, 12 + 5 + 5 + 2 + 5]);
    // Die Mengen fangen von vorn an, der Name bleibt.
    stack.send_to(id, b"noch", address(FAR, 9), 0).unwrap();
    assert_eq!(stack.meter.take(), [one(FAR, "www.example.com", [0, 4])]);
    // Aus: Nichts zählt, nichts bleibt.
    stack.send_to(id, b"weg", address(FAR, 9), 0).unwrap();
    stack.meter.unwatch(1);
    stack.send_to(id, b"weg", address(FAR, 9), 0).unwrap();
    assert!(!stack.meter.watches(1) && stack.meter.take().is_empty());
}
/// Einen Namen nennen darf nur der Nameserver.
#[test]
fn names_only_from_servers() {
    let mut stack = stack();
    let id = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.meter.watch(1);
    for from in [address(FAR, 53), address(GATEWAY, 54)] {
        stack.send_to(id, b"frage", from, 0).unwrap();
        let port = stack.local(id).unwrap().port;
        deliver(&mut stack, 0, from.ip as u32, OWN, UDP, &udp(from, address(OWN, port), &told(&["bank", "test"], FAR)));
        stack.receive(id, &mut [0; 512], false).unwrap();
    }
    stack.send_to(id, b"hallo", address(FAR, 9), 0).unwrap();
    assert!(stack.meter.take().iter().all(|one| one.name.is_empty()));
    let good = told(&["a-b", "test"], FAR);
    assert_eq!(dns::told(&good), Some(("a-b.test".into(), vec![v4(FAR)])));
    for bad in [told(&["a b"], FAR), told(&["a\n"], FAR), told(&[], FAR), good[..40].to_vec(), Vec::new()] {
        assert_eq!(dns::told(&bad), None);
    }
    for cut in 0..good.len() {
        let _ = dns::told(&good[..cut]);
    }
}
/// Mehr Gegenstellen, Prozesse und Namen, als Platz haben: Die Mengen stimmen trotzdem.
#[test]
fn meter_limits() {
    let mut meter = Meter::default();
    (1..=2 * MOST_WATCHED as u32).for_each(|owner| meter.watch(owner));
    assert!(meter.watches(MOST_WATCHED as u32) && !meter.watches(MOST_WATCHED as u32 + 1));
    for ip in 0..5000 {
        meter.add(1 + ip as u32 % 2, 1000 + ip, 0, 3);
        meter.add(9999, 1000 + ip, 0, 3);
        meter.learn(1, "x.test", &[1000 + ip]);
    }
    let moved = meter.take();
    assert!(moved.len() <= SLOTS + 2 && moved.iter().filter(|one| !one.name.is_empty()).count() <= MOST_NAMES);
    assert_eq!(moved.iter().map(|one| one.moved[0]).sum::<u64>(), 15_000);
    assert!(moved.iter().any(|one| one.ip == 0) && meter.take().is_empty());
    (1..=2 * MOST_WATCHED as u32).for_each(|owner| meter.unwatch(owner));
    meter.add(1, 5, 0, 3);
    assert!(meter.take().is_empty());
}

/// Älteres wird gröber, die Mengen bleiben, und Tage beginnen um Mitternacht der Ortszeit.
#[test]
fn coarser() {
    let zone = 60;
    let mut history = History { keep: Keep::Year, ..Default::default() };
    for minute in 0..40 * DAY / 7 {
        history.add(NOW - 40 * DAY + 7 * minute, EDITOR, "example.com", v4(FAR), [2, 1]);
        if history.is_full() {
            history.tidy(NOW - 40 * DAY + 7 * minute, zone);
        }
    }
    history.tidy(NOW, zone);
    let count = u64::from(40 * DAY / 7);
    assert_eq!(all(&history), [2 * count, count]);
    assert!(history.cells.len() < 500, "{}", history.cells.len());
    let midnight = NOW - (NOW + 60) % DAY;
    // Heute in Viertelstunden, davor in Stunden, dann in Tagen
    assert!(history.cells.iter().filter(|cell| cell.time >= midnight && cell.time < NOW - 80).all(|cell| cell.time % 15 == 0));
    assert!(history.cells.iter().filter(|cell| cell.time < NOW - 2 * DAY).all(|cell| cell.time % HOUR == 0));
    let days = history.curve(None, midnight - 29 * DAY, DAY, 30);
    assert!(days[..29].iter().all(|day| (205..=206).contains(&day[1])), "{days:?}");
    let again = history.clone();
    history.tidy(NOW, zone);
    assert_eq!(history, again);
    // Aufbewahrung
    history.first(NOW - 20 * DAY, EDITOR, true);
    for (keep, days) in [(Keep::Month, 31), (Keep::Week, 7)] {
        assert!(history.loses(keep, NOW));
        history.keep = keep;
        history.tidy(NOW, zone);
        assert!(!history.loses(keep, NOW));
        assert!(history.cells.iter().all(|cell| cell.time >= NOW - days * DAY) && !history.cells.is_empty());
        assert_eq!(history.firsts.len(), usize::from(keep == Keep::Month));
    }
    // Eine falsche Uhr
    history.add(NOW + DAY, EDITOR, "", 7, [1, 0]);
    history.tidy(NOW, zone);
    assert_eq!(history.cells.last().unwrap().time, NOW);
    history.tidy(5, zone);
    assert!(history.cells.iter().all(|cell| cell.time <= 5));
}
/// Der Platz ist fest. Erst verlieren kleine Gegenstellen ihre Zeile, die Summe bleibt.
#[test]
fn history_limits() {
    let mut history = History::default();
    for at in 0..100_000u32 {
        history.add(NOW - 50 + at / 2000, &format!("{}", at % 90), "", 1 + u128::from(random() % 5000), [1, 0]);
        history.first(NOW, &format!("{at}"), false);
        if history.is_full() {
            history.tidy(NOW, 0);
        }
    }
    history.add(NOW, EDITOR, "groß.test", 1, [1 << 40, 0]);
    history.tidy(NOW, 0);
    assert_eq!(all(&history)[0], 100_000 + (1 << 40));
    assert!(history.cells.len() <= MOST_CELLS && history.programs.len() <= MOST_PROGRAMS && history.peers.len() <= MOST_PEERS && history.firsts.len() == MOST_FIRSTS);
    assert!(history.peers.iter().any(|peer| peer.name == "groß.test"));
    // Nur eine Gegenstelle, aber zu viele Stücke
    let mut long = History { keep: Keep::Year, ..Default::default() };
    for at in 0..60 * 250 {
        long.add(NOW - at % 60, &format!("{}", at / 60), "a", 1, [1, 0]);
    }
    long.tidy(NOW, 0);
    assert!(long.cells.len() <= MOST_CELLS);
    assert!(history.write().len() < 300_000, "{}", history.write().len());
}
#[test]
fn sums() {
    let mut history = History::default();
    history.add(NOW - 90, EDITOR, "a.test", 1, [100, 0]);
    history.add(NOW, EDITOR, "a.test", 2, [1, 2]);
    history.add(NOW, EDITOR, "", 3, [5, 5]);
    history.add(NOW, "b", "a.test", 1, [50, 0]);
    let names = |all: Vec<(u16, [u64; 2])>, of: &dyn Fn(usize) -> String| all.iter().map(|one| (of(one.0.into()), one.1)).collect::<Vec<_>>();
    assert_eq!(names(history.by_program(NOW), &|at| history.programs[at].clone()), [("b".into(), [50, 0]), (EDITOR.into(), [6, 7])]);
    let editor = history.by_program(0)[0].0;
    assert_eq!(names(history.by_peer(editor, 0), &|at| format!("{} {}", history.peers[at].name, history.peers[at].ip)), [("a.test 1".into(), [101, 2]), (" 3".into(), [5, 5])]);
    assert_eq!(history.curve(Some(editor), NOW - 90, 45, 3), [[100, 0], [0, 0], [6, 7]]);
    history.on = false;
    history.clear();
    assert_eq!(history, History { on: false, ..Default::default() });
}
#[test]
fn saved() {
    let mut history = History { on: false, keep: Keep::Week, ..Default::default() };
    history.add(NOW, EDITOR, "example.com", v4(FAR), [u64::MAX, 300]);
    history.add(NOW, r"C:\Büro.exe", "", 1 << 127, [0, 1]);
    history.first(NOW, EDITOR, true);
    let bytes = history.write();
    assert_eq!(History::read(&bytes), Some(history));
    // Beschädigt oder abgeschnitten: kein Absturz, keine Stelle außerhalb
    for cut in 0..bytes.len() {
        assert_eq!(History::read(&bytes[..cut]), None);
        for value in [0, 1, 0x7f, 0x80, 0xff, random() as u8] {
            let mut bad = bytes.clone();
            bad[cut] = value;
            if let Some(mut read) = History::read(&bad) {
                read.tidy(NOW, 0);
                read.by_program(0);
            }
        }
    }
}
/// Was das Zählen kostet: `cargo test --release -- --ignored --nocapture cost`
#[test]
#[ignore]
fn cost() {
    const ROUNDS: u64 = 2_000_000;
    let mut stack = stack();
    let id = open(&mut stack, Kind::Datagram, Permission::Allowed);
    stack.bind(id, address(0, 5000)).unwrap();
    let time = |what: &str, stack: &mut Stack| {
        let from = std::time::Instant::now();
        for at in 0..ROUNDS {
            stack.send_to(id, &[0; 1400], address(FAR, 9), 0).unwrap();
            if at % 64 == 0 {
                frames(stack);
            }
        }
        println!("{what}: {} ns je Paket", from.elapsed().as_nanos() as u64 / ROUNDS);
    };
    for _ in 0..3 {
        time("aus", &mut stack);
        (1..=20).for_each(|owner| stack.meter.watch(owner));
        time("an", &mut stack);
        (1..=20).for_each(|owner| stack.meter.unwatch(owner));
    }
    let mut meter = Meter::default();
    (1..=20).for_each(|owner| meter.watch(owner));
    let from = std::time::Instant::now();
    (0..100 * ROUNDS).for_each(|at| meter.add(1 + at as u32 % 20, u128::from(at % 7), 0, std::hint::black_box(3)));
    println!("nur zählen: {:.1} ns", from.elapsed().as_nanos() as f64 / (100 * ROUNDS) as f64);
    std::hint::black_box(meter.take());
}
