//! Small build plans and vanilla UseItemOn encoding; no movement packets.
pub type Pos = [i32; 3];

pub fn house(center: Pos, forward: [i32; 2]) -> Vec<Pos> {
    let mut plan = Vec::new();
    // A 5 x 5 shelter, three blocks of headroom and a two-block doorway.
    for y in -1..=3 {
        for x in -2i32..=2 {
            for z in -2i32..=2 {
                let shell = y == -1 || y == 3 || x.abs() == 2 || z.abs() == 2;
                let door = x == forward[0] * 2 && z == forward[1] * 2 && (y == 0 || y == 1);
                if shell && !door {
                    plan.push([center[0] + x, center[1] + y, center[2] + z]);
                }
            }
        }
    }
    plan
}

pub fn direction(yaw: f32) -> [i32; 2] {
    match ((yaw / 90.0).round() as i32).rem_euclid(4) {
        0 => [0, 1], 1 => [-1, 0], 2 => [0, -1], _ => [1, 0],
    }
}

pub fn neighbors(target: Pos) -> [(Pos, u8, [f32; 3]); 6] {
    let [x, y, z] = target;
    [
        ([x, y - 1, z], 1, [0.5, 1.0, 0.5]),
        ([x - 1, y, z], 5, [1.0, 0.5, 0.5]),
        ([x + 1, y, z], 4, [0.0, 0.5, 0.5]),
        ([x, y, z - 1], 3, [0.5, 0.5, 1.0]),
        ([x, y, z + 1], 2, [0.5, 0.5, 0.0]),
        ([x, y + 1, z], 0, [0.5, 0.0, 0.5]),
    ]
}

pub fn use_on(pos: Pos, face: u8, cursor: [f32; 3]) -> Vec<u8> {
    let packed = ((pos[0] as u64 & 0x3ffffff) << 38)
        | ((pos[2] as u64 & 0x3ffffff) << 12) | (pos[1] as u64 & 0xfff);
    let mut bytes = vec![0]; // main hand
    bytes.extend_from_slice(&packed.to_be_bytes());
    bytes.push(face);
    for value in cursor { bytes.extend_from_slice(&value.to_be_bytes()); }
    // No local prediction is registered by raw submissions. Zero cannot advance
    // the server's acknowledgement past the engine's pending predictions.
    bytes.extend_from_slice(&[0, 0, 0]); // outside block, inside border, sequence 0
    bytes
}

#[derive(Default)]
pub struct BuildState {
    pub plan: Vec<Pos>,
    pub anchor: Option<Pos>,
    pub pending: Vec<(Pos, u32)>,
    pub next_tick: u32,
    /// V2 scaffold: aim drift that is regenerated every few ticks, in degrees.
    pub noise: [f32; 2],
    pub noise_tick: u32,
    /// The tick the next client-side click is allowed on.
    pub next_click: u32,
    /// Feet position of the previous tick, for tower detection.
    pub last_feet: Option<[f64; 3]>,
    /// Smoothed horizontal direction of travel, so a legit bridge can keep
    /// facing back down the path while the blocks go out in front.
    pub bridge_dir: Option<[f64; 2]>,
    /// Tick until which the legit bridge still owns the camera and movement.
    pub legit_until: u32,
    /// xorshift state for click and aim jitter; zero reseeds from the tick.
    pub rng: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shelter_has_floor_roof_clear_interior_and_door() {
        for yaw in [0.0, 90.0, 180.0, -90.0] {
            let forward = direction(yaw);
            let plan = house([10, 64, -10], forward);
            assert_eq!(plan.len(), 96);
            assert!(plan.contains(&[10, 63, -10]));
            assert!(plan.contains(&[10, 67, -10]));
            assert!(!plan.contains(&[10, 64, -10]));
            assert!(!plan.contains(&[10 + forward[0] * 2, 65, -10 + forward[1] * 2]));
            assert_eq!(plan.iter().collect::<std::collections::HashSet<_>>().len(), plan.len());
        }
    }
    #[test]
    fn vanilla_packet_body_matches_negative_position_fixture() {
        let body = use_on([-1, 64, -2], 1, [0.5, 1.0, 0.5]);
        assert_eq!(body, vec![0, 255, 255, 255, 255, 255, 255, 224, 64,
            1, 63, 0, 0, 0, 63, 128, 0, 0, 63, 0, 0, 0, 0, 0, 0]);
    }
}
