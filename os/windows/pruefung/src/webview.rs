// SPDX-License-Identifier: GPL-2.0-or-later
//! Was WebView2 und sein Installer zum Starten verlangen. Läuft genauso auf echtem Windows, `webview.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CloseHandle(handle: u64) -> i32;
    fn CreateBoundaryDescriptorW(name: *const u16, flags: u32) -> u64;
    fn AddSIDToBoundaryDescriptor(boundary: *mut Word, member: *const u8) -> i32;
    fn DeleteBoundaryDescriptor(boundary: u64);
    fn CreatePrivateNamespaceW(security: u64, boundary: u64, prefix: *const u16) -> u64;
    fn OpenPrivateNamespaceW(boundary: u64, prefix: *const u16) -> u64;
    fn ClosePrivateNamespace(space: u64, flags: u32) -> u8;
    fn CreateMutexW(security: u64, owned: i32, name: *const u16) -> u64;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn GetGeoInfoA(place: i32, kind: u32, buffer: *mut u8, size: i32, language: u16) -> i32;
    fn GetProcessWorkingSetSizeEx(process: u64, least: *mut usize, most: *mut usize, flags: *mut u32) -> i32;
    fn GlobalMemoryStatusEx(status: *mut nt::Full) -> i32;
    fn GetPhysicallyInstalledSystemMemory(size: *mut nt::Full) -> i32;
    fn GetCurrentPackagePath(length: *mut u32, path: *mut u16) -> u32;
    fn GetApplicationUserModelId(process: u64, size: *mut u32, buffer: *mut u16) -> u32;
    fn FindPackagesByPackageFamily(family: *const u16, filters: u32, count: *mut u32, names: *mut Word, length: *mut u32, buffer: *mut u16, properties: *mut u32) -> u32;
    fn OpenPackageInfoByFullName(full: *const u16, reserved: u32, package: *mut Word) -> u32;
    fn GetSystemPreferredUILanguages(flags: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn NtOpenFile(file: *mut Word, access: u32, attributes: *const Place, result: *mut [Word; 2], share: u32, options: u32) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetAwarenessFromDpiAwarenessContext(context: i64) -> i32;
    fn GetDpiFromDpiAwarenessContext(context: i64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const u8, size: u64, old: u64, old_size: u64) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn GetActiveObject(class: *const [u8; 16], reserved: *mut u8, object: *mut nt::Word) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> u64;
    fn CreateNamedPipeW(name: *const u16, mode: u32, kind: u32, most: u32, out: u32, into: u32, timeout: u32, security: *const [nt::Word; 3]) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, result: *mut *mut u8, size: *mut u32) -> i32;
}
/// Rechte für den Besitzer (`OW`): So gibt WebView2 seine Leitung zum Browser frei. Ein solcher Eintrag ersetzt, was ein Besitzer
/// sonst immer darf. Warten und Eigenschaften lesen darf hier jeder, `CreateFile` verlangt beides.
unsafe fn owner(out: &mut String) {
    for (at, rights) in ["(A;;GA;;;SY)", "(A;;GA;;;OW)", "(A;;GR;;;OW)", "(A;;GA;;;SY)(A;;GR;;;OW)(A;;GW;;;OW)", "(D;;0x2;;;OW)(A;;GA;;;OW)", "(A;IO;GA;;;OW)"].into_iter().enumerate() {
        *out += &format!("{rights}:");
        for access in [0x12_019b, 0x8000_0000, 0x2_0000, 0x4_0000, 0x8_0000u32] {
            let mut descriptor = null_mut();
            assert!(ConvertStringSecurityDescriptorToSecurityDescriptorW(crate::wide(&format!("D:(A;;0x100080;;;WD){rights}")).as_ptr(), 1, &mut descriptor, null_mut()) != 0);
            let security = [size_of::<[nt::Word; 3]>() as nt::Word, descriptor as nt::Word, 0];
            let name = crate::wide(&format!(r"\\.\pipe\pruefung-besitzer-{at}-{access:x}"));
            let pipe = CreateNamedPipeW(name.as_ptr(), 3, 0, 1, 512, 512, 0, &security);
            let file = CreateFileW(name.as_ptr(), access, 0, 0, 3, 0, 0);
            *out += &format!(" {access:x}={}", if file as nt::Word == nt::Word::MAX { GetLastError() } else { CloseHandle(file); 0 });
            CloseHandle(pipe);
        }
        *out += "\n";
    }
}
/// Was Edge erst holt, wenn es gebraucht wird. Fehlt dann eine einzige Funktion, beendet es sich.
const LATE: [(&str, &str); 24] = [
    ("advapi32", "EnumerateTraceGuids PerfCreateInstance PerfDeleteInstance PerfSetCounterRefValue PerfSetCounterSetInfo PerfStartProviderEx PerfStopProvider"),
    ("api-ms-win-core-psm-appnotify-l1-1-0", "RegisterAppStateChangeNotification UnregisterAppStateChangeNotification"),
    ("combase", "RoFailFastWithErrorContext"),
    ("credui", "SspiPromptForCredentialsW CredUIPromptForWindowsCredentialsW"),
    ("crypt32", "CertCreateSelfSignCertificate CertStrToNameW CryptEncodeObjectEx CryptExportPublicKeyInfo CryptSignAndEncodeCertificate"),
    ("d2d1", "1"),
    ("d3d12", "101"),
    ("dcomp", "DCompositionCreateDevice DCompositionCreateDevice3 DCompositionCreateSurfaceHandle"),
    ("esent", "JetCloseDatabase JetDetachDatabase2W JetEndSession JetGetSystemParameterW"),
    ("mfsensorgroup", "MFCreateSensorGroup"),
    ("mmdevapi", "17"),
    ("ole32", "CreateBindCtx StgOpenStorageOnILockBytes"),
    ("oleaut32", "35"),
    ("propsys", "PSFormatForDisplayAlloc PSGetPropertyDescriptionListFromString"),
    ("secur32", "SspiEncodeAuthIdentityAsStrings SspiFreeAuthIdentity SspiLocalFree"),
    ("shell32", "644 645 SHGetIDListFromObject"),
    ("shlwapi", "14 15 168 172 AssocCreate"),
    ("tbs", "Tbsi_GetDeviceInfo Tbsi_Get_TCG_Log_Ex Tbsip_Submit_Command"),
    ("user32", "CalculatePopupWindowPosition DdeAbandonTransaction OpenIcon PhysicalToLogicalPointForPerMonitorDPI keybd_event GetAwarenessFromDpiAwarenessContext"),
    ("wevtapi", "EvtCreateBookmark EvtFormatMessage EvtGetChannelConfigProperty EvtGetEventMetadataProperty EvtGetLogInfo EvtGetObjectArrayProperty EvtGetObjectArraySize"),
    ("wevtapi", "EvtGetPublisherMetadataProperty EvtNextChannelPath EvtNextEventMetadata EvtNextPublisherId EvtOpenChannelConfig EvtOpenChannelEnum EvtOpenEventMetadataEnum"),
    ("wevtapi", "EvtOpenLog EvtOpenPublisherEnum EvtOpenPublisherMetadata EvtSubscribe EvtUpdateBookmark"),
    ("wininet", "DeleteUrlCacheContainerW InternetFreeCookies InternetGetCookieEx2"),
    ("winusb", "WinUsb_ControlTransfer WinUsb_Initialize"),
];
unsafe fn find(library: u64, name: &str) -> u64 {
    match name.parse::<usize>() {
        Ok(number) => GetProcAddress(library, number as *const u8),
        Err(_) => GetProcAddress(library, format!("{name}\0").as_ptr()),
    }
}
unsafe fn late(out: &mut String) {
    for (library, names) in LATE {
        let module = LoadLibraryA(format!("{library}.dll\0").as_ptr());
        let missing: Vec<&str> = names.split(' ').filter(|name| find(module, name) == 0).collect();
        *out += &format!("spät {library}: {} fehlen {missing:?}\n", module != 0);
    }
    let mut object = 7;
    let answer = GetActiveObject(&[7; 16], null_mut(), &mut object);
    *out += &format!("laufendes Objekt: {answer:x} {object}\n");
    let shlwapi = LoadLibraryA(c"shlwapi.dll".as_ptr().cast());
    let languages = find(shlwapi, "15");
    for size in [0u32, 1, 3, 5, 6, 20] {
        let (mut text, mut room) = ([0u16; 32], size);
        let answer = bridge::call!(languages; unsafe extern "system" fn(*mut u16, *mut u32) -> u32; text.as_mut_ptr(), &mut room);
        let length = text.iter().position(|&unit| unit == 0).unwrap_or(0);
        *out += &format!("Sprache {size}: {answer:x} {room} {}\n", String::from_utf16_lossy(&text[..length]));
    }
    let (window, mut found) = (find(shlwapi, "172"), 5 as nt::Word);
    let answer = bridge::call!(window; unsafe extern "system" fn(u64, *mut nt::Word) -> u32; 0, &mut found);
    *out += &format!("Fenster von nichts: {answer:x} {found}\n");
}
/// Startet ein Programm mit der Regel, ob seine Kinder im Paket bleiben. Mit 2 startet WebView2 den Browser.
unsafe fn package_tree(rule: u32, length: u64) -> String {
    let (mut list, mut size, mut startup, mut made, mut code) = ([0 as nt::Word; 32], 32 * size_of::<nt::Word>() as u64, [0u64; 14], [0u64; 3], 0);
    InitializeProcThreadAttributeList(list.as_mut_ptr(), 1, 0, &mut size);
    SetLastError(0);
    if UpdateProcThreadAttribute(list.as_mut_ptr(), 0, 0x2_0012, (&raw const rule).cast(), length, 0, 0) == 0 {
        return format!("Liste {}", GetLastError());
    }
    (startup[0], startup[13]) = (112, list.as_ptr() as u64);
    // Ohne eigenes Fenster
    if crate::api::CreateProcessW(null(), wide("cmd.exe /c exit 7").as_mut_ptr(), 0, 0, 0, 0x808_0000, 0, null(), startup.as_ptr().cast(), &mut made) == 0 {
        return format!("Start {}", GetLastError());
    }
    WaitForSingleObject(made[0], 8000);
    GetExitCodeProcess(made[0], &mut code);
    CloseHandle(made[0]);
    CloseHandle(made[1]);
    format!("Ende {code}")
}
/// UNICODE_STRING
#[repr(C)]
struct Name {
    length: u16,
    capacity: u16,
    start: *const u16,
}
/// OBJECT_ATTRIBUTES
#[repr(C)]
struct Place {
    length: u32,
    root: Word,
    name: *const Name,
    flags: u32,
    security: Word,
    quality: Word,
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, model: u32) -> u32;
    fn CoUninitialize();
    fn CoTaskMemFree(block: *mut u16);
    fn CoWaitForMultipleHandles(flags: u32, milliseconds: u32, count: u32, handles: *const Word, which: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn StrTrimW(text: *mut u16, unwanted: *const u16) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ILCreateFromPathW(name: *const u16) -> *mut u8;
    fn ILFree(list: *mut u8);
    fn SHGetNameFromIDList(list: *const u8, kind: u32, name: *mut *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetDesktopWindow() -> u64;
    fn IsHungAppWindow(window: u64) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn text(from: *const u16) -> String {
    if from.is_null() {
        return "nichts".into();
    }
    let length = (0..).take_while(|&at| from.add(at).read_volatile() != 0).count();
    String::from_utf16_lossy(core::slice::from_raw_parts(from, length))
}
const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];

unsafe fn spaces(out: &mut String) {
    let fence = |member: bool| {
        let mut fence = CreateBoundaryDescriptorW(wide("NyuPruefung").as_ptr(), 0) as Word;
        let added = !member || AddSIDToBoundaryDescriptor(&mut fence, EVERYONE.as_ptr()) != 0;
        assert!(fence != 0 && added);
        u64::from(fence)
    };
    let (one, same, other) = (fence(true), fence(true), fence(false));
    let error = |handle: u64| if handle == 0 { GetLastError() } else { 0 };
    *out += &format!("Raum: ohne {}", error(OpenPrivateNamespaceW(one, wide("nyua").as_ptr())));
    let space = CreatePrivateNamespaceW(0, one, wide("nyua").as_ptr());
    *out += &format!(", neu {}", error(space));
    *out += &format!(", nochmal {}", error(CreatePrivateNamespaceW(0, same, wide("nyub").as_ptr())));
    let again = OpenPrivateNamespaceW(same, wide("nyuc").as_ptr());
    *out += &format!(", geöffnet {}, andere Grenze {}", error(again), error(OpenPrivateNamespaceW(other, wide("nyud").as_ptr())));
    SetLastError(0);
    let mutex = CreateMutexW(0, 0, wide("nyua\\Sperre").as_ptr());
    *out += &format!("\nSperre: neu {} {}", mutex != 0, GetLastError());
    // Derselbe Raum unter dem anderen Vorsatz, und dieselbe Sperre
    let found = OpenMutexW(0x10_0000, 0, wide("nyuc\\Sperre").as_ptr());
    *out += &format!(", dort {}", error(found));
    *out += &format!(", außerhalb {}\n", error(OpenMutexW(0x10_0000, 0, wide("Sperre").as_ptr())));
    [mutex, found].into_iter().filter(|&handle| handle != 0).for_each(|handle| _ = CloseHandle(handle));
    *out += &format!("zu {} {}\n", ClosePrivateNamespace(again, 0) != 0, ClosePrivateNamespace(space, 1) != 0);
    [one, same, other].into_iter().for_each(|fence| DeleteBoundaryDescriptor(fence));
}
unsafe fn about(out: &mut String) {
    let mut place = [0u8; 8];
    let length = GetGeoInfoA(94, 4, place.as_mut_ptr(), 8, 0);
    *out += &format!("Land {length} {}, Platz {}", String::from_utf8_lossy(&place[..2]), GetGeoInfoA(94, 4, null_mut(), 0, 0));
    *out += &format!(", zu klein {} {}\n", GetGeoInfoA(94, 4, place.as_mut_ptr(), 1, 0), GetLastError());
    let (mut least, mut most, mut flags, mut memory) = (0, 0, 0, 0);
    let good = GetProcessWorkingSetSizeEx(nt::CURRENT_PROCESS, &mut least, &mut most, &mut flags);
    // Eingebaut ist mindestens so viel, wie das System nutzen kann.
    let mut status: [nt::Full; 8] = [64, 0, 0, 0, 0, 0, 0, 0];
    GlobalMemoryStatusEx(status.as_mut_ptr());
    *out += &format!("Arbeitsspeicher {good} {} {flags}, eingebaut {} {}\n", least <= most, GetPhysicallyInstalledSystemMemory(&mut memory), status[1] != 0 && memory >= status[1] >> 10);
    let (mut count, mut size) = (0, 0);
    let good = GetSystemPreferredUILanguages(8, &mut count, null_mut(), &mut size);
    *out += &format!("Sprachen {good} {} {}\n", count > 0, size > 2);
    for (rule, length) in [(2, 0), (2, 2), (2, 8), (0, 4), (1, 4), (2, 4), (3, 4), (4, 4), (6, 4), (7, 4), (8, 4), (16, 4), (256, 4), (u32::MAX, 4)] {
        *out += &format!("Paket {rule:#x} {length}: {}\n", package_tree(rule, length));
    }
    late(out);
    owner(out);
    for context in -6..=1 {
        SetLastError(0);
        let aware = GetAwarenessFromDpiAwarenessContext(context);
        *out += &format!("Vergrößerung {context}: {aware} {} {}\n", GetLastError(), GetDpiFromDpiAwarenessContext(context));
    }
    let mut size = 0;
    *out += &format!("Paket {}", GetCurrentPackagePath(&mut size, null_mut()));
    *out += &format!(" {} {}", GetApplicationUserModelId(nt::CURRENT_PROCESS, &mut size, null_mut()), GetApplicationUserModelId(nt::CURRENT_PROCESS, null_mut(), null_mut()));
    let mut package = 0;
    for (family, filters) in [("Nyu.Nichts_8wekyb3d8bbwe", 0), ("Nyu.Nichts_8wekyb3d8bbwe", 0x10), ("Nyu.Nichts_8wekyb3d8bbwe", 0x30), ("Unsinn", 0x10)] {
        let (mut count, mut length) = (0, 0);
        let good = FindPackagesByPackageFamily(wide(family).as_ptr(), filters, &mut count, null_mut(), &mut length, null_mut(), null_mut());
        *out += &format!(", Familie {good} {count} {length}");
    }
    let mut open = |name: &str| OpenPackageInfoByFullName(wide(name).as_ptr(), 0, &mut package);
    *out += &format!(", öffnen {} {}\n", open("Nyu.Nichts_1.0.0.0_x64__8wekyb3d8bbwe"), open("Unsinn"));
}
unsafe fn waits(out: &mut String) {
    let events = [0, 1].map(|set| CreateEventW(0, 1, set, null()));
    let list = events.map(|event| event as Word);
    let wait = |flags: u32, count: u32, from: usize| {
        let mut which = 9;
        let result = CoWaitForMultipleHandles(flags, 20, count, list[from..].as_ptr(), &mut which);
        format!(" {result:x}/{which}")
    };
    *out += &format!("Warten{}{}{}{}{}\n", wait(0, 2, 0), wait(8 | 16, 2, 0), wait(0, 1, 0), wait(1, 2, 0), wait(0, 0, 0));
    events.into_iter().for_each(|event| _ = CloseHandle(event));
}
unsafe fn words(out: &mut String) {
    for (from, unwanted) in [("  a b ", " "), ("a", " "), ("___", "_"), ("_-A1-_", "-_"), ("", " ")] {
        let mut from = wide(from);
        let good = StrTrimW(from.as_mut_ptr(), wide(unwanted).as_ptr());
        *out += &format!("[{}] {good} ", text(from.as_ptr()));
    }
    let list = ILCreateFromPathW(wide("C:\\Windows").as_ptr());
    for kind in [0, 0x8002_8000, 0x8005_8000] {
        let mut name = null_mut();
        let result = SHGetNameFromIDList(list, kind, &mut name);
        *out += &format!("\n{kind:x}: {result:x} {}", text(name));
        CoTaskMemFree(name);
    }
    ILFree(list);
    *out += &format!("\nhängt {}\n", IsHungAppWindow(GetDesktopWindow()));
}
/// So hält der Installer sein Paket fest: jede Datei ab dem Handle ihres Ordners, und Umleitungen auf dem Weg sind verboten.
unsafe fn below(out: &mut String) {
    const NO_DETOUR: u32 = 0x1000; // OBJ_DONT_REPARSE
    const FOLDER: u32 = 1;
    const FILE: u32 = 0x40;
    let open = |root: u64, name: &str, flags: u32, options: u32| {
        let units: Vec<u16> = name.encode_utf16().collect();
        let name = Name { length: 2 * units.len() as u16, capacity: 2 * units.len() as u16, start: units.as_ptr() };
        let place = Place { length: size_of::<Place>() as u32, root: root as Word, name: &name, flags: 0x40 | flags, security: 0, quality: 0 };
        let (mut file, mut result) = (0, [0; 2]);
        // Angaben lesen und warten können
        let status = NtOpenFile(&mut file, 0x10_0080, &place, &mut result, 7, 0x20_0020 | options);
        if status == 0 {
            CloseHandle(file as u64);
        }
        status
    };
    let root = |path: &str| CreateFileW(wide(path).as_ptr(), 0x80, 7, 0, 3, 0x200_0000, 0);
    let (folder, file) = (root("C:\\Windows"), root("C:\\Windows\\System32\\kernel32.dll"));
    for (name, options) in [("System32", FOLDER), ("System32", FILE), ("SYSTEM32\\kernel32.dll", FILE), ("System32\\kernel32.dll", FOLDER), ("System32\\", FOLDER), ("", FOLDER), ("fehlt.nyu", FILE),
        ("fehlt\\fehlt.nyu", FILE), ("..\\Windows", FOLDER), (".", FOLDER), ("\\System32", FOLDER), ("\\??\\C:\\Windows", FOLDER), ("C:\\Windows", FOLDER), ("System32\\\\kernel32.dll", FILE), ("a*b", FILE)] {
        *out += &format!("ab dem Ordner [{name}] {options:x}: {:x} {:x}\n", open(folder, name, 0, options), open(folder, name, NO_DETOUR, options));
    }
    *out += &format!("ab einer Datei: {:x} {:x}\n", open(file, "x", 0, FILE), open(file, "", 0, FILE));
    let event = CreateEventW(0, 1, 0, null());
    *out += &format!("ab etwas anderem: {:x} {:x}\n", open(event, "x", 0, FILE), open(0x7ff0, "x", 0, FILE));
    // `\??\C:` ist bei Windows selbst schon eine Umleitung.
    *out += &format!("ganzer Pfad: {:x} {:x}\n", open(0, "\\??\\C:\\Windows", 0, FOLDER), open(0, "\\??\\C:\\Windows", NO_DETOUR, FOLDER));
    *out += &format!("unbekanntes Merkmal: {:x}\n", open(folder, "System32", 0x8000, FOLDER));
    [folder, file, event].into_iter().for_each(|handle| _ = CloseHandle(handle));
}
pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        CoInitializeEx(0, 2);
        spaces(&mut out);
        about(&mut out);
        waits(&mut out);
        words(&mut out);
        below(&mut out);
        CoUninitialize();
    }
    out
}
