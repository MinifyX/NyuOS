// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie Methoden aus C++ gerufen werden.

/// Form einer Methode, die über eine Tabelle gerufen wird. Mit 32 Bit steht ihr Objekt in einem Register, mit 64 Bit ist sie wie
/// jede andere. Unsere eigenen Methoden sind in Rust `extern "system"`, den Unterschied gleicht `exports.rs` aus.
macro_rules! this_call {
    (fn($($argument:ty),* $(,)?) $(-> $result:ty)?) => { method_form!(fn($($argument),*) $(-> $result)?) };
}
#[cfg(not(target_arch = "x86"))]
macro_rules! method_form {
    ($($form:tt)*) => { unsafe extern "system" $($form)* };
}
#[cfg(target_arch = "x86")]
macro_rules! method_form {
    ($($form:tt)*) => { unsafe extern "thiscall" $($form)* };
}
