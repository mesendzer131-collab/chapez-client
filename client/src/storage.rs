//! Incremental discovery in client-owned chunks, with a session-only memory.
use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(not(test))]
use std::time::{Duration, Instant};
#[cfg(not(test))]
use mod_api::{ClientHost, LevelRef};
pub type Pos = [i32; 3];

pub fn chest(name: &str) -> bool {
    matches!(name.split('[').next().unwrap_or(name),
        "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:ender_chest")
}

#[derive(Default)]
#[cfg(not(test))]
pub struct Finder {
    level: Option<LevelRef>,
    pub loaded: HashSet<[i32; 2]>,
    pub known: HashSet<Pos>,
    queue: VecDeque<[i32; 2]>,
    cursor: usize,
    bootstrap: usize,
    pub route: Vec<Pos>,
    pub target: Option<Pos>,
    pub remembered: bool,
}

#[cfg(not(test))]
impl Finder {
    pub fn reset(&mut self) { *self = Self::default(); }

    pub fn tick(&mut self, host: &dyn ClientHost, enabled: bool, radius: f64, tick: u32) {
        let Some(player) = host.local_player() else { self.reset(); return };
        let (Some(level), Some(position)) = (player.level(host), player.entity().position(host)) else { return };
        if self.level != Some(level) { self.reset(); self.level = Some(level); }
        if !enabled { self.route.clear(); self.target = None; return; }
        let start = position.map(|v| v.floor() as i32);
        let center = [start[0].div_euclid(16), start[2].div_euclid(16)];
        // Bootstrap also works when the feature was enabled after joining.
        // Scan the chunk grid without requesting or loading any server chunks.
        for _ in 0..16 {
            let i = self.bootstrap % (127 * 127);
            self.bootstrap += 1;
            let [dx,dz] = spiral(i);
            let chunk = [center[0] + dx, center[1] + dz];
            if level.is_loaded(host, [chunk[0]*16, start[1], chunk[1]*16]) {
                self.loaded.insert(chunk);
            }
        }
        if self.queue.is_empty() {
            let mut chunks: Vec<_> = self.loaded.iter().copied().filter(|c| {
                let dx = c[0]*16+8-start[0]; let dz = c[1]*16+8-start[2];
                (dx as f64).hypot(dz as f64) <= radius + 23.0
            }).collect();
            chunks.sort_by_key(|c| (i64::from(c[0]*16-start[0])).pow(2)+(i64::from(c[1]*16-start[2])).pow(2));
            self.queue = chunks.into(); self.cursor = 0;
        }
        let Some((bottom, height)) = level.height(host) else { return };
        let height = height.clamp(1, 4096) as usize;
        let deadline = Instant::now() + Duration::from_millis(3);
        for n in 0..4096 {
            if n % 64 == 0 && Instant::now() >= deadline { break; }
            let Some(chunk) = self.queue.front().copied() else { break };
            if !self.loaded.contains(&chunk) { self.queue.pop_front(); self.cursor = 0; continue; }
            // Visit heights near the player's feet first, then the full build height.
            let y = bottom + ((self.cursor / 256 + (start[1]-bottom).max(0) as usize) % height) as i32;
            let p = [chunk[0]*16+(self.cursor%16) as i32, y, chunk[1]*16+((self.cursor/16)%16) as i32];
            if !level.is_loaded(host, p) { self.loaded.remove(&chunk); continue; }
            if let Some(state) = level.block_state(host, p) {
                if let Some(name) = host.block_state_string(state) {
                    if chest(&name) { self.known.insert(p); } else { self.known.remove(&p); }
                }
            }
            self.cursor += 1;
            if self.cursor >= 256*height { self.queue.pop_front(); self.cursor = 0; }
        }
        // Bounded memory. Distant records outside this feature's maximum range expire.
        self.known.retain(|p| horizontal(*p, start) <= 1100.0);
        if tick % 20 != 0 { return; }
        self.target = self.known.iter().copied().filter(|p| horizontal(*p,start) <= radius)
            .min_by(|a,b| distance(*a,start).total_cmp(&distance(*b,start)));
        self.remembered = self.target.is_some_and(|p| !level.is_loaded(host,p));
        let route_deadline = Instant::now() + Duration::from_millis(5);
        self.route = self.target.map(|target| route(start, target, |p| {
            if Instant::now() >= route_deadline { return None; }
            if !level.is_loaded(host,p) { return None; }
            let state = level.block_state(host,p)?;
            let name = host.block_state_string(state)?;
            let hazard = ["water", "lava", "fire", "magma", "cactus", "powder_snow", "berry_bush"]
                .iter().any(|s| name.contains(s));
            Some((!host.block_collision(p).is_empty(), hazard))
        })).unwrap_or_default();
    }
}

fn horizontal(a: Pos, b: Pos) -> f64 { ((a[0]-b[0]) as f64).hypot((a[2]-b[2]) as f64) }
fn distance(a: Pos, b: Pos) -> f64 { horizontal(a,b).hypot((a[1]-b[1]) as f64) }

fn spiral(index: usize) -> [i32;2] {
    if index==0 { return [0,0]; }
    let ring=(((index+1) as f64).sqrt().ceil() as i32)/2;
    let side=ring*2;
    let offset=index as i32-(side-1).pow(2);
    match offset/side {
        0 => [ring,-ring+1+offset],
        1 => [ring-1-(offset-side),ring],
        2 => [-ring,ring-1-(offset-side*2)],
        _ => [-ring+1+(offset-side*3),-ring],
    }
}

/// Walkable preview only: no tunnelling, unsupported segments or unknown cells.
pub fn route(start: Pos, target: Pos, mut cell: impl FnMut(Pos)->Option<(bool,bool)>) -> Vec<Pos> {
    let mut queue = VecDeque::from([start]);
    let mut parents = HashMap::from([(start,start)]);
    let mut cache = HashMap::new();
    let mut best = start;
    for _ in 0..4096 {
        let Some(at) = queue.pop_front() else { break };
        if distance(at,target) < distance(best,target) { best = at; }
        if horizontal(at,target) <= 1.5 && (at[1]-target[1]).abs() <= 1 { best = at; break; }
        for [dx,dz] in [[1,0],[-1,0],[0,1],[0,-1]] {
            for dy in [0,1,-1] {
                let p = [at[0]+dx,at[1]+dy,at[2]+dz];
                if horizontal(p,start)>48.0 || (p[1]-start[1]).abs()>12 || parents.contains_key(&p) { continue; }
                let mut read = |q| *cache.entry(q).or_insert_with(||cell(q));
                if read(p)!=Some((false,false)) || read([p[0],p[1]+1,p[2]])!=Some((false,false))
                    || read([p[0],p[1]-1,p[2]])!=Some((true,false)) { continue; }
                if dy==1 && read([at[0],at[1]+2,at[2]])!=Some((false,false)) { continue; }
                parents.insert(p,at); queue.push_back(p);
            }
        }
    }
    if best==start { return Vec::new(); }
    let mut result = vec![best];
    while best!=start { best=parents[&best]; result.push(best); }
    result.reverse(); result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn bootstrap_visits_nearest_chunks_first_without_duplicates() {
        let points: HashSet<_>=(0..16129).map(spiral).collect();
        assert_eq!(points.len(),16129);
        assert!(points.iter().all(|p|p[0].abs()<=63 && p[1].abs()<=63));
        assert!((0..9).map(spiral).all(|p|p[0].abs()<=1 && p[1].abs()<=1));
    }
    #[test] fn recognizes_only_chests() {
        assert!(chest("minecraft:chest[facing=north]"));
        assert!(chest("minecraft:ender_chest"));
        assert!(!chest("minecraft:chest_boat"));
    }
    #[test] fn route_avoids_hazards_and_unknown_ground() {
        let path=route([0,0,0],[4,0,0],|p| {
            if p[0]<0 || p[0]>5 || p[2]<0 || p[2]>2 { return None; }
            Some((p[1]<0,p==[2,0,0]))
        });
        assert!(path.len()>3);
        assert!(!path.contains(&[2,0,0]));
        assert!(horizontal(*path.last().unwrap(),[4,0,0])<=1.5);
    }
    #[test] fn never_draws_a_route_over_unknown_or_unsupported_blocks() {
        assert!(route([0,0,0],[10,0,0], |_|None).is_empty());
        assert!(route([0,0,0],[10,0,0], |_|Some((false,false))).is_empty());
    }
}
