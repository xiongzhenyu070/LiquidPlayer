//! Aspect-ratio-preserving video viewport calculation and frameless resize hit-testing.

use winit::window::ResizeDirection;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }

    pub fn inset(&self, pad: f32) -> Self {
        Self {
            x: self.x + pad,
            y: self.y + pad,
            w: (self.w - pad * 2.0).max(0.0),
            h: (self.h - pad * 2.0).max(0.0),
        }
    }

    pub fn to_array(&self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

/// Computes the exact aspect-ratio-preserving rectangle centered inside `container`.
/// Any uncovered margin around the returned rectangle becomes the subtle Gaussian
/// edge-tinted ambient backdrop region.
pub fn compute_aspect_fit(container: Rect, video_w: u32, video_h: u32) -> Rect {
    if container.w <= 1.0 || container.h <= 1.0 || video_w == 0 || video_h == 0 {
        return container;
    }
    let container_aspect = container.w / container.h;
    let video_aspect = (video_w as f32) / (video_h as f32);

    if (container_aspect - video_aspect).abs() < 1e-4 {
        return container;
    }

    if container_aspect > video_aspect {
        // Window is wider than video -> pillarbox left & right
        let fit_h = container.h;
        let fit_w = fit_h * video_aspect;
        let offset_x = container.x + (container.w - fit_w) * 0.5;
        Rect::new(offset_x, container.y, fit_w, fit_h)
    } else {
        // Window is taller than video -> letterbox top & bottom
        let fit_w = container.w;
        let fit_h = fit_w / video_aspect;
        let offset_y = container.y + (container.h - fit_h) * 0.5;
        Rect::new(container.x, offset_y, fit_w, fit_h)
    }
}

/// Hit-tests the 8-direction frameless window resize border.
pub fn hit_test_resize_border(win_w: f32, win_h: f32, px: f32, py: f32, border: f32) -> Option<ResizeDirection> {
    let left = px < border;
    let right = px >= win_w - border;
    let top = py < border;
    let bottom = py >= win_h - border;

    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ultrawide_window_produces_centered_pillarbox() {
        let win = Rect::new(0.0, 0.0, 2400.0, 1080.0);
        let fit = compute_aspect_fit(win, 1920, 1080);
        assert!((fit.w - 1920.0).abs() < 0.1);
        assert!((fit.h - 1080.0).abs() < 0.1);
        assert!((fit.x - 240.0).abs() < 0.1);
        assert!((fit.y - 0.0).abs() < 0.1);
    }

    #[test]
    fn tall_window_produces_centered_letterbox() {
        let win = Rect::new(0.0, 0.0, 1280.0, 1000.0);
        let fit = compute_aspect_fit(win, 1920, 1080);
        assert!((fit.w - 1280.0).abs() < 0.1);
        assert!((fit.h - 720.0).abs() < 0.1);
        assert!((fit.y - 140.0).abs() < 0.1);
    }
}
