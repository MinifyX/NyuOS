// SPDX-License-Identifier: GPL-2.0-or-later
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-arg=/ENTRY:entry");
    // Mit 32 Bit beginnen C-Namen mit einem Unterstrich mehr.
    let more = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") { "_" } else { "" };
    println!("cargo:rustc-link-arg=/INCLUDE:{more}_tls_used");
}
