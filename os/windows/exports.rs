// SPDX-License-Identifier: GPL-2.0-or-later
//! C++ benennt jede Funktion nach Klasse, Zeichentyp und Parametern. Diese Namen stehen in den Quellen direkt über
//! der Rust-Funktion, die dahintersteckt:
//!
//! `//= NAME` für die Funktion darunter, `//= NAME => pfad` für eine beliebige. `~` steht für den Zeichentyp (`D`
//! char, `_W` wchar_t, `G` unsigned short), `^` für den Typ, der auch das Dateiende fasst, `{os}` und so weiter für
//! lange Klassennamen. Davor schränkt `[D]` oder `[WG]` die Zeichentypen ein. Noch weiter vorn stehen Jahrgänge von
//! Visual C++: `2010:` nur dieser, `2012:` ab da, `2013:` bis dahin, `2015:` ab da.
//!
//! Klassen mit ihren Tabellen, Variablen und Ausnahmen stehen in `classes.txt`. Gemeinsam für die Bauskripte von
//! `msvcrt` und der C++-Bibliotheken `msvcp140`, `msvcp120` und `msvcp100`.
//!
//! Die Namen stehen dort wie mit 64 Bit. Mit 32 Bit heißen dieselben Funktionen etwas anders, das rechnet [`narrow_name`] um.
use std::{collections::{BTreeMap, BTreeSet}, fmt::Write, fs, path::Path};

const SHORT: [(&str, &str); 16] = [
    ("{ios}", "?$basic_ios@~U?$char_traits@~@std@@@std@@"),
    ("{io}", "?$basic_iostream@~U?$char_traits@~@std@@@std@@"),
    ("{is}", "?$basic_istream@~U?$char_traits@~@std@@@std@@"),
    ("{os}", "?$basic_ostream@~U?$char_traits@~@std@@@std@@"),
    ("{buf}", "?$basic_streambuf@~U?$char_traits@~@std@@@std@@"),
    ("{buf1}", "?$basic_streambuf@~U?$char_traits@~@std@@@1@"),
    ("{buf2}", "?$basic_streambuf@~U?$char_traits@~@std@@@2@"),
    ("{os2}", "?$basic_ostream@~U?$char_traits@~@std@@@2@"),
    ("{ng}", "?$num_get@~V?$istreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"),
    ("{np}", "?$num_put@~V?$ostreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"),
    ("{tg}", "?$time_get@~V?$istreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"),
    ("{tp}", "?$time_put@~V?$ostreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"),
    ("{in}", "?$istreambuf_iterator@~U?$char_traits@~@std@@@2@"),
    ("{out}", "?$ostreambuf_iterator@~U?$char_traits@~@std@@@2@"),
    ("{pos}", "?$fpos@U_Mbstatet@@@2@"),
    ("{cv}", "?$codecvt@~DU_Mbstatet@@@std@@"),
];
/// Zeichentyp, Typ mit Dateiende, Rust-Typ, Kürzel in `[…]`
const KINDS: [(&str, &str, &str, char); 3] =
    [("D", "H", "crate::Narrow", 'D'), ("_W", "G", "crate::Wide", 'W'), ("G", "G", "crate::Short", 'G')];

/// Nur noch, was es in diesem Jahrgang gibt
fn of_year(line: &str, year: u32) -> Option<&str> {
    let (mark, rest) = match line.split_once(": ") {
        Some((mark, rest)) if mark.len() == 4 && mark.starts_with("20") => (mark, rest),
        _ => return Some(line),
    };
    let wanted = match mark {
        "2010" => year == 2010,
        "2012" => year >= 2012,
        "2013" => year <= 2013,
        "2015" => year >= 2015,
        _ => panic!("Unbekannter Jahrgang: {line}"),
    };
    if wanted { of_year(rest, year) } else { None }
}
/// Alle Fassungen einer Zeile mit der Nummer ihres Zeichentyps. Ohne Zeichentyp ist es eine.
fn versions(line: &str) -> Vec<(usize, String)> {
    let (only, line) = match line.strip_prefix('[').and_then(|rest| rest.split_once("] ")) {
        Some((only, rest)) => (only, rest),
        None => ("DWG", line),
    };
    let line = SHORT.iter().fold(line.to_string(), |line, (short, long)| line.replace(short, long));
    if !line.contains(['~', '^']) && !line.contains("{K}") && only == "DWG" {
        return vec![(0, line)];
    }
    let fill = |(i, kind): (usize, &(&str, &str, &str, char))| {
        (i, line.replace('~', kind.0).replace('^', kind.1).replace("{K}", kind.2))
    };
    KINDS.iter().enumerate().filter(|(_, kind)| only.contains(kind.3)).map(fill).collect()
}

/// Rechnet einen Namen für 32 Bit um: Zeiger haben dort keinen Zusatz `E`, Methoden bekommen ihr Objekt anders (`E` statt `A`
/// als Aufrufregel), und Größen sind kürzer. Dazu wird der Name ganz zerlegt, denn Verweise auf frühere Werte zählen anders.
fn narrow_name(name: &str) -> String {
    // `_K` ist meistens `size_t`, hier aber wirklich eine Zahl mit 64 Bit.
    let full = name.contains("?$numeric_limits@") || ["??5", "??6", "?_File_size@", "?_MP_"].iter().any(|start| name.starts_with(start))
        || ["?get@", "?do_get@", "?put@", "?do_put@"].iter().any(|start| name.starts_with(start)) && name.contains("@?$num_");
    // Den Rückruf ruft Windows selbst, und das räumt den Stapel dort nicht auf.
    let name = if name.starts_with("?_Execute_once@") { name.replace("P6A", "P6G") } else { name.to_string() };
    if !name.starts_with('?') || name.starts_with("??_R") {
        return name;
    }
    // Diese Helfer der Zahlen und Zeiten bekommen ihr Objekt wie einen gewöhnlichen Wert.
    let usual = ["Ffmt", "Fput", "Getffld", "Getffldx", "Getifld", "Getint", "Hexdig", "Ifmt", "Iput", "Put", "Putc", "Putgrouped", "Rep"]
        .iter().any(|helper| name.strip_prefix("?_").and_then(|rest| rest.strip_prefix(helper)).is_some_and(|rest| rest.starts_with('@')));
    let mut narrow = Narrow { text: name.trim_end().as_bytes(), at: 1, out: "?".into(), full, usual, wide: Vec::new(), short: Vec::new() };
    narrow.symbol();
    narrow.out + &name[name.trim_end().len()..]
}
/// Ist das eine Methode mit Objekt? Der Name ist schon der für 32 Bit.
fn is_method(name: &str) -> bool {
    if !name.starts_with('?') {
        return false;
    }
    let mut narrow = Narrow { text: name.as_bytes(), at: 1, out: String::new(), full: true, usual: false, wide: Vec::new(), short: Vec::new() };
    narrow.path(true);
    // Zugriff, `const` oder nicht, Aufrufregel
    matches!(narrow.text[narrow.at..], [b'A' | b'E' | b'I' | b'M' | b'Q' | b'U', _, b'E', ..])
}
struct Narrow<'a> {
    text: &'a [u8],
    at: usize,
    out: String,
    /// `_K` bleibt, wie es ist.
    full: bool,
    /// Die Methode ist gerufen wie eine Funktion aus C.
    usual: bool,
    /// Werte aus mehr als einem Zeichen, auf die eine Ziffer verweisen kann, schon umgerechnet: gezählt wie mit 64 Bit und
    /// wie mit 32
    wide: Vec<String>,
    short: Vec<String>,
}
impl Narrow<'_> {
    fn next(&self) -> u8 {
        self.text.get(self.at).copied().unwrap_or(0)
    }
    fn starts(&self, with: &str) -> bool {
        self.text[self.at.min(self.text.len())..].starts_with(with.as_bytes())
    }
    fn copy(&mut self, count: usize) {
        self.out += std::str::from_utf8(&self.text[self.at..self.at + count]).unwrap();
        self.at += count;
    }
    fn unknown(&self) -> ! {
        panic!("Unbekannt bei {}: {}", self.at, std::str::from_utf8(self.text).unwrap())
    }
    /// Bis hinter das nächste `@`
    fn word(&mut self) {
        let end = self.text[self.at..].iter().position(|&c| c == b'@').unwrap_or_else(|| self.unknown());
        self.copy(end + 1);
    }
    /// Teile eines Namens bis zum leeren. Der erste kann ein Sonderzeichen sein wie `?0` oder `?_F`.
    fn path(&mut self, special: bool) {
        if special && self.next() == b'?' && !self.starts("?$") {
            self.copy(if self.starts("?_") { 3 } else { 2 });
        }
        while self.next() != b'@' {
            match self.next() {
                b'0'..=b'9' => self.copy(1),
                b'?' if self.starts("?$") => {
                    self.word();
                    // Darin zählen Verweise für sich.
                    let outer = (std::mem::take(&mut self.wide), std::mem::take(&mut self.short));
                    self.values();
                    (self.wide, self.short) = outer;
                }
                _ => self.word(),
            }
        }
        self.copy(1);
    }
    /// Werte bis zum `@` oder ein einzelnes `X` für keine
    fn values(&mut self) {
        while self.next() != b'@' {
            let start = self.out.len();
            let short = if self.next().is_ascii_digit() {
                self.at += 1;
                self.wide[usize::from(self.text[self.at - 1] - b'0')].clone()
            } else {
                let from = self.at;
                self.kind();
                let short = self.out.split_off(start);
                if self.at - from > 1 && self.wide.len() < 10 {
                    self.wide.push(short.clone());
                }
                short
            };
            // Welche Ziffer es jetzt ist, ergibt sich aus dem, was schon geschrieben ist.
            match self.short.iter().position(|known| *known == short) {
                Some(at) => self.out += &at.to_string(),
                None => {
                    if short.len() > 1 && self.short.len() < 10 {
                        self.short.push(short.clone());
                    }
                    self.out += &short;
                }
            }
            if short == "X" {
                return;
            }
        }
        self.copy(1);
    }
    /// Zusatz für Zeiger mit 64 Bit
    fn drop_mark(&mut self) {
        if self.next() == b'E' {
            self.at += 1;
        }
    }
    /// Aufrufregel, Ergebnis, Werte, `Z`
    fn function(&mut self, method: bool) {
        if method && !self.usual && self.next() == b'A' {
            self.out.push('E');
            self.at += 1;
        } else {
            self.copy(1);
        }
        if self.next() == b'@' { self.copy(1) } else { self.kind() }
        self.values();
        self.copy(1);
    }
    fn number(&mut self) {
        if self.next().is_ascii_digit() { self.copy(1) } else { self.word() }
    }
    fn kind(&mut self) {
        match self.next() {
            b'?' => {
                self.copy(2);
                self.kind();
            }
            b'$' if self.starts("$0") => {
                self.copy(2);
                self.number();
            }
            b'$' if self.starts("$$A6") => {
                self.copy(4);
                self.function(false);
            }
            // Feld mit so vielen Dimensionen
            b'Y' => {
                self.copy(2);
                for _ in b'0'..=self.text[self.at - 1] {
                    self.number();
                }
                self.kind();
            }
            b'$' if self.starts("$$Q") => {
                self.copy(3);
                self.drop_mark();
                self.copy(1);
                self.kind();
            }
            b'P' | b'Q' if self.starts("P6") || self.starts("Q6") => {
                self.copy(2);
                self.function(false);
            }
            b'A' | b'B' | b'P' | b'Q' | b'R' | b'S' => {
                self.copy(1);
                self.drop_mark();
                self.copy(1);
                self.kind();
            }
            b'U' | b'V' | b'T' => {
                self.copy(1);
                self.path(false);
            }
            b'W' => {
                self.copy(2);
                self.path(false);
            }
            b'_' if self.starts("_K") && !self.full => {
                self.out.push('I');
                self.at += 2;
            }
            b'_' => self.copy(2),
            b'C'..=b'O' | b'X' => self.copy(1),
            _ => self.unknown(),
        }
    }
    fn symbol(&mut self) {
        self.path(true);
        match self.next() {
            // Methoden: Sichtbarkeit, 64 Bit, const oder nicht
            b'A' | b'E' | b'I' | b'M' | b'Q' | b'U' => {
                self.copy(1);
                self.drop_mark();
                self.copy(1);
                self.function(true);
            }
            b'C' | b'K' | b'S' | b'Y' => {
                self.copy(1);
                self.function(false);
            }
            // Daten
            b'0'..=b'4' => {
                self.copy(1);
                self.kind();
                self.drop_mark();
                self.copy(1);
            }
            _ => self.copy(self.text.len() - self.at),
        }
        if self.at != self.text.len() {
            self.unknown();
        }
    }
}

#[derive(Default)]
struct Out {
    /// Jahrgang von Visual C++
    year: u32,
    /// Für 32-Bit-Programme
    narrow: bool,
    code: String,
    operands: Vec<String>,
    exports: String,
    /// Griff in Rust und die Namen je Zeichentyp
    handles: BTreeMap<String, [String; 3]>,
    /// Beschreibungen von Klassen, die es schon gibt
    types: BTreeMap<String, usize>,
    /// Funktionen, die in C++ keine Methoden sind, also `extern "C"`
    plain: BTreeSet<String>,
    /// Die Methoden sind in Rust schon `extern "thiscall"`, wie in `msvcrt`. Dann ist nichts anzupassen.
    direct: bool,
    /// Vorsatz für Methoden aus einer Tabelle, mit 32 Bit
    methods: BTreeSet<String>,
}
impl Out {
    fn versions(&self, line: &str) -> Vec<(usize, String)> {
        let mut all = versions(line);
        for (_, line) in &mut all {
            if self.year == 2010 {
                // Zählen war noch keine virtuelle Funktion, und die Länge ließ den Zustand unverändert.
                *line = line.replace(" ?_Incref@facet@locale@std@@UEAAXXZ ?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ", "")
                    .replace("\nbase V_Facet_base@std@@", "").replace("AEAU_Mbstatet@@PEBD1_K", "AEBHPEBD1_K");
            }
            if self.year <= 2013 {
                // `_Mbstatet` war früher einfach `int`.
                *line = line.replace("AEAU_Mbstatet@@", "AEAH").replace("U_Mbstatet@@", "H");
            }
        }
        if self.narrow {
            for (_, line) in &mut all {
                *line = line.split_inclusive([' ', '\n']).map(|word| match word.starts_with('?') {
                    true => narrow_name(word),
                    false => word.into(),
                }).collect();
            }
        }
        all
    }
    /// Anweisung für eine Adresse, und wie weit Tabellen auszurichten sind
    fn word(&self) -> (&'static str, u32) {
        if self.narrow { (".long", 4) } else { (".quad", 8) }
    }
    /// Verweis in einer Tabelle: mit 64 Bit vom Anfang des Moduls aus, mit 32 Bit die ganze Adresse
    fn link(&self, label: &str) -> String {
        if self.narrow { label.into() } else { format!("{label}@IMGREL") }
    }
    fn line(&mut self, text: &str) {
        self.code += text;
        self.code += "\n";
    }
    fn export(&mut self, name: &str, data: bool) {
        write!(self.exports, " /EXPORT:\"{name}\"{}", if data { ",DATA" } else { "" }).unwrap();
    }
    /// Verweis auf eine Rust-Funktion
    fn rust(&mut self, path: &str) -> String {
        let at = self.operands.iter().position(|known| known == path).unwrap_or_else(|| {
            self.operands.push(path.into());
            self.operands.len() - 1
        });
        format!("{{f{at}}}")
    }
    /// Eintrag einer Tabelle für eine unserer Methoden
    fn method(&mut self, path: &str) -> String {
        let target = self.rust(path);
        if !self.narrow || self.direct {
            return target;
        }
        let label = format!("method_{}", target.trim_matches(['{', '}']));
        if self.methods.insert(path.into()) {
            assert!(!self.plain.contains(path.split("::<").next().unwrap()), "{path} ist keine Methode");
            self.line(&format!("{label}: {TO_STACK}\njmp {target}"));
        }
        label
    }
    fn handle(&mut self, name: &str, kind: usize, symbol: &str) {
        self.handles.entry(name.into()).or_default()[kind] = symbol.into();
    }
    /// Beschreibung eines Typs, etwa `Vexception@std@@`
    fn type_of(&mut self, name: &str) -> String {
        let next = self.types.len();
        let new = !self.types.contains_key(name);
        let at = *self.types.entry(name.into()).or_insert(next);
        if new {
            let (word, align) = self.word();
            self.line(&format!(".pushsection .data,\"dw\"\n.balign {align}\ntype{at}: {word} 0, 0\n.asciz \".?A{name}\"\n.popsection"));
        }
        format!("type{at}")
    }
}

/// Mit 32 Bit bekommen Methoden ihr Objekt in ecx. Unsere erwarten es auf dem Stapel, vor den übrigen Werten.
const TO_STACK: &str = "pop eax\npush ecx\npush eax";
/// Unter Namen wie im Assembler: Mit 32 Bit steht vor denen aus C ein Strich.
fn symbol_of(name: &str, narrow: bool) -> String {
    if narrow && !name.starts_with('?') { format!("_{name}") } else { name.into() }
}

/// Liest die Quellen in `source` für einen Jahrgang: 2010, 2013 (auch für 2012) oder 2015 (auch für alles danach).
/// In Rust heißt `old` bis 2013 und `v2010` nur 2010.
pub fn write(source: &str, year: u32) {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../exports.rs");
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rustc-link-arg=/ENTRY:library_entry");
    for (name, on) in [("old", year <= 2013), ("v2010", year == 2010)] {
        println!("cargo:rustc-check-cfg=cfg({name})");
        if on {
            println!("cargo:rustc-cfg={name}");
        }
    }
    let narrow = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "x86";
    let mut out = Out { year, narrow, ..Out::default() };
    let mut files: Vec<_> = fs::read_dir(source).unwrap().map(|file| file.unwrap().path()).collect();
    files.sort();
    files.retain(|file| file.extension().is_some_and(|end| end == "rs"));
    for file in &files {
        let module = file.file_stem().unwrap().to_str().unwrap();
        for line in fs::read_to_string(file).unwrap().lines() {
            out.direct |= line.contains("extern \"thiscall\" fn ");
            if let Some((_, rest)) = line.split_once("extern \"C\" fn ") {
                out.plain.insert(format!("crate::{module}::{}", rest.split(['(', '<']).next().unwrap()));
            }
        }
    }
    for file in &files {
        functions(&mut out, file);
    }
    classes(&mut out, &fs::read_to_string(Path::new(source).join("classes.txt")).unwrap());

    let mut result = String::from("core::arch::global_asm!(r#\"\n.pushsection .drectve,\"yn\"\n");
    // Eine Zeile je Export, sonst wird sie dem Assembler zu lang.
    for export in out.exports.split(" /EXPORT:").skip(1) {
        writeln!(result, ".ascii \" /EXPORT:{}\"", export.replace('"', "\\\"")).unwrap();
    }
    write!(result, ".popsection\n{}\"#,\n", out.code).unwrap();
    for (i, path) in out.operands.iter().enumerate() {
        writeln!(result, "f{i} = sym {path},").unwrap();
    }
    result += ");\n/// Adressen der Tabellen und Variablen aus `classes.txt`\npub mod place {\n";
    for (name, symbols) in &out.handles {
        let known: Vec<_> = symbols.iter().filter(|symbol| !symbol.is_empty()).collect();
        for (i, symbol) in known.iter().enumerate() {
            writeln!(result, "extern \"C\" {{ #[link_name = \"\\x01{symbol}\"] static {}{i}: u8; }}", name.to_uppercase()).unwrap();
        }
        if known.len() == 1 {
            writeln!(result, "pub fn {name}() -> usize {{ &raw const {}0 as usize }}", name.to_uppercase()).unwrap();
            continue;
        }
        let mut at = 0;
        let arms: String = symbols.iter().enumerate().filter(|(_, symbol)| !symbol.is_empty()).map(|(kind, _)| {
            at += 1;
            format!("{kind} => &raw const {}{} as usize, ", name.to_uppercase(), at - 1)
        }).collect();
        writeln!(result, "pub fn {name}<K: crate::Kind>() -> usize {{ match K::INDEX {{ {arms}_ => unreachable!() }} }}").unwrap();
    }
    result += "}\n";
    fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("names.rs"), result).unwrap();
}

fn functions(out: &mut Out, file: &Path) {
    let module = file.file_stem().unwrap().to_str().unwrap();
    let mut waiting: Vec<String> = Vec::new();
    for line in fs::read_to_string(file).unwrap().lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix("//= ") {
            let Some(name) = of_year(name, out.year) else { continue };
            match name.split_once(" => ") {
                Some((name, path)) => {
                    for (_, whole) in out.versions(&format!("{name} => {path}")) {
                        let (name, path) = whole.split_once(" => ").unwrap();
                        function(out, name, path);
                    }
                }
                None => waiting.push(name.into()),
            }
        } else if let (false, Some(at)) = (waiting.is_empty(), line.find("fn ")) {
            let rest = &line[at + 3..];
            let name = &rest[..rest.find(['(', '<']).unwrap()];
            let generic = rest[name.len()..].starts_with("<K: Kind>");
            let path = format!("crate::{module}::{name}{}", if generic { "::<{K}>" } else { "" });
            for mangled in std::mem::take(&mut waiting) {
                for (_, whole) in out.versions(&format!("{mangled} => {path}")) {
                    let (name, path) = whole.split_once(" => ").unwrap();
                    function(out, name, path);
                }
            }
        }
    }
    assert!(waiting.is_empty(), "{module}: Name ohne Funktion: {waiting:?}");
}
fn function(out: &mut Out, name: &str, path: &str) {
    let path = if path.starts_with("crate::") { path.to_string() } else { format!("crate::{path}") };
    let target = out.rust(&path);
    let plain = out.plain.contains(path.split("::<").next().unwrap());
    // Hinter Klassen und Zugriff steht bei Methoden mit 32 Bit ein `E`.
    let convert = match is_method(name) {
        _ if !out.narrow || out.direct => String::new(),
        true if plain => panic!("{name} ist eine Methode, {path} nicht"),
        true => TO_STACK.into(),
        false if plain => String::new(),
        // Hier räumt der Aufrufer den Stapel selbst auf. Mehr als zwölf Wörter Werte hat keine, zu viele schaden nicht.
        false => {
            out.line(&format!(".globl \"{name}\"\n\"{name}\": push ebp\nmov ebp, esp\n{}\n\
                call {target}\nmov esp, ebp\npop ebp\nret",
                (0..12).rev().map(|i| format!("push [ebp + {}]", 8 + 4 * i)).collect::<Vec<_>>().join("\n")));
            return out.export(name, false);
        }
    };
    out.line(&format!(".globl \"{name}\"\n\"{name}\": {convert}\njmp {target}"));
    out.export(name, false);
}

/// `class GRIFF SYMBOL STELLE`, darunter eingerückt `type`, `base` und `slot`
/// `data GRIFF SYMBOL GRÖSSE [WERT]`, `thrown GRIFF GRÖSSE TYP BASISTYPEN…`
/// `forward BIBLIOTHEK SYMBOL`: Die Funktion steht in einer anderen Bibliothek. `limits`: `std::numeric_limits`
fn classes(out: &mut Out, text: &str) {
    let mut blocks: Vec<String> = Vec::new();
    // Zu einer Klasse, die es nicht gibt, gehören auch die eingerückten Zeilen darunter.
    let mut wanted = true;
    for line in text.lines().filter(|line| !line.trim().is_empty() && !line.starts_with('#')) {
        let inside = line.starts_with(' ');
        let line = match of_year(line.trim_start(), out.year) {
            Some(line) => line,
            None => {
                wanted &= inside;
                continue;
            }
        };
        wanted |= !inside;
        if !wanted {
            continue;
        }
        match inside {
            true => *blocks.last_mut().unwrap() += &format!("\n{}", line.trim()),
            false => blocks.push(line.into()),
        }
    }
    for (kind, block) in blocks.iter().flat_map(|block| out.versions(block)).collect::<Vec<_>>() {
        let words: Vec<&str> = block.lines().next().unwrap().split(' ').collect();
        match words[..] {
            ["class", handle, symbol, place] => class(out, kind, handle, symbol, place, &block),
            ["data", handle, symbol, size, ..] => {
                let value = words.get(4).unwrap_or(&"0");
                let rest = size.parse::<usize>().unwrap() - 8;
                // Die Ströme liegen mit 32 Bit direkt hinter dem Zeiger auf ihre Basen.
                let value = if out.narrow && handle == "vb_ostream" { "0x800000000" } else { value };
                let own = symbol_of(symbol, out.narrow);
                out.line(&format!(".pushsection .data,\"dw\"\n.balign 16\n.globl \"{own}\"\n\"{own}\": .quad {value}\n.zero {rest}\n.popsection"));
                out.export(&own, true);
                if handle != "-" {
                    out.handle(handle, kind, symbol);
                }
            }
            ["forward", library, symbol] => {
                write!(out.exports, " /EXPORT:\"{symbol}\"=\"{library}.{symbol}\"").unwrap();
            }
            ["thrown", handle, size, ref types @ ..] => thrown(out, handle, size, types),
            ["limits"] => limits(out),
            _ => panic!("Unverständlich: {block}"),
        }
    }
}
fn class(out: &mut Out, kind: usize, handle: &str, symbol: &str, place: &str, block: &str) {
    let mut bases = Vec::new();
    let mut slots = Vec::new();
    for line in block.lines().skip(1) {
        let (what, rest) = line.split_once(' ').unwrap();
        match what {
            // Typ und wo er in der Klasse liegt: Stelle, Stelle des Zeigers auf virtuelle Basen, Platz darin
            "type" | "base" => {
                let (name, at) = rest.split_once(' ').unwrap_or((rest, "0 -1 0"));
                bases.push((out.type_of(name), at.replace(' ', ", ")));
            }
            "slot" => slots.extend(rest.split(' ').map(String::from)),
            _ => panic!("Unverständlich: {line}"),
        }
    }
    let label = format!("{handle}_{kind}");
    let (word, align) = out.word();
    let mut text = format!(".pushsection .rdata,\"dr\"\n.balign {align}\n");
    let many = bases.iter().any(|base| !base.1.starts_with("0, -1"));
    for (i, (name, at)) in bases.iter().enumerate() {
        writeln!(text, "{label}_b{i}: .long {}, {}, {at}, 0x40, {}", out.link(name),
            if i == 0 { bases.len() - 1 } else { 0 }, out.link(&format!("{label}_h"))).unwrap();
    }
    writeln!(text, "{label}_a: {}", (0..bases.len()).map(|i| format!(".long {}\n", out.link(&format!("{label}_b{i}")))).collect::<String>()).unwrap();
    writeln!(text, "{label}_h: .long 0, {}, {}, {}", if many { 2 } else { 0 }, bases.len(), out.link(&format!("{label}_a"))).unwrap();
    let place = if out.narrow && handle == "ostream" { "8" } else { place };
    let gap = if place == "0" || out.year == 2010 { 0 } else { 4 };
    // Nur mit 64 Bit steht am Ende noch die Beschreibung selbst, dafür ist die erste Zahl da.
    let own = if out.narrow { String::new() } else { format!(", {label}_l@IMGREL") };
    writeln!(text, "{label}_l: .long {}, {place}, {gap}, {}, {}{own}", i32::from(!out.narrow), out.link(&bases[0].0),
        out.link(&format!("{label}_h"))).unwrap();
    writeln!(text, ".balign {align}\n{word} {label}_l").unwrap();
    let public = symbol != "-";
    let symbol = if public { symbol.to_string() } else { format!("table_{label}") };
    writeln!(text, ".globl \"{symbol}\"\n\"{symbol}\":").unwrap();
    for slot in &slots {
        let target = if slot.starts_with('?') { format!("\"{slot}\"") } else { out.method(&format!("crate::{slot}")) };
        writeln!(text, "{word} {target}").unwrap();
    }
    text += ".popsection";
    out.line(&text);
    if public {
        out.export(&symbol, true);
    }
    out.handle(&format!("vt_{handle}"), kind, &symbol);
}
fn thrown(out: &mut Out, handle: &str, size: &str, types: &[&str]) {
    let block = types.iter().enumerate().map(|(i, name)| format!("\n{} {name}", if i == 0 { "type" } else { "base" })).collect::<String>();
    class(out, 0, handle, "-", "0", &format!("{block}\nslot throw::delete throw::what"));
    let destroy = out.method("crate::throw::destroy");
    let mut text = format!(".pushsection .rdata,\"dr\"\n.balign {}\n", out.word().1);
    for (i, name) in types.iter().enumerate() {
        // Als Basisklasse gefangen, wird auch nur sie kopiert.
        let size = if i == 0 { size } else if name.contains("ystem_error") { "40" } else { "24" };
        let copy = out.method(&format!("crate::throw::copy{size}"));
        let name = out.type_of(name);
        // Die Namen in Rust nennen die Größe mit 64 Bit.
        let size = size.parse::<u32>().unwrap() / if out.narrow { 2 } else { 1 };
        writeln!(text, "{handle}_c{i}: .long 0, {}, 0, -1, 0, {size}, {}", out.link(&name), out.link(&copy)).unwrap();
    }
    writeln!(text, "{handle}_t: .long {}", types.len()).unwrap();
    (0..types.len()).for_each(|i| writeln!(text, ".long {}", out.link(&format!("{handle}_c{i}"))).unwrap());
    write!(text, ".globl {handle}_throw\n{handle}_throw: .long 0, {}, 0, {}\n.popsection", out.link(&destroy),
        out.link(&format!("{handle}_t"))).unwrap();
    out.line(&text);
    out.handle(&format!("throw_{handle}"), 0, &format!("{handle}_throw"));
}

/// `std::numeric_limits`: Was die Zahlen eines Programms fassen, stand früher auch in der Bibliothek.
fn limits(out: &mut Out) {
    let constant = |out: &mut Out, name: &str, kind: &str, value: i64| {
        out.line(&format!(".pushsection .rdata,\"dr\"\n.balign 8\n.globl \"{name}@2{kind}B\"\n\"{name}@2{kind}B\": .quad {value}\n.popsection"));
        out.export(&format!("{name}@2{kind}B"), true);
    };
    let copy = |out: &mut Out, class: &str, kind: char| {
        let name = format!("??4{class}@std@@QEAAAEA{kind}01@AEB{kind}01@@Z");
        let name = if out.narrow { narrow_name(&name) } else { name };
        let code = if out.narrow { "mov eax, ecx\nret 4" } else { "mov rax, rcx\nret" };
        out.line(&format!(".globl \"{name}\"\n\"{name}\": {code}"));
        out.export(&name, false);
    };
    // Was für alle gilt, für ganze Zahlen und für Kommazahlen
    const FLAGS: [(&str, &str, [Option<i64>; 3]); 18] = [
        ("has_denorm", "W4float_denorm_style@2@", [Some(0), None, Some(1)]),
        ("has_denorm_loss", "_N", [Some(0), None, Some(1)]),
        ("has_infinity", "_N", [Some(0), None, Some(1)]),
        ("has_quiet_NaN", "_N", [Some(0), None, Some(1)]),
        ("has_signaling_NaN", "_N", [Some(0), None, Some(1)]),
        ("is_bounded", "_N", [Some(0), Some(1), Some(1)]),
        ("is_exact", "_N", [Some(0), Some(1), Some(0)]),
        ("is_iec559", "_N", [Some(0), None, Some(1)]),
        ("is_integer", "_N", [Some(0), Some(1), Some(0)]),
        ("is_modulo", "_N", [Some(0), Some(1), Some(0)]),
        ("is_signed", "_N", [Some(0), None, Some(1)]),
        ("is_specialized", "_N", [Some(0), Some(1), Some(1)]),
        ("radix", "H", [Some(0), Some(2), Some(2)]),
        ("round_style", "W4float_round_style@2@", [Some(0), None, Some(1)]),
        ("tinyness_before", "_N", [Some(0), None, Some(1)]),
        ("traps", "_N", [Some(0), None, Some(1)]),
        ("digits", "H", [Some(0), None, None]),
        ("digits10", "H", [Some(0), None, None]),
    ];
    for (i, class) in ["_Num_base", "_Num_int_base", "_Num_float_base"].into_iter().enumerate() {
        for (name, kind, values) in FLAGS {
            if let Some(value) = values[i] {
                constant(out, &format!("?{name}@{class}@std@"), kind, value);
            }
        }
        copy(out, class, 'U');
    }
    const EXPONENTS: [(&str, i64, i64); 4] =
        [("max_exponent", 128, 1024), ("max_exponent10", 38, 308), ("min_exponent", -125, -1021), ("min_exponent10", -37, -307)];
    for (name, ..) in EXPONENTS {
        constant(out, &format!("?{name}@_Num_base@std@"), "H", 0);
    }
    const VALUES: [&str; 9] = ["min", "max", "lowest", "epsilon", "round_error", "denorm_min", "infinity", "quiet_NaN", "signaling_NaN"];
    // Alle passen in ein Register, ob ganz oder mit Komma.
    let values = |out: &mut Out, kind: &str, values: [u64; 9]| {
        for (name, value) in VALUES.into_iter().zip(values) {
            let name = format!("?{name}@?$numeric_limits@{kind}@std@@SA{kind}XZ");
            let code = match (out.narrow, kind) {
                (false, _) => format!("movabs rax, {value}\nmovq xmm0, rax\nret"),
                (true, "M") => format!("push {}\nfld dword ptr [esp]\npop eax\nret", value as u32 as i32),
                (true, "N" | "O") => format!("push {}\npush {}\nfld qword ptr [esp]\nadd esp, 8\nret", (value >> 32) as i32, value as u32 as i32),
                (true, _) => format!("mov eax, {}\nmov edx, {}\nret", value as u32, value >> 32),
            };
            out.line(&format!(".globl \"{name}\"\n\"{name}\": {code}"));
            out.export(&name, false);
        }
    };
    // Zeichen für den Typ, Bits ohne Vorzeichen, mit Vorzeichen
    const INTEGERS: [(&str, u32, bool); 13] = [("C", 7, true), ("D", 7, true), ("E", 8, false), ("F", 15, true), ("G", 16, false),
        ("H", 31, true), ("I", 32, false), ("J", 31, true), ("K", 32, false), ("_J", 63, true), ("_K", 64, false), ("_N", 1, false),
        ("_W", 16, false)];
    for (kind, bits, signed) in INTEGERS {
        let class = format!("?$numeric_limits@{kind}@");
        let most = u64::MAX >> (64 - bits);
        let least = if signed { !most } else { 0 };
        constant(out, &format!("?digits@{class}std@"), "H", bits.into());
        constant(out, &format!("?digits10@{class}std@"), "H", if bits == 1 { 0 } else { most.ilog10().into() });
        constant(out, &format!("?is_signed@{class}std@"), "_N", signed.into());
        if kind == "_N" {
            constant(out, &format!("?is_modulo@{class}std@"), "_N", 0);
        }
        values(out, kind, [least, most, least, 0, 0, 0, 0, 0, 0]);
        copy(out, class.trim_end_matches('@'), 'V');
    }
    for kind in ["M", "N", "O"] {
        let (class, small) = (format!("?$numeric_limits@{kind}@"), kind == "M");
        constant(out, &format!("?digits@{class}std@"), "H", if small { 24 } else { 53 });
        constant(out, &format!("?digits10@{class}std@"), "H", if small { 6 } else { 15 });
        for (name, float, double) in EXPONENTS {
            constant(out, &format!("?{name}@{class}std@"), "H", if small { float } else { double });
        }
        let bits = |value: f64| if small { (value as f32).to_bits().into() } else { value.to_bits() };
        let (least, most, step) = match small {
            true => (f32::MIN_POSITIVE.into(), f32::MAX.into(), f32::EPSILON.into()),
            false => (f64::MIN_POSITIVE, f64::MAX, f64::EPSILON),
        };
        let endless = bits(f64::INFINITY);
        values(out, kind, [bits(least), bits(most), bits(-most), bits(step), bits(0.5), 1, endless, bits(f64::NAN), endless + 1]);
        copy(out, class.trim_end_matches('@'), 'V');
    }
}
