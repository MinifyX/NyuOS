// SPDX-License-Identifier: GPL-2.0-or-later
//! `D3DKMT…` without an adapter, and GDI that draws into memory of Direct3D. Runs the same way on a real Windows, `kernel_mode.txt` is from there.
use alloc::{format, string::String, vec};
use nt::Word;

macro_rules! kernel {
    ($($name:ident)*) => {
        #[bridge::import]
        #[link(name = "gdi32", kind = "raw-dylib")]
        extern "system" {
            $(fn $name(about: *mut Word) -> u32;)*
            fn D3DKMTShareObjects(count: u32, objects: *const u32, attributes: *const u8, access: u32, handle: *mut Word) -> u32;
        }
        const ALL: &[(&str, unsafe extern "system" fn(*mut Word) -> u32)] = &[$((stringify!($name), $name)),*];
    };
}
kernel! {
    D3DKMTOpenAdapterFromLuid D3DKMTCloseAdapter D3DKMTCreateDevice D3DKMTDestroyDevice D3DKMTEscape D3DKMTDestroyAllocation D3DKMTOpenResource2 D3DKMTOpenResourceFromNtHandle
    D3DKMTQueryResourceInfo D3DKMTQueryResourceInfoFromNtHandle D3DKMTOpenKeyedMutex D3DKMTDestroyKeyedMutex D3DKMTOpenSynchronizationObject D3DKMTOpenSyncObjectFromNtHandle
    D3DKMTDestroySynchronizationObject
}
#[repr(C)]
struct Lent {
    memory: *mut u8,
    format: u32,
    width: u32,
    height: u32,
    pitch: u32,
    device: Word,
    colors: *const u8,
    dc: Word,
    bitmap: Word,
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn D3DKMTCreateDCFromMemory(about: *mut Lent) -> u32;
    fn D3DKMTDestroyDCFromMemory(about: *const [Word; 2]) -> u32;
    fn CreateCompatibleDC(dc: Word) -> Word;
    fn DeleteDC(dc: Word) -> i32;
    fn SetPixel(dc: Word, x: i32, y: i32, color: u32) -> u32;
    fn GetPixel(dc: Word, x: i32, y: i32) -> u32;
    fn GdiFlush() -> i32;
    fn GetObjectW(object: Word, size: i32, to: *mut u8) -> i32;
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{
            out += &format!($($text)*);
            out.push('\n');
        }};
    }
    for (name, call) in ALL {
        say!("{name} {:x} {:x}", call([0; 128].as_mut_ptr()), call(core::ptr::null_mut()));
    }
    let mut handle = 0;
    say!("D3DKMTShareObjects {:x}", D3DKMTShareObjects(1, &0, core::ptr::null(), 0, &mut handle));
    let device = CreateCompatibleDC(0);
    let mut memory = vec![0u32; 64];
    let gray: [u8; 1024] = core::array::from_fn(|at| if at % 4 == 3 { 0 } else { (at / 4) as u8 });
    for (format, width, height, pitch, shift, known) in [(20, 8, 4, 24, 0, true), (21, 8, 4, 32, 0, true), (22, 8, 4, 32, 0, true), (23, 8, 4, 16, 0, true), (24, 8, 4, 16, 0, true),
        (25, 8, 4, 16, 0, true), (41, 8, 4, 8, 0, true), (21, 8, 4, 64, 0, true), (21, 8, 4, 33, 0, true), (21, 8, 4, 28, 0, true), (23, 8, 4, 34, 0, true), (23, 8, 4, 18, 0, true),
        (20, 8, 4, 26, 0, true), (21, 8, 4, 32, 4, true), (21, 8, 4, 32, 2, true), (26, 8, 4, 32, 0, true), (0, 8, 4, 32, 0, true), (50, 8, 4, 32, 0, true), (21, 0, 4, 32, 0, true),
        (21, 8, 0, 32, 0, true), (21, 8, 4, 0, 0, true), (21, 8, 4, 32, 0, false)] {
        memory.fill(0);
        let at = memory.as_mut_ptr().cast::<u8>().add(shift);
        let mut about = Lent { memory: at, format, width, height, pitch, device: if known { device } else { 0 }, colors: if format == 41 { gray.as_ptr() } else { core::ptr::null() }, dc: 0, bitmap: 0 };
        let status = D3DKMTCreateDCFromMemory(&mut about);
        if status != 0 {
            say!("{format} {width}x{height} {pitch}+{shift} {known}: {status:x}");
            continue;
        }
        let mut facts = [0i32; 8];
        GetObjectW(about.bitmap, if cfg!(target_pointer_width = "64") { 32 } else { 24 }, facts.as_mut_ptr().cast());
        SetPixel(about.dc, 1, 1, 0x33_3333);
        SetPixel(about.dc, 20, 1, 0xff_ffff);
        GdiFlush();
        let first = memory.iter().flat_map(|word| word.to_le_bytes()).enumerate().find(|(_, byte)| *byte != 0);
        // The program writes, GDI sees it.
        memory.fill(0xffff_ffff);
        let seen = GetPixel(about.dc, 2, 2);
        let ends = [[about.dc, 0], [about.dc, about.bitmap], [about.dc, about.bitmap]].map(|pair| D3DKMTDestroyDCFromMemory(&pair));
        say!("{format} {width}x{height} {pitch}+{shift}: {:?} {first:?} {seen:x} {:x?} {}", &facts[1..4], ends, memory.iter().all(|&word| word == 0xffff_ffff));
    }
    DeleteDC(device);
    out
}
