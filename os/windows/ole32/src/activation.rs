// SPDX-License-Identifier: GPL-2.0-or-later
//! Klassen der Windows Runtime. Man fragt mit ihrem Namen nach einer Fabrik, und die macht Objekte oder kann selbst schon alles.
//! Zuerst gilt, was das Programm selbst angemeldet hat, dann was NyuOS mitbringt, dann die Bibliotheken aus der Registry.
use crate::{classes::{self, entry, home, value, Home, NOT_INITIALIZED}, passing::everywhere, runtime::{text, Header}, trouble::originate, *};
use alloc::{format, string::String, vec::Vec};
use client::Mutex;
use com::{query, release, NO_INTERFACE, OK};

const FACTORY: Guid = guid(0x35, 0, 0, SYSTEM);

type Maker = unsafe extern "system" fn(nt::Word, *mut nt::Word) -> u32;
struct Offer {
    cookie: usize,
    name: Vec<u16>,
    maker: Maker,
    home: Home,
}
struct Offers {
    all: Vec<Offer>,
    next: usize,
}
static OFFERS: Mutex<Offers> = Mutex::new(Offers { all: Vec::new(), next: 1 });

/// Das Programm bringt Klassen selbst mit und nennt zu jedem Namen eine Funktion, die ihre Fabrik holt.
#[bridge::export]
pub unsafe extern "system" fn RoRegisterActivationFactories(names: *const nt::Word, makers: *const Maker, count: u32, cookie: *mut u64) -> u32 {
    if cookie.is_null() || names.is_null() || makers.is_null() || count == 0 {
        return INVALID_ARGUMENT;
    }
    cookie.write(0);
    let Some(home) = home() else { return NOT_INITIALIZED };
    let new: Vec<_> = (0..count as usize).map(|at| (text(names.add(at).read() as usize as *const Header).to_vec(), makers.add(at).read())).collect();
    // Wie Windows: Ein Name muss in der Registry stehen, das Programm liefert nur die Fabrik dazu.
    if new.iter().any(|(name, _)| listed(&String::from_utf16_lossy(name)).is_none()) {
        return CLASS_NOT_REGISTERED;
    }
    let mut offers = OFFERS.lock();
    let number = offers.next;
    offers.next += 1;
    offers.all.extend(new.into_iter().map(|(name, maker)| Offer { cookie: number, name, maker, home }));
    cookie.write(number as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn RoRevokeActivationFactories(cookie: u64) {
    OFFERS.lock().all.retain(|offer| offer.cookie as u64 != cookie);
}

/// Was NyuOS selbst mitbringt
fn built_in(name: &str) -> Option<u64> {
    match name {
        "Windows.Foundation.PropertyValue" => Some(values::factory()),
        "Windows.Management.Deployment.PackageManager" => Some(parcels::factory()),
        "Windows.System.Threading.ThreadPool" => Some(later::factory()),
        "Windows.UI.Shell.TaskbarManager" => Some(pinned::managers()),
        "Windows.ApplicationModel.Package" => Some(pinned::packages()),
        "Windows.ApplicationModel.LimitedAccessFeatures" => Some(pinned::features()),
        "Windows.Storage.UserDataPaths" => Some(pinned::paths()),
        _ => name.strip_prefix("Windows.Data.Json.").and_then(json::factory),
    }
}
const MACHINE: u64 = 0x8000_0002;
/// Wo eine Klasse in der Registry steht und wie man sie bekommt
unsafe fn listed(name: &str) -> Option<(String, u32)> {
    // Ein `\` führte in der Registry woanders hin.
    if name.is_empty() || name.contains(['\\', '\0']) {
        return None;
    }
    let path = format!(r"Software\Microsoft\WindowsRuntime\ActivatableClassId\{name}");
    classes::number(MACHINE, &path, "ActivationType").map(|how| (path, how))
}
/// Eine Klasse aus der Registry. Anmelden kann sie dort nur, wer Administratorrechte hat.
unsafe fn library(class: *const Header, name: &str, home: Home) -> Result<u64, u32> {
    let (path, how) = listed(name).ok_or(CLASS_NOT_REGISTERED)?;
    let file = value(MACHINE, &path, "DllPath").filter(|file| !file.is_empty()).ok_or(CLASS_NOT_REGISTERED)?;
    // 0 heißt im selben Programm. Klassen in einem eigenen Programm gibt es noch nicht.
    if how != 0 {
        return Err(CLASS_NOT_REGISTERED);
    }
    // 0: überall, 1: nur wo ein Thread seine Objekte allein bedient, 2: nur im gemeinsamen Apartment
    match (classes::number(MACHINE, &path, "Threading").unwrap_or(0), home) {
        (0, _) | (1, Home::Single(_)) | (2, Home::Free) => {}
        _ => return Err(NO_INTERFACE),
    }
    let get = entry(file, c"DllGetActivationFactory")?;
    let mut factory = 0;
    let answer = bridge::call!(get; unsafe extern "system" fn(*const Header, *mut u64) -> u32; class, &mut factory);
    if (answer as i32) < 0 { Err(answer) } else if factory == 0 { Err(com::FAILED) } else { Ok(factory) }
}
unsafe fn factory(class: *const Header) -> Result<u64, u32> {
    let home = home().ok_or(NOT_INITIALIZED)?;
    let wanted = text(class);
    if wanted.is_empty() {
        return Err(INVALID_ARGUMENT);
    }
    // Rufen ohne die Sperre: Die Funktion gehört dem Programm und darf selbst nach Klassen fragen.
    let own = OFFERS.lock().all.iter().find(|offer| offer.name == wanted).map(|offer| (offer.maker, offer.home));
    if let Some((maker, from)) = own {
        let mut made: nt::Word = 0;
        let answer = maker(class as usize as nt::Word, &mut made);
        let made = client::sign(made);
        if (answer as i32) < 0 || made == 0 {
            return Err(if (answer as i32) < 0 { answer } else { com::FAILED });
        }
        // Angemeldet in einem anderen Thread: Nur was überall benutzt werden darf, kommt mit.
        if from != home && !everywhere(made) {
            release(made);
            return Err(NO_INTERFACE);
        }
        return Ok(made);
    }
    let name = String::from_utf16_lossy(wanted);
    match built_in(&name) {
        Some(factory) => Ok(factory),
        None => library(class, &name, home),
    }
}
#[bridge::export]
pub unsafe extern "system" fn RoGetActivationFactory(class: *const Header, interface: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || interface.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    match factory(class) {
        Ok(factory) => {
            let answer = query(factory, interface, result);
            release(factory);
            answer
        }
        Err(error) => {
            originate(error, text(class));
            error
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn RoActivateInstance(class: *const Header, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    let mut factory = 0;
    result.write(0);
    let answer = RoGetActivationFactory(class, &FACTORY, &mut factory);
    if (answer as i32) < 0 {
        return answer;
    }
    let answer = bridge::call!(com::address(factory, 6); unsafe extern "system" fn(u64, *mut u64) -> u32; factory, result);
    release(factory);
    answer
}
/// Eine Zahl für das Apartment dieses Threads
#[bridge::export]
pub unsafe extern "system" fn RoGetApartmentIdentifier(result: *mut nt::Full) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(match home() {
        None => 0,
        Some(Home::Free) => 1,
        // Nummern von Threads sind nie 1.
        Some(Home::Single(thread)) => thread.into(),
    });
    if result.read() == 0 { NOT_INITIALIZED } else { OK }
}

/// Ein Verweis, den jeder Thread auflösen darf. Ohne Stellvertreter geht das nur für Objekte, die selbst überall benutzt werden dürfen.
#[bridge::export]
pub unsafe extern "system" fn RoGetAgileReference(options: u32, interface: *const Guid, object: u64, result: *mut u64) -> u32 {
    if result.is_null() || interface.is_null() || object == 0 || options > 1 {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    if home().is_none() {
        return NOT_INITIALIZED;
    }
    if !everywhere(object) {
        return NO_INTERFACE;
    }
    let mut wanted = 0;
    let answer = query(object, interface, &mut wanted);
    if (answer as i32) < 0 {
        return answer;
    }
    result.write(reference::new(wanted));
    OK
}
mod reference {
    use super::*;
    use crate::object::{self, find, hold, leave, owner, Face, Head};
    use alloc::boxed::Box;
    const REFERENCE: Guid = guid(0xc03f_6a43, 0x65a4, 0x9818, [0x98, 0x7e, 0xe0, 0xb8, 0x10, 0xd2, 0xa6, 0xf2]);
    /// `IAgileReference`
    #[repr(C)]
    struct Reference {
        head: Head,
        object: u64,
    }
    static TABLE: com::Table<4> = com::Table([find as *const (), hold as *const (), leave as *const (), resolve as *const ()]);
    static CLASS: object::Class = object::Class { name: "", kinds: &[(REFERENCE, 0)], modern: true, free };
    unsafe fn free(head: *mut Head) {
        release(Box::from_raw(head.cast::<Reference>()).object);
    }
    pub fn new(object: u64) -> u64 {
        let table = (&raw const TABLE).cast();
        let made = Box::leak(Box::new(Reference { head: Head::new(&CLASS, [table, core::ptr::null(), core::ptr::null()]), object }));
        made.head.face(0)
    }
    #[bridge::callback]
    unsafe extern "system" fn resolve(this: *const Face, kind: *const Guid, result: *mut u64) -> u32 {
        if result.is_null() || kind.is_null() {
            return INVALID_ARGUMENT;
        }
        query((*owner::<Reference>(this)).object, kind, result)
    }
}
