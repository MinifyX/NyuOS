// SPDX-License-Identifier: GPL-2.0-or-later
//! `msvcp120.dll` und `msvcp110.dll`: die C++-Standardbibliothek von Visual C++ 2013 und 2012
#[path = "../exports.rs"]
mod exports;
include!("../version.rs");

fn main() {
    version();
    exports::write("../msvcp140/src", 2013);
}
