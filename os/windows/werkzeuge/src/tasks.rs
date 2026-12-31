// SPDX-License-Identifier: GPL-2.0-or-later
//! `schtasks`: geplante Aufgaben von der Befehlszeile aus. Installer legen damit an, was später von selbst laufen soll.
use crate::{plan::{self, State}, sys, tool::{fail, matches, say, Word, Work}};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use aufgaben::{edit::{change, fresh, Change, Plan}, time::{date, days, weekday, DAY}, words::{self, read_clock, read_day}, Task};

const EXISTS: u32 = 0x8007_00b7;
/// Diese Schalter haben einen Wert.
const VALUES: [&str; 15] = ["tn", "tr", "sc", "mo", "d", "st", "sd", "ru", "rp", "rl", "xml", "fo", "i", "ri", "delay"];

struct Given {
    all: Vec<(String, Option<String>)>,
}
impl Given {
    fn read(words: &[Word]) -> Option<Self> {
        let (mut all, mut words) = (Vec::new(), words.iter().peekable());
        while let Some(word) = words.next() {
            let name = word.switch()?;
            let value = if VALUES.contains(&&name[..]) { words.next_if(|word| word.switch().is_none()).map(|word| word.text.clone()) } else { None };
            all.push((name, value));
        }
        Some(Given { all })
    }
    fn has(&self, name: &str) -> bool {
        self.all.iter().any(|one| one.0 == name)
    }
    fn value(&self, name: &str) -> Option<&str> {
        self.all.iter().find(|one| one.0 == name)?.1.as_deref()
    }
    /// Der erste Schalter, der hier nichts bedeutet
    fn unknown(&self, known: &[&str]) -> Option<&str> {
        self.all.iter().map(|one| &one.0[..]).find(|name| !known.contains(name))
    }
    /// Pfad der Aufgabe, von ganz oben
    fn path(&self) -> Option<String> {
        self.value("tn").filter(|name| !name.trim_matches('\\').is_empty()).map(|name| format!("\\{}", name.trim_matches('\\')))
    }
}
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
/// Meldet, warum die Dienstverwaltung nicht wollte.
fn refused(code: u32) -> Work {
    let text = match code {
        0x8007_0005 => "Zugriff verweigert.".into(),
        0x8007_0002 => "Diese Aufgabe gibt es nicht.".into(),
        0x8007_0032 => "Aufgaben, die bei einem Ereignis starten, gehen unter NyuOS noch nicht.".into(),
        0x8007_0534 => "Dieses Konto gibt es nicht.".into(),
        0x8004_1316..=0x8004_131d => "Diese Beschreibung ist ungültig.".into(),
        0x8004_1326 => "Die Aufgabe ist ausgeschaltet.".into(),
        0x8004_130b => "Die Aufgabe läuft gerade nicht.".into(),
        0x8004_131f => "Die Aufgabe läuft schon.".into(),
        code if code >> 16 == 0x8007 => sys::message(code & 0xffff).trim().to_string(),
        code => format!("Unbekannter Fehler 0x{code:08X}"),
    };
    fail(&format!("FEHLER: {text}"), 1)
}
fn done(text: &str) -> Work {
    say(&format!("ERFOLGREICH: {text}\r\n"));
    Some(0)
}
fn now() -> i64 {
    let [year, month, _, day, hour, minute, second, _] = sys::now().map(i64::from);
    days(year, month, day) * DAY + hour * 3600 + minute * 60 + second
}
pub fn schtasks(words: &[Word]) -> Work {
    // Ohne Angaben zeigt es alles.
    let Some((first, rest)) = words.split_first() else { return query(&Given { all: vec![] }) };
    let given = Given::read(rest)?;
    match &first.switch()?[..] {
        "query" => query(&given),
        "create" => create(&given),
        "delete" => delete(&given),
        "run" | "end" => {
            let is_run = first.switch()? == "run";
            if let Some(name) = given.unknown(if is_run { &["tn", "i"] } else { &["tn"] }) {
                return strange(name);
            }
            let path = given.path()?;
            let order = if is_run { plan::to(plan::RUN, &path).text(&[]).number(given.has("i").into()) } else { plan::to(plan::STOP, &path) };
            match plan::ask(order) {
                Ok(_) => done(&format!("Die Aufgabe \"{path}\" {}.", if is_run { "startet" } else { "ist beendet" })),
                Err(code) => refused(code),
            }
        }
        "change" => alter(&given),
        _ => None,
    }
}
fn strange(name: &str) -> Work {
    fail(&format!("FEHLER: schtasks kennt \"/{name}\" hier nicht."), 1)
}
fn status(state: &State) -> &'static str {
    match state.state {
        1 => "Deaktiviert",
        2 => "In Warteschlange",
        4 => "Wird ausgeführt",
        _ => "Bereit",
    }
}
/// Wie Windows Zeiten hier schreibt: 31.12.2026 20:00:00
fn stamp(time: i64) -> String {
    if time == 0 {
        return "Nicht zutreffend".into();
    }
    let ((year, month, day), clock) = (date(time.div_euclid(DAY)), time.rem_euclid(DAY));
    format!("{day:02}.{month:02}.{year} {:02}:{:02}:{:02}", clock / 3600, clock / 60 % 60, clock % 60)
}
fn query(given: &Given) -> Work {
    if let Some(name) = given.unknown(&["tn", "fo", "nh", "v", "xml"]) {
        return strange(name);
    }
    let mut all = match plan::all() {
        Ok(all) => all,
        Err(code) => return refused(code),
    };
    if let Some(path) = given.path() {
        // Ein Ordner mit `\` am Ende meint alles darin.
        all.retain(|one| matches(&one.path, &path) || given.value("tn").is_some_and(|name| name.ends_with('\\')) && matches(&one.path, &format!("{path}\\*")));
        if all.is_empty() {
            return refused(0x8007_0002);
        }
    }
    all.sort_by_key(|one| one.path.to_lowercase());
    if given.has("xml") {
        all.iter().for_each(|one| _ = say(&format!("{}\r\n", one.text.trim_end())));
        return Some(0);
    }
    let detailed = given.has("v");
    let names: &[&str] = if detailed { &["Aufgabenname", "Nächste Laufzeit", "Status", "Letzte Laufzeit", "Letztes Ergebnis", "Auszuführende Aufgabe", "Wann", "Als Benutzer ausführen"] } else { &["Aufgabenname", "Nächste Laufzeit", "Status"] };
    let row = |one: &State| {
        let mut row = vec![one.path.clone(), stamp(one.next), status(one).to_string()];
        if let (true, Ok(task)) = (detailed, Task::read(&one.text)) {
            let command = task.commands.first().map_or(String::new(), |command| format!("{} {}", command.path, command.arguments).trim_end().into());
            row.extend([stamp(one.last), (one.result as i32).to_string(), command, words::when(&task, 0), task.user.or(task.group).unwrap_or_default()]);
        }
        row.resize(names.len(), String::new());
        row
    };
    let head = !given.has("nh");
    match &given.value("fo").unwrap_or("table").to_lowercase()[..] {
        "csv" => {
            let line = |parts: &[String]| format!("\"{}\"\r\n", parts.join("\",\""));
            if head {
                say(&line(&names.iter().map(|name| name.to_string()).collect::<Vec<_>>()));
            }
            all.iter().for_each(|one| _ = say(&line(&row(one))));
        }
        "list" => all.iter().for_each(|one| {
            say("\r\n");
            names.iter().zip(row(one)).for_each(|(name, value)| _ = say(&format!("{:<30}{value}\r\n", format!("{name}:"))));
        }),
        "table" if detailed => return fail("FEHLER: Alle Angaben passen in keine Tabelle. Nimm dazu /fo list oder /fo csv.", 1),
        "table" => {
            let mut folder = None;
            for one in &all {
                let (here, name) = one.path.rsplit_once('\\').unwrap_or(("", &one.path));
                if folder != Some(here) {
                    folder = Some(here);
                    say(&format!("\r\nOrdner: {}\r\n", if here.is_empty() { "\\" } else { here }));
                    if head {
                        say(&format!("{:<40} {:<22} {:<15}\r\n{} {} {}\r\n", names[0], names[1], names[2], "=".repeat(40), "=".repeat(22), "=".repeat(15)));
                    }
                }
                say(&format!("{name:<40.40} {:<22} {:<15}\r\n", stamp(one.next), status(one)));
            }
            if all.is_empty() {
                say("INFORMATION: Es gibt keine Aufgaben, auf die du zugreifen darfst.\r\n");
            }
        }
        _ => return None,
    }
    Some(0)
}
/// `"C:\Ein Programm.exe" Rest` in Programm und Rest
fn split(line: &str) -> (&str, &str) {
    let line = line.trim();
    let (program, rest) = match line.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        Some(parts) => parts,
        None => line.split_once(' ').unwrap_or((line, "")),
    };
    (program, rest.trim())
}
fn account(name: &str) -> Option<String> {
    let plain = name.rsplit('\\').next().unwrap_or(name).to_lowercase();
    Some(match &plain[..] {
        "" | "system" | "s-1-5-18" => "S-1-5-18",
        "localservice" | "lokaler dienst" | "s-1-5-19" => "S-1-5-19",
        "networkservice" | "netzwerkdienst" | "s-1-5-20" => "S-1-5-20",
        _ => return None,
    }.into())
}
fn create(given: &Given) -> Work {
    if let Some(name) = given.unknown(&["tn", "tr", "sc", "mo", "d", "st", "sd", "ru", "rl", "f", "xml", "it", "np"]) {
        return strange(name);
    }
    let path = given.path()?;
    let mut changes = Vec::new();
    let text = if let Some(file) = given.value("xml") {
        let Ok(data) = sys::read_file(file) else { return fail(&format!("FEHLER: {file} lässt sich nicht lesen."), 1) };
        let Ok(text) = xml::decode(&data) else { return refused(0x8004_131a) };
        text.into_owned()
    } else {
        let (program, rest) = split(given.value("tr")?);
        changes.extend([Change::Source(""), Change::Command(program, rest, "")]);
        match when(given) {
            Ok(more) => changes.extend(more),
            Err(text) => return fail(&format!("FEHLER: {text}"), 1),
        }
        fresh()
    };
    let user = match given.has("ru").then(|| given.value("ru").unwrap_or("")) {
        None => None,
        Some(name) => match account(name) {
            Some(sid) => Some(sid),
            None => return fail("FEHLER: Mit /ru geht hier nur SYSTEM. Ohne /ru läuft die Aufgabe als du selbst.", 1),
        },
    };
    if let Some(sid) = &user {
        changes.push(Change::User(sid));
    }
    match given.value("rl").map(str::to_lowercase).as_deref() {
        None | Some("limited") => {}
        Some("highest") => changes.push(Change::Highest(true)),
        _ => return None,
    }
    let Ok(text) = change(&text, &changes) else { return refused(0x8004_131a) };
    let send = |how: u32| plan::ask(plan::to(plan::SET, &path).text(&units(&text)).number(how));
    let mut answer = send(if given.has("f") { 6 } else { 2 });
    if answer.as_ref().is_err_and(|code| *code == EXISTS) && sure(&format!("WARNUNG: Die Aufgabe \"{path}\" gibt es schon. Ersetzen (J/N)? ")) {
        answer = send(6);
    }
    match answer {
        Ok(_) => done(&format!("Die geplante Aufgabe \"{path}\" wurde erstellt.")),
        Err(EXISTS) => fail("Es bleibt alles, wie es ist.", 1),
        Err(code) => refused(code),
    }
}
fn sure(question: &str) -> bool {
    say(question);
    sys::read_line().line().and_then(|line| line.trim().chars().next()).is_some_and(|c| matches!(c, 'j' | 'J' | 'y' | 'Y'))
}
/// Was `/sc` und die Schalter dazu bedeuten
fn when(given: &Given) -> Result<Vec<Change<'static>>, String> {
    let kind = given.value("sc").ok_or("Es fehlt /sc, also wann die Aufgabe läuft.")?.to_lowercase();
    let now = now();
    let today = now.div_euclid(DAY) * DAY;
    let first = match given.value("sd") {
        Some(text) => read_day(text, now).ok_or("Ein Datum sieht so aus: 31.12.2026")?,
        None => today,
    };
    let clock = match given.value("st") {
        Some(text) => read_clock(text).ok_or("Eine Uhrzeit sieht so aus: 20:00")?,
        None if kind == "once" => return Err("Zu /sc once gehört eine Uhrzeit mit /st.".into()),
        None => now.rem_euclid(DAY) / 60 * 60,
    };
    let start = first + clock;
    let count = |most: u32| match given.value("mo") {
        Some(text) => text.parse().ok().filter(|count| (1..=most).contains(count)).ok_or(format!("Hinter /mo geht eine Zahl von 1 bis {most}.")),
        None => Ok(1u32),
    };
    let plain = |plan: Plan| {
        // Was nur beim Anmelden, Einschalten oder in Ruhe läuft, hat keinen Abstand.
        if given.has("mo") || given.has("d") { Err(format!("Zu /sc {kind} passen weder /mo noch /d.")) } else { Ok(vec![Change::Start(plan, None)]) }
    };
    Ok(match &kind[..] {
        "minute" => vec![Change::Start(Plan::Once(start), None), Change::Repeat(i64::from(count(1439)?) * 60)],
        "hourly" => vec![Change::Start(Plan::Once(start), None), Change::Repeat(i64::from(count(23)?) * 3600)],
        "daily" => vec![Change::Start(Plan::Daily(start), None), Change::Every(count(365)?)],
        "weekly" => {
            const NAMES: [(&str, &str); 7] = [("sun", "so"), ("mon", "mo"), ("tue", "di"), ("wed", "mi"), ("thu", "do"), ("fri", "fr"), ("sat", "sa")];
            let mut bits = 0;
            for name in given.value("d").unwrap_or("").to_lowercase().split(',').map(str::trim).filter(|name| !name.is_empty()) {
                bits |= if name == "*" { 0x7f } else { 1 << NAMES.iter().position(|names| names.0 == name || names.1 == name).ok_or("Tage heißen MON, TUE, WED, THU, FRI, SAT und SUN.")? };
            }
            let bits = if bits == 0 { 1 << weekday(first.div_euclid(DAY)) } else { bits };
            vec![Change::Start(Plan::Weekly(start, bits), None), Change::Every(count(52)?)]
        }
        "monthly" => {
            if count(1).is_err() {
                return Err("Monatlich geht nur jeden Monat.".into());
            }
            let day = given.value("d").map_or(Some(1), |text| text.parse().ok().filter(|day| (1..=31).contains(day))).ok_or("Zu /sc monthly gehört hinter /d ein Tag von 1 bis 31.")?;
            vec![Change::Start(Plan::Monthly(start, day), None)]
        }
        "once" => plain(Plan::Once(start))?,
        "onlogon" => plain(Plan::Logon)?,
        "onstart" => plain(Plan::Boot)?,
        "onidle" => plain(Plan::Idle)?,
        "onevent" => return Err("Aufgaben, die bei einem Ereignis starten, gehen unter NyuOS noch nicht.".into()),
        _ => return Err("Hinter /sc geht minute, hourly, daily, weekly, monthly, once, onlogon, onstart oder onidle.".into()),
    })
}
fn delete(given: &Given) -> Work {
    if let Some(name) = given.unknown(&["tn", "f"]) {
        return strange(name);
    }
    let path = given.path()?;
    let paths = if path == "\\*" {
        match plan::all() {
            Ok(all) => all.into_iter().map(|one| one.path).filter(|path| !path[1..].contains('\\')).collect(),
            Err(code) => return refused(code),
        }
    } else {
        vec![path.clone()]
    };
    if !given.has("f") && !sure(&format!("WARNUNG: Soll die Aufgabe \"{path}\" wirklich gelöscht werden (J/N)? ")) {
        return Some(0);
    }
    for path in paths {
        if let Err(code) = plan::ask(plan::to(plan::DELETE, &path)) {
            return refused(code);
        }
        done(&format!("Die geplante Aufgabe \"{path}\" wurde gelöscht."));
    }
    Some(0)
}
fn alter(given: &Given) -> Work {
    if let Some(name) = given.unknown(&["tn", "tr", "enable", "disable"]) {
        return strange(name);
    }
    let path = given.path()?;
    if !["tr", "enable", "disable"].iter().any(|name| given.has(name)) || given.has("enable") && given.has("disable") {
        return None;
    }
    let work = || {
        if let Some(line) = given.value("tr") {
            let (program, rest) = split(line);
            let text = change(&plan::state(&path)?.text, &[Change::Command(program, rest, "")]).map_err(|problem| problem as u32)?;
            plan::ask(plan::to(plan::SET, &path).text(&units(&text)).number(4))?;
        }
        if given.has("enable") || given.has("disable") {
            plan::ask(plan::to(plan::ENABLE, &path).number(given.has("enable").into()))?;
        }
        Ok(())
    };
    match work() {
        Ok(()) => done(&format!("Die geplante Aufgabe \"{path}\" wurde geändert.")),
        Err(code) => refused(code),
    }
}
