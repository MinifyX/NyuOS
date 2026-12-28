// SPDX-License-Identifier: GPL-2.0-or-later
//! Läuft mit `cargo test` und ebenso in `pruefung.exe signaturen`.
use super::*;
use alloc::format;

struct Memory(Vec<u8>);
impl Source for Memory {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&mut self, at: u64, to: &mut [u8]) -> Option<usize> {
        let from = self.0.get(at as usize..).unwrap_or(&[]);
        let count = from.len().min(to.len());
        to[..count].copy_from_slice(&from[..count]);
        Some(count)
    }
}
fn base(all: &[(Kind, &str)]) -> (Base, Vec<Memory>) {
    let mut base = Base::default();
    let mut sources: Vec<Memory> = all.iter().map(|(_, text)| Memory(text.as_bytes().to_vec())).collect();
    for kind in [Kind::Files, Kind::Sections] {
        base.expect(kind, all.iter().filter(|one| one.0 == kind).map(|one| one.1.len() as u64).sum()).unwrap();
    }
    for ((kind, _), source) in all.iter().zip(&mut sources) {
        base.load(*kind, source).unwrap();
    }
    (base, sources)
}
fn find(all: &[(Kind, &str)], file: &[u8]) -> Option<String> {
    let (base, mut sources) = base(all);
    base.scan(&mut Memory(file.to_vec()), &mut sources).unwrap()
}
fn text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn noise(length: usize, mut seed: u64) -> Vec<u8> {
    (0..length).map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as u8
    }).collect()
}
/// Ein Programm mit zwei Abschnitten, das im zweiten anfängt
fn program() -> Vec<u8> {
    let mut file = vec![0; 0x600];
    file[..2].copy_from_slice(b"MZ");
    file[60] = 0x40;
    file[0x40..0x44].copy_from_slice(b"PE\0\0");
    (file[0x46], file[0x54]) = (2, 0xf0);
    file[0x40 + 40..0x40 + 44].copy_from_slice(&0x2010u32.to_le_bytes());
    for (i, (address, offset)) in [(0x1000u32, 0x200u32), (0x2000, 0x400)].into_iter().enumerate() {
        let at = 0x40 + 24 + 0xf0 + 40 * i;
        for (field, value) in [(8, 0x200), (12, address), (16, 0x200), (20, offset)] {
            file[at + field..at + field + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
    file[0x200..].copy_from_slice(&noise(0x400, 5));
    file
}

#[cfg_attr(test, test)]
pub fn sums() {
    let file = noise(200_000, 1);
    let (md5, sha1, sha256) = (text(Md5::of(&[&file]).as_ref()), text(Sha1::of(&[&file]).as_ref()), text(Sha256::of(&[&file]).as_ref()));
    let other = "0123456789abcdef0123456789abcdef:12:Anderes\n".repeat(3000);
    for line in [format!("{md5}:200000:Probe.Eins\n"), format!("{sha1}:200000:Probe.Eins:73\r\n"), format!("{sha256}:*:Probe.Eins:73")] {
        assert_eq!(find(&[(Kind::Files, &(other.clone() + "kaputt\n" + &line))], &file).as_deref(), Some("Probe.Eins"));
        assert_eq!(find(&[(Kind::Files, &other), (Kind::Files, &line)], &file).as_deref(), Some("Probe.Eins"));
    }
    // Falsche Größe, ein anderes Byte
    assert_eq!(find(&[(Kind::Files, &format!("{md5}:200001:Probe"))], &file), None);
    let mut changed = file.clone();
    changed[100_000] ^= 1;
    assert_eq!(find(&[(Kind::Files, &format!("{md5}:200000:Probe"))], &changed), None);
    let (base, _) = base(&[(Kind::Files, &other)]);
    assert!(base.count == 3000 && base.memory() < 8 * 1024 + 10 * 3000, "{}", base.memory());
}
#[cfg_attr(test, test)]
pub fn sections() {
    let file = program();
    let sum = text(Md5::of(&[&file[0x400..0x600]]).as_ref());
    assert_eq!(find(&[(Kind::Sections, &format!("512:{sum}:Teil"))], &file).as_deref(), Some("Teil"));
    assert_eq!(find(&[(Kind::Sections, &format!("511:{sum}:Teil"))], &file), None);
    // Kaputte Köpfe dürfen nur nichts finden.
    for cut in 0..0x200 {
        let _ = find(&[(Kind::Sections, &format!("512:{sum}:Teil"))], &file[..cut]);
        let mut broken = file.clone();
        broken[cut] = 0xff;
        let _ = find(&[(Kind::Sections, &format!("512:{sum}:Teil"))], &broken);
    }
}
/// Viele Abschnitte, die alle dasselbe Stück meinen: Bleibt davon etwas ungeprüft, darf nicht „sauber“ herauskommen.
#[cfg_attr(test, test)]
pub fn overlapping() {
    let mut file = program();
    file.resize(0x4000, 0);
    let table = 0x40 + 24 + 0xf0;
    let one: Vec<u8> = file[table + 40..table + 80].to_vec();
    file[0x46] = 90;
    for i in 0..90usize {
        file[table + 40 * i..table + 40 * i + 40].copy_from_slice(&one);
        file[table + 40 * i + 16..table + 40 * i + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        file[table + 40 * i + 20..table + 40 * i + 24].copy_from_slice(&0x2000u32.to_le_bytes());
    }
    let (base, mut sources) = base(&[(Kind::Sections, "4096:0123456789abcdef0123456789abcdef:Teil")]);
    assert_eq!(base.scan(&mut Memory(file), &mut sources), Err(()));
}
#[cfg_attr(test, test)]
pub fn patterns() {
    let mut file = noise(150_000, 2);
    // Über die Grenze zweier Stücke hinweg
    file[65_530..65_546].copy_from_slice(b"Abcdefgh12345678");
    let hits = |line: &str| find(&[(Kind::Patterns, line)], &file).is_some();
    let word = |word: &str| text(word.as_bytes());
    for (line, wanted) in [
        (format!("A:0:*:{}", word("Abcdefgh12345678")), true),
        (format!("A:0:65530:{}", word("Abcdef")), true),
        (format!("A:0:65529:{}", word("Abcdef")), false),
        (format!("A:0:65520,10:{}", word("Abcdef")), true),
        (format!("A:0:65520,9:{}", word("Abcdef")), false),
        (format!("A:0:EOF-84470:{}", word("Abcdef")), true),
        (format!("A:0:*:{}????{}", word("Abcd"), word("gh12")), true),
        (format!("A:0:*:{}6?{}", word("Abcd"), word("fgh1")), true),
        (format!("A:0:*:{}5?{}", word("Abcd"), word("fgh1")), false),
        (format!("A:0:*:{}{{4}}{}", word("Abcd"), word("1234")), true),
        (format!("A:0:*:{}{{5}}{}", word("Abcd"), word("1234")), false),
        (format!("A:0:*:{}{{2-8}}{}", word("Abcd"), word("1234")), true),
        (format!("A:0:*:{}{{-3}}{}", word("Abcd"), word("1234")), false),
        (format!("A:0:*:{}*{}", word("Abcd"), word("5678")), true),
        (format!("A:0:*:{}*{}", word("5678"), word("Abcd")), false),
        // Die besten vier Bytes stehen hinten.
        (format!("A:0:*:{}{{4}}{}", word("Ab"), word("gh1234")), true),
        (format!("A:0:*:{}*{}*{}", word("Ab"), word("ef"), word("5678")), true),
        (format!("A:1:*:{}", word("Abcdef")), false),
        (format!("A:3:*:{}", word("Abcdef")), false),
        (format!("A:0:*:({}|{})", word("Abcdef"), word("nichts")), false),
        ("A:0:*:41".into(), false),
        ("A:0:*:zz".into(), false),
        ("A:0:*:{".into(), false),
        ("A".into(), false),
    ] {
        assert_eq!(hits(&line), wanted, "{line}");
    }
    let file = program();
    let start = text(&file[0x410..0x418]);
    for (place, wanted) in [("EP+0", true), ("EP+1", false), ("S1+16", true), ("S0+16", false), ("SL+16", true), ("SX+1", false), ("1040", true)] {
        assert_eq!(find(&[(Kind::Patterns, &format!("P:1:{place}:{start}"))], &file).is_some(), wanted, "{place}");
    }
}
/// Eine Datei, die fast überall fast passt, darf die Suche nicht festfahren.
#[cfg_attr(test, test)]
pub fn stubborn() {
    let file = b"abcdabcX".repeat(20_000);
    let parts = ["61626364"; 12].join("*");
    let (base, mut sources) = base(&[(Kind::Patterns, &format!("Z:0:*:{parts}*ffeeddcc"))]);
    assert_eq!(base.scan(&mut Memory(file), &mut sources), Err(()));
}
/// Mehr als vier GiB, fast nur Nullen, und ganz hinten das Gesuchte. Dauert, deshalb nur auf Wunsch: `cargo test --release -- --ignored`
#[cfg(test)]
#[test]
#[ignore]
fn huge() {
    struct Sparse(u64);
    impl Source for Sparse {
        fn size(&self) -> u64 {
            self.0
        }
        fn read(&mut self, at: u64, to: &mut [u8]) -> Option<usize> {
            let count = (self.0.saturating_sub(at)).min(to.len() as u64) as usize;
            to[..count].fill(0);
            let place = self.0 - 100;
            for (i, byte) in b"Abcdefgh".iter().enumerate() {
                let place = place + i as u64;
                if (at..at + count as u64).contains(&place) {
                    to[(place - at) as usize] = *byte;
                }
            }
            Some(count)
        }
    }
    let (base, mut sources) = base(&[(Kind::Patterns, "Weit.Hinten:0:*:4162636465666768")]);
    assert_eq!(base.scan(&mut Sparse(5 << 30), &mut sources), Ok(Some("Weit.Hinten".into())));
}
pub fn run() {
    sums();
    sections();
    overlapping();
    patterns();
    stubborn();
}
