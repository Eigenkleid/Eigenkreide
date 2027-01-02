// SPDX-License-Identifier: MPL-2.0
use kreide_engine::*;
use std::time::{Duration, Instant};

struct Run {
    engine: Eigenkleid,
    output: String,
    errors: String,
    workspace: Vec<Variable>,
    figures: Vec<Figure>,
    refreshes: usize,
    asked: Vec<Ask>,
    completions: Vec<Completion>,
    place: Option<(Option<std::path::PathBuf>, usize)>,
    path: Vec<std::path::PathBuf>,
    /// The next lines of the user; None is the end of the input.
    lines: std::collections::VecDeque<Option<&'static str>>,
    prompts: Vec<String>,
    clipboard: String,
}

impl Run {
    fn new() -> Self {
        let folder = std::env::temp_dir().join("eigenkreide-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let engine = Eigenkleid::start(&folder, || {});
        let (output, errors) = (String::new(), String::new());
        Self {
            engine,
            output,
            errors,
            workspace: vec![],
            figures: vec![],
            refreshes: 0,
            asked: vec![],
            completions: vec![],
            place: None,
            path: vec![],
            lines: Default::default(),
            prompts: vec![],
            clipboard: String::new(),
        }
    }
    fn wait(&mut self) -> Outcome {
        self.wait_and(|_| {})
    }
    /// Stops it, as the Stop button does.
    fn stop(&mut self) -> Outcome {
        self.wait_and(|e| e.interrupt())
    }
    fn wait_and(&mut self, idle: impl Fn(&Eigenkleid)) -> Outcome {
        let begin = Instant::now();
        loop {
            match self.engine.poll() {
                Some(Event::Output { text, error: false }) => self.output += &text,
                Some(Event::Output { text, error: true }) => self.errors += &text,
                Some(Event::Workspace(w)) => self.workspace = w,
                Some(Event::Figures(f)) => {
                    self.figures = f.to_vec();
                    self.refreshes += 1;
                }
                Some(Event::Done(o)) => return o,
                Some(Event::Ready) => {}
                Some(Event::Completion(c)) => self.completions.push(c),
                Some(Event::Export(e)) => {
                    let ok = e.path.ends_with("good.pdf") && e.dots_per_inch == 300.0;
                    let _ = e.reply.send(if ok { Ok(()) } else { Err("bad file".into()) });
                    self.figures = vec![e.figure];
                }
                Some(Event::Place { file, line }) => self.place = Some((file, line)),
                Some(Event::Path(p)) => self.path = p,
                Some(Event::Clear) => self.output.clear(),
                Some(Event::Ask(a)) => self.asked.push(*a),
                Some(Event::Read { number, prompt }) => {
                    self.prompts.push(prompt);
                    if let Some(line) = self.lines.pop_front() {
                        self.engine.answer(number, line);
                    }
                }
                Some(Event::Clipboard(c)) => {
                    self.clipboard = c.copy.unwrap_or(std::mem::take(&mut self.clipboard));
                    let _ = c.reply.send(self.clipboard.clone());
                }
                Some(Event::ReadEnd(_)) => {}
                Some(Event::Withdraw(_) | Event::Pause(_)) => {}
                Some(Event::Exit(code)) => panic!("exit {code}"),
                None => {
                    idle(&self.engine);
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            assert!(begin.elapsed() < Duration::from_secs(20), "no answer");
        }
    }
    fn eval(&mut self, code: &str) -> Outcome {
        self.output.clear();
        self.errors.clear();
        self.engine.eval(code);
        self.wait()
    }
    fn var(&self, name: &str) -> &Variable {
        self.workspace.iter().find(|v| v.name == name).unwrap()
    }
}

#[test]
fn output_errors_and_workspace() {
    let mut r = Run::new();
    assert_eq!(r.eval("x = 41 + 1, s = 'text'; c = {1, 'two'; [1 2 3], @sin}; z = [1+2i 3];"), Outcome::Ok);
    assert!(r.output.contains("42"), "{}", r.output);
    assert_eq!((r.var("x").preview.as_str(), r.var("x").class.as_str()), ("42", "double"));
    assert_eq!(r.var("s").preview, "text");
    assert_eq!(r.var("z").preview, "[1 + 2i 3 + 0i]");
    let Content::Cells(c) = &r.var("c").content else { panic!() };
    assert_eq!(c[..3], ["1", "1×3 double", "two"]);
    assert_eq!(r.eval("undefined_name + 1"), Outcome::Failed);
    assert!(r.errors.contains("undefined_name"), "{}", r.errors);
    assert_eq!(r.eval("clear x"), Outcome::Ok);
    assert!(r.workspace.iter().all(|v| v.name != "x"));
}

#[test]
fn snapshots_do_not_change() {
    let mut r = Run::new();
    r.eval("a = magic(4); b = int8([1 2]); e = zeros(0, 3); m = sparse([0 5; 0 0]);");
    let Content::Numeric(a) = r.var("a").content.clone() else { panic!() };
    let Content::Numeric(m) = r.var("m").content.clone() else { panic!() };
    r.eval("a(1) = -1; clear b");
    assert_eq!((a.get(0), a.get(15), a.get(16)), (Some((16.0, 0.0)), Some((1.0, 0.0)), None));
    assert_eq!(m.get(2), Some((5.0, 0.0)));
    let Content::Numeric(now) = &r.var("a").content else { panic!() };
    assert_eq!(now.get(0), Some((-1.0, 0.0)));
    drop(r);
    assert_eq!(a.get(0), Some((16.0, 0.0)));
}

#[test]
fn interrupt_stops_loops_output_and_pause() {
    let mut r = Run::new();
    for code in ["k = 0; while true, k = k + 1; end", "while true, end", "while true, disp(1), end", "pause(30)"] {
        r.engine.eval(code);
        std::thread::sleep(Duration::from_millis(150));
        let begin = Instant::now();
        assert_eq!(r.stop(), Outcome::Interrupted, "{code}");
        assert!(begin.elapsed() < Duration::from_secs(1), "{code}");
    }
    for _ in 0..50 {
        r.engine.eval("while true, end");
        assert_eq!(r.stop(), Outcome::Interrupted);
    }
    r.engine.interrupt();
    assert_eq!(r.eval("s = 0; for k = 1:100, s = s + k; end"), Outcome::Ok);
    assert_eq!(r.var("s").preview, "5050");
    let begin = Instant::now();
    assert_eq!(r.eval("pause(0.4); pause off; pause(30); pause on"), Outcome::Ok);
    let time = begin.elapsed().as_secs_f64();
    assert!((0.4..0.75).contains(&time), "one wait of 0.4 s, not {time}");
}

#[test]
fn programs_read_lines() {
    let mut r = Run::new();
    r.lines = [Some("6 * 7"), Some("größe 1"), Some("")].into();
    assert_eq!(r.eval("a = input('n? '); b = input('', 's'); c = input('c');"), Outcome::Ok, "{}", r.errors);
    assert_eq!(r.prompts, ["n? ", "", "c"]);
    assert_eq!((r.var("a").preview.as_str(), r.var("b").preview.as_str()), ("42", "größe 1"));
    assert_eq!(r.var("c").dims, [0, 0]);
    // The commands of keyboard; the workbench has their variables before the next line.
    r.lines = [Some("q = a + 1;"), Some("bad_name"), Some("return")].into();
    assert_eq!(r.eval("keyboard; z = q;"), Outcome::Ok);
    assert!(r.errors.contains("bad_name"), "{}", r.errors);
    assert_eq!(r.var("z").preview, "43");
    r.lines = [Some("2"), None].into();
    assert_eq!(r.eval("m = menu('Pick', 'one', 'two')"), Outcome::Ok);
    assert!(r.output.contains("[ 2] two"), "{}", r.output);
    assert_eq!(r.eval("input('x')"), Outcome::Failed);
    assert!(r.errors.contains("the input has ended"), "{}", r.errors);
    // Without an answer, Stop ends the wait, and the next command works.
    let begin = Instant::now();
    r.engine.eval("input('never')");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(r.stop(), Outcome::Interrupted);
    assert!(begin.elapsed() < Duration::from_secs(1));
    r.lines = [Some("5")].into();
    assert_eq!(r.eval("w = input('') + 1;"), Outcome::Ok);
    assert_eq!(r.var("w").preview, "6");
}

#[test]
fn clipboard_and_diary() {
    let mut r = Run::new();
    r.clipboard = "from outside".into();
    assert_eq!(r.eval("s = clipboard('paste'); clipboard('copy', [1 2; 3 4]);"), Outcome::Ok, "{}", r.errors);
    assert_eq!((r.var("s").preview.as_str(), r.clipboard.as_str()), ("from outside", "[1 2;3 4]"));
    let file = std::env::temp_dir().join(format!("kreide-diary-{}.txt", std::process::id()));
    r.eval(&format!("diary('{}')", file.display()));
    r.lines = [Some("3")].into();
    r.eval("x = input('n? ');");
    r.eval("no_such_name");
    r.eval("diary off");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    let parts = ["x = input('n? ');\n", "n? 3\n", "no_such_name\n", "error: "];
    let places: Vec<_> = parts.iter().map(|p| text.find(p)).collect();
    assert!(places.iter().all(Option::is_some) && places.is_sorted(), "{text}");
}

#[test]
fn figures() {
    let mut r = Run::new();
    r.eval(
        "x = linspace(0, 6, 50); plot(x, sin(x), 'r--', x, cos(x), 'o'); title('T'); xlabel('time'); \
         legend('a', 'b'); grid on; ylim([-2 2]);",
    );
    assert_eq!(r.errors, "");
    let f = &r.figures[0];
    assert_eq!((f.number, f.axes.len()), (1, 1));
    let a = &f.axes[0];
    assert_eq!((a.title.text.as_str(), a.labels[0].text.as_str()), ("T", "time"));
    assert_eq!((a.legend, a.grid, a.manual), (Some(Markup::Tex), [true, true], [false, true]));
    assert_eq!(a.limits[1], Some([-2.0, 2.0]));
    assert_eq!((a.items[0].name.as_str(), a.items[0].color, a.items[0].style), ("a", [255, 0, 0], LineStyle::Dashed));
    assert_eq!((a.items[1].marker, a.items[1].style), (Some('o'), LineStyle::None));
    let Shape::Line(p) = &a.items[0].shape else { panic!() };
    let (p, n) = (p.clone(), p.len());
    assert_eq!((n, p[49][0]), (50, 6.0));

    r.eval("figure; bar([1 2 3]); subplot(2, 1, 2); surf(magic(5));");
    let Shape::Line(q) = &r.figures[0].axes[0].items[0].shape else { panic!() };
    assert!(std::sync::Arc::ptr_eq(&p, q), "points must be kept when the data is the same");
    assert_eq!(r.figures.len(), 2);
    assert!(r.figures[1].axes.iter().any(|a| a.space.as_ref().is_some_and(|s| s.meshes.len() == 1)));

    r.refreshes = 0;
    r.eval("close all; h = plot(1:3); for k = 1:3, set(h, 'YData', [k k k]); drawnow; end");
    assert_eq!((r.refreshes, r.figures.len()), (4, 1));
}

#[test]
fn syntax_check() {
    assert_eq!(check("x = 1;"), Syntax::Complete);
    assert_eq!(check("for k = 1:3"), Syntax::Incomplete);
    assert_eq!(check("x = )"), Syntax::Wrong);
}

#[test]
fn end_during_a_loop_with_output() {
    let r = Run::new();
    r.engine.eval("while true, disp(1), end");
    r.engine.eval("while true, end");
    std::thread::sleep(Duration::from_millis(200));
    let begin = Instant::now();
    drop(r);
    assert!(begin.elapsed() < Duration::from_secs(1));
}

#[test]
fn surfaces_patches_and_images() {
    let mut r = Run::new();
    r.eval(
        "[X, Y] = meshgrid(1:4, 1:3); Z = X.*Y; Z(1, 1) = NaN; surf(X, Y, Z); colormap([1 0 0; 0 0 1]); colorbar; \
         figure; imagesc([1 2; 3 4]); figure; h = patch('Faces', [1 2 3; 1 3 4], 'Vertices', \
         [0 0 0; 1 0 0; 1 1 1; 0 1 1], 'FaceVertexCData', [1; 2], 'FaceColor', 'flat', 'FaceAlpha', 0.5); view(3); \
         figure; plot3(1:3, 1:3, 1:3, 'r'); zlabel('up'); hold on; quiver3(1, 1, 1, 1, 0, 0);",
    );
    assert_eq!(r.errors, "");
    let space = |r: &Run, k: usize| r.figures[k].axes[0].space.clone().unwrap();
    let s = space(&r, 0);
    assert_eq!((s.view, s.limits), ([-37.5, 30.0], [[1.0, 4.0], [1.0, 3.0], [2.0, 12.0]]));
    let m = s.meshes[0].mesh.clone();
    // The cell at the undefined point is not drawn, but its edges between valid points are.
    assert_eq!((m.points.len(), m.triangles.len(), m.edges.len()), (12, 10, 15));
    assert_eq!((m.colors[1], m.colors[11], m.flat), ([255, 0, 0, 255], [0, 0, 255, 255], true));
    assert_eq!(s.color_bar.as_ref().unwrap().1, [2.0, 12.0]);

    let i = space(&r, 1);
    assert_eq!((i.view, i.reverse[1], i.meshes[0].mesh.triangles.len()), ([0.0, 90.0], true, 8));
    assert_eq!((i.limits[0], i.meshes[0].mesh.points[0]), ([0.5, 2.5], [0.5, 0.5, 0.0]));

    let p = &space(&r, 2).meshes[0].mesh;
    assert_eq!((p.points.len(), p.triangles.len(), p.colors[0][3]), (6, 2, 128));
    assert_ne!(p.colors[0], p.colors[3]);

    let l = space(&r, 3);
    assert_eq!((l.z_label.text.as_str(), l.paths.len(), l.paths[0].points[2]), ("up", 2, [3.0; 3]));
    assert_eq!(l.paths[1].points[..2], [[1.0; 3], [2.0, 1.0, 1.0]]);

    r.eval("x = 1;");
    assert!(std::sync::Arc::ptr_eq(&m, &space(&r, 0).meshes[0].mesh), "the mesh must be kept");
    r.eval("figure(1); colormap(gray(8));");
    assert!(!std::sync::Arc::ptr_eq(&m, &space(&r, 0).meshes[0].mesh));
}

/// The area of the triangles of a mesh from above.
fn area(m: &Mesh) -> f64 {
    let turn = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|k| m.points[k as usize]);
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
    };
    m.triangles.iter().map(turn).sum()
}

#[test]
fn faces_of_any_shape() {
    let mut r = Run::new();
    r.eval(
        "x = [0 4 4 2 0]; y = [0 0 3 1 3]; subplot(3, 3, 1); fill(x, y, 'r'); \
         subplot(3, 3, 2); patch('Faces', 1:5, 'Vertices', [x; y]', 'FaceVertexCData', (1:5)', 'FaceColor', 'interp'); \
         subplot(3, 3, 3); fill([0 4 4 0 NaN 1 1 3 3], [0 0 4 4 NaN 1 3 3 1], 'b'); \
         subplot(3, 3, 4); patch([0 0; 4 1; 4 1; 2 0; 0 NaN], [0 5; 0 5; 3 6; 1 6; 3 NaN], 'g'); \
         subplot(3, 3, 5); fill3(x, y, y, 'g'); \
         subplot(3, 3, 6); patch([0 1 2 NaN], [0 1 0 NaN], 'k'); \
         subplot(3, 3, 7); t = pi/2 + (0:4)*4*pi/5; fill(cos(t), sin(t), 'r'); \
         subplot(3, 3, 8); [X, Y] = meshgrid(0:0.1:4, 0:0.1:3); contourf(X, Y, sin(3*X).*cos(4*Y));",
    );
    assert_eq!(r.errors, "");
    let mesh = |k: usize| r.figures[0].axes[k].space.as_ref().unwrap().meshes[0].mesh.clone();
    // The star without the pentagon in its middle.
    let sin = |degrees: f64| degrees.to_radians().sin();
    let inner = sin(18.0) / sin(54.0);
    let tips = 5.0 * inner * sin(36.0) - 2.5 * inner * inner * sin(72.0);
    for (k, exact) in [8.0, 8.0, 12.0, 9.0, 8.0, 0.0, tips, 12.0].into_iter().enumerate() {
        let m = mesh(k);
        assert!((area(&m) - exact).abs() < 1e-9, "{k}: {} and not {exact}", area(&m));
        assert_eq!(m.points.len(), m.colors.len());
    }
    let edges: Vec<usize> = (0..7).map(|k| mesh(k).edges.len()).collect();
    assert_eq!(edges, [5, 5, 8, 9, 5, 2, 5]);
    let color = |m: &Mesh, t: &[u32; 3]| m.colors[t[0] as usize];
    assert!(mesh(0).triangles.iter().all(|t| color(&mesh(0), t) == [255, 0, 0, 255]));
}

#[test]
fn contour_lines_and_bands() {
    let mut r = Run::new();
    let code = "[X, Y] = meshgrid(-2:0.1:2); Z = X.^2 + Y.^2; [C, h] = contour(X, Y, Z, [1 1]); \
                n = C(2, 1); radius = hypot(C(1, 2:end), C(2, 2:end)); e = max(abs(radius - 1)); \
                closed = isequal(C(:, 2), C(:, end)); one = size(C, 2) == n + 1; \
                figure; contourf(X, Y, Z); c = clim; d = get(gca, 'CLim');";
    assert_eq!(r.eval(code), Outcome::Ok, "{}", r.errors);
    assert_eq!((r.var("closed").preview.as_str(), r.var("one").preview.as_str()), ("1", "1"));
    assert!(r.var("e").preview.parse::<f64>().unwrap() < 2e-3, "{}", r.var("e").preview);
    assert_eq!(r.var("c").preview, r.var("d").preview);
    let space = |r: &Run, k: usize| r.figures[k].axes[0].space.clone().unwrap();
    assert!(space(&r, 0).meshes.is_empty() && space(&r, 0).paths.len() == 1);
    let s = space(&r, 1);
    let m = &s.meshes[0];
    let p = |k: u32| m.mesh.points[k as usize];
    let area = |t: &[u32; 3]| {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
    };
    assert!((m.mesh.triangles.iter().map(area).sum::<f64>() - 16.0).abs() < 1e-9);
    assert_eq!(r.eval("contour3(X, Y, Z, 3); v = get(gca, 'View');"), Outcome::Ok, "{}", r.errors);
    assert!(space(&r, 1).paths.iter().all(|p| p.points[0][2] > 0.0));
}

#[test]
fn colormap_and_limits_agree() {
    let mut r = Run::new();
    let code = "imagesc([2 4; 6 10]); a = isequal(colormap, parula(256)); b = isequal(get(gca, 'CLim'), [2 10]); \
                colormap(jet(8)); c = isequal(colormap, jet(8)); colormap default; d = size(get(gcf, 'Colormap'), 1);";
    assert_eq!(r.eval(code), Outcome::Ok, "{}", r.errors);
    for (n, v) in [("a", "1"), ("b", "1"), ("c", "1"), ("d", "256")] {
        assert_eq!(r.var(n).preview, v, "{n}");
    }
}

#[test]
fn changed_views_reach_the_program() {
    let mut r = Run::new();
    assert_eq!(r.eval("plot(1:10); a = get(gca, 'XLim');"), Outcome::Ok, "{}", r.errors);
    let id = r.figures[0].axes[0].id;
    assert_eq!(r.figures[0].axes[0].limits, [Some([0.0, 10.0]); 2]);
    r.engine.adjust(Change { axes: id, view: [0.0, 90.0], limits: [Some([2.0, 5.0]), None] });
    assert_eq!(r.eval("b = get(gca, 'XLim'); m = get(gca, 'YLimMode');"), Outcome::Ok);
    assert_eq!((r.var("b").preview.as_str(), r.var("m").preview.as_str()), ("[2 5]", "auto"));
    r.engine.adjust(Change { axes: id, view: [30.0, 20.0], limits: [None, None] });
    r.eval("b = get(gca, 'XLim'); v = get(gca, 'View');");
    assert_eq!((r.var("b").preview.as_str(), r.var("v").preview.as_str()), ("[0 10]", "[30 20]"));
}

#[test]
fn export_waits_for_the_file() {
    let mut r = Run::new();
    let code =
        "f = figure('Visible', 'off', 'Position', [1 1 300 200]); plot(1:3); print(f, '-dpdf', '-r300', 'good');";
    assert_eq!(r.eval(code), Outcome::Ok, "{}", r.errors);
    assert!(r.figures.is_empty(), "the hidden figure must stay hidden");
    assert_eq!(r.eval("saveas(f, 'bad.png')"), Outcome::Failed);
    assert!(r.errors.contains("bad file"), "{}", r.errors);
    assert_eq!(r.eval("print -deps x"), Outcome::Failed);
    assert!(r.errors.contains("not available"), "{}", r.errors);
}

#[test]
fn image_files() {
    let mut r = Run::new();
    let name = std::env::temp_dir().join(format!("kreide-image-{}.png", std::process::id()));
    let code = format!(
        "p = '{}'; a = uint8(reshape(0:10:230, 2, 4, 3)); imwrite(a, p); ok = isequal(imread(p), a); w = imfinfo(p).Width;",
        name.display()
    );
    let outcome = r.eval(&code);
    let _ = std::fs::remove_file(&name);
    assert_eq!(outcome, Outcome::Ok, "{}", r.errors);
    assert_eq!((r.var("ok").preview.as_str(), r.var("w").preview.as_str()), ("1", "4"));
}

#[test]
fn completion() {
    let mut r = Run::new();
    r.eval("s.alpha = 1; s.alto = 2;");
    r.engine.complete("λ; x = s.al");
    r.engine.complete("linspac");
    r.eval("");
    let all = std::mem::take(&mut r.completions);
    let [a, b] = &all[..] else { panic!("{all:?}") };
    assert_eq!((a.text.as_str(), &a.text[a.start..], a.prefix.as_str()), ("λ; x = s.al", "al", "al"));
    let field = |n: &str| (n.to_owned(), "field".to_owned());
    assert_eq!(a.candidates, [field("alpha"), field("alto")]);
    assert_eq!(b.candidates, [("linspace".to_owned(), "function".to_owned())]);
}

#[test]
fn places_of_errors() {
    let dir = std::env::temp_dir().join(format!("kreide-place-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, text: &str| {
        let f = dir.join(name);
        std::fs::write(&f, text).unwrap();
        f
    };
    let script = file("place_script.m", "x = 1;\n\nplace_outer(2);\n");
    let outer =
        file("place_outer.m", "function place_outer(a)\nplace_inner(a);\nend\nfunction place_inner(a)\n\na(5);\nend\n");
    let bad = file("place_bad.m", "x = 1;\ny = (2;\n");
    let mut r = Run::new();
    let folder = dir.display();
    r.eval(&format!("addpath('{folder}')"));
    assert!(r.path.contains(&dir));
    for (code, place) in [
        ("place_script", Some((Some(outer), 6))),
        ("clear x; place_script(1)", None),
        ("place_bad", Some((Some(bad), 2))),
        (&format!("run('{folder}/place_bad.m')"), Some((None, 2))),
        ("try, place_script, catch, end; nothing_here", Some((None, 1))),
        ("x = 1", None),
    ] {
        r.place = None;
        r.eval(code);
        if code.contains("(1)") {
            assert_ne!(r.errors, "");
            continue;
        }
        assert_eq!(r.place, place, "{code}: {}", r.errors);
    }
    std::fs::write(&script, "x = 1;\nnothing_here\n").unwrap();
    r.engine.files_changed();
    r.eval(&format!("run('{folder}/place_script.m')"));
    assert_eq!(r.place, Some((None, 2)), "{}", r.errors);
    r.eval("place_script");
    assert_eq!(r.place, Some((Some(script.clone()), 2)), "{}", r.errors);
    // A function of the library has no file to open, so the line of the user that called it is the place.
    std::fs::write(&script, "x = 1;\n\nknnsearch({}, 1, 2)\n").unwrap();
    r.engine.files_changed();
    r.eval("place_script");
    assert_eq!(r.place, Some((Some(script), 3)), "{}", r.errors);
    for code in ["knnsearch({}, 1, 2)", &format!("run('{folder}/place_script.m')")] {
        r.eval(code);
        let Some((Some(f), _)) = &r.place else { panic!("{code}: {:?}", r.place) };
        assert!(is_built_in(f) && f.ends_with("knnsearch.m"), "{code}: {f:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Each point of a scatter plot can have its own color and size, also in a flat view.
#[test]
fn scatter_points_differ() {
    let mut r = Run::new();
    r.eval("scatter(1:2, 3:4, [16 100], [1 0 0; 0 0 1], 'filled'); hold on; plot(1:2, 1:2);");
    assert_eq!(r.errors, "");
    let a = &r.figures[0].axes[0];
    let s = a.space.as_ref().expect("colors for each point");
    let marks: Vec<_> =
        s.paths.iter().filter_map(|p| Some((p.mark.as_ref()?.sizes.clone(), p.colors.clone()))).collect();
    assert_eq!(marks, [(vec![4.0, 10.0], vec![[255, 0, 0, 255], [0, 0, 255, 255]])]);
    assert_eq!((s.paths.len(), a.missing.len()), (2, 0));
    // Only the 2-D part draws bars and a right axis.
    for more in ["bar([1 2]);", "yyaxis right; plot(1:2, [5 9]);"] {
        r.eval(&format!("clf; axes; hold on; scatter(1:2, 3:4, [16 100]); {more}"));
        assert_eq!(r.errors, "");
        let a = &r.figures[0].axes[0];
        assert!(a.space.is_none() && a.missing.is_empty(), "{more} {:?}", a.missing);
    }
}

/// The plot of a graph is a group of lines, arrows, markers and labels.
#[test]
fn plots_of_graphs() {
    let mut r = Run::new();
    r.eval("disp(ismethod(graph(1, 2), 'plot'));");
    assert_eq!(r.errors, "");
    if r.output.trim() == "0" {
        eprintln!("skipped: this version of Eigenkleid does not plot graphs");
        return;
    }
    for (kind, arrows) in [("graph", 0), ("digraph", 2)] {
        r.eval(&format!(
            "clf; h = plot({kind}([1 2], [2 3]), 'XData', [0 4 4], 'YData', [0 0 2], 'DisplayName', 'net', \
             'NodeColor', 'b'); highlight(h, 2, 'NodeColor', 'r', 'MarkerSize', 12);"
        ));
        assert_eq!(r.errors, "");
        let a = &r.figures[0].axes[0];
        assert!(a.missing.is_empty(), "{:?}", a.missing);
        let s = a.space.as_ref().unwrap();
        assert_eq!(s.meshes.iter().map(|m| m.mesh.triangles.len()).sum::<usize>(), arrows, "{kind}");
        let (nodes, edges): (Vec<_>, Vec<_>) = s.paths.iter().partition(|p| p.mark.is_some());
        assert_eq!((nodes.len(), edges.len()), (1, 1));
        assert_eq!(nodes[0].points, [[0.0; 3], [4.0, 0.0, 0.0], [4.0, 2.0, 0.0]]);
        assert_eq!(nodes[0].mark.as_ref().unwrap().sizes, [4.0, 12.0, 4.0]);
        assert_eq!(nodes[0].colors, [[0, 0, 255, 255], [255, 0, 0, 255], [0, 0, 255, 255]]);
        let mut labels: Vec<_> = s.texts.iter().map(|t| t.text.text.as_str()).collect();
        labels.sort_unstable();
        assert_eq!(labels, ["1", "2", "3"]);
        assert_eq!(s.paths.iter().filter(|p| p.name == "net").count(), 1);
    }
}

#[test]
fn groups_and_transforms() {
    let mut r = Run::new();
    r.eval(
        "a = axes; g = hggroup('DisplayName', 'both'); t = hgtransform('Parent', g, 'Matrix', \
         [0 -1 0 10; 1 0 0 0; 0 0 1 0; 0 0 0 1]); line([0 1], [0 3], 'Parent', t, 'DisplayName', 'inner'); \
         line(1, 2, 'Parent', g); h = hggroup('Visible', 'off'); line([0 9], [0 9], 'Parent', h); \
         k = line(1:2, 1:2, 'DisplayName', 'no entry', 'HandleVisibility', 'off'); title('T'); xlabel('x');",
    );
    assert_eq!(r.errors, "");
    let a = &r.figures[0].axes[0];
    let line = |i: &Item| if let Shape::Line(p) = &i.shape { p.to_vec() } else { panic!("{i:?}") };
    let mut all: Vec<_> = a.items.iter().map(line).collect();
    all.sort_by_key(|p| p.len());
    assert_eq!((a.items.len(), a.missing.len()), (3, 0), "without the hidden group, and with the hidden handle");
    assert!(all.contains(&vec![[10.0, 0.0], [7.0, 1.0]]), "{all:?}");
    assert_eq!(a.items.iter().filter(|i| i.name == "both").count(), 1);
    assert!(a.items.iter().all(|i| i.name.is_empty() || i.name == "both"));

    r.eval(
        "clf; axes; hold on; t = hgtransform('Matrix', [2 0 0 1; 0 2 0 0; 0 0 1 0; 0 0 0 1]); b = bar([1 2]); s = stem(1:2); \
         f = area([1 -1]); set([b s f], 'Parent', t);",
    );
    assert_eq!(r.errors, "");
    let a = &r.figures[0].axes[0];
    let faces =
        a.items.iter().filter_map(|i| if let Shape::Faces { faces, .. } = &i.shape { Some(faces) } else { None });
    let faces: Vec<_> = faces.collect();
    // Two parts of the area, because it crosses zero, and the two bars.
    let mut counts: Vec<_> = faces.iter().map(|f| f.len()).collect();
    counts.sort_unstable();
    assert_eq!((counts, a.items.len()), (vec![2, 2], 5));
    let [x, y] = a.limits.map(Option::unwrap);
    let inside = |q: &[f64; 2]| (x[0]..=x[1]).contains(&q[0]) && (y[0]..=y[1]).contains(&q[1]);
    assert!(faces.iter().flat_map(|f| f.iter().flatten()).all(inside), "{x:?} {y:?} {faces:?}");
    assert!(faces.iter().any(|f| f[1] == [[4.2, 0.0], [4.2, 4.0], [5.8, 4.0], [5.8, 0.0]]), "{faces:?}");
}

#[test]
fn a_turned_surface_keeps_its_mesh() {
    let mut r = Run::new();
    r.eval("axes; t = hgtransform; surf([0 1], [5 6], [1 2; 3 4], 'Parent', t); view(3);");
    assert_eq!(r.errors, "");
    let mesh = |r: &Run| r.figures[0].axes[0].space.as_ref().unwrap().meshes[0].clone();
    let first = mesh(&r);
    r.eval("set(t, 'Matrix', diag([2 1 1 1]));");
    let second = mesh(&r);
    assert!(std::sync::Arc::ptr_eq(&first.mesh, &second.mesh));
    assert_eq!((first.place.is_unit(), second.place.apply([1.0; 3])), (true, [2.0, 1.0, 1.0]));
    assert_eq!(r.figures[0].axes[0].space.as_ref().unwrap().limits[0], [0.0, 2.0]);
}

#[test]
fn stop_lets_cleanup_tasks_finish() {
    let mut r = Run::new();
    r.eval("function loops(t), c = onCleanup(@() tidy(t)); disp('on'); while true, end, end");
    r.eval("function tidy(t), disp('tidy'); x = tic; while toc(x) < t, end, disp('tidied'); end");
    r.engine.eval("loops(0.3)");
    assert_eq!(r.stop(), Outcome::Interrupted);
    assert!(r.output.contains("tidied"), "{}", r.output);

    r.output.clear();
    r.engine.eval("loops(30)");
    let begin = Instant::now();
    let mut done = None;
    while done.is_none() {
        match r.engine.poll() {
            Some(Event::Output { text, .. }) => r.output += &text,
            Some(Event::Done(o)) => done = Some(o),
            Some(_) => {}
            None => {
                if r.output.contains("on") {
                    r.engine.interrupt();
                }
                if r.output.contains("tidy") {
                    r.engine.interrupt_cleanup();
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert!(begin.elapsed() < Duration::from_secs(20), "{}", r.output);
    }
    assert_eq!(done, Some(Outcome::Interrupted));
    assert!(!r.output.contains("tidied"), "{}", r.output);
}

#[test]
fn dates_and_times() {
    let mut r = Run::new();
    r.eval("d = datetime(2024, 3, 1, 10, 30, 0); u = hours(2); c = calmonths(2); v = d + days(0:9)'; e = {d, u};");
    assert_eq!(r.errors, "");
    for name in ["d", "u", "c", "v", "e"] {
        println!("{:?}", r.var(name));
    }
    assert!(r.var("d").preview.contains("2024"));
    assert!(r.var("u").preview.contains('2') && r.var("c").preview.contains('2'));
    assert_eq!((r.var("v").preview.as_str(), r.var("d").class.as_str()), ("10×1 datetime", "datetime"));
    let Content::Text(t) = &r.var("v").content else { panic!() };
    assert_eq!(t.matches("2024").count(), 10, "{t}");
    let Content::Cells(e) = &r.var("e").content else { panic!() };
    assert!(e[0].contains("2024"), "{e:?}");
}

#[test]
fn categories() {
    let mut r = Run::new();
    r.eval("c = categorical({'red', 'blue', 'red'}); one = c(2); v = repmat(c, 1, 4); e = {one, 1};");
    assert_eq!(r.errors, "");
    for name in ["c", "one", "v", "e"] {
        println!("{:?}", r.var(name));
    }
    assert_eq!((r.var("one").preview.as_str(), r.var("c").preview.as_str()), ("blue", "red blue red"));
    assert_eq!(r.var("v").preview, "1×12 categorical");
    let Content::Text(t) = &r.var("v").content else { panic!() };
    assert_eq!((t.matches("red").count(), t.matches("blue").count()), (8, 4), "{t}");
    let Content::Cells(e) = &r.var("e").content else { panic!() };
    assert_eq!(e[0], "blue");
}

#[test]
fn matlabroot_has_the_toolbox_folders() {
    let mut r = Run::new();
    r.eval(
        "d = matlabroot; names = {'map', 'nnet', 'optim', 'parallel', 'rl', 'stats'};
         found = cellfun(@(n) exist([matlabroot filesep 'toolbox' filesep n], 'dir'), names);
         restoredefaultpath; same = strcmp(d, matlabroot);",
    );
    assert_eq!(r.errors, "");
    r.eval("disp(d)");
    assert!(r.output.trim().ends_with("eigenkleid-root"), "{}", r.output);
    assert_eq!((r.var("found").preview.as_str(), r.var("same").preview.as_str()), ("[7 7 7 7 7 7]", "1"));
    r.eval("f = which('knnsearch'); there = exist(f, 'file');");
    assert_eq!((r.errors.as_str(), r.var("there").preview.as_str()), ("", "2"));
    r.output.clear();
    r.eval("disp(f)");
    let file = std::path::Path::new(r.output.trim());
    assert!(kreide_engine::is_built_in(file) && !file.exists(), "{}", r.output);
    assert!(!kreide_engine::is_built_in(std::path::Path::new("/tmp/toolbox/knnsearch.m")));
}

#[test]
fn load_reads_version_7_3_also_in_workers() {
    if !EIGENKLEID_HDF5 {
        return;
    }
    let mut r = Run::new();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/v73.mat").replace('\'', "''");
    r.eval(&format!(
        "f = '{file}'; load(f); s = [size(x) sum(x(:)) x(2, 1)]; n = zeros(1, 400);
         parfor k = 1:400, d = load(f, 'x'); n(k) = sum(d.x(:)); end, same = all(n == 20100);"
    ));
    assert_eq!(r.errors, "");
    assert_eq!((r.var("s").preview.as_str(), r.var("same").preview.as_str()), ("[20 10 20100 2]", "1"));
}

#[test]
fn small_blocks_are_kept() {
    assert!(small_blocks(), "the linker left out the lists of small blocks");
}

#[test]
fn timers_run_without_a_command() {
    let mut r = Run::new();
    r.eval("count = 0; t = timer('Period', 0.02, 'ExecutionMode', 'fixedRate', 'TasksToExecute', 5, \
        'TimerFcn', @(~, ~) assignin('base', 'count', evalin('base', 'count') + 1), 'StopFcn', @(~, ~) plot(1:3)); start(t);");
    assert_eq!(r.errors, "");
    let begin = Instant::now();
    while r.figures.is_empty() || r.var("count").preview != "5" {
        assert!(begin.elapsed() < Duration::from_secs(10), "{} {}", r.var("count").preview, r.errors);
        match r.engine.poll() {
            Some(Event::Workspace(w)) => r.workspace = w,
            Some(Event::Figures(f)) => r.figures = f.to_vec(),
            Some(Event::Output { text, error: true }) => r.errors += &text,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    r.eval("x = syms_work(); function s = syms_work(), syms a; s = char(expand((a + 1)^2)); end");
    r.eval("delete(t); f = uifigure; b = uibutton(f, 'ButtonPushedFcn', @start_it); z = zoom(gcf); p = pan(gcf); q = rotate3d(gcf);");
    r.eval("ax = axes(figure); surf(ax, peaks(9)); camproj(ax, 'perspective'); p = tightPosition(ax); syms u; u + 1");
    assert_eq!(r.errors, "");
}

#[test]
fn pictures_have_the_limits_and_ticks_of_the_program() {
    let mut r = Run::new();
    let row = |v: &[f64]| v.iter().map(|x| format!("{x:.9}")).collect::<Vec<_>>().join(" ");
    for code in [
        "plot([0.13 0.87], [1.2 9.7])",
        "stem([0.3 1.7], [2.1 5.2])",
        "area([1 2], [3 4; 1 2])",
        "bar([2.1 3.3 5.2])",
        "barh([2.1 3.3 5.2])",
        "bar([1 2; 3 -4], 'stacked')",
        "errorbar([1 2 3], [2 3 4], [1.5 1 1])",
        "histogram([1 2 2 3 3 3], 1:4)",
        "loglog([1 30], [2 700])",
        "imagesc(magic(4)); colorbar",
        "surf(magic(4))",
        "contourf(magic(5))",
        "yyaxis left; plot([0 1.7], [0 5.61]); yyaxis right; bar([1 2], [30 47])",
        "plot(1:3); set(gca, 'XTick', [1 2.5], 'XTickLabel', {'one', 'more'})",
    ] {
        r.eval(&format!(
            "clf; {code}; a = gca; t = sprintf('%.9f ', xlim); u = sprintf('%.9f ', ylim); v = sprintf('%.9f ', xticks); w = sprintf('%.9f ', clim);"
        ));
        assert_eq!(r.errors, "", "{code}");
        let a = r.figures[0].axes[0].clone();
        let said = |n: &str| r.var(n).preview.trim_matches(['\'', '"']).trim().to_owned();
        let (limits, own, log) = match &a.space {
            Some(s) => ([s.limits[0], s.limits[1]], s.ticks[0].clone(), s.log[0]),
            None => (a.limits.map(Option::unwrap), a.ticks[0].clone(), a.log[0]),
        };
        let y = a.right.as_ref().filter(|r| r.active).map_or(limits[1], |r| r.limits);
        assert_eq!((row(&limits[0]), row(&y)), (said("t"), said("u")), "{code}");
        let shown = if own.fixed { own.all.iter().map(|t| t.0).collect() } else { ticks(limits[0], log, 5.0) };
        assert_eq!(row(&shown), said("v"), "{code}");
        if let Some((_, l)) = a.space.as_ref().and_then(|s| s.color_bar.clone()) {
            assert_eq!(row(&l), said("w"), "{code}");
        }
        if code.contains("more") {
            assert_eq!(own.all[1], (2.5, "more".into()));
        }
    }
    r.eval("clf; yyaxis right; plot(1:3); yticks([1 3]); yticklabels({'low', 'high'}); yyaxis left; plot(4:6);");
    let right = r.figures[0].axes[0].right.clone().unwrap();
    assert_eq!((right.ticks.fixed, right.ticks.all), (true, vec![(1.0, "low".into()), (3.0, "high".into())]));
}

#[test]
fn areas_lie_on_each_other() {
    let mut r = Run::new();
    r.eval(
        "subplot(1, 4, 1); a = area(1:3, [3 1 2; 1 2 1]'); set(a(1), 'FaceColor', 'r', 'FaceAlpha', 0.5, 'EdgeColor', 'none'); \
         subplot(1, 4, 2); area(0:2, [1 -1 3], -1); subplot(1, 4, 3); area([0 2], [1 -1]); \
         subplot(1, 4, 4); area(1:5, [1 2 NaN 4 5; 1 1 1 1 1]');",
    );
    assert_eq!(r.errors, "");
    let area = |k: usize, n: usize| match &r.figures[0].axes[k].items[n].shape {
        Shape::Area { parts, alpha, edge } => (parts.clone(), *alpha, *edge),
        s => panic!("{s:?}"),
    };
    let first = |k: usize| r.figures[0].axes[k].items[0].color;
    assert_eq!((area(0, 0).1, area(0, 0).2, first(0)), (0.5, None, [255, 0, 0]));
    assert_eq!((area(0, 1).1, area(0, 1).2), (1.0, Some([0; 3])));
    assert_eq!(area(0, 0).0, [[[1.0, 0.0, 3.0], [2.0, 0.0, 1.0], [3.0, 0.0, 2.0]]]);
    assert_eq!(area(0, 1).0, [[[1.0, 3.0, 4.0], [2.0, 1.0, 3.0], [3.0, 2.0, 3.0]]]);
    assert_eq!(outline(&area(0, 1).0[0]).len(), 7);
    assert_eq!(area(1, 0).0[0][0], [0.0, -1.0, 0.0]);
    assert_eq!(area(2, 0).0, [[[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [2.0, 0.0, -1.0]]]);
    for n in 0..2 {
        assert_eq!(area(3, n).0.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2], "a gap at NaN");
    }
}

#[test]
fn two_sides_stacks_and_errors() {
    let mut r = Run::new();
    r.eval(
        "yyaxis left; plot(1:3, [1 2 3]); ylabel('near'); yyaxis right; bar(1:3, [100 200 300]); ylabel('far'); \
         ylim([0 400]);",
    );
    assert_eq!(r.errors, "");
    let a = &r.figures[0].axes[0];
    let right = a.right.as_ref().unwrap();
    assert_eq!((a.limits[1], a.labels[1].text.as_str()), (Some([1.0, 3.0]), "near"));
    assert_eq!((right.limits, right.label.text.as_str(), right.active), ([0.0, 400.0], "far", true));
    assert_eq!(a.items.iter().map(|i| i.right).collect::<Vec<_>>(), [false, true]);
    assert!(matches!(&a.items[1].shape, Shape::Faces { faces, .. } if faces[2][1][1] == 300.0));
    // The other side is active, and its data changes.
    r.eval("yyaxis left; l = findobj(gca, 'Type', 'line'); set(l, 'YData', [5 6 9]);");
    let a = &r.figures[0].axes[0];
    let right = a.right.as_ref().unwrap();
    assert_eq!((a.limits[1], right.limits, right.active), (Some([5.0, 9.0]), [0.0, 400.0], false));
    r.eval("yyaxis right; set(l, 'YData', [2 4 8]);");
    assert_eq!(r.figures[0].axes[0].limits[1], Some([2.0, 8.0]), "{}", r.errors);

    r.eval("clf; bar([1 2; 3 -4; 5 6], 'stacked'); hold on; errorbar(1:2, [1 2], [0.1 0.2], 'horizontal');");
    assert_eq!(r.errors, "");
    let a = &r.figures[0].axes[0];
    assert!(a.right.is_none());
    let base = |k: usize| if let Shape::Bars { base, .. } = &a.items[k].shape { base.clone() } else { panic!() };
    assert_eq!((base(0), base(1)), (Some(vec![0.0; 3]), Some(vec![1.0, 0.0, 5.0])));
    let Shape::Errors { points, below, above, left, right } = &a.items[2].shape else { panic!() };
    let lines = error_bars(points, [left, right, below, above]);
    assert_eq!(lines, [[[0.9, 1.0], [1.1, 1.0]], [[1.8, 2.0], [2.2, 2.0]]]);
}
