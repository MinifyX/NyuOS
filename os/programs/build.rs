// SPDX-License-Identifier: GPL-2.0-or-later
//! Gebaut wird für das UEFI-Ziel, weil Rust dafür überall PE-Dateien erzeugen kann.
//! Diese Angaben machen daraus normale NT-Programme.
fn main() {
    for argument in ["/subsystem:native", "/entry:start"] {
        println!("cargo:rustc-link-arg-bins={argument}");
    }
}
