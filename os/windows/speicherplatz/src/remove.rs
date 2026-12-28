// SPDX-License-Identifier: GPL-2.0-or-later
//! Was mit dem Gewählten geschieht: in „Dateien“ zeigen oder nach einer Rückfrage löschen. Beides macht „Dateien“.
use crate::{disk::{self, launch, thread, MANAGER}, *};
use alloc::boxed::Box;
use ordner::Path;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}
/// Gelöscht, dabei stehen das Ergebnis und der Pfad.
pub const DONE: u32 = 0x8004;

/// Zeigt eine Datei oder einen Ordner in „Dateien“. Was nur zusammen dasteht, zeigt seinen Ordner.
pub unsafe fn show(window: u64, id: Id) {
    let Some(app) = app(window) else { return };
    let path = text(&app.tree.lock().path(id.node));
    // Hinter `C:\` wäre ein Anführungszeichen keins mehr.
    let line = if path.ends_with('\\') { path } else if id.part == Part::One { format!("/zeigen \"{path}\"") } else { format!("\"{path}\"") };
    if !disk::open(MANAGER, &line) {
        tell(window, "„Dateien“ ließ sich nicht öffnen.");
    }
}
pub fn can(app: &App, id: Id) -> bool {
    id.part == Part::One && erasable(&text(&app.tree.lock().path(id.node)))
}
/// Gefragt wird nach dem, was beim Klick gewählt war. Beim Zählen kann es sich verschieben.
pub unsafe fn ask(window: u64) {
    let Some(app) = app(window) else { return };
    let Some(id) = app.view.selected.filter(|&id| can(app, id)) else { return };
    let (name, path, size) = { let tree = app.tree.lock(); (page::name(&tree, id.node), tree.path(id.node), tree.size(id.node)) };
    let question = format!("„{name}“ mit {} endgültig löschen?\n\nEs kommt nicht in den Papierkorb und lässt sich nicht zurückholen.", page::amount(size));
    // MB_YESNO, MB_ICONWARNING, MB_DEFBUTTON2
    if MessageBoxW(window, wide(&question).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6 {
        thread(work, (window, format!("/auftrag loeschen \"{}\"", text(&path)), path));
    }
}
/// Löscht über „Dateien“, das räumt auch halb Gelöschtes richtig auf, und meldet sich dann.
unsafe extern "system" fn work(argument: u64) -> u32 {
    let (window, line, path) = *Box::from_raw(argument as *mut (u64, String, Path));
    let mut code = 1;
    if let Some(process) = launch(MANAGER, &line) {
        WaitForSingleObject(process, u32::MAX);
        GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
    }
    let path = Box::into_raw(Box::new(path));
    if PostMessageW(window, DONE, code.into(), path as i64) == 0 {
        drop(Box::from_raw(path));
    }
    0
}
/// `path` ist weg, oder ein Teil davon.
pub unsafe fn done(window: u64, code: u32, path: Path) {
    let Some(app) = app(window) else { return };
    let node = if code == 0 && !app.counting { app.tree.lock().find(&path) } else { None };
    if let Some(node) = node {
        app.tree.lock().remove(node);
        let letter = app.drive().map(|drive| drive.letter);
        app.drives = disk::drives();
        app.chosen = app.drives.iter().position(|drive| Some(drive.letter) == letter).unwrap_or(0);
        app.refresh();
        update(window);
    } else {
        recount(window);
    }
    tell(window, match code {
        0 => return,
        5 => "Dafür fehlen die Rechte. In „Dateien“ geht es als Administrator.",
        32 | 33 => "Etwas davon ist noch geöffnet. Der Rest ist gelöscht.",
        2 | 3 => "Das gibt es nicht mehr.",
        _ => "Das ließ sich nicht ganz löschen.",
    });
}
/// Löschen lässt sich hier nur, was jemand selbst hineingelegt hat: nichts vom System, kein Programm und keinen der festen Ordner.
pub fn erasable(path: &str) -> bool {
    let parts: Vec<String> = path.split('\\').skip(1).map(str::to_lowercase).collect();
    let first = parts.first().map_or("", |part| &part[..]);
    match first {
        "" | "windows" | "programme" | "program files" | "programme (x86)" | "program files (x86)" | "programdata" | "$recycle.bin" => false,
        "benutzer" | "users" => match parts.get(2).map(|part| &part[..]) {
            None | Some("registry") => false,
            Some("appdata") => parts.len() > 4,
            Some("desktop" | "schreibtisch" | "dokumente" | "documents" | "downloads" | "bilder" | "pictures" | "musik" | "music" | "videos") => parts.len() > 3,
            Some(_) => true,
        },
        _ => true,
    }
}
