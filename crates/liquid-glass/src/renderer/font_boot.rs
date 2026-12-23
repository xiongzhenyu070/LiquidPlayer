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
//! targeted path never falls back to a synchronous full scan unless the
//! operator explicitly asks for it (`LIQUID_FONT_FULL_SCAN=blocking`, kept
//! only as an A/B timing baseline). By default the full library scan is
//! deferred until after the first video frame (or a long Home idle) and
//! then runs on a below-normal-priority thread, so it cannot compete with
//! pipeline compilation, the first glass frame, or mpv startup.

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

/// When (if ever) the full system font library is enumerated.
/// `LIQUID_FONT_FULL_SCAN=deferred|immediate|blocking|off`; default
/// `deferred` (no full scan on the startup path at all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FontScanMode {
    /// Targeted UI font only at boot; full scan after first video frame.
    Deferred,
    /// Old behaviour: background full scan spawned during renderer init.
    Immediate,
    /// Synchronous full scan during renderer init (A/B baseline only).
    Blocking,
    /// Targeted UI font only, never enumerate the full library.
    Off,
}

impl FontScanMode {
    pub(super) fn from_env() -> Self {
        match std::env::var("LIQUID_FONT_FULL_SCAN") {
            Ok(v) => Self::parse(&v),
            Err(_) => Self::Deferred,
        }
    }
    pub(super) fn parse(v: &str) -> Self {
        match v.trim().to_ascii_lowercase().as_str() {
            "immediate" | "background" => Self::Immediate,
            "blocking" | "sync" | "full" => Self::Blocking,
            "off" | "none" | "never" => Self::Off,
            _ => Self::Deferred,
        }
    }
}

pub(super) struct FontBoot {
    pub(super) font_system: FontSystem,
    pub(super) family_name: Option<String>,
    /// Receives the full list of system font files once the background scan
    /// finishes. `None` in deferred mode until the renderer starts the
    /// scan after the first video frame.
    pub(super) backfill_rx: Option<Receiver<Vec<PathBuf>>>,
    /// True when a deferred full scan still has to be started.
    pub(super) backfill_deferred: bool,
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
    let mode = FontScanMode::from_env();
    crate::boot::mark(&format!("renderer.font_scan_mode_{mode:?}").to_lowercase());
    let mut db = Database::new();
    let mut ui_face: Option<String> = None;

    if mode == FontScanMode::Blocking {
        // A/B baseline only: this is the ~seconds cold cost the targeted
        // path exists to avoid. Never the default.
        let started = std::time::Instant::now();
        log::warn!("Font boot: LIQUID_FONT_FULL_SCAN=blocking, synchronous full scan");
        db.load_system_fonts();
        crate::boot::span("renderer.font_full_scan_blocking", started);
    } else {
        #[cfg(target_os = "windows")]
        {
            ui_face = windows_impl::system_ui_face_name();
            // Minimal default UI font: DirectWrite resolves the OS UI
            // family to its file(s) through the shared system font cache
            // (no enumeration of the library by us); the registry Fonts
            // table is the fallback, then preferred CJK families.
            let mut candidates: Vec<String> = Vec::new();
            if let Some(face) = &ui_face {
                candidates.push(face.clone());
            }
            for cand in PREFERRED_FAMILIES {
                if !candidates.iter().any(|c| c.eq_ignore_ascii_case(cand)) {
                    candidates.push(cand.to_string());
                }
            }
            for face in &candidates {
                let started = std::time::Instant::now();
                let (files, resolver) = match windows_impl::directwrite_font_files(face) {
                    files if !files.is_empty() => (files, "directwrite"),
                    _ => (windows_impl::registry_font_files(face), "registry"),
                };
                if files.is_empty() {
                    continue;
                }
                let mut loaded = 0usize;
                for file in &files {
                    match db.load_font_file(file) {
                        Ok(()) => loaded += 1,
                        Err(e) => {
                            log::warn!("Font boot: failed to load {}: {e}", file.display())
                        }
                    }
                }
                crate::boot::span(
                    &format!("renderer.font_targeted_{resolver}"),
                    started,
                );
                log::info!(
                    "Font boot: {resolver} resolved {face:?} to {} file(s), {loaded} loaded in {:?}",
                    files.len(),
                    started.elapsed()
                );
                if !db.is_empty() {
                    break;
                }
            }
        }
        if db.is_empty() {
            // No synchronous full scan here: the deferred background scan
            // (after first video / Home idle) fills the library in, and
            // first-frame glass does not wait on font enumeration.
            log::error!(
                "Font boot: targeted UI font load found nothing; text waits for deferred backfill"
            );
        }
    }

    if let Some(face) = ui_face.as_deref() {
        db.set_sans_serif_family(face.to_string());
    }
    let family_name = select_family(&db, ui_face.as_deref());
    log::info!(
        "Font boot: mode={mode:?} {} face(s) ready for first frame, family {:?}",
        db.len(),
        family_name
    );
    let font_system = FontSystem::new_with_locale_and_db(locale.to_string(), db);

    let (backfill_rx, backfill_deferred) = match mode {
        FontScanMode::Immediate => (spawn_backfill_scan(wake), false),
        FontScanMode::Deferred => (None, true),
        FontScanMode::Blocking | FontScanMode::Off => (None, false),
    };

    FontBoot {
        font_system,
        family_name,
        backfill_rx,
        backfill_deferred,
        ui_face,
    }
}
pub(super) fn spawn_backfill_scan(
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Option<Receiver<Vec<PathBuf>>> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let spawned = std::thread::Builder::new()
        .name("font-backfill".into())
        .spawn(move || {
            // Below-normal priority: enumeration must yield to video
            // decode/render even though it starts after the first frame.
            #[cfg(target_os = "windows")]
            unsafe {
                use windows::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
                };
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            crate::boot::mark("renderer.font_backfill_scan_start");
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
            crate::boot::span("renderer.font_backfill_scan", started);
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
    /// Minimal DirectWrite resolution of one family to its font file(s):
    /// shared factory -> system collection (OS font cache, `checkForUpdates
    /// = false`) -> FindFamilyName -> first matching font for a few UI
    /// weights -> font face files -> local loader file paths. This never
    /// enumerates the library ourselves; only the named family's files
    /// (usually one .ttc) are returned for fontdb to load.
    pub(super) fn directwrite_font_files(face: &str) -> Vec<PathBuf> {
        use windows::core::Interface;
        use windows::Win32::Graphics::DirectWrite::{
            DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
            IDWriteLocalFontFileLoader, DWRITE_FACTORY_TYPE_SHARED,
            DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
        };
        let mut files: Vec<PathBuf> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        unsafe {
            let factory: IDWriteFactory =
                match DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) {
                    Ok(f) => f,
                    Err(e) => {
                        log::warn!("Font boot: DWriteCreateFactory failed: {e}");
                        return files;
                    }
                };
            let mut collection: Option<IDWriteFontCollection> = None;
            if let Err(e) = factory.GetSystemFontCollection(&mut collection, false) {
                log::warn!("Font boot: GetSystemFontCollection failed: {e}");
                return files;
            }
            let Some(collection) = collection else {
                return files;
            };
            let face_w = wide(face);
            let mut index: u32 = 0;
            let mut exists = windows::core::BOOL(0);
            if collection
                .FindFamilyName(
                    windows::core::PCWSTR(face_w.as_ptr()),
                    &mut index,
                    &mut exists,
                )
                .is_err()
                || !exists.as_bool()
            {
                return files;
            }
            let Ok(family) = collection.GetFontFamily(index) else {
                return files;
            };
            let weights: [DWRITE_FONT_WEIGHT; 4] = [
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_WEIGHT_LIGHT,
            ];
            for weight in weights {
                let Ok(font) = family.GetFirstMatchingFont(
                    weight,
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                ) else {
                    continue;
                };
                let Ok(font_face) = font.CreateFontFace() else {
                    continue;
                };
                let mut count: u32 = 0;
                if font_face.GetFiles(&mut count, None).is_err() || count == 0 {
                    continue;
                }
                let mut font_files: Vec<Option<windows::Win32::Graphics::DirectWrite::IDWriteFontFile>> =
                    vec![None; count as usize];
                if font_face
                    .GetFiles(&mut count, Some(font_files.as_mut_ptr()))
                    .is_err()
                {
                    continue;
                }
                for font_file in font_files.into_iter().flatten() {
                    let mut key: *mut core::ffi::c_void = std::ptr::null_mut();
                    let mut key_size: u32 = 0;
                    if font_file
                        .GetReferenceKey(&mut key, &mut key_size)
                        .is_err()
                    {
                        continue;
                    }
                    let Ok(loader) = font_file.GetLoader() else {
                        continue;
                    };
                    let Ok(local) = loader.cast::<IDWriteLocalFontFileLoader>() else {
                        continue;
                    };
                    let Ok(len) = local.GetFilePathLengthFromKey(key, key_size) else {
                        continue;
                    };
                    let mut buf = vec![0u16; len as usize + 1];
                    if local.GetFilePathFromKey(key, key_size, &mut buf).is_err() {
                        continue;
                    }
                    let path = PathBuf::from(from_wide(&buf));
                    if path.exists()
                        && seen.insert(super::normalize_path_key(&path))
                    {
                        files.push(path);
                    }
                }
            }
        }
        files
    }
}

#[cfg(test)]
mod font_scan_mode_tests {
    use super::FontScanMode;

    #[test]
    fn scan_mode_defaults_to_deferred() {
        assert_eq!(FontScanMode::parse(""), FontScanMode::Deferred);
        assert_eq!(FontScanMode::parse("deferred"), FontScanMode::Deferred);
        assert_eq!(FontScanMode::parse("bogus"), FontScanMode::Deferred);
        assert_eq!(FontScanMode::parse(" BLOCKING "), FontScanMode::Blocking);
        assert_eq!(FontScanMode::parse("immediate"), FontScanMode::Immediate);
        assert_eq!(FontScanMode::parse("off"), FontScanMode::Off);
    }
}
