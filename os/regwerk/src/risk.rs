// SPDX-License-Identifier: GPL-2.0-or-later
//! Was man sich genauer ansehen sollte. Das ist ein Hinweis, kein Urteil: Auch gute Programme tragen sich im Autostart ein.
use crate::{Change, What};
use alloc::string::String;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// Startet von selbst
    Start,
    Services,
    Safety,
    /// Womit sich Dateien und Programme öffnen
    Opening,
    /// Löscht einen Schlüssel weit oben, in dem viel steckt
    Large,
}
impl Risk {
    pub fn text(self) -> &'static str {
        match self {
            Risk::Start => "Startet etwas von selbst",
            Risk::Services => "Ändert Dienste oder Treiber",
            Risk::Safety => "Ändert Einstellungen zur Sicherheit",
            Risk::Opening => "Ändert, womit sich Dateien oder Programme öffnen",
            Risk::Large => "Löscht einen großen Bereich",
        }
    }
}
const START: [&str; 9] = [r"\currentversion\run", r"\currentversion\policies\explorer\run", r"\winlogon", r"\image file execution options", r"\silentprocessexit", r"\active setup\installed components",
    r"\currentversion\windows", r"\session manager\appcertdlls", r"\currentversion\explorer\startupapproved"];
const SAFETY: [&str; 12] = [r"\policies", r"\windows defender", r"\control\lsa", r"\control\securityproviders", r"\firewallpolicy", r"\systemcertificates", r"\safeboot", r"\security center", r"\smartscreen",
    r"\zonemap", r"\deviceguard", r"\nyuos\schutz"];

pub fn risk(change: &Change) -> Option<Risk> {
    // Wer einen Schlüssel nur nennt, ändert noch nichts, außer er wird ein Dienst.
    let key: String = change.key.to_lowercase();
    // `\run` meint auch `\runonce` und alles darunter.
    let has = |part: &&str| key.contains(*part);
    let deep = key.split('\\').count();
    if change.what == What::DropKey && (deep <= 3 || key.starts_with("hkey_classes_root") && deep <= 2) {
        return Some(Risk::Large);
    }
    if key.contains(r"\services\") && key.starts_with(r"hkey_local_machine\system\") {
        return Some(Risk::Services);
    }
    if change.what == What::Key {
        return None;
    }
    if SAFETY.iter().any(has) && !key.contains(r"\policies\explorer\run") {
        return Some(Risk::Safety);
    }
    if START.iter().any(has) {
        return Some(Risk::Start);
    }
    let classes = key.starts_with("hkey_classes_root") || key.contains(r"\software\classes");
    let opens = key.ends_with(r"\command") || key.contains(r"\shellex") || key.contains(r"\inprocserver32") || key.contains(r"\localserver32") || deep <= 4 && key.rsplit('\\').next().is_some_and(|last| last.starts_with('.'));
    let path = key.ends_with(r"\environment") && change.name().is_some_and(|name| ["path", "pathext", "comspec"].iter().any(|one| one.eq_ignore_ascii_case(name)));
    (classes && opens || path).then_some(Risk::Opening)
}
