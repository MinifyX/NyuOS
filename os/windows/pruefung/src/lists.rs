// SPDX-License-Identifier: GPL-2.0-or-later
//! Zugriffslisten bauen, als Text schreiben und lesen, zusammenführen und prüfen. Läuft auch auf echtem Windows.
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use core::ptr::{null, null_mut};

/// EXPLICIT_ACCESS_W mit TRUSTEE_W darin
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    mask: u32,
    mode: u32,
    flags: u32,
    multiple: nt::Word,
    operation: u32,
    form: u32,
    kind: u32,
    who: *const u8,
}
/// TRUSTEE_W
#[repr(C)]
#[derive(Clone, Copy)]
struct Trustee {
    multiple: nt::Word,
    operation: u32,
    form: u32,
    kind: u32,
    who: *const u8,
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ConvertStringSidToSidW(text: *const u16, sid: *mut *mut u8) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
    fn CreateWellKnownSid(kind: u32, domain: *const u8, sid: *mut u8, size: *mut u32) -> i32;
    fn IsWellKnownSid(sid: *const u8, kind: u32) -> i32;
    fn EqualPrefixSid(a: *const u8, b: *const u8) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, result: *mut *mut u8, size: *mut u32) -> i32;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor: *const u8, revision: u32, parts: u32, text: *mut *mut u16, size: *mut u32) -> i32;
    fn InitializeAcl(list: *mut u8, size: u32, revision: u32) -> i32;
    fn IsValidAcl(list: *const u8) -> i32;
    fn AddAccessAllowedAce(list: *mut u8, revision: u32, mask: u32, sid: *const u8) -> i32;
    fn AddAccessAllowedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, sid: *const u8) -> i32;
    fn AddAccessDeniedAce(list: *mut u8, revision: u32, mask: u32, sid: *const u8) -> i32;
    fn AddAccessDeniedAceEx(list: *mut u8, revision: u32, flags: u32, mask: u32, sid: *const u8) -> i32;
    fn AddMandatoryAce(list: *mut u8, revision: u32, flags: u32, policy: u32, sid: *const u8) -> i32;
    fn AddAce(list: *mut u8, revision: u32, at: u32, entries: *const u8, size: u32) -> i32;
    fn DeleteAce(list: *mut u8, at: u32) -> i32;
    fn GetAce(list: *const u8, at: u32, entry: *mut *mut u8) -> i32;
    fn GetAclInformation(list: *const u8, info: *mut u32, size: u32, class: u32) -> i32;
    fn SetEntriesInAclW(count: u32, entries: *const Entry, old: *const u8, new: *mut *mut u8) -> u32;
    fn BuildSecurityDescriptorW(owner: *const Trustee, group: *const Trustee, count: u32, entries: *const Entry, audits: u32, audit: *const Entry,
        old: *const u8, size: *mut u32, new: *mut *mut u8) -> u32;
    fn GetExplicitEntriesFromAclW(list: *const u8, count: *mut u32, entries: *mut *mut Entry) -> u32;
    fn InitializeSecurityDescriptor(descriptor: *mut u8, revision: u32) -> i32;
    fn SetSecurityDescriptorOwner(descriptor: *mut u8, owner: *const u8, default: i32) -> i32;
    fn SetSecurityDescriptorDacl(descriptor: *mut u8, present: i32, list: *const u8, default: i32) -> i32;
    fn SetSecurityDescriptorSacl(descriptor: *mut u8, present: i32, list: *const u8, default: i32) -> i32;
    fn GetSecurityDescriptorDacl(descriptor: *const u8, present: *mut i32, list: *mut *const u8, default: *mut i32) -> i32;
    fn GetSecurityDescriptorSacl(descriptor: *const u8, present: *mut i32, list: *mut *const u8, default: *mut i32) -> i32;
    fn GetSecurityDescriptorControl(descriptor: *const u8, control: *mut u16, revision: *mut u32) -> i32;
    fn SetSecurityDescriptorControl(descriptor: *mut u8, which: u16, bits: u16) -> i32;
    fn GetSecurityDescriptorLength(descriptor: *const u8) -> u32;
    fn MakeSelfRelativeSD(from: *const u8, to: *mut u8, size: *mut u32) -> i32;
    fn MakeAbsoluteSD(from: *const u8, to: *mut u8, size: *mut u32, list: *mut u8, list_size: *mut u32, system: *mut u8, system_size: *mut u32,
        owner: *mut u8, owner_size: *mut u32, group: *mut u8, group_size: *mut u32) -> i32;
    fn MapGenericMask(mask: *mut u32, mapping: *const [u32; 4]);
    fn AreAllAccessesGranted(granted: u32, wanted: u32) -> i32;
    fn AreAnyAccessesGranted(granted: u32, wanted: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(memory: *mut u8) -> *mut u8;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{ let seen = &mut *(&raw mut SEEN); seen.push_str(&format!($($text)*)); seen.push('\n'); }}
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn take(text: *mut u16) -> String {
    let length = (0..).take_while(|&at| *text.add(at) != 0).count();
    let result = String::from_utf16_lossy(core::slice::from_raw_parts(text, length));
    LocalFree(text.cast());
    result
}
unsafe fn result(answer: i32) -> String {
    if answer != 0 { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
unsafe fn hex(bytes: *const u8, count: usize) -> String {
    core::slice::from_raw_parts(bytes, count).iter().map(|byte| format!("{byte:02x}")).collect()
}
unsafe fn sid(text: &str) -> *mut u8 {
    let mut sid = null_mut();
    if ConvertStringSidToSidW(wide(text).as_ptr(), &mut sid) == 0 { null_mut() } else { sid }
}
unsafe fn name(sid: *const u8) -> String {
    let mut text = null_mut();
    if ConvertSidToStringSidW(sid, &mut text) == 0 { format!("Fehler {}", GetLastError()) } else { take(text) }
}
unsafe fn parse(text: &str) -> Result<(*mut u8, u32), u32> {
    let (mut place, mut size) = (null_mut(), 0);
    match ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(text).as_ptr(), 1, &mut place, &mut size) {
        0 => Err(GetLastError()),
        _ => Ok((place, size)),
    }
}
/// Besitzer, Gruppe, Liste und Stufe als Text
unsafe fn show(descriptor: *const u8, parts: u32) -> String {
    let mut text = null_mut();
    match ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, 1, parts, &mut text, null_mut()) {
        0 => format!("Fehler {}", GetLastError()),
        _ => take(text),
    }
}
/// Eine Liste als Text
unsafe fn list_text(list: *const u8) -> String {
    let mut descriptor = [0u64; 5];
    let place = descriptor.as_mut_ptr().cast();
    InitializeSecurityDescriptor(place, 1);
    SetSecurityDescriptorDacl(place, 1, list, 0);
    show(place, 4)
}
unsafe fn about(list: *const u8) -> String {
    let (mut size, mut revision) = ([0u32; 3], 0u32);
    let ok = [GetAclInformation(list, size.as_mut_ptr(), 12, 2), GetAclInformation(list, &mut revision, 4, 1)];
    format!("{ok:?} {size:?} {revision} gültig {}", IsValidAcl(list))
}

pub unsafe fn run() -> String {
    // Kennungen als Text
    for text in ["S-1-5-18", "s-1-5-18", "S-1-5-32-544", "BA", "ba", "SY", "WD", "BU", "AC", "S-1-0x5-32", "S-1-5-0x20-544", "S-1-15-2-1", "S-1-16-4096", "LW",
        "S-2-5-18", "S-1-5", "S-1-5-", "S-1-5-18x", "", "XX", "S-1-5-4294967296", "S-1-0x100000000000-1", "S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15",
        "S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15-16", " S-1-5-18", "AN", "AU", "IU", "NU", "SU", "CO", "CG", "OW", "ME", "HI", "SI", "RC", "NS", "LS", "BG", "PU", "MP"] {
        let mut place = null_mut();
        let answer = ConvertStringSidToSidW(wide(text).as_ptr(), &mut place);
        let error = GetLastError();
        say!("Kennung {text:?}: {}", if answer != 0 { name(place) } else { format!("Fehler {error}") });
        if answer != 0 {
            LocalFree(place);
        }
    }
    say!("ohne: {}", result(ConvertStringSidToSidW(null(), &mut null_mut())));
    // Bekannte Kennungen
    for kind in (0..119).chain([200]) {
        let (mut room, mut size) = ([0u32; 17], 68);
        // Welche mit einem Rechner davor gehören zu dessen Konten.
        if matches!(kind, 38..=50 | 79..=83 | 97..=98 | 105 | 112..=118) {
            continue;
        }
        let answer = CreateWellKnownSid(kind, null(), room.as_mut_ptr().cast(), &mut size);
        let error = GetLastError();
        let place = room.as_ptr().cast();
        say!("Bekannt {kind}: {}", if answer != 0 { format!("{} {size} {}", name(place), IsWellKnownSid(place, kind)) } else { format!("Fehler {error}") });
    }
    let (mut room, mut size) = ([0u32; 17], 4);
    let answer = CreateWellKnownSid(26, null(), room.as_mut_ptr().cast(), &mut size);
    say!("zu klein: {} {size}", result(answer));
    let (admins, users, system, world, app) = (sid("BA"), sid("BU"), sid("SY"), sid("WD"), sid("S-1-15-2-1"));
    say!("Vorsilbe: {} {} {}", EqualPrefixSid(admins, users), EqualPrefixSid(admins, system), IsWellKnownSid(admins, 27));

    // Listen bauen
    let mut list = [0u32; 50];
    let place = list.as_mut_ptr().cast::<u8>();
    for (size, revision) in [(7, 2), (8, 2), (200, 1), (200, 5), (200, 3), (200, 4), (65536, 2), (201, 2), (200, 2)] {
        let answer = InitializeAcl(place, size, revision);
        say!("anlegen {size} {revision}: {}", result(answer));
    }
    say!("leer: {}", about(place));
    say!("erlauben: {}", result(AddAccessAllowedAce(place, 2, 0x1f_01ff, admins)));
    say!("vererben: {}", result(AddAccessAllowedAceEx(place, 2, 3, 0x12_00a9, users)));
    say!("falsch vererben: {}", result(AddAccessAllowedAceEx(place, 2, 0x100, 1, users)));
    say!("verbieten: {}", result(AddAccessDeniedAce(place, 2, 2, world)));
    say!("verbieten, vererbt: {}", result(AddAccessDeniedAceEx(place, 2, 0x13, 4, system)));
    say!("Stufe 1: {}", result(AddMandatoryAce(place, 2, 0, 1, world)));
    say!("Fassung: {}", result(AddAccessAllowedAce(place, 5, 1, admins)));
    say!("ohne Kennung: {}", result(AddAccessAllowedAce(place, 2, 1, [9u8; 12].as_ptr())));
    say!("Inhalt: {} {}", about(place), list_text(place));
    say!("Bytes: {}", hex(place, 8));
    let mut entry = null_mut();
    for at in [0, 1, 4, 5, u32::MAX] {
        let answer = GetAce(place, at, &mut entry);
        say!("Eintrag {at}: {}", if answer != 0 { hex(entry, usize::from(*entry.add(2))) } else { result(0) });
    }
    say!("löschen: {} {}", result(DeleteAce(place, 1)), result(DeleteAce(place, 9)));
    GetAce(place, 0, &mut entry);
    let copy = core::slice::from_raw_parts(entry, usize::from(*entry.add(2))).to_vec();
    say!("einfügen: {} {}", result(AddAce(place, 2, 1, copy.as_ptr(), copy.len() as u32)), result(AddAce(place, 2, u32::MAX, copy.as_ptr(), copy.len() as u32)));
    say!("krumm: {}", result(AddAce(place, 2, 0, copy.as_ptr(), copy.len() as u32 - 1)));
    say!("danach: {} {}", about(place), list_text(place));
    let mut full = 0;
    while AddAccessAllowedAce(place, 2, 1, admins) != 0 {
        full += 1;
    }
    say!("voll nach {full}: {}", GetLastError());
    let mut label = [0u32; 20];
    let label = label.as_mut_ptr().cast::<u8>();
    InitializeAcl(label, 80, 2);
    say!("Stufe: {} {}", result(AddMandatoryAce(label, 2, 0, 1, sid("LW"))), hex(label, 28));

    // Zusammenführen
    let entry = |mask, mode, flags, who: *const u8| Entry { mask, mode, flags, multiple: 0, operation: 0, form: 0, kind: 0, who };
    for (text, old, entries) in [
        ("neu", "", vec![entry(0x1f_01ff, 1, 3, admins), entry(1, 3, 0, world)]),
        ("dazu", "D:(A;;FR;;;BU)(A;;FA;;;SY)", vec![entry(2, 1, 0, users)]),
        ("ersetzen", "D:(A;;FR;;;BU)(D;;FW;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("wegnehmen", "D:(A;;FR;;;BU)(D;;FW;;;BU)(A;;FA;;;SY)", vec![entry(0, 4, 0, users)]),
        ("verbieten", "D:(A;;FR;;;BU)(A;;FA;;;SY)", vec![entry(1, 3, 0, users)]),
        ("Reihe", "D:(D;;GA;;;WD)(A;;FR;;;BU)(A;ID;FA;;;SY)", vec![entry(1, 1, 0, admins), entry(4, 3, 0, admins), entry(1, 1, 0, app)]),
        ("vererbt", "D:(A;OICI;FR;;;BU)", vec![entry(2, 1, 0, users), entry(2, 1, 3, users)]),
        ("gleich", "D:(A;;FR;;;BU)", vec![entry(0x12_0089, 1, 0, users)]),
        ("nichts", "D:(A;;FR;;;BU)", vec![]),
        ("setzen über Erlaubnis", "D:(A;;FA;;;WD)(A;;FR;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("setzen über Verbot", "D:(D;;FW;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("setzen über zwei", "D:(A;;FR;;;BU)(A;;FA;;;SY)(A;;FW;;;BU)(A;;FA;;;WD)", vec![entry(2, 2, 0, users)]),
        ("setzen, andere Vererbung", "D:(A;OICI;FR;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("setzen über Verbot zuerst", "D:(D;;FW;;;BU)(A;;FR;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("setzen und neu", "D:(A;;FR;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users), entry(1, 1, 0, admins)]),
        ("dazu, anders vererbtes Verbot", "D:(D;OICI;CCDC;;;BU)(A;;FA;;;SY)", vec![entry(2, 1, 0, users)]),
        ("dazu über zwei", "D:(A;;FR;;;BU)(A;;FA;;;SY)(A;;FW;;;BU)", vec![entry(1, 1, 0, users)]),
        ("dazu, ganzes Verbot weg", "D:(D;;DC;;;BU)(A;;FA;;;SY)", vec![entry(2, 1, 0, users)]),
        ("wegnehmen, alle", "D:(A;OICI;FR;;;BU)(A;;FW;;;BU)(A;ID;FA;;;BU)", vec![entry(0, 4, 0, users)]),
        ("setzen vorn", "D:(A;;FA;;;SY)(A;;FR;;;WD)", vec![entry(2, 2, 0, users), entry(1, 1, 0, admins)]),
        ("setzen, dann dazu", "D:(A;;FA;;;SY)", vec![entry(2, 2, 0, users), entry(1, 1, 0, users)]),
        ("dazu, dann setzen", "D:(A;;FA;;;SY)", vec![entry(1, 1, 0, users), entry(2, 2, 0, users)]),
        ("zweimal dazu", "D:(A;;FA;;;SY)", vec![entry(1, 1, 0, users), entry(2, 1, 0, users)]),
        ("zweimal verbieten", "D:(D;;CC;;;BU)(A;;FA;;;SY)", vec![entry(2, 3, 0, users), entry(4, 3, 0, users)]),
        ("trotz Verbot", "D:(D;;CCDC;;;BU)(A;;FA;;;SY)", vec![entry(2, 1, 0, users)]),
        ("Verbot nimmt weg", "D:(A;;CCDC;;;BU)(A;;FA;;;SY)", vec![entry(2, 3, 0, users)]),
        ("verkehrt, dazu", "D:(A;;FR;;;WD)(D;;FW;;;WD)(A;;FA;;;SY)", vec![entry(2, 1, 0, users)]),
        ("verkehrt, setzen", "D:(A;;FR;;;WD)(D;;FW;;;WD)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("verkehrt, verbieten", "D:(A;;FR;;;WD)(D;;FW;;;WD)(A;;FA;;;SY)", vec![entry(2, 3, 0, users)]),
        ("verkehrt, Erlaubnis weg", "D:(A;;FR;;;BU)(D;;FW;;;WD)(A;;FA;;;SY)(A;;FR;;;BA)", vec![entry(2, 2, 0, users)]),
        ("verkehrt, zwei weg", "D:(A;;FR;;;BU)(A;;FW;;;BU)(D;;FW;;;WD)(A;;FA;;;SY)(A;;FR;;;BA)(A;;FX;;;WD)", vec![entry(2, 2, 0, users)]),
        ("verkehrt, Verbot weg", "D:(A;;FR;;;WD)(D;;FW;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("verkehrt, dahinter weg", "D:(A;;FR;;;WD)(D;;FW;;;WD)(A;;FA;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users)]),
        ("verkehrt, Erlaubnis weg und verbieten", "D:(A;;FR;;;BU)(D;;FW;;;WD)(A;;FA;;;SY)", vec![entry(2, 2, 0, users), entry(1, 3, 0, admins)]),
        ("verkehrt, nichts Neues", "D:(A;;FR;;;WD)(D;;FW;;;WD)(A;;FA;;;SY)", vec![entry(2, 4, 0, users)]),
        ("vererbt setzen", "D:(A;ID;FR;;;BU)(A;;FA;;;SY)", vec![entry(2, 2, 0, users), entry(2, 1, 0, admins)]),
        ("Art 0", "D:(A;;FR;;;BU)", vec![entry(1, 0, 0, users)]),
        ("Art 9", "D:(A;;FR;;;BU)", vec![entry(1, 9, 0, users)]),
    ] {
        let (mut present, mut before, mut default, mut new) = (0, null(), 0, null_mut());
        let descriptor = if old.is_empty() { null_mut() } else { parse(old).unwrap().0 };
        if !old.is_empty() {
            GetSecurityDescriptorDacl(descriptor, &mut present, &mut before, &mut default);
        }
        let error = SetEntriesInAclW(entries.len() as u32, entries.as_ptr(), before, &mut new);
        say!("{text}: {error} {}", if new.is_null() { String::from("-") } else { format!("{} {}", list_text(new), about(new)) });
        if !new.is_null() {
            let (mut count, mut found) = (0, null_mut());
            let error = GetExplicitEntriesFromAclW(new, &mut count, &mut found);
            say!("  gelesen: {error} {}", (0..count as usize).map(|at| {
                let one = found.add(at).read();
                format!("[{:x} {} {} {} {} {}]", one.mask, one.mode, one.flags, one.form, one.kind, name(one.who))
            }).collect::<String>());
            LocalFree(new);
        }
    }

    // Eine ganze Beschreibung aus Besitzer, Gruppe, Einträgen und einer alten
    let by = |who: *mut u8| Trustee { multiple: 0, operation: 0, form: 0, kind: 0, who };
    for (text, owner, group, old, entries, audits) in [
        ("nichts", None, None, "", vec![], vec![]),
        ("Besitzer", Some(by(admins)), None, "", vec![], vec![]),
        ("Gruppe", None, Some(by(users)), "", vec![], vec![]),
        ("alles", Some(by(admins)), Some(by(users)), "", vec![entry(0x1000_0000, 1, 0, admins), entry(0x8000_0000, 3, 3, users)], vec![]),
        ("mit Stufe", Some(by(admins)), None, "S:(ML;;;;;S-1-16-0)", vec![entry(0x1000_0000, 1, 0, admins)], vec![]),
        ("nur alt", None, None, "O:SYG:BAD:PAI(A;;GR;;;SY)S:(ML;;NW;;;LW)", vec![], vec![]),
        ("alt dazu", None, None, "O:SYG:BAD:PAI(A;;GR;;;SY)(D;;GW;;;WD)", vec![entry(2, 1, 0, users)], vec![]),
        ("alt anderer Besitzer", Some(by(admins)), Some(by(users)), "O:SYG:BAD:(A;;GR;;;SY)", vec![entry(2, 2, 0, users)], vec![]),
        ("alt weg", None, None, "D:(A;;GR;;;BU)", vec![entry(2, 4, 0, users)], vec![]),
        ("alt jeder", None, None, "D:NO_ACCESS_CONTROL", vec![entry(2, 1, 0, users)], vec![]),
        ("überwacht", None, None, "", vec![], vec![entry(2, 5, 0, users), entry(1, 6, 0, admins)]),
        ("Stufe und überwacht", None, None, "S:(ML;;NW;;;LW)", vec![], vec![entry(2, 5, 0, users)]),
        ("falsche Art", None, None, "", vec![entry(1, 9, 0, users)], vec![]),
        ("Besitzer Art 7", Some(Trustee { form: 7, ..by(admins) }), None, "", vec![], vec![]),
    ] {
        let (mut new, mut size, mut control, mut revision) = (null_mut(), 0, 0, 0);
        let descriptor = if old.is_empty() { null_mut() } else { parse(old).unwrap().0 };
        let place = |who: &Option<Trustee>| who.as_ref().map_or(null(), |who| who as *const Trustee);
        let list = |all: &Vec<Entry>| if all.is_empty() { null() } else { all.as_ptr() };
        let error = BuildSecurityDescriptorW(place(&owner), place(&group), entries.len() as u32, list(&entries), audits.len() as u32, list(&audits), descriptor,
            &mut size, &mut new);
        if error == 0 {
            GetSecurityDescriptorControl(new, &mut control, &mut revision);
            say!("Beschreibung {text}: {size} {control:x} {}", show(new, 0x1f));
        } else {
            say!("Beschreibung {text}: Fehler {error}");
        }
        LocalFree(new);
        LocalFree(descriptor);
    }

    // Konten mit Namen. Zum eigenen gehört überall eine andere Kennung.
    for name in ["CURRENT_USER", "current_user", "Current_User ", "CREATOR OWNER", "CREATOR GROUP", "CREATOR_OWNER", "DOMAIN", "SELF", "gibt es nicht", ""] {
        let who = wide(name);
        let mut new = null_mut();
        let error = SetEntriesInAclW(1, &Entry { form: 1, ..entry(1, 1, 0, who.as_ptr() as *mut u8) }, null(), &mut new);
        let own = name.eq_ignore_ascii_case("CURRENT_USER");
        say!("Name {name:?}: {error} {}", if new.is_null() { "-".into() } else if own { list_text(new).len().min(9).to_string() } else { list_text(new) });
        LocalFree(new);
    }

    // Als Text
    for text in ["D:", "D:(A;;GA;;;WD)", "O:BAG:SYD:P(A;OICI;FA;;;BA)(D;;0x1;;;WD)", "D:PAI(A;ID;GRGX;;;BU)", "D:AR(A;IOCINP;FRFWFX;;;CO)", "D:NO_ACCESS_CONTROL",
        "S:(ML;;NW;;;LW)", "O:SYS:(ML;OICI;NRNWNX;;;ME)D:(A;;KA;;;SY)(A;;KR;;;BU)(A;;KW;;;BU)(A;;KX;;;BU)", "D:(A;;RCSDWDWO;;;BA)", "D:(A;;CCDCLCSWRPWPDTLOCR;;;BA)",
        "D:(A;;GA;;;S-1-15-2-1)(A;;GR;;;AC)(A;;GR;;;S-1-15-2-2)", "D:(A;;0x1f01ff;;;BA)(A;;2032127;;;BA)", "D: (A;;GA;;;WD)", "D:(A;;GA;;;WD", "D:(A;;GA;;WD)", "D:(X;;GA;;;WD)",
        "D:(A;QQ;GA;;;WD)", "D:(A;;QQ;;;WD)", "D:(A;;GA;;;QQ)", "D:(A;;;;;WD)", "", "O:BA", "Q:BA", "O:", "d:(a;;ga;;;wd)", "D:(A;;GA;;;WD)O:BA", "D:(A;SAFA;GA;;;WD)", "D:(A;;0;;;WD)", "D:(A;;GRGWGXGASDCC;;;WD)", "D:(A;;0xf01ff;;;WD)", "D:(A;;0x3;;;WD)", "D:(A;;0x200;;;WD)", "D:(A;;0x100000;;;WD)", "D:(A;;0x11000000;;;WD)", "D:(A;OICINPIOID;GA;;;WD)", "D:(A;;010;;;WD)", "D:(A;;-1;;;WD)", "S:PAIAR(ML;;NW;;;HI)", "D:(D;;GA;;;S-1-15-3-1)(A;;GA;;;S-1-5-19)(A;;GA;;;S-1-3-4)", "D:P AI(A;;GA;;;WD) (A;;GR;;;WD)", "D:()"] {
        match parse(text) {
            Err(error) => say!("Text {text:?}: Fehler {error}"),
            Ok((place, size)) => {
                let (mut control, mut revision) = (0, 0);
                GetSecurityDescriptorControl(place, &mut control, &mut revision);
                say!("Text {text:?}: {size} {} {control:x} {revision} {}", GetSecurityDescriptorLength(place), show(place, 0x17));
                LocalFree(place);
            }
        }
    }
    say!("Fassung 2: {}", result(ConvertStringSecurityDescriptorToSecurityDescriptorW(wide("D:").as_ptr(), 2, &mut null_mut(), null_mut())));
    let (whole, size) = parse("O:BAG:SYD:(A;;FA;;;BA)S:(ML;;NW;;;LW)").unwrap();
    for parts in [0, 1, 2, 3, 4, 8, 0x10, 7] {
        say!("Teile {parts}: {:?}", show(whole, parts));
    }
    say!("Bytes ganz: {}", hex(whole, 20));

    // Zwischen den beiden Formen
    let mut sizes = [0u32; 5];
    let [a, b, c, d, e] = &mut sizes;
    let answer = MakeAbsoluteSD(whole, null_mut(), a, null_mut(), b, null_mut(), c, null_mut(), d, null_mut(), e);
    say!("auseinander: {} {sizes:?}", result(answer));
    let (mut head, mut rooms) = ([0u64; 5], [[0u32; 20]; 4]);
    let [one, two, three, four] = &mut rooms;
    let [a, b, c, d, e] = &mut sizes;
    let answer = MakeAbsoluteSD(whole, head.as_mut_ptr().cast(), a, one.as_mut_ptr().cast(), b, two.as_mut_ptr().cast(), c, three.as_mut_ptr().cast(), d,
        four.as_mut_ptr().cast(), e);
    let place = head.as_mut_ptr().cast::<u8>();
    say!("auseinander: {} {}", result(answer), show(place, 0x17));
    let mut need = 0;
    say!("zusammen: {} {need}", result(MakeSelfRelativeSD(place, null_mut(), &mut need)));
    let mut flat = vec![0u32; need as usize / 4 + 1];
    say!("zusammen: {} {need} {size} {}", result(MakeSelfRelativeSD(place, flat.as_mut_ptr().cast(), &mut need)), show(flat.as_ptr().cast(), 0x17));
    say!("zweimal: {}", result(MakeSelfRelativeSD(flat.as_ptr().cast(), flat.as_mut_ptr().cast(), &mut need)));
    let mut control = 0;
    say!("Merkmale: {}", result(SetSecurityDescriptorControl(place, 0x1000, 0x1000)));
    say!("falsche: {}", result(SetSecurityDescriptorControl(place, 4, 4)));
    GetSecurityDescriptorControl(place, &mut control, &mut need);
    say!("sind: {control:x} {}", show(place, 4));
    let (mut present, mut found, mut default) = (9, null(), 9);
    say!("Stufe lesen: {} {present} {}", GetSecurityDescriptorSacl(whole, &mut present, &mut found, &mut default), !found.is_null());
    InitializeSecurityDescriptor(place, 1);
    say!("leer: {} {:?}", result(SetSecurityDescriptorSacl(place, 0, null(), 0)), show(place, 0x17));
    SetSecurityDescriptorOwner(place, admins, 0);
    SetSecurityDescriptorDacl(place, 1, null(), 0);
    say!("jeder: {:?}", show(place, 0x17));

    let mut masks = [0x8000_0000u32, 0x4000_0000, 0x2000_0000, 0x1000_0000, 0xf000_0001, 0x3];
    masks.iter_mut().for_each(|mask| MapGenericMask(mask, &[0x12_0089, 0x12_0116, 0x12_00a0, 0x1f_01ff]));
    say!("allgemein: {masks:x?}");
    say!("erlaubt: {} {} {} {}", AreAllAccessesGranted(7, 3), AreAllAccessesGranted(1, 3), AreAnyAccessesGranted(1, 3), AreAnyAccessesGranted(4, 3));
    SetLastError(0);
    core::mem::take(&mut *(&raw mut SEEN))
}
