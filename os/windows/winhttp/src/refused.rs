// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es nicht gibt, sagt das auch: WebSockets, Skripte für Vermittler, gemeinsame Einstellungen für alle Programme
use crate::{errors::*, yes};
use client::set_last_error;

macro_rules! refuse {
    ($($name:ident($($value:ident: $kind:ty),*) $(-> $back:ty = $error:ident)?;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name($($value: $kind),*) $(-> $back)? {
            $($error)?
        }
    )* };
}
refuse! {
    WinHttpWebSocketSend(_socket: u64, _kind: u32, _buffer: u64, _length: u32) -> u32 = NOT_SUPPORTED;
    WinHttpWebSocketReceive(_socket: u64, _buffer: u64, _length: u32, _count: u64, _kind: u64) -> u32 = NOT_SUPPORTED;
    WinHttpWebSocketShutdown(_socket: u64, _status: u16, _reason: u64, _length: u32) -> u32 = NOT_SUPPORTED;
    WinHttpWebSocketClose(_socket: u64, _status: u16, _reason: u64, _length: u32) -> u32 = NOT_SUPPORTED;
    WinHttpWebSocketQueryCloseStatus(_socket: u64, _status: u64, _reason: u64, _length: u32, _used: u64) -> u32 = NOT_SUPPORTED;
    WinHttpCreateProxyResolver(_session: u64, _resolver: u64) -> u32 = NOT_SUPPORTED;
    WinHttpGetProxyForUrlEx(_resolver: u64, _url: u64, _options: u64, _context: u64) -> u32 = NOT_SUPPORTED;
    WinHttpGetProxyResult(_resolver: u64, _result: u64) -> u32 = NOT_SUPPORTED;
    WinHttpFreeProxyResult(_result: u64);
    WinHttpResetAutoProxy(_session: u64, _flags: u32) -> u32 = NOT_SUPPORTED;
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpWebSocketCompleteUpgrade(_request: u64, _context: u64) -> u64 {
    set_last_error(NOT_SUPPORTED);
    0
}
/// Skripte, die einen Vermittler aussuchen, führt NyuOS nicht aus. So antwortet auch Windows, wenn im Netz keines zu finden ist.
#[bridge::export]
pub unsafe extern "system" fn WinHttpGetProxyForUrl(_session: u64, _url: *const u16, _options: u64, _info: u64) -> i32 {
    yes(Err(AUTODETECTION_FAILED))
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpDetectAutoProxyConfigUrl(_flags: u32, _url: u64) -> i32 {
    yes(Err(AUTODETECTION_FAILED))
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpSetDefaultProxyConfiguration(_info: u64) -> i32 {
    yes(Err(NOT_SUPPORTED))
}
/// Einen gemeinsamen Vermittler gibt es in den Einstellungen nicht, also gehen alle direkt.
#[bridge::export]
pub unsafe extern "system" fn WinHttpGetDefaultProxyConfiguration(info: *mut [nt::Word; 3]) -> i32 {
    if info.is_null() {
        return yes(Err(INVALID_PARAMETER));
    }
    const DIRECT: nt::Word = 1;
    info.write([DIRECT, 0, 0]);
    1
}
/// Automatik, Adresse des Skripts, Vermittler, Ausnahmen: nichts davon
#[bridge::export]
pub unsafe extern "system" fn WinHttpGetIEProxyConfigForCurrentUser(config: *mut [nt::Word; 4]) -> i32 {
    if config.is_null() {
        return yes(Err(INVALID_PARAMETER));
    }
    config.write([0; 4]);
    1
}
#[bridge::export]
pub extern "system" fn WinHttpCheckPlatform() -> i32 {
    1
}
