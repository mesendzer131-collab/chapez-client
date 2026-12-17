use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Keep each button's last second of physical clicks, independently of FPS.
#[derive(Default)]
pub struct Clicks {
    buttons: [VecDeque<Instant>; 2],
}

impl Clicks {
    pub fn press(&mut self, button: usize, now: Instant) {
        if let Some(clicks) = self.buttons.get_mut(button) {
            Self::prune(clicks, now);
            if clicks.len() < 512 {
                clicks.push_back(now);
            }
        }
    }

    pub fn counts(&mut self, now: Instant) -> [usize; 2] {
        std::array::from_fn(|button| {
            Self::prune(&mut self.buttons[button], now);
            self.buttons[button].len()
        })
    }

    fn prune(clicks: &mut VecDeque<Instant>, now: Instant) {
        while clicks
            .front()
            .is_some_and(|time| now.saturating_duration_since(*time) >= Duration::from_secs(1))
        {
            clicks.pop_front();
        }
    }
}

pub fn quantize(value: f64, min: f64, max: f64, step: f64) -> f64 {
    if !value.is_finite() {
        return min;
    }
    (min + ((value - min) / step).round() * step).clamp(min, max)
}

pub fn page_start(current: usize, selected: usize, total: usize, visible: usize) -> usize {
    let visible = visible.max(1);
    let current = current.min(total.saturating_sub(visible));
    if selected < current {
        selected
    } else if selected >= current + visible {
        selected + 1 - visible
    } else {
        current
    }
}

// ---- Procedural visual effect helpers -------------------------------------

/// Deterministic xorshift32 generator used to build effect geometry that is
/// identical on every frame for the same seed and tick.
#[derive(Clone, Copy)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self((seed ^ 0x9e37_79b9).max(1))
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in `0..1`.
    pub fn unit(&mut self) -> f64 {
        f64::from(self.next_u32() >> 8) / f64::from(1u32 << 24)
    }

    pub fn range(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.unit()
    }
}

pub fn mix_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Bright saturated colour for hue in `0..1` (wraps around).
pub fn hue_rgb(h: f32) -> [f32; 3] {
    let hp = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (hp % 2.0 - 1.0).abs();
    let (r, g, b) = match hp as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    mix_rgb([r, g, b], [1.0, 1.0, 1.0], 0.12)
}

/// Pack float RGB (`0..1`) and alpha (`0..1`) into `0xAARRGGBB`.
pub fn argb(alpha: f32, rgb: [f32; 3]) -> u32 {
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (to(alpha) << 24) | (to(rgb[0]) << 16) | (to(rgb[1]) << 8) | to(rgb[2])
}

fn corners(min: [f64; 3], max: [f64; 3]) -> [[f64; 3]; 8] {
    let (lo, hi) = (min, max);
    [
        [lo[0], lo[1], lo[2]],
        [hi[0], lo[1], lo[2]],
        [hi[0], lo[1], hi[2]],
        [lo[0], lo[1], hi[2]],
        [lo[0], hi[1], lo[2]],
        [hi[0], hi[1], lo[2]],
        [hi[0], hi[1], hi[2]],
        [lo[0], hi[1], hi[2]],
    ]
}

/// A box with a vertical colour/alpha gradient on its four sides and top
/// (optionally the bottom too). Each side is split into `strips` bands so the
/// single-colour world quad can carry the gradient. Returns `(corners, argb)`.
pub fn box_quads(
    min: [f64; 3],
    max: [f64; 3],
    top_rgb: [f32; 3],
    bottom_rgb: [f32; 3],
    alpha_top: f32,
    alpha_bottom: f32,
    strips: usize,
    include_bottom: bool,
) -> Vec<([[f64; 3]; 4], u32)> {
    let strips = strips.max(1);
    let c = corners(min, max);
    let mut out = Vec::with_capacity(strips * 4 + 2);
    // (left-bottom, right-bottom, left-top, right-top) indices in `c`.
    let sides = [
        (0usize, 1usize, 4usize, 5usize), // north (-z)
        (3, 2, 7, 6),                     // south (+z)
        (3, 0, 7, 4),                     // west (-x)
        (1, 2, 5, 6),                     // east (+x)
    ];
    for (lb, rb, lt, rt) in sides {
        for k in 0..strips {
            let f0 = k as f32 / strips as f32;
            let f1 = (k + 1) as f32 / strips as f32;
            let at = |bot: usize, top: usize, f: f32| {
                let (b, t) = (c[bot], c[top]);
                [
                    b[0] + (t[0] - b[0]) * f64::from(f),
                    b[1] + (t[1] - b[1]) * f64::from(f),
                    b[2] + (t[2] - b[2]) * f64::from(f),
                ]
            };
            let col_top = mix_rgb(bottom_rgb, top_rgb, f1);
            let col_bot = mix_rgb(bottom_rgb, top_rgb, f0);
            let a_top = alpha_bottom + (alpha_top - alpha_bottom) * f1;
            let a_bot = alpha_bottom + (alpha_top - alpha_bottom) * f0;
            // One thin quad per band; with 3+ bands the single-colour world
            // quad reads as a smooth gradient.
            let color = argb((a_top + a_bot) * 0.5, mix_rgb(col_bot, col_top, 0.5));
            out.push((
                [
                    at(lb, lt, f1),
                    at(lb, lt, f0),
                    at(rb, rt, f0),
                    at(rb, rt, f1),
                ],
                color,
            ));
        }
    }
    // Top face.
    out.push(([c[7], c[4], c[5], c[6]], argb(alpha_top, top_rgb)));
    if include_bottom {
        out.push(([c[0], c[3], c[2], c[1]], argb(alpha_bottom, bottom_rgb)));
    }
    out
}

/// Cylindrical billboard quad (always upright) facing the camera yaw.
pub fn billboard(yaw: f32, center: [f64; 3], width: f64, height: f64) -> [[f64; 3]; 4] {
    let yaw = f64::from(yaw).to_radians();
    let right = [-yaw.cos(), 0.0, -yaw.sin()];
    let hw = width * 0.5;
    let hh = height * 0.5;
    [
        [center[0] - right[0] * hw, center[1] + hh, center[2] - right[2] * hw],
        [center[0] - right[0] * hw, center[1] - hh, center[2] - right[2] * hw],
        [center[0] + right[0] * hw, center[1] - hh, center[2] + right[2] * hw],
        [center[0] + right[0] * hw, center[1] + hh, center[2] + right[2] * hw],
    ]
}

/// A jagged lightning path from `from` (sky) down to `to` (ground), wide in
/// the middle and anchored at both ends.
pub fn lightning_path(from: [f64; 3], to: [f64; 3], seed: u32, segments: usize) -> Vec<[f64; 3]> {
    let mut rng = Rng::new(seed);
    let segments = segments.max(2);
    let mut points = Vec::with_capacity(segments + 1);
    points.push(from);
    for i in 1..segments {
        let t = i as f64 / segments as f64;
        let taper = (1.0 - (t - 0.5).abs() * 1.1).clamp(0.25, 1.0);
        points.push([
            from[0] + (to[0] - from[0]) * t + rng.range(-0.4, 0.4) * taper,
            from[1] + (to[1] - from[1]) * t,
            from[2] + (to[2] - from[2]) * t + rng.range(-0.4, 0.4) * taper,
        ]);
    }
    points.push(to);
    points
}

/// A closed ring of line segments around `center` on one plane.
/// `axis`: 0 = horizontal (XZ), 1 = vertical XY, 2 = vertical YZ.
pub fn circle(
    center: [f64; 3],
    radius: f64,
    axis: usize,
    segments: usize,
) -> Vec<([f64; 3], [f64; 3])> {
    let segments = segments.max(3);
    let tau = std::f64::consts::TAU;
    let point = |angle: f64| match axis {
        1 => [center[0] + angle.cos() * radius, center[1] + angle.sin() * radius, center[2]],
        2 => [center[0], center[1] + angle.sin() * radius, center[2] + angle.cos() * radius],
        _ => [center[0] + angle.cos() * radius, center[1], center[2] + angle.sin() * radius],
    };
    (0..segments)
        .map(|i| {
            let a0 = i as f64 / segments as f64 * tau;
            let a1 = (i + 1) as f64 / segments as f64 * tau;
            (point(a0), point(a1))
        })
        .collect()
}

/// Simulate a thrown projectile for `steps` ticks: drag 0.99, gravity 0.03
/// per tick. The first point is the start, the last the predicted landing.
pub fn trajectory(start: [f64; 3], velocity: [f64; 3], steps: usize) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(steps + 1);
    let mut p = start;
    let mut v = velocity;
    out.push(p);
    for _ in 0..steps {
        v[0] *= 0.99;
        v[1] = (v[1] - 0.03) * 0.99;
        v[2] *= 0.99;
        p[0] += v[0];
        p[1] += v[1];
        p[2] += v[2];
        out.push(p);
        if p[1] < start[1] - 80.0 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_slide_across_second_boundaries_and_expire_when_idle() {
        let start = Instant::now();
        let mut clicks = Clicks::default();
        clicks.press(0, start);
        clicks.press(0, start + Duration::from_millis(900));
        clicks.press(1, start + Duration::from_millis(950));
        assert_eq!(clicks.counts(start + Duration::from_millis(999)), [2, 1]);
        assert_eq!(clicks.counts(start + Duration::from_millis(1000)), [1, 1]);
        assert_eq!(clicks.counts(start + Duration::from_millis(1900)), [0, 1]);
        assert_eq!(clicks.counts(start + Duration::from_secs(2)), [0, 0]);
    }

    #[test]
    fn scrolled_selection_stays_visible_after_resize_or_category_change() {
        assert_eq!(page_start(0, 21, 22, 8), 14);
        assert_eq!(page_start(14, 2, 22, 8), 2);
        assert_eq!(page_start(14, 2, 6, 8), 0);
        assert_eq!(page_start(2, 2, 22, 1), 2);
    }

    #[test]
    fn slider_values_obey_the_declared_step_and_bounds() {
        assert!((quantize(1.137, 1.0, 4.0, 0.05) - 1.15).abs() < 1e-9);
        assert_eq!(quantize(999.0, 16.0, 512.0, 8.0), 512.0);
        assert_eq!(quantize(-10.0, 16.0, 512.0, 8.0), 16.0);
        assert_eq!(quantize(f64::NAN, 16.0, 512.0, 8.0), 16.0);
    }

    #[test]
    fn colors_pack_and_mix() {
        assert_eq!(argb(1.0, [1.0, 0.0, 0.0]), 0xffff0000);
        assert_eq!(argb(0.0, [0.0, 0.0, 0.0]), 0x00000000);
        let mid = mix_rgb([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], 0.5);
        assert!((mid[0] - 0.5).abs() < 1e-6);
        let h = hue_rgb(0.0);
        assert!(h[0] > 0.9 && h[2] < 0.3);
        // hue wraps
        let a = hue_rgb(0.25);
        let b = hue_rgb(1.25);
        assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    }

    #[test]
    fn rng_is_deterministic_and_bounded() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..16 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
        let mut r = Rng::new(7);
        for _ in 0..64 {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            let x = r.range(-2.0, 3.0);
            assert!((-2.0..3.0).contains(&x));
        }
    }

    #[test]
    fn lightning_path_is_anchored_and_jagged() {
        let from = [0.0, 8.0, 0.0];
        let to = [1.0, 0.0, 2.0];
        let path = lightning_path(from, to, 99, 10);
        assert_eq!(path.len(), 11);
        assert_eq!(path[0], from);
        assert_eq!(path[10], to);
        assert!(path[1..10].iter().any(|p| (p[0] - (from[0] + (to[0] - from[0]) * 0.5)).abs() > 1e-6
            || (p[2] - (from[2] + (to[2] - from[2]) * 0.5)).abs() > 1e-6));
        // same seed, same shape
        assert_eq!(path, lightning_path(from, to, 99, 10));
    }

    #[test]
    fn box_quads_cover_sides_and_top_with_gradient() {
        let quads = box_quads([0.0; 3], [1.0, 2.0, 1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], 1.0, 0.0, 3, false);
        assert_eq!(quads.len(), 4 * 3 + 1);
        let (_, top_color) = quads[quads.len() - 1];
        assert_eq!(top_color, 0xffffffff);
        let (_, first_side) = quads[0];
        // The first band is the bottom of the box, the last side band the top:
        // the top band is brighter.
        let (_, last_side) = quads[strips_index(2)];
        assert!((first_side >> 24) < (last_side >> 24));
        // With bottom enabled there is one more face.
        let with_bottom = box_quads([0.0; 3], [1.0; 3], [1.0; 3], [0.0; 3], 1.0, 0.5, 1, true);
        assert_eq!(with_bottom.len(), 6);
    }

    fn strips_index(k: usize) -> usize {
        k * 4
    }

    #[test]
    fn billboard_faces_camera_and_keeps_height() {
        let q = billboard(0.0, [0.0, 1.0, 0.0], 2.0, 4.0);
        // top-left, bottom-left, bottom-right, top-right
        assert!((q[0][1] - 3.0).abs() < 1e-9);
        assert!((q[1][1] - (-1.0)).abs() < 1e-9);
        assert!((q[0][0] - q[1][0]).abs() < 1e-9);
        assert!((q[2][0] - q[3][0]).abs() < 1e-9);
        // Facing south (+z), screen-right is west (-x): the top-left corner is
        // the greater x.
        assert!((q[0][0] - q[2][0] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn circles_close_on_every_plane() {
        for axis in 0..3 {
            let ring = circle([1.0, 2.0, 3.0], 0.5, axis, 16);
            assert_eq!(ring.len(), 16);
            let close = |a: [f64; 3], b: [f64; 3]| {
                (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
            };
            assert!(close(ring[15].1, ring[0].0));
            let first = ring[0].0;
            let expected_axis = match axis {
                0 => (first[0] - 1.0).hypot(first[2] - 3.0),
                1 => (first[0] - 1.0).hypot(first[1] - 2.0),
                _ => (first[1] - 2.0).hypot(first[2] - 3.0),
            };
            assert!((expected_axis - 0.5).abs() < 1e-9);
        }
    }

    #[test]
    fn trajectory_falls_under_gravity_and_advances() {
        let path = trajectory([0.0, 10.0, 0.0], [0.0, 0.0, 0.0], 10);
        assert_eq!(path.len(), 11);
        assert!(path[1][1] < 10.0);
        assert!(path[10][1] < path[1][1]);
        let moving = trajectory([0.0, 10.0, 0.0], [0.5, 0.0, 0.0], 5);
        assert!(moving[5][0] > 2.0 && moving[5][0] < 2.5);
    }
}
