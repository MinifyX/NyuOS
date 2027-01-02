// SPDX-License-Identifier: GPL-2.0-or-later
//! „Dateien“ von außen: Fenster, Aufträge über die Befehlszeile und die Vorschau in ihrem eigenen Prozess. Nur in NyuOS.
use crate::api::CreateProcessW;
use crate::{assoc::Order, copying::{exists, load, store}, say, wide, Random};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetTickCount64() -> nt::Full;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(order: *mut Order) -> i32;
    fn SHObjectProperties(owner: u64, kind: u32, name: *const u16, page: *const u16) -> i32;
    fn NyuChangeProperties(line: *const u16) -> u32;
    fn SHAddToRecentDocs(kind: u32, what: *const u16);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn GetDlgItem(window: u64, number: i32) -> u64;
    fn SendMessageW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn Sleep(time: u32);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn InitializeSecurityDescriptor(descriptor: *mut u8, revision: u32) -> i32;
    fn SetSecurityDescriptorDacl(descriptor: *mut u8, present: i32, list: *const u8, default: i32) -> i32;
    fn RegGetValueW(root: u64, path: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegSetKeyValueW(root: u64, path: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteKeyValueW(root: u64, path: *const u16, name: *const u16) -> u32;
}
const PROGRAM: &str = r"C:\Programme\Dateien.exe";

pub unsafe fn launch(line: &str, input: u64, output: u64) -> u64 {
    // STARTUPINFOW mit STARTF_USESTDHANDLES
    let (mut startup, mut result) = ([0u64; 13], [0u64; 3]);
    (startup[0], startup[7], startup[10], startup[11]) = (104, if output != 0 { 0x100 << 32 } else { 0 }, input, output);
    let done = CreateProcessW(wide(PROGRAM).as_ptr(), wide(&format!("Dateien {line}")).as_mut_ptr(), 0, 0, (output != 0).into(), 0, 0, null(), &startup, &mut result);
    assert!(done != 0, "{line}");
    CloseHandle(result[1]);
    result[0]
}
unsafe fn ended(process: u64, line: &str) -> u32 {
    let mut code = 0;
    assert!(WaitForSingleObject(process, 20_000) == 0 && GetExitCodeProcess(process, &mut code) != 0, "{line} hängt");
    CloseHandle(process);
    code
}
unsafe fn order(line: &str) -> u32 {
    ended(launch(&format!("/auftrag {line}"), 0, 0), line)
}
/// Was der Prozess für die Vorschau zu diesem Inhalt sagt
unsafe fn preview(file: &str, data: &[u8]) -> (u32, Vec<u8>) {
    preview_in("64", file, data)
}
unsafe fn preview_in(room: &str, file: &str, data: &[u8]) -> (u32, Vec<u8>) {
    let answer = format!("{file}.antwort");
    store(file, data);
    let inherit = [3 * size_of::<nt::Word>() as nt::Word, 0, 1];
    let input = CreateFileW(wide(file).as_ptr(), 0x8000_0000, 7, inherit.as_ptr() as u64, 3, 0, 0);
    let output = CreateFileW(wide(&answer).as_ptr(), 0x4000_0000, 7, inherit.as_ptr() as u64, 2, 0, 0);
    let code = ended(launch(&format!("/vorschau {room}"), input, output), "/vorschau");
    CloseHandle(input);
    CloseHandle(output);
    (code, load(&answer).unwrap())
}
fn number(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[4 * at..4 * at + 4].try_into().unwrap())
}

/// Packen und Entpacken, dann Archive, die niemandem trauen darf
unsafe fn archives(path: &dyn Fn(&str) -> String) {
    let begun = GetTickCount64();
    for name in ["archiv", r"archiv\innen", r"archiv\leer"] {
        assert!(CreateDirectoryW(wide(&path(name)).as_ptr(), 0) != 0);
    }
    let long: Vec<u8> = (0..90_000u32).map(|i| (i.wrapping_mul(i) >> 7) as u8).collect();
    store(&path(r"archiv\innen\groß.bin"), &long);
    store(&path(r"archiv\nichts.txt"), b"");
    store(&path(r"archiv\drinnen.txt"), b"eins");
    let zip = path("archiv.zip");
    let unpack = |zip: &str| order(&format!("entpacken \"{zip}\""));
    assert_eq!(order(&format!("packen \"{zip}\" \"{}\" \"{}\"", path("archiv"), path("ziel"))), 0);
    // Den Ordner gibt es schon, also bekommt der neue eine Nummer.
    assert_eq!(unpack(&zip), 0);
    let new = path(r"archiv (2)\archiv");
    assert!(load(&format!(r"{new}\innen\groß.bin")).unwrap() == long && load(&format!(r"{new}\drinnen.txt")).unwrap() == b"eins");
    assert!(load(&format!(r"{new}\nichts.txt")).unwrap().is_empty() && exists(&format!(r"{new}\leer")) && exists(&path(r"archiv (2)\ziel")));
    // Ein Name, der aus dem Ordner hinausführt, kommt nirgends an, der Rest schon.
    let good = load(&zip).unwrap();
    let swap = |from: &[u8], to: &[u8]| {
        let mut data = good.clone();
        while let Some(at) = data.windows(from.len()).position(|part| part == from) {
            data[at..at + to.len()].copy_from_slice(to);
        }
        data
    };
    let bad = path("boese.zip");
    for name in [b"../archiv/drin.txt", br"..\..\drinnen1.txt", b"C:/x/../innen1.txt", b"archiv/innen/nul.c"] {
        store(&bad, &swap(b"archiv/drinnen.txt", name));
        assert_eq!(unpack(&bad), 123);
        for outside in [&path(r"archiv\drin.txt"), r"C:\Benutzer\Nutzer\Dokumente\drinnen1.txt", r"C:\innen1.txt", r"C:\x"] {
            assert!(!exists(outside), "{outside}");
        }
        assert!(load(&path(r"boese\archiv\innen\groß.bin")).unwrap() == long && !exists(&path(r"boese\archiv\drinnen.txt")));
        assert_eq!(order(&format!("loeschen \"{}\"", path("boese"))), 0);
    }
    // Kaputt oder gar kein Archiv: Es bleibt nichts Halbes liegen.
    for data in [&b""[..], b"PK", &good[..good.len() / 2], &long] {
        store(&bad, data);
        assert_eq!(unpack(&bad), 1392);
        assert!(!exists(&path("boese")));
    }
    let mut chance = Random(11);
    for _ in 0..10 {
        let mut broken = good.clone();
        for _ in 0..=chance.below(4) {
            // Am Ende liegt das Verzeichnis, dort trifft es öfter etwas Wichtiges.
            let span = if chance.below(2) == 0 { broken.len() } else { 600.min(broken.len()) } as u64;
            let at = broken.len() - 1 - chance.below(span) as usize;
            broken[at] = chance.below(256) as u8;
        }
        store(&bad, &broken);
        unpack(&bad);
        if exists(&path("boese")) {
            assert_eq!(order(&format!("loeschen \"{}\"", path("boese"))), 0);
        }
    }
    for name in ["archiv", "archiv (2)", "archiv.zip", "boese.zip"] {
        assert_eq!(order(&format!("loeschen \"{}\"", path(name))), 0);
    }
    say!("Archive: OK nach {} ms", GetTickCount64() - begun);
}
/// The same content, packed by other programs in several formats. A call of its own as well.
pub unsafe fn foreign_archives() {
    let folder = r"C:\Benutzer\Nutzer\Dokumente\fremdes";
    assert!(CreateDirectoryW(wide(folder).as_ptr(), 0) != 0);
    let path = &|name: &str| format!("{folder}\\{name}");
    macro_rules! packed {
        ($name:literal) => {
            include_bytes!(concat!("../../../ordner/test/", $name))
        };
    }
    /// Needs a password, needs one even for the names
    const LOCKED: [u32; 2] = [0x2000_0010, 0x2000_0011];
    let begun = GetTickCount64();
    let unpack = |name: &str| order(&format!("entpacken \"{}\"", path(name)));
    // The image is packed itself, so that comes out first.
    store(&path("bild.gz"), packed!("joliet.iso.gz"));
    assert_eq!(unpack("bild.gz"), 0);
    let image = load(&path(r"bild\bild")).unwrap();
    store(&path("disc.iso"), &image);
    store(&path("lines.tar.gz"), packed!("pax.tar.gz"));
    store(&path("sieben.7z"), packed!("bcj2.7z"));
    store(&path("neu.rar"), packed!("neu.rar"));
    let mut wanted = None;
    for (file, folder) in [("sieben.7z", "sieben"), ("lines.tar.gz", "lines"), ("disc.iso", "disc"), ("neu.rar", "neu")] {
        assert_eq!(unpack(file), 0, "{file}");
        let found = [r"text.txt", r"code.bin", r"leer.txt"].map(|name| load(&path(&format!(r"{folder}\{name}"))).unwrap());
        assert!(found[0].starts_with(b"Zeile 0: ") && found[2].is_empty() && exists(&path(&format!(r"{folder}\leerer Ordner"))) && wanted.get_or_insert(found.clone()) == &found, "{file}");
        assert_eq!(order(&format!("loeschen \"{}\" \"{}\"", path(file), path(folder))), 0);
    }
    // Nobody is there to ask for the password. It says so, and nothing half stays behind.
    for (data, answer) in [(&packed!("kennwort.7z")[..], LOCKED[0]), (packed!("namen.7z"), LOCKED[1]), (packed!("aes.zip"), LOCKED[0]), (packed!("alt.zip"), LOCKED[0])] {
        store(&path("zu.zip"), data);
        assert!(unpack("zu.zip") == answer && !exists(&path("zu")));
        // The process that reads gets it through a pipe, never through its command line.
        for (password, wanted) in [(&b"Seestern7"[..], 0), (b"seestern7", 86)] {
            let code = told(path, password);
            assert!(code.0 == wanted && (wanted != 0 || code.1.windows(9).any(|part| part == b"Zeile 0: ")), "{}", code.0);
        }
    }
    assert_eq!(order(&format!("loeschen \"{folder}\"")), 0);
    say!("Fremde Archive: OK nach {} ms", GetTickCount64() - begun);
}
/// What the process says that reads `zu.zip` with this password: the last number, and everything
unsafe fn told(path: &dyn Fn(&str) -> String, password: &[u8]) -> (u32, Vec<u8>) {
    let inherit = [3 * size_of::<nt::Word>() as nt::Word, 0, 1];
    let open = |name: &str, access: u32, how: u32| CreateFileW(wide(&path(name)).as_ptr(), access, 7, inherit.as_ptr() as u64, how, 0, 0);
    let archive = open("zu.zip", 0x8000_0000, 3);
    store(&path("auftrag.bin"), &[&1u32.to_le_bytes(), &(archive as u32).to_le_bytes(), &(password.len() as u32).to_le_bytes(), password].concat());
    let (input, output) = (open("auftrag.bin", 0x8000_0000, 3), open("antwort.bin", 0x4000_0000, 2));
    let code = ended(launch("/entpacken", input, output), "/entpacken");
    [archive, input, output].iter().for_each(|&handle| _ = CloseHandle(handle));
    let answer = load(&path("antwort.bin")).unwrap();
    assert!(code == 0 && answer.len() >= 8);
    (u32::from_le_bytes(answer[answer.len() - 4..].try_into().unwrap()), answer)
}

/// Das Fenster dazu, sobald es da ist, oder `None`, sobald es weg ist
unsafe fn window(name: &str, there: bool) -> u64 {
    let end = GetTickCount64() + 10_000;
    loop {
        let found = FindWindowW(wide("NyuOS.Eigenschaften").as_ptr(), wide(&format!("Eigenschaften von {name}")).as_ptr());
        // Das Feld kommt nach dem Fenster.
        if (found != 0 && GetDlgItem(found, 10) != 0) == there {
            return found;
        }
        assert!(GetTickCount64() < end, "Eigenschaften von {name}: {there}");
        Sleep(20);
    }
}
/// Das Fenster „Eigenschaften“, wie andere Programme es öffnen, und was es ändert
unsafe fn properties(path: &dyn Fn(&str) -> String) {
    let begun = GetTickCount64();
    let file = path("eigen.txt");
    store(&file, b"eigen");
    let execute = |mask: u32, file: &str| {
        let (verb, file) = (wide("properties"), wide(file));
        let mut order = Order { size: size_of::<Order>() as u32, mask: mask | 0x400, owner: 0, verb: verb.as_ptr(), file: file.as_ptr(), parameters: null(), folder: null(), show: 1, result: 0,
            more: [0; 5], process: 0 };
        ShellExecuteExW(&mut order) != 0
    };
    // SEE_MASK_INVOKEIDLIST gehört dazu.
    assert!(!execute(0, &file) && !execute(0xc, &path("gibt es nicht")) && execute(0xc, &file));
    let shown = window("eigen.txt", true);
    SendMessageW(GetDlgItem(shown, 10), 0xc, 0, wide("neu.txt").as_ptr() as i64);
    PostMessageW(shown, 0x100, 0xd, 0);
    window("eigen.txt", false);
    assert!(!exists(&file) && load(&path("neu.txt")).unwrap() == b"eigen");
    let file = path("neu.txt");
    assert!(SHObjectProperties(0, 2, wide(&file).as_ptr(), wide("Rechte").as_ptr()) != 0 && SHObjectProperties(0, 1, wide(&file).as_ptr(), null()) == 0);
    PostMessageW(window("neu.txt", true), 0x100, 0x1b, 0);
    window("neu.txt", false);
    let change = |line: &str| NyuChangeProperties(wide(line).as_ptr());
    let attributes = || GetFileAttributesW(wide(&file).as_ptr()) & 7;
    assert!(change(&format!("merkmale \"{file}\" \"+schreibgeschützt +versteckt\"")) == 0 && attributes() == 3);
    assert!(change(&format!("merkmale \"{file}\" \"-schreibgeschützt -versteckt\"")) == 0 && attributes() == 0);
    let bad = ["", "merkmale", "unsinn \"x\" \"y\"", "merkmale \"x\" \"\"", "merkmale \"x\" \"+system\"", "merkmale \"x\" \"ü\"", "rechte \"x\" \"\"",
        "rechte \"x\" \"Nutzer\"", "rechte \"x\" \"Nutzer: viel\"", "rechte \"x\" \"gibt es nicht: lesen\"", "rechte \"x\" \"Nutzer: lesen, \"", "besitzer \"x\" \"S-1-\""];
    for line in bad {
        assert_eq!(change(line), 87, "{line}");
    }
    // Der Besitzer darf nur noch lesen. Schreiben geht danach nicht mehr, seine Rechte bekommt er aber zurück.
    let writes = || {
        let handle = CreateFileW(wide(&file).as_ptr(), 0x4000_0000, 7, 0, 3, 0, 0);
        handle != u64::MAX && CloseHandle(handle) != 0
    };
    assert!(writes(), "Schreiben geht schon vorher nicht: {}", crate::api::GetLastError());
    assert_eq!(change(&format!("rechte \"{file}\" \"Nutzer: lesen, S-1-5-32-545: ändern, Alle anderen: 0x120089\"")), 0);
    assert!(load(&file).unwrap() == b"eigen" && writes());
    assert_eq!(change(&format!("rechte \"{file}\" \"Benutzer: nichts, Alle anderen: nichts\"")), 0);
    assert!(load(&file).unwrap() == b"eigen" && !writes());
    assert_eq!(change(&format!("rechte \"{file}\" \"Nutzer: alles\"")), 0);
    assert!(writes());
    // Rechte schon beim Anlegen, mit Zeigern: Eine leere Liste verbietet alles.
    let (list, mut rights) = (0x8_0002u64, [0u64; 5]);
    assert!(InitializeSecurityDescriptor(rights.as_mut_ptr().cast(), 1) != 0 && SetSecurityDescriptorDacl(rights.as_mut_ptr().cast(), 1, (&raw const list).cast(), 0) != 0);
    let (closed, attributes) = (path("zu.txt"), [if size_of::<usize>() == 8 { 24 } else { 12 }, rights.as_ptr() as usize, 0]);
    let handle = CreateFileW(wide(&closed).as_ptr(), 0x4000_0000, 7, attributes.as_ptr() as u64, 1, 0, 0);
    assert!(handle != u64::MAX && CloseHandle(handle) != 0 && load(&closed).is_none(), "Eine leere Liste schützt nicht");
    assert_eq!(change(&format!("rechte \"{closed}\" \"Nutzer: alles\"")), 0);
    assert_eq!(order(&format!("loeschen \"{closed}\"")), 0);
    // Den Namen des Laufwerks ändert nur ein Administrator.
    assert_eq!(change("laufwerk \"C:\\\" \"DATEN\""), 5);
    assert_eq!(order(&format!("loeschen \"{file}\"")), 0);
    say!("Eigenschaften: OK nach {} ms", GetTickCount64() - begun);
}
/// „Zuletzt benutzt“ ist ab Werk an. Ausgeschaltet kommt nichts mehr dazu, und was da stand, ist weg.
unsafe fn recent(path: &dyn Fn(&str) -> String) {
    const USER: u64 = 0x8000_0001;
    let [key, list, shown] = [r"Software\NyuOS\Startmenü", "Dateien", "Zuletzt benutzt"].map(wide);
    let (key, list, shown) = (key.as_ptr(), list.as_ptr(), shown.as_ptr());
    let read = || {
        let (mut text, mut size) = (vec![0u16; 8000], 16_000);
        let code = RegGetValueW(USER, key, list, 0x20, core::ptr::null_mut(), text.as_mut_ptr().cast(), &mut size);
        (code == 0).then(|| String::from_utf16_lossy(&text[..size as usize / 2]))
    };
    let file = path("benutzt.txt");
    store(&file, b"");
    let open = || SHAddToRecentDocs(3, wide(&file).as_ptr());
    open();
    assert!(read().is_some_and(|all| all.contains(&file)), "Ab Werk merkt sich NyuOS die Datei");
    assert_eq!(RegSetKeyValueW(USER, key, shown, 4, [0u8; 4].as_ptr(), 4), 0);
    for _ in 0..2 {
        open();
        assert!(read().is_none_or(|all| !all.contains('|')), "Ausgeschaltet steht noch etwas in der Liste");
    }
    assert_eq!(RegSetKeyValueW(USER, key, shown, 4, [1u8, 0, 0, 0].as_ptr(), 4), 0);
    open();
    assert!(read().is_some_and(|all| all.contains(&file) && all.matches('|').count() == 1), "Wieder an fängt die Liste neu an");
    assert!(RegDeleteKeyValueW(USER, key, shown) == 0 && RegDeleteKeyValueW(USER, key, list) == 0);
    assert_eq!(order(&format!("loeschen \"{file}\"")), 0);
    say!("Zuletzt benutzt: OK");
}
pub unsafe fn run() {
    let folder = r"C:\Benutzer\Nutzer\Dokumente\manager";
    let path = |name: &str| format!("{folder}\\{name}");
    for name in ["", "quelle", r"quelle\innen", "ziel"] {
        assert!(CreateDirectoryW(wide(&path(name)).as_ptr(), 0) != 0);
    }
    store(&path(r"quelle\eins.txt"), b"eins");
    store(&path(r"quelle\innen\mit leer.txt"), b"zwei");
    // Kopieren, noch einmal ohne etwas zu ersetzen, verschieben, löschen, und was es nicht gibt
    let (from, to) = (path("quelle"), path("ziel"));
    assert_eq!(order(&format!("kopieren \"{to}\" \"{from}\"")), 0);
    assert!(load(&path(r"ziel\quelle\innen\mit leer.txt")).unwrap() == b"zwei" && exists(&path(r"quelle\eins.txt")));
    store(&path(r"ziel\quelle\eins.txt"), b"anders");
    order(&format!("kopieren \"{to}\" \"{from}\""));
    assert_eq!(load(&path(r"ziel\quelle\eins.txt")).unwrap(), b"anders");
    assert_eq!(order(&format!("loeschen \"{to}\\quelle\"")), 0);
    assert_eq!(order(&format!("verschieben \"{to}\" \"{from}\"")), 0);
    assert!(!exists(&from) && load(&path(r"ziel\quelle\eins.txt")).unwrap() == b"eins");
    assert_eq!(order(&format!("loeschen \"{folder}\\gibtesnicht\" \"{to}\\quelle\"")), 2);
    assert!(!exists(&path(r"ziel\quelle")));
    for broken in ["", "kopieren", "unsinn \"C:\\\"", "kopieren \"C:\\\""] {
        assert_eq!(order(broken), 87);
    }
    archives(&path);
    properties(&path);
    recent(&path);
    assert_eq!(order(&format!("loeschen \"{folder}\"")), 0);
    assert!(!exists(folder));
    say!("Dateimanager: OK");
}
/// Previews, and a folder with many files for the kernel's test. A call of its own, because each has to be done in 20 seconds.
pub unsafe fn previews() {
    let folder = r"C:\Benutzer\Nutzer\Dokumente\manager";
    let path = |name: &str| format!("{folder}\\{name}");
    assert!(CreateDirectoryW(wide(folder).as_ptr(), 0) != 0);
    // Vorschau: Text in drei Schreibweisen, ein Bild, dann Kaputtes. Abstürzen darf der Prozess, antworten nur mit etwas Passendem.
    let (file, begun) = (path("probe"), GetTickCount64());
    for (data, wanted) in [(&b"Gr\xc3\xbc\xc3\x9fe\r\n"[..], "Grüße\n"), (b"\xff\xfeA\0\xfc\0", "Aü"), (b"Gr\xfc\xdfe \x80", "Grüße €")] {
        let (code, answer) = preview(&file, data);
        assert!(code == 0 && number(&answer, 0) == 2 && answer[20..] == *wanted.as_bytes(), "{wanted}");
    }
    assert!(preview(&file, b"a\0b").0 == 1);
    let photo = load(r"C:\Test\foto.jpg").unwrap();
    let (code, answer) = preview(&file, &photo);
    let (width, height) = (number(&answer, 1), number(&answer, 2));
    assert!(code == 0 && number(&answer, 0) == 1 && width.max(height) <= 64 && answer.len() as u32 == 20 + 4 * width * height);
    let mut chance = Random(7);
    for _ in 0..12 {
        let mut broken = photo.clone();
        for _ in 0..=chance.below(6) {
            let at = chance.below(broken.len() as u64) as usize;
            broken[at] = chance.below(256) as u8;
        }
        broken.truncate(1 + chance.below(photo.len() as u64) as usize);
        let (code, answer) = preview(&file, &broken);
        assert!(code != 0 || answer.len() >= 20);
    }
    // „Dateien“ selbst fragt mit einem `+` und bekommt auch Dokumente, viel Text und Gründe.
    let rich = |data: &[u8]| preview_in("300x200+", &file, data);
    assert!(CreateDirectoryW(wide(&path("word")).as_ptr(), 0) != 0);
    store(&path(r"word\document.xml"), br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hallo Vorschau</w:t></w:r></w:p></w:body></w:document>"#);
    assert_eq!(order(&format!("packen \"{}\" \"{}\"", path("brief.docx"), path("word"))), 0);
    let paper = load(&path("brief.docx")).unwrap();
    let (code, answer) = rich(&paper);
    assert!(code == 0 && number(&answer, 0) == 3 && number(&answer, 1) as usize == answer.len() - 20, "Dokument: {code}");
    assert!(answer.windows(5).any(|part| part == b"Hallo"), "Dokument ohne Text");
    assert!(preview(&file, &paper).0 == 1);
    // Eine PDF-Datei ohne Verzeichnis: zwei Seiten, 100 mal 150 Punkte, auf der ersten ein rotes Feld
    let print = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]/MediaBox[0 0 100 150]>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/Contents 5 0 R>>endobj 4 0 obj<</Type/Page/Parent 2 0 R>>endobj 5 0 obj<</Length 24>>stream\n1 0 0 rg 0 0 100 75 re f \nendstream endobj trailer<</Root 1 0 R>>";
    let (code, answer) = rich(print);
    assert!(code == 0 && number(&answer, 0) == 3 && number(&answer, 1) as usize == answer.len() - 20 && answer[20..29] == [2, 2, 0, 0, 0, 2, 0, 0, 0], "PDF: {code}");
    assert!(answer.windows(4).any(|part| part == [255, 0, 0, 255]), "PDF ohne Rot");
    assert!(preview(&file, print).0 == 1);
    let (code, answer) = rich(b"%PDF-1.4 kaputt");
    assert!(code == 0 && number(&answer, 0) == 4 && number(&answer, 1) == 3, "PDF kaputt: {code}");
    for (data, why) in [(&b"PK\x03\x04kaputt"[..], 3), (b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", 2), (b"a\0b", 0)] {
        let (code, answer) = rich(data);
        assert!(code == 0 && number(&answer, 0) == 4 && number(&answer, 1) == why, "Grund {why}: {code}");
    }
    let (_, answer) = rich(&b"Zeile\n".repeat(20_000));
    assert!(number(&answer, 0) == 2 && number(&answer, 1) == 120_000);
    let (_, answer) = rich(&photo);
    assert!(number(&answer, 0) == 1 && number(&answer, 1) <= 300 && number(&answer, 2) <= 200);
    for cut in (4..paper.len()).step_by((paper.len() / 6).max(1)) {
        let (code, answer) = rich(&paper[..cut]);
        assert!(code != 0 || answer.len() >= 20);
    }
    say!("Vorschau: OK nach {} ms", GetTickCount64() - begun);
    assert_eq!(order(&format!("loeschen \"{folder}\"")), 0);
    assert!(!exists(folder));
    // Ein Ordner mit vielen Dateien, den öffnet danach der Selbsttest. Fremde Fenster sieht dieses Programm nicht.
    let many = r"C:\Benutzer\Nutzer\Dokumente\viele";
    assert!(CreateDirectoryW(wide(many).as_ptr(), 0) != 0);
    let begun = GetTickCount64();
    for i in 0..1500 {
        store(&format!("{many}\\Datei {i}.txt"), &vec![b'x'; i % 7]);
    }
    say!("1500 Dateien angelegt in {} ms", GetTickCount64() - begun);
}
