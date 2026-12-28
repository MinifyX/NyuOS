// SPDX-License-Identifier: GPL-2.0-or-later
//! Verknüpfungen (`.lnk`) lesen und schreiben, nach der öffentlichen Beschreibung MS-SHLLINK. Die Datei kann von überall her kommen, also gilt keine
//! Länge und keine Stelle darin ungeprüft.
use crate::{names::*, Path};
use alloc::vec::Vec;

/// Texte können Namen wie `%SystemRoot%` enthalten.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Link {
    pub target: Path,
    pub arguments: Path,
    /// Ordner, in dem das Ziel startet
    pub folder: Path,
    /// Datei mit dem Symbol und welches darin
    pub icon: Option<(Path, i32)>,
    pub description: Path,
    /// Tastenkürzel wie bei `WM_SETHOTKEY`
    pub keys: u16,
    /// Fenster normal, groß oder klein öffnen wie bei `ShowWindow`. In der Datei ist 0 dasselbe wie 1.
    pub show: u32,
    pub properties: Vec<Property>,
    /// Mit Administratorrechten starten
    pub admin: bool,
}
/// Schalter dafür in der Datei
pub const ADMIN: u32 = 0x2000;
/// Eine Eigenschaft aus dem Eigenschaftsspeicher, zum Beispiel die Kennung des Programms für die Taskleiste
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub set: [u8; 16],
    pub number: u32,
    /// VT_LPWSTR, VT_BOOL, VT_UI4 oder VT_CLSID, siehe `length`
    pub kind: u16,
    /// Bei Text ohne die 0 am Ende
    pub value: Vec<u8>,
}
pub const TEXT: u16 = 31;
/// So viele Bytes hat ein Wert dieser Art. Text hat keine feste Länge, andere Arten kennen wir nicht.
pub fn length(kind: u16) -> Option<usize> {
    match kind {
        11 => Some(2),
        19 => Some(4),
        72 => Some(16),
        _ => None,
    }
}
/// Größer ist keine sinnvolle.
pub const MOST: usize = 256 * 1024;

pub fn is_link(name: &[u16]) -> bool {
    same(&name[ending(name, false)..], &units(".lnk"))
}
fn word(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
fn long(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
/// Text bis zur 0, mit einem oder zwei Bytes je Zeichen
fn text(data: &[u8], wide: bool) -> Path {
    let units: Vec<u16> = if wide { data.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect() } else { data.iter().map(|&byte| byte.into()).collect() };
    units.into_iter().take_while(|&unit| unit != 0).collect()
}
/// Kennung der Klasse, damit beginnt auch jede Datei.
pub const CLASS: [u8; 16] = [1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
const VARIABLES: u32 = 0xa000_0001;
const PROPERTIES: u32 = 0xa000_0009;
/// `path` ist die Verknüpfung selbst, davon hängt ein Ziel ohne vollen Pfad ab. `None`: beschädigt, oder das Ziel ist keine Datei.
pub fn read(data: &[u8], path: &[u16]) -> Option<Link> {
    read_any(data, path).filter(|link| !link.target.is_empty())
}
/// Wie `read`, das Ziel darf aber fehlen.
pub fn read_any(data: &[u8], path: &[u16]) -> Option<Link> {
    if long(data, 0)? != 0x4c || data.get(4..20)? != CLASS {
        return None;
    }
    let flags = long(data, 20)?;
    let mut at = 0x4c;
    // Die Liste der Kennungen brauchen wir nicht, der Pfad steht auch dahinter.
    if flags & 1 != 0 {
        at += 2 + word(data, at)?;
    }
    let mut target = Path::new();
    if flags & 2 != 0 {
        let size = long(data, at)?;
        let info = data.get(at..at.checked_add(size)?)?;
        at += size;
        // VolumeIDAndLocalBasePath. Ab 0x24 Bytes Kopf stehen die Texte auch in UTF-16 da.
        if long(info, 8)? & 1 != 0 {
            let wide = long(info, 4)? >= 0x24;
            let part = |narrow: usize, broad: usize| match long(info, broad).filter(|&at| wide && at != 0) {
                Some(at) => Some(text(info.get(at..)?, true)),
                None => Some(text(info.get(long(info, narrow)?..)?, false)),
            };
            target = part(16, 28)?;
            target.extend(part(24, 32)?);
        }
    }
    let mut next = |bit: usize| {
        if flags & bit == 0 {
            return Some(Path::new());
        }
        let (wide, count) = (flags & 0x80 != 0, word(data, at)?);
        let length = if wide { 2 * count } else { count };
        let found = text(data.get(at + 2..at + 2 + length)?, wide);
        at += 2 + length;
        Some(found)
    };
    let (description, relative, folder, arguments, icon) = (next(4)?, next(8)?, next(0x10)?, next(0x20)?, next(0x40)?);
    // Dahinter Blöcke mit Größe und Kennung. Einer nennt das Ziel mit Umgebungsvariablen, einer trägt die Eigenschaften.
    let mut properties = Vec::new();
    while let Some(size) = long(data, at).filter(|&size| size >= 8) {
        let Some(block) = data.get(at..at.saturating_add(size)) else { break };
        match long(block, 4).map(|kind| kind as u32) {
            Some(VARIABLES) if size >= 0x314 && (target.is_empty() || flags & 0x200 != 0) => {
                let named = [text(&block[0x10c..0x314], true), text(&block[8..0x10c], false)].into_iter().find(|text| !text.is_empty());
                target = named.unwrap_or(target);
            }
            Some(PROPERTIES) => read_properties(&block[8..], &mut properties),
            _ => {}
        }
        at += size;
    }
    if target.is_empty() && !relative.is_empty() {
        target = beside(&parent(path)?, &relative)?;
    }
    let number = long(data, 0x38)? as u32 as i32;
    let (show, keys) = (long(data, 0x3c)? as u32, word(data, 0x40)? as u16);
    Some(Link { target, arguments, folder, icon: (!icon.is_empty()).then_some((icon, number)), description, keys, show, properties, admin: flags & ADMIN as usize != 0 })
}
/// Eigenschaftsspeicher nach MS-PROPSTORE: je Satz ein Block, darin die Werte nach Nummer. Was wir nicht verstehen, fällt weg.
fn read_properties(data: &[u8], found: &mut Vec<Property>) {
    let mut at = 0;
    while let Some(size) = long(data, at).filter(|&size| size >= 24) {
        let Some(block) = data.get(at..at.saturating_add(size)) else { return };
        let set: [u8; 16] = block[8..24].try_into().unwrap_or_default();
        let mut inner = 24;
        while let Some(size) = long(block, inner).filter(|&size| &block[4..8] == b"1SPS" && size >= 13) {
            let Some(entry) = block.get(inner..inner.saturating_add(size)) else { break };
            let kind = u16::from_le_bytes([entry[9], entry[10]]);
            let value = match length(kind) {
                Some(length) => entry.get(13..13 + length).map(<[u8]>::to_vec),
                None if kind == TEXT => long(entry, 13).and_then(|count| entry.get(17..count.checked_mul(2)?.checked_add(17)?)).map(|bytes| {
                    text(bytes, true).iter().flat_map(|unit| unit.to_le_bytes()).collect()
                }),
                None => None,
            };
            if let (Some(value), Some(number)) = (value, long(entry, 4)) {
                found.push(Property { set, number: number as u32, kind, value });
            }
            inner += size;
        }
        at += size;
    }
}
/// Der Weg zum Ziel als Kennungen: Dieser PC, das Laufwerk, dann jeder Name. Leer, wenn der Pfad nicht mit einem Laufwerk beginnt.
fn marks(full: &[u16], folder: bool) -> Vec<u8> {
    let Some(drive) = full.first().filter(|&&unit| full.get(1..3) == Some(&[58, 92]) && unit < 128) else { return Vec::new() };
    let mut all = Vec::from([0x14, 0, 0x1f, 0x50, 0xe0, 0x4f, 0xd0, 0x20, 0xea, 0x3a, 0x69, 0x10, 0xa2, 0xd8, 8, 0, 0x2b, 0x30, 0x30, 0x9d]);
    all.extend([0x19, 0, 0x2f, *drive as u8, 58, 92]);
    all.resize(20 + 0x19, 0);
    let mut names = full[3..].split(|&unit| unit == 92).filter(|name| !name.is_empty()).peekable();
    while let Some(name) = names.next() {
        let inner = folder || names.peek().is_some();
        // Ordner oder Datei, der Name in UTF-16. Größe und Zeit bleiben 0, dann die Merkmale.
        let Ok(size) = u16::try_from(16 + 2 * name.len()) else { return Vec::new() };
        all.extend(size.to_le_bytes());
        all.extend([if inner { 0x35 } else { 0x36 }, 0, 0, 0, 0, 0, 0, 0, 0, 0, if inner { 0x10 } else { 0x20 }, 0]);
        all.extend(name.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()));
    }
    all.extend([0, 0]);
    all
}
/// Schreibt eine Verknüpfung so, dass auch Windows sie versteht. Texte sind dort höchstens 260 Zeichen, bei den Schaltern mehr.
/// `full` ist das Ziel mit eingesetzten Umgebungsvariablen, `folder` sagt, ob es ein Ordner ist. `None`, wenn etwas nicht in die
/// Datei passt.
pub fn write(link: &Link, full: &[u16], folder: bool) -> Option<Vec<u8>> {
    let variable = link.target.contains(&37);
    let (icon, number) = link.icon.as_ref().map_or((&[][..], 0), |icon| (&icon.0[..], icon.1));
    let texts = [(4u32, &link.description[..]), (0x10, &link.folder), (0x20, &link.arguments), (0x40, icon)];
    // Alle Texte haben zwei Bytes je Zeichen.
    let mut flags = 0x80 | if link.admin { ADMIN } else { 0 };
    for (bit, text) in texts {
        flags |= if text.is_empty() { 0 } else { bit };
    }
    // Windows findet das Ziel nur über die Kennungen, und die gibt es hier nur für Pfade mit Laufwerk.
    let marks = marks(full, folder);
    flags |= if link.target.is_empty() { 0 } else { 2 | if marks.is_empty() { 0 } else { 1 } | if variable { 0x200 } else { 0 } };
    let mut data = Vec::new();
    data.extend(0x4cu32.to_le_bytes());
    data.extend(CLASS);
    data.extend(flags.to_le_bytes());
    // Merkmale, Zeiten und Größe des Ziels sind nur ein Hinweis beim Suchen, wir nennen keine.
    data.resize(0x38, 0);
    data.extend(number.to_le_bytes());
    data.extend(link.show.to_le_bytes());
    data.extend(link.keys.to_le_bytes());
    data.resize(0x4c, 0);
    let narrow = |text: &[u16], most: usize| -> Vec<u8> { text.iter().take(most).map(|&unit| if unit < 128 { unit as u8 } else { b'?' }).collect() };
    if flags & 1 != 0 {
        data.extend(u16::try_from(marks.len()).ok()?.to_le_bytes());
        data.extend(&marks);
    }
    if flags & 2 != 0 {
        // Kopf, ein festes Laufwerk ohne Namen, dann der Pfad schmal und breit. Der hintere Teil bleibt jeweils leer.
        let (head, volume) = (0x24u32, 0x11u32);
        let short = narrow(full, usize::MAX);
        let path = head + volume;
        let rest = path + u32::try_from(short.len()).ok()?;
        let (wide, count) = (rest + 1, 2 * u32::try_from(full.len()).ok()?);
        for value in [wide + count + 4, head, 1, head, path, 0, rest, wide, wide + count, volume, 3, 0, 0x10] {
            data.extend(value.to_le_bytes());
        }
        data.push(0);
        data.extend(short);
        data.push(0);
        data.extend(full.iter().chain(&[0, 0]).flat_map(|unit| unit.to_le_bytes()));
    }
    for (_, text) in texts.iter().filter(|text| !text.1.is_empty()) {
        data.extend(u16::try_from(text.len()).ok()?.to_le_bytes());
        data.extend(text.iter().flat_map(|unit| unit.to_le_bytes()));
    }
    if flags & 0x200 != 0 {
        if link.target.len() >= 260 {
            return None;
        }
        let start = data.len();
        data.extend(0x314u32.to_le_bytes());
        data.extend(VARIABLES.to_le_bytes());
        data.extend(narrow(&link.target, 259));
        data.resize(start + 0x10c, 0);
        data.extend(link.target.iter().flat_map(|unit| unit.to_le_bytes()));
        data.resize(start + 0x314, 0);
    }
    if !link.properties.is_empty() {
        let mut all = Vec::new();
        for (at, first) in link.properties.iter().enumerate() {
            if link.properties[..at].iter().any(|one| one.set == first.set) {
                continue;
            }
            let mut block = Vec::from(*b"1SPS");
            block.extend(first.set);
            for one in link.properties.iter().filter(|one| one.set == first.set) {
                let mut value = Vec::from([0]);
                value.extend(u32::from(one.kind).to_le_bytes());
                if one.kind == TEXT {
                    value.extend((one.value.len() as u32 / 2 + 1).to_le_bytes());
                }
                value.extend(&one.value);
                value.resize(value.len() + if one.kind == TEXT { 2 } else { 0 }, 0);
                // Jeder Wert füllt ganze vier Bytes, das eine vor der Art zählt nicht mit.
                value.resize((value.len() - 1).next_multiple_of(4) + 1, 0);
                block.extend((value.len() as u32 + 8).to_le_bytes());
                block.extend(one.number.to_le_bytes());
                block.extend(value);
            }
            block.extend([0; 4]);
            all.extend((block.len() as u32 + 4).to_le_bytes());
            all.extend(block);
        }
        all.extend([0; 4]);
        data.extend((all.len() as u32 + 8).to_le_bytes());
        data.extend(PROPERTIES.to_le_bytes());
        data.extend(all);
    }
    data.extend([0; 4]);
    (data.len() <= MOST).then_some(data)
}
/// `..\Bilder\a.png` ab einem Ordner
fn beside(folder: &[u16], relative: &[u16]) -> Option<Path> {
    let mut all = folder.to_vec();
    for part in relative.split(|&unit| unit == 92 || unit == 47) {
        match part {
            [] | [46] => {}
            [46, 46] => all = parent(&all)?,
            name => all = join(&all, name),
        }
    }
    Some(all)
}
