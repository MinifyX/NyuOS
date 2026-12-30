// SPDX-License-Identifier: GPL-2.0-or-later
//! Verschlüsselte Verbindungen über SSPI, soweit es ohne Server geht. Den Handschlag prüft `net::web`.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null as none;
use nt::Word;

#[bridge::import]
#[link(name = "secur32", kind = "raw-dylib")]
extern "system" {
    pub fn AcquireCredentialsHandleW(user: *const u16, name: *const u16, side: u32, logon: u64, data: *const u8, get_key: u64, argument: u64, handle: *mut [Word; 2],
        expiry: *mut [u32; 2]) -> u32;
    pub fn FreeCredentialsHandle(handle: *const [Word; 2]) -> u32;
    pub fn InitializeSecurityContextW(credentials: *const [Word; 2], old: *const [Word; 2], host: *const u16, wishes: u32, reserved: u32, layout: u32, input: *const Buffers,
        reserved2: u32, new: *mut [Word; 2], output: *const Buffers, attributes: *mut u32, expiry: *mut [u32; 2]) -> u32;
    pub fn DeleteSecurityContext(context: *const [Word; 2]) -> u32;
    pub fn QueryContextAttributesW(context: *const [Word; 2], what: u32, target: *mut u8) -> u32;
    pub fn EncryptMessage(context: *const [Word; 2], quality: u32, message: *const Buffers, number: u32) -> u32;
    pub fn DecryptMessage(context: *const [Word; 2], message: *const Buffers, number: u32, quality: *mut u32) -> u32;
    pub fn FreeContextBuffer(place: *mut u8) -> u32;
    fn QuerySecurityPackageInfoW(name: *const u16, info: *mut Word) -> u32;
    fn InitSecurityInterfaceW() -> u64;
    fn InitSecurityInterfaceA() -> u64;
    fn ApplyControlToken(context: *const [Word; 2], input: *const Buffers) -> u32;
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Buffer {
    pub size: u32,
    pub kind: u32,
    pub data: Word,
}
#[repr(C)]
pub struct Buffers {
    version: u32,
    count: u32,
    list: Word,
}
impl Buffers {
    pub fn of(list: &mut [Buffer]) -> Self {
        Buffers { version: 0, count: list.len() as u32, list: list.as_mut_ptr() as usize as Word }
    }
}
/// SCHANNEL_CRED
#[repr(C)]
#[derive(Default)]
struct Old {
    version: u32,
    count: u32,
    lists: [Word; 2],
    mappers: u32,
    mapper_list: Word,
    ciphers: u32,
    cipher_list: Word,
    versions: u32,
    strengths: [u32; 2],
    lasts: u32,
    flags: u32,
    format: u32,
}
/// SCH_CREDENTIALS
#[repr(C)]
#[derive(Default)]
struct New {
    version: u32,
    format: u32,
    count: u32,
    lists: [Word; 2],
    mappers: u32,
    mapper_list: Word,
    lasts: u32,
    flags: u32,
    parameters: u32,
    parameter_list: Word,
}
/// TLS_PARAMETERS
#[repr(C)]
#[derive(Default)]
struct Parameters {
    protocols: u32,
    protocol_list: Word,
    disabled: u32,
    rules: u32,
    rule_list: Word,
    flags: u32,
}
const PROVIDER: &str = "Microsoft Unified Security Protocol Provider";
/// Ein Ausweis mit diesen Fassungen von TLS. Nur die neue Form kann 1.3.
pub unsafe fn credentials(versions: u32, flags: u32, new: bool) -> (u32, [Word; 2]) {
    let (mut handle, mut expiry) = ([0; 2], [0; 2]);
    let (old, mut parameters) = (Old { version: 4, versions, flags, ..Old::default() }, Parameters { disabled: !versions, ..Parameters::default() });
    let fresh = New { version: 5, flags, parameters: 1, parameter_list: &raw mut parameters as usize as Word, ..New::default() };
    let data = if new { (&raw const fresh).cast() } else { (&raw const old).cast() };
    let code = AcquireCredentialsHandleW(core::ptr::null(), wide(PROVIDER).as_ptr(), 2, 0, data, 0, 0, &mut handle, &mut expiry);
    (code, handle)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    for name in [PROVIDER, "Schannel", "schannel", "SCHANNEL", "Default TLS SSP", "Quatsch", ""] {
        let mut info: Word = 0;
        let code = QuerySecurityPackageInfoW(wide(name).as_ptr(), &mut info);
        out += &format!("Paket {name:?}: {code:x}");
        if code == 0 {
            let place = info as usize as *const u32;
            out += &format!(" {:x} {:x} {}", place.read(), place.add(1).read(), place.add(2).read());
            FreeContextBuffer(place.cast_mut().cast());
        }
        out += "\n";
    }
    for table in [InitSecurityInterfaceW(), InitSecurityInterfaceA()] {
        let table = core::slice::from_raw_parts(table as usize as *const Word, 28);
        out += &format!("Tabelle {}:", table[0] as u32);
        table[1..].iter().for_each(|one| out += if *one == 0 { " -" } else { " +" });
        out += "\n";
    }
    let (mut handle, mut expiry) = ([0; 2], [0; 2]);
    for (name, side) in [("Quatsch", 2), (PROVIDER, 1), (PROVIDER, 2)] {
        let code = AcquireCredentialsHandleW(none(), wide(name).as_ptr(), side, 0, none(), 0, 0, &mut handle, &mut expiry);
        out += &format!("Ausweis {name:?} {side}: {code:x}\n");
    }
    out += &format!("Ablauf {expiry:x?}, frei {:x} {:x}\n", FreeCredentialsHandle(&handle), FreeCredentialsHandle(&handle));
    for version in [4, 3, 0, 9] {
        let data = Old { version, ..Old::default() };
        let code = AcquireCredentialsHandleW(none(), wide(PROVIDER).as_ptr(), 2, 0, (&raw const data).cast(), 0, 0, &mut handle, &mut expiry);
        out += &format!("Fassung {version}: {code:x}\n");
        if code == 0 {
            FreeCredentialsHandle(&handle);
        }
    }
    for versions in [0x800, 0x200, 0x80, 0x20, 8, 0x2000, 0xa80, 0x400, 0x2800] {
        let codes = [false, true].map(|new| {
            let (code, handle) = credentials(versions, 0, new);
            if code == 0 {
                FreeCredentialsHandle(&handle);
            }
            code
        });
        out += &format!("TLS {versions:x}: {codes:x?}\n");
    }

    let (_, own) = credentials(0x800, 0x18, false);
    let host = wide("example.test");
    let (mut context, mut attributes) = ([0; 2], 0);
    let mut space = vec![0u8; 4000];
    let mut answer = [Buffer { size: 50, kind: 2, data: space.as_mut_ptr() as usize as Word }];
    let wrong = [1234, 5678];
    out += &format!("falscher Zusammenhang {:x}, schließen {:x}, Ausweis {:x}\n",
        InitializeSecurityContextW(&own, &wrong, host.as_ptr(), 0x8010, 0, 0, none(), 0, core::ptr::null_mut(), &Buffers::of(&mut answer), &mut attributes, &mut expiry),
        DeleteSecurityContext(&wrong),
        InitializeSecurityContextW(&wrong, none(), host.as_ptr(), 0x8010, 0, 0, none(), 0, &mut context, &Buffers::of(&mut answer), &mut attributes, &mut expiry));
    let mut start = |host: *const u16, wishes: u32, size: u32| {
        let mut answer = [Buffer { size, kind: 2, data: space.as_mut_ptr() as usize as Word }];
        let code = InitializeSecurityContextW(&own, none(), host, wishes, 0, 0, none(), 0, &mut context, &Buffers::of(&mut answer), &mut attributes, &mut expiry);
        let kind = if code & 0x8000_0000 == 0 { Vec::from(&space[..3]) } else { Vec::new() };
        out += &format!("Anfang {wishes:x} {size}: {code:x} {attributes:x} {} {kind:?}\n", answer[0].size == size);
        if code == 0x90312 && host.is_null() {
            DeleteSecurityContext(&context);
        }
        context
    };
    start(host.as_ptr(), 0x8010, 50);
    start(core::ptr::null(), 0x8010, 4000);
    let context = start(host.as_ptr(), 0x801c, 4000);
    // Welche Wünsche in der Antwort stehen. libcurl vergleicht sie Bit für Bit.
    let echoed = |wishes: u32| {
        let (mut answer, mut context, mut attributes, mut expiry) = ([Buffer { size: 0, kind: 2, data: 0 }], [0; 2], 0, core::mem::zeroed());
        let code = InitializeSecurityContextW(&own, none(), host.as_ptr(), wishes, 0, 0, none(), 0, &mut context, &Buffers::of(&mut answer), &mut attributes, &mut expiry);
        FreeContextBuffer(answer[0].data as usize as *mut u8);
        DeleteSecurityContext(&context);
        (code, attributes)
    };
    out += &format!("Merkmale {:x?} {:x?}:", echoed(0x819c), echoed(0x100));
    for bit in (0..32).filter(|&bit| bit != 8) {
        out += &format!(" {:x}", echoed(1 << bit | 0x100).1);
    }
    out.push('\n');
    // libcurl gibt beim ersten Mal einen leeren Platz ohne Art her und lässt den Speicher anlegen (0x100).
    for (wishes, kinds) in [(0x8110, &[0][..]), (0x8010, &[0]), (0x8110, &[17, 0]), (0x8110, &[0, 2]), (0x8110, &[0, 0]), (0x8110, &[17]), (0x8110, &[1]), (0x8110, &[])] {
        let own_room = if wishes & 0x100 == 0 { (4000, space.as_mut_ptr() as usize as Word) } else { (0, 0) };
        let mut answer: Vec<Buffer> = kinds.iter().map(|&kind| Buffer { size: own_room.0, kind, data: own_room.1 }).collect();
        let mut other = [0; 2];
        let code = InitializeSecurityContextW(&own, none(), host.as_ptr(), wishes, 0, 0, none(), 0, &mut other, &Buffers::of(&mut answer), &mut attributes, &mut expiry);
        out += &format!("Platz {wishes:x} {kinds:?}: {code:x} {:?}\n", answer.iter().map(|one| (one.kind, one.size > 0 && one.size < 4000, one.data != 0)).collect::<Vec<_>>());
        if code == 0x90312 {
            DeleteSecurityContext(&other);
        }
        answer.iter().filter(|one| wishes & 0x100 != 0 && one.data != 0).for_each(|one| _ = FreeContextBuffer(one.data as usize as *mut u8));
    }
    for what in [0, 1, 2, 3, 4, 5, 8, 9, 10, 0x23, 0x53, 0x54, 0x5a, 0x64] {
        let mut room = [0u64; 256];
        out += &format!("Angabe {what:x}: {:x}\n", QueryContextAttributesW(&context, what, room.as_mut_ptr().cast()));
    }
    let mut data = [0u8; 100];
    let mut parts = [(7, 13), (1, 10), (6, 16), (0, 0)].map(|(kind, size)| Buffer { kind, size, data: data.as_mut_ptr() as usize as Word });
    out += &format!("vor der Verbindung: {:x} {:x}\n", EncryptMessage(&context, 0, &Buffers::of(&mut parts), 0), DecryptMessage(&context, &Buffers::of(&mut parts), 0, &mut 0));
    // Erst zu wenig, dann etwas, das kein TLS ist
    for bytes in [&[22u8, 3][..], &[22, 3, 3, 0, 100, 2], b"HTTP/1.1 400 Nein\r\n\r\n"] {
        let mut bytes = bytes.to_vec();
        let mut given = [Buffer { size: bytes.len() as u32, kind: 2, data: bytes.as_mut_ptr() as usize as Word }, Buffer { size: 0, kind: 0, data: 0 }];
        let mut answer = [Buffer { size: 4000, kind: 2, data: space.as_mut_ptr() as usize as Word }];
        let code = InitializeSecurityContextW(&own, &context, host.as_ptr(), 0x8010, 0, 0, &Buffers::of(&mut given), 0, core::ptr::null_mut(), &Buffers::of(&mut answer), &mut attributes,
            &mut expiry);
        out += &format!("vom Server {} Bytes: {code:x} {:?}\n", bytes.len(), given.map(|one| (one.kind, one.size)));
    }
    let mut wish = 1u32;
    let mut token = [Buffer { size: 4, kind: 2, data: &raw mut wish as usize as Word }];
    out += &format!("Abschied ohne Verbindung: falsch {:x}\n", ApplyControlToken(&wrong, &Buffers::of(&mut token)));
    out += &format!("schließen {:x} {:x}, frei {:x}\n", DeleteSecurityContext(&context), DeleteSecurityContext(&context), FreeCredentialsHandle(&own));
    out
}
