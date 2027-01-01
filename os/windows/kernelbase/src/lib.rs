// SPDX-License-Identifier: GPL-2.0-or-later
//! `kernelbase`: Unter Windows steht hier, was die `kernel32` nur weiterreicht. Bei uns ist es umgekehrt: Diese Bibliothek ist leer, und der Lader
//! holt alles, was jemand darin sucht, aus der `kernel32` (`ntdll/src/loader.rs`).
//!
//! Eine eigene Bibliothek ist sie, weil manche Funktionen nur hier zu finden sein dürfen. VLC sucht `WaitOnAddress` in der `kernel32`. Findet es
//! sie dort, hält es sich für ein anderes Windows und stürzt ab.
#![no_std]
extern crate client;
