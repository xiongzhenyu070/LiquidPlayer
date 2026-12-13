#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod config;
mod library;
mod ui;
mod window_fx;

use app::LiquidPlayerApp;
use directories::ProjectDirs;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use winit::event_loop::EventLoop;

#[derive(Debug, Clone)]
pub enum UserEvent {
    VideoFrameReady,
    Tick,
    FilesPicked(Vec<PathBuf>),
    FolderPicked(PathBuf),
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

fn parse_cli_args() -> (Option<PathBuf>, Option<u64>, Option<String>, Option<String>) {
    let mut startup_file: Option<PathBuf> = None;
    let mut smoke_ms: Option<u64> = None;
    let mut demo_sweep: Option<String> = None;
    let mut demo_settings: Option<String> = None;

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
        } else if !arg.starts_with("--") && startup_file.is_none() {
            let p = PathBuf::from(&arg);
            if p.exists() {
                startup_file = Some(p);
            }
        }
    }
    (startup_file, smoke_ms, demo_sweep, demo_settings)
}

fn main() {
    init_logging();
    let (startup_file, smoke_ms, demo_sweep, demo_settings) = parse_cli_args();

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            log::error!("Failed to initialize winit EventLoop: {e}");
            return;
        }
    };

    let proxy = event_loop.create_proxy();
    let mut app = LiquidPlayerApp::new(startup_file, smoke_ms, demo_sweep, demo_settings, proxy);
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("EventLoop exited with error: {e}");
    }
}
