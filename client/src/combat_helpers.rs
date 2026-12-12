// End slightly above the original feet so that the final descending movement
// does not collide with the floor and clear the server's fall distance.
pub const PACKET_CRIT_OFFSETS: [f64; 3] = [0.0625, 0.03125, 0.00001];

pub fn position_packet(position: [f64; 3], offset: f64) -> Vec<u8> {
    let mut body = Vec::with_capacity(25);
    for coordinate in [position[0], position[1] + offset, position[2]] {
        body.extend_from_slice(&coordinate.to_be_bytes());
    }
    body.push(0); // on-ground and horizontal-collision flags are both false.
    body
}

pub fn animal(kind: &str) -> bool {
    matches!(kind, "minecraft:cow" | "minecraft:pig" | "minecraft:sheep" | "minecraft:chicken"
        | "minecraft:rabbit" | "minecraft:horse" | "minecraft:donkey" | "minecraft:mule"
        | "minecraft:llama" | "minecraft:trader_llama" | "minecraft:goat" | "minecraft:mooshroom"
        | "minecraft:wolf" | "minecraft:cat" | "minecraft:ocelot" | "minecraft:fox"
        | "minecraft:polar_bear" | "minecraft:panda" | "minecraft:bee" | "minecraft:turtle"
        | "minecraft:frog" | "minecraft:axolotl" | "minecraft:camel" | "minecraft:sniffer"
        | "minecraft:armadillo" | "minecraft:parrot" | "minecraft:dolphin" | "minecraft:squid"
        | "minecraft:glow_squid" | "minecraft:cod" | "minecraft:salmon" | "minecraft:tropical_fish"
        | "minecraft:pufferfish" | "minecraft:tadpole")
}

/// Keep the aim just inside the nearest face to avoid grazing a box edge.
pub fn nearest_aim(eye: [f64; 3], min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| {
        let inset = ((max[axis] - min[axis]) * 0.1).min(0.03);
        eye[axis].clamp(min[axis] + inset, max[axis] - inset)
    })
}

pub fn pearl_pitch(horizontal: f64, rise: f64) -> Option<f32> {
    let speed: f64 = 1.5;
    let gravity = 0.03;
    let v2 = speed * speed;
    let discriminant = v2 * v2 - gravity * (gravity * horizontal * horizontal + 2.0 * rise * v2);
    if horizontal < 0.1 || discriminant < 0.0 { return None; }
    Some(-((v2 - discriminant.sqrt()) / (gravity * horizontal)).atan().to_degrees() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_crit_descent_stays_above_floor_and_encodes_network_coordinates() {
        let base = [-13.5, 64.0, 2.25];
        let mut previous = f64::INFINITY;
        for offset in PACKET_CRIT_OFFSETS {
            let body = position_packet(base, offset);
            assert_eq!(body.len(), 25);
            let xyz: Vec<f64> = body[..24].chunks_exact(8)
                .map(|bytes| f64::from_be_bytes(bytes.try_into().unwrap())).collect();
            assert_eq!(xyz[0], base[0]);
            assert_eq!(xyz[2], base[2]);
            assert!(xyz[1] > base[1] && xyz[1] < previous);
            assert_eq!(body[24], 0);
            previous = xyz[1];
        }
    }
    #[test]
    fn aim_tracks_nearest_face_and_stays_inside_small_boxes() {
        let min = [-0.3, 0.0, -0.3];
        let max = [0.3, 1.8, 0.3];
        assert_eq!(nearest_aim([3.0, 1.6, 0.0], min, max), [0.27, 1.6, 0.0]);
        assert_eq!(nearest_aim([-3.0, 1.6, 0.0], min, max), [-0.27, 1.6, 0.0]);
        let above = nearest_aim([0.0, 4.0, 0.0], min, max);
        assert!((above[1] - 1.77).abs() < 0.0001);
        let tiny = nearest_aim([4.0; 3], [0.0; 3], [0.01; 3]);
        assert!(tiny.iter().all(|value| *value > 0.0 && *value < 0.01));
    }
    #[test]
    fn animals_exclude_projectiles_and_decorations() {
        assert!(animal("minecraft:cow"));
        assert!(animal("minecraft:chicken"));
        for kind in ["minecraft:player", "minecraft:arrow", "minecraft:armor_stand", "minecraft:item"] {
            assert!(!animal(kind));
        }
    }
    #[test]
    fn pearl_arc_reaches_target_without_drag() {
        for distance in [6.0, 12.0, 24.0] {
            let pitch = pearl_pitch(distance, -1.0).unwrap();
            let angle = -(pitch as f64).to_radians();
            let time = distance / (1.5 * angle.cos());
            let height = 1.5 * angle.sin() * time - 0.5 * 0.03 * time * time;
            assert!((height + 1.0).abs() < 0.001);
        }
        assert!(pearl_pitch(100.0, 100.0).is_none());
    }
}
