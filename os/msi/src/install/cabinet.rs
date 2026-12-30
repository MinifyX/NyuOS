// SPDX-License-Identifier: GPL-2.0-or-later
//! Archive (`.cab`) mit den Dateien eines Pakets, nach der offenen Beschreibung MS-CAB. Eins kann im nächsten weitergehen, auch mitten in
//! einem Block.
use alloc::{collections::VecDeque, string::String, sync::Arc, vec, vec::Vec};
use ordner::cabinet::{checksum, Unpacker};
use verbund::Source;

/// So viele Archive hängen höchstens aneinander.
const LONGEST: usize = 1000;
const FROM_BEFORE: u16 = 0xfffd;
const TO_NEXT: u16 = 0xfffe;
const BOTH: u16 = 0xffff;

#[derive(Clone)]
struct Entry {
    name: String,
    at: u64,
    size: u64,
    folder: u16,
}
struct Cabinet {
    source: Arc<dyn Source>,
    /// Anfang der Blöcke, ihre Anzahl, Verfahren
    folders: Vec<(u64, u16, u16)>,
    files: Vec<Entry>,
    /// Zusatzbytes je Block
    extra: usize,
    before: String,
    next: String,
}
struct Reader<'a> {
    source: &'a dyn Source,
    at: u64,
}
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut data = [0; N];
        let count = self.source.read(self.at, &mut data).ok()?;
        self.at += N as u64;
        (count == N).then_some(data)
    }
    fn short(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn long(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn text(&mut self) -> Option<Vec<u8>> {
        let mut data = [0; 257];
        let count = self.source.read(self.at, &mut data).ok()?;
        let end = data[..count].iter().position(|&byte| byte == 0)?;
        self.at += end as u64 + 1;
        Some(data[..end].into())
    }
}
fn plain(text: &[u8]) -> String {
    text.iter().map(|&byte| char::from(byte)).collect()
}
fn read(source: Arc<dyn Source>) -> Option<Cabinet> {
    let mut reader = Reader { source: &*source, at: 0 };
    if reader.take()? != *b"MSCF" {
        return None;
    }
    reader.at = 16;
    let files_at = reader.long()?;
    reader.at = 26;
    let (folder_count, file_count, flags) = (reader.short()?, reader.short()?, reader.short()?);
    reader.at = 36;
    let (mut folder_extra, mut extra) = (0, 0);
    if flags & 4 != 0 {
        let header_extra = reader.short()?;
        [folder_extra, extra] = reader.take()?;
        reader.at += u64::from(header_extra);
    }
    let (mut before, mut next) = (Vec::new(), Vec::new());
    if flags & 1 != 0 {
        before = reader.text()?;
        reader.text()?;
    }
    if flags & 2 != 0 {
        next = reader.text()?;
        reader.text()?;
    }
    let mut folders = Vec::new();
    for _ in 0..folder_count {
        folders.push((reader.long()?.into(), reader.short()?, reader.short()?));
        reader.at += u64::from(folder_extra);
    }
    reader.at = files_at.into();
    let mut files = Vec::new();
    for _ in 0..file_count {
        let (size, at, folder) = (reader.long()?.into(), reader.long()?.into(), reader.short()?);
        reader.at += 4;
        let attributes = reader.short()?;
        let name = reader.text()?;
        // 0x80: Der Name ist UTF-8. Sonst nennt niemand den Zeichensatz, und Namen in Paketen sind schlichte Wörter.
        let name = if attributes & 0x80 != 0 { String::from_utf8_lossy(&name).into_owned() } else { plain(&name) };
        files.push(Entry { name, at, size, folder });
    }
    Some(Cabinet { source, folders, files, extra: extra.into(), before: plain(&before), next: plain(&next) })
}
/// Wohin die Dateien gehen
pub trait Sink {
    type Error;
    /// Will jemand diese Datei? Größe laut Archiv
    fn begin(&mut self, name: &str, size: u64) -> Result<bool, Self::Error>;
    fn data(&mut self, part: &[u8]) -> Result<(), Self::Error>;
    fn end(&mut self) -> Result<(), Self::Error>;
    /// Das nächste Archiv einer Reihe
    fn next(&mut self, name: &str) -> Result<Arc<dyn Source>, Self::Error>;
    /// Fehlt noch etwas, wenn dieses Archiv zu Ende ist?
    fn wants_more(&self) -> bool;
    /// Beschädigt
    fn broken(&self) -> Self::Error;
}
/// Alle Blöcke eines Ordners, auch über mehrere Archive hinweg. `cabinet` ist danach das letzte davon.
struct Blocks {
    at: u64,
    left: u16,
    unpacker: Unpacker,
}
impl Blocks {
    fn open(cabinet: &Cabinet, folder: usize) -> Option<Blocks> {
        let &(at, left, kind) = cabinet.folders.get(folder)?;
        Some(Blocks { at, left, unpacker: Unpacker::new(kind)? })
    }
    /// Daten eines Blocks und seine Größe ausgepackt. 0 heißt: Er geht im nächsten Archiv weiter.
    fn raw(&mut self, cabinet: &Cabinet) -> Option<(Vec<u8>, usize)> {
        self.left = self.left.checked_sub(1)?;
        let mut reader = Reader { source: &*cabinet.source, at: self.at };
        let (sum, sizes) = (reader.long()?, reader.take::<4>()?);
        let (length, size) = (usize::from(u16::from_le_bytes([sizes[0], sizes[1]])), usize::from(u16::from_le_bytes([sizes[2], sizes[3]])));
        let mut data = vec![0; cabinet.extra + length];
        if cabinet.source.read(reader.at, &mut data).ok()? != data.len() {
            return None;
        }
        self.at = reader.at + data.len() as u64;
        // Manche Packer lassen die Prüfsumme weg.
        if sum != 0 && cabinet.extra == 0 && sum != checksum(&sizes, checksum(&data, 0)) {
            return None;
        }
        Some((data.split_off(cabinet.extra), size))
    }
}
/// Die Dateien eines Ordners, die hier anfangen, nach ihrer Stelle
fn starting(cabinet: &Cabinet, folder: usize) -> Vec<Entry> {
    let is_last = folder + 1 == cabinet.folders.len();
    let mut files: Vec<Entry> = cabinet.files.iter().filter(|file| usize::from(file.folder) == folder || file.folder == TO_NEXT && is_last).cloned().collect();
    files.sort_by_key(|file| file.at);
    files
}
/// Packt aus, was `sink` haben will.
pub fn unpack<S: Sink>(first: Arc<dyn Source>, sink: &mut S) -> Result<(), S::Error> {
    let mut cabinet = read(first).ok_or_else(|| sink.broken())?;
    let mut count = 1;
    // Fängt es mitten in einem Ordner an, geht es nur von vorn.
    while cabinet.files.iter().any(|file| matches!(file.folder, FROM_BEFORE | BOTH)) && !cabinet.before.is_empty() {
        count += 1;
        let source = sink.next(&cabinet.before)?;
        cabinet = read(source).filter(|_| count < LONGEST).ok_or_else(|| sink.broken())?;
    }
    let mut folder = 0;
    loop {
        if folder >= cabinet.folders.len() {
            // Die Reihe geht weiter, auch wenn kein Ordner über die Grenze reicht.
            count += 1;
            if cabinet.next.is_empty() || !sink.wants_more() || count > LONGEST {
                return Ok(());
            }
            let source = sink.next(&cabinet.next)?;
            cabinet = read(source).ok_or_else(|| sink.broken())?;
            folder = 0;
            continue;
        }
        let mut files: VecDeque<Entry> = starting(&cabinet, folder).into();
        if files.is_empty() {
            folder += 1;
            continue;
        }
        let mut blocks = Blocks::open(&cabinet, folder).ok_or_else(|| sink.broken())?;
        // Stelle im ausgepackten Ordner und der letzte Block
        let (mut place, mut rest): (u64, Vec<u8>) = (0, Vec::new());
        let started = count;
        while let Some(file) = files.pop_front() {
            let wanted = sink.begin(&file.name, file.size)?;
            let to = file.at.checked_add(file.size).ok_or_else(|| sink.broken())?;
            // Geht der Ordner weiter, können dort noch gewünschte Dateien anfangen.
            if !wanted && file.folder != TO_NEXT {
                continue;
            }
            if file.at < place {
                // Gleiche Dateien stehen nur einmal im Archiv. Dann eben noch einmal von vorn.
                if started != count {
                    return Err(sink.broken());
                }
                blocks = Blocks::open(&cabinet, folder).ok_or_else(|| sink.broken())?;
                (place, rest) = (0, Vec::new());
            }
            let mut at = file.at;
            while at < to {
                let end = place + rest.len() as u64;
                if at < end {
                    let stop = (to.min(end) - place) as usize;
                    if wanted {
                        sink.data(&rest[(at - place) as usize..stop])?;
                    }
                    at = place + stop as u64;
                    continue;
                }
                let (mut data, mut size) = if blocks.left > 0 { blocks.raw(&cabinet).ok_or_else(|| sink.broken())? } else { (Vec::new(), 0) };
                while size == 0 {
                    // Weiter im nächsten Archiv, dort ist es der erste Ordner.
                    count += 1;
                    if cabinet.next.is_empty() || count > LONGEST || blocks.left > 0 {
                        return Err(sink.broken());
                    }
                    let source = sink.next(&cabinet.next)?;
                    cabinet = read(source).ok_or_else(|| sink.broken())?;
                    folder = 0;
                    files.extend(starting(&cabinet, 0));
                    let &(start, left, _) = cabinet.folders.first().ok_or_else(|| sink.broken())?;
                    (blocks.at, blocks.left) = (start, left);
                    let (more, whole) = blocks.raw(&cabinet).ok_or_else(|| sink.broken())?;
                    data.extend(more);
                    size = whole;
                }
                place = end;
                rest = blocks.unpacker.block(&data, size).ok_or_else(|| sink.broken())?.to_vec();
            }
            if wanted {
                sink.end()?;
            }
        }
        folder += 1;
    }
}
/// Wie das nächste Archiv einer Reihe heißt
pub fn next(source: Arc<dyn Source>) -> Option<String> {
    read(source).map(|cabinet| cabinet.next).filter(|next| !next.is_empty())
}
