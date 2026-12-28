// SPDX-License-Identifier: GPL-2.0-or-later
include!("../version.rs");

fn main() {
    version();
    println!("cargo:rustc-link-arg=/ENTRY:library_entry");
    // Dieselbe Funktion unter anderem Namen
    println!("cargo:rustc-link-arg=/EXPORT:wsprintfA=msvcrt.sprintf");
    // Mit 32 Bit räumen diese beiden den Stapel selbst auf, anders als die aus der msvcrt. Dann stehen sie in `lib.rs`.
    let narrow = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "x86");
    let own = [("wvsprintfA", "vsprintf"), ("wvsprintfW", "vswprintf")];
    for (name, target) in [("wsprintfW", "swprintf")].into_iter().chain(own.into_iter().filter(|_| !narrow)) {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=msvcrt.{target}");
    }
}
