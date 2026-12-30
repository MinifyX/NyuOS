// SPDX-License-Identifier: GPL-2.0-or-later
//! Datenbanken des Windows Installers. Läuft genauso auf echtem Windows, `pakete.txt` ist von dort. Installiert wird hier nichts.
use alloc::{format, string::String, vec, vec::Vec};
use core::{fmt::Write, ptr::{null, null_mut}};

#[bridge::import]
#[link(name = "msi", kind = "raw-dylib")]
extern "system" {
    fn MsiCloseHandle(handle: u32) -> u32;
    fn MsiCreateRecord(count: u32) -> u32;
    fn MsiRecordIsNull(record: u32, field: u32) -> i32;
    fn MsiRecordDataSize(record: u32, field: u32) -> u32;
    fn MsiRecordSetInteger(record: u32, field: u32, value: i32) -> u32;
    fn MsiRecordSetStringA(record: u32, field: u32, text: *const u8) -> u32;
    fn MsiRecordSetStringW(record: u32, field: u32, text: *const u16) -> u32;
    fn MsiRecordGetInteger(record: u32, field: u32) -> i32;
    fn MsiRecordGetStringA(record: u32, field: u32, buffer: *mut u8, size: *mut u32) -> u32;
    fn MsiRecordGetStringW(record: u32, field: u32, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiRecordGetFieldCount(record: u32) -> u32;
    fn MsiRecordSetStreamW(record: u32, field: u32, path: *const u16) -> u32;
    fn MsiRecordReadStream(record: u32, field: u32, buffer: *mut u8, size: *mut u32) -> u32;
    fn MsiRecordClearData(record: u32) -> u32;
    fn MsiFormatRecordA(install: u32, record: u32, buffer: *mut u8, size: *mut u32) -> u32;
    fn MsiFormatRecordW(install: u32, record: u32, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiGetLastErrorRecord() -> u32;
    fn MsiOpenDatabaseA(path: *const u8, mode: u64, database: *mut u32) -> u32;
    fn MsiOpenDatabaseW(path: *const u16, mode: u64, database: *mut u32) -> u32;
    fn MsiDatabaseOpenViewW(database: u32, query: *const u16, view: *mut u32) -> u32;
    fn MsiDatabaseOpenViewA(database: u32, query: *const u8, view: *mut u32) -> u32;
    fn MsiViewExecute(view: u32, record: u32) -> u32;
    fn MsiViewFetch(view: u32, record: *mut u32) -> u32;
    fn MsiViewModify(view: u32, kind: i32, record: u32) -> u32;
    fn MsiViewGetErrorW(view: u32, buffer: *mut u16, size: *mut u32) -> i32;
    fn MsiViewGetColumnInfo(view: u32, kind: i32, record: *mut u32) -> u32;
    fn MsiViewClose(view: u32) -> u32;
    fn MsiDatabaseCommit(database: u32) -> u32;
    fn MsiGetDatabaseState(database: u32) -> i32;
    fn MsiDatabaseIsTablePersistentW(database: u32, table: *const u16) -> u32;
    fn MsiDatabaseGetPrimaryKeysW(database: u32, table: *const u16, record: *mut u32) -> u32;
    fn MsiDatabaseExportW(database: u32, table: *const u16, folder: *const u16, file: *const u16) -> u32;
    fn MsiDatabaseImportW(database: u32, folder: *const u16, file: *const u16) -> u32;
    fn MsiDatabaseMergeW(database: u32, other: u32, table: *const u16) -> u32;
    fn MsiDatabaseGenerateTransformW(database: u32, base: u32, path: *const u16, one: i32, two: i32) -> u32;
    fn MsiDatabaseApplyTransformW(database: u32, path: *const u16, errors: i32) -> u32;
    fn MsiCreateTransformSummaryInfoW(database: u32, base: u32, path: *const u16, errors: i32, checks: i32) -> u32;
    fn MsiGetSummaryInformationW(database: u32, path: *const u16, changes: u32, summary: *mut u32) -> u32;
    fn MsiSummaryInfoGetPropertyCount(summary: u32, count: *mut u32) -> u32;
    fn MsiSummaryInfoGetPropertyW(summary: u32, id: u32, kind: *mut u32, number: *mut i32, time: *mut [u32; 2], buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiSummaryInfoSetPropertyW(summary: u32, id: u32, kind: u32, number: i32, time: *const [u32; 2], text: *const u16) -> u32;
    fn MsiSummaryInfoPersist(summary: u32) -> u32;
    fn MsiVerifyPackageW(path: *const u16) -> u32;
    fn MsiGetFileHashW(path: *const u16, options: u32, hash: *mut [u32; 5]) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetTickCount64() -> nt::Full;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn write(path: &str, data: &[u8]) {
    let file = CreateFileW(wide(path).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    let mut count = 0;
    WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0);
    CloseHandle(file);
}
unsafe fn read(path: &str) -> Option<Vec<u8>> {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let (mut data, mut count) = (vec![0; 1 << 20], 0);
    ReadFile(file, data.as_mut_ptr(), 1 << 20, &mut count, 0);
    CloseHandle(file);
    data.truncate(count as usize);
    Some(data)
}
unsafe fn text(record: u32, field: u32) -> String {
    let (mut buffer, mut size) = ([0u16; 600], 600);
    match MsiRecordGetStringW(record, field, buffer.as_mut_ptr(), &mut size) {
        0 => String::from_utf16_lossy(&buffer[..size as usize]),
        1804 => {
            let mut size = 0;
            MsiRecordReadStream(record, field, null_mut(), &mut size);
            format!("<{size} Bytes>")
        }
        code => format!("<{code}>"),
    }
}
/// `secret` ersetzt den Ordner, der jedes Mal anders heißt.
unsafe fn fields(record: u32, secret: &str) -> String {
    let all: Vec<String> = (1..=MsiRecordGetFieldCount(record)).map(|field| text(record, field)).collect();
    all.join("|").replace(secret, "ORDNER")
}
unsafe fn last(secret: &str) -> String {
    match MsiGetLastErrorRecord() {
        0 => "-".into(),
        record => {
            let text = fields(record, secret);
            MsiCloseHandle(record);
            text
        }
    }
}
unsafe fn query(out: &mut String, folder: &str, database: u32, sql: &str) {
    let _ = writeln!(out, "> {sql}");
    let mut view = 0;
    let code = MsiDatabaseOpenViewW(database, wide(sql).as_ptr(), &mut view);
    if code != 0 {
        let _ = writeln!(out, "! {code} {}", last(folder));
        return;
    }
    let code = MsiViewExecute(view, 0);
    if code != 0 {
        let _ = writeln!(out, "! {code} {}", last(folder));
    } else if sql.starts_with("SELECT") {
        loop {
            let mut record = 7;
            let code = MsiViewFetch(view, &mut record);
            if code != 0 {
                let _ = writeln!(out, "Ende {code} {record}");
                break;
            }
            let _ = writeln!(out, "= {}", fields(record, folder));
            MsiCloseHandle(record);
        }
    }
    MsiCloseHandle(view);
}

unsafe fn records(out: &mut String, folder: &str) {
    let record = MsiCreateRecord(3);
    let _ = writeln!(out, "Datensatz {} {} {}", MsiRecordGetFieldCount(record), MsiCreateRecord(65536), MsiRecordGetFieldCount(0));
    MsiRecordSetInteger(record, 1, -5);
    MsiRecordSetStringW(record, 2, wide("Grüße").as_ptr());
    let _ = writeln!(out, "Setzen {} {} {}", MsiRecordSetInteger(record, 4, 1), MsiRecordSetInteger(0, 1, 1), MsiRecordSetStringA(record, 0, c"[1]: [2]".as_ptr().cast()));
    for field in 0..5 {
        let _ = writeln!(out, "Feld {field}: leer {} Größe {} Zahl {}", MsiRecordIsNull(record, field), MsiRecordDataSize(record, field), MsiRecordGetInteger(record, field));
    }
    for (room, has_buffer) in [(0, false), (0, true), (1, true), (3, true), (5, true), (6, true)] {
        let (mut buffer, mut size) = ([0x2au16; 8], room);
        let code = MsiRecordGetStringW(record, 2, if has_buffer { buffer.as_mut_ptr() } else { null_mut() }, &mut size);
        let _ = writeln!(out, "Text {room} {has_buffer}: {code} {size} {buffer:x?}");
        let (mut buffer, mut size) = ([0x2au8; 8], room);
        let code = MsiRecordGetStringA(record, 1, if has_buffer { buffer.as_mut_ptr() } else { null_mut() }, &mut size);
        let _ = writeln!(out, "Text A {room} {has_buffer}: {code} {size} {buffer:x?}");
    }
    let mut buffer = [0u16; 8];
    let _ = writeln!(out, "Ohne Größe {} {}", MsiRecordGetStringW(record, 2, null_mut(), null_mut()), MsiRecordGetStringW(record, 2, buffer.as_mut_ptr(), null_mut()));
    let mut size = 8;
    let _ = writeln!(out, "Feld 9: {} {size}", MsiRecordGetStringW(record, 9, buffer.as_mut_ptr(), &mut size));
    for room in [0, 5, 10, 11] {
        let (mut buffer, mut size) = ([0x2au16; 12], room);
        let code = MsiFormatRecordW(0, record, buffer.as_mut_ptr(), &mut size);
        let _ = writeln!(out, "Format {room}: {code} {size} {buffer:x?}");
    }
    // Ohne Umlaute, NyuOS hat einen anderen Zeichensatz.
    MsiRecordSetStringW(record, 2, wide("Gruss").as_ptr());
    let (mut buffer, mut size) = ([0u8; 12], 12);
    let _ = writeln!(out, "Format A {} {size}", MsiFormatRecordA(0, record, buffer.as_mut_ptr(), &mut size));
    // Ströme
    write(&format!("{folder}\\strom"), b"0123456789");
    let _ = writeln!(out, "Strom {} {}", MsiRecordSetStreamW(record, 3, wide(&format!("{folder}\\strom")).as_ptr()), MsiRecordSetStreamW(record, 3, wide(&format!("{folder}\\fehlt")).as_ptr()));
    let _ = writeln!(out, "Strom: leer {} Größe {} Zahl {}", MsiRecordIsNull(record, 3), MsiRecordDataSize(record, 3), MsiRecordGetInteger(record, 3));
    for room in [4, 4, 4, 4] {
        let (mut buffer, mut size) = ([b'*'; 6], room);
        let code = MsiRecordReadStream(record, 3, buffer.as_mut_ptr(), &mut size);
        let _ = writeln!(out, "Lesen {code} {size} {}", String::from_utf8_lossy(&buffer));
    }
    let mut size = 1;
    let _ = writeln!(out, "Von vorn {}", MsiRecordSetStreamW(record, 3, null()));
    let _ = writeln!(out, "Lesen {} {size} {}", MsiRecordReadStream(record, 3, [0u8; 4].as_mut_ptr(), &mut size), MsiRecordReadStream(record, 2, null_mut(), &mut size));
    let _ = writeln!(out, "Leeren {} {} {}", MsiRecordClearData(record), MsiRecordIsNull(record, 2), MsiRecordIsNull(record, 0));
    let _ = writeln!(out, "Zu {} {} {}", MsiCloseHandle(record), MsiCloseHandle(record), MsiCloseHandle(0));
}
const TABLES: [&str; 8] = ["CREATE TABLE `Datei` (`Datei` CHAR(72) NOT NULL, `Zahl` LONG NOT NULL, `Text` LONGCHAR LOCALIZABLE, `Bild` OBJECT PRIMARY KEY `Datei`)",
    "INSERT INTO `Datei` (`Datei`, `Zahl`, `Text`) VALUES ('eins', 1, 'Ä [x]')", "INSERT INTO `Datei` (`Datei`, `Zahl`) VALUES ('zwei', 22)", "INSERT INTO `Datei` (`Datei`) VALUES ('drei')",
    "SELECT * FROM `Datei`", "SELECT `Datei` FROM `Datei` WHERE `Zahl` > 5", "SELECT `X` FROM `Datei`", "SELECT `Datei` FROM `Nichts`"];
unsafe fn databases(out: &mut String, folder: &str) {
    let path = format!("{folder}\\a.msi");
    let mut database = 9;
    let _ = writeln!(out, "Fehlt {} {database} {}", MsiOpenDatabaseW(wide(&path).as_ptr(), 0, &mut database), last(folder));
    write(&path, b"Das ist kein Paket.");
    let _ = writeln!(out, "Kein Paket {} {}", MsiOpenDatabaseW(wide(&path).as_ptr(), 0, &mut database), MsiVerifyPackageW(wide(&path).as_ptr()));
    let _ = writeln!(out, "Falsch {} {}", MsiOpenDatabaseW(null(), 0, &mut database), MsiOpenDatabaseW(wide(&path).as_ptr(), 77, &mut database));
    let _ = writeln!(out, "Neu {} {}", MsiOpenDatabaseW(wide(&path).as_ptr(), 3, &mut database), MsiGetDatabaseState(database));
    for sql in TABLES {
        query(out, folder, database, sql);
    }
    // Spalten, Schlüssel, Ändern über Datensätze
    let (mut view, mut record) = (0, 0);
    MsiDatabaseOpenViewW(database, wide("SELECT `Datei`, `Zahl`, `Text`, `Bild` FROM `Datei`").as_ptr(), &mut view);
    for kind in [0, 1, 2] {
        let code = MsiViewGetColumnInfo(view, kind, &mut record);
        let _ = writeln!(out, "Spalten {code} {}", if code == 0 { fields(record, folder) } else { String::new() });
    }
    let _ = writeln!(out, "Holen vor dem Ausführen {}", MsiViewFetch(view, &mut record));
    let _ = writeln!(out, "Ausführen {} Holen {} {}", MsiViewExecute(view, 0), MsiViewFetch(view, &mut record), fields(record, folder));
    MsiRecordSetInteger(record, 2, 5);
    MsiRecordSetStreamW(record, 4, wide(&format!("{folder}\\strom")).as_ptr());
    let _ = writeln!(out, "Ändern {}", MsiViewModify(view, 2, record));
    MsiRecordSetStringW(record, 1, wide("neu").as_ptr());
    let _ = writeln!(out, "Einfügen {} noch einmal {}", MsiViewModify(view, 1, record), MsiViewModify(view, 1, record));
    MsiRecordSetInteger(record, 2, 6);
    let _ = writeln!(out, "Zuweisen {}", MsiViewModify(view, 3, record));
    let _ = writeln!(out, "Zusammenführen gleich {}", MsiViewModify(view, 5, record));
    MsiRecordSetInteger(record, 2, 7);
    let _ = writeln!(out, "Zusammenführen anders {}", MsiViewModify(view, 5, record));
    let _ = writeln!(out, "Unbekannt {} {}", MsiViewModify(view, 55, record), MsiViewModify(view, 1, 0));
    let _ = writeln!(out, "Schließen {}", MsiViewClose(view));
    let _ = writeln!(out, "Ausführen {} Holen {} {}", MsiViewExecute(view, 0), MsiViewFetch(view, &mut record), text(record, 1));
    let _ = writeln!(out, "Löschen {}", MsiViewModify(view, 6, record));
    let (mut buffer, mut size) = ([0u16; 20], 20);
    let _ = writeln!(out, "Fehler {} {size}", MsiViewGetErrorW(view, buffer.as_mut_ptr(), &mut size));
    MsiCloseHandle(view);
    query(out, folder, database, "SELECT * FROM `Datei`");
    query(out, folder, database, "SELECT `Name` FROM `_Streams`");
    for table in ["Datei", "Nichts", "_Tables"] {
        let code = MsiDatabaseGetPrimaryKeysW(database, wide(table).as_ptr(), &mut record);
        let _ = writeln!(out, "Schlüssel {table} {code} {} | {}", if code == 0 { text(record, 0) } else { String::new() }, if code == 0 { fields(record, folder) } else { String::new() });
        let _ = writeln!(out, "Bleibt {}", MsiDatabaseIsTablePersistentW(database, wide(table).as_ptr()));
    }
    // Zusammenfassung
    let (mut summary, mut count) = (0, 0);
    let _ = writeln!(out, "Zusammenfassung {} {} {count}", MsiGetSummaryInformationW(database, null(), 3, &mut summary), MsiSummaryInfoGetPropertyCount(summary, &mut count));
    let _ = writeln!(out, "Setzen {} {} {} {} {} {}", MsiSummaryInfoSetPropertyW(summary, 2, 30, 0, null(), wide("Prüfung").as_ptr()), MsiSummaryInfoSetPropertyW(summary, 14, 30, 0, null(), wide("x").as_ptr()),
        MsiSummaryInfoSetPropertyW(summary, 14, 3, 200, null(), null()), MsiSummaryInfoSetPropertyW(summary, 12, 64, 0, &[5, 6], null()), MsiSummaryInfoSetPropertyW(summary, 15, 3, 2, null(), null()),
        MsiSummaryInfoSetPropertyW(summary, 25, 3, 2, null(), null()));
    for id in [1, 2, 12, 14, 15, 20] {
        let (mut kind, mut number, mut time, mut buffer, mut size) = (99, 98, [97; 2], [0u16; 20], 20);
        let code = MsiSummaryInfoGetPropertyW(summary, id, &mut kind, &mut number, &mut time, buffer.as_mut_ptr(), &mut size);
        let _ = writeln!(out, "Angabe {id}: {code} {kind} {number} {time:?} {}", String::from_utf16_lossy(&buffer).trim_end_matches('\0'));
    }
    let (mut kind, mut size) = (0, 3);
    let _ = writeln!(out, "Zu kurz {} {size}", MsiSummaryInfoGetPropertyW(summary, 2, &mut kind, null_mut(), null_mut(), [0u16; 3].as_mut_ptr(), &mut size));
    let _ = writeln!(out, "Sichern {} Zu {}", MsiSummaryInfoPersist(summary), MsiCloseHandle(summary));
    // Text und zurück
    let _ = writeln!(out, "Ausgeben {} {}", MsiDatabaseExportW(database, wide("Datei").as_ptr(), wide(folder).as_ptr(), wide("datei.idt").as_ptr()), MsiDatabaseExportW(database, wide("Nichts").as_ptr(), wide(folder).as_ptr(), wide("n.idt").as_ptr()));
    let _ = writeln!(out, "{:?}", String::from_utf8_lossy(&read(&format!("{folder}\\datei.idt")).unwrap_or_default()).split('\n').take(3).collect::<Vec<_>>());
    let _ = writeln!(out, "Strom daneben {:?}", read(&format!("{folder}\\Datei\\neu.ibd")).map(|data| data.len()));
    let _ = writeln!(out, "Speichern {} Zu {}", MsiDatabaseCommit(database), MsiCloseHandle(database));
    let _ = writeln!(out, "Prüfen {}", MsiVerifyPackageW(wide(&path).as_ptr()));

    let (mut one, mut other) = (0, 0);
    let ansi: Vec<u8> = path.bytes().chain([0]).collect();
    let copy = wide(&format!("{folder}\\b.msi"));
    let _ = writeln!(out, "Lesen {} {} Kopie {} {}", MsiOpenDatabaseA(ansi.as_ptr(), 0, &mut one), MsiGetDatabaseState(one), MsiOpenDatabaseW(wide(&path).as_ptr(), copy.as_ptr() as u64, &mut other), MsiGetDatabaseState(other));
    query(out, folder, other, "UPDATE `Datei` SET `Zahl` = 77 WHERE `Datei` = 'zwei'");
    query(out, folder, other, "DELETE FROM `Datei` WHERE `Datei` = 'neu'");
    query(out, folder, other, "CREATE TABLE `Mehr` (`K` SHORT NOT NULL PRIMARY KEY `K`)");
    query(out, folder, other, "INSERT INTO `Mehr` (`K`) VALUES (3)");
    query(out, folder, other, "INSERT INTO `Mehr` (`K`) VALUES (3)");
    let transform = wide(&format!("{folder}\\t.mst"));
    let _ = writeln!(out, "Unterschied {} {} gleich {}", MsiDatabaseGenerateTransformW(other, one, transform.as_ptr(), 0, 0), MsiDatabaseGenerateTransformW(other, one, null(), 0, 0), MsiDatabaseGenerateTransformW(one, one, null(), 0, 0));
    let _ = writeln!(out, "Beschreiben ohne Property {}", MsiCreateTransformSummaryInfoW(other, one, transform.as_ptr(), 0, 0));
    let _ = writeln!(out, "Anwenden {} fehlt {}", MsiDatabaseApplyTransformW(one, transform.as_ptr(), 0), MsiDatabaseApplyTransformW(one, wide(&format!("{folder}\\fehlt")).as_ptr(), 0));
    query(out, folder, one, "SELECT `Datei`, `Zahl` FROM `Datei`");
    query(out, folder, one, "SELECT `K` FROM `Mehr`");
    MsiCloseHandle(one);
    MsiOpenDatabaseW(wide(&format!("{folder}\\c.msi")).as_ptr(), 3, &mut one);
    let _ = writeln!(out, "Einlesen fehlt {} {}", MsiDatabaseImportW(one, wide(folder).as_ptr(), wide("fehlt.idt").as_ptr()), last(folder));
    MsiDatabaseExportW(other, wide("Mehr").as_ptr(), wide(folder).as_ptr(), wide("mehr.idt").as_ptr());
    let _ = writeln!(out, "Einlesen {} {}", MsiDatabaseImportW(one, wide(folder).as_ptr(), wide("mehr.idt").as_ptr()), last(folder));
    query(out, folder, one, "SELECT * FROM `Mehr`");
    write(&format!("{folder}\\datei.idt"), b"A\tB\tC\r\ns20\tI2\tL0\r\nEin\tA\r\nx\t5\tlang\x19er\r\ny\t\tT\xe4st\r\n");
    let _ = writeln!(out, "Einlesen {} {}", MsiDatabaseImportW(one, wide(folder).as_ptr(), wide("datei.idt").as_ptr()), last(folder));
    query(out, folder, one, "SELECT * FROM `Ein`");
    write(&format!("{folder}\\datei.idt"), b"A\tB\r\ns20\tI2\r\n1252\tZwei\tA\r\nx\t5\r\nx\t6\r\n");
    let _ = writeln!(out, "Einlesen doppelt {} {}", MsiDatabaseImportW(one, wide(folder).as_ptr(), wide("datei.idt").as_ptr()), last(folder));
    query(out, folder, one, "SELECT * FROM `Zwei`");
    query(out, folder, one, "SELECT * FROM `Datei`");
    query(out, folder, one, "UPDATE `Ein` SET `B` = 6 WHERE `A` = 'x'");
    query(out, folder, other, "CREATE TABLE `Ein` (`A` CHAR(20) NOT NULL, `B` SHORT, `C` LONGCHAR LOCALIZABLE PRIMARY KEY `A`)");
    query(out, folder, other, "INSERT INTO `Ein` (`A`, `B`) VALUES ('x', 1)");
    query(out, folder, other, "INSERT INTO `Ein` (`A`, `B`) VALUES ('z', 1)");
    let _ = writeln!(out, "Vereinen {}", MsiDatabaseMergeW(one, other, wide("Streit").as_ptr()));
    query(out, folder, one, "SELECT * FROM `Streit`");
    query(out, folder, one, "SELECT `A`, `B` FROM `Ein`");
    query(out, folder, one, "SELECT * FROM `_Columns` WHERE `Table` = 'Streit'");
    MsiCloseHandle(one);
    MsiCloseHandle(other);
    let mut view = 5;
    let _ = writeln!(out, "Falsches Handle {} {view} {} {} {}", MsiDatabaseOpenViewA(one, c"SELECT * FROM `Datei`".as_ptr().cast(), &mut view), MsiViewExecute(one, 0), MsiViewFetch(one, &mut view), MsiDatabaseCommit(one));
    let mut hash = [20, 0, 0, 0, 0];
    let _ = writeln!(out, "Prüfsumme {} {hash:x?}", MsiGetFileHashW(wide(&format!("{folder}\\strom")).as_ptr(), 0, &mut hash));
    write(&format!("{folder}\\leer"), b"");
    hash = [20, 1, 2, 3, 4];
    let _ = writeln!(out, "Prüfsumme {} {hash:x?}", MsiGetFileHashW(wide(&format!("{folder}\\leer")).as_ptr(), 0, &mut hash));
}
pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        let mut buffer = [0u16; 300];
        let length = GetTempPathW(300, buffer.as_mut_ptr()) as usize;
        let folder = format!("{}nyu-{}", String::from_utf16_lossy(&buffer[..length]), GetTickCount64());
        CreateDirectoryW(wide(&folder).as_ptr(), 0);
        records(&mut out, &folder);
        databases(&mut out, &folder);
        for name in ["leer", "a.msi", "b.msi", "c.msi", "t.mst", "datei.idt", "mehr.idt", "n.idt", "Datei\\neu.ibd", "Datei\\eins.ibd"] {
            DeleteFileW(wide(&format!("{folder}\\{name}")).as_ptr());
        }
        RemoveDirectoryW(wide(&format!("{folder}\\Datei")).as_ptr());
        RemoveDirectoryW(wide(&folder).as_ptr());
    }
    out
}
