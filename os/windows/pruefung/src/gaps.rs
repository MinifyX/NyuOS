// SPDX-License-Identifier: GPL-2.0-or-later
//! Funktionen, die Browser erst bei Bedarf laden. Läuft genauso auf echtem Windows, `gaps.txt` ist von dort.
use alloc::{format, string::String};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CloseHandle(handle: u64) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, action: u32, flags: u32, template: u64) -> u64;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, target: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn LoadLibraryA(name: *const u8) -> u64;
    fn GetProcAddress(library: u64, name: *const u8) -> u64;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn PropVariantCopy(target: *mut u8, source: *const u8) -> u32;
    fn PropVariantClear(variant: *mut u8) -> u32;
    fn CreateStreamOnHGlobal(memory: u64, free: i32, stream: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetMalloc(result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "kernelbase", kind = "raw-dylib")]
extern "system" {
    fn CompareObjectHandles(first: u64, second: u64) -> i32;
}
const PROCESS: u64 = u64::MAX;
const THREAD: u64 = u64::MAX - 1;

fn wide(text: &str) -> alloc::vec::Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
type Guid = [u8; 16];
const fn own(first: u8) -> Guid {
    [first, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]
}
const UNKNOWN: Guid = own(0);
const STREAM: Guid = own(12);
const STORAGE: Guid = own(11);
const DROP: Guid = own(0x22);
/// Funktion eines Objekts: 1 hält es fest, 2 gibt es frei. Liefert, wie oft es danach gehalten wird.
unsafe fn count(object: u64, which: usize) -> u32 {
    let table = (object as usize as *const *const usize).read();
    let function = table.add(which).read();
    bridge::call!(function; unsafe extern "system" fn(u64) -> u32; object)
}
unsafe fn holds(object: u64) -> u32 {
    count(object, 1);
    count(object, 2)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    // Dasselbe Objekt
    let name = wide("Nyu Vergleich");
    let (one, two) = (CreateEventW(0, 0, 0, name.as_ptr()), CreateEventW(0, 0, 0, null_mut()));
    let again = OpenEventW(0x10_0000, 0, name.as_ptr());
    let (mut copy, mut process) = (0, 0);
    DuplicateHandle(PROCESS, one, PROCESS, &mut copy, 0x10_0000, 0, 0);
    DuplicateHandle(PROCESS, PROCESS, PROCESS, &mut process, 0, 0, 2);
    let open = || CreateFileW(wide(r"C:\Windows").as_ptr(), 0, 7, 0, 3, 0x200_0000, 0);
    let (first, second) = (open(), open());
    for (what, a, b) in [("selbst", one, one), ("Kopie", one, copy), ("über den Namen", one, again), ("anderes", one, two), ("Prozess", process, PROCESS), ("Prozess und Thread", process, THREAD),
        ("zweimal geöffnet", first, second), ("nichts", one, 0), ("beide nichts", 0, 0), ("falsch", 0x7ffc, one)] {
        SetLastError(7);
        let same = CompareObjectHandles(a, b);
        say!("{what}: {same} {}", if same == 0 { GetLastError() } else { 0 });
    }
    for handle in [one, two, again, copy, process, first, second] { CloseHandle(handle); }
    // PROPVARIANT

    let make = |kind: u16, words: [usize; 2]| {
        let mut value = [0u64; 3];
        value.as_mut_ptr().cast::<u16>().write(kind);
        value.as_mut_ptr().add(1).cast::<[usize; 2]>().write(words);
        value
    };
    let word = |value: &[u64; 3], at: usize| value.as_ptr().add(1).cast::<usize>().add(at).read();
    let (text, narrow, bytes) = (wide("Hallo"), b"abc\0", [1u8, 2, 3, 4, 5]);
    for (kind, words) in [(0u16, [5, 6]), (3, [42, 0]), (30, [narrow.as_ptr() as usize, 0]), (31, [text.as_ptr() as usize, 0]), (31, [0, 0]), (72, [bytes.as_ptr() as usize, 0]),
        (12, [0, 0]), (14, [0, 0]), (200, [0, 0])] {
        if kind == 72 { continue; } // unten, mit 16 Bytes
        let (source, mut target) = (make(kind, words), [7u64; 3]);
        let result = PropVariantCopy(target.as_mut_ptr().cast(), source.as_ptr().cast());
        let place = word(&target, 0);
        let own = result == 0 && matches!(kind, 30 | 31) && words[0] != 0;
        say!("Art {kind}: {result:x} {} {}", if result == 0 { target[0] as u16 } else { 0 }, if own { format!("{} {:x?}", place != words[0], core::slice::from_raw_parts(place as *const u8, 4)) }
            else if result == 0 { format!("{place:x}") } else { String::new() });
        if result == 0 { say!("  frei {:x}", PropVariantClear(target.as_mut_ptr().cast())); }
    }
    let class = [9u8; 16];
    let (source, mut target) = (make(72, [class.as_ptr() as usize, 0]), [0u64; 3]);
    say!("Kennung {:x} {}", PropVariantCopy(target.as_mut_ptr().cast(), source.as_ptr().cast()), (word(&target, 0) as *const [u8; 16]).read() == class);
    PropVariantClear(target.as_mut_ptr().cast());
    let mut source = make(65, [0, bytes.as_ptr() as usize]);
    source.as_mut_ptr().add(1).cast::<u32>().write(5);
    say!("Bytes {:x} {:?} {}", PropVariantCopy(target.as_mut_ptr().cast(), source.as_ptr().cast()), core::slice::from_raw_parts(word(&target, 1) as *const u8, 5), word(&target, 1) != bytes.as_ptr() as usize);
    PropVariantClear(target.as_mut_ptr().cast());
    let mut stream = 0;
    CreateStreamOnHGlobal(0, 1, &mut stream);
    let source = make(13, [stream as usize, 0]);
    say!("Objekt {:x} {} hält {}", PropVariantCopy(target.as_mut_ptr().cast(), source.as_ptr().cast()), word(&target, 0) == stream as usize, holds(stream));
    PropVariantClear(target.as_mut_ptr().cast());
    say!("danach {}", holds(stream));
    // QISearch, Nummer 219
    let search = GetProcAddress(LoadLibraryA(c"shlwapi.dll".as_ptr().cast()), 219 as *const u8);
    let (known, other) = (STREAM, STORAGE);
    let table: [usize; 6] = [&raw const known as usize, 0, &raw const other as usize, 0, 0, 0];
    for (what, kind) in [("bekannt", STREAM), ("zweite", STORAGE), ("Grundlage", UNKNOWN), ("fremd", DROP)] {
        let mut found = 7u64;
        let result = bridge::call!(search as usize; unsafe extern "system" fn(u64, *const usize, *const Guid, *mut u64) -> u32; stream, table.as_ptr(), &kind, &mut found);
        say!("QISearch {what}: {result:x} {} {}", found == stream, found == 0);
        if result == 0 { count(found, 2); }
    }
    count(stream, 2);
    // Das alte Winsock zählt anders als `ws2_32`: Nummer 12 ist hier `ioctlsocket`, dort `inet_ntoa`. Firefox ruft es nur über Nummern auf.
    let (old, new) = (LoadLibraryA(c"wsock32.dll".as_ptr().cast()), LoadLibraryA(c"ws2_32.dll".as_ptr().cast()));
    for (name, number, newer) in [(c"closesocket", 3, 3), (c"inet_addr", 10, 11), (c"inet_ntoa", 11, 12), (c"ioctlsocket", 12, 10), (c"socket", 23, 23), (c"WSAStartup", 115, 115)] {
        let by_number = |library, number: usize| GetProcAddress(library, number as *const u8);
        let same = |library, number| by_number(library, number) != 0 && by_number(library, number) == GetProcAddress(library, name.as_ptr().cast());
        say!("wsock32 {name:?}: {} {}", same(old, number), same(new, newer));
    }
    for (name, number) in [(c"WSARecvEx", 1107), (c"TransmitFile", 1140), (c"AcceptEx", 1141), (c"GetAcceptExSockaddrs", 1142)] {
        let found = GetProcAddress(old, number as *const u8);
        say!("wsock32 {name:?}: {}", found != 0 && found == GetProcAddress(old, name.as_ptr().cast()));
    }
    let number = |number: usize| GetProcAddress(old, number as *const u8) as usize;
    let mut data = [0u64; 64];
    say!("WSAStartup {}", bridge::call!(number(115); unsafe extern "system" fn(u32, *mut u64) -> i32; 0x101, data.as_mut_ptr()));
    let socket = bridge::call!(number(23); unsafe extern "system" fn(i32, i32, i32) -> nt::Word; 2, 1, 0);
    // Nicht warten, wie es Firefox bei jeder Verbindung zuerst einstellt
    say!("ioctlsocket {}", bridge::call!(number(12); unsafe extern "system" fn(nt::Word, u32, *mut u32) -> i32; socket, 0x8004_667e, &mut 1));
    say!("inet_addr {:x}", bridge::call!(number(10); unsafe extern "system" fn(*const u8) -> u32; c"192.0.2.7".as_ptr().cast()));
    say!("closesocket {}", bridge::call!(number(3); unsafe extern "system" fn(nt::Word) -> i32; socket));
    say!("WSACleanup {}", bridge::call!(number(116); unsafe extern "system" fn() -> i32;));
    let mut memory = 0;
    say!("SHGetMalloc {:x} {}", SHGetMalloc(&mut memory), memory != 0);
    // Erst bei Bedarf geladen, und dann muss alles da sein.
    for (library, names) in [("userenv", &["RegisterGPNotification"][..]), ("mfplat", &["MFStartup", "MFTEnumEx"]), ("esent", &["JetInit"]), ("wevtapi", &["EvtQuery"]), ("winusb", &["WinUsb_Free"]),
        ("dcomp", &["DCompositionCreateDevice"]), ("cryptui", &["CryptUIDlgViewCertificateW"]), ("ndfapi", &["NdfCloseIncident"]), ("dwmapi", &["DwmDefWindowProc"])] {
        let library_name = format!("{library}.dll\0");
        let library_at = LoadLibraryA(library_name.as_ptr());
        for name in names {
            say!("{library}!{name}: {}", GetProcAddress(library_at, format!("{name}\0").as_ptr()) != 0);
        }
    }
    // Vivaldi startet nicht, wenn diese hier fehlt.
    let stride = GetProcAddress(LoadLibraryA(c"mfplat.dll".as_ptr().cast()), c"MFGetStrideForBitmapInfoHeader".as_ptr().cast());
    for format in [20, 22, 24, 28, 113, 0, 1].into_iter().chain([b"NV12", b"YUY2", b"P010", b"AYUV", b"Y41P", b"H264"].map(|name| u32::from_le_bytes(*name))) {
        let [wide, odd] = [100, 101].map(|width| {
            let mut bytes = 77;
            let status = bridge::call!(stride; unsafe extern "system" fn(u32, u32, *mut i32) -> u32; format, width, &mut bytes);
            (status, bytes)
        });
        say!("Zeile {format:x}: {:x} {} {}", wide.0, wide.1, odd.1);
    }
    out
}
