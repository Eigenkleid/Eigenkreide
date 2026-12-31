// SPDX-License-Identifier: MPL-2.0
use std::{env, fs, path::Path, process::Command};

#[path = "src/notices.rs"]
mod notices;
use notices::LINE;

fn main() {
    // MEX files find the mx and mex functions in the program.
    let macos = env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos";
    println!("cargo:rustc-link-arg-bins={}", if macos { "-Wl,-export_dynamic" } else { "-rdynamic" });

    let here = env::var("CARGO_MANIFEST_DIR").unwrap();
    let here = Path::new(&here);
    let root = here.join("../..");
    let git = |args: &[&str]| {
        let out = Command::new("git").current_dir(&root).args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|t| !t.is_empty())
    };
    println!(
        "cargo:rustc-env=KREIDE_COMMIT={}",
        git(&["describe", "--always", "--dirty", "--exclude=*", "--abbrev=12"]).unwrap_or_default()
    );
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={}", root.join(log).display());
    }
    for f in ["build.rs", "notices", "../../crates", "../../Cargo.toml", "../../Cargo.lock"] {
        println!("cargo:rerun-if-changed={}", here.join(f).display());
    }

    let folder = here.join("notices");
    let read = |n: &str| fs::read_to_string(folder.join(n)).unwrap();
    let data = notices::metadata(&env::var("CARGO").unwrap(), here, Some(&env::var("TARGET").unwrap()));
    let text = format!(
        "{}\n{LINE}\nRUST CRATES\n\n{}{LINE}\nAPACHE LICENSE, VERSION 2.0\n\n{}",
        read("more.txt").replace("\n=====\n", &format!("\n{LINE}\n")),
        notices::of_crates(&data, "eigenkreide", &folder),
        read("Apache-2.0.txt"),
    );
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("notices.txt"), notices::wrap(&text)).unwrap();
}
