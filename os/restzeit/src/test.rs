// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::vec;

const MB: u64 = 1 << 20;
/// Spielt einen Auftrag ab: Dateigrößen und wie das Laufwerk gerade ist (Millisekunden je Datei, MB/s). Gibt je 100 ms Zeit, Anteil und Restzeit zurück,
/// dazu, was „Rest durch bisheriges Tempo“ gesagt hätte.
fn play(sizes: &[u64], known: Option<Price>, disk: impl Fn(u64) -> (f64, f64)) -> (Estimate, f64, Vec<(f64, u64, Option<Time>, f64)>) {
    let all = Amount { files: sizes.len() as u64, bytes: sizes.iter().sum() };
    let (mut estimate, mut time, mut done, mut shown, mut next) = (Estimate::new(known), 0.0, Amount::default(), Vec::new(), 0.0);
    // Unruhe, die jedes Mal dieselbe ist
    let mut seed = 7u32;
    for &size in sizes {
        let mut left = size;
        loop {
            let part = left.min(MB);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let jitter = 0.7 + f64::from(seed >> 16) / 65536.0 * 0.6;
            let (file, speed) = disk(done.bytes);
            time += jitter * (if left == size { file } else { 0.0 } + part as f64 * 1000.0 / (speed * MB as f64));
            done.bytes += part;
            left -= part;
            if left == 0 {
                done.files += 1;
            }
            estimate.see(time as u64, done, all);
            if time >= next {
                next = time + 100.0;
                shown.push((time, estimate.share(1000), estimate.time(time as u64), time * (all.bytes - done.bytes) as f64 / done.bytes.max(1) as f64));
            }
            if left == 0 {
                break;
            }
        }
    }
    (estimate, time, shown)
}
/// Mittlerer Fehler in Prozent der Gesamtdauer: unsere Zeit und die übliche Rechnung
fn wrong(end: f64, shown: &[(f64, u64, Option<Time>, f64)]) -> (f64, f64) {
    let seen: Vec<_> = shown.iter().filter(|one| one.0 > end * 0.1).filter_map(|one| one.2.map(|time| ((time.low + time.high) as f64 / 2.0, one.3, end - one.0))).collect();
    let mean = |part: &dyn Fn(&(f64, f64, f64)) -> f64| seen.iter().map(|one| (part(one) - one.2).abs()).sum::<f64>() / seen.len() as f64 / end * 100.0;
    (mean(&|one| one.0), mean(&|one| one.1))
}
fn loads() -> [(&'static str, Vec<u64>); 6] {
    let small: Vec<u64> = (0..12000u64).map(|i| 2000 + i * 7919 % 38000).collect();
    let big = vec![1500 * MB; 2];
    let mixed = (0..6060u64).map(|i| if i % 101 == 0 { (1 + i * 31 % 59) * MB } else { 2000 + i * 7919 % 38000 }).collect();
    [("viele kleine", small.clone()), ("zwei große", big.clone()), ("klein, dann groß", [&small[..], &big].concat()), ("groß, dann klein", [&big[..], &small].concat()), ("bunt gemischt", mixed),
        ("mittelgroße", (0..400u64).map(|i| (1 + i * 7 % 11) * MB).collect())]
}

#[test]
fn closer_than_the_usual_way() {
    let known = Price { file: 0.9, byte: 1000.0 / (140.0 * MB as f64) };
    for (name, sizes) in loads() {
        for (label, known) in [("fremd", None), ("bekannt", Some(known))] {
            let (_, end, shown) = play(&sizes, known, |_| (1.0, 150.0));
            let (ours, usual) = wrong(end, &shown);
            std::println!("{name}, {label}: {:.0} s, {ours:.1} % gegen {usual:.1} %", end / 1000.0);
            assert!(ours < usual.max(6.0) + 1.0, "{name}, {label}: {ours} gegen {usual}");
            if label == "bekannt" {
                assert!(ours < 10.0, "{name}: {ours}");
            }
        }
    }
}
#[test]
fn the_bar_never_goes_back() {
    for (name, sizes) in loads() {
        // Nach einem Gigabyte ist der Zwischenspeicher voll.
        let (estimate, _, shown) = play(&sizes, None, |bytes| if bytes < 1000 * MB { (1.0, 180.0) } else { (2.0, 45.0) });
        assert!(shown.windows(2).all(|two| two[0].1 <= two[1].1), "{name}");
        assert_eq!(estimate.share(1000), 1000, "{name}");
        assert!(shown[..shown.len() * 9 / 10].iter().all(|one| one.1 < 1000), "{name}: zu früh voll");
        assert!(estimate.pieces().len() <= PIECES);
        assert_eq!(estimate.pieces().iter().map(|piece| piece.done.bytes).sum::<u64>(), sizes.iter().sum::<u64>(), "{name}");
    }
}
#[test]
fn a_full_buffer_is_noticed_once() {
    let (_, end, shown) = play(&[4000 * MB], None, |bytes| if bytes < 1000 * MB { (1.0, 180.0) } else { (1.0, 45.0) });
    let mut longer = 0;
    for two in shown.windows(2) {
        if let (Some(a), Some(b)) = (two[0].2, two[1].2) {
            longer += u32::from(b.high > a.high + 5000);
        }
    }
    assert!((1..=8).contains(&longer), "{longer} Sprünge in {end} ms");
    let mut estimate = Estimate::new(None);
    for second in 1..40 {
        let bytes = if second < 10 { second * 180 } else { 1620 + (second - 10) * 45 };
        estimate.see(second * 1000, Amount { files: 0, bytes: bytes * MB }, Amount { files: 1, bytes: 9000 * MB });
        assert!(!estimate.slower() || second > 10);
    }
    assert!(estimate.slower());
}
/// So war es in NyuOS selbst: Ein Film, dann viele kleine Dateien, und die gehen erst schnell und dann zehnmal so langsam.
#[test]
fn small_files_get_slower() {
    let sizes: Vec<u64> = std::iter::once(80 * MB).chain((0..600).map(|_| 6)).collect();
    let count = std::cell::Cell::new(0);
    let (_, end, shown) = play(&sizes, None, |_| {
        count.set(count.get() + 1);
        (if count.get() < 260 { 4.0 } else { 50.0 }, 400.0)
    });
    let at = |time: f64| shown.iter().find(|one| one.0 >= time).unwrap();
    assert!(at(end - 8000.0).2.unwrap().high > 4000, "{:?}", at(end - 8000.0));
    assert!(at(end / 2.0).1 < 850, "{:?}", at(end / 2.0));
    assert!(at(end - 1500.0).1 < 995, "{:?}", at(end - 1500.0));
}
#[test]
fn words() {
    let one = |time| Time { low: time, high: time }.text();
    assert_eq!(one(4000), "Gleich fertig");
    assert_eq!(one(31_000), "Noch etwa 40 Sekunden");
    assert_eq!(one(60_000), "Noch etwa 1 Minute");
    assert_eq!(one(170_000), "Noch etwa 3 Minuten");
    assert_eq!(one(5_000_000), "Noch etwa 2 Stunden");
    assert_eq!(Time { low: 110_000, high: 290_000 }.text(), "Noch 2 bis 5 Minuten");
    assert_eq!(Time { low: 35_000, high: 100_000 }.text(), "Noch 40 Sekunden bis 2 Minuten");
    assert_eq!(Time { low: 3000, high: 15_000 }.text(), "Noch 10 bis 20 Sekunden");
}
#[test]
fn remembered() {
    let price = Price { file: 1.25, byte: 1000.0 / (150.0 * MB as f64) };
    let back = Price::unpack(price.pack()).unwrap();
    assert!((back.file - price.file).abs() < 0.01 && (back.byte / price.byte - 1.0).abs() < 0.01);
    assert_eq!(Price::unpack([5, 0]), None);
    for i in 0..50 {
        let x = f64::from(i) / 7.0;
        assert!((half(x) - 0.5f64.powf(x)).abs() < 0.002, "{x}");
    }
}
#[test]
fn skipped_and_empty() {
    let mut estimate = Estimate::new(None);
    estimate.see(500, Amount::default(), Amount::default());
    assert_eq!(estimate.share(1000), 1000);
    let mut estimate = Estimate::new(None);
    estimate.see(2000, Amount { files: 5, bytes: 5 * MB }, Amount { files: 10, bytes: 10 * MB });
    estimate.see(3000, Amount { files: 4, bytes: 4 * MB }, Amount { files: 9, bytes: 9 * MB });
    assert!(estimate.time(3000).is_some());
}
