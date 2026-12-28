// SPDX-License-Identifier: GPL-2.0-or-later
include!("../version.rs");

fn main() {
    version();
    println!("cargo:rustc-link-arg=/NOENTRY");
    // Programme starten kann nur eine Bibliothek, auch im Namen eines anderen und in einem Container.
    for name in ["CreateProcessAsUserA", "CreateProcessAsUserW", "CreateProcessWithTokenW", "DeriveCapabilitySidsFromName", "CheckTokenCapability", "GetAppContainerNamedObjectPath", "CreateAppContainerToken"] {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=kernel32.{name}");
    }
}
