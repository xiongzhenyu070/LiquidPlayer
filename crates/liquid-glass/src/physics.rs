//! Closed-form analytic damped spring physics engine.
//!
//! Solved analytically in O(1) per step so animations are strictly frame-rate independent
//! across arbitrary refresh rates (60Hz / 120Hz / 144Hz / 240Hz / 360Hz / VRR) and remain
//! seamlessly interruptible mid-flight with full velocity preservation.

use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringConfig {
    /// Builds a spring from Apple SwiftUI's perceptual `(duration, bounce)` parameterization.
    /// `duration` is the perceptual settle time in seconds; `bounce` is in `-0.95..=0.95`
    /// (`0.0` = critically damped / zero overshoot, positive = bouncy, negative = over-damped).
    pub const fn from_apple(duration: f32, bounce: f32) -> Self {
        let d = if duration < 1e-3 { 1e-3 } else { duration };
        let b = if bounce < -0.95 {
            -0.95
        } else if bounce > 0.95 {
            0.95
        } else {
            bounce
        };
        let w0 = TAU / d;
        let zeta = if b >= 0.0 { 1.0 - b } else { 1.0 / (1.0 + b) };
        Self {
            stiffness: w0 * w0,
            damping: 2.0 * zeta * w0,
        }
    }

    /// SwiftUI `.smooth`: critically damped, zero overshoot.
    pub const SMOOTH: Self = Self::from_apple(0.45, 0.0);

    /// SwiftUI `.snappy`: crisp layout & button release with subtle overshoot.
    pub const SNAPPY: Self = Self::from_apple(0.42, 0.15);

    /// SwiftUI `.interactiveSpring`: tight, immediate pointer tracking.
    pub const INTERACTIVE: Self = Self::from_apple(0.15, 0.14);

    /// iOS 27 surface opening (use with `Spring::launch_to` at launch = 1.0):
    /// leaves at full speed on frame 1 and lands exponentially with zero overshoot.
    pub const EMERGE: Self = Self::from_apple(0.42, 0.0);

    /// iOS 27 surface closing back into its trigger button (quicker, zero bounce).
    pub const RECEDE: Self = Self::from_apple(0.28, 0.0);

    /// Slider/switch glass lens settling back to solid knob on release.
    pub const KNOB_SETTLE: Self = Self::from_apple(0.18, 0.0);

    /// Q-bouncy micro-interaction preset (zeta ~ 0.68) for buttons, pills, toggles.
    pub const BOUNCY: Self = Self {
        stiffness: 420.0,
        damping: 28.0,
    };

    /// Fluid morphing preset (zeta ~ 0.78) for floating bars, drawers, HUD capsules.
    pub const FLUID: Self = Self {
        stiffness: 280.0,
        damping: 26.0,
    };

    /// Critically-damped responsive scroll preset (zeta = 1.0, zero backward bounce).
    pub const SCROLL: Self = Self::from_apple(0.20, 0.0);

    /// CoverFlow 3D vinyl carousel magnetic snap preset.
    pub const CAROUSEL: Self = Self {
        stiffness: 210.0,
        damping: 23.5,
    };

    /// Smooth ambient color crossfade preset (critically damped, zero flicker).
    pub const AMBIENT: Self = Self {
        stiffness: 36.0,
        damping: 12.0,
    };

    /// Natural angular frequency `omega_0 = sqrt(stiffness)`.
    #[inline]
    pub fn angular_frequency(self) -> f32 {
        self.stiffness.max(1e-6).sqrt()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub config: SpringConfig,
}

impl Spring {
    pub fn new(initial: f32, config: SpringConfig) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            config,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Retargets with a new spring config while preserving current position and velocity.
    pub fn animate_to(&mut self, target: f32, config: SpringConfig) {
        self.target = target;
        self.config = config;
    }

    /// Retargets and launches immediately (`velocity = launch * w0 * distance`) instead of
    /// easing in from rest. Eliminates the ~50ms startup lag of standard springs on popovers,
    /// drawers, and HUD reveals while still preserving faster existing flick velocity.
    pub fn launch_to(&mut self, target: f32, config: SpringConfig, launch: f32) {
        let speed = (target - self.value) * config.angular_frequency() * launch.max(0.0);
        let already_faster = self.velocity * speed > 0.0 && self.velocity.abs() > speed.abs();
        if !already_faster {
            self.velocity = speed;
        }
        self.target = target;
        self.config = config;
    }

    pub fn snap(&mut self, val: f32) {
        self.value = val;
        self.target = val;
        self.velocity = 0.0;
    }

    pub fn impulse(&mut self, dv: f32) {
        self.velocity += dv;
    }

    pub fn is_settled(&self, eps: f32) -> bool {
        (self.value - self.target).abs() <= eps && self.velocity.abs() <= eps * 4.0
    }

    /// Advances spring state in closed form (exact analytical solution for any `dt > 0`).
    /// Completely independent of display refresh rate (60Hz, 120Hz, 240Hz, 360Hz, VRR).
    pub fn step(&mut self, dt: f32) -> f32 {
        if self.is_settled(1e-4) {
            self.value = self.target;
            self.velocity = 0.0;
            return self.value;
        }

        if !dt.is_finite() || dt <= 0.0 {
            return self.value;
        }

        // Guard against extreme OS suspend jumps while never capping high refresh rates.
        let t = dt.min(0.25);
        let k = self.config.stiffness.max(1e-6);
        let c = self.config.damping.max(0.0);
        let w0 = k.sqrt();
        let zeta = c / (2.0 * w0);

        let x0 = self.value - self.target;
        let v0 = self.velocity;

        let (x, v) = if zeta < 1.0 - 1e-4 {
            // Under-damped (oscillatory / bouncy)
            let a = zeta * w0;
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            let (s, cs) = (wd * t).sin_cos();
            let e = (-a * t).exp();
            let b = (v0 + a * x0) / wd;
            (e * (x0 * cs + b * s), e * (v0 * cs - (x0 * wd + a * b) * s))
        } else if zeta <= 1.0 + 1e-4 {
            // Critically damped (smooth, zero overshoot)
            let e = (-w0 * t).exp();
            let b = v0 + w0 * x0;
            (e * (x0 + b * t), e * (v0 - w0 * b * t))
        } else {
            // Over-damped
            let q = (zeta * zeta - 1.0).sqrt();
            let r1 = -w0 * (zeta - q);
            let r2 = -w0 * (zeta + q);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let e1 = (r1 * t).exp();
            let e2 = (r2 * t).exp();
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };

        if !(x.is_finite() && v.is_finite()) {
            self.value = self.target;
            self.velocity = 0.0;
            return self.value;
        }

        self.value = self.target + x;
        self.velocity = v;

        if self.is_settled(1e-4) {
            self.value = self.target;
            self.velocity = 0.0;
        }
        self.value
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spring2D {
    pub x: Spring,
    pub y: Spring,
}

impl Spring2D {
    pub fn new(ix: f32, iy: f32, config: SpringConfig) -> Self {
        Self {
            x: Spring::new(ix, config),
            y: Spring::new(iy, config),
        }
    }

    pub fn set_target(&mut self, tx: f32, ty: f32) {
        self.x.set_target(tx);
        self.y.set_target(ty);
    }

    pub fn step(&mut self, dt: f32) -> [f32; 2] {
        [self.x.step(dt), self.y.step(dt)]
    }

    pub fn is_settled(&self, eps: f32) -> bool {
        self.x.is_settled(eps) && self.y.is_settled(eps)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SpringColor {
    pub r: Spring,
    pub g: Spring,
    pub b: Spring,
}

impl SpringColor {
    pub fn new(rgb: [f32; 3], config: SpringConfig) -> Self {
        Self {
            r: Spring::new(rgb[0], config),
            g: Spring::new(rgb[1], config),
            b: Spring::new(rgb[2], config),
        }
    }

    pub fn set_target(&mut self, rgb: [f32; 3]) {
        self.r.set_target(rgb[0]);
        self.g.set_target(rgb[1]);
        self.b.set_target(rgb[2]);
    }

    pub fn step(&mut self, dt: f32) -> [f32; 3] {
        [self.r.step(dt), self.g.step(dt), self.b.step(dt)]
    }

    pub fn value(&self) -> [f32; 3] {
        [self.r.value, self.g.value, self.b.value]
    }

    pub fn is_settled(&self, eps: f32) -> bool {
        self.r.is_settled(eps) && self.g.is_settled(eps) && self.b.is_settled(eps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bouncy_spring_overshoots_and_converges() {
        let mut s = Spring::new(0.0, SpringConfig::BOUNCY);
        s.set_target(1.0);
        let mut max_val = 0.0_f32;
        for _ in 0..240 {
            let v = s.step(1.0 / 120.0);
            max_val = max_val.max(v);
        }
        assert!(max_val > 1.02, "expected subtle Q-bounce overshoot, got {max_val}");
        assert!(s.is_settled(1e-3), "expected spring to settle, value={}", s.value);
        assert!((s.value - 1.0).abs() < 1e-3);
    }

    #[test]
    fn analytic_spring_is_refresh_rate_independent() {
        let run = |hz: usize| -> f32 {
            let mut s = Spring::new(0.0, SpringConfig::SNAPPY);
            s.set_target(100.0);
            let steps = hz / 4; // 0.25s elapsed
            for _ in 0..steps {
                s.step(1.0 / hz as f32);
            }
            s.value
        };
        let v60 = run(60);
        let v144 = run(144);
        let v240 = run(240);
        let v360 = run(360);
        assert!((v60 - v144).abs() < 1e-3, "60Hz={v60} vs 144Hz={v144}");
        assert!((v144 - v240).abs() < 1e-3, "144Hz={v144} vs 240Hz={v240}");
        assert!((v240 - v360).abs() < 1e-3, "240Hz={v240} vs 360Hz={v360}");
    }

    #[test]
    fn launched_emerge_moves_immediately_on_first_frame() {
        let mut s = Spring::new(0.0, SpringConfig::EMERGE);
        s.launch_to(100.0, SpringConfig::EMERGE, 1.0);
        let v = s.step(1.0 / 60.0);
        assert!(v > 15.0, "expected immediate frame-1 response, got {v}");
    }

    #[test]
    fn large_dt_does_not_explode() {
        let mut s = Spring::new(0.0, SpringConfig::BOUNCY);
        s.set_target(100.0);
        for _ in 0..40 {
            let v = s.step(0.25);
            assert!(v.is_finite());
        }
        assert!((s.value - 100.0).abs() < 0.5);
    }
}
