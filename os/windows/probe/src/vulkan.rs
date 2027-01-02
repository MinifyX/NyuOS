// SPDX-License-Identifier: GPL-2.0-or-later
//! A Vulkan driver that can do nothing but be there, to check how `vulkan-1` finds and asks one.
use core::{ffi::{c_char, CStr}, sync::atomic::{AtomicU32, Ordering::SeqCst}};

const INCOMPLETE: i32 = 5;
const DEVICE: usize = 0x4e59_5500;
static INSTANCES: AtomicU32 = AtomicU32::new(0);

#[bridge::export]
pub unsafe extern "system" fn vk_icdNegotiateLoaderICDInterfaceVersion(version: *mut u32) -> i32 {
    version.write(version.read().min(5));
    0
}
#[bridge::export]
pub unsafe extern "system" fn vk_icdGetInstanceProcAddr(instance: usize, name: *const c_char) -> usize {
    match CStr::from_ptr(name).to_bytes() {
        b"vkCreateInstance" => create as *const () as usize,
        b"vkEnumerateInstanceExtensionProperties" => extensions as *const () as usize,
        _ if instance == 0 => 0,
        b"vkDestroyInstance" => destroy as *const () as usize,
        b"vkEnumeratePhysicalDevices" => devices as *const () as usize,
        b"vkGetPhysicalDeviceFeatures" => features as *const () as usize,
        _ => 0,
    }
}
unsafe extern "system" fn create(_about: *const u8, _memory: *const u8, instance: *mut usize) -> i32 {
    instance.write(0x100 + INSTANCES.fetch_add(1, SeqCst) as usize);
    0
}
unsafe extern "system" fn destroy(_instance: usize, _memory: *const u8) {
    INSTANCES.fetch_sub(1, SeqCst);
}
unsafe extern "system" fn extensions(_layer: *const c_char, count: *mut u32, _list: *mut u8) -> i32 {
    count.write(0);
    0
}
unsafe extern "system" fn devices(_instance: usize, count: *mut u32, list: *mut usize) -> i32 {
    if !list.is_null() {
        if count.read() == 0 {
            return INCOMPLETE;
        }
        list.write(DEVICE);
    }
    count.write(1);
    0
}
/// Says how many instances there are, and whether it got its own device back.
unsafe extern "system" fn features(device: usize, out: *mut u32) {
    out.write(if device == DEVICE { INSTANCES.load(SeqCst) } else { u32::MAX });
}
