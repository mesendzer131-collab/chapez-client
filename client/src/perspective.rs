use std::cell::RefCell;

#[derive(Clone, Copy)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub previous: u8,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

pub fn start(yaw: f32, pitch: f32, previous: u8) {
    VIEW.with_borrow_mut(|view| {
        *view = Some(View {
            yaw,
            pitch,
            previous,
        })
    });
}

pub fn view() -> Option<View> {
    VIEW.with_borrow(|view| *view)
}

pub fn stop() -> Option<u8> {
    VIEW.with_borrow_mut(|view| view.take().map(|view| view.previous))
}

pub fn turn(x: f64, y: f64) -> bool {
    VIEW.with_borrow_mut(|view| {
        let Some(view) = view.as_mut() else {
            return false;
        };
        view.yaw += (x * 0.15) as f32;
        view.pitch = (view.pitch + (y * 0.15) as f32).clamp(-89.9, 89.9);
        true
    })
}

pub fn orbit(
    anchor: [f64; 3],
    yaw: f32,
    pitch: f32,
    distance: f64,
    blocked: impl Fn([f64; 3]) -> bool,
) -> [f64; 3] {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let look = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    let steps = (distance * 10.0).ceil().max(1.0) as usize;
    let mut last = anchor;
    for step in 1..=steps {
        let length = distance * step as f64 / steps as f64;
        let next = std::array::from_fn(|axis| anchor[axis] - look[axis] * length);
        if blocked(next) {
            break;
        }
        last = next;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_view_turns_and_restores_the_original_camera_type() {
        assert!(!turn(1.0, 1.0));
        start(10.0, 20.0, 2);
        assert!(turn(100.0, 1000.0));
        let current = view().unwrap();
        assert_eq!(current.yaw, 25.0);
        assert_eq!(current.pitch, 89.9);
        assert_eq!(stop(), Some(2));
        assert!(view().is_none());
    }

    #[test]
    fn orbit_follows_the_anchor_and_stops_before_a_wall() {
        let anchor = [10.0, 65.0, 20.0];
        assert_eq!(orbit(anchor, 0.0, 0.0, 4.0, |_| false), [10.0, 65.0, 16.0]);
        let clipped = orbit(anchor, 0.0, 0.0, 4.0, |p| p[2] < 18.0);
        assert!((clipped[2] - 18.0).abs() < 0.11);
        assert_eq!(clipped[0], anchor[0]);
    }
}
