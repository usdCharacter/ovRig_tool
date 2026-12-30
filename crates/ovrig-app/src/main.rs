//! `ovrig`: the ovRig executable.
//!
//! Opens a window on the viewport and timeline. `--headless` (or
//! `--frames N`) plays frames without a window and prints what it wired,
//! which is how CI runs it.

use ovrig_app::{write_ppm, App, Options};
use ovrig_render::Image;
use ovrig_tools::remembered::Remembered;
use std::process::ExitCode;

const USAGE: &str = "usage: ovrig [--layer FILE] [--backend null|ovrtx|metal] [--size WxH] [--workspace ID] [--present gpu|d3d12|vulkan|cpu] [--no-vsync] [--window-frames N] [--check-present] [--no-pose-worker] [--script FILE] [--ui-scale N] [--headless] [--frames N] [--save FILE.ppm]";

fn main() -> ExitCode {
    let code = run();
    // What is left is for the libraries to do at exit, and OpenUSD's can wait
    // for ever then. All of the app's own is put away by now.
    #[cfg(feature = "native-scene")]
    {
        let _ = std::io::Write::flush(&mut std::io::stdout());
        ovrig_scene::end_process(code);
    }
    ExitCode::from(code)
}

/// Runs the app and puts it away. Returns the exit code.
fn run() -> u8 {
    let began = std::time::Instant::now();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut headless = !cfg!(feature = "window");
    if let Some(at) = args.iter().position(|a| a == "--headless") {
        headless = true;
        args.remove(at);
    }
    let mut frames = 48;
    if let Some(at) = args.iter().position(|a| a == "--frames") {
        match args.get(at + 1).and_then(|n| n.parse().ok()) {
            Some(n) => {
                frames = n;
                headless = true;
                args.drain(at..at + 2);
            }
            None => {
                eprintln!("ovrig: --frames needs a count\n{USAGE}");
                return 2;
            }
        }
    }
    let mut save = None;
    if let Some(at) = args.iter().position(|a| a == "--save") {
        match args.get(at + 1) {
            Some(path) => {
                save = Some(path.clone());
                headless = true;
                args.drain(at..at + 2);
            }
            None => {
                eprintln!("ovrig: --save needs a file\n{USAGE}");
                return 2;
            }
        }
    }
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("ovrig: {message}\n{USAGE}");
            return 2;
        }
    };
    let app = if headless {
        App::new(&options)
    } else {
        App::start(&options)
    };
    let mut app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("ovrig: {error}");
            return 1;
        }
    };
    if let Some(note) = &app.renderer_note {
        eprintln!("ovrig: {note}");
    }
    // A script begins the same whoever runs it.
    if !headless && options.script.is_none() {
        app.remember(Remembered::user());
    }
    if headless {
        run_headless(app, frames, save.as_deref())
    } else {
        run_window(app, &options, began)
    }
}

fn run_headless(mut app: App, frames: u32, save: Option<&str>) -> u8 {
    if let Err(error) = app.run_headless(frames) {
        eprintln!("ovrig: {error}");
        return 1;
    }
    if let Some(path) = save {
        let mut window = Image::default();
        let written = app
            .present(&mut window)
            .map_err(|error| error.to_string())
            .and_then(|()| write_ppm(&window, path).map_err(|error| error.to_string()));
        if let Err(error) = written {
            eprintln!("ovrig: saving {path}: {error}");
            return 1;
        }
    }
    println!(
        "ovrig: {} renderer, workspace {}, {} frames, generation {:?}, time {}",
        format!("{:?}", app.viewport.renderer().backend()).to_lowercase(),
        app.session.workspace,
        frames,
        app.viewport.renderer().published_generation(),
        app.session.time()
    );
    0
}

#[cfg(feature = "window")]
fn run_window(app: App, options: &Options, began: std::time::Instant) -> u8 {
    match ovrig_app::shell::run(app, options, began) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("ovrig: {error}");
            1
        }
    }
}

#[cfg(not(feature = "window"))]
fn run_window(_app: App, _options: &Options, _began: std::time::Instant) -> u8 {
    unreachable!("without the window feature the binary always runs headless")
}
