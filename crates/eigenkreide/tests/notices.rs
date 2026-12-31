// SPDX-License-Identifier: MPL-2.0
//! The licenses of all crates, and the text that the program shows.
#[path = "../src/notices.rs"]
#[allow(dead_code)]
mod notices;

use notices::choose;
use std::path::Path;

#[test]
fn a_choice_takes_a_permissive_license() {
    let list = |t: &str| choose(t).map(|v| v.join("+"));
    let is = |t, r: &str| assert_eq!(list(t).as_deref(), Some(r), "{t}");
    is("MIT/Apache-2.0", "MIT");
    is("Apache-2.0 OR GPL-2.0-only", "Apache-2.0");
    is("GPL-2.0-only OR MIT", "MIT");
    is("(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0", "MIT+OFL-1.1+Ubuntu-font-1.0");
    is("Apache-2.0 WITH LLVM-exception", "Apache-2.0 WITH LLVM-exception");
    for bad in ["GPL-3.0-only", "MIT AND LGPL-2.1-or-later", "MPL-2.0", "", "MIT OR", "(MIT", "MIT Apache-2.0"] {
        assert_eq!(list(bad), None, "{bad}");
    }
}

#[test]
fn all_crates_have_a_permissive_license() {
    let data = notices::metadata(env!("CARGO"), Path::new(env!("CARGO_MANIFEST_DIR")), None);
    let packages = data["packages"].as_array().unwrap();
    let bad: Vec<String> = packages
        .iter()
        .filter(|p| !p["source"].is_null() && choose(p["license"].as_str().unwrap_or("")).is_none())
        .map(|p| format!("{} {}: {}", p["name"], p["version"], p["license"]))
        .collect();
    assert!(packages.len() > 200 && bad.is_empty(), "not in the allowed list: {bad:#?}");
}

#[test]
fn the_text_has_all_parts() {
    let text = eigenkreide::about::notices();
    for part in [
        "Eigenkreide and of Eigenkleid has the Mozilla Public License 2.0",
        "Mozilla Public License Version 2.0",
        "Marcel Paz Goldschen-Ohm",
        "Anton Mikhailov",
        "David Reid",
        "Sean Barrett",
        "Martin Hensel",
        "Daan Leijen",
        "Khan Academy",
        "The Rust Project Contributors",
        "The Chromium Authors",
        "Emil Ernerfeldt",
        "Bitstream Vera",
        "UBUNTU FONT LICENCE",
        "SIL OPEN FONT LICENSE",
        "CC0 1.0 Universal",
        "Apache License",
        "UNICODE LICENSE",
        "\negui 0.",
        "\nratex-parser 0.",
    ] {
        assert!(text.contains(part), "{part} is missing");
    }
    assert!(!text.contains("GNU GENERAL PUBLIC LICENSE"));
}
