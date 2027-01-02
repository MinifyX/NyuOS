// SPDX-License-Identifier: GPL-2.0-or-later
//! ZIP-Archive lesen und schreiben, nach der öffentlichen Beschreibung APPNOTE. Ein Archiv kann von überall her kommen: Jede Länge
//! und jede Stelle darin gilt erst nach einer Prüfung, und kein Name darf aus dem Zielordner hinausführen.
use crate::{archive::crypt::{Mixer, Seal}, deflate::{self, Deflate, Stop}, names::*, stream::{huge, long, word}, Path};
use alloc::{string::String, vec, vec::Vec};
use krypto::Secret;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END_64: u32 = 0x0606_4b50;
const LOCATOR_64: u32 = 0x0706_4b50;
/// Mehr Einträge und ein längeres Verzeichnis gibt es in keinem sinnvollen Archiv.
const MOST_ITEMS: u64 = 1 << 20;
const MOST_LIST: u64 = 256 << 20;
const PART: usize = 64 << 10;
/// Size of the extra field for AES
const SEALED: u64 = 11;
/// Der Name steht in UTF-8 da.
const UTF_8: u16 = 0x800;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fault {
    /// Kein Archiv oder beschädigt
    Broken,
    /// Mit Kennwort
    Locked,
    /// The same, and without it not even the names can be read.
    LockedNames,
    /// The password does not fit.
    Wrong,
    /// We do not know this kind of encryption.
    Cipher,
    /// Diese Art zu packen kennen wir nicht.
    Method,
    /// Der Name geht nicht oder führt aus dem Ordner hinaus.
    Name,
    /// Größer als angegeben, oder Einträge teilen sich dieselben Daten.
    Bomb,
    /// A link or a device, we never create those.
    Link,
    /// Needs more memory than we give it.
    Memory,
    /// Another part of the archive is missing.
    Part,
    /// Fehlernummer des Datenträgers
    Disk(u32),
}
pub trait Source {
    fn size(&self) -> u64;
    /// Füllt `target` ganz.
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32>;
}
pub trait Target {
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32>;
}
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    /// Ab dem Zielordner, mit `\` dazwischen. Bei `Fault::Name` so, wie er dasteht.
    pub name: Path,
    pub folder: bool,
    pub size: u64,
    pub packed: u64,
    /// Geändert, Datum oben, Uhrzeit unten, wie bei DOS
    pub time: u32,
    /// Warum er sich nicht entpacken lässt
    pub fault: Option<Fault>,
    pub method: u16,
    pub flags: u16,
    pub sum: u32,
    /// With AES: version, strength and the real method
    pub aes: Option<(u16, u8, u16)>,
    /// Wo sein Kopf vor den Daten beginnt
    pub at: u64,
}

const fn sums() -> [u32; 256] {
    let (mut all, mut i) = ([0; 256], 0);
    while i < 256 {
        let (mut value, mut bit) = (i as u32, 0);
        while bit < 8 {
            value = if value & 1 != 0 { 0xedb8_8320 ^ value >> 1 } else { value >> 1 };
            bit += 1;
        }
        all[i] = value;
        i += 1;
    }
    all
}
static SUMS: [u32; 256] = sums();
/// CRC-32, weitergerechnet. Der Anfang ist 0.
pub fn sum(old: u32, data: &[u8]) -> u32 {
    !data.iter().fold(!old, |sum, &byte| SUMS[usize::from(sum as u8 ^ byte)] ^ sum >> 8)
}
fn load(source: &mut dyn Source, at: u64, size: u64) -> Result<Vec<u8>, Fault> {
    if at.checked_add(size).is_none_or(|end| end > source.size()) {
        return Err(Fault::Broken);
    }
    let mut data = vec![0; size as usize];
    source.read(at, &mut data).map_err(Fault::Disk)?;
    Ok(data)
}
/// Codepage 850, so stehen Namen ohne Kennung bei uns da.
pub const OLD: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
/// Prüft jeden Teil eines Namens. `None`: führt hinaus oder geht nicht.
pub fn inner(name: &str) -> Option<Path> {
    let name = name.strip_suffix(['/', '\\']).unwrap_or(name);
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|&part| part != ".").collect();
    (!parts.is_empty() && parts.iter().all(|part| check(part).is_ok())).then(|| units(&parts.join("\\")))
}
/// Findet das Ende des Verzeichnisses. Dahinter darf nur noch eine Bemerkung stehen.
fn find_end(source: &mut dyn Source) -> Result<(u64, Vec<u8>), Fault> {
    let size = source.size().min(22 + 0xffff);
    let start = source.size() - size;
    let tail = load(source, start, size)?;
    (0..tail.len().saturating_sub(21)).rev().find(|&at| long(&tail, at) == Ok(END) && word(&tail, at + 20).is_ok_and(|note| at + 22 + usize::from(note) == tail.len()))
        .map(|at| (start + at as u64, tail[at..].to_vec())).ok_or(Fault::Broken)
}
/// Das Verzeichnis eines Archivs, so wie es in der Datei steht
pub struct Directory {
    pub start: u64,
    pub data: Vec<u8>,
    count: u64,
    /// So viel steht vor dem Archiv.
    pub shift: u64,
}
impl Directory {
    /// Die Einträge der Reihe nach, jeder mit seinem Namen und ganz
    pub fn records(&self) -> impl Iterator<Item = Result<(&[u8], &[u8]), Fault>> {
        let mut at = 0;
        (0..self.count).map(move |_| {
            let head = self.data.get(at..at + 46).ok_or(Fault::Broken)?;
            let [name, extra, note] = [word(head, 28)?, word(head, 30)?, word(head, 32)?].map(usize::from);
            let whole = self.data.get(at..at + 46 + name + extra + note).filter(|_| long(head, 0) == Ok(CENTRAL)).ok_or(Fault::Broken)?;
            at += whole.len();
            Ok((&whole[46..46 + name], whole))
        })
    }
}
/// Alle Einträge. Einer, der nicht geht, sagt warum, die anderen gehen trotzdem.
pub fn list(source: &mut dyn Source) -> Result<Vec<Item>, Fault> {
    items(&directory(source)?)
}
pub fn directory(source: &mut dyn Source) -> Result<Directory, Fault> {
    let (mut end_at, end) = find_end(source)?;
    let (mut count, mut size, mut start) = (u64::from(word(&end, 10)?), u64::from(long(&end, 12)?), u64::from(long(&end, 16)?));
    let mut disks = (u32::from(word(&end, 4)?), u32::from(word(&end, 6)?));
    if count == 0xffff || size == 0xffff_ffff || start == 0xffff_ffff {
        let place = end_at.checked_sub(20).ok_or(Fault::Broken)?;
        let locator = load(source, place, 20)?;
        if long(&locator, 0)? == LOCATOR_64 {
            end_at = huge(&locator, 8)?;
            let more = load(source, end_at, 56)?;
            if long(&more, 0)? != END_64 {
                return Err(Fault::Broken);
            }
            disks = (long(&more, 16)?, long(&more, 20)?);
            (count, size, start) = (huge(&more, 32)?, huge(&more, 40)?, huge(&more, 48)?);
        }
    }
    // Archive über mehrere Datenträger gibt es nicht mehr.
    if disks != (0, 0) || count > MOST_ITEMS || size > MOST_LIST {
        return Err(Fault::Broken);
    }
    // Vor dem Archiv darf etwas stehen, etwa ein Programm, das sich selbst entpackt.
    let shift = end_at.checked_sub(size).and_then(|at| at.checked_sub(start)).ok_or(Fault::Broken)?;
    Ok(Directory { start: start + shift, data: load(source, start + shift, size)?, count, shift })
}
pub fn items(directory: &Directory) -> Result<Vec<Item>, Fault> {
    let shift = directory.shift;
    let mut items = Vec::with_capacity((directory.count as usize).min(directory.data.len() / 46));
    for record in directory.records() {
        let (raw, whole) = record?;
        let (head, rest) = whole.split_at(46);
        let (name_size, extra_size) = (raw.len(), usize::from(word(head, 30)?));
        let (flags, method, attributes) = (word(head, 8)?, word(head, 10)?, long(head, 38)?);
        let mut numbers = [long(head, 24)?, long(head, 20)?, long(head, 42)?].map(u64::from);
        let mut extra = &rest[name_size..name_size + extra_size];
        let mut aes = None;
        while let (Ok(kind), Ok(length)) = (word(extra, 0), word(extra, 2)) {
            let block = extra.get(4..4 + usize::from(length)).ok_or(Fault::Broken)?;
            if kind == 1 {
                // Hier steht nur, was oben nicht hineinpasste.
                for (i, number) in numbers.iter_mut().filter(|number| **number == 0xffff_ffff).enumerate() {
                    *number = huge(block, 8 * i)?;
                }
            }
            if kind == 0x9901 && block.len() >= 7 {
                aes = Some((word(block, 0)?, block[4], word(block, 5)?));
            }
            extra = &extra[4 + usize::from(length)..];
        }
        let written: String = match core::str::from_utf8(raw) {
            Ok(name) if flags & UTF_8 != 0 || raw.is_ascii() => name.into(),
            _ => raw.iter().map(|&byte| if byte < 128 { byte.into() } else { OLD.chars().nth(usize::from(byte) - 128).unwrap_or('_') }).collect(),
        };
        let folder = written.ends_with(['/', '\\']) || attributes & 0x10 != 0 && numbers[0] == 0;
        let name = inner(&written);
        let fault = if name.is_none() { Some(Fault::Name) } else if flags & 1 != 0 { Some(Fault::Locked) } else if !matches!(method, 0 | 8) {
            Some(Fault::Method)
        } else if method == 0 && numbers[0] != numbers[1] { Some(Fault::Broken) } else { None };
        items.push(Item { name: name.unwrap_or_else(|| units(&written)), folder, size: numbers[0], packed: numbers[1],
            time: u32::from(word(head, 14)?) << 16 | u32::from(word(head, 12)?), fault, method, flags, sum: long(head, 16)?, aes,
            at: numbers[2].checked_add(shift).ok_or(Fault::Broken)? });
    }
    // Zeigen viele Einträge auf dieselben Daten, wird aus wenig beliebig viel.
    let mut places: Vec<(u64, u64)> = items.iter().map(|item| (item.at, item.at.saturating_add(30).saturating_add(item.packed))).collect();
    places.sort_unstable();
    if places.windows(2).any(|two| two[0].1 > two[1].0) || places.last().is_some_and(|last| last.1 > directory.start) {
        return Err(Fault::Bomb);
    }
    Ok(items)
}
/// Wo die Daten eines Eintrags anfangen
pub fn data_at(source: &mut dyn Source, item: &Item) -> Result<u64, Fault> {
    let head = load(source, item.at, 30)?;
    if long(&head, 0)? != LOCAL || word(&head, 8)? != item.method {
        return Err(Fault::Broken);
    }
    Ok(item.at + 30 + u64::from(word(&head, 26)?) + u64::from(word(&head, 28)?))
}
impl Item {
    /// Liegt er ungepackt im Archiv?
    pub fn is_plain(&self) -> bool {
        self.method == 0
    }
}
/// Entpackt einen Eintrag. `out` bekommt die Stücke der Reihe nach, nie mehr als angegeben.
pub fn unpack(source: &mut dyn Source, item: &Item, out: &mut dyn FnMut(&[u8]) -> Result<(), Fault>) -> Result<(), Fault> {
    if let Some(fault) = item.fault {
        return Err(fault);
    }
    let mut at = data_at(source, item)?;
    let end = at.checked_add(item.packed).ok_or(Fault::Broken)?;
    let mut more = |part: &mut Vec<u8>| {
        *part = load(source, at, (end - at).min(PART as u64))?;
        at += part.len() as u64;
        Ok(())
    };
    let (mut done, mut check) = (0, 0);
    let mut take = |part: &[u8]| {
        done += part.len() as u64;
        if done > item.size {
            return Err(Fault::Bomb);
        }
        check = sum(check, part);
        out(part)
    };
    if item.method == 8 {
        deflate::inflate(&mut more, &mut take).map_err(|stop| match stop {
            Stop::Broken => Fault::Broken,
            Stop::Other(fault) => fault,
        })?;
    } else {
        let mut part = Vec::new();
        while { more(&mut part)?; !part.is_empty() } {
            take(&part)?;
        }
    }
    if done == item.size && check == item.sum { Ok(()) } else { Err(Fault::Broken) }
}

/// Schreibt ein neues Archiv. Ab 4 GB geht es nicht, mehr fasst auch keine Datei auf unseren Datenträgern.
pub struct Writer<'a> {
    target: &'a mut dyn Target,
    at: u64,
    central: Vec<u8>,
    count: u64,
    lock: Option<(Secret, Mixer<'a>)>,
}
pub const TOO_BIG: Fault = Fault::Disk(223); // ERROR_FILE_TOO_LARGE
impl<'a> Writer<'a> {
    pub fn new(target: &'a mut dyn Target) -> Self {
        Writer { target, at: 0, central: Vec::new(), count: 0, lock: None }
    }
    /// From now on the files are encrypted with AES-256. Their names stay readable, the format knows no other way.
    pub fn lock(&mut self, password: Secret, random: Mixer<'a>) {
        self.lock = Some((password, random));
    }
    /// `name` ab dem Archiv mit `\` dazwischen. `read` legt das nächste Stück ab, höchstens `deflate::BLOCK`, ein leeres ist das Ende.
    /// Ohne `read` ist es ein Ordner.
    pub fn add(&mut self, name: &[u16], time: u32, read: Option<&mut dyn FnMut(&mut Vec<u8>) -> Result<(), Fault>>) -> Result<(), Fault> {
        let mut path = text(name).replace('\\', "/");
        if read.is_none() {
            path.push('/');
        }
        let name_size = u16::try_from(path.len()).map_err(|_| Fault::Name)?;
        let (start, folder) = (self.at, read.is_none());
        let mut seal = self.lock.as_mut().filter(|_| !folder).map(|(password, random)| Seal::new(password, random));
        let data = start + 30 + u64::from(name_size) + if seal.is_some() { SEALED } else { 0 };
        let (mut size, mut check, mut at) = (0u64, 0, data);
        if let Some(read) = read {
            let (mut packer, mut part, mut next) = (Deflate::default(), Vec::new(), Vec::new());
            read(&mut part)?;
            if let Some((_, head)) = &seal {
                self.target.write(at, head).map_err(Fault::Disk)?;
                at += head.len() as u64;
            }
            loop {
                next.clear();
                if !part.is_empty() {
                    read(&mut next)?;
                }
                size += part.len() as u64;
                check = sum(check, &part);
                packer.add(&part, next.is_empty());
                if let Some((seal, _)) = &mut seal {
                    seal.pass(&mut packer.out);
                }
                self.target.write(at, &packer.out).map_err(Fault::Disk)?;
                at += packer.out.len() as u64;
                packer.out.clear();
                if at.max(size) >= u64::from(u32::MAX) {
                    return Err(TOO_BIG);
                }
                if next.is_empty() {
                    break;
                }
                core::mem::swap(&mut part, &mut next);
            }
        }
        let sealed = seal.is_some();
        if let Some((seal, _)) = seal {
            self.target.write(at, &seal.finish()).map_err(Fault::Disk)?;
            at += 10;
        }
        self.end(&path, if folder { 0 } else { 8 }, time, (size, at - data), check, sealed)
    }
    /// Legt etwas Kleines ungepackt hinein. Manche Formate wollen so einen Eintrag ganz am Anfang, damit man sie daran erkennt.
    pub fn add_plain(&mut self, name: &str, time: u32, data: &[u8]) -> Result<(), Fault> {
        self.target.write(self.at + 30 + name.len() as u64, data).map_err(Fault::Disk)?;
        self.end(name, 0, time, (data.len() as u64, data.len() as u64), sum(0, data), false)
    }
    /// Der Kopf vor den Daten, die schon geschrieben sind, und die Zeile im Verzeichnis
    fn end(&mut self, path: &str, method: u16, time: u32, (size, packed): (u64, u64), check: u32, sealed: bool) -> Result<(), Fault> {
        let (name_size, start, folder) = (u16::try_from(path.len()).map_err(|_| Fault::Name)?, self.at, path.ends_with('/'));
        let mut shared = Vec::new();
        // Encrypted: version 5.1, and the real method stands in an extra field. The sum is left out, it would tell something about the content.
        let (version, flags, shown, check) = if sealed { (51u16, UTF_8 | 1, 99, 0) } else { (20, UTF_8, method, check) };
        let extra: Vec<u8> = if sealed { [0x9901u16, 7, 2, u16::from_le_bytes(*b"AE")].iter().flat_map(|value| value.to_le_bytes()).chain([3]).chain(method.to_le_bytes()).collect() } else { Vec::new() };
        shared.extend([version, flags, shown, time as u16, (time >> 16) as u16].iter().flat_map(|value| value.to_le_bytes()));
        shared.extend([check, packed as u32, size as u32].iter().flat_map(|value| value.to_le_bytes()));
        shared.extend([name_size, extra.len() as u16].iter().flat_map(|value| value.to_le_bytes()));
        self.target.write(start, &[&LOCAL.to_le_bytes(), &shared[..], path.as_bytes(), &extra].concat()).map_err(Fault::Disk)?;
        self.central.extend(CENTRAL.to_le_bytes());
        self.central.extend(version.to_le_bytes());
        self.central.extend(shared);
        // Bemerkung, Datenträger, innere Merkmale, dann die des Dateisystems und die Stelle
        self.central.extend([0; 6]);
        self.central.extend([if folder { 0x10 } else { 0x20u32 }, start as u32].iter().flat_map(|value| value.to_le_bytes()));
        self.central.extend(path.as_bytes());
        self.central.extend(&extra);
        (self.at, self.count) = (start + 30 + u64::from(name_size) + extra.len() as u64 + packed, self.count + 1);
        Ok(())
    }
    /// Schreibt das Verzeichnis. Liefert die ganze Größe.
    pub fn finish(self) -> Result<u64, Fault> {
        let (count, size) = (u16::try_from(self.count).ok().filter(|&count| count < 0xffff).ok_or(TOO_BIG)?, self.central.len() as u64);
        if self.at + size >= u64::from(u32::MAX) {
            return Err(TOO_BIG);
        }
        let mut data = self.central;
        data.extend(END.to_le_bytes());
        data.extend([0, 0, count, count].iter().flat_map(|value| value.to_le_bytes()));
        data.extend([size as u32, self.at as u32].iter().flat_map(|value| value.to_le_bytes()));
        data.extend([0; 2]);
        self.target.write(self.at, &data).map_err(Fault::Disk)?;
        Ok(self.at + data.len() as u64)
    }
}

#[cfg(test)]
mod test {
    use super::*;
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
    impl Target for Memory {
        fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
            let end = at as usize + data.len();
            self.0.resize(self.0.len().max(end), 0);
            self.0[at as usize..end].copy_from_slice(data);
            Ok(())
        }
    }
    const TIME: u32 = 0x5d98_7080;
    fn pack(files: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
        let mut memory = Memory(Vec::new());
        let mut writer = Writer::new(&mut memory);
        for (name, data) in files {
            match data {
                Some(data) => {
                    let mut parts = data.chunks(deflate::BLOCK);
                    let mut read = |part: &mut Vec<u8>| Ok(part.extend(parts.next().unwrap_or_default()));
                    writer.add(&units(name), TIME, Some(&mut read)).unwrap();
                }
                None => writer.add(&units(name), TIME, None).unwrap(),
            }
        }
        let size = writer.finish().unwrap();
        assert_eq!(size, memory.0.len() as u64);
        memory.0
    }
    fn all(data: &[u8]) -> Result<Vec<(String, Result<Vec<u8>, Fault>)>, Fault> {
        let mut memory = Memory(data.to_vec());
        Ok(list(&mut memory)?.iter().map(|item| {
            let mut found = Vec::new();
            let done = unpack(&mut memory, item, &mut |part| Ok(found.extend(part)));
            (text(&item.name), done.map(|()| found))
        }).collect())
    }
    fn noise(size: usize, range: u32) -> Vec<u8> {
        let mut state = 0x1234_5678u32;
        (0..size).map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state % range) as u8
        }).collect()
    }
    #[test]
    fn there_and_back() {
        let long = "Der Mietvertrag gilt ab dem ersten Januar. ".repeat(9000).into_bytes();
        let files: Vec<(&str, Vec<u8>)> = vec![("leer.txt", vec![]), ("a.txt", b"a".to_vec()), ("Unterordner\\größe ☂.txt", long.clone()), ("rauschen.bin", noise(300_000, 256)),
            ("vier.bin", noise(200_000, 4)), ("null.bin", vec![0; 1_000_000]), ("block.bin", noise(2 * deflate::BLOCK, 90)), ("eins.bin", noise(deflate::BLOCK + 1, 200))];
        let mut given: Vec<(&str, Option<&[u8]>)> = files.iter().map(|one| (one.0, Some(&one.1[..]))).collect();
        given.push(("leerer Ordner", None));
        let packed = pack(&given);
        let found = all(&packed).unwrap();
        for (one, (name, data)) in found.iter().zip(&files) {
            assert!(one.0 == *name && one.1.as_ref() == Ok(data), "{name}");
        }
        let items = list(&mut Memory(packed)).unwrap();
        assert!(items[8].folder && items[8].name == units("leerer Ordner") && !items[2].folder && items[2].time == TIME);
        assert!(items[2].packed < long.len() as u64 / 50 && items[3].packed < 300_100 && items[4].packed < 60_000 && items[5].packed < 2000, "{items:?}");
        // Leer geht auch.
        assert_eq!(all(&pack(&[])), Ok(vec![]));
        // Davor kann etwas stehen.
        let mut program = b"MZ irgendein Programm".to_vec();
        program.extend(pack(&[("a.txt", Some(b"hallo"))]));
        assert_eq!(all(&program).unwrap(), [("a.txt".to_owned(), Ok(b"hallo".to_vec()))]);
    }
    #[test]
    fn names_stay_inside() {
        for (name, wanted) in [("a/b.txt", Some("a\\b.txt")), ("./a", Some("a")), ("a\\b/", Some("a\\b")), ("../a", None), ("a/../../b", None), ("/a", None), ("\\\\server\\a", None),
            ("C:\\a", None), ("C:a", None), ("a/b:c", None), ("a//b", None), ("", None), (".", None), ("..", None), ("a/NUL", None), ("com1.txt", None), ("a./b", None), ("a\0b", None),
            ("a\u{1}b", None), ("...", None), ("a /b", None)] {
            assert_eq!(inner(name).map(|name| text(&name)).as_deref(), wanted, "{name:?}");
        }
        // Derselbe lange Name im fertigen Archiv
        let mut packed = pack(&[("xx/xx/boese.txt", Some(b"nein")), ("gut.txt", Some(b"ja"))]);
        while let Some(at) = packed.windows(5).position(|part| part == b"xx/xx") {
            packed[at..at + 5].copy_from_slice(b"../..");
        }
        assert_eq!(all(&packed).unwrap(), [("../../boese.txt".to_owned(), Err(Fault::Name)), ("gut.txt".to_owned(), Ok(b"ja".to_vec()))]);
    }
    #[test]
    fn bombs() {
        let packed = pack(&[("a", Some(&[7; 100_000])), ("b", Some(b"b"))]);
        let list_at = packed.windows(4).position(|part| part == CENTRAL.to_le_bytes()).unwrap();
        // Größer als angegeben
        let mut small = packed.clone();
        small[list_at + 24..][..4].copy_from_slice(&1000u32.to_le_bytes());
        assert_eq!(all(&small).unwrap()[0].1, Err(Fault::Bomb));
        // Beide zeigen auf dieselben Daten.
        let mut shared = packed.clone();
        shared[list_at + 47 + 42..][..4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(all(&shared), Err(Fault::Bomb));
        // Mehr Einträge, als da sind
        let mut many = packed.clone();
        let end = many.len() - 12;
        many[end..end + 2].copy_from_slice(&900u16.to_le_bytes());
        assert_eq!(all(&many), Err(Fault::Broken));
        // Mit Kennwort und mit einer unbekannten Art
        let mut locked = packed.clone();
        locked[list_at + 8] |= 1;
        assert_eq!(all(&locked).unwrap()[0].1, Err(Fault::Locked));
        let mut other = packed;
        other[list_at + 10] = 12;
        assert_eq!(all(&other).unwrap()[0].1, Err(Fault::Method));
    }
    /// Jedes kaputte Byte und jedes fehlende Ende: kein Absturz, und was als gut gilt, stimmt auch.
    #[test]
    fn broken() {
        let (first, second) = (noise(3000, 9), b"noch eine".to_vec());
        let packed = pack(&[("a.bin", Some(&first)), ("b.txt", Some(&second)), ("c", None)]);
        let right = |found: Result<Vec<(String, Result<Vec<u8>, Fault>)>, Fault>| for (_, data) in found.unwrap_or_default() {
            assert!(data.as_ref().map_or(true, |data| *data == first || *data == second || data.is_empty()));
        };
        for at in 0..packed.len() {
            for change in [1, 0x80, 0xff] {
                let mut bad = packed.clone();
                bad[at] ^= change;
                right(all(&bad));
            }
            right(all(&packed[..at]));
        }
        for seed in 0..200 {
            let mut bad = packed.clone();
            let more = noise(seed + 30, 256);
            more[seed..].chunks(3).for_each(|three| bad[(usize::from(three[0]) << 8 | usize::from(three[1])) % packed.len()] = three.get(2).copied().unwrap_or(0));
            right(all(&bad));
        }
    }
}
