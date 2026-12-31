// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete für Windows (MSIX und APPX) öffnen, prüfen und auspacken, einzeln oder mehrere in einem Bündel.
//!
//! Ein Paket ist ein ZIP-Archiv. `AppxManifest.xml` sagt, was darin steckt, `AppxBlockMap.xml` nennt zu jeder Datei die Prüfsumme von je
//! 64 KiB, und `AppxSignature.p7x` unterschreibt alles zusammen. Heraus kommt hier nur, was unterschrieben ist: Ohne gültige Unterschrift
//! gibt es weder ein Manifest noch eine Datei zu sehen.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod install;
mod manifest;
mod name;
#[cfg(test)]
mod tests;

pub use manifest::{Application, Architecture, Capability, CapabilityKind, Dependency, Manifest, Part, PartKind, Server, Target, Threading};
pub use name::{Identity, Version};

use alloc::{string::String, vec, vec::Vec};
use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, rsa::Kind};
use ordner::{names, zip::{self, Item, Source}, Path};
use zert::{Certificate, Examined, Roots};

const MANIFEST: &str = "AppxManifest.xml";
const BUNDLE: &str = r"AppxMetadata\AppxBundleManifest.xml";
const BLOCKS: &str = "AppxBlockMap.xml";
const SIGNATURE: &str = "AppxSignature.p7x";
const TYPES: &str = "[Content_Types].xml";
const CATALOG: &str = r"AppxMetadata\CodeIntegrity.cat";
/// So viel einer Datei deckt eine Prüfsumme ab.
const BLOCK: usize = 64 << 10;
/// Größer sind die Beschreibungen in keinem sinnvollen Paket.
const MOST_TEXT: u64 = 8 << 20;
const MOST_BLOCKS: u64 = 128 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// Das Archiv lässt sich nicht lesen.
    Archive(zip::Fault),
    /// Verschlüsselt für den Store. Den Schlüssel gibt Microsoft nur an Windows heraus.
    Encrypted,
    /// Es ist nicht unterschrieben.
    Unsigned,
    /// Die Unterschrift gehört nicht zu diesem Inhalt.
    Changed,
    /// Dem Unterzeichner ist nicht zu trauen.
    Signer(zert::Fault),
    /// Das Manifest nennt einen anderen Herausgeber als die Unterschrift.
    Publisher,
    /// Dateien und Prüfsummen passen nicht zusammen.
    Blocks,
    /// Das Manifest fehlt, ist kaputt oder enthält etwas Unmögliches.
    Manifest,
}
impl From<zip::Fault> for Fault {
    fn from(fault: zip::Fault) -> Self {
        Fault::Archive(fault)
    }
}

pub struct File {
    /// Ab dem Ordner des Pakets, mit `\` dazwischen
    pub name: Path,
    pub size: u64,
    item: Item,
    /// Prüfsummen, alle hintereinander
    sums: Vec<u8>,
}
/// Was in jedem unterschriebenen Archiv gleich ist
struct Archive {
    files: Vec<File>,
    signer: Examined,
    seal: [u8; 32],
    kind: Kind,
}
pub struct Package {
    pub manifest: Manifest,
    pub files: Vec<File>,
    /// Wer unterschrieben hat. Ob das Zertifikat zurückgezogen ist, muss der Aufrufer noch fragen.
    pub signer: Examined,
    /// Prüfsumme der Unterschrift. Bleibt sie gleich, ist es noch genau dieses Paket.
    pub seal: [u8; 32],
    kind: Kind,
}
pub struct Bundle {
    pub identity: Identity,
    pub parts: Vec<Part>,
    pub signer: Examined,
    /// Prüfsumme der Unterschrift. Bleibt sie gleich, ist es noch genau dieses Paket.
    pub seal: [u8; 32],
}

/// Ein Stück einer Quelle, etwa ein Paket in einem Bündel
struct Inside<'a> {
    source: &'a mut dyn Source,
    at: u64,
    size: u64,
}
impl Source for Inside<'_> {
    fn size(&self) -> u64 {
        self.size
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        const END_OF_FILE: u32 = 38;
        if at.checked_add(target.len() as u64).is_none_or(|end| end > self.size) {
            return Err(END_OF_FILE);
        }
        self.source.read(self.at + at, target)
    }
}

/// Eins der drei erlaubten Verfahren, Stück für Stück
enum Sum {
    Sha256(Sha256),
    Sha384(Sha384),
    Sha512(Sha512),
}
impl Sum {
    fn new(kind: Kind) -> Option<Self> {
        Some(match kind {
            Kind::Sha256 => Sum::Sha256(Default::default()),
            Kind::Sha384 => Sum::Sha384(Default::default()),
            Kind::Sha512 => Sum::Sha512(Default::default()),
            Kind::Sha1 | Kind::Md5Sha1 => return None,
        })
    }
    fn add(&mut self, data: &[u8]) {
        match self {
            Sum::Sha256(sum) => Hash::add(sum, data),
            Sum::Sha384(sum) => sum.add(data),
            Sum::Sha512(sum) => sum.add(data),
        }
    }
    fn finish(self) -> Vec<u8> {
        match self {
            Sum::Sha256(sum) => Hash::finish(sum).to_vec(),
            Sum::Sha384(sum) => sum.finish().as_ref().to_vec(),
            Sum::Sha512(sum) => sum.finish().as_ref().to_vec(),
        }
    }
    fn of(kind: Kind, data: &[u8]) -> Option<Vec<u8>> {
        let mut sum = Sum::new(kind)?;
        sum.add(data);
        Some(sum.finish())
    }
}
fn length(kind: Kind) -> usize {
    match kind {
        Kind::Sha256 => 32,
        Kind::Sha384 => 48,
        _ => 64,
    }
}

/// Namen stehen im Archiv wie in einer Adresse, `%20` ist ein Leerzeichen. Danach darf der Name immer noch nicht hinausführen.
fn decoded(name: &[u16]) -> Option<Path> {
    let name = names::text(name);
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        rest = after;
        bytes.push(if first == b'%' {
            let (digits, after) = rest.split_first_chunk::<2>()?;
            rest = after;
            let digit = |byte: u8| char::from(byte).to_digit(16);
            (digit(digits[0])? << 4 | digit(digits[1])?) as u8
        } else {
            first
        });
    }
    zip::inner(core::str::from_utf8(&bytes).ok()?)
}
fn is(name: &[u16], wanted: &str) -> bool {
    names::same(name, &names::units(wanted))
}
fn whole(source: &mut dyn Source, item: &Item, most: u64) -> Result<Vec<u8>, Fault> {
    if item.size > most {
        return Err(Fault::Archive(zip::Fault::Bomb));
    }
    let mut data = Vec::new();
    zip::unpack(source, item, &mut |part| {
        data.extend_from_slice(part);
        Ok(())
    })?;
    Ok(data)
}

/// Eine Unterschrift samt dem, was sie über das Archiv sagt
pub struct Signed {
    items: Vec<Item>,
    blocks: Vec<u8>,
    /// Die Unterschrift selbst, eine Nachricht nach PKCS 7
    pub table: Vec<u8>,
    /// Das Urteil, oder `Fault::Changed`, wenn sie nicht zum Inhalt gehört
    pub signer: Result<Examined, Fault>,
    /// Damit sind die Prüfsummen gerechnet.
    kind: Option<Kind>,
}
/// Was im Archiv steht. Geprüft ist damit noch nichts.
fn listed(source: &mut dyn Source) -> Result<(zip::Directory, Vec<Item>), Fault> {
    let mut start = [0; 4];
    if source.size() >= 4 {
        source.read(0, &mut start).map_err(zip::Fault::Disk)?;
    }
    if matches!(&start, b"EXPH" | b"EXBH") {
        return Err(Fault::Encrypted);
    }
    let directory = zip::directory(source)?;
    let mut items = Vec::new();
    for mut item in zip::items(&directory)? {
        if let Some(fault) = item.fault {
            return Err(fault.into());
        }
        item.name = decoded(&item.name).ok_or(zip::Fault::Name)?;
        items.push(item);
    }
    Ok((directory, items))
}
/// Die Nachricht nach PKCS 7 und wo sie im Archiv beginnt
fn table(source: &mut dyn Source, items: &[Item]) -> Result<(Vec<u8>, u64), Fault> {
    let signature = items.iter().find(|item| is(&item.name, SIGNATURE)).ok_or(Fault::Unsigned)?;
    let table = whole(source, signature, zert::LONGEST as u64)?;
    Ok((table.strip_prefix(b"PKCX").ok_or(Fault::Changed)?.to_vec(), signature.at))
}
/// Nur die Unterschrift zum Ansehen. Ob sie gilt, sagt erst `Signed::read`.
pub fn signature(source: &mut dyn Source) -> Result<Vec<u8>, Fault> {
    let (_, items) = listed(source)?;
    Ok(table(source, &items)?.0)
}
impl Signed {
    /// Prüft nur die Unterschrift. Ob Manifest und Prüfsummen dazu passen, sagen erst `Package::open` und `Bundle::open`.
    pub fn read(source: &mut dyn Source, roots: &Roots, now: u64) -> Result<Self, Fault> {
        let (directory, items) = listed(source)?;
        // Zwei Dateien, die auf der Platte dieselbe wären, machten aus der geprüften eine andere.
        let mut seen: Vec<Vec<char>> = items.iter().map(|item| names::folded(&item.name)).collect();
        seen.sort_unstable();
        if directory.shift != 0 || seen.windows(2).any(|two| two[0] == two[1]) {
            return Err(zip::Fault::Broken.into());
        }
        let find = |name: &str| items.iter().find(|item| is(&item.name, name));
        let (table, end) = table(source, &items)?;
        let (blocks, types) = (find(BLOCKS).ok_or(Fault::Blocks)?, find(TYPES).ok_or(zip::Fault::Broken)?);
        // Davor ist alles unterschrieben, dahinter darf deshalb nichts mehr kommen.
        if items.iter().any(|item| item.at > end) {
            return Err(Fault::Changed);
        }
        let blocks = whole(source, blocks, MOST_BLOCKS)?;
        let types = whole(source, types, MOST_TEXT)?;
        let catalog = find(CATALOG).map(|item| whole(source, item, MOST_BLOCKS)).transpose()?;
        let list = list_before(source, &directory, end)?;

        let (mut trouble, mut used) = (None, None);
        let signer = zert::examine_package(&table, &mut |kind, found| {
            let files = match sum_of_start(source, end, kind) {
                Ok(sum) => sum,
                Err(fault) => {
                    trouble = Some(fault);
                    return false;
                }
            };
            used = Some(kind);
            let mut wanted = b"APPX".to_vec();
            let parts = [(b"AXPC", files), (b"AXCD", Sum::of(kind, &list)), (b"AXCT", Sum::of(kind, &types)), (b"AXBM", Sum::of(kind, &blocks))];
            let more = catalog.as_ref().map(|data| (b"AXCI", Sum::of(kind, data)));
            for (name, sum) in parts.into_iter().chain(more) {
                let Some(sum) = sum else { return false };
                wanted.extend(name);
                wanted.extend(sum);
            }
            wanted == found
        }, roots, now);
        let signer = match (signer, trouble) {
            (_, Some(fault)) => return Err(fault),
            (signer, _) => signer.map_err(|_| Fault::Changed),
        };
        Ok(Signed { items, blocks, table, signer, kind: used })
    }
}
impl Archive {
    fn open(source: &mut dyn Source, roots: &Roots, now: u64) -> Result<Self, Fault> {
        let Signed { items, blocks, table, signer, kind: used } = Signed::read(source, roots, now)?;
        let signer = signer?;
        if let Some(fault) = signer.fault {
            return Err(Fault::Signer(fault));
        }
        let blocks = manifest::blocks(&blocks).ok_or(Fault::Blocks)?;
        if used != Some(blocks.kind) {
            return Err(Fault::Blocks);
        }
        let mut files: Vec<File> = Vec::with_capacity(items.len());
        let mut sums = blocks.files;
        sums.sort_by_key(|file| names::folded(&file.name));
        let mut left = sums.len();
        for item in items {
            if [BLOCKS, SIGNATURE, TYPES, CATALOG].iter().any(|name| is(&item.name, name)) {
                continue;
            }
            // Pakete in einem Bündel stehen nur in dessen Manifest, geprüft wird das dort.
            let key = names::folded(&item.name);
            let found = sums.binary_search_by_key(&key, |file| names::folded(&file.name)).ok().map(|at| &mut sums[at]);
            let (size, sums) = match found {
                Some(file) => {
                    left -= 1;
                    (file.size, core::mem::take(&mut file.sums))
                }
                None => (item.size, Vec::new()),
            };
            if size != item.size || !sums.is_empty() && sums.len() as u64 != size.div_ceil(BLOCK as u64) * length(blocks.kind) as u64 {
                return Err(Fault::Blocks);
            }
            files.push(File { name: item.name.clone(), size, item, sums });
        }
        // Genannt, aber nicht da oder zweimal genannt
        if left != 0 {
            return Err(Fault::Blocks);
        }
        Ok(Archive { files, signer, seal: Sha256::of(&[&table]), kind: blocks.kind })
    }
    fn text(&self, source: &mut dyn Source, name: &str) -> Result<Vec<u8>, Fault> {
        let file = self.files.iter().find(|file| is(&file.name, name)).filter(|file| file.size <= MOST_TEXT && !file.sums.is_empty()).ok_or(Fault::Manifest)?;
        let mut data = Vec::new();
        unpack(source, file, self.kind, &mut |part| {
            data.extend_from_slice(part);
            Ok(())
        })?;
        Ok(data)
    }
    /// Der Herausgeber im Manifest muss der sein, der unterschrieben hat.
    fn is_from(&self, publisher: &str) -> bool {
        self.signer.path.first().and_then(|raw| Certificate::read(raw).ok()).is_some_and(|own| name::is_same(publisher, own.subject()))
    }
}
/// Prüfsumme über alles vor der Unterschrift
fn sum_of_start(source: &mut dyn Source, end: u64, kind: Kind) -> Result<Option<Vec<u8>>, Fault> {
    let Some(mut sum) = Sum::new(kind) else { return Ok(None) };
    let (mut at, mut part) = (0, vec![0; 4 * BLOCK]);
    while at < end {
        let size = (end - at).min(part.len() as u64) as usize;
        source.read(at, &mut part[..size]).map_err(zip::Fault::Disk)?;
        sum.add(&part[..size]);
        at += size as u64;
    }
    Ok(Some(sum.finish()))
}
/// Das Verzeichnis am Ende, wie es ohne die Unterschrift aussähe. So ist es unterschrieben, denn sie kam erst danach hinein.
fn list_before(source: &mut dyn Source, directory: &zip::Directory, start: u64) -> Result<Vec<u8>, Fault> {
    const END_64: &[u8] = b"PK\x06\x06";
    let (mut list, mut count) = (Vec::with_capacity(directory.data.len()), 0u64);
    for record in directory.records() {
        let (name, record) = record?;
        if !name.eq_ignore_ascii_case(SIGNATURE.as_bytes()) {
            list.extend_from_slice(record);
            count += 1;
        }
    }
    let after = directory.start + directory.data.len() as u64;
    // Nach dem Verzeichnis kommen nur noch die beiden Enden, die sind kurz.
    let size = source.size().checked_sub(after).filter(|&size| size <= 1 << 10).ok_or(zip::Fault::Broken)?;
    let mut end = vec![0; size as usize];
    source.read(after, &mut end).map_err(zip::Fault::Disk)?;
    let size = list.len() as u64;
    let mut put = |at: usize, bytes: &[u8]| end.get_mut(at..at + bytes.len()).map(|place| place.copy_from_slice(bytes)).ok_or(zip::Fault::Broken);
    let mut short = 0;
    if source_starts(source, after, END_64)? {
        for (at, value) in [(24, count), (32, count), (40, size), (48, start), (56 + 8, start + size)] {
            put(at, &value.to_le_bytes())?;
        }
        short = 56 + 20;
    }
    // Was in den kurzen Feldern keinen Platz hat, steht dort mit lauter Einsen und bleibt so.
    let field = |at: usize, size: usize| end.get(short + at..short + at + size).map(|bytes| bytes.iter().any(|&byte| byte != 0xff)).ok_or(zip::Fault::Broken);
    let (counts, sizes, starts) = (field(10, 2)?, field(12, 4)?, field(16, 4)?);
    let mut put = |at: usize, bytes: &[u8]| end[short + at..][..bytes.len()].copy_from_slice(bytes);
    if counts {
        put(8, &(count as u16).to_le_bytes());
        put(10, &(count as u16).to_le_bytes());
    }
    if sizes {
        put(12, &(size as u32).to_le_bytes());
    }
    if starts {
        put(16, &(start as u32).to_le_bytes());
    }
    list.extend(end);
    Ok(list)
}
fn source_starts(source: &mut dyn Source, at: u64, wanted: &[u8]) -> Result<bool, Fault> {
    let mut found = vec![0; wanted.len()];
    if source.size() < at + wanted.len() as u64 {
        return Ok(false);
    }
    source.read(at, &mut found).map_err(zip::Fault::Disk)?;
    Ok(found == wanted)
}
/// Gibt nur weiter, was zu seiner Prüfsumme passt.
fn unpack(source: &mut dyn Source, file: &File, kind: Kind, out: &mut dyn FnMut(&[u8]) -> Result<(), zip::Fault>) -> Result<(), Fault> {
    if file.sums.is_empty() && file.size != 0 {
        return Err(Fault::Blocks);
    }
    let (mut block, mut sums, mut wrong) = (Vec::with_capacity(BLOCK), file.sums.chunks_exact(length(kind)), false);
    let mut check = |block: &[u8]| {
        let fits = sums.next().is_some_and(|wanted| Sum::of(kind, block).is_some_and(|sum| sum == wanted));
        wrong |= !fits;
        if fits { out(block) } else { Err(zip::Fault::Broken) }
    };
    let done = zip::unpack(source, &file.item, &mut |mut part| {
        while !part.is_empty() {
            let (now, later) = part.split_at(part.len().min(BLOCK - block.len()));
            block.extend_from_slice(now);
            part = later;
            if block.len() == BLOCK {
                check(&block)?;
                block.clear();
            }
        }
        Ok(())
    });
    let done = done.and_then(|()| if block.is_empty() { Ok(()) } else { check(&block) });
    if wrong { Err(Fault::Blocks) } else { Ok(done?) }
}

impl Package {
    /// `now`: Sekunden seit 1970
    pub fn open(source: &mut dyn Source, roots: &Roots, now: u64) -> Result<Self, Fault> {
        let archive = Archive::open(source, roots, now)?;
        let manifest = Manifest::read(&archive.text(source, MANIFEST)?).ok_or(Fault::Manifest)?;
        if !archive.is_from(&manifest.identity.publisher) {
            return Err(Fault::Publisher);
        }
        // In einem einzelnen Paket hat jede Datei ihre Prüfsummen.
        if archive.files.iter().any(|file| file.size != 0 && file.sums.is_empty()) {
            return Err(Fault::Blocks);
        }
        Ok(Package { manifest, files: archive.files, signer: archive.signer, seal: archive.seal, kind: archive.kind })
    }
    /// `out` bekommt die Stücke der Reihe nach, jedes schon geprüft. Nach einem Fehler taugt auch das Bisherige nichts.
    pub fn unpack(&self, source: &mut dyn Source, file: &File, out: &mut dyn FnMut(&[u8]) -> Result<(), zip::Fault>) -> Result<(), Fault> {
        unpack(source, file, self.kind, out)
    }
}
/// Ist es ein Bündel? Geprüft ist damit noch nichts.
pub fn is_bundle(source: &mut dyn Source) -> Result<bool, Fault> {
    Ok(zip::list(source)?.iter().any(|item| is(&item.name, BUNDLE)))
}
impl Bundle {
    pub fn open(source: &mut dyn Source, roots: &Roots, now: u64) -> Result<Self, Fault> {
        let archive = Archive::open(source, roots, now)?;
        let (identity, mut parts) = manifest::bundle(&archive.text(source, BUNDLE)?).ok_or(Fault::Manifest)?;
        if !archive.is_from(&identity.publisher) {
            return Err(Fault::Publisher);
        }
        // Teile, die nicht mit in der Datei liegen, müsste man erst holen. Hier bleibt nur, was da ist.
        parts.retain(|part| part.at.is_some());
        for part in &parts {
            let file = archive.files.iter().find(|file| names::same(&file.name, &part.file)).ok_or(Fault::Manifest)?;
            if !file.item.is_plain() || file.size != part.size || Some(zip::data_at(source, &file.item)?) != part.at {
                return Err(Fault::Manifest);
            }
        }
        Ok(Bundle { identity, parts, signer: archive.signer, seal: archive.seal })
    }
    /// Das Programm darin, das auf diesem Rechner am besten läuft. `wide`: Er kann auch 64 Bit.
    pub fn best(&self, wide: bool) -> Option<&Part> {
        let order: &[Architecture] = if wide { &[Architecture::X64, Architecture::Neutral, Architecture::X86] } else { &[Architecture::X86, Architecture::Neutral] };
        order.iter().find_map(|wanted| self.parts.iter().find(|part| part.kind == PartKind::Application && part.architecture == *wanted))
    }
    /// Die Quelle eines Teils, zum Öffnen mit `Package::open` und zum Auspacken
    pub fn inside<'a>(&self, source: &'a mut dyn Source, part: &Part) -> impl Source + 'a {
        Inside { source, at: part.at.unwrap_or(0), size: part.size }
    }
    /// Öffnet einen Teil. Er muss der sein, den das Bündel nennt.
    pub fn part(&self, source: &mut dyn Source, part: &Part, roots: &Roots, now: u64) -> Result<Package, Fault> {
        let package = Package::open(&mut self.inside(source, part), roots, now)?;
        let own = &package.manifest.identity;
        let same = own.name == self.identity.name && own.publisher == self.identity.publisher && own.version == part.version
            && own.architecture == part.architecture && own.resource == part.resource;
        if same { Ok(package) } else { Err(Fault::Manifest) }
    }
}

impl core::fmt::Display for Fault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let text: String = match self {
            Fault::Archive(zip::Fault::Disk(number)) => alloc::format!("Das Paket lässt sich nicht lesen (Fehler {number})."),
            Fault::Archive(_) => "Das Paket ist beschädigt.".into(),
            Fault::Encrypted => "Das Paket ist für den Microsoft Store verschlüsselt und läuft nur unter Windows.".into(),
            Fault::Unsigned => "Das Paket ist nicht unterschrieben.".into(),
            Fault::Changed => "Das Paket wurde nach dem Unterschreiben verändert.".into(),
            Fault::Signer(zert::Fault::Unknown) => "Das Paket stammt von jemandem, dem NyuOS nicht vertraut.".into(),
            Fault::Signer(zert::Fault::Expired) => "Das Zertifikat des Herausgebers ist abgelaufen.".into(),
            Fault::Signer(zert::Fault::Early) => "Das Zertifikat des Herausgebers gilt noch nicht. Vielleicht geht die Uhr falsch.".into(),
            Fault::Signer(_) => "Das Zertifikat des Herausgebers gilt nicht für Programme.".into(),
            Fault::Publisher => "Das Paket nennt einen anderen Herausgeber als seine Unterschrift.".into(),
            Fault::Blocks => "Die Dateien im Paket passen nicht zu ihren Prüfsummen.".into(),
            Fault::Manifest => "Die Beschreibung des Pakets ist unvollständig oder falsch.".into(),
        };
        f.write_str(&text)
    }
}
