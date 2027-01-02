// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Kernel springt am Einstieg der Bibliothek hinein, siehe `src/start.rs`.
include!("../version.rs");

fn main() {
    version();
    println!("cargo:rustc-link-arg=/ENTRY:library_entry");
    // Diese Funktionen bestehen aus Assembler, Rust exportiert sie nicht von selbst.
    // Mit 32 Bit haben die Aufrufe andere Parameter, siehe `src/native.rs`.
    let is_32 = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|kind| kind == "x86");
    let (calls, others) = if is_32 { (&[][..], &["RtlRaiseException", "RtlUnwind", "RtlCaptureStackBackTrace"][..]) } else { (nt::CALL_NAMES, &["RtlRestoreContext", "RtlGetCurrentDirectory_U"][..]) };
    for name in calls.iter().chain(&["RtlCaptureContext", "memcpy", "memmove", "memset", "memcmp"]).chain(others) {
        println!("cargo:rustc-link-arg=/EXPORT:{name}");
    }
    // Helpers that compilers call by themselves. Programs that translate code while they run (LLVM) look them up here by name.
    let helpers: &[&str] = if is_32 {
        &["_chkstk", "_alloca_probe=_chkstk", "_alloca_probe_8", "_alloca_probe_16", "_allmul", "_alldiv", "_allrem", "_alldvrm", "_aulldiv", "_aullrem", "_aulldvrm", "_allshl", "_allshr", "_aullshr"]
    } else {
        &["__chkstk"]
    };
    for name in helpers {
        println!("cargo:rustc-link-arg=/EXPORT:{name}");
    }
}
