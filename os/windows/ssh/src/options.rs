// SPDX-License-Identifier: GPL-2.0-or-later
//! Angaben beim Aufruf, was `ssh` und `scp` gemeinsam haben
use crate::{fail, sys, Fail};
use alloc::{format, string::String, vec::Vec};

/// Geht die Schalter durch, bis etwas anderes kommt oder `--`. Liefert, wie viele Wörter das waren.
pub fn switches(words: &[String], with_value: &str, mut each: impl FnMut(char, &str) -> Result<(), Fail>) -> Result<usize, Fail> {
    let mut at = 0;
    while let Some(word) = words.get(at).filter(|word| word.len() > 1 && word.starts_with('-')) {
        at += 1;
        if word == "--" {
            break;
        }
        for (i, c) in word.char_indices().skip(1) {
            if !with_value.contains(c) {
                each(c, "")?;
                continue;
            }
            let rest = &word[i + c.len_utf8()..];
            if !rest.is_empty() {
                each(c, rest)?;
            } else if let Some(value) = words.get(at) {
                at += 1;
                each(c, value)?;
            } else {
                return fail(format!("Hinter -{c} fehlt eine Angabe."));
            }
            break;
        }
    }
    Ok(at)
}

/// Was mit einem Server geschieht, den noch niemand kennt
#[derive(Clone, Copy, PartialEq)]
pub enum Strangers {
    Ask,
    Refuse,
    Accept,
}
#[derive(Clone)]
pub struct Options {
    pub port: Option<u16>,
    pub user: Option<String>,
    /// Schlüsseldateien. Leer: die üblichen
    pub keys: Vec<String>,
    pub strangers: Strangers,
    pub known: Option<String>,
    /// Sekunden, bis die Verbindung stehen muss
    pub patience: u64,
    pub with_key: bool,
    pub with_password: bool,
    pub with_questions: bool,
    /// Niemand da, der etwas eingeben könnte
    pub batch: bool,
    pub tries: u32,
    /// Sekunden Stille, nach denen gefragt wird, ob der Server noch da ist. 0: nie
    pub alive: u64,
    pub alive_most: u32,
    pub quiet: bool,
    pub chatty: bool,
    /// 0 beide, 2 IPv4, 23 IPv6
    pub family: i32,
}
impl Options {
    pub const DEFAULT: Options = Options { port: None, user: None, keys: Vec::new(), strangers: Strangers::Ask, known: None, patience: 120, with_key: true, with_password: true,
        with_questions: true, batch: false, tries: 3, alive: 0, alive_most: 3, quiet: false, chatty: false, family: 0 };
    pub fn set_port(&mut self, value: &str) -> Result<(), Fail> {
        // Die erste Angabe zählt, wie bei OpenSSH.
        match value.parse() {
            Ok(port) if port > 0 => self.port.get_or_insert(port),
            _ => return fail(format!("„{value}“ ist kein Port.")),
        };
        Ok(())
    }
    /// `-o Name=Wert`
    pub fn set(&mut self, text: &str) -> Result<(), Fail> {
        let (name, value) = text.split_once(['=', ' ']).unwrap_or((text, ""));
        let value = value.trim_start_matches([' ', '=']).trim().trim_matches('"');
        let (key, low) = (name.trim().to_lowercase(), value.to_lowercase());
        let wrong = || Fail(format!("Bei {name} geht „{value}“ nicht."));
        let flag = || match &low[..] {
            "yes" | "true" => Ok(true),
            "no" | "false" => Ok(false),
            _ => Err(wrong()),
        };
        let number = || value.parse::<u32>().map_err(|_| wrong());
        match &key[..] {
            "port" => self.set_port(value)?,
            "user" => drop(self.user.get_or_insert(value.into())),
            "identityfile" => self.keys.push(value.into()),
            "userknownhostsfile" => self.known = Some(value.into()),
            "stricthostkeychecking" => self.strangers = match &low[..] {
                "ask" => Strangers::Ask,
                "yes" => Strangers::Refuse,
                "no" | "off" | "accept-new" => Strangers::Accept,
                _ => return Err(wrong()),
            },
            "connecttimeout" => self.patience = number()?.max(1).into(),
            "pubkeyauthentication" => self.with_key = flag()?,
            "passwordauthentication" => self.with_password = flag()?,
            "kbdinteractiveauthentication" | "challengeresponseauthentication" => self.with_questions = flag()?,
            "batchmode" => self.batch = flag()?,
            "numberofpasswordprompts" => self.tries = number()?.min(3),
            "serveraliveinterval" => self.alive = number()?.into(),
            "serveralivecountmax" => self.alive_most = number()?.max(1),
            "loglevel" => (self.quiet, self.chatty) = (matches!(&low[..], "quiet" | "fatal" | "error"), low.starts_with("verbose") || low.starts_with("debug")),
            "addressfamily" => self.family = match &low[..] {
                "any" => 0,
                "inet" => 2,
                "inet6" => 23,
                _ => return Err(wrong()),
            },
            // Es gibt nur die genannten Schlüssel, und niemand anderes prüft etwas.
            "identitiesonly" | "checkhostip" | "exitonforwardfailure" | "tcpkeepalive" => drop(flag()?),
            // Was es hier nicht gibt, darf man abschalten.
            "forwardagent" | "forwardx11" | "forwardx11trusted" | "compression" | "controlmaster" | "hashknownhosts" | "updatehostkeys" | "visualhostkey"
                | "gssapiauthentication" | "hostbasedauthentication" | "permitlocalcommand" if flag().ok() == Some(false) => {}
            "proxycommand" | "proxyjump" | "controlpath" if low == "none" => {}
            _ => return fail(format!("Die Einstellung {name} gibt es hier nicht.")),
        }
        Ok(())
    }
    /// Schalter, die `ssh` und `scp` gemeinsam haben. Falsch: Das ist keiner davon.
    pub fn switch(&mut self, c: char, value: &str) -> Result<bool, Fail> {
        match c {
            'i' => self.keys.push(value.into()),
            'o' => self.set(value)?,
            'q' => self.quiet = true,
            'v' => self.chatty = true,
            '4' => self.family = 2,
            '6' => self.family = 23,
            // Der Server darf ohnehin nichts weiterleiten, und Kompression ist nur ein Wunsch.
            'C' => {}
            'F' if value == "none" => {}
            'F' => return fail("Einstellungen aus einer Datei gehen noch nicht."),
            'J' => return fail("Verbindungen über einen anderen Server gehen noch nicht."),
            'c' => return fail("Die Verschlüsselung lässt sich nicht wählen. Es gibt nur sichere."),
            _ => return Ok(false),
        }
        Ok(true)
    }
}
pub fn home() -> Result<String, Fail> {
    sys::env("USERPROFILE").ok_or_else(|| Fail("Es fehlt ein Benutzerordner.".into()))
}
/// Datei aus einer Angabe, `~` steht für den Benutzerordner.
pub fn path(text: &str) -> Result<String, Fail> {
    match text.strip_prefix('~').filter(|rest| rest.starts_with(['/', '\\'])) {
        Some(rest) => Ok(format!("{}{}", home()?, rest.replace('/', "\\"))),
        None => Ok(text.replace('/', "\\")),
    }
}

/// Wohin es geht
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Target {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}
impl Target {
    /// `NAME@HOST`, mit `with_port` auch dahinter `:PORT`. IPv6 darf in eckigen Klammern stehen.
    pub fn read(text: &str, with_port: bool) -> Result<Target, Fail> {
        let (user, place) = text.rsplit_once('@').map_or((None, text), |(user, place)| (Some(user), place));
        let (host, port) = match place.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            Some((host, rest)) => (host, rest.strip_prefix(':')),
            None if with_port => place.split_once(':').map_or((place, None), |(host, port)| (host, Some(port))),
            None => (place, None),
        };
        let mut options = Options::DEFAULT;
        port.map_or(Ok(()), |port| options.set_port(port))?;
        let odd = |text: &str| text.is_empty() || text.starts_with('-') || text.contains(|c: char| c.is_control());
        if odd(host) || host.contains(char::is_whitespace) || user.is_some_and(odd) {
            return fail(format!("„{text}“ ist kein Server."));
        }
        Ok(Target { user: user.map(String::from), host: host.into(), port: options.port })
    }
}
