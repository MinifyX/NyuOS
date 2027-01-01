// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufträge an Anschlüsse, die der Kernel zu Ende bringt, während das Programm weiterläuft (überlappte Ein- und Ausgabe).
//!
//! Ein Auftrag wartet an seinem Anschluss, bis der Paketstapel etwas für ihn hat. Dann wird er zu einem `Job`. Den Speicher
//! des Programms fasst erst an, wer die Jobs abarbeitet: der Aufrufer selbst oder der Thread „Aufträge“, nie unter `NET`.
//! Reihenfolge der Sperren: `DELIVER`, dann `NET` oder der Speicher eines Prozesses, diese beiden nie zusammen.
use super::*;
use super::afd::Poll;
use crate::{delivery::{admits, copy, load, pieces, space, Binding, Delivery, Target, MOST_PER_PLACE, PIECE}, fat, object::{Completion, Slot}};
use alloc::collections::VecDeque;

/// Liegen so viele Ergebnisse bereit, müssen die erst weg. So sammelt sich im Kernel nichts an.
const MOST_READY: usize = 64;

/// Wer Ergebnisse zustellt. So kommen sie in der richtigen Reihenfolge an, und wer die Sperre einmal hatte, weiß:
/// Was vorher fertig war, steht jetzt im Speicher.
static DELIVER: Mutex<()> = Mutex::new(());
static JOBS: Event = Event::new(false);

/// Worüber das Programm einen Auftrag gestellt hat. Geht das zu, endet auch der Auftrag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Nach dem Annehmen wartet er am neuen Anschluss weiter, gehört aber noch zum alten.
    Socket(Id),
    /// Siehe `afd`
    Device(u64),
}
pub struct Request {
    serial: u64,
    pub origin: Origin,
    to: Delivery,
    buffers: Vec<SocketBuffer>,
    from: u64,
    from_length: u64,
    local: u64,
    /// Adressen als SOCKADDR_IN6
    six: bool,
    cut: u64,
    work: Work,
}
impl Request {
    pub fn new(origin: Origin, to: Delivery, buffers: Vec<SocketBuffer>, work: Work) -> Box<Self> {
        Box::new(Request { serial: 0, origin, to, buffers, from: 0, from_length: 0, local: 0, six: false, cut: 0, work })
    }
    /// So viel ist schon geschafft, falls er jetzt endet.
    fn done(&self) -> u64 {
        match &self.work {
            Work::Send(out) => out.sent(),
            Work::Gather(gathered) => gathered.got,
            _ => 0,
        }
    }
}
pub enum Work {
    Receive { keep: bool },
    /// Empfangen, bis alle Puffer voll sind
    Gather(Gathered),
    Send(Outgoing),
    /// Danach wird gesendet.
    Connect(Outgoing),
    /// Danach wird empfangen, wenn es Puffer gibt.
    Accept(Id),
    /// Mit `true` ist der Anschluss danach wieder frei.
    Shut(bool),
    Poll(Poll),
}
#[derive(Default)]
pub struct Gathered {
    got: u64,
    total: u64,
    /// Das letzte Stück ist noch nicht im Programm angekommen.
    storing: bool,
}
/// Ein Stück einer Datei, das zwischen dem ersten und dem zweiten Puffer hinausgeht
#[derive(Clone)]
pub struct Part {
    pub file: Arc<fat::File>,
    pub start: u64,
    pub length: u64,
}
/// Höchstens `length` Bytes ab `skip`. An der Grenze zur Datei können es weniger sein.
fn load_piece(process: &Process, buffers: &[SocketBuffer], part: Option<&Part>, skip: u64, length: usize) -> Result<Vec<u8>, Status> {
    let Some(part) = part else { return load(process, buffers, skip, length) };
    let (head, tail) = buffers.split_at(1);
    let before = u64::from(head[0].length);
    let least = |left: u64| left.min(length as u64) as usize;
    if skip < before {
        return load(process, head, skip, least(before - skip));
    }
    let skip = skip - before;
    if skip >= part.length {
        return load(process, tail, skip - part.length, length);
    }
    let mut bytes = space(least(part.length - skip))?;
    let mut at = 0;
    part.file.read(part.start.saturating_add(skip), bytes.len() as u64, |piece| {
        bytes[at..at + piece.len()].copy_from_slice(piece);
        at += piece.len();
        Ok(())
    })?;
    // Inzwischen kürzer geworden. Weniger zu schicken als versprochen, fiele sonst niemandem auf.
    if at < bytes.len() { Err(Status::END_OF_FILE) } else { Ok(bytes) }
}
#[derive(Default)]
pub struct Outgoing {
    /// Aus dem Programm geholt, und wie viel davon schon unterwegs ist
    data: Vec<u8>,
    at: usize,
    /// Wie viel insgesamt schon geholt wurde
    loaded: u64,
    total: u64,
    loading: bool,
    part: Option<Part>,
    /// Danach trennen. `true` heißt wie bei `Shut`.
    leave: Option<bool>,
}
impl Outgoing {
    fn sent(&self) -> u64 {
        self.loaded - (self.data.len() - self.at) as u64
    }
}
pub enum Job {
    Finish(Box<Request>, Outcome),
    /// Das nächste Stück einer großen Sendung holen
    Load { on: Id, serial: u64, process: Arc<Process>, buffers: Vec<SocketBuffer>, part: Option<Part>, skip: u64, length: usize },
    /// Ein Stück eines Auftrags ablegen, der noch mehr will
    Store { on: Id, serial: u64, process: Arc<Process>, buffers: Vec<SocketBuffer>, skip: u64, data: Vec<u8> },
}
#[derive(Default)]
pub struct Outcome {
    pub status: Status,
    pub count: u64,
    pub data: Vec<u8>,
    /// Ab hier in den Puffern
    pub skip: u64,
    pub from: Option<Address>,
    pub local: Option<Address>,
    /// Der Aufrufer erfährt es selbst.
    pub immediate: bool,
}
#[derive(Default)]
pub struct Requests {
    serial: u64,
    /// Offene Aufträge je Prozess, auch die in `jobs`
    counts: BTreeMap<u32, usize>,
    total: usize,
    jobs: VecDeque<Job>,
    /// Es ginge weiter, aber erst muss etwas zugestellt werden.
    held: bool,
    /// Dann läuft die nächste Abfrage ab, in Millisekunden.
    pub wake: u64,
}
/// Was an einem Anschluss wartet
#[derive(Default)]
pub struct Waiting {
    receives: VecDeque<Box<Request>>,
    sends: VecDeque<Box<Request>>,
    polls: VecDeque<Box<Request>>,
    binding: Binding,
    /// Sobald alles gesendet ist, wird das Senden beendet.
    pub shut: bool,
}
impl Waiting {
    pub fn receiving(&self) -> bool {
        !self.receives.is_empty()
    }
    pub fn sending(&self) -> bool {
        !self.sends.is_empty()
    }
    fn is_idle(&self) -> bool {
        !self.receiving() && !self.sending() && !self.shut && self.polls.is_empty()
    }
}

impl Net {
    /// Bringt voran, was gerade geht. `true`, wenn sich am Paketstapel etwas geändert hat.
    pub fn serve(&mut self) -> bool {
        let mut progress = false;
        let mut from = None;
        self.requests.wake = u64::MAX;
        // Annehmen gibt anderen Anschlüssen Arbeit, deshalb keine feste Liste.
        while let Some(id) = self.sockets.range((from.map_or(core::ops::Bound::Unbounded, core::ops::Bound::Excluded), core::ops::Bound::Unbounded))
            .find(|(_, entry)| !entry.waiting.is_idle()).map(|(&id, _)| id) {
            while self.serve_receive(id) {
                progress = true;
            }
            while self.serve_send(id) {
                progress = true;
            }
            self.serve_polls(id);
            from = Some(id);
        }
        if !self.requests.jobs.is_empty() {
            JOBS.set();
        }
        progress
    }
    fn is_full(&mut self) -> bool {
        let full = self.requests.jobs.len() >= MOST_READY;
        self.requests.held |= full;
        full
    }
    fn waiting(&mut self, id: Id) -> Option<&mut Waiting> {
        self.sockets.get_mut(&id).map(|entry| &mut entry.waiting)
    }
    fn serve_polls(&mut self, id: Id) {
        let count = self.waiting(id).map_or(0, |waiting| waiting.polls.len());
        for _ in 0..count {
            if self.is_full() {
                return;
            }
            let (Ok(state), Ok(error)) = (self.stack.state(id), self.stack.error(id)) else { return };
            let Some(request) = self.waiting(id).and_then(|waiting| waiting.polls.pop_front()) else { return };
            let Work::Poll(poll) = &request.work else { continue };
            match poll.look(state, error) {
                Some(outcome) => self.requests.jobs.push_back(Job::Finish(request, outcome)),
                None => {
                    self.requests.wake = self.requests.wake.min(poll.deadline());
                    if let Some(waiting) = self.waiting(id) {
                        waiting.polls.push_back(request);
                    }
                }
            }
        }
    }
    /// Beendet Abfragen an diesem Anschluss, für die `which` zutrifft.
    fn end_polls(&mut self, id: Id, which: impl Fn(&Poll) -> Option<Outcome>) {
        let Some(entry) = self.sockets.get_mut(&id) else { return };
        for _ in 0..entry.waiting.polls.len() {
            let Some(request) = entry.waiting.polls.pop_front() else { break };
            match if let Work::Poll(poll) = &request.work { which(poll) } else { None } {
                Some(outcome) => self.requests.jobs.push_back(Job::Finish(request, outcome)),
                None => entry.waiting.polls.push_back(request),
            }
        }
        if !self.requests.jobs.is_empty() {
            JOBS.set();
        }
    }
    fn serve_receive(&mut self, id: Id) -> bool {
        let Some(mut request) = self.waiting(id).and_then(|waiting| waiting.receives.pop_front()) else { return false };
        let full = self.is_full();
        let mut progress = false;
        let result = match request.work {
            _ if full => None,
            Work::Gather(_) => {
                let result = self.gather(id, &mut request);
                progress = result.is_ok();
                result.err().flatten()
            }
            Work::Accept(target) => match self.stack.accept_into(id, target) {
                Err(Error::WouldBlock) => None,
                // Den Anschluss gibt es nicht mehr, oder das Programm benutzt ihn inzwischen selbst.
                Err(_) => Some(Outcome { status: Status::CANCELLED, ..Outcome::default() }),
                Ok(from) => {
                    let local = self.stack.local(target).ok();
                    return self.accepted(request, target, from, local);
                }
            },
            Work::Receive { keep } => self.receive_for(id, &request.buffers, keep),
            _ => Some(Outcome { status: Status::INVALID_PARAMETER, ..Outcome::default() }),
        };
        match (result, self.waiting(id)) {
            (Some(outcome), _) => {
                self.requests.jobs.push_back(Job::Finish(request, outcome));
                true
            }
            (None, Some(waiting)) => {
                waiting.receives.push_front(request);
                progress
            }
            (None, None) => false,
        }
    }
    /// Eine Verbindung ist da. Will das Programm auch gleich die ersten Daten, wartet der Auftrag am neuen Anschluss weiter.
    fn accepted(&mut self, mut request: Box<Request>, target: Id, from: Address, local: Option<Address>) -> bool {
        let outcome = Outcome { from: Some(from), local, ..Outcome::default() };
        match self.waiting(target) {
            Some(waiting) if request.buffers.iter().any(|buffer| buffer.length > 0) => {
                request.work = Work::Receive { keep: false };
                waiting.receives.push_back(request);
            }
            _ => self.requests.jobs.push_back(Job::Finish(request, outcome)),
        }
        true
    }
    /// `Ok`: ein Stück ist unterwegs ins Programm. `Err(None)`: Es geht gerade nicht weiter.
    fn gather(&mut self, id: Id, request: &mut Request) -> Result<(), Option<Outcome>> {
        let count = request.done();
        let end = |status| Err(Some(Outcome { status, count, ..Outcome::default() }));
        let Work::Gather(gathered) = &mut request.work else { return Err(None) };
        if gathered.storing {
            return Err(None);
        }
        let left = gathered.total - gathered.got;
        let length = left.min(self.stack.available(id).unwrap_or(0) as u64).min(PIECE as u64) as usize;
        let mut data = match space(length) {
            Ok(data) => data,
            Err(status) => return end(status),
        };
        if length == 0 {
            return match self.stack.receive(id, &mut [0], true) {
                Err(Error::WouldBlock) => Err(None),
                Err(error) => end(status(error)),
                Ok(_) => end(Status::SUCCESS), // Mehr kommt nicht.
            };
        }
        let last = length as u64 == left;
        // Vor dem Abholen, sonst wäre es verloren.
        let buffers = match if last { Ok(Vec::new()) } else { copy(&request.buffers) } {
            Ok(buffers) => buffers,
            Err(status) => return end(status),
        };
        if let Err(error) = self.stack.receive(id, &mut data, false) {
            return end(status(error));
        }
        if last {
            return Err(Some(Outcome { status: Status::SUCCESS, count: gathered.total, data, skip: gathered.got, ..Outcome::default() }));
        }
        self.requests.jobs.push_back(Job::Store { on: id, serial: request.serial, process: request.to.process.clone(), buffers,
            skip: gathered.got, data });
        gathered.got += length as u64;
        gathered.storing = true;
        Ok(())
    }
    fn receive_for(&mut self, id: Id, buffers: &[SocketBuffer], keep: bool) -> Option<Outcome> {
        let fail = |status| Some(Outcome { status, ..Outcome::default() });
        let room = buffers.iter().map(|buffer| u64::from(buffer.length)).sum::<u64>().min(PIECE as u64) as usize;
        let available = self.stack.available(id).unwrap_or(0);
        let stream = self.stack.is_stream_id(id);
        let mut data = match space(room.min(available)) {
            Ok(data) => data,
            Err(status) => return fail(status),
        };
        // Ohne Platz will das Programm bei einer Verbindung nur wissen, wann etwas da ist.
        let result = if stream && available > 0 && room == 0 {
            self.stack.peer(id).map(|from| (0, from))
        } else if data.is_empty() {
            self.stack.receive(id, &mut [0], keep || stream)
        } else {
            self.stack.receive(id, &mut data, keep)
        };
        let local = self.stack.local(id).ok();
        match result {
            Err(Error::WouldBlock) => None,
            Err(error) => fail(status(error)),
            Ok((count, from)) => Some(Outcome {
                status: if count > room { Status::BUFFER_OVERFLOW } else { Status::SUCCESS },
                count: count.min(room) as u64, data, from: Some(from), local, ..Outcome::default() }),
        }
    }
    fn serve_send(&mut self, id: Id) -> bool {
        if self.is_full() {
            return false;
        }
        let Some(waiting) = self.waiting(id) else { return false };
        let Some(mut request) = waiting.sends.pop_front() else {
            if core::mem::take(&mut waiting.shut) {
                let _ = self.stack.shut(id, false, true);
                return true;
            }
            return false;
        };
        let mut progress = false;
        let result = loop {
            match &mut request.work {
                Work::Connect(out) => match self.stack.state(id) {
                    Ok(state) if state & (CONNECTED | FAILED) == CONNECTED => {
                        request.work = Work::Send(core::mem::take(out));
                        progress = true;
                    }
                    Ok(state) if state & FAILED == 0 => break None,
                    _ => {
                        let error = self.stack.error(id).ok().flatten().unwrap_or(Error::Reset);
                        break Some(status(error));
                    }
                },
                Work::Send(out) if out.at < out.data.len() => match self.stack.send(id, &out.data[out.at..], now()) {
                    Ok(count) => {
                        out.at += count;
                        progress |= count > 0;
                        if count == 0 {
                            break None;
                        }
                    }
                    Err(Error::WouldBlock) => break None,
                    Err(error) => break Some(status(error)),
                },
                Work::Send(out) if out.loaded < out.total => {
                    if !out.loading {
                        let Ok(buffers) = copy(&request.buffers) else { break Some(Status::NO_MEMORY) };
                        out.loading = true;
                        let length = (out.total - out.loaded).min(PIECE as u64) as usize;
                        self.requests.jobs.push_back(Job::Load { on: id, serial: request.serial, process: request.to.process.clone(), buffers,
                            part: out.part.clone(), skip: out.loaded, length });
                    }
                    break None;
                }
                // Auch eine leere Sendung klappt nur, solange gesendet werden darf.
                Work::Send(out) if out.total == 0 && self.stack.state(id).is_ok_and(|state| state & FAILED != 0) => break Some(Status::CONNECTION_RESET),
                Work::Send(out) => {
                    if let Some(reuse) = out.leave {
                        // Alles ist geschickt. Hat die Gegenseite inzwischen getrennt, ist auch das recht.
                        let _ = self.leave(id, reuse);
                    }
                    break Some(Status::SUCCESS);
                }
                &mut Work::Shut(reuse) => {
                    break Some(self.leave(id, reuse).map_or_else(status, |()| Status::SUCCESS));
                }
                _ => break Some(Status::INVALID_PARAMETER),
            }
        };
        match (result, self.waiting(id)) {
            (Some(status), _) => {
                let count = request.done();
                self.requests.jobs.push_back(Job::Finish(request, Outcome { status, count, ..Outcome::default() }));
                true
            }
            (None, Some(waiting)) => {
                waiting.sends.push_front(request);
                progress
            }
            (None, None) => progress,
        }
    }
    /// Schaltet beide Richtungen ab. Mit `reuse` ist der Anschluss danach wie neu, mit seinem Port, wenn er sich selbst
    /// verbunden hat.
    fn leave(&mut self, id: Id, reuse: bool) -> Result<(), Error> {
        if !reuse {
            return self.stack.shut(id, true, true);
        }
        let connects = self.sockets.get(&id).is_some_and(|entry| entry.connects);
        self.stack.renew(id, connects, now())?;
        if let Some(entry) = self.sockets.get_mut(&id) {
            entry.connects = false;
        }
        Ok(())
    }
    /// Bricht alle Aufträge ab, für die `which` zutrifft. Liefert, wie viele es waren.
    pub fn cancel(&mut self, mut which: impl FnMut(Id, &Request) -> bool) -> usize {
        if self.requests.total == 0 {
            return 0;
        }
        let before = self.requests.jobs.len();
        for (&id, entry) in &mut self.sockets {
            for queue in [&mut entry.waiting.receives, &mut entry.waiting.sends, &mut entry.waiting.polls] {
                for _ in 0..queue.len() {
                    let Some(request) = queue.pop_front() else { break };
                    if which(id, &request) {
                        let count = request.done();
                        self.requests.jobs.push_back(Job::Finish(request, Outcome { status: Status::CANCELLED, count, ..Outcome::default() }));
                    } else {
                        queue.push_back(request);
                    }
                }
            }
        }
        if self.requests.jobs.len() > before {
            JOBS.set();
        }
        self.requests.jobs.len() - before
    }
    /// Der Anschluss geht zu.
    pub fn cancel_socket(&mut self, id: Id) {
        self.end_polls(id, |poll| Some(poll.closed()));
        self.cancel(|on, request| on == id || request.origin == Origin::Socket(id));
    }
    fn pop(&mut self) -> Option<Job> {
        let job = self.requests.jobs.pop_front()?;
        if let Job::Finish(request, _) = &job {
            self.requests.total -= 1;
            let id = request.to.process.id;
            if let Some(count) = self.requests.counts.get_mut(&id) {
                *count -= 1;
                if *count == 0 {
                    self.requests.counts.remove(&id);
                }
            }
        }
        Some(job)
    }
}

/// Der Thread, der alles zustellt, was kein Aufrufer selbst mitnimmt
pub fn init() -> bool {
    scheduler::spawn("Aufträge", INTERACTIVE, || loop {
        JOBS.wait(u64::MAX);
        drain();
    }).is_some()
}

/// Stellt zu, was gerade fertig ist. Was dabei neu dazukommt, übernimmt der Thread.
fn drain() {
    let _deliver = DELIVER.lock();
    let Ok(count) = with(|net| net.requests.jobs.len()) else { return };
    for _ in 0..count {
        let Ok(Some(job)) = with(Net::pop) else { break };
        match job {
            Job::Finish(request, outcome) => finish(*request, outcome),
            Job::Load { on, serial, process, buffers, part, skip, length } => {
                let loaded = load_piece(&process, &buffers, part.as_ref(), skip, length);
                let _ = with(|net| net.loaded(on, serial, loaded));
            }
            Job::Store { on, serial, process, buffers, skip, data } => {
                let stored = process.space.lock().as_mut().ok_or(Status::PROCESS_IS_TERMINATING)
                    .and_then(|space| pieces(&buffers, skip, data.len(), |address, range| space.put(address, &data[range])));
                let _ = with(|net| net.stored(on, serial, stored));
            }
        }
    }
    let _ = with(|net| {
        if net.requests.jobs.len() < MOST_READY && core::mem::take(&mut net.requests.held) {
            net.push();
        }
        if !net.requests.jobs.is_empty() {
            JOBS.set();
        }
    });
}
impl Net {
    fn stored(&mut self, on: Id, serial: u64, stored: Result<(), Status>) {
        let Some(waiting) = self.waiting(on) else { return };
        let Some(at) = waiting.receives.iter().position(|request| request.serial == serial) else { return };
        match stored {
            Ok(()) => if let Work::Gather(gathered) = &mut waiting.receives[at].work {
                gathered.storing = false;
            },
            Err(status) => if let Some(request) = waiting.receives.remove(at) {
                self.requests.jobs.push_back(Job::Finish(request, Outcome { status, ..Outcome::default() }));
            },
        }
        self.push();
    }
    fn loaded(&mut self, on: Id, serial: u64, loaded: Result<Vec<u8>, Status>) {
        // Inzwischen abgebrochen: Dann ist er nicht mehr da.
        let Some(waiting) = self.waiting(on) else { return };
        let Some(at) = waiting.sends.iter().position(|request| request.serial == serial) else { return };
        match loaded {
            Ok(data) => if let Work::Send(out) = &mut waiting.sends[at].work {
                out.loaded += data.len() as u64;
                (out.data, out.at, out.loading) = (data, 0, false);
            },
            Err(status) => if let Some(request) = waiting.sends.remove(at) {
                self.requests.jobs.push_back(Job::Finish(request, Outcome { status, ..Outcome::default() }));
            },
        }
        self.push();
    }
}
fn finish(request: Request, outcome: Outcome) {
    let Outcome { status, count, data, skip, from, local, immediate } = outcome;
    request.to.finish(status, count, immediate, |space| {
        pieces(&request.buffers, skip, data.len(), |address, range| space.put(address, &data[range]))?;
        for (target, address) in [(request.from, from), (request.local, local)] {
            if let (1.., Some(address)) = (target, address) {
                space.put(target, &socket_name(address, request.six)[..name_size(request.six)])?;
            }
        }
        if request.from_length != 0 && from.is_some() {
            space.put(request.from_length, &(name_size(request.six) as u32).to_le_bytes())?;
        }
        if request.cut != 0 && status.0 >> 30 != 3 {
            space.put(request.cut, &if status == Status::BUFFER_OVERFLOW { CUT } else { 0 }.to_le_bytes())?;
        }
        Ok(())
    });
}
/// SOCKADDR_IN oder SOCKADDR_IN6, je nach Anschluss
fn name_size(six: bool) -> usize {
    if six { 28 } else { 16 }
}
fn socket_name(address: Address, six: bool) -> [u8; 28] {
    let mut name = [0; 28];
    name[0] = if six { 23 } else { 2 };
    name[2..4].copy_from_slice(&address.port.to_be_bytes());
    if six {
        name[8..24].copy_from_slice(&address.ip.to_be_bytes());
        // Zu welcher Karte sie gehört, hier immer zur einzigen
        name[24] = if netz::wire::is_link(address.ip) { NETWORK_CARD as u8 } else { 0 };
    } else {
        name[4..8].copy_from_slice(&(address.ip as u32).to_be_bytes());
    }
    name
}

/// Was das Programm will, schon aus seinem Speicher geholt
pub struct Order {
    pub request: SocketRequest,
    pub buffers: Vec<SocketBuffer>,
    /// Aus dem OVERLAPPED. `quiet`: nichts an den Port des Anschlusses
    pub event: Option<Arc<Event>>,
    pub quiet: bool,
    /// What the port is told, mostly the address of the OVERLAPPED
    pub context: u64,
    /// Eigener Port nur für diesen Auftrag
    pub port: Option<Arc<Completion>>,
    pub target: Option<Arc<Socket>>,
    /// Bei REQUEST_TRANSMIT
    pub part: Option<Part>,
}
impl Socket {
    /// `PENDING` oder gleich das Ergebnis und wie viele Bytes
    pub fn start(&self, caller: &Arc<Process>, thread: u32, order: Order) -> Result<(Status, u32), Status> {
        let Order { request, buffers, event, quiet, port, target, part, .. } = order;
        let (kind, flags) = (request.kind, request.flags);
        let six = with(|net| net.stack.family(self.id).map_err(status))?? != netz::Family::Four;
        let total: u64 = buffers.iter().map(|buffer| u64::from(buffer.length)).sum::<u64>().saturating_add(part.as_ref().map_or(0, |part| part.length));
        let allowed = match kind {
            REQUEST_RECEIVE if self.stream && flags & REQUEST_KEEP == 0 => REQUEST_ALL,
            REQUEST_RECEIVE => REQUEST_KEEP,
            REQUEST_TRANSMIT if flags & REQUEST_LEAVE != 0 => REQUEST_LEAVE | REQUEST_REUSE,
            REQUEST_SHUT => REQUEST_REUSE,
            _ => 0,
        };
        let transmits = kind == REQUEST_TRANSMIT;
        if total > u32::MAX.into() || flags & !allowed != 0 || transmits && (!self.stream || buffers.len() != 2) {
            return Err(Status::INVALID_PARAMETER);
        }
        // Zeigt etwas ins Leere, soll es das Programm sofort erfahren.
        {
            let mut space = caller.space.lock();
            let space = space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
            space.check(request.overlapped, 16)?;
            if kind == REQUEST_RECEIVE || kind == REQUEST_ACCEPT {
                pieces(&buffers, 0, total.min(PIECE as u64) as usize, |address, range| space.check(address, range.len() as u64))?;
            }
            let name = name_size(six) as u64;
            for (address, length) in [(request.from, name), (request.local, name), (request.from_length, 4), (request.cut, 4)] {
                if address != 0 {
                    space.check(address, length)?;
                }
            }
        }
        let to = if request.address.port == 0 { None } else { Some(from_program(request.address)?) };
        self.contained(caller, to, kind == REQUEST_ACCEPT)?;
        let (port, lasting, skip) = match port {
            Some(port) => (Some((Slot::new(port)?, request.key)), false, false),
            None => self.port()?.slot(quiet)?,
        };
        let first = if matches!(kind, REQUEST_SEND | REQUEST_CONNECT | REQUEST_TRANSMIT) {
            if kind == REQUEST_SEND && !self.stream && total > PIECE as u64 {
                return Err(Status::INVALID_BUFFER_SIZE);
            }
            load_piece(caller, &buffers, part.as_ref(), 0, total.min(PIECE as u64) as usize)?
        } else {
            Vec::new()
        };
        let mut out = Outgoing { loaded: first.len() as u64, data: first, at: 0, total, loading: false, part,
            leave: (transmits && flags & REQUEST_LEAVE != 0).then_some(flags & REQUEST_REUSE != 0) };
        // Ein UDP-Paket geht sofort hinaus oder gar nicht, eine Verbindung beginnt sofort. Nur dafür muss der Benutzer gefragt werden.
        let mut ready = None;
        match kind {
            REQUEST_SEND if !self.stream => {
                self.send_or_hold(caller, &out.data, to, true)?;
                ready = Some(Outcome { count: total, ..Outcome::default() });
            }
            REQUEST_CONNECT => {
                let to = to.ok_or(Status::INVALID_PARAMETER)?;
                let id = self.id;
                let mut asks = false;
                self.asking(caller, |net| {
                    if !self.stream || net.stack.local(id)?.port == 0 {
                        return Err(Error::Invalid);
                    }
                    asks = self.connect(net, caller, to)?;
                    Ok(())
                })?;
                if asks {
                    firewall::seek(caller);
                }
            }
            _ => {}
        }
        let work = match kind {
            REQUEST_RECEIVE if flags & REQUEST_ALL != 0 && total > 0 => Work::Gather(Gathered { total, ..Gathered::default() }),
            REQUEST_RECEIVE => Work::Receive { keep: flags & REQUEST_KEEP != 0 },
            REQUEST_SEND | REQUEST_TRANSMIT => Work::Send(core::mem::take(&mut out)),
            REQUEST_CONNECT => Work::Connect(core::mem::take(&mut out)),
            REQUEST_ACCEPT => Work::Accept(target.as_ref().ok_or(Status::INVALID_PARAMETER)?.id),
            REQUEST_SHUT if self.stream => Work::Shut(flags & REQUEST_REUSE != 0),
            _ => return Err(Status::INVALID_PARAMETER),
        };
        if let Some(event) = &event {
            event.reset();
        }
        let to = Delivery { process: caller.clone(), thread, overlapped: request.overlapped, context: request.overlapped, event, port, lasting, skip };
        let mut new = Request::new(self.origin(), to, buffers, work);
        (new.from, new.from_length, new.local, new.cut, new.six) = (request.from, request.from_length, request.local, request.cut, six);
        self.submit(new, ready)
    }
    pub fn origin(&self) -> Origin {
        Origin::Socket(self.id)
    }
    /// Der Port dieses Anschlusses
    pub fn port(&self) -> Result<Target, Status> {
        with(|net| net.waiting(self.id).map(|waiting| waiting.binding.target()))?.ok_or(Status::INVALID_HANDLE)
    }
    /// Reiht einen Auftrag ein. Mit `ready` ist er schon fertig.
    pub fn submit(&self, new: Box<Request>, mut ready: Option<Outcome>) -> Result<(Status, u32), Status> {
        let process = new.to.process.id;
        // Einen Fehler beim Verbinden oder Annehmen meldet erst das Ergebnis.
        let tells = matches!(new.work, Work::Receive { .. } | Work::Gather(_) | Work::Send(_));
        let mut new = Some(new);
        let result = with(|net| {
            // `new` bleibt bei einem Fehler außerhalb, damit hier unter `NET` nichts zerfällt.
            net.admit(self, process, new.as_deref())?;
            let Some(mut request) = new.take() else { return Err(Status::INVALID_PARAMETER) };
            net.requests.serial += 1;
            request.serial = net.requests.serial;
            let serial = request.serial;
            net.requests.total += 1;
            *net.requests.counts.entry(process).or_default() += 1;
            if matches!(&request.work, Work::Poll(poll) if poll.exclusive) {
                net.end_polls(self.id, |poll| poll.exclusive.then(|| poll.replaced()));
            }
            match (ready.take(), net.waiting(self.id)) {
                (Some(outcome), _) => net.requests.jobs.push_back(Job::Finish(request, outcome)),
                (None, Some(waiting)) => match request.work {
                    Work::Receive { .. } | Work::Gather(_) | Work::Accept(_) => waiting.receives.push_back(request),
                    Work::Poll(_) => waiting.polls.push_back(request),
                    Work::Send(_) | Work::Connect(_) | Work::Shut(_) => waiting.sends.push_back(request),
                },
                (None, None) => net.requests.jobs.push_back(Job::Finish(request, Outcome { status: Status::CANCELLED, ..Outcome::default() })),
            }
            net.push();
            // Schon fertig?
            let mine = net.requests.jobs.iter_mut().rev().find_map(|job| match job {
                Job::Finish(request, outcome) if request.serial == serial => Some(outcome),
                _ => None,
            });
            Ok(match mine {
                Some(outcome) if outcome.status == Status::SUCCESS
                    || outcome.status.0 >> 30 == 3 && tells => {
                    outcome.immediate = true;
                    (outcome.status, outcome.count as u32)
                }
                _ => (Status::PENDING, 0),
            })
        });
        drain();
        match result?? {
            (status, _) if status.0 >> 30 == 3 => Err(status),
            result => Ok(result),
        }
    }
    /// Ohne `overlapped` alle an diesem Anschluss, mit `thread` nur die dieses Threads
    pub fn cancel(&self, process: u32, overlapped: Option<u64>, thread: Option<u32>) -> Result<(), Status> {
        cancel(self.origin(), process, overlapped, thread)
    }
    pub fn bind_port(&self, port: Option<Arc<Completion>>, key: u64, mode: u32) -> Result<(), Status> {
        with(|net| net.waiting(self.id).ok_or(Status::INVALID_HANDLE)?.binding.bind(port, key, mode))?
    }
}
/// Bricht ab, was über `origin` gestellt ist, sonst wie `Socket::cancel`.
pub fn cancel(origin: Origin, process: u32, overlapped: Option<u64>, thread: Option<u32>) -> Result<(), Status> {
    let count = with(|net| {
        let count = net.cancel(|_, request| request.origin == origin && request.to.process.id == process
            && overlapped.is_none_or(|wanted| wanted == request.to.overlapped) && thread.is_none_or(|wanted| wanted == request.to.thread));
        if count > 0 {
            net.push(); // Der nächste in der Schlange ist dran.
        }
        count
    })?;
    drain();
    if count > 0 { Ok(()) } else { Err(Status::NOT_FOUND) }
}
impl Net {
    /// Darf dieser Auftrag noch dazu?
    fn admit(&mut self, socket: &Socket, process: u32, request: Option<&Request>) -> Result<(), Status> {
        let own = self.requests.counts.get(&process).copied().unwrap_or(0);
        if !admits(own, self.requests.total) {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        match request.map(|request| &request.work) {
            Some(&Work::Accept(target)) => {
                self.stack.can_accept_into(socket.id, target).map_err(status)?;
                self.waiting(target).ok_or(Status::INVALID_PARAMETER)?;
            }
            Some(Work::Receive { .. }) if !socket.stream && self.stack.local(socket.id).map_err(status)?.port == 0 => {
                return Err(Status::INVALID_PARAMETER);
            }
            _ => {}
        }
        let waiting = self.waiting(socket.id).ok_or(Status::INVALID_HANDLE)?;
        if waiting.receives.len() + waiting.sends.len() + waiting.polls.len() >= MOST_PER_PLACE
            || waiting.receives.try_reserve(1).is_err() || waiting.polls.try_reserve(1).is_err() || waiting.sends.try_reserve(1).is_err() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        if waiting.shut && matches!(request.map(|request| &request.work), Some(Work::Send(_))) {
            return Err(Status::GRACEFUL_DISCONNECT);
        }
        Ok(())
    }
}

/// Der Thread geht zu Ende, und mit ihm seine Aufträge, außer sie gehören zu einem Port. Danach schreibt niemand mehr in
/// seinen Stapel.
pub fn thread_ended(thread: u32) {
    let any = with(|net| {
        let count = net.cancel(|_, request| request.to.thread == thread && !request.to.lasting);
        if count > 0 {
            net.push();
        }
        net.requests.total > 0
    });
    if any == Ok(true) {
        drain();
    }
}
/// Der ganze Prozess ist zu Ende.
pub fn process_ended(process: u32) {
    let _ = with(|net| net.cancel(|_, request| request.to.process.id == process));
    drain();
}
