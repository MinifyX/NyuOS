// SPDX-License-Identifier: GPL-2.0-or-later
//! Die PIN eines Kontos: kurz zu tippen und nur auf diesem PC gültig.
//!
//! Sechs Ziffern sind auf einem kopierten Datenträger schnell durchprobiert. Der Prüfwert liegt deshalb mit dem Schutzschlüssel
//! des Kontos verschlossen in der Datei, und den öffnet nur das Kennwort. Bis zur ersten Anmeldung damit gilt keine PIN.
use crate::{read_hex, scrypt::{hmac, same, scrypt, Work}, Error, Key, LONGEST_PASSWORD};
use alloc::{format, string::String, vec::Vec};

pub const SHORTEST: usize = 4;
/// Kürzer geht, aber wer sie einrichtet, liest vorher, dass davon abzuraten ist.
pub const ADVISED: usize = 6;
/// Ab so vielen verschiedenen Zeichen ist sie nicht mehr leicht zu raten, solange kein Muster darin steckt.
const VARIED: usize = 3;
/// Reihen auf Tastatur und Ziffernblock und was sich sonst fast von selbst tippt. Eine PIN daraus probieren andere zuerst.
const ROWS: [&str; 9] = ["qwertzuiopü", "asdfghjklöä", "yxcvbnm", "qwertyuiop", "zxcvbnm", "147258369", "159357159753", "246810121416", "1357902468"];

#[derive(Clone, PartialEq)]
pub struct Pin {
    salt: [u8; 16],
    /// Beides verschlossen: der Prüfwert, und wie viele Zeichen es sind (+128, wenn nur Ziffern)
    hash: [u8; 32],
    shape: u8,
    work: Work,
}
impl Pin {
    pub fn new(pin: &str, salt: [u8; 16], work: Work, key: &Key) -> Result<Self, Error> {
        check(pin)?;
        let (count, digits) = (pin.chars().count().min(127) as u8, pin.chars().all(|c| c.is_ascii_digit()));
        let mut new = Pin { salt, hash: scrypt(pin.as_bytes(), &salt, work)?[0], shape: count | u8::from(digits) << 7, work };
        new.turn(key);
        Ok(new)
    }
    /// Verschließt und öffnet. Jede PIN hat ihr eigenes Salz, damit auch jede ihren eigenen Strom.
    fn turn(&mut self, key: &Key) {
        let [hash, shape] = [1, 2].map(|part| hmac(key, &[b"NyuOS PIN", &[part], &self.salt]));
        self.hash.iter_mut().zip(hash).for_each(|(byte, pad)| *byte ^= pad);
        self.shape ^= shape[0];
    }
    pub fn fits(&self, pin: &str, key: &Key) -> Result<bool, Error> {
        if pin.len() > LONGEST_PASSWORD {
            return Ok(false);
        }
        let mut open = self.clone();
        open.turn(key);
        Ok(same(&scrypt(pin.as_bytes(), &self.salt, self.work)?[0], &open.hash))
    }
    /// Wie viele Zeichen, und ob es nur Ziffern sind
    pub fn shape(&self, key: &Key) -> (usize, bool) {
        let mut open = self.clone();
        open.turn(key);
        (usize::from(open.shape & 127), open.shape & 128 != 0)
    }
    pub(crate) fn write(&self) -> String {
        let hex = |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        format!("{}:{}:{}:{}:{:02x}", self.work.cost, self.work.lanes, hex(&self.salt), hex(&self.hash), self.shape)
    }
    pub(crate) fn read(text: &str) -> Option<Self> {
        let mut parts = text.split(':');
        let work = Work { cost: parts.next()?.parse().ok()?, lanes: parts.next()?.parse().ok()? };
        let (salt, hash, [shape]) = (read_hex(parts.next()?)?, read_hex(parts.next()?)?, read_hex(parts.next()?)?);
        (work.is_fine() && parts.next().is_none()).then_some(Pin { salt, hash, shape, work })
    }
}

/// Taugt das als PIN?
pub fn check(pin: &str) -> Result<(), Error> {
    if pin.len() > LONGEST_PASSWORD || pin.chars().any(char::is_control) {
        return Err(Error::BadPassword);
    }
    let letters: Vec<char> = pin.chars().flat_map(char::to_lowercase).collect();
    match () {
        _ if pin.chars().count() < SHORTEST => Err(Error::ShortPin),
        _ if is_easy(&letters) => Err(Error::EasyPin),
        _ => Ok(()),
    }
}
fn is_easy(pin: &[char]) -> bool {
    let varied = pin.iter().enumerate().filter(|(at, c)| !pin[..*at].contains(c)).count();
    // 112233 ist nicht besser als 123.
    let mut single = pin.to_vec();
    single.dedup();
    let half = pin.len() / 2;
    let mirrored = pin.iter().eq(pin.iter().rev()) && is_run(&pin[..pin.len() - half]);
    // 123123, auch angefangen wie 1231231
    let repeated = (1..=half).any(|size| pin[size..].iter().zip(pin).all(|(a, b)| a == b));
    // 456123: zwei Stücke, in jedem wird nur gezählt
    let counts = |part: &[char]| [1, -1].iter().any(|by| part.windows(2).all(|two| two[1] as i32 - two[0] as i32 == *by));
    let halves = pin.len() >= ADVISED && pin.len() % 2 == 0 && counts(&pin[..half]) && counts(&pin[half..]);
    varied < VARIED || is_run(&single) || mirrored || repeated || halves
}
/// 2468, 9876, 7890, abcd oder nebeneinander auf der Tastatur, vorwärts oder rückwärts
fn is_run(text: &[char]) -> bool {
    let step = |a: char, b: char| if a.is_ascii_digit() && b.is_ascii_digit() { (b as i32 - a as i32).rem_euclid(10) } else { b as i32 - a as i32 };
    let even = [1, 2, -1, -2, 9, 8].iter().any(|by| text.windows(2).all(|two| step(two[0], two[1]) == *by));
    let on_row = |row: &str| {
        let row: Vec<char> = row.chars().collect();
        row.windows(text.len()).any(|part| part.iter().eq(text) || part.iter().rev().eq(text))
    };
    even || ROWS.iter().any(|row| on_row(row))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    const FAST: Work = Work { cost: 10, lanes: 1 };
    const KEY: Key = [5; 32];

    #[test]
    fn easy_ones() {
        for easy in ["123456", "654321", "000000", "111111", "121212", "123123", "112233", "123321", "246810", "135790", "789012", "987654", "abcdef", "QWERTZ", "qwerty", "asdfgh", "147258", "159357", "aaaaaa",
            "100000", "111222", "aabbcc", "1234567890", "12341234", "1231231", "456789", "456123", "ööööööö", "1234", "4321", "0000", "1212", "2468", "12345", "1221", "7890"] {
            assert_eq!(check(easy), Err(Error::EasyPin), "{easy}");
        }
        for fine in ["482913", "730264", "805172", "nyu-42", "281290", "Katze7", "1492 5", "ä3ö7ü1", "13579x", "4829", "48291", "1256", "ä3ö7ü"] {
            assert_eq!(check(fine), Ok(()), "{fine}");
        }
        assert!(check("") == Err(Error::ShortPin) && check("482") == Err(Error::ShortPin) && check("ä3ö") == Err(Error::ShortPin));
        assert!(check("4829\t3") == Err(Error::BadPassword) && check(&"x7k".repeat(200)) == Err(Error::BadPassword));
        // Von allen sechsstelligen bleiben fast alle übrig, sonst wäre das Raten danach leichter.
        let refused = (0..1_000_000).filter(|pin| check(&format!("{pin:06}")).is_err()).count();
        assert!((1_000..25_000).contains(&refused), "{refused}");
        let refused = (0..10_000).filter(|pin| check(&format!("{pin:04}")).is_err()).count();
        assert!((500..1_000).contains(&refused), "{refused}");
    }
    #[test]
    fn sealed_with_the_key() {
        let pin = Pin::new("482913", [7; 16], FAST, &KEY).unwrap();
        assert!(pin.fits("482913", &KEY).unwrap() && !pin.fits("482914", &KEY).unwrap() && !pin.fits("", &KEY).unwrap() && !pin.fits(&"4".repeat(600), &KEY).unwrap());
        assert_eq!((pin.shape(&KEY), Pin::new("Katze77", [7; 16], FAST, &KEY).unwrap().shape(&KEY)), ((6, true), (7, false)));
        // Ohne den Schlüssel hilft auch die richtige PIN nichts, und in der Datei steht nichts, woran man sie prüfen könnte.
        assert!(!pin.fits("482913", &[6; 32]).unwrap());
        let plain = scrypt(b"482913", &[7; 16], FAST).unwrap()[0];
        assert!(!pin.write().contains(&plain.iter().map(|byte| format!("{byte:02x}")).collect::<String>()));
        assert!(Pin::new("123456", [7; 16], FAST, &KEY).is_err());
    }
    #[test]
    fn in_the_file() {
        let mut accounts = Accounts::default();
        accounts.add("Mia", true, None).unwrap();
        accounts.add("Jonas", false, None).unwrap();
        let pin = || Some(Pin::new("482913", [7; 16], FAST, &KEY).unwrap());
        // Ohne Kennwort läge der Schlüssel offen daneben.
        assert_eq!(accounts.set_pin(1000, pin()), Err(Error::BadPassword));
        accounts.set_secret(1000, Some(Secret::new("geheim", [7; 16], FAST).unwrap()), 5, Some(&KEY)).unwrap();
        accounts.set_pin(1000, pin()).unwrap();
        accounts.proving = true;
        accounts.set_enter(1000, true).unwrap();
        let text = accounts.write();
        let read = Accounts::read(&text).unwrap();
        assert!(read.list == accounts.list && read.proving && read.by_id(1000).unwrap().pin == pin() && read.by_id(1000).unwrap().enter && read.by_id(1001).unwrap().pin.is_none());
        // Ein neues Kennwort behält sie, solange der Schutzschlüssel derselbe bleibt.
        accounts.set_secret(1000, Some(Secret::new("neu", [8; 16], FAST).unwrap()), 6, Some(&KEY)).unwrap();
        assert!(accounts.by_id(1000).unwrap().pin.is_some());
        let mut lost = accounts.clone();
        lost.set_secret(1000, Some(Secret::new("fremd", [9; 16], FAST).unwrap()), 7, None).unwrap();
        assert!(lost.by_id(1000).unwrap().pin.is_none());
        accounts.set_secret(1000, None, 0, Some(&KEY)).unwrap();
        assert!(accounts.by_id(1000).unwrap().pin.is_none() && !accounts.write().contains("PIN "));
        // Kaputte Zeilen. Auch eine PIN zu einem Konto ohne Kennwort hat niemand so gespeichert.
        let line = text.lines().find(|line| line.starts_with("PIN ")).unwrap();
        for bad in ["PIN 1000 ", "PIN 1001 10:1", "PIN 1002 10:1", "PIN 1000 30:1"] {
            assert!(Accounts::read(&text.replace("PIN 1000 10:1", bad)).is_none(), "{bad}");
        }
        assert!(Accounts::read(&format!("{text}{line}\n")).is_none() && Accounts::read(&text.replace(line, &format!("{line}:00"))).is_none() && Accounts::read(&text.replace(line, &line[..line.len() - 1])).is_none());
        assert!(Accounts::read(&text.replace("Bestätigen 1", "Bestätigen 2")).is_none() && Accounts::read(&format!("{text}Bestätigen 1\n")).is_none());
        assert!(Accounts::read(&text.replace("Enter 1000", "Enter 1002")).is_none() && Accounts::read(&format!("{text}Enter 1000\n")).is_none());
    }
}
