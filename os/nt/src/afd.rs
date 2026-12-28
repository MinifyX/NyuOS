// SPDX-License-Identifier: GPL-2.0-or-later
//! `AFD`, das Gerät hinter Winsock. Node.js, Rust und andere fragen es direkt, was an einem Anschluss los ist. Aufbau und
//! Werte nach den offenen Quellen von libuv und mio.

/// So heißt es. Dahinter darf noch ein beliebiger Name stehen, `\Device\Afd\Mio`.
pub const AFD_NAME: &str = "\\Device\\Afd";
pub const IOCTL_AFD_POLL: u32 = 0x1_2024;

/// AFD_POLL_INFO mit genau einem Anschluss, mehr fragt niemand auf einmal
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PollInfo {
    /// Wie überall: negativ ab jetzt, positiv ein Zeitpunkt, 0 gar nicht warten
    pub timeout: i64,
    pub count: u32,
    /// Beendet eine frühere Abfrage am selben Anschluss, die das auch gesetzt hat.
    pub exclusive: u32,
    pub socket: crate::Word,
    pub events: u32,
    pub status: u32,
}
/// Bei 32-Bit-Programmen ist das Handle des Anschlusses kürzer, dahinter bleibt am Ende etwas frei.
pub const POLL_LENGTH_32: usize = 28;
/// So viel davon steht vor dem ersten Anschluss.
pub const POLL_HEAD: usize = 16;

pub const POLL_RECEIVE: u32 = 0x1;
/// Dringende Daten gibt es nicht.
pub const POLL_URGENT: u32 = 0x2;
pub const POLL_SEND: u32 = 0x4;
/// Die Gegenseite schickt nichts mehr.
pub const POLL_DISCONNECT: u32 = 0x8;
/// Hart getrennt
pub const POLL_ABORT: u32 = 0x10;
/// Das Programm hat den Anschluss selbst geschlossen.
pub const POLL_LOCAL_CLOSE: u32 = 0x20;
pub const POLL_CONNECT: u32 = 0x40;
pub const POLL_ACCEPT: u32 = 0x80;
/// `status` sagt, warum.
pub const POLL_CONNECT_FAIL: u32 = 0x100;
pub const POLL_ALL: u32 = 0x7ff;
