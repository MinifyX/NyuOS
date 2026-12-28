// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Rust nicht von selbst exportiert: Assembler und Funktionen aus der `ntdll`.
#[path = "../exports.rs"]
mod exports;
include!("../version.rs");

fn main() {
    version();
    exports::write("src", 2015);
    let narrow = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "x86";
    if !narrow {
        println!("cargo:rustc-link-arg=/EXPORT:__C_specific_handler=ntdll.__C_specific_handler");
    }
    // Dieselbe Tabelle, nur mit mehr Feldern. Neuere Compiler nennen den Behandler so.
    println!("cargo:rustc-link-arg=/EXPORT:__CxxFrameHandler2=__CxxFrameHandler");
    println!("cargo:rustc-link-arg=/EXPORT:__CxxFrameHandler3=__CxxFrameHandler");
    let jumps: &[&str] = if narrow { &["_setjmp3", "__intrinsic_setjmp=_setjmp"] } else {
        &["_setjmpex=_setjmp", "__intrinsic_setjmp=_setjmp", "__intrinsic_setjmpex=_setjmp"]
    };
    for name in jumps.iter().chain(&["terminate=?terminate@@YAXXZ", "memcpy", "memmove", "memset", "_setjmp", "longjmp"]) {
        println!("cargo:rustc-link-arg=/EXPORT:{name}");
    }
    if narrow {
        // Ebenfalls Assembler, siehe cpp_32.rs, handlers_32.rs und intrinsics_32.rs
        for file in ["src/cpp_32.rs", "src/handlers_32.rs", "src/intrinsics_32.rs"] {
            for line in std::fs::read_to_string(file).unwrap().lines() {
                for name in line.trim().strip_prefix("// EXPORT: ").into_iter().flat_map(str::split_whitespace) {
                    println!("cargo:rustc-link-arg=/EXPORT:{name}");
                }
            }
        }
    }
    // `variadic!` übersetzt jede Zeile `"NAME" ziel …` in Assembler, davon weiß der Linker nichts.
    for file in ["src/format.rs", "src/scan.rs", "src/old.rs"] {
        let text = std::fs::read_to_string(file).unwrap();
        for line in text.split("variadic! {\n").skip(1).flat_map(|block| block.split("\n}").next().unwrap().lines()) {
            if let Some(name) = line.trim().strip_prefix('"').and_then(|line| line.split('"').next()) {
                println!("cargo:rustc-link-arg=/EXPORT:{name}");
            }
        }
    }
    // Zweite Namen für dieselbe Funktion: `neu=alt`, oder nur `alt` für `_alt_l`
    for line in std::fs::read_to_string("src/aliases.txt").unwrap().lines().filter(|line| !line.starts_with('#')) {
        // `64:` und `32:` davor gelten nur für diese Breite.
        let line = match (line.strip_prefix("64: "), line.strip_prefix("32: ")) {
            (Some(rest), _) if !narrow => rest,
            (_, Some(rest)) if narrow => rest,
            (None, None) => line,
            _ => continue,
        };
        for word in line.split_whitespace() {
            match word.split_once('=') {
                Some((new, old)) => println!("cargo:rustc-link-arg=/EXPORT:{new}={old}"),
                None => println!("cargo:rustc-link-arg=/EXPORT:_{}_l={word}", word.trim_start_matches('_')),
            }
        }
    }
}
