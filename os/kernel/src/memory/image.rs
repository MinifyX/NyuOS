// SPDX-License-Identifier: GPL-2.0-or-later
//! Große Bibliotheken: Was darin niemand beschreibt, kommt erst, wenn jemand hinsieht.
//!
//! Browser laden Bibliotheken mit Hunderten MiB in jeden ihrer Prozesse und brauchen davon jeweils nur einen kleinen Teil. Jeder
//! Prozess bekommt trotzdem seine eigenen Seiten an seiner eigenen Adresse: Geteilt wird nichts, sonst ließe sich an den
//! gemeinsamen Seiten messen, was ein anderer gerade ausführt.
//!
//! Der Virenschutz hat genau die Fassung geprüft, die beim Laden da war. Ändert jemand die Datei danach, kommt nichts mehr daraus.
use super::{frames, paging::Rights, pointer, section::Section, PAGE};
use crate::{fat::Version, pe::{self, Source}};
use alloc::{sync::Arc, vec::Vec};
use nt::Status;

/// Ein Abschnitt, dessen Seiten erst bei Bedarf kommen. Stellen zählen ab dem Anfang der Bibliothek.
pub struct Part {
    pub start: u64,
    pub end: u64,
    pub rights: Rights,
    /// Stelle in der Datei und wie viele Bytes dort stehen, der Rest ist leer.
    pub raw: u64,
    pub used: u64,
}
/// Feste Adressen in einer Seite: wo ihre Liste steht und wie lang sie ist
pub struct Block {
    pub page: u32,
    pub at: u32,
    pub bytes: u32,
}
pub struct Lazy {
    pub section: Arc<Section>,
    pub version: Version,
    /// Aufsteigend
    pub parts: Vec<Part>,
    /// Aufsteigend, nur die für `parts`
    pub blocks: Vec<Block>,
    /// Um so viel liegt sie neben ihrer Wunschadresse.
    pub slide: u64,
    pub is_32: bool,
}

impl Lazy {
    pub fn part(&self, at: u64) -> Option<&Part> {
        self.parts.iter().find(|part| (part.start..part.end).contains(&at))
    }
    /// Der erste Teil, der hinter dieser Stelle endet
    pub fn next(&self, at: u64) -> Option<&Part> {
        self.parts.iter().find(|part| part.end > at)
    }

    /// Füllt leere Seiten ab der Stelle `start`, alle aus demselben Teil. Wo 0 steht, ist nichts zu tun. `list` liest aus der
    /// geladenen Bibliothek, dort stehen die Listen der festen Adressen.
    pub fn fill(&self, start: u64, pages: &[u64], list: &dyn Fn(u64, &mut [u8]) -> Result<(), Status>) -> Result<(), Status> {
        let (part, file) = self.part(start).zip(self.section.image()).ok_or(Status::NOT_MAPPED_VIEW)?;
        let offset = start - part.start;
        let length = part.used.saturating_sub(offset).min(pages.len() as u64 * PAGE);
        let mut at = 0;
        if length != 0 {
            Source::read(file, part.raw + offset, length, &mut |mut bytes| {
                while !bytes.is_empty() {
                    let (page, inside) = (pages[at / PAGE as usize], at % PAGE as usize);
                    let count = bytes.len().min(PAGE as usize - inside);
                    if page != 0 {
                        unsafe { pointer(page).add(inside).copy_from_nonoverlapping(bytes.as_ptr(), count) };
                    }
                    at += count;
                    bytes = &bytes[count..];
                }
                Ok(())
            })?;
        }
        // Jede Änderung zählt hoch, bevor sie schreibt, und wartet auf Leser. Passt der Stand jetzt noch, war auch der Inhalt richtig.
        if file.version() != self.version {
            return Err(Status::SHARING_VIOLATION);
        }
        let mut entries = Vec::new();
        for (i, &page) in pages.iter().enumerate().filter(|(_, &page)| page != 0) {
            let here = (start + i as u64 * PAGE) as u32;
            let first = self.blocks.partition_point(|block| block.page < here);
            for block in self.blocks[first..].iter().take_while(|block| block.page == here) {
                entries.resize(block.bytes as usize, 0);
                list(block.at.into(), &mut entries)?;
                for value in entries.chunks_exact(2) {
                    // Die Liste liegt im Speicher des Programms. Was darin steht, trifft trotzdem nur diese eine Seite.
                    let (offset, width) = pe::fixed_place(u16::from_le_bytes([value[0], value[1]]), self.is_32)?;
                    if offset + width > PAGE {
                        return Err(Status::INVALID_IMAGE_FORMAT);
                    }
                    if width != 0 {
                        unsafe { pe::shift(pointer(page).add(offset as usize), self.slide, self.is_32) };
                    }
                }
            }
        }
        Ok(())
    }
}

/// Neue Seiten, die noch in keinem Adressraum stehen. Was `take` nicht holt, geht zurück.
pub struct Fresh<const N: usize>(pub [u64; N]);
impl<const N: usize> Drop for Fresh<N> {
    fn drop(&mut self) {
        self.0.iter().filter(|&&page| page != 0).for_each(|&page| unsafe { frames::free(page, 0) });
    }
}
