// SPDX-License-Identifier: GPL-2.0-or-later
//! Zugriff auf Geräte-Ports und CPU-Register (MSR).
use core::arch::asm;

pub unsafe fn write8(port: u16, value: u8) {
    asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
}
pub unsafe fn read8(port: u16) -> u8 {
    let value;
    asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags));
    value
}
pub unsafe fn read16(port: u16) -> u16 {
    let value;
    asm!("in ax, dx", in("dx") port, out("ax") value, options(nomem, nostack, preserves_flags));
    value
}
pub unsafe fn write16(port: u16, value: u16) {
    asm!("out dx, ax", in("dx") port, in("ax") value, options(nomem, nostack, preserves_flags));
}
pub unsafe fn read32(port: u16) -> u32 {
    let value;
    asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags));
    value
}
pub unsafe fn write_msr(register: u32, value: u64) {
    asm!("wrmsr", in("ecx") register, in("eax") value as u32, in("edx") (value >> 32) as u32,
        options(nostack, preserves_flags));
}
pub unsafe fn read_msr(register: u32) -> u64 {
    let (low, high): (u32, u32);
    asm!("rdmsr", in("ecx") register, out("eax") low, out("edx") high,
        options(nostack, preserves_flags));
    u64::from(high) << 32 | u64::from(low)
}
pub unsafe fn write32(port: u16, value: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags));
}
