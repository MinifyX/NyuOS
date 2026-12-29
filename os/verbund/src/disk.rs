// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Format auf dem Datenträger. Vorn steht der Kopf, dahinter liegen gleich große Sektoren. Eine Tabelle nennt zu jedem den nächsten.
//!
//! Geschrieben wird nur in Sektoren, die der gültige Stand nicht braucht, und erst ganz am Ende der neue Kopf. Bricht das Schreiben ab, gilt
//! einfach noch der alte Stand.
use crate::{tree::{Folder, Item, Name, Page, Pages, Stream, DEEPEST}, Fault, Result};
use alloc::{sync::Arc, vec, vec::Vec};

const MAGIC: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
/// So viele Bytes vom Anfang reichen, um eine Verbunddatei zu erkennen.
pub const HEAD: usize = 512;
const FREE: u32 = u32::MAX;
const END: u32 = 0xffff_fffe;
const TABLE: u32 = 0xffff_fffd;
const TABLES: u32 = 0xffff_fffc;
/// Ab hier sind Nummern keine Sektoren mehr.
const LAST: u32 = 0xffff_fffa;
const NOBODY: u32 = u32::MAX;
/// So viele Teile der Tabelle nennt der Kopf selbst.
const IN_HEAD: usize = 109;
/// Kleinere Ströme liegen in Stücken zu 64 Bytes in einem gemeinsamen Strom.
const SMALL: u64 = 4096;
const PIECE: usize = 64;
const ENTRY: usize = 128;
/// So viel wird auf einmal gelesen oder geschrieben.
const CHUNK: usize = 1 << 18;
/// In diesem Bereich sperren sich mehrere Benutzer gegenseitig aus, dort liegt nie Inhalt.
const LOCKS: u64 = 0x7fff_ff00;

/// Woher eine Verbunddatei kommt: eine Datei oder ein `ILockBytes`
pub trait Source {
    fn size(&self) -> Result<u64>;
    /// Am Ende kommen weniger Bytes.
    fn read(&self, at: u64, target: &mut [u8]) -> Result<usize>;
    fn write(&self, at: u64, data: &[u8]) -> Result<()>;
    fn resize(&self, size: u64) -> Result<()>;
    fn flush(&self) -> Result<()>;
    /// Hält andere fern, die auch in diese Datei schreiben, und gibt sie wieder frei.
    fn lock(&self, _on: bool) -> Result<()> {
        Ok(())
    }
}
/// Größe der Sektoren
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    /// 512 Bytes, Fassung 3
    Small,
    /// 4096 Bytes, Fassung 4
    Large,
}
impl Size {
    const fn shift(self) -> u32 {
        match self {
            Size::Small => 9,
            Size::Large => 12,
        }
    }
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}
fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(core::array::from_fn(|i| data[at + i]))
}
fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(core::array::from_fn(|i| data[at + i]))
}
fn put(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
/// Beginnt so eine Verbunddatei?
pub fn is_one(head: &[u8]) -> bool {
    head.starts_with(&MAGIC)
}
fn bytes(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

/// Welche Nummern vergeben sind
#[derive(Clone, Default)]
struct Bits(Vec<u64>);
impl Bits {
    fn has(&self, at: u32) -> bool {
        self.0.get(at as usize / 64).is_some_and(|word| word >> (at % 64) & 1 != 0)
    }
    /// Sagt, ob die Nummer noch frei war.
    fn set(&mut self, at: u32) -> bool {
        let new = !self.has(at);
        let word = at as usize / 64;
        if word >= self.0.len() {
            self.0.resize(word + 1, 0);
        }
        self.0[word] |= 1 << (at % 64);
        new
    }
    fn first_free(&self, mut from: u32) -> u32 {
        while let Some(&word) = self.0.get(from as usize / 64) {
            match (!word >> (from % 64)).trailing_zeros() {
                64 => from = (from / 64 + 1) * 64,
                more => return from + more,
            }
        }
        from
    }
    fn end(&self) -> u32 {
        self.0.iter().rposition(|&word| word != 0).map_or(0, |at| at as u32 * 64 + 64 - self.0[at].leading_zeros())
    }
}

pub struct Disk {
    source: Arc<dyn Source>,
    shift: u32,
    /// So viele Sektoren hatte die Datei beim Öffnen.
    count: u32,
    table: Vec<u32>,
    /// Wo die Teile der Tabelle stehen
    places: Vec<u32>,
    /// Zählt mit jedem neuen Stand weiter.
    pub signature: u32,
    /// Was der gültige Stand braucht, und was seitdem dazukam
    taken: Bits,
    /// Vorher ist nichts mehr frei.
    next: u32,
}
impl Pages for Disk {
    fn shift(&self) -> u32 {
        self.shift
    }
    fn read(&self, sector: u32, skip: usize, target: &mut [u8]) -> Result<()> {
        let count = self.source.read(self.place(sector) + skip as u64, target)?;
        // Der letzte Sektor darf abgeschnitten sein.
        if target.len() - count.min(target.len()) >= 1 << self.shift {
            return Err(Fault::READ);
        }
        target[count..].fill(0);
        Ok(())
    }
}
impl Disk {
    /// Für eine neue Datei. Was schon darin steht, gilt nicht mehr.
    pub fn new(source: Arc<dyn Source>, size: Size) -> Disk {
        Disk { source, shift: size.shift(), count: 0, table: Vec::new(), places: Vec::new(), signature: 0, taken: Bits::default(), next: 0 }
    }
    pub fn size(&self) -> Size {
        if self.shift == 9 { Size::Small } else { Size::Large }
    }
    fn place(&self, sector: u32) -> u64 {
        (u64::from(sector) + 1) << self.shift
    }
    /// Nummern in einem Sektor
    fn per(&self) -> usize {
        1 << (self.shift - 2)
    }

    pub fn open(source: Arc<dyn Source>) -> Result<(Disk, Arc<Folder>)> {
        let mut head = [0; HEAD];
        let count = source.read(0, &mut head)?;
        if count < HEAD || !is_one(&head) {
            return Err(Fault::EXISTS);
        }
        let shift = u32::from(u16_at(&head, 30));
        match u16_at(&head, 26) {
            ..=2 => return Err(Fault::OLD_FORMAT),
            5.. => return Err(Fault::NEW_FORMAT),
            version if u16_at(&head, 32) != 6 || !matches!((version, shift), (3, 9) | (4, 12)) => return Err(Fault::CORRUPT),
            _ => {}
        }
        let size = source.size()?;
        let sectors = size.div_ceil(1 << shift).saturating_sub(1).min(LAST.into()) as u32;
        let mut disk = Disk { source, shift, count: sectors, table: Vec::new(), places: Vec::new(), signature: u32_at(&head, 52), taken: Bits::default(), next: 0 };
        let mut seen = Bits::default();
        disk.read_table(&head, &mut seen)?;
        for (number, &next) in disk.table.iter().enumerate() {
            if next != FREE && (number as u32) < sectors {
                disk.taken.set(number as u32);
            }
        }
        let tree = disk.read_tree(&head, &mut seen)?;
        // Auch wenn die Tabelle einen Sektor für frei hält, der es nicht ist
        if seen.0.len() > disk.taken.0.len() {
            disk.taken.0.resize(seen.0.len(), 0);
        }
        disk.taken.0.iter_mut().zip(&seen.0).for_each(|(taken, seen)| *taken |= seen);
        Ok((disk, tree))
    }
    /// Holt ganze Sektoren in einen Puffer.
    fn load(&self, sectors: &[u32]) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        data.try_reserve(sectors.len() << self.shift).map_err(|_| Fault::NO_MEMORY)?;
        data.resize(sectors.len() << self.shift, 0);
        let all = Stream { size: data.len() as u64, pages: sectors.iter().map(|&sector| Page::Base(sector)).collect(), ..Default::default() };
        for (number, part) in data.chunks_mut(CHUNK).enumerate() {
            all.read(self, (number * CHUNK) as u64, part)?;
        }
        Ok(data)
    }
    fn read_table(&mut self, head: &[u8], seen: &mut Bits) -> Result<()> {
        if (0..IN_HEAD.min(u32_at(head, 44) as usize)).any(|at| u32_at(head, 76 + at * 4) >= self.count) {
            return Err(Fault::CORRUPT);
        }
        // Mehr Teile, als die Datei Sektoren hat, beschreiben nichts mehr.
        let wanted = (u32_at(head, 44) as usize).min((self.count as usize).div_ceil(self.per()));
        let mut places: Vec<u32> = (0..IN_HEAD.min(wanted)).map(|at| u32_at(head, 76 + at * 4)).collect();
        let mut more = u32_at(head, 68);
        while places.len() < wanted {
            if more >= self.count || !seen.set(more) {
                return Err(Fault::CORRUPT);
            }
            let list = self.load(&[more])?;
            let room = self.per() - 1;
            places.extend((0..room.min(wanted - places.len())).map(|at| u32_at(&list, at * 4)));
            more = u32_at(&list, room * 4);
        }
        if places.iter().any(|&place| place >= self.count || !seen.set(place)) {
            return Err(Fault::CORRUPT);
        }
        let data = self.load(&places)?;
        self.table = data.chunks_exact(4).map(|part| u32_at(part, 0)).collect();
        self.places = places;
        Ok(())
    }
    /// Folgt einer Kette, höchstens `most` Glieder. Ein Sektor gehört nur einem. Sagt auch, ob sie heil war.
    fn chain(&self, start: u32, most: usize, seen: &mut Bits) -> (Vec<u32>, bool) {
        let (mut all, mut at) = (Vec::new(), start);
        while at != END && all.len() < most {
            if at >= self.count || !seen.set(at) {
                return (all, false);
            }
            all.push(at);
            at = self.table.get(at as usize).copied().unwrap_or(FREE);
        }
        (all, true)
    }
    fn read_tree(&self, head: &[u8], seen: &mut Bits) -> Result<Arc<Folder>> {
        // Reißt das Verzeichnis ab, ist der Anfang trotzdem noch zu gebrauchen.
        let (directory, _) = self.chain(u32_at(head, 48), usize::MAX, seen);
        if directory.is_empty() {
            return Err(Fault::CORRUPT);
        }
        let entries = self.load(&directory)?;
        if entries[66] != 5 {
            return Err(Fault::CORRUPT);
        }
        let (small_table, _) = self.chain(u32_at(head, 60), usize::MAX, seen);
        let small_table: Vec<u32> = self.load(&small_table)?.chunks_exact(4).map(|part| u32_at(part, 0)).collect();
        let (small, _) = if u64_at(&entries, 120) as u32 == 0 { (Vec::new(), true) } else { self.chain(u32_at(&entries, 116), usize::MAX, seen) };
        let small = self.load(&small)?;
        let again = self.count as usize;
        let mut reader = Reader { disk: self, entries: &entries, small_table, small, seen, again, seen_small: Bits::default(), seen_entries: Bits::default() };
        reader.seen_entries.set(0);
        reader.folder(0, 0).map(Arc::new)
    }

    fn take(&mut self) -> Result<u32> {
        if self.shift == 12 {
            self.taken.set((LOCKS >> 12) as u32 - 1);
        }
        let sector = self.taken.first_free(self.next);
        // Mit kleinen Sektoren endet das Format bei 2 GiB.
        if sector >= LAST || self.shift == 9 && self.place(sector) >= LOCKS & !0x1ff {
            return Err(Fault::FULL);
        }
        self.taken.set(sector);
        self.next = sector + 1;
        Ok(sector)
    }
    /// Schreibt ganze Sektoren. Was nebeneinander liegt, geht in einem Zug.
    fn store(&self, sectors: &[u32], data: &[u8]) -> Result<()> {
        let mut at = 0;
        while at < sectors.len() {
            let more = sectors[at..].iter().enumerate().take(CHUNK >> self.shift).take_while(|&(i, &sector)| sector == sectors[at] + i as u32).count();
            self.source.write(self.place(sectors[at]), &data[at << self.shift..(at + more) << self.shift])?;
            at += more;
        }
        Ok(())
    }
    /// Legt etwas auf neue Sektoren, am Ende mit Nullen gefüllt.
    fn place_all(&mut self, mut data: Vec<u8>, table: &mut Vec<u32>) -> Result<(u32, usize)> {
        let count = data.len().div_ceil(1 << self.shift);
        data.resize(count << self.shift, 0);
        let sectors = (0..count).map(|_| self.take()).collect::<Result<Vec<_>>>()?;
        self.store(&sectors, &data)?;
        Ok((self.link(sectors.iter().copied(), table), count))
    }
    fn mark(&self, table: &mut Vec<u32>, sector: u32, value: u32) {
        if sector as usize >= table.len() {
            table.resize((sector as usize / self.per() + 1) * self.per(), FREE);
        }
        table[sector as usize] = value;
    }
    fn link(&self, sectors: impl Iterator<Item = u32>, table: &mut Vec<u32>) -> u32 {
        let (mut first, mut last) = (END, END);
        for sector in sectors {
            if last == END { first = sector } else { self.mark(table, last, sector) }
            self.mark(table, sector, END);
            last = sector;
        }
        first
    }

    /// Bringt die Seiten eines großen Stroms in die Datei. Der gültige Stand bleibt dabei unberührt. `from` nennt die Datei, auf die sich
    /// seine Seiten beziehen, wenn es eine andere ist.
    pub fn settle(&mut self, stream: &mut Stream, from: Option<&Disk>) -> Result<()> {
        let shift = self.shift;
        if from.is_some_and(|from| from.shift != shift) {
            return Err(Fault::NOT_CURRENT);
        }
        if let Some(real) = stream.broken.take() {
            stream.size = stream.size.min(real);
        }
        if stream.size < SMALL {
            if stream.pages.iter().any(|page| matches!(page, Page::Base(_))) {
                let mut data = vec![0; stream.size as usize];
                stream.read(from.unwrap_or(self), 0, &mut data)?;
                stream.pages = data.chunks(1 << shift).map(|part| Page::Own(part.into())).collect();
            }
            return Ok(());
        }
        let count = usize::try_from(stream.size.div_ceil(1 << shift)).map_err(|_| Fault::FULL)?;
        let most = if shift == 9 { LOCKS >> 9 } else { LAST.into() };
        if count as u64 > most {
            return Err(Fault::FULL);
        }
        if stream.pages.len() < count {
            stream.pages.try_reserve(count - stream.pages.len()).map_err(|_| Fault::NO_MEMORY)?;
            stream.pages.resize(count, Page::Zero);
        }
        stream.pages.truncate(count);
        let tangled = core::mem::take(&mut stream.tangled);
        let done = |page: &Page| from.is_none() && !tangled && matches!(page, Page::Base(_));
        let (mut at, mut buffer) = (0, Vec::new());
        while at < count {
            let more = stream.pages[at..].iter().take(CHUNK >> shift).take_while(|page| !done(page)).count();
            if more == 0 {
                at += 1;
                continue;
            }
            buffer.clear();
            buffer.resize(more << shift, 0);
            stream.read(from.unwrap_or(self), (at as u64) << shift, &mut buffer)?;
            let sectors = (0..more).map(|_| self.take()).collect::<Result<Vec<_>>>()?;
            self.store(&sectors, &buffer)?;
            for (page, sector) in stream.pages[at..].iter_mut().zip(sectors) {
                *page = Page::Base(sector);
            }
            at += more;
        }
        Ok(())
    }
    /// Dasselbe für alles in einem Ordner
    pub fn settle_all(&mut self, folder: &mut Arc<Folder>, from: Option<&Disk>) -> Result<()> {
        if from.is_none() && !unsettled(folder, self.shift) {
            return Ok(());
        }
        let folder = Arc::make_mut(folder);
        // Was niemand kennt, kommt nicht in die neue Fassung.
        folder.all.retain(|_, item| !matches!(item, Item::Unknown));
        for item in folder.all.values_mut() {
            match item {
                Item::Folder(inner) => self.settle_all(inner, from)?,
                Item::Unknown => {}
                Item::Stream(stream) => if from.is_some() || is_unsettled(stream, self.shift) { self.settle(Arc::make_mut(stream), from)? },
            }
        }
        Ok(())
    }
    /// Schneidet ab, was nach dem gültigen Stand kommt. Klappt es nicht, ist die Datei nur etwas länger als nötig.
    pub fn trim(&self) {
        let end = u64::from(self.count + 1) << self.shift;
        if self.source.size().is_ok_and(|size| size > end) {
            let _ = self.source.resize(end);
        }
    }
    /// Schreibt den neuen Stand. Danach stehen alle großen Ströme von `tree` in der Datei. `others` sind Stände, die noch jemand offen hat, ihre
    /// Sektoren bleiben belegt.
    pub fn commit(&mut self, tree: &mut Arc<Folder>, others: &[Arc<Folder>]) -> Result<()> {
        self.next = 0;
        self.settle_all(tree, None)?;
        let mut writer = Writer { table: Vec::new(), entries: Vec::new(), small: Vec::new(), small_table: Vec::new() };
        writer.push(&[], 5, tree);
        writer.fill(self, 0, tree)?;
        let Writer { mut table, mut entries, small, small_table } = writer;
        let small_size = small.len();
        let (small_start, _) = self.place_all(small, &mut table)?;
        put(&mut entries, 116, small_start);
        put(&mut entries, 120, u32::try_from(small_size).map_err(|_| Fault::FULL)?);
        while entries.len() & ((1 << self.shift) - 1) != 0 {
            entries.extend(empty_entry());
        }
        let mut small_bytes = bytes(&small_table);
        small_bytes.resize(small_bytes.len().next_multiple_of(1 << self.shift), 0xff);
        let (small_table_start, small_table_count) = self.place_all(small_bytes, &mut table)?;
        let (directory, directory_count) = self.place_all(entries, &mut table)?;

        let (places, lists) = self.write_table(&mut table)?;
        let signature = self.signature.wrapping_add(1);
        let mut head = vec![0; 1 << self.shift];
        head[..8].copy_from_slice(&MAGIC);
        head[24] = 0x3e;
        head[26] = if self.shift == 9 { 3 } else { 4 };
        head[28..30].copy_from_slice(&[0xfe, 0xff]);
        head[30] = self.shift as u8;
        head[32] = 6;
        put(&mut head, 40, if self.shift == 9 { 0 } else { directory_count as u32 });
        put(&mut head, 44, places.len() as u32);
        put(&mut head, 48, directory);
        put(&mut head, 52, signature);
        put(&mut head, 56, SMALL as u32);
        put(&mut head, 60, small_table_start);
        put(&mut head, 64, small_table_count as u32);
        put(&mut head, 68, lists.first().copied().unwrap_or(END));
        put(&mut head, 72, lists.len() as u32);
        for at in 0..IN_HEAD {
            put(&mut head, 76 + at * 4, places.get(at).copied().unwrap_or(FREE));
        }
        // War die Datei mitten in einem Sektor abgeschnitten, wird er jetzt ganz.
        let end = table.iter().rposition(|&next| next != FREE).map_or(1, |last| last as u64 + 2) << self.shift;
        if self.source.size()? < end {
            self.source.resize(end)?;
        }
        self.source.flush()?;
        self.source.write(0, &head)?;
        self.source.flush()?;

        self.signature = signature;
        self.taken = Bits::default();
        for (number, _) in table.iter().enumerate().filter(|&(_, &next)| next != FREE) {
            self.taken.set(number as u32);
        }
        for other in others {
            keep(other, &mut self.taken);
        }
        self.count = self.taken.end();
        self.table = table;
        self.places = places;
        self.trim();
        Ok(())
    }
    /// Schreibt von der Tabelle nur, was sich geändert hat. Auch sie selbst liegt in Sektoren und steht darin, deshalb geht es im Kreis, bis
    /// nichts mehr dazukommt.
    fn write_table(&mut self, table: &mut Vec<u32>) -> Result<(Vec<u32>, Vec<u32>)> {
        let per = self.per();
        let mut places: Vec<Option<u32>> = self.places.iter().take(table.len() / per).map(|&place| Some(place)).collect();
        for &place in places.iter().flatten() {
            self.mark(table, place, TABLE);
        }
        let mut lists = Vec::new();
        let mut fresh = Bits::default();
        loop {
            let mut again = false;
            places.resize(table.len() / per, None);
            for (number, place) in places.iter_mut().enumerate() {
                let range = number * per..(number + 1) * per;
                if fresh.has(number as u32) || place.is_some() && self.table.get(range.clone()) == Some(&table[range]) {
                    continue;
                }
                if let Some(old) = *place {
                    self.mark(table, old, FREE);
                }
                let new = self.take()?;
                self.mark(table, new, TABLE);
                *place = Some(new);
                fresh.set(number as u32);
                again = true;
            }
            while lists.len() < places.len().saturating_sub(IN_HEAD).div_ceil(per - 1) {
                let new = self.take()?;
                self.mark(table, new, TABLES);
                lists.push(new);
                again = true;
            }
            if self.shift == 12 && table.len() > (LOCKS >> 12) as usize {
                table[(LOCKS >> 12) as usize - 1] = END;
            }
            if !again && table.len() / per == places.len() {
                break;
            }
        }
        let places: Vec<u32> = places.into_iter().flatten().collect();
        for (number, &place) in places.iter().enumerate().filter(|&(number, _)| fresh.has(number as u32)) {
            self.store(&[place], &bytes(&table[number * per..(number + 1) * per]))?;
        }
        for (at, &list) in lists.iter().enumerate() {
            let mut part: Vec<u32> = places[IN_HEAD..].iter().copied().skip(at * (per - 1)).take(per - 1).collect();
            part.resize(per - 1, FREE);
            part.push(lists.get(at + 1).copied().unwrap_or(END));
            self.store(&[list], &bytes(&part))?;
        }
        Ok((places, lists))
    }
    /// Alles, was in der Datei steht, in eine andere. Dort geht es danach weiter.
    pub fn switch(&mut self, to: Arc<dyn Source>) -> Result<()> {
        let (size, mut at, mut buffer) = (self.source.size()?, 0, vec![0; CHUNK]);
        while at < size {
            let count = self.source.read(at, &mut buffer)?;
            if count == 0 {
                break;
            }
            to.write(at, &buffer[..count])?;
            at += count as u64;
        }
        to.resize(at)?;
        to.flush()?;
        self.source = to;
        Ok(())
    }
}

/// Steht davon noch etwas nur im Speicher?
fn is_unsettled(stream: &Stream, shift: u32) -> bool {
    let base = |page: &Page| matches!(page, Page::Base(_));
    stream.broken.is_some() || stream.tangled || if stream.size < SMALL { stream.pages.iter().any(base) } else { !stream.pages.iter().all(base) || (stream.pages.len() as u64) << shift < stream.size }
}
fn unsettled(folder: &Folder, shift: u32) -> bool {
    folder.all.values().any(|item| match item {
        Item::Folder(inner) => unsettled(inner, shift),
        Item::Stream(stream) => is_unsettled(stream, shift),
        Item::Unknown => true,
    })
}
fn keep(folder: &Folder, taken: &mut Bits) {
    for item in folder.all.values() {
        match item {
            Item::Folder(inner) => keep(inner, taken),
            Item::Unknown => {}
            Item::Stream(stream) => stream.pages.iter().for_each(|page| if let Page::Base(sector) = page { taken.set(*sector); }),
        }
    }
}
fn empty_entry() -> [u8; ENTRY] {
    let mut entry = [0; ENTRY];
    entry[68..80].fill(0xff);
    entry
}

struct Reader<'a> {
    disk: &'a Disk,
    entries: &'a [u8],
    small_table: Vec<u32>,
    small: Vec<u8>,
    seen: &'a mut Bits,
    /// So oft darf noch etwas doppelt vorkommen.
    again: usize,
    seen_small: Bits,
    seen_entries: Bits,
}
/// War das Stück noch nicht dran? Mehrfach geht auch, aber in der ganzen Datei nur `again` Mal, sonst bläht eine kleine Datei alles auf.
fn fresh(seen: &mut Bits, again: &mut usize, at: u32) -> Option<bool> {
    if seen.set(at) {
        return Some(true);
    }
    *again = again.checked_sub(1)?;
    Some(false)
}
impl<'a> Reader<'a> {
    fn entry(&self, number: u32) -> Option<&'a [u8]> {
        self.entries.chunks_exact(ENTRY).nth(number as usize)
    }
    fn folder(&mut self, number: u32, depth: usize) -> Result<Folder> {
        let Some(entry) = self.entry(number).filter(|_| depth < DEEPEST) else { return Err(Fault::CORRUPT) };
        let mut folder = Folder { class: core::array::from_fn(|i| entry[80 + i]), bits: u32_at(entry, 96), created: u64_at(entry, 100), changed: u64_at(entry, 108), all: Default::default() };
        let mut open = vec![u32_at(entry, 76)];
        while let Some(number) = open.pop() {
            // Im Kreis verbundene und fehlende Einträge zählen nicht.
            let Some(entry) = self.entry(number) else { continue };
            let (kind, left, right) = (entry[66], u32_at(entry, 68), u32_at(entry, 72));
            let length = (usize::from(u16_at(entry, 64)) / 2).saturating_sub(1).min(Name::LONGEST);
            let name: Vec<u16> = (0..length).map(|at| u16_at(entry, at * 2)).collect();
            let (start, size) = (u32_at(entry, 116), u64_at(entry, 120));
            if !self.seen_entries.set(number) {
                continue;
            }
            open.extend([left, right]);
            let item = match kind {
                1 => Item::Folder(Arc::new(self.folder(number, depth + 1)?)),
                // Mit kleinen Sektoren steht in den oberen Bytes manchmal Unsinn.
                2 => Item::Stream(Arc::new(self.stream(start, if self.disk.shift == 9 { size & 0xffff_ffff } else { size }))),
                0 => continue,
                _ => Item::Unknown,
            };
            folder.all.entry(Name::found(&name)).or_insert(item);
        }
        Ok(folder)
    }
    /// Wie `chain`, nur dürfen Sektoren mehrfach vorkommen. Sagt auch, ob es so war.
    fn sectors(&mut self, start: u32, most: usize) -> (Vec<u32>, bool) {
        let (mut all, mut at, mut tangled) = (Vec::new(), start, false);
        while all.len() < most && at < self.disk.count {
            let Some(new) = fresh(self.seen, &mut self.again, at) else { break };
            tangled |= !new;
            all.push(at);
            at = self.disk.table.get(at as usize).copied().unwrap_or(FREE);
        }
        (all, tangled)
    }
    fn stream(&mut self, start: u32, size: u64) -> Stream {
        let shift = self.disk.shift;
        if size >= SMALL {
            let count = usize::try_from(size.div_ceil(1 << shift)).unwrap_or(usize::MAX);
            let (chain, tangled) = self.sectors(start, count);
            return Stream { size, tangled, broken: (chain.len() < count).then_some((chain.len() as u64) << shift), pages: chain.into_iter().map(Page::Base).collect() };
        }
        let (mut data, mut at) = (Vec::with_capacity(size as usize), start);
        while data.len() < size as usize {
            // Auch bei 32 Bit darf eine verbogene Nummer nicht überlaufen.
            let place = (at as usize).checked_mul(PIECE).and_then(|from| Some(from..from.checked_add(PIECE)?));
            let Some(piece) = place.and_then(|place| self.small.get(place)).filter(|_| fresh(&mut self.seen_small, &mut self.again, at).is_some()) else { break };
            data.extend_from_slice(&piece[..PIECE.min(size as usize - data.len())]);
            at = self.small_table.get(at as usize).copied().unwrap_or(FREE);
        }
        Stream { size, tangled: false, broken: (data.len() < size as usize).then_some(data.len() as u64), pages: data.chunks(1 << shift).map(|part| Page::Own(part.into())).collect() }
    }
}

struct Writer {
    table: Vec<u32>,
    entries: Vec<u8>,
    small: Vec<u8>,
    small_table: Vec<u32>,
}
impl Writer {
    fn push(&mut self, name: &[u16], kind: u8, folder: &Folder) {
        let mut entry = empty_entry();
        let root: Vec<u16> = "Root Entry".encode_utf16().collect();
        let name = if kind == 5 { &root } else { name };
        for (at, unit) in name.iter().enumerate() {
            entry[at * 2..at * 2 + 2].copy_from_slice(&unit.to_le_bytes());
        }
        entry[64] = name.len() as u8 * 2 + 2;
        entry[66] = kind;
        entry[67] = 1; // schwarz
        entry[80..96].copy_from_slice(&folder.class);
        put(&mut entry, 96, folder.bits);
        entry[100..108].copy_from_slice(&folder.created.to_le_bytes());
        entry[108..116].copy_from_slice(&folder.changed.to_le_bytes());
        self.entries.extend(entry);
    }
    /// Trägt alles ein, was in einem Ordner liegt.
    fn fill(&mut self, disk: &Disk, number: usize, folder: &Folder) -> Result<()> {
        let first = self.entries.len() / ENTRY;
        let nothing = Folder::default();
        for (name, item) in &folder.all {
            match item {
                Item::Folder(inner) => self.push(name.text(), 1, inner),
                Item::Stream(stream) => {
                    self.push(name.text(), 2, &nothing);
                    let at = self.entries.len() - ENTRY;
                    let start = self.content(disk, stream)?;
                    put(&mut self.entries, at + 116, start);
                    self.entries[at + 120..at + 128].copy_from_slice(&stream.size.to_le_bytes());
                }
                Item::Unknown => return Err(Fault::CORRUPT),
            }
        }
        let count = folder.all.len();
        let child = self.balance(first, count, count.checked_ilog2().unwrap_or(0));
        put(&mut self.entries, number * ENTRY + 76, child);
        if child != NOBODY {
            self.entries[child as usize * ENTRY + 67] = 1;
        }
        for (at, item) in folder.all.values().enumerate() {
            if let Item::Folder(inner) = item {
                self.fill(disk, first + at, inner)?;
            }
        }
        Ok(())
    }
    fn content(&mut self, disk: &Disk, stream: &Stream) -> Result<u32> {
        if stream.size >= SMALL {
            return Ok(disk.link(stream.pages.iter().filter_map(|page| if let Page::Base(sector) = page { Some(*sector) } else { None }), &mut self.table));
        }
        if stream.size == 0 {
            return Ok(END);
        }
        let (start, from) = (self.small_table.len() as u32, self.small.len());
        self.small.resize(from + (stream.size as usize).next_multiple_of(PIECE), 0);
        stream.read(disk, 0, &mut self.small[from..from + stream.size as usize])?;
        let end = (self.small.len() / PIECE) as u32;
        self.small_table.extend((start + 1..end).chain([END]));
        Ok(start)
    }
    /// Verbindet `count` Einträge ab `first` zu einem Baum, der überall gleich tief ist. Voll ist höchstens die unterste Reihe nicht, und die ist
    /// rot. Damit gelten die Regeln eines Rot-Schwarz-Baums. `depth` zählt die Reihen, die noch kommen.
    fn balance(&mut self, first: usize, count: usize, depth: u32) -> u32 {
        if count == 0 {
            return NOBODY;
        }
        let middle = first + count / 2;
        let left = self.balance(first, count / 2, depth.saturating_sub(1));
        let right = self.balance(middle + 1, count - count / 2 - 1, depth.saturating_sub(1));
        let at = middle * ENTRY;
        put(&mut self.entries, at + 68, left);
        put(&mut self.entries, at + 72, right);
        self.entries[at + 67] = u8::from(depth != 0);
        middle as u32
    }
}
