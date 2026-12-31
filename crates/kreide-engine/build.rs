// SPDX-License-Identifier: MPL-2.0
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let macos = std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos";
    println!("cargo:rustc-link-arg-tests={}", if macos { "-Wl,-export_dynamic" } else { "-rdynamic" });
}
