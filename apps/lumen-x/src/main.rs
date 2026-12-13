//! Lumen-x lifecycle entry point.
//!
//! On macOS and Windows the default entry point opens the GPUI Kit launcher
//! window. CLI flags still expose the deterministic headless lifecycle used by
//! CI, SSH sessions, and smoke tests.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod gui;

use lumen_app::{
    ActionDispatcher, AppCommand, AppState, DataPaths, I18n, IndexLock, Locale, PanelMode,
    PanelOverlay, instant_hits, load_or_migrate, prepare_index,
};
use lumen_core::{
    IndexBackend, MemoryIndex, ScanOptions, SearchRequest, SearchSession, scan_directory,
};
use lumen_platform::PlatformServices;
use lumen_ui::{
    HeadlessRenderer, LauncherViewModel, Renderer, UiEffect, UiEvent, apply_edit, handle_event,
};
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Default)]
struct Args {
    data_dir: Option<PathBuf>,
    index: Option<PathBuf>,
    query: Option<String>,
    native: bool,
    headless: bool,
    gui_smoke: bool,
    smoke: bool,
    i18n_check: bool,
    help: bool,
    version: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LaunchMode {
    Gui,
    Cli,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lumen-x: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = parse_args(std::env::args().skip(1))?;
    if args.help {
        print_help();
        return Ok(());
    }
    if args.version {
        println!("lumen-x {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.i18n_check {
        let i18n = I18n::load(Locale::En).map_err(|error| error.to_string())?;
        println!(
            "i18n: {} locales, {} keys each",
            lumen_app::LOCALE_CODES.len(),
            i18n.keys().count()
        );
        return Ok(());
    }

    let paths = match args.data_dir.clone() {
        Some(root) => DataPaths::from_root(root),
        None => DataPaths::detect(),
    };
    paths.ensure().map_err(|error| error.to_string())?;
    let loaded = load_or_migrate(&paths).map_err(|error| error.to_string())?;
    if loaded.created {
        eprintln!(
            "settings: created {} ({} migrated snippets, source {:?})",
            paths.settings().display(),
            loaded.report.imported_snippets,
            loaded.report.source
        );
    }
    let prepared = prepare_index(&paths).map_err(|error| error.to_string())?;
    if let Some(backup) = prepared.backup {
        eprintln!("index: one-time backup at {}", backup.display());
    }
    if prepared.legacy_migration_required {
        eprintln!("index: legacy schema will be upgraded in place after the writer lease");
    }

    let locale = Locale::resolve(&loaded.settings.locale);
    let i18n = I18n::load(locale).map_err(|error| error.to_string())?;
    let mut state = AppState::new(loaded.settings.clone(), i18n);
    if loaded.created {
        state.mode = if args.query.is_some() || args.index.is_some() {
            PanelMode::Search
        } else {
            PanelMode::Onboarding
        };
    }

    if launch_mode(&args) == LaunchMode::Gui {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        return gui::run(state, args.index.clone(), args.gui_smoke);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    if args.gui_smoke {
        return Err("--gui-smoke requires macOS or Windows".to_owned());
    }

    let mut services = if args.native {
        PlatformServices::native()
    } else {
        PlatformServices::headless()
    };
    if args.native {
        match services.hotkey.register(&loaded.settings.hotkey) {
            Ok(()) => eprintln!(
                "hotkey: registered {} via {}",
                loaded.settings.hotkey,
                services.hotkey.backend_name()
            ),
            Err(error) => eprintln!("hotkey: {error}"),
        }
    }

    let mut index = MemoryIndex::default();
    if let Some(root) = &args.index {
        let _lock = IndexLock::acquire(paths.index_lock()).map_err(|error| error.to_string())?;
        let (documents, stats) = scan_directory(root, &ScanOptions::default());
        eprintln!(
            "index: visited {}, indexed {}, skipped {}, unreadable {}, bodies {}",
            stats.visited, stats.indexed, stats.skipped, stats.unreadable, stats.bodies
        );
        index.upsert(documents).map_err(|error| error.to_string())?;
    }
    let mut session = SearchSession::new(index);

    if args.smoke {
        return run_smoke(&mut state, &mut session, &mut services);
    }

    if let Some(query) = args.query {
        run_search(&mut state, &mut session, &query)?;
        let view = LauncherViewModel::from_state(&state, system_is_dark());
        println!("{}", HeadlessRenderer::default().render(&view));
        return Ok(());
    }

    if io::stdin().is_terminal() {
        println!(
            "Lumen-x {} — {} mode. Type /help for commands.",
            env!("CARGO_PKG_VERSION"),
            services.summary().hotkey
        );
    }
    repl(&mut state, &mut session, &mut services)
}

fn run_search(
    state: &mut AppState,
    session: &mut SearchSession<MemoryIndex>,
    query: &str,
) -> Result<(), String> {
    let request = SearchRequest::new(query).with_limit(state.settings.max_results);
    let ticket = state.search.begin(request.clone());
    let result = session.search_cancellable(&request, state.search.cancel_token());
    match result {
        Ok(mut hits) => {
            let mut fused = instant_hits(&request.query, &state.settings);
            fused.append(&mut hits);
            fused.truncate(request.limit.min(state.settings.max_results));
            state.search.accept(ticket, Ok(fused));
        }
        Err(error) => {
            eprintln!("search: {error}");
            state.search.accept(ticket, Err(error));
        }
    }
    state.mode = PanelMode::Search;
    state.sync_search_selection();
    Ok(())
}

fn repl(
    state: &mut AppState,
    session: &mut SearchSession<MemoryIndex>,
    services: &mut PlatformServices,
) -> Result<(), String> {
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    loop {
        if services.activate_hotkey() {
            state.push_overlay(PanelOverlay::Error {
                message: "global hotkey activated; launcher wake is delegated to the window owner"
                    .to_owned(),
                recoverable: true,
            });
        }
        let view = LauncherViewModel::from_state(state, system_is_dark());
        println!("{}", HeadlessRenderer::default().render(&view));
        print!("> ");
        io::stdout().flush().map_err(|error| error.to_string())?;
        let Some(line) = lines.next() else {
            return Ok(());
        };
        let line = line.map_err(|error| error.to_string())?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(query) = line.strip_prefix("/search ") {
            run_search(state, session, query)?;
            continue;
        }
        match line {
            "/help" => print_help(),
            "/quit" | "/exit" => return Ok(()),
            "/next" => state.select_next(),
            "/prev" => state.select_previous(),
            "/preview" => state.refresh_preview(),
            "/close" => {
                if !state.close_top_overlay() {
                    state.close_preview();
                }
            }
            "/settings" => state.switch_mode(PanelMode::Settings),
            "/search" => state.switch_mode(PanelMode::Search),
            "/open" => {
                if let Some(hit) = state.selected_hit()
                    && let Some(path) = &hit.path
                {
                    services
                        .file_dialog
                        .open(path)
                        .map_err(|error| error.to_string())?;
                }
            }
            "/copy" => {
                if let Some(hit) = state.selected_hit() {
                    let text = hit
                        .path
                        .as_ref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| hit.display.clone());
                    services
                        .clipboard
                        .write_text(&text)
                        .map_err(|error| error.to_string())?;
                }
            }
            "/error" => state.push_overlay(PanelOverlay::Error {
                message: "sample recoverable error".to_owned(),
                recoverable: true,
            }),
            _ => {
                apply_edit(state, &UiEffect::AppendQuery(line.to_owned()));
                let query = state.search.request().query.clone();
                run_search(state, session, &query)?;
            }
        }
    }
}

fn run_smoke(
    state: &mut AppState,
    session: &mut SearchSession<MemoryIndex>,
    services: &mut PlatformServices,
) -> Result<(), String> {
    let root = std::env::temp_dir().join(format!("lumen-x-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    std::fs::write(root.join("lumen-notes.md"), "lumen launcher design notes")
        .map_err(|error| error.to_string())?;
    std::fs::write(root.join("quarterly-report.txt"), "revenue forecast")
        .map_err(|error| error.to_string())?;
    let (documents, _) = scan_directory(&root, &ScanOptions::default());
    session
        .backend_mut()
        .upsert(documents)
        .map_err(|error| error.to_string())?;

    run_search(state, session, "lumen")?;
    if state.hits().is_empty() {
        return Err("smoke: expected a hit for lumen".to_owned());
    }
    let dispatcher = ActionDispatcher::default();
    let down = UiEvent::Key(lumen_app::KeyChord::parse("down").unwrap());
    assert_eq!(
        handle_event(&down, state, &dispatcher),
        UiEffect::Command(AppCommand::MoveSelectionDown)
    );
    state.select_next();
    state.refresh_preview();
    if state.preview.is_none() {
        return Err("smoke: preview was not produced".to_owned());
    }
    state.push_overlay(PanelOverlay::Permission {
        service: "Accessibility".to_owned(),
        message: "grant access".to_owned(),
    });
    assert_eq!(
        handle_event(&UiEvent::Escape, state, &dispatcher),
        UiEffect::Command(AppCommand::CloseOverlay)
    );
    services
        .clipboard
        .write_text("smoke")
        .map_err(|error| error.to_string())?;
    let view = LauncherViewModel::from_state(state, system_is_dark());
    println!("{}", HeadlessRenderer::default().render(&view));
    let _ = std::fs::remove_dir_all(root);
    println!("SMOKE OK");
    Ok(())
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => {
                parsed.data_dir = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--data-dir requires a path".to_owned())?,
                ));
            }
            "--index" => {
                parsed.index = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--index requires a directory".to_owned())?,
                ));
            }
            "--search" | "-s" => {
                parsed.query = Some(
                    args.next()
                        .ok_or_else(|| "--search requires a query".to_owned())?,
                );
            }
            "--native" => parsed.native = true,
            "--headless" => parsed.headless = true,
            "--gui-smoke" => parsed.gui_smoke = true,
            "--smoke" => parsed.smoke = true,
            "--i18n-check" => parsed.i18n_check = true,
            "--help" | "-h" => parsed.help = true,
            "--version" | "-V" => parsed.version = true,
            other => return Err(format!("unknown argument {other:?}; try --help")),
        }
    }
    Ok(parsed)
}

fn launch_mode(args: &Args) -> LaunchMode {
    launch_mode_for(args, cfg!(any(target_os = "macos", target_os = "windows")))
}

fn launch_mode_for(args: &Args, gui_supported: bool) -> LaunchMode {
    let cli_requested = args.smoke
        || args.query.is_some()
        || args.headless
        || args.help
        || args.version
        || args.i18n_check;
    if gui_supported && !cli_requested {
        LaunchMode::Gui
    } else {
        LaunchMode::Cli
    }
}

fn print_help() {
    println!(
        "Lumen-x {}\n\
         \n\
         USAGE:\n  lumen-x [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           --data-dir <path>   Reuse a specific Lumen data directory\n\
           --index <dir>       Scan a directory into the in-memory index\n\
           -s, --search <q>    Run one search and print the launcher snapshot\n\
           --headless          Force the terminal REPL instead of the GUI\n\
           --gui-smoke         Open the GUI, then exit successfully after a delay\n\
           --native            Try native hotkey/clipboard adapters\n\
           --smoke             Run the scripted end-to-end smoke test\n\
           --i18n-check        Validate all eight locale catalogues\n\
           -h, --help          Print help\n\
           -V, --version       Print version\n\
         \n\
         REPL COMMANDS:\n\
           /search <q>  /next  /prev  /preview  /open  /copy\n\
           /settings  /search  /error  /close  /quit",
        env!("CARGO_PKG_VERSION")
    );
}

fn system_is_dark() -> bool {
    std::env::var("LUMEN_X_THEME")
        .map(|theme| theme.eq_ignore_ascii_case("dark"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Args {
        parse_args(values.iter().map(|value| (*value).to_owned())).unwrap()
    }

    #[test]
    fn gui_is_the_default_only_when_supported_and_no_cli_operation_is_requested() {
        assert_eq!(launch_mode_for(&args(&[]), true), LaunchMode::Gui);
        assert_eq!(launch_mode_for(&args(&[]), false), LaunchMode::Cli);
        for cli in [
            "--headless",
            "--smoke",
            "--i18n-check",
            "--help",
            "--version",
        ] {
            assert_eq!(
                launch_mode_for(&args(&[cli]), true),
                LaunchMode::Cli,
                "{cli}"
            );
        }
        assert_eq!(
            launch_mode_for(&args(&["--search", "lumen"]), true),
            LaunchMode::Cli
        );
        assert_eq!(
            launch_mode_for(&args(&["--gui-smoke"]), true),
            LaunchMode::Gui
        );
        assert_eq!(
            launch_mode_for(&args(&["--gui-smoke"]), false),
            LaunchMode::Cli
        );
    }

    #[test]
    fn parse_args_accepts_headless_and_data_overrides() {
        let parsed = args(&["--headless", "--data-dir", "/tmp/lumen", "--native"]);
        assert!(parsed.headless);
        assert!(parsed.native);
        assert_eq!(parsed.data_dir, Some(PathBuf::from("/tmp/lumen")));
    }
}
