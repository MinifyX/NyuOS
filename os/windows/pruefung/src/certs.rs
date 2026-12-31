// SPDX-License-Identifier: GPL-2.0-or-later
//! Zertifikate, unterschriebene Nachrichten und Programme über `crypt32` und `wintrust`.
//! Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben. Dort kennt nur niemand unser Stammzertifikat, siehe `verdict`.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptQueryObject(kind: u32, about: *const u8, contents: u32, formats: u32, flags: u32, encoding: *mut u32, content: *mut u32, format: *mut u32, store: *mut u64,
        message: *mut u64, context: *mut u64) -> i32;
    fn CryptMsgOpenToDecode(encoding: u32, flags: u32, kind: u32, crypt: u64, recipient: u64, stream: u64) -> u64;
    fn CryptMsgUpdate(message: u64, data: *const u8, size: u32, last: i32) -> i32;
    fn CryptMsgGetParam(message: u64, what: u32, index: u32, data: *mut u8, size: *mut u32) -> i32;
    fn CryptMsgControl(message: u64, flags: u32, what: u32, about: *const Word) -> i32;
    fn CryptMsgClose(message: u64) -> i32;
    fn CertOpenStore(provider: *const u8, encoding: u32, crypt: u64, flags: u32, about: *const u8) -> u64;
    fn CertCloseStore(store: u64, flags: u32) -> i32;
    fn CertEnumCertificatesInStore(store: u64, last: *const Context) -> u64;
    fn CertAddEncodedCertificateToStore(store: u64, encoding: u32, encoded: *const u8, size: u32, how: u32, result: *mut u64) -> i32;
    fn CertFindCertificateInStore(store: u64, encoding: u32, flags: u32, how: u32, about: *const u8, last: *const Context) -> u64;
    fn CertDeleteCertificateFromStore(context: *const Context) -> i32;
    fn CertCreateCertificateContext(encoding: u32, encoded: *const u8, size: u32) -> u64;
    fn CertDuplicateCertificateContext(context: *const Context) -> u64;
    fn CertFreeCertificateContext(context: *const Context) -> i32;
    fn CertGetCertificateContextProperty(context: *const Context, what: u32, data: *mut u8, size: *mut u32) -> i32;
    fn CertGetEnhancedKeyUsage(context: *const Context, flags: u32, usage: *mut u8, size: *mut u32) -> i32;
    fn CertGetNameStringW(context: *const Context, kind: u32, flags: u32, about: *const u8, target: *mut u16, room: u32) -> u32;
    fn CertGetNameStringA(context: *const Context, kind: u32, flags: u32, about: *const u8, target: *mut u8, room: u32) -> u32;
    fn CertNameToStrW(encoding: u32, name: *const Word, kind: u32, target: *mut u16, room: u32) -> u32;
    fn CertGetCertificateChain(engine: u64, context: *const Context, time: *const [u32; 2], more: u64, wishes: *const Word, flags: u32, reserved: u64, result: *mut u64) -> i32;
    fn CertFreeCertificateChain(chain: u64);
    fn CertVerifyCertificateChainPolicy(policy: *const u8, chain: u64, wishes: *const Word, status: *mut u32) -> i32;
    fn CryptBinaryToStringW(bytes: *const u8, count: u32, flags: u32, target: *mut u16, size: *mut u32) -> i32;
    fn CryptStringToBinaryA(text: *const u8, count: u32, flags: u32, target: *mut u8, size: *mut u32, skip: *mut u32, how: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "wintrust", kind = "raw-dylib")]
extern "system" {
    fn WinVerifyTrust(window: u64, action: *const [u8; 16], data: *mut Trust) -> i32;
    fn WTHelperProvDataFromStateData(state: u64) -> u64;
    fn WTHelperGetProvSignerFromChain(provider: u64, index: u32, is_counter: i32, counter: u32) -> u64;
    fn WTHelperGetProvCertFromChain(signer: u64, index: u32) -> u64;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, data: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CloseHandle(handle: u64) -> i32;
}
/// CERT_CONTEXT
#[repr(C)]
struct Context {
    encoding: u32,
    encoded: Word,
    size: u32,
    info: Word,
    store: Word,
}
/// WINTRUST_DATA
#[repr(C)]
#[derive(Default)]
struct Trust {
    size: u32,
    policy: Word,
    subject: Word,
    dialogs: u32,
    revocation: u32,
    choice: u32,
    file: Word,
    action: u32,
    state: Word,
    link: Word,
    flags: u32,
    place: u32,
    settings: Word,
}
const W: usize = size_of::<Word>();
const BOTH: u32 = 0x1_0001;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|&c| c == 0).next().unwrap_or(&[]))
}
/// Null oder der Fehler
unsafe fn error(result: i32) -> u32 {
    if result != 0 { 0 } else { GetLastError() }
}
/// `pruef/programme.bin` und eine Kette aus `pruef/ketten.bin`
fn programs() -> Vec<&'static [u8]> {
    let (mut rest, mut all) = (&include_bytes!("../../../zert/pruef/programme.bin")[..], Vec::new());
    while let Some((length, after)) = rest.split_first_chunk() {
        let (one, after) = after.split_at(u32::from_le_bytes(*length) as usize);
        all.push(one);
        rest = after;
    }
    all
}
fn chain(name: &str) -> Vec<&'static [u8]> {
    let mut rest = &include_bytes!("../../../zert/pruef/ketten.bin")[..];
    let mut take = |count: usize| {
        let (now, later) = rest.split_at(count);
        rest = later;
        now
    };
    loop {
        let length = take(1)[0];
        let is_it = take(length.into()) == name.as_bytes();
        let count = take(1)[0];
        let all = (0..count).map(|_| {
            let length = u32::from_le_bytes(take(4).try_into().unwrap());
            take(length as usize)
        }).collect();
        if is_it {
            return all;
        }
    }
}
unsafe fn put(name: &str, bytes: &[u8]) -> Vec<u16> {
    let mut folder = [0; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let path = [&folder[..length], &wide(name)].concat();
    let file = CreateFileW(path.as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    let mut count = 0;
    assert!(WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut count, 0) != 0 && CloseHandle(file) != 0);
    path
}

const VERIFY_FILE: [u8; 16] = [0x6b, 0xc5, 0xaa, 0, 0x44, 0xcd, 0xd0, 0x11, 0x8c, 0xc2, 0, 0xc0, 0x4f, 0xc2, 0x95, 0xee];
/// Gilt dort, wo unser Stammzertifikat nicht bekannt ist, dasselbe?
fn verdict(result: i32) -> String {
    if result == 0 || result as u32 == 0x800b_010a { "passt".into() } else { format!("{:x}", result as u32) }
}
/// Ergebnis und, wie viele Zertifikate bis nach oben führen
pub unsafe fn trust(path: &[u16]) -> (i32, u32, String) {
    trust_with(path, 0, 0)
}
unsafe fn trust_with(path: &[u16], revocation: u32, flags: u32) -> (i32, u32, String) {
    let file: [Word; 4] = [4 * W as Word, path.as_ptr() as Word, 0, 0];
    let mut data = Trust { size: size_of::<Trust>() as u32, dialogs: 2, revocation, flags, choice: 1, file: file.as_ptr() as Word, action: 1, ..Default::default() };
    let result = WinVerifyTrust(u64::MAX, &VERIFY_FILE, &mut data);
    let provider = WTHelperProvDataFromStateData(data.state as u64);
    let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    let (mut count, mut name) = (0, String::from("niemand"));
    if signer != 0 {
        // CRYPT_PROVIDER_SGNR und CRYPT_PROVIDER_CERT: Zahl der Zertifikate, dann das erste
        count = (signer as *const u8).add(12).cast::<u32>().read();
        let own = (WTHelperGetProvCertFromChain(signer, 0) as *const Word).add(1).read() as *const Context;
        let mut target = [0; 100];
        CertGetNameStringW(own, 4, 0, null(), target.as_mut_ptr(), 100);
        name = text(&target);
        assert!(WTHelperGetProvCertFromChain(signer, count) == 0 && WTHelperGetProvSignerFromChain(provider, 1, 0, 0) == 0);
    }
    data.action = 2;
    assert!(data.state != 0 && WinVerifyTrust(u64::MAX, &VERIFY_FILE, &mut data) == 0 && data.state == 0);
    (result, count, name)
}

pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        files(&mut out);
        chains(&mut out);
        makers(&mut out);
        texts(&mut out);
    }
    out
}
/// Regel 7: Endet eine Kette bei Microsoft? Edge prüft damit, was es herunterlädt.
unsafe fn makers(out: &mut String) {
    let other = chain("gut")[0];
    let list: [(&str, &[u8]); 3] = [("2010", include_bytes!("../../../zert/listen/microsoft-2010.der")), ("2011", include_bytes!("../../../zert/listen/microsoft-2011.der")), ("andere", other)];
    for (name, raw) in list {
        let own = CertCreateCertificateContext(1, raw.as_ptr(), raw.len() as u32) as *const Context;
        let mut wishes = [0 as Word; 12];
        wishes[0] = 4 * size_of::<Word>() as Word;
        let mut chain = 0;
        assert!(CertGetCertificateChain(0, own, null(), 0, wishes.as_ptr(), 4, 0, &mut chain) != 0 && chain != 0);
        *out += &format!("Microsoft {name}:");
        for flags in [0, 0x1_0000, 0x2_0000, 0x3_0000] {
            let (mut wishes, mut status) = ([0u64; 2], [0x77u32; 6]);
            let start: *mut u32 = wishes.as_mut_ptr().cast();
            start.write(if size_of::<Word>() == 8 { 16 } else { 12 });
            start.add(1).write(flags);
            status[0] = 24;
            let known = CertVerifyCertificateChainPolicy(7 as *const u8, chain, wishes.as_ptr().cast(), status.as_mut_ptr());
            *out += &format!(" {known}/{:x}/{}/{}", status[1], status[2] as i32, status[3] as i32);
        }
        *out += "\n";
        CertFreeCertificateChain(chain);
        CertFreeCertificateContext(own);
    }
}
unsafe fn files(out: &mut String) {
    let all = programs();
    let mut changed = all[1].to_vec();
    changed[600] ^= 1;
    let mut plain = all[1][..1024].to_vec();
    plain[64 + 24 + 112 + 32..][..8].fill(0);
    let list: [(&str, &[u8]); 6] = [("RSA", all[1]), ("EC", all[2]), ("verändert", &changed), ("ohne", &plain), ("Text", b"Hallo, ich bin nur Text."), ("leer", b"")];
    for (name, bytes) in list {
        let path = put("nyuos-zert.bin", bytes);
        let (result, _, who) = trust(&path);
        *out += &format!("{name}: {} von {who}\n", verdict(result));
        query(out, &path);
        DeleteFileW(path.as_ptr());
    }
    packages(out);
    let (result, count, who) = trust(&wide(r"C:\gibt\es\nicht.exe"));
    *out += &format!("fehlt: {} {count} von {who}\n", verdict(result));
}
/// Mitten in `Logo.png`, das liegt ungepackt im Paket.
const CONTENT: usize = 1200;
/// Pakete gelten nur mit ihrer Endung. Jedes Byte vor der Unterschrift zählt.
unsafe fn packages(out: &mut String) {
    let good = &include_bytes!("../../../paket/pruef/gut.msix")[..];
    let mut changed = good.to_vec();
    changed[CONTENT] ^= 1;
    let list: [(&str, &[u8]); 7] = [("gut.msix", good), ("GUT.AppX", good), ("gut.zip", good), ("anders.msix", &changed), ("ohne.msix", include_bytes!("../../../paket/pruef/ohne.msix")),
        ("bund.msixbundle", include_bytes!("../../../paket/pruef/bund.msixbundle")), ("text.msix", b"Hallo, ich bin nur Text.")];
    for (name, bytes) in list {
        let path = put(name, bytes);
        let (result, _, who) = trust(&path);
        *out += &format!("{name}: {} von {who}\n", verdict(result));
        if !matches!(name, "GUT.AppX" | "anders.msix" | "bund.msixbundle") {
            query(out, &path);
        }
        DeleteFileW(path.as_ptr());
    }
}
unsafe fn query(out: &mut String, path: &[u16]) {
    let (mut kinds, mut store, mut message, mut context) = ([0; 3], 0, 0, 0);
    let [encoding, content, format] = &mut kinds;
    let result = CryptQueryObject(1, path.as_ptr().cast(), 1 << 10, 2, 0, encoding, content, format, &mut store, &mut message, &mut context);
    *out += &format!("  Datei {:x} {kinds:x?} {} {} {}\n", error(result), store != 0, message != 0, context != 0);
    if result == 0 {
        return;
    }
    *out += "  Nachricht";
    for what in [1, 2, 4, 5, 8, 11, 12, 13, 22, 28, 29, 30, 99] {
        let mut size = 0;
        SetLastError(0);
        let result = CryptMsgGetParam(message, what, 0, null_mut(), &mut size);
        *out += &format!(" {what}:");
        if result == 0 {
            *out += &format!("{:x}", GetLastError());
            continue;
        }
        let mut data = alloc::vec![0; size as usize];
        assert!(CryptMsgGetParam(message, what, 0, data.as_mut_ptr(), &mut size) != 0);
        *out += &match what {
            // Hier stehen Zeiger mit drin, und deren Reihenfolge ist Geschmackssache.
            8 => String::from("da"),
            _ if size <= 32 => hex(&data),
            _ => format!("{size}"),
        };
    }
    let mut size = 1;
    let result = CryptMsgGetParam(message, 5, 0, [0u8; 4].as_mut_ptr(), &mut size);
    *out += &format!("\n  zu klein {:x} {size}", error(result));
    let result = CryptMsgGetParam(message, 6, 1, null_mut(), &mut size);
    *out += &format!(", der zweite {:x}\n", error(result));
    // CMSG_SIGNER_INFO
    let mut size = 0;
    CryptMsgGetParam(message, 6, 0, null_mut(), &mut size);
    let mut info = alloc::vec![0u64; size.div_ceil(8) as usize];
    assert!(CryptMsgGetParam(message, 6, 0, info.as_mut_ptr().cast(), &mut size) != 0);
    let info: *const Word = info.as_ptr().cast();
    let bytes = |at: usize| blob(info.add(at));
    let oid = |place: *const Word| String::from_utf8_lossy(narrow_text(place.read() as *const u8)).into_owned();
    *out += &format!("  Unterzeichner {} Nummer {} {} {} {}\n", info.cast::<u32>().read(), hex(bytes(3)), oid(info.add(5)), oid(info.add(8)), bytes(11).len());
    let list = info.add(14).read() as *const Word;
    for n in 0..info.add(13).cast::<u32>().read() as usize {
        let one = list.add(3 * n);
        *out += &format!("    {} {} {}\n", oid(one), one.add(1).cast::<u32>().read(), hex(blob(one.add(2).read() as *const Word)));
    }
    // CERT_INFO mit Nummer und Aussteller, mehr braucht die Suche nicht.
    let mut wanted = [0u64 as Word; 32];
    (wanted[1], wanted[2], wanted[6], wanted[7]) = (info.add(3).read(), info.add(4).read(), info.add(1).read(), info.add(2).read());
    let own = CertFindCertificateInStore(store, BOTH, 0, 11 << 16, wanted.as_ptr().cast(), null()) as *const Context;
    *out += &format!("  Unterschrift {:x}", error(CryptMsgControl(message, 0, 1, (*own).info as *const Word)));
    certificate(out, own);
    let next = CertFindCertificateInStore(store, BOTH, 0, 11 << 16, wanted.as_ptr().cast(), own);
    *out += &format!("  weiter {} {:x}\n  Suche", next != 0, GetLastError());
    let who = |name: &str| wide(name);
    for (how, about) in [(0u32, Vec::new()), (0x8_0007, who("beispiel")), (0x8_0007, who("MITTE")), (0x8_0004, who("mitte")), (0x8_0007, who("gibtsnicht")), (0x8_0007, Vec::new())] {
        let (mut last, mut count) = (null(), 0);
        loop {
            last = CertFindCertificateInStore(store, BOTH, 0, how, if about.is_empty() { null() } else { about.as_ptr().cast() }, last) as *const Context;
            if last.is_null() {
                break;
            }
            count += 1;
        }
        *out += &format!(" {count}");
    }
    *out += "\n";
    assert!(CryptMsgClose(message) != 0 && CertCloseStore(store, 0) != 0);
}
pub unsafe fn blob<'a>(place: *const Word) -> &'a [u8] {
    match place.add(1).read() {
        0 => &[],
        start => core::slice::from_raw_parts(start as *const u8, place.cast::<u32>().read() as usize),
    }
}
pub unsafe fn narrow_text<'a>(text: *const u8) -> &'a [u8] {
    let length = (0..).find(|&n| text.add(n).read() == 0).unwrap();
    core::slice::from_raw_parts(text, length)
}
unsafe fn certificate(out: &mut String, own: *const Context) {
    let info = (*own).info as *const Word;
    let oid = |place: *const Word| String::from_utf8_lossy(narrow_text(place.read() as *const u8)).into_owned();
    let times = info.add(8).cast::<[u32; 4]>().read_unaligned();
    let later = info.cast::<u8>().add(8 * W + 16).cast::<Word>();
    *out += &format!("\n  Zertifikat {} {} Fassung {} Nummer {} {} {times:x?} {} {} {} {}\n", (*own).encoding, (*own).size, info.cast::<u32>().read(), hex(blob(info.add(1))),
        oid(info.add(3)), blob(later).len(), oid(later.add(2)), hex(blob(later.add(3))), blob(later.add(5)).len());
    let list = later.add(15).read() as *const Word;
    for n in 0..later.add(14).cast::<u32>().read() as usize {
        *out += &format!("    {} {} {}\n", oid(list.add(4 * n)), list.add(4 * n + 1).cast::<u32>().read(), hex(blob(list.add(4 * n + 2))));
    }
    for what in [3, 4, 5, 107, 15, 24, 25, 20, 28, 29, 2, 11] {
        let (mut data, mut size) = ([0; 100], 100);
        SetLastError(0);
        let result = CertGetCertificateContextProperty(own, what, data.as_mut_ptr(), &mut size);
        *out += &format!("    {what}: {:x} {}\n", error(result), hex(&data[..size as usize]));
    }
    let (mut usage, mut size) = ([0u64; 40], 320);
    let result = CertGetEnhancedKeyUsage(own, 0, usage.as_mut_ptr().cast(), &mut size);
    let list: *const Word = usage.as_ptr().cast();
    let count = list.cast::<u32>().read();
    *out += &format!("    Zwecke {result} {count}");
    if count > 0 {
        *out += &format!(" {}", oid(list.add(1).read() as *const Word));
    }
    *out += "\n";
    let x500 = 3u32;
    let organization = c"2.5.4.10";
    let mut target = [0; 300];
    for (kind, about) in [(1, null()), (2, (&raw const x500).cast()), (3, organization.as_ptr().cast()), (4, null()), (5, null()), (6, null()), (7, null()), (8, null())] {
        for flags in 0..2 {
            let count = CertGetNameStringW(own, kind, flags, about, target.as_mut_ptr(), 300);
            *out += &format!("    Name {kind}/{flags}: {count} {}\n", text(&target));
        }
    }
    let mut short = [1; 3];
    let count = CertGetNameStringW(own, 3, 0, organization.as_ptr().cast(), target.as_mut_ptr(), 4);
    let small = CertGetNameStringA(own, 3, 0, organization.as_ptr().cast(), short.as_mut_ptr(), 3);
    *out += &format!("    gekürzt {count} {}, {small} {}\n", text(&target), short[0]);
    for kind in [1, 2, 3, 0x200_0001, 0x800_0003, 0x4000_0003, 0x1000_0003] {
        let count = CertNameToStrW(1, later, kind, target.as_mut_ptr(), 300);
        *out += &format!("    Text {kind:x}: {count} {}\n", text(&target).replace("\r\n", "|"));
    }
}

unsafe fn chains(out: &mut String) {
    // 1. Juli 2026
    let time = (1_782_864_000u64 + 11_644_473_600) * 10_000_000;
    let time = [time as u32, (time >> 32) as u32];
    for name in ["gut", "fremder", "selbst", "rsa", "abgelaufen", "zu-frueh", "client", "kein-aussteller", "zu-tief", "luecke", "ohne-namen", "p384"] {
        let all = chain(name);
        let store = CertOpenStore(2 as *const u8, 0, 0, 0, null());
        for raw in all.iter().chain(&chain("wurzeln")).filter(|_| name != "luecke") {
            assert!(CertAddEncodedCertificateToStore(store, 1, raw.as_ptr(), raw.len() as u32, 3, null_mut()) != 0);
        }
        let own = CertCreateCertificateContext(1, all[0].as_ptr(), all[0].len() as u32) as *const Context;
        *out += &format!("{name}:");
        let usage = c"1.3.6.1.5.5.7.3.1".as_ptr() as Word;
        // CERT_CHAIN_PARA
        let mut wishes = [0u64 as Word; 12];
        (wishes[0], wishes[2], wishes[3]) = (4 * W as Word, 1, &raw const usage as Word);
        let mut chain = 0;
        // Nur, was schon da ist: Das Netz bleibt aus dem Spiel.
        assert!(CertGetCertificateChain(0, own, &time, store, wishes.as_ptr(), 4, 0, &mut chain) != 0 && chain != 0);
        let status = (chain as *const u32).add(1).read();
        let list = ((chain as *const u8).add(16).cast::<Word>().read() as *const Word).read() as *const u32;
        *out += &format!(" {status:x} {} Glieder", list.add(3).read());
        for (policy, host, ignore) in [(1u64, "", 0u32), (1, "", 0x10), (1, "", 0x17), (4, "www.example.test", 0x100), (4, "a.stern.test", 0x100), (4, "boese.test", 0x100),
            (4, "boese.test", 0x1100), (4, "www.example.test", 0x2300)] {
            let host = wide(host);
            // HTTPSPolicyCallbackData, CERT_CHAIN_POLICY_PARA und CERT_CHAIN_POLICY_STATUS
            let mut https = [0u32; 6];
            (https[0], https[1], https[2]) = (if W == 8 { 24 } else { 16 }, 2, ignore);
            https.as_mut_ptr().add(if W == 8 { 4 } else { 3 }).cast::<Word>().write_unaligned(host.as_ptr() as Word);
            let mut wishes = [0u64; 2];
            let start: *mut u32 = wishes.as_mut_ptr().cast();
            start.write(if W == 8 { 16 } else { 12 });
            start.add(1).write(if policy == 1 { ignore } else { 0 });
            start.add(2).cast::<Word>().write(if policy == 1 { 0 } else { https.as_ptr() as Word });
            let mut status = [0u32; 6];
            status[0] = 24;
            assert!(CertVerifyCertificateChainPolicy(policy as *const u8, chain, wishes.as_ptr().cast(), status.as_mut_ptr()) != 0);
            *out += &format!(" {:x}", status[1]);
        }
        *out += "\n";
        CertFreeCertificateChain(chain);
        assert!(CertFreeCertificateContext(own) != 0 && CertCloseStore(store, 0) != 0);
    }
    // Ein Speicher überlebt, solange jemand etwas daraus hat, und dasselbe Zertifikat kommt nur auf Wunsch zweimal hinein.
    let store = CertOpenStore(c"Memory".as_ptr().cast(), 0, 0, 0, null());
    let raw = chain("gut")[0];
    let add = |how| error(CertAddEncodedCertificateToStore(store, 1, raw.as_ptr(), raw.len() as u32, how, null_mut()));
    *out += &format!("Speicher {:x} {:x} {:x} {:x} {:x}", add(1), add(1), add(2), add(3), add(4));
    *out += &format!(" {:x}", error(CertAddEncodedCertificateToStore(store, 1, raw.as_ptr(), 20, 1, null_mut())));
    let count = || {
        let (mut last, mut count) = (null(), 0);
        while { last = CertEnumCertificatesInStore(store, last) as *const Context; !last.is_null() } {
            count += 1;
        }
        count
    };
    *out += &format!(" {}", count());
    let one = CertEnumCertificatesInStore(store, null()) as *const Context;
    let same = CertDuplicateCertificateContext(one);
    *out += &format!(" {} {}", same == one as u64, (*one).store as u64 == store);
    CertDeleteCertificateFromStore(one);
    *out += &format!(" {}", count());
    CertCloseStore(store, 0);
    *out += &format!(" {}\n", (*(same as *const Context)).size as usize == raw.len());
    CertFreeCertificateContext(same as *const Context);
    let broken = CertCreateCertificateContext(1, raw.as_ptr().add(1), 30);
    *out += &format!("kaputt {broken} {:x}\n", GetLastError());
    // Eine Nachricht in zwei Stücken
    let table = programs()[1];
    let message = &table[1024 + 8..];
    let handle = CryptMsgOpenToDecode(BOTH, 0, 0, 0, 0, 0);
    let mut size = 4;
    *out += &format!("Stücke {:x}", error(CryptMsgUpdate(handle, message.as_ptr(), 100, 0)));
    *out += &format!(" {:x}", error(CryptMsgUpdate(handle, message.as_ptr().add(100), message.len() as u32 - 100, 1)));
    let mut number = 0u32;
    *out += &format!(" {:x} {number}", error(CryptMsgGetParam(handle, 5, 0, (&raw mut number).cast(), &mut size)));
    *out += &format!(" {number} {:x}\n", error(CryptMsgUpdate(handle, message.as_ptr(), 1, 1)));
    CryptMsgClose(handle);
    let handle = CryptMsgOpenToDecode(BOTH, 0, 0, 0, 0, 0);
    let length = u32::from_le_bytes(*table[1024..].first_chunk().unwrap()) - 8;
    *out += &format!("am Stück {:x}", error(CryptMsgUpdate(handle, message.as_ptr(), length, 1)));
    *out += &format!(" {:x} {number}", error(CryptMsgGetParam(handle, 5, 0, (&raw mut number).cast(), &mut size)));
    *out += &format!(" {number} {:x}\n", error(CryptMsgUpdate(handle, message.as_ptr(), length, 1)));
    CryptMsgClose(handle);
}

unsafe fn texts(out: &mut String) {
    let long: Vec<u8> = (0..70).map(|n| (n * 37 + 250) as u8).collect();
    for flags in [0, 1, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 0x4000_0001, 0x8000_0001, 0x4000_0004, 0x4000_000c, 0x8000_0000, 0x8000_0005, 0x4000_000a, 0x8000_0004] {
        for bytes in [&long[..20], &long, &long[..1], &long[..48], &long[..9]] {
            let mut size = 0;
            let result = CryptBinaryToStringW(bytes.as_ptr(), bytes.len() as u32, flags, null_mut(), &mut size);
            let mut target = alloc::vec![0; size as usize];
            let needed = size;
            let second = CryptBinaryToStringW(bytes.as_ptr(), bytes.len() as u32, flags, target.as_mut_ptr(), &mut size);
            *out += &format!("{flags:x}/{} {result} {needed} {second} {size} {:?}\n", bytes.len(), text(&target));
        }
    }
    let mut size = 5;
    let small = CryptBinaryToStringW(long.as_ptr(), 20, 1, [0; 5].as_mut_ptr(), &mut size);
    *out += &format!("klein {:x} {size}, nichts", error(small));
    *out += &format!(" {:x}\n", error(CryptBinaryToStringW(long.as_ptr(), 0, 1, null_mut(), &mut size)));
    for text in ["AAEC", "AAEC\r\n", "AAE", "AAE=", "AA==", "AA=", "AA", "A AE C", "AAEC!", "-----BEGIN X-----\r\nAAEC\r\n-----END X-----\r\n", "-----BEGIN X-----\nAAEC\n-----END X-----",
        "davor -----BEGIN X-----\nAAEC\n-----END X----- danach", "-----BEGIN X-----\nAAEC\n", "00 01 ff", "0001ff", "00 01 f", "zz", "0000\t00 01 ff", "  AAEC  ", "AAEC==", "AAE=AAEC", "_-_-",
        "0000\t48 49 4a 4b                                        HIJK\r\n0010\t48 49                                              HI\r\n", "48 49 4a  4b\r\n4c", "48  xy", "4849 4a", "0x48", "48 49 xy", "48,49", "0000-48", "0000\t48\n48", "0000\t48\n0001\t49", "48\n\n49", "0000\t48 4", "48 xy", "48 x",
        "0000\t48 49                                              HI\r\n", "\n48", ""] {
        let bytes = [text.as_bytes(), &[0]].concat();
        *out += &format!("{text:?}:");
        for flags in [0, 1, 3, 4, 5, 6, 8, 10, 11, 12, 13] {
            let (mut target, mut size, mut skip, mut how) = ([0; 200], 200, 0, 0);
            let result = CryptStringToBinaryA(bytes.as_ptr(), 0, flags, target.as_mut_ptr(), &mut size, &mut skip, &mut how);
            *out += &if result == 0 { format!(" {flags}!{:x}", GetLastError()) } else { format!(" {flags}={}/{skip}/{how}", hex(&target[..size as usize])) };
        }
        *out += "\n";
    }
}
/// Alle Stücke aus `widerruf.py` mit ihren Namen
fn pieces() -> Vec<(&'static [u8], &'static [u8])> {
    let mut rest = &include_bytes!("../../../zert/pruef/widerruf.bin")[..];
    let mut all = Vec::new();
    while !rest.is_empty() {
        let (name, after) = rest[1..].split_at(rest[0].into());
        let (length, after) = after.split_first_chunk().unwrap();
        let (piece, after) = after.split_at(u32::from_le_bytes(*length) as usize);
        all.push((name, piece));
        rest = after;
    }
    all
}
/// Wer nur wissen will, was schon da ist: Eine Liste nennt alle Zertifikate des Ausstellers, auch die, nach denen noch niemand gefragt hat. Daran
/// scheiterte der Aktualisierer von Edge. Muss vor allem anderen laufen, danach ist zu viel bekannt.
pub unsafe fn known() {
    const REVOKED: u32 = 4;
    const OFFLINE: u32 = 0x100_0040;
    const WHOLE: u32 = 0x2000_0000;
    const ONLY_KNOWN: u32 = 0x8000_0000;
    let all = pieces();
    let piece = |wanted: &str| all.iter().find(|one| one.0 == wanted.as_bytes()).unwrap().1;
    let store = CertOpenStore(2 as *const u8, 0, 0, 0, null());
    let raw = piece("mitte.der");
    assert!(CertAddEncodedCertificateToStore(store, 1, raw.as_ptr(), raw.len() as u32, 3, null_mut()) != 0);
    for (name, flags, wanted) in [("gesperrt", ONLY_KNOWN, OFFLINE), ("gut", 0, 0), ("gesperrt", ONLY_KNOWN, REVOKED)] {
        let raw = piece(&format!("{name}.der"));
        let context = CertCreateCertificateContext(1, raw.as_ptr(), raw.len() as u32) as *const Context;
        let mut wishes = [0u64 as Word; 12];
        wishes[0] = 4 * W as Word;
        let mut chain = 0;
        assert!(CertGetCertificateChain(0, context, null(), store, wishes.as_ptr(), WHOLE | flags, 0, &mut chain) != 0 && chain != 0);
        let status = (chain as *const u32).add(1).read();
        assert!(status == wanted, "{name} {flags:x}: {status:x} statt {wanted:x}");
        CertFreeCertificateChain(chain);
        CertFreeCertificateContext(context);
    }
    CertCloseStore(store, 0);
}

/// Nur in NyuOS: Hier gehört unser Stammzertifikat zu denen, die gelten.
/// Zurückgezogene Zertifikate, mit den Servern in gegennetz.py
pub unsafe fn outside() {
    let all = pieces();
    let piece = |wanted: &str| all.iter().find(|one| one.0 == wanted.as_bytes()).unwrap().1;
    const REVOKED: u32 = 4;
    const UNNAMED: u32 = 0x40;
    const OFFLINE: u32 = 0x100_0040;
    // Nur das eigene, der ganze Weg, alles ohne die Wurzel, und ohne zu fragen
    const KINDS: [u32; 4] = [0x1000_0000, 0x2000_0000, 0x4000_0000, 0];
    for (name, middle, own, whole, fault) in [("gut", "mitte", 0, 0, 0), ("gesperrt", "mitte", REVOKED, REVOKED, 0x8009_2010u32), ("fehlt", "mitte", OFFLINE, OFFLINE, 0x8009_2013),
        ("ohne", "mitte", UNNAMED, UNNAMED, 0x8009_2012), ("gefragt-gut", "mitte", 0, 0, 0), ("unter-tot", "tote-mitte", UNNAMED, UNNAMED | REVOKED, 0x8009_2010)] {
        let store = CertOpenStore(2 as *const u8, 0, 0, 0, null());
        let raw = piece(&format!("{middle}.der"));
        assert!(CertAddEncodedCertificateToStore(store, 1, raw.as_ptr(), raw.len() as u32, 3, null_mut()) != 0);
        let raw = piece(&format!("{name}.der"));
        let context = CertCreateCertificateContext(1, raw.as_ptr(), raw.len() as u32) as *const Context;
        let mut wishes = [0u64 as Word; 12];
        wishes[0] = 4 * W as Word;
        for (flags, wanted) in KINDS.into_iter().zip([own, whole, whole, 0]) {
            let mut chain = 0;
            assert!(CertGetCertificateChain(0, context, null(), store, wishes.as_ptr(), flags, 0, &mut chain) != 0 && chain != 0);
            let status = (chain as *const u32).add(1).read();
            assert!(status == wanted, "{name} {flags:x}: {status:x} statt {wanted:x}");
            if flags == KINDS[2] {
                let policy: [u32; 4] = [if W == 8 { 16 } else { 12 }, 0, 0, 0];
                let mut result = [24, 0, 0, 0, 0, 0u32];
                assert!(CertVerifyCertificateChainPolicy(1 as *const u8, chain, policy.as_ptr().cast(), result.as_mut_ptr()) != 0 && result[1] == fault, "{name}: {:x}", result[1]);
            }
            CertFreeCertificateChain(chain);
        }
        assert!(CertFreeCertificateContext(context) != 0 && CertCloseStore(store, 0) != 0);
    }
    // Programme: nicht gefragt, der ganze Weg, abgewählt. Was vor dem Verlust des Schlüssels unterschrieben wurde, gilt weiter.
    for (name, wanted) in [("gut", 0), ("gesperrt", 0x800b_010c), ("vorher", 0), ("nachher", 0x800b_010c)] {
        let path = put("nyuos-widerruf.bin", piece(&format!("{name}.exe")));
        let found = [(0, 0), (1, 0), (0, 0x20), (1, 0x10)].map(|(whole, flags)| trust_with(&path, whole, flags).0 as u32);
        DeleteFileW(path.as_ptr());
        assert!(found == [0, wanted, wanted, 0], "{name}: {found:x?}");
    }
    crate::say!("Zurückgezogen: OK");
}
pub fn here() {
    let all = programs();
    for (number, wanted) in [(1, 0), (2, 0), (3, 0x800b_0110), (4, 0x800b_0110), (5, 0), (6, 0x800b_0101)] {
        let (result, count, _) = unsafe {
            let path = put("nyuos-zert.bin", all[number]);
            let found = trust(&path);
            DeleteFileW(path.as_ptr());
            found
        };
        assert!(result as u32 == wanted && count == 3, "Programm {number}: {result:x}, {count} Zertifikate");
    }
}
