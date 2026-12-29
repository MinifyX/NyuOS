// SPDX-License-Identifier: GPL-2.0-or-later
//! Lesen, Schreiben und Warten auf einen Client im Hintergrund (überlappt).
//!
//! Aufträge stehen in Schlangen an der Verbindung (`Inner::reads`, `Inner::writes`) oder am wartenden Anschluss
//! (`Stage::Listening`). Nach jeder Änderung sieht `serve` nach, was damit fertig wird, und legt es in `DONE`. `drain` bringt es
//! von dort zum Programm, der Reihe nach und ohne eine Sperre der Leitung.
//!
//! Sperren: `DELIVER` zuerst, dann entweder der Speicher eines Prozesses oder die der Leitung, zuletzt `DONE` oder `OPEN`.
use super::{End, Inner, Link, Place, Stage, FREE, HEAD, MOST, NAMES};
use crate::{delivery::{self, Delivery, MOST_PER_PLACE, PIECE}, network::requests::Order, object::Slot, process::Process, security::Token,
    scheduler::{self, Event, Mutex, INTERACTIVE}};
use alloc::{boxed::Box, collections::{BTreeMap, VecDeque}, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::{net::{SocketBuffer, REQUEST_ACCEPT, REQUEST_RECEIVE, REQUEST_SEND}, Status};

/// So viel stellt `drain` höchstens auf einmal zu, den Rest übernimmt der eigene Thread.
const AT_ONCE: usize = 64;

pub(super) struct Request {
    serial: u64,
    to: Delivery,
    work: Work,
}
enum Work {
    Read { buffers: Vec<SocketBuffer>, room: usize, one: bool },
    Write(Outgoing),
    Listen,
}
/// Große Mengen kommen stückweise aus dem Programm.
struct Outgoing {
    author: Option<Arc<Token>>,
    buffers: Vec<SocketBuffer>,
    data: Vec<u8>,
    /// So viel von `data` ist schon in der Leitung.
    at: usize,
    /// So viel wurde insgesamt schon geholt.
    loaded: u64,
    total: u64,
    /// Das nächste Stück ist unterwegs.
    loading: bool,
    /// Alles ist in der Leitung. Fertig ist er erst, wenn genug davon gelesen ist.
    placed: bool,
    /// So viele Bytes liegen von ihm darin oder wurden schon gelesen, mit den Längen.
    raw: u64,
    /// Siehe `Way::end`
    end: [u64; 2],
}
impl Outgoing {
    fn sent(&self) -> u64 {
        self.loaded - (self.data.len() - self.at) as u64
    }
}
pub(super) struct Outcome {
    status: Status,
    count: u64,
    data: Vec<u8>,
    immediate: bool,
}
pub(super) enum Job {
    Finish(Box<Request>, Outcome),
    Load { link: Arc<Link>, side: usize, serial: u64, process: Arc<Process>, buffers: Vec<SocketBuffer>, skip: u64, length: usize },
}
pub(super) type Queue = VecDeque<Box<Request>>;

struct Entry {
    process: u32,
    thread: u32,
    lasting: bool,
    place: Place,
}
/// Alle offenen Aufträge, auch solche in `DONE`
struct Book {
    serial: u64,
    counts: BTreeMap<u32, usize>,
    entries: BTreeMap<u64, Entry>,
}
static OPEN: Mutex<Book> = Mutex::new(Book { serial: 0, counts: BTreeMap::new(), entries: BTreeMap::new() });
static DONE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
/// Nur einer stellt zu, sonst überholten sich die Ergebnisse.
static DELIVER: Mutex<()> = Mutex::new(());
static JOBS: Event = Event::new(false);
static READY: AtomicBool = AtomicBool::new(false);

pub fn init() {
    let started = scheduler::spawn("Leitungen", INTERACTIVE, || loop {
        JOBS.wait(u64::MAX);
        drain();
    }).is_some();
    READY.store(started, Relaxed);
}

impl Book {
    fn add(&mut self, entry: Entry) -> Result<u64, Status> {
        let total = self.entries.len();
        let own = self.counts.entry(entry.process).or_insert(0);
        if !delivery::admits(*own, total) {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        *own += 1;
        self.serial += 1;
        self.entries.insert(self.serial, entry);
        Ok(self.serial)
    }
    /// Der Eintrag soll erst ohne die Sperre zerfallen.
    fn remove(&mut self, serial: u64) -> Option<Entry> {
        let entry = self.entries.remove(&serial)?;
        if let Some(own) = self.counts.get_mut(&entry.process) {
            *own -= 1;
            if *own == 0 {
                self.counts.remove(&entry.process);
            }
        }
        Some(entry)
    }
}
fn forget(serial: u64) {
    let entry = OPEN.lock().remove(serial);
    drop(entry);
}
fn finish(done: &mut VecDeque<Job>, request: Box<Request>, status: Status, count: u64, data: Vec<u8>) {
    done.push_back(Job::Finish(request, Outcome { status, count, data, immediate: false }));
}

/// Bringt voran, was gerade geht. Danach gehört ohne Sperren `drain` gerufen oder `wake`.
pub(super) fn serve(link: &Arc<Link>, inner: &mut Inner, done: &mut VecDeque<Job>) {
    let mut moved = false;
    while read(link, inner, 0, done) | read(link, inner, 1, done) | write(link, inner, 0, done) | write(link, inner, 1, done) {
        moved = true;
    }
    if moved {
        link.changed.signal();
    }
}
/// Nimmt den ersten Leseauftrag dieser Seite dran. Liefert, ob sich etwas getan hat.
fn read(link: &Link, inner: &mut Inner, side: usize, done: &mut VecDeque<Job>) -> bool {
    let Some(Work::Read { room, one, .. }) = inner.reads[side].front().map(|request| &request.work) else { return false };
    let way = &mut inner.ways[side];
    let mut data = Vec::new();
    let status = match () {
        _ if inner.cut => Status::PIPE_DISCONNECTED,
        _ if !inner.open[side] => Status::PIPE_BROKEN,
        _ if !way.is_empty() => match delivery::space(way.bytes.len().min(*room)) {
            Ok(space) => {
                data = space;
                let (count, more) = way.take(link.messages, *one, &mut data);
                data.truncate(count);
                if more { Status::BUFFER_OVERFLOW } else { Status::SUCCESS }
            }
            Err(status) => status,
        },
        _ if !inner.open[1 - side] => Status::PIPE_BROKEN,
        _ => return false,
    };
    if let Some(request) = inner.reads[side].pop_front() {
        finish(done, request, status, data.len() as u64, data);
    }
    true
}
/// Was ein Auftrag schon hineingelegt hat, nimmt sein Ende wieder mit, solange es niemand gelesen hat.
fn withdraw(way: &mut super::Way, messages: bool, queue: &mut Queue, request: &mut Request) {
    let Work::Write(out) = &mut request.work else { return };
    let missing = way.withdraw(messages, out.end[0], out.raw);
    for other in queue {
        if let Work::Write(other) = &mut other.work {
            if other.raw > 0 && other.end[0] > out.end[0] {
                other.end = [other.end[0] - missing[0], other.end[1] - missing[1]];
            }
        }
    }
    out.raw = 0;
}
/// Genauso mit den Schreibaufträgen: Erst ist zu Ende, wer fertig ist, dann kommt der nächste in die Leitung.
fn write(link: &Arc<Link>, inner: &mut Inner, side: usize, done: &mut VecDeque<Job>) -> bool {
    let (cut, own, other) = (inner.cut, inner.open[side], inner.open[1 - side]);
    let (way, seats, queue) = (&mut inner.ways[1 - side], &mut inner.seats[1 - side], &mut inner.writes[side]);
    let over = |request: &Request| match &request.work {
        _ if cut => Some(Status::PIPE_DISCONNECTED),
        _ if !own => Some(Status::PIPE_BROKEN),
        // Wer schon in der Leitung steht, erfährt es anders als der, der erst kommt.
        Work::Write(out) if !other && (out.placed || out.raw > 0) => Some(Status::PIPE_BROKEN),
        _ if !other => Some(Status::PIPE_CLOSING),
        Work::Write(out) => (out.placed && (out.total == 0 || way.has_passed(out.end[1]))).then_some(Status::SUCCESS),
        _ => None,
    };
    if let Some((index, status)) = queue.iter().enumerate().find_map(|(index, request)| Some((index, over(request)?))) {
        if let Some(mut request) = queue.remove(index) {
            let count = if let (Work::Write(out), Status::SUCCESS) = (&request.work, status) { out.sent() } else { 0 };
            if status != Status::SUCCESS && !cut {
                withdraw(way, link.messages, queue, &mut request);
            }
            finish(done, request, status, count, Vec::new());
        }
        return true;
    }
    let next = queue.iter_mut().find(|request| matches!(&request.work, Work::Write(out) if !out.placed));
    let Some(Request { serial, to, work: Work::Write(out) }) = next.map(|request| &mut **request) else { return false };
    let rest = &out.data[out.at..];
    let count = if link.messages {
        if way.free() < HEAD + rest.len() {
            return false;
        }
        rest.len()
    } else {
        way.free().min(rest.len())
    };
    if count > 0 || link.messages {
        way.put(link.messages, &rest[..count], out.author.as_ref());
        super::feed(way, seats, link.messages);
        out.raw += (count + if link.messages { HEAD } else { 0 }) as u64;
        out.end = way.end();
    }
    out.at += count;
    if out.sent() < out.total {
        if out.at < out.data.len() || out.loading {
            return count > 0;
        }
        let Ok(buffers) = delivery::copy(&out.buffers) else { return count > 0 };
        out.loading = true;
        let length = (out.total - out.loaded).min(PIECE as u64) as usize;
        done.push_back(Job::Load { link: link.clone(), side, serial: *serial, process: to.process.clone(), buffers, skip: out.loaded, length });
        return true;
    }
    (out.placed, out.data, out.at) = (true, Vec::new(), 0);
    true
}
/// Nach einem gewöhnlichen Lesen oder Schreiben: Vielleicht geht es für die andere Seite weiter.
pub(super) fn refresh(link: &Arc<Link>) {
    {
        let mut inner = link.inner.lock();
        if inner.reads.iter().chain(&inner.writes).all(VecDeque::is_empty) {
            return;
        }
        serve(link, &mut inner, &mut DONE.lock());
    }
    drain();
}
/// Ändert die Verbindung und sieht nach, was dadurch fertig wird. Stellt nichts zu.
pub(super) fn change(link: &Arc<Link>, work: impl FnOnce(&mut Inner)) {
    let mut inner = link.inner.lock();
    work(&mut inner);
    serve(link, &mut inner, &mut DONE.lock());
}
/// Alle, die auf einen Client warten, bekommen dasselbe Ergebnis. Stellt nichts zu.
pub(super) fn answer(waiting: Queue, status: Status) {
    let mut done = DONE.lock();
    waiting.into_iter().for_each(|request| finish(&mut done, request, status, 0, Vec::new()));
}
/// Für Stellen, an denen vielleicht Sperren gehalten werden: Der eigene Thread stellt zu.
pub(super) fn wake() {
    if !DONE.lock().is_empty() {
        JOBS.set();
    }
}

/// Stellt zu, was fertig ist. Nie mit einer Sperre rufen.
pub(super) fn drain() {
    let _one = DELIVER.lock();
    for _ in 0..AT_ONCE {
        let job = DONE.lock().pop_front();
        match job {
            Some(Job::Finish(request, outcome)) => {
                let Request { serial, to, work } = *request;
                let Outcome { status, count, data, immediate } = outcome;
                to.finish(status, count, immediate, |space| match &work {
                    Work::Read { buffers, .. } => delivery::pieces(buffers, 0, data.len(), |address, range| space.put(address, &data[range])),
                    _ => Ok(()),
                });
                forget(serial);
            }
            Some(Job::Load { link, side, serial, process, buffers, skip, length }) => {
                loaded(&link, side, serial, delivery::load(&process, &buffers, skip, length));
            }
            None => return,
        }
    }
    wake();
}
fn loaded(link: &Arc<Link>, side: usize, serial: u64, result: Result<Vec<u8>, Status>) {
    let mut inner = link.inner.lock();
    // Vielleicht wurde er inzwischen abgebrochen.
    let Some(index) = inner.writes[side].iter().position(|request| request.serial == serial) else { return };
    let mut done = DONE.lock();
    let Work::Write(out) = &mut inner.writes[side][index].work else { return };
    match result {
        Ok(data) => {
            out.loaded += data.len() as u64;
            (out.data, out.at, out.loading) = (data, 0, false);
        }
        Err(status) => {
            let count = out.sent();
            let Inner { ways, writes, .. } = &mut *inner;
            if let Some(mut request) = writes[side].remove(index) {
                withdraw(&mut ways[1 - side], link.messages, &mut writes[side], &mut request);
                finish(&mut done, request, status, count, Vec::new());
            }
        }
    }
    serve(link, &mut inner, &mut done);
}

/// Bricht ab, was `wanted` auswählt. Stellt nichts zu.
fn abort(place: &Place, sides: &[usize], wanted: &dyn Fn(&Request) -> bool) -> bool {
    fn pick(queue: &mut Queue, wanted: &dyn Fn(&Request) -> bool, done: &mut VecDeque<Job>, mut take_back: impl FnMut(&mut Queue, &mut Request)) -> bool {
        let (mut index, mut found) = (0, false);
        while index < queue.len() {
            if !wanted(&queue[index]) {
                index += 1;
                continue;
            }
            if let Some(mut request) = queue.remove(index) {
                take_back(queue, &mut request);
                finish(done, request, Status::CANCELLED, 0, Vec::new());
                found = true;
            }
        }
        found
    }
    let link = match place {
        Place::Link(link) => link.clone(),
        Place::Server(instance) => match &mut *instance.stage.lock() {
            Stage::Listening(queue) => return pick(queue, wanted, &mut DONE.lock(), |_, _| {}),
            Stage::Connected(link) => link.clone(),
            Stage::Resting => return false,
        },
    };
    let mut inner = link.inner.lock();
    let mut done = DONE.lock();
    let mut found = false;
    for &side in sides {
        let Inner { ways, reads, writes, .. } = &mut *inner;
        found |= pick(&mut reads[side], wanted, &mut done, |_, _| {});
        found |= pick(&mut writes[side], wanted, &mut done, |queue, request| withdraw(&mut ways[1 - side], link.messages, queue, request));
    }
    serve(&link, &mut inner, &mut done);
    // Vielleicht wartet jemand darauf, dass alles gelesen ist.
    link.changed.signal();
    found
}
fn abort_all(chosen: impl Fn(&Entry) -> bool) {
    let list: Vec<(u64, Place)> = OPEN.lock().entries.iter().filter(|(_, entry)| chosen(entry))
        .map(|(&serial, entry)| (serial, entry.place.clone())).collect();
    if list.is_empty() {
        return;
    }
    for (serial, place) in list {
        abort(&place, &[0, 1], &|request| request.serial == serial);
    }
    drain();
}
/// Was ein Thread gestellt hat, endet mit ihm, außer es gehört zu einem Port.
pub fn thread_ended(thread: u32) {
    abort_all(|entry| entry.thread == thread && !entry.lasting);
}
pub fn process_ended(process: u32) {
    abort_all(|entry| entry.process == process);
}
#[cfg(feature = "selftest")]
pub(super) fn is_quiet() -> bool {
    OPEN.lock().entries.is_empty() && DONE.lock().is_empty()
}

impl End {
    /// Stellt einen Auftrag. Liefert den Status und, wenn er sofort fertig war, wie viele Bytes es waren.
    pub fn start(&self, caller: &Arc<Process>, thread: u32, author: &Arc<Token>, order: Order) -> Result<(Status, u32), Status> {
        let Order { request, buffers, event, quiet, port, .. } = order;
        if !self.background {
            return Err(Status::OBJECT_TYPE_MISMATCH);
        }
        let total: u64 = buffers.iter().map(|buffer| u64::from(buffer.length)).sum();
        if request.flags != 0 || total > u32::MAX.into() {
            return Err(Status::INVALID_PARAMETER);
        }
        if self.hasty.load(Relaxed) {
            return Err(Status::NOT_SUPPORTED); // PIPE_NOWAIT gibt es nur ohne Hintergrund.
        }
        if !READY.load(Relaxed) {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        {
            let mut space = caller.space.lock();
            let space = space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
            space.check(request.overlapped, 16)?;
            if request.kind == REQUEST_RECEIVE {
                delivery::pieces(&buffers, 0, total.min(PIECE as u64) as usize, |address, range| space.check(address, range.len() as u64))?;
            }
        }
        let (work, place) = match request.kind {
            REQUEST_RECEIVE => {
                let one = self.one.load(Relaxed);
                (Work::Read { room: total.min(MOST as u64) as usize, buffers, one }, Place::Link(self.link()?))
            }
            REQUEST_SEND => {
                let link = self.link()?;
                if link.messages && total > (MOST - HEAD) as u64 {
                    return Err(Status::INVALID_BUFFER_SIZE);
                }
                let data = delivery::load(caller, &buffers, 0, total.min(PIECE as u64) as usize)?;
                let author = link.author(self.side, Some(author)).cloned();
                (Work::Write(Outgoing { author, buffers, loaded: data.len() as u64, data, at: 0, total, loading: false, placed: false, raw: 0, end: [0; 2] }), Place::Link(link))
            }
            REQUEST_ACCEPT if matches!(self.place, Place::Server(_)) => (Work::Listen, self.place.clone()),
            REQUEST_ACCEPT => return Err(Status::INVALID_DEVICE_REQUEST),
            _ => return Err(Status::INVALID_PARAMETER),
        };
        let (port, lasting, skip) = match port {
            Some(port) => (Some((Slot::new(port)?, request.key)), false, false),
            None => {
                let target = self.binding.lock().target();
                target.slot(quiet)?
            }
        };
        let serial = OPEN.lock().add(Entry { process: caller.id, thread, lasting, place: place.clone() })?;
        self.ready.reset();
        let event = event.or_else(|| Some(self.ready.clone()));
        if let Some(event) = &event {
            event.reset();
        }
        let to = Delivery { process: caller.clone(), thread, overlapped: request.overlapped, context: request.overlapped, event, port, lasting, skip };
        let request = Box::new(Request { serial, to, work });
        let result = match &place {
            Place::Link(link) => enqueue(link, self.side, request),
            Place::Server(_) => self.expect(request),
        };
        match result {
            Ok((Status::PENDING, _)) => drain(),
            // Das Programm darf den Puffer gleich benutzen, also muss alles angekommen sein.
            Ok(_) => while OPEN.lock().entries.contains_key(&serial) {
                drain();
            },
            Err((status, request)) => {
                drop(request);
                forget(serial);
                return Err(status);
            }
        }
        result.map_err(|(status, _)| status).and_then(|(status, count)| if status.0 >> 30 == 3 { Err(status) } else { Ok((status, count as u32)) })
    }
    /// Wartet auf einen Client.
    fn expect(&self, request: Box<Request>) -> Result<(Status, u64), (Status, Box<Request>)> {
        let Place::Server(instance) = &self.place else { return Err((Status::INVALID_DEVICE_REQUEST, request)) };
        let mut started = false;
        {
            // Wie in `listen`
            let _names = NAMES.lock();
            let mut stage = instance.stage.lock();
            if let Stage::Resting = *stage {
                *stage = Stage::Listening(Queue::new());
                started = true;
            }
            match &mut *stage {
                Stage::Listening(queue) if queue.len() < MOST_PER_PLACE => queue.push_back(request),
                Stage::Connected(link) => {
                    let gone = !link.inner.lock().open[super::CLIENT];
                    return Err((if gone { Status::PIPE_CLOSING } else { Status::PIPE_CONNECTED }, request));
                }
                _ => return Err((Status::INSUFFICIENT_RESOURCES, request)),
            }
        }
        if started {
            FREE.signal();
        }
        Ok((Status::PENDING, 0))
    }
    /// Bricht Aufträge eines Prozesses ab, alle oder nur bestimmte.
    pub fn cancel(&self, process: u32, overlapped: Option<u64>, thread: Option<u32>) -> Result<(), Status> {
        let found = abort(&self.place, &[self.side], &|Request { to, .. }| to.process.id == process
            && overlapped.is_none_or(|wanted| wanted == to.overlapped) && thread.is_none_or(|wanted| wanted == to.thread));
        drain();
        if found { Ok(()) } else { Err(Status::NOT_FOUND) }
    }
}
fn enqueue(link: &Arc<Link>, side: usize, request: Box<Request>) -> Result<(Status, u64), (Status, Box<Request>)> {
    let serial = request.serial;
    let mut inner = link.inner.lock();
    let queue = if let Work::Read { .. } = request.work { &mut inner.reads[side] } else { &mut inner.writes[side] };
    if queue.len() >= MOST_PER_PLACE {
        return Err((Status::INSUFFICIENT_RESOURCES, request));
    }
    queue.push_back(request);
    // Bis zum Schluss gesperrt, sonst stellte ihn schon jemand zu, bevor feststeht, dass es der Aufrufer selbst erfährt.
    let mut done = DONE.lock();
    serve(link, &mut inner, &mut done);
    for job in done.iter_mut().rev() {
        if let Job::Finish(request, outcome) = job {
            if request.serial == serial {
                outcome.immediate = true;
                return Ok((outcome.status, outcome.count));
            }
        }
    }
    Ok((Status::PENDING, 0))
}
