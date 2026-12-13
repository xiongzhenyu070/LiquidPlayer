//! Declarative immediate-retained hybrid UI builder for LiquidPlayer:
//! - Global top Liquid Glass capsule bar with `[效率视图 | 唱片氛围]` spring switch
//! - Mode A: High-efficiency responsive media grid with smooth wheel scrolling
//! - Mode B: QQ-Music inspired horizontal 3D CoverFlow vinyl stage with emerging spinning disc
//! - Mode C: Playback view with floating refracting Liquid Glass control capsule & slide-over playlist drawer

use crate::config::AppConfig;
use crate::library::{MediaItem, MediaKind};
use liquid_glass::{
    compute_aspect_fit, ColorScheme, CoverCard, GlassPanel, GlassTheme, IconId, Rect, Spring,
    SpringColor, SpringConfig, TextLabel, UiLayer,
};
use mpv_bridge::PlaybackState;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Home,
    Playing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeStyle {
    Efficiency,
    VinylFlow,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WidgetId {
    TopModeEfficiency,
    TopModeVinyl,
    TopSchemeToggle,
    TopThemeToggle,
    TopBackHome,
    TopOpenFile,
    TopOpenFolder,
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
    HeroOpenVideo,
    HeroOpenFolder,
    VinylPlayCurrent,
    VinylPrev,
    VinylNext,
    PlayToggle,
    PrevTrack,
    NextTrack,
    SeekBar,
    MuteToggle,
    VolumeBar,
    SpeedCycle,
    AudioTrackCycle,
    SubTrackCycle,
    DrawerToggle,
    FullscreenToggle,
    GridCard(usize),
    VinylCard(usize),
    DrawerItem(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct HitRegion {
    pub id: WidgetId,
    pub rect: Rect,
}

pub struct UiAnimator {
    pub page: AppPage,
    pub home_style: HomeStyle,
    pub theme: GlassTheme,
    pub theme_morph: Spring,      // 0.0 = LiquidNative, 1.0 = Candy
    pub color_scheme: ColorScheme,
    pub scheme_morph: Spring,     // 0.0 = Dark, 1.0 = Light
    pub mode_switch: Spring,      // 0.0 = Efficiency, 1.0 = VinylFlow
    pub chrome_reveal: Spring,    // 1.0 = visible, 0.0 = auto-hidden during fullscreen/playback
    pub drawer_open: bool,
    pub drawer_reveal: Spring,    // 0.0 = closed, 1.0 = open
    pub settings_open: bool,
    pub settings_reveal: Spring,  // 0.0 = closed, 1.0 = open
    pub settings_tab: usize,      // 0 = General, 1 = About
    pub settings_tab_morph: Spring,
    pub vinyl_spin_vel: Spring,   // Angular velocity (rad/s) for spring spin-up/spin-down
    pub vinyl_spin_angle: f32,    // Accumulated turntable rotation angle (rad)
    pub audio_cover_morph: Spring,// 0.0 -> 1.0 cover transition on track switch
    pub carousel_pos: Spring,     // Continuous selected album index in 3D VinylFlow
    pub selected_idx: usize,
    pub grid_scroll: Spring,
    pub grid_max_scroll: f32,
    pub ambient_primary: SpringColor,
    pub ambient_secondary: SpringColor,
    pub toast_text: String,
    pub toast_timer: f32,
    pub toast_reveal: Spring,
    hover_springs: HashMap<WidgetId, Spring>,
    press_springs: HashMap<WidgetId, Spring>,
    pub active_pressed: Option<WidgetId>,
    pub dragging_seek: bool,
    pub dragging_volume: bool,
    pub dragging_carousel: bool,
    pub carousel_drag_last_x: f32,
    pub carousel_drag_moved: f32,
    pub seek_preview_ratio: f32,
}

impl UiAnimator {
    pub fn new() -> Self {
        Self {
            page: AppPage::Home,
            home_style: HomeStyle::Efficiency,
            theme: GlassTheme::LiquidNative,
            theme_morph: Spring::new(0.0, SpringConfig::BOUNCY),
            color_scheme: ColorScheme::Dark,
            scheme_morph: Spring::new(0.0, SpringConfig::BOUNCY),
            mode_switch: Spring::new(0.0, SpringConfig::BOUNCY),
            chrome_reveal: Spring::new(1.0, SpringConfig::FLUID),
            drawer_open: false,
            drawer_reveal: Spring::new(0.0, SpringConfig::FLUID),
            settings_open: false,
            settings_reveal: Spring::new(0.0, SpringConfig::BOUNCY),
            settings_tab: 0,
            settings_tab_morph: Spring::new(0.0, SpringConfig::BOUNCY),
            vinyl_spin_vel: Spring::new(0.0, SpringConfig { stiffness: 26.0, damping: 9.5 }),
            vinyl_spin_angle: 0.0,
            audio_cover_morph: Spring::new(1.0, SpringConfig::FLUID),
            carousel_pos: Spring::new(0.0, SpringConfig::CAROUSEL),
            selected_idx: 0,
            grid_scroll: Spring::new(0.0, SpringConfig::FLUID),
            grid_max_scroll: 0.0,
            ambient_primary: SpringColor::new([0.20, 0.58, 0.96], SpringConfig::AMBIENT),
            ambient_secondary: SpringColor::new([0.52, 0.26, 0.90], SpringConfig::AMBIENT),
            toast_text: String::new(),
            toast_timer: 0.0,
            toast_reveal: Spring::new(0.0, SpringConfig::BOUNCY),
            hover_springs: HashMap::new(),
            press_springs: HashMap::new(),
            active_pressed: None,
            dragging_seek: false,
            dragging_volume: false,
            dragging_carousel: false,
            carousel_drag_last_x: 0.0,
            carousel_drag_moved: 0.0,
            seek_preview_ratio: 0.0,
        }
    }

    pub fn set_home_style(&mut self, style: HomeStyle) {
        self.home_style = style;
        match style {
            HomeStyle::Efficiency => self.mode_switch.set_target(0.0),
            HomeStyle::VinylFlow => self.mode_switch.set_target(1.0),
        }
    }

    pub fn toggle_home_style(&mut self) {
        let next = match self.home_style {
            HomeStyle::Efficiency => HomeStyle::VinylFlow,
            HomeStyle::VinylFlow => HomeStyle::Efficiency,
        };
        self.set_home_style(next);
    }

    pub fn set_settings_open(&mut self, open: bool) {
        self.settings_open = open;
        self.settings_reveal.set_target(if open { 1.0 } else { 0.0 });
        self.settings_reveal.impulse(if open { 2.0 } else { -1.6 });
    }

    pub fn set_settings_tab(&mut self, tab: usize) {
        self.settings_tab = tab.min(1);
        self.settings_tab_morph.set_target(self.settings_tab as f32);
        self.settings_tab_morph.impulse(if self.settings_tab == 1 { 2.2 } else { -2.2 });
    }

    pub fn toggle_theme(&mut self) -> GlassTheme {
        self.theme = match self.theme {
            GlassTheme::LiquidNative => GlassTheme::Candy,
            GlassTheme::Candy => GlassTheme::LiquidNative,
        };
        self.theme_morph.set_target(match self.theme {
            GlassTheme::LiquidNative => 0.0,
            GlassTheme::Candy => 1.0,
        });
        self.theme_morph.impulse(2.4);
        self.theme
    }

    pub fn toggle_color_scheme(&mut self) -> ColorScheme {
        self.color_scheme = match self.color_scheme {
            ColorScheme::Dark => ColorScheme::Light,
            ColorScheme::Light => ColorScheme::Dark,
        };
        self.scheme_morph.set_target(match self.color_scheme {
            ColorScheme::Dark => 0.0,
            ColorScheme::Light => 1.0,
        });
        self.scheme_morph.impulse(2.4);
        self.color_scheme
    }

    pub fn select_carousel(&mut self, idx: usize, count: usize) {
        if count == 0 {
            self.selected_idx = 0;
            self.carousel_pos.set_target(0.0);
            return;
        }
        let clamped = idx.min(count - 1);
        self.selected_idx = clamped;
        self.carousel_pos.set_target(clamped as f32);
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast_text = msg.into();
        self.toast_timer = 1.75;
        self.toast_reveal.set_target(1.0);
        self.toast_reveal.impulse(2.2);
    }

    pub fn pulse_press(&mut self, id: WidgetId) {
        let sp = self
            .press_springs
            .entry(id)
            .or_insert_with(|| Spring::new(0.0, SpringConfig::BOUNCY));
        sp.set_target(0.0);
        sp.value = 0.85;
        sp.impulse(-3.5);
    }

    pub fn step(
        &mut self,
        dt: f32,
        hovered_id: Option<WidgetId>,
        items: &[MediaItem],
        live_video_colors: Option<([f32; 3], [f32; 3])>,
    ) -> bool {
        let mut animating = false;

        if !self.mode_switch.is_settled(1e-3) {
            self.mode_switch.step(dt);
            animating = true;
        }
        if !self.scheme_morph.is_settled(1e-3) {
            self.scheme_morph.step(dt);
            animating = true;
        }
        if !self.theme_morph.is_settled(1e-3) {
            self.theme_morph.step(dt);
            animating = true;
        }
        if !self.chrome_reveal.is_settled(1e-3) {
            self.chrome_reveal.step(dt);
            animating = true;
        }
        if !self.drawer_reveal.is_settled(1e-3) {
            self.drawer_reveal.step(dt);
            animating = true;
        }
        if !self.settings_reveal.is_settled(1e-3) {
            self.settings_reveal.step(dt);
            animating = true;
        }
        if !self.settings_tab_morph.is_settled(1e-3) {
            self.settings_tab_morph.step(dt);
            animating = true;
        }
        if !self.vinyl_spin_vel.is_settled(1e-3) {
            self.vinyl_spin_vel.step(dt);
            animating = true;
        }
        if self.vinyl_spin_vel.value.abs() > 0.005 {
            self.vinyl_spin_angle =
                (self.vinyl_spin_angle + self.vinyl_spin_vel.value.max(0.0) * dt)
                    % std::f32::consts::TAU;
            animating = true;
        }
        if !self.audio_cover_morph.is_settled(1e-3) {
            self.audio_cover_morph.step(dt);
            animating = true;
        }
        if !self.carousel_pos.is_settled(1e-3) {
            self.carousel_pos.step(dt);
            animating = true;
        }
        if !self.grid_scroll.is_settled(1e-2) {
            self.grid_scroll.step(dt);
            animating = true;
        }

        if self.toast_timer > 0.0 {
            self.toast_timer = (self.toast_timer - dt).max(0.0);
            if self.toast_timer <= 0.0 {
                self.toast_reveal.set_target(0.0);
            }
            animating = true;
        }
        if !self.toast_reveal.is_settled(1e-3) {
            self.toast_reveal.step(dt);
            animating = true;
        }

        // Drive target ambient theme palette from live video frame or active CoverFlow disc
        if self.page == AppPage::Playing {
            if let Some((p, s)) = live_video_colors {
                self.ambient_primary.set_target(p);
                self.ambient_secondary.set_target(s);
            }
        } else if !items.is_empty() {
            let active = self.selected_idx.min(items.len() - 1);
            self.ambient_primary.set_target(items[active].primary_rgb);
            self.ambient_secondary
                .set_target(items[active].secondary_rgb);
        }

        if !self.ambient_primary.is_settled(2e-3) || !self.ambient_secondary.is_settled(2e-3) {
            self.ambient_primary.step(dt);
            self.ambient_secondary.step(dt);
            animating = true;
        }

        // Step hover & press springs
        if let Some(hid) = hovered_id {
            self.hover_springs
                .entry(hid)
                .or_insert_with(|| Spring::new(0.0, SpringConfig::BOUNCY));
        }
        for (&id, sp) in self.hover_springs.iter_mut() {
            let target = if Some(id) == hovered_id { 1.0 } else { 0.0 };
            sp.set_target(target);
            if !sp.is_settled(1e-3) {
                sp.step(dt);
                animating = true;
            }
        }

        if let Some(pid) = self.active_pressed {
            self.press_springs
                .entry(pid)
                .or_insert_with(|| Spring::new(0.0, SpringConfig::BOUNCY));
        }
        for (&id, sp) in self.press_springs.iter_mut() {
            let target = if Some(id) == self.active_pressed {
                1.0
            } else {
                0.0
            };
            sp.set_target(target);
            if !sp.is_settled(1e-3) {
                sp.step(dt);
                animating = true;
            }
        }

        animating
    }

    fn hover_val(&self, id: WidgetId) -> f32 {
        self.hover_springs
            .get(&id)
            .map(|s| s.value.clamp(0.0, 1.25))
            .unwrap_or(0.0)
    }

    fn press_val(&self, id: WidgetId) -> f32 {
        self.press_springs
            .get(&id)
            .map(|s| s.value.clamp(-0.2, 1.2))
            .unwrap_or(0.0)
    }
}

struct ThemePalette {
    top_bar: [f32; 4],
    surface: [f32; 4],
    accent_pill: [f32; 4],
    accent_glow: f32,
    button: [f32; 4],
    slider_track: [f32; 4],
    switch_track: [f32; 4],
    hud_toast: [f32; 4],
    hud_glow: f32,
    text_primary: [u8; 3],
    text_secondary: [u8; 3],
    text_on_accent: [u8; 3],
    badge_tint: [f32; 4],
    badge_text: [u8; 3],
    is_native: bool,
    is_light: bool,
}

fn theme_palette(theme: GlassTheme, scheme: ColorScheme) -> ThemePalette {
    match (theme, scheme) {
        (GlassTheme::LiquidNative, ColorScheme::Dark) => ThemePalette {
            top_bar: [0.08, 0.10, 0.14, 0.18],
            surface: [0.06, 0.08, 0.12, 0.14],
            accent_pill: [1.0, 1.0, 1.0, 0.22],
            accent_glow: 0.12,
            button: [1.0, 1.0, 1.0, 0.06],
            slider_track: [1.0, 1.0, 1.0, 0.14],
            switch_track: [0.04, 0.05, 0.07, 0.22],
            hud_toast: [1.0, 1.0, 1.0, 0.06],
            hud_glow: 0.14,
            text_primary: [246, 250, 255],
            text_secondary: [184, 202, 226],
            text_on_accent: [255, 255, 255],
            badge_tint: [0.92, 0.96, 1.0, 0.14],
            badge_text: [236, 242, 252],
            is_native: true,
            is_light: false,
        },
        (GlassTheme::LiquidNative, ColorScheme::Light) => ThemePalette {
            top_bar: [1.0, 1.0, 1.0, 0.34],
            surface: [1.0, 1.0, 1.0, 0.38],
            accent_pill: [0.16, 0.50, 0.96, 0.26],
            accent_glow: 0.10,
            button: [1.0, 1.0, 1.0, 0.42],
            slider_track: [0.12, 0.18, 0.28, 0.18],
            switch_track: [0.82, 0.86, 0.92, 0.46],
            hud_toast: [1.0, 1.0, 1.0, 0.52],
            hud_glow: 0.12,
            text_primary: [24, 30, 42],
            text_secondary: [86, 98, 118],
            text_on_accent: [20, 44, 92],
            badge_tint: [0.94, 0.97, 1.0, 0.48],
            badge_text: [32, 46, 70],
            is_native: true,
            is_light: true,
        },
        (GlassTheme::Candy, ColorScheme::Dark) => ThemePalette {
            top_bar: [0.14, 0.17, 0.24, 0.22],
            surface: [0.12, 0.15, 0.22, 0.20],
            accent_pill: [0.34, 0.68, 1.0, 0.34],
            accent_glow: 0.55,
            button: [0.24, 0.28, 0.38, 0.16],
            slider_track: [0.22, 0.26, 0.36, 0.28],
            switch_track: [0.06, 0.08, 0.13, 0.36],
            hud_toast: [0.22, 0.52, 0.92, 0.30],
            hud_glow: 0.45,
            text_primary: [246, 250, 255],
            text_secondary: [188, 206, 232],
            text_on_accent: [255, 255, 255],
            badge_tint: [0.24, 0.62, 0.98, 0.24],
            badge_text: [185, 228, 255],
            is_native: false,
            is_light: false,
        },
        (GlassTheme::Candy, ColorScheme::Light) => ThemePalette {
            top_bar: [0.90, 0.94, 1.0, 0.44],
            surface: [0.92, 0.95, 1.0, 0.46],
            accent_pill: [0.32, 0.62, 1.0, 0.34],
            accent_glow: 0.35,
            button: [0.94, 0.96, 1.0, 0.48],
            slider_track: [0.36, 0.46, 0.66, 0.22],
            switch_track: [0.78, 0.85, 0.96, 0.46],
            hud_toast: [0.82, 0.90, 1.0, 0.56],
            hud_glow: 0.32,
            text_primary: [24, 34, 54],
            text_secondary: [78, 96, 128],
            text_on_accent: [255, 255, 255],
            badge_tint: [0.76, 0.88, 1.0, 0.48],
            badge_text: [28, 66, 122],
            is_native: false,
            is_light: true,
        },
    }
}

pub struct BuiltUi {
    pub video_rect: Rect,
    pub video_corner_radius: f32,
    pub content_clip_y: u32,
    pub cards: Vec<CoverCard>,
    pub panels: Vec<GlassPanel>,
    pub labels: Vec<TextLabel>,
    pub hits: Vec<HitRegion>,
    pub top_drag_bar: Rect,
}

pub fn build_ui_frame(
    win_w: f32,
    win_h: f32,
    dpi: f32,
    is_fullscreen: bool,
    anim: &mut UiAnimator,
    cfg: &AppConfig,
    items: &[MediaItem],
    playback: &PlaybackState,
    active_play_idx: Option<usize>,
    preview_video_idx: Option<usize>,
) -> BuiltUi {
    let s = dpi.clamp(1.0, 2.5);
    let mut cards = Vec::with_capacity(24);
    let mut panels = Vec::with_capacity(96);
    let mut labels = Vec::with_capacity(64);
    let mut hits = Vec::with_capacity(64);

    let chrome_t = if anim.page == AppPage::Playing {
        anim.chrome_reveal.value.clamp(0.0, 1.15)
    } else {
        1.0
    };
    let chrome_alpha = chrome_t.clamp(0.0, 1.0);

    // Compute exact aspect-ratio-preserving video viewport
    let full_rect = Rect::new(0.0, 0.0, win_w, win_h);
    let video_container = if is_fullscreen {
        full_rect
    } else {
        // Leave subtle breathing room or fill window while preserving exact video aspect ratio
        full_rect
    };
    let video_rect = compute_aspect_fit(
        video_container,
        playback.video_w.max(16),
        playback.video_h.max(9),
    );
    let video_corner_radius = if is_fullscreen
        || (video_rect.w >= win_w - 2.0 && video_rect.h >= win_h - 2.0)
    {
        0.0
    } else {
        10.0 * s
    };

    let active_item = active_play_idx.and_then(|i| items.get(i));
    let is_audio_only = anim.page == AppPage::Playing
        && (active_item.map(|it| it.kind == MediaKind::Audio).unwrap_or(false)
            || (!playback.has_video && playback.duration > 0.1));

    // =========================================================================
    // 1. HOME VIEWS OR AUDIO VINYL STAGE
    // =========================================================================
    if anim.page == AppPage::Home {
        let vinyl_mix = anim.mode_switch.value.clamp(0.0, 1.0);
        let eff_alpha = (1.0 - vinyl_mix * 1.25).clamp(0.0, 1.0);
        let vinyl_alpha = ((vinyl_mix - 0.15) * 1.18).clamp(0.0, 1.0);

        if eff_alpha > 0.01 {
            build_efficiency_home(
                win_w,
                win_h,
                s,
                eff_alpha,
                anim,
                items,
                preview_video_idx,
                &mut cards,
                &mut panels,
                &mut labels,
                &mut hits,
            );
        }

        if vinyl_alpha > 0.01 {
            build_vinyl_coverflow(
                win_w,
                win_h,
                s,
                vinyl_alpha,
                anim,
                items,
                preview_video_idx,
                &mut cards,
                &mut panels,
                &mut labels,
                &mut hits,
            );
        }
    } else if is_audio_only {
        if let Some(item) = active_item {
            build_audio_vinyl_stage(win_w, win_h, s, anim, item, &mut cards);
        }
    }

    // =========================================================================
    // 2. PLAYBACK BOTTOM FLOATING LIQUID GLASS CAPSULE
    // =========================================================================
    if anim.page == AppPage::Playing && chrome_alpha > 0.01 {
        build_playback_controls(
            win_w,
            win_h,
            s,
            chrome_t,
            chrome_alpha,
            is_audio_only,
            anim,
            playback,
            &mut panels,
            &mut labels,
            &mut hits,
        );
    }

    // =========================================================================
    // 3. SLIDE-OVER LIQUID GLASS PLAYLIST DRAWER
    // =========================================================================
    let drawer_t = anim.drawer_reveal.value.clamp(0.0, 1.12);
    if drawer_t > 0.01 {
        build_playlist_drawer(
            win_w,
            win_h,
            s,
            drawer_t,
            anim,
            items,
            active_play_idx,
            &mut panels,
            &mut labels,
            &mut hits,
        );
    }

    // =========================================================================
    // 3.5. SETTINGS MODAL DIMMED BACKDROP (below TopBar so TopBar stays crisp)
    // =========================================================================
    let settings_t = anim.settings_reveal.value.clamp(0.0, 1.15);
    if settings_t > 0.01 {
        build_settings_backdrop(win_w, win_h, settings_t, anim, &mut panels, &mut hits);
    }

    // =========================================================================
    // 4. GLOBAL TOP LIQUID GLASS NAVIGATION BAR
    // =========================================================================
    let top_y_offset = (1.0 - chrome_t) * (-68.0 * s);
    let top_margin_x = 18.0 * s;
    let top_bar_rect = Rect::new(
        top_margin_x,
        14.0 * s + top_y_offset,
        (win_w - top_margin_x * 2.0).max(320.0),
        50.0 * s,
    );

    if chrome_alpha > 0.01 {
        let pal = theme_palette(anim.theme, anim.color_scheme);
        let tp = pal.text_primary;
        let ts = pal.text_secondary;
        let mut bar_panel = GlassPanel::capsule(top_bar_rect, 25.0 * s);
        bar_panel.layer = UiLayer::Overlay;
        bar_panel.opacity = chrome_alpha;
        bar_panel.blur_mix = 0.92;
        bar_panel.ior_strength = if pal.is_native { 1.15 } else { 1.05 };
        bar_panel.tint_rgba = pal.top_bar;
        panels.push(bar_panel);

        // Left section: Brand badge or Back-to-Library button
        if anim.page == AppPage::Home {
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: "LiquidPlayer".to_string(),
                x: top_bar_rect.x + 20.0 * s,
                y: top_bar_rect.y + 13.0 * s,
                max_w: 160.0 * s,
                max_h: 28.0 * s,
                font_size: 16.5 * s,
                line_height: 22.0 * s,
                color: [tp[0], tp[1], tp[2], (255.0 * chrome_alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: None,
            });

            // Subtle refresh rate badge pill
            let badge_rect = Rect::new(
                top_bar_rect.x + 132.0 * s,
                top_bar_rect.y + 13.0 * s,
                96.0 * s,
                24.0 * s,
            );
            let mut badge = GlassPanel::capsule(badge_rect, 12.0 * s);
            badge.layer = UiLayer::Overlay;
            badge.opacity = chrome_alpha * 0.9;
            badge.shadow = 0.2;
            badge.tint_rgba = pal.badge_tint;
            panels.push(badge);
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: "液态玻璃 · 120Hz".to_string(),
                x: badge_rect.x,
                y: badge_rect.y + 4.0 * s,
                max_w: badge_rect.w,
                max_h: badge_rect.h,
                font_size: 11.0 * s,
                line_height: 15.0 * s,
                color: [pal.badge_text[0], pal.badge_text[1], pal.badge_text[2], (245.0 * chrome_alpha) as u8],
                bold: true,
                centered: true,
                clip_bounds: None,
            });
        } else {
            // Back to library capsule button
            let back_rect = Rect::new(
                top_bar_rect.x + 10.0 * s,
                top_bar_rect.y + 7.0 * s,
                96.0 * s,
                36.0 * s,
            );
            let hv = anim.hover_val(WidgetId::TopBackHome);
            let pv = anim.press_val(WidgetId::TopBackHome);
            let mut back_btn = GlassPanel::capsule(back_rect, 18.0 * s);
            back_btn.layer = UiLayer::Overlay;
            back_btn.opacity = chrome_alpha;
            back_btn.hover = hv;
            back_btn.press = pv;
            back_btn.shadow = 0.35;
            back_btn.tint_rgba = pal.button;
            panels.push(back_btn);

            let mut back_icon = GlassPanel::capsule(
                Rect::new(back_rect.x + 8.0 * s, back_rect.y + 6.0 * s, 24.0 * s, 24.0 * s),
                12.0 * s,
            );
            back_icon.layer = UiLayer::Overlay;
            back_icon.opacity = chrome_alpha;
            back_icon.tint_rgba = [0.0, 0.0, 0.0, 0.0];
            back_icon.ior_strength = 0.0;
            back_icon.shadow = 0.0;
            back_icon.icon = IconId::Back;
            back_icon.icon_scale = 0.48;
            panels.push(back_icon);

            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: "片库".to_string(),
                x: back_rect.x + 34.0 * s,
                y: back_rect.y + 8.0 * s,
                max_w: 56.0 * s,
                max_h: 22.0 * s,
                font_size: 13.5 * s,
                line_height: 19.0 * s,
                color: [tp[0], tp[1], tp[2], (255.0 * chrome_alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: None,
            });
            hits.push(HitRegion {
                id: WidgetId::TopBackHome,
                rect: back_rect,
            });

            // Active media title + live hardware/HDR/Dolby Vision badge
            let title_str = if playback.media_title.is_empty() {
                "正在播放"
            } else {
                playback.media_title.as_str()
            };
            let badge_str = if is_audio_only {
                active_item
                    .and_then(|it| it.path.extension())
                    .map(|e| format!("音频 · {}", e.to_string_lossy().to_uppercase()))
                    .unwrap_or_else(|| "纯音频".to_string())
            } else {
                playback.tech_badge()
            };
            let badge_w = if badge_str.is_empty() {
                0.0
            } else {
                ((badge_str.chars().count() as f32) * 7.2 + 24.0).clamp(110.0, 290.0) * s
            };
            let right_controls_reserve = 382.0 * s + badge_w;
            let max_title_w = (top_bar_rect.w - right_controls_reserve - 120.0 * s).max(80.0 * s);
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: title_str.to_string(),
                x: back_rect.x + back_rect.w + 14.0 * s,
                y: top_bar_rect.y + 14.0 * s,
                max_w: max_title_w,
                max_h: 24.0 * s,
                font_size: 14.5 * s,
                line_height: 20.0 * s,
                color: [tp[0], tp[1], tp[2], (245.0 * chrome_alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: Some([
                    (back_rect.x + back_rect.w + 12.0 * s) as i32,
                    top_bar_rect.y as i32,
                    (back_rect.x + back_rect.w + 14.0 * s + max_title_w) as i32,
                    (top_bar_rect.y + top_bar_rect.h) as i32,
                ]),
            });

            if !badge_str.is_empty() && top_bar_rect.w > 680.0 * s {
                let badge_x = top_bar_rect.x + top_bar_rect.w - 380.0 * s - badge_w;
                let badge_rect = Rect::new(badge_x, top_bar_rect.y + 12.0 * s, badge_w, 26.0 * s);
                let mut b_panel = GlassPanel::capsule(badge_rect, 13.0 * s);
                b_panel.layer = UiLayer::Overlay;
                b_panel.opacity = chrome_alpha * 0.95;
                b_panel.shadow = 0.2;
                b_panel.tint_rgba = if pal.is_native {
                    if pal.is_light {
                        [0.92, 0.96, 1.0, 0.45]
                    } else if playback.zero_copy_active {
                        [0.86, 0.96, 0.92, 0.14]
                    } else {
                        [0.90, 0.94, 1.0, 0.12]
                    }
                } else if playback.zero_copy_active {
                    [0.16, 0.72, 0.56, if pal.is_light { 0.36 } else { 0.26 }]
                } else {
                    [0.28, 0.54, 0.92, if pal.is_light { 0.34 } else { 0.22 }]
                };
                panels.push(b_panel);
                labels.push(TextLabel {
                    layer: UiLayer::Overlay,
                    text: badge_str,
                    x: badge_rect.x,
                    y: badge_rect.y + 5.0 * s,
                    max_w: badge_rect.w,
                    max_h: badge_rect.h,
                    font_size: 11.0 * s,
                    line_height: 15.0 * s,
                    color: [pal.badge_text[0], pal.badge_text[1], pal.badge_text[2], (245.0 * chrome_alpha) as u8],
                    bold: true,
                    centered: true,
                    clip_bounds: None,
                });
            }
        }

        // Center section (Home only): Q-bouncy segmented mode switch [效率视图 | 唱片氛围]
        if anim.page == AppPage::Home {
            let sw_w = 184.0 * s;
            let sw_h = 36.0 * s;
            let sw_rect = Rect::new(
                top_bar_rect.x + (top_bar_rect.w - sw_w) * 0.5,
                top_bar_rect.y + 7.0 * s,
                sw_w,
                sw_h,
            );
            let mut track = GlassPanel::capsule(sw_rect, 18.0 * s);
            track.layer = UiLayer::Overlay;
            track.shadow = 0.25;
            track.tint_rgba = pal.switch_track;
            panels.push(track);

            // Sliding liquid indicator droplet driven by `mode_switch` RK4 spring
            let half_w = (sw_w - 6.0 * s) * 0.5;
            let slide_t = anim.mode_switch.value;
            let pill_x = sw_rect.x + 3.0 * s + half_w * slide_t;
            let active_pill_rect = Rect::new(pill_x, sw_rect.y + 3.0 * s, half_w, sw_h - 6.0 * s);
            let mut active_pill = GlassPanel::capsule(active_pill_rect, 15.0 * s);
            active_pill.layer = UiLayer::Overlay;
            active_pill.ior_strength = 1.25;
            active_pill.glow = pal.accent_glow;
            active_pill.shadow = 0.45;
            active_pill.tint_rgba = pal.accent_pill;
            panels.push(active_pill);

            let left_hit = Rect::new(sw_rect.x, sw_rect.y, sw_w * 0.5, sw_h);
            let right_hit = Rect::new(sw_rect.x + sw_w * 0.5, sw_rect.y, sw_w * 0.5, sw_h);

            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: "效率视图".to_string(),
                x: left_hit.x,
                y: left_hit.y + 8.0 * s,
                max_w: left_hit.w,
                max_h: left_hit.h,
                font_size: 12.5 * s,
                line_height: 18.0 * s,
                color: if anim.home_style == HomeStyle::Efficiency {
                    [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], 255]
                } else {
                    [ts[0], ts[1], ts[2], 225]
                },
                bold: anim.home_style == HomeStyle::Efficiency,
                centered: true,
                clip_bounds: None,
            });
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: "唱片氛围".to_string(),
                x: right_hit.x,
                y: right_hit.y + 8.0 * s,
                max_w: right_hit.w,
                max_h: right_hit.h,
                font_size: 12.5 * s,
                line_height: 18.0 * s,
                color: if anim.home_style == HomeStyle::VinylFlow {
                    [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], 255]
                } else {
                    [ts[0], ts[1], ts[2], 225]
                },
                bold: anim.home_style == HomeStyle::VinylFlow,
                centered: true,
                clip_bounds: None,
            });

            hits.push(HitRegion {
                id: WidgetId::TopModeEfficiency,
                rect: left_hit,
            });
            hits.push(HitRegion {
                id: WidgetId::TopModeVinyl,
                rect: right_hit,
            });
        }

        // Right section: Theme Toggle + Open File + Playlist Drawer + Window Minimize/Maximize/Close
        let btn_sz = 30.0 * s;
        let btn_y = top_bar_rect.y + 10.0 * s;
        let mut cursor_right = top_bar_rect.x + top_bar_rect.w - 10.0 * s;

        let right_buttons = [
            (WidgetId::WinClose, IconId::Close, true),
            (WidgetId::WinMaximize, IconId::Maximize, false),
            (WidgetId::WinMinimize, IconId::Minimize, false),
            (WidgetId::TopSettingsToggle, IconId::Settings, false),
            (WidgetId::TopPlaylistToggle, IconId::Playlist, false),
            (WidgetId::TopOpenFile, IconId::Folder, false),
        ];

        for (wid, icon, is_danger) in right_buttons {
            cursor_right -= btn_sz;
            let r = Rect::new(cursor_right, btn_y, btn_sz, btn_sz);
            let hv = anim.hover_val(wid);
            let pv = anim.press_val(wid);
            let mut b = GlassPanel::capsule(r, btn_sz * 0.5);
            b.layer = UiLayer::Overlay;
            b.opacity = chrome_alpha;
            b.hover = hv;
            b.press = pv;
            b.shadow = 0.25;
            b.icon = icon;
            b.icon_scale = 0.38;
            b.tint_rgba = if is_danger && hv > 0.05 {
                [0.95, 0.26, 0.32, 0.45 * hv.min(1.0)]
            } else if (wid == WidgetId::TopPlaylistToggle && anim.drawer_open)
                || (wid == WidgetId::TopSettingsToggle && anim.settings_open)
            {
                pal.accent_pill
            } else {
                pal.button
            };
            panels.push(b);
            hits.push(HitRegion { id: wid, rect: r });
            cursor_right -= 5.0 * s;
        }

        // Dual-segment liquid glass switch: [原生 | 糖果]
        let sw_h = 28.0 * s;
        let sw_y = top_bar_rect.y + 11.0 * s;
        let theme_w = 84.0 * s;
        cursor_right -= theme_w + 3.0 * s;
        let theme_r = Rect::new(cursor_right, sw_y, theme_w, sw_h);
        let thv = anim.hover_val(WidgetId::TopThemeToggle);
        let tpv = anim.press_val(WidgetId::TopThemeToggle);
        let mut theme_track = GlassPanel::capsule(theme_r, sw_h * 0.5);
        theme_track.layer = UiLayer::Overlay;
        theme_track.opacity = chrome_alpha;
        theme_track.hover = thv;
        theme_track.press = tpv;
        theme_track.shadow = 0.20;
        theme_track.tint_rgba = pal.switch_track;
        panels.push(theme_track);

        let th_slide = anim.theme_morph.value.clamp(0.0, 1.0);
        let th_half = (theme_w - 4.0 * s) * 0.5;
        let th_thumb_r = Rect::new(
            theme_r.x + 2.0 * s + th_half * th_slide,
            theme_r.y + 2.0 * s,
            th_half,
            sw_h - 4.0 * s,
        );
        let mut th_thumb = GlassPanel::capsule(th_thumb_r, (sw_h - 4.0 * s) * 0.5);
        th_thumb.layer = UiLayer::Overlay;
        th_thumb.opacity = chrome_alpha;
        th_thumb.ior_strength = 1.25;
        th_thumb.shadow = 0.35;
        th_thumb.glow = if anim.theme == GlassTheme::Candy {
            0.45
        } else {
            pal.accent_glow
        };
        th_thumb.tint_rgba = if anim.theme == GlassTheme::Candy {
            [0.38, 0.62, 1.0, 0.42]
        } else {
            pal.accent_pill
        };
        panels.push(th_thumb);

        let th_left_r = Rect::new(theme_r.x + 2.0 * s, theme_r.y, th_half, sw_h);
        let th_right_r = Rect::new(theme_r.x + 2.0 * s + th_half, theme_r.y, th_half, sw_h);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: "原生".to_string(),
            x: th_left_r.x,
            y: th_left_r.y + 6.0 * s,
            max_w: th_left_r.w,
            max_h: th_left_r.h,
            font_size: 11.0 * s,
            line_height: 15.0 * s,
            color: if anim.theme == GlassTheme::LiquidNative {
                [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * chrome_alpha) as u8]
            } else {
                [ts[0], ts[1], ts[2], (225.0 * chrome_alpha) as u8]
            },
            bold: anim.theme == GlassTheme::LiquidNative,
            centered: true,
            clip_bounds: None,
        });
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: "糖果".to_string(),
            x: th_right_r.x,
            y: th_right_r.y + 6.0 * s,
            max_w: th_right_r.w,
            max_h: th_right_r.h,
            font_size: 11.0 * s,
            line_height: 15.0 * s,
            color: if anim.theme == GlassTheme::Candy {
                [255, 255, 255, (255.0 * chrome_alpha) as u8]
            } else {
                [ts[0], ts[1], ts[2], (225.0 * chrome_alpha) as u8]
            },
            bold: anim.theme == GlassTheme::Candy,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion {
            id: WidgetId::TopThemeToggle,
            rect: theme_r,
        });

        // iOS-style liquid glass Day/Night sliding switch (Moon on left <-> Sun on right)
        let scheme_w = 54.0 * s;
        cursor_right -= scheme_w + 6.0 * s;
        let scheme_r = Rect::new(cursor_right, sw_y, scheme_w, sw_h);
        let shv = anim.hover_val(WidgetId::TopSchemeToggle);
        let spv = anim.press_val(WidgetId::TopSchemeToggle);
        let morph = anim.scheme_morph.value.clamp(0.0, 1.0);
        let morph_bump = 1.0 - (morph * 2.0 - 1.0).abs();

        let mut scheme_track = GlassPanel::capsule(scheme_r, sw_h * 0.5);
        scheme_track.layer = UiLayer::Overlay;
        scheme_track.opacity = chrome_alpha;
        scheme_track.hover = shv;
        scheme_track.press = spv;
        scheme_track.shadow = 0.20;
        scheme_track.tint_rgba = if anim.color_scheme == ColorScheme::Light {
            [0.52, 0.78, 1.0, 0.36]
        } else {
            pal.switch_track
        };
        panels.push(scheme_track);

        let knob_sz = 24.0 * s;
        let knob_travel = scheme_w - knob_sz - 4.0 * s;
        let knob_r = Rect::new(
            scheme_r.x + 2.0 * s + knob_travel * morph,
            scheme_r.y + 2.0 * s,
            knob_sz,
            knob_sz,
        );
        let mut scheme_knob = GlassPanel::capsule(knob_r, knob_sz * 0.5);
        scheme_knob.layer = UiLayer::Overlay;
        scheme_knob.opacity = chrome_alpha;
        scheme_knob.hover = shv;
        scheme_knob.press = spv;
        scheme_knob.ior_strength = 1.25;
        scheme_knob.shadow = 0.38;
        scheme_knob.glow = 0.14 + morph_bump * 0.25;
        scheme_knob.tint_rgba = if anim.color_scheme == ColorScheme::Light {
            [1.0, 0.98, 0.92, 0.65]
        } else {
            pal.accent_pill
        };
        scheme_knob.icon = if morph > 0.5 {
            IconId::Sun
        } else {
            IconId::Moon
        };
        scheme_knob.icon_scale = 0.46 + morph_bump * 0.14;
        panels.push(scheme_knob);
        hits.push(HitRegion {
            id: WidgetId::TopSchemeToggle,
            rect: scheme_r,
        });
    }

    // =========================================================================
    // 5. GLASS SETTINGS & ABOUT MODAL
    // =========================================================================
    if settings_t > 0.01 {
        build_settings_modal(
            win_w,
            win_h,
            s,
            settings_t,
            anim,
            cfg,
            &mut panels,
            &mut labels,
            &mut hits,
        );
    }

    // =========================================================================
    // 6. DYNAMIC ISLAND HUD TOAST CAPSULE
    // =========================================================================
    let toast_t = anim.toast_reveal.value.clamp(0.0, 1.15);
    if toast_t > 0.01 && !anim.toast_text.is_empty() {
        let pal = theme_palette(anim.theme, anim.color_scheme);
        let tw = 240.0 * s;
        let th = 38.0 * s;
        let ty = 74.0 * s - (1.0 - toast_t) * 22.0 * s;
        let trect = Rect::new((win_w - tw) * 0.5, ty, tw, th);
        let mut toast_panel = GlassPanel::capsule(trect, 19.0 * s);
        toast_panel.layer = UiLayer::Overlay;
        toast_panel.opacity = toast_t.clamp(0.0, 1.0);
        toast_panel.ior_strength = 1.2;
        toast_panel.glow = pal.hud_glow;
        toast_panel.tint_rgba = pal.hud_toast;
        panels.push(toast_panel);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: anim.toast_text.clone(),
            x: trect.x,
            y: trect.y + 9.0 * s,
            max_w: trect.w,
            max_h: trect.h,
            font_size: 13.0 * s,
            line_height: 18.0 * s,
            color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * toast_t.clamp(0.0, 1.0)) as u8],
            bold: true,
            centered: true,
            clip_bounds: None,
        });
    }

    let content_clip_y = if anim.page == AppPage::Home && anim.home_style == HomeStyle::Efficiency {
        (top_bar_rect.y + top_bar_rect.h + 6.0 * s).round().max(0.0) as u32
    } else {
        0
    };

    BuiltUi {
        video_rect,
        video_corner_radius,
        content_clip_y,
        cards,
        panels,
        labels,
        hits,
        top_drag_bar: top_bar_rect,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_efficiency_home(
    win_w: f32,
    win_h: f32,
    s: f32,
    alpha: f32,
    anim: &mut UiAnimator,
    items: &[MediaItem],
    preview_video_idx: Option<usize>,
    cards: &mut Vec<CoverCard>,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let pad_x = 32.0 * s;
    let content_w = (win_w - pad_x * 2.0).max(360.0);
    let content_top = 82.0 * s;
    let hero_h = 82.0 * s;
    let gap = 18.0 * s;
    let cols = ((content_w / (245.0 * s)).floor() as usize).clamp(2, 5);
    let card_w = (content_w - gap * ((cols - 1) as f32)) / (cols as f32);
    let thumb_h = card_w * 0.56;
    let card_h = thumb_h + 62.0 * s;

    let rows = (items.len() + cols - 1) / cols;
    let total_content_h = hero_h + 20.0 * s + (rows as f32) * (card_h + gap);
    let visible_h = (win_h - content_top - 24.0 * s).max(120.0);
    anim.grid_max_scroll = (total_content_h - visible_h).max(0.0);
    let scroll_y = anim.grid_scroll.value.clamp(0.0, anim.grid_max_scroll);

    let hero_y = content_top - scroll_y;
    let hero_rect = Rect::new(pad_x, hero_y, content_w, hero_h);
    let clip_top = (74.0 * s).round() as i32;
    let content_clip = Some([0, clip_top, win_w as i32, win_h as i32]);

    let pal = theme_palette(anim.theme, anim.color_scheme);
    if hero_y + hero_h > 0.0 {
        let mut hero = GlassPanel::capsule(hero_rect, 22.0 * s);
        hero.opacity = alpha;
        hero.blur_mix = 0.88;
        hero.tint_rgba = pal.surface;
        panels.push(hero);

        if hero_rect.y + 44.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: format!("高效片库 · {} 部就绪", items.len()),
                x: hero_rect.x + 24.0 * s,
                y: hero_rect.y + 16.0 * s,
                max_w: content_w * 0.58,
                max_h: 28.0 * s,
                font_size: 18.0 * s,
                line_height: 24.0 * s,
                color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: content_clip,
            });
        }
        if hero_rect.y + 67.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: "支持全格式硬解 · 拖入音视频/文件夹/外挂字幕即播 · 按 Tab 切换 3D 唱片氛围".to_string(),
                x: hero_rect.x + 24.0 * s,
                y: hero_rect.y + 45.0 * s,
                max_w: content_w * 0.65,
                max_h: 22.0 * s,
                font_size: 12.5 * s,
                line_height: 18.0 * s,
                color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (225.0 * alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: content_clip,
            });
        }

        // Quick action pills inside hero banner
        let btn_w = 122.0 * s;
        let btn_h = 40.0 * s;
        let open_folder_r = Rect::new(
            hero_rect.x + hero_rect.w - btn_w - 20.0 * s,
            hero_rect.y + 21.0 * s,
            btn_w,
            btn_h,
        );
        let open_video_r = Rect::new(
            open_folder_r.x - btn_w - 12.0 * s,
            hero_rect.y + 21.0 * s,
            btn_w,
            btn_h,
        );

        for (wid, rect, text, primary) in [
            (WidgetId::HeroOpenVideo, open_video_r, "+ 打开视频", true),
            (WidgetId::HeroOpenFolder, open_folder_r, "+ 导入目录", false),
        ] {
            let hv = anim.hover_val(wid);
            let pv = anim.press_val(wid);
            let mut p = GlassPanel::capsule(rect, 20.0 * s);
            p.opacity = alpha;
            p.hover = hv;
            p.press = pv;
            p.glow = if primary { pal.accent_glow } else { 0.08 };
            p.tint_rgba = if primary {
                pal.accent_pill
            } else {
                pal.button
            };
            panels.push(p);
            if rect.y + rect.h > clip_top as f32 {
                labels.push(TextLabel {
                    layer: UiLayer::Content,
                    text: text.to_string(),
                    x: rect.x,
                    y: rect.y + 10.0 * s,
                    max_w: rect.w,
                    max_h: rect.h,
                    font_size: 13.5 * s,
                    line_height: 19.0 * s,
                    color: if primary {
                        [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
                    } else {
                        [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * alpha) as u8]
                    },
                    bold: true,
                    centered: true,
                    clip_bounds: content_clip,
                });
                let hit_top = rect.y.max(clip_top as f32);
                hits.push(HitRegion {
                    id: wid,
                    rect: Rect::new(rect.x, hit_top, rect.w, (rect.y + rect.h - hit_top).max(1.0)),
                });
            }
        }
    }

    // Responsive media card grid (cards scrolled behind top bar stay in scene_tex for real-time Gaussian blur)
    let grid_top = hero_y + hero_h + 20.0 * s;

    for (idx, item) in items.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = pad_x + (col as f32) * (card_w + gap);
        let cy = grid_top + (row as f32) * (card_h + gap);

        if cy + card_h < 0.0 || cy > win_h + 10.0 * s {
            continue;
        }

        let wid = WidgetId::GridCard(idx);
        let hv = anim.hover_val(wid);
        let pv = anim.press_val(wid);
        let lift_y = -hv * 4.0 * s;
        let rect = Rect::new(cx, cy + lift_y, card_w, card_h);

        let mut base = GlassPanel::capsule(rect, 18.0 * s);
        base.opacity = alpha;
        base.hover = hv;
        base.press = pv;
        base.shadow = 0.85;
        base.ior_strength = if pal.is_native { 1.18 } else { 1.0 };
        base.blur_mix = if pal.is_native { 0.75 } else { 0.84 };
        base.glow = hv * if pal.is_native { 0.16 } else { 0.35 };
        base.tint_rgba = if pal.is_native {
            [
                item.primary_rgb[0] * 0.06 + 0.92,
                item.primary_rgb[1] * 0.06 + 0.93,
                item.primary_rgb[2] * 0.06 + 0.95,
                if pal.is_light { 0.34 } else { 0.05 },
            ]
        } else if pal.is_light {
            [
                item.primary_rgb[0] * 0.25 + 0.72,
                item.primary_rgb[1] * 0.25 + 0.72,
                item.primary_rgb[2] * 0.25 + 0.76,
                0.38,
            ]
        } else {
            [
                item.primary_rgb[0] * 0.35 + 0.10,
                item.primary_rgb[1] * 0.35 + 0.12,
                item.primary_rgb[2] * 0.35 + 0.18,
                0.20,
            ]
        };
        panels.push(base);

        // Rounded cover art thumbnail rendered in scene pass
        let thumb_pad = 8.0 * s;
        let tw = card_w - thumb_pad * 2.0;
        let th = thumb_h - thumb_pad;
        cards.push(CoverCard {
            cover_id: Some(item.id),
            center: [rect.x + card_w * 0.5, rect.y + thumb_pad + th * 0.5],
            size: [tw, th],
            tilt_y_rad: 0.0,
            scale: 1.0 + hv * 0.018 - pv * 0.025,
            alpha,
            corner_radius: 13.0 * s,
            accent_rgb: item.primary_rgb,
            vinyl_reveal: 0.0,
            reflection_alpha: 0.0,
            hover_glow: hv,
            progress_ratio: item.progress_ratio(),
            spin_angle: 0.0,
            use_live_video: preview_video_idx == Some(idx),
        });

        let text_top = rect.y + thumb_pad + th + 8.0 * s;
        if text_top + 22.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: item.title.clone(),
                x: rect.x + 14.0 * s,
                y: text_top,
                max_w: card_w - 28.0 * s,
                max_h: 22.0 * s,
                font_size: 13.5 * s,
                line_height: 19.0 * s,
                color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: Some([
                    (rect.x + 10.0 * s) as i32,
                    (text_top as i32).max(clip_top),
                    (rect.x + card_w - 10.0 * s) as i32,
                    (text_top + 22.0 * s) as i32,
                ]),
            });
        }

        let sub_text = if item.resume_sec > 1.0 && item.duration_sec > 1.0 {
            format!(
                "继续 {} / {}",
                fmt_time(item.resume_sec),
                fmt_time(item.duration_sec)
            )
        } else if item.duration_sec > 0.5 {
            format!("{} · {}", item.subtitle_tag, fmt_time(item.duration_sec))
        } else {
            item.subtitle_tag.clone()
        };

        let sub_top = text_top + 22.0 * s;
        if sub_top + 18.0 * s > clip_top as f32 {
            labels.push(TextLabel {
                layer: UiLayer::Content,
                text: sub_text,
                x: rect.x + 14.0 * s,
                y: sub_top,
                max_w: card_w - 28.0 * s,
                max_h: 18.0 * s,
                font_size: 11.5 * s,
                line_height: 16.0 * s,
                color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (220.0 * alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: Some([
                    (rect.x + 10.0 * s) as i32,
                    (sub_top as i32).max(clip_top),
                    (rect.x + card_w - 10.0 * s) as i32,
                    (sub_top + 18.0 * s) as i32,
                ]),
            });
        }

        if rect.y + rect.h > clip_top as f32 {
            let hit_top = rect.y.max(clip_top as f32);
            hits.push(HitRegion {
                id: wid,
                rect: Rect::new(rect.x, hit_top, rect.w, (rect.y + rect.h - hit_top).max(1.0)),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_vinyl_coverflow(
    win_w: f32,
    win_h: f32,
    s: f32,
    alpha: f32,
    anim: &mut UiAnimator,
    items: &[MediaItem],
    preview_video_idx: Option<usize>,
    cards: &mut Vec<CoverCard>,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    if items.is_empty() {
        return;
    }

    let stage_cx = win_w * 0.5;
    let stage_cy = win_h * 0.46;
    let base_size = (win_h * 0.44).clamp(190.0 * s, 340.0 * s);
    let scroll = anim.carousel_pos.value;

    // Sort draw order from outer wings inward so the centered hero vinyl disc sits cleanly on top
    let mut order: Vec<(usize, f32)> = items
        .iter()
        .enumerate()
        .map(|(i, _)| (i, (i as f32) - scroll))
        .filter(|(_, diff)| diff.abs() < 4.6)
        .collect();
    order.sort_by(|a, b| b.1.abs().partial_cmp(&a.1.abs()).unwrap());

    for (idx, diff) in order {
        let item = &items[idx];
        let ad = diff.abs();
        let sign = diff.signum();

        // Smooth non-linear CoverFlow spacing & perspective tilt
        let spread = if ad < 1.0 {
            diff * base_size * 0.76
        } else {
            sign * (base_size * 0.76 + (ad - 1.0) * base_size * 0.44)
        };
        let cx = stage_cx + spread - (1.0 - ad.min(1.0)) * base_size * 0.08;
        let cy = stage_cy + ad.min(2.5) * 6.0 * s;

        let tilt_y = (-diff * 0.62).clamp(-0.68, 0.68);
        let scale = (1.06 - ad * 0.15).clamp(0.62, 1.08);
        let card_alpha = (1.0 - (ad - 2.6).max(0.0) * 0.55).clamp(0.0, 1.0) * alpha;
        let vinyl_reveal = (1.0 - ad * 1.35).clamp(0.0, 1.0);

        let wid = WidgetId::VinylCard(idx);
        let hv = anim.hover_val(wid);

        cards.push(CoverCard {
            cover_id: Some(item.id),
            center: [cx, cy],
            size: [base_size, base_size],
            tilt_y_rad: tilt_y,
            scale: scale + hv * 0.025,
            alpha: card_alpha,
            corner_radius: 20.0 * s,
            accent_rgb: item.primary_rgb,
            vinyl_reveal,
            reflection_alpha: 0.85,
            hover_glow: hv + vinyl_reveal * 0.35,
            progress_ratio: item.progress_ratio(),
            spin_angle: if ad < 0.6 { anim.vinyl_spin_angle } else { 0.0 },
            use_live_video: preview_video_idx == Some(idx) && ad < 0.6,
        });

        let hit_w = base_size * scale * if vinyl_reveal > 0.3 { 1.15 } else { 0.78 };
        let hit_h = base_size * scale;
        hits.push(HitRegion {
            id: wid,
            rect: Rect::new(cx - hit_w * 0.5, cy - hit_h * 0.5, hit_w, hit_h),
        });
    }

    // Bottom floating Liquid Glass Album Info & Play Dock
    let active_idx = (scroll.round() as isize).clamp(0, items.len() as isize - 1) as usize;
    let active = &items[active_idx];

    let dock_w = (540.0 * s).min(win_w - 48.0 * s);
    let dock_h = 84.0 * s;
    let dock_rect = Rect::new((win_w - dock_w) * 0.5, win_h - dock_h - 26.0 * s, dock_w, dock_h);

    let pal = theme_palette(anim.theme, anim.color_scheme);
    let mut dock = GlassPanel::capsule(dock_rect, 28.0 * s);
    dock.layer = UiLayer::Overlay;
    dock.opacity = alpha;
    dock.ior_strength = 1.15;
    dock.blur_mix = if pal.is_native { 0.80 } else { 0.84 };
    dock.tint_rgba = if pal.is_native || pal.is_light {
        pal.surface
    } else {
        [
            active.primary_rgb[0] * 0.25 + 0.10,
            active.primary_rgb[1] * 0.25 + 0.12,
            active.primary_rgb[2] * 0.25 + 0.18,
            0.24,
        ]
    };
    panels.push(dock);

    // Title & subtitle inside dock
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: active.title.clone(),
        x: dock_rect.x + 26.0 * s,
        y: dock_rect.y + 18.0 * s,
        max_w: dock_w - 190.0 * s,
        max_h: 26.0 * s,
        font_size: 17.0 * s,
        line_height: 23.0 * s,
        color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: Some([
            (dock_rect.x + 22.0 * s) as i32,
            dock_rect.y as i32,
            (dock_rect.x + dock_w - 160.0 * s) as i32,
            (dock_rect.y + dock_h) as i32,
        ]),
    });

    let meta = format!(
        "唱片 {}/{} · {} · 左右滑动或滚轮切碟",
        active_idx + 1,
        items.len(),
        active.subtitle_tag
    );
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: meta,
        x: dock_rect.x + 26.0 * s,
        y: dock_rect.y + 46.0 * s,
        max_w: dock_w - 190.0 * s,
        max_h: 20.0 * s,
        font_size: 12.0 * s,
        line_height: 17.0 * s,
        color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (225.0 * alpha) as u8],
        bold: false,
        centered: false,
        clip_bounds: None,
    });

    // Primary Q-bouncy Play pill inside dock
    let play_w = 126.0 * s;
    let play_h = 46.0 * s;
    let play_rect = Rect::new(
        dock_rect.x + dock_w - play_w - 18.0 * s,
        dock_rect.y + (dock_h - play_h) * 0.5,
        play_w,
        play_h,
    );
    let hv = anim.hover_val(WidgetId::VinylPlayCurrent);
    let pv = anim.press_val(WidgetId::VinylPlayCurrent);
    let mut play_btn = GlassPanel::capsule(play_rect, 23.0 * s);
    play_btn.layer = UiLayer::Overlay;
    play_btn.opacity = alpha;
    play_btn.hover = hv;
    play_btn.press = pv;
    play_btn.glow = pal.accent_glow;
    play_btn.ior_strength = 1.25;
    play_btn.tint_rgba = if pal.is_native {
        pal.accent_pill
    } else {
        [
            (active.primary_rgb[0] * 0.7 + 0.25).min(1.0),
            (active.primary_rgb[1] * 0.7 + 0.25).min(1.0),
            (active.primary_rgb[2] * 0.7 + 0.30).min(1.0),
            0.42,
        ]
    };
    panels.push(play_btn);

    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: "立即播放".to_string(),
        x: play_rect.x,
        y: play_rect.y + 13.0 * s,
        max_w: play_rect.w,
        max_h: play_rect.h,
        font_size: 14.0 * s,
        line_height: 20.0 * s,
        color: if pal.is_native {
            [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
        } else {
            [255, 255, 255, (255.0 * alpha) as u8]
        },
        bold: true,
        centered: true,
        clip_bounds: None,
    });
    hits.push(HitRegion {
        id: WidgetId::VinylPlayCurrent,
        rect: play_rect,
    });
}

fn build_audio_vinyl_stage(
    win_w: f32,
    win_h: f32,
    s: f32,
    anim: &UiAnimator,
    item: &MediaItem,
    cards: &mut Vec<CoverCard>,
) {
    let base_size = (win_h * 0.46).clamp(210.0 * s, 360.0 * s);
    let morph = anim.audio_cover_morph.value.clamp(0.0, 1.0);
    let stage_cx = win_w * 0.5 - base_size * 0.08;
    let stage_cy = win_h * 0.44;
    cards.push(CoverCard {
        cover_id: Some(item.id),
        center: [stage_cx, stage_cy],
        size: [base_size, base_size],
        tilt_y_rad: 0.0,
        scale: 0.92 + 0.08 * morph,
        alpha: morph,
        corner_radius: 22.0 * s,
        accent_rgb: item.primary_rgb,
        vinyl_reveal: 1.0,
        reflection_alpha: 0.85,
        hover_glow: 0.35,
        progress_ratio: 0.0,
        spin_angle: anim.vinyl_spin_angle,
        use_live_video: false,
    });
}

#[allow(clippy::too_many_arguments)]
fn build_playback_controls(
    win_w: f32,
    win_h: f32,
    s: f32,
    chrome_t: f32,
    alpha: f32,
    is_audio_only: bool,
    anim: &UiAnimator,
    playback: &PlaybackState,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let bar_w = (win_w - 48.0 * s).clamp(380.0 * s, 840.0 * s);
    let bar_h = 88.0 * s;
    let y_slide = (1.0 - chrome_t) * (110.0 * s);
    let bar_rect = Rect::new((win_w - bar_w) * 0.5, win_h - bar_h - 20.0 * s + y_slide, bar_w, bar_h);

    let pal = theme_palette(anim.theme, anim.color_scheme);
    let mut dock = GlassPanel::capsule(bar_rect, 28.0 * s);
    dock.layer = UiLayer::Overlay;
    dock.opacity = alpha;
    dock.ior_strength = if pal.is_native { 1.25 } else { 1.18 };
    dock.blur_mix = if pal.is_native { 0.75 } else { 0.80 }; // True optical refraction + underlying video Gaussian blur
    dock.tint_rgba = pal.surface;
    panels.push(dock);

    // Row 1: Time labels + Liquid Seek Slider
    let dur = playback.duration.max(0.0);
    let live_ratio = if anim.dragging_seek {
        anim.seek_preview_ratio
    } else if dur > 0.1 {
        (playback.time_pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let display_pos = if anim.dragging_seek {
        (anim.seek_preview_ratio as f64) * dur
    } else {
        playback.time_pos
    };

    let row1_y = bar_rect.y + 14.0 * s;
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: fmt_time(display_pos),
        x: bar_rect.x + 20.0 * s,
        y: row1_y - 2.0 * s,
        max_w: 68.0 * s,
        max_h: 20.0 * s,
        font_size: 12.0 * s,
        line_height: 16.0 * s,
        color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (240.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: fmt_time(dur),
        x: bar_rect.x + bar_w - 84.0 * s,
        y: row1_y - 2.0 * s,
        max_w: 64.0 * s,
        max_h: 20.0 * s,
        font_size: 12.0 * s,
        line_height: 16.0 * s,
        color: [pal.text_secondary[0], pal.text_secondary[1], pal.text_secondary[2], (225.0 * alpha) as u8],
        bold: false,
        centered: true,
        clip_bounds: None,
    });

    let seek_hv = anim.hover_val(WidgetId::SeekBar);
    let track_h = (8.0 + seek_hv * 4.0) * s;
    let seek_rect = Rect::new(
        bar_rect.x + 86.0 * s,
        row1_y + (12.0 * s - track_h) * 0.5,
        (bar_w - 172.0 * s).max(80.0),
        track_h,
    );
    let mut seek_panel = GlassPanel::capsule(seek_rect, track_h * 0.5);
    seek_panel.layer = UiLayer::Overlay;
    seek_panel.opacity = alpha;
    seek_panel.shadow = 0.15;
    seek_panel.hover = seek_hv;
    seek_panel.tint_rgba = pal.slider_track;
    seek_panel.progress_fill = Some(live_ratio);
    panels.push(seek_panel);

    hits.push(HitRegion {
        id: WidgetId::SeekBar,
        rect: Rect::new(seek_rect.x, row1_y - 6.0 * s, seek_rect.w, 24.0 * s),
    });

    // Row 2: Transport & Track Buttons
    let row2_y = bar_rect.y + 40.0 * s;
    let btn_h = 36.0 * s;

    // Play / Pause circle button
    let play_r = Rect::new(bar_rect.x + 20.0 * s, row2_y, 44.0 * s, btn_h);
    let mut play_p = GlassPanel::capsule(play_r, 18.0 * s);
    play_p.layer = UiLayer::Overlay;
    play_p.opacity = alpha;
    play_p.hover = anim.hover_val(WidgetId::PlayToggle);
    play_p.press = anim.press_val(WidgetId::PlayToggle);
    play_p.glow = pal.accent_glow;
    play_p.shadow = 0.35;
    play_p.tint_rgba = pal.accent_pill;
    play_p.icon = if playback.paused {
        IconId::Play
    } else {
        IconId::Pause
    };
    play_p.icon_scale = 0.40;
    panels.push(play_p);
    hits.push(HitRegion {
        id: WidgetId::PlayToggle,
        rect: play_r,
    });

    // Prev / Next item pills
    let prev_r = Rect::new(play_r.x + play_r.w + 6.0 * s, row2_y, 44.0 * s, btn_h);
    let next_r = Rect::new(prev_r.x + prev_r.w + 6.0 * s, row2_y, 44.0 * s, btn_h);
    for (wid, lbl_text, r) in [
        (WidgetId::PrevTrack, "上集", prev_r),
        (WidgetId::NextTrack, "下集", next_r),
    ] {
        let mut p = GlassPanel::capsule(r, 18.0 * s);
        p.layer = UiLayer::Overlay;
        p.opacity = alpha;
        p.hover = anim.hover_val(wid);
        p.press = anim.press_val(wid);
        p.shadow = 0.25;
        p.tint_rgba = pal.button;
        panels.push(p);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: lbl_text.to_string(),
            x: r.x,
            y: r.y + 9.0 * s,
            max_w: r.w,
            max_h: r.h,
            font_size: 11.5 * s,
            line_height: 16.0 * s,
            color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (240.0 * alpha) as u8],
            bold: true,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion { id: wid, rect: r });
    }

    // Volume mute button + Liquid volume slider
    let mute_r = Rect::new(next_r.x + next_r.w + 10.0 * s, row2_y, 36.0 * s, btn_h);
    let mut mute_p = GlassPanel::capsule(mute_r, 18.0 * s);
    mute_p.layer = UiLayer::Overlay;
    mute_p.opacity = alpha;
    mute_p.hover = anim.hover_val(WidgetId::MuteToggle);
    mute_p.press = anim.press_val(WidgetId::MuteToggle);
    mute_p.shadow = 0.25;
    mute_p.tint_rgba = pal.button;
    mute_p.icon = if playback.muted || playback.volume <= 0.5 {
        IconId::Mute
    } else {
        IconId::Volume
    };
    panels.push(mute_p);
    hits.push(HitRegion {
        id: WidgetId::MuteToggle,
        rect: mute_r,
    });

    let vol_hv = anim.hover_val(WidgetId::VolumeBar);
    let vol_h = (7.0 + vol_hv * 3.0) * s;
    let vol_rect = Rect::new(
        mute_r.x + mute_r.w + 8.0 * s,
        row2_y + (btn_h - vol_h) * 0.5,
        88.0 * s,
        vol_h,
    );
    let mut vol_p = GlassPanel::capsule(vol_rect, vol_h * 0.5);
    vol_p.layer = UiLayer::Overlay;
    vol_p.opacity = alpha;
    vol_p.shadow = 0.1;
    vol_p.tint_rgba = pal.slider_track;
    let vol_fill = if playback.muted {
        0.0
    } else {
        (playback.volume / 100.0).clamp(0.0, 1.0) as f32
    };
    vol_p.progress_fill = Some(vol_fill);
    panels.push(vol_p);
    hits.push(HitRegion {
        id: WidgetId::VolumeBar,
        rect: Rect::new(vol_rect.x, row2_y, vol_rect.w, btn_h),
    });

    // Right-aligned pills: Fullscreen, Subtitle, Audio Track, Speed
    let mut rx = bar_rect.x + bar_w - 20.0 * s;

    // Fullscreen icon button
    rx -= 38.0 * s;
    let fs_r = Rect::new(rx, row2_y, 38.0 * s, btn_h);
    let mut fs_p = GlassPanel::capsule(fs_r, 18.0 * s);
    fs_p.layer = UiLayer::Overlay;
    fs_p.opacity = alpha;
    fs_p.hover = anim.hover_val(WidgetId::FullscreenToggle);
    fs_p.press = anim.press_val(WidgetId::FullscreenToggle);
    fs_p.shadow = 0.25;
    fs_p.tint_rgba = pal.button;
    fs_p.icon = IconId::Fullscreen;
    panels.push(fs_p);
    hits.push(HitRegion {
        id: WidgetId::FullscreenToggle,
        rect: fs_r,
    });

    // Text capsule buttons: 字幕 | 音轨 | 倍速 (pure audio hides subtitle & audio-track selectors)
    let mut text_pills: Vec<(WidgetId, String, f32)> = Vec::with_capacity(3);
    if !is_audio_only {
        text_pills.push((WidgetId::SubTrackCycle, "字幕".to_string(), 54.0 * s));
        text_pills.push((WidgetId::AudioTrackCycle, "音轨".to_string(), 54.0 * s));
    }
    text_pills.push((
        WidgetId::SpeedCycle,
        format!("{:.2}x", playback.speed)
            .replace(".00x", ".0x")
            .replace(".50x", ".5x"),
        58.0 * s,
    ));

    for (wid, label, pw) in text_pills {
        rx -= pw + 8.0 * s;
        if rx < vol_rect.x + vol_rect.w + 10.0 * s {
            break;
        }
        let pr = Rect::new(rx, row2_y, pw, btn_h);
        let mut p = GlassPanel::capsule(pr, 18.0 * s);
        p.layer = UiLayer::Overlay;
        p.opacity = alpha;
        p.hover = anim.hover_val(wid);
        p.press = anim.press_val(wid);
        p.shadow = 0.25;
        p.tint_rgba = pal.button;
        panels.push(p);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: label,
            x: pr.x,
            y: pr.y + 8.0 * s,
            max_w: pr.w,
            max_h: pr.h,
            font_size: 12.5 * s,
            line_height: 18.0 * s,
            color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (250.0 * alpha) as u8],
            bold: true,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion { id: wid, rect: pr });
    }
}

#[allow(clippy::too_many_arguments)]
fn build_playlist_drawer(
    win_w: f32,
    win_h: f32,
    s: f32,
    drawer_t: f32,
    anim: &UiAnimator,
    items: &[MediaItem],
    active_play_idx: Option<usize>,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let dw = (300.0 * s).min(win_w * 0.45);
    let dh = (win_h - 196.0 * s).max(180.0 * s);
    let dx = win_w - (dw + 18.0 * s) * drawer_t + 16.0 * s * (1.0 - drawer_t.min(1.0));
    let dy = 76.0 * s;
    let drect = Rect::new(dx, dy, dw, dh);
    let alpha = drawer_t.clamp(0.0, 1.0);

    let pal = theme_palette(anim.theme, anim.color_scheme);
    let mut dp = GlassPanel::capsule(drect, 24.0 * s);
    dp.layer = UiLayer::Overlay;
    dp.opacity = alpha;
    dp.blur_mix = if pal.is_native { 0.82 } else { 0.88 };
    dp.ior_strength = 1.12;
    dp.tint_rgba = pal.surface;
    panels.push(dp);

    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: format!("播放队列 ({})", items.len()),
        x: drect.x + 20.0 * s,
        y: drect.y + 16.0 * s,
        max_w: dw - 40.0 * s,
        max_h: 24.0 * s,
        font_size: 14.5 * s,
        line_height: 20.0 * s,
        color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (255.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });

    let item_h = 44.0 * s;
    let start_y = drect.y + 48.0 * s;
    let max_rows = ((dh - 58.0 * s) / (item_h + 6.0 * s)).floor().max(1.0) as usize;

    for (idx, item) in items.iter().enumerate().take(max_rows) {
        let iy = start_y + (idx as f32) * (item_h + 6.0 * s);
        let ir = Rect::new(drect.x + 12.0 * s, iy, dw - 24.0 * s, item_h);
        let wid = WidgetId::DrawerItem(idx);
        let is_playing = active_play_idx == Some(idx);

        let mut ip = GlassPanel::capsule(ir, 14.0 * s);
        ip.layer = UiLayer::Overlay;
        ip.opacity = alpha;
        ip.hover = anim.hover_val(wid);
        ip.press = anim.press_val(wid);
        ip.shadow = 0.15;
        ip.glow = if is_playing { pal.accent_glow } else { 0.0 };
        ip.tint_rgba = if is_playing {
            pal.accent_pill
        } else {
            pal.button
        };
        panels.push(ip);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: item.title.clone(),
            x: ir.x + 14.0 * s,
            y: ir.y + 12.0 * s,
            max_w: ir.w - 28.0 * s,
            max_h: 22.0 * s,
            font_size: 12.5 * s,
            line_height: 18.0 * s,
            color: [pal.text_primary[0], pal.text_primary[1], pal.text_primary[2], (250.0 * alpha) as u8],
            bold: is_playing,
            centered: false,
            clip_bounds: Some([
                (ir.x + 10.0 * s) as i32,
                ir.y as i32,
                (ir.x + ir.w - 10.0 * s) as i32,
                (ir.y + ir.h) as i32,
            ]),
        });

        hits.push(HitRegion { id: wid, rect: ir });
    }
}

fn build_settings_backdrop(
    win_w: f32,
    win_h: f32,
    settings_t: f32,
    anim: &UiAnimator,
    panels: &mut Vec<GlassPanel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = settings_t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let full_rect = Rect::new(0.0, 0.0, win_w, win_h);
    let mut backdrop = GlassPanel::capsule(full_rect, 0.0);
    backdrop.layer = UiLayer::Overlay;
    backdrop.opacity = alpha * 0.94;
    backdrop.ior_strength = 0.0;
    backdrop.blur_mix = 0.78;
    backdrop.shadow = 0.0;
    backdrop.tint_rgba = if pal.is_light {
        [0.92, 0.94, 0.98, 0.36]
    } else {
        [0.02, 0.03, 0.06, 0.56]
    };
    panels.push(backdrop);
    hits.push(HitRegion {
        id: WidgetId::SettingsBackdrop,
        rect: full_rect,
    });
}

#[allow(clippy::too_many_arguments)]
fn build_settings_modal(
    win_w: f32,
    win_h: f32,
    s: f32,
    settings_t: f32,
    anim: &UiAnimator,
    cfg: &AppConfig,
    panels: &mut Vec<GlassPanel>,
    labels: &mut Vec<TextLabel>,
    hits: &mut Vec<HitRegion>,
) {
    let alpha = settings_t.clamp(0.0, 1.0);
    let pal = theme_palette(anim.theme, anim.color_scheme);
    let tp = pal.text_primary;
    let ts = pal.text_secondary;

    // Centered floating Liquid Glass Settings Card with spring scale & rise
    let base_w = (540.0 * s).min(win_w - 44.0 * s);
    let base_h = (474.0 * s).min(win_h - 92.0 * s);
    let scale = 0.94 + 0.06 * settings_t;
    let cw = base_w * scale;
    let ch = base_h * scale;
    let cx = (win_w - cw) * 0.5;
    let cy = ((win_h - ch) * 0.5 + 18.0 * s) + (1.0 - settings_t) * 26.0 * s;
    let card_r = Rect::new(cx, cy, cw, ch);

    let mut card = GlassPanel::capsule(card_r, 24.0 * s);
    card.layer = UiLayer::Overlay;
    card.opacity = alpha;
    card.blur_mix = 0.94;
    card.ior_strength = if pal.is_native { 1.18 } else { 1.06 };
    card.shadow = 0.95;
    card.tint_rgba = if pal.is_light {
        [0.95, 0.97, 1.0, 0.68]
    } else {
        [0.07, 0.09, 0.14, 0.62]
    };
    panels.push(card);
    // Block backdrop clicks inside card bounds
    hits.push(HitRegion {
        id: WidgetId::SettingsCardBody,
        rect: card_r,
    });

    // Header: Title + Segmented [常规设置 | 关于] switch + Close button
    let head_y = card_r.y + 18.0 * s;
    labels.push(TextLabel {
        layer: UiLayer::Overlay,
        text: "偏好设置".to_string(),
        x: card_r.x + 24.0 * s,
        y: head_y + 4.0 * s,
        max_w: 140.0 * s,
        max_h: 26.0 * s,
        font_size: 16.5 * s,
        line_height: 22.0 * s,
        color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
        bold: true,
        centered: false,
        clip_bounds: None,
    });

    let tab_w = 176.0 * s;
    let tab_h = 32.0 * s;
    let tab_r = Rect::new(card_r.x + (cw - tab_w) * 0.5, head_y, tab_w, tab_h);
    let mut tab_track = GlassPanel::capsule(tab_r, 16.0 * s);
    tab_track.layer = UiLayer::Overlay;
    tab_track.opacity = alpha;
    tab_track.shadow = 0.2;
    tab_track.tint_rgba = pal.switch_track;
    panels.push(tab_track);

    let tab_slide = anim.settings_tab_morph.value.clamp(0.0, 1.0);
    let tab_half = (tab_w - 4.0 * s) * 0.5;
    let mut tab_pill = GlassPanel::capsule(
        Rect::new(tab_r.x + 2.0 * s + tab_half * tab_slide, tab_r.y + 2.0 * s, tab_half, tab_h - 4.0 * s),
        (tab_h - 4.0 * s) * 0.5,
    );
    tab_pill.layer = UiLayer::Overlay;
    tab_pill.opacity = alpha;
    tab_pill.ior_strength = 1.22;
    tab_pill.shadow = 0.35;
    tab_pill.glow = pal.accent_glow;
    tab_pill.tint_rgba = pal.accent_pill;
    panels.push(tab_pill);

    let tab_gen_r = Rect::new(tab_r.x, tab_r.y, tab_w * 0.5, tab_h);
    let tab_abt_r = Rect::new(tab_r.x + tab_w * 0.5, tab_r.y, tab_w * 0.5, tab_h);
    for (r, txt, active, wid) in [
        (tab_gen_r, "常规", anim.settings_tab == 0, WidgetId::SettingsTabGeneral),
        (tab_abt_r, "关于", anim.settings_tab == 1, WidgetId::SettingsTabAbout),
    ] {
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: txt.to_string(),
            x: r.x,
            y: r.y + 7.0 * s,
            max_w: r.w,
            max_h: r.h,
            font_size: 12.5 * s,
            line_height: 17.0 * s,
            color: if active {
                [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
            } else {
                [ts[0], ts[1], ts[2], (230.0 * alpha) as u8]
            },
            bold: active,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion { id: wid, rect: r });
    }

    let close_sz = 30.0 * s;
    let close_r = Rect::new(card_r.x + cw - close_sz - 20.0 * s, head_y + 1.0 * s, close_sz, close_sz);
    let mut close_btn = GlassPanel::capsule(close_r, close_sz * 0.5);
    close_btn.layer = UiLayer::Overlay;
    close_btn.opacity = alpha;
    close_btn.hover = anim.hover_val(WidgetId::SettingsClose);
    close_btn.press = anim.press_val(WidgetId::SettingsClose);
    close_btn.shadow = 0.25;
    close_btn.icon = IconId::Close;
    close_btn.icon_scale = 0.38;
    close_btn.tint_rgba = pal.button;
    panels.push(close_btn);
    hits.push(HitRegion {
        id: WidgetId::SettingsClose,
        rect: close_r,
    });

    let body_x = card_r.x + 22.0 * s;
    let body_w = cw - 44.0 * s;
    let mut y = head_y + 48.0 * s;

    if anim.settings_tab == 0 {
        let row_h = 44.0 * s;
        let row_gap = 7.0 * s;

        let push_row_bg = |panels: &mut Vec<GlassPanel>, ry: f32| {
            let mut rp = GlassPanel::capsule(Rect::new(body_x, ry, body_w, row_h), 14.0 * s);
            rp.layer = UiLayer::Overlay;
            rp.opacity = alpha * 0.92;
            rp.blur_mix = 0.85;
            rp.shadow = 0.15;
            rp.tint_rgba = if pal.is_light {
                [0.98, 0.99, 1.0, 0.52]
            } else {
                [0.11, 0.14, 0.21, 0.34]
            };
            panels.push(rp);
        };
        let push_row_label = |labels: &mut Vec<TextLabel>, ry: f32, title: &str, desc: &str| {
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: title.to_string(),
                x: body_x + 14.0 * s,
                y: ry + 7.0 * s,
                max_w: body_w * 0.56,
                max_h: 18.0 * s,
                font_size: 13.0 * s,
                line_height: 17.0 * s,
                color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: None,
            });
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: desc.to_string(),
                x: body_x + 14.0 * s,
                y: ry + 24.0 * s,
                max_w: body_w * 0.56,
                max_h: 14.0 * s,
                font_size: 10.5 * s,
                line_height: 14.0 * s,
                color: [ts[0], ts[1], ts[2], (220.0 * alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: None,
            });
        };
        let push_seg_switch = |panels: &mut Vec<GlassPanel>,
                               labels: &mut Vec<TextLabel>,
                               hits: &mut Vec<HitRegion>,
                               wid: WidgetId,
                               rect: Rect,
                               left_lbl: &str,
                               right_lbl: &str,
                               is_right: bool| {
            let mut trk = GlassPanel::capsule(rect, rect.h * 0.5);
            trk.layer = UiLayer::Overlay;
            trk.opacity = alpha;
            trk.hover = anim.hover_val(wid);
            trk.press = anim.press_val(wid);
            trk.shadow = 0.18;
            trk.tint_rgba = pal.switch_track;
            panels.push(trk);

            let half = (rect.w - 4.0 * s) * 0.5;
            let th_x = rect.x + 2.0 * s + if is_right { half } else { 0.0 };
            let mut th = GlassPanel::capsule(
                Rect::new(th_x, rect.y + 2.0 * s, half, rect.h - 4.0 * s),
                (rect.h - 4.0 * s) * 0.5,
            );
            th.layer = UiLayer::Overlay;
            th.opacity = alpha;
            th.ior_strength = 1.22;
            th.shadow = 0.30;
            th.glow = if is_right { pal.accent_glow } else { 0.06 };
            th.tint_rgba = pal.accent_pill;
            panels.push(th);

            for (i, txt) in [left_lbl, right_lbl].iter().enumerate() {
                let active = (i == 1) == is_right;
                labels.push(TextLabel {
                    layer: UiLayer::Overlay,
                    text: (*txt).to_string(),
                    x: rect.x + 2.0 * s + (i as f32) * half,
                    y: rect.y + 6.0 * s,
                    max_w: half,
                    max_h: rect.h,
                    font_size: 11.0 * s,
                    line_height: 15.0 * s,
                    color: if active {
                        [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8]
                    } else {
                        [ts[0], ts[1], ts[2], (220.0 * alpha) as u8]
                    },
                    bold: active,
                    centered: true,
                    clip_bounds: None,
                });
            }
            hits.push(HitRegion { id: wid, rect });
        };

        let seg_w = 104.0 * s;
        let seg_h = 28.0 * s;
        let seg_x = body_x + body_w - seg_w - 12.0 * s;

        // 1. 深浅外观
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "外观模式", "白天与黑夜调色板即时切换");
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetToggleScheme,
            Rect::new(seg_x, y + 8.0 * s, seg_w, seg_h),
            "黑夜",
            "白天",
            anim.color_scheme == ColorScheme::Light,
        );
        y += row_h + row_gap;

        // 2. 玻璃主题
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "玻璃风格", "原生清透光学 / 糖果极光质感");
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetToggleTheme,
            Rect::new(seg_x, y + 8.0 * s, seg_w, seg_h),
            "原生",
            "糖果",
            anim.theme == GlassTheme::Candy,
        );
        y += row_h + row_gap;

        // 3. 切换波浪动效
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "切换波浪动效", "切换主题/日夜时触发全屏玻璃波浪");
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetToggleWave,
            Rect::new(seg_x, y + 8.0 * s, seg_w, seg_h),
            "关闭",
            "开启",
            cfg.wave_transition,
        );
        y += row_h + row_gap;

        // 4. 预选自动预览 + 时长 pill
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "预选自动预览", "停留卡片自动试播，划过不乱播");
        let dur_w = 56.0 * s;
        let prev_seg_w = 90.0 * s;
        let dur_r = Rect::new(body_x + body_w - dur_w - 12.0 * s, y + 8.0 * s, dur_w, seg_h);
        let mut dur_p = GlassPanel::capsule(dur_r, seg_h * 0.5);
        dur_p.layer = UiLayer::Overlay;
        dur_p.opacity = alpha;
        dur_p.hover = anim.hover_val(WidgetId::SetCyclePreviewDur);
        dur_p.press = anim.press_val(WidgetId::SetCyclePreviewDur);
        dur_p.shadow = 0.25;
        dur_p.tint_rgba = pal.button;
        panels.push(dur_p);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: format!("{}秒", cfg.preview_duration_secs),
            x: dur_r.x,
            y: dur_r.y + 6.0 * s,
            max_w: dur_r.w,
            max_h: dur_r.h,
            font_size: 11.5 * s,
            line_height: 15.0 * s,
            color: [tp[0], tp[1], tp[2], (245.0 * alpha) as u8],
            bold: true,
            centered: true,
            clip_bounds: None,
        });
        hits.push(HitRegion {
            id: WidgetId::SetCyclePreviewDur,
            rect: dur_r,
        });
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetTogglePreview,
            Rect::new(dur_r.x - prev_seg_w - 8.0 * s, y + 8.0 * s, prev_seg_w, seg_h),
            "关",
            "开",
            cfg.preview_enabled,
        );
        y += row_h + row_gap;

        // 5. 自动续播进度
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "断点续播", "再次打开视频时自动跳到上次进度");
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetToggleResume,
            Rect::new(seg_x, y + 8.0 * s, seg_w, seg_h),
            "关闭",
            "开启",
            cfg.resume_playback,
        );
        y += row_h + row_gap;

        // 6. 记住上次音量
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "记住音量", "重启播放器后保持上次调整的音量");
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetToggleRememberVol,
            Rect::new(seg_x, y + 8.0 * s, seg_w, seg_h),
            "关闭",
            "开启",
            cfg.remember_volume,
        );
        y += row_h + row_gap;

        // 7. 默认首页视图
        push_row_bg(&mut *panels, y);
        push_row_label(&mut *labels, y, "默认首页视图", "启动时打开效率网格或唱片氛围");
        push_seg_switch(
            &mut *panels,
            &mut *labels,
            &mut *hits,
            WidgetId::SetToggleDefaultHome,
            Rect::new(seg_x, y + 8.0 * s, seg_w, seg_h),
            "效率",
            "唱片",
            cfg.default_home_style == "vinyl",
        );
    } else {
        // About Page: Player info & Open Source Credits
        let hero_h = 84.0 * s;
        let mut about_hero = GlassPanel::capsule(Rect::new(body_x, y, body_w, hero_h), 18.0 * s);
        about_hero.layer = UiLayer::Overlay;
        about_hero.opacity = alpha;
        about_hero.blur_mix = 0.88;
        about_hero.glow = pal.accent_glow;
        about_hero.tint_rgba = pal.accent_pill;
        panels.push(about_hero);

        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: format!("LiquidPlayer v{}", env!("CARGO_PKG_VERSION")),
            x: body_x + 18.0 * s,
            y: y + 16.0 * s,
            max_w: body_w - 36.0 * s,
            max_h: 26.0 * s,
            font_size: 17.5 * s,
            line_height: 23.0 * s,
            color: [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (255.0 * alpha) as u8],
            bold: true,
            centered: false,
            clip_bounds: None,
        });
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: "纯 Rust 打造的液态玻璃媒体播放器 · 自动适配现代图形驱动（支持 DX12 / Metal / OpenGL 回退）".to_string(),
            x: body_x + 18.0 * s,
            y: y + 46.0 * s,
            max_w: body_w - 36.0 * s,
            max_h: 20.0 * s,
            font_size: 12.0 * s,
            line_height: 17.0 * s,
            color: [pal.text_on_accent[0], pal.text_on_accent[1], pal.text_on_accent[2], (225.0 * alpha) as u8],
            bold: false,
            centered: false,
            clip_bounds: None,
        });

        y += hero_h + 14.0 * s;
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: "开源组件与许可证声明".to_string(),
            x: body_x + 4.0 * s,
            y,
            max_w: body_w - 8.0 * s,
            max_h: 20.0 * s,
            font_size: 12.5 * s,
            line_height: 17.0 * s,
            color: [ts[0], ts[1], ts[2], (240.0 * alpha) as u8],
            bold: true,
            centered: false,
            clip_bounds: None,
        });
        y += 26.0 * s;

        let credits = [
            ("mpv / libmpv & FFmpeg", "LGPL-2.1 / GPL · 音视频硬解、色彩与字幕渲染核心"),
            ("bilalgursen / liquid-glass", "MIT · 液态玻璃折射、色散、Fresnel 光学与波浪时序"),
            ("Jakub Antalik (Distortion Waves)", "MIT · 主题切换波前折射扭曲着色器算法"),
            ("Noman Ijaz (glimm)", "MIT · 波浪渐变光带与自适应扩散着色器"),
            ("wgpu / winit / glyphon", "MIT / Apache-2.0 · 跨平台 GPU 合成与文字排版"),
        ];

        let item_h = 46.0 * s;
        for (name, desc) in credits {
            let mut cp = GlassPanel::capsule(Rect::new(body_x, y, body_w, item_h), 14.0 * s);
            cp.layer = UiLayer::Overlay;
            cp.opacity = alpha * 0.92;
            cp.blur_mix = 0.85;
            cp.shadow = 0.15;
            cp.tint_rgba = pal.button;
            panels.push(cp);

            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: name.to_string(),
                x: body_x + 14.0 * s,
                y: y + 7.0 * s,
                max_w: body_w - 28.0 * s,
                max_h: 18.0 * s,
                font_size: 12.5 * s,
                line_height: 17.0 * s,
                color: [tp[0], tp[1], tp[2], (255.0 * alpha) as u8],
                bold: true,
                centered: false,
                clip_bounds: None,
            });
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: desc.to_string(),
                x: body_x + 14.0 * s,
                y: y + 25.0 * s,
                max_w: body_w - 28.0 * s,
                max_h: 16.0 * s,
                font_size: 10.5 * s,
                line_height: 14.0 * s,
                color: [ts[0], ts[1], ts[2], (220.0 * alpha) as u8],
                bold: false,
                centered: false,
                clip_bounds: None,
            });
            y += item_h + 7.0 * s;
        }
    }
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
