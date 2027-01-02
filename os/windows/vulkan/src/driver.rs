// SPDX-License-Identifier: GPL-2.0-or-later
//! Finds the driver: a small JSON file names its library, and the registry names the file.
//! <https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md>
use crate::{json, SUCCESS};
use alloc::{string::String, vec::Vec};
use base::text::from_utf16;
use client::{kernel32::*, Mutex};
use core::{ffi::c_char, ptr::{null, null_mut}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetCurrentProcess() -> u64;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, key: *mut u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
}

const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
/// The interface between loader and driver. From 5 on a driver tells by itself which Vulkan it knows, 7 is the newest one.
const OLDEST: u32 = 5;
const NEWEST: u32 = 7;
/// Such a file has a few hundred bytes.
const LARGEST_FILE: usize = 64 << 10;

/// VkInstanceCreateInfo
#[repr(C)]
pub struct Creation {
    kind: u32,
    next: *const u8,
    flags: u32,
    program: *const u8,
    pub layers: u32,
    layer_names: *const *const c_char,
    extensions: u32,
    extension_names: *const *const c_char,
}

#[derive(Clone, Copy)]
pub struct Driver {
    find: unsafe extern "system" fn(usize, *const c_char) -> usize,
}
impl Driver {
    /// Address of a function, 0 if the driver does not have it
    pub unsafe fn find(&self, instance: usize, name: *const c_char) -> usize {
        (self.find)(instance, name)
    }
    pub unsafe fn create(&self, about: *const Creation, memory: *const u8, instance: *mut usize) -> i32 {
        match self.find(0, c"vkCreateInstance".as_ptr()) {
            0 => crate::INITIALIZATION_FAILED,
            at => core::mem::transmute::<usize, unsafe extern "system" fn(*const Creation, *const u8, *mut usize) -> i32>(at)(about, memory, instance),
        }
    }
    /// Does it find hardware it can drive?
    unsafe fn has_device(&self) -> bool {
        let about = Creation { kind: 1, next: null(), flags: 0, program: null(), layers: 0, layer_names: null(), extensions: 0, extension_names: null() };
        let mut instance = 0;
        if self.create(&about, null(), &mut instance) != SUCCESS {
            return false;
        }
        let mut count = 0;
        let list = self.find(instance, c"vkEnumeratePhysicalDevices".as_ptr());
        let found = list != 0
            && core::mem::transmute::<usize, unsafe extern "system" fn(usize, *mut u32, *mut usize) -> i32>(list)(instance, &mut count, null_mut()) == SUCCESS && count != 0;
        let destroy = self.find(instance, c"vkDestroyInstance".as_ptr());
        if destroy != 0 {
            core::mem::transmute::<usize, unsafe extern "system" fn(usize, *const u8)>(destroy)(instance, null());
        }
        found
    }
    unsafe fn load(file: &str) -> Option<Self> {
        let library = library(file)?;
        // Libraries the driver brings along lie next to it. A bare name is looked for like any other library.
        const BESIDE: u32 = 0x100;
        const USUAL: u32 = 0x1000;
        let module = LoadLibraryExW(wide(&library).as_ptr(), 0, if library.contains('\\') { BESIDE | USUAL } else { 0 });
        if module == 0 {
            return None;
        }
        let [negotiate, find] = [c"vk_icdNegotiateLoaderICDInterfaceVersion", c"vk_icdGetInstanceProcAddr"].map(|name| GetProcAddress(module, name.as_ptr().cast()) as usize);
        let mut version = NEWEST;
        if negotiate != 0 && find != 0
            && core::mem::transmute::<usize, unsafe extern "system" fn(*mut u32) -> i32>(negotiate)(&mut version) == SUCCESS
            && (OLDEST..=NEWEST).contains(&version)
        {
            let driver = Driver { find: core::mem::transmute::<usize, unsafe extern "system" fn(usize, *const c_char) -> usize>(find) };
            if driver.has_device() {
                return Some(driver);
            }
        }
        FreeLibrary(module);
        None
    }
}

static CHOSEN: Mutex<Option<Driver>> = Mutex::new(None);
/// The driver for this process. Without one the next call looks again, it may have been installed by then.
pub unsafe fn chosen() -> Option<Driver> {
    let mut chosen = CHOSEN.lock();
    if chosen.is_none() {
        *chosen = files().iter().find_map(|file| Driver::load(file));
    }
    *chosen
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn variable(name: &str) -> Option<String> {
    let name = wide(name);
    let mut text = alloc::vec![0; GetEnvironmentVariableW(name.as_ptr(), null_mut(), 0) as usize];
    let length = GetEnvironmentVariableW(name.as_ptr(), text.as_mut_ptr(), text.len() as u32) as usize;
    text.get(..length).filter(|text| !text.is_empty()).map(|text| from_utf16(text).collect())
}
/// A program with more rights must not load what somebody with fewer rights wrote into its environment or their own part of the registry.
unsafe fn is_elevated() -> bool {
    const QUERY: u32 = 8;
    const ELEVATION: u32 = 20;
    let (mut token, mut answer, mut needed) = (0, 1u32, 0);
    if OpenProcessToken(GetCurrentProcess(), QUERY, &mut token) != 0 {
        if GetTokenInformation(token, ELEVATION, (&raw mut answer).cast(), 4, &mut needed) == 0 {
            answer = 1;
        }
        CloseHandle(token);
    }
    answer != 0
}

/// All descriptions of drivers, in the order in which they are tried
unsafe fn files() -> Vec<String> {
    let trusted = !is_elevated();
    let split = |list: String| list.split(';').filter(|file| !file.is_empty()).map(String::from).collect::<Vec<_>>();
    if let Some(list) = variable("VK_DRIVER_FILES").or_else(|| variable("VK_ICD_FILENAMES")).filter(|_| trusted) {
        return split(list);
    }
    let mut files = variable("VK_ADD_DRIVER_FILES").filter(|_| trusted).map(split).unwrap_or_default();
    for root in [MACHINE, USER] {
        if root == MACHINE || trusted {
            listed(root, &mut files);
        }
    }
    files
}
/// Every value is named like a file, and 0 means that it counts.
unsafe fn listed(root: u64, files: &mut Vec<String>) {
    const READ: u32 = 0x2_0019;
    const NUMBER: u32 = 4;
    let mut key = 0;
    if RegOpenKeyExW(root, wide(r"SOFTWARE\Khronos\Vulkan\Drivers").as_ptr(), 0, READ, &mut key) != 0 {
        return;
    }
    let mut name = alloc::vec![0u16; 0x4000];
    for index in 0.. {
        let (mut length, mut kind, mut value, mut size) = (name.len() as u32, 0, 0u32, 4);
        match RegEnumValueW(key, index, name.as_mut_ptr(), &mut length, 0, &mut kind, (&raw mut value).cast(), &mut size) {
            0 if kind == NUMBER && value == 0 => files.push(from_utf16(&name[..length as usize]).collect()),
            // Too large to be a number: not meant for us
            0 | 234 => {}
            _ => break,
        }
    }
    RegCloseKey(key);
}

/// The library a description names, if it is made for programs like this one
unsafe fn library(file: &str) -> Option<String> {
    let text = content(file)?;
    let about = json::read(core::str::from_utf8(text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text)).ok()?)?;
    let driver = about.get("ICD")?;
    let width = if cfg!(target_arch = "x86") { "32" } else { "64" };
    if driver.get("library_arch").and_then(json::Value::text).is_some_and(|arch| arch != width) {
        return None;
    }
    let path = driver.get("library_path")?.text()?.replace('/', "\\");
    if !path.contains('\\') || path.starts_with('\\') || path.as_bytes().get(1) == Some(&b':') {
        return Some(path);
    }
    // Relative to the file itself
    let whole = full(&alloc::format!("{}\\{path}", &file[..file.rfind(['\\', '/'])?]));
    Some(whole)
}
unsafe fn full(path: &str) -> String {
    let path = wide(path);
    let mut out = alloc::vec![0; GetFullPathNameW(path.as_ptr(), 0, null_mut(), null_mut()) as usize];
    let length = GetFullPathNameW(path.as_ptr(), out.len() as u32, out.as_mut_ptr(), null_mut()) as usize;
    from_utf16(out.get(..length).unwrap_or(&[])).collect()
}
unsafe fn content(file: &str) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    const SHARED: u32 = 1;
    const EXISTING: u32 = 3;
    let handle = CreateFileW(wide(file).as_ptr(), READ, SHARED, 0, EXISTING, 0, 0);
    if handle == u64::MAX {
        return None;
    }
    let mut text = alloc::vec![0; LARGEST_FILE];
    let mut count = 0;
    let read = ReadFile(handle, text.as_mut_ptr(), text.len() as u32, &mut count, 0) != 0;
    CloseHandle(handle);
    text.truncate(count as usize);
    // Full to the brim: there is more, so it is something else.
    (read && text.len() < LARGEST_FILE).then_some(text)
}
