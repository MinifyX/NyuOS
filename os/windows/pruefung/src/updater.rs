// SPDX-License-Identifier: GPL-2.0-or-later
//! Was der Updater und der Eintrag im Rechtsklick von Notepad++ verlangen. Läuft genauso auf echtem Windows, `updater.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LoadLibraryA(name: *const u8) -> u64;
    fn GetProcAddress(library: u64, name: *const u8) -> u64;
    fn SetThreadPreferredUILanguages(flags: u32, names: *const u16, count: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn PathFileExistsA(path: *const u8) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, path: *const u16, name: *const u16, allowed: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlGetVersion(version: *mut u32) -> u32;
    fn RtlGetDeviceFamilyInfoEnum(version: *mut nt::Full, family: *mut u32, form: *mut u32);
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptImportPublicKeyInfoEx2(encoding: u32, info: *const Word, flags: u32, more: u64, key: *mut u64) -> i32;
}
#[bridge::import]
#[link(name = "bcrypt", kind = "raw-dylib")]
extern "system" {
    fn BCryptExportKey(key: u64, wrapping: u64, kind: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptGetProperty(handle: u64, name: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: u64) -> u32;
}
const RSA: &[u8] = b"1.2.840.113549.1.1.1\0";
const CURVE: &[u8] = b"1.2.840.10045.2.1\0";
const P256: &[u8] = &[6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7];
const P384: &[u8] = &[6, 5, 0x2b, 0x81, 4, 0, 0x22];
/// Die Grundpunkte der beiden Kurven, sie stehen in jeder Beschreibung.
const POINT_256: &str = "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
const POINT_384: &str = "04aa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab73617de4a96262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5f";

fn bytes(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).ok()).collect()
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn import(out: &mut String, name: &str, kind: &[u8], parameters: &[u8], raw: &[u8], flags: u32) {
    // CERT_PUBLIC_KEY_INFO
    let info = [kind.as_ptr() as Word, parameters.len() as Word, parameters.as_ptr() as Word, raw.len() as Word, raw.as_ptr() as Word, 0];
    let mut key = 0;
    SetLastError(0);
    let result = CryptImportPublicKeyInfoEx2(1, info.as_ptr(), flags, 0, &mut key);
    if result == 0 {
        *out += &format!("{name} {flags:x}: 0 {:x}\n", GetLastError());
        return;
    }
    let (mut blob, mut size, mut called, mut length) = ([0u8; 600], 0, [0u16; 40], 0);
    let status = BCryptExportKey(key, 0, wide("PUBLICBLOB").as_ptr(), blob.as_mut_ptr(), 600, &mut size, 0);
    BCryptGetProperty(key, wide("AlgorithmName").as_ptr(), called.as_mut_ptr().cast(), 80, &mut length, 0);
    let called = String::from_utf16_lossy(&called[..called.iter().position(|&c| c == 0).unwrap_or(0)]);
    let blob = &blob[..size as usize];
    let head: String = blob[..8].iter().map(|byte| format!("{byte:02x}")).collect();
    *out += &format!("{name} {flags:x}: {result} {status} {size} {called} {head} {} {}\n", blob.ends_with(&raw[raw.len() - 40..raw.len() - 5]) || blob.ends_with(&raw[1..]),
        BCryptDestroyKey(key));
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    // Alles aus `bcrypt` gibt es auch in `ncrypt`, und es ist dasselbe.
    let [new, old, directory] = [c"bcrypt.dll", c"ncrypt.dll", c"wldap32.dll"].map(|name| LoadLibraryA(name.as_ptr().cast()));
    for name in [c"BCryptOpenAlgorithmProvider", c"BCryptCreateHash", c"BCryptHashData", c"BCryptFinishHash", c"BCryptDestroyHash", c"BCryptVerifySignature", c"BCryptGenRandom"] {
        let [one, two] = [new, old].map(|library| GetProcAddress(library, name.as_ptr().cast()));
        say!("{}: {}", name.to_str().unwrap_or(""), one != 0 && one == two);
    }
    for (name, number) in [(c"ldap_sslinit", 217), (c"ldap_set_option", 211), (c"ldap_simple_bind_s", 60), (c"ldap_bind_s", 45), (c"ldap_unbind_s", 46), (c"ldap_search_s", 50),
        (c"ldap_msgfree", 41), (c"ldap_err2string", 22), (c"ldap_first_entry", 26), (c"ldap_next_entry", 27), (c"ldap_first_attribute", 32), (c"ldap_next_attribute", 33),
        (c"ldap_get_dn", 30), (c"ldap_memfree", 200), (c"ldap_get_values_len", 35), (c"ldap_value_free_len", 79), (c"ber_free", 301)] {
        let [one, two] = [name.as_ptr().cast(), number as *const u8].map(|name| GetProcAddress(directory, name));
        say!("{} {number}: {}", name.to_str().unwrap_or(""), one != 0 && one == two);
    }
    say!("Dateien: {} {} {}", PathFileExistsA(c"C:\\Windows".as_ptr().cast()), PathFileExistsA(c"C:\\gibtsnicht".as_ptr().cast()), PathFileExistsA(null()));
    let mut count = 0;
    SetLastError(0);
    say!("Sprachen: {} {}", SetThreadPreferredUILanguages(8, null(), &mut count), GetLastError());
    say!("beides zugleich: {} {}", SetThreadPreferredUILanguages(12, wide("en-US\0").as_ptr(), &mut count), GetLastError());

    // Die Fassung von Windows, wie sie `NppShell.dll` nachliest. Die Nummer muss die sein, die auch die Aufrufe nennen.
    let mut version = [0u32; 69];
    version[0] = 276;
    RtlGetVersion(version.as_mut_ptr());
    // Danach fragt der Installer von WebView2. Es ist dieselbe Fassung, und fehlen darf jeder Zeiger.
    let (mut whole, mut family, mut form) = (0, 0, 9);
    RtlGetDeviceFamilyInfoEnum(&mut whole, &mut family, &mut form);
    let parts: [u16; 4] = core::array::from_fn(|at| (whole >> (48 - 16 * at)) as u16);
    say!("Gerät: {family} {form} {}", parts[..3].iter().zip(&version[1..4]).all(|(&one, &two)| u32::from(one) == two));
    family = 0;
    RtlGetDeviceFamilyInfoEnum(null_mut(), &mut family, null_mut());
    RtlGetDeviceFamilyInfoEnum(null_mut(), null_mut(), null_mut());
    say!("nur die Art: {family}");
    for name in ["CurrentBuildNumber", "CurrentBuild", "CurrentVersion", "CurrentType", "CurrentMajorVersionNumber", "CurrentMinorVersionNumber", "UBR", "DisplayVersion", "EditionID", "InstallationType",
        "ProductName", "SystemRoot"] {
        let (mut kind, mut data, mut size) = (0, [0u16; 100], 200);
        let status = RegGetValueW(0xffff_ffff_8000_0002, wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").as_ptr(), wide(name).as_ptr(), 0xffff, &mut kind, data.as_mut_ptr().cast(), &mut size);
        let text = String::from_utf16_lossy(&data[..(size as usize / 2).saturating_sub(1)]);
        let number = u32::from(data[0]) | u32::from(data[1]) << 16;
        say!("{name}: {status} {kind} {}", match name {
            "CurrentBuildNumber" | "CurrentBuild" => format!("{}", text == format!("{}", version[3])),
            "CurrentMajorVersionNumber" => format!("{}", number == version[1]),
            "CurrentMinorVersionNumber" => format!("{}", number == version[2]),
            "SystemRoot" => format!("{}", text.eq_ignore_ascii_case(r"C:\Windows")),
            "CurrentVersion" | "CurrentType" | "InstallationType" => text,
            _ => String::new(),
        });
    }

    // Kein echter Schlüssel, nur eine Zahl mit 1024 Bit
    let mut rsa = alloc::vec![0x30, 0x81, 0x89, 2, 0x81, 0x81, 0];
    rsa.extend([0xc1; 127]);
    rsa.extend([1, 2, 3, 1, 0, 1]);
    let (small, large) = (bytes(POINT_256), bytes(POINT_384));
    for flags in [0, 0x4000_0000, 0x8000_0000] {
        import(&mut out, "RSA", RSA, &[5, 0], &rsa, flags);
        import(&mut out, "P-256", CURVE, P256, &small, flags);
        import(&mut out, "P-384", CURVE, P384, &large, flags);
    }
    let mut wrong = small.clone();
    wrong[64] = 0;
    import(&mut out, "abgeschnitten", RSA, &[5, 0], &[0x30, 3, 2, 1], 0);
    import(&mut out, "zu kurz", CURVE, P256, &small[..64], 0);
    import(&mut out, "daneben", CURVE, P256, &wrong, 0);
    import(&mut out, "andere Kurve", CURVE, &[6, 5, 0x2b, 0x81, 4, 0, 0x99], &small, 0);
    import(&mut out, "unbekannt", b"1.2.3.4\0", &[], &rsa, 0);
    out
}
