// SPDX-License-Identifier: GPL-2.0-or-later
//! `iphlpapi`: wer mit wem verbunden ist. Der Kernel nennt jedem Programm nur die eigenen Anschlüsse, Administratoren alle.
use crate::adapters::{answer, given, Block};
use alloc::{vec, vec::Vec};
use client::ntdll::NtQuerySystemInformation;
use nt::{system::{SocketRow, SYSTEM_SOCKETS}, Status};

const INTERNET: u32 = 2;
const INTERNET6: u32 = 23;
const LISTENING: u32 = 2;
const NOT_SUPPORTED: u32 = 50;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;

fn sockets() -> Result<Vec<SocketRow>, u32> {
    let mut rows = vec![SocketRow::default(); 32];
    loop {
        let (size, mut used) = (size_of_val(rows.as_slice()) as u32, 0);
        let status = unsafe { NtQuerySystemInformation(SYSTEM_SOCKETS, rows.as_mut_ptr().cast(), size, &mut used) };
        let count = used as usize / size_of::<SocketRow>();
        match status {
            Status::INFO_LENGTH_MISMATCH => rows.resize(count + 16, SocketRow::default()),
            Status::SUCCESS => {
                rows.truncate(count);
                return Ok(rows);
            }
            _ => return Err(NOT_SUPPORTED),
        }
    }
}
/// Welche Angaben eine Zeile hat. Bei `Old` steht der Zustand vorn, bei `Two` kommt noch eine Angabe zur Karte dazu.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Old,
    Two,
    Process,
    Module,
}
/// Nur wartende, nur verbundene oder alle
#[derive(Clone, Copy, PartialEq)]
enum Which {
    Listening,
    Connected,
    All,
}
fn is_v4(row: &SocketRow) -> bool {
    row.local.as_v4().is_some()
}
fn put_words(bytes: &mut Vec<u8>, words: &[u32]) {
    words.iter().for_each(|word| bytes.extend(word.to_le_bytes()));
}
/// Tabelle mit der Anzahl vorn. Die Ports stehen wie im Netz mit dem oberen Byte zuerst.
fn table(rows: &[SocketRow], six: bool, udp: bool, form: Form) -> Block {
    let mut bytes = Vec::new();
    let port = |port: u32| u32::from((port as u16).swap_bytes());
    put_words(&mut bytes, &[rows.len() as u32]);
    if form == Form::Module {
        put_words(&mut bytes, &[0]); // Dahinter geht es in Schritten von 8 weiter.
    }
    for row in rows {
        // Bei IPv4 und den alten Tabellen steht der Zustand vorn, sonst hinter den Adressen.
        let state_first = !udp && (!six || form == Form::Old);
        if state_first {
            put_words(&mut bytes, &[row.state]);
        }
        for side in [Some(row.local), (!udp).then_some(row.peer)].into_iter().flatten() {
            if six {
                bytes.extend(side.ip);
                put_words(&mut bytes, &[side.zone]);
            } else {
                bytes.extend(&side.ip[12..]);
            }
            put_words(&mut bytes, &[port(side.port)]);
        }
        if !udp && !state_first {
            put_words(&mut bytes, &[row.state]);
        }
        if form != Form::Old {
            put_words(&mut bytes, &[row.process]);
        }
        match form {
            Form::Two => put_words(&mut bytes, &[0]),
            Form::Module => {
                bytes.resize(bytes.len().next_multiple_of(8), 0);
                // Wann und aus welcher Bibliothek, weiß niemand. Bei UDP noch ein Feld für Merkmale.
                bytes.resize(bytes.len() + 8 + if udp { 8 } else { 0 } + 128, 0);
            }
            _ => {}
        }
    }
    Block { bytes, links: Vec::new() }
}
unsafe fn give(six: bool, udp: bool, which: Which, form: Form, sorted: bool, target: *mut u8, size: *mut u32) -> u32 {
    answer((|| {
        given(size)?;
        let wanted = |row: &SocketRow| is_v4(row) != six && if udp {
            row.state == 0 && row.local.port != 0
        } else {
            row.state > 1 && match which {
                Which::Listening => row.state == LISTENING,
                Which::Connected => row.state != LISTENING,
                Which::All => true,
            }
        };
        let mut rows: Vec<_> = sockets()?.into_iter().filter(wanted).collect();
        if sorted {
            rows.sort_by_key(|row| (row.local.ip, row.local.port, row.peer.ip, row.peer.port));
        }
        table(&rows, six, udp, form).hand_over(target, size, INSUFFICIENT_BUFFER)
    })())
}
fn family(family: u32) -> Option<bool> {
    match family {
        INTERNET => Some(false),
        INTERNET6 => Some(true),
        _ => None,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetExtendedTcpTable(target: *mut u8, size: *mut u32, sorted: i32, kind: u32, class: u32, _reserved: u32) -> u32 {
    let Some(six) = family(kind).filter(|_| class < 9) else { return INVALID_PARAMETER };
    let which = [Which::Listening, Which::Connected, Which::All][class as usize % 3];
    let form = [Form::Old, Form::Process, Form::Module][class as usize / 3];
    if six && form == Form::Old {
        return NOT_SUPPORTED; // auch bei Windows nicht
    }
    give(six, false, which, form, sorted != 0, target, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetExtendedUdpTable(target: *mut u8, size: *mut u32, sorted: i32, kind: u32, class: u32, _reserved: u32) -> u32 {
    let Some(six) = family(kind).filter(|_| class < 3) else { return INVALID_PARAMETER };
    give(six, true, Which::All, [Form::Old, Form::Process, Form::Module][class as usize], sorted != 0, target, size)
}
macro_rules! tables {
    ($($name:ident = $six:expr, $udp:expr, $form:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(target: *mut u8, size: *mut u32, sorted: i32) -> u32 {
            give($six, $udp, Which::All, $form, sorted != 0, target, size)
        }
    )* };
}
tables! {
    GetTcpTable = false, false, Form::Old;
    GetTcpTable2 = false, false, Form::Two;
    GetTcp6Table = true, false, Form::Old;
    GetTcp6Table2 = true, false, Form::Two;
    GetUdpTable = false, true, Form::Old;
    GetUdp6Table = true, true, Form::Old;
}
