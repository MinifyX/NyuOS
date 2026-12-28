// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Schreibtisch als Eigentümer oder Elternfenster. Läuft genauso auf echtem Windows, `ground.txt` ist von dort.
use alloc::{format, string::String};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LoadLibraryA(name: *const u8) -> u64;
    fn GetProcAddress(library: u64, name: *const u8) -> u64;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetDesktopWindow() -> u64;
}
const POPUP: u32 = 0x8000_0000;
const CHILD: u32 = 0x4000_0000;

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    let user32 = LoadLibraryA(c"user32.dll".as_ptr().cast());
    macro_rules! user {
        ($name:literal; ($($kind:ty),+) -> $result:ty; $($value:expr),+) => {
            bridge::call!(GetProcAddress(user32, concat!($name, "\0").as_ptr()) as usize; unsafe extern "system" fn($($kind),+) -> $result; $($value),+)
        };
    }
    let desk = GetDesktopWindow();
    let class: alloc::vec::Vec<u16> = "Static\0".encode_utf16().collect();
    let open = |style: u32, parent: u64| {
        SetLastError(0);
        let window = user!("CreateWindowExW"; (u32, *const u16, *const u16, u32, i32, i32, i32, i32, u64, u64, u64, u64) -> u64;
            0, class.as_ptr(), null(), style, 10, 20, 300, 200, parent, 0, 0, 0);
        (window, if window == 0 { GetLastError() } else { 0 })
    };
    say!("Schreibtisch {} {} {}", desk != 0, user!("IsWindow"; (u64) -> i32; desk), user!("GetParent"; (u64) -> u64; desk));
    say!("  Vorfahr {} {}", user!("GetAncestor"; (u64, u32) -> u64; desk, 1), user!("GetAncestor"; (u64, u32) -> u64; desk, 2) == desk);
    let owner = open(POPUP, 0).0;
    for (what, style, parent) in [("ohne", POPUP, 0), ("Schreibtisch", POPUP, desk), ("Rahmen, Schreibtisch", 0xcf_0000, desk), ("Fenster", POPUP, owner),
        ("Kind ohne Eltern", CHILD, 0), ("falsch", POPUP, 0x7ff8), ("Kind, falsch", CHILD, 0x7ff8)] {
        let (window, error) = open(style, parent);
        say!("{what}: {} {error}", window != 0);
        if window == 0 { continue; }
        let name = |other: u64| if other == 0 { "keins" } else if other == desk { "Schreibtisch" } else if other == owner { "Fenster" } else if other == window { "selbst" } else { "anderes" };
        say!("  Eltern {} Besitzer {}", name(user!("GetParent"; (u64) -> u64; window)), name(user!("GetWindow"; (u64, u32) -> u64; window, 4)));
        for kind in 1..=3 { say!("  Vorfahr {kind} {}", name(user!("GetAncestor"; (u64, u32) -> u64; window, kind))); }
        say!("  Feld {}", name(if size_of::<usize>() == 8 { user!("GetWindowLongPtrW"; (u64, i32) -> u64; window, -8) } else { user!("GetWindowLongW"; (u64, i32) -> u32; window, -8).into() }));
        say!("  Kind davon {} {}", user!("IsChild"; (u64, u64) -> i32; desk, window), user!("IsChild"; (u64, u64) -> i32; owner, window));
        let mut place = [0i32; 4];
        say!("  Lage {} {place:?}", { let done = user!("GetWindowRect"; (u64, *mut i32) -> i32; window, place.as_mut_ptr()); if style & 0xcf_0000 != 0 { place = [0; 4]; } done });
        say!("  zu {}", user!("DestroyWindow"; (u64) -> i32; window));
    }
    user!("DestroyWindow"; (u64) -> i32; owner);
    out
}
