// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Gerät `\Device\Afd`: Es meldet im Hintergrund, sobald an einem Anschluss etwas los ist. Die Abfrage selbst ist ein
//! Auftrag wie jeder andere und wartet an ihrem Anschluss, siehe `requests`.
use super::{requests::{Origin, Outcome, Request, Work}, *};
use crate::{delivery::{Binding, Delivery, Target}, fat::name::upper};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use nt::afd::*;

/// Einmal geöffnet. Mit dem letzten Handle enden die Abfragen, die darüber gestellt sind.
pub struct Device {
    number: u64,
    pub binding: Mutex<Binding>,
}
impl Device {
    pub fn new() -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        Device { number: NUMBER.fetch_add(1, Relaxed), binding: Mutex::new(Binding::default()) }
    }
    pub fn origin(&self) -> Origin {
        Origin::Device(self.number)
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        let _ = with(|net| net.cancel(|_, request| request.origin == self.origin()));
    }
}
/// `\Device\Afd` oder `\Device\Afd\…`
pub fn is_name(path: &[u16]) -> bool {
    path.split_at_checked(AFD_NAME.len()).is_some_and(|(start, rest)| matches!(rest.first(), None | Some(0x5c))
        && start.iter().zip(AFD_NAME.bytes()).all(|(&c, wanted)| upper(c) == upper(wanted.into())))
}

pub struct Poll {
    wanted: u32,
    pub exclusive: bool,
    /// Millisekunden wie `now`
    deadline: u64,
    socket: u64,
    /// So viele Bytes hat ein Handle bei diesem Programm.
    word: usize,
    timeout: i64,
}
impl Poll {
    /// `None`: Es ist noch nichts los.
    pub fn look(&self, state: u32, error: Option<Error>) -> Option<Outcome> {
        let events = events(state) & self.wanted;
        if events != 0 {
            return Some(self.outcome(Status::SUCCESS, events, error));
        }
        (now() >= self.deadline).then(|| self.outcome(Status::TIMEOUT, 0, None))
    }
    /// Der Anschluss geht zu.
    pub fn closed(&self) -> Outcome {
        self.outcome(Status::SUCCESS, self.wanted & POLL_LOCAL_CLOSE, None)
    }
    /// Eine neuere Abfrage tritt an ihre Stelle.
    pub fn replaced(&self) -> Outcome {
        self.outcome(Status::SUCCESS, 0, None)
    }
    pub fn deadline(&self) -> u64 {
        self.deadline
    }
    fn outcome(&self, status: Status, events: u32, error: Option<Error>) -> Outcome {
        let count = u32::from(events != 0);
        let error = error.filter(|_| events & POLL_CONNECT_FAIL != 0).map_or(0, |error| super::status(error).0);
        let length = if events != 0 { POLL_HEAD + self.word + 8 } else { POLL_HEAD };
        let mut bytes = [0; size_of::<PollInfo>()];
        let parts: [&[u8]; 6] = [&self.timeout.to_le_bytes(), &count.to_le_bytes(), &u32::from(self.exclusive).to_le_bytes(),
            &self.socket.to_le_bytes()[..self.word], &events.to_le_bytes(), &error.to_le_bytes()];
        bytes.iter_mut().zip(parts.into_iter().flatten()).for_each(|(to, from)| *to = *from);
        match crate::delivery::space(length) {
            Ok(mut data) => {
                data.copy_from_slice(&bytes[..length]);
                Outcome { status, count: length as u64, data, ..Outcome::default() }
            }
            Err(status) => Outcome { status, ..Outcome::default() },
        }
    }
}
/// Zustand des Anschlusses in den Zahlen von AFD
fn events(state: u32) -> u32 {
    let (failed, unopened) = (state & FAILED != 0, state & UNOPENED != 0);
    [(POLL_RECEIVE, state & DATA != 0 || state & (READABLE | INCOMING | FINISHED | FAILED) == READABLE),
        (POLL_SEND, state & WRITABLE != 0 && !failed), (POLL_DISCONNECT, state & FINISHED != 0), (POLL_ABORT, failed && !unopened),
        (POLL_CONNECT, state & CONNECTED != 0), (POLL_ACCEPT, state & INCOMING != 0), (POLL_CONNECT_FAIL, unopened)]
        .into_iter().filter(|(_, happens)| *happens).fold(0, |all, (event, _)| all | event)
}

/// Eine Abfrage, schon aus dem Speicher des Programms geholt
pub struct Order {
    pub info: PollInfo,
    /// IO_STATUS_BLOCK, und wohin die Antwort kommt
    pub result: u64,
    pub output: u64,
    pub event: Option<Arc<Event>>,
    /// Damit meldet sie sich am Port. 0 = gar nicht dort
    pub context: u64,
    pub deadline: u64,
}
/// `SUCCESS`, wenn schon etwas los ist, sonst `PENDING`
pub fn start(socket: &Socket, origin: Origin, target: Target, caller: &Arc<Process>, thread: u32, order: Order) -> Result<Status, Status> {
    let Order { info, result, output, event, context, deadline } = order;
    let word = if caller.block_32.is_some() { 4 } else { 8 };
    let size = POLL_HEAD + word + 8;
    {
        let mut space = caller.space.lock();
        let space = space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
        space.check(result, 2 * word as u64)?;
        space.check(output, size as u64)?;
    }
    let (port, lasting, skip) = target.slot(context == 0)?;
    let mut buffers = Vec::new();
    buffers.try_reserve_exact(1).map_err(|_| Status::NO_MEMORY)?;
    buffers.push(SocketBuffer { length: size as u32, unused: 0, data: output });
    if let Some(event) = &event {
        event.reset();
    }
    let poll = Poll { wanted: info.events, exclusive: info.exclusive as u8 != 0, deadline: deadline.div_ceil(MILLISECOND), socket: info.socket, word,
        timeout: info.timeout };
    let to = Delivery { process: caller.clone(), thread, overlapped: result, context, event, port, lasting, skip };
    socket.submit(Request::new(origin, to, buffers, Work::Poll(poll)), None).map(|(status, _)| status)
}
