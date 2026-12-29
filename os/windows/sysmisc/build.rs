// SPDX-License-Identifier: GPL-2.0-or-later
include!("../version.rs");

fn main() {
    version();
    println!("cargo:rustc-link-arg=/NOENTRY");
    // `msimg32` reicht nur weiter.
    for (name, target) in [("AlphaBlend", "GdiAlphaBlend"), ("TransparentBlt", "GdiTransparentBlt"), ("GradientFill", "GdiGradientFill")] {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=gdi32.{target}");
    }
    // `psapi` ebenso
    for name in ["EnumProcesses", "GetProcessMemoryInfo", "GetPerformanceInfo", "EnumProcessModules", "EnumProcessModulesEx", "GetModuleInformation",
        "GetModuleFileNameExW", "GetModuleFileNameExA", "GetModuleBaseNameW", "GetModuleBaseNameA", "GetProcessImageFileNameW",
        "GetProcessImageFileNameA", "GetMappedFileNameW", "GetMappedFileNameA", "EmptyWorkingSet", "QueryWorkingSetEx"] {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=kernel32.K32{name}");
    }
}
