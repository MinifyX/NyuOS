// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Programme für .NET und ihre Laufzeit von Windows brauchen: Register angehaltener Threads, die Uhr von `winmm`, Bilderlisten als Datei und
//! die Auskünfte der `mscoree`, die ohne Laufzeit genauso ausfallen. Läuft genauso auf echtem Windows, `dotnet.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};
use com::{guid, Guid};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: usize, start: unsafe extern "system" fn(Word) -> u32, parameter: u64, flags: u32, id: *mut u32) -> u64;
    fn SuspendThread(thread: u64) -> u32;
    fn ResumeThread(thread: u64) -> u32;
    fn GetThreadContext(thread: u64, context: *mut u8) -> i32;
    fn SetThreadContext(thread: u64, context: *const u8) -> i32;
    fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    fn ExitThread(code: u32) -> !;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: u64) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn Sleep(milliseconds: u32);
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn RtlMoveMemory(target: *mut u8, source: *const u8, length: usize);
}
#[bridge::import]
#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn timeSetEvent(delay: u32, resolution: u32, target: Word, user: Word, flags: u32) -> u32;
    fn timeKillEvent(id: u32) -> u32;
}
#[bridge::import]
#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn ImageList_Create(width: i32, height: i32, flags: u32, count: i32, grow: i32) -> u64;
    fn ImageList_GetImageCount(list: u64) -> i32;
    fn ImageList_GetIconSize(list: u64, width: *mut i32, height: *mut i32) -> i32;
    fn ImageList_Read(stream: u64) -> u64;
    fn ImageList_Write(list: u64, stream: u64) -> i32;
    fn ImageList_Draw(list: u64, index: i32, dc: u64, x: i32, y: i32, style: u32) -> i32;
    fn ImageList_Destroy(list: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn CreateDIBSection(dc: u64, info: *const i32, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn DeleteDC(dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CreateStreamOnHGlobal(memory: u64, frees: i32, stream: *mut Word) -> u32;
}
#[bridge::import]
#[link(name = "mscoree", kind = "raw-dylib")]
extern "system" {
    fn CLRCreateInstance(class: *const Guid, interface: *const Guid, result: *mut Word) -> u32;
    fn GetFileVersion(path: *const u16, buffer: *mut u16, room: u32, needed: *mut u32) -> u32;
}

static TURNS: AtomicU32 = AtomicU32::new(0);
unsafe extern "system" fn count(event: Word) -> u32 {
    if event != 0 {
        TURNS.store(1, SeqCst);
        WaitForSingleObject(event as u64, u32::MAX);
        return 1;
    }
    loop {
        TURNS.fetch_add(1, SeqCst);
    }
}
unsafe extern "system" fn elsewhere() -> ! {
    ExitThread(77)
}
unsafe extern "system" fn ticked(_id: u32, _message: u32, user: Word, _: Word, _: Word) {
    TURNS.fetch_add(user as u32, SeqCst);
}

#[cfg(target_pointer_width = "64")]
use nt::context::{FLAGS, RIP, RSP, SIZE};
#[cfg(target_pointer_width = "32")]
use nt::context_32::{REGISTERS, SIZE};
#[cfg(target_pointer_width = "32")]
const FLAGS: usize = 0;
#[cfg(target_pointer_width = "32")]
const RIP: usize = REGISTERS + 4 * 11;
#[cfg(target_pointer_width = "32")]
const RSP: usize = REGISTERS + 4 * 14;
/// CONTEXT_CONTROL und CONTEXT_INTEGER, davor steht, für welchen Prozessor
const PARTS: u32 = if size_of::<usize>() == 8 { 0x10_0003 } else { 0x1_0003 };
#[repr(align(16))]
struct Context([u8; SIZE]);
impl Context {
    fn put(&mut self, at: usize, value: usize) {
        self.0[at..at + size_of::<usize>()].copy_from_slice(&value.to_le_bytes());
    }
    fn get(&self, at: usize) -> usize {
        usize::from_le_bytes(self.0[at..at + size_of::<usize>()].try_into().unwrap())
    }
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }

    // Ein Thread rechnet, der andere wartet. Beide machen nach der Freigabe woanders weiter.
    let event = CreateEventW(0, 1, 0, 0);
    for (what, parameter) in [("rechnet", 0), ("wartet", event)] {
        TURNS.store(0, SeqCst);
        let thread = CreateThread(0, 0, count, parameter, 0, core::ptr::null_mut());
        while TURNS.load(SeqCst) == 0 {
            Sleep(1);
        }
        Sleep(20);
        let before = SuspendThread(thread);
        let mut context = Context([0; SIZE]);
        context.0[FLAGS..FLAGS + 4].copy_from_slice(&PARTS.to_le_bytes());
        let got = GetThreadContext(thread, context.0.as_mut_ptr());
        let seen = TURNS.load(SeqCst);
        Sleep(20);
        say!("{what}: {before} {got}, steht {}, Stelle {}", seen == TURNS.load(SeqCst), context.get(RIP) > 0x1_0000);
        context.put(RIP, elsewhere as *const () as usize);
        context.put(RSP, ((context.get(RSP) - 0x400) & !15) - size_of::<usize>());
        let set = SetThreadContext(thread, context.0.as_ptr());
        let after = ResumeThread(thread);
        if parameter != 0 {
            // Vorher käme er nicht wieder ins Programm.
            SetEvent(event);
        }
        let (ended, mut code) = (WaitForSingleObject(thread, 5000), 0);
        GetExitCodeThread(thread, &mut code);
        say!("  {set} {after}, Ende {ended} mit {code}");
        CloseHandle(thread);
    }
    CloseHandle(event);

    // Die Uhr ruft einmal oder immer wieder, oder sie setzt ein Ereignis.
    TURNS.store(0, SeqCst);
    let once = timeSetEvent(5, 0, ticked as *const () as Word, 5, 0);
    Sleep(150);
    say!("Uhr einmal: {} {}", once != 0, TURNS.load(SeqCst));
    let often = timeSetEvent(5, 0, ticked as *const () as Word, 1, 1);
    Sleep(300);
    let stopped = timeKillEvent(often);
    Sleep(30);
    let seen = TURNS.load(SeqCst);
    Sleep(60);
    say!("Uhr oft: {} {stopped}, danach still {}", seen > 8, seen == TURNS.load(SeqCst));
    let bell = CreateEventW(0, 0, 0, 0);
    let rings = timeSetEvent(5, 0, bell as Word, 0, 0x10);
    say!("Uhr mit Ereignis: {} {}", rings != 0, WaitForSingleObject(bell, 5000));
    say!("Uhr falsch: {} {}", timeSetEvent(0, 0, ticked as *const () as Word, 0, 0), timeKillEvent(0xffff_0000));
    CloseHandle(bell);

    // Eine Bilderliste, wie sie in den Ressourcen von Windows Forms steckt: Fassung 0x101, vier Bilder je Zeile, 8 Bit mit Farbtafel und Maske
    let stream = || {
        let mut stream = 0;
        CreateStreamOnHGlobal(0, 1, &mut stream);
        stream as u64
    };
    let fill = |stream: u64, bytes: &[u8]| {
        let mut done = 0u32;
        bridge::call!(com::address(stream, 4); unsafe extern "system" fn(u64, *const u8, u32, *mut u32) -> u32; stream, bytes.as_ptr(), bytes.len() as u32, &mut done);
        rewind(stream);
    };
    let mut file = Vec::from(*b"IL");
    for value in [0x101u16, 5, 8, 4, 2, 2, 0xffff, 0xffff, 9, 0xffff, 0xffff, 0xffff, 0xffff] {
        file.extend(value.to_le_bytes());
    }
    let mut bitmap = |depth: u32, colors: &[u32], rows: &[u8]| {
        let start = 54 + 4 * colors.len() as u32;
        file.extend(b"BM");
        for value in [start + rows.len() as u32, 0, start, 40, 8, 4, 1 | depth << 16, 0, rows.len() as u32, 0, 0, 0, 0].into_iter().chain(colors.iter().copied()) {
            file.extend(value.to_le_bytes());
        }
        file.extend(rows);
    };
    let colors: Vec<u32> = (0..256u32).map(|i| i * 0x01_0305 & 0xff_ffff).collect();
    // Durchsichtiges ist darin schwarz, sonst mischt Windows es mit dem Hintergrund.
    const CLEAR: [u8; 5] = [1, 16, 23, 27, 28];
    let rows: Vec<u8> = (0..32u8).map(|i| if CLEAR.contains(&i) { 0 } else { i * 7 + 1 }).collect();
    bitmap(8, &colors, &rows);
    bitmap(1, &[0, 0xff_ffff], &[0x40, 0, 0, 0, 0, 0, 0, 0, 0x81, 0, 0, 0, 0x18, 0, 0, 0]);
    let source = stream();
    fill(source, &file);
    let list = ImageList_Read(source);
    out += &described(list);
    com::release(source);

    // Selbst geschrieben und wieder gelesen
    let copy = stream();
    say!("geschrieben: {}", ImageList_Write(list, copy));
    rewind(copy);
    let second = ImageList_Read(copy);
    out += &described(second);
    com::release(copy);
    let empty = stream();
    fill(empty, &file[..20]);
    say!("zu kurz: {}", ImageList_Read(empty) != 0);
    com::release(empty);
    ImageList_Destroy(list);
    ImageList_Destroy(second);
    let bare = ImageList_Create(3, 4, 0x20, 1, 1);
    let kept = stream();
    say!("leer: {}", ImageList_Write(bare, kept));
    ImageList_Destroy(bare);
    com::release(kept);

    let (from, mut to) = ([1u8, 2, 3, 4, 5], [0u8; 5]);
    RtlMoveMemory(to.as_mut_ptr(), from.as_ptr(), 4);
    RtlMoveMemory(to.as_mut_ptr().add(1), to.as_ptr(), 4);
    say!("RtlMoveMemory: {to:?}");

    // Von der Laufzeit selbst nur, was auch ohne sie gilt
    const NONE: Guid = guid(1, 2, 3, [4; 8]);
    const META_HOST_CLASS: Guid = guid(0x9280_188d, 0x0e8e, 0x4867, [0xb3, 0x0c, 0x7f, 0xa8, 0x38, 0x84, 0xe8, 0xde]);
    const META_HOST: Guid = guid(0xd332_db9e, 0xb9b3, 0x4125, [0x82, 0x07, 0xa1, 0x48, 0x84, 0xf5, 0x32, 0x16]);
    let mut object: Word = 5;
    say!("CLRCreateInstance: {:x} {:x} {:x}", CLRCreateInstance(&NONE, &META_HOST, &mut object), CLRCreateInstance(&META_HOST_CLASS, &NONE, &mut object),
        CLRCreateInstance(&META_HOST_CLASS, &META_HOST, core::ptr::null_mut()));
    let made = CLRCreateInstance(&META_HOST_CLASS, &META_HOST, &mut object);
    let (host, unknown, mut info): (_, Vec<u16>, Word) = (object as u64, "v9.9.9\0".encode_utf16().collect(), 0);
    let missing = bridge::call!(com::address(host, 3); unsafe extern "system" fn(u64, *const u16, *const Guid, *mut Word) -> u32; host, unknown.as_ptr(), &META_HOST, &mut info);
    say!("ICLRMetaHost: {made:x}, unbekannte Fassung {missing:x}");
    com::release(host);
    let mut folder = [0u16; 260];
    let length = GetSystemDirectoryW(folder.as_mut_ptr(), 260) as usize;
    for name in ["kernel32.dll", "gibtesnicht.dll"] {
        let path: Vec<u16> = folder[..length].iter().copied().chain(format!("\\{name}\0").encode_utf16()).collect();
        let (mut buffer, mut needed) = ([0u16; 50], 0);
        say!("GetFileVersion {name}: {:x}", GetFileVersion(path.as_ptr(), buffer.as_mut_ptr(), 50, &mut needed));
    }
    out
}
unsafe fn rewind(stream: u64) {
    #[cfg(target_pointer_width = "64")]
    bridge::call!(com::address(stream, 5); unsafe extern "system" fn(u64, i64, u32, u64) -> u32; stream, 0i64, 0u32, 0u64);
    // Der Abstand braucht dort zwei Plätze.
    #[cfg(target_pointer_width = "32")]
    bridge::call!(com::address(stream, 5); unsafe extern "system" fn(u64, u32, u32, u32, u64) -> u32; stream, 0u32, 0u32, 0u32, 0u64);
}
/// Größe, Zahl und jedes Bild auf Grün gemalt
unsafe fn described(list: u64) -> String {
    let (mut width, mut height) = (0, 0);
    ImageList_GetIconSize(list, &mut width, &mut height);
    let count = ImageList_GetImageCount(list);
    let mut out = format!("Liste: {} {count} mal {width}x{height}\n", list != 0);
    let (dc, mut bits) = (CreateCompatibleDC(0), core::ptr::null_mut());
    let info = [40, 2, -2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let bitmap = CreateDIBSection(dc, info.as_ptr(), 0, &mut bits, 0, 0);
    let old = SelectObject(dc, bitmap);
    for i in 0..count {
        let pixels = core::slice::from_raw_parts_mut(bits, 4);
        pixels.fill(0x00_ff00);
        let done = ImageList_Draw(list, i, dc, 0, 0, 1);
        out += &format!("  {i}: {done}");
        pixels.iter().for_each(|pixel| out += &format!(" {:06x}", pixel & 0xff_ffff));
        out.push('\n');
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    out
}
