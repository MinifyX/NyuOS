// SPDX-License-Identifier: GPL-2.0-or-later
//! Verschlüsselte Verbindungen für Programme, die den Verkehr selbst abwickeln (SSPI mit Schannel). Das Netz ist ihre Sache, wir machen aus ihren
//! Bytes TLS und umgekehrt. Es gibt nur die Seite des Clients und keine Ausweise für ihn, Anmeldungen (NTLM, Kerberos) gibt es nicht.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod context;
mod credentials;
mod errors;
mod package;
mod query;

use alloc::{collections::BTreeMap, sync::Arc};
use client::{letters::Letters, set_last_error, Mutex};

use errors::*;
use nt::Word;

/// Speicher, den das Programm mit `FreeContextBuffer` zurückgibt
pub fn keep(size: usize) -> *mut u8 {
    unsafe { client::ntdll::RtlAllocateHeap(client::heap(), 0, size.max(1)) }
}
pub fn keep_bytes(bytes: &[u8]) -> *mut u8 {
    let place = keep(bytes.len());
    if !place.is_null() {
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), place, bytes.len()) };
    }
    place
}
pub fn keep_text(letters: Letters, text: &str) -> *mut u8 {
    keep_bytes(&letters.bytes(text))
}
#[bridge::export]
pub unsafe extern "system" fn FreeContextBuffer(place: *mut u8) -> u32 {
    if !place.is_null() {
        client::ntdll::RtlFreeHeap(client::heap(), 0, place);
    }
    OK
}

/// CredHandle und CtxtHandle: zwei Werte, bei uns eine Nummer und woran wir unsere erkennen
pub type Handle = [Word; 2];
/// Dinge mit Nummern. Eine falsche Nummer fällt auf, statt auf fremden Speicher zu zeigen.
pub struct Book<T> {
    mark: Word,
    inside: Mutex<(Word, BTreeMap<Word, Arc<T>>)>,
}
impl<T> Book<T> {
    pub const fn new(mark: Word) -> Self {
        Book { mark, inside: Mutex::new((0, BTreeMap::new())) }
    }
    pub fn add(&self, thing: T) -> Handle {
        let mut inside = self.inside.lock();
        inside.0 += 1;
        let number = inside.0;
        inside.1.insert(number, Arc::new(thing));
        [number, self.mark]
    }
    pub unsafe fn find(&self, handle: *const Handle) -> Option<Arc<T>> {
        let [number, mark] = handle.as_ref().copied()?;
        self.inside.lock().1.get(&number).filter(|_| mark == self.mark).cloned()
    }
    pub unsafe fn remove(&self, handle: *const Handle) -> u32 {
        let Some(&[number, mark]) = handle.as_ref() else { return INVALID_HANDLE };
        let gone = if mark == self.mark { self.inside.lock().1.remove(&number) } else { None };
        if gone.is_some() { OK } else { INVALID_HANDLE }
    }
}

/// SecBuffer
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Buffer {
    pub size: u32,
    pub kind: u32,
    pub data: Word,
}
/// Die Arten, ohne die Merkmale in den oberen Bits
pub const EMPTY: u32 = 0;
pub const DATA: u32 = 1;
pub const TOKEN: u32 = 2;
pub const MISSING: u32 = 4;
pub const EXTRA: u32 = 5;
pub const TRAILER: u32 = 6;
pub const HEADER: u32 = 7;
pub const ALERT: u32 = 17;
pub const PROTOCOLS: u32 = 18;
impl Buffer {
    pub fn is(&self, kind: u32) -> bool {
        self.kind & 0x0fff_ffff == kind
    }
    pub unsafe fn bytes(&self) -> &[u8] {
        if self.data == 0 { &[] } else { core::slice::from_raw_parts(self.data as usize as *const u8, self.size as usize) }
    }
}
/// SecBufferDesc
#[repr(C)]
pub struct Buffers {
    version: u32,
    count: u32,
    list: Word,
}
impl Buffers {
    pub unsafe fn all<'a>(this: *const Buffers) -> &'a mut [Buffer] {
        match this.as_ref() {
            Some(this) if this.list != 0 => core::slice::from_raw_parts_mut(this.list as usize as *mut Buffer, this.count as usize),
            _ => &mut [],
        }
    }
}

/// Was wir nicht können, sagt ab.
macro_rules! refuse {
    ($($error:expr => $result:ty = $value:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $result {
            set_last_error($error);
            $value
        }
    )*)* };
}
refuse! {
    0 => u32 = UNSUPPORTED => AcceptSecurityContext(9) CompleteAuthToken(2) ImpersonateSecurityContext(1) RevertSecurityContext(1) MakeSignature(4) VerifySignature(4)
        ExportSecurityContext(4) ImportSecurityContextA(4) ImportSecurityContextW(4) AddCredentialsA(8) AddCredentialsW(8) QuerySecurityContextToken(2)
        SetContextAttributesA(4) SetContextAttributesW(4) SetCredentialsAttributesA(4) SetCredentialsAttributesW(4) AddSecurityPackageA(2) AddSecurityPackageW(2)
        DeleteSecurityPackageA(1) DeleteSecurityPackageW(1) ChangeAccountPasswordA(8) ChangeAccountPasswordW(8);
    0 => u32 = UNSUPPORTED => SspiEncodeAuthIdentityAsStrings(4) SspiEncodeStringsAsAuthIdentity(4);
    // Ausgegeben haben wir nie etwas, also gibt es auch nichts freizugeben.
    0 => () = () => SspiFreeAuthIdentity(1) SspiLocalFree(1);
    50 => u8 = 0 => TranslateNameA(5) TranslateNameW(5) GetComputerObjectNameA(3) GetComputerObjectNameW(3);
    50 => u32 = 0xc000_0002 => LsaConnectUntrusted(1) LsaRegisterLogonProcess(3) LsaDeregisterLogonProcess(1) LsaFreeReturnBuffer(1) LsaLogonUser(14)
        LsaLookupAuthenticationPackage(3) LsaCallAuthenticationPackage(7) LsaEnumerateLogonSessions(2) LsaGetLogonSessionData(2);
}

const WIDE: [&core::ffi::CStr; 27] = [c"EnumerateSecurityPackagesW", c"QueryCredentialsAttributesW", c"AcquireCredentialsHandleW", c"FreeCredentialsHandle", c"",
    c"InitializeSecurityContextW", c"AcceptSecurityContext", c"CompleteAuthToken", c"DeleteSecurityContext", c"ApplyControlToken", c"QueryContextAttributesW",
    c"ImpersonateSecurityContext", c"RevertSecurityContext", c"MakeSignature", c"VerifySignature", c"FreeContextBuffer", c"QuerySecurityPackageInfoW",
    c"EncryptMessage", c"DecryptMessage", c"ExportSecurityContext", c"ImportSecurityContextW", c"AddCredentialsW", c"", c"QuerySecurityContextToken",
    c"EncryptMessage", c"DecryptMessage", c""];
const NARROW: [&core::ffi::CStr; 27] = {
    let mut names = WIDE;
    (names[0], names[1], names[2], names[5]) = (c"EnumerateSecurityPackagesA", c"QueryCredentialsAttributesA", c"AcquireCredentialsHandleA", c"InitializeSecurityContextA");
    (names[10], names[16], names[20], names[21]) = (c"QueryContextAttributesA", c"QuerySecurityPackageInfoA", c"ImportSecurityContextA", c"AddCredentialsA");
    names
};
/// SecurityFunctionTable: die Fassung, dahinter die Adressen. Sie bleibt, solange das Programm läuft.
type Functions = [Word; 28];
static TABLES: Mutex<[Functions; 2]> = Mutex::new([[0; 28]; 2]);
unsafe fn table(names: &[&core::ffi::CStr; 27], which: usize) -> u64 {
    const BY_ADDRESS: u32 = 4;
    const NO_COUNT: u32 = 2;
    let mut module = 0;
    if GetModuleHandleExW(BY_ADDRESS | NO_COUNT, (&raw const TABLES).cast(), &mut module) == 0 {
        return 0;
    }
    let mut tables = TABLES.lock();
    let table = &mut tables[which];
    if table[0] == 0 {
        for (slot, name) in table[1..].iter_mut().zip(names) {
            // Einträge ohne Namen bleiben frei, wie unter Windows.
            *slot = if name.is_empty() { 0 } else { client::kernel32::GetProcAddress(module, name.as_ptr().cast()) as Word };
        }
        table[0] = 1;
    }
    table.as_ptr() as u64
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut u64) -> i32;
}
#[bridge::export]
pub unsafe extern "system" fn InitSecurityInterfaceW() -> u64 {
    table(&WIDE, 0)
}
#[bridge::export]
pub unsafe extern "system" fn InitSecurityInterfaceA() -> u64 {
    table(&NARROW, 1)
}

/// Zeitangabe für Dinge, die nicht ablaufen
pub unsafe fn never(expiry: *mut [u32; 2]) {
    if !expiry.is_null() {
        expiry.write([0xd596_9fff, 0x7fff_ff36]);
    }
}
