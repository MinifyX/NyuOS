// Legt einer Bibliothek ihre Fassung als Ressource bei. Setups und Browser lesen sie, um zu entscheiden, was es gibt.
// Eingebunden in `build.rs`, der Name des Pakets ist auch der der Datei.

/// Name, Beschreibung und, wo Programme darauf achten, die Fassung des Vorbilds. Sonst gilt die des Systems (`ntdll/src/version.rs`).
const FILES: [(&str, &str, [u16; 4]); 42] = [
    ("advapi32", "Rechte, Dienste und Registry", SYSTEM), ("comctl32", "Bedienelemente", [6, 10, 19045, 1]), ("comdlg32", "Dialoge", SYSTEM),
    ("gdi32", "Zeichnen", SYSTEM), ("imm32", "Eingabemethoden", SYSTEM), ("msctf", "Textdienste", SYSTEM), ("kernel32", "Grundfunktionen für Programme", SYSTEM), ("kernelbase", "Verweise auf die Grundfunktionen", SYSTEM),
    ("msvcp100", "Laufzeit für C++", [10, 0, 40219, 325]), ("msvcp120", "Laufzeit für C++", [12, 0, 40664, 0]), ("msvcp140", "Laufzeit für C++", [14, 44, 35211, 0]),
    ("msvcrt", "Laufzeit für C", [14, 44, 35211, 0]), ("ntdll", "Systemaufrufe und Lader", SYSTEM), ("ole32", "COM", SYSTEM), ("oleaut32", "COM für Skripte", SYSTEM),
    ("riched20", "Textfelder", [5, 31, 23, 1231]), ("shell32", "Dateien und Ordner", SYSTEM), ("shlwapi", "Pfade und Texte", SYSTEM), ("sysmisc", "Kleinere Bibliotheken", SYSTEM),
    ("user32", "Fenster", SYSTEM), ("winhttp", "Abrufen über HTTP", SYSTEM), ("ws2_32", "Netzwerk", SYSTEM), ("wsock32", "Netzwerk für ältere Programme", SYSTEM), ("crypt32", "Zertifikate und Unterschriften", SYSTEM),
    ("bcrypt", "Verschlüsselung", SYSTEM), ("ncrypt", "Aufbewahrte Schlüssel", SYSTEM), ("dwrite", "Schriften ausmessen und zeichnen", SYSTEM), ("d2d1", "Direct2D auf dem Prozessor", SYSTEM), ("gdiplus", "Formen und Bilder mit weichen Kanten", SYSTEM), ("usp10", "Text in alle Richtungen setzen", SYSTEM), ("cabinet", "Cabinet-Dateien entpacken", SYSTEM), ("msi", "Windows Installer", [5, 0, 19041, 1]), ("taskschd", "Geplante Aufgaben", SYSTEM), ("msxml3", "XML-Dokumente", SYSTEM), ("wininet", "Abrufen über HTTP für ältere Programme", SYSTEM),
    ("urlmon", "Adressen und Herunterladen", SYSTEM), ("secur32", "Verschlüsselte Verbindungen", SYSTEM), ("mpr", "Laufwerke im Netz", SYSTEM), ("mscoree", "Startet Programme für .NET", SYSTEM), ("d3dx9_43", "Rechnen für Direct3D 9", [9, 29, 952, 3111]), ("windowscodecs", "Bilder lesen und schreiben", SYSTEM), ("vulkan-1", "Reicht Vulkan an den Treiber weiter", [1, 4, 0, 0])];
const SYSTEM: [u16; 4] = [10, 0, 19045, 1];

include!("numbers.rs");

fn version() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../version.rs");
    println!("cargo:rerun-if-changed=../numbers.rs");
    let package = std::env::var("CARGO_PKG_NAME").unwrap();
    // Mit 32 Bit steht hinter dem Namen im Inneren noch, wie viele Bytes die Werte brauchen.
    let narrow = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "x86");
    for (name, number, bytes) in NUMBERS.iter().filter(|(library, _)| *library == package).flat_map(|(_, list)| *list) {
        if package == "wsock32" {
            // Hat selbst keine Funktionen. Der Lader folgt dem Verweis.
            println!("cargo:rustc-link-arg=/EXPORT:{name}=ws2_32.{name},@{number}");
        } else if narrow && *bytes != CDECL {
            println!("cargo:rustc-link-arg=/EXPORT:_{name}@{bytes},@{number},EXPORTAS,{name}");
        } else {
            println!("cargo:rustc-link-arg=/EXPORT:{name},@{number}");
        }
    }
    let (name, about, number) = FILES.into_iter().find(|file| file.0 == package).expect("steht nicht in version.rs");
    let text = number.map(|part| part.to_string()).join(".");
    // Ein Knoten: Länge, Länge des Werts, Art (1 = Text), Name, Wert, weitere Knoten. Alles liegt auf Vielfachen von vier.
    fn node(name: &str, kind: u16, count: usize, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0, 0];
        out.extend((count as u16).to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(units(name));
        for part in std::iter::once(value).chain(children.iter().map(Vec::as_slice)).filter(|part| !part.is_empty()) {
            out.resize(out.len().next_multiple_of(4), 0);
            out.extend(part);
        }
        let length = out.len() as u16;
        out[..2].copy_from_slice(&length.to_le_bytes());
        out
    }
    fn units(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }
    let line = |name: &str, text: &str| node(name, 1, text.encode_utf16().count() + 1, &units(text), &[]);
    let file = format!("{name}.dll");
    let lines = [line("CompanyName", "NyuOS"), line("FileDescription", about), line("FileVersion", &text), line("InternalName", name), line("OriginalFilename", &file),
        line("ProductName", "NyuOS"), line("ProductVersion", &text)];
    let [high, low] = [0, 2].map(|at| u32::from(number[at]) << 16 | u32::from(number[at + 1]));
    // VS_FIXEDFILEINFO: Kennung, Aufbau, zweimal die Fassung, Merkmale, NT, Bibliothek
    let fixed: Vec<u8> = [0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 0x4_0004, 2, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let texts = node("StringFileInfo", 1, 0, &[], &[node("040704b0", 1, 0, &[], &lines)]);
    let languages = node("VarFileInfo", 1, 0, &[], &[node("Translation", 0, 4, &[7, 4, 0xb0, 4], &[])]);
    let info = node("VS_VERSION_INFO", 0, fixed.len(), &fixed, &[texts, languages]);

    let mut out = Vec::new();
    for (kind, number, data) in [(0u16, 0u16, &[][..]), (16, 1, &info)] {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for word in [0xffff, kind, 0xffff, number, 0, 0, 0x30, if kind == 0 { 0 } else { 0x407 }, 0, 0, 0, 0] {
            out.extend(word.to_le_bytes());
        }
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("fassung.res");
    std::fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
}
