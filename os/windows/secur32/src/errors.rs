// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Funktionen melden
use tls::Fault;

pub const OK: u32 = 0;
pub const CONTINUE: u32 = 0x0009_0312;
pub const EXPIRED: u32 = 0x0009_0317;
pub const RENEGOTIATE: u32 = 0x0009_0321;
pub const NO_MEMORY: u32 = 0x8009_0300;
pub const INVALID_HANDLE: u32 = 0x8009_0301;
pub const UNSUPPORTED: u32 = 0x8009_0302;
pub const NO_PACKAGE: u32 = 0x8009_0305;
pub const INVALID_TOKEN: u32 = 0x8009_0308;
pub const UNKNOWN_CREDENTIALS: u32 = 0x8009_030d;
pub const NO_CREDENTIALS: u32 = 0x8009_030e;
pub const INCOMPLETE: u32 = 0x8009_0318;
pub const TOO_SMALL: u32 = 0x8009_0321;
pub const WRONG_NAME: u32 = 0x8009_0322;
pub const NOT_ENCRYPTED: u32 = 0x8009_0329;
pub const NOTHING_IN_COMMON: u32 = 0x8009_0331;
pub const REVOKED: u32 = 0x8009_2010;
pub const NO_REVOCATION: u32 = 0x8009_2012;
pub const REVOCATION_OFFLINE: u32 = 0x8009_2013;
const ALTERED: u32 = 0x8009_030f;
const UNTRUSTED: u32 = 0x8009_0325;
const ILLEGAL: u32 = 0x8009_0326;
const BAD_CERTIFICATE: u32 = 0x8009_0327;
const OUT_OF_DATE: u32 = 0x8009_0328;
const WRONG_USE: u32 = 0x8009_0349;

pub fn code(fault: Fault) -> u32 {
    match fault {
        Fault::Protocol => INVALID_TOKEN,
        Fault::Damaged => ALTERED,
        Fault::Version => UNSUPPORTED,
        Fault::Nothing => NOTHING_IN_COMMON,
        Fault::Certificate(zert::Fault::Unknown | zert::Fault::Forbidden) => UNTRUSTED,
        Fault::Certificate(zert::Fault::Expired | zert::Fault::Early) => OUT_OF_DATE,
        Fault::Certificate(zert::Fault::Name) => WRONG_NAME,
        Fault::Certificate(zert::Fault::Purpose) => WRONG_USE,
        Fault::Certificate(zert::Fault::Broken) => BAD_CERTIFICATE,
        Fault::Certificate(zert::Fault::Revoked | zert::Fault::Blocked) => REVOKED,
        Fault::Alert(20 | 51) => ALTERED,
        Fault::Alert(42 | 46) => BAD_CERTIFICATE,
        Fault::Alert(45) => OUT_OF_DATE,
        Fault::Alert(48) => UNTRUSTED,
        Fault::Signature | Fault::Alert(_) => ILLEGAL,
        Fault::Cut | Fault::Closed => EXPIRED,
    }
}
