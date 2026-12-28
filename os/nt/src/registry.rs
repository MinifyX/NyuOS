// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie die Registry auf dem Datenträger liegt: je Schlüssel ein Ordner, je Wert eine Datei, deren Name mit `=` beginnt.
//! Was in Dateinamen nicht geht, steht dort als `%` mit seiner Nummer.

/// Der Zweig für alle, unter Windows `\REGISTRY\MACHINE`
pub const MACHINE: &str = r"C:\Windows\Registry";
pub const QUERY: u32 = 1;
pub const SET: u32 = 2;
pub const CREATE: u32 = 4;
pub const ENUMERATE: u32 = 8;
pub const ALL: u32 = 0xf_003f;
/// Eigene Frage an `NtQueryObject`: der Ordner hinter einem Schlüssel, nur der Text
pub const FOLDER_INFORMATION: u32 = 0x4e79_0001;

/// Rechte am Ordner, die zu denen am Schlüssel gehören. Zuhören und Verknüpfen kennt der Ordner nicht, das zählt als Ansehen und Anlegen.
pub const fn folder_rights(rights: u32) -> u32 {
    rights & (0xf_0000 | QUERY | SET | CREATE | ENUMERATE) | if rights & 0x10 != 0 { ENUMERATE } else { 0 } | if rights & 0x20 != 0 { CREATE } else { 0 }
}
fn forbidden(c: u16) -> bool {
    c < 32 || b"/:*?\"<>|%=~\\".iter().any(|&bad| c == bad as u16)
}
/// Macht aus einem beliebigen Namen einen, den das Dateisystem erlaubt.
pub fn escape(name: &[u16], mut push: impl FnMut(u16)) {
    for (i, &c) in name.iter().enumerate() {
        let hidden = i + 1 == name.len() && (c == b'.' as u16 || c == b' ' as u16);
        if forbidden(c) || hidden {
            let digit = |value: u16| b"0123456789abcdef"[(value & 15) as usize] as u16;
            [b'%' as u16, digit(c >> 4), digit(c)].into_iter().for_each(&mut push);
        } else {
            push(c);
        }
    }
}
pub fn unescape(name: &[u16], mut push: impl FnMut(u16)) {
    let digit = |at: usize| name.get(at).and_then(|&c| char::from_u32(c.into())).and_then(|c| c.to_digit(16));
    let mut at = 0;
    while at < name.len() {
        match (name[at] == b'%' as u16).then(|| Some(digit(at + 1)? * 16 + digit(at + 2)?)).flatten() {
            Some(code) => {
                push(code as u16);
                at += 3;
            }
            None => {
                push(name[at]);
                at += 1;
            }
        }
    }
}
