// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Wenige, was Signaturen von einem Programm wissen müssen: wo seine Abschnitte liegen und wo es anfängt.
use crate::Window;
use alloc::vec::Vec;

pub struct Program {
    /// Anfang und Länge in der Datei
    pub sections: Vec<(u64, u64)>,
    /// Stelle des ersten Befehls in der Datei
    pub entry: Option<u64>,
}
fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
impl Program {
    pub fn read(window: &mut Window) -> Option<Self> {
        let head = window.get(0, 64)?;
        if !head.starts_with(b"MZ") {
            return None;
        }
        let start = u64::from(number(head, 60));
        let head = window.get(start, 24 + 20)?;
        if !head.starts_with(b"PE\0\0") {
            return None;
        }
        let (count, optional, entry) = (number(head, 6) & 0xffff, number(head, 20) & 0xffff, u64::from(number(head, 40)));
        let table = window.get(start + 24 + u64::from(optional), 40 * count.min(96) as usize)?;
        let (mut sections, mut place) = (Vec::new(), None);
        for section in table.chunks_exact(40) {
            let [virtual_size, address, size, offset] = [8, 12, 16, 20].map(|at| u64::from(number(section, at)));
            if (address..address + virtual_size.max(size)).contains(&entry) {
                place = Some(offset + entry - address);
            }
            sections.push((offset, size));
        }
        Some(Program { sections, entry: place })
    }
}
