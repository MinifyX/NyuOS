// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine TCP-Verbindung des Kernels selbst, für Freigaben. Jeder Auftrag hat eine Frist, damit niemand hängt, wenn der andere schweigt.
use super::*;

pub struct Line {
    socket: Arc<Socket>,
    /// Bis dahin muss alles hin und wieder da sein.
    pub until: u64,
}
impl Line {
    /// Darf dieses Programm dorthin? Es fragt den Benutzer wie bei jeder anderen Verbindung.
    pub fn permit(caller: &Arc<Process>, to: SocketAddress) -> Result<(), Status> {
        let to = from_program(to)?;
        crate::shield::reaching(caller, to.ip, to.port, is_private(to.ip))?;
        // Nur fragen, wenn es noch offen ist. Sonst stünde die Frage bei jedem Verbinden wieder da.
        if firewall::known(caller.id).0 == Permission::Unknown {
            firewall::ask(caller)?;
        }
        if firewall::known(caller.id).0 == Permission::Allowed { Ok(()) } else { Err(Status::ACCESS_DENIED) }
    }
    pub fn open(to: SocketAddress, until: u64) -> Result<Self, Status> {
        let to = from_program(to)?;
        let family = if to.is_v4() { Family::Four } else { Family::Six };
        let line = with(|net| {
            // Prozess 0 gibt es nicht. Ob das Programm hinaus darf, hat `permit` geklärt.
            let id = net.stack.open(Kind::Stream, family, 0, Permission::Allowed).map_err(status)?;
            net.sockets.insert(id, Entry::default());
            let line = Line { socket: Arc::new(Socket { id, owner: 0, stream: true, hurried: AtomicBool::new(false) }), until };
            Ok::<_, Status>(line)
        })??;
        with(|net| {
            let begun = net.stack.connect(line.socket.id, to);
            net.push();
            begun.map_err(status)
        })??;
        if line.wait(CONNECTED) & CONNECTED == 0 {
            return Err(Status::BAD_NETWORK_PATH);
        }
        let _ = with(|net| net.stack.set_nodelay(line.socket.id, true));
        Ok(line)
    }
    /// Wartet auf einen dieser Zustände und liefert den letzten. Endet das Programm gerade, wartet es trotzdem weiter: Mitten in einer Antwort
    /// abzubrechen, würde die Verbindung auch für alle anderen beenden.
    fn wait(&self, wanted: u32) -> u32 {
        let event = Arc::new(Event::new(false));
        let mut state = FAILED;
        loop {
            let begun = with(|net| {
                state = net.stack.state(self.socket.id).unwrap_or(FAILED);
                match net.sockets.get_mut(&self.socket.id) {
                    Some(entry) if state & (wanted | FAILED) == 0 => entry.watchers.push(event.clone()),
                    _ => return false,
                }
                true
            });
            if begun != Ok(true) {
                return state;
            }
            let woken = event.wait(self.until);
            let _ = with(|net| if let Some(entry) = net.sockets.get_mut(&self.socket.id) {
                entry.watchers.retain(|other| !Arc::ptr_eq(other, &event));
            });
            if !woken {
                return 0;
            }
        }
    }
}
impl smb::Wire for Line {
    fn send(&mut self, mut bytes: &[u8]) -> bool {
        while !bytes.is_empty() {
            let sent = with(|net| {
                let sent = net.stack.send(self.socket.id, bytes, now());
                net.push();
                sent
            });
            match sent {
                Ok(Ok(count)) if count > 0 => bytes = &bytes[count.min(bytes.len())..],
                Ok(Ok(_) | Err(Error::WouldBlock)) => if self.wait(WRITABLE) & (WRITABLE | FAILED) != WRITABLE {
                    return false;
                },
                _ => return false,
            }
            if time::now() >= self.until {
                return false;
            }
        }
        true
    }
    fn receive(&mut self, into: &mut [u8]) -> bool {
        let mut done = 0;
        while done < into.len() {
            let got = with(|net| {
                let got = net.stack.receive(self.socket.id, &mut into[done..], false);
                net.push();
                got
            });
            match got {
                Ok(Ok((0, _))) => return false, // Er hat aufgelegt.
                Ok(Ok((count, _))) => done += count,
                Ok(Err(Error::WouldBlock)) => if self.wait(READABLE) & READABLE == 0 {
                    return false;
                },
                _ => return false,
            }
            if time::now() >= self.until {
                return false;
            }
        }
        true
    }
}
