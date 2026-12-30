// SPDX-License-Identifier: GPL-2.0-or-later
//! Zurückgezogene Zertifikate: Merkt sich, was `widerruf.exe` herausgefunden hat.
//!
//! Der Kernel liest keine Zertifikate dafür, er vergleicht nur Prüfsummen. Ein Ergebnis gehört immer zum ganzen Weg bis zum Stammzertifikat. Reicht
//! ein Programm einen erfundenen ein, merkt es sich damit nur etwas über den erfundenen.
use crate::{helper, network, process::Process, scheduler::{sleep_until, Mutex}, security::Token, time::{self, SystemTime, SECOND}};
use alloc::{collections::BTreeMap, vec, vec::Vec};
use zert::revoked::{name_of, Answer, State, LONGEST_ORDER};

/// So viel wie bei Windows. Gehen auf dem Weg Pakete verloren, reicht weniger auf langsamen PCs nicht.
pub const HELP: u64 = 15 * SECOND;
/// So lange fragt niemand noch einmal, wenn keine Antwort kam.
const PAUSE: u64 = 600 * SECOND;
/// Aussteller geben neue Listen heraus, lange bevor die alten ablaufen.
const FRESH: u64 = 12 * 3600 * SECOND;
const MOST: usize = 4096;
/// So viele fragen zugleich, und so viele davon für dasselbe Programm. Alle anderen warten.
const HELPERS: usize = 16;
const HELPERS_EACH: usize = 2;

#[derive(Clone, Copy)]
struct Known {
    answer: Answer,
    heard: u64,
    /// So lange durfte die Frage dauern.
    patience: u64,
}
static KNOWN: Mutex<BTreeMap<[u8; 32], Known>> = Mutex::new(BTreeMap::new());
/// Aussteller, die schon einmal geantwortet haben, und bis wann das gilt
static ISSUERS: Mutex<BTreeMap<[u8; 32], u64>> = Mutex::new(BTreeMap::new());
/// Für wen gerade gefragt wird
static BUSY: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn seconds() -> u64 {
    (SystemTime::now().0 / 10_000_000).saturating_sub(11_644_473_600)
}
impl Known {
    fn is_valid(&self, now: u64) -> bool {
        matches!(self.answer.state, State::Good | State::Revoked(_)) && self.answer.until >= now
    }
    /// Muss dafür niemand mehr ins Netz? Kam keine Antwort, gilt das nur für den, der auch nicht länger warten will.
    fn is_fresh(&self, now: u64, patience: u64) -> bool {
        let age = time::now() - self.heard;
        if self.is_valid(now) { age < FRESH } else { !matches!(self.answer.state, State::Good | State::Revoked(_)) && age < PAUSE && patience <= self.patience }
    }
}
/// Für jedes Zertifikat auf dem Weg außer dem letzten. `patience`: so lange darf es dauern, 0 heißt ohne ins Netz zu gehen.
pub fn check(caller: Option<&Process>, path: &[&[u8]], patience: u64) -> Vec<Answer> {
    let unknown = Answer { state: State::Offline, until: 0 };
    let names: Vec<_> = (0..path.len().saturating_sub(1)).map(|at| name_of(&path[at..])).collect();
    // `None`, solange noch etwas fehlt
    let look = |any: bool| {
        let (known, now) = (KNOWN.lock(), seconds());
        names.iter().map(|name| known.get(name).filter(|one| one.is_fresh(now, patience) || any && one.is_valid(now)).map(|one| one.answer).or(any.then_some(unknown))).collect::<Option<Vec<_>>>()
    };
    // Wer nicht warten will, bekommt bei Windows trotzdem Auskunft aus jeder Liste, die schon da ist, und die nennt alle Zertifikate des Ausstellers.
    // Hier liegen keine Listen, nur Ergebnisse. Gab es für denselben Aussteller schon eins, fragen wir deshalb doch.
    let has_list = |at: usize| ISSUERS.lock().get(&name_of(&path[at + 1..])).is_some_and(|&until| until >= seconds());
    let patience = if patience == 0 && look(false).is_none() && (0..names.len()).all(has_list) { HELP } else { patience };
    // Ohne Verbindung wartet niemand umsonst.
    if let Some(all) = look(patience == 0 || network::place().is_none()) {
        return all;
    }
    let (id, end) = (caller.map_or(0, |caller| caller.id), time::now() + patience);
    loop {
        {
            let mut busy = BUSY.lock();
            if busy.len() < HELPERS && busy.iter().filter(|&&one| one == id).count() < HELPERS_EACH {
                busy.push(id);
                break;
            }
        }
        if time::now() >= end || caller.is_some_and(Process::is_ending) {
            return look(true).unwrap_or_default();
        }
        sleep_until(time::now() + SECOND / 20);
        if let Some(all) = look(false) {
            return all;
        }
    }
    let result = look(false).or_else(|| {
        let left = end.saturating_sub(time::now());
        // Es soll fertig sein, bevor hier niemand mehr zuhört. Starten und antworten braucht auch etwas Zeit.
        let mut order = seconds().to_le_bytes().to_vec();
        order.extend(((left * 3 / 4 * 1000 / SECOND) as u32).to_le_bytes());
        for one in path {
            order.extend((one.len() as u32).to_le_bytes());
            order.extend_from_slice(one);
        }
        let answers = Token::asking().and_then(|token| helper::run("widerruf", &order, token, left, LONGEST_ORDER as u32 + 4096, true)).ok().and_then(|bytes| {
            let all = bytes.as_chunks().0.iter().map(Answer::read).collect::<Option<Vec<_>>>()?;
            (all.len() == names.len() && all.len() * Answer::SIZE == bytes.len()).then_some(all)
        });
        // Auch ein Fehlschlag zählt, sonst wartete der Nächste gleich wieder.
        let answers = answers.unwrap_or_else(|| vec![unknown; names.len()]);
        for (at, answer) in answers.iter().enumerate().filter(|(_, answer)| matches!(answer.state, State::Good | State::Revoked(_))) {
            let mut issuers = ISSUERS.lock();
            if issuers.len() >= MOST {
                issuers.clear();
            }
            issuers.insert(name_of(&path[at + 1..]), answer.until);
        }
        keep(&names, &answers, patience);
        None
    });
    let mut busy = BUSY.lock();
    if let Some(at) = busy.iter().position(|&one| one == id) {
        busy.swap_remove(at);
    }
    drop(busy);
    result.or_else(|| look(true)).unwrap_or_default()
}
fn keep(names: &[[u8; 32]], answers: &[Answer], patience: u64) {
    let (mut known, now, heard) = (KNOWN.lock(), seconds(), time::now());
    for (name, &answer) in names.iter().zip(answers) {
        let new = Known { answer, heard, patience };
        // Wer den Weg zum Aussteller versperrt, soll damit nichts vergessen machen.
        if !new.is_valid(now) && known.get(name).is_some_and(|old| old.is_valid(now)) {
            continue;
        }
        if known.len() >= MOST && !known.contains_key(name) {
            let oldest = known.iter().min_by_key(|one| one.1.heard).map(|one| *one.0);
            oldest.and_then(|oldest| known.remove(&oldest));
        }
        known.insert(*name, new);
    }
}
#[cfg(feature = "selftest")]
pub fn has_asked() -> bool {
    !KNOWN.lock().is_empty()
}
