// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufrufe, hinter die sich die Sandbox von Chrome und Firefox setzt: Aufbau in der `ntdll`, Token ohne Benutzer und Angaben zu Dateien.
//! Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtOpenProcessTokenEx(process: u64, access: u32, attributes: u32, token: *mut u64) -> u32;
    fn NtOpenThreadTokenEx(thread: u64, access: u32, as_self: u8, attributes: u32, token: *mut u64) -> u32;
    fn NtImpersonateAnonymousToken(thread: u64) -> u32;
    fn NtQueryObject(handle: u64, class: u32, target: *mut u8, length: u32, needed: *mut u32) -> u32;
    fn NtSignalAndWaitForSingleObject(signal: u64, wait: u64, alertable: u8, timeout: *const i64) -> u32;
    fn NtQueryAttributesFile(attributes: *const Attributes, facts: *mut u8) -> u32;
    fn NtQueryFullAttributesFile(attributes: *const Attributes, facts: *mut u8) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CloseHandle(handle: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn QueryDosDeviceW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
    fn CreateMutexExW(security: *const u8, name: *const u16, flags: u32, access: u32) -> u64;
    fn CreateEventExW(security: *const u8, name: *const u16, flags: u32, access: u32) -> u64;
    fn CreateSemaphoreW(security: *const u8, first: i32, most: i32, name: *const u16) -> u64;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn DuplicateHandle(process: u64, handle: u64, target: u64, new: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn GetHandleInformation(handle: u64, flags: *mut u32) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn GetModuleHandleA(name: *const u8) -> u64;
    #[cfg(target_arch = "x86_64")]
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RevertToSelf() -> i32;
    fn GetTokenInformation(token: u64, class: u32, target: *mut u8, length: u32, needed: *mut u32) -> i32;
}
#[repr(C)]
struct Text {
    length: u16,
    capacity: u16,
    start: *const u16,
}
#[repr(C)]
struct Attributes {
    length: u32,
    root: nt::Word,
    name: *const Text,
    flags: u32,
    security: nt::Word,
    quality: nt::Word,
}
const PROCESS: u64 = -1i64 as u64;
const THREAD: u64 = -2i64 as u64;
const QUERY: u32 = 8;

/// Meldet das eine und wartet auf das andere. Geht das Warten nicht, darf auch nichts gemeldet sein.
unsafe fn signals(event: u64) -> String {
    let null = core::ptr::null();
    let (other, semaphore, mutex) = (CreateEventExW(null, null.cast(), 0, 0x1f_0003), CreateSemaphoreW(null, 0, 1, null.cast()), CreateMutexExW(null, null.cast(), 1, 0x1f_0001));
    let mut deaf = 0;
    DuplicateHandle(PROCESS, other, PROCESS, &mut deaf, 2, 0, 0);
    let mut out = String::new();
    let now = 0i64;
    for (what, signal, wait) in [("Ereignis, dasselbe", event, event), ("anderes", event, other), ("Semaphor", semaphore, semaphore), ("noch einmal", semaphore, other), ("voll", semaphore, other),
        ("eigener Mutex", mutex, event), ("fremder Mutex", mutex, other), ("falsch", 0x7ff0, other), ("falsches Warten", event, 0x7ff0), ("ohne Recht", event, deaf), ("Prozess", PROCESS, other)] {
        let status = NtSignalAndWaitForSingleObject(signal, wait, 0, &now);
        out += &format!("{what}: {status:x}, danach {}\n", WaitForSingleObject(event, 0));
    }
    for handle in [other, semaphore, mutex, deaf] {
        CloseHandle(handle);
    }
    out
}

/// Rechte, Art, Name und Längen, wie `NtQueryObject` sie nennt
unsafe fn facts() -> String {
    let null = core::ptr::null();
    let name: Vec<u16> = "Nyu Auskunft\0".encode_utf16().collect();
    let (event, plain, semaphore, mutex) = (CreateEventExW(null, name.as_ptr(), 0, 0x10_0002), CreateEventExW(null, null.cast(), 0, 0x1f_0003), CreateSemaphoreW(null, 0, 1, null.cast()), CreateMutexExW(null, null.cast(), 1, 0x1f_0001));
    let nul: Vec<u16> = "NUL\0".encode_utf16().collect();
    let folder: Vec<u16> = "C:\\Windows\0".encode_utf16().collect();
    let (nul, folder) = (CreateFileW(nul.as_ptr(), 0x8000_0000, 3, 0, 3, 0, 0), CreateFileW(folder.as_ptr(), 0x10_0080, 7, 0, 3, 0x200_0000, 0));
    let word = size_of::<usize>();
    let mut out = String::new();
    let mut data = [0u32; 512];
    for (what, handle) in [("Ereignis", event), ("ohne Namen", plain), ("Semaphor", semaphore), ("Mutex", mutex), ("NUL", nul), ("Ordner", folder), ("falsch", 0x7ff0)] {
        let place = data.as_mut_ptr().cast::<u8>();
        let status = NtQueryObject(handle, 0, place, 56, core::ptr::null_mut());
        out += &format!("{what}: {status:x}");
        if status != 0 {
            out += "\n";
            continue;
        }
        out += &format!(" Rechte {:x} Kennzeichen {:x}\n", data[1], data[0]);
        // Der Pfad eines Ordners nennt den Datenträger, der ist überall ein anderer.
        for (class, head, sizes) in [(1, 2 * word, [0, 8, 16, 2000]), (2, 88 + 2 * word, [0, 8, 64, 2000])] {
            for size in sizes {
                let mut needed = 0;
                let status = NtQueryObject(handle, class, data.as_mut_ptr().cast(), size, &mut needed);
                let start = data.as_ptr().cast::<u16>();
                let (length, most) = (usize::from(start.read()), start.add(1).read());
                let text = core::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(head).cast::<u16>(), length / 2);
                let text = if status == 0 { String::from_utf16_lossy(text) } else { String::new() };
                if text.contains("Volume") {
                    assert!(text.ends_with("\\Windows") && usize::from(most) == length + 2 && needed as usize == head + length + 2, "{text} {length} {most} {needed}");
                } else if what != "Ordner" || class == 2 {
                    out += &format!("  {class} {size}: {status:x} {needed} {text}{}\n", if status == 0 { format!(" {length} {most}") } else { String::new() });
                }
            }
            if class == 2 {
                let at = word / 2;
                out += &format!("  allgemein {:x} {:x} {:x} {:x} alle {:x}\n", data[at + 12], data[at + 13], data[at + 14], data[at + 15], data[at + 16]);
            }
        }
    }
    // Der Name eines Ordners öffnet ihn auch wieder, und „C:“ ist sein Anfang.
    let mut volume = [0u16; 300];
    let drive: Vec<u16> = "C:\0".encode_utf16().collect();
    let length = QueryDosDeviceW(drive.as_ptr(), volume.as_mut_ptr(), 300) as usize;
    NtQueryObject(folder, 1, data.as_mut_ptr().cast(), 2000, core::ptr::null_mut());
    let text = data.as_ptr().cast::<Text>();
    let full = core::slice::from_raw_parts((*text).start, usize::from((*text).length) / 2);
    assert!(length > 2 && full.starts_with(&volume[..length - 2]) && full.len() == length - 2 + 8, "{} {}", String::from_utf16_lossy(full), String::from_utf16_lossy(&volume[..length]));
    let about = Attributes { length: size_of::<Attributes>() as u32, root: nt::Word::default(), name: text, flags: 0x40, security: nt::Word::default(), quality: nt::Word::default() };
    let mut found = [0u64; 8];
    out += &format!("mit dem Gerätenamen: {:x}\n", NtQueryAttributesFile(&about, found.as_mut_ptr().cast()));
    for handle in [event, plain, semaphore, mutex, nul, folder] {
        CloseHandle(handle);
    }
    out
}

/// `mov r10, rcx` und `mov eax, NUMMER`, Byte für Byte, und weit genug auseinander
#[cfg(target_arch = "x86_64")]
unsafe fn shapes() {
    let module = GetModuleHandleA(b"ntdll.dll\0".as_ptr());
    for name in ["NtOpenThread", "NtOpenProcess", "NtOpenProcessToken", "NtSetInformationThread", "NtImpersonateAnonymousToken", "NtOpenSection", "NtOpenThreadToken",
        "NtOpenProcessTokenEx", "NtOpenThreadTokenEx", "NtCreateFile", "NtOpenFile", "NtQueryAttributesFile", "NtQueryFullAttributesFile", "NtSetInformationFile",
        "NtCreateSection", "NtMapViewOfSection", "NtUnmapViewOfSection"] {
        let at = GetProcAddress(module, format!("{name}\0").as_ptr());
        assert!(at != 0, "{name} fehlt");
        let code = core::slice::from_raw_parts(at as *const u8, 4);
        assert!(code == [0x4c, 0x8b, 0xd1, 0xb8] && at % 16 == 0, "{name} beginnt anders: {code:x?} bei {at:x}");
    }
}

pub unsafe fn run() -> String {
    #[cfg(target_arch = "x86_64")]
    shapes();
    let mut out = String::new();
    let mut token = 0;
    for attributes in [0, 2, 0x40, 0x42] {
        let (mut status, mut flags) = (NtOpenProcessTokenEx(PROCESS, QUERY, attributes, &mut token), 9);
        if status == 0 {
            GetHandleInformation(token, &mut flags);
            status = CloseHandle(token) as u32 ^ 1;
        }
        out += &format!("Prozess {attributes:x}: {status:x} erbt {flags}\n");
    }
    out += &format!("nichts: {:x} {:x} {:x}\n", NtOpenProcessTokenEx(0, QUERY, 0, &mut token), NtOpenThreadTokenEx(THREAD, QUERY, 1, 0, &mut token), NtImpersonateAnonymousToken(0));
    out += &format!("falsche Art: {:x}\n", NtImpersonateAnonymousToken(PROCESS));
    let became = NtImpersonateAnonymousToken(THREAD);
    let found = NtOpenThreadTokenEx(THREAD, QUERY, 1, 2, &mut token);
    RevertToSelf();
    out += &format!("niemand: {became:x} {found:x}\n");
    if found == 0 {
        let mut flags = 9;
        GetHandleInformation(token, &mut flags);
        out += &format!("erbt {flags}\n");
        for (what, class) in [("Benutzer", 1u32), ("Stufe", 25)] {
            let (mut data, mut needed) = ([0u64; 32], 0);
            GetTokenInformation(token, class, data.as_mut_ptr().cast(), 256, &mut needed);
            let sid = (data.as_ptr().cast::<nt::Word>().read() as usize) as *const u8;
            out += &format!("{what} {:?}\n", core::slice::from_raw_parts(sid, 8 + 4 * *sid.add(1) as usize));
        }
        for (what, class) in [("Privilegien", 3u32), ("Art", 8), ("Ebene", 9)] {
            let (mut data, mut needed) = ([0u64; 32], 0);
            GetTokenInformation(token, class, data.as_mut_ptr().cast(), 256, &mut needed);
            out += &format!("{what} {}\n", data[0] as u32);
        }
        let mut data = [0u64; 7];
        GetTokenInformation(token, 10, data.as_mut_ptr().cast(), 56, &mut 0);
        out += &format!("Anmeldung {:x}\n", data[1]);
        CloseHandle(token);
    }
    for path in [r"\??\C:\Windows", r"\??\C:\Windows\", r"\??\C:\gibtesnicht", r"\??\C:\gibtes\nicht", r"C:\Windows", r"\??\NUL", r"\??\C:\Windows\System32\ntdll.dll"] {
        let units: Vec<u16> = path.encode_utf16().collect();
        let text = Text { length: 2 * units.len() as u16, capacity: 2 * units.len() as u16, start: units.as_ptr() };
        let attributes = Attributes { length: size_of::<Attributes>() as u32, root: 0, name: &text, flags: 0x40, security: 0, quality: 0 };
        let (mut short, mut long) = ([0u64; 5], [0u64; 7]);
        let answers = (NtQueryAttributesFile(&attributes, short.as_mut_ptr().cast()), NtQueryFullAttributesFile(&attributes, long.as_mut_ptr().cast()));
        // Merkmale: nur Ordner oder nicht
        out += &format!("{path}: {:x} {:x} Ordner {} {} Zeiten {} Größe {}\n", answers.0, answers.1, short[4] >> 4 & 1, long[6] >> 4 & 1,
            short[0] != 0 && short[..4] == long[..4], short[4] >> 4 & 1 == 0 && long[5] != 0);
    }
    // Die Sandbox kopiert einen Mutex mit den Rechten für ein Ereignis. Was es bei dieser Art nicht gibt, fällt weg.
    let granted = |handle: u64| {
        let mut facts = [0u32; 14];
        NtQueryObject(handle, 0, facts.as_mut_ptr().cast(), 56, &mut 0);
        facts[1]
    };
    let name = crate::wide("NyuFalscheRechte");
    let (mutex, event) = (CreateMutexExW(core::ptr::null(), name.as_ptr(), 0, 0x1f_0001), CreateEventExW(core::ptr::null(), core::ptr::null(), 0, 0x1f_0003));
    for access in [0x10_0002u32, 2, 0x10_0040, 0x8000, 0x1f_0003, 0x10_0000] {
        for (what, handle) in [("Mutex", mutex), ("Ereignis", event)] {
            let mut copy = 0;
            let done = DuplicateHandle(PROCESS, handle, PROCESS, &mut copy, access, 0, 0);
            out += &format!("{what} {access:x}: {done} {:x}\n", granted(copy));
            CloseHandle(copy);
        }
        let new = CreateMutexExW(core::ptr::null(), core::ptr::null(), 0, access);
        out += &format!("neu {:x}", granted(new));
        CloseHandle(new);
        if access & 0xffff != 0 {
            out += &format!(" öffnen {}", OpenMutexW(access, 0, name.as_ptr()) != 0);
        }
        out += "\n";
    }
    CloseHandle(mutex);
    out += &signals(event);
    out += &facts();
    CloseHandle(event);
    out
}
