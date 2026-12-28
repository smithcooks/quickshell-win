//! Material 3 cubic-bezier easing, Hermite splines, springs, and Panorama cylinder projection.

/// Piecewise cubic-bezier curve (matching Qt/Material `Curves`: pairs of control points).
#[derive(Debug, Clone, Copy)]
pub struct BezierSegment {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl BezierSegment {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    pub fn sample_x(self, u: f32) -> f32 {
        let omt = 1.0 - u;
        3.0 * omt * omt * u * self.x1 + 3.0 * omt * u * u * self.x2 + u * u * u
    }

    pub fn sample_y(self, u: f32) -> f32 {
        let omt = 1.0 - u;
        3.0 * omt * omt * u * self.y1 + 3.0 * omt * u * u * self.y2 + u * u * u
    }

    pub fn sample_dx(self, u: f32) -> f32 {
        let omt = 1.0 - u;
        3.0 * omt * omt * self.x1
            + 6.0 * omt * u * (self.x2 - self.x1)
            + 3.0 * u * u * (1.0 - self.x2)
    }

    pub fn evaluate(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        let mut u = t;
        for _ in 0..8 {
            let err = self.sample_x(u) - t;
            if err.abs() < 1e-5 {
                break;
            }
            let d = self.sample_dx(u);
            if d.abs() < 1e-5 {
                break;
            }
            u = (u - err / d).clamp(0.0, 1.0);
        }
        self.sample_y(u)
    }
}

/// Evaluates `AppearanceConfig.anim.curves.emphasized` (2-segment Material 3 curve).
pub fn ease_emphasized(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // Breakpoint at (1/6, 0.4): first segment (0.05,0)->(2/15,0.06)->(1/6,0.4),
    // second segment (5/24,0.82)->(0.25,1)->(1,1).
    let mx = 1.0 / 6.0;
    let my = 0.4;
    if t <= mx {
        let lt = t / mx;
        let seg = BezierSegment::new(0.05 / mx, 0.0, (2.0 / 15.0) / mx, 0.06 / my);
        my * seg.evaluate(lt)
    } else {
        let span_x = 1.0 - mx;
        let span_y = 1.0 - my;
        let lt = (t - mx) / span_x;
        let seg = BezierSegment::new(
            ((5.0 / 24.0) - mx) / span_x,
            (0.82 - my) / span_y,
            (0.25 - mx) / span_x,
            1.0,
        );
        my + span_y * seg.evaluate(lt)
    }
}

pub fn ease_emphasized_accel(t: f32) -> f32 {
    BezierSegment::new(0.3, 0.0, 0.8, 0.15).evaluate(t)
}

pub fn ease_emphasized_decel(t: f32) -> f32 {
    BezierSegment::new(0.05, 0.7, 0.1, 1.0).evaluate(t)
}

pub fn ease_standard(t: f32) -> f32 {
    BezierSegment::new(0.2, 0.0, 0.0, 1.0).evaluate(t)
}

pub fn ease_standard_accel(t: f32) -> f32 {
    BezierSegment::new(0.3, 0.0, 1.0, 1.0).evaluate(t)
}

pub fn ease_standard_decel(t: f32) -> f32 {
    BezierSegment::new(0.0, 0.0, 0.0, 1.0).evaluate(t)
}

pub fn ease_expressive_fast_spatial(t: f32) -> f32 {
    BezierSegment::new(0.42, 1.67, 0.21, 0.9).evaluate(t)
}

pub fn ease_expressive_default_spatial(t: f32) -> f32 {
    BezierSegment::new(0.38, 1.21, 0.22, 1.0).evaluate(t)
}

pub fn ease_expressive_effects(t: f32) -> f32 {
    BezierSegment::new(0.34, 0.8, 0.34, 1.0).evaluate(t)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    1.0 - u * u * u
}

pub fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

pub fn ease_in_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

pub fn ease_out_back(t: f32, overshoot: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c3 = overshoot + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + overshoot * u * u
}

/// Velocity-preserving cubic Hermite spline from `Projection.js`.
pub fn hermite(p0: f32, v0: f32, p1: f32, u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    let u2 = u * u;
    let u3 = u2 * u;
    p0 * (2.0 * u3 - 3.0 * u2 + 1.0) + v0 * (u3 - 2.0 * u2 + u) + p1 * (3.0 * u2 - 2.0 * u3)
}

pub fn hermite_slope(p0: f32, v0: f32, p1: f32, u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    let u2 = u * u;
    p0 * (6.0 * u2 - 6.0 * u) + v0 * (3.0 * u2 - 4.0 * u + 1.0) + p1 * (6.0 * u - 6.0 * u2)
}

/// Critically-damped or bouncy spring integrator for smooth 60 Hz animations.
#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() < 1e-3 && self.velocity.abs() < 1e-3
    }

    pub fn step(&mut self, dt_secs: f32) -> bool {
        let dt = dt_secs.clamp(0.001, 0.05);
        let force = (self.target - self.value) * self.stiffness;
        let accel = force - self.velocity * self.damping;
        self.velocity += accel * dt;
        self.value += self.velocity * dt;
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Analytical forward/inverse concave-cylinder projection matching `Projection.js` & `panorama.frag`.
#[derive(Debug, Clone, Copy)]
pub struct PanoramaProjection {
    pub width: f32,
    pub height: f32,
    pub dist: f32,
    pub zoom: f32,
    pub kappa: f32,
    pub scroll: f32,
    pub pitch: f32,
    pub card_w: f32,
    pub card_h: f32,
    pub count: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct ProjectedPoint {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct CylinderHit {
    pub index: isize,
    pub local_x: f32,
    pub local_y: f32,
    pub inside: bool,
    pub t: f32,
}

impl PanoramaProjection {
    pub fn forward(&self, us: f32, y: f32) -> Option<ProjectedPoint> {
        let d = self.dist.max(0.001);
        let f = (d * self.zoom).max(0.001);
        let k = self.kappa;
        let s = us - self.scroll;
        let (x_world, z_world) = if k > 1e-5 {
            let r = 1.0 / k;
            let a = s * k;
            (r * a.sin(), (d - r) + r * a.cos())
        } else {
            (s, d)
        };
        if z_world <= 1.0 {
            return None;
        }
        Some(ProjectedPoint {
            x: self.width * 0.5 + f * x_world / z_world,
            y: self.height * 0.5 + f * y / z_world,
            z: z_world,
            scale: f / z_world,
        })
    }

    pub fn hit(&self, sx: f32, sy: f32) -> Option<CylinderHit> {
        let d = self.dist.max(0.001);
        let f = (d * self.zoom).max(0.001);
        let k = self.kappa;
        let dx = (sx - self.width * 0.5) / f;
        let dy = (sy - self.height * 0.5) / f;

        let t = if k > 1e-5 {
            let a = k * (1.0 + dx * dx);
            let b = 2.0 * (1.0 - k * d);
            let c = -d * (2.0 - k * d);
            let disc = (b * b - 4.0 * a * c).max(0.0);
            -2.0 * c / (b + disc.sqrt()).max(1e-6)
        } else {
            d
        };

        let px = t * dx;
        let py = t * dy;
        let s = if k > 1e-5 {
            (k * px).atan2(1.0 + k * (t - d)) / k
        } else {
            px
        };
        let us = s + self.scroll;
        let idx = (us / self.pitch + 0.5).floor() as isize;
        let lx = us - idx as f32 * self.pitch;
        let shown = (idx as f32 - self.scroll / self.pitch).abs() <= self.count as f32 * 0.5;
        let inside = shown
            && idx >= 0
            && (idx as usize) < self.count
            && lx.abs() <= self.card_w * 0.5
            && py.abs() <= self.card_h * 0.5;
        Some(CylinderHit {
            index: idx,
            local_x: lx,
            local_y: py,
            inside,
            t,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_hit_endpoints() {
        assert!((ease_emphasized(0.0) - 0.0).abs() < 1e-5);
        assert!((ease_emphasized(1.0) - 1.0).abs() < 1e-5);
        assert!(ease_expressive_fast_spatial(0.5) > 1.0);
        assert!((hermite(10.0, 0.0, 50.0, 1.0) - 50.0).abs() < 1e-4);
    }

    #[test]
    fn projection_roundtrip() {
        let proj = PanoramaProjection {
            width: 1366.0,
            height: 768.0,
            dist: 1500.0,
            zoom: 0.7,
            kappa: 0.0005,
            scroll: 0.0,
            pitch: 1420.0,
            card_w: 1200.0,
            card_h: 680.0,
            count: 4,
        };
        let pt = proj.forward(0.0, 0.0).unwrap();
        let hit = proj.hit(pt.x, pt.y).unwrap();
        assert_eq!(hit.index, 0);
        assert!(hit.inside);
    }
}
