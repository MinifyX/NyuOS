// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Firmware über den PC sagt. Läuft auch auf echtem Windows.
use crate::{hardware::{plain, report, Card, Facts, NAMES}, say, Random};
use uhrwerk::towns;
use alloc::{string::String, vec, vec::Vec};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemFirmwareTable(provider: u32, table: u32, buffer: *mut u8, size: u32) -> u32;
    fn EnumSystemFirmwareTables(provider: u32, buffer: *mut u8, size: u32) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, size: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(code: u32);
}
const SMBIOS: u32 = 0x5253_4d42;

pub unsafe fn run() -> Vec<u8> {
    let size = GetSystemFirmwareTable(SMBIOS, 0, null_mut(), 0);
    assert!(size > 8 && GetLastError() == 122, "{size}, Fehler {}", GetLastError());
    let mut data = vec![0xccu8; size as usize + 4];
    assert_eq!(GetSystemFirmwareTable(SMBIOS, 0, data.as_mut_ptr(), size - 1), size);
    assert!(data.iter().all(|&byte| byte == 0xcc), "Zu wenig Platz, trotzdem geschrieben");
    assert_eq!(GetSystemFirmwareTable(SMBIOS, 0, data.as_mut_ptr(), size + 4), size);
    assert!(data[size as usize..] == [0xcc; 4]);
    data.truncate(size as usize);
    // RawSMBIOSData: Fassung, Länge, dann die Einträge bis zur Nummer 127
    assert!(data[1] >= 2 && u32::from_le_bytes([data[4], data[5], data[6], data[7]]) == size - 8, "{:?}", &data[..8]);
    let (mut at, mut kinds) = (8, Vec::new());
    while at + 4 <= data.len() {
        kinds.push(data[at]);
        let texts = at + usize::from(data[at + 1]);
        at = texts + 2 + data[texts..].windows(2).position(|two| two == [0, 0]).expect("Texte ohne Ende");
    }
    assert!([0, 1, 4, 17, 127].iter().all(|kind| kinds.contains(kind)), "{kinds:?}");
    let mut list = [0xccu8; 8];
    assert_eq!(EnumSystemFirmwareTables(SMBIOS, null_mut(), 0), 4);
    assert_eq!(EnumSystemFirmwareTables(SMBIOS, list.as_mut_ptr(), 8), 4);
    assert_eq!(list, [0, 0, 0, 0, 0xcc, 0xcc, 0xcc, 0xcc]);
    SetLastError(0);
    let answer = GetSystemFirmwareTable(0x1234_5678, 0, null_mut(), 0);
    assert!(answer == 0 && GetLastError() == 1, "{answer}, Fehler {}", GetLastError());
    say!("Firmware: OK");
    data.split_off(8)
}
/// Auch aus kaputten Angaben muss „Über dieses System“ etwas Lesbares machen.
pub fn broken(table: &[u8], random: &mut Random) {
    let cards = [Card { id: 0x1111_1234, class: 0x03_0000, link: 0 }, Card { id: 0x1042_1af4, class: 0x01_0000, link: 0x401 }];
    let show = |smbios: &[u8], edid: &[u8]| plain("NyuOS", &report(&Facts { names: "", smbios, edid, shown: (1600, 900), cards: &cards, disk: (1 << 30, 0), drives: &[] }));
    let whole = show(table, &[]);
    assert!(["Prozessor", "Mainboard", "Arbeitsspeicher, zusammen", "1600 × 900", "Laufwerk: C:, Größe: 1,1 GB"].iter().all(|part| whole.contains(part)), "{whole}");
    for _ in 0..500 {
        let mut table = table[..random.below(table.len() as u64 + 1) as usize].to_vec();
        for _ in 0..random.below(40).min(table.len() as u64) {
            let at = random.below(table.len() as u64) as usize;
            table[at] = random.below(256) as u8;
        }
        let mut edid = [0; 128].map(|_: u8| random.below(256) as u8);
        edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        edid[127] = edid[..127].iter().fold(0, |sum: u8, &byte| sum.wrapping_sub(byte));
        show(&table, &edid);
        show(&table, &edid[..random.below(128) as usize]);
    }
    say!("Beschädigte Firmware-Daten: OK");
}
unsafe fn whole_file(path: &str) -> Vec<u8> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let file = CreateFileW(path.as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    assert!(file != u64::MAX, "Liste fehlt: Fehler {}", GetLastError());
    let (mut bytes, mut count) = (vec![0; 4 << 20], 0);
    assert!(ReadFile(file, bytes.as_mut_ptr(), bytes.len() as u32, &mut count, 0) != 0 && (count as usize) < bytes.len());
    CloseHandle(file);
    bytes.truncate(count as usize);
    bytes
}
/// Mitgelieferte Listen: Namen von Geräten und Orte für die Zeitzone, auch wenn sie kaputt sind
pub unsafe fn lists(random: &mut Random) {
    let read = |path: &str| String::from_utf8(whole_file(path)).expect("kein UTF-8");
    let (names, places) = (read(NAMES), read(towns::FILE));
    let card = |maker: u32, device: u32| {
        let cards = [Card { id: device << 16 | maker, class: 0x03_0000, link: 0 }];
        plain("", &report(&Facts { names: &names, smbios: &[], edid: &[], shown: (1, 1), cards: &cards, disk: (1, 0), drives: &[] }))
    };
    for (maker, device, name) in [(0x10de, 0x2204, "Modell: NVIDIA GeForce RTX 3090"), (0x8086, 0x100e, "Modell: Intel 82540EM Gigabit"), (0x5333, 0x8a01, "S3 Graphics Ltd. ViRGE"),
        (0x10de, 0xfffe, "NVIDIA, Gerät fffe"), (0xfff0, 1, "Gerät fff0:0001")] {
        let text = card(maker, device);
        assert!(text.contains(name), "{text}");
    }
    let first = |text: &str| towns::find(&places, text).into_iter().next().map(|hit| (hit.name, nt::zone::PLACES[hit.zone].key));
    for (text, name, key) in [("münchen", "München, Deutschland", "Europe/Berlin"), ("MUENCHEN", "München, Deutschland", "Europe/Berlin"), ("NYC", "New York, Vereinigte Staaten", "America/New_York"),
        ("japan", "Tokio, Japan", "Asia/Tokyo"), ("mez", "Berlin, Wien, Zürich", "Europe/Berlin"), ("usa", "New York, Vereinigte Staaten", "America/New_York"), ("York", "York, Vereinigtes Königreich", "Europe/London")] {
        assert!(first(text).is_some_and(|hit| hit.0 == name && hit.1 == key), "{text}: {:?}", first(text));
    }
    assert!(towns::find(&places, "manila")[0].named != towns::find(&places, "wien")[0].named && towns::difference(-90) == "1,5 Stunden früher");
    assert!([" , ", "", "qqxqq"].iter().all(|text| towns::find(&places, text).is_empty()) && towns::find(&places, "a").len() == towns::MOST);
    // Zerstückelt darf nichts abstürzen.
    let letters = ["\t", "\n", "[", "]", " ", "~", "=", "@", "|", "999", "ß", ""];
    for round in 0..200 {
        let list = if round % 2 == 0 { &places } else { &names };
        let mut text = String::from(&list[..list.floor_char_boundary(9000)]);
        for _ in 0..20 {
            let at = text.floor_char_boundary(random.below(text.len() as u64) as usize);
            let end = text.ceil_char_boundary(at + random.below(4) as usize);
            text.replace_range(at..end, letters[random.below(letters.len() as u64) as usize]);
        }
        if round % 2 == 0 {
            ["a", "andorra", "mez"].iter().for_each(|wanted| drop(towns::find(&text, wanted)));
        } else {
            let cards = [Card { id: 0x10_0e11, class: 0x03_0000, link: 0 }];
            drop(report(&Facts { names: &text, smbios: &[], edid: &[], shown: (1, 1), cards: &cards, disk: (1, 0), drives: &[] }));
        }
    }
    say!("Listen: OK");
}
