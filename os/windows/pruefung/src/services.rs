// SPDX-License-Identifier: GPL-2.0-or-later
//! Dienste: `look` fragt nur und muss unter Windows Zeile für Zeile dasselbe ausgeben. `manage` richtet eigene ein, startet und
//! beendet sie, und `serve` ist das Programm, das darin läuft. Das geht nur bei uns, auf dem Windows-PC wird nichts angelegt.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

type H = usize;
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenSCManagerW(m: *const u16, d: *const u16, a: u32) -> H;
    fn OpenServiceW(m: H, n: *const u16, a: u32) -> H;
    fn CloseServiceHandle(h: H) -> i32;
    fn QueryServiceStatus(h: H, s: *mut u32) -> i32;
    fn QueryServiceStatusEx(h: H, l: u32, b: *mut u8, s: u32, n: *mut u32) -> i32;
    fn QueryServiceConfigW(h: H, b: *mut u8, s: u32, n: *mut u32) -> i32;
    fn QueryServiceConfig2W(h: H, l: u32, b: *mut u8, s: u32, n: *mut u32) -> i32;
    fn EnumServicesStatusExW(h: H, l: u32, t: u32, st: u32, b: *mut u8, s: u32, n: *mut u32, c: *mut u32, r: *mut u32, g: *const u16) -> i32;
    fn GetServiceDisplayNameW(h: H, n: *const u16, b: *mut u16, s: *mut u32) -> i32;
    fn GetServiceKeyNameW(h: H, n: *const u16, b: *mut u16, s: *mut u32) -> i32;
    fn EnumDependentServicesW(h: H, st: u32, b: *mut u8, s: u32, n: *mut u32, c: *mut u32) -> i32;
    fn StartServiceCtrlDispatcherW(t: *const [usize; 2]) -> i32;
    fn SetServiceStatus(h: usize, s: *const u32) -> i32;
    fn QueryServiceObjectSecurity(h: H, i: u32, b: *mut u8, s: u32, n: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(e: u32);
}

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{
        let line = format!($($text)*);
        let seen = &mut *&raw mut SEEN;
        seen.push_str(&line);
        seen.push('\n');
    }};
}
pub fn w(t: &str) -> Vec<u16> {
    t.encode_utf16().chain([0]).collect()
}
unsafe fn e(r: i32) -> String {
    let l = GetLastError();
    SetLastError(0);
    if r != 0 { "gut".into() } else { format!("Fehler {l}") }
}
unsafe fn oe(h: H) -> String {
    e((h != 0) as i32)
}
#[allow(clippy::missing_safety_doc)]
unsafe extern "system" fn main_(_: u32, _: usize) {}

/// Fragt nach dem Dienst „EventLog", den es überall gibt.
pub unsafe fn look() -> String {

    for a in [1u32, 4, 5, 0x20015, 0x80000000, 0x40000000, 2, 0x20000000, 0xf003f, 0x02000000] {
        let h = OpenSCManagerW(null(), null(), a); say!("Verwaltung {a:x}: {}", oe(h)); if h != 0 { CloseServiceHandle(h); }
    }
    say!("Datenbank: {}", oe(OpenSCManagerW(null(), w("gibtsnicht").as_ptr(), 1)));
    say!("Datenbank failed: {}", oe(OpenSCManagerW(null(), w("ServicesFailed").as_ptr(), 1)));
    say!("Datenbank active: {}", oe(OpenSCManagerW(null(), w("servicesactive").as_ptr(), 1)));
    let m = OpenSCManagerW(null(), null(), 5);
    let only = OpenSCManagerW(null(), null(), 1);
    for n in ["gibtsnicht", "", "a/b", "a\\b", "EVENTLOG", "eventlog"] { let h = OpenServiceW(m, w(n).as_ptr(), 4); say!("öffnen {n:?}: {}", oe(h)); if h != 0 { CloseServiceHandle(h); } }
    say!("Name null: {}", oe(OpenServiceW(m, null(), 4)));
    say!("lang: {}", oe(OpenServiceW(m, w(&"x".repeat(300)).as_ptr(), 4)));
    for a in [1u32, 4, 5, 8, 0x80, 0x100, 0x2018d, 0x80000000, 0x20000000, 0x40000000, 0x10, 0x20, 0x40, 2, 0x10000, 0xf01ff, 0] {
        let h = OpenServiceW(m, w("EventLog").as_ptr(), a); say!("Dienst {a:x}: {}", oe(h)); if h != 0 { CloseServiceHandle(h); }
    }
    let s = OpenServiceW(m, w("EventLog").as_ptr(), 0xd);
    let mut st = [0u32; 9]; let mut n = 0u32;
    say!("Zustand: {} {:x?}", e(QueryServiceStatus(s, st.as_mut_ptr())), &st[..7]);
    say!("Ex 35: {} n={n}", e(QueryServiceStatusEx(s, 0, st.as_mut_ptr().cast(), 35, &mut n))); 
    say!("n={n}");
    say!("Ex 36: {} n={n}", e(QueryServiceStatusEx(s, 0, st.as_mut_ptr().cast(), 36, &mut n)));
    say!("Ex Art 1: {}", e(QueryServiceStatusEx(s, 1, st.as_mut_ptr().cast(), 36, &mut n)));
    say!("Zustand mit Verwaltung: {}", e(QueryServiceStatus(m, st.as_mut_ptr())));
    say!("Zustand mit 0: {}", e(QueryServiceStatus(0, st.as_mut_ptr())));
    say!("öffnen mit Dienst: {}", oe(OpenServiceW(s, w("EventLog").as_ptr(), 4)));
    say!("schließen 0: {}", e(CloseServiceHandle(0)));
    let nur = OpenServiceW(m, w("EventLog").as_ptr(), 1);
    say!("Zustand ohne Recht: {}", e(QueryServiceStatus(nur, st.as_mut_ptr())));
    let mut b = vec![0u64; 1024]; let p: *mut u8 = b.as_mut_ptr().cast();
    say!("Config 0: {}", e(QueryServiceConfigW(s, null_mut(), 0, &mut n))); say!("n>0 {}", n > 64);
    say!("Config 9000: {}", e(QueryServiceConfigW(s, p, 9000, &mut n)));
    say!("Config 8192: {} {:x?}", e(QueryServiceConfigW(s, p, 8192, &mut n)), &core::slice::from_raw_parts(p as *const u32, 3));
    let base = p as usize; let narrow = size_of::<usize>() == 4;
    // Mit 32 Bit stehen die drei Zahlen am Anfang einzeln, die Zeiger also eine Stelle weiter hinten.
    let f = |i: usize| (p as *const usize).add(i + usize::from(narrow)).read(); let head = if narrow { 36 } else { 64 };
    let text = |a: usize| { let mut l = 0; let q = a as *const u16; while *q.add(l) != 0 { l += 1 } String::from_utf16_lossy(core::slice::from_raw_parts(q, l)) };
    let ends = |i: usize, j: usize| f(i) + 2 * text(f(i)).encode_utf16().count() + 2 == f(j);
    say!("Pfad+{} dann Gruppe {} Abhängigkeiten {} Konto {} Name {} tag {}", f(2) - base + 64 - head, ends(2, 3), f(3) < f(5), f(5) < f(6), f(6) < f(7), f(4) as u32);
    say!("{} | {} | {}", text(f(3)), text(f(5)), text(f(6)));
    for l in 0..=14u32 {
        n = 0; let r = e(QueryServiceConfig2W(s, l, null_mut(), 0, &mut n)); let need = n;
        b.iter_mut().for_each(|x| *x = 0);
        let q = e(QueryServiceConfig2W(s, l, p, 8192, &mut n));
        say!("Config2 {l}: {r} {} dann {q}: {:x?}", if l == 1 { 0 } else { need }, if l == 1 || l == 6 || l == 2 { vec![] } else { core::slice::from_raw_parts(p as *const u32, 6).to_vec() });
    }
    say!("Config2 ohne Recht: {}", { let h = OpenServiceW(m, w("EventLog").as_ptr(), 4); e(QueryServiceConfig2W(h, 1, p, 8192, &mut n)) });
    let (mut c, mut r) = (0u32, 0u32);
    say!("Enum ohne Recht: {}", e(EnumServicesStatusExW(only, 0, 0x30, 3, p, 100, &mut n, &mut c, &mut r, null())));
    say!("Enum klein: {} c={c} r>0 {} n>0 {}", e(EnumServicesStatusExW(m, 0, 0x30, 3, null_mut(), 0, &mut n, &mut c, &mut r, null())), r > 0, n > 0);
    r = 0; say!("Enum Art 0: {}", e(EnumServicesStatusExW(m, 0, 0, 3, null_mut(), 0, &mut n, &mut c, &mut r, null())));
    r = 0; say!("Enum Zustand 0: {}", e(EnumServicesStatusExW(m, 0, 0x30, 0, null_mut(), 0, &mut n, &mut c, &mut r, null())));
    r = 0; say!("Enum Zustand 7: {}", e(EnumServicesStatusExW(m, 0, 0x30, 7, null_mut(), 0, &mut n, &mut c, &mut r, null())));
    r = 0; say!("Enum Stufe 1: {}", e(EnumServicesStatusExW(m, 1, 0x30, 3, null_mut(), 0, &mut n, &mut c, &mut r, null())));
    r = 0; say!("Enum Gruppe: {}", e(EnumServicesStatusExW(m, 0, 0x30, 3, null_mut(), 0, &mut n, &mut c, &mut r, w("gibtsnicht").as_ptr())));
    r = 0; say!("Enum Seite 1: {} c>0 {} r>0 {}", e(EnumServicesStatusExW(m, 0, 0x30, 3, p, 200, &mut n, &mut c, &mut r, null())), c > 0, r > 0);
    let names = |i: usize| ((p as usize + if narrow { 44 } else { 56 } * i) as *const usize).read(); say!("erster Name am Ende {}", names(0) > p as usize + 100);
    let mut buf = [0u16; 256]; let mut z = 256u32;
    say!("Anzeige: {} z={z}", e(GetServiceDisplayNameW(m, w("gibtsnicht").as_ptr(), buf.as_mut_ptr(), &mut z))); say!("z={z} {:?}", buf[0]);
    z = 3; say!("Anzeige klein: {}", e(GetServiceDisplayNameW(m, w("EventLog").as_ptr(), buf.as_mut_ptr(), &mut z))); say!("z={z} buf0={}", buf[0]);
    z = 256; say!("Anzeige: {}", e(GetServiceDisplayNameW(m, w("eventlog").as_ptr(), buf.as_mut_ptr(), &mut z))); say!("z={z} {}", text(buf.as_ptr() as usize));
    let d = buf; z = 256; say!("Schlüssel: {}", e(GetServiceKeyNameW(m, d.as_ptr(), buf.as_mut_ptr(), &mut z))); say!("z={z} {}", text(buf.as_ptr() as usize));
    z = 256; say!("Schlüssel fehlt: {}", e(GetServiceKeyNameW(m, w("Gibts gar nicht").as_ptr(), buf.as_mut_ptr(), &mut z))); say!("z={z}");
    say!("Abhängige klein: {} c={c}", e(EnumDependentServicesW(s, 3, null_mut(), 0, &mut n, &mut c)));
    say!("Rechte: {} n>0 {}", e(QueryServiceObjectSecurity(s, 4, p, 0, &mut n)), n > 0);
    let table = [[w("x").leak().as_ptr() as usize, main_ as *const () as usize], [0, 0]];
    say!("Verteiler: {}", e(StartServiceCtrlDispatcherW(table.as_ptr())));
    say!("Verteiler leer: {}", e(StartServiceCtrlDispatcherW([[0usize; 2]].as_ptr())));
    say!("Zustand setzen 0: {}", e(SetServiceStatus(0, st.as_ptr())));
    say!("schließen: {} noch mal", e(CloseServiceHandle(s)));
    core::mem::take(&mut *&raw mut SEEN)
}
