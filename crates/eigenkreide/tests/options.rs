// SPDX-License-Identifier: MPL-2.0
//! Options that end the program before it opens a window.
use std::process::Command;

#[test]
fn version_and_help_need_no_window() {
    let home = std::env::temp_dir().join(format!("kreide-options-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let run = |option: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_eigenkreide"));
        c.arg(option).env("HOME", &home).env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        let o = c.output().unwrap();
        assert!(o.status.success() && o.stderr.is_empty(), "{option}: {o:?}");
        String::from_utf8(o.stdout).unwrap()
    };
    assert_eq!(run("--version"), concat!("eigenkreide ", env!("CARGO_PKG_VERSION"), "\n"));
    assert!(run("--help").contains("\n  --version "));
    assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0, "the first start did not begin");
    std::fs::remove_dir(home).unwrap();
}
