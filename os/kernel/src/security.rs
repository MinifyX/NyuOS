// SPDX-License-Identifier: GPL-2.0-or-later
//! Benutzer, Gruppen und Zugriffslisten in den Formaten von NT (MS-DTYP).
//!
//! Hier wird nur gerechnet: Rechte lesen, vererben, prüfen. Welche Rechte für eine Datei
//! gelten, steht in `fat::tree`.
use crate::{accounts, agents::Agent, random, memory::user::{self, read}, sync::SpinLock};
use alloc::{boxed::Box, format, sync::Arc, vec, vec::Vec};
use core::{fmt, sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed}};
use nt::{access::*, Status};

/// Kennung eines Benutzers oder einer Gruppe, in der Form, in der auch NT sie ablegt.
#[derive(Clone, PartialEq, Debug)]
pub struct Sid(Box<[u8]>);
impl Sid {
    /// `S-1-<authority>-<parts…>`
    pub fn new(authority: u8, parts: &[u32]) -> Self {
        let mut bytes = vec![1, parts.len() as u8, 0, 0, 0, 0, 0, authority];
        parts.iter().for_each(|part| bytes.extend(part.to_le_bytes()));
        Sid(bytes.into())
    }
    pub fn system() -> Self {
        Self::new(5, &[18])
    }
    pub fn anonymous() -> Self {
        Self::new(5, &[7])
    }
    pub fn admins() -> Self {
        Self::new(5, &[32, 544])
    }
    pub fn users() -> Self {
        Self::new(5, &[32, 545])
    }
    pub fn everyone() -> Self {
        Self::new(1, &[0])
    }
    pub fn authenticated() -> Self {
        Self::new(5, &[11])
    }
    /// Gruppe aller Dienste
    pub fn service() -> Self {
        Self::new(5, &[6])
    }
    /// `S-1-5-5-0-…`: die Anmeldung eines Benutzers. Die Nummern beginnen nach jedem Start woanders, in Listen auf der Platte gilt eine alte dann nichts mehr.
    fn logon(user: &Sid) -> Self {
        static FIRST: AtomicU32 = AtomicU32::new(0);
        let new = 0x4000_0000 | random::next() as u32 >> 3;
        let first = FIRST.compare_exchange(0, new, Relaxed, Relaxed).map_or_else(|old| old, |_| new);
        Self::new(5, &[5, 0, first.wrapping_add(user.last())])
    }
    pub fn is_logon(&self) -> bool {
        self.0.starts_with(&[1, 3, 0, 0, 0, 0, 0, 5, 5, 0, 0, 0])
    }
    /// Der letzte Teil
    fn last(&self) -> u32 {
        self.0[8..].last_chunk().map_or(0, |&last| u32::from_le_bytes(last))
    }
    /// Der erste Benutzer. Eine Anmeldung gibt es noch nicht.
    #[cfg(feature = "selftest")]
    pub fn first_user() -> Self {
        Self::account(konten::FIRST)
    }
    /// Das Konto mit dieser Nummer
    pub fn account(id: u32) -> Self {
        Self::new(5, &[21, 0, 0, 0, id])
    }
    pub fn account_id(&self) -> Option<u32> {
        let id = u32::from_le_bytes(self.0.last_chunk().copied()?);
        (*self == Self::account(id)).then_some(id)
    }
    /// Ein Container, alle oder eine Fähigkeit davon
    fn is_container(&self) -> bool {
        self.0.get(2..8) == Some(&[0, 0, 0, 0, 0, 15])
    }
    /// Alle Container, und auch die strengen
    pub fn containers() -> Self {
        Self::new(15, &[2, 1])
    }
    pub fn strict_containers() -> Self {
        Self::new(15, &[2, 2])
    }
    /// Fähigkeit mit fester Nummer
    pub fn ability(number: u32) -> Self {
        Self::new(15, &[3, number])
    }
    /// `S-1-15-<kind>-…`: 2 für einen Container, 3 für eine Fähigkeit
    fn is_application(&self, kind: u8) -> bool {
        self.0[2..8] == [0, 0, 0, 0, 0, 15] && self.0.get(8..12) == Some(&[kind, 0, 0, 0])
    }
    /// `kind`: 1 für Teile des Systems, 2 für KI-Agenten
    fn own_container(kind: u32, number: u32) -> Self {
        let [a, b, c, d, e, f] = OWN_CONTAINERS;
        Self::new(15, &[a, b, c, d, e, f, kind, number])
    }
    /// Steht in vererbten Listen für den Besitzer.
    pub fn creator() -> Self {
        Self::new(3, &[0])
    }
    /// Meint in jeder Liste den, dem das Objekt gerade gehört (`OW`).
    pub fn owner() -> Self {
        Self::new(3, &[4])
    }

    /// Die Kennung am Anfang von `bytes`.
    fn parse(bytes: &[u8]) -> Result<Self, Status> {
        let length = match bytes {
            [1, count @ 0..=15, ..] => 8 + 4 * usize::from(*count),
            _ => return Err(Status::INVALID_SID),
        };
        Ok(Sid(bytes.get(..length).ok_or(Status::INVALID_SID)?.into()))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Sid {
    /// Immer mit Nummern, wie `S-1-5-18`
    pub fn number(&self) -> alloc::string::String {
        let parts = self.0[8..].as_chunks::<4>().0.iter().map(|&part| alloc::format!("-{}", u32::from_le_bytes(part)));
        core::iter::once(alloc::format!("S-1-{}", self.0[2..8].iter().fold(0, |value, &byte| value << 8 | u64::from(byte)))).chain(parts).collect()
    }
}
impl fmt::Display for Sid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let names = [(Sid::system(), "System"), (Sid::admins(), "Administratoren"), (Sid::users(), "Benutzer"),
            (Sid::everyone(), "Jeder")];
        if let Some((_, name)) = names.iter().find(|(sid, _)| sid == self) {
            return f.write_str(name);
        }
        if let Some(name) = self.account_id().and_then(accounts::name_of) {
            return f.write_str(&name);
        }
        f.write_str(&self.number())
    }
}

const ALLOW: u8 = 0;
const DENY: u8 = 1;
/// SYSTEM_MANDATORY_LABEL_ACE, steht nur in der Systemliste
const LABEL: u8 = 0x11;
/// Das darf niemand, der tiefer steht: schreiben, lesen, ausführen
const NO_WRITE_UP: u32 = 1;
const NO_READ_UP: u32 = 2;
const NO_EXECUTE_UP: u32 = 4;
/// Vererbung: an Dateien, an Ordner, nur eine Ebene, nicht für das Objekt selbst
pub const TO_FILES: u8 = 1;
pub const TO_FOLDERS: u8 = 2;
const ONE_LEVEL: u8 = 4;
pub const ONLY_INHERIT: u8 = 8;
const INHERITED: u8 = 0x10;
/// Nur von uns, für die Registry: An Dateien geht der Eintrag erst ab den Unterordnern, nicht an die in diesem Ordner.
/// Er steht nur bei Einträgen, die für den Ordner selbst nicht gelten, sonst zählt er nicht.
const LATER: u8 = 0x40;

#[derive(Clone, PartialEq, Debug)]
struct Ace {
    kind: u8,
    flags: u8,
    mask: u32,
    sid: Sid,
}

impl Ace {
    /// S-1-16-Stufe
    fn level(&self) -> Option<u32> {
        match *self.sid.bytes() {
            [1, 1, 0, 0, 0, 0, 0, 16, a, b, c, d] => Some(u32::from_le_bytes([a, b, c, d])),
            _ => None,
        }
    }
}

/// Besitzer, Zugriffsliste und Schutzstufe eines Objekts.
#[derive(Clone, PartialEq, Debug)]
pub struct Descriptor {
    pub owner: Sid,
    pub group: Sid,
    /// `None` heißt wie bei NT: jeder darf alles. Eine leere Liste heißt: niemand darf etwas.
    list: Option<Vec<Ace>>,
    /// Eintrag mit der Schutzstufe, erbt wie die anderen. `None` heißt: die gewöhnliche.
    label: Option<Ace>,
}

const SELF_RELATIVE: u16 = 0x8000;
const HAS_LIST: u16 = 0x4;
const HAS_SYSTEM_LIST: u16 = 0x10;
/// Größer darf eine Zugriffsliste nicht sein.
const MAX_LIST: usize = 4096;

/// Ein AppContainer. Was darin läuft, kommt nur an etwas heran, das es ihm, einer seiner Fähigkeiten oder allen Containern
/// ausdrücklich erlaubt, und nie an mehr, als der Benutzer selbst darf.
#[derive(Clone, PartialEq, Debug)]
pub struct Container {
    pub sid: Sid,
    pub abilities: Vec<Sid>,
    /// Es ist der Raum eines KI-Agenten. Was er darf, steht dort, die Kennung allein sagt nichts darüber.
    pub agent: Option<Arc<Agent>>,
}
/// Wohin ein Programm im Container will
#[derive(Clone, Copy, PartialEq)]
pub enum Reach {
    /// Beliebige Rechner im Internet
    Far,
    /// Das eigene Netz
    Near,
    /// Dieser Rechner selbst, da warten andere Programme.
    Here,
    /// Selbst auf andere warten
    Serve,
    /// Namen nachschlagen
    Names,
}
impl Container {
    pub fn new(sid: Sid, abilities: Vec<Sid>) -> Result<Self, Status> {
        // Sieben Teile hinter der 2. Kürzere stehen für viele zugleich.
        let twice = |at: usize| abilities[..at].contains(&abilities[at]);
        // Die eigenen vergibt nur der Kernel, sonst gäbe sich jemand als ein anderer aus.
        if sid.0[2..].starts_with(&Sid::new(15, &OWN_CONTAINERS).0[2..]) || !sid.is_application(2) || sid.0[1] != 8 || !abilities.iter().all(|one| one.is_application(3)) || (0..abilities.len()).any(twice) {
            return Err(Status::INVALID_PARAMETER);
        }
        Ok(Container { sid, abilities, agent: None })
    }
    /// Ordner für die Namen von Objekten. Mit denen von draußen kommen sie sich nicht in die Quere.
    pub fn names(&self) -> Vec<u16> {
        format!("{CONTAINER_NAMES}{}\\", self.sid).encode_utf16().collect()
    }
    /// Die festen Nummern sind internetClient, internetClientServer und privateNetworkClientServer.
    pub fn reaches(&self, reach: Reach) -> bool {
        let any = |numbers: &[u32]| numbers.iter().any(|&number| self.abilities.contains(&Sid::ability(number)));
        match reach {
            Reach::Far => any(&[1, 2]),
            Reach::Near => any(&[3]),
            Reach::Here => false,
            Reach::Serve => any(&[2, 3]),
            Reach::Names => any(&[1, 2, 3]),
        }
    }
}
/// So fangen die Kennungen aller Container an, die der Kernel selbst vergibt.
const OWN_CONTAINERS: [u32; 6] = [2, 0x4e79_754f, 0x535a_6569, 0x7461_6267, 0x6c65_6963, 0x6800_0001];
pub const CONTAINER_NAMES: &str = r"AppContainerNamedObjects\";

/// Stufen der Integrität. Wer tiefer steht, ändert nichts, was weiter oben liegt.
pub const LOW: u32 = 0x1000;
pub const MEDIUM: u32 = 0x2000;
pub const HIGH: u32 = 0x3000;
pub const SYSTEM: u32 = 0x4000;
/// Vertreten: erst ab dieser Stufe handelt ein Thread wirklich damit, darunter weist es nur aus.
pub const IDENTIFY: u32 = 1;
pub const IMPERSONATE: u32 = 2;

/// Wer etwas will. Entspricht dem, was an einem Token hängt.
pub struct Token {
    pub user: Sid,
    /// Der Benutzer selbst zählt nur noch, wo etwas verboten wird.
    pub user_denied: bool,
    pub groups: Vec<Sid>,
    /// Gruppen, die nur noch zählen, wo etwas verboten wird
    pub denied: Vec<Sid>,
    /// Steht hier etwas, muss jeder Zugriff auch allein damit erlaubt sein, bei `write_only` nur das Schreiben.
    pub limits: Vec<Sid>,
    pub write_only: bool,
    /// Ein Bit pro Privileg, Nummern wie bei Windows: die es hat, und welche davon eingeschaltet sind
    privileges: SpinLock<[u64; 2]>,
    /// Stufe der Integrität. Sie lässt sich nur senken.
    level: AtomicU32,
    pub container: Option<Arc<Container>>,
    /// Streng: Was allen Containern erlaubt ist, gilt für ihn nicht.
    strict: AtomicBool,
    /// `None` gehört zu einem Prozess, sonst vertritt es jemanden bis zu dieser Stufe.
    pub acting: Option<u32>,
    /// Zugriffsliste für neue Objekte, so wie das Programm sie gab. `None`: noch nie geändert, darin `None`: ausdrücklich keine.
    /// Sie wird nur gemerkt und weitergegeben. Was neue Objekte schützt, bestimmt hier [`Maker`], und der ist strenger.
    usual: SpinLock<Option<Option<Arc<[u8]>>>>,
    /// Wer dieses Token öffnen darf, wenn es jemand geändert hat. Das kommt zu dem dazu, was sonst gilt, und gibt nie mehr frei.
    guard: SpinLock<Option<Arc<Descriptor>>>,
    number: AtomicU64,
    /// Nummer der letzten Änderung
    changed: AtomicU64,
}
fn next_number() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0x1_0000);
    NEXT.fetch_add(1, Relaxed)
}
impl Clone for Token {
    fn clone(&self) -> Self {
        Token { user: self.user.clone(), groups: self.groups.clone(), denied: self.denied.clone(), limits: self.limits.clone(),
            level: AtomicU32::new(self.level()), container: self.container.clone(), strict: AtomicBool::new(self.is_strict()),
            privileges: SpinLock::new(self.privileges()),
            usual: SpinLock::new(self.usual.lock().clone()), guard: SpinLock::new(None), number: AtomicU64::new(next_number()), changed: AtomicU64::new(self.changed.load(Relaxed)), ..*self }
    }
}
impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        self.user == other.user && self.user_denied == other.user_denied && self.groups == other.groups && self.denied == other.denied
            && self.limits == other.limits && self.write_only == other.write_only && self.privileges() == other.privileges() && self.level() == other.level()
            && self.container == other.container && self.is_strict() == other.is_strict()
    }
}
impl Token {
    /// Für alles, was der Benutzer startet: nur das Privileg, das jeder hat.
    pub fn of(user: Sid) -> Self {
        let logon = Sid::logon(&user);
        Token {
            user,
            user_denied: false,
            groups: vec![Sid::users(), Sid::everyone(), Sid::authenticated(), logon],
            denied: Vec::new(),
            limits: Vec::new(),
            write_only: false,
            privileges: SpinLock::new([1 << nt::SE_CHANGE_NOTIFY; 2]),
            level: AtomicU32::new(MEDIUM),
            container: None,
            strict: AtomicBool::new(false),
            acting: None,
            usual: SpinLock::new(None), guard: SpinLock::new(None),
            number: AtomicU64::new(next_number()),
            changed: AtomicU64::new(next_number()),
        }
    }
    /// Kennung der Anmeldung. Das System selbst hat keine.
    pub fn logon(&self) -> Option<(&Sid, bool)> {
        let find = |list: &'_ [Sid]| list.iter().position(Sid::is_logon);
        find(&self.groups).map(|at| (&self.groups[at], true)).or_else(|| find(&self.denied).map(|at| (&self.denied[at], false)))
    }
    /// Aufbau wie `TOKEN_STATISTICS`
    pub fn statistics(&self) -> Vec<u8> {
        const SPACE: u32 = 4096;
        let without = if self.user == Sid::anonymous() { 0x3e6 } else { 0x3e7 };
        let logon = self.logon().map_or(without, |(sid, _)| sid.last().into());
        let long = [self.number.load(Relaxed), logon, i64::MAX as u64];
        let used = self.usual_list().map_or(0, |list| list.len() as u32);
        let short = [if self.acting.is_some() { 2 } else { 1 }, self.acting.unwrap_or(0), SPACE, SPACE.saturating_sub(used),
            (self.groups.len() + self.denied.len()) as u32, self.privileges()[0].count_ones()];
        long.iter().flat_map(|value| value.to_le_bytes()).chain(short.iter().flat_map(|value| value.to_le_bytes()))
            .chain(self.changed.load(Relaxed).to_le_bytes()).collect()
    }
    /// Die Zugriffsliste für neue Objekte, ab Werk alles für den Benutzer, seine Administratoren und das System
    pub fn usual_list(&self) -> Option<Arc<[u8]>> {
        if let Some(list) = self.usual.lock().clone() {
            return list;
        }
        let who = [Some(self.user.clone()), self.is_admin().then(Sid::admins), Some(Sid::system())];
        let rights = Descriptor::mixed(self.user.clone(), who.into_iter().flatten().map(|sid| (0, GENERIC_ALL, sid)));
        // Vor der Liste steht nur der Kopf.
        Some(rights.bytes(nt::DACL_SECURITY_INFORMATION)[20..].into())
    }
    pub fn set_usual_list(&self, list: Option<Vec<u8>>) -> Result<(), Status> {
        list.as_deref().map_or(Ok(()), |list| parse_list(list).map(drop))?;
        let new = Some(list.map(Arc::from));
        self.changed.store(next_number(), Relaxed);
        // Das alte wird erst nach der Sperre frei.
        let _old = core::mem::replace(&mut *self.usual.lock(), new);
        Ok(())
    }
    /// Wer es öffnen darf, ab Werk der Benutzer, seine Administratoren, das System und der Container darin
    pub fn guard(&self) -> Arc<Descriptor> {
        let own = self.guard.lock().clone();
        own.unwrap_or_else(|| {
            let who = [Some(self.user.clone()), self.is_admin().then(Sid::admins), Some(Sid::system()), self.container.as_ref().map(|container| container.sid.clone())];
            Arc::new(Descriptor::mixed(self.user.clone(), who.into_iter().flatten().map(|sid| (0, TOKEN_ALL, sid))))
        })
    }
    /// Übernimmt die Zugriffsliste aus dem SECURITY_DESCRIPTOR eines Programms.
    pub fn set_guard(&self, descriptor: u64) -> Result<(), Status> {
        let new = read_descriptor_for(descriptor, map_token_rights)?;
        let mut rights = Descriptor::clone(&self.guard());
        rights.replace(nt::DACL_SECURITY_INFORMATION, &new)?;
        rights.check()?;
        let _old = self.guard.lock().replace(Arc::new(rights));
        Ok(())
    }
    /// Was `who` nach einer geänderten Liste darf. Ohne eine spricht nichts dagegen.
    pub fn openable(&self, who: &Token) -> u32 {
        const LOOK: u32 = 0x2_0008;
        let own = self.guard.lock().clone();
        own.map_or(u32::MAX, |rights| rights.allowed_of(who, self.level(), LOOK, LOOK, TOKEN_ALL))
    }
    /// Derselbe Benutzer mit den Rechten eines Administrators.
    pub fn elevated(mut self) -> Self {
        self.groups.push(Sid::admins());
        self.at(HIGH)
    }
    pub fn at(self, level: u32) -> Self {
        Token { level: AtomicU32::new(level), ..self }
    }
    /// Dasselbe als Token eines Prozesses (`None`) oder zum Vertreten bis zu dieser Stufe
    pub fn acting(&self, acting: Option<u32>) -> Self {
        Token { acting, ..self.clone() }
    }
    #[cfg(feature = "selftest")]
    pub fn user() -> Self {
        Self::of(Sid::first_user())
    }
    #[cfg(feature = "selftest")]
    pub fn admin() -> Self {
        Self::user().elevated()
    }
    pub fn system() -> Self {
        let mut token = Self::of(Sid::system()).at(SYSTEM);
        token.groups = vec![Sid::admins(), Sid::everyone(), Sid::authenticated()];
        token.privileges = SpinLock::new([1 << nt::SE_CHANGE_NOTIFY | 1 << nt::SE_INCREASE_BASE_PRIORITY | 1 << nt::SE_ASSIGN_PRIMARY_TOKEN
            | 1 << nt::SE_IMPERSONATE; 2]);
        token
    }
    /// Für das Programm, das Schlüssel bei Zeitservern holt: Es liest, was jeder Container lesen darf, und kommt nur ins Internet.
    pub fn fetching() -> Result<Self, Status> {
        Self::boxed(1, vec![Sid::ability(1)])
    }
    /// Für das Programm, das bei Ausstellern nach zurückgezogenen Zertifikaten fragt. Dasselbe, aber die beiden kommen nicht aneinander heran.
    pub fn asking() -> Result<Self, Status> {
        Self::boxed(4, vec![Sid::ability(1)])
    }
    /// Für das Programm, das die Listen der Aussteller holt, wieder für sich
    pub fn collecting() -> Result<Self, Status> {
        Self::boxed(5, vec![Sid::ability(1)])
    }
    /// Für das Programm, das fremde Dateien für die Vorschau im Startmenü liest: Es kommt nirgends hin und hat nur, was ihm gegeben wird.
    pub fn viewing() -> Result<Self, Status> {
        Self::boxed(2, Vec::new())
    }
    /// Für den Virenschutz: Er liest seine Signaturen und sonst nur, was ihm der Kernel gibt.
    pub fn scanning() -> Result<Self, Status> {
        Self::boxed(3, Vec::new())
    }
    /// Niemand Bestimmtes in einem eigenen Container
    fn boxed(number: u32, abilities: Vec<Sid>) -> Result<Self, Status> {
        let mut token = Self::of(Sid::new(5, &[19])).at(LOW);
        token.groups.push(Sid::service());
        token.container = Some(Arc::new(Container { sid: Sid::own_container(1, number), abilities, agent: None }));
        Ok(token)
    }
    /// Für einen KI-Agenten: der Benutzer selbst, aber in einem eigenen Container ohne jede Fähigkeit
    pub fn of_agent(agent: &Arc<Agent>) -> Self {
        let mut token = Self::of(Sid::account(agent.user)).at(LOW);
        token.container = Some(Arc::new(Container { sid: Sid::own_container(2, agent.number), abilities: Vec::new(), agent: Some(agent.clone()) }));
        token
    }
    /// Der KI-Agent, zu dem er gehört
    pub fn agent(&self) -> Option<&Arc<Agent>> {
        self.container.as_ref()?.agent.as_ref()
    }
    pub fn has(&self, privilege: u32) -> bool {
        self.privileges()[1] & 1 << privilege != 0
    }
    pub fn privileges(&self) -> [u64; 2] {
        *self.privileges.lock()
    }
    /// Schaltet um und nimmt weg, dazu kommt nie etwas. `false`: Jemand war schneller, `before` gilt nicht mehr.
    pub fn adjust(&self, before: [u64; 2], new: [u64; 2]) -> bool {
        let mut now = self.privileges.lock();
        if *now != before {
            return false;
        }
        *now = [before[0] & new[0], before[0] & new[0] & new[1]];
        if *now != before {
            self.changed.store(next_number(), Relaxed);
        }
        true
    }
    pub fn level(&self) -> u32 {
        self.level.load(Relaxed)
    }
    /// Tiefer geht es immer, höher nie.
    pub fn lower(&self, level: u32) -> Result<(), Status> {
        self.level.try_update(Relaxed, Relaxed, |now| (level <= now).then_some(level)).map_err(|_| Status::PRIVILEGE_NOT_HELD)?;
        self.changed.store(next_number(), Relaxed);
        Ok(())
    }
    pub fn is_strict(&self) -> bool {
        self.strict.load(Relaxed)
    }
    /// Zurück geht auch das nicht.
    pub fn make_strict(&self) -> Result<(), Status> {
        self.container.as_ref().ok_or(Status::INVALID_PARAMETER)?;
        self.strict.store(true, Relaxed);
        Ok(())
    }
    /// Dasselbe in einem Container. Heraus oder in einen anderen führt kein Weg.
    /// Daraus wird immer eines für einen Prozess, auch wenn es bisher jemanden vertritt.
    pub fn contained(&self, container: Container) -> Result<Self, Status> {
        if self.container.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        let level = self.level().min(LOW);
        Ok(Token { container: Some(Arc::new(container)), acting: None, ..self.clone() }.at(level))
    }
    pub fn is_admin(&self) -> bool {
        let admins = Sid::admins();
        self.contains(&admins) && (self.limits.is_empty() || self.limits.contains(&admins)) && self.level() >= HIGH
    }
    /// Niemand: keine Gruppen, keine Privilegien und die unterste Stufe
    pub fn anonymous() -> Self {
        let mut token = Self::of(Sid::anonymous()).at(0).acting(Some(IMPERSONATE));
        token.groups.clear();
        token.privileges = SpinLock::new([0; 2]);
        token
    }
    /// Eingesperrt, weil ihm jemand Rechte genommen hat, wie den Hilfsprozessen eines Browsers
    pub fn is_confined(&self) -> bool {
        !self.limits.is_empty() || self.user_denied || self.level() < MEDIUM || self.container.is_some()
    }
    /// Hat dem Token jemand Gruppen oder den Benutzer selbst genommen?
    pub fn is_restricted(&self) -> bool {
        !self.limits.is_empty() || self.user_denied
    }
    pub fn contains(&self, sid: &Sid) -> bool {
        self.user == *sid && !self.user_denied || self.groups.contains(sid)
    }
    /// Kommt er an etwas heran, das nur diesem Benutzer gehört?
    pub fn reaches(&self, user: &Sid) -> bool {
        self.contains(user) && (self.limits.is_empty() || self.limits.contains(user))
    }
    /// Darf er höchstens so viel wie `other`? Nur dann lässt es sich ohne besondere Erlaubnis einem Prozess geben.
    pub fn is_within(&self, other: &Token) -> bool {
        self.user == other.user && (self.user_denied || !other.user_denied) && self.level() <= other.level()
            && self.groups.iter().all(|group| other.groups.contains(group)) && other.denied.iter().all(|group| self.denied.contains(group))
            && self.privileges()[0] & !other.privileges()[0] == 0 && self.is_inside(other)
            && (other.limits.is_empty() || !self.limits.is_empty() && self.limits.iter().all(|limit| other.limits.contains(limit))
                && (other.write_only || !self.write_only))
    }
    /// Steckt er im selben Container wie `other`, falls der in einem steckt, und darf dort nicht mehr?
    fn is_inside(&self, other: &Token) -> bool {
        let Some(outer) = &other.container else { return true };
        self.container.as_ref().is_some_and(|own| own.sid == outer.sid && own.agent == outer.agent && own.abilities.iter().all(|one| outer.abilities.contains(one)))
            && (self.is_strict() || !other.is_strict())
    }
    /// Steckt er wenigstens im selben Container, falls `other` in einem steckt? Zum Vertreten reicht das wie bei Windows, auch mit
    /// anderen Fähigkeiten: An so ein Token kommt von innen nur, wem es jemand von außen gibt.
    fn is_beside(&self, other: &Token) -> bool {
        let Some(outer) = &other.container else { return true };
        self.container.as_ref().is_some_and(|own| own.sid == outer.sid && own.agent == outer.agent)
    }
    /// Mit welcher Stufe ein Thread dieses Prozesses `other` vertreten darf. Die Regeln sind die von Windows:
    /// Mehr, als der Prozess darf, weist es nur aus.
    pub fn acting_as(&self, other: &Token) -> u32 {
        let wanted = other.acting.unwrap_or(IMPERSONATE);
        let fine = self.has(nt::SE_IMPERSONATE)
            || self.user == other.user && other.level() <= self.level() && (self.limits.is_empty() || !other.limits.is_empty()) && other.is_beside(self);
        if fine { wanted } else { wanted.min(IDENTIFY) }
    }
    /// Eine Kopie mit weniger Rechten: Gruppen, die nur noch verbieten, Privilegien, die wegfallen, und Einschränkungen.
    pub fn restricted(&self, deny: &[Sid], dropped: u64, limits: Vec<Sid>, write_only: bool) -> Self {
        let mut new = self.clone();
        new.user_denied |= deny.contains(&self.user);
        let gone: Vec<Sid> = new.groups.extract_if(.., |group| deny.contains(group)).collect();
        new.denied.extend(gone);
        new.privileges = SpinLock::new(self.privileges().map(|part| part & !dropped));
        // Weitere Einschränkungen kommen dazu, keine fällt weg: Es bleibt, was in beiden steht.
        if !limits.is_empty() {
            new.write_only = write_only && (self.limits.is_empty() || self.write_only);
            new.limits = match self.limits.is_empty() {
                true => limits,
                false => limits.into_iter().filter(|limit| self.limits.contains(limit)).collect(),
            };
            if new.limits.is_empty() {
                new.limits.push(Sid::new(0, &[0])); // Niemand. Eine leere Liste hieße: keine Einschränkung.
            }
        }
        new
    }
}

/// Wem ein Objekt ohne eigene Zugriffsliste gehört
pub struct Maker {
    user: Sid,
    admin: bool,
    level: u32,
    container: Option<Sid>,
}
impl Maker {
    pub fn of(token: &Token) -> Self {
        Maker { user: token.user.clone(), admin: token.is_admin(), level: token.level().min(MEDIUM),
            container: token.container.as_ref().map(|container| container.sid.clone()) }
    }
    pub fn level(&self) -> u32 {
        self.level
    }
    /// Kommt er überhaupt heran? An die eines Administrators nur ein anderer. Wer eingesperrt ist, braucht dafür den Benutzer,
    /// und wer in einem Container steckt, kommt nur an das, was darin entstand.
    pub fn admits(&self, token: &Token) -> bool {
        if token.container.as_ref().is_some_and(|own| self.container.as_ref() != Some(&own.sid)) {
            return false;
        }
        (!self.admin || token.is_admin()) && (!token.is_confined() || token.reaches(&self.user))
    }
    /// Dieselbe Regel als Liste, für Programme, die danach fragen
    pub fn rights(&self) -> Descriptor {
        self.rights_to(FILE_ALL)
    }
    /// `all`: alle Rechte, die es bei dieser Art von Objekt gibt
    pub fn rights_to(&self, all: u32) -> Descriptor {
        let who = if self.admin { Sid::admins() } else { Sid::everyone() };
        Descriptor::mixed(self.user.clone(), [(0, all, who)]).at_level(self.level)
    }
    /// Steht er hoch genug, um etwas zu ändern?
    pub fn lets_change(&self, token: &Token) -> bool {
        token.level() >= self.level
    }
}

/// Dasselbe für Tokens
fn map_token_rights(mask: u32) -> u32 {
    [(GENERIC_ALL, TOKEN_ALL), (GENERIC_READ, 0x2_001a), (GENERIC_WRITE, 0x2_01e0), (GENERIC_EXECUTE, 0x2_0000)].into_iter()
        .filter(|&(general, _)| mask & general != 0).fold(mask & TOKEN_ALL, |mapped, (_, own)| mapped | own)
}
/// Übersetzt allgemeine Rechte in die für Dateien.
pub fn map_file_rights(mask: u32) -> u32 {
    let mut mapped = mask & FILE_ALL;
    for (general, own) in [(GENERIC_ALL, FILE_ALL), (GENERIC_READ, 0x12_0089), (GENERIC_WRITE, 0x12_0116),
        (GENERIC_EXECUTE, 0x12_00a0)] {
        if mask & general != 0 {
            mapped |= own;
        }
    }
    mapped
}

/// An Dateien: lesen und ausführen
const LOOK: u32 = 0x12_00a9;

impl Descriptor {
    /// Vererbt an alles darunter: `(wer, was)`.
    pub fn folder(owner: Sid, entries: &[(Sid, u32)]) -> Self {
        Self::mixed(owner, entries.iter().map(|(sid, mask)| (TO_FILES | TO_FOLDERS, *mask, sid.clone())))
    }
    /// Jeder Eintrag vererbt sich so, wie es dabeisteht: `(wohin, was, wer)`.
    pub fn mixed(owner: Sid, entries: impl IntoIterator<Item = (u8, u32, Sid)>) -> Self {
        let list = entries.into_iter().map(|(flags, mask, sid)| Ace { kind: ALLOW, flags, mask, sid }).collect();
        Descriptor { group: owner.clone(), owner, list: Some(list), label: None }
    }
    /// Auf dieser Stufe. Die gewöhnliche steht wie bei Windows nirgends.
    pub fn at_level(self, level: u32) -> Self {
        let label = (level != MEDIUM).then(|| Ace { kind: LABEL, flags: 0, mask: NO_WRITE_UP, sid: Sid::new(16, &[level]) });
        Descriptor { label, ..self }
    }

    /// Was von den Rechten eines Ordners `depth` Ebenen tiefer ankommt.
    pub fn inherited(&self, depth: usize, directory: bool) -> Self {
        if depth == 0 {
            return self.clone();
        }
        let pass = |ace: &Ace| {
            let wanted = if directory { TO_FOLDERS } else { TO_FILES };
            // An Ordner gehen auch Einträge nur für Dateien weiter, sie gelten dort aber nicht.
            let passes_through = directory && ace.flags & TO_FILES != 0;
            let applies = ace.flags & wanted != 0 && (directory || depth > 1 || ace.flags & LATER == 0);
            if ace.flags & ONE_LEVEL != 0 && (depth > 1 || !applies) || !(applies || passes_through) {
                return [None, None];
            }
            let mut flags = INHERITED;
            if directory && ace.flags & ONE_LEVEL == 0 {
                flags |= ace.flags & (TO_FILES | TO_FOLDERS);
            }
            if !applies {
                flags |= ONLY_INHERIT;
            }
            if ace.sid != Sid::creator() {
                return [Some(Ace { flags, ..ace.clone() }), None];
            }
            // Hier gilt er für den Besitzer. Weiter unten zählt wieder, wer dort etwas anlegt.
            let further = flags & (TO_FILES | TO_FOLDERS) != 0;
            [applies.then(|| Ace { flags: INHERITED, sid: self.owner.clone(), ..ace.clone() }), further.then(|| Ace { flags: flags | ONLY_INHERIT, ..ace.clone() })]
        };
        let list = self.list.as_ref().map(|list| list.iter().flat_map(pass).flatten().collect());
        let label = self.label.as_ref().and_then(|label| pass(label).into_iter().flatten().next());
        Descriptor { owner: self.owner.clone(), group: self.group.clone(), list, label }
    }

    /// Eigene Rechte für etwas, das `who` hier anlegt. Nur nötig, wenn der Ersteller hier etwas gilt und der Ordner jemand anderem gehört.
    pub fn heir(&self, who: &Sid, directory: bool) -> Option<Self> {
        let wanted = if directory { TO_FILES | TO_FOLDERS } else { TO_FILES };
        let counts = self.list.iter().flatten().any(|ace| ace.sid == Sid::creator() && ace.flags & wanted != 0);
        (counts && self.owner != *who).then(|| Descriptor { owner: who.clone(), ..self.clone() }.inherited(1, directory))
    }

    /// Alles, was dieser Token mit einer Datei darf.
    pub fn allowed(&self, token: &Token) -> u32 {
        let (level, below) = self.floor([0x12_0089, 0x12_0116, 0x12_00a0]);
        self.allowed_of(token, level, below, LOOK, FILE_ALL)
    }
    /// Die Schutzstufe, und was jemand von weiter unten höchstens darf. `general`: Rechte zum Lesen, Schreiben und Ausführen
    pub fn floor(&self, general: [u32; 3]) -> (u32, u32) {
        let label = self.label.as_ref().filter(|label| label.flags & ONLY_INHERIT == 0);
        let (level, policy) = label.and_then(|label| Some((label.level()?, label.mask))).unwrap_or((MEDIUM, NO_WRITE_UP));
        let open = [NO_READ_UP, NO_WRITE_UP, NO_EXECUTE_UP].into_iter().zip(general).filter(|(bit, _)| policy & bit == 0);
        (level, open.fold(0, |all, (_, rights)| all | rights))
    }
    pub fn level(&self) -> u32 {
        self.floor([0; 3]).0
    }
    /// Setzt oder entfernt die Schutzstufe. Über die eigene hinaus geht es nicht, auch nicht dadurch, dass keine mehr dasteht.
    fn set_label(&mut self, label: Option<Ace>, who: &Token) -> Result<(), Status> {
        if self.label == label {
            return Ok(());
        }
        let wanted = label.as_ref().and_then(Ace::level).unwrap_or(MEDIUM);
        self.label = label;
        if wanted.max(self.level()) > who.level() { Err(Status::INVALID_LABEL) } else { Ok(()) }
    }
    /// Was jemand von weiter unten anlegt, bleibt auch dort. Sonst hielte man es später für gewöhnlich. `None`: ist schon so.
    /// Was ein Container anlegt, erkennt man an den Rechten und am Ort.
    pub fn sunk(&self, who: &Token) -> Option<Self> {
        (who.container.is_none() && self.level() > who.level()).then(|| self.clone().at_level(who.level()))
    }
    /// Zieht etwas um, behält es seine Stufe. `None`: Am neuen Ort gilt von selbst dieselbe.
    pub fn keeping_label(&self, old: &Self) -> Option<Self> {
        (self.label != old.label).then(|| Descriptor { label: old.label.clone(), ..self.clone() })
    }
    /// Darf hier irgendein Container oder jemand von weiter unten schreiben? Verbote zählen nicht, denn vielleicht gelten sie nur für einen anderen.
    pub fn is_low(&self) -> bool {
        const CHANGE: u32 = 0x2 | 0x4 | 0x1_0000 | 0x4_0000 | 0x8_0000; // schreiben, anhängen, löschen, Rechte und Besitzer
        self.level() < MEDIUM || self.list.iter().flatten().any(|ace| ace.kind == ALLOW && ace.flags & ONLY_INHERIT == 0 && ace.mask & CHANGE != 0 && ace.sid.is_container())
    }
    /// Bei irgendeiner Art von Objekten: `below` darf höchstens, wer unter `level` steht, `look` sind ihre Rechte zum Ansehen, `all` alle.
    pub fn allowed_of(&self, token: &Token, level: u32, below: u32, look: u32, all: u32) -> u32 {
        let mut granted = self.granted(all, |sid| token.contains(sid), |sid| *sid == token.user || token.contains(sid) || token.denied.contains(sid));
        if !token.limits.is_empty() {
            let limited = |sid: &Sid| token.limits.contains(sid);
            granted &= self.granted(all, limited, limited) | if token.write_only { look } else { 0 };
        }
        if let Some(container) = &token.container {
            let general = |sid: &Sid| *sid == Sid::strict_containers() || !token.is_strict() && *sid == Sid::containers();
            let counts = |sid: &Sid| *sid == container.sid || container.abilities.contains(sid) || general(sid);
            // Ohne Liste darf jeder alles, aber kein Container ist damit gemeint.
            granted &= if self.list.is_some() { self.granted(all, counts, counts) } else { 0 };
        }
        // Was einen Container ausdrücklich nennt, darf er auch ändern, solange es nicht über einem gewöhnlichen Programm steht.
        if token.level() < level && (token.container.is_none() || level > MEDIUM) {
            granted &= below;
        }
        granted
    }
    /// Für wen ein Eintrag gilt
    fn meant<'a>(&'a self, ace: &'a Ace) -> &'a Sid {
        if ace.sid == Sid::owner() { &self.owner } else { &ace.sid }
    }
    /// Geht die Liste durch. Für Verbote zählt mehr als für Erlaubnisse.
    fn granted(&self, all: u32, allows: impl Fn(&Sid) -> bool, denies: impl Fn(&Sid) -> bool) -> u32 {
        let Some(list) = &self.list else { return all };
        let counting = || list.iter().filter(|ace| ace.flags & ONLY_INHERIT == 0);
        // Der Besitzer kann die Rechte immer ansehen und ändern, sonst sperrt er sich aus. Außer die Liste sagt selbst, was er darf.
        let mut granted = if allows(&self.owner) && !counting().any(|ace| ace.sid == Sid::owner()) { READ_CONTROL | WRITE_DAC } else { 0 };
        let mut denied = 0;
        for ace in counting() {
            match ace.kind {
                ALLOW if allows(self.meant(ace)) => granted |= ace.mask & !denied,
                DENY if denies(self.meant(ace)) => denied |= ace.mask & !granted,
                _ => {}
            }
        }
        granted
    }

    /// Übernimmt die Schutzstufe aus `new`, wenn dort eine angegeben ist und `who` das darf.
    pub fn replace_label(&mut self, new: &Partial, who: &Token) -> Result<(), Status> {
        if new.has_label { self.set_label(new.label.clone(), who) } else { Ok(()) }
    }
    /// Übernimmt nur die genannten Teile aus `new`.
    pub fn replace(&mut self, parts: u32, new: &Partial) -> Result<(), Status> {
        if parts & nt::OWNER_SECURITY_INFORMATION != 0 {
            self.owner = new.owner.clone().ok_or(Status::INVALID_OWNER)?;
        }
        if parts & nt::GROUP_SECURITY_INFORMATION != 0 {
            self.group = new.group.clone().ok_or(Status::INVALID_OWNER)?;
        }
        if parts & nt::DACL_SECURITY_INFORMATION != 0 {
            self.list = new.list.clone();
        }
        Ok(())
    }

    /// Niemand darf etwas, Administratoren dürfen das aber ändern.
    pub fn locked() -> Self {
        Descriptor { owner: Sid::admins(), group: Sid::admins(), list: Some(Vec::new()), label: None }
    }
    /// Alle Teile für `bytes`
    pub const PARTS: u32 = 7 | nt::LABEL_SECURITY_INFORMATION;
    /// Größe von `bytes` mit allen Teilen
    pub fn size(&self) -> usize {
        let list = self.list.as_ref().map_or(0, |list| 8 + list.iter().map(|ace| 8 + ace.sid.0.len()).sum::<usize>());
        20 + self.owner.0.len() + self.group.0.len() + list + self.label.as_ref().map_or(0, |ace| 16 + ace.sid.0.len())
    }
    /// Lässt sich das später wieder lesen? Beim Erben kann eine Liste über die Grenze wachsen.
    pub fn check(&self) -> Result<(), Status> {
        Descriptor::parse(&self.bytes(Self::PARTS)).map(drop)
    }

    /// Zusammenhängende Form (self-relative) mit den gewünschten Teilen.
    pub fn bytes(&self, parts: u32) -> Vec<u8> {
        let mut bytes = vec![1u8, 0];
        let has_list = parts & nt::DACL_SECURITY_INFORMATION != 0;
        let label = self.label.as_ref().filter(|_| parts & nt::LABEL_SECURITY_INFORMATION != 0);
        bytes.extend((SELF_RELATIVE | if has_list { HAS_LIST } else { 0 } | if label.is_some() { HAS_SYSTEM_LIST } else { 0 }).to_le_bytes());
        bytes.resize(20, 0);
        for (part, sid, at) in [(nt::OWNER_SECURITY_INFORMATION, &self.owner, 4),
            (nt::GROUP_SECURITY_INFORMATION, &self.group, 8)] {
            if parts & part != 0 {
                put_place(&mut bytes, at);
                bytes.extend(sid.bytes());
            }
        }
        let lists = [(12, label.map(core::slice::from_ref)), (16, self.list.as_deref().filter(|_| has_list))];
        for (at, list) in lists.into_iter().filter_map(|(at, list)| Some((at, list?))) {
            put_place(&mut bytes, at);
            let start = bytes.len();
            let size: usize = 8 + list.iter().map(|ace| 8 + ace.sid.0.len()).sum::<usize>();
            bytes.extend([2, 0]);
            bytes.extend((size as u16).to_le_bytes());
            bytes.extend((list.len() as u16).to_le_bytes());
            bytes.extend([0; 2]);
            for ace in list {
                bytes.extend([ace.kind, ace.flags]);
                bytes.extend((8 + ace.sid.0.len() as u16).to_le_bytes());
                bytes.extend(ace.mask.to_le_bytes());
                bytes.extend(ace.sid.bytes());
            }
            debug_assert!(bytes.len() == start + size);
        }
        bytes
    }

    /// Liest die Form aus `bytes`. Alle Teile müssen da sein.
    pub fn parse(bytes: &[u8]) -> Result<Self, Status> {
        let head = bytes.get(..20).ok_or(Status::INVALID_SECURITY_DESCR)?;
        let place = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as usize;
        let control = u16::from_le_bytes([head[2], head[3]]);
        if head[0] != 1 || control & SELF_RELATIVE == 0 {
            return Err(Status::INVALID_SECURITY_DESCR);
        }
        let part = |at: usize| bytes.get(place(at)..).ok_or(Status::INVALID_SECURITY_DESCR);
        Ok(Descriptor {
            owner: Sid::parse(part(4)?)?,
            group: Sid::parse(part(8)?)?,
            list: match control & HAS_LIST != 0 && place(16) != 0 {
                true => Some(parse_list(part(16)?)?),
                false => None,
            },
            label: match control & HAS_SYSTEM_LIST != 0 && place(12) != 0 {
                true => parse_label(part(12)?)?,
                false => None,
            },
        })
    }
}

/// Trägt in den Kopf ein, dass der nächste Teil am Ende von `bytes` beginnt.
fn put_place(bytes: &mut [u8], at: usize) {
    let place = (bytes.len() as u32).to_le_bytes();
    bytes[at..at + 4].copy_from_slice(&place);
}

fn parse_list(bytes: &[u8]) -> Result<Vec<Ace>, Status> {
    parse_list_for(bytes, map_file_rights)
}
/// `map` macht aus den allgemeinen Rechten die der Objektart.
fn parse_list_for(bytes: &[u8], map: fn(u32) -> u32) -> Result<Vec<Ace>, Status> {
    let short = |bytes: &[u8], at: usize| usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let head = bytes.get(..8).ok_or(Status::INVALID_ACL)?;
    let (size, count) = (short(head, 2), short(head, 4));
    if !matches!(head[0], 2..=4) || size > MAX_LIST {
        return Err(Status::INVALID_ACL);
    }
    let mut rest = bytes.get(8..size).ok_or(Status::INVALID_ACL)?;
    let mut list = Vec::new();
    for _ in 0..count {
        let head = rest.get(..8).ok_or(Status::INVALID_ACL)?;
        let size = short(head, 2);
        // Andere Arten kennen wir nicht. Einfach übergehen könnte ein Verbot verlieren.
        if head[0] > DENY || size < 16 || size > rest.len() {
            return Err(Status::INVALID_ACL);
        }
        let mask = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        list.push(Ace {
            kind: head[0],
            flags: head[1] & if head[1] & (TO_FILES | ONLY_INHERIT) == TO_FILES | ONLY_INHERIT { 0x1f | LATER } else { 0x1f },
            mask: map(mask),
            sid: Sid::parse(&rest[8..size])?,
        });
        rest = &rest[size..];
    }
    Ok(list)
}

/// Der Eintrag mit der Schutzstufe aus einer Systemliste. Einträge zum Mitschreiben stehen auch dort, die zählen hier nicht.
fn parse_label(list: &[u8]) -> Result<Option<Ace>, Status> {
    let &[_, _, low, high, count, more, _, _] = list.first_chunk().ok_or(Status::INVALID_ACL)?;
    let mut rest = list.get(8..u16::from_le_bytes([low, high]).into()).ok_or(Status::INVALID_ACL)?;
    for _ in 0..u16::from_le_bytes([count, more]) {
        let &[kind, flags, low, high, a, b, c, d] = rest.first_chunk().ok_or(Status::INVALID_ACL)?;
        let size = usize::from(u16::from_le_bytes([low, high]));
        let entry = rest.get(..size).filter(|entry| entry.len() >= 8).ok_or(Status::INVALID_ACL)?;
        if kind == LABEL {
            let ace = Ace { kind, flags: flags & 0x1f, mask: u32::from_le_bytes([a, b, c, d]), sid: Sid::parse(&entry[8..])? };
            if ace.mask & !(NO_WRITE_UP | NO_READ_UP | NO_EXECUTE_UP) != 0 {
                return Err(Status::INVALID_PARAMETER);
            }
            return if ace.level().is_some() { Ok(Some(ace)) } else { Err(Status::INVALID_SID) };
        }
        rest = &rest[size..];
    }
    Ok(None)
}

/// SECURITY_DESCRIPTOR aus einem Programm. Dort darf jeder Teil fehlen.
pub struct Partial {
    pub owner: Option<Sid>,
    pub group: Option<Sid>,
    list: Option<Vec<Ace>>,
    /// Ist überhaupt eine Liste angegeben? Dann bedeutet `None`: jeder darf alles.
    pub has_list: bool,
    label: Option<Ace>,
    /// Gilt `label` auch dann, wenn keine darin steht?
    pub has_label: bool,
}

pub fn read_sid(address: u64) -> Result<Sid, Status> {
    let mut bytes = [0u8; 8 + 4 * 15];
    user::read_bytes(address, &mut bytes[..8])?;
    let count = usize::from(bytes[1]);
    if count > 15 {
        return Err(Status::INVALID_SID);
    }
    user::read_bytes(address.wrapping_add(8), &mut bytes[8..8 + 4 * count])?;
    Sid::parse(&bytes[..8 + 4 * count])
}

impl Partial {
    /// Mit Besitzer und Gruppe ist sie vollständig.
    pub fn whole(self) -> Result<Descriptor, Status> {
        let (Some(owner), Some(group)) = (self.owner, self.group) else { return Err(Status::INVALID_SECURITY_DESCR) };
        Ok(Descriptor { owner, group, list: self.list, label: self.label })
    }
    /// Die Schutzstufe. Steht keine darin, ist es die gewöhnliche.
    pub fn level(&self) -> u32 {
        self.label.as_ref().and_then(Ace::level).unwrap_or(MEDIUM)
    }
}

/// Die rohe Zugriffsliste eines Programms. Geprüft ist nur, dass sie nicht zu groß ist.
pub fn read_list(address: u64) -> Result<Vec<u8>, Status> {
    let head: [u16; 4] = read(address)?;
    let size = usize::from(head[1]);
    if !(8..=MAX_LIST).contains(&size) {
        return Err(Status::INVALID_ACL);
    }
    let mut bytes = vec![0; size];
    user::read_bytes(address, &mut bytes)?;
    Ok(bytes)
}
/// Schalter und wo Besitzer, Gruppe, Systemliste und Zugriffsliste liegen
fn read_places(address: u64) -> Result<(u16, [u64; 4]), Status> {
    let head: [u32; 5] = read(address)?;
    let control = (head[0] >> 16) as u16;
    if head[0] as u8 != 1 {
        return Err(Status::INVALID_SECURITY_DESCR);
    }
    let places: [u64; 4] = match control & SELF_RELATIVE != 0 {
        true => [head[1], head[2], head[3], head[4]]
            .map(|place| if place == 0 { 0 } else { address.wrapping_add(place.into()) }),
        false => read(address.wrapping_add(8))?,
    };
    Ok((control, places))
}
/// Liest beide Formen, mit Zeigern (absolute) und zusammenhängend (self-relative).
pub fn read_descriptor(address: u64) -> Result<Partial, Status> {
    read_descriptor_for(address, map_file_rights)
}
pub fn read_descriptor_for(address: u64, map: fn(u32) -> u32) -> Result<Partial, Status> {
    let (control, places) = read_places(address)?;
    let sid = |address: u64| if address == 0 { Ok(None) } else { read_sid(address).map(Some) };
    let has_list = control & HAS_LIST != 0;
    let list = match places[3] {
        // Zwischen den beiden Zugriffen kann das Programm die Größe geändert haben, sie
        // wird deshalb noch einmal aus der Kopie geprüft.
        address if has_list && address != 0 => Some(parse_list_for(&read_list(address)?, map)?),
        _ => None,
    };
    let label = match places[2] {
        address if control & HAS_SYSTEM_LIST != 0 && address != 0 => parse_label(&read_list(address)?)?,
        _ => None,
    };
    Ok(Partial { owner: sid(places[0])?, group: sid(places[1])?, list, has_list, has_label: label.is_some(), label })
}

#[cfg(feature = "selftest")]
impl Descriptor {
    /// Mit einer Schutzstufe, die sich nach `flags` vererbt
    pub fn labelled(self, level: u32, flags: u8) -> Self {
        Descriptor { label: Some(Ace { kind: LABEL, flags, mask: NO_WRITE_UP, sid: Sid::new(16, &[level]) }), ..self }
    }
}
#[cfg(feature = "selftest")]
impl From<&Descriptor> for Partial {
    fn from(rights: &Descriptor) -> Self {
        // Über beide Richtungen der Bytes, dann ist auch das geprüft.
        let rights = Descriptor::parse(&rights.bytes(Descriptor::PARTS)).expect("Rechte nicht lesbar");
        Partial { owner: Some(rights.owner), group: Some(rights.group), list: rights.list, has_list: true, has_label: rights.label.is_some(), label: rights.label }
    }
}

/// Reihenfolge, Verbote und Vererbung wie in MS-DTYP beschrieben
#[cfg(feature = "selftest")]
pub fn test() {
    let ace = |kind, flags, mask, sid| Ace { kind, flags, mask, sid };
    let rights = |list| Descriptor { owner: Sid::system(), group: Sid::system(), list: Some(list), label: None };
    let (user, admin) = (Token::user(), Token::admin());
    let both = TO_FILES | TO_FOLDERS;
    // Was zuerst steht, zählt.
    let deny_first = rights(vec![ace(DENY, 0, 2, Sid::users()), ace(ALLOW, 0, 3, Sid::everyone())]);
    assert!(deny_first.allowed(&user) == 1);
    let allow_first = rights(vec![ace(ALLOW, 0, 3, Sid::everyone()), ace(DENY, 0, 2, Sid::users())]);
    assert!(allow_first.allowed(&user) == 3);
    assert!(rights(vec![]).allowed(&admin) == 0);
    assert!(Descriptor { list: None, ..rights(vec![]) }.allowed(&user) == FILE_ALL);
    assert!(Descriptor { owner: Sid::first_user(), ..rights(vec![]) }.allowed(&user) == READ_CONTROL | WRITE_DAC);
    // Was ausdrücklich für den Besitzer gilt, bekommt nur er, und dafür nichts von selbst.
    let own = |kind, flags| rights(vec![ace(kind, flags, 2, Sid::owner()), ace(ALLOW, 0, 3, Sid::everyone())]);
    let mine = |list| Descriptor { owner: Sid::first_user(), ..list };
    assert!(mine(rights(vec![ace(ALLOW, 0, 2, Sid::owner())])).allowed(&user) == 2 && rights(vec![ace(ALLOW, 0, 2, Sid::owner())]).allowed(&user) == 0);
    assert!(mine(own(DENY, 0)).allowed(&user) == 1 && own(DENY, 0).allowed(&user) == 3);
    assert!(mine(own(DENY, ONLY_INHERIT)).allowed(&user) == READ_CONTROL | WRITE_DAC | 3);

    let parent = rights(vec![ace(ALLOW, both, 1, Sid::everyone()), ace(ALLOW, TO_FILES, 2, Sid::everyone()),
        ace(ALLOW, TO_FOLDERS | ONE_LEVEL, 4, Sid::everyone()), ace(ALLOW, both | ONLY_INHERIT, 8, Sid::everyone()),
        ace(ALLOW, 0, 0x10, Sid::everyone()), ace(ALLOW, both, 0x20, Sid::creator())]);
    for (depth, directory, wanted) in [(0, true, 0x17), (1, true, 0xd), (1, false, 0xb), (2, true, 9), (2, false, 0xb)] {
        let found = parent.inherited(depth, directory).allowed(&user);
        assert!(found == wanted, "Vererbung {depth} {directory}: {found:x} statt {wanted:x}");
    }
    let later = rights(vec![ace(ALLOW, both | ONLY_INHERIT | LATER, 1, Sid::everyone()), ace(DENY, TO_FILES | ONLY_INHERIT | LATER, 2, Sid::everyone()),
        ace(ALLOW, both, 2, Sid::everyone())]);
    for (depth, directory, wanted) in [(0, true, 2), (1, false, 2), (1, true, 3), (2, true, 3), (2, false, 1), (3, false, 1)] {
        let found = later.inherited(depth, directory).allowed(&user);
        assert!(found == wanted, "Vererbung erst weiter unten {depth} {directory}: {found:x} statt {wanted:x}");
    }
    // Schrittweise kommt dasselbe heraus, und auch nach dem Speichern.
    assert!(later.inherited(1, true).inherited(1, false).allowed(&user) == 1 && Descriptor::parse(&later.bytes(7)).is_ok_and(|again| again == later));
    let system = Token { groups: vec![], ..Token::system() };
    assert!(parent.inherited(1, false).allowed(&system) == READ_CONTROL | WRITE_DAC | 0x20);

    // Eingeschränkt: Ein Verbot gilt auch für Gruppen, die sonst nichts mehr zählen, und jeder Zugriff muss zweimal erlaubt sein.
    let only = |sid| rights(vec![ace(ALLOW, 0, 0x3, sid)]);
    let without = user.restricted(&[Sid::users(), Sid::first_user()], 0, vec![], false);
    assert!(deny_first.allowed(&without) == 1 && only(Sid::users()).allowed(&without) == 0 && only(Sid::first_user()).allowed(&without) == 0);
    assert!(Descriptor { owner: Sid::first_user(), ..rights(vec![]) }.allowed(&without) == 0);
    let limited = user.restricted(&[], 0, vec![Sid::users()], false);
    assert!(only(Sid::users()).allowed(&limited) == 3 && only(Sid::everyone()).allowed(&limited) == 0 && only(Sid::authenticated()).allowed(&limited) == 0);
    assert!(only(Sid::everyone()).allowed(&user.restricted(&[], 0, vec![Sid::users()], true)) == 1);
    // Zweimal einschränken nimmt nichts zurück.
    let twice = limited.restricted(&[], 0, vec![Sid::everyone()], false);
    assert!(only(Sid::everyone()).allowed(&twice) == 0 && only(Sid::users()).allowed(&twice) == 0);
    assert!(twice.limits.len() == 1 && !limited.is_within(&twice) && without.is_within(&user) && !user.is_within(&without) && !admin.is_within(&user));
    // Die Stufe kennt nur einen Weg.
    let low = user.clone();
    assert!(low.lower(HIGH).is_err() && low.lower(0x1000).is_ok() && low.lower(MEDIUM).is_err() && only(Sid::users()).allowed(&low) == 1);
    let fallen = admin.clone();
    assert!(admin.is_admin() && fallen.lower(MEDIUM).is_ok() && !fallen.is_admin() && !admin.restricted(&[], 0, vec![Sid::users()], false).is_admin());
    // Wer tiefer steht, ändert nichts, außer das Objekt steht auch dort. Die Regel kann auch das Lesen verbieten oder alles offen lassen.
    let at = |level, policy| Descriptor { label: Some(Ace { kind: LABEL, flags: both, mask: policy, sid: Sid::new(16, &[level]) }), ..rights(vec![ace(ALLOW, both, FILE_ALL, Sid::everyone())]) };
    for (level, policy, wanted) in [(MEDIUM, 1, LOOK), (LOW, 1, FILE_ALL), (0, 7, FILE_ALL), (MEDIUM, 7, 0), (MEDIUM, 3, 0x12_00a0), (MEDIUM, 0, 0x12_01bf)] {
        let found = at(level, policy).allowed(&low);
        assert!(found == wanted && at(level, policy).allowed(&user) == FILE_ALL, "Stufe {level:x} {policy}: {found:x} statt {wanted:x}");
    }
    let deep = at(LOW, 1);
    assert!(deep.is_low() && deep.inherited(2, false).is_low() && Descriptor::parse(&deep.bytes(Descriptor::PARTS)).is_ok_and(|again| again == deep));
    assert!(deep.bytes(Descriptor::PARTS).len() == deep.size() && deep.bytes(7).len() < deep.size());
    let mut change = deep.clone();
    assert!(change.set_label(None, &low) == Err(Status::INVALID_LABEL) && deep.clone().set_label(at(HIGH, 1).label, &user) == Err(Status::INVALID_LABEL));
    let hidden = Ace { flags: both | ONLY_INHERIT, ..deep.label.clone().unwrap() };
    assert!(deep.clone().set_label(Some(hidden), &low) == Err(Status::INVALID_LABEL) && deep.clone().set_label(None, &user).is_ok());
    assert!(deep.sunk(&low).is_none() && at(MEDIUM, 1).sunk(&low).is_some_and(|sunk| sunk.level() == LOW) && at(MEDIUM, 1).sunk(&user).is_none());
    // Im Container zählt nur, was ihn nennt, und nie mehr, als der Benutzer darf.
    let name = |last| Sid::new(15, &[2, 1, 2, 3, 4, 5, 6, last]);
    let inside = user.contained(Container::new(name(7), vec![Sid::ability(1)]).unwrap()).unwrap();
    let strict = inside.clone();
    assert!(strict.make_strict().is_ok() && user.make_strict().is_err() && !inside.is_strict());
    let two = |sid| rights(vec![ace(ALLOW, 0, 3, Sid::users()), ace(ALLOW, 0, 6, sid)]);
    for (sid, wanted) in [(name(7), [2, 2]), (name(8), [0, 0]), (Sid::ability(1), [2, 2]), (Sid::ability(2), [0, 0]), (Sid::containers(), [2, 0]),
        (Sid::strict_containers(), [2, 2]), (Sid::everyone(), [0, 0]), (Sid::first_user(), [0, 0])] {
        assert!([&inside, &strict].map(|token| two(sid.clone()).allowed(token)) == wanted, "Container und {sid}");
    }
    assert!(Descriptor { list: None, ..rights(vec![]) }.allowed(&inside) == 0);
    assert!(Descriptor { owner: Sid::first_user(), ..rights(vec![]) }.allowed(&inside) == 0);
    let barred = rights(vec![ace(DENY, 0, 2, name(7)), ace(ALLOW, 0, 3, Sid::users()), ace(ALLOW, 0, 3, Sid::containers())]);
    assert!(barred.allowed(&inside) == 1 && barred.allowed(&user) == 3 && two(name(7)).at_level(HIGH).allowed(&inside) == 0);
    assert!(inside.is_within(&user) && !user.is_within(&inside) && strict.is_within(&inside) && !inside.is_within(&strict));
    let other = user.contained(Container::new(name(8), vec![]).unwrap()).unwrap();
    assert!(!other.is_within(&inside) && inside.contained(Container::new(name(8), vec![]).unwrap()).is_err());
    assert!(inside.acting_as(&user) == IDENTIFY && inside.acting_as(&other) == IDENTIFY && user.acting_as(&inside) == IMPERSONATE);
    for (sid, abilities) in [(Sid::containers(), vec![]), (Sid::users(), vec![]), (Sid::ability(1), vec![]), (name(7), vec![name(8)]), (name(7), vec![Sid::ability(1); 2])] {
        assert!(Container::new(sid, abilities).is_err());
    }
    assert!(Maker::of(&inside).admits(&inside) && Maker::of(&inside).admits(&user) && !Maker::of(&user).admits(&inside) && !Maker::of(&other).admits(&inside));
    assert!(user.acting_as(&admin) == IDENTIFY && limited.acting_as(&user) == IDENTIFY && user.acting_as(&limited) == IMPERSONATE);
}
