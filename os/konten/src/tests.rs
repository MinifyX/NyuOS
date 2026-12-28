// SPDX-License-Identifier: GPL-2.0-or-later
use super::{scrypt::*, *};

const FAST: Work = Work { cost: 10, lanes: 1 };

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
#[test]
fn published_values() {
    // RFC 4231, Fall 2, und RFC 7914, Abschnitte 11 und 12
    assert_eq!(hex(&hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"])), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    let mut out = [0; 64];
    pbkdf2(b"passwd", b"salt", 1, &mut out);
    assert_eq!(hex(&out), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783".to_lowercase());
    pbkdf2(b"Password", b"NaCl", 80000, &mut out);
    assert_eq!(hex(&out), "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56a1d425a1225833549adb841b51c9b3176a272bdebba1d078478f62b397f33c8d");
    let work = Work { cost: 14, lanes: 1 };
    assert_eq!(hex(&scrypt(b"pleaseletmein", b"SodiumChloride", work).unwrap().as_flattened()), "7023bdcb3afd7348461c06cd81fd38ebfda8fbba904f8e3ea9b543f6545da1f2\
        d5432955613f0fcf62d49705242a9af9e61e85dc0d651e40dfcf017b45575887");
}
#[test]
fn names() {
    for good in ["Mia", "Jörg", "Anna Lena", "x", "zwanzig zeichen lang", "a.b", "com", "COM10"] {
        assert_eq!(check_name(good), Ok(()), "{good}");
    }
    for bad in ["", " Mia", "Mia ", "Mia.", ".mia", "a/b", "a\\b", "a:b", "a\nb", "einundzwanzig Zeichen", "system", "ÖFFENTLICH", "con", "Lpt1",
        "M\u{200b}ia", "\u{202e}aiM", "a@b"] {
        assert_eq!(check_name(bad), Err(Error::BadName), "{bad:?}");
    }
}
#[test]
fn accounts() {
    let mut accounts = Accounts::default();
    let secret = Secret::new("geheim", [7; 16], FAST).unwrap().0;
    assert_eq!(accounts.add("Mia", false, Some(secret.clone())), Ok(1000));
    assert!(accounts.by_name("MIA").unwrap().admin, "Das erste Konto ist Administrator");
    assert_eq!(accounts.add("mia", false, None), Err(Error::Taken));
    assert_eq!(accounts.add("Jonas", false, None), Ok(1001));
    assert_eq!(accounts.set_admin(1000, false), Err(Error::LastAdmin));
    assert!(accounts.remove(1000).err() == Some(Error::LastAdmin));
    accounts.set_admin(1001, true).unwrap();
    accounts.rename(1001, "Jon").unwrap();
    // Der Ordner heißt weiter so, also bleibt auch der Name vergeben.
    assert_eq!(accounts.add("jonas", false, None), Err(Error::Taken));
    accounts.rename(1001, "Jonas").unwrap();
    assert_eq!(accounts.rename(1001, "Mia"), Err(Error::Taken));
    accounts.remove(1001).unwrap();
    assert_eq!(accounts.add("Jonas", false, None), Ok(1002), "Eine Nummer kommt nie wieder");
    assert_eq!(accounts.latest().unwrap().id, 1000);
    (accounts.last, accounts.view, accounts.typing) = (1002, View::Names, false);
    let text = accounts.write();
    assert!(!text.contains("geheim"));
    let read = Accounts::read(&text).unwrap();
    assert!(read.list == accounts.list && read.next == 1003 && read.view == View::Names && !read.typing && read.latest().unwrap().id == 1002);
    let old = Accounts::read(&text.replace("1003 1002 2", "1003")).unwrap();
    assert!(old.list == accounts.list && old.view == View::All && old.typing && old.latest().unwrap().id == 1000);
    assert!(["1003 1002 3", "1003 1002 2 0", "1003 x", "1003 "].iter().all(|line| Accounts::read(&text.replace("1003 1002 2", line)).is_none()));
    // Seit wann ein Kennwort gilt, steht dabei. Ohne Kennwort gibt es da nichts zu sagen.
    let mut dated = read.clone();
    dated.set_secret(1000, Some((secret.clone(), Pad([0; 32]))), 134_111, None).unwrap();
    dated.set_secret(1002, None, 5, None).unwrap();
    let text = dated.write();
    let again = Accounts::read(&text).unwrap();
    assert!(again.list == dated.list && again.by_id(1000).unwrap().since == 134_111 && again.by_id(1002).unwrap().since == 0);
    assert!([":134111x", ":", ":134111:1"].iter().all(|end| Accounts::read(&text.replace(":134111", end)).is_none()));
    let mia = read.by_id(1000).unwrap().secret.as_ref().unwrap();
    let fits = |password: &str| mia.open(password).unwrap().is_some();
    assert!(fits("geheim") && !fits("Geheim") && !fits("") && !fits(&"x".repeat(600)));
    assert!(Secret::new("", [0; 16], FAST).is_err() && Secret::new("a\tb", [0; 16], FAST).is_err());
}
#[test]
fn broken_files() {
    let mut accounts = Accounts::default();
    accounts.add("Mia", true, Some(Secret::new("geheim", [7; 16], FAST).unwrap().0)).unwrap();
    accounts.add("Jonas", false, None).unwrap();
    let text = accounts.write();
    // Abgeschnitten geht es nie auf, außer genau nach einer Zeile.
    for end in 0..text.len() {
        assert_eq!(Accounts::read(&text[..end]).is_some(), end > 0 && text[..end].ends_with('\n') && text[..end].lines().count() > 1, "{end}");
    }
    let without = |from: &str, to: &str| {
        assert!(text.contains(from), "{from}");
        Accounts::read(&text.replacen(from, to, 1)).is_none()
    };
    assert!(without("administrator", "benutzer") && without("scrypt:10", "scrypt:30") && without("scrypt:10:1", "scrypt:10:0"));
    assert!(without("1001 ", "1000 ") && without("1001 ", "1002 ") && without("Jonas/", "mia/") && without("Jonas/Jonas", "Jonas/..") && without("scrypt:", ""));
    assert!(without("1002 0 0 1\n", "x\n") && without("1002 0 0 1\n", "1002 0 0 2\n") && without("1002 0 0 1\n", "1002 0 0 1 1\n") && without("Jonas/Jonas", "Jonas"));
    // Zufällige Änderungen dürfen nur ablehnen, nie abstürzen.
    let mut seed = 1u32;
    for _ in 0..20000 {
        let mut bytes = text.clone().into_bytes();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let at = (seed >> 8) as usize % bytes.len();
            bytes[at] = seed as u8;
        }
        if let Some(read) = core::str::from_utf8(&bytes).ok().and_then(Accounts::read) {
            assert!(read.list.iter().any(|account| account.admin) || read.list.is_empty());
        }
    }
}
#[test]
fn guarded_keys() {
    let mut accounts = Accounts::default();
    let key: Key = core::array::from_fn(|at| at as u8 + 100);
    accounts.add("Mia", true, None).unwrap();
    accounts.add("Jonas", false, None).unwrap();
    accounts.machine = Some([9; 32]);
    assert!(accounts.by_id(1000).unwrap().key(None).is_none());
    accounts.set_key(1000, &key, None).unwrap();
    let again = |accounts: &Accounts| Accounts::read(&accounts.write()).unwrap();
    let read = again(&accounts);
    assert!(read.list == accounts.list && read.machine == Some([9; 32]) && read.by_id(1000).unwrap().key(None) == Some(key) && read.by_id(1001).unwrap().key(None).is_none());
    // Mit Kennwort steht er nicht mehr lesbar da, und nur das richtige öffnet ihn.
    accounts.set_secret(1000, Some(Secret::new("geheim", [7; 16], FAST).unwrap()), 5, Some(&key)).unwrap();
    assert!(!accounts.write().contains(&hex(&key)));
    let open = |accounts: &Accounts, password: &str| {
        let mia = again(accounts).by_id(1000).unwrap().clone();
        mia.secret.as_ref().unwrap().open(password).unwrap().and_then(|pad| mia.key(Some(&pad)))
    };
    assert!(open(&accounts, "geheim") == Some(key) && open(&accounts, "anders").is_none() && accounts.by_id(1000).unwrap().key(None) != Some(key));
    // Ein neues Kennwort behält ihn. Setzt es jemand anderes, ist er weg.
    accounts.set_secret(1000, Some(Secret::new("neu", [8; 16], FAST).unwrap()), 6, Some(&key)).unwrap();
    assert!(open(&accounts, "neu") == Some(key) && open(&accounts, "geheim").is_none());
    accounts.set_secret(1000, Some(Secret::new("fremd", [9; 16], FAST).unwrap()), 7, None).unwrap();
    assert!(open(&accounts, "fremd").is_none() && !accounts.write().contains("Schutz 1000"));
    // Kaputte Zeilen
    let text = read.write();
    for (from, to) in [("Schutz 1000 ", "Schutz 1002 "), ("Schutz 0 ", "Schutz 1000 "), ("Schutz 0 09", "Schutz 0 0"), ("Schutz 0 09", "Schutz 0 xx"), ("Schutz 0 ", "Schutz ")] {
        assert!(text.contains(from) && Accounts::read(&text.replace(from, to)).is_none(), "{to}");
    }
}
#[test]
fn brake() {
    let mut brake = Brake::default();
    (0..4).for_each(|_| brake.wrong(100));
    assert_eq!(brake.wait(100), 0);
    let waits: Vec<u64> = (0..9).map(|_| { brake.wrong(100); brake.wait(100) }).collect();
    assert_eq!(waits, [5000, 10000, 20000, 40000, 80000, 160000, 300000, 300000, 300000]);
    assert_eq!(brake.wait(300100), 0);
    brake.right();
    assert_eq!(brake.wait(0), 0);
}
#[test]
#[ignore = "misst nur"]
fn speed() {
    let start = std::time::Instant::now();
    scrypt(b"geheim", &[1; 16], Work::USUAL).unwrap();
    println!("{:?}", start.elapsed());
}
