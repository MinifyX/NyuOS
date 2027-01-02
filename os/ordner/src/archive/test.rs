// SPDX-License-Identifier: GPL-2.0-or-later
//! The files in `test/` were packed by other programs from always the same content: Python (`tarfile`, `gzip`), the `tar.exe` of Windows
//! for ISO 9660 and the disc burning of Windows (IMAPI2) for UDF.
use super::*;
use crate::names::{text, units};
use std::collections::BTreeMap;

struct Memory(Vec<u8>);
impl Source for Memory {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        target.copy_from_slice(&self.0[at as usize..][..target.len()]);
        Ok(())
    }
}
/// `None` is a folder.
type Content = Option<Result<Vec<u8>, Fault>>;
#[derive(Default)]
struct Taken {
    all: Vec<(Entry, Content)>,
    total: Option<Total>,
    begun: bool,
    open: bool,
    bytes: u64,
    /// Takes no more than this.
    most: u64,
}
impl Sink for Taken {
    fn begin(&mut self, total: Option<Total>) -> Got {
        assert!(!self.begun);
        (self.begun, self.total) = (true, total);
        Ok(())
    }
    fn entry(&mut self, entry: &Entry) -> Got {
        assert!(self.begun && !self.open);
        // Whatever the archive says, no name leads outside.
        assert!(entry.fault == Some(Fault::Name) || entry.name.is_empty() || zip::inner(&text(&entry.name)).as_ref() == Some(&entry.name), "{entry:?}");
        self.open = !entry.folder && entry.fault.is_none();
        let content = if let Some(fault) = entry.fault { Some(Err(fault)) } else if entry.folder { None } else { Some(Ok(Vec::new())) };
        self.all.push((entry.clone(), content));
        Ok(())
    }
    fn data(&mut self, data: &[u8]) -> Got {
        assert!(self.open && !data.is_empty());
        self.bytes += data.len() as u64;
        if self.bytes > self.most {
            return Err(Fault::Disk(112));
        }
        let Some((_, Some(Ok(all)))) = self.all.last_mut() else { panic!() };
        all.extend(data);
        Ok(())
    }
    fn end(&mut self, fault: Option<Fault>) -> Got {
        assert!(core::mem::take(&mut self.open));
        if let Some(fault) = fault {
            self.all.last_mut().unwrap().1 = Some(Err(fault));
        }
        Ok(())
    }
    fn at(&mut self, _: u64) -> Got {
        Ok(())
    }
}
fn take(data: &[u8]) -> (Got, Taken) {
    let mut taken = Taken { most: 20 << 20, ..Taken::default() };
    let done = unpack(&mut Memory(data.to_vec()), &mut taken);
    (done, taken)
}
fn all(data: &[u8]) -> BTreeMap<String, Content> {
    let (done, taken) = take(data);
    assert_eq!(done, Ok(()));
    if let Some(total) = taken.total {
        assert!(total.entries == taken.all.len() as u64 && total.bytes == taken.bytes, "{total:?}");
    }
    let count = taken.all.len();
    let all: BTreeMap<_, _> = taken.all.into_iter().map(|(entry, content)| (text(&entry.name), content)).collect();
    assert_eq!(all.len(), count);
    all
}
fn chance(size: usize, mut state: u32) -> Vec<u8> {
    (0..size).map(|_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as u8
    }).collect()
}
/// Something like a program: jumps and calls to always the same places
fn code() -> Vec<u8> {
    let mut out = Vec::new();
    for two in chance(12_000, 5)[..6000].chunks(2) {
        let (a, b) = (two[0], two[1]);
        match a % 4 {
            0 => out.push(0xe8),
            1 => out.push(0xe9),
            2 => out.extend([0x0f, 0x80 | a >> 4]),
            _ => out.push(0x90),
        }
        if a % 4 != 3 {
            let target = i32::from(b % 40) * 700 - (out.len() as i32 + 4);
            out.extend(target.to_le_bytes());
        }
        out.extend([0x48, 0x8b, b & 7, a & 15]);
    }
    out
}
const LONG: &str = r"Ein Ordner\tief\Ein ziemlich langer Name, der in keine alte Liste mit nur acht Zeichen und auch nicht in hundert Bytes passt.txt";
const SPECIAL: &str = r"Ein Ordner\größe ☂.txt";
fn plain() -> Vec<(&'static str, Vec<u8>)> {
    let lines: String = (0..1500).map(|i| format!("Zeile {i}: Der Mietvertrag gilt ab dem {}. Januar.\n", i * i % 31)).collect();
    vec![("text.txt", lines.into()), ("code.bin", code()), ("rauschen.bin", chance(5000, 77)), ("leer.txt", vec![]), (SPECIAL, "Maße: 3 € pro m²\n".into()), (LONG, b"lang\n".to_vec())]
}
/// Is everything in there, each exactly as packed?
fn holds_all(name: &str, data: &[u8]) -> BTreeMap<String, Content> {
    let mut found = all(data);
    for (file, wanted) in plain() {
        assert!(found.remove(file) == Some(Some(Ok(wanted))), "{name}: {file}");
    }
    assert!(found.remove("leerer Ordner") == Some(None), "{name}");
    found.remove("Ein Ordner");
    found.remove(r"Ein Ordner\tief");
    found
}
fn unzipped(data: &[u8]) -> Vec<u8> {
    let Some(Some(Ok(data))) = all(data).remove("") else { panic!() };
    data
}
macro_rules! file {
    ($name:literal) => { &include_bytes!(concat!("../../test/", $name))[..] };
}

#[test]
fn tar() {
    assert!(holds_all("pax", file!("pax.tar.gz")).is_empty());
    let rest = holds_all("gnu", file!("gnu.tar.gz"));
    let rest: Vec<_> = rest.iter().map(|(name, content)| (name.as_str(), content.clone())).collect();
    let bad = |fault| Some(Err(fault));
    assert_eq!(rest, [("../boese.txt", bad(Fault::Name)), ("/etc/boese.txt", bad(Fault::Name)), ("C:/boese.txt", bad(Fault::Name)), ("gut.txt", Some(Ok(b"gut".to_vec()))),
        ("hart.txt", bad(Fault::Link)), ("link.txt", bad(Fault::Link))]);
    // Without anything around it, and its times
    let inner = unzipped_tar(file!("gnu.tar.gz"));
    holds_all("tar", &inner);
    let (_, taken) = take(&inner);
    assert!(taken.all.iter().filter(|one| one.0.fault.is_none() && one.0.name != units("gut.txt")).all(|one| one.0.time == Time::unix(1_700_000_000)));
    // An empty one consists only of zeros.
    assert!(all(&[0; 10240]).is_empty());
}
/// The TAR archive itself. Inside GZIP it would be unpacked right away.
fn unzipped_tar(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut memory = Memory(data.to_vec());
    let file = File::new(&mut memory);
    drain(&mut gzip::Gzip::new(Input::new(file.piece(0, file.size).unwrap())), &mut |part| { out.extend(part); Ok(()) }).unwrap();
    out
}
#[test]
fn gzip_in_parts() {
    let lines = plain().remove(0).1;
    assert!(unzipped(file!("zwei.gz")) == lines);
    // Wrong sum, wrong length, cut off
    let good = file!("zwei.gz");
    let end = good.len() - 40;
    for at in [end - 1, end - 5] {
        let mut bad = good.to_vec();
        bad[at] ^= 1;
        assert!(take(&bad).1.all[0].1 == Some(Err(Fault::Broken)));
    }
    assert!(take(&good[..end - 9]).1.all[0].1 == Some(Err(Fault::Broken)));
}
#[test]
fn images() {
    for (name, data) in [("udf102", file!("udf102.iso.gz")), ("udf250", file!("udf250.iso.gz")), ("bruecke", file!("bruecke.iso.gz")), ("windows", file!("windows.iso.gz"))] {
        let data = unzipped(data);
        if name == "windows" {
            // Joliet allows only 64 characters, the program for it shortened the name.
            let found = all(&data);
            assert!(found["text.txt"] == Some(Ok(plain().remove(0).1)) && found.contains_key(SPECIAL) && found["leerer Ordner"].is_none() && found.len() == 9, "{:?}", found.keys());
            continue;
        }
        assert!(holds_all(name, &data).is_empty(), "{name}");
        let (_, taken) = take(&data);
        assert!(taken.all.iter().filter(|one| !one.0.folder).all(|one| one.0.time == Time::unix(1_700_000_000)), "{name}: {:?}", taken.all[0].0);
    }
    for (name, data) in [("fels", file!("fels.iso.gz")), ("beide", file!("beide.iso.gz"))] {
        let found = all(&unzipped(data));
        for (file, wanted) in plain() {
            let file = if file == SPECIAL { r"Ein Ordner\groesse.txt" } else { file };
            assert!(found[file] == Some(Ok(wanted)), "{name}: {file}");
        }
        // So deep folders are parked elsewhere in the image.
        assert!(found[r"a\b\c\d\e\f\g\h\i\j\k\l\unten.txt"] == Some(Ok(b"ganz unten".to_vec())), "{name}");
        assert!(found[r"a\b\c\d\e\f\g\h"].is_none() && !found.keys().any(|name| name.contains("rr_moved")) && found["leerer Ordner"].is_none());
        assert!(found["verweis.txt"] == Some(Err(Fault::Link)), "{name}");
    }
    let found = all(&unzipped(file!("joliet.iso.gz")));
    assert!(found["code.bin"] == Some(Ok(code())) && found["leerer Ordner"].is_none(), "{:?}", found.keys());
    let found = all(&unzipped(file!("alt.iso.gz")));
    assert!(found["CODE.BIN"] == Some(Ok(code())) && found[r"EIN_ORDN\GROESSE.TXT"].is_some(), "{:?}", found.keys());
}
/// Wrong bytes and missing ends: no crash, no endless loop, and where there are checksums nothing wrong counts as good.
fn damaged(data: &[u8], rounds: usize, checked: bool) {
    let good: BTreeMap<String, Content> = if checked { all(data) } else { BTreeMap::new() };
    let look = |bad: &[u8]| {
        let taken = take(bad).1;
        for (entry, content) in taken.all.iter().filter(|_| checked) {
            if let Some(Ok(content)) = content {
                let fits = good.values().any(|one| matches!(one, Some(Ok(one)) if one == content));
                assert!(fits, "{entry:?}: {} bytes are wrong", content.len());
            }
        }
    };
    let mut random = chance(rounds * 16, 99).into_iter();
    let mut number = |most: usize| (0..4).fold(0usize, |all, _| all << 8 | usize::from(random.next().unwrap())) % most.max(1);
    for round in 0..rounds {
        let mut bad = data.to_vec();
        for _ in 0..1 + round % 3 {
            // Half of it hits the first and the last bytes, that is where the heads are.
            let at = match round % 4 { 0 => number(bad.len().min(300)), 1 => bad.len() - 1 - number(bad.len().min(300)), _ => number(bad.len()) };
            bad[at] = if round % 5 == 0 { 0xff } else { bad[at] ^ 1 << (round % 8) };
        }
        if round % 7 == 0 {
            bad.truncate(number(data.len()));
        }
        look(&bad);
    }
}
#[test]
fn survives_damage() {
    damaged(file!("zwei.gz"), 300, false);
    damaged(file!("gnu.tar.gz"), 200, false);
    let tar = unzipped_tar(file!("gnu.tar.gz"));
    damaged(&tar, 300, false);
    for data in [file!("udf102.iso.gz"), file!("udf250.iso.gz"), file!("fels.iso.gz"), file!("joliet.iso.gz")] {
        // Nearly everything in an image are zeros. The damage should hit the lists in front.
        let data = unzipped(data);
        let used: Vec<usize> = (0..data.len()).filter(|&at| data[at] != 0).collect();
        let random = chance(4000, 3);
        for four in random.chunks_exact(4) {
            let mut bad = data.clone();
            let at = used[(usize::from(four[0]) << 8 | usize::from(four[1])) % used.len().min(9000)];
            bad[at] = if four[2] & 1 == 0 { four[3] } else { bad[at].wrapping_add(1) };
            let _ = take(&bad);
        }
    }
}
#[test]
fn names_of_archives() {
    for (name, wanted) in [("fotos.tar.gz", Some("fotos")), ("Fotos.TGZ", Some("Fotos")), ("liste.txt.gz", Some("liste.txt")), ("a.b.zip", Some("a.b")), (".zip", None), ("zip", None), ("bild.jpg", None),
        ("größe.ISO", Some("größe")), (".gz", None), ("x.tar", Some("x")), ("☂.zip", Some("☂"))] {
        let name = units(name);
        assert_eq!(is_known(&name).then(|| text(stem(&name))).as_deref(), wanted);
    }
    assert_eq!(text(stem(&units("archiv.exe"))), "archiv");
}
#[test]
fn dates() {
    assert_eq!(Time::date([1970, 1, 1, 0, 0, 0], 0), Time::unix(0));
    assert_eq!(Time::date([2024, 2, 29, 13, 30, 5], 60), Time::unix(1_709_209_805));
    assert_eq!(Time::date([2023, 11, 14, 22, 13, 20], 0), Time::unix(1_700_000_000));
    assert_eq!(Time::date([1601, 1, 1, 0, 0, 0], 0), Time::Full(0));
    assert_eq!(Time::date([1600, 12, 31, 0, 0, 0], 0), Time::None);
    assert_eq!(Time::date([2024, 13, 1, 0, 0, 0], 0), Time::None);
}
/// A foreign archive from `ARCHIV`, unpacked to `ZIEL`, to compare with other programs
#[test]
#[ignore]
fn unpacks_outside() {
    use std::{env::var, fs, io::{Read, Seek, SeekFrom, Write}, path::PathBuf};
    struct Disk(fs::File);
    impl Source for Disk {
        fn size(&self) -> u64 {
            self.0.metadata().unwrap().len()
        }
        fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
            self.0.seek(SeekFrom::Start(at)).and_then(|_| self.0.read_exact(target)).map_err(|_| 23)
        }
    }
    struct Folder(PathBuf, Option<fs::File>, u32);
    impl Sink for Folder {
        fn begin(&mut self, total: Option<Total>) -> Got {
            println!("{total:?}");
            Ok(())
        }
        fn entry(&mut self, entry: &Entry) -> Got {
            let name = if entry.name.is_empty() { "inhalt".into() } else { text(&entry.name) };
            if let Some(fault) = entry.fault {
                println!("{name}: {fault:?}");
                self.2 += 1;
                return Ok(());
            }
            let path = self.0.join(name);
            if entry.folder {
                fs::create_dir_all(path).unwrap();
            } else {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                self.1 = Some(fs::File::create(path).unwrap());
            }
            Ok(())
        }
        fn data(&mut self, data: &[u8]) -> Got {
            self.1.as_mut().unwrap().write_all(data).map_err(|_| Fault::Disk(112))
        }
        fn end(&mut self, fault: Option<Fault>) -> Got {
            self.1 = None;
            if let Some(fault) = fault {
                println!("{fault:?}");
                self.2 += 1;
            }
            Ok(())
        }
        fn at(&mut self, _: u64) -> Got {
            Ok(())
        }
    }
    if let (Ok(from), Ok(to)) = (var("ARCHIV"), var("ZIEL")) {
        let (begun, mut folder) = (std::time::Instant::now(), Folder(to.into(), None, 0));
        let done = unpack(&mut Disk(fs::File::open(from).unwrap()), &mut folder);
        println!("{done:?}, {} not good, {:?}", folder.2, begun.elapsed());
    }
}
