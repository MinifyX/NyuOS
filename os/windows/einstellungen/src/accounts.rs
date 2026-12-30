// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Konten dieses PCs. Entschieden wird im Kernel, hier stehen nur Wünsche.
use alloc::{format, string::String, vec, vec::Vec};
use client::ntdll::*;
use nt::{account::FACE_PIXELS, Status};

#[derive(Clone, PartialEq)]
pub struct Account {
    pub id: u32,
    pub admin: bool,
    pub secret: bool,
    /// Für dieses läuft das Programm.
    pub own: bool,
    pub name: String,
    pub folder: String,
    /// Tag, an dem das Kennwort zuletzt geändert wurde, wenn er feststeht
    pub since: Option<String>,
}
#[derive(Clone, PartialEq, Default)]
pub struct Accounts {
    /// Das eigene steht vorn.
    pub list: Vec<Account>,
    /// Was das Anmeldebild zeigt, siehe `ACCOUNT_VIEW`
    pub view: u32,
    /// Muss „Ja“ eintippen, wer einem unbekannten Programm Administratorrechte gibt? Siehe `ACCOUNT_TYPING`.
    pub typing: bool,
    /// Gibt ein Administrator Rechte nur mit PIN oder Kennwort? Siehe `ACCOUNT_PROVING`.
    pub proving: bool,
    /// Die eigene PIN: wie lang sie ist, und ob es nur Ziffern sind
    pub pin: Option<(u32, bool)>,
    /// Nach ihr kommt noch die Eingabetaste, siehe `ACCOUNT_ENTER`.
    pub enter: bool,
}
impl Accounts {
    pub fn read() -> Self {
        let (mut text, mut needed) = (vec![0u8; 1024], 0);
        // Zwischendurch kann eins dazukommen.
        while unsafe { NyuQueryAccounts(text.as_mut_ptr(), text.len() as u32, &mut needed) } == Status::BUFFER_TOO_SMALL {
            text.resize(needed as usize + 256, 0);
        }
        let text = core::str::from_utf8(&text[..(needed as usize).min(text.len())]).unwrap_or_default();
        let mut new = Accounts::default();
        for line in text.lines() {
            if let Some(view) = line.strip_prefix("Anmeldebild ") {
                new.view = view.parse().unwrap_or(0);
            } else if let Some(typing) = line.strip_prefix("Eintippen ") {
                new.typing = typing != "0";
            } else if let Some(proving) = line.strip_prefix("Bestätigen ") {
                new.proving = proving != "0";
            } else if let Some(pin) = line.strip_prefix("PIN ") {
                let mut parts = pin.split(' ').skip(1);
                new.pin = parts.next().and_then(|count| count.parse().ok()).zip(parts.next().map(|digits| digits == "1"));
                new.enter = parts.next() == Some("1");
            } else if let Some((id, since)) = line.strip_prefix("Kennwort ").and_then(|rest| rest.split_once(' ')) {
                let account = new.list.iter_mut().find(|account| id.parse() == Ok(account.id));
                account.into_iter().for_each(|account| account.since = Some(since.into()));
            } else if let Some(account) = parse(line) {
                new.list.push(account);
            }
        }
        new.list.sort_by_key(|account| !account.own);
        new
    }
    pub fn own(&self) -> Option<&Account> {
        self.list.first().filter(|account| account.own)
    }
    pub fn admin(&self) -> bool {
        self.own().is_some_and(|account| account.admin)
    }
}
fn parse(line: &str) -> Option<Account> {
    let mut parts = line.splitn(5, ' ');
    let id = parts.next()?.parse().ok()?;
    let [admin, secret, own] = [parts.next()?, parts.next()?, parts.next()?].map(|part| part == "1");
    let (name, folder) = parts.next()?.split_once('/')?;
    Some(Account { id, admin, secret, own, name: name.into(), folder: folder.into(), since: None })
}
/// Das Bild eines Kontos aus dem Kernel, `FACE_SIDE` im Quadrat
pub fn face(id: u32) -> Option<Vec<u32>> {
    let mut pixels = vec![0u32; FACE_PIXELS];
    (unsafe { NyuQueryFace(id, pixels.as_mut_ptr()) } == Status::SUCCESS).then_some(pixels)
}
/// Setzt oder entfernt es. Fehler wie bei `change`
pub fn set_face(id: u32, pixels: Option<&[u32]>) -> Result<(), String> {
    if pixels.is_some_and(|pixels| pixels.len() != FACE_PIXELS) {
        return Err("Das Bild hat die falsche Größe.".into());
    }
    match unsafe { NyuSetFace(id, pixels.map_or(core::ptr::null(), <[u32]>::as_ptr)) } {
        Status::SUCCESS => Ok(()),
        Status::CANCELLED => Err(String::new()),
        Status::ACCESS_DENIED => Err("Das darf nur ein Administrator.".into()),
        status => Err(format!("Das ging nicht: {}.", status.text())),
    }
}
/// Ändert etwas. Der Fehler ist schon ein ganzer Satz, und leer, wenn der Benutzer selbst nein gesagt hat. Was nur ein Administrator
/// darf, bestätigt vorher jemand auf der Karte des Kernels, so lange dauert der Aufruf.
pub fn change(action: u32, id: u32, text: &str) -> Result<(), String> {
    let status = unsafe { NyuChangeAccount(action, id, text.as_ptr(), text.len() as u64) };
    Err(match status {
        Status::SUCCESS => return Ok(()),
        Status::INVALID_ACCOUNT_NAME => r#"Dieser Name geht nicht. Er darf 20 Zeichen lang sein und keins von " / \ [ ] : ; | = , + * ? < > @ % enthalten."#.into(),
        Status::USER_EXISTS => "Ein Konto oder einen Ordner mit diesem Namen gibt es schon.".into(),
        Status::WRONG_PASSWORD => "Das bisherige Kennwort stimmt nicht.".into(),
        Status::ACCOUNT_LOCKED_OUT => "Das waren zu viele Versuche. Warte kurz und probiere es noch einmal.".into(),
        Status::PASSWORD_RESTRICTION => "Dieses Kennwort ist zu lang.".into(),
        Status::LAST_ADMIN => "Ein Administrator muss bleiben, sonst kann niemand mehr etwas am System ändern.".into(),
        Status::CANCELLED => String::new(),
        Status::ACCESS_DENIED => "Das darf nur ein Administrator.".into(),
        status => format!("Das ging nicht: {}.", status.text()),
    })
}
