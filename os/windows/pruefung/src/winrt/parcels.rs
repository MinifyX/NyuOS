// SPDX-License-Identifier: GPL-2.0-or-later
//! `Windows.Management.Deployment.PackageManager`: welche Pakete installiert sind. Setups fragen danach, das von Edge auch dann weiter,
//! wenn es die Klasse nicht gibt.
use super::*;

const MANAGERS: [Guid; 7] = [
    guid(0x9a7d_4b65, 0x5e8f, 0x4fc7, [0xa2, 0xe5, 0x7f, 0x69, 0x25, 0xcb, 0x8b, 0x53]),
    guid(0xf7aa_d08d, 0x0840, 0x46f2, [0xb5, 0xd8, 0xca, 0xd4, 0x76, 0x93, 0xa0, 0x95]),
    guid(0xdaad_9948, 0x36f1, 0x41a7, [0x91, 0x88, 0xbc, 0x26, 0x3e, 0x0d, 0xcb, 0x72]),
    guid(0x711f_3117, 0x1afd, 0x4313, [0x97, 0x8c, 0x9b, 0xb6, 0xe1, 0xb8, 0x64, 0xa7]),
    guid(0x0847_e909, 0x53cd, 0x4e4f, [0x83, 0x2e, 0x57, 0xd1, 0x80, 0xf6, 0xe4, 0x47]),
    guid(0xb857_5330, 0x1298, 0x4ee2, [0x80, 0xee, 0x7f, 0x65, 0x9c, 0x5d, 0x27, 0x82]),
    guid(0x1aa7_9035, 0xcc71, 0x4b2e, [0x80, 0xa6, 0xc7, 0x04, 0x1d, 0x85, 0x79, 0xa7]),
];
/// `IIterable` für Pakete
const PACKAGES: Guid = guid(0x69ad_6aa7, 0x0c49, 0x5f27, [0xa5, 0xeb, 0xef, 0x4d, 0x59, 0x46, 0x7b, 0x6d]);
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
}
const VECTOR: Guid = guid(0xd1bb_509e, 0x6989, 0x5c69, [0xb1, 0xff, 0xd1, 0x70, 0x2f, 0xe8, 0xac, 0xa3]);
/// So heißt keins.
const NOBODY: &str = "Nyu.Nichts_8wekyb3d8bbwe";

/// Ruft eine Methode ohne Werte.
unsafe fn alone(object: u64, number: usize) -> u32 {
    bridge::call!((object as usize as *const *const usize).read().add(number).read(); unsafe extern "system" fn(u64) -> u32; object)
}
/// Wie es heißt. Welche Seiten es sonst noch nennt, hat Windows teils nur für sich selbst.
unsafe fn named(object: u64) -> String {
    about(object).split_once("] ").and_then(|(_, rest)| rest.rsplit_once(' ')).map(|(name, _)| name.into()).unwrap_or_default()
}
/// Zählt eine Liste durch, in der nichts steht.
unsafe fn walk(list: u64) {
    let (mut each, mut there, mut item, mut count) = (7, 7u8, 7u64, 7u32);
    // Gefunden wird eine `IIterable`, dieselbe Liste kann auch mehr.
    let (status, vector) = query(list, &VECTOR);
    say!("  als Liste: {status:x}");
    say!("  erstes: {:x}", call!(vector, 6; (u32, *mut u64); 0, &mut item));
    say!("  {item}, Anzahl: {:x}", call!(vector, 7; (*mut u32); &mut count));
    say!("  {count}, mehrere: {:x}", call!(vector, 16; (u32, u32, *mut u64, *mut u32); 0, 1, &mut item, &mut count));
    say!("  {count}, ab 1: {:x}", call!(vector, 16; (u32, u32, *mut u64, *mut u32); 1, 1, &mut item, &mut count));
    say!("  weg: {:x} {:x} {:x}", call!(vector, 12; (u32); 0), alone(vector, 14), alone(vector, 15));
    let mut view = 7;
    say!("  Ansicht: {:x} {}", call!(vector, 8; (*mut u64); &mut view), named(view));
    say!("  erstes: {:x}", call!(view, 6; (u32, *mut u64); 0, &mut item));
    say!("  {item}, Anzahl: {:x}", call!(view, 7; (*mut u32); &mut count));
    say!("  {count}, mehrere: {:x}", call!(view, 9; (u32, u32, *mut u64, *mut u32); 0, 1, &mut item, &mut count));
    say!("  {count}, frei {} {}", release(view), release(vector) != 0);
    say!("  durchzählen: {:x} {}", call!(list, 6; (*mut u64); &mut each), named(each));
    say!("  da: {:x} {there}", call!(each, 7; (*mut u8); &mut there));
    say!("  da: {there}, weiter: {:x}", call!(each, 8; (*mut u8); &mut there));
    say!("  da: {there}, dieses: {:x} {item}", call!(each, 6; (*mut u64); &mut item));
    say!("  {item}, mehrere: {:x}", call!(each, 9; (u32, *mut u64, *mut u32); 1, &mut item, &mut count));
    say!("  {count}, frei {}", release(each));
}
unsafe fn found(what: &str, status: u32, list: u64) {
    say!("{what}: {status:x} {}", list != 0);
    if status == 0 && list != 0 {
        say!("  {}", named(list));
        if what == "Familie" {
            walk(list);
        }
        say!("  frei {}", release(list));
    }
}
pub unsafe fn run() {
    let class = string("Windows.Management.Deployment.PackageManager");
    let (mut factory, mut manager) = (7, 7);
    say!("Fabrik: {:x} {}", RoGetActivationFactory(class, &FACTORY, &mut factory), named(factory));
    release(factory);
    say!("neu: {:x}", RoActivateInstance(class, &mut manager));
    WindowsDeleteString(class);
    let faces = MANAGERS.map(|kind| query(manager, &kind));
    say!("Seiten: {:x?}, {:x} {:x}", faces.map(|face| face.0), knows(manager, &AGILE), knows(manager, &PACKAGES));
    let [first, second, .., last] = faces.map(|face| face.1);
    let (none, family, name) = (0, string(NOBODY), string("Nyu.Nichts"));
    let (publisher, full, wrong) = (string("CN=Niemand"), string("Nyu.Nichts_1.0.0.0_x64__8wekyb3d8bbwe"), string("Unsinn"));

    let mut list = 7;
    let status = call!(last, 6; (*mut u64); &mut list);
    // Danach fragen darf nur, wer Administratorrechte hat.
    let admin = IsUserAnAdmin() != 0;
    say!("vorinstalliert: {}", if admin { status == 0 && list != 0 && knows(list, &PACKAGES) == 0 } else { status == 0x8007_0005 });
    if status == 0 {
        release(list);
    }
    for (what, text) in [("Familie", family), ("Unsinn", wrong), ("leer", none)] {
        list = 7;
        let status = call!(first, 20; (u64, u64, *mut u64); none, text, &mut list);
        found(what, status, list);
        list = 7;
        let status = call!(second, 14; (u64, u64, u32, *mut u64); none, text, 1, &mut list);
        found("  mit Art", status, list);
        list = 7;
        let status = call!(first, 21; (u64, u64, *mut u64); none, text, &mut list);
        say!("  voller Name: {status:x} {list}");
    }
    list = 7;
    let status = call!(first, 21; (u64, u64, *mut u64); none, full, &mut list);
    say!("voller Name: {status:x} {list}");
    for (what, name, publisher) in [("Name", name, publisher), ("ohne Herausgeber", name, none), ("ohne beides", none, none), ("falscher Herausgeber", name, wrong)] {
        list = 7;
        let status = call!(first, 14; (u64, u64, u64, *mut u64); none, name, publisher, &mut list);
        found(what, status, list);
    }
    list = 7;
    let status = call!(first, 20; (u64, u64, *mut u64); wrong, family, &mut list);
    say!("falscher Benutzer: {status:x} {list}");
    for (what, number, text) in [("alle Familie", 19, family), ("alle voller Name", 17, full)] {
        list = 7;
        let status = call!(first, number; (u64, *mut u64); text, &mut list);
        let fine = if admin { status == 0 && (list != 0) == (number == 19) } else { status == 0x8007_0005 };
        say!("{what}: {fine}");
        if status == 0 && list != 0 {
            release(list);
        }
    }
    say!("ohne Platz: {:x}", call!(first, 20; (u64, u64, *mut u64); none, family, null_mut()));
    [family, name, publisher, full, wrong].into_iter().for_each(|string| { WindowsDeleteString(string); });
    for (_, face) in faces {
        release(face);
    }
    say!("frei: {}", release(manager));
}
