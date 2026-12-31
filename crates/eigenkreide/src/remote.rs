// SPDX-License-Identifier: MPL-2.0
//! The socket of a running program, and the answers to the tool calls of `mcp`.

use crate::{Action, App, Tab, mcp};
use base64::Engine as _;
use eframe::egui::{ColorImage, Context, Rect, ScreenshotCallback, ViewportCommand, ViewportId};
use kreide_engine::{Content, Outcome, size_text};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs,
    io::{self, BufRead, BufReader, Write as _},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

const MAX_TEXT: usize = 100_000;
/// The time between looks at the end of a wait, also while the window is hidden.
const LOOK: Duration = Duration::from_millis(200);

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Call {
    tool: String,
    arguments: Value,
    reply: Sender<Value>,
}

struct Waiting {
    reply: Sender<Value>,
    until: Instant,
    output: String,
}

struct Shot {
    figure: Option<i32>,
    reply: Sender<Value>,
    /// Frames before the picture, so that an opened tab is drawn.
    frames: u32,
}

pub struct Remote {
    calls: Receiver<Call>,
    path: PathBuf,
    tools: bool,
    waiting: Vec<Waiting>,
    shots: Vec<Shot>,
}

impl Remote {
    /// Listens on a socket in the folder, which gets no permissions for other users. Without `tools`, it takes only the
    /// signals of other windows.
    pub fn start(folder: &Path, tools: bool, wake: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
        let path = folder.join(format!("{}.{}", std::process::id(), if tools { mcp::TOOLS } else { mcp::SIGNALS }));
        let _ = fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        let (sender, calls) = channel();
        let wake: Wake = Arc::new(wake);
        std::thread::Builder::new().name("remote".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let (sender, wake) = (sender.clone(), wake.clone());
                std::thread::spawn(move || talk(&stream, &sender, &wake));
            }
        })?;
        Ok(Self { calls, path, tools, waiting: vec![], shots: vec![] })
    }
}
impl Drop for Remote {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Some(f) = self.path.parent() {
            let _ = fs::remove_file(mcp::name_file(f, std::process::id()));
        }
    }
}

fn talk(stream: &UnixStream, calls: &Sender<Call>, wake: &Wake) -> Option<()> {
    let mut out = stream.try_clone().ok()?;
    for line in BufReader::new(stream).lines() {
        let mut request: Value = serde_json::from_str(&line.ok()?).ok()?;
        let (reply, answer) = channel();
        let tool = request["tool"].as_str()?.to_owned();
        calls.send(Call { tool, arguments: request["arguments"].take(), reply }).ok()?;
        wake();
        let result = loop {
            match answer.recv_timeout(LOOK) {
                Ok(v) => break v,
                Err(RecvTimeoutError::Timeout) => wake(),
                Err(RecvTimeoutError::Disconnected) => break mcp::failure("no answer"),
            }
        };
        writeln!(out, "{result}").ok()?;
    }
    Some(())
}

impl App {
    /// Takes tool calls from a socket from now on.
    pub fn listen(&mut self, remote: Remote) {
        self.remote = Some(remote);
    }

    pub(crate) fn remote_output(&mut self, text: &str) {
        for w in self.remote.iter_mut().flat_map(|r| &mut r.waiting) {
            if w.output.len() < MAX_TEXT {
                w.output.push_str(text);
            }
        }
    }
    /// The calls that wait learn that the program needs a line.
    pub(crate) fn remote_reads(&mut self) {
        let Some(question) = self.question_text() else { return };
        for w in self.remote.iter_mut().flat_map(|r| r.waiting.drain(..)) {
            let text = format!("{}\n{question}", short(w.output, ""));
            let _ = w.reply.send(mcp::text(text.trim_start()));
        }
    }
    fn question_text(&self) -> Option<String> {
        let sign = self.state.command.reads()?;
        Some(format!("(The program waits for a line of input. Its prompt: '{sign}'. Use answer or interrupt.)"))
    }
    pub(crate) fn remote_done(&mut self, outcome: Outcome) {
        for w in self.remote.iter_mut().flat_map(|r| r.waiting.drain(..)) {
            let _ = w.reply.send(match outcome {
                Outcome::Ok => mcp::text(&short(w.output, "(no output)")),
                Outcome::Failed => mcp::failure(&short(w.output, "The command failed")),
                Outcome::Interrupted => mcp::failure(&short(w.output + "Interrupted", "")),
            });
        }
    }

    pub(crate) fn serve_remote(&mut self, ctx: &Context) {
        while let Some(call) = self.remote.as_ref().and_then(|r| r.calls.try_recv().ok()) {
            if let Some(answer) = self.tool(ctx, &call) {
                let _ = call.reply.send(answer);
            }
        }
        let Some(r) = &mut self.remote else { return };
        r.waiting.retain_mut(|w| {
            let over = Instant::now() >= w.until;
            if over {
                let text = format!("{}\n(The command still runs.)", short(std::mem::take(&mut w.output), ""));
                let _ = w.reply.send(mcp::text(text.trim_start()));
            }
            !over
        });
    }

    /// The answer, or None when it comes later.
    fn tool(&mut self, ctx: &Context, call: &Call) -> Option<Value> {
        let a = &call.arguments;
        let count = |name: &str, otherwise: u64| a[name].as_u64().unwrap_or(otherwise).max(1) as usize;
        if call.arguments == mcp::SIGNAL {
            self.signal(ctx, &call.tool);
            return Some(mcp::text("ok"));
        }
        if !self.remote.as_ref().is_some_and(|r| r.tools) {
            return Some(mcp::failure("MCP is off in this window."));
        }
        Some(match call.tool.as_str() {
            "evaluate" => {
                let Some(code) = a["code"].as_str().filter(|c| !c.trim().is_empty()) else {
                    return Some(mcp::failure("code is missing"));
                };
                if self.is_running() {
                    return Some(mcp::failure("Another command runs. Use wait or interrupt."));
                }
                self.run(code, crate::Source::Remote);
                self.wait_for(call);
                return None;
            }
            "answer" => {
                let line = a["line"].as_str();
                if line.is_none() && a["end"] != true {
                    return Some(mcp::failure("line is missing"));
                }
                if self.state.command.reads().is_none() {
                    return Some(mcp::failure("No program waits for a line."));
                }
                self.answer_program(line);
                self.wait_for(call);
                return None;
            }
            "wait" if self.state.command.reads().is_some() => mcp::text(&self.question_text()?),
            "wait" if self.is_running() => {
                self.wait_for(call);
                return None;
            }
            "wait" => mcp::text("No command runs."),
            "interrupt" if self.is_running() => {
                self.state.actions.push(Action::Interrupt);
                mcp::text("The stop is requested. Use wait to see the end.")
            }
            "interrupt" => mcp::text("No command runs."),
            "status" => mcp::text(&self.status()),
            "read_variable" => {
                let name = a["name"].as_str().unwrap_or("");
                self.variable(name, count("first", 1), count("count", 100).min(10_000))
            }
            "read_output" => mcp::text(&short(self.state.command.last(count("lines", 50)), "(empty)")),
            "screenshot" => {
                let figure = a["figure"].as_i64().map(|n| n as i32);
                if let Some(n) = figure {
                    let Some(id) = self.figure_id(n) else {
                        return Some(mcp::failure(&format!("There is no figure {n}.")));
                    };
                    if !self.windows.contains(&id) {
                        self.state.actions.push(Action::Open(Tab::Figure(id)));
                    }
                }
                let shot = Shot { figure, reply: call.reply.clone(), frames: 3 };
                self.remote.as_mut()?.shots.push(shot);
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
                ctx.request_repaint_of(ViewportId::ROOT);
                return None;
            }
            other => mcp::failure(&format!("There is no tool {other}.")),
        })
    }

    fn figure_id(&self, number: i32) -> Option<usize> {
        self.state.figures.iter().find(|f| f.number == number).map(|f| f.id)
    }

    fn wait_for(&mut self, call: &Call) {
        let seconds = call.arguments["timeout"].as_f64().unwrap_or(30.0).clamp(0.0, 600.0);
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        if let Some(r) = &mut self.remote {
            r.waiting.push(Waiting { reply: call.reply.clone(), until, output: String::new() });
        }
    }

    fn status(&self) -> String {
        let mut s = match self.state.running {
            Some(t) => format!("A command runs for {:.1} s.\n", t.elapsed().as_secs_f32()),
            None => "Ready for a command.\n".to_owned(),
        };
        s.extend(self.question_text().map(|q| q + "\n"));
        s += "\nVariables:\n";
        for v in &self.state.workspace {
            let _ = writeln!(s, "{}\t{}\t{}\t{}", v.name, size_text(&v.dims), v.class, v.preview);
        }
        s += "\nFigures:\n";
        for f in self.state.figures.iter() {
            let _ = writeln!(s, "{}", crate::figure_title(f));
            for a in &f.axes {
                let items = a.space.as_ref().map_or(a.items.len(), |s| s.meshes.len() + s.paths.len() + s.texts.len());
                let kind = if a.space.is_some() { "3-D or image axes" } else { "axes" };
                let _ = writeln!(s, "  {kind} '{}' with {items} objects", a.title.text);
                if !a.missing.is_empty() {
                    let _ = writeln!(s, "    cannot be drawn yet: {}", a.missing.join(", "));
                }
            }
        }
        short(s, "")
    }

    fn variable(&self, name: &str, first: usize, count: usize) -> Value {
        let Some(v) = self.state.workspace.iter().find(|v| v.name == name) else {
            return mcp::failure(&format!("There is no variable '{name}' in the workbench."));
        };
        let total: usize = v.dims.iter().product();
        let range = first - 1..(first - 1 + count).min(total);
        let body = match &v.content {
            Content::Text(t) => t.clone(),
            Content::Cells(c) => range.filter_map(|k| c.get(k).cloned()).collect::<Vec<_>>().join("\n"),
            Content::Numeric(a) => {
                let value = |k: usize| match a.get(k) {
                    Some((re, im)) if a.is_complex() => format!("{re}{im:+}i"),
                    Some((re, _)) => re.to_string(),
                    None => String::new(),
                };
                range.map(value).collect::<Vec<_>>().join(" ")
            }
        };
        mcp::text(&short(format!("{} {}\n{body}", size_text(&v.dims), v.class), ""))
    }

    /// Asks for the pictures; called at the end of each frame.
    pub(crate) fn take_shots(&mut self, ctx: &Context) {
        let Some(r) = &mut self.remote else { return };
        if r.shots.is_empty() {
            return;
        }
        ctx.request_repaint();
        for shot in &mut r.shots {
            shot.frames -= 1;
        }
        let ready: Vec<Shot> = r.shots.extract_if(.., |s| s.frames == 0).collect();
        let figures = self.state.figures.clone();
        let find = |n: i32| figures.iter().find(|f| f.number == n).map(|f| f.id);
        for shot in ready {
            let id = shot.figure.and_then(find);
            let own = id.filter(|id| self.windows.contains(id));
            let viewport = own.map_or(ViewportId::ROOT, crate::figure_viewport);
            let part = id.and_then(|id| self.state.areas.get(&id).copied());
            let density = ctx.pixels_per_point();
            let done = move |image: Arc<ColorImage>| {
                let _ = shot.reply.send(picture(&image, part, density));
            };
            ctx.send_viewport_cmd_to(viewport, ViewportCommand::Screenshot(ScreenshotCallback::new(done)));
        }
    }
}

fn picture(image: &ColorImage, part: Option<Rect>, density: f32) -> Value {
    let part = part.map(|r| image.region(&r, Some(density)));
    let image = part.as_ref().unwrap_or(image);
    let [w, h] = image.resolution();
    let mut png = io::Cursor::new(Vec::new());
    let done = image::write_buffer_with_format(
        &mut png,
        image.as_raw(),
        w as u32,
        h as u32,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    );
    if let Err(e) = done {
        return mcp::failure(&format!("The picture failed: {e}"));
    }
    let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    json!({"content": [{"type": "image", "data": data, "mimeType": "image/png"}]})
}

fn short(mut s: String, empty: &str) -> String {
    if s.len() > MAX_TEXT {
        let end = (0..=MAX_TEXT).rev().find(|k| s.is_char_boundary(*k)).unwrap_or(0);
        s.truncate(end);
        s += "\n(more text was cut)";
    }
    if s.is_empty() { empty.to_owned() } else { s }
}
