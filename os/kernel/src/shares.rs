// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien auf anderen Rechnern. Der Kernel spricht selbst SMB, siehe die Kiste `smb`, darum gehen Freigaben in jedem Programm.
//!
//! - Verbindungen gehören dem Benutzer und enden mit seiner Anmeldung. Kennwörter liegen nur im Speicher und werden beim Vergessen überschrieben.
//! - Ein Pfad allein meldet niemanden an. Zu einem Server geht nur etwas, wenn dieser Benutzer ihn vorher ausdrücklich verbunden hat, sonst
//!   verriete schon ein Bild in einer fremden Mail die Anmeldung.
//! - Von selbst verbindet er nur im selben Netz neu. Anderswo könnte unter derselben Adresse jemand Fremdes stehen.
//! - Antwortet ein Server nicht, endet der Zugriff nach `PATIENCE`, und alle weiteren scheitern eine Weile sofort.
//! - Programme in Containern, KI-Agenten und eingeschränkte Programme kommen an keine Freigabe.
use crate::{delivery::Binding, network::{self, line::Line}, process::Process, random, scheduler::Mutex, security::{Sid, Token}, time::{self, SystemTime, SECOND}};
use alloc::{collections::{BTreeMap, VecDeque}, format, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use krypto::Secret;
use nt::{access::*, net::SocketAddress, share::*, Status, *};
use smb::{Client, Error, Found, Info};

/// So lange darf ein Auftrag dauern.
const PATIENCE: u64 = 10 * SECOND;
/// Schließen ist nur eine Höflichkeit, darauf wartet niemand lange.
const FAREWELL: u64 = 2 * SECOND;
/// So lange gilt ein Server als weg, bevor es jemand wieder versucht.
const PAUSE: u64 = 15 * SECOND;
const MOST_SERVERS: usize = 16;
const MOST_PLACES: usize = 64;

struct Login {
    user: String,
    domain: String,
    password: Secret,
}
enum Link {
    Up { client: Client<Line>, number: u64 },
    /// Ab `again` darf es wieder jemand versuchen.
    Down { again: u64 },
}
pub struct Server {
    owner: Sid,
    name: String,
    address: SocketAddress,
    login: Mutex<Arc<Login>>,
    /// `SHARE_WAITS`, `SHARE_READY` oder `SHARE_LOST`. Zum Nachsehen, ohne auf jemanden zu warten, der gerade auf den Server wartet.
    state: AtomicU32,
    /// Ist die Verbindung verschlüsselt?
    sealed: AtomicBool,
    /// Das Netz, in dem der Benutzer ihn verbunden hat
    net: String,
    link: Mutex<Link>,
    /// Vergessen. Wer noch eine Datei davon hat, bekommt nichts mehr.
    gone: AtomicBool,
    /// Offene Dateien je Freigabe, klein geschrieben
    open: Mutex<BTreeMap<String, u32>>,
}
/// Eine Freigabe, die der Benutzer verbunden hat, vielleicht mit einem Buchstaben
struct Place {
    server: Arc<Server>,
    share: String,
    letter: Option<u8>,
}
static SERVERS: Mutex<Vec<Arc<Server>>> = Mutex::new(Vec::new());
static PLACES: Mutex<Vec<Place>> = Mutex::new(Vec::new());
static NUMBER: AtomicU64 = AtomicU64::new(1);

fn status(error: Error) -> Status {
    match error {
        Error::Lost => Status::NETWORK_NAME_DELETED,
        Error::Protocol | Error::Forged => Status::INVALID_NETWORK_RESPONSE,
        Error::Old => Status::NOT_SUPPORTED,
        Error::Guest => Status::LOGON_FAILURE,
        // Der Server darf nur Fehler nennen. Alles andere hätte im Kernel eine eigene Bedeutung.
        Error::Status(status) if status >> 28 == 0xc => Status(status),
        Error::Status(_) => Status::NOT_SUPPORTED,
    }
}
/// Woran das Netz zu erkennen ist, in dem der Rechner gerade hängt
fn here() -> String {
    network::place().map_or_else(String::new, |(mac, _)| mac.iter().map(|byte| format!("{byte:02x}")).collect())
}
fn same(a: &str, b: &str) -> bool {
    a.chars().flat_map(char::to_lowercase).eq(b.chars().flat_map(char::to_lowercase))
}

impl Server {
    fn dial(&self, login: &Login) -> Result<Client<Line>, Status> {
        let line = Line::open(self.address, time::now() + PATIENCE)?;
        let password = core::str::from_utf8(&login.password).map_err(|_| Status::INVALID_PARAMETER)?;
        let login = smb::Login { user: &login.user, domain: &login.domain, password };
        let mut random = |bytes: &mut [u8]| bytes.chunks_mut(8).for_each(|part| part.copy_from_slice(&random::next().to_le_bytes()[..part.len()]));
        Client::connect(line, &self.name, &login, SystemTime::now().0, &mut random).map_err(|error| match error {
            Error::Lost => Status::BAD_NETWORK_PATH,
            error => status(error),
        })
    }
    /// Erledigt etwas bei diesem Server. Mit `number` nur, solange es noch dieselbe Verbindung ist, sonst baut er sie notfalls auf.
    fn with<T>(&self, number: Option<u64>, limit: u64, mut work: impl FnMut(&mut Client<Line>, u64) -> Result<T, Error>) -> Result<T, Status> {
        let mut link = self.link.lock();
        for again in [true, false] {
            if self.gone.load(Relaxed) {
                return Err(Status::NETWORK_NAME_DELETED);
            }
            let was_up = matches!(&*link, Link::Up { .. });
            if let Link::Down { again } = *link {
                if number.is_some() {
                    return Err(Status::NETWORK_NAME_DELETED);
                }
                if time::now() < again || self.net != here() {
                    return Err(Status::BAD_NETWORK_PATH);
                }
                let login = self.login.lock().clone();
                let client = self.dial(&login);
                *link = match client {
                    Ok(client) => {
                        self.state.store(SHARE_READY, Relaxed);
                        self.sealed.store(client.is_sealed(), Relaxed);
                        Link::Up { client, number: NUMBER.fetch_add(1, Relaxed) }
                    }
                    Err(error) => {
                        // Auch ein falsches Kennwort: Sonst sperrt der Server das Konto, weil jedes Fenster es noch einmal versucht.
                        self.state.store(SHARE_LOST, Relaxed);
                        *link = Link::Down { again: time::now() + PAUSE };
                        return Err(error);
                    }
                };
            }
            let Link::Up { client, number: own } = &mut *link else { return Err(Status::NETWORK_NAME_DELETED) };
            if number.is_some_and(|number| number != *own) {
                return Err(Status::NETWORK_NAME_DELETED);
            }
            let begun = time::now();
            client.wire().until = begun + limit;
            match work(client, *own) {
                Err(error) if error.is_final() => {
                    // Nach langer Ruhe legt der Server auf. Das zeigt sich erst jetzt und sofort, dann genügt ein neuer Anlauf.
                    let retry = again && was_up && number.is_none() && error == Error::Lost && time::now() - begun < SECOND;
                    self.state.store(SHARE_LOST, Relaxed);
                    *link = Link::Down { again: if retry { 0 } else { time::now() + PAUSE } };
                    if !retry {
                        return Err(status(error));
                    }
                }
                result => return result.map_err(status),
            }
        }
        Err(Status::NETWORK_NAME_DELETED)
    }
    /// Keine neue Verbindung mehr, und die alte endet.
    fn end(&self) {
        self.gone.store(true, Relaxed);
        let mut link = self.link.lock();
        if let Link::Up { client, .. } = &mut *link {
            client.wire().until = time::now() + FAREWELL;
            let _ = client.logoff();
        }
        *link = Link::Down { again: u64::MAX };
        *self.login.lock() = Arc::new(Login { user: String::new(), domain: String::new(), password: Secret::new(&[]) });
    }
    fn count(&self, share: &str) -> u32 {
        let open = self.open.lock();
        if share.is_empty() { open.values().sum() } else { open.get(&share.to_lowercase()).copied().unwrap_or(0) }
    }
}

/// Darf dieses Token überhaupt an Freigaben?
fn admits(token: &Token) -> Result<(), Status> {
    if token.is_confined() { Err(Status::ACCESS_DENIED) } else { Ok(()) }
}
fn server_of(token: &Token, name: &str) -> Option<Arc<Server>> {
    SERVERS.lock().iter().find(|server| server.owner == token.user && same(&server.name, name)).cloned()
}

/// Wohin ein Pfad auf einer Freigabe zeigt
pub struct Target {
    server: Arc<Server>,
    share: String,
    path: Vec<u16>,
    /// Am Ende stand ein Schrägstrich, dann muss es ein Ordner sein.
    folder: bool,
}
/// `None`: Der Pfad liegt auf keiner Freigabe. Erwartet `Z:\…` oder `UNC\server\freigabe\…`.
pub fn target(path: &[u16], token: &Token) -> Option<Result<Target, Status>> {
    const NET: [u16; 4] = [b'U' as u16, b'N' as u16, b'C' as u16, b'\\' as u16];
    if path.len() >= 4 && path[..4].iter().map(|&unit| upper(unit)).eq(NET) {
        return Some((|| {
            admits(token)?;
            let mut parts = path[4..].splitn(3, |&unit| unit == b'\\'.into());
            let mut name = || String::from_utf16(parts.next().unwrap_or_default()).map_err(|_| Status::OBJECT_NAME_INVALID);
            let (server, share) = (name()?, name()?);
            let server = server_of(token, &server).ok_or(Status::BAD_NETWORK_PATH)?;
            if !is_name(&share) {
                return Err(Status::BAD_NETWORK_NAME);
            }
            let path = parts.next().unwrap_or_default();
            Ok(Target { server, share, folder: path.ends_with(&[b'\\'.into()]), path: inner(path)? })
        })());
    }
    let [letter, colon, rest @ ..] = path else { return None };
    let letter = u8::try_from(upper(*letter)).ok().filter(|_| *colon == u16::from(b':'))?;
    let (server, share) = PLACES.lock().iter().find(|place| place.letter == Some(letter) && place.server.owner == token.user)
        .map(|place| (place.server.clone(), place.share.clone()))?;
    Some(admits(token).and_then(|()| {
        let path = rest.strip_prefix(&[b'\\'.into()]).unwrap_or(rest);
        Ok(Target { server, share, folder: path.ends_with(&[b'\\'.into()]), path: inner(path)? })
    }))
}
/// Der Pfad in der Freigabe. Alles, was unterwegs etwas anderes bedeuten könnte, fällt durch.
fn inner(path: &[u16]) -> Result<Vec<u16>, Status> {
    let path = path.strip_suffix(&[b'\\'.into()]).unwrap_or(path);
    let is_bad = |&unit: &u16| unit < 32 || b"/:*?\"<>|".iter().any(|&bad| unit == bad.into());
    let dot = u16::from(b'.');
    if !path.is_empty() && path.split(|&unit| unit == b'\\'.into()).any(|part| part.is_empty() || part.iter().any(is_bad) || part == [dot] || part == [dot, dot]) {
        return Err(Status::OBJECT_NAME_INVALID);
    }
    Ok(path.to_vec())
}
/// Name eines Servers oder einer Freigabe
fn is_name(name: &str) -> bool {
    (1..=255).contains(&name.len()) && !name.chars().any(|c| c.is_control() || "\\/:*?\"<>|".contains(c)) && name != "." && name != ".."
}

/// Datei oder Ordner auf einer Freigabe
pub struct File {
    server: Arc<Server>,
    number: u64,
    file: smb::File,
    share: String,
    path: Mutex<Vec<u16>>,
    directory: bool,
    pub position: Mutex<u64>,
    /// Wie bei `fat::File`
    pub background: bool,
    pub mode: u32,
    pub binding: Mutex<Binding>,
    listing: Mutex<Listing>,
    deleted: AtomicBool,
}
#[derive(Default)]
pub struct Listing {
    /// Schon vom Server da, aber noch nicht beim Programm
    pub waiting: VecDeque<Found>,
    begun: bool,
    done: bool,
}
impl Drop for File {
    fn drop(&mut self) {
        let _ = self.server.with(Some(self.number), FAREWELL, |client, _| client.close(self.file));
        let mut open = self.server.open.lock();
        if let Some(count) = open.get_mut(&self.share.to_lowercase()) {
            *count = count.saturating_sub(1);
        }
    }
}
impl File {
    /// Liefert auch die Rechte am Handle und was geschah, mit denselben Nummern wie bei NT.
    pub fn open(target: Target, request: &crate::fat::Request) -> Result<(Self, u32, u32), Status> {
        const KEPT: u32 = FILE_DIRECTORY_FILE | FILE_NON_DIRECTORY_FILE | FILE_DELETE_ON_CLOSE | 2; // FILE_WRITE_THROUGH
        /// Alles, was geht: erst ganz, dann nur zum Ansehen
        const LOOK: u32 = 0x12_00a9;
        if target.folder && request.options & FILE_NON_DIRECTORY_FILE != 0 {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        let sample = crate::object::Object::Null; // hat dieselben Rechte wie eine Datei
        let (ways, count) = match request.access & MAXIMUM_ALLOWED != 0 {
            true => ([FILE_ALL, sample.access(request.access & !MAXIMUM_ALLOWED)? | LOOK], 2),
            false => ([sample.access(request.access)?; 2], 1),
        };
        let mut result = Err(Status::ACCESS_DENIED);
        for access in ways.into_iter().take(count) {
            // Ohne das Recht, die Merkmale zu lesen, gäbe es keine Größe. Das Handle selbst bekommt es dadurch nicht.
            let open = smb::Open { access: access | FILE_READ_ATTRIBUTES, attributes: request.attributes & 0x27, share: request.share & 7,
                disposition: request.disposition, options: request.options & KEPT | if target.folder { FILE_DIRECTORY_FILE } else { 0 } };
            result = target.server.with(None, PATIENCE, |client, number| {
                let tree = client.tree(&target.share)?;
                client.open(tree, &target.path, &open).map(|opened| (opened, number))
            }).map(|found| (found, access));
            if !matches!(result, Err(Status::ACCESS_DENIED)) {
                break;
            }
        }
        let ((opened, number), access) = result?;
        let Target { server, share, path, .. } = target;
        *server.open.lock().entry(share.to_lowercase()).or_insert(0) += 1;
        let (directory, positioned) = (opened.info.attributes & FILE_ATTRIBUTE_DIRECTORY != 0, request.options & (FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT) != 0);
        let file = File { server, number, file: opened.file, share, path: Mutex::new(path), directory, position: Mutex::new(0), background: !positioned && !directory, mode: request.options & FILE_MODE,
            binding: Mutex::new(Binding::default()), listing: Mutex::new(Listing::default()), deleted: AtomicBool::new(false) };
        Ok((file, access, opened.action))
    }
    fn with<T>(&self, mut work: impl FnMut(&mut Client<Line>) -> Result<T, Error>) -> Result<T, Status> {
        self.server.with(Some(self.number), PATIENCE, |client, _| work(client))
    }
    pub fn is_directory(&self) -> bool {
        self.directory
    }
    pub fn is_deleted(&self) -> bool {
        self.deleted.load(Relaxed)
    }
    pub fn info(&self) -> Result<Info, Status> {
        let mut info = self.with(|client| client.info(self.file))?;
        if info.attributes == 0 {
            info.attributes = FILE_ATTRIBUTE_NORMAL;
        }
        Ok(info)
    }
    pub fn read(&self, offset: u64, length: u32) -> Result<Vec<u8>, Status> {
        self.with(|client| client.read(self.file, offset, length))
    }
    pub fn write(&self, offset: u64, bytes: &[u8]) -> Result<u32, Status> {
        self.with(|client| client.write(self.file, offset, bytes))
    }
    pub fn flush(&self) -> Result<(), Status> {
        self.with(|client| client.flush(self.file))
    }
    /// Zeiten und Merkmale, 0 lässt sie, wie sie sind.
    pub fn change(&self, times: [u64; 4], attributes: u32) -> Result<(), Status> {
        self.with(|client| client.change(self.file, times, attributes))
    }
    pub fn set_size(&self, size: u64) -> Result<(), Status> {
        self.with(|client| client.set_size(self.file, size))
    }
    pub fn set_delete(&self, delete: bool) -> Result<(), Status> {
        self.with(|client| client.set_delete(self.file, delete))?;
        self.deleted.store(delete, Relaxed);
        Ok(())
    }
    pub fn rename(&self, to: Target, replace: bool) -> Result<(), Status> {
        if !Arc::ptr_eq(&to.server, &self.server) || !same(&to.share, &self.share) {
            return Err(Status::NOT_SAME_DEVICE);
        }
        self.with(|client| client.rename(self.file, &to.path, replace))?;
        *self.path.lock() = to.path;
        Ok(())
    }
    /// `None` gibt frei.
    pub fn lock_part(&self, start: u64, length: u64, alone: Option<bool>) -> Result<(), Status> {
        self.with(|client| client.lock(self.file, start, length, alone))
    }
    /// Freier und ganzer Platz in Clustern, Sektoren je Cluster, Bytes je Sektor
    pub fn space(&self) -> Result<(u64, u64, u32, u32), Status> {
        self.with(|client| client.space(self.file))
    }
    pub fn label(&self) -> Result<(u32, Vec<u16>), Status> {
        self.with(|client| client.label(self.file))
    }
    /// Gibt `take` die nächsten Einträge, bis er genug hat. Mit `restart` von vorn.
    pub fn list<T>(&self, restart: bool, take: impl FnOnce(&mut VecDeque<Found>) -> Result<T, Status>) -> Result<T, Status> {
        let mut listing = self.listing.lock();
        if restart {
            *listing = Listing::default();
        }
        while listing.waiting.is_empty() && !listing.done {
            let found = self.with(|client| client.list(self.file, !listing.begun))?;
            if !listing.begun {
                // Not every server sends these two, and some send them in the middle.
                let info = self.info()?;
                listing.waiting.extend([1, 2].map(|count| Found { name: [u16::from(b'.'); 2][..count].into(), info }));
            }
            (listing.begun, listing.done) = (true, found.is_empty());
            let dots = |name: &[u16]| name.iter().all(|&unit| unit == b'.'.into()) && name.len() < 3;
            listing.waiting.extend(found.into_iter().filter(|found| !dots(&found.name)));
        }
        take(&mut listing.waiting)
    }
    /// `\server\freigabe\Ordner\Datei`, so nennt Windows den Pfad auf dem Gerät.
    pub fn local_path(&self) -> Vec<u16> {
        let mut path: Vec<u16> = format!("\\{}\\{}\\", self.server.name, self.share).encode_utf16().collect();
        path.extend(self.path.lock().iter());
        path
    }
    /// Eine Nummer, die bei derselben Datei immer gleich ist. Der Server hätte auch eine, aber die gilt nur bei ihm.
    pub fn number(&self) -> u64 {
        self.local_path().iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, &unit| (hash ^ u64::from(upper(unit))).wrapping_mul(0x100_0000_01b3))
    }
}

/// Laufwerke dieses Benutzers, ein Bit je Buchstabe
pub fn drives(token: &Token) -> u32 {
    PLACES.lock().iter().filter(|place| place.server.owner == token.user).filter_map(|place| place.letter).fold(0, |all, letter| all | 1 << (letter - b'A'))
}
/// Buchstaben, die irgendjemand benutzt. Ein neuer Datenträger bekommt einen anderen.
pub fn letters() -> u32 {
    PLACES.lock().iter().filter_map(|place| place.letter).fold(0, |all, letter| all | 1 << (letter - b'A'))
}

/// Siehe `NyuChangeShare`. `text` überschreibt der Aufrufer danach.
pub fn change(caller: &Arc<Process>, token: &Token, action: u32, letter: u32, address: Option<SocketAddress>, text: &str) -> Result<(), Status> {
    admits(token)?;
    admits(&caller.token)?;
    let letter = match letter {
        0 => None,
        letter => Some(u8::try_from(letter).ok().map(|letter| letter.to_ascii_uppercase()).filter(u8::is_ascii_uppercase).ok_or(Status::INVALID_PARAMETER)?),
    };
    let mut parts = text.split('\0');
    let mut next = || parts.next().unwrap_or("");
    let [server, share, user, domain, password, net] = [next(), next(), next(), next(), next(), next()];
    if action & !SHARE_FORCE == SHARE_LEAVE {
        return leave(token, letter, server, share, action & SHARE_FORCE != 0);
    }
    let bad = |text: &str| text.len() > 256 || text.contains(|c: char| c.is_control() || c == '|');
    if !matches!(action, SHARE_CONNECT | SHARE_REMEMBER) || !is_name(server) || !(share.is_empty() || is_name(share)) || bad(user) || bad(domain) || password.len() > 512
        || !net.chars().all(|c| c.is_ascii_hexdigit()) || action == SHARE_REMEMBER && net.is_empty() || letter.is_some() && share.is_empty() {
        return Err(Status::INVALID_PARAMETER);
    }
    if letter.is_some_and(|letter| (crate::fat::drives() | drives(token)) >> (letter - b'A') & 1 != 0) {
        return Err(Status::OBJECT_NAME_COLLISION);
    }
    let known = server_of(token, server);
    let server = match (known, address) {
        (Some(known), _) if user.is_empty() => known,
        (None, _) if user.is_empty() => return Err(Status::LOGON_FAILURE), // Ohne Namen meldet sich hier niemand an.
        (Some(known), _) => {
            let changed = {
                let login = known.login.lock();
                if !same(&login.user, user) || !same(&login.domain, domain) {
                    return Err(Status::NETWORK_CREDENTIAL_CONFLICT);
                }
                *login.password != *password.as_bytes()
            };
            if changed {
                Line::permit(caller, known.address)?;
                let login = Login { user: user.into(), domain: domain.into(), password: Secret::new(password.as_bytes()) };
                if action == SHARE_CONNECT {
                    // Das neue Kennwort zählt erst, wenn der Server es annimmt.
                    known.dial(&login)?;
                }
                *known.login.lock() = Arc::new(login);
            }
            // Wer ausdrücklich verbindet, wartet keine Pause ab.
            if action == SHARE_CONNECT {
                if let Link::Down { again } = &mut *known.link.lock() {
                    *again = 0;
                }
            }
            known
        }
        (None, None) => return Err(Status::INVALID_PARAMETER),
        (None, Some(address)) => {
            Line::permit(caller, address)?;
            let new = Arc::new(Server { owner: token.user.clone(), name: server.into(), address, gone: AtomicBool::new(false), open: Mutex::new(BTreeMap::new()),
                login: Mutex::new(Arc::new(Login { user: user.into(), domain: domain.into(), password: Secret::new(password.as_bytes()) })), state: AtomicU32::new(SHARE_WAITS), sealed: AtomicBool::new(false),
                net: if action == SHARE_CONNECT { here() } else { net.into() }, link: Mutex::new(Link::Down { again: 0 }) });
            if action == SHARE_CONNECT {
                new.with(None, PATIENCE, |client, _| if share.is_empty() { Ok(0) } else { client.tree(share) })?;
            }
            let mut servers = SERVERS.lock();
            if servers.iter().any(|other| other.owner == new.owner && same(&other.name, &new.name)) {
                drop(servers);
                new.end(); // Gleichzeitig war jemand schneller.
                return Err(Status::OBJECT_NAME_COLLISION);
            }
            if servers.iter().filter(|other| other.owner == new.owner).count() >= MOST_SERVERS {
                drop(servers);
                new.end();
                return Err(Status::INSUFFICIENT_RESOURCES);
            }
            servers.push(new.clone());
            new
        }
    };
    if share.is_empty() {
        return if action == SHARE_CONNECT { server.with(None, PATIENCE, |_, _| Ok(())) } else { Ok(()) };
    }
    if action == SHARE_CONNECT {
        server.with(None, PATIENCE, |client, _| client.tree(share))?;
    }
    let mut places = PLACES.lock();
    let mine = |place: &&Place| place.server.owner == token.user;
    if letter.is_some() && places.iter().filter(mine).any(|place| place.letter == letter) {
        return Err(Status::OBJECT_NAME_COLLISION);
    }
    if letter.is_none() && places.iter().any(|place| place.letter.is_none() && Arc::ptr_eq(&place.server, &server) && same(&place.share, share)) {
        return Ok(());
    }
    if places.iter().filter(mine).count() >= MOST_PLACES {
        return Err(Status::INSUFFICIENT_RESOURCES);
    }
    places.push(Place { server, share: share.into(), letter });
    Ok(())
}
fn leave(token: &Token, letter: Option<u8>, server: &str, share: &str, force: bool) -> Result<(), Status> {
    let hit = |place: &Place| place.server.owner == token.user && match letter {
        Some(_) => place.letter == letter,
        None => same(&place.server.name, server) && (share.is_empty() || place.letter.is_none() && same(&place.share, share)),
    };
    let found = PLACES.lock().iter().find(|place| hit(place)).map(|place| (place.server.clone(), place.share.clone()));
    let (server, share) = match found {
        Some((server, own)) => (server, if letter.is_none() && share.is_empty() { String::new() } else { own }),
        // Nur angemeldet, ohne Freigabe
        None if letter.is_none() && share.is_empty() => (server_of(token, server).ok_or(Status::OBJECT_NAME_NOT_FOUND)?, String::new()),
        None => return Err(Status::OBJECT_NAME_NOT_FOUND),
    };
    let shared = |place: &Place| Arc::ptr_eq(&place.server, &server) && same(&place.share, &share);
    // Gibt es dieselbe Freigabe noch einmal, bleibt für offene Dateien alles beim Alten.
    let last = share.is_empty() || PLACES.lock().iter().filter(|place| shared(place)).count() <= 1;
    if last && !force && server.count(&share) > 0 {
        return Err(Status::DEVICE_BUSY);
    }
    let ends = {
        let mut places = PLACES.lock();
        places.retain(|place| !hit(place));
        !places.iter().any(|place| Arc::ptr_eq(&place.server, &server))
    };
    if ends {
        SERVERS.lock().retain(|other| !Arc::ptr_eq(other, &server));
        server.end();
    } else if last {
        // Wer dort noch etwas offen hat, verliert es damit.
        let up = matches!(&*server.link.lock(), Link::Up { .. });
        if up {
            let _ = server.with(None, FAREWELL, |client, _| client.leave(&share));
        }
    }
    Ok(())
}
/// Der Benutzer hat sich abgemeldet.
pub fn signed_out(id: u32) {
    let Some(user) = crate::accounts::find(id) else { return };
    let owner = &user.token().user;
    PLACES.lock().retain(|place| place.server.owner != *owner);
    let mut mine = Vec::new();
    SERVERS.lock().retain(|server| {
        let is_mine = server.owner == *owner;
        if is_mine {
            mine.push(server.clone());
        }
        !is_mine
    });
    mine.iter().for_each(|server| server.end());
}

/// Siehe `NyuQueryShares`
pub fn query(token: &Token, server: &str) -> Result<String, Status> {
    admits(token)?;
    if !server.is_empty() {
        let server = server_of(token, server).ok_or(Status::BAD_NETWORK_PATH)?;
        let shares = server.with(None, PATIENCE, |client, _| {
            let shares = client.shares()?;
            let mut all = Vec::with_capacity(shares.len());
            for (at, share) in shares.into_iter().enumerate() {
                // Jede fragt den Server einmal. Bei sehr vielen bleibt es offen.
                let rights = if share.kind != 0 || at >= MOST_PLACES { "" } else {
                    match client.can_write(&share.name) {
                        Ok(true) => "w",
                        Ok(false) => "r",
                        Err(Error::Status(_)) => "-",
                        Err(error) => return Err(error),
                    }
                };
                all.push((share, rights));
            }
            Ok(all)
        })?;
        let clean = |text: &str| text.chars().filter(|c| !c.is_control()).collect::<String>();
        // Was sich nicht öffnen ließe, steht auch nicht da.
        return Ok(shares.iter().filter(|(share, _)| is_name(&share.name)).map(|(share, rights)| format!("{}|{}|{rights}|{}\n", share.name, share.kind, clean(&share.about))).collect());
    }
    let row = |server: &Server, place: Option<&Place>| {
        let state = server.state.load(Relaxed);
        let ip: String = server.address.ip.iter().map(|byte| format!("{byte:02x}")).collect();
        let letter = place.and_then(|place| place.letter).map_or_else(String::new, |letter| char::from(letter).into());
        let (user, share) = (server.login.lock().user.clone(), place.map_or("", |place| &place.share));
        format!("{letter}|\\\\{}\\{share}|{user}|{state}|{}|{ip}|{}\n", server.name, server.net, u32::from(server.sealed.load(Relaxed)))
    };
    let places = PLACES.lock();
    let mut all: String = places.iter().filter(|place| place.server.owner == token.user).map(|place| row(&place.server, Some(place))).collect();
    let alone = |server: &&Arc<Server>| server.owner == token.user && !places.iter().any(|place| Arc::ptr_eq(&place.server, server));
    SERVERS.lock().iter().filter(alone).for_each(|server| all += &row(server, None));
    Ok(all)
}
