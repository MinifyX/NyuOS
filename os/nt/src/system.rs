// SPDX-License-Identifier: GPL-2.0-or-later
//! Abfragen über das ganze System und über einzelne Prozesse, Nummern und Aufbau wie bei NT

/// `NtQuerySystemInformation`
pub const SYSTEM_BASIC: u32 = 0;
pub const SYSTEM_PROCESSOR: u32 = 1;
pub const SYSTEM_PERFORMANCE: u32 = 2;
pub const SYSTEM_TIME_OF_DAY: u32 = 3;
pub const SYSTEM_PROCESSES: u32 = 5;
pub const SYSTEM_PROCESSOR_TIMES: u32 = 8;
/// Eigene Auskünfte: `DeviceUsage`, Liste von `SocketRow`, Liste von `NetworkUse`, je offenes Fenster der Prozess und ob er nicht reagiert
pub const SYSTEM_DEVICES: u32 = 0x4e02;
pub const SYSTEM_SOCKETS: u32 = 0x4e03;
pub const SYSTEM_NETWORK_USE: u32 = 0x4e04;
pub const SYSTEM_WINDOWS: u32 = 0x4e05;
/// Liste von `CardRow`, und wie sich die Bildschirme beschreiben: je Ausgang die ersten 128 Bytes ihres EDID, alles 0 = unbekannt
pub const SYSTEM_CARDS: u32 = 0x4e06;
pub const SYSTEM_SCREEN: u32 = 0x4e07;
/// Je Laufwerk ein `DriveRow`
pub const SYSTEM_DRIVES: u32 = 0x4e08;
/// Der Netzwerkverlauf des Benutzers, wie `netz::history` ihn schreibt. Nur für die Einstellungen
pub const SYSTEM_NETWORK_HISTORY: u32 = 0x4e09;
/// Liste von `device::GearRow`
pub const SYSTEM_GEAR: u32 = 0x4e0a;
/// Liste von `layout::LayoutRow`
pub const SYSTEM_LAYOUTS: u32 = 0x4e0b;
/// Umgelegte Tastenkürzel des Benutzers als UTF-8, je Zeile `Keys::number` mit vier Hexziffern und `shortcut::What`
pub const SYSTEM_SHORTCUTS: u32 = 0x4e0c;
/// Tabellen der Firmware. Die Frage steht am Anfang des Puffers: Sammlung, Auftrag, Tabelle, Platz.
pub const SYSTEM_FIRMWARE: u32 = 76;
/// `RSMB`, was die Firmware über den PC weiß
pub const FIRMWARE_SMBIOS: u32 = 0x5253_4d42;
/// Auftrag: auflisten oder holen
pub const FIRMWARE_LIST: u32 = 0;
pub const FIRMWARE_GET: u32 = 1;

/// Gerät am PCI-Bus. `id` hat unten den Hersteller, `class` ist die Art, `link` das Tempo von PCI Express (Bits 0 bis 7) und
/// die Zahl der Leitungen (ab Bit 8), 0 = gewöhnliches PCI
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CardRow {
    pub id: u32,
    pub class: u32,
    pub link: u32,
}

/// Ein Laufwerk: Buchstabe, der wievielte Datenträger es ist (`u32::MAX` = Arbeitsspeicher) und wie groß der ganze ist, in Sektoren zu 512 Bytes
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DriveRow {
    pub letter: u32,
    pub disk: u32,
    pub sectors: [u32; 2],
}

/// `NtQueryInformationProcess`
pub const PROCESS_IO_COUNTERS: u32 = 2;
pub const PROCESS_VM_COUNTERS: u32 = 3;
pub const PROCESS_PRIORITY_CLASS: u32 = 18;
pub const PROCESS_HANDLE_COUNT: u32 = 20;
/// Die Nummern aller Handles, je 4 Bytes
pub const PROCESS_HANDLE_TABLE: u32 = 58;
pub const PROCESS_AFFINITY_MASK: u32 = 21;
/// Welche Laufwerke es gibt: ein Bit je Buchstabe, dann ihre Art in je einem Byte
pub const PROCESS_DEVICE_MAP: u32 = 23;
pub const PROCESS_SESSION: u32 = 24;
/// 0 bei 64-Bit-Programmen, sonst die Adresse des PEB für 32 Bit
pub const PROCESS_WOW64: u32 = 26;
pub const PROCESS_IMAGE_NAME: u32 = 27;
pub const PROCESS_IMAGE_NAME_WIN32: u32 = 43;
pub const PROCESS_COMMAND_LINE: u32 = 60;
/// Only for the caller itself: the number of its console, 0 without one, then everybody in there, the newest first. 4 bytes each
pub const PROCESS_CONSOLE: u32 = 0x4e01;

/// `NtQueryInformationFile`: Prozesse, die diese Datei benutzen
pub const FILE_PROCESS_IDS: u32 = 47;

/// Kopf eines Prozesses in der Liste und jedes seiner Threads
pub const PROCESS_ENTRY: usize = 0x100;
pub const THREAD_ENTRY: usize = 0x50;
/// Unter dieser Nummer steht der Kernel in der Liste.
pub const SYSTEM_PROCESS: u32 = 4;

/// Prioritätsklasse und Priorität, mit der ihre Threads anfangen
pub const CLASSES: [(u8, u8); 6] = [(1, 4), (5, 6), (2, 8), (6, 10), (3, 13), (4, 24)];

/// Was Datenträger und Netzwerkkarte seit dem Start bewegt haben, in Bytes, und wie lange Datenträger und Grafikkarte zu tun
/// hatten (100 ns). `card_memory` sind die Bilder, die bei der Grafikkarte liegen, 0 = keine mit eigenem Treiber.
/// Beides sehen nur der Systemmonitor und Administratoren.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DeviceUsage {
    pub disk_size: u64,
    pub disk_read: u64,
    pub disk_written: u64,
    pub disk_busy: u64,
    pub received: u64,
    pub sent: u64,
    pub card_busy: u64,
    pub card_memory: u64,
}
/// Anschluss eines Programms, `state` wie MIB_TCP_STATE, 0 bei UDP
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SocketRow {
    pub process: u32,
    pub state: u32,
    pub local: crate::net::SocketAddress,
    pub peer: crate::net::SocketAddress,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NetworkUse {
    pub process: u64,
    pub received: u64,
    pub sent: u64,
}
