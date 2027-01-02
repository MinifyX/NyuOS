// SPDX-License-Identifier: GPL-2.0-or-later
//! The folder with the shortcuts of everything pinned to the taskbar. Programs look there to see whether they are pinned, Firefox for
//! example. NyuOS only writes it: a shortcut that someone else puts there pins nothing and goes away again.
use super::{files, memory};
use crate::{accounts::User, desktop::pins::{self, State}, fat::{self, File, Request}, scheduler::Mutex, security::Token};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use nt::{access::*, *};
use ordner::link::{self, Link, Property, TEXT};

const FOLDER: &str = r"AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar";
/// PKEY_AppUserModel_ID
const NAME: ([u8; 16], u32) = ([0x55, 0x28, 0x4c, 0x9f, 0x79, 0x9f, 0x39, 0x4b, 0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3], 5);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
/// Is there certainly no such file? A drive that is missing counts as well, but not one that is busy.
fn is_gone(path: &str, who: &Token) -> bool {
    let request = Request { access: FILE_READ_ATTRIBUTES, ..Request::reading() };
    matches!(fat::open_as(&wide(path), Some(who), &request), Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND))
}
fn name_in(link: &Link) -> Option<String> {
    let property = link.properties.iter().find(|one| (one.set, one.number, one.kind) == (NAME.0, NAME.1, TEXT))?;
    Some(String::from_utf16_lossy(&property.value.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect::<Vec<_>>()))
}
/// A shortcut in the folder: its path, what it points to and the AppUserModelID in it
struct Found {
    path: String,
    target: String,
    name: Option<String>,
}
fn found(folder: &str, who: &Token) -> Vec<Found> {
    files::shortcuts(folder, who).into_iter().map(|(path, target, link)| Found { path, target, name: name_in(&link) }).collect()
}
fn delete(path: &str, who: &Token) {
    let request = Request { access: DELETE, share: 7, options: FILE_DELETE_ON_CLOSE, ..Request::reading() };
    let _: Result<File, Status> = fat::open_as(&wide(path), Some(who), &request).map(|opened| opened.0); // Next time then.
}
/// What belongs into the shortcut of this program: what its own in the Start menu says, or only where it is
fn shortcut(path: &str, name: Option<&String>, own: Option<(String, Vec<u8>)>) -> Option<(String, Vec<u8>)> {
    let (folder, file) = path.rsplit_once('\\').unwrap_or(("", path));
    let (title, data) = own.unwrap_or_else(|| (file.rsplit_once('.').map_or(file, |parts| parts.0).into(), Vec::new()));
    let link = link::read(&data, &wide(path));
    // Nothing to add, so it stays as its program made it.
    if link.as_ref().is_some_and(|link| name.is_none() || name_in(link).as_ref() == name) {
        return Some((title, data));
    }
    let mut link = link.unwrap_or_else(|| Link { folder: wide(folder), ..Default::default() });
    link.target = wide(path);
    if let Some(name) = name {
        link.properties.retain(|one| (one.set, one.number) != NAME);
        link.properties.push(Property { set: NAME.0, number: NAME.1, kind: TEXT, value: name.encode_utf16().flat_map(u16::to_le_bytes).collect() });
    }
    Some((title, link::write(&link, &wide(path), false)?))
}

/// Looks which pinned programs still exist, and makes the folder say what the taskbar shows.
pub fn keep(user: &User, who: &Arc<Token>) {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock();
    let Some(State { all, mut shown, names }) = pins::state(user.id) else { return };
    let gone: Vec<String> = all.into_iter().filter(|path| !path.is_empty() && is_gone(path, who)).collect();
    // The console has no file, so it has no shortcut either.
    shown.retain(|path| !path.is_empty() && !gone.contains(path));
    pins::set_gone(user.id, gone);
    let folder = format!(r"{}\{FOLDER}", user.home());
    let mut there = found(&folder, who);
    there.retain(|one| {
        let pinned = shown.iter().any(|path| path.eq_ignore_ascii_case(&one.target));
        if !pinned {
            delete(&one.path, who);
        }
        pinned
    });
    for path in &shown {
        let own = there.iter().find(|one| one.target.eq_ignore_ascii_case(path));
        let name = names.iter().find(|one| one.0.eq_ignore_ascii_case(path)).map(|one| &one.1);
        if own.is_some_and(|own| own.name.is_some() || name.is_none()) {
            continue;
        }
        let Some((title, data)) = shortcut(path, name, files::shortcut_to(path, &super::menus(user), who)) else { continue };
        // Two programs can have the same name.
        let free = |title: &str| !there.iter().any(|one| one.path.eq_ignore_ascii_case(&format!("{folder}\\{title}.lnk")) && !one.target.eq_ignore_ascii_case(path));
        let Some(title) = (1..100).map(|i| if i == 1 { title.clone() } else { format!("{title} ({i})") }).find(|title| free(title)) else { continue };
        let place = own.map_or_else(|| format!("{folder}\\{title}.lnk"), |own| own.path.clone());
        if let Err(status) = memory::write_file(user.home().len() + 1, &folder, place.rsplit('\\').next().unwrap_or(&place), &data, who) {
            crate::println!("{place}: {}", status.text());
            continue;
        }
        there.retain(|one| !one.target.eq_ignore_ascii_case(path));
        there.push(Found { path: place, target: path.clone(), name: name.cloned() });
    }
}

/// The folder follows the taskbar: with the own shortcut of a program, its AppUserModelID, and without what does not belong there
#[cfg(feature = "selftest")]
pub fn test_disk() {
    use crate::desktop::start::SETTINGS;
    let user = crate::accounts::current();
    let who = Arc::new(user.token());
    let folder = format!(r"{}\{FOLDER}", user.home());
    // Nobody has opened anything here yet, so what the Start menu remembers may not be loaded.
    memory::keep(&user, &who);
    assert!(pins::state(user.id).is_some());
    keep(&user, &who);
    let program = crate::desktop::pins::prepare(&[SETTINGS, r"C:\Programme\gibt es nicht.exe"]);
    keep(&user, &who);
    let all = found(&folder, &who);
    assert!(all.len() == 1 && all[0].target.eq_ignore_ascii_case(SETTINGS) && all[0].name.is_none(), "{:?}", all.iter().map(|one| &one.target).collect::<Vec<_>>());
    // It names itself, then that is in there as well.
    crate::desktop::pins::prepare_name(SETTINGS, "Probe.Einstellungen");
    keep(&user, &who);
    let all = found(&folder, &who);
    assert!(all.len() == 1 && all[0].name.as_deref() == Some("Probe.Einstellungen"));
    // A foreign one pins nothing.
    let data = link::write(&Link { target: wide(crate::desktop::start::FILES), ..Default::default() }, &wide(crate::desktop::start::FILES), false).unwrap();
    memory::write_file(user.home().len() + 1, &folder, "Fremd.lnk", &data, &who).unwrap();
    assert!(found(&folder, &who).len() == 2);
    keep(&user, &who);
    assert!(found(&folder, &who).len() == 1);
    program();
    keep(&user, &who);
    assert!(found(&folder, &who).is_empty());
}

/// At least one shortcut in the Start menu, for the folder with all programs. What it returns deletes it.
#[cfg(feature = "selftest")]
pub fn prepare_app() -> impl FnOnce() {
    use crate::desktop::start::SETTINGS;
    let user = crate::accounts::current();
    let who = Arc::new(user.token());
    let folder = super::menus(&user)[1].clone();
    let data = link::write(&Link { target: wide(SETTINGS), ..Default::default() }, &wide(SETTINGS), false).unwrap();
    memory::write_file(user.home().len() + 1, &folder, "Probe angeheftet.lnk", &data, &who).unwrap();
    move || delete(&format!("{folder}\\Probe angeheftet.lnk"), &who)
}
