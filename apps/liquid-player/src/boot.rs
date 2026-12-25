//! Boot timing instrumentation (ai/muse/boot-timing): appends wall-clock marks to
//! $LIQUID_BOOT_LOG only when explicitly set and non-empty. Diagnostic only.
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
fn start() -> Instant { static S: OnceLock<Instant> = OnceLock::new(); *S.get_or_init(Instant::now) }
fn log_file() -> Option<&'static Mutex<std::fs::File>> {
    static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    FILE.get_or_init(|| {
        let path = std::env::var("LIQUID_BOOT_LOG").ok()?;
        let path = path.trim();
        if path.is_empty() {
            return None;
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
            .map(Mutex::new)
    })
    .as_ref()
}
pub fn mark(label: &str) { write_line(label, None); }
/// Hard single-shot timing marks (t_window_shown / t_first_glass_present /
/// t_ui_ready / t_first_video_present): first call wins, repeats dropped.
pub fn mark_once(label: &str) {
    use std::collections::HashSet;
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    // Leak is bounded: only the four fixed timing labels use this.
    let label: &'static str = Box::leak(label.to_owned().into_boxed_str());
    let mut seen = SEEN.lock().unwrap();
    if seen.get_or_insert_with(HashSet::new).insert(label) { write_line(label, None); }
}
pub fn span(label: &str, t: Instant) { write_line(label, Some(t.elapsed().as_secs_f64()*1000.0)); }
fn write_line(label: &str, dur_ms: Option<f64>) {
    let Some(mu) = log_file() else { return; };
    let wall = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let elapsed = start().elapsed().as_secs_f64()*1000.0;
    if let Ok(mut f) = mu.lock() {
        let _ = writeln!(f, "BOOT wall_ms={} elapsed_ms={:.1} dur_ms={} label={}", wall, elapsed,
            dur_ms.map(|d| format!("{:.1}", d)).unwrap_or_else(|| "-".into()), label);
        let _ = f.flush();
    }
}
