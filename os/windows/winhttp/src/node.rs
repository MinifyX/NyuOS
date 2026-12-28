// SPDX-License-Identifier: GPL-2.0-or-later
//! Was hinter einem Handle steckt: Sitzung, Ziel oder Anfrage
use crate::{errors::*, request::{Job, State}, sys, line::Line};
use alloc::{collections::{BTreeMap, VecDeque}, string::String, sync::Arc, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use http::{cookies::Jar, head::{Head, Headers}, url::Target};

/// Von der Sitzung über das Ziel bis zur Anfrage vererbt, beim Anlegen
#[derive(Clone)]
pub struct Options {
    pub callback: u64,
    pub filter: u32,
    pub context: u64,
    /// Millisekunden für Namen, Verbinden, Senden, Empfangen, Antwort
    pub times: [i32; 5],
    pub retries: u32,
    pub agent: String,
    pub proxy: Option<Proxy>,
    /// `SECURITY_FLAG_IGNORE_*`
    pub ignore: u32,
    pub protocols: u32,
    /// Zurückgezogene Zertifikate ablehnen, und mit `certain` auch, wenn darüber nichts herauszufinden ist
    pub revocation: bool,
    pub certain: bool,
    /// `WINHTTP_DISABLE_*`
    pub disable: u32,
    pub policy: u32,
    pub redirects: u32,
    pub continues: u32,
    pub longest_head: u32,
    pub drain: u32,
    pub unpack: u32,
    pub logon: u32,
    pub lines: [u32; 2],
    /// Name und Kennwort für den Server und für den Vermittler
    pub users: [(Option<String>, Option<String>); 2],
}
impl Options {
    pub fn new(agent: String, proxy: Option<Proxy>) -> Self {
        Options { callback: 0, filter: 0, context: 0, times: [-1, 60_000, 30_000, 30_000, 90_000], retries: 5, agent, proxy, ignore: 0, protocols: 0, revocation: false, certain: true, disable: 0, policy: 1,
            redirects: 10, continues: 10, longest_head: 1 << 16, drain: 1_024_000, unpack: 0, logon: 0, lines: [u32::MAX; 2], users: Default::default() }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Proxy {
    pub servers: String,
    pub bypass: String,
}
impl Proxy {
    /// Über welchen Rechner es zu diesem Ziel geht. Der eigene PC wird immer direkt angesprochen.
    pub fn pick(&self, target: &Target) -> Option<(String, u16)> {
        let host = &target.host[..];
        if host == "localhost" || host == "::1" || host.starts_with("127.") && zert::is_address(host) {
            return None;
        }
        let split = |c: char| c == ';' || c.is_ascii_whitespace();
        if self.bypass.split(split).filter(|one| !one.is_empty()).any(|one| match one {
            "<local>" => !host.contains(['.', ':']),
            one => fits(&one.rsplit("://").next().unwrap_or(one).to_lowercase(), host),
        }) {
            return None;
        }
        let kind = if target.secure { "https" } else { "http" };
        let mut found = None;
        for one in self.servers.split(split).filter(|one| !one.is_empty()) {
            match one.split_once('=') {
                Some((name, server)) if name.eq_ignore_ascii_case(kind) => {
                    found = Some(server);
                    break;
                }
                Some(_) => {}
                None => found = found.or(Some(one)),
            }
        }
        let server = found?;
        let url = if server.contains("://") { server.into() } else { alloc::format!("http://{server}") };
        Target::read(&url).map(|target| (target.host, target.port))
    }
}
/// Muster mit `*`
fn fits(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((start, rest)) => text.strip_prefix(start).is_some_and(|text| (0..=text.len()).any(|at| text.is_char_boundary(at) && fits(rest, &text[at..]))),
    }
}

/// Wohin eine Verbindung geht und wie streng sie geprüft ist. Nur bei genau demselben lässt sie sich noch einmal verwenden.
#[derive(Clone, PartialEq, Eq)]
pub struct Route {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub proxy: Option<(String, u16)>,
    pub ignore: u32,
    pub protocols: u32,
    /// Wie genau auf zurückgezogene Zertifikate geachtet wurde
    pub revocation: [bool; 2],
}
pub struct Session {
    pub is_async: bool,
    /// Offene Verbindungen ohne Arbeit, seit wann
    pub idle: Mutex<Vec<(Route, Line, u64)>>,
    pub jar: Mutex<Jar>,
}
/// Was ein Programm jederzeit abfragen darf, auch während etwas läuft
pub struct Shown {
    pub target: Target,
    pub line: String,
    pub sent: Headers,
    pub head: Option<Head>,
    pub chain: Vec<Vec<u8>>,
    /// Schlüssellänge in Bits
    pub strength: Option<u32>,
}
pub struct Request {
    /// Fehlt, solange ein Auftrag läuft.
    pub state: Mutex<Option<State>>,
    pub shown: Mutex<Shown>,
    pub cancel: u64,
    pub closed: AtomicBool,
    told: AtomicBool,
    pub jobs: Mutex<VecDeque<(State, Job)>>,
    /// Weckt den Thread, der die Aufträge der Reihe nach erledigt. 0, solange es keinen gibt.
    pub wake: Mutex<u64>,
}
impl Request {
    pub fn new(state: State, shown: Shown) -> Self {
        let cancel = unsafe { sys::CreateEventW(0, 1, 0, core::ptr::null()) };
        Request { state: Mutex::new(Some(state)), shown: Mutex::new(shown), cancel, closed: AtomicBool::new(false), told: AtomicBool::new(false),
            jobs: Mutex::new(VecDeque::new()), wake: Mutex::new(0) }
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        for event in [self.cancel, *self.wake.lock()] {
            if event != 0 {
                unsafe { client::kernel32::CloseHandle(event) };
            }
        }
    }
}
pub enum Kind {
    Session(Session),
    Connect(String, u16),
    Request(Request),
}
pub struct Node {
    pub id: u64,
    pub parent: Option<Arc<Node>>,
    pub options: Mutex<Options>,
    pub kind: Kind,
}

static NODES: Mutex<BTreeMap<u64, Arc<Node>>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU32 = AtomicU32::new(0x10000);

pub fn add(parent: Option<Arc<Node>>, options: Options, kind: Kind) -> Arc<Node> {
    let mut nodes = NODES.lock();
    // Nach vier Milliarden Handles geht es von vorn los, Belegte überspringen.
    let id = loop {
        let id = u64::from(NEXT.fetch_add(8, SeqCst));
        if id != 0 && !nodes.contains_key(&id) {
            break id;
        }
    };
    let node = Arc::new(Node { id, parent, options: Mutex::new(options), kind });
    nodes.insert(id, node.clone());
    node
}
pub fn find(id: u64) -> Result<Arc<Node>, u32> {
    NODES.lock().get(&id).cloned().ok_or(INVALID_HANDLE)
}
pub fn close(id: u64) -> Result<(), u32> {
    let node = NODES.lock().remove(&id).ok_or(INVALID_HANDLE)?;
    let Kind::Request(request) = &node.kind else {
        let id = node.id as nt::Word;
        node.tell(CLOSING, (&raw const id).cast(), size_of::<nt::Word>() as u32);
        return Ok(());
    };
    request.closed.store(true, SeqCst);
    unsafe { sys::SetEvent(request.cancel) };
    // Läuft gerade noch etwas, sagt derjenige es, der es zu Ende bringt. Es muss die letzte Meldung sein.
    let is_idle = {
        let mut state = request.state.lock();
        if let (Some(state), Some(session)) = (state.as_mut(), node.session()) {
            state.leave(session, &node.options.lock());
        }
        state.is_some()
    };
    if is_idle && *request.wake.lock() == 0 {
        node.say_goodbye();
    }
    Ok(())
}
const CLOSING: u32 = 0x800;

impl Node {
    pub fn session(&self) -> Option<&Session> {
        match &self.kind {
            Kind::Session(session) => Some(session),
            _ => self.parent.as_ref()?.session(),
        }
    }
    pub fn request(&self) -> Result<&Request, u32> {
        if let Kind::Request(request) = &self.kind { Ok(request) } else { Err(INCORRECT_HANDLE_TYPE) }
    }
    /// Ruft das Programm zurück. Keine Sperre darf dabei gehalten sein.
    pub fn tell(&self, status: u32, about: *const u8, length: u32) {
        let (callback, filter, context) = {
            let options = self.options.lock();
            (options.callback, options.filter, options.context)
        };
        if callback != 0 && filter & status != 0 {
            unsafe { bridge::call!(callback; unsafe extern "system" fn(u64, u64, u32, *const u8, u32); self.id, context, status, about, length) };
        }
    }
    pub fn tell_number(&self, status: u32, number: u32) {
        self.tell(status, (&raw const number).cast(), 4);
    }
    pub fn tell_text(&self, status: u32, text: &str) {
        let text = sys::wide(text);
        self.tell(status, text.as_ptr().cast(), text.len() as u32);
    }
    /// Die letzte Meldung, genau einmal
    pub fn say_goodbye(&self) {
        if let Kind::Request(request) = &self.kind {
            if !request.told.swap(true, SeqCst) {
                let id = self.id as nt::Word;
                self.tell(CLOSING, (&raw const id).cast(), size_of::<nt::Word>() as u32);
            }
        }
    }
}
