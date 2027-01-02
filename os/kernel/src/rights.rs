// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragt, ob ein Programm Administratorrechte bekommt oder ob die Einstellungen etwas am System ändern dürfen, und nimmt neue PINs entgegen.
//!
//! Die Karte zeichnet der Kernel selbst (`desktop::rights`), und solange sie da ist, bekommt kein Programm etwas von Maus und
//! Tastatur. Wer Administrator ist, bestätigt mit einem Klick oder, wenn er das so eingestellt hat, mit PIN oder Kennwort. Alle
//! anderen brauchen PIN oder Kennwort von einem.
use crate::{accounts::{self, Person}, events, desktop::{notice::plain, rights::{self as card, Card, WINDOW}}, fat::File, firewall, input, process::Process, resource, scheduler::{Event, Mutex}, security::Token, signature, time::{self, MILLISECOND, SECOND}};
use alloc::{format, string::String, vec, vec::Vec};
use grafik::sign;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::Status;

/// Danach heißt es von selbst nein.
const LONGEST: u64 = 120 * SECOND;
/// So lange dreht sich mindestens das Zeichen, sonst sähe man vom Prüfen nur ein Zucken.
const LEAST: u64 = 350 * MILLISECOND;
/// Nach so vielen Nein fragt ein Programm eine Weile nicht mehr. Sonst fragt es, bis jemand aus Ärger ja sagt.
const MOST_NO: usize = 3;
/// So viele Zeichen vom Auftrag eines Programms zeigt die Karte.
const MOST_SHOWN: usize = 300;
const REST: u64 = 600 * SECOND;

static BUSY: AtomicBool = AtomicBool::new(false);
static FREE: Event = Event::new(false);
/// Programm und wann es ein Nein bekam
static REFUSED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// Was ein Programm laut seinem Manifest braucht
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Usual,
    /// So viel, wie der Benutzer haben kann
    Highest,
    Admin,
}
/// Muss dafür erst jemand gefragt werden?
pub fn is_needed(file: &File, token: &Token) -> bool {
    !token.is_admin() && match resource::level(file) {
        Level::Usual => false,
        Level::Highest => accounts::current().admin,
        Level::Admin => true,
    }
}

/// Ein Programm soll alles dürfen. Liefert die Rechte, mit denen es dann läuft. `caller` ist, wer es starten will.
/// `arguments` bekommt es auf der Befehlszeile mit. Was wir selbst mitliefern, tut damit auch für ein fremdes Programm etwas,
/// deshalb steht das auf der Karte.
pub fn for_program(caller: Option<&Process>, file: &File, arguments: &str) -> Result<Token, Status> {
    let path = String::from_utf16(&file.path()).map_err(|_| Status::OBJECT_NAME_INVALID)?;
    let name = path.rsplit('\\').next().unwrap_or(&path);
    let kind = if resource::sounds_like_setup(name) { "Klassisches Installationsprogramm" } else { "Klassisches Programm" };
    let version = file.version();
    let shell = path.eq_ignore_ascii_case("\\Windows\\System32\\cmd.exe");
    // Milder ist die Karte nur, wenn der Befehl wirklich getippt wurde. Sonst könnte sich jedes Programm hinter `cmd.exe` verstecken.
    // Ohne Aufrufer hat der Benutzer sie gerade selbst im Menü der Konsole gewählt.
    let typed = shell && caller.is_none_or(input::is_shell);
    let ours = typed || firewall::is_ours(&path);
    let words: Vec<&str> = arguments.split_whitespace().collect();
    // `admin BEFEHL` in der Konsole: Auf der Karte zählt der Befehl, nicht die Eingabezeile, die ihn ausführt.
    let words = words.join(" ");
    let command = words.strip_prefix("/s /c \"").and_then(|rest| rest.strip_suffix('"')).filter(|_| shell);
    // Die Prüfsumme hat `msiexec` selbst angehängt, sie sagt niemandem etwas.
    let order = plain(without_sum(command.unwrap_or(&words)));
    let long = order.chars().count() > MOST_SHOWN;
    let mut card = if let Some(card) = package_card(&path, &words) {
        card
    } else if ours {
        Card { name: if command.is_some() || shell && caller.is_none() { "Konsole".into() } else { name.trim_end_matches(".exe").into() }, kind: "Gehört zu NyuOS".into(),
            sign: if shell { sign::PROMPT } else { WINDOW }, question: "Administratorrechte geben?".into(),
            about: if command.is_some() { "Der Befehl darf damit alles am System ändern." } else { "Damit darf das Programm alles am System ändern." }.into(),
            warning: long.then(|| "Der Auftrag ist zu lang, um ihn hier ganz zu zeigen. Erlaube es nur, wenn du das gerade selbst angestoßen hast.".into()),
            rows: vec![("Hersteller", "NyuOS".into()), ("Datei", crate::fat::with_drive(&path))], ..Card::default() }
    } else {
        let signer = signature::signer(file);
        // Wer das Programm unterschrieben hat, steht auf der Karte. Wie der sich nennt, hat er selbst bestimmt.
        let mut rows: Vec<_> = signer.iter().map(|signer| ("Hersteller", plain(signer))).collect();
        rows.push(("Datei", crate::fat::with_drive(&path)));
        Card { name: name.into(), kind: if signer.is_ok() { kind } else { "Hersteller nicht bestätigt" }.into(), sign: WINDOW,
            question: "Administratorrechte geben?".into(), about: "Damit darf das Programm alles am System ändern.".into(),
            warning: signer.err().map(|why| format!("{why} Erlaube es nur, wenn du weißt, woher es kommt.")), rows, ..Card::default() }
    };
    if shell && !typed {
        (card.kind, card.about) = ("Gehört zu NyuOS".into(), "Diesen Befehl hat ein anderes Programm angestoßen. Mit deiner Erlaubnis darf er alles am System ändern.".into());
        card.warning = Some("Erlaube es nur, wenn du weißt, was der Befehl tut.".into());
        card.rows.retain(|row| row.0 != "Hersteller");
        card.rows.insert(0, ("Hersteller", "NyuOS".into()));
    }
    if !order.is_empty() {
        let shown: String = order.chars().take(MOST_SHOWN).collect();
        card.rows.push((if command.is_some() { "Befehl" } else { "Auftrag" }, if long { shown + " …" } else { shown }));
    }
    let token = ask(caller, card)?;
    // Es zählt die Datei, nach der gefragt wurde.
    if file.version() != version { Err(Status::ACCESS_DENIED) } else { Ok(token) }
}
/// Der Auftrag ohne die Prüfsumme am Ende. Steht dahinter noch etwas, bleibt alles stehen, sonst ließe sich dort etwas verstecken.
fn without_sum(words: &str) -> &str {
    words.rsplit_once(" /nyu-summe ").filter(|parts| parts.1.bytes().all(|c| c.is_ascii_hexdigit())).map_or(words, |parts| parts.0)
}
/// `msiexec` arbeitet für ein Paket, deshalb zählt auf der Karte das Paket. Beim Reparieren und Entfernen nennt der Auftrag nur die Kennung
/// eines Programms, das ein Administrator schon installiert hat.
fn package_card(path: &str, words: &str) -> Option<Card> {
    if !path.eq_ignore_ascii_case(r"\Windows\System32\msiexec.exe") {
        return None;
    }
    // Nur die Schreibweise von `msiexec` selbst. Bei jeder anderen sagt die Karte nichts über das Paket, der ganze Auftrag steht ja darunter.
    let own = words.strip_prefix('/').and_then(|rest| rest.split_once(" \"")).filter(|own| own.0.chars().all(|c| c.is_ascii_lowercase()));
    let (switch, rest) = own.unwrap_or(("", ""));
    let (target, more) = rest.split_once('"').unwrap_or(("", ""));
    let more = without_sum(more);
    let is_product = target.starts_with('{') && target.ends_with('}');
    let name = if is_product || target.is_empty() { "Windows Installer" } else { target.rsplit('\\').next().unwrap_or(target) };
    let what = match switch.chars().next() {
        Some('x') => "entfernen",
        Some('f') => "reparieren",
        Some('a') => "auspacken",
        Some('i') if is_product => "ändern",
        _ => "installieren",
    };
    let warning = if !is_product {
        Some("Von wem das Paket kommt, ist nicht bestätigt. Erlaube es nur, wenn du weißt, woher es ist.")
    } else if more.split_whitespace().any(|word| !word.starts_with("/q")) {
        // Was ein Aufrufer sonst noch einstellt, kann das Paket zu etwas anderem bringen.
        Some("Der Auftrag stellt dabei selbst etwas ein. Erlaube es nur, wenn du das gerade angestoßen hast.")
    } else {
        None
    };
    Some(Card { name: plain(name), kind: "Installationspaket".into(), sign: WINDOW, question: format!("Mit Administratorrechten {what}?").into(), about: "Das Paket darf dabei alles am System ändern.".into(),
        warning: warning.map(String::from), rows: if is_product || target.is_empty() { Vec::new() } else { vec![("Paket", plain(target))] }, ..Card::default() })
}
#[cfg(feature = "selftest")]
pub fn test_packages() {
    let card = |words: &str| package_card(r"\Windows\System32\MSIEXEC.exe", words).unwrap();
    let new = card(r#"/i "C:\Ein Ort\a.msi" ORT="C:\b" /qf /nyu-summe 00"#);
    assert!(new.name == "a.msi" && new.question == "Mit Administratorrechten installieren?" && new.warning.is_some() && new.rows == [("Paket", r"C:\Ein Ort\a.msi".into())]);
    let old = card(r#"/x "{11111111-2222-3333-4444-555555555501}" /qf"#);
    assert!(old.name == "Windows Installer" && old.question == "Mit Administratorrechten entfernen?" && old.warning.is_none());
    assert!(card(r#"/i "{11111111-2222-3333-4444-555555555501}" TRANSFORMS="C:\b.mst" /qf"#).warning.is_some());
    // Hinter der Prüfsumme lässt sich nichts verstecken.
    let more = r#"/x "{11111111-2222-3333-4444-555555555501}" /nyu-summe 0 TRANSFORMS="C:\b.mst""#;
    assert!(card(more).warning.is_some() && without_sum(more) == more && without_sum("/x a /nyu-summe 0aF") == "/x a");
    // Ein anderer Name lässt sich nicht vorschieben.
    let hidden = card(r#"/l*v "C:\harmlos.msi" /i C:\b.msi"#);
    assert!(hidden.name == "Windows Installer" && hidden.rows.is_empty() && hidden.warning.is_some());
    assert!(package_card(r"\Benutzer\Nutzer\msiexec.exe", "/i a.msi").is_none());
}
/// Die Einstellungen wollen genau das hier ändern.
pub fn for_change(caller: &Process, what: String) -> Result<(), Status> {
    if caller.token.is_admin() {
        return Ok(());
    }
    ask(Some(caller), change_card(&what)).map(drop)
}
fn change_card(what: &str) -> Card {
    Card { question: "Darf das Programm das?".into(), about: "Mehr als das hier darf es auch danach nicht.".into(),
        rows: vec![("Hersteller", "NyuOS".into()), ("Darf dann", plain(what))], ..settings_card() }
}
fn settings_card() -> Card {
    Card { name: "Einstellungen".into(), kind: "Gehört zu NyuOS".into(), sign: sign::SLIDERS, wished: true, ..Card::default() }
}
/// Das Admin Center will ein Gerät ein- oder ausschalten.
pub fn for_device(caller: &Process, what: String) -> Result<(), Status> {
    if caller.token.is_admin() {
        return Ok(());
    }
    ask(Some(caller), Card { name: "Admin Center".into(), ..change_card(&what) }).map(drop)
}
/// `person` soll selbst bestätigen, dass sie da ist. Rechte gibt es dafür keine.
pub fn for_own(caller: &Process, person: Person, question: &'static str, about: &'static str) -> Result<(), Status> {
    let card = Card { question: question.into(), about: about.into(), buttons: Some(["Abbrechen", "Weiter"]), ..settings_card() };
    alone(Some(caller), || {
        let answers = card::open(Some(&caller.program), card, vec![person], false)?;
        let result = proof(answers).map(drop);
        card::close();
        result
    })
}
/// Ein KI-Agent soll neu sein oder mehr dürfen, oder ein Paket soll installiert werden. Rechte gibt es dafür keine.
pub fn for_agent(caller: &Process, card: Card) -> Result<(), Status> {
    alone(Some(caller), || {
        let answers = card::open(Some(&caller.program), card, Vec::new(), false)?;
        let result = proof(answers).map(drop);
        card::close();
        result
    })
}
/// Ein Paket soll weg. Das trifft alle an diesem PC, deshalb bestätigt es ein Administrator.
pub fn for_removal(caller: &Process, card: Card) -> Result<(), Status> {
    if caller.token.is_admin() {
        return Ok(());
    }
    ask(Some(caller), card).map(drop)
}
/// Eine neue PIN: erst ausweisen, dann zweimal tippen. Das Programm erfährt nur, ob es geklappt hat.
pub fn choose_pin(caller: &Process, person: Person) -> Result<(), Status> {
    let (id, whom) = (person.id, format!("Für {}, nur auf diesem PC", person.name));
    let question = if person.pin.is_some() { "PIN ändern?" } else { "PIN einrichten?" };
    let first = Card { question: question.into(), about: if person.pin.is_some() { "Gib zuerst deine jetzige PIN ein. Die neue kommt im nächsten Schritt." } else { "Gib zuerst dein Kennwort ein. Die PIN kommt im nächsten Schritt." }.into(), buttons: Some(["Abbrechen", "Weiter"]), ..settings_card() };
    let next = |bad: bool, question: &'static str, about: &'static str, hint: &'static str| {
        card::go_on(Card { name: "Neue PIN".into(), kind: whom.clone().into(), sign: sign::PIN, question: question.into(), about: about.into(), hint, buttons: Some(["Abbrechen", "Weiter"]),
            entry: true, bad, wished: true, ..Card::default() })
    };
    const HINT: &str = "Buchstaben gehen auch. Nach mehreren falschen Versuchen wartet NyuOS immer länger.";
    alone(Some(caller), || {
        let answers = card::open(Some(&caller.program), first, vec![person], false)?;
        let typed = || match answer(answers)? {
            card::Answer::Typed(pin) => Ok(pin),
            _ => Err(Status::CANCELLED),
        };
        let choose = || {
            proof(answers)?;
            let mut bad = None;
            loop {
                let (question, about) = bad.unwrap_or(("Welche PIN willst du nehmen?", "Am besten 6 Ziffern oder mehr, ohne Muster."));
                next(bad.is_some(), question, about, HINT)?;
                let pin = typed()?;
                bad = match pin.with(konten::pin::check) {
                    Err(konten::Error::ShortPin) => Some(("Die PIN ist zu kurz", "Nimm mindestens 4 Ziffern, besser 6.")),
                    Err(konten::Error::EasyPin) => Some(("Die PIN ist zu leicht zu raten", "So eine probieren andere zuerst. Nimm Ziffern ohne Muster.")),
                    Err(_) => Some(("Diese PIN geht nicht", "Nimm Ziffern oder Buchstaben, aber nicht zu viele.")),
                    Ok(()) => None,
                };
                if bad.is_some() {
                    continue;
                }
                // Kurz ist erlaubt, aber einmal steht es rot da.
                let short = pin.get().len() < konten::pin::ADVISED;
                next(short, "Noch einmal dieselbe PIN", if short { "So kurz ist nicht empfohlen, sie ist schneller erraten. Willst du sie trotzdem, tipp sie noch einmal." } else { "So merkst du gleich, wenn du dich vertippt hast." }, "")?;
                if pin.get() == typed()?.get() {
                    return pin.with(|pin| accounts::set_pin(id, Some(pin)));
                }
                bad = Some(("Das war nicht dieselbe PIN", "Fang noch einmal von vorn an."));
            }
        };
        let result = choose();
        card::close();
        result
    })
}
/// Zeigt, dass ein Programm angehalten wurde. `None`: Gerade sitzt niemand davor, oder jemand hat den PC gesperrt.
pub fn ask_halted(halted: Card) -> Option<card::Answer> {
    ask_plain(halted, || true)
}
/// Stellt eine Frage der Firewall. `None`: wie eben, oder sie ist nicht mehr offen.
pub fn ask_network(card: Card, is_open: impl Fn() -> bool) -> Option<card::Answer> {
    ask_plain(card, is_open)
}
/// Ein KI-Agent will zu einem Ziel, das nicht auf seiner Liste steht. `None`: wie bei der Firewall
pub fn ask_target(card: Card, is_open: impl Fn() -> bool) -> Option<card::Answer> {
    ask_plain(card, is_open)
}
/// Soll ein Programm, das nicht reagiert, beendet werden? `None`: wie bei der Firewall
pub fn ask_hung(card: Card, is_open: impl Fn() -> bool) -> Option<card::Answer> {
    ask_plain(card, is_open)
}
/// A program wants to be pinned to the taskbar. `None`: nobody decided, because the PC got locked or it took too long.
pub fn ask_pin(caller: &Process, card: Card) -> Result<Option<bool>, Status> {
    // Without a caller for `alone`: The answer must not change how often it was refused more rights.
    alone(None, || {
        let answers = card::open(Some(&caller.program), card, Vec::new(), false)?;
        #[cfg(feature = "selftest")]
        card::tell_shown();
        let answer = answer(answers);
        card::close();
        Ok(match answer {
            Ok(card::Answer::Yes(_)) => Some(true),
            Ok(card::Answer::No) if crate::desktop::lock::is_open() => Some(false),
            _ => None,
        })
    })
}
/// Zeigt eine Karte, die keine Rechte vergibt. Hat sie sich erledigt, bevor sie da war, räumt sie niemand sonst weg.
fn ask_plain(card: Card, is_open: impl Fn() -> bool) -> Option<card::Answer> {
    while BUSY.swap(true, Relaxed) {
        FREE.wait(crate::scheduler::FOREVER);
    }
    let answer = card::open(None, card, Vec::new(), false).ok().and_then(|answers| {
        #[cfg(feature = "selftest")]
        card::tell_shown();
        let answer = loop {
            if !is_open() {
                break card::Answer::Later;
            }
            answers.wait(crate::scheduler::FOREVER);
            if let Some(answer) = card::next_answer() {
                break answer;
            }
        };
        card::close();
        Some(answer).filter(|answer| !matches!(answer, card::Answer::Later))
    });
    BUSY.store(false, Relaxed);
    FREE.signal();
    answer
}
fn ask(caller: Option<&Process>, card: Card) -> Result<Token, Status> {
    alone(caller, || show(caller, card))
}
/// Immer nur eine Karte zugleich, und wer zu oft ein Nein bekam, fragt eine Weile gar nicht mehr.
fn alone<T>(caller: Option<&Process>, work: impl FnOnce() -> Result<T, Status>) -> Result<T, Status> {
    // Aus einer Sandbox heraus fragt niemand nach mehr Rechten, auch nicht, um jemanden damit zu überrumpeln.
    if caller.is_some_and(|caller| caller.token.is_confined()) {
        return Err(Status::ACCESS_DENIED);
    }
    // Wer die Einstellungen bedient, hat selbst geklickt.
    let asker = caller.filter(|caller| !firewall::is_settings(caller)).map(|caller| String::from_utf16_lossy(&caller.program.path).to_lowercase());
    let tired = || asker.as_ref().is_some_and(|asker| {
        let mut refused = REFUSED.lock();
        let now = time::now();
        refused.retain(|(_, when)| *when + REST > now);
        refused.iter().filter(|(path, _)| path == asker).count() >= MOST_NO
    });
    let deadline = time::now() + LONGEST;
    while BUSY.swap(true, Relaxed) {
        if !FREE.wait_program(deadline) {
            return Err(Status::CANCELLED);
        }
    }
    let result = if tired() { Err(Status::CANCELLED) } else { work() };
    BUSY.store(false, Relaxed);
    FREE.signal();
    if let Some(asker) = asker {
        let mut refused = REFUSED.lock();
        match result {
            Ok(_) => refused.retain(|(path, _)| *path != asker),
            Err(Status::CANCELLED) if refused.len() < 256 => refused.push((asker, time::now())),
            _ => {}
        }
    }
    result
}
/// Fragt nach Administratorrechten und liefert sie.
fn show(caller: Option<&Process>, mut card: Card) -> Result<Token, Status> {
    let user = accounts::current();
    let people = if user.admin { accounts::person(user.id).filter(|person| person.secret && accounts::proves()).into_iter().collect() } else { accounts::admins() };
    if !user.admin {
        if people.is_empty() {
            return Err(Status::ACCESS_DENIED);
        }
        card.rows.push(("Angemeldet", format!("{}, kein Administrator", plain(&user.name))));
    }
    let name = card.name.clone();
    let answers = card::open(caller.map(|caller| &*caller.program), card, people, accounts::types_yes())?;
    crate::sound::events::play(user.id, nt::sounds::number("WindowsUAC"));
    let result = proof(answers).and_then(|id| accounts::admin_token(id.unwrap_or(user.id)));
    card::close();
    events::decided(&name, user.id, result.as_ref().ok());
    result
}
fn answer(answers: &Event) -> Result<card::Answer, Status> {
    let deadline = time::now() + LONGEST;
    while answers.wait_program(deadline) {
        if let Some(answer) = card::next_answer() {
            return Ok(answer);
        }
    }
    Err(Status::CANCELLED)
}
/// Wartet, bis jemand auf der Karte bestätigt hat, und liefert, wer. `None`: ein Klick genügte. Alles andere als ein richtiges
/// Kennwort oder eine richtige PIN ist ein Nein.
fn proof(answers: &Event) -> Result<Option<u32>, Status> {
    loop {
        let card::Answer::Yes(who) = answer(answers)? else { return Err(Status::CANCELLED) };
        let Some((id, way, typed)) = who else { return Ok(None) };
        let start = time::now();
        let checked = typed.with(|typed| accounts::check(id, way, typed));
        drop(typed);
        let Err(status) = checked else { return Ok(Some(id)) };
        events::turned_away(Some(id), status);
        crate::scheduler::sleep_until(start + LEAST);
        if !card::refuse(status) {
            return Err(Status::CANCELLED);
        }
    }
}
#[cfg(feature = "selftest")]
pub fn forget_refusals() {
    REFUSED.lock().clear();
}
