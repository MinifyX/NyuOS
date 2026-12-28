// SPDX-License-Identifier: GPL-2.0-or-later
//! Welches Recht an der Datei ein Programmbild oder ein Dateiabschnitt braucht. Läuft genauso auf echtem Windows,
//! `images.txt` ist von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CloseHandle(handle: u64) -> i32;
    fn GetModuleHandleA(name: *const u8) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn GetModuleFileNameW(module: u64, name: *mut u16, length: u32) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
}
const PROCESS: u64 = u64::MAX;

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
    macro_rules! nt {
        ($name:literal; ($($kind:ty),+); $($value:expr),+) => {
            bridge::call!(GetProcAddress(ntdll, concat!($name, "\0").as_ptr()) as usize; unsafe extern "system" fn($($kind),+) -> i32; $($value),+)
        };
    }
    let mut path = [0u16; 300];
    GetModuleFileNameW(GetModuleHandleA(c"kernel32.dll".as_ptr().cast()), path.as_mut_ptr(), 299);
    const IMAGE: u32 = 0x100_0000;
    const COMMIT: u32 = 0x800_0000;
    for access in [0x20u32, 1, 0x21, 0x80] {
        let file = CreateFileW(path.as_ptr(), access | 0x10_0000, 5, 0, 3, 0, 0);
        say!("Datei mit {access:x}: {}", file != u64::MAX);
        for (kind, protections) in [(IMAGE, &[2u32, 4, 8, 0x10, 0x20, 0x40, 0x80, 1][..]), (COMMIT, &[2, 4, 8])] {
            for &protection in protections {
                let mut section: nt::Word = 0;
                let status = nt!("NtCreateSection"; (*mut nt::Word, u32, u64, u64, u32, u32, u64);
                    &mut section, 0xf, 0, 0, protection, kind, file);
                let mut line = format!("  {kind:x} {protection:x}: {status:x}");
                if status == 0 {
                    for view in [2u32, 0x10, 0x20] {
                        if kind == COMMIT && view != 2 { continue; }
                        let (mut base, mut size): (nt::Word, nt::Word) = (0, 0);
                        let status = nt!("NtMapViewOfSection"; (u64, u64, *mut nt::Word, u64, u64, u64, *mut nt::Word, u32, u32, u32);
                            section.into(), PROCESS, &mut base, 0, 0, 0, &mut size, 1, 0, view);
                        // Ob sie dabei an ihrer Wunschadresse liegt, ist überall anders.
                        line += &format!(", Ansicht {view:x} {:x}", status.min(0));
                        if status >= 0 {
                            line += if *(base as usize as *const u16) == 0x5a4d { " MZ" } else { " anders" };
                            nt!("NtUnmapViewOfSection"; (u64, u64); PROCESS, base.into());
                        }
                    }
                    CloseHandle(section.into());
                }
                say!("{line}");
            }
        }
        CloseHandle(file);
    }
    out
}
