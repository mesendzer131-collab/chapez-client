//! Geometry, angles and timing that do not depend on the game API.
//!
//! Minecraft angles: yaw 0 looks at +Z, yaw 90 at -X, yaw -90 at +X; pitch -90
//! looks straight up. All functions here use degrees.

/// An axis-aligned box, the shape [`crate::ClientHost::entity_bounding_box`] returns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    pub fn from_corners(a: [f64; 3], b: [f64; 3]) -> Self {
        Self {
            min: [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            max: [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        }
    }

    pub fn center(&self) -> [f64; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    pub fn size(&self) -> [f64; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }

    /// Grown by `by` on every side.
    pub fn grow(&self, by: f64) -> Self {
        Self {
            min: [self.min[0] - by, self.min[1] - by, self.min[2] - by],
            max: [self.max[0] + by, self.max[1] + by, self.max[2] + by],
        }
    }

    /// The eight corners, in the order [`EDGES`] expects.
    pub fn corners(&self) -> [[f64; 3]; 8] {
        let (lo, hi) = (self.min, self.max);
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

    /// The six faces as quads, counter-clockwise seen from outside.
    pub fn faces(&self) -> [[[f64; 3]; 4]; 6] {
        let c = self.corners();
        [
            [c[0], c[1], c[2], c[3]], // down
            [c[7], c[6], c[5], c[4]], // up
            [c[0], c[4], c[5], c[1]], // north (-Z)
            [c[3], c[2], c[6], c[7]], // south (+Z)
            [c[0], c[3], c[7], c[4]], // west (-X)
            [c[1], c[5], c[6], c[2]], // east (+X)
        ]
    }
}

/// Corner pairs of the twelve box edges, indexing [`Aabb::corners`].
pub const EDGES: [(usize, usize); 12] = [
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 0),
    (4, 5),
    (5, 6),
    (6, 7),
    (7, 4),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// First intersection of a unit ray with an entity box, limited by reach.
pub fn ray_box(origin: [f64; 3], direction: [f64; 3], bounds: Aabb, reach: f64) -> Option<f64> {
    let mut near: f64 = 0.0;
    let mut far = reach;
    for axis in 0..3 {
        if direction[axis].abs() < 1e-9 {
            if origin[axis] < bounds.min[axis] || origin[axis] > bounds.max[axis] { return None; }
        } else {
            let a = (bounds.min[axis] - origin[axis]) / direction[axis];
            let b = (bounds.max[axis] - origin[axis]) / direction[axis];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far { return None; }
        }
    }
    Some(near)
}

#[test]
fn reach_ray_respects_direction_distance_and_box_edges() {
    let bounds = Aabb::from_corners([-0.3, 0.0, 3.0], [0.3, 1.8, 3.6]);
    assert_eq!(ray_box([0.0, 1.6, 0.0], [0.0, 0.0, 1.0], bounds, 3.0), Some(3.0));
    assert_eq!(ray_box([0.0, 1.6, 0.0], [0.0, 0.0, 1.0], bounds, 2.9), None);
    assert_eq!(ray_box([0.4, 1.6, 0.0], [0.0, 0.0, 1.0], bounds, 6.0), None);
    assert_eq!(ray_box([0.0, 1.6, 0.0], [0.0, 0.0, -1.0], bounds, 6.0), None);
}

pub fn horizontal_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = b[0] - a[0];
    let dz = b[2] - a[2];
    (dx * dx + dz * dz).sqrt()
}

/// Degrees, in -180..180.
pub fn wrap_degrees(degrees: f32) -> f32 {
    let mut d = degrees % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    d
}

/// The yaw that looks from `eye` at `at`.
pub fn yaw_to(eye: [f64; 3], at: [f64; 3]) -> f32 {
    let dx = at[0] - eye[0];
    let dz = at[2] - eye[2];
    ((-dx).atan2(dz).to_degrees() as f32).rem_euclid(360.0)
}

/// The pitch that looks from `eye` at `at`; negative looks up.
pub fn pitch_to(eye: [f64; 3], at: [f64; 3]) -> f32 {
    let dy = at[1] - eye[1];
    let flat = horizontal_distance(eye, at);
    -(dy.atan2(flat).to_degrees() as f32)
}

/// The unit vector a view with `yaw`/`pitch` looks along.
pub fn look_vector(yaw: f32, pitch: f32) -> [f64; 3] {
    let yaw = f64::from(yaw).to_radians();
    let pitch = f64::from(pitch).to_radians();
    [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ]
}

/// The angle in degrees between two views (0 is the same direction).
pub fn angle_between(a: (f32, f32), b: (f32, f32)) -> f32 {
    let va = look_vector(a.0, a.1);
    let vb = look_vector(b.0, b.1);
    let dot = (va[0] * vb[0] + va[1] * vb[1] + va[2] * vb[2]).clamp(-1.0, 1.0);
    dot.acos().to_degrees() as f32
}

/// Whether `target` lies within `fov` degrees of the current view. `fov >= 360`
/// accepts everything; `fov <= 0` accepts only the exact direction.
pub fn in_fov(current: (f32, f32), target: (f32, f32), fov: f32) -> bool {
    fov >= 360.0 || angle_between(current, target) <= fov.max(0.0) * 0.5
}

/// Moves `current` at most `max_step` degrees towards `target`, the short way
/// round the circle.
pub fn step_yaw(current: f32, target: f32, max_step: f32) -> f32 {
    let diff = wrap_degrees(target - current);
    if diff.abs() <= max_step {
        target.rem_euclid(360.0)
    } else {
        (current + diff.signum() * max_step).rem_euclid(360.0)
    }
}

/// Like [`step_yaw`] but for pitch, clamped to the legal -90..90.
pub fn step_pitch(current: f32, target: f32, max_step: f32) -> f32 {
    let diff = target - current;
    if diff.abs() <= max_step {
        target.clamp(-90.0, 90.0)
    } else {
        (current + diff.signum() * max_step).clamp(-90.0, 90.0)
    }
}

/// Click pacing: `cps` clicks a second, never more than one a tick, `ticks`
/// being 20 a second. `tick` returns true on the ticks a click is due.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClickTimer {
    credit: f64,
}

impl ClickTimer {
    pub fn tick(&mut self, cps: f64) -> bool {
        let cps = if cps.is_finite() { cps } else { 0.0 };
        self.credit += cps.clamp(0.0, 20.0) / 20.0;
        if self.credit >= 1.0 {
            self.credit -= 1.0;
            true
        } else {
            false
        }
    }

    pub fn reset(&mut self) {
        self.credit = 0.0;
    }
}

/// One decimal place, as the ESP labels show distances.
pub fn meters(distance: f64) -> String {
    if distance.is_finite() && distance < 1000.0 {
        format!("{distance:.1}m")
    } else {
        "--".to_owned()
    }
}

/// The item a scan found: its position and the block id that matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub pos: [i32; 3],
    pub id: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn yaw_follows_minecraft_conventions() {
        assert!(close(yaw_to([0.0; 3], [0.0, 0.0, 1.0]), 0.0));
        assert!(close(yaw_to([0.0; 3], [-1.0, 0.0, 0.0]), 90.0));
        assert!(close(yaw_to([0.0; 3], [1.0, 0.0, 0.0]), 270.0));
        assert!(close(pitch_to([0.0; 3], [0.0, 1.0, 1.0]), -45.0));
        assert!(close(pitch_to([0.0; 3], [0.0, -1.0, 1.0]), 45.0));
    }

    #[test]
    fn look_vector_and_angle_agree() {
        let v = look_vector(0.0, 0.0);
        assert!((v[2] - 1.0).abs() < 1e-9);
        let v = look_vector(90.0, 0.0);
        assert!((v[0] + 1.0).abs() < 1e-9);
        let v = look_vector(0.0, -90.0);
        assert!((v[1] - 1.0).abs() < 1e-9);
        assert!(close(angle_between((0.0, 0.0), (45.0, 0.0)), 45.0));
        assert!(close(angle_between((0.0, 0.0), (0.0, 0.0)), 0.0));
        assert!(close(angle_between((0.0, 0.0), (180.0, 0.0)), 180.0));
    }

    #[test]
    fn fov_holds_the_cone_it_says() {
        assert!(in_fov((0.0, 0.0), (0.0, 0.0), 60.0));
        assert!(in_fov((0.0, 0.0), (29.0, 0.0), 60.0));
        assert!(!in_fov((0.0, 0.0), (31.0, 0.0), 60.0));
        assert!(in_fov((0.0, 0.0), (179.0, 0.0), 360.0));
    }

    #[test]
    fn steps_take_the_short_way_and_stop_on_target() {
        assert!(close(step_yaw(350.0, 10.0, 5.0), 355.0));
        assert!(close(step_yaw(10.0, 350.0, 5.0), 5.0));
        assert!(close(step_yaw(0.0, 30.0, 45.0), 30.0));
        assert!(close(step_pitch(0.0, -60.0, 20.0), -20.0));
        assert!(close(step_pitch(0.0, -95.0, 90.0), -90.0));
    }

    #[test]
    fn boxes_give_twelve_edges_and_six_faces() {
        let aabb = Aabb::from_corners([0.0; 3], [1.0, 2.0, 3.0]);
        let corners = aabb.corners();
        assert_eq!(corners[6], [1.0, 2.0, 3.0]);
        assert_eq!(EDGES.len(), 12);
        assert_eq!(aabb.faces().len(), 6);
        // every edge joins two corners of one axis line
        for (a, b) in EDGES {
            let differ = (0..3).filter(|i| corners[a][*i] != corners[b][*i]).count();
            assert_eq!(differ, 1);
        }
        assert_eq!(aabb.center(), [0.5, 1.0, 1.5]);
        assert_eq!(aabb.grow(1.0).min, [-1.0; 3]);
    }

    #[test]
    fn click_timer_respects_cps_and_one_a_tick() {
        let mut timer = ClickTimer::default();
        assert!(!timer.tick(0.0));
        let mut clicks = 0;
        for _ in 0..20 {
            if timer.tick(10.0) {
                clicks += 1;
            }
        }
        assert_eq!(clicks, 10);
        let mut fast = ClickTimer::default();
        let mut clicks = 0;
        for _ in 0..20 {
            if fast.tick(50.0) {
                clicks += 1;
            }
        }
        assert_eq!(clicks, 20);
        assert_eq!(meters(12.34), "12.3m");
        assert_eq!(meters(f64::NAN), "--");
    }
}
