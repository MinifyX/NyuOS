// SPDX-License-Identifier: GPL-2.0-or-later
//! Programmdatei und Bibliotheken im laufenden Programm.
use crate::*;
use core::ptr::null;
use nt::{offset::PEB_IMAGE_BASE, NativeText};

#[bridge::export]
pub unsafe extern "system" fn GetModuleHandleW(name: *const u16) -> u64 {
    if name.is_null() {
        return base::process_field::<Word>(PEB_IMAGE_BASE).read().into();
    }
    let mut module = 0;
    let status = LdrGetDllHandle(null(), null(), &NativeText::new(text::slice(name)), &mut module);
    if failed(status) { 0 } else { module }
}
#[bridge::export]
pub unsafe extern "system" fn GetModuleHandleA(name: *const u8) -> u64 {
    if name.is_null() {
        return GetModuleHandleW(null());
    }
    let mut name = wide(name);
    name.push(0);
    GetModuleHandleW(name.as_ptr())
}
#[bridge::export]
pub unsafe extern "system" fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut u64) -> i32 {
    const FROM_ADDRESS: u32 = 4;
    const PIN: u32 = 1;
    const UNCHANGED: u32 = 2;
    if module.is_null() || flags & !7 != 0 || flags & 3 == PIN | UNCHANGED || flags & FROM_ADDRESS != 0 && name.is_null() {
        if !module.is_null() {
            module.write(0);
        }
        return fail(ERROR_INVALID_PARAMETER);
    }
    let found = if flags & FROM_ADDRESS != 0 {
        RtlPcToFileHeader(name as u64, &mut 0)
    } else {
        GetModuleHandleW(name)
    };
    module.write(found);
    if found == 0 {
        return fail(126);
    }
    // Der Aufrufer gibt es später mit `FreeLibrary` zurück, sofern er nichts anderes sagt.
    if flags & UNCHANGED == 0 { done(LdrAddRefDll(flags & PIN, found)) } else { 1 }
}
/// Bei einer Adresse statt eines Namens ist `name` keine Zeichenkette.
#[bridge::export]
pub unsafe extern "system" fn GetModuleHandleExA(flags: u32, name: *const u8, module: *mut u64) -> i32 {
    if flags & 4 != 0 || name.is_null() {
        return GetModuleHandleExW(flags, name.cast(), module);
    }
    let mut name = wide(name);
    name.push(0);
    GetModuleHandleExW(flags, name.as_ptr(), module)
}
const DATA_FILE: u32 = 2;
const IMAGE_RESOURCE: u32 = 0x20;
const EXCLUSIVE_DATA: u32 = 0x40;
/// Nur ansehen, meist wegen der Ressourcen darin. Es läuft nichts davon, und das Handle trägt unten eine 1 oder 2, siehe `Resources::of`.
unsafe fn load_data(name: *const u16, laid_out: bool) -> u64 {
    const READ: u32 = 0x8000_0000;
    const DLL: [u16; 5] = [b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0];
    let mut full = [0u16; 520];
    if !(1..520).contains(&crate::launch::SearchPathW(null(), name, DLL.as_ptr(), 520, full.as_mut_ptr(), core::ptr::null_mut())) {
        fail(2);
        return 0;
    }
    let file = file::CreateFileW(full.as_ptr(), READ, 5, 0, 3, 0, 0);
    if file == INVALID_HANDLE {
        return 0;
    }
    let section = mapping::program(file, laid_out);
    let error = client::last_error();
    sync::CloseHandle(file);
    if section == 0 {
        fail(error);
        return 0;
    }
    let place = mapping::MapViewOfFile(section, nt::access::SECTION_MAP_READ, 0, 0, 0);
    sync::CloseHandle(section);
    if place == 0 { 0 } else { place | if laid_out { 2 } else { 1 } }
}
#[bridge::export]
pub unsafe extern "system" fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64 {
    if name.is_null() || file != 0 {
        fail(ERROR_INVALID_PARAMETER);
        return 0;
    }
    if flags & (DATA_FILE | IMAGE_RESOURCE | EXCLUSIVE_DATA) != 0 {
        // Ist sie schon richtig geladen, genügt das.
        let mut module = 0;
        if GetModuleHandleExW(0, name, &mut module) != 0 {
            return module;
        }
        return load_data(name, flags & IMAGE_RESOURCE != 0);
    }
    // `LdrLoadDll` erkennt an der 1, dass das kein Zeiger ist.
    let how = (flags | 1) as usize as *const u16;
    let mut module = 0;
    let status = LdrLoadDll(how, null(), &NativeText::new(text::slice(name)), &mut module);
    if failed(status) { 0 } else { module }
}
#[bridge::export]
pub unsafe extern "system" fn LoadLibraryW(name: *const u16) -> u64 {
    LoadLibraryExW(name, 0, 0)
}
#[bridge::export]
pub unsafe extern "system" fn LoadLibraryExA(name: *const u8, file: u64, flags: u32) -> u64 {
    if name.is_null() {
        return LoadLibraryExW(null(), file, flags);
    }
    let mut name = wide(name);
    name.push(0);
    LoadLibraryExW(name.as_ptr(), file, flags)
}
#[bridge::export]
pub unsafe extern "system" fn LoadLibraryA(name: *const u8) -> u64 {
    LoadLibraryExA(name, 0, 0)
}
#[bridge::export]
pub unsafe extern "system" fn FreeLibrary(module: u64) -> i32 {
    if module & 3 != 0 {
        // Nur der Anfang einer Ansicht ist ein Handle, `UnmapViewOfFile` nähme jede Stelle darin.
        if module & 0xfffc != 0 {
            return fail(193);
        }
        return mapping::UnmapViewOfFile(module & !3);
    }
    done(LdrUnloadDll(module))
}
#[bridge::export]
pub extern "system" fn DisableThreadLibraryCalls(_module: u64) -> i32 {
    1 // nur eine Ersparnis, die Meldungen schaden nicht
}
/// Ein leerer Name nähme nur den aktuellen Ordner aus der Suche. Dort sucht NyuOS ohnehin nie.
#[bridge::export]
pub unsafe extern "system" fn SetDllDirectoryW(folder: *const u16) -> i32 {
    if folder.is_null() {
        return done(LdrSetDllDirectory(null()));
    }
    done(LdrSetDllDirectory(&NativeText::new(text::slice(folder))))
}
#[bridge::export]
pub unsafe extern "system" fn SetDllDirectoryA(folder: *const u8) -> i32 {
    if folder.is_null() {
        return SetDllDirectoryW(null());
    }
    let mut folder = wide(folder);
    folder.push(0);
    SetDllDirectoryW(folder.as_ptr())
}
unsafe fn dll_directory() -> Vec<u16> {
    let mut found = alloc::vec![0u16; 0x7fff];
    let mut place = NativeText { length: 0, capacity: 0xfffe, start: found.as_mut_ptr() };
    let status = LdrGetDllDirectory(&mut place);
    found.truncate(if failed(status) { 0 } else { usize::from(place.length) / 2 });
    set_last_error(0);
    found
}
/// Passt es nicht, bleibt der Text leer und die Antwort ist die nötige Größe.
#[bridge::export]
pub unsafe extern "system" fn GetDllDirectoryW(size: u32, buffer: *mut u16) -> u32 {
    if size > 0 && !buffer.is_null() {
        buffer.write(0);
    }
    give(&dll_directory(), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetDllDirectoryA(size: u32, buffer: *mut u8) -> u32 {
    if size > 0 && !buffer.is_null() {
        buffer.write(0);
    }
    give(&narrow(&dll_directory()), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn SetDefaultDllDirectories(places: u32) -> i32 {
    done(LdrSetDefaultDllDirectories(places))
}
/// Liefert eine Nummer für `RemoveDllDirectory`.
#[bridge::export]
pub unsafe extern "system" fn AddDllDirectory(folder: *const u16) -> u64 {
    let mut number = 0;
    if failed(LdrAddDllDirectory(&NativeText::new(text::slice(folder)), &mut number)) {
        return 0;
    }
    if file::GetFileAttributesW(folder) == u32::MAX {
        LdrRemoveDllDirectory(number);
        fail(2);
        return 0;
    }
    number
}
#[bridge::export]
pub unsafe extern "system" fn RemoveDllDirectory(number: u64) -> i32 {
    done(LdrRemoveDllDirectory(number))
}
#[bridge::export]
pub unsafe extern "system" fn GetProcAddress(module: u64, name: *const u8) -> u64 {
    let module = if module == 0 { GetModuleHandleW(null()) } else { module };
    let mut address = 0;
    // Kleine Werte sind Nummern statt Zeiger auf einen Namen.
    let status = if (name as u64) < 0x10000 {
        LdrGetProcedureAddress(module, null(), name as u32, &mut address)
    } else {
        let length = text::length(name) as u16;
        let name = NativeText { length, capacity: length, start: name.cast() };
        LdrGetProcedureAddress(module, &name, 0, &mut address)
    };
    if failed(status) { 0 } else { address }
}

pub unsafe fn path(module: u64) -> Option<Vec<u16>> {
    let module = if module == 0 { GetModuleHandleW(null()) } else { module };
    let mut buffer = [0u16; 260];
    let mut name = NativeText { length: 0, capacity: 520, start: buffer.as_mut_ptr() };
    let status = LdrGetDllFullName(module, &mut name);
    (!failed(status)).then(|| buffer[..usize::from(name.length) / 2].to_vec())
}
/// Schneidet anders als andere Funktionen ab, wenn der Platz nicht reicht.
pub unsafe fn give_cut<T: Copy + Default>(text: &[T], buffer: *mut T, size: u32) -> u32 {
    if give(text, buffer, size) == text.len() as u32 {
        set_last_error(0);
        return text.len() as u32;
    }
    if size > 0 {
        core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, size as usize - 1);
        buffer.add(size as usize - 1).write(T::default());
    }
    set_last_error(ERROR_INSUFFICIENT_BUFFER);
    size
}
#[bridge::export]
pub unsafe extern "system" fn GetModuleFileNameW(module: u64, buffer: *mut u16, size: u32) -> u32 {
    path(module).map_or(0, |path| give_cut(&path, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn GetModuleFileNameA(module: u64, buffer: *mut u8, size: u32) -> u32 {
    path(module).map_or(0, |path| give_cut(&narrow(&path), buffer, size))
}

/// Is there a library behind the name of a group of functions, such as `api-ms-win-core-file-l1-2-0`? The groups are those that exist under
/// Windows and that the loader knows here too. It does not say that every function in them is there.
#[bridge::export]
pub unsafe extern "system" fn IsApiSetImplemented(name: *const u8) -> i32 {
    const CORE: [&str; 43] = ["apiquery", "comm", "com", "console", "datetime", "debug", "delayload", "errorhandling", "fibers", "file", "handle", "heap", "heap-obsolete", "interlocked", "io",
        "job", "kernel32-legacy", "largeinteger", "libraryloader", "localization", "localization-obsolete", "memory", "namedpipe", "path", "privateprofile", "processenvironment", "processthreads",
        "processtopology", "profile", "psapi", "realtime", "registry", "rtlsupport", "shutdown", "string", "synch", "sysinfo", "threadpool", "timezone", "url", "util", "version", "winrt"];
    const CRT: [&str; 15] = ["conio", "convert", "environment", "filesystem", "heap", "locale", "math", "multibyte", "private", "process", "runtime", "stdio", "string", "time", "utility"];
    if name.is_null() {
        return 0;
    }
    let name = alloc::string::String::from_utf8_lossy(core::ffi::CStr::from_ptr(name.cast()).to_bytes()).to_ascii_lowercase();
    let name = name.strip_suffix(".dll").unwrap_or(&name);
    // Behind the last -l: level, version, patch
    let Some((group, level)) = name.rsplit_once("-l") else { return 0 };
    let mut numbers = level.split('-').map(|number| number.parse::<u32>().ok());
    let fits = matches!((numbers.next(), numbers.next(), numbers.next(), numbers.next()), (Some(Some(1..=3)), Some(Some(0..=3)), Some(Some(0..=9)), None));
    let known = match group.strip_prefix("api-ms-win-") {
        Some("security-base" | "security-sddl" | "shcore-scaling") => true,
        Some(group) => group.strip_prefix("core-").is_some_and(|group| CORE.contains(&group)) || group.strip_prefix("crt-").is_some_and(|group| CRT.contains(&group)),
        None => false,
    };
    (fits && known).into()
}
