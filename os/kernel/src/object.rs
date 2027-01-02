// SPDX-License-Identifier: GPL-2.0-or-later
//! Kernel-Objekte und Handles.
//!
//! Programme sehen nie Kernel-Adressen, sondern nur Nummern (Handles), die in ihrem
//! eigenen Prozess gelten. Jedes Handle merkt sich, was damit erlaubt ist. Mehr Rechte
//! als das Original kann eine Kopie nie bekommen.
use crate::{input::Tab, cpu, desktop::{Answer, Reply}, fat::{File, Watch}, job, memory::section::Section, network::{afd::Device, Opened}, pipe, process::{Process, Thread}, pseudo::Pseudo, registry::Key, scheduler::{self, Event, Mutex, MutexGuard}, security::{Maker, Token, CONTAINER_NAMES}, shares, sound::Stream, station::{Desk, Station}, timer::Timer};
use alloc::{collections::{BTreeMap, VecDeque}, sync::{Arc, Weak}, vec::Vec};
use nt::{access::*, Status};

/// Grenze pro Prozess, damit keiner den Kernel-Speicher füllt.
const MAX_HANDLES: usize = 16 * 1024;

/// Warteschlange für fertige Aufträge (I/O Completion Port). Programme verteilen damit
/// Arbeit auf mehrere Threads.
pub struct Completion {
    /// Einträge, und wie viele Plätze schon versprochen sind
    queue: Mutex<(VecDeque<[u64; 4]>, usize)>,
    /// Zählt mit, wie viele Einträge abgeholt werden können.
    ready: Event,
}
/// Ein Platz an einem Port. So kann das Ergebnis eines laufenden Auftrags nicht verloren gehen.
pub struct Slot(Arc<Completion>);
impl Slot {
    pub fn new(port: Arc<Completion>) -> Result<Self, Status> {
        port.reserve()?.1 += 1;
        Ok(Slot(port))
    }
    pub fn fill(self, entry: [u64; 4]) {
        self.0.queue.lock().0.push_back(entry);
        self.0.ready.release(1);
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.queue.lock().1 -= 1;
    }
}
impl Completion {
    const LIMIT: usize = 16 * 1024;

    pub fn new() -> Self {
        Completion { queue: Mutex::new((VecDeque::new(), 0)), ready: Event::semaphore(0, u32::MAX) }
    }
    /// Schafft Platz für einen weiteren neben den versprochenen.
    fn reserve(&self) -> Result<MutexGuard<'_, (VecDeque<[u64; 4]>, usize)>, Status> {
        let mut queue = self.queue.lock();
        let wanted = queue.1 + 1;
        if queue.0.len() + wanted > Self::LIMIT || queue.0.try_reserve(wanted).is_err() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        Ok(queue)
    }
    pub fn add(&self, entry: [u64; 4]) -> Result<(), Status> {
        self.reserve()?.0.push_back(entry);
        self.ready.release(1);
        Ok(())
    }
    /// Wie `remove`. `None` als Eintrag: Vorher kam `event`.
    pub fn remove_or(&self, event: &Event, deadline: u64) -> Option<Option<[u64; 4]>> {
        match scheduler::wait_several(&[&self.ready, event], false, deadline)? {
            0 => self.queue.lock().0.pop_front().map(Some),
            _ => Some(None),
        }
    }
    /// `None` bei Zeitablauf oder Ende des Programms.
    pub fn remove(&self, deadline: u64) -> Option<[u64; 4]> {
        self.ready.wait_program(deadline).then(|| self.queue.lock().0.pop_front())?
    }
}

/// Mutex: gehört dem Thread, der ihn nimmt. Der darf ihn mehrmals nehmen, und endet er,
/// ohne ihn zurückzugeben, erfährt es der nächste.
pub struct Mutant {
    /// Gesetzt, solange er niemandem gehört.
    free: Event,
    holder: Mutex<Holder>,
}
/// So viele darf ein Thread gleichzeitig haben.
const MAX_HELD: usize = 8192;
struct Holder {
    thread: u32,
    depth: u32,
    abandoned: bool,
}
impl Mutant {
    pub fn new(owner: Option<&Thread>) -> Result<Arc<Self>, Status> {
        let holder = Mutex::new(Holder { thread: 0, depth: 0, abandoned: false });
        let mutant = Arc::new(Mutant { free: Event::semaphore(owner.is_none().into(), 1), holder });
        if let Some(thread) = owner {
            Self::prepare(thread, 1)?;
            mutant.take(thread);
        }
        Ok(mutant)
    }
    /// Schafft Platz für `count` weitere. Vor dem Warten, danach gäbe es kein Zurück mehr.
    pub fn prepare(thread: &Thread, count: usize) -> Result<(), Status> {
        let mut mutants = thread.mutants.lock();
        if mutants.len() + count > mutants.capacity().min(MAX_HELD) {
            // Alle Handles zu, dann kommt niemand mehr an ihn heran.
            mutants.retain(|mutant| Arc::strong_count(mutant) > 1);
        }
        if mutants.len() + count > MAX_HELD {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        mutants.try_reserve(count).map_err(|_| Status::NO_MEMORY)
    }
    pub fn is_held_by(&self, thread: &Thread) -> bool {
        self.holder.lock().thread == thread.id
    }
    /// Wie oft ihn noch jemand nehmen darf (1 oder weniger), und ob der letzte Besitzer ihn liegen ließ
    pub fn state(&self) -> (i32, bool) {
        let holder = self.holder.lock();
        (1i32.wrapping_sub_unsigned(holder.depth), holder.abandoned)
    }
    /// Der Besitzer nimmt ihn noch einmal.
    pub fn again(&self) -> Result<(), Status> {
        let mut holder = self.holder.lock();
        holder.depth = holder.depth.checked_add(1).ok_or(Status::MUTANT_LIMIT_EXCEEDED)?;
        Ok(())
    }
    /// Nach `prepare` und erfolgreichem Warten auf `free`. Liefert, ob der letzte Besitzer ihn liegen ließ.
    pub fn take(self: &Arc<Self>, thread: &Thread) -> bool {
        thread.mutants.lock().push(self.clone());
        let mut holder = self.holder.lock();
        (holder.thread, holder.depth) = (thread.id, 1);
        core::mem::take(&mut holder.abandoned)
    }
    /// Liefert, wie oft er noch genommen war.
    pub fn release(self: &Arc<Self>, thread: &Thread) -> Result<u32, Status> {
        let depth = {
            let mut holder = self.holder.lock();
            if holder.thread != thread.id {
                return Err(Status::MUTANT_NOT_OWNED);
            }
            holder.depth -= 1;
            if holder.depth == 0 {
                holder.thread = 0;
            }
            holder.depth
        };
        if depth == 0 {
            thread.mutants.lock().retain(|other| !Arc::ptr_eq(other, self));
            self.free.signal();
        }
        Ok(depth)
    }
    /// Sein Besitzer ist am Ende.
    pub fn abandon(&self) {
        *self.holder.lock() = Holder { thread: 0, depth: 0, abandoned: true };
        self.free.signal();
    }
}

/// Ordner für Namen, etwa einer für alles, was zu einer Installation von Git gehört
pub struct Folder {
    /// Ab dem gemeinsamen Ordner, mit `\\` am Ende. Leer: der gemeinsame Ordner selbst
    pub path: Vec<u16>,
}
/// Ein Name, hinter dem ein Text steckt
pub struct Link {
    pub target: Vec<u16>,
}

/// Objekte, die sich Programme über einen Namen teilen. Sie leben, solange jemand ein Handle hat.
struct Named {
    object: Shared,
    maker: Maker,
}
enum Shared {
    Event(Weak<Event>),
    Semaphore(Weak<Event>),
    Mutant(Weak<Mutant>),
    Timer(Weak<Timer>),
    Job(Weak<job::Access>),
    Section(Weak<Section>),
    Folder(Weak<Folder>),
    Link(Weak<Link>),
}
impl Shared {
    fn of(object: &Object) -> Option<Self> {
        Some(match object {
            Object::Event(event) => Shared::Event(Arc::downgrade(event)),
            Object::Semaphore(event) => Shared::Semaphore(Arc::downgrade(event)),
            Object::Mutant(mutant) => Shared::Mutant(Arc::downgrade(mutant)),
            Object::Timer(timer) => Shared::Timer(Arc::downgrade(timer)),
            Object::Job(job) => Shared::Job(Arc::downgrade(job)),
            Object::Section(section) => Shared::Section(Arc::downgrade(section)),
            Object::Folder(folder) => Shared::Folder(Arc::downgrade(folder)),
            Object::Link(link) => Shared::Link(Arc::downgrade(link)),
            _ => return None,
        })
    }
    fn get(&self) -> Option<Object> {
        match self {
            Shared::Event(event) => event.upgrade().map(Object::Event),
            Shared::Semaphore(event) => event.upgrade().map(Object::Semaphore),
            Shared::Mutant(mutant) => mutant.upgrade().map(Object::Mutant),
            Shared::Timer(timer) => timer.upgrade().map(Object::Timer),
            Shared::Job(job) => job.upgrade().map(Object::Job),
            Shared::Section(section) => section.upgrade().map(Object::Section),
            Shared::Folder(folder) => folder.upgrade().map(Object::Folder),
            Shared::Link(link) => link.upgrade().map(Object::Link),
        }
    }
}
struct Names {
    all: BTreeMap<Vec<u16>, Named>,
    /// Ab so vielen wird aufgeräumt.
    full: usize,
}
static NAMES: Mutex<Names> = Mutex::new(Names { all: BTreeMap::new(), full: 64 });

/// Wer in einem Container steckt, hat eigene Namen.
fn scoped(name: &[u16], token: &Token) -> Option<Vec<u16>> {
    token.container.as_ref().map(|container| [&container.names()[..], name].concat())
}
/// Objekt mit diesem Namen, falls es noch lebt, und ob er daran etwas ändern darf
pub fn find_named(name: &[u16], token: &Token) -> Result<(Object, bool), Status> {
    let scoped = scoped(name, token);
    let names = NAMES.lock();
    let find = |name: &[u16]| names.all.get(name).and_then(|named| Some((named, named.object.get()?)));
    let (named, object) = match find(scoped.as_deref().unwrap_or(name)) {
        Some(found) => found,
        // Wie bei Windows sucht er danach draußen, und dort hat er nichts verloren.
        None if scoped.is_some() && find(name).is_some() => return Err(Status::ACCESS_DENIED),
        None => return Err(Status::OBJECT_NAME_NOT_FOUND),
    };
    if !named.maker.admits(token) {
        return Err(Status::ACCESS_DENIED);
    }
    Ok((object, named.maker.lets_change(token)))
}
/// Liegt der Name in einem Ordner, muss es den geben, und wer dort etwas anlegt (`adds`), muss darin etwas ändern dürfen.
pub fn check_folder(name: &[u16], adds: bool, token: &Token) -> Result<(), Status> {
    let is_end = |&c: &u16| c == u16::from(b'\\');
    let Some(end) = name.iter().rposition(is_end) else { return Ok(()) };
    // Die Ordner der Container legt niemand an, es gibt sie immer.
    let containers: Vec<u16> = CONTAINER_NAMES.encode_utf16().collect();
    if name.strip_prefix(&containers[..]).is_some_and(|rest| rest.iter().position(is_end) == rest.iter().rposition(is_end)) {
        return Ok(());
    }
    match find_named(&name[..end], token) {
        Ok((Object::Folder(_), may_change)) if may_change || !adds => Ok(()),
        Ok((Object::Folder(_), _)) | Err(Status::ACCESS_DENIED) => Err(Status::ACCESS_DENIED),
        _ => Err(Status::OBJECT_PATH_NOT_FOUND),
    }
}
/// Die Einträge eines Ordners ab Nummer `at`: Name darin und Art, solange `take` noch einen will. Was `token` nicht öffnen dürfte, kommt
/// nicht vor.
pub fn list(folder: &Folder, at: u32, token: &Token, mut take: impl FnMut(&[u16], &'static str) -> bool) {
    let start = scoped(&folder.path, token).unwrap_or_else(|| folder.path.clone());
    let names = NAMES.lock();
    let inside = names.all.range(start.clone()..).map_while(|(name, named)| Some((name.strip_prefix(&start[..])?, named)));
    inside.filter(|(name, named)| !name.contains(&u16::from(b'\\')) && named.maker.admits(token))
        .filter_map(|(name, named)| Some((name, named.object.get()?.kind()))).skip(at as usize).all(|(name, kind)| take(name, kind));
}
/// Unter welchem Namen es eingetragen ist
fn name_of(object: &Object) -> Option<Vec<u16>> {
    let same = |shared: &Shared| match (shared, object) {
        (Shared::Event(a), Object::Event(b)) | (Shared::Semaphore(a), Object::Semaphore(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Shared::Mutant(a), Object::Mutant(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Shared::Timer(a), Object::Timer(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Shared::Job(a), Object::Job(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Shared::Section(a), Object::Section(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Shared::Folder(a), Object::Folder(b)) => a.as_ptr() == Arc::as_ptr(b),
        (Shared::Link(a), Object::Link(b)) => a.as_ptr() == Arc::as_ptr(b),
        _ => false,
    };
    NAMES.lock().all.iter().find(|(_, named)| same(&named.object)).map(|(name, _)| name.clone())
}
/// Trägt ein neues Objekt ein. Gibt es den Namen schon, kommt das vorhandene zurück.
pub fn add_named(name: &[u16], new: &Object, token: &Token) -> Result<Option<(Object, bool)>, Status> {
    let inside = scoped(name, token);
    loop {
        match find_named(name, token) {
            Err(Status::OBJECT_NAME_NOT_FOUND) => {}
            Err(Status::ACCESS_DENIED) if inside.is_some() => {} // Der Name gilt draußen, hier drinnen ist er frei.
            other => return other.map(Some),
        }
        // Mit fremden Einschränkungen kommt er auch in den Ordner der Namen nicht.
        if !token.limits.is_empty() && !token.limits.contains(&token.user) {
            return Err(Status::ACCESS_DENIED);
        }
        let mut names = NAMES.lock();
        let name = inside.as_deref().unwrap_or(name);
        if names.all.get(name).is_some_and(|named| named.object.get().is_some()) {
            continue; // Gerade war jemand schneller.
        }
        if names.all.len() >= names.full {
            names.all.retain(|_, named| named.object.get().is_some());
            names.full = (2 * names.all.len()).max(64);
        }
        let object = Shared::of(new).ok_or(Status::OBJECT_TYPE_MISMATCH)?;
        names.all.insert(name.into(), Named { object, maker: Maker::of(token) });
        return Ok(None);
    }
}

#[derive(Clone)]
pub enum Object {
    Process(Arc<Process>),
    Thread(Arc<Thread>),
    Event(Arc<Event>),
    Semaphore(Arc<Event>),
    Mutant(Arc<Mutant>),
    Timer(Arc<Timer>),
    /// Gruppe von Prozessen
    Job(Arc<job::Access>),
    Completion(Arc<Completion>),
    Token(Arc<Token>),
    /// Gemeinsamer Speicher oder abgebildete Datei
    Section(Arc<Section>),
    /// Datei oder Verzeichnis
    File(Arc<File>),
    /// Datei oder Verzeichnis auf einem anderen Rechner
    Share(Arc<shares::File>),
    /// Schlüssel der Registry
    Key(Arc<Key>),
    /// Meldet Änderungen in einem Ordner.
    Watch(Arc<Watch>),
    /// Daten an ein anderes Fenster: beim Absender die Antwort, beim Empfänger das Recht zu antworten
    Reply(Arc<Reply>),
    Answer(Arc<Answer>),
    Socket(Arc<Opened>),
    /// `\Device\Afd`, meldet, was an Anschlüssen los ist
    Afd(Arc<Device>),
    /// Ein Ende einer Leitung zwischen Programmen
    Pipe(Arc<pipe::End>),
    /// Ton eines Programms
    Sound(Arc<Stream>),
    Ear(Arc<crate::sound::ear::Ear>),
    /// Fensterstation
    Station(Arc<Station>),
    Desk(Arc<Desk>),
    Folder(Arc<Folder>),
    Link(Arc<Link>),
    /// A console nobody sees, for a program that shows it itself
    Pseudo(Arc<Pseudo>),
    /// Ort aller Pipes mit Namen. Hier fragt man nach, ob eine frei ist.
    Pipes,
    /// Textausgabe und Eingabezeile
    /// Mit dem Tab, wenn es dessen Eingabe ist. Darauf kann man warten.
    Console(Option<Arc<Tab>>),
    /// `NUL`: schluckt alles, liefert nichts
    Null,
}

impl Object {
    /// Alle Rechte dieser Objektart, dann die für allgemeines Lesen, Schreiben, Ausführen.
    pub fn rights(&self) -> (u32, u32, u32, u32) {
        match self {
            Object::Process(_) => (PROCESS_ALL, 0x2_0410, 0x2_0beb, 0x12_1001),
            Object::Thread(_) => (THREAD_ALL, 0x2_0048, 0x2_0437, 0x12_0800),
            Object::Event(_) => (EVENT_ALL, 0x2_0001, 0x2_0002, 0x12_0000),
            Object::Semaphore(_) => (SEMAPHORE_ALL, 0x2_0001, 0x2_0002, 0x12_0000),
            Object::Job(_) => (nt::job::JOB_ALL, 0x2_0004, 0x2_000b, 0x12_0000),
            Object::Mutant(_) => (MUTANT_ALL, 0x2_0001, 0x2_0000, 0x12_0000),
            Object::Timer(_) => (TIMER_ALL, 0x2_0001, 0x2_0002, 0x12_0000),
            Object::Completion(_) => (IO_COMPLETION_ALL, 0x2_0001, 0x2_0002, 0x12_0000),
            Object::Token(_) => (TOKEN_ALL, 0x2_001a, 0x2_01e0, 0x2_0000),
            Object::Key(_) => (nt::registry::ALL, 0x2_0019, 0x2_0006, 0x2_0019),
            Object::Section(_) => (SECTION_ALL, 0x2_0005, 0x2_0002, 0x2_0008),
            Object::Socket(_) | Object::Sound(_) | Object::Ear(_) => (SYNCHRONIZE | FILE_READ_DATA | FILE_WRITE_DATA, FILE_READ_DATA, FILE_WRITE_DATA, SYNCHRONIZE),
            Object::Station(_) => (0xf_037f, 0x2_0303, 0x2_001c, 0x2_0060),
            Object::Desk(_) => (0xf_01ff, 0x2_0041, 0x2_00be, 0x2_0100),
            Object::Answer(_) => (FILE_WRITE_DATA, 0, FILE_WRITE_DATA, 0),
            Object::Folder(_) => (DIRECTORY_ALL, 0x2_0003, 0x2_000c, 0x2_0003),
            Object::Link(_) => (SYMBOLIC_LINK_ALL, 0x2_0001, 0x2_0000, 0x2_0001),
            Object::Pseudo(_) => (FILE_ALL, 0, 0, 0),
            Object::Watch(_) | Object::Reply(_) => (SYNCHRONIZE | FILE_READ_DATA, FILE_READ_DATA, 0, SYNCHRONIZE),
            Object::File(_) | Object::Share(_) | Object::Pipe(_) | Object::Pipes | Object::Afd(_) | Object::Console(_) | Object::Null => (FILE_ALL, 0x12_0089, 0x12_0116, 0x12_00a0),
        }
    }

    /// So nennt Windows diese Art. Was es dort nicht gibt, gilt als Datei, wie dort jedes Gerät.
    pub fn kind(&self) -> &'static str {
        match self {
            Object::Process(_) => "Process",
            Object::Thread(_) => "Thread",
            Object::Event(_) => "Event",
            Object::Semaphore(_) => "Semaphore",
            Object::Mutant(_) => "Mutant",
            Object::Timer(_) => "Timer",
            Object::Job(_) => "Job",
            Object::Completion(_) => "IoCompletion",
            Object::Token(_) => "Token",
            Object::Key(_) => "Key",
            Object::Section(_) => "Section",
            Object::Station(_) => "WindowStation",
            Object::Desk(_) => "Desktop",
            Object::Folder(_) => "Directory",
            Object::Link(_) => "SymbolicLink",
            _ => "File",
        }
    }
    /// Kennzeichen, die Windows beim Öffnen dieser Art ablehnt. An echtem Windows gemessen.
    pub fn refused_flags(&self) -> u32 {
        match self.kind() {
            "Job" => 0,
            "File" => 0x130,
            "IoCompletion" => 0x110,
            "Process" | "Thread" => 0xb0,
            _ => 0x100,
        }
    }
    /// Dasselbe Objekt, nicht nur eines mit demselben Inhalt
    pub fn is(&self, other: &Object) -> bool {
        macro_rules! same {
            ($($kind:ident)*) => { match (self, other) {
                $((Object::$kind(a), Object::$kind(b)) => Arc::ptr_eq(a, b),)*
                (Object::Job(a), Object::Job(b)) => Arc::ptr_eq(&a.0, &b.0),
                (Object::Pipes, Object::Pipes) | (Object::Console(_), Object::Console(_)) | (Object::Null, Object::Null) => true,
                _ => false,
            } };
        }
        same!(Process Thread Event Semaphore Mutant Timer Completion Token Section File Key Watch Reply Answer Socket Afd Pipe Sound Station Desk Folder Link Pseudo)
    }
    /// Voller Name im Kernel. Den einer Datei kennt nur ihr Laufwerk.
    pub fn name(&self) -> Option<Vec<u16>> {
        let device = |name: &str| Some(name.encode_utf16().collect());
        match self {
            Object::Null => device(r"\Device\Null"),
            Object::Key(key) => Some(key.name()),
            Object::Pipes => device(r"\Device\NamedPipe"),
            Object::Afd(_) | Object::Socket(_) => device(r"\Device\Afd"),
            Object::Pipe(end) => Some(r"\Device\NamedPipe".encode_utf16().chain(end.path()).collect()),
            _ => {
                let name = name_of(self)?;
                let (folder, name) = if name.starts_with(&"Global\\".encode_utf16().collect::<Vec<_>>()) { (r"\BaseNamedObjects\", &name[7..]) } else { (r"\Sessions\1\BaseNamedObjects\", &name[..]) };
                Some(folder.encode_utf16().chain(name.iter().copied()).collect())
            }
        }
    }

    /// Übersetzt allgemeine Wünsche in die Rechte dieser Objektart.
    pub fn access(&self, wanted: u32) -> Result<u32, Status> {
        let (all, read, write, execute) = self.rights();
        let mut access = wanted & 0x1ff_ffff;
        if wanted & (GENERIC_ALL | MAXIMUM_ALLOWED) != 0 {
            access |= all;
        }
        if wanted & GENERIC_READ != 0 {
            access |= read;
        }
        if wanted & GENERIC_WRITE != 0 {
            access |= write;
        }
        if wanted & GENERIC_EXECUTE != 0 {
            access |= execute;
        }
        // Das umfassendere Recht schließt das eingeschränkte ein.
        if matches!(self, Object::Process(_)) && access & PROCESS_QUERY_INFORMATION != 0 {
            access |= PROCESS_QUERY_LIMITED;
        }
        if matches!(self, Object::Thread(_)) && access & THREAD_QUERY_INFORMATION != 0 {
            access |= THREAD_QUERY_LIMITED;
        }
        if access & !all != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        Ok(access)
    }

    /// Wie `access`, wenn das Handle neu entsteht oder kopiert wird: Einzelrechte, die es bei dieser Art nicht gibt, fallen
    /// weg, statt alles scheitern zu lassen. So macht es Windows. Mehr Rechte gibt das niemandem.
    pub fn access_to_new(&self, wanted: u32) -> Result<u32, Status> {
        self.access(wanted & (self.rights().0 | !0xffff))
    }

    /// Wie `access` für jemanden, der hier nichts ändern darf. Fragt er nach allem, was geht, bekommt er nur das.
    pub fn access_to_look(&self, wanted: u32) -> Result<u32, Status> {
        let (_, read, _, execute) = self.rights();
        let (look, full) = (read | execute | SYNCHRONIZE, self.access(wanted)?);
        match wanted & !MAXIMUM_ALLOWED {
            0 => Ok(full & look),
            _ if full & !look == 0 => Ok(full),
            _ => Err(Status::ACCESS_DENIED),
        }
    }

    /// Stationen und Desktops haben ihren eigenen Aufruf zum Schließen.
    pub fn is_place(&self) -> bool {
        matches!(self, Object::Station(_) | Object::Desk(_))
    }

    /// Worauf man bei diesem Objekt warten kann.
    pub fn event(&self) -> Option<&Event> {
        match self {
            Object::Process(process) => Some(&process.finished),
            Object::Thread(thread) => Some(&thread.finished),
            Object::Event(event) | Object::Semaphore(event) => Some(event),
            Object::Mutant(mutant) => Some(&mutant.free),
            Object::Timer(timer) => Some(&timer.over),
            Object::Job(job) => Some(&job.0.over),
            Object::Watch(watch) => Some(&watch.event),
            Object::Reply(reply) => Some(&reply.done),
            Object::Pipe(end) => Some(&end.ready),
            Object::Console(Some(tab)) => Some(&tab.pending),
            Object::Completion(_) | Object::Token(_) | Object::Key(_) | Object::Section(_) | Object::File(_) | Object::Share(_) | Object::Console(None)
                | Object::Null | Object::Station(_) | Object::Desk(_) | Object::Answer(_) | Object::Socket(_) | Object::Sound(_) | Object::Ear(_) | Object::Pipes | Object::Afd(_)
                | Object::Folder(_) | Object::Link(_) | Object::Pseudo(_) => None,
        }
    }
}

struct Entry {
    object: Object,
    access: u32,
    /// Bekommen Programme mit, die dieses hier startet, wenn es das will.
    inherit: bool,
}

/// Handles eines Prozesses.
pub struct Handles {
    /// `None`, sobald der Prozess endet. Danach kommt nichts Neues mehr dazu.
    entries: Option<BTreeMap<u32, Entry>>,
    next: u32,
}

impl Handles {
    pub const fn new() -> Self {
        Handles { entries: Some(BTreeMap::new()), next: 1 }
    }

    pub fn insert(&mut self, object: Object, access: u32, inherit: bool) -> Result<u64, Status> {
        let entries = self.entries.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
        if entries.len() >= MAX_HANDLES {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        // Reihum vergeben: Ein versehentlich weiterbenutztes altes Handle trifft so
        // möglichst lange kein fremdes Objekt.
        while entries.contains_key(&self.next) {
            self.next = self.next % MAX_NUMBER + 1;
        }
        let number = self.next;
        self.next = number % MAX_NUMBER + 1;
        entries.insert(number, Entry { object, access, inherit });
        Ok(u64::from(number) * 4)
    }

    /// Objekt und erlaubte Zugriffe.
    pub fn get(&self, handle: u64) -> Result<(Object, u32), Status> {
        let entry = self.entries.as_ref().and_then(|e| e.get(&number(handle)?));
        let entry = entry.ok_or(Status::INVALID_HANDLE)?;
        cpu::barrier();
        Ok((entry.object.clone(), entry.access))
    }

    /// Tabelle für ein neues Programm: alles Vererbbare unter derselben Nummer. `only` schränkt das ein und muss dann ganz
    /// aus vererbbaren Handles bestehen.
    pub fn inherited(&self, only: Option<&[u64]>) -> Result<Self, Status> {
        for &handle in only.into_iter().flatten() {
            let entry = self.entries.as_ref().and_then(|e| e.get(&number(handle)?));
            entry.filter(|entry| entry.inherit).ok_or(Status::INVALID_PARAMETER)?;
        }
        let wanted = |at: u32| only.is_none_or(|only| only.iter().any(|&handle| number(handle) == Some(at)));
        let entries = self.entries.iter().flatten().filter(|&(&at, entry)| entry.inherit && wanted(at))
            .map(|(&number, Entry { object, access, .. })| {
                (number, Entry { object: object.clone(), access: *access, inherit: true })
            }).collect();
        Ok(Handles { entries: Some(entries), next: self.next })
    }
    pub fn inherits(&mut self, handle: u64) -> Result<&mut bool, Status> {
        let entry = self.entries.as_mut().and_then(|e| e.get_mut(&number(handle)?));
        entry.map(|entry| &mut entry.inherit).ok_or(Status::INVALID_HANDLE)
    }

    /// Die ersten `most` Handles, aufsteigend
    pub fn list(&self, most: usize) -> impl Iterator<Item = u32> + '_ {
        self.entries.iter().flatten().map(|(&number, _)| 4 * number).take(most)
    }
    pub fn count(&self) -> usize {
        self.entries.as_ref().map_or(0, BTreeMap::len)
    }
    /// Hält eines davon diese Datei offen, auch über einen Abschnitt? `except` zählt nicht mit.
    pub fn uses(&self, file: &File, except: Option<u32>) -> bool {
        self.entries.iter().flatten().filter(|&(&handle, _)| Some(handle) != except).any(|(_, entry)| match &entry.object {
            Object::File(own) => own.is_same(file),
            Object::Section(section) => section.is_of(file),
            _ => false,
        })
    }

    /// Der Aufrufer lässt das Objekt erst fallen, wenn die Tabelle nicht mehr gesperrt ist.
    pub fn remove(&mut self, handle: u64) -> Result<Object, Status> {
        let entry = self.entries.as_mut().and_then(|e| e.remove(&number(handle)?));
        entry.map(|e| e.object).ok_or(Status::INVALID_HANDLE)
    }

    /// Schließt die Tabelle für immer. Wie bei `remove` erst nach dem Entsperren aufräumen.
    #[must_use]
    pub fn close(&mut self) -> impl Drop {
        self.entries.take().unwrap_or_default()
    }
}

const MAX_NUMBER: u32 = 0xff_ffff;

/// Handles sind Vielfache von 4, die unteren zwei Bits ignoriert NT.
pub fn number(handle: u64) -> Option<u32> {
    u32::try_from(handle / 4).ok()
}
