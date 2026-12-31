// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragen an das System
use crate::{gdi::{GetObjectA, GetObjectW, GetStockObject}, *};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use nt::{lock::*, window::TINTED};

/// Höchstens so viele ms zwischen zwei Klicks
pub const DOUBLE_CLICK: u32 = 500;
/// Handle des Hauptbildschirms, die anderen folgen im Abstand von zwei.
const MONITOR: u64 = 0x10001;
const TO_NULL: u32 = 0;
const TO_PRIMARY: u32 = 1;

/// Ein Bildschirm, alles in unseren Punkten, nur `size` in echten
#[derive(Clone, Copy)]
pub struct Screen {
    pub area: Rect,
    pub work: Rect,
    pub size: [u32; 2],
}
/// Alle Bildschirme, der Hauptbildschirm zuerst
pub fn screens() -> Vec<Screen> {
    let mut list = [[0i32; nt::window::SCREEN_WORDS]; nt::window::MOST_SCREENS];
    unsafe { NyuQueryScreens(&mut list) };
    let rect = |at: &[i32]| Rect::new(at[0], at[1], at[2], at[3]);
    list.iter().filter(|entry| entry[2] > entry[0]).map(|entry| Screen { area: rect(entry), work: rect(&entry[4..]), size: [entry[8] as u32, entry[9] as u32] }).collect()
}
/// Der, auf dem das meiste davon liegt, sonst der nächste, und ob es ihn überhaupt berührt
fn nearest(screens: &[Screen], rect: &Rect) -> (usize, bool) {
    // Ohne Fläche zählt der Punkt.
    let rect = &Rect::new(rect.left, rect.top, rect.right.max(rect.left + 1), rect.bottom.max(rect.top + 1));
    let share = |area: &Rect| {
        let both = area.meet(rect);
        i64::from(both.width().max(0)) * i64::from(both.height().max(0))
    };
    let apart = |area: &Rect| {
        let gap = |low: i32, high: i32, from: i32, to: i32| (i64::from(from) - i64::from(high)).max(i64::from(low) - i64::from(to)).clamp(0, 1 << 30);
        let (x, y) = (gap(area.left, area.right, rect.left, rect.right), gap(area.top, area.bottom, rect.top, rect.bottom));
        x * x + y * y
    };
    let at = (0..screens.len()).min_by_key(|&at| (-share(&screens[at].area), apart(&screens[at].area))).unwrap_or(0);
    (at, screens.get(at).is_some_and(|screen| share(&screen.area) > 0))
}
/// Platz ohne Taskleiste auf dem Bildschirm, auf dem dieses Stück liegt
pub fn work_near(rect: &Rect) -> Rect {
    let screens = screens();
    screens.get(nearest(&screens, rect).0).map_or_else(work_area, |screen| screen.work)
}

/// Aufbau siehe `INFO_WORDS`
pub fn desktop() -> [u32; nt::window::INFO_WORDS] {
    let mut info = [0; nt::window::INFO_WORDS];
    unsafe { NtUserGetDesktopInfo(&mut info) };
    info
}
/// Wie fein der feinste Bildschirm ist. Dafür reichen Symbole dann auf jedem.
pub fn finest() -> grafik::Scale {
    let mut list = [[0i32; nt::window::SCREEN_WORDS]; nt::window::MOST_SCREENS];
    unsafe { NyuQueryScreens(&mut list) };
    grafik::Scale::new(list.iter().map(|entry| entry[10]).max().unwrap_or(0).max(100))
}
/// Farbe der wichtigsten Aktion, 0 = noch nicht gefragt. Beim Zeichnen langer Listen wäre jedes Mal fragen zu langsam.
static ACCENT: AtomicU32 = AtomicU32::new(0);
pub fn accent() -> u32 {
    match ACCENT.load(Relaxed) {
        0 => {
            let tint = desktop()[19];
            let accent = grafik::accent((tint & TINTED != 0).then_some(tint & 0xff_ffff));
            ACCENT.store(accent | TINTED, Relaxed);
            accent
        }
        known => known & 0xff_ffff,
    }
}
/// Macht dieses Programm bei Gedämpft und Dunkel mit? Fremde bleiben hell, für sie sind die Systemfarben von Windows gemacht.
static FOLLOWS: AtomicBool = AtomicBool::new(false);
/// Ab jetzt macht es mit.
#[bridge::export]
pub extern "system" fn NyuUseShade() {
    if !FOLLOWS.swap(true, Relaxed) {
        unsafe { client::ntdll::NyuSetOption(nt::option::OPTION_SHADE_TELL, 1) };
        forget_accent();
    }
}
/// Stufe, in der dieses Programm gerade zeichnet, siehe `grafik::shade`
#[bridge::export]
pub extern "system" fn NyuShade() -> u32 {
    grafik::shade::shade()
}
/// Die Farbe, die der Benutzer für NyuOS gewählt hat, mit `TINTED`. Sonst 0
#[bridge::export]
pub extern "system" fn NyuTint() -> u32 {
    let tint = desktop()[19];
    if tint & TINTED != 0 { tint } else { 0 }
}
/// Der Benutzer hat eine andere gewählt, oder es ist heller oder dunkler geworden.
pub fn forget_accent() {
    grafik::set_shade(if FOLLOWS.load(Relaxed) { desktop()[26] } else { 0 });
    ACCENT.store(0, Relaxed);
    draw::forget_brushes();
}
fn screen() -> [i32; 2] {
    let info = desktop();
    [info[0] as i32, info[1] as i32]
}
/// Bildschirm ohne Taskleiste
pub fn work_area() -> Rect {
    let info = desktop();
    let [bottom, left, top, right] = [2, 20, 21, 22].map(|at| info[at] as i32);
    Rect::new(left, top, right, bottom)
}
#[bridge::export]
pub extern "system" fn GetDoubleClickTime() -> u32 {
    DOUBLE_CLICK
}
#[bridge::export]
pub extern "system" fn GetSystemMetrics(index: i32) -> i32 {
    let title = nt::window::TITLE_BAR;
    match index {
        0 => screen()[0],
        1 => screen()[1],
        // Alle Bildschirme zusammen
        76..=79 => {
            let all = screens().iter().fold(Rect::new(0, 0, screen()[0], screen()[1]), |all, screen| all.join(&screen.area));
            [all.left, all.top, all.width(), all.height()][index as usize - 76]
        }
        16 | 61 => work_area().width(),
        17 | 62 => work_area().height() - if index == 17 { title } else { 0 },
        2 | 3 | 9 | 10 | 20 | 21 => frame::BAR,
        4 | 31 => title,
        5 | 6 | 7 | 8 => 1,     // Rahmen
        11 | 12 | 13 | 14 => 32, // Symbole und Zeiger
        15 => menu::BAR_HEIGHT,
        19 | 75 => 1,           // Maus mit Rad vorhanden
        28 | 34 => 136,
        29 | 35 => 39,
        // Größer als alle Bildschirme zusammen wird ein Fenster nicht.
        59 | 60 => GetSystemMetrics(index + 19) + 2 * GetSystemMetrics(32),
        30 => grafik::theme::TITLE_BUTTON,
        32 | 33 => 1,
        36 | 37 => 4,           // Doppelklick, Ziehen
        38 | 39 => 75,          // Abstand der Symbole
        47 | 57 => 160,         // Verkleinerte Fenster, sie liegen links oben
        48 | 58 => 28,
        56 => 8,
        43 => 3,                // Maustasten
        45 | 46 => frame::ROUND_BORDER,
        49 | 50 => 16,
        68 | 69 => 4,
        80 => screens().len() as i32,
        81 => 1,
        _ => 0,
    }
}
#[bridge::export]
pub extern "system" fn GetSystemMetricsForDpi(index: i32, _dpi: u32) -> i32 {
    GetSystemMetrics(index)
}
#[bridge::export]
pub unsafe extern "system" fn SystemParametersInfoW(action: u32, number: u32, target: *mut u8, _change: u32) -> i32 {
    parameters(action, number, target, true)
}
#[bridge::export]
pub unsafe extern "system" fn SystemParametersInfoA(action: u32, number: u32, target: *mut u8, _change: u32) -> i32 {
    parameters(action, number, target, false)
}
/// Nur für die Angaben mit Schriften, wie bei Windows
#[bridge::export]
pub unsafe extern "system" fn SystemParametersInfoForDpi(action: u32, number: u32, target: *mut u8, _change: u32,
    _dpi: u32) -> i32 {
    if !matches!(action, 0x1f | 0x29 | 0x2d) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    parameters(action, number, target, true)
}

/// LOGFONT der Systemschrift: Höhe, Breite, zwei Winkel, Stärke, acht Bytes, Name
unsafe fn system_font(bold: bool, wide: bool) -> Vec<u8> {
    let mut font = [0u8; 92];
    if wide {
        GetObjectW(GetStockObject(17), 92, font.as_mut_ptr());
    } else {
        GetObjectA(GetStockObject(17), 60, font.as_mut_ptr());
    }
    if bold {
        font[16..20].copy_from_slice(&700i32.to_le_bytes());
    }
    font[..if wide { 92 } else { 60 }].to_vec()
}
/// NONCLIENTMETRICS
unsafe fn metrics(wide: bool) -> Vec<u8> {
    let mut all = Vec::new();
    let numbers = |all: &mut Vec<u8>, indexes: &[i32]| {
        indexes.iter().for_each(|&index| all.extend(GetSystemMetrics(index).to_le_bytes()));
    };
    all.extend([0; 4]);
    numbers(&mut all, &[5, 2, 3, 30, 4]);
    all.extend(system_font(true, wide));
    numbers(&mut all, &[30, 4]);
    all.extend(system_font(true, wide));
    numbers(&mut all, &[30, 15]);
    // Menü, Statuszeile, Meldungen. Teile der Statuszeile sind oft fest bemessen, da passt die übliche Schrift nicht hinein.
    all.extend(system_font(false, wide));
    let mut small = system_font(false, wide);
    small[..4].copy_from_slice(&(-grafik::theme::SMALL_SIZE).to_le_bytes());
    all.extend(small);
    all.extend(system_font(false, wide));
    all.extend([0; 4]);
    all
}
/// Verbietet der Job dieses Programms etwas davon an der Oberfläche? Durchsetzen muss es der Kernel, hier geht es nur
/// um den richtigen Fehler.
pub fn is_forbidden(what: u32) -> bool {
    let mut forbidden = 0u32;
    // Ohne Job kommt ein Fehler, und dann ist nichts verboten.
    let _ = unsafe { NtQueryInformationJobObject(0, nt::job::SURFACE, (&raw mut forbidden).cast(), 4, core::ptr::null_mut()) };
    forbidden & what != 0
}
/// Ändert diese Nummer eine Einstellung, statt sie zu nennen? Die ersten liegen gemischt, ab 0x1000 sind es die ungeraden.
fn is_change(action: u32) -> bool {
    matches!(action, 0x2 | 0x4 | 0x6 | 0xb | 0xd | 0xf | 0x11 | 0x13 | 0x14 | 0x15 | 0x17 | 0x18 | 0x1a | 0x1c | 0x1d | 0x1e | 0x20 | 0x21 | 0x22 | 0x24 | 0x25
        | 0x2a | 0x2c | 0x2e | 0x2f | 0x31 | 0x33 | 0x35 | 0x37 | 0x39 | 0x3b | 0x3d | 0x3f | 0x41 | 0x43 | 0x45 | 0x47 | 0x49 | 0x4b | 0x4c | 0x4d | 0x4e
        | 0x51 | 0x55 | 0x57 | 0x58 | 0x5a | 0x5b | 0x5d | 0x61 | 0x63 | 0x65 | 0x67 | 0x69 | 0x6b | 0x6d | 0x6f | 0x71 | 0x75 | 0x77) || action >= 0x1000 && action % 2 == 1
}
fn moves() -> u32 {
    u32::from(desktop()[23] & nt::option::BAR_CALM == 0)
}
/// Für Angaben, die mit ihrer eigenen Länge beginnen: Stimmt sie, kommt der Rest dahinter.
unsafe fn sized(target: *mut u8, rest: &[u8]) -> i32 {
    if target.cast::<u32>().read_unaligned() as usize != rest.len() + 4 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    core::ptr::copy_nonoverlapping(rest.as_ptr(), target.add(4), rest.len());
    1
}
unsafe fn parameters(action: u32, number: u32, target: *mut u8, wide: bool) -> i32 {
    if is_change(action) && is_forbidden(nt::job::NO_PARAMETERS) {
        return fail(ERROR_ACCESS_DENIED);
    }
    match action {
        // SPI_GETNONCLIENTMETRICS. Vor Windows Vista fehlte die letzte Zahl, beide Längen gelten.
        0x29 => {
            let (all, size) = (metrics(wide), target.cast::<u32>().read_unaligned() as usize);
            if size != all.len() && size != all.len() - 4 {
                return fail(ERROR_INVALID_PARAMETER);
            }
            core::ptr::copy_nonoverlapping(all[4..].as_ptr(), target.add(4), size - 4);
        }
        // SPI_GETICONTITLELOGFONT
        0x1f => {
            let font = system_font(false, wide);
            if (number as usize) < font.len() {
                return fail(ERROR_INVALID_PARAMETER);
            }
            core::ptr::copy_nonoverlapping(font.as_ptr(), target, font.len());
        }
        // Hoher Kontrast: aus. Dahinter stehen Schalter und Name.
        0x42 => target.add(4).cast::<u32>().write(0),
        // Schaltflächen am Mausrad quer, geglättete Schrift, Inhalt beim Ziehen, Unterstriche in Menüs immer
        0x6c => target.cast::<u32>().write(3),
        0x4a | 0x26 | 0x100a => target.cast::<u32>().write(1),
        // ClearType an, Farbstreifen rot zuerst. Ohne diese Antworten setzt Firefox jedes Zeichen auf ganze Bildpunkte, und die Abstände werden ungleich.
        0x1048 | 0x2012 => target.cast::<u32>().write(1),
        0x200a => target.cast::<u32>().write(2),
        // Kontrast der Glättung, die Vorgabe von Windows
        0x200c => target.cast::<u32>().write(1400),
        // Menüs, Listen, Hinweise und Inhalt von Fenstern bewegen sich, außer der Benutzer will weniger davon. Browser lassen danach auch Seiten ruhen.
        0x1002 | 0x1004 | 0x1006 | 0x1012 | 0x1014 | 0x1016 | 0x1018 | 0x1042 => target.cast::<u32>().write(moves()),
        // ANIMATIONINFO: dasselbe beim Verkleinern, mit der Größe davor
        0x48 => return sized(target, &moves().to_le_bytes()),
        // Flache Menüs
        0x103e => target.cast::<u32>().write(1),
        // So weit darf die Maus wandern und so lange muss sie bleiben, damit sie verweilt
        0x62 | 0x64 => target.cast::<u32>().write(crate::input::HOVER_AREA as u32),
        0x66 => target.cast::<u32>().write(crate::input::HOVER_TIME),
        // Menüs rechtsbündig, Bildschirmleser, Bildschirmschoner: nichts davon
        0x1b | 0x46 | 0x10 | 0x72 => target.cast::<u32>().write(0),
        // Bildschirm ohne Taskleiste
        0x30 => target.cast::<Rect>().write(work_area()),
        // Breite des Schreibstrichs. Firefox fragt nicht danach und zeichnet immer einen Punkt.
        0x2006 => target.cast::<u32>().write(crate::input::CARET_WIDTH as u32),
        // Rand um das Feld, das die Tastatur hat, und nach so vielen Millisekunden hört der Strich auf zu blinken
        0x200e | 0x2010 => target.cast::<u32>().write(1),
        0x2022 => target.cast::<u32>().write(5000),
        // ICONMETRICS: Abstände der Symbole, langer Text bricht um, Schrift
        0x2d => {
            let mut all = [GetSystemMetrics(38), GetSystemMetrics(39), 1].map(i32::to_le_bytes).concat();
            all.extend(system_font(false, wide));
            return sized(target, &all);
        }
        // MINIMIZEDMETRICS: Verkleinerte Fenster liegen in der Leiste.
        0x2b => return sized(target, &[154, 0, 0, 8].map(u32::to_le_bytes).concat()),
        // Maus: keine Beschleunigung, mittleres Tempo. So lange warten Untermenüs.
        0x3 => target.cast::<[u32; 3]>().write_unaligned([0; 3]),
        0x70 => target.cast::<u32>().write(10),
        0x6a => target.cast::<u32>().write(400),
        // Tastatur: Das Wiederholen übernimmt sie selbst, nach einer halben Sekunde etwa elfmal in der Sekunde.
        0x16 => target.cast::<u32>().write(1),
        0xa => target.cast::<u32>().write(9),
        // Ton bei Fehlern, Rahmen, Umbruch unter Symbolen, Hervorheben unter der Maus, Schatten, Effekte überhaupt
        0x1 | 0x5 | 0x19 | 0x100e | 0x1022 | 0x1024 => target.cast::<u32>().write(1),
        // Lieber Tastatur, Zeiger springt zum Knopf, Verlauf in der Titelleiste, Schatten am Zeiger
        0x44 | 0x5f | 0x1008 | 0x1010 | 0x101a => target.cast::<u32>().write(0),
        // Zeilen je Raste am Mausrad
        0x68 => target.cast::<u32>().write(3),
        _ => return fail(ERROR_INVALID_PARAMETER),
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn MonitorFromWindow(window: u64, flags: u32) -> u64 {
    let mut frame = Rect::default();
    if window::GetWindowRect(window, &mut frame) == 0 {
        return if flags == TO_NULL { 0 } else { MONITOR };
    }
    pick(&frame, flags)
}
fn pick(rect: &Rect, flags: u32) -> u64 {
    match nearest(&screens(), rect) {
        (_, false) if flags == TO_NULL => 0,
        (_, false) if flags == TO_PRIMARY => MONITOR,
        (at, _) => MONITOR + 2 * at as u64,
    }
}
#[bridge::export]
pub extern "system" fn MonitorFromPoint(point: Point, flags: u32) -> u64 {
    pick(&Rect::new(point.x, point.y, point.x, point.y), flags)
}
#[bridge::export]
pub unsafe extern "system" fn MonitorFromRect(rect: *const Rect, flags: u32) -> u64 {
    pick(&*rect, flags)
}
/// MONITORINFO, die größere Fassung hat dahinter noch einen Namen.
#[repr(C)]
pub struct Monitor {
    size: u32,
    whole: Rect,
    work: Rect,
    flags: u32,
}
/// Liefert seinen Namen.
unsafe fn monitor(monitor: u64, info: *mut Monitor) -> Option<alloc::string::String> {
    let at = monitor.wrapping_sub(MONITOR);
    let Some(screen) = screens().get(at as usize / 2).copied().filter(|_| at % 2 == 0) else {
        fail(1461);
        return None;
    };
    ((*info).whole, (*info).work, (*info).flags) = (screen.area, screen.work, u32::from(at == 0));
    Some(modes::name(at as usize / 2))
}
#[bridge::export]
pub unsafe extern "system" fn GetMonitorInfoW(handle: u64, info: *mut Monitor) -> i32 {
    let Some(name) = monitor(handle, info) else { return 0 };
    if (*info).size >= 104 {
        give(&encode(&name), info.add(1).cast::<u16>(), 32);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetMonitorInfoA(handle: u64, info: *mut Monitor) -> i32 {
    let Some(name) = monitor(handle, info) else { return 0 };
    if (*info).size >= 72 {
        give(name.as_bytes(), info.add(1).cast::<u8>(), 32);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn EnumDisplayMonitors(dc: u64, clip: *const Rect,
    work: unsafe extern "system" fn(nt::Word, nt::Word, *mut Rect, nt::SignedWord) -> i32, parameter: i64) -> i32 {
    for (at, screen) in screens().iter().enumerate() {
        // Nur die, die das Stück berühren
        let mut area = if clip.is_null() { screen.area } else { screen.area.meet(&*clip) };
        if area.is_empty() {
            continue;
        }
        if work((MONITOR + 2 * at as u64) as nt::Word, dc as nt::Word, &mut area, parameter as nt::SignedWord) == 0 {
            return 0;
        }
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetDpiForWindow(window: u64) -> u32 {
    if crate::window::IsWindow(window) != 0 { 96 } else { fail(ERROR_INVALID_WINDOW) as u32 }
}
#[bridge::export]
pub extern "system" fn GetDpiForSystem() -> u32 {
    96
}
/// LAYOUT_RTL. Fenster spiegeln wir noch nicht, gemerkt wird es für die, die danach fragen.
static LAYOUT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[bridge::export]
pub extern "system" fn SetProcessDefaultLayout(layout: u32) -> i32 {
    if layout & !7 != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    LAYOUT.store(layout, core::sync::atomic::Ordering::Relaxed);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessDefaultLayout(layout: *mut u32) -> i32 {
    if layout.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    layout.write(LAYOUT.load(core::sync::atomic::Ordering::Relaxed));
    1
}
#[bridge::export]
pub extern "system" fn SetProcessDPIAware() -> i32 {
    1
}
/// Bei uns rechnet jedes Programm mit 96 dpi. Ob es sich auskennt, sagt das Programm selbst.
#[bridge::export]
pub extern "system" fn IsProcessDPIAware() -> i32 {
    // -1 und -5 heißen: kennt sich nicht aus.
    (!matches!(PROCESS_AWARE.load(core::sync::atomic::Ordering::Relaxed), 0 | -1 | -5)).into()
}
#[bridge::export]
pub extern "system" fn SetProcessDpiAwarenessContext(context: i64) -> i32 {
    // Einmal festgelegt, bleibt es dabei.
    if !AWARE.contains(&context) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if PROCESS_AWARE.compare_exchange(0, context as i32, Relaxed, Relaxed).is_ok() { 1 } else { fail(ERROR_ACCESS_DENIED) }
}
/// Was ein Programm über die Vergrößerung zu wissen glaubt: nichts, eine feste, eine je Bildschirm (zwei Fassungen), nichts mit scharfer Schrift.
/// Wir merken es uns nur, denn gerechnet wird überall mit 96.
const AWARE: core::ops::RangeInclusive<i64> = -5..=-1;
/// 0 = noch nichts gewählt
static PROCESS_AWARE: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
/// Abweichende Wahl einzelner Threads
static THREADS_AWARE: client::Mutex<Vec<(u32, i64)>> = client::Mutex::new(Vec::new());
#[bridge::export]
pub extern "system" fn GetThreadDpiAwarenessContext() -> i64 {
    let id = crate::thread();
    let own = THREADS_AWARE.lock().iter().find(|one| one.0 == id).map(|one| one.1);
    own.unwrap_or(match PROCESS_AWARE.load(Relaxed) {
        0 => -1,
        chosen => chosen.into(),
    })
}
/// Liefert die Wahl davor. 0 stellt die des Programms wieder her.
#[bridge::export]
pub extern "system" fn SetThreadDpiAwarenessContext(context: i64) -> i64 {
    if context != 0 && !AWARE.contains(&context) {
        return fail(ERROR_INVALID_PARAMETER).into();
    }
    let (old, id) = (GetThreadDpiAwarenessContext(), crate::thread());
    let mut all = THREADS_AWARE.lock();
    all.retain(|one| one.0 != id);
    if context != 0 {
        all.push((id, context));
    }
    old
}
#[bridge::export]
pub extern "system" fn AreDpiAwarenessContextsEqual(one: i64, other: i64) -> i32 {
    (one == other && AWARE.contains(&one)).into()
}
#[bridge::export]
pub extern "system" fn IsValidDpiAwarenessContext(context: i64) -> i32 {
    AWARE.contains(&context).into()
}
/// 0 kennt die Vergrößerung nicht, 1 nur die des Systems, 2 die jedes Bildschirms. WebView2 verlangt diese Funktion.
#[bridge::export]
pub extern "system" fn GetAwarenessFromDpiAwarenessContext(context: i64) -> i32 {
    match context {
        -1 | -5 => 0,
        -2 => 1,
        -3 | -4 => 2,
        _ => {
            fail(ERROR_INVALID_PARAMETER);
            -1
        }
    }
}
/// Punkte je Zoll, für die ein Programm zeichnet. 0, wenn es sich nach dem Bildschirm richtet.
#[bridge::export]
pub extern "system" fn GetDpiFromDpiAwarenessContext(context: i64) -> u32 {
    if matches!(context, -1 | -2 | -5) { 96 } else { 0 }
}
/// Die Wahl, unter der das Fenster entstand
#[bridge::export]
pub extern "system" fn GetWindowDpiAwarenessContext(window: u64) -> i64 {
    let own = crate::state().windows.get(&window).map(|window| window.aware);
    own.unwrap_or_else(|| crate::embedded::awareness(window))
}
#[bridge::export]
pub extern "system" fn EnableNonClientDpiScaling(window: u64) -> i32 {
    if crate::state().windows.contains_key(&window) { 1 } else { fail(ERROR_INVALID_WINDOW) }
}
/// Programme sehen immer dieselben Punkte wie der Bildschirm, umzurechnen gibt es nichts.
#[bridge::export]
pub unsafe extern "system" fn PhysicalToLogicalPointForPerMonitorDPI(window: u64, _point: *mut [i32; 2]) -> i32 {
    if crate::window::IsWindow(window) != 0 { 1 } else { fail(ERROR_INVALID_WINDOW) }
}
// `shcore`: dasselbe je Bildschirm. Die Vergrößerung macht das System, für Programme sind es immer 96 Punkte je Zoll.
#[bridge::export]
pub unsafe extern "system" fn GetDpiForMonitor(monitor: u64, kind: u32, across: *mut u32, down: *mut u32) -> u32 {
    if kind > 2 {
        return 0x8007_00a0;
    }
    if across.is_null() || down.is_null() {
        return 0x8007_01e7;
    }
    if monitor == 0 {
        return 0x8007_0006;
    }
    if kind == 2 {
        return 0x8007_0032; // die echte Dichte des Bildschirms
    }
    across.write(96);
    down.write(96);
    0
}
#[bridge::export]
pub unsafe extern "system" fn GetScaleFactorForMonitor(_monitor: u64, percent: *mut u32) -> u32 {
    if percent.is_null() {
        return 0x8007_0057;
    }
    percent.write(100);
    0
}
/// Was das Programm eingestellt hat, dazu 1. Einstellen darf es nur einmal.
#[bridge::export]
pub extern "system" fn SetProcessDpiAwareness(aware: u32) -> u32 {
    use core::sync::atomic::Ordering::Relaxed;
    if aware > 2 {
        return 0x8007_0057;
    }
    if PROCESS_AWARE.compare_exchange(0, -1 - aware as i32, Relaxed, Relaxed).is_ok() { 0 } else { 0x8007_0005 }
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessDpiAwareness(_process: u64, aware: *mut u32) -> u32 {
    if aware.is_null() {
        return 0x8007_0057;
    }
    aware.write(match PROCESS_AWARE.load(Relaxed) {
        0 | -1 | -5 => 0,
        -2 => 1,
        _ => 2,
    });
    0
}
/// Sperrt. Wie bei Windows kommt der Aufruf schon vorher zurück.
#[bridge::export]
pub unsafe extern "system" fn LockWorkStation() -> i32 {
    done(NyuEndSession(END_LOCK))
}
/// Abmelden, ausschalten oder neu starten. Mit Gewalt (`EWX_FORCE`) geht es nicht: Jedes Programm darf noch nach dem Speichern fragen.
#[bridge::export]
pub unsafe extern "system" fn ExitWindowsEx(flags: u32, _reason: u32) -> i32 {
    const SHUTDOWN: u32 = 1;
    const REBOOT: u32 = 2;
    const POWER_OFF: u32 = 8;
    const RESTART_APPS: u32 = 0x40;
    done(NyuEndSession(if flags & (REBOOT | RESTART_APPS) != 0 { END_RESTART } else if flags & (SHUTDOWN | POWER_OFF) != 0 { END_OFF } else { END_SIGN_OUT }))
}
/// Welcher Klang wozu gehört, weiß der Kernel. Er spielt ihn auch dann zu Ende, wenn das Programm gleich aufhört.
pub fn play(event: usize) -> bool {
    unsafe { client::ntdll::NyuControlSound(0, nt::sound::SOUND_PLAY, event as nt::Full) == nt::Status::SUCCESS }
}
#[bridge::export]
pub extern "system" fn MessageBeep(kind: u32) -> i32 {
    play(nt::sounds::of_message(kind));
    // Auch ohne Lautsprecher ist das unter Windows kein Fehler.
    1
}
static NAMES: Mutex<Vec<Vec<u16>>> = Mutex::new(Vec::new());
/// Name zu einer Nummer von `register`
pub fn name_of(number: u32) -> Option<Vec<u16>> {
    NAMES.lock().get(number.checked_sub(0xc000)? as usize).cloned()
}
/// Gleicher Name, gleiche Nummer. Gilt nur im Programm, andere bekommen ohnehin nichts.
pub fn register(name: Vec<u16>) -> u32 {
    let mut names = NAMES.lock();
    let at = names.iter().position(|other| *other == name).unwrap_or_else(|| {
        if names.len() < 0x4000 {
            names.push(name);
            return names.len() - 1;
        }
        names.len()
    });
    if at < 0x4000 { 0xc000 + at as u32 } else { 0 }
}
#[bridge::export]
pub unsafe extern "system" fn RegisterWindowMessageW(name: *const u16) -> u32 {
    register(slice(name).to_vec())
}
#[bridge::export]
pub unsafe extern "system" fn RegisterWindowMessageA(name: *const u8) -> u32 {
    register(wide(name))
}
