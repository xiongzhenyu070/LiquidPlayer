//! Targeted first-frame font loading (boot step 2).
//!
//! `FontSystem::new()` scans and parses every installed font file, which cost
//! ~4.2s on a cold start. Instead we ask Windows for the system UI font
//! (`SPI_GETNONCLIENTMETRICS` -> `lfMessageFont`), resolve that family to its
//! font file(s) through the registry Fonts table (no hardcoded drive letter
//! or font name), and load only those files into an empty `fontdb::Database`.
//! The full system font library is then scanned on a background thread and
//! merged in incrementally after the first frame, so rare glyphs / emoji /
//! fallback families appear without blocking startup. Any failure along the
//! targeted path falls back to the original synchronous `load_system_fonts()`.

use glyphon::fontdb::{Database, Source};
use glyphon::FontSystem;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

/// Preferred UI families, in order. This only ranks families that are
/// actually present in the loaded database; the targeted first-frame load
/// itself is driven by the OS-reported UI font, not by this list.
const PREFERRED_FAMILIES: [&str; 5] = [
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "PingFang SC",
    "DengXian",
    "SimHei",
];

pub(super) struct FontBoot {
    pub(super) font_system: FontSystem,
    pub(super) family_name: Option<String>,
    /// Receives the full list of system font files once the background scan
    /// finishes. `None` when the synchronous fallback already loaded
    /// everything (or the background thread could not be spawned).
    pub(super) backfill_rx: Option<Receiver<Vec<PathBuf>>>,
    pub(super) ui_face: Option<String>,
}

/// Pick the UI family from whatever is currently in `db`: the OS UI face if
/// it is loaded, else the preferred list, else any loaded family.
pub(super) fn select_family(db: &Database, ui_face: Option<&str>) -> Option<String> {
    let has_family = |want: &str| {
        db.faces().any(|f| {
            f.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(want))
        })
    };
    if let Some(face) = ui_face {
        if has_family(face) {
            // Prefer a preferred CJK family when it is already loaded (the
            // common zh-CN case where the UI font *is* that family), so the
            // first frame matches the post-backfill typography exactly.
            for cand in PREFERRED_FAMILIES {
                if has_family(cand) {
                    return Some(cand.to_string());
                }
            }
            return Some(face.to_string());
        }
    }
    for cand in PREFERRED_FAMILIES {
        if has_family(cand) {
            return Some(cand.to_string());
        }
    }
    db.faces()
        .next()
        .and_then(|f| f.families.first().map(|(name, _)| name.clone()))
}

/// Build the first-frame `FontSystem` and kick off the background full scan.
/// `wake` is called once the background scan result is ready so the app can
/// schedule a redraw to merge it in.
pub(super) fn build_font_system(
    locale: &str,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> FontBoot {
    let mut db = Database::new();
    let mut ui_face: Option<String> = None;
    let mut targeted_ok = false;

    #[cfg(target_os = "windows")]
    {
        ui_face = windows_impl::system_ui_face_name();
        if let Some(face) = ui_face.as_deref() {
            let files = windows_impl::registry_font_files(face);
            log::info!(
                "Font boot: system UI face {face:?}, {} targeted font file(s)",
                files.len()
            );
            for file in &files {
                if let Err(e) = db.load_font_file(file) {
                    log::warn!("Font boot: failed to load {}: {e}", file.display());
                }
            }
            targeted_ok = !db.is_empty();
        }
    }

    if !targeted_ok {
        // Targeted path unavailable (non-Windows, registry miss, unreadable
        // files): keep the original behaviour and load everything now.
        log::warn!("Font boot: targeted load unavailable, falling back to full system scan");
        db.load_system_fonts();
        targeted_ok = false;
    }

    if let Some(face) = ui_face.as_deref() {
        db.set_sans_serif_family(face.to_string());
    }
    let family_name = select_family(&db, ui_face.as_deref());
    log::info!(
        "Font boot: {} face(s) ready for first frame, family {:?}",
        db.len(),
        family_name
    );
    let font_system = FontSystem::new_with_locale_and_db(locale.to_string(), db);

    let backfill_rx = if targeted_ok {
        spawn_backfill_scan(wake)
    } else {
        None
    };

    FontBoot {
        font_system,
        family_name,
        backfill_rx,
        ui_face,
    }
}

fn spawn_backfill_scan(
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Option<Receiver<Vec<PathBuf>>> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let spawned = std::thread::Builder::new()
        .name("font-backfill".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            let mut db = Database::new();
            db.load_system_fonts();
            let mut seen: HashSet<String> = HashSet::new();
            let mut paths: Vec<PathBuf> = Vec::new();
            for face in db.faces() {
                let path = match &face.source {
                    Source::File(p) => Some(p.clone()),
                    Source::SharedFile(p, _) => Some(p.clone()),
                    Source::Binary(_) => None,
                };
                if let Some(p) = path {
                    if seen.insert(normalize_path_key(&p)) {
                        paths.push(p);
                    }
                }
            }
            paths.sort();
            log::info!(
                "Font boot: background scan found {} file(s) / {} face(s) in {:?}",
                paths.len(),
                db.len(),
                started.elapsed()
            );
            // If the app already closed, the receiver is gone and this
            // simply drops the result; the thread then exits on its own.
            let _ = tx.send(paths);
            if let Some(wake) = wake {
                wake();
            }
        });
    match spawned {
        Ok(_) => Some(rx),
        Err(e) => {
            log::warn!("Font boot: could not spawn backfill thread: {e}");
            None
        }
    }
}

pub(super) fn normalize_path_key(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::collections::HashSet;
    use std::path::PathBuf;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    const FONTS_KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";
    const SUBSTITUTES_KEY: &str =
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\FontSubstitutes";
    /// Upper bound on targeted files so a very short family name can never
    /// turn the "targeted" load back into a full scan.
    const MAX_TARGETED_FILES: usize = 24;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    /// The face name Windows itself uses for UI text, with FontSubstitutes
    /// resolved (e.g. a shell alias maps to a real installed family).
    pub(super) fn system_ui_face_name() -> Option<String> {
        let mut metrics = NONCLIENTMETRICSW::default();
        metrics.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                metrics.cbSize,
                Some(&mut metrics as *mut NONCLIENTMETRICSW as *mut core::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if ok.is_err() {
            log::warn!("Font boot: SystemParametersInfoW(SPI_GETNONCLIENTMETRICS) failed");
            return None;
        }
        // lfMessageFont is the font Windows uses for message-box / UI text.
        // A leading '@' denotes the vertical-writing variant of the family.
        let raw = from_wide(&metrics.lfMessageFont.lfFaceName);
        let face = raw.trim().trim_start_matches('@').trim().to_string();
        if face.is_empty() {
            return None;
        }
        Some(resolve_substitute(&face).unwrap_or(face))
    }

    fn resolve_substitute(face: &str) -> Option<String> {
        let value = query_string_value(HKEY_LOCAL_MACHINE, SUBSTITUTES_KEY, face)?;
        // Substitute values may carry a charset suffix: "Family,134".
        let family = value.split(',').next()?.trim().to_string();
        if family.is_empty() || family.eq_ignore_ascii_case(face) {
            None
        } else {
            Some(family)
        }
    }

    fn open_key(hive: HKEY, subkey: &str) -> Option<HKEY> {
        let subkey_w = wide(subkey);
        let mut key = HKEY::default();
        let rc = unsafe {
            RegOpenKeyExW(
                hive,
                PCWSTR(subkey_w.as_ptr()),
                None,
                KEY_READ,
                &mut key,
            )
        };
        if rc == ERROR_SUCCESS {
            Some(key)
        } else {
            None
        }
    }

    fn query_string_value(hive: HKEY, subkey: &str, value_name: &str) -> Option<String> {
        let key = open_key(hive, subkey)?;
        let name_w = wide(value_name);
        let mut ty = REG_VALUE_TYPE(0);
        let mut len: u32 = 0;
        let rc = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut ty),
                None,
                Some(&mut len),
            )
        };
        let mut result = None;
        if rc == ERROR_SUCCESS && len > 0 && (ty == REG_SZ || ty == REG_EXPAND_SZ) {
            let mut buf = vec![0u8; len as usize];
            let rc = unsafe {
                RegQueryValueExW(
                    key,
                    PCWSTR(name_w.as_ptr()),
                    None,
                    Some(&mut ty),
                    Some(buf.as_mut_ptr()),
                    Some(&mut len),
                )
            };
            if rc == ERROR_SUCCESS {
                let units: Vec<u16> = buf[..len as usize]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                result = Some(from_wide(&units));
            }
        }
        unsafe {
            let _ = RegCloseKey(key);
        }
        result
    }

    /// Does a registry Fonts value name belong to `face`'s family?
    /// Value names look like "Family A & Family B Bold (TrueType)".
    fn value_name_matches_family(value_name: &str, face: &str) -> bool {
        let base = value_name
            .trim()
            .trim_end_matches("(TrueType)")
            .trim_end_matches("(OpenType)")
            .trim();
        for alias in base.split('&') {
            let alias = alias.trim();
            if alias.eq_ignore_ascii_case(face) {
                return true;
            }
            // Style variants of the same family: "Face Bold", "Face Light",
            // "Face Bold Italic", ... (at most two trailing style words).
            if alias.len() > face.len()
                && alias[..face.len()].eq_ignore_ascii_case(face)
                && alias.as_bytes()[face.len()] == b' '
            {
                let suffix = alias[face.len() + 1..].trim();
                let words: Vec<&str> = suffix.split_whitespace().collect();
                if !words.is_empty()
                    && words.len() <= 2
                    && words
                        .iter()
                        .all(|w| w.chars().all(|c| c.is_ascii_alphabetic()))
                {
                    return true;
                }
            }
        }
        false
    }

    /// Resolve a family to its font file(s) via the registry Fonts table.
    /// Machine-wide entries store a bare file name relative to the system
    /// Fonts directory (derived from `%SYSTEMROOT%`, never a fixed drive);
    /// per-user entries store a full path.
    pub(super) fn registry_font_files(face: &str) -> Vec<PathBuf> {
        let system_fonts_dir = std::env::var_os("SYSTEMROOT")
            .map(|root| PathBuf::from(root).join("Fonts"));
        let mut seen: HashSet<String> = HashSet::new();
        let mut files: Vec<PathBuf> = Vec::new();

        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            let Some(key) = open_key(hive, FONTS_KEY) else {
                continue;
            };
            let mut index: u32 = 0;
            loop {
                if files.len() >= MAX_TARGETED_FILES {
                    break;
                }
                let mut name_buf = vec![0u16; 512];
                let mut name_len = name_buf.len() as u32;
                let mut ty: u32 = 0;
                let mut data = vec![0u8; 2048];
                let mut data_len = data.len() as u32;
                let rc = unsafe {
                    RegEnumValueW(
                        key,
                        index,
                        Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                        &mut name_len,
                        None,
                        Some(&mut ty),
                        Some(data.as_mut_ptr()),
                        Some(&mut data_len),
                    )
                };
                index += 1;
                if rc != ERROR_SUCCESS {
                    break;
                }
                if ty != REG_SZ.0 && ty != REG_EXPAND_SZ.0 {
                    continue;
                }
                let value_name = from_wide(&name_buf[..name_len as usize]);
                if !value_name_matches_family(&value_name, face) {
                    continue;
                }
                let units: Vec<u16> = data[..data_len as usize]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let raw_path = from_wide(&units);
                let raw_path = raw_path.trim();
                if raw_path.is_empty() {
                    continue;
                }
                let path = {
                    let p = PathBuf::from(raw_path);
                    if p.is_absolute() {
                        p
                    } else if let Some(dir) = &system_fonts_dir {
                        dir.join(p)
                    } else {
                        continue;
                    }
                };
                if seen.insert(super::normalize_path_key(&path)) && path.exists() {
                    files.push(path);
                }
            }
            unsafe {
                let _ = RegCloseKey(key);
            }
        }
        files
    }
}
