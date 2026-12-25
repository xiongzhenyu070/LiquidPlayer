use liquid_glass::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WidgetId {
    TopModeEfficiency,
    TopModeVinyl,
    TopSchemeToggle,
    TopThemeToggle,
    TopBackHome,
    TopOpenFile,
    TopPlaylistToggle,
    TopSettingsToggle,
    WinMinimize,
    WinMaximize,
    WinClose,
    SettingsBackdrop,
    SettingsCardBody,
    SettingsTabGeneral,
    SettingsTabAbout,
    SettingsClose,
    SetToggleScheme,
    SetToggleTheme,
    SetToggleWave,
    SetTogglePreview,
    SetCyclePreviewDur,
    SetToggleResume,
    SetToggleRememberVol,
    SetToggleDefaultHome,
    SetGlassQuality(u8),
    SetGlassOpacityBar,
    SetTogglePassthrough,
    SetToggleExclusive,
    SetToggleHdrPeak,
    SetToggleHdrOutput,
    SetToggleAutoUpdate,
    SettingsUpdateAction,
    HeroOpenVideo,
    HeroOpenFolder,
    VinylPlayCurrent,
    PlayToggle,
    PrevTrack,
    NextTrack,
    SeekBar,
    MuteToggle,
    VolumeBar,
    SpeedCycle,
    AudioTrackCycle,
    SubTrackCycle,
    FullscreenToggle,
    DrawerBackdrop,
    ContextMenuBackdrop,
    ContextMenuRevealExplorer,
    ContextMenuShowDetails,
    MediaInfoBackdrop,
    MediaInfoCardBody,
    MediaInfoClose,
    GridCard(usize),
    VinylCard(usize),
    DrawerItem(usize),
}

impl WidgetId {
    pub fn is_draggable_switch(self) -> bool {
        matches!(
            self,
            WidgetId::TopThemeToggle
                | WidgetId::TopSchemeToggle
                | WidgetId::TopModeEfficiency
                | WidgetId::TopModeVinyl
                | WidgetId::SettingsTabGeneral
                | WidgetId::SettingsTabAbout
                | WidgetId::SetToggleScheme
                | WidgetId::SetToggleTheme
                | WidgetId::SetToggleWave
                | WidgetId::SetTogglePreview
                | WidgetId::SetToggleResume
                | WidgetId::SetToggleRememberVol
                | WidgetId::SetToggleDefaultHome
                | WidgetId::SetTogglePassthrough
                | WidgetId::SetToggleExclusive
                | WidgetId::SetToggleHdrPeak
                | WidgetId::SetToggleHdrOutput
                | WidgetId::SetToggleAutoUpdate
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HitRegion {
    pub id: WidgetId,
    pub rect: Rect,
}


pub fn fmt_time(sec: f64) -> String {
    let total = sec.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn char_display_units(ch: char) -> f32 {
    if ch.is_ascii() {
        if ch.is_ascii_uppercase() || matches!(ch, 'W' | 'M' | '@') {
            1.2
        } else {
            1.0
        }
    } else {
        2.0
    }
}

/// Truncates long titles with middle ellipsis (`head...tail`) based on available pixel width & font size,
/// accounting for CJK vs ASCII character widths so single-line titles never wrap and collide.
pub fn truncate_middle_for_width(text: &str, max_px: f32, font_size: f32) -> String {
    let half_em = (font_size * 0.56).max(4.0);
    let max_units = (max_px / half_em).max(6.0);
    let chars: Vec<char> = text.chars().collect();
    let total_units: f32 = chars.iter().map(|&c| char_display_units(c)).sum();
    if total_units <= max_units {
        return text.to_string();
    }

    let ellipsis_units = 2.4;
    let budget = (max_units - ellipsis_units).max(4.0);
    let head_budget = budget * 0.55;
    let tail_budget = budget * 0.45;

    let mut head = String::new();
    let mut used_head = 0.0;
    let mut head_idx = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        let u = char_display_units(c);
        if used_head + u > head_budget && i > 0 {
            break;
        }
        head.push(c);
        used_head += u;
        head_idx = i + 1;
    }

    let mut tail_rev: Vec<char> = Vec::new();
    let mut used_tail = 0.0;
    for &c in chars[head_idx..].iter().rev() {
        let u = char_display_units(c);
        if used_tail + u > tail_budget && !tail_rev.is_empty() {
            break;
        }
        tail_rev.push(c);
        used_tail += u;
    }
    tail_rev.reverse();
    let tail: String = tail_rev.into_iter().collect();
    format!("{head}...{tail}")
}

#[cfg(test)]
mod tests {
    use super::truncate_middle_for_width;

    #[test]
    fn middle_truncation_respects_cjk_and_ascii_widths() {
        let zh = "这是一个非常非常长的中文视频文件名测试用来验证不会换行打架";
        let t_zh = truncate_middle_for_width(zh, 180.0, 17.0);
        assert!(t_zh.contains("..."), "expected ellipsis in {t_zh}");
        assert!(t_zh.chars().count() < zh.chars().count());

        let en = "This_is_a_very_long_english_video_filename_4k_hdr10_120fps";
        let t_en = truncate_middle_for_width(en, 180.0, 17.0);
        assert!(t_en.contains("..."), "expected ellipsis in {t_en}");
        assert!(t_en.chars().count() > t_zh.chars().count());

        assert_eq!(truncate_middle_for_width("短标题", 200.0, 17.0), "短标题");
    }
}
