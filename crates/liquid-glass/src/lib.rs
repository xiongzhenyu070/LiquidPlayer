//! `liquid-glass` — Reusable Vulkan-first Apple Liquid Glass UI & RK4 physics engine.

pub mod boot;
pub mod context;
pub mod layout;
pub mod physics;
pub mod renderer;

pub use context::GpuContext;
pub use layout::{compute_aspect_fit, hit_test_resize_border, Rect};
pub use physics::{Spring, Spring2D, SpringColor, SpringConfig};
pub use renderer::{
    ColorScheme, CoverCard, FrameScene, GlassPanel, GlassTheme, IconId, LiquidRenderer, SweepFrame,
    SweepKind, TextLabel, UiLayer,
};
