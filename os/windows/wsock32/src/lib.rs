// SPDX-License-Identifier: GPL-2.0-or-later
//! `wsock32`: das alte Winsock. Hier steht keine Funktion, jede leitet nach `ws2_32` weiter, siehe `numbers.rs`.
//!
//! Eine eigene Bibliothek ist es, weil sie anders zählt: Nummer 12 ist hier `ioctlsocket`, in `ws2_32` aber `inet_ntoa`. Programme rufen beide
//! fast immer über die Nummern auf, auch Firefox.
#![no_std]
extern crate client;
