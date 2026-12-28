// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbindungen und offene Ports aller Programme
use alloc::{format, string::String, vec, vec::Vec};
use client::ntdll::NtQuerySystemInformation;
use nt::{system::{SocketRow, SYSTEM_SOCKETS}, Status};

pub struct Connection {
    pub process: u32,
    pub port: u32,
    pub peer: String,
    /// MIB_TCP_STATE, 0 bei UDP
    state: u32,
}
impl Connection {
    pub fn listens(&self) -> bool {
        matches!(self.state, 0 | 2)
    }
    pub fn kind(&self) -> &'static str {
        if self.state == 0 { "UDP" } else { "TCP" }
    }
    pub fn state(&self) -> &'static str {
        match self.state {
            0 => "Offen",
            2 => "Wartet auf Anrufer",
            3 | 4 => "Verbindet sich",
            5 => "Verbunden",
            _ => "Wird beendet",
        }
    }
}
/// IPv4 steckt in den letzten vier Bytes hinter ::ffff:
fn address(ip: &[u8; 16]) -> String {
    if ip[..10] == [0; 10] && ip[10..12] == [255; 2] {
        return format!("{}.{}.{}.{}", ip[12], ip[13], ip[14], ip[15]);
    }
    let parts: [u16; 8] = core::array::from_fn(|i| u16::from_be_bytes([ip[2 * i], ip[2 * i + 1]]));
    // Die längste Folge von Nullen entfällt.
    let run = |at: usize| parts[at..].iter().take_while(|&&part| part == 0).count();
    let (length, first) = (0..8).map(|at| (run(at), 8 - at)).max().map_or((0, 0), |(length, back)| (length, 8 - back));
    let list = |parts: &[u16]| parts.iter().map(|part| format!("{part:x}")).collect::<Vec<_>>().join(":");
    if length > 1 { format!("[{}::{}]", list(&parts[..first]), list(&parts[first + length..])) } else { format!("[{}]", list(&parts)) }
}
pub fn all() -> Vec<Connection> {
    let mut rows = vec![SocketRow::default(); 64];
    for _ in 0..4 {
        let (size, mut needed) = (size_of::<SocketRow>(), 0);
        match unsafe { NtQuerySystemInformation(SYSTEM_SOCKETS, rows.as_mut_ptr().cast(), (rows.len() * size) as u32, &mut needed) } {
            Status::SUCCESS => {
                rows.truncate(needed as usize / size);
                let mut all: Vec<_> = rows.iter().map(|row| Connection { process: row.process, port: row.local.port, state: row.state,
                    peer: format!("{}:{}", address(&row.peer.ip), row.peer.port) }).collect();
                all.sort_by_key(|one| (one.process, one.port));
                return all;
            }
            Status::INFO_LENGTH_MISMATCH => rows.resize(needed as usize / size + 16, SocketRow::default()),
            _ => break,
        }
    }
    Vec::new()
}
