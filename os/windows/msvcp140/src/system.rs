// SPDX-License-Identifier: GPL-2.0-or-later
//! `__crt…`: Funktionen des Systems, die ältere Fassungen von Windows nicht kannten. Hier gibt es sie immer.

macro_rules! same {
    ($($library:literal { $($name:ident => $real:ident ($($argument:ident: $kind:ty),*) $(-> $result:ty)?;)* })*) => { $(
        #[bridge::import]
        #[link(name = $library, kind = "raw-dylib")]
        extern "system" {
            $(fn $real($($argument: $kind),*) $(-> $result)?;)*
        }
        $(
            #[bridge::export]
            pub unsafe extern "C" fn $name($($argument: $kind),*) $(-> $result)? {
                $real($($argument),*)
            }
        )*
    )* };
}
same! {
    "kernel32" {
        __crtCreateThreadpoolTimer => CreateThreadpoolTimer(callback: usize, context: u64, environment: u64) -> u64;
        __crtSetThreadpoolTimer => SetThreadpoolTimer(timer: u64, due: *const nt::Full, period: u32, window: u32);
        __crtWaitForThreadpoolTimerCallbacks => WaitForThreadpoolTimerCallbacks(timer: u64, cancel: i32);
        __crtCloseThreadpoolTimer => CloseThreadpoolTimer(timer: u64);
        __crtCreateThreadpoolWait => CreateThreadpoolWait(callback: usize, context: u64, environment: u64) -> u64;
        __crtSetThreadpoolWait => SetThreadpoolWait(wait: u64, handle: u64, timeout: *const nt::Full);
        __crtCloseThreadpoolWait => CloseThreadpoolWait(wait: u64);
        __crtFreeLibraryWhenCallbackReturns => FreeLibraryWhenCallbackReturns(instance: u64, module: u64);
        __crtFlushProcessWriteBuffers => FlushProcessWriteBuffers();
        __crtGetCurrentProcessorNumber => GetCurrentProcessorNumber() -> u32;
        __crtGetTickCount64 => GetTickCount64() -> nt::Full;
        __crtCreateEventExW => CreateEventExW(security: u64, name: *const u16, flags: u32, access: u32) -> u64;
        __crtCreateSemaphoreExW => CreateSemaphoreExW(security: u64, first: i32, most: i32, name: *const u16, flags: u32,
            access: u32) -> u64;
        __crtInitializeCriticalSectionEx => InitializeCriticalSectionEx(section: *mut u8, spin: u32, flags: u32) -> i32;
        __crtCompareStringW => CompareStringW(region: u32, flags: u32, a: *const u16, a_count: i32, b: *const u16,
            b_count: i32) -> i32;
        __crtLCMapStringW => LCMapStringW(region: u32, flags: u32, from: *const u16, count: i32, to: *mut u16, room: i32) -> i32;
    }
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CompareStringA(region: u32, flags: u32, a: *const u8, a_count: i32, b: *const u8, b_count: i32) -> i32;
    fn LCMapStringA(region: u32, flags: u32, from: *const u8, count: i32, to: *mut u8, room: i32) -> i32;
}
// Diese beiden nennen dazu noch eine Codeseite. Es gibt nur eine.
#[bridge::export]
pub unsafe extern "C" fn __crtCompareStringA(region: u32, flags: u32, a: *const u8, a_count: i32, b: *const u8, b_count: i32,
    _page: i32) -> i32 {
    CompareStringA(region, flags, a, a_count, b, b_count)
}
#[bridge::export]
pub unsafe extern "C" fn __crtLCMapStringA(region: u32, flags: u32, from: *const u8, count: i32, to: *mut u8, room: i32, _page: i32,
    _strict: i32) -> i32 {
    LCMapStringA(region, flags, from, count, to, room)
}
