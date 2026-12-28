// SPDX-License-Identifier: GPL-2.0-or-later
//! Wertet aus, was Prozessor, Firmware, Bildschirm und PCI-Bus über sich sagen. Nichts davon ist verlässlich:
//! Jede Angabe kann fehlen, falsch oder abgeschnitten sein. Was unbekannt ist, steht nicht da.
use ordner::names::{rounded as size, tenths};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
#[cfg(target_arch = "x86")]
use core::arch::x86::{__cpuid, __cpuid_count};
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::{__cpuid, __cpuid_count};

/// Ein Abschnitt der Seite. Ohne Kopf stehen links die Namen und rechts die Werte.
pub struct Section {
    pub title: String,
    pub head: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
}
impl Section {
    fn pairs(title: &str, rows: &[(&str, String)]) -> Self {
        let rows = rows.iter().filter(|row| !row.1.is_empty()).map(|row| vec![row.0.into(), row.1.clone()]).collect();
        Section { title: title.into(), head: Vec::new(), rows }
    }
    /// Spalten, zu denen niemand etwas weiß, fallen weg.
    /// Spalten, in denen nirgends etwas steht, fallen weg. Nur `always` bleibt stehen und sagt, dass nichts gemeldet wurde.
    fn table(title: String, head: &[&'static str], mut rows: Vec<Vec<String>>, always: &str) -> Self {
        let used: Vec<bool> = (0..head.len()).map(|at| head[at] == always || rows.iter().any(|row| !row[at].is_empty())).collect();
        let keep = |at: usize| used[at];
        for row in &mut rows {
            *row = core::mem::take(row).into_iter().enumerate().filter(|(at, _)| keep(*at)).map(|cell| cell.1).collect();
        }
        Section { title, head: head.iter().enumerate().filter(|(at, _)| keep(*at)).map(|cell| *cell.1).collect(), rows }
    }
}

fn small(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 2).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]).into())
}
fn big(data: &[u8], at: usize) -> u32 {
    small(data, at) | small(data, at + 2) << 16
}
fn byte(data: &[u8], at: usize) -> u32 {
    data.get(at).copied().unwrap_or(0).into()
}
/// Zahl mit einer Stelle nach dem Komma, wenn sie nicht glatt ist
/// Text ohne Steuerzeichen und doppelte Leerzeichen. Viele Hersteller lassen Platzhalter stehen, die sagen nichts.
fn clean(bytes: &[u8]) -> String {
    let text: String = bytes.iter().take(128).map(|&byte| if byte.is_ascii_graphic() { char::from(byte) } else { ' ' }).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    const EMPTY: [&str; 16] = ["to be filled by o.e.m.", "default string", "not specified", "not available", "unknown", "none", "n/a", "system manufacturer", "system product name",
        "system version", "undefined", "no dimm", "not provided", "oem", "x.x", "0000"];
    if EMPTY.contains(&text.to_ascii_lowercase().as_str()) { String::new() } else { text }
}

/// Ein Eintrag der SMBIOS-Tabelle: Art, fester Teil, Texte dahinter
struct Entry<'a> {
    kind: u8,
    data: &'a [u8],
    texts: &'a [u8],
}
impl Entry<'_> {
    fn text(&self, at: usize) -> String {
        match self.data.get(at) {
            None | Some(0) => String::new(),
            Some(&number) => clean(self.texts.split(|&byte| byte == 0).nth(usize::from(number) - 1).unwrap_or(&[])),
        }
    }
}
fn entries(mut table: &[u8]) -> Vec<Entry<'_>> {
    let mut found = Vec::new();
    while let [kind, length, ..] = *table {
        let length = usize::from(length);
        let Some((data, rest)) = table.split_at_checked(length).filter(|_| length >= 4) else { break };
        // Die Texte enden mit zwei Nullen, auch wenn es keine gibt.
        let Some(end) = rest.windows(2).position(|two| two == [0, 0]) else { break };
        found.push(Entry { kind, data, texts: &rest[..end] });
        if kind == 127 {
            break;
        }
        table = &rest[end + 2..];
    }
    found
}
/// Aus Monat/Tag/Jahr
fn date(text: &str) -> String {
    let parts: Vec<&str> = text.split('/').collect();
    let [month, day, year] = parts[..] else { return text.into() };
    format!("{day}.{month}.{}{year}", if year.len() == 2 { "20" } else { "" })
}

fn kernels(family: u32, model: u32, amd: bool) -> &'static str {
    match (amd, family, model) {
        (false, 6, 0x3c | 0x3f | 0x45 | 0x46) => "Haswell",
        (false, 6, 0x3d | 0x47 | 0x4f | 0x56) => "Broadwell",
        (false, 6, 0x4e | 0x5e) => "Skylake",
        (false, 6, 0x55) => "Skylake-SP oder neuer",
        (false, 6, 0x8e | 0x9e) => "Kaby Lake oder Coffee Lake",
        (false, 6, 0xa5 | 0xa6) => "Comet Lake",
        (false, 6, 0x7d | 0x7e | 0x6a | 0x6c) => "Ice Lake",
        (false, 6, 0x8c | 0x8d) => "Tiger Lake",
        (false, 6, 0xa7) => "Rocket Lake",
        (false, 6, 0x97 | 0x9a) => "Alder Lake",
        (false, 6, 0xbe) => "Alder Lake-N",
        (false, 6, 0xb7 | 0xba | 0xbf) => "Raptor Lake",
        (false, 6, 0x8f) => "Sapphire Rapids",
        (false, 6, 0xcf) => "Emerald Rapids",
        (false, 6, 0xaa | 0xac) => "Meteor Lake",
        (false, 6, 0xbd) => "Lunar Lake",
        (false, 6, 0xb5 | 0xc5 | 0xc6) => "Arrow Lake",
        (true, 23, 0x01) => "Summit Ridge",
        (true, 23, 0x08) => "Pinnacle Ridge",
        (true, 23, 0x11) => "Raven Ridge",
        (true, 23, 0x18) => "Picasso",
        (true, 23, 0x31) => "Rome oder Castle Peak",
        (true, 23, 0x60) => "Renoir",
        (true, 23, 0x68) => "Lucienne",
        (true, 23, 0x71) => "Matisse",
        (true, 25, 0x01) => "Milan",
        (true, 25, 0x08) => "Chagall",
        (true, 25, 0x11) => "Genoa",
        (true, 25, 0x21) => "Vermeer",
        (true, 25, 0x40..=0x4f) => "Rembrandt",
        (true, 25, 0x50) => "Cezanne",
        (true, 25, 0x61) => "Raphael",
        (true, 25, 0x70..=0x7f) => "Phoenix",
        (true, 26, 0x02 | 0x11) => "Turin",
        (true, 26, 0x24) => "Strix Point",
        (true, 26, 0x44) => "Granite Ridge",
        (true, 26, 0x70..=0x77) => "Strix Halo",
        _ => "",
    }
}
/// Ein Zwischenspeicher: Stufe, Art (1 Daten, 2 Befehle, 3 beides), Größe, wie viele Threads ihn teilen
fn caches(amd: bool) -> Vec<(u32, u32, u64, u32)> {
    let leaf = if amd { 0x8000_001d } else { 4 };
    if __cpuid(leaf & 0x8000_0000).eax < leaf {
        return Vec::new();
    }
    (0..16).map(|at| __cpuid_count(leaf, at)).take_while(|one| one.eax & 31 != 0).map(|one| {
        let bytes = [one.ebx >> 22, one.ebx >> 12 & 0x3ff, one.ebx & 0xfff, one.ecx].iter().map(|&part| u64::from(part) + 1).product();
        (one.eax >> 5 & 7, one.eax & 31, bytes, (one.eax >> 14 & 0xfff) + 1)
    }).collect()
}
fn processor(entry: Option<&Entry>) -> Section {
    let (first, id) = (__cpuid(0), __cpuid(1));
    let amd = first.ebx == u32::from_le_bytes(*b"Auth");
    let more = __cpuid(0x8000_0000).eax;
    let name = if more < 0x8000_0004 { String::new() } else {
        let parts = (0x8000_0002..=0x8000_0004).map(__cpuid).flat_map(|part| [part.eax, part.ebx, part.ecx, part.edx]);
        let name = clean(&parts.flat_map(u32::to_le_bytes).take_while(|&byte| byte != 0).collect::<Vec<u8>>()).replace("(R)", "").replace("(TM)", "").replace(" CPU", "");
        name.split(" @ ").next().unwrap_or("").into()
    };
    let raw = id.eax >> 8 & 15;
    let family = raw + if raw == 15 { id.eax >> 20 & 0xff } else { 0 };
    let model = id.eax >> 4 & 15 | if matches!(raw, 6 | 15) { id.eax >> 12 & 0xf0 } else { 0 };
    // Über 255 stehen die Anzahlen in den größeren Feldern dahinter.
    let count = |narrow: usize, wide: usize| entry.map_or(0, |entry| match byte(entry.data, narrow) {
        255 => small(entry.data, wide),
        count => count,
    });
    let (mut cores, mut threads) = (count(0x23, 0x2a), count(0x25, 0x2e));
    if (cores == 0 || threads == 0) && first.eax >= 11 {
        let (one, all) = (__cpuid_count(11, 0).ebx & 0xffff, __cpuid_count(11, 1).ebx & 0xffff);
        (cores, threads) = (all.checked_div(one).unwrap_or(0), all);
    }
    let plural = |count: u32, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    let gigahertz = |megahertz: u32| format!("{} GHz", tenths((u64::from(megahertz) + 50) / 100));
    let mut clock = if first.eax >= 0x16 { let speed = __cpuid(0x16); (speed.eax & 0xffff, speed.ebx & 0xffff) } else { (0, 0) };
    if let Some(entry) = entry.filter(|_| clock.0 == 0) {
        clock = (small(entry.data, 0x16), small(entry.data, 0x14));
    }
    let clock = match clock {
        (0, _) => String::new(),
        (base, most) if most > base + 50 && most < 3 * base => format!("{} Grundtakt, bis {}", gigahertz(base), gigahertz(most)),
        (base, _) => gigahertz(base),
    };
    let caches = caches(amd);
    let cache = |level: u32| caches.iter().filter(|cache| cache.0 == level).map(|&(_, kind, bytes, shared)| {
        let count = (threads / shared.max(1)).max(1);
        let what = if level > 1 { "" } else { [" Daten", " Befehle"].get(kind as usize - 1).copied().unwrap_or("") };
        if count > 1 { format!("{count} × {}{what}", size(bytes, 1024)) } else { format!("{}{what}", size(bytes, 1024)) }
    }).collect::<Vec<_>>().join(", ");
    // Bei gemischten Kernen gilt die Rechnung nur für den, auf dem wir gerade laufen.
    let mixed = first.eax >= 7 && __cpuid_count(7, 0).edx & 1 << 15 != 0;
    let cache = |level: u32| if mixed && level < 3 { caches.iter().find(|one| one.0 == level).map_or(String::new(), |one| format!("{} je Kern, je nach Art des Kerns verschieden", size(one.2, 1024))) } else { cache(level) };
    let seven = if first.eax >= 7 { __cpuid_count(7, 0) } else { __cpuid_count(0, 0) };
    let has_seven = first.eax >= 7;
    let known = [(id.edx >> 25, "SSE"), (id.edx >> 26, "SSE2"), (id.ecx, "SSE3"), (id.ecx >> 9, "SSSE3"), (id.ecx >> 19, "SSE4.1"), (id.ecx >> 20, "SSE4.2"), (id.ecx >> 28, "AVX"),
        (if has_seven { seven.ebx >> 5 } else { 0 }, "AVX2"), (if has_seven { seven.ebx >> 16 } else { 0 }, "AVX-512"), (id.ecx >> 12, "FMA3"), (id.ecx >> 25, "AES"),
        (if has_seven { seven.ebx >> 29 } else { 0 }, "SHA"), (if has_seven { seven.ebx >> 3 } else { 0 }, "BMI1"), (if has_seven { seven.ebx >> 8 } else { 0 }, "BMI2"),
        (if amd { if more >= 0x8000_0001 { __cpuid(0x8000_0001).ecx >> 2 } else { 0 } } else { id.ecx >> 5 }, "Virtualisierung")];
    Section::pairs("Prozessor", &[
        ("Modell", name),
        ("Codename", kernels(family, model, amd).into()),
        ("Sockel", entry.map_or(String::new(), |entry| entry.text(4))),
        ("Kerne und Threads", if cores == 0 { String::new() } else { format!("{}, {}", plural(cores, "Kern", "Kerne"), plural(threads, "Thread", "Threads")) }),
        ("Takt", clock),
        ("Cache L1", cache(1)),
        ("Cache L2", cache(2)),
        ("Cache L3", cache(3)),
        ("Kennung", format!("Familie {family}, Modell {model}, Stepping {}", id.eax & 15)),
        ("Befehlssätze", known.iter().filter(|one| one.0 & 1 != 0).map(|one| one.1).collect::<Vec<_>>().join(", ")),
    ])
}
fn memory(all: &[Entry]) -> Section {
    let modules: Vec<&Entry> = all.iter().filter(|entry| entry.kind == 17).collect();
    let megabytes = |entry: &Entry| match small(entry.data, 0x0c) {
        0xffff => 0,
        0x7fff => u64::from(big(entry.data, 0x1c) & 0x7fff_ffff),
        size if size & 0x8000 != 0 => u64::from(size & 0x7fff) / 1024,
        size => size.into(),
    };
    let total: u64 = modules.iter().map(|entry| megabytes(entry)).sum();
    let rows = modules.iter().map(|entry| {
        // Manche nennen beim Steckplatz nur „DIMM 0“ und den Kanal daneben.
        let (slot, bank) = (entry.text(0x10), entry.text(0x11));
        let twice = modules.iter().filter(|other| other.text(0x10) == slot).count() > 1;
        let slot = if twice && !bank.is_empty() { format!("{bank}, {slot}") } else { slot };
        if megabytes(entry) == 0 {
            return vec![slot, "leer".into(), String::new(), String::new(), String::new(), String::new()];
        }
        let kind = match byte(entry.data, 0x12) {
            0x12 => "DDR",
            0x13 => "DDR2",
            0x18 => "DDR3",
            0x1a => "DDR4",
            0x1b => "LPDDR",
            0x1c => "LPDDR2",
            0x1d => "LPDDR3",
            0x1e => "LPDDR4",
            0x20 => "HBM",
            0x21 => "HBM2",
            0x22 => "DDR5",
            0x23 => "LPDDR5",
            _ => "",
        };
        // Eingestellt, sonst was der Riegel höchstens kann. Ab 65535 steht der Wert weiter hinten.
        let speed = [(0x20, 0x58), (0x15, 0x54)].map(|(short, long)| match small(entry.data, short) {
            0xffff => big(entry.data, long) & 0x7fff_ffff,
            speed => speed,
        }).into_iter().find(|&speed| speed != 0);
        let speed = speed.map_or("nicht gemeldet".into(), |speed| format!("{speed} MT/s"));
        vec![slot, size(megabytes(entry) << 20, 1024), kind.into(), speed, entry.text(0x17), entry.text(0x1a)]
    }).collect();
    let title = if total == 0 { "Arbeitsspeicher".into() } else { format!("Arbeitsspeicher, zusammen {}", size(total << 20, 1024)) };
    Section::table(title, &["Steckplatz", "Größe", "Typ", "Geschwindigkeit", "Hersteller", "Modell"], rows, "Geschwindigkeit")
}

/// Beschreibung, die ein Bildschirm selbst mitschickt: Name, Auflösung, Bilder je Sekunde, Größe
pub fn screen(edid: &[u8]) -> Option<(String, String)> {
    if edid.len() < 128 || edid[..8] != [0, 255, 255, 255, 255, 255, 255, 0] || edid[..128].iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) != 0 {
        return None;
    }
    let blocks: Vec<&[u8]> = edid[54..126].chunks(18).collect();
    let name = blocks.iter().find(|block| block[..4] == [0, 0, 0, 0xfc]).map_or(String::new(), |block| clean(block[5..].split(|&byte| byte == 10).next().unwrap_or(&[])));
    let maker: String = [10, 5, 0].iter().map(|shift| char::from(b'@' + ((u16::from_be_bytes([edid[8], edid[9]]) >> shift) as u8 & 31))).collect();
    let mut about = Vec::new();
    let mut size = (u64::from(edid[21]) * 10, u64::from(edid[22]) * 10);
    if let Some(block) = blocks.iter().find(|block| small(block, 0) != 0) {
        let twelve = |low: usize, high: usize, shift: u32| u64::from(byte(block, low) | (byte(block, high) >> shift & 15) << 8);
        let (wide, high) = (twelve(2, 4, 4), twelve(5, 7, 4));
        let (all_wide, all_high) = (wide + twelve(3, 4, 0), high + twelve(6, 7, 0));
        about.push(format!("{wide} × {high}"));
        let all = all_wide * all_high;
        if all > 0 {
            about.push(format!("{} Hz", (u64::from(small(block, 0)) * 10_000 + all / 2) / all));
        }
        let exact = (twelve(12, 14, 4), twelve(13, 14, 0));
        if exact.0 > 0 && exact.1 > 0 {
            size = exact;
        }
    }
    if size.0 > 0 && size.1 > 0 {
        let inches = ((size.0 * size.0 + size.1 * size.1).isqrt() * 100 / 254 + 5) / 10;
        about.push(format!("{inches} Zoll"));
    }
    Some((if name.is_empty() { format!("Bildschirm von {maker}") } else { name }, about.join(", ")))
}

/// Namen von Herstellern und Geräten, siehe `daten/bauen.py`
pub const NAMES: &str = r"C:\Windows\Geraete.txt";
/// Hersteller und Gerät aus der Liste. Die Geräte eines Herstellers stehen eingerückt unter ihm.
fn listed(names: &str, maker: u32, device: u32) -> (Option<&str>, Option<&str>) {
    let (maker, device) = (format!("{maker:04x} "), format!("\t{device:04x} "));
    let mut lines = names.lines();
    let Some(maker) = lines.find_map(|line| line.strip_prefix(maker.as_str())) else { return (None, None) };
    (Some(maker), lines.take_while(|line| line.starts_with('\t')).find_map(|line| line.strip_prefix(device.as_str())))
}

/// Gerät am PCI-Bus: Hersteller und Nummer, Art, Anschluss (Tempo, Leitungen)
#[derive(Clone, Copy)]
pub struct Card {
    pub id: u32,
    pub class: u32,
    pub link: u32,
}
impl Card {
    /// Kurzer Name des Herstellers, bei den bekannten
    fn brand(&self) -> Option<&'static str> {
        Some(match self.id & 0xffff {
            0x1022 | 0x1002 => "AMD",
            0x10de => "NVIDIA",
            0x8086 => "Intel",
            0x10ec => "Realtek",
            0x14e4 => "Broadcom",
            0x14c3 => "MediaTek",
            0x168c | 0x17cb => "Qualcomm",
            0x1d6a => "Marvell/Aquantia",
            0x11ab | 0x1b4b => "Marvell",
            0x1106 => "VIA",
            0x1b21 => "ASMedia",
            0x144d => "Samsung",
            0x15b7 => "SanDisk/Western Digital",
            0x1c5c => "SK hynix",
            0x1344 | 0xc0a9 => "Micron/Crucial",
            0x2646 => "Kingston",
            0x1987 => "Phison",
            0x15ad => "VMware",
            0x80ee => "VirtualBox",
            0x1b36 => "QEMU",
            0x1414 => "Microsoft",
            _ => return None,
        })
    }
    /// Nur der Hersteller, leer = unbekannt
    #[allow(dead_code)] // Den Hersteller für sich zeigt nur der Geräte-Manager.
    pub fn maker(&self, names: &str) -> String {
        self.brand().or(listed(names, self.id & 0xffff, 0).0).unwrap_or_default().into()
    }
    /// `names` ist der Inhalt von `NAMES`. Steht ein Gerät nicht darin, hilft der Hersteller schon weiter.
    pub fn name(&self, names: &str) -> String {
        let device = self.id >> 16;
        match (self.id & 0xffff, device) {
            (0x1234, 0x1111) => return "QEMU-Bildschirm".into(),
            (0x1af4, 0x1000 | 0x1041) => return "VirtIO-Netzwerkkarte".into(),
            (0x1af4, 0x1001 | 0x1042) => return "VirtIO-Datenträger".into(),
            (0x1af4, 0x1050) => return "VirtIO-Grafikkarte".into(),
            (0x1af4, 0x1059) => return "VirtIO-Ton".into(),
            _ => {}
        }
        let (listed, model) = listed(names, self.id & 0xffff, device);
        // „Intel Corporation“ steht hier kürzer.
        let maker = self.brand().or(listed);
        match (maker, model) {
            // „GA102 [GeForce RTX 3090]“: Der Verkaufsname steht in Klammern dahinter.
            (Some(maker), Some(model)) => {
                let model = model.strip_suffix(']').and_then(|model| model.rsplit_once('[')).map_or(model, |parts| parts.1);
                if model.to_lowercase().starts_with(&maker.to_lowercase()) { model.into() } else { format!("{maker} {model}") }
            }
            (Some(maker), None) => format!("{maker}, Gerät {device:04x}"),
            (None, _) => format!("Gerät {:04x}:{device:04x}", self.id & 0xffff),
        }
    }
    fn port(&self) -> String {
        match (self.link & 15, self.link >> 8) {
            (0, _) | (_, 0) => "PCI".into(),
            (speed, lanes) => format!("PCI Express {speed}.0 ×{lanes}"),
        }
    }
}
/// Was sich zusammentragen ließ
pub struct Facts<'a> {
    /// Inhalt von `NAMES`
    pub names: &'a str,
    /// Tabelle der Firmware ohne Kopf
    pub smbios: &'a [u8],
    pub edid: &'a [u8],
    /// Auflösung, die gerade gilt
    pub shown: (u32, u32),
    pub cards: &'a [Card],
    /// Größe des Datenträgers, 0 = C: liegt im Arbeitsspeicher und ist so groß wie das zweite
    pub disk: (u64, u64),
    /// Laufwerke, siehe `nt::system::DriveRow`. Ohne Angabe liegt C: auf dem ersten Datenträger.
    pub drives: &'a [nt::system::DriveRow],
}
/// Erst die Abschnitte aus Paaren, dann die Tabellen
pub fn report(facts: &Facts) -> Vec<Section> {
    let all = entries(facts.smbios);
    let first = |kind: u8| all.iter().find(|entry| entry.kind == kind);
    let text = |kind: u8, at: usize| first(kind).map_or(String::new(), |entry| entry.text(at));
    // Ohne eigene Angabe zum Mainboard hilft die zum ganzen Gerät.
    let device = [text(1, 4), text(1, 5)];
    let board = [text(2, 4), text(2, 5)];
    let own = !board[1].is_empty();
    let bios = [text(0, 5), text(0, 8)];
    let mut sections = vec![processor(first(4)), Section::pairs("Mainboard", &[
        ("PC", if own && !device[1].is_empty() && device[1] != board[1] { device.iter().filter(|text| !text.is_empty()).cloned().collect::<Vec<_>>().join(" ") } else { String::new() }),
        ("Hersteller", if own { board[0].clone() } else { device[0].clone() }),
        ("Modell", if own { board[1].clone() } else { device[1].clone() }),
        ("Version", if own { text(2, 6) } else { text(1, 6) }),
        ("BIOS", match (bios[0].is_empty(), bios[1].is_empty()) {
            (true, _) => text(0, 4),
            (_, true) => format!("Fassung {}", bios[0]),
            _ => format!("Fassung {} vom {}", bios[0], date(&bios[1])),
        }),
    ])];
    for card in facts.cards.iter().filter(|card| card.class >> 16 == 3) {
        sections.push(Section::pairs("Grafik", &[("Modell", card.name(facts.names)), ("Anschluss", card.port())]));
    }
    let shown = format!("{} × {}", facts.shown.0, facts.shown.1);
    sections.push(Section::pairs("Bildschirm", &match screen(facts.edid) {
        Some((name, about)) if about.starts_with(&shown) => vec![("Modell", name), ("Bild", about)],
        Some((name, about)) => vec![("Modell", name), ("Bild", about), ("Eingestellt", shown)],
        None => vec![("Bild", shown)],
    }));
    sections.push(memory(&all));

    let mut drives = Vec::new();
    if facts.disk.0 == 0 {
        drives.push(vec!["C:".into(), size(facts.disk.1, 1000), "Vom Startmedium geladen".to_string(), "Arbeitsspeicher, vergisst alles beim Ausschalten".into(), String::new()]);
    }
    let mut number = 0;
    for card in facts.cards.iter().filter(|card| card.class >> 16 == 1) {
        let kind = match card.class >> 8 & 0xff {
            6 => "SATA",
            8 => "NVMe",
            4 => "RAID",
            _ => "",
        };
        let port = if kind.is_empty() { card.port() } else { format!("{kind}, {}", card.port()) };
        if !matches!(card.id, 0x1001_1af4 | 0x1042_1af4) {
            drives.push(vec!["Nicht eingebunden".into(), String::new(), card.name(facts.names), "Noch kein Treiber".into(), port]);
            continue;
        }
        let on: Vec<_> = facts.drives.iter().filter(|drive| drive.disk == number).collect();
        let mut letters = on.iter().filter_map(|drive| char::from_u32(drive.letter)).map(|letter| format!("{letter}:")).collect::<Vec<_>>().join(", ");
        let mut all = on.first().map_or(0, |drive| (u64::from(drive.sectors[1]) << 32 | u64::from(drive.sectors[0])) * 512);
        if number == 0 && on.is_empty() && facts.disk.0 != 0 {
            (letters, all) = ("C:".into(), facts.disk.0);
        }
        number += 1;
        drives.push(if letters.is_empty() { vec!["Nicht eingebunden".into(), String::new(), card.name(facts.names), "Nicht lesbar".into(), port] }
            else { vec![letters, size(all, 1000), card.name(facts.names), "Virtuell".into(), port] });
    }
    sections.push(Section::table("Laufwerke".into(), &["Laufwerk", "Größe", "Modell", "Art", "Anschluss"], drives, ""));

    let others = facts.cards.iter().filter_map(|card| {
        let name = match (card.class >> 16, card.class >> 8 & 0xff) {
            (2, 0) => "Netzwerk",
            (2, 0x80) | (0x0d, _) => "WLAN oder Funk",
            (4, 1 | 3) => "Ton",
            (0x0c, 3) => "USB",
            _ => return None,
        };
        Some(vec![name.into(), card.name(facts.names), card.port()])
    }).collect();
    sections.push(Section::table("Netzwerk, Ton und USB".into(), &["Bauteil", "Modell", "Anschluss"], others, ""));
    sections.retain(|section| !section.rows.is_empty());
    sections
}
/// Alles als Text zum Weitergeben. Seriennummern stehen nirgends darin.
pub fn plain(version: &str, sections: &[Section]) -> String {
    let mut out = format!("{version}\r\n");
    for section in sections {
        out += &format!("\r\n{}\r\n", section.title);
        for row in &section.rows {
            let cells: Vec<String> = if section.head.is_empty() { vec![row.join(": ")] } else {
                row.iter().zip(&section.head).filter(|cell| !cell.0.is_empty()).map(|(cell, head)| format!("{head}: {cell}")).collect()
            };
            out += &format!("  {}\r\n", cells.join(", "));
        }
    }
    out
}
