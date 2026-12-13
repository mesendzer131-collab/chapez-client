//! Bounded path search through loaded blocks; mining uses ordinary held attack.
use std::collections::{BinaryHeap, HashMap};
#[cfg(not(test))]
use mod_api::{ClientHost, MovementInputEvent, HostBlockStates};
#[cfg(not(test))]
use crate::logic;
type Pos = [i32; 3];

#[derive(Clone, Copy)]
pub struct Cell { pub solid: bool, pub safe: bool, pub diamond: bool }

pub struct Search {
    start: Pos, queue: BinaryHeap<(i32,Pos)>, costs: HashMap<Pos,i32>,
    parents: HashMap<Pos,Pos>, cells: HashMap<Pos,Option<Cell>>, visited: usize,
}
impl Search {
    pub fn new(start:Pos)->Self {Self {start,queue:BinaryHeap::from([(0,start)]),
        costs:HashMap::from([(start,0)]),parents:HashMap::new(),cells:HashMap::new(),visited:0}}
    /// None means more work, Some(empty) means no route. Cache reads once per search.
    pub fn step(&mut self, budget:usize, mut read:impl FnMut(Pos)->Option<Cell>)->Option<Vec<Pos>> {
      let start=self.start;
      let Self{queue,costs,parents,cells,visited,..}=self;
      let mut cell=|p|*cells.entry(p).or_insert_with(||read(p));
      for _ in 0..budget {
        if *visited>=1600 {return Some(Vec::new());}
        let Some((negative, at)) = queue.pop() else { return Some(Vec::new()) };
        *visited+=1;
        let cost = -negative;
        if cost != costs[&at] { continue; }
        if at != start && (0..=1).any(|dy| cell([at[0], at[1]+dy, at[2]]).is_some_and(|c| c.diamond)) {
            let mut result = vec![at];
            let mut cursor = at;
            while cursor != start { cursor = parents[&cursor]; result.push(cursor); }
            result.reverse();
            return Some(result);
        }
        for [dx, dz] in [[1,0],[-1,0],[0,1],[0,-1]] {
            for dy in [0, 1, -1] {
                let next = [at[0]+dx, at[1]+dy, at[2]+dz];
                if (next[0]-start[0]).abs()>10 || (next[2]-start[2]).abs()>10 || (next[1]-start[1]).abs()>4 { continue; }
                let (Some(feet),Some(head),Some(floor)) = (cell(next),cell([next[0],next[1]+1,next[2]]),cell([next[0],next[1]-1,next[2]])) else { continue };
                if !feet.safe || !head.safe || !floor.safe || !floor.solid { continue; }
                // Head clearance while stepping up; never mine the support underfoot.
                if dy == 1 && !cell([at[0],at[1]+2,at[2]]).is_some_and(|c| c.safe && !c.solid) { continue; }
                let next_cost = cost + 10 + if feet.solid { 60 } else { 0 } + if head.solid { 60 } else { 0 } + dy.abs()*4;
                if costs.get(&next).is_none_or(|old| next_cost < *old) {
                    costs.insert(next,next_cost); parents.insert(next,at); queue.push((-next_cost,next));
                }
            }
        }
    }
      None
    }
}

#[cfg(test)]
pub fn path(start:Pos,cell:impl FnMut(Pos)->Option<Cell>)->Vec<Pos> {
    Search::new(start).step(1601,cell).unwrap_or_default()
}

#[derive(Default)]
#[cfg(not(test))]
pub struct Miner { route: Vec<Pos>, search:Option<Search>, retry:u32, ticks: u32, forward: bool, jump: bool, attacking: bool, last: Option<Pos>, stuck: u32 }
#[cfg(not(test))]
impl Miner {
    pub fn movement(&self, event: &mut MovementInputEvent) {
        event.forward = if self.forward { 1.0 } else { 0.0 };
        event.strafe = 0.0; event.jump = self.jump; event.sprint = false;
        event.forward_key = self.forward; event.backward_key = false;
        event.left_key = false; event.right_key = false;
    }
    pub fn tick(&mut self, host: &mut dyn ClientHost, enabled: bool) {
        self.forward = false; self.jump = false;
        if self.attacking { let _ = host.set_mapping_down("key.attack",false); self.attacking = false; }
        if !enabled || !host.playing() || host.observed_screen_id().is_some() {
            self.route.clear(); self.search=None;self.retry=0;self.last = None; self.stuck = 0; return;
        }
        let Some(player) = host.local_player() else { return };
        let (Some(position),Some(level),Some(camera)) = (player.entity().position(host),player.level(host),host.camera()) else { return };
        let Some(stack) = host.living(player.entity()).and_then(|p| p.hand_item(host,mod_api::Hand::Main)) else { return };
        let tool = host.hover_name(&stack).to_lowercase();
        if !(tool.contains("pickaxe") || tool.contains("кирк")) || tool.contains("wood") || tool.contains("stone") || tool.contains("gold") || tool.contains("дерев") || tool.contains("камен") || tool.contains("золот") { return; }
        let start = position.map(|v| v.floor() as i32);
        self.ticks += 1;
        if self.last == Some(start) { self.stuck += 1; } else { self.stuck = 0; self.last = Some(start); }
        if self.stuck > 400 { self.route.clear(); return; }
        let mut read = |p: Pos| -> Option<Cell> {
            if !level.is_loaded(host,p) {return None;}
            let state = level.block_state(host,p)?;
            let name = host.block_state_string(state)?;
            let bad = ["water","lava","gravel","sand","bedrock","magma","fire","cactus"].iter().any(|s| name.contains(s));
            let solid = !host.block_collision(p).is_empty();
            let breakable = !solid || host.block_states().destroy_speed(state).is_some_and(|v| v >= 0.0);
            Some(Cell {solid, safe: !bad && breakable, diamond: name.contains("diamond_ore")})
        };
        if self.route.is_empty() && self.search.is_none() && self.ticks>=self.retry {
            self.search=Some(Search::new(start));
        }
        if let Some(search)=self.search.as_mut() {
            let deadline=std::time::Instant::now()+std::time::Duration::from_millis(2);
            for _ in 0..8 {
                if let Some(result)=search.step(1,&mut read) {
                    self.route=result;self.search=None;self.retry=self.ticks+60;break;
                }
                if std::time::Instant::now()>=deadline {break;}
            }
        }
        while self.route.first() == Some(&start) { self.route.remove(0); }
        let Some(next) = self.route.first().copied() else { return };
        if !read([next[0],next[1]-1,next[2]]).is_some_and(|c| c.safe && c.solid) {
            self.route.clear(); return;
        }
        // Stop before entering fluid or mining a block adjacent to fluid.
        for y in 0..=1 {
            let p = [next[0],next[1]+y,next[2]];
            if !read(p).is_some_and(|c| c.safe) { self.route.clear(); return; }
            for d in [[1,0,0],[-1,0,0],[0,1,0],[0,-1,0],[0,0,1],[0,0,-1]] {
                if !read([p[0]+d[0],p[1]+d[1],p[2]+d[2]]).is_some_and(|c| c.safe) { self.route.clear(); return; }
            }
        }
        let obstacle = [1,0].into_iter().map(|dy| [next[0],next[1]+dy,next[2]])
            .find(|p| read(*p).is_some_and(|c| c.solid));
        let aim = obstacle.map(|p| p.map(|v| v as f64+0.5))
            .unwrap_or([next[0] as f64+0.5,camera.position[1],next[2] as f64+0.5]);
        let yaw = logic::yaw_to(camera.position,aim);
        let pitch = logic::pitch_to(camera.position,aim);
        let _ = host.set_local_rotation(yaw,pitch);
        if let Some(block) = obstacle {
            if let Some(hit) = host.raycast(4.5) {
                if [hit.block_x,hit.block_y,hit.block_z] == block {
                    let _ = host.set_mapping_down("key.attack",true); self.attacking = true;
                }
            }
        } else {
            self.forward = true; self.jump = next[1] > start[1];
        }
    }
}

#[test]
fn chooses_supported_route_to_diamond_and_avoids_hazards() {
    let cells = |p: Pos| Some(Cell {solid: p[1] < 0 || p == [2,0,0],safe: p != [1,0,0],diamond:p == [2,0,0]});
    let route = path([0,0,0],cells);
    assert!(!route.is_empty());
    assert!(!route.contains(&[1,0,0]));
    assert_eq!(route.last(),Some(&[2,0,0]));
}
