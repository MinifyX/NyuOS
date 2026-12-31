// SPDX-License-Identifier: GPL-2.0-or-later
//! `CoIncrementMTAUsage`: COM benutzen, ohne sich anzumelden. C++/WinRT macht das von selbst, wenn noch niemand COM gestartet hat.
use super::*;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoGetApartmentType(kind: *mut i32, more: *mut i32) -> u32;
    fn CoRegisterClassObject(class: *const Guid, object: u64, context: u32, flags: u32, cookie: *mut u32) -> u32;
    fn CoRevokeClassObject(cookie: u32) -> u32;
    fn CoGetClassObject(class: *const Guid, context: u32, server: u64, interface: *const Guid, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn Sleep(time: u32);
}
#[bridge::import]
#[link(name = "api-ms-win-core-com-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn CoIncrementMTAUsage(cookie: *mut nt::Word) -> u32;
    fn CoDecrementMTAUsage(cookie: nt::Word) -> u32;
}
/// Eine Klasse nur für diesen Test
const OWN: Guid = guid(0x6f2d_51c4, 0x77a3, 0x4b0e, [0x91, 0x2c, 0x5d, 0x0e, 0x48, 0xb7, 0x13, 0xfa]);

unsafe fn state(what: &str) {
    let (mut kind, mut more, mut found) = (7, 7, 7);
    let answer = CoGetApartmentType(&mut kind, &mut more);
    let name = string("Windows.Foundation.PropertyValue");
    let factory = RoGetActivationFactory(name, &FACTORY, &mut found);
    WindowsDeleteString(name);
    if factory == 0 {
        release(found);
    }
    let mut own = 7;
    let class = CoGetClassObject(&OWN, 1, 0, &UNKNOWN, &mut own);
    if class == 0 {
        release(own);
    }
    say!("{what}: Art {answer:x} {kind} {more}, WinRT {factory:x} {}, Klasse {class:x} {}", found != 0, own != 0);
}
unsafe fn up() -> nt::Word {
    let mut cookie = 0;
    let answer = CoIncrementMTAUsage(&mut cookie);
    say!("halten: {answer:x} {}", cookie != 0);
    cookie
}
unsafe fn down(cookie: nt::Word) {
    say!("loslassen: {:x}", CoDecrementMTAUsage(cookie));
}
unsafe fn offer() -> u32 {
    let (name, mut object, mut cookie) = (string("Windows.Foundation.PropertyValue"), 0, 0);
    assert!(RoGetActivationFactory(name, &UNKNOWN, &mut object) == 0);
    WindowsDeleteString(name);
    say!("anbieten: {:x}", CoRegisterClassObject(&OWN, object, 1, 1, &mut cookie));
    release(object);
    cookie
}
pub unsafe fn run() {
    state("anfangs");
    let first = up();
    state("gehalten");
    let second = up();
    say!("verschieden: {}", first != second);
    down(first);
    state("noch einmal gehalten");
    down(second);
    state("losgelassen");
    Sleep(500);
    state("etwas später");

    let held = up();
    for (what, kind) in [("allein", 2), ("frei", 0)] {
        say!("{what} anmelden: {:x}", CoInitializeEx(0, kind));
        state(what);
        CoUninitialize();
        state("wieder abgemeldet");
    }
    down(held);
    state("losgelassen");

    say!("frei anmelden: {:x}", CoInitializeEx(0, 0));
    let held = up();
    let cookie = offer();
    state("angeboten");
    CoUninitialize();
    state("abgemeldet und gehalten");
    down(held);
    state("losgelassen");
    let held = up();
    state("neu gehalten");
    say!("zurückziehen: {:x}", CoRevokeClassObject(cookie));
    let cookie = offer();
    state("ohne Anmeldung angeboten");
    say!("zurückziehen: {:x}", CoRevokeClassObject(cookie));
    state("zurückgezogen");
    say!("frei anmelden: {:x}", CoInitializeEx(0, 0));
    down(held);
    state("losgelassen, noch angemeldet");
    CoUninitialize();
    state("am Ende");
}
