// SPDX-License-Identifier: GPL-2.0-or-later
//! Startet die Dienstverwaltung (`services.exe`) und sieht nach ihr. Dienste selbst kennt der Kernel nicht, das ist ein
//! gewöhnliches Programm mit den Rechten des Systems.
use crate::{events, fat, println, process::{self, Launch, Process}, scheduler::{self, Mutex, FOREVER, NORMAL}, security::{self, Sid, Token}, time::{self, MILLISECOND, SECOND}};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::Status;

const PATH: &str = r"C:\Windows\System32\services.exe";
/// Unter dieser Nummer meldet sich niemand an. So überleben Dienste jedes Abmelden, und ihre Fenster sieht keiner.
pub const SEAT: u32 = 0;
/// Mehr Zeit bekommen die Dienste vor dem Ausschalten nicht.
const PATIENCE: u64 = 20 * SECOND;

static MANAGER: Mutex<Option<Arc<Process>>> = Mutex::new(None);
static ENDING: AtomicBool = AtomicBool::new(false);

/// Konto eines Diensts
pub struct Account {
    pub name: &'static str,
    pub home: &'static str,
    number: u32,
}
/// In der Reihenfolge von `PS_ATTRIBUTE_SERVICE`
const ACCOUNTS: [Account; 3] = [
    Account { name: "SYSTEM", home: r"C:\Windows\System32\config\systemprofile", number: 18 },
    Account { name: "LOKALER DIENST", home: r"C:\Windows\ServiceProfiles\LocalService", number: 19 },
    Account { name: "NETZWERKDIENST", home: r"C:\Windows\ServiceProfiles\NetworkService", number: 20 },
];
fn sid(account: &Account) -> Sid {
    Sid::new(5, &[account.number])
}
/// Nummer und Ordner jedes Kontos, unter dem Dienste laufen
pub fn homes() -> impl Iterator<Item = (u32, &'static str)> {
    ACCOUNTS.iter().map(|account| (account.number, account.home))
}
/// Läuft ein Programm mit diesem Token als Dienst?
pub fn account_of(token: &Token) -> Option<&'static Account> {
    ACCOUNTS.iter().find(|account| token.contains(&Sid::service()) && token.user == sid(account))
}
pub fn token(kind: u64) -> Option<Token> {
    let user = sid(ACCOUNTS.get(usize::try_from(kind).ok()?)?);
    // Nur LocalSystem darf alles. Die beiden anderen können nicht mehr als ein gewöhnlicher Benutzer.
    let mut token = if kind == 0 { Token::system() } else { Token::of(user).at(security::SYSTEM) };
    token.groups.push(Sid::service());
    Some(token)
}

pub fn start() {
    if scheduler::spawn("Dienste", NORMAL, watch).is_none() {
        println!("Zu wenig Speicher für die Dienste");
    }
}
/// `first`: Der PC ist gerade angegangen. Daran hängen Aufgaben, die beim Einschalten laufen.
fn launch(first: bool) -> Result<Arc<Process>, Status> {
    let path: alloc::vec::Vec<u16> = PATH.encode_utf16().collect();
    let file = fat::open(&path)?;
    let token = Arc::new(token(0).ok_or(Status::INVALID_PARAMETER)?);
    Process::launch(Launch { name: "services", path: PATH, file: &file, arguments: if first { "/neu" } else { "" }, directory: r"C:\Windows\System32", token, tab: None,
        session: process::new_session(), ends: [None, None, None], chosen: false, starter: None })
}
fn watch() {
    for account in &ACCOUNTS {
        // Von einem schreibgeschützten Datenträger laufen sie auch, nur merken können sie sich dann nichts.
        let _ = fat::make_service_home(account.home, &sid(account));
    }
    let mut pause = SECOND / 10;
    let mut first = true;
    while !ENDING.load(Relaxed) {
        let begin = time::now();
        let process = match launch(core::mem::take(&mut first)) {
            Ok(process) => process,
            Err(status) => {
                println!("Dienste: {}", status.text());
                return;
            }
        };
        *MANAGER.lock() = Some(process.clone());
        // Vielleicht ging der PC genau dazwischen aus.
        if ENDING.load(Relaxed) {
            process.tell_break();
        }
        process.finished.wait(FOREVER);
        if ENDING.load(Relaxed) {
            return;
        }
        println!("Die Dienstverwaltung ist abgestürzt und startet neu.");
        events::add(events::SYSTEM, events::ERROR, events::kind::MANAGER_CRASHED, None, Vec::new());
        // Die neue wüsste nichts von den Diensten, die noch laufen.
        while process::terminate_all(Some(SEAT), Status::CANCELLED) {
            scheduler::sleep_until(time::now() + 10 * MILLISECOND);
        }
        // Stürzt sie immer wieder ab, soll der PC trotzdem benutzbar bleiben.
        pause = if time::now() - begin > 60 * SECOND { SECOND / 10 } else { (pause * 2).min(60 * SECOND) };
        scheduler::sleep_until(time::now() + pause);
    }
}
/// Ist das die Dienstverwaltung selbst? Nur sie meldet dem Ereignisprotokoll etwas im Namen des Systems.
pub fn is_manager(process: &Process) -> bool {
    process.touched.lock().is_empty() && MANAGER.lock().as_ref().is_some_and(|manager| manager.id == process.id)
}
/// Der PC geht aus: Dienste, die das wissen wollen, bekommen etwas Zeit zum Aufräumen.
pub fn shut_down() {
    ENDING.store(true, Relaxed);
    let manager = MANAGER.lock().clone();
    if let Some(process) = manager {
        process.tell_break();
        process.finished.wait(time::now() + PATIENCE);
    }
}

/// Als wäre sie abgestürzt
#[cfg(feature = "selftest")]
pub fn crash() {
    let manager = MANAGER.lock().clone().unwrap();
    manager.terminate(Status::ACCESS_VIOLATION);
    let limit = time::now() + 5 * SECOND;
    while MANAGER.lock().as_ref().unwrap().id == manager.id {
        assert!(time::now() < limit, "Die Dienstverwaltung kommt nicht wieder");
        scheduler::sleep_until(time::now() + 10 * MILLISECOND);
    }
}

/// Umgebung eines Diensts. Einen eigenen Schreibtisch und die Ordner eines Benutzers hat er nicht.
pub fn variables(account: &Account) -> [(&'static str, String); 7] {
    let home = account.home;
    // Das System nimmt wie bei Windows den gemeinsamen Ordner.
    let temp = if account.number == 18 { String::from(fat::SYSTEM_TEMP) } else { format!(r"{home}\AppData\Local\Temp") };
    [("USERNAME", account.name.into()), ("USERPROFILE", home.into()), ("HOMEPATH", home[2..].into()), ("APPDATA", format!(r"{home}\AppData\Roaming")),
        ("LOCALAPPDATA", format!(r"{home}\AppData\Local")), ("TEMP", temp.clone()), ("TMP", temp)]
}
