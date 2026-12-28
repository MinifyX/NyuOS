// SPDX-License-Identifier: GPL-2.0-or-later
//! Ressourcen in geladenen Programmdateien: ein Baum aus Art, Name und Sprache
use core::slice::from_raw_parts;

/// Nummer oder Name
#[derive(Clone, Copy)]
pub enum Id<'a> {
    Number(u16),
    Text(&'a [u16]),
}
impl<'a> Id<'a> {
    /// `#123` ist die Nummer 123.
    pub fn text(text: &'a [u16]) -> Self {
        let number = text.strip_prefix(&[35]).filter(|digits| !digits.is_empty() && digits.len() < 6);
        let value = number.and_then(|digits| digits.iter()
            .try_fold(0u32, |sum, &c| (48..58).contains(&c).then(|| sum * 10 + u32::from(c) - 48)));
        match value.and_then(|value| u16::try_from(value).ok()) {
            Some(number) => Id::Number(number),
            None => Id::Text(text),
        }
    }
    /// Ein Zeiger, der auch eine Nummer sein kann
    pub unsafe fn from(name: *const u16) -> Self {
        if (name as u64) < 0x10000 { Id::Number(name as u16) } else { Id::text(base::text::slice(name)) }
    }
}

/// IMAGE_RESOURCE_DATA_ENTRY
#[repr(C)]
pub struct Data {
    pub start: u32,
    pub size: u32,
    pages: u32,
    reserved: u32,
}
/// Name eines Eintrags und was er enthält, beides ab dem Anfang der Ressourcen
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    name: u32,
    target: u32,
}
const HIGH: u32 = 1 << 31;

pub struct Resources {
    module: u64,
    start: u64,
    size: u32,
}
impl Resources {
    /// Ressourcen eines Moduls, bei 0 des Programms selbst. Eine nur als Daten geladene Datei hat unten im Handle eine 1, sie liegt dann so
    /// im Speicher wie auf dem Datenträger. Mit einer 2 liegt jeder Abschnitt an seinem Platz.
    pub unsafe fn of(module: u64) -> Option<Self> {
        let is_flat = module & 3 == 1 && module > 0xffff;
        let module = match module & !0xffff {
            0 => base::process_field::<u64>(nt::offset::PEB_IMAGE_BASE).read(),
            module => module,
        };
        let header = module + u64::from((module as *const u32).add(15).read());
        // Dritter Eintrag im Verzeichnis der Programmdatei. Mit 32 Bit fängt es früher an.
        let table = if ((header + 0x18) as *const u16).read() == 0x20b { 112 } else { 96 };
        let place = (header + 0x18 + table + 16) as *const u32;
        let (start, size) = (place.read(), place.add(1).read());
        if is_flat {
            let first = (header + 0x18 + u64::from(((header + 0x14) as *const u16).read())) as *const u32;
            // Je Abschnitt zehn Zahlen: ab der dritten Länge und Stelle im Speicher, dann in der Datei
            let part = (0..usize::from(((header + 6) as *const u16).read())).map(|i| first.add(10 * i))
                .find(|part| start.checked_sub(part.add(3).read()).is_some_and(|inside| inside < part.add(4).read()))?;
            let (there, stored, here) = (part.add(3).read(), part.add(4).read(), part.add(5).read());
            let module = (module + u64::from(here)).wrapping_sub(there.into());
            let size = size.min(stored - (start - there));
            return (size != 0).then_some(Resources { module, start: module.wrapping_add(start.into()), size });
        }
        (start != 0 && size != 0).then_some(Resources { module, start: module + u64::from(start), size })
    }
    unsafe fn entries(&self, directory: u32) -> &'static [Entry] {
        let directory = directory & !HIGH;
        if directory.saturating_add(16) > self.size {
            return &[];
        }
        let header = (self.start + u64::from(directory)) as *const u16;
        let count = u32::from(header.add(6).read()) + u32::from(header.add(7).read());
        let count = count.min((self.size - directory - 16) / 8);
        from_raw_parts(header.add(8).cast(), count as usize)
    }
    unsafe fn name(&self, entry: &Entry) -> Id<'static> {
        if entry.name & HIGH == 0 {
            return Id::Number(entry.name as u16);
        }
        let place = entry.name & !HIGH;
        if place.saturating_add(2) > self.size {
            return Id::Text(&[]);
        }
        let start = (self.start + u64::from(place)) as *const u16;
        let count = u32::from(start.read()).min((self.size - place - 2) / 2);
        Id::Text(from_raw_parts(start.add(1), count as usize))
    }
    unsafe fn pick(&self, directory: u32, wanted: &Id) -> Option<u32> {
        let lower = |c: &u16| if (65..=90).contains(c) { c + 32 } else { *c };
        self.entries(directory).iter().find(|entry| match (self.name(entry), wanted) {
            (Id::Number(a), Id::Number(b)) => a == *b,
            (Id::Text(a), Id::Text(b)) => a.iter().map(lower).eq(b.iter().map(lower)),
            _ => false,
        }).map(|entry| entry.target)
    }
    /// Die Sprache darf fehlen. Dann kommt Deutsch vor neutral und Englisch, sonst irgendeine.
    pub unsafe fn find(&self, kind: &Id, name: &Id, language: u16) -> Option<&'static Data> {
        self.search(kind, name, language).ok()
    }
    /// Wie `find`, sagt aber auch, was davon es nicht gibt. Eine Sprache, die jemand nennt, muss es geben.
    pub unsafe fn search(&self, kind: &Id, name: &Id, language: u16) -> Result<&'static Data, u32> {
        const NO_TYPE: u32 = 1813;
        const NO_NAME: u32 = 1814;
        const NO_LANGUAGE: u32 = 1815;
        let names = self.pick(0, kind).filter(|target| target & HIGH != 0).ok_or(NO_TYPE)?;
        let languages = self.pick(names, name).filter(|target| target & HIGH != 0).ok_or(NO_NAME)?;
        // Ohne die Hauptsprache in den unteren zehn Bits ist keine bestimmte gemeint.
        let any = language & 0x3ff == 0;
        let wanted = if any { [0x407, 0, 0x409] } else { [language, language & 0x3ff, 0] };
        let target = wanted.iter().find_map(|&language| self.pick(languages, &Id::Number(language)))
            .or_else(|| self.entries(languages).first().filter(|_| any).map(|entry| entry.target)).ok_or(NO_LANGUAGE)?;
        self.data(target).ok_or(NO_NAME)
    }
    unsafe fn data(&self, target: u32) -> Option<&'static Data> {
        (target.saturating_add(16) <= self.size).then(|| &*((self.start + u64::from(target)) as *const Data))
    }
    pub fn bytes(&self, data: &Data) -> &'static [u8] {
        unsafe { from_raw_parts(self.module.wrapping_add(data.start.into()) as *const u8, data.size as usize) }
    }
    /// Ruft `work` mit allen Arten auf, mit allen Namen einer Art oder allen Sprachen eines Namens.
    pub unsafe fn each(&self, path: &[Id], mut work: impl FnMut(Id<'static>) -> bool) -> bool {
        let mut directory = 0;
        for step in path {
            match self.pick(directory, step).filter(|target| target & HIGH != 0) {
                Some(target) => directory = target,
                None => return false,
            }
        }
        self.entries(directory).iter().all(|entry| work(self.name(entry)))
    }
}
