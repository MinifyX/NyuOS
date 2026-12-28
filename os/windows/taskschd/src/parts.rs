// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles in einer Beschreibung: Einstellungen, Auslöser, Aktionen, Konto. Fast jede Methode liest oder setzt genau ein XML-Element,
//! deshalb stehen die Elemente in einer Tabelle und die Methoden entstehen daraus.
use crate::*;
use alloc::{format, string::ToString};
use com::{refuse, Table};
use xml::Kind;

macro_rules! fields {
    ($($name:ident: $path:expr, $usual:expr;)*) => {
        #[allow(clippy::upper_case_acronyms)]
        enum F { $($name),* }
        static FIELDS: &[Field] = &[$(Field { path: &$path, usual: $usual }),*];
    };
}
struct Field {
    /// Weg vom Objekt aus. Ein `@` davor ist ein Attribut.
    path: &'static [&'static str],
    /// Gilt, wenn das Element fehlt
    usual: &'static str,
}
fields! {
    Id: ["@id"], ""; Enabled: ["Enabled"], "true"; Limit: ["ExecutionTimeLimit"], ""; Start: ["StartBoundary"], ""; End: ["EndBoundary"], "";
    Delay: ["Delay"], ""; RandomDelay: ["RandomDelay"], ""; User: ["UserId"], ""; Subscription: ["Subscription"], "";
    Interval: ["Interval"], ""; Duration: ["Duration"], ""; StopAtEnd: ["StopAtDurationEnd"], "false";
    Days: ["ScheduleByDay", "DaysInterval"], "1"; Weeks: ["ScheduleByWeek", "WeeksInterval"], "1";
    StateChange: ["StateChange"], "";
    Path: ["Command"], ""; Arguments: ["Arguments"], ""; Folder: ["WorkingDirectory"], "";
    ActionsText: [], ""; Context: ["@Context"], "";
    PrincipalId: ["@id"], ""; DisplayName: ["DisplayName"], ""; LogonType: ["LogonType"], "InteractiveToken"; Group: ["GroupId"], ""; RunLevel: ["RunLevel"], "LeastPrivilege";
    Description: ["Description"], ""; Author: ["Author"], ""; Version: ["Version"], ""; Date: ["Date"], ""; Documentation: ["Documentation"], "";
    Address: ["URI"], ""; Source: ["Source"], ""; Data: ["Data"], "";
    OnDemand: ["AllowStartOnDemand"], "true"; RestartInterval: ["RestartOnFailure", "Interval"], ""; RestartCount: ["RestartOnFailure", "Count"], "0";
    Several: ["MultipleInstancesPolicy"], "IgnoreNew"; StopOnBattery: ["StopIfGoingOnBatteries"], "true"; NotOnBattery: ["DisallowStartIfOnBatteries"], "true";
    Terminate: ["AllowHardTerminate"], "true"; WhenAvailable: ["StartWhenAvailable"], "false"; OnlyNetwork: ["RunOnlyIfNetworkAvailable"], "false";
    TaskLimit: ["ExecutionTimeLimit"], "PT72H"; DeleteAfter: ["DeleteExpiredTaskAfter"], ""; Priority: ["Priority"], "7"; Hidden: ["Hidden"], "false";
    OnlyIdle: ["RunOnlyIfIdle"], "false"; Wake: ["WakeToRun"], "false"; NoRemote: ["DisallowStartOnRemoteAppSession"], "false";
    Unified: ["UseUnifiedSchedulingEngine"], "false"; Volatile: ["Volatile"], "false";
    IdleDuration: ["Duration"], ""; IdleTimeout: ["WaitTimeout"], ""; IdleStop: ["StopOnIdleEnd"], "true"; IdleRestart: ["RestartOnIdle"], "false";
    NetName: ["Name"], ""; NetId: ["Id"], "";
}

/// Reihenfolge der Elemente nach dem Schema. Windows nimmt sie nur so.
fn order(parent: &str) -> &'static [&'static str] {
    match parent {
        "Task" => &["RegistrationInfo", "Triggers", "Principals", "Settings", "Data", "Actions"],
        "RegistrationInfo" => &["Source", "Date", "Author", "Version", "Description", "Documentation", "URI", "SecurityDescriptor"],
        "Principal" => &["UserId", "LogonType", "GroupId", "DisplayName", "RunLevel"],
        "Repetition" => &["Interval", "Duration", "StopAtDurationEnd"],
        "Exec" => &["Command", "Arguments", "WorkingDirectory"],
        "RestartOnFailure" => &["Interval", "Count"],
        "IdleSettings" => &["Duration", "WaitTimeout", "StopOnIdleEnd", "RestartOnIdle"],
        "Settings" => &["MultipleInstancesPolicy", "DisallowStartIfOnBatteries", "StopIfGoingOnBatteries", "AllowHardTerminate", "StartWhenAvailable",
            "RunOnlyIfNetworkAvailable", "NetworkSettings", "IdleSettings", "AllowStartOnDemand", "Enabled", "Hidden", "RunOnlyIfIdle",
            "DisallowStartOnRemoteAppSession", "UseUnifiedSchedulingEngine", "WakeToRun", "ExecutionTimeLimit", "DeleteExpiredTaskAfter", "Priority", "RestartOnFailure"],
        "ScheduleByWeek" => &["DaysOfWeek", "WeeksInterval"],
        "ScheduleByMonth" => &["DaysOfMonth", "Months"],
        "ScheduleByMonthDayOfWeek" => &["Weeks", "DaysOfWeek", "Months"],
        _ => &["Repetition", "StartBoundary", "EndBoundary", "ExecutionTimeLimit", "Enabled", "RandomDelay", "Subscription", "UserId", "Delay", "StateChange",
            "ScheduleByDay", "ScheduleByWeek", "ScheduleByMonth", "ScheduleByMonthDayOfWeek"],
    }
}
pub fn child(tree: &mut Tree, of: Id, name: &str) -> Id {
    if let Some(id) = tree.child(of, name) {
        return id;
    }
    // Trägt die Beschreibung eine Vorsilbe, gehört sie auch an die neuen Elemente.
    let prefix = xml::split(tree.name(of)).0;
    let new = tree.element(&if prefix.is_empty() { name.to_string() } else { format!("{prefix}:{name}") });
    let order = order(tree.local(of));
    let rank = |name: &str| order.iter().position(|other| *other == name).unwrap_or(order.len());
    let before = tree.elements(of).find(|&id| rank(tree.local(id)) > rank(name));
    tree.insert(of, new, before);
    new
}
fn walk(tree: &Tree, from: Id, path: &[&str]) -> Option<Id> {
    path.iter().try_fold(from, |at, name| tree.child(at, name))
}
fn make(tree: &mut Tree, from: Id, path: &[&str]) -> Id {
    path.iter().fold(from, |at, name| child(tree, at, name))
}
unsafe fn part<'a>(this: *const Object) -> (&'a Sheet, Id, &'static [&'static str]) {
    // Diese Tabellen bekommen nur Objekte dieser Art, siehe `hand_out`.
    let Thing::Part(sheet, at, path) = &(*this).thing else { unreachable!() };
    (sheet, *at, path)
}
unsafe fn read(this: *const Object, field: usize) -> Option<String> {
    let (sheet, at, path) = part(this);
    let field = &FIELDS[field];
    let tree = sheet.lock();
    let found = walk(&tree, at, path).and_then(|at| match field.path {
        [only] if only.starts_with('@') => tree.attribute(at, &only[1..]).map(String::from),
        [] => Some(tree.write(at, Some(("\r\n", "  ")))),
        path => walk(&tree, at, path).map(|id| tree.text(id)),
    });
    // Was gar nicht da ist, kommt bei Windows als Nullzeiger zurück, was jemand geleert hat, als leerer Text.
    found.or_else(|| Some(field.usual.into()).filter(|text: &String| !text.is_empty()))
}
unsafe fn write(this: *const Object, field: usize, value: &str) {
    let (sheet, at, path) = part(this);
    let field = &FIELDS[field];
    let mut tree = sheet.lock();
    let at = make(&mut tree, at, path);
    match field.path {
        [only] if only.starts_with('@') => tree.set_attribute(at, &only[1..], value),
        path => {
            let id = make(&mut tree, at, path);
            tree.set_text(id, value);
            // Zu einer Wiederholung gehört bei Windows immer auch, was an ihrem Ende passiert.
            if tree.local(at) == "Repetition" && tree.child(at, "StopAtDurationEnd").is_none() {
                let stop = child(&mut tree, at, "StopAtDurationEnd");
                tree.set_text(stop, "false");
            }
        }
    }
}

unsafe extern "system" fn get_text<const P: usize>(this: *const Object, result: *mut *mut u16) -> u32 {
    if result.is_null() { NULL_POINTER } else { give(read(this, P).as_deref(), result) }
}
/// Ein Konto heißt nach außen beim Namen, auch wenn seine Kennung dasteht.
unsafe extern "system" fn get_name<const P: usize>(this: *const Object, result: *mut *mut u16) -> u32 {
    if result.is_null() { NULL_POINTER } else { give(read(this, P).map(|text| crate::service::name(&text).unwrap_or(text)).as_deref(), result) }
}
unsafe extern "system" fn put_text<const P: usize>(this: *const Object, value: *const u16) -> u32 {
    let value = text(value);
    if value.chars().any(|c| !xml::is_character(c)) {
        return INVALID;
    }
    write(this, P, &value);
    OK
}
unsafe extern "system" fn get_truth<const P: usize>(this: *const Object, result: *mut i16) -> u32 {
    if result.is_null() { NULL_POINTER } else { tell(-i16::from(matches!(read(this, P).as_deref(), Some("true" | "1"))), result) }
}
unsafe extern "system" fn put_truth<const P: usize>(this: *const Object, value: i16) -> u32 {
    write(this, P, if value != 0 { "true" } else { "false" });
    OK
}
unsafe extern "system" fn get_number<const P: usize>(this: *const Object, result: *mut i32) -> u32 {
    if result.is_null() { NULL_POINTER } else { tell(read(this, P).and_then(|text| text.trim().parse().ok()).unwrap_or(0), result) }
}
unsafe extern "system" fn put_number<const P: usize>(this: *const Object, value: i32) -> u32 {
    write(this, P, &value.to_string());
    OK
}
unsafe extern "system" fn get_short<const P: usize>(this: *const Object, result: *mut i16) -> u32 {
    if result.is_null() { NULL_POINTER } else { tell(read(this, P).and_then(|text| text.trim().parse().ok()).unwrap_or(0), result) }
}
unsafe extern "system" fn put_short<const P: usize>(this: *const Object, value: i16) -> u32 {
    write(this, P, &value.to_string());
    OK
}

/// Namen zu Zahlen, die Stelle ist der Wert.
const CHOICES: [&[&str]; 4] = [&["Parallel", "Queue", "IgnoreNew", "StopExisting"], &["LeastPrivilege", "HighestAvailable"],
    &["", "Password", "S4U", "InteractiveToken", "Group", "ServiceAccount", "InteractiveTokenOrPassword"],
    &["", "ConsoleConnect", "ConsoleDisconnect", "RemoteConnect", "RemoteDisconnect", "", "", "SessionLock", "SessionUnlock"]];
unsafe extern "system" fn get_choice<const P: usize, const C: usize>(this: *const Object, result: *mut i32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let value = read(this, P);
    tell(CHOICES[C].iter().position(|name| Some(*name) == value.as_deref()).unwrap_or(0) as i32, result)
}
unsafe extern "system" fn put_choice<const P: usize, const C: usize>(this: *const Object, value: i32) -> u32 {
    let Some(name) = usize::try_from(value).ok().and_then(|value| CHOICES[C].get(value)) else { return INVALID };
    write(this, P, name);
    OK
}

/// Mengen: Weg, Name der Elemente darin (leer: Das Element selbst ist der Wert), Zahl der Bits, darf `Last` dabei sein
struct Group {
    path: &'static [&'static str],
    inner: &'static str,
    count: usize,
}
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const GROUPS: [Group; 6] = [Group { path: &["ScheduleByWeek", "DaysOfWeek"], inner: "", count: 7 }, Group { path: &["ScheduleByMonth", "DaysOfMonth"], inner: "Day", count: 31 },
    Group { path: &["ScheduleByMonth", "Months"], inner: "", count: 12 }, Group { path: &["ScheduleByMonthDayOfWeek", "DaysOfWeek"], inner: "", count: 7 },
    Group { path: &["ScheduleByMonthDayOfWeek", "Weeks"], inner: "Week", count: 4 }, Group { path: &["ScheduleByMonthDayOfWeek", "Months"], inner: "", count: 12 }];
fn names(count: usize) -> &'static [&'static str] {
    if count == 7 { &DAYS } else { &MONTHS }
}
/// Bits und ob der letzte dabei ist
unsafe fn members(this: *const Object, group: usize) -> (u32, bool) {
    let (sheet, at, path) = part(this);
    let group = &GROUPS[group];
    let tree = sheet.lock();
    let Some(at) = walk(&tree, at, path).and_then(|at| walk(&tree, at, group.path)) else { return (0, false) };
    tree.elements(at).fold((0, false), |(bits, last), id| {
        let found = if group.inner.is_empty() {
            names(group.count).iter().position(|name| *name == tree.local(id))
        } else {
            match tree.text(id).trim() {
                "Last" => return (bits, true),
                number => number.parse::<usize>().ok().filter(|number| (1..=group.count).contains(number)).map(|number| number - 1),
            }
        };
        (found.map_or(bits, |at| bits | 1 << at), last)
    })
}
unsafe fn set_members(this: *const Object, group: usize, bits: u32, last: bool) -> u32 {
    let group = &GROUPS[group];
    // Bei den Tagen des Monats heißt Bit 31 auch: der letzte.
    let (bits, last) = if group.count == 31 { (bits & !(1 << 31), last || bits >> 31 == 1) } else { (bits, last) };
    if bits >> group.count != 0 {
        return INVALID;
    }
    let (sheet, at, path) = part(this);
    let mut tree = sheet.lock();
    let at = make(&mut tree, at, path);
    let at = make(&mut tree, at, group.path);
    tree.set_text(at, "");
    let prefix = xml::split(tree.name(at)).0.to_string();
    let full = |name: &str| if prefix.is_empty() { name.to_string() } else { format!("{prefix}:{name}") };
    for bit in (0..group.count).filter(|bit| bits >> bit & 1 == 1) {
        let name = if group.inner.is_empty() { names(group.count)[bit] } else { group.inner };
        let id = tree.element(&full(name));
        tree.append(at, id);
        if !group.inner.is_empty() {
            tree.set_text(id, &(bit + 1).to_string());
        }
    }
    if last {
        let id = tree.element(&full(group.inner));
        tree.append(at, id);
        tree.set_text(id, "Last");
    }
    OK
}
unsafe extern "system" fn get_group<const G: usize>(this: *const Object, result: *mut i16) -> u32 {
    if result.is_null() { NULL_POINTER } else { tell(members(this, G).0 as i16, result) }
}
unsafe extern "system" fn put_group<const G: usize>(this: *const Object, value: i16) -> u32 {
    set_members(this, G, u32::from(value as u16), members(this, G).1)
}
unsafe extern "system" fn get_long_group<const G: usize>(this: *const Object, result: *mut i32) -> u32 {
    if result.is_null() { NULL_POINTER } else { tell(members(this, G).0 as i32, result) }
}
unsafe extern "system" fn put_long_group<const G: usize>(this: *const Object, value: i32) -> u32 {
    set_members(this, G, value as u32, members(this, G).1)
}
unsafe extern "system" fn get_last<const G: usize>(this: *const Object, result: *mut i16) -> u32 {
    if result.is_null() { NULL_POINTER } else { tell(-i16::from(members(this, G).1), result) }
}
unsafe extern "system" fn put_last<const G: usize>(this: *const Object, value: i16) -> u32 {
    set_members(this, G, members(this, G).0, value != 0)
}

/// Objekte in einem anderen: Weg dorthin, Kennungen, Tabelle
struct Inner {
    path: &'static [&'static str],
    kinds: &'static [Guid],
    table: fn() -> *const (),
}
macro_rules! table {
    ($name:ident) => { || (&raw const $name).cast() };
}
const INFO: usize = 0;
const TRIGGERS: usize = 1;
const SETTINGS: usize = 2;
const PRINCIPAL: usize = 3;
const ACTIONS: usize = 4;
const REPETITION: usize = 5;
const IDLE: usize = 6;
const NETWORK: usize = 7;
static INNERS: [Inner; 8] = [
    Inner { path: &["RegistrationInfo"], kinds: &[guid(0x416d_8b73, 0xcb41, 0x4ea1, [0x80, 0x5c, 0x9b, 0xe9, 0xa5, 0xac, 0x4a, 0x74])], table: table!(INFO_TABLE) },
    Inner { path: &["Triggers"], kinds: &[guid(0x85df_5081, 0x1b24, 0x4f32, [0x87, 0x8a, 0xd9, 0xd1, 0x4d, 0xf4, 0xcb, 0x77])], table: table!(TRIGGERS_TABLE) },
    Inner { path: &["Settings"], kinds: &[guid(0x8fd4_711d, 0x2d02, 0x4c8c, [0x87, 0xe3, 0xef, 0xf6, 0x99, 0xde, 0x12, 0x7e]),
        guid(0x0ad9_d0d7, 0x0c7f, 0x4ebb, [0x9a, 0x5f, 0xd1, 0xc6, 0x48, 0xdc, 0xa5, 0x28])], table: table!(SETTINGS_TABLE) },
    Inner { path: &["Principals", "Principal"], kinds: &[guid(0xd98d_51e5, 0xc9b4, 0x496a, [0xa9, 0xc1, 0x18, 0x98, 0x02, 0x61, 0xcf, 0x0f])], table: table!(PRINCIPAL_TABLE) },
    Inner { path: &["Actions"], kinds: &[guid(0x0282_0e19, 0x7b98, 0x4ed2, [0xb2, 0xe8, 0xfd, 0xcc, 0xce, 0xff, 0x61, 0x9b])], table: table!(ACTIONS_TABLE) },
    Inner { path: &["Repetition"], kinds: &[guid(0x7fb9_acf1, 0x26be, 0x400e, [0x85, 0xb5, 0x29, 0x4b, 0x9c, 0x75, 0xdf, 0xd6])], table: table!(REPETITION_TABLE) },
    Inner { path: &["Settings", "IdleSettings"], kinds: &[guid(0x8459_4461, 0x0053, 0x4342, [0xa8, 0xfd, 0x08, 0x8f, 0xab, 0xf1, 0x1f, 0x32])], table: table!(IDLE_TABLE) },
    Inner { path: &["Settings", "NetworkSettings"], kinds: &[guid(0x9f7d_ea84, 0xc30b, 0x4245, [0x80, 0xb6, 0x00, 0xe9, 0xf6, 0x46, 0xf1, 0xb4])], table: table!(NETWORK_TABLE) }];
unsafe extern "system" fn get_inner<const I: usize>(this: *const Object, result: *mut usize) -> u32 {
    // Der Weg beginnt immer am Element des Objekts: Einstellungen und Auslöser zeigen beide direkt auf ihres.
    let (sheet, at, _) = part(this);
    hand_out((INNERS[I].table)(), INNERS[I].kinds, Thing::Part(sheet.clone(), at, INNERS[I].path), result)
}
/// Übernimmt den Inhalt eines anderen Objekts derselben Art. Meist ist es dasselbe, das von hier kam.
unsafe extern "system" fn put_inner<const I: usize>(this: *const Object, other: *const Object) -> u32 {
    if other.is_null() {
        return NULL_POINTER;
    }
    let inner = &INNERS[I];
    // Ein fremdes Objekt hat eine andere Tabelle, dort steht nichts, was wir lesen dürften.
    if (*other).table != (inner.table)() {
        return INVALID;
    }
    let ((sheet, at, _), (from, from_at, from_path)) = (part(this), part(other));
    if Arc::ptr_eq(sheet, from) && at == from_at {
        return OK;
    }
    // Nie zwei Sperren zugleich, sonst warten zwei Threads aufeinander.
    let source = from.lock().clone();
    let mut tree = sheet.lock();
    if let Some(old) = walk(&tree, at, inner.path) {
        tree.detach(old);
    }
    if let Some(new) = walk(&source, from_at, from_path) {
        let target = make(&mut tree, at, inner.path);
        for &id in source.children(new) {
            let copy = tree.copy_from(&source, id, true);
            tree.append(target, copy);
        }
        for (name, value) in source.attributes(new) {
            tree.set_attribute(target, name, value);
        }
    }
    OK
}

/// Eine Methode mit einem Wert, die es nicht gibt
pub const NO: *const () = refuse::<2> as *const ();
/// Setzt eine Tabelle zusammen. Vorn stehen immer `IUnknown` und `IDispatch`.
pub const fn table<const N: usize>(parts: &[&[*const ()]]) -> Table<N> {
    let head = [find as *const (), hold as *const (), release as *const (), NO, refuse::<4> as *const (), refuse::<6> as *const (), refuse::<9> as *const ()];
    let mut all = [core::ptr::null(); N];
    let mut at = 0;
    while at < 7 {
        all[at] = head[at];
        at += 1;
    }
    let mut i = 0;
    while i < parts.len() {
        let mut k = 0;
        while k < parts[i].len() {
            all[at] = parts[i][k];
            at += 1;
            k += 1;
        }
        i += 1;
    }
    assert!(at == N);
    Table(all)
}
/// Lesen und Setzen zu einem Feld
macro_rules! f {
    (text $p:ident) => { &[get_text::<{ F::$p as usize }> as *const (), put_text::<{ F::$p as usize }> as *const ()] };
    (name $p:ident) => { &[get_name::<{ F::$p as usize }> as *const (), put_text::<{ F::$p as usize }> as *const ()] };
    (truth $p:ident) => { &[get_truth::<{ F::$p as usize }> as *const (), put_truth::<{ F::$p as usize }> as *const ()] };
    (number $p:ident) => { &[get_number::<{ F::$p as usize }> as *const (), put_number::<{ F::$p as usize }> as *const ()] };
    (short $p:ident) => { &[get_short::<{ F::$p as usize }> as *const (), put_short::<{ F::$p as usize }> as *const ()] };
    (choice $p:ident $c:literal) => { &[get_choice::<{ F::$p as usize }, $c> as *const (), put_choice::<{ F::$p as usize }, $c> as *const ()] };
    (group $g:literal) => { &[get_group::<$g> as *const (), put_group::<$g> as *const ()] };
    (long $g:literal) => { &[get_long_group::<$g> as *const (), put_long_group::<$g> as *const ()] };
    (last $g:literal) => { &[get_last::<$g> as *const (), put_last::<$g> as *const ()] };
    (inner $i:ident) => { &[get_inner::<$i> as *const (), put_inner::<$i> as *const ()] };
    (none) => { &[NO, NO] };
}
macro_rules! tables {
    ($($name:ident $n:literal: $([$($what:tt)*])*;)*) => {
        $(static $name: Table<$n> = table(&[$(f!($($what)*)),*]);)*
    };
}
tables! {
    REPETITION_TABLE 13: [text Interval] [text Duration] [truth StopAtEnd];
    PRINCIPAL_TABLE 19: [text PrincipalId] [text DisplayName] [name User] [choice LogonType 2] [text Group] [choice RunLevel 1];
    IDLE_TABLE 15: [text IdleDuration] [text IdleTimeout] [truth IdleStop] [truth IdleRestart];
    NETWORK_TABLE 11: [text NetName] [text NetId];
}
static INFO_TABLE: Table<25> = table(&[f!(text Description), f!(text Author), f!(text Version), f!(text Date), f!(text Documentation), f!(none), f!(text Address),
    &[refuse_descriptor as *const (), take_descriptor as *const ()], f!(text Source)]);
/// Eigene Rechte je Aufgabe gibt es nicht.
unsafe extern "system" fn refuse_descriptor(_this: *const Object, _result: *mut Variant) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn take_descriptor(_this: *const Object, _value: Variant) -> u32 {
    com::NOT_IMPLEMENTED
}
static SETTINGS_TABLE: Table<56> = table(&[f!(truth OnDemand), f!(text RestartInterval), f!(number RestartCount), f!(choice Several 0), f!(truth StopOnBattery),
    f!(truth NotOnBattery), f!(truth Terminate), f!(truth WhenAvailable), f!(none), f!(truth OnlyNetwork), f!(text TaskLimit), f!(truth Enabled), f!(text DeleteAfter),
    f!(number Priority), &[get_compatibility as *const (), put_compatibility as *const ()], f!(truth Hidden), f!(inner IDLE), f!(truth OnlyIdle), f!(truth Wake),
    f!(inner NETWORK), f!(truth NoRemote), f!(truth Unified), &[NO, NO, NO], f!(truth Volatile)]);

/// Fassung der Beschreibung, steht ganz oben im `Task`.
unsafe extern "system" fn get_compatibility(this: *const Object, result: *mut i32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let (sheet, root, _) = part(this);
    let tree = sheet.lock();
    let minor = tree.attribute(root, "version").and_then(|version| version.strip_prefix("1.")).and_then(|minor| minor.parse::<i32>().ok());
    tell(minor.map_or(2, |minor| if minor == 1 { 1 } else { minor.clamp(2, 6) }), result)
}
unsafe extern "system" fn put_compatibility(this: *const Object, value: i32) -> u32 {
    if !(0..=6).contains(&value) {
        return INVALID;
    }
    let (sheet, root, _) = part(this);
    let mut tree = sheet.lock();
    tree.set_attribute(root, "version", &format!("1.{}", value.max(1)));
    if value >= 3 {
        let settings = child(&mut tree, root, "Settings");
        for name in ["DisallowStartOnRemoteAppSession", "UseUnifiedSchedulingEngine"] {
            if tree.child(settings, name).is_none() {
                let id = child(&mut tree, settings, name);
                tree.set_text(id, "false");
            }
        }
    }
    OK
}

/// Arten der Auslöser: Element, weiteres Element darin, Kennung, Tabelle. Die Stelle ist der Wert, unter dem ein Programm sie anlegt.
struct Kinds {
    name: &'static str,
    inner: &'static str,
    kinds: &'static [Guid],
    table: fn() -> *const (),
}
const TRIGGER: Guid = guid(0x0994_1815, 0xea89, 0x4b5b, [0x89, 0xe0, 0x2a, 0x77, 0x38, 0x01, 0xfa, 0xc3]);
macro_rules! triggers {
    ($($number:literal $name:literal $inner:literal $table:ident $n:literal $a:literal $b:literal $c:literal $d:expr => $([$($what:tt)*])*;)*) => {
        $(static $table: Table<$n> = table(&[&[get_type as *const ()], f!(text Id), f!(inner REPETITION), f!(text Limit), f!(text Start), f!(text End), f!(truth Enabled),
            $(f!($($what)*)),*]);)*
        fn trigger(kind: i32) -> Option<Kinds> {
            match kind {
                $($number => Some(Kinds { name: $name, inner: $inner, kinds: const { &[TRIGGER, guid($a, $b, $c, $d)] }, table: table!($table) }),)*
                _ => None,
            }
        }
    };
}
triggers! {
    0 "EventTrigger" "" EVENT_TABLE 26 0xd45b_0167 0x9653 0x4eef [0xb9, 0x4f, 0x07, 0x32, 0xca, 0x7a, 0xf2, 0x51] => [text Subscription] [text Delay] [none];
    1 "TimeTrigger" "" TIME_TABLE 22 0xb457_47e0 0xeba7 0x4276 [0x9f, 0x29, 0x85, 0xc5, 0xbb, 0x30, 0x00, 0x06] => [text RandomDelay];
    2 "CalendarTrigger" "ScheduleByDay" DAILY_TABLE 24 0x126c_5cd8 0xb288 0x41d5 [0x8d, 0xbf, 0xe4, 0x91, 0x44, 0x6a, 0xdc, 0x5c] => [short Days] [text RandomDelay];
    3 "CalendarTrigger" "ScheduleByWeek" WEEKLY_TABLE 26 0x5038_fc98 0x82ff 0x436d [0x87, 0x28, 0xa5, 0x12, 0xa5, 0x7c, 0x9d, 0xc1] => [group 0] [short Weeks] [text RandomDelay];
    4 "CalendarTrigger" "ScheduleByMonth" MONTHLY_TABLE 28 0x97c4_5ef1 0x6b02 0x4a1a [0x9c, 0x0e, 0x1e, 0xbf, 0xba, 0x15, 0x00, 0xac] => [long 1] [group 2] [last 1] [text RandomDelay];
    5 "CalendarTrigger" "ScheduleByMonthDayOfWeek" MONTHLY_DAYS_TABLE 30 0x77d0_25a3 0x90fa 0x43aa [0xb5, 0x2e, 0xcd, 0xa5, 0x49, 0x9b, 0x94, 0x6a]
        => [group 3] [group 4] [group 5] [last 4] [text RandomDelay];
    6 "IdleTrigger" "" IDLE_TRIGGER_TABLE 20 0xd537_d2b0 0x9fb3 0x4d34 [0x97, 0x39, 0x1f, 0xf5, 0xce, 0x7b, 0x1e, 0xf3] => ;
    7 "RegistrationTrigger" "" REGISTRATION_TABLE 22 0x4c8f_ec3a 0xc218 0x4e0c [0xb2, 0x3d, 0x62, 0x90, 0x24, 0xdb, 0x91, 0xa2] => [text Delay];
    8 "BootTrigger" "" BOOT_TABLE 22 0x2a9c_35da 0xd357 0x41f4 [0xbb, 0xc1, 0x20, 0x7a, 0xc1, 0xb1, 0xf3, 0xcb] => [text Delay];
    9 "LogonTrigger" "" LOGON_TABLE 24 0x72da_de38 0xfae4 0x4b3e [0xba, 0xf4, 0x5d, 0x00, 0x9a, 0xf0, 0x2b, 0x1c] => [text Delay] [name User];
    11 "SessionStateChangeTrigger" "" SESSION_TABLE 26 0x754d_a71b 0x4385 0x4475 [0x9d, 0xd9, 0x59, 0x82, 0x94, 0xfa, 0x36, 0x41] => [text Delay] [name User] [choice StateChange 3];
}
const ACTION: Guid = guid(0xbae5_4997, 0x48b1, 0x4cbe, [0x99, 0x65, 0xd6, 0xbe, 0x26, 0x3e, 0xbe, 0xa4]);
const PROGRAM: Guid = guid(0x4c3d_624d, 0xfd6b, 0x49a3, [0xb9, 0xb7, 0x09, 0xcb, 0x3c, 0xd3, 0xf0, 0x47]);
static PROGRAM_TABLE: Table<16> = table(&[f!(text Id), &[get_action_type as *const ()], f!(text Path), f!(text Arguments), f!(text Folder)]);
/// Was hier niemand ausführen kann, lässt sich nur lesen.
static ACTION_TABLE: Table<10> = table(&[f!(text Id), &[get_action_type as *const ()]]);
fn action(kind: i32) -> Option<Kinds> {
    match kind {
        0 => Some(Kinds { name: "Exec", inner: "", kinds: &[ACTION, PROGRAM], table: table!(PROGRAM_TABLE) }),
        5 => Some(Kinds { name: "ComHandler", inner: "", kinds: &[ACTION], table: table!(ACTION_TABLE) }),
        6 => Some(Kinds { name: "SendEmail", inner: "", kinds: &[ACTION], table: table!(ACTION_TABLE) }),
        7 => Some(Kinds { name: "ShowMessage", inner: "", kinds: &[ACTION], table: table!(ACTION_TABLE) }),
        _ => None,
    }
}
fn find_kind(tree: &Tree, id: Id, all: fn(i32) -> Option<Kinds>) -> Option<(i32, Kinds)> {
    (0..12).filter_map(|kind| Some((kind, all(kind)?))).find(|(_, kind)| tree.local(id) == kind.name && (kind.inner.is_empty() || tree.child(id, kind.inner).is_some()))
}
unsafe extern "system" fn get_type(this: *const Object, result: *mut i32) -> u32 {
    let (sheet, at, _) = part(this);
    let kind = find_kind(&sheet.lock(), at, trigger).map_or(0, |(kind, _)| kind);
    tell(kind, result)
}
unsafe extern "system" fn get_action_type(this: *const Object, result: *mut i32) -> u32 {
    let (sheet, at, _) = part(this);
    let kind = find_kind(&sheet.lock(), at, action).map_or(0, |(kind, _)| kind);
    tell(kind, result)
}

/// Auslöser und Aktionen sind Listen. `A`: Es sind die Aktionen.
fn members_of(tree: &Tree, at: Id, path: &[&str]) -> Vec<Id> {
    walk(tree, at, path).map_or(Vec::new(), |at| tree.elements(at).collect())
}
fn sort<const A: bool>() -> fn(i32) -> Option<Kinds> {
    if A { action } else { trigger }
}
unsafe extern "system" fn count(this: *const Object, result: *mut i32) -> u32 {
    let (sheet, at, path) = part(this);
    let count = members_of(&sheet.lock(), at, path).len();
    tell(count as i32, result)
}
/// Gezählt wird ab 1.
unsafe extern "system" fn item<const A: bool>(this: *const Object, number: i32, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let (sheet, at, path) = part(this);
    let found = {
        let tree = sheet.lock();
        let all = members_of(&tree, at, path);
        let Some(&id) = usize::try_from(number).ok().and_then(|number| all.get(number.wrapping_sub(1))) else { return INVALID };
        find_kind(&tree, id, sort::<A>()).map(|(_, kind)| (id, kind))
    };
    let Some((id, kind)) = found else { return NOT_SUPPORTED };
    hand_out((kind.table)(), kind.kinds, Thing::Part(sheet.clone(), id, &[]), result)
}
unsafe extern "system" fn create<const A: bool>(this: *const Object, number: i32, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let Some(kind) = sort::<A>()(number) else { return INVALID };
    // Etwas anlegen lassen, was nie läuft, wäre gelogen.
    if if A { number != 0 } else { matches!(number, 0 | 6 | 11) } {
        return NOT_SUPPORTED;
    }
    let (sheet, at, path) = part(this);
    let id = {
        let mut tree = sheet.lock();
        let at = make(&mut tree, at, path);
        let prefix = xml::split(tree.name(at)).0;
        let full = if prefix.is_empty() { kind.name.to_string() } else { format!("{prefix}:{}", kind.name) };
        let id = tree.element(&full);
        tree.append(at, id);
        if !A {
            let enabled = child(&mut tree, id, "Enabled");
            tree.set_text(enabled, "true");
        }
        if !kind.inner.is_empty() {
            let inner = child(&mut tree, id, kind.inner);
            // Was Windows von sich aus einträgt: jeden Tag, jede Woche, jeder Monat
            match number {
                2 | 3 => {
                    let every = child(&mut tree, inner, if number == 2 { "DaysInterval" } else { "WeeksInterval" });
                    tree.set_text(every, "1");
                }
                _ => {
                    if number == 5 {
                        for (list, one) in [("Weeks", "Week"), ("DaysOfWeek", "Sunday"), ("Months", "January")] {
                            let list = child(&mut tree, inner, list);
                            let one = child(&mut tree, list, one);
                            if tree.local(one) == "Week" {
                                tree.set_text(one, "1");
                            }
                        }
                    }
                    let months = child(&mut tree, inner, "Months");
                    for month in MONTHS.iter().take(if number == 4 { 12 } else { 0 }) {
                        child(&mut tree, months, month);
                    }
                }
            }
        }
        id
    };
    hand_out((kind.table)(), kind.kinds, Thing::Part(sheet.clone(), id, &[]), result)
}
unsafe extern "system" fn remove(this: *const Object, number: Variant) -> u32 {
    let (sheet, at, path) = part(this);
    let mut tree = sheet.lock();
    let all = members_of(&tree, at, path);
    let Some(&id) = number.number().and_then(|number| usize::try_from(number).ok()).and_then(|number| all.get(number.wrapping_sub(1))) else { return INVALID };
    tree.detach(id);
    OK
}
unsafe extern "system" fn clear(this: *const Object) -> u32 {
    let (sheet, at, path) = part(this);
    let mut tree = sheet.lock();
    for id in members_of(&tree, at, path) {
        tree.detach(id);
    }
    OK
}
static TRIGGERS_TABLE: Table<13> = table(&[&[count as *const (), item::<false> as *const (), NO, create::<false> as *const (), remove as *const (), clear as *const ()]]);
static ACTIONS_TABLE: Table<17> = table(&[&[count as *const (), item::<true> as *const (), NO], &[get_text::<{ F::ActionsText as usize }> as *const (), NO],
    &[create::<true> as *const (), remove as *const (), clear as *const ()], f!(text Context)]);

/// Die ganze Beschreibung
static DEFINITION_TABLE: Table<21> = table(&[f!(inner INFO), f!(inner TRIGGERS), f!(inner SETTINGS), f!(text Data), f!(inner PRINCIPAL), f!(inner ACTIONS),
    &[get_all as *const (), put_all as *const ()]]);
static DEFINITION: [Guid; 1] = [guid(0xf5bc_8fc5, 0x536d, 0x4f77, [0xb8, 0x52, 0xfb, 0xc1, 0x35, 0x6f, 0xde, 0xb6])];
pub unsafe fn definition(tree: Tree, result: *mut usize) -> u32 {
    let Some(root) = tree.root() else { return INVALID };
    hand_out((&raw const DEFINITION_TABLE).cast(), &DEFINITION, Thing::Part(Arc::new(Mutex::new(tree)), root, &[]), result)
}
/// Text einer Beschreibung, wenn es eine von hier ist
pub unsafe fn definition_text(object: *const Object) -> Option<String> {
    if object.is_null() || (*object).table != (&raw const DEFINITION_TABLE).cast() {
        return None;
    }
    let (sheet, root, _) = part(object);
    // Beim Schreiben trägt Windows die Zeiten zum Leerlauf ein, und zwar auch in die Beschreibung selbst.
    let mut tree = {
        let mut tree = sheet.lock();
        if let Some(id) = walk(&tree, root, INNERS[IDLE].path) {
            for (name, usual) in [("Duration", "PT10M"), ("WaitTimeout", "PT1H")] {
                if tree.child(id, name).is_none() {
                    let new = child(&mut tree, id, name);
                    tree.set_text(new, usual);
                }
            }
        }
        tree.clone()
    };
    // Geleertes steht nicht im Text.
    let all: Vec<Id> = tree.below(root).collect();
    for id in all {
        let name = tree.local(id);
        if tree.is_element(id) && tree.children(id).is_empty() && FIELDS.iter().any(|field| field.path.last() == Some(&name)) {
            tree.detach(id);
        }
    }
    Some(format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n{}", tree.write(root, Some(("\r\n", "  ")))))
}
unsafe extern "system" fn get_all(this: *const Object, result: *mut *mut u16) -> u32 {
    give(definition_text(this).as_deref(), result)
}
/// Ersetzt alles. Objekte aus der alten Fassung zeigen danach auf Stellen, die nicht mehr dazugehören, wie bei Windows.
unsafe extern "system" fn put_all(this: *const Object, value: *const u16) -> u32 {
    const MALFORMED: u32 = 0x8004_131a;
    const NOT_A_TASK: u32 = 0x8004_1316;
    let Ok(new) = xml::parse(&text(value), false) else { return MALFORMED };
    let Some(from) = new.root().filter(|&root| new.local(root) == "Task") else { return NOT_A_TASK };
    let (sheet, root, _) = part(this);
    let mut tree = sheet.lock();
    for id in tree.children(root).to_vec() {
        tree.detach(id);
    }
    for (name, _) in tree.attributes(root).to_vec() {
        tree.remove_attribute(root, &name);
    }
    for (name, value) in new.attributes(from) {
        tree.set_attribute(root, name, value);
    }
    if let Kind::Element { name, .. } = tree.kind_mut(root) {
        *name = new.name(from).into();
    }
    for &id in new.children(from) {
        let copy = tree.copy_from(&new, id, true);
        tree.append(root, copy);
    }
    OK
}
