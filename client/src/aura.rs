//! KillAura. One clean implementation: aim, always auto-jump, attack only on
//! the descent when the weapon is fully charged. There is no "crit on/off":
//! every attack it makes is meant to be a critical hit.
//!
//! Besides the original V2/V3/V5 modes there are two v6 variants:
//! - **Predict**: if a wall blocks the shot, it looks whether going over the
//!   wall (jump crit) or around its nearer end is cheaper and pre-aims at the
//!   crest or the gap accordingly.
//! - **Funtime**: noisy aim at the nearest visible point of the nearest
//!   visible hitbox. V6 criticals (the automatic jump) can be switched off,
//!   in which case v6 aims and clicks without jumping.
//!
//! On a client the SDK exposes the local player's synced attribute map, so
//! the attack cooldown comes from `minecraft:attack_speed`. If that read is
//! unavailable, a per-weapon fallback is used so the clock never stalls.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Disabled,
    Paused,
    NoTarget,
    Cooldown,
    Aiming,
    Falling,
    Ready,
    Unavailable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Disabled => "ВЫКЛЮЧЕНО",
            Self::Paused => "ПАУЗА",
            Self::NoTarget => "НЕТ ЦЕЛИ",
            Self::Cooldown => "ОТКАТ ОРУЖИЯ",
            Self::Aiming => "НАВЕДЕНИЕ / ПРЕГРАДА",
            Self::Falling => "ПРЫЖОК / ПАДЕНИЕ",
            Self::Ready => "АТАКА",
            Self::Unavailable => "АТАКА НЕДОСТУПНА",
        }
    }
}

/// The attack clock and jump cadence. Ticks are counted locally; the clock is
/// reset by the actual `minecraft:attack` packet, an item change and a missed
/// swing, so it always matches the server's charge as far as the client can.
pub struct Aura {
    pub status: Status,
    pub target: u32,
    pub attacks: u32,
    elapsed: u32,
    item: Option<ItemKey>,
    initialized: bool,
    last_jump: Option<u32>,
    // Aim/click randomness for the V3 "bypass" mode. A small xorshift PRNG
    // keeps it dependency-free and per-session unique.
    rng: u64,
    noise: [f32; 2],
    noise_tick: u32,
    last_click: Option<u32>,
}

impl Default for Aura {
    fn default() -> Self {
        Self {
            status: Status::Disabled,
            target: 0,
            attacks: 0,
            elapsed: 0,
            item: None,
            initialized: false,
            last_jump: None,
            rng: 0x9E37_79B9_7F4A_7C15,
            noise: [0.0, 0.0],
            noise_tick: 0,
            last_click: None,
        }
    }
}

impl Aura {
    /// Advance the clock once per game tick. A different held item restarts
    /// the cooldown exactly as vanilla does.
    pub fn tick(&mut self, now: u32, item: Option<ItemKey>) {
        if !self.initialized || self.item != item {
            self.elapsed = 0;
            self.item = item;
            self.initialized = true;
        } else {
            self.elapsed = self.elapsed.saturating_add(1);
        }
        let _ = now;
    }

    /// Attack charge in `0..=1` for an attack-speed attribute value.
    pub fn charge(&self, speed: f64, ahead: f32) -> f32 {
        if !speed.is_finite() || speed <= 0.0 {
            return 0.0;
        }
        ((self.elapsed as f32 + ahead) / (20.0 / speed) as f32).clamp(0.0, 1.0)
    }

    /// Whether the weapon has enough charge for the server to count a crit
    /// (`getAttackStrengthScale` above 0.9).
    pub fn ready(&self, speed: f64) -> bool {
        if !speed.is_finite() || speed <= 0.0 {
            return false;
        }
        self.charge(speed, 0.0) >= 0.9
    }

    pub fn reset_charge(&mut self, attack: bool) {
        self.elapsed = 0;
        if attack {
            self.attacks = self.attacks.saturating_add(1);
        }
    }

    pub fn pause(&mut self, status: Status) {
        self.target = 0;
        self.status = status;
    }

    /// Rate-limits auto-jumps so a released key or a refused jump does not
    /// spam the input every tick.
    pub fn jump(&mut self, now: u32) -> bool {
        if self.last_jump.is_some_and(|tick| now.wrapping_sub(tick) < 8) {
            return false;
        }
        self.last_jump = Some(now);
        true
    }

    /// Rate-limits V3/V5 clicks by a target CPS value.
    pub fn click_ready(&mut self, now: u32, cps: f64) -> bool {
        let interval = (20.0 / cps.clamp(1.0, 20.0)).max(1.0).round() as u32;
        if self.last_click.is_some_and(|tick| now.wrapping_sub(tick) < interval) {
            return false;
        }
        self.last_click = Some(now);
        true
    }

    /// A slowly changing aim offset in degrees. It is regenerated every few
    /// ticks so the crosshair drifts instead of snapping, which is what makes
    /// V3 look human to a rotation check.
    pub fn aim_noise(&mut self, now: u32, amount: f32) -> [f32; 2] {
        if now.wrapping_sub(self.noise_tick) >= 3 {
            self.noise_tick = now;
            let yaw = (self.random() * 2.0 - 1.0) * amount;
            let pitch = (self.random() * 2.0 - 1.0) * amount * 0.6;
            self.noise = [yaw, pitch];
        }
        self.noise
    }

    fn random(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        ((x >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

impl Mod {
    fn aura_on(host: &dyn ClientHost) -> bool {
        on(host, "killaura") || on(host, "hvh") || on(host, "criticals")
    }

    /// Selected KillAura mode: 0 = V2 crit, 1 = V3 anticheat bypass,
    /// 2 = V5 BedWars edge hits, 3 = V6 Predict, 4 = V6 Funtime. HvH always
    /// uses the crit mode because its whole point is landing critical hits;
    /// the other variants are opt-in.
    pub(super) fn ka_version(host: &dyn ClientHost) -> u8 {
        if on(host, "hvh") {
            return 0;
        }
        host.setting_choice("ka_version").unwrap_or(0).min(4) as u8
    }

    /// V6: whether its attacks are critical hits (automatic jump). Turning
    /// this off keeps the v6 aiming but clicks without jumping.
    pub(super) fn ka_v6_crits(host: &dyn ClientHost) -> bool {
        host.setting_bool("ka_v6_crit").unwrap_or(true)
    }

    /// First block cell whose collision shape cuts the straight segment
    /// `from -> to`. The segment is sampled cell by cell along the ray and
    /// each entered cell is tested precisely against its collision boxes, so
    /// slabs, stairs, fences and thin walls all count correctly.
    pub(super) fn first_block_on_segment(
        host: &dyn ClientHost,
        from: [f64; 3],
        to: [f64; 3],
    ) -> Option<[i32; 3]> {
        let delta = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if distance < 1e-6 {
            return None;
        }
        let direction = [delta[0] / distance, delta[1] / distance, delta[2] / distance];
        let steps = (distance / 0.08).ceil().max(1.0) as i32;
        let mut last = [i32::MIN; 3];
        for i in 0..=steps {
            let t = (i as f64 / steps as f64) * distance;
            let cell = [
                (from[0] + direction[0] * t).floor() as i32,
                (from[1] + direction[1] * t).floor() as i32,
                (from[2] + direction[2] * t).floor() as i32,
            ];
            if cell == last {
                continue;
            }
            last = cell;
            let boxes = host.block_collision(cell);
            if boxes.is_empty() {
                continue;
            }
            for bounds in boxes {
                let min = [
                    cell[0] as f64 + bounds[0],
                    cell[1] as f64 + bounds[1],
                    cell[2] as f64 + bounds[2],
                ];
                let max = [
                    cell[0] as f64 + bounds[3],
                    cell[1] as f64 + bounds[4],
                    cell[2] as f64 + bounds[5],
                ];
                if logic::ray_box(from, direction, Aabb::from_corners(min, max), distance).is_some()
                {
                    return Some(cell);
                }
            }
        }
        None
    }

    fn segment_clear(host: &dyn ClientHost, from: [f64; 3], to: [f64; 3]) -> bool {
        Self::first_block_on_segment(host, from, to).is_none()
    }

    /// V6 Predict: when a wall hides the target, work out which way is
    /// cheaper. Going over the wall means pre-aiming at the point of the
    /// hitbox that becomes visible from the crit-jump eyes (or, if the wall
    /// is too tall even for that, at the wall crest); going around means
    /// pre-aiming at the nearer end of the wall, where the target will show.
    pub(super) fn predict_aim(
        host: &dyn ClientHost,
        eye: [f64; 3],
        target: &Target,
        bounds: &Aabb,
    ) -> [f64; 3] {
        let aim = target.aim;
        let Some(wall) = Self::first_block_on_segment(host, eye, aim) else {
            return aim;
        };
        let min = bounds.min;
        let max = bounds.max;
        let height = max[1] - min[1];

        // Climb the wall column that blocks the shot to find its crest.
        let mut top = wall[1] + 1;
        while top < wall[1] + 16 && !host.block_collision([wall[0], top, wall[2]]).is_empty() {
            top += 1;
        }
        let crest = top as f64;

        // Points of the hitbox that the eyes would see during the crit jump.
        let jump_eye = [eye[0], eye[1] + 1.25, eye[2]];
        let nearest = [
            jump_eye[0].clamp(min[0], max[0]),
            jump_eye[1].clamp(min[1], max[1]),
            jump_eye[2].clamp(min[2], max[2]),
        ];
        let torso = combat_helpers::nearest_aim(jump_eye, min, max);
        let top_part = [target.center[0], max[1] - height * 0.12, target.center[2]];
        let middle = [target.center[0], min[1] + height * 0.55, target.center[2]];
        let mut over: Option<[f64; 3]> = None;
        for point in [nearest, torso, top_part, middle] {
            if Self::segment_clear(host, jump_eye, point) {
                over = Some(point);
                break;
            }
        }

        // Walk along the wall in both perpendicular directions to find the
        // first gap wide enough for a shot. Only check the top row of the
        // wall: a column is "wall" while its crest cell is solid.
        let horizontal = [target.center[0] - eye[0], target.center[2] - eye[2]];
        let run = (horizontal[0] * horizontal[0] + horizontal[1] * horizontal[1])
            .sqrt()
            .max(1e-6);
        let perp = [-horizontal[1] / run, horizontal[0] / run];
        let base = [wall[0] as f64 + 0.5, wall[2] as f64 + 0.5];
        let crest_row = [top - 1, top];
        let free_at = |x: f64, z: f64| -> bool {
            let cx = x.floor() as i32;
            let cz = z.floor() as i32;
            crest_row
                .iter()
                .all(|&y| host.block_collision([cx, y, cz]).is_empty())
        };
        let mut end: Option<(f64, [f64; 3])> = None;
        for sign in [1.0_f64, -1.0_f64] {
            let mut s = 0.5;
            while s < 14.0 {
                let x = base[0] + perp[0] * s * sign;
                let z = base[1] + perp[1] * s * sign;
                if free_at(x, z) {
                    let gap_x = x + perp[0] * 0.5 * sign;
                    let gap_z = z + perp[1] * 0.5 * sign;
                    if free_at(gap_x, gap_z) {
                        // Pick the height at the gap closest to the target
                        // torso whose line of sight is open.
                        let torso_y = min[1] + height * 0.6;
                        for y in [torso_y, aim[1], target.center[1], eye[1]] {
                            let y = y.clamp(min[1] + 0.15, max[1] - 0.05);
                            let point = [gap_x, y, gap_z];
                            if Self::segment_clear(host, eye, point) {
                                if end.is_none_or(|(best, _)| s < best) {
                                    end = Some((s, point));
                                }
                                break;
                            }
                        }
                    }
                    break;
                }
                s += 0.25;
            }
        }

        // Rough "swing" cost of each route: the extra height the crit jump
        // has to cover against the sideways distance to the wall's end.
        let over_cost = (crest - eye[1]).max(0.0) + 0.75;
        if let Some((s, point)) = end {
            if s < over_cost {
                return point;
            }
        }
        if let Some(point) = over {
            return point;
        }
        // Neither route is open yet: wait aimed at the wall crest, ready to
        // pick the target up as soon as the jump brings it into view.
        [wall[0] as f64 + 0.5, crest + 0.2, wall[2] as f64 + 0.5]
    }

    /// V6 Funtime: the nearest point of the hitbox to the eyes that is not
    /// hidden behind a block right now. Falls back to the torso point.
    pub(super) fn funtime_aim(
        host: &dyn ClientHost,
        eye: [f64; 3],
        bounds: &Aabb,
        _rotation: (f32, f32),
    ) -> Option<[f64; 3]> {
        let min = bounds.min;
        let max = bounds.max;
        let center = bounds.center();
        let height = max[1] - min[1];
        let nearest = [
            eye[0].clamp(min[0], max[0]),
            eye[1].clamp(min[1], max[1]),
            eye[2].clamp(min[2], max[2]),
        ];
        let torso = combat_helpers::nearest_aim(eye, min, max);
        let mut candidates = vec![nearest, torso];
        let mid_y = min[1] + height * 0.55;
        let low_y = min[1] + height * 0.35;
        let inset_x = (max[0] - min[0]) * 0.3;
        let inset_z = (max[2] - min[2]) * 0.3;
        for y in [mid_y, low_y, max[1] - height * 0.12] {
            candidates.push([center[0], y, center[2]]);
            for (dx, dz) in [
                (inset_x, inset_z),
                (inset_x, -inset_z),
                (-inset_x, inset_z),
                (-inset_x, -inset_z),
            ] {
                candidates.push([center[0] + dx, y, center[2] + dz]);
            }
        }
        let mut best: Option<([f64; 3], f64)> = None;
        for point in candidates {
            if !Self::segment_clear(host, eye, point) {
                continue;
            }
            let distance = logic::distance(eye, point);
            if best.is_none_or(|(_, current)| distance < current) {
                best = Some((point, distance));
            }
        }
        Some(best.map(|(point, _)| point).unwrap_or(torso))
    }

    /// V5: whether the target stands close enough to a drop for a knockback
    /// hit to push it off. True when the block under the target is air, or
    /// when the centre is supported but a neighbouring block is not.
    fn edge_target(host: &dyn ClientHost, target: &Target) -> bool {
        let Some(bounds) = target.entity.bounding_box(host) else {
            return false;
        };
        let min = bounds[0];
        let max = bounds[1];
        let cx = (min[0] + max[0]) * 0.5;
        let cz = (min[2] + max[2]) * 0.5;
        let foot = (min[1] + 0.05).floor() as i32;
        let solid = |x: f64, z: f64| {
            !host
                .block_collision([x.floor() as i32, foot - 1, z.floor() as i32])
                .is_empty()
        };
        if !solid(cx, cz) {
            return true;
        }
        for (dx, dz) in [
            (0.85, 0.0),
            (-0.85, 0.0),
            (0.0, 0.85),
            (0.0, -0.85),
            (0.6, 0.6),
            (0.6, -0.6),
            (-0.6, 0.6),
            (-0.6, -0.6),
        ] {
            if !solid(cx + dx, cz + dz) {
                return true;
            }
        }
        false
    }

    fn attack_speed(host: &dyn ClientHost) -> f64 {
        let from_attr = host
            .local_player()
            .and_then(|p| host.living(p.entity()))
            .and_then(|l| l.attribute_value(host, "minecraft:attack_speed"))
            .filter(|s| s.is_finite() && *s > 0.0);
        let fallback = held_attack_speed(host);
        match (from_attr, fallback) {
            // A weapon name gives a reliable lower bound; taking the minimum
            // only ever makes the clock wait longer, never attack too early.
            (Some(attr), Some(weapon)) => attr.min(weapon),
            (Some(attr), None) => attr,
            (None, Some(weapon)) => weapon,
            (None, None) => 4.0,
        }
    }

    pub(super) fn combat_charge(&self, host: &dyn ClientHost, ahead: f32) -> f32 {
        self.killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .charge(Self::attack_speed(host), ahead)
    }

    pub(super) fn combat_clock(&self, host: &dyn ClientHost) {
        if on(host, "killaura_v2") {
            set_on(host, "killaura", true);
            set_on(host, "killaura_v2", false);
        }
        let item = main_hand(host).map(|s| s.item());
        let mut state = self.killaura.lock().unwrap_or_else(|p| p.into_inner());
        if host.local_player().is_none() {
            *state = Aura::default();
            return;
        }
        state.tick(self.tick_now(), item);
    }

    fn combat_blocked(&self, host: &dyn ClientHost) -> bool {
        !host.playing()
            || Self::menu_open(host)
            || host.observed_screen_id().is_some()
            || fc::active()
            || perspective::view().is_some()
            || on(host, "automine")
            || on(host, "housebuilder")
            || on(host, "scaffold")
            || self.pearl_restore.load(Relaxed) > 0
    }

    fn combat_status(&self, status: Status) {
        self.killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .status = status;
    }

    pub(super) fn combat_tick(&self, host: &mut dyn ClientHost) {
        if self.combat_blocked(host) || !Self::aura_on(host) {
            self.killaura
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pause(if Self::aura_on(host) {
                    Status::Paused
                } else {
                    Status::Disabled
                });
            self.release_combat_jump(host);
            if !self.combat_blocked(host) {
                if on(host, "fullrange") {
                    self.fullrange_combat(host);
                } else if on(host, "mace") {
                    self.mace_combat(host);
                }
            }
            return;
        }

        let range = self.melee_range(host);
        let previous = self
            .killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .target;
        let Some(target) = find_target_preferred(host, range, false, previous) else {
            self.killaura
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pause(Status::NoTarget);
            self.release_combat_jump(host);
            return;
        };
        self.killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .target = target.entity.id();

        let Some(player) = host.local_player() else { return };
        let (Some(eye), Some(rotation)) = (
            player.entity().eye_position(host),
            player.entity().rotation(host),
        ) else {
            return;
        };
        let version = Self::ka_version(host);
        let speed = f64_of(host, "ka_speed", 40.0).clamp(1.0, 100.0) as f32;
        let now = self.tick_now();
        let bounds = target
            .entity
            .bounding_box(host)
            .map(|b| Aabb::from_corners(b[0], b[1]));
        let aim = if version == 3 {
            bounds
                .as_ref()
                .map(|b| Self::predict_aim(host, eye, &target, b))
                .unwrap_or(target.aim)
        } else if version == 4 {
            bounds
                .as_ref()
                .and_then(|b| Self::funtime_aim(host, eye, b, (rotation[0], rotation[1])))
                .unwrap_or(target.aim)
        } else {
            target.aim
        };
        let mut yaw = logic::step_yaw(rotation[0], logic::yaw_to(eye, aim), speed);
        let mut pitch = logic::step_pitch(rotation[1], logic::pitch_to(eye, aim), speed);
        if version == 1 || version == 4 {
            let amount = f64_of(host, "ka_noise", 2.5).clamp(0.0, 10.0) as f32;
            if amount > 0.0 {
                let noise = self
                    .killaura
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .aim_noise(now, amount);
                yaw += noise[0];
                pitch = (pitch + noise[1]).clamp(-90.0, 90.0);
            }
        }
        if host.set_local_rotation(yaw, pitch).is_err() {
            return;
        }

        let charge = self.combat_charge(host, 0.0);

        // V3: no jumping. Click through the weapon cooldown with a random-ish
        // aim offset and a CPS cap, while moving normally.
        if version == 1 {
            let cps = f64_of(host, "ka_cps", 8.0).clamp(1.0, 20.0);
            let in_sight = self.target_in_sight(host, &target, range);
            if !in_sight {
                self.combat_status(Status::Aiming);
                return;
            }
            let click = {
                let mut state = self.killaura.lock().unwrap_or_else(|p| p.into_inner());
                state.click_ready(now, cps)
            };
            if charge >= 0.55 && click {
                self.combat_status(Status::Ready);
                self.aura_click.store(now, Relaxed);
                let _ = host.click_mapping("key.attack");
            } else {
                self.combat_status(Status::Cooldown);
            }
            return;
        }

        // V5: an enemy standing on an edge gets an immediate hit, crit or not.
        if version == 2 && Self::edge_target(host, &target) {
            let cps = f64_of(host, "ka_cps", 12.0).clamp(1.0, 20.0);
            let in_sight = self.target_in_sight(host, &target, range);
            if !in_sight {
                self.combat_status(Status::Aiming);
                return;
            }
            let click = {
                let mut state = self.killaura.lock().unwrap_or_else(|p| p.into_inner());
                state.click_ready(now, cps)
            };
            if click {
                self.combat_status(Status::Ready);
                self.aura_click.store(now, Relaxed);
                let _ = host.click_mapping("key.attack");
            } else {
                self.combat_status(Status::Cooldown);
            }
            return;
        }

        // V6 without crits: no jumps, paced clicks through the cooldown, with
        // the v6 aim (Predict over/around walls, Funtime noisy hitboxes).
        if version >= 3 && !Self::ka_v6_crits(host) {
            let cps = f64_of(host, "ka_cps", 10.0).clamp(1.0, 20.0);
            let in_sight = self.target_in_sight(host, &target, range);
            if !in_sight {
                self.combat_status(Status::Aiming);
                return;
            }
            let click = {
                let mut state = self.killaura.lock().unwrap_or_else(|p| p.into_inner());
                state.click_ready(now, cps)
            };
            if charge >= 0.55 && click {
                self.combat_status(Status::Ready);
                self.aura_click.store(now, Relaxed);
                let _ = host.click_mapping("key.attack");
            } else {
                self.combat_status(Status::Cooldown);
            }
            return;
        }

        // Descending: this is the critical window. Attack only here, once the
        // weapon is charged.
        if self.falling() {
            if charge < 0.9 {
                self.combat_status(Status::Cooldown);
                return;
            }
            if host.local_item_use().is_some() {
                self.combat_status(Status::Unavailable);
                return;
            }
            if !self.target_in_sight(host, &target, range) {
                self.combat_status(Status::Aiming);
                return;
            }
            self.combat_status(Status::Ready);
            let _ = host.click_mapping("key.attack");
            return;
        }

        // Standing or rising: jump. The hit lands on the way down.
        self.combat_status(Status::Cooldown);
        {
            let mut state = self.killaura.lock().unwrap_or_else(|p|p.into_inner());
            if charge >= 0.9 && self.critical_environment(host) && state.jump(self.tick_now()) {
                drop(state);
                self.jump_for_crit(host);
                self.combat_status(Status::Falling);
            }
        }
    }

    pub(super) fn melee_range(&self, host: &dyn ClientHost) -> f64 {
        let reach = host
            .local_player()
            .and_then(|p| host.living(p.entity()))
            .and_then(|l| l.attribute_value(host, "minecraft:entity_interaction_range"))
            .unwrap_or(3.0);
        f64_of(host, "ka_range", 3.0).clamp(1.0, 6.0).min(reach)
    }

    fn release_combat_jump(&self, host: &mut dyn ClientHost) {
        if self.jump_release.swap(0, Relaxed) > 0 {
            let _ = host.set_mapping_down("key.jump", false);
        }
    }

    pub(super) fn target_in_sight(&self, host: &dyn ClientHost, target: &Target, range: f64) -> bool {
        let Some(player) = host.local_player() else {
            return false;
        };
        let (Some(eye), Some(rotation), Some(bounds)) = (
            player.entity().eye_position(host),
            player.entity().rotation(host),
            target.entity.bounding_box(host),
        ) else {
            return false;
        };
        let blocked = host
            .raycast(range as f32)
            .map(|h| logic::distance(eye, [h.x, h.y, h.z]))
            .unwrap_or(range)
            .min(range);
        logic::ray_box(
            eye,
            logic::look_vector(rotation[0], rotation[1]),
            Aabb::from_corners(bounds[0], bounds[1]),
            blocked,
        )
        .is_some()
    }

    /// Whether vanilla's critical-hit conditions hold for the local player:
    /// not in water or lava, not climbing, not flying and no blocking effect.
    /// Unknown reads are treated as "no obstacle" so a missing client read can
    /// never freeze the attack.
    pub(super) fn critical_environment(&self, host: &dyn ClientHost) -> bool {
        let Some(player) = host.local_player() else {
            return false;
        };
        let entity = player.entity();
        if let Some(fluids) = entity.fluid_heights(host) {
            if fluids.iter().any(|(id, height)| {
                *height > 0.0 && matches!(id.as_str(), "minecraft:water" | "minecraft:lava")
            }) {
                return false;
            }
        }
        if let Some(living) = host.living(entity) {
            if living.is_climbing(host).unwrap_or(false) {
                return false;
            }
            let effects = living.effects(host).unwrap_or_default();
            let blocked = ["minecraft:blindness", "minecraft:levitation", "minecraft:slow_falling"]
                .iter()
                .filter_map(|id| host.effect_key(id))
                .any(|key| effects.iter().any(|effect| effect.id == key));
            if blocked {
                return false;
            }
        }
        if player.abilities(host).map(|a| a.flying).unwrap_or(false) {
            return false;
        }
        true
    }

    /// All KillAura attacks go through this one vanilla dispatch callback.
    pub(super) fn combat_attack(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ClientAttackTargetEvent<'_>,
    ) -> Flow {
        if self.combat_blocked(host) {
            return Flow::Continue;
        }
        let range = self.melee_range(host);
        let previous = self
            .killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .target;
        let Some(target) = find_target_preferred(host, range, false, previous) else {
            return Flow::Continue;
        };
        // No protection here: a click that is not a critical hit still goes
        // through exactly as it would without the mod. The mod only redirects
        // to its own target during a genuine descent at full charge. Clicks
        // fired by V3/V5 mark a short window so they can bypass the crit gate.
        let now = self.tick_now();
        let marked = self.aura_click.load(Relaxed);
        let forced = marked != 0 && now.wrapping_sub(marked) <= 2;
        if forced {
            self.aura_click.store(0, Relaxed);
        }
        if !forced && !self.falling() {
            return Flow::Continue;
        }
        if !forced && self.combat_charge(host, 0.0) < 0.9 {
            return Flow::Continue;
        }
        if !self.target_in_sight(host, &target, range) {
            return Flow::Continue;
        }
        if !event.targets.contains(&target.entity) {
            event.targets.push(target.entity);
        }
        self.killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reset_charge(true);
        self.last_attack.store(self.tick_now(), Relaxed);
        self.watch_targets(host, event.targets);
        self.hit_flash.store(5, Relaxed);
        self.combat_status(Status::Ready);
        Flow::Continue
    }
}

/// The attack speed of the held item from its displayed name, as a lower
/// bound. `None` when the hand holds no weapon (a fist is 4.0).
fn held_attack_speed(host: &dyn ClientHost) -> Option<f64> {
    let stack = main_hand(host)?;
    let name = host.hover_name(&stack).to_lowercase();
    if name.contains("sword") || name.contains("меч") {
        Some(1.6)
    } else if name.contains("axe") || name.contains("топор") {
        // The slowest axe; waiting a little longer is safe.
        Some(0.8)
    } else if name.contains("trident") || name.contains("трезубец") {
        Some(1.1)
    } else if name.contains("mace") || name.contains("булава") {
        Some(0.6)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sword_charge_reaches_crit_threshold_at_twelve_ticks() {
        let mut a = Aura::default();
        for t in 0..12 {
            a.tick(t, Some(ItemKey(1)));
        }
        assert!(a.ready(1.6));
        assert!(a.charge(1.6, 0.0) >= 0.9);
    }

    #[test]
    fn fresh_clock_is_not_ready() {
        let a = Aura::default();
        assert!(!a.ready(1.6));
        assert_eq!(a.charge(1.6, 0.0), 0.0);
    }

    #[test]
    fn attack_packet_restarts_the_clock() {
        let mut a = Aura::default();
        for t in 0..20 {
            a.tick(t, Some(ItemKey(1)));
        }
        assert!(a.ready(1.6));
        a.reset_charge(true);
        assert!(!a.ready(1.6));
        assert_eq!(a.attacks, 1);
    }

    #[test]
    fn item_change_restarts_but_pause_does_not() {
        let mut a = Aura::default();
        for t in 0..20 {
            a.tick(t, Some(ItemKey(1)));
        }
        a.pause(Status::NoTarget);
        assert!(a.ready(1.6));
        a.tick(20, Some(ItemKey(2)));
        assert!(!a.ready(1.6));
    }

    #[test]
    fn jump_is_rate_limited() {
        let mut a = Aura::default();
        assert!(a.jump(10));
        assert!(!a.jump(14));
        assert!(a.jump(18));
    }
}
