// SPDX-License-Identifier: MPL-2.0
use std::{env, fs, path::Path, path::PathBuf, process::Command};

fn main() {
    let here = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = env::var("EIGENKLEID_DIR").map(PathBuf::from).unwrap_or_else(|_| here.join("../../vendor/Eigenkleid"));
    let dir = dir
        .canonicalize()
        .ok()
        .filter(|d| d.join("CMakeLists.txt").exists())
        .unwrap_or_else(|| panic!("no Eigenkleid sources in {}; run: git submodule update --init", dir.display()));
    println!("cargo:rerun-if-env-changed=EIGENKLEID_DIR");
    for p in ["shim"]
        .map(|p| here.join(p))
        .into_iter()
        .chain(["Eigenkleid", "src", "cli", "CMakeLists.txt"].map(|p| dir.join(p)))
    {
        println!("cargo:rerun-if-changed={}", p.display());
    }
    forget_other_compiler(&PathBuf::from(env::var("OUT_DIR").unwrap()).join("build"));
    let mut config = cmake::Config::new("shim");
    config.define("EIGENKLEID_DIR", &dir).profile("Release").build_target("kreide_all");
    // "make fetch" fills this folder, for a build without a network.
    println!("cargo:rerun-if-env-changed=EIGENKREIDE_DOWNLOADS");
    println!("cargo:rerun-if-env-changed=EIGENKREIDE_INSTALLED");
    config.define("KREIDE_INSTALLED", env::var("EIGENKREIDE_INSTALLED").unwrap_or_default().replace(',', ";"));
    let given = env::var_os("EIGENKREIDE_DOWNLOADS").filter(|d| !d.is_empty()).map(PathBuf::from);
    // CMake keeps these values, so each build gives both.
    config.define("FETCHCONTENT_FULLY_DISCONNECTED", if given.is_some() { "ON" } else { "OFF" });
    let downloads = given.unwrap_or_else(|| PathBuf::from(env::var("OUT_DIR").unwrap()).join("build/_deps"));
    let out = config.define("FETCHCONTENT_BASE_DIR", &downloads).build().join("build");
    programs(&out, &dir);
    let parts = fs::read_to_string(out.join("hdf5.txt")).unwrap();
    let hdf5 = !parts.is_empty();
    println!("cargo:rustc-env=EIGENKLEID_HDF5={}", if hdf5 { "yes" } else { "" });
    notices(&dir, &downloads, hdf5.then(|| here.join("notices/hdf5.txt")));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={}", out.join("eigenkleid").display());
    // MEX files take the C functions of this library from the program, so all of it must be linked.
    println!("cargo:rustc-link-lib=static:+whole-archive=eigenkleid-mex");
    for lib in ["kreideshim", "eigenkleid"] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    // Optional in Eigenkleid; the sound part loads the sound libraries of the system at run time.
    for lib in ["eigenkleid-audio", "eigenkleid-images", "eigenkleid-archive"] {
        if out.join(format!("eigenkleid/lib{lib}.a")).exists() {
            println!("cargo:rustc-link-lib=static={lib}");
        }
    }
    for file in fs::read_to_string(out.join("installed.txt")).unwrap().lines().map(Path::new) {
        println!("cargo:rustc-link-search=native={}", file.parent().unwrap().display());
        println!("cargo:rustc-link-lib=dylib={}", &file.file_stem().unwrap().to_str().unwrap()[3..]);
    }
    if hdf5 {
        for file in parts.lines().map(Path::new) {
            println!("cargo:rustc-link-search=native={}", file.parent().unwrap().display());
            let name = file.file_stem().unwrap().to_str().unwrap();
            println!("cargo:rustc-link-lib=static={}", &name[3..]);
        }
        // A system without the static files of libaec has the shared ones.
        if parts.lines().count() == 1 {
            println!("cargo:rustc-link-lib=sz");
        }
        println!("cargo:rustc-link-lib=z");
    } else {
        println!(
            "cargo:warning=The static library of HDF5 is not installed, so load cannot read MAT-files of version 7.3"
        );
    }
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos" {
        println!("cargo:rustc-link-lib=static=eigenkleid-metal");
        for f in ["Foundation", "Metal", "MetalPerformanceShaders", "MetalPerformanceShadersGraph"] {
            println!("cargo:rustc-link-lib=framework={f}");
        }
        println!("cargo:rustc-link-lib=c++");
    } else {
        for lib in ["stdc++", "dl", "pthread"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}

/// With another compiler, CMake configures again and can lose the settings of the build; so it must start anew.
fn forget_other_compiler(build: &Path) {
    let Ok(cache) = fs::read_to_string(build.join("CMakeCache.txt")) else { return };
    let changed = [("CMAKE_C_COMPILER:", false), ("CMAKE_CXX_COMPILER:", true)].into_iter().any(|(key, cpp)| {
        let tool = cc::Build::new().cpp(cpp).get_compiler();
        let folders = env::var_os("PATH").unwrap_or_default();
        let found = env::split_paths(&folders).map(|p| p.join(tool.path())).find(|p| p.exists());
        let path = found.unwrap_or_else(|| tool.path().to_owned());
        let old = cache.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_once('='));
        old.is_some_and(|(_, old)| Path::new(old) != path)
    });
    if changed {
        fs::remove_file(build.join("CMakeCache.txt")).unwrap();
        fs::remove_dir_all(build.join("CMakeFiles")).unwrap();
    }
}

/// Copies the command-line program and the headers for MEX files to the folder of the programs, and makes the empty folder
/// for matlabroot there.
fn programs(cmake: &Path, sources: &Path) {
    // OUT_DIR is in <profile>/build.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let build = out.ancestors().find(|p| p.ends_with("build")).unwrap();
    fs::create_dir_all(build.with_file_name("eigenkleid-root")).unwrap();
    let headers = build.with_file_name("include/Eigenkleid/mex");
    fs::create_dir_all(&headers).unwrap();
    for file in fs::read_dir(sources.join("Eigenkleid/mex")).unwrap().map(|f| f.unwrap()) {
        fs::copy(file.path(), headers.join(file.file_name())).unwrap();
    }
    // A new file, because macOS keeps the signature of the old one; the rename also works while the old one runs.
    let new = build.with_file_name("eigenkleid.new");
    fs::copy(cmake.join("eigenkleid/eigenkleid"), &new).unwrap();
    fs::rename(new, build.with_file_name("eigenkleid")).unwrap();
}

/// Writes the version of Eigenkleid and the notices of the parts from other authors.
fn notices(dir: &Path, downloads: &Path, hdf5: Option<PathBuf>) {
    let cmake = fs::read_to_string(dir.join("CMakeLists.txt")).unwrap();
    let after = |key: &str, end: char| {
        let rest = cmake.split_once(key).map_or("", |(_, r)| r);
        rest.split(end).next().unwrap_or_default().trim().to_owned()
    };
    println!("cargo:rustc-env=EIGENKLEID_VERSION={}", after("project(Eigenkleid VERSION", 'L'));
    let git = |args: &[&str]| {
        let out = Command::new("git").current_dir(dir).args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    // A folder without its own repository can be inside the one of Eigenkreide.
    let own =
        git(&["rev-parse", "--show-toplevel"]).is_some_and(|t| Path::new(&t).canonicalize().is_ok_and(|t| t == dir));
    let commit = if own { git(&["describe", "--always", "--dirty", "--exclude=*", "--abbrev=12"]) } else { None };
    println!("cargo:rustc-env=EIGENKLEID_COMMIT={}", commit.unwrap_or_default());
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]).filter(|_| own) {
        println!("cargo:rerun-if-changed={}", dir.join(log).display());
    }
    println!("cargo:rerun-if-changed={}", dir.join("NOTICE").display());

    let line = "-".repeat(76);
    let commit = after("EIGENKLEID_EIGEN_COMMIT \"", '"');
    let mut text = format!(
        "Eigen\nhttps://gitlab.com/libeigen/eigen, commit {commit}\n\n\
         Eigenkleid uses the C++ templates of Eigen without changes, under the Mozilla Public\n\
         License 2.0. The source code of this version is at\n\
         https://gitlab.com/libeigen/eigen/-/tree/{commit}\n\
         Some files have the Apache License 2.0 or the BSD license of Intel.\n\n"
    );
    for name in ["COPYING.MPL2", "COPYING.BSD"] {
        let file = downloads.join("eigen-src").join(name);
        println!("cargo:rerun-if-changed={}", file.display());
        text += &fs::read_to_string(file).unwrap_or_default();
        text += "\n";
    }
    // The first part of the file is about Eigenkleid itself.
    let notice = fs::read_to_string(dir.join("NOTICE")).unwrap();
    let (_, others) = notice.split_once(&format!("\n{line}\n")).expect("NOTICE has no line between its parts");
    text += &format!("{line}\n{others}");
    let isocline = fs::read_to_string(downloads.join("isocline-src/LICENSE")).expect("isocline has no file LICENSE");
    text += &format!("\n{line}\nisocline\nhttps://github.com/daanx/isocline, in the program eigenkleid\n\n{isocline}");
    if let Some(file) = hdf5 {
        println!("cargo:rerun-if-changed={}", file.display());
        text += &format!("\n{line}\n{}", fs::read_to_string(file).unwrap());
    }
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("notices.txt"), text).unwrap();
}
