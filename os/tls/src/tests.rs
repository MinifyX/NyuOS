// SPDX-License-Identifier: GPL-2.0-or-later
//! Spielt Sitzungen mit openssl ab (`pruef/sitzungen.bin`): in Stücken, verfälscht und abgeschnitten
use crate::{fake, wire::Reader, Client, Fault, Roots, Setup, V10, V11, V12, V13};
use std::sync::Arc;

struct Session {
    name: String,
    version: u16,
    now: u64,
    /// Hat sich der Server verabschiedet? Sonst riss die Leitung ab.
    end: Result<(), Fault>,
    roots: Arc<Roots>,
    server: &'static [u8],
    sent: &'static [u8],
    plain: &'static [u8],
}
fn sessions() -> Vec<Session> {
    let (mut rest, mut all) = (&include_bytes!("../pruef/sitzungen.bin")[..], Vec::new());
    let mut part = move || {
        let (length, after) = rest.split_first_chunk()?;
        let (now, later) = after.split_at(u32::from_le_bytes(*length) as usize);
        rest = later;
        Some(now)
    };
    let now = u64::from_le_bytes(part().unwrap().try_into().unwrap());
    while let Some(name) = part() {
        let name = String::from_utf8(name.to_vec()).unwrap();
        let version = match &name[..3] {
            "1.0" => V10,
            "1.1" => V11,
            "1.2" => V12,
            _ => V13,
        };
        let mut next = || part().unwrap();
        all.push(Session { name, version, now, end: if next() == [1] { Ok(()) } else { Err(Fault::Cut) }, roots: Arc::new(Roots::new(next().to_vec())), server: next(), sent: next(), plain: next() });
    }
    all
}
impl Session {
    fn client(&self, old: bool) -> Client {
        fake::restart();
        Client::new("example.test", Setup { random: fake::random, roots: self.roots.clone(), now: self.now, versions: if old { V10 } else { V12 }..=V13, forgive: Vec::new(), protocols: vec![b"http/1.1".to_vec()] }).unwrap()
    }
    /// Füttert in Stücken und fragt, sobald es geht.
    fn play(&self, client: &mut Client, bytes: &[u8], step: usize) -> Result<(), Fault> {
        let mut asked = false;
        for part in bytes.chunks(step) {
            client.feed(part)?;
            if client.is_open() && !asked {
                asked = true;
                client.write(fake::REQUEST)?;
            }
        }
        client.end()
    }
}
/// Für jede Sitzung, alle zugleich
fn each(check: impl Fn(&Session) + Sync) {
    std::thread::scope(|scope| sessions().into_iter().for_each(|one| {
        scope.spawn(|| check(&{ one }));
    }));
}
#[test]
fn replay() {
    let all = sessions();
    assert!(all.len() >= 12);
    for one in &all {
        for step in [1, 7, 1000] {
            let mut client = one.client(one.version < V12);
            assert_eq!(one.play(&mut client, one.server, step), one.end, "{} {step}", one.name);
            assert!(client.incoming() == one.plain && client.details().0 == one.version, "{} {step}", one.name);
            let export = |context: &[u8]| client.export("EXPORTER-test", context, 40).map(|key| key.to_vec());
            assert!(export(b"a").is_some() == (one.version == V13 && one.end.is_ok()) && (one.version != V13 || export(b"a") != export(b"b")) || one.end.is_err());
            // In großen Stücken kommt schon etwas mit, bevor wir fragen können. Dann ist die Reihenfolge eine andere.
            assert!(step == 1000 || client.outgoing() == one.sent, "{} {step}", one.name);
        }
    }
}
#[test]
fn old_ones_are_off() {
    for one in sessions().iter().filter(|one| one.version < V12) {
        let mut client = one.client(false);
        assert_eq!(one.play(&mut client, one.server, 1000), Err(Fault::Version), "{}", one.name);
        assert!(!client.is_open() && client.chain().is_empty());
    }
}
/// Was unterwegs verändert oder abgeschnitten wurde, darf nie als echt durchgehen.
#[test]
fn damaged() {
    each(|one| {
        let step = one.server.len() / 400 + 1;
        for at in (0..one.server.len()).step_by(step) {
            for flip in [1, 0x80] {
                let mut bytes = one.server.to_vec();
                bytes[at] ^= flip;
                let mut client = one.client(one.version < V12);
                let result = one.play(&mut client, &bytes, 4096);
                assert!(one.plain.starts_with(client.incoming()), "{} Byte {at}", one.name);
                assert!(result.is_err() || client.incoming() == one.plain, "{} Byte {at}", one.name);
            }
            let mut client = one.client(one.version < V12);
            assert_eq!(one.play(&mut client, &one.server[..at], 4096), Err(Fault::Cut), "{} bis {at}", one.name);
            assert!(client.incoming().len() <= one.plain.len());
        }
    });
}
/// Ganze Pakete doppelt, vertauscht oder weggelassen
#[test]
fn shuffled() {
    each(|one| {
        let (mut packets, mut rest) = (Vec::new(), one.server);
        while !rest.is_empty() {
            let (now, later) = rest.split_at(5 + usize::from(u16::from_be_bytes([rest[3], rest[4]])));
            packets.push(now);
            rest = later;
        }
        for at in 0..packets.len() {
            // Das leere Umschalten bedeutet in 1.3 nichts und darf deshalb auch fehlen.
            if one.version == V13 && packets[at][0] == 20 {
                continue;
            }
            let (mut twice, mut missing, mut swapped) = (packets.clone(), packets.clone(), packets.clone());
            twice.insert(at, packets[at]);
            missing.remove(at);
            swapped.swap(at, (at + 1) % packets.len());
            for (what, bad) in [("doppelt", twice), ("fehlt", missing), ("vertauscht", swapped)] {
                let mut client = one.client(one.version < V12);
                let result = one.play(&mut client, &bad.concat(), 4096);
                // Hinter dem Abschied zählt nichts mehr.
                assert!(result.is_err() || client.incoming() == one.plain, "{} Paket {at} {what}", one.name);
                assert!(one.plain.starts_with(client.incoming()), "{} Paket {at} {what}", one.name);
            }
        }
    });
}
/// Beliebiger Unsinn, auch mit richtigem Anfang
#[test]
fn noise() {
    let one = &sessions()[0];
    for round in 0..3000 {
        let mut client = one.client(one.version < V12);
        let mut bytes = vec![0; round % 700 + 6];
        (0..round % 5).for_each(|_| fake::random(&mut bytes));
        if round % 2 == 0 {
            let length = bytes.len() - 5;
            bytes[..5].copy_from_slice(&[22, 3, 3, (length >> 8) as u8, length as u8]);
            if length > 4 {
                bytes[5..9].copy_from_slice(&[2, 0, ((length - 4) >> 8) as u8, (length - 4) as u8]);
            }
        }
        let _ = client.feed(&bytes);
        assert!(!client.is_open() && client.incoming().is_empty());
        assert_eq!(client.write(b"geheim"), Err(client.end().err().filter(|fault| *fault != Fault::Cut).unwrap_or(Fault::Closed)));
    }
}
#[test]
fn reading() {
    let mut reader = Reader(&[0, 2, 7, 8, 9]);
    assert_eq!(reader.list(2).unwrap().0, [7, 8]);
    assert!(reader.end().is_err() && reader.take(2).is_err() && reader.number(1) == Ok(9) && reader.end().is_ok());
}

/// Nur was ausdrücklich verziehen ist, zählt nicht. Der Rest bleibt gemeldet.
#[test]
fn forgiving() {
    use zert::Fault::{Expired, Name, Unknown};
    for one in &sessions() {
        let connect = |host: &str, now: u64, forgive: &[zert::Fault]| {
            fake::restart();
            let versions = if one.version < V12 { V10 } else { V12 }..=V13;
            let setup = Setup { random: fake::random, roots: Arc::new(Roots::new(Vec::new())), now, versions, forgive: forgive.to_vec(), protocols: vec![b"http/1.1".to_vec()] };
            let mut client = Client::new(host, setup).unwrap();
            let result = one.play(&mut client, one.server, 1000);
            (result, client.complaints().to_vec())
        };
        let late = one.now + 100 * 365 * 86400;
        assert_eq!(connect("example.test", one.now, &[]), (Err(Fault::Certificate(Unknown)), vec![Unknown]), "{}", one.name);
        assert_eq!(connect("example.test", one.now, &[Expired, Name]).1, [Unknown], "{}", one.name);
        assert_eq!(connect("example.test", late, &[Unknown]), (Err(Fault::Certificate(Expired)), vec![Expired]), "{}", one.name);
        assert_eq!(connect("example.test", late, &[]).1, [Unknown, Expired], "{}", one.name);
        assert_eq!(connect("example.test", one.now, &[Unknown]), (one.end, Vec::new()), "{}", one.name);
    }
}
/// Einzelne Pakete sind genau so lang wie vorhergesagt, und in TLS 1.0 beginnt das große immer an derselben Stelle.
#[test]
fn single() {
    for one in &sessions() {
        let mut client = one.client(one.version < V12);
        for step in one.server.chunks(100) {
            client.feed(step).unwrap();
            if client.is_open() {
                break;
            }
        }
        assert!(client.is_open() && !client.is_closed(), "{}", one.name);
        for size in (0..40).chain([255, 256, 1000, crate::MOST - 1, crate::MOST]) {
            client.outgoing().clear();
            let wanted = size + client.overhead(size);
            client.write_one(&vec![7; size]).unwrap();
            let sent = std::mem::take(client.outgoing());
            let packets = std::iter::successors(Some(&sent[..]), |rest| rest.get(5 + usize::from(u16::from_be_bytes([rest[3], rest[4]]))..).filter(|rest| !rest.is_empty())).count();
            assert_eq!((sent.len(), packets), (wanted, if one.version == V10 { 2 } else { 1 }), "{} {size}", one.name);
            assert!(one.version != V10 || sent[..5] == [23, 3, 1, 0, 32] && sent[37..40] == [23, 3, 1], "{} {size}", one.name);
        }
        assert_eq!(client.write_one(&vec![7; crate::MOST + 1]), Err(Fault::Protocol));
    }
}
/// Ohne Namen gilt kein Zertifikat, außer das ist ausdrücklich verziehen.
#[test]
fn nameless() {
    for one in &sessions() {
        for (forgive, wanted) in [(vec![], Err(Fault::Certificate(zert::Fault::Name))), (vec![zert::Fault::Name], Ok(()))] {
            fake::restart();
            let setup = Setup { random: fake::random, roots: one.roots.clone(), now: one.now, versions: V10..=V13, forgive, protocols: Vec::new() };
            let mut client = Client::new("", setup).unwrap();
            assert!(!client.outgoing().windows(12).any(|part| part == b"example.test"));
            let result = one.play(&mut client, one.server, 1000);
            // Mit einem anderen Hello stimmen die Prüfsummen der Aufnahme nicht mehr. Verzeihen heißt nur, dass es nicht am Namen liegt.
            assert!(if wanted.is_err() { result == wanted || one.version == V13 } else { !matches!(result, Err(Fault::Certificate(_))) }, "{} {result:?}", one.name);
        }
    }
}
/// Ohne 1.3 darf ein Server, der es könnte, trotzdem 1.2 nehmen. Und was nicht erlaubt ist, kommt nicht zustande.
#[test]
fn ranges() {
    for one in &sessions() {
        for versions in [V10..=V11, V12..=V12, V13..=V13, V10..=V13] {
            fake::restart();
            let fits = versions.contains(&one.version);
            let setup = Setup { random: fake::random, roots: one.roots.clone(), now: one.now, versions, forgive: Vec::new(), protocols: vec![b"http/1.1".to_vec()] };
            let result = one.play(&mut Client::new("example.test", setup).unwrap(), one.server, 1000);
            // Passt die Fassung, stimmen die Prüfsummen des Handschlags trotzdem nur bei demselben Hello.
            assert!(fits || result == Err(Fault::Version), "{} {result:?}", one.name);
        }
    }
}
