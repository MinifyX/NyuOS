// SPDX-License-Identifier: GPL-2.0-or-later
//! Selten gebrauchtes, das vor allem Browser wissen wollen: was ein Thread gerade tut, welcher Zeiger zu sehen ist, Tastaturbelegungen.
//! Und was es bei uns nicht gibt, mit der Absage, die Windows ohne solche Geräte gibt.
use crate::*;

/// CURSORINFO
#[repr(C)]
pub struct CursorInfo {
    size: u32,
    flags: u32,
    cursor: nt::Word,
    place: Point,
}
#[bridge::export]
pub unsafe extern "system" fn GetCursorInfo(info: *mut CursorInfo) -> i32 {
    if info.is_null() || (*info).size as usize != size_of::<CursorInfo>() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let shown = input::is_cursor_shown();
    let mut place = Point::default();
    input::GetCursorPos(&mut place);
    let cursor = if shown { input::GetCursor() } else { 0 };
    info.write(CursorInfo { size: (*info).size, flags: shown.into(), cursor: cursor as nt::Word, place });
    1
}

/// Wann zuletzt jemand Maus oder Tasten benutzt hat, auf die Sekunde genau, siehe `MODE_TOUCHED`
#[bridge::export]
pub unsafe extern "system" fn GetLastInputInfo(info: *mut [u32; 2]) -> i32 {
    if info.is_null() || (*info)[0] != 8 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut state = [0; nt::window::MODE_WORDS];
    let status = NyuQueryMode(&mut state);
    if status != nt::Status::SUCCESS {
        done(status);
        return 0;
    }
    (*info)[1] = state[nt::window::MODE_TOUCHED].wrapping_mul(1000);
    1
}

/// GUITHREADINFO
#[repr(C)]
pub struct ThreadInfo {
    size: u32,
    flags: u32,
    /// Aktiv, mit Tastatur, hält die Maus fest, Menü, wird gezogen, mit Schreibmarke
    windows: [nt::Word; 6],
    caret: Rect,
}
/// Nur für Threads des eigenen Programms, bei 0 für den vorn.
#[bridge::export]
pub unsafe extern "system" fn GetGUIThreadInfo(id: u32, info: *mut ThreadInfo) -> i32 {
    if info.is_null() || (*info).size as usize != size_of::<ThreadInfo>() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let id = if id == 0 { window::GetWindowThreadProcessId(window::GetForegroundWindow(), core::ptr::null_mut()) } else { id };
    let state = state();
    let Some(queue) = state.threads.get(&id) else { return fail(ERROR_INVALID_PARAMETER) };
    let owned = |window: &u64| state.windows.get(window).is_some_and(|window| window.thread == id);
    let capture = Some(state.capture).filter(owned).unwrap_or(0);
    let (caret, area, blinks) = queue.caret.info();
    let windows = [queue.active, queue.focus, capture, 0, 0, caret].map(|window| window as nt::Word);
    info.write(ThreadInfo { size: (*info).size, flags: blinks.into(), windows, caret: area });
    1
}
/// Hat dieser Thread mit Fenstern zu tun? Wer mit einer 1 fragt, macht ihn dazu, das kann bei uns jeder.
#[bridge::export]
pub extern "system" fn IsGUIThread(convert: i32) -> i32 {
    (convert != 0 || state().threads.contains_key(&thread())).into()
}

// ---- Tastaturbelegungen ----

/// Acht Hexziffern, Deutsch ist `00000407`.
fn layout_name() -> alloc::string::String {
    alloc::format!("{:08x}", keys::current().id)
}
#[bridge::export]
pub unsafe extern "system" fn GetKeyboardLayoutNameW(name: *mut u16) -> i32 {
    give(&encode(&layout_name()), name, 9);
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetKeyboardLayoutNameA(name: *mut u8) -> i32 {
    give(layout_name().as_bytes(), name, 9);
    1
}
/// Damit lässt sich rechnen (`ToUnicodeEx`), umgestellt wird nichts.
fn load(name: &[u8]) -> u64 {
    let id = core::str::from_utf8(name).ok().and_then(|name| u32::from_str_radix(name, 16).ok());
    id.and_then(nt::keyboard::Layout::find).map_or_else(|| fail(2) as u64, keys::handle)
}
#[bridge::export]
pub unsafe extern "system" fn LoadKeyboardLayoutA(name: *const u8, _flags: u32) -> u64 {
    if name.is_null() { fail(ERROR_INVALID_PARAMETER) as u64 } else { load(slice(name)) }
}
#[bridge::export]
pub unsafe extern "system" fn LoadKeyboardLayoutW(name: *const u16, _flags: u32) -> u64 {
    if name.is_null() { fail(ERROR_INVALID_PARAMETER) as u64 } else { load(&narrow(slice(name))) }
}

// ---- Der Rest ----

/// Ohne Bewegung, das Ergebnis ist dasselbe.
#[bridge::export]
pub unsafe extern "system" fn AnimateWindow(window: u64, _time: u32, flags: u32) -> i32 {
    const HIDE: u32 = 0x1_0000;
    const ACTIVATE: u32 = 0x2_0000;
    if !state().windows.contains_key(&window) {
        return fail(ERROR_INVALID_WINDOW);
    }
    let show = if flags & HIDE != 0 { 0 } else if flags & ACTIVATE != 0 { 5 } else { 8 };
    window::ShowWindow(window, show);
    1
}
/// Einsperren lässt sich die Maus nicht, freilassen schon.
#[bridge::export]
pub extern "system" fn ClipCursor(area: *const Rect) -> i32 {
    if area.is_null() { 1 } else { fail(ERROR_ACCESS_DENIED) }
}
/// Die Maus darf also immer überall hin, wo ein Bildschirm ist.
#[bridge::export]
pub unsafe extern "system" fn GetClipCursor(area: *mut Rect) -> i32 {
    if area.is_null() {
        return fail(998); // ERROR_NOACCESS
    }
    let [left, top, wide, high] = [76, 77, 78, 79].map(|index| crate::system::GetSystemMetrics(index));
    area.write(Rect::sized(left, top, wide, high));
    1
}
/// Fenster nebeneinander einrasten gibt es noch nicht.
#[bridge::export]
pub extern "system" fn IsWindowArranged(_window: u64) -> i32 {
    0
}
/// AR_NOT_SUPPORTED: Der Bildschirm dreht sich nicht mit.
#[bridge::export]
pub unsafe extern "system" fn GetAutoRotationState(state: *mut u32) -> i32 {
    if state.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    state.write(0x20);
    1
}

macro_rules! refuse {
    ($($error:expr => $result:ty = $value:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $result {
            set_last_error($error);
            $value
        }
    )*)* };
}
const NOT_SUPPORTED: u32 = 50;
const INVALID_HANDLE: u32 = 6;
/// Die Oberfläche zeichnet der Kernel, kein Fenster eines Programms. Windows antwortet genauso, wenn keine Oberfläche läuft.
#[bridge::export]
pub extern "system" fn GetShellWindow() -> u64 {
    0
}
refuse! {
    // Wie viele Fenster und Zeichenobjekte ein Programm hat, zählt niemand.
    NOT_SUPPORTED => u32 = 0 => GetGuiResources(2);
    // Ohne einen Grafiktreiber nach dem Modell von Vista antwortet Windows genauso. Der Fehler ist auch das Ergebnis.
    NOT_SUPPORTED => u32 = NOT_SUPPORTED => GetDisplayConfigBufferSizes(3) QueryDisplayConfig(6) DisplayConfigGetDeviceInfo(1);
    // Hilfe zu einzelnen Fenstern gibt es seit Vista nicht mehr.
    NOT_SUPPORTED => i32 = 0 => SetWindowContextHelpId(2);
    // Einem Programm Tasten und Klicks unterschieben, das geht nicht.
    ERROR_ACCESS_DENIED => u32 = 0 => SendInput(3);
    ERROR_ACCESS_DENIED => i32 = 0 => SetCursorPos(2) SetSysColors(3) InjectSyntheticPointerInput(3);
    NOT_SUPPORTED => u64 = 0 => CreateSyntheticPointerDevice(3);
    // Finger, Stifte und Gesten
    NOT_SUPPORTED => i32 = 0 => RegisterTouchWindow(2) GetPointerType(2) GetPointerInfo(2) GetPointerPenInfo(2) GetPointerTouchInfo(2) InitializeTouchInjection(2) InjectTouchInput(2) GetPointerFrameTouchInfo(3) SetGestureConfig(5)
        GetPointerDevice(2) GetPointerDevices(2) RegisterPointerDeviceNotifications(2);
    INVALID_HANDLE => i32 = 0 => GetTouchInputInfo(4) CloseTouchInputHandle(1) GetGestureInfo(2) CloseGestureInfoHandle(1);
    NOT_SUPPORTED => i32 = 0 => SetDisplayAutoRotationPreferences(1) GetDisplayAutoRotationPreferences(1);
    // Erfahren, wann Fenster anderer Programme auf- und zugehen: Das geht niemanden etwas an.
    ERROR_ACCESS_DENIED => i32 = 0 => RegisterShellHookWindow(2) DeregisterShellHookWindow(2);
    // Wo ein Stift oder Finger im Fenster eines anderen Programms gerade ist
    NOT_SUPPORTED => i32 = 0 => GetPointerInputTransform(3);
    // Mäuse und Tastaturen einzeln unterscheiden
    NOT_SUPPORTED => i32 = 0 => RegisterRawInputDevices(3) EnableMouseInPointer(1);
    // The mouse keeps its own messages.
    0 => i32 = 0 => IsMouseInPointerEnabled(0);
    NOT_SUPPORTED => u32 = u32::MAX => GetRawInputDeviceList(3) GetRawInputData(5) GetRawInputDeviceInfoA(4) GetRawInputDeviceInfoW(4);
    // Meldungen über Geräte und Strom, und was in fremden Fenstern geschieht
    NOT_SUPPORTED => u64 = 0 => RegisterDeviceNotificationW(3) RegisterPowerSettingNotification(3) RegisterSuspendResumeNotification(2) SetWinEventHook(7);
    // The window for switching between programs belongs to the kernel, no program ever has a handle to it.
    INVALID_HANDLE => i32 = 0 => GetAltTabInfoW(5) GetAltTabInfoA(5);
    0 => u64 = 0 => DefRawInputProc(3);
    INVALID_HANDLE => i32 = 0 => UnregisterDeviceNotification(1) UnregisterPowerSettingNotification(1) UnregisterSuspendResumeNotification(1) UnhookWinEvent(1) UnloadKeyboardLayout(1);
    // Andere Programme erreicht hier niemand.
    NOT_SUPPORTED => i32 = 0 => PrintWindow(3) BroadcastSystemMessageW(5) BroadcastSystemMessageA(5) BroadcastSystemMessageExW(6) BroadcastSystemMessageExA(6);
    // Doppelklick und Tasten der Maus gelten für alle Programme, einzeln stellt sie keines um.
    ERROR_ACCESS_DENIED => i32 = 0 => SetDoubleClickTime(1) SwapMouseButton(1);
    // Der Austausch über DDE läuft über Nachrichten zwischen Programmen, die gibt es hier nicht. DMLERR_SYS_ERROR
    NOT_SUPPORTED => u32 = 0x400f => DdeInitializeA(4) DdeInitializeW(4) DdeGetLastError(1);
    NOT_SUPPORTED => u64 = 0 => DdeAccessData(2) DdeClientTransaction(8) DdeConnect(4) DdeCreateDataHandle(7) DdeCreateStringHandleA(3) DdeCreateStringHandleW(3) DdeFreeDataHandle(1) DdeNameService(4);
    NOT_SUPPORTED => u32 = 0 => DdeGetData(4) DdeQueryConvInfo(3) DdeQueryStringA(5) DdeQueryStringW(5);
    NOT_SUPPORTED => i32 = 0 => DdeAbandonTransaction(3) DdeDisconnect(1) DdeFreeStringHandle(2) DdeUnaccessData(1) DdeUninitialize(1);
    // Wohin ein Menü neben einem Punkt passt, rechnen nur unsere eigenen Menüs aus.
    NOT_SUPPORTED => i32 = 0 => CalculatePopupWindowPosition(5);
    // Listen mit Dateien füllt heute jedes Programm selbst.
    NOT_SUPPORTED => i32 = 0 => DlgDirListA(5) DlgDirListW(5) DlgDirSelectExA(4) DlgDirSelectExW(4) DrawStateA(10) DrawStateW(10);
}
/// Ob ein Fenster hängt, sieht nur der Kernel, und der verrät es fremden Programmen nicht. Er fragt selbst, wenn jemand es schließen will.
#[bridge::export]
pub extern "system" fn IsHungAppWindow(_window: u64) -> i32 {
    0
}
/// None can be registered, so the list is always empty.
#[bridge::export]
pub unsafe extern "system" fn GetRegisteredRawInputDevices(_devices: *mut u8, count: *mut u32, _size: u32) -> u32 {
    if count.is_null() {
        set_last_error(87);
        return u32::MAX;
    }
    count.write(0);
    0
}
