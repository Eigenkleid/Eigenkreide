// SPDX-License-Identifier: MPL-2.0
use eframe::egui;
use eigenkreide::{
    App, Remote,
    bench::{self, Bench},
    places::Places,
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

const USAGE: &str = "usage: eigenkreide [options] [folder]
       eigenkreide mcp [workbench or process number]
  -w, --workbench <name>  open a workbench: a name, or a folder with a slash (also --workspace)
  --new                   open a temporary workbench
  --empty                 as --new, in the last folder
  -r <code>               run code at the start
  --notices               write the license notices of other authors
  --no-mcp                do not let MCP clients control the window
  --version               write the version
  -h, --help              write this help";

fn stop(text: &str) -> ! {
    eprintln!("eigenkreide: {text}");
    std::process::exit(1);
}

fn options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Eigenkreide")
            .with_inner_size([1200.0, 800.0])
            .with_icon(eigenkreide::icon())
            .with_app_id("eigenkreide"),
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|b| {
            winit::platform::macos::EventLoopBuilderExtMacOS::with_default_menu(b, false);
        })),
        ..Default::default()
    }
}

fn main() {
    let (mut folder, mut code, mut remote, mut keep, mut new, mut name) = (None, None, true, true, false, None);
    let mut args = std::env::args().skip(1).peekable();
    if args.next_if(|a| a == "mcp").is_some() {
        if let Err(e) = eigenkreide::mcp::serve(args.next().as_deref()) {
            eprintln!("eigenkreide mcp: {e}");
            std::process::exit(1);
        }
        return;
    }
    while let Some(a) = args.next() {
        match a.as_str() {
            "-r" => code = args.next(),
            "--no-mcp" => remote = false,
            "--empty" => keep = false,
            "--new" => new = true,
            "-w" | "--workbench" | "--workspace" if args.peek().is_some() => name = args.next(),
            "--notices" => {
                print!("{}", eigenkreide::about::notices());
                return;
            }
            "--version" => {
                println!("eigenkreide {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            _ if a.starts_with('-') => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
            _ => folder = Some(PathBuf::from(a)),
        }
    }
    let variables = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"];
    if cfg!(target_os = "linux") && variables.iter().all(|v| std::env::var_os(v).is_none_or(|v| v.is_empty())) {
        eprintln!("eigenkreide: there is no display; start it in a desktop session (Wayland or X11)");
        std::process::exit(1);
    }
    for w in kreide_engine::old_variables() {
        eprintln!("eigenkreide: warning: {w}");
    }
    if let Some(f) = kreide_engine::FirstStart::look() {
        match eigenkreide::first::ask(f, options()) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => stop(&format!("the window did not open: {e}")),
        }
    }
    let base = Places::of_user();
    if let Some(Err(e)) = base.as_ref().map(Places::adopt) {
        eprintln!("eigenkreide: the settings of EigenRab2 are not taken: {e}");
    }
    let plain = name.is_none() && !new && keep && folder.is_none() && code.is_none();
    let mut others = Vec::new();
    let mut bench = base.as_ref().map(|b| match &name {
        Some(n) => Bench::parse(b, n).unwrap_or_else(|e| stop(&e)),
        None if new || !keep => Bench::temporary(b),
        None if plain && eigenkreide::Settings::reopens(&b.program().join("settings.json")) => {
            let (first, more) = bench::last(b);
            others = more;
            first
        }
        None => Bench::usual(b),
    });
    let mut state = None;
    if let (Some(b), Some(base)) = (&bench, &base) {
        // A temporary workbench gets only the folder of the default one.
        match kreide_engine::State::open(b.folder().unwrap_or(&base.default), b.folder().is_some()) {
            Ok(s) => state = (!new).then_some(s),
            Err(e) => eprintln!("eigenkreide: the workbench is not kept: {e}"),
        }
    }
    if let (Some(s), Some(b), Some(base)) = (&state, &bench, &base)
        && b.folder().is_some()
        && !s.keeps()
    {
        if let Some(n) = name.as_ref().or(b.name().filter(|n| n != "default").as_ref()) {
            // The other process can still be at its start.
            for _ in 0..30 {
                if b.show() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            stop(&format!("the workbench {n} is open, but its window does not answer"));
        }
        bench = Some(Bench::temporary(base));
    }
    let more: Vec<String> = if remote { vec![] } else { vec!["--no-mcp".into()] };
    for n in others {
        let arguments: Vec<String> = ["--workbench".to_owned(), n].into_iter().chain(more.clone()).collect();
        if let Err(e) = bench::launch(&arguments) {
            eprintln!("eigenkreide: {e}");
        }
    }
    let last = state.as_ref().and_then(|s| s.directory.clone()).filter(|d| d.is_dir());
    // The Finder gives no folder that has a meaning for the user.
    let bundle =
        std::env::current_exe().is_ok_and(|f| f.ancestors().any(|a| a.extension().is_some_and(|e| e == "app")));
    let ask = bundle && folder.is_none() && last.is_none() && code.is_none();
    let folder: PathBuf = folder.or(last).or_else(std::env::home_dir).unwrap_or_else(|| ".".into());
    let exit_code = Arc::default();
    let code_of_app = Arc::clone(&exit_code);
    let done = eframe::run_native(
        "eigenkreide",
        options(),
        Box::new(move |cc| {
            let file = base.as_ref().map(|b| b.program().join("settings.json"));
            let config = kreide_engine::ConfigFile::of_user();
            let settings = eigenkreide::Settings::load(&cc.egui_ctx, file).share(config.clone());
            let ctx = cc.egui_ctx.clone();
            let engine = kreide_engine::Eigenkleid::start_with(&folder, state, config, move || ctx.request_repaint());
            let history = eigenkreide::History::shared(settings.history_size());
            let mut app = App::new(Box::new(engine), history, cc.wgpu_render_state.clone(), settings);
            app.exit_code = code_of_app;
            app.ask_folder = ask;
            app.launch_with = more;
            if let Some(b) = bench {
                app.enter(b);
            }
            if let (Some(p), Some(w)) = (app.place(), cc.winit_window()) {
                p.restore(w);
            }
            let ctx = cc.egui_ctx.clone();
            if let Some(f) = base {
                match Remote::start(&f.program(), remote, move || ctx.request_repaint()) {
                    Ok(r) => app.listen(r),
                    Err(e) => eprintln!("eigenkreide: MCP is not available: {e}"),
                }
            }
            app.announce();
            app.use_native_menus(&cc.egui_ctx);
            if let Some(code) = code {
                app.submit(&code);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = done {
        eprintln!("eigenkreide: the window did not open: {e}");
        std::process::exit(1);
    }
    std::process::exit(exit_code.load(Ordering::Relaxed));
}
