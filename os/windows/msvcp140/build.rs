// SPDX-License-Identifier: GPL-2.0-or-later
#[path = "../exports.rs"]
mod exports;
include!("../version.rs");

fn main() {
    version();
    exports::write("src", 2015);
}
