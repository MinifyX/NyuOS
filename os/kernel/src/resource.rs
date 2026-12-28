// SPDX-License-Identifier: GPL-2.0-or-later
//! Name und Symbol eines Programms für das Startmenü, aus den Ressourcen seiner Datei.
//!
//! Die Datei gilt als feindlich: Jede Stelle wird geprüft, gelesen wird nur in kleinen Stücken mit fester Obergrenze.
//! Symbole im PNG-Format bleiben weg, gewöhnliche liegen in den kleinen Größen fast immer daneben.
use crate::{clipboard::is_visible, pe::{self, Source}, rights::Level};
use alloc::{string::String, vec::Vec};
use grafik::icon;

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
/// Eine Unterebene statt Daten, ein Name statt einer Nummer
const HIGH: u32 = 1 << 31;
const MOST_BYTES: u32 = 256 * 1024;
const MOST_ENTRIES: usize = 1024;
/// Größere Symbole passen nicht am Stück in den Heap, und kleiner rechnen lohnt sich nicht.
const MOST_SIDE: u32 = 128;

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// Wo in den Köpfen das Verzeichnis anfängt, je Eintrag Adresse und Länge. Mit 32 Bit steht weniger davor.
fn directory(head: &[u8]) -> Option<usize> {
    let start = (u32_at(head, 0x3c)? as usize).checked_add(24)?;
    Some(start + if u16_at(head, start)? == 0x10b { 96 } else { 112 })
}

struct Resources<'a> {
    file: &'a dyn Source,
    head: Vec<u8>,
    /// Erster Abschnitt in `head` und wie viele es sind
    sections: (usize, usize),
    /// Anfang in der Datei
    start: u64,
}
impl<'a> Resources<'a> {
    fn of(file: &'a dyn Source) -> Option<Self> {
        let head = pe::head(file).ok()?;
        let header = u32_at(&head, 0x3c)? as usize;
        let count = usize::from(u16_at(&head, header.checked_add(6)?)?);
        let first = header + 24 + usize::from(u16_at(&head, header + 20)?);
        let address = u32_at(&head, directory(&head)? + 16)?;
        let mut all = Resources { file, head, sections: (first, count), start: 0 };
        all.start = all.place(address)?;
        (address != 0).then_some(all)
    }
    /// Stelle in der Datei zu einer Adresse im geladenen Programm
    fn place(&self, address: u32) -> Option<u64> {
        let (first, count) = self.sections;
        (0..count).find_map(|i| {
            let at = first + 40 * i;
            let (start, size, raw) = (u32_at(&self.head, at + 12)?, u32_at(&self.head, at + 16)?, u32_at(&self.head, at + 20)?);
            let inside = address.checked_sub(start).filter(|&inside| inside < size)?;
            Some(u64::from(raw) + u64::from(inside))
        })
    }
    fn read(&self, at: u64, length: usize) -> Option<Vec<u8>> {
        if at.checked_add(length as u64)? > self.file.size() {
            return None;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).ok()?;
        self.file.read(at, length as u64, &mut |part| {
            bytes.extend_from_slice(part);
            Ok(())
        }).ok()?;
        Some(bytes)
    }
    /// Was in einer Ebene unter dieser Nummer steht, ohne Nummer das Erste
    fn pick(&self, level: u32, number: Option<u16>) -> Option<u32> {
        let start = self.start + u64::from(level & !HIGH);
        let head = self.read(start, 16)?;
        let count = usize::from(u16_at(&head, 12)?) + usize::from(u16_at(&head, 14)?);
        let entries = self.read(start + 16, 8 * count.min(MOST_ENTRIES))?;
        let found = entries.chunks_exact(8).find(|entry| number.is_none_or(|number| u32_at(entry, 0) == Some(number.into())))?;
        u32_at(found, 4)
    }
    /// Art, Name und Sprache sind je eine Ebene.
    fn find(&self, kind: u16, number: Option<u16>) -> Option<Vec<u8>> {
        let below = |target: &u32| target & HIGH != 0;
        let names = self.pick(0, Some(kind)).filter(below)?;
        let languages = self.pick(names, number).filter(below)?;
        let data = self.pick(languages, None).filter(|target| !below(target))?;
        let about = self.read(self.start + u64::from(data), 8)?;
        let size = u32_at(&about, 4).filter(|&size| size <= MOST_BYTES)?;
        self.read(self.place(u32_at(&about, 0)?)?, size as usize)
    }

    /// Das Symbol, das auch der Explorer zeigt, `wanted` Punkte breit
    fn icon(&self, wanted: i32) -> Option<Vec<u32>> {
        let group = self.find(GROUP_ICON, None)?;
        let mut entries: Vec<&[u8]> = group.get(6..)?.chunks_exact(14).take(64).collect();
        // Lieber zu groß als zu klein, bei gleicher Größe mehr Farben. Die Breite 0 heißt 256.
        entries.sort_by_key(|entry| {
            let far = (i32::from(entry[0]) + 255) % 256 + 1 - wanted;
            let colors = u16_at(entry, 6).unwrap_or(0).min(32);
            (if far >= 0 { far * 2 } else { -far * 4 }) * 64 + 32 - i32::from(colors)
        });
        entries.into_iter().find_map(|entry| {
            let bytes = self.find(ICON, Some(u16_at(entry, 12)?))?;
            // Bei einem PNG steht hier etwas viel zu Großes.
            let fits = |at: usize, most: u32| u32_at(&bytes, at).is_some_and(|side| (1..=most).contains(&side));
            let picture = (fits(4, MOST_SIDE) && fits(8, 2 * MOST_SIDE)).then(|| icon::read(&bytes, true)).flatten()?;
            Some(icon::scaled(picture.width, picture.height, &picture.pixels, wanted))
        })
    }
}

/// Text aus den Angaben zur Fassung, etwa `ProductName`. Er steht hinter seinem Namen auf der nächsten durch 4
/// teilbaren Stelle.
fn text(version: &[u8], name: &str) -> Option<String> {
    let units: Vec<u16> = version.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let at = units.windows(name.len()).position(|part| part == name)? + name.len();
    let value = units.get(at.next_multiple_of(2)..)?.iter().copied().take_while(|&unit| unit != 0);
    let value: String = char::decode_utf16(value).map(|c| c.unwrap_or('\u{fffd}')).filter(|&c| is_visible(c)).take(200).collect();
    let value = value.trim();
    (!value.is_empty()).then(|| value.into())
}
/// Aus den Angaben des Programms ein kurzer Name. Heißt das Produkt wie die Datei, zählt dessen Schreibweise, denn die
/// Beschreibung ist dann oft ein ganzer Satz.
fn pick_name(file: &str, product: Option<String>, about: Option<String>) -> String {
    if let Some(start) = product.as_deref().and_then(|product| product.get(..file.len())).filter(|start| start.eq_ignore_ascii_case(file)) {
        return start.into();
    }
    about.filter(|about| about.chars().count() <= 32).unwrap_or_else(|| file.into())
}

/// Was ein Programm über sich sagt
#[derive(Default)]
pub struct About {
    pub name: String,
    /// Beschreibung oder Hersteller, leer, wenn beides nichts Neues sagt
    pub about: String,
    /// Alles, woran man erkennt, wofür es da ist
    pub words: String,
    /// So groß wie in `sides`, leer, wenn keines brauchbar ist
    pub icons: [Vec<u32>; 3],
}
pub fn describe(file: &dyn Source, name: &str, sides: [i32; 3]) -> About {
    let Some(all) = Resources::of(file) else { return About { name: name.into(), ..About::default() } };
    let version = all.find(VERSION, None).unwrap_or_default();
    let [product, about, comments, company] = ["ProductName", "FileDescription", "Comments", "CompanyName"].map(|key| text(&version, key));
    let words = [&product, &about, &comments].into_iter().flatten().fold(String::new(), |all, part| all + part + " ");
    let name = pick_name(name, product, about.clone());
    let about = [about, company].into_iter().flatten().find(|text| !text.eq_ignore_ascii_case(&name)).unwrap_or_default();
    About { name, about, words, icons: sides.map(|side| all.icon(side).unwrap_or_default()) }
}
/// Nur das Symbol
pub fn large(file: &dyn Source, side: i32) -> Vec<u32> {
    Resources::of(file).and_then(|all| all.icon(side)).unwrap_or_default()
}

/// Wer es gemacht hat
pub fn maker(file: &dyn Source) -> Option<String> {
    text(&Resources::of(file)?.find(VERSION, None)?, "CompanyName")
}

/// Verlangt das Programm in seinem Manifest Administratorrechte?
pub fn level(file: &dyn Source) -> Level {
    let manifest = Resources::of(file).and_then(|all| all.find(MANIFEST, Some(1)));
    manifest.map_or(Level::Usual, |manifest| read_level(&manifest))
}
/// Sucht `<requestedExecutionLevel level="…">`. Auskommentiertes zählt nicht, viele Vorlagen führen dort Beispiele auf.
fn read_level(manifest: &[u8]) -> Level {
    // Ob als UTF-8 oder UTF-16: Was hier zählt, ist ASCII.
    let text: String = manifest.iter().filter(|&&byte| byte != 0).map(|&byte| char::from(byte)).collect();
    let mut rest = &text[..];
    loop {
        let Some(at) = rest.find("requestedExecutionLevel") else { return Level::Usual };
        match rest.find("<!--").filter(|&comment| comment < at) {
            Some(comment) => match rest[comment..].find("-->") {
                Some(end) => rest = &rest[comment + end + 3..],
                None => return Level::Usual,
            },
            None => {
                let tag = &rest[at..rest[at..].find('>').map_or(rest.len(), |end| at + end)];
                let value = tag.split(['"', '\'']).zip(tag.split(['"', '\'']).skip(1)).find(|(name, _)| name.trim_end().trim_end_matches('=').trim_end().ends_with(" level"));
                return match value.map(|(_, value)| value) {
                    Some(value) if value.eq_ignore_ascii_case("requireAdministrator") => Level::Admin,
                    Some(value) if value.eq_ignore_ascii_case("highestAvailable") => Level::Highest,
                    _ => Level::Usual,
                };
            }
        }
    }
}
/// Klingt der Name nach einem Installationsprogramm?
pub fn sounds_like_setup(name: &str) -> bool {
    let name = name.to_lowercase();
    ["setup", "install"].iter().any(|word| name.contains(word))
}
/// Installiert es andere Programme? Die üblichen Baukästen verraten sich im Manifest oder an ihren Abschnitten.
pub fn is_installer(file: &dyn Source, name: &str) -> bool {
    if sounds_like_setup(name) {
        return true;
    }
    let Some(all) = Resources::of(file) else { return false };
    let (first, count) = all.sections;
    if (0..count).any(|i| all.head.get(first + 40 * i..).is_some_and(|section| section.starts_with(b".wixburn"))) {
        return true;
    }
    let manifest = all.find(MANIFEST, Some(1)).unwrap_or_default();
    [&b"Nullsoft.NSIS"[..], b"JR.Inno.Setup", b"7zS.sfx"].iter().any(|kind| manifest.windows(kind.len()).any(|part| part == *kind))
}
/// Hat jemand das Programm unterschrieben? Ob die Unterschrift stimmt, ist damit nicht gesagt.
pub fn is_signed(file: &dyn Source) -> bool {
    // Fünfter Eintrag im Verzeichnis
    let size = |head: &[u8]| u32_at(head, directory(head)? + 4 * 8 + 4);
    pe::head(file).ok().and_then(|head| size(&head)).is_some_and(|size| size != 0)
}

#[cfg(feature = "selftest")]
pub fn test(program: &[u8]) {
    use crate::println;
    use alloc::format;
    // So bleibt es aus dem Startmenü weg.
    assert!(is_installer(&program, "Firefox Setup 1.0.exe") && !is_installer(&program, "hallo.exe"));
    let some = |text: &str| Some(String::from(text));
    assert!(pick_name("notepad++", some("Notepad++"), some("Notepad++ : a free (GPL) source code editor")) == "Notepad++");
    assert!(pick_name("putty", some("PuTTY suite"), some("SSH client")) == "PuTTY");
    assert!(pick_name("7zFM", some("7-Zip"), some("7-Zip File Manager")) == "7-Zip File Manager");
    assert!(pick_name("ä", some("a"), None) == "ä");
    let version: Vec<u8> = "xProductName\0\0 Ein\u{202e} Name \0Rest".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(text(&version, "ProductName").as_deref() == Some("Ein Name"));

    let about = describe(&program, "fenster", [40, 30, 16]);
    assert!(about.name == "fenster" && about.icons.iter().zip([40, 30, 16]).all(|(icon, side)| icon.len() == side * side && icon.iter().any(|pixel| pixel >> 24 == 255)));
    let manifest = |inner: &str| format!("<?xml version='1.0'?><assembly><!-- <requestedExecutionLevel level=\"requireAdministrator\"/> -->{inner}</assembly>");
    for (inner, level) in [("", Level::Usual), ("<requestedExecutionLevel level='asInvoker' uiAccess='false'/>", Level::Usual),
        ("<ms:requestedExecutionLevel\r\n level = \"RequireAdministrator\" uiAccess=\"false\"/>", Level::Admin),
        ("<requestedExecutionLevel uiAccess=\"false\" level='highestAvailable'></requestedExecutionLevel>", Level::Highest),
        ("<!-- <requestedExecutionLevel level='requireAdministrator'/>", Level::Usual), ("<requestedExecutionLevel", Level::Usual)] {
        let text = manifest(inner);
        let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(read_level(text.as_bytes()) == level && read_level(&wide) == level, "Manifest: {inner}");
    }
    assert!(level(&program) == Level::Usual && !is_signed(&program));
    // Beschädigte Dateien liefern vielleicht nichts, mehr darf nicht passieren.
    let mut broken = Vec::from(program);
    let start = Resources::of(&program).unwrap().start as usize;
    let mut seed = crate::random::next();
    for round in 0..3000 {
        let mut below = |most: usize| {
            seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            (seed >> 33) as usize % most
        };
        let places: [usize; 3] = core::array::from_fn(|_| if below(4) == 0 { below(0x400) } else { start + below((program.len() - start).min(0x800)) });
        for at in places {
            broken[at] = [0, 1, 0x7f, 0x80, 0xff, below(256) as u8][below(6)];
        }
        let length = if round % 8 == 0 { below(broken.len()) } else { broken.len() };
        describe(&&broken[..length], "x", [40, 30, 16]);
        level(&&broken[..length]);
        is_signed(&&broken[..length]);
        places.into_iter().for_each(|at| broken[at] = program[at]);
    }
    println!("Test Programmsymbole: OK");
}
