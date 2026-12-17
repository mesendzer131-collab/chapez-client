//! Bounded path search through loaded blocks; mining uses ordinary held attack.
use std::collections::{BinaryHeap, HashMap};
#[cfg(not(test))]
use mod_api::{ClientHost, Hand, HostBlockStates, Identifier, LevelRef, MovementInputEvent,
    ServerboundPlayPacket, Text};
#[cfg(not(test))]
use crate::{building, logic};
type Pos = [i32; 3];

#[derive(Clone, Copy)]
pub struct Cell { pub solid: bool, pub safe: bool, pub diamond: bool }

pub struct Search {
    start: Pos, goal: Option<Pos>, bridge: bool,
    h_range: i32, v_range: i32, max_visited: usize,
    queue: BinaryHeap<(i32,Pos)>, costs: HashMap<Pos,i32>,
    parents: HashMap<Pos,Pos>, cells: HashMap<Pos,Option<Cell>>, visited: usize,
}
impl Search {
    pub fn new(start:Pos)->Self { Self::build(start,None) }
    /// A route to exactly `goal` instead of a route next to a diamond.
    pub fn to(start:Pos,goal:Pos)->Self { Self::build(start,Some(goal)) }
    fn build(start:Pos,goal:Option<Pos>)->Self {Self {start,goal,bridge:false,
        h_range:10,v_range:4,max_visited:1600,
        queue:BinaryHeap::from([(0,start)]),costs:HashMap::from([(start,0)]),
        parents:HashMap::new(),cells:HashMap::new(),visited:0}}
    /// Lets the route step over air floors that Smart Bridging can fill in.
    pub fn bridging(mut self,bridge:bool)->Self {self.bridge=bridge;self}
    pub fn limits(mut self,visited:usize,h:i32,v:i32)->Self {
        self.max_visited=visited.max(1);self.h_range=h.max(1);self.v_range=v.max(1);self
    }
    /// None means more work, Some(empty) means no route. Cache reads once per search.
    pub fn step(&mut self, budget:usize, mut read:impl FnMut(Pos)->Option<Cell>)->Option<Vec<Pos>> {
      let start=self.start;
      let goal=self.goal;
      let bridge=self.bridge;
      let (h_range,v_range,max_visited)= (self.h_range,self.v_range,self.max_visited);
      let Self{queue,costs,parents,cells,visited,..}=self;
      let mut cell=|p|*cells.entry(p).or_insert_with(||read(p));
      for _ in 0..budget {
        if *visited>=max_visited {return Some(Vec::new());}
        let Some((negative, at)) = queue.pop() else { return Some(Vec::new()) };
        *visited+=1;
        let cost = -negative;
        if cost != costs[&at] { continue; }
        let found = match goal {
            Some(goal) => at == goal,
            None => at != start && (0..=1).any(|dy| cell([at[0], at[1]+dy, at[2]]).is_some_and(|c| c.diamond)),
        };
        if found {
            let mut result = vec![at];
            let mut cursor = at;
            while cursor != start {
                let Some(&parent)=parents.get(&cursor) else { break };
                cursor=parent;
                result.push(cursor);
            }
            result.reverse();
            return Some(result);
        }
        for [dx, dz] in [[1,0],[-1,0],[0,1],[0,-1]] {
            for dy in [0, 1, -1] {
                let next = [at[0]+dx, at[1]+dy, at[2]+dz];
                if (next[0]-start[0]).abs()>h_range || (next[2]-start[2]).abs()>h_range || (next[1]-start[1]).abs()>v_range { continue; }
                let (Some(feet),Some(head),Some(floor)) = (cell(next),cell([next[0],next[1]+1,next[2]]),cell([next[0],next[1]-1,next[2]])) else { continue };
                // A missing floor is allowed only when a bridge can be placed.
                if !feet.safe || !head.safe || !floor.safe || (!floor.solid && !bridge) { continue; }
                // Head clearance while stepping up; never mine the support underfoot.
                if dy == 1 && !cell([at[0],at[1]+2,at[2]]).is_some_and(|c| c.safe && !c.solid) { continue; }
                let next_cost = cost + 10 + if feet.solid { 60 } else { 0 } + if head.solid { 60 } else { 0 }
                    + dy.abs()*4 + if floor.solid { 0 } else { 8 };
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

#[cfg(not(test))]
fn read_cell(host:&dyn ClientHost, level:LevelRef, p:Pos)->Option<Cell> {
    if !level.is_loaded(host,p) {return None;}
    let state = level.block_state(host,p)?;
    let name = host.block_state_string(state)?;
    let bad = ["water","lava","gravel","sand","bedrock","magma","fire","cactus"].iter().any(|s| name.contains(s));
    let solid = !host.block_collision(p).is_empty();
    let breakable = !solid || host.block_states().destroy_speed(state).is_some_and(|v| v >= 0.0);
    Some(Cell {solid, safe: !bad && breakable, diamond: name.contains("diamond_ore")})
}

#[cfg(not(test))]
fn pickaxe_rank(name:&str)->Option<u32> {
    if !(name.contains("pickaxe") || name.contains("кирк")) {return None;}
    if ["wood","stone","gold","дерев","камен","золот"].iter().any(|s| name.contains(s)) {return None;}
    Some(if name.contains("netherite") || name.contains("незерит") {5}
        else if name.contains("diamond") || name.contains("алмаз") {4}
        else if name.contains("iron") || name.contains("желез") {3}
        else {1})
}

#[cfg(not(test))]
fn diamond_count(host:&dyn ClientHost, player:mod_api::PlayerRef)->u32 {
    let Some(backend)=mod_api::backend_of(host) else {return 0};
    backend.player_inventory(player).unwrap_or_default().iter().map(|stack| {
        let count = stack.count();
        match stack.item().id(host).as_str() {
            "minecraft:diamond" => count,
            "minecraft:diamond_block" => count.saturating_mul(9),
            _ => 0,
        }
    }).sum()
}

#[cfg(not(test))]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode { #[default] Idle, Walk, Return }

#[derive(Default)]
#[cfg(not(test))]
pub struct Miner {
    route: Vec<Pos>, search: Option<Search>, retry: u32, ticks: u32,
    forward: bool, jump: bool, attacking: bool, attack_target: Option<Pos>,
    last: Option<Pos>, stuck: u32,
    home: Option<Pos>, trail: Vec<Pos>, mode: Mode, baseline: u32, dry: u32,
    pick_check: u32, warned_tool: bool,
    smooth_yaw: Option<f32>, smooth_pitch: Option<f32>,
    bridge_arm: Option<Pos>, bridge_pending: Option<Pos>, bridge_saved: Option<u8>,
    bridge_wait: u32, warned_bridge: bool,
    level: Option<LevelRef>,
}

#[cfg(not(test))]
impl Miner {
    pub fn movement(&self, event: &mut MovementInputEvent) {
        event.forward = if self.forward { 1.0 } else { 0.0 };
        event.strafe = 0.0; event.jump = self.jump; event.sprint = false;
        event.forward_key = self.forward; event.backward_key = false;
        event.left_key = false; event.right_key = false;
    }

    pub fn route_points(&self) -> Vec<Pos> { self.route.clone() }
    pub fn home_point(&self) -> Option<Pos> { self.home }
    pub fn returning(&self) -> bool { self.mode == Mode::Return }

    fn release_attack(&mut self, host:&mut dyn ClientHost) {
        if self.attacking { let _=host.set_mapping_down("key.attack",false); self.attacking=false; }
        self.attack_target=None;
    }
    fn reset(&mut self, host:&mut dyn ClientHost) {
        self.release_attack(host);
        *self=Self::default();
    }
    fn pause(&mut self, host:&mut dyn ClientHost) {
        self.forward=false; self.jump=false;
        self.release_attack(host);
    }
    fn look(&mut self, host:&mut dyn ClientHost, player:mod_api::PlayerRef, yaw:f32, pitch:f32, smooth:bool) {
        if smooth {
            let current=player.entity().rotation(host).map(|r|(r[0],r[1])).unwrap_or((yaw,pitch));
            let (cy,cp)=match (self.smooth_yaw,self.smooth_pitch) {(Some(y),Some(p))=>(y,p),_=>current};
            let ny=logic::step_yaw(cy,yaw,28.0);
            let np=logic::step_pitch(cp,pitch,20.0);
            self.smooth_yaw=Some(ny); self.smooth_pitch=Some(np);
            let _=host.set_local_rotation(ny,np);
        } else {
            self.smooth_yaw=Some(yaw); self.smooth_pitch=Some(pitch);
            let _=host.set_local_rotation(yaw,pitch);
        }
    }

    fn ensure_tool(&mut self, host:&mut dyn ClientHost, player:mod_api::PlayerRef) -> Option<mod_api::ItemStack> {
        let entity=player.entity();
        if let Some(stack)=host.living(entity).and_then(|l|l.hand_item(host,Hand::Main)) {
            let name=host.hover_name(&stack).to_lowercase();
            if pickaxe_rank(&name).is_some() {
                self.pick_check=self.ticks+40;
                return Some(stack);
            }
        }
        if self.ticks<self.pick_check {return None;}
        self.pick_check=self.ticks+40;
        let selected=player.selected_slot(host).unwrap_or(0) as u8;
        let mut best:Option<(u8,u32)>=None;
        for slot in 0..9u8 {
            if host.select_hotbar_slot(slot).is_err() {continue;}
            let Some(stack)=host.living(entity).and_then(|l|l.hand_item(host,Hand::Main)) else {continue};
            if stack.count()==0 {continue;}
            let name=host.hover_name(&stack).to_lowercase();
            if let Some(rank)=pickaxe_rank(&name) {
                if best.is_none_or(|(_,r)|rank>r) {best=Some((slot,rank));}
            }
        }
        if let Some((slot,_))=best {
            let _=host.select_hotbar_slot(slot);
            return host.living(entity).and_then(|l|l.hand_item(host,Hand::Main));
        }
        let _=host.select_hotbar_slot(selected);
        if !self.warned_tool {
            self.warned_tool=true;
            let _=host.chat_line(Text::literal("Автодобыча: нужна железная кирка или лучше."));
        }
        None
    }

    fn full_or_low(&mut self, host:&dyn ClientHost, player:mod_api::PlayerRef, tool:Option<&mod_api::ItemStack>) -> bool {
        let (full,diamonds)={
            let Some(backend)=mod_api::backend_of(host) else {return false};
            let inventory=backend.player_inventory(player).unwrap_or_default();
            let diamonds=inventory.iter().map(|stack|match stack.item().id(host).as_str() {
                "minecraft:diamond" => stack.count(),
                "minecraft:diamond_block" => stack.count().saturating_mul(9),
                _ => 0,
            }).sum::<u32>();
            (inventory.len()>=36,diamonds)
        };
        let trigger=host.setting_choice("automine_trigger").unwrap_or(0);
        let target=crate::f64_of(host,"automine_target",16.0).clamp(1.0,64.0) as u32;
        let low=tool.and_then(|stack|host.max_damage(stack.item()).filter(|m|*m>0).map(|maximum| {
            let left=maximum.saturating_sub(stack.damage());
            left<=(maximum/20).max(10)
        })).unwrap_or(false);
        match trigger {
            0 => full,
            1 => low,
            _ => diamonds.saturating_sub(self.baseline)>=target,
        }
    }

    fn trail_route(&self) -> Vec<Pos> {
        self.trail.iter().rev().copied().collect()
    }

    fn begin_return(&mut self, host:&mut dyn ClientHost, message:&str) {
        if self.mode==Mode::Return {return;}
        self.mode=Mode::Return;
        self.route=self.trail_route();
        self.search=None;
        self.retry=0;
        self.release_attack(host);
        if !message.is_empty() {let _=host.chat_line(Text::literal(message));}
    }

    fn finish(&mut self, host:&mut dyn ClientHost, message:&str) {
        self.mode=Mode::Idle;
        self.route.clear();
        self.search=None;
        self.bridge_arm=None;
        self.release_attack(host);
        if self.bridge_pending.take().is_some() {
            if let Some(slot)=self.bridge_saved.take() {let _=host.select_hotbar_slot(slot);}
        }
        if !message.is_empty() {let _=host.chat_line(Text::literal(message));}
    }

    fn bridge_step(&mut self, host:&mut dyn ClientHost, player:mod_api::PlayerRef, eye:[f64;3], target:Pos) -> bool {
        let entity=player.entity();
        if let Some(pending)=self.bridge_pending {
            if !host.block_collision(pending).is_empty() {
                self.bridge_pending=None;
                if let Some(slot)=self.bridge_saved.take() {let _=host.select_hotbar_slot(slot);}
                return true;
            }
            if self.ticks<self.bridge_wait {return false;}
            self.bridge_pending=None;
        }
        if self.bridge_arm!=Some(target) {
            let selected=player.selected_slot(host).unwrap_or(0) as u8;
            let mut block_slot=None;
            for slot in 0..9u8 {
                if host.select_hotbar_slot(slot).is_err() {continue;}
                let Some(stack)=host.living(entity).and_then(|l|l.hand_item(host,Hand::Main)) else {continue};
                if stack.count()>0 && host.item_block(stack.item()).is_some() {block_slot=Some(slot);break;}
            }
            match block_slot {
                Some(slot) => {
                    self.bridge_saved.get_or_insert(selected);
                    let _=host.select_hotbar_slot(slot);
                    self.bridge_arm=Some(target);
                    self.bridge_wait=self.ticks+1;
                }
                None => {
                    let _=host.select_hotbar_slot(selected);
                    if !self.warned_bridge {
                        self.warned_bridge=true;
                        let _=host.chat_line(Text::literal("Автодобыча: для моста нужны блоки в хотбаре."));
                    }
                }
            }
            return false;
        }
        if self.ticks<self.bridge_wait {return false;}
        let Some(held)=host.living(entity).and_then(|l|l.hand_item(host,Hand::Main)) else {return false};
        if held.count()==0 || host.item_block(held.item()).is_none() {
            self.bridge_arm=None;
            return false;
        }
        for (support,face,cursor) in building::neighbors(target) {
            if host.block_collision(support).is_empty() {continue;}
            let hit=[support[0] as f64+cursor[0] as f64,support[1] as f64+cursor[1] as f64,support[2] as f64+cursor[2] as f64];
            if logic::distance(eye,hit)>4.4 {continue;}
            let Ok(id)=Identifier::parse("minecraft:use_item_on") else {continue};
            let packet=ServerboundPlayPacket::new(id,building::use_on(support,face,cursor));
            if host.send_packet(packet).is_ok() {
                self.bridge_pending=Some(target);
                self.bridge_arm=None;
                self.bridge_wait=self.ticks+20;
                return true;
            }
        }
        false
    }

    pub fn tick(&mut self, host: &mut dyn ClientHost, allowed: bool) {
        self.forward=false; self.jump=false;
        if !crate::on(host,"automine") { self.reset(host); return; }
        if !host.playing() || host.observed_screen_id().is_some() {
            self.pause(host);
            return;
        }
        let Some(player) = host.local_player() else { self.pause(host); return };
        let (Some(position),Some(level),Some(camera)) = (player.entity().position(host),player.level(host),host.camera()) else { self.pause(host); return };
        if self.level!=Some(level) {
            self.reset(host);
            self.level=Some(level);
        }
        let start = position.map(|v| v.floor() as i32);
        self.ticks=self.ticks.wrapping_add(1);
        if self.home.is_none() {
            self.home=Some(start);
            self.mode=Mode::Walk;
            self.trail.clear(); self.trail.push(start);
            self.baseline=diamond_count(host,player);
            self.retry=0; self.dry=0;
            if let Some(rotation)=player.entity().rotation(host) {
                self.smooth_yaw=Some(rotation[0]); self.smooth_pitch=Some(rotation[1]);
            }
        }
        if self.mode==Mode::Walk && self.trail.last()!=Some(&start) {
            self.trail.push(start);
            if self.trail.len()>8192 {self.trail.drain(..2048);}
        }
        if !allowed { self.pause(host); return; }
        let Some(home)=self.home else {return};
        if self.mode==Mode::Return {
            let center=[home[0] as f64+0.5,home[1] as f64,home[2] as f64+0.5];
            if logic::horizontal_distance(position,center)<1.15 && (position[1]-center[1]).abs()<1.8 {
                self.finish(host,"Автодобыча: вернулся на точку старта.");
                return;
            }
        }
        if self.mode==Mode::Idle { self.release_attack(host); return; }
        let tool=self.ensure_tool(host,player);
        if self.mode==Mode::Walk && self.full_or_low(host,player,tool.as_ref()) {
            if crate::on(host,"automine_return") {
                self.begin_return(host,"Автодобыча: возвращаюсь на точку старта.");
            } else {
                self.finish(host,"Автодобыча: цикл завершён.");
            }
            return;
        }
        if self.mode==Mode::Walk && tool.is_none() { self.release_attack(host); return; }
        if let Some(last)=self.last {
            if last==start {self.stuck=self.stuck.saturating_add(1);} else {self.stuck=0;self.last=Some(start);}
        } else {self.last=Some(start);}
        if self.stuck>600 {
            self.stuck=0; self.route.clear(); self.search=None;
        }
        let smooth=crate::on(host,"automine_smooth");
        let bridging=crate::on(host,"automine_bridge");
        if self.route.is_empty() && self.search.is_none() && self.ticks>=self.retry {
            self.search=Some(if self.mode==Mode::Return {
                Search::to(start,home).bridging(bridging).limits(6000,32,16)
            } else {
                Search::new(start).bridging(bridging).limits(3000,16,6)
            });
        }
        let mut found=None;
        if let Some(search)=self.search.as_mut() {
            let deadline=std::time::Instant::now()+std::time::Duration::from_millis(2);
            for _ in 0..12 {
                if let Some(result)=search.step(1,|p|read_cell(host,level,p)) {found=Some(result);break;}
                if std::time::Instant::now()>=deadline {break;}
            }
        }
        if let Some(result)=found {
            self.search=None;
            if result.is_empty() {
                if self.mode==Mode::Return {
                    self.finish(host,"Автодобыча: путь домой не найден.");
                } else {
                    self.dry=self.dry.saturating_add(1);
                    self.retry=self.ticks+40;
                    if self.dry>=3 {
                        if crate::on(host,"automine_return") {
                            self.begin_return(host,"Автодобыча: алмазов рядом нет, возвращаюсь.");
                        } else {
                            self.finish(host,"Автодобыча: алмазов рядом нет.");
                        }
                    }
                }
            } else {
                self.route=result;
                self.dry=0;
                self.retry=self.ticks+10;
            }
        }
        if self.route.is_empty() { self.release_attack(host); return; }
        while let Some(&p)=self.route.first() {
            let center=[p[0] as f64+0.5,p[1] as f64+0.5,p[2] as f64+0.5];
            let close=logic::horizontal_distance(position,center)<0.85 && (position[1]-p[1] as f64).abs()<1.3;
            if close {self.route.remove(0);} else {break;}
        }
        let Some(next)=self.route.first().copied() else { self.release_attack(host); return };
        if (next[0]-start[0]).abs()>50 || (next[2]-start[2]).abs()>50 || (next[1]-start[1]).abs()>20 {
            self.route.clear(); self.search=None; self.release_attack(host); return;
        }
        let (feet,head,floor)={
            let feet=read_cell(host,level,next);
            let head=read_cell(host,level,[next[0],next[1]+1,next[2]]);
            let floor=read_cell(host,level,[next[0],next[1]-1,next[2]]);
            (feet,head,floor)
        };
        let (Some(feet),Some(head),Some(floor))=(feet,head,floor) else {self.route.clear();self.search=None;self.release_attack(host);return};
        if !feet.safe || !head.safe || !floor.safe {
            self.route.clear(); self.search=None; self.release_attack(host); return;
        }
        let obstacle=if feet.solid {Some(next)} else if head.solid {Some([next[0],next[1]+1,next[2]])} else {None};
        if let Some(obstacle)=obstacle {
            let aim=[obstacle[0] as f64+0.5,obstacle[1] as f64+0.5,obstacle[2] as f64+0.5];
            let yaw=logic::yaw_to(camera.position,aim);
            let pitch=logic::pitch_to(camera.position,aim);
            self.look(host,player,yaw,pitch,smooth);
            // Keep one swing going while the same block is under the crosshair.
            if self.attack_target==Some(obstacle) { return; }
            if logic::distance(camera.position,aim)<=4.45 {
                if let Some(hit)=host.raycast(4.5) {
                    if [hit.block_x,hit.block_y,hit.block_z]==obstacle {
                        self.release_attack(host);
                        let _=host.set_mapping_down("key.attack",true);
                        self.attacking=true;
                        self.attack_target=Some(obstacle);
                        return;
                    }
                }
            }
            self.release_attack(host);
            return;
        }
        if !floor.solid {
            self.release_attack(host);
            if !bridging {self.route.clear();self.search=None;return;}
            let eye=player.entity().eye_position(host).unwrap_or([position[0],position[1]+1.62,position[2]]);
            let target=[next[0],next[1]-1,next[2]];
            self.bridge_step(host,player,eye,target);
            return;
        }
        self.release_attack(host);
        let center=[next[0] as f64+0.5,next[1] as f64,next[2] as f64+0.5];
        let look_at=[center[0],camera.position[1],center[2]];
        let yaw=logic::yaw_to(camera.position,look_at);
        self.look(host,player,yaw,0.0,smooth);
        self.forward=true;
        self.jump=next[1]>start[1] && (!smooth || logic::horizontal_distance(position,center)<1.2);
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

#[test]
fn goal_search_finishes_on_the_goal_cell() {
    let cells = |p: Pos| Some(Cell {solid: p[1] < 0,safe: true,diamond:false});
    let route = Search::to([0,0,0],[-2,0,1]).limits(600,8,4).step(601,cells).unwrap_or_default();
    assert_eq!(route.first(),Some(&[0,0,0]));
    assert_eq!(route.last(),Some(&[-2,0,1]));
}
