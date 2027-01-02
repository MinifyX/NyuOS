// SPDX-License-Identifier: GPL-2.0-or-later
//! Leitungen zwischen Programmen (Pipes), mit und ohne Namen.
//!
//! Eine Verbindung (`Link`) hat zwei Seiten und in jede Richtung einen Puffer fester Größe. Wer schreibt, wartet, bis Platz
//! ist, wer liest, bis etwas da ist. Beides endet auch, wenn die andere Seite schließt oder das eigene Programm endet.
//! Hinter einem Namen stehen beliebig viele Anschlüsse (`Instance`) von Servern, jeder nimmt einen Client nach dem anderen.
//!
//! Sperren immer in der Reihenfolge `NAMES`, `Instance::stage`, `Link::inner`.
mod requests;

use crate::{delivery::Binding, fat::name::upper, memory::{frames, PAGE}, scheduler::{self, Event, Mutex, FOREVER}, security::{self, Descriptor, Maker, Partial, Sid, Token}};
use alloc::{collections::{BTreeMap, VecDeque}, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::{access::*, pipe::*, Status};
use requests::Queue;
pub use requests::{init, process_ended, thread_ended};

/// Grenzen für einen Puffer. Größeren Wünschen folgt auch Windows nicht unbedingt.
const LEAST: usize = 4096;
/// So viel ist über den Wunsch hinaus Platz: Der Leser sieht auch das, was noch nicht in den vereinbarten Puffer passt.
const BEYOND: u32 = 8192;
pub const MOST: usize = 64 * 1024;
/// Vor jeder Nachricht steht im Puffer ihre Länge. So kosten auch leere etwas, und es gibt nie zu viele davon.
const HEAD: usize = 4;
const SERVER: usize = 0;
const CLIENT: usize = 1;
/// Wechselt der Schreiber öfter, als jemand liest, weiß ab hier niemand mehr, wer es war. Dann vertritt ihn auch keiner.
const AUTHORS: usize = 64;

/// Was auf eine Seite zuläuft
struct Way {
    bytes: VecDeque<u8>,
    /// So viel hat wirklich Platz.
    hold: usize,
    /// So viel ist vereinbart: Wer schreibt, ist fertig, sobald höchstens so viel davon noch niemand gelesen hat.
    room: usize,
    /// Alles je Entfernte, mit und ohne die Längen
    gone: u64,
    passed: u64,
    /// Ohne die Längen vor den Nachrichten
    payload: usize,
    messages: u32,
    /// So viel fehlt noch von der angefangenen Nachricht.
    rest: Option<usize>,
    /// Jemand schreibt gerade und wartet vielleicht zwischendurch. Andere kommen erst danach, sonst mischten sich die Texte.
    writing: bool,
    /// Beim Schließen lag noch etwas darin. Bis hier (wie `passed`) war es gelesen.
    lost: Option<u64>,
    /// Wer die Bytes geschrieben hat, je mit ihrer Anzahl. Leer, solange niemand danach fragen kann.
    authors: VecDeque<(usize, Option<Arc<Token>>)>,
    /// Von wem das war, was zuletzt gelesen wurde
    heard: Option<Arc<Token>>,
}
impl Way {
    fn new(hold: usize, room: u32) -> Result<Self, Status> {
        let mut bytes = VecDeque::new();
        bytes.try_reserve_exact(hold).map_err(|_| Status::NO_MEMORY)?;
        Ok(Way { bytes, hold, room: room as usize, gone: 0, passed: 0, payload: 0, messages: 0, rest: None, writing: false, lost: None, authors: VecDeque::new(), heard: None })
    }
    fn clear(&mut self) {
        // Aufträge merken sich ihr Ende. Was weg ist, darf danach keiner mehr zurücknehmen wollen.
        if !self.bytes.is_empty() {
            self.lost.get_or_insert(self.passed);
        }
        self.gone += self.bytes.len() as u64;
        self.passed += self.payload as u64;
        (self.bytes, self.payload, self.messages, self.rest) = (VecDeque::new(), 0, 0, None);
        self.authors = VecDeque::new();
    }
    /// Hängt etwas an, bei Nachrichten eine ganze. Ob es passt, steht schon fest.
    fn put(&mut self, messages: bool, part: &[u8], author: Option<&Arc<Token>>) {
        let before = self.bytes.len();
        if messages {
            self.bytes.extend((part.len() as u32).to_le_bytes());
            self.messages += 1;
        }
        self.bytes.extend(part);
        self.payload += part.len();
        let (count, full) = (self.bytes.len() - before, self.authors.len() >= AUTHORS);
        match self.authors.back_mut() {
            Some((bytes, known)) if full || known.as_ref().map(Arc::as_ptr) == author.map(Arc::as_ptr) => {
                *bytes += count;
                if known.as_ref().map(Arc::as_ptr) != author.map(Arc::as_ptr) {
                    *known = None;
                }
            }
            None if author.is_none() => {}
            _ => self.authors.push_back((count, author.cloned())),
        }
    }
    /// Entfernt, was gelesen ist.
    fn drop_front(&mut self, mut count: usize) {
        self.bytes.drain(..count);
        self.gone += count as u64;
        while let Some((bytes, author)) = self.authors.front_mut().filter(|_| count > 0) {
            let part = count.min(*bytes);
            (*bytes, count) = (*bytes - part, count - part);
            self.heard.clone_from(author);
            if *bytes == 0 {
                self.authors.pop_front();
            }
        }
    }
    fn is_empty(&self) -> bool {
        self.bytes.is_empty() && self.rest.is_none()
    }
    fn free(&self) -> usize {
        self.hold - self.bytes.len()
    }
    /// Stelle hinter allem, was bisher hineinkam, mit und ohne die Längen
    fn end(&self) -> [u64; 2] {
        [self.gone + self.bytes.len() as u64, self.passed + self.payload as u64]
    }
    /// Passt alles bis zu dieser Stelle in den vereinbarten Puffer?
    fn has_passed(&self, end: u64) -> bool {
        end <= self.lost.unwrap_or(self.passed) + self.room as u64
    }
    /// Entfernt die letzten `count` Bytes vor der Stelle `end`, soweit sie noch niemand gelesen hat: Ihr Auftrag ist
    /// abgebrochen. Liefert, wie viel fehlt, mit und ohne die Längen.
    fn withdraw(&mut self, messages: bool, end: u64, count: u64) -> [u64; 2] {
        let from = (end - count).max(self.gone);
        if end <= from {
            return [0; 2];
        }
        let (at, length) = ((from - self.gone) as usize, (end - from) as usize);
        self.bytes.drain(at..at + length);
        let payload = match self.rest {
            _ if !messages => length,
            Some(rest) if at == 0 => {
                self.rest = None;
                rest
            }
            _ => length - HEAD,
        };
        self.messages -= u32::from(messages);
        self.payload -= payload;
        let (mut skip, mut left) = (at, length);
        for (bytes, _) in &mut self.authors {
            let before = skip.min(*bytes);
            let part = left.min(*bytes - before);
            (skip, left, *bytes) = (skip - before, left - part, *bytes - part);
        }
        self.authors.retain(|(bytes, _)| *bytes > 0);
        [length as u64, payload as u64]
    }
    /// Kopiert ab `from`, ohne etwas zu entfernen.
    fn copy(&self, from: usize, target: &mut [u8]) {
        let (first, second) = self.bytes.as_slices();
        let split = first.len().saturating_sub(from).min(target.len());
        if split > 0 {
            target[..split].copy_from_slice(&first[from..from + split]);
        }
        let (from, rest) = (from.saturating_sub(first.len()), &mut target[split..]);
        rest.copy_from_slice(&second[from..from + rest.len()]);
    }
    /// Länge der nächsten Nachricht, falls sie noch niemand angefangen hat
    fn head(&self) -> Option<usize> {
        let mut head = [0; HEAD];
        (self.bytes.len() >= HEAD).then(|| self.copy(0, &mut head))?;
        Some(u32::from_le_bytes(head) as usize)
    }
    /// Liefert, wie viel es war und ob von der Nachricht noch etwas übrig ist.
    fn take(&mut self, messages: bool, one: bool, target: &mut [u8]) -> (usize, bool) {
        let mut done = 0;
        loop {
            if messages && self.rest.is_none() {
                let Some(length) = self.head() else { break };
                self.drop_front(HEAD);
                self.rest = Some(length);
            }
            let part = self.rest.unwrap_or(self.bytes.len());
            let count = part.min(target.len() - done);
            self.copy(0, &mut target[done..done + count]);
            self.drop_front(count);
            self.payload -= count;
            self.passed += count as u64;
            done += count;
            if !messages {
                break;
            }
            if count < part {
                self.rest = Some(part - count);
                return (done, one);
            }
            (self.rest, self.messages) = (None, self.messages - 1);
            if one || done == target.len() {
                break;
            }
        }
        (done, false)
    }
}

struct Inner {
    /// `ways[seite]` liest diese Seite, die andere schreibt hinein.
    ways: [Way; 2],
    open: [bool; 2],
    /// Der Server hat getrennt.
    cut: bool,
    /// Aufträge im Hintergrund, nach der Seite, die sie gestellt hat
    reads: [Queue; 2],
    writes: [Queue; 2],
    /// Wer auf dieser Seite gerade beim Lesen wartet, der Reihe nach
    seats: [VecDeque<Seat>; 2],
    /// Nummer des letzten Platzes
    number: u64,
}
/// Ein gewöhnliches Lesen, das wartet. Was ankommt, gehört ihm sofort und nicht erst, wenn sein Thread aufwacht: Bis dahin hat der Server
/// vielleicht schon getrennt.
struct Seat {
    number: u64,
    room: usize,
    one: bool,
    /// Wie von `Way::take`
    answer: Option<(Vec<u8>, bool)>,
}
/// Verteilt Angekommenes an alle, die darauf warten. Reicht der Speicher nicht, holt es sich der Wartende später selbst.
fn feed(way: &mut Way, seats: &mut VecDeque<Seat>, messages: bool) {
    for seat in seats.iter_mut().filter(|seat| seat.answer.is_none()) {
        if way.is_empty() {
            return;
        }
        let Ok(mut data) = crate::delivery::space(way.bytes.len().min(seat.room)) else { return };
        let (count, more) = way.take(messages, seat.one, &mut data);
        data.truncate(count);
        seat.answer = Some((data, more));
    }
}
/// Wie weit der Server den Client vertreten darf und wen er dabei sieht
#[derive(Clone)]
pub struct Guise {
    /// Höchstens so weit
    pub level: u32,
    /// So war er, als er sich meldete. `None`: Es zählt, wer das zuletzt Gelesene geschrieben hat.
    pub fixed: Option<Arc<Token>>,
}
impl Guise {
    /// So viel hat Windows ohne Angabe.
    pub const USUAL: Self = Guise { level: security::IMPERSONATE, fixed: None };
}
struct Link {
    /// Bewahrt die Grenzen zwischen Nachrichten.
    messages: bool,
    how: How,
    inner: Mutex<Inner>,
    /// Etwas ist anders. Wer wartet, merkt sich unter der Sperre den Stand und sieht nach einer Änderung wieder nach.
    changed: Event,
    processes: [u32; 2],
    /// Rechte des Clients, siehe `FSCTL_PIPE_CLIENT`
    rank: u32,
    /// Konto des Clients, 0 für Dienste und Eingesperrte
    account: u32,
    guise: Guise,
}
impl Link {
    fn new(how: How, processes: [u32; 2], [rank, account]: [u32; 2], guise: Guise) -> Result<Arc<Self>, Status> {
        // Nur nacheinander, sonst prüfen viele zugleich und nehmen danach doch die Reserve.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        // Eine Nachricht passt immer als Ganzes, deshalb gibt es dafür den größten Puffer.
        let hold = |side: usize| match (how.direction, how.messages) {
            (PIPE_INBOUND, _) if side == CLIENT => 0,
            (PIPE_OUTBOUND, _) if side == SERVER => 0,
            (_, true) => MOST,
            _ => room(how.rooms[side].saturating_add(BEYOND)),
        };
        has_room(hold(SERVER) + hold(CLIENT))?;
        let ways = [Way::new(hold(SERVER), how.rooms[SERVER])?, Way::new(hold(CLIENT), how.rooms[CLIENT])?];
        let inner = Mutex::new(Inner { ways, open: [true; 2], cut: false, reads: Default::default(), writes: Default::default(), seats: Default::default(), number: 0 });
        Ok(Arc::new(Link { messages: how.messages, how, inner, changed: Event::new(true), processes, rank, account, guise }))
    }
    /// Muss man sich merken, wer von dieser Seite aus schreibt?
    fn author<'a>(&self, side: usize, author: Option<&'a Arc<Token>>) -> Option<&'a Arc<Token>> {
        author.filter(|_| side == CLIENT && self.guise.fixed.is_none())
    }
    /// Wartet, bis `work` etwas liefert.
    fn until<T>(&self, mut work: impl FnMut(&mut Inner) -> Option<Result<T, Status>>) -> Result<T, Status> {
        self.wait(|inner| if inner.cut { Some(Err(Status::PIPE_DISCONNECTED)) } else { work(inner) })
    }
    /// Genauso, fragt `work` aber auch nach dem Trennen noch.
    fn wait<T>(&self, mut work: impl FnMut(&mut Inner) -> Option<Result<T, Status>>) -> Result<T, Status> {
        loop {
            let turn = {
                let mut inner = self.inner.lock();
                if let Some(result) = work(&mut inner) {
                    return result;
                }
                self.changed.turn()
            };
            if !self.changed.wait_change(turn, FOREVER) {
                return Err(Status::CANCELLED);
            }
        }
    }
    /// Reiht ein Lesen ein. Danach muss `End::hear` kommen.
    fn sit(&self, side: usize, room: usize, one: bool) -> Result<u64, Status> {
        let mut inner = self.inner.lock();
        inner.seats[side].try_reserve(1).map_err(|_| Status::NO_MEMORY)?;
        inner.number += 1;
        let number = inner.number;
        inner.seats[side].push_back(Seat { number, room, one, answer: None });
        Ok(number)
    }
    /// Danach gehört `requests::wake` oder `drain` gerufen, genauso nach `cut`.
    fn close(self: &Arc<Self>, side: usize) {
        requests::change(self, |inner| {
            inner.open[side] = false;
            inner.ways[side].clear();
        });
        self.changed.signal();
    }
    fn cut(self: &Arc<Self>) {
        requests::change(self, |inner| {
            inner.cut = true;
            inner.ways.iter_mut().for_each(Way::clear);
        });
        self.changed.signal();
    }
}

/// Wer eine Pipe mit Namen anbietet, legt das beim ersten Mal für alle weiteren fest.
struct Name {
    text: Vec<u16>,
    /// So geschrieben, wie der erste Server es tat
    shown: Arc<[u16]>,
    /// `None`: ohne eigene Angaben. Dann entscheidet, wem sie gehört.
    rights: Option<Descriptor>,
    maker: Maker,
    how: How,
}
impl Name {
    /// Reichen die Rechte? Diese beiden bekommt jeder dazu, `CreateFile` verlangt sie immer.
    fn check(&self, token: &Token, access: u32) -> Result<(), Status> {
        let fine = match &self.rights {
            Some(rights) => access & !(rights.allowed(token) | SYNCHRONIZE | FILE_READ_ATTRIBUTES) == 0,
            None => self.maker.admits(token) && (self.maker.lets_change(token) || access & !0x12_00a9 == 0),
        };
        if fine { Ok(()) } else { Err(Status::ACCESS_DENIED) }
    }
}
#[derive(Clone, Copy)]
pub struct How {
    pub messages: bool,
    /// `PIPE_INBOUND`, `PIPE_OUTBOUND` oder `PIPE_DUPLEX`
    pub direction: u32,
    /// Höchstens so viele Anschlüsse
    pub limit: u32,
    /// Zum Server hin und von ihm weg
    pub rooms: [u32; 2],
    /// Übliche Wartezeit in 100 ns
    pub timeout: u64,
}
enum Stage {
    /// Mit denen, die im Hintergrund auf einen Client warten
    Listening(Queue),
    Connected(Arc<Link>),
    /// Getrennt, der Server muss erst wieder warten wollen.
    Resting,
}
struct Instance {
    name: Arc<Name>,
    stage: Mutex<Stage>,
    changed: Event,
    process: u32,
}
struct Offer {
    name: Arc<Name>,
    instances: Vec<Arc<Instance>>,
}
static NAMES: Mutex<BTreeMap<Vec<u16>, Offer>> = Mutex::new(BTreeMap::new());
/// Irgendwo wurde ein Anschluss frei, oder es gibt einen Namen nicht mehr. Zurückgesetzt wird mit gesperrten `NAMES`.
static FREE: Event = Event::new(true);

#[derive(Clone)]
enum Place {
    Link(Arc<Link>),
    Server(Arc<Instance>),
}
/// Eine offene Seite. Schließt sich mit dem letzten Handle.
pub struct End {
    side: usize,
    place: Place,
    /// Leitungen aus `pair` haben keinen.
    name: Option<Arc<Name>>,
    /// Liest einzelne Nachrichten.
    one: AtomicBool,
    /// Wartet nie.
    hasty: AtomicBool,
    /// Hier geht alles im Hintergrund (überlappt) und nur so.
    background: bool,
    pub binding: Mutex<Binding>,
    /// Darauf wartet, wer auf das Handle selbst wartet: Der letzte Auftrag ist gelungen, und er hatte kein eigenes Ereignis.
    pub ready: Arc<Event>,
}
impl Drop for End {
    fn drop(&mut self) {
        match &self.place {
            Place::Link(link) => link.close(self.side),
            Place::Server(instance) => {
                let mut names = NAMES.lock();
                if let Some(offer) = names.get_mut(&instance.name.text) {
                    offer.instances.retain(|other| !Arc::ptr_eq(other, instance));
                    if offer.instances.is_empty() {
                        names.remove(&instance.name.text);
                    }
                }
                drop(names);
                let old = core::mem::replace(&mut *instance.stage.lock(), Stage::Resting);
                match old {
                    Stage::Connected(link) => link.close(SERVER),
                    Stage::Listening(waiting) => requests::answer(waiting, Status::PIPE_BROKEN),
                    Stage::Resting => {}
                }
                FREE.signal();
            }
        }
        requests::wake();
    }
}

/// Container haben ihre eigenen Pipes. Drinnen heißen sie `LOCAL\…`, draußen steht davor, zu welchem sie gehören.
/// Bei einem KI-Agenten gilt das für jeden Namen: Er startet gewöhnliche Programme, und die wissen nichts von `LOCAL`.
fn scoped(name: &[u16], token: &Token) -> Result<Vec<u16>, Status> {
    folded(&written(name, token))
}
/// Dasselbe, aber groß und klein wie angegeben
fn written(name: &[u16], token: &Token) -> Vec<u16> {
    const LOCAL: &str = "LOCAL\\";
    let is_local = name.len() >= LOCAL.len() && name.iter().zip(LOCAL.bytes()).all(|(&c, local)| upper(c) == u16::from(local));
    let Some(container) = token.container.as_ref().filter(|_| is_local || token.agent().is_some()) else { return name.into() };
    "Sessions\\1\\".encode_utf16().chain(container.names()).chain(name[if is_local { LOCAL.len() } else { 0 }..].iter().copied()).collect()
}
fn folded(name: &[u16]) -> Result<Vec<u16>, Status> {
    // Ein \ darf wie bei Windows vorkommen, Ordner gibt es hier trotzdem nicht.
    if name.is_empty() || name.contains(&0) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    Ok(name.iter().map(|&c| upper(c)).collect())
}
/// Wie `process::check_room`, räumt aber nicht auf: Dabei könnte sich selbst eine Pipe schließen, und `NAMES` ist hier
/// vielleicht schon gesperrt.
fn has_room(bytes: usize) -> Result<(), Status> {
    if frames::user_pages() < 64 + bytes.div_ceil(PAGE as usize) * 2 { Err(Status::NO_MEMORY) } else { Ok(()) }
}
fn room(wanted: u32) -> usize {
    (wanted as usize).clamp(LEAST, MOST)
}

/// Ohne Namen: das Ende zum Lesen, dann das zum Schreiben
pub fn pair(size: u32, process: u32) -> Result<[End; 2], Status> {
    let size = if size == 0 { LEAST as u32 } else { size };
    let how = How { messages: false, direction: PIPE_INBOUND, limit: 1, rooms: [size; 2], timeout: 0 };
    let link = Link::new(how, [process; 2], [0; 2], Guise::USUAL)?;
    Ok([SERVER, CLIENT].map(|side| End::new(side, Place::Link(link.clone()), None)))
}
/// Neuer Anschluss eines Servers. `first`: Es darf ihn noch nicht geben.
pub fn offer(name: &[u16], how: How, first: bool, rights: Option<Partial>, token: &Token, process: u32) -> Result<End, Status> {
    let text = scoped(name, token)?;
    // Ein Container bietet nur bei sich etwas an.
    if token.container.as_ref().is_some_and(|container| !text.starts_with(&folded(&"Sessions\\1\\".encode_utf16().chain(container.names()).collect::<Vec<_>>()).unwrap_or_default())) {
        return Err(Status::ACCESS_DENIED);
    }
    if text.starts_with(&folded(&SYSTEM_NAMES.encode_utf16().collect::<Vec<_>>())?) && token.user != Sid::system() {
        return Err(Status::ACCESS_DENIED);
    }
    let rights = match rights.filter(|rights| rights.has_list) {
        Some(partial) => {
            let mut rights = Descriptor::folder(token.user.clone(), &[]).at_level(Maker::of(token).level());
            rights.replace(nt::DACL_SECURITY_INFORMATION, &partial)?;
            rights.replace_label(&partial, token)?;
            Some(rights)
        }
        None => None,
    };
    let instance = {
        let mut names = NAMES.lock();
        has_room(0)?;
        let offer = match names.get_mut(&text) {
            Some(offer) => {
                // Sonst könnte sich ein fremdes Programm unter einem bekannten Namen dazustellen und Clients abfangen.
                if first || offer.name.how.direction != how.direction {
                    return Err(Status::ACCESS_DENIED);
                }
                offer.name.check(token, FILE_CREATE_PIPE_INSTANCE)?;
                if offer.instances.len() >= offer.name.how.limit as usize {
                    return Err(Status::INSTANCE_NOT_AVAILABLE);
                }
                offer.instances.try_reserve(1).map_err(|_| Status::NO_MEMORY)?;
                offer
            }
            None => {
                let name = Arc::new(Name { text: text.clone(), shown: written(name, token).into(), rights, maker: Maker::of(token), how });
                names.entry(text).or_insert(Offer { name, instances: Vec::new() })
            }
        };
        let new = Arc::new(Instance { name: offer.name.clone(), stage: Mutex::new(Stage::Listening(Queue::new())), changed: Event::new(true), process });
        offer.instances.push(new.clone());
        new
    };
    FREE.signal();
    let name = instance.name.clone();
    Ok(End::new(SERVER, Place::Server(instance), Some(name)))
}
/// Ein Client meldet sich.
pub fn connect(name: &[u16], access: u32, token: &Token, process: u32, guise: &Guise) -> Result<End, Status> {
    let text = scoped(name, token)?;
    let names = NAMES.lock();
    let offer = names.get(&text).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let how = &offer.name.how;
    offer.name.check(token, access)?;
    let rank = if token.user == Sid::system() { 2 } else { token.is_admin().into() };
    // Wer im Namen eines Eingesperrten fragt, soll nicht für dessen ganzen Benutzer sprechen.
    let account = token.user.account_id().filter(|_| !token.is_confined()).unwrap_or(0);
    let (reads, writes) = (access & FILE_READ_DATA != 0, access & FILE_WRITE_DATA != 0);
    if reads && how.direction == PIPE_INBOUND || writes && how.direction == PIPE_OUTBOUND {
        return Err(Status::ACCESS_DENIED);
    }
    for instance in &offer.instances {
        let mut stage = instance.stage.lock();
        if matches!(*stage, Stage::Listening(_)) {
            let link = Link::new(*how, [instance.process, process], [rank, account], guise.clone())?;
            if let Stage::Listening(waiting) = core::mem::replace(&mut *stage, Stage::Connected(link.clone())) {
                requests::answer(waiting, Status::SUCCESS);
            }
            drop(stage);
            instance.changed.signal();
            let name = instance.name.clone();
            drop(names);
            requests::drain();
            return Ok(End::new(CLIENT, Place::Link(link), Some(name)));
        }
    }
    Err(Status::PIPE_NOT_AVAILABLE)
}
/// Wartet, bis sich ein Client melden könnte. `timeout` in 100 ns, sonst gilt die Vorgabe des Servers.
pub fn wait_free(name: &[u16], timeout: Option<u64>, token: &Token) -> Result<(), Status> {
    let text = scoped(name, token)?;
    let mut deadline = None;
    loop {
        let turn = {
            let names = NAMES.lock();
            let offer = names.get(&text).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
            if offer.instances.iter().any(|instance| matches!(*instance.stage.lock(), Stage::Listening(_))) {
                return Ok(());
            }
            deadline.get_or_insert_with(|| match timeout.unwrap_or(offer.name.how.timeout) {
                u64::MAX => FOREVER,
                time => crate::time::now().saturating_add(time.saturating_mul(100)),
            });
            FREE.turn()
        };
        if !FREE.wait_change(turn, deadline.unwrap_or(0)) {
            return Err(if scheduler::program_is_ending() { Status::CANCELLED } else { Status::IO_TIMEOUT });
        }
    }
}

/// Was `peek` sieht
pub struct Seen {
    pub count: usize,
    pub available: usize,
    pub messages: u32,
    /// Was von der ersten Nachricht noch da ist, 0 ohne Nachrichten
    pub length: usize,
}
impl End {
    fn new(side: usize, place: Place, name: Option<Arc<Name>>) -> Self {
        End { side, place, name, one: AtomicBool::new(false), hasty: AtomicBool::new(false), background: false, binding: Mutex::new(Binding::default()),
            ready: Self::ready() }
    }
    fn ready() -> Arc<Event> {
        let ready = Event::new(true);
        ready.set();
        Arc::new(ready)
    }
    /// Führt einen gewöhnlichen Auftrag aus und merkt am Handle, ob er gelang.
    fn noted<T>(&self, work: impl FnOnce() -> Result<T, Status>) -> Result<T, Status> {
        self.ready.reset();
        let result = work();
        if result.is_ok() {
            self.ready.set();
        }
        result
    }
    /// Direkt nach dem Öffnen: Lesen, Schreiben und Warten gehen nur noch mit `start`.
    pub fn in_background(mut self, background: bool) -> Self {
        self.background = background;
        self
    }
    /// Wem die Pipe gehört und wer an sie herankommt, wie es ihr erster Server festgelegt hat
    pub fn rights(&self) -> Result<Descriptor, Status> {
        let name = self.name.as_ref().ok_or(Status::NOT_SUPPORTED)?;
        Ok(name.rights.clone().unwrap_or_else(|| name.maker.rights()))
    }
    pub fn is_background(&self) -> bool {
        self.background
    }
    /// Hier darf der Aufrufer warten.
    fn may_wait(&self) -> Result<(), Status> {
        if self.background { Err(Status::INVALID_PARAMETER) } else { Ok(()) }
    }
    /// The same for reading and writing. With `PIPE_NOWAIT` nobody waits, so that is always fine.
    fn may_wait_now(&self) -> Result<(), Status> {
        if self.is_hasty() { Ok(()) } else { self.may_wait() }
    }
    pub fn is_hasty(&self) -> bool {
        self.hasty.load(Relaxed)
    }
    fn link(&self) -> Result<Arc<Link>, Status> {
        match &self.place {
            Place::Link(link) => Ok(link.clone()),
            Place::Server(instance) => match &*instance.stage.lock() {
                Stage::Connected(link) => Ok(link.clone()),
                Stage::Listening(_) => Err(Status::PIPE_LISTENING),
                Stage::Resting => Err(Status::PIPE_DISCONNECTED),
            },
        }
    }
    fn messages(&self) -> bool {
        match &self.place {
            Place::Link(link) => link.messages,
            Place::Server(instance) => instance.name.how.messages,
        }
    }
    pub fn mode(&self) -> [u32; 2] {
        [self.one.load(Relaxed).into(), self.hasty.load(Relaxed).into()]
    }
    pub fn set_mode(&self, [one, hasty]: [u32; 2]) -> Result<(), Status> {
        if one > 1 || hasty > 1 || one == 1 && !self.messages() {
            return Err(Status::INVALID_PARAMETER);
        }
        self.one.store(one == 1, Relaxed);
        self.hasty.store(hasty == 1, Relaxed);
        Ok(())
    }

    /// Liefert, wie viel es war und ob von der Nachricht noch etwas übrig ist.
    pub fn read(&self, target: &mut [u8]) -> Result<(usize, bool), Status> {
        self.may_wait_now()?;
        self.noted(|| self.read_now(target))
    }
    fn read_now(&self, target: &mut [u8]) -> Result<(usize, bool), Status> {
        let link = self.link()?;
        let seat = link.sit(self.side, target.len(), self.one.load(Relaxed))?;
        self.hear(&link, seat, Ok(()), target)
    }
    /// Wartet auf das, was an diesen Platz kommt. Ist vorher schon etwas schiefgegangen, zählt nur, was bereits da ist.
    fn hear(&self, link: &Arc<Link>, number: u64, before: Result<(), Status>, target: &mut [u8]) -> Result<(usize, bool), Status> {
        let result = before.and_then(|()| link.wait(|inner| {
            if inner.seats[self.side].iter().any(|seat| seat.number == number && seat.answer.is_some()) {
                return Some(Ok((0, false)));
            }
            if inner.cut {
                return Some(Err(Status::PIPE_DISCONNECTED));
            }
            if !inner.ways[self.side].is_empty() {
                // Ab hier darf an den Platz nichts mehr kommen, es überschriebe, was wir gerade holen.
                inner.seats[self.side].retain(|seat| seat.number != number);
                return Some(Ok(inner.ways[self.side].take(link.messages, self.one.load(Relaxed), target)));
            }
            match () {
                _ if !inner.open[1 - self.side] => Some(Err(Status::PIPE_BROKEN)),
                _ if self.hasty.load(Relaxed) => Some(Err(Status::PIPE_EMPTY)),
                _ => None,
            }
        }));
        let answer = {
            let mut inner = link.inner.lock();
            let seats = &mut inner.seats[self.side];
            seats.iter().position(|seat| seat.number == number).and_then(|at| seats.remove(at)).and_then(|seat| seat.answer)
        };
        let result = match answer {
            Some((data, more)) => {
                target[..data.len()].copy_from_slice(&data);
                (data.len(), more)
            }
            None => result?,
        };
        link.changed.signal();
        requests::refresh(link);
        Ok(result)
    }
    /// Schreibt eine Nachricht und liest die Antwort. Der Platz dafür steht schon vor dem Schreiben fest.
    pub fn transact(&self, length: usize, author: Option<&Arc<Token>>, next: impl FnMut(&mut [u8]) -> Result<(), Status>, target: &mut [u8])
        -> Result<(usize, bool), Status> {
        self.may_wait()?;
        self.noted(|| {
            let link = self.link()?;
            if !link.messages || !self.one.load(Relaxed) {
                return Err(Status::INVALID_PIPE_STATE);
            }
            if !link.inner.lock().ways[self.side].is_empty() {
                return Err(Status::PIPE_BUSY); // Es wäre nicht die Antwort.
            }
            let seat = link.sit(self.side, target.len(), true)?;
            let sent = self.write_now(length, author, next);
            self.hear(&link, seat, sent.map(|_| ()), target)
        })
    }
    /// Sieht nach, ohne etwas zu entfernen oder zu warten.
    pub fn peek(&self, target: &mut [u8]) -> Result<Seen, Status> {
        let link = self.link().map_err(|status| match self.place {
            Place::Server(_) => Status::INVALID_PIPE_STATE,
            _ => status,
        })?;
        let inner = link.inner.lock();
        let way = &inner.ways[self.side];
        if inner.cut {
            return Err(Status::PIPE_DISCONNECTED);
        }
        if way.is_empty() && !inner.open[1 - self.side] {
            return Err(Status::PIPE_BROKEN);
        }
        let (from, part) = match (link.messages, way.rest) {
            (false, _) => (0, way.bytes.len()),
            (true, Some(rest)) => (0, rest),
            (true, None) => way.head().map_or((0, 0), |length| (HEAD, length)),
        };
        let count = part.min(target.len());
        way.copy(from, &mut target[..count]);
        Ok(Seen { count, available: way.payload, messages: way.messages, length: if link.messages { part } else { 0 } })
    }
    /// `next` füllt einen Puffer mit dem, was als Nächstes kommt. Liefert, wie viel ankam.
    /// `author` ist, in wessen Namen es geschieht.
    pub fn write(&self, length: usize, author: Option<&Arc<Token>>, next: impl FnMut(&mut [u8]) -> Result<(), Status>) -> Result<usize, Status> {
        self.may_wait_now()?;
        self.noted(|| self.write_now(length, author, next))
    }
    fn write_now(&self, length: usize, author: Option<&Arc<Token>>, mut next: impl FnMut(&mut [u8]) -> Result<(), Status>) -> Result<usize, Status> {
        let link = self.link()?;
        let (to, author) = (1 - self.side, link.author(self.side, author));
        if link.messages && length > MOST - HEAD {
            return Err(Status::INVALID_BUFFER_SIZE);
        }
        let hasty = self.hasty.load(Relaxed);
        let mut piece = Vec::new();
        piece.try_reserve_exact(length.min(MOST)).map_err(|_| Status::NO_MEMORY)?;
        let gone = |inner: &Inner| !inner.open[to];
        // Erst an der Reihe sein
        let mine = link.until(|inner| match () {
            _ if gone(inner) => Some(Err(Status::PIPE_CLOSING)),
            _ if !inner.ways[to].writing => {
                inner.ways[to].writing = true;
                Some(Ok(true))
            }
            _ if hasty => Some(Ok(false)),
            _ => None,
        })?;
        if !mine {
            return Ok(0);
        }
        let (mut end, mut through) = (0, false);
        let mut work = || {
            let mut done = 0;
            loop {
                piece.clear();
                piece.resize((length - done).min(MOST), 0);
                next(&mut piece)?;
                let mut rest = &piece[..];
                while !rest.is_empty() || link.messages {
                    let mut waited = false;
                    let count = link.until(|inner| {
                        let waited = core::mem::replace(&mut waited, true);
                        if gone(inner) {
                            return Some(Err(if waited { Status::PIPE_BROKEN } else { Status::PIPE_CLOSING }));
                        }
                        let way = &mut inner.ways[to];
                        // Wer nie wartet, schreibt alles oder nichts.
                        if hasty && done == 0 && way.payload + length > way.room {
                            return Some(Ok(None));
                        }
                        let count = match link.messages {
                            true if way.free() < HEAD + rest.len() => return hasty.then_some(Ok(None)),
                            true => rest.len(),
                            false => match way.free().min(rest.len()) {
                                0 => return hasty.then_some(Ok(None)),
                                count => count,
                            },
                        };
                        way.put(link.messages, &rest[..count], author);
                        end = way.end()[1];
                        feed(way, &mut inner.seats[to], link.messages);
                        through = way.has_passed(end);
                        Some(Ok(Some(count)))
                    })?;
                    let Some(count) = count else { return Ok(done) };
                    link.changed.signal();
                    requests::refresh(&link);
                    rest = &rest[count..];
                    done += count;
                    if link.messages {
                        break;
                    }
                }
                if done == length {
                    return Ok(done);
                }
            }
        };
        let result = work();
        link.inner.lock().ways[to].writing = false;
        link.changed.signal();
        if result.is_ok() && length > 0 && !hasty && !through {
            // Hat der Leser genug gelesen und dann geschlossen, ist es trotzdem gelungen.
            link.wait(|inner| match () {
                _ if inner.ways[to].has_passed(end) => Some(Ok(())),
                _ if inner.cut => Some(Err(Status::PIPE_DISCONNECTED)),
                _ => gone(inner).then_some(Err(Status::PIPE_BROKEN)),
            })?;
        }
        result
    }
    /// Wartet, bis die andere Seite alles gelesen hat.
    pub fn flush(&self) -> Result<(), Status> {
        let to = 1 - self.side;
        let mut waited = false;
        self.link()?.until(|inner| match () {
            // Was beim Schließen verschwand, hat niemand gelesen.
            _ if core::mem::replace(&mut waited, true) && inner.ways[to].lost.is_some() => Some(Err(Status::PIPE_BROKEN)),
            _ if inner.ways[to].is_empty() && inner.writes[self.side].is_empty() => Some(Ok(())),
            _ if !inner.open[to] => Some(Err(Status::PIPE_BROKEN)),
            _ => None,
        })
    }

    /// Der Server wartet auf einen Client.
    pub fn listen(&self) -> Result<(), Status> {
        let instance = match &self.place {
            Place::Server(instance) => instance,
            // Die Leseseite aus `pair` ist ein Server, der seinen Client schon hat.
            Place::Link(link) if self.name.is_none() && self.side == SERVER => {
                let open = link.inner.lock().open[CLIENT];
                return Err(if open { Status::PIPE_CONNECTED } else { Status::PIPE_CLOSING });
            }
            Place::Link(_) => return Err(Status::INVALID_DEVICE_REQUEST),
        };
        self.may_wait()?;
        self.noted(|| self.listen_now(instance))
    }
    fn listen_now(&self, instance: &Instance) -> Result<(), Status> {
        let (mut waited, hasty) = (false, self.hasty.load(Relaxed));
        loop {
            let (started, turn) = {
                // Gegen `wait_free`: Dort darf zwischen Nachsehen und Merken nichts frei werden.
                let _names = NAMES.lock();
                let mut stage = instance.stage.lock();
                let started = match &*stage {
                    Stage::Connected(_) if waited => return Ok(()),
                    Stage::Connected(link) => {
                        let gone = !link.inner.lock().open[CLIENT];
                        return Err(if gone { Status::PIPE_CLOSING } else { Status::PIPE_CONNECTED });
                    }
                    Stage::Resting if waited => return Err(Status::PIPE_DISCONNECTED),
                    Stage::Resting => {
                        *stage = Stage::Listening(Queue::new());
                        true
                    }
                    Stage::Listening(_) if hasty => return Err(Status::PIPE_LISTENING),
                    Stage::Listening(_) => false,
                };
                (started, instance.changed.turn())
            };
            if started {
                FREE.signal();
                if hasty {
                    return Ok(());
                }
            }
            waited = true;
            if !instance.changed.wait_change(turn, FOREVER) {
                return Err(Status::CANCELLED);
            }
        }
    }
    /// Trennt den Client. Was er noch nicht gelesen hat, ist verloren.
    pub fn disconnect(&self) -> Result<(), Status> {
        let Place::Server(instance) = &self.place else { return Err(Status::INVALID_DEVICE_REQUEST) };
        let old = core::mem::replace(&mut *instance.stage.lock(), Stage::Resting);
        instance.changed.signal();
        match old {
            Stage::Connected(link) => link.cut(),
            Stage::Listening(waiting) => requests::answer(waiting, Status::PIPE_DISCONNECTED),
            Stage::Resting => return Err(Status::PIPE_DISCONNECTED),
        }
        requests::drain();
        Ok(())
    }

    /// Nummern der Prozesse, die verbunden haben: Server, Client
    /// `\Name`, oder leer
    pub fn path(&self) -> Vec<u16> {
        let shown = self.name.as_ref().map_or(&[][..], |name| &name.shown);
        let slash = (!shown.is_empty()).then_some(u16::from(b'\\'));
        slash.into_iter().chain(shown.iter().copied()).collect()
    }
    pub fn processes(&self) -> Result<[u32; 2], Status> {
        Ok(self.link()?.processes)
    }
    /// Wer sich beim Server gemeldet hat. Beides stand fest, als die Verbindung entstand, auch wenn sie danach jemand geerbt hat.
    pub fn client(&self) -> Result<[u32; 3], Status> {
        let link = self.link()?;
        if self.side == SERVER { Ok([link.processes[CLIENT], link.rank, link.account]) } else { Err(Status::INVALID_PARAMETER) }
    }
    /// In wessen Namen der Server jetzt handeln könnte, samt der Stufe dafür
    pub fn guise(&self) -> Result<Token, Status> {
        if self.side != SERVER {
            return Err(Status::INVALID_DEVICE_REQUEST);
        }
        let link = self.link().map_err(|_| Status::CANNOT_IMPERSONATE)?;
        let heard = match &link.guise.fixed {
            Some(fixed) => Some(fixed.clone()),
            None => link.inner.lock().ways[SERVER].heard.clone(),
        };
        let token = heard.ok_or(Status::CANNOT_IMPERSONATE)?;
        Ok(token.acting(Some(link.guise.level.min(token.acting.unwrap_or(link.guise.level)))))
    }
    /// FILE_PIPE_LOCAL_INFORMATION
    pub fn info(&self) -> [u32; 10] {
        let link = self.link().ok();
        let (how, count) = match &self.place {
            Place::Server(instance) => (instance.name.how, NAMES.lock().get(&instance.name.text).map_or(1, |offer| offer.instances.len())),
            Place::Link(link) => (link.how, 1),
        };
        let (state, waiting, free) = match (&link, &self.place) {
            (Some(link), _) => {
                let inner = link.inner.lock();
                let state = if inner.open[1 - self.side] { PIPE_CONNECTED_STATE } else { PIPE_CLOSING_STATE };
                (state, inner.ways[self.side].payload, {
                    let way = &inner.ways[1 - self.side];
                    way.room.saturating_sub(way.payload)
                })
            }
            (None, Place::Server(instance)) if matches!(*instance.stage.lock(), Stage::Listening(_)) => (PIPE_LISTENING_STATE, 0, 0),
            _ => (PIPE_DISCONNECTED_STATE, 0, 0),
        };
        [how.messages.into(), how.direction, how.limit, count as u32, how.rooms[SERVER], waiting as u32,
            how.rooms[CLIENT], free as u32, state, if self.side == SERVER { 1 } else { 0 }]
    }
}

/// Nach dem Schließen: Wer das andere Ende hat, soll danach sofort sehen, was aus seinen Aufträgen wurde. Nie mit einer Sperre rufen.
pub fn settle() {
    requests::drain();
}

/// Der Schreiber sieht die volle Leitung und will warten. Genau dazwischen leert der wichtigere Leser sie, meldet das und
/// wartet selbst auf mehr. Ginge das Signal verloren, schliefen beide für immer.
#[cfg(feature = "selftest")]
pub fn test_signals() {
    // Ein Auftrag nimmt nach dem Schließen des Lesers nur zurück, was noch da ist.
    let mut way = Way::new(LEAST, 16).unwrap();
    way.put(false, &[1; 100], None);
    let end = way.end();
    way.clear();
    assert!(way.withdraw(false, end[0], 100) == [0; 2] && way.end() == end && way.has_passed(16) && !way.has_passed(17));
    let how = How { messages: false, direction: PIPE_DUPLEX, limit: 1, rooms: [LEAST as u32; 2], timeout: 0 };
    let link = Link::new(how, [0; 2], [0; 2], Guise::USUAL).unwrap();
    let (writer, done) = (link.clone(), Arc::new(Event::new(true)));
    let signal = done.clone();
    link.inner.lock().ways[CLIENT].bytes.resize(LEAST + BEYOND as usize, 0);
    let writing = scheduler::spawn("Schreiber", scheduler::NORMAL, move || {
        let mut reading = None;
        let result = writer.until(|inner| {
            if inner.ways[CLIENT].free() > 0 {
                return Some(Ok(()));
            }
            // Wartet auf die Sperre, die wir gerade halten, und läuft los, sobald wir sie freigeben.
            let reader = writer.clone();
            reading = scheduler::spawn("Leser", 14, move || {
                let take = || reader.until(|inner| match inner.ways[CLIENT].is_empty() {
                    false => Some(Ok(inner.ways[CLIENT].clear())),
                    true => (!inner.open[SERVER]).then_some(Err(Status::PIPE_BROKEN)),
                });
                assert!(take().is_ok());
                reader.changed.signal();
                assert!(take().is_err());
            });
            None
        });
        assert!(result.is_ok());
        writer.close(SERVER);
        reading.unwrap().join();
        signal.signal();
    }).unwrap();
    assert!(done.wait(crate::time::now() + 2 * crate::time::SECOND), "Leitung hängt, ein Signal ging verloren");
    writing.join();
}
/// Alle Namen sind wieder weg. Für die Tests
#[cfg(feature = "selftest")]
pub fn is_quiet() -> bool {
    NAMES.lock().is_empty() && requests::is_quiet()
}
