// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel holen, fragen, antworten, und alles davon kaputt
use crate::*;
use netz::ntp::question;

#[test]
fn whole_exchange() {
    let record = |kind: u16, body: &[u8]| [&kind.to_be_bytes()[..], &(body.len() as u16).to_be_bytes(), body].concat();
    let cookies: Vec<Vec<u8>> = (0..8u8).map(|i| vec![i; 100]).collect();
    let good = |extra: &[u8]| {
        let all: Vec<u8> = cookies.iter().flat_map(|cookie| record(5, cookie)).collect();
        [&record(0x8001, &[0, 0])[..], &record(0x8004, &[0, 15]), extra, &all, &record(0x8000, &[])].concat()
    };
    let fresh = |bytes: &[u8]| read_answer(bytes).unwrap();
    let whole = good(&[record(0x8006, b"zeit.test."), record(0x8007, &[1, 0]), record(0x4000, b"egal")].concat());
    let mut deal = fresh(&whole).unwrap();
    assert_eq!((&deal.server[..], deal.port, &deal.cookies), ("zeit.test", 256, &cookies));
    assert!((0..whole.len()).all(|end| read_answer(&whole[..end]).is_none()));
    // Fehler, Warnung, Unbekanntes mit Pflicht, falsches Verfahren, falscher Name, keine Marken
    for bad in [record(0x8002, &[0, 1]), record(0x8003, &[0, 0]), record(0xc000, &[]), record(0x8004, &[0, 30]), record(6, b"a b"), record(6, b"\xff"), record(7, &[0, 0])] {
        assert!(fresh(&good(&bad)).is_none(), "{bad:x?}");
    }
    assert!(fresh(&[&record(0x8001, &[0, 0])[..], &record(0x8004, &[0, 15]), &record(0x8000, &[])].concat()).is_none());
    assert!(matches!(read_answer(&vec![0x40; MOST_ANSWER]), Some(None)));

    // Durch die Leitung zum Kernel. Halbes und Falsches fällt weg.
    deal.keys = [Secret::new(&[1; 32]), Secret::new(&[2; 32])];
    let sent = [write_report(3, &Report::Time), write_report(1, &Report::Deal(deal.clone()))].concat();
    let reports = read_reports(&sent);
    assert!(matches!(&reports[..], [(3, Report::Time), (1, Report::Deal(same))] if same.server == deal.server && same.port == 256 && same.cookies == deal.cookies && same.keys[1][..] == [2; 32]));
    assert!((4..sent.len()).all(|end| read_reports(&sent[..end]).len() == 1));

    // Der Server: prüft die Frage und antwortet mit neuen Marken.
    let dice = Dice { number: 77, unique: [9; 32], nonce: [8; 16] };
    let field = |kind: u16, body: &[u8]| [&kind.to_be_bytes()[..], &(body.len() as u16 + 4).to_be_bytes(), body].concat();
    let reply = |first: &[u8], fields: &[Vec<u8>], key: u8, inside: &[u8]| {
        let mut out = [first, &fields.concat()].concat();
        let mut inside = inside.to_vec();
        let sum = Siv::new(&[key; 32]).seal(&[&out, &[5; 16]], &mut inside);
        out.extend(field(0x404, &[&[0, 16], &(16 + inside.len() as u16).to_be_bytes()[..], &[5; 16], &sum, &inside].concat()));
        out
    };
    let mut time = [0u8; 48];
    (time[0], time[1]) = (0x24, 1);
    time[24..32].copy_from_slice(&77u64.to_be_bytes());
    (time[32], time[40]) = (0xf0, 0xf0);
    let unique = field(0x104, &[9; 32]);
    let new = field(0x204, &[42; 100]);

    for left in (0..8).rev() {
        let asked = deal.question(&dice).unwrap();
        assert!(asked.len() <= 1200 && deal.cookies.len() == left);
        let head = asked.len() - 40;
        assert_eq!(asked[..48], question(77));
        assert_eq!((&asked[48..84], &asked[84..88]), (&unique[..], &[2, 4, 0, 104][..]));
        assert_eq!((head - 84) / 104, (8 - left).min(9));
        assert_eq!(asked[head..head + 8], [4, 4, 0, 40, 0, 16, 0, 16]);
        assert!(Siv::new(&[1; 32]).open(&[&asked[..head], &[8; 16]], &mut [], asked[head + 24..].try_into().unwrap()));
    }
    assert!(deal.question(&dice).is_none());

    let right = reply(&time, &[unique.clone()], 2, &[new.clone(), new.clone()].concat());
    assert!(matches!(deal.answer(&dice, &right), Some(Answer::Time(..))) && deal.cookies == [[42; 100]; 2]);
    // Jedes Bit zählt.
    for bit in 0..8 * right.len() {
        let mut bad = right.clone();
        bad[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(deal.answer(&dice, &bad), None, "{bit}");
    }
    // Ohne Unterschrift, mit fremdem Schlüssel, zu einer anderen Frage
    for bad in [time.to_vec(), [&time[..], &unique].concat(), reply(&time, &[unique.clone()], 1, &new), reply(&time, &[field(0x104, &[3; 32])], 2, &new), reply(&time, &[], 2, &new)] {
        assert_eq!(deal.answer(&dice, &bad), None);
    }
    assert_eq!(deal.cookies.len(), 2);
    // „Deine Marken kenne ich nicht“ zählt nur zu unserer Frage.
    let mut stale = time;
    stale[1] = 0;
    stale[12..16].copy_from_slice(b"NTSN");
    assert_eq!(deal.answer(&dice, &stale), None);
    assert_eq!(deal.answer(&dice, &[&stale[..], &unique].concat()), Some(Answer::Refused));
    assert!(deal.cookies.is_empty());
    // Zufälliges bringt nichts zum Absturz.
    let mut seed = 12u64;
    let mut random = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    for _ in 0..50_000 {
        for whole in [&whole, &sent, &right] {
            let mut bytes = whole.clone();
            for _ in 0..1 + random() % 4 {
                let at = random() % bytes.len();
                bytes[at] = random() as u8;
            }
            bytes.truncate(random() % (2 * bytes.len()));
            let _ = (read_answer(&bytes), read_reports(&bytes), deal.answer(&dice, &bytes));
        }
    }
}
