// SPDX-License-Identifier: MPL-2.0
//! The command-line program that the same build makes.
use std::{path::PathBuf, process::Command};

/// The folder of the build, which is some levels above the test.
fn program() -> PathBuf {
    let test = std::env::current_exe().unwrap();
    test.ancestors().map(|f| f.join("eigenkleid")).find(|f| f.is_file()).expect("the build has no eigenkleid")
}

fn output(program: &std::path::Path, code: &str) -> String {
    let out = Command::new(program).args(["--no-config", "-e", code]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn the_command_is_there_and_reads_the_same_files() {
    assert_eq!(output(&program(), "disp(1+1)"), "2");
    if kreide_engine::EIGENKLEID_HDF5 {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/v73.mat");
        assert_eq!(output(&program(), &format!("s = load('{file}'); disp(size(s.x, 1))")), "20");
    }
}

#[test]
#[cfg(unix)]
fn an_installed_command_finds_its_folder_through_a_link() {
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!("ek-{}", std::process::id()));
    for f in ["bin", "lib/eigenkleid", "links"] {
        std::fs::create_dir_all(root.join(f)).unwrap();
    }
    std::fs::copy(program(), root.join("bin/eigenkleid")).unwrap();
    std::os::unix::fs::symlink("eigenkleid", root.join("bin/ek")).unwrap();
    std::os::unix::fs::symlink(root.join("bin/ek"), root.join("links/ek")).unwrap();
    let found = ["bin/ek", "links/ek"].map(|p| output(&root.join(p), "disp(matlabroot)"));
    let own = root.join("lib/eigenkleid").display().to_string();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(found, [own.clone(), own]);
}
