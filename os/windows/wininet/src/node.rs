// SPDX-License-Identifier: GPL-2.0-or-later
//! Handles: Sitzung, Verbindung, Anfrage. Wer eins schließt, schließt alle darunter mit.
use crate::{errors::*, sys, sys::Letters, web::Line};
use alloc::{boxed::Box, collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use http::{head::Headers, url::Target};

#[derive(Clone)]
pub struct Options {
    pub context: u64,
    /// Wen wir zurückrufen, und mit welchem Text
    pub callback: u64,
    pub letters: Letters,
    pub agent: String,
    /// Einstellungen 2 bis 8: Verbinden, Versuche, Pause, Senden, Empfangen, dann beides noch einmal für die Daten
    pub times: [u32; 7],
    pub unpack: u32,
    pub user: Option<String>,
    pub password: Option<String>,
    /// `SECURITY_FLAG_IGNORE_*`
    pub ignore: u32,
}
impl Options {
    pub const fn new() -> Self {
        Options { context: 0, callback: 0, letters: Letters::A, agent: String::new(), times: [60_000, 5, 0, 30_000, 30_000, 30_000, 30_000], unpack: 0, user: None, password: None, ignore: 0 }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    New,
    /// Das Programm schreibt den Inhalt selbst.
    Writing,
    Answered,
}
/// Was wir selbst an den Kopfzeilen gemacht haben
#[derive(Default)]
pub struct Own {
    /// Von uns ergänzt. Beim nächsten Mal gilt dort ein neuer Wert, was das Programm angegeben hat, bleibt.
    pub added: Vec<(&'static str, String)>,
    /// Für eine Umleitung weggelassen, die nächste Anfrage bekommt es zurück.
    pub dropped: Vec<(String, String)>,
    pub is_again: bool,
}
pub struct Request {
    pub method: String,
    pub flags: u32,
    pub start: Target,
    /// So, wie das Programm Pfad und Abfrage angegeben hat
    pub object: String,
    pub headers: Mutex<Headers>,
    pub own: Mutex<Own>,
    /// Gerade nichts melden: Was gelesen wird, war längst da.
    pub quiet: AtomicBool,
    /// Die Raute samt Rest geht nicht mit, steht aber in der Adresse.
    pub fragment: String,
    pub now: Mutex<Target>,
    pub line: Mutex<Option<Arc<Line>>>,
    pub stage: Mutex<Stage>,
    /// Mängel am Zertifikat, `WINHTTP_CALLBACK_STATUS_FLAG_*`
    pub faults: AtomicU32,
}
pub enum Kind {
    Session { inner: u64, is_async: bool, proxy: Option<(String, String)> },
    Connect { host: String, port: u16 },
    Request(Request),
}
pub struct Node {
    pub id: u64,
    pub parent: Option<Arc<Node>>,
    pub options: Mutex<Options>,
    pub kind: Kind,
    pub closed: AtomicBool,
    busy: AtomicU32,
    told: AtomicBool,
}
impl Drop for Node {
    fn drop(&mut self) {
        if let Kind::Session { inner, .. } = self.kind {
            crate::web::close(inner);
        }
    }
}

/// Was ohne Handle eingestellt ist. Neue Sitzungen fangen damit an.
pub static COMMON: Mutex<Options> = Mutex::new(Options::new());
static NODES: Mutex<BTreeMap<u64, Arc<Node>>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU32 = AtomicU32::new(0x00cc_0004);
const CREATED: u32 = 60;
const CLOSING: u32 = 70;
const COMPLETE: u32 = 100;
/// INTERNET_ASYNC_RESULT
#[repr(C)]
struct Outcome(nt::Word, u32);

pub fn add(parent: Option<Arc<Node>>, options: Options, kind: Kind) -> Arc<Node> {
    let node = {
        let mut nodes = NODES.lock();
        // Nach vier Milliarden Handles geht es von vorn los, Belegte überspringen.
        let id = loop {
            let id = u64::from(NEXT.fetch_add(4, SeqCst));
            if id != 0 && !nodes.contains_key(&id) {
                break id;
            }
        };
        let node = Arc::new(Node { id, parent, options: Mutex::new(options), kind, closed: AtomicBool::new(false), busy: AtomicU32::new(0), told: AtomicBool::new(false) });
        nodes.insert(id, node.clone());
        node
    };
    node.tell(CREATED, (&raw const *&Outcome(node.id as nt::Word, 0)).cast(), 8);
    node
}
pub fn find(id: u64) -> Result<Arc<Node>, u32> {
    NODES.lock().get(&id).cloned().ok_or(INVALID_HANDLE)
}
pub fn close(id: u64) -> Result<(), u32> {
    let gone: Vec<Arc<Node>> = {
        let mut nodes = NODES.lock();
        if !nodes.contains_key(&id) {
            return Err(INVALID_HANDLE);
        }
        let below: Vec<u64> = nodes.values().filter(|node| node.is_below(id)).map(|node| node.id).collect();
        // Die Kinder zuerst
        below.iter().rev().filter_map(|id| nodes.remove(id)).collect()
    };
    for node in gone {
        node.closed.store(true, SeqCst);
        if let Kind::Request(request) = &node.kind {
            // Bricht ab, was gerade noch läuft.
            let line = request.line.lock().take();
            line.iter().for_each(|line| line.cancel());
        }
        if node.busy.load(SeqCst) == 0 {
            node.say_goodbye();
        }
    }
    Ok(())
}
type Work = dyn FnOnce() -> Result<u64, u32> + Send;

impl Node {
    fn is_below(&self, id: u64) -> bool {
        self.id == id || self.parent.as_ref().is_some_and(|parent| parent.is_below(id))
    }
    pub fn request(&self) -> Result<&Request, u32> {
        if let Kind::Request(request) = &self.kind { Ok(request) } else { Err(INCORRECT_HANDLE_TYPE) }
    }
    /// Handle der Sitzung bei WinHTTP und ob sie Aufträge im Hintergrund erledigt
    pub fn session(&self) -> (u64, bool) {
        match &self.kind {
            Kind::Session { inner, is_async, .. } => (*inner, *is_async),
            _ => self.parent.as_ref().map_or((0, false), |parent| parent.session()),
        }
    }
    /// Ruft das Programm zurück, aber nur, wenn es sich mit einer Zahl zu erkennen gibt. Keine Sperre darf dabei gehalten sein.
    pub fn tell(&self, status: u32, about: *const u8, length: u32) {
        let (callback, context) = {
            let options = self.options.lock();
            (options.callback, options.context)
        };
        if callback != 0 && context != 0 {
            unsafe { bridge::call!(callback; unsafe extern "system" fn(u64, u64, u32, *const u8, u32); self.id, context, status, about, length) };
        }
    }
    pub fn tell_text(&self, status: u32, text: &str, letters: Letters) {
        let bytes = letters.bytes(text);
        self.tell(status, bytes.as_ptr(), if letters == Letters::A { bytes.len() } else { bytes.len() / 2 - 1 } as u32);
    }
    /// Die letzte Meldung, genau einmal
    fn say_goodbye(&self) {
        if !self.told.swap(true, SeqCst) {
            let id = self.id as nt::Word;
            self.tell(CLOSING, (&raw const id).cast(), size_of::<nt::Word>() as u32);
        }
    }
    /// Ob Aufträge dafür im Hintergrund laufen. Ohne eigene Zahl des Programms nie, denn dann erführe es nicht, wann sie fertig sind.
    pub fn is_async(&self) -> bool {
        self.session().1 && self.options.lock().context != 0
    }
    /// Erledigt etwas gleich oder in einem eigenen Thread. Dann meldet `IO_PENDING` erst einmal nur, dass es läuft.
    pub fn run(self: &Arc<Self>, work: impl FnOnce() -> Result<u64, u32> + Send + 'static) -> Result<u64, u32> {
        self.busy.fetch_add(1, SeqCst);
        if !self.is_async() {
            let result = work();
            self.leave();
            return result;
        }
        let job: Box<(Arc<Node>, Box<Work>)> = Box::new((self.clone(), Box::new(work)));
        let argument = Box::into_raw(job);
        if unsafe { sys::spawn(serve as *const () as u64, argument as u64) } {
            return Err(IO_PENDING);
        }
        drop(unsafe { Box::from_raw(argument) });
        self.leave();
        Err(NOT_ENOUGH_MEMORY)
    }
    fn leave(&self) {
        if self.busy.fetch_sub(1, SeqCst) == 1 && self.closed.load(SeqCst) {
            self.say_goodbye();
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn serve(job: u64) -> u32 {
    let (node, work) = *Box::from_raw(job as *mut (Arc<Node>, Box<Work>));
    let outcome = match work() {
        Ok(value) => Outcome(value as nt::Word, 0),
        Err(error) => Outcome(0, error),
    };
    node.tell(COMPLETE, (&raw const outcome).cast(), size_of::<Outcome>() as u32);
    node.leave();
    0
}
