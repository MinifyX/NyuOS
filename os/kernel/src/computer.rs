// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Name des PCs. Hier steht er für alle: Programme, Netz und Umgebung fragen immer hier nach, und eine Änderung gilt sofort.
//!
//! Gespeichert ist er in der Registry, dort wo Windows ihn auch hat. Schreiben dürfen dorthin nur Administratoren, und was sie dort von
//! Hand ändern, gilt wie bei Windows ab dem nächsten Start.
use crate::{events, fat, firewall, identity, println, process::Process, rights, scheduler::Mutex};
use alloc::{format, string::String, vec};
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
