// SPDX-License-Identifier: GPL-2.0-or-later
//! Anmelden (RFC 4252, 4256) und ein Kanal (RFC 4254)
use crate::{keys::{self, Private, Public}, transport::{News, Transport}, wire::{Error, Put, Reader, Result}, Random};
use alloc::{string::String, vec, vec::Vec};
use krypto::Secret;

mod code {
    pub const SERVICE_REQUEST: u8 = 5;
    pub const SERVICE_ACCEPT: u8 = 6;
    pub const AUTH_REQUEST: u8 = 50;
    pub const AUTH_FAILURE: u8 = 51;
    pub const AUTH_SUCCESS: u8 = 52;
    pub const AUTH_BANNER: u8 = 53;
    /// Bedeutet je nach Verfahren etwas anderes: Schlüssel angenommen, Kennwort abgelaufen oder Fragen.
    pub const AUTH_MORE: u8 = 60;
    pub const AUTH_ANSWER: u8 = 61;
    pub const GLOBAL_REQUEST: u8 = 80;
    pub const REQUEST_SUCCESS: u8 = 81;
    pub const REQUEST_FAILURE: u8 = 82;
    pub const OPEN: u8 = 90;
    pub const OPEN_DONE: u8 = 91;
    pub const OPEN_FAILURE: u8 = 92;
    pub const WINDOW: u8 = 93;
    pub const DATA: u8 = 94;
    pub const EXTENDED_DATA: u8 = 95;
    pub const EOF: u8 = 96;
    pub const CLOSE: u8 = 97;
    pub const REQUEST: u8 = 98;
    pub const DONE: u8 = 99;
    pub const FAILURE: u8 = 100;
}
/// So viel darf der Server schicken, bevor wir es abgeholt haben.
const WINDOW: u32 = 2 << 20;
const PACKET: u32 = 32 * 1024;
/// Unser Kanal, es gibt nur diesen.
const OURS: u32 = 0;
const SESSION: &[u8] = b"session";

#[derive(Debug, PartialEq, Eq)]
pub struct Prompt {
    pub text: String,
    /// Darf man sehen, was getippt wird?
    pub visible: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// Weiter geht es erst nach `trust`.
    HostKey(Public),
    /// Verschlüsselt, das Anmelden kann beginnen.
    Ready,
    Banner(String),
    /// Abgelehnt. Womit es weitergehen kann, und ob das letzte Verfahren gut war und nur nicht reicht
    Refused { methods: Vec<String>, partly: bool },
    /// Mit diesem Schlüssel ginge es. Jetzt unterschreiben.
    KeyWelcome,
    /// Das Kennwort ist abgelaufen.
    Expired(String),
    /// keyboard-interactive
    Questions { title: String, text: String, prompts: Vec<Prompt> },
    LoggedIn,
    Opened,
    NotOpened(String),
    /// Antwort auf `pty`, `command` und Ähnliches, in derselben Reihenfolge
    Answer(bool),
    Output(Vec<u8>),
    Errors(Vec<u8>),
    /// Es kommt nichts mehr.
    End,
    ExitCode(u32),
    /// Ein Signal hat das Programm beendet.
    Killed(String),
    Closed,
}
#[derive(Clone, Copy, PartialEq)]
enum Asked {
    Nothing,
    Service,
    None,
    Key,
    Password,
    Keyboard,
}
#[derive(Default)]
struct Channel {
    theirs: u32,
    opened: bool,
    /// So viel dürfen wir noch schicken, und so viel auf einmal.
    room: u32,
    packet: u32,
    /// So viel darf der Server noch schicken, und so viel davon haben wir abgeholt.
    window: u32,
    taken: u32,
    closed: bool,
}

pub struct Client {
    transport: Transport,
    user: String,
    asked: Asked,
    logged_in: bool,
    channel: Channel,
    /// So viele Anfragen sind noch offen.
    waiting: usize,
    /// Darauf hat der Server noch nicht geantwortet.
    pings: u32,
}
impl Client {
    /// `known` nennt die Arten von Schlüsseln, die für diesen Server schon bekannt sind.
    pub fn new(random: Random, user: &str, known: &[&str]) -> Self {
        Client { transport: Transport::new(random, known), user: user.into(), asked: Asked::Nothing, logged_in: false, channel: Channel::default(), waiting: 0, pings: 0 }
    }
    pub fn feed(&mut self, bytes: &[u8]) {
        self.transport.feed(bytes);
    }
    /// Das muss zum Server. Wer etwas davon abgeschickt hat, nimmt es vorn heraus.
    pub fn outgoing(&mut self) -> &mut Vec<u8> {
        &mut self.transport.outgoing
    }
    /// Es staut sich. Dann soll niemand mehr etwas lesen, das neue Antworten auslöst.
    pub fn is_full(&self) -> bool {
        self.transport.is_full()
    }
    pub fn version(&self) -> String {
        self.transport.version()
    }
    pub fn trust(&mut self) {
        self.transport.trust();
    }
    pub fn hang_up(&mut self) {
        self.transport.hang_up(11);
    }
    /// Der Schlüssel des Servers gefällt uns nicht.
    pub fn distrust(&mut self) {
        self.transport.hang_up(9);
    }
    /// Ab und zu rufen, mit der Uhr in Millisekunden.
    pub fn tick(&mut self, now: u64) {
        self.transport.renew(now);
    }
    #[cfg(test)]
    pub fn renew_now(&mut self) {
        self.transport.renew_now();
    }
    /// Lebt der Server noch? Zählt, wie viele Fragen offen sind.
    pub fn ping(&mut self) -> u32 {
        let mut out = vec![code::GLOBAL_REQUEST];
        out.string(b"keepalive@openssh.com");
        out.flag(true);
        self.transport.send(out);
        self.pings += 1;
        self.pings
    }

    // Anmelden

    fn auth(&self, method: &str) -> Vec<u8> {
        let mut out = vec![code::AUTH_REQUEST];
        for part in [self.user.as_bytes(), b"ssh-connection", method.as_bytes()] {
            out.string(part);
        }
        out
    }
    /// Fragt, welche Verfahren es gibt. Manche Server lassen einen schon damit hinein.
    pub fn ask_methods(&mut self) {
        let out = self.auth("none");
        self.asked = Asked::None;
        self.transport.send(out);
    }
    pub fn try_password(&mut self, password: &[u8]) {
        let mut out = Secret::from(self.auth("password"));
        out.flag(false);
        out.string(password);
        self.asked = Asked::Password;
        self.transport.send(out);
    }
    pub fn try_keyboard(&mut self) {
        let mut out = self.auth("keyboard-interactive");
        out.string(b"");
        out.string(b"");
        self.asked = Asked::Keyboard;
        self.transport.send(out);
    }
    pub fn answer(&mut self, answers: &[Secret]) {
        let mut out = Secret::new(&[code::AUTH_ANSWER]);
        out.number(answers.len() as u32);
        answers.iter().for_each(|answer| out.string(answer));
        self.transport.send(out);
    }
    /// Verfahren, das der Server für diesen Schlüssel nimmt
    fn algorithm(&self, key: &Public) -> &'static str {
        match key {
            Public::Rsa { .. } => match &self.transport.accepts {
                Some(all) if !all.split(',').any(|name| name == keys::RSA_512) && all.split(',').any(|name| name == keys::RSA_256) => keys::RSA_256,
                _ => keys::RSA_512,
            },
            key => key.name(),
        }
    }
    fn key_request(&self, key: &Public, signed: bool) -> Vec<u8> {
        let mut out = self.auth("publickey");
        out.flag(signed);
        out.string(self.algorithm(key).as_bytes());
        out.string(&key.write());
        out
    }
    /// Fragt, ob es mit diesem Schlüssel ginge. So muss niemand umsonst dessen Kennwort eingeben.
    pub fn offer_key(&mut self, key: &Public) {
        let out = self.key_request(key, false);
        self.asked = Asked::Key;
        self.transport.send(out);
    }
    pub fn try_key(&mut self, key: &Private) -> bool {
        let mut out = self.key_request(&key.public, true);
        let mut message = Vec::new();
        message.string(self.transport.session());
        message.raw(&out);
        let Some(signature) = key.sign(self.algorithm(&key.public), &message) else { return false };
        out.string(&signature);
        self.asked = Asked::Key;
        self.transport.send(out);
        true
    }

    // Kanal

    pub fn open(&mut self) {
        let mut out = vec![code::OPEN];
        out.string(SESSION);
        out.number(OURS);
        out.number(WINDOW);
        out.number(PACKET);
        self.channel = Channel { window: WINDOW, ..Channel::default() };
        self.transport.send(out);
    }
    fn to_channel(&self, kind: u8) -> Vec<u8> {
        let mut out = vec![kind];
        out.number(self.channel.theirs);
        out
    }
    fn request(&mut self, name: &str, answer: bool, more: impl FnOnce(&mut Vec<u8>)) {
        let mut out = self.to_channel(code::REQUEST);
        out.string(name.as_bytes());
        out.flag(answer);
        more(&mut out);
        self.waiting += usize::from(answer);
        self.transport.send(out);
    }
    pub fn pty(&mut self, term: &str, (columns, rows): (u32, u32)) {
        self.request("pty-req", true, |out| {
            out.string(term.as_bytes());
            [columns, rows, 0, 0].into_iter().for_each(|number| out.number(number));
            out.string(&[0]); // keine besonderen Einstellungen
        });
    }
    pub fn resize(&mut self, (columns, rows): (u32, u32)) {
        self.request("window-change", false, |out| [columns, rows, 0, 0].into_iter().for_each(|number| out.number(number)));
    }
    pub fn shell(&mut self) {
        self.request("shell", true, |_| {});
    }
    pub fn command(&mut self, line: &str) {
        self.request("exec", true, |out| out.string(line.as_bytes()));
    }
    pub fn subsystem(&mut self, name: &str) {
        self.request("subsystem", true, |out| out.string(name.as_bytes()));
    }
    /// So viel nimmt `write` gerade an.
    pub fn room(&self) -> usize {
        let Channel { opened, closed, room, packet, .. } = self.channel;
        if opened && !closed && !self.is_full() { room.min(packet).min(PACKET) as usize } else { 0 }
    }
    /// Schickt so viel davon, wie gerade geht.
    pub fn write(&mut self, bytes: &[u8]) -> usize {
        let count = bytes.len().min(self.room());
        if count > 0 {
            let mut out = self.to_channel(code::DATA);
            out.string(&bytes[..count]);
            self.channel.room -= count as u32;
            self.transport.send(out);
        }
        count
    }
    pub fn write_end(&mut self) {
        if self.channel.opened && !self.channel.closed {
            let out = self.to_channel(code::EOF);
            self.transport.send(out);
        }
    }
    pub fn close(&mut self) {
        if self.channel.opened && !core::mem::replace(&mut self.channel.closed, true) {
            let out = self.to_channel(code::CLOSE);
            self.transport.send(out);
        }
    }
    /// So viele Bytes der Ausgabe sind weiterverarbeitet, der Server darf wieder so viele schicken.
    pub fn taken(&mut self, count: usize) {
        self.channel.taken = self.channel.taken.saturating_add(count as u32);
        if self.channel.taken >= WINDOW / 2 && !self.channel.closed {
            let mut out = self.to_channel(code::WINDOW);
            out.number(self.channel.taken);
            self.channel.window += self.channel.taken;
            self.channel.taken = 0;
            self.transport.send(out);
        }
    }

    /// Was als Nächstes passiert ist. `None`: Erst muss wieder etwas vom Server kommen.
    pub fn next(&mut self) -> Result<Option<Event>> {
        while !self.is_full() {
            match self.transport.next()? {
                None => return Ok(None),
                Some(News::HostKey(key)) => return Ok(Some(Event::HostKey(key))),
                Some(News::Ready) => {
                    let mut out = vec![code::SERVICE_REQUEST];
                    out.string(b"ssh-userauth");
                    self.asked = Asked::Service;
                    self.transport.send(out);
                }
                Some(News::Packet(packet)) => {
                    let event = if self.logged_in { self.connected(&packet)? } else { self.login(&packet)? };
                    if event.is_some() {
                        return Ok(event);
                    }
                }
            }
        }
        Ok(None)
    }
    fn login(&mut self, packet: &[u8]) -> Result<Option<Event>> {
        const UNEXPECTED: Error = Error::Broken("unerwartete Antwort beim Anmelden");
        let mut from = Reader(&packet[1..]);
        let asked = self.asked;
        Ok(Some(match packet[0] {
            code::SERVICE_ACCEPT if asked == Asked::Service => {
                self.asked = Asked::Nothing;
                Event::Ready
            }
            code::AUTH_BANNER => {
                let text = from.text()?;
                Event::Banner(text)
            }
            code::AUTH_FAILURE if !matches!(asked, Asked::Nothing | Asked::Service) => {
                let methods = from.names()?.split(',').filter(|name| !name.is_empty()).take(32).map(String::from).collect();
                self.asked = Asked::Nothing;
                Event::Refused { methods, partly: from.flag()? }
            }
            code::AUTH_SUCCESS if !matches!(asked, Asked::Nothing | Asked::Service) => {
                self.logged_in = true;
                Event::LoggedIn
            }
            code::AUTH_MORE => match asked {
                Asked::Key => Event::KeyWelcome,
                Asked::Password => Event::Expired(from.text()?),
                Asked::Keyboard => {
                    let (title, text, _) = (from.text()?, from.text()?, from.string()?);
                    let count = from.number()?;
                    if count > 32 {
                        return Err(Error::Broken("zu viele Fragen"));
                    }
                    let prompts = (0..count).map(|_| Ok(Prompt { text: from.text()?, visible: from.flag()? })).collect::<Result<_>>()?;
                    Event::Questions { title, text, prompts }
                }
                _ => return Err(UNEXPECTED),
            },
            _ => return Err(UNEXPECTED),
        }))
    }
    fn connected(&mut self, packet: &[u8]) -> Result<Option<Event>> {
        const UNEXPECTED: Error = Error::Broken("Nachricht für einen Kanal, den es nicht gibt");
        let mut from = Reader(&packet[1..]);
        let kind = packet[0];
        match kind {
            code::GLOBAL_REQUEST => {
                from.string()?;
                if from.flag()? {
                    self.transport.send(vec![code::REQUEST_FAILURE]);
                }
                return Ok(None);
            }
            code::REQUEST_SUCCESS | code::REQUEST_FAILURE => {
                self.pings = self.pings.saturating_sub(1);
                return Ok(None);
            }
            // Weiterleitungen hat niemand bestellt.
            code::OPEN => {
                from.string()?;
                let mut out = vec![code::OPEN_FAILURE];
                out.number(from.number()?);
                out.number(1);
                out.string(b"");
                out.string(b"");
                self.transport.send(out);
                return Ok(None);
            }
            // Ein verspätetes Wort zum Anmelden
            50..80 => return Ok(None),
            code::OPEN_DONE..=code::FAILURE => {}
            _ => return Err(Error::Broken("unbekannte Nachricht")),
        }
        if from.number()? != OURS || self.channel.window == 0 && !self.channel.opened {
            return Err(UNEXPECTED);
        }
        if !self.channel.opened {
            return match kind {
                code::OPEN_DONE => {
                    (self.channel.theirs, self.channel.room, self.channel.packet) = (from.number()?, from.number()?, from.number()?);
                    if self.channel.packet == 0 {
                        return Err(Error::Broken("Pakete ohne Inhalt"));
                    }
                    self.channel.opened = true;
                    Ok(Some(Event::Opened))
                }
                code::OPEN_FAILURE => {
                    from.number()?;
                    Ok(Some(Event::NotOpened(from.text()?)))
                }
                _ => Err(UNEXPECTED),
            };
        }
        Ok(match kind {
            code::WINDOW => {
                self.channel.room = self.channel.room.checked_add(from.number()?).ok_or(Error::Broken("Fenster zu groß"))?;
                None
            }
            code::DATA | code::EXTENDED_DATA => {
                let errors = kind == code::EXTENDED_DATA && from.number()? == 1;
                let bytes = from.string()?;
                self.channel.window = self.channel.window.checked_sub(bytes.len() as u32).ok_or(Error::Broken("mehr Daten als erlaubt"))?;
                if self.channel.closed || kind == code::EXTENDED_DATA && !errors {
                    self.taken(bytes.len());
                    return Ok(None);
                }
                Some(if errors { Event::Errors(bytes.into()) } else { Event::Output(bytes.into()) })
            }
            code::EOF => Some(Event::End),
            code::CLOSE => {
                self.close();
                Some(Event::Closed)
            }
            code::DONE | code::FAILURE => {
                self.waiting = self.waiting.checked_sub(1).ok_or(Error::Broken("Antwort ohne Frage"))?;
                Some(Event::Answer(kind == code::DONE))
            }
            code::REQUEST => {
                let (name, answer) = (from.string()?, from.flag()?);
                let event = match name {
                    b"exit-status" => Some(Event::ExitCode(from.number()?)),
                    b"exit-signal" => Some(Event::Killed(from.text()?)),
                    _ => None,
                };
                if answer && !self.channel.closed {
                    let out = self.to_channel(code::FAILURE);
                    self.transport.send(out);
                }
                event
            }
            _ => return Err(UNEXPECTED),
        })
    }
}
