// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldet dem Ereignisprotokoll, was mit Diensten passiert. Warten muss dabei niemand, der Kernel hängt nur an.
use crate::world::{Service, ENDING};
use alloc::{format, string::String, vec::Vec};
use client::ntdll::NyuWriteEvent;
use core::sync::atomic::Ordering::Relaxed;
pub use ereignisse::{kind, ERROR, INFORMATION, WARNING};
use nt::event::EventHead;

/// Name und angezeigter Name eines Diensts. So lässt er sich auch noch melden, wenn die Sperre offen ist.
pub fn names(service: &Service) -> [String; 2] {
    let shown = service.config.display.as_ref().filter(|shown| !shown.is_empty()).unwrap_or(&service.name);
    [&service.name, shown].map(|name| String::from_utf16_lossy(name).replace('\0', ""))
}
pub fn report(level: u32, id: u32, names: &[String; 2], more: &[String]) {
    // Beim Ausschalten hält jeder an, das ist nichts Besonderes.
    if ENDING.load(Relaxed) {
        return;
    }
    let text = format!("NyuOS\0{}\0", names.iter().chain(more).map(|text| &text[..]).collect::<Vec<_>>().join("\0"));
    let head = EventHead { channel: ereignisse::SYSTEM, level, id, text: text.len() as u32, ..EventHead::default() };
    unsafe { NyuWriteEvent(&head, text.as_ptr(), core::ptr::null()) };
}
