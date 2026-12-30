// SPDX-License-Identifier: GPL-2.0-or-later
//! Verschlüsselung, Schlüsselaustausch und Unterschriften für ssh und TLS.
//!
//! Was mit Geheimnissen rechnet, dauert immer gleich lang: keine Verzweigung und keine Stelle im Speicher hängt von ihnen ab.
//! Die Ausnahme ist `bcrypt`, das Verfahren selbst geht nicht anders. Geheimnisse werden nach Gebrauch überschrieben.
//! Zufall kommt von außen.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
use alloc::vec::Vec;
use core::{ops::{Deref, DerefMut}, sync::atomic::{compiler_fence, Ordering::SeqCst}};

pub mod aes;
pub mod bcrypt;
pub mod ccm;
pub mod chacha;
mod curve;
pub mod dh;
pub mod ed25519;
mod field;
pub mod gcm;
pub mod hash;
mod number;
pub mod old;
pub mod p256;
pub mod p384;
pub mod pair;
pub mod rsa;
pub mod siv;
#[cfg(test)]
mod tests;
pub mod x25519;

/// Überschreibt so, dass der Compiler es nicht weglässt. Nur für Zahlen und Felder daraus.
pub fn wipe<T: Copy>(values: &mut [T]) {
    // SAFETY: Bleibt innerhalb von `values`, und bei Zahlen ist 0 gültig.
    unsafe {
        let start = values.as_mut_ptr().cast::<u8>();
        (0..size_of_val(values)).for_each(|at| start.add(at).write_volatile(0));
    }
    compiler_fence(SeqCst);
}
/// Dauert immer gleich lang, egal wo der erste Unterschied steht. Nur die Länge darf man merken.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && core::hint::black_box(a.iter().zip(b).fold(0, |sum, (a, b)| sum | a ^ b)) == 0
}

/// Bytes, die beim Wegwerfen überschrieben werden. Zeigt sich in keiner Fehlermeldung.
#[derive(Clone, Default)]
pub struct Secret(Vec<u8>);
impl Secret {
    pub fn new(bytes: &[u8]) -> Self {
        Secret(bytes.to_vec())
    }
    pub fn zeros(length: usize) -> Self {
        Secret(alloc::vec![0; length])
    }
    /// Wie bei `Vec`, nur bleibt beim Umziehen nichts zurück.
    pub fn extend(&mut self, bytes: &[u8]) {
        if self.0.capacity() - self.0.len() < bytes.len() {
            let mut new = Vec::with_capacity((self.0.len() + bytes.len()).max(2 * self.0.capacity()).max(64));
            new.extend_from_slice(&self.0);
            wipe(&mut core::mem::replace(&mut self.0, new));
        }
        self.0.extend_from_slice(bytes);
    }
    pub fn truncate(&mut self, length: usize) {
        if let Some(rest) = self.0.get_mut(length..) {
            wipe(rest);
            self.0.truncate(length);
        }
    }
}
impl From<Vec<u8>> for Secret {
    fn from(bytes: Vec<u8>) -> Self {
        Secret(bytes)
    }
}
impl Deref for Secret {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
impl DerefMut for Secret {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
impl core::fmt::Debug for Secret {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "geheim, {} Bytes", self.0.len())
    }
}
