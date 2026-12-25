use super::{LiquidPlayerApp, SPEED_PRESETS};
use crate::ui::{probe_media_details, HomeStyle, WidgetId};
use liquid_glass::hit_test_resize_border;
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, ResizeDirection};

impl LiquidPlayerApp {
    pub(super) fn trigger_update_check(&mut self, silent: bool) {
        if matches!(self.anim.update_status, crate::updater::UpdateStatus::Checking) {
            return;
        }
        self.anim.update_status = crate::updater::UpdateStatus::Checking;
        crate::updater::spawn_update_check(
            self.config.custom_update_url.clone(),
            silent,
            self.event_proxy.clone(),
        );
    }

    pub(super) fn handle_widget_click(&mut self, id: WidgetId, event_loop: &ActiveEventLoop) {
        self.anim.pulse_press(id);
        match id {
            WidgetId::TopModeEfficiency => {
                self.anim.set_home_style(HomeStyle::Efficiency);
            }
            WidgetId::TopModeVinyl => {
                self.anim.set_home_style(HomeStyle::VinylFlow);
            }
            WidgetId::TopSchemeToggle => {
                self.apply_scheme_toggle(WidgetId::TopSchemeToggle);
            }
            WidgetId::TopThemeToggle => {
                self.apply_theme_toggle(WidgetId::TopThemeToggle);
            }
            WidgetId::TopSettingsToggle => {
                self.anim.set_settings_open(!self.anim.settings_open);
            }
            WidgetId::SettingsBackdrop | WidgetId::SettingsClose => {
                self.anim.set_settings_open(false);
            }
            WidgetId::SettingsCardBody => {}
            WidgetId::SettingsTabGeneral => {
                self.anim.set_settings_tab(0);
            }
            WidgetId::SettingsTabAbout => {
                self.anim.set_settings_tab(1);
            }
            WidgetId::SetToggleScheme => {
                self.apply_scheme_toggle(WidgetId::SetToggleScheme);
            }
            WidgetId::SetToggleTheme => {
                self.apply_theme_toggle(WidgetId::SetToggleTheme);
            }
            WidgetId::SetToggleWave => {
                self.config.wave_transition = !self.config.wave_transition;
                self.config.save();
                self.anim.show_toast(if self.config.wave_transition {
                    crate::i18n::tr("已开启切换波浪动效", "Wave transition enabled")
                } else {
                    crate::i18n::tr("已关闭切换波浪动效", "Wave transition disabled")
                });
            }
            WidgetId::SetTogglePreview => {
                self.config.preview_enabled = !self.config.preview_enabled;
                self.config.save();
                self.anim.show_toast(if self.config.preview_enabled {
                    crate::i18n::tr("已开启预选自动预览", "Hover preview enabled")
                } else {
                    crate::i18n::tr("已关闭预选自动预览", "Hover preview disabled")
                });
            }
            WidgetId::SetCyclePreviewDur => {
                let sec = self.config.cycle_preview_duration();
                self.config.save();
                self.anim.show_toast(if crate::i18n::is_en() {
                    format!("Preview duration: {sec}s")
                } else {
                    format!("预览时长：{sec} 秒")
                });
            }
            WidgetId::SetToggleResume => {
                self.config.resume_playback = !self.config.resume_playback;
                self.config.save();
                self.anim.show_toast(if self.config.resume_playback {
                    crate::i18n::tr("已开启断点续播", "Resume playback enabled")
                } else {
                    crate::i18n::tr("已关闭断点续播", "Resume playback disabled")
                });
            }
            WidgetId::SetToggleRememberVol => {
                self.config.remember_volume = !self.config.remember_volume;
                if self.config.remember_volume {
                    if let Some(ref mpv) = self.mpv {
                        self.config.saved_volume = mpv.state_snapshot().volume;
                    } else if let Some(vol) = self.pending_ops.volume {
                        self.config.saved_volume = vol;
                    }
                }
                self.config.save();
                self.anim.show_toast(if self.config.remember_volume {
                    crate::i18n::tr("已开启记住音量", "Remember volume enabled")
                } else {
                    crate::i18n::tr("已关闭记住音量", "Remember volume disabled")
                });
            }
            WidgetId::SetToggleDefaultHome => {
                if self.config.default_home_style == "vinyl" {
                    self.config.default_home_style = "efficiency".to_string();
                    self.anim.set_home_style(HomeStyle::Efficiency);
                    self.anim.show_toast(crate::i18n::tr("默认视图：效率网格", "Default view: Grid"));
                } else {
                    self.config.default_home_style = "vinyl".to_string();
                    self.anim.set_home_style(HomeStyle::VinylFlow);
                    self.anim.show_toast(crate::i18n::tr("默认视图：唱片氛围", "Default view: Vinyl"));
                }
                self.config.save();
            }
            WidgetId::SetGlassQuality(q_idx) => {
                let (val, label) = match q_idx {
                    1 => ("frosted", crate::i18n::tr("质感：柔和磨砂", "Quality: Frosted")),
                    2 => ("lite", crate::i18n::tr("质感：精简省电", "Quality: Lite")),
                    _ => ("liquid", crate::i18n::tr("质感：满血液态", "Quality: Liquid")),
                };
                self.config.glass_quality = val.to_string();
                self.config.save();
                self.anim.show_toast(label);
            }
            WidgetId::SetTogglePassthrough => {
                self.config.audio_passthrough = !self.config.audio_passthrough;
                self.config.save();
                self.apply_av_options_or_queue();
                self.anim.show_toast(if self.config.audio_passthrough {
                    crate::i18n::tr("已开启：音频源码直通", "Audio passthrough enabled")
                } else {
                    crate::i18n::tr("已关闭：音频源码直通", "Audio passthrough disabled")
                });
            }
            WidgetId::SetToggleExclusive => {
                self.config.audio_exclusive = !self.config.audio_exclusive;
                self.config.save();
                self.apply_av_options_or_queue();
                self.anim.show_toast(if self.config.audio_exclusive {
                    crate::i18n::tr("已开启：WASAPI 独占音频", "WASAPI exclusive enabled")
                } else {
                    crate::i18n::tr("已关闭：WASAPI 独占音频", "WASAPI exclusive disabled")
                });
            }
            WidgetId::SetToggleHdrPeak => {
                self.config.hdr_compute_peak = !self.config.hdr_compute_peak;
                self.config.save();
                self.apply_av_options_or_queue();
                self.anim.show_toast(if self.config.hdr_compute_peak {
                    crate::i18n::tr("已开启：HDR 动态峰值计算", "HDR dynamic peak enabled")
                } else {
                    crate::i18n::tr("已关闭：HDR 动态峰值计算", "HDR dynamic peak disabled")
                });
            }
            WidgetId::SetToggleHdrOutput => {
                self.config.hdr_output = !self.config.hdr_output;
                self.config.save();
                self.anim.show_toast(if self.config.hdr_output {
                    crate::i18n::tr("已开启真 HDR 直出（重启生效）", "Native HDR enabled (restart)")
                } else {
                    crate::i18n::tr("已关闭真 HDR 直出（重启生效）", "Native HDR disabled (restart)")
                });
            }
            WidgetId::SetToggleAutoUpdate => {
                self.config.auto_check_updates = !self.config.auto_check_updates;
                self.config.save();
                self.anim.show_toast(if self.config.auto_check_updates {
                    crate::i18n::tr("已开启自动检查更新", "Auto update check enabled")
                } else {
                    crate::i18n::tr("已关闭自动检查更新", "Auto update check disabled")
                });
            }
            WidgetId::SettingsUpdateAction => {
                if let crate::updater::UpdateStatus::Available(info) = self.anim.update_status.clone() {
                    crate::updater::open_https_url(&info.download_url);
                    self.anim.show_toast(crate::i18n::tr(
                        "已在浏览器中打开发布页面",
                        "Opened release page in browser",
                    ));
                } else {
                    self.trigger_update_check(false);
                }
            }
            WidgetId::TopBackHome => {
                self.go_home();
            }
            WidgetId::TopOpenFile | WidgetId::HeroOpenVideo => {
                self.trigger_open_file_dialog();
            }
            WidgetId::HeroOpenFolder => {
                self.trigger_open_folder_dialog();
            }
            WidgetId::TopPlaylistToggle => {
                self.anim.drawer_open = !self.anim.drawer_open;
                self.anim
                    .drawer_reveal
                    .set_target(if self.anim.drawer_open { 1.0 } else { 0.0 });
                self.anim
                    .drawer_reveal
                    .impulse(if self.anim.drawer_open { 1.8 } else { -1.4 });
                if self.anim.drawer_open {
                    self.anim.set_settings_open(false);
                    self.anim.close_context_menu();
                    self.anim.close_media_info();
                }
            }
            WidgetId::DrawerBackdrop => {
                self.anim.drawer_open = false;
                self.anim.drawer_reveal.set_target(0.0);
                self.anim.drawer_reveal.impulse(-1.4);
            }
            WidgetId::ContextMenuBackdrop => {
                self.anim.close_context_menu();
            }
            WidgetId::ContextMenuRevealExplorer => {
                if let Some(idx) = self.anim.ctx_menu_item {
                    if let Some(item) = self.library.items.get(idx) {
                        let path = item.path.clone();
                        #[cfg(target_os = "windows")]
                        {
                            use std::os::windows::process::CommandExt;
                            let raw = format!("/select,\"{}\"", path.display());
                            let _ = std::process::Command::new("explorer.exe")
                                .raw_arg(raw)
                                .spawn();
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            if let Some(parent) = path.parent() {
                                let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                            }
                        }
                        self.anim.show_toast(crate::i18n::tr("已在文件资源管理器中定位", "Revealed in Explorer"));
                    }
                }
                self.anim.close_context_menu();
            }
            WidgetId::ContextMenuShowDetails => {
                if let Some(idx) = self.anim.ctx_menu_item {
                    if let Some(item) = self.library.items.get(idx).cloned() {
                        let details = probe_media_details(&item);
                        self.anim.open_media_info(details);
                    }
                } else {
                    self.anim.close_context_menu();
                }
            }
            WidgetId::MediaInfoBackdrop | WidgetId::MediaInfoClose => {
                self.anim.close_media_info();
            }
            WidgetId::MediaInfoCardBody => {}
            WidgetId::WinMinimize => {
                if let Some(ref w) = self.window {
                    w.set_minimized(true);
                }
            }
            WidgetId::WinMaximize => {
                if let Some(ref w) = self.window {
                    if w.fullscreen().is_some() {
                        w.set_fullscreen(None);
                    } else {
                        w.set_maximized(!w.is_maximized());
                    }
                    crate::window_fx::apply_window_rounding(w, 16.0);
                }
            }
            WidgetId::WinClose => {
                self.closing = true;
                self.save_current_progress();
                self.persist_volume_if_needed();
                self.library.save();
                event_loop.exit();
            }
            WidgetId::GridCard(idx) | WidgetId::DrawerItem(idx) => {
                self.play_library_index(idx);
            }
            WidgetId::VinylCard(idx) => {
                let count = self.library.items.len();
                if idx == self.anim.selected_idx
                    && (self.anim.carousel_pos.value - idx as f32).abs() < 0.25
                {
                    self.play_library_index(idx);
                } else {
                    self.anim.select_carousel(idx, count);
                }
            }
            WidgetId::VinylPlayCurrent => {
                let idx = self.anim.selected_idx;
                self.play_library_index(idx);
            }
            WidgetId::PlayToggle => {
                self.toggle_pause_ui();
            }
            WidgetId::PrevTrack => {
                self.play_adjacent(-1);
            }
            WidgetId::NextTrack => {
                self.play_adjacent(1);
            }
            WidgetId::MuteToggle => {
                if let Some(ref mpv) = self.mpv {
                    mpv.toggle_mute();
                    let st = mpv.state_snapshot();
                    self.anim.show_toast(if !st.muted {
                        crate::i18n::tr("已静音", "Muted")
                    } else {
                        crate::i18n::tr("取消静音", "Unmuted")
                    });
                } else if self.mpv_loading() {
                    let next = !self.pending_ops.muted.unwrap_or(false);
                    self.pending_ops.muted = Some(next);
                    self.anim.show_toast(if next {
                        crate::i18n::tr("已静音", "Muted")
                    } else {
                        crate::i18n::tr("取消静音", "Unmuted")
                    });
                }
            }
            WidgetId::SpeedCycle => {
                if self.mpv.is_some() || self.mpv_loading() {
                    let cur = if let Some(ref mpv) = self.mpv {
                        mpv.state_snapshot().speed
                    } else {
                        self.pending_ops.speed.unwrap_or(1.0)
                    };
                    let pos = SPEED_PRESETS
                        .iter()
                        .position(|&x| (x - cur).abs() < 0.08)
                        .unwrap_or(2);
                    let next_sp = SPEED_PRESETS[(pos + 1) % SPEED_PRESETS.len()];
                    if let Some(ref mpv) = self.mpv {
                        mpv.set_speed(next_sp);
                    } else {
                        self.pending_ops.speed = Some(next_sp);
                    }
                    self.anim.show_toast(if crate::i18n::is_en() {
                        format!("Speed {next_sp}x")
                    } else {
                        format!("倍速 {next_sp}x")
                    });
                }
            }
            WidgetId::AudioTrackCycle => {
                if self.mpv.is_none() && self.mpv_loading() {
                    self.pending_ops.audio_cycles += 1;
                    self.anim.show_toast(crate::i18n::tr(
                        "音轨切换已排队（引擎加载中）",
                        "Audio switch queued (engine loading)",
                    ));
                } else if let Some(ref mpv) = self.mpv {
                    let aid = mpv.cycle_audio_track();
                    let label = match aid.as_str() {
                        "默认" => crate::i18n::tr("默认", "Default").to_string(),
                        "切换" => crate::i18n::tr("切换", "Switched").to_string(),
                        "关闭" => crate::i18n::tr("关闭", "Off").to_string(),
                        other => other.to_string(),
                    };
                    self.anim.show_toast(if crate::i18n::is_en() {
                        format!("Audio: {label}")
                    } else {
                        format!("音轨: {label}")
                    });
                }
            }
            WidgetId::SubTrackCycle => {
                if self.mpv.is_none() && self.mpv_loading() {
                    self.pending_ops.sub_cycles += 1;
                    self.anim.show_toast(crate::i18n::tr(
                        "字幕切换已排队（引擎加载中）",
                        "Subtitle switch queued (engine loading)",
                    ));
                } else if let Some(ref mpv) = self.mpv {
                    let sid = mpv.cycle_subtitle_track();
                    let label = match sid.as_str() {
                        "默认" => crate::i18n::tr("默认", "Default").to_string(),
                        "切换" => crate::i18n::tr("切换", "Switched").to_string(),
                        "关闭" => crate::i18n::tr("关闭", "Off").to_string(),
                        other => other.to_string(),
                    };
                    self.anim.show_toast(if crate::i18n::is_en() {
                        format!("Subtitles: {label}")
                    } else {
                        format!("字幕: {label}")
                    });
                }
            }
            WidgetId::FullscreenToggle => {
                self.toggle_fullscreen();
            }
            WidgetId::SeekBar | WidgetId::VolumeBar | WidgetId::SetGlassOpacityBar => {}
        }
    }


    pub(super) fn commit_dragged_switch(&mut self, sw: WidgetId, event_loop: &ActiveEventLoop) {
        let val = self.anim.get_switch_current(sw);
        let want_right = val >= 0.5;
        let current_right = match sw {
            WidgetId::TopThemeToggle | WidgetId::SetToggleTheme => {
                self.anim.theme == liquid_glass::GlassTheme::Candy
            }
            WidgetId::TopSchemeToggle | WidgetId::SetToggleScheme => {
                self.anim.color_scheme == liquid_glass::ColorScheme::Light
            }
            WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl => {
                self.anim.home_style == HomeStyle::VinylFlow
            }
            WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout => self.anim.settings_tab == 1,
            WidgetId::SetToggleWave => self.config.wave_transition,
            WidgetId::SetTogglePreview => self.config.preview_enabled,
            WidgetId::SetToggleResume => self.config.resume_playback,
            WidgetId::SetToggleRememberVol => self.config.remember_volume,
            WidgetId::SetToggleDefaultHome => self.config.default_home_style == "vinyl",
            WidgetId::SetTogglePassthrough => self.config.audio_passthrough,
            WidgetId::SetToggleExclusive => self.config.audio_exclusive,
            WidgetId::SetToggleHdrPeak => self.config.hdr_compute_peak,
            WidgetId::SetToggleHdrOutput => self.config.hdr_output,
            WidgetId::SetToggleAutoUpdate => self.config.auto_check_updates,
            _ => return,
        };

        if want_right != current_right {
            match sw {
                WidgetId::TopModeEfficiency | WidgetId::TopModeVinyl => {
                    self.anim.set_home_style(if want_right {
                        HomeStyle::VinylFlow
                    } else {
                        HomeStyle::Efficiency
                    });
                }
                WidgetId::SettingsTabGeneral | WidgetId::SettingsTabAbout => {
                    self.anim.set_settings_tab(if want_right { 1 } else { 0 });
                }
                _ => {
                    self.handle_widget_click(sw, event_loop);
                }
            }
        } else {
            self.anim
                .snap_switch_target(sw, if current_right { 1.0 } else { 0.0 });
        }
    }

    pub(super) fn update_seek_from_mouse(&mut self, commit: bool) {
        let Some(r) = self.seek_bar_rect else {
            return;
        };
        let ratio = ((self.mouse_pos[0] - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        let delta = ratio - self.anim.seek_preview_ratio;
        self.anim.seek_vel_x = (self.anim.seek_vel_x * 0.5 + delta * 18.0).clamp(-1.0, 1.0);
        self.anim.seek_preview_ratio = ratio;
        if commit {
            if let Some(ref mpv) = self.mpv {
                let dur = mpv.state_snapshot().duration;
                if dur > 0.1 {
                    mpv.seek_absolute((ratio as f64) * dur);
                } else if self.mpv_loading() {
                    self.pending_ops.seek_ratio = Some(ratio as f64);
                }
            } else if self.mpv_loading() {
                self.pending_ops.seek_ratio = Some(ratio as f64);
            }
        }
    }

    pub(super) fn update_volume_from_mouse(&mut self) {
        let Some(r) = self.vol_bar_rect else {
            return;
        };
        let ratio = ((self.mouse_pos[0] - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        let old_vol = if let Some(ref mpv) = self.mpv {
            Some(mpv.state_snapshot().volume)
        } else if self.mpv_loading() {
            Some(
                self.pending_ops
                    .volume
                    .unwrap_or(if self.config.remember_volume {
                        self.config.saved_volume
                    } else {
                        100.0
                    }),
            )
        } else {
            None
        };
        if let Some(old_vol) = old_vol {
            let old_ratio = (old_vol / 100.0) as f32;
            self.anim.vol_vel_x =
                (self.anim.vol_vel_x * 0.5 + (ratio - old_ratio) * 14.0).clamp(-1.0, 1.0);
            self.set_volume_ui((ratio as f64) * 100.0);
        }
    }


    pub(super) fn update_glass_opacity_from_mouse(&mut self) {
        let Some(r) = self.glass_opacity_bar_rect else {
            return;
        };
        let pad = 8.0 * self.anim.dpi_scale.max(1.0);
        let track_x = r.x + pad;
        let track_w = (r.w - pad * 2.0).max(1.0);
        let ratio = ((self.mouse_pos[0] - track_x) / track_w).clamp(0.0, 1.0);
        let delta = ratio - self.config.glass_opacity;
        self.anim.glass_opacity_vel_x =
            (self.anim.glass_opacity_vel_x * 0.5 + delta * 14.0).clamp(-1.0, 1.0);
        self.config.glass_opacity = ratio;
        if let Some(ref w) = self.window {
            w.request_redraw();
        }
    }

    pub(super) fn hit_test_widget(&self, px: f32, py: f32) -> Option<WidgetId> {
        let ui = self.last_ui.as_ref()?;
        ui.hits
            .iter()
            .rev()
            .find(|h| h.rect.contains(px, py))
            .map(|h| h.id)
    }

    pub(super) fn sync_cursor_icon(&self) {
        let Some(ref win) = self.window else {
            return;
        };
        if win.fullscreen().is_none() && !win.is_maximized() {
            let sz = win.inner_size();
            let border = (7.0 * win.scale_factor() as f32).max(6.0);
            if let Some(dir) = hit_test_resize_border(
                sz.width as f32,
                sz.height as f32,
                self.mouse_pos[0],
                self.mouse_pos[1],
                border,
            ) {
                let icon = match dir {
                    ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
                    ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
                    ResizeDirection::NorthEast | ResizeDirection::SouthWest => {
                        CursorIcon::NeswResize
                    }
                    ResizeDirection::NorthWest | ResizeDirection::SouthEast => {
                        CursorIcon::NwseResize
                    }
                };
                win.set_cursor(icon);
                return;
            }
        }

        if self.hovered_widget.is_some()
            || self.anim.dragging_seek
            || self.anim.dragging_volume
            || self.anim.dragging_carousel
        {
            win.set_cursor(CursorIcon::Pointer);
        } else {
            win.set_cursor(CursorIcon::Default);
        }
    }
}
