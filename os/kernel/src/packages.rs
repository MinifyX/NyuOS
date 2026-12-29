// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete (MSIX): Der Kernel gibt nur den Auftrag, die Arbeit macht `pakete.exe`. Was dabei gilt, steht in `paket::install`.
//!
//! Noch kann niemand ein Paket installieren: Erst muss es eine Karte geben, auf der der Benutzer zustimmt. Bis dahin gibt es `install` und
//! `remove` nur im Selbsttest.
use crate::{fat, helper, println, scheduler::Mutex, security::Token, time::SECOND};
use alloc::string::String;
#[cfg(feature = "selftest")]
use alloc::format;

/// Hier liest jeder, und nur das System schreibt.
const FOLDER: &str = r"C:\Programme\WindowsApps";
/// Ein großes Spiel braucht auf einem langsamen Laufwerk so lange.
const PATIENCE: u64 = 3600 * SECOND;
/// Immer nur einer, sonst räumte der eine weg, was der andere gerade ablegt.
static BUSY: Mutex<()> = Mutex::new(());

/// Was herauskam, oder warum es nicht ging
fn ask(order: &str, patience: u64) -> Result<String, String> {
    const ROOM: u32 = 1 << 17;
    let _busy = BUSY.lock();
    let answer = helper::run("pakete", order.as_bytes(), Token::system(), patience, ROOM, false).map_err(|status| String::from(status.text()))?;
    let text = String::from_utf8(answer).unwrap_or_default();
    match text.split_at_checked(1) {
        Some(("+", full)) => Ok(full.into()),
        Some(("-", reason)) => Err(reason.into()),
        _ => Err("Das Installieren wurde abgebrochen.".into()),
    }
}
/// Nach dem Einschalten: Vielleicht ging mitten im Installieren der Strom aus.
#[cfg_attr(feature = "selftest", allow(dead_code))]
pub fn clean_up() {
    if fat::owner(FOLDER).is_none() {
        return;
    }
    if let Err(reason) = ask("aufräumen", PATIENCE) {
        println!("Reste von Paketen bleiben liegen: {reason}");
    }
}
/// `who` muss das Paket selbst lesen dürfen, denn geöffnet wird es im Namen des Systems.
#[cfg(feature = "selftest")]
fn install(path: &str, who: &Token, patience: u64) -> Result<String, String> {
    let text = |status: nt::Status| String::from(status.text());
    fat::open_as(&path.encode_utf16().collect::<alloc::vec::Vec<_>>(), Some(who), &fat::Request::reading()).map_err(text)?;
    fat::make_shown(FOLDER).map_err(text)?;
    ask(&format!("installieren\n{path}"), patience)
}
#[cfg(feature = "selftest")]
fn remove(full: &str) -> Result<String, String> {
    ask(&format!("entfernen\n{full}"), PATIENCE)
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::{selftest::disk::open, time::MILLISECOND};
    use alloc::vec::Vec;
    use nt::{access::*, Status};
    let user = Token::user();
    let put = |name: &str| install(&format!(r"C:\Test\{name}.msix"), &user, PATIENCE);
    let names = || {
        let mut all = Vec::new();
        open(FOLDER).unwrap().list(|name, _| {
            all.push(String::from_utf16_lossy(name.text()));
            false
        }).unwrap();
        all.retain(|name| name != "." && name != "..");
        all
    };
    let refused = |result: Result<String, String>, wanted: &str| assert!(result.as_ref().is_err_and(|text| text.contains(wanted)), "{wanted}: {result:?}");

    let old = put("gut").unwrap();
    assert!(old.starts_with("NyuOS.Pruefung_1.2.3.4_x64__") && names().len() == 2, "{old}: {:?}", names());
    let program = format!(r"{FOLDER}\{old}\Programm.exe");
    assert!(open(&program).unwrap().load().unwrap() == b"kein Programm, nur Text. ".repeat(8000));
    // Lesen darf jeder, ändern nicht einmal ein Administrator, und die Marke fälscht auch niemand.
    let path = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    for who in [Token::user(), Token::admin()] {
        let ask = |text: &str, access: u32, disposition: u32| {
            fat::open_as(&path(text), Some(&who), &fat::Request { access, disposition, ..fat::Request::reading() }).map(drop)
        };
        assert!(ask(&program, FILE_READ_DATA, nt::FILE_OPEN).is_ok());
        for (text, access, disposition) in [(&*program, FILE_WRITE_DATA, nt::FILE_OPEN), (&program, DELETE, nt::FILE_OPEN), (&program, WRITE_DAC, nt::FILE_OPEN),
            (&format!(r"{FOLDER}\{old}.fertig"), DELETE, nt::FILE_OPEN), (&format!(r"{FOLDER}\Fremd.fertig"), FILE_WRITE_DATA, nt::FILE_CREATE)] {
            assert!(ask(text, access, disposition) == Err(Status::ACCESS_DENIED), "{text} {access:x}: {:?}", ask(text, access, disposition));
        }
    }
    refused(put("gut"), "schon installiert");
    refused(put("ohne"), "nicht unterschrieben");
    refused(put("neu"), "NyuOS.Rahmen");
    refused(put("fehlt"), "");
    let frame = put("rahmen").unwrap();
    let new = put("neu").unwrap();
    assert!(names().len() == 4 && !names().iter().any(|name| name.starts_with(&*old)), "{:?}", names());
    refused(put("gut"), "neuere Fassung 1.3.0.0");
    refused(remove(&frame), "braucht dieses Paket noch");
    remove(&new).unwrap();
    remove(&frame).unwrap();
    refused(remove(&frame), "nicht installiert");
    assert!(names().is_empty(), "{:?}", names());

    // Mittendrin beendet: Danach ist es ganz da oder gar nicht.
    let mut cut = 0;
    for step in 0.. {
        let result = install(r"C:\Test\bund.msixbundle", &user, (20 + step * 15) * MILLISECOND);
        let left = names().len();
        clean_up();
        let after = names().len();
        assert!(after == 0 || after == 2, "{:?}", names());
        if let Ok(full) = result {
            assert!(after == 2 && open(&format!(r"{FOLDER}\{full}\Programm.exe")).unwrap().size() == 200_000);
            break;
        }
        cut += usize::from(left == 1);
        assert!(step < 1000, "Es kommt nie ans Ende");
        if after == 2 {
            remove(names().iter().find(|name| !name.ends_with(".fertig")).unwrap()).unwrap();
        }
    }
    remove(names().iter().find(|name| !name.ends_with(".fertig")).unwrap()).unwrap();
    assert!(names().is_empty());
    println!("Pakete: OK ({cut} halbe weggeräumt)");
}
