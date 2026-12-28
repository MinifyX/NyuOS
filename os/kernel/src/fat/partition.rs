// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo auf einem Datenträger Laufwerke liegen: auf dem ganzen, in einer GPT (UEFI Specification, Kapitel 5) oder
//! in einer alten Partitionstabelle (MBR).
//!
//! Auch das hier ist nicht vertrauenswürdig. Was nicht ganz auf den Datenträger passt oder sich mit einer anderen
//! Partition überschneidet, wird übergangen.
use super::{u16_at, u32_at, Source};
use crate::virtio::{Disk, SECTOR};
use alloc::{vec, vec::Vec};
use nt::Status;

/// „Basic Data“, so wie es auf dem Datenträger steht. EFI- und Wiederherstellungspartitionen sind keine Laufwerke.
const DATA: [u8; 16] = [0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7];
/// Dafür ist Platz in einer GPT, wie sie überall angelegt wird.
const MOST: u32 = 128;
/// Merkmale einer Partition: versteckt, kein Buchstabe
const HIDDEN: u64 = 3 << 62;

/// Anfang und Länge in Sektoren
pub type Part = (u64, u64);

fn sector(disk: &Disk, at: u64) -> Result<[u8; SECTOR], Status> {
    let mut data = [0; SECTOR];
    disk.read(at, 1, |bytes| {
        data.copy_from_slice(bytes);
        Ok(())
    })?;
    Ok(data)
}
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32_at(bytes, at)) | u64::from(u32_at(bytes, at + 4)) << 32
}

/// Alle Stellen, an denen ein Laufwerk liegen kann. Ob es lesbar ist, zeigt erst das Einhängen.
pub fn find(disk: &'static Disk) -> Result<Vec<Source>, Status> {
    let first = sector(disk, 0)?;
    let parts = if u16_at(&first, 510) != 0xaa55 || is_volume(&first) {
        vec![(0, disk.sectors)]
    } else if (0..4).any(|i| first[446 + 16 * i + 4] == 0xee) {
        gpt(disk.sectors, |at| sector(disk, at))
    } else {
        mbr(&first)
    };
    Ok(usable(parts, disk.sectors).into_iter().map(|(start, length)| Source::Disk(disk, start, length)).collect())
}
/// Beginnt hier gleich ein FAT32? Dann ist es keine Partitionstabelle, obwohl das Ende gleich aussieht.
fn is_volume(first: &[u8]) -> bool {
    matches!(first[0], 0xeb | 0xe9) && usize::from(u16_at(first, 11)) == SECTOR && first[13].is_power_of_two() && u32_at(first, 36) != 0
}
fn mbr(first: &[u8]) -> Vec<Part> {
    (0..4).map(|i| &first[446 + 16 * i..][..16]).filter(|entry| matches!(entry[4], 0x0b | 0x0c))
        .map(|entry| (u32_at(entry, 8).into(), u32_at(entry, 12).into())).collect()
}
/// Ist die erste Tabelle kaputt, gilt die zweite am Ende.
fn gpt(sectors: u64, read: impl Fn(u64) -> Result<[u8; SECTOR], Status>) -> Vec<Part> {
    [1, sectors.saturating_sub(1)].iter().find_map(|&at| table(at, &read)).unwrap_or_default()
}
fn table(at: u64, read: &impl Fn(u64) -> Result<[u8; SECTOR], Status>) -> Option<Vec<Part>> {
    let head = read(at).ok()?;
    let length = u32_at(&head, 12) as usize;
    if !head.starts_with(b"EFI PART") || !(92..=SECTOR).contains(&length) || u64_at(&head, 24) != at {
        return None;
    }
    let mut plain = head;
    plain[16..20].fill(0);
    if crc(!0, &plain[..length]) ^ !0 != u32_at(&head, 16) {
        return None;
    }
    let (start, count, size) = (u64_at(&head, 72), u32_at(&head, 80), u32_at(&head, 84) as usize);
    if !(1..=MOST).contains(&count) || size != 128 {
        return None;
    }
    let (mut parts, mut sum, mut left) = (Vec::new(), !0, count as usize * size);
    for i in 0..(left.div_ceil(SECTOR)) as u64 {
        let data = read(start.checked_add(i)?).ok()?;
        let used = left.min(SECTOR);
        sum = crc(sum, &data[..used]);
        left -= used;
        for entry in data[..used].as_chunks::<128>().0 {
            let (first, last) = (u64_at(entry, 32), u64_at(entry, 40));
            if entry[..16] == DATA && u64_at(entry, 48) & HIDDEN == 0 && first <= last {
                parts.push((first, (last - first).checked_add(1)?));
            }
        }
    }
    (sum ^ !0 == u32_at(&head, 88)).then_some(parts)
}
/// CRC-32 wie bei Ethernet, begonnen mit `!0` und am Ende umgedreht
fn crc(sum: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(sum, |sum, &byte| (0..8).fold(sum ^ u32::from(byte), |sum, _| sum >> 1 ^ if sum & 1 != 0 { 0xedb8_8320 } else { 0 }))
}
fn usable(mut parts: Vec<Part>, sectors: u64) -> Vec<Part> {
    parts.retain(|&(start, length)| length > 0 && start.checked_add(length).is_some_and(|end| end <= sectors));
    let mut good: Vec<Part> = Vec::new();
    for (start, length) in parts {
        if good.iter().all(|&(other, size)| start + length <= other || other + size <= start) {
            good.push((start, length));
        }
    }
    good
}

#[cfg(feature = "selftest")]
pub fn test() {
    let mut first = [0u8; SECTOR];
    first[510..].copy_from_slice(&[0x55, 0xaa]);
    let mut entry = |i: usize, kind: u8, start: u32, length: u32| {
        first[446 + 16 * i + 4] = kind;
        first[446 + 16 * i + 8..][..4].copy_from_slice(&start.to_le_bytes());
        first[446 + 16 * i + 12..][..4].copy_from_slice(&length.to_le_bytes());
    };
    entry(0, 0x0c, 10, 20);
    entry(1, 0x83, 30, 10); // fremd
    entry(2, 0x0b, 25, 10); // überschneidet sich mit der ersten
    entry(3, 0x0c, 90, u32::MAX); // ragt über das Ende
    assert!(!is_volume(&first) && usable(mbr(&first), 100) == [(10, 20)]);

    // Zwei Tabellen, die erste wird danach verdorben.
    let mut image = vec![0u8; 100 * SECTOR];
    let mut entries = vec![0u8; 128 * 128];
    for (i, (kind, start, last, flags)) in [(DATA, 40u64, 49u64, 0u64), ([7; 16], 50, 59, 0), (DATA, 60, 69, 1 << 62), (DATA, 70, 70, 0), (DATA, 9, 8, 0)].into_iter().enumerate() {
        let entry = &mut entries[128 * i..][..128];
        entry[..16].copy_from_slice(&kind);
        entry[32..40].copy_from_slice(&start.to_le_bytes());
        entry[40..48].copy_from_slice(&last.to_le_bytes());
        entry[48..56].copy_from_slice(&flags.to_le_bytes());
    }
    for (at, list) in [(1u64, 2u64), (99, 67)] {
        let mut head = [0u8; SECTOR];
        head[..8].copy_from_slice(b"EFI PART");
        head[12..16].copy_from_slice(&92u32.to_le_bytes());
        head[24..32].copy_from_slice(&at.to_le_bytes());
        head[72..80].copy_from_slice(&list.to_le_bytes());
        head[80..84].copy_from_slice(&128u32.to_le_bytes());
        head[84..88].copy_from_slice(&128u32.to_le_bytes());
        head[88..92].copy_from_slice(&(crc(!0, &entries) ^ !0).to_le_bytes());
        let sum = crc(!0, &head[..92]) ^ !0;
        head[16..20].copy_from_slice(&sum.to_le_bytes());
        image[at as usize * SECTOR..][..SECTOR].copy_from_slice(&head);
        image[list as usize * SECTOR..][..entries.len()].copy_from_slice(&entries);
    }
    assert!(crc(!0, b"123456789") ^ !0 == 0xcbf4_3926);
    let read = |image: &[u8], at: u64| {
        let start = usize::try_from(at).ok().and_then(|at| at.checked_mul(SECTOR)).ok_or(Status::INVALID_PARAMETER)?;
        Ok(image.get(start..start + SECTOR).ok_or(Status::INVALID_PARAMETER)?.try_into().unwrap())
    };
    let parts = |image: &[u8]| usable(gpt(100, |at| read(image, at)), 100);
    assert!(parts(&image) == [(40, 10), (70, 1)]);
    image[2 * SECTOR + 5] ^= 1;
    assert!(parts(&image) == [(40, 10), (70, 1)]);
    image[99 * SECTOR + 80] ^= 1;
    assert!(parts(&image).is_empty());
}
