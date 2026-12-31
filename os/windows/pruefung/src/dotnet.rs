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
    #[allow(dead_code)] // nur mit 64 Bit
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn RtlMoveMemory(target: *mut u8, source: *const u8, length: usize);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn SystemParametersInfoW(action: u32, number: u32, target: *mut u32, change: u32) -> i32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlInitializeBitMap(bits: *mut [Word; 2], words: *mut u32, count: u32);
    fn RtlSetBits(bits: *const [Word; 2], start: u32, count: u32);
    fn RtlClearBits(bits: *const [Word; 2], start: u32, count: u32);
    fn RtlFindClearBitsAndSet(bits: *const [Word; 2], count: u32, hint: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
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

    // WPF fragt beim Start nach allem, was der Benutzer unter Windows einstellen kann. Fehlt eine Antwort, bricht es ab.
    for (action, size) in [(0x66, 0), (0x62, 0), (0x64, 0), (0x6a, 0), (0x16, 0), (0x19, 0), (0x44, 0), (0x5f, 0), (0x70, 0), (0x100e, 0), (0x1022, 0), (0x103e, 0), (0x2b, 20), (0x2b, 19), (0x48, 4), (0x2d, 104)] {
        let mut values = [77u32; 27];
        if size != 0 {
            values[0] = size;
        }
        let result = SystemParametersInfoW(action, size, values.as_mut_ptr(), 0);
        say!("Einstellung {action:x}: {result} {:?}", &values[..if size == 20 { 5 } else { 2 }]);
    }

    // Listen aus Bits: gesucht wird ab dem Hinweis, dann von vorn.
    let (mut words, mut bits) = ([0xffff_00f0u32, 0, u32::MAX], [0; 2]);
    RtlInitializeBitMap(&mut bits, words.as_mut_ptr(), 70);
    let found = [(4, 0), (4, 0), (3, 10), (1, 0), (0, 5), (8, 20), (100, 0), (2, 60), (1, 63), (1, 64), (5, 69), (1, 200), (0, 64), (0, 70)]
        .map(|(count, hint)| RtlFindClearBitsAndSet(&bits, count, hint) as i32);
    say!("Bits: {found:?} {words:x?}");
    RtlClearBits(&bits, 3, 40);
    RtlSetBits(&bits, 30, 5);
    say!("  {words:x?}");
    turning();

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
/// Windows bringt diese Bibliothek nicht mit. Wo sie fehlt, wird nichts geprüft, und deshalb steht hier nichts in der Liste.
unsafe fn turning() {
    type Matrix = [[f32; 4]; 4];
    let library = LoadLibraryA(c"d3dx9_43.dll".as_ptr().cast());
    if library == 0 {
        return;
    }
    macro_rules! get {
        ($name:literal, ($($type:ty),*) -> $result:ty) => {
            core::mem::transmute::<usize, unsafe extern "system" fn($($type),*) -> $result>(GetProcAddress(library, $name.as_ptr().cast()) as usize)
        };
    }
    let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
    let same = |a: &Matrix, b: &Matrix| near(a.as_flattened(), b.as_flattened());
    let multiply = get!(c"D3DXMatrixMultiply", (*mut Matrix, *const Matrix, *const Matrix) -> *mut Matrix);
    let scale = get!(c"D3DXMatrixScaling", (*mut Matrix, f32, f32, f32) -> *mut Matrix);
    let about = get!(c"D3DXMatrixRotationAxis", (*mut Matrix, *const [f32; 3], f32) -> *mut Matrix);
    let flat = get!(c"D3DXMatrixRotationZ", (*mut Matrix, f32) -> *mut Matrix);
    let shift = get!(c"D3DXMatrixTranslation", (*mut Matrix, f32, f32, f32) -> *mut Matrix);
    let around = get!(c"D3DXMatrixRotationQuaternion", (*mut Matrix, *const [f32; 4]) -> *mut Matrix);
    let split = get!(c"D3DXMatrixDecompose", (*mut [f32; 3], *mut [f32; 4], *mut [f32; 3], *const Matrix) -> u32);
    let invert = get!(c"D3DXMatrixInverse", (*mut Matrix, *mut f32, *const Matrix) -> *mut Matrix);
    let size = get!(c"D3DXMatrixDeterminant", (*const Matrix) -> f32);
    let look = get!(c"D3DXMatrixLookAtRH", (*mut Matrix, *const [f32; 3], *const [f32; 3], *const [f32; 3]) -> *mut Matrix);
    let point = get!(c"D3DXVec3TransformCoord", (*mut [f32; 3], *const [f32; 3], *const Matrix) -> *mut [f32; 3]);

    let mut one = [[0.0; 4]; 4];
    assert_eq!(scale(&mut one, 1.0, 1.0, 1.0), &raw mut one);
    let (mut a, mut b, mut out, mut spot) = (one, one, one, [1.0f32, 0.0, 0.0]);
    // Eine Vierteldrehung um z, einmal so und einmal über die Achse
    flat(&mut a, core::f32::consts::FRAC_PI_2);
    about(&mut b, &[0.0, 0.0, 7.0], core::f32::consts::FRAC_PI_2);
    assert!(same(&a, &b));
    point(&mut spot, &spot.clone(), &a);
    assert!(near(&spot, &[0.0, 1.0, 0.0]));
    // Zusammengesetzt, zerlegt und wieder zusammengesetzt, auch gespiegelt und bei fast einer halben Drehung
    for (sizes, angle) in [([2.0, 3.0, 0.5], 0.7), ([1.0, -4.0, 2.0], 3.1), ([1.0, 1.0, 1.0], 0.0)] {
        let whole = |out: &mut Matrix, turn: &Matrix, sizes: [f32; 3], place: [f32; 3]| {
            let (mut large, mut moved) = (one, one);
            scale(&mut large, sizes[0], sizes[1], sizes[2]);
            shift(&mut moved, place[0], place[1], place[2]);
            multiply(out, &large, turn);
            multiply(out, out, &moved);
        };
        about(&mut b, &[1.0, -2.0, 0.5], angle);
        whole(&mut a, &b, sizes, [5.0, 6.0, -7.0]);
        let (mut found, mut turn, mut place, mut volume) = ([0.0; 3], [0.0; 4], [0.0; 3], 0.0);
        assert_eq!(split(&mut found, &mut turn, &mut place, &a), 0);
        around(&mut b, &turn);
        whole(&mut out, &b, found, place);
        assert!(same(&a, &out), "{sizes:?}: {found:?} {turn:?} {place:?}");
        invert(&mut b, &mut volume, &a);
        assert!((volume - sizes[0] * sizes[1] * sizes[2]).abs() < 1e-3 && size(&a) == volume);
        multiply(&mut out, &a, &b);
        assert!(same(&out, &one));
    }
    scale(&mut a, 1.0, 0.0, 1.0);
    assert!(invert(&mut b, core::ptr::null_mut(), &a).is_null());
    // Von z = 5 zum Ursprung: Was dort liegt, ist fünf entfernt.
    look(&mut a, &[0.0, 0.0, 5.0], &[0.0; 3], &[0.0, 1.0, 0.0]);
    point(&mut spot, &[1.0, 2.0, 0.0], &a);
    assert!(near(&spot, &[1.0, 2.0, -5.0]));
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

#[cfg(target_pointer_width = "64")]
/// Ein Programm mit reinem Zwischencode. Bis dorthin kommt es hier nie, der Kopf reicht.
fn program(only_32: bool) -> Vec<u8> {
    const TEXT: usize = 0x200;
    let mut file = alloc::vec![0u8; 0x400];
    let mut put = |at: usize, values: &[u32]| values.iter().enumerate().for_each(|(i, value)| file[at + 4 * i..at + 4 * i + 4].copy_from_slice(&value.to_le_bytes()));
    put(0, &[0x5a4d]);
    put(0x3c, &[0x40]);
    // Kennung, Prozessor und Abschnitte, dann Größe des zweiten Kopfs und Merkmale
    put(0x40, &[0x4550, 0x1_014c, 0, 0, 0, 0x0022_00e0, 0x10b]);
    // Wunschadresse, Ausrichtung, Fassung von Windows, Größen, Konsole, Stapel, Verzeichnisse
    put(0x58 + 28, &[0x40_0000, 0x2000, 0x200, 4, 0, 4, 0, 0x4000, 0x200, 0, 0x8540_0003, 0x10_0000, 0x1000, 0x10_0000, 0x1000, 0, 16]);
    put(0x58 + 96 + 14 * 8, &[0x2000, 72]);
    put(0x58 + 224, &[u32::from_le_bytes(*b".tex"), u32::from(b't'), 0x200, 0x2000, 0x200, TEXT as u32, 0, 0, 0, 0x6000_0020]);
    put(TEXT, &[72, 5 << 16 | 2, 0, 0, if only_32 { 3 } else { 1 }]);
    file
}
/// Fehlt die Laufzeit, sagt NyuOS das und stürzt nicht ab. Wine Mono gehört nicht zu den Tests, hier ist sie deshalb nie da.
#[cfg(target_pointer_width = "64")]
pub unsafe fn without_runtime() {
    for only_32 in [false, true] {
        let mut folder = [0u16; 300];
        let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
        let path = format!("{}nyu-dotnet.exe", String::from_utf16_lossy(&folder[..length]));
        let (file, bytes, mut done) = (CreateFileW(crate::wide(&path).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0), program(only_32), 0);
        assert!(WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut done, 0) != 0 && done as usize == bytes.len());
        CloseHandle(file);
        let (text, code) = crate::commands::output(&format!("C:\\Windows\\System32\\cmd.exe /c \"\"{path}\" 2>&1\""), "C:\\", &[]);
        let text = String::from_utf8_lossy(&text);
        assert!(text.contains("Dieses Programm braucht das .NET Framework.") && code as u32 == 0x8013_1700, "{text} mit {code:x}");
    }
}
