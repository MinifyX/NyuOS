// SPDX-License-Identifier: GPL-2.0-or-later
//! Bereich „Ereignisse“. Der Kernel liefert nur Nummern und Angaben, hier werden Sätze daraus. Gleiche Fehler eines Tages stehen
//! zusammen in einer Zeile.
use crate::{pages::{self, fact, title, Parts}, ui::*, Action, App, EVENTS};
use alloc::{format, string::{String, ToString}, vec::Vec};
use client::ntdll::{NyuClearEvents, NyuQueryEvents};
use crate::ui::LEFT;
use ereignisse::{kind::{LEFT as QUIT, *}, Entry, AUDIT_FAILURE, ERROR, PROGRAMS, RUNS, SECURITY, SYSTEM, WARNING};
use grafik::{theme::*, Rect};
use nt::Status;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FileTimeToSystemTime(time: *const u64, parts: *mut [u16; 8]) -> i32;
    fn SystemTimeToFileTime(parts: *const [u16; 8], time: *mut u64) -> i32;
    fn SystemTimeToTzSpecificLocalTime(zone: u64, from: *const [u16; 8], to: *mut [u16; 8]) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut u64);
}

pub const BAD: u32 = DANGER;
pub const WARN: u32 = 0xe58a2b;
pub const GOOD: u32 = 0x1f9d76;
/// Weder gut noch schlecht
pub const FAINT_DOT: u32 = FAINT;
const DAY: u64 = 864_000_000_000;
/// Auswahl oben links
pub const VIEWS: [&str; 3] = ["Wichtiges", "Alles", "Sicherheit"];
pub const IMPORTANT: usize = 0;
pub const ALL: usize = 1;
pub const SAFETY: usize = 2;
/// Wie weit zurück, in Tagen. 0 = alles
pub const SPANS: [(&str, u64); 4] = [("Heute", 1), ("7 Tage", 7), ("30 Tage", 30), ("Alles", 0)];
pub const EVERY: &str = "Alle Quellen";

pub fn now() -> u64 {
    let mut time = 0;
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    time
}
/// Ortszeit: Jahr, Monat, Wochentag, Tag, Stunde, Minute, Sekunde
pub fn local(time: u64) -> [u16; 8] {
    let (mut parts, mut here) = ([0; 8], [0; 8]);
    unsafe {
        FileTimeToSystemTime(&time, &mut parts);
        if SystemTimeToTzSpecificLocalTime(0, &parts, &mut here) == 0 { parts } else { here }
    }
}
/// Nummer des Tags nach Ortszeit
pub fn day(time: u64) -> u64 {
    let (parts, mut flat) = (local(time), 0);
    unsafe { SystemTimeToFileTime(&parts, &mut flat) };
    flat / DAY
}
pub fn day_name(time: u64, today: u64) -> String {
    const DAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
    const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
    match today.wrapping_sub(day(time)) {
        0 => "Heute".into(),
        1 => "Gestern".into(),
        _ => {
            let parts = local(time);
            format!("{}, {}. {}", DAYS[usize::from(parts[2]) % 7], parts[3], MONTHS[usize::from(parts[1]).clamp(1, 12) - 1])
        }
    }
}
fn clock(time: u64) -> String {
    let parts = local(time);
    format!("{:02}:{:02}", parts[4], parts[5])
}

/// Ein Eintrag, übersetzt
pub struct Event {
    pub channel: u32,
    pub entry: Entry,
    pub name: String,
    /// Wozu er gehört. Danach lässt sich filtern, ebenso nach `subject`.
    pub source: String,
    /// Worum es ging: Programm oder Dienst
    pub subject: String,
    /// Dienst, den ein Knopf zeigen kann
    pub service: Option<String>,
    /// Der Absturz des Programms, wenn ihn die Dienstverwaltung auch gemeldet hat
    pub crash: Option<Entry>,
    pub color: u32,
}
/// Eine Zeile der Liste, die neuesten Einträge zuerst
pub struct Row {
    pub key: (u32, u32),
    /// Überschrift davor, wenn hier ein Tag anfängt
    pub day: Option<String>,
    pub time: String,
    pub events: Vec<usize>,
}

fn load(channel: u32, after: u32) -> Vec<Entry> {
    let (mut text, mut needed) = (Vec::new(), 4096);
    loop {
        text.resize(needed as usize + 4096, 0u8);
        match unsafe { NyuQueryEvents(channel, after, text.as_mut_ptr(), text.len() as u32, &mut needed) } {
            Status::SUCCESS => break,
            Status::BUFFER_TOO_SMALL => {}
            _ => return Vec::new(),
        }
    }
    core::str::from_utf8(&text[..needed as usize]).map(ereignisse::read_all).unwrap_or_default()
}
fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
pub fn stem(name: &str) -> String {
    let name = name.rsplit('\\').next().unwrap_or(name);
    let name = name.strip_suffix(".exe").or(name.strip_suffix(".EXE")).unwrap_or(name);
    let mut signs = name.chars();
    signs.next().map(|first| first.to_uppercase().chain(signs).collect()).unwrap_or_default()
}
/// Um so viel ging die Uhr vor oder nach
fn shift(milliseconds: &str) -> String {
    let by = milliseconds.parse::<i64>().unwrap_or(0);
    let size = by.unsigned_abs();
    let amount = match size {
        0..=1999 => format!("{size} Millisekunden"),
        2000..=119_999 => format!("{} Sekunden", size / 1000),
        120_000..=7_199_999 => format!("{} Minuten", size / 60_000),
        7_200_000..=172_799_999 => format!("{} Stunden", size / 3_600_000),
        _ => format!("{} Tage", size / 86_400_000),
    };
    format!("{amount} {}", if by < 0 { "zurück" } else { "vor" })
}

impl Event {
    fn new(channel: u32, entry: Entry) -> Self {
        let text = |at: usize| entry.texts.get(at).map_or("", |text| &text[..]);
        let program = stem(text(0));
        // Name und Quelle
        let (name, source): (String, &str) = match (channel, entry.id) {
            (PROGRAMS, id) if entry.source != "NyuOS" || id != CLEARED => {
                let first = entry.texts.iter().flat_map(|text| text.lines()).map(str::trim).find(|line| !line.is_empty());
                (first.map_or_else(|| format!("Ereignis {id}"), |line| line.chars().take(160).collect()), &entry.source)
            }
            (_, STARTED) => ("PC gestartet".into(), "System"),
            (_, ENDED) => (if text(0) == "neu" { "PC startet neu" } else { "PC ausgeschaltet" }.into(), "System"),
            (_, UNEXPECTED) => ("PC ging unerwartet aus".into(), "System"),
            (_, CRASHED) if is_missing(text(1)) => (format!("{program} startet nicht"), "Programme"),
            (_, CRASHED) => (format!("{program} ist abgestürzt"), "Programme"),
            (_, RUN) => (format!("{program} gestartet"), "Programme"),
            (_, QUIT) => (format!("{program} beendet"), "Programme"),
            (_, SIGNED_IN) => (format!("{} angemeldet", text(0)), "Anmeldung"),
            (_, WRONG_PASSWORD) => ("Falsches Kennwort oder falsche PIN".into(), "Anmeldung"),
            (_, LOCKED_OUT) => ("Zu viele falsche Versuche".into(), "Anmeldung"),
            (_, UNKNOWN_NAME) => ("Unbekannter Name beim Anmelden".into(), "Anmeldung"),
            (_, SIGNED_OUT) => (format!("{} abgemeldet", text(0)), "Anmeldung"),
            (_, UNLOCKED) => (format!("{} hat entsperrt", text(0)), "Anmeldung"),
            (_, GRANTED) => (format!("{} darf alles ändern", text(0)), "Rechte"),
            (_, REFUSED) => (format!("{} bekam keine Rechte", text(0)), "Rechte"),
            (_, CLEARED) => ("Protokoll geleert".into(), "System"),
            (_, ACCOUNT_ADDED) => (format!("Konto {} angelegt", text(0)), "Konten"),
            (_, ACCOUNT_RENAMED) => (format!("Konto {} umbenannt", text(0)), "Konten"),
            (_, ACCOUNT_ADMIN) => (format!("{} ist jetzt Administrator", text(0)), "Konten"),
            (_, ACCOUNT_USER) => (format!("{} ist kein Administrator mehr", text(0)), "Konten"),
            (_, ACCOUNT_PASSWORD) => (format!("Kennwort von {} geändert", text(0)), "Konten"),
            (_, ACCOUNT_PIN) => (format!("PIN von {} geändert", text(0)), "Konten"),
            (_, ACCOUNT_REMOVED) => (format!("Konto {} entfernt", text(0)), "Konten"),
            (_, CLOCK_SET) => ("Uhr von Hand gestellt".into(), "Zeit"),
            (_, CLOCK_SYNCED) => ("Uhr abgeglichen".into(), "Zeit"),
            (_, CLOCK_FAILED) => ("Uhr ließ sich nicht stellen".into(), "Zeit"),
            (_, DISK_UNREADABLE) => ("Laufwerk nicht lesbar".into(), "Speicher"),
            (_, DISK_UNSAVED) => ("Speichern ist fehlgeschlagen".into(), "Speicher"),
            (_, SERVICE_RUNNING) => (format!("{} gestartet", text(1)), "Dienste"),
            (_, SERVICE_STOPPED) => (format!("{} angehalten", text(1)), "Dienste"),
            (_, SERVICE_CRASHED) => (format!("{} ist abgestürzt", text(1)), "Dienste"),
            (_, SERVICE_FAILED) => (format!("{} startet nicht", text(1)), "Dienste"),
            (_, SERVICE_ADDED) => (format!("{} eingerichtet", text(1)), "Dienste"),
            (_, SERVICE_REMOVED) => (format!("{} entfernt", text(1)), "Dienste"),
            (_, SERVICE_START) => (format!("{} umgestellt", text(1)), "Dienste"),
            (_, SERVICE_AGAIN) => (format!("{} neu gestartet", text(1)), "Dienste"),
            (_, MANAGER_CRASHED) => ("Dienstverwaltung ist abgestürzt".into(), "Dienste"),
            (_, SHIELD_ON) => ("Virenschutz eingeschaltet".into(), "Virenschutz"),
            (_, SHIELD_OFF) => ("Virenschutz ausgeschaltet".into(), "Virenschutz"),
            (_, SHIELD_FAILED) => ("Virenschutz startet nicht".into(), "Virenschutz"),
            (_, SHIELD_CRASHED) => ("Virenschutz ist abgestürzt".into(), "Virenschutz"),
            (_, SHIELD_SKIPPED) => ("Datei ließ sich nicht prüfen".into(), "Virenschutz"),
            (_, THREAT) if matches!(text(2), "4" | "5" | "6") => (format!("{} wurde angehalten", file_name(text(1))), "Virenschutz"),
            (_, THREAT) => (format!("Bedrohung in {}", file_name(text(1))), "Virenschutz"),
            (_, THREAT_RESTORED) => (format!("{} aus der Quarantäne geholt", file_name(text(1))), "Virenschutz"),
            (_, THREAT_DELETED) => (format!("{} gelöscht", file_name(text(1))), "Virenschutz"),
            (_, FOLDER_GUARDED) => ("Geschützter Ordner: Änderung blockiert".into(), "Virenschutz"),
            (_, RENAMED) => (format!("PC heißt jetzt {}", text(1)), "System"),
            (_, TWO_ROUTERS) => ("Zwei Geräte geben sich als Router aus".into(), "Netzwerk"),
            (_, OTHER_ROUTER) => ("Ein anderer Router antwortet".into(), "Netzwerk"),
            (_, TWO_SERVERS) => ("Zwei Geräte verteilen Adressen".into(), "Netzwerk"),
            (_, OTHER_NAMES) => ("Netzwerk nennt fremden Nameserver".into(), "Netzwerk"),
            (_, PROXY) => ("Vermittler für Webseiten".into(), "Netzwerk"),
            (_, NEW_ROOT) => ("Neues Stammzertifikat".into(), "Sicherheit"),
            (_, id) => (format!("Ereignis {id}"), "System"),
        };
        let service = (channel == SYSTEM && (SERVICE_RUNNING..MANAGER_CRASHED).contains(&entry.id)).then(|| String::from(text(0)));
        let subject = match (channel, entry.id) {
            (PROGRAMS, _) => stem(&entry.program),
            (SYSTEM | RUNS, CRASHED | RUN | QUIT) => program,
            (SYSTEM, id) if (SERVICE_RUNNING..MANAGER_CRASHED).contains(&id) => text(1).into(),
            _ => String::new(),
        };
        let color = match entry.level {
            ERROR => BAD,
            WARNING | AUDIT_FAILURE => WARN,
            _ => FAINT,
        };
        Event { channel, name, source: source.into(), subject, service, crash: None, color, entry }
    }
    pub fn is_important(&self) -> bool {
        self.color != FAINT
    }
    fn is_same(&self, other: &Event) -> bool {
        self.channel == other.channel && self.entry.id == other.entry.id && self.name == other.name && self.source == other.source
    }
    /// Was passiert ist, in ganzen Sätzen
    pub fn about(&self, app: &App) -> String {
        let entry = &self.entry;
        let text = |at: usize| entry.texts.get(at).map_or("", |text| &text[..]);
        if self.channel == PROGRAMS && entry.id != CLEARED {
            let rest = entry.texts.join("\n");
            return if rest.trim() == self.name { "Das Programm hat das selbst gemeldet.".into() } else { rest };
        }
        match entry.id {
            STARTED => "NyuOS ist hochgefahren.".into(),
            ENDED => "NyuOS wurde ordentlich heruntergefahren.".into(),
            UNEXPECTED => "Beim letzten Mal wurde NyuOS nicht heruntergefahren. Vielleicht fehlte der Strom, oder der PC hing und wurde hart ausgeschaltet.".into(),
            CRASHED => reason(text(1), text(3)),
            RUN => "Du hast das Programm geöffnet.".into(),
            QUIT => match text(2) {
                "0" => "Das Programm ist ohne Fehler zu Ende.".into(),
                code => format!("Das Programm ist zu Ende und meldet Ergebnis {code}."),
            },
            SIGNED_IN => "Mit richtigem Kennwort oder richtiger PIN, oder das Konto hat keins.".into(),
            WRONG_PASSWORD => format!("Jemand hat für {} ein falsches Kennwort oder eine falsche PIN eingegeben.", text(0)),
            LOCKED_OUT => format!("Für {} kamen zu oft falsche Kennwörter oder PINs. NyuOS lässt eine Weile keine weiteren Versuche zu.", text(0)),
            UNKNOWN_NAME => "Den eingegebenen Namen gibt es auf diesem PC nicht. NyuOS schreibt ihn nicht auf, denn manchmal landet dort aus Versehen ein Kennwort.".into(),
            SIGNED_OUT => "Alle Programme dieses Benutzers sind beendet.".into(),
            UNLOCKED => "Der PC war gesperrt, die Programme liefen weiter.".into(),
            GRANTED => format!("{} hat das bestätigt.", text(1)),
            REFUSED => "Auf die Frage nach Administratorrechten kam ein Nein oder keine Antwort.".into(),
            CLEARED => format!("Alle älteren Einträge aus „{}“ sind gelöscht.", text(0)),
            ACCOUNT_RENAMED => format!("Das Konto heißt jetzt {}. Der Ordner mit den Dateien behält seinen Namen.", text(1)),
            ACCOUNT_REMOVED => "Die Dateien dieses Kontos liegen noch auf dem PC.".into(),
            ACCOUNT_ADDED | ACCOUNT_ADMIN | ACCOUNT_USER | ACCOUNT_PASSWORD | ACCOUNT_PIN => "Geändert in den Einstellungen.".into(),
            CLOCK_SET => format!("Jemand hat die Uhr verstellt, {}.", shift(text(0))),
            CLOCK_SYNCED => format!("Nach dem Zeitserver gestellt, {}.", shift(text(0))),
            CLOCK_FAILED => "Kein Zeitserver hat geantwortet. NyuOS versucht es weiter, sobald es wieder ein Netz gibt.".into(),
            DISK_UNREADABLE => format!("Ein Laufwerk ließ sich beim Hochfahren nicht öffnen: {}.", text(0)),
            DISK_UNSAVED => "Ein Laufwerk hat Daten nicht angenommen. Sichere, was dir wichtig ist, und prüfe das Laufwerk.".into(),
            SERVICE_RUNNING => "Der Dienst läuft.".into(),
            SERVICE_STOPPED if matches!(text(2), "" | "0") => "Der Dienst steht, ohne Fehler.".into(),
            SERVICE_STOPPED => format!("Der Dienst hat sich selbst beendet und meldet Fehler {}.", text(2)),
            SERVICE_CRASHED => {
                let why = self.crash.as_ref().map_or_else(|| reason(text(2), ""), |crash| reason(text(2), crash.texts.get(3).map_or("", |text| text)));
                let again = app.events.iter().any(|event| event.entry.id == SERVICE_AGAIN && event.service == self.service && event.entry.time.wrapping_sub(entry.time) < DAY / 24);
                format!("{} {}", why.replace("Das Programm", "Der Dienst"), if again { "NyuOS hat ihn neu gestartet." } else { "Er steht seitdem, wenn ihn niemand gestartet hat." })
            }
            SERVICE_FAILED => failure(text(2)),
            SERVICE_ADDED => "Ein Programm oder ein Administrator hat diesen Dienst eingerichtet.".into(),
            SERVICE_REMOVED => "Diesen Dienst gibt es nicht mehr.".into(),
            SERVICE_START => format!("Der Start steht jetzt auf „{}“.", match text(2) {
                "2" => "Automatisch",
                "3" => "Von Hand",
                "4" => "Aus",
                _ => "Beim Hochfahren",
            }),
            SERVICE_AGAIN => "Nach einem Absturz läuft er wieder.".into(),
            MANAGER_CRASHED => "Alle Dienste wurden beendet und neu gestartet.".into(),
            SHIELD_ON => "Neue Dateien und Programme werden wieder geprüft.".into(),
            SHIELD_OFF => "Seitdem prüft niemand neue Dateien und Programme.".into(),
            SHIELD_FAILED => format!("Neue Programme starten erst wieder, wenn er läuft oder ausgeschaltet ist: {}.", text(0)),
            SHIELD_CRASHED => "NyuOS hat ihn neu gestartet.".into(),
            SHIELD_SKIPPED => format!("Ungeprüft startet oder lädt NyuOS sie nicht: {}", text(0)),
            THREAT => format!("{}. {}\n{}", text(0), match text(3) {
                "0" => "Die Datei liegt jetzt in Quarantäne.",
                "1" => "Die Datei startet nicht, ließ sich aber nicht in Quarantäne legen.",
                "2" => "Die Datei gehört zu NyuOS und wurde nur gemeldet.",
                "5" => "Das Programm wurde beendet.",
                _ => "Jemand hat das Programm weiterlaufen lassen.",
            }, text(1)),
            THREAT_RESTORED => format!("{}. Diese Datei gilt jetzt als erlaubt.\n{}", text(0), text(1)),
            THREAT_DELETED => format!("{}. Die Datei ist endgültig weg.\n{}", text(0), text(1)),
            FOLDER_GUARDED => format!("{} wollte dort etwas ändern.\n{}", file_name(text(0)), text(1)),
            RENAMED => format!("Vorher hieß er {}.", text(0)),
            TWO_ROUTERS => format!("Unter {} antworten zwei Geräte: {} und {}. Eines davon leitet vielleicht deine Daten um. Harmlos ist es, wenn dein Router zwei Anschlüsse in dasselbe Netz hat.", text(0), text(1), text(2)),
            OTHER_ROUTER => format!("Unter {} antwortete erst {}, jetzt {}. Hast du gerade den Router getauscht, ist das normal.", text(0), text(1), text(2)),
            TWO_SERVERS => format!("Deine Adresse kommt von {}. Auch {} wollte eine vergeben, aber mit einem anderen Weg ins Internet.", text(0), text(1)),
            OTHER_NAMES => format!("Neu ist {}, vorher war es {}. Hast du ihn selbst im Router eingetragen, ist alles in Ordnung.", text(0), text(1)),
            PROXY if text(1) == "netz" => format!("Das Netzwerk verlangt, dass Webseiten über {} laufen. NyuOS macht das nicht mit.", text(0)),
            PROXY => format!("Ein Programm hat {} eingetragen. Browser schicken deine Daten dann dorthin.", text(0)),
            NEW_ROOT => format!("{}. Es kommt nicht von NyuOS. Wer es ausgestellt hat, kann sich als jede Webseite ausgeben. In Firmen ist das üblich.", text(0)),
            _ => entry.texts.join("\n"),
        }
    }
    /// Technische Angaben, je Zeile Name und Wert
    pub fn details(&self) -> Vec<(&'static str, String)> {
        let mut all: Vec<(&str, String)> = Vec::new();
        let crash = self.crash.as_ref().or((self.entry.id == CRASHED && self.channel == SYSTEM).then_some(&self.entry));
        if let Some(crash) = crash {
            let text = |at: usize| crash.texts.get(at).cloned().unwrap_or_default();
            all.extend([("Fehler", text(1)), ("Stelle", text(2)), ("Adresse", text(3))]);
            all.push(("Fassung", crate::version::of(&crash.program).unwrap_or_default()));
            all.push(("Art", format!("{} Bit", text(4))));
            all.push(("Datei", crash.program.clone()));
        } else {
            all.push(("Nummer", self.entry.id.to_string()));
            if self.channel == PROGRAMS {
                all.push(("Quelle", self.entry.source.clone()));
            }
            if [SERVICE_CRASHED, SERVICE_FAILED, SERVICE_STOPPED].contains(&self.entry.id) && self.channel == SYSTEM {
                all.push(("Fehler", self.entry.texts.get(2).cloned().unwrap_or_default()));
            }
            if let Some(service) = &self.service {
                all.push(("Dienst", service.clone()));
            }
            all.push(("Datei", self.entry.program.clone()));
        }
        all.retain(|one| !one.1.is_empty());
        all
    }
}
/// Fehlt dem Programm etwas, um überhaupt zu starten?
fn is_missing(code: &str) -> bool {
    ["0xc0000135", "0xc0000139", "0xc0000142", "0xc000007b"].contains(&code)
}
fn reason(code: &str, address: &str) -> String {
    match code {
        "0xc0000005" => {
            let near = u64::from_str_radix(address.trim_start_matches("0x"), 16).is_ok_and(|address| address < 0x1_0000);
            if near { "Das Programm wollte auf eine leere Speicherstelle zugreifen." } else { "Das Programm wollte auf fremden Speicher zugreifen." }.into()
        }
        "0xc00000fd" => "Das Programm hat sich zu oft selbst aufgerufen, bis kein Platz mehr war.".into(),
        "0xc0000094" => "Das Programm hat durch null geteilt.".into(),
        "0xc000001d" => "Das Programm enthält einen Befehl, den dieser Prozessor nicht kennt.".into(),
        "0xc0000374" | "0xc0000409" => "Das Programm hat seinen eigenen Speicher beschädigt und sich deshalb beendet.".into(),
        "0xc0000017" => "Dem Programm ging der Arbeitsspeicher aus.".into(),
        "0xc0000135" => "Eine Bibliothek, die es braucht, fehlt auf diesem PC.".into(),
        "0xc0000139" => "In einer Bibliothek fehlt eine Funktion, die es braucht.".into(),
        "0xc0000142" => "Eine seiner Bibliotheken ließ sich nicht vorbereiten.".into(),
        "0xc000007b" => "Die Datei ist beschädigt, oder eine Bibliothek passt nicht zu ihr.".into(),
        "0xe06d7363" => "Im Programm ist ein Fehler aufgetreten, um den es sich nicht gekümmert hat.".into(),
        "0xe0000001" => "In einer Bibliothek von NyuOS ist ein Fehler aufgetreten.".into(),
        "0x80000003" => "Das Programm ist auf einen Haltepunkt gestoßen.".into(),
        code if code.starts_with("0xc") || code.starts_with("0xe") => format!("Das Programm wurde mit Fehler {code} beendet."),
        _ => "Das Programm war plötzlich zu Ende, vielleicht hat es jemand beendet.".into(),
    }
}
/// Warum ein Dienst nicht startet
fn failure(code: &str) -> String {
    match code {
        "2" | "3" => "Das Programm dieses Diensts fehlt.".into(),
        "5" => "Dem Dienst fehlen Rechte.".into(),
        "1053" => "Der Dienst hat sich nicht rechtzeitig gemeldet.".into(),
        "1067" => "Der Dienst ist beim Starten abgestürzt.".into(),
        "1068" | "1075" => "Ein Dienst, den er braucht, läuft nicht.".into(),
        code => format!("Der Dienst hat sich mit Fehler {code} beendet."),
    }
}

/// Holt, was seit dem letzten Mal dazukam. `true`: Es gibt etwas Neues.
pub fn refresh(app: &mut App) -> bool {
    let mut new = Vec::new();
    for channel in [SYSTEM, SECURITY, PROGRAMS, RUNS].into_iter().filter(|&channel| channel != SECURITY || app.admin) {
        let last = &mut app.last[channel as usize];
        let entries = load(channel, *last);
        *last = entries.last().map_or(*last, |entry| entry.number);
        // Danach gilt nichts Älteres mehr, auch wenn es hier noch steht.
        const NAMES: [&str; 4] = ["System", "Sicherheit", "Programme", "Ablauf"];
        if entries.iter().any(|entry| entry.id == CLEARED && entry.source == "NyuOS" && entry.texts.first().is_some_and(|text| text == NAMES[channel as usize])) {
            app.events.retain(|event| event.channel != channel);
        }
        new.extend(entries.into_iter().map(|entry| Event::new(channel, entry)));
    }
    if new.is_empty() {
        return false;
    }
    app.events.extend(new);
    app.events.sort_by_key(|event| (core::cmp::Reverse(event.entry.time), core::cmp::Reverse(event.entry.number)));
    join_crashes(&mut app.events);
    arrange(app);
    true
}
/// Stürzt ein Dienst ab, melden es Kernel und Dienstverwaltung. Daraus wird ein Eintrag mit allem, was beide wissen.
fn join_crashes(events: &mut Vec<Event>) {
    let services: Vec<usize> = (0..events.len()).filter(|&at| events[at].entry.id == SERVICE_CRASHED && events[at].channel == SYSTEM && events[at].crash.is_none()).collect();
    let mut gone = Vec::new();
    for at in services {
        let (time, process) = (events[at].entry.time, events[at].entry.texts.get(3).cloned());
        let found = events.iter().position(|event| event.channel == SYSTEM && event.entry.id == CRASHED && event.entry.texts.get(5) == process.as_ref()
            && event.entry.time.abs_diff(time) < 100_000_000);
        if let Some(from) = found {
            events[at].crash = Some(events[from].entry.clone());
            gone.push(events[from].entry.number);
        }
    }
    events.retain(|event| event.channel != SYSTEM || event.entry.id != CRASHED || !gone.contains(&event.entry.number));
}
/// Stellt die Zeilen neu zusammen: Auswahl, Zeitraum, Quelle, Suchtext.
pub fn arrange(app: &mut App) {
    let (time, wanted) = (now(), app.filter.trim().to_lowercase());
    let today = day(time);
    let span = SPANS[app.span].1;
    let mut rows: Vec<Row> = Vec::new();
    let mut last_day = u64::MAX;
    for (at, event) in app.events.iter().enumerate() {
        let shown = match app.view {
            IMPORTANT => event.is_important(),
            SAFETY => event.channel == SECURITY,
            _ => true,
        };
        let here = day(event.entry.time);
        let fits = shown && (span == 0 || here + span > today) && (app.source.is_empty() || event.source == app.source || event.subject == app.source)
            && (wanted.is_empty() || [&event.name, &event.source, &event.entry.account, &event.entry.program].iter().any(|text| text.to_lowercase().contains(&wanted)));
        if !fits {
            continue;
        }
        let first = here != last_day;
        if !first && event.is_important() {
            // Zusammen nur mit Zeilen desselben Tags
            let from = rows.iter().rposition(|row| row.day.is_some()).unwrap_or(0);
            if let Some(row) = rows[from..].iter_mut().find(|row| app.events[row.events[0]].is_same(event)) {
                row.events.push(at);
                continue;
            }
        }
        last_day = here;
        rows.push(Row { key: (event.channel, event.entry.number), day: first.then(|| day_name(event.entry.time, today)), time: clock(event.entry.time), events: alloc::vec![at] });
    }
    // Kommt ein weiterer gleicher Fehler dazu, bleibt die Zeile gewählt.
    let same = |row: &&Row| row.events.iter().any(|&at| Some((app.events[at].channel, app.events[at].entry.number)) == app.event);
    let old = rows.iter().find(same).map(|row| row.key);
    app.raw &= old.is_some();
    app.event = old.or(rows.first().map(|row| row.key));
    app.rows = rows;
}
/// Woraus sich im Menü wählen lässt: Bereiche, dann Programme und Dienste, die in dieser Ansicht vorkommen
pub fn sources(app: &App) -> Vec<String> {
    let seen: Vec<&Event> = app.events.iter().filter(|event| match app.view {
        IMPORTANT => event.is_important(),
        SAFETY => event.channel == SECURITY,
        _ => true,
    }).collect();
    let collect = |of: fn(&Event) -> &String, most: usize| {
        let mut all: Vec<String> = Vec::new();
        for text in seen.iter().map(|event| of(event)).filter(|text| !text.is_empty()) {
            if all.len() < most && !all.contains(text) {
                all.push(text.clone());
            }
        }
        all.sort_by_key(|text| text.to_lowercase());
        all
    };
    let mut all = collect(|event| &event.source, 14);
    let more: Vec<String> = collect(|event| &event.subject, 14).into_iter().filter(|text| !all.contains(text)).collect();
    all.extend(more);
    all
}
pub fn chosen(app: &App) -> Option<&Row> {
    app.rows.iter().find(|row| Some(row.key) == app.event)
}
/// Leert, was gerade zu sehen ist. Das erlaubt der Kernel nur einem Administrator.
pub fn clear(view: usize) -> bool {
    let channels: &[u32] = if view == SAFETY { &[SECURITY] } else { &[SYSTEM, PROGRAMS, RUNS] };
    channels.iter().all(|&channel| unsafe { NyuClearEvents(channel) } == Status::SUCCESS)
}
/// Text für die Zwischenablage
pub fn copied(app: &App) -> Option<String> {
    let row = chosen(app)?;
    let event = &app.events[row.events[0]];
    let parts = local(event.entry.time);
    let mut text = format!("{}\r\n{}\r\n\r\nZuletzt: {:02}.{:02}.{} {:02}:{:02}:{:02}\r\n", event.name, event.about(app).replace("\r\n", "\n").replace('\n', "\r\n"),
        parts[3], parts[1], parts[0], parts[4], parts[5], parts[6]);
    if row.events.len() > 1 {
        text += &format!("Wie oft an diesem Tag: {}\r\n", row.events.len());
    }
    for (name, value) in event.details() {
        text += &format!("{name}: {value}\r\n");
    }
    Some(text)
}

pub const LINE: i32 = 52;
pub const DAYLINE: i32 = 32;
pub fn page(ui: &mut Ui, app: &App, parts: &mut Parts) {
    if app.narrow && app.detail {
        title(ui, app, "Ereignis", true);
        let area = Rect::new(ui.left, ui.y, ui.right, ui.client.bottom - EDGE + 12);
        return side(ui, app, area, parts);
    }
    title(ui, app, EVENTS_NAME, app.narrow);
    if !app.narrow && (app.view != SAFETY || app.admin) {
        ui.field = Some(Rect::sized(ui.right - 200, ui.y - HEAD + 21, 200, 32));
    }
    // Eine Zeile mit allem, was sich wählen lässt. Im schmalen Fenster werden es zwei.
    let segments: Vec<(&str, Action, bool)> = VIEWS.iter().enumerate().map(|(i, &name)| (name, Action::View(i), app.view == i)).collect();
    let width = ui.segments_width(&VIEWS);
    ui.segments(ui.left + width, ui.y, &segments);
    // Solange nichts zu sehen ist, gibt es auch nichts zu filtern.
    if app.view == SAFETY && !app.admin {
        ui.y += 46;
        pages::empty(ui, "Anmeldungen und vergebene Rechte sehen nur Administratoren.");
        ui.y += 14;
        let text = "Als Administrator öffnen";
        let width = ui.button_width(text);
        ui.buttons(ui.left + width, ui.y, &[(text, Action::Elevate, false)]);
        ui.y += 32;
        return;
    }
    let source = if app.source.is_empty() { EVERY } else { &app.source };
    if app.narrow {
        ui.y += 42;
    }
    let mut right = ui.right;
    for (text, action) in [(SPANS[app.span].0, Action::Span), (source, Action::Source)] {
        let room = if app.narrow { ui.width() - 120 } else { ui.width() - width - 124 };
        let own = (ui.button_width(text) + 18).min(room);
        let left = if app.narrow { ui.left + if action == Action::Span { ui.width() - own } else { 0 } } else { right - own };
        pages::menu_button(ui, Rect::sized(left, ui.y + 1, own, 32), action, text);
        right = left - 8;
    }
    ui.y += 46;
    if app.rows.is_empty() {
        let text = if !app.filter.trim().is_empty() || !app.source.is_empty() { "Dazu gibt es in diesem Zeitraum nichts." }
            else if app.view == IMPORTANT { "Alles in Ordnung. In diesem Zeitraum gab es keine Fehler und keine Warnungen." } else { "In diesem Zeitraum ist nichts passiert." };
        return pages::empty(ui, text);
    }
    let (list, detail) = pages::split(ui, app);
    let height: i32 = app.rows.iter().map(|row| LINE + if row.day.is_some() { DAYLINE } else { 0 }).sum();
    let seen = Rect { bottom: list.bottom.min(list.top + height), ..list };
    ui.card(&seen);
    parts.list = Some((seen, height));
    ui.clip(Some(seen.grown(-1)));
    let mut y = seen.top - app.list_scroll;
    for row in &app.rows {
        if let Some(day) = &row.day {
            let area = Rect::sized(seen.left + 1, y, seen.width() - 2, DAYLINE);
            ui.fill(area, CANVAS);
            ui.write(Font::Label, Rect { left: area.left + 14, ..area }, MUTED, day, LEFT);
            y += DAYLINE;
            ui.fill(Rect::sized(area.left, y - 1, area.width(), 1), HAIRLINE);
        }
        let area = Rect::sized(seen.left + 1, y, seen.width() - 2, LINE);
        y += LINE;
        if area.bottom < seen.top || area.top > seen.bottom {
            continue;
        }
        let action = Action::Event(row.key.0, row.key.1);
        let event = &app.events[row.events[0]];
        ui.item(area, action);
        if Some(row.key) == app.event && !app.narrow {
            ui.fill(area, ELEVATED);
        } else if ui.hot(action) {
            ui.fill(area, CANVAS);
        }
        if ui.focused(action) {
            ui.round(&area.grown(-3), CONTROL_RADIUS, if Some(row.key) == app.event { ELEVATED } else { SURFACE }, CONTROL);
        }
        ui.fill(Rect::sized(area.left, area.bottom - 1, area.width(), 1), HAIRLINE);
        ui.round(&Rect::sized(area.left + 14, area.top + 22, 8, 8), 4, event.color, event.color);
        let time = Rect { left: area.right - 14 - 46, right: area.right - 14, ..area };
        ui.write(Font::Normal, time, INK, &row.time, RIGHT);
        let mut end = time.left - 8;
        if row.events.len() > 1 {
            let count = format!("{}×", row.events.len());
            let width = ui.measure(Font::Normal, &count).max(24);
            ui.write(Font::Normal, Rect { left: end - width, right: end, ..area }, MUTED, &count, RIGHT);
            end -= width + 8;
        }
        let text = Rect { left: area.left + 32, right: end, ..area };
        ui.write(Font::Normal, Rect { top: area.top + 6, bottom: area.top + 28, ..text }, INK, &event.name, LEFT);
        ui.write(Font::Small, Rect { top: area.top + 26, bottom: area.top + 45, ..text }, MUTED, &event.source, LEFT);
    }
    ui.clip(None);
    pages::frame(ui, &seen);
    ui.y = seen.bottom;
    if let Some(area) = detail {
        side(ui, app, area, parts);
    }
}
const EVENTS_NAME: &str = crate::PAGES[EVENTS].0;
/// Rechts oder im schmalen Fenster für sich: was es war und was man tun kann
fn side(ui: &mut Ui, app: &App, area: Rect, parts: &mut Parts) {
    let Some(row) = chosen(app) else { return };
    let event = &app.events[row.events[0]];
    let mut side = pages::Side::start(ui, app, area);
    side.heading(ui, &event.name);
    side.text(ui, &event.about(app));
    side.y += 6;
    let clock = |time: u64| {
        let parts = local(time);
        format!("{:02}:{:02}:{:02}", parts[4], parts[5], parts[6])
    };
    if !app.raw {
        let mut facts = alloc::vec![(if row.events.len() > 1 { "Zuletzt" } else { "Uhrzeit" }, clock(event.entry.time))];
        if let Some(&before) = row.events.get(1) {
            facts.push(("Davor", clock(app.events[before].entry.time)));
        }
        let account = event.crash.as_ref().unwrap_or(&event.entry).account.clone();
        if !account.is_empty() {
            facts.push(("Konto", pages::account(&account)));
        }
        facts.into_iter().for_each(|(name, value)| fact(ui, &mut side, name, &value));
    } else {
        side.y += 4;
        side.heading(ui, "Einzelheiten");
        side.raw(ui, &event.details());
    }
    side.y += 8;
    if event.service.as_ref().is_some_and(|name| crate::has_service(app, name)) {
        side.main_button(ui, Action::ToService, "Dienst öffnen");
    }
    side.button(ui, Action::Raw, if app.raw { "Weniger" } else { "Einzelheiten" });
    side.button(ui, Action::Copy, "Kopieren");
    side.finish(ui, app, area, parts);
}
pub fn question(view: usize) -> String {
    format!("Protokoll leeren?\n\nAlle Einträge zu {} verschwinden und lassen sich nicht zurückholen. Dass du es warst, bleibt stehen.",
        if view == SAFETY { "Anmeldungen und Rechten" } else { "Programmen, Diensten und System" })
}
