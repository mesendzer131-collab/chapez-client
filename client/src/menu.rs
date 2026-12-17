use super::*;

impl Mod {
    pub(super) fn select_module(&self, index: u32) {
        if self.sel.swap(index, Relaxed) != index {
            self.ctl_sel.store(0, Relaxed);
            self.ctl_scroll.store(0, Relaxed);
            self.drag.store(-1, Relaxed);
        }
    }

    pub(super) fn select_category(&self, category: u32) {
        self.cat.store(category % CATS.len() as u32, Relaxed);
        self.sel.store(0, Relaxed);
        self.ctl_sel.store(0, Relaxed);
        self.ctl_scroll.store(0, Relaxed);
        self.list_scroll.store(0, Relaxed);
        self.drag.store(-1, Relaxed);
    }

    fn layout(&self) -> Lay {
        lay(
            f32::from_bits(self.scr_w.load(Relaxed)),
            f32::from_bits(self.scr_h.load(Relaxed)),
        )
    }

    pub(super) fn reveal_module(&self, host: &dyn ClientHost) {
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        let start = visuals::page_start(
            self.list_scroll.load(Relaxed) as usize,
            self.selected(host),
            mods(cat).len(),
            visible_rows(self.layout()),
        );
        self.list_scroll.store(start as u32, Relaxed);
    }

    pub(super) fn reveal_control(&self, host: &dyn ClientHost) {
        let total = controls(self.selected_mod(host).key).len();
        let start = visuals::page_start(
            self.ctl_scroll.load(Relaxed) as usize,
            self.ctl_sel.load(Relaxed) as usize,
            total,
            visible_controls(self.layout()),
        );
        self.ctl_scroll.store(start as u32, Relaxed);
    }

    pub(super) fn ui_switch(
        &self,
        draw: &mut dyn DrawContext,
        rect: [f32; 4],
        key: &str,
        active: bool,
        accent: u32,
    ) {
        let now = Instant::now();
        let target = if active { 1.0 } else { 0.0 };
        let t = {
            let mut states = self.switch_anim.lock().unwrap_or_else(|p| p.into_inner());
            let state = states.entry(key.to_owned()).or_insert((target, now));
            let elapsed = now
                .saturating_duration_since(state.1)
                .as_secs_f32()
                .min(0.15);
            state.0 += (target - state.0) * (1.0 - (-elapsed * 25.0).exp());
            state.1 = now;
            state.0
        };
        let [x, y, w, h] = rect;
        let bg_color = lerp_color(0x3dffffff, accent, t);
        fill_round(draw, rect, h * 0.5, bg_color);
        let diameter = h - 2.0;
        let knob_x = x + 1.0 + (w - diameter - 2.0) * t;
        fill_round(
            draw,
            [knob_x, y + 2.0, diameter, diameter * 0.55],
            diameter * 0.5,
            0x20000000,
        );
        fill_round(
            draw,
            [knob_x, y + 1.0, diameter, diameter],
            diameter * 0.5,
            lerp_color(0xffe9eef4, 0xffffffff, t),
        );
    }
}

pub(super) fn text_fit(
    draw: &mut dyn DrawContext,
    text: &str,
    at: [f32; 2],
    width: f32,
    color: u32,
) {
    let scale = (width / draw.text_width(text).max(1.0)).clamp(0.65, 1.0);
    let clipped = draw
        .push_clip([at[0], at[1] - 1.0, width.max(1.0), 12.0])
        .is_ok();
    if scale < 0.99 {
        scaled_text(draw, at[0], at[1] + 1.0, text, color, scale);
    } else {
        draw.text(text, at, color, false);
    }
    if clipped {
        let _ = draw.pop_clip();
    }
}

/// Enhanced text with glow effect for important labels
pub(super) fn text_glow(
    draw: &mut dyn DrawContext,
    text: &str,
    at: [f32; 2],
    color: u32,
    glow_color: u32,
    glow_intensity: f32,
) {
    // Glow layers
    let glow_alpha = ((glow_intensity * 64.0) as u32).min(64);
    let glow = accent_glow(glow_color, glow_alpha);
    
    // Multiple offset layers for glow
    for offset in &[2.0f32, 1.5, 1.0, 0.5] {
        scaled_text(draw, at[0] - offset, at[1], text, glow, 0.95);
        scaled_text(draw, at[0] + offset, at[1], text, glow, 0.95);
    }
    
    // Main text on top
    draw.text(text, at, color, false);
}

pub(super) fn scrollbar(
    draw: &mut dyn DrawContext,
    rect: [f32; 4],
    start: usize,
    total: usize,
    visible: usize,
    accent: u32,
) {
    if total <= visible {
        return;
    }
    let [x, y, w, h] = rect;
    
    // Track background with gradient
    fill_round(draw, rect, w * 0.5, 0x1affffff);
    draw.fill_gradient([x, y, w, h], 0x12ffffff, 0x08ffffff);
    
    // Scrollbar thumb with glow
    let thumb = (h * visible as f32 / total as f32).max(12.0).min(h);
    let progress = start as f32 / total.saturating_sub(visible).max(1) as f32;
    let thumb_y = y + (h - thumb) * progress;
    
    // Thumb shadow for depth
    fill_round(draw, [x - 1.0, thumb_y, w + 2.0, thumb * 0.5], w * 0.5, 0x0c000000);
    
    // Main thumb with accent
    let thumb_color = accent_glow(accent, 0xc0);
    fill_round(draw, [x, thumb_y, w, thumb], w * 0.5, thumb_color);
    
    // Highlight on thumb
    fill_round(
        draw,
        [x + 1.0, thumb_y + 1.0, w - 2.0, thumb * 0.3],
        w * 0.5,
        0x1effffff,
    );
    
    // Glow effect around thumb
    round_outline(
        draw,
        [x - 1.0, thumb_y - 1.0, w + 2.0, thumb + 2.0],
        w * 0.5 + 1.0,
        accent_glow(accent, 0x40),
    );
}
