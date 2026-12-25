use directories::ProjectDirs;
use liquid_glass::{ColorScheme, GlassTheme};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: String,
    pub color_scheme: String,
    pub wave_transition: bool,
    pub preview_enabled: bool,
    pub preview_duration_secs: u32,
    pub resume_playback: bool,
    pub remember_volume: bool,
    pub saved_volume: f64,
    pub default_home_style: String,
    pub glass_quality: String,   // "liquid" | "frosted" | "lite"
    pub glass_opacity: f32,      // 0.0 (清透 Clear) ..= 1.0 (柔光磨砂 Tinted)
    pub audio_passthrough: bool, // 杜比全景声/次时代音频源码直通
    pub audio_exclusive: bool,   // WASAPI 独占模式
    pub hdr_compute_peak: bool,  // HDR->SDR 动态峰值亮度计算
    pub hdr_output: bool,        // 实验性真 HDR 显示器直出（不支持时自动回退 SDR）
    pub auto_check_updates: bool,
    pub custom_update_url: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: "native".to_string(),
            color_scheme: "dark".to_string(),
            wave_transition: true,
            preview_enabled: true,
            preview_duration_secs: 10,
            resume_playback: true,
            remember_volume: true,
            saved_volume: 85.0,
            default_home_style: "efficiency".to_string(),
            glass_quality: "liquid".to_string(),
            glass_opacity: 0.22,
            audio_passthrough: false,
            audio_exclusive: false,
            hdr_compute_peak: false,
            hdr_output: false,
            auto_check_updates: true,
            custom_update_url: String::new(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let dir = ProjectDirs::from("com", "LiquidSuite", "LiquidPlayer")
            .map(|p| p.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        dir.join("config.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(txt) => serde_json::from_str(txt.trim_start_matches('\u{feff}')).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        self.save_to(&Self::config_path());
    }

    pub fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &json).is_ok() {
            if fs::rename(&tmp, path).is_err() {
                let _ = fs::remove_file(path);
                if fs::rename(&tmp, path).is_err() {
                    let _ = fs::write(path, &json);
                    let _ = fs::remove_file(&tmp);
                }
            }
        }
    }

    pub fn glass_theme(&self) -> GlassTheme {
        if self.theme == "candy" {
            GlassTheme::Candy
        } else {
            GlassTheme::LiquidNative
        }
    }

    pub fn set_glass_theme(&mut self, t: GlassTheme) {
        self.theme = match t {
            GlassTheme::LiquidNative => "native".to_string(),
            GlassTheme::Candy => "candy".to_string(),
        };
    }

    pub fn scheme(&self) -> ColorScheme {
        if self.color_scheme == "light" {
            ColorScheme::Light
        } else {
            ColorScheme::Dark
        }
    }

    pub fn set_scheme(&mut self, s: ColorScheme) {
        self.color_scheme = match s {
            ColorScheme::Dark => "dark".to_string(),
            ColorScheme::Light => "light".to_string(),
        };
    }

    pub fn cycle_preview_duration(&mut self) -> u32 {
        self.preview_duration_secs = match self.preview_duration_secs {
            5 => 10,
            10 => 15,
            15 => 30,
            _ => 5,
        };
        self.preview_duration_secs
    }

    pub fn glass_clarity(&self) -> f32 {
        match self.glass_quality.as_str() {
            "frosted" => 0.5,
            "lite" => 0.0,
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_partial_defaults() {
        let dir = std::env::temp_dir().join("liquid_player_cfg_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let _ = fs::remove_file(&path);

        let mut cfg = AppConfig::default();
        cfg.theme = "candy".to_string();
        cfg.color_scheme = "light".to_string();
        cfg.wave_transition = false;
        cfg.preview_duration_secs = 15;
        cfg.saved_volume = 62.5;
        cfg.default_home_style = "vinyl".to_string();
        cfg.save_to(&path);

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded, cfg);

        // Partial JSON should preserve provided fields and default missing ones
        fs::write(&path, r#"{"color_scheme":"light","preview_duration_secs":30}"#).unwrap();
        let partial = AppConfig::load_from(&path);
        assert_eq!(partial.color_scheme, "light");
        assert_eq!(partial.preview_duration_secs, 30);
        assert_eq!(partial.theme, "native");
        assert!(partial.wave_transition);
        assert!(partial.resume_playback);
        assert_eq!(partial.glass_quality, "liquid");
        assert!(!partial.audio_passthrough);
        assert!(!partial.audio_exclusive);
        assert!(!partial.hdr_compute_peak);
        assert!(!partial.hdr_output);

        // UTF-8 BOM (e.g. written by Windows PowerShell 5.1 Set-Content -Encoding UTF8)
        fs::write(&path, "\u{feff}{\"theme\":\"candy\",\"color_scheme\":\"light\"}").unwrap();
        let bom_cfg = AppConfig::load_from(&path);
        assert_eq!(bom_cfg.theme, "candy");
        assert_eq!(bom_cfg.color_scheme, "light");

        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir_all(&dir);
    }
}
