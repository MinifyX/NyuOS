// SPDX-License-Identifier: GPL-2.0-or-later
//! `msvcp100.dll`: die C++-Standardbibliothek von Visual C++ 2010
#[path = "../exports.rs"]
mod exports;
include!("../version.rs");

fn main() {
    version();
    exports::write("../msvcp140/src", 2010);
}
