// SPDX-License-Identifier: MPL-2.0
//! The license notices of the crates in the program, from the metadata of Cargo. The build script and a test use it.
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

/// Permissive licenses; the first ones are preferred when a crate gives a choice.
pub const ALLOWED: [&str; 15] = [
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "Zlib",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "0BSD",
    "BSL-1.0",
    "Unlicense",
    "CC0-1.0",
    "Unicode-3.0",
    "Apache-2.0 WITH LLVM-exception",
    "OFL-1.1",
    "Ubuntu-font-1.0",
];

/// The licenses to use for an SPDX expression, or nothing if one that is necessary is not in the list.
pub fn choose(expression: &str) -> Option<Vec<&'static str>> {
    let text = expression.replace('/', " OR ").replace('(', " ( ").replace(')', " ) ");
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut at = 0;
    let found = either(&words, &mut at)?;
    let mut ids: Vec<usize> = found.filter(|_| at == words.len())?;
    ids.sort();
    ids.dedup();
    Some(ids.into_iter().map(|k| ALLOWED[k]).collect())
}
/// The outer result is the syntax, and the inner one the permission.
type Choice = Option<Option<Vec<usize>>>;

fn either(words: &[&str], at: &mut usize) -> Choice {
    let mut best = both(words, at)?;
    while words.get(*at) == Some(&"OR") {
        *at += 1;
        let other = both(words, at)?;
        let rank = |c: &Option<Vec<usize>>| c.as_ref().map_or(usize::MAX, |v| v.iter().copied().max().unwrap_or(0));
        if rank(&other) < rank(&best) {
            best = other;
        }
    }
    Some(best)
}
fn both(words: &[&str], at: &mut usize) -> Choice {
    let mut all = one(words, at)?;
    while words.get(*at) == Some(&"AND") {
        *at += 1;
        let other = one(words, at)?;
        all = all.zip(other).map(|(a, b)| [a, b].concat());
    }
    Some(all)
}
fn one(words: &[&str], at: &mut usize) -> Choice {
    let word = *words.get(*at)?;
    *at += 1;
    if word == "(" {
        let inner = either(words, at)?;
        let end = words.get(*at) == Some(&")");
        *at += 1;
        return end.then_some(inner);
    }
    let mut name = word.to_owned();
    if words.get(*at) == Some(&"WITH") {
        name = format!("{word} WITH {}", words.get(*at + 1)?);
        *at += 2;
    }
    Some(ALLOWED.iter().position(|a| *a == name).map(|k| vec![k]))
}

/// The answer of `cargo metadata`, for one target or for all.
pub fn metadata(cargo: &str, folder: &Path, target: Option<&str>) -> Value {
    let mut c = Command::new(cargo);
    c.current_dir(folder).args(["metadata", "--format-version", "1", "--locked"]);
    if let Some(t) = target {
        c.args(["--filter-platform", t]);
    }
    let out = c.output().expect("cargo metadata does not start");
    assert!(out.status.success(), "cargo metadata: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a)
}

/// All crates that `root` links, without build scripts and macros, sorted by name.
fn linked<'a>(data: &'a Value, root: &str) -> Vec<&'a Value> {
    let packages: BTreeMap<&str, &Value> = list(&data["packages"]).iter().map(|p| (text(&p["id"]), p)).collect();
    let nodes: BTreeMap<&str, &Value> = list(&data["resolve"]["nodes"]).iter().map(|n| (text(&n["id"]), n)).collect();
    let mut open: Vec<&str> = packages.iter().filter(|(_, p)| p["name"] == root).map(|(id, _)| *id).collect();
    let mut seen: BTreeMap<&str, &Value> = BTreeMap::new();
    while let Some(id) = open.pop() {
        let p = packages[id];
        let is_macro = list(&p["targets"]).iter().any(|t| list(&t["kind"]).iter().any(|k| k == "proc-macro"));
        if is_macro || seen.insert(id, p).is_some() {
            continue;
        }
        for d in list(&nodes[id]["deps"]) {
            if list(&d["dep_kinds"]).iter().any(|k| k["kind"].is_null()) {
                open.push(text(&d["pkg"]));
            }
        }
    }
    let mut found: Vec<&Value> = seen.into_values().filter(|p| !p["source"].is_null()).collect();
    found.sort_by_key(|p| (text(&p["name"]), text(&p["version"])));
    found
}

/// The files with notices for the chosen licenses, and of the fonts and tables in the crate.
fn files(folder: &Path, chosen: &[&str]) -> (Vec<String>, bool) {
    let names = |d: &Path| {
        let mut v: Vec<_> = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.retain(|f| f.is_file());
        v.sort();
        v
    };
    let read = |f: &Path| String::from_utf8_lossy(&fs::read(f).unwrap_or_default()).into_owned();
    let (mut found, mut own) = (vec![], false);
    for f in names(folder) {
        let name = f.file_name().unwrap().to_string_lossy().to_uppercase();
        let starts = ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"];
        if !starts.iter().any(|s| name.starts_with(s)) {
            continue;
        }
        let kinds = [
            ("GPL", "GPL"),
            ("APACHE", "Apache-2.0"),
            ("MIT", "MIT"),
            ("ZLIB", "Zlib"),
            ("BSL", "BSL-1.0"),
            ("BOOST", "BSL-1.0"),
            ("BSD", "BSD"),
            ("UNLICENSE", "Unlicense"),
        ];
        if let Some((_, id)) = kinds.iter().find(|(k, _)| name.contains(k))
            && !chosen.iter().any(|c| c.starts_with(id))
        {
            continue;
        }
        own |= !name.starts_with("NOTICE") && !name.starts_with("COPYRIGHT");
        found.push(read(&f));
    }
    for f in names(&folder.join("fonts")) {
        if f.extension().is_some_and(|e| e == "txt") {
            found.push(read(&f));
        }
    }
    for f in names(&folder.join("data")) {
        let head: Vec<String> = read(&f).lines().take_while(|l| l.starts_with('#')).map(Into::into).collect();
        if head.iter().any(|l| l.contains("Copyright")) {
            found.push(head.join("\n"));
        }
    }
    (found, own)
}

/// The notices of all crates that `root` links for the target. `standard` has the texts for crates without a file.
pub fn of_crates(data: &Value, root: &str, standard: &Path) -> String {
    let mut names = String::new();
    let mut texts: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for p in linked(data, root) {
        let name = format!("{} {}", text(&p["name"]), text(&p["version"]));
        let expression = text(&p["license"]);
        let chosen = choose(expression)
            .unwrap_or_else(|| panic!("the license of the crate {name} is not in the allowed list: {expression:?}"));
        let source = p["repository"].as_str().unwrap_or("https://crates.io");
        names += &format!("{name}\n    {}  {source}\n", chosen.join(" and "));
        let (mut found, own) = files(Path::new(text(&p["manifest_path"])).parent().unwrap(), &chosen);
        if !own {
            let authors: Vec<&str> =
                list(&p["authors"]).iter().map(|a| text(a).split('<').next().unwrap().trim()).collect();
            let holder = if authors.is_empty() { format!("the contributors of {source}") } else { authors.join(", ") };
            let main = chosen[0];
            let words = fs::read_to_string(standard.join(format!("{main}.txt")))
                .unwrap_or_else(|_| panic!("{name} has no license file, and there is no text for {main}"));
            found.push(format!("Copyright (c) {holder}\n\n{words}"));
        }
        for t in found {
            let key = t.split_whitespace().collect::<Vec<_>>().join(" ");
            texts.entry(key).or_insert_with(|| (t, vec![])).1.push(name.clone());
        }
    }
    let mut texts: Vec<_> = texts.into_values().collect();
    texts.sort_by(|a, b| a.1.cmp(&b.1));
    let mut out = format!("{names}\n");
    for (t, users) in texts {
        out += &format!("{LINE}\nFor {}:\n\n{}\n\n", users.join(", "), t.trim_matches(['\n', '\r', '\u{feff}']));
    }
    out
}

pub const LINE: &str =
    "----------------------------------------------------------------------------------------------------";

/// Lines of at most 100 characters, without tabs and page breaks.
pub fn wrap(text: &str) -> String {
    let mut out = String::new();
    for line in text.replace('\t', "    ").replace(['\r', '\u{c}', '\u{feff}'], "").lines() {
        let mut rest = line.trim_end();
        while rest.chars().count() > 100 {
            let end = rest.char_indices().nth(100).unwrap().0;
            let cut = rest[..end].rfind(' ').filter(|c| !rest[..*c].trim().is_empty()).unwrap_or(end);
            out += rest[..cut].trim_end();
            out.push('\n');
            rest = rest[cut..].trim_start();
        }
        out += rest;
        out.push('\n');
    }
    out
}
