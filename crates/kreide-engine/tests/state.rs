// SPDX-License-Identifier: MPL-2.0
//! One test, because the working directory belongs to the process.
use kreide_engine::*;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

/// Starts a session, runs the commands and waits for the end of the last one; gives the output and the exit code.
fn session(state: State, folder: &Path, commands: &[&str], pause: Duration) -> (String, Vec<Variable>, Option<i32>) {
    configured(state, None, folder, commands, pause)
}
fn configured(
    state: State,
    config: Option<ConfigFile>,
    folder: &Path,
    commands: &[&str],
    pause: Duration,
) -> (String, Vec<Variable>, Option<i32>) {
    let mut engine = Eigenkleid::start_with(folder, Some(state), config, || {});
    commands.iter().for_each(|c| engine.eval(c));
    let (mut left, mut text, mut variables, mut code) = (commands.len(), String::new(), vec![], None);
    let begin = Instant::now();
    while left > 0 {
        assert!(begin.elapsed() < Duration::from_secs(20), "no answer: {text}");
        match engine.poll() {
            Some(Event::Output { text: t, .. }) => text += &t,
            Some(Event::Workspace(w)) => variables = w,
            Some(Event::Done(_)) => left -= 1,
            Some(Event::Exit(c)) => (code, left) = (Some(c), 0),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    std::thread::sleep(pause);
    if !pause.is_zero() {
        // The state must be on the disk before the end.
        std::mem::forget(engine);
    } else {
        engine.close();
    }
    (text, variables, code)
}

#[test]
fn workspace_and_directory_survive() {
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!("kreide-state-{}", std::process::id()));
    let (dir, work) = (root.join("state"), root.join("work"));
    fs::create_dir_all(&work).unwrap();
    let no = Duration::ZERO;
    let names = |v: &[Variable]| v.iter().map(|v| v.name.clone()).collect::<Vec<_>>().join(" ");
    let first = State::open(&dir, true).unwrap();
    assert!(first.keeps() && first.directory.is_none());
    let other = State::open(&dir, true).unwrap();
    assert!(!other.keeps() && other.note.is_some(), "only one session keeps the workspace");
    let make = "a = magic(3); s.x = {1, 'two'}; t = \"text\"; m = sparse([0 1i]); f = @(x) x + 1; c = {f};";
    let cd = format!("cd('{}')", work.display());
    let (text, ..) = session(first, &root, &[make, &cd], no);
    assert_eq!(text, "");
    let (text, v, _) = session(other, &root, &["b = 1;"], no);
    assert!(text.contains("not kept") && names(&v) == "b", "{text}");

    let state = State::open(&dir, true).unwrap();
    assert_eq!(state.directory.as_deref(), Some(work.as_path()));
    let test = "ok = isequal(a, magic(3)) && isequal(s.x, {1, 'two'}) && t == \"text\" && isequal(m, sparse([0 1i])) && \
        f(2) == 3 && c{1}(4) == 5";
    let (text, v, _) = session(state, &work, &[test], no);
    assert!(!text.contains("not saved"), "{text}");
    assert!(text.contains("ok =") && text.contains('1') && names(&v) == "a c f m ok s t", "{text} {}", names(&v));

    let empty = State::open(&dir, false).unwrap();
    assert_eq!(empty.directory.as_deref(), Some(work.as_path()));
    assert_eq!(names(&session(empty, &work, &["z = 1;"], no).1), "z");

    // exit ends functions and try blocks, and the variables of the base workspace are kept.
    let code = "function leave()\n  inner = 1; try, exit(3), catch, disp('caught'), end\n  disp('after')\nend\nk = 7; leave(); k = 8;";
    let (text, _, code) = session(State::open(&dir, true).unwrap(), &work, &[code], no);
    assert_eq!((code, text.as_str()), (Some(3), ""));
    let (text, v, code) = session(State::open(&dir, true).unwrap(), &work, &["k", "quit('bad')", "quit force"], no);
    assert!(names(&v).contains("k") && !names(&v).contains("inner"), "{}", names(&v));
    assert!(text.contains('7') && text.contains("exit code"), "{text}");
    assert_eq!(code, Some(0));

    // The save has the variables of before the onCleanup tasks, and the tasks run.
    let mark = work.join("mark");
    let code =
        format!("kept = 3; o = onCleanup(@() fclose(fopen('{}', 'w'))); cellfun(@(x) exit(x), {{5}});", mark.display());
    let (text, _, code) = session(State::open(&dir, true).unwrap(), &work, &[&code], no);
    assert_eq!((code, text.as_str(), mark.exists()), (Some(5), "", true));
    let (text, v, _) = session(State::open(&dir, true).unwrap(), &work, &["clear k"], no);
    assert!(names(&v).contains("kept") && text.contains("not saved: o ("), "{text} {}", names(&v));

    // Objects keep their class; an error in saveobj leaves out only that variable.
    fs::write(work.join("Good.m"), "classdef Good\n  properties\n    a = 1\n  end\nend\n").unwrap();
    let bad = "classdef Bad\n  properties\n    a = 1\n  end\n  methods\n    function s = saveobj(o)\n      error('no'); s = o;\n    end\n  end\nend\n";
    fs::write(work.join("Bad.m"), bad).unwrap();
    let make = "clear; g = Good; g.a = 4; b = Bad; w = containers.Map({'x'}, {7});";
    session(State::open(&dir, true).unwrap(), &work, &[make], no);
    let test = "ok = isa(g, 'Good') && g.a == 4 && w('x') == 7";
    let (text, v, _) = session(State::open(&dir, true).unwrap(), &work, &[test], no);
    assert!(text.contains("not saved: b (Bad)") && text.contains("ok =") && text.contains('1'), "{text}");
    assert_eq!(names(&v), "g ok w");

    // Dates, durations and categories come back, also in a cell.
    let make = "clear; d = datetime(2026, 1, 2, 3, 4, 5.5) + days(0:1); u = duration(1, 2, 3); m = calmonths(2); \
        c = categorical({'r', 'b', 'r'}, {'b', 'r', 'z'}, 'Ordinal', true); k = {d, u; c, 'x'};";
    let (text, v, _) = session(State::open(&dir, true).unwrap(), &work, &[make], no);
    assert!(names(&v) == "c d k m u" && !text.contains("error"), "{text}");
    let test = "ok = isequal(d, datetime(2026, 1, 2, 3, 4, 5.5) + days(0:1)) && u == duration(1, 2, 3) && \
        isequal(m, calmonths(2)) && isequal(cellstr(c), {'r', 'b', 'r'}) && isordinal(c) && numel(categories(c)) == 3 && \
        isequal(k{1, 1}, d) && isequal(k{1, 2}, u) && isequal(k{2, 1}, c)";
    let (text, v, _) = session(State::open(&dir, true).unwrap(), &work, &[test], no);
    assert!(!text.contains("not saved") && text.contains("ok =") && text.contains('1'), "{text}");
    assert_eq!(names(&v), "c d k m ok u");

    // Version 0.1.0 wrote them in a different layout.
    let old = root.join("old");
    fs::create_dir_all(&old).unwrap();
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dates-0.1.0.mat"), old.join("workspace.mat")).unwrap();
    let (text, v, _) = session(State::open(&old, true).unwrap(), &work, &[test], no);
    assert!(text.contains("ok =") && text.contains('1') && !text.contains("error"), "{text}");
    assert_eq!(names(&v), "c d k m ok u");

    // An idle session saves without an end.
    session(State::open(&dir, true).unwrap(), &work, &["clear; idle = 5;"], Duration::from_millis(2500));
    let copy = root.join("copy");
    fs::create_dir_all(&copy).unwrap();
    fs::copy(dir.join("workspace.mat"), copy.join("workspace.mat")).unwrap();
    let (_, v, _) = session(State::open(&copy, true).unwrap(), &work, &["clear x"], no);
    assert_eq!(names(&v), "idle");

    // The startup script runs before the variables come back, and its exit does not replace them.
    let (file, script) = (root.join("config"), root.join("it's a start.m"));
    let config = Some(ConfigFile::new(file.clone()));
    fs::write(&file, format!("startup = {}\npath = {}\n", script.display(), root.join("tools").display())).unwrap();
    fs::create_dir_all(root.join("tools")).unwrap();
    fs::write(root.join("tools/from_tools.m"), "function y = from_tools\n  y = 6;\nend\n").unwrap();
    fs::write(&script, "idle = from_tools; more = idle;").unwrap();
    let (text, v, _) = configured(State::open(&copy, true).unwrap(), config.clone(), &work, &["idle, more"], no);
    assert!(text.contains('5') && text.contains('6') && names(&v) == "idle more", "{text}");
    fs::write(&script, "clear; exit(2)").unwrap();
    let (_, _, code) = configured(State::open(&copy, true).unwrap(), config, &work, &["1;"], no);
    assert_eq!(code, Some(2));
    let (_, v, _) = session(State::open(&copy, true).unwrap(), &work, &["clear more"], no);
    assert_eq!(names(&v), "idle");

    fs::write(copy.join("workspace.mat"), "damaged").unwrap();
    let (text, v, _) = session(State::open(&copy, true).unwrap(), &work, &["n = 1;"], no);
    assert!(text.contains("not restored") && names(&v) == "n", "{text}");
    assert_eq!(fs::read(copy.join("workspace-unreadable.mat")).unwrap(), b"damaged");
    fs::remove_dir_all(&root).unwrap();
}
