// SPDX-License-Identifier: GPL-2.0-or-later
fn main() {
    println!("cargo:rustc-link-arg=/ENTRY:start");
    println!("cargo:rustc-link-arg=/SUBSYSTEM:CONSOLE");
    // Es spielt auch eine Bibliothek mit COM-Klassen.
    println!("cargo:rustc-link-arg-bin=pruefung=/EXPORT:DllGetClassObject,PRIVATE");
    println!("cargo:rustc-link-arg-bin=pruefung=/EXPORT:DllCanUnloadNow,PRIVATE");
    println!("cargo:rustc-link-arg-bin=verlangt=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=verlangt=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
}
