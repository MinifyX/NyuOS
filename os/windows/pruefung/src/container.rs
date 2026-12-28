// SPDX-License-Identifier: GPL-2.0-or-later
//! AppContainer: Kennungen ableiten, darin starten und nachsehen, was noch geht. Läuft auch auf echtem Windows, dort ohne ein Profil anzulegen.
use crate::api::CreateProcessW;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[repr(C)]
struct Capabilities { container: *const u8, list: *const [nt::Word; 2], count: u32, reserved: u32 }
#[bridge::import]
#[link(name = "userenv", kind = "raw-dylib")]
extern "system" {
    fn DeriveAppContainerSidFromAppContainerName(name: *const u16, sid: *mut *mut u8) -> i32;
    fn CreateAppContainerProfile(name: *const u16, title: *const u16, about: *const u16, list: *const [nt::Word; 2], count: u32, sid: *mut *mut u8) -> i32;
    fn DeleteAppContainerProfile(name: *const u16) -> i32;
    fn GetAppContainerFolderPath(sid: *const u16, path: *mut *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "api-ms-win-security-base-l1-2-2", kind = "raw-dylib")]
extern "system" {
    fn DeriveCapabilitySidsFromName(name: *const u16, groups: *mut *mut *mut u8, count: *mut u32, sids: *mut *mut *mut u8, sid_count: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, result: *mut *mut u8, size: *mut u32) -> i32;
    fn CheckTokenMembership(token: u64, sid: *const u8, member: *mut i32) -> i32;
    fn SetFileSecurityW(name: *const u16, parts: u32, descriptor: *const u8) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn InitializeProcThreadAttributeList(list: *mut nt::Word, count: u32, flags: u32, size: *mut u64) -> i32;
    fn UpdateProcThreadAttribute(list: *mut nt::Word, flags: u32, kind: u64, value: *const u8, size: u64, old: u64, old_size: u64) -> i32;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn WaitForSingleObject(handle: u64, wait: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> u64;
    fn GetCurrentProcessId() -> u32;
    fn CreatePipe(read: *mut u64, write: *mut u64, attributes: *const [nt::Word; 3], size: u32) -> i32;
    fn ReadFile(file: u64, buffer: *mut u8, size: u32, read: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, size: u32, written: *mut u32, overlapped: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CreateEventW(security: u64, manual: i32, state: i32, name: *const u16) -> u64;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateNamedPipeW(name: *const u16, mode: u32, kind: u32, most: u32, out: u32, input: u32, wait: u32, security: *const [nt::Word; 3]) -> u64;
    fn GetEnvironmentVariableW(name: *const u16, value: *mut u16, size: u32) -> u32;
    fn GetTempPathW(size: u32, path: *mut u16) -> u32;
    fn CheckTokenCapability(token: u64, sid: *const u8, has: *mut i32) -> i32;
    fn GetAppContainerNamedObjectPath(token: u64, sid: *const u8, size: u32, path: *mut u16, needed: *mut u32) -> i32;
    fn LocalFree(memory: *mut u8) -> *mut u8;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
}

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{ let seen = &mut *(&raw mut SEEN); seen.push_str(&format!($($text)*)); seen.push('\n'); }}
}
const NAME: &str = "NyuOS.Pruefung";
const NONE: u64 = u64::MAX;
const CAPABILITIES: u64 = 0x2_0009;
const ALL_PACKAGES: u64 = 0x2_000f;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn text(from: *const u16) -> String {
    let length = (0..).take_while(|&at| *from.add(at) != 0).count();
    String::from_utf16_lossy(core::slice::from_raw_parts(from, length))
}
unsafe fn name(sid: *const u8) -> String {
    let mut place = null_mut();
    if ConvertSidToStringSidW(sid, &mut place) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    let result = text(place);
    LocalFree(place.cast());
    result
}
unsafe fn result(ok: bool) -> String {
    if ok { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
unsafe fn container(of: &str) -> Result<*mut u8, i32> {
    let mut sid = null_mut();
    match DeriveAppContainerSidFromAppContainerName(wide(of).as_ptr(), &mut sid) {
        0 => Ok(sid),
        error => Err(error),
    }
}
unsafe fn capability(of: &str) -> (Vec<*mut u8>, Vec<*mut u8>) {
    let (mut groups, mut count, mut sids, mut sid_count) = (null_mut(), 0, null_mut(), 0);
    if DeriveCapabilitySidsFromName(wide(of).as_ptr(), &mut groups, &mut count, &mut sids, &mut sid_count) == 0 {
        say!("  {of}: Fehler {}", GetLastError());
        return (vec![], vec![]);
    }
    (core::slice::from_raw_parts(groups, count as usize).to_vec(), core::slice::from_raw_parts(sids, sid_count as usize).to_vec())
}

/// Startet sich selbst im Container und liest, was das Kind meldet.
unsafe fn start(line: &str, sid: *const u8, capabilities: &[*mut u8], strict: Option<u32>) -> Result<String, u32> {
    let list: Vec<[nt::Word; 2]> = capabilities.iter().map(|sid| [*sid as nt::Word, 4]).collect();
    let wanted = Capabilities { container: sid, list: if list.is_empty() { null() } else { list.as_ptr() }, count: list.len() as u32, reserved: 0 };
    let mut room = [0 as nt::Word; 64];
    let mut size = 512;
    if InitializeProcThreadAttributeList(room.as_mut_ptr(), 2, 0, &mut size) == 0
        || UpdateProcThreadAttribute(room.as_mut_ptr(), 0, CAPABILITIES, (&raw const wanted).cast(), size_of::<Capabilities>() as u64, 0, 0) == 0 {
        return Err(GetLastError());
    }
    if let Some(strict) = strict {
        if UpdateProcThreadAttribute(room.as_mut_ptr(), 0, ALL_PACKAGES, (&raw const strict).cast(), 4, 0, 0) == 0 {
            return Err(GetLastError());
        }
    }
    let (mut read, mut write) = (0, 0);
    CreatePipe(&mut read, &mut write, &[size_of::<[nt::Word; 3]>() as nt::Word, 0, 1], 0x1_0000);
    let mut startup = [0u64; 14];
    startup[0] = 112;
    startup[7] = 0x100 << 32; // STARTF_USESTDHANDLES
    startup[11] = write;
    startup[13] = room.as_ptr() as u64;
    let mut own = [0u16; 260];
    GetModuleFileNameW(0, own.as_mut_ptr(), 260);
    let own = text(own.as_ptr());
    let mut process = [0u64; 3];
    let made = CreateProcessW(wide(&own).as_ptr(), wide(&format!("\"{own}\" container {line} {write}")).as_mut_ptr(), 0, 0, 1, 0x8_0008, 0,
        wide("C:\\Windows").as_ptr(), startup.as_ptr().cast(), &mut process);
    let error = GetLastError();
    CloseHandle(write);
    if made == 0 {
        CloseHandle(read);
        return Err(error);
    }
    let mut all = Vec::new();
    let (mut buffer, mut count) = ([0u8; 1024], 0);
    while ReadFile(read, buffer.as_mut_ptr(), 1024, &mut count, 0) != 0 && count != 0 {
        all.extend(&buffer[..count as usize]);
    }
    WaitForSingleObject(process[0], 5000);
    for handle in [read, process[0], process[1]] {
        CloseHandle(handle);
    }
    Ok(String::from_utf8_lossy(&all).into())
}

unsafe fn token_bytes(class: u32) -> Result<Vec<nt::Word>, u32> {
    let (mut token, mut size) = (0, 0);
    OpenProcessToken(u64::MAX, 8, &mut token);
    let mut data = vec![0 as nt::Word; 4096 / size_of::<nt::Word>()];
    let ok = GetTokenInformation(token, class, data.as_mut_ptr().cast(), 4096, &mut size);
    let error = GetLastError();
    CloseHandle(token);
    if ok == 0 { Err(error) } else { Ok(data) }
}
unsafe fn try_file(path: &str, access: u32, disposition: u32) -> String {
    let file = CreateFileW(wide(path).as_ptr(), access, 7, 0, disposition, 0x200_0000, 0);
    let answer = result(file != NONE);
    if file != NONE {
        CloseHandle(file);
    }
    answer
}

/// Firefox sucht diese Funktionen erst, wenn es sie braucht, und beendet sich, wenn eine fehlt.
unsafe fn find(module: &str, name: &core::ffi::CStr) -> Option<usize> {
    let found = GetProcAddress(GetModuleHandleW(wide(module).as_ptr()), name.as_ptr().cast()) as usize;
    if found == 0 {
        say!("  {name:?} fehlt");
    }
    (found != 0).then_some(found)
}
#[derive(Clone, Copy)]
struct Registered {
    add: unsafe extern "system" fn(*const u8, *const u16, *const u16) -> u32,
    remove: unsafe extern "system" fn(*const u8) -> u32,
    look: unsafe extern "system" fn(*const u8, *mut *mut u16) -> u32,
    free: unsafe extern "system" fn(*mut u16),
}
impl Registered {
    unsafe fn find() -> Option<Self> {
        let all = [c"AppContainerRegisterSid", c"AppContainerUnregisterSid", c"AppContainerLookupMoniker", c"AppContainerFreeMemory"].map(|name| find("kernelbase.dll", name));
        let [Some(add), Some(remove), Some(look), Some(free)] = all else { return None };
        Some(Registered { add: core::mem::transmute(add), remove: core::mem::transmute(remove), look: core::mem::transmute(look), free: core::mem::transmute(free) })
    }
    unsafe fn name(&self, sid: *const u8) -> String {
        let mut place = null_mut();
        match (self.look)(sid, &mut place) {
            0 => {
                let name = text(place);
                (self.free)(place);
                name
            }
            error => format!("{error:x}"),
        }
    }
}
/// An- und abmelden, nur mit Kennungen dieser Prüfung. Die Werte stammen von einem echten Windows.
unsafe fn registering() {
    const OWN: &str = "NyuOS.Pruefung.Anmeldung";
    say!("Anmelden:");
    let Some(all) = Registered::find() else { return };
    let sid = container(OWN).unwrap();
    let add = |name: &str, title: &str| (all.add)(sid, wide(name).as_ptr(), wide(title).as_ptr());
    let folder = || {
        let mut path = null_mut();
        let error = GetAppContainerFolderPath(wide(&name(sid)).as_ptr(), &mut path);
        if error == 0 { let path = text(path); path[path.find("\\Packages\\").unwrap_or(0)..].into() } else { format!("{error:x}") }
    };
    say!("  vorher {} {:x}", all.name(sid), (all.remove)(sid));
    say!("  neu {:x} {} {}", add(OWN, "Prüfung"), all.name(sid), folder());
    say!("  doppelt {:x} {:x} {}", add(OWN, "Prüfung"), add("NyuOS.Anders", "Anders"), all.name(sid));
    say!("  ab {:x} {} noch einmal {:x}", (all.remove)(sid), all.name(sid), (all.remove)(sid));
    let long = "n".repeat(65);
    for (name, title) in [("NyuOS.Pruefung", "x"), ("", "x"), (OWN, ""), (&long[..64], "x"), (&long[..], "x"), (OWN, &"n".repeat(3000)[..]), ("x\\y", "x")] {
        say!("  {name:?} {}: {:x} {} {:x}", title.len(), add(name, title), all.name(sid), (all.remove)(sid));
    }
    say!("  ohne {:x} {:x} {:x} {:x}", (all.add)(null(), wide(OWN).as_ptr(), wide("x").as_ptr()), (all.add)(sid, null(), wide("x").as_ptr()),
        (all.add)(sid, wide(OWN).as_ptr(), null()), (all.remove)(null()));
    say!("  {} {:x}", all.name(null()), (all.look)(sid, null_mut()));
    // Kein einzelner Container. Auch das nimmt Windows an, nachsehen lässt es sich dann nicht.
    let mut other = *sid.cast::<[u8; 40]>();
    other[1] = 3;
    say!("  andere {:x} {} {:x}", (all.add)(other.as_ptr(), wide(OWN).as_ptr(), wide("x").as_ptr()), all.name(other.as_ptr()), (all.remove)(other.as_ptr()));
    if let Some(derive) = find("ntdll.dll", c"RtlDeriveCapabilitySidsFromName") {
        let derive: unsafe extern "system" fn(*const [usize; 2], *mut u8, *mut u8) -> u32 = core::mem::transmute(derive);
        for of in ["lpacCom", "LPACCOM", "contacts", ""] {
            let units = wide(of);
            let length = 2 * of.len();
            let (mut group, mut sid) = ([0u8; 68], [0u8; 68]);
            let status = derive(&[length | (length + 2) << 16, units.as_ptr() as usize], group.as_mut_ptr(), sid.as_mut_ptr());
            say!("  {of:?} {status:x} {} {}", name(group.as_ptr()), name(sid.as_ptr()));
        }
    }
}
/// Der Weg von Firefox: anmelden, den Ordner selbst anlegen und darin streng starten. Drinnen darf nicht mehr gehen als in einem fertigen Profil.
unsafe fn by_hand(line: &str, able: *mut u8) {
    const OWN: &str = "NyuOS.Pruefung.Selbst";
    say!("Selbst angelegt:");
    let Some(all) = Registered::find() else { return };
    let sid = container(OWN).unwrap();
    say!("  vorher: {:?}", start(line, sid, &[able], Some(1)).err());
    say!("  anmelden: {:x}", (all.add)(sid, wide(OWN).as_ptr(), wide("Prüfung").as_ptr()));
    let mut home = [0u16; 300];
    GetEnvironmentVariableW(wide("LOCALAPPDATA").as_ptr(), home.as_mut_ptr(), 300);
    let packages = format!("{}\\Packages", text(home.as_ptr()));
    let folders = ["", "\\AC", "\\AC\\Temp"].map(|part| format!("{packages}\\{OWN}{part}"));
    CreateDirectoryW(wide(&packages).as_ptr(), 0);
    CreateDirectoryW(wide(&folders[0]).as_ptr(), 0);
    CreateDirectoryW(wide(&folders[1]).as_ptr(), 0);
    let mut rights = null_mut();
    let list = format!("D:(A;OICI;FA;;;WD)(A;OICI;FA;;;{})", name(sid));
    let ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(&list).as_ptr(), 1, &mut rights, null_mut()) != 0
        && SetFileSecurityW(wide(&folders[1]).as_ptr(), 4, rights) != 0;
    say!("  Rechte {}, Temp {}", result(ok), CreateDirectoryW(wide(&folders[2]).as_ptr(), 0));
    match start(line, sid, &[able], Some(1)) {
        Ok(seen) => {
            let kept = ["  im Container", "  Stufe", "  System", "  zu:", "  alle:", "  streng:", "  eigen:", "  ohne:", "  Registry", "  Eltern", "  fremdes", "  eigener Ordner", "  anmelden"];
            seen.lines().filter(|line| kept.iter().any(|start| line.starts_with(start))).for_each(|line| say!("{line}"));
        }
        Err(error) => say!("  Fehler {error}"),
    }
    say!("  abmelden: {:x}", (all.remove)(sid));
    say!("  danach: {:?}", start(line, sid, &[able], Some(1)).err());
    say!("  weg: {:x}", DeleteAppContainerProfile(wide(OWN).as_ptr()));
    say!("  Ordner: {}", result(CreateDirectoryW(wide(&folders[0]).as_ptr(), 0) != 0));
    RemoveDirectoryW(wide(&folders[0]).as_ptr());
}

/// Das Kind: `container FOLDER PARENT PIPE`
pub unsafe fn child(line: &str) -> u32 {
    let mut words = line.split(' ').skip(1);
    let (folder, parent, pipe) = (words.next().unwrap_or(""), words.next().unwrap_or(""), words.next().unwrap_or(""));
    let number = |class| token_bytes(class).map(|data| data[0] as u32);
    say!("  im Container {:?}, eingeschränkt {:?}, streng {:?}, Sandbox {:?}", number(29), number(40), number(46), number(47));
    say!("  Kennung {}", token_bytes(31).map_or_else(|error| format!("Fehler {error}"), |data| if data[0] == 0 { "keine".into() } else { name(data[0] as *const u8) }));
    say!("  Nummer {:?}", number(32).map(|number| number != 0));
    say!("  Stufe {}", token_bytes(25).map_or_else(|error| format!("Fehler {error}"), |data| name(data[0] as *const u8)));
    say!("  Fähigkeiten {}", token_bytes(30).map_or_else(|error| format!("Fehler {error}"), |data| {
        (0..data[0] as u32 as usize).map(|at| format!("[{} {}]", name(data[1 + 2 * at] as *const u8), data[2 + 2 * at] as u32)).collect()
    }));
    const READ: u32 = 0x8000_0000;
    const WRITE: u32 = 0x4000_0000;
    say!("  System: lesen {}, schreiben {}", try_file("C:\\Windows\\System32\\kernel32.dll", READ, 3), try_file("C:\\Windows\\System32\\kernel32.dll", WRITE, 3));
    for which in ["zu", "alle", "streng", "eigen", "lesen", "faehig", "ohne"] {
        say!("  {which}: lesen {}, schreiben {}", try_file(&format!("{folder}\\{which}"), READ, 3), try_file(&format!("{folder}\\{which}"), WRITE, 3));
    }
    let mut key = 0;
    for (which, root) in [("Benutzer", 0x8000_0001u64), ("Rechner", 0x8000_0002)] {
        for (how, access) in [("lesen", 0x2_0019), ("schreiben", 0x2_0006)] {
            let error = RegOpenKeyExW(root, wide("Software").as_ptr(), 0, access, &mut key);
            say!("  Registry {which} {how}: {error}");
            if error == 0 {
                RegCloseKey(key);
            }
        }
    }
    let parent: u32 = parent.parse().unwrap_or(0);
    for access in [0x1000, 0x10, 0x400, 1] {
        let process = OpenProcess(access, 0, parent);
        say!("  Eltern {access:x}: {}", result(process != 0));
    }
    say!("  selbst: {}", result(OpenProcess(0x1f_ffff, 0, GetCurrentProcessId()) != 0));
    let event = OpenEventW(0x10_0000, 0, wide("NyuPruefungDraussen").as_ptr());
    say!("  fremdes Ereignis: {}", result(event != 0));
    say!("  das es nicht gibt: {}", result(OpenEventW(0x10_0000, 0, wide("NyuPruefungNirgends").as_ptr()) != 0));
    for of in ["internetClient", "nyuPruefung"] {
        let mut has = 9;
        let ok = CheckTokenCapability(0, capability(of).1[0], &mut has);
        say!("  hat {of}: {ok} {has}");
    }
    let (mut place, mut size) = ([0u16; 300], 0);
    let ok = GetAppContainerNamedObjectPath(0, null(), 300, place.as_mut_ptr(), &mut size);
    say!("  Namen: {} {size} {}", result(ok != 0), text(place.as_ptr()));
    let mut has = 9;
    let ok = CheckTokenMembership(0, container(NAME).unwrap_or(null_mut()), &mut has);
    say!("  Mitglied: {} {has}", result(ok != 0));
    let event = CreateEventW(0, 1, 0, wide("NyuPruefungDraussen").as_ptr());
    say!("  gleicher Name: {} {}", event != 0, GetLastError());
    let event = CreateEventW(0, 1, 0, wide("NyuPruefungDrinnen").as_ptr());
    say!("  eigenes Ereignis: {}", event != 0);
    say!("  wieder öffnen: {}", result(OpenEventW(0x10_0000, 0, wide("NyuPruefungDrinnen").as_ptr()) != 0));
    say!("  Global: {}", result(CreateEventW(0, 1, 0, wide("Global\\NyuPruefungGlobal").as_ptr()) != 0));
    for which in ["\\\\.\\pipe\\NyuPruefungRohr", "\\\\.\\pipe\\LOCAL\\NyuPruefungRohr"] {
        let made = CreateNamedPipeW(wide(which).as_ptr(), 3, 0, 1, 512, 512, 0, null());
        say!("  {which}: {}", result(made != NONE));
    }
    for which in ["LOCALAPPDATA", "TEMP", "TMP", "APPDATA"] {
        let mut value = [0u16; 300];
        GetEnvironmentVariableW(wide(which).as_ptr(), value.as_mut_ptr(), 300);
        let value = text(value.as_ptr());
        say!("  {which}: {}", value.find("\\Packages\\").map_or("wie draußen", |at| &value[at..]));
    }
    let mut home = [0u16; 300];
    GetEnvironmentVariableW(wide("LOCALAPPDATA").as_ptr(), home.as_mut_ptr(), 300);
    let home = text(home.as_ptr());
    say!("  eigener Ordner: {} {} {}", try_file(&home, READ, 3), try_file(&format!("{home}\\neu.txt"), WRITE, 2), try_file(&format!("{home}\\Temp\\neu.txt"), WRITE, 2));
    let mut temp = [0u16; 300];
    GetTempPathW(300, temp.as_mut_ptr());
    say!("  GetTempPath: {}", text(temp.as_ptr()).contains("\\Packages\\"));
    // Von drinnen meldet niemand einen Container an.
    if let Some(all) = Registered::find() {
        // Eine eigene Kennung, die es sonst nirgends gibt
        let mut sid = [1u8; 40];
        sid[..12].copy_from_slice(&[1, 8, 0, 0, 0, 0, 0, 15, 2, 0, 0, 0]);
        let error = (all.add)(sid.as_ptr(), wide("NyuOS.Pruefung.Drinnen").as_ptr(), wide("x").as_ptr());
        if error == 0 {
            (all.remove)(sid.as_ptr());
        }
        say!("  anmelden: {error:x}, abmelden: {:x}", (all.remove)(sid.as_ptr()));
        say!("  ableiten: {:?}", container("NyuOS.Pruefung.Drinnen").map(|sid| name(sid)).map_err(|error| format!("{error:x}")));
    }
    let seen = core::mem::take(&mut *(&raw mut SEEN));
    let mut written = 0;
    WriteFile(pipe.parse().unwrap_or(0), seen.as_ptr(), seen.len() as u32, &mut written, 0);
    0
}

pub unsafe fn run() -> String {
    for of in [NAME, "nyuos.pruefung", "NYUOS.PRUEFUNG", "a", "Ä b", "", "x\\y", &"n".repeat(64), &"n".repeat(65)] {
        say!("Container {of:?}: {}", container(of).map_or_else(|error| format!("{error:x}"), |sid| name(sid)));
    }
    say!("Container ohne: {:x}", DeriveAppContainerSidFromAppContainerName(null(), &mut null_mut()));
    for of in ["internetClient", "internetClientServer", "privateNetworkClientServer", "registryRead", "RegistryRead", "lpacCom", "location", "picturesLibrary", "x", ""] {
        let (groups, sids) = capability(of);
        say!("Fähigkeit {of:?}: {:?} {:?}", groups.iter().map(|sid| name(*sid)).collect::<Vec<_>>(), sids.iter().map(|sid| name(*sid)).collect::<Vec<_>>());
    }
    registering();
    let sid = container(NAME).unwrap();
    let mut path = null_mut();
    say!("Ordner ohne Profil: {:x}", GetAppContainerFolderPath(wide(&name(sid)).as_ptr(), &mut path));

    // Dateien mit verschiedenen Listen
    let mut temp = [0u16; 300];
    GetTempPathW(300, temp.as_mut_ptr());
    let folder = format!("{}NyuContainer", text(temp.as_ptr()));
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    let (own, able) = (name(sid), name(capability("nyuPruefung").1[0]));
    let lists = [("zu", "D:P(A;;FA;;;WD)".into()), ("alle", "D:P(A;;FA;;;WD)(A;;FA;;;AC)".into()), ("streng", "D:P(A;;FA;;;WD)(A;;FA;;;S-1-15-2-2)".into()),
        ("eigen", format!("D:P(A;;FA;;;WD)(A;;FA;;;{own})")), ("lesen", format!("D:P(A;;FA;;;WD)(A;;FR;;;{own})")),
        ("faehig", format!("D:P(A;;FA;;;WD)(A;;FA;;;{able})")), ("ohne", format!("D:P(A;;FR;;;WD)(A;;FA;;;{own})"))];
    for (which, list) in &lists {
        let path = wide(&format!("{folder}\\{which}"));
        CloseHandle(CreateFileW(path.as_ptr(), 0x4000_0000, 7, 0, 2, 0, 0));
        let mut rights = null_mut();
        let ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(list).as_ptr(), 1, &mut rights, null_mut()) != 0 && SetFileSecurityW(path.as_ptr(), 4, rights) != 0;
        if !ok {
            say!("Rechte {which}: {}", result(false));
        }
    }
    let (able, internet) = (capability("nyuPruefung").1[0], capability("internetClient").1[0]);
    let event = CreateEventW(0, 1, 0, wide("NyuPruefungDraussen").as_ptr());
    let line = format!("{folder} {}", GetCurrentProcessId());
    say!("ohne Profil: {:?}", start(&line, sid, &[], None).err());
    // Ein Profil nur für diese Prüfung. Es verschwindet am Ende wieder.
    let profile = |name: &str, title: &str, about: &str| {
        let mut made = null_mut();
        let error = CreateAppContainerProfile(wide(name).as_ptr(), wide(title).as_ptr(), wide(about).as_ptr(), null(), 0, &mut made);
        (format!("{error:x}"), !made.is_null())
    };
    let long = "n".repeat(65);
    for (name, title, about) in [("", "x", "x"), ("x\\y", "x", "x"), (&long[..], "x", "x"), (NAME, "", "x"), (NAME, "x", ""), (NAME, &"t".repeat(513), "x"), (NAME, "Prüfung", "Prüfung"), (NAME, "x", "x")] {
        say!("Profil {name:?} {} {}: {:?}", title.len(), about.len(), profile(name, title, about));
    }
    let known = GetAppContainerFolderPath(wide(&name(sid)).as_ptr(), &mut path);
    say!("Ordner: {known:x} {}", if known == 0 { let path = text(path); path[path.find("\\Packages\\").unwrap_or(0)..].into() } else { String::new() });
    for (which, capabilities, strict) in [("schlicht", vec![], None), ("mit Fähigkeiten", vec![internet, able], None), ("streng", vec![able], Some(1)), ("nicht streng", vec![], Some(0))] {
        match start(&line, sid, &capabilities, strict) {
            Ok(seen) => say!("{which}:\n{}", seen.trim_end()),
            Err(error) => say!("{which}: Fehler {error}"),
        }
    }
    let (mut place, mut size) = ([0u16; 300], 0);
    let ok = GetAppContainerNamedObjectPath(0, sid, 300, place.as_mut_ptr(), &mut size);
    say!("Namen: {} {size} {}", result(ok != 0), text(place.as_ptr()));
    let ok = GetAppContainerNamedObjectPath(0, sid, 10, place.as_mut_ptr(), &mut size);
    say!("Namen, zu klein: {} {size}", result(ok != 0));
    let ok = GetAppContainerNamedObjectPath(0, null(), 300, place.as_mut_ptr(), &mut size);
    say!("Namen, wessen: {}", result(ok != 0));
    let number = |class| token_bytes(class).map(|data| data[0] as u32);
    say!("draußen: {:?} {:?} {:?} {:?} {:?}", number(29), number(30), token_bytes(31).map(|data| data[0]), number(32), number(46));
    let mut has = 9;
    say!("draußen hat: {} {has}", result(CheckTokenCapability(0, able, &mut has) != 0));
    say!("falsche Werte: {:?}", start(&line, sid, &[], Some(2)).err());
    say!("andere Werte: {:?}", start(&line, sid, &[], Some(2)).map(|seen| seen.contains("alle: lesen Fehler")));
    say!("keine Kennung: {:?}", start(&line, able, &[], None).err());
    say!("falsche Fähigkeit: {:?}", start(&line, sid, &[sid], None).err());
    say!("doppelt: {:?}", start(&line, sid, &[able, able], None).err());
    by_hand(&line, able);
    CloseHandle(event);
    say!("weg: {:x} {:x}", DeleteAppContainerProfile(wide(NAME).as_ptr()), DeleteAppContainerProfile(wide(NAME).as_ptr()));
    say!("Ordner danach: {:x}", GetAppContainerFolderPath(wide(&name(sid)).as_ptr(), &mut path));
    for (which, _) in &lists {
        DeleteFileW(wide(&format!("{folder}\\{which}")).as_ptr());
    }
    RemoveDirectoryW(wide(&folder).as_ptr());
    core::mem::take(&mut *(&raw mut SEEN))
}
