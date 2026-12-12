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
}
