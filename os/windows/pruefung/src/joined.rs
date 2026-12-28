// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie ein Thread bei COM angemeldet ist, steht im Threadblock. Chrome liest es dort selbst.
//! Läuft genauso auf echtem Windows, `joined.txt` stammt von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
}
/// Kennzeichen für „allein“ und „frei“
unsafe fn state() -> String {
    let block: usize;
    #[cfg(target_arch = "x86_64")]
    core::arch::asm!("mov {}, gs:[0x30]", out(reg) block);
    #[cfg(target_arch = "x86")]
    core::arch::asm!("mov {}, fs:[0x18]", out(reg) block);
    let wide = size_of::<usize>();
    let joined = ((block + if wide == 8 { 0x1758 } else { 0xf80 }) as *const *const u8).read();
    if joined.is_null() {
        return "keine".into();
    }
    let fields = joined.add(2 * wide).cast::<u32>();
    match fields.add(1).read() & 0x1c0 {
        0 => "keine".into(),
        flags => format!("{flags:x}"),
    }
}
pub unsafe fn run() -> String {
    let mut out = format!("vorher {}\n", state());
    for kind in [2, 0, 6, 4] {
        out += &format!("Art {kind}: {:x} {}, ", CoInitializeEx(0, kind), state());
        out += &format!("noch einmal {:x} {}, ", CoInitializeEx(0, kind), state());
        out += &format!("andere Art {:x} {}, ", CoInitializeEx(0, kind ^ 2), state());
        CoUninitialize();
        out += &format!("einmal ab {}, ", state());
        CoUninitialize();
        out += &format!("ganz ab {}\n", state());
    }
    out
}
