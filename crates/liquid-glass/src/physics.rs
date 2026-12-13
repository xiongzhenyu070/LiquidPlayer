//! RK4 fourth-order Runge-Kutta damped spring physics engine for 120Hz+ fluid UI.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringConfig {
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

    /// Advance spring state using subdivided RK4 integration for unconditional stability.
    pub fn step(&mut self, dt: f32) -> f32 {
        if self.is_settled(1e-4) {
            self.value = self.target;
            self.velocity = 0.0;
            return self.value;
        }

        let clamped_dt = dt.clamp(0.0, 0.064);
        if clamped_dt <= 0.0 {
            return self.value;
        }

        let max_step = 1.0 / 240.0;
        let steps = ((clamped_dt / max_step).ceil() as usize).max(1);
        let h = clamped_dt / (steps as f32);
        let k = self.config.stiffness;
        let c = self.config.damping;
        let target = self.target;

        let accel = |x: f32, v: f32| -> f32 { -k * (x - target) - c * v };

        for _ in 0..steps {
            let x0 = self.value;
            let v0 = self.velocity;

            let k1_x = v0;
            let k1_v = accel(x0, v0);

            let x1 = x0 + 0.5 * h * k1_x;
            let v1 = v0 + 0.5 * h * k1_v;
            let k2_x = v1;
            let k2_v = accel(x1, v1);

            let x2 = x0 + 0.5 * h * k2_x;
            let v2 = v0 + 0.5 * h * k2_v;
            let k3_x = v2;
            let k3_v = accel(x2, v2);

            let x3 = x0 + h * k3_x;
            let v3 = v0 + h * k3_v;
            let k4_x = v3;
            let k4_v = accel(x3, v3);

            self.value = x0 + (h / 6.0) * (k1_x + 2.0 * k2_x + 2.0 * k3_x + k4_x);
            self.velocity = v0 + (h / 6.0) * (k1_v + 2.0 * k2_v + 2.0 * k3_v + k4_v);
        }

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
