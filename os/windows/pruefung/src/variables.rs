// SPDX-License-Identifier: GPL-2.0-or-later
//! Gespeicherte Umgebungsvariablen: `setx`, neue Programme und `CreateEnvironmentBlock`
use crate::commands::output;
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentProcess() -> nt::Word;
    fn CloseHandle(handle: nt::Word) -> i32;
    fn GetLastError() -> u32;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: nt::Word, access: u32, token: *mut nt::Word) -> i32;
    fn GetTokenInformation(token: nt::Word, class: u32, target: *mut u32, size: u32, needed: *mut u32) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "userenv", kind = "raw-dylib")]
extern "system" {
    fn CreateEnvironmentBlock(block: *mut *const u16, token: nt::Word, inherit: i32) -> i32;
    fn DestroyEnvironmentBlock(block: *const u16) -> i32;
}

unsafe fn block(token: nt::Word, inherit: bool) -> Vec<String> {
    let mut place = core::ptr::null();
    assert!(CreateEnvironmentBlock(&mut place, token, inherit.into()) != 0, "{}", GetLastError());
    let (mut all, mut at) = (Vec::new(), place);
    while *at != 0 {
        let line = core::slice::from_raw_parts(at, (0..).take_while(|&n| *at.add(n) != 0).count());
        at = at.add(line.len() + 1);
        all.push(String::from_utf16_lossy(line));
    }
    assert!(DestroyEnvironmentBlock(place) != 0);
    all
}
pub unsafe fn run() {
    let (mut token, mut raised, mut size) = (0, 0u32, 0);
    // TOKEN_QUERY, TokenElevation
    assert!(OpenProcessToken(GetCurrentProcess(), 8, &mut token) != 0 && GetTokenInformation(token, 20, &mut raised, 4, &mut size) != 0);
    let tool = |line: &str, wanted: i32| {
        let (text, code) = output(line, "C:\\", b"");
        let text = String::from_utf8_lossy(&text).into_owned();
        assert!(code == wanted, "{line}: {code} {text}");
        text
    };
    tool("setx NYU_FEST \"eins zwei\"", 0);
    tool("setx NYU_ORDNER %SystemRoot%\\Nyu", 0);
    tool("setx NYU_KOPIE /k HKCU\\Environment\\NYU_FEST", 0);
    tool("setx NYU_WEG", 1);
    tool("setx NYU=X 1", 1);
    tool("setx NYU_WEG /k HKCU\\Environment\\GIBTESNICHT", 1);
    assert!(tool("reg query HKCU\\Environment /v NYU_KOPIE", 0).contains("REG_SZ    eins zwei"));
    SetEnvironmentVariableW(crate::wide("NYU_NUR_HIER").as_ptr(), crate::wide("1").as_ptr());
    let has = |all: &[String], line: &str| all.iter().any(|one| one.eq_ignore_ascii_case(line));
    let (new, more, system) = (block(token, false), block(token, true), block(0, false));
    // Mit den Rechten eines Administrators zählt nicht, was jedes andere Programm des Benutzers dort hineinschreiben kann.
    assert!(has(&new, "NYU_FEST=eins zwei") == (raised == 0) && has(&more, "NYU_KOPIE=eins zwei") == (raised == 0), "{raised} {new:?}");
    assert!(has(&new, "NYU_ORDNER=C:\\Windows\\Nyu") == (raised == 0) && has(&new, "OS=Windows_NT") && !has(&new, "NYU_NUR_HIER=1") && has(&more, "NYU_NUR_HIER=1"), "{new:?}");
    assert!(has(&system, "USERNAME=SYSTEM") && !system.iter().any(|line| line.starts_with("NYU_") || line.starts_with("USERPROFILE=")), "{system:?}");
    for name in ["NYU_FEST", "NYU_ORDNER", "NYU_KOPIE"] {
        tool(&format!("reg delete HKCU\\Environment /v {name} /f"), 0);
    }
    assert!(!block(token, false).iter().any(|line| line.starts_with("NYU_")));
    SetEnvironmentVariableW(crate::wide("NYU_NUR_HIER").as_ptr(), core::ptr::null());
    CloseHandle(token);
}
