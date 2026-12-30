// SPDX-License-Identifier: GPL-2.0-or-later
//! Übergabe vom Startprogramm an den Kernel.
#![no_std]

pub const MAGIC: u64 = 0x4F53_424F_4F54_0008;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Framebuffer {
    /// Physische Adresse, 0 = kein Bildschirm vorhanden.
    pub base: u64,
    pub width: u32,
    pub height: u32,
    /// Pixel pro Speicherzeile, kann größer als `width` sein.
    pub stride: u32,
    /// 1 = Blau zuerst (BGRX), 0 = Rot zuerst (RGBX).
    pub bgr: u32,
    /// Punkte je Zoll, 0 = unbekannt
    pub dpi: u32,
}

/// Platz für die Speicherkarte von UEFI. Ein Eintrag hat mindestens 40 Byte.
pub const MAP_BYTES: usize = 64 * 1024;
pub const MAX_DESCRIPTORS: usize = MAP_BYTES / 40;

/// So groß ist ein Stück des Laufwerks im Arbeitsspeicher, nur das letzte ist oft kleiner.
pub const DISK_PART: u64 = 1 << 20;

/// Hardware-Uhr, gelesen beim Taktzähler-Stand `cycles`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BootTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanosecond: u32,
    /// Minuten, die bis UTC fehlen. 2047 = unbekannt.
    pub zone: i16,
    pub cycles: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BootInfo {
    pub magic: u64,
    pub framebuffer: Framebuffer,
    /// UEFI-Speicherkarte zum Zeitpunkt von ExitBootServices.
    pub memory_map: u64,
    pub memory_map_size: u64,
    pub descriptor_size: u64,
    /// Adresse der ACPI-Wurzel, 0 = nicht vorhanden.
    pub acpi: u64,
    /// Einsprung in die SMBIOS-Tabellen, 0 = nicht vorhanden. Darin beschreibt die Firmware den PC.
    pub smbios: u64,
    /// Beschreibung des Bildschirms (EDID), alles 0 = unbekannt
    pub edid: [u8; 128],
    pub time: BootTime,
    /// Laufwerk C: im Arbeitsspeicher, wenn es vom Startmedium geladen wurde. Größe 0 = keines.
    /// Es liegt in Stücken zu `DISK_PART` Byte, wo gerade Platz war. Hier steht die Adresse der Liste mit ihren Adressen.
    pub disk: u64,
    pub disk_size: u64,
    /// Nicht 0: Beim Start Meldungen zeigen statt des Startbilds.
    pub show_text: u64,
    /// Zufall für den Kernel. Wird nach dem Lesen gelöscht.
    pub seed: [u64; 4],
}

/// EFI_MEMORY_DESCRIPTOR. Schrittweite ist `descriptor_size`, nicht die Größe dieses Typs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryDescriptor {
    pub kind: u32,
    pub physical_start: u64,
    pub virtual_start: u64,
    pub pages: u64,
    pub attribute: u64,
}
