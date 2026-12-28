// SPDX-License-Identifier: GPL-2.0-or-later
include!("../version.rs");

fn main() {
    version();
    println!("cargo:rustc-link-arg=/ENTRY:library_entry");
}
