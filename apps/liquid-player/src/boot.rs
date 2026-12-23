//! Boot timing instrumentation (ai/muse/boot-timing): appends wall-clock marks to
//! $LIQUID_BOOT_LOG or %TEMP%\\liquid-boot-timing.log. Diagnostic only.
use std::io::Write;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
fn start() -> Instant { static S: OnceLock<Instant> = OnceLock::new(); *S.get_or_init(Instant::now) }
pub fn mark(label: &str) { write_line(label, None); }
/// Hard single-shot timing marks (t_window_shown / t_first_glass_present /
/// t_ui_ready / t_first_video_present): first call wins, repeats dropped.
pub fn mark_once(label: &str) {
    use std::collections::HashSet;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    // Leak is bounded: only the four fixed timing labels use this.
    let label: &'static str = Box::leak(label.to_owned().into_boxed_str());
    let mut seen = SEEN.lock().unwrap();
    if seen.get_or_insert_with(HashSet::new).insert(label) { write_line(label, None); }
}
pub fn span(label: &str, t: Instant) { write_line(label, Some(t.elapsed().as_secs_f64()*1000.0)); }
fn write_line(label: &str, dur_ms: Option<f64>) {
    let wall = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let elapsed = start().elapsed().as_secs_f64()*1000.0;
    let path = std::env::var("LIQUID_BOOT_LOG").unwrap_or_else(|_| {
        let mut p = std::env::temp_dir(); p.push("liquid-boot-timing.log"); p.to_string_lossy().into_owned()
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "BOOT wall_ms={} elapsed_ms={:.1} dur_ms={} label={}", wall, elapsed,
            dur_ms.map(|d| format!("{:.1}", d)).unwrap_or_else(|| "-".into()), label);
        let _ = f.flush();
    }
}
