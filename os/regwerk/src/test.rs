// SPDX-License-Identifier: GPL-2.0-or-later
use crate::*;
use alloc::{collections::BTreeMap, format, vec};

const HEAD: &str = "Windows Registry Editor Version 5.00\r\n\r\n";
fn utf16(text: &str) -> Vec<u8> {
    [0xff, 0xfe].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect()
}
fn units(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
#[test]
fn reading() {
    let text = format!("{HEAD}; Kommentar\r\n[HKEY_CURRENT_USER\\Software\\A]b]\\]\r\n\"T\\\\e\\\"xt\"=\"C:\\\\x ; y\" ; danach\r\n@=\"\"\r\n\"Zahl\"=dword:0000000a\r\n\"Weg\"=-\r\n\
        \"Lang\"=hex(b):01,00,\\\r\n  00,00,00,\\\r\n  00,00,00\r\n\"Liste\"=hex(7):61,00,00,00,00,00\r\n\"Zeilen\"=\"eins\r\nzwei\"\r\n\r\n[-hkey_local_machine\\Software\\B]\r\n\"Nie\"=\"x\"\r\n");
    let sheet = read(&utf16(&text)).unwrap();
    let key = String::from(r"HKEY_CURRENT_USER\Software\A]b]");
    let set = |name: &str, kind, data: Vec<u8>, lines| Change { key: key.clone(), what: What::Value { name: name.into(), kind, data }, lines };
    assert_eq!(sheet.changes, vec![
        Change { key: key.clone(), what: What::Key, lines: 3..4 },
        set("T\\e\"xt", TEXT, units("C:\\x ; y\0"), 4..5), set("", TEXT, vec![0, 0], 5..6), set("Zahl", NUMBER, vec![10, 0, 0, 0], 6..7),
        Change { key: key.clone(), what: What::DropValue { name: "Weg".into() }, lines: 7..8 },
        set("Lang", LONG, vec![1, 0, 0, 0, 0, 0, 0, 0], 8..11), set("Liste", LIST, vec![0x61, 0, 0, 0, 0, 0], 11..12), set("Zeilen", TEXT, units("eins\r\nzwei\0"), 12..14),
        Change { key: r"HKEY_LOCAL_MACHINE\Software\B".into(), what: What::DropKey, lines: 15..16 }]);
    assert_eq!(sheet.troubles, [(16, "Zu dieser Zeile fehlt der Schlüssel darüber.")]);
}
#[test]
fn wrong() {
    assert!(read(b"") == None && read(b"[HKEY_CURRENT_USER\\X]\n") == None && read(b"Windows Registry Editor Version 6.00\n") == None);
    for line in ["[HKEY_NIX\\X]", "[HKLM\\X]", "[HKEY_CURRENT_USER\\X", "[-HKEY_CURRENT_USER]", "[HKEY_CURRENT_USER\\\\X]", "Hallo", "\"a\" \"b\"", "\"a\"=dword:123456789", "\"a\"=dword:xy", "\"a\"=hex:1,zz", "\"a\"=hex(:1",
        "\"a\"=\"b\" c", "\"a\"=\"offen", "\"a\"=\"offen\\", "\"a\"=5", "\"a\"=", "\"a\"=hex:+1", "\"a\"=dword:+1"] {
        let sheet = read(format!("{HEAD}[HKEY_CURRENT_USER\\Y]\n{line}\n").as_bytes()).unwrap();
        assert!(sheet.changes.len() == 1 && sheet.troubles.len() == 1 && sheet.troubles[0].0 == 3, "{line}: {sheet:?}");
    }
    // Irgendwas aus vielen Stücken: nie ein Absturz
    let parts = ["[", "]", "-", "HKEY_CURRENT_USER", "\\", "\"", "=", "hex:", "dword:", "0", ",", "\r\n", "@", ";", "ä", "(2)", " "];
    let mut seed = 7u32;
    for _ in 0..20_000 {
        let mut text = String::from(HEAD);
        for _ in 0..seed % 23 {
            seed = seed.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
            text += parts[(seed >> 16) as usize % parts.len()];
        }
        seed = seed.wrapping_mul(0x0019_660d).wrapping_add(1);
        let sheet = read(text.as_bytes()).unwrap();
        assert!(sheet.changes.iter().all(|change| change.lines.end <= sheet.lines.len() && !change.lines.is_empty()));
    }
}
#[test]
fn old_files() {
    let sheet = read(b"REGEDIT4\n\n[HKEY_CURRENT_USER\\X]\n\"\xe4\"=\"\x80\"\n\"b\"=hex(2):25,e4,00\n").unwrap();
    assert!(sheet.changes[1].what == What::Value { name: "ä".into(), kind: TEXT, data: units("€\0") } && sheet.changes[2].what == What::Value { name: "b".into(), kind: EXPAND, data: units("%ä\0") });
    assert!(read(&[&b"\xef\xbb\xbf"[..], HEAD.as_bytes()].concat()).is_some());
}
#[test]
fn writing() {
    let key = |at: u32| format!("HKEY_CURRENT_USER\\Software\\{at}");
    let value = |at, name: &str, kind, data: Vec<u8>| Change { key: key(at), what: What::Value { name: name.into(), kind, data }, lines: 0..1 };
    let all = vec![Change { key: key(1), what: What::DropKey, lines: 0..1 }, Change { key: key(1), what: What::Key, lines: 0..1 }, value(1, "a\"\\b", TEXT, units("C:\\ \"x\"\0")), value(1, "", TEXT, units("ohne Null")),
        value(1, "n", NUMBER, vec![1, 2, 3, 4]), value(1, "kurz", NUMBER, vec![1]), value(1, "z", TEXT, units("eins\nzwei\0")), Change { key: key(2), what: What::Key, lines: 0..1 }, value(2, "lang", BINARY, (0..200).collect()),
        value(2, "leer", 0, vec![]), value(2, "q", LONG, vec![9; 8]), Change { key: key(2), what: What::DropValue { name: "w".into() }, lines: 0..1 }];
    let text = write(all.iter());
    let sheet = read(&utf16(&text)).unwrap();
    assert!(sheet.troubles.is_empty() && text.lines().all(|line| line.chars().count() <= 82), "{text}");
    let what = |all: &[Change]| all.iter().map(|one| (one.key.clone(), one.what.clone())).collect::<Vec<_>>();
    assert_eq!(what(&sheet.changes), what(&all));
}
#[test]
fn showing() {
    assert_eq!([shown(TEXT, &units("a\0")), shown(NUMBER, &[255, 0, 0, 0]), shown(NUMBER, &[1, 0, 0, 0]), shown(LIST, &units("a\0b\0\0")), shown(BINARY, &[1, 255]), shown(TEXT, &[]), shown(BINARY, &[0; 30])].join("|"),
        format!("a|255 (0xff)|1|a, b|01 ff|leerer Text|{} … 30 Bytes", vec!["00"; 24].join(" ")));
    let told = |line: &str| read(format!("{HEAD}{line}").as_bytes()).unwrap().changes.last().and_then(risk);
    assert_eq!(told("[HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce]\n\"x\"=\"y\""), Some(Risk::Start));
    assert_eq!(told("[HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\X]"), Some(Risk::Services));
    assert_eq!(told("[HKEY_LOCAL_MACHINE\\SOFTWARE\\Policies\\X]\n\"x\"=dword:1"), Some(Risk::Safety));
    assert_eq!(told("[HKEY_CLASSES_ROOT\\.txt]\n@=\"x\""), Some(Risk::Opening));
    assert_eq!(told("[HKEY_CURRENT_USER\\Environment]\n\"Path\"=\"x\""), Some(Risk::Opening));
    assert_eq!(told("[-HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft]"), Some(Risk::Large));
    assert_eq!(told("[HKEY_CURRENT_USER\\Software\\Spiel]\n\"x\"=\"y\""), None);
}

/// Eine kleine Registry: Schlüssel zu Werten. Groß und klein ist hier dasselbe, weil die Tests alles klein schreiben.
#[derive(Clone, Debug, Default, PartialEq)]
struct Little(BTreeMap<String, BTreeMap<String, Data>>);
impl Store for Little {
    fn has(&self, key: &str) -> Result<bool, u32> {
        Ok(self.0.contains_key(key))
    }
    fn value(&self, key: &str, name: &str) -> Result<Option<Data>, u32> {
        Ok(self.0.get(key).and_then(|values| values.get(name)).cloned())
    }
    fn values(&self, key: &str) -> Result<Vec<(String, Data)>, u32> {
        Ok(self.0.get(key).into_iter().flatten().map(|(name, data)| (name.clone(), data.clone())).collect())
    }
    fn keys(&self, key: &str) -> Result<Vec<String>, u32> {
        Ok(self.0.keys().filter_map(|one| one.strip_prefix(key)?.strip_prefix('\\')).filter(|rest| !rest.contains('\\')).map(String::from).collect())
    }
    fn change(&mut self, change: &Change) -> Result<(), u32> {
        let key = &change.key;
        if change.what == What::DropKey {
            self.0.retain(|one, _| one != key && !one.starts_with(&format!("{key}\\")));
        } else if let What::DropValue { name } = &change.what {
            self.0.get_mut(key).map(|values| values.remove(name));
        } else {
            key.match_indices('\\').map(|one| one.0).chain([key.len()]).for_each(|at| _ = self.0.entry(key[..at].into()).or_default());
            if let What::Value { name, kind, data } = &change.what {
                self.0.get_mut(key).unwrap().insert(name.clone(), (*kind, data.clone()));
            }
        }
        Ok(())
    }
}
#[test]
fn depending() {
    let told = |text: &str| bound(&read(format!("{HEAD}{text}").as_bytes()).unwrap().changes);
    assert_eq!(told("[HKEY_CURRENT_USER\\A]\n\"x\"=\"1\"\n[-HKEY_CURRENT_USER\\a]\n[HKEY_CURRENT_USER\\A\\b]\n\"x\"=\"1\"\n[HKEY_CURRENT_USER\\Ab]\n\"x\"=\"1\"\n\"X\"=-\n"), [false, false, true, true, true, false, false, true]);
    assert_eq!(told("[-HKEY_LOCAL_MACHINE\\Software\\Classes\\.x]\n[HKEY_CLASSES_ROOT\\.x]\n@=\"1\"\n[-HKEY_CURRENT_USER\\C]\n"), [false, true, true, false]);
}
#[test]
fn undoing() {
    let mut seed = 5u32;
    let mut next = |count: u32| {
        seed = seed.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
        (seed >> 16) % count
    };
    let mut any = |many: u32| -> Vec<Change> {
        (0..many).map(|_| {
            let mut key = String::from("HKEY_CURRENT_USER\\software");
            for _ in 0..1 + next(3) {
                key += ["\\a", "\\b", "\\ab"][next(3) as usize];
            }
            let name = String::from(["", "x", "y"][next(3) as usize]);
            let what = match next(6) {
                0 => What::Key,
                1 => What::DropKey,
                2 => What::DropValue { name },
                _ => What::Value { name, kind: 1 + next(4), data: vec![next(9) as u8; next(5) as usize] },
            };
            Change { key, what, lines: 0..1 }
        }).collect()
    };
    for _ in 0..3000 {
        let mut store = Little::default();
        store.change(&Change { key: "HKEY_CURRENT_USER\\software".into(), what: What::Key, lines: 0..1 }).unwrap();
        any(8).iter().for_each(|one| store.change(one).unwrap());
        let (before, changes) = (store.clone(), any(6));
        // Der Weg zurück geht durch eine Datei, so wie auf der Platte.
        let back = read(&utf16(&write(undo(&store, &changes).unwrap().iter()))).unwrap();
        assert!(back.troubles.is_empty());
        for one in &changes {
            store.change(one).unwrap();
            assert!(Before::of(&store, one).is_same(&one.what), "{one:?}");
        }
        back.changes.iter().for_each(|one| store.change(one).unwrap());
        assert_eq!(store, before, "{changes:#?}");
    }
    let mut store = Little::default();
    let value = |at: u32| Change { key: "HKEY_CURRENT_USER\\software\\viel".into(), what: What::Value { name: format!("{at}"), kind: 4, data: vec![0; 4] }, lines: 0..1 };
    (0..20_001).for_each(|at| store.change(&value(at)).unwrap());
    assert_eq!(undo(&store, &[Change { key: "HKEY_CURRENT_USER\\software".into(), what: What::DropKey, lines: 0..1 }]), Err(LARGE));
}
