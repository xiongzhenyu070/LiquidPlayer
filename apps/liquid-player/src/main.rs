#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod boot;
mod config;
mod i18n;
mod library;
mod single_instance;
mod ui;
mod updater;
mod window_fx;

use app::LiquidPlayerApp;
use directories::ProjectDirs;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use winit::event_loop::EventLoop;

pub enum UserEvent {
    VideoFrameReady,
    Tick,
    FilesPicked(Vec<PathBuf>),
    FolderPicked(PathBuf),
    /// Boot step 3: libmpv finished initializing on the background thread.
    MpvReady(Box<mpv_bridge::MpvEngine>),
    MpvFailed(String),
    /// White-window step: renderer (all pipeline compilation) finished on
    /// the background thread; mount it and present the first frame before
    /// the hidden window is shown.
    RendererReady(Box<liquid_glass::LiquidRenderer>),
    RendererFailed(String),
    UpdateChecked {
        status: updater::UpdateStatus,
        silent: bool,
    },
}

impl std::fmt::Debug for UserEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UserEvent::VideoFrameReady => write!(f, "VideoFrameReady"),
            UserEvent::Tick => write!(f, "Tick"),
            UserEvent::FilesPicked(files) => f.debug_tuple("FilesPicked").field(files).finish(),
            UserEvent::FolderPicked(folder) => {
                f.debug_tuple("FolderPicked").field(folder).finish()
            }
            UserEvent::MpvReady(_) => write!(f, "MpvReady(..)"),
            UserEvent::MpvFailed(err) => f.debug_tuple("MpvFailed").field(err).finish(),
            UserEvent::RendererReady(_) => write!(f, "RendererReady(..)"),
            UserEvent::RendererFailed(err) => f.debug_tuple("RendererFailed").field(err).finish(),
            UserEvent::UpdateChecked { status, silent } => f
                .debug_struct("UpdateChecked")
                .field("status", status)
                .field("silent", silent)
                .finish(),
        }
    }
}

struct CliArgs {
    startup_files: Vec<PathBuf>,
    smoke_ms: Option<u64>,
    demo_sweep: Option<String>,
    demo_settings: Option<String>,
    demo_preview: Option<usize>,
}

fn init_logging() {
    let log_dir = ProjectDirs::from("com", "LiquidSuite", "LiquidPlayer")
        .map(|p| p.data_local_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("liquid-player.log");

    let mut builder = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("info"),
    );

    if let Ok(file) = OpenOptions::new().create(true).truncate(true).write(true).open(&log_path) {
        let file_mutex = std::sync::Mutex::new(file);
        builder.format(move |_buf, record| {
            let line = format!(
                "[{} {:5} {}] {}\n",
                record.level(),
                record.target(),
                record.line().unwrap_or(0),
                record.args()
            );
            if let Ok(mut f) = file_mutex.lock() {
                let _ = f.write_all(line.as_bytes());
                let _ = f.flush();
            }
            let _ = std::io::stderr().write_all(line.as_bytes());
            Ok(())
        });
    }
    let _ = builder.try_init();
    log::info!("LiquidPlayer starting up (log file: {})", log_path.display());
}

fn parse_cli_args() -> CliArgs {
    let mut startup_files: Vec<PathBuf> = Vec::new();
    let mut smoke_ms: Option<u64> = None;
    let mut demo_sweep: Option<String> = None;
    let mut demo_settings: Option<String> = None;
    let mut demo_preview: Option<usize> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--smoke-test-ms" {
            if let Some(v) = args.next() {
                smoke_ms = v.parse::<u64>().ok();
            }
        } else if arg == "--demo-sweep" {
            if let Some(v) = args.next() {
                demo_sweep = Some(v);
            }
        } else if arg == "--demo-settings" {
            if let Some(v) = args.next() {
                demo_settings = Some(v);
            }
        } else if arg == "--demo-preview" {
            if let Some(v) = args.next() {
                demo_preview = v.parse::<usize>().ok();
            }
        } else if !arg.starts_with("--") {
            let p = PathBuf::from(&arg);
            if p.exists() {
                startup_files.push(p);
            }
        }
    }
    CliArgs {
        startup_files,
        smoke_ms,
        demo_sweep,
        demo_settings,
        demo_preview,
    }
}

fn main() {
    boot::mark("main.enter");
    let _bt=std::time::Instant::now();
    let cli = parse_cli_args();
    boot::span("main.parse_cli",_bt); let _bt=std::time::Instant::now();
    let is_isolated_test = cli.smoke_ms.is_some()
        || cli.demo_sweep.is_some()
        || cli.demo_settings.is_some()
        || cli.demo_preview.is_some();

    let _instance_guard = if is_isolated_test {
        None
    } else {
        let Some(guard) = single_instance::try_acquire_or_forward(&cli.startup_files) else {
            return;
        };
        Some(guard)
    };

    boot::span("main.single_instance",_bt); let _bt=std::time::Instant::now();
    init_logging();
    boot::span("main.init_logging",_bt); let _bt=std::time::Instant::now();
    i18n::init_system_language();

    boot::span("main.i18n",_bt); let _bt=std::time::Instant::now();
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            log::error!("Failed to initialize winit EventLoop: {e}");
            return;
        }
    };

    boot::span("main.event_loop_build",_bt); let _bt=std::time::Instant::now();
    let proxy = event_loop.create_proxy();
    if !is_isolated_test {
        single_instance::spawn_ipc_listener(proxy.clone());
    }

    let mut app = LiquidPlayerApp::new(
        cli.startup_files,
        cli.smoke_ms,
        cli.demo_sweep,
        cli.demo_settings,
        cli.demo_preview,
        proxy,
    );
    boot::span("main.app_new_total",_bt);
    boot::mark("main.run_app_enter");
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("EventLoop exited with error: {e}");
    }
}
