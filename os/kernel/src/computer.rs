// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Name des PCs. Hier steht er für alle: Programme, Netz und Umgebung fragen immer hier nach, und eine Änderung gilt sofort.
//!
//! Gespeichert ist er in der Registry, dort wo Windows ihn auch hat. Schreiben dürfen dorthin nur Administratoren, und was sie dort von
//! Hand ändern, gilt wie bei Windows ab dem nächsten Start.
use crate::{events, fat, firewall, identity, interrupts, println, process::Process, rights, scheduler::Mutex, time};
use alloc::{format, string::String, vec, vec::Vec};
use core::arch::x86_64::__cpuid;
use netz::computer::{is_valid, short as short_of, USUAL};
use nt::Status;

const NAMES: &str = r"\Windows\Registry\System\CurrentControlSet\Control\ComputerName";
const NET: &str = r"\Windows\Registry\System\CurrentControlSet\Services\Tcpip\Parameters";

/// Leer, solange noch nichts gelesen ist
static NAME: Mutex<String> = Mutex::new(String::new());

pub fn init() {
    let stored = |key: &str, name: &str| fat::text_value(&format!(r"C:{key}\={name}"), None).filter(|name| is_valid(name));
    let name = stored(NET, "NV Hostname").or_else(|| stored(&format!(r"{NAMES}\ComputerName"), "ComputerName")).unwrap_or_else(|| USUAL.into());
    // Fehlt etwas oder passt es nicht zusammen, stimmt es danach wieder. Von einem Startmedium geht es auch ohne.
    let _ = save(&name);
    *NAME.lock() = name;
    let _ = describe_cores();
}
/// Programs read here which processor this is, one key per core. Node.js knows no cores at all without it.
fn describe_cores() -> Result<(), Status> {
    const KEY: &str = r"\Windows\Registry\Hardware\Description\System\CentralProcessor";
    const MEGAHERTZ: &str = "%7eMHz";
    let (vendor, identifier, name) = processor();
    let megahertz = (time::to_cycles(time::SECOND) / 1_000_000) as u32;
    let count = interrupts::core_count();
    for core in 0..count {
        let key = format!(r"{KEY}\{core}");
        for (value, text) in [("Identifier", &identifier), ("ProcessorNameString", &name), ("VendorIdentifier", &vendor)] {
            if fat::text_value(&format!(r"C:{key}\={value}"), None).as_ref() != Some(text) {
                fat::set_text_value(&key, value, text)?;
            }
        }
        // As the registry names it on the drive, see `nt::registry`. It is measured anew at every start and always a little different. That alone is not worth writing.
        if fat::number_value(&format!(r"C:{key}\={MEGAHERTZ}")).is_none_or(|old| old.abs_diff(megahertz) > megahertz / 100) {
            fat::set_number_value(&key, MEGAHERTZ, megahertz)?;
        }
    }
    // This drive may have been in a PC with more cores.
    for core in count.. {
        let key = format!(r"C:{KEY}\{core}");
        if fat::text_value(&format!(r"{key}\=Identifier"), None).is_none() {
            return Ok(());
        }
        for value in ["ProcessorNameString", "VendorIdentifier", MEGAHERTZ, "Identifier"] {
            fat::discard(&format!(r"{key}\={value}"))?;
        }
        fat::discard(&key)?;
    }
    Ok(())
}
/// Maker, family and name, in the words of Windows
fn processor() -> (String, String, String) {
    let text = |words: &[u32]| {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).take_while(|&byte| byte != 0).collect();
        String::from(String::from_utf8_lossy(&bytes).trim())
    };
    let (first, version) = (__cpuid(0), __cpuid(1).eax);
    let vendor = text(&[first.ebx, first.edx, first.ecx]);
    let (base, more) = (version >> 8 & 15, version >> 4 & 15);
    let family = if base == 15 { base + (version >> 20 & 255) } else { base };
    let model = if base == 6 || base == 15 { more | (version >> 16 & 15) << 4 } else { more };
    let kind = if vendor == "GenuineIntel" { "Intel64" } else { "AMD64" };
    let identifier = format!("{kind} Family {family} Model {model} Stepping {}", version & 15);
    let name = if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
        text(&[2, 3, 4].map(|leaf| __cpuid(0x8000_0000 + leaf)).iter().flat_map(|part| [part.eax, part.ebx, part.ecx, part.edx]).collect::<Vec<_>>())
    } else { identifier.clone() };
    (vendor, identifier, name)
}
pub fn name() -> String {
    let name = NAME.lock();
    if name.is_empty() { USUAL.into() } else { name.clone() }
}
/// Der kurze Name für alte Programme, höchstens 15 Zeichen in Großbuchstaben
pub fn short() -> String {
    short_of(&name())
}
/// Schreibt nur, was anders dort steht.
fn save(name: &str) -> Result<(), Status> {
    let short = short_of(name);
    let (now, next) = (format!(r"{NAMES}\ActiveComputerName"), format!(r"{NAMES}\ComputerName"));
    for (key, value, text) in [(&next[..], "ComputerName", &short[..]), (&now, "ComputerName", &short), (NET, "Hostname", name), (NET, "Domain", ""), (NET, "NV Hostname", name)] {
        if fat::text_value(&format!(r"C:{key}\={value}"), None).as_deref() != Some(text) {
            fat::set_text_value(key, value, text)?;
        }
    }
    Ok(())
}
/// Ein Administrator gibt dem PC einen neuen Namen, oder die Einstellungen, wenn der Benutzer das bestätigt.
pub fn rename(caller: &Process, new: &str) -> Result<(), Status> {
    if !caller.token.is_admin() && !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    if !is_valid(new) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    rights::for_change(caller, format!("Dem PC den Namen {new} geben"))?;
    let mut name = NAME.lock();
    if *name == new {
        return Ok(());
    }
    if let Err(status) = save(new) {
        // Sonst stünde an der einen Stelle der neue und an der anderen der alte.
        let _ = save(&name);
        return Err(status);
    }
    let old = core::mem::replace(&mut *name, new.into());
    drop(name);
    println!("Der PC heißt jetzt {new}.");
    events::add(events::SYSTEM, events::INFORMATION, events::kind::RENAMED, Some(&caller.token), vec![old, new.into()]);
    // In einem privaten Netz erfährt ihn auch der Router gleich.
    identity::changed();
    Ok(())
}
