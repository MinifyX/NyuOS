// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Papierkorb: hinein, ansehen, zurücklegen, leeren. Nur in NyuOS, auf echtem Windows ginge es an den eigenen Papierkorb.
use crate::{copying::{exists, load, store}, say, wide, Random};
use alloc::{string::String, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHFileOperationW(order: *mut Order) -> i32;
    fn SHQueryRecycleBinW(root: *const u16, info: *mut Summary) -> u32;
    fn SHEmptyRecycleBinW(owner: u64, root: *const u16, flags: u32) -> u32;
}
/// SHFILEOPSTRUCTW, mit 32 Bit ohne Lücken
#[cfg_attr(target_pointer_width = "64", repr(C))]
#[cfg_attr(target_pointer_width = "32", repr(C, packed))]
struct Order {
    owner: nt::Word,
    work: u32,
    from: *const u16,
    to: *const u16,
    flags: u16,
    aborted: i32,
    names: nt::Word,
    title: *const u16,
}
/// Löschen über `shell32` in den Papierkorb, ohne Fragen und Meldungen
unsafe fn delete(paths: &[&str]) -> i32 {
    let mut from: Vec<u16> = paths.iter().flat_map(|path| wide(path)).collect();
    from.push(0);
    SHFileOperationW(&mut Order { owner: 0, work: 3, from: from.as_ptr(), to: null(), flags: 0x40 | 0x10 | 0x400 | 4, aborted: 0, names: 0, title: null() })
}
/// SHQUERYRBINFO, mit 32 Bit ohne Lücke hinter der Größe
#[cfg_attr(target_pointer_width = "64", repr(C))]
#[cfg_attr(target_pointer_width = "32", repr(C, packed))]
#[derive(Clone, Copy, Default)]
struct Summary {
    size: u32,
    bytes: nt::Full,
    count: nt::Full,
}
unsafe fn query() -> (u64, u64) {
    let mut info = Summary::default();
    info.size = size_of::<Summary>() as u32;
    assert_eq!(SHQueryRecycleBinW(null(), &mut info), 0);
    (info.bytes, info.count)
}
fn text(path: &[u16]) -> String {
    String::from_utf16_lossy(path)
}
fn units(path: &str) -> Vec<u16> {
    path.encode_utf16().collect()
}

pub unsafe fn run() {
    papierkorb::empty().unwrap();
    assert_eq!(query(), (0, 0));
    assert_eq!(SHEmptyRecycleBinW(0, null(), 7), 0x8000_ffff);

    let folder = r"C:\Benutzer\Nutzer\Dokumente\korb";
    let path = |name: &str| alloc::format!("{folder}\\{name}");
    let make = |name: &str| assert!(CreateDirectoryW(wide(&path(name)).as_ptr(), 0) != 0);
    make("");
    make("voll");
    make(r"voll\innen");
    store(&path("eins.txt"), b"eins");
    store(&path(r"voll\a.bin"), &[7; 5000]);
    store(&path(r"voll\innen\b.bin"), &[8; 300]);
    // Datei und Ordner auf einmal
    assert_eq!(delete(&[&path("eins.txt"), &path("voll")]), 0);
    assert!(!exists(&path("eins.txt")) && !exists(&path("voll")));
    assert_eq!(query(), (5304, 2));
    // Zweimal derselbe Name ist kein Problem.
    store(&path("eins.txt"), b"zwei");
    assert_eq!(delete(&[&path("eins.txt")]), 0);
    let all = papierkorb::items();
    assert!(all.len() == 3 && all.windows(2).all(|two| two[0].when >= two[1].when));
    let file = all.iter().find(|item| !item.folder && load(&text(&item.now)).as_deref() == Some(b"eins")).unwrap();
    let full = all.iter().find(|item| item.folder).unwrap();
    assert!(text(&file.from) == path("eins.txt") && file.size == 4 && text(&file.now).ends_with(".txt"));
    assert!(text(&full.from) == path("voll") && full.size == 5300);
    // Zurück an die alte Stelle, aber nie über etwas anderes.
    store(&path("eins.txt"), b"neu");
    assert!(matches!(file.restore(&file.from), Err(80 | 183)));
    assert!(load(&path("eins.txt")).as_deref() == Some(b"neu") && load(&text(&file.now)).as_deref() == Some(b"eins"));
    file.restore(&units(&path("eins (2).txt"))).unwrap();
    full.restore(&full.from).unwrap();
    assert!(load(&path("eins (2).txt")).as_deref() == Some(b"eins") && load(&path(r"voll\innen\b.bin")).as_deref() == Some(&[8; 300]));
    assert_eq!(query(), (4, 1));
    // Auch wenn es den Ordner darüber nicht mehr gibt
    assert_eq!(delete(&[&path(r"voll\innen\b.bin"), &path("voll")]), 0);
    let inner = papierkorb::items().into_iter().find(|item| text(&item.from).ends_with("b.bin")).unwrap();
    inner.restore(&inner.from).unwrap();
    assert!(exists(&path(r"voll\innen\b.bin")) && !exists(&path(r"voll\a.bin")));
    // Was jemand offen hat, bleibt, wo es ist, und im Papierkorb bleibt kein Rest.
    let open = CreateFileW(wide(&path("eins.txt")).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    let before = query();
    assert_eq!(delete(&[&path("eins.txt")]), 32);
    assert!(exists(&path("eins.txt")) && query() == before);
    CloseHandle(open);
    // Aus dem Papierkorb in den Papierkorb geht nicht, und fremde Papierkörbe sind zu.
    let item = &papierkorb::items()[0];
    assert_eq!(papierkorb::throw(&item.now).err(), Some(papierkorb::ALREADY_THERE));
    assert_eq!(delete(&[&text(&item.now)]), 50);
    for path in [r"C:\$recycle.bin", r"C:\"] {
        assert_eq!(papierkorb::throw(&units(path)).err(), Some(papierkorb::ALREADY_THERE), "{path}");
    }
    let foreign = CreateFileW(wide(r"C:\$Recycle.Bin\S-1-5-18\x").as_ptr(), 0x4000_0000, 0, 0, 1, 0, 0);
    assert_eq!(foreign, u64::MAX);
    assert!(CreateDirectoryW(wide(r"C:\$Recycle.Bin\S-1-5-21-1-2-3-4").as_ptr(), 0) == 0);
    broken();
    assert_eq!(SHEmptyRecycleBinW(0, null(), 7), 0);
    assert_eq!(query(), (0, 0));
    assert!(papierkorb::search(&papierkorb::join(&papierkorb::folder(67).unwrap(), &[42])).is_empty(), "Reste im Papierkorb");
    papierkorb::delete(&units(folder)).unwrap();
    say!("Papierkorb: OK");
}
/// Beschädigte Beschreibungen führen nie irgendwohin.
unsafe fn broken() {
    let build = |version: u64, name: &str| {
        let mut data: Vec<u8> = [version, 5, 6].iter().flat_map(|value| value.to_le_bytes()).collect();
        data.extend((name.encode_utf16().count() as u32 + 1).to_le_bytes());
        data.extend(wide(name).iter().flat_map(|unit| unit.to_le_bytes()));
        data
    };
    let good = build(2, r"C:\Ordner\Datei.txt");
    assert_eq!(papierkorb::read(&good), Some((5, 6, units(r"C:\Ordner\Datei.txt"))));
    for name in ["", "C:", r"C:\", "Datei", r"C:\a\..\b", r"C:\a/../b", r"\\server\x", r"C:\$RECYCLE.BIN\x"] {
        assert_eq!(papierkorb::read(&build(2, name)), None, "{name}");
    }
    assert_eq!(papierkorb::read(&build(3, r"C:\Ordner\Datei.txt")), None);
    (0..good.len()).for_each(|end| drop(papierkorb::read(&good[..end])));
    let mut random = Random(0x5eed_4321);
    for _ in 0..2000 {
        let mut data = good.clone();
        for _ in 0..3 {
            let at = random.below(data.len() as u64) as usize;
            data[at] = random.below(256) as u8;
        }
        papierkorb::read(&data);
    }
    // Ein $I ohne $R zählt nicht, und umgekehrt auch nicht. Beides verschwindet beim Leeren.
    let bin = text(&papierkorb::folder(67).unwrap());
    let before = papierkorb::items().len();
    store(&alloc::format!("{bin}\\$IABCDEF.txt"), &good);
    store(&alloc::format!("{bin}\\$RGHIJKL.txt"), b"x");
    assert_eq!(papierkorb::items().len(), before);
}
