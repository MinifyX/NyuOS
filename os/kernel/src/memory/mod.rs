// SPDX-License-Identifier: GPL-2.0-or-later
//! Speicherverwaltung.
//!
//! - `frames`: vergibt physischen Speicher in Blöcken von 4 KiB bis 2 MiB
//! - `paging`: eigene Seitentabellen, legt Adressen und Rechte fest
//! - `stacks`: Stapel für Threads mit Schutzbereich
//! - `heap`:   kleine Stücke für `Box`, `Vec` und Co.
//! - `space`:  Adressräume der Programme
//! - `tlb`:    sagt den anderen Kernen, dass sich Seitentabellen geändert haben
//! - `user`:   sicheres Kopieren aus und in Programmspeicher
pub mod frames;
pub mod kept;
pub mod heap;
pub mod image;
pub mod paging;
pub mod section;
pub mod shared;
pub mod space;
pub mod stacks;
pub mod tlb;
pub mod user;

use crate::{console, random, sync::SpinLock};
use bootinfo::{BootInfo, MemoryDescriptor, MAX_DESCRIPTORS};
use core::sync::atomic::{AtomicU64, Ordering};

pub const PAGE: u64 = 4096;
pub const LARGE_PAGE: u64 = 2 * 1024 * 1024;

/// Ab hier ist freier physischer Speicher durchgehend eingeblendet, bei jedem Start um
/// einen anderen Betrag verschoben. Platz ist bis `paging::DEVICES`, also 64 TiB.
const DIRECT_MAP: u64 = 0xffff_8000_0000_0000;
const GIB: u64 = 1 << 30;
/// Vor dem Wechsel der Seitentabellen 0 (UEFI bildet 1:1 ab), danach die Verschiebung.
static OFFSET: AtomicU64 = AtomicU64::new(0);

pub fn pointer(physical: u64) -> *mut u8 {
    (physical + OFFSET.load(Ordering::Relaxed)) as *mut u8
}
pub fn physical(pointer: *const u8) -> u64 {
    pointer as u64 - OFFSET.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
struct Region {
    start: u64,
    end: u64,
}
/// Freie Seiten unter 1 MiB, so viele wie `cores` zum Starten der übrigen Kerne braucht. 0 = keine
static LOW: AtomicU64 = AtomicU64::new(0);
pub const LOW_PAGES: u64 = 5;
pub fn low_pages() -> Option<u64> {
    Some(LOW.load(Ordering::Relaxed)).filter(|&start| start != 0)
}
/// Platz für jeden Eintrag der Speicherkarte. Zu groß für den Stapel.
static REGIONS: SpinLock<[Region; MAX_DESCRIPTORS]> =
    SpinLock::new([Region { start: 0, end: 0 }; MAX_DESCRIPTORS]);

/// Sortiert, entfernt Überlappungen und fasst Nachbarn zusammen. Die Spezifikation
/// verspricht nichts zur Reihenfolge, und manche Firmware meldet Bereiche doppelt.
fn tidy(regions: &mut [Region]) -> usize {
    regions.sort_unstable_by_key(|r| r.start);
    let mut count = 0;
    for i in 0..regions.len() {
        let region = regions[i];
        if count > 0 && region.start <= regions[count - 1].end {
            regions[count - 1].end = regions[count - 1].end.max(region.end);
        } else {
            regions[count] = region;
            count += 1;
        }
    }
    count
}
#[cfg(feature = "selftest")]
pub fn test_tidy() {
    let mut regions = [(9, 12), (1, 3), (5, 6), (2, 4), (4, 5), (10, 11), (20, 21)]
        .map(|(start, end)| Region { start, end });
    let count = tidy(&mut regions);
    assert!(regions[..count].iter().map(|r| (r.start, r.end)).eq([(1, 6), (9, 12), (20, 21)]));
}

/// Speicher für die ersten Tabellen, bevor `frames` arbeiten kann.
struct Early {
    region: Region,
    used_from: u64,
}
impl Early {
    fn take(&mut self, pages: u64) -> u64 {
        let start = self.used_from - pages * PAGE;
        assert!(start >= self.region.start, "zu wenig Speicher zum Starten");
        self.used_from = start;
        unsafe { pointer(start).write_bytes(0, (pages * PAGE) as usize) };
        start
    }
}

/// Übernimmt den gesamten Speicher. Danach sind die Tabellen von UEFI und mit ihnen
/// `info` nicht mehr erreichbar.
///
/// # Safety
/// Nur einmal beim Start aufrufen, `info` muss vom Startprogramm stammen.
pub unsafe fn init(info: &BootInfo) {
    let fb = info.framebuffer;
    let descriptors = (0..info.memory_map_size / info.descriptor_size).map(|i| unsafe {
        *((info.memory_map + i * info.descriptor_size) as *const MemoryDescriptor)
    });

    let mut regions = REGIONS.lock();
    let mut count = 0;
    let mut largest = Region { start: 0, end: 0 };
    for d in descriptors {
        // Das erste MiB bleibt reserviert, dort starten später die anderen CPU-Kerne. Ganz unten und ab 640 KiB benutzt es
        // womöglich noch die Firmware.
        let low = (d.physical_start + d.pages * PAGE).min(0x9_0000).saturating_sub(LOW_PAGES * PAGE);
        if d.kind == 7 && low >= d.physical_start.max(0x1000) {
            LOW.fetch_max(low, Ordering::Relaxed);
        }
        let start = d.physical_start.max(0x10_0000);
        let end = d.physical_start + d.pages * PAGE;
        // 3 und 4: UEFI-Startdienste (beendet), 7: von Anfang an frei.
        if !matches!(d.kind, 3 | 4 | 7) || start >= end {
            continue;
        }
        // In 3 und 4 liegen noch die aktiven UEFI-Tabellen, also dort nichts überschreiben.
        if d.kind == 7 && end - start > largest.end - largest.start {
            largest = Region { start, end };
        }
        regions[count] = Region { start, end };
        count += 1;
    }
    let count = tidy(&mut regions[..count]);
    let regions = &regions[..count];
    let top = regions.iter().map(|r| r.end).max().expect("kein freier Speicher");

    let mut early = Early { region: largest, used_from: largest.end };
    let table = early.take(frames::table_pages(top));
    let direct_map = DIRECT_MAP + random::below((paging::DEVICES - DIRECT_MAP - top) / GIB) * GIB;
    let framebuffer = paging::init(&mut early, regions, &fb, direct_map);
    OFFSET.store(direct_map, Ordering::Relaxed);
    // Sofort, damit ab hier auch Fehlermeldungen wieder zu sehen sind.
    console::move_screen(framebuffer);

    let taken = Region { start: early.used_from, end: largest.end };
    frames::init(table, top, regions, taken);
}
