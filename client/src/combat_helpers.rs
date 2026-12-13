// combat_helpers.rs — утилиты для killaura

/// Цель киллауры: любой моб и игрок, кроме стойки для брони.
pub fn is_target(kind: &str) -> bool {
    kind != "minecraft:armor_stand"
        && !kind.ends_with("_boat") && !kind.ends_with("_raft")
        && !kind.ends_with("minecart") && !kind.ends_with("_display")
        && !matches!(kind,"minecraft:interaction" | "minecraft:leash_knot"
            | "minecraft:evoker_fangs" | "minecraft:ominous_item_spawner"
            | "minecraft:trident" | "minecraft:snowball" | "minecraft:egg"
            | "minecraft:ender_pearl" | "minecraft:eye_of_ender"
            | "minecraft:experience_bottle" | "minecraft:potion"
            | "minecraft:fireball" | "minecraft:small_fireball" | "minecraft:dragon_fireball"
            | "minecraft:wither_skull" | "minecraft:shulker_bullet"
            | "minecraft:wind_charge" | "minecraft:breeze_wind_charge" | "minecraft:fishing_bobber")
        && !kind.starts_with("minecraft:item")
        && kind != "minecraft:experience_orb"
        && kind != "minecraft:arrow"
        && kind != "minecraft:spectral_arrow"
        && kind != "minecraft:area_effect_cloud"
        && kind != "minecraft:painting"
        && kind != "minecraft:item_frame"
        && kind != "minecraft:glow_item_frame"
        && kind != "minecraft:end_crystal"
        && kind != "minecraft:marker"
        && kind != "minecraft:falling_block"
        && kind != "minecraft:tnt"
        && kind != "minecraft:firework_rocket"
}

pub fn nearest_aim(eye: [f64; 3], min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    let height = max[1] - min[1];
    let low = min[1] + height * 0.30;
    let high = min[1] + height * 0.80;
    std::array::from_fn(|axis| {
        if axis == 1 {
            eye[1].clamp(low, high)
        } else {
            let inset = ((max[axis] - min[axis]) * 0.1).min(0.03);
            eye[axis].clamp(min[axis] + inset, max[axis] - inset)
        }
    })
}

// Used by the existing animal toggle and pearl trajectory calculation.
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
    fn armor_stand_excluded() {
        assert!(!is_target("minecraft:armor_stand"));
        assert!(is_target("minecraft:player"));
        assert!(is_target("minecraft:zombie"));
    }

    #[test]
    fn aim_stays_in_torso() {
        let min = [-0.3, 0.0, -0.3];
        let max = [0.3, 1.8, 0.3];
        let aim = nearest_aim([3.0, 1.6, 0.0], min, max);
        assert!(aim[1] >= 0.54 - 1e-9 && aim[1] <= 1.44 + 1e-9);
    }

    #[test]
    fn pearl_trajectory_is_preserved() {
        let pitch=pearl_pitch(12.0,-1.0).unwrap();
        let angle=-(pitch as f64).to_radians();
        let time=12.0/(1.5*angle.cos());
        let height=1.5*angle.sin()*time-0.5*0.03*time*time;
        assert!((height+1.0).abs()<0.001);
    }
}
