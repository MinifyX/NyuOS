// SPDX-License-Identifier: GPL-2.0-or-later
//! Symbole und Bilder: aus den Ressourcen laden, umwandeln, zeichnen
use crate::{class::Name, gdi::*, *};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use grafik::{theme, Scale};

/// Symbol mit 32 Bit je Punkt, oben die Durchsichtigkeit
#[derive(Clone)]
struct Icon {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
    /// Bei Mauszeigern die Stelle, auf die er zeigt
    hot: Option<(u32, u32)>,
    /// Aus den Ressourcen: Dasselbe zu laden, liefert dasselbe Handle.
    source: Option<(u64, u16, i32)>,
    /// Dasselbe mit mehr Punkten, für feine Bildschirme
    fine: Option<Arc<(i32, i32, Vec<u32>)>>,
}
impl Icon {
    /// Das Bild mit den meisten Punkten
    fn best(&self) -> (i32, i32, &[u32]) {
        self.fine.as_ref().map_or((self.width, self.height, &self.pixels), |fine| (fine.0, fine.1, &fine.2))
    }
}
static ICONS: Mutex<BTreeMap<u64, Icon>> = Mutex::new(BTreeMap::new());
const FIRST: u64 = 0x2_0000;

fn add(icon: Icon) -> u64 {
    let mut icons = ICONS.lock();
    if let Some((&handle, _)) = icons.iter().find(|(_, other)| icon.source.is_some() && other.source == icon.source) {
        return handle;
    }
    let handle = icons.last_key_value().map_or(FIRST, |(&last, _)| last + 16);
    icons.insert(handle, icon);
    handle
}
fn get(handle: u64) -> Option<Icon> {
    ICONS.lock().get(&handle).cloned()
}

pub fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?).into())
}
fn decode(bytes: &[u8], masked: bool) -> Option<Icon> {
    grafik::icon::read(bytes, masked).map(|found| Icon { width: found.width, height: found.height, pixels: found.pixels, hot: None, source: None, fine: None })
}

unsafe fn load(module: u64, name: &Name, size: i32, cursor: bool) -> Option<u64> {
    let Some(group) = resource::find(module, if cursor { resource::GROUP_CURSOR } else { resource::GROUP_ICON }, name) else {
        fail(1813);
        return None;
    };
    let kind = if cursor { resource::CURSOR } else { resource::ICON };
    let find = |number: u16| resource::find(module, kind, &Name::Atom(number));
    let (mut icon, number) = choose(&find, group, size, cursor)?;
    let real = system::finest().size(size);
    if real > size && !cursor {
        icon.fine = choose(&find, group, real, false).filter(|(fine, _)| fine.width > icon.width)
            .map(|(fine, _)| Arc::new((fine.width, fine.height, fine.pixels)));
    }
    let module = if module == 0 { client::ntdll::RtlPcToFileHeader(group.as_ptr() as u64, &mut 0) } else { module };
    icon.source = Some((module, number, if cursor { -1 } else { icon.width }));
    Some(add(icon))
}
/// Symbol aus einer Datei, genau in dieser Größe. `find` liefert ein Bild der Gruppe nach seiner Nummer.
pub fn from_file<'a>(group: &[u8], size: i32, find: &dyn Fn(u16) -> Option<&'a [u8]>) -> Option<(u64, u16)> {
    let (mut icon, number) = choose(find, group, size, false)?;
    let real = system::finest().size(size);
    if icon.width.max(icon.height) > size || real > size {
        let best = choose(find, group, real, false).map_or_else(|| icon.clone(), |best| best.0);
        icon.fine = (best.width > size).then(|| Arc::new((best.width, best.height, best.pixels)));
    }
    if (icon.width, icon.height) != (size, size) {
        icon.pixels = grafik::icon::scaled(icon.width, icon.height, &icon.pixels, size);
        (icon.width, icon.height) = (size, size);
    }
    Some((add(icon), number))
}
/// Aus einer .ico- oder .cur-Datei
fn load_file(data: &[u8], size: i32, cursor: bool) -> Option<u64> {
    let group = picture::group(data, cursor)?;
    let find = |number: u16| group.images.get(usize::from(number)).map(|image| image.0);
    if !cursor {
        return from_file(&group.entries, size, &find).map(|found| found.0);
    }
    let (mut icon, number) = choose(&find, &group.entries, size, false)?;
    icon.hot = group.images.get(usize::from(number)).map(|image| image.1);
    Some(add(icon))
}
/// Sucht in einer Gruppe das Bild, das am besten zur Größe passt, dazu seine Nummer.
fn choose<'a>(find: &dyn Fn(u16) -> Option<&'a [u8]>, group: &[u8], size: i32, cursor: bool) -> Option<(Icon, u16)> {
    // Lieber zu groß als zu klein, bei gleicher Größe mehr Farben. Bei Zeigern sind Breite und Farben anders verteilt.
    let mut entries: Vec<&[u8]> = group.get(6..)?.chunks_exact(14).collect();
    entries.sort_by_key(|entry| {
        let width = if cursor { word(entry, 0).unwrap_or(0) as i32 } else { (i32::from(entry[0]) + 255) % 256 + 1 };
        let far = width - size;
        (if far >= 0 { far as u32 * 2 } else { far.unsigned_abs() * 4 }) * 64 + 32 - word(entry, 6).unwrap_or(0).min(32)
    });
    for entry in entries {
        let number = word(entry, 12)? as u16;
        let Some(bytes) = find(number) else { continue };
        let skip = if cursor { 4 } else { 0 };
        let Some(mut icon) = bytes.get(skip..).and_then(|bytes| decode(bytes, true)) else { continue };
        if cursor {
            icon.hot = word(bytes, 0).zip(word(bytes, 2));
        }
        return Some((icon, number));
    }
    None
}
const SHIELD: u16 = 32518;
/// Schildchen für Administratorrechte
pub fn shield() -> u64 {
    system_icon(SHIELD)
}
/// Die Symbole von `MessageBox`, für Programme, die sie selbst zeigen
fn system_icon(name: u16) -> u64 {
    let color = match name {
        32513 => theme::DANGER,
        // Darauf steht ein weißes Zeichen.
        _ if grafik::is_dark() => grafik::tone(theme::FAINT),
        _ => system::accent(),
    };
    let mut path = grafik::Path::default();
    if name == SHIELD {
        path.go(16 * 256, 256);
        path.curve((20 * 256, 4 * 256), (24 * 256, 5 * 256), (29 * 256, 5 * 256));
        path.curve((29 * 256, 18 * 256), (27 * 256, 26 * 256), (16 * 256, 31 * 256));
        path.curve((5 * 256, 26 * 256), (3 * 256, 18 * 256), (3 * 256, 5 * 256));
        path.curve((8 * 256, 5 * 256), (12 * 256, 4 * 256), (16 * 256, 256));
    } else {
        path.rounded(Rect::new(1, 1, 31, 31), if name == 32512 { 8 } else { 15 }, if name == 32512 { 8 } else { 15 });
    }
    match name {
        SHIELD => {}
        32512 => path.hole(Rect::new(6, 11, 26, 26), 3, 3),
        // Kreuz als vier Punkte, Strich und Punkt für "!" und "i", ein Kreis für "?"
        32513 => path.hole(Rect::new(9, 14, 23, 18), 2, 2),
        32514 => path.hole(Rect::new(11, 11, 21, 21), 5, 5),
        32516 => {
            path.hole(Rect::new(14, 14, 18, 24), 2, 2);
            path.hole(Rect::new(14, 8, 18, 12), 2, 2);
        }
        _ => {
            path.hole(Rect::new(14, 8, 18, 18), 2, 2);
            path.hole(Rect::new(14, 20, 18, 24), 2, 2);
        }
    }
    let draw = |scale: Scale| {
        let mut path = path.clone();
        path.stretch(scale);
        let side = scale.to(32);
        (side, side, shade(&path.fill(&Rect::new(0, 0, side, side)), side, name, color))
    };
    let (scale, (width, height, pixels)) = (system::finest(), draw(Scale::ONE));
    let fine = (scale != Scale::ONE).then(|| Arc::new(draw(scale)));
    add(Icon { width, height, pixels, hot: None, source: Some((0, name, 32)), fine })
}
fn shade(mask: &grafik::Mask, side: i32, name: u16, color: u32) -> Vec<u32> {
    let mut pixels = alloc::vec![color; (side * side) as usize];
    for y in mask.bounds.top..mask.bounds.bottom {
        for (x, &cover) in (mask.bounds.left..).zip(mask.row(y)) {
            let pixel = &mut pixels[(y * side + x) as usize];
            if name == SHIELD {
                *pixel = if x < side / 2 { 0x3b8eea } else { theme::MINIMIZE_COLOR };
            }
            *pixel |= u32::from(cover) << 24;
        }
    }
    pixels
}
unsafe fn load_icon(module: u64, name: Name, size: i32) -> u64 {
    match name {
        // Unter diesen Nummern haben auch Programme ihr eigenes, zum Beispiel UwUMail.
        Name::Atom(number @ 32512..=32518) if module == 0 => system_icon(number),
        name => load(module, &name, size, false).unwrap_or(0),
    }
}
#[bridge::export]
pub unsafe extern "system" fn LoadIconW(module: u64, name: *const u16) -> u64 {
    load_icon(module, Name::wide(name), 32)
}
#[bridge::export]
pub unsafe extern "system" fn LoadIconA(module: u64, name: *const u8) -> u64 {
    load_icon(module, Name::ansi(name), 32)
}
unsafe fn load_bitmap(module: u64, name: &Name) -> u64 {
    let Some(icon) = resource::find(module, resource::BITMAP, name).and_then(|bytes| decode(bytes, false)) else { return 0 };
    CreateBitmap(icon.width, icon.height, 1, 32, icon.pixels.as_ptr().cast())
}
#[bridge::export]
pub unsafe extern "system" fn LoadBitmapW(module: u64, name: *const u16) -> u64 {
    load_bitmap(module, &Name::wide(name))
}
#[bridge::export]
pub unsafe extern "system" fn LoadBitmapA(module: u64, name: *const u8) -> u64 {
    load_bitmap(module, &Name::ansi(name))
}
unsafe fn load_image(module: u64, name: Name, kind: u32, width: i32, height: i32, flags: u32) -> u64 {
    if let (Name::Text(path), true) = (&name, flags & 0x10 != 0) {
        let Some(data) = picture::read(path) else { return 0 };
        return match kind {
            0 => picture::bitmap(&data, width, height, flags),
            1 | 2 => load_file(&data, if width != 0 { width } else { 32 }, kind == 2).unwrap_or(0),
            _ => fail(ERROR_INVALID_PARAMETER) as u64,
        };
    }
    let default = if flags & 0x40 != 0 { 32 } else { 0 };
    let width = if width == 0 { default } else { width };
    match kind {
        0 => load_bitmap(module, &name),
        1 => load_icon(module, name, if width == 0 { 32 } else { width }),
        2 => match name {
            Name::Atom(number @ 32512..=32650) if module == 0 => input::LoadCursorW(module, number.into()),
            name => load(module, &name, 32, true).unwrap_or(0),
        },
        _ => fail(ERROR_INVALID_PARAMETER) as u64,
    }
}
#[bridge::export]
pub unsafe extern "system" fn LoadImageW(module: u64, name: *const u16, kind: u32, width: i32, height: i32, flags: u32)
    -> u64 {
    load_image(module, Name::wide(name), kind, width, height, flags)
}
#[bridge::export]
pub unsafe extern "system" fn LoadImageA(module: u64, name: *const u8, kind: u32, width: i32, height: i32, flags: u32)
    -> u64 {
    load_image(module, Name::ansi(name), kind, width, height, flags)
}
/// Zeiger aus der Programmdatei. Zu sehen ist dann der gewöhnliche Pfeil, der Kernel kennt nur seine eigenen.
pub unsafe fn load_cursor(module: u64, name: u64) -> u64 {
    load(module, &Name::wide(name as *const u16), 32, true).unwrap_or(0)
}
/// Ist das ein Zeiger, den ein Programm geladen hat?
pub fn is_cursor(handle: u64) -> bool {
    ICONS.lock().contains_key(&handle)
}
/// Ganz leer: So blenden Programme den Zeiger aus, Firefox zum Beispiel beim Tippen.
/// Zeiger, die nur Farben umkehren, sind auch durchsichtig, haben aber Farbwerte und bleiben zu sehen.
pub fn is_blank(handle: u64) -> bool {
    ICONS.lock().get(&handle).is_some_and(|icon| icon.pixels.iter().all(|&pixel| pixel == 0))
}

#[bridge::export]
pub extern "system" fn DestroyIcon(handle: u64) -> i32 {
    let mut icons = ICONS.lock();
    match icons.get(&handle) {
        None => fail(1402),
        // Aus den Ressourcen bleibt es, andere können es auch gerade benutzen.
        Some(icon) if icon.source.is_some() => 1,
        Some(_) => icons.remove(&handle).is_some().into(),
    }
}
#[bridge::export]
pub extern "system" fn CopyIcon(handle: u64) -> u64 {
    get(handle).map_or(0, |icon| add(Icon { source: None, ..icon }))
}
#[bridge::export]
pub extern "system" fn CopyImage(handle: u64, kind: u32, _width: i32, _height: i32, _flags: u32) -> u64 {
    if kind == 0 { fail(50) as u64 } else { CopyIcon(handle) }
}
/// ICONINFO
#[repr(C)]
pub struct IconInfo {
    icon: i32,
    hot: [u32; 2],
    mask: nt::Word,
    color: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn GetIconInfo(handle: u64, info: *mut IconInfo) -> i32 {
    let Some(icon) = get(handle) else { return fail(1402) };
    // Ein Bit je Punkt, das höchste zuerst, jede Zeile endet an einer geraden Stelle. Firefox macht daraus eine Datei und verlässt sich darauf.
    let width = icon.width as usize;
    let row = width.div_ceil(16) * 2;
    let mut mask = alloc::vec![0u8; row * icon.height as usize];
    for (at, _) in icon.pixels.iter().enumerate().filter(|(_, pixel)| **pixel >> 24 < 128) {
        mask[at / width * row + at % width / 8] |= 0x80 >> (at % width % 8);
    }
    let hot = icon.hot.unwrap_or((icon.width as u32 / 2, icon.height as u32 / 2));
    info.write(IconInfo { icon: icon.hot.is_none().into(), hot: [hot.0, hot.1], mask: CreateBitmap(icon.width, icon.height, 1, 1, mask.as_ptr()) as nt::Word,
        color: CreateBitmap(icon.width, icon.height, 1, 32, icon.pixels.as_ptr().cast()) as nt::Word });
    1
}
#[bridge::export]
pub unsafe extern "system" fn CreateIconIndirect(info: *const IconInfo) -> u64 {
    let info = &*info;
    let read = |bitmap: u64| {
        let (width, height) = bitmap_size(bitmap)?;
        let count = i64::from(width) * i64::from(height);
        let mut pixels = alloc::vec![0; if (1..1 << 20).contains(&count) { count as usize } else { return None }];
        (NyuCopyBitmap(bitmap, pixels.as_mut_ptr(), width, height) != 0).then_some((width, height, pixels))
    };
    let Some((width, mut height, mask)) = read(client::sign(info.mask)) else { return fail(ERROR_INVALID_PARAMETER) as u64 };
    let mut pixels = match read(client::sign(info.color)) {
        Some((w, h, pixels)) if (w, h) == (width, height) => pixels,
        Some(_) => return fail(ERROR_INVALID_PARAMETER) as u64,
        // Schwarz und weiß: Unter der Maske steht das Bild.
        None => {
            height /= 2;
            mask[(width * height) as usize..].to_vec()
        }
    };
    if pixels.iter().all(|pixel| pixel >> 24 == 0) {
        pixels.iter_mut().zip(&mask).for_each(|(pixel, mask)| *pixel |= if mask & 1 == 0 { 0xff00_0000 } else { 0 });
    }
    let hot = (info.icon == 0).then_some((info.hot[0], info.hot[1]));
    add(Icon { width, height, pixels, hot, source: None, fine: None })
}
#[bridge::export]
pub unsafe extern "system" fn CreateIconFromResourceEx(bytes: *const u8, size: u32, icon: i32, _version: u32, _width: i32,
    _height: i32, _flags: u32) -> u64 {
    let bytes = core::slice::from_raw_parts(bytes, size as usize);
    let skip = if icon != 0 { 0 } else { 4 };
    match bytes.get(skip..).and_then(|bytes| decode(bytes, true)) {
        Some(found) => add(Icon { hot: if icon != 0 { None } else { word(bytes, 0).zip(word(bytes, 2)) }, ..found }),
        None => fail(ERROR_INVALID_PARAMETER) as u64,
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreateIconFromResource(bytes: *const u8, size: u32, icon: i32, version: u32) -> u64 {
    CreateIconFromResourceEx(bytes, size, icon, version, 0, 0, 0)
}
#[bridge::export]
pub unsafe extern "system" fn DrawIconEx(dc: u64, x: i32, y: i32, handle: u64, width: i32, height: i32, _step: u32,
    brush: u64, flags: u32) -> i32 {
    let Some(icon) = get(handle) else { return fail(1402) };
    let size = |wanted: i32, own: i32| if wanted != 0 { wanted } else if flags & 8 != 0 { 32 } else { own };
    let area = Rect::sized(x, y, size(width, icon.width), size(height, icon.height));
    if brush != 0 {
        draw::FillRect(dc, &area, brush);
    }
    let (width, height, pixels) = icon.best();
    // Auf einem Bildschirm mit 150 % sind 24 Punkte 36 echte.
    let side = area.width() * NyuPercent(dc).max(1) / 100;
    if width == height && area.width() == area.height() && (1..=width).contains(&side) {
        let mut all = grafik::icon::scaled(width, height, pixels, side);
        // Das gilt nur in Programmen, die bei Dunkel mitmachen.
        if grafik::is_dark() {
            grafik::icon::rim(&mut all);
        }
        NyuDrawPixels(dc, &area, all.as_ptr(), side, side);
    } else {
        NyuDrawPixels(dc, &area, pixels.as_ptr(), width, height);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn DrawIcon(dc: u64, x: i32, y: i32, handle: u64) -> i32 {
    DrawIconEx(dc, x, y, handle, 0, 0, 0, 0, 0xb)
}
/// Das erste Symbol aus der Datei des laufenden Programms, 0 = es hat keins
fn own_icon() -> u64 {
    const UNKNOWN: u64 = u64::MAX;
    static OWN: AtomicU64 = AtomicU64::new(UNKNOWN);
    let known = OWN.load(Relaxed);
    if known != UNKNOWN {
        return known;
    }
    let (mut path, mut icon) = ([0u16; 1024], [0 as nt::Word; 1]);
    let found = unsafe {
        client::kernel32::GetModuleFileNameW(0, path.as_mut_ptr(), 1023);
        crate::extract::PrivateExtractIconsW(path.as_ptr(), 0, 48, 48, icon.as_mut_ptr(), core::ptr::null_mut(), 1, 0)
    };
    let own = if matches!(found, 1..=0xffff) { u64::from(icon[0]) } else { 0 };
    OWN.store(own, Relaxed);
    own
}
/// Zeigt das Symbol des Fensters in der Taskleiste. Das große zählt zuerst, das des Fensters vor dem seiner Klasse.
pub fn show_icon(window: u64) {
    let (kernel, choices) = match state().windows.get(&window) {
        Some(w) if w.kernel != 0 && w.parent == 0 => (w.kernel, [w.icons[1], w.class.icon, w.icons[0], w.class.small_icon]),
        _ => return,
    };
    let side = system::finest().size(nt::window::ICON_SIDE);
    // Ohne eigenes Symbol zählt das des Programms, etwa bei einer einzelnen Frage.
    let pixels = choices.into_iter().find_map(get).or_else(|| get(own_icon())).map(|icon| {
        let (width, height, pixels) = icon.best();
        grafik::icon::scaled(width, height, pixels, side)
    });
    unsafe { NyuSetWindowIcon(kernel, pixels.as_ref().map_or(core::ptr::null(), |pixels| pixels.as_ptr()), side as u32) };
}
/// Das Symbol als Quadrat mit dieser Seite und der Durchsichtigkeit oben, für den Infobereich in `shell32`. 0 = das gibt es nicht
#[bridge::export]
pub unsafe extern "system" fn NyuIconPixels(handle: u64, pixels: *mut u32, side: i32) -> i32 {
    let Some(icon) = get(handle).filter(|_| (1..=256).contains(&side)) else { return 0 };
    let (width, height, own) = icon.best();
    let all = grafik::icon::scaled(width, height, own, side);
    core::ptr::copy_nonoverlapping(all.as_ptr(), pixels, all.len());
    1
}
/// Breite und Höhe eines Symbols
pub fn icon_size(handle: u64) -> Option<(i32, i32)> {
    ICONS.lock().get(&handle).map(|icon| (icon.width, icon.height))
}
/// Bild in einem Quadrat mit dieser Seite, kleine bleiben, wie sie sind.
pub unsafe fn draw_bitmap(dc: u64, bitmap: u64, x: i32, y: i32, side: i32) {
    let Some((width, height)) = bitmap_size(bitmap) else { return };
    let (width, height) = (width.min(side), height.min(side));
    NyuDrawBitmap(dc, &Rect::sized(x + (side - width) / 2, y + (side - height) / 2, width, height), bitmap);
}
pub unsafe fn bitmap_size(bitmap: u64) -> Option<(i32, i32)> {
    const SIZE: i32 = 16 + 2 * size_of::<nt::Word>() as i32; // BITMAP
    let mut about = [0i32; 8];
    (GetObjectW(bitmap, SIZE, about.as_mut_ptr().cast()) == SIZE).then_some((about[1], about[2]))
}
/// Aus zwei Bildern: Wo die Maske 1 ist, scheint der Hintergrund durch. Zeilen sind auf 16 Bit gerundet.
/// Bringen die Farben selbst eine Durchsichtigkeit mit, zählt wie bei Windows nur sie.
unsafe fn from_bits(size: (i32, i32), bits: u32, mask: *const u8, color: *const u8, hot: Option<(u32, u32)>) -> u64 {
    let (width, height) = size;
    let fits = (1..=1024).contains(&width) && (1..=1024).contains(&height) && matches!(bits, 1 | 24 | 32);
    if !fits || mask.is_null() || color.is_null() {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    let row = |bits: u32| (width as usize * bits as usize).div_ceil(16) * 2;
    let bit = |bytes: *const u8, x: usize, y: usize| bytes.add(y * row(1) + x / 8).read() >> (7 - x % 8) & 1 != 0;
    if bits == 32 {
        let own: Vec<u32> = (0..(width * height) as usize).map(|at| color.cast::<u32>().add(at).read_unaligned()).collect();
        if own.iter().any(|pixel| pixel >> 24 != 0) {
            return add(Icon { width, height, pixels: own, hot, source: None, fine: None });
        }
    }
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height as usize {
        for x in 0..width as usize {
            let shown = match bits {
                1 => if bit(color, x, y) { 0xff_ffff } else { 0 },
                _ => {
                    let at = color.add(y * row(bits) + x * bits as usize / 8);
                    u32::from_le_bytes([at.read(), at.add(1).read(), at.add(2).read(), 0])
                }
            };
            pixels.push(if bit(mask, x, y) { shown } else { 0xff00_0000 | shown });
        }
    }
    add(Icon { width, height, pixels, hot, source: None, fine: None })
}
#[bridge::export]
pub unsafe extern "system" fn CreateIcon(_module: u64, width: i32, height: i32, planes: u8, bits: u8, mask: *const u8, color: *const u8) -> u64 {
    from_bits((width, height), u32::from(planes) * u32::from(bits), mask, color, None)
}
#[bridge::export]
pub unsafe extern "system" fn CreateCursor(_module: u64, x: i32, y: i32, width: i32, height: i32, mask: *const u8, color: *const u8) -> u64 {
    from_bits((width, height), 1, mask, color, Some((x as u32, y as u32)))
}
