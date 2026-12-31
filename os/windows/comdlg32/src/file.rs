// SPDX-License-Identifier: GPL-2.0-or-later
//! Datei zum Öffnen oder Speichern auswählen
//!
//! Vorlagen und Rückrufe des Programms (OFN_ENABLETEMPLATE, OFN_ENABLEHOOK) benutzt der Dialog
//! nicht, und er wählt immer nur eine Datei.
use crate::{chars::*, object::{self, Kind, Object, FIRST}, view::{self, Item, View}, *};
use alloc::{format, string::String, vec::Vec};
use base::text::{from_utf16, slice};
use client::{kernel32::*, Found, NO_HANDLE};
use gui::{template::*, *};

pub const OVERWRITE: u32 = 2;
pub const MUST_EXIST: u32 = 0x1000;
const NO_TEST: u32 = 0x1_0000;

/// OPENFILENAME
#[repr(C)]
pub struct Request<T> {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    filter: *const T,
    custom_filter: *mut T,
    custom_size: u32,
    filter_index: u32,
    file: *mut T,
    file_size: u32,
    title: *mut T,
    title_size: u32,
    folder: *const T,
    caption: *const T,
    flags: u32,
    file_offset: u16,
    extension_offset: u16,
    extension: *const T,
}

pub struct Files {
    pub save: bool,
    pub flags: u32,
    /// Einen Ordner statt einer Datei
    pub pick: bool,
    /// Gehört der Dialog zu einem COM-Objekt, erfährt es alles, was passiert. Sonst 0.
    pub object: *mut Object,
    /// Ohne `\` am Ende, außer ganz oben
    pub folder: Vec<u16>,
    pub name: Vec<u16>,
    /// Name und Muster wie `*.txt;*.log`
    pub filters: Vec<[Vec<u16>; 2]>,
    pub filter: usize,
    /// Vom Benutzer eingegebenes Muster
    pattern: Option<Vec<u16>>,
    pub extension: Vec<u16>,
    pub result: Vec<u16>,
    pub view: View,
}
impl Files {
    pub fn new(save: bool) -> Self {
        Files { save, flags: 0, pick: false, object: core::ptr::null_mut(), folder: Vec::new(), name: Vec::new(),
            filters: Vec::new(), filter: 0, pattern: None, extension: Vec::new(), result: Vec::new(), view: View::default() }
    }
}
/// Zeigt den Weg und lässt sich anklicken, sein Text ist der ganze Pfad.
pub const FOLDER: i32 = 10;
pub const UP: i32 = 11;
pub const LIST_BOX: i32 = 12;
pub const NAME: i32 = 13;
pub const FILTER: i32 = 14;
/// Beschriftung neben dem Namen
pub const LABEL: i32 = 15;
pub const SLASH: u16 = b'\\' as u16;

fn lower(text: &[u16]) -> Vec<char> {
    from_utf16(text).flat_map(char::to_lowercase).collect()
}
/// Passt der Name zum Muster? `*` steht für beliebig viele Zeichen, `?` für eines.
fn fits(name: &[char], pattern: &[char]) -> bool {
    // Letzter Stern im Muster und bis wohin er bisher reicht
    let (mut n, mut p, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(&c) if c == '?' || c == name[n] => (n, p) = (n + 1, p + 1),
            _ => {
                let Some((at, reached)) = star else { return false };
                star = Some((at, reached + 1));
                (n, p) = (reached + 1, at + 1);
            }
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}
fn fits_any(name: &[u16], patterns: &[u16]) -> bool {
    let name = lower(name);
    patterns.split(|&c| c == b';'.into()).any(|pattern| {
        let pattern = lower(pattern);
        let pattern = String::from_iter(pattern);
        // *.* meint alle Dateien, auch ohne Punkt.
        matches!(pattern.trim(), "*.*" | "") || fits(&name, &pattern.trim().chars().collect::<Vec<_>>())
    })
}
pub fn with_zero(text: &[u16]) -> Vec<u16> {
    text.iter().copied().chain([0]).collect()
}
pub fn join(folder: &[u16], name: &[u16]) -> Vec<u16> {
    let mut path = folder.to_vec();
    if path.last() != Some(&SLASH) {
        path.push(SLASH);
    }
    path.extend(name);
    path
}
unsafe fn attributes(path: &[u16]) -> Option<u32> {
    Some(GetFileAttributesW(with_zero(path).as_ptr())).filter(|&a| a != u32::MAX)
}
pub unsafe fn is_folder(path: &[u16]) -> bool {
    attributes(path).is_some_and(|a| a & 0x10 != 0)
}
/// Vollständiger Pfad ohne `.` und `..`
pub unsafe fn full(path: &[u16]) -> Vec<u16> {
    let mut buffer = alloc::vec![0u16; 1024];
    let length = GetFullPathNameW(with_zero(path).as_ptr(), 1024, buffer.as_mut_ptr(), core::ptr::null_mut()) as usize;
    buffer.truncate(if length < 1024 { length } else { 0 });
    while buffer.len() > 3 && buffer.last() == Some(&SLASH) {
        buffer.pop();
    }
    buffer
}
/// Ordner und Dateien, beide nach dem Alphabet
unsafe fn entries(folder: &[u16], patterns: &[u16]) -> [Vec<Item>; 2] {
    let mut all = [Vec::new(), Vec::new()];
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(with_zero(&join(folder, &[b'*'.into()])).as_ptr(), &mut found);
    if search == NO_HANDLE {
        return all;
    }
    loop {
        let name = found.name();
        let dots = name == [46] || name == [46, 46];
        let hidden = found.attributes & 6 != 0;
        if !dots && !hidden && (found.is_folder() || fits_any(name, patterns)) {
            let long = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
            all[usize::from(!found.is_folder())].push(Item { name: name.to_vec(), folder: found.is_folder(), size: long(found.size_high, found.size_low),
                time: long(found.times[5], found.times[4]) });
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
    all.iter_mut().for_each(|items| items.sort_by(|a, b| ordner::names::order(&a.name, &b.name)));
    all
}

/// Zeigt den Ordner an.
pub unsafe fn fill_list(dialog: u64, files: *mut Files) {
    let (folder, patterns, pick) = {
        let files = &*files;
        let chosen = files.filters.get(files.filter).map_or(&[][..], |filter| &filter[1]);
        (files.folder.clone(), files.pattern.clone().unwrap_or(chosen.to_vec()), files.pick)
    };
    SetDlgItemTextW(dialog, FOLDER, with_zero(&folder).as_ptr());
    EnableWindow(GetDlgItem(dialog, UP), (folder.len() > 3).into());
    SendDlgItemMessageW(dialog, LIST_BOX, 0x184, 0, 0); // LB_RESETCONTENT
    let [mut items, names] = entries(&folder, &patterns);
    if !pick {
        items.extend(names);
    }
    (*files).view.items.clear();
    for item in &items {
        // Ordner erkennt man am `\` dahinter.
        let name: Vec<u16> = item.name.iter().copied().chain(item.folder.then_some(SLASH)).chain([0]).collect();
        SendDlgItemMessageW(dialog, LIST_BOX, 0x180, 0, name.as_ptr() as i64);
    }
    (*files).view.items = items;
    view::filled(dialog);
}
unsafe fn chosen(dialog: u64) -> Vec<u16> {
    let at = SendDlgItemMessageW(dialog, LIST_BOX, 0x188, 0, 0);
    let length = SendDlgItemMessageW(dialog, LIST_BOX, 0x18a, at as u64, 0);
    if at < 0 || length < 0 {
        return Vec::new();
    }
    let mut text = alloc::vec![0u16; length as usize + 1];
    SendDlgItemMessageW(dialog, LIST_BOX, 0x189, at as u64, text.as_mut_ptr() as i64);
    slice(text.as_ptr()).to_vec()
}
pub unsafe fn enter(dialog: u64, files: *mut Files, folder: &[u16]) {
    let before = (*files).folder.clone();
    if go(dialog, files, folder) && before != (*files).folder {
        let back = &mut (*files).view.back;
        back.push(before);
        if back.len() > 100 {
            back.remove(0);
        }
        EnableWindow(GetDlgItem(dialog, view::BACK), 1);
    }
}
/// Geht in einen Ordner, ohne sich den alten zu merken. `false`: Das Programm wollte es nicht.
unsafe fn go(dialog: u64, files: *mut Files, folder: &[u16]) -> bool {
    let (folder, object) = (full(folder), (*files).object);
    if !object.is_null() && !object::folder_changing(object, &folder) {
        return false;
    }
    (*files).folder = folder;
    fill_list(dialog, files);
    SetDlgItemTextW(dialog, NAME, [0u16].as_ptr());
    if !object.is_null() {
        object::folder_changed(object);
    }
    true
}
unsafe fn ask(dialog: u64, text: &str, flags: u32) -> i32 {
    let title = with_zero(&{
        let save = (*(GetWindowLongPtrW(dialog, DATA) as *const Files)).save;
        wide(if save { "Speichern unter" } else { "Öffnen" })
    });
    MessageBoxW(dialog, wide(text).as_ptr(), title.as_ptr(), flags)
}
/// Darf hier niemand schreiben, sagt es wie bei Windows der Dialog. Viele Programme melden es selbst nicht.
unsafe fn is_locked(path: &[u16], there: bool) -> bool {
    let path = with_zero(path);
    let file = CreateFileW(path.as_ptr(), 0x4000_0000, 7, 0, if there { 3 } else { 1 }, 0x80, 0);
    if file == NO_HANDLE {
        return client::last_error() == 5;
    }
    CloseHandle(file);
    if !there {
        DeleteFileW(path.as_ptr());
    }
    false
}
/// Was im Feld steht, ist ein Ordner, ein Muster oder der Name einer Datei.
unsafe fn accept(dialog: u64, files: *mut Files) {
    let typed = item_text(dialog, NAME);
    let text = String::from_iter(from_utf16(&typed));
    let text = text.trim().trim_matches('"');
    if text.is_empty() {
        if (*files).pick {
            let folder = (*files).folder.clone();
            finish_with(dialog, files, folder);
        }
        return;
    }
    let name: Vec<u16> = text.encode_utf16().collect();
    if text.contains(['*', '?']) && !text.contains(['\\', '/']) {
        (*files).pattern = Some(name);
        return fill_list(dialog, files);
    }
    let absolute = text.starts_with(['\\', '/']) || text.as_bytes().get(1) == Some(&b':');
    let mut path = full(&if absolute { name } else { join(&(*files).folder, &name) });
    if path.is_empty() {
        ask(dialog, "Dieser Name ist nicht gültig.", 0x30);
        return;
    }
    if is_folder(&path) && (*files).pick {
        return finish_with(dialog, files, path);
    }
    if is_folder(&path) {
        return enter(dialog, files, &path);
    }
    let last = path.iter().rposition(|&c| c == SLASH).map_or(0, |at| at + 1);
    let (save, flags, extension) = ((*files).save, (*files).flags, (*files).extension.clone());
    let has_dot = path[last..].contains(&b'.'.into());
    if !has_dot && !extension.is_empty() && (save || attributes(&path).is_none()) {
        path.push(b'.'.into());
        path.extend(extension);
    }
    let shown = String::from_iter(from_utf16(&path[last..]));
    if !is_folder(&path[..last.max(1)]) || path[last..].iter().any(|&c| c < 32 || b"<>\"|:*?/".iter().any(|&b| c == b.into())) {
        ask(dialog, &format!("Den Ordner gibt es nicht oder der Name ist nicht gültig:\n{shown}"), 0x30);
        return;
    }
    let there = attributes(&path).is_some();
    if !save && !there && (flags & MUST_EXIST != 0 || (*files).pick) {
        ask(dialog, &format!("„{shown}“ gibt es hier nicht."), 0x30);
        return;
    }
    if save && there && flags & OVERWRITE != 0 {
        let object = (*files).object;
        let answer = if object.is_null() { None } else { object::overwrite(object, &path) };
        if !answer.unwrap_or_else(|| ask(dialog, &format!("„{shown}“ gibt es schon. Ersetzen?"), 0x134) == 6) {
            return;
        }
    }
    if save && !(*files).pick && flags & NO_TEST == 0 && is_locked(&path, there) {
        ask(dialog, &format!("Du darfst „{shown}“ hier nicht speichern. Nimm einen anderen Ordner, zum Beispiel „Dokumente“."), 0x30);
        return;
    }
    finish_with(dialog, files, path);
}
unsafe fn finish_with(dialog: u64, files: *mut Files, path: Vec<u16>) {
    let object = (*files).object;
    if !object.is_null() {
        let at = path.iter().rposition(|&c| c == SLASH).map_or(0, |at| at + 1);
        (*files).name = path[at..].to_vec();
        if !(*files).pick {
            (*files).folder = full(&path[..at]);
        }
        (*files).result = path;
        if !object::chosen(object) {
            (&mut (*files).result).clear();
            return;
        }
    } else {
        (*files).result = path;
    }
    EndDialog(dialog, 1);
}
#[bridge::callback]
unsafe extern "system" fn proc(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(files) = data::<Files>(dialog, message, second) else { return 0 };
    match (message, first as i32 & 0xffff, first >> 16) {
        (INIT, ..) => {
            for [name, _] in &(*files).filters {
                SendDlgItemMessageW(dialog, FILTER, 0x143, 0, with_zero(name).as_ptr() as i64);
            }
            SendDlgItemMessageW(dialog, FILTER, 0x14e, (*files).filter as u64, 0);
            let mut extras = 0;
            while GetDlgItem(dialog, FIRST + extras) != 0 {
                extras += 1;
            }
            view::open(dialog, extras);
            fill_list(dialog, files);
            SetDlgItemTextW(dialog, NAME, with_zero(&(*files).name).as_ptr());
            SetFocus(GetDlgItem(dialog, NAME));
            SendDlgItemMessageW(dialog, NAME, 0xb1, 0, -1);
            if !(*files).object.is_null() {
                object::opened((*files).object, dialog);
            }
            return 0; // Der Fokus ist schon richtig.
        }
        (COMMAND, 1, _) => {
            // Mit der Eingabetaste in der Liste geht es in den gewählten Ordner.
            let name = chosen(dialog);
            if GetFocus() == GetDlgItem(dialog, LIST_BOX) && name.last() == Some(&SLASH) {
                enter(dialog, files, &join(&(*files).folder, &name));
            } else {
                accept(dialog, files);
            }
        }
        (COMMAND, 2, _) => drop(EndDialog(dialog, 0)),
        (COMMAND, view::BACK, 0) => {
            if let Some(folder) = (&mut (*files).view.back).pop() {
                go(dialog, files, &folder);
            }
        }
        (COMMAND, view::TILES | view::LINES, 0) => view::set_look(dialog, first as i32 & 0xffff == view::TILES),
        (COMMAND, FOLDER, 0) => {
            if let Some(folder) = view::clicked_crumb(dialog) {
                enter(dialog, files, &folder);
            }
        }
        (COMMAND, number @ view::PLACE..=view::LAST_PLACE, 0) => {
            if let Some(folder) = view::place(dialog, number) {
                enter(dialog, files, &folder);
                SetFocus(GetDlgItem(dialog, LIST_BOX));
            }
        }
        (COMMAND, UP, 0) => {
            let folder = join(&(*files).folder, &[46, 46]);
            enter(dialog, files, &folder);
        }
        (COMMAND, LIST_BOX, 1) => {
            let mut name = chosen(dialog);
            if (*files).pick {
                name.pop();
            }
            if !name.is_empty() && name.last() != Some(&SLASH) {
                SetDlgItemTextW(dialog, NAME, with_zero(&name).as_ptr());
            }
            view::refresh(dialog);
            if !(*files).object.is_null() {
                object::selection_changed((*files).object);
            }
        }
        (COMMAND, LIST_BOX, 2) => {
            let name = chosen(dialog);
            if name.last() == Some(&SLASH) {
                enter(dialog, files, &join(&(*files).folder, &name));
            } else {
                accept(dialog, files);
            }
        }
        (COMMAND, FILTER, 1) => {
            (*files).filter = SendDlgItemMessageW(dialog, FILTER, 0x147, 0, 0).max(0) as usize;
            (*files).pattern = None;
            fill_list(dialog, files);
            if !(*files).object.is_null() {
                object::type_changed((*files).object);
            }
        }
        (COMMAND, number @ FIRST.., code) if !(*files).object.is_null() => {
            object::touched((*files).object, (number - FIRST) as usize, code);
        }
        (thumbs::READY, ..) => view::arrived(dialog),
        // WM_PAINT, WM_ERASEBKGND, WM_SIZE, WM_DESTROY, WM_DRAWITEM
        (0xf, ..) => view::draw(dialog),
        (0x14, ..) => {
            SetWindowLongPtrW(dialog, 0, 1); // Gezeichnet wird alles in WM_PAINT.
        }
        (5, ..) => view::arrange(dialog),
        (2, ..) => {
            view::close(dialog);
            return 0;
        }
        (0x2b, ..) => view::draw_button(dialog, second),
        // WM_GETMINMAXINFO: Kleiner passt nicht mehr alles nebeneinander.
        (0x24, ..) => {
            let sizes = second as *mut i32;
            sizes.add(6).write(640);
            sizes.add(7).write(440);
        }
        // WM_CTLCOLORDLG, WM_CTLCOLORBTN und WM_CTLCOLORSTATIC
        (0x135 | 0x136 | 0x138, ..) => return view::glass(first),
        _ => return 0,
    }
    1
}

/// Zeigt den Dialog. Leere Texte heißen, wie es üblich ist. Unter dem Typ stehen Steuerelemente des Programms.
pub unsafe fn run(files: *mut Files, owner: u64, title: &str, ok: &str, more: &[Kind]) -> i64 {
    let (save, pick) = ((*files).save, (*files).pick);
    let usual = if pick { "Ordner auswählen" } else if save { "Speichern unter" } else { "Öffnen" };
    let button = if pick { "Auswählen" } else if save { "Speichern" } else { "Öffnen" };
    let or = |text: &str, usual: &'static str| if text.is_empty() { String::from(usual) } else { text.into() };
    (*files).view = View::default();
    let places = view::find_places(&mut (*files).view);
    // Größe und Lage bekommt alles erst in `view::arrange`.
    let place = [0, 0, 60, 15];
    let mut template = Template::new(&or(title, usual), 300, 214).sizable()
        .add(BUTTON, view::BACK as u16, view::DRAWN, place, "Zurück")
        .add(BUTTON, UP as u16, view::DRAWN, place, "Nach oben")
        .add(BUTTON, FOLDER as u16, view::DRAWN, place, "")
        .add(BUTTON, view::TILES as u16, view::DRAWN, place, "Kacheln")
        .add(BUTTON, view::LINES as u16, view::DRAWN, place, "Liste");
    for (at, name) in places.iter().enumerate() {
        template = template.add(BUTTON, view::PLACE as u16 + at as u16, view::DRAWN, place, name);
    }
    template = template.add(LIST, LIST_BOX as u16, TAB | 0x101, place, "")
        .add(STATIC, LABEL as u16, VISIBLE, place, "&Name:")
        .add(EDIT, NAME as u16, TAB | 0x80_0080, place, "")
        .add(STATIC, view::TYPE_LABEL as u16, VISIBLE, place, "&Typ:")
        .add(COMBO, FILTER as u16, TAB | 0x20_0003, [0, 0, 60, 120], "");
    for (at, kind) in more.iter().enumerate() {
        let (class, style) = match kind {
            Kind::Text => (STATIC, VISIBLE),
            Kind::Check => (BUTTON, TAB | 3),
            Kind::Button => (BUTTON, TAB),
            Kind::Edit => (EDIT, TAB | 0x80_0080),
        };
        template = template.add(class, FIRST as u16 + at as u16, style, place, "");
    }
    template = template.add(BUTTON, 1, TAB | 1, place, &or(ok, button)).add(BUTTON, 2, TAB, place, "Abbrechen");
    template.show(owner, proc, files as i64)
}
unsafe fn ask_file<T: Char>(request: *mut Request<T>, save: bool) -> i32 {
    if request.is_null() || (*request).file.is_null() {
        return finish(2); // CDERR_INITIALIZATION
    }
    let request = &mut *request;
    let list = read_list(request.filter);
    let filters: Vec<[Vec<u16>; 2]> = list.chunks_exact(2).map(|pair| [pair[0].clone(), pair[1].clone()]).collect();
    // Der vorgeschlagene Name kann einen Ordner enthalten.
    let given = T::read(request.file);
    let last = given.iter().rposition(|&c| c == SLASH || c == b'/'.into()).map_or(0, |at| at + 1);
    let mut folder = if last > 0 { given[..last].to_vec() } else { T::read(request.folder) };
    if folder.is_empty() || !is_folder(&full(&folder)) {
        folder = alloc::vec![b'.'.into()];
    }
    let mut files = Files { flags: request.flags, folder: full(&folder), name: given[last..].to_vec(),
        filter: (request.filter_index as usize).clamp(1, filters.len().max(1)) - 1, filters,
        extension: T::read(request.extension), ..Files::new(save) };
    let caption = String::from_iter(from_utf16(&T::read(request.caption)));
    let answer = run(&mut files, client::sign(request.owner), &caption, "", &[]);
    if answer != 1 {
        return finish(if answer < 0 { 6 } else { 0 }); // CDERR_LOADRESFAILURE
    }
    let path = files.result;
    if let Err(needed) = write(&path, request.file, request.file_size as usize) {
        // Die nötige Länge steht dann laut Doku am Anfang des Puffers.
        if request.file_size as usize * size_of::<T>() >= 2 {
            request.file.cast::<u16>().write_unaligned(needed.min(0xffff) as u16);
        }
        return finish(0x3003);
    }
    let last = path.iter().rposition(|&c| c == SLASH).map_or(0, |at| at + 1);
    if !request.title.is_null() {
        let _ = write(&path[last..], request.title, request.title_size as usize);
    }
    let units = |text: &[u16]| T::make(text).len().min(0xffff) as u16;
    let dot = path[last..].iter().rposition(|&c| c == b'.'.into()).map(|at| last + at + 1);
    request.file_offset = units(&path[..last]);
    request.extension_offset = dot.map_or(0, |at| units(&path[..at]));
    request.filter_index = files.filter as u32 + 1;
    finish(0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetOpenFileNameW(request: *mut Request<u16>) -> i32 {
    ask_file(request, false)
}
#[bridge::export]
pub unsafe extern "system" fn GetOpenFileNameA(request: *mut Request<u8>) -> i32 {
    ask_file(request, false)
}
#[bridge::export]
pub unsafe extern "system" fn GetSaveFileNameW(request: *mut Request<u16>) -> i32 {
    ask_file(request, true)
}
#[bridge::export]
pub unsafe extern "system" fn GetSaveFileNameA(request: *mut Request<u8>) -> i32 {
    ask_file(request, true)
}
