// SPDX-License-Identifier: GPL-2.0-or-later
//! AVX: Auch die oberen Hälften der Register sind nach einer Ausnahme heil, und ein Behandler findet und ändert sie. Läuft genauso
//! unter Windows.
use crate::{api::*, say};
use core::{arch::asm, sync::atomic::{AtomicU32, Ordering::Relaxed}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetEnabledXStateFeatures() -> nt::Full;
    fn InitializeContext(buffer: *mut u8, flags: u32, state: *mut *mut u8, length: *mut u32) -> i32;
    fn CopyContext(target: *mut u8, flags: u32, source: *mut u8) -> i32;
    fn LocateXStateFeature(state: *mut u8, part: u32, length: *mut u32) -> *mut u8;
    fn GetXStateFeaturesMask(state: *mut u8, parts: *mut u64) -> i32;
    fn SetXStateFeaturesMask(state: *mut u8, parts: nt::Full) -> i32;
    fn IsProcessorFeaturePresent(feature: u32) -> i32;
}
const IS_32: bool = cfg!(target_arch = "x86");
/// So viele Register gibt es.
const COUNT: usize = if IS_32 { 8 } else { 16 };
const ALL: u32 = if IS_32 { 0x1_007f } else { 0x10_005f };
const RIP: usize = if IS_32 { 0xb8 } else { 0xf8 };
static CAUGHT: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn change(pointers: *const [*mut u8; 2]) -> i32 {
    let [record, state] = *pointers;
    if record.cast::<u32>().read() != 0x8000_0003 {
        return 0;
    }
    CAUGHT.fetch_add(1, Relaxed);
    *state.add(RIP).cast::<usize>() += 1;
    let (mut length, mut parts) = (0, 0);
    let upper = LocateXStateFeature(state, 2, &mut length).cast::<u64>();
    assert!(!upper.is_null() && length == 256, "obere Hälften fehlen: {upper:?} {length}");
    assert!(GetXStateFeaturesMask(state, &mut parts) != 0 && parts & 4 != 0, "{parts:x}");
    for register in 0..COUNT {
        assert!(upper.add(2 * register).read() == 100 + register as u64, "ymm{register}: {}", upper.add(2 * register).read());
    }
    upper.write(4711);
    // Der Behandler darf damit rechnen, was er will.
    asm!("vzeroall", out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _, out("xmm7") _);
    #[cfg(not(target_arch = "x86"))]
    asm!("", out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _, out("xmm12") _, out("xmm13") _, out("xmm14") _, out("xmm15") _);
    -1
}

pub unsafe fn run() {
    if GetEnabledXStateFeatures() & 4 == 0 {
        assert!(IsProcessorFeaturePresent(39) == 0);
        say!("AVX: diese CPU kann es nicht");
        return;
    }
    assert!(IsProcessorFeaturePresent(39) != 0 && IsProcessorFeaturePresent(17) != 0);
    let handle = AddVectoredExceptionHandler(1, change as *const () as usize);
    let mut values = [[0u64; 4]; COUNT];
    for (i, value) in values.iter_mut().enumerate() {
        *value = [i as u64, 1, 100 + i as u64, 2];
    }
    let place = values.as_mut_ptr();
    #[cfg(not(target_arch = "x86"))]
    asm!(
        "vmovups ymm0, [{p} + 0]",
        "vmovups ymm1, [{p} + 32]",
        "vmovups ymm2, [{p} + 64]",
        "vmovups ymm3, [{p} + 96]",
        "vmovups ymm4, [{p} + 128]",
        "vmovups ymm5, [{p} + 160]",
        "vmovups ymm6, [{p} + 192]",
        "vmovups ymm7, [{p} + 224]",
        "vmovups ymm8, [{p} + 256]",
        "vmovups ymm9, [{p} + 288]",
        "vmovups ymm10, [{p} + 320]",
        "vmovups ymm11, [{p} + 352]",
        "vmovups ymm12, [{p} + 384]",
        "vmovups ymm13, [{p} + 416]",
        "vmovups ymm14, [{p} + 448]",
        "vmovups ymm15, [{p} + 480]",
        "int3",
        "vmovups [{p} + 0], ymm0",
        "vmovups [{p} + 32], ymm1",
        "vmovups [{p} + 64], ymm2",
        "vmovups [{p} + 96], ymm3",
        "vmovups [{p} + 128], ymm4",
        "vmovups [{p} + 160], ymm5",
        "vmovups [{p} + 192], ymm6",
        "vmovups [{p} + 224], ymm7",
        "vmovups [{p} + 256], ymm8",
        "vmovups [{p} + 288], ymm9",
        "vmovups [{p} + 320], ymm10",
        "vmovups [{p} + 352], ymm11",
        "vmovups [{p} + 384], ymm12",
        "vmovups [{p} + 416], ymm13",
        "vmovups [{p} + 448], ymm14",
        "vmovups [{p} + 480], ymm15",
        "vzeroupper", p = in(reg) place,
        out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _, out("xmm7") _,
        out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _, out("xmm12") _, out("xmm13") _, out("xmm14") _, out("xmm15") _,
    );
    #[cfg(target_arch = "x86")]
    asm!(
        "vmovups ymm0, [{p} + 0]",
        "vmovups ymm1, [{p} + 32]",
        "vmovups ymm2, [{p} + 64]",
        "vmovups ymm3, [{p} + 96]",
        "vmovups ymm4, [{p} + 128]",
        "vmovups ymm5, [{p} + 160]",
        "vmovups ymm6, [{p} + 192]",
        "vmovups ymm7, [{p} + 224]",
        "int3",
        "vmovups [{p} + 0], ymm0",
        "vmovups [{p} + 32], ymm1",
        "vmovups [{p} + 64], ymm2",
        "vmovups [{p} + 96], ymm3",
        "vmovups [{p} + 128], ymm4",
        "vmovups [{p} + 160], ymm5",
        "vmovups [{p} + 192], ymm6",
        "vmovups [{p} + 224], ymm7",
        "vzeroupper", p = in(reg) place,
        out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _, out("xmm7") _,
    );
    assert!(CAUGHT.load(Relaxed) == 1 && RemoveVectoredExceptionHandler(handle) != 0);
    for (i, value) in values.iter().enumerate() {
        assert!(*value == [i as u64, 1, if i == 0 { 4711 } else { 100 + i as u64 }, 2], "ymm{i}: {value:?}");
    }

    // Selbst angelegt: Erst fragen, wie viel Platz es braucht.
    let mut length = 0;
    assert!(InitializeContext(core::ptr::null_mut(), ALL, core::ptr::null_mut(), &mut length) == 0 && GetLastError() == 122 && length > 0x400);
    let mut rooms = [[0u64; 512]; 2];
    let mut states = [core::ptr::null_mut(); 2];
    for (room, state) in rooms.iter_mut().zip(&mut states) {
        let mut length = 4096;
        assert!(InitializeContext(room.as_mut_ptr().cast(), ALL, state, &mut length) != 0);
        assert!(SetXStateFeaturesMask(*state, 4) != 0);
    }
    let places = states.map(|state| LocateXStateFeature(state, 2, &mut 0));
    assert!(places.iter().all(|place| !place.is_null() && place.addr() % 64 == 0), "{places:?}");
    places[0].write(77);
    for (part, wanted) in [160, if IS_32 { 128 } else { 256 }].into_iter().enumerate() {
        let mut length = 0;
        assert!(!LocateXStateFeature(states[0], part as u32, &mut length).is_null() && length == wanted, "Teil {part}: {length}");
    }
    let mut parts = 0;
    assert!(CopyContext(states[1], ALL, states[0]) != 0 && places[1].read() == 77);
    assert!(GetXStateFeaturesMask(states[1], &mut parts) != 0 && parts & 4 != 0);
    say!("AVX: OK");
}
