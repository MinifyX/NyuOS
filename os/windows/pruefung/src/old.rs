// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ältere Programme noch brauchen: Pfade zerlegen, das alte CryptoAPI, `CreateFile2`, Aktivierungskontexte und Umgebungen.
//! Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn PathIsUNCServerShareW(path: *const u16) -> i32;
    fn PathIsUNCServerW(path: *const u16) -> i32;
    fn PathIsUNCW(path: *const u16) -> i32;
    fn PathIsRootW(path: *const u16) -> i32;
    fn PathStripToRootW(path: *mut u16) -> i32;
    fn PathSkipRootW(path: *const u16) -> *const u16;
    fn PathQuoteSpacesW(path: *mut u16) -> i32;
    fn PathUnquoteSpacesW(path: *mut u16) -> i32;
    fn PathRemoveBlanksW(path: *mut u16);
    fn PathAddBackslashW(path: *mut u16) -> *mut u16;
    fn PathRemoveBackslashW(path: *mut u16) -> *mut u16;
    fn PathAddExtensionW(path: *mut u16, extension: *const u16) -> i32;
    fn PathRenameExtensionW(path: *mut u16, extension: *const u16) -> i32;
    fn PathCommonPrefixW(one: *const u16, two: *const u16, target: *mut u16) -> i32;
    fn PathIsPrefixW(prefix: *const u16, path: *const u16) -> i32;
    fn PathIsSameRootW(one: *const u16, two: *const u16) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn CryptAcquireContextA(result: *mut u64, container: *const u8, name: *const u8, kind: u32, flags: u32) -> i32;
    fn CryptReleaseContext(provider: u64, flags: u32) -> i32;
    fn CryptGenRandom(provider: u64, length: u32, buffer: *mut u8) -> i32;
    fn CryptCreateHash(provider: u64, kind: u32, key: u64, flags: u32, result: *mut u64) -> i32;
    fn CryptHashData(hash: u64, data: *const u8, length: u32, flags: u32) -> i32;
    fn CryptGetHashParam(hash: u64, what: u32, data: *mut u8, size: *mut u32, flags: u32) -> i32;
    fn CryptSetHashParam(hash: u64, what: u32, data: *const u8, flags: u32) -> i32;
    fn CryptDuplicateHash(hash: u64, reserved: u64, flags: u32, result: *mut u64) -> i32;
    fn CryptDestroyHash(hash: u64) -> i32;
    fn CryptImportKey(provider: u64, blob: *const u8, length: u32, with: u64, flags: u32, result: *mut u64) -> i32;
    fn CryptExportKey(key: u64, with: u64, kind: u32, flags: u32, data: *mut u8, size: *mut u32) -> i32;
    fn CryptGetKeyParam(key: u64, what: u32, data: *mut u8, size: *mut u32, flags: u32) -> i32;
    fn CryptDestroyKey(key: u64) -> i32;
    fn CryptVerifySignatureA(hash: u64, signature: *const u8, length: u32, key: u64, about: *const u8, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFile2(name: *const u16, access: u32, share: u32, how: u32, more: *const More) -> u64;
    fn WriteFile(file: u64, data: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateActCtxW(wanted: *const Wanted) -> u64;
    fn ActivateActCtx(context: u64, cookie: *mut u64) -> i32;
    fn DeactivateActCtx(flags: u32, cookie: u64) -> i32;
    fn GetCurrentActCtx(context: *mut u64) -> i32;
    fn ReleaseActCtx(context: u64);
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn FindResourceW(module: u64, name: *const u16, kind: *const u16) -> *const u8;
    fn LoadResource(module: u64, data: *const u8) -> *const u8;
    fn SizeofResource(module: u64, data: *const u8) -> u32;
}
#[bridge::import]
#[link(name = "userenv", kind = "raw-dylib")]
extern "system" {
    fn CreateEnvironmentBlock(block: *mut u64, token: u64, inherit: i32) -> i32;
    fn DestroyEnvironmentBlock(block: u64) -> i32;
}
#[bridge::import]
#[link(name = "rpcrt4", kind = "raw-dylib")]
extern "system" {
    fn UuidCreate(id: *mut [u8; 16]) -> u32;
}
/// CREATEFILE2_EXTENDED_PARAMETERS
#[repr(C)]
struct More {
    size: u32,
    attributes: u32,
    flags: u32,
    quality: u32,
    security: Word,
    template: Word,
}
/// ACTCTXW
#[repr(C)]
struct Wanted {
    size: u32,
    flags: u32,
    source: *const u16,
    processor: u16,
    language: u16,
    folder: *const u16,
    resource: *const u16,
    name: *const u16,
    module: Word,
}

const PATHS: [&str; 39] = ["", "C:", r"C:\", r"C:\a", r"C:\a\", r"C:\a b\c.txt", "C:a", r"\", r"\a\b", r"\\", r"\\s", r"\\s\", r"\\s\f", r"\\s\f\", r"\\s\f\x\y",
    r"\\?\C:\a\b", r"\\?\UNC\s\f\a", r"\\?\C:", r"\\?\UNC\s\f", "a", r"a\b", "a b", "\"a b\"", "\"a b", "a\"", "\"", "\"\"", "/a/b", "C:/a/b", ".", r"..\x", "  x y  ",
    r"\\s\f x", r"\\.\COM1", "a.b.c", r"a.b\c", r"\\?\", r"\\s\\f", r"1:\a"];
const PAIRS: [(&str, &str); 24] = [(r"C:\a\b", r"C:\a\c"), (r"C:\a", r"C:\a"), (r"C:\a", r"C:\a\b"), (r"C:\a\", r"C:\a\b"), (r"C:\ab", r"C:\ac"), (r"C:\", r"C:\b"),
    ("C:", r"C:\b"), (r"C:\A\b", r"c:\a\B"), (r"\\s\f\a", r"\\s\f\b"), (r"\\s\f", r"\\s\g"), (r"a\b", r"a\c"), ("a", "a"), ("", ""), ("a", "b"), (r"C:\a", r"D:\a"),
    (r"\a", r"\b"), (r"\\s\f", r"C:\a"), (r"C:\a\\b", r"C:\a\\c"), (r"\\s\f", r"\\s\f"), ("C:/a/b", "C:/a/c"), (r"C:\", r"C:\"), (r"C:\a\", r"C:\a\"), (r"\\s", r"\\t"), (r"a\", r"a\")];
fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}
unsafe fn paths(out: &mut String) {
    for path in PATHS {
        let given = wide(path);
        let place = |found: *const u16, start: *const u16| if found.is_null() { -1 } else { found.offset_from(start) };
        let filled = || {
            let mut buffer = [0u16; 300];
            buffer[..given.len()].copy_from_slice(&given);
            buffer
        };
        let changed = |work: &dyn Fn(*mut u16) -> isize| {
            let mut buffer = filled();
            let result = work(buffer.as_mut_ptr());
            format!(" {result}[{}]", text(&buffer))
        };
        *out += &format!("[{path}] {}{}{}{} {}", PathIsUNCServerShareW(given.as_ptr()), PathIsUNCServerW(given.as_ptr()), PathIsUNCW(given.as_ptr()),
            PathIsRootW(given.as_ptr()), place(PathSkipRootW(given.as_ptr()), given.as_ptr()));
        let new = wide(".x");
        *out += &changed(&|p| PathStripToRootW(p) as isize);
        *out += &changed(&|p| PathQuoteSpacesW(p) as isize);
        *out += &changed(&|p| PathUnquoteSpacesW(p) as isize);
        *out += &changed(&|p| place(PathAddBackslashW(p), p));
        *out += &changed(&|p| place(PathRemoveBackslashW(p), p));
        *out += &changed(&|p| {
            PathRemoveBlanksW(p);
            0
        });
        *out += &changed(&|p| PathAddExtensionW(p, new.as_ptr()) as isize);
        *out += &changed(&|p| PathAddExtensionW(p, null()) as isize);
        *out += &changed(&|p| PathRenameExtensionW(p, new.as_ptr()) as isize);
        *out += "\n";
    }
    for (one, two) in PAIRS {
        let (a, b, mut buffer) = (wide(one), wide(two), [63u16; 300]);
        let length = PathCommonPrefixW(a.as_ptr(), b.as_ptr(), buffer.as_mut_ptr());
        *out += &format!("[{one}][{two}] {length}[{}] {} {}\n", text(&buffer), PathIsPrefixW(a.as_ptr(), b.as_ptr()), PathIsSameRootW(a.as_ptr(), b.as_ptr()));
    }
    for length in 255..260 {
        let mut long = [0u16; 300];
        long[..length].fill(120);
        long[3] = 32;
        *out += &format!("{length}: {}\n", PathQuoteSpacesW(long.as_mut_ptr()));
    }
}

const N: &str = "\
    c09fb7b331614a4f490a62e55bc06942771c323310316af210d800311a8cd47fd80f410bbeeb3bdb62f8bc9173b3b95e328325b7ab2843db4d0d4f30496abeb8\
    a0aa61357fd26f5e207774d9308e2307f2045dd445b35f9802b7a2cde532e7a396da0dda1800293421c8e775f58a560cc6d5f7fa87da52bde5a8a76d3809e24b";
const SIGNATURE: &str = "\
    96d7f2d9c4d1c539ea9eddcb653f05961244ca6d9ddbd39c3a9d3d868c29e080c676eaa6af8e9cbccc73d34e8708eb0fd117a966e6ee98e9c1293d6adb05ea0b\
    ed0bfc10e713f9f2342abfcfe324b8225e2521a142548f512baeea28e911c25f31c93632e338a0c1eb61060a4c5050643fb820ce121c9d57d40af58e7d430da1";
/// Kurz, aber alte Programme benutzen so etwas noch.
const SHORT_N: &str = "\
    ace5bdb097911d7020d24e34b1906d05a46bee68b3a2f0c7b7696d6eafabdcdbc50f85a628b91a6238ac33dbf26277386113269672bad0df63248cce1b69160b";
const SHORT_SIGNATURE: &str = "\
    5e79e3a568a31ce745c0c5cab9a70e8ae7c3fb19cc8277b1d1b9885bba6044d7c59c1efe948e25eb4009d5331ca2ca0461951486630ddaa9ea4e0a93478fab1b";
fn bytes(text: &str) -> Vec<u8> {
    (0..text.len() / 2).map(|at| u8::from_str_radix(&text[2 * at..][..2], 16).unwrap()).collect()
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn blob(n: &str) -> Vec<u8> {
    let n = bytes(n);
    let mut blob = alloc::vec![6, 2, 0, 0, 0, 0x24, 0, 0];
    blob.extend(b"RSA1");
    blob.extend((8 * n.len() as u32).to_le_bytes());
    blob.extend(65537u32.to_le_bytes());
    blob.extend(n.iter().rev());
    blob
}
/// Was `GetLastError` bei Erfolg sagt, ist bei Windows Zufall.
unsafe fn told(ok: i32) -> String {
    if ok != 0 { "ja".into() } else { format!("{:x}", GetLastError()) }
}
unsafe fn crypt(out: &mut String) {
    const ONLY_VERIFY: u32 = 0xf000_0000;
    let best = c"Microsoft Enhanced RSA and AES Cryptographic Provider".as_ptr().cast::<u8>();
    let (mut old, mut new, mut other) = (0, 0, 0);
    *out += &format!("Anbieter: {} {}", told(CryptAcquireContextA(&mut old, null(), null(), 1, ONLY_VERIFY)), told(CryptAcquireContextA(&mut new, null(), best, 24, ONLY_VERIFY)));
    for (name, kind) in [(c"Unsinn".as_ptr().cast(), 24), (null(), 99), (best, 1), (null(), 0), (null(), 1000)] {
        *out += &format!(" {}", told(CryptAcquireContextA(&mut other, null(), name, kind, ONLY_VERIFY)));
    }
    *out += &format!(" {}\n", told(CryptAcquireContextA(null_mut(), null(), null(), 1, ONLY_VERIFY)));
    let value = |hash: u64| {
        let (mut data, mut size) = ([0u8; 100], 100);
        let ok = CryptGetHashParam(hash, 2, data.as_mut_ptr(), &mut size, 0);
        if ok != 0 { hex(&data[..size as usize]) } else { told(ok) }
    };
    for provider in [old, new] {
        for kind in [0x8003, 0x8004, 0x800c, 0x800d, 0x800e, 0x8009, 0] {
            let mut hash = 0;
            let ok = CryptCreateHash(provider, kind, 0, 0, &mut hash);
            *out += &format!("{kind:x}: {}", told(ok));
            if ok != 0 {
                CryptHashData(hash, b"abc".as_ptr(), 3, 0);
                *out += &format!(" {}", value(hash));
                CryptDestroyHash(hash);
            }
            *out += "\n";
        }
    }
    let (mut hash, mut copy) = (0, 0);
    CryptCreateHash(new, 0x800c, 0, 0, &mut hash);
    let add = |hash: u64| told(CryptHashData(hash, b"abc".as_ptr(), 3, 0));
    let ask = |what: u32, mut size: u32| {
        let mut data = [0u8; 8];
        let ok = CryptGetHashParam(hash, what, data.as_mut_ptr(), &mut size, 0);
        format!(" {} {size} {:x}", told(ok), if ok != 0 { u64::from_le_bytes(data) } else { 0 })
    };
    *out += &format!("Ablauf: {}{}{}{}{}{} {}", add(hash), ask(4, 4), ask(1, 4), ask(4, 2), ask(2, 5), ask(99, 4), add(hash));
    let mut size = 0;
    *out += &format!(" {} {size}", told(CryptGetHashParam(hash, 2, null_mut(), &mut size, 0)));
    *out += &format!(" {} {} {}", add(hash), value(hash), add(hash));
    *out += &format!(" {} {}", told(CryptDuplicateHash(hash, 0, 0, &mut copy)), value(copy));
    *out += &format!(" {} {} {} {}\n", told(CryptSetHashParam(hash, 2, [0; 32].as_ptr(), 0)), told(CryptDestroyHash(copy)), told(CryptDestroyHash(hash)), told(CryptDestroyHash(0)));

    let (whole, mut key, mut wrong) = (blob(N), 0, 0);
    let import = |blob: &[u8], key: &mut u64| told(CryptImportKey(new, blob.as_ptr(), blob.len() as u32, 0, 0, key));
    *out += &format!("Schlüssel: {} {} {}", import(&whole, &mut key), import(&whole[..10], &mut wrong), import(&whole[..whole.len() - 1], &mut wrong));
    for (at, byte) in [(0, 9), (1, 9), (8, 0)] {
        let mut bad = whole.clone();
        bad[at] = byte;
        *out += &format!(" {}", import(&bad, &mut wrong));
    }
    let (mut data, mut size) = ([0u8; 300], 300);
    *out += &format!(" {} {}", told(CryptExportKey(key, 0, 6, 0, data.as_mut_ptr(), &mut size)), data[..size as usize] == whole[..]);
    for what in [7, 9] {
        let (mut value, mut size) = ([0u8; 4], 4);
        *out += &format!(" {} {:x}", told(CryptGetKeyParam(key, what, value.as_mut_ptr(), &mut size, 0)), u32::from_le_bytes(value));
    }
    *out += "\n";
    let hash_of = |kind: u32, text: &[u8]| {
        let mut hash = 0;
        assert!(CryptCreateHash(new, kind, 0, 0, &mut hash) != 0 && CryptHashData(hash, text.as_ptr(), text.len() as u32, 0) != 0);
        hash
    };
    let signature: Vec<u8> = bytes(SIGNATURE).into_iter().rev().collect();
    let check = |hash: u64, signature: &[u8], key: u64, flags: u32| told(CryptVerifySignatureA(hash, signature.as_ptr(), signature.len() as u32, key, null(), flags));
    let (right, false_text, false_kind) = (hash_of(0x800c, b"abc"), hash_of(0x800c, b"abd"), hash_of(0x8004, b"abc"));
    let mut bent = signature.clone();
    bent[3] ^= 1;
    *out += &format!("Unterschrift: {} {} {} {} {} {} {} {}", check(right, &signature, key, 0), check(false_text, &signature, key, 0), check(false_kind, &signature, key, 0),
        check(right, &bent, key, 0), check(right, &signature[1..], key, 0), check(right, &signature, 0, 0), check(0, &signature, key, 0), add(right));
    // Nur mit der fertigen Prüfsumme geht es auch.
    let given = hash_of(0x800c, b"");
    let sum = bytes("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let mut fresh = 0;
    CryptCreateHash(new, 0x800c, 0, 0, &mut fresh);
    *out += &format!(" {} {}", told(CryptSetHashParam(fresh, 2, sum.as_ptr(), 0)), check(fresh, &signature, key, 0));
    let mut short = 0;
    let short_signature: Vec<u8> = bytes(SHORT_SIGNATURE).into_iter().rev().collect();
    let sha1 = hash_of(0x8004, b"abc");
    *out += &format!(" {} {}\n", import(&blob(SHORT_N), &mut short), check(sha1, &short_signature, short, 0));
    for hash in [right, false_text, false_kind, given, fresh, sha1] {
        CryptDestroyHash(hash);
    }
    let mut random = [[0u8; 16]; 2];
    let drawn = [told(CryptGenRandom(new, 16, random[0].as_mut_ptr())), told(CryptGenRandom(new, 16, random[1].as_mut_ptr())), told(CryptGenRandom(0, 1, random[1].as_mut_ptr()))];
    *out += &format!("Rest: {} {} {} {}", drawn.join(" "), random[0] != random[1], told(CryptDestroyKey(key)), told(CryptDestroyKey(0)));
    CryptDestroyKey(short);
    *out += &format!(" {} {} {}\n", told(CryptReleaseContext(new, 0)), told(CryptReleaseContext(old, 1)), told(CryptReleaseContext(0, 0)));
}

const FAILED: u64 = u64::MAX;
unsafe fn files(out: &mut String) {
    let mut folder = [0u16; 300];
    GetTempPathW(300, folder.as_mut_ptr());
    let path = wide(&format!("{}nyu-alt.txt", text(&folder)));
    let mut more = More { size: size_of::<More>() as u32, attributes: 0x80, flags: 0x400_0000, quality: 0, security: 0, template: 0 };
    let open = |access: u32, how: u32, more: *const More| {
        SetLastError(0);
        let file = CreateFile2(path.as_ptr(), access, 0, how, more);
        if file == FAILED { Err(GetLastError()) } else { Ok(file) }
    };
    let shown = |file: Result<u64, u32>| match file {
        Ok(file) => {
            CloseHandle(file);
            String::from("offen")
        }
        Err(error) => format!("{error}"),
    };
    *out += &format!("CreateFile2: {}", shown(open(0x4000_0000, 1, &more)));
    *out += &format!(" {}", shown(open(0x8000_0000, 3, null())));
    more.size = 8;
    *out += &format!(" {}", shown(open(0x4000_0000, 1, &more)));
    more.size = size_of::<More>() as u32 + 8;
    *out += &format!(" {}", shown(open(0x4000_0000, 1, &more)));
    more.attributes = 0x8000_0000;
    *out += &format!(" {}\n", shown(open(0x4000_0000, 1, &more)));

    let mut wanted = Wanted { size: size_of::<Wanted>() as u32, flags: 0, source: path.as_ptr(), processor: 0, language: 0, folder: null(), resource: null(), name: null(), module: 0 };
    let write = |text: &str| {
        let file = open(0x4000_0000, 2, null()).unwrap();
        let mut count = 0;
        assert!(WriteFile(file, text.as_ptr(), text.len() as u32, &mut count, 0) != 0);
        CloseHandle(file);
    };
    let make = |wanted: &Wanted| match CreateActCtxW(wanted) {
        FAILED => Err(GetLastError()),
        context => Ok(context),
    };
    write("<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><assemblyIdentity type='win32' name='n' version='1.0.0.0'/></assembly>");
    let context = make(&wanted).unwrap();
    let (mut cookies, mut now) = ([0u64; 3], 5);
    let on = ActivateActCtx(context, &mut cookies[0]);
    *out += &format!("Kontext: {on} {}", GetCurrentActCtx(&mut now));
    *out += &format!(" {}", now == context);
    ReleaseActCtx(now);
    let inner = ActivateActCtx(0, &mut cookies[1]);
    *out += &format!(" {inner} {} {now:x}", GetCurrentActCtx(&mut now));
    *out += &format!(" {} {}", DeactivateActCtx(0, cookies[1]), DeactivateActCtx(0, cookies[0]));
    *out += &format!(" {} {now:x}", GetCurrentActCtx(&mut now));
    ReleaseActCtx(context);
    write("kein xml");
    *out += &format!(" {:?}", make(&wanted));
    DeleteFileW(path.as_ptr());
    *out += &format!(" {:?}", make(&wanted));
    wanted.size = 3;
    *out += &format!(" {:?}", make(&wanted));
    wanted.size = size_of::<Wanted>() as u32;
    wanted.flags = 0x8000;
    *out += &format!(" {:?}\n", make(&wanted));
}
unsafe fn environment(out: &mut String) {
    let mut block = 5;
    let ok = CreateEnvironmentBlock(&mut block, 0, 0);
    let (mut names, mut at) = (Vec::new(), block as *const u16);
    while *at != 0 {
        let line = core::slice::from_raw_parts(at, (0..).take_while(|&n| *at.add(n) != 0).count());
        at = at.add(line.len() + 1);
        names.push(String::from_utf16_lossy(line).to_uppercase());
    }
    let has = |start: &str| names.iter().any(|name| name.starts_with(start));
    *out += &format!("Umgebung: {ok} {} {} {}", has("PATH="), has("SYSTEMROOT="), has("USERNAME=SYSTEM"));
    *out += &format!(" {}", DestroyEnvironmentBlock(block));
    let ok = CreateEnvironmentBlock(&mut block, 0x1230, 1);
    *out += &format!(" {ok} {} {block:x}", told(ok));
    let ok = DestroyEnvironmentBlock(0);
    let mut ids = [[0u8; 16]; 2];
    *out += &format!(" {ok} {}\nUUID: {} {}", told(ok), UuidCreate(&mut ids[0]), UuidCreate(&mut ids[1]));
    *out += &format!(" {} {} {}\n", ids[0] != ids[1], ids[0][7] >> 4, ids[0][8] >> 6);
}
/// Eine Datei nur als Daten: Jede hat überall ihre Fassung als Ressource.
unsafe fn data(out: &mut String) {
    let bytes = |module: u64| {
        let found = FindResourceW(module, 1 as *const u16, 16 as *const u16);
        if found.is_null() {
            return Vec::new();
        }
        core::slice::from_raw_parts(LoadResource(module, found), SizeofResource(module, found) as usize).to_vec()
    };
    let load = |name: &str, flags: u32| LoadLibraryExW(wide(name).as_ptr(), 0, flags);
    for name in ["kernel32.dll", "kernel32", "msvcp140.dll"] {
        let modules = [2, 0x20, 0x40, 0x22].map(|flags| load(name, flags));
        let first = bytes(modules[0]);
        *out += &format!("{name}: {:?} {} {}", modules.map(|module| module & 0xffff), first.len() > 100, modules.iter().all(|&module| bytes(module) == first));
        *out += &format!(" {:?}\n", modules.map(|module| FreeLibrary(module)));
    }
    let missing = load(r"C:\gibtsnicht.dll", 2);
    *out += &format!("fehlt: {missing} {}\n", GetLastError());
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    paths(&mut out);
    crypt(&mut out);
    files(&mut out);
    environment(&mut out);
    data(&mut out);
    out
}
