// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Programm soll zugehen und reagiert nicht: Nach fünf Sekunden kommt die Frage, ob es beendet werden soll.
//!
//! Gefragt wird mit der Karte aus `rights`. Antwortet das Programm doch noch oder ist sein Fenster weg, geht sie von selbst wieder zu.
use super::{rights::{Answer, Card, WINDOW}, *};
use crate::{process, rights};
use nt::Status;

/// So oft wird nachgesehen.
const LOOK: u64 = 250 * MILLISECOND;
const MOST: usize = 8;

/// Was auf der Karte steht, und um welches Fenster welches Prozesses es geht
struct Question {
    window: u32,
    process: u32,
    name: String,
    title: String,
}
static QUESTIONS: Mutex<VecDeque<Question>> = Mutex::new(VecDeque::new());
/// Setzt sich beim Aufwachen selbst zurück. Bliebe es gesetzt, liefe der Thread nach der ersten Frage ohne Pause.
static ASK: Event = Event::new(false);

impl Queue {
    /// Wie `is_stuck`, zählt aber auch mit, wenn der Thread schon das Letzte geholt hat und seitdem nicht wiederkommt.
    fn is_hung_at(&self, now: u64) -> bool {
        (self.busy.load(Relaxed) || !self.entries.lock().is_empty()) && now.saturating_sub(self.since.load(Relaxed)) > PATIENCE
    }
    /// Alles geholt, und der Thread wartet auf Neues.
    fn is_idle(&self) -> bool {
        !self.busy.load(Relaxed) && self.entries.lock().is_empty()
    }
    fn holds(&self, window: u32, message: u32) -> bool {
        self.entries.lock().iter().any(|one| one[..2] == [u64::from(window), u64::from(message)])
    }
}

/// Stellt die Fragen, eine nach der anderen. Der Schreibtisch selbst darf nicht warten.
pub fn start() {
    let asks = scheduler::spawn("Hänger", scheduler::NORMAL, || {
        // Die Prüfungen der Oberfläche brauchen den Schreibtisch für sich.
        #[cfg(feature = "selftest")]
        crate::selftest::MEASURED.wait(scheduler::FOREVER);
        loop {
            ASK.wait(scheduler::FOREVER);
            loop {
                // Eigene Anweisung, sonst bliebe die Sperre bis zur Antwort.
                let next = QUESTIONS.lock().pop_front();
                let Some(question) = next else { break };
                ask(&question);
            }
        }
    });
    if asks.is_none() {
        crate::println!("Zu wenig Speicher für Fragen zu hängenden Programmen");
    }
}
fn card(question: &Question) -> Card {
    Card { name: question.name.clone(), kind: question.title.clone().into(), sign: WINDOW, question: "Das Programm reagiert nicht".into(),
        about: "Du kannst warten, ob es sich wieder meldet. Beendest du es, ist Ungespeichertes weg.".into(), buttons: Some(["Warten", "Beenden"]), hung: Some(question.window), ..Card::default() }
}
fn ask(question: &Question) {
    if let Some(Answer::Yes(_)) = rights::ask_hung(card(question), || is_hung(question.window)) {
        // Die Nummer kann inzwischen ein anderer Prozess haben, das Fenster gehört aber noch diesem.
        if with(|desktop| desktop.process_of(question.window)).flatten() == Some(question.process) {
            process::terminate_one(question.process, Status(1));
        }
    }
}
fn is_hung(window: u32) -> bool {
    with(|desktop| desktop.is_hung(window, time::now())).unwrap_or(false)
}

impl Desktop {
    fn is_hung(&self, window: u32, now: u64) -> bool {
        self.find(window).and_then(|one| one.owner.as_ref()).is_some_and(|owner| owner.queue.is_hung_at(now))
    }
    /// Der Benutzer will dieses Fenster zu haben. Wer nicht reagiert, bekommt das nur einmal gesagt, sonst fragte er danach mehrmals.
    pub fn ask_to_close(&mut self, window: u32) {
        let Some(owner) = self.find(window).and_then(|one| one.owner.as_ref()) else { return };
        owner.program.sight.touch();
        if !owner.queue.holds(window, WM_CLOSE) {
            self.send(window, WM_CLOSE, 0, 0);
        }
        if !self.closing.contains(&window) && self.closing.len() < MOST {
            self.closing.push(window);
        }
    }
    /// Wer von denen, die zugehen sollen, reagiert nicht? Liefert, wann wieder nachzusehen ist.
    pub fn animate_hung(&mut self) -> Option<u64> {
        self.animate_hung_at(time::now())
    }
    pub fn animate_hung_at(&mut self, now: u64) -> Option<u64> {
        // Die Frage hat sich erledigt.
        if let Some(window) = self.ask.as_ref().and_then(|ask| ask.hangs()) {
            if !self.is_hung(window, now) {
                self.answer_ask(Answer::Later);
            }
            return Some(now + LOOK);
        }
        for window in core::mem::take(&mut self.closing) {
            let Some(one) = self.find(window) else { continue };
            let Some(owner) = &one.owner else { continue };
            if owner.queue.is_hung_at(now) {
                let question = Question { window, process: owner.process, name: self.start.name_of(&dock::path_of(one)), title: one.title.clone() };
                let mut all = QUESTIONS.lock();
                if all.len() < MOST && all.iter().all(|other| other.process != question.process) {
                    all.push_back(question);
                }
                drop(all);
                ASK.signal();
            } else if !owner.queue.is_idle() {
                self.closing.push(window);
            }
        }
        (!self.closing.is_empty()).then_some(now + LOOK)
    }
}

/// `window` gehört `owner`, und niemand holt dessen Nachrichten ab.
#[cfg(feature = "selftest")]
pub fn test(owner: &Owner, window: u32) {
    let queue = &owner.queue;
    queue.entries.lock().clear();
    queue.busy.store(false, Relaxed);
    let asked = || QUESTIONS.lock().drain(..).map(|one| (one.window, one.process)).collect::<Vec<_>>();
    let closes = || queue.entries.lock().iter().filter(|one| one[1] == u64::from(WM_CLOSE)).count();
    let turn = |ahead: u64| with(|d| d.animate_hung_at(time::now() + ahead)).unwrap();
    let press = || with(|d| d.close(window)).unwrap();
    asked();

    // Es holt nichts ab: Erst nach fünf Sekunden kommt die Frage, und so oft jemand auch klickt, zugehen soll es nur einmal.
    press();
    press();
    assert!(closes() == 1 && turn(0).is_some() && turn(PATIENCE - SECOND).is_some() && asked().is_empty(), "Zu früh gefragt");
    ASK.wait(0);
    assert!(turn(PATIENCE + SECOND).is_none() && asked() == [(window, owner.process)], "Nicht gefragt");
    // Eine Frage weckt einmal, danach schläft der Thread wieder.
    assert!(ASK.wait(0) && !ASK.wait(0), "Der Thread für die Fragen liefe ohne Pause");
    // Danach erst wieder nach dem nächsten Klick
    assert!(turn(2 * PATIENCE).is_none() && asked().is_empty());
    press();
    assert!(turn(PATIENCE + SECOND).is_none() && asked().len() == 1);

    // Es hat das Letzte geholt und kommt nicht wieder.
    queue.entries.lock().clear();
    press();
    assert!(queue.next(0).is_some_and(|one| one[1] == u64::from(WM_CLOSE)));
    assert!(turn(PATIENCE + SECOND).is_none() && asked().len() == 1, "Hängt beim Schließen");
    // Es hat es geholt und fragt weiter, etwa ob es speichern soll: Das geht niemanden etwas an.
    press();
    assert!(queue.next(0).is_some() && queue.next(0).is_none());
    assert!(turn(PATIENCE + SECOND).is_none() && asked().is_empty(), "Reagiert doch");

    // Die Karte: Vorausgewählt ist Warten. Meldet sich das Programm, geht sie von selbst zu.
    press();
    let question = Question { window, process: owner.process, name: "Probe".into(), title: "Fenster".into() };
    // Für den Schreibtisch selbst hängt es noch nicht, die fünf Sekunden sind nur vorgespielt. Kommt er dazwischen, schließt er die Karte zu Recht.
    while !with(|d| {
        if d.ask.is_none() {
            return false;
        }
        d.paint();
        assert!(d.animate_hung_at(time::now() + PATIENCE + SECOND).is_some() && d.ask.is_some(), "Karte weg, obwohl es hängt");
        queue.entries.lock().clear();
        d.animate_hung_at(time::now() + PATIENCE + SECOND);
        assert!(d.ask.is_none() && matches!(super::rights::next_answer(), Some(Answer::Later)), "Karte bleibt stehen");
        d.closing.clear();
        true
    }).unwrap() {
        super::rights::open(None, card(&question), Vec::new(), false).unwrap();
    }
}
