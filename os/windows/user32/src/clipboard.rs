// SPDX-License-Identifier: GPL-2.0-or-later
//! Zwischenablage. Der Kernel bewahrt den gemeinsamen Inhalt auf: den Text und dahinter ein Paket mit allen anderen
//! Formaten. Das Paket kommt von irgendeinem Programm, deshalb wird beim Auspacken nichts davon geglaubt.
use crate::{gdi::*, message::*, *};

const TEXT: u32 = 1;
const BITMAP: u32 = 2;
const OEM_TEXT: u32 = 7;
const DIB: u32 = 8;
const UNICODE: u32 = 13;
const FILES: u32 = 15;
const DIB_V5: u32 = 17;
/// Ab hier haben Formate einen Namen, die Nummer gilt nur im eigenen Programm.
const NAMED: u32 = 0xc000;
/// Mehr Formate und Bytes nimmt das Paket nicht, der Rest bleibt im eigenen Programm.
const MOST: usize = 64;
const LIMIT: usize = nt::CLIPBOARD_LIMIT;

/// Fenster, das sie gerade offen hat, wer zuletzt etwas hineingelegt hat, und was außer Text darin liegt.
/// Der Text selbst steht in `State::clipboard`. Mit anderen Programmen gleicht `sync` alles ab.
struct Clipboard {
    open: Option<u64>,
    owner: u64,
    changes: u32,
    /// Format und Handle. 0 heißt: Der Besitzer liefert es erst auf Nachfrage.
    data: Vec<(u32, u64)>,
    /// Der Besitzer liefert gerade etwas nach.
    rendering: bool,
    /// Wer von jeder Änderung hören will
    listeners: Vec<u64>,
    /// Fenster, das `SetClipboardViewer` zuletzt genannt hat
    viewer: u64,
    /// Stand, von dem sie schon wissen
    told: u32,
    /// Seit dem Öffnen geändert
    changed: bool,
    /// Nummer des gemeinsamen Inhalts, den wir schon haben
    shared: u32,
}
static CLIPBOARD: Mutex<Clipboard> = Mutex::new(Clipboard { open: None, owner: 0, changes: 1, data: Vec::new(),
    rendering: false, listeners: Vec::new(), viewer: 0, told: 1, changed: false, shared: 0 });

fn is_text(format: u32) -> bool {
    matches!(format, TEXT | OEM_TEXT | UNICODE)
}
/// Liegt als einfacher Speicher vor und bedeutet in jedem Programm dasselbe.
fn is_plain(format: u32) -> bool {
    matches!(format, 4..=6 | DIB | 10..=12 | FILES..=DIB_V5 | NAMED..=0xffff)
}

/// Holt, was ein anderes Programm kopiert hat. Das geht nur, solange eines unserer Fenster vorn ist, sonst bleibt es
/// beim bekannten Stand.
pub fn sync() {
    let known = {
        let clipboard = CLIPBOARD.lock();
        if clipboard.open.is_some() {
            return;
        }
        clipboard.shared
    };
    let (mut text, mut packed, mut info) = (Vec::new(), Vec::new(), [0; 3]);
    loop {
        let status = unsafe { NyuGetClipboard(text.as_mut_ptr(), text.len(), packed.as_mut_ptr(), packed.len(), &mut info) };
        if info[0] == known || !matches!(status, Status::SUCCESS | Status::BUFFER_TOO_SMALL) {
            return;
        }
        let (units, bytes) = (info[1] as usize, info[2] as usize);
        if status == Status::SUCCESS {
            text.truncate(units);
            packed.truncate(bytes);
            break;
        }
        if text.try_reserve_exact(units.saturating_sub(text.len())).is_err()
            || packed.try_reserve_exact(bytes.saturating_sub(packed.len())).is_err() {
            return;
        }
        text.resize(units, 0);
        packed.resize(bytes, 0u8);
    }
    let fresh = unsafe { unpack(&packed) };
    let old = {
        let mut clipboard = CLIPBOARD.lock();
        clipboard.shared = info[0];
        clipboard.changes += 1;
        clipboard.owner = 0;
        core::mem::replace(&mut clipboard.data, fresh)
    };
    unsafe { free(old) };
    state().clipboard = text;
}

/// Speicher für ein Handle, `extra` Bytes länger als der Inhalt und dort 0
pub unsafe fn block(bytes: &[u8], extra: usize) -> Option<u64> {
    let handle = RtlAllocateHeap(client::heap(), 8, bytes.len().max(1) + extra);
    if handle.is_null() {
        return None;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), handle, bytes.len());
    Some(handle as u64)
}
unsafe fn content<'a>(handle: u64) -> &'a [u8] {
    match RtlSizeHeap(client::heap(), 0, handle as *mut u8) {
        usize::MAX => &[],
        size => core::slice::from_raw_parts(handle as *const u8, size),
    }
}

const MARKS: [&str; 3] = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "Clipboard Viewer Ignore"];
/// Im Paket steht vor jedem Inhalt: Format, Länge des Namens in Zeichen, Länge des Inhalts, der Name.
unsafe fn unpack(packed: &[u8]) -> Vec<(u32, u64)> {
    let mut found: Vec<(u32, u64)> = Vec::new();
    let mut rest = packed;
    while found.len() < MOST {
        let Some((head, after)) = rest.split_first_chunk::<12>() else { break };
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (format, units, length) = (number(0), number(4) as usize, number(8) as usize);
        if units > 255 || after.len() < 2 * units {
            break;
        }
        let (name, after) = after.split_at(2 * units);
        let Some((bytes, after)) = after.split_at_checked(length) else { break };
        rest = after;
        let format = match format {
            NAMED if units > 0 => system::register(name.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect()),
            NAMED.. => continue,
            format => format,
        };
        if is_plain(format) && !found.iter().any(|entry| entry.0 == format) {
            // Eine Dateiliste endet mit einer 0. Fehlt sie, darf niemand darüber hinaus lesen.
            if let Some(handle) = block(bytes, if format == FILES { 4 } else { 0 }) {
                found.push((format, handle));
            }
        }
    }
    found
}
/// `marks`: nur die Markierungen, mit denen Kennwortspeicher den Verlauf ausschließen
unsafe fn pack(marks: bool) -> Vec<u8> {
    let clipboard = CLIPBOARD.lock();
    let mut packed = Vec::new();
    let mut add = |format: u32, bytes: &[u8]| {
        let name = if format >= NAMED { system::name_of(format).unwrap_or_default() } else { Vec::new() };
        let size = 12 + 2 * name.len() + bytes.len();
        if marks && !MARKS.iter().any(|mark| name.iter().copied().eq(mark.encode_utf16())) {
            return;
        }
        if name.len() > 255 || packed.len() + size > LIMIT || packed.try_reserve_exact(size).is_err() {
            return;
        }
        for number in [format.min(NAMED), name.len() as u32, bytes.len() as u32] {
            packed.extend_from_slice(&number.to_le_bytes());
        }
        packed.extend(name.into_iter().flat_map(u16::to_le_bytes));
        packed.extend_from_slice(bytes);
    };
    let has = |format| clipboard.data.iter().any(|entry| entry.0 == format && entry.1 != 0);
    for &(format, handle) in clipboard.data.iter().filter(|entry| entry.1 != 0).take(MOST) {
        // Ein Bild selbst gibt es nur im eigenen Programm, seine Punkte überall.
        if format == BITMAP && !has(DIB) && !has(DIB_V5) {
            if let Some(dib) = dib_of(handle) {
                add(DIB, content(dib));
                RtlFreeHeap(client::heap(), 0, dib as *mut u8);
            }
        } else if is_plain(format) {
            add(format, content(handle));
        }
    }
    packed
}

/// Bild als Speicherblock (BITMAPINFOHEADER und Punkte)
unsafe fn dib_of(bitmap: u64) -> Option<u64> {
    let mut header = [0u32; 10];
    header[0] = 40;
    if GetDIBits(0, bitmap, 0, 0, core::ptr::null_mut(), header.as_mut_ptr(), 0) == 0 {
        return None;
    }
    let (width, height) = (header[1] as usize, header[2]);
    // Immer 32 Bit je Punkt, gleich, wie das Bild selbst aussieht. Dann gibt es weder Masken noch Farbtafel.
    header = [40, header[1], height, 1 | 32 << 16, 0, 4 * header[1] * height, 0, 0, 0, 0];
    let handle = RtlAllocateHeap(client::heap(), 8, 40 + 4 * width * height as usize);
    if handle.is_null() {
        return None;
    }
    handle.cast::<[u32; 10]>().write_unaligned(header);
    GetDIBits(0, bitmap, 0, height, handle.add(40).cast(), header.as_mut_ptr(), 0);
    Some(handle as u64)
}
/// Bild aus einem Speicherblock. Der kann von einem anderen Programm sein, deshalb zählt nur, was wirklich da ist.
unsafe fn bitmap_of(dib: &[u8]) -> Option<u64> {
    let number = |at: usize| dib.get(at..at + 4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
    let (size, width, height) = (number(0)?, number(4)? as i32, number(8)? as i32);
    let (depth, compression, used) = (number(12)? >> 16, number(16)?, number(32)?);
    if !(40..=124).contains(&size) || width <= 0 || height == 0 {
        return None;
    }
    let colors = match (depth, used) {
        (1 | 4 | 8, 0) => 1 << depth,
        (1 | 4 | 8, _) if used > 1 << depth => return None,
        (1 | 4 | 8 | 24 | 32, _) => used,
        _ => return None,
    };
    let masks = match compression {
        0 => 0,
        3 if depth == 32 && [number(40)?, number(44)?, number(48)?] == [0xff_0000, 0xff00, 0xff] => if size == 40 { 12 } else { 0 },
        _ => return None,
    };
    let start = u64::from(size) + masks + 4 * u64::from(colors);
    let stride = (width as u64 * u64::from(depth)).div_ceil(32) * 4;
    if stride.checked_mul(height.unsigned_abs().into())?.checked_add(start)? > dib.len() as u64 {
        return None;
    }
    let info = dib.as_ptr().cast();
    // Ohne DC hätte das Bild nur zwei Farben.
    let dc = crate::paint::GetDC(0);
    let bitmap = CreateDIBitmap(dc, info, 4, dib.as_ptr().add(start as usize), info, 0);
    crate::paint::ReleaseDC(0, dc);
    Some(bitmap).filter(|&bitmap| bitmap != 0)
}

/// Bittet den Besitzer um ein Format, das er nur angekündigt hat (WM_RENDERFORMAT).
unsafe fn render(format: u32) {
    let owner = {
        let mut clipboard = CLIPBOARD.lock();
        if clipboard.rendering || clipboard.owner == 0 {
            return;
        }
        clipboard.rendering = true;
        clipboard.owner
    };
    send(owner, 0x305, format.into(), 0);
    CLIPBOARD.lock().rendering = false;
}
/// Eines unserer Fenster ist wieder vorn.
pub fn activated() {
    let waits = {
        let clipboard = CLIPBOARD.lock();
        clipboard.viewer != 0 || !clipboard.listeners.is_empty()
    };
    if waits {
        sync();
        tell();
    }
}
/// Gibt den eigenen Inhalt an die anderen weiter. Im Hintergrund lehnt der Kernel ab, dann bleibt er bei uns.
fn share() {
    // Andere können nicht nachfragen, deshalb muss Angekündigtes jetzt kommen.
    let open: Vec<u32> = CLIPBOARD.lock().data.iter().filter(|entry| entry.1 == 0).map(|entry| entry.0).collect();
    for format in open {
        unsafe { render(format) };
    }
    let (text, packed, mut number) = (state().clipboard.clone(), unsafe { pack(false) }, 0);
    let give = |packed: &[u8], number: &mut u32| unsafe {
        NyuSetClipboard(text.as_ptr(), text.len(), packed.as_ptr(), packed.len(), number)
    };
    let mut status = give(&packed, &mut number);
    if matches!(status, Status::NO_MEMORY | Status::INSUFFICIENT_RESOURCES) && !packed.is_empty() {
        // Wenigstens den Text, und was ihn aus dem Verlauf heraushält
        status = give(&unsafe { pack(true) }, &mut number);
    }
    if status == Status::SUCCESS {
        CLIPBOARD.lock().shared = number;
    }
}

#[bridge::export]
pub extern "system" fn OpenClipboard(window: u64) -> i32 {
    sync();
    let mut clipboard = CLIPBOARD.lock();
    if clipboard.open.is_some_and(|other| other != window) {
        return fail(ERROR_ACCESS_DENIED);
    }
    if clipboard.open.is_none() {
        clipboard.changed = false;
    }
    clipboard.open = Some(window);
    1
}
#[bridge::export]
pub extern "system" fn CloseClipboard() -> i32 {
    let changed = {
        let mut clipboard = CLIPBOARD.lock();
        if clipboard.open.take().is_none() {
            return fail(1418);
        }
        core::mem::take(&mut clipboard.changed)
    };
    if changed {
        share();
    }
    tell();
    1
}
/// Sagt Bescheid, wenn sich etwas geändert hat.
fn tell() {
    let (listeners, viewer) = {
        let mut clipboard = CLIPBOARD.lock();
        if clipboard.told == clipboard.changes {
            return;
        }
        clipboard.told = clipboard.changes;
        (clipboard.listeners.clone(), clipboard.viewer)
    };
    for window in listeners {
        message::post(window, 0x31d, 0, 0); // WM_CLIPBOARDUPDATE
    }
    if viewer != 0 {
        message::post(viewer, 0x308, 0, 0); // WM_DRAWCLIPBOARD
    }
}
#[bridge::export]
pub extern "system" fn AddClipboardFormatListener(window: u64) -> i32 {
    if !state().windows.contains_key(&window) {
        return fail(ERROR_INVALID_WINDOW);
    }
    let mut clipboard = CLIPBOARD.lock();
    if clipboard.listeners.contains(&window) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    clipboard.listeners.push(window);
    1
}
#[bridge::export]
pub extern "system" fn RemoveClipboardFormatListener(window: u64) -> i32 {
    let mut clipboard = CLIPBOARD.lock();
    let before = clipboard.listeners.len();
    clipboard.listeners.retain(|&other| other != window);
    if clipboard.listeners.len() < before { 1 } else { fail(ERROR_INVALID_PARAMETER) }
}
/// Der alte Weg: Jedes Fenster reicht die Nachricht selbst an das weiter, das vorher dran war.
pub fn viewer() -> u64 {
    CLIPBOARD.lock().viewer
}
#[bridge::export]
pub extern "system" fn SetClipboardViewer(window: u64) -> u64 {
    if window != 0 && !state().windows.contains_key(&window) {
        return fail(ERROR_INVALID_WINDOW) as u64;
    }
    set_last_error(0);
    core::mem::replace(&mut CLIPBOARD.lock().viewer, window)
}
#[bridge::export]
pub unsafe extern "system" fn ChangeClipboardChain(window: u64, next: u64) -> i32 {
    let first = {
        let mut clipboard = CLIPBOARD.lock();
        if clipboard.viewer == window {
            clipboard.viewer = next;
            return 1;
        }
        clipboard.viewer
    };
    if first != 0 {
        send(first, 0x30d, window, next as i64); // WM_CHANGECBCHAIN
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn EmptyClipboard() -> i32 {
    let (old, before) = {
        let mut clipboard = CLIPBOARD.lock();
        let Some(window) = clipboard.open else { return fail(1418) };
        clipboard.changes += 1;
        clipboard.changed = true;
        (core::mem::take(&mut clipboard.data), core::mem::replace(&mut clipboard.owner, window))
    };
    free(old);
    state().clipboard.clear();
    if before != 0 {
        send(before, 0x307, 0, 0); // WM_DESTROYCLIPBOARD
    }
    1
}
unsafe fn free(data: Vec<(u32, u64)>) {
    for (format, handle) in data.into_iter().filter(|entry| entry.1 != 0) {
        match format {
            BITMAP | 9 | 0x300..=0x3ff => {
                DeleteObject(handle);
            }
            // Die gehören dem Programm.
            3 | 14 | 0x80..=0x8f | 0x200..=0x2ff => {}
            _ => {
                RtlFreeHeap(client::heap(), 0, handle as *mut u8);
            }
        }
    }
}
/// Vergisst alles, weil ein Eingabefeld neuen Text hineingelegt hat.
pub fn copied(text: Vec<u16>) {
    let old = {
        let mut clipboard = CLIPBOARD.lock();
        clipboard.changes += 1;
        clipboard.owner = 0;
        core::mem::take(&mut clipboard.data)
    };
    unsafe { free(old) };
    state().clipboard = text;
    share();
    tell();
}
/// Der Speicher gehört ab jetzt der Zwischenablage.
#[bridge::export]
pub unsafe extern "system" fn SetClipboardData(format: u32, handle: u64) -> u64 {
    let mut clipboard = CLIPBOARD.lock();
    if clipboard.open.is_none() && !clipboard.rendering {
        return fail(1418) as u64;
    }
    // Nachgeliefertes war vorher schon angekündigt.
    if !clipboard.rendering {
        clipboard.changes += 1;
        clipboard.changed = true;
    }
    if handle != 0 && is_text(format) {
        let bytes = content(handle);
        // Eine 0 am Ende muss nicht da sein, weiter als der Speicher lesen wir nicht.
        let text = if format == UNICODE {
            let units = core::slice::from_raw_parts(handle as *const u16, bytes.len() / 2);
            units.split(|&c| c == 0).next().unwrap_or(&[]).to_vec()
        } else {
            utf16(from_ansi(bytes.split(|&c| c == 0).next().unwrap_or(&[]))).collect()
        };
        state().clipboard = text;
    }
    if let Some(at) = clipboard.data.iter().position(|entry| entry.0 == format) {
        let old = clipboard.data.swap_remove(at);
        if old.1 != handle {
            free(alloc::vec![old]);
        }
    }
    clipboard.data.push((format, handle));
    handle
}
#[bridge::export]
pub unsafe extern "system" fn GetClipboardData(format: u32) -> u64 {
    let find = |format: u32| CLIPBOARD.lock().data.iter().find(|entry| entry.0 == format).map(|entry| entry.1);
    if CLIPBOARD.lock().open.is_none() {
        return fail(1418) as u64;
    }
    if crate::system::is_forbidden(nt::job::NO_READ_CLIPBOARD) {
        return fail(ERROR_ACCESS_DENIED) as u64;
    }
    match find(format) {
        Some(0) => {
            render(format);
            return find(format).unwrap_or(0);
        }
        Some(handle) => return handle,
        None => {}
    }
    // Text gibt es immer in allen Fassungen, Bilder als Bild und als Speicher.
    let handle = match format {
        _ if is_text(format) => {
            if let Some(other) = [UNICODE, TEXT, OEM_TEXT].into_iter().find(|&other| find(other) == Some(0)) {
                render(other);
            }
            let text = state().clipboard.clone();
            if text.is_empty() {
                return 0;
            }
            let bytes: Vec<u8> = match format {
                UNICODE => zero(text).into_iter().flat_map(u16::to_le_bytes).collect(),
                _ => narrow(&text).into_iter().chain([0]).collect(),
            };
            block(&bytes, 0)
        }
        BITMAP => match [DIB, DIB_V5].into_iter().find(|&other| find(other).is_some()) {
            Some(other) => match GetClipboardData(other) {
                0 => return 0,
                dib => bitmap_of(content(dib)),
            },
            None => return 0,
        },
        // Aus der neueren Fassung entsteht dabei nebenbei auch das Bild.
        DIB if find(BITMAP).is_some() || find(DIB_V5).is_some() => match GetClipboardData(BITMAP) {
            0 => return 0,
            bitmap => dib_of(bitmap),
        },
        _ => return 0,
    };
    let Some(handle) = handle else { return fail(8) as u64 };
    CLIPBOARD.lock().data.push((format, handle));
    handle
}
fn formats() -> Vec<u32> {
    sync();
    let mut all: Vec<u32> = CLIPBOARD.lock().data.iter().map(|entry| entry.0).collect();
    let has = |wanted: &[u32]| all.iter().any(|format| wanted.contains(format));
    let texts = has(&[TEXT, OEM_TEXT, UNICODE]) || !state().clipboard.is_empty();
    let pictures = has(&[BITMAP, DIB, DIB_V5]);
    for (format, there) in [(UNICODE, texts), (TEXT, texts), (OEM_TEXT, texts), (DIB, pictures), (BITMAP, pictures)] {
        if there && !all.contains(&format) {
            all.push(format);
        }
    }
    all
}
#[bridge::export]
pub extern "system" fn IsClipboardFormatAvailable(format: u32) -> i32 {
    formats().contains(&format).into()
}
#[bridge::export]
pub extern "system" fn CountClipboardFormats() -> i32 {
    formats().len() as i32
}
#[bridge::export]
pub extern "system" fn EnumClipboardFormats(last: u32) -> u32 {
    set_last_error(0);
    let all = formats();
    let next = if last == 0 { 0 } else { all.iter().position(|&format| format == last).map_or(all.len(), |at| at + 1) };
    all.get(next).copied().unwrap_or(0)
}
#[bridge::export]
pub extern "system" fn GetClipboardOwner() -> u64 {
    CLIPBOARD.lock().owner
}
#[bridge::export]
pub extern "system" fn GetOpenClipboardWindow() -> u64 {
    CLIPBOARD.lock().open.unwrap_or(0)
}
#[bridge::export]
pub extern "system" fn GetClipboardSequenceNumber() -> u32 {
    sync();
    CLIPBOARD.lock().changes
}
#[bridge::export]
pub unsafe extern "system" fn RegisterClipboardFormatW(name: *const u16) -> u32 {
    system::RegisterWindowMessageW(name)
}
#[bridge::export]
pub unsafe extern "system" fn RegisterClipboardFormatA(name: *const u8) -> u32 {
    system::RegisterWindowMessageA(name)
}
#[bridge::export]
pub unsafe extern "system" fn GetClipboardFormatNameW(format: u32, buffer: *mut u16, size: i32) -> i32 {
    let Some(name) = system::name_of(format) else { return fail(ERROR_INVALID_PARAMETER) };
    give(&name, buffer, size.max(0) as usize) as i32
}
#[bridge::export]
pub unsafe extern "system" fn GetClipboardFormatNameA(format: u32, buffer: *mut u8, size: i32) -> i32 {
    let Some(name) = system::name_of(format) else { return fail(ERROR_INVALID_PARAMETER) };
    give(&narrow(&name), buffer, size.max(0) as usize) as i32
}
/// Das erste Format der Liste, das es gerade gibt. 0 = leer, -1 = keines davon
#[bridge::export]
pub unsafe extern "system" fn GetPriorityClipboardFormat(list: *const u32, count: i32) -> i32 {
    let all = formats();
    let wanted = (0..count.max(0) as usize).map(|i| list.add(i).read()).find(|format| all.contains(format));
    wanted.map_or(if all.is_empty() { 0 } else { -1 }, |format| format as i32)
}
