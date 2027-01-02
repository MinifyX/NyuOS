// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Git Bash gleich aus der `ntdll` holt: Zugriffslisten, Texte, Ordner für Namen und den Stand von Objekten. Läuft genauso auf
//! echtem Windows, `native.txt` stammt von dort.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};

/// UNICODE_STRING
#[repr(C)]
#[derive(Clone, Copy)]
struct Text {
    length: u16,
    most: u16,
    start: *mut u16,
}
impl Text {
    const NONE: Self = Text { length: 0, most: 0, start: core::ptr::null_mut() };
    /// Mit Platz für `room` Zeichen
    fn of(units: &mut Vec<u16>, text: &str, room: usize) -> Self {
        *units = text.encode_utf16().collect();
        let length = 2 * units.len() as u16;
        units.resize(room.max(units.len()), 0x2e);
        Text { length, most: 2 * units.len() as u16, start: units.as_mut_ptr() }
    }
    unsafe fn show(&self) -> String {
        let text = if self.start.is_null() { &[][..] } else { core::slice::from_raw_parts(self.start, usize::from(self.length / 2)) };
        format!("{} {} „{}“", self.length, self.most, String::from_utf16_lossy(text))
    }
}
/// OBJECT_ATTRIBUTES
#[repr(C)]
struct Attributes {
    length: u32,
    root: nt::Word,
    name: *const Text,
    flags: u32,
    security: nt::Word,
    quality: nt::Word,
}
fn at(root: nt::Word, name: &Text, flags: u32) -> Attributes {
    Attributes { length: size_of::<Attributes>() as u32, root, name, flags, security: 0, quality: 0 }
}

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtClose(handle: nt::Word) -> u32;
    fn NtCreateDirectoryObject(handle: *mut nt::Word, access: u32, attributes: *const Attributes) -> u32;
    fn NtOpenDirectoryObject(handle: *mut nt::Word, access: u32, attributes: *const Attributes) -> u32;
    fn NtQueryDirectoryObject(folder: nt::Word, buffer: *mut Text, length: u32, single: u8, restart: u8, context: *mut u32, needed: *mut u32) -> u32;
    fn NtCreateSymbolicLinkObject(handle: *mut nt::Word, access: u32, attributes: *const Attributes, target: *const Text) -> u32;
    fn NtOpenSymbolicLinkObject(handle: *mut nt::Word, access: u32, attributes: *const Attributes) -> u32;
    fn NtQuerySymbolicLinkObject(link: nt::Word, target: *mut Text, needed: *mut u32) -> u32;
    fn NtCreateEvent(handle: *mut nt::Word, access: u32, attributes: *const Attributes, kind: u32, set: u8) -> u32;
    fn NtOpenEvent(handle: *mut nt::Word, access: u32, attributes: *const Attributes) -> u32;
    fn NtCreateSemaphore(handle: *mut nt::Word, access: u32, attributes: *const Attributes, count: i32, limit: i32) -> u32;
    fn NtCreateMutant(handle: *mut nt::Word, access: u32, attributes: *const Attributes, owned: u8) -> u32;
    fn NtCreateTimer(handle: *mut nt::Word, access: u32, attributes: *const Attributes, kind: u32) -> u32;
    fn NtSetTimer(timer: nt::Word, due: *const i64, routine: nt::Word, context: nt::Word, resume: u8, period: i32, previous: *mut u8) -> u32;
    fn NtQueryEvent(event: nt::Word, class: u32, buffer: *mut u32, length: u32, needed: *mut u32) -> u32;
    fn NtQuerySemaphore(semaphore: nt::Word, class: u32, buffer: *mut u32, length: u32, needed: *mut u32) -> u32;
    fn NtQueryMutant(mutant: nt::Word, class: u32, buffer: *mut u32, length: u32, needed: *mut u32) -> u32;
    fn NtQueryTimer(timer: nt::Word, class: u32, buffer: *mut u32, length: u32, needed: *mut u32) -> u32;
    fn NtSetEvent(event: nt::Word, previous: *mut i32) -> u32;
    fn NtOpenFile(file: *mut nt::Word, access: u32, attributes: *const Attributes, result: *mut [nt::Word; 2], share: u32, options: u32) -> u32;
    fn NtReadFile(file: nt::Word, event: nt::Word, routine: nt::Word, context: nt::Word, result: *mut [nt::Word; 2], buffer: *mut u8, length: u32, offset: *const i64, key: *const u32) -> u32;
    fn NtWriteFile(file: nt::Word, event: nt::Word, routine: nt::Word, context: nt::Word, result: *mut [nt::Word; 2], buffer: *const u8, length: u32, offset: *const i64, key: *const u32) -> u32;
    fn NtLockVirtualMemory(process: nt::SignedWord, start: *mut nt::Word, size: *mut nt::Word, kind: u32) -> u32;
    fn NtUnlockVirtualMemory(process: nt::SignedWord, start: *mut nt::Word, size: *mut nt::Word, kind: u32) -> u32;
    fn NtAllocateLocallyUniqueId(id: *mut [u32; 2]) -> u32;
    fn NtOpenProcessToken(process: nt::SignedWord, access: u32, token: *mut nt::Word) -> u32;
    fn NtPrivilegeCheck(token: nt::Word, wanted: *mut u32, result: *mut u8) -> u32;
    fn RtlCreateAcl(list: *mut u8, size: u32, revision: u32) -> u32;
    fn RtlAddAccessAllowedAce(list: *mut u8, revision: u32, mask: u32, who: *const u8) -> u32;
    fn RtlAddAccessAllowedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, who: *const u8) -> u32;
    fn RtlAddAccessDeniedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, who: *const u8) -> u32;
    fn RtlGetAce(list: *const u8, at: u32, place: *mut *const u8) -> u32;
    fn RtlFirstFreeAce(list: *const u8, place: *mut *const u8) -> u8;
    fn RtlEqualSid(a: *const u8, b: *const u8) -> u8;
    fn RtlEqualPrefixSid(a: *const u8, b: *const u8) -> u8;
    fn RtlValidSid(sid: *const u8) -> u8;
    fn RtlIdentifierAuthoritySid(sid: *const u8) -> *const u8;
    fn RtlConvertSidToUnicodeString(to: *mut Text, sid: *const u8, allocate: u8) -> u32;
    fn RtlCreateSecurityDescriptor(descriptor: *mut u8, revision: u32) -> u32;
    fn RtlSetOwnerSecurityDescriptor(descriptor: *mut u8, owner: *const u8, usual: u8) -> u32;
    fn RtlSetGroupSecurityDescriptor(descriptor: *mut u8, group: *const u8, usual: u8) -> u32;
    fn RtlSetDaclSecurityDescriptor(descriptor: *mut u8, present: u8, list: *const u8, usual: u8) -> u32;
    fn RtlGetOwnerSecurityDescriptor(descriptor: *const u8, owner: *mut *const u8, usual: *mut u8) -> u32;
    fn RtlGetGroupSecurityDescriptor(descriptor: *const u8, group: *mut *const u8, usual: *mut u8) -> u32;
    fn RtlGetDaclSecurityDescriptor(descriptor: *const u8, present: *mut u8, list: *mut *const u8, usual: *mut u8) -> u32;
    fn RtlGetControlSecurityDescriptor(descriptor: *const u8, bits: *mut u16, revision: *mut u32) -> u32;
    fn RtlSetControlSecurityDescriptor(descriptor: *mut u8, which: u16, bits: u16) -> u32;
    fn RtlAbsoluteToSelfRelativeSD(from: *const u8, to: *mut u8, size: *mut u32) -> u32;
    fn RtlCopyUnicodeString(to: *mut Text, from: *const Text);
    fn RtlAppendUnicodeStringToString(to: *mut Text, more: *const Text) -> u32;
    fn RtlAppendUnicodeToString(to: *mut Text, more: *const u16) -> u32;
    fn RtlPrefixUnicodeString(start: *const Text, text: *const Text, fold: u8) -> u8;
    fn RtlUpcaseUnicodeString(to: *mut Text, from: *const Text, allocate: u8) -> u32;
    fn RtlDowncaseUnicodeString(to: *mut Text, from: *const Text, allocate: u8) -> u32;
    fn RtlUnicodeStringToAnsiString(to: *mut Text, from: *const Text, allocate: u8) -> u32;
    fn RtlUnicodeStringToAnsiSize(from: *const Text) -> u32;
    fn RtlFreeUnicodeString(text: *mut Text);
    fn RtlCheckRegistryKey(place: u32, name: *const u16) -> u32;
    fn RtlGetCurrentTransaction() -> nt::SignedWord;
}

const ADMINS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 32, 2, 0, 0];
const USERS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 33, 2, 0, 0];
const WORLD: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];

pub unsafe fn run() -> String {
    [sids(), lists(), descriptors(), texts(), names(), states(), rest(), events()].concat()
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, within: u32, time: u32, security: nt::Word) -> nt::Word;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: nt::Word, how: u32, flags: u32, like: nt::Word) -> nt::Word;
    fn WaitForSingleObject(handle: nt::Word, time: u32) -> u32;
    fn SetNamedPipeHandleState(pipe: nt::Word, mode: *const u32, most: *const u32, time: *const u32) -> i32;
}
/// Reading and writing with an event, as Git Bash does it: in the background for a pipe opened that way, otherwise at once
unsafe fn events() -> String {
    let name = wide("\\\\.\\pipe\\nyuos-pruefung-ereignis");
    let server = CreateNamedPipeW(name.as_ptr(), 0x4000_0003, 0, 1, 64, 64, 0, 0);
    let client = CreateFileW(name.as_ptr(), 0xc000_0000, 0, 0, 3, 0, 0);
    let mut event = 0;
    NtCreateEvent(&mut event, 0x1f_0003, core::ptr::null(), 0, 1);
    let is_set = || { let mut state = [0u32; 2]; NtQueryEvent(event, 0, state.as_mut_ptr(), 8, core::ptr::null_mut()); state[1] };
    let none = core::ptr::null();
    let (mut buffer, mut result) = ([0u8; 16], [7 as nt::Word; 2]);
    let status = NtReadFile(server, event, 0, 0, &mut result, buffer.as_mut_ptr(), 16, none, core::ptr::null());
    let mut out = format!("Mit Ereignis lesen: {status:x}, gesetzt {}", is_set());
    let mut other = [7 as nt::Word; 2];
    let status = NtWriteFile(client, 0, 0, 0, &mut other, b"abc".as_ptr(), 3, none, core::ptr::null());
    out += &format!(", schreiben {status:x} {}", other[1]);
    out += &format!(", warten {}, {:x} {} {:?}\n", WaitForSingleObject(event, 5000), result[0] as u32, result[1], &buffer[..3]);
    // Room for it, so this is done at once.
    NtCreateEvent(&mut event, 0x1f_0003, core::ptr::null(), 0, 0);
    let is_set = || { let mut state = [0u32; 2]; NtQueryEvent(event, 0, state.as_mut_ptr(), 8, core::ptr::null_mut()); state[1] };
    let status = NtWriteFile(server, event, 0, 0, &mut result, b"defg".as_ptr(), 4, none, core::ptr::null());
    out += &format!("Schreiben: {}, warten {}, {:x} {}", status == 0 || status == 0x103, WaitForSingleObject(event, 5000), result[0] as u32, result[1]);
    let status = NtReadFile(client, event, 0, 0, &mut other, buffer.as_mut_ptr(), 16, none, core::ptr::null());
    out += &format!(", gegenüber {status:x} {} {:?}, gesetzt {}\n", other[1], &buffer[..4], is_set());
    // Nobody waits in this mode, not even in the background.
    let (done, mut small) = (SetNamedPipeHandleState(server, &1, core::ptr::null(), core::ptr::null()), [7 as nt::Word; 2]);
    let status = NtReadFile(server, event, 0, 0, &mut small, buffer.as_mut_ptr(), 16, none, core::ptr::null());
    out += &format!("Ohne Warten: {done}, leer {status:x}, falsches Ereignis {:x}", NtWriteFile(server, client, 0, 0, &mut small, b"h".as_ptr(), 1, none, core::ptr::null()));
    let status = NtWriteFile(server, event, 0, 0, &mut small, b"hi".as_ptr(), 2, none, core::ptr::null());
    out += &format!(", schreiben {status:x} {}, gesetzt {}\n", small[1], is_set());
    NtClose(client);
    NtClose(server);
    NtClose(event);
    // The device itself, as `/dev/null` in Git Bash opens it
    let (mut units, mut null, none) = (Vec::new(), 0, core::ptr::null());
    let name = Text::of(&mut units, "\\Device\\Null", 0);
    let status = NtOpenFile(&mut null, 0xc010_0000, &at(0, &name, 0x40), &mut other, 7, 0x20);
    out += &format!("Nichts: {status:x}, schreiben {:x} {}", NtWriteFile(null, 0, 0, 0, &mut other, b"weg".as_ptr(), 3, none, core::ptr::null()), other[1]);
    out += &format!(", lesen {:x}\n", NtReadFile(null, 0, 0, 0, &mut other, buffer.as_mut_ptr(), 16, none, core::ptr::null()));
    NtClose(null);
    out
}
/// Wo etwas im Speicher liegt, vom Anfang aus
fn from(start: *const u8, place: *const u8) -> String {
    if place.is_null() { "nichts".into() } else { format!("+{}", place as usize - start as usize) }
}
unsafe fn sids() -> String {
    let mut out = format!("Kennungen: gleich {} {}, bis auf den letzten Teil {} {}, gültig {} {}, Behörde {}\n", RtlEqualSid(ADMINS.as_ptr(), ADMINS.as_ptr()),
        RtlEqualSid(ADMINS.as_ptr(), USERS.as_ptr()), RtlEqualPrefixSid(ADMINS.as_ptr(), USERS.as_ptr()), RtlEqualPrefixSid(ADMINS.as_ptr(), WORLD.as_ptr()),
        RtlValidSid(WORLD.as_ptr()), RtlValidSid([2, 1].as_ptr()), from(ADMINS.as_ptr(), RtlIdentifierAuthoritySid(ADMINS.as_ptr())));
    let far: [u8; 12] = [1, 1, 0x12, 0x34, 0, 0, 0xab, 1, 255, 255, 255, 255];
    for sid in [&ADMINS[..], &WORLD, &far] {
        let (mut units, mut all) = (Vec::new(), Text::NONE);
        let status = RtlConvertSidToUnicodeString(&mut all, sid.as_ptr(), 1);
        out += &format!("Als Text: {status:x} {}", all.show());
        RtlFreeUnicodeString(&mut all);
        for room in [0, 8, 12, 13] {
            let mut to = Text::of(&mut units, "", room);
            let status = RtlConvertSidToUnicodeString(&mut to, sid.as_ptr(), 0);
            out += &format!(", in {room}: {status:x}");
            if status == 0 {
                out += &format!(" {}", to.show());
            }
        }
        out.push('\n');
    }
    out
}
unsafe fn lists() -> String {
    let mut place = [0u32; 32];
    let list = place.as_mut_ptr().cast::<u8>();
    let mut out = format!("Liste anlegen: {:x} {:x} {:x} {:x}", RtlCreateAcl(list, 7, 2), RtlCreateAcl(list, 0x1_0000, 2), RtlCreateAcl(list, 64, 1), RtlCreateAcl(list, 66, 2));
    let (mut free, mut entry) = (core::ptr::null(), core::ptr::null());
    let status = RtlFirstFreeAce(list, &mut free);
    out += &format!(", Kopf {:x?}, frei {status} {}\n", &place[..2], from(list, free));
    out += &format!("Einträge: {:x}", RtlAddAccessAllowedAce(list, 2, 0x1f01ff, ADMINS.as_ptr()));
    out += &format!(" {:x}", RtlAddAccessDeniedAceEx(list, 2, 0x20, 1, WORLD.as_ptr()));
    out += &format!(" {:x}", RtlAddAccessDeniedAceEx(list, 2, 3, 0x12_0089, WORLD.as_ptr()));
    out += &format!(" {:x}", RtlAddAccessAllowedAceEx(list, 2, 0, 1, [7u8; 16].as_ptr()));
    out += &format!(" {:x}", RtlAddAccessAllowedAceEx(list, 2, 0, 1, USERS.as_ptr()));
    out += &format!(" {:x}", RtlAddAccessAllowedAceEx(list, 9, 0, 1, WORLD.as_ptr()));
    let status = RtlFirstFreeAce(list, &mut free);
    out += &format!("\n  {:x?}, frei {status} {}", &place[..16], from(list, free));
    for at in 0..3 {
        let status = RtlGetAce(list, at, &mut entry);
        out += &format!(", {at}: {status:x}");
        if status == 0 {
            out += &format!(" {}", from(list, entry));
        }
    }
    out.push('\n');
    out
}
unsafe fn descriptors() -> String {
    let mut place = [0u64; 8];
    let descriptor = place.as_mut_ptr().cast::<u8>();
    let mut out = format!("Beschreibung: {:x} {:x}", RtlCreateSecurityDescriptor(descriptor, 2), RtlCreateSecurityDescriptor(descriptor, 1));
    let mut list = [0u32; 8];
    let list = list.as_mut_ptr().cast::<u8>();
    RtlCreateAcl(list, 32, 2);
    RtlAddAccessAllowedAce(list, 2, 5, WORLD.as_ptr());
    let show = |descriptor: *const u8, starts: &[*const u8]| {
        let (mut bits, mut revision, mut part, mut usual, mut present) = (0, 0, core::ptr::null(), 0, 0);
        let named = |part: *const u8| match starts.iter().position(|&start| start == part) {
            Some(at) => format!("{at}"),
            None => from(descriptor, part),
        };
        let mut line = format!("{:x} {bits:x}", RtlGetControlSecurityDescriptor(descriptor, &mut bits, &mut revision)).replace(" 0", "");
        line += &format!(" {bits:x} {revision}");
        line += &format!(", Besitzer {:x}", RtlGetOwnerSecurityDescriptor(descriptor, &mut part, &mut usual));
        line += &format!(" {} {usual}", named(part));
        line += &format!(", Gruppe {:x}", RtlGetGroupSecurityDescriptor(descriptor, &mut part, &mut usual));
        line += &format!(" {} {usual}", named(part));
        (part, usual) = (core::ptr::null(), 7);
        line += &format!(", Liste {:x}", RtlGetDaclSecurityDescriptor(descriptor, &mut present, &mut part, &mut usual));
        line + &format!(" {present} {} {usual}", named(part))
    };
    let starts = [core::ptr::null(), ADMINS.as_ptr(), USERS.as_ptr(), list.cast_const()];
    out += &format!("\n  leer: {}", show(descriptor, &starts));
    out += &format!("\n  gesetzt: {:x}", RtlSetOwnerSecurityDescriptor(descriptor, ADMINS.as_ptr(), 1));
    out += &format!(" {:x}", RtlSetGroupSecurityDescriptor(descriptor, USERS.as_ptr(), 0));
    out += &format!(" {:x}", RtlSetDaclSecurityDescriptor(descriptor, 1, list, 1));
    out += &format!(" {}", show(descriptor, &starts));
    out += &format!("\n  Merkmale: {:x} {:x} {:x}", RtlSetControlSecurityDescriptor(descriptor, 0x1000, 0x1000), RtlSetControlSecurityDescriptor(descriptor, 4, 4),
        RtlSetControlSecurityDescriptor(descriptor, 0x1000, 0x2000));
    let (mut size, mut flat) = (10, [0u32; 32]);
    let flat = flat.as_mut_ptr().cast::<u8>();
    out += &format!("\n  am Stück: {:x}", RtlAbsoluteToSelfRelativeSD(descriptor, flat, &mut size));
    out += &format!(" {size}");
    out += &format!(" {:x} {}", RtlAbsoluteToSelfRelativeSD(descriptor, flat, &mut size), show(flat, &starts[..1]));
    out += &format!("\n  daran ändern: {:x} {:x}", RtlSetOwnerSecurityDescriptor(flat, ADMINS.as_ptr(), 0), RtlAbsoluteToSelfRelativeSD(flat, flat, &mut size));
    out += &format!("\n  ohne Liste: {:x}", RtlSetDaclSecurityDescriptor(descriptor, 0, list, 1));
    out + &format!(" {}\n", show(descriptor, &starts))
}
unsafe fn texts() -> String {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut out = String::from("Kopieren:");
    for room in [0, 2, 5, 6, 9] {
        let (mut to, from) = (Text::of(&mut a, "", room), Text::of(&mut b, "Äpfel", 0));
        RtlCopyUnicodeString(&mut to, &from);
        out += &format!(" {} {:x?}|", to.show(), &a[..]);
    }
    out += "\nAnhängen:";
    for room in [4, 5, 6] {
        let mut to = Text::of(&mut a, "Ab", room);
        out += &format!(" {:x}", RtlAppendUnicodeToString(&mut to, wide("cde").as_ptr()));
        out += &format!(" {}", to.show());
        out += &format!(" {:x}", RtlAppendUnicodeStringToString(&mut to, &Text::of(&mut b, "x", 0)));
        out += &format!(" {} {:x}|", to.show(), RtlAppendUnicodeToString(&mut to, core::ptr::null()));
    }
    out += "\nAnfang:";
    for (start, text) in [("", "a"), ("ÄB", "äbc"), ("äb", "äbc"), ("abcd", "abc")] {
        let (start, text) = (Text::of(&mut a, start, 0), Text::of(&mut b, text, 0));
        out += &format!(" {}{}", RtlPrefixUnicodeString(&start, &text, 0), RtlPrefixUnicodeString(&start, &text, 1));
    }
    let from = Text::of(&mut b, "Ab ÄöÜß ÿŸ İı Ǆǅǆ Σσς я", 0);
    type Fold = unsafe extern "system" fn(*mut Text, *const Text, u8) -> u32;
    for (what, work) in [("Groß", RtlUpcaseUnicodeString as Fold), ("Klein", RtlDowncaseUnicodeString as Fold)] {
        let mut to = Text::NONE;
        out += &format!("\n{what}: {:x}", work(&mut to, &from, 1));
        out += &format!(" {}", to.show());
        RtlFreeUnicodeString(&mut to);
        let mut to = Text::of(&mut a, "", 4);
        out += &format!(" {:x}", work(&mut to, &from, 0));
    }
    // Ohne Umlaute, damit die Zeichenart nichts ausmacht
    let from = Text::of(&mut b, "Apfel", 0);
    out += &format!("\nAls Bytes: {}", RtlUnicodeStringToAnsiSize(&from));
    for room in [0, 3, 5, 6, 8] {
        let mut bytes = [0x2eu8; 8];
        let mut to = Text { length: 77, most: room, start: bytes.as_mut_ptr().cast() };
        out += &format!(", in {room}: {:x}", RtlUnicodeStringToAnsiString(&mut to, &from, 0));
        out += &format!(" {} {:?}", to.length, String::from_utf8_lossy(&bytes));
    }
    out.push('\n');
    out
}
unsafe fn show_folder(folder: nt::Word, room: u32, single: u8) -> String {
    let (mut buffer, mut context, mut needed) = (vec![0u64; 512], 0, 0);
    let pairs = buffer.as_mut_ptr().cast::<Text>();
    let (mut out, mut all) = (String::new(), Vec::new());
    for round in 0..8 {
        let status = NtQueryDirectoryObject(folder, pairs, room, single, (round == 0).into(), &mut context, &mut needed);
        out += &format!(" {status:x}");
        if status >> 30 != 0 {
            break;
        }
        for at in (0..).step_by(2).take_while(|&at| !(*pairs.add(at)).start.is_null()) {
            all.push(format!(" {}/{}", (*pairs.add(at)).show(), (*pairs.add(at + 1)).show()));
        }
        out += &format!(" bis {context};");
    }
    // Die Reihenfolge ist auch bei Windows keine bestimmte.
    all.sort();
    out + &all.concat()
}
unsafe fn names() -> String {
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    let (mut folder, mut same, mut event, mut link, mut inner) = (0, 0, 0, 0, 0);
    let path = Text::of(&mut a, r"\BaseNamedObjects\nyu-probe", 0);
    let mut out = format!("Ordner öffnen: {:x}", NtOpenDirectoryObject(&mut same, 1, &at(0, &path, 0)));
    out += &format!(", anlegen {:x}", NtCreateDirectoryObject(&mut folder, 0xf_000f, &at(0, &path, 0)));
    out += &format!(" {:x}", NtCreateDirectoryObject(&mut same, 0xf_000f, &at(0, &path, 0)));
    out += &format!(" {:x}", NtCreateDirectoryObject(&mut same, 0xf, &at(0, &path, 0x80)));
    out += &format!(", zu {:x}, öffnen {:x}", NtClose(same), NtOpenDirectoryObject(&mut same, 3, &at(0, &path, 0)));
    out += &format!(", leer{}", show_folder(folder, 1000, 0));
    // Ereignisse darin, über das Handle und über den ganzen Namen
    let name = Text::of(&mut b, "signal", 0);
    out += &format!("\nDarin anlegen: {:x}", NtCreateEvent(&mut event, 0x1f_0003, &at(folder, &name, 0), 0, 1));
    out += &format!(" {:x}", NtCreateEvent(&mut inner, 0x1f_0003, &at(folder, &name, 0), 0, 1));
    let whole = Text::of(&mut c, r"\BaseNamedObjects\nyu-probe\signal", 0);
    out += &format!(", öffnen {:x}", NtOpenEvent(&mut inner, 1, &at(0, &whole, 0)));
    NtClose(inner);
    let wrong = |flags| at(folder, &name, flags);
    out += &format!(", falsche Art {:x} {:x}", NtOpenDirectoryObject(&mut inner, 1, &wrong(0)), NtOpenSymbolicLinkObject(&mut inner, 1, &wrong(0)));
    for (root, name) in [(folder, r"\signal"), (folder, "fehlt"), (folder, r"fehlt\signal"), (event, "signal"), (0, "signal"), (0, r"\BaseNamedObjects\fehlt\signal")] {
        let name = Text::of(&mut c, name, 0);
        out += &format!(" {:x}", NtOpenEvent(&mut inner, 1, &at(root, &name, 0)));
    }
    // Ein Verweis und ein Ordner im Ordner
    let (name, target) = (Text::of(&mut b, "verweis", 0), Text::of(&mut c, "wohin auch immer", 0));
    out += &format!("\nVerweis: {:x}", NtCreateSymbolicLinkObject(&mut link, 0xf_0001, &at(folder, &name, 0), &target));
    for room in [0, 15, 16, 17, 40] {
        let (mut to, mut needed) = (Text::of(&mut c, "", room), 0);
        out += &format!(", in {room}: {:x}", NtQuerySymbolicLinkObject(link, &mut to, &mut needed));
        out += &format!(" {needed} {}", to.show());
    }
    let name = Text::of(&mut b, "unten", 0);
    out += &format!("\nOrdner darin: {:x}", NtCreateDirectoryObject(&mut inner, 0xf_000f, &at(folder, &name, 0)));
    let (name, mut deep) = (Text::of(&mut b, "tief", 0), 0);
    out += &format!(" {:x}", NtCreateEvent(&mut deep, 0x1f_0003, &at(inner, &name, 0), 1, 0));
    let whole = Text::of(&mut c, r"unten\tief", 0);
    NtClose(deep);
    out += &format!(" {:x}", NtOpenEvent(&mut deep, 1, &at(folder, &whole, 0)));
    out += &format!("\nAlle:{}\nEinzeln:{}\nZu klein:{}", show_folder(folder, 4000, 0), show_folder(folder, 4000, 1), show_folder(folder, size_of::<[Text; 2]>() as u32 + 8, 1));
    for handle in [event, link, inner] {
        NtClose(handle);
    }
    out += &format!("\nDanach:{}, zu {:x} {:x}, öffnen {:x}\n", show_folder(folder, 4000, 0), NtClose(folder), NtClose(same), NtOpenDirectoryObject(&mut same, 1, &at(0, &path, 0)));
    out
}
unsafe fn states() -> String {
    let (mut handle, mut values, mut needed) = (0, [0u32; 4], 0);
    let none = core::ptr::null();
    let mut out = String::from("Stand:");
    for (kind, set) in [(0, 0), (1, 1)] {
        NtCreateEvent(&mut handle, 0x1f_0003, none, kind, set);
        out += &format!(" {:x}", NtQueryEvent(handle, 0, values.as_mut_ptr(), 8, &mut needed));
        out += &format!(" {needed} {:?}", &values[..2]);
        NtSetEvent(handle, core::ptr::null_mut());
        NtQueryEvent(handle, 0, values.as_mut_ptr(), 8, core::ptr::null_mut());
        out += &format!(" {:?}", &values[..2]);
    }
    out += &format!(", falsch {:x} {:x} {:x}", NtQueryEvent(handle, 1, values.as_mut_ptr(), 8, &mut needed), NtQueryEvent(handle, 0, values.as_mut_ptr(), 12, &mut needed),
        NtQuerySemaphore(handle, 0, values.as_mut_ptr(), 8, &mut needed));
    NtClose(handle);
    NtCreateSemaphore(&mut handle, 0x1f_0003, none, 3, 9);
    out += &format!("\n  Semaphore {:x}", NtQuerySemaphore(handle, 0, values.as_mut_ptr(), 8, &mut needed));
    out += &format!(" {needed} {:?}", &values[..2]);
    NtClose(handle);
    for owned in [0, 1] {
        NtCreateMutant(&mut handle, 0x1f_0001, none, owned);
        out += &format!(", Mutex {:x}", NtQueryMutant(handle, 0, values.as_mut_ptr(), 8, &mut needed));
        out += &format!(" {needed} {} {:x}", values[0] as i32, values[1] & 0xffff);
        NtClose(handle);
    }
    NtCreateTimer(&mut handle, 0x1f_0003, none, 0);
    NtSetTimer(handle, &-100_000_000, 0, 0, 0, 0, core::ptr::null_mut());
    out += &format!(", Zeitgeber {:x}", NtQueryTimer(handle, 0, values.as_mut_ptr(), 16, &mut needed));
    let left = u64::from(values[1]) << 32 | u64::from(values[0]);
    out += &format!(" {needed} {} {}\n", (90_000_000..=100_000_000).contains(&left), values[2] & 0xff);
    NtClose(handle);
    out
}
unsafe fn rest() -> String {
    let (page, mut ids) = (vec![1u8; 10_000], [[0u32; 2]; 2]);
    let (mut start, mut size) = (page.as_ptr() as nt::Word, 5000);
    let mut out = format!("Speicher festhalten: {:x}", NtLockVirtualMemory(-1, &mut start, &mut size, 1));
    out += &format!(" {} {}", start % 4096, size % 4096 == 0 && (8192..=12288).contains(&size));
    out += &format!(" {:x}", NtUnlockVirtualMemory(-1, &mut start, &mut size, 1));
    out += &format!(", Nummern {:x} {:x}", NtAllocateLocallyUniqueId(&mut ids[0]), NtAllocateLocallyUniqueId(&mut ids[1]));
    out += &format!(" {}", ids[0] != ids[1]);
    // SeChangeNotifyPrivilege hat jeder, SeTcbPrivilege kein Programm
    let mut token = 0;
    NtOpenProcessToken(-1, 8, &mut token);
    for (all, list) in [(1, &[23u32][..]), (1, &[23, 7]), (0, &[23, 7]), (0, &[7])] {
        let mut wanted = vec![list.len() as u32, all];
        list.iter().for_each(|&id| wanted.extend([id, 0, 0]));
        let mut result = 9;
        out += &format!(", Rechte {:x}", NtPrivilegeCheck(token, wanted.as_mut_ptr(), &mut result));
        out += &format!(" {result} {:x}", wanted[4]);
    }
    NtClose(token);
    out += &format!("\nRegistry: {:x}", RtlCheckRegistryKey(0, wide(r"\Registry\Machine\Software").as_ptr()));
    out += &format!(" {:x}", RtlCheckRegistryKey(0, wide(r"\Registry\Machine\Software\Gibt es nicht").as_ptr()));
    out += &format!(" {:x}", RtlCheckRegistryKey(3, wide("").as_ptr()));
    out + &format!(", Transaktion {}\n", RtlGetCurrentTransaction())
}
