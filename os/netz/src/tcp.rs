// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine TCP-Verbindung (RFC 9293), mit Staukontrolle (RFC 5681, 6582), Zeitmessung (RFC 6298) und den Regeln gegen
//! untergeschobene Pakete (RFC 5961)
use crate::{wire::{Address, Segment, ACK, FIN, PSH, RST, SYN}, Error};
use alloc::{collections::VecDeque, vec::Vec};

/// Größtes Stück mit unserem MTU
const MOST: u16 = 1460;
/// Bei IPv6 teilt unterwegs niemand ein zu großes Paket. So viel kommt überall durch (RFC 8200, 5), und niemand muss uns
/// melden, dass etwas zu groß war. Solche Meldungen ließen sich fälschen.
const MOST_6: u16 = 1220;
const MOST_6_INSIDE: u16 = 1440;
/// Kleinere Angaben der Gegenseite gelten nicht, sonst ließe sie uns lauter winzige Pakete schicken.
const LEAST: u16 = 216;
/// Unser Fenster wird um so viele Stellen verschoben übertragen.
const SHIFT: u8 = 3;
const MOST_GAPS: usize = 128;
const FIRST_WAIT: u64 = 1000;
const LONGEST_WAIT: u64 = 60_000;
/// Ging schon das erste Paket verloren, fehlt jede Messung. Dann gilt das (RFC 6298, 5.7).
const UNKNOWN_WAIT: u64 = 3000;
/// So lange wartet eine beendete Verbindung auf verspätete Pakete.
const LINGER: u64 = 10_000;
/// So lange darf eine geschlossene Verbindung noch Restliches loswerden.
const ORPHAN: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connecting,
    Accepting,
    Open,
    Dead,
}

/// Signs of life (RFC 9293, 3.8.4): asks a silent peer whether it is still there. Times in milliseconds
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alive {
    pub on: bool,
    /// After this much silence
    pub after: u32,
    /// Between two questions without an answer
    pub every: u32,
    /// So many unanswered questions end the connection.
    pub tries: u32,
}
impl Default for Alive {
    fn default() -> Self {
        Alive { on: false, after: 7_200_000, every: 1000, tries: 10 }
    }
}
/// More often would only be noise.
const LEAST_PAUSE: u32 = 100;

/// Nummern laufen im Kreis.
fn after(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) as i32 > 0
}

pub struct Connection {
    pub local: Address,
    pub remote: Address,
    pub state: State,
    pub inside: bool,
    /// Von außen aufgebaut
    pub entered: bool,
    /// Die andere Seite hat sie begonnen, egal von wo.
    pub accepted: bool,
    /// Kam jemals zustande
    pub was_open: bool,
    pub error: Option<Error>,
    pub nodelay: bool,
    pub alive: Alive,
    /// When something last came from the peer, and how many questions it has left unanswered since
    heard: u64,
    asked: u32,
    ask_now: bool,

    /// Ältestes Unbestätigtes, Nächstes, Höchstes je Gesendetes
    oldest: u32,
    next: u32,
    highest: u32,
    /// Alles ab `oldest`, auch noch nicht Gesendetes
    outgoing: VecDeque<u8>,
    window: u32,
    /// Paket, aus dem `window` stammt
    window_from: (u32, u32),
    shift: u8,
    /// Beide Seiten verschieben ihr Fenster.
    shifts: bool,
    most: usize,
    pub finished: bool,
    fin_acked: bool,

    congestion: usize,
    threshold: usize,
    repeats: u32,
    recover: Option<u32>,
    resend: bool,
    probe: bool,
    smooth: Option<(u64, u64)>,
    wait: u64,
    /// Schnellste Antwort bisher
    fastest: u64,
    /// Etwas, das frühestens zu dieser Zeit hinausging. Wird es ohne Zeitüberschreitung bestätigt, war die Wartezeit lang genug.
    round: Option<(u32, u64)>,
    timing: Option<(u32, u64)>,
    retry_at: Option<u64>,
    tries: u32,

    expected: u32,
    incoming: VecDeque<u8>,
    /// Bis hierhin darf die Gegenseite senden. Geht nie zurück.
    edge: u32,
    gaps: Vec<(u32, Vec<u8>, bool)>,
    pub peer_finished: bool,
    peer_first: bool,
    /// Das Programm will nichts mehr lesen.
    pub deaf: bool,
    ack_now: bool,
    reset_now: bool,

    /// Kein Programm hat sie mehr offen. Danach endet sie spätestens zu dieser Zeit.
    pub orphan: Option<u64>,
    over_at: Option<u64>,
}

impl Connection {
    fn new(local: Address, remote: Address, inside: bool, first: u32, state: State) -> Self {
        Connection { local, remote, state, inside, entered: false, accepted: state == State::Accepting, was_open: false, error: None, nodelay: false, alive: Alive::default(), heard: 0, asked: 0, ask_now: false, oldest: first, next: first, highest: first,
            outgoing: VecDeque::new(), window: 0, window_from: (0, 0), shift: 0, shifts: false, most: LEAST.into(), finished: false, fin_acked: false,
            congestion: 0, threshold: usize::MAX, repeats: 0, recover: None, resend: false, probe: false, smooth: None,
            wait: FIRST_WAIT, fastest: u64::MAX, round: None, timing: None, retry_at: None, tries: 0, expected: 0, incoming: VecDeque::new(), edge: 0,
            gaps: Vec::new(), peer_finished: false, peer_first: false, deaf: false, ack_now: false, reset_now: false, orphan: None, over_at: None }
    }
    pub fn connect(local: Address, remote: Address, inside: bool, first: u32) -> Self {
        Self::new(local, remote, inside, first, State::Connecting)
    }
    /// Antwort auf ein `SYN`
    pub fn accept(local: Address, remote: Address, inside: bool, first: u32, syn: &Segment<&[u8]>, limit: usize) -> Self {
        let mut new = Self::new(local, remote, inside, first, State::Accepting);
        new.learn(syn, limit);
        new
    }
    fn learn(&mut self, syn: &Segment<&[u8]>, limit: usize) {
        self.expected = syn.number.wrapping_add(1);
        self.edge = self.expected.wrapping_add(limit.min(0xffff) as u32);
        self.most = syn.most.unwrap_or(536).clamp(LEAST, self.own_most()).into();
        self.congestion = 10 * self.most;
        // Ohne Angabe der Gegenseite verschiebt keiner von beiden.
        self.shift = syn.shift.unwrap_or(0);
        self.shifts = syn.shift.is_some();
        self.window = syn.window.into(); // im SYN noch unverschoben
        self.window_from = (syn.number, syn.ack);
    }
    fn own_most(&self) -> u16 {
        match (self.remote.is_v4(), self.inside) {
            (true, _) => MOST,
            (false, true) => MOST_6_INSIDE,
            (false, false) => MOST_6,
        }
    }
    fn receive_shift(&self) -> u8 {
        if self.shifts { SHIFT } else { 0 }
    }

    /// Endet sofort. `tell` = die Gegenseite soll es erfahren.
    pub fn abort(&mut self, error: Error, tell: bool) {
        if self.state == State::Dead {
            return;
        }
        self.reset_now = tell && matches!(self.state, State::Open | State::Accepting);
        self.state = State::Dead;
        self.error = Some(error);
        self.outgoing = VecDeque::new();
        self.gaps = Vec::new();
        self.retry_at = None;
    }
    pub fn is_over(&self, now: u64) -> bool {
        self.orphan.is_some() && !self.reset_now && (self.state == State::Dead || self.over_at.is_some_and(|at| now >= at))
    }
    pub fn deadline(&self) -> Option<u64> {
        let over = self.over_at.filter(|_| self.orphan.is_some());
        [self.retry_at, self.orphan, over, self.question_at()].into_iter().flatten().min()
    }

    /// When the next question is due. While something is on its way, its repeats already show whether anybody is there.
    fn question_at(&self) -> Option<u64> {
        let quiet = self.alive.on && self.state == State::Open && self.orphan.is_none() && self.outgoing.is_empty() && self.next == self.oldest;
        let pause = |time: u32| u64::from(time.max(LEAST_PAUSE));
        quiet.then(|| self.heard + pause(self.alive.after) + u64::from(self.asked) * pause(self.alive.every))
    }

    // Seite des Programms

    pub fn space(&self, limit: usize) -> usize {
        if self.state == State::Open && !self.finished { limit.saturating_sub(self.outgoing.len()) } else { 0 }
    }
    pub fn send(&mut self, bytes: &[u8], limit: usize) -> Result<usize, Error> {
        match self.state {
            State::Dead => return Err(self.error.unwrap_or(Error::Reset)),
            _ if self.finished => return Err(Error::Shut),
            State::Open => {}
            _ => return Err(Error::WouldBlock),
        }
        let count = bytes.len().min(self.space(limit));
        if count == 0 && !bytes.is_empty() {
            return Err(Error::WouldBlock);
        }
        self.outgoing.try_reserve(count).map_err(|_| Error::Full)?;
        self.outgoing.extend(&bytes[..count]);
        Ok(count)
    }
    pub fn available(&self) -> usize {
        self.incoming.len()
    }
    /// 0 heißt: Die Gegenseite schickt nichts mehr. `keep` lässt es liegen.
    pub fn receive(&mut self, into: &mut [u8], keep: bool, limit: usize) -> Result<usize, Error> {
        if self.deaf {
            return Err(Error::Shut);
        }
        if self.incoming.is_empty() {
            return match self.state {
                State::Dead => Err(self.error.unwrap_or(Error::Reset)),
                State::Connecting | State::Accepting => Err(Error::NotConnected),
                _ if self.peer_finished || into.is_empty() => Ok(0),
                _ => Err(Error::WouldBlock),
            };
        }
        let count = into.len().min(self.incoming.len());
        let (first, second) = self.incoming.as_slices();
        let front = count.min(first.len());
        into[..front].copy_from_slice(&first[..front]);
        into[front..count].copy_from_slice(&second[..count - front]);
        if !keep {
            self.incoming.drain(..count);
            if self.incoming.is_empty() && self.incoming.capacity() > 16384 {
                self.incoming = VecDeque::new();
            }
            // Erst melden, wenn sich ein größeres Stück lohnt.
            if self.state == State::Open && !self.peer_finished && self.growth(limit) >= 2 * u32::from(MOST) {
                self.ack_now = true;
            }
        }
        Ok(count)
    }
    /// Um so viel ließe sich das Fenster gerade weiter öffnen.
    fn growth(&self, limit: usize) -> u32 {
        let most = if self.receive_shift() == 0 { 0xffff } else { limit };
        let edge = self.expected.wrapping_add(most.saturating_sub(self.incoming.len()) as u32);
        if after(edge, self.edge) { edge.wrapping_sub(self.edge) } else { 0 }
    }
    pub fn finish(&mut self) {
        self.finished = true;
    }
    pub fn stop_listening(&mut self) {
        self.deaf = true;
        self.incoming = VecDeque::new();
    }
    /// Das Programm hat die Verbindung geschlossen.
    pub fn leave(&mut self, now: u64) {
        self.orphan = Some(now + ORPHAN);
        match self.state {
            // Was niemand mehr liest, soll die Gegenseite nicht für angekommen halten.
            State::Open if self.incoming.is_empty() => self.finish(),
            _ => self.abort(Error::Reset, true),
        }
        self.end(now);
    }

    // Seite des Netzes

    pub fn segment(&mut self, now: u64, segment: &Segment<&[u8]>, limit: usize) {
        (self.heard, self.asked) = (now, 0);
        match self.state {
            State::Dead => {}
            State::Connecting => self.greeted(now, segment, limit),
            State::Accepting | State::Open => self.regular(now, segment),
        }
    }
    fn greeted(&mut self, now: u64, segment: &Segment<&[u8]>, limit: usize) {
        // Alles muss unser SYN bestätigen, auch eine Absage. Sonst könnte sie jeder schicken.
        if !segment.has(ACK) || segment.ack != self.oldest.wrapping_add(1) || self.next == self.oldest {
            return;
        }
        if segment.has(RST) {
            self.abort(Error::Refused, false);
        } else if segment.has(SYN) {
            self.learn(segment, limit);
            (self.state, self.was_open) = (State::Open, true);
            self.confirm(now, segment.ack);
            self.ack_now = true;
        }
    }
    fn regular(&mut self, now: u64, segment: &Segment<&[u8]>) {
        if segment.has(RST) {
            if segment.number == self.expected {
                self.abort(if self.state == State::Accepting { Error::Refused } else { Error::Reset }, false);
            } else if after(segment.number, self.expected) && after(self.edge, segment.number) {
                self.ack_now = true; // Nur wer die Verbindung wirklich sieht, kennt die genaue Nummer.
            }
            return;
        }
        if segment.has(SYN) {
            self.ack_now = self.state == State::Open;
            return;
        }
        if !segment.has(ACK) {
            return;
        }
        // Erst muss die Nummer ins Fenster passen (RFC 9293, 3.10.7.4). Sonst könnte jemand, der sie nicht kennt, mit einer
        // erfundenen Bestätigung Daten verschwinden lassen.
        let (first, length) = (segment.number, segment.data.len() as u32 + u32::from(segment.has(FIN)));
        let fits = match length {
            _ if first == self.expected => true,
            0 => after(first, self.expected) && !after(first, self.edge),
            _ => after(self.edge, first) && after(first.wrapping_add(length), self.expected),
        };
        if !fits {
            self.ack_now = self.state == State::Open;
            return;
        }
        if after(segment.ack, self.highest) {
            self.ack_now = self.state == State::Open;
            return;
        }
        // Eine uralte Bestätigung verrät jemanden, der die Nummern rät.
        if self.oldest.wrapping_sub(segment.ack) as i32 > 1 << 20 {
            return;
        }
        if self.state == State::Accepting {
            if segment.ack != self.oldest.wrapping_add(1) || segment.number != self.expected {
                return;
            }
            (self.state, self.was_open) = (State::Open, true);
        }
        let window = u32::from(segment.window) << self.shift;
        if after(segment.ack, self.oldest) {
            self.confirm(now, segment.ack);
        } else if segment.ack == self.oldest {
            self.tries = 0; // Die Gegenseite lebt noch.
            if segment.data.is_empty() && !segment.has(FIN) && self.next != self.oldest && window == self.window {
                self.repeated();
            }
        }
        let (number, ack) = self.window_from;
        if segment.ack == self.oldest && (after(segment.number, number) || segment.number == number && !after(ack, segment.ack)) {
            if self.window == 0 && window > 0 {
                self.retry_at = (self.next != self.oldest).then(|| now + self.wait);
            }
            self.window = window;
            self.window_from = (segment.number, segment.ack);
        }
        if !segment.data.is_empty() || segment.has(FIN) {
            self.ack_now = true;
            if !segment.data.is_empty() && self.orphan.is_some() {
                self.abort(Error::Reset, true);
                return;
            }
            self.take(segment.number, segment.data, segment.has(FIN));
            while let Some(at) = self.gaps.iter().position(|(start, ..)| !after(*start, self.expected)) {
                let (start, data, fin) = self.gaps.swap_remove(at);
                self.take(start, &data, fin);
            }
        }
        self.end(now);
    }
    /// Neues bis `ack` ist angekommen.
    fn confirm(&mut self, now: u64, ack: u32) {
        let mut count = ack.wrapping_sub(self.oldest) as usize;
        if let Some((_, start)) = self.timing.filter(|&(end, _)| !after(end, ack)) {
            self.measured(now.saturating_sub(start));
        }
        if self.outgoing.is_empty() && !self.finished {
            count = 0; // nur das SYN
        }
        let bytes = count.min(self.outgoing.len());
        self.outgoing.drain(..bytes);
        if self.outgoing.is_empty() && self.outgoing.capacity() > 16384 {
            self.outgoing = VecDeque::new();
        }
        self.fin_acked |= count > bytes && self.finished;
        self.oldest = ack;
        if after(ack, self.next) {
            self.next = ack;
        }
        self.tries = 0;
        self.repeats = 0;
        match self.recover {
            Some(until) if after(until, ack) => {
                self.resend = true; // Gleich dahinter fehlt noch etwas.
                self.congestion = self.congestion.saturating_sub(bytes).max(self.most) + self.most;
            }
            Some(_) => {
                self.recover = None;
                self.congestion = self.threshold;
            }
            None if self.congestion < self.threshold => self.congestion += bytes.min(self.most),
            None => self.congestion += (self.most * self.most / self.congestion.max(1)).max(1),
        }
        self.congestion = self.congestion.min(1 << 24);
        // Gemessen wird nur, was zum ersten Mal hinausgeht. Ist alles schon einmal gesendet, wüchse die Wartezeit sonst mit
        // jedem Verlust weiter. Wurde aber nur die Leitung langsamer, muss sie lang bleiben. Dann passen die Antworten zeitlich nicht:
        // Sie gelten noch der ersten Sendung und kommen schneller als je zuvor oder viel zu spät.
        if self.round.is_none_or(|(end, _)| !after(end, ack)) {
            let usual = self.smooth.map_or(0..=UNKNOWN_WAIT, |(smooth, spread)| self.fastest..=smooth + 4 * spread + 10);
            if self.round.is_some_and(|(_, start)| usual.contains(&now.saturating_sub(start))) {
                self.wait = (self.wait / 2).max(self.usual_wait());
            }
            self.round = Some((self.next.wrapping_add(1), now));
        }
        self.retry_at = (self.next != self.oldest).then(|| now + self.wait);
    }
    fn measured(&mut self, time: u64) {
        self.timing = None;
        self.fastest = self.fastest.min(time);
        let (smooth, spread) = match self.smooth {
            None => (time, time / 2),
            Some((smooth, spread)) => ((7 * smooth + time) / 8, (3 * spread + smooth.abs_diff(time)) / 4),
        };
        self.smooth = Some((smooth, spread));
        self.wait = self.usual_wait();
    }
    /// Wartezeit nach den Messungen, ohne Verdoppelungen
    fn usual_wait(&self) -> u64 {
        self.smooth.map_or(UNKNOWN_WAIT, |(smooth, spread)| (smooth + (4 * spread).max(10)).clamp(200, LONGEST_WAIT))
    }
    /// Dieselbe Bestätigung noch einmal: Dahinter ging wohl ein Paket verloren.
    fn repeated(&mut self) {
        self.repeats += 1;
        if self.recover.is_some() {
            self.congestion = (self.congestion + self.most).min(1 << 24);
        } else if self.repeats == 3 {
            self.threshold = (self.highest.wrapping_sub(self.oldest) as usize / 2).max(2 * self.most);
            self.congestion = self.threshold + 3 * self.most;
            self.recover = Some(self.highest);
            self.resend = true;
            self.timing = None;
        }
    }
    fn take(&mut self, start: u32, data: &[u8], fin: bool) {
        if self.peer_finished {
            return;
        }
        if after(start, self.expected) {
            // Zu früh. Nur aufheben, was noch ins Fenster passt.
            self.keep(start, data, fin);
            return;
        }
        let known = self.expected.wrapping_sub(start) as usize;
        if known > data.len() {
            return;
        }
        let fresh = &data[known..];
        let count = fresh.len().min(self.edge.wrapping_sub(self.expected) as usize);
        if !self.deaf {
            if self.incoming.try_reserve(count).is_err() {
                return; // nicht bestätigt, kommt also noch einmal
            }
            self.incoming.extend(&fresh[..count]);
        }
        self.expected = self.expected.wrapping_add(count as u32);
        if fin && count == fresh.len() {
            self.expected = self.expected.wrapping_add(1);
            self.peer_finished = true;
            self.gaps = Vec::new();
            self.peer_first = !self.finished;
        }
    }
    /// Hebt ein zu frühes Stück auf. Die Stücke überlappen sich nie, zusammen sind sie also höchstens so groß wie das Fenster.
    fn keep(&mut self, mut start: u32, data: &[u8], fin: bool) {
        let room = self.edge.wrapping_sub(start) as i32;
        if room <= 0 {
            return;
        }
        let mut fin = fin && data.len() <= room as usize;
        let mut data = &data[..data.len().min(room as usize)];
        let end = |start: u32, held: &Vec<u8>| start.wrapping_add(held.len() as u32);
        while let Some((other, held, _)) = self.gaps.iter().find(|(other, held, _)| !after(*other, start) && after(end(*other, held), start)) {
            let known = end(*other, held).wrapping_sub(start);
            if known as usize >= data.len() {
                return;
            }
            data = &data[known as usize..];
            start = start.wrapping_add(known);
        }
        for (other, ..) in &self.gaps {
            let ahead = other.wrapping_sub(start) as i32;
            if ahead >= 0 && (ahead as usize) < data.len() {
                (data, fin) = (&data[..ahead as usize], false);
            }
        }
        if data.is_empty() && (!fin || self.gaps.iter().any(|(.., ends)| *ends)) {
            return;
        }
        if let Some((_, held, ends)) = self.gaps.iter_mut().find(|(other, held, ends)| !*ends && end(*other, held) == start) {
            if held.try_reserve(data.len()).is_ok() {
                held.extend(data);
                *ends = fin;
            }
        } else if self.gaps.len() < MOST_GAPS {
            let mut held = Vec::new();
            if held.try_reserve_exact(data.len()).is_ok() {
                held.extend(data);
                self.gaps.push((start, held, fin));
            }
        }
    }
    /// Sind beide Seiten fertig?
    fn end(&mut self, now: u64) {
        if self.peer_finished && self.fin_acked && self.over_at.is_none() {
            // Wer zuerst aufhört, wartet auf Verspätetes, nicht die andere Seite.
            self.over_at = Some(now + if self.inside || self.peer_first { 0 } else { LINGER });
        }
    }

    pub fn timers(&mut self, now: u64) {
        if self.orphan.is_some_and(|at| now >= at) {
            self.abort(Error::TimedOut, true);
        }
        if self.question_at().is_some_and(|at| now >= at) {
            if self.asked >= self.alive.tries.max(1) {
                self.abort(Error::TimedOut, true);
                return;
            }
            self.asked += 1;
            self.ask_now = true;
        }
        if self.retry_at.is_none_or(|at| now < at) || self.state == State::Dead {
            return;
        }
        self.tries += 1;
        if self.tries > if self.state == State::Open { 10 } else { 5 } {
            self.abort(Error::TimedOut, true);
            return;
        }
        self.wait = (self.wait * 2).min(LONGEST_WAIT);
        self.round = Some((self.oldest.wrapping_add(1), now));
        self.retry_at = Some(now + self.wait);
        self.timing = None;
        self.recover = None;
        self.repeats = 0;
        if self.state == State::Open {
            self.threshold = (self.highest.wrapping_sub(self.oldest) as usize / 2).max(2 * self.most);
            self.congestion = self.most;
            self.probe = self.window == 0;
        }
        self.next = self.oldest;
    }

    fn build(&mut self, number: u32, flags: u8, data: Vec<u8>, limit: usize) -> Segment<Vec<u8>> {
        let mut segment = Segment { from: self.local.port, to: self.remote.port, number, ack: 0, flags, window: 0,
            most: None, shift: None, data };
        if flags & SYN != 0 {
            segment.most = Some(self.own_most());
            if self.state == State::Connecting || self.shifts {
                segment.shift = Some(SHIFT);
            }
            segment.window = limit.min(0xffff) as u16;
        } else {
            let growth = self.growth(limit);
            if growth >= u32::from(MOST) {
                self.edge = self.edge.wrapping_add(growth);
            }
            let window = self.edge.wrapping_sub(self.expected) as i32;
            segment.window = (window.max(0) >> self.receive_shift()).min(0xffff) as u16;
        }
        if flags & ACK != 0 {
            segment.ack = self.expected;
            self.ack_now = false;
        }
        segment
    }
    fn piece(&self, from: usize, count: usize) -> Vec<u8> {
        self.outgoing.range(from..from + count).copied().collect()
    }

    /// Alles, was jetzt hinaus soll
    pub fn output(&mut self, now: u64, limit: usize, mut emit: impl FnMut(Segment<Vec<u8>>)) {
        if core::mem::take(&mut self.reset_now) {
            let segment = self.build(self.next, RST | ACK, Vec::new(), limit);
            emit(segment);
        }
        match self.state {
            State::Dead => {}
            State::Connecting | State::Accepting => {
                if self.next == self.oldest {
                    let flags = if self.state == State::Accepting { SYN | ACK } else { SYN };
                    let segment = self.build(self.next, flags, Vec::new(), limit);
                    emit(segment);
                    self.sent(now, 1);
                }
            }
            State::Open => {
                if core::mem::take(&mut self.resend) && self.next != self.oldest {
                    // Nur, was schon einmal unterwegs war
                    let flying = self.highest.wrapping_sub(self.oldest) as usize;
                    let count = self.outgoing.len().min(self.most).min(flying);
                    let fin = self.finished && count == self.outgoing.len() && flying > count;
                    let data = self.piece(0, count);
                    let segment = self.build(self.oldest, ACK | if fin { FIN } else { 0 }, data, limit);
                    emit(segment);
                }
                self.stream(now, limit, &mut emit);
                if core::mem::take(&mut self.ask_now) {
                    // One number too early: The peer has that already and says so.
                    let segment = self.build(self.oldest.wrapping_sub(1), ACK, Vec::new(), limit);
                    emit(segment);
                }
                if self.ack_now {
                    // Nach einer Wiederholung steht `next` weit hinten, mit so einer alten Nummer nähme die Gegenseite es nicht an.
                    let most = self.oldest.wrapping_add(self.window);
                    let number = if after(self.highest, most) { most } else { self.highest };
                    let segment = self.build(number, ACK, Vec::new(), limit);
                    emit(segment);
                }
            }
        }
    }
    fn sent(&mut self, now: u64, count: u32) {
        let fresh = !after(self.highest, self.next);
        self.next = self.next.wrapping_add(count);
        if after(self.next, self.highest) {
            self.highest = self.next;
        }
        // Wiederholtes wird nicht gemessen: Man wüsste nicht, welches Paket die Antwort meint.
        if fresh && self.timing.is_none() && self.tries == 0 {
            self.timing = Some((self.next, now));
        }
        self.retry_at = self.retry_at.or(Some(now + self.wait));
    }
    fn stream(&mut self, now: u64, limit: usize, emit: &mut impl FnMut(Segment<Vec<u8>>)) {
        loop {
            let flying = self.next.wrapping_sub(self.oldest) as usize;
            if flying > self.outgoing.len() {
                break; // auch das Ende ist schon unterwegs
            }
            let left = self.outgoing.len() - flying;
            let window = if core::mem::take(&mut self.probe) { 1 } else { self.window as usize };
            let usable = window.min(self.congestion).saturating_sub(flying);
            let count = left.min(self.most).min(usable);
            let fin = self.finished && count == left;
            if count == 0 && !fin {
                break;
            }
            // Kleine Stücke sammeln sich, solange etwas unterwegs ist (Nagle).
            if count < self.most && !fin && flying > 0 && (count < left || !self.nodelay) {
                break;
            }
            let data = self.piece(flying, count);
            let flags = ACK | if fin { FIN } else { 0 } | if count == left && count > 0 { PSH } else { 0 };
            let segment = self.build(self.next, flags, data, limit);
            emit(segment);
            self.sent(now, count as u32 + u32::from(fin));
        }
        // Ist drüben alles voll, wird ab und zu nachgefragt, falls die Meldung verloren geht.
        if self.window == 0 && !self.outgoing.is_empty() {
            self.retry_at = self.retry_at.or(Some(now + self.wait));
        }
    }
}
