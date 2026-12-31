// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien und Adressen mit dem passenden Programm öffnen
use crate::{api::*, wide};
use alloc::{string::String, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegCreateKeyW(parent: u64, name: *const u16, result: *mut u64) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegDeleteKeyValueW(key: u64, below: *const u16, name: *const u16) -> u32;
    fn RegDeleteTreeW(parent: u64, name: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(order: *mut Order) -> i32;
    fn SHOpenWithDialog(owner: u64, given: *const OpenAs) -> i32;
    fn FindExecutableW(file: *const u16, folder: *const u16, path: *mut u16) -> u64;
}
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn AssocQueryStringW(flags: u32, kind: u32, name: *const u16, verb: *const u16, target: *mut u16, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32,
        parent: u64, menu: u64, module: u64, value: u64) -> u64;
    fn DestroyWindow(window: u64) -> i32;
    fn IsWindowEnabled(window: u64) -> i32;
    fn EnableWindow(window: u64, on: i32) -> i32;
}
/// OPENASINFO
#[repr(C)]
struct OpenAs {
    file: *const u16,
    class: *const u16,
    flags: u32,
}
/// SHELLEXECUTEINFOW
#[repr(C)]
pub struct Order {
    pub size: u32,
    pub mask: u32,
    pub owner: nt::Word,
    pub verb: *const u16,
    pub file: *const u16,
    pub parameters: *const u16,
    pub folder: *const u16,
    pub show: i32,
    pub result: nt::Word,
    pub more: [nt::Word; 5],
    pub process: nt::Word,
}
const USER: u64 = 0x8000_0001;
const PROGRAM: &str = r"C:\Programme\pruefung.exe";
const FOLDER: &str = r"C:\Benutzer\Nutzer";

/// So startet das geöffnete Programm. Am Ergebnis sieht `run`, was angekommen ist.
pub fn opened(rest: &str) -> u32 {
    match rest {
        // Aus der Konsole über `oeffnen.exe`
        r#"konsole "C:\Benutzer\Nutzer\ein name.nyuauf""# | r#"konsole "C:\Benutzer\Nutzer\Ein Name.nyuauf""# => unsafe {
            create(r"C:\Benutzer\Nutzer\geöffnet.txt");
            0
        },
        r#""C:\Benutzer\Nutzer\Ein Name.nyutest" mehr % ende"# => 41,
        r#"drucken "C:\Benutzer\Nutzer\Ein Name.nyutest""# => 42,
        r#""nyutest:a%22%20-b""# => 43,
        r#"ordner "C:\Benutzer\Nutzer""# => 44,
        r#"mit "C:\Benutzer\Nutzer\Ein Name.nyumit""# => 45,
        r#"wahl "nyuwahl:a""# => 46,
        r#""nyuweg:a""# => 47,
        r#"seite "https://nyuos.test/a?b=1%22&c=%C3%A4""# => 48,
        r#"seite "http://nyuos.test/ä%20b%22?x=1&y=2""# => 49,
        r#"edge "microsoft-edge:""# | r#"edge "microsoft-edge:file:///C:/a""# | r#"edge "microsoft-edge:?url=file%3A%2F%2F%2FC%3A%2Fa""# => 50,
        _ => {
            crate::say!("Unerwartet: {rest}");
            1
        }
    }
}
unsafe fn create(path: &str) {
    let file = CreateFileW(wide(path).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    assert!(file != u64::MAX);
    CloseHandle(file);
}
unsafe fn set(class: &str, name: &str, text: &str) {
    set_at(&alloc::format!(r"Software\Classes\{class}"), name, text);
}
unsafe fn set_at(path: &str, name: &str, text: &str) {
    let mut key = 0;
    assert!(RegCreateKeyW(USER, wide(path).as_ptr(), &mut key) == 0);
    let text = wide(text);
    assert!(RegSetValueExW(key, wide(name).as_ptr(), 0, 1, text.as_ptr().cast(), 2 * text.len() as u32) == 0);
    RegCloseKey(key);
}
/// Ergebnis des gestarteten Programms oder der Fehler
pub unsafe fn open(verb: &str, file: &str, parameters: &str, folder: &str) -> Result<u32, u32> {
    open_how(0x440, verb, file, parameters, folder)
}
unsafe fn open_how(mask: u32, verb: &str, file: &str, parameters: &str, folder: &str) -> Result<u32, u32> {
    open_over(0, mask, verb, file, parameters, folder)
}
unsafe fn open_over(owner: u64, mask: u32, verb: &str, file: &str, parameters: &str, folder: &str) -> Result<u32, u32> {
    let elevated = verb == "runas";
    let [verb, file, parameters, folder] = [verb, file, parameters, folder].map(wide);
    let mut order = Order { size: 112, mask, owner: owner as nt::Word, verb: verb.as_ptr(), file: file.as_ptr(), parameters: parameters.as_ptr(),
        folder: folder.as_ptr(), show: 1, result: 0, more: [0; 5], process: 0 };
    if ShellExecuteExW(&mut order) == 0 {
        return Err(GetLastError());
    }
    // Mit mehr Rechten, als dieses hier hat, lässt es sich von hier nicht anfassen.
    assert!(!elevated || TerminateProcess(client::sign(order.process), 1) == 0 && GetLastError() == 5);
    let mut code = 0;
    assert!(WaitForSingleObject(client::sign(order.process), 10_000) == 0 && GetExitCodeProcess(client::sign(order.process), &mut code) != 0);
    CloseHandle(client::sign(order.process));
    Ok(code)
}
unsafe fn query(kind: u32, name: &str) -> Result<String, u32> {
    let (mut buffer, mut size) = ([0u16; 300], 300);
    match AssocQueryStringW(0, kind, wide(name).as_ptr(), null(), buffer.as_mut_ptr(), &mut size) {
        0 => Ok(String::from_utf16_lossy(&buffer[..size as usize - 1])),
        error => Err(error),
    }
}

pub unsafe fn run() {
    let line = |rest: &str| alloc::format!("\"{PROGRAM}\" oeffnen {rest}");
    let path = alloc::format!(r"{FOLDER}\Ein Name.nyutest");
    create(&path);
    create(&alloc::format!(r"{FOLDER}\Ein Name.nyuauf"));
    set(r".nyuauf\shell\open\command", "", &line("konsole \"%1\""));
    assert!(open("", &path, "", "") == Err(1155) && query(1, ".nyutest") == Err(0x8007_0483));

    set(".nyutest", "", "Nyu.Test");
    assert!(open("", &path, "", "") == Err(1155), "Eine Klasse ohne Befehl öffnet nichts");
    set(r"Nyu.Test\shell\open\command", "", &line(r#""%1" %* %% ende%2"#));
    set(r"Nyu.Test\shell\print\command", "", &line("drucken"));
    // Aus dem angegebenen Ordner, mit Parametern
    assert!(open("open", "Ein Name.nyutest", "mehr", FOLDER) == Ok(41));
    assert!(open("", &path, "mehr", "") == Ok(41));
    // Ein Befehl ohne Platzhalter bekommt die Datei ans Ende.
    assert!(open("print", &path, "", "") == Ok(42));
    assert!(open("edit", &path, "", "") == Err(1155));
    handlers();
    assert!(open("", "fehlt.nyutest", "", FOLDER) == Err(2));
    assert!(query(2, ".nyutest").as_deref() == Ok(PROGRAM) && query(1, "Nyu.Test").unwrap() == line(r#""%1" %* %% ende%2"#));
    let mut size = 3;
    let mut small = [0u16; 3];
    let name = wide(".nyutest");
    assert!(AssocQueryStringW(0, 2, name.as_ptr(), null(), small.as_mut_ptr(), &mut size) == 0x8000_4003);
    assert!(size as usize == PROGRAM.len() + 1);
    let mut found = [0u16; 260];
    assert!(FindExecutableW(wide(&path).as_ptr(), null(), found.as_mut_ptr()) > 32);
    let found: Vec<u16> = found.into_iter().take_while(|&c| c != 0).collect();
    assert!(String::from_utf16_lossy(&found) == PROGRAM);

    // Eine Adresse öffnet nur, was sich ausdrücklich dafür meldet, und kann keine Schalter einschmuggeln.
    set(r"nyutest\shell\open\command", "", &line(r#""%1""#));
    assert!(open("", "nyutest:a\" -b", "", "") == Err(1155));
    set("nyutest", "URL Protocol", "");
    assert!(open("", "nyutest:a\" -b", "", "") == Ok(43));
    choice();

    assert!(open("", FOLDER, "", "") == Err(1155));
    set(r"Folder\shell\open\command", "", &line("ordner \"%1\""));
    assert!(open("explore", FOLDER, "", "") == Ok(44));
    with();
}
/// Ein angemeldetes Programm für Adressen wählen, wie bei den Standardprogrammen
unsafe fn choice() {
    use assoc::Target;
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let [scheme, class] = ["nyutest", "Nyu.Wahl"].map(units);
    let place = r"Software\NyuPruefung\Capabilities";
    set(r"Nyu.Wahl\shell\open\command", "", &alloc::format!("\"{PROGRAM}\" oeffnen wahl \"%1\""));
    set(r"Nyu.Weg\shell\open\command", "", "\"C:\\weg.exe\" \"%1\"");
    assert!(assoc::registered(Target::Scheme(&scheme)).is_empty());
    set_at(place, "ApplicationName", "Wahlprüfling");
    set_at(&alloc::format!(r"{place}\URLAssociations"), "nyutest", "Nyu.Wahl");
    set_at(&alloc::format!(r"{place}\FileAssociations"), ".nyuwahl", "Nyu.Weg");
    set_at(r"Software\RegisteredApplications", "NyuPruefung", place);
    let all = assoc::registered(Target::Scheme(&scheme));
    assert!(all.len() == 1 && all[0].class == class && all[0].name == units("Wahlprüfling") && all[0].program == units(PROGRAM));
    assert!(assoc::registered(Target::File(&units(".nyuwahl"))).is_empty(), "Ein gelöschtes Programm steht nicht zur Wahl");
    // Angemeldet heißt noch nicht gewählt. Browser fragen so, ob sie der Standard sind.
    asked("nyutest", "nyutest", 0);
    assert!(open("", "nyutest:a\" -b", "", "") == Ok(43));
    // Diese beiden hat der Test vorher gewählt. Ist das Programm weg, gilt wieder das übliche.
    set_at(&alloc::format!(r"{place}\URLAssociations"), "nyuwahl", "Nyu.Wahl");
    assert!(open("", "nyuwahl:a", "", "") == Ok(46));
    assert!(assoc::current(Target::Scheme(&units("nyuwahl"))).is_some_and(|one| one.class == class));
    asked("nyuwahl", "Nyu.Wahl", 1);
    assert!(open("", "nyuweg:a", "", "") == Err(1155));
    set("nyuweg", "URL Protocol", "");
    set(r"nyuweg\shell\open\command", "", &alloc::format!("\"{PROGRAM}\" oeffnen \"%1\""));
    assert!(open("", "nyuweg:a", "", "") == Ok(47));
    // Ein Programm, das nur unter `App Paths` steht
    set_at(r"Software\Microsoft\Windows\CurrentVersion\App Paths\nyupfad.exe", "", PROGRAM);
    for name in ["nyupfad", "nyupfad.exe", "NyuPfad"] {
        assert!(open("", name, "oeffnen \"nyuweg:a\"", "") == Ok(47), "{name}");
    }
    let console = |line: &str| open("", r"C:\Windows\System32\cmd.exe", line, "");
    assert!(console("/c start \"\" /wait nyupfad oeffnen \"nyuweg:a\"") == Ok(47) && console("/c start gibtesnicht") != Ok(0), "start in der Konsole");
    assert!(open("", "gibtesnicht", "", "") == Err(2) && open("", r"C:\nyupfad", "", "") == Err(2));
    kept();
    assert!(open("", "nyuwahl:a", "", "") == Ok(46) && open("", "nyutest:a\" -b", "", "") == Ok(43));
    forced();
    // Nennt ein Programm seine Dateien, gelten nur die.
    assert!(assoc::fits(&class, &units(".png")));
    set(r"Nyu.Wahl\SupportedTypes", ".txt", "");
    assert!(assoc::fits(&class, &units(".TXT")) && !assoc::fits(&class, &units(".png")));
}
/// Was für Links und Dateien gewählt ist, ändert kein Programm: nicht über die Registry, nicht an der Datei und nicht über die Ordner darüber.
unsafe fn kept() {
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    const DISK: &str = r"C:\Benutzer\Nutzer\Registry";
    for scheme in ["nyuwahl", "nyutest"] {
        assert!(!assoc::choose_scheme(&units(scheme), &units("Nyu.Test")), "{scheme} gewählt");
    }
    set(".nyufest", "", "Nyu.Test");
    for class in [Some(units("Nyu.Test")), None] {
        assert!(!assoc::choose(&units(".nyufest"), class.as_deref()) && (class.is_none() || !assoc::choose(&units(".nyuneu"), class.as_deref())));
    }
    let [chosen, wanted] = [::assoc::Target::File(&units(".nyufest")), ::assoc::Target::Class(&units("Nyu.Wahl"))].map(|target| assoc::command(target, &[]));
    assert!(chosen.is_some() && chosen == wanted);
    for (above, below, one) in [(r"Software\Microsoft\Windows\Shell", r"Associations\UrlAssociations", "nyuwahl"), (r"Software\Microsoft\Windows\CurrentVersion\Explorer", "FileExts", ".nyufest")] {
        let choices = alloc::format!(r"{above}\{below}");
        let mut key = 0;
        assert!(RegCreateKeyW(USER, wide(&alloc::format!(r"{choices}\nyuneu")).as_ptr(), &mut key) == 5);
        assert!(RegDeleteTreeW(USER, wide(&alloc::format!(r"{choices}\{one}")).as_ptr()) != 0);
        assert!(RegDeleteKeyValueW(USER, wide(&alloc::format!(r"{choices}\{one}\UserChoice")).as_ptr(), wide("ProgId").as_ptr()) == 5);
        let value = wide(&alloc::format!(r"{DISK}\{choices}\{one}\UserChoice\=ProgId"));
        assert!(CreateFileW(value.as_ptr(), 0x4000_0000, 7, 0, 3, 0, 0) == u64::MAX && GetLastError() == 5);
        assert!(DeleteFileW(value.as_ptr()) == 0 && MoveFileW(value.as_ptr(), wide(&alloc::format!(r"{FOLDER}\weg")).as_ptr()) == 0);
        // Wegschieben und einen eigenen an die Stelle setzen
        for part in [choices.as_str(), above, "Software"] {
            let [from, to] = [alloc::format!(r"{DISK}\{part}"), alloc::format!(r"{DISK}\Weg")].map(|path| wide(&path));
            assert!(MoveFileW(from.as_ptr(), to.as_ptr()) == 0 && GetLastError() == 5, "{part} verschoben");
        }
        // Andere Schlüssel daneben und darüber gehen wie immer, auch mit allen Rechten.
        set_at(&alloc::format!(r"{above}\NyuProbe"), "", "a");
        assert!(RegOpenKeyExW(USER, wide(above).as_ptr(), 0, 0xf_003f, &mut key) == 0 && RegCloseKey(key) == 0);
        assert!(RegDeleteTreeW(USER, wide(&alloc::format!(r"{above}\NyuProbe")).as_ptr()) == 0);
    }
}
/// Mit `microsoft-edge:` soll immer Edge aufgehen. Hier geht die Seite im gewählten Browser auf, alles andere bleibt bei Edge.
unsafe fn forced() {
    set("microsoft-edge", "URL Protocol", "");
    set(r"microsoft-edge\shell\open\command", "", &alloc::format!("\"{PROGRAM}\" oeffnen edge \"%1\""));
    for kind in ["http", "https"] {
        set(kind, "URL Protocol", "");
        set(&alloc::format!(r"{kind}\shell\open\command"), "", &alloc::format!("\"{PROGRAM}\" oeffnen seite \"%1\""));
    }
    assert!(open("", "microsoft-edge:https://nyuos.test/a?b=1\"&c=%C3%A4", "", "") == Ok(48));
    assert!(open("open", "Microsoft-Edge:?launch=1&url=http%3A%2F%2Fnyuos.test%2F%C3%A4%20b%22%3Fx%3D1%26y%3D2&time=3", "", "") == Ok(49));
    assert!(open("", "microsoft-edge://?URL=http%3a%2f%2fnyuos.test%2f%c3%a4%20b%22%3fx%3d1%26y%3d2", "", "") == Ok(49));
    for other in ["", "file:///C:/a", "?url=file%3A%2F%2F%2FC%3A%2Fa"] {
        assert!(open("", &alloc::format!("microsoft-edge:{other}"), "", "") == Ok(50), "{other}");
    }
}
/// Einträge, die eine Bibliothek ausrechnet. `probe.dll` nennt die Zahl der Dateien und legt beim Ausführen eine Spur an.
unsafe fn handlers() {
    use ::assoc::Target;
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    const CLASS: &str = "{6E79756F-7343-5002-9F4D-546573744E79}";
    set(&alloc::format!(r"CLSID\{CLASS}\InprocServer32"), "", r"C:\Test\probe.dll");
    set(&alloc::format!(r"CLSID\{CLASS}\InprocServer32"), "ThreadingModel", "Apartment");
    set(r".nyutest\shell\ANyu", "", "Name aus der Registry");
    set(r".nyutest\shell\ANyu", "ExplorerCommandHandler", CLASS);
    set(r".nyutest\shell\BNyu", "ExplorerCommandHandler", "{6E79756F-7343-5FFF-9F4D-546573744E79}");
    let asked = |names: &[&str]| {
        let paths: Vec<Vec<u16>> = names.iter().map(|name| units(&alloc::format!(r"{FOLDER}\{name}"))).collect();
        let mut all = assoc::verbs(Target::File(&units("Ein Name.nyutest")), false);
        let before = all.iter().filter(|verb| verb.together).count();
        assoc::handler::ask(&mut all, &paths);
        // `print` aus der Registry bleibt immer stehen.
        assert!(before == 2 && all.iter().any(|verb| !verb.together && verb.enabled));
        let found = all.into_iter().find(|verb| verb.together);
        (found, paths)
    };
    let (one, _) = asked(&["Ein Name.nyutest"]);
    assert!(one.is_some_and(|verb| verb.enabled && verb.title == units("&Prüfen: 1")), "Name aus der Bibliothek");
    for name in ["x.versteckt", "x.absturz", "x.haengt"] {
        assert!(asked(&[name]).0.is_none(), "{name}");
    }
    assert!(asked(&["x.grau"]).0.is_some_and(|verb| !verb.enabled), "grau");
    let (two, paths) = asked(&["Ein Name.nyutest", "Ein Name.nyuauf"]);
    let two = two.unwrap();
    assert!(two.title == units("&Prüfen: 2"));
    let all = assoc::handler::lines(&two.command, &paths);
    assert!(all.len() == 1);
    let line = String::from_utf16_lossy(&all[0]);
    let (program, rest) = line[1..].split_once('"').unwrap();
    assert!(open("", program, rest, "") == Ok(0), "Ausführen");
    assert!(DeleteFileW(wide(&alloc::format!(r"{FOLDER}\Ein Name.nyutest.2")).as_ptr()) != 0, "Beide Dateien kamen in einem Aufruf an");
    // Zu viel für eine Befehlszeile wird verteilt, und nichts fehlt.
    let many: Vec<Vec<u16>> = (0..900).map(|at| units(&alloc::format!(r"{FOLDER}\Ein ziemlich langer Name {at}.txt"))).collect();
    let parts = assoc::handler::lines(&two.command, &many);
    assert!(parts.len() > 1 && parts.iter().all(|line| line.len() < 32_500));
    assert!(parts.iter().map(|line| line.iter().filter(|&&c| c == 34).count() / 2 - 1).sum::<usize>() == 900);
}
/// „Öffnen mit“, einmal und für immer. Der Dialog gehört den Einstellungen, und dort drückt der Kernel der Reihe nach: Abbrechen, OK,
/// OK mit Häkchen, OK, Abbrechen.
unsafe fn with() {
    let path = alloc::format!(r"{FOLDER}\Ein Name.nyumit");
    create(&path);
    set(r"Applications\pruefung.exe\shell\open\command", "", &alloc::format!("\"{PROGRAM}\" oeffnen mit \"%1\""));
    set(r"Applications\pruefung.exe", "FriendlyAppName", "0 Prüfling"); // steht oben, also vorgewählt
    // Ein gelöschtes Programm steht nicht zur Wahl.
    set(r"Applications\weg.exe\shell\open\command", "", "\"C:\\weg.exe\" \"%1\"");
    // Wer fragt, hat das Fenster vorn. Danach nimmt es wieder etwas an.
    let window = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("Fragt").as_ptr(), 0x10cf_0000, 50, 50, 300, 200, 0, 0, 0, 0);
    assert!(open_over(window, 0x40, "", &path, "", "") == Err(1223) && IsWindowEnabled(window) == 1);
    assert!(open_over(window, 0x40, "", &path, "", "") == Ok(45) && IsWindowEnabled(window) == 1);
    assert!(open("", &path, "", "") == Err(1155), "Ohne Häkchen gemerkt");
    EnableWindow(window, 0);
    assert!(open_over(window, 0x40, "openas", &path, "", "") == Ok(45) && IsWindowEnabled(window) == 0, "War schon gesperrt");
    EnableWindow(window, 1);
    assert!(open("", &path, "", "") == Ok(45), "Mit Häkchen nicht gemerkt");
    // Was ein Programm für sich einträgt, ändert daran nichts mehr.
    set(".nyumit", "", "Nyu.Test");
    assert!(open("", &path, "", "") == Ok(45), "Übergangen");
    // Nur wählen, wie in den Eigenschaften einer Datei
    let ending = wide(".nyunur");
    assert!(SHOpenWithDialog(window, &OpenAs { file: ending.as_ptr(), class: null(), flags: 2 | 8 }) == 0);
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let [nur, own] = [::assoc::Target::File(&units(".nyunur")), ::assoc::Target::Class(&units(r"Applications\pruefung.exe"))].map(|target| assoc::command(target, &[]));
    assert!(nur.is_some() && nur == own);
    assert!(SHOpenWithDialog(window, &OpenAs { file: ending.as_ptr(), class: null(), flags: 2 | 8 }) as u32 == 0x8007_04c7);
    assert!(DestroyWindow(window) != 0);
}
pub unsafe fn admin() {
    assert!(open("", &alloc::format!(r"{FOLDER}\Ein Name.nyumit"), "", "") == Err(1155), "Gilt auch für Administratoren");
    let path = alloc::format!(r"{FOLDER}\Ein Name.nyutest");
    // Auch mit Administratorrechten lässt sich nicht ändern, womit sich beim Benutzer Links öffnen.
    let choice = r"C:\Benutzer\Nutzer\Registry\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\nyuwahl\UserChoice\=ProgId";
    assert!(CreateFileW(wide(choice).as_ptr(), 0x4000_0000, 7, 0, 3, 0, 0) == u64::MAX && GetLastError() == 5);
    assert!(DeleteFileW(wide(choice).as_ptr()) == 0 && GetLastError() == 5);
    let registry = wide(r"C:\Benutzer\Nutzer\Registry");
    assert!(MoveFileW(registry.as_ptr(), wide(r"C:\Benutzer\Nutzer\Weg").as_ptr()) == 0 && GetLastError() == 5, "Registry verschoben");
    assert!(MoveFileW(wide(FOLDER).as_ptr(), wide(r"C:\Benutzer\Weg").as_ptr()) == 0 && GetLastError() == 5, "Benutzerordner verschoben");
    assert!(open("", &path, "", "") == Err(1155) && open("", "nyutest:a", "", "") == Err(1155) && open("", FOLDER, "", "") == Err(1155));
}
pub unsafe fn remove() {
    for ending in ["nyutest", "nyuauf", "nyumit"] {
        assert!(DeleteFileW(wide(&alloc::format!(r"{FOLDER}\Ein Name.{ending}")).as_ptr()) != 0);
    }
    for class in ["Applications", ".nyumit", ".nyufest", ".nyuauf", ".nyutest", "Nyu.Test", "Nyu.Wahl", "Nyu.Weg", "nyutest", "nyuweg", "microsoft-edge", "http", "https", "Folder", r"CLSID\{6E79756F-7343-5002-9F4D-546573744E79}"] {
        assert!(RegDeleteTreeW(USER, wide(&alloc::format!(r"Software\Classes\{class}")).as_ptr()) == 0);
    }
    for path in [r"Software\NyuPruefung", r"Software\Microsoft\Windows\CurrentVersion\App Paths\nyupfad.exe"] {
        assert!(RegDeleteTreeW(USER, wide(path).as_ptr()) == 0);
    }
    assert!(RegDeleteKeyValueW(USER, wide(r"Software\RegisteredApplications").as_ptr(), wide("NyuPruefung").as_ptr()) == 0);
}
/// `IApplicationAssociationRegistration`: die gewählte Klasse, und ob es die des Programms ist
unsafe fn asked(scheme: &str, class: &str, is_own: i32) {
    #[bridge::import]
    #[link(name = "ole32", kind = "raw-dylib")]
    extern "system" {
        fn CoInitialize(reserved: u64) -> u32;
        fn CoUninitialize();
        fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
        fn CoTaskMemFree(block: *mut u16);
    }
    let kind = ::com::guid(0x4e53_0b0a, 0xe611, 0x4c77, [0xa3, 0xac, 0x90, 0x31, 0xd0, 0x22, 0x28, 0x1b]);
    let of = ::com::guid(0x5912_09c7, 0x767b, 0x42b2, [0x9f, 0xba, 0x44, 0xee, 0x46, 0x15, 0xf2, 0xc7]);
    CoInitialize(0);
    let mut object = 0u64;
    assert!(CoCreateInstance(of.as_ptr(), 0, 1, kind.as_ptr(), &mut object) == 0, "Standardprogramme abfragen");
    let (scheme, own) = (wide(scheme), wide("NyuPruefung"));
    let mut text: *mut u16 = core::ptr::null_mut();
    let current = ::com::address(object, 3);
    assert!(bridge::call!(current; unsafe extern "system" fn(u64, *const u16, u32, u32, *mut *mut u16) -> u32; object, scheme.as_ptr(), 1, 1, &mut text) == 0);
    assert_eq!(String::from_utf16_lossy(base::text::slice(text)), class);
    CoTaskMemFree(text);
    let ask = ::com::address(object, 4);
    for (name, answer, wanted) in [(&own, 0, is_own), (&wide("gibt es nicht"), 0x8007_0002, 0)] {
        let mut found = 7;
        assert!(bridge::call!(ask; unsafe extern "system" fn(u64, *const u16, u32, u32, *const u16, *mut i32) -> u32; object, scheme.as_ptr(), 1, 1, name.as_ptr(), &mut found) == answer);
        assert_eq!(found, wanted);
    }
    // Setzen darf es nur der Benutzer.
    let set = ::com::address(object, 7);
    assert!(bridge::call!(set; unsafe extern "system" fn(u64, *const u16) -> u32; object, own.as_ptr()) == 0x8007_0005);
    ::com::release(object);
    CoUninitialize();
}
