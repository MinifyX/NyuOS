// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingabe von Schriften mit sehr vielen Zeichen. So etwas gibt es noch nicht, jedes Fenster
//! hat deshalb keinen Eingabekontext, wie bei Windows ohne passende Eingabemethode.
#![no_std]
#![allow(non_snake_case)]
extern crate alloc;
use client as _;

macro_rules! nothing {
    ($($name:ident($($argument:ident),*) -> $result:ty;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name($($argument: u64),*) -> $result {
            $(let _ = $argument;)*
            0
        }
    )* };
}
nothing! {
    ImmGetContext(window) -> u64;
    ImmCreateContext() -> u64;
    ImmDestroyContext(context) -> i32;
    ImmSetConversionStatus(context, conversion, sentence) -> i32;
    ImmReleaseContext(window, context) -> i32;
    ImmAssociateContext(window, context) -> u64;
    ImmAssociateContextEx(window, context, flags) -> i32;
    ImmGetCompositionStringA(context, index, buffer, length) -> i32;
    ImmGetCompositionStringW(context, index, buffer, length) -> i32;
    ImmSetCompositionStringW(context, index, text, length, reading, reading_length) -> i32;
    ImmSetCompositionFontA(context, font) -> i32;
    ImmSetCompositionFontW(context, font) -> i32;
    ImmSetCompositionWindow(context, form) -> i32;
    ImmSetCandidateWindow(context, form) -> i32;
    ImmGetOpenStatus(context) -> i32;
    ImmSetOpenStatus(context, open) -> i32;
    ImmGetConversionStatus(context, conversion, sentence) -> i32;
    ImmNotifyIME(context, action, index, value) -> i32;
    ImmEscapeW(layout, context, escape, data) -> i64;
    ImmGetCompositionFontW(context, font) -> i32;
    ImmGetDefaultIMEWnd(window) -> u64;
    ImmGetDescriptionW(layout, text, length) -> u32;
    ImmGetIMEFileNameW(layout, text, length) -> u32;
    ImmGetProperty(layout, index) -> u32;
    ImmIsIME(layout) -> i32;
}
/// Ohne Eingabemethode hat auch keine eine Taste abgefangen: VK_PROCESSKEY.
#[bridge::export]
pub extern "system" fn ImmGetVirtualKey(_window: u64) -> u32 {
    0xe5
}
/// Aus ist sie schon.
#[bridge::export]
pub extern "system" fn ImmDisableIME(_thread: u32) -> i32 {
    1
}
