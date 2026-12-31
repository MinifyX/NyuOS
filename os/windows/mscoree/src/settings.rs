// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Laufzeit ein Programm in seinen Einstellungen (`Programm.exe.config`) verlangt:
//! `<supportedRuntime version="v4.0"/>`, die beste zuerst. Den Rest der Datei liest Mono.
use crate::{image, meta, text};
use alloc::{string::String, vec::Vec};

/// Ohne Angabe `None`, sonst die erste Laufzeit davon, die es gibt
pub fn choice(settings: &[u8]) -> Option<Option<&'static str>> {
    let settings = String::from_utf8_lossy(settings);
    let mut plain = String::new();
    let mut rest = &*settings;
    while let Some((before, after)) = rest.split_once("<!--") {
        plain += before;
        rest = after.split_once("-->").map_or("", |(_, after)| after);
    }
    plain += rest;
    let wanted: Vec<&str> = plain.split("<supportedRuntime").skip(1).filter_map(|tag| {
        let value = tag.split('>').next()?.split_once("version")?.1.trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        value[1..].split(quote).next()
    }).collect();
    // „v4.0“ steht für jede Fassung, die so anfängt.
    let find = |wanted: &str| meta::find(if wanted == "v4.0" { crate::mono::VERSION } else { wanted });
    (!wanted.is_empty()).then(|| wanted.into_iter().find_map(find))
}
/// Dasselbe für eine Datei. Gibt es sie nicht, gilt sie nicht.
pub unsafe fn from_file(path: *const u16) -> Option<Option<&'static str>> {
    if path.is_null() { None } else { choice(&image::read(&text(path))?) }
}
/// Alles aus einem `IStream`
pub unsafe fn from_stream(stream: u64) -> Vec<u8> {
    const READ: usize = 3;
    const MOST: usize = 1 << 20;
    let mut all = Vec::new();
    while all.len() < MOST {
        let (mut part, mut count) = ([0u8; 4096], 0u32);
        let place = part.as_mut_ptr();
        let answer = bridge::call!(com::address(stream, READ); unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; stream, place, 4096u32, &mut count);
        if answer > com::NO || count == 0 {
            break;
        }
        all.extend_from_slice(&part[..count as usize]);
    }
    all
}
