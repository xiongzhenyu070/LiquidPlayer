//! Local media library, resume-playback persistence, and background `ffmpeg` cover art
//! + dual theme-color extraction.

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts", "m2ts", "rmvb", "3gp", "mpeg",
    "mpg", "ogv", "asf",
];

// Full audio extension table (ape/dsf/dff verified against bundled libmpv-2.dll decoders/demuxers)
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "aac", "ogg", "oga", "m4a", "opus", "wma", "aiff", "alac", "mka",
    "ape", "dsf", "dff",
];

pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MediaKind {
    #[default]
    Video,
    Audio,
}

pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|v| v.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(false)
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|a| a.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(false)
}

pub fn is_media_file(path: &Path) -> bool {
    is_video_file(path) || is_audio_file(path)
}

pub fn is_subtitle_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            SUBTITLE_EXTENSIONS
                .iter()
                .any(|s| s.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(false)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: u64,
    pub title: String,
    pub subtitle_tag: String,
    pub path: PathBuf,
    pub resume_sec: f64,
    pub duration_sec: f64,
    pub primary_rgb: [f32; 3],
    pub secondary_rgb: [f32; 3],
    pub thumb_path: Option<PathBuf>,
    #[serde(default)]
    pub kind: MediaKind,
}

impl MediaItem {
    pub fn progress_ratio(&self) -> f32 {
        if self.duration_sec > 1.0 {
            (self.resume_sec / self.duration_sec).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

pub struct ThumbReady {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub primary_rgb: [f32; 3],
    pub secondary_rgb: [f32; 3],
    pub thumb_path: Option<PathBuf>,
}

struct ThumbJob {
    id: u64,
    kind: MediaKind,
    video_path: PathBuf,
    existing_thumb: Option<PathBuf>,
    seek_sec: f32,
}

pub struct MediaLibrary {
    pub items: Vec<MediaItem>,
    db_file: PathBuf,
    job_tx: Sender<ThumbJob>,
    pub ready_rx: Receiver<ThumbReady>,
    pub pending_thumbs: Arc<AtomicUsize>,
}

impl MediaLibrary {
    pub fn load_or_init(wake_cb: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        let data_dir = ProjectDirs::from("com", "LiquidSuite", "LiquidPlayer")
            .map(|p| p.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let thumbs_dir = data_dir.join("thumbs");
        let _ = fs::create_dir_all(&thumbs_dir);
        let db_file = data_dir.join("library.json");

        let (job_tx, job_rx) = mpsc::channel::<ThumbJob>();
        let (ready_tx, ready_rx) = mpsc::channel::<ThumbReady>();
        let pending_thumbs = Arc::new(AtomicUsize::new(0));
        let worker_pending = Arc::clone(&pending_thumbs);
        let worker_thumbs_dir = thumbs_dir.clone();

        thread::Builder::new()
            .name("liquid-thumb-worker".to_string())
            .spawn(move || {
                Self::thumb_worker_loop(
                    job_rx,
                    ready_tx,
                    worker_thumbs_dir,
                    worker_pending,
                    wake_cb,
                );
            })
            .ok();

        let mut items: Vec<MediaItem> = fs::read_to_string(&db_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        // Remove stale entries whose files were deleted & infer kind for legacy entries
        items.retain(|it| it.path.exists());
        for it in &mut items {
            if is_audio_file(&it.path) {
                it.kind = MediaKind::Audio;
            }
        }

        let mut lib = Self {
            items,
            db_file,
            job_tx,
            ready_rx,
            pending_thumbs,
        };

        lib.seed_initial_items_if_needed();

        // Queue thumbnail loading/extraction for all items
        let snapshot: Vec<(u64, MediaKind, PathBuf, Option<PathBuf>, usize)> = lib
            .items
            .iter()
            .enumerate()
            .map(|(idx, it)| (it.id, it.kind, it.path.clone(), it.thumb_path.clone(), idx))
            .collect();
        for (id, kind, path, existing_thumb, idx) in snapshot {
            let seek_sec = 1.2 + (idx % 4) as f32 * 1.5;
            lib.enqueue_thumb(ThumbJob {
                id,
                kind,
                video_path: path,
                existing_thumb,
                seek_sec,
            });
        }

        lib
    }

    fn enqueue_thumb(&self, job: ThumbJob) {
        self.pending_thumbs.fetch_add(1, Ordering::Relaxed);
        if self.job_tx.send(job).is_err() {
            self.pending_thumbs.fetch_sub(1, Ordering::Relaxed);
        }
    }

    pub fn pending_thumb_count(&self) -> usize {
        self.pending_thumbs.load(Ordering::Relaxed)
    }

    pub fn add_or_touch_path(&mut self, path: &Path) -> usize {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        // Strip Windows `\\?\` prefix for cleaner display & libmpv compatibility
        let clean_path = strip_unc_prefix(&canonical);

        if let Some(idx) = self.items.iter().position(|it| it.path == clean_path) {
            return idx;
        }

        let id = hash_path(&clean_path, 0);
        let kind = if is_audio_file(&clean_path) {
            MediaKind::Audio
        } else {
            MediaKind::Video
        };
        let title = clean_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::i18n::tr("未命名媒体", "Untitled Media").to_string());
        let ext_tag = clean_path
            .extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .unwrap_or_else(|| {
                if kind == MediaKind::Audio {
                    "AUDIO".to_string()
                } else {
                    "VIDEO".to_string()
                }
            });

        let palettes: [([f32; 3], [f32; 3]); 5] = [
            ([0.24, 0.62, 0.96], [0.54, 0.28, 0.92]),
            ([0.92, 0.34, 0.60], [0.26, 0.72, 0.95]),
            ([0.16, 0.78, 0.64], [0.18, 0.44, 0.88]),
            ([0.95, 0.58, 0.24], [0.76, 0.24, 0.58]),
            ([0.48, 0.40, 0.96], [0.14, 0.82, 0.86]),
        ];
        let (p_col, s_col) = palettes[(id as usize) % palettes.len()];

        let item = MediaItem {
            id,
            title,
            subtitle_tag: if kind == MediaKind::Audio {
                format!("{ext_tag} · {}", crate::i18n::tr("本地音频", "Local Audio"))
            } else {
                format!("{ext_tag} · {}", crate::i18n::tr("本地媒体", "Local Video"))
            },
            path: clean_path.clone(),
            resume_sec: 0.0,
            duration_sec: 0.0,
            primary_rgb: p_col,
            secondary_rgb: s_col,
            thumb_path: None,
            kind,
        };

        self.items.insert(0, item);
        self.enqueue_thumb(ThumbJob {
            id,
            kind,
            video_path: clean_path,
            existing_thumb: None,
            seek_sec: 1.5,
        });
        self.save();
        0
    }

    pub fn add_folder_shallow(&mut self, dir: &Path) -> Option<usize> {
        let Ok(entries) = fs::read_dir(dir) else {
            return None;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_file() && is_media_file(p))
            .collect();
        files.sort();

        let mut first_idx = None;
        for f in files.into_iter().take(40) {
            let idx = self.add_or_touch_path(&f);
            if first_idx.is_none() {
                first_idx = Some(idx);
            }
        }
        first_idx
    }

    pub fn update_progress(&mut self, path: &Path, pos_sec: f64, dur_sec: f64) {
        let clean = strip_unc_prefix(&fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()));
        if let Some(it) = self
            .items
            .iter_mut()
            .find(|it| it.path == clean || it.path == path)
        {
            if dur_sec > 0.5 {
                it.duration_sec = dur_sec;
            }
            // Reset resume point if user finished >= 96% of the video
            if dur_sec > 5.0 && pos_sec >= dur_sec * 0.96 {
                it.resume_sec = 0.0;
            } else if pos_sec >= 0.5 {
                it.resume_sec = pos_sec;
            }
        }
    }

    pub fn apply_thumb_ready(&mut self, ready: &ThumbReady) {
        if let Some(it) = self.items.iter_mut().find(|x| x.id == ready.id) {
            it.primary_rgb = ready.primary_rgb;
            it.secondary_rgb = ready.secondary_rgb;
            if ready.thumb_path.is_some() {
                it.thumb_path = ready.thumb_path.clone();
            }
        }
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.items) {
            let _ = fs::write(&self.db_file, json);
        }
    }

    fn seed_initial_items_if_needed(&mut self) {
        if !self.items.is_empty() {
            return;
        }

        // 1. Shallow scan top-level system Videos directory (max 12 files, never recursive!)
        if let Some(user_dirs) = UserDirs::new() {
            if let Some(vid_dir) = user_dirs.video_dir() {
                if let Ok(rd) = fs::read_dir(vid_dir) {
                    let mut found: Vec<PathBuf> = rd
                        .filter_map(|e| e.ok().map(|x| x.path()))
                        .filter(|p| p.is_file() && is_media_file(p))
                        .collect();
                    found.sort();
                    for p in found.into_iter().take(12) {
                        self.add_or_touch_path(&p);
                    }
                }
            }
        }

        // 2. Include built-in 1080p60 Aurora showcase video so CoverFlow & refraction work out-of-the-box
        if let Some(demo_path) = locate_demo_video() {
            if self.items.is_empty() {
                // Seed 4 curated showcase chapters with distinct ambient palettes for instant CoverFlow testing
                let chapters = if crate::i18n::is_en() {
                    [
                        (
                            1u64,
                            "Aurora Glass · 1080p60 Refraction Demo",
                            "1080p60 · Real-time optical refraction",
                            [0.18, 0.68, 0.98],
                            [0.58, 0.24, 0.94],
                        ),
                        (
                            2u64,
                            "Nebula Violet · Edge Blur Showcase",
                            "1080p60 · Resize to explore ambient glow",
                            [0.92, 0.30, 0.62],
                            [0.42, 0.22, 0.88],
                        ),
                        (
                            3u64,
                            "Deep Emerald · RK4 Spring Physics",
                            "1080p60 · Scroll or arrow keys to spin",
                            [0.12, 0.80, 0.64],
                            [0.14, 0.44, 0.86],
                        ),
                        (
                            4u64,
                            "Amber Gold · Adaptive Frosted Glass",
                            "1080p60 · Drop any local media to play",
                            [0.95, 0.56, 0.20],
                            [0.72, 0.22, 0.48],
                        ),
                    ]
                } else {
                    [
                        (
                            1u64,
                            "极光琉璃 · 1080P 60Hz 折射样片",
                            "1080P60 · 实时液态折射演示",
                            [0.18, 0.68, 0.98],
                            [0.58, 0.24, 0.94],
                        ),
                        (
                            2u64,
                            "星云紫霞 · 边缘高斯微模糊测试",
                            "1080P60 · 缩放窗口体验留白氛围",
                            [0.92, 0.30, 0.62],
                            [0.42, 0.22, 0.88],
                        ),
                        (
                            3u64,
                            "翡翠深海 · RK4 弹簧阻尼动效",
                            "1080P60 · 滚轮或方向键 Q 弹切碟",
                            [0.12, 0.80, 0.64],
                            [0.14, 0.44, 0.86],
                        ),
                        (
                            4u64,
                            "琥珀流金 · 全局底层取色毛玻璃",
                            "1080P60 · 拖入任意本地电影即播",
                            [0.95, 0.56, 0.20],
                            [0.72, 0.22, 0.48],
                        ),
                    ]
                };
                for (salt, title, tag, p_rgb, s_rgb) in chapters {
                    self.items.push(MediaItem {
                        id: hash_path(&demo_path, salt),
                        title: title.to_string(),
                        subtitle_tag: tag.to_string(),
                        path: demo_path.clone(),
                        resume_sec: 0.0,
                        duration_sec: 8.0,
                        primary_rgb: p_rgb,
                        secondary_rgb: s_rgb,
                        thumb_path: None,
                        kind: MediaKind::Video,
                    });
                }
            } else {
                self.add_or_touch_path(&demo_path);
            }
            self.save();
        }
    }

    fn thumb_worker_loop(
        job_rx: Receiver<ThumbJob>,
        ready_tx: Sender<ThumbReady>,
        thumbs_dir: PathBuf,
        pending_thumbs: Arc<AtomicUsize>,
        wake_cb: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        while let Ok(job) = job_rx.recv() {
            let dest = thumbs_dir.join(format!("cover_{:016x}.jpg", job.id));
            let existing = job.existing_thumb.filter(|p| {
                p.exists() && fs::metadata(p).map(|m| m.len() > 128).unwrap_or(false)
            });

            let out_jpg = if let Some(p) = existing {
                Some(p)
            } else if dest.exists()
                && fs::metadata(&dest).map(|m| m.len() > 128).unwrap_or(false)
            {
                Some(dest)
            } else {
                let tmp = thumbs_dir.join(format!("cover_{:016x}.tmp.jpg", job.id));
                let _ = fs::remove_file(&tmp);
                let ok = match job.kind {
                    MediaKind::Audio => {
                        let mut cmd = Command::new("ffmpeg");
                        cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
                            .arg(&job.video_path)
                            .args([
                                "-an", "-vcodec", "mjpeg", "-frames:v", "1", "-vf", "scale=512:-2",
                                "-q:v", "3", "-y",
                            ])
                            .arg(&tmp);
                        run_ffmpeg_with_timeout(cmd, Duration::from_secs(5))
                    }
                    MediaKind::Video => {
                        let seek_arg = format!("{:.2}", job.seek_sec);
                        let mut cmd1 = Command::new("ffmpeg");
                        cmd1.args(["-hide_banner", "-loglevel", "error", "-ss", &seek_arg, "-i"])
                            .arg(&job.video_path)
                            .args(["-frames:v", "1", "-vf", "scale=512:-2", "-q:v", "3", "-y"])
                            .arg(&tmp);
                        let first_ok = run_ffmpeg_with_timeout(cmd1, Duration::from_secs(5))
                            && fs::metadata(&tmp).map(|m| m.len() > 128).unwrap_or(false);
                        if first_ok {
                            true
                        } else {
                            let _ = fs::remove_file(&tmp);
                            let mut cmd2 = Command::new("ffmpeg");
                            cmd2.args(["-hide_banner", "-loglevel", "error", "-i"])
                                .arg(&job.video_path)
                                .args(["-frames:v", "1", "-vf", "scale=512:-2", "-q:v", "3", "-y"])
                                .arg(&tmp);
                            run_ffmpeg_with_timeout(cmd2, Duration::from_secs(5))
                        }
                    }
                };

                let valid = ok && fs::metadata(&tmp).map(|m| m.len() > 128).unwrap_or(false);
                if valid && fs::rename(&tmp, &dest).is_ok() {
                    Some(dest)
                } else {
                    let _ = fs::remove_file(&tmp);
                    None
                }
            };

            if let Some(jpg_path) = out_jpg {
                if let Ok(img) = image::open(&jpg_path) {
                    let rgba_img = img.to_rgba8();
                    let (w, h) = rgba_img.dimensions();
                    let raw = rgba_img.into_raw();
                    let (primary_rgb, secondary_rgb) = extract_cover_palette(&raw, w, h);
                    if ready_tx
                        .send(ThumbReady {
                            id: job.id,
                            width: w,
                            height: h,
                            rgba: raw,
                            primary_rgb,
                            secondary_rgb,
                            thumb_path: Some(jpg_path),
                        })
                        .is_ok()
                    {
                        if let Some(ref w) = wake_cb {
                            w();
                        }
                    }
                }
            }
            pending_thumbs.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

fn run_ffmpeg_with_timeout(mut cmd: Command, timeout: Duration) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return false,
        }
    }
}

fn extract_cover_palette(rgba: &[u8], w: u32, h: u32) -> ([f32; 3], [f32; 3]) {
    if w == 0 || h == 0 || rgba.len() < 4 {
        return ([0.24, 0.58, 0.95], [0.52, 0.28, 0.88]);
    }
    let mut upper = [0.0_f32; 3];
    let mut lower = [0.0_f32; 3];
    let mut u_cnt = 0.0_f32;
    let mut l_cnt = 0.0_f32;

    let step_x = (w / 16).max(1);
    let step_y = (h / 16).max(1);

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let idx = ((y * w + x) * 4) as usize;
            let r = rgba[idx] as f32 / 255.0;
            let g = rgba[idx + 1] as f32 / 255.0;
            let b = rgba[idx + 2] as f32 / 255.0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat_weight = 0.35 + (max_c - min_c) * 1.65;

            if y < h / 2 {
                upper[0] += r * sat_weight;
                upper[1] += g * sat_weight;
                upper[2] += b * sat_weight;
                u_cnt += sat_weight;
            } else {
                lower[0] += r * sat_weight;
                lower[1] += g * sat_weight;
                lower[2] += b * sat_weight;
                l_cnt += sat_weight;
            }
            x += step_x;
        }
        y += step_y;
    }

    let boost = |mut c: [f32; 3], denom: f32| -> [f32; 3] {
        if denom > 0.001 {
            c[0] /= denom;
            c[1] /= denom;
            c[2] /= denom;
        }
        let gray = c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
        for ch in &mut c {
            *ch = (gray + (*ch - gray) * 1.45).clamp(0.14, 0.95);
        }
        c
    };

    (boost(upper, u_cnt), boost(lower, l_cnt))
}

fn locate_demo_video() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join("demo_aurora.mp4"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("demo_aurora.mp4"));
            if let Some(root) = dir.parent().and_then(Path::parent) {
                candidates.push(root.join("assets").join("demo_aurora.mp4"));
            }
        }
    }
    candidates
        .into_iter()
        .find(|p| p.exists())
        .map(|p| strip_unc_prefix(&fs::canonicalize(&p).unwrap_or(p)))
}

fn strip_unc_prefix(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        p.to_path_buf()
    }
}

fn hash_path(p: &Path, salt: u64) -> u64 {
    let mut h = DefaultHasher::new();
    p.to_string_lossy().hash(&mut h);
    salt.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_and_video_extensions_unified() {
        for ext in ["mp3", "FLAC", "wav", "aac", "ogg", "m4a", "opus", "wma", "aiff", "alac", "mka", "ape", "dsf", "dff"] {
            let p = PathBuf::from(format!("track.{ext}"));
            assert!(is_audio_file(&p), "expected audio: {ext}");
            assert!(is_media_file(&p), "expected media: {ext}");
        }
        assert!(is_video_file(Path::new("clip.mp4")));
        assert!(is_media_file(Path::new("clip.mkv")));
        assert!(!is_media_file(Path::new("notes.txt")));
    }

    #[test]
    fn legacy_media_item_without_kind_defaults_to_video() {
        let legacy_json = r#"{
            "id": 42,
            "title": "legacy",
            "subtitle_tag": "MP4",
            "path": "C:/Videos/test.mp4",
            "resume_sec": 12.5,
            "duration_sec": 120.0,
            "primary_rgb": [0.2, 0.5, 0.8],
            "secondary_rgb": [0.1, 0.3, 0.6],
            "thumb_path": null
        }"#;
        let item: MediaItem = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(item.kind, MediaKind::Video);
        assert_eq!(item.title, "legacy");
    }
}
