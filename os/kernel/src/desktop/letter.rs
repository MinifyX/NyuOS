// SPDX-License-Identifier: GPL-2.0-or-later
//! Daten von einem Fenster an ein anderes desselben Programms (WM_COPYDATA).
//! Zwischen verschiedenen Programmen kommen nur Dateien an, die der Benutzer selbst hinüberzieht, siehe `carry`.
//!
//! Der Kernel kopiert die Daten, der Absender wartet auf die Antwort. Sie kommt immer: Verschwindet das Fenster oder
//! schließt der Empfänger sein Handle, lautet sie 0.
use super::*;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Bytes je Nachricht und für alle zusammen
pub const MOST: usize = 256 << 10;
const MOST_ALL: usize = 4 << 20;
/// Ungelesene je Thread
const MOST_WAITING: usize = 32;
static USED: AtomicUsize = AtomicUsize::new(0);

/// Beim Absender
pub struct Reply {
    value: Mutex<Option<u64>>,
    pub done: Event,
}
impl Reply {
    pub(super) fn new() -> Self {
        Reply { value: Mutex::new(None), done: Event::new(true) }
    }
    fn set(&self, value: u64) {
        self.value.lock().get_or_insert(value);
        self.done.signal();
    }
    pub fn value(&self) -> Option<u64> {
        *self.value.lock()
    }
}
/// Beim Empfänger
pub struct Answer(Arc<Reply>);
impl Answer {
    pub(super) fn new(reply: &Arc<Reply>) -> Self {
        Answer(reply.clone())
    }
    pub fn give(&self, value: u64) {
        self.0.set(value);
    }
}
impl Drop for Answer {
    fn drop(&mut self) {
        self.0.set(0);
    }
}

pub struct Data {
    pub bytes: Vec<u8>,
    counted: usize,
}
impl Data {
    /// `fill` holt die Daten aus dem Programm.
    pub fn new(length: usize, fill: impl FnOnce(&mut [u8]) -> Result<(), Status>) -> Result<Self, Status> {
        if length > MOST {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let mut data = Data { bytes: Vec::new(), counted: length };
        if USED.fetch_add(length, Relaxed) + length > MOST_ALL {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        data.bytes.try_reserve_exact(length).map_err(|_| Status::NO_MEMORY)?;
        data.bytes.resize(length, 0);
        if length != 0 {
            fill(&mut data.bytes)?; // Ohne Daten darf auch die Adresse fehlen.
        }
        Ok(data)
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        USED.fetch_sub(self.counted, Relaxed);
    }
}

pub struct Letter {
    pub window: u32,
    /// Zwei Werte, die der Absender frei wählt
    pub values: [u64; 2],
    pub data: Data,
    /// `LETTER_FILES` sind Dateien, siehe `carry`, `LETTER_ASKS` ist eine Bitte an das Fenster selbst. 0 = WM_COPYDATA
    pub kind: u64,
    pub answer: Arc<Answer>,
}
impl Letter {
    /// Fenster, zwei Werte, Länge
    pub fn info(&self) -> [u64; 4] {
        [u64::from(self.window) | self.kind, self.values[0], self.values[1], self.data.bytes.len() as u64]
    }
    /// Der Absender wartet nicht mehr.
    fn is_abandoned(&self) -> bool {
        Arc::strong_count(&self.answer.0) == 1
    }
}

impl Queue {
    pub(super) fn deliver(&self, letter: Letter) -> Result<(), Status> {
        let mut letters = self.letters.lock();
        letters.retain(|letter| !letter.is_abandoned());
        if letters.len() >= MOST_WAITING || letters.try_reserve(1).is_err() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        self.add([0, EVENT_LETTER.into(), 0, 0, time::now() / MILLISECOND, 0])?;
        letters.push_back(letter);
        Ok(())
    }
    /// Holt die älteste ab. Passt sie nicht in `length` Bytes, bleibt sie liegen, und es gibt nur ihre Angaben.
    pub fn take_letter(&self, length: usize) -> Result<Letter, Option<[u64; 4]>> {
        let mut letters = self.letters.lock();
        letters.retain(|letter| !letter.is_abandoned());
        match letters.front() {
            None => Err(None),
            Some(letter) if letter.data.bytes.len() > length => Err(Some(letter.info())),
            Some(_) => letters.pop_front().ok_or(None),
        }
    }
    pub(super) fn drop_letters(&self, window: u32) {
        self.letters.lock().retain(|letter| letter.window != window);
    }
}

/// Ein Fenster desselben Programms auf diesem Desktop, von vorn nach hinten. `name` 0 = jede Klasse. `after`: erst danach suchen
/// Ein Fenster ohne Namen lässt sich nicht finden. Fenster nur für Nachrichten haben gerade Nummern, nach ihnen muss man gezielt fragen.
pub fn find_window(caller: &Caller, desk: &Arc<Desk>, name: u64, title: Option<&str>, after: u32) -> Option<u32> {
    let desktop = DESKTOP.lock();
    let mut windows = desktop.as_ref()?.windows.iter().rev();
    if after != 0 {
        windows.find(|window| window.id == after)?;
    }
    windows.find(|window| {
        window.owner.as_ref().is_some_and(|owner| Arc::ptr_eq(&owner.desk, desk) && owner.allows(caller)) && !window.is_hosted()
            && (window.name == name && name != 0 || name == 0 && window.name & 1 != 0) && title.is_none_or(|title| window.title == title)
    }).map(|window| window.id)
}
/// Thread und Prozess eines Fensters, siehe `Owner::shows`
pub fn owner_of(caller: &Caller, window: u32) -> Option<[u32; 2]> {
    let desktop = DESKTOP.lock();
    let desktop = desktop.as_ref()?;
    let owner = desktop.find(window).filter(|window| desktop.may_see(caller, window))?.owner.as_ref()?;
    Some([owner.thread, owner.process])
}
/// `kind` wie in `Letter`. Um etwas bitten darf nur, auf wen das Fenster hört.
pub fn send_letter(caller: &Caller, window: u32, kind: u64, values: [u64; 2], data: Data) -> Result<Arc<Reply>, Status> {
    let reply = Arc::new(Reply::new());
    let answer = Arc::new(Answer::new(&reply));
    let desktop = DESKTOP.lock();
    let owner = desktop.as_ref().and_then(|d| d.find(window)?.owner.as_ref()).filter(|owner| if kind == nt::window::LETTER_ASKS { owner.obeys(caller) } else { owner.allows(caller) });
    // Ob es ein fremdes ist oder keines, geht niemanden etwas an.
    owner.ok_or(Status::INVALID_HANDLE)?.queue.deliver(Letter { window, values, data, kind, answer })?;
    Ok(reply)
}
/// Ein Programm überlässt es einem Fenster seines schon laufenden, nach vorn zu kommen. Das kostet es sein eigenes
/// Recht dazu, siehe `Desktop::request`. Wer selbst nicht nach vorn dürfte, kann es auch nicht abgeben.
pub fn hand_over(caller: &Caller, id: u32) -> Result<(), Status> {
    with(|desktop| {
        let window = desktop.find(id).filter(|w| w.owner.as_ref().is_some_and(|owner| owner.allows(caller)));
        if !window.ok_or(Status::ACCESS_DENIED)?.has(VISIBLE) || !desktop.may_come_forward(caller.process) {
            return Err(Status::ACCESS_DENIED);
        }
        desktop.restore(id);
        Ok(())
    }).unwrap_or(Err(Status::ACCESS_DENIED))
}
