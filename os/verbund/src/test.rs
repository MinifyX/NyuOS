// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{Access, Document, Fault, Handle, Kind, Name, Result, Setup, Size, Source, ROOT};
use std::{cell::{Cell, RefCell}, collections::BTreeMap, sync::Arc};

/// Eine Datei im Speicher. Nach `left` Schreibzugriffen geht nichts mehr, wie bei einem Stromausfall.
struct Memory {
    data: RefCell<Vec<u8>>,
    left: Cell<usize>,
}
impl Memory {
    fn new(data: Vec<u8>) -> Arc<Memory> {
        Arc::new(Memory { data: RefCell::new(data), left: Cell::new(usize::MAX) })
    }
    fn spend(&self) -> Result<()> {
        let left = self.left.get().checked_sub(1).ok_or(Fault::FULL)?;
        self.left.set(left);
        Ok(())
    }
}
impl Source for Memory {
    fn size(&self) -> Result<u64> {
        Ok(self.data.borrow().len() as u64)
    }
    fn read(&self, at: u64, target: &mut [u8]) -> Result<usize> {
        let data = self.data.borrow();
        let from = data.len().min(at as usize);
        let count = target.len().min(data.len() - from);
        target[..count].copy_from_slice(&data[from..from + count]);
        Ok(count)
    }
    fn write(&self, at: u64, new: &[u8]) -> Result<()> {
        self.spend()?;
        let mut data = self.data.borrow_mut();
        let end = at as usize + new.len();
        if end > data.len() {
            data.resize(end, 0);
        }
        data[at as usize..end].copy_from_slice(new);
        Ok(())
    }
    fn resize(&self, size: u64) -> Result<()> {
        self.spend()?;
        self.data.borrow_mut().resize(size as usize, 0);
        Ok(())
    }
    fn flush(&self) -> Result<()> {
        Ok(())
    }
}

/// Einfacher Zufall, bei jedem Lauf gleich
struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
    fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| self.below(256) as u8).collect()
    }
}
const BOTH: Access = Access { read: true, write: true };
fn setup(transacted: bool) -> Setup {
    Setup { access: BOTH, transacted, now: || 7 }
}
fn name(text: &str) -> Name {
    Name::new(&text.encode_utf16().collect::<Vec<_>>()).unwrap()
}
/// Alles, was in einem Ordner liegt, mit dem Weg dorthin
type All = BTreeMap<String, Option<Vec<u8>>>;
fn all(document: &mut Document) -> All {
    fn inside(document: &mut Document, folder: Handle, way: &str, all: &mut All) {
        let mut last = None;
        while let Ok(Some((name, state))) = document.next(folder, last.as_ref()) {
            let path = format!("{way}/{}", String::from_utf16_lossy(name.text()));
            if state.kind == Kind::Stream {
                let mut data = vec![0; state.size.min(1 << 20) as usize];
                // Kaputte Dateien nennen Größen, die nicht stimmen.
                all.insert(path, document.peek(folder, &name, 0, &mut data).ok().map(|_| data));
            } else {
                all.insert(path.clone(), None);
                if let Ok(inner) = document.open_child(folder, &name, Kind::Folder, BOTH, false) {
                    inside(document, inner, &path, all);
                    document.close(inner);
                }
            }
            last = Some(name);
        }
    }
    let mut found = All::new();
    inside(document, ROOT, "", &mut found);
    found
}
fn number(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
/// Prüft eine Datei von Grund auf, ohne die Kiste: Jeder Sektor gehört genau einem, jeder Baum hält die Regeln ein.
fn check(data: &[u8]) {
    let size = 1usize << data[30];
    assert_eq!(data.len() % size, 0);
    let sector = |at: u32| &data[(at as usize + 1) * size..(at as usize + 2) * size];
    let mut places: Vec<u32> = (0..109).map(|i| number(data, 76 + i * 4)).collect();
    let (mut more, mut lists) = (number(data, 68), Vec::new());
    while more != 0xffff_fffe {
        lists.push(more);
        places.extend((0..size / 4 - 1).map(|i| number(sector(more), i * 4)));
        more = number(sector(more), size - 4);
    }
    places.retain(|&place| place != u32::MAX);
    assert_eq!((places.len(), lists.len()), (number(data, 44) as usize, number(data, 72) as usize));
    let table: Vec<u32> = places.iter().flat_map(|&place| sector(place).chunks(4).map(|part| number(part, 0)).collect::<Vec<_>>()).collect();
    let mut used = vec![false; table.len()];
    let mut take = |at: u32| assert!(!std::mem::replace(&mut used[at as usize], true), "Sektor {at} doppelt");
    places.iter().for_each(|&at| {
        assert_eq!(table[at as usize], 0xffff_fffd);
        take(at);
    });
    lists.iter().for_each(|&at| {
        assert_eq!(table[at as usize], 0xffff_fffc);
        take(at);
    });
    let mut chain = |start: u32| {
        let (mut all, mut at) = (Vec::new(), start);
        while at != 0xffff_fffe {
            take(at);
            all.extend_from_slice(sector(at));
            at = table[at as usize];
        }
        all
    };
    let entries = chain(number(data, 48));
    let small_table = chain(number(data, 60));
    let small = chain(number(&entries, 116));
    let small_size = number(&entries, 120) as usize;
    assert_eq!(small.len(), small_size.next_multiple_of(size));
    let mut small_used = vec![false; small_size / 64];
    fn tree(entries: &[u8], at: u32, from: Option<Name>, to: Option<Name>, was_red: bool, kids: &mut Vec<u32>) -> usize {
        if at == u32::MAX {
            return 1;
        }
        let entry = &entries[at as usize * 128..][..128];
        let units: Vec<u16> = entry[..entry[64] as usize - 2].chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        let name = Name::found(&units);
        assert!(from.as_ref().is_none_or(|from| *from < name) && to.as_ref().is_none_or(|to| name < *to));
        let red = entry[67] == 0;
        assert!(!(red && was_red));
        kids.push(at);
        let left = tree(entries, number(entry, 68), from, Some(name.clone()), red, kids);
        assert_eq!(left, tree(entries, number(entry, 72), Some(name), to, red, kids));
        left + usize::from(!red)
    }
    let mut open = vec![0u32];
    while let Some(at) = open.pop() {
        let entry = &entries[at as usize * 128..][..128];
        if entry[66] == 2 {
            let (length, start) = (number(entry, 120) as usize, number(entry, 116));
            if length >= 4096 {
                assert_eq!(chain(start).len(), length.next_multiple_of(size));
            } else {
                let (mut count, mut at) = (0, start);
                while at != 0xffff_fffe {
                    assert!(!std::mem::replace(&mut small_used[at as usize], true));
                    count += 64;
                    at = number(&small_table, at as usize * 4);
                }
                assert_eq!(count, length.next_multiple_of(64));
            }
            continue;
        }
        let child = number(entry, 76);
        assert!(child == u32::MAX || entries[child as usize * 128 + 67] == 1);
        tree(&entries, child, None, None, false, &mut open);
    }
    let free = table.iter().zip(&used).enumerate().find(|(_, (&next, &used))| (next != u32::MAX) != used);
    assert!(free.is_none(), "{free:?}");
}

/// Viele zufällige Schritte, daneben ein einfaches Abbild. Beide müssen immer gleich sein.
fn steps(size: Size, transacted: bool, seed: u64, count: usize) -> Vec<u8> {
    let mut random = Random(seed);
    let file = Memory::new(Vec::new());
    let mut document = Document::create(file.clone(), size, setup(transacted));
    document.commit(ROOT, false).unwrap();
    let mut model: BTreeMap<(u8, u8), Vec<u8>> = BTreeMap::new();
    let mut saved = model.clone();
    let folders: Vec<_> = (0..3).map(|i| name(&format!("Ordner{i}"))).collect();
    for folder in &folders {
        let inner = document.create_child(ROOT, folder.clone(), Kind::Folder, BOTH, false).unwrap();
        document.close(inner);
    }
    document.commit(ROOT, false).unwrap();
    for _ in 0..count {
        let key = (random.below(4) as u8, random.below(12) as u8);
        let inner = if key.0 == 0 { ROOT } else { document.open_child(ROOT, &folders[key.0 as usize - 1], Kind::Folder, BOTH, random.below(2) == 0).unwrap() };
        let title = name(&format!("Strom{}", key.1));
        match random.below(12) {
            0..=6 => {
                let there = document.kind(inner, &title).unwrap().is_some();
                assert_eq!(there, model.contains_key(&key));
                let stream = if there { document.open_child(inner, &title, Kind::Stream, BOTH, false).unwrap() } else { document.create_child(inner, title, Kind::Stream, BOTH, false).unwrap() };
                let old = model.entry(key).or_default();
                for _ in 0..random.below(4) {
                    if random.below(4) == 0 {
                        let size = random.below(12_000);
                        document.resize(stream, size as u64).unwrap();
                        old.resize(size, 0);
                    } else {
                        let (length, at) = (if random.below(5) == 0 { 9000 } else { 700 }, random.below(12_000));
                        let length = random.below(length);
                        let data = random.bytes(length);
                        document.write(stream, at as u64, &data).unwrap();
                        if !data.is_empty() {
                            old.resize(old.len().max(at + data.len()), 0);
                            old[at..at + data.len()].copy_from_slice(&data);
                        }
                    }
                }
                let (at, mut data) = (random.below(9000), vec![0; random.below(9000)]);
                let got = document.read(stream, at as u64, &mut data).unwrap();
                assert_eq!(&data[..got], &old[at.min(old.len())..(at + data.len()).min(old.len())]);
                document.close(stream);
            }
            7 | 8 => assert_eq!(document.destroy(inner, &title).is_ok(), model.remove(&key).is_some()),
            9 => {
                let to = (key.0, random.below(12) as u8);
                let done = document.rename(inner, &title, name(&format!("STROM{}", to.1))).is_ok();
                assert_eq!(done, model.contains_key(&key) && !model.contains_key(&to));
                if done {
                    let data = model.remove(&key).unwrap();
                    model.insert(to, data);
                }
            }
            _ => {}
        }
        if inner != ROOT {
            document.commit(inner, false).unwrap();
            document.close(inner);
        }
        match random.below(12) {
            0 | 1 => {
                document.commit(ROOT, false).unwrap();
                saved = model.clone();
                check(&file.data.borrow());
            }
            2 if transacted => {
                document.revert(ROOT).unwrap();
                model = saved.clone();
            }
            3 => {
                if transacted { model = saved.clone() } else { saved = model.clone() }
                document.finish().unwrap();
                document = Document::open(file.clone(), setup(transacted)).unwrap();
            }
            _ => {}
        }
    }
    document.commit(ROOT, false).unwrap();
    drop(document);
    let data = file.data.borrow().clone();
    check(&data);
    let found: BTreeMap<_, _> = all(&mut Document::open(file, setup(false)).unwrap()).into_iter().filter_map(|(path, data)| Some((path.to_uppercase(), data?))).collect();
    let wanted: BTreeMap<_, _> = model.into_iter().map(|((folder, stream), data)| (format!("{}/STROM{stream}", if folder == 0 { String::new() } else { format!("/ORDNER{}", folder - 1) }), data)).collect();
    assert_eq!(found, wanted);
    data
}
#[test]
fn random_steps() {
    for seed in 1..12 {
        for size in [Size::Small, Size::Large] {
            for transacted in [false, true] {
                steps(size, transacted, seed * 77, 250);
            }
        }
    }
}
/// Der Strom fällt nach jedem einzelnen Schreibzugriff einmal aus. Danach gilt der alte oder der neue Stand, nie etwas dazwischen.
#[test]
fn power_cut() {
    for (seed, size) in [(5, Size::Small), (6, Size::Large)] {
        let start = steps(size, false, seed, 80);
        let change = |file: &Arc<Memory>| {
            let mut document = Document::open(file.clone(), setup(true)).unwrap();
            let old = all(&mut document);
            for (i, length) in [9000, 100, 30_000].into_iter().enumerate() {
                let stream = document.create_child(ROOT, name(&format!("Strom{i}")), Kind::Stream, BOTH, false).unwrap();
                document.write(stream, 0, &vec![i as u8 + 1; length]).unwrap();
                document.close(stream);
            }
            let _ = document.destroy(ROOT, &name("Ordner1"));
            let new = all(&mut document);
            (old, new, document.commit(ROOT, false))
        };
        let mut cuts = 0;
        loop {
            let file = Memory::new(start.clone());
            file.left.set(cuts);
            let (old, new, done) = change(&file);
            file.left.set(usize::MAX);
            check(&file.data.borrow()[..file.data.borrow().len() / (1 << file.data.borrow()[30]) * (1 << file.data.borrow()[30])]);
            let now = all(&mut Document::open(file, setup(false)).unwrap());
            assert!(if done.is_ok() { now == new } else { now == old || now == new }, "nach {cuts}");
            if done.is_ok() {
                break;
            }
            cuts += 1;
        }
        assert!(cuts > 5);
    }
}
/// Beliebig verfälschte Dateien: öffnen, alles lesen, ändern, speichern. Was dabei herauskommt, muss wieder heil sein.
#[test]
fn damaged() {
    let mut random = Random(99);
    let good = [steps(Size::Small, false, 3, 120), steps(Size::Large, false, 4, 120)];
    let mut opened = 0;
    for round in 0..6000 {
        let mut data = good[round % 2].clone();
        let sector = 1usize << data[30];
        for _ in 0..1 + random.below(6) {
            // Am meisten trifft es Kopf, Tabelle und Verzeichnis, dort steht, was dem Leser etwas ausmacht.
            let block = match random.below(5) {
                0 => 0,
                1 => number(&data, 48) as usize + 1,
                2 => number(&data, 76) as usize + 1,
                3 => number(&data, 60) as usize + 1,
                _ => random.below(data.len() / sector),
            };
            let at = block.saturating_mul(sector).saturating_add(random.below(sector / 4) * 4).min(data.len() - 4);
            let value = match random.below(5) {
                0 => u32::MAX,
                1 => 0xffff_fffe,
                2 => random.below(data.len() / sector) as u32,
                3 => 0,
                _ => random.below(1 << 32) as u32,
            };
            if at >= 32 || random.below(20) == 0 {
                data[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        if random.below(8) == 0 {
            data.truncate(random.below(data.len()));
        }
        let file = Memory::new(data);
        let Ok(mut document) = Document::open(file.clone(), setup(false)) else { continue };
        opened += 1;
        all(&mut document);
        if let Ok(stream) = document.create_child(ROOT, name("neu"), Kind::Stream, BOTH, false) {
            document.write(stream, 5000, b"Ende").unwrap();
        }
        if document.commit(ROOT, false).is_ok() {
            drop(document);
            check(&file.data.borrow());
            let mut document = Document::open(file, setup(false)).unwrap();
            let mut data = [0; 10];
            assert_eq!(document.peek(ROOT, &name("neu"), 4998, &mut data), Ok(6));
            assert_eq!(&data[..6], b"\0\0Ende");
            all(&mut document);
        }
    }
    assert!(opened > 1000, "{opened}");
}
/// Eine Tabelle, die nicht mehr in den Kopf passt, und ein Strom, der schon vor dem „Fertig“ in die Datei wandert
#[test]
fn large() {
    let file = Memory::new(Vec::new());
    let mut document = Document::create(file.clone(), Size::Small, setup(true));
    document.commit(ROOT, false).unwrap();
    let write = |document: &mut Document, title: &str, seed: u8| {
        let stream = document.create_child(ROOT, name(title), Kind::Stream, BOTH, false).unwrap();
        for part in 0..40u8 {
            document.write(stream, u64::from(part) << 20, &vec![part ^ seed; 1 << 20]).unwrap();
        }
        document.close(stream);
    };
    write(&mut document, "eins", 1);
    document.commit(ROOT, false).unwrap();
    check(&file.data.borrow());
    let size = file.data.borrow().len();
    write(&mut document, "zwei", 2);
    assert!(file.data.borrow().len() > size + (30 << 20));
    // Ohne „Fertig“ bleibt nichts davon.
    document.finish().unwrap();
    assert_eq!(file.data.borrow().len(), size);
    let mut document = Document::open(file.clone(), setup(false)).unwrap();
    assert!(document.next(ROOT, Some(&name("eins"))).unwrap().is_none());
    write(&mut document, "zwei", 2);
    document.destroy(ROOT, &name("eins")).unwrap();
    document.finish().unwrap();
    check(&file.data.borrow());
    let mut document = Document::open(file.clone(), setup(false)).unwrap();
    let mut data = [0; 2];
    document.peek(ROOT, &name("ZWEI"), (7 << 20) - 1, &mut data).unwrap();
    assert_eq!(data, [6 ^ 2, 7 ^ 2]);
    // Mit dem Inhalt schrumpft auch die Datei.
    document.destroy(ROOT, &name("zwei")).unwrap();
    document.commit(ROOT, false).unwrap();
    document.set_bits(ROOT, 1, 1).unwrap();
    document.commit(ROOT, false).unwrap();
    check(&file.data.borrow());
    assert!(file.data.borrow().len() < 1 << 20, "{}", file.data.borrow().len());
}
/// Zwei schreiben in dieselbe Datei, jeder aus seiner Kopie. Der letzte gewinnt, außer er will das nicht.
#[test]
fn shared() {
    let file = Memory::new(steps(Size::Small, false, 8, 60));
    let copy = || {
        let mut document = Document::open(Memory::new(file.data.borrow().clone()), setup(true)).unwrap();
        document.share(file.clone());
        document
    };
    let (mut one, mut two) = (copy(), copy());
    for (document, title) in [(&mut one, "eins"), (&mut two, "zwei")] {
        let stream = document.create_child(ROOT, name(title), Kind::Stream, BOTH, false).unwrap();
        document.write(stream, 0, &[7; 6000]).unwrap();
    }
    one.commit(ROOT, true).unwrap();
    check(&file.data.borrow());
    assert_eq!(two.commit(ROOT, true), Err(Fault::NOT_CURRENT));
    let wanted = all(&mut two);
    two.commit(ROOT, false).unwrap();
    check(&file.data.borrow());
    assert_eq!(all(&mut copy()), wanted);
}
#[test]
fn transactions() {
    let file = Memory::new(Vec::new());
    let mut document = Document::create(file, Size::Small, setup(true));
    let outer = document.create_child(ROOT, name("a"), Kind::Folder, BOTH, true).unwrap();
    let inner = document.create_child(outer, name("b"), Kind::Folder, BOTH, true).unwrap();
    let stream = document.create_child(inner, name("c"), Kind::Stream, BOTH, false).unwrap();
    document.write(stream, 0, b"hallo").unwrap();
    assert!(document.next(ROOT, None).unwrap().is_some());
    document.commit(inner, false).unwrap();
    document.write(stream, 0, b"H").unwrap();
    document.revert(inner).unwrap();
    assert_eq!(document.read(stream, 0, &mut [0; 5]), Err(Fault::GONE));
    let mut data = [0; 5];
    document.peek(inner, &name("C"), 0, &mut data).unwrap();
    assert_eq!(&data, b"hallo");
    // Ohne „Fertig“ des äußeren kommt oben nichts an.
    document.revert(outer).unwrap();
    assert!(!document.is_there(inner));
    assert!(document.next(outer, None).unwrap().is_none());
}
#[test]
fn names() {
    let list = ["", "Z", "aa", "AB", "b c", "ÄÖÜ", "zzzz"].map(name);
    assert!(list.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(name("Größe"), name("GRößE"));
    assert!(Name::new(&[65; 32]).is_err() && Name::new(&[47]).is_err());
}
/// Zwei Ströme teilen sich ihre Sektoren, einer läuft im Kreis, ein Eintrag hat eine Art, die es nicht gibt. Lesen geht wie bei Windows, und nach
/// dem nächsten „Fertig“ hat jeder seine eigenen Sektoren.
#[test]
fn tangled() {
    let file = Memory::new(Vec::new());
    let mut document = Document::create(file.clone(), Size::Small, setup(false));
    for (text, byte) in [("a", 1u8), ("b", 2), ("c", 3), ("d", 4)] {
        let stream = document.create_child(ROOT, name(text), Kind::Stream, BOTH, false).unwrap();
        let data: Vec<u8> = (0..5120).map(|at| byte + (at / 512) as u8 * 16).collect();
        document.write(stream, 0, &data).unwrap();
        document.close(stream);
    }
    document.commit(ROOT, false).unwrap();
    drop(document);
    {
        let mut data = file.data.borrow_mut();
        let entries = (number(&data, 48) as usize + 1) * 512;
        let table = (number(&data, 76) as usize + 1) * 512;
        let entry = |text: u8| (1..).map(|at| entries + at * 128).find(|&at| data[at] == text).unwrap();
        let (a, b, c, d) = (entry(b'a'), entry(b'b'), entry(b'c'), entry(b'd'));
        let start = number(&data, a + 116);
        let round = number(&data, c + 116);
        data[b + 116..b + 120].copy_from_slice(&start.to_le_bytes());
        data[table + round as usize * 4..][..4].copy_from_slice(&round.to_le_bytes());
        data[d + 66] = 7;
    }
    let mut document = Document::open(file.clone(), setup(false)).unwrap();
    let look = |document: &Document, text: &str| {
        let mut data = vec![0; 5120];
        document.peek(ROOT, &name(text), 0, &mut data).map(|_| data.chunks(512).map(|part| part[0]).collect::<Vec<_>>())
    };
    let row = |byte: u8| Ok((0..10).map(|at| byte + at * 16).collect::<Vec<u8>>());
    let seen = |document: &Document| ["a", "b", "c"].map(|text| look(document, text));
    assert_eq!(seen(&document), [row(1), row(1), Ok(vec![3; 10])]);
    assert_eq!(document.kind(ROOT, &name("d")), Ok(None));
    assert!(document.next(ROOT, Some(&name("c"))).is_err());
    let stream = document.open_child(ROOT, &name("b"), Kind::Stream, BOTH, false).unwrap();
    document.write(stream, 512, &[99; 512]).unwrap();
    document.commit(ROOT, false).unwrap();
    drop(document);
    check(&file.data.borrow());
    let mut changed = row(1).unwrap();
    changed[1] = 99;
    assert_eq!(seen(&Document::open(file, setup(false)).unwrap()), [row(1), Ok(changed), Ok(vec![3; 10])]);
}
