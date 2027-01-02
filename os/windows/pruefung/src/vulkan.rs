// SPDX-License-Identifier: GPL-2.0-or-later
//! Vulkan without a driver that works: programs must hear that there is no device. Runs the same way on a real Windows, `vulkan.txt` is from there.
use alloc::{format, string::String, vec, vec::Vec};
use core::{ffi::{c_char, CStr}, ptr::{null, null_mut}};

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> nt::Word;
    fn GetProcAddress(library: nt::Word, name: *const u8) -> nt::Word;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
    fn GetTempPathW(size: u32, to: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: nt::Word, action: u32, flags: u32, template: nt::Word) -> nt::Word;
    fn WriteFile(file: nt::Word, from: *const u8, size: u32, written: *mut u32, overlapped: nt::Word) -> i32;
    fn CloseHandle(handle: nt::Word) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
}

/// VkInstanceCreateInfo
#[repr(C)]
struct Creation {
    kind: u32,
    next: *const u8,
    flags: u32,
    program: *const u8,
    layers: u32,
    layer_names: *const *const c_char,
    extensions: u32,
    extension_names: *const *const c_char,
}
type Find = unsafe extern "system" fn(usize, *const c_char) -> usize;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn set(name: &str, value: &str) {
    SetEnvironmentVariableW(wide(name).as_ptr(), wide(value).as_ptr());
}

unsafe fn create(find: Find, layer: bool, extension: bool) -> String {
    let create: unsafe extern "system" fn(*const Creation, *const u8, *mut usize) -> i32 = core::mem::transmute(find(0, c"vkCreateInstance".as_ptr()));
    let name = [c"VK_NYU_nothing".as_ptr()];
    let about = Creation { kind: 1, next: null(), flags: 0, program: null(), layers: layer.into(), layer_names: name.as_ptr(), extensions: extension.into(), extension_names: name.as_ptr() };
    let mut instance = 0x77;
    let result = create(&about, null(), &mut instance);
    format!("{result} {instance:x}")
}
/// Does anybody offer windows to draw in?
unsafe fn surfaces(find: Find) -> String {
    let list: unsafe extern "system" fn(*const c_char, *mut u32, *mut [u8; 260]) -> i32 = core::mem::transmute(find(0, c"vkEnumerateInstanceExtensionProperties".as_ptr()));
    let mut count = 0;
    let first = list(null(), &mut count, null_mut());
    let mut all = vec![[0u8; 260]; count as usize];
    let second = if count == 0 { 0 } else { list(null(), &mut count, all.as_mut_ptr()) };
    let found = all.iter().any(|one| CStr::from_bytes_until_nul(one).is_ok_and(|name| name == c"VK_KHR_win32_surface"));
    format!("{first} {second} {found}")
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{
            out += &format!($($text)*);
            out.push('\n');
        }};
    }
    // Recorders and overlays that are installed would join in otherwise.
    set("VK_LOADER_LAYERS_DISABLE", "~implicit~");
    set("VK_DRIVER_FILES", r"C:\nowhere\driver.json");
    let library = LoadLibraryA(c"vulkan-1.dll".as_ptr().cast());
    say!("geladen {}", library != 0);
    if library == 0 {
        return out;
    }
    let find: Find = core::mem::transmute(GetProcAddress(library, c"vkGetInstanceProcAddr".as_ptr().cast()) as usize);
    for name in [c"vkGetInstanceProcAddr", c"vkCreateInstance", c"vkEnumerateInstanceVersion", c"vkEnumerateInstanceLayerProperties", c"vkEnumerateInstanceExtensionProperties",
        c"vkDestroyInstance", c"vkEnumeratePhysicalDevices", c"vkGetDeviceProcAddr", c"vkCmdDraw", c"vkCreateWin32SurfaceKHR", c"vkNothing"] {
        say!("{} {} {}", name.to_str().unwrap_or_default(), find(0, name.as_ptr()) != 0, GetProcAddress(library, name.as_ptr().cast()) != 0);
    }
    let version: unsafe extern "system" fn(*mut u32) -> i32 = core::mem::transmute(find(0, c"vkEnumerateInstanceVersion".as_ptr()));
    let layers: unsafe extern "system" fn(*mut u32, *mut u8) -> i32 = core::mem::transmute(find(0, c"vkEnumerateInstanceLayerProperties".as_ptr()));
    let extensions: unsafe extern "system" fn(*const c_char, *mut u32, *mut u8) -> i32 = core::mem::transmute(find(0, c"vkEnumerateInstanceExtensionProperties".as_ptr()));
    let (mut number, mut count) = (0, 77);
    let result = version(&mut number);
    say!("Fassung {result} {}.{}", number >> 22, number >> 12 & 0x3ff);
    let result = layers(&mut count, null_mut());
    say!("Ebenen {result} {count}");
    count = 77;
    let result = extensions(c"VK_LAYER_nothing".as_ptr(), &mut count, null_mut());
    say!("Erweiterungen einer Ebene {result} {count}");
    say!("ohne Treiber: {} | {} | {} | {} | {}", surfaces(find), create(find, false, false), create(find, true, false), create(find, false, true), create(find, true, true));

    let mut folder = [0; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let file = String::from_utf16_lossy(&folder[..length]) + "nyu-vulkan.json";
    set("VK_DRIVER_FILES", &file);
    let deep = "[".repeat(2000);
    let driver = |library: &str| format!(r#"{{"file_format_version": "1.0.1", "ICD": {{"library_path": "{library}", "api_version": "1.3.0"}}}}"#);
    for (what, text) in [
        ("leer", ""), ("kein JSON", "Hallo"), ("nur der Anfang", r#"{"ICD": {"library_path": "#), ("kein Treiber", "{}"), ("falsche Art", r#"{"ICD": {"library_path": 7}}"#),
        ("sehr tief", &deep), ("halbes Zeichen", r#"{"ICD": {"library_path": "\ud800"}}"#), ("fehlt daneben", &driver(r".\\nyu-nowhere.dll")),
        // A bare name that leads nowhere is left out: there the loader of Windows talks of missing memory.
        // Loads, but is no driver
        ("andere Bibliothek", &driver("version.dll")), ("mit Ordner", &driver("C:/Windows/System32/version.dll")),
    ] {
        let handle = CreateFileW(wide(&file).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
        let mut written = 0;
        WriteFile(handle, text.as_ptr(), text.len() as u32, &mut written, 0);
        CloseHandle(handle);
        say!("{what}: {} | {}", surfaces(find), create(find, false, false));
    }
    DeleteFileW(wide(&file).as_ptr());
    SetEnvironmentVariableW(wide("VK_DRIVER_FILES").as_ptr(), null());
    out
}

/// With a driver, a made-up one from `probe.dll`. Only on NyuOS, the library needs it.
pub unsafe fn driver() {
    #[bridge::import]
    #[allow(clashing_extern_declarations)]
    #[link(name = "kernel32", kind = "raw-dylib")]
    extern "system" {
        fn CopyFileW(from: *const u16, to: *const u16, keep: i32) -> i32;
        fn CreateDirectoryW(name: *const u16, security: nt::Word) -> i32;
        fn RemoveDirectoryW(name: *const u16) -> i32;
        fn LoadLibraryW(name: *const u16) -> nt::Word;
        fn GetModuleHandleW(name: *const u16) -> nt::Word;
        fn FreeLibrary(library: nt::Word) -> i32;
    }
    let mut folder = [0; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let folder = String::from_utf16_lossy(&folder[..length]) + "nyu-vulkan";
    let (file, library, graphics) = (format!(r"{folder}\driver.json"), format!(r"{folder}\own.dll"), format!(r"{folder}\dxgi.dll"));
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    for to in [&library, &graphics] {
        assert!(CopyFileW(wide(r"C:\Test\probe.dll").as_ptr(), wide(to).as_ptr(), 0) != 0);
    }
    let vulkan = LoadLibraryA(c"vulkan-1.dll".as_ptr().cast());
    let find: Find = core::mem::transmute(GetProcAddress(vulkan, c"vkGetInstanceProcAddr".as_ptr().cast()) as usize);
    let (right, wrong) = if cfg!(target_pointer_width = "64") { ("64", "32") } else { ("32", "64") };
    // The one for programs of the other width comes first and is passed over.
    let second = format!(r"{folder}\other.json");
    for (file, arch) in [(&file, right), (&second, wrong)] {
        let text = format!("\u{feff}{{\"ICD\": {{\"library_arch\": \"{arch}\", \"library_path\": \"./own.dll\", \"more\": [1, {{\"a\": null}}]}}}}");
        let handle = CreateFileW(wide(file).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
        let mut written = 0;
        WriteFile(handle, text.as_ptr(), text.len() as u32, &mut written, 0);
        CloseHandle(handle);
    }
    set("VK_DRIVER_FILES", &second);
    assert!(create(find, false, false).starts_with("-9 "), "falsche Breite");
    set("VK_DRIVER_FILES", &format!("{second};{file}"));
    // The one instance the search itself needed is gone again.
    assert!(create(find, true, false).starts_with("-6 "));
    assert!(create(find, false, false) == "0 100", "{}", create(find, false, false));
    // Bound by name, so the detour through the table counts.
    let [list, features] = [c"vkEnumeratePhysicalDevices", c"vkGetPhysicalDeviceFeatures"].map(|name| GetProcAddress(vulkan, name.as_ptr().cast()) as usize);
    let list: unsafe extern "system" fn(usize, *mut u32, *mut usize) -> i32 = core::mem::transmute(list);
    let features: unsafe extern "system" fn(usize, *mut u32) = core::mem::transmute(features);
    let (mut count, mut device, mut answer) = (1, 0, 0);
    assert!(list(0x100, &mut count, &mut device) == 0 && count == 1);
    features(device, &mut answer);
    assert!(answer == 1, "{answer}");
    assert!(find(0x100, c"vkGetPhysicalDeviceFeatures".as_ptr()) != 0 && find(0x100, c"vkNothing".as_ptr()) == 0);

    // A program's own graphics library counts under its name as long as it is loaded.
    let name = wide("dxgi.dll");
    let ours = LoadLibraryW(name.as_ptr());
    let own = LoadLibraryW(wide(&graphics).as_ptr());
    assert!(ours != 0 && own != 0 && own != ours);
    assert!(GetModuleHandleW(name.as_ptr()) == own && LoadLibraryW(name.as_ptr()) == own);
    FreeLibrary(own);
    FreeLibrary(own);
    assert!(GetModuleHandleW(name.as_ptr()) == ours);
    FreeLibrary(ours);
    SetEnvironmentVariableW(wide("VK_DRIVER_FILES").as_ptr(), null());
    for file in [&file, &second, &graphics] {
        DeleteFileW(wide(file).as_ptr());
    }
    // The driver stays loaded, so its file may stay too.
    DeleteFileW(wide(&library).as_ptr());
    RemoveDirectoryW(wide(&folder).as_ptr());
}
