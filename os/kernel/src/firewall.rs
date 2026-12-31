// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragt den Benutzer, welche Programme nach außen dürfen und welche Verbindungen annehmen, und merkt sich die Antworten. Durchgesetzt werden sie in `netz`.
//!
//! Eine Regel gilt für eine Datei mit genau diesem Inhalt und für die Arten von Netzen, die der Benutzer angehakt hat. Erlauben kann nur
//! ein Ja auf der Karte, die der Kernel selbst zeichnet. Programme können sie nicht bedienen, auch die Einstellungen nicht.
//!
//! Welche Art das Netz hat, fragt er beim ersten Verbinden. Bis zur Antwort gilt es als öffentlich. Wechselt es, gelten für alle
//! laufenden Programme sofort die Regeln des neuen.
pub mod filters;
pub use filters::{apply, order};
use crate::{desktop::{notice, rights::{self as card, Card, Choice}}, fat::{self, File}, history, identity, network, println, process::{Process, Program}, rights, scheduler::{self, Event, Mutex, FOREVER, NORMAL},
    signature, time::{self, SECOND}, watch};
use alloc::{string::String, sync::{Arc, Weak}, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU8, Ordering::Relaxed};
use netz::{firewall::{decide, describe, nets_of, read_places, read_rules, set_place, set_rule, used, write_places, write_rules, About, Permission, Place, Rule, DOMAIN, EVERYWHERE, PRIVATE, PUBLIC}, sha256::Sha256, wire::Mac};
use nt::Status;

const PLACE: &str = r"C:\Windows\Firewall.txt";
const SETTINGS: &str = r"\programme\einstellungen.exe";
const MONITOR: &str = r"\programme\systemmonitor.exe";
/// Auch das Admin Center, unter dem Namen, den Programme von Windows kennen
const VIEWER: &str = r"\windows\system32\eventvwr.exe";
const FILES: &str = r"\programme\dateien.exe";
const SHOOTER: &str = r"\programme\bildschirmfoto.exe";
const ADMIN: &str = r"\programme\admin center.exe";
const PLACE_NEW: &str = r"C:\Windows\Firewall.neu";
/// Welche Art die Netze haben, die der Benutzer schon kennt
const NETS: &str = r"C:\Windows\Netze.txt";
const NETS_NEW: &str = r"C:\Windows\Netze.neu";
/// Was sonst noch von NyuOS kommt und ins Netz geht. Auch in diesen Ordner schreiben nur Administratoren.
const TOOLS: [&str; 6] = [r"\windows\system32\ssh.exe", r"\windows\system32\scp.exe", r"\windows\system32\curl.exe", r"\windows\system32\zeitabgleich.exe",
    r"\windows\system32\widerruf.exe", r"\windows\system32\aussteller.exe"];
/// Programme von NyuOS, die nichts Besonderes dürfen. Sie fragen wie alle anderen, auf der Karte steht nur, woher sie kommen.
const OWN: [&str; 4] = [r"\programme\uhr.exe", r"\programme\wohlbefinden.exe", r"\programme\klang bearbeiten.exe", r"\programme\fotos.exe"];
/// Mehr Fragen stehen nicht gleichzeitig an, sonst schüttet jemand den Schreibtisch damit zu. Eine mehr dürfen die Einstellungen.
const MOST_QUESTIONS: usize = 8;

/// `None`, solange sie sich nicht lesen ließen. Dann darf niemand nach außen, und nichts wird überschrieben.
static RULES: Mutex<Option<Vec<Rule>>> = Mutex::new(None);
static RUNNING: Mutex<Vec<Running>> = Mutex::new(Vec::new());
static QUESTIONS: Mutex<Vec<Arc<Question>>> = Mutex::new(Vec::new());
static NUMBER: AtomicU32 = AtomicU32::new(1);
/// Jemand hat geantwortet, ohne dass ein Programm darauf wartet, oder der Rechner hängt an einem anderen Netz.
static ANSWERED: Event = Event::new(false);
/// Es gibt etwas zu fragen.
static ASK: Event = Event::new(false);
/// Wird immer vor `RULES` gesperrt, nie danach.
static HERE: Mutex<Here> = Mutex::new(Here { known: None, place: None, asks: false, wished: false });
/// Die Art des Netzes, an dem der Rechner gerade hängt. Ändert sich nur mit gesperrten `RULES`.
static KIND: AtomicU8 = AtomicU8::new(PUBLIC);

struct Here {
    /// `None`, solange sie sich nicht lesen ließen. Dann gilt jedes Netz als öffentlich, und nichts wird überschrieben.
    known: Option<Vec<Place>>,
    /// Sein Router und wie es sich nennt
    place: Option<(Mac, String)>,
    /// Nach seiner Art ist noch zu fragen, `wished`: weil es jemand in den Einstellungen so wollte.
    asks: bool,
    wished: bool,
}
impl Here {
    fn is_at(&self, router: Mac) -> bool {
        self.place.as_ref().is_some_and(|place| place.0 == router)
    }
}

/// Entscheidungen für einen laufenden Prozess
struct Running {
    process: u32,
    /// Das Konto, dem er gehört. Teile des Systems haben keins.
    user: Option<u32>,
    path: String,
    hash: [u8; 32],
    /// Andere Programme, die in ihn eingegriffen haben. Er darf nur, was auch sie dürfen.
    others: Vec<(String, [u8; 32])>,
    /// Nach außen, von außen
    leave: Permission,
    enter: Permission,
    /// Der Kernel hat ihn selbst gestartet, für ihn gilt keine Regel.
    trusted: bool,
    /// Offene Fragen, auf die kein Thread wartet: nach außen, von außen. Das Programm läuft so lange weiter.
    asks: [Option<Arc<Question>>; 2],
    /// Für die Antwort auf die erste: wessen Eintrag das ist, und seit wann es das Programm gibt, falls es neu ist
    asker: Weak<Process>,
    first: Option<u32>,
}
impl Running {
    fn permission(&mut self, incoming: bool) -> &mut Permission {
        if incoming { &mut self.enter } else { &mut self.leave }
    }
    /// Was die Regeln in dem Netz sagen, an dem der Rechner gerade hängt
    fn judge(&self, rules: &[Rule], incoming: bool) -> Permission {
        judge(rules, [(self.path.clone(), self.hash)].iter().chain(&self.others), incoming)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// In diesen Netzen
    Yes(u8),
    No,
    /// Weggedrückt: diesmal nicht
    Later,
}
struct Question {
    number: u32,
    path: String,
    hash: [u8; 32],
    incoming: bool,
    /// Was es will, siehe `Wish`
    wish: Wish,
    /// Greift es in ein anderes Programm ein, wartet auch das auf die Antwort.
    into: Mutex<Option<String>>,
    /// Hersteller, wie er auf der Karte steht, und das Programm, das es gestartet hat
    about: Mutex<About>,
    answer: Mutex<Option<Answer>>,
    done: Event,
    waiting: AtomicU32,
}

impl Question {
    fn answer(&self) -> Option<Answer> {
        *self.answer.lock()
    }
}
/// Was auf der Karte steht, bevor jemand etwas anklickt
#[derive(Clone, Copy)]
struct Wish {
    /// Hier wartet es auf Verbindungen, 0 = noch kein bestimmter Port
    port: u16,
    /// Angehakte Netze
    nets: u8,
    /// Kommt aus den Einstellungen, dort hat gerade jemand geklickt.
    wished: bool,
}
impl Wish {
    /// Ein Programm will hinaus oder erreichbar sein. Unter Fremden ist es das erst, wenn der Benutzer es eigens anhakt.
    fn of_program(port: Option<u16>) -> Self {
        Wish { port: port.unwrap_or(0), nets: if port.is_some() { PRIVATE | DOMAIN } else { EVERYWHERE }, wished: false }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
/// Eine Datei des Kernels. Leer, wenn es sie noch nicht gibt.
pub fn load(place: &str) -> Result<Vec<u8>, Status> {
    match fat::open(&wide(place)).and_then(|file| file.load()) {
        Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => Ok(Vec::new()),
        result => result,
    }
}
/// Läuft vor dem ersten Programm, damit keins durch knappen Speicher oder sein Ende dazwischenkommt.
pub fn init() {
    let text = match load(PLACE) {
        Err(status) => return println!("Firewall-Regeln nicht lesbar: {}", status.text()),
        Ok(text) => text,
    };
    filters::init();
    match load(NETS) {
        Err(status) => println!("Bekannte Netze nicht lesbar: {}", status.text()),
        Ok(text) => HERE.lock().known = Some(core::str::from_utf8(&text).map(read_places).unwrap_or_default()),
    }
    // Ohne diesen Thread bliebe jede Antwort auf eine Frage nach Verbindungen von außen liegen, also bleibt dann alles zu.
    let settles = scheduler::spawn("Firewall", NORMAL, || loop {
        // Zwischendurch nur nachsehen, welche eigenen Regeln gegriffen haben und welche abgelaufen sind.
        while !ANSWERED.wait(filters::look()) {}
        filters::apply();
        arrive();
        identity::settle();
        watch::look();
        settle();
    });
    // Und ohne diesen käme keine Frage auf den Bildschirm.
    let asks = scheduler::spawn("Netzwerkfragen", NORMAL, || {
        // Die Prüfungen der Oberfläche brauchen den Schreibtisch für sich.
        #[cfg(feature = "selftest")]
        crate::selftest::MEASURED.wait(FOREVER);
        loop {
            ASK.wait(FOREVER);
            while ask_next() {}
        }
    });
    if settles.is_some() && asks.is_some() {
        *RULES.lock() = Some(core::str::from_utf8(&text).map(read_rules).unwrap_or_default());
    }
}
fn save(rules: &[Rule]) -> Result<(), Status> {
    fat::replace(PLACE, PLACE_NEW, write_rules(rules).as_bytes())
}
fn with_rules<T>(work: impl FnOnce(&mut Vec<Rule>) -> T) -> Result<T, Status> {
    RULES.lock().as_mut().map(work).ok_or(Status::IO_DEVICE_ERROR)
}

/// Der Rechner hängt an einem anderen Netz, oder es gibt sich erst jetzt zu erkennen. Läuft mit gesperrtem Netzstapel, also nur Bescheid sagen.
pub fn moved() {
    ANSWERED.signal();
}
/// Sieht nach, an welchem Netz der Rechner hängt. Ein unbekanntes gilt als öffentlich, bis der Benutzer etwas anderes sagt.
fn arrive() {
    let mut found = network::place();
    let mut here = HERE.lock();
    // Den Namen sagt der Router nur, wenn die Adresse von ihm kommt. Bei einer selbst eingetragenen gilt der von früher.
    if let Some((router, name)) = found.as_mut().filter(|found| found.1.is_empty()) {
        let known = here.known.iter().flatten().find(|place| place.router == *router).map(|place| &place.name);
        *name = known.or(here.place.as_ref().filter(|place| place.0 == *router).map(|place| &place.1)).cloned().unwrap_or_default();
    }
    let same = here.place.as_ref().map(|place| place.0) == found.as_ref().map(|place| place.0);
    here.place = found;
    if same {
        return;
    }
    let router = here.place.as_ref().map(|place| place.0);
    let kind = here.known.iter().flatten().find(|place| Some(place.router) == router).map(|place| place.kind);
    (here.asks, here.wished) = (router.is_some() && kind.is_none() && here.known.is_some(), false);
    set_kind(kind.unwrap_or(PUBLIC));
    let asks = here.asks;
    drop(here);
    // Eine Karte über das vorige Netz stimmt nicht mehr.
    card::withdraw(0);
    if asks {
        ASK.signal();
    }
}
/// Ab jetzt gelten die Regeln für diese Art von Netz, auch für Programme, die schon laufen. Was dort nicht erlaubt ist, endet sofort.
fn set_kind(kind: u8) {
    let rules_kept = RULES.lock();
    if KIND.swap(kind, Relaxed) == kind {
        return;
    }
    let Some(rules) = &*rules_kept else { return };
    let mut changed = Vec::new();
    for running in RUNNING.lock().iter_mut().filter(|running| !running.trusted) {
        for incoming in [false, true] {
            // Ohne Regel bleibt es, wie es ist: noch nicht gefragt, oder für dieses Mal nein.
            let (old, new) = (*running.permission(incoming), running.judge(rules, incoming));
            if old != Permission::Unknown && new != Permission::Unknown && old != new {
                *running.permission(incoming) = new;
                changed.push((running.process, incoming, new));
            }
        }
    }
    for (process, incoming, permission) in changed {
        if incoming { network::admit(process, permission) } else { network::permit(process, permission) }
    }
    drop(rules_kept);
    filters::apply();
}
/// Die Art des Netzes, 0 = der Rechner hängt gerade an keinem, das sich erkennen lässt. Und sein Name
pub fn here() -> (u8, String) {
    let here = HERE.lock();
    here.place.as_ref().map_or((0, String::new()), |place| (KIND.load(Relaxed), place.1.clone()))
}
/// Nennt der Benutzer das Netz mit diesem Router privat, oder ist es eine Domäne?
pub fn is_home(router: Mac) -> bool {
    kind_of(router) & (PRIVATE | DOMAIN) != 0
}
/// Die Antwort des Benutzers auf die Frage, was für ein Netz das ist. 0: Er hat noch nicht geantwortet.
pub fn kind_of(router: Mac) -> u8 {
    HERE.lock().known.iter().flatten().find(|place| place.router == router).map_or(0, |place| place.kind)
}
/// Die Einstellungen wollen die Art dieses Netzes ändern. Das geht nur auf der Karte, denn davon hängt ab, wer hinaus und herein darf.
pub fn ask_kind(caller: &Process) -> Result<(), Status> {
    if !is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let mut here = HERE.lock();
    if here.place.is_none() || here.known.is_none() {
        return Err(Status::NETWORK_UNREACHABLE);
    }
    (here.asks, here.wished) = (true, true);
    drop(here);
    ASK.signal();
    Ok(())
}
/// Trennt den Rechner vom Netz oder verbindet ihn wieder. Nach einem Neustart ist er immer verbunden.
pub fn set_line(caller: &Process, on: bool) -> Result<(), Status> {
    if !is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    network::set_line(on)
}

/// Bisherige Entscheidungen für einen Prozess, ohne zu fragen: Darf er hinaus, darf jemand herein?
pub fn known(process: u32) -> (Permission, bool) {
    RUNNING.lock().iter().find(|running| running.process == process)
        .map_or((Permission::Unknown, false), |running| (running.leave, running.enter == Permission::Allowed))
}
/// Ein Teil des Systems, das der Kernel selbst gestartet hat, darf ohne Frage hinaus. Greift jemand in ihn ein, gilt auch das nicht mehr.
pub fn trust(process: &Process) -> Result<(), Status> {
    let (all, _) = everyone(process)?;
    let rules = RULES.lock();
    if rules.is_none() || !process.touched.lock().is_empty() {
        return Err(Status::ACCESS_DENIED);
    }
    with_running(process, &all, |running| (running.leave, running.trusted) = (Permission::Allowed, true));
    network::permit(process.id, Permission::Allowed);
    drop(rules);
    Ok(())
}
/// Der Prozess ist zu Ende.
pub fn forget(process: u32) {
    let old = {
        let mut running = RUNNING.lock();
        running.iter().position(|running| running.process == process).map(|at| running.swap_remove(at))
    };
    old.into_iter().flat_map(|old| old.asks).flatten().for_each(|question| leave(&question, false));
    history::ended(process);
    network::ended(process);
}
/// Gibt es zu diesem Prozess schon eine Entscheidung?
pub fn knows(process: u32) -> bool {
    RUNNING.lock().iter().any(|running| running.process == process)
}
/// Alle Prozesse eines Kontos, über die schon entschieden ist, mit ihrem Programm
pub fn running_of(user: u32) -> Vec<(u32, String)> {
    RUNNING.lock().iter().filter(|running| running.user == Some(user)).map(|running| (running.process, running.path.clone())).collect()
}
/// Hat der Benutzer über dieses Programm noch nie entschieden, auch nicht über eine andere Fassung?
fn is_new(path: &str) -> bool {
    with_rules(|rules| rules.iter().all(|rule| rule.path.to_lowercase() != path.to_lowercase())).unwrap_or(false)
}
/// Ändert den Eintrag eines Prozesses, notfalls einen neuen.
fn with_running<T>(process: &Process, all: &[(String, [u8; 32])], work: impl FnOnce(&mut Running) -> T) -> T {
    let mut running = RUNNING.lock();
    let old = running.iter().position(|running| running.process == process.id);
    let at = old.unwrap_or_else(|| {
        running.push(Running { process: process.id, user: process.token.user.account_id(), path: all[0].0.clone(), hash: all[0].1, others: all[1..].to_vec(), leave: Permission::Unknown, enter: Permission::Unknown, trusted: false,
            asks: [None, None], asker: Weak::new(), first: None });
        running.len() - 1
    });
    let result = work(&mut running[at]);
    drop(running);
    if old.is_none() {
        filters::enroll(process.id, all);
    }
    result
}
/// Sein Programm und alle, die in ihn eingegriffen haben
fn everyone_of(running: &Running) -> Vec<(String, [u8; 32])> {
    [(running.path.clone(), running.hash)].into_iter().chain(running.others.iter().cloned()).collect()
}

/// Ein anderes Programm greift zum ersten Mal in diesen Prozess ein. Bisherige Entscheidungen gelten nicht mehr, seine
/// Verbindungen nach außen enden, und ab jetzt zählen beide.
pub fn touched(process: u32) {
    // Mit dieser Sperre entscheidet `ask`. Danach kann keine Antwort mehr kommen, die vom neuen Stand nichts weiß.
    let rules = RULES.lock();
    let old = {
        let mut running = RUNNING.lock();
        running.iter().position(|running| running.process == process).map(|at| running.swap_remove(at))
    };
    network::permit(process, Permission::Unknown);
    network::admit(process, Permission::Unknown);
    network::enroll(process, "", Vec::new());
    drop(rules);
    old.into_iter().flat_map(|old| old.asks).flatten().for_each(|question| leave(&question, false));
}
/// Das Programm selbst und alle, die in den Prozess eingegriffen haben, ohne seine eigenen Helfer. Dazu, wie viele insgesamt eingegriffen
/// haben: Sind es später mehr, gilt eine Antwort von vorher nicht für sie.
pub fn everyone(process: &Process) -> Result<(Vec<(String, [u8; 32])>, usize), Status> {
    let touched = process.touched.lock().clone();
    let own = identify(&process.program)?;
    let mut others = touched.iter().map(|program| identify(program)).collect::<Result<Vec<_>, _>>()?;
    // Den Hersteller nachzusehen dauert, das lohnt sich nur bei Programmen im selben Ordner.
    if others.iter().any(|other| is_beside(&own.0, &other.0)) {
        let maker = signed_by(&own);
        others.retain(|other| {
            let helper = is_beside(&own.0, &other.0) && maker.is_some() && signed_by(other) == maker;
            // Hat der Benutzer über den Helfer selbst entschieden, gilt das weiter.
            !helper || with_rules(|rules| rules.iter().any(|rule| rule.path.to_lowercase() == other.0.to_lowercase())).unwrap_or(true)
        });
    }
    others.insert(0, own);
    Ok((others, touched.len()))
}
/// Liegt es im Ordner dieses Programms oder tiefer? Direkt auf dem Laufwerk zählt nicht, dort liegt alles Mögliche.
fn is_beside(program: &str, other: &str) -> bool {
    let (program, other) = (program.to_lowercase(), other.to_lowercase());
    program.rfind('\\').is_some_and(|end| program[..end].contains('\\') && other.starts_with(&program[..=end]))
}
/// Der bestätigte Hersteller, wenn die Datei noch dieselbe ist
fn signed_by(program: &(String, [u8; 32])) -> Option<String> {
    let file = fat::open(&wide(&program.0)).ok()?;
    let version = file.version();
    let name = signature::signer(&file).ok()?;
    (hash(&file).ok()? == program.1 && file.version() == version).then_some(name)
}
/// Was in diesem Netz für alle zusammen gilt: Ein Nein reicht, ein Ja brauchen alle.
fn judge<'a>(rules: &[Rule], all: impl Iterator<Item = &'a (String, [u8; 32])>, incoming: bool) -> Permission {
    let (mut result, net) = (Permission::Allowed, KIND.load(Relaxed));
    for (path, hash) in all {
        match decide(rules, path, hash, incoming, net) {
            Permission::Denied => return Permission::Denied,
            Permission::Unknown => result = Permission::Unknown,
            Permission::Allowed => {}
        }
    }
    result
}

/// Prüfsumme der Datei, aus der dieses Programm läuft. Wurde sie seitdem geändert oder ersetzt, gibt es keine.
fn identify(program: &Program) -> Result<(String, [u8; 32]), Status> {
    let file = fat::open(&program.path)?;
    let hash = hash(&file)?;
    // Erst danach vergleichen: So fällt auch auf, wer die Datei währenddessen ändert.
    if !program.is_from(&file) {
        return Err(Status::ACCESS_DENIED);
    }
    // Ein Name, der sich nicht als Text schreiben lässt, könnte sonst wie ein anderer aussehen.
    let path = String::from_utf16(&file.path()).map_err(|_| Status::OBJECT_NAME_INVALID)?;
    Ok((fat::with_drive(&path), hash))
}
fn hash(file: &File) -> Result<[u8; 32], Status> {
    let mut hash = Sha256::default();
    file.read(0, file.size().into(), |bytes| {
        hash.add(bytes);
        Ok(())
    })?;
    Ok(hash.finish())
}

/// Prüfsumme der Datei, die unter diesem Pfad liegt, und wie der Pfad richtig heißt
fn identify_path(path: &str) -> Result<(String, [u8; 32]), Status> {
    let file = fat::open(&wide(path))?;
    let hash = hash(&file)?;
    let path = String::from_utf16(&file.path()).map_err(|_| Status::OBJECT_NAME_INVALID)?;
    Ok((fat::with_drive(&path), hash))
}
/// Was der Benutzer in diesem Netz zu diesen Dateien gesagt hat
fn judge_in(rules: &[Rule], files: &[(String, [u8; 32])], incoming: bool) -> Permission {
    judge(rules, files.iter(), incoming)
}

/// Wie `ask`. Hat der Benutzer dem Programm aber eigene Regeln gegeben, sieht der Netzstapel erst nach, ob eine davon passt.
pub fn ask_or_look(process: &Arc<Process>) -> Result<(), Status> {
    if !knows(process.id) {
        let (all, _) = everyone(process)?;
        with_running(process, &all, |_| {});
        if filters::enroll(process.id, &all) {
            return Ok(());
        }
    }
    ask(process)
}
/// Entscheidet für einen Prozess, der nach außen will, und wartet dafür notfalls auf den Benutzer.
pub fn ask(process: &Arc<Process>) -> Result<(), Status> {
    let (all, seen) = everyone(process)?;
    let first = is_new(&all[0].0).then(history::now);
    for (path, hash) in &all {
        match with_rules(|rules| decide(rules, path, hash, false, KIND.load(Relaxed)))? {
            Permission::Unknown if !matches!(question(path, hash, false, Wish::of_program(None), &all[0].0, &origin(process))?, Answer::Yes(_)) => break,
            Permission::Denied => break,
            _ => {}
        }
    }
    // Noch einmal nachsehen, inzwischen könnte sich etwas geändert haben. Ohne Antwort heißt es für dieses Mal nein.
    let allowed = with_rules(|rules| {
        let permission = match judge(rules, all.iter(), false) {
            // Greift jemand Neues ein, während die Frage noch offen ist, gilt die Antwort nicht für ihn.
            Permission::Allowed if process.touched.lock().len() == seen => Permission::Allowed,
            _ => Permission::Denied,
        };
        all.iter().rev().for_each(|(path, _)| used(rules, path, false));
        with_running(process, &all, |running| running.leave = permission);
        network::permit(process.id, permission);
        permission == Permission::Allowed
    })?;
    history::asked(process, &all[0].0, first, allowed);
    Ok(())
}
/// Dieser Prozess wartet auf Verbindungen. Fragt den Benutzer, ob andere Geräte ihn erreichen dürfen, und kehrt sofort zurück.
/// Bis zu einem Ja erfährt niemand, dass es ihn gibt. Weiß es der Benutzer nicht, wird erst beim nächsten Start wieder gefragt.
pub fn offer(process: &Arc<Process>, port: u16) {
    if !is_settled(process, true) {
        let _ = begin(process, Some(port));
    }
}
/// Dieser Prozess will nach außen, wartet aber nicht auf die Antwort. Bis dahin hält der Netzstapel alles zurück, was er schickt.
/// Lässt sich nicht fragen, scheitert es, und beim nächsten Versuch kommt die Frage wieder.
pub fn seek(process: &Arc<Process>) {
    if !is_settled(process, false) && begin(process, None).is_none() {
        network::permit(process.id, Permission::Unknown);
    }
}
/// Ist es schon entschieden, oder steht die Frage schon da?
fn is_settled(process: &Process, incoming: bool) -> bool {
    RUNNING.lock().iter_mut().any(|running| running.process == process.id
        && (*running.permission(incoming) != Permission::Unknown || running.asks[usize::from(incoming)].is_some()))
}
/// Sieht in den Regeln nach und stellt, wenn dort nichts steht, die Frage, ohne auf die Antwort zu warten. `port` = von außen.
/// `None`, wenn das nicht geht.
fn begin(process: &Arc<Process>, port: Option<u16>) -> Option<()> {
    let incoming = port.is_some();
    let (all, seen) = everyone(process).ok()?;
    let first = is_new(&all[0].0).then(history::now);
    let decided = with_rules(|rules| {
        if process.touched.lock().len() != seen {
            return None;
        }
        let permission = judge(rules, all.iter(), incoming);
        all.iter().rev().for_each(|(path, _)| used(rules, path, incoming));
        with_running(process, &all, |running| {
            *running.permission(incoming) = permission;
            if !incoming {
                (running.asker, running.first) = (Arc::downgrade(process), first);
            }
        });
        if incoming {
            network::admit(process.id, permission);
        } else if permission != Permission::Unknown {
            network::permit(process.id, permission);
        }
        // Gefragt wird nach dem ersten, über den noch nichts bekannt ist. Von außen nach dem nächsten erst beim nächsten Mal.
        Some((permission, all.iter().find(|(path, hash)| permission == Permission::Unknown && nets_of(rules, path, hash, incoming).is_none())))
    });
    let (permission, unknown) = decided.ok()??;
    // Nach außen steht die Antwort erst später fest, das trägt dann `settle` ein.
    if incoming || unknown.is_none() {
        history::asked(process, &all[0].0, first, permission == Permission::Allowed);
    }
    let Some((path, hash)) = unknown else { return Some(()) };
    // Eine eigene Regel sagt schon alles, dann braucht es keine Frage.
    if port.map_or_else(|| !network::is_asking(process.id), |port| network::is_ruled(process.id, port)) {
        return Some(());
    }
    let question = raise(path, hash, incoming, Wish::of_program(port), &all[0].0, &origin(process)).ok()?;
    // Ein anderer Thread desselben Programms kann schneller gewesen sein, und ein anderes Programm kann eingegriffen haben.
    let first = with_running(process, &all, |running| {
        let ask = &running.asks[usize::from(incoming)];
        let first = ask.is_none() && *running.permission(incoming) == Permission::Unknown && running.others.len() + 1 == all.len();
        if first {
            running.asks[usize::from(incoming)] = Some(question.clone());
        }
        first
    });
    if !first {
        leave(&question, false);
        return Some(());
    }
    if question.answer().is_some() {
        // Ein anderer Prozess hat dieselbe Frage gestellt und eben eine Antwort bekommen.
        ANSWERED.signal();
    }
    Some(())
}
/// Setzt um, was auf Fragen geantwortet wurde, auf die kein Programm wartet.
fn settle() {
    loop {
        let answered = |running: &Running| running.asks.iter().flatten().find(|question| question.answer().is_some()).cloned();
        let Some(question) = RUNNING.lock().iter().find_map(answered) else { return };
        let incoming = question.incoming;
        let yes = matches!(record(&question), Ok(Answer::Yes(_)));
        let mut later = Vec::new();
        // Nachsehen und umsetzen in einem Zug, sonst käme ein Nein aus den Einstellungen dazwischen und ginge verloren.
        let mut set = |rules: Option<&[Rule]>| {
            let waiting: Vec<(u32, Permission)> = RUNNING.lock().iter_mut()
                .filter(|running| running.asks[usize::from(incoming)].as_ref().is_some_and(|other| Arc::ptr_eq(other, &question)))
                .map(|running| {
                    let permission = match rules.map_or(Permission::Denied, |rules| running.judge(rules, incoming)) {
                        // Ein Ja, aber es hat noch ein anderes Programm eingegriffen, nach dem niemand gefragt hat.
                        Permission::Unknown if yes && !incoming => Permission::Unknown,
                        Permission::Allowed => Permission::Allowed,
                        _ => Permission::Denied,
                    };
                    running.asks[usize::from(incoming)] = None;
                    *running.permission(incoming) = permission;
                    if !incoming {
                        later.push((running.asker.clone(), running.path.clone(), running.first, permission));
                    }
                    (running.process, permission)
                }).collect();
            for &(process, permission) in &waiting {
                match permission {
                    _ if incoming => network::admit(process, permission),
                    Permission::Unknown => {}
                    _ => network::permit(process, permission),
                }
            }
            waiting.len()
        };
        let count = with_rules(|rules| set(Some(rules))).unwrap_or_else(|_| set(None));
        (0..count).for_each(|_| leave(&question, true));
        for (process, path, first, permission) in later {
            let Some(process) = process.upgrade() else { continue };
            match permission {
                Permission::Unknown => seek(&process),
                _ => history::asked(&process, &path, first, permission == Permission::Allowed),
            }
        }
    }
}
/// Neue Frage, oder dieselbe noch einmal, wenn sie schon offen ist. Wer sie nicht mehr braucht, ruft `leave`.
/// `for_path`: das Programm, das hinaus oder erreichbar sein will. `path` kann auch eines sein, das dort eingreift.
/// `from`: siehe `origin`
fn raise(path: &str, hash: &[u8; 32], incoming: bool, wish: Wish, for_path: &str, from: &str) -> Result<Arc<Question>, Status> {
    let most = MOST_QUESTIONS + usize::from(wish.wished);
    let mut questions = QUESTIONS.lock();
    let question = match questions.iter().find(|question| question.path == path && question.hash == *hash && question.incoming == incoming) {
        Some(question) => question.clone(),
        None if questions.len() >= most => return Err(Status::INSUFFICIENT_RESOURCES),
        None => {
            let new = Arc::new(Question { number: NUMBER.fetch_add(1, Relaxed), path: path.into(), hash: *hash, incoming, wish, into: Mutex::new(None), about: Mutex::new(About::new("", if for_path == path { from } else { "" })),
                answer: Mutex::new(None), done: Event::new(true), waiting: AtomicU32::new(0) });
            questions.push(new.clone());
            new
        }
    };
    // Noch unter der Sperre, sonst räumt ein anderer Wartender die Frage weg, bevor dieser zählt.
    question.waiting.fetch_add(1, Relaxed);
    if for_path != path {
        *question.into.lock() = Some(for_path.into());
    }
    ASK.signal();
    Ok(question)
}
/// Einer weniger wartet. Nach dem letzten oder nach einer Antwort verschwinden Frage und Karte.
fn leave(question: &Arc<Question>, answered: bool) {
    let over = {
        let mut questions = QUESTIONS.lock();
        let over = question.waiting.fetch_sub(1, Relaxed) == 1 || answered;
        if over {
            questions.retain(|other| !Arc::ptr_eq(other, question));
        }
        over
    };
    if over {
        card::withdraw(question.number);
    }
}
/// Zeigt die nächste Karte und wartet auf die Antwort. `false`, wenn es nichts mehr zu fragen gibt.
fn ask_next() -> bool {
    // Wer gerade im Admin Center geklickt hat, wartet davor.
    if filters::ask_next() {
        return true;
    }
    // Erst das Netz, davon hängt ab, was die Haken auf den anderen Karten bewirken.
    let place = {
        let here = HERE.lock();
        here.place.clone().filter(|_| here.asks).map(|place| (place, here.wished))
    };
    if let Some(((router, name), wished)) = place {
        ask_place(router, name, wished);
        return true;
    }
    let Some(question) = QUESTIONS.lock().iter().find(|question| question.answer().is_none()).cloned() else { return false };
    let is_open = || QUESTIONS.lock().iter().any(|other| Arc::ptr_eq(other, &question));
    let signer = maker(&question.path, &question.hash);
    let from = question.about.lock().from.clone();
    *question.about.lock() = About::new(signer.as_deref().unwrap_or(""), &from);
    let maker = signer.unwrap_or_else(|| "Unbekannt".into());
    let answer = show(is_open, || {
        let (incoming, port) = (question.incoming, question.wish.port);
        let name = question.path.rsplit('\\').next().unwrap_or(&question.path).into();
        Card::of_network(alloc::vec![("Hersteller", maker.clone()), ("Datei", question.path.clone())], question.wish.wished, Choice {
            number: question.number,
            title: if incoming { ("Dürfen andere Geräte ", name, " erreichen?") } else { ("", name, " ins Netzwerk lassen?") },
            text: explain(incoming, port, question.into.lock().as_deref()),
            hint: if incoming { "In öffentlichen Netzwerken könnten es auch Fremde erreichen." } else { "Deine Antwort gilt, bis sich das Programm ändert." },
            nets: question.wish.nets,
            here: here().0,
            microphone: false,
            plain: false,
        })
    });
    if let Some(answer) = answer {
        *question.answer.lock() = Some(match answer {
            card::Answer::Nets(nets) => Answer::Yes(nets),
            card::Answer::No => Answer::No,
            _ => Answer::Later,
        });
        question.done.signal();
        ANSWERED.signal();
    }
    true
}
/// Was es mit der Frage auf sich hat. `into`: In dieses Programm greift es ein, und dann gilt ein Nein für beide.
fn explain(incoming: bool, port: u16, into: Option<&str>) -> String {
    if let Some(path) = into {
        let name = notice::plain(&notice::shorten(path.rsplit('\\').next().unwrap_or(path), 32, |text| text.chars().count() as i32));
        return if incoming { alloc::format!("Es greift in {name} ein. Ohne dein Ja ist auch {name} nicht erreichbar.") }
            else { alloc::format!("Es greift in {name} ein. Ohne dein Ja bleibt auch {name} ohne Netz.") };
    }
    match (incoming, port) {
        (false, _) => "Es kann dann Daten senden und abrufen.".into(),
        (true, 0) => "Es wartet auf Verbindungen.".into(),
        (true, port) => alloc::format!("Es wartet an Port {port} auf Verbindungen."),
    }
}
/// Fragt nach der Art des Netzes mit diesem Router.
fn ask_place(router: Mac, name: String, wished: bool) {
    let is_open = || {
        let here = HERE.lock();
        here.asks && here.is_at(router)
    };
    let answer = show(is_open, || Card::of_network(Vec::new(), wished, Choice {
        number: 0,
        title: if name.is_empty() { ("Was für ein Netzwerk ist das?", String::new(), "") } else { ("Was für ein Netzwerk ist „", name.clone(), "“?") },
        text: "Danach richtet sich, welche Programme es benutzen dürfen.".into(),
        hint: "Eine Domäne erkennt NyuOS selbst. In den Einstellungen kannst du die Art jederzeit ändern.",
        nets: if KIND.load(Relaxed) == PRIVATE { PRIVATE } else { PUBLIC },
        here: 0,
        microphone: false,
        plain: false,
    }));
    let Some(answer) = answer else { return };
    let mut here = HERE.lock();
    // Inzwischen kann der Rechner woanders hängen.
    if !here.is_at(router) {
        return;
    }
    here.asks = false;
    match answer {
        card::Answer::Nets(kind) => {
            if let Some(known) = &mut here.known {
                set_place(known, Place { router, kind, name });
                let _ = fat::replace(NETS, NETS_NEW, write_places(known).as_bytes()); // Ein schreibgeschützter Datenträger merkt sich nichts.
            }
            set_kind(kind);
            identity::changed(); // Davon hängt auch ab, mit welcher Adresse sich der PC zeigt.
        }
        card::Answer::No => {
            drop(here);
            let _ = network::set_line(false);
        }
        _ => {}
    }
}
/// Zeigt eine Karte, bis jemand antwortet. Wer den PC sperrt, bekommt sie danach noch einmal. `None`: Die Frage hat sich erledigt.
pub fn show(is_open: impl Fn() -> bool, card: impl Fn() -> Card) -> Option<card::Answer> {
    while is_open() {
        match rights::ask_network(card(), &is_open) {
            None => scheduler::sleep_until(time::now() + SECOND),
            answer => return answer.filter(|_| is_open()),
        }
    }
    None
}
/// Wer das Programm gemacht hat. Es zählt nur, was in der Datei steht, nach der gefragt wird.
pub fn maker(path: &str, wanted: &[u8; 32]) -> Option<String> {
    let file = fat::open(&wide(path)).ok()?;
    let version = file.version();
    let signer = signature::signer(&file).ok();
    let known = on_system(path).is_some_and(|path| is_ours(path) || TOOLS.contains(&&path.to_lowercase()[..]) || OWN.contains(&&path.to_lowercase()[..]));
    let name = signer.or_else(|| known.then(|| "NyuOS".into()))?;
    (hash(&file).ok()? == *wanted && file.version() == version).then_some(name)
}
/// Welches andere Programm diesen Prozess gestartet hat. Leer, wenn es NyuOS selbst war oder nicht mehr zu sagen ist.
fn origin(process: &Arc<Process>) -> String {
    let numbered = |id: u32| {
        let mut found = None;
        scheduler::visit_programs(|thread| if found.is_none() && thread.process.id == id { found = Some(thread.process.clone()) });
        found
    };
    let path = |process: &Process| String::from_utf16(&process.program.path).ok().map(|path| fat::with_drive(&path));
    let Some(own) = path(process) else { return String::new() };
    let mut child = process.clone();
    for _ in 0..8 {
        let Some(parent) = numbered(child.parent).filter(|parent| parent.started.0 <= child.started.0) else { break };
        match path(&parent) {
            Some(path) if path.to_lowercase() == own.to_lowercase() => child = parent, // Es hat sich selbst noch einmal gestartet.
            Some(path) if !on_system(&path).is_some_and(|path| is_ours(path) || path.to_lowercase().starts_with(r"\windows\")) => return path,
            _ => break,
        }
    }
    String::new()
}
/// Stellt die Frage und merkt sich ein Ja oder Nein. Fragen zwei nach demselben Programm, reicht eine Antwort.
fn question(path: &str, hash: &[u8; 32], incoming: bool, wish: Wish, for_path: &str, from: &str) -> Result<Answer, Status> {
    let question = raise(path, hash, incoming, wish, for_path, from)?;
    let answered = question.done.wait_program(FOREVER);
    leave(&question, answered);
    if !answered {
        return Err(Status::PROCESS_IS_TERMINATING);
    }
    record(&question)
}
fn record(question: &Question) -> Result<Answer, Status> {
    let (path, hash, incoming) = (&question.path, &question.hash, question.incoming);
    let answer = question.answer().unwrap_or(Answer::Later);
    let nets = match answer {
        Answer::Yes(nets) => nets,
        Answer::No => 0,
        Answer::Later => return Ok(answer),
    };
    with_rules(|rules| {
        // Hat ein anderer Wartender es schon eingetragen?
        if nets_of(rules, path, hash, incoming) != Some(nets) && set_rule(rules, path, incoming, Some((*hash, nets))) {
            describe(rules, path, hash, &question.about.lock());
            let _ = save(rules); // Ein schreibgeschützter Datenträger merkt sich nichts, gefragt wird dann beim nächsten Start.
        }
    })?;
    Ok(answer)
}

/// Alle Regeln als Text
pub fn list() -> String {
    with_rules(|rules| write_rules(rules)).unwrap_or_default()
}
/// Nur die Einstellungen ändern Regeln. Sonst könnte ein verbotenes Programm sein Nein vergessen lassen und so lange fragen,
/// bis der Benutzer nachgibt. In `C:\Programme` schreibt nur ein Administrator.
pub fn is_settings(process: &Process) -> bool {
    is_system_app(process, SETTINGS)
}
/// Gehört diese Datei zu NyuOS? In diesen Ordner schreiben nur Administratoren.
pub fn is_ours(path: &str) -> bool {
    [SETTINGS, MONITOR, FILES, ADMIN, VIEWER].contains(&&path.to_lowercase()[..])
}
/// Dasselbe für einen Pfad mit Laufwerk. Auf anderen als dem mit dem System darf jeder solche Ordner anlegen.
pub fn is_ours_on(path: &str) -> bool {
    on_system(path).is_some_and(is_ours)
}
fn on_system(path: &str) -> Option<&str> {
    path.get(..2).filter(|drive| drive.eq_ignore_ascii_case("c:")).map(|_| &path[2..])
}
pub fn is_files(process: &Process) -> bool {
    is_system_app(process, FILES)
}
/// „Bildschirmfoto“
pub fn is_shooter(process: &Process) -> bool {
    is_system_app(process, SHOOTER)
}
/// Es heißt auch `eventvwr.exe`.
pub fn is_admin_center(process: &Process) -> bool {
    is_system_app(process, ADMIN) || is_system_app(process, VIEWER)
}
/// Der Systemmonitor sieht, welches Programm mit wem verbunden ist.
pub fn is_monitor(process: &Process) -> bool {
    is_system_app(process, MONITOR)
}
fn is_system_app(process: &Process, wanted: &str) -> bool {
    // Hat ein anderes Programm darin etwas geändert, handelt vielleicht das.
    process.touched.lock().is_empty() && fat::open(&process.program.path).is_ok_and(|file| {
        let path = String::from_utf16_lossy(&file.path()).to_lowercase();
        path == wanted && process.program.is_from(&file)
    })
}
/// Ändert eine vorhandene Regel, `None` vergisst sie. Weniger zu erlauben geht sofort, mehr erst nach einem Ja auf der Karte.
pub fn change(caller: &Process, path: &str, incoming: bool, nets: Option<u8>) -> Result<(), Status> {
    if !is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let find = |rules: &mut Vec<Rule>| rules.iter().find(|rule| rule.incoming == incoming && rule.path.to_lowercase() == path.to_lowercase()).cloned();
    let old = with_rules(find)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let more = nets.filter(|nets| nets & !old.nets != 0);
    if let Some(nets) = more {
        if !matches!(question(&old.path, &old.hash, incoming, Wish { port: 0, nets, wished: true }, &old.path, &old.about.from)?, Answer::Yes(_)) {
            return Err(Status::ACCESS_DENIED);
        }
    }
    // Ein Nein gilt sofort, auch wenn es sich nicht speichern lässt. Das meldet erst der Rückgabewert.
    let saved = if more.is_some() { Ok(()) } else {
        with_rules(|rules| {
            set_rule(rules, &old.path, incoming, nets.map(|nets| (old.hash, nets)));
            save(rules)
        })?
    };
    // Laufende Programme betrifft es sofort. Wer hinaus darf, fragt beim nächsten Mal von selbst nach seiner Regel. Wer schon auf
    // Verbindungen wartet, fragt nicht noch einmal und bekommt sein Ja hier, aber nur mit demselben Inhalt. Die Sperre hält
    // `touched` solange auf, sonst bliebe nach einem Eingriff offen, was gerade geschlossen wurde.
    let rules = RULES.lock();
    let permission = |running: &Running| match nets {
        Some(0) => Permission::Denied,
        Some(_) => match rules.as_ref().map_or(Permission::Denied, |rules| running.judge(rules, incoming)) {
            Permission::Allowed if !incoming => Permission::Unknown,
            permission => permission,
        },
        None => Permission::Unknown,
    };
    let running: Vec<(u32, Permission)> = {
        let mut running = RUNNING.lock();
        let concerns = |running: &Running| [&running.path].into_iter().chain(running.others.iter().map(|(path, _)| path))
            .any(|path| path.to_lowercase() == old.path.to_lowercase());
        running.iter_mut().filter(|running| concerns(running)).map(|running| {
            *running.permission(incoming) = permission(running);
            running.trusted = false;
            (running.process, *running.permission(incoming))
        }).collect()
    };
    for (process, permission) in running {
        if incoming { network::admit(process, permission) } else { network::permit(process, permission) }
    }
    saved
}

/// Greifen mehrere Programme ineinander, reicht ein Nein, und ein Ja brauchen alle.
#[cfg(feature = "selftest")]
pub fn test() {
    let program = |name: &str| (String::from(name), [name.len() as u8; 32]);
    let [yes, no, new] = ["ja", "nein", "neu.exe"].map(program);
    let mut rules = Vec::new();
    for (program, nets) in [(&yes, EVERYWHERE), (&no, 0)] {
        set_rule(&mut rules, &program.0, false, Some((program.1, nets)));
    }
    for (all, expected) in [(&[&yes][..], Permission::Allowed), (&[&yes, &no], Permission::Denied), (&[&no, &yes], Permission::Denied),
        (&[&yes, &new], Permission::Unknown), (&[&new, &yes], Permission::Unknown), (&[&new, &no], Permission::Denied)] {
        assert!(judge(&rules, all.iter().copied(), false) == expected);
        assert!(judge(&rules, all.iter().copied(), true) == Permission::Unknown);
    }

    // Helfer liegen im Ordner des Programms.
    let main = r"C:\Programme\Mozilla Firefox\firefox.exe";
    for (other, expected) in [(r"c:\programme\mozilla firefox\crashhelper.exe", true), (r"C:\Programme\Mozilla Firefox\tief\hilfe.exe", true),
        (r"C:\Programme\Mozilla Firefox alt\hilfe.exe", false), (r"C:\Programme\anderes.exe", false), (r"D:\Programme\Mozilla Firefox\hilfe.exe", false)] {
        assert!(is_beside(main, other) == expected, "{other}");
    }
    assert!(!is_beside(r"C:\firefox.exe", r"C:\Programme\hilfe.exe"));

    // Wer in ein anderes Programm eingreift, hält auch das auf. Das steht auf der Karte, und dessen Name verstellt sie nicht.
    assert!(explain(false, 0, None) == "Es kann dann Daten senden und abrufen.");
    assert!(explain(false, 0, Some(r"C:\Programme\firefox.exe")) == "Es greift in firefox.exe ein. Ohne dein Ja bleibt auch firefox.exe ohne Netz.");
    let long = explain(true, 4000, Some(&alloc::format!("C:\\{}\u{202e}.exe", "lang".repeat(50))));
    assert!(long.chars().count() < 140 && !long.contains('\u{202e}'), "{long}");

    // Ein anderes Netz: Für laufende Programme gilt sofort, was dort erlaubt ist, und nur, worüber schon entschieden war.
    const NUMBERS: [u32; 3] = [u32::MAX - 1, u32::MAX - 2, u32::MAX - 3];
    let before = KIND.load(Relaxed);
    let kept = with_rules(|rules| {
        let kept = rules.clone();
        for (incoming, nets) in [(false, PRIVATE | PUBLIC), (true, PRIVATE)] {
            set_rule(rules, &new.0, incoming, Some((new.1, nets)));
        }
        kept
    }).unwrap();
    for (number, permission, trusted) in [(NUMBERS[0], Permission::Allowed, false), (NUMBERS[1], Permission::Unknown, false), (NUMBERS[2], Permission::Allowed, true)] {
        RUNNING.lock().push(Running { process: number, user: None, path: new.0.clone(), hash: new.1, others: Vec::new(), leave: permission, enter: permission, trusted,
            asks: [None, None], asker: Weak::new(), first: None });
    }
    for (kind, leave, enter) in [(DOMAIN, false, false), (PRIVATE, true, true), (PUBLIC, true, false), (DOMAIN, false, false), (PUBLIC, true, false)] {
        set_kind(kind);
        assert!(known(NUMBERS[0]) == (if leave { Permission::Allowed } else { Permission::Denied }, enter), "Netz {kind}");
        assert!(known(NUMBERS[1]) == (Permission::Unknown, false) && known(NUMBERS[2]) == (Permission::Allowed, true), "Netz {kind}");
    }
    RUNNING.lock().retain(|running| !NUMBERS.contains(&running.process));
    with_rules(|rules| *rules = kept).unwrap();
    set_kind(before);
}
