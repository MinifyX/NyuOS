// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel der Registry als Objekte. Ein Schlüssel ist ein Ordner, der Kernel übersetzt nur seinen Namen und prüft die Rechte daran.
//! Werte lesen und schreiben die Bibliotheken selbst, mit den Rechten des Programms.
use crate::{accounts, agents, fat, security::{Sid, Token}, services};
use alloc::{format, string::String, vec::Vec};
use nt::{registry::{escape, unescape, MACHINE}, Status};

const BACKSLASH: u16 = b'\\' as u16;
const ROOT: &str = r"\REGISTRY";

/// Der Ordner eines Benutzers, `name` ist seine Kennung als Text
fn branch(name: &[u16], who: &Token) -> Option<String> {
    let name = String::from_utf16(name).ok()?.to_ascii_uppercase();
    let (sid, classes) = name.strip_suffix("_CLASSES").map_or((&*name, ""), |sid| (sid, r"\Software\Classes"));
    let home = match sid.strip_prefix("S-1-5-21-0-0-0-") {
        Some(id) => match who.agent() {
            Some(agent) => Some(agent.home()).filter(|_| id.parse() == Ok(agent.user))?,
            None => accounts::find(id.parse().ok()?)?.home(),
        },
        None => {
            let number = if sid == ".DEFAULT" { 18 } else { sid.strip_prefix("S-1-5-")?.parse().ok()? };
            services::homes().find(|home| home.0 == number)?.1.into()
        }
    };
    Some(format!(r"{home}\Registry{classes}"))
}
/// Ordner zu einem Namen wie `\REGISTRY\MACHINE\Software`. Mit `above` beginnt er unter diesem Ordner.
/// Für einen KI-Agenten liegt der Zweig seines Benutzers in seinem eigenen Ordner.
pub fn folder_of(above: Option<Vec<u16>>, name: &[u16], who: &Token) -> Result<Vec<u16>, Status> {
    let is = |part: &[u16], wanted: &str| part.len() == wanted.len() && part.iter().zip(wanted.bytes()).all(|(&c, wanted)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&wanted)));
    // Nur der Anfang entscheidet, ob es ein voller Name ist.
    if above.is_some() == (name.first() == Some(&BACKSLASH)) {
        return Err(Status::OBJECT_PATH_SYNTAX_BAD);
    }
    let mut parts = name.split(|&c| c == BACKSLASH).filter(|part| !part.is_empty());
    let mut path = match above {
        Some(path) => path,
        None => {
            if !parts.next().is_some_and(|part| is(part, &ROOT[1..])) {
                return Err(Status::OBJECT_TYPE_MISMATCH);
            }
            let start = match parts.next() {
                Some(part) if is(part, "MACHINE") => MACHINE.into(),
                Some(part) if is(part, "USER") => match parts.next() {
                    Some(user) => branch(user, who).ok_or(Status::OBJECT_NAME_NOT_FOUND)?,
                    None => return Err(Status::OBJECT_TYPE_MISMATCH), // kein Ordner, siehe `is_users`
                },
                Some(_) => return Err(Status::OBJECT_NAME_NOT_FOUND),
                None => return Err(Status::NOT_SUPPORTED),
            };
            start.encode_utf16().collect()
        }
    };
    for part in parts {
        path.push(BACKSLASH);
        escape(part, |c| path.push(c));
    }
    Ok(path)
}

/// `\REGISTRY\USER` selbst. Dahinter steht kein Ordner, die Zweige der Benutzer liegen verstreut.
pub fn is_users(name: &[u16]) -> bool {
    let mut parts = name.split(|&c| c == BACKSLASH).skip(1).filter(|part| !part.is_empty());
    let mut next = |wanted: &str| parts.next().is_some_and(|part| String::from_utf16_lossy(part).eq_ignore_ascii_case(wanted));
    name.first() == Some(&BACKSLASH) && next(&ROOT[1..]) && next("USER") && parts.next().is_none()
}

/// Ein geöffneter Schlüssel, ohne Ordner ist es `\REGISTRY\USER`
pub struct Key(Option<fat::Folder>);
impl Key {
    pub const USERS: Key = Key(None);
    pub fn new(folder: &fat::File) -> Self {
        Key(Some(folder.folder()))
    }
    pub fn is_users(&self) -> bool {
        self.0.is_none()
    }
    pub fn folder(&self) -> Result<Vec<u16>, Status> {
        let folder = self.0.as_ref().ok_or(Status::NOT_SUPPORTED)?;
        if folder.is_deleted() { Err(Status::KEY_DELETED) } else { Ok(folder.full_path()) }
    }
    /// So nennt ihn Windows. Den Namen behält er auch, wenn er gelöscht ist.
    pub fn name(&self) -> Vec<u16> {
        let Some(folder) = &self.0 else { return format!(r"{ROOT}\USER").encode_utf16().collect() };
        let path = folder.full_path();
        let same = |start: &str| path.len() >= start.len() && path.iter().zip(start.encode_utf16()).all(|(&a, b)| fat::name::upper(a) == fat::name::upper(b))
            && path.get(start.len()).is_none_or(|&c| c == BACKSLASH);
        let (start, name) = if same(MACHINE) { (MACHINE.len(), format!(r"{ROOT}\MACHINE")) } else {
            let homes = services::homes().map(|(number, home)| (Sid::new(5, &[number]), String::from(home))).chain(accounts::homes()).chain(agents::homes());
            let found = homes.map(|(sid, home)| (sid, format!(r"{home}\Registry"))).find(|(_, branch)| same(branch));
            match found {
                Some((sid, branch)) => (branch.encode_utf16().count(), format!(r"{ROOT}\USER\{}", sid.number())),
                None => (path.len(), ROOT.into()),
            }
        };
        let mut name: Vec<u16> = name.encode_utf16().collect();
        for part in path[start..].split(|&c| c == BACKSLASH).skip(1) {
            name.push(BACKSLASH);
            unescape(part, |c| name.push(c));
        }
        name
    }
}
