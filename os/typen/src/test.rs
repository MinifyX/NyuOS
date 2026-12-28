// SPDX-License-Identifier: GPL-2.0-or-later
use crate::*;
use alloc::{format, string::ToString};
extern crate std;

fn text(kind: &Type) -> String {
    match kind {
        Type::Plain(number) => number.to_string(),
        Type::Pointer(inner) => format!("*{}", text(inner)),
        Type::Array(inner) => format!("[{}]", text(inner)),
        Type::Fixed(inner, count) => format!("[{};{count}]", text(inner)),
        Type::Interface(guid) => format!("I{:02x}{:02x}", guid[0], guid[15]),
        Type::Enum => "E".into(),
        Type::Record => "R".into(),
    }
}
fn describe(data: &[u8]) -> String {
    let library = Library::read(data).unwrap();
    let mut out = String::new();
    for (guid, kind) in library.all() {
        let Some(interface) = library.interface(&guid) else { continue };
        out += &format!("{:02x}{:02x} {kind} {}\n", guid[0], guid[15], interface.base.map_or("-".into(), |guid| format!("{:02x}{:02x}", guid[0], guid[15])));
        for method in interface.methods {
            let values: Vec<_> = method.values.iter().map(|value| format!("{}/{}", text(&value.kind), value.flags)).collect();
            out += &format!("  {} {} {} {} {}\n", method.place, method.how, method.number, text(&method.result), values.join(" "));
        }
    }
    out
}

#[test]
fn like_windows() {
    // Was echtes Windows über dieselben Dateien sagt, siehe `test/fragen.py`
    let wanted = include_str!("../test/probe.txt").replace('\r', "");
    for data in [&include_bytes!("../test/probe32.tlb")[..], &include_bytes!("../test/probe64.tlb")[..]] {
        let seen = describe(data);
        assert!(seen == wanted, "{seen}");
    }
    let library = Library::read(include_bytes!("../test/probe64.tlb")).unwrap();
    let names: Vec<_> = library.all().filter_map(|(guid, _)| library.interface(&guid)).flat_map(|it| it.methods).map(|method| method.name).collect();
    assert_eq!(names, ["Eins", "Text", "Zahlen", "Farben", "Objekt", "Beliebig", "Allgemein", "Weites", "Ohne", "Wert", "Wert", "Mit", "Mehr"]);
}

/// Kaputtes liefert nichts oder Unsinn, aber hält nie an.
#[test]
fn broken() {
    let whole = include_bytes!("../test/probe64.tlb");
    for length in 0..whole.len() {
        if let Some(library) = Library::read(&whole[..length]) {
            library.all().for_each(|(guid, _)| _ = library.interface(&guid));
        }
    }
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    for _ in 0..200_000 {
        let mut data = *whole;
        for _ in 0..1 + random(4) {
            let at = random(data.len());
            data[at] = [0, 0xff, 0x7f, 0x80, random(256) as u8][random(5)];
        }
        if let Some(library) = Library::read(&data) {
            library.all().for_each(|(guid, _)| _ = library.interface(&guid));
        }
    }
}

/// Beliebige Dateien ansehen: `TLB=pfad cargo test ansehen -- --ignored --nocapture`
#[test]
#[ignore]
fn ansehen() {
    let Ok(path) = std::env::var("TLB") else { return };
    std::print!("{}", describe(&std::fs::read(path).unwrap()));
}
