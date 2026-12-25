//! Declarative immediate-retained hybrid UI builder for LiquidPlayer:
//! - Global top Liquid Glass capsule bar with `[效率视图 | 唱片氛围]` spring switch
//! - Mode A: High-efficiency responsive media grid with smooth wheel scrolling
//! - Mode B: QQ-Music inspired horizontal 3D CoverFlow vinyl stage with emerging spinning disc
//! - Mode C: Playback view with floating refracting Liquid Glass control capsule & slide-over playlist drawer

mod context_menu;
pub mod hit_test;
mod home;
pub mod palette;
mod player_bar;
mod settings;

pub use context_menu::{probe_media_details, MediaFileDetails};
pub use hit_test::*;
pub use palette::*;

use context_menu::{build_context_menu, build_media_info_backdrop, build_media_info_modal};
use home::{build_audio_vinyl_stage, build_efficiency_home, build_vinyl_coverflow};
use player_bar::{build_drawer_backdrop, build_playback_controls, build_playlist_drawer};
use settings::{build_settings_backdrop, build_settings_modal};

use crate::config::AppConfig;
use crate::library::{MediaItem, MediaKind};
use liquid_glass::{
    compute_aspect_fit, ColorScheme, CoverCard, GlassPanel, GlassTheme, IconId, Rect, Spring,
    Spring2D, SpringColor, SpringConfig, TextLabel, UiLayer,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LumaElem {
    TopTitle,
    TopBadge,
    TopThemeSwitch,
    SeekTimeLeft,
    SeekTimeRight,
    SpeedPill,
    HudToast,
}

#[allow(dead_code)]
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
    pub drawer_scroll: Spring,
    pub drawer_max_scroll: f32,
    pub settings_open: bool,
    pub settings_reveal: Spring,  // 0.0 = closed, 1.0 = open
    pub settings_tab: usize,      // 0 = General, 1 = About
    pub settings_tab_morph: Spring,
    pub settings_scroll: Spring,
    pub settings_max_scroll: f32,
    pub update_status: crate::updater::UpdateStatus,
    pub ctx_menu_open: bool,
    pub ctx_menu_item: Option<usize>,
    pub ctx_menu_pos: [f32; 2],
    pub ctx_menu_reveal: Spring,
    pub info_modal_open: bool,
    pub info_modal_reveal: Spring,
    pub info_modal_details: Option<MediaFileDetails>,
    pub mode_switch_rect: Option<Rect>,
    pub settings_tab_rect: Option<Rect>,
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
    magnet_springs: HashMap<WidgetId, Spring2D>,
    jelly_springs: HashMap<WidgetId, Spring2D>,
    flash_springs: HashMap<WidgetId, Spring>,
    switch_springs: HashMap<WidgetId, Spring>,
    widget_centers: HashMap<WidgetId, [f32; 2]>,
    elem_luma: HashMap<LumaElem, f32>,
    elem_rects: HashMap<LumaElem, Rect>,
    pub mouse_pos: [f32; 2],
    pub dpi_scale: f32,
    pub active_pressed: Option<WidgetId>,
    pub press_drag_origin: [f32; 2],
    pub dragging_switch: Option<WidgetId>,
    pub switch_drag_moved: f32,
    pub switch_drag_vel_x: f32,
    pub dragging_seek: bool,
    pub dragging_volume: bool,
    pub dragging_glass_opacity: bool,
    pub dragging_carousel: bool,
    pub carousel_drag_last_x: f32,
    pub carousel_drag_moved: f32,
    pub seek_preview_ratio: f32,
    pub seek_vel_x: f32,
    pub vol_vel_x: f32,
    pub glass_opacity_vel_x: f32,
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
            chrome_reveal: Spring::new(1.0, SpringConfig::BOUNCY),
            drawer_open: false,
            drawer_reveal: Spring::new(0.0, SpringConfig::EMERGE),
            drawer_scroll: Spring::new(0.0, SpringConfig::SCROLL),
            drawer_max_scroll: 0.0,
            settings_open: false,
            settings_reveal: Spring::new(0.0, SpringConfig::EMERGE),
            settings_tab: 0,
            settings_tab_morph: Spring::new(0.0, SpringConfig::BOUNCY),
            settings_scroll: Spring::new(0.0, SpringConfig::SCROLL),
            settings_max_scroll: 0.0,
            update_status: crate::updater::UpdateStatus::Idle,
            ctx_menu_open: false,
            ctx_menu_item: None,
            ctx_menu_pos: [0.0, 0.0],
            ctx_menu_reveal: Spring::new(0.0, SpringConfig::EMERGE),
            info_modal_open: false,
            info_modal_reveal: Spring::new(0.0, SpringConfig::EMERGE),
            info_modal_details: None,
            mode_switch_rect: None,
            settings_tab_rect: None,
            vinyl_spin_vel: Spring::new(0.0, SpringConfig { stiffness: 26.0, damping: 9.5 }),
            vinyl_spin_angle: 0.0,
            audio_cover_morph: Spring::new(1.0, SpringConfig::FLUID),
            carousel_pos: Spring::new(0.0, SpringConfig::CAROUSEL),
            selected_idx: 0,
            grid_scroll: Spring::new(0.0, SpringConfig::SCROLL),
            grid_max_scroll: 0.0,
            ambient_primary: SpringColor::new([0.20, 0.58, 0.96], SpringConfig::AMBIENT),
            ambient_secondary: SpringColor::new([0.52, 0.26, 0.90], SpringConfig::AMBIENT),
            toast_text: String::new(),
            toast_timer: 0.0,
            toast_reveal: Spring::new(0.0, SpringConfig::BOUNCY),
            hover_springs: HashMap::new(),
            press_springs: HashMap::new(),
            magnet_springs: HashMap::new(),
            jelly_springs: HashMap::new(),
            flash_springs: HashMap::new(),
            switch_springs: HashMap::new(),
            widget_centers: HashMap::new(),
            elem_luma: HashMap::new(),
            elem_rects: HashMap::new(),
            mouse_pos: [0.0, 0.0],
            dpi_scale: 1.0,
            active_pressed: None,
            press_drag_origin: [0.0, 0.0],
            dragging_switch: None,
            switch_drag_moved: 0.0,
            switch_drag_vel_x: 0.0,
            dragging_seek: false,
            dragging_volume: false,
            dragging_glass_opacity: false,
            dragging_carousel: false,
            carousel_drag_last_x: 0.0,
            carousel_drag_moved: 0.0,
            seek_preview_ratio: 0.0,
            seek_vel_x: 0.0,
            vol_vel_x: 0.0,
            glass_opacity_vel_x: 0.0,
        }
    }

    pub fn set_home_style(&mut self, style: HomeStyle) {
        if self.home_style != style {
            self.mode_switch.impulse(match style {
                HomeStyle::VinylFlow => 1.35,
                HomeStyle::Efficiency => -1.35,
            });
        }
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
        if open {
            self.drawer_open = false;
            self.drawer_reveal.set_target(0.0);
            self.close_context_menu();
            self.close_media_info();
        }
    }

    pub fn open_context_menu(&mut self, item_idx: usize, pos: [f32; 2]) {
        self.ctx_menu_open = true;
        self.ctx_menu_item = Some(item_idx);
        self.ctx_menu_pos = pos;
        self.ctx_menu_reveal.set_target(1.0);
        self.ctx_menu_reveal.impulse(2.2);
    }

    pub fn close_context_menu(&mut self) {
        if self.ctx_menu_open {
            self.ctx_menu_open = false;
            self.ctx_menu_reveal.set_target(0.0);
            self.ctx_menu_reveal.impulse(-1.4);
        }
    }

    pub fn open_media_info(&mut self, details: MediaFileDetails) {
        self.info_modal_details = Some(details);
        self.info_modal_open = true;
        self.info_modal_reveal.set_target(1.0);
        self.info_modal_reveal.impulse(2.0);
        self.drawer_open = false;
        self.drawer_reveal.set_target(0.0);
        self.settings_open = false;
        self.settings_reveal.set_target(0.0);
        self.close_context_menu();
    }

    pub fn close_media_info(&mut self) {
        if self.info_modal_open {
            self.info_modal_open = false;
            self.info_modal_reveal.set_target(0.0);
            self.info_modal_reveal.impulse(-1.6);
        }
    }

    pub fn set_switch_drag(&mut self, id: WidgetId, ratio: f32) {
        let clamped = ratio.clamp(0.0, 1.0);
        let prev = self.get_switch_current(id);
        let delta = clamped - prev;
        self.switch_drag_vel_x = (self.switch_drag_vel_x * 0.45 + delta * 18.0).clamp(-1.0, 1.0);
        match id {
            WidgetId::TopThemeToggle => {
                self.theme_morph.value = clamped;
                self.theme_morph.target = clamped;
                self.theme_morph.velocity = delta * 12.0;
            }
            WidgetId::TopSchemeToggle => {
                self.scheme_morph.value = clamped;
                self.scheme_morph.target = clamped;
                self.scheme_morph.velocity = delta * 12.0;
            }
            WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl => {
                self.mode_switch.value = clamped;
                self.mode_switch.target = clamped;
                self.mode_switch.velocity = delta * 12.0;
            }
            WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout => {
                self.settings_tab_morph.value = clamped;
                self.settings_tab_morph.target = clamped;
                self.settings_tab_morph.velocity = delta * 12.0;
            }
            _ => {
                let sp = self
                    .switch_springs
                    .entry(id)
                    .or_insert_with(|| Spring::new(clamped, SpringConfig::BOUNCY));
                sp.value = clamped;
                sp.target = clamped;
                sp.velocity = delta * 12.0;
            }
        }
    }

    pub fn get_switch_current(&self, id: WidgetId) -> f32 {
        match id {
            WidgetId::TopThemeToggle => self.theme_morph.value,
            WidgetId::TopSchemeToggle => self.scheme_morph.value,
            WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl => self.mode_switch.value,
            WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout => self.settings_tab_morph.value,
            _ => self.switch_springs.get(&id).map(|s| s.value).unwrap_or(0.0),
        }
    }

    pub fn snap_switch_target(&mut self, id: WidgetId, target: f32) {
        let dir = (target - self.get_switch_current(id)).signum();
        match id {
            WidgetId::TopThemeToggle => {
                self.theme_morph.set_target(target);
                self.theme_morph.impulse(dir * 2.0);
            }
            WidgetId::TopSchemeToggle => {
                self.scheme_morph.set_target(target);
                self.scheme_morph.impulse(dir * 2.0);
            }
            WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl => {
                self.mode_switch.set_target(target);
                self.mode_switch.impulse(dir * 1.8);
            }
            WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout => {
                self.settings_tab_morph.set_target(target);
                self.settings_tab_morph.impulse(dir * 1.8);
            }
            _ => {
                let sp = self
                    .switch_springs
                    .entry(id)
                    .or_insert_with(|| Spring::new(target, SpringConfig::BOUNCY));
                sp.set_target(target);
                sp.impulse(dir * 2.2);
            }
        }
    }

    pub fn set_settings_tab(&mut self, tab: usize) {
        self.settings_tab = tab.min(1);
        self.settings_tab_morph.set_target(self.settings_tab as f32);
        self.settings_tab_morph.impulse(if self.settings_tab == 1 { 2.2 } else { -2.2 });
        self.settings_scroll.set_target(0.0);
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
        sp.value = 1.0;
        sp.impulse(2.8);

        let j = self
            .jelly_springs
            .entry(id)
            .or_insert_with(|| Spring2D::new(0.0, 0.0, SpringConfig::BOUNCY));
        j.x.impulse(0.75);
        j.y.impulse(-0.55);

        let fl = self
            .flash_springs
            .entry(id)
            .or_insert_with(|| Spring::new(0.0, SpringConfig::BOUNCY));
        fl.set_target(0.0);
        fl.value = 1.0;
        fl.impulse(1.8);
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
        if !self.drawer_scroll.is_settled(1e-2) {
            self.drawer_scroll.step(dt);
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
        if !self.settings_scroll.is_settled(1e-2) {
            self.settings_scroll.step(dt);
            animating = true;
        }
        if !self.ctx_menu_reveal.is_settled(1e-3) {
            self.ctx_menu_reveal.step(dt);
            animating = true;
        }
        if !self.info_modal_reveal.is_settled(1e-3) {
            self.info_modal_reveal.step(dt);
            animating = true;
        }
        self.switch_drag_vel_x *= (1.0 - dt * 12.0).max(0.0);
        if self.switch_drag_vel_x.abs() > 0.01 {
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
            let target = if Some(id) == hovered_id || Some(id) == self.active_pressed { 1.0 } else { 0.0 };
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

        self.seek_vel_x *= (1.0 - dt * 12.0).max(0.0);
        self.vol_vel_x *= (1.0 - dt * 12.0).max(0.0);
        if self.seek_vel_x.abs() > 0.01 || self.vol_vel_x.abs() > 0.01 {
            animating = true;
        }

        // Step magnetic hover pull springs (2.5*s ~ 4.0*s toward cursor for buttons/capsules)
        let s = self.dpi_scale.clamp(1.0, 2.5);
        if let Some(hid) = hovered_id {
            let allow_magnet = !matches!(
                hid,
                WidgetId::SettingsBackdrop
                    | WidgetId::SettingsCardBody
                    | WidgetId::SeekBar
                    | WidgetId::VolumeBar
                    | WidgetId::GridCard(_)
                    | WidgetId::VinylCard(_)
            );
            if allow_magnet && self.widget_centers.contains_key(&hid) {
                self.magnet_springs
                    .entry(hid)
                    .or_insert_with(|| Spring2D::new(0.0, 0.0, SpringConfig::BOUNCY));
            }
        }
        for (&id, sp2) in self.magnet_springs.iter_mut() {
            let target = if Some(id) == hovered_id || Some(id) == self.active_pressed {
                if let Some(&center) = self.widget_centers.get(&id) {
                    let dx = self.mouse_pos[0] - center[0];
                    let dy = self.mouse_pos[1] - center[1];
                    let dist = (dx * dx + dy * dy).sqrt().max(1.0);
                    let pull = (dist / (22.0 * s)).clamp(0.0, 1.0) * if Some(id) == self.active_pressed { 6.8 * s } else { 3.2 * s };
                    [dx / dist * pull, dy / dist * pull]
                } else {
                    [0.0, 0.0]
                }
            } else {
                [0.0, 0.0]
            };
            sp2.set_target(target[0], target[1]);
            if !sp2.is_settled(1e-2) {
                sp2.step(dt);
                animating = true;
            }
        }

        // Step click jelly squash-stretch & highlight flash springs
        // Live press-drag glass deformation: holding & dragging a button stretches glass toward cursor
        if let Some(pid) = self.active_pressed {
            let drag_dx = (self.mouse_pos[0] - self.press_drag_origin[0]) / (30.0 * s).max(1.0);
            let drag_dy = (self.mouse_pos[1] - self.press_drag_origin[1]) / (30.0 * s).max(1.0);
            let jsp = self
                .jelly_springs
                .entry(pid)
                .or_insert_with(|| Spring2D::new(0.0, 0.0, SpringConfig::BOUNCY));
            jsp.set_target(drag_dx.clamp(-0.85, 0.85), drag_dy.clamp(-0.85, 0.85));
        }
        for (&id, sp2) in self.jelly_springs.iter_mut() {
            if Some(id) != self.active_pressed { sp2.set_target(0.0, 0.0); }
            if !sp2.is_settled(1e-3) { sp2.step(dt); animating = true; }
        }
        for sp in self.switch_springs.values_mut() {
            if !sp.is_settled(1e-3) {
                sp.step(dt);
                animating = true;
            }
        }
        for sp in self.flash_springs.values_mut() {
            sp.set_target(0.0);
            if !sp.is_settled(1e-3) {
                sp.step(dt);
                animating = true;
            }
        }

        animating
    }

    pub fn sync_hit_centers(&mut self, hits: &[HitRegion]) {
        self.widget_centers.clear();
        for h in hits {
            self.widget_centers.insert(
                h.id,
                [h.rect.x + h.rect.w * 0.5, h.rect.y + h.rect.h * 0.5],
            );
        }
    }

    pub(super) fn magnet_rect(&self, id: WidgetId, r: Rect) -> Rect {
        if let Some(m) = self.magnet_springs.get(&id) {
            Rect::new(r.x + m.x.value, r.y + m.y.value, r.w, r.h)
        } else {
            r
        }
    }

    pub(super) fn jelly_vel(&self, id: WidgetId) -> [f32; 2] {
        self.jelly_springs
            .get(&id)
            .map(|j| [j.x.value.clamp(-1.0, 1.0), j.y.value.clamp(-1.0, 1.0)])
            .unwrap_or([0.0, 0.0])
    }

    pub(super) fn switch_val(&mut self, id: WidgetId, target: f32) -> f32 {
        let sp = self
            .switch_springs
            .entry(id)
            .or_insert_with(|| Spring::new(target, SpringConfig::BOUNCY));
        if self.dragging_switch == Some(id) {
            return sp.value;
        }
        if (sp.target - target).abs() > 1e-4 {
            let dir = (target - sp.value).signum();
            sp.set_target(target);
            sp.impulse(dir * 2.1);
        }
        sp.value
    }

    pub(super) fn switch_vel(&self, id: WidgetId) -> f32 {
        self.switch_springs
            .get(&id)
            .map(|s| (s.velocity * 0.14).clamp(-1.0, 1.0))
            .unwrap_or(0.0)
    }

    pub(super) fn flash_val(&self, id: WidgetId) -> f32 {
        self.flash_springs
            .get(&id)
            .map(|f| f.value.clamp(0.0, 1.2))
            .unwrap_or(0.0)
    }

    pub fn update_video_elem_lumas(
        &mut self,
        dt: f32,
        is_video_playing: bool,
        sample_fn: impl Fn(Rect) -> Option<f32>,
    ) {
        if !is_video_playing {
            self.elem_luma.clear();
            return;
        }
        let alpha = 1.0 - (-dt.max(0.0) * 14.0).exp();
        let rects: Vec<(LumaElem, Rect)> = self.elem_rects.iter().map(|(&k, &v)| (k, v)).collect();
        for (elem, rect) in rects {
            if let Some(raw) = sample_fn(rect) {
                self.elem_luma
                    .entry(elem)
                    .and_modify(|v| *v += (raw - *v) * alpha)
                    .or_insert(raw);
            }
        }
    }

    pub(super) fn elem_text_rgb(
        &mut self,
        elem: LumaElem,
        rect: Rect,
        fallback: [u8; 3],
        secondary: bool,
        is_video_playing: bool,
    ) -> [u8; 3] {
        self.elem_rects.insert(elem, rect);
        if !is_video_playing {
            return fallback;
        }
        let luma = self.elem_luma.get(&elem).copied().unwrap_or_else(|| {
            let p = self.ambient_primary.value();
            let s = self.ambient_secondary.value();
            0.5 * (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
                + 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2])
        });
        let t = ((luma - 0.46) / (0.62 - 0.46)).clamp(0.0, 1.0);
        let dark_ink = t * t * (3.0 - 2.0 * t);
        let (light_c, dark_c): ([f32; 3], [f32; 3]) = if secondary {
            ([222.0, 230.0, 244.0], [48.0, 56.0, 70.0])
        } else {
            ([248.0, 250.0, 255.0], [18.0, 21.0, 28.0])
        };
        [
            (light_c[0] + (dark_c[0] - light_c[0]) * dark_ink).round() as u8,
            (light_c[1] + (dark_c[1] - light_c[1]) * dark_ink).round() as u8,
            (light_c[2] + (dark_c[2] - light_c[2]) * dark_ink).round() as u8,
        ]
    }

    pub(super) fn adaptive_text_rgb(&self, fallback: [u8; 3], is_video_playing: bool) -> [u8; 3] {
        if !is_video_playing {
            return fallback;
        }
        let p = self.ambient_primary.value();
        let s = self.ambient_secondary.value();
        let luma = 0.5
            * (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
                + 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2]);
        let t = ((luma - 0.45) / (0.62 - 0.45)).clamp(0.0, 1.0);
        let dark_ink = t * t * (3.0 - 2.0 * t);
        let r = 248.0 + (20.0 - 248.0) * dark_ink;
        let g = 250.0 + (23.0 - 250.0) * dark_ink;
        let b = 255.0 + (28.0 - 255.0) * dark_ink;
        [r.round() as u8, g.round() as u8, b.round() as u8]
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

    let settings_t = anim.settings_reveal.value.clamp(0.0, 1.15);
    let drawer_t = anim.drawer_reveal.value.clamp(0.0, 1.12);
    let info_modal_t = anim.info_modal_reveal.value.clamp(0.0, 1.15);
    let modal_t = settings_t.max(info_modal_t);
    // Right-hand Playlist Queue Drawer keeps Top Navigation Bar and Bottom Playback Controls visible.
    let bg_ui_fade = (1.0 - modal_t * 1.8).clamp(0.0, 1.0);

    // =========================================================================
    // 1. HOME VIEWS OR AUDIO VINYL STAGE
    // =========================================================================
    if anim.page == AppPage::Home {
        let mode_t = anim.mode_switch.value;
        let eff_alpha = mode_t;
        let vinyl_alpha = mode_t;

        if mode_t < 0.995 {
            build_efficiency_home(
                win_w,
                win_h,
                s,
                eff_alpha,
                bg_ui_fade,
                anim,
                items,
                preview_video_idx,
                &mut cards,
                &mut panels,
                &mut labels,
                &mut hits,
            );
        }

        if mode_t > 0.005 {
            build_vinyl_coverflow(
                win_w,
                win_h,
                s,
                vinyl_alpha,
                bg_ui_fade,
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

    // Push DrawerBackdrop hit BEFORE top/bottom bars so clicking outside closes drawer
    // while TopPlaylistToggle and playback controls remain directly clickable.
    if drawer_t > 0.01 && !anim.settings_open && !anim.info_modal_open {
        if anim.drawer_open {
            hits.retain(|h| {
                !matches!(
                    h.id,
                    WidgetId::GridCard(_)
                        | WidgetId::VinylCard(_)
                        | WidgetId::HeroOpenVideo
                        | WidgetId::HeroOpenFolder
                        | WidgetId::VinylPlayCurrent
                )
            });
        }
        build_drawer_backdrop(win_w, win_h, drawer_t, anim, &mut panels, &mut hits);
    }

    // =========================================================================
    // 2. PLAYBACK BOTTOM FLOATING LIQUID GLASS CAPSULE
    // =========================================================================
    if anim.page == AppPage::Playing && chrome_alpha > 0.01 && bg_ui_fade > 0.01 {
        build_playback_controls(
            win_w,
            win_h,
            s,
            chrome_t,
            chrome_alpha * bg_ui_fade,
            is_audio_only,
            anim,
            playback,
            &mut panels,
            &mut labels,
            &mut hits,
        );
    }

    // =========================================================================
    // 4. GLOBAL TOP LIQUID GLASS NAVIGATION BAR
    // =========================================================================
    let top_y_offset = (1.0 - chrome_t) * (-68.0 * s);
    let top_scale = if anim.page == AppPage::Playing {
        0.94 + 0.06 * chrome_t
    } else {
        1.0
    };
    let top_margin_x = 18.0 * s;
    let base_top_w = (win_w - top_margin_x * 2.0).max(320.0);
    let base_top_h = 50.0 * s;
    let scaled_top_w = base_top_w * top_scale;
    let scaled_top_h = base_top_h * top_scale;
    let top_bar_rect = Rect::new(
        top_margin_x + (base_top_w - scaled_top_w) * 0.5,
        14.0 * s + top_y_offset + (base_top_h - scaled_top_h) * 0.5,
        scaled_top_w,
        scaled_top_h,
    );

    if chrome_alpha > 0.01 && bg_ui_fade > 0.01 {
        let chrome_alpha = chrome_alpha * bg_ui_fade;
        let pal = theme_palette(anim.theme, anim.color_scheme);
        let is_video_playing = anim.page == AppPage::Playing && !is_audio_only;
        let tp = anim.adaptive_text_rgb(pal.text_primary, is_video_playing);
        let ts = pal.text_secondary;
        let badge_col = anim.adaptive_text_rgb(pal.badge_text, is_video_playing);
        let mut bar_panel = GlassPanel::capsule(top_bar_rect, top_bar_rect.h * 0.5);
        bar_panel.layer = UiLayer::Overlay;
        bar_panel.z_order = 2;
        bar_panel.nav_flow = true;
        bar_panel.opacity = chrome_alpha;
        bar_panel.blur_mix = 0.50;
        bar_panel.ior_strength = if pal.is_native { 1.15 } else { 1.05 };
        bar_panel.tint_rgba = pal.top_bar;
        panels.push(bar_panel);

        // Left section: Brand badge or Back-to-Library icon button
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
        } else {
            // Back to library pure vector icon capsule button
            let back_rect = Rect::new(
                top_bar_rect.x + 10.0 * s,
                top_bar_rect.y + 7.0 * s,
                36.0 * s,
                36.0 * s,
            );
            let hv = anim.hover_val(WidgetId::TopBackHome);
            let pv = anim.press_val(WidgetId::TopBackHome);
            let jv = anim.jelly_vel(WidgetId::TopBackHome);
            let fv = anim.flash_val(WidgetId::TopBackHome);
            let mut back_btn = GlassPanel::capsule(
                anim.magnet_rect(WidgetId::TopBackHome, back_rect),
                18.0 * s,
            );
            back_btn.layer = UiLayer::Overlay;
            back_btn.z_order = 3;
            back_btn.opacity = chrome_alpha;
            back_btn.hover = hv;
            back_btn.press = pv;
            back_btn.glow = fv * 0.85;
            back_btn.vel_x = jv[0];
            back_btn.vel_y = jv[1];
            back_btn.shadow = 0.35;
            back_btn.tint_rgba = pal.button;
            back_btn.icon = IconId::Back;
            back_btn.icon_scale = 0.44;
            panels.push(back_btn);
            hits.push(HitRegion {
                id: WidgetId::TopBackHome,
                rect: back_rect,
            });

            // Active media title + live hardware/HDR/Dolby Vision badge
            let title_str = if playback.media_title.is_empty() {
                crate::i18n::tr("正在播放", "Now Playing")
            } else {
                playback.media_title.as_str()
            };
            let badge_str = if is_audio_only {
                active_item
                    .and_then(|it| it.path.extension())
                    .map(|e| {
                        format!(
                            "{} · {}",
                            crate::i18n::tr("音频", "Audio"),
                            e.to_string_lossy().to_uppercase()
                        )
                    })
                    .unwrap_or_else(|| crate::i18n::tr("纯音频", "Audio").to_string())
            } else {
                playback.tech_badge()
            };
            let badge_w = if badge_str.is_empty() {
                0.0
            } else {
                ((badge_str.chars().count() as f32) * 7.6 + 24.0).clamp(88.0, 220.0) * s
            };
            let right_controls_reserve = 382.0 * s + badge_w;
            let max_title_w = (top_bar_rect.w - right_controls_reserve - 66.0 * s).max(80.0 * s);
            let title_r = Rect::new(
                back_rect.x + back_rect.w + 14.0 * s,
                top_bar_rect.y + 14.0 * s,
                max_title_w,
                24.0 * s,
            );
            let title_rgb = anim.elem_text_rgb(LumaElem::TopTitle, title_r, pal.text_primary, false, is_video_playing);
            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: truncate_middle_for_width(title_str, max_title_w, 14.5 * s),
                x: title_r.x,
                y: title_r.y,
                max_w: title_r.w,
                max_h: title_r.h,
                font_size: 14.5 * s,
                line_height: 20.0 * s,
                color: [title_rgb[0], title_rgb[1], title_rgb[2], (245.0 * chrome_alpha) as u8],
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
                b_panel.z_order = 3;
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
                let b_col = anim.elem_text_rgb(LumaElem::TopBadge, badge_rect, badge_col, false, is_video_playing);
                labels.push(TextLabel {
                    layer: UiLayer::Overlay,
                    text: badge_str,
                    x: badge_rect.x,
                    y: badge_rect.y + 5.0 * s,
                    max_w: badge_rect.w,
                    max_h: badge_rect.h,
                    font_size: 11.0 * s,
                    line_height: 15.0 * s,
                    color: [b_col[0], b_col[1], b_col[2], (245.0 * chrome_alpha) as u8],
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
            anim.mode_switch_rect = Some(sw_rect);
            let mut track = GlassPanel::capsule(sw_rect, 18.0 * s);
            track.layer = UiLayer::Overlay;
            track.z_order = 3;
            track.shadow = 0.25;
            track.tint_rgba = pal.switch_track;
            panels.push(track);

            // Sliding liquid indicator droplet driven by `mode_switch` RK4 spring (draggable!)
            let half_w = (sw_w - 6.0 * s) * 0.5;
            let slide_t = anim.mode_switch.value;
            let mode_dragging = matches!(
                anim.dragging_switch,
                Some(WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl)
            );
            let mode_hv = anim.hover_val(WidgetId::TopModeEfficiency).max(anim.hover_val(WidgetId::TopModeVinyl));
            let mode_pv = anim.press_val(WidgetId::TopModeEfficiency).max(anim.press_val(WidgetId::TopModeVinyl));
            let mode_fv = anim.flash_val(WidgetId::TopModeEfficiency).max(anim.flash_val(WidgetId::TopModeVinyl));
            let pill_x = sw_rect.x + 3.0 * s + half_w * slide_t;
            let active_pill_rect = Rect::new(pill_x, sw_rect.y + 3.0 * s, half_w, sw_h - 6.0 * s);
            let mut active_pill = GlassPanel::capsule(active_pill_rect, 15.0 * s);
            active_pill.layer = UiLayer::Overlay;
            active_pill.z_order = 4;
            active_pill.ior_strength = 1.25;
            active_pill.hover = if mode_dragging { 1.0 } else { mode_hv };
            active_pill.press = if mode_dragging { 1.0 } else { mode_pv };
            active_pill.liquid_knob = mode_dragging || mode_pv > 0.08;
            active_pill.vel_x = if mode_dragging {
                anim.switch_drag_vel_x
            } else {
                (anim.mode_switch.velocity * 0.14).clamp(-1.0, 1.0)
            };
            active_pill.glow = pal.accent_glow + mode_fv * 0.85 + if mode_dragging { 0.55 } else { 0.0 };
            active_pill.shadow = 0.45;
            active_pill.tint_rgba = pal.accent_pill;
            panels.push(active_pill);

            let left_hit = Rect::new(sw_rect.x, sw_rect.y, sw_w * 0.5, sw_h);
            let right_hit = Rect::new(sw_rect.x + sw_w * 0.5, sw_rect.y, sw_w * 0.5, sw_h);

            labels.push(TextLabel {
                layer: UiLayer::Overlay,
                text: crate::i18n::tr("效率视图", "Grid").to_string(),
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
                text: crate::i18n::tr("唱片氛围", "Vinyl").to_string(),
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
            let jv = anim.jelly_vel(wid);
            let fv = anim.flash_val(wid);
            let mut b = GlassPanel::capsule(anim.magnet_rect(wid, r), btn_sz * 0.5);
            b.layer = UiLayer::Overlay;
            b.z_order = 3;
            b.opacity = chrome_alpha;
            b.hover = hv;
            b.press = pv;
            b.glow = fv * 0.85;
            b.vel_x = jv[0];
            b.vel_y = jv[1];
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
            if wid == WidgetId::TopSettingsToggle
                && matches!(anim.update_status, crate::updater::UpdateStatus::Available(_))
            {
                let dot_sz = 7.0 * s;
                let mut dot = GlassPanel::capsule(
                    Rect::new(r.x + r.w - dot_sz * 0.85, r.y + dot_sz * 0.05, dot_sz, dot_sz),
                    dot_sz * 0.5,
                );
                dot.layer = UiLayer::Overlay;
                dot.z_order = 4;
                dot.opacity = chrome_alpha;
                dot.shadow = 0.0;
                dot.glow = 0.72;
                dot.tint_rgba = [0.22, 0.62, 1.0, 0.96];
                panels.push(dot);
            }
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
        theme_track.z_order = 3;
        theme_track.opacity = chrome_alpha;
        theme_track.hover = thv;
        theme_track.press = tpv;
        theme_track.shadow = 0.20;
        theme_track.tint_rgba = pal.switch_track;
        panels.push(theme_track);

        let th_slide = anim.theme_morph.value.clamp(0.0, 1.0);
        let th_dragging = anim.dragging_switch == Some(WidgetId::TopThemeToggle);
        let th_fv = anim.flash_val(WidgetId::TopThemeToggle);
        let th_half = (theme_w - 4.0 * s) * 0.5;
        let th_thumb_r = Rect::new(
            theme_r.x + 2.0 * s + th_half * th_slide,
            theme_r.y + 2.0 * s,
            th_half,
            sw_h - 4.0 * s,
        );
        let mut th_thumb = GlassPanel::capsule(th_thumb_r, (sw_h - 4.0 * s) * 0.5);
        th_thumb.layer = UiLayer::Overlay;
        th_thumb.z_order = 4;
        th_thumb.opacity = chrome_alpha;
        th_thumb.hover = if th_dragging { 1.0 } else { thv };
        th_thumb.press = if th_dragging { 1.0 } else { tpv };
        th_thumb.liquid_knob = th_dragging || tpv > 0.08;
        th_thumb.vel_x = if th_dragging {
            anim.switch_drag_vel_x
        } else {
            (anim.theme_morph.velocity * 0.14).clamp(-1.0, 1.0)
        };
        th_thumb.ior_strength = 1.25;
        th_thumb.shadow = 0.35;
        th_thumb.glow = pal.accent_glow + th_fv * 0.85 + if th_dragging { 0.55 } else { 0.0 };
        th_thumb.tint_rgba = if anim.theme == GlassTheme::Candy {
            [0.38, 0.62, 1.0, 0.42]
        } else {
            pal.accent_pill
        };
        panels.push(th_thumb);

        let th_left_r = Rect::new(theme_r.x + 2.0 * s, theme_r.y, th_half, sw_h);
        let th_right_r = Rect::new(theme_r.x + 2.0 * s + th_half, theme_r.y, th_half, sw_h);
        let th_active_rgb = anim.elem_text_rgb(LumaElem::TopThemeSwitch, theme_r, pal.text_on_accent, false, is_video_playing);
        let th_inactive_rgb = anim.elem_text_rgb(LumaElem::TopThemeSwitch, theme_r, ts, true, is_video_playing);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: crate::i18n::tr("原生", "Native").to_string(),
            x: th_left_r.x,
            y: th_left_r.y + 6.0 * s,
            max_w: th_left_r.w,
            max_h: th_left_r.h,
            font_size: 11.0 * s,
            line_height: 15.0 * s,
            color: if anim.theme == GlassTheme::LiquidNative {
                [th_active_rgb[0], th_active_rgb[1], th_active_rgb[2], (255.0 * chrome_alpha) as u8]
            } else {
                [th_inactive_rgb[0], th_inactive_rgb[1], th_inactive_rgb[2], (235.0 * chrome_alpha) as u8]
            },
            bold: anim.theme == GlassTheme::LiquidNative,
            centered: true,
            clip_bounds: None,
        });
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: crate::i18n::tr("糖果", "Candy").to_string(),
            x: th_right_r.x,
            y: th_right_r.y + 6.0 * s,
            max_w: th_right_r.w,
            max_h: th_right_r.h,
            font_size: 11.0 * s,
            line_height: 15.0 * s,
            color: if anim.theme == GlassTheme::Candy {
                [th_active_rgb[0], th_active_rgb[1], th_active_rgb[2], (255.0 * chrome_alpha) as u8]
            } else {
                [th_inactive_rgb[0], th_inactive_rgb[1], th_inactive_rgb[2], (235.0 * chrome_alpha) as u8]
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
        scheme_track.z_order = 3;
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
        let sc_dragging = anim.dragging_switch == Some(WidgetId::TopSchemeToggle);
        let sc_fv = anim.flash_val(WidgetId::TopSchemeToggle);
        let mut scheme_knob = GlassPanel::capsule(knob_r, knob_sz * 0.5);
        scheme_knob.layer = UiLayer::Overlay;
        scheme_knob.z_order = 4;
        scheme_knob.opacity = chrome_alpha;
        scheme_knob.hover = if sc_dragging { 1.0 } else { shv };
        scheme_knob.press = if sc_dragging { 1.0 } else { spv };
        scheme_knob.liquid_knob = sc_dragging || spv > 0.08;
        scheme_knob.vel_x = if sc_dragging {
            anim.switch_drag_vel_x
        } else {
            (anim.scheme_morph.velocity * 0.14).clamp(-1.0, 1.0)
        };
        scheme_knob.ior_strength = 1.25;
        scheme_knob.shadow = 0.38;
        scheme_knob.glow = 0.14 + morph_bump * 0.25 + sc_fv * 0.85 + if sc_dragging { 0.55 } else { 0.0 };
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
    // 5. SECONDARY MENUS WITH REAL-TIME GAUSSIAN BLUR BACKDROP
    //    (Playlist Drawer / Settings Modal / Media Details Modal)
    // =========================================================================
    if drawer_t > 0.01 && !anim.settings_open && !anim.info_modal_open {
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

    if settings_t > 0.01 {
        if anim.settings_open {
            hits.clear();
        }
        build_settings_backdrop(win_w, win_h, settings_t, anim, &mut panels, &mut hits);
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

    if info_modal_t > 0.01 {
        if let Some(ref details) = anim.info_modal_details {
            if anim.info_modal_open {
                hits.clear();
            }
            build_media_info_backdrop(win_w, win_h, info_modal_t, anim, &mut panels, &mut hits);
            build_media_info_modal(
                win_w,
                win_h,
                s,
                info_modal_t,
                anim,
                details,
                &mut panels,
                &mut labels,
                &mut hits,
            );
        }
    }

    let ctx_menu_t = anim.ctx_menu_reveal.value.clamp(0.0, 1.15);
    if ctx_menu_t > 0.01 && !anim.settings_open && !anim.drawer_open && !anim.info_modal_open {
        let is_audio = anim
            .ctx_menu_item
            .and_then(|i| items.get(i))
            .map(|it| it.kind == MediaKind::Audio)
            .unwrap_or(false);
        build_context_menu(
            win_w,
            win_h,
            s,
            ctx_menu_t,
            anim,
            is_audio,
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
        let (tx, ty, toast_z) = if modal_t > 0.05 {
            (
                (win_w - tw - 22.0 * s).max(16.0 * s),
                win_h - th - 20.0 * s + (1.0 - toast_t) * 16.0 * s,
                7,
            )
        } else {
            (
                (win_w - tw) * 0.5,
                74.0 * s - (1.0 - toast_t) * 22.0 * s,
                6,
            )
        };
        let trect = Rect::new(tx, ty, tw, th);
        let mut toast_panel = GlassPanel::capsule(trect, 19.0 * s);
        toast_panel.layer = UiLayer::Overlay;
        toast_panel.z_order = toast_z;
        toast_panel.opacity = toast_t.clamp(0.0, 1.0);
        toast_panel.ior_strength = 1.2;
        toast_panel.glow = pal.hud_glow;
        toast_panel.tint_rgba = pal.hud_toast;
        panels.push(toast_panel);

        let is_video_playing = anim.page == AppPage::Playing && !is_audio_only;
        let toast_rgb = anim.elem_text_rgb(LumaElem::HudToast, trect, pal.text_primary, false, is_video_playing);
        labels.push(TextLabel {
            layer: UiLayer::Overlay,
            text: anim.toast_text.clone(),
            x: trect.x,
            y: trect.y + 9.0 * s,
            max_w: trect.w,
            max_h: trect.h,
            font_size: 13.0 * s,
            line_height: 18.0 * s,
            color: [toast_rgb[0], toast_rgb[1], toast_rgb[2], (255.0 * toast_t.clamp(0.0, 1.0)) as u8],
            bold: true,
            centered: true,
            clip_bounds: None,
        });
    }

    let content_clip_y = if anim.page == AppPage::Home && anim.home_style == HomeStyle::Efficiency {
        0 // Full-bleed under-bar scroll so Home covers bend & disperse underneath the top Liquid Glass bar
    } else {
        0
    };

    anim.sync_hit_centers(&hits);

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
