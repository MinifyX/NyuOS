// SPDX-License-Identifier: GPL-2.0-or-later
//! `vulkan-1`: stands between programs and the Vulkan driver. NyuOS has no Vulkan driver of its own yet, so without an installed one every
//! program hears that there is no device. What happens without a driver was measured on a real Windows.
//!
//! Programs use one driver at a time: the first installed one that has a device. Layers do not exist, asking for one fails.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod driver;
mod forward;
mod json;

use base::text::slice;
use core::{ffi::c_char, ptr::null};
use driver::{chosen, Creation};

/// `VkResult`
const SUCCESS: i32 = 0;
const INITIALIZATION_FAILED: i32 = -3;
const LAYER_NOT_PRESENT: i32 = -6;
const INCOMPATIBLE_DRIVER: i32 = -9;
/// Vulkan 1.4, its functions are all offered. What a device can do is a different number, and that one comes from the driver.
const VERSION: u32 = 1 << 22 | 4 << 12;

#[bridge::export]
pub unsafe extern "system" fn vkEnumerateInstanceVersion(version: *mut u32) -> i32 {
    version.write(VERSION);
    SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn vkEnumerateInstanceLayerProperties(count: *mut u32, _layers: *mut u8) -> i32 {
    count.write(0);
    SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn vkEnumerateDeviceLayerProperties(_device: usize, count: *mut u32, _layers: *mut u8) -> i32 {
    count.write(0);
    SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn vkEnumerateInstanceExtensionProperties(layer: *const c_char, count: *mut u32, extensions: *mut u8) -> i32 {
    if !layer.is_null() {
        return LAYER_NOT_PRESENT;
    }
    let Some(driver) = chosen() else {
        count.write(0);
        return SUCCESS;
    };
    match driver.find(0, c"vkEnumerateInstanceExtensionProperties".as_ptr()) {
        0 => INITIALIZATION_FAILED,
        at => core::mem::transmute::<usize, unsafe extern "system" fn(*const c_char, *mut u32, *mut u8) -> i32>(at)(null(), count, extensions),
    }
}
#[bridge::export]
pub unsafe extern "system" fn vkCreateInstance(about: *const Creation, memory: *const u8, instance: *mut usize) -> i32 {
    if (*about).layers != 0 {
        return LAYER_NOT_PRESENT;
    }
    let Some(driver) = chosen() else { return INCOMPATIBLE_DRIVER };
    let result = driver.create(about, memory, instance);
    if result == SUCCESS {
        forward::fill(&driver, instance.read());
    }
    result
}

/// Everything a program may ask for before it has an instance, and with one the same functions again
#[bridge::export]
pub unsafe extern "system" fn vkGetInstanceProcAddr(instance: usize, name: *const c_char) -> usize {
    match slice(name.cast::<u8>()) {
        b"vkGetInstanceProcAddr" => vkGetInstanceProcAddr as *const () as usize,
        b"vkCreateInstance" => vkCreateInstance as *const () as usize,
        b"vkEnumerateInstanceVersion" => vkEnumerateInstanceVersion as *const () as usize,
        b"vkEnumerateInstanceLayerProperties" => vkEnumerateInstanceLayerProperties as *const () as usize,
        b"vkEnumerateInstanceExtensionProperties" => vkEnumerateInstanceExtensionProperties as *const () as usize,
        _ if instance == 0 => 0,
        b"vkEnumerateDeviceLayerProperties" => vkEnumerateDeviceLayerProperties as *const () as usize,
        // The driver knows its own objects, no detour is needed afterwards.
        _ => chosen().map_or(0, |driver| driver.find(instance, name)),
    }
}
