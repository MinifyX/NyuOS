// SPDX-License-Identifier: GPL-2.0-or-later
//! `winspool.drv`: Drucker. Noch gibt es keine, die Liste ist deshalb leer und jeder Name unbekannt.
use client::set_last_error;

const INVALID_HANDLE: u32 = 6;
const NOT_FOUND: u32 = 2;
const UNKNOWN_PRINTER: u32 = 1801;

macro_rules! both {
    ($($wide:ident $ansi:ident ($($value:ident: $kind:ty),*) -> $result:ty $work:block)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide($($value: $kind),*) -> $result $work
        #[bridge::export]
        pub unsafe extern "system" fn $ansi($($value: $kind),*) -> $result $work
    )* };
}
both! {
    EnumPrintersW EnumPrintersA(_flags: u32, _name: u64, _level: u32, _buffer: u64, _size: u32, needed: *mut u32,
        count: *mut u32) -> i32 {
        if needed.is_null() || count.is_null() {
            set_last_error(1780); // RPC_X_NULL_REF_POINTER
            return 0;
        }
        needed.write(0);
        count.write(0);
        1
    }
    GetDefaultPrinterW GetDefaultPrinterA(_name: u64, _size: *mut u32) -> i32 {
        set_last_error(NOT_FOUND);
        0
    }
    OpenPrinterW OpenPrinterA(_name: u64, handle: *mut u64, _defaults: u64) -> i32 {
        if !handle.is_null() {
            handle.write(0);
        }
        set_last_error(UNKNOWN_PRINTER);
        0
    }
    DocumentPropertiesW DocumentPropertiesA(_window: u64, _printer: u64, _name: u64, _output: u64, _input: u64,
        _mode: u32) -> i32 {
        set_last_error(INVALID_HANDLE);
        -1
    }
    DeviceCapabilitiesW DeviceCapabilitiesA(_name: u64, _port: u64, _capability: u16, _output: u64, _mode: u64) -> i32 {
        set_last_error(UNKNOWN_PRINTER);
        -1
    }
}
