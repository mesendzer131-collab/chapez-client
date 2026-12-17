//! Chapez geometry and panel renderer on the host's supported drawing backend.
use super::*;

pub(super) fn panel(draw: &mut dyn DrawContext, rect: [f32;4], accent: u32) {
    let [x,y,w,h] = rect;
    
    // Multiple shadow layers for cinematic depth
    for (i, (spread, alpha)) in [(10.0, 0x06), (6.0, 0x10), (3.0, 0x18)].iter().enumerate() {
        let offset = i as f32 * 1.5;
        fill_round(draw,[x-spread,y-spread+offset,w+spread*2.0,h+spread*2.0],RADIUS+spread,(alpha << 24));
    }
    
    // Main frosted glass effect with depth layers
    glass(draw, rect, RADIUS, 0xf00b1420, accent_glow(accent, 0x60));
    
    // Top gradient highlight (simulates light refraction on glass)
    draw.fill_gradient([x+2.0,y+2.0,w-4.0,56.0],0x1a2a73d5,0x000b1420);
    
    // Accent line separator with glow
    fill_round(draw,[x+16.0,y,w-32.0,1.5],0.75,accent_glow(accent, 0xd0));
    fill_round(draw,[x+16.0,y-0.5,w-32.0,0.5],0.75,accent_glow(accent, 0x40));
    
    // Inner border glow
    fill_round(draw,[x+1.0,y+1.0,w-2.0,h-2.0],RADIUS-1.0,0x06ffffff);
}

impl Mod {
    pub(super) fn draw_storage(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        if !on(host,"chestfinder") { return; }
        let state=self.storage.lock().unwrap_or_else(|p|p.into_inner());
        let mut lines=Vec::new();
        let Some(position)=host.local_player().and_then(|p|p.entity().position(host)) else { return };
        let radius=f64_of(host,"chest_radius",1000.0).clamp(16.0,1000.0);
        let mut found: Vec<_>=state.known.iter().filter(|p|
            ((p[0] as f64-position[0]).hypot(p[2] as f64-position[2]))<=radius).collect();
        found.sort_by(|a,b| logic::distance(a.map(|v|v as f64),position)
            .total_cmp(&logic::distance(b.map(|v|v as f64),position)));
        for p in found.into_iter().take(128) {
            let min=p.map(|v|v as f64+0.04);
            let max=p.map(|v|v as f64+0.96);
            let corners=Aabb::from_corners(min,max).corners();
            let fresh=state.loaded.contains(&[p[0].div_euclid(16),p[2].div_euclid(16)]);
            for (a,b) in logic::EDGES {
                lines.push(WorldLine::new(corners[a],corners[b],if fresh {0xee55baff} else {0x776088cc},1.8,WorldDepth::ThroughWalls));
            }
        }
        for (i, pair) in state.route.windows(2).enumerate() {
            let a=pair[0].map(|v|v as f64); let b=pair[1].map(|v|v as f64);
            let from=[a[0]+0.5,a[1]+0.065,a[2]+0.5];
            let to=[b[0]+0.5,b[1]+0.065,b[2]+0.5];
            let pulse=((self.tick_now() as f64*0.17-i as f64*0.4).sin()*0.5+0.5)*100.0;
            lines.push(WorldLine::new(from,to,0x283078ff,7.0,WorldDepth::Tested));
            lines.push(WorldLine::new(from,to,((155+pulse as u32)<<24)|0x409fff,2.4,WorldDepth::Tested));
        }
        let _=draw.lines(&lines);
    }

    pub(super) fn draw_cosmetics(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        if !on(host,"cosmetics") || host.camera_type()==CameraType::FirstPerson { return; }
        let Some(player)=host.local_player() else { return };
        let Some(pos)=player.entity().position(host) else { return };
        let yaw=player.entity().rotation(host).map(|r|r[0]).unwrap_or(0.0);
        let look=logic::look_vector(yaw,0.0);
        let right=[look[2],0.0,-look[0]];
        let t=self.tick_now() as f64*0.12;
        let point=|x:f64,y:f64,z:f64| [pos[0]+right[0]*x-look[0]*z,pos[1]+y,pos[2]+right[2]*x-look[2]*z];
        let mut lines=Vec::new(); let mut quads=Vec::new();
        let accent=acc(host);
        match host.setting_choice("cosmetic_style").unwrap_or(0) {
            1 => {
                for side in [-1.0,1.0] {
                    let root=point(side*0.18,1.45,0.19);
                    for i in 0..12 {
                        let u=i as f64/12.0; let v=(i+1) as f64/12.0;
                        let tip=|s:f64| point(side*(0.25+s*1.5),1.6+0.65*(s*std::f64::consts::PI).sin()-0.8*s,
                            0.22+s*(0.35+0.2*t.sin()));
                        let a=tip(u); let b=tip(v);
                        quads.push(WorldQuad::new([root,a,b,b],accent_glow(accent,0x60),WorldDepth::Tested));
                        lines.push(WorldLine::new(a,b,0xee9bdfff,2.0,WorldDepth::Tested));
                        if i%2==0 {
                            let feather=point(side*(0.3+u*1.25),0.95-u*0.45,0.35+u*(0.45+0.2*t.sin()));
                            quads.push(WorldQuad::new([root,a,feather,feather],accent_glow(accent,0x48),WorldDepth::Tested));
                            lines.push(WorldLine::new(a,feather,accent_glow(accent,0xc0),1.4,WorldDepth::Tested));
                        }
                    }
                }
            }
            2 => for i in 0..48 {
                let a=i as f64/48.0*std::f64::consts::TAU;
                let b=(i+1) as f64/48.0*std::f64::consts::TAU;
                lines.push(WorldLine::new(point(a.cos()*0.38,2.12+t.sin()*0.025,a.sin()*0.38),
                    point(b.cos()*0.38,2.12+t.sin()*0.025,b.sin()*0.38),0xffffda82,2.6,WorldDepth::Tested));
            },
            _ => for i in 0..12 {
                let a=i as f64/12.0; let b=(i+1) as f64/12.0;
                let row=|u:f64| (1.4-u*1.1,0.22+u*0.25+(t-u*2.0).sin()*u*0.08);
                let (ay,az)=row(a); let (by,bz)=row(b);
                quads.push(WorldQuad::new([point(-0.32,ay,az),point(-0.32,by,bz),point(0.32,by,bz),point(0.32,ay,az)],
                    accent_glow(accent,0xcb),WorldDepth::Tested));
            },
        }
        let _=draw.quads(&quads); let _=draw.lines(&lines);
    }
}
