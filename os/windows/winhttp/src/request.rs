// SPDX-License-Identifier: GPL-2.0-or-later
//! Ablauf einer Anfrage: verbinden, senden, Antwort lesen, umleiten, Rumpf abholen
use crate::{errors::*, line::{Line, News, Patience}, node::*, sys};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use http::{body::Body, head::{Head, Headers}, unpack::Unpack, url::{bracket, Target}};
use secure::State as Withdrawn;
use tls::{Fault, Setup};

const NAME_RESOLVING: u32 = 1;
const NAME_RESOLVED: u32 = 2;
const CONNECTING: u32 = 4;
const CONNECTED: u32 = 8;
const SENDING: u32 = 0x10;
const SENT: u32 = 0x20;
const RECEIVING: u32 = 0x40;
const RECEIVED: u32 = 0x80;
const CLOSING_LINE: u32 = 0x100;
const CLOSED_LINE: u32 = 0x200;
const REDIRECT: u32 = 0x4000;
const INTERMEDIATE: u32 = 0x8000;
const INSECURE: u32 = 0x1_0000;

const NO_COOKIES: u32 = 1;
const NO_REDIRECTS: u32 = 2;
const NO_AUTHENTICATION: u32 = 4;
const NO_KEEPING: u32 = 8;

/// So lange bleibt eine Verbindung ohne Arbeit offen.
const IDLE: u64 = 90_000;
const MOST_IDLE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    New,
    Sent,
    Answered,
    Failed,
}
pub enum Job {
    Send { optional: Vec<u8>, total: u64 },
    Receive,
    Available,
    Read { buffer: u64, length: u32, fill: bool },
    Write { buffer: u64, length: u32 },
}
pub enum Done {
    Sent,
    Received,
    Available(u32),
    Read(u32),
    Written(u32),
}
pub struct State {
    pub stage: Stage,
    pub method: String,
    pub version: String,
    /// Was das Programm selbst angegeben hat
    pub headers: Headers,
    /// Genau diese Zeilen, statt etwas zu ergänzen oder zu ordnen. So will es WinINet.
    pub exact: Option<Headers>,
    pub target: Target,
    line: Option<(Route, Line)>,
    /// Die Verbindung war schon einmal in Gebrauch. Vielleicht hat der Server sie gerade geschlossen.
    reused: bool,
    optional: Vec<u8>,
    total: u64,
    /// So viel muss das Programm noch nachreichen, `None` bei Stücken.
    left: Option<u64>,
    streamed: bool,
    /// Der Vermittler hat abgelehnt, das ist die Antwort.
    refused: Option<Head>,
    /// Name und Kennwort nicht mehr mitschicken, die Umleitung führt zu jemand anderem.
    away: bool,
    keeps: bool,
    body: Body,
    has_body: bool,
    done: bool,
    unpack: Option<Unpack>,
    data: Vec<u8>,
    at: usize,
}
impl State {
    pub fn new(method: String, version: String, headers: Headers, target: Target) -> Self {
        State { stage: Stage::New, method, version, headers, exact: None, target, line: None, reused: false, optional: Vec::new(), total: 0, left: Some(0), streamed: false, refused: None,
            away: false, keeps: false, body: Body::length(0), has_body: false, done: false, unpack: None, data: Vec::new(), at: 0 }
    }
    /// Hebt die Verbindung für die nächste Anfrage auf. Geht das nicht, kommt sie zurück.
    fn park(&mut self, session: &Session, options: &Options) -> Option<Line> {
        let (route, line) = self.line.take()?;
        if !self.keeps || line.ended || !line.input.is_empty() || options.disable & NO_KEEPING != 0 {
            return Some(line);
        }
        let mut idle = session.idle.lock();
        if idle.len() >= MOST_IDLE {
            idle.remove(0);
        }
        idle.push((route, line, sys::ticks()));
        None
    }
    /// Das Programm schließt die Anfrage, ohne alles gelesen zu haben. Ist der Rest schon da, bleibt die Verbindung trotzdem brauchbar.
    pub fn leave(&mut self, session: &Session, options: &Options) {
        let Some((_, line)) = self.line.as_mut().filter(|_| self.stage == Stage::Answered) else { return };
        let used = self.body.feed(&line.input, &mut Vec::new());
        if let Ok(used) = used {
            line.input.drain(..used);
            if self.body.is_done() {
                self.park(session, options);
            }
        }
    }
    /// Holt aus dem, was schon angekommen ist, den Inhalt heraus. Liefert, wie viele Bytes das waren.
    fn feed(&mut self) -> Result<usize, u32> {
        let Some((_, line)) = &mut self.line else { return Ok(0) };
        if line.input.is_empty() {
            return Ok(0);
        }
        // Gepacktes in kleinen Stücken: Daraus kann das Tausendfache werden.
        let count = if self.unpack.is_some() { line.input.len().min(1 << 13) } else { line.input.len() };
        let mut plain = Vec::new();
        let used = self.body.feed(&line.input[..count], if self.unpack.is_some() { &mut plain } else { &mut self.data }).map_err(|_| INVALID_SERVER_RESPONSE)?;
        line.input.drain(..used);
        if let Some(unpack) = &mut self.unpack {
            unpack.feed(&plain, &mut self.data).map_err(|_| INVALID_SERVER_RESPONSE)?;
        }
        Ok(used)
    }
    /// Lassen sich so viele Bytes lesen, ohne auf den Server zu warten? Auch, wenn schon alles da ist.
    pub fn is_ready(&mut self, wanted: usize) -> bool {
        if self.stage != Stage::Answered {
            return false;
        }
        loop {
            if self.done || self.body.is_done() || self.data.len() - self.at >= wanted {
                return true;
            }
            if !matches!(self.feed(), Ok(1..)) {
                return false;
            }
        }
    }
    /// Passt der Auftrag jetzt?
    pub fn takes(&self, job: &Job) -> Result<(), u32> {
        let fine = match job {
            Job::Send { .. } => self.stage == Stage::New,
            Job::Receive => self.stage == Stage::Sent,
            Job::Available | Job::Read { .. } => self.stage == Stage::Answered,
            Job::Write { .. } if self.stage == Stage::Failed => return Err(OPERATION_CANCELLED),
            Job::Write { .. } => self.stage == Stage::Sent,
        };
        if fine { Ok(()) } else { Err(INCORRECT_HANDLE_STATE) }
    }
}
/// Jedes Zeichen ein Byte, wenn es geht, sonst UTF-8
fn bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).ok()).collect::<Option<_>>().unwrap_or_else(|| text.as_bytes().to_vec())
}
fn login(options: &Options, which: usize) -> Option<String> {
    let (Some(name), password) = &options.users[which] else { return None };
    Some(http::head::basic(name, password.as_deref().unwrap_or("")))
}

/// Ein Auftrag zu einer Anfrage, die gerade niemand sonst anfasst
pub struct Work<'a> {
    pub node: &'a Arc<Node>,
    pub request: &'a Request,
    pub session: &'a Session,
    pub options: Options,
    pub state: &'a mut State,
}
impl Work<'_> {
    pub fn run(&mut self, job: &Job) -> Result<Done, u32> {
        let result = match job {
            Job::Send { optional, total } => {
                self.state.optional = optional.clone();
                self.state.total = (*total).max(optional.len() as u64);
                self.transmit(false).map(|()| Done::Sent)
            }
            Job::Receive => self.receive().map(|()| Done::Received),
            Job::Available => self.available().map(Done::Available),
            &Job::Read { buffer, length, fill } => self.read(buffer, length, fill).map(Done::Read),
            &Job::Write { buffer, length } => self.write(buffer, length).map(Done::Written),
        };
        match (&result, job) {
            (Ok(Done::Sent), _) => self.state.stage = Stage::Sent,
            (Ok(Done::Received), _) => self.state.stage = Stage::Answered,
            (Err(_), _) => {
                self.state.line = None;
                self.state.stage = Stage::Failed;
            }
            _ => {}
        }
        result
    }
    fn patience(&self, which: usize) -> Patience {
        // Gemessen: Auch auf die Antwort wartet Windows so lange wie auf Daten, die eigene Grenze dafür ändert nichts. Und Grenzen unter einer
        // halben Sekunde greifen nicht, ein Server darf sich 400 ms Zeit lassen, wenn 100 eingestellt sind.
        let time = self.options.times[which];
        Patience::new(self.request.cancel, if which == 3 && time > 0 { time.max(500) } else { time })
    }
    fn line(&mut self) -> Result<&mut Line, u32> {
        self.state.line.as_mut().map(|line| &mut line.1).ok_or(CONNECTION_ERROR)
    }

    /// Sorgt für eine Verbindung zum Ziel. `fresh`: auf keinen Fall eine gebrauchte
    fn connect(&mut self, fresh: bool) -> Result<(), u32> {
        let target = &self.state.target;
        let route = Route { secure: target.secure, host: target.host.clone(), port: target.port, proxy: self.options.proxy.as_ref().and_then(|proxy| proxy.pick(target)),
            ignore: if target.secure { self.options.ignore } else { 0 }, protocols: if target.secure { self.options.protocols } else { 0 },
            revocation: [self.options.revocation, self.options.certain].map(|wish| wish && target.secure && self.options.revocation) };
        self.state.reused = false;
        while !fresh {
            let found = {
                let mut idle = self.session.idle.lock();
                let now = sys::ticks();
                idle.retain(|one| now - one.2 < IDLE);
                idle.iter().rposition(|one| one.0 == route).map(|at| idle.remove(at))
            };
            let Some((route, mut line, _)) = found else { break };
            if line.is_fresh() {
                self.state.reused = true;
                self.state.line = Some((route, line));
                return Ok(());
            }
        }
        let node = self.node;
        let tell = |news: News| match news {
            News::Resolving(name) => node.tell_text(NAME_RESOLVING, name),
            News::Resolved(name) => node.tell_text(NAME_RESOLVED, name),
            News::Connecting(name) => node.tell_text(CONNECTING, name),
            News::Connected(name) => node.tell_text(CONNECTED, name),
        };
        let (host, port) = route.proxy.as_ref().map_or((&route.host[..], route.port), |proxy| (&proxy.0[..], proxy.1));
        let mut line = Line::open(host, port, self.request.cancel, self.options.times[1], &tell)?;
        if route.secure {
            if route.proxy.is_some() && !self.tunnel(&mut line, &route)? {
                return Ok(());
            }
            self.secure(&mut line, &route.host)?;
        }
        self.state.line = Some((route, line));
        Ok(())
    }
    /// Lässt sich vom Vermittler durchstellen.
    fn tunnel(&mut self, line: &mut Line, route: &Route) -> Result<bool, u32> {
        let goal = format!("{}:{}", bracket(&route.host), route.port);
        let mut headers = Headers::default();
        if !self.options.agent.is_empty() {
            headers.add("User-Agent", &self.options.agent);
        }
        if let Some(login) = login(&self.options, 1) {
            headers.add("Proxy-Authorization", &login);
        }
        line.send(format!("CONNECT {goal} HTTP/1.1\r\nHost: {goal}\r\nProxy-Connection: Keep-Alive\r\n{}\r\n", headers.text("\r\n")).as_bytes(), self.patience(2))?;
        let patience = self.patience(3);
        loop {
            match Head::read(&line.input).map_err(|_| INVALID_SERVER_RESPONSE)? {
                Some((head, _)) if (200..300).contains(&head.code) => return Ok(true),
                Some((head, _)) => {
                    // Was der Vermittler dazu schreibt, darf nicht aussehen, als käme es vom Ziel.
                    self.state.refused = Some(head);
                    return Ok(false);
                }
                None if line.fill(patience)? => {}
                None => return Err(CONNECTION_ERROR),
            }
        }
    }
    fn secure(&mut self, line: &mut Line, host: &str) -> Result<(), u32> {
        let versions = sys::versions(self.options.protocols).ok_or(SECURE_FAILURE)?;
        const FORGIVE: [(u32, &[zert::Fault]); 4] = [(0x100, &[zert::Fault::Unknown, zert::Fault::Forbidden]), (0x200, &[zert::Fault::Purpose]), (0x1000, &[zert::Fault::Name]),
            (0x2000, &[zert::Fault::Expired, zert::Fault::Early])];
        let forgive = FORGIVE.iter().filter(|one| self.options.ignore & one.0 != 0).flat_map(|one| one.1).copied().collect();
        let setup = Setup { random: sys::random, roots: sys::roots(), now: sys::now(), versions, forgive, protocols: alloc::vec![b"http/1.1".to_vec()] };
        let mut result = line.secure(host, setup, self.patience(1));
        // Noch bevor das Programm etwas schickt
        if let (Ok(()), true, Some(tls)) = (&result, self.options.revocation, line.tls()) {
            let state = secure::revoked_server(tls.chain(), host);
            if matches!(state, Withdrawn::Revoked(_)) || self.options.certain && state != Withdrawn::Good {
                result = Err((SECURE_FAILURE, None, Vec::new()));
                self.node.tell_number(INSECURE, if matches!(state, Withdrawn::Revoked(_)) { 4 } else { 1 });
            }
        }
        if let Some(tls) = line.tls() {
            let mut shown = self.request.shown.lock();
            shown.chain = tls.chain().to_vec();
            shown.strength = Some(if tls.details().1.contains("128") { 128 } else { 256 });
        }
        result.map_err(|(error, fault, complaints)| {
            let flags = complaints.iter().fold(0, |flags, fault| flags | match fault {
                zert::Fault::Unknown | zert::Fault::Forbidden => 8,
                zert::Fault::Name => 0x10,
                zert::Fault::Expired | zert::Fault::Early => 0x20,
                zert::Fault::Purpose => 0x40,
                zert::Fault::Broken => 2,
                zert::Fault::Revoked | zert::Fault::Blocked => 4,
            });
            match fault {
                // Da spricht niemand TLS.
                Some(Fault::Protocol | Fault::Cut) => return CANNOT_CONNECT,
                Some(Fault::Certificate(_)) => self.node.tell_number(INSECURE, if flags == 0 { 2 } else { flags }),
                Some(_) => self.node.tell_number(INSECURE, 0x8000_0000),
                None if error == CONNECTION_ERROR => return CANNOT_CONNECT,
                None => {}
            }
            error
        })
    }

    /// Kopf der Anfrage, so wie er hinausgeht
    fn head(&mut self) -> Vec<u8> {
        let (state, options) = (&mut *self.state, &self.options);
        let is_direct = state.target.secure || state.line.as_ref().is_none_or(|line| line.0.proxy.is_none());
        let goal = if is_direct { state.target.path.clone() } else { state.target.url() };
        let line = format!("{} {goal} {}", state.method, state.version);
        let length_in = |headers: &Headers| headers.get("Content-Length").and_then(|value| value.trim().parse::<u64>().ok());
        if let Some(headers) = &state.exact {
            state.left = Some(length_in(headers).unwrap_or(state.total).saturating_sub(state.optional.len() as u64));
            if headers.get("Transfer-Encoding").is_some() {
                state.left = None;
            }
            let text = bytes(&format!("{line}\r\n{}\r\n", headers.text("\r\n")));
            let mut shown = self.request.shown.lock();
            (shown.target, shown.line, shown.sent, shown.head) = (state.target.clone(), line, headers.clone(), None);
            return text;
        }
        let mut headers = state.headers.clone();
        let mut add = |name: &str, value: &str| if headers.get(name).is_none() {
            headers.add(name, value);
        };
        if !options.agent.is_empty() {
            add("User-Agent", &options.agent);
        }
        add(if is_direct { "Connection" } else { "Proxy-Connection" }, if options.disable & NO_KEEPING != 0 { "Close" } else { "Keep-Alive" });
        match options.unpack & 3 {
            0 => {}
            1 => add("Accept-Encoding", "gzip"),
            2 => add("Accept-Encoding", "deflate"),
            _ => add("Accept-Encoding", "gzip, deflate"),
        }
        if options.disable & NO_AUTHENTICATION == 0 && !state.away {
            login(options, 0).into_iter().for_each(|login| add("Authorization", &login));
        }
        if !is_direct {
            login(options, 1).into_iter().for_each(|login| add("Proxy-Authorization", &login));
        }
        // Diese drei stehen bei Windows am Ende.
        let mut last = |name: &str, value: String| headers.0.push((name.into(), value));
        let is_chunked = state.headers.get("Transfer-Encoding").is_some();
        let length = length_in(&state.headers);
        if !is_chunked && length.is_none() && (state.total > 0 || matches!(&state.method[..], "POST" | "PUT")) {
            last("Content-Length", format!("{}", state.total));
        }
        state.left = if is_chunked { None } else { Some(length.unwrap_or(state.total).saturating_sub(state.optional.len() as u64)) };
        if state.headers.get("Host").is_none() {
            last("Host", state.target.authority());
        }
        if options.disable & NO_COOKIES == 0 {
            if let Some(mut cookies) = self.session.jar.lock().give(&state.target, sys::now() as i64) {
                for own in state.headers.all("Cookie").collect::<Vec<_>>().into_iter().rev() {
                    cookies = format!("{own}; {cookies}");
                }
                headers.remove("Cookie");
                headers.0.push(("Cookie".into(), cookies));
            }
        }
        let text = bytes(&format!("{line}\r\n{}\r\n", headers.text("\r\n")));
        let mut shown = self.request.shown.lock();
        (shown.target, shown.line, shown.sent, shown.head) = (state.target.clone(), line, headers, None);
        text
    }
    fn transmit(&mut self, mut fresh: bool) -> Result<(), u32> {
        loop {
            self.connect(fresh)?;
            if self.state.refused.is_some() {
                return Ok(());
            }
            let (mut head, optional) = (self.head(), core::mem::take(&mut self.state.optional));
            // WinINet meldet Kopf und Inhalt als ein Paket.
            let is_joined = self.state.exact.is_some();
            if is_joined {
                head.extend_from_slice(&optional);
            }
            let mut result = Ok(());
            for part in [&head[..], if is_joined { &[] } else { &optional[..] }] {
                if result.is_ok() && !part.is_empty() {
                    let patience = self.patience(2);
                    self.node.tell(SENDING, core::ptr::null(), 0);
                    result = self.line()?.send(part, patience);
                    if result.is_ok() {
                        self.node.tell_number(SENT, part.len() as u32);
                    }
                }
            }
            self.state.optional = optional;
            if result != Err(CONNECTION_ERROR) || !self.state.reused {
                return result;
            }
            fresh = true;
        }
    }
    fn write(&mut self, buffer: u64, length: u32) -> Result<u32, u32> {
        if self.state.left.is_some_and(|left| left < length.into()) {
            return Err(INVALID_PARAMETER);
        }
        self.state.streamed |= length > 0;
        if self.state.refused.is_none() {
            let patience = self.patience(2);
            self.node.tell(SENDING, core::ptr::null(), 0);
            // Das Programm lässt den Speicher in Ruhe, bis wir fertig sind.
            let bytes = if length == 0 { &[] } else { unsafe { core::slice::from_raw_parts(buffer as *const u8, length as usize) } };
            self.line()?.send(bytes, patience)?;
            self.node.tell_number(SENT, length);
        }
        self.state.left = self.state.left.map(|left| left - u64::from(length));
        Ok(length)
    }

    fn receive(&mut self) -> Result<(), u32> {
        if self.state.left.is_some_and(|left| left > 0) {
            return Err(INVALID_SERVER_RESPONSE);
        }
        let mut hops = 0;
        loop {
            let refused = self.state.refused.take();
            let is_refused = refused.is_some();
            let mut head = match refused {
                Some(head) => {
                    self.node.tell(RECEIVING, core::ptr::null(), 0);
                    self.node.tell_number(RECEIVED, 0);
                    head
                }
                None => self.answer()?,
            };
            if !is_refused && self.options.disable & NO_COOKIES == 0 {
                let mut jar = self.session.jar.lock();
                for line in head.headers.all("Set-Cookie") {
                    jar.take(&self.state.target, line, sys::now() as i64);
                }
            }
            self.state.body = if is_refused { Body::length(0) } else { head.body(&self.state.method).map_err(|_| INVALID_SERVER_RESPONSE)? };
            self.state.has_body = !self.state.body.is_done();
            self.state.keeps = head.keeps() && !self.state.body.is_open_end();
            (self.state.done, self.state.at) = (false, 0);
            self.state.data.clear();
            self.state.unpack = None;
            let next = if is_refused { None } else { self.redirect(&head)? };
            if let Some(next) = next {
                hops += 1;
                if hops > self.options.redirects {
                    return Err(REDIRECT_FAILED);
                }
                self.skip();
                self.node.tell_text(REDIRECT, &next.url());
                self.turn(head.code, next)?;
                self.transmit(false)?;
                continue;
            }
            let coding = head.headers.get("Content-Encoding").unwrap_or("").to_ascii_lowercase();
            let is_gzip = matches!(&coding[..], "gzip" | "x-gzip");
            if self.state.has_body && (is_gzip && self.options.unpack & 1 != 0 || coding == "deflate" && self.options.unpack & 2 != 0) {
                self.state.unpack = Some(Unpack::new(is_gzip));
                head.headers.remove("Content-Encoding");
                head.headers.remove("Content-Length");
            }
            self.request.shown.lock().head = Some(head);
            if !self.state.has_body {
                self.release();
            }
            return Ok(());
        }
    }
    /// Kopf der nächsten Antwort, die keine vorläufige ist
    fn answer(&mut self) -> Result<Head, u32> {
        self.node.tell(RECEIVING, core::ptr::null(), 0);
        let (mut patience, longest) = (self.patience(3), self.options.longest_head as usize);
        let (mut early, mut heard) = (0, false);
        loop {
            let line = self.line()?;
            match Head::read(&line.input).map_err(|_| INVALID_SERVER_RESPONSE)? {
                Some((_, used)) if used > longest => return Err(HEADER_SIZE_OVERFLOW),
                Some((head, used)) => {
                    line.input.drain(..used);
                    if head.code >= 200 || head.code == 101 {
                        self.node.tell_number(RECEIVED, used as u32);
                        return Ok(head);
                    }
                    self.node.tell_number(INTERMEDIATE, head.code.into());
                    early += 1;
                    heard = true;
                    if early > self.options.continues {
                        return Err(INVALID_SERVER_RESPONSE);
                    }
                    continue;
                }
                None if line.input.len() > longest => return Err(HEADER_SIZE_OVERFLOW),
                None => {}
            }
            heard |= !line.input.is_empty();
            let error = match line.fill(patience) {
                Ok(true) => continue,
                Ok(false) => INVALID_SERVER_RESPONSE,
                Err(CONNECTION_ERROR) => CONNECTION_ERROR,
                Err(error) => return Err(error),
            };
            // Der Server hatte die gebrauchte Verbindung schon geschlossen und unsere Anfrage nie gesehen.
            if heard || !self.state.reused || self.state.streamed {
                return Err(error);
            }
            self.state.line = None;
            self.transmit(true)?;
            patience = self.patience(3);
        }
    }
    /// Wohin es weitergeht, wenn dem Hinweis des Servers zu folgen ist
    fn redirect(&self, head: &Head) -> Result<Option<Target>, u32> {
        const NEVER: u32 = 0;
        const ALWAYS: u32 = 2;
        if !matches!(head.code, 300..=303 | 307 | 308) || self.options.policy == NEVER || self.options.disable & NO_REDIRECTS != 0 {
            return Ok(None);
        }
        let Some(location) = head.headers.get("Location") else { return Ok(None) };
        // Im Kopf steht jedes Zeichen für ein Byte.
        let raw: Vec<u8> = location.chars().map(|c| c as u8).collect();
        let next = self.state.target.follow(&String::from_utf8_lossy(&raw)).ok_or(REDIRECT_FAILED)?;
        Ok(Some(next).filter(|next| next.secure || !self.state.target.secure || self.options.policy == ALWAYS))
    }
    /// Stellt die Anfrage auf das neue Ziel um.
    fn turn(&mut self, code: u16, next: Target) -> Result<(), u32> {
        let state = &mut *self.state;
        let drops = match code {
            303 => state.method != "HEAD",
            300..=302 => state.method == "POST",
            _ => false,
        };
        if drops {
            state.method = "GET".into();
            (state.optional, state.total, state.streamed) = (Vec::new(), 0, false);
            ["Content-Length", "Content-Type", "Transfer-Encoding"].iter().for_each(|name| { state.headers.remove(name); });
        } else if state.streamed {
            return Err(RESEND_REQUEST);
        }
        if (next.secure, &next.host, next.port) != (state.target.secure, &state.target.host, state.target.port) {
            // Windows schickt selbst gesetzte Anmeldedaten auch an den neuen Server. Das machen wir nicht nach.
            ["Authorization", "Cookie", "Host"].iter().for_each(|name| { state.headers.remove(name); });
            state.away = true;
        }
        state.target = next;
        Ok(())
    }
    /// Überliest den Rumpf einer Umleitung, wenn er klein ist. Sonst ist eine neue Verbindung schneller.
    fn skip(&mut self) {
        let mut count = 0;
        while self.state.keeps && self.more() == Ok(true) {
            count += self.state.data.len() - self.state.at;
            self.state.at = self.state.data.len();
            if count > (self.options.drain as usize).min(1 << 16) {
                break;
            }
        }
        self.state.line = None;
    }
    /// Die Antwort ist zu Ende. Die Verbindung kann für die nächste Anfrage offen bleiben.
    fn release(&mut self) {
        self.state.done = true;
        let Some(line) = self.state.park(self.session, &self.options) else { return };
        if self.state.body.is_open_end() {
            self.node.tell(CLOSING_LINE, core::ptr::null(), 0);
            drop(line);
            self.node.tell(CLOSED_LINE, core::ptr::null(), 0);
        }
    }
    /// Sorgt dafür, dass in `data` etwas liegt. `false`: Es kommt nichts mehr.
    fn more(&mut self) -> Result<bool, u32> {
        loop {
            if self.state.data.len() > self.state.at {
                return Ok(true);
            }
            if self.state.done || self.state.line.is_none() {
                return Ok(false);
            }
            self.state.at = 0;
            self.state.data.clear();
            let patience = self.patience(3);
            self.state.feed()?;
            let state = &mut *self.state;
            let Some((_, line)) = &mut state.line else { return Ok(false) };
            if state.body.is_done() {
                self.release();
            } else if state.data.is_empty() && line.input.is_empty() {
                if !line.fill(patience)? {
                    // Zu kurz gilt bei Windows nicht als Fehler. Wer es wissen will, vergleicht mit Content-Length.
                    self.release();
                }
            }
        }
    }
    fn available(&mut self) -> Result<u32, u32> {
        self.more()?;
        Ok((self.state.data.len() - self.state.at) as u32)
    }
    fn read(&mut self, buffer: u64, length: u32, fill: bool) -> Result<u32, u32> {
        let tells = self.state.has_body && !self.session.is_async;
        if tells {
            self.node.tell(RECEIVING, core::ptr::null(), 0);
        }
        let mut count = 0;
        while count < length as usize && (fill || count == 0) && self.more()? {
            let state = &mut *self.state;
            let part = (length as usize - count).min(state.data.len() - state.at);
            unsafe { core::ptr::copy_nonoverlapping(state.data[state.at..].as_ptr(), (buffer as *mut u8).add(count), part) };
            (state.at, count) = (state.at + part, count + part);
        }
        if tells {
            self.node.tell_number(RECEIVED, count as u32);
        }
        Ok(count as u32)
    }
}
