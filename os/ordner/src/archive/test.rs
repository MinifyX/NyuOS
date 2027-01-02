// SPDX-License-Identifier: GPL-2.0-or-later
//! The files in `test/` were packed by other programs from always the same content: Python (`tarfile`, `gzip`), the `tar.exe` of Windows
//! for ISO 9660, the disc burning of Windows (IMAPI2) for UDF, 7-Zip for 7z and ZIP, libzstd for Zstandard.
//! For RAR there was no packer. Those files come from a small one of our own after the description of the format, and 7-Zip unpacks all
//! of them to the same content.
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
    take_with(data, Help::default())
}
fn take_with(data: &[u8], help: Help) -> (Got, Taken) {
    let mut taken = Taken { most: 20 << 20, ..Taken::default() };
    let done = unpack(&mut Memory(data.to_vec()), help, &mut taken);
    (done, taken)
}
fn all(data: &[u8]) -> BTreeMap<String, Content> {
    all_with(data, None)
}
fn all_with(data: &[u8], password: Option<&str>) -> BTreeMap<String, Content> {
    let (done, taken) = take_with(data, Help { password: password.map(str::as_bytes), ..Help::default() });
    assert_eq!(done, Ok(()));
    if let Some(total) = taken.total {
        assert!(total.entries == taken.all.len() as u64 && total.bytes == taken.bytes, "{total:?} {:?}", taken.all.iter().map(|one| (text(&one.0.name), one.0.size, one.1.as_ref().map(|one| one.as_ref().map(Vec::len)))).collect::<Vec<_>>());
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
    holds(name, all(data))
}
fn holds(name: &str, mut found: BTreeMap<String, Content>) -> BTreeMap<String, Content> {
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
#[test]
fn packed_streams() {
    for (name, data) in [("bz2", file!("x.tar.bz2")), ("crc64", file!("crc64.tar.xz")), ("sha", file!("sha.tar.xz")), ("stark", file!("stark.tar.zst")), ("teile", file!("teile.tar.zst"))] {
        assert!(holds_all(name, data).is_empty(), "{name}");
        // A missing end never passes as good.
        for cut in [1, 9, 100] {
            assert!(take(&data[..data.len() - cut]).0.is_err(), "{name} without {cut}");
        }
    }
}
#[test]
fn seven_zip() {
    for (name, data) in [("lzma", file!("lzma.7z")), ("lzma2", file!("lzma2.7z")), ("bcj", file!("bcj.7z")), ("bcj2", file!("bcj2.7z")), ("deflate", file!("deflate.7z")), ("deflate64", file!("deflate64.7z")),
        ("bzip2", file!("bzip2.7z")), ("delta", file!("delta.7z"))] {
        assert!(holds_all(name, data).is_empty(), "{name}");
    }
    let found = all(file!("copy.7z"));
    assert!(found[LONG] == Some(Ok(b"lang\n".to_vec())) && found.contains_key(SPECIAL) && found["Ein Ordner"].is_none());
}
#[test]
fn other_zips() {
    for (name, data) in [("lzma", file!("lzma.zip")), ("bzip2", file!("bzip2.zip")), ("deflate64", file!("deflate64.zip"))] {
        assert!(holds_all(name, data).is_empty(), "{name}");
    }
}
/// What is missing, what is wrong and what is broken are three different things, and nothing is handed over before the question.
#[test]
fn passwords() {
    for (name, data, names) in [("kennwort.7z", file!("kennwort.7z"), false), ("namen.7z", file!("namen.7z"), true), ("alt.zip", file!("alt.zip"), false), ("aes.zip", file!("aes.zip"), false),
        ("aes128.zip", file!("aes128.zip"), false), ("kennwort5.rar", file!("kennwort5.rar"), false), ("namen5.rar", file!("namen5.rar"), true), ("ohnepruefung5.rar", file!("ohnepruefung5.rar"), false),
        ("kennwort3.rar", file!("kennwort3.rar"), false), ("namen3.rar", file!("namen3.rar"), true)] {
        assert!(holds(name, all_with(data, Some("Seestern7"))).is_empty(), "{name}");
        let (done, taken) = take(data);
        assert!(done == Err(if names { Fault::LockedNames } else { Fault::Locked }) && !taken.begun, "{name}: {done:?}");
        for wrong in ["seestern7", "", "Seestern77", "ßß☂"] {
            assert_eq!(take_with(data, Help { password: Some(wrong.as_bytes()), ..Help::default() }).0, Err(Fault::Wrong), "{name}");
        }
        // Damaged further behind: the password was right, and that is what it says.
        let (mut bad, right) = (data.to_vec(), b"Seestern7");
        if name == "aes.zip" {
            let at = bad.windows(8).position(|part| part == b"text.txt").unwrap();
            bad[at + 3000] ^= 1;
            let (done, taken) = take_with(&bad, Help { password: Some(right), ..Help::default() });
            assert!(done.is_ok() && taken.all.iter().filter(|one| one.1 == Some(Err(Fault::Broken))).count() == 1, "{done:?}");
        }
    }
    // RAR 3 calculates long ones in a strange way.
    assert!(holds("long", all_with(file!("langes3.rar"), Some("Ein wirklich langes Kennwort mit Seestern7"))).is_empty());
    // A password too much does no harm.
    assert!(holds("lzma2", all_with(file!("lzma2.7z"), Some("egal"))).is_empty());
}
#[test]
fn cabinets() {
    let wanted = all(include_bytes!("../../test/ohne.cab"));
    assert!(wanted.len() == 4 && wanted.values().all(|one| matches!(one, Some(Ok(_)))) && wanted.contains_key("sub\\code.bin"), "{:?}", wanted.keys());
    assert!(all(include_bytes!("../../test/zip.cab")) == wanted && all(include_bytes!("../../test/lzx.cab")) == wanted);
}
#[test]
fn guessed() {
    // The small memory of the second one fills up again and again.
    for (name, data) in [("ppmd", file!("ppmd.7z")), ("ppmd small", file!("ppmdklein.7z")), ("rar", file!("geraten.rar"))] {
        assert!(holds_all(name, data).is_empty(), "{name}");
    }
}
#[test]
fn rar() {
    for (name, data) in [("neu", file!("neu.rar")), ("alt", file!("alt.rar"))] {
        assert!(holds_all(name, data).is_empty(), "{name}");
    }
    let plain = all(file!("neu.rar"));
    let (Some(Ok(lines)), Some(Ok(code))) = (&plain["text.txt"], &plain["code.bin"]) else { panic!() };
    for (name, data) in [("dicht", file!("dicht.rar")), ("sieben", file!("sieben.rar")), ("altdicht", file!("altdicht.rar"))] {
        let more = holds_all(name, data);
        let mixed = [&lines[lines.len() - 9000..lines.len() - 3000], b".", &code[9000..12000]].concat();
        assert!(more.len() == 2 && more["nochmal.txt"] == Some(Ok(mixed)) && more["noch ein.txt"] == Some(Ok(code[5000..9000].to_vec())), "{name}");
    }
}
#[test]
fn rar_in_parts() {
    for parts in [[&file!("teile5.part1.rar")[..], file!("teile5.part2.rar"), file!("teile5.part3.rar"), file!("teile5.part4.rar")], [file!("alt.part01.rar"), file!("alt.part02.rar"), file!("alt.part03.rar"), b"no RAR"]] {
        let starts: Vec<u64> = parts.iter().scan(0, |at, part| Some(core::mem::replace(at, *at + part.len() as u64))).skip(1).collect();
        let (done, taken) = take_with(&parts.concat(), Help { parts: &starts, password: None });
        assert_eq!(done, Ok(()));
        assert!(holds("parts", taken.all.into_iter().map(|(entry, content)| (text(&entry.name), content)).collect()).is_empty());
        // The last one is missing, then the first one.
        let (done, taken) = take_with(&parts[..2].concat(), Help { parts: &starts[..1], password: None });
        assert!(done == Ok(()) && taken.all.last().unwrap().1 == Some(Err(Fault::Part)), "{done:?}");
        let (_, taken) = take_with(&parts[1..3].concat(), Help { parts: &[parts[1].len() as u64], password: None });
        assert_eq!(taken.all[0].1, Some(Err(Fault::Part)));
    }
}
impl zip::Target for Memory {
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let end = at as usize + data.len();
        self.0.resize(self.0.len().max(end), 0);
        self.0[at as usize..end].copy_from_slice(data);
        Ok(())
    }
}
/// The usual content, packed by us: as ZIP or 7z, with a password and perhaps with hidden names
fn packed(seven: bool, lock: Option<(&[u8], bool)>) -> Vec<u8> {
    let content = all(file!("lzma2.7z"));
    let (mut target, mut seed) = (Memory(Vec::new()), 1u8);
    let mut random = |out: &mut [u8]| out.iter_mut().for_each(|byte| {
        seed = seed.wrapping_mul(73).wrapping_add(41);
        *byte = seed;
    });
    let secret = lock.map(|lock| krypto::Secret::new(lock.0));
    fn parts(data: &[u8]) -> impl FnMut(&mut Vec<u8>) -> Got + use<'_> {
        let mut parts = data.chunks(50_001);
        move |part| Ok(part.extend(parts.next().unwrap_or_default()))
    }
    let size = if seven {
        let mut writer = pack::Writer::new(&mut target, secret.as_ref().map(|secret| (secret, lock.unwrap().1, &mut random as crypt::Mixer)));
        for (name, data) in &content {
            let mut read = data.as_ref().map(|data| parts(data.as_ref().unwrap()));
            writer.add(&units(name), 0x01d6_8b00_0000_0000, read.as_mut().map(|read| read as _)).unwrap();
        }
        // One that cannot be read to its end leaves nothing behind.
        let mut first = true;
        assert!(writer.add(&units("weg"), 0, Some(&mut |part| if core::mem::take(&mut first) { Ok(part.extend([1; 100])) } else { Err(Fault::Disk(5)) })).is_err());
        writer.finish()
    } else {
        let mut writer = zip::Writer::new(&mut target);
        if let Some(secret) = secret {
            writer.lock(secret, &mut random);
        }
        for (name, data) in &content {
            let mut read = data.as_ref().map(|data| parts(data.as_ref().unwrap()));
            writer.add(&units(name), 0x5d98_7080, read.as_mut().map(|read| read as _)).unwrap();
        }
        writer.finish()
    }.unwrap();
    assert_eq!(size, target.0.len() as u64);
    target.0
}
#[test]
fn packs() {
    assert!(holds_all("7z", &packed(true, None)).is_empty() && holds_all("zip", &packed(false, None)).is_empty());
    for (seven, names) in [(true, false), (true, true), (false, false)] {
        let data = packed(seven, Some(("Süß☂7".as_bytes(), names)));
        assert!(holds("locked", all_with(&data, Some("Süß☂7"))).is_empty());
        assert_eq!(take(&data).0, Err(if names { Fault::LockedNames } else { Fault::Locked }));
        assert_eq!(take_with(&data, Help { password: Some(b"falsch"), ..Help::default() }).0, Err(Fault::Wrong));
        let shows = data.windows(8).any(|part| part == b"text.txt") || data.windows(8).any(|part| part == b"t\0e\0x\0t\0");
        assert_eq!(shows, !names);
    }
}
/// Other programs write umlauts in a ZIP their own way.
#[test]
fn spelled_passwords() {
    for bytes in ["Süß7".as_bytes(), b"S\xfc\xdf7", b"S\x81\xe17"] {
        let data = packed(false, Some((bytes, false)));
        assert!(holds("spelled", all_with(&data, Some("Süß7"))).is_empty());
        assert_eq!(take_with(&data, Help { password: Some("Süs7".as_bytes()), ..Help::default() }).0, Err(Fault::Wrong));
    }
}
/// Writes the same archives for other programs to look at.
#[test]
#[ignore]
fn packs_outside() {
    let to = std::env::var("ZIEL").unwrap();
    for (name, seven, lock) in [("frei.7z", true, None), ("frei.zip", false, None), ("zu.7z", true, Some(("Seestern7".as_bytes(), false))), ("namen.7z", true, Some(("Seestern7".as_bytes(), true))), ("zu.zip", false, Some(("Seestern7".as_bytes(), false)))] {
        std::fs::write(format!("{to}/{name}"), packed(seven, lock)).unwrap();
    }
}
#[test]
fn strengths() {
    for (password, wanted) in [("", "sehr schwach"), ("aaaaaaaaaaaaaaaaaaaa", "sehr schwach"), ("Seestern7", "in Ordnung"), ("Passwort1234", "sehr schwach"), ("seestern", "schwach"), ("Vier Möwen tragen 3 Hüte!", "sehr stark")] {
        assert_eq!(pack::strength(password), wanted, "{password}");
    }
}
/// Packs the same way as PPMd unpacks: whoever asks for the next letter gets the answer that leads to the one we want.
#[derive(Default)]
struct Packer {
    wanted: u8,
    place: Option<(u32, u32)>,
    low: u32,
    range: u32,
    out: Vec<u8>,
}
impl ppmd::Range for Packer {
    fn part(&mut self, total: u32) -> Got<u32> {
        self.range /= total;
        Ok(self.place.map_or(total - 1, |place| place.0))
    }
    fn take(&mut self, start: u32, size: u32) -> Got {
        self.low = self.low.wrapping_add(start * self.range);
        self.range *= size;
        loop {
            if (self.low ^ self.low.wrapping_add(self.range)) >= 1 << 24 {
                if self.range >= 1 << 15 {
                    return Ok(());
                }
                self.range = self.low.wrapping_neg() & 0x7fff;
            }
            self.out.push((self.low >> 24) as u8);
            (self.low, self.range) = (self.low << 8, self.range << 8);
        }
    }
    fn bit(&mut self, size: u32) -> Got<bool> {
        self.range >>= 14;
        let other = self.place.is_none();
        if other { self.take(size, (1 << 14) - size)? } else { self.take(0, size)? }
        Ok(other)
    }
    fn show(&mut self, letters: &mut dyn Iterator<Item = (u8, u32)>) {
        let mut start = 0;
        self.place = Iterator::find_map(&mut &mut *letters, |(letter, size)| {
            start += size;
            (letter == self.wanted).then_some((start - size, size))
        });
    }
}
/// Writes the packed text for `geraten.rar`, the rest around it comes from elsewhere.
#[test]
#[ignore]
fn packs_guesses() {
    let data = std::fs::read(std::env::var("ARCHIV").unwrap()).unwrap();
    let mut model = ppmd::Ppmd::new(8, 1 << 20).unwrap();
    let mut packer = Packer { range: u32::MAX, ..Packer::default() };
    let mut put = |letters: &[u8]| letters.iter().for_each(|&letter| {
        packer.wanted = letter;
        assert_eq!(model.read(&mut packer), Ok(Some(letter)));
    });
    // Everything that can follow the escape: itself, a repetition of one letter, one from further back, and the end
    let mut at = 0;
    while at < data.len() {
        let same = data[at..].iter().take(259).take_while(|&&byte| at > 0 && byte == data[at - 1]).count();
        let far = if at >= 3000 { data[at..].iter().zip(&data[at - 3000..]).take(287).take_while(|two| two.0 == two.1).count() } else { 0 };
        if same >= 4 {
            put(&[2, 5, same as u8 - 4]);
            at += same;
        } else if far >= 32 {
            put(&[2, 4, 0, (2998 >> 8) as u8, 2998u16 as u8, (far - 32) as u8]);
            at += far;
        } else {
            put(if data[at] == 2 { &[2, 1] } else { &data[at..=at] });
            at += 1;
        }
    }
    put(&[2, 2]);
    (0..4).for_each(|_| {
        packer.out.push((packer.low >> 24) as u8);
        packer.low <<= 8;
    });
    // Order 8 with a fresh model of 1 MB
    std::fs::write(std::env::var("ZIEL").unwrap(), [&[0x80 | 0x20 | 7, 0][..], &packer.out].concat()).unwrap();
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
    for data in [file!("lzma.7z"), file!("lzma2.7z"), file!("bcj2.7z"), file!("bzip2.7z"), file!("deflate64.zip"), file!("lzma.zip"), file!("copy.7z")] {
        damaged(data, 300, true);
    }
    for data in [file!("x.tar.bz2"), file!("sha.tar.xz"), file!("crc64.tar.xz"), file!("stark.tar.zst"), file!("teile.tar.zst"), file!("zip.cab"), file!("lzx.cab"), file!("neu.rar"), file!("dicht.rar"), file!("sieben.rar"), file!("alt.rar"), file!("altdicht.rar"), file!("geraten.rar"), file!("ppmd.7z")] {
        damaged(data, 300, false);
    }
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
    assert!(part(&units("a.7z.001"), 1) == Some(units("a.7z.002")) && part(&units("a.7z.001"), 99) == Some(units("a.7z.100")) && part(&units("a.7z.001"), 5000).is_none() && part(&units("a.7z"), 1).is_none());
    let next = |name: &str, number| part(&units(name), number).map(|name| text(&name));
    assert!(next("a.rar", 1).as_deref() == Some("a.r00") && next("a.rar", 101).as_deref() == Some("a.s00") && next("a.part1.rar", 9).as_deref() == Some("a.part10.rar") && next("a.part01.RAR", 1).as_deref() == Some("a.part02.rar"));
    assert!(is_known(&units("a.part001.rar")) && !is_known(&units("a.part2.rar")) && text(stem(&units("a.part01.rar"))) == "a" && text(stem(&units("a.part.rar"))) == "a.part");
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
        let password = var("KENNWORT").ok().filter(|password| !password.is_empty());
        let done = unpack(&mut Disk(fs::File::open(from).unwrap()), Help { password: password.as_deref().map(str::as_bytes), ..Help::default() }, &mut folder);
        println!("{done:?}, {} not good, {:?}", folder.2, begun.elapsed());
    }
}
