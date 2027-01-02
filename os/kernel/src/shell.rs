// SPDX-License-Identifier: GPL-2.0-or-later
//! Startet Programme für den Schreibtisch: aus dem Startmenü, beim Anmelden und für gespeicherte Einstellungen.
use crate::{accounts, clipboard, desktop, fat, input, object::Object, power, println, process::{self, Launch, Process}, rights, scheduler::{self, Mutex, NORMAL},
    time::{self, SECOND}};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::Ordering::Relaxed;
use nt::Status;

pub mod files;
pub mod memory;
pub mod pins;
mod run;
mod search;
mod sight;
mod space;

const OPENER: &str = r"C:\Windows\System32\oeffnen.exe";

/// Startet ein Programm im Hintergrund, mit den gewöhnlichen Rechten des Benutzers. Braucht es mehr, wird er gefragt.
fn launch(path: &str, arguments: &str) -> Result<Arc<Process>, String> {
    launch_as(path, arguments, false, false)
}
/// `chosen`: Der Benutzer hat es gerade angeklickt, siehe `Process::unseen`. `admin`: Es soll alles dürfen, auch das hat er selbst gewählt.
fn launch_as(path: &str, arguments: &str, chosen: bool, admin: bool) -> Result<Arc<Process>, String> {
    launch_with(path, arguments, chosen, admin, [None, None, None])
}
fn launch_with(path: &str, arguments: &str, chosen: bool, admin: bool, ends: [Option<(Object, u32)>; 3]) -> Result<Arc<Process>, String> {
    let user = accounts::current();
    let mut token = Arc::new(user.token());
    let file = fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(&token), &fat::Request::reading())
        .map_err(|status| format!("{path}: {}", status.text()))?.0;
    let name = path.rsplit('\\').next().unwrap_or(path);
    let name = name.get(..name.len().saturating_sub(4)).filter(|_| name.to_ascii_lowercase().ends_with(".exe")).unwrap_or(name);
    if admin || rights::is_needed(&file, &token) {
        token = Arc::new(rights::for_program(None, &file, arguments).map_err(|status| match status {
            Status::CANCELLED => format!("{name} braucht Administratorrechte und hat sie nicht bekommen."),
            status => format!("{name} startet nicht: {}", status.text()),
        })?);
    }
    Process::launch(Launch { name, path, file: &file, arguments, directory: &user.home(), token, tab: None,
        session: process::new_session(), ends, chosen, starter: None }).map_err(|status| format!("{name} startet nicht: {}", status.text()))
}
/// Öffnet, was im Startmenü oder in der Leiste gewählt wurde: Programm, Datei, Adresse oder den Papierkorb.
fn open_chosen(path: &str, admin: bool) -> Result<(), String> {
    if path == desktop::start::BIN {
        return launch(desktop::start::FILES, "/papierkorb").map(|process| desktop::launch::started(desktop::start::FILES, process.id));
    }
    // Eine Suche nach Tags
    if path.starts_with('#') && !path.contains('"') {
        return launch(desktop::start::FILES, &format!("\"{path}\"")).map(|process| desktop::launch::started(desktop::start::FILES, process.id));
    }
    // Welches Programm zu einer Datei gehört, steht in der Registry, und die kennt der Kernel nicht.
    if is_address(path) || !path.to_ascii_lowercase().ends_with(".exe") {
        return launch(OPENER, &format!("\"{path}\"")).map(|process| desktop::launch::opens(process.id));
    }
    let process = launch_as(path, "", true, admin)?;
    desktop::launch::started(path, process.id);
    desktop::start::note_used(path);
    Ok(())
}
/// Vor dem Doppelpunkt steht mehr als ein Laufwerk, und nichts beendet die Anführungszeichen.
pub fn is_address(text: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    text.split_once(':').is_some_and(|(scheme, _)| scheme.len() > 1 && scheme.chars().all(fits)) && !text.contains(['"', ' '])
}

/// Holt das Hintergrundbild zurück, das der Benutzer gewählt hat. Bilder zu lesen ist Sache eines Programms, nicht des Kernels.
pub fn apply_settings() {
    static TURN: Mutex<()> = Mutex::new(());
    /// Braucht noch Zeit vom letzten Mal
    static LATE: Mutex<Option<Arc<Process>>> = Mutex::new(None);
    /// So lange wartet das Anmelden, und so lange darf es danach noch weiterlaufen.
    const PATIENCE: u64 = 5 * SECOND;
    const LONGEST: u64 = 120 * SECOND;
    let _turn = TURN.lock();
    if let Some(late) = LATE.lock().take() {
        late.terminate(Status::SUCCESS);
    }
    // Bis die Nummer feststeht, warten alle, die etwas ändern wollen.
    desktop::STARTER.store(u32::MAX, Relaxed);
    desktop::STARTING.store(true, Relaxed);
    let launched = launch(desktop::start::SETTINGS, "/start");
    desktop::STARTER.store(launched.as_ref().map_or(0, |process| process.id), Relaxed);
    if let Ok(process) = launched {
        if !process.finished.wait(time::now() + PATIENCE) {
            // Ist der PC gerade beschäftigt, kommt der Rest der Wahl eben später. Bräche es hier ab, wäre abends alles hell und das Bild ein anderes.
            *LATE.lock() = Some(process.clone());
            let follow = move || {
                if !process.finished.wait(time::now() + LONGEST) {
                    process.terminate(Status::SUCCESS);
                }
                // Inzwischen kann schon das nächste laufen, dann gilt dessen Nummer.
                let _turn = TURN.lock();
                if desktop::STARTER.load(Relaxed) == process.id {
                    LATE.lock().take();
                    // In dieser Reihenfolge, sonst dürfte dazwischen jeder etwas ändern.
                    desktop::STARTING.store(false, Relaxed);
                    desktop::STARTER.store(0, Relaxed);
                }
            };
            if scheduler::spawn("Einstellungen laden", NORMAL, follow).is_some() {
                return;
            }
        }
    }
    desktop::STARTING.store(false, Relaxed);
    desktop::STARTER.store(0, Relaxed);
}

/// Für wen schon gestartet wurde, was beim Anmelden mitstarten soll. Wer nur gesperrt oder kurz gewechselt hat, bekommt es nicht noch einmal.
static WELCOMED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
#[cfg_attr(feature = "selftest", allow(dead_code))] // Der Test prüft `oeffnen.exe` einzeln.
fn welcome() {
    let user = accounts::current();
    if WELCOMED.lock().contains(&user.id) {
        return;
    }
    WELCOMED.lock().push(user.id);
    if let Err(message) = launch(OPENER, "/anmeldung") {
        println!("Autostart: {message}");
    }
    if accounts::wants_setup() {
        if let Err(message) = set_up(&user) {
            println!("Einrichtung: {message}");
        }
    }
}
/// Die Ersteinrichtung bekommt Administratorrechte ohne Karte: Sie gehört zu NyuOS, und noch hat niemand etwas anderes gestartet.
fn set_up(user: &accounts::User) -> Result<(), String> {
    let path = desktop::start::SETTINGS;
    let file = fat::open(&path.encode_utf16().collect::<Vec<_>>()).map_err(|status| format!("{path}: {}", status.text()))?;
    let token = Arc::new(accounts::admin_token(user.id).map_err(|status| String::from(status.text()))?);
    Process::launch(Launch { name: "Einstellungen", path, file: &file, arguments: "/einrichten", directory: &user.home(), token, tab: None, session: process::new_session(), ends: [None, None, None], chosen: true, starter: None })
        .map(drop).map_err(|status| String::from(status.text()))
}
/// Ist dieser Benutzer angemeldet? Vor dem ersten Anmelden ist es niemand.
pub fn is_here(id: u32) -> bool {
    WELCOMED.lock().contains(&id)
}
#[cfg(feature = "selftest")]
pub fn arrive(id: u32) {
    WELCOMED.lock().push(id);
}
/// Wer für welches Konto den Schreibtisch zeichnet, und wie oft er dafür schon starten musste
static KEEPERS: Mutex<Vec<(u32, Option<Arc<Process>>, u32)>> = Mutex::new(Vec::new());
/// Stürzt es öfter ab, bleibt der Schreibtisch bis zum nächsten Anmelden leer.
const MOST_STARTS: u32 = 5;
/// Hat der Kernel dieses Programm für den Schreibtisch gestartet? Ein fremdes darf sich nicht dafür ausgeben. Beim Starten wartet das hier,
/// bis seine Nummer feststeht.
pub fn draws_desktop(process: u32) -> bool {
    KEEPERS.lock().iter().any(|keeper| keeper.1.as_ref().is_some_and(|keeper| keeper.id == process))
}
#[cfg(feature = "selftest")]
pub fn keeper() -> Option<Arc<Process>> {
    KEEPERS.lock().first().and_then(|keeper| keeper.1.clone())
}
/// Startet es, wenn es für den angemeldeten Benutzer noch nicht läuft.
pub fn keep_desktop() {
    let user = accounts::current().id;
    let mut keepers = KEEPERS.lock();
    let old = keepers.iter().position(|keeper| keeper.0 == user);
    let starts = old.map_or(0, |at| keepers[at].2);
    if starts >= MOST_STARTS || old.is_some_and(|at| keepers[at].1.as_ref().is_some_and(|process| !process.finished.wait(0))) {
        return;
    }
    old.map(|at| keepers.swap_remove(at));
    let started = launch(desktop::start::FILES, "/schreibtisch");
    let problem = started.as_ref().err().cloned();
    keepers.push((user, started.ok(), starts + 1));
    drop(keepers);
    if let Some(problem) = problem {
        println!("Schreibtisch: {problem}");
    }
}
/// Holt gerade das nächste Bild, das mit der Sonne wandert.
static SCENE: Mutex<Option<Arc<Process>>> = Mutex::new(None);
/// Hat der Kernel dieses Programm dafür gestartet? Beim Starten wartet das hier, bis seine Nummer feststeht.
pub fn draws_scene(process: u32) -> bool {
    SCENE.lock().as_ref().is_some_and(|one| one.id == process)
}
/// Der Hintergrund braucht die nächsten beiden Bilder. Das läuft nebenher, der Schreibtisch wartet nicht darauf.
pub fn load_scene() {
    const LONGEST: u64 = 120 * SECOND;
    scheduler::spawn("Hintergrund nach Tageszeit", NORMAL, || {
        // Vor dem Anmelden gibt es noch keine Wahl.
        if !is_here(accounts::current().id) {
            return;
        }
        let started = {
            let mut scene = SCENE.lock();
            if scene.as_ref().is_some_and(|old| !old.finished.wait(0)) {
                return;
            }
            *scene = launch(desktop::start::SETTINGS, "/tageszeit").ok();
            scene.clone()
        };
        if let Some(process) = started.filter(|process| !process.finished.wait(time::now() + LONGEST)) {
            process.terminate(Status::SUCCESS);
        }
    });
}
/// Holt die Regler dieses Benutzers, noch bevor er sich anmeldet. Der Startton soll nicht lauter sein, als er es eingestellt hat.
pub fn keep_sound(user: &accounts::User) {
    memory::keep_sound(user, &user.token());
}
/// Dieser Benutzer hat sich abgemeldet.
pub fn forget(id: u32) {
    KEEPERS.lock().retain(|keeper| keeper.0 != id);
    WELCOMED.lock().retain(|&other| other != id);
    memory::save_sound(id);
    memory::save_clock(id);
    memory::save_times(id, true);
    memory::save_care(id, true);
    memory::keep_news(id);
}

/// Ordner mit den Startmenüs, dieselben nennt `shell32` den Installationsprogrammen.
fn menus(user: &accounts::User) -> [String; 2] {
    [r"C:\ProgramData\Startmenü".into(), format!(r"{}\AppData\Roaming\Startmenü", user.home())]
}
/// Arbeitet für das Startmenü: sucht Programme und startet, was gewählt wurde.
fn serve() {
    #[cfg(not(feature = "selftest"))]
    apply_settings();
    desktop::lock::ready();
    loop {
        let next = || desktop::start::next_chosen().map(|path| (path, false)).or_else(|| Some((desktop::start::next_admin()?, true)));
        while let Some((path, admin)) = next() {
            // Für sich allein: Bei einem großen Programm dauert die Prüfung auf Viren, und hier wartet noch anderes.
            let open = move || if let Err(message) = open_chosen(&path, admin) {
                println!("{message}");
                desktop::launch::failed(if path == desktop::start::BIN { desktop::start::FILES } else { &path });
                desktop::notice::show("Programm startet nicht".into(), message, "Klicken zeigt das Protokoll.".into());
            };
            if scheduler::spawn("Programmstart", NORMAL, open).is_none() {
                desktop::notice::show("Programm startet nicht".into(), "Zu wenig Speicher.".into(), String::new());
            }
        }
        while let Some((path, arguments, admin)) = desktop::run::next_order() {
            let open = move || if let Err(message) = run::obey(&path, &arguments, admin) {
                println!("{message}");
                desktop::launch::failed(&path);
                desktop::notice::show("Programm startet nicht".into(), message, "Klicken zeigt das Protokoll.".into());
            };
            if scheduler::spawn("Programmstart", NORMAL, open).is_none() {
                desktop::notice::show("Programm startet nicht".into(), "Zu wenig Speicher.".into(), String::new());
            }
        }
        if desktop::run::wants_browse() && scheduler::spawn("Dateiauswahl", NORMAL, run::browse).is_none() {
            desktop::notice::show("Programm startet nicht".into(), "Zu wenig Speicher.".into(), String::new());
        }
        if let Some(path) = desktop::start::next_show() {
            if let Err(message) = launch(desktop::start::FILES, &format!("/zeigen \"{path}\"")) {
                println!("{message}");
            }
        }
        if let Some(package) = desktop::start::next_remove() {
            // Gefragt wird erst dort, und zwar vom Kernel.
            if let Err(message) = launch(OPENER, &format!("/paket-entfernen \"{package}\"")) {
                println!("{message}");
            }
        }
        while let Some(path) = desktop::dock::next_missing() {
            desktop::dock::set_icon(path.clone(), &files::icon(&path, &accounts::current().token()));
        }
        if desktop::start::remembers() {
            if let Err(message) = launch(desktop::start::SETTINGS, &desktop::energy::changed().map_or("/merken".into(), |plan| format!("/merken {plan}"))) {
                println!("{message}");
            }
        }
        if crate::layouts::wants_detect() {
            if let Err(message) = launch(desktop::start::SETTINGS, "/erkennen") {
                println!("{message}");
                desktop::notice::show("Programm startet nicht".into(), message, "Klicken zeigt das Protokoll.".into());
            }
        }
        if let Some(kind) = desktop::start::next_wish() {
            memory::save_sound(accounts::current().id);
            memory::save_clock(accounts::current().id);
            memory::save_times(accounts::current().id, true);
            memory::save_care(accounts::current().id, true);
            memory::keep_news(accounts::current().id);
            if let Err(message) = power::start(kind) {
                if !desktop::lock::tell(message) {
                    desktop::notice::show("Das geht hier nicht".into(), message.into(), String::new());
                }
            }
        }
        let user = accounts::current();
        let token = Arc::new(user.token());
        while let Some(order) = desktop::notice::next_space() {
            space::obey(order, &user, &token);
        }
        crate::layouts::keep();
        let recent = memory::keep(&user, &token);
        memory::keep_sound(&user, &token);
        memory::keep_clock(&user, &token);
        memory::keep_news(user.id);
        desktop::start::set_programs(user.id, files::programs(&accounts::all_programs(), &menus(&user), &token), recent);
        pins::keep(&user, &token);
        #[cfg(not(feature = "selftest"))]
        if desktop::lock::is_open() && !power::is_ending() {
            keep_desktop();
            welcome();
        }
        // Abgelaufenes aus dem Verlauf der Zwischenablage soll auch dann aus dem Speicher, wenn niemand etwas tut.
        while !desktop::start::WANTED.wait(time::now() + 15 * time::SECOND) {
            clipboard::expire();
            memory::save_sound(user.id);
            memory::save_clock(user.id);
            memory::save_times(user.id, false);
            memory::save_care(user.id, false);
            memory::keep_news(user.id);
            memory::heed_switch(&user, &token);
            pins::keep(&user, &token);
            // Im Selbsttest käme die Warnung sonst dazwischen.
            if !cfg!(feature = "selftest") && desktop::lock::is_open() && !power::is_ending() {
                space::look(&user, &token);
            }
        }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    files::test();
    memory::test();
    space::test();
}
/// Mit echten Dateien
#[cfg(feature = "selftest")]
pub fn test_disk() {
    files::test_disk();
    memory::test_disk();
    pins::test_disk();
    search::test_disk();
    run::test_disk();
    sight::test_disk();
}

pub fn run() -> ! {
    // Im Selbsttest nur dort, wo es um sie geht.
    #[cfg(not(feature = "selftest"))]
    {
        crate::shield::start();
        crate::services::start();
        scheduler::spawn("Pakete", NORMAL, crate::packages::clean_up);
    }
    if scheduler::spawn("Startmenü", NORMAL, serve).is_none() {
        println!("Zu wenig Speicher für das Startmenü");
    }
    if scheduler::spawn("Suche", NORMAL, search::serve).is_none() {
        println!("Zu wenig Speicher für die Suche");
    }
    if scheduler::spawn("Ausführen", NORMAL, run::serve).is_none() {
        println!("Zu wenig Speicher für „Ausführen“");
    }
    // Im Selbsttest käme sonst dazwischen, was es findet.
    #[cfg(not(feature = "selftest"))]
    if scheduler::spawn("Vorschau", NORMAL, sight::serve).is_none() {
        println!("Zu wenig Speicher für die Vorschau");
    }
    if !input::start(&input::front()) {
        println!("Zu wenig Speicher für die Konsole");
    }
    desktop::lock::serve()
}
