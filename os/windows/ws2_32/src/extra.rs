// SPDX-License-Identifier: GPL-2.0-or-later
//! `mswsock`: Microsofts Zusätze zu Winsock. Der Lader setzt dafür `ws2_32` ein.
//!
//! Hier steht, was läuft, während der Aufrufer wartet. `AcceptEx` und `ConnectEx` stehen in `overlapped`.
use crate::{socket::*, *};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetFileSizeEx(file: u64, size: *mut nt::Full) -> i32;
    fn SetFilePointerEx(file: u64, distance: nt::FullSigned, place: *mut nt::Full, from: u32) -> i32;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
}
const NOT_CONNECTED: u32 = 10057;
/// So viel geht höchstens auf einmal, samt Kopf und Ende.
const MOST: u64 = 0x7fff_fffe;
const PIECE: usize = 65536;
const TRUNCATED: u32 = 0x100;

/// TRANSMIT_FILE_BUFFERS: was vor und nach der Datei kommt
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Around {
    head: *const u8,
    head_length: u32,
    tail: *const u8,
    tail_length: u32,
}
/// Wartet auch dann, wenn der Anschluss es sonst nicht tut. Halb geschickte Dateien könnte niemand fortsetzen.
unsafe fn put_all(s: u64, mut data: *const u8, mut length: usize) -> Result<()> {
    while length > 0 {
        match put(s, data, length, 0, None) {
            Ok(count) => {
                data = data.add(count);
                length -= count;
            }
            Err(WOULD_BLOCK) => drop(wait(s, nt::net::STATE_WRITABLE | nt::net::STATE_FAILED, send_time(s))?),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
unsafe fn check_transmit(s: u64, around: &Around) -> Result<()> {
    let info = info(s)?;
    if info.stream == 0 || info.state & nt::net::STATE_CONNECTED == 0 && info.error == 0 {
        return Err(if info.stream == 0 { INVALID } else { NOT_CONNECTED });
    }
    if around.head.is_null() && around.head_length > 0 || around.tail.is_null() && around.tail_length > 0 {
        return Err(FAULT);
    }
    Ok(())
}
unsafe fn transmit(s: u64, file: u64, count: u32, around: Around, leave: bool) -> Result<()> {
    check_transmit(s, &around)?;
    // Ab der Stelle, an der die Datei gerade steht
    let mut left = 0;
    if file != 0 {
        let (mut size, mut place) = (0, 0);
        if GetFileSizeEx(file, &mut size) == 0 || SetFilePointerEx(file, 0, &mut place, 1) == 0 {
            return Err(last_error());
        }
        left = size.saturating_sub(place);
        if count != 0 {
            left = left.min(count.into());
        }
    }
    if u64::from(count).max(left) + u64::from(around.head_length) + u64::from(around.tail_length) > MOST {
        return Err(INVALID);
    }
    put_all(s, around.head, around.head_length as usize)?;
    let mut buffer = alloc::vec![0; PIECE.min(left as usize)];
    while left > 0 {
        let mut got = 0;
        if ReadFile(file, buffer.as_mut_ptr(), left.min(PIECE as u64) as u32, &mut got, 0) == 0 {
            return Err(last_error());
        }
        if got == 0 {
            break; // inzwischen kürzer geworden
        }
        put_all(s, buffer.as_ptr(), got as usize)?;
        left -= u64::from(got);
    }
    put_all(s, around.tail, around.tail_length as usize)?;
    if leave { control(s, nt::net::SOCKET_SHUT, None, 2) } else { Ok(()) }
}
#[bridge::export]
pub unsafe extern "system" fn TransmitFile(s: u64, file: u64, count: u32, _piece: u32, overlapped: u64, around: *const Around,
    flags: u32) -> i32 {
    // Die übrigen Merkmale sagen nur, welcher Thread die Arbeit macht.
    if flags & !0x37 != 0 || flags & 3 == 2 {
        return yes(Err(INVALID));
    }
    let around = if around.is_null() { Around { head: null(), head_length: 0, tail: null(), tail_length: 0 } } else { around.read_unaligned() };
    let (leave, reuse) = (flags & 1 != 0, flags & 2 != 0);
    yes(if overlapped == 0 {
        transmit(s, file, count, around, leave && !reuse).and_then(|()| if reuse { overlapped::disconnect(s, 0, true) } else { Ok(()) })
    } else {
        check_transmit(s, &around).and_then(|()| {
            if u64::from(count) + u64::from(around.head_length) + u64::from(around.tail_length) > MOST {
                return Err(INVALID);
            }
            let part = |data: *const u8, length| nt::net::SocketBuffer { length, unused: 0, data: data as u64 };
            let around = [part(around.head, around.head_length), part(around.tail, around.tail_length)];
            overlapped::transmit(s, file, count.into(), around, overlapped, leave, reuse)
        })
    })
}
/// Trennt eine Verbindung, ohne den Anschluss zu schließen. Mit TF_REUSE_SOCKET nimmt er danach eine neue auf.
#[bridge::callback]
unsafe extern "system" fn DisconnectEx(s: u64, overlapped: u64, flags: u32, reserved: u32) -> i32 {
    yes(info(s).and_then(|info| match flags {
        _ if reserved != 0 || flags & !2 != 0 => Err(INVALID),
        _ if info.stream == 0 => Err(NOT_CONNECTED),
        _ if overlapped != 0 || flags != 0 => overlapped::disconnect(s, overlapped, flags != 0),
        _ => control(s, nt::net::SOCKET_SHUT, None, 3),
    }))
}

/// Wie `recv`. Ein zu großes Paket ist hier kein Fehler, sondern steht in `flags`.
#[bridge::export]
pub unsafe extern "system" fn WSARecvEx(s: u64, data: *mut u8, room: i32, flags: *mut u32) -> i32 {
    count(info(s).and_then(|info| {
        if flags.is_null() {
            return Err(FAULT);
        }
        if room < 0 || room == 0 && info.stream != 0 {
            return Err(INVALID);
        }
        let (count, _, cut) = take(s, data, room as usize, 0)?;
        flags.write_unaligned(if cut { PARTIAL } else { 0 });
        Ok(count as i32)
    }))
}
/// WSAMSG
#[repr(C)]
pub struct Message {
    name: *mut InternetAddress,
    name_length: i32,
    buffers: *const Buffer,
    number: u32,
    control: Buffer,
    flags: u32,
}
/// Nur für einzelne Pakete. Zusatzangaben wie die Zieladresse gibt es nicht, `setsockopt` lehnt sie schon ab.
#[bridge::callback]
unsafe extern "system" fn WSARecvMsg(s: u64, message: *mut Message, got: *mut u32, overlapped: u64, routine: u64) -> i32 {
    answer((|| {
        let info = info(s)?;
        let size = address_size(is_six(&info));
        if info.stream != 0 || overlapped == 0 && routine != 0 {
            return Err(NOT_SUPPORTED);
        }
        if message.is_null() || got.is_null() && overlapped == 0 {
            return Err(FAULT);
        }
        let message = &mut *message;
        if message.buffers.is_null() && message.number > 0 || message.name.is_null() && message.name_length != 0
            || !message.name.is_null() && message.name_length < size {
            return Err(FAULT);
        }
        if overlapped != 0 {
            let keep = match message.flags {
                0 | PEEK => message.flags != 0,
                _ => return Err(NOT_SUPPORTED),
            };
            message.control.length = 0;
            return overlapped::receive_message(s, &overlapped::buffers(message.buffers, message.number)?, keep, message.name, &mut message.name_length,
                &mut message.flags, got, overlapped, routine);
        }
        let buffers = if message.number == 0 { &[] } else { core::slice::from_raw_parts(message.buffers, message.number as usize) };
        let room = buffers.iter().map(|part| part.length as usize).fold(0, usize::saturating_add);
        let mut all = alloc::vec![0; room.min(PIECE)];
        let (count, from, cut) = take(s, all.as_mut_ptr(), all.len(), message.flags)?;
        scatter(buffers, &all[..count]);
        if !message.name.is_null() {
            InternetAddress::of(from, is_six(&info)).write(message.name, is_six(&info));
            message.name_length = size;
        }
        message.control.length = 0;
        message.flags = if cut { TRUNCATED } else { 0 };
        got.write_unaligned(count as u32);
        if cut { Err(MESSAGE_SIZE) } else { Ok(()) }
    })())
}
#[bridge::export]
pub unsafe extern "system" fn WSASendMsg(s: u64, message: *const Message, flags: u32, sent: *mut u32, overlapped: u64, routine: u64) -> i32 {
    let Some(message) = message.as_ref() else { return answer(Err(FAULT)) };
    if message.control.length != 0 || info(s).is_ok_and(|info| info.stream != 0) {
        return answer(Err(NOT_SUPPORTED));
    }
    WSASendTo(s, message.buffers, message.number, sent, flags, message.name, message.name_length, overlapped, routine)
}

/// Adresse einer Zusatzfunktion, gesucht über ihre Kennung
pub fn function(id: [u8; 16]) -> Option<u64> {
    Some(match u128::from_be_bytes(id) {
        0xf07d36b5_accb_cf11_95ca_00805f48a192 => TransmitFile as *const () as u64,
        0x112eda7f_3086_6f43_a031_f536a6eec157 => DisconnectEx as *const () as u64,
        0xc8d789f6_1f6f_6b43_8a53_e54fe351c322 => WSARecvMsg as *const () as u64,
        0x12e741a4_4f75_ca43_84a7_0dee44cf606d => WSASendMsg as *const () as u64,
        0xb907a225_f3dd_6046_8ee9_76e58c74063e => overlapped::ConnectEx as *const () as u64,
        0xf17d36b5_accb_cf11_95ca_00805f48a192 => overlapped::AcceptEx as *const () as u64,
        0xf27d36b5_accb_cf11_95ca_00805f48a192 => overlapped::GetAcceptExSockaddrs as *const () as u64,
        _ => return None,
    })
}
