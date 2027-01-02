// SPDX-License-Identifier: GPL-2.0-or-later
//! Was sich das Startmenü merkt, in der Registry des Benutzers. Die ist ein Ordner bei ihm: je Schlüssel ein Ordner, je Wert eine
//! Datei mit der Art und den Daten, genau wie `advapi32` sie anlegt. Gelesen und geschrieben wird mit seinen Rechten.
use crate::{accounts::{self, User}, alarm, care, sound, desktop::{news, start::{self, memory::{read_used, Memory, VALUES}}}, fat::{self, Request, Start}, scheduler::{self, Mutex}, security::Token,
    time::{self, MILLISECOND}, times};
use alloc::{format, string::String, vec::Vec};
use nt::{access::*, *};

const KEY: &str = r"Software\NyuOS\Startmenü";
/// Die Mitteilungen: die Liste, wer stumm ist und bis wann niemand gestört wird
const NEWS: &str = r"Software\NyuOS\Mitteilungen";
const NEWS_VALUES: [&str; 3] = ["Liste", "Stumm", "Nicht stören"];
/// Die Regler des Mixers
const SOUND: &str = r"Software\NyuOS\Ton";
const SOUND_VALUE: &str = "Regler";
/// Timer, Wecker und Stoppuhr
const CLOCK: &str = r"Software\NyuOS\Uhr";
const CLOCK_VALUE: &str = "Stand";
/// Davor steht der Tag seit 1601. So liest auch die „Uhr“ sie.
const TIMES_VALUE: &str = "Zeiten";
const CARE_VALUE: &str = "Wohl";
/// Hier merkt sich `shell32`, welche Dateien der Benutzer geöffnet hat.
const FILES: &str = "Dateien";
/// Steht hier eine 0, merkt sich NyuOS nichts zuletzt Benutztes. Den Schalter hat „Dateien“.
const SHOWN: &str = "Zuletzt benutzt";
/// REG_MULTI_SZ
const LIST: u32 = 7;
const MOST_LINES: usize = 1000;
/// Mehr zuletzt Benutztes braucht das Menü nicht, auch wenn manches davon schon angeheftet ist.
const MOST_RECENT: usize = 12;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
pub fn key(user: &User, own: &str) -> String {
    format!(r"{}\Registry\{own}", user.home())
}
/// Texte aus einem Wert, jeder endet mit einer 0. Was sonst darin steht, ist nicht von uns.
fn decode(data: &[u8]) -> Option<Vec<String>> {
    let (kind, text) = data.split_at_checked(4)?;
    if kind != LIST.to_le_bytes() {
        return None;
    }
    let units: Vec<u16> = text.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
    Some(units.split(|&unit| unit == 0).take_while(|text| !text.is_empty()).take(MOST_LINES).map(String::from_utf16_lossy).collect())
}
fn encode(lines: &[String]) -> Vec<u8> {
    let units = lines.iter().flat_map(|line| line.encode_utf16().chain([0])).chain([0]);
    LIST.to_le_bytes().into_iter().chain(units.flat_map(u16::to_le_bytes)).collect()
}
pub fn read(key: &str, name: &str, who: &Token) -> Option<Vec<String>> {
    decode(&super::files::open(&format!("{key}\\={name}"), who)?.load().ok()?)
}
/// Will der Benutzer sehen, was er zuletzt benutzt hat? Ab Werk ja.
fn shows_recent(key: &str, who: &Token) -> bool {
    let value = super::files::open(&format!("{key}\\={SHOWN}"), who).and_then(|file| file.load().ok());
    value.as_deref() != Some(&[4, 0, 0, 0, 0, 0, 0, 0])
}
/// Leert die Liste von `shell32`, falls etwas darin steht.
fn clear_files(key: &str, who: &Token) {
    if read(key, FILES, who).is_some_and(|lines| !lines.is_empty()) {
        let _ = write(key, FILES, &[], who); // Beim nächsten Mal wieder.
    }
}
/// Hat der Benutzer „Zuletzt benutzt“ gerade ausgeschaltet, soll das Menü es schon beim nächsten Öffnen nicht mehr zeigen.
pub fn heed_switch(user: &User, who: &Token) {
    if start::has_recent() && !shows_recent(&key(user, KEY), who) {
        start::forget_used(user.id);
        start::WANTED.signal();
    }
}
/// Erst daneben, dann tauschen, so liest niemand etwas Halbes.
pub fn write(key: &str, name: &str, lines: &[String], who: &Token) -> Result<(), Status> {
    let from = key.find(r"\Registry\").map_or(key.len(), |at| at + r"\Registry".len());
    write_file(from, key, &format!("={name}"), &encode(lines), who)
}
/// The same for any file. Folders are made where they are missing, but only behind the first `from` bytes.
pub fn write_file(from: usize, key: &str, name: &str, bytes: &[u8], who: &Token) -> Result<(), Status> {
    // Den Ordner gibt es erst mit dem ersten Eintrag, vielleicht auch den der ganzen Registry noch nicht.
    for end in key.char_indices().filter(|&(at, c)| at >= from && c == '\\').map(|(at, _)| at).chain([key.len()]) {
        let request = Request { access: FILE_READ_ATTRIBUTES, share: 7, disposition: FILE_OPEN_IF, options: FILE_DIRECTORY_FILE, attributes: 0, rights: None };
        fat::open_as(&wide(&key[..end]), Some(who), &request)?;
    }
    let request = Request { access: FILE_ALL, share: 0, disposition: FILE_OVERWRITE_IF, ..Request::reading() };
    // `advapi32` nimmt hier die Nummer des Programms, 0 hat keines.
    let (file, ..) = fat::open_as(&wide(&format!(r"{key}\~0-0")), Some(who), &request)?;
    let mut done = 0;
    file.write(Start::At(0), bytes.len() as u64, |place| {
        place.copy_from_slice(&bytes[done..done + place.len()]);
        done += place.len();
        Ok(())
    })?;
    let target = wide(&format!("{key}\\{name}"));
    // Liest gerade jemand den alten Wert, dauert das nur einen Augenblick.
    for _ in 0..50 {
        if fat::rename(&file, &target, true, who).is_ok() {
            return Ok(());
        }
        scheduler::sleep_until(time::now() + 2 * MILLISECOND);
    }
    fat::rename(&file, &target, true, who)
}

/// Was von wem zuletzt gespeichert wurde
static SAVED: Mutex<Option<(u32, [Option<Vec<String>>; VALUES.len()])>> = Mutex::new(None);
/// Lädt, was sich das Menü für diesen Benutzer merkt, oder speichert, was sich daran geändert hat. Liefert, was er zuletzt benutzt hat.
pub fn keep(user: &User, who: &Token) -> Vec<(u64, String)> {
    let (key, mut saved) = (key(user, KEY), SAVED.lock());
    let shows = shows_recent(&key, who);
    if !shows {
        // Vor dem Speichern, sonst stünde das eben Geöffnete kurz in der Registry.
        start::forget_used(user.id);
        clear_files(&key, who);
    }
    let memory = match start::memory_of(user.id) {
        Some((memory, changed)) => {
            if changed {
                let mut old = saved.take().filter(|saved| saved.0 == user.id).map_or_else(Default::default, |saved| saved.1);
                for ((name, new), old) in VALUES.into_iter().zip(memory.lines()).zip(&mut old) {
                    let Some(lines) = new.as_ref().filter(|_| new != *old) else { continue };
                    match write(&key, name, lines, who) {
                        Ok(()) => *old = new,
                        Err(_) => start::save_again(user.id),
                    }
                }
                *saved = Some((user.id, old));
            }
            memory
        }
        None => {
            let values = VALUES.map(|name| read(&key, name, who));
            *saved = Some((user.id, values.clone()));
            let memory = Memory::read(values);
            start::set_memory(user.id, memory.clone());
            memory
        }
    };
    if !shows {
        return Vec::new();
    }
    let mut recent = memory.used;
    recent.extend(read(&key, FILES, who).unwrap_or_default().iter().filter_map(|line| read_used(line)));
    recent.sort_by(|a, b| b.0.cmp(&a.0));
    let request = Request { access: FILE_READ_ATTRIBUTES, ..Request::reading() };
    // Was es nicht mehr gibt, steht auch nicht mehr da.
    recent.into_iter().filter(|(_, path)| path.is_empty() || fat::open_as(&wide(path), Some(who), &request).is_ok()).take(MOST_RECENT).collect()
}

/// Lädt und speichert die Mitteilungen aller, für die seit dem letzten Mal etwas kam, jede Liste mit den Rechten dessen, dem sie gehört.
pub fn keep_news(user: u32) {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock();
    for id in news::missing(user) {
        // Ein Konto, das es nicht mehr gibt, hat auch keine Liste mehr.
        let lines = accounts::find(id).map(|user| {
            let (key, who) = (key(&user, NEWS), user.token());
            NEWS_VALUES.map(|name| read(&key, name, &who).unwrap_or_default())
        });
        news::set(id, lines.unwrap_or_default());
    }
    for (id, lines) in news::changed() {
        let Some(user) = accounts::find(id) else { continue };
        let (key, who) = (key(&user, NEWS), user.token());
        if NEWS_VALUES.into_iter().zip(&lines).any(|(name, lines)| write(&key, name, lines, &who).is_err()) {
            news::save_again(id);
        }
    }
}

/// Lädt die Regler dieses Benutzers oder speichert, was sich daran geändert hat.
pub fn keep_sound(user: &User, who: &Token) {
    if sound::is_loaded(user.id) {
        return save_sound(user.id);
    }
    sound::load(user.id, &read(&key(user, SOUND), SOUND_VALUE, who).unwrap_or_default());
}
/// Nur speichern, etwa kurz vor dem Ausschalten
pub fn save_sound(id: u32) {
    let (Some(lines), Some(user)) = (sound::unsaved(id), accounts::find(id)) else { return };
    if write(&key(&user, SOUND), SOUND_VALUE, &lines, &user.token()).is_err() {
        sound::save_again(id);
    }
}

/// Dasselbe für Timer und Wecker
pub fn keep_clock(user: &User, who: &Token) {
    if alarm::is_loaded(user.id) {
        return save_clock(user.id);
    }
    alarm::load(user.id, &read(&key(user, CLOCK), CLOCK_VALUE, who).unwrap_or_default());
    let today = alarm::wall() / 86_400;
    times::load(user.id, today, &read(&key(user, CLOCK), &format!("{TIMES_VALUE} {today}"), who).unwrap_or_default());
    care::load(user.id, today, &read(&key(user, CLOCK), &format!("{CARE_VALUE} {today}"), who).unwrap_or_default());
}
/// Speichert, was die Zeiterfassung gezählt hat, im Lauf des Tages nur alle Minuten einmal.
pub fn save_times(id: u32, now: bool) {
    let days = times::unsaved(id, now);
    if let Some(user) = accounts::find(id).filter(|_| !days.is_empty()) {
        for (date, lines) in days {
            // Geht es schief, steht der laufende Tag beim nächsten Mal wieder ganz da.
            let _ = write(&key(&user, CLOCK), &format!("{TIMES_VALUE} {date}"), &lines, &user.token());
        }
    }
}
/// Dasselbe fürs Wohlbefinden
pub fn save_care(id: u32, now: bool) {
    let days = care::unsaved(id, now);
    if let Some(user) = accounts::find(id).filter(|_| !days.is_empty()) {
        for (date, lines) in days {
            let _ = write(&key(&user, CLOCK), &format!("{CARE_VALUE} {date}"), &lines, &user.token());
        }
    }
}
pub fn save_clock(id: u32) {
    let (Some(lines), Some(user)) = (alarm::unsaved(id), accounts::find(id)) else { return };
    if write(&key(&user, CLOCK), CLOCK_VALUE, &lines, &user.token()).is_err() {
        alarm::save_again(id);
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let lines = ["Büro|C:\\ä.exe".into(), "b".into()];
    assert!(decode(&encode(&lines)).as_deref() == Some(&lines) && decode(&encode(&[])) == Some(Vec::new()));
    // Nach dem ersten leeren Text kommt nichts mehr, und halbe Zeichen zählen nicht.
    assert!(decode(&[7, 0, 0, 0, 65, 0, 0, 0, 0, 0, 66, 0]) == Some(["A".into()].into()) && decode(&[7, 0, 0, 0, 65, 0, 66]) == Some(["A".into()].into()));
    assert!([&[][..], &[7, 0, 0], &[1, 0, 0, 0, 65, 0]].iter().all(|data| decode(data).is_none()));
}
/// Speichert für den angemeldeten Benutzer und liest es wieder.
#[cfg(feature = "selftest")]
pub fn test_disk() {
    let user = crate::accounts::current();
    let (key, who) = (format!(r"{} Prüfung", key(&user, KEY)), user.token());
    for lines in [&["eins".into(), "zwei".into()][..], &[], &["ü".into()]] {
        write(&key, "Probe", lines, &who).unwrap();
        assert!(read(&key, "Probe", &who).as_deref() == Some(lines));
    }
    assert!(read(&key, "Nichts", &who).is_none());
    // Der Schalter für „Zuletzt benutzt“, so wie `advapi32` ihn schreibt
    let switch = |data: Option<&[u8]>| {
        let path = wide(&format!("{key}\\={SHOWN}"));
        match data {
            Some(data) => {
                let request = Request { access: FILE_ALL, share: 0, disposition: FILE_OVERWRITE_IF, ..Request::reading() };
                let (file, ..) = fat::open_as(&path, Some(&who), &request).unwrap();
                file.write(Start::At(0), data.len() as u64, |place| {
                    place.copy_from_slice(&data[..place.len()]);
                    Ok(())
                }).unwrap();
            }
            None => _ = fat::open_as(&path, Some(&who), &Request { access: DELETE, options: FILE_DELETE_ON_CLOSE, ..Request::reading() }).unwrap(),
        }
        shows_recent(&key, &who)
    };
    assert!(shows_recent(&key, &who) && !switch(Some(&[4, 0, 0, 0, 0, 0, 0, 0])) && switch(Some(&[4, 0, 0, 0, 1, 0, 0, 0])) && switch(Some(&[1, 0, 0, 0, 0, 0])));
    assert!(switch(None));
    write(&key, FILES, &["5|a".into()], &who).unwrap();
    clear_files(&key, &who);
    assert!(read(&key, FILES, &who) == Some(Vec::new()));
}
