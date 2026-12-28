// SPDX-License-Identifier: GPL-2.0-or-later
//! Den Server erkennen und sich anmelden
use crate::{complain, console, fail, net::Session, options::{home, path, Options, Strangers, Target}, sys, Fail};
use alloc::{format, string::String, vec::Vec};
use krypto::Secret;
use ssh::{keys::{KeyError, KeyFile, Public}, known::{self, Verdict}, Event};

/// Verbindet und meldet an. Danach fehlt nur noch der Kanal.
pub fn enter(target: &Target, options: &Options) -> Result<Session, Fail> {
    let port = options.port.or(target.port).unwrap_or(22);
    let user = target.user.clone().or_else(|| options.user.clone()).or_else(|| sys::env("USERNAME")).ok_or_else(|| Fail("Es fehlt ein Benutzername: ssh NAME@SERVER".into()))?;
    let place = known::place(&target.host, port);
    let list = match &options.known {
        Some(file) => path(file)?,
        None => format!("{}\\.ssh\\known_hosts", home()?),
    };
    let known = match sys::read_file(&list) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(sys::FILE_NOT_FOUND | sys::PATH_NOT_FOUND) => String::new(),
        // Ohne die Liste fiele ein falscher Server nicht auf.
        Err(error) => return fail(format!("{list}: {}", sys::message(error))),
    };
    let mut session = Session::open(&target.host, port, &user, &known::kinds(&known, &place), options)?;
    let Event::HostKey(key) = session.event()? else { return fail("Der Server zeigt keinen Schlüssel.") };
    session.deadline = None;
    if options.chatty {
        complain(&format!("Verbunden mit {}, Port {port}. Server: {}. Schlüssel: {} {}", session.address, session.client.version(), key.kind(), key.fingerprint()));
    }
    if let Err(fail) = check(&key, &known, &list, &place, &session.address, options) {
        session.client.distrust();
        session.close();
        return Err(fail);
    }
    session.client.trust();
    authenticate(&mut session, &user, &target.host, options)?;
    Ok(session)
}

fn check(key: &Public, known: &str, list: &str, place: &str, address: &str, options: &Options) -> Result<(), Fail> {
    let (kind, print) = (key.kind(), key.fingerprint());
    let verdict = known::check(known, place, key);
    match verdict {
        Verdict::Known => return Ok(()),
        Verdict::Changed(line) => return fail(format!("ACHTUNG: Der Server zeigt einen anderen Schlüssel als bisher!\r\n\
            Vielleicht gibt sich jemand für ihn aus und liest mit. Vielleicht wurde er auch nur neu eingerichtet.\r\n\
            Neuer Schlüssel ({kind}): {print}\r\n\
            Frage nach, ob das stimmt. Erst dann Zeile {line} in {list} löschen.\r\n\
            Die Verbindung zu {place} wurde abgelehnt.")),
        Verdict::Revoked(line) => return fail(format!("ACHTUNG: Der Schlüssel dieses Servers ist gesperrt (Zeile {line} in {list}).\r\nDie Verbindung zu {place} wurde abgelehnt.")),
        Verdict::New | Verdict::OtherKind(_) => {}
    }
    let shown = if place.contains(address) { place.into() } else { format!("{place} ({address})") };
    // Kennt die Liste schon einen Schlüssel anderer Art, muss immer jemand hinsehen.
    let other = if let Verdict::OtherKind(line) = verdict { Some(line) } else { None };
    let hint = other.map_or(String::new(), |line| format!("ACHTUNG: Bisher hatte er einen Schlüssel anderer Art (Zeile {line} in {list}).\r\n"));
    let refuse = |why: &str| fail(format!("{hint}Der Server {shown} ist nicht bekannt, {why}.\r\nSein Schlüssel ({kind}): {print}"));
    if options.strangers != Strangers::Accept || other.is_some() {
        if options.strangers == Strangers::Refuse {
            return refuse("und unbekannte sind nicht erlaubt");
        }
        if options.batch {
            return refuse("und niemand kann gefragt werden");
        }
        let mut question = format!("Ob {shown} wirklich dieser Server ist, lässt sich nicht prüfen.\r\n{hint}Sein Schlüssel ({kind}): {print}\r\nTrotzdem verbinden (ja/nein/Fingerabdruck)? ");
        loop {
            let Some(answer) = console::ask(&question, true) else { return refuse("und niemand hat zugestimmt") };
            match String::from_utf8_lossy(&answer).trim() {
                text if text == print || text.eq_ignore_ascii_case("ja") || text.eq_ignore_ascii_case("yes") => break,
                text if text.eq_ignore_ascii_case("nein") || text.eq_ignore_ascii_case("no") => return fail("Nicht verbunden."),
                _ => question = "Bitte „ja“, „nein“ oder den Fingerabdruck: ".into(),
            }
        }
    }
    // Merken
    if let Some((folder, _)) = list.rsplit_once('\\') {
        sys::make_folder(folder);
    }
    let gap = if known.is_empty() || known.ends_with('\n') { "" } else { "\n" };
    let saved = sys::open(list, sys::Open::Append).map(|file| {
        let done = sys::write_all(file, format!("{gap}{}", known::entry(place, key)).as_bytes());
        sys::close(file);
        done
    });
    if saved != Ok(true) {
        complain(&format!("Der Server ließ sich nicht merken: {list}"));
    } else if !options.quiet {
        complain(&format!("{place} ist ab jetzt bekannt."));
    }
    Ok(())
}

/// Schlüsseldateien, die es gibt
fn keys(options: &Options) -> Result<Vec<(String, KeyFile)>, Fail> {
    let mut found = Vec::new();
    let named = !options.keys.is_empty();
    let files = if named { options.keys.iter().map(|file| path(file)).collect::<Result<_, _>>()? }
        else { ["id_ed25519", "id_ecdsa", "id_rsa"].into_iter().map(|name| Ok(format!("{}\\.ssh\\{name}", home()?))).collect::<Result<Vec<_>, Fail>>()? };
    for file in files {
        let bytes = match sys::read_file(&file) {
            Ok(bytes) => Secret::from(bytes),
            Err(error) => {
                if named {
                    complain(&format!("Schlüsseldatei {file}: {}", sys::message(error)));
                }
                continue;
            }
        };
        match KeyFile::read(core::str::from_utf8(&bytes).unwrap_or_default()) {
            Ok(key) => found.push((file, key)),
            Err(KeyError::Unknown(why)) => complain(&format!("Schlüsseldatei {file}: {why}")),
            Err(_) => complain(&format!("Schlüsseldatei {file}: Sie ist beschädigt.")),
        }
    }
    Ok(found)
}
/// Unterschreibt mit diesem Schlüssel. Falsch: Es wurde nichts daraus.
fn use_key(session: &mut Session, file: &str, key: &KeyFile, options: &Options) -> bool {
    let mut opened = key.open(b"");
    for _ in 0..3 {
        if !matches!(opened, Err(KeyError::Password)) || options.batch {
            break;
        }
        let Some(password) = console::ask(&format!("Kennwort für den Schlüssel {file}: "), false) else { return false };
        if password.is_empty() {
            return false;
        }
        opened = key.open(&password);
    }
    match opened {
        Ok(key) if session.client.try_key(&key) => return true,
        Err(KeyError::Password) => complain(&format!("Schlüsseldatei {file}: Das Kennwort fehlt oder ist falsch.")),
        _ => complain(&format!("Schlüsseldatei {file}: Sie ist beschädigt.")),
    }
    false
}
fn authenticate(session: &mut Session, user: &str, host: &str, options: &Options) -> Result<(), Fail> {
    let mut keys = if options.with_key { keys(options)?.into_iter() } else { Vec::new().into_iter() };
    let mut current: Option<(String, KeyFile)> = None;
    let (mut tries, mut rounds, mut keyboard) = (options.tries, 0, options.with_questions);
    // Hat eben jemand etwas eingegeben? Und hat der Server auf keyboard-interactive noch nichts gefragt?
    let (mut last_answered, mut silent) = (false, false);
    let (mut methods, mut partly) = (Vec::<String>::new(), false);
    loop {
        let refused = match session.event()? {
            Event::Ready => {
                session.client.ask_methods();
                false
            }
            Event::Banner(text) => {
                if !options.quiet {
                    sys::write(2, &text.replace('\n', "\r\n"), false);
                }
                false
            }
            Event::LoggedIn => return Ok(()),
            Event::Refused { methods: new, partly: good } => {
                if options.chatty {
                    complain(&format!("Möglich ist: {}", new.join(", ")));
                }
                (methods, partly) = (new, good);
                true
            }
            Event::KeyWelcome => match &current {
                Some((file, key)) => !use_key(session, file, key, options),
                None => return fail("Der Server nimmt einen Schlüssel an, den niemand angeboten hat."),
            },
            Event::Expired(text) => return fail(format!("Das Kennwort ist abgelaufen und muss erst auf dem Server geändert werden. {text}")),
            Event::Questions { title, text, prompts } => {
                rounds += 1;
                if rounds > 20 {
                    return fail("Der Server fragt immer weiter.");
                }
                let mut answers = Vec::new();
                for line in [title, text].iter().filter(|line| !line.trim().is_empty() && !prompts.is_empty()) {
                    complain(&line.trim().replace('\n', "\r\n"));
                }
                for prompt in &prompts {
                    // Der Name des Servers steht davor: So sieht niemand die Frage für eine von uns an.
                    let question = format!("({user}@{host}) {}", prompt.text.replace('\n', "\r\n"));
                    answers.push(console::ask(&question, prompt.visible).ok_or_else(|| Fail("Nicht angemeldet.".into()))?);
                }
                if !prompts.is_empty() {
                    tries = tries.saturating_sub(1);
                    (last_answered, silent) = (true, false);
                }
                session.client.answer(&answers);
                false
            }
            other => return fail(format!("Unerwartet beim Anmelden: {other:?}")),
        };
        if !refused {
            continue;
        }
        // Fragt der Server nichts und lehnt gleich ab, bringt es nichts, das noch einmal zu versuchen.
        keyboard &= !core::mem::take(&mut silent);
        let answered = core::mem::take(&mut last_answered);
        if answered && !partly && tries > 0 {
            complain("Das war nicht richtig.");
        }
        let has = |name: &str| methods.iter().any(|method| method == name);
        if has("publickey") {
            current = keys.next();
            if let Some((_, key)) = &current {
                session.client.offer_key(&key.public);
                continue;
            }
        }
        if tries > 0 && !options.batch {
            if keyboard && has("keyboard-interactive") {
                silent = true;
                session.client.try_keyboard();
                continue;
            }
            if options.with_password && has("password") {
                let password = console::ask(&format!("Kennwort für {user}@{host}: "), false).ok_or_else(|| Fail("Nicht angemeldet.".into()))?;
                tries -= 1;
                last_answered = true;
                session.client.try_password(&password);
                continue;
            }
        }
        return fail(format!("Anmeldung als {user}@{host} abgelehnt ({}).", methods.join(", ")));
    }
}
