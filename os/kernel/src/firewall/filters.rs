// SPDX-License-Identifier: GPL-2.0-or-later
//! Die eigenen Regeln des Benutzers, nach Programm, Port, Protokoll und Adresse. Was sie bedeuten, steht in `netz::filter`, durchgesetzt werden sie im Netzstapel.
//!
//! Ändern kann sie nur das Admin Center. Alles, was danach mehr durchlässt als vorher, gilt erst nach einem Ja auf der Karte, die der Kernel zeichnet.
//! Strenger wird es sofort.
use super::{everyone_of, here, identify_path, judge_in, maker, show, with_rules, KIND, RUNNING};
use crate::{desktop::rights::{self as card, Card, Choice}, fat, network, println, process::Process, scheduler::{Event, Mutex, FOREVER}, time::{self, SystemTime, MILLISECOND, SECOND}};
use alloc::{format, string::{String, ToString}, sync::Arc, vec::Vec};
use core::sync::atomic::Ordering::Relaxed;
use netz::{filter::{decide, read_filters, read_line, read_peers, said, slot_of, write_filters, Defaults, Filter, Flow, Preset, Until, Verdict, Why, MOST_FILTERS}, wire::Address};
use nt::Status;

const PLACE: &str = r"C:\Windows\Firewall-Regeln.txt";
const PLACE_NEW: &str = r"C:\Windows\Firewall-Regeln.neu";
const SECONDS_TO_1970: u64 = 11_644_473_600;
/// So oft wird nachgesehen, welche Regeln gegriffen haben, und so oft landet das höchstens auf dem Datenträger.
const LOOK: u64 = 60 * SECOND;
const SAVE: u64 = 900;

struct Store {
    /// `None`, solange sie sich nicht lesen ließen. Dann ist alles zu, und nichts wird überschrieben.
    filters: Option<Vec<Filter>>,
    defaults: Defaults,
    /// Regeln, deren Programm es so nicht mehr gibt: Ein laufendes hat denselben Pfad, aber einen anderen Inhalt.
    stale: Vec<u32>,
    /// Es gibt Treffer, die noch nicht gespeichert sind, seit dieser Zeit.
    dirty: Option<u64>,
}
static STORE: Mutex<Store> = Mutex::new(Store { filters: None, defaults: [Preset { closed: true, strict: false }; 3], stale: Vec::new(), dirty: None });
/// Eine Änderung nach der anderen, sonst entschiede die Karte über einen Stand, den es nicht mehr gibt.
static CHANGING: Mutex<Option<Arc<Question>>> = Mutex::new(None);

/// Was auf der Karte steht, und die Antwort
pub struct Question {
    number: u32,
    title: (&'static str, String, &'static str),
    text: String,
    rows: Vec<(&'static str, String)>,
    answer: Mutex<Option<bool>>,
    done: Event,
}

fn now() -> u64 {
    (SystemTime::now().0 / 10_000_000).saturating_sub(SECONDS_TO_1970)
}
pub fn init() {
    match super::load(PLACE) {
        Err(status) => println!("Eigene Firewall-Regeln nicht lesbar: {}", status.text()),
        Ok(text) => {
            let mut store = STORE.lock();
            let read = if text.is_empty() { Some(Default::default()) } else { core::str::from_utf8(&text).ok().and_then(read_filters) };
            match read {
                Some((filters, defaults)) => (store.filters, store.defaults) = (Some(filters), defaults),
                None => println!("Eigene Firewall-Regeln beschädigt, von außen bleibt alles zu"),
            }
        }
    }
}
fn save(store: &mut Store) -> Result<(), Status> {
    let Some(filters) = &store.filters else { return Err(Status::IO_DEVICE_ERROR) };
    fat::replace(PLACE, PLACE_NEW, write_filters(filters, &store.defaults, true).as_bytes())?;
    store.dirty = None;
    Ok(())
}
/// Gibt dem Netzstapel den neuen Stand. Was danach nicht mehr darf, endet sofort.
pub fn apply() {
    let (filters, defaults) = {
        let store = STORE.lock();
        (store.filters.clone().unwrap_or_default(), store.defaults)
    };
    // Erst wer dazugehört, dann die Regeln, damit keine einen Augenblick lang für niemanden gilt.
    let running: Vec<(u32, Vec<(String, [u8; 32])>)> = RUNNING.lock().iter().map(|running| (running.process, everyone_of(running))).collect();
    for (process, files) in running {
        enroll(process, &files);
    }
    network::set_filters(filters.into_iter().filter(|filter| filter.on).collect(), defaults, KIND.load(Relaxed));
}
/// Sagt dem Netzstapel, welche Regeln für diesen Prozess gelten. `true`, wenn es welche gibt.
pub fn enroll(process: u32, files: &[(String, [u8; 32])]) -> bool {
    let own: Vec<u32> = {
        let mut store = STORE.lock();
        let Store { filters, stale, .. } = &mut *store;
        let own = filters.iter().flatten().filter(|filter| !filter.path.is_empty());
        for filter in own.clone().filter(|filter| !filter.blocks) {
            if let Some(file) = files.iter().find(|file| filter.is_at(&file.0)) {
                stale.retain(|&id| id != filter.id);
                if file.1 != filter.hash {
                    stale.push(filter.id);
                }
            }
        }
        own.filter(|filter| filter.is_for(files)).map(|filter| filter.id).collect()
    };
    let any = !own.is_empty();
    network::enroll(process, files.first().map_or("", |file| &file.0), own);
    any
}
/// Trägt ein, was gegriffen hat, und nimmt weg, was abgelaufen ist. Zurück kommt, wann es wieder so weit ist.
pub fn look() -> u64 {
    let (hits, now) = (network::filter_hits(), now());
    let mut store = STORE.lock();
    let store = &mut *store;
    let Some(filters) = &mut store.filters else { return time::now() + LOOK };
    for (id, at) in hits {
        if let Some(filter) = filters.iter_mut().find(|filter| filter.id == id) {
            filter.last = now.saturating_sub((time::now() / MILLISECOND).saturating_sub(at) / 1000);
            store.dirty.get_or_insert(now);
        }
    }
    let before = filters.len();
    filters.retain(|filter| !matches!(filter.until, Until::Time(end) if end <= now));
    let over = filters.len() < before;
    let next = filters.iter().filter_map(|filter| if let Until::Time(end) = filter.until { Some((end - now) * SECOND) } else { None }).min().unwrap_or(LOOK).min(LOOK);
    if over || store.dirty.is_some_and(|since| now >= since + SAVE) {
        let _ = save(store); // Ein schreibgeschützter Datenträger merkt sich nichts.
    }
    if over {
        super::ANSWERED.signal();
    }
    time::now() + next
}

/// Ein Auftrag vom Admin Center als Text, die Antwort auch. Die erste Zeile sagt, was es sein soll.
pub fn order(caller: &Process, text: &str) -> Result<String, Status> {
    if !super::is_admin_center(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let (order, rest) = text.split_once('\n').unwrap_or((text, ""));
    let mut parts = order.split('\t');
    match parts.next().unwrap_or("") {
        "liste" => {
            look();
            let store = STORE.lock();
            let filters = store.filters.as_ref().ok_or(Status::IO_DEVICE_ERROR)?;
            let stale: Vec<String> = store.stale.iter().map(|id| id.to_string()).collect();
            let out = format!("{}\t{}\n{}", now(), stale.join(","), write_filters(filters, &store.defaults, false));
            drop(store);
            let (net, name) = here();
            Ok(format!("{net}\t{name}\t{out}"))
        }
        "setze" => set(read_line(rest.trim_end_matches('\n')).ok_or(Status::INVALID_PARAMETER)?).map(|id| id.to_string()),
        "weg" => {
            let id = number(parts.next())?;
            let old = find(id)?;
            if Filter::loosens(None, Some(&old)) {
                confirm(("Regel „", old.name.clone(), "“ löschen?"), format!("Dann gilt nicht mehr: {}", said(&old)), &old.path)?;
            }
            change(|store| store.filters.iter_mut().for_each(|filters| filters.retain(|filter| filter.id != id)))
        }
        "vorgabe" => {
            let slot = number(parts.next())? as usize;
            let flags = number(parts.next())?;
            let new = Preset { closed: flags & 1 != 0, strict: flags & 2 != 0 };
            let old = *STORE.lock().defaults.get(slot).filter(|_| flags < 4).ok_or(Status::INVALID_PARAMETER)?;
            let name = ["Privat", "Domäne", "Öffentlich"][slot];
            if old.closed && !new.closed || old.strict && !new.strict {
                let text = if old.closed && !new.closed { "Was du erlaubt hast, ist dann wieder von außen erreichbar." } else { "Unbekannte Programme fragen dann wieder, statt gleich blockiert zu werden." };
                confirm(("Schutz im Netz „", name.into(), "“ lockern?"), text.into(), "")?;
            }
            change(|store| store.defaults[slot] = new)
        }
        "blockiert" => Ok(network::blocked().into_iter().map(|(age, one)| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", now().saturating_sub(age / 1000), one.count, u8::from(one.flow.incoming), u8::from(one.flow.tcp),
            netz::filter::write_peers(&netz::filter::Peers { near: false, ranges: alloc::vec![(one.flow.ip, one.flow.ip)] }), one.flow.port, why(one.why), one.path)).collect()),
        "pruefen" => {
            let (incoming, tcp, port) = (number(parts.next())? != 0, number(parts.next())? != 0, number(parts.next())?);
            let ip = parts.next().and_then(read_peers).and_then(|peers| peers.ranges.first().copied()).ok_or(Status::INVALID_PARAMETER)?.0;
            let port = u16::try_from(port).map_err(|_| Status::INVALID_PARAMETER)?;
            try_out(incoming, tcp, port, ip, parts.next().unwrap_or(""))
        }
        _ => Err(Status::INVALID_PARAMETER),
    }
}
fn number(text: Option<&str>) -> Result<u32, Status> {
    text.and_then(|text| text.parse().ok()).ok_or(Status::INVALID_PARAMETER)
}
fn why(why: Why) -> String {
    match why {
        Why::Filter(id) => id.to_string(),
        Why::Yes => "ja".into(),
        Why::No => "nein".into(),
        Why::Default => "vorgabe".into(),
        Why::Nothing => "nichts".into(),
    }
}
fn find(id: u32) -> Result<Filter, Status> {
    STORE.lock().filters.as_ref().ok_or(Status::IO_DEVICE_ERROR)?.iter().find(|filter| filter.id == id).cloned().ok_or(Status::OBJECT_NAME_NOT_FOUND)
}
/// Ändert, speichert und setzt es durch. Strenger gilt es auch dann, wenn es sich nicht speichern lässt. Das meldet erst der Rückgabewert.
fn change(work: impl FnOnce(&mut Store)) -> Result<String, Status> {
    let saved = {
        let mut store = STORE.lock();
        if store.filters.is_none() {
            return Err(Status::IO_DEVICE_ERROR);
        }
        work(&mut store);
        save(&mut store)
    };
    apply();
    saved.map(|()| String::new())
}
/// Eine neue Regel (Nummer 0) oder eine geänderte. Zurück kommt ihre Nummer.
fn set(mut new: Filter) -> Result<u32, Status> {
    let old = if new.id == 0 { None } else { Some(find(new.id)?) };
    if matches!(new.until, Until::Time(end) if end <= now()) {
        return Err(Status::INVALID_PARAMETER);
    }
    let same = old.as_ref().is_some_and(|old| old.is_at(&new.path) && old.hash == new.hash);
    if new.path.is_empty() {
        new.hash = [0; 32];
    } else if !new.blocks && !same {
        // Erlaubt wird genau die Datei, die jetzt dort liegt.
        (new.path, new.hash) = identify_path(&new.path)?;
    }
    new.last = old.as_ref().map_or(0, |old| old.last);
    if Filter::loosens(Some(&new), old.as_ref()) {
        let title = match &old {
            Some(old) if old.blocks && !new.on => ("Regel „", new.name.clone(), "“ ausschalten?"),
            Some(old) if old.on => ("Regel „", new.name.clone(), "“ ändern?"),
            _ => ("Regel „", new.name.clone(), "“ einschalten?"),
        };
        let text = if new.on { said(&new) } else { format!("Dann gilt nicht mehr: {}", said(&new)) };
        confirm(title, text, &new.path)?;
    }
    let mut result = Ok(new.id);
    let saved = change(|store| {
        let Some(filters) = &mut store.filters else { return };
        let full = filters.len() >= MOST_FILTERS;
        match filters.iter_mut().find(|filter| filter.id == new.id) {
            Some(filter) => *filter = new,
            None if full => result = Err(Status::INSUFFICIENT_RESOURCES),
            None => {
                new.id = (1..).find(|id| filters.iter().all(|filter| filter.id != *id)).unwrap_or(1);
                result = Ok(new.id);
                filters.push(new);
            }
        }
    });
    result.and_then(|id| saved.map(|_| id))
}
/// Wartet auf ein Ja des Benutzers. Alles andere ist ein Nein.
fn confirm(title: (&'static str, String, &'static str), text: String, path: &str) -> Result<(), Status> {
    let rows = if path.is_empty() { Vec::new() } else {
        let maker = identify_path(path).ok().and_then(|(path, hash)| maker(&path, &hash)).unwrap_or_else(|| "Unbekannt".into());
        alloc::vec![("Hersteller", maker), ("Datei", path.into())]
    };
    let question = Arc::new(Question { number: super::NUMBER.fetch_add(1, Relaxed), title, text, rows, answer: Mutex::new(None), done: Event::new(true) });
    {
        let mut open = CHANGING.lock();
        if open.is_some() {
            return Err(Status::DEVICE_BUSY);
        }
        *open = Some(question.clone());
    }
    super::ASK.signal();
    question.done.wait_program(FOREVER);
    *CHANGING.lock() = None;
    card::withdraw(question.number);
    let answer = *question.answer.lock();
    if answer == Some(true) { Ok(()) } else { Err(Status::CANCELLED) }
}
/// Zeigt die Karte zu einer Änderung, wenn eine ansteht. Läuft im Thread für alle Fragen.
pub fn ask_next() -> bool {
    let Some(question) = CHANGING.lock().clone().filter(|question| question.answer.lock().is_none()) else { return false };
    let is_open = || CHANGING.lock().as_ref().is_some_and(|other| Arc::ptr_eq(other, &question));
    let answer = show(is_open, || Card::of_network(question.rows.clone(), true, Choice { number: question.number, title: question.title.clone(), text: question.text.clone(),
        hint: "Ändern kannst du das jederzeit im Admin Center.", nets: 1, here: 0, microphone: false, plain: true }));
    if let Some(answer) = answer {
        *question.answer.lock() = Some(matches!(answer, card::Answer::Nets(_)));
        question.done.signal();
    }
    true
}
/// Was mit einer solchen Anfrage geschähe. Es wird nur gerechnet, nichts verschickt.
fn try_out(incoming: bool, tcp: bool, port: u16, ip: u128, path: &str) -> Result<String, Status> {
    let files = if path.is_empty() { Vec::new() } else { alloc::vec![identify_path(path)?] };
    let answer = with_rules(|rules| judge_in(rules, &files, incoming))?;
    let answer = if files.is_empty() { netz::firewall::Permission::Unknown } else { answer };
    let (own, peer) = if incoming { (port, Address { ip, port: 0 }) } else { (0, Address { ip, port }) };
    let flow = Flow { incoming, tcp, own, peer, near: network::is_near(ip) };
    let store = STORE.lock();
    let (filters, net) = (store.filters.as_ref().ok_or(Status::IO_DEVICE_ERROR)?, KIND.load(Relaxed));
    let verdict = decide(filters.iter(), store.defaults[slot_of(net)], net, answer, &flow, |filter| filter.path.is_empty() || filter.is_for(&files));
    Ok(match verdict {
        Verdict::Pass(because) => format!("ja\t{}", why(because)),
        Verdict::Block(because) => format!("nein\t{}", why(because)),
        Verdict::Ask => "fragt\t".into(),
    })
}

/// Strenges gilt sofort und ohne Karte, liest sich so wieder ein, und was abläuft, verschwindet.
#[cfg(feature = "selftest")]
pub fn test(stranger: &Process) {
    assert!(order(stranger, "liste") == Err(Status::ACCESS_DENIED) && order(stranger, "weg\t1") == Err(Status::ACCESS_DENIED));
    let ip = read_peers("203.0.113.9").unwrap().ranges[0].0;
    let ask = |port| try_out(true, true, port, ip, "").unwrap();
    let rule = |port: u16, until| Filter { name: format!("Test {port}"), on: true, incoming: true, blocks: true, protocol: netz::filter::Protocol::Tcp, ports: alloc::vec![(port, port)],
        nets: netz::firewall::PRIVATE | netz::firewall::DOMAIN | netz::firewall::PUBLIC, until, ..Filter::default() };
    let id = set(rule(4711, Until::Always)).unwrap();
    assert!(ask(4711) == format!("nein\t{id}") && !ask(4712).ends_with(&format!("\t{id}")), "{} {}", ask(4711), ask(4712));
    // Eine erlaubende Regel, die aus ist, braucht noch kein Ja und bewirkt auch nichts.
    let off = set(Filter { on: false, blocks: false, ..rule(4713, Until::Always) }).unwrap();
    assert!(off != id && ask(4713).starts_with("nein") && !ask(4713).ends_with(&format!("\t{off}")));
    assert!(set(rule(4714, Until::Time(now() - 1))) == Err(Status::INVALID_PARAMETER) && set(Filter { id: 60_000, ..rule(4714, Until::Always) }) == Err(Status::OBJECT_NAME_NOT_FOUND));
    let short = set(rule(4715, Until::Time(now() + 3600))).unwrap();
    *STORE.lock() = Store { filters: None, defaults: Defaults::default(), stale: Vec::new(), dirty: None };
    init();
    assert!([id, off, short].iter().all(|&id| find(id).is_ok()) && find(id).unwrap().ports == [(4711, 4711)] && !find(off).unwrap().on);
    STORE.lock().filters.iter_mut().flatten().filter(|filter| filter.id == short).for_each(|filter| filter.until = Until::Time(now()));
    look();
    assert!(find(short).is_err() && find(id).is_ok());
    change(|store| store.filters.iter_mut().for_each(|filters| filters.retain(|filter| filter.id != id && filter.id != off))).unwrap();
    assert!(!ask(4711).ends_with(&format!("\t{id}")));
}
