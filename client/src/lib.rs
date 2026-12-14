mod freecam;
mod building;
mod logic;
mod menu;
mod nickname;
mod perspective;
mod visuals;
mod mining;
mod combat_helpers;
mod storage;
mod renderer;
mod aura;

use std::collections::HashMap;
use std::time::Instant;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use mod_api::{
    self, BlockHighlightEvent, BlockPart, BlockScreenEffect, CameraType,
    ClientAttackTargetEvent, ClientHost,
    ClientTickPostEvent, ComputeFovEvent, ConfigPath, CubeFace, DrawContext, EntityOutlineEvent, EntityRef,
    EquipmentSlot, ExtractBlockScreenEffectEvent, BlockScreenEffectDrawEvent, Flow, GuiDraw,
    GuiLayerPreEvent, GuiRenderPostEvent, Hand, ItemKey, ItemStack,
    FireworkExplosion, FireworkShape, FireworksRequest,
    Hooks, InputKeyEvent, IsLadderEvent, KeyAction, KeyRegistration, LivingFlyingSpeedEvent,
    LivingSpeedEvent, LoopContext, MouseButtonPostEvent, MouseScrollingEvent, MovementInputEvent, ParticleKey,
    ParticleOptions, Registrar, RegistrationContext, RenderFogEvent, RenderHandEvent, RenderLevelStage,
    RenderLevelStageEvent,
    ScreenClosingEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenMouseDraggedPreEvent, ScreenMouseScrolledPreEvent,
    ScreenRenderPostEvent,
    ScreenTransparentBackgroundEvent, SettingSpec, SoundPlay, Text, WorldDepth, WorldDrawContext,
    WorldLine, WorldQuad, Zoom, ZoomEvent,
};
use mod_api::client::fog::FogType;
use mod_api::client::hud_layout::PoseOp;
use mod_api::text::TextStyle;
use freecam as fc;
use logic::Aabb;

// Keep this re-export: the installed Horizon patch imports freecam::turn's ABI.
pub use freecam::turn;

const ID: &str = "chapez_client";
const TOGGLE_FREECAM: &str = "toggle_freecam";
const TOGGLE_KILLAURA: &str = "toggle_killaura";
const TOGGLE_ESP: &str = "toggle_esp";
const TOGGLE_AUTOSPRINT: &str = "toggle_autosprint";
const TOGGLE_CRITICALS: &str = "toggle_criticals";
const TOGGLE_HVH: &str = "toggle_hvh";
const TOGGLE_MENU: &str = "toggle_menu";
const TOGGLE_FLY: &str = "toggle_fly";
const TOGGLE_SPEED: &str = "toggle_speed";
const TOGGLE_ESP3D: &str = "toggle_esp3d";
const TOGGLE_SWORD: &str = "toggle_sword";
const TOGGLE_VISUAL: &str = "toggle_visualfx";
const TOGGLE_SCAFFOLD: &str = "toggle_scaffold";
const TOGGLE_FULLRANGE: &str = "toggle_fullrange";
const TOGGLE_MACE: &str = "toggle_mace";
const TOGGLE_REACH: &str = "toggle_reach";
const TOGGLE_CHAT: &str = "toggle_chatspam";
const TOGGLE_ZOOM: &str = "toggle_zoom";
const HOLD_FREELOOK: &str = "hold_freelook";

/// Network id of the local player, kept current each client tick.  Parts have
/// no host, so this is how the climb hack knows whose feet are being read.
static LOCAL_ID: AtomicU32 = AtomicU32::new(0);
static FLY_ON: AtomicBool = AtomicBool::new(false);
static SPIDER_ON: AtomicBool = AtomicBool::new(false);
static SPIDER_WALL: AtomicBool = AtomicBool::new(false);
static PK_CRIT: OnceLock<ParticleKey> = OnceLock::new();
static PK_ENCHANT: OnceLock<ParticleKey> = OnceLock::new();
static PK_SWEEP: OnceLock<ParticleKey> = OnceLock::new();
static PK_SPARK: OnceLock<ParticleKey> = OnceLock::new();
static PK_END_ROD: OnceLock<ParticleKey> = OnceLock::new();
static PK_DUST: OnceLock<ParticleKey> = OnceLock::new();
static WIND_ITEM: OnceLock<ItemKey> = OnceLock::new();
static SWORD_ITEMS: OnceLock<Vec<ItemKey>> = OnceLock::new();

/// Air (and a few passable states) answer `is_ladder` for the local player
/// while Fly or Spider is on. Every wall therefore climbs like a ladder, and
/// holding Space in open air lets the player rise.
struct Climbable;

#[mod_api::horizon_part]
impl BlockPart for Climbable {
    fn is_ladder(&self, context: &dyn LoopContext, event: &mut IsLadderEvent) {
        let _ = context;
        let fly = FLY_ON.load(Relaxed);
        let spider = SPIDER_ON.load(Relaxed) && SPIDER_WALL.load(Relaxed);
        if !fly && !spider {
            return;
        }
        let id = LOCAL_ID.load(Relaxed);
        if id != 0 && event.entity == id {
            event.ladder = true;
        }
    }
}

const MOVES: [&str; 7] = [
    "key.keyboard.w",
    "key.keyboard.s",
    "key.keyboard.a",
    "key.keyboard.d",
    "key.keyboard.space",
    "key.keyboard.left.shift",
    "key.keyboard.left.control",
];
const VIEWS: [CameraType; 3] = [
    CameraType::FirstPerson,
    CameraType::ThirdPersonBack,
    CameraType::ThirdPersonFront,
];

// ---- Palette (dark glass, one accent) -----------------------------------
const GLASS2: u32 = 0xe0182030;
const GLASS3: u32 = 0xb0202a3c;
const LINE: u32 = 0x0fffffff;
const TXT: u32 = 0xffe8ecf2;
const TXT2: u32 = 0xff8a94a6;
const TXT3: u32 = 0xff4a5262;
const GOOD: u32 = 0xff4ade80;
const WARN: u32 = 0xfffbbf24;
const BAD: u32 = 0xfff87171;
const CYAN: u32 = 0xff22d3ee;
const VIOLET: u32 = 0xffa78bfa;
const ACID: u32 = 0xffa3e635;

const RADIUS: f32 = 10.0;
const ROW_H: f32 = 25.0;
const ROW_STEP: f32 = 28.0;
const CTL_STEP: f32 = 31.0;
const PAD: f32 = 8.0;
const GAP: f32 = 6.0;

// Menu actions that need `&mut` (applied in the tick).
const ACT_NONE: u32 = 0;
const ACT_FREECAM: u32 = 1;

// ---- ESP snapshot cache ---------------------------------------------------
// The entity query, the name/health lookups and the 3D box geometry only
// change on server ticks. Rebuilding them at most every other tick and reusing
// the snapshot every frame is what keeps the overlay cheap at high FPS.

const ESP_FILL: u32 = 1;
const ESP_HP: u32 = 2;
const ESP_3D: u32 = 4;
const ESP_PLAYERS: u32 = 8;
const ESP_MAX_ITEMS: usize = 256;

struct EspItem {
    center: [f64; 3],
    dist: f64,
    min_y: f64,
    max_y: f64,
    hp: f32,
    player: bool,
    label: String,
}

struct EspCache {
    tick: u32,
    query_range: f64,
    esp_range: f64,
    esp3d_range: f64,
    tracer_range: f64,
    flags: u32,
    items: Vec<EspItem>,
    // Pre-built 3D geometry, submitted as one batch every frame.
    lines: Vec<WorldLine>,
    quads: Vec<WorldQuad>,
}

struct HitWatch {
    entity: EntityRef,
    at: [f64; 3],
    health: f32,
    since: u32,
    pending: bool,
    critical: bool,
}

struct DamageLabel {
    at: [f64; 3],
    since: u32,
    hearts: f32,
    critical: bool,
}

struct Waypoint {
    name: String,
    pos: [f64; 3],
}

#[derive(Default)]
struct Mod {
    killaura: Mutex<aura::Aura>,
    storage: Mutex<storage::Finder>,
    totem_tick: AtomicU32,
    pearl_tick: AtomicU32,
    pearl_restore: AtomicU32,
    mining: Mutex<mining::Miner>,
    // Frame / timing.
    frame_count: AtomicU32,
    fps: AtomicU32,
    fps_sec: AtomicU64,
    ping: AtomicU32,
    tick: AtomicU32,
    hit_flash: AtomicU32,
    // Combat state.
    prev_y: AtomicU32,
    last_dy: AtomicU32,
    fall_ticks: AtomicU32,
    jump_release: AtomicU32,
    last_attack: AtomicU32,
    // Tick of an aura click that may bypass the crit gate (V3/V5).
    aura_click: AtomicU32,
    building: Mutex<building::BuildState>,
    // Mace mode phase: 0 needs the wind boost, 1 airborne aiming/slamming.
    mace_phase: AtomicU32,
    mace_tick: AtomicU32,
    // Full Range wind-leap state: 0 approach, 1 wind rise, 2 dive.
    fr_phase: AtomicU32,
    fr_tick: AtomicU32,
    // Wind charge inventory search: known slot, scan progress, weapon slot.
    wind_slot: AtomicI32,
    wind_scan: AtomicU32,
    weapon_slot: AtomicI32,
    boost_cd: AtomicU32,
    chat_tick: AtomicU32,
    // Impact effect (world-space ring at the last critical hit).
    fx_tick: AtomicU32,
    fx_x: AtomicU64,
    fx_y: AtomicU64,
    fx_z: AtomicU64,
    // Menu state.
    menu: AtomicBool,
    cat: AtomicU32,
    sel: AtomicU32,
    drag: AtomicI32,
    list_scroll: AtomicU32,
    ctl_scroll: AtomicU32,
    ctl_sel: AtomicU32,
    switch_anim: Mutex<HashMap<String, (f32, Instant)>>,
    pending: AtomicU32,
    scr_w: AtomicU32,
    scr_h: AtomicU32,
    // Shared ESP/tracer/target snapshot, rebuilt on server ticks only.
    esp_cache: Mutex<Option<EspCache>>,
    // Config UI message.
    config_msg: Mutex<String>,
    // New visuals: CPS by button, block overlay position, kill watch.
    clicks: Mutex<visuals::Clicks>,
    hl_on: AtomicBool,
    hl_x: AtomicI32,
    hl_y: AtomicI32,
    hl_z: AtomicI32,
    hit_watch: Mutex<Vec<HitWatch>>,
    damage_labels: Mutex<Vec<DamageLabel>>,
    visual_position: Mutex<Option<[f64; 3]>>,
    visual_moving: AtomicBool,
    // Waypoints: `/waypoint <name>` stores the player's position.
    waypoints: Mutex<Vec<Waypoint>>,
    waypoints_loaded: AtomicBool,
}

// ---- Modules -------------------------------------------------------------

struct ModDef {
    key: &'static str,
    label: &'static str,
    hint: &'static str,
}

const CATS: [&str; 7] = ["БОЙ", "ДВИЖЕНИЕ", "ВИЗУАЛ", "ИНТЕРФЕЙС", "КОСМЕТИКА", "ПРОЧЕЕ", "ПРОФИЛИ"];
const CONFIG_CAT: u32 = 6;

static COMBAT_MODS: [ModDef; 8] = [
    ModDef { key: "autototem", label: "Автототем", hint: "-" },
    ModDef { key: "pearlchase", label: "Перл за целью", hint: "-" },
    ModDef { key: "killaura", label: "Килаура", hint: "K" },
    ModDef { key: "hvh", label: "ХвХ: орбита", hint: "H" },
    ModDef { key: "fullrange", label: "Дальний рывок", hint: "F" },
    ModDef { key: "mace", label: "Булава", hint: "Y" },
    ModDef { key: "criticals", label: "Крит V1", hint: "C" },
    ModDef { key: "reach_on", label: "Дальность удара", hint: "L" },
];
static MOVEMENT_MODS: [ModDef; 6] = [
    ModDef { key: "sprint", label: "Автобег", hint: "I" },
    ModDef { key: "spider", label: "Паук", hint: "J" },
    ModDef { key: "safewalk", label: "Защита от падения", hint: "-" },
    ModDef { key: "scaffold", label: "Автомост", hint: "R" },
    ModDef { key: "fly", label: "Полёт", hint: "G" },
    ModDef { key: "speedhack", label: "Ускорение", hint: "V" },
];
static RENDER_MODS: [ModDef; 22] = [
    ModDef { key: "arrowdirection", label: "Направление стрел", hint: "-" },
    ModDef { key: "customsky", label: "Космическое небо", hint: "-" },
    ModDef { key: "esp", label: "Подсветка игроков", hint: "X" },
    ModDef { key: "esp3d", label: "Объёмные рамки", hint: "B" },
    ModDef { key: "tracers", label: "Линии к игрокам", hint: "T" },
    ModDef { key: "freecam", label: "Свободная камера", hint: "U" },
    ModDef { key: "freelook", label: "Обзор от третьего лица", hint: "F6" },
    ModDef { key: "sword", label: "Модель меча", hint: "N" },
    ModDef { key: "critfx", label: "Эффекты крита", hint: "-" },
    ModDef { key: "visualfx", label: "Эффекты боя", hint: "M" },
    ModDef { key: "zoom", label: "Приближение", hint: "Z" },
    ModDef { key: "staticfov", label: "Постоянный угол обзора", hint: "-" },
    ModDef { key: "clearfog", label: "Без тумана", hint: "-" },
    ModDef { key: "blockoverlay", label: "Выделение блока", hint: "-" },
    ModDef { key: "glow", label: "Светящиеся контуры", hint: "-" },
    ModDef { key: "lowfire", label: "Низкий огонь", hint: "-" },
    ModDef { key: "clearwater", label: "Прозрачная вода", hint: "-" },
    ModDef { key: "clearlava", label: "Без тумана лавы", hint: "-" },
    ModDef { key: "guiblur", label: "Размытие меню", hint: "-" },
    ModDef { key: "particles", label: "Частицы удара", hint: "-" },
    ModDef { key: "killeffect", label: "Эффекты убийства", hint: "-" },
    ModDef { key: "sdk_info", label: "Поддержка функций", hint: "?" },
];
static HUD_MODS: [ModDef; 10] = [
    ModDef { key: "hud", label: "Информация", hint: "-" },
    ModDef { key: "modulelist", label: "Активные функции", hint: "-" },
    ModDef { key: "watermark", label: "Логотип", hint: "-" },
    ModDef { key: "keystrokes", label: "Нажатия клавиш", hint: "-" },
    ModDef { key: "cps", label: "Счётчик кликов", hint: "-" },
    ModDef { key: "potionhud", label: "Эффекты зелий", hint: "-" },
    ModDef { key: "armorhud", label: "Снаряжение", hint: "-" },
    ModDef { key: "xhair", label: "Настройка прицела", hint: "-" },
    ModDef { key: "targethud", label: "Информация о цели", hint: "-" },
    ModDef { key: "scoreboard", label: "Скрыть таблицу", hint: "-" },
];
static COSMETIC_MODS: [ModDef; 2] = [
    ModDef { key: "trails", label: "Следы", hint: "-" },
    ModDef { key: "cosmetics", label: "Плащ и крылья", hint: "-" },
];
static MISC_MODS: [ModDef; 9] = [
    ModDef { key: "chestfinder", label: "Поиск сундуков", hint: "-" },
    ModDef { key: "automine", label: "Автодобыча алмазов", hint: "-" },
    ModDef { key: "autotool", label: "Автовыбор инструмента", hint: "-" },
    ModDef { key: "waypoints", label: "Вейпоинты", hint: "-" },
    ModDef { key: "housebuilder", label: "Постройка дома", hint: "-" },
    ModDef { key: "hitsound", label: "Звук удара", hint: "-" },
    ModDef { key: "fpsboost", label: "Оптимизация", hint: "-" },
    ModDef { key: "nickswitcher", label: "Смена ника", hint: "-" },
    ModDef { key: "chatspam", label: "Сообщения в чат", hint: "O" },
];
/// Config actions. Clicking a row applies/loads it; slot rows also have a
/// "SAVE CURRENT" button in the right panel.
static CONFIG_MODS: [ModDef; 14] = [
    ModDef { key: "preset_funtime", label: "Фантайм", hint: "CFG" },
    ModDef { key: "preset_autocrit", label: "Автобой: прыжок", hint: "CFG" },
    ModDef { key: "preset_v2", label: "Автобой: V2", hint: "CFG" },
    ModDef { key: "preset_bedwars", label: "BedWars: V5 край", hint: "CFG" },
    ModDef { key: "preset_fullrange", label: "Профиль: дальний рывок", hint: "CFG" },
    ModDef { key: "preset_rage", label: "Профиль: ХвХ", hint: "CFG" },
    ModDef { key: "preset_legit", label: "Профиль: обычный", hint: "CFG" },
    ModDef { key: "preset_visual", label: "Профиль: визуал", hint: "CFG" },
    ModDef { key: "preset_movement", label: "Профиль: движение", hint: "CFG" },
    ModDef { key: "preset_reset", label: "Сбросить настройки", hint: "RST" },
    ModDef { key: "slot1", label: "Профиль 1", hint: "S1" },
    ModDef { key: "slot2", label: "Профиль 2", hint: "S2" },
    ModDef { key: "slot3", label: "Профиль 3", hint: "S3" },
    ModDef { key: "config_info", label: "Помощь по профилям", hint: "?" },
];

fn mods(cat: u32) -> &'static [ModDef] {
    match cat {
        1 => &MOVEMENT_MODS,
        2 => &RENDER_MODS,
        3 => &HUD_MODS,
        4 => &COSMETIC_MODS,
        5 => &MISC_MODS,
        CONFIG_CAT => &CONFIG_MODS,
        _ => &COMBAT_MODS,
    }
}

fn on(host: &dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(false)
}

fn on_mut(host: &mut dyn ClientHost, key: &str) -> bool {
    host.setting_bool(key).unwrap_or(false)
}

fn mapping_down(host: &dyn ClientHost, key: &str) -> bool {
    host.mapping(key)
        .ok()
        .flatten()
        .map(|m| m.down)
        .unwrap_or(false)
}

fn set_on(host: &dyn ClientHost, key: &str, value: bool) {
    host.set_setting(ID, key, if value { "true" } else { "false" });
}

fn acc(host: &dyn ClientHost) -> u32 {
    match host.setting_choice("accent").unwrap_or(0) {
        1 => VIOLET,
        2 => ACID,
        _ => CYAN,
    }
}

fn accent_glow(a: u32, alpha: u32) -> u32 {
    (alpha << 24) | (a & 0x00ff_ffff)
}

/// One character in a bright rainbow colour, bold, so the chat line reads as a
/// flashy server-crash notice.
fn rainbow_line(text: &str, seed: u32) -> Text {
    let mut root = Text::literal("");
    for (i, ch) in text.chars().enumerate() {
        let hue = ((i as f64 * 27.0) + (seed as f64 * 13.0)) % 360.0;
        let (r, g, b) = hsl_rgb(hue / 360.0, 1.0, 0.62);
        let mut style = TextStyle::default();
        style.color = Some(format!("#{r:02x}{g:02x}{b:02x}"));
        style.bold = Some(true);
        root = root.append(Text::literal(ch.to_string()).with_style(style));
    }
    root
}

/// HSL to 8-bit RGB; hue, saturation and lightness in 0..1.
fn hsl_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h % 1.0) * 6.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f64| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    (to(r1), to(g1), to(b1))
}

/// Add the top and four sides of a box, `corners` ordered as
/// `[x0y0z0, x1y0z0, x1y0z1, x0y0z1, x0y1z0, x1y1z0, x1y1z1, x0y1z1]`.
fn faces(corners: &[[f64; 3]; 8], tint: u32, out: &mut Vec<WorldQuad>) {
    let c = *corners;
    for quad in [
        [c[7], c[4], c[5], c[6]], // top
        [c[4], c[0], c[1], c[5]], // north (-z)
        [c[7], c[3], c[2], c[6]], // south (+z)
        [c[4], c[0], c[3], c[7]], // west (-x)
        [c[5], c[1], c[2], c[6]], // east (+x)
    ] {
        out.push(WorldQuad::new(quad, tint, WorldDepth::ThroughWalls));
    }
}

fn ctx_on(context: &dyn LoopContext, key: &str) -> bool {
    context.setting(ID, key).as_deref() == Some("true")
}

fn ctx_num(context: &dyn LoopContext, key: &str, default: f64) -> f64 {
    context
        .setting(ID, key)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(default)
}

/// Extra travel speed for the local player only. `None` leaves vanilla's
/// value untouched; otherwise the returned factor multiplies it.
fn movement_mult(context: &dyn LoopContext, entity: u32, kind: &str) -> Option<f32> {
    let id = LOCAL_ID.load(Relaxed);
    if id == 0 || entity != id || kind != "minecraft:player" {
        return None;
    }
    let mut mult = 1.0f64;
    if ctx_on(context, "speedhack") {
        mult *= ctx_num(context, "speed_mult", 1.45).clamp(1.0, 4.0);
    }
    if ctx_on(context, "fly") {
        mult *= ctx_num(context, "fly_speed", 2.2).clamp(1.0, 6.0);
    }
    if ctx_on(context, "hvh") && ctx_on(context, "hvh_speedhack") {
        mult *= 1.7;
    }
    if ctx_on(context, "fullrange") {
        mult *= 1.9;
    }
    if (mult - 1.0).abs() < 0.001 {
        None
    } else {
        Some(mult as f32)
    }
}

fn f64_of(host: &dyn ClientHost, key: &str, default: f64) -> f64 {
    host.setting_f64(key)
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

/// A cheap xorshift draw in 0..1 for scaffold jitter. The state lives in the
/// build state so the sequence survives between ticks.
fn scaffold_random(now: u32, state: &mut building::BuildState) -> f32 {
    if state.rng == 0 {
        state.rng = 0x9e37_79b9_7f4a_7c15 ^ u64::from(now).wrapping_mul(0x2545_f491_4f6c_dd1d);
        if state.rng == 0 { state.rng = 0x1234_5678_9abc_def1; }
    }
    let mut x = state.rng;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    state.rng = x;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

fn fmt_step(value: f64, step: f64) -> String {
    if step < 1.0 {
        format!("{value:.2}")
    } else {
        format!("{value:.0}")
    }
}

fn set_num(host: &dyn ClientHost, key: &str, value: f64, step: f64) {
    host.set_setting(ID, key, &fmt_step(value, step));
}

fn set_choice(host: &dyn ClientHost, key: &str, index: u32) {
    host.set_setting(ID, key, &index.to_string());
}

// ---- Config system --------------------------------------------------------
// Built-in presets apply a bundle of settings at once. Slots 1-3 persist the
// current settings to files in the mod's own data folder and load them back.

const CFG_TOGGLES: &[&str] = &[
    "autototem", "ka_animals", "pearlchase", "arrowdirection", "customsky", "automine",
    "killaura", "hvh", "hvh_crits", "hvh_spin", "hvh_bhop", "hvh_speedhack",
    "fullrange", "mace", "criticals", "reach_on", "sprint", "spider",
    "safewalk", "scaffold", "bridge_walk", "housebuilder", "fly", "fly_air", "speedhack", "esp", "esp3d",
    "tracers", "targethud", "targethud_hearts", "autotool", "waypoints", "hitsound", "watermark", "hud", "esp_box", "esp_hp",
    "esp_name", "esp3d_fill", "esp3d_hp", "sword", "critfx", "critfx_ring",
    "visualfx", "visualfx_marker", "visualfx_ring", "noclip", "chatspam", "fpsboost",
    "zoom", "staticfov", "clearfog", "xhair", "blockoverlay", "trails", "keystrokes",
    "cps", "potionhud", "killeffect", "glow", "lowfire", "clearwater", "armorhud",
    "cosmetics", "chestfinder",
    "freelook", "clearlava", "guiblur", "particles", "modulelist", "scoreboard",
    "nickswitcher",
    "xhair_outline", "xhair_dot", "xhair_dynamic", "hud_ping", "hud_coords", "hud_facing",
    "armor_hands", "trail_moving",
];
const CFG_RANGES: &[&str] = &[
    "chest_radius",
    "build_rate", "scaffold_cps", "scaffold_noise",
    "speed", "ka_range", "ka_speed", "ka_noise", "ka_cps", "hvh_range", "hvh_radius",
    "hvh_speed", "hvh_cps", "crit_range", "mace_range", "mace_cps", "chat_rate",
    "esp_range", "esp3d_range", "tracer_range", "fly_speed", "speed_mult", "critfx_count",
    "hs_volume", "hs_pitch", "fr_range", "fr_height", "reach",
    "zoom_factor", "fov_lock", "xhair_size", "xhair_gap",
    "xhair_width", "xhair_r", "xhair_g", "xhair_b", "xhair_alpha",
    "block_width", "block_fill", "particle_mult", "particle_scale", "freelook_distance",
];
const CFG_CHOICES: &[&str] = &["sword_style", "accent", "esp_targets", "xhair_style", "killeffect_style", "trail_style", "cosmetic_style", "xhair_color", "block_color", "particle_style", "nick_style", "ka_version", "scaffold_ver"];

/// Values every built-in default setting sits at. `preset_reset` writes these
/// back so a reset really returns the mod to a fresh install.
const CFG_DEFAULTS: &[(&str, &str)] = &[
    ("chestfinder", "false"), ("chest_radius", "1000"),
    ("bridge_walk", "true"), ("build_rate", "20"),
    ("scaffold_ver", "1"), ("scaffold_cps", "14"), ("scaffold_noise", "1.5"),
    ("autotool", "false"), ("waypoints", "true"), ("targethud_hearts", "true"),
    ("hvh_crits", "true"), ("hvh_spin", "true"), ("hvh_bhop", "true"),
    ("hvh_speedhack", "true"), ("fly_air", "true"), ("hitsound", "true"),
    ("watermark", "true"), ("hud", "true"), ("esp_box", "true"),
    ("esp_hp", "true"), ("esp_name", "true"), ("esp3d_fill", "true"),
    ("esp3d_hp", "true"), ("sword", "true"), ("critfx", "true"),
    ("critfx_ring", "true"), ("visualfx", "true"), ("visualfx_marker", "true"),
    ("visualfx_ring", "true"), ("noclip", "true"),
    ("ka_range", "3.0"), ("ka_speed", "40"),
    ("ka_version", "0"), ("ka_noise", "2.5"), ("ka_cps", "10"),
    ("hvh_range", "4.5"), ("hvh_radius", "2.4"), ("hvh_speed", "90"),
    ("hvh_cps", "14"), ("crit_range", "3.0"), ("mace_range", "16"),
    ("mace_cps", "14"), ("chat_rate", "4"), ("esp_range", "32"),
    ("esp3d_range", "48"), ("fly_speed", "2.2"), ("speed_mult", "1.45"),
    ("critfx_count", "12"), ("hs_volume", "0.7"), ("hs_pitch", "1.0"),
    ("fr_range", "32"), ("fr_height", "4.0"), ("reach", "4.0"),
    ("tracer_range", "128"), ("fpsboost", "false"),
    ("zoom", "true"), ("staticfov", "false"), ("clearfog", "false"), ("xhair", "false"),
    ("blockoverlay", "false"), ("trails", "false"), ("keystrokes", "false"),
    ("cps", "false"), ("potionhud", "false"), ("killeffect", "false"),
    ("zoom_factor", "3.0"), ("fov_lock", "70"), ("xhair_size", "4"), ("esp_targets", "0"),
    ("glow", "false"), ("lowfire", "false"), ("clearwater", "false"), ("armorhud", "false"),
    ("xhair_gap", "2"), ("xhair_style", "0"),
    ("killeffect_style", "0"), ("trail_style", "0"),
    ("cosmetics", "false"), ("cosmetic_style", "0"),
    ("sword_style", "0"),
    ("speed", "1.0"), ("accent", "0"),
    ("freelook", "false"), ("clearlava", "false"), ("guiblur", "true"),
    ("nickswitcher", "false"), ("nick_style", "0"),
    ("particles", "false"), ("modulelist", "true"), ("scoreboard", "false"),
    ("xhair_outline", "true"), ("xhair_dot", "true"), ("xhair_dynamic", "true"),
    ("hud_ping", "true"), ("hud_coords", "true"), ("hud_facing", "true"),
    ("armor_hands", "true"), ("trail_moving", "true"),
    ("xhair_width", "1"), ("xhair_r", "255"), ("xhair_g", "255"), ("xhair_b", "255"),
    ("xhair_alpha", "100"), ("xhair_color", "0"), ("block_color", "0"),
    ("block_width", "2.5"), ("block_fill", "12"),
    ("particle_mult", "2"), ("particle_scale", "0.8"), ("particle_style", "0"),
    ("freelook_distance", "4"),
];

fn cfg_known(key: &str) -> bool {
    CFG_TOGGLES.contains(&key) || CFG_RANGES.contains(&key) || CFG_CHOICES.contains(&key)
}

fn slot_number(key: &str) -> Option<u32> {
    match key {
        "slot1" => Some(1),
        "slot2" => Some(2),
        "slot3" => Some(3),
        _ => None,
    }
}

fn save_slot(host: &dyn ClientHost, slot: u32) -> Result<(), String> {
    let mut text = String::new();
    for key in CFG_TOGGLES.iter().chain(CFG_RANGES).chain(CFG_CHOICES) {
        if let Some(value) = host.setting(ID, key) {
            text.push_str(key);
            text.push('=');
            text.push_str(value.trim());
            text.push('\n');
        }
    }
    let path = ConfigPath::new(&format!("configs/slot{slot}.txt")).map_err(|e| format!("{e:?}"))?;
    host.data_files().write(&path, text.as_bytes()).map_err(|e| format!("{e:?}"))
}

fn load_slot(host: &dyn ClientHost, slot: u32) -> Result<(), String> {
    let path = ConfigPath::new(&format!("configs/slot{slot}.txt")).map_err(|e| format!("{e:?}"))?;
    let bytes = host.data_files().read(&path).map_err(|e| format!("{e:?}"))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("{e:?}"))?;
    let mut loaded = 0;
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim();
            if cfg_known(key) && !value.is_empty() {
                host.set_setting(ID, key, value);
                loaded += 1;
            }
        }
    }
    if loaded == 0 { Err("Профиль пуст".to_owned()) } else { Ok(()) }
}

/// Apply a built-in preset bundle. Presets set conflicting combat modes off,
/// so exactly one playstyle is active afterwards.
fn apply_preset(host: &dyn ClientHost, name: &str) {
    match name {
        "preset_autocrit" | "preset_v2" | "preset_funtime" => {
            for key in ["hvh", "fullrange", "mace", "criticals", "fly", "speedhack", "scaffold", "housebuilder", "automine"] {
                set_on(host, key, false);
            }
            set_on(host, "killaura", true);
            set_choice(host, "ka_version", 0);
            set_on(host, "autototem", name == "preset_funtime");
            set_on(host, "pearlchase", false);
            set_on(host, "ka_animals", name != "preset_funtime");
            set_on(host, "reach_on", false);
            set_num(host, "ka_range", 3.0, 0.1);
            set_num(host, "reach", 3.0, 0.1);
            set_on(host, "critfx", true);
            set_on(host, "targethud", true);
        }
        // BedWars: V5 aura. An enemy at the edge of the island is hit at once
        // for knockback; everywhere else the crit routine from V2 is used.
        "preset_bedwars" => {
            for key in ["hvh", "fullrange", "mace", "criticals", "fly", "speedhack", "scaffold", "housebuilder", "automine"] {
                set_on(host, key, false);
            }
            set_on(host, "killaura", true);
            set_choice(host, "ka_version", 2);
            set_on(host, "autototem", true);
            set_on(host, "pearlchase", true);
            set_on(host, "ka_animals", false);
            set_on(host, "reach_on", true);
            set_num(host, "reach", 4.5, 0.1);
            set_num(host, "ka_range", 4.0, 0.1);
            set_num(host, "ka_speed", 55.0, 1.0);
            set_num(host, "ka_noise", 0.0, 0.5);
            set_num(host, "ka_cps", 12.0, 1.0);
            set_on(host, "sprint", true);
            set_on(host, "spider", false);
            set_on(host, "safewalk", true);
            // Legit packet scaffold for bed defence and quick bridges.
            set_on(host, "scaffold", true);
            set_on(host, "bridge_walk", false);
            set_choice(host, "scaffold_ver", 1);
            set_num(host, "scaffold_cps", 16.0, 1.0);
            set_num(host, "scaffold_noise", 1.5, 0.5);
            set_on(host, "esp", true);
            set_on(host, "esp3d", true);
            set_on(host, "tracers", true);
            set_on(host, "targethud", true);
            set_on(host, "sword", true);
            set_on(host, "critfx", true);
            set_on(host, "visualfx", true);
            set_on(host, "hitsound", true);
        }
        // Full Range: wind-charge leaps from the inventory, dive crits.
        "preset_fullrange" => {
            set_on(host, "fullrange", true);
            set_on(host, "killaura", false);
            set_choice(host, "ka_version", 0);
            set_on(host, "hvh", false);
            set_on(host, "mace", false);
            set_on(host, "criticals", true);
            set_on(host, "reach_on", true);
            set_num(host, "reach", 4.5, 0.1);
            set_num(host, "fr_range", 32.0, 1.0);
            set_num(host, "fr_height", 4.0, 0.5);
            set_on(host, "fly", true);
            set_num(host, "fly_speed", 3.5, 0.1);
            set_on(host, "speedhack", true);
            set_num(host, "speed_mult", 2.2, 0.05);
            set_on(host, "sprint", true);
            set_on(host, "spider", false);
            set_on(host, "scaffold", false);
            set_on(host, "safewalk", false);
            set_on(host, "esp", true);
            set_on(host, "esp3d", true);
            set_on(host, "tracers", true);
            set_on(host, "sword", true);
            set_on(host, "critfx", true);
            set_on(host, "visualfx", true);
            set_on(host, "hitsound", true);
        }
        "preset_rage" => {
            set_on(host, "fullrange", false);
            set_on(host, "mace", false);
            set_on(host, "killaura", false);
            set_choice(host, "ka_version", 0);
            set_on(host, "hvh", true);
            set_on(host, "hvh_crits", true);
            set_on(host, "hvh_spin", true);
            set_on(host, "hvh_bhop", true);
            set_on(host, "hvh_speedhack", true);
            set_num(host, "hvh_range", 6.0, 0.1);
            set_num(host, "hvh_radius", 2.0, 0.1);
            set_num(host, "hvh_speed", 140.0, 5.0);
            set_num(host, "hvh_cps", 18.0, 1.0);
            set_on(host, "criticals", false);
            set_on(host, "sprint", true);
            set_on(host, "fly", false);
            set_on(host, "speedhack", false);
            set_on(host, "esp3d", true);
            set_on(host, "tracers", true);
            set_on(host, "sword", true);
            set_on(host, "critfx", true);
            set_on(host, "visualfx", true);
        }
        "preset_legit" => {
            for key in ["killaura", "hvh", "fullrange", "mace", "criticals", "reach_on"] {
                set_on(host, key, false);
            }
            set_choice(host, "ka_version", 0);
            set_on(host, "sprint", true);
            set_on(host, "spider", false);
            set_on(host, "scaffold", false);
            set_on(host, "fly", false);
            set_on(host, "speedhack", false);
            set_on(host, "esp", false);
            set_on(host, "esp3d", false);
            set_on(host, "tracers", false);
            set_on(host, "visualfx", false);
            set_on(host, "sword", true);
            set_on(host, "hitsound", true);
        }
        "preset_visual" => {
            set_on(host, "esp", true);
            set_on(host, "esp3d", true);
            set_on(host, "tracers", true);
            set_on(host, "targethud", true);
            set_on(host, "sword", true);
            set_on(host, "critfx", true);
            set_on(host, "visualfx", true);
            set_num(host, "esp_range", 64.0, 4.0);
            set_num(host, "esp3d_range", 96.0, 4.0);
            for key in ["hud", "modulelist", "xhair", "keystrokes", "cps", "armorhud", "potionhud", "lowfire", "clearwater", "guiblur", "blockoverlay", "particles", "killeffect"] {
                set_on(host, key, true);
            }
        }
        "preset_movement" => {
            set_on(host, "sprint", true);
            set_on(host, "fly", true);
            set_num(host, "fly_speed", 3.0, 0.1);
            set_on(host, "speedhack", true);
            set_num(host, "speed_mult", 1.8, 0.05);
            set_on(host, "spider", true);
            set_on(host, "scaffold", true);
            set_choice(host, "scaffold_ver", 1);
            set_on(host, "safewalk", true);
        }
        _ => {
            // Reset current settings; saved slots remain available for recovery.
            for key in CFG_TOGGLES {
                set_on(host, key, false);
            }
            for (key, value) in CFG_DEFAULTS {
                if CFG_RANGES.contains(key) {
                    set_num(host, key, value.parse().unwrap_or(0.0), if value.contains('.') { 0.05 } else { 1.0 });
                } else {
                    host.set_setting(ID, key, value);
                }
            }
        }
    }
}

// ---- Controls shown in the right panel -----------------------------------

enum Ctl {
    Toggle(&'static str, &'static str),
    Slider(&'static str, &'static str, f64, f64, f64),
    Choice(&'static str, &'static str, &'static [&'static str]),
    Button(&'static str),
    Info(&'static str, &'static str),
}

fn controls(key: &str) -> Vec<Ctl> {
    match key {
        "chestfinder" => vec![
            Ctl::Slider("chest_radius", "РАДИУС ПОИСКА", 16.0, 1000.0, 16.0),
            Ctl::Info("СИНИЙ МАРШРУТ", "По доступной поверхности рядом"),
            Ctl::Info("ПАМЯТЬ", "Сундуки после выгрузки чанка"),
            Ctl::Info("НЕИЗВЕСТНЫЕ ЧАНКИ", "Сервер не передаёт их содержимое"),
        ],
        "scaffold" => vec![
            Ctl::Choice("scaffold_ver", "ВЕРСИЯ", &["V1: ПРОСТОЙ", "V2: ЛЕГИТ"]),
            Ctl::Slider("scaffold_cps", "КЛИКОВ В СЕКУНДУ", 1.0, 20.0, 1.0),
            Ctl::Slider("scaffold_noise", "РАЗБРОС ПРИЦЕЛА (°)", 0.0, 6.0, 0.5),
            Ctl::Slider("build_rate", "БЛОКОВ В СЕКУНДУ V1", 1.0, 20.0, 1.0),
            Ctl::Toggle("bridge_walk", "АВТОХОДЬБА"),
            Ctl::Info("V2", "Пакеты, наводка и клики с разбросом"),
            Ctl::Info("МАТЕРИАЛ", "Возьмите строительный блок"),
        ],
        "autotool" => vec![
            Ctl::Info("ВЫБОР", "Лучший инструмент в горячей панели"),
            Ctl::Info("ЗАЖАТИЕ", "Работает, когда вы держите удар"),
            Ctl::Info("ЦЕЛЬ", "Блок под прицелом"),
        ],
        "waypoints" => vec![
            Ctl::Info("/WAYPOINT ИМЯ", "Поставить точку на месте"),
            Ctl::Info("/WAYPOINT LIST", "Список и расстояния"),
            Ctl::Info("/WAYPOINT DEL ИМЯ", "Удалить точку"),
            Ctl::Info("/WAYPOINT CLEAR", "Удалить все точки"),
        ],
        "targethud" => vec![
            Ctl::Toggle("targethud_hearts", "СЕРДЦА"),
            Ctl::Info("ЦЕЛЬ", "Ближайший к прицелу в 8 блоках"),
        ],
        "housebuilder" => vec![
            Ctl::Slider("build_rate", "БЛОКОВ В СЕКУНДУ", 1.0, 20.0, 1.0),
            Ctl::Info("ПЛАН", "Дом 5×5, дверь впереди"),
            Ctl::Info("МАТЕРИАЛ", "Нужно около 96 блоков"),
            Ctl::Info("СЕРВЕР", "Обычные правила строительства"),
        ],
        "sdk_info" => vec![
            Ctl::Info("ПИНГ И РАЗМЫТИЕ", "Поддерживаются движком"),
            Ctl::Info("ТАБЛИЦА СЕРВЕРА", "Можно скрыть"),
            Ctl::Info("ДАЛЬНОСТЬ УДАРА", "Окончательное решение сервера"),
        ],
        "killaura" => vec![
            Ctl::Choice("ka_version", "ВЕРСИЯ", &["V2: КРИТ", "V3: ОБХОД", "V5: BEDWARS"]),
            Ctl::Slider("ka_speed", "СКОРОСТЬ НАВЕДЕНИЯ", 1.0, 100.0, 1.0),
            Ctl::Slider("ka_noise", "РАЗБРОС V3 (°)", 0.0, 10.0, 0.5),
            Ctl::Slider("ka_cps", "CPS V3/V5", 1.0, 20.0, 1.0),
            Ctl::Toggle("ka_animals", "АТАКОВАТЬ ЖИВОТНЫХ"),
            Ctl::Toggle("pearlchase", "ПЕРЛ ЗА ЦЕЛЬЮ"),
            Ctl::Slider("ka_range", "ДАЛЬНОСТЬ", 2.5, 6.0, 0.1),
            Ctl::Toggle("reach_on", "УВЕЛИЧЕННАЯ ДАЛЬНОСТЬ"),
            Ctl::Info("V2", "Прыжок и крит на падении по откату"),
            Ctl::Info("V3", "Без критов: шум прицела, клики на ходу"),
            Ctl::Info("V5", "С края — сразу, иначе крит как V2"),
        ],
        "autototem" => vec![Ctl::Info("ТОТЕМ", "Поддерживает тотем в левой руке"),
            Ctl::Info("ИНВЕНТАРЬ", "Тотем нужен в основном инвентаре"),
            Ctl::Info("ОБМЕН", "Заменяет предмет левой руки")],
        "pearlchase" => vec![Ctl::Info("ПЕРЛ", "Нужен перл в горячей панели"),
            Ctl::Info("ЦЕЛЬ", "В 6–24 блоках, раз в 5 секунд")],
        "arrowdirection" => vec![
            Ctl::Info("СТРЕЛЫ", "Линия текущего направления полёта"),
            Ctl::Info("БЛОК", "Подсветка блока, куда попадёт стрела"),
        ],
        "customsky" => vec![Ctl::Info("НЕБО", "Фиолетовый купол со звёздами")],
        "automine" => vec![Ctl::Info("ДОБЫЧА", "Возьмите железную кирку или лучше"),
            Ctl::Info("ПОИСК", "Руда в загруженных блоках рядом")],
        "criticals" => vec![Ctl::Info("КРИТ V1", "Подход: прыжок и удар на спаде")],
        "hvh" => vec![
            Ctl::Toggle("reach_on", "УВЕЛИЧЕННАЯ ДАЛЬНОСТЬ"),
            Ctl::Info("АТАКА", "Криты по откату оружия"),
            Ctl::Info("ОБХОД", "Радиус выбирается автоматически"),
        ],
        "fullrange" => vec![
            Ctl::Slider("fr_range", "ДАЛЬНОСТЬ СБЛИЖЕНИЯ", 8.0, 64.0, 1.0),
            Ctl::Slider("fr_height", "ВЫСОТА РЫВКА", 2.0, 8.0, 0.5),
            Ctl::Slider("reach", "ДАЛЬНОСТЬ УДАРА", 3.0, 8.0, 0.1),
        ],
        "mace" => vec![
            Ctl::Slider("mace_range", "ДАЛЬНОСТЬ СБЛИЖЕНИЯ", 4.0, 24.0, 1.0),
            Ctl::Slider("mace_cps", "CPS", 1.0, 20.0, 1.0),
            Ctl::Slider("reach", "ДАЛЬНОСТЬ УДАРА", 3.0, 8.0, 0.1),
        ],
        "reach_on" => vec![Ctl::Slider("reach", "ДАЛЬНОСТЬ УДАРА", 3.0, 8.0, 0.1)],
        "chatspam" => vec![Ctl::Slider("chat_rate", "СООБЩЕНИЙ В СЕКУНДУ", 1.0, 10.0, 1.0)],
        "slot1" | "slot2" | "slot3" => vec![Ctl::Button("ЗАГРУЗИТЬ ПРОФИЛЬ"), Ctl::Button("СОХРАНИТЬ ПРОФИЛЬ")],
        "preset_funtime" | "preset_autocrit" | "preset_v2" | "preset_bedwars" | "preset_fullrange" | "preset_rage" | "preset_legit" | "preset_visual" | "preset_movement" => {
            vec![Ctl::Button("ПРИМЕНИТЬ ПРОФИЛЬ")]
        }
        "preset_reset" => vec![Ctl::Button("СБРОСИТЬ НАСТРОЙКИ")],
        "config_info" => vec![
            Ctl::Button("НЕТ ДЕЙСТВИЯ"),
        ],
        "esp" => vec![
            Ctl::Slider("esp_range", "ДАЛЬНОСТЬ", 8.0, 64.0, 4.0),
            Ctl::Choice("esp_targets", "ПОКАЗЫВАТЬ", &["ТОЛЬКО ИГРОКИ", "ИГРОКИ И МОБЫ"]),
            Ctl::Toggle("esp_box", "РАМКА"),
            Ctl::Toggle("esp_hp", "ЗДОРОВЬЕ"),
            Ctl::Toggle("esp_name", "ИМЕНА"),
        ],
        "esp3d" => vec![
            Ctl::Slider("esp3d_range", "ДАЛЬНОСТЬ", 8.0, 96.0, 4.0),
            Ctl::Toggle("esp3d_fill", "ПРОЗРАЧНАЯ ЗАЛИВКА"),
            Ctl::Toggle("esp3d_hp", "ПОЛОСА ЗДОРОВЬЯ"),
        ],
        "fly" => vec![
            Ctl::Slider("fly_speed", "СКОРОСТЬ", 1.0, 6.0, 0.1),
            Ctl::Toggle("fly_air", "УПРАВЛЕНИЕ В ВОЗДУХЕ"),
        ],
        "speedhack" => vec![Ctl::Slider("speed_mult", "МНОЖИТЕЛЬ", 1.0, 4.0, 0.05)],
        "sword" => vec![Ctl::Choice("sword_style", "СТИЛЬ", &["НЕОН", "ЗОЛОТО", "КРОВЬ"])],
        "critfx" => vec![
            Ctl::Toggle("critfx_ring", "КОЛЬЦО УДАРА"),
            Ctl::Slider("critfx_count", "ЧАСТИЦЫ", 4.0, 24.0, 1.0),
        ],
        "visualfx" => vec![
            Ctl::Toggle("visualfx_marker", "МЕТКА ПОПАДАНИЯ"),
            Ctl::Toggle("visualfx_ring", "КОЛЬЦО ЦЕЛИ"),
        ],
        "tracers" => vec![
            Ctl::Slider("tracer_range", "ДАЛЬНОСТЬ", 16.0, 512.0, 8.0),
            Ctl::Choice("esp_targets", "ПОКАЗЫВАТЬ", &["ТОЛЬКО ИГРОКИ", "ИГРОКИ И МОБЫ"]),
        ],
        "zoom" => vec![Ctl::Slider("zoom_factor", "ZOOM", 1.5, 8.0, 0.5)],
        "staticfov" => vec![Ctl::Slider("fov_lock", "FOV", 30.0, 110.0, 5.0)],
        "xhair" => vec![
            Ctl::Choice("xhair_style", "СТИЛЬ", &["КРЕСТ", "ТОЧКА", "КРУГ"]),
            Ctl::Choice("xhair_color", "ЦВЕТ", &["ОСНОВНОЙ", "RGB"]),
            Ctl::Slider("xhair_size", "РАЗМЕР", 1.0, 12.0, 1.0),
            Ctl::Slider("xhair_gap", "ОТСТУП", 0.0, 8.0, 1.0),
            Ctl::Slider("xhair_width", "ТОЛЩИНА", 1.0, 4.0, 0.5),
            Ctl::Toggle("xhair_outline", "ОБВОДКА"),
            Ctl::Toggle("xhair_dot", "ТОЧКА В ЦЕНТРЕ"),
            Ctl::Toggle("xhair_dynamic", "ДИНАМИЧЕСКИЙ ОТСТУП"),
            Ctl::Slider("xhair_r", "КРАСНЫЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("xhair_g", "ЗЕЛЁНЫЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("xhair_b", "СИНИЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("xhair_alpha", "НЕПРОЗРАЧНОСТЬ %", 5.0, 100.0, 5.0),
        ],
        "blockoverlay" => vec![
            Ctl::Choice("block_color", "ЦВЕТ", &["ОСНОВНОЙ", "БЕЛЫЙ", "КРАСНЫЙ", "ЗЕЛЁНЫЙ"]),
            Ctl::Slider("block_width", "ТОЛЩИНА", 1.0, 5.0, 0.5),
            Ctl::Slider("block_fill", "ЗАЛИВКА %", 0.0, 60.0, 2.0),
        ],
        "particles" => vec![
            Ctl::Choice("particle_style", "СТИЛЬ", &["КРИТ", "ИСКРЫ", "ПЫЛЬ"]),
            Ctl::Slider("particle_mult", "МНОЖИТЕЛЬ", 1.0, 5.0, 0.5),
            Ctl::Slider("particle_scale", "РАЗМЕР ПЫЛИ", 0.2, 2.0, 0.1),
        ],
        "freelook" => vec![Ctl::Slider("freelook_distance", "РАССТОЯНИЕ", 1.0, 6.0, 0.5)],
        "hud" => vec![
            Ctl::Toggle("hud_ping", "ПИНГ СЕРВЕРА"),
            Ctl::Toggle("hud_coords", "КООРДИНАТЫ"),
            Ctl::Toggle("hud_facing", "НАПРАВЛЕНИЕ"),
        ],
        "armorhud" => vec![Ctl::Toggle("armor_hands", "ПОКАЗЫВАТЬ РУКИ")],
        "killeffect" => vec![Ctl::Choice(
            "killeffect_style",
            "СТИЛЬ",
            &["ИСКРЫ", "ФЕЙЕРВЕРК"],
        )],
        "trails" => vec![
            Ctl::Choice("trail_style", "СТИЛЬ", &["ТОЧКИ", "ЛИНИЯ"]),
            Ctl::Toggle("trail_moving", "ТОЛЬКО В ДВИЖЕНИИ"),
        ],
        "nickswitcher" => vec![
            Ctl::Choice("nick_style", "ОТОБРАЖАТЬ КАК", &["STEVE", "ALEX", "NOTCH", "HEROBRINE"]),
            Ctl::Button("СМЕНИТЬ НИК"),
        ],
        "cosmetics" => vec![Ctl::Choice(
            "cosmetic_style",
            "СТИЛЬ",
            &["ПЛАЩ", "КРЫЛЬЯ", "НИМБ"],
        )],
        "hitsound" => vec![
            Ctl::Slider("hs_volume", "ГРОМКОСТЬ", 0.0, 1.0, 0.05),
            Ctl::Slider("hs_pitch", "ТОН", 0.8, 1.2, 0.05),
        ],
        "freecam" => vec![
            Ctl::Slider("speed", "СКОРОСТЬ", fc::MIN_SPEED, fc::MAX_SPEED, fc::SPEED_STEP),
            Ctl::Toggle("noclip", "СКВОЗЬ СТЕНЫ"),
        ],
        _ => Vec::new(),
    }
}

// ---- Layout --------------------------------------------------------------

#[derive(Clone, Copy)]
struct Lay {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    body_y: f32,
    body_h: f32,
    rail_w: f32,
    right_w: f32,
    center_x: f32,
    center_w: f32,
    rx: f32,
}

fn lay(w: f32, h: f32) -> Lay {
    let pw = (w - 16.0).clamp(280.0, 720.0).min(w);
    let ph = (h - 16.0).clamp(180.0, 410.0).min(h);
    let x = ((w - pw) * 0.5).round();
    let y = ((h - ph) * 0.5).round();
    let rail_w = if pw >= 540.0 { 106.0 } else { 76.0 };
    let right_w = if pw >= 540.0 { 216.0 } else { (pw * 0.40).max(108.0) };
    let center_x = x + PAD + rail_w + GAP;
    let center_w = (pw - 2.0 * PAD - rail_w - right_w - 2.0 * GAP).max(80.0);
    Lay {
        x,
        y,
        w: pw,
        h: ph,
        body_y: y + 36.0,
        body_h: ph - 36.0 - 22.0,
        rail_w,
        right_w,
        center_x,
        center_w,
        rx: center_x + center_w + GAP,
    }
}

fn close_rect(l: Lay) -> [f32; 4] {
    [l.x + l.w - 18.0, l.y + 8.0, 11.0, 11.0]
}

fn accent_rect(l: Lay, i: usize) -> [f32; 4] {
    [l.x + l.w - 60.0 + i as f32 * 12.0, l.y + 13.0, 8.0, 8.0]
}

fn cat_rect(l: Lay, i: usize) -> [f32; 4] {
    let step = ((l.body_h - 4.0) / CATS.len() as f32).clamp(15.0, 30.0);
    [l.x + PAD, l.body_y + 2.0 + i as f32 * step, l.rail_w, step - 2.0]
}

fn row_rect(l: Lay, i: usize) -> [f32; 4] {
    [l.center_x, l.body_y + 20.0 + i as f32 * ROW_STEP, l.center_w - 5.0, ROW_H]
}

fn row_switch(_l: Lay, row: [f32; 4]) -> [f32; 4] {
    [row[0] + row[2] - 29.0, row[1] + 8.0, 22.0, 10.0]
}

fn big_switch(l: Lay) -> [f32; 4] {
    [l.rx + l.right_w - 40.0, l.body_y + 8.0, 30.0, 13.0]
}

fn ctl_area(l: Lay) -> [f32; 4] {
    [l.rx + 10.0, l.body_y + 72.0, l.right_w - 20.0, (l.body_h - 76.0).max(1.0)]
}

fn ctl_y(l: Lay, i: usize) -> f32 {
    ctl_area(l)[1] + i as f32 * CTL_STEP
}

fn ctl_slider(l: Lay, i: usize) -> [f32; 4] {
    let a = ctl_area(l);
    [a[0] + 2.0, ctl_y(l, i) + 20.0, a[2] - 4.0, 2.0]
}

fn visible_rows(l: Lay) -> usize {
    ((l.body_h - 20.0) / ROW_STEP).floor().max(1.0) as usize
}

fn visible_controls(l: Lay) -> usize {
    (ctl_area(l)[3] / CTL_STEP).floor().max(1.0) as usize
}

fn module_description(key: &str) -> &'static str {
    match key {
        "preset_funtime" => "Килаура с автопрыжком, обычная дальность 3 блока и автототем. Нажмите применить.",
        "preset_autocrit" => "Готовый автобой: наведение, прыжок и удар по откату. Дальность 3 блока. Нажмите применить.",
        "preset_v2" => "Килаура: автопрыжок и крит на падении по откату.",
        "preset_bedwars" => "BedWars: V5 килаура (с края — сразу, иначе крит), автомост V2 с пакетами и плавной наводкой, автототем и перл включены.",
        "automine" => "Ищет алмазы рядом и строит путь с добычей препятствий. Не видит скрытые сервером руды. Останавливается у жидкостей и опасных обрывов.",
        "killaura" => "Автоматически наводится, прыгает и бьёт только на падении по полному откату оружия.",
        "criticals" => "Крит V1: подойдите к игроку — автоматический прыжок и удар на спаде. В воде и на лестнице крит невозможен.",
        "reach_on" => "Увеличивает выбор цели точно под прицелом. Стены перекрывают удар. Допустимую дальность определяет сервер.",
        "hvh" => "Обход противника по кругу и критические удары по откату. Без вращения камеры и ускорения.",
        "fullrange" => "Сближение с противником с помощью заряда ветра. Заряд должен быть в инвентаре.",
        "mace" => "Удар булавой после подъёма зарядом ветра.",
        "scaffold" => "Строит мост под ногами. V2: пакетная установка, плавная наводка на грань и клики с человеческим разбросом. V1: простая установка по таймеру.",
        "housebuilder" => "Строит дом 5×5. Возьмите блоки. Выключите и включите для нового плана.",
        "freelook" => "Удерживайте F6 для обзора вокруг игрока. Отпустите для возврата камеры.",
        "zoom" => "Удерживайте Z для плавного приближения.",
        "xhair" => "Форма, цвет, прозрачность и обводка прицела.",
        "hud" => "Частота кадров, пинг сервера, координаты и направление.",
        "modulelist" => "Список включённых функций справа.",
        "armorhud" => "Снаряжение и оставшаяся прочность.",
        "potionhud" => "Эффекты зелий и время до их окончания.",
        "cps" => "Количество нажатий каждой кнопки мыши за последнюю секунду.",
        "keystrokes" => "Показывает нажатия клавиш движения, прыжка и кнопок мыши.",
        "blockoverlay" => "Цвет, толщина контура и заливка выбранного блока.",
        "particles" => "Частицы после удара и подтверждённого уменьшения здоровья цели.",
        "killeffect" => "Эффект после подтверждённой смерти цели.",
        "guiblur" => "Размытие фона меню и инвентаря.",
        "clearwater" => "Убирает подводный туман и наложение воды.",
        "clearlava" => "Убирает туман лавы. Поверхность лавы остаётся непрозрачной.",
        "clearfog" => "Убирает туман вдали, в воде и лаве.",
        "scoreboard" => "Скрывает боковую таблицу сервера.",
        "trails" => "След из частиц за игроком.",
        "cosmetics" => "Анимированные геометрические крылья, плащ или нимб. Видны локально в третьем лице.",
        "chestfinder" => "Сундуки в радиусе до 1000 блоков: загруженные и запомненные за сеанс. Синий путь показывает доступный участок поверхности.",
        "sdk_info" => "Доступные возможности и ограничения движка.",
        "nickswitcher" => "Меняет локальное отображение ника в чате и над игроком.",
        "preset_reset" => "Восстанавливает исходные настройки. Профили сохраняются.",
        "preset_visual" => "Включает визуальные эффекты, информацию и прицел.",
        "config_info" => "Применяйте готовые настройки или сохраняйте собственные профили.",
        "lowfire" => "Опускает огонь, чтобы не закрывать обзор.",
        "staticfov" => "Постоянный угол обзора при беге и эффектах зелий.",
        "fpsboost" => "Обновляет подсветку реже для снижения нагрузки.",
        "slot1" | "slot2" | "slot3" => "Загрузите или сохраните выбранный профиль.",
        _ => "Выберите функцию. Настройки применяются сразу.",
    }
}

fn wrapped_text(batch: &mut dyn DrawContext, text: &str, at: [f32; 2], width: f32, color: u32, max_lines: usize) {
    let mut line = String::new();
    let mut y = at[1];
    let mut count = 0;
    for word in text.split_whitespace() {
        let next = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if !line.is_empty() && batch.text_width(&next) > width {
            batch.text(&line, [at[0], y], color, false);
            count += 1;
            if count >= max_lines { return; }
            y += 10.0;
            line = word.to_owned();
        } else {
            line = next;
        }
    }
    if !line.is_empty() { batch.text(&line, [at[0], y], color, false); }
}

// ---- Drawing helpers -----------------------------------------------------

fn scaled_text(batch: &mut dyn DrawContext, x: f32, y: f32, s: &str, argb: u32, k: f32) {
    let _ = batch.gui_paint(&[
        GuiDraw::Push(vec![PoseOp::Translate(x, y)]),
        GuiDraw::Push(vec![PoseOp::Scale(k, k)]),
        GuiDraw::Text {
            text: Text::literal(s.to_owned()),
            x: 0,
            y: 0,
            color: argb,
            shadow: true,
        },
        GuiDraw::Pop,
        GuiDraw::Pop,
    ]);
}

fn lerp_color(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| {
        let av = ((a >> shift) & 0xff) as f32;
        let bv = ((b >> shift) & 0xff) as f32;
        ((av + (bv - av) * t).round() as u32) & 0xff
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn outline(batch: &mut dyn DrawContext, rect: [f32; 4], argb: u32) {
    let [x, y, w, h] = rect;
    batch.fill([x, y, w, 1.0], argb);
    batch.fill([x, y + h - 1.0, w, 1.0], argb);
    batch.fill([x, y, 1.0, h], argb);
    batch.fill([x + w - 1.0, y, 1.0, h], argb);
}

fn corner_inset(dy: f32, r: f32) -> f32 {
    if dy >= r || r <= 0.0 {
        return 0.0;
    }
    let d = r - dy;
    r - (r * r - d * d).max(0.0).sqrt()
}

fn fill_round(batch: &mut dyn DrawContext, rect: [f32; 4], radius: f32, color: u32) {
    let [x, y, w, h] = rect;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let r = radius.min(w * 0.5).min(h * 0.5);
    if r < 0.7 {
        batch.fill(rect, color);
        return;
    }
    let cap = r.ceil() as i32;
    for i in 0..cap {
        let dy = i as f32 + 0.5;
        let inset = corner_inset(dy, r);
        batch.fill([x + inset, y + i as f32, w - 2.0 * inset, 1.0], color);
    }
    for i in 0..cap {
        let dy = i as f32 + 0.5;
        let inset = corner_inset(dy, r);
        batch.fill(
            [x + inset, y + h - 1.0 - i as f32, w - 2.0 * inset, 1.0],
            color,
        );
    }
    batch.fill([x, y + r, w, h - 2.0 * r], color);
}

fn round_outline(batch: &mut dyn DrawContext, rect: [f32; 4], radius: f32, color: u32) {
    let [x, y, w, h] = rect;
    let r = radius.min(w * 0.5).min(h * 0.5);
    if r < 0.7 {
        outline(batch, rect, color);
        return;
    }
    let cap = r.ceil() as i32;
    for i in 0..=cap {
        let dy = (i as f32).min(r);
        let inset = corner_inset(dy, r);
        batch.fill([x + inset, y + dy, 1.0, 1.0], color);
        batch.fill([x + w - 1.0 - inset, y + dy, 1.0, 1.0], color);
        batch.fill([x + inset, y + h - 1.0 - dy, 1.0, 1.0], color);
        batch.fill([x + w - 1.0 - inset, y + h - 1.0 - dy, 1.0, 1.0], color);
    }
    batch.fill([x + r, y, w - 2.0 * r, 1.0], color);
    batch.fill([x + r, y + h - 1.0, w - 2.0 * r, 1.0], color);
    batch.fill([x, y + r, 1.0, h - 2.0 * r], color);
    batch.fill([x + w - 1.0, y + r, 1.0, h - 2.0 * r], color);
}

fn point_in(rect: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[0] <= rect[0] + rect[2] && p[1] >= rect[1] && p[1] <= rect[1] + rect[3]
}

fn tracked(batch: &mut dyn DrawContext, x: f32, y: f32, s: &str, argb: u32, spacing: f32) {
    let mut cx = x;
    for ch in s.chars() {
        let txt = ch.to_string();
        batch.text(&txt, [cx, y], argb, false);
        cx += batch.text_width(&txt) + spacing;
    }
}

fn tracked_w(batch: &dyn DrawContext, s: &str, spacing: f32) -> f32 {
    let mut w = 0.0;
    for ch in s.chars() {
        let txt = ch.to_string();
        w += batch.text_width(&txt) + spacing;
    }
    w - spacing
}

// ---- Glass widgets -------------------------------------------------------

fn glass(batch: &mut dyn DrawContext, rect: [f32; 4], radius: f32, fill: u32, border: u32) {
    let [x, y, w, h] = rect;
    fill_round(batch, [x, y + 5.0, w, h], radius, 0x30000000);
    fill_round(batch, [x + 2.0, y + 9.0, w - 4.0, h], radius, 0x22000000);
    fill_round(batch, rect, radius, fill);
    batch.fill([x + 1.0, y + 1.0, w - 2.0, 1.0], 0x12ffffff);
    round_outline(batch, rect, radius, border);
}

fn slider(batch: &mut dyn DrawContext, track: [f32; 4], f: f32, accent: u32, hover: bool) {
    let f = f.clamp(0.0, 1.0);
    fill_round(batch, track, 1.0, 0x2affffff);
    if f > 0.0 {
        fill_round(batch, [track[0], track[1], track[2] * f, track[3]], 1.0, accent);
    }
    let d = if hover { 8.0 } else { 6.0 };
    let kx = track[0] + track[2] * f;
    fill_round(
        batch,
        [kx - d * 0.5, track[1] + 1.0 - d * 0.5, d, d],
        d * 0.5,
        0xfff2f5fa,
    );
    round_outline(
        batch,
        [kx - d * 0.5, track[1] + 1.0 - d * 0.5, d, d],
        d * 0.5,
        accent,
    );
}

fn bar(batch: &mut dyn DrawContext, rect: [f32; 4], frac: f32, colour: u32) {
    fill_round(batch, rect, 1.0, 0x3a000000);
    let w = (rect[2] * frac.clamp(0.0, 1.0)).max(0.0);
    if w > 0.0 {
        fill_round(batch, [rect[0], rect[1], w, rect[3]], 1.0, colour);
    }
}

fn draw_crosshair(draw: &mut dyn DrawContext, at: [f32; 2], host: &dyn ClientHost, spread: f32) {
    let [cx, cy] = at;
    let size = f64_of(host, "xhair_size", 4.0).clamp(1.0, 12.0) as f32;
    let gap = f64_of(host, "xhair_gap", 2.0).clamp(0.0, 8.0) as f32 + spread;
    let width = f64_of(host, "xhair_width", 1.0).clamp(1.0, 4.0) as f32;
    let alpha = (f64_of(host, "xhair_alpha", 100.0).clamp(5.0, 100.0) * 2.55).round() as u32;
    let rgb = if host.setting_choice("xhair_color").unwrap_or(0) == 1 {
        let red = f64_of(host, "xhair_r", 255.0).clamp(0.0, 255.0) as u32;
        let green = f64_of(host, "xhair_g", 255.0).clamp(0.0, 255.0) as u32;
        let blue = f64_of(host, "xhair_b", 255.0).clamp(0.0, 255.0) as u32;
        (red << 16) | (green << 8) | blue
    } else { acc(host) & 0x00ff_ffff };
    let color = (alpha << 24) | rgb;
    let outline = on(host, "xhair_outline");
    let mut rectangles = Vec::with_capacity(5);
    match host.setting_choice("xhair_style").unwrap_or(0) {
        1 => rectangles.push([cx - size * 0.5, cy - size * 0.5, size, size]),
        2 => {
            let radius = size.max(2.0) + spread;
            for pass in 0..if outline { 2 } else { 1 } {
                let edge = outline && pass == 0;
                let half = (width + if edge { 2.0 } else { 0.0 }) * 0.5;
                let tint = if edge { alpha.min(200) << 24 } else { color };
                for i in 0..48 {
                    let a = i as f32 / 48.0 * std::f32::consts::TAU;
                    let b = (i + 1) as f32 / 48.0 * std::f32::consts::TAU;
                    draw.quad([
                        [cx + a.cos() * (radius - half), cy + a.sin() * (radius - half)],
                        [cx + a.cos() * (radius + half), cy + a.sin() * (radius + half)],
                        [cx + b.cos() * (radius + half), cy + b.sin() * (radius + half)],
                        [cx + b.cos() * (radius - half), cy + b.sin() * (radius - half)],
                    ], tint);
                }
            }
            if on(host, "xhair_dot") { rectangles.push([cx - width * 0.5, cy - width * 0.5, width, width]); }
        }
        _ => {
            rectangles.extend([
                [cx - gap - size, cy - width * 0.5, size, width],
                [cx + gap, cy - width * 0.5, size, width],
                [cx - width * 0.5, cy - gap - size, width, size],
                [cx - width * 0.5, cy + gap, width, size],
            ]);
            if on(host, "xhair_dot") { rectangles.push([cx - width * 0.5, cy - width * 0.5, width, width]); }
        }
    }
    if outline {
        for &[x, y, w, h] in &rectangles { draw.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], alpha.min(200) << 24); }
    }
    for rect in rectangles { draw.fill(rect, color); }
}

/// A small key cap for the keystrokes HUD.
fn key_cap(batch: &mut dyn DrawContext, rect: [f32; 4], label: &str, down: bool, accent: u32) {
    let fill = if down { accent } else { 0x66000000 };
    let text = if down { 0xff0b0d12 } else { TXT };
    fill_round(batch, rect, 2.0, fill);
    let tw = batch.text_width(label);
    batch.text(
        label,
        [rect[0] + rect[2] * 0.5 - tw * 0.5, rect[1] + 3.0],
        text,
        true,
    );
}

// ---- Criticals / combat helpers -----------------------------------------

struct Target {
    entity: EntityRef,
    aim: [f64; 3],
    center: [f64; 3],
    dist: f64,
    angle: f32,
}

fn skip_kind(host: &dyn ClientHost, e: EntityRef) -> bool {
    let Some(key) = e.kind(host) else {
        return false;
    };
    let id = key.id(host);
    matches!(
        id.as_str(),
        "minecraft:item"
            | "minecraft:experience_orb"
            | "minecraft:arrow"
            | "minecraft:spectral_arrow"
            | "minecraft:area_effect_cloud"
            | "minecraft:item_frame"
            | "minecraft:glow_item_frame"
            | "minecraft:painting"
            | "minecraft:armor_stand"
            | "minecraft:end_crystal"
            | "minecraft:marker"
    )
}

/// Index of the snapshot item closest to the crosshair within `range`, with its
/// live distance. Reads the cached list, so no entity query happens here.
fn nearest_by_angle(host: &dyn ClientHost, cache: &EspCache, range: f64) -> Option<(usize, f64)> {
    let camera = host.camera()?;
    let eye = camera.position;
    let view = (camera.yaw, camera.pitch);
    let mut best: Option<(usize, f64, f32)> = None;
    for (i, item) in cache.items.iter().enumerate() {
        let dist = logic::distance(eye, item.center);
        if dist > range {
            continue;
        }
        let angle = logic::angle_between(
            view,
            (
                logic::yaw_to(eye, item.center),
                logic::pitch_to(eye, item.center),
            ),
        );
        let better = match best {
            None => true,
            Some((_, _, cur)) => angle < cur,
        };
        if better {
            best = Some((i, dist, angle));
        }
    }
    best.map(|(i, dist, _)| (i, dist))
}

fn find_target(host: &dyn ClientHost, range: f64, by_angle: bool) -> Option<Target> {
    find_target_preferred(host, range, by_angle, 0)
}

fn find_target_preferred(host: &dyn ClientHost, range: f64, by_angle: bool, preferred: u32) -> Option<Target> {
    let player = host.local_player()?;
    let local = player.entity();
    let local_id = local.id();
    let level = player.level(host)?;
    let camera = host.camera()?;
    let eye = camera.position;
    let view = (camera.yaw, camera.pitch);
    let min = [eye[0] - range, eye[1] - range, eye[2] - range];
    let max = [eye[0] + range, eye[1] + range, eye[2] + range];
    let entities = level.entities_in(host, min, max)?;
    let mut best: Option<Target> = None;
    for e in entities {
        // Never aim at ourselves (third-person/freecam/odd camera cases).
        if e == local || e.id() == local_id {
            continue;
        }
        let Some(kind) = e.kind(host) else { continue };
        let kind_id = kind.id(host);
        let aura = on(host, "killaura");
        // SDK LivingRef reads only the local player on a client. Other
        // entities must be selected through client EntityRef geometry/type.
        if !combat_helpers::is_target(&kind_id) {
            continue;
        }
        if (!aura && kind_id != "minecraft:player")
            || (aura && combat_helpers::animal(&kind_id) && !on(host, "ka_animals")) {
            continue;
        }
        if skip_kind(host, e) {
            continue;
        }
        let Some(aabb) = e.bounding_box(host) else { continue };
        let b = Aabb::from_corners(aabb[0], aabb[1]);
        if !aura && b.max[1] - b.min[1] < 0.5 {
            continue;
        }
        let center = b.center();
        if !aura && logic::horizontal_distance(eye, center) < 0.6 && (eye[1] - center[1]).abs() < 1.5 {
            continue;
        }
        if let Some(living) = host.living(e) {
            if living.health(host).unwrap_or(1.0) <= 0.0 {
                continue;
            }
        }
        let closest = [eye[0].clamp(b.min[0], b.max[0]), eye[1].clamp(b.min[1], b.max[1]), eye[2].clamp(b.min[2], b.max[2])];
        let dist = logic::distance(eye, closest);
        if dist > range {
            continue;
        }
        let aim = combat_helpers::nearest_aim(eye, b.min, b.max);
        let angle = logic::angle_between(view, (logic::yaw_to(eye, aim), logic::pitch_to(eye, aim)));
        let better = match &best {
            None => true,
            Some(cur) => {
                if by_angle {
                    angle < cur.angle
                } else {
                    dist < cur.dist
                }
            }
        };
        if e.id() == preferred || better {
            best = Some(Target {
                entity: e,
                aim,
                center,
                dist,
                angle,
            });
            if e.id() == preferred { return best; }
        }
    }
    best
}

fn play_hit(host: &mut dyn ClientHost, crit: bool) {
    if !on_mut(host, "hitsound") {
        return;
    }
    let volume = f64_of(host, "hs_volume", 0.7).clamp(0.0, 1.0) as f32;
    let pitch = f64_of(host, "hs_pitch", 1.0).clamp(0.8, 1.2) as f32;
    if volume <= 0.0 {
        return;
    }
    let id = if crit {
        "minecraft:entity.player.attack.crit"
    } else {
        "minecraft:entity.player.attack.strong"
    };
    let _ = host.play_local_sound(&SoundPlay::ui(id).with_volume(volume).with_pitch(pitch), 0);
}

fn play_ui(host: &dyn ClientHost, id: &str) {
    let _ = host.play_local_sound(&SoundPlay::ui(id).with_volume(0.5).with_pitch(1.0), 0);
}

/// Whether a stack is the named item: registry key when known, localized name
/// otherwise (English and Russian clients).
fn stack_is(host: &dyn ClientHost, stack: &ItemStack, key: Option<&ItemKey>, id: &str, alt: &str, ru: &str) -> bool {
    if let Some(key) = key {
        if stack.item() == *key {
            return true;
        }
    }
    let name = host.hover_name(stack).to_lowercase();
    name.contains(id) || name.contains(alt) || name.contains(ru)
}

fn stack_is_wind(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    stack_is(host, stack, WIND_ITEM.get(), "wind charge", "wind_charge", "заряд ветра")
}

fn holding_placeable(host: &dyn ClientHost) -> bool {
    main_hand(host).is_some_and(|stack| stack.count() > 0 && host.item_block(stack.item()).is_some())
}

fn main_hand(host: &dyn ClientHost) -> Option<ItemStack> {
    host.local_player()
        .and_then(|p| host.living(p.entity()))
        .and_then(|living| living.hand_item(host, Hand::Main))
}

/// Checks if the player has a wind charge in their main hand.
fn has_wind_charge(host: &dyn ClientHost) -> bool {
    main_hand(host).map(|stack| stack_is_wind(host, &stack)).unwrap_or(false)
}

fn attack(host: &mut dyn ClientHost, crit: bool) -> bool {
    if host.click_mapping("key.attack").is_err() {
        return false;
    }
    play_hit(host, crit);
    true
}

// ---- Auto tool -----------------------------------------------------------

/// Tool family a block is best broken with, from its registry id.
fn block_tool_kind(id: &str) -> &'static str {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    let has = |list: &[&str]| list.iter().any(|k| id.contains(k));
    if has(&["wool", "cobweb", "leaves", "vine", "glow_lichen", "tall_grass", "fern", "seagrass"]) {
        "shears"
    } else if has(&["bamboo", "cocoa"]) {
        "sword"
    } else if has(&[
        "log", "planks", "wood", "fence", "gate", "door", "trapdoor", "crafting_table",
        "bookshelf", "chest", "barrel", "ladder", "sign", "lectern", "composter", "beehive",
        "bee_nest", "mushroom_block", "melon", "pumpkin", "jukebox", "note_block", "cartography",
        "fletching", "smithing", "loom", "campfire", "crimson", "warped",
    ]) {
        "axe"
    } else if has(&[
        "dirt", "grass_block", "podzol", "mycelium", "farmland", "clay", "gravel", "sand",
        "soul_sand", "soul_soil", "snow", "mud", "sponge", "rooted", "peanut",
    ]) {
        "shovel"
    } else if has(&["hay_block", "dried_kelp", "sculk", "moss_block", "wart_block", "shroomlight"]) {
        "hoe"
    } else if has(&[
        "stone", "cobble", "deepslate", "granite", "diorite", "andesite", "tuff", "calcite",
        "basalt", "blackstone", "netherrack", "obsidian", "ore", "amethyst", "terracotta",
        "concrete", "brick", "sandstone", "prismarine", "purpur", "end_stone", "dripstone",
        "copper", "iron_block", "gold_block", "diamond_block", "emerald_block", "lapis",
        "redstone", "coal_block", "quartz", "furnace", "anvil", "hopper", "rail", "iron_bars",
        "spawner", "beacon", "shulker", "magma", "glowstone", "sea_lantern", "glass", "ice",
    ]) {
        "pickaxe"
    } else {
        ""
    }
}

/// Tool family a held stack belongs to, from its localized display name.
fn tool_held_kind(name: &str) -> &'static str {
    if name.contains("pickaxe") || name.contains("кирк") {
        "pickaxe"
    } else if name.contains("axe") || name.contains("топор") {
        "axe"
    } else if name.contains("shovel") || name.contains("лопат") {
        "shovel"
    } else if name.contains("hoe") || name.contains("мотыг") {
        "hoe"
    } else if name.contains("shears") || name.contains("ножниц") {
        "shears"
    } else if name.contains("sword") || name.contains("меч") {
        "sword"
    } else {
        ""
    }
}

/// Material rank of a tool; netherite beats diamond, then iron, stone, gold, wood.
fn tool_material_rank(name: &str) -> i32 {
    if name.contains("netherite") || name.contains("незерит") {
        6
    } else if name.contains("diamond") || name.contains("алмаз") {
        5
    } else if name.contains("iron") || name.contains("желез") {
        4
    } else if name.contains("stone") || name.contains("камен") {
        3
    } else if name.contains("golden") || name.contains("gold") || name.contains("золот") {
        2
    } else if name.contains("wooden") || name.contains("wood") || name.contains("дерев") {
        1
    } else {
        0
    }
}

fn waypoint_distance(distance: f64) -> String {
    if distance < 10.0 {
        format!("{distance:.1} м")
    } else if distance < 1000.0 {
        format!("{distance:.0} м")
    } else {
        format!("{:.2} км", distance / 1000.0)
    }
}

const HEART_PATTERN: [&str; 7] = [
    ".XX.XX.",
    "XXXXXXX",
    "XXXXXXX",
    "XXXXXXX",
    ".XXXXX.",
    "..XXX..",
    "...X...",
];

/// Draw one pixel-art heart, filled up to `keep` of its width (0.5 = half).
fn heart_pixels(batch: &mut dyn DrawContext, x: f32, y: f32, px: f32, color: u32, keep: f32) {
    let limit = keep.clamp(0.0, 1.0) * 7.0;
    for (row, line) in HEART_PATTERN.iter().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            if ch == 'X' && col as f32 + 0.5 <= limit {
                batch.fill([x + col as f32 * px, y + row as f32 * px, px, px], color);
            }
        }
    }
}

fn draw_hearts(batch: &mut dyn DrawContext, x: f32, y: f32, px: f32, gap: f32, ratio: f32, count: usize) {
    let filled = ratio.clamp(0.0, 1.0) * count as f32;
    for i in 0..count {
        let hx = x + i as f32 * (7.0 * px + gap);
        heart_pixels(batch, hx + px * 0.5, y + px * 0.5, px, 0x66000000, 1.0);
        heart_pixels(batch, hx, y, px, 0x7720283a, 1.0);
        let fill = (filled - i as f32).clamp(0.0, 1.0);
        if fill > 0.0 {
            let color = if fill >= 1.0 { 0xffff4d6a } else { 0xffcf3550 };
            heart_pixels(batch, hx, y, px, color, fill);
            if fill > 0.2 {
                batch.fill([hx + px * 1.0, y + px * 1.0, px, px], 0x88ffffff);
            }
        }
    }
}

// ---- Mod impl ------------------------------------------------------------

impl Mod {
    /// Switch the hotbar to the best tool for the block under the crosshair
    /// while the attack key is held. Never reacts to entity attacks.
    fn auto_tool(&self, host: &mut dyn ClientHost) {
        if !on(host, "autotool") || !host.playing() || Self::menu_open(host)
            || fc::active() || perspective::view().is_some() || host.observed_screen_id().is_some() {
            return;
        }
        if !mapping_down(host, "key.attack") {
            return;
        }
        let Some(hit) = host.raycast(4.5) else { return };
        if let Some(target) = find_target(host, 4.0, true) {
            if target.angle < 14.0 {
                return;
            }
        }
        let block_id = hit.block.id(host).to_lowercase();
        let wanted = block_tool_kind(&block_id);
        if wanted.is_empty() {
            return;
        }
        let Some(player) = host.local_player() else { return };
        let entity = player.entity();
        // `player_inventory_slots` is server-side only. Read the hotbar through
        // the client's own inventory instead: choosing a slot is immediate and
        // the game sends just the one final carried-item packet next tick.
        let Some(selected) = player.selected_slot(host) else { return };
        let mut best_slot = selected as u8;
        let mut best_rank = 0;
        let mut current_rank = 0;
        for slot in 0..9u8 {
            if host.select_hotbar_slot(slot).is_err() {
                continue;
            }
            let Some(stack) = host.living(entity).and_then(|living| living.hand_item(host, Hand::Main)) else {
                continue;
            };
            if stack.count() == 0 {
                continue;
            }
            let name = host.hover_name(&stack).to_lowercase();
            let rank = if tool_held_kind(&name) == wanted {
                10 + tool_material_rank(&name)
            } else {
                0
            };
            if slot as usize == selected {
                current_rank = rank;
            }
            if rank > best_rank {
                best_rank = rank;
                best_slot = slot;
            }
        }
        if best_slot as usize != selected {
            let _ = host.select_hotbar_slot(best_slot);
        }
        if best_rank <= current_rank {
            return;
        }
    }

    /// Read saved waypoints once per session.
    fn load_waypoints(&self, host: &dyn ClientHost) {
        if self.waypoints_loaded.swap(true, Relaxed) {
            return;
        }
        let Ok(path) = ConfigPath::new("waypoints.txt") else { return };
        let Ok(bytes) = host.data_files().read(&path) else { return };
        let Ok(text) = String::from_utf8(bytes) else { return };
        let mut loaded = Vec::new();
        for line in text.lines() {
            let mut parts = line.splitn(4, '\t');
            let (Some(name), Some(x), Some(y), Some(z)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let (Ok(x), Ok(y), Ok(z)) = (x.parse::<f64>(), y.parse::<f64>(), z.parse::<f64>()) else {
                continue;
            };
            if name.is_empty() || loaded.len() >= 32 {
                continue;
            }
            loaded.push(Waypoint { name: name.to_owned(), pos: [x, y, z] });
        }
        let mut stored = self.waypoints.lock().unwrap_or_else(|p| p.into_inner());
        if stored.is_empty() {
            *stored = loaded;
        }
    }

    fn save_waypoints(&self, host: &dyn ClientHost) {
        let Ok(path) = ConfigPath::new("waypoints.txt") else { return };
        let mut text = String::new();
        let stored = self.waypoints.lock().unwrap_or_else(|p| p.into_inner());
        for wp in stored.iter() {
            text.push_str(&format!("{}\t{}\t{}\t{}\n", wp.name, wp.pos[0], wp.pos[1], wp.pos[2]));
        }
        let _ = host.data_files().write(&path, text.as_bytes());
    }

    /// Handle `/waypoint ...` typed in chat. Returns true when the command was
    /// ours, so it is never sent to the server.
    fn waypoint_command(&self, host: &mut dyn ClientHost, command: &str) -> bool {
        let trimmed = command.trim();
        let (head, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((head, rest)) => (head, rest.trim()),
            None => (trimmed, ""),
        };
        let head = head.to_ascii_lowercase();
        if head != "waypoint" && head != "wp" {
            return false;
        }
        self.load_waypoints(host);
        let lower = rest.to_ascii_lowercase();
        let reply;
        if rest.is_empty() || lower == "list" || lower == "help" {
            let stored = self.waypoints.lock().unwrap_or_else(|p| p.into_inner());
            if stored.is_empty() {
                reply = "Вейпоинты: /waypoint <название> — поставить точку здесь, /waypoint del <имя>, /waypoint clear".to_owned();
            } else {
                let here = host.local_player().and_then(|p| p.entity().position(host));
                let mut text = format!("Вейпоинты ({}):", stored.len());
                for wp in stored.iter() {
                    let distance = here.map(|pos| logic::distance(pos, wp.pos)).unwrap_or(0.0);
                    text.push_str(&format!("  {} — {};", wp.name, waypoint_distance(distance)));
                }
                reply = text;
            }
        } else if lower == "clear" || lower == "reset" {
            self.waypoints.lock().unwrap_or_else(|p| p.into_inner()).clear();
            self.save_waypoints(host);
            reply = "Все вейпоинты удалены.".to_owned();
        } else if let Some(name) = rest
            .strip_prefix("del ")
            .or_else(|| rest.strip_prefix("delete "))
            .or_else(|| rest.strip_prefix("remove "))
        {
            let name = name.trim();
            let removed = {
                let mut stored = self.waypoints.lock().unwrap_or_else(|p| p.into_inner());
                let before = stored.len();
                stored.retain(|wp| !wp.name.eq_ignore_ascii_case(name));
                before - stored.len()
            };
            if removed > 0 {
                self.save_waypoints(host);
                reply = format!("Вейпоинт «{name}» удалён.");
            } else {
                reply = format!("Вейпоинт «{name}» не найден.");
            }
        } else if let Some(pos) = host.local_player().and_then(|p| p.entity().position(host)) {
            let name: String = rest.chars().take(28).collect();
            let name = name.trim().to_owned();
            if name.is_empty() {
                reply = "Укажите название: /waypoint <название>".to_owned();
            } else {
                {
                    let mut stored = self.waypoints.lock().unwrap_or_else(|p| p.into_inner());
                    if let Some(existing) = stored.iter_mut().find(|wp| wp.name.eq_ignore_ascii_case(&name)) {
                        existing.pos = pos;
                    } else {
                        if stored.len() >= 32 {
                            stored.remove(0);
                        }
                        stored.push(Waypoint { name: name.clone(), pos });
                    }
                }
                self.save_waypoints(host);
                reply = format!(
                    "Вейпоинт «{name}» поставлен: {} {} {}",
                    pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32
                );
            }
        } else {
            reply = "Вейпоинт можно поставить только в игре.".to_owned();
        }
        let _ = host.chat_line(Text::literal(reply));
        true
    }

    /// Waypoint list and world markers with distance in metres.
    fn draw_waypoints(&self, host: &dyn ClientHost, batch: &mut dyn DrawContext, accent: u32, w: f32, h: f32) {
        if !on(host, "waypoints") {
            return;
        }
        let Some(here) = host.local_player().and_then(|p| p.entity().position(host)) else { return };
        let stored = self.waypoints.lock().unwrap_or_else(|p| p.into_inner());
        if stored.is_empty() {
            return;
        }
        let mut rows: Vec<(f64, &Waypoint)> =
            stored.iter().map(|wp| (logic::distance(here, wp.pos), wp)).collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        // World markers for nearby points that are on screen.
        for (distance, wp) in rows.iter() {
            if *distance > 512.0 {
                continue;
            }
            let Some(p) = host.project([wp.pos[0], wp.pos[1] + 1.8, wp.pos[2]]) else { continue };
            let sx = (p[0] + 1.0) * 0.5 * w;
            let sy = (1.0 - p[1]) * 0.5 * h;
            if sx < 6.0 || sx > w - 6.0 || sy < 14.0 || sy > h - 14.0 {
                continue;
            }
            fill_round(batch, [sx - 5.0, sy - 5.0, 10.0, 10.0], 2.0, accent_glow(accent, 0xdd));
            batch.fill([sx - 1.5, sy - 1.5, 3.0, 3.0], 0xffffffff);
            let label = format!("{}  {}", wp.name, waypoint_distance(*distance));
            let tw = batch.text_width(&label);
            let lx = (sx - tw * 0.5).clamp(4.0, (w - tw - 4.0).max(4.0));
            fill_round(batch, [lx - 3.0, sy + 8.0, tw + 6.0, 12.0], 3.0, 0x99000000);
            batch.text(&label, [lx, sy + 10.0], 0xffffffff, true);
        }
        // Compact list on the left under the info card.
        let mut y: f32 = if on(host, "hud") { 58.0 } else { 6.0 };
        if on(host, "chestfinder") {
            y = y.max(76.0);
        }
        let header = format!("ТОЧКИ  {}", rows.len());
        let hw = batch.text_width(&header);
        fill_round(batch, [6.0, y, hw + 12.0, 13.0], 3.0, 0x88000000);
        batch.fill([6.0, y, 2.0, 13.0], accent);
        batch.text(&header, [12.0, y + 2.0], accent, true);
        y += 15.0;
        for (i, (distance, wp)) in rows.iter().take(8).enumerate() {
            if y + 15.0 > h - 110.0 {
                break;
            }
            let dist_text = waypoint_distance(*distance);
            let name_w = batch.text_width(&wp.name);
            let dist_w = batch.text_width(&dist_text);
            let bw = (name_w + dist_w + 22.0).max(96.0);
            fill_round(batch, [6.0, y, bw, 14.0], 3.0, 0x88000000);
            batch.fill([6.0, y, 2.0, 14.0], accent);
            batch.text(&wp.name, [12.0, y + 2.0], TXT, i == 0);
            batch.text(&dist_text, [6.0 + bw - dist_w - 5.0, y + 2.0], if i == 0 { accent } else { TXT2 }, false);
            y += 15.0;
        }
    }

    fn tick_now(&self) -> u32 {
        self.tick.load(Relaxed)
    }

    fn pearl_chase(&self, host: &mut dyn ClientHost) -> bool {
        let restore = self.pearl_restore.load(Relaxed);
        if restore > 0 && self.tick_now().wrapping_sub(self.pearl_tick.load(Relaxed)) < 100 {
            let _ = host.select_hotbar_slot((restore - 1) as u8);
            self.pearl_restore.store(0, Relaxed);
            return true;
        }
        if !on(host, "pearlchase") || !host.playing() || Self::menu_open(host)
            || fc::active() || perspective::view().is_some() || host.observed_screen_id().is_some() { return false; }
        if self.tick_now().wrapping_sub(self.pearl_tick.load(Relaxed)) < 100 { return false; }
        let Some(target) = find_target(host, 24.0, true) else { return false };
        if target.dist < 6.0 { return false; }
        let Some(player) = host.local_player() else { return false };
        let Some(camera) = host.camera() else { return false };
        let Some(backend) = mod_api::backend_of(&*host) else { return false };
        let Some(selected) = backend.player_selected_slot(player) else { return false };
        let inventory = backend.player_inventory_slots(player).unwrap_or_default();
        let Some((slot, _)) = inventory.iter().find(|(slot, stack)| *slot < 9 && stack.count() > 0
            && stack_is(host, stack, None, "ender_pearl", "ender pearl", "жемчуг")) else { return false };
        let slot = *slot as u8;
        if selected != slot as usize {
            if host.select_hotbar_slot(slot).is_ok() { self.pearl_restore.store(selected as u32 + 1, Relaxed); }
            return true;
        }
        let horizontal = logic::horizontal_distance(camera.position, target.center);
        let Some(pitch) = combat_helpers::pearl_pitch(horizontal, target.center[1] - camera.position[1]) else { return false };
        let _ = host.set_local_rotation(logic::yaw_to(camera.position, target.center), pitch);
        if host.click_mapping("key.use").is_ok() { self.pearl_tick.store(self.tick_now(), Relaxed); }
        true
    }

    fn autototem(&self, host: &mut dyn ClientHost) -> bool {
        if !on(host, "autototem") || !host.playing() || Self::menu_open(host)
            || host.observed_screen_id().is_some() || self.tick_now().wrapping_sub(self.totem_tick.load(Relaxed)) < 5 { return false; }
        let Some(player) = host.local_player() else { return false };
        let Some(living) = host.living(player.entity()) else { return false };
        if living.hand_item(host, Hand::Off).map(|stack| stack.count() > 0
            && stack_is(host, &stack, None, "totem_of_undying", "totem", "тотем")).unwrap_or(false) { return false; }
        let Some(backend) = mod_api::backend_of(&*host) else { return false };
        let Some(menu) = backend.player_container_menu(player) else { return false };
        // Inventory menu only: never interpret chest or workstation slot numbers as player slots.
        if backend.menu_container_id(menu) != Some(0) || backend.menu_carried(menu).flatten().is_some() { return false; }
        let slot = (9..45).find(|slot| backend.menu_slot(menu, *slot).flatten().map(|stack| stack.count() > 0
            && stack_is(host, &stack, None, "totem_of_undying", "totem", "тотем")).unwrap_or(false));
        let Some(slot) = slot else { return false };
        self.totem_tick.store(self.tick_now(), Relaxed);
        menu.click(host, &[mod_api::MenuClick::Swap { slot, with: mod_api::SwapWith::Offhand }])
    }

    fn draw_custom_sky(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        let Some(camera) = host.camera() else { return };
        let origin = camera.position;
        let mut quads = Vec::new();
        for band in 0u32..8 {
            let low = band as f64 / 8.0 * std::f64::consts::FRAC_PI_2;
            let high = (band + 1) as f64 / 8.0 * std::f64::consts::FRAC_PI_2;
            let point = |angle: f64, elevation: f64| [origin[0] + angle.cos()*elevation.cos()*180.0,
                origin[1] + elevation.sin()*180.0, origin[2] + angle.sin()*elevation.cos()*180.0];
            for sector in 0..32 {
                let a = sector as f64 / 32.0 * std::f64::consts::TAU;
                let b = (sector+1) as f64 / 32.0 * std::f64::consts::TAU;
                let color = 0xff000000 | ((35-band*3) << 16) | ((28-band*2) << 8) | (82-band*7);
                quads.push(WorldQuad::new([point(a,low),point(a,high),point(b,high),point(b,low)],color,WorldDepth::Tested));
            }
        }
        let _ = draw.quads(&quads);
        let mut stars = Vec::new();
        for index in 0..96 {
            let azimuth = index as f64 * 2.399963;
            let elevation = 0.12 + ((index*37)%97) as f64 / 97.0 * 1.35;
            let at = [origin[0]+azimuth.cos()*elevation.cos()*175.0,origin[1]+elevation.sin()*175.0,
                origin[2]+azimuth.sin()*elevation.cos()*175.0];
            stars.push(WorldLine::new(at,[at[0]+0.13,at[1]+0.13,at[2]],0xffeee5ff,1.5,WorldDepth::Tested));
        }
        let _ = draw.lines(&stars);
    }

    fn draw_arrows(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        let Some(player) = host.local_player() else { return };
        let Some(level) = player.level(host) else { return };
        let Some(camera) = host.camera() else { return };
        let Some(backend) = mod_api::backend_of(host) else { return };
        let origin = camera.position;
        let mut lines = Vec::new();
        let mut quads = Vec::new();
        for entity in level.entities_in(host, origin.map(|n| n-64.0),origin.map(|n| n+64.0)).unwrap_or_default().into_iter().take(512) {
            let Some(kind) = entity.kind(host) else { continue };
            if !matches!(kind.id(host).as_str(), "minecraft:arrow" | "minecraft:spectral_arrow") { continue; }
            let (Some(at),Some(velocity)) = (entity.position(host),backend.entity_velocity(entity)) else { continue };
            let speed = velocity.iter().map(|n| n*n).sum::<f64>().sqrt();
            if speed < 0.02 { continue; }
            let direction = velocity.map(|n| n/speed);
            let end = std::array::from_fn(|i| at[i]+direction[i]*3.0);
            lines.push(WorldLine::new(at,end,WARN,2.0,WorldDepth::Tested));
            let side = [-direction[2],0.0,direction[0]];
            for sign in [-1.0,1.0] {
                lines.push(WorldLine::new(end,std::array::from_fn(|i| end[i]-direction[i]*0.55+side[i]*0.25*sign),WARN,2.0,WorldDepth::Tested));
            }
            // Predict where the arrow will land and outline that block.
            let mut point = at;
            let mut vel = velocity;
            let mut impact = None;
            for _ in 0..80 {
                vel[0] *= 0.99;
                vel[1] = vel[1] * 0.99 - 0.05;
                vel[2] *= 0.99;
                point = [point[0] + vel[0], point[1] + vel[1], point[2] + vel[2]];
                if point[1] < -64.0 { break; }
                let block = [
                    point[0].floor() as i32,
                    point[1].floor() as i32,
                    point[2].floor() as i32,
                ];
                if !host.block_collision(block).is_empty() {
                    impact = Some(block);
                    break;
                }
            }
            if let Some(b) = impact {
                let lo = [b[0] as f64 - 0.004, b[1] as f64 - 0.004, b[2] as f64 - 0.004];
                let hi = [b[0] as f64 + 1.004, b[1] as f64 + 1.004, b[2] as f64 + 1.004];
                let corners = [
                    [lo[0], lo[1], lo[2]],
                    [hi[0], lo[1], lo[2]],
                    [lo[0], hi[1], lo[2]],
                    [hi[0], hi[1], lo[2]],
                    [lo[0], lo[1], hi[2]],
                    [hi[0], lo[1], hi[2]],
                    [lo[0], hi[1], hi[2]],
                    [hi[0], hi[1], hi[2]],
                ];
                let edges = [(0,1),(1,3),(3,2),(2,0),(4,5),(5,7),(7,6),(6,4),(0,4),(1,5),(2,6),(3,7)];
                for (a, b) in edges {
                    lines.push(WorldLine::new(corners[a], corners[b], 0xffffc040, 2.5, WorldDepth::Tested));
                }
                for face in [[0usize,1,3,2],[4,5,7,6],[0,1,5,4],[2,3,7,6],[0,2,6,4],[1,3,7,5]] {
                    quads.push(WorldQuad::new(
                        [corners[face[0]], corners[face[1]], corners[face[2]], corners[face[3]]],
                        0x38ffc040,
                        WorldDepth::Tested,
                    ));
                }
            }
        }
        let _ = draw.lines(&lines);
        let _ = draw.quads(&quads);
    }

    fn set_menu(&self, open: bool) {
        self.menu.store(open, Relaxed);
        if !open {
            self.drag.store(-1, Relaxed);
        }
    }

    fn selected(&self, _host: &dyn ClientHost) -> usize {
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        let n = mods(cat).len();
        (self.sel.load(Relaxed) as usize) % n
    }

    fn selected_mod<'a>(&self, host: &dyn ClientHost) -> &'a ModDef {
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        &mods(cat)[self.selected(host)]
    }

    fn module_on(&self, host: &dyn ClientHost, key: &str) -> bool {
        if key == "freecam" {
            fc::active()
        } else {
            on(host, key)
        }
    }

    fn config_msg(&self, text: &str) {
        let mut g = self.config_msg.lock().unwrap_or_else(|p| p.into_inner());
        *g = text.to_string();
    }

    /// Buttons in the CONFIGS category: save a slot, apply a preset or show help.
    fn run_config_action(&self, host: &dyn ClientHost, key: &str) {
        if key == "nickswitcher" {
            let next = (host.setting_choice("nick_style").unwrap_or(0) + 1) % 4;
            host.set_setting(ID, "nick_style", &next.to_string());
            set_on(host, "nickswitcher", true);
            let name = ["Steve", "Alex", "Notch", "Herobrine"][next as usize];
            self.config_msg(&format!("Отображаемый ник: {name} (локально)"));
        } else if let Some(slot) = slot_number(key) {
            match save_slot(host, slot) {
                Ok(()) => self.config_msg(&format!("Сохранён профиль {slot}")),
                Err(error) => self.config_msg(&format!("Ошибка сохранения: {error}")),
            }
        } else if key.starts_with("preset_") {
            apply_preset(host, key);
            self.fr_phase.store(0, Relaxed);
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
            self.config_msg("Профиль применён");
        } else {
            self.config_msg("Строка загружает профиль, кнопка сохраняет");
            return;
        }
        play_ui(host, "minecraft:ui.button.click");
    }

    fn toggle_module(&self, host: &dyn ClientHost, key: &str) {
        if key == "freecam" {
            self.pending.fetch_or(ACT_FREECAM, Relaxed);
        } else if key == "config_info" {
            self.config_msg("Выберите профиль для загрузки или сохранения. Сброс не удаляет профили.");
            play_ui(host, "minecraft:ui.button.click");
        } else if key == "sdk_info" {
            return;
        } else if key.starts_with("preset_") {
            apply_preset(host, key);
            self.fr_phase.store(0, Relaxed);
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
            self.config_msg("Профиль применён");
            play_ui(host, "minecraft:ui.button.click");
        } else if let Some(slot) = slot_number(key) {
            let result = load_slot(host, slot);
            self.fr_phase.store(0, Relaxed);
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
            match result {
                Ok(()) => self.config_msg(&format!("Загружен профиль {slot}")),
                Err(error) => self.config_msg(&format!("Ошибка загрузки: {error}")),
            }
            play_ui(host, "minecraft:ui.button.click");
        } else {
            let next = !on(host, key);
            set_on(host, key, next);
            play_ui(host, "minecraft:ui.button.click");
            if key == "criticals" && !next {
                self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
            }
            if key == "fullrange" && !next {
                self.fr_phase.store(0, Relaxed);
            }
            if key == "mace" && !next {
                self.boost_cd.store(0, Relaxed);
                self.wind_scan.store(0, Relaxed);
                self.mace_phase.store(0, Relaxed);
            }
        }
    }

    fn adjust_selected(&self, host: &dyn ClientHost, dir: f64) {
        let key = self.selected_mod(host).key;
        let ctls = controls(key);
        if ctls.is_empty() {
            return;
        }
        let item = &ctls[self.ctl_sel.load(Relaxed) as usize % ctls.len()];
        match item {
            Ctl::Toggle(key, _) => {
                let next = !on(host, key);
                set_on(host, key, next);
            }
            Ctl::Slider(key, _, min, max, step) => {
                let cur = f64_of(host, key, (min + max) * 0.5);
                let value = visuals::quantize(cur + step * dir, *min, *max, *step);
                set_num(host, key, value, *step);
            }
            Ctl::Choice(key, _, options) => {
                let cur = host.setting_choice(key).unwrap_or(0) as i32;
                let n = options.len() as i32;
                let next = ((cur + dir as i32) % n + n) % n;
                host.set_setting(ID, key, &next.to_string());
            }
            Ctl::Button(label) => {
                if *label == "ЗАГРУЗИТЬ ПРОФИЛЬ" { self.toggle_module(host, key); }
                else { self.run_config_action(host, key); }
            }
            Ctl::Info(_, _) => {}
        }
    }

    /// Track feet rather than camera bob, perspective or crouch height.
    fn track_motion(&self, host: &dyn ClientHost) {
        let Some(player) = host.local_player() else {
            self.fall_ticks.store(0, Relaxed);
            return;
        };
        let Some(position) = player.entity().position(host) else {
            self.fall_ticks.store(0, Relaxed);
            return;
        };
        let y = position[1] as f32;
        let py = f32::from_bits(self.prev_y.load(Relaxed));
        let dy = y - py;
        self.last_dy
            .store(dy.clamp(-4.0, 4.0).to_bits(), Relaxed);
        // The client's own `on_ground` read is not reliable here, so the fall
        // is tracked from the feet delta: descending ticks are a fall.
        if dy < -0.02 && dy > -1.5 {
            self.fall_ticks.fetch_add(1, Relaxed);
        } else if dy >= 0.0 {
            self.fall_ticks.store(0, Relaxed);
        }
        self.prev_y.store(y.to_bits(), Relaxed);
    }

    fn falling(&self) -> bool {
        self.fall_ticks.load(Relaxed) > 0
    }

    fn jump_for_crit(&self, host: &mut dyn ClientHost) {
        let _ = host.set_mapping_down("key.jump", true);
        self.jump_release.store(2, Relaxed);
    }

    /// Particle burst and world-space impact ring when a critical lands.
    fn crit_fx(&self, host: &mut dyn ClientHost, at: [f64; 3]) {
        if !on_mut(host, "critfx") {
            return;
        }
        let now = self.tick_now();
        let count = f64_of(host, "critfx_count", 12.0).clamp(4.0, 24.0) as u32;
        let tau = std::f64::consts::TAU;
        if let Some(key) = PK_CRIT.get() {
            for i in 0..count {
                let f = i as f64;
                let angle = f / count as f64 * tau + (now as f64) * 0.37;
                let spread = 0.12 + ((i * 37 + now * 13) % 100) as f64 * 0.0025;
                let at = [
                    at[0] + angle.cos() * spread,
                    at[1] + 0.05 + ((i * 11 + now * 5) % 40) as f64 * 0.012,
                    at[2] + angle.sin() * spread,
                ];
                let velocity = [
                    angle.cos() * 0.22,
                    0.18 + ((i * 17 + now * 7) % 60) as f64 * 0.006,
                    angle.sin() * 0.22,
                ];
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
        }
        if let Some(key) = PK_ENCHANT.get() {
            for i in 0..4 {
                let angle = (i as f64 / 4.0) * tau;
                let at = [at[0], at[1] + 0.45, at[2]];
                let velocity = [angle.cos() * 0.35, 0.4, angle.sin() * 0.35];
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
        }
        if let Some(key) = PK_SPARK.get() {
            for i in 0..3 {
                let angle = (i as f64 / 3.0) * tau + 0.8;
                let at = [at[0] + angle.cos() * 0.3, at[1] + 0.25, at[2] + angle.sin() * 0.3];
                let velocity = [angle.cos() * 0.5, 0.1, angle.sin() * 0.5];
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
        }
        if let Some(key) = PK_END_ROD.get() {
            let _ = host.add_particle(
                &ParticleOptions::simple(*key),
                [at[0], at[1] + 0.6, at[2]],
                [0.0, 0.25, 0.0],
            );
        }
        if on_mut(host, "critfx_ring") {
            self.fx_tick.store(now, Relaxed);
            self.fx_x.store(at[0].to_bits(), Relaxed);
            self.fx_y.store(at[1].to_bits(), Relaxed);
            self.fx_z.store(at[2].to_bits(), Relaxed);
        }
    }

    /// Swing at `target`; a landing hit is remembered so the kill effect can
    /// fire where the player died once the server reports it.
    fn try_hit(&self, host: &mut dyn ClientHost, target: &Target, crit: bool) -> bool {
        let hit = attack(host, crit);
        if hit {
            self.watch_targets(host, &[target.entity]);
            if let Some(watch) = self.hit_watch.lock().unwrap_or_else(|p| p.into_inner())
                .iter_mut().find(|watch| watch.entity == target.entity) {
                watch.critical = crit;
            }
        }
        hit
    }

    fn watch_targets(&self, host: &dyn ClientHost, targets: &[EntityRef]) {
        let mut watches = self.hit_watch.lock().unwrap_or_else(|p| p.into_inner());
        for &entity in targets.iter().take(8) {
            if entity.id() == LOCAL_ID.load(Relaxed) { continue; }
            let Some(health) = host.living(entity).and_then(|living| living.health(host)) else { continue };
            if health <= 0.0 { continue; }
            let Some(bounds) = entity.bounding_box(host) else { continue };
            let at = Aabb::from_corners(bounds[0], bounds[1]).center();
            if let Some(watch) = watches.iter_mut().find(|watch| watch.entity == entity) {
                watch.at = at;
                if !watch.pending || self.tick_now().wrapping_sub(watch.since) > 12 {
                    watch.health = health;
                    watch.since = self.tick_now();
                }
                watch.pending = true;
                watch.critical = self.falling() && self.combat_charge(host,0.5) >= 0.9;
            } else if watches.len() < 16 {
                watches.push(HitWatch { entity, at, health, since: self.tick_now(), pending: true,
                    critical: self.falling() && self.combat_charge(host,0.5) >= 0.9 });
            }
        }
    }

    fn update_hit_effects(&self, host: &mut dyn ClientHost) {
        let mut watches = {
            let mut stored = self.hit_watch.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *stored)
        };
        watches.retain_mut(|watch| {
            let age = self.tick_now().wrapping_sub(watch.since);
            if age > 80 { return false; }
            // A missing or unloaded entity is not proof of death.
            let Some(health) = host.living(watch.entity).and_then(|living| living.health(host)) else { return false };
            if let Some(bounds) = watch.entity.bounding_box(host) {
                watch.at = Aabb::from_corners(bounds[0], bounds[1]).center();
            }
            if health < watch.health && watch.pending && age <= 12 {
                let mut labels = self.damage_labels.lock().unwrap_or_else(|p| p.into_inner());
                if labels.len() >= 32 { labels.remove(0); }
                labels.push(DamageLabel { at: [watch.at[0], watch.at[1] + 1.1, watch.at[2]],
                    since: self.tick_now(), hearts: (watch.health - health) / 2.0, critical: watch.critical });
                self.hit_flash.store(5, Relaxed);
                if on(host, "particles") { self.custom_particles(host, watch.at); }
                watch.pending = false;
            }
            watch.health = health;
            if health <= 0.0 {
                if on(host, "killeffect") { self.kill_fx(host, watch.at); }
                return false;
            }
            true
        });
        *self.hit_watch.lock().unwrap_or_else(|p| p.into_inner()) = watches;
    }

    fn custom_particles(&self, host: &mut dyn ClientHost, at: [f64; 3]) {
        let style = host.setting_choice("particle_style").unwrap_or(0);
        let provider = match style { 1 => PK_ENCHANT.get(), 2 => PK_DUST.get(), _ => PK_CRIT.get() };
        let Some(key) = provider else { return };
        let count = (6.0 * f64_of(host, "particle_mult", 2.0).clamp(1.0, 5.0)) as u32;
        let count = if on(host, "fpsboost") { count.min(12) } else { count };
        let color = acc(host);
        let options = if style == 2 {
            let rgb = [((color >> 16) & 255) as f32 / 255.0, ((color >> 8) & 255) as f32 / 255.0, (color & 255) as f32 / 255.0];
            ParticleOptions::dust(*key, rgb, f64_of(host, "particle_scale", 0.8).clamp(0.2, 2.0) as f32)
        } else { ParticleOptions::simple(*key) };
        for i in 0..count {
            let angle = i as f64 / count as f64 * std::f64::consts::TAU + self.tick_now() as f64 * 0.17;
            let position = [at[0] + angle.cos() * 0.3, at[1] + (i % 4) as f64 * 0.12, at[2] + angle.sin() * 0.3];
            let _ = host.add_particle(&options, position, [angle.cos() * 0.2, 0.15, angle.sin() * 0.2]);
        }
    }

    fn update_freelook(&self, host: &dyn ClientHost) {
        let held = on(host, "freelook") && host.is_down(ID, HOLD_FREELOOK)
            && host.playing() && host.observed_screen_id().is_none() && !fc::active();
        if held && perspective::view().is_none() {
            if let Some(player) = host.local_player() {
                let angles = player.entity().rotation(host).unwrap_or([0.0, 0.0]);
                let previous = VIEWS.iter().position(|view| *view == host.camera_type()).unwrap_or(0) as u8;
                perspective::start(angles[0], angles[1], previous);
                host.set_camera_type(CameraType::ThirdPersonBack);
            }
        } else if !held {
            if let Some(previous) = perspective::stop() {
                host.set_camera_type(VIEWS[usize::from(previous).min(2)]);
            }
        }
    }

    /// Kill effect: a firework-like burst of spark, flame and end-rod particles.
    fn kill_fx(&self, host: &mut dyn ClientHost, at: [f64; 3]) {
        let now = self.tick_now();
        if host.setting_choice("killeffect_style").unwrap_or(0) == 1 {
            let accent = acc(host) & 0x00ff_ffff;
            let request = FireworksRequest {
                at: [at[0], at[1] + 0.9, at[2]],
                velocity: [0.0, 0.06, 0.0],
                explosions: vec![
                    FireworkExplosion {
                        shape: FireworkShape::Star,
                        colors: vec![accent],
                        fade_colors: vec![0xff_ffff],
                        trail: true,
                        twinkle: true,
                    },
                    FireworkExplosion {
                        shape: FireworkShape::Burst,
                        colors: vec![accent],
                        fade_colors: Vec::new(),
                        trail: false,
                        twinkle: true,
                    },
                ],
                audible: true,
            };
            let _ = host.create_fireworks(&request);
            return;
        }
        let tau = std::f64::consts::TAU;
        for i in 0..18 {
            let angle = i as f64 / 18.0 * tau;
            let up = 0.10 + ((i * 13 + now * 3) % 30) as f64 * 0.012;
            let at = [at[0] + angle.cos() * 0.35, at[1] + 0.6, at[2] + angle.sin() * 0.35];
            let velocity = [angle.cos() * 1.2, up + 0.5, angle.sin() * 1.2];
            if let Some(key) = PK_SPARK.get() {
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
            if let Some(key) = PK_END_ROD.get() {
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
        }
        for i in 0..8 {
            let angle = i as f64 / 8.0 * tau + 0.4;
            if let Some(key) = PK_CRIT.get() {
                let _ = host.add_particle(
                    &ParticleOptions::simple(*key),
                    [at[0], at[1] + 0.4, at[2]],
                    [angle.cos() * 0.8, 0.9, angle.sin() * 0.8],
                );
            }
        }
    }

    fn build_tick(&self, host: &mut dyn ClientHost) {
        use mod_api::HostBlockStates;
        let house = on(host, "housebuilder");
        let bridge = on(host, "scaffold") && !house;
        let mut state = self.building.lock().unwrap_or_else(|p| p.into_inner());
        if !host.playing() || (!house && !bridge) {
            *state = building::BuildState::default();
            return;
        }
        if !house { state.anchor = None; state.plan.clear(); }
        if Self::menu_open(host) || host.observed_screen_id().is_some()
            || fc::active() || perspective::view().is_some() { return; }
        let Some(player) = host.local_player() else { return };
        let entity = player.entity();
        let (Some(feet), Some(eye), Some(level), Some(rotation)) =
            (entity.position(host), entity.eye_position(host), entity.level(host), entity.rotation(host))
        else { return };
        let now = self.tick_now();
        let replaceable = |host: &dyn ClientHost, pos: [i32; 3]| level.block_state(host, pos)
            .and_then(|s| host.block_states().replaceable(s)).unwrap_or(false);
        state.pending.retain(|(pos, tick)| replaceable(host, *pos) && now.wrapping_sub(*tick) < 20);
        if house && state.anchor.is_none() {
            let anchor = feet.map(|n| n.floor() as i32);
            state.plan = building::house(anchor, building::direction(rotation[0]));
            state.anchor = Some(anchor);
            let _ = host.chat_line(Text::literal("Постройка дома: возьмите блоки. Строится дом 5×5; выключите функцию для остановки."));
        }
        if house {
            state.plan.retain(|pos| replaceable(host, *pos));
            if state.plan.is_empty() {
                set_on(host, "housebuilder", false);
                *state = building::BuildState::default();
                let _ = host.chat_line(Text::literal("Постройка дома завершена."));
                return;
            }
        }
        if now.wrapping_sub(state.next_tick) >= u32::MAX / 2 { return; }
        let Some(stack) = host.living(entity).and_then(|living| living.hand_item(host, Hand::Main)) else { return };
        if stack.count() == 0 || host.item_block(stack.item()).is_none() { return; }
        if house {
            for target in state.plan.clone() {
                if !replaceable(host, target) || state.pending.iter().any(|(pos, _)| *pos == target) { continue; }
                // Never place in the player's body, including after an external push.
                if (target[0] as f64) < feet[0] + 0.3 && (target[0] as f64 + 1.0) > feet[0] - 0.3
                    && (target[2] as f64) < feet[2] + 0.3 && (target[2] as f64 + 1.0) > feet[2] - 0.3
                    && (target[1] as f64) < feet[1] + 1.8 && (target[1] as f64 + 1.0) > feet[1] + 0.01 { continue; }
                for (support, face, cursor) in building::neighbors(target) {
                    if host.block_collision(support).is_empty() { continue; }
                    let hit = std::array::from_fn(|i| support[i] as f64 + cursor[i] as f64);
                    if logic::distance(eye, hit) > 4.4 { continue; }
                    let packet = mod_api::ServerboundPlayPacket::new(
                        mod_api::Identifier::parse("minecraft:use_item_on").expect("packet identifier"),
                        building::use_on(support, face, cursor));
                    if host.send_packet(packet).is_ok() {
                        state.pending.push((target, now));
                        let rate = f64_of(host, "build_rate", 20.0).clamp(1.0, 20.0);
                        state.next_tick = now.wrapping_add((20.0 / rate).ceil() as u32);
                    }
                    return;
                }
            }
            return;
        }
        // Scaffold V2 is the legitimate packet mode: it turns the view smoothly
        // onto the support face and clicks at a jittered CPS pace, swinging
        // first so the placement looks like one hand action to the server.
        if Mod::scaffold_legit(host) {
            self.scaffold_v2(host, &mut state, feet, eye, rotation, now, &replaceable);
            return;
        }
        let look = logic::look_vector(rotation[0], 0.0);
        let targets: Vec<[i32; 3]> = [0.0, 0.8, 1.3].iter().map(|offset| [
            (feet[0] + look[0] * offset).floor() as i32,
            (feet[1] - 0.05).floor() as i32,
            (feet[2] + look[2] * offset).floor() as i32,
        ]).collect();
        for target in targets {
            if !replaceable(host, target) || state.pending.iter().any(|(pos, _)| *pos == target) { continue; }
            // Never place in the player's body, including after an external push.
            if (target[0] as f64) < feet[0] + 0.3 && (target[0] as f64 + 1.0) > feet[0] - 0.3
                && (target[2] as f64) < feet[2] + 0.3 && (target[2] as f64 + 1.0) > feet[2] - 0.3
                && (target[1] as f64) < feet[1] + 1.8 && (target[1] as f64 + 1.0) > feet[1] + 0.01 { continue; }
            for (support, face, cursor) in building::neighbors(target) {
                if host.block_collision(support).is_empty() { continue; }
                let hit = std::array::from_fn(|i| support[i] as f64 + cursor[i] as f64);
                if logic::distance(eye, hit) > 4.4 { continue; }
                let packet = mod_api::ServerboundPlayPacket::new(
                    mod_api::Identifier::parse("minecraft:use_item_on").expect("packet identifier"),
                    building::use_on(support, face, cursor));
                if host.send_packet(packet).is_ok() {
                    state.pending.push((target, now));
                    let rate = f64_of(host, "build_rate", 20.0).clamp(1.0, 20.0);
                    state.next_tick = now.wrapping_add((20.0 / rate).ceil() as u32);
                }
                return;
            }
        }
    }

    /// Version 2 of the bridge builder: packet placements, a smoothed aim
    /// (never more than 35 degrees a tick), aim drift, and clicks paced by CPS
    /// with human jitter. It only clicks once the view really points at the
    /// support face, so the server's own ray check agrees with the packet.
    fn scaffold_legit(host: &dyn ClientHost) -> bool {
        host.setting_choice("scaffold_ver").unwrap_or(1) >= 1
    }

    fn scaffold_v2(
        &self,
        host: &mut dyn ClientHost,
        state: &mut building::BuildState,
        feet: [f64; 3],
        eye: [f64; 3],
        rotation: [f32; 2],
        now: u32,
        replaceable: &dyn Fn(&dyn ClientHost, [i32; 3]) -> bool,
    ) {
        let look = logic::look_vector(rotation[0], 0.0);
        // Rising feet mean a jump: the block below the feet is free space then,
        // so one click there turns the jump into a one-block tower step.
        let rising = state.last_feet.is_some_and(|prev| feet[1] - prev[1] > 0.05);
        let step = state.last_feet.map(|prev| [feet[0] - prev[0], feet[2] - prev[2]]);
        let walking = step.is_some_and(|step| step[0].hypot(step[1]) > 0.05);
        // Legit bridging keeps a stable travel direction while the camera turns
        // around to look back down the path. Blend new movement in slowly so a
        // little strafing or a collision slide cannot curve the bridge.
        if let Some(step) = step.filter(|step| step[0].hypot(step[1]) > 0.05) {
            let len = step[0].hypot(step[1]).max(1e-4);
            let dir = [step[0] / len, step[1] / len];
            state.bridge_dir = Some(match state.bridge_dir {
                Some(prev) => {
                    let mixed = [prev[0] * 0.85 + dir[0] * 0.15, prev[1] * 0.85 + dir[1] * 0.15];
                    let len = mixed[0].hypot(mixed[1]).max(1e-4);
                    // A deliberate turn is followed immediately; only small
                    // sideways corrections get smoothed.
                    if (prev[0] * dir[0] + prev[1] * dir[1]) < -0.25 {
                        dir
                    } else {
                        [mixed[0] / len, mixed[1] / len]
                    }
                }
                None => dir,
            });
        }
        state.last_feet = Some(feet);
        // A block right under the feet means standing; otherwise the player is
        // mid-jump or over an edge, and only the space below counts.
        let airborne = host.block_collision([
            feet[0].floor() as i32,
            (feet[1] - 0.08).floor() as i32,
            feet[2].floor() as i32,
        ]).is_empty();
        let mut candidates: Vec<[i32; 3]> = Vec::new();
        if rising {
            candidates.push([
                feet[0].floor() as i32,
                feet[1].floor() as i32 - 1,
                feet[2].floor() as i32,
            ]);
        }
        // Forward offsets are for a bridge: on the ground and actually walking.
        // A jump or a standstill only ever fills the block below the feet, so a
        // tower stays one wide instead of spilling down the side.
        let travel = state.bridge_dir.unwrap_or([look[0], look[2]]);
        let forward = !airborne && walking && holding_placeable(host);
        // Keep the back-turned stance for a moment after the last block so a
        // short pause does not snap the camera forward and back again.
        let back_view = !airborne
            && !rising
            && (forward || now < state.legit_until)
            && holding_placeable(host);
        let offsets: &[f64] = if forward { &[0.0, 0.45, 0.9] } else { &[0.0] };
        for offsets in offsets.iter().copied() {
            candidates.push([
                (feet[0] + travel[0] * offsets).floor() as i32,
                (feet[1] - 0.05).floor() as i32,
                (feet[2] + travel[1] * offsets).floor() as i32,
            ]);
        }
        let mut chosen = None;
        for target in candidates {
            if !replaceable(host, target) || state.pending.iter().any(|(pos, _)| *pos == target) { continue; }
            if (target[0] as f64) < feet[0] + 0.3 && (target[0] as f64 + 1.0) > feet[0] - 0.3
                && (target[2] as f64) < feet[2] + 0.3 && (target[2] as f64 + 1.0) > feet[2] - 0.3
                && (target[1] as f64) < feet[1] + 1.8 && (target[1] as f64 + 1.0) > feet[1] + 0.01 { continue; }
            for (support, face, cursor) in building::neighbors(target) {
                if host.block_collision(support).is_empty() { continue; }
                let hit = std::array::from_fn(|i| support[i] as f64 + cursor[i] as f64);
                if logic::distance(eye, hit) > 4.4 { continue; }
                chosen = Some((target, support, face, cursor, hit));
                break;
            }
            if chosen.is_some() { break; }
        }
        let Some((target, support, face, cursor, hit)) = chosen else {
            // Rising with no free block yet: look down ahead of time so the
            // view is already on the tower spot when the jump opens it.
            if rising {
                let pitch = logic::step_pitch(rotation[1], 80.0, 25.0);
                let _ = host.set_local_rotation(rotation[0], pitch);
            }
            return;
        };
        // Aim drift is regenerated every few ticks: the crosshair wanders a
        // little around the face instead of locking onto it exactly.
        let noise_amt = f64_of(host, "scaffold_noise", 1.5).clamp(0.0, 6.0) as f32;
        if now.wrapping_sub(state.noise_tick) >= 3 {
            state.noise_tick = now;
            state.noise = [
                (scaffold_random(now, state) * 2.0 - 1.0) * noise_amt,
                (scaffold_random(now, state) * 2.0 - 1.0) * noise_amt * 0.6,
            ];
        }
        // Legit mode turns the body around while bridging: the camera looks
        // back over the blocks already placed, so the player's back faces the
        // void, and the new block still goes down in the travel direction.
        // The view stops at a human ~50 degrees down instead of 90.
        let want = if back_view {
            let back = [
                feet[0] - travel[0] * 1.15,
                feet[1] + 0.45,
                feet[2] - travel[1] * 1.15,
            ];
            (
                logic::wrap_degrees(logic::yaw_to(eye, back) + state.noise[0] * 0.5),
                (logic::pitch_to(eye, back) + state.noise[1]).clamp(-90.0, 90.0),
            )
        } else {
            (
                logic::wrap_degrees(logic::yaw_to(eye, hit) + state.noise[0] * 0.5),
                (logic::pitch_to(eye, hit) + state.noise[1]).clamp(-90.0, 90.0),
            )
        };
        let yaw = logic::step_yaw(rotation[0], want.0, 35.0);
        let pitch = logic::step_pitch(rotation[1], want.1, 25.0);
        let _ = host.set_local_rotation(yaw, pitch);
        // The back-turned view is decorative: placements keep flowing while it
        // turns, so the player never outruns the blocks. Tower aiming still
        // waits until the crosshair is really on the support face.
        if !back_view && logic::angle_between((yaw, pitch), want) > 6.0 { return; }
        if now.wrapping_sub(state.next_click) >= u32::MAX / 2 { return; }
        let cps = f64_of(host, "scaffold_cps", 14.0).clamp(1.0, 20.0);
        let mut wait = (20.0 / cps * (0.85 + 0.3 * f64::from(scaffold_random(now, state)))).round().max(1.0);
        // One tick of hesitation now and then keeps the click train irregular.
        if scaffold_random(now, state) < 0.08 { wait += 1.0; }
        state.next_click = now.wrapping_add(wait as u32);
        let swing = mod_api::ServerboundPlayPacket::new(
            mod_api::Identifier::parse("minecraft:swing").expect("packet identifier"),
            vec![0]);
        let _ = host.send_packet(swing);
        let packet = mod_api::ServerboundPlayPacket::new(
            mod_api::Identifier::parse("minecraft:use_item_on").expect("packet identifier"),
            building::use_on(support, face, cursor));
        if host.send_packet(packet).is_ok() {
            state.pending.push((target, now));
            if back_view {
                state.legit_until = now.wrapping_add(14);
            }
        }
    }

    /// Wind-charge inventory search. One tick switches the hotbar toward a
    /// charge, and once the charge is in hand the next call fires it straight
    /// down, hops, and puts the weapon slot back. Returns true only on the tick
    /// the charge actually went off.
    fn wind_use(&self, host: &mut dyn ClientHost) -> bool {
        let Some(player) = host.local_player() else { return false };
        let Some(sel) = mod_api::backend_of(&*host)
            .and_then(|backend| backend.player_selected_slot(player))
        else {
            return false;
        };
        let sel = sel as i32;
        if has_wind_charge(host) {
            let Some(camera) = host.camera() else { return false };
            let (yaw, pitch) = (camera.yaw, camera.pitch);
            let _ = host.set_local_rotation(yaw, 88.0);
            let fired = host.click_mapping("key.use").is_ok();
            let _ = host.set_local_rotation(yaw, pitch);
            if fired {
                self.boost_cd.store(self.tick_now() + 12, Relaxed);
                self.wind_fx(host, camera.position);
                self.wind_slot.store(sel, Relaxed);
                self.wind_scan.store(0, Relaxed);
                let back = self.weapon_slot.load(Relaxed);
                if back >= 0 && back != sel {
                    let _ = host.select_hotbar_slot(back as u8);
                }
                return true;
            }
            return false;
        }
        let known = self.wind_slot.load(Relaxed);
        if known >= 0 && known != sel {
            self.weapon_slot.store(sel, Relaxed);
            let _ = host.select_hotbar_slot(known as u8);
            return false;
        }
        // No remembered slot (or it ran out): sweep the hotbar one slot a tick
        // from the slot the sweep started on.
        let mut base = self.weapon_slot.load(Relaxed);
        if base < 0 || self.wind_scan.load(Relaxed) == 0 {
            base = sel;
            self.weapon_slot.store(base, Relaxed);
        }
        let mut step = self.wind_scan.load(Relaxed);
        step += 1;
        if step > 8 {
            self.wind_scan.store(0, Relaxed);
            self.wind_slot.store(-1, Relaxed);
            // No charge found in the hotbar: wait before sweeping again.
            self.boost_cd.store(self.tick_now() + 40, Relaxed);
            if base != sel {
                let _ = host.select_hotbar_slot(base as u8);
            }
            return false;
        }
        self.wind_scan.store(step, Relaxed);
        let candidate = ((base + step as i32) % 9) as u8;
        let _ = host.select_hotbar_slot(candidate);
        false
    }

    /// Mace mode: first take a wind charge under the feet (look straight down,
    /// right click), then while airborne aim at the enemy and slam it with the
    /// mace on the way down.
    fn mace_combat(&self, host: &mut dyn ClientHost) {
        let now = self.tick_now();
        let range = f64_of(host, "mace_range", 16.0).clamp(4.0, 24.0);
        let Some(target) = find_target(host, range, false) else {
            self.mace_phase.store(0, Relaxed);
            return;
        };
        let Some(camera) = host.camera() else { return };
        let eye = camera.position;
        let hit_reach = if on_mut(host, "reach_on") {
            f64_of(host, "reach", 4.0).clamp(3.0, 8.0)
        } else {
            3.2
        };
        let cps = f64_of(host, "mace_cps", 14.0).clamp(1.0, 20.0);
        let interval = (((20.0 / cps).round() as u32).max(1)).max(3);
        let ready = self.combat_charge(host,0.5) >= 1.0;
        let falling = self.falling();
        let phase = self.mace_phase.load(Relaxed);
        let since = now.saturating_sub(self.mace_tick.load(Relaxed));

        // Phase 0: the wind charge goes straight down under the player. No aim
        // at the enemy yet, so the burst really propels us up from our feet.
        if phase == 0 {
            if now < self.boost_cd.load(Relaxed) {
                // No charge this sweep: a plain jump still sets up a smash when
                // the enemy is already close.
                if !falling
                    && ready
                    && target.dist <= hit_reach
                    && self.jump_release.load(Relaxed) == 0
                {
                    self.jump_for_crit(host);
                    self.mace_phase.store(1, Relaxed);
                    self.mace_tick.store(now, Relaxed);
                }
                return;
            }
            if self.wind_use(host) {
                self.mace_phase.store(1, Relaxed);
                self.mace_tick.store(now, Relaxed);
            }
            return;
        }

        // Phase 1: airborne. Aim only now, then hit while falling in reach.
        let aim = (
            logic::yaw_to(eye, target.center),
            logic::pitch_to(eye, target.center),
        );
        let _ = host.set_local_rotation(
            logic::step_yaw(camera.yaw, aim.0, 75.0),
            logic::step_pitch(camera.pitch, aim.1, 75.0),
        );
        if falling && ready && target.dist <= hit_reach && now - self.last_attack.load(Relaxed) >= interval {
            if self.try_hit(host, &target, true) {
                self.last_attack.store(now, Relaxed);
                self.hit_flash.store(5, Relaxed);
                self.crit_fx(host, target.center);
                self.mace_phase.store(0, Relaxed);
                self.mace_tick.store(now, Relaxed);
            }
            return;
        }
        // Landed without a hit, or too long in the air: prepare another burst.
        if !falling && since > 3 {
            self.mace_phase.store(0, Relaxed);
        }
        if since > 60 {
            self.mace_phase.store(0, Relaxed);
        }
    }

    /// Fake server-crash spam: rainbow coloured lines in local chat, plus a
    /// rare real server message so others see it too. The local lines are pure
    /// client-side, so Aternos cannot rate-limit or mute them.
    fn chat_spam(&self, host: &mut dyn ClientHost) {
        if !host.playing() || host.observed_screen_id().is_some() || self.menu.load(Relaxed) {
            return;
        }
        let now = self.tick_now();
        if now < self.chat_tick.load(Relaxed) {
            return;
        }
        let rate = f64_of(host, "chat_rate", 4.0).clamp(1.0, 10.0);
        let interval = ((20.0 / rate).round() as u32).max(2);
        self.chat_tick.store(now + interval, Relaxed);
        let seq = (now / interval) % 6;
        let text = match seq {
            1 => "ВНИМАНИЕ! СЕРВЕР ПЕРЕГРУЖЕН, ОЖИДАЙТЕ ПЕРЕЗАПУСК...",
            2 => "ПЕРЕЗАПУСК СЕРВЕРА ЧЕРЕЗ 3...",
            3 => "ПЕРЕЗАПУСК СЕРВЕРА ЧЕРЕЗ 2...",
            4 => "ПЕРЕЗАПУСК СЕРВЕРА ЧЕРЕЗ 1...",
            _ => "СЕРВЕР КРАШНУТ 3 2 1",
        };
        let _ = host.chat_line(rainbow_line(text, now));
        // A real server line every fifth cycle: Aternos sees a normal message
        // every few seconds, which is under its chat flood threshold.
        if seq == 0 {
            let _ = host.send_chat("СЕРВЕР КРАШНУТ 3 2 1");
        }
    }

    /// Wind burst visual at the feet when a leap starts.
    fn wind_fx(&self, host: &mut dyn ClientHost, eye: [f64; 3]) {
        let feet = [eye[0], eye[1] - 1.55, eye[2]];
        if let Some(key) = PK_SPARK.get() {
            for i in 0..18 {
                let angle = i as f64 / 18.0 * std::f64::consts::TAU;
                let at = [
                    feet[0] + angle.cos() * 0.25,
                    feet[1] + 0.05,
                    feet[2] + angle.sin() * 0.25,
                ];
                let velocity = [angle.cos() * 0.35, 0.55, angle.sin() * 0.35];
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
        }
        if let Some(key) = PK_END_ROD.get() {
            for i in 0..8 {
                let angle = i as f64 / 8.0 * std::f64::consts::TAU + 0.4;
                let at = [feet[0], feet[1] + 0.1, feet[2]];
                let velocity = [angle.cos() * 0.2, 0.75, angle.sin() * 0.2];
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, velocity);
            }
        }
    }

    /// Full Range: rush the enemy from far away, blast upward on a wind-chargelike
    /// leap (using wind charges from inventory if available), then dive back down
    /// and land criticals until it dies. Movement itself is driven in
    /// `movement_input` from the same phase.
    fn fullrange_combat(&self, host: &mut dyn ClientHost) {
        let now = self.tick_now();
        let range = f64_of(host, "fr_range", 32.0).clamp(8.0, 64.0);
        let Some(target) = find_target(host, range, false) else {
            self.fr_phase.store(0, Relaxed);
            return;
        };
        let Some(camera) = host.camera() else { return };
        let eye = camera.position;
        // Snap the view onto the target so movement runs straight at it.
        let aim = (
            logic::yaw_to(eye, target.center),
            logic::pitch_to(eye, target.center),
        );
        let _ = host.set_local_rotation(
            logic::step_yaw(camera.yaw, aim.0, 90.0),
            logic::step_pitch(camera.pitch, aim.1, 90.0),
        );
        let dx = target.center[0] - eye[0];
        let dz = target.center[2] - eye[2];
        let hd = (dx * dx + dz * dz).sqrt();
        let height = f64_of(host, "fr_height", 4.0).clamp(2.0, 8.0);
        let cps = 14.0_f64;
        let crit_interval = (((20.0 / cps).round() as u32).max(1)).max(3);
        let ready = self.combat_charge(host,0.5) >= 1.0;
        let phase = self.fr_phase.load(Relaxed);
        let since = now.saturating_sub(self.fr_tick.load(Relaxed));
        let hit_reach = if on_mut(host, "reach_on") {
            f64_of(host, "reach", 4.0).clamp(3.0, 8.0)
        } else {
            4.5
        };
        let cooldown_done = now >= self.boost_cd.load(Relaxed);
        let falling = self.falling();
        match phase {
            // Wind rise: the charge went off, wait for the arc to clear.
            1 => {
                if eye[1] >= target.center[1] + height || since > 30 {
                    self.fr_phase.store(2, Relaxed);
                    self.fr_tick.store(now, Relaxed);
                }
            }
            // Dive: fall onto the enemy and crit on cooldown, then re-launch.
            2 => {
                if hd > 7.0 || since > 45 {
                    self.fr_phase.store(0, Relaxed);
                    self.fr_tick.store(now, Relaxed);
                } else if falling
                    && ready
                    && target.dist <= hit_reach
                    && now - self.last_attack.load(Relaxed) >= crit_interval
                {
                    if self.try_hit(host, &target, true) {
                        self.last_attack.store(now, Relaxed);
                        self.hit_flash.store(5, Relaxed);
                        self.crit_fx(host, target.center);
                        self.fr_phase.store(0, Relaxed);
                        self.fr_tick.store(now, Relaxed);
                    }
                }
            }
            // Approach: close in, hit what is already in reach, and blast up on
            // a wind charge from the inventory once the enemy is near.
            _ => {
                if ready
                    && falling
                    && target.dist <= hit_reach
                    && now - self.last_attack.load(Relaxed) >= crit_interval
                {
                    if self.try_hit(host, &target, true) {
                        self.last_attack.store(now, Relaxed);
                        self.hit_flash.store(5, Relaxed);
                        self.crit_fx(host, target.center);
                    }
                } else if ready && hd <= 5.0 && cooldown_done && self.wind_use(host) {
                    self.fr_phase.store(1, Relaxed);
                    self.fr_tick.store(now, Relaxed);
                }
            }
        }
    }

}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_FREECAM, "key.keyboard.u").label("key.chapez.freecam"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_KILLAURA, "key.keyboard.k").label("key.chapez.killaura"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_ESP, "key.keyboard.x").label("key.chapez.esp"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_AUTOSPRINT, "key.keyboard.i")
                .label("key.chapez.autosprint"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_CRITICALS, "key.keyboard.c").label("key.chapez.criticals"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_HVH, "key.keyboard.h").label("key.chapez.hvh"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_MENU, "key.keyboard.left.alt").label("key.chapez.menu"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_FLY, "key.keyboard.g").label("key.chapez.fly"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_SPEED, "key.keyboard.v").label("key.chapez.speed"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_ESP3D, "key.keyboard.b").label("key.chapez.esp3d"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_SWORD, "key.keyboard.n").label("key.chapez.sword"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_VISUAL, "key.keyboard.m").label("key.chapez.visualfx"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_SCAFFOLD, "key.keyboard.r").label("key.chapez.scaffold"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_FULLRANGE, "key.keyboard.f").label("key.chapez.fullrange"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_MACE, "key.keyboard.y").label("key.chapez.mace"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_REACH, "key.keyboard.l").label("key.chapez.reach"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_CHAT, "key.keyboard.o").label("key.chapez.chatspam"),
        );
        r.register_key_mapping(
            KeyRegistration::new(TOGGLE_ZOOM, "key.keyboard.z").label("key.chapez.zoom"),
        );
        r.register_key_mapping(
            KeyRegistration::new(HOLD_FREELOOK, "key.keyboard.f6").label("key.chapez.freelook"),
        );

        // Particle providers, resolved once when content loads.
        PK_CRIT.get_or_init(|| r.particle_key("minecraft:crit"));
        PK_ENCHANT.get_or_init(|| r.particle_key("minecraft:enchanted_hit"));
        PK_SWEEP.get_or_init(|| r.particle_key("minecraft:sweep_attack"));
        PK_SPARK.get_or_init(|| r.particle_key("minecraft:electric_spark"));
        PK_END_ROD.get_or_init(|| r.particle_key("minecraft:end_rod"));
        PK_DUST.get_or_init(|| r.particle_key("minecraft:dust"));
        WIND_ITEM.get_or_init(|| r.item_key("minecraft:wind_charge"));
        SWORD_ITEMS.get_or_init(|| ["wooden", "stone", "iron", "golden", "diamond", "netherite"]
            .iter().map(|material| r.item_key(&format!("minecraft:{material}_sword"))).collect());

        // Make air (and a few passable states) a ladder for our own player.
        for id in [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:short_grass",
            "minecraft:tall_grass",
            "minecraft:fern",
            "minecraft:large_fern",
            "minecraft:dead_bush",
            "minecraft:snow",
            "minecraft:water",
        ] {
            let block = r.block_key(id);
            r.block_part(block, Climbable);
        }
        // Passable blocks from every family behave like vines too, so grass,
        // flowers, snow, rails and the like all climb.
        for tag in [
            "minecraft:replaceable",
            "minecraft:flowers",
            "minecraft:crops",
            "minecraft:rails",
            "minecraft:fire",
            "minecraft:sculk_replaceable",
            "minecraft:leaves",
            "minecraft:mineable/pickaxe",
            "minecraft:mineable/axe",
            "minecraft:mineable/shovel",
            "minecraft:mineable/hoe",
            "minecraft:sword_efficient",
        ] {
            r.block_part_tag(tag, Climbable);
        }

        let specs = [
            SettingSpec::toggle("autototem", "Автототем", false),
            SettingSpec::toggle("ka_animals", "Килаура: животные", true),
            SettingSpec::toggle("pearlchase", "Перл за целью", false),
            SettingSpec::toggle("arrowdirection", "Направление стрел", false),
            SettingSpec::toggle("customsky", "Космическое небо", false),
            SettingSpec::toggle("killaura", "Килаура", false),
            SettingSpec::toggle("automine", "Автодобыча алмазов", false),
            SettingSpec::toggle("hvh", "ХвХ: орбита", false),




            SettingSpec::toggle("criticals", "Крит V1", false),

            SettingSpec::toggle("fullrange", "Дальний рывок", false),
            SettingSpec::toggle("mace", "Булава", false),
            SettingSpec::toggle("reach_on", "Дальность удара", false),
            SettingSpec::toggle("chatspam", "Сообщения в чат", false),
            SettingSpec::toggle("sprint", "Автобег", false),
            SettingSpec::toggle("spider", "Паук", false),
            SettingSpec::toggle("safewalk", "Защита от падения", false),
            SettingSpec::toggle("scaffold", "Автомост", false),
            SettingSpec::toggle("bridge_walk", "Автоходьба по мосту", true),
            SettingSpec::toggle("housebuilder", "Постройка дома", false),
            SettingSpec::range("build_rate", "Блоков в секунду", 1.0, 20.0, 1.0, 20.0),
            SettingSpec::choice("scaffold_ver", "Версия автомоста", ["V1: ПРОСТОЙ", "V2: ЛЕГИТ"], 1),
            SettingSpec::range("scaffold_cps", "Кликов в секунду автомоста", 1.0, 20.0, 1.0, 14.0),
            SettingSpec::range("scaffold_noise", "Разброс прицела автомоста, °", 0.0, 6.0, 0.5, 1.5),
            SettingSpec::toggle("fly", "Полёт", false),
            SettingSpec::toggle("fly_air", "Управление полётом", true),
            SettingSpec::toggle("speedhack", "Ускорение", false),
            SettingSpec::toggle("esp", "Подсветка игроков", false),
            SettingSpec::toggle("esp3d", "Объёмные рамки", false),
            SettingSpec::toggle("tracers", "Линии к игрокам", false),
            SettingSpec::toggle("targethud", "Информация о цели", false),
            SettingSpec::toggle("targethud_hearts", "Цель: сердца", true),
            SettingSpec::toggle("autotool", "Автовыбор инструмента", false),
            SettingSpec::toggle("waypoints", "Вейпоинты", true),
            SettingSpec::toggle("hitsound", "Звук удара", true),
            SettingSpec::toggle("watermark", "Логотип", true),
            SettingSpec::toggle("hud", "Информация", true),
            SettingSpec::toggle("esp_box", "Рамки игроков", true),
            SettingSpec::toggle("esp_hp", "Здоровье игроков", true),
            SettingSpec::toggle("esp_name", "Имена игроков", true),
            SettingSpec::toggle("esp3d_fill", "Заливка объёмных рамок", true),
            SettingSpec::toggle("esp3d_hp", "Полоса здоровья", true),
            SettingSpec::toggle("sword", "Модель меча", true),
            SettingSpec::toggle("critfx", "Эффекты крита", true),
            SettingSpec::toggle("critfx_ring", "Кольцо крита", true),
            SettingSpec::toggle("visualfx", "Эффекты боя", true),
            SettingSpec::toggle("visualfx_marker", "Метка попадания", true),
            SettingSpec::toggle("visualfx_ring", "Кольцо цели", true),
            SettingSpec::toggle("noclip", "Сквозь стены", true),
            SettingSpec::toggle("fpsboost", "Оптимизация", false),
            SettingSpec::toggle("zoom", "Приближение", true),
            SettingSpec::toggle("staticfov", "Постоянный угол обзора", false),
            SettingSpec::toggle("clearfog", "Без тумана", false),
            SettingSpec::toggle("xhair", "Настройка прицела", false),
            SettingSpec::toggle("blockoverlay", "Выделение блока", false),
            SettingSpec::toggle("trails", "Следы", false),
            SettingSpec::toggle("keystrokes", "Нажатия клавиш", false),
            SettingSpec::toggle("cps", "Счётчик кликов", false),
            SettingSpec::toggle("potionhud", "Эффекты зелий", false),
            SettingSpec::toggle("killeffect", "Эффекты убийства", false),
            SettingSpec::choice("killeffect_style", "Стиль убийства", ["ИСКРЫ", "ФЕЙЕРВЕРК"], 0),
            SettingSpec::toggle("glow", "Светящиеся контуры", false),
            SettingSpec::toggle("lowfire", "Низкий огонь", false),
            SettingSpec::toggle("clearwater", "Прозрачная вода", false),
            SettingSpec::toggle("armorhud", "Снаряжение", false),
            SettingSpec::toggle("chestfinder", "Поиск сундуков", false),
            SettingSpec::range("chest_radius", "Радиус сундуков", 16.0, 1000.0, 1.0, 1000.0),
            SettingSpec::toggle("cosmetics", "Плащ и крылья", false),
            SettingSpec::choice("cosmetic_style", "Стиль косметики", ["ПЛАЩ", "КРЫЛЬЯ", "НИМБ"], 0),
            SettingSpec::choice("trail_style", "Стиль следа", ["ТОЧКИ", "ЛИНИЯ"], 0),
            SettingSpec::range("speed", "Скорость камеры", fc::MIN_SPEED, fc::MAX_SPEED, fc::SPEED_STEP, fc::DEFAULT_SPEED),
            SettingSpec::range("ka_range", "Дальность килауры", 2.5, 6.0, 0.1, 3.0),
            SettingSpec::range("ka_speed", "Скорость наведения", 1.0, 100.0, 1.0, 40.0),
            SettingSpec::choice("ka_version", "Версия килауры", ["V2: КРИТ", "V3: ОБХОД", "V5: BEDWARS"], 0),
            SettingSpec::range("ka_noise", "Разброс прицела V3", 0.0, 10.0, 0.5, 2.5),
            SettingSpec::range("ka_cps", "CPS V3/V5", 1.0, 20.0, 1.0, 10.0),





            SettingSpec::range("mace_range", "Дальность булавы", 4.0, 24.0, 1.0, 16.0),
            SettingSpec::range("mace_cps", "Частота ударов булавой", 1.0, 20.0, 1.0, 14.0),
            SettingSpec::range("chat_rate", "Сообщений в секунду", 1.0, 10.0, 1.0, 4.0),
            SettingSpec::range("fr_range", "Дальность сближения", 8.0, 64.0, 1.0, 32.0),
            SettingSpec::range("fr_height", "Высота рывка", 2.0, 8.0, 0.5, 4.0),
            SettingSpec::range("reach", "Дальность удара", 3.0, 6.0, 0.1, 4.0),
            SettingSpec::range("esp_range", "Дальность подсветки", 8.0, 64.0, 4.0, 32.0),
            SettingSpec::range("esp3d_range", "Дальность рамок", 8.0, 96.0, 4.0, 48.0),
            SettingSpec::range("tracer_range", "Дальность линий", 16.0, 512.0, 8.0, 128.0),
            SettingSpec::range("zoom_factor", "Приближение", 1.5, 8.0, 0.5, 3.0),
            SettingSpec::range("fov_lock", "Угол обзора", 30.0, 110.0, 5.0, 70.0),
            SettingSpec::range("xhair_size", "Размер прицела", 1.0, 12.0, 1.0, 4.0),
            SettingSpec::range("xhair_gap", "Отступ прицела", 0.0, 8.0, 1.0, 2.0),
            SettingSpec::choice("xhair_style", "Форма прицела", ["КРЕСТ", "ТОЧКА", "КРУГ"], 0),
            SettingSpec::range("fly_speed", "Скорость полёта", 1.0, 6.0, 0.1, 2.2),
            SettingSpec::range("speed_mult", "Множитель скорости", 1.0, 4.0, 0.05, 1.45),
            SettingSpec::range("critfx_count", "Частиц крита", 4.0, 24.0, 1.0, 12.0),
            SettingSpec::range("hs_volume", "Громкость удара", 0.0, 1.0, 0.05, 0.7),
            SettingSpec::range("hs_pitch", "Тон удара", 0.8, 1.2, 0.05, 1.0),
            SettingSpec::choice("esp_targets", "Кого подсвечивать", ["ТОЛЬКО ИГРОКИ", "ИГРОКИ И МОБЫ"], 0),

            SettingSpec::choice("sword_style", "Стиль меча", ["НЕОН", "ЗОЛОТО", "КРОВЬ"], 0),
            SettingSpec::choice("accent", "Основной цвет", ["ГОЛУБОЙ", "ФИОЛЕТОВЫЙ", "ЛАЙМ"], 0),
            SettingSpec::toggle("freelook", "Обзор от третьего лица", false),
            SettingSpec::toggle("clearlava", "Без тумана лавы", false),
            SettingSpec::toggle("guiblur", "Размытие меню", true),
            SettingSpec::toggle("particles", "Частицы удара", false),
            SettingSpec::toggle("modulelist", "Активные функции", true),
            SettingSpec::toggle("scoreboard", "Скрыть таблицу", false),
            SettingSpec::toggle("nickswitcher", "Смена ника", false),
            SettingSpec::toggle("xhair_outline", "Обводка прицела", true),
            SettingSpec::toggle("xhair_dot", "Точка в центре", true),
            SettingSpec::toggle("xhair_dynamic", "Динамический отступ", true),
            SettingSpec::toggle("hud_ping", "Пинг сервера", true),
            SettingSpec::toggle("hud_coords", "Координаты", true),
            SettingSpec::toggle("hud_facing", "Направление", true),
            SettingSpec::toggle("armor_hands", "Предметы в руках", true),
            SettingSpec::toggle("trail_moving", "След только в движении", true),
            SettingSpec::range("xhair_width", "Толщина прицела", 1.0, 4.0, 0.5, 1.0),
            SettingSpec::range("xhair_r", "Красный", 0.0, 255.0, 1.0, 255.0),
            SettingSpec::range("xhair_g", "Зелёный", 0.0, 255.0, 1.0, 255.0),
            SettingSpec::range("xhair_b", "Синий", 0.0, 255.0, 1.0, 255.0),
            SettingSpec::range("xhair_alpha", "Непрозрачность прицела", 5.0, 100.0, 5.0, 100.0),
            SettingSpec::range("block_width", "Толщина контура блока", 1.0, 5.0, 0.5, 2.5),
            SettingSpec::range("block_fill", "Заливка блока", 0.0, 60.0, 2.0, 12.0),
            SettingSpec::range("particle_mult", "Количество частиц", 1.0, 5.0, 0.5, 2.0),
            SettingSpec::range("particle_scale", "Размер частиц", 0.2, 2.0, 0.1, 0.8),
            SettingSpec::range("freelook_distance", "Расстояние обзора", 1.0, 6.0, 0.5, 4.0),
            SettingSpec::choice("xhair_color", "Цвет прицела", ["ОСНОВНОЙ", "RGB"], 0),
            SettingSpec::choice("block_color", "Цвет блока", ["ОСНОВНОЙ", "БЕЛЫЙ", "КРАСНЫЙ", "ЗЕЛЁНЫЙ"], 0),
            SettingSpec::choice("particle_style", "Стиль частиц", ["КРИТ", "ИСКРЫ", "ПЫЛЬ"], 0),
            SettingSpec::choice("nick_style", "Отображаемый ник", ["STEVE", "ALEX", "NOTCH", "HEROBRINE"], 0),
        ];
        for spec in specs {
            if let Err(error) = r.register_setting(spec) {
                eprintln!("[{ID}] setting refused: {error:?}");
            }
        }
    }

    /// Client-side `/waypoint` command, handled before the server sees it.
    fn command(&self, host: &mut dyn ClientHost, event: &mut mod_api::CommandEvent<'_>) -> Flow {
        if self.waypoint_command(host, event.command) {
            event.cancelled = true;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        let pressed = matches!(event.action, KeyAction::Press | KeyAction::Repeat);
        if !pressed {
            if fc::active()
                && let Some(input) = MOVES.iter().position(|m| *m == event.key)
            {
                fc::hold(input, false);
            }
            return;
        }
        if Self::menu_open(host) {
            return;
        }
        if fc::active()
            && let Some(input) = MOVES.iter().position(|m| *m == event.key)
            && host.playing()
        {
            fc::hold(input, true);
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let tick = self.tick.fetch_add(1, Relaxed).wrapping_add(1);
        self.combat_clock(host);
        self.storage.lock().unwrap_or_else(|p| p.into_inner()).tick(host,
            on(host, "chestfinder"), f64_of(host, "chest_radius", 1000.0).clamp(16.0,1000.0), tick);
        if tick % 20 == 1 {
            self.ping.store(host.client_session().client_latency().filter(|latency| *latency > 0).unwrap_or(u32::MAX), Relaxed);
        }
        if let Some(player) = host.local_player() {
            LOCAL_ID.store(player.entity().id(), Relaxed);
        } else {
            LOCAL_ID.store(0, Relaxed);
            self.hit_watch.lock().unwrap_or_else(|p| p.into_inner()).clear();
        }
        self.update_freelook(host);
        self.update_hit_effects(host);
        let mine_enabled = on(host, "automine") && !self.menu.load(Relaxed) && !fc::active() && perspective::view().is_none();
        self.mining.lock().unwrap_or_else(|p| p.into_inner()).tick(host, mine_enabled);
        let local_position = host.local_player().and_then(|player| player.entity().position(host));
        {
            let mut previous = self.visual_position.lock().unwrap_or_else(|p| p.into_inner());
            let moving = match (*previous, local_position) {
                (Some(previous), Some(current)) => logic::distance(previous, current) > 0.015,
                _ => false,
            };
            self.visual_moving.store(moving, Relaxed);
            *previous = local_position;
        }
        FLY_ON.store(on(host, "fly") || on(host, "fullrange"), Relaxed);

        // Trails: end-rod dots (or a short line) behind the local player.
        if on(host, "trails")
            && (!on(host, "trail_moving") || self.visual_moving.load(Relaxed))
            && self.tick.load(Relaxed) % 2 == 0
            && let Some(player) = host.local_player()
            && let Some(position) = player.entity().position(host)
            && let Some(key) = PK_END_ROD.get()
        {
            let yaw = player.entity().rotation(host).map(|angles| angles[0]).unwrap_or(0.0);
            let look = logic::look_vector(yaw, 0.0);
            let p = [position[0], position[1] + 1.62, position[2]];
            let line = host.setting_choice("trail_style").unwrap_or(0) == 1;
            let count = if line { 1..4 } else { 0..1 };
            for i in count {
                let back = if line { 0.18 + i as f64 * 0.22 } else { 0.0 };
                let at = [
                    p[0] - look[0] * back,
                    p[1] - 1.2 - i as f64 * 0.05,
                    p[2] - look[2] * back,
                ];
                let _ = host.add_particle(&ParticleOptions::simple(*key), at, [0.0, 0.02, 0.0]);
            }
        }

        let spider = on(host, "spider");
        SPIDER_ON.store(spider, Relaxed);
        let wall = spider && {
            let moving = mapping_down(host, "key.forward")
                || mapping_down(host, "key.back")
                || mapping_down(host, "key.left")
                || mapping_down(host, "key.right");
            let mut hit = false;
            if moving && let Some(camera) = host.camera() {
                let look = logic::look_vector(camera.yaw, 0.0);
                let feet = camera.position;
                let probe = [
                    (feet[0] + look[0] * 0.5).floor() as i32,
                    (feet[1] + 0.1).floor() as i32,
                    (feet[2] + look[2] * 0.5).floor() as i32,
                ];
                hit = !host.block_collision(probe).is_empty()
                    || !host.block_collision([probe[0], probe[1] + 1, probe[2]]).is_empty();
            }
            hit
        };
        SPIDER_WALL.store(wall, Relaxed);
        self.build_tick(host);
        self.auto_tool(host);
        if on(host, "waypoints") && host.playing() {
            self.load_waypoints(host);
        }
        self.track_motion(host);
        if on(host, "chatspam") {
            self.chat_spam(host);
        }

        while host.consume_click(ID, TOGGLE_FREECAM) {
            toggle_freecam(host);
        }
        while host.consume_click(ID, TOGGLE_KILLAURA) {
            let next = !on_mut(host, "killaura");
            set_on(host, "killaura", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_ESP) {
            let next = !on_mut(host, "esp");
            set_on(host, "esp", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_AUTOSPRINT) {
            let next = !on_mut(host, "sprint");
            set_on(host, "sprint", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_CRITICALS) {
            let next = !on_mut(host, "criticals");
            set_on(host, "criticals", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_HVH) {
            let next = !on_mut(host, "hvh");
            set_on(host, "hvh", next);
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_FLY) {
            let next = !on_mut(host, "fly");
            set_on(host, "fly", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_SPEED) {
            let next = !on_mut(host, "speedhack");
            set_on(host, "speedhack", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_ESP3D) {
            let next = !on_mut(host, "esp3d");
            set_on(host, "esp3d", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_SWORD) {
            let next = !on_mut(host, "sword");
            set_on(host, "sword", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_VISUAL) {
            let next = !on_mut(host, "visualfx");
            set_on(host, "visualfx", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_SCAFFOLD) {
            let next = !on_mut(host, "scaffold");
            set_on(host, "scaffold", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_FULLRANGE) {
            let next = !on_mut(host, "fullrange");
            set_on(host, "fullrange", next);
            if !next {
                self.fr_phase.store(0, Relaxed);
            }
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_MACE) {
            let next = !on_mut(host, "mace");
            set_on(host, "mace", next);
            self.boost_cd.store(0, Relaxed);
            self.wind_scan.store(0, Relaxed);
            self.mace_phase.store(0, Relaxed);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_REACH) {
            let next = !on_mut(host, "reach_on");
            set_on(host, "reach_on", next);
            play_ui(host, "minecraft:ui.button.click");
        }
        while host.consume_click(ID, TOGGLE_CHAT) {
            let next = !on_mut(host, "chatspam");
            set_on(host, "chatspam", next);
            self.chat_tick.store(0, Relaxed);
            play_ui(host, "minecraft:ui.button.click");
        }
        if host.mod_screen() != Some(ID) {
            while host.consume_click(ID, TOGGLE_MENU) {
                self.set_menu(true);
            }
        }

        // Menu actions that need `&mut`.
        let pending = self.pending.swap(ACT_NONE, Relaxed);
        if pending & ACT_FREECAM != 0 {
            toggle_freecam(host);
        }

        // Keep the real screen in sync with the menu flag.
        let want = self.menu.load(Relaxed);
        let open = host.mod_screen() == Some(ID);
        if want && !open {
            if !host.mod_screen_open(ID) {
                self.menu.store(false, Relaxed);
            } else {
                for i in 0..MOVES.len() {
                    fc::hold(i, false);
                }
            }
        } else if !want && open {
            host.mod_screen_close(ID);
        }

        // Release the auto-jump pressed for a critical.
        let jr = self.jump_release.load(Relaxed);
        if jr > 0 {
            self.jump_release.store(jr - 1, Relaxed);
            if jr == 1 {
                let _ = host.set_mapping_down("key.jump", false);
            }
        }

        if let Some(f) = self.hit_flash.load(Relaxed).checked_sub(1) {
            self.hit_flash.store(if f > 0 { f } else { 0 }, Relaxed);
        }

        if fc::active() {
            if host.camera_entity().is_none() {
                exit_freecam(host);
            } else {
                host.set_camera_type(CameraType::ThirdPersonBack);
                let current = settings(host);
                fc::set_settings(current);
                let host_ref = &*host;
                fc::tick(|block| !current.noclip && !host_ref.block_collision(block).is_empty());
            }
        }

        if !self.autototem(host) && !self.pearl_chase(host) { self.combat_tick(host); }
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage == RenderLevelStage::AfterSky && on(host, "customsky") {
            self.draw_custom_sky(host, &mut *event.draw);
        }
        if event.stage == RenderLevelStage::AfterLevel {
            self.draw_world(host, &mut *event.draw);
        }
    }

    fn render_hand(&self, host: &dyn ClientHost, event: &mut RenderHandEvent<'_, '_>) -> Flow {
        self.draw_hand(host, event)
    }

    fn client_chunk_load(&self, _: &mut dyn ClientHost, event: &mut mod_api::ClientChunkLoadEvent<'_>) {
        self.storage.lock().unwrap_or_else(|p| p.into_inner()).loaded.insert(event.chunk);
    }

    fn client_chunk_unload(&self, _: &mut dyn ClientHost, event: &mut mod_api::ClientChunkUnloadEvent<'_>) {
        self.storage.lock().unwrap_or_else(|p| p.into_inner()).loaded.remove(&event.chunk);
    }

    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut mod_api::ClientLevelUnloadEvent<'_>) {
        self.storage.lock().unwrap_or_else(|p| p.into_inner()).reset();
    }

    /// Packet criticals: hold the player's own attack packet back, jump, and
    /// send the same hit again at the fall apex. The server sees one hit, with
    /// fall distance, so it crits without any invented position packets.
    fn living_speed(&self, context: &dyn LoopContext, event: &mut LivingSpeedEvent<'_>) {
        let Some(mult) = movement_mult(context, event.entity, event.kind) else {
            return;
        };
        event.speed = (event.speed * mult).clamp(0.0, 12.0);
    }

    fn living_flying_speed(
        &self,
        context: &dyn LoopContext,
        event: &mut LivingFlyingSpeedEvent<'_>,
    ) {
        let Some(mult) = movement_mult(context, event.entity, event.kind) else {
            return;
        };
        // Airborne acceleration gets a gentler boost than the ground; full fly
        // speed still comes from the ladder-climb parts.
        let air = 1.0 + (mult - 1.0) * 0.65;
        event.speed = (event.speed * air).clamp(0.0, 8.0);
    }

    fn movement_input(&self, host: &dyn ClientHost, event: &mut MovementInputEvent) {
        if on(host,"hvh") || on(host,"killaura") || on(host,"criticals") {
            event.jump |= self.jump_release.load(Relaxed)>0;
            event.sprint=false;
        }
        if host.playing() && on(host, "automine") && !self.menu.load(Relaxed) && !fc::active() && perspective::view().is_none()
            && host.observed_screen_id().is_none() {
            self.mining.lock().unwrap_or_else(|p| p.into_inner()).movement(event);
            return;
        }
        if fc::active() {
            event.forward = 0.0;
            event.strafe = 0.0;
            event.jump = false;
            event.sneak = false;
            event.forward_key = false;
            event.backward_key = false;
            event.left_key = false;
            event.right_key = false;
            event.sprint = false;
            return;
        }
        if perspective::view().is_some() { return; }
        if on(host, "housebuilder") {
            event.forward = 0.0;
            event.strafe = 0.0;
            event.jump = false;
            event.sprint = false;
            event.forward_key = false;
            event.backward_key = false;
            event.left_key = false;
            event.right_key = false;
            return;
        }
        if on(host, "scaffold") && !Self::menu_open(host) && host.observed_screen_id().is_none() {
            // Legit bridge: while the camera is turned back down the path, the
            // forward key still walks along the original travel direction.
            let bridge = {
                let state = self.building.lock().unwrap_or_else(|p| p.into_inner());
                state.bridge_dir.map(|dir| (dir, state.legit_until))
            };
            if Self::scaffold_legit(host)
                && holding_placeable(host)
                && mapping_down(host, "key.forward")
                && let Some((direction, until)) = bridge
                && self.tick_now() < until
                && let Some(camera) = host.camera()
            {
                let look = logic::look_vector(camera.yaw, 0.0);
                let right = [look[2], 0.0, -look[0]];
                let forward = direction[0] * look[0] + direction[1] * look[2];
                let strafe = direction[0] * right[0] + direction[1] * right[2];
                event.forward = forward as f32;
                event.strafe = strafe as f32;
                event.forward_key = forward > 0.1;
                event.backward_key = forward < -0.1;
                event.left_key = strafe < -0.1;
                event.right_key = strafe > 0.1;
                event.jump = false;
                event.sprint = false;
                return;
            }
            if on(host, "bridge_walk") {
                event.forward = 1.0;
                event.strafe = 0.0;
                event.forward_key = true;
                event.backward_key = false;
                event.left_key = false;
                event.right_key = false;
                event.jump = false;
                event.sprint = true;
            }
            if let Some(player) = host.local_player()
                && let Some(feet) = player.entity().position(host)
                && let Some(rotation) = player.entity().rotation(host)
            {
                let look = logic::look_vector(rotation[0], 0.0);
                let probe = [(feet[0] + look[0] * 0.65).floor() as i32,
                    (feet[1] - 0.05).floor() as i32,
                    (feet[2] + look[2] * 0.65).floor() as i32];
                if host.block_collision(probe).is_empty() {
                    event.forward = 0.0;
                    event.strafe = 0.0;
                    event.forward_key = false;
                    event.backward_key = false;
                    event.left_key = false;
                    event.right_key = false;
                    event.sprint = false;
                }
            }
            return;
        }
        let sprint = on(host, "sprint");
        if sprint && event.forward > 0.0 {
            event.sprint = true;
        }
        // Full Range: run/fly straight at the nearest enemy in engage range.
        // Phase 1 holds jump (wind leap up), phase 2 releases it to dive.
        if on(host, "fullrange") && host.mod_screen().is_none() {
            let range = f64_of(host, "fr_range", 32.0).clamp(8.0, 64.0);
            if let Some(camera) = host.camera() {
                if let Some(target) = find_target(host, range, false) {
                    let me = camera.position;
                    let dx = target.center[0] - me[0];
                    let dz = target.center[2] - me[2];
                    let dist = (dx * dx + dz * dz).sqrt().max(0.001);
                    let ux = dx / dist;
                    let uz = dz / dist;
                    let look = logic::look_vector(camera.yaw, 0.0);
                    let right = [look[2], 0.0, -look[0]];
                    event.forward = (ux * look[0] + uz * look[2]) as f32;
                    event.strafe = (ux * right[0] + uz * right[2]) as f32;
                    event.jump = self.fr_phase.load(Relaxed) == 1;
                    event.sneak = false;
                    event.sprint = self.fr_phase.load(Relaxed) != 2;
                    return;
                }
            }
        }
        // Mace mode: run at the enemy while the leap and aim run in combat.
        if on(host, "mace") && host.mod_screen().is_none() {
            let range = f64_of(host, "mace_range", 16.0).clamp(4.0, 24.0);
            if let Some(camera) = host.camera()
                && let Some(target) = find_target(host, range, false)
            {
                let me = camera.position;
                let dx = target.center[0] - me[0];
                let dz = target.center[2] - me[2];
                let dist = (dx * dx + dz * dz).sqrt().max(0.001);
                let ux = dx / dist;
                let uz = dz / dist;
                let look = logic::look_vector(camera.yaw, 0.0);
                let right = [look[2], 0.0, -look[0]];
                event.forward = (ux * look[0] + uz * look[2]) as f32;
                event.strafe = (ux * right[0] + uz * right[2]) as f32;
                event.jump = false;
                event.sneak = false;
                event.sprint = true;
                return;
            }
        }
        // HvH orbit: run circles around the nearest enemy, camera spinning.
        if on(host, "hvh") && host.mod_screen().is_none() {
            let range = if on(host, "reach_on") { f64_of(host, "reach", 3.0).clamp(3.0, 6.0) } else { 3.0 };
            let Some(camera) = host.camera() else { return };
            let Some(target) = find_target(host, range.max(4.0), false) else { return };
            let me = camera.position;
            let dx = target.center[0] - me[0];
            let dz = target.center[2] - me[2];
            let dist = (dx * dx + dz * dz).sqrt().max(0.001);
            let ux = dx / dist;
            let uz = dz / dist;
            let radius = (range - 0.8).clamp(1.2, 2.4);
            let tangent = [-uz, ux];
            let radial = ((dist - radius) * 0.9).clamp(-1.0, 1.0);
            let mut mx = tangent[0] + ux * radial;
            let mut mz = tangent[1] + uz * radial;
            let len = (mx * mx + mz * mz).sqrt().max(0.0001);
            mx /= len;
            mz /= len;
            let look = logic::look_vector(camera.yaw, 0.0);
            let right = [look[2], 0.0, -look[0]];
            event.forward = (mx * look[0] + mz * look[2]) as f32;
            event.strafe = (mx * right[0] + mz * right[2]) as f32;
            event.sneak = false;
            event.sprint = false;
            return;
        }
        // Critical hits need the player not to sprint. V3 is the exception:
        // it attacks while running, so sprint is left untouched there.
        if on(host, "criticals") || on(host, "hvh")
            || (on(host, "killaura") && Mod::ka_version(host) != 1)
        {
            event.sprint = false;
        }
        if event.forward > 0.0 {
            let Some(camera) = host.camera() else { return };
            let look = logic::look_vector(camera.yaw, 0.0);
            let feet = camera.position;
            let probe = [
                (feet[0] + look[0] * 0.45).floor() as i32,
                (feet[1] - 0.2).floor() as i32,
                (feet[2] + look[2] * 0.45).floor() as i32,
            ];
            let head = [probe[0], probe[1] + 1, probe[2]];
            if on(host, "spider")
                && (!host.block_collision(head).is_empty() || !host.block_collision(probe).is_empty())
            {
                event.jump = true;
            }
            if on(host, "safewalk") {
                let below = [probe[0], probe[1] - 1, probe[2]];
                let over = [probe[0], probe[1] + 1, probe[2]];
                if host.block_collision(below).is_empty()
                    && host.block_collision(probe).is_empty()
                    && host.block_collision(over).is_empty()
                {
                    event.sneak = true;
                }
            }
        }
    }

    fn camera_pose(&self, host: &dyn ClientHost, event: &mut mod_api::CameraPoseEvent<'_>) {
        if let Some((at, yaw, pitch)) = fc::view(event.partial) {
            *event.position = at;
            event.yaw = yaw;
            event.pitch = pitch;
        } else if let Some(view) = perspective::view() {
            if let Some(bounds) = host.local_player().and_then(|player| player.entity().bounding_box(host)) {
                let anchor = [(bounds[0][0] + bounds[1][0]) * 0.5, bounds[1][1] - 0.18, (bounds[0][2] + bounds[1][2]) * 0.5];
                *event.position = perspective::orbit(anchor, view.yaw, view.pitch,
                    f64_of(host, "freelook_distance", 4.0).clamp(1.0, 6.0), |at| {
                        [-0.15, 0.15].iter().any(|dx| [-0.15, 0.15].iter().any(|dz| {
                            !host.block_collision([(at[0] + dx).floor() as i32, at[1].floor() as i32, (at[2] + dz).floor() as i32]).is_empty()
                        }))
                    });
                event.yaw = view.yaw;
                event.pitch = view.pitch;
            }
        }
    }

    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        let steps = event.accumulated[1];
        if steps == 0 || !fc::active() {
            return Flow::Continue;
        }
        match fc::wheel(steps as f32) {
            Some(changed) => {
                host.set_setting(ID, "speed", &changed.speed.to_string());
                Flow::Cancel
            }
            None => Flow::Continue,
        }
    }

    fn client_packet_send(&self,_:&dyn ClientHost,event:&mut mod_api::ClientPacketSendEvent<'_>)->Flow {
        if event.packet.id.to_string()=="minecraft:attack" {
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).reset_charge(true);
        }
        Flow::Continue
    }

    fn left_click_empty(&self,_:&mut dyn ClientHost,_:&mut mod_api::LeftClickEmptyEvent) {
        self.killaura.lock().unwrap_or_else(|p|p.into_inner()).reset_charge(false);
    }

    /// All KillAura attacks use this single vanilla dispatch callback.
    fn client_attack_target(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ClientAttackTargetEvent<'_>,
    ) -> Flow {
        if on(host,"killaura") || on(host,"hvh") || on(host,"criticals") {
            return self.combat_attack(host,event);
        }
        if perspective::view().is_some() { return Flow::Cancel; }
        if fc::active() || host.mod_screen().is_some() {
            return Flow::Continue;
        }
        let fullrange = on_mut(host, "fullrange");
        let mace = on_mut(host, "mace");
        let reach_on = on_mut(host, "reach_on");
        if !(fullrange || mace || reach_on) {
            self.watch_targets(host, event.targets);
            return Flow::Continue;
        }
        // Auto modes must never land a hit on armor stands (or other junk the
        // crosshair already picked): drop them from the vanilla batch.
        if fullrange || mace {
            event.targets.retain(|e| !skip_kind(host, *e));
        }
        let reach = if reach_on {
            f64_of(host, "reach", 4.0).clamp(3.0, 8.0)
        } else {
            0.0
        };
        if reach_on && !(fullrange || mace) {
            if let (Some(camera), Some(player)) = (host.camera(), host.local_player()) {
                let eye = camera.position;
                let direction = logic::look_vector(camera.yaw, camera.pitch);
                let limit = host.raycast(reach as f32).map(|hit|
                    logic::distance(eye, [hit.x, hit.y, hit.z])).unwrap_or(reach).min(reach);
                if let Some(level) = player.level(host) {
                    let min = eye.map(|v| v - reach);
                    let max = eye.map(|v| v + reach);
                    let mut nearest = limit;
                    let mut selected = None;
                    for entity in level.entities_in(host, min, max).unwrap_or_default() {
                        if entity == player.entity() || skip_kind(host, entity) || host.living(entity).is_none() { continue; }
                        let Some(bounds) = entity.bounding_box(host) else { continue };
                        if let Some(distance) = logic::ray_box(eye, direction, Aabb::from_corners(bounds[0], bounds[1]), nearest) {
                            nearest = distance;
                            selected = Some(entity);
                        }
                    }
                    if let Some(entity) = selected {
                        event.targets.clear();
                        event.targets.push(entity);
                    }
                }
            }
            self.watch_targets(host, event.targets);
            return Flow::Continue;
        }
        let target = find_target(host, f64_of(host,"reach",4.5).clamp(3.0,8.0),true);
        let Some(target) = target else {
            self.watch_targets(host, event.targets);
            return Flow::Continue;
        };
        if let (Some(camera), Some(bounds)) = (host.camera(), target.entity.bounding_box(host)) {
            let range = if reach_on { reach } else { 3.0 };
            let blocked = host.raycast(range as f32).map(|hit|
                logic::distance(camera.position, [hit.x, hit.y, hit.z])).unwrap_or(range).min(range);
            if logic::ray_box(camera.position, logic::look_vector(camera.yaw, camera.pitch),
                Aabb::from_corners(bounds[0], bounds[1]), blocked).is_none() {
                return Flow::Cancel;
            }
        } else {
            return Flow::Cancel;
        }
        if !event.targets.contains(&target.entity) && event.targets.len() < 4 {
            event.targets.push(target.entity);
        }
        self.watch_targets(host, event.targets);
        Flow::Continue
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        // FPS counter.
        self.frame_count.fetch_add(1, Relaxed);
        if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            let sec = now.as_secs();
            if self.fps_sec.swap(sec, Relaxed) != sec {
                let frames = self.frame_count.swap(0, Relaxed);
                self.fps.store(frames.max(1), Relaxed);
            }
        }
        if host.playing() && !event.gui_hidden && !self.menu.load(Relaxed) {
            self.draw_hud(host, &mut *event.batch);
            let [w, h] = event.batch.size();
            let mut labels = self.damage_labels.lock().unwrap_or_else(|p| p.into_inner());
            labels.retain(|label| self.tick_now().wrapping_sub(label.since) < 24);
            for label in labels.iter() {
                let age = self.tick_now().wrapping_sub(label.since) as f64;
                if let Some(p) = host.project([label.at[0], label.at[1] + age * 0.025, label.at[2]]) {
                    let text = format!("{}−{:.1} ♥", if label.critical { "КРИТ " } else { "" }, label.hearts);
                    event.batch.text(&text, [(p[0] + 1.0) * 0.5 * w as f32,
                        (1.0 - p[1]) * 0.5 * h as f32], WARN, true);
                }
            }
        }
    }

    fn player_name_format(&self, context: &dyn LoopContext, event: &mut mod_api::PlayerNameFormatEvent<'_>) {
        if !ctx_on(context, "nickswitcher") {
            return;
        }
        static BASE_NAME: OnceLock<String> = OnceLock::new();
        let base = BASE_NAME.get_or_init(|| {
            std::env::var("HORIZON_PLAYER_NAME")
                .ok()
                .filter(|name| nickname::valid_offline_name(name))
                .unwrap_or_else(|| "timur".to_owned())
        });
        let mod_api::text::TextContent::Literal(username) = &event.username.content else {
            return;
        };

        let Some(display_name) = nickname::display_alias(username, base, context.setting(ID, "nick_style").and_then(|value| value.parse::<u32>().ok()).unwrap_or(0)) else {
            return;
        };
        *event.displayname = Text::literal(display_name);
    }

    // ---- Extra client visuals --------------------------------------------

    /// Smooth zoom while the zoom key is held.
    fn zoom(&self, host: &dyn ClientHost, _event: &mut ZoomEvent) -> Option<Zoom> {
        if !on(host, "zoom") || !host.is_down(ID, TOGGLE_ZOOM) {
            return None;
        }
        let factor = f64_of(host, "zoom_factor", 3.0).clamp(1.5, 8.0) as f32;
        Some(Zoom {
            factor,
            smooth: true,
            turn: 0.35,
        })
    }

    /// Static FOV: one field of view whatever speed or effect is active.
    fn compute_fov(&self, host: &dyn ClientHost, event: &mut ComputeFovEvent) {
        if !on(host, "staticfov") {
            return;
        }
        if on(host, "zoom") && host.is_down(ID, TOGGLE_ZOOM) {
            return;
        }
        event.degrees = f64_of(host, "fov_lock", 70.0).clamp(30.0, 110.0) as f32;
    }

    /// Clear fog: water, lava and atmospheric fog stop hiding the view.
    fn render_fog(&self, host: &dyn ClientHost, event: &mut RenderFogEvent<'_>) {
        let clear_all = on(host, "clearfog");
        let clear_fluid = match event.fog_type {
            FogType::Water => on(host, "clearwater"),
            FogType::Lava => on(host, "clearlava"),
            _ => false,
        };
        if !clear_all && !clear_fluid {
            return;
        }
        let fog = &mut *event.fog;
        fog.environmental_start = 999_000.0;
        fog.environmental_end = 1_000_000.0;
        if clear_all {
            fog.render_distance_start = 999_000.0;
            fog.render_distance_end = 1_000_000.0;
            fog.sky_end = 999_000.0;
            fog.cloud_end = 1_000_000.0;
        }
    }

    /// Custom crosshair: hides the vanilla one and draws ours in its place.
    fn gui_layer_pre(&self, host: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> Flow {
        if event.layer == "minecraft:scoreboard_sidebar" && on(host, "scoreboard") {
            return Flow::Cancel;
        }
        if event.layer != "minecraft:crosshair" || !on(host, "xhair") {
            return Flow::Continue;
        }
        if host.camera_type().is_first_person() && !fc::active() {
            let [w, h] = event.draw.size();
            let spread = if on(host, "xhair_dynamic") {
                (if self.visual_moving.load(Relaxed) { 2.0 } else { 0.0 })
                    + self.hit_flash.load(Relaxed) as f32 * 0.6
            } else { 0.0 };
            draw_crosshair(event.draw, [(w * 0.5).floor(), (h * 0.5).floor()], host, spread);
        }
        Flow::Cancel
    }

    /// Real click counter for the CPS HUD.
    fn mouse_button_post(&self, host: &mut dyn ClientHost, event: &mut MouseButtonPostEvent) {
        if !event.pressed || !host.playing() || host.observed_screen_id().is_some() {
            return;
        }
        if event.button <= 1 {
            self.clicks.lock().unwrap_or_else(|p| p.into_inner()).press(event.button as usize, Instant::now());
        }
    }

    /// Block overlay: vanilla's highlight is replaced with our coloured box.
    fn block_highlight(&self, host: &dyn ClientHost, event: &mut BlockHighlightEvent) -> Flow {
        if !on(host, "blockoverlay") {
            return Flow::Continue;
        }
        self.hl_x.store(event.pos[0], Relaxed);
        self.hl_y.store(event.pos[1], Relaxed);
        self.hl_z.store(event.pos[2], Relaxed);
        self.hl_on.store(true, Relaxed);
        Flow::Cancel
    }

    /// Low Fire: a smaller fire quad of our own instead of the full-screen one.
    fn extract_block_screen_effect(
        &self,
        host: &dyn ClientHost,
        event: &mut ExtractBlockScreenEffectEvent,
    ) -> Flow {
        match event.effect {
            BlockScreenEffect::Fire if on(host, "lowfire") => {
                event.custom_draw = true;
                Flow::Cancel
            }
            BlockScreenEffect::Water if on(host, "clearwater") => Flow::Cancel,
            _ => Flow::Continue,
        }
    }

    fn block_screen_effect_draw(
        &self,
        host: &dyn ClientHost,
        event: &mut BlockScreenEffectDrawEvent<'_>,
    ) {
        if event.effect != BlockScreenEffect::Fire || !on(host, "lowfire") {
            return;
        }
        let corners = [
            [-0.68, -1.05, -0.5],
            [0.68, -1.05, -0.5],
            [0.68, -0.46, -0.5],
            [-0.68, -0.46, -0.5],
        ];
        let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let _ = event.draw.sprite("block/fire_1", corners, uv, 0xffff_ffff);
        event.replace_vanilla = true;
    }

    /// Glow ESP: a coloured outline around other players, seen through walls.
    fn entity_outline(&self, host: &dyn ClientHost, event: &mut EntityOutlineEvent<'_>) {
        if !on(host, "glow") || event.kind != "minecraft:player" {
            return;
        }
        if event.entity_id == LOCAL_ID.load(Relaxed) {
            return;
        }
        *event.outline = Some(acc(host) & 0x00ff_ffff);
    }

    // ---- Mod screen ------------------------------------------------------

    fn screen_transparent_background(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenTransparentBackgroundEvent<'_>,
    ) -> Flow {
        if host.mod_screen() == Some(ID) {
            if on(host, "guiblur") { let _ = host.apply_screen_blur(); }
            let [w, h] = event.batch.size();
            event.batch.fill_gradient([0.0, 0.0, w, h], 0xa60a0c10, 0xd4040609);
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_render_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPreEvent<'_>) -> Flow {
        if on(host, "guiblur") && host.playing() && event.screen.id != "chat" {
            let _ = host.apply_screen_blur();
        }
        Flow::Continue
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() == Some(ID) {
            self.draw_menu(host, &mut *event.draw, event.screen.mouse);
        }
    }

    fn screen_closing(&self, _: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        if event.screen.id == "mod" {
            self.set_menu(false);
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
        }
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let first = !event.repeat;
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        let key = self.selected_mod(host).key;
        let ctls = controls(key);
        match event.key {
            "key.keyboard.escape" | "key.keyboard.left.alt" => {
                self.set_menu(false);
                Flow::Cancel
            }
            "key.keyboard.up" => {
                let n = mods(cat).len() as u32;
                let cur = self.selected(host) as i32;
                let next = ((cur - 1) % n as i32 + n as i32) % n as i32;
                self.select_module(next as u32);
                self.reveal_module(host);
                Flow::Cancel
            }
            "key.keyboard.down" => {
                let n = mods(cat).len() as u32;
                let cur = self.selected(host) as i32;
                let next = (cur + 1) % n as i32;
                self.select_module(next as u32);
                self.reveal_module(host);
                Flow::Cancel
            }
            "key.keyboard.left" => {
                self.adjust_selected(host, -1.0);
                Flow::Cancel
            }
            "key.keyboard.right" => {
                self.adjust_selected(host, 1.0);
                Flow::Cancel
            }
            "key.keyboard.tab" if first => {
                let direction = if event.modifiers & 1 != 0 { CATS.len() as u32 - 1 } else { 1 };
                self.select_category((cat + direction) % CATS.len() as u32);
                Flow::Cancel
            }
            "key.keyboard.page.up" | "key.keyboard.page.down" => {
                if !ctls.is_empty() {
                    let direction = if event.key == "key.keyboard.page.up" { ctls.len() as u32 - 1 } else { 1 };
                    self.ctl_sel.store((self.ctl_sel.load(Relaxed) + direction) % ctls.len() as u32, Relaxed);
                    self.reveal_control(host);
                }
                Flow::Cancel
            }
            "key.keyboard.enter" | "key.keyboard.space" if first => {
                self.toggle_module(host, key);
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) || event.button > 1 {
            return Flow::Continue;
        }
        let w = f32::from_bits(self.scr_w.load(Relaxed));
        let h = f32::from_bits(self.scr_h.load(Relaxed));
        let l = lay(w, h);
        let m = event.screen.mouse;

        if event.button == 0 && point_in(close_rect(l), m) {
            self.set_menu(false);
            return Flow::Cancel;
        }
        for i in 0..3usize {
            if event.button == 0 && point_in(accent_rect(l, i), m) {
                host.set_setting(ID, "accent", &i.to_string());
                return Flow::Cancel;
            }
        }
        for i in 0..CATS.len() {
            if event.button == 0 && point_in(cat_rect(l, i), m) {
                self.select_category(i as u32);
                return Flow::Cancel;
            }
        }
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        let list = mods(cat);
        let start = (self.list_scroll.load(Relaxed) as usize).min(list.len().saturating_sub(visible_rows(l)));
        for (i, def) in list.iter().enumerate().skip(start).take(visible_rows(l)) {
            let r = row_rect(l, i - start);
            if !point_in(r, m) {
                continue;
            }
            self.select_module(i as u32);
            if cat != CONFIG_CAT && def.key != "sdk_info" && (event.button == 1 || point_in(row_switch(l, r), m)) {
                self.toggle_module(host, def.key);
            }
            return Flow::Cancel;
        }
        // Right panel.
        if event.button != 0 { return Flow::Cancel; }
        let key = self.selected_mod(host).key;
        if cat != CONFIG_CAT && key != "sdk_info" && point_in(big_switch(l), m) {
            self.toggle_module(host, key);
            return Flow::Cancel;
        }
        let ctls = controls(key);
        let start = (self.ctl_scroll.load(Relaxed) as usize).min(ctls.len().saturating_sub(visible_controls(l)));
        for (i, ctl) in ctls.iter().enumerate().skip(start).take(visible_controls(l)) {
            let row = [l.rx + 4.0, ctl_y(l, i - start), l.right_w - 8.0, CTL_STEP - 1.0];
            if !point_in(row, m) {
                continue;
            }
            self.ctl_sel.store(i as u32, Relaxed);
            match ctl {
                Ctl::Toggle(k, _) => {
                    let next = !on(host, k);
                    set_on(host, k, next);
                }
                Ctl::Slider(k, _, min, max, step) => {
                    let track = ctl_slider(l, i - start);
                    let f = ((m[0] - track[0]) / track[2]).clamp(0.0, 1.0) as f64;
                    let value = min + (max - min) * f;
                    set_num(host, k, visuals::quantize(value, *min, *max, *step), *step);
                    self.drag.store(i as i32, Relaxed);
                }
                Ctl::Choice(k, _, options) => {
                    let direction = if m[0] < l.rx + l.right_w * 0.5 { -1 } else { 1 };
                    let current = host.setting_choice(k).unwrap_or(0) as i32;
                    let next = (current + direction).rem_euclid(options.len().max(1) as i32);
                    host.set_setting(ID, k, &next.to_string());
                }
                Ctl::Button(label) => {
                    if *label == "ЗАГРУЗИТЬ ПРОФИЛЬ" { self.toggle_module(host, key); }
                    else { self.run_config_action(host, key); }
                }
                Ctl::Info(_, _) => {}
            }
            return Flow::Cancel;
        }
        Flow::Cancel
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if host.mod_screen() != Some(ID) { return Flow::Continue; }
        let l = lay(f32::from_bits(self.scr_w.load(Relaxed)), f32::from_bits(self.scr_h.load(Relaxed)));
        let steps = -event.scroll[1].signum() as i32;
        if steps == 0 { return Flow::Cancel; }
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        let (offset, max) = if event.screen.mouse[0] >= l.rx {
            (&self.ctl_scroll, controls(self.selected_mod(host).key).len().saturating_sub(visible_controls(l)))
        } else {
            (&self.list_scroll, mods(cat).len().saturating_sub(visible_rows(l)))
        };
        offset.store((offset.load(Relaxed) as i32 + steps).clamp(0, max as i32) as u32, Relaxed);
        self.drag.store(-1, Relaxed);
        Flow::Cancel
    }

    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        _event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() == Some(ID) {
            self.drag.store(-1, Relaxed);
        }
        Flow::Continue
    }

    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) || event.button != 0 {
            return Flow::Continue;
        }
        let i = self.drag.load(Relaxed);
        if i < 0 {
            return Flow::Continue;
        }
        let key = self.selected_mod(host).key;
        let ctls = controls(key);
        let Some(item) = ctls.get(i as usize) else {
            return Flow::Continue;
        };
        if let Ctl::Slider(k, _, min, max, step) = item {
            let w = f32::from_bits(self.scr_w.load(Relaxed));
            let h = f32::from_bits(self.scr_h.load(Relaxed));
            let l = lay(w, h);
            let start = self.ctl_scroll.load(Relaxed) as usize;
            let track = ctl_slider(l, (i as usize).saturating_sub(start));
            let f = ((event.screen.mouse[0] - track[0]) / track[2]).clamp(0.0, 1.0) as f64;
            let value = min + (max - min) * f;
            set_num(host, k, visuals::quantize(value, *min, *max, *step), *step);
            return Flow::Cancel;
        }
        Flow::Continue
    }
}

impl Mod {
    fn menu_open(host: &dyn ClientHost) -> bool {
        host.mod_screen() == Some(ID)
    }

    // ---- ESP snapshot ----------------------------------------------------
    // Method 1 (cheap frames): everything that needs the entity list is built
    // once per tick pair and shared. Method 2 (cheap batches): the 3D boxes and
    // health bars are pre-computed with the snapshot, so a frame only submits
    // ready-made slices instead of rebuilding geometry.

    fn esp_ranges(host: &dyn ClientHost) -> (f64, f64, f64) {
        let esp_range = if on(host, "esp") {
            f64_of(host, "esp_range", 32.0).clamp(8.0, 64.0)
        } else {
            0.0
        };
        let esp3d_range = if on(host, "esp3d") {
            f64_of(host, "esp3d_range", 48.0).clamp(8.0, 96.0)
        } else {
            0.0
        };
        let tracer_range = if on(host, "tracers") {
            f64_of(host, "tracer_range", 128.0).clamp(16.0, 512.0)
        } else {
            0.0
        };
        (esp_range, esp3d_range, tracer_range)
    }

    fn esp_flags(host: &dyn ClientHost) -> u32 {
        let mut flags = (acc(host) & 0xff) << 8;
        if host.setting_choice("esp_targets").unwrap_or(0) == 0 {
            flags |= ESP_PLAYERS;
        }
        if on(host, "esp3d_fill") {
            flags |= ESP_FILL;
        }
        if on(host, "esp3d_hp") {
            flags |= ESP_HP;
        }
        if on(host, "esp3d") {
            flags |= ESP_3D;
        }
        flags
    }

    fn build_esp(
        &self,
        host: &dyn ClientHost,
        query_range: f64,
        esp_range: f64,
        esp3d_range: f64,
        tracer_range: f64,
        flags: u32,
        now: u32,
    ) -> EspCache {
        let mut cache = EspCache {
            tick: now,
            query_range,
            esp_range,
            esp3d_range,
            tracer_range,
            flags,
            items: Vec::new(),
            lines: Vec::new(),
            quads: Vec::new(),
        };
        let Some(camera) = host.camera() else {
            return cache;
        };
        let eye = camera.position;
        let Some(player) = host.local_player() else {
            return cache;
        };
        let Some(level) = player.level(host) else {
            return cache;
        };
        let min = [eye[0] - query_range, eye[1] - query_range, eye[2] - query_range];
        let max = [eye[0] + query_range, eye[1] + query_range, eye[2] + query_range];
        let Some(entities) = level.entities_in(host, min, max) else {
            return cache;
        };
        let accent = acc(host);
        let fill = flags & ESP_FILL != 0;
        let show_hp = flags & ESP_HP != 0;
        let boxed = flags & ESP_3D != 0 && esp3d_range > 0.0;
        let players_only = flags & ESP_PLAYERS != 0;
        let yaw = (camera.yaw as f64).to_radians();
        let right = [-yaw.cos(), 0.0, -yaw.sin()];
        let cap = if on(host, "fpsboost") { 64 } else { ESP_MAX_ITEMS };

        let local_id = LOCAL_ID.load(Relaxed);
        for e in entities {
            if cache.items.len() >= cap {
                break;
            }
            if e.id() == local_id {
                continue;
            }
            if skip_kind(host, e) {
                continue;
            }
            let Some(aabb) = e.bounding_box(host) else { continue };
            let b = Aabb::from_corners(aabb[0], aabb[1]);
        if b.max[1] - b.min[1] < 0.1 {
                continue;
            }
            let center = b.center();
            let dist = logic::distance(eye, center);
            if dist > query_range || dist < 0.2 {
                continue;
            }
            if logic::horizontal_distance(eye, center) < 0.6
                && (eye[1] - center[1]).abs() < 1.5
            {
                continue;
            }
            let (hp, dead) = match host.living(e) {
                Some(living) => match living.health(host) {
                    Some(health) => {
                        let max = living.max_health(host).unwrap_or(20.0).max(1.0);
                        ((health / max).clamp(0.0, 1.0) as f32, health <= 0.0)
                    }
                    None => (1.0, false),
                },
                None => (1.0, false),
            };
            if dead {
                continue;
            }
            let name = e.name(host).unwrap_or_default();
            let label = if name.is_empty() {
                logic::meters(dist)
            } else {
                format!("{}  {}", name, logic::meters(dist))
            };
            let is_player = e
                .kind(host)
                .map(|kind| kind.id(host) == "minecraft:player")
                .unwrap_or(false);
            if players_only && !is_player {
                continue;
            }
            cache.items.push(EspItem {
                center,
                dist,
                min_y: b.min[1],
                max_y: b.max[1],
                hp,
                player: is_player,
                label,
            });
            if !boxed || !is_player || dist > esp3d_range {
                continue;
            }
            // Pre-build the box, the feet ring and the health bar once.
            let g = 0.02;
            let (x0, y0, z0) = (b.min[0] - g, b.min[1] - g, b.min[2] - g);
            let (x1, y1, z1) = (b.max[0] + g, b.max[1] + g + 0.02, b.max[2] + g);
            let col = if dist < 8.0 {
                BAD
            } else if dist < 20.0 {
                WARN
            } else {
                accent
            };
            let color = accent_glow(col, 0xf0);
            let corners = [
                [x0, y0, z0],
                [x1, y0, z0],
                [x1, y0, z1],
                [x0, y0, z1],
                [x0, y1, z0],
                [x1, y1, z0],
                [x1, y1, z1],
                [x0, y1, z1],
            ];
            const EDGES: [(usize, usize); 12] = [
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (4, 5),
                (5, 6),
                (6, 7),
                (7, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ];
            for (a, c) in EDGES {
                cache.lines.push(WorldLine::new(
                    corners[a],
                    corners[c],
                    color,
                    1.8,
                    WorldDepth::ThroughWalls,
                ));
            }
            for i in 0..16 {
                let a0 = i as f64 / 16.0 * std::f64::consts::TAU;
                let a1 = (i + 1) as f64 / 16.0 * std::f64::consts::TAU;
                let r = 0.42;
                cache.lines.push(WorldLine::new(
                    [center[0] + a0.cos() * r, y0 + 0.01, center[2] + a0.sin() * r],
                    [center[0] + a1.cos() * r, y0 + 0.01, center[2] + a1.sin() * r],
                    accent_glow(col, 0x90),
                    1.2,
                    WorldDepth::ThroughWalls,
                ));
            }
            if fill {
                let tint = accent_glow(col, 0x16);
                faces(&corners, tint, &mut cache.quads);
            }
            if show_hp {
                let hw = 0.46;
                let top = y1 + 0.30;
                let l = [
                    center[0] - right[0] * hw,
                    top,
                    center[2] - right[2] * hw,
                ];
                let r = [
                    center[0] + right[0] * hw,
                    top,
                    center[2] + right[2] * hw,
                ];
                cache.quads.push(WorldQuad::new(
                    [
                        [l[0], top + 0.10, l[2]],
                        [l[0], top, l[2]],
                        [r[0], top, r[2]],
                        [r[0], top + 0.10, r[2]],
                    ],
                    0xd0101317,
                    WorldDepth::ThroughWalls,
                ));
                let f = hp as f64;
                let fr = l[0] + (r[0] - l[0]) * f;
                let fz = l[2] + (r[2] - l[2]) * f;
                cache.quads.push(WorldQuad::new(
                    [
                        [l[0], top + 0.07, l[2]],
                        [l[0], top + 0.02, l[2]],
                        [fr, top + 0.02, fz],
                        [fr, top + 0.07, fz],
                    ],
                    accent_glow(if hp > 0.6 { GOOD } else if hp > 0.3 { WARN } else { BAD }, 0xff),
                    WorldDepth::ThroughWalls,
                ));
            }
        }
        cache
    }

    /// The shared snapshot, rebuilt only when a tick has passed or a setting
    /// that shapes it changed. Frames after that just read it.
    fn esp_snapshot(
        &self,
        host: &dyn ClientHost,
    ) -> std::sync::MutexGuard<'_, Option<EspCache>> {
        let (esp_range, esp3d_range, tracer_range) = Self::esp_ranges(host);
        let query_range = esp_range.max(esp3d_range).max(tracer_range).max(8.0);
        let flags = Self::esp_flags(host);
        let now = self.tick.load(Relaxed);
        let every = if on(host, "fpsboost") { 4.0 } else { 2.0 };
        let mut guard = self
            .esp_cache
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let fresh = guard.as_ref().is_some_and(|cache| {
            (now.wrapping_sub(cache.tick) as f32) < every
                && cache.query_range == query_range
                && cache.esp_range == esp_range
                && cache.esp3d_range == esp3d_range
                && cache.tracer_range == tracer_range
                && cache.flags == flags
        });
        if !fresh {
            *guard = Some(self.build_esp(
                host,
                query_range,
                esp_range,
                esp3d_range,
                tracer_range,
                flags,
                now,
            ));
        }
        guard
    }

    fn draw_hud(&self, host: &dyn ClientHost, batch: &mut dyn DrawContext) {
        if on(host,"chestfinder") {
            let state=self.storage.lock().unwrap_or_else(|p|p.into_inner());
            let [width,_]=batch.size();
            let text=if let Some(p)=state.target {
                let status=if state.remembered { "память" } else { "обнаружен" };
                format!("Сундук {} / {} / {} · {status}",p[0],p[1],p[2])
            } else { "Поиск сундуков · сканирование доступных чанков".to_owned() };
            let detail=if state.route.is_empty() { "Путь пока недоступен" } else { "Синий путь: ближайший доступный участок" };
            let card_width=(batch.text_width(&text)+24.0).min((width-16.0).max(1.0));
            let x=(width-card_width)*0.5;
            glass(batch,[x,32.0,card_width,35.0],6.0,0xe009172d,0x66549fff);
            menu::text_fit(batch,&text,[x+10.0,39.0],card_width-20.0,0xff8bceff);
            menu::text_fit(batch,detail,[x+10.0,52.0],card_width-20.0,TXT2);
        }
        let [w, h] = batch.size();
        let accent = acc(host);

        // Compact info card; player coordinates stay correct in freecam.
        if on(host, "hud") {
            let fps = self.fps.load(Relaxed);
            let mut line = format!("{fps} FPS");
            if on(host, "hud_ping") {
                let ping = self.ping.load(Relaxed);
                line.push_str(&if ping == u32::MAX { "  /  -- ms".to_owned() } else { format!("  /  {ping} ms") });
            }
            if on(host, "hud_facing") {
                let yaw = host.local_player().and_then(|player| player.entity().rotation(host)).map(|angles| angles[0]).unwrap_or(0.0);
                let facing = ["S", "SW", "W", "NW", "N", "NE", "E", "SE"][(((yaw + 22.5).rem_euclid(360.0) / 45.0).floor() as usize).min(7)];
                line.push_str(&format!("  /  {facing}"));
            }
            let pos = host.local_player().and_then(|player| player.entity().position(host)).unwrap_or([0.0; 3]);
            let coords = format!("XYZ  {}  {}  {}", pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32);
            let width = batch.text_width(&line).max(if on(host, "hud_coords") { batch.text_width(&coords) } else { 0.0 }).max(100.0) + 16.0;
            let width = width.min((w * 0.63).max(100.0));
            let height = if on(host, "hud_coords") { 43.0 } else { 31.0 };
            glass(batch, [6.0, 6.0, width, height], 5.0, GLASS2, accent_glow(accent, 0x44));
            tracked(batch, 14.0, 12.0, "CHAPEZ", accent, 0.7);
            menu::text_fit(batch, &line, [14.0, 24.0], width - 16.0, TXT);
            if on(host, "hud_coords") { menu::text_fit(batch, &coords, [14.0, 36.0], width - 16.0, TXT2); }
            if on(host, "criticals") || on(host, "killaura") || on(host, "hvh") {
                let status=self.killaura.lock().unwrap_or_else(|p|p.into_inner()).status;
                let charge=self.combat_charge(host,-2.0);
                let tag=if status==aura::Status::Cooldown {
                    format!("ОТКАТ ОРУЖИЯ {}%",(charge*100.0) as u32)
                } else {status.label().to_owned()};
                let col=if status==aura::Status::Ready {GOOD} else {TXT2};
                let ww = batch.text_width(&tag);
                batch.text(&tag, [w - ww - 6.0, 6.0], col, true);
            }
        }

        // Active module list, right side.
        let mut active: Vec<(&str, &str)> = Vec::new();
        if fc::active() {
            active.push(("Свободная камера", "U"));
        }
        for cat_i in 0..CONFIG_CAT {
            for def in mods(cat_i) {
                if on(host, def.key) && !matches!(def.key, "hud" | "modulelist" | "watermark") {
                    active.push((def.label, def.hint));
                }
            }
        }
        let mut y = if on(host, "hud") { 22.0 } else { 6.0 };
        let right = w - 6.0;
        if !on(host, "modulelist") { active.clear(); }
        active.sort_by(|left, right| batch.text_width(right.0).total_cmp(&batch.text_width(left.0)));
        let max_modules = (((h - 108.0) / 13.0).floor().max(2.0) as usize).min(12);
        let extra = active.len().saturating_sub(max_modules);
        for (name, key) in active.into_iter().take(max_modules) {
            let hint = if key == "-" { String::new() } else { format!(" {key}") };
            let nw = batch.text_width(name);
            let hw = batch.text_width(&hint);
            let bw = nw + hw + 10.0;
            let x = right - bw;
            fill_round(batch, [x, y, bw, 12.0], 3.0, 0x66000000);
            batch.fill([x, y, 1.5, 12.0], accent);
            batch.text(name, [x + 5.0, y + 2.0], TXT, false);
            if !hint.is_empty() {
                batch.text(&hint, [x + 5.0 + nw, y + 2.0], TXT3, false);
            }
            y += 13.0;
        }
        if extra > 0 {
            let text = format!("+{extra} active");
            let text_width = batch.text_width(&text);
            batch.text(&text, [right - text_width - 4.0, y + 2.0], TXT2, false);
            y += 14.0;
        }

        // Waypoints: list with distances and markers in the world.
        self.draw_waypoints(host, batch, accent, w, h);

        // Potion status: the local player's active effects and their timers.
        if on(host, "potionhud")
            && let Some(player) = host.local_player()
            && let Some(living) = host.living(player.entity())
            && let Some(effects) = living.effects(host)
        {
            for effect in effects {
                if y + 14.0 > h - 24.0 { break; }
                if effect.duration == 0 {
                    continue;
                }
                let id = effect.id.id(host);
                let short = id.rsplit(':').next().unwrap_or(id.as_str()).replace('_', " ");
                let roman = match effect.amplifier {
                    0 => String::new(),
                    1 => " II".to_owned(),
                    2 => " III".to_owned(),
                    3 => " IV".to_owned(),
                    4 => " V".to_owned(),
                    _ => format!(" {}", i32::from(effect.amplifier) + 1),
                };
                let secs = (effect.duration.saturating_add(19)) / 20;
                let timer = if effect.duration < 0 { "infinite".to_owned() } else { format!("{}:{:02}", secs / 60, secs % 60) };
                let label = format!("{short}{roman}  {timer}");
                let lw = batch.text_width(&label);
                let bw = lw + 10.0;
                let x = right - bw;
                fill_round(batch, [x, y, bw, 12.0], 3.0, 0x66000000);
                batch.fill([x, y, 1.5, 12.0], accent_glow(VIOLET, 0xcc));
                batch.text(&label, [x + 5.0, y + 2.0], TXT, false);
                y += 13.0;
            }
        }

        // Equipment icons, remaining durability and both held stacks.
        if on(host, "armorhud")
            && let Some(player) = host.local_player()
            && let Some(living) = host.living(player.entity())
        {
            let mut equipment: Vec<(&str, ItemStack)> = Vec::with_capacity(6);
            for (label, slot) in [("HEAD", EquipmentSlot::Head), ("CHEST", EquipmentSlot::Chest), ("LEGS", EquipmentSlot::Legs), ("FEET", EquipmentSlot::Feet)] {
                if let Some(stack) = living.equipment(host, slot) {
                    if stack.count() > 0 && stack.item().id(host) != "minecraft:air" { equipment.push((label, stack)); }
                }
            }
            if on(host, "armor_hands") {
                for (label, hand) in [("MAIN", Hand::Main), ("ВЫКЛ", Hand::Off)] {
                    if let Some(stack) = living.hand_item(host, hand) {
                        if stack.count() > 0 && stack.item().id(host) != "minecraft:air" { equipment.push((label, stack)); }
                    }
                }
            }
            let width = equipment.len() as f32 * 37.0;
            let x = (w - width) * 0.5;
            let top = h - 96.0;
            for (i, (label, stack)) in equipment.iter().enumerate() {
                let left = x + i as f32 * 37.0;
                fill_round(batch, [left, top, 34.0, 38.0], 4.0, GLASS2);
                let label_width = batch.text_width(label) * 0.65;
                scaled_text(batch, left + (34.0 - label_width) * 0.5, top + 3.0, label, TXT2, 0.65);
                let _ = batch.item_stack(stack, [left + 10.0, top + 11.0], 14.0);
                if let Some(maximum) = host.max_damage(stack.item()).filter(|maximum| *maximum > 0) {
                    let left_damage = maximum.saturating_sub(stack.damage());
                    let fraction = left_damage as f32 / maximum as f32;
                    let color = if fraction > 0.5 { GOOD } else if fraction > 0.2 { WARN } else { BAD };
                    bar(batch, [left + 4.0, top + 27.0, 26.0, 2.0], fraction, color);
                    let text = format!("{left_damage}/{maximum}");
                    menu::text_fit(batch, &text, [left + 3.0, top + 30.0], 28.0, TXT2);
                } else if stack.count() > 1 {
                    let text = format!("x{}", stack.count());
                    batch.text(&text, [left + 4.0, top + 28.0], TXT2, false);
                }
            }
        }

        // Keystrokes: WASD, mouse buttons and the CPS readout.
        if on(host, "keystrokes") {
            let cap = 15.0;
            let gap = 2.0;
            let bw = cap * 3.0 + gap * 2.0;
            let x = 8.0;
            let top = h - 92.0;
            let mut row = top;
            key_cap(batch, [x + cap + gap, row, cap, cap], "W", mapping_down(host, "key.forward"), accent);
            row += cap + gap;
            for (i, (label, key)) in [
                ("A", "key.left"),
                ("S", "key.back"),
                ("D", "key.right"),
            ]
            .iter()
            .enumerate()
            {
                let cx = x + i as f32 * (cap + gap);
                key_cap(batch, [cx, row, cap, cap], label, mapping_down(host, key), accent);
            }
            row += cap + gap;
            let half = (bw - gap) * 0.5;
            key_cap(
                batch,
                [x, row, half, cap],
                "LMB",
                mapping_down(host, "key.attack"),
                accent,
            );
            key_cap(
                batch,
                [x + half + gap, row, half, cap],
                "RMB",
                mapping_down(host, "key.use"),
                accent,
            );
            row += cap + gap;
            key_cap(
                batch,
                [x, row, bw, cap],
                "SPACE",
                mapping_down(host, "key.jump"),
                accent,
            );
        }

        // CPS counter.
        if on(host, "cps") {
            let [left, cright] = self.clicks.lock().unwrap_or_else(|p| p.into_inner()).counts(Instant::now());
            let text = if on(host, "keystrokes") {
                format!("{left} / {cright} CPS")
            } else {
                format!("CPS {left} / {cright}")
            };
            let tw = batch.text_width(&text);
            let ty = h - 18.0;
            fill_round(batch, [6.0, ty - 3.0, tw + 10.0, 13.0], 3.0, 0x66000000);
            batch.text(&text, [11.0, ty], TXT, false);
        }

        // ESP + tracers, all read from the shared tick snapshot.
        let esp = on(host, "esp");
        let tracers = on(host, "tracers");
        let need_ring = on(host, "visualfx") && on(host, "visualfx_ring");
        let mut snapshot = self.esp_snapshot(host);
        if let Some(cache) = snapshot.as_mut() {
            if esp || tracers {
                let limit = if tracers { 256 } else { 48 };
                let max_dist = cache.esp_range.max(cache.tracer_range);
                let mut order: Vec<usize> = cache
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.dist <= max_dist)
                    .map(|(i, _)| i)
                    .collect();
                order.sort_by(|a, b| cache.items[*b].dist.total_cmp(&cache.items[*a].dist));
                let show_box = on(host, "esp_box");
                let show_hp = on(host, "esp_hp");
                let show_name = on(host, "esp_name");
                let mut drawn = 0;
                for i in order {
                    if drawn >= limit {
                        break;
                    }
                    let item = &cache.items[i];
                    let Some(head) = host.project([item.center[0], item.max_y, item.center[2]])
                    else {
                        continue;
                    };
                    let sx = (head[0] + 1.0) * 0.5 * w;
                    let sy = (1.0 - head[1]) * 0.5 * h;
                    if sx < -80.0 || sx > w + 80.0 || sy < -80.0 || sy > h + 80.0 {
                        continue;
                    }
                    if tracers && item.player && item.dist <= cache.tracer_range {
                        tracer(batch, [w * 0.5, h], [sx, sy], accent);
                    }
                    if !esp || item.dist > cache.esp_range {
                        continue;
                    }
                    let Some(feet) = host.project([item.center[0], item.min_y, item.center[2]])
                    else {
                        continue;
                    };
                    let fx = (feet[0] + 1.0) * 0.5 * w;
                    let fy = (1.0 - feet[1]) * 0.5 * h;
                    drawn += 1;
                    let bw = (fx - sx).abs().max(8.0);
                    let bh = (fy - sy).abs().max(12.0);
                    let rect = [
                        (sx + fx) * 0.5 - bw * 0.5,
                        (sy + fy) * 0.5 - bh * 0.5,
                        bw,
                        bh,
                    ];
                    let col = if item.dist < 8.0 {
                        BAD
                    } else if item.dist < 20.0 {
                        WARN
                    } else {
                        accent
                    };
                    if show_box {
                        outline(batch, rect, accent_glow(col, 0xaa));
                        fill_round(batch, rect, 1.0, accent_glow(col, 0x0e));
                    }
                    if show_hp {
                        let bar_rect = [rect[0] - 3.0, rect[1], 2.0, rect[3]];
                        let hp = item.hp;
                        let col = if hp > 0.6 { GOOD } else if hp > 0.3 { WARN } else { BAD };
                        bar(batch, bar_rect, hp, col);
                    }
                    if show_name {
                        let tw = batch.text_width(&item.label);
                        batch.text(
                            &item.label,
                            [rect[0] + rect[2] * 0.5 - tw * 0.5, rect[1] - 10.0],
                            col,
                            true,
                        );
                    }
                }
            }

            // Target HUD: nearest to the crosshair within 8 blocks.
            if on(host, "targethud") && !fc::active() {
                if let Some((idx, dist)) = nearest_by_angle(host, cache, 8.0) {
                    let item = &cache.items[idx];
                    let center = item.center;
                    if let Some(head) = host.project([center[0], center[1] + 0.6, center[2]]) {
                        let sx = (head[0] + 1.0) * 0.5 * w;
                        let sy = (1.0 - head[1]) * 0.5 * h;
                        let hearts = on(host, "targethud_hearts");
                        let card_w = if hearts { 186.0 } else { 128.0 };
                        let card_h = if hearts { 54.0 } else { 34.0 };
                        let mut cx = sx + 14.0;
                        if cx + card_w > w - 4.0 {
                            cx = sx - card_w - 14.0;
                        }
                        cx = cx.clamp(4.0, (w - card_w - 4.0).max(4.0));
                        let cy = (sy - card_h * 0.5).clamp(4.0, (h - card_h - 4.0).max(4.0));
                        let card = [cx, cy, card_w, card_h];
                        glass(batch, card, 7.0, GLASS2, accent_glow(accent, 0x66));
                        // Accent strip along the top edge.
                        fill_round(batch, [card[0] + 7.0, card[1], card[2] - 14.0, 1.5], 0.75, accent);
                        let raw_name = if item.label.is_empty() { "target" } else { item.label.as_str() };
                        let dm = logic::meters(dist);
                        let dw = batch.text_width(&dm);
                        menu::text_fit(batch, raw_name, [card[0] + 9.0, card[1] + 7.0], card_w - dw - 22.0, TXT);
                        batch.text(&dm, [card[0] + card_w - dw - 9.0, card[1] + 7.0], TXT2, false);
                        let hp = item.hp;
                        let col = if hp > 0.6 {
                            GOOD
                        } else if hp > 0.3 {
                            WARN
                        } else {
                            BAD
                        };
                        if hearts {
                            draw_hearts(batch, card[0] + 9.0, card[1] + 24.0, 1.65, 1.3, hp, 10);
                            let points = format!("{:.1}", hp * 20.0);
                            let pw = batch.text_width(&points);
                            batch.text(&points, [card[0] + card_w - pw - 9.0, card[1] + 34.0], col, true);
                        } else {
                            bar(batch, [card[0] + 9.0, card[1] + 24.0, card[2] - 18.0, 3.0], hp, col);
                        }
                        if self.hit_flash.load(Relaxed) > 0 {
                            round_outline(batch, card, 7.0, accent);
                        }
                    }
                }
            }

            // Target ring visual FX.
            if need_ring
                && let Some((idx, _)) = nearest_by_angle(host, cache, 6.0)
            {
                let center = cache.items[idx].center;
                if let Some(head) = host.project([center[0], center[1] + 0.35, center[2]]) {
                    let sx = (head[0] + 1.0) * 0.5 * w;
                    let sy = (1.0 - head[1]) * 0.5 * h;
                    let bw = 34.0;
                    let bh = 48.0;
                    let x = sx - bw * 0.5;
                    let y = sy - bh * 0.5;
                    let l = 7.0;
                    for (cx, cy, dx, dy) in [
                        (x, y, 1.0, 1.0),
                        (x + bw, y, -1.0, 1.0),
                        (x, y + bh, 1.0, -1.0),
                        (x + bw, y + bh, -1.0, -1.0),
                    ] {
                        batch.fill([if dx > 0.0 { cx } else { cx - l }, cy - 0.75, l, 1.5], accent);
                        batch.fill([cx - 0.75, if dy > 0.0 { cy } else { cy - l }, 1.5, l], accent);
                    }
                }
            }
        }

        // Watermark.
        if on(host, "watermark") {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let mins = (secs / 60) % 60;
            let hours = (secs / 3600 + 3) % 24;
            let text = format!("CHAPEZ VISUALS  /  {hours:02}:{mins:02}");
            let tw = batch.text_width(&text);
            batch.text(&text, [w - tw - 6.0, h - 12.0], TXT3, false);
        }

        // Cool visuals: hitmarker.
        if on(host, "visualfx") && on(host, "visualfx_marker") && self.hit_flash.load(Relaxed) > 0
        {
            let cx = w * 0.5;
            let cy = h * 0.5;
            let gap = 6.0;
            let len = 5.0;
            for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let ox = cx + sx * gap;
                let oy = cy + sy * gap;
                let hx = if sx > 0.0 { ox } else { ox - len };
                let hy = if sy > 0.0 { oy } else { oy - len };
                batch.fill([hx, oy - 0.75, len, 1.5], accent);
                batch.fill([ox - 0.75, hy, 1.5, len], accent);
            }
        }
    }

    // ---- World-space rendering -------------------------------------------

    fn draw_hand(&self, host: &dyn ClientHost, event: &mut RenderHandEvent<'_, '_>) -> Flow {
        if !on(host, "sword") || event.render.hand != Hand::Main {
            return Flow::Continue;
        }
        let Some(stack) = event.render.stack else {
            return Flow::Continue;
        };
        let hover = host.hover_name(stack).to_lowercase();
        if !SWORD_ITEMS.get().is_some_and(|keys| keys.contains(&stack.item())) && !hover.contains("sword") && !hover.contains("меч") {
            return Flow::Continue;
        }
        let style = host.setting_choice("sword_style").unwrap_or(0);
        let (blade, guard, grip, tint) = match style {
            1 => (
                "minecraft:block/gold_block",
                "minecraft:block/gold_block",
                "minecraft:block/brown_concrete",
                0xffe9a3,
            ),
            2 => (
                "minecraft:block/redstone_block",
                "minecraft:block/iron_block",
                "minecraft:block/black_concrete",
                0xffb0b0,
            ),
            _ => (
                "minecraft:block/sea_lantern",
                "minecraft:block/diamond_block",
                "minecraft:block/black_concrete",
                0xd8f7ff,
            ),
        };
        let swing = event.render.swing.clamp(0.0, 1.0);
        let arc = (swing * std::f32::consts::PI).sin();
        let d = &mut *event.draw;
        d.push();
        d.translate([0.36 - arc * 0.18, -0.48 + arc * 0.08, -0.78 - arc * 0.14]);
        d.scale([0.72; 3]);
        d.rotate_about([0.0, 0.0, 1.0], -16.0 + swing * 42.0, [0.0; 3]);
        d.rotate_about([0.0, 1.0, 0.0], 10.0, [0.0; 3]);
        let blade_faces = [Some(CubeFace::new(blade)); 6];
        let guard_faces = [Some(CubeFace::new(guard)); 6];
        let grip_faces = [Some(CubeFace::new(grip)); 6];
        // Blade with a short tapered tip.
        let rendered = d.cube([-0.7, 3.4, -0.3], [0.7, 13.4, 0.3], blade_faces, tint);
        d.cube([-0.45, 13.4, -0.25], [0.45, 14.8, 0.25], blade_faces, tint);
        d.cube([-0.2, 14.8, -0.2], [0.2, 15.8, 0.2], blade_faces, tint);
        d.cube([-0.16, 4.0, -0.34], [0.16, 13.3, -0.30], guard_faces, 0xffffff);
        // Guard and grip.
        d.cube([-2.6, 2.4, -0.9], [2.6, 3.4, 0.9], guard_faces, 0xffffff);
        d.cube([-0.5, -1.0, -0.5], [0.5, 2.4, 0.5], grip_faces, 0xffffff);
        d.cube([-0.9, -1.9, -0.9], [0.9, -1.0, 0.9], guard_faces, 0xffffff);
        d.pop();
        if rendered { Flow::Cancel } else { Flow::Continue }
    }

    fn draw_world(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        self.draw_cosmetics(host, draw);
        self.draw_storage(host, draw);
        if on(host, "arrowdirection") { self.draw_arrows(host, draw); }
        let accent = acc(host);
        let now = self.tick_now();

        // Expanding impact ring left by the last critical hit.
        let fx_at = self.fx_tick.load(Relaxed);
        if fx_at != 0 && now.saturating_sub(fx_at) < 9 {
            let age = (now.saturating_sub(fx_at)) as f64;
            let x = f64::from_bits(self.fx_x.load(Relaxed));
            let y = f64::from_bits(self.fx_y.load(Relaxed));
            let z = f64::from_bits(self.fx_z.load(Relaxed));
            let radius = 0.18 + age * 0.11;
            let fade = (1.0 - age / 9.0).clamp(0.0, 1.0);
            let alpha = (fade * 230.0) as u32;
            let color = accent_glow(accent, alpha);
            let mut ring = Vec::with_capacity(28);
            for i in 0..24 {
                let a0 = i as f64 / 24.0 * std::f64::consts::TAU;
                let a1 = (i + 1) as f64 / 24.0 * std::f64::consts::TAU;
                let y = y + 0.04 + age * 0.01;
                ring.push(WorldLine::new(
                    [x + a0.cos() * radius, y, z + a0.sin() * radius],
                    [x + a1.cos() * radius, y, z + a1.sin() * radius],
                    color,
                    2.0,
                    WorldDepth::Tested,
                ));
            }
            let _ = draw.lines(&ring);
        }

        let esp3d = on(host, "esp3d");
        let tracers = on(host, "tracers");

        // Custom block overlay: the vanilla highlight was cancelled, so draw
        // our own box at the block the hook reported.
        if self.hl_on.swap(false, Relaxed) && on(host, "blockoverlay") {
            let x = self.hl_x.load(Relaxed) as f64;
            let y = self.hl_y.load(Relaxed) as f64;
            let z = self.hl_z.load(Relaxed) as f64;
            let g = 0.004;
            let (x0, y0, z0) = (x - g, y - g, z - g);
            let (x1, y1, z1) = (x + 1.0 + g, y + 1.0 + g, z + 1.0 + g);
            let corners = [
                [x0, y0, z0],
                [x1, y0, z0],
                [x1, y0, z1],
                [x0, y0, z1],
                [x0, y1, z0],
                [x1, y1, z0],
                [x1, y1, z1],
                [x0, y1, z1],
            ];
            const EDGES: [(usize, usize); 12] = [
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (4, 5),
                (5, 6),
                (6, 7),
                (7, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ];
            let color = match host.setting_choice("block_color").unwrap_or(0) {
                1 => TXT,
                2 => BAD,
                3 => GOOD,
                _ => accent,
            };
            let color = accent_glow(color, 0xe0);
            let width = f64_of(host, "block_width", 2.5).clamp(1.0, 5.0) as f32;
            let mut lines = Vec::with_capacity(12);
            for (a, b) in EDGES {
                lines.push(WorldLine::new(
                    corners[a],
                    corners[b],
                    color,
                    width,
                    WorldDepth::Tested,
                ));
            }
            let _ = draw.lines(&lines);
            let alpha = (f64_of(host, "block_fill", 12.0).clamp(0.0, 60.0) * 2.55).round() as u32;
            if alpha > 0 {
                let fill = accent_glow(color, alpha);
                let quads: Vec<WorldQuad> = [[0, 1, 2, 3], [7, 4, 5, 6], [4, 0, 1, 5], [7, 3, 2, 6], [4, 0, 3, 7], [5, 1, 2, 6]]
                    .iter().map(|face| WorldQuad::new(face.map(|i| corners[i]), fill, WorldDepth::Tested)).collect();
                let _ = draw.quads(&quads);
            }
        }

        if !esp3d && !tracers {
            return;
        }
        let snapshot = self.esp_snapshot(host);
        let Some(cache) = snapshot.as_ref() else {
            return;
        };
        // 3D boxes and bars were built with the snapshot: submit as-is.
        if esp3d {
            if !cache.lines.is_empty() {
                let _ = draw.lines(&cache.lines);
            }
            if !cache.quads.is_empty() {
                let _ = draw.quads(&cache.quads);
            }
        }
        // Tracers start at the eye, which moves every frame, so they are the
        // only per-frame geometry and stay a single small batch.
        if tracers && let Some(camera) = host.camera() {
            let eye = camera.position;
            let mut lines: Vec<WorldLine> = Vec::with_capacity(64);
            for item in &cache.items {
                if !item.player || item.dist > cache.tracer_range {
                    continue;
                }
                lines.push(WorldLine::new(
                    [eye[0], eye[1] - 0.15, eye[2]],
                    item.center,
                    accent_glow(accent, 0xcc),
                    2.0,
                    WorldDepth::ThroughWalls,
                ));
                if lines.len() >= 128 {
                    break;
                }
            }
            if !lines.is_empty() {
                let _ = draw.lines(&lines);
            }
        }
    }

    fn draw_menu(&self, host: &dyn ClientHost, batch: &mut dyn DrawContext, mouse: [f32; 2]) {
        let [w, h] = batch.size();
        self.scr_w.store(w.to_bits(), Relaxed);
        self.scr_h.store(h.to_bits(), Relaxed);
        let l = lay(w, h);
        let accent = acc(host);
        let cat = self.cat.load(Relaxed) % CATS.len() as u32;
        let list = mods(cat);
        let sel = (self.sel.load(Relaxed) as usize) % list.len();
        let module = &list[sel];

        renderer::panel(batch, [l.x, l.y, l.w, l.h], accent);
        batch.fill_gradient([l.x + 1.0, l.y + 1.0, l.w - 2.0, 32.0], accent_glow(accent, 0x24), 0x0010141e);
        fill_round(batch, [l.x + PAD, l.body_y, l.rail_w, l.body_h], 5.0, 0x48141c2a);
        fill_round(batch, [l.rx, l.body_y, l.right_w, l.body_h], 6.0, 0x651a2333);

        // Header.
        tracked(batch, l.x + PAD + 3.0, l.y + 13.0, "CHAPEZ", TXT, 1.0);
        let tx = l.x + PAD + tracked_w(batch, "CHAPEZ", 1.0) + 5.0;
        batch.text("AURORA", [tx + 3.0, l.y + 13.0], accent, false);
        if l.w > 430.0 { batch.text("HORIZON 26.3 / v3.0", [l.x + l.w - 195.0, l.y + 14.0], TXT2, false); }
        for i in 0..3 {
            let r = accent_rect(l, i);
            let c = match i {
                0 => CYAN,
                1 => VIOLET,
                _ => ACID,
            };
            let is = host.setting_choice("accent").unwrap_or(0) as usize == i;
            fill_round(batch, r, 3.5, c);
            if is {
                round_outline(batch, [r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 4.5, 0xccffffff);
            }
        }
        let close = close_rect(l);
        let hov_close = point_in(close, mouse);
        fill_round(batch, close, 3.0, if hov_close { 0x66f87171 } else { 0x14ffffff });
        round_outline(batch, close, 3.0, if hov_close { 0x99f87171 } else { LINE });
        let xw = batch.text_width("x");
        batch.text("x", [close[0] + (close[2] - xw) * 0.5, close[1] + 1.0], if hov_close { 0xffffcccc } else { TXT2 }, false);
        batch.fill([l.x + PAD, l.y + 32.0, l.w - 2.0 * PAD, 1.0], LINE);
        batch.fill([l.x + PAD, l.y + 32.0, 70.0, 1.0], accent);

        // Category rail.
        for (i, name) in CATS.iter().enumerate() {
            let r = cat_rect(l, i);
            let active = i as u32 == cat;
            let hover = point_in(r, mouse);
            if active {
                fill_round(batch, r, 4.0, accent_glow(accent, 0x22));
                batch.fill([r[0], r[1] + 3.0, 2.0, r[3] - 6.0], accent);
            } else if hover {
                fill_round(batch, r, 4.0, 0x0cffffff);
            }
            menu::text_fit(batch, name, [r[0] + 8.0, r[1] + (r[3] - 8.0) * 0.5], r[2] - 14.0, if active { TXT } else { TXT2 });
        }

        // Category hint under the rail.
        let hint_y = cat_rect(l, CATS.len() - 1)[1] + 34.0;
        if hint_y + 40.0 < l.y + l.h - 14.0 {
            batch.text("ALT / ESC", [l.x + PAD + 8.0, hint_y], TXT3, false);
            batch.text("Закрыть меню", [l.x + PAD + 8.0, hint_y + 12.0], TXT2, false);
            batch.text("Прокрутка колёсиком", [l.x + PAD + 8.0, hint_y + 32.0], TXT3, false);
            if hint_y + 78.0 < l.body_y + l.body_h {
                let enabled=list.iter().filter(|m|self.module_on(host,m.key)).count();
                let card=[l.x+PAD+5.0,hint_y+50.0,l.rail_w-10.0,25.0];
                fill_round(batch,card,4.0,accent_glow(accent,0x14));
                menu::text_fit(batch,&format!("Активно: {enabled} / {}",list.len()),
                    [card[0]+6.0,card[1]+9.0],card[2]-12.0,accent);
            }
        }

        // Module list + divider.
        let cx = l.center_x;
        batch.fill([cx - GAP * 0.5, l.body_y, 1.0, l.body_h], LINE);
        batch.text(CATS[cat as usize], [cx + 5.0, l.body_y + 5.0], TXT2, false);
        let count = format!("{}", list.len());
        let count_w = batch.text_width(&count);
        batch.text(&count, [cx + l.center_w - count_w - 9.0, l.body_y + 5.0], accent, false);
        let start = (self.list_scroll.load(Relaxed) as usize).min(list.len().saturating_sub(visible_rows(l)));
        self.list_scroll.store(start as u32, Relaxed);
        for (i, def) in list.iter().enumerate().skip(start).take(visible_rows(l)) {
            let r = row_rect(l, i - start);
            let selected = i == sel;
            let hover = point_in(r, mouse);
            fill_round(batch,r,4.0,0x261c2b40);
            if selected {
                fill_round(batch, r, 4.0, accent_glow(accent, 0x2c));
                round_outline(batch,r,4.0,accent_glow(accent,0x45));
                batch.fill([r[0], r[1] + 3.0, 2.0, r[3] - 6.0], accent);
            } else if hover {
                fill_round(batch, r, 4.0, 0x0bffffff);
            }
            let enabled = self.module_on(host, def.key);
            let is_action = cat == CONFIG_CAT || def.key == "sdk_info";
            menu::text_fit(batch, def.label, [r[0] + 8.0, r[1] + 8.0], r[2] - if is_action { 22.0 } else { 42.0 }, if selected || enabled { TXT } else { TXT2 });
            if is_action {
                batch.text(">", [r[0] + r[2] - 14.0, r[1] + 8.0], if selected { accent } else { TXT3 }, false);
            } else { self.ui_switch(batch, row_switch(l, r), def.key, enabled, accent); }
        }
        menu::scrollbar(batch, [cx + l.center_w - 2.0, l.body_y + 20.0, 2.0, l.body_h - 24.0], start, list.len(), visible_rows(l), accent);

        // Right panel.
        batch.fill([l.rx - GAP * 0.5, l.body_y, 1.0, l.body_h], LINE);
        let is_action = cat == CONFIG_CAT || module.key == "sdk_info";
        menu::text_fit(batch, module.label, [l.rx + 10.0, l.body_y + 6.0], l.right_w - if is_action { 20.0 } else { 55.0 }, TXT);
        let status = if is_action { "ПОДРОБНОСТИ" } else if self.module_on(host, module.key) { "ВКЛЮЧЕНО" } else { "ВЫКЛЮЧЕНО" };
        batch.text(status, [l.rx + 10.0, l.body_y + 20.0], if self.module_on(host, module.key) { accent } else { TXT3 }, false);
        if !is_action { self.ui_switch(batch, big_switch(l), module.key, self.module_on(host, module.key), accent); }
        let preview = module.key == "xhair";
        let desc_width = l.right_w - if preview { 68.0 } else { 20.0 };
        let clipped = batch.push_clip([l.rx + 8.0, l.body_y + 32.0, desc_width, 34.0]).is_ok();
        wrapped_text(batch, module_description(module.key), [l.rx + 10.0, l.body_y + 34.0], desc_width - 2.0, TXT2, 3);
        if clipped { let _ = batch.pop_clip(); }
        if preview {
            let rect = [l.rx + l.right_w - 48.0, l.body_y + 32.0, 38.0, 34.0];
            fill_round(batch, rect, 4.0, 0xff0b1019);
            let clipped = batch.push_clip(rect).is_ok();
            draw_crosshair(batch, [rect[0] + 19.0, rect[1] + 17.0], host, 0.0);
            if clipped { let _ = batch.pop_clip(); }
        }

        let ctls = controls(module.key);
        let ctl_start = (self.ctl_scroll.load(Relaxed) as usize).min(ctls.len().saturating_sub(visible_controls(l)));
        self.ctl_scroll.store(ctl_start as u32, Relaxed);
        let clipped = batch.push_clip(ctl_area(l)).is_ok();
        for (i, ctl) in ctls.iter().enumerate().skip(ctl_start).take(visible_controls(l)) {
            let y = ctl_y(l, i - ctl_start);
            let row = [l.rx + 8.0, y, l.right_w - 16.0, CTL_STEP - 2.0];
            let hover = point_in(row, mouse);
            let focused = self.ctl_sel.load(Relaxed) as usize == i;
            if hover || focused { fill_round(batch, row, 3.0, if hover { GLASS3 } else { 0x0cffffff }); }
            match ctl {
                Ctl::Toggle(k, label) => {
                    menu::text_fit(batch, label, [l.rx + 11.0, y + 9.0], l.right_w - 55.0, TXT2);
                    self.ui_switch(batch, [l.rx + l.right_w - 36.0, y + 8.0, 22.0, 10.0], k, on(host, k), accent);
                }
                Ctl::Slider(k, label, min, max, step) => {
                    let value = f64_of(host, k, *min);
                    let f = (((value - min) / (max - min)) as f32).clamp(0.0, 1.0);
                    menu::text_fit(batch, label, [l.rx + 11.0, y + 3.0], l.right_w - 62.0, if hover { TXT } else { TXT2 });
                    let vt = fmt_step(value, *step);
                    let vw = batch.text_width(&vt);
                    batch.text(&vt, [l.rx + l.right_w - 11.0 - vw, y + 3.0], accent, false);
                    slider(batch, ctl_slider(l, i - ctl_start), f, accent, hover || self.drag.load(Relaxed) == i as i32);
                }
                Ctl::Choice(k, label, options) => {
                    menu::text_fit(batch, label, [l.rx + 11.0, y + 2.0], l.right_w - 22.0, TXT2);
                    let cur = host.setting_choice(k).unwrap_or(0) as usize;
                    let r = [l.rx + 11.0, y + 13.0, l.right_w - 22.0, 13.0];
                    fill_round(batch, r, 3.0, accent_glow(accent, 0x18));
                    batch.text("<", [r[0] + 3.0, r[1] + 2.0], TXT2, false);
                    batch.text(">", [r[0] + r[2] - 8.0, r[1] + 2.0], TXT2, false);
                    let option = options[cur.min(options.len().saturating_sub(1))];
                    let tw = batch.text_width(option).min(r[2] - 24.0);
                    menu::text_fit(batch, option, [r[0] + (r[2] - tw) * 0.5, r[1] + 2.0], r[2] - 24.0, accent);
                }
                Ctl::Button(label) => {
                    let r = [l.rx + 10.0, y + 2.0, l.right_w - 20.0, 18.0];
                    fill_round(
                        batch,
                        r,
                        4.0,
                        if hover { accent_glow(accent, 0x38) } else { accent_glow(accent, 0x22) },
                    );
                    round_outline(batch, r, 4.0, accent_glow(accent, 0x88));
                    let tw = batch.text_width(label);
                    menu::text_fit(batch, label, [r[0] + ((r[2] - tw) * 0.5).max(3.0), y + 6.0], r[2] - 6.0, accent);
                }
                Ctl::Info(label, detail) => {
                    menu::text_fit(batch, label, [l.rx + 11.0, y + 3.0], l.right_w - 22.0, TXT);
                    menu::text_fit(batch, detail, [l.rx + 11.0, y + 16.0], l.right_w - 22.0, if i < 2 { GOOD } else { WARN });
                }
            }
        }
        if ctls.is_empty() { wrapped_text(batch, "Готово. Включите функцию или сохраните настройки в профиле.", [l.rx + 11.0, ctl_area(l)[1] + 4.0], l.right_w - 22.0, TXT3, 4); }
        if clipped { let _ = batch.pop_clip(); }
        menu::scrollbar(batch, [l.rx + l.right_w - 3.0, ctl_area(l)[1], 2.0, ctl_area(l)[3]], ctl_start, ctls.len(), visible_controls(l), accent);

        // Config feedback, shown under the controls of the CONFIGS category.
        if cat == CONFIG_CAT {
            let msg = self
                .config_msg
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            if !msg.is_empty() {
                let y = ctl_area(l)[1] + ctls.len() as f32 * CTL_STEP + 4.0;
                let clipped = batch.push_clip([l.rx + 8.0, y, l.right_w - 16.0, (l.body_y + l.body_h - y).max(0.0)]).is_ok();
                wrapped_text(batch, &msg, [l.rx + 11.0, y], l.right_w - 22.0, accent, 4);
                if clipped { let _ = batch.pop_clip(); }
            }
        }

        // Footer.
        let fy = l.y + l.h - 11.0;
        batch.fill([l.x + PAD, fy - 4.0, l.w - 2.0 * PAD, 1.0], LINE);
        let hint = "ALT закрыть   TAB раздел   ↑/↓ функция   PGUP/PGDN настройка   Колёсико прокрутка";
        let hw = batch.text_width(hint);
        if hw < l.w - 2.0 * PAD {
            batch.text(hint, [l.x + (l.w - hw) * 0.5, fy], TXT3, false);
        } else {
            menu::text_fit(batch, "ALT закрыть / TAB раздел / Колёсико прокрутка", [l.x + PAD, fy], l.w - 2.0 * PAD, TXT2);
        }
        let _ = (accent, sel);
    }
}

fn tracer(batch: &mut dyn DrawContext, from: [f32; 2], to: [f32; 2], accent: u32) {
    let steps = 24;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let x0 = from[0] + (to[0] - from[0]) * t0;
        let y0 = from[1] + (to[1] - from[1]) * t0;
        let x1 = from[0] + (to[0] - from[0]) * t1;
        let y1 = from[1] + (to[1] - from[1]) * t1;
        let a = (0.55 * (1.0 - t0) + 0.06).clamp(0.0, 1.0);
        let argb = accent_glow(accent, (a * 255.0) as u32);
        batch.fill([x0.min(x1), y0.min(y1), (x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0)], argb);
    }
}

// ---- Freecam glue --------------------------------------------------------

fn settings(host: &dyn ClientHost) -> fc::Settings {
    fc::Settings::new(
        host.setting_bool("noclip").unwrap_or(true),
        host.setting_f64("speed").unwrap_or(fc::DEFAULT_SPEED),
    )
}

fn enter_freecam(host: &mut dyn ClientHost) {
    if let Some(previous) = perspective::stop() { host.set_camera_type(VIEWS[usize::from(previous).min(2)]); }
    let Some(camera) = host.camera() else { return };
    let view = VIEWS
        .iter()
        .position(|v| *v == host.camera_type())
        .unwrap_or(0) as u8;
    fc::set_settings(settings(host));
    fc::start(camera.position, camera.yaw, camera.pitch, view);
    host.set_camera_type(CameraType::ThirdPersonBack);
}

fn exit_freecam(host: &mut dyn ClientHost) {
    if let Some(view) = fc::stop() {
        host.set_camera_type(VIEWS[usize::from(view).min(VIEWS.len() - 1)]);
    }
}

fn toggle_freecam(host: &mut dyn ClientHost) {
    if fc::active() {
        exit_freecam(host);
    } else {
        enter_freecam(host);
    }
}

#[path = "__horizon_entry.rs"]
mod __horizon_entry;
