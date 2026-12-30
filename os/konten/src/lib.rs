// SPDX-License-Identifier: GPL-2.0-or-later
//! Konten: Namen, Kennwörter, wer Administrator ist, und die Datei, in der das steht.
//!
//! Kennt weder Kernel noch Uhr noch Zufall, das kommt von außen. So laufen die Tests auf jedem Rechner. Kennwörter
//! stehen nur als scrypt-Wert mit eigenem Salz in der Datei. Der Schlüssel, mit dem Programme ihre Daten schützen, liegt mit dem
//! Kennwort verschlossen daneben.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod geheim;
pub mod pin;
pub mod scrypt;
#[cfg(test)]
mod tests;

use alloc::{format, string::String, vec::Vec};
use scrypt::{same, scrypt, Work};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Leer, zu lang oder mit Zeichen, die in Ordnernamen nicht gehen
    BadName,
    Taken,
    Unknown,
    /// Einer muss Administrator bleiben.
    LastAdmin,
    TooMany,
    BadPassword,
    ShortPin,
    /// 123456 und Ähnliches
    EasyPin,
    Memory,
}

pub const LONGEST_NAME: usize = 20;
/// In Bytes. Länger bringt nichts und hält nur auf.
pub const LONGEST_PASSWORD: usize = 512;
pub const MOST: usize = 64;
/// Die Nummern beginnen wie bei Windows.
pub const FIRST: u32 = 1000;
const HEAD: &str = "NyuOS Konten 1";
/// So beginnen die Zeilen mit den Schutzschlüsseln. Früher gab es keine.
const GUARD: &str = "Schutz ";
/// Und so die mit den PINs, siehe `pin`, und wenn Administratoren mehr als einen Klick brauchen
const PIN: &str = "PIN ";
const PROVING: &str = "Bestätigen 1";
/// Wer nach seiner PIN lieber noch die Eingabetaste drückt
const ENTER: &str = "Enter ";

#[derive(Clone, PartialEq)]
pub struct Secret {
    salt: [u8; 16],
    hash: [u8; 32],
    work: Work,
}
impl Secret {
    /// Dazu das, was den Schutzschlüssel des Kontos öffnet
    pub fn new(password: &str, salt: [u8; 16], work: Work) -> Result<(Self, Pad), Error> {
        if password.is_empty() || password.len() > LONGEST_PASSWORD || password.chars().any(char::is_control) {
            return Err(Error::BadPassword);
        }
        let [hash, pad] = scrypt(password.as_bytes(), &salt, work)?;
        Ok((Secret { salt, hash, work }, Pad(pad)))
    }
    /// `None`: Das Kennwort ist falsch.
    pub fn open(&self, password: &str) -> Result<Option<Pad>, Error> {
        if password.len() > LONGEST_PASSWORD {
            return Ok(None);
        }
        let [hash, pad] = scrypt(password.as_bytes(), &self.salt, self.work)?;
        Ok(same(&hash, &self.hash).then_some(Pad(pad)))
    }
}
/// Was außer dem Kennwort noch aus dem Kennwort folgt. Jedes hat ein eigenes Salz, verschließt also nur einen einzigen Schlüssel.
pub struct Pad([u8; 32]);
/// Damit schützen Programme ihre Daten (`CryptProtectData`). Er bleibt, wenn sich das Kennwort ändert.
pub type Key = [u8; 32];

/// Verschließt und öffnet. Ohne Kennwort steht der Schlüssel so in der Datei, wie er ist.
fn turn(key: &Key, pad: Option<&Pad>) -> Key {
    core::array::from_fn(|at| key[at] ^ pad.map_or(0, |pad| pad.0[at]))
}

#[derive(Clone, PartialEq)]
pub struct Account {
    /// Letzter Teil der Kennung (SID). Wird nie neu vergeben, sonst erbt jemand fremde Dateien.
    pub id: u32,
    pub name: String,
    /// Name des Ordners unter `C:\Benutzer`. Bleibt, wenn das Konto anders heißt.
    pub folder: String,
    pub admin: bool,
    /// `None`: Anmelden geht ohne Kennwort.
    pub secret: Option<Secret>,
    /// Seit wann es gilt, in der Zeit des Aufrufers. 0 = steht nicht fest
    pub since: u64,
    /// Der Schutzschlüssel, mit dem Kennwort verschlossen. `None`: Es gibt noch keinen, oder jemand anderes hat das Kennwort neu gesetzt.
    guard: Option<Key>,
    pub pin: Option<pin::Pin>,
    /// Nach der PIN kommt noch die Eingabetaste. Sonst geht es mit der letzten Ziffer auf.
    pub enter: bool,
}
impl Account {
    pub fn key(&self, pad: Option<&Pad>) -> Option<Key> {
        self.guard.as_ref().map(|guard| turn(guard, pad))
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}
/// Gilt auch als Ordnername. Namen, die Gruppen oder dem System gehören, sind nicht zu haben.
pub fn check_name(name: &str) -> Result<(), Error> {
    const RESERVED: [&str; 13] = ["System", "Administratoren", "Benutzer", "Jeder", "Gast", "Öffentlich", "Public", "Default",
        "Administrator", "CON", "PRN", "AUX", "NUL"];
    let port = name.len() == 4 && name.get(..3).is_some_and(|start| same_name(start, "COM") || same_name(start, "LPT"))
        && name.ends_with(|c: char| c.is_ascii_digit());
    let odd = |c: char| c.is_control() || "\"/\\[]:;|=,+*?<>@%".contains(c)
        // Unsichtbares und Zeichen, die die Richtung ändern: Damit sähen zwei Namen gleich aus.
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fffd}');
    let fine = !name.is_empty() && name.encode_utf16().count() <= LONGEST_NAME && name.trim() == name && !name.starts_with('.')
        && !name.ends_with('.') && !name.contains(odd) && !port && !RESERVED.iter().any(|reserved| same_name(name, reserved));
    if fine { Ok(()) } else { Err(Error::BadName) }
}

/// Was das Anmeldebild verrät
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Alle Benutzer
    All = 0,
    /// Nur, wer zuletzt da war
    Last = 1,
    /// Niemanden, auch der Name wird eingetippt.
    Names = 2,
}
impl View {
    pub fn from(number: u32) -> Option<Self> {
        [View::All, View::Last, View::Names].into_iter().find(|&view| view as u32 == number)
    }
}

#[derive(Clone)]
pub struct Accounts {
    list: Vec<Account>,
    next: u32,
    /// Hat sich zuletzt angemeldet. Das Konto kann es inzwischen nicht mehr geben.
    pub last: u32,
    pub view: View,
    /// Ist der Hersteller unbekannt, muss „Ja“ eintippen, wer einem Programm Administratorrechte gibt.
    pub typing: bool,
    /// Ein Administrator bestätigt mit PIN oder Kennwort und nicht nur mit einem Klick.
    pub proving: bool,
    /// Schutzschlüssel des Rechners, für Dienste und für alles, was jeder hier öffnen darf
    pub machine: Option<Key>,
}
impl Default for Accounts {
    fn default() -> Self {
        Accounts { list: Vec::new(), next: FIRST, last: 0, view: View::All, typing: true, proving: false, machine: None }
    }
}
impl Accounts {
    pub fn all(&self) -> &[Account] {
        &self.list
    }
    pub fn by_id(&self, id: u32) -> Option<&Account> {
        self.list.iter().find(|account| account.id == id)
    }
    /// Wer sich zuletzt angemeldet hat, sonst das erste
    pub fn latest(&self) -> Option<&Account> {
        self.by_id(self.last).or(self.list.first())
    }
    pub fn by_name(&self, name: &str) -> Option<&Account> {
        self.list.iter().find(|account| same_name(&account.name, name))
    }
    fn free(&self, name: &str, but: Option<u32>) -> Result<(), Error> {
        check_name(name)?;
        let taken = self.list.iter().any(|other| Some(other.id) != but && (same_name(&other.name, name) || same_name(&other.folder, name)));
        if taken { Err(Error::Taken) } else { Ok(()) }
    }
    /// Das erste Konto ist immer Administrator.
    pub fn add(&mut self, name: &str, admin: bool, secret: Option<Secret>) -> Result<u32, Error> {
        self.free(name, None)?;
        if self.list.len() >= MOST {
            return Err(Error::TooMany);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(Error::TooMany)?;
        self.list.push(Account { id, name: name.into(), folder: name.into(), admin: admin || self.list.is_empty(), secret, since: 0, guard: None, pin: None, enter: false });
        Ok(id)
    }
    fn change(&mut self, id: u32) -> Result<&mut Account, Error> {
        self.list.iter_mut().find(|account| account.id == id).ok_or(Error::Unknown)
    }
    fn is_last_admin(&self, id: u32) -> bool {
        self.by_id(id).is_some_and(|account| account.admin) && self.list.iter().filter(|account| account.admin).count() == 1
    }
    pub fn rename(&mut self, id: u32, name: &str) -> Result<(), Error> {
        self.free(name, Some(id))?;
        self.change(id)?.name = name.into();
        Ok(())
    }
    pub fn set_admin(&mut self, id: u32, admin: bool) -> Result<(), Error> {
        if !admin && self.is_last_admin(id) {
            return Err(Error::LastAdmin);
        }
        self.change(id)?.admin = admin;
        Ok(())
    }
    /// Der Schutzschlüssel gilt nur weiter, wenn er mitkommt. Verschlossen mit dem alten Kennwort könnte ihn niemand mehr öffnen.
    pub fn set_secret(&mut self, id: u32, secret: Option<(Secret, Pad)>, since: u64, key: Option<&Key>) -> Result<(), Error> {
        let account = self.change(id)?;
        account.guard = key.map(|key| turn(key, secret.as_ref().map(|secret| &secret.1)));
        account.pin = account.pin.take().filter(|_| key.is_some() && secret.is_some());
        (account.since, account.secret) = (if secret.is_some() { since } else { 0 }, secret.map(|secret| secret.0));
        Ok(())
    }
    pub fn set_key(&mut self, id: u32, key: &Key, pad: Option<&Pad>) -> Result<(), Error> {
        self.change(id)?.guard = Some(turn(key, pad));
        Ok(())
    }
    /// Nur neben einem Kennwort. Ohne läge der Schlüssel, der die PIN verschließt, offen in derselben Datei.
    pub fn set_pin(&mut self, id: u32, pin: Option<pin::Pin>) -> Result<(), Error> {
        let account = self.change(id)?;
        if pin.is_some() && account.secret.is_none() {
            return Err(Error::BadPassword);
        }
        account.pin = pin;
        Ok(())
    }
    pub fn set_enter(&mut self, id: u32, enter: bool) -> Result<(), Error> {
        self.change(id)?.enter = enter;
        Ok(())
    }
    pub fn remove(&mut self, id: u32) -> Result<Account, Error> {
        if self.is_last_admin(id) {
            return Err(Error::LastAdmin);
        }
        let at = self.list.iter().position(|account| account.id == id).ok_or(Error::Unknown)?;
        Ok(self.list.remove(at))
    }

    pub fn write(&self) -> String {
        let hex = |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        let mut out = format!("{HEAD}\n{} {} {} {}\n", self.next, self.last, self.view as u32, u32::from(self.typing));
        for account in &self.list {
            let kind = if account.admin { "administrator" } else { "benutzer" };
            let secret = account.secret.as_ref().map_or("-".into(), |secret| {
                let since = if account.since == 0 { String::new() } else { format!(":{}", account.since) };
                format!("scrypt:{}:{}:{}:{}{since}", secret.work.cost, secret.work.lanes, hex(&secret.salt), hex(&secret.hash))
            });
            // Schrägstriche gibt es in Namen nicht.
            out += &format!("{} {kind} {secret} {}/{}\n", account.id, account.name, account.folder);
        }
        // Nummer 0 ist der Rechner.
        let guards = self.list.iter().map(|account| (account.id, account.guard));
        for (id, key) in [(0, self.machine)].into_iter().chain(guards).filter_map(|(id, key)| Some((id, key?))) {
            out += &format!("{GUARD}{id} {}\n", hex(&key));
        }
        for (id, pin) in self.list.iter().filter_map(|account| Some((account.id, account.pin.as_ref()?))) {
            out += &format!("{PIN}{id} {}\n", pin.write());
        }
        for account in self.list.iter().filter(|account| account.enter) {
            out += &format!("{ENTER}{}\n", account.id);
        }
        if self.proving {
            out += PROVING;
            out.push('\n');
        }
        out
    }
    /// `None`, wenn etwas nicht stimmt. Eine halbe Liste wäre gefährlich: Fehlt der Administrator, kommt niemand mehr hinein,
    /// und ein verlorenes Kennwort darf kein Konto öffnen.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.strip_suffix('\n')?.split('\n');
        if lines.next()? != HEAD {
            return None;
        }
        // Früher stand hier nur die nächste Nummer.
        let mut numbers = lines.next()?.split(' ').map(str::parse::<u32>);
        let next = numbers.next()?.ok()?;
        let last = numbers.next().unwrap_or(Ok(0)).ok()?;
        let view = View::from(numbers.next().unwrap_or(Ok(0)).ok()?)?;
        let typing = match numbers.next() {
            None | Some(Ok(1)) => true,
            Some(Ok(0)) => false,
            _ => return None,
        };
        if numbers.next().is_some() {
            return None;
        }
        let mut accounts = Accounts { list: Vec::new(), next, last, view, typing, proving: false, machine: None };
        for line in lines {
            if let Some((id, key)) = line.strip_prefix(GUARD).and_then(|rest| rest.split_once(' ')) {
                let (id, key) = (id.parse().ok()?, read_hex(key)?);
                let place = if id == 0 { &mut accounts.machine } else { &mut accounts.change(id).ok()?.guard };
                if place.replace(key).is_some() {
                    return None;
                }
                continue;
            }
            if let Some((id, pin)) = line.strip_prefix(PIN).and_then(|rest| rest.split_once(' ')) {
                let account = accounts.change(id.parse().ok()?).ok()?;
                if account.secret.is_none() || account.pin.replace(pin::Pin::read(pin)?).is_some() {
                    return None;
                }
                continue;
            }
            if let Some(id) = line.strip_prefix(ENTER) {
                if core::mem::replace(&mut accounts.change(id.parse().ok()?).ok()?.enter, true) {
                    return None;
                }
                continue;
            }
            if line == PROVING && !accounts.proving {
                accounts.proving = true;
                continue;
            }
            let mut parts = line.splitn(4, ' ');
            let id = parts.next()?.parse().ok()?;
            let admin = match parts.next()? {
                "administrator" => true,
                "benutzer" => false,
                _ => return None,
            };
            let (secret, since) = match parts.next()? {
                "-" => (None, 0),
                secret => read_secret(secret).map(|(secret, since)| (Some(secret), since))?,
            };
            let (name, folder) = parts.next()?.split_once('/')?;
            check_name(folder).ok()?;
            accounts.free(name, None).ok()?;
            accounts.free(folder, None).ok()?;
            if id < FIRST || id >= accounts.next || accounts.by_id(id).is_some() || accounts.list.len() >= MOST {
                return None;
            }
            accounts.list.push(Account { id, name: name.into(), folder: folder.into(), admin, secret, since, guard: None, pin: None, enter: false });
        }
        (accounts.list.is_empty() || accounts.list.iter().any(|account| account.admin)).then_some(accounts)
    }
}
/// Das Kennwort, und seit wann es gilt. Das stand früher nicht dabei.
fn read_secret(text: &str) -> Option<(Secret, u64)> {
    let mut parts = text.strip_prefix("scrypt:")?.split(':');
    let work = Work { cost: parts.next()?.parse().ok()?, lanes: parts.next()?.parse().ok()? };
    let (salt, hash) = (read_hex(parts.next()?)?, read_hex(parts.next()?)?);
    let since = parts.next().map_or(Ok(0), str::parse).ok()?;
    (work.is_fine() && parts.next().is_none()).then_some((Secret { salt, hash, work }, since))
}
fn read_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    let digit = |at: usize| char::from(digits[at]).to_digit(16).map(|digit| digit as u8);
    let mut out = [0; N];
    if digits.len() != 2 * N {
        return None;
    }
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = digit(2 * i)? << 4 | digit(2 * i + 1)?;
    }
    Some(out)
}

/// Bremst Durchprobieren. Sperrt nie ganz, sonst könnte jeder ein fremdes Konto aussperren.
#[derive(Clone, Copy, Default)]
pub struct Brake {
    wrong: u32,
    /// In Millisekunden seit dem Start
    until: u64,
}
impl Brake {
    /// So lange muss man noch warten.
    pub fn wait(&self, now: u64) -> u64 {
        self.until.saturating_sub(now)
    }
    /// Vier Fehler sind frei, danach 5 Sekunden, und es verdoppelt sich bis zu 5 Minuten.
    pub fn wrong(&mut self, now: u64) {
        self.wrong = self.wrong.saturating_add(1);
        if self.wrong > 4 {
            self.until = now.saturating_add((5_000u64 << (self.wrong - 5).min(6)).min(300_000));
        }
    }
    pub fn right(&mut self) {
        *self = Self::default();
    }
}
