// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows-Programm, das unsere Bibliotheken so benutzt wie ein fremdes. Jede Abweichung
//! beendet es mit einer Meldung.
#![no_std]
#![no_main]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
use client as _; // Speicher und Panik

mod adapters;
mod agent;
mod api;
mod assoc;
mod autostart;
mod cabs;
mod bin;
mod drives;
mod commands;
mod compound;
mod container;
mod copying;
mod setup;
mod jobs;
mod joins;
mod tokens;
mod usual;
#[allow(clashing_extern_declarations)]
mod regions;
#[allow(clashing_extern_declarations)]
mod lettering;
mod rarer;
mod native;
mod reach;
#[allow(clashing_extern_declarations)]
mod pictures;
#[allow(clashing_extern_declarations)]
mod objects;
#[allow(clashing_extern_declarations)]
mod remains;
mod remote;
mod desktops;
mod detours;
#[allow(clashing_extern_declarations)]
mod direct;
mod policies;
mod firmware;
#[path = "../../einstellungen/src/hardware.rs"]
mod hardware;
mod clipboard;
mod com;
mod columns;
mod controls;
mod crt;
mod daemons;
mod dragging;
#[cfg_attr(target_arch = "x86", path = "exceptions_32.rs")]
mod exceptions;
mod fields;
mod files;
mod icons;
mod large;
mod lists;
mod manager;
mod shares;
mod ending;
mod eventlog;
mod privileges;
mod hive;
mod letters;
mod net;
mod old;
mod certs;
mod ciphers;
mod inet;
mod installs;
#[allow(clashing_extern_declarations)]
mod ink;
#[allow(clashing_extern_declarations)]
mod paragraphs;
mod options;
mod order;
mod sspi;
mod urls;
mod elder;
mod fence;
mod fibers;
mod narrows;
mod odds;
mod packed;
mod papers;
mod placing;
mod stubs;
mod pipes;
mod processes;
mod shield;
mod virus;
mod kept_keys;
mod vault;
mod richdata;
mod richtext;
mod rights;
mod roaming;
mod disguise;
mod emblem;
mod lent;
mod level;
mod typing;
mod arrays;
mod shapes;
mod scripts;
mod coined;
mod vacant;
mod wholes;
mod convert;
#[allow(clashing_extern_declarations)]
mod curves;
/// Jede Datei nennt die Punkte und Rechtecke der gdi32, wie es dort am besten passt.
#[allow(clashing_extern_declarations)]
mod mapping;
mod rounding;
mod messages;
mod automation;
mod basis;
mod gaps;
mod honest;
mod helpers;
mod kernel_mode;
mod vulkan;
mod crowd;
mod linger;
mod updater;
/// Nennt die Uhren des Vorrats mit einfachen Zahlen, `crowd` mit ihrer Umgebung.
#[allow(clashing_extern_declarations)]
mod music;
mod setups;
mod webview;
mod borrowed;
mod embedded;
mod panes;
mod pakete;
mod named;
mod ground;
mod cycles;
mod images;
mod owned;
mod calm;
mod dead;
mod hotkey;
mod erkennen;
#[path = "../../einstellungen/src/guess.rs"]
mod guess;
mod joined;
mod outlet;
mod swaps;
mod bygone;
mod words;
mod dom;
#[allow(clashing_extern_declarations)]
mod codecs;
#[allow(clashing_extern_declarations)]
mod dotnet;
mod fern;
mod guise;
mod heirs;
mod hints;
mod planer;
mod variables;
mod facts;
mod keyrights;
mod mnemonic;
mod depth;
mod holders;
mod whole;
mod policy;
mod alive;
mod called_off;
mod shown;
mod modes;
mod places;
mod scale;
mod services;
mod sound;
mod spelling;
mod standing;
mod slashes;
mod streams;
mod strgc;
mod system;
mod task;
mod threads;
mod shortcuts;
mod winrt;
mod unloading;
mod watch;
mod wide;
mod windows;

use alloc::{string::String, vec::Vec};
use api::*;

#[macro_export]
macro_rules! say {
    ($($text:tt)*) => { $crate::print(alloc::format!("{}\n", format_args!($($text)*))) };
}
pub fn print(text: String) {
    unsafe {
        let mut used = 0;
        WriteFile(GetStdHandle(-11i32 as u32), text.as_ptr(), text.len() as u32, &mut used, 0);
        assert!(used as usize == text.len());
    }
}
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Vergleicht Zeile für Zeile mit dem, was dieselbe Prüfung unter Windows ausgegeben hat.
fn same(seen: &str, wanted: &str) {
    let wrong: Vec<_> = seen.lines().zip(wanted.lines()).filter(|(seen, wanted)| seen != wanted).collect();
    wrong.iter().for_each(|(seen, wanted)| say!("{seen}\n  statt: {wanted}"));
    assert!(wrong.is_empty() && seen.lines().count() == wanted.lines().count(), "{} Zeilen anders", wrong.len());
}
/// Was ein 32-Bit-Programm stattdessen sieht. Gemessen am selben Programm auf echtem Windows. Fragen, die Windows dort nur
/// ablehnt, weil sein Umrechner sie nicht kennt, beantwortet NyuOS wie mit 64 Bit.
fn narrow(wanted: &str, changes: &[(&str, &str)]) -> String {
    let mut text = String::from(wanted);
    if api::WORD == 4 {
        for (wide, narrow) in changes {
            assert!(text.contains(wide), "{wide}");
            text = text.replace(wide, narrow);
        }
    }
    text
}
/// Gezeichnetes: Stellen dürfen um einen Punkt abweichen, Windows rechnet mit weniger Stellen. Kleine Zahlen sind meist Ergebnisse
/// und müssen stimmen. Mit 32 Bit vergisst Windows die Fehler der gdi32 aus dem Kernel, NyuOS nennt sie auch dort.
fn drawn(seen: &str, wanted: &str) {
    let plain = |text: &str| {
        let mut parts = text.split("Fehler ");
        let first = String::from(parts.next().unwrap_or_default());
        parts.fold(first, |all, part| all + "Fehler" + part.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    let (seen, wanted) = if api::WORD == 4 { (plain(seen), plain(wanted)) } else { (seen.into(), wanted.into()) };
    let seen: Vec<&str> = seen.lines().zip(wanted.lines()).map(|(seen, wanted)| if nearly(seen, wanted) { wanted } else { seen }).chain(seen.lines().skip(wanted.lines().count())).collect();
    same(&seen.join("\n"), &wanted);
}
/// Bis auf Zahlen gleich, und die höchstens um 1 daneben
fn nearly(mut seen: &str, mut wanted: &str) -> bool {
    let number = |text: &mut &str| {
        let (digits, rest) = text.split_at(text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len()));
        *text = rest;
        digits.parse::<i64>().unwrap_or(-1)
    };
    let word = |text: &mut &str| {
        let (word, rest) = text.split_at(text.find(|c: char| c.is_ascii_digit()).unwrap_or(text.len()));
        *text = rest;
        String::from(word)
    };
    while !seen.is_empty() || !wanted.is_empty() {
        let (a, b) = (number(&mut seen), number(&mut wanted));
        if word(&mut seen) != word(&mut wanted) || a != b && (a.min(b) < 3 || (a - b).abs() > 1) {
            return false;
        }
    }
    true
}
/// Einfacher Zufall, bei jedem Lauf gleich.
pub struct Random(pub u64);
impl Random {
    pub fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = String::from_utf8_lossy(base::text::slice(GetCommandLineA())).into_owned();
    let mode = line.split_once(' ').map_or("", |(_, rest)| rest.trim());
    if let Some(guard) = mode.strip_prefix("schutz-fremd ") {
        virus::stranger(guard.parse().unwrap());
        return 0;
    }
    if let Some(how) = mode.strip_prefix("schutz-dateien ") {
        virus::change(how);
        return 0;
    }
    if let Some(state) = mode.strip_prefix("schutz-ordner ") {
        virus::guarded(state == "frei");
        return 0;
    }
    if let Some(library) = mode.strip_prefix("laden ") {
        let name: Vec<u8> = library.bytes().chain([0]).collect();
        let module = LoadLibraryA(name.as_ptr());
        if module != 0 {
            GetProcAddress(module, c"memcpy".as_ptr().cast());
            GetProcAddress(module, 5 as *const u8);
        }
        say!("{library}: {module:x}, Fehler {}", GetLastError());
        return 0;
    }
    if let Some(library) = mode.strip_prefix("ablehnen ") {
        let name: Vec<u8> = library.bytes().chain([0]).collect();
        assert!(LoadLibraryA(name.as_ptr()) == 0 && GetLastError() == 193, "{library} geladen");
        return 0;
    }
    if let Some(rest) = mode.strip_prefix("oeffnen ") {
        return assoc::opened(rest);
    }
    if let Some(what) = mode.strip_prefix("briefe-helfer ") {
        return letters::helper(what);
    }
    if let Some(window) = mode.strip_prefix("briefe-verborgen ") {
        return letters::seek(window);
    }
    if let Some(window) = mode.strip_prefix("briefe-fremd ") {
        return letters::stranger(window);
    }
    if let Some(missing) = mode.strip_prefix("leitung-kind ") {
        return pipes::echo(missing);
    }
    if let Some(id) = mode.strip_prefix("prozesse-fremd ") {
        processes::foreign(id);
        return 0;
    }
    if let Some(name) = mode.strip_prefix("autostart-") {
        autostart::started(name);
        return 0;
    }
    if let Some(name) = mode.strip_prefix("befehle-") {
        commands::run(name);
        return 0;
    }
    if let Some(wanted) = mode.strip_prefix("rechte ") {
        rights::run(wanted);
        return 0;
    }
    if mode == "erben-kind" {
        return heirs::child();
    }
    if mode == "pseudokonsole-liest" {
        return shown::child();
    }
    if mode.starts_with("token-") {
        return tokens::child(mode);
    }
    if mode.starts_with("desk-kind") {
        return desktops::child(mode);
    }
    if let Some(rest) = mode.strip_prefix("gast ") {
        return embedded::child(rest);
    }
    if let Some(rest) = mode.strip_prefix("flaeche ") {
        return panes::child(rest);
    }
    if let Some(rest) = mode.strip_prefix("nachbar ") {
        return borrowed::child(rest);
    }
    if mode.starts_with("regel ") {
        return policies::child(mode);
    }
    if mode.starts_with("container ") {
        return container::child(mode);
    }
    // Läuft auch ohne Konsole, also ohne Meldung am Ende
    if let Some(others) = mode.strip_prefix("agent-kind ") {
        agent::inside_child(others);
        return 0;
    }
    if mode == "fremd-ende" {
        return remote::child(mode);
    }
    if mode.starts_with("job-") {
        return jobs::child(mode);
    }
    if let Some(letter) = mode.strip_prefix("orte-ansehen ") {
        places::look(letter);
        return 0;
    }
    if let Some(letter) = mode.strip_prefix("orte-programme ") {
        places::programs(letter);
        return 0;
    }
    if let Some(names) = mode.strip_prefix("dienst ") {
        return daemons::serve(names);
    }
    if let Some(step) = mode.strip_prefix("com-probe-") {
        com::library(step);
        return 0;
    }
    match mode {
        "prozesse" => processes::run(),
        "entladen" => {
            same(&unloading::run(r"C:\Test"), include_str!("unloading.txt"));
            say!("Entladen: OK");
        }
        "verknuepfungen" => {
            // In C:\Test darf ein Benutzer nicht schreiben.
            let mut buffer = [0u8; 300];
            let used = api::GetTempPathA(300, buffer.as_mut_ptr()) as usize;
            let home = alloc::format!("{}verknuepfungen", String::from_utf8_lossy(&buffer[..used]));
            assert!(api::CreateDirectoryA(alloc::format!("{home}\0").as_ptr(), 0) != 0, "Prüfordner");
            same(&shortcuts::run(&home), include_str!("shortcuts.txt"));
            say!("Verknüpfungen: OK");
        }
        "tokens" => {
            same(&usual::run(), include_str!("usual.txt"));
            same(&tokens::run(), include_str!("tokens.txt"));
            same(&privileges::run(), include_str!("privileges.txt"));
            say!("Tokens: OK");
        }
        "ereignisse" => {
            // Erst schreiben, damit es auch etwas zu lesen gibt
            eventlog::written();
            same(&eventlog::run(), include_str!("eventlog.txt"));
            say!("Ereignisse: OK");
        }
        "altes" => {
            same(&old::run(), include_str!("old.txt"));
            say!("Altes: OK");
        }
        "zertifikate" => {
            same(&certs::run(), include_str!("certs.txt"));
            certs::here();
            say!("Zertifikate: OK");
        }
        "abrufen" => {
            same(&(inet::run() + &urls::run() + &order::run() + &sspi::run()), concat!(include_str!("inet.txt"), include_str!("urls.txt"), include_str!("order.txt"), include_str!("sspi.txt")));
            say!("Abrufen: OK");
        }
        "verschluesseln" => {
            same(&(ciphers::run() + &shield::run()), concat!(include_str!("ciphers.txt"), include_str!("shield.txt")));
            say!("Verschlüsselung: OK");
        }
        "schluessel" => {
            // Was es auch in `bcrypt` nicht gibt, sagt NyuOS hier offen.
            let mut wanted = narrow(include_str!("vault.txt"), &[("Provider Handle: 8 Bytes", "Provider Handle: 4 Bytes")]);
            for (windows, own) in [
                ("kann DSA: 0\n", "kann DSA: 80090029\n"),
                ("kann DH: 0\n", "kann DH: 80090029\n"),
                ("kann ECDSA_P521: 0\n", "kann ECDSA_P521: 80090029\n"),
                ("kann ECDH_P521: 0\n", "kann ECDH_P521: 80090029\n"),
                ("kann 3DES: 0\n", "kann 3DES: 80090029\n"),
                ("  Liste 0: 0 25 RSA 3 14 0 DH 4 8 0 DSA 5 10 0 ECDH 4 18 0 ECDH_P256 4 18 0 ECDH_P384 4 18 0 ECDH_P521 4 18 0 ECDSA 5 10 0 ECDSA_P256 5 10 0 ECDSA_P384 5 10 0 ECDSA_P521 5 10 0 AES 1 1 0 RC2 1 1 0 3DES 1 1 0 DES 1 1 0 DESX 1 1 0 3DES_112 1 1 0 SP800_108_CTR_HMAC 7 40 0 SP800_56A_CONCAT 7 40 0 PBKDF2 7 40 0 CAPI_KDF 7 40 0 ML-DSA 5 10 0 Composite-ML-DSA 5 10 0 ML-KEM 8 80 0 Composite-ML-KEM 8 80 0", "  Liste 0: 0 8 RSA 3 14 0 ECDH 4 18 0 ECDH_P256 4 18 0 ECDH_P384 4 18 0 ECDSA 5 10 0 ECDSA_P256 5 10 0 ECDSA_P384 5 10 0 AES 1 1 0"),
                ("  Liste 1: 0 6 AES 1 1 0 RC2 1 1 0 3DES 1 1 0 DES 1 1 0 DESX 1 1 0 3DES_112 1 1 0", "  Liste 1: 0 1 AES 1 1 0"),
                ("  Liste 8: 0 5 DH 4 8 0 ECDH 4 18 0 ECDH_P256 4 18 0 ECDH_P384 4 18 0 ECDH_P521 4 18 0", "  Liste 8: 0 3 ECDH 4 18 0 ECDH_P256 4 18 0 ECDH_P384 4 18 0"),
                ("  Liste 16: 0 8 RSA 3 14 0 DSA 5 10 0 ECDSA 5 10 0 ECDSA_P256 5 10 0 ECDSA_P384 5 10 0 ECDSA_P521 5 10 0 ML-DSA 5 10 0 Composite-ML-DSA 5 10 0", "  Liste 16: 0 7 RSA 3 14 0 ECDH 4 18 0 ECDH_P256 4 18 0 ECDH_P384 4 18 0 ECDSA 5 10 0 ECDSA_P256 5 10 0 ECDSA_P384 5 10 0"),
            ] {
                assert!(wanted.contains(windows), "{windows}");
                wanted = wanted.replace(windows, own);
            }
            same(&vault::run(), &wanted);
            say!("Schlüssel: OK");
            kept_keys::run();
        }
        "codecs-zeigen" => crate::print(codecs::run()),
        "dotnet-zeigen" => crate::print(dotnet::run()),
        "dom" => same(&dom::run(), include_str!("dom.txt")),
        "einbau" => {
            installs::run();
            say!("Installieren: OK");
        }
        "einbau-allein" => installs::alone(),
        "einbau-fenster" | "einbau-nein" | "einbau-ja" | "einbau-weg" => installs::asked(&mode[7..]),
        "paketdatenbank" => {
            same(&pakete::run(), include_str!("pakete.txt"));
            say!("Paketdatenbanken: OK");
        }
        "kleinigkeiten" => {
            same(&odds::run(), include_str!("odds.txt"));
            same(&compound::run(), include_str!("compound.txt"));
            same(&compound::more::run(), include_str!("compound/more.txt"));
            same(&guise::run(), include_str!("guise.txt"));
            same(&hints::run(), include_str!("hints.txt"));
            hints::shown();
            same(&detours::run(), include_str!("detours.txt"));
            same(&standing::run(), include_str!("standing.txt"));
            same(&slashes::run(), include_str!("slashes.txt"));
            // Die oberste Wurzel lässt sich hier nicht öffnen, und ein Strich am Ende bleibt nicht im Namen.
            let roots = ["Registry"].map(|name| (alloc::format!("NtOpenKey {name}: 0 Key"), alloc::format!("NtOpenKey {name}: c00000bb ")));
            let ours = roots.iter().fold(String::from(include_str!("hive.txt")), |text, (windows, own)| text.replace(windows, own))
                .replace("0 2 \"\\\\eins\\\\\"", "0 2 \"\\\\eins\"");
            same(&hive::run(), &narrow(&ours, &[("\\MACHINE\\Software", "\\MACHINE\\Software\\WOW6432Node")]));
            same(&streams::run(), include_str!("streams.txt"));
            #[cfg(target_pointer_width = "64")]
            same(&stubs::run(), include_str!("stubs.txt"));
            #[cfg(target_pointer_width = "32")]
            same(&stubs::run(), include_str!("stubs_32.txt"));
            same(&placing::run(), include_str!("placing.txt"));
            same(&elder::run(), include_str!("elder.txt"));
            elder::shared();
            same(&fibers::run(), include_str!("fibers.txt"));
            same(&narrows::run(), include_str!("narrows.txt"));
            same(&basis::run(), include_str!("basis.txt"));
            same(&bygone::run(), include_str!("bygone.txt"));
            same(&words::run(), include_str!("words.txt"));
            packed::run();
            same(&gaps::run(), include_str!("gaps.txt"));
            same(&updater::run(), include_str!("updater.txt"));
            same(&setups::run(), include_str!("setups.txt"));
            same(&webview::run(), include_str!("webview.txt"));
            same(&roaming::run(), include_str!("roaming.txt"));
            same(&level::run(), include_str!("level.txt"));
            same(&disguise::run(), include_str!("disguise.txt"));
            same(&emblem::run(), include_str!("emblem.txt"));
            same(&lent::run(), include_str!("lent.txt"));
            same(&typing::run(), include_str!("typing.txt"));
            same(&borrowed::run(), include_str!("borrowed.txt"));
            say!("Kleinigkeiten 1: OK");
        }
        "kleinigkeiten-2" => {
            same(&embedded::run(), include_str!("embedded.txt"));
            same(&panes::run(), include_str!("panes.txt"));
            same(&music::run(), include_str!("music.txt"));
            setups::dropped();
            same(&named::run(), include_str!("named.txt"));
            same(&calm::run(), include_str!("calm.txt"));
            same(&dead::run(), include_str!("dead.txt"));
            same(&hotkey::run(), include_str!("hotkey.txt"));
            erkennen::run();
            same(&joined::run(), include_str!("joined.txt"));
            same(&outlet::run(), include_str!("outlet.txt"));
            same(&swaps::run(), include_str!("swaps.txt"));
            swaps::emojis();
            same(&cycles::run(), include_str!("cycles.txt"));
            same(&images::run(), include_str!("images.txt"));
            same(&owned::run(), include_str!("owned.txt"));
            same(&ground::run(), include_str!("ground.txt"));
            same(&honest::run(), include_str!("honest.txt"));
            same(&kernel_mode::run(), include_str!("kernel_mode.txt"));
            same(&vulkan::run(), include_str!("vulkan.txt"));
            vulkan::driver();
            helpers::run();
            same(&rarer::run(), include_str!("rarer.txt"));
            same(&native::run(), include_str!("native.txt"));
            same(&reach::run(), include_str!("reach.txt"));
            same(&heirs::run(), include_str!("heirs.txt"));
            same(&crowd::run(), include_str!("crowd.txt"));
            same(&codecs::run(), include_str!("codecs.txt"));
            same(&dotnet::run(), include_str!("dotnet.txt"));
            #[cfg(target_pointer_width = "64")]
            dotnet::without_runtime();
            say!("Kleinigkeiten 2: OK");
        }
        mode if mode.starts_with("hintergrund ") => hints::stay(&mode[12..]),
        "nachbarn" => {
            let took = borrowed::near();
            say!("Nachbarn: OK ({took} ms)");
        }
        "drucken" => papers::run(),
        "zeichnen" => {
            drawn(&curves::run(), include_str!("curves.txt"));
            drawn(&mapping::run(), include_str!("mapping.txt"));
            drawn(&regions::run(), include_str!("regions.txt"));
            drawn(&remains::run(), include_str!("remains.txt"));
            drawn(&objects::run(), include_str!("objects.txt"));
            drawn(&lettering::run(), include_str!("lettering.txt"));
            drawn(&pictures::run(), include_str!("pictures.txt"));
            say!("Zeichnen: OK");
        }
        "direct2d" => {
            ink::alike(&direct::run(), include_str!("direct.txt"), direct::MOST);
            say!("Direct2D: OK");
        }
        "direct2d-zeigen" => crate::print(direct::run()),
        "absatz" => {
            ink::alike(&paragraphs::run(), include_str!("paragraphs.txt"), paragraphs::MOST);
            say!("Absätze: OK");
        }
        "absatz-zeigen" => crate::print(paragraphs::run()),
        "kurven-zeigen" => crate::print(curves::run()),
        "abbildung-zeigen" => crate::print(mapping::run()),
        "reste-zeigen" => crate::print(remains::run()),
        "objekte-zeigen" => crate::print(objects::run()),
        "bilder-zeigen" => crate::print(pictures::run()),
        "seltenes-zeigen" => crate::print(rarer::run()),
        "unten-zeigen" => crate::print(native::run()),
        "schrift-zeigen" => crate::print(lettering::run()),
        "bereiche-zeigen" => crate::print(regions::run()),
        "zertifikate-zeigen" => crate::print(certs::run()),
        "altes-zeigen" => crate::print(old::run()),
        "desktops" => {
            same(&desktops::run(), include_str!("desktops.txt"));
            same(&fence::run(), include_str!("fence.txt"));
            say!("Eigene Desktops: OK");
        }
        "regeln" | "regeln-wirkung" => {
            let wanted = narrow(include_str!("policies.txt"), &[("ASLR: 0x7 0x5", "ASLR: 0x3 0x1"), ("ASLR: 0x5", "ASLR: 0x1")]);
            let (values, effects) = wanted.split_at(wanted.find("ohne, dll").unwrap());
            if mode == "regeln" { same(&policies::values(), values) } else { same(&policies::effects(), effects) }
            policies::still_missing();
            say!("Schutzregeln: OK");
        }
        "listen" => {
            same(&lists::run(), &narrow(include_str!("lists.txt"), &[("122 [40, 32,", "122 [20, 32,")]));
            say!("Zugriffslisten: OK");
        }
        "container" => {
            same(&container::run(), include_str!("container.txt"));
            say!("AppContainer: OK");
        }
        "fremd" => {
            let changes = [("vorn 8d, hinten c3", "vorn 8b, hinten 4"), ("in Code ja, 4 Bytes", "in Code ja, 8 Bytes"), ("vorher 0x1, ja, 4 Bytes", "vorher 0x1, ja, 8 Bytes"),
                ("schreiben in Code: ja, 4 Bytes", "schreiben in Code: ja, 8 Bytes"), ("im Kernel: Fehler 998, 0 Bytes, vorn ee", "im Kernel: Fehler 299, 0 Bytes, vorn ee"),
                ("0x512340000", "0x12340000")];
            same(&remote::run(), &narrow(include_str!("remote.txt"), &changes));
            say!("Fremder Speicher: OK");
        }
        "jobs" => {
            same(&jobs::run(), include_str!("jobs.txt"));
            say!("Jobs: OK");
        }
        "dienst-protokoll" => return daemons::protocol(),
        // So startet COM den Server.
        "fern" | "fern -Embedding" | "fern einzeln -Embedding" => {
            same(&fern::run(), include_str!("fern.txt"));
            assert_eq!(fern::BY_HAND.load(core::sync::atomic::Ordering::Relaxed), 0, "COM hat den Server nicht selbst gestartet");
        }
        "fern-dienst" => return daemons::fern_service(),
        "fern-dienst-nutzen" => {
            daemons::fern_create();
            fern::service(|| daemons::fern_process());
        }
        "fern-dienst-fremd" => fern::service_stranger(),
        "fern-dienst-weg" => {
            daemons::fern_delete();
            fern::service_end();
        }
        "planer" => {
            same(&planer::run(), include_str!("planer.txt"));
            planer::own();
        }
        "planer-fremd" => planer::stranger(),
        "planer-danach" => planer::after(),
        "planer-warten" => planer::wait(),
        "dienste-verwalten" => daemons::manage(),
        "dienste-werkzeuge" => daemons::tools(),
        "dienste-fremd" => daemons::stranger(),
        "dienste-danach" => daemons::after(),
        "dienste-fragen" => {
            same(&services::look(), &narrow(include_str!("services.txt"), &[("Config2 2: Fehler 122 64", "Config2 2: Fehler 122 44"),
                ("Config2 6: Fehler 122 138", "Config2 6: Fehler 122 134"), ("Config2 8: Fehler 122 24", "Config2 8: Fehler 122 12")]));
            say!("Dienste fragen: OK");
        }
        "name-fremd" => named::stranger(),
        "name" => named::change(),
        "com-admin" => com::elevated(),
        "com" => {
            same(&com::run(), include_str!("com.txt"));
            say!("COM: OK");
        }
        "winrt" => {
            same(&winrt::run(), include_str!("winrt.txt"));
            say!("WinRT: OK");
        }
        "json" => {
            same(&winrt::json(), include_str!("winrt/json.txt"));
            say!("Json: OK");
        }
        "schreibweise" => {
            same(&spelling::run(), include_str!("spelling.txt"));
            say!("Schreibweise: OK");
        }
        "menuetasten" => {
            same(&mnemonic::run(), include_str!("mnemonic.txt"));
            say!("Tasten in Menüs: OK");
        }
        "tiefe" => {
            same(&depth::run(), include_str!("depth.txt"));
            say!("Stapel: OK");
        }
        "abbrechen" => {
            same(&called_off::run(), include_str!("called_off.txt"));
            say!("Abbrechen: OK");
        }
        "lebenszeichen" => {
            same(&alive::run(), include_str!("alive.txt"));
            say!("Lebenszeichen: OK");
        }
        "richtlinien" => {
            same(&policy::run(), include_str!("policy.txt"));
            say!("Richtlinien: OK");
        }
        "stat" => {
            same(&whole::run(), include_str!("whole.txt"));
            say!("Alles zur Datei: OK");
        }
        "platzhalter" => {
            same(&holders::run(), include_str!("holders.txt"));
            say!("Platzhalter: OK");
        }
        "pseudokonsole" => {
            same(&shown::run(), include_str!("shown.txt"));
            say!("Pseudokonsole: OK");
        }
        "gehalten" => {
            same(&winrt::kept(), include_str!("winrt/kept.txt"));
            say!("COM ohne Anmeldung: OK");
        }
        "paketliste" => {
            same(&winrt::parcels(), include_str!("winrt/parcels.txt"));
            say!("Pakete suchen: OK");
        }
        "angeheftet" => {
            same(&winrt::pinned(), include_str!("winrt/pinned.txt"));
            say!("Anheften: OK");
        }
        "signaturen" => {
            signaturen::tests::run();
            say!("Signaturen: OK");
        }
        "schutz" => virus::run(),
        // Ist selbst ein Fund und wartet, bis der Virenschutz es beendet.
        "schutz-netz" => net::many(),
        "schutz-last" => loop {
            core::hint::spin_loop();
        },
        // Legt ohne Pause Threads an, während der Kernel es anhält.
        "schutz-faeden" => {
            // Sie leben lange genug, dass der Kernel einen sieht, der ihm entwischt ist.
            unsafe extern "system" fn nap(_: nt::Word) -> u32 {
                api::Sleep(5);
                0
            }
            // Nie mehr als 32 zugleich, sonst geht der kleinen VM der Speicher aus.
            let mut threads = [0; 32];
            for at in (0..threads.len()).cycle() {
                unsafe {
                    if threads[at] != 0 {
                        api::WaitForSingleObject(threads[at], u32::MAX);
                        api::CloseHandle(threads[at]);
                    }
                    threads[at] = api::CreateThread(0, 0, nap, 0, 0, core::ptr::null_mut());
                }
            }
        }
        "schutz-warten" => loop {
            unsafe { client::kernel32::Sleep(1000) }
        },
        "autostart" => autostart::run(),
        "kopieren" => copying::run(),
        "orte" => places::run(),
        "orte-anlegen" => places::fill(),
        "papierkorb" => bin::run(),
        "laufwerke" => drives::run(),
        "einrichtung" => setup::run(),
        "einrichten" => setup::install(),
        "einrichten-helfer" => setup::helper(),
        "einrichten-betrieb" => setup::operate(),
        "dateimanager" => manager::run(),
        "dateivorschau" => manager::previews(),
        "dateiarchive" => manager::foreign_archives(),
        "freigaben" => shares::run(),
        "freigaben-still" => shares::silent(),
        "firmware" => {
            let table = firmware::run();
            firmware::broken(&table, &mut Random(0x5eed_1234));
            firmware::lists(&mut Random(0x5eed_4321));
        }
        "symbole" => {
            icons::run();
            icons::broken(&mut Random(0x5eed_1234));
        }
        "prozesse-kind" => processes::child(),
        "rechte-hoch" => return rights::elevated(),
        "leitungen" => pipes::run(),
        "ton" => sound::run(),
        "leitung-haengt" => return pipes::hang(),
        "leitung-gemeinsam" => return pipes::shared(),
        "leitung-halb" => return pipes::halved(),
        "leitung-gruss" => {
            say!("Gruss aus dem Kind");
            return 0;
        }
        "leitung-admin" => pipes::admin(),
        "leitung-fremd" => pipes::not_admin(),
        "leitung-admin2" => pipes::other_admin(),
        "briefe" => letters::run(),
        "ablage" => clipboard::put(),
        "felder" => fields::run(),
        "felder-zeigen" => fields::show(),
        "assistent" => fields::show_wizard_page(),
        "bausteine" => controls::run(),
        "bausteine-zeigen" => controls::show(),
        "kalender-monate" => fields::show_calendar(0),
        "kalender-jahr" => fields::show_calendar(1),
        "ziehen" => dragging::run(),
        "verweilen" => linger::run(),
        "ziehen-zeigen" => dragging::show(false),
        "ziehen-halten" => dragging::show(true),
        "spalten" => columns::run(),
        "spalten-zeigen" => columns::show(false),
        "spalten-ziehen" => columns::show(true),
        "richedit" => richtext::run(),
        "richedit-zeigen" => richtext::show(),
        "richedit-ziehen" => richtext::show_drag(),
        "richedit-tabelle" => richtext::show_table(),
        "richedit-seite" => richtext::show_page(),
        "ablage-lesen" => clipboard::read(),
        "ablage-kaputt" => clipboard::broken(),
        "feiner" => scale::run(),
        "modi" => modes::run(),
        "wechsel" => modes::change(),
        "schirme" => modes::screens(),
        "zweiter" => modes::second(),
        "gross" => large::run(),
        "ende-ja" => ending::run(1),
        "schnell" => ending::quick(),
        "seiten" => ending::sides(),
        "ende-sperre" => ending::while_waking(),
        "ende-nein" => ending::run(0),
        "ende-offen" => ending::run(2),
        "gross-defekt" => large::broken(),
        "briefe-vorn" => letters::forward(),
        "briefe-warten" => letters::wait(),
        "zuordnung" => assoc::run(),
        "zuordnung-admin" => assoc::admin(),
        "zuordnung-weg" => assoc::remove(),
        "speicher" => memory(),
        "threads" => threads::run(),
        "ausnahmen" => {
            exceptions::run();
            wide::run();
        }
        "dateien" => files::run(),
        "meldungen" => watch::run(),
        "texte" => texts(),
        "system" => system::run(),
        "strgc" => strgc::run(),
        "strgc-ende" => strgc::end(),
        "registry-fremd" => system::foreign(),
        "crt" => {
            crt::run();
            same(&rounding::run(), include_str!("rounding.txt"));
            same(&arrays::run(), include_str!("arrays.txt"));
            same(&convert::run(), include_str!("convert.txt"));
            same(&shapes::run(), include_str!("shapes.txt"));
            same(&joins::run(), include_str!("joins.txt"));
            same(&scripts::run(), include_str!("scripts.txt"));
            same(&coined::run(), include_str!("coined.txt"));
            same(&vacant::run(), include_str!("vacant.txt"));
            same(&wholes::run(), include_str!("wholes.txt"));
            same(&cabs::run(), include_str!("cabs.txt"));
            same(&facts::run(), &narrow(include_str!("facts.txt"), &[(r"Windows\\System32\\", r"Windows\\SysWOW64\\")]));
            same(&keyrights::run(), include_str!("keyrights.txt"));
            same(&automation::run(), include_str!("automation.txt"));
            same(&options::run(), &narrow(include_str!("options.txt"), &[(", 8 Byte", ", 4 Byte")]));
            same(&messages::run(), &narrow(include_str!("messages.txt"), &[("\"%1!p!\": 16 0 \"00000000000000FF\" / 16 0 \"00000000000000FF\"\n", ""), ("\"%1!I64x!\": 2 0 \"ff\" / 2 0 \"ff\"\n", "")]));
        }
        "agent-vorbereiten" => agent::prepare(),
        "agent-draussen" => agent::outside(),
        "agent-nachbar" => agent::neighbour(),
        "agent-netz" => agent::online(),
        "agent-fragt" => agent::asking(),
        "agent-entzug" => agent::revoked(),
        "agent-viele" => agent::many(),
        "agent-speicher" => agent::greedy(),
        mode if mode.starts_with("agent-drin ") => agent::inside(&mode[11..]),
        "winsock" => net::run(),
        "netz-nein" => net::denied(),
        "netz" => net::outside(),
        "netz-server" => net::serve(),
        "netz-widerruf" => net::revoked(),
        "fenster" => windows::run(),
        "ring" => windows::show_ring(),
        "haengt" => windows::hang(),
        "rahmen" => windows::show_frame(),
        "frage" => task::show(),
        "doppelt" => {
            let block = HeapAlloc(GetProcessHeap(), 0, 100);
            HeapFree(GetProcessHeap(), 0, block);
            HeapFree(GetProcessHeap(), 0, block);
        }
        "alt" => old_heap(),
        "ueberlauf" => {
            say!("{}", deep(1));
        }
        "absturz" => {
            (0x1234 as *mut u8).write_volatile(1);
        }
        "wirft" => RaiseException(0xe012_3456, 0, 0, core::ptr::null()),
        "filter" => {
            SetUnhandledExceptionFilter(exceptions::last_filter as *const () as usize);
            RaiseException(0xe012_3456, 0, 0, core::ptr::null());
        }
        // Der erste Thread kehrt zurück, während andere noch laufen.
        "ende" => {
            threads::before_end();
            return 77;
        }
        "eingabe" => crt::echo(),
        "tasten" => crt::keys(),
        "einzeln" => crt::strokes(),
        _ => {
            say!("Unbekannt: {line}");
            return 1;
        }
    }
    say!("{mode}: OK");
    0
}
#[allow(unconditional_recursion)]
fn deep(n: u64) -> u64 {
    let block = core::hint::black_box([n; 100]);
    deep(n + 1) + block[n as usize % 100]
}

unsafe fn memory() {
    let heap = GetProcessHeap();
    let own = HeapCreate(0, 0, 0);
    assert!(own != 0 && own != heap);
    // Mono legt seinen Code in einen Heap, der ausführbar sein muss. Ein gewöhnlicher ist es nie.
    let code = HeapCreate(0x4_0000, 0, 0);
    for size in [16, 300_000] {
        let protection = |heap: u64| api::region(0, HeapAlloc(heap, 0, size) as u64)[4] >> 32;
        assert!(protection(code) == 0x40 && protection(own) == 4);
    }
    let run = HeapAlloc(code, 0, 16);
    run.copy_from_nonoverlapping([0xb8, 7, 0, 0, 0, 0xc3].as_ptr(), 6);
    assert!(core::mem::transmute::<*mut u8, extern "C" fn() -> i32>(run)() == 7);
    assert!(HeapDestroy(code) != 0);
    let mut random = Random(0x1234_5678_9abc);
    let mut blocks: Vec<(*mut u8, usize, u8)> = Vec::new();
    let check = |&(block, size, mark): &(*mut u8, usize, u8)| {
        let bytes = core::slice::from_raw_parts(block, size);
        assert!(bytes.iter().all(|&b| b == mark), "Block von {size} Bytes überschrieben");
        assert!(HeapSize(own, 0, block) == size && block as usize % 16 == 0);
    };
    for round in 0..6000u32 {
        let size = match random.below(20) {
            0 => random.below(2 << 20),
            1..=4 => random.below(40_000),
            _ => random.below(1100),
        } as usize;
        let mark = round as u8 | 1;
        if blocks.len() < 200 || random.below(2) == 0 {
            if blocks.len() > 300 {
                continue;
            }
            let block = HeapAlloc(own, 8, size);
            assert!(!block.is_null());
            assert!(core::slice::from_raw_parts(block, size).iter().all(|&b| b == 0), "nicht mit 0 gefüllt");
            block.write_bytes(mark, size);
            blocks.push((block, size, mark));
        } else {
            let at = random.below(blocks.len() as u64) as usize;
            let entry = blocks[at];
            check(&entry);
            if random.below(2) == 0 {
                let new = HeapReAlloc(own, 8, entry.0, size);
                assert!(!new.is_null());
                let bytes = core::slice::from_raw_parts(new, size);
                let kept = entry.1.min(size);
                assert!(bytes[..kept].iter().all(|&b| b == entry.2) && bytes[kept..].iter().all(|&b| b == 0));
                new.write_bytes(mark, size);
                blocks[at] = (new, size, mark);
            } else {
                assert!(HeapFree(own, 0, entry.0) == 1);
                blocks.swap_remove(at);
            }
        }
    }
    blocks.iter().for_each(check);
    // Klassengrenzen: Jede Größe muss wirklich Platz haben.
    for size in (0..5000).chain([65535, 65536, 65537, 262_143, 262_144, 262_145]) {
        let (a, b) = (HeapAlloc(own, 0, size), HeapAlloc(own, 0, size));
        a.write_bytes(1, size);
        b.write_bytes(2, size);
        assert!(core::slice::from_raw_parts(a, size).iter().all(|&x| x == 1), "Größe {size}");
        HeapFree(own, 0, a);
        HeapFree(own, 0, b);
    }
    assert!(HeapDestroy(own) == 1);
    assert!(HeapAlloc(heap, 0, usize::MAX - 5).is_null() && HeapAlloc(heap, 0, usize::MAX / 2 - 9).is_null());

    // Freigegebenes muss wieder verwendet werden: zusammen weit mehr, als der PC hat.
    for size in [4000, 300_000] {
        for _ in 0..(1usize << 30) / size {
            let block = core::hint::black_box(HeapAlloc(heap, 0, size));
            assert!(!block.is_null(), "Heap wächst immer weiter");
            HeapFree(heap, 0, block);
        }
    }

    // Ganze Seiten
    let pages = VirtualAlloc(0, 100_000, 0x3000, 4);
    assert!(pages != 0 && pages % 0x10000 == 0);
    let mut old = 0;
    assert!(VirtualProtect(pages + 4096, 1, 2, &mut old) == 1 && old == 4);
    let facts = region(0, pages + 5000);
    assert!(facts[0] == pages + 4096 && facts[1] == pages && facts[3] == 4096 && facts[4] == 0x1000 | 2 << 32);
    assert!(VirtualFree(pages, 5, 0x8000) == 0 && GetLastError() == 87);
    assert!(VirtualFree(pages, 0, 0x8000) == 1 && VirtualFree(pages, 0, 0x8000) == 0);
    let code = VirtualAlloc(0, 4096, 0x3000, 0x40);
    for value in 0..100u8 {
        (code as *mut [u8; 6]).write_volatile([0xb8, value, 0, 0, 0, 0xc3]); // mov eax, value; ret
        assert!(core::mem::transmute::<usize, extern "C" fn() -> u32>(code as usize)() == value.into());
    }
    assert!(region(0, code)[4] == 0x1000 | 0x40 << 32 && VirtualFree(code, 0, 0x8000) == 1);
    let pointer = 0x1234_5678;
    assert!(DecodePointer(EncodePointer(pointer)) == pointer && EncodePointer(pointer) != pointer);
}

unsafe fn texts() {
    let sample = "Grüße, 世界 🚀 ß";
    let units: Vec<u16> = sample.encode_utf16().collect();
    let needed = MultiByteToWideChar(65001, 0, sample.as_ptr(), sample.len() as i32, core::ptr::null_mut(), 0);
    assert!(needed as usize == units.len());
    let mut buffer = [0xffffu16; 40];
    assert!(MultiByteToWideChar(65001, 8, sample.as_ptr(), sample.len() as i32, buffer.as_mut_ptr(), 40) == needed);
    assert!(buffer[..units.len()] == units && buffer[units.len()] == 0xffff);
    assert!(MultiByteToWideChar(65001, 0, sample.as_ptr(), sample.len() as i32, buffer.as_mut_ptr(), needed - 1) == 0
        && GetLastError() == 122);
    assert!(MultiByteToWideChar(65001, 8, c"\xff".as_ptr().cast(), -1, buffer.as_mut_ptr(), 40) == 0
        && GetLastError() == 1113);
    assert!(MultiByteToWideChar(65001, 0, c"a\xffb".as_ptr().cast(), -1, buffer.as_mut_ptr(), 40) == 4
        && buffer[..4] == [97, 0xfffd, 98, 0]);
    assert!(MultiByteToWideChar(4711, 0, sample.as_ptr(), 1, buffer.as_mut_ptr(), 40) == 0 && GetLastError() == 87);
    let mut bytes = [0u8; 60];
    let mut replaced = -1;
    let null = core::ptr::null();
    assert!(WideCharToMultiByte(65001, 0, units.as_ptr(), units.len() as i32, bytes.as_mut_ptr(), 60, null,
        core::ptr::null_mut()) as usize == sample.len() && &bytes[..sample.len()] == sample.as_bytes());
    let euro = wide("€ü世");
    assert!(WideCharToMultiByte(1252, 0, euro.as_ptr(), -1, bytes.as_mut_ptr(), 60, null, &mut replaced) == 4);
    assert!(bytes[..4] == [0x80, 0xfc, b'?', 0] && replaced == 1);
    assert!(MultiByteToWideChar(1252, 0, bytes.as_ptr(), 2, buffer.as_mut_ptr(), 40) == 2 && buffer[..2] == euro[..2]);

    let mut upper = [0u16; 20];
    let from = wide("Äpfelß9");
    assert!(LCMapStringW(0x407, 0x200, from.as_ptr(), -1, upper.as_mut_ptr(), 20) == 8);
    assert!(upper[..8] == wide("ÄPFELß9")[..]);
    let compare = |flags, a: &str, b: &str| CompareStringW(0x407, flags, wide(a).as_ptr(), -1, wide(b).as_ptr(), -1);
    assert!(compare(0, "abc", "abd") == 1 && compare(0, "b", "a") == 3 && compare(1, "ÄB", "äb") == 2);
    assert!(compare(0, "a", "A") == 1 && compare(0, "a", "B") == 1);
    let mut types = [0u16; 4];
    assert!(GetStringTypeW(1, wide("A1 .").as_ptr(), 4, types.as_mut_ptr()) == 1);
    assert!(types.map(|t| t & 0x1ff) == [0x181, 0x84, 0x48, 0x10]);

    // Umgebung
    let mut small = [0u8; 60];
    assert!(GetEnvironmentVariableA(c"oS".as_ptr().cast(), small.as_mut_ptr(), 60) == 10 && small.starts_with(b"Windows_NT\0"));
    assert!(GetEnvironmentVariableA(c"OS".as_ptr().cast(), small.as_mut_ptr(), 10) == 11);
    assert!(GetEnvironmentVariableA(c"Fehlt".as_ptr().cast(), small.as_mut_ptr(), 60) == 0 && GetLastError() == 203);
    for i in 0..50u8 {
        let value = [b'0' + i / 10, b'0' + i % 10, 0];
        assert!(SetEnvironmentVariableA(c"Neu".as_ptr().cast(), value.as_ptr()) == 1);
        assert!(GetEnvironmentVariableA(c"NEU".as_ptr().cast(), small.as_mut_ptr(), 60) == 2 && small[..3] == value);
    }
    assert!(SetEnvironmentVariableA(c"Neu".as_ptr().cast(), null) == 1);
    assert!(GetEnvironmentVariableA(c"Neu".as_ptr().cast(), small.as_mut_ptr(), 60) == 0);
    assert!(GetEnvironmentVariableA(c"OS".as_ptr().cast(), small.as_mut_ptr(), 60) == 10);

    // Zeit: bekannte Tage, dann hin und zurück
    let mut parts = [0u16; 8];
    assert!(FileTimeToSystemTime(&0, &mut parts) == 1 && parts == [1601, 1, 1, 1, 0, 0, 0, 0]);
    assert!(FileTimeToSystemTime(&116_444_736_000_000_000, &mut parts) == 1 && parts == [1970, 1, 4, 1, 0, 0, 0, 0]);
    assert!(FileTimeToSystemTime(&125_963_423_999_990_000, &mut parts) == 1
        && parts == [2000, 2, 2, 29, 23, 59, 59, 999], "{parts:?}");
    let mut random = Random(99);
    for _ in 0..3000 {
        let time = random.below(900_000_000_000_000_000) / 10_000 * 10_000;
        let mut back = 0;
        assert!(FileTimeToSystemTime(&time, &mut parts) == 1 && SystemTimeToFileTime(&parts, &mut back) == 1);
        assert!(back == time, "{parts:?}");
    }
    assert!(SystemTimeToFileTime(&[2023, 2, 0, 29, 0, 0, 0, 0], &mut 0) == 0);

    // Zeitzone: die eigene und eine erfundene, 10 Stunden vor UTC mit Sommerzeit über den Jahreswechsel
    let mut zone = [0u8; 172];
    assert!(matches!(GetTimeZoneInformation(&mut zone), 1 | 2) && zone[..4] == (-60i32).to_le_bytes());
    assert!(SetLocalTime(&parts) == 0 && GetLastError() == 1314 && SetTimeZoneInformation(&zone) == 0 && GetLastError() == 1314);
    let mut south = zone;
    south[..4].copy_from_slice(&(-600i32).to_le_bytes());
    for (at, date) in [(68, [0u16, 4, 0, 1, 3, 0, 0, 0]), (152, [0, 10, 0, 1, 2, 0, 0, 0])] {
        date.iter().enumerate().for_each(|(i, part)| south[at + 2 * i..][..2].copy_from_slice(&part.to_le_bytes()));
    }
    for (zone, month, hour) in [(null.cast(), 1, 13), (null.cast(), 7, 14), (&raw const zone, 7, 14), (&raw const south, 1, 23),
        (&raw const south, 7, 22)] {
        let (time, mut local, mut back) = ([2026, month, 0, 15, 12, 0, 0, 0], [0; 8], [0; 8]);
        assert!(SystemTimeToTzSpecificLocalTime(zone, &time, &mut local) == 1 && local[4] == hour, "{local:?}");
        assert!(TzSpecificLocalTimeToSystemTime(zone, &local, &mut back) == 1 && back[4] == 12, "{back:?}");
    }

    // Bibliotheken
    let kernel32 = GetModuleHandleA(c"KERNEL32".as_ptr().cast());
    assert!(kernel32 != 0 && kernel32 == LoadLibraryA(c"kernel32.dll".as_ptr().cast()));
    // Dahinter steckt wie bei Windows die `kernelbase`.
    let base = GetModuleHandleA(c"kernelbase.dll".as_ptr().cast());
    assert!(base != 0 && base != kernel32 && LoadLibraryA(c"api-ms-win-core-file-l1-1-0.dll".as_ptr().cast()) == base);
    let own = GetProcAddress(kernel32, c"GetLastError".as_ptr().cast());
    assert!(own == GetLastError as *const () as u64 || own != 0);
    let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
    let forwarded = GetProcAddress(kernel32, c"HeapAlloc".as_ptr().cast());
    assert!(forwarded != 0 && forwarded == GetProcAddress(ntdll, c"RtlAllocateHeap".as_ptr().cast()));
    assert!(GetProcAddress(kernel32, c"GibtEsNicht".as_ptr().cast()) == 0 && GetLastError() == 127);
    // Notepad++ sucht so den Dunkelmodus, den es hier nicht gibt. Eine andere Funktion unter der Nummer brächte es zum Absturz.
    let looks = LoadLibraryA(c"uxtheme.dll".as_ptr().cast());
    assert!(looks != 0 && [49, 104, 106, 132, 133, 135, 136].iter().all(|number| GetProcAddress(looks, *number as *const u8) == 0));
    // The import library knows this one only by its number.
    assert!(GetProcAddress(looks, 47 as *const u8) != 0 && GetProcAddress(looks, 47 as *const u8) == GetProcAddress(looks, c"DrawThemeBackgroundEx".as_ptr().cast()));
    let shell = LoadLibraryA(c"shell32.dll".as_ptr().cast());
    assert!(GetProcAddress(shell, 680 as *const u8) == GetProcAddress(shell, c"IsUserAnAdmin".as_ptr().cast()) && GetProcAddress(shell, 681 as *const u8) == 0);
    assert!(LoadLibraryA(c"fehlt.dll".as_ptr().cast()) == 0 && GetLastError() == 126);
    assert!(LoadLibraryA(c"C:\\Willkommen.txt".as_ptr().cast()) == 0 && GetLastError() == 193);
    // Auch mit vollem Pfad. Was es für Drucker gibt, prüft `papers`.
    let spool = LoadLibraryA(c"C:\\Windows\\System32\\winspool.drv".as_ptr().cast());
    let list = GetProcAddress(spool, c"EnumPrintersA".as_ptr().cast());
    assert!(spool != 0 && spool == LoadLibraryA(c"winspool.drv".as_ptr().cast()) && list != 0);
    let list: unsafe extern "system" fn(u32, nt::Word, u32, nt::Word, u32, *mut u32, *mut u32) -> i32 = core::mem::transmute(list as usize);
    let (mut needed, mut count) = (9, 9);
    assert!(list(2, 0, 4, 0, 0, &mut needed, &mut count) == 0 && needed > 0 && count == 0 && GetLastError() == 122);
    let length = GetModuleFileNameA(0, bytes.as_mut_ptr(), 60) as usize;
    assert!(&bytes[..length] == br"C:\Programme\pruefung.exe");
    assert!(GetModuleFileNameA(0, bytes.as_mut_ptr(), 5) == 5 && GetLastError() == 122 && &bytes[..5] == b"C:\\P\0");
}

/// Läuft in einer Kopie, die sich als Programm für Windows XP ausgibt: Mit 32 Bit gibt es für falsches Freigeben nur einen Fehler, mit 64 endet es.
unsafe fn old_heap() {
    let heap = GetProcessHeap();
    let block = HeapAlloc(heap, 0, 200);
    let wrong = |done: bool, code: u32| assert!(!done && GetLastError() == code, "{done} {}", GetLastError());
    wrong(HeapFree(heap, 0, block.add(32)) != 0, 87);
    wrong(HeapSize(heap, 0, block.add(32)) != usize::MAX, 87);
    wrong(!HeapReAlloc(heap, 0, block.add(32), 300).is_null(), 998);
    for inside in [20, 24, 32] {
        wrong(LocalFree(block.add(inside)).is_null(), 6);
    }
    assert!(HeapFree(heap, 0, block) != 0);
    wrong(HeapFree(heap, 0, block) != 0, 87);
    wrong(LocalFree(block).is_null(), 6);
}
