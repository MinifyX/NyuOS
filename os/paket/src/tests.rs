// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete aus `pruef`, gebaut und unterschrieben mit den Werkzeugen von Microsoft (`erzeugen.py`)
use crate::*;
use std::string::ToString;

pub const GOOD: &[u8] = include_bytes!("../pruef/gut.msix");
pub const LONG: &[u8] = include_bytes!("../pruef/lang.msix");
pub const PLAIN: &[u8] = include_bytes!("../pruef/ohne.msix");
pub const MANY: &[u8] = include_bytes!("../pruef/bund.msixbundle");

pub struct Memory(pub Vec<u8>);
impl Source for Memory {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        target.copy_from_slice(&self.0[at as usize..][..target.len()]);
        Ok(())
    }
}
pub fn roots() -> Roots {
    Roots::new([&include_bytes!("../pruef/wurzel.bin")[..], include_bytes!("../pruef/names-root.bin")].concat())
}
/// Ein Tag, an dem das Zertifikat der Pakete gilt
pub const NOW: u64 = 1_830_000_000;

type All = Vec<(String, Vec<u8>)>;
fn unpack_all(package: &Package, source: &mut dyn Source) -> Result<All, Fault> {
    package.files.iter().map(|file| {
        let mut data = Vec::new();
        package.unpack(source, file, &mut |part| {
            data.extend_from_slice(part);
            Ok(())
        })?;
        Ok((names::text(&file.name), data))
    }).collect()
}
fn open(bytes: &[u8]) -> Result<(Package, All), Fault> {
    let mut memory = Memory(bytes.to_vec());
    let package = Package::open(&mut memory, &roots(), NOW)?;
    let all = unpack_all(&package, &mut memory)?;
    Ok((package, all))
}
fn error(bytes: &[u8]) -> Option<Fault> {
    open(bytes).err()
}

#[test]
fn good() {
    for (bytes, name) in [(GOOD, "SHA-256"), (LONG, "SHA-512")] {
        let (package, all) = open(bytes).unwrap_or_else(|fault| panic!("{name}: {fault:?}"));
        let manifest = &package.manifest;
        assert_eq!(manifest.identity.full(), format!("NyuOS.Pruefung_1.2.3.4_x64__{}", name::publisher_id(&manifest.identity.publisher)));
        assert!(manifest.title == "Prüfung" && manifest.is_full_trust() && manifest.applications[0].is_classic);
        let find = |name: &str| &all.iter().find(|one| one.0 == name).unwrap_or_else(|| panic!("{name}")).1;
        assert_eq!(all.len(), 5);
        assert_eq!(*find("Programm.exe"), b"kein Programm, nur Text. ".repeat(8000));
        assert_eq!(find(r"Unter\Größe mit Leerzeichen & Prozent %20.txt"), b"hallo");
        assert!(find("leer.txt").is_empty() && find("Logo.png").len() == 500);
        assert!(!is_bundle(&mut Memory(bytes.to_vec())).unwrap());
    }
}
#[test]
fn bundle() {
    let mut memory = Memory(MANY.to_vec());
    assert!(is_bundle(&mut memory).unwrap());
    let bundle = Bundle::open(&mut memory, &roots(), NOW).unwrap();
    assert_eq!(bundle.parts.len(), 2);
    for (wide, architecture) in [(true, Architecture::X64), (false, Architecture::X86)] {
        let part = bundle.best(wide).unwrap();
        assert!(part.architecture == architecture && part.languages == ["de-de"]);
        let package = bundle.part(&mut memory, part, &roots(), NOW).unwrap();
        assert_eq!(package.manifest.identity.architecture, architecture);
        assert_eq!(unpack_all(&package, &mut bundle.inside(&mut memory, part)).unwrap().len(), 5);
    }
    // Das Manifest eines Bündels ist nicht das eines Pakets, und umgekehrt.
    assert_eq!(error(MANY), Some(Fault::Manifest));
    assert_eq!(Bundle::open(&mut Memory(GOOD.to_vec()), &roots(), NOW).err(), Some(Fault::Manifest));
}
#[test]
fn nobody_to_trust() {
    assert_eq!(error(PLAIN), Some(Fault::Unsigned));
    let open = |roots: &Roots, now| Package::open(&mut Memory(GOOD.to_vec()), roots, now).err();
    assert_eq!(open(&Roots::new(Vec::new()), NOW), Some(Fault::Signer(zert::Fault::Unknown)));
    assert_eq!(open(&roots(), 1_600_000_000), Some(Fault::Signer(zert::Fault::Early)));
    assert_eq!(open(&roots(), 4_000_000_000), Some(Fault::Signer(zert::Fault::Expired)));
    assert_eq!(error(b"EXPH irgendwas"), Some(Fault::Encrypted));
    assert_eq!(error(b""), Some(Fault::Archive(zip::Fault::Broken)));
    assert!(Fault::Unsigned.to_string().ends_with('.'));
}
/// Jedes einzelne Byte: Entweder fällt es auf, oder es ändert nichts an dem, was herauskommt.
#[test]
fn every_byte() {
    let wanted = open(GOOD).unwrap();
    let mut unnoticed = 0;
    for at in 0..GOOD.len() {
        let mut bytes = GOOD.to_vec();
        bytes[at] ^= 1 << (at % 8);
        if let Ok(found) = open(&bytes) {
            assert!(found.1 == wanted.1 && found.0.manifest == wanted.0.manifest, "{at}");
            unnoticed += 1;
        }
    }
    // Uhrzeit, Fassung und Ähnliches im eigenen Eintrag der Unterschrift kann niemand unterschreiben.
    assert!(unnoticed < 100, "{unnoticed}");
}
/// Abgeschnitten, davor oder dahinter etwas angehängt
#[test]
fn more_or_less() {
    for length in (0..GOOD.len()).step_by(7) {
        assert!(open(&GOOD[..length]).is_err(), "{length}");
    }
    assert!(open(&[b"MZ davor", GOOD].concat()).is_err());
    assert!(open(&[GOOD, b"dahinter"].concat()).is_err());
}
#[test]
fn names_stay_inside() {
    let path = |name: &str| decoded(&names::units(name)).map(|name| names::text(&name));
    assert_eq!(path(r"Unter\Gr%C3%B6%C3%9Fe%20%2520.txt").as_deref(), Some(r"Unter\Größe %20.txt"));
    for bad in ["%2e%2e%2fa", "%2e%2e", "a%5c..%5c..%5cb", "%", "%4", "%zz", "%ff", "C%3a%5ca", "%00", "a%2F%2Fb"] {
        assert_eq!(path(bad), None, "{bad}");
    }
}
/// Ein gewöhnliches Archiv ohne die langen Felder: Das Verzeichnis ohne die Unterschrift sieht aus, als wäre sie nie da gewesen.
#[test]
fn list_without_signature() {
    struct Growing(Vec<u8>);
    impl zip::Target for Growing {
        fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
            self.0.resize(self.0.len().max(at as usize + data.len()), 0);
            self.0[at as usize..][..data.len()].copy_from_slice(data);
            Ok(())
        }
    }
    let pack = |names: &[&str]| {
        let mut target = Growing(Vec::new());
        let mut writer = zip::Writer::new(&mut target);
        for name in names {
            let mut parts = [name.as_bytes(), b""].into_iter();
            writer.add(&names::units(name), 0, Some(&mut |part| Ok(part.extend_from_slice(parts.next().unwrap_or_default())))).unwrap();
        }
        writer.finish().unwrap();
        target.0
    };
    let (before, after) = (pack(&["a.txt", "b.txt"]), pack(&["a.txt", "b.txt", SIGNATURE]));
    let mut memory = Memory(after);
    let directory = zip::directory(&mut memory).unwrap();
    let at = zip::items(&directory).unwrap()[2].at;
    let list = list_before(&mut memory, &directory, at).unwrap();
    assert!(before.ends_with(&list) && before.len() == at as usize + list.len());
}
