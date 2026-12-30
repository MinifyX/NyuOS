// SPDX-License-Identifier: GPL-2.0-or-later
fn main() {
    println!("cargo:rustc-link-arg=/ENTRY:start");
    println!("cargo:rustc-link-arg=/SUBSYSTEM:WINDOWS");
}
