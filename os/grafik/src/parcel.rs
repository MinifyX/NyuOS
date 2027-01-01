// SPDX-License-Identifier: GPL-2.0-or-later
//! A wallpaper with everything painted on it, as one file (`.nyuwall`), to keep, to move to another PC or to give away.
//!
//! The file starts with `MAGIC`, then come parts: four letters, the length, the content. `END ` closes it, so a file that was cut off is
//! noticed. Unknown parts are skipped, which leaves room for later. All numbers are little endian. The file may come from anywhere, so
//! nothing in it counts unchecked.
use crate::{jpeg, trail::{self, Trail}};
use alloc::{string::String, vec::Vec};
use nt::lock::*;

const MAGIC: &[u8; 16] = b"NyuOS wallpaper\x01";
/// Day, night, and the five of a series that follows the sun, in the order of `nt::sun::scene`
pub const PLACES: usize = 2 + nt::sun::SCENES;
pub const DAY: usize = 0;
pub const NIGHT: usize = 1;
pub const SERIES: usize = 2;
pub const MOST_NAME: usize = 120;

#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    /// Comes with NyuOS: the key of a drawn one, or its path below `C:\Windows\Bilder`
    Shipped(String),
    /// A PNG or JPEG file
    File(Vec<u8>),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    /// What the file is called, without folder and ending
    pub name: String,
    pub source: Source,
}
/// How the clock on the lock screen looks
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Clock {
    /// Only `CLOCK_FLAGS`
    pub flags: u32,
    pub size: u32,
    pub bold: u32,
    pub place: [u32; 2],
    /// `SPOT_DATE` and `SPOT_RING`
    pub spots: [[u32; 2]; 2],
}
pub const CLOCK_FLAGS: u32 = LOCK_RING | LOCK_DATE | LOCK_SECONDS | LOCK_NO_CLOCK;
/// Everything on one of the three screens
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Parcel {
    pub pictures: [Option<Picture>; PLACES],
    pub shows: [Show; MOST_SHOWS],
    pub pace: u32,
    pub hidden: u32,
    /// `CELLS` long or empty
    pub cells: Vec<u8>,
    /// All of them on screen 0
    pub trails: Vec<Trail>,
    pub clock: Option<Clock>,
}

fn part(out: &mut Vec<u8>, tag: &[u8; 4], content: &[&[u8]]) {
    out.extend(tag);
    out.extend((content.iter().map(|one| one.len()).sum::<usize>() as u32).to_le_bytes());
    content.iter().for_each(|one| out.extend(*one));
}
fn bytes(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|value| value.to_le_bytes()).collect()
}
fn numbers<const N: usize>(content: &[u8]) -> Option<[u32; N]> {
    (content.len() == 4 * N).then(|| core::array::from_fn(|i| u32::from_le_bytes([content[4 * i], content[4 * i + 1], content[4 * i + 2], content[4 * i + 3]])))
}
fn is_picture(file: &[u8]) -> bool {
    jpeg::is_jpeg(file) || file.starts_with(PNG)
}
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

impl Parcel {
    pub fn pack(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for (at, one) in self.pictures.iter().enumerate() {
            let Some(one) = one else { continue };
            let (kind, content) = match &one.source {
                Source::Shipped(key) => (0, key.as_bytes()),
                Source::File(file) => (1, file.as_slice()),
            };
            part(&mut out, b"PICT", &[&[at as u8, kind, one.name.len().min(255) as u8], &one.name.as_bytes()[..one.name.len().min(255)], content]);
        }
        let shows: Vec<u32> = self.shows.iter().flat_map(|show| [show.kind, show.amount, show.wind, show.speed]).chain([self.pace, self.hidden]).collect();
        part(&mut out, b"SHOW", &[&bytes(&shows)]);
        if self.cells.iter().any(|&cell| cell != 0) {
            part(&mut out, b"CELL", &[&self.cells]);
        }
        if !self.trails.is_empty() {
            part(&mut out, b"DRAW", &[&trail::pack(&self.trails)]);
        }
        if let Some(Clock { flags, size, bold, place, spots }) = self.clock {
            part(&mut out, b"CLCK", &[&bytes(&[flags, size, bold, place[0], place[1], spots[0][0], spots[0][1], spots[1][0], spots[1][1]])]);
        }
        part(&mut out, b"END ", &[]);
        out
    }
    /// `None`: not such a file, or a damaged one
    pub fn unpack(file: &[u8]) -> Option<Parcel> {
        let mut rest = file.strip_prefix(MAGIC)?;
        let mut all = Parcel { pace: LockLook::FIRST.pace[0], ..Parcel::default() };
        loop {
            let (head, after) = rest.split_at_checked(8)?;
            let (content, after) = after.split_at_checked(u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize)?;
            rest = after;
            match &head[..4] {
                b"PICT" => {
                    let &[at, kind, length] = content.first_chunk::<3>()?;
                    let (name, data) = content[3..].split_at_checked(length.into())?;
                    let place = all.pictures.get_mut(usize::from(at)).filter(|place| place.is_none())?;
                    let source = match kind {
                        0 if data.len() <= 256 => Source::Shipped(core::str::from_utf8(data).ok()?.into()),
                        1 if is_picture(data) => Source::File(data.to_vec()),
                        _ => return None,
                    };
                    *place = Some(Picture { name: core::str::from_utf8(name).ok()?.into(), source });
                }
                b"SHOW" => {
                    let values = numbers::<{ 4 * MOST_SHOWS + 2 }>(content)?;
                    all.shows = core::array::from_fn(|i| Show { kind: values[4 * i], amount: values[4 * i + 1], wind: values[4 * i + 2], speed: values[4 * i + 3] });
                    (all.pace, all.hidden) = (values[4 * MOST_SHOWS], values[4 * MOST_SHOWS + 1] & 0xff);
                    if all.pace > 100 || !all.shows.iter().all(Show::is_fine) {
                        return None;
                    }
                }
                b"CELL" => all.cells = (content.len() == CELLS).then(|| content.to_vec())?,
                b"DRAW" => all.trails = trail::unpack(content).filter(|all| all.iter().all(|one| one.on == 0))?,
                b"CLCK" => {
                    let [flags, size, bold, x, y, rest @ ..] = numbers::<9>(content)?;
                    let clock = Clock { flags, size, bold, place: [x, y], spots: [[rest[0], rest[1]], [rest[2], rest[3]]] };
                    let mut look = LockLook { flags, size, bold, place: clock.place, ..LockLook::FIRST };
                    look.spots[..2].copy_from_slice(&clock.spots);
                    all.clock = (flags & !CLOCK_FLAGS == 0 && look.is_fine()).then_some(clock);
                    all.clock?;
                }
                b"END " => break,
                _ => {}
            }
        }
        // A series is whole or not there, and there is always something to see.
        let count = all.pictures[SERIES..].iter().flatten().count();
        (count == nt::sun::SCENES || count == 0 && all.pictures[DAY].is_some()).then_some(all)
    }
}

/// The same picture without what the camera wrote into it: place, time, device, comments. Photos from a phone often carry the exact place.
/// How the camera was held and the colors stay. `None`: that is no whole PNG or JPEG file.
pub fn without_traces(file: &[u8]) -> Option<Vec<u8>> {
    if let Some(mut rest) = file.strip_prefix(PNG) {
        let mut out = PNG.to_vec();
        loop {
            let length = u32::from_be_bytes(*rest.first_chunk()?) as usize;
            let (whole, after) = rest.split_at_checked(length.checked_add(12)?)?;
            rest = after;
            // Only what changes how it looks
            if matches!(&whole[4..8], b"IHDR" | b"PLTE" | b"tRNS" | b"IDAT" | b"IEND" | b"gAMA" | b"cHRM" | b"sRGB" | b"iCCP" | b"cICP" | b"sBIT" | b"bKGD" | b"pHYs") {
                out.extend(whole);
            }
            if &whole[4..8] == b"IEND" {
                return Some(out);
            }
        }
    }
    let mut rest = file.strip_prefix(&[0xff, 0xd8])?;
    let mut out = [0xff, 0xd8].to_vec();
    loop {
        // Any number of 0xff may stand before a marker.
        while rest.get(1) == Some(&0xff) {
            rest = &rest[1..];
        }
        let &[0xff, kind] = rest.first_chunk()? else { return None };
        if kind == 0xda {
            // Another picture may follow after the end, phones keep a second one or a short video there, with its own traces.
            out.extend(&rest[..scan_end(rest)?]);
            return Some(out);
        }
        let length = usize::from(u16::from_be_bytes([*rest.get(2)?, *rest.get(3)?]));
        let (whole, after) = rest.split_at_checked(length.checked_add(2).filter(|_| length >= 2)?)?;
        rest = after;
        match kind {
            0xe1 => if let Some(turn) = jpeg::orientation(&whole[4..]).filter(|turn| (2..=8).contains(turn)) {
                // Exif with this one entry
                out.extend([0xff, 0xe1, 0, 34]);
                out.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
                out.extend([turn as u8, 0, 0, 0, 0, 0, 0]);
            },
            0xe2 if whole[4..].starts_with(b"ICC_PROFILE\0") => out.extend(whole),
            0xe0 if whole[4..].starts_with(b"JFIF\0") => {
                // Without the small preview, which may show what was cut off
                out.extend([0xff, 0xe0, 0, 16]);
                out.extend(whole.get(4..16)?);
                out.extend([0, 0]);
            }
            0xee if whole[4..].starts_with(b"Adobe") => out.extend(whole),
            0xe0..=0xef | 0xfe => {}
            _ => out.extend(whole),
        }
    }
}
/// Where the picture ends, just behind its last marker. Progressive ones have several scans with tables in between.
fn scan_end(file: &[u8]) -> Option<usize> {
    let mut at = 0;
    loop {
        at += file.get(at..)?.windows(2).position(|two| two[0] == 0xff && !matches!(two[1], 0 | 0xff | 0xd0..=0xd7))?;
        if file[at + 1] == 0xd9 {
            return Some(at + 2);
        }
        at += 2 + usize::from(u16::from_be_bytes([*file.get(at + 2)?, *file.get(at + 3)?])).max(2);
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::trail::{Anchor, Shape};
    use alloc::vec;

    fn full() -> Parcel {
        let picture = |name: &str, source| Some(Picture { name: name.into(), source });
        let mut pictures: [Option<Picture>; PLACES] = Default::default();
        pictures[DAY] = picture("Strand", Source::File([PNG, b"rest"].concat()));
        pictures[NIGHT] = picture("Ring Nacht", Source::Shipped("ring-nacht".into()));
        let mut cells = vec![0; CELLS];
        cells[7] = BRUSH_SNOW << 5 | 12;
        let anchors = vec![Anchor { at: (-50, 40), ..Anchor::default() }, Anchor { at: (900, 5000), into: (-3, 4), out: (3, -4) }];
        Parcel { pictures, shows: [Show { kind: SHOW_SNOW, amount: 40, wind: 30, speed: 20 }, Show::default(), Show::default()], pace: 70, hidden: 1 << BRUSH_FOG, cells,
            trails: vec![Trail { on: 0, kind: trail::PRISM, mirrored: true, strength: 50, bend: 100, width: 100, number: 3, shape: Shape::Path { anchors, closed: false } }],
            clock: Some(Clock { flags: LOCK_RING, size: 1, bold: 0, place: [500, 300], spots: [[AUTO; 2], [200, 300]] }) }
    }
    #[test]
    fn comes_back_the_same() {
        let all = full();
        assert_eq!(Parcel::unpack(&all.pack()), Some(all));
    }
    #[test]
    fn damaged_files_are_refused() {
        let file = full().pack();
        // Cut off anywhere
        assert!((0..file.len()).all(|end| Parcel::unpack(&file[..end]).is_none()));
        // One byte different: either refused, or still something the kernel would take
        for at in 0..file.len() {
            for bit in 0..8 {
                let mut bad = file.clone();
                bad[at] ^= 1 << bit;
                if let Some(all) = Parcel::unpack(&bad) {
                    assert!(all.pace <= 100 && all.shows.iter().all(Show::is_fine) && matches!(all.cells.len(), 0 | CELLS));
                }
            }
        }
        // A series with a hole
        let mut all = full();
        all.pictures[SERIES] = all.pictures[DAY].clone();
        assert!(Parcel::unpack(&all.pack()).is_none());
    }
    #[test]
    fn unknown_parts_are_skipped() {
        let mut file = full().pack();
        let end = file.split_off(file.len() - 8);
        part(&mut file, b"NEXT", &[b"from a later version"]);
        file.extend(end);
        assert_eq!(Parcel::unpack(&file), Some(full()));
    }
    fn segment(kind: u8, content: &[u8]) -> Vec<u8> {
        [&[0xff, kind], &(content.len() as u16 + 2).to_be_bytes()[..], content].concat()
    }
    #[test]
    fn photos_lose_their_place() {
        // Exif, little endian: turned by 90 degrees, then a place
        let exif = [b"Exif\0\0II\x2a\0\x08\0\0\0\x02\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\x25\x88\x04\0\x01\0\0\0\x99\0\0\0\0\0\0\0".as_slice(), b"GEHEIM"].concat();
        assert_eq!(jpeg::orientation(&exif), Some(6));
        let scan = [segment(0xda, &[1, 1, 0, 0, 63, 0]), vec![1, 2, 0xff, 0, 3, 0xff, 0xd0, 4, 0xff, 0xd9]].concat();
        let table = segment(0xdb, &[7; 65]);
        let photo = [vec![0xff, 0xd8], segment(0xe1, &exif), segment(0xe1, b"http://ns.adobe.com/xap/1.0/\0GEHEIM"), segment(0xed, b"GEHEIM"), segment(0xfe, b"GEHEIM"), table.clone(), scan.clone(),
            vec![0xff, 0xd8], segment(0xe1, b"GEHEIM")].concat();
        let clean = without_traces(&photo).unwrap();
        assert!(!clean.windows(6).any(|part| part == b"GEHEIM"));
        assert!(clean.ends_with(&[table, scan].concat()));
        let start = clean.windows(4).position(|part| part == b"Exif").unwrap();
        assert_eq!(jpeg::orientation(&clean[start..]), Some(6));
        let length = usize::from(u16::from_be_bytes([clean[start - 2], clean[start - 1]]));
        assert_eq!(&clean[start - 2 + length..][..2], [0xff, 0xdb]);
        // Nothing but the file itself counts, cut off it is none.
        assert!((0..photo.len() - 12).all(|end| without_traces(&photo[..end]).is_none()));
    }
    #[test]
    fn drawn_pictures_lose_their_texts() {
        let chunk = |kind: &[u8; 4], content: &[u8]| [&(content.len() as u32).to_be_bytes()[..], kind, content, &[1, 2, 3, 4]].concat();
        let file = [PNG.to_vec(), chunk(b"IHDR", &[0; 13]), chunk(b"tEXt", b"GEHEIM"), chunk(b"eXIf", b"GEHEIM"), chunk(b"IDAT", b"picture"), chunk(b"IEND", b""), b"GEHEIM".to_vec()].concat();
        assert_eq!(without_traces(&file).unwrap(), [PNG.to_vec(), chunk(b"IHDR", &[0; 13]), chunk(b"IDAT", b"picture"), chunk(b"IEND", b"")].concat());
    }
}
