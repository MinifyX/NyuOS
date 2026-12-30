// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Freigaben ein Server hat. Das fragt man über die Pipe `srvsvc` mit DCE/RPC (MS-SRVS, `NetrShareEnum`).
use crate::{bytes::{put, utf16, View}, status, Client, Error, File, Open, Wire};
use alloc::{format, string::String, vec, vec::Vec};

#[derive(Clone, PartialEq, Debug)]
pub struct Share {
    pub name: String,
    pub about: String,
    /// 0 Ordner, 1 Drucker, 3 Pipe. Das höchste Bit steht für Verwaltung, etwa `C$`.
    pub kind: u32,
}
/// Mehr nennt kein Server, dem noch jemand zusehen will.
const MOST_SHARES: u32 = 4096;
const PIECE: u32 = 4280;
/// `srvsvc` 3.0, dann die Schreibweise NDR 2.0
const SERVICE: [u8; 20] = [0xc8, 0x4f, 0x32, 0x4b, 0x70, 0x16, 0xd3, 0x01, 0x12, 0x78, 0x5a, 0x47, 0xbf, 0x6e, 0xe1, 0x88, 3, 0, 0, 0];
const NDR: [u8; 20] = [0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60, 2, 0, 0, 0];

fn packet(kind: u8, call: u32, body: &[u8]) -> Vec<u8> {
    let mut all = vec![5, 0, kind, 3, 0x10, 0, 0, 0];
    all.extend(((16 + body.len()) as u16).to_le_bytes());
    all.extend([0; 2]);
    all.extend(call.to_le_bytes());
    all.extend(body);
    all
}
impl<W: Wire> Client<W> {
    pub fn shares(&mut self) -> Result<Vec<Share>, Error> {
        let tree = self.tree("IPC$")?;
        let name: Vec<u16> = "srvsvc".encode_utf16().collect();
        let pipe = self.open(tree, &name, &Open { access: 0x12_019f, attributes: 0, share: 7, disposition: 1, options: 0 })?.file;
        let found = self.ask_shares(pipe);
        let closed = self.close(pipe);
        found.and_then(|found| closed.map(|()| found))
    }
    /// Eine Frage an die Pipe, die Antwort kommt vielleicht in Stücken.
    fn call(&mut self, pipe: File, packet: &[u8], wanted: u8) -> Result<Vec<u8>, Error> {
        let (mut more, mut bytes) = self.control(pipe, 0x11_c017, packet, PIECE)?;
        let mut body = Vec::new();
        loop {
            // Erst muss das ganze Stück da sein.
            while bytes.len() < 16 || bytes.len() < View(&bytes).u16(8)?.into() {
                let next = self.read_pipe(pipe)?;
                if next.is_empty() && !more {
                    return Err(Error::Protocol);
                }
                (more, bytes) = (false, [bytes, next].concat());
            }
            let view = View(&bytes);
            let length = usize::from(view.u16(8)?);
            if view.u8(0)? != 5 || view.u8(2)? != wanted || length < 24 {
                return Err(Error::Protocol);
            }
            let last = view.u8(3)? & 2 != 0;
            body.extend_from_slice(view.part(24, length - 24)?);
            if last {
                return Ok(body);
            }
            if body.len() > 1 << 20 {
                return Err(Error::Protocol);
            }
            bytes.drain(..length);
        }
    }
    fn read_pipe(&mut self, pipe: File) -> Result<Vec<u8>, Error> {
        match self.read(pipe, 0, PIECE) {
            Err(Error::Status(status::BUFFER_OVERFLOW)) => Err(Error::Protocol), // Ein Stück ist nie länger als ausgemacht.
            other => other,
        }
    }
    fn ask_shares(&mut self, pipe: File) -> Result<Vec<Share>, Error> {
        let bind = [&(PIECE as u16).to_le_bytes()[..], &(PIECE as u16).to_le_bytes(), &[0; 4], &[1, 0, 0, 0, 0, 0, 1, 0], &SERVICE, &NDR].concat();
        self.call(pipe, &packet(11, 1, &bind), 12)?;
        let server = utf16(&format!("\\\\{}\0", self.server));
        let count = (server.len() / 2) as u32;
        let mut body = vec![0; 8];
        put(&mut body, 6, &15u16.to_le_bytes());
        for number in [0x2_0000, count, 0, count] {
            body.extend(u32::to_le_bytes(number));
        }
        body.extend(server);
        body.resize(body.len().next_multiple_of(4), 0);
        // Stufe 1, noch keine Einträge, beliebig viele, kein Merker
        for number in [1, 1, 0x2_0004, 0, 0, u32::MAX, 0] {
            body.extend(u32::to_le_bytes(number));
        }
        let length = body.len() as u32 - 8;
        put(&mut body, 0, &length.to_le_bytes());
        read_shares(&self.call(pipe, &packet(0, 2, &body), 2)?)
    }
}
fn read_shares(answer: &[u8]) -> Result<Vec<Share>, Error> {
    let view = View(answer);
    // Stufe, noch einmal Stufe, Zeiger, Anzahl, Zeiger, Anzahl
    let (list, count) = (view.u32(8)?, view.u32(12)?);
    if view.u32(0)? != 1 || view.u32(4)? != 1 {
        // Statt der Liste kommt ein Fehler von Windows, etwa 5.
        return Err(Error::Protocol);
    }
    if list == 0 || view.u32(16)? == 0 || count == 0 {
        return match view.u32(answer.len().saturating_sub(4))? {
            0 => Ok(Vec::new()),
            5 => Err(Error::Status(0xc000_0022)),
            _ => Err(Error::Protocol),
        };
    }
    if count > MOST_SHARES || view.u32(20)? != count {
        return Err(Error::Protocol);
    }
    let mut at = 24 + 12 * count as usize;
    let mut text = |there: bool| -> Result<String, Error> {
        if !there {
            return Ok(String::new());
        }
        let length = 2 * view.u32(at + 8)? as usize;
        let units = view.text(at + 12, length)?;
        at = (at + 12 + length).next_multiple_of(4);
        Ok(String::from_utf16_lossy(units.split(|&unit| unit == 0).next().unwrap_or_default()))
    };
    let mut all = Vec::new();
    for i in 0..count as usize {
        let entry = 24 + 12 * i;
        let name = text(view.u32(entry)? != 0)?;
        let about = text(view.u32(entry + 8)? != 0)?;
        all.push(Share { name, about, kind: view.u32(entry + 4)? });
    }
    // Daraus entstehen Pfade.
    all.retain(|share| !share.name.is_empty() && !share.name.contains(['\\', '/']));
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Was auch immer der Server schickt, es endet mit einem Fehler und nie mit einem Absturz.
    #[test]
    fn broken_answers() {
        let word = |number: u32| number.to_le_bytes();
        let mut whole = [1, 1, 1, 1, 1, 1, 1, 0, 1, 3, 0, 3].map(word).concat();
        whole.extend(utf16("ab\0\0"));
        whole.extend([1, 0, 1, 0].map(word).concat());
        assert_eq!(read_shares(&whole).unwrap(), [Share { name: "ab".into(), about: String::new(), kind: 0 }]);
        for end in 0..whole.len() {
            let _ = read_shares(&whole[..end]);
        }
        for at in 0..whole.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut bad = whole.clone();
                bad[at] = value;
                let _ = read_shares(&bad);
            }
        }
    }
}
