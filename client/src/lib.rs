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
    RenderLevelStageEvent, RenderLivingPreEvent,
    ScreenCharTypedPreEvent, ScreenClosingEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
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
static PK_ASH: OnceLock<ParticleKey> = OnceLock::new();
static PK_WHITE_ASH: OnceLock<ParticleKey> = OnceLock::new();
static PK_SMOKE: OnceLock<ParticleKey> = OnceLock::new();
static PK_LARGE_SMOKE: OnceLock<ParticleKey> = OnceLock::new();
static PK_EXPLOSION: OnceLock<ParticleKey> = OnceLock::new();
static PK_EXPLOSION_EMITTER: OnceLock<ParticleKey> = OnceLock::new();
static PK_FIREWORK: OnceLock<ParticleKey> = OnceLock::new();
static PK_FLASH: OnceLock<ParticleKey> = OnceLock::new();
static PK_POOF: OnceLock<ParticleKey> = OnceLock::new();
static PK_DUST_TRANSITION: OnceLock<ParticleKey> = OnceLock::new();
static PK_FLAME: OnceLock<ParticleKey> = OnceLock::new();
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

// ---- Enhanced Glassmorphism Palette -----------------------------------
const GLASS_BG: u32 = 0xd80d1117;
const GLASS_LIGHT: u32 = 0xe8182030;
const GLASS_MID: u32 = 0xd0202a3c;
// Older menu code still refers to the numbered glass shades.
#[allow(dead_code)]
const GLASS1: u32 = GLASS_BG;
#[allow(dead_code)]
const GLASS2: u32 = GLASS_LIGHT;
#[allow(dead_code)]
const GLASS3: u32 = GLASS_MID;
const GLASS_DARK: u32 = 0xc0151820;
const GLASS_HOVER: u32 = 0xf0252d38;
const GLASS_ACTIVE: u32 = 0xf8303a46;

// Glass borders & accents
const BORDER_LIGHT: u32 = 0x20ffffff;
const BORDER_MID: u32 = 0x1effffff;
const BORDER_GLOW: u32 = 0x0effffff;

// Enhanced typography
const TXT: u32 = 0xfff0f4f9;
const TXT_PRIMARY: u32 = 0xffe8ecf2;
const TXT_SECONDARY: u32 = 0xffa0aab8;
const TXT_TERTIARY: u32 = 0xff6b7684;
const TXT_DISABLED: u32 = 0xff4a5262;
// Older menu code still refers to the numbered text shades.
#[allow(dead_code)]
const TXT2: u32 = TXT_SECONDARY;
#[allow(dead_code)]
const TXT3: u32 = TXT_TERTIARY;

// Status colors with glow
const GOOD: u32 = 0xff4ade80;
const WARN: u32 = 0xfffbbf24;
const BAD: u32 = 0xfff87171;
const INFO: u32 = 0xff3b82f6;

// Accent colors
const CYAN: u32 = 0xff22d3ee;
const CYAN_LIGHT: u32 = 0xff67e8f9;
const CYAN_DARK: u32 = 0xff06b6d4;

const VIOLET: u32 = 0xffa78bfa;
const VIOLET_LIGHT: u32 = 0xffc4b5fd;
const VIOLET_DARK: u32 = 0xff8b5cf6;

const ACID: u32 = 0xffa3e635;
const ACID_LIGHT: u32 = 0xffbef264;
const ACID_DARK: u32 = 0xff84cc16;

// Semantic colors
const SUCCESS: u32 = 0xff10b981;
const ERROR: u32 = 0xffef4444;
const WARNING: u32 = 0xfff59e0b;
const PRIMARY: u32 = 0xff06b6d4;

const LINE: u32 = 0x0fffffff;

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
const ESP_NAMETAGS: u32 = 16;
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

/// Ticks a Hit Color flash lasts.
const HIT_FX_TICKS: u32 = 8;
/// Ticks the procedural Kill FX explosion and ash heap last.
const DYING_FX_TICKS: u32 = 44;
/// How long each Kill Effects style's procedural geometry lasts.
const KILL_EVENT_TICKS: [u32; 6] = [13, 16, 16, 24, 24, 44];
/// Ticks the dynamite rocket flies before its warhead goes off.
const ROCKET_FLIGHT_TICKS: u32 = 12;
const HITCOLOR_MODES: &[&str] = &["ЦВЕТ", "ГРАДИЕНТ", "RGB"];
const KILL_EFFECT_STYLES: &[&str] = &["МОЛНИЯ", "ВЗРЫВ", "САЛЮТ", "ОБЛАКО", "ПРЕДМЕТЫ", "РАКЕТА"];
const PARTICLE_STYLES: &[&str] = &["КРИТ", "ЧАРЫ", "ИСКРЫ", "ПЫЛЬ", "ГРАДИЕНТ"];
const PARTICLE_COLOR_MODES: &[&str] = &["ОСНОВНОЙ", "СВОЙ ЦВЕТ", "РАДУГА"];

/// Box edges by corner index, matching the corner order used by `box_quads`
/// and the ESP fill (`[x0y0z0, x1y0z0, x1y0z1, x0y0z1, x0y1z0, x1y1z0, x1y1z1, x0y1z1]`).
const BOX_EDGES: [(usize, usize); 12] = [
    (0, 1), (1, 2), (2, 3), (3, 0),
    (4, 5), (5, 6), (6, 7), (7, 4),
    (0, 4), (1, 5), (2, 6), (3, 7),
];

/// An entity tracked for the TNT fuse or end-crystal lifetime timers.
#[derive(Clone, Copy)]
struct TrackedTimer {
    id: u32,
    since: u32,
    crystal: bool,
    pos: [f64; 3],
}

#[derive(Clone, Copy)]
struct HitFx {
    entity: u32,
    started: u32,
    seed: u32,
    min: [f64; 3],
    max: [f64; 3],
}

/// A Kill Effects burst kept around so the world pass can give it procedural
/// geometry (lightning, fireball, firework rays, cloud puffs or shards).
#[derive(Clone, Copy)]
struct KillEvent {
    style: u8,
    at: [f64; 3],
    started: u32,
    seed: u32,
    accent: [f32; 3],
    /// Set once the rocket-style warhead has spawned its impact particles.
    impacted: bool,
}

/// A living entity that is dying: its vanilla body is hidden and this record
/// drives the procedural explosion, smoke and ash heap.
#[derive(Clone, Copy)]
struct DyingBody {
    id: u32,
    at: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    started: u32,
    seed: u32,
    effect_done: bool,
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
    // Multi-column ClickGUI state.
    col_scroll: Mutex<[u32; 5]>,
    collapsed: Mutex<[bool; 5]>,
    expanded: Mutex<Option<&'static str>>,
    search: Mutex<String>,
    search_focus: AtomicBool,
    settings_open: AtomicBool,
    settings_scroll: AtomicU32,
    toast: Mutex<Option<(String, Instant)>>,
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
    // Visual effects: hit flashes, pending hits from the render hook, kill
    // effect events and dying bodies.
    hit_fx: Mutex<Vec<HitFx>>,
    pending_hits: Mutex<Vec<(u32, u32)>>,
    kill_events: Mutex<Vec<KillEvent>>,
    dying: Mutex<Vec<DyingBody>>,
    // Visual state.
    local_hp: AtomicU32,
    timer_entities: Mutex<Vec<TrackedTimer>>,
    pearl_item: OnceLock<ItemKey>,
    breadcrumbs: Mutex<Vec<[f64; 3]>>,
    // Custom title screen and the offline account manager.
    acct_loaded: AtomicBool,
    acct_open: AtomicBool,
    acct_focus: AtomicBool,
    acct_input: Mutex<String>,
    /// Account nickname saved by the manager: applied on the fly, without a relaunch.
    live_nick: Mutex<String>,
    acct_skin: AtomicU32,
    acct_msg: Mutex<String>,
    acct_msg_good: AtomicBool,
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
static RENDER_MODS: [ModDef; 33] = [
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
    ModDef { key: "glassblock", label: "Стекло блока", hint: "-" },
    ModDef { key: "glow", label: "Светящиеся контуры", hint: "-" },
    ModDef { key: "lowfire", label: "Низкий огонь", hint: "-" },
    ModDef { key: "clearwater", label: "Прозрачная вода", hint: "-" },
    ModDef { key: "clearlava", label: "Без тумана лавы", hint: "-" },
    ModDef { key: "guiblur", label: "Размытие меню", hint: "-" },
    ModDef { key: "particles", label: "Частицы удара", hint: "-" },
    ModDef { key: "killeffect", label: "Эффекты убийства", hint: "-" },
    ModDef { key: "hitcolor", label: "Hit Color", hint: "-" },
    ModDef { key: "killfx", label: "Kill FX", hint: "-" },
    ModDef { key: "trails", label: "Следы", hint: "-" },
    ModDef { key: "cosmetics", label: "Плащ и крылья", hint: "-" },
    ModDef { key: "tnttimer", label: "Таймер TNT", hint: "-" },
    ModDef { key: "crystaltimer", label: "Таймер кристаллов", hint: "-" },
    ModDef { key: "pearlprediction", label: "Траектория жемчуга", hint: "-" },
    ModDef { key: "nametags", label: "Имена через стены", hint: "-" },
    ModDef { key: "chams", label: "Подсветка через стены", hint: "-" },
    ModDef { key: "breadcrumbs", label: "Следы пути", hint: "-" },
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

/// Read three 0..255 colour sliders as float RGB in 0..1.
fn rgb255(host: &dyn ClientHost, r: &str, g: &str, b: &str, defaults: [f32; 3]) -> [f32; 3] {
    [
        (f64_of(host, r, f64::from(defaults[0])) / 255.0).clamp(0.0, 1.0) as f32,
        (f64_of(host, g, f64::from(defaults[1])) / 255.0).clamp(0.0, 1.0) as f32,
        (f64_of(host, b, f64::from(defaults[2])) / 255.0).clamp(0.0, 1.0) as f32,
    ]
}

fn accent_rgb(host: &dyn ClientHost) -> [f32; 3] {
    let c = acc(host);
    [
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
    ]
}

/// Colours for one particle of the hit burst: the accent pair, the custom
/// pair, or a rainbow slice. Sharpness bursts shift towards violet/cyan and
/// swap the gradient direction.
fn particle_colors(host: &dyn ClientHost, now: u32, i: u32, sharpness: bool) -> ([f32; 3], [f32; 3]) {
    let mode = host.setting_choice("particle_color_mode").unwrap_or(0);
    let (mut a, mut b) = match mode {
        1 => (
            rgb255(host, "particle_r", "particle_g", "particle_b", [90.0, 200.0, 255.0]),
            rgb255(host, "particle_r2", "particle_g2", "particle_b2", [185.0, 110.0, 255.0]),
        ),
        2 => {
            let t = now as f32 * 0.03 + i as f32 * 0.07;
            (visuals::hue_rgb(t), visuals::hue_rgb(t + 0.22))
        }
        _ => {
            let accent = accent_rgb(host);
            (accent, visuals::mix_rgb(accent, [1.0, 1.0, 1.0], 0.6))
        }
    };
    if sharpness {
        a = visuals::mix_rgb(a, [0.78, 0.62, 1.0], 0.3);
        b = visuals::mix_rgb(b, [0.55, 0.85, 1.0], 0.3);
        std::mem::swap(&mut a, &mut b);
    }
    (a, b)
}

/// Hit Color palette as `(bottom, top, opacity)` for the current tick.
fn hitcolor_palette(host: &dyn ClientHost, now: u32, seed: u32) -> ([f32; 3], [f32; 3], f32) {
    let mode = host.setting_choice("hitcolor_mode").unwrap_or(0);
    let alpha = (f64_of(host, "hitcolor_alpha", 60.0).clamp(5.0, 100.0) / 100.0) as f32;
    let c1 = rgb255(host, "hitcolor_r", "hitcolor_g", "hitcolor_b", [255.0, 45.0, 140.0]);
    let c2 = rgb255(host, "hitcolor_r2", "hitcolor_g2", "hitcolor_b2", [90.0, 200.0, 255.0]);
    match mode {
        1 => (c1, c2, alpha),
        2 => {
            let t = now as f32 * 0.035 + seed as f32 * 0.11;
            (visuals::hue_rgb(t), visuals::hue_rgb(t + 0.16), alpha)
        }
        _ => (c1, visuals::mix_rgb(c1, [1.0, 1.0, 1.0], 0.35), alpha),
    }
}

fn spawn_particle(host: &mut dyn ClientHost, key: &OnceLock<ParticleKey>, pos: [f64; 3], vel: [f64; 3]) {
    if let Some(key) = key.get() {
        let _ = host.add_particle(&ParticleOptions::simple(*key), pos, vel);
    }
}

/// Launch point of the Kill Effects "РАКЕТА" style: high in the sky off to
/// one side, so the rocket dives diagonally onto the target.
fn rocket_start(at: [f64; 3], seed: u32) -> [f64; 3] {
    let side = if seed & 1 == 0 { 1.0 } else { -1.0 };
    [
        at[0] + side * 4.4,
        at[1] + 6.8,
        at[2] - side * 2.6,
    ]
}

/// Whether the held weapon has the Sharpness enchantment: through its
/// `minecraft:damage` effect component, with a name/tooltip fallback.
fn weapon_has_sharpness(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    let resource = mod_api::ItemResource::of(stack);
    if let Some(effect) = mod_api::EnchantmentEffect::new("minecraft:damage")
        && resource.has_enchantment_effect(host, effect)
    {
        return true;
    }
    let name = host.hover_name(stack).to_lowercase();
    if name.contains("sharpness") || name.contains("острота") {
        return true;
    }
    let Some(lines) = resource.tooltip(host, false, false) else {
        return false;
    };
    let mut plain = String::new();
    for line in &lines {
        if let mod_api::TooltipElement::Text(text, _) = line {
            text_literals(text, &mut plain);
            plain.push('\n');
        }
    }
    let plain = plain.to_lowercase();
    plain.contains("sharpness") || plain.contains("острота")
}

fn text_literals(text: &Text, out: &mut String) {
    if let mod_api::text::TextContent::Literal(content) = &text.content {
        out.push_str(content);
    }
    for child in &text.children {
        text_literals(child, out);
    }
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
    "automine_return", "automine_bridge", "automine_smooth",
    "tnttimer", "crystaltimer", "pearlprediction", "nametags", "chams", "breadcrumbs", "ka_v6_crit",
    "killaura", "hvh", "hvh_crits", "hvh_spin", "hvh_bhop", "hvh_speedhack",
    "fullrange", "mace", "criticals", "reach_on", "sprint", "spider",
    "safewalk", "scaffold", "bridge_walk", "housebuilder", "fly", "fly_air", "speedhack", "esp", "esp3d",
    "tracers", "targethud", "targethud_hearts", "autotool", "waypoints", "hitsound", "watermark", "hud", "esp_box", "esp_hp",
    "esp_name", "esp3d_fill", "esp3d_hp", "sword", "critfx", "critfx_ring",
    "visualfx", "visualfx_marker", "visualfx_ring", "noclip", "chatspam", "fpsboost",
    "zoom", "staticfov", "clearfog", "xhair", "blockoverlay", "glassblock", "glass_edges", "glass_through", "glass_shimmer", "trails", "keystrokes",
    "cps", "potionhud", "killeffect", "hitcolor", "killfx", "particle_crit", "particle_sharpness", "glow", "lowfire", "clearwater", "armorhud",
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
    "block_width", "block_fill", "glass_alpha", "glass_width", "particle_mult", "particle_scale", "freelook_distance",
    "particle_r", "particle_g", "particle_b", "particle_r2", "particle_g2", "particle_b2",
    "hitcolor_r", "hitcolor_g", "hitcolor_b", "hitcolor_r2", "hitcolor_g2", "hitcolor_b2",
    "hitcolor_alpha",
    "automine_target",
];
const CFG_CHOICES: &[&str] = &["sword_style", "accent", "esp_targets", "xhair_style", "killeffect_style", "trail_style", "cosmetic_style", "xhair_color", "block_color", "glass_color", "particle_style", "particle_color_mode", "hitcolor_mode", "nick_style", "ka_version", "scaffold_ver", "automine_trigger", "nametags_targets"];

/// Values every built-in default setting sits at. `preset_reset` writes these
/// back so a reset really returns the mod to a fresh install.
const CFG_DEFAULTS: &[(&str, &str)] = &[
    ("chestfinder", "false"), ("chest_radius", "1000"),
    ("bridge_walk", "true"), ("build_rate", "20"),
    ("scaffold_ver", "1"), ("scaffold_cps", "14"), ("scaffold_noise", "1.5"),
    ("autotool", "false"), ("waypoints", "true"), ("targethud_hearts", "true"),
    ("automine_return", "true"), ("automine_bridge", "true"), ("automine_smooth", "true"),
    ("automine_trigger", "0"), ("automine_target", "16"),
    ("hvh_crits", "true"), ("hvh_spin", "true"), ("hvh_bhop", "true"),
    ("hvh_speedhack", "true"), ("fly_air", "true"), ("hitsound", "true"),
    ("watermark", "true"), ("hud", "true"), ("esp_box", "true"),
    ("esp_hp", "true"), ("esp_name", "true"), ("esp3d_fill", "true"),
    ("esp3d_hp", "true"), ("sword", "true"), ("critfx", "true"),
    ("critfx_ring", "true"), ("visualfx", "true"), ("visualfx_marker", "true"),
    ("visualfx_ring", "true"), ("noclip", "true"),
    ("ka_range", "3.0"), ("ka_speed", "40"),
    ("ka_version", "0"), ("ka_noise", "2.5"), ("ka_cps", "10"), ("ka_v6_crit", "true"),
    ("nametags_targets", "0"),
    ("hvh_range", "4.5"), ("hvh_radius", "2.4"), ("hvh_speed", "90"),
    ("hvh_cps", "14"), ("crit_range", "3.0"), ("mace_range", "16"),
    ("mace_cps", "14"), ("chat_rate", "4"), ("esp_range", "32"),
    ("esp3d_range", "48"), ("fly_speed", "2.2"), ("speed_mult", "1.45"),
    ("critfx_count", "12"), ("hs_volume", "0.7"), ("hs_pitch", "1.0"),
    ("fr_range", "32"), ("fr_height", "4.0"), ("reach", "4.0"),
    ("tracer_range", "128"), ("fpsboost", "false"),
    ("zoom", "true"), ("staticfov", "false"), ("clearfog", "false"), ("xhair", "false"),
    ("blockoverlay", "false"), ("trails", "false"), ("keystrokes", "false"),
    ("glassblock", "true"), ("glass_color", "0"), ("glass_alpha", "16"),
    ("glass_width", "2"), ("glass_edges", "true"), ("glass_through", "true"), ("glass_shimmer", "true"),
    ("cps", "false"), ("potionhud", "false"), ("killeffect", "true"),
    ("hitcolor", "true"), ("killfx", "true"),
    ("particle_crit", "true"), ("particle_sharpness", "true"),
    ("zoom_factor", "3.0"), ("fov_lock", "70"), ("xhair_size", "4"), ("esp_targets", "0"),
    ("glow", "false"), ("lowfire", "false"), ("clearwater", "false"), ("armorhud", "false"),
    ("xhair_gap", "2"), ("xhair_style", "0"),
    ("killeffect_style", "0"), ("trail_style", "0"),
    ("cosmetics", "false"), ("cosmetic_style", "0"),
    ("sword_style", "0"),
    ("speed", "1.0"), ("accent", "0"),
    ("freelook", "false"), ("clearlava", "false"), ("guiblur", "true"),
    ("nickswitcher", "false"), ("nick_style", "0"),
    ("particles", "true"), ("modulelist", "true"), ("scoreboard", "false"),
    ("xhair_outline", "true"), ("xhair_dot", "true"), ("xhair_dynamic", "true"),
    ("hud_ping", "true"), ("hud_coords", "true"), ("hud_facing", "true"),
    ("armor_hands", "true"), ("trail_moving", "true"),
    ("xhair_width", "1"), ("xhair_r", "255"), ("xhair_g", "255"), ("xhair_b", "255"),
    ("xhair_alpha", "100"), ("xhair_color", "0"), ("block_color", "0"),
    ("block_width", "2.5"), ("block_fill", "12"),
    ("particle_mult", "2"), ("particle_scale", "0.8"), ("particle_style", "0"),
    ("particle_color_mode", "0"),
    ("particle_r", "90"), ("particle_g", "200"), ("particle_b", "255"),
    ("particle_r2", "185"), ("particle_g2", "110"), ("particle_b2", "255"),
    ("hitcolor_mode", "0"),
    ("hitcolor_r", "255"), ("hitcolor_g", "45"), ("hitcolor_b", "140"),
    ("hitcolor_r2", "90"), ("hitcolor_g2", "200"), ("hitcolor_b2", "255"),
    ("hitcolor_alpha", "60"),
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
            for key in ["hud", "modulelist", "xhair", "keystrokes", "cps", "armorhud", "potionhud", "lowfire", "clearwater", "guiblur", "blockoverlay", "particles", "killeffect", "hitcolor", "killfx", "particle_crit", "particle_sharpness"] {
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
            Ctl::Choice("ka_version", "ВЕРСИЯ", &["V2: КРИТ", "V3: ОБХОД", "V5: BEDWARS", "V6: ПРЕДИКТ", "V6: ФАНТАЙМ"]),
            Ctl::Slider("ka_speed", "СКОРОСТЬ НАВЕДЕНИЯ", 1.0, 100.0, 1.0),
            Ctl::Slider("ka_noise", "РАЗБРОС V3/V6 (°)", 0.0, 10.0, 0.5),
            Ctl::Slider("ka_cps", "CPS V3/V5", 1.0, 20.0, 1.0),
            Ctl::Toggle("ka_v6_crit", "КРИТЫ V6"),
            Ctl::Info("V6 ПРЕДИКТ", "Обходит стену: над стеной или через её конец"),
            Ctl::Info("V6 ФАНТАЙМ", "Шум прицела и ближайшая видимая точка хитбокса"),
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
        "automine" => vec![
            Ctl::Toggle("automine_return", "RETURN HOME"),
            Ctl::Choice("automine_trigger", "RETURN TRIGGER", &["ИНВЕНТАРЬ", "ПРОЧНОСТЬ", "АЛМАЗЫ"]),
            Ctl::Slider("automine_target", "АЛМАЗОВ ДО ВОЗВРАТА", 1.0, 64.0, 1.0),
            Ctl::Toggle("automine_bridge", "SMART BRIDGING"),
            Ctl::Toggle("automine_smooth", "SMOOTH MOVEMENT"),
            Ctl::Info("ЦИКЛ", "Точка старта запоминается при включении"),
        ],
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
        "glassblock" => vec![
            Ctl::Choice("glass_color", "ЦВЕТ", &["ОСНОВНОЙ", "БЕЛЫЙ", "ЛЕДЯНОЙ", "ФИОЛЕТОВЫЙ"]),
            Ctl::Slider("glass_alpha", "ЗАЛИВКА %", 4.0, 40.0, 1.0),
            Ctl::Slider("glass_width", "ТОЛЩИНА", 1.0, 5.0, 0.5),
            Ctl::Toggle("glass_edges", "СВЕТЯЩИЕСЯ КРАЯ"),
            Ctl::Toggle("glass_through", "СКВОЗЬ СТЕНЫ"),
            Ctl::Toggle("glass_shimmer", "БЛИК"),
            Ctl::Info("СТЕКЛО", "Грани и контур блока под прицелом"),
        ],
        "particles" => vec![
            Ctl::Choice("particle_style", "СТИЛЬ", PARTICLE_STYLES),
            Ctl::Choice("particle_color_mode", "ЦВЕТ", PARTICLE_COLOR_MODES),
            Ctl::Slider("particle_mult", "МНОЖИТЕЛЬ", 1.0, 5.0, 0.5),
            Ctl::Slider("particle_scale", "РАЗМЕР", 0.2, 2.0, 0.1),
            Ctl::Toggle("particle_crit", "ЧАСТИЦЫ КРИТА"),
            Ctl::Toggle("particle_sharpness", "ЧАСТИЦЫ ОСТРОТЫ"),
            Ctl::Slider("particle_r", "КРАСНЫЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("particle_g", "ЗЕЛЁНЫЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("particle_b", "СИНИЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("particle_r2", "КРАСНЫЙ 2", 0.0, 255.0, 1.0),
            Ctl::Slider("particle_g2", "ЗЕЛЁНЫЙ 2", 0.0, 255.0, 1.0),
            Ctl::Slider("particle_b2", "СИНИЙ 2", 0.0, 255.0, 1.0),
        ],
        "hitcolor" => vec![
            Ctl::Choice("hitcolor_mode", "РЕЖИМ", HITCOLOR_MODES),
            Ctl::Slider("hitcolor_alpha", "ПРОЗРАЧНОСТЬ %", 5.0, 100.0, 5.0),
            Ctl::Slider("hitcolor_r", "КРАСНЫЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("hitcolor_g", "ЗЕЛЁНЫЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("hitcolor_b", "СИНИЙ", 0.0, 255.0, 1.0),
            Ctl::Slider("hitcolor_r2", "КРАСНЫЙ 2", 0.0, 255.0, 1.0),
            Ctl::Slider("hitcolor_g2", "ЗЕЛЁНЫЙ 2", 0.0, 255.0, 1.0),
            Ctl::Slider("hitcolor_b2", "СИНИЙ 2", 0.0, 255.0, 1.0),
            Ctl::Info("ВСПЫШКА", "Цветная рамка и частицы при уроне"),
        ],
        "killfx" => vec![
            Ctl::Info("ТЕЛО", "Ванильная анимация смерти скрыта"),
            Ctl::Info("ВЗРЫВ", "Огонь, дым, искры и куча пепла"),
        ],
        "tnttimer" => vec![
            Ctl::Info("ТАЙМЕР", "Отсчёт до взрыва над TNT"),
            Ctl::Info("ОЦЕНКА", "80 тиков с момента появления"),
        ],
        "crystaltimer" => vec![
            Ctl::Info("ТАЙМЕР", "Время жизни кристалла над ним"),
            Ctl::Info("ЦВЕТ", "Зелёный — свежий, красный — долгий"),
        ],
        "pearlprediction" => vec![
            Ctl::Info("ЖЕМЧУГ", "Держите жемчуг в руке"),
            Ctl::Info("ЛИНИЯ", "Дуга полёта и точка падения"),
        ],
        "nametags" => vec![
            Ctl::Choice("nametags_targets", "ЦЕЛИ", &["ВСЕ", "ТОЛЬКО МОБЫ"]),
            Ctl::Info("ИМЕНА", "Ник, здоровье и дистанция"),
            Ctl::Info("РАДИУС", "До 256 блоков через стены"),
        ],
        "chams" => vec![
            Ctl::Info("ПОДСВЕТКА", "Цветные силуэты сквозь стены"),
            Ctl::Info("ЦВЕТ", "Основной цвет из настроек"),
        ],
        "breadcrumbs" => vec![
            Ctl::Info("СЛЕД", "Линия последних точек пути"),
            Ctl::Info("ОЧИСТКА", "При выключении функции"),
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
            KILL_EFFECT_STYLES,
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

// ---- Multi-column ClickGUI layout ---------------------------------------

const COL_NAMES: [&str; 5] = ["Combat", "Movement", "Render", "Player", "Misc"];
const COL_GAP: f32 = 6.0;
const COL_HEADER_H: f32 = 18.0;
const ROW_MIN_H: f32 = 13.0;
const ROW_MAX_H: f32 = 15.0;

/// Fixed compact row height; columns grow with their content instead of
/// stretching to the screen.
fn list_row_h(_body_h: f32, _n: usize) -> f32 {
    14.0
}

fn controls_height(key: &str) -> f32 {
    controls(key).iter().map(ctl_h).sum()
}

/// Extra height an expanded row needs below its title line.
fn expanded_extra(key: &str) -> f32 {
    10.0 + controls_height(key)
}

/// Row height and total content height for one column.
fn list_geometry(rows: &[&ModDef], expanded: Option<&str>, body_h: f32) -> (f32, f32) {
    let base = list_row_h(body_h, rows.len());
    let content = rows
        .iter()
        .map(|d| {
            if expanded == Some(d.key) {
                base + expanded_extra(d.key)
            } else {
                base
            }
        })
        .sum::<f32>()
        + 8.0;
    (base, content)
}

fn columns() -> [&'static [ModDef]; 5] {
    [
        &COMBAT_MODS,
        &MOVEMENT_MODS,
        &RENDER_MODS,
        &HUD_MODS,
        &MISC_MODS,
    ]
}

#[derive(Clone, Copy)]
struct Grid {
    top: f32,
    col_w: f32,
    col_h: f32,
    x0: f32,
    total_w: f32,
}

fn grid(w: f32, h: f32) -> Grid {
    let margin = 14.0;
    // Five narrow columns in one row, like the compact reference layout.
    let col_w = ((w - 2.0 * margin - COL_GAP * 4.0) / 5.0).clamp(118.0, 168.0);
    let total_w = col_w * 5.0 + COL_GAP * 4.0;
    let x0 = ((w - total_w) * 0.5).round();
    let top = (h * 0.05).clamp(12.0, 30.0).round();
    // Maximum height a column may use; each column then shrinks to its rows.
    let col_h = (h - top - 52.0).clamp(100.0, 640.0);
    Grid {
        top,
        col_w,
        col_h,
        x0,
        total_w,
    }
}

/// Height of one column: header plus its rows, capped by the screen.
fn column_height(g: Grid, rows: &[&ModDef], expanded: Option<&str>) -> f32 {
    if rows.is_empty() {
        return COL_HEADER_H + 22.0;
    }
    let base = list_row_h(g.col_h, rows.len());
    let content = rows
        .iter()
        .map(|d| base + if expanded == Some(d.key) { expanded_extra(d.key) } else { 0.0 })
        .sum::<f32>()
        + 6.0;
    (COL_HEADER_H + 2.0 + content).clamp(COL_HEADER_H + 22.0, g.col_h)
}

fn column_rect(g: Grid, i: usize, rows: &[&ModDef], expanded: Option<&str>) -> [f32; 4] {
    [
        g.x0 + i as f32 * (g.col_w + COL_GAP),
        g.top,
        g.col_w,
        column_height(g, rows, expanded),
    ]
}

fn col_rect(g: Grid, i: usize) -> [f32; 4] {
    [
        g.x0 + i as f32 * (g.col_w + COL_GAP),
        g.top,
        g.col_w,
        g.col_h,
    ]
}

fn capsule_rect(g: Grid, w: f32, h: f32) -> [f32; 4] {
    let cw = (g.total_w * 0.5).clamp(280.0, 390.0).min(w - 40.0);
    [((w - cw) * 0.5).round(), h - 38.0, cw, 27.0]
}

fn hide_all_rect(w: f32, h: f32) -> [f32; 4] {
    [w - 18.0 - 98.0, h - 35.0, 98.0, 22.0]
}

fn telegram_rect(h: f32) -> [f32; 4] {
    [18.0, h - 35.0, 126.0, 22.0]
}

fn settings_modal(w: f32, h: f32) -> [f32; 4] {
    let mw = 430.0_f32.min(w - 60.0);
    let mh = 452.0_f32.min(h - 80.0);
    [
        ((w - mw) * 0.5).round(),
        ((h - mh) * 0.5).round(),
        mw,
        mh,
    ]
}

fn ctl_h(ctl: &Ctl) -> f32 {
    match ctl {
        Ctl::Toggle(..) => 18.0,
        Ctl::Slider(..) => 22.0,
        Ctl::Choice(..) => 24.0,
        Ctl::Button(_) => 20.0,
        Ctl::Info(..) => 18.0,
    }
}

fn is_action_module(key: &str) -> bool {
    key.starts_with("preset_")
        || key.starts_with("slot")
        || key == "sdk_info"
        || key == "config_info"
}

fn search_match(query: &str, def: &ModDef) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_lowercase();
    def.key.to_lowercase().contains(&q)
        || def.label.to_lowercase().contains(&q)
        || module_description(def.key).to_lowercase().contains(&q)
}

fn filtered<'a>(list: &'a [ModDef], query: &str) -> Vec<&'a ModDef> {
    list.iter().filter(|d| search_match(query, d)).collect()
}

fn key_char(key: &str) -> Option<char> {
    let name = key.strip_prefix("key.keyboard.")?;
    if name.len() == 1 {
        let c = name.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_lowercase());
        }
    }
    match name {
        "space" => Some(' '),
        "minus" => Some('-'),
        "period" => Some('.'),
        "slash" => Some('/'),
        "backslash" => Some('\\'),
        _ => None,
    }
}

fn module_description(key: &str) -> &'static str {
    match key {
        "preset_funtime" => "Килаура с автопрыжком, обычная дальность 3 блока и автототем. Нажмите применить.",
        "preset_autocrit" => "Готовый автобой: наведение, прыжок и удар по откату. Дальность 3 блока. Нажмите применить.",
        "preset_v2" => "Килаура: автопрыжок и крит на падении по откату.",
        "preset_bedwars" => "BedWars: V5 килаура (с края — сразу, иначе крит), автомост V2 с пакетами и плавной наводкой, автототем и перл включены.",
        "automine" => "Идёт по синей линии к алмазам, сам копает руду и возвращается обратно на точку старта. Маячок отмечает место старта. Не видит скрытые сервером руды и обходит опасные блоки.",
        "killaura" => "Автоматически наводится, прыгает и бьёт только на падении по полному откату оружия. V6: ПРЕДИКТ — предугадывает цель и заранее наводится над стеной для крита или на ближний конец стены; ФАНТАЙМ — шум прицела и ближайшая видимая точка хитбокса. Криты V6 можно выключить.",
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
        "glassblock" => "Стеклянные грани, светящийся контур и блик у блока под прицелом — как в старых визуалах.",
        "particles" => "Частицы и их количество после удара: крит, чары остроты, искры, пыль или градиент; цвет — основной, свой или радуга.",
        "killeffect" => "Эффект на месте подтверждённой смерти цели: молния, взрыв, салют, облако, разлетающиеся предметы или ракета с динамитом.",
        "hitcolor" => "Заменяет красную вспышку урона кастомной: цвет, градиент или RGB-цикл с настройкой прозрачности.",
        "killfx" => "Убирает ванильную анимацию смерти и рисует процедурный взрыв, дым, искры и кучу пепла.",
        "tnttimer" => "Показывает обратный отсчёт до взрыва заряженной TNT.",
        "crystaltimer" => "Показывает время жизни энд-кристалла над ним.",
        "pearlprediction" => "Рисует дугу полёта жемчуга Края, когда она у вас в руке.",
        "nametags" => "Имена, здоровье и дистанция до сущностей через стены. Игроки не дублируются, если их уже подсвечивает ESP; можно оставить только мобов.",
        "chams" => "Подсвечивает силуэты сущностей цветом сквозь стены.",
        "breadcrumbs" => "Оставляет линию из точек вашего пути.",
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

/// The menu is laid out on a 1280x720 virtual canvas and scaled down into
/// whatever GUI pixel space the draw hook reports, keeping it compact.
const MENU_SCALE: f32 = 1.0 / 3.0;

struct View<'a> {
    inner: &'a mut dyn DrawContext,
    k: f32,
}

impl DrawContext for View<'_> {
    fn size(&self) -> [f32; 2] {
        let [w, h] = self.inner.size();
        [w / self.k, h / self.k]
    }
    fn fill(&mut self, rect: [f32; 4], argb: u32) {
        self.inner.fill(
            [
                rect[0] * self.k,
                rect[1] * self.k,
                rect[2] * self.k,
                rect[3] * self.k,
            ],
            argb,
        );
    }
    fn fill_gradient(&mut self, rect: [f32; 4], top: u32, bottom: u32) {
        self.inner.fill_gradient(
            [
                rect[0] * self.k,
                rect[1] * self.k,
                rect[2] * self.k,
                rect[3] * self.k,
            ],
            top,
            bottom,
        );
    }
    fn quad(&mut self, points: [[f32; 2]; 4], argb: u32) {
        self.inner
            .quad(points.map(|p| [p[0] * self.k, p[1] * self.k]), argb);
    }
    fn text(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool) {
        let ops = [
            GuiDraw::Push(vec![PoseOp::Translate(at[0], at[1])]),
            GuiDraw::Text {
                text: Text::literal(text.to_owned()),
                x: 0,
                y: 0,
                color: argb,
                shadow,
            },
            GuiDraw::Pop,
        ];
        let _ = self.gui_paint(&ops);
    }
    fn text_width(&self, text: &str) -> f32 {
        self.inner.text_width(text)
    }
    fn push_clip(&mut self, rect: [f32; 4]) -> Result<(), mod_api::GuiClipRefusal> {
        self.inner.push_clip([
            rect[0] * self.k,
            rect[1] * self.k,
            rect[2] * self.k,
            rect[3] * self.k,
        ])
    }
    fn pop_clip(&mut self) -> Result<(), mod_api::GuiClipRefusal> {
        self.inner.pop_clip()
    }
    fn gui_paint(&mut self, draws: &[GuiDraw]) -> Result<(), mod_api::TextFormError> {
        let mut ops = Vec::with_capacity(draws.len() + 2);
        ops.push(GuiDraw::Push(vec![PoseOp::Scale(self.k, self.k)]));
        ops.extend_from_slice(draws);
        ops.push(GuiDraw::Pop);
        self.inner.gui_paint(&ops)
    }
}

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

/// Enhanced rounded outline with glassmorphism glow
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

/// Enhanced outline with glow
fn round_outline_glow(batch: &mut dyn DrawContext, rect: [f32; 4], radius: f32, color: u32, glow_color: u32) {
    // Outer glow
    round_outline(batch, [rect[0] - 1.0, rect[1] - 1.0, rect[2] + 2.0, rect[3] + 2.0], radius + 1.0, glow_color);
    // Main outline
    round_outline(batch, rect, radius, color);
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

// ---- Custom winter title screen and the offline account manager ----------

const NICK_ADJ: [&str; 16] = [
    "Frost", "Snowy", "Ice", "Aurora", "Winter", "Polar", "Crystal", "Frozen",
    "Glacier", "Tundra", "Blizzard", "Snow", "Starry", "Silent", "Lunar", "Nimble",
];
const NICK_NOUN: [&str; 16] = [
    "Wolf", "Fox", "Bear", "Owl", "Lynx", "Eagle", "Falcon", "Tiger",
    "Dragon", "Panda", "Kitsune", "Raven", "Cobra", "Otter", "Wren", "Moose",
];

fn with_alpha(color: u32, alpha: u32) -> u32 {
    (alpha.min(255) << 24) | (color & 0x00ff_ffff)
}

fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| {
        let av = ((a >> shift) & 0xff) as f32;
        let bv = ((b >> shift) & 0xff) as f32;
        ((av + (bv - av) * t).round() as u32) & 0xff
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn xorshift64(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

fn time_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15)
}

fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn random_account() -> (String, u32) {
    let mut s = xorshift64(time_seed() ^ 0xa5a5_5a5a_f0f0_0f0f);
    let adj = NICK_ADJ[(s % NICK_ADJ.len() as u64) as usize];
    s = xorshift64(s);
    let noun = NICK_NOUN[(s % NICK_NOUN.len() as u64) as usize];
    s = xorshift64(s ^ 0x1234_5678_9abc_def0);
    let mut name = format!("{adj}{noun}");
    if name.len() <= 13 {
        let digits = (s % 90) as u32 + 10;
        name.push_str(&digits.to_string());
    }
    name.truncate(16);
    s = xorshift64(s ^ 0xdead_beef_cafe_babe);
    (name, (s as u32) | 1)
}

fn skin_from_name(name: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h.max(1)
}

/// Deterministic 8x8 pixel face generated from the account's skin seed.
fn skin_pixels(seed: u32) -> [[u32; 8]; 8] {
    const SKINS: [u32; 5] = [0xfff2cda6, 0xffe4b183, 0xffc88d61, 0xffa06d47, 0xff775135];
    const HAIRS: [u32; 6] = [0xff2b1d14, 0xff5a3a22, 0xffb07a3a, 0xffe6c56a, 0xff8a2f2f, 0xff3a4a6b];
    const EYES: [u32; 5] = [0xff3b6fd9, 0xff3f9a6b, 0xff7a4a2a, 0xff35b9cf, 0xff8a4fd0];
    const SHIRTS: [u32; 5] = [0xff51607a, 0xff9b3b4a, 0xff2f7a63, 0xff7a5aa8, 0xff3a6e9a];
    let mut h = hash32(seed ^ 0x51f1_5eed);
    let mut next = || {
        h = hash32(h.wrapping_add(0x9e37_79b9));
        h
    };
    let skin = SKINS[(next() as usize) % SKINS.len()];
    let hair = HAIRS[(next() as usize) % HAIRS.len()];
    let eye = EYES[(next() as usize) % EYES.len()];
    let shirt = SHIRTS[(next() as usize) % SHIRTS.len()];
    let style = next();
    let shade = mix_rgb(skin, 0x000000, 0.28) | 0xff00_0000;
    let light = mix_rgb(skin, 0xffffff, 0.32) | 0xff00_0000;
    let rosy = mix_rgb(skin, 0xc4565e, 0.22) | 0xff00_0000;
    let mouth = mix_rgb(skin, 0x5a2a2a, 0.55) | 0xff00_0000;
    let mut px = [[skin; 8]; 8];
    for x in 0..8 {
        px[0][x] = hair;
        px[1][x] = hair;
    }
    match style & 3 {
        0 => { for x in 2..6 { px[2][x] = hair; } }
        1 => { px[2][2] = hair; px[2][3] = hair; px[2][5] = hair; px[2][6] = hair; }
        2 => { for x in 1..4 { px[2][x] = hair; } px[2][5] = hair; }
        _ => {}
    }
    match (style >> 2) & 3 {
        0 => {}
        1 => { px[2][0] = hair; px[2][7] = hair; }
        2 => { px[2][0] = hair; px[2][7] = hair; px[3][0] = hair; px[3][7] = hair; }
        _ => { px[2][0] = hair; px[2][7] = hair; px[3][0] = hair; px[3][7] = hair; px[4][0] = hair; px[4][7] = hair; }
    }
    px[2][3] = light;
    px[2][4] = light;
    px[4][1] = 0xfff4f6fb;
    px[4][2] = eye;
    px[4][5] = eye;
    px[4][6] = 0xfff4f6fb;
    if (style >> 4) & 1 != 0 {
        let brow = mix_rgb(hair, skin, 0.15) | 0xff00_0000;
        px[3][1] = brow;
        px[3][2] = brow;
        px[3][5] = brow;
        px[3][6] = brow;
    }
    px[5][1] = rosy;
    px[5][6] = rosy;
    px[5][3] = shade;
    px[5][4] = shade;
    px[6][3] = mouth;
    px[6][4] = mouth;
    if (style >> 5) & 3 == 3 {
        for x in 0..8 { px[6][x] = if x == 3 || x == 4 { mouth } else { hair }; }
        px[5][0] = hair;
        px[5][7] = hair;
    }
    for x in 0..8 {
        px[7][x] = shirt;
    }
    let shirt_hi = mix_rgb(shirt, 0xffffff, 0.32) | 0xff00_0000;
    px[7][2] = shirt_hi;
    px[7][3] = shirt_hi;
    px[7][4] = shirt_hi;
    px[7][5] = shirt_hi;
    px
}

fn parse_account(text: &str) -> Option<(String, u32)> {
    fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
        let at = text.find(key)?;
        let rest = &text[at + key.len()..];
        let colon = rest.find(':')?;
        let val = rest[colon + 1..].trim_start();
        if let Some(stripped) = val.strip_prefix('"') {
            let end = stripped.find('"')?;
            Some(&stripped[..end])
        } else {
            let end = val
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                .unwrap_or(val.len());
            Some(&val[..end])
        }
    }
    let name = field(text, "\"name\"")?.to_owned();
    let skin = field(text, "\"skin\"")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    Some((name, skin))
}

fn account_json(name: &str, skin: u32) -> String {
    format!("{{\n  \"name\": \"{name}\",\n  \"skin\": {skin}\n}}\n")
}

/// The profile name the game was launched with (the launcher passes it as
/// both `--name` and `HORIZON_PLAYER_NAME`).
fn profile_base_name() -> &'static str {
    static BASE_NAME: OnceLock<String> = OnceLock::new();
    BASE_NAME.get_or_init(|| {
        std::env::var("HORIZON_PLAYER_NAME")
            .ok()
            .filter(|name| nickname::valid_offline_name(name))
            .unwrap_or_else(|| "timur".to_owned())
    })
}

fn chip_width(nick: &str) -> f32 {
    31.0 + nick.chars().count().min(16) as f32 * 6.0
}

struct TitleZones {
    single: [f32; 4],
    multi: [f32; 4],
    realms: [f32; 4],
    icons: [[f32; 4]; 4],
    options: [f32; 4],
    quit: [f32; 4],
    accounts: [f32; 4],
    chip: [f32; 4],
}

fn title_zones(w: f32, h: f32, chip_w: f32) -> TitleZones {
    let cx = (w * 0.5).floor();
    let y = (h * 0.25).floor() + 48.0;
    let icons = std::array::from_fn(|i| [cx - 46.0 + i as f32 * 24.0, y + 72.0, 20.0, 20.0]);
    TitleZones {
        single: [cx - 100.0, y, 200.0, 20.0],
        multi: [cx - 100.0, y + 24.0, 200.0, 20.0],
        realms: [cx - 100.0, y + 48.0, 200.0, 20.0],
        icons,
        options: [cx - 100.0, y + 96.0, 98.0, 20.0],
        quit: [cx + 2.0, y + 96.0, 98.0, 20.0],
        accounts: [10.0, 8.0, 150.0, 18.0],
        chip: [w - 10.0 - chip_w, 8.0, chip_w, 18.0],
    }
}

struct AcctLayout {
    panel: [f32; 4],
    close: [f32; 4],
    preview: [f32; 4],
    skin: [f32; 4],
    skin_btn: [f32; 4],
    input: [f32; 4],
    random_btn: [f32; 4],
    save_btn: [f32; 4],
    cancel_btn: [f32; 4],
}

fn acct_layout(w: f32, h: f32) -> AcctLayout {
    let pw = 252.0f32.min(w - 12.0);
    let ph = 170.0f32.min(h - 8.0);
    let px = ((w - pw) * 0.5).floor();
    let py = ((h - ph) * 0.5).floor();
    let lx = px + 14.0;
    let rx = px + 96.0;
    let rw = pw - 96.0 - 14.0;
    AcctLayout {
        panel: [px, py, pw, ph],
        close: [px + pw - 22.0, py + 8.0, 14.0, 14.0],
        preview: [lx, py + 36.0, 68.0, 52.0],
        skin: [lx + 14.0, py + 42.0, 40.0, 40.0],
        skin_btn: [lx, py + 92.0, 68.0, 18.0],
        input: [rx, py + 46.0, rw, 20.0],
        random_btn: [rx, py + 86.0, rw, 18.0],
        save_btn: [rx, py + 108.0, rw - 56.0, 20.0],
        cancel_btn: [rx + rw - 50.0, py + 108.0, 50.0, 20.0],
    }
}

fn title_button(
    batch: &mut dyn DrawContext,
    rect: [f32; 4],
    label: &str,
    hover: bool,
    accent: u32,
    style: u8,
) {
    let [x, y, w, h] = rect;
    let r = (h * 0.24).min(7.0);
    fill_round(batch, [x, y + 1.5, w, h], r, 0x4004_0a14);
    let base = match style {
        1 => (mix_rgb(0xff1b3040, accent, if hover { 0.34 } else { 0.20 }) | 0xff00_0000),
        2 => (mix_rgb(0xff16233a, accent, if hover { 0.30 } else { 0.14 }) | 0xff00_0000),
        _ => if hover { 0xf2243a52 } else { 0xdd172639 },
    };
    fill_round(batch, rect, r, base);
    fill_round(batch, [x + 3.0, y + 1.0, w - 6.0, 1.0], 0.5, if hover { 0x3cffffff } else { 0x24ffffff });
    let border = match style {
        0 => if hover { with_alpha(accent, 0xc0) } else { 0x3affffff },
        1 => with_alpha(accent, if hover { 0xf0 } else { 0xb0 }),
        _ => with_alpha(accent, if hover { 0xe6 } else { 0x96 }),
    };
    round_outline(batch, rect, r, border);
    if hover {
        round_outline(batch, [x - 1.0, y - 1.0, w + 2.0, h + 2.0], r + 1.0, with_alpha(accent, 0x48));
    }
    let color = if style == 1 { 0xfff8fff2 } else { 0xfff2f7ff };
    let tw = batch.text_width(label);
    let tx = (x + (w - tw) * 0.5).round();
    let ty = (y + (h - 9.0) * 0.5).round();
    batch.text(label, [tx + 1.0, ty + 1.0], 0x9904_0a14, false);
    batch.text(label, [tx, ty], color, false);
}

fn accent_button(
    batch: &mut dyn DrawContext,
    rect: [f32; 4],
    label: &str,
    hover: bool,
    accent: u32,
) {
    let [x, y, w, h] = rect;
    let r = (h * 0.24).min(7.0);
    fill_round(batch, [x, y + 1.5, w, h], r, 0x4004_0a14);
    fill_round(batch, rect, r, mix_rgb(accent, 0xffffff, if hover { 0.20 } else { 0.04 }) | 0xff00_0000);
    fill_round(batch, [x + 3.0, y + 1.0, w - 6.0, 1.0], 0.5, 0x66ffffff);
    if hover {
        round_outline(batch, [x - 1.0, y - 1.0, w + 2.0, h + 2.0], r + 1.0, with_alpha(accent, 0x66));
    }
    let tw = batch.text_width(label);
    let tx = (x + (w - tw) * 0.5).round();
    let ty = (y + (h - 9.0) * 0.5).round();
    batch.text(label, [tx, ty], 0xff101a12, false);
}

fn title_tooltip(batch: &mut dyn DrawContext, anchor: [f32; 4], text: &str, w: f32) {
    let tw = batch.text_width(text);
    let bw = tw + 12.0;
    let bx = (anchor[0] + anchor[2] * 0.5 - bw * 0.5).clamp(4.0, (w - bw - 4.0).max(4.0));
    let by = (anchor[1] + anchor[3] + 4.0).min(anchor[1] + 24.0);
    fill_round(batch, [bx, by, bw, 14.0], 4.0, 0xe60b1320);
    round_outline(batch, [bx, by, bw, 14.0], 4.0, 0x40ffffff);
    batch.text(text, [bx + 6.0, by + 2.5], 0xffeef5ff, false);
}

fn draw_pine(batch: &mut dyn DrawContext, x: f32, base_y: f32, height: f32) {
    let trunk_w = (height * 0.075).max(2.0);
    batch.fill([x - trunk_w * 0.5, base_y - height * 0.10, trunk_w, height * 0.13], 0xff3b2a22);
    let tier_w = height * 0.62;
    for k in 0..3 {
        let y_bottom = base_y - height * (0.07 + k as f32 * 0.24);
        let tier_h = height * 0.42;
        let half = tier_w * (0.5 - k as f32 * 0.11);
        batch.quad(
            [[x - half, y_bottom], [x - 0.6, y_bottom - tier_h], [x + 0.6, y_bottom - tier_h], [x + half, y_bottom]],
            0xff0f2d38,
        );
        let sy = y_bottom - tier_h * 0.42;
        let shalf = half * 0.42;
        batch.quad(
            [[x - shalf, sy], [x - 0.4, y_bottom - tier_h], [x + 0.4, y_bottom - tier_h], [x + shalf, sy]],
            0xccdcebf8,
        );
    }
}

fn draw_snow(batch: &mut dyn DrawContext, w: f32, h: f32, t: f32) {
    for i in 0..68u32 {
        let a = hash32(i.wrapping_mul(0x9e37_79b1) ^ 0x2545_f491);
        let b = hash32(i.wrapping_mul(0x85eb_ca6b) ^ 0xc2b2_ae35);
        let c = hash32(i.wrapping_mul(0x27d4_eb2f) ^ 0x1656_67b1);
        let speed = 0.07 + (a % 100) as f32 / 100.0 * 0.10;
        let phase = (b % 1000) as f32 / 1000.0;
        let y = ((phase + t * speed) % 1.04) * (h + 8.0) - 4.0;
        let drift = (t * (0.7 + (c % 7) as f32 * 0.13) + phase * 21.0).sin()
            * (5.0 + (c % 11) as f32 * 0.9);
        let x = ((a % 1000) as f32 / 1000.0 * w + drift + w) % w;
        let size = if i % 5 == 0 {
            2.0
        } else if i % 2 == 0 {
            1.5
        } else {
            1.0
        };
        let alpha = 120 + (c % 90) as u32;
        batch.fill([x, y, size, size], with_alpha(0xffff_ffff, alpha));
    }
}

// ---- Enhanced Glass widgets -------------------------------------------------------

/// Modern glassmorphism panel with multi-layer depth effect
fn glass_panel_enhanced(batch: &mut dyn DrawContext, rect: [f32; 4], radius: f32, accent: u32) {
    let [x, y, w, h] = rect;
    
    // Deep shadow layers for depth
    for (i, (spread, alpha)) in [(12.0, 0x08), (8.0, 0x12), (4.0, 0x1a)].iter().enumerate() {
        let offset = i as f32 * 2.0 + 1.0;
        fill_round(
            batch,
            [x - spread, y - spread + offset, w + spread * 2.0, h + spread * 2.0],
            radius + spread,
            (alpha << 24),
        );
    }
    
    // Main frosted glass base
    fill_round(batch, rect, radius, GLASS_BG);
    
    // Mid-tone frost layer
    fill_round(batch, [x + 1.0, y + 1.0, w - 2.0, h * 0.4], radius, 0x08ffffff);
    
    // Gradient overlay from top (lighter) to bottom (darker)
    batch.fill_gradient(
        [x + 2.0, y + 2.0, w - 4.0, h - 4.0],
        0x12ffffff,
        0x06000000,
    );
    
    // Inner glow border
    round_outline(batch, rect, radius, accent_glow(accent, 0x40));
    
    // Bright top edge highlight
    fill_round(
        batch,
        [x + 2.0, y + 1.5, w - 4.0, 1.5],
        radius * 0.5,
        0x1effffff,
    );
}

/// Enhanced glassmorphism effect with blur simulation
fn glass(batch: &mut dyn DrawContext, rect: [f32; 4], radius: f32, fill: u32, border: u32) {
    let [x, y, w, h] = rect;
    
    // Multiple shadow layers for depth
    fill_round(batch, [x - 8.0, y - 8.0 + 2.0, w + 16.0, h + 16.0], radius + 8.0, 0x08000000);
    fill_round(batch, [x - 4.0, y - 4.0 + 1.0, w + 8.0, h + 8.0], radius + 4.0, 0x12000000);
    
    // Frosted glass effect
    fill_round(batch, [x + 1.0, y + 4.0, w - 2.0, h - 1.0], radius, 0x1a000000);
    fill_round(batch, [x + 2.0, y + 7.0, w - 4.0, h - 2.0], radius, 0x0f000000);
    
    // Main fill
    fill_round(batch, rect, radius, fill);
    
    // Gradient top-to-bottom for depth
    batch.fill_gradient([x + 1.0, y + 1.0, w - 2.0, h * 0.35], 0x10ffffff, 0x00ffffff);
    
    // Bright highlight line
    batch.fill([x + 1.0, y + 1.0, w - 2.0, 1.0], 0x18ffffff);
    
    // Border glow
    round_outline(batch, rect, radius, border);
}

/// Glossy button effect with hover animation support
fn glass_button(batch: &mut dyn DrawContext, rect: [f32; 4], is_hover: bool, is_active: bool, accent: u32) {
    let [x, y, w, h] = rect;
    let fill = match (is_active, is_hover) {
        (true, _) => GLASS_ACTIVE,
        (false, true) => GLASS_HOVER,
        (false, false) => GLASS_MID,
    };
    
    glass(batch, rect, RADIUS, fill, accent_glow(accent, if is_active { 0x80 } else { 0x40 }));
    
    // Add glow effect for active state
    if is_active {
        round_outline(batch, [x - 1.0, y - 1.0, w + 2.0, h + 2.0], RADIUS + 1.0, accent_glow(accent, 0x20));
    }
}

fn slider(batch: &mut dyn DrawContext, track: [f32; 4], f: f32, accent: u32, hover: bool) {
    let f = f.clamp(0.0, 1.0);
    let [x, y, w, h] = track;
    
    // Track background with glassmorphism
    fill_round(batch, track, 1.5, 0x1effffff);
    batch.fill_gradient([x, y, w * f, h], accent_glow(accent, 0x40), accent_glow(accent, 0x20));
    
    // Filled portion
    if f > 0.0 {
        fill_round(batch, [x, y, w * f, h], 1.5, accent_glow(accent, 0xb0));
    }
    
    // Knob with dynamic size on hover
    let d = if hover { 10.0 } else { 7.0 };
    let kx = x + w * f;
    
    // Knob shadow
    fill_round(batch, [kx - d * 0.5 - 1.0, y - 0.5, d + 2.0, d + 1.5], d * 0.5, 0x18000000);
    
    // Main knob
    fill_round(
        batch,
        [kx - d * 0.5, y + h * 0.5 - d * 0.5, d, d],
        d * 0.5,
        0xfff2f5fa,
    );
    
    // Knob highlight
    fill_round(
        batch,
        [kx - d * 0.5 + 1.0, y + h * 0.5 - d * 0.5 + 1.0, d - 2.0, d * 0.4],
        d * 0.5,
        0x20ffffff,
    );
    
    // Glow around knob
    round_outline(
        batch,
        [kx - d * 0.5 - 1.0, y + h * 0.5 - d * 0.5 - 1.0, d + 2.0, d + 2.0],
        d * 0.5 + 1.0,
        accent_glow(accent, if hover { 0x60 } else { 0x40 }),
    );
}

fn bar(batch: &mut dyn DrawContext, rect: [f32; 4], frac: f32, colour: u32) {
    let [x, y, w, h] = rect;
    
    // Track background
    fill_round(batch, rect, 1.5, 0x2a000000);
    batch.fill_gradient([x, y, w, h], 0x12000000, 0x08000000);
    
    // Filled bar with gradient
    let bar_w = (w * frac.clamp(0.0, 1.0)).max(0.0);
    if bar_w > 0.0 {
        fill_round(batch, [x, y, bar_w, h], 1.5, colour);
        batch.fill_gradient([x, y, bar_w, h], accent_glow(colour, 0x60), colour);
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
        for &[x, y, w, h] in &rectangles { 
            draw.fill([x - 1.0, y - 1.0, w + 2.0, h + 2.0], alpha.min(200) << 24);
        }
    }
    for rect in rectangles { draw.fill(rect, color); }
}

/// A small key cap for the keystrokes HUD with enhanced glassmorphism
fn key_cap(batch: &mut dyn DrawContext, rect: [f32; 4], label: &str, down: bool, accent: u32) {
    let [x, y, w, h] = rect;
    
    if down {
        // Active state with glow
        fill_round(batch, rect, 3.0, accent_glow(accent, 0xd0));
        batch.fill_gradient([x + 1.0, y + 1.0, w - 2.0, h * 0.4], 0x1effffff, 0x00ffffff);
        
        // Glow aura
        round_outline(batch, [x - 1.0, y - 1.0, w + 2.0, h + 2.0], 4.0, accent_glow(accent, 0x40));
        
        let text_color = 0xff0b0d12;
        let tw = batch.text_width(label);
        batch.text(
            label,
            [x + w * 0.5 - tw * 0.5, y + 3.0],
            text_color,
            true,
        );
    } else {
        // Inactive state - frosted glass
        fill_round(batch, rect, 3.0, GLASS_MID);
        batch.fill_gradient([x + 1.0, y + 1.0, w - 2.0, h * 0.3], 0x08ffffff, 0x00ffffff);
        round_outline(batch, rect, 3.0, BORDER_MID);
        
        let text_color = TXT_SECONDARY;
        let tw = batch.text_width(label);
        batch.text(
            label,
            [x + w * 0.5 - tw * 0.5, y + 3.0],
            text_color,
            true,
        );
    }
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
    // V6 Funtime picks the nearest hitbox that is actually visible right now.
    let funtime = on(host, "killaura") && Mod::ka_version(host) == 4;
    let mut best: Option<Target> = None;
    let mut best_visible = false;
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
        let visible = if funtime {
            Mod::first_block_on_segment(host, eye, aim).is_none()
        } else {
            false
        };
        let angle = logic::angle_between(view, (logic::yaw_to(eye, aim), logic::pitch_to(eye, aim)));
        let better = match &best {
            None => true,
            Some(cur) => {
                if funtime && visible != best_visible {
                    visible
                } else if by_angle {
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
            best_visible = visible;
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
        let Some(backend) = mod_api::backend_of(host) else { return };
        let inventory = backend.player_inventory(player).unwrap_or_default();
        let selected = player.selected_slot(host).unwrap_or(0) as usize;

        // Check if currently held tool matches wanted kind
        if let Some(current_stack) = inventory.get(selected) {
            if current_stack.count() > 0 {
                let current_name = host.hover_name(current_stack).to_lowercase();
                if tool_held_kind(&current_name) == wanted {
                    // Already holding the correct tool for this block (e.g. axe for wood), do nothing
                    return;
                }
            }
        }

        // Find best tool in hotbar (slots 0..9)
        let mut best_slot: Option<u8> = None;
        let mut best_rank = -1;

        for slot in 0..9 {
            if let Some(stack) = inventory.get(slot) {
                if stack.count() == 0 { continue; }
                let name = host.hover_name(stack).to_lowercase();
                let kind = tool_held_kind(&name);
                if kind == wanted {
                    let rank = tool_material_rank(&name);
                    if rank > best_rank {
                        best_rank = rank;
                        best_slot = Some(slot as u8);
                    }
                }
            }
        }

        if let Some(slot) = best_slot {
            if slot as usize != selected {
                let _ = host.select_hotbar_slot(slot);
            }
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

    fn toggle_expanded(&self, key: &'static str) {
        let mut expanded = self.expanded.lock().unwrap_or_else(|p| p.into_inner());
        *expanded = if *expanded == Some(key) { None } else { Some(key) };
        drop(expanded);
        self.drag.store(-1, Relaxed);
    }

    fn toast(&self, text: &str) {
        *self.toast.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((text.to_owned(), Instant::now()));
    }

    fn hide_all(&self, host: &dyn ClientHost) {
        for key in CFG_TOGGLES {
            set_on(host, key, false);
        }
        self.killaura
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pause(aura::Status::Paused);
        self.fr_phase.store(0, Relaxed);
        self.mace_phase.store(0, Relaxed);
        self.config_msg("Все функции выключены");
        self.toast("Все функции скрыты");
        play_ui(host, "minecraft:ui.button.click");
    }

    /// Draw one inline control inside an expanded module card.
    fn inline_ctl(
        &self,
        host: &dyn ClientHost,
        batch: &mut dyn DrawContext,
        ctl: &Ctl,
        x: f32,
        y: f32,
        w: f32,
        mouse: [f32; 2],
        accent: u32,
    ) {
        match ctl {
            Ctl::Toggle(k, label) => {
                menu::text_fit(batch, label, [x + 4.0, y + 6.0], w - 40.0, TXT2);
                self.ui_switch(
                    batch,
                    [x + w - 28.0, y + 5.0, 22.0, 10.0],
                    k,
                    on(host, k),
                    accent,
                );
            }
            Ctl::Slider(k, label, min, max, step) => {
                let value = f64_of(host, k, *min);
                let f = (((value - min) / (max - min)) as f32).clamp(0.0, 1.0);
                menu::text_fit(batch, label, [x + 4.0, y + 2.0], w - 50.0, TXT2);
                let vt = fmt_step(value, *step);
                let vw = batch.text_width(&vt);
                batch.text(&vt, [x + w - 4.0 - vw, y + 2.0], accent, false);
                let track = [x + 4.0, y + 17.0, w - 8.0, 2.5];
                let hover = point_in(
                    [track[0] - 3.0, track[1] - 6.0, track[2] + 6.0, 14.0],
                    mouse,
                );
                slider(batch, track, f, accent, hover);
            }
            Ctl::Choice(k, label, options) => {
                menu::text_fit(batch, label, [x + 4.0, y + 1.0], w - 8.0, TXT3);
                let r = [x + 4.0, y + 11.0, w - 8.0, 14.0];
                fill_round(batch, r, 4.0, accent_glow(accent, 0x18));
                batch.text("<", [r[0] + 3.0, r[1] + 3.0], TXT2, false);
                batch.text(">", [r[0] + r[2] - 8.0, r[1] + 3.0], TXT2, false);
                let cur = host.setting_choice(k).unwrap_or(0) as usize;
                let option = options[cur.min(options.len().saturating_sub(1))];
                let tw = batch.text_width(option).min(r[2] - 20.0);
                menu::text_fit(
                    batch,
                    option,
                    [r[0] + (r[2] - tw) * 0.5, r[1] + 3.0],
                    r[2] - 20.0,
                    accent,
                );
            }
            Ctl::Button(label) => {
                let r = [x + 4.0, y + 2.0, w - 8.0, 18.0];
                let hover = point_in(r, mouse);
                fill_round(
                    batch,
                    r,
                    4.0,
                    if hover {
                        accent_glow(accent, 0x38)
                    } else {
                        accent_glow(accent, 0x22)
                    },
                );
                round_outline(batch, r, 4.0, accent_glow(accent, 0x88));
                let tw = batch.text_width(label);
                menu::text_fit(
                    batch,
                    label,
                    [r[0] + ((r[2] - tw) * 0.5).max(3.0), y + 7.0],
                    r[2] - 6.0,
                    accent,
                );
            }
            Ctl::Info(label, detail) => {
                menu::text_fit(batch, label, [x + 4.0, y + 1.0], w - 8.0, TXT);
                menu::text_fit(batch, detail, [x + 4.0, y + 11.0], w - 8.0, TXT3);
            }
        }
    }

    /// Apply a click on an inline control of the expanded module.
    fn hit_inline(
        &self,
        host: &dyn ClientHost,
        key: &'static str,
        ctl: &Ctl,
        ci: usize,
        mouse: [f32; 2],
        row: [f32; 4],
        cy: f32,
    ) {
        match ctl {
            Ctl::Toggle(k, _) => {
                set_on(host, k, !on(host, k));
                play_ui(host, "minecraft:ui.button.click");
            }
            Ctl::Slider(k, _, min, max, step) => {
                let track = [row[0] + 8.0, cy + 17.0, row[2] - 16.0, 2.5];
                let f = ((mouse[0] - track[0]) / track[2]).clamp(0.0, 1.0) as f64;
                let value = min + (max - min) * f;
                set_num(
                    host,
                    k,
                    visuals::quantize(value, *min, *max, *step),
                    *step,
                );
                self.drag.store(ci as i32, Relaxed);
            }
            Ctl::Choice(k, _, options) => {
                let direction = if mouse[0] < row[0] + row[2] * 0.5 {
                    -1
                } else {
                    1
                };
                let current = host.setting_choice(k).unwrap_or(0) as i32;
                let next = (current + direction).rem_euclid(options.len().max(1) as i32);
                host.set_setting(ID, k, &next.to_string());
            }
            Ctl::Button(label) => {
                if *label == "ЗАГРУЗИТЬ ПРОФИЛЬ" {
                    self.toggle_module(host, key);
                } else {
                    self.run_config_action(host, key);
                }
            }
            Ctl::Info(..) => {}
        }
    }

    fn set_menu(&self, open: bool) {
        self.menu.store(open, Relaxed);
        if !open {
            self.drag.store(-1, Relaxed);
            self.search_focus.store(false, Relaxed);
            self.settings_open.store(false, Relaxed);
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
                drop(labels);
                self.hit_flash.store(5, Relaxed);
                let now = self.tick_now();
                if on(host, "hitcolor") {
                    let bounds = watch.entity.bounding_box(host).unwrap_or_else(|| {
                        [
                            [watch.at[0] - 0.35, watch.at[1] - 0.9, watch.at[2] - 0.35],
                            [watch.at[0] + 0.35, watch.at[1] + 0.9, watch.at[2] + 0.35],
                        ]
                    });
                    self.add_hit_fx(host, watch.entity.id(), bounds[0], bounds[1], now);
                }
                if on(host, "particles") {
                    if on(host, "particle_crit") {
                        self.custom_particles(host, watch.at, false);
                    }
                    if on(host, "particle_sharpness")
                        && main_hand(host).is_some_and(|stack| weapon_has_sharpness(host, &stack))
                    {
                        self.custom_particles(host, watch.at, true);
                    }
                }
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

    /// Queue a Hit Color flash for an entity and burst its coloured dust.
    fn add_hit_fx(
        &self,
        host: &mut dyn ClientHost,
        entity: u32,
        min: [f64; 3],
        max: [f64; 3],
        now: u32,
    ) {
        {
            let mut fx = self.hit_fx.lock().unwrap_or_else(|p| p.into_inner());
            if fx
                .iter()
                .any(|f| f.entity == entity && now.wrapping_sub(f.started) < 3)
            {
                return;
            }
            if fx.len() >= 32 {
                fx.remove(0);
            }
            let seed = entity
                .wrapping_mul(2_654_435_761)
                .wrapping_add(now.wrapping_mul(40_503));
            fx.push(HitFx { entity, started: now, seed, min, max });
        }
        let (bottom, top, _) = hitcolor_palette(host, now, entity);
        let Some(key) = PK_DUST.get() else { return };
        let aabb = Aabb::from_corners(min, max);
        let center = aabb.center();
        let height = (max[1] - min[1]).max(0.2);
        let count = if on(host, "fpsboost") { 6 } else { 10 };
        for i in 0..count {
            let angle = i as f64 / count as f64 * std::f64::consts::TAU + now as f64 * 0.13;
            let f = 0.18 + (i % 4) as f64 * 0.22;
            let pos = [
                center[0] + angle.cos() * 0.32,
                min[1] + height * f,
                center[2] + angle.sin() * 0.32,
            ];
            let rgb = if i % 2 == 0 { bottom } else { top };
            let _ = host.add_particle(
                &ParticleOptions::dust(*key, rgb, 0.85),
                pos,
                [angle.cos() * 0.35, 0.12, angle.sin() * 0.35],
            );
        }
    }

    /// Advance the render-hook driven effects: hits seen in `render_living_pre`,
    /// dying bodies hidden by Kill FX, timers and breadcrumbs.
    fn tick_visual_fx(&self, host: &mut dyn ClientHost, now: u32) {
        let pending = std::mem::take(
            &mut *self.pending_hits.lock().unwrap_or_else(|p| p.into_inner()),
        );
        if on(host, "hitcolor") {
            for (id, since) in pending {
                if now.wrapping_sub(since) > 3 {
                    continue;
                }
                if let Some(bounds) = host.entity(id).and_then(|e| e.bounding_box(host)) {
                    self.add_hit_fx(host, id, bounds[0], bounds[1], now);
                }
            }
        }
        self.hit_fx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|f| now.wrapping_sub(f.started) < HIT_FX_TICKS);
        let mut impact: Option<[f64; 3]> = None;
        {
            let mut events = self.kill_events.lock().unwrap_or_else(|p| p.into_inner());
            events.retain_mut(|e| {
                let life = KILL_EVENT_TICKS[usize::from(e.style).min(5)];
                let age = now.wrapping_sub(e.started);
                if age >= life {
                    return false;
                }
                if e.style == 5 && !e.impacted && age >= ROCKET_FLIGHT_TICKS {
                    e.impacted = true;
                    impact = Some(e.at);
                }
                true
            });
        }
        if let Some(at) = impact {
            self.rocket_impact_fx(host, at, now);
        }
        if on(host, "killfx") {
            self.tick_dying(host, now);
        } else {
            self.dying.lock().unwrap_or_else(|p| p.into_inner()).clear();
        }
        self.update_timers(host, now);
        if on(host, "breadcrumbs") {
            let position = host
                .local_player()
                .and_then(|player| player.entity().position(host));
            if let Some(pos) = position {
                let mut crumbs = self.breadcrumbs.lock().unwrap_or_else(|p| p.into_inner());
                let moved = crumbs
                    .last()
                    .is_none_or(|last| logic::distance(*last, pos) > 0.35);
                if moved && self.tick.load(Relaxed) % 2 == 0 {
                    if crumbs.len() >= 120 {
                        crumbs.remove(0);
                    }
                    crumbs.push([pos[0], pos[1] + 0.12, pos[2]]);
                }
            }
        } else {
            self.breadcrumbs.lock().unwrap_or_else(|p| p.into_inner()).clear();
        }
    }

    /// Tick hidden dying bodies: spawn the explosion once, then trailing ash.
    fn tick_dying(&self, host: &mut dyn ClientHost, now: u32) {
        let mut bodies = std::mem::take(&mut *self.dying.lock().unwrap_or_else(|p| p.into_inner()));
        let accent = accent_rgb(host);
        let tau = std::f64::consts::TAU;
        bodies.retain_mut(|body| {
            let age = now.wrapping_sub(body.started);
            if age >= DYING_FX_TICKS {
                return false;
            }
            let at = body.at;
            if !body.effect_done {
                body.effect_done = true;
                let center = [at[0], body.min[1] + 0.25, at[2]];
                spawn_particle(host, &PK_EXPLOSION_EMITTER, center, [0.0, 0.05, 0.0]);
                spawn_particle(host, &PK_EXPLOSION, [at[0], at[1] + 0.2, at[2]], [0.0, 0.1, 0.0]);
                spawn_particle(host, &PK_FLASH, [at[0], at[1] + 0.3, at[2]], [0.0, 0.0, 0.0]);
                let height = (body.max[1] - body.min[1]).max(0.4);
                let mut rng = visuals::Rng::new(body.seed);
                let mut bits = 20u32;
                if on(host, "fpsboost") {
                    bits = 10;
                }
                for i in 0..bits {
                    let angle = rng.range(0.0, tau);
                    let speed = rng.range(0.8, 3.2);
                    let up = rng.range(0.4, 2.6);
                    let pos = [
                        at[0] + angle.cos() * rng.range(0.1, 0.35),
                        body.min[1] + rng.range(0.1, height),
                        at[2] + angle.sin() * rng.range(0.1, 0.35),
                    ];
                    let vel = [angle.cos() * speed, up, angle.sin() * speed];
                    let key = match i % 5 {
                        0 => &PK_FLAME,
                        1 => &PK_SPARK,
                        2 => &PK_LARGE_SMOKE,
                        3 => &PK_ASH,
                        _ => &PK_SMOKE,
                    };
                    spawn_particle(host, key, pos, vel);
                }
                if let Some(key) = PK_DUST.get() {
                    let col = visuals::mix_rgb(accent, [1.0, 0.62, 0.18], 0.55);
                    for i in 0..8 {
                        let angle = i as f64 / 8.0 * tau;
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, col, 1.25),
                            [at[0], body.min[1] + height * 0.5, at[2]],
                            [angle.cos() * 0.9, 0.55, angle.sin() * 0.9],
                        );
                    }
                }
            }
            if age < 24 && age % 3 == 1 {
                let mut rng = visuals::Rng::new(body.seed ^ (age.wrapping_mul(104_729) + 17));
                let height = (body.max[1] - body.min[1]).max(0.4);
                let pos = [
                    at[0] + rng.range(-0.4, 0.4),
                    body.min[1] + rng.range(0.1, height),
                    at[2] + rng.range(-0.4, 0.4),
                ];
                let vel = [rng.range(-0.15, 0.15), rng.range(0.15, 0.5), rng.range(-0.15, 0.15)];
                spawn_particle(host, &PK_ASH, pos, vel);
                if age % 6 == 1 {
                    spawn_particle(host, &PK_WHITE_ASH, pos, vel);
                }
                if age < 11 {
                    spawn_particle(host, &PK_SMOKE, [pos[0], pos[1] + 0.2, pos[2]], vel);
                }
            }
            true
        });
        *self.dying.lock().unwrap_or_else(|p| p.into_inner()) = bodies;
    }

    /// Refresh the tracked primed TNT and end crystals for the HUD timers.
    fn update_timers(&self, host: &dyn ClientHost, now: u32) {
        let tnt_on = on(host, "tnttimer");
        let crystal_on = on(host, "crystaltimer");
        let mut timers = self.timer_entities.lock().unwrap_or_else(|p| p.into_inner());
        if !tnt_on && !crystal_on {
            timers.clear();
            return;
        }
        let (Some(camera), Some(player)) = (host.camera(), host.local_player()) else {
            timers.clear();
            return;
        };
        let Some(level) = player.level(host) else {
            timers.clear();
            return;
        };
        let eye = camera.position;
        let range = 64.0;
        let min = [eye[0] - range, eye[1] - range, eye[2] - range];
        let max = [eye[0] + range, eye[1] + range, eye[2] + range];
        let entities = level.entities_in(host, min, max).unwrap_or_default();
        let cap = if on(host, "fpsboost") { 32 } else { 96 };
        let mut fresh = Vec::new();
        for e in entities {
            if fresh.len() >= cap {
                break;
            }
            let Some(kind) = e.kind(host) else { continue };
            let kind_id = kind.id(host);
            let crystal = kind_id == "minecraft:end_crystal";
            let tnt = kind_id == "minecraft:tnt";
            if !(crystal && crystal_on) && !(tnt && tnt_on) {
                continue;
            }
            let Some(bounds) = e.bounding_box(host) else { continue };
            let center = Aabb::from_corners(bounds[0], bounds[1]).center();
            let since = timers
                .iter()
                .find(|t| t.id == e.id() && t.crystal == crystal)
                .map(|t| t.since)
                .unwrap_or(now);
            fresh.push(TrackedTimer { id: e.id(), since, crystal, pos: center });
        }
        *timers = fresh;
    }

    fn custom_particles(&self, host: &mut dyn ClientHost, at: [f64; 3], sharpness: bool) {
        let style = host.setting_choice("particle_style").unwrap_or(0).min(4);
        let now = self.tick_now();
        let mult = f64_of(host, "particle_mult", 2.0).clamp(1.0, 5.0);
        let mut count = (6.0 * mult).round() as u32;
        if on(host, "fpsboost") {
            count = count.min(12);
        }
        let count = count.max(1);
        let scale = f64_of(host, "particle_scale", 0.8).clamp(0.2, 2.0) as f32;
        let spread = if sharpness { 0.45 } else { 0.35 };
        let up_bias = if sharpness { 0.36 } else { 0.22 };
        let tau = std::f64::consts::TAU;
        for i in 0..count {
            let (a, b) = particle_colors(host, now, i, sharpness);
            let angle = i as f64 / count as f64 * tau
                + now as f64 * 0.17
                + if sharpness { 0.5 } else { 0.0 };
            let f = (i % 5) as f64 / 4.0;
            let radius = spread * (0.55 + f * 0.65);
            let position = [
                at[0] + angle.cos() * radius,
                at[1] + (f - 0.2) * 0.95,
                at[2] + angle.sin() * radius,
            ];
            let speed = 0.28 + mult * 0.06;
            let velocity = [
                angle.cos() * speed,
                up_bias + (i % 3) as f64 * 0.08,
                angle.sin() * speed,
            ];
            let rgb = if i % 2 == 0 { a } else { b };
            match style {
                // КРИТ: vanilla crit streaks, tinted with coloured dust.
                0 => {
                    spawn_particle(host, &PK_CRIT, position, velocity);
                    if let Some(key) = PK_DUST.get() {
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, rgb, scale * 0.8),
                            position,
                            velocity,
                        );
                    }
                }
                // ЧАРЫ: enchant glyphs plus a dust colour transition.
                1 => {
                    spawn_particle(host, &PK_ENCHANT, position, velocity);
                    if let Some(key) = PK_DUST_TRANSITION.get() {
                        let _ = host.add_particle(
                            &ParticleOptions::dust_transition(*key, a, b, scale),
                            position,
                            velocity,
                        );
                    }
                }
                // ИСКРЫ: electric sparks, end-rod glints and coloured dust.
                2 => {
                    spawn_particle(host, &PK_SPARK, position, velocity);
                    if i % 2 == 0 {
                        spawn_particle(
                            host,
                            &PK_END_ROD,
                            position,
                            [velocity[0] * 0.5, velocity[1] + 0.1, velocity[2] * 0.5],
                        );
                    }
                    if let Some(key) = PK_DUST.get() {
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, rgb, scale * 0.6),
                            position,
                            velocity,
                        );
                    }
                }
                // ПЫЛЬ: coloured dust in the chosen palette.
                3 => {
                    if let Some(key) = PK_DUST.get() {
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, rgb, scale),
                            position,
                            velocity,
                        );
                    }
                }
                // ГРАДИЕНТ: particles that shift from the first colour to the second.
                _ => {
                    if let Some(key) = PK_DUST_TRANSITION.get() {
                        let _ = host.add_particle(
                            &ParticleOptions::dust_transition(*key, a, b, scale),
                            position,
                            velocity,
                        );
                    }
                    if i % 3 == 0
                        && let Some(key) = PK_DUST.get()
                    {
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, rgb, scale * 0.7),
                            position,
                            velocity,
                        );
                    }
                }
            }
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

    /// Kill effect: one of six styles, with particles here and procedural
    /// geometry queued in `kill_events` for the world pass.
    fn kill_fx(&self, host: &mut dyn ClientHost, at: [f64; 3]) {
        let now = self.tick_now();
        let style = host.setting_choice("killeffect_style").unwrap_or(0).min(5) as u8;
        let accent = acc(host);
        let ar = accent_rgb(host);
        let seed = now
            .wrapping_mul(2_654_435_761)
            ^ (at[0] as i32 as u32).rotate_left(7)
            ^ (at[2] as i32 as u32).rotate_left(13);
        {
            let mut events = self.kill_events.lock().unwrap_or_else(|p| p.into_inner());
            if events.len() >= 16 {
                events.remove(0);
            }
            events.push(KillEvent {
                style,
                at,
                started: now,
                seed,
                accent: ar,
                impacted: false,
            });
        }
        let tau = std::f64::consts::TAU;
        let mut rng = visuals::Rng::new(seed);
        match style {
            // МОЛНИЯ
            0 => {
                let cool = visuals::mix_rgb(ar, [0.78, 0.9, 1.0], 0.65);
                let count = if on(host, "fpsboost") { 18 } else { 36 };
                for i in 0..count {
                    let angle = rng.range(0.0, tau);
                    let speed = rng.range(1.0, 4.0);
                    let pos = [
                        at[0] + rng.range(-0.5, 0.5),
                        at[1] + rng.range(0.0, 1.6),
                        at[2] + rng.range(-0.5, 0.5),
                    ];
                    let vel = [angle.cos() * speed, rng.range(0.2, 2.5), angle.sin() * speed];
                    if let Some(key) = PK_DUST.get() {
                        let rgb = if i % 3 == 0 { [0.92, 0.97, 1.0] } else { cool };
                        let _ = host.add_particle(&ParticleOptions::dust(*key, rgb, 1.1), pos, vel);
                    }
                    if i % 3 == 0 {
                        spawn_particle(host, &PK_SPARK, pos, [vel[0] * 0.6, 1.2, vel[2] * 0.6]);
                    }
                }
                spawn_particle(host, &PK_FLASH, [at[0], at[1] + 1.0, at[2]], [0.0; 3]);
                spawn_particle(host, &PK_END_ROD, [at[0], at[1] + 1.4, at[2]], [0.0, 0.4, 0.0]);
            }
            // ВЗРЫВ
            1 => {
                spawn_particle(host, &PK_EXPLOSION_EMITTER, [at[0], at[1] + 0.2, at[2]], [0.0, 0.1, 0.0]);
                spawn_particle(host, &PK_EXPLOSION, [at[0], at[1] + 0.5, at[2]], [0.0, 0.2, 0.0]);
                let count = if on(host, "fpsboost") { 14 } else { 28 };
                for i in 0..count {
                    let angle = rng.range(0.0, tau);
                    let speed = rng.range(0.6, 2.8);
                    let pos = [
                        at[0] + angle.cos() * 0.2,
                        at[1] + rng.range(0.1, 0.9),
                        at[2] + angle.sin() * 0.2,
                    ];
                    let vel = [angle.cos() * speed, rng.range(0.5, 2.4), angle.sin() * speed];
                    match i % 4 {
                        0 => spawn_particle(host, &PK_FLAME, pos, vel),
                        1 => spawn_particle(
                            host,
                            &PK_LARGE_SMOKE,
                            pos,
                            [vel[0] * 0.5, vel[1] * 0.6, vel[2] * 0.5],
                        ),
                        2 => spawn_particle(host, &PK_SMOKE, pos, vel),
                        _ => spawn_particle(host, &PK_SPARK, pos, vel),
                    }
                }
                if let Some(key) = PK_DUST.get() {
                    let hot = visuals::mix_rgb(ar, [1.0, 0.55, 0.12], 0.6);
                    for i in 0..10 {
                        let angle = i as f64 / 10.0 * tau;
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, hot, 1.3),
                            [at[0], at[1] + 0.5, at[2]],
                            [angle.cos() * 1.4, 0.8, angle.sin() * 1.4],
                        );
                    }
                }
            }
            // САЛЮТ
            2 => {
                let accent24 = accent & 0x00ff_ffff;
                let request = FireworksRequest {
                    at: [at[0], at[1] + 0.9, at[2]],
                    velocity: [0.0, 0.06, 0.0],
                    explosions: vec![
                        FireworkExplosion {
                            shape: FireworkShape::Star,
                            colors: vec![accent24],
                            fade_colors: vec![0xff_ffff],
                            trail: true,
                            twinkle: true,
                        },
                        FireworkExplosion {
                            shape: FireworkShape::Burst,
                            colors: vec![0x9fdcff],
                            fade_colors: vec![0xffffff],
                            trail: false,
                            twinkle: true,
                        },
                        FireworkExplosion {
                            shape: FireworkShape::LargeBall,
                            colors: vec![0xffe08a, accent24],
                            fade_colors: Vec::new(),
                            trail: true,
                            twinkle: false,
                        },
                    ],
                    audible: true,
                };
                let _ = host.create_fireworks(&request);
                let count = if on(host, "fpsboost") { 12 } else { 24 };
                for i in 0..count {
                    let angle = i as f64 / count as f64 * tau;
                    let vel = [
                        angle.cos() * 1.4,
                        1.8 + (i % 4) as f64 * 0.25,
                        angle.sin() * 1.4,
                    ];
                    let pos = [at[0], at[1] + 0.8, at[2]];
                    spawn_particle(host, &PK_FIREWORK, pos, vel);
                    if i % 2 == 0 {
                        spawn_particle(host, &PK_SPARK, pos, vel);
                    }
                }
            }
            // ОБЛАКО
            3 => {
                let cool = visuals::mix_rgb(ar, [0.85, 0.9, 1.0], 0.55);
                let count = if on(host, "fpsboost") { 14 } else { 30 };
                for i in 0..count {
                    let angle = rng.range(0.0, tau);
                    let radius = rng.range(0.2, 1.3);
                    let pos = [
                        at[0] + angle.cos() * radius,
                        at[1] + rng.range(0.1, 1.5),
                        at[2] + angle.sin() * radius,
                    ];
                    let vel = [angle.cos() * 0.35, rng.range(0.05, 0.45), angle.sin() * 0.35];
                    match i % 5 {
                        0 => spawn_particle(host, &PK_POOF, pos, vel),
                        1 => spawn_particle(host, &PK_LARGE_SMOKE, pos, vel),
                        2 => spawn_particle(host, &PK_WHITE_ASH, pos, vel),
                        3 => spawn_particle(host, &PK_SMOKE, pos, vel),
                        _ => spawn_particle(host, &PK_ASH, pos, vel),
                    }
                }
                if let Some(key) = PK_DUST.get() {
                    for i in 0..10 {
                        let angle = i as f64 / 10.0 * tau;
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, cool, 1.4),
                            [
                                at[0] + angle.cos() * 0.55,
                                at[1] + 0.9,
                                at[2] + angle.sin() * 0.55,
                            ],
                            [angle.cos() * 0.25, 0.12, angle.sin() * 0.25],
                        );
                    }
                }
            }
            // ПРЕДМЕТЫ
            4 => {
                let count = if on(host, "fpsboost") { 12 } else { 24 };
                let gold = visuals::mix_rgb(ar, [1.0, 0.85, 0.45], 0.5);
                for i in 0..count {
                    let angle = rng.range(0.0, tau);
                    let speed = rng.range(1.0, 3.0);
                    let pos = [at[0], at[1] + 0.6, at[2]];
                    let vel = [angle.cos() * speed, rng.range(1.2, 3.2), angle.sin() * speed];
                    spawn_particle(
                        host,
                        &PK_POOF,
                        pos,
                        [vel[0] * 0.4, vel[1] * 0.4, vel[2] * 0.4],
                    );
                    spawn_particle(host, &PK_SPARK, pos, vel);
                    if i % 2 == 0 {
                        spawn_particle(host, &PK_END_ROD, pos, vel);
                    }
                    if let Some(key) = PK_DUST.get() {
                        let rgb = if i % 3 == 0 { ar } else { gold };
                        let _ = host.add_particle(&ParticleOptions::dust(*key, rgb, 0.7), pos, vel);
                    }
                }
            }
            // РАКЕТА: ignition flash and a smoke trail along the dive path; the
            // detonation particles are spawned when the warhead lands.
            _ => {
                let start = rocket_start(at, seed);
                spawn_particle(host, &PK_FLASH, start, [0.0; 3]);
                spawn_particle(host, &PK_EXPLOSION, start, [0.0, 0.0, 0.0]);
                let count = if on(host, "fpsboost") { 12 } else { 26 };
                for i in 0..count {
                    let t = (i as f64 / count as f64).powf(0.85);
                    let pos = [
                        start[0] + (at[0] - start[0]) * t,
                        start[1] + (at[1] + 0.6 - start[1]) * t,
                        start[2] + (at[2] - start[2]) * t,
                    ];
                    let drift = [rng.range(-0.25, 0.25), rng.range(-0.1, 0.2), rng.range(-0.25, 0.25)];
                    match i % 4 {
                        0 => spawn_particle(host, &PK_LARGE_SMOKE, pos, drift),
                        1 => spawn_particle(host, &PK_SMOKE, pos, drift),
                        2 => spawn_particle(host, &PK_ASH, pos, drift),
                        _ => spawn_particle(host, &PK_FLAME, pos, [drift[0] * 0.5, 0.05, drift[2] * 0.5]),
                    }
                }
                if let Some(key) = PK_DUST.get() {
                    let hot = visuals::mix_rgb(ar, [1.0, 0.55, 0.15], 0.6);
                    for i in 0..6 {
                        let t = i as f64 / 6.0;
                        let _ = host.add_particle(
                            &ParticleOptions::dust(*key, hot, 1.0),
                            [
                                start[0] + (at[0] - start[0]) * t,
                                start[1] + (at[1] - start[1]) * t,
                                start[2] + (at[2] - start[2]) * t,
                            ],
                            [0.0, 0.0, 0.0],
                        );
                    }
                }
            }
        }
    }

    /// Particles and flashes of the rocket warhead going off on impact.
    fn rocket_impact_fx(&self, host: &mut dyn ClientHost, at: [f64; 3], now: u32) {
        let accent = accent_rgb(host);
        let tau = std::f64::consts::TAU;
        let mut rng = visuals::Rng::new(now.wrapping_mul(2_654_435_761) ^ 0x51ed_270b);
        spawn_particle(host, &PK_EXPLOSION_EMITTER, [at[0], at[1] + 0.2, at[2]], [0.0, 0.1, 0.0]);
        spawn_particle(host, &PK_EXPLOSION, [at[0], at[1] + 0.5, at[2]], [0.0, 0.2, 0.0]);
        spawn_particle(host, &PK_FLASH, [at[0], at[1] + 0.7, at[2]], [0.0; 3]);
        let count = if on(host, "fpsboost") { 18 } else { 42 };
        for i in 0..count {
            let angle = rng.range(0.0, tau);
            let speed = rng.range(0.8, 4.2);
            let pos = [
                at[0] + rng.range(-0.2, 0.2),
                at[1] + rng.range(0.1, 1.0),
                at[2] + rng.range(-0.2, 0.2),
            ];
            let vel = [angle.cos() * speed, rng.range(0.8, 3.6), angle.sin() * speed];
            match i % 5 {
                0 => spawn_particle(host, &PK_FLAME, pos, vel),
                1 => spawn_particle(
                    host,
                    &PK_LARGE_SMOKE,
                    pos,
                    [vel[0] * 0.6, vel[1] * 0.7, vel[2] * 0.6],
                ),
                2 => spawn_particle(host, &PK_SMOKE, pos, [vel[0] * 0.8, vel[1] * 0.8, vel[2] * 0.8]),
                3 => spawn_particle(host, &PK_SPARK, pos, vel),
                _ => spawn_particle(host, &PK_ASH, pos, [vel[0] * 0.5, vel[1] * 0.6, vel[2] * 0.5]),
            }
        }
        if let Some(key) = PK_DUST.get() {
            let hot = visuals::mix_rgb(accent, [1.0, 0.5, 0.1], 0.65);
            for i in 0..12 {
                let angle = i as f64 / 12.0 * tau;
                let _ = host.add_particle(
                    &ParticleOptions::dust(*key, hot, 1.5),
                    [at[0], at[1] + 0.6, at[2]],
                    [angle.cos() * 2.0, 1.0, angle.sin() * 2.0],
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
                if back >= 0 && back <= 8 && back != sel {
                    let _ = host.select_hotbar_slot(back as u8);
                }
                self.weapon_slot.store(-1, Relaxed);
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
        PK_DUST_TRANSITION.get_or_init(|| r.particle_key("minecraft:dust_color_transition"));
        PK_ASH.get_or_init(|| r.particle_key("minecraft:ash"));
        PK_WHITE_ASH.get_or_init(|| r.particle_key("minecraft:white_ash"));
        PK_SMOKE.get_or_init(|| r.particle_key("minecraft:smoke"));
        PK_LARGE_SMOKE.get_or_init(|| r.particle_key("minecraft:large_smoke"));
        PK_EXPLOSION.get_or_init(|| r.particle_key("minecraft:explosion"));
        PK_EXPLOSION_EMITTER.get_or_init(|| r.particle_key("minecraft:explosion_emitter"));
        PK_FIREWORK.get_or_init(|| r.particle_key("minecraft:firework"));
        PK_FLASH.get_or_init(|| r.particle_key("minecraft:flash"));
        PK_POOF.get_or_init(|| r.particle_key("minecraft:poof"));
        PK_FLAME.get_or_init(|| r.particle_key("minecraft:flame"));
        self.pearl_item.get_or_init(|| r.item_key("minecraft:ender_pearl"));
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
            SettingSpec::toggle("automine_return", "Автодобыча: возврат домой", true),
            SettingSpec::choice("automine_trigger", "Автодобыча: условие возврата", ["ИНВЕНТАРЬ", "ПРОЧНОСТЬ", "АЛМАЗЫ"], 0),
            SettingSpec::range("automine_target", "Автодобыча: алмазов до возврата", 1.0, 64.0, 1.0, 16.0),
            SettingSpec::toggle("automine_bridge", "Автодобыча: умные мосты", true),
            SettingSpec::toggle("automine_smooth", "Автодобыча: плавное движение", true),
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
            SettingSpec::toggle("glassblock", "Стекло блока", true),
            SettingSpec::choice("glass_color", "Стекло: цвет", ["ОСНОВНОЙ", "БЕЛЫЙ", "ЛЕДЯНОЙ", "ФИОЛЕТОВЫЙ"], 0),
            SettingSpec::range("glass_alpha", "Стекло: прозрачность, %", 4.0, 40.0, 1.0, 16.0),
            SettingSpec::range("glass_width", "Стекло: толщина контура", 1.0, 5.0, 0.5, 2.0),
            SettingSpec::toggle("glass_edges", "Стекло: светящиеся края", true),
            SettingSpec::toggle("glass_through", "Стекло: сквозь стены", true),
            SettingSpec::toggle("glass_shimmer", "Стекло: блик", true),
            SettingSpec::toggle("trails", "Следы", false),
            SettingSpec::toggle("keystrokes", "Нажатия клавиш", false),
            SettingSpec::toggle("cps", "Счётчик кликов", false),
            SettingSpec::toggle("potionhud", "Эффекты зелий", false),
            SettingSpec::toggle("killeffect", "Эффекты убийства", true),
            SettingSpec::choice("killeffect_style", "Стиль убийства", ["МОЛНИЯ", "ВЗРЫВ", "САЛЮТ", "ОБЛАКО", "ПРЕДМЕТЫ", "РАКЕТА"], 0),
            SettingSpec::toggle("hitcolor", "Hit Color", true),
            SettingSpec::choice("hitcolor_mode", "Hit Color: режим", ["ЦВЕТ", "ГРАДИЕНТ", "RGB"], 0),
            SettingSpec::range("hitcolor_alpha", "Hit Color: прозрачность, %", 5.0, 100.0, 5.0, 60.0),
            SettingSpec::range("hitcolor_r", "Hit Color: красный", 0.0, 255.0, 1.0, 255.0),
            SettingSpec::range("hitcolor_g", "Hit Color: зелёный", 0.0, 255.0, 1.0, 45.0),
            SettingSpec::range("hitcolor_b", "Hit Color: синий", 0.0, 255.0, 1.0, 140.0),
            SettingSpec::range("hitcolor_r2", "Hit Color: красный 2", 0.0, 255.0, 1.0, 90.0),
            SettingSpec::range("hitcolor_g2", "Hit Color: зелёный 2", 0.0, 255.0, 1.0, 200.0),
            SettingSpec::range("hitcolor_b2", "Hit Color: синий 2", 0.0, 255.0, 1.0, 255.0),
            SettingSpec::toggle("killfx", "Kill FX", true),
            SettingSpec::toggle("glow", "Светящиеся контуры", false),
            SettingSpec::toggle("lowfire", "Низкий огонь", false),
            SettingSpec::toggle("clearwater", "Прозрачная вода", false),
            SettingSpec::toggle("armorhud", "Снаряжение", false),
            SettingSpec::toggle("chestfinder", "Поиск сундуков", false),
            SettingSpec::range("chest_radius", "Радиус сундуков", 16.0, 1000.0, 1.0, 1000.0),
            SettingSpec::toggle("cosmetics", "Плащ и крылья", false),
            SettingSpec::choice("cosmetic_style", "Стиль косметики", ["ПЛАЩ", "КРЫЛЬЯ", "НИМБ"], 0),
            SettingSpec::choice("trail_style", "Стиль следа", ["ТОЧКИ", "ЛИНИЯ"], 0),
            SettingSpec::toggle("tnttimer", "Таймер TNT", false),
            SettingSpec::toggle("crystaltimer", "Таймер кристаллов", false),
            SettingSpec::toggle("pearlprediction", "Траектория жемчуга", false),
            SettingSpec::toggle("nametags", "Имена через стены", false),
            SettingSpec::choice("nametags_targets", "Имена через стены: цели", ["ВСЕ", "ТОЛЬКО МОБЫ"], 0),
            SettingSpec::toggle("chams", "Подсветка через стены", false),
            SettingSpec::toggle("breadcrumbs", "Следы пути", false),
            SettingSpec::range("speed", "Скорость камеры", fc::MIN_SPEED, fc::MAX_SPEED, fc::SPEED_STEP, fc::DEFAULT_SPEED),
            SettingSpec::range("ka_range", "Дальность килауры", 2.5, 6.0, 0.1, 3.0),
            SettingSpec::range("ka_speed", "Скорость наведения", 1.0, 100.0, 1.0, 40.0),
            SettingSpec::choice("ka_version", "Версия килауры", ["V2: КРИТ", "V3: ОБХОД", "V5: BEDWARS", "V6: ПРЕДИКТ", "V6: ФАНТАЙМ"], 0),
            SettingSpec::toggle("ka_v6_crit", "Килаура V6: криты", true),
            SettingSpec::range("ka_noise", "Разброс прицела V3/V6", 0.0, 10.0, 0.5, 2.5),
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
            SettingSpec::toggle("particles", "Частицы удара", true),
            SettingSpec::toggle("particle_crit", "Частицы крита", true),
            SettingSpec::toggle("particle_sharpness", "Частицы остроты", true),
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
            SettingSpec::choice("particle_style", "Стиль частиц", ["КРИТ", "ЧАРЫ", "ИСКРЫ", "ПЫЛЬ", "ГРАДИЕНТ"], 0),
            SettingSpec::choice("particle_color_mode", "Цвет частиц", ["ОСНОВНОЙ", "СВОЙ ЦВЕТ", "РАДУГА"], 0),
            SettingSpec::range("particle_r", "Частицы: красный", 0.0, 255.0, 1.0, 90.0),
            SettingSpec::range("particle_g", "Частицы: зелёный", 0.0, 255.0, 1.0, 200.0),
            SettingSpec::range("particle_b", "Частицы: синий", 0.0, 255.0, 1.0, 255.0),
            SettingSpec::range("particle_r2", "Частицы: красный 2", 0.0, 255.0, 1.0, 185.0),
            SettingSpec::range("particle_g2", "Частицы: зелёный 2", 0.0, 255.0, 1.0, 110.0),
            SettingSpec::range("particle_b2", "Частицы: синий 2", 0.0, 255.0, 1.0, 255.0),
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
        self.load_account(host);
        self.combat_clock(host);
        self.storage.lock().unwrap_or_else(|p| p.into_inner()).tick(host,
            on(host, "chestfinder"), f64_of(host, "chest_radius", 1000.0).clamp(16.0,1000.0), tick);
        if tick % 20 == 1 {
            self.ping.store(host.client_session().client_latency().filter(|latency| *latency > 0).unwrap_or(u32::MAX), Relaxed);
        }
        if let Some(player) = host.local_player() {
            LOCAL_ID.store(player.entity().id(), Relaxed);
            let health = host
                .living(player.entity())
                .and_then(|living| living.health(host))
                .unwrap_or(0.0);
            let previous = f32::from_bits(self.local_hp.load(Relaxed));
            if health > 0.0 {
                if previous > 0.0 && health < previous && on(host, "hitcolor") {
                    let bounds = player.entity().bounding_box(host).unwrap_or([
                        [0.0, 0.0, 0.0],
                        [0.6, 1.8, 0.6],
                    ]);
                    self.add_hit_fx(host, 0, bounds[0], bounds[1], tick);
                }
                self.local_hp.store(health.to_bits(), Relaxed);
            } else {
                self.local_hp.store(0, Relaxed);
            }
        } else {
            LOCAL_ID.store(0, Relaxed);
            self.hit_watch.lock().unwrap_or_else(|p| p.into_inner()).clear();
            self.local_hp.store(0, Relaxed);
        }
        self.update_freelook(host);
        self.update_hit_effects(host);
        self.tick_visual_fx(host, tick);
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

    fn render_living_pre(&self, host: &dyn ClientHost, event: &mut RenderLivingPreEvent<'_>) -> Flow {
        let id = event.entity.id;
        if id == 0 || id == LOCAL_ID.load(Relaxed) {
            return Flow::Continue;
        }
        let now = self.tick.load(Relaxed);
        // Kill FX: hide the vanilla dying body and let the procedural effect
        // (drawn in the world pass) take its place.
        if event.entity.death_time > 0 && on(host, "killfx") {
            if let Some(bounds) = host.entity(id).and_then(|e| e.bounding_box(host)) {
                let mut bodies = self.dying.lock().unwrap_or_else(|p| p.into_inner());
                if !bodies.iter().any(|body| body.id == id) {
                    if bodies.len() >= 24 {
                        bodies.remove(0);
                    }
                    let seed = id.wrapping_mul(2_654_435_761) ^ now.wrapping_mul(40_503);
                    bodies.push(DyingBody {
                        id,
                        at: Aabb::from_corners(bounds[0], bounds[1]).center(),
                        min: bounds[0],
                        max: bounds[1],
                        started: now,
                        seed,
                        effect_done: false,
                    });
                }
            }
            event.cancelled = true;
            return Flow::Continue;
        }
        // Hit Color: the vanilla hurt flash starts at hurt_time 9; queue the
        // entity so the next tick can flash it in the chosen colour.
        if event.entity.hurt_time >= 9 && on(host, "hitcolor") {
            let mut pending = self.pending_hits.lock().unwrap_or_else(|p| p.into_inner());
            if pending.len() < 64 && !pending.iter().any(|(p, since)| *p == id && now.wrapping_sub(*since) < 3) {
                pending.push((id, now));
            }
        }
        Flow::Continue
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
        self.hit_fx.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.pending_hits.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.kill_events.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.dying.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.timer_entities.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.breadcrumbs.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.hit_watch.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.local_hp.store(0, Relaxed);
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
        // Critical hits need the player not to sprint. V3 and v6-without-crits
        // are the exceptions: they attack while running, so sprint is left
        // untouched there.
        let ka_ver = if on(host, "killaura") { Mod::ka_version(host) } else { 255 };
        let ka_no_crits = ka_ver == 1 || (ka_ver >= 3 && !Mod::ka_v6_crits(host));
        if on(host, "criticals") || on(host, "hvh")
            || (on(host, "killaura") && !ka_no_crits)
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
        let mod_api::text::TextContent::Literal(username) = &event.username.content else {
            return;
        };
        let base = profile_base_name();
        if ctx_on(context, "nickswitcher") {
            let style = context
                .setting(ID, "nick_style")
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            if let Some(display_name) = nickname::display_alias(username, base, style) {
                *event.displayname = Text::literal(display_name);
                return;
            }
        }
        if let Some(display_name) = self.live_display_for(username) {
            *event.displayname = Text::literal(display_name);
        }
    }

    /// Server side (singleplayer / LAN host): the Tab list shows the live nick too.
    fn player_tab_list_name_format(
        &self,
        context: &dyn LoopContext,
        event: &mut mod_api::PlayerTabListNameFormatEvent<'_>,
    ) {
        let base = profile_base_name();
        if ctx_on(context, "nickswitcher") {
            let style = context
                .setting(ID, "nick_style")
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            if let Some(display_name) = nickname::display_alias(event.name, base, style) {
                *event.display_name = Some(Text::literal(display_name));
                return;
            }
        }
        if let Some(display_name) = self.live_display_for(event.name) {
            *event.display_name = Some(Text::literal(display_name));
        }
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
            event.batch.fill_gradient([0.0, 0.0, w, h], 0x4d07090d, 0x8005080b);
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_render_pre(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPreEvent<'_>) -> Flow {
        if event.screen.id == "title" {
            // Replace the vanilla panorama title with our winter screen.
            return Flow::Cancel;
        }
        if on(host, "guiblur") && host.playing() && event.screen.id != "chat" {
            let _ = host.apply_screen_blur();
        }
        Flow::Continue
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() == Some(ID) {
            self.draw_menu(host, &mut *event.draw, event.screen.mouse);
            return;
        }
        if event.screen.id == "title" {
            let mouse = event.screen.mouse;
            let partial = event.screen.partial_tick;
            self.draw_title_screen(host, &mut *event.draw, mouse, partial);
        }
    }

    fn screen_closing(&self, _: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        if event.screen.id == "mod" {
            self.set_menu(false);
            self.killaura.lock().unwrap_or_else(|p|p.into_inner()).pause(aura::Status::Paused);
        }
        if event.screen.id == "title" {
            self.acct_open.store(false, Relaxed);
            self.acct_focus.store(false, Relaxed);
        }
    }

    fn screen_char_typed_pre(
        &self,
        _host: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        if event.screen.id == "title" && self.acct_open.load(Relaxed) {
            let editing = self.acct_focus.load(Relaxed) && event.modifiers & 0b1110 == 0;
            if editing {
                let c = event.c;
                if c.is_ascii_alphanumeric() || c == '_' {
                    let mut input = self.acct_input.lock().unwrap_or_else(|p| p.into_inner());
                    if input.len() < 16 {
                        input.push(c);
                        drop(input);
                        if let Ok(mut msg) = self.acct_msg.lock() {
                            msg.clear();
                        }
                    }
                }
            }
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() == Some(ID) {
            return self.key_multi(host, event);
        }
        if event.screen.id == "title" && self.acct_open.load(Relaxed) {
            return self.acct_key(host, event);
        }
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
        if host.mod_screen() == Some(ID) {
            return self.mouse_press_multi(host, event);
        }
        if event.screen.id == "title" {
            return self.title_mouse(host, event);
        }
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
        if host.mod_screen() == Some(ID) {
            return self.scroll_multi(host, event);
        }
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
        if host.mod_screen() == Some(ID) {
            return self.drag_multi(host, event);
        }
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
        if on(host, "nametags") {
            flags |= ESP_NAMETAGS;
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
        let nametags = on(host, "nametags");
        let query_range = esp_range
            .max(esp3d_range)
            .max(tracer_range)
            .max(if nametags { 256.0 } else { 8.0 });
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
                let players_only = host.setting_choice("esp_targets").unwrap_or(0) == 0;
                let mut drawn = 0;
                for i in order {
                    if drawn >= limit {
                        break;
                    }
                    let item = &cache.items[i];
                    if players_only && !item.player {
                        continue;
                    }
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
                        let card_w = if hearts { 92.0 } else { 76.0 };
                        let card_h = if hearts { 27.0 } else { 21.0 };
                        let mut cx = sx + 10.0;
                        if cx + card_w > w - 4.0 {
                            cx = sx - card_w - 10.0;
                        }
                        cx = cx.clamp(4.0, (w - card_w - 4.0).max(4.0));
                        let cy = (sy - card_h * 0.5).clamp(4.0, (h - card_h - 4.0).max(4.0));
                        let card = [cx, cy, card_w, card_h];
                        // Compact minimal plate with a single accent tick.
                        fill_round(batch, card, 4.0, 0xcc0b1220);
                        round_outline(
                            batch,
                            card,
                            4.0,
                            if self.hit_flash.load(Relaxed) > 0 { accent } else { 0x26ffffff },
                        );
                        fill_round(
                            batch,
                            [card[0], card[1] + 4.0, 2.0, card_h - 8.0],
                            1.0,
                            accent,
                        );
                        let raw_name = if item.label.is_empty() { "target" } else { item.label.as_str() };
                        let dm = logic::meters(dist);
                        let dw = batch.text_width(&dm);
                        menu::text_fit(batch, raw_name, [card[0] + 7.0, card[1] + 4.0], card_w - dw - 14.0, TXT);
                        batch.text(&dm, [card[0] + card_w - dw - 6.0, card[1] + 4.0], TXT2, false);
                        let hp = item.hp;
                        let col = if hp > 0.6 {
                            GOOD
                        } else if hp > 0.3 {
                            WARN
                        } else {
                            BAD
                        };
                        if hearts {
                            draw_hearts(batch, card[0] + 6.0, card[1] + 15.0, 0.8, 0.55, hp, 10);
                        } else {
                            bar(batch, [card[0] + 6.0, card[1] + 15.0, card_w - 12.0, 2.0], hp, col);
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
        // Release the shared snapshot before the HUD helpers below take it again.
        drop(snapshot);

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

        // Hit Color: coloured screen-edge vignette when the local player is hurt.
        self.draw_hitcolor_vignette(host, batch, w, h);
        // Primed TNT fuse and end-crystal timers over the world.
        self.draw_timers(host, batch, w, h, accent);
        // Nametags: names, distances and health bars over entities through walls.
        self.draw_nametags(host, batch, w, h, accent);
    }

    /// Coloured vignette around the screen edges for a local-player hit.
    fn draw_hitcolor_vignette(
        &self,
        host: &dyn ClientHost,
        batch: &mut dyn DrawContext,
        w: f32,
        h: f32,
    ) {
        let now = self.tick_now();
        let fx = self
            .hit_fx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|f| f.entity == 0)
            .copied();
        let Some(fx) = fx else { return };
        let age = now.wrapping_sub(fx.started);
        if age >= HIT_FX_TICKS {
            return;
        }
        let t = (age as f32 / HIT_FX_TICKS as f32).clamp(0.0, 1.0);
        let fade = 1.0 - t;
        let (bottom, top, opacity) = hitcolor_palette(host, now, fx.seed);
        let a = (opacity * fade * 0.95).clamp(0.0, 1.0);
        let edge_col = visuals::argb(a, top);
        let clear = 0x0000_0000u32;
        let thick = (h * 0.11).clamp(22.0, 64.0);
        // Solid bright frame.
        batch.fill([0.0, 0.0, w, 3.0], edge_col);
        batch.fill([0.0, h - 3.0, w, 3.0], edge_col);
        batch.fill([0.0, 0.0, 3.0, h], edge_col);
        batch.fill([w - 3.0, 0.0, 3.0, h], edge_col);
        // Top and bottom fade into the centre.
        batch.fill_gradient([0.0, 0.0, w, thick], edge_col, clear);
        batch.fill_gradient([0.0, h - thick, w, thick], clear, edge_col);
        // Left and right bands as slices fading toward the centre.
        let slices = 5;
        let bw = thick / slices as f32;
        for k in 0..slices {
            let f = (1.0 - k as f32 / slices as f32) * 0.6;
            let col = visuals::argb((a * f).clamp(0.0, 1.0), visuals::mix_rgb(bottom, top, 0.5));
            batch.fill([k as f32 * bw, 0.0, bw + 0.5, h], col);
            batch.fill([w - (k as f32 + 1.0) * bw, 0.0, bw + 0.5, h], col);
        }
    }

    /// TNT fuse and end-crystal timers projected above each tracked entity.
    fn draw_timers(
        &self,
        host: &dyn ClientHost,
        batch: &mut dyn DrawContext,
        w: f32,
        h: f32,
        accent: u32,
    ) {
        if !on(host, "tnttimer") && !on(host, "crystaltimer") {
            return;
        }
        let now = self.tick_now();
        let timers: Vec<TrackedTimer> = self
            .timer_entities
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        for timer in timers {
            let age = now.wrapping_sub(timer.since);
            let (label, color, fraction) = if timer.crystal {
                let life = age.min(100);
                (
                    format!("{:.1}s", life as f32 / 20.0),
                    accent_glow(0x9fdcff, 0xff),
                    (1.0 - life as f32 / 100.0).clamp(0.0, 1.0),
                )
            } else {
                let left = 80u32.saturating_sub(age);
                let color = if left <= 20 {
                    BAD
                } else if left <= 45 {
                    WARN
                } else {
                    accent
                };
                (
                    format!("{:.1}s", left as f32 / 20.0),
                    accent_glow(color, 0xff),
                    left as f32 / 80.0,
                )
            };
            let Some(p) = host.project([timer.pos[0], timer.pos[1] + 1.0, timer.pos[2]]) else {
                continue;
            };
            let sx = (p[0] + 1.0) * 0.5 * w;
            let sy = (1.0 - p[1]) * 0.5 * h;
            if sx < -40.0 || sx > w + 40.0 || sy < -30.0 || sy > h + 30.0 {
                continue;
            }
            let tw = batch.text_width(&label);
            let rect = [sx - tw * 0.5 - 5.0, sy - 18.0, tw + 10.0, 13.0];
            fill_round(batch, rect, 3.0, 0xaa000000);
            batch.fill([rect[0] + 3.0, rect[1] + rect[3] - 1.5, (rect[2] - 6.0) * fraction, 1.5], color);
            batch.text(&label, [sx - tw * 0.5, sy - 17.0], color, true);
            let kind = if timer.crystal { "CRYSTAL" } else { "TNT" };
            let kw = batch.text_width(kind) * 0.65;
            scaled_text(batch, sx - kw * 0.5, sy - 28.0, kind, TXT2, 0.65);
        }
    }

    /// Nametags: names with distance and a health bar, visible through walls.
    fn draw_nametags(
        &self,
        host: &dyn ClientHost,
        batch: &mut dyn DrawContext,
        w: f32,
        h: f32,
        accent: u32,
    ) {
        if !on(host, "nametags") {
            return;
        }
        let snapshot = self.esp_snapshot(host);
        let mobs_only = host.setting_choice("nametags_targets").unwrap_or(0) == 1;
        let esp_players = on(host, "esp")
            && (on(host, "esp_box") || on(host, "esp_name") || on(host, "esp_hp"));
        let esp_range = snapshot.as_ref().map(|cache| cache.esp_range).unwrap_or(0.0);
        let Some(cache) = snapshot.as_ref() else { return };
        let mut order: Vec<usize> = cache
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                item.dist <= 256.0
                    && !(item.player
                        && (mobs_only || (esp_players && item.dist <= esp_range)))
            })
            .map(|(i, _)| i)
            .collect();
        order.sort_by(|a, b| cache.items[*b].dist.total_cmp(&cache.items[*a].dist));
        let limit = if on(host, "fpsboost") { 16 } else { 32 };
        let mut drawn = 0;
        for i in order {
            if drawn >= limit {
                break;
            }
            let item = &cache.items[i];
            let Some(p) = host.project([item.center[0], item.max_y + 0.35, item.center[2]]) else {
                continue;
            };
            let sx = (p[0] + 1.0) * 0.5 * w;
            let sy = (1.0 - p[1]) * 0.5 * h;
            if sx < -70.0 || sx > w + 70.0 || sy < -30.0 || sy > h + 30.0 {
                continue;
            }
            drawn += 1;
            let hp_col = if item.hp > 0.6 {
                GOOD
            } else if item.hp > 0.3 {
                WARN
            } else {
                BAD
            };
            let color = if item.player { accent_glow(accent, 0xff) } else { TXT };
            let tw = batch.text_width(&item.label);
            let bw = tw + 10.0;
            let x = (sx - bw * 0.5).clamp(2.0, (w - bw - 2.0).max(2.0));
            let y = (sy - 14.0).clamp(2.0, (h - 18.0).max(2.0));
            fill_round(batch, [x, y, bw, 14.0], 3.0, 0xaa000000);
            batch.fill([x + 2.0, y, 1.5, 14.0], if item.player { accent } else { hp_col });
            batch.text(&item.label, [x + 5.0, y + 3.0], color, item.player);
            batch.fill([x + 4.0, y + 15.0, bw - 8.0, 2.0], 0x99000000);
            batch.fill([x + 4.0, y + 15.0, (bw - 8.0) * item.hp.clamp(0.0, 1.0), 2.0], hp_col);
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

    /// Blue route line and the start-point beacon for Auto Mine.
    fn draw_automine(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        let (home, route, returning) = {
            let miner = self.mining.lock().unwrap_or_else(|p| p.into_inner());
            (miner.home_point(), miner.route_points(), miner.returning())
        };
        let Some(player) = host.local_player() else { return };
        let Some(position) = player.entity().position(host) else { return };
        let (line, glow) = if returning {
            (0xffffb454u32, 0x30ffb454u32)
        } else {
            (0xff3fa9ffu32, 0x443fa9ffu32)
        };
        let mut lines: Vec<WorldLine> = Vec::new();
        let mut previous = [position[0], position[1] + 0.06, position[2]];
        for (i, point) in route.iter().enumerate() {
            if i >= 320 { break; }
            let at = [point[0] as f64 + 0.5, point[1] as f64 + 0.06, point[2] as f64 + 0.5];
            if logic::horizontal_distance(previous, at) > 48.0 {
                previous = at;
                continue;
            }
            lines.push(WorldLine::new(previous, at, glow, 5.0, WorldDepth::ThroughWalls));
            lines.push(WorldLine::new(previous, at, line, 1.6, WorldDepth::ThroughWalls));
            previous = at;
        }
        if let Some(home) = home {
            let base = [home[0] as f64 + 0.5, home[1] as f64 + 0.02, home[2] as f64 + 0.5];
            let pulse = (self.tick_now() % 40) as f64 / 40.0;
            let top = [base[0], base[1] + 2.4 + pulse * 1.4, base[2]];
            lines.push(WorldLine::new(base, top, 0x443fa9ff, 8.0, WorldDepth::ThroughWalls));
            lines.push(WorldLine::new(base, top, 0xff62b8ff, 2.4, WorldDepth::ThroughWalls));
            let radius = 0.55 + pulse * 0.3;
            for i in 0..20 {
                let a0 = i as f64 / 20.0 * std::f64::consts::TAU;
                let a1 = (i + 1) as f64 / 20.0 * std::f64::consts::TAU;
                lines.push(WorldLine::new(
                    [base[0] + a0.cos() * radius, base[1] + 0.03, base[2] + a0.sin() * radius],
                    [base[0] + a1.cos() * radius, base[1] + 0.03, base[2] + a1.sin() * radius],
                    0xff62b8ff, 1.6, WorldDepth::ThroughWalls,
                ));
            }
            // Small diamond over the beam.
            let t = [base[0], base[1] + 3.15, base[2]];
            let d = 0.22;
            for (a, b) in [
                ([t[0], t[1] - d, t[2]], [t[0] + d, t[1], t[2]]),
                ([t[0] + d, t[1], t[2]], [t[0], t[1] + d, t[2]]),
                ([t[0], t[1] + d, t[2]], [t[0] - d, t[1], t[2]]),
                ([t[0] - d, t[1], t[2]], [t[0], t[1] - d, t[2]]),
            ] {
                lines.push(WorldLine::new(a, b, 0xff8fd0ff, 2.0, WorldDepth::ThroughWalls));
            }
        }
        let _ = draw.lines(&lines);
    }

    // ---- Winter title screen and offline accounts -------------------------

    /// Account nickname saved in the manager, shown in place of the launched
    /// profile name for the local player (nametag, chat, Tab list).
    fn live_display_for(&self, username: &str) -> Option<String> {
        let live = self.live_nick.lock().unwrap_or_else(|p| p.into_inner());
        nickname::live_display(username, profile_base_name(), &live).map(str::to_owned)
    }

    fn load_account(&self, host: &dyn ClientHost) {
        if self.acct_loaded.swap(true, Relaxed) {
            return;
        }
        let mut name = String::new();
        let mut skin = 0u32;
        let mut live = String::new();
        if let Ok(path) = ConfigPath::new("account.json")
            && let Ok(bytes) = host.data_files().read(&path)
            && let Ok(text) = String::from_utf8(bytes)
            && let Some((n, s)) = parse_account(&text)
        {
            if nickname::valid_offline_name(&n) {
                live = n.clone();
            }
            name = n;
            skin = s;
        }
        if !nickname::valid_offline_name(&name) {
            name = "Steve".to_owned();
        }
        if skin == 0 {
            skin = skin_from_name(&name);
        }
        *self.acct_input.lock().unwrap_or_else(|p| p.into_inner()) = name;
        *self.live_nick.lock().unwrap_or_else(|p| p.into_inner()) = live;
        self.acct_skin.store(skin, Relaxed);
    }

    fn set_acct_msg(&self, text: &str, good: bool) {
        *self.acct_msg.lock().unwrap_or_else(|p| p.into_inner()) = text.to_owned();
        self.acct_msg_good.store(good, Relaxed);
    }

    fn open_accounts(&self, host: &dyn ClientHost) {
        self.load_account(host);
        self.acct_open.store(true, Relaxed);
        self.acct_focus.store(true, Relaxed);
        self.set_acct_msg("", true);
        play_ui(host, "minecraft:ui.button.click");
    }

    fn close_accounts(&self, host: &dyn ClientHost) {
        self.acct_open.store(false, Relaxed);
        self.acct_focus.store(false, Relaxed);
        play_ui(host, "minecraft:ui.button.click");
    }

    fn new_skin(&self, host: &dyn ClientHost) {
        let old = self.acct_skin.load(Relaxed);
        let mut seed = xorshift64(time_seed() ^ 0x9e37_79b9 ^ (old as u64).wrapping_mul(0x1000_0001)) as u32 | 1;
        if seed == old {
            seed = seed.wrapping_add(2);
        }
        self.acct_skin.store(seed, Relaxed);
        self.set_acct_msg("Новый скин готов — нажмите «Сохранить».", true);
        play_ui(host, "minecraft:ui.button.click");
    }

    fn random_account_action(&self, host: &dyn ClientHost) {
        let (name, skin) = random_account();
        *self.acct_input.lock().unwrap_or_else(|p| p.into_inner()) = name;
        self.acct_skin.store(skin, Relaxed);
        self.acct_focus.store(true, Relaxed);
        self.set_acct_msg("Случайный ник и скин готовы — нажмите «Сохранить».", true);
        play_ui(host, "minecraft:ui.button.click");
    }

    fn save_account(&self, host: &dyn ClientHost) {
        let name = self
            .acct_input
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .trim()
            .to_owned();
        if !nickname::valid_offline_name(&name) {
            self.set_acct_msg("Ник: 1–16 символов, латиница, цифры и _", false);
            play_ui(host, "minecraft:ui.button.click");
            return;
        }
        if self.acct_skin.load(Relaxed) == 0 {
            self.acct_skin.store(skin_from_name(&name), Relaxed);
        }
        let skin = self.acct_skin.load(Relaxed);
        let json = account_json(&name, skin);
        let result = ConfigPath::new("account.json")
            .map_err(|e| format!("{e:?}"))
            .and_then(|path| {
                host.data_files()
                    .write(&path, json.as_bytes())
                    .map_err(|e| format!("{e:?}"))
            });
        match result {
            Ok(()) => {
                *self.acct_input.lock().unwrap_or_else(|p| p.into_inner()) = name.clone();
                *self.live_nick.lock().unwrap_or_else(|p| p.into_inner()) = name.clone();
                self.set_acct_msg(
                    &format!("Сохранено! Ник {name} применён сразу — перезапуск не нужен."),
                    true,
                );
            }
            Err(err) => self.set_acct_msg(&format!("Не удалось сохранить: {err}"), false),
        }
        play_ui(host, "minecraft:ui.button.click");
    }

    fn acct_key(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        let first = !event.repeat;
        match event.key {
            "key.keyboard.escape" => {
                if !self.acct_focus.swap(false, Relaxed) {
                    self.close_accounts(host);
                }
            }
            "key.keyboard.enter" if first => self.save_account(host),
            "key.keyboard.tab" if first => {
                let focused = !self.acct_focus.load(Relaxed);
                self.acct_focus.store(focused, Relaxed);
            }
            "key.keyboard.backspace" => {
                if self.acct_focus.load(Relaxed) {
                    self.acct_input
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .pop();
                    self.acct_msg
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clear();
                }
            }
            _ => {}
        }
        Flow::Cancel
    }

    fn title_mouse(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        self.load_account(host);
        let m = event.screen.mouse;
        let w = event.screen.rect[2];
        let h = event.screen.rect[3];
        if self.acct_open.load(Relaxed) {
            if event.button != 0 {
                return Flow::Cancel;
            }
            let l = acct_layout(w, h);
            if point_in(l.close, m) || point_in(l.cancel_btn, m) {
                self.close_accounts(host);
                return Flow::Cancel;
            }
            if !point_in(l.panel, m) {
                self.close_accounts(host);
                return Flow::Cancel;
            }
            if point_in(l.input, m) {
                self.acct_focus.store(true, Relaxed);
                return Flow::Cancel;
            }
            self.acct_focus.store(false, Relaxed);
            if point_in(l.skin_btn, m) {
                self.new_skin(host);
            } else if point_in(l.random_btn, m) {
                self.random_account_action(host);
            } else if point_in(l.save_btn, m) {
                self.save_account(host);
            }
            return Flow::Cancel;
        }
        if event.button != 0 {
            return Flow::Continue;
        }
        let nick = self.acct_input.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let zones = title_zones(w, h, chip_width(&nick));
        if point_in(zones.chip, m) || point_in(zones.accounts, m) {
            self.open_accounts(host);
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn draw_winter_scene(&self, batch: &mut dyn DrawContext, w: f32, h: f32, accent: u32, t: f32) {
        // Night sky.
        batch.fill_gradient([0.0, 0.0, w, h * 0.56], 0xff050916, 0xff132b4d);
        batch.fill_gradient([0.0, h * 0.56, w, h * 0.44], 0xff132b4d, 0xff33587f);

        // Aurora ribbons.
        let ribbons = [
            with_alpha(accent, 0x2c),
            with_alpha(0x5ad8ff, 0x26),
            with_alpha(0x9a7dff, 0x20),
        ];
        for (i, c) in ribbons.iter().enumerate() {
            let sway = (t * 0.22 + i as f32 * 2.1).sin() * w * 0.035;
            let bx = w * (0.06 + i as f32 * 0.27) + sway;
            let bw = w * 0.18;
            let base = *c & 0x00ff_ffff;
            // Soft-edged ribbon made of narrow vertical strips that fade at
            // the sides.
            let strips: [f32; 7] = [0.10, 0.34, 0.66, 1.0, 0.66, 0.34, 0.10];
            let sw = bw / strips.len() as f32;
            for (j, weight) in strips.iter().enumerate() {
                let sx = bx + j as f32 * sw;
                let a = (((*c >> 24) as f32) * weight) as u32;
                batch.fill_gradient(
                    [sx, h * 0.03, sw + 0.6, h * 0.44],
                    (a << 24) | base,
                    base,
                );
            }
        }

        // Stars.
        for i in 0..46u32 {
            let a = hash32(i.wrapping_mul(0x9e37_79b1) ^ 0x51f0_a3c7);
            let b = hash32(i.wrapping_mul(0x85eb_ca6b) ^ 0x27d4_eb2f);
            let sx = (a % 1000) as f32 / 1000.0 * w;
            let sy = (b % 1000) as f32 / 1000.0 * h * 0.5;
            let tw = 0.55 + 0.45 * (t * (1.1 + (i % 5) as f32 * 0.35) + (a % 17) as f32 * 0.37).sin();
            let alpha = (tw * 215.0) as u32;
            let size = if i % 7 == 0 { 2.0 } else { 1.0 };
            batch.fill([sx.floor(), sy.floor(), size, size], with_alpha(0xffdbe9ff, alpha));
        }

        // Moon with a soft halo.
        let md = (h * 0.115).clamp(18.0, 46.0);
        let mx = (w * 0.82 - md * 0.5).round();
        let my = (h * 0.13).round();
        fill_round(batch, [mx - md * 0.7, my - md * 0.7, md * 2.4, md * 2.4], md * 1.2, 0x0abfe0ff);
        fill_round(batch, [mx - md * 0.35, my - md * 0.35, md * 1.7, md * 1.7], md * 0.85, 0x14cfe9ff);
        fill_round(batch, [mx, my, md, md], md * 0.5, 0xffedf5ff);
        fill_round(batch, [mx + md * 0.20, my + md * 0.24, md * 0.24, md * 0.24], md * 0.12, 0x38c6d6ea);
        fill_round(batch, [mx + md * 0.55, my + md * 0.50, md * 0.15, md * 0.15], md * 0.075, 0x30c6d6ea);

        // Distant mountain ranges.
        let ground = h * 0.72;
        let far = [
            (-0.04, 0.56, 0.22), (0.14, 0.48, 0.18), (0.30, 0.58, 0.20), (0.50, 0.50, 0.24),
            (0.70, 0.57, 0.18), (0.86, 0.47, 0.22), (1.04, 0.55, 0.18),
        ];
        for (xf, pf, hwf) in far {
            let px = w * xf;
            let py = h * pf;
            let hw = w * hwf;
            batch.quad([[px - hw, ground], [px - 0.7, py], [px + 0.7, py], [px + hw, ground]], 0xff2a4869);
            let sy = py + (ground - py) * 0.26;
            let sw = hw * 0.30;
            batch.quad([[px - sw, sy], [px - 0.4, py], [px + 0.4, py], [px + sw, sy]], 0x99d7e7fa);
        }
        let near = [
            (-0.02, 0.66, 0.20), (0.20, 0.62, 0.17), (0.42, 0.68, 0.16),
            (0.62, 0.63, 0.20), (0.84, 0.67, 0.18), (1.02, 0.64, 0.16),
        ];
        for (xf, pf, hwf) in near {
            let px = w * xf;
            let py = h * pf;
            let hw = w * hwf;
            batch.quad([[px - hw, ground], [px - 0.6, py], [px + 0.6, py], [px + hw, ground]], 0xff1b3552);
            let sy = py + (ground - py) * 0.24;
            let sw = hw * 0.28;
            batch.quad([[px - sw, sy], [px - 0.4, py], [px + 0.4, py], [px + sw, sy]], 0x88e2eefb);
        }

        // Snow ground and drifts.
        batch.fill_gradient([0.0, ground, w, h - ground], 0xffc4d8ec, 0xfff4f9ff);
        fill_round(batch, [-w * 0.20, ground - h * 0.02, w * 0.64, h * 0.17], h * 0.085, 0xffdde9f6);
        fill_round(batch, [w * 0.58, ground - h * 0.015, w * 0.62, h * 0.16], h * 0.08, 0xffe8f2fc);
        fill_round(batch, [w * 0.24, ground + h * 0.045, w * 0.52, h * 0.13], h * 0.065, 0xfff0f7fe);
        fill_round(batch, [-w * 0.10, ground + h * 0.11, w * 0.55, h * 0.14], h * 0.07, 0xfff7fbff);
        fill_round(batch, [w * 0.60, ground + h * 0.105, w * 0.55, h * 0.14], h * 0.07, 0xfff7fbff);

        // Snowy pines at the edges, clear of the menu buttons.
        let cx = (w * 0.5).floor();
        let trees = [
            (0.07, 0.24, ground + h * 0.018),
            (0.15, 0.17, ground - h * 0.004),
            (0.22, 0.28, ground + h * 0.040),
            (0.78, 0.27, ground + h * 0.042),
            (0.85, 0.19, ground + h * 0.002),
            (0.93, 0.25, ground + h * 0.020),
        ];
        for (xf, hf, by) in trees {
            let x = w * xf;
            let th = h * hf;
            let half = th * 0.36;
            if x + half > cx - 108.0 && x - half < cx + 108.0 {
                continue;
            }
            draw_pine(batch, x, by, th);
        }
    }

    fn draw_title_screen(&self, host: &dyn ClientHost, batch: &mut dyn DrawContext, mouse: [f32; 2], partial: f32) {
        self.load_account(host);
        let [w, h] = batch.size();
        let accent = acc(host);
        let t = (self.tick.load(Relaxed) as f32 + partial.clamp(0.0, 1.0)) * 0.05;
        self.draw_winter_scene(batch, w, h, accent, t);

        let nick = self.acct_input.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let z = title_zones(w, h, chip_width(&nick));
        let hover = |r: [f32; 4]| point_in(r, mouse);

        // Logo.
        let k = if w >= 420.0 { 3.4 } else { 2.8 };
        let spacing = 3.5;
        let letters = ["C", "H", "A", "P", "E", "Z"];
        let widths: Vec<f32> = letters.iter().map(|ch| batch.text_width(ch) * k).collect();
        let total: f32 = widths.iter().sum::<f32>() + spacing * (letters.len() - 1) as f32;
        let ly = (z.single[1] - 64.0).max(12.0).round();
        let mut lx = ((w - total) * 0.5).round();
        for (i, ch) in letters.iter().enumerate() {
            scaled_text(batch, lx + 1.5, ly + 1.5, ch, 0x9904_0a14, k);
            let color = if i == 5 { accent } else { 0xfff4f8ff };
            scaled_text(batch, lx, ly, ch, color, k);
            lx += widths[i] + spacing;
        }
        let underline_y = ly + 9.0 * k + 5.0;
        let line_w = (total * 0.46).min(w * 0.4).max(40.0);
        fill_round(batch, [(w - line_w) * 0.5, underline_y, line_w, 1.5], 0.75, with_alpha(accent, 0xd8));
        fill_round(batch, [(w - line_w * 0.5) * 0.5, underline_y - 1.0, line_w * 0.5, 1.0], 0.5, with_alpha(accent, 0x40));
        let sub = "AURORA CLIENT";
        let sw = tracked_w(batch, sub, 1.3);
        tracked(batch, ((w - sw) * 0.5).round(), underline_y + 5.0, sub, with_alpha(accent, 0xe0), 1.3);

        // Glass buttons over the vanilla title hitboxes.
        title_button(batch, z.single, "Одиночная игра", hover(z.single), accent, 1);
        title_button(batch, z.multi, "Сетевая игра", hover(z.multi), accent, 0);
        title_button(batch, z.realms, "Realms", hover(z.realms), accent, 0);
        let icons = [("M", "Моды"), ("F", "Друзья"), ("RU", "Язык"), ("Д", "Доступность")];
        for (i, (glyph, tip)) in icons.iter().enumerate() {
            let r = z.icons[i];
            let hov = hover(r);
            title_button(batch, r, glyph, hov, accent, 0);
            if hov {
                title_tooltip(batch, r, tip, w);
            }
        }
        title_button(batch, z.options, "Настройки…", hover(z.options), accent, 0);
        title_button(batch, z.quit, "Выйти из игры", hover(z.quit), accent, 0);
        title_button(batch, z.accounts, "Менеджер аккаунтов", hover(z.accounts), accent, 2);

        // Account chip, top right.
        let chip = z.chip;
        let chip_hover = hover(chip) && !self.acct_open.load(Relaxed);
        fill_round(batch, [chip[0], chip[1] + 1.5, chip[2], chip[3]], 6.0, 0x3304_0a14);
        fill_round(batch, chip, 6.0, if chip_hover { 0xe6223448 } else { 0xcc101a2a });
        round_outline(batch, chip, 6.0, if chip_hover { with_alpha(accent, 0xcc) } else { 0x38ffffff });
        let pixels = skin_pixels(self.acct_skin.load(Relaxed).max(1));
        let cell = 1.5;
        let sx = chip[0] + 5.0;
        let sy = chip[1] + 3.0;
        for (r, row) in pixels.iter().enumerate() {
            for (c, color) in row.iter().enumerate() {
                batch.fill([sx + c as f32 * cell, sy + r as f32 * cell, cell, cell], *color);
            }
        }
        batch.text(
            &nick,
            [chip[0] + 24.0, (chip[1] + (chip[3] - 9.0) * 0.5).round()],
            0xfff2f7ff,
            false,
        );

        // Falling snow in front of the scene.
        draw_snow(batch, w, h, t);

        // Footer.
        tracked(batch, 8.0, h - 13.0, "CHAPEZ CLIENT · WINTER", 0x66ffffff, 0.6);
        let ver = "HORIZON 26.3";
        let vw = tracked_w(batch, ver, 0.6);
        tracked(batch, w - vw - 8.0, h - 13.0, ver, 0x66ffffff, 0.6);

        if self.acct_open.load(Relaxed) {
            self.draw_accounts_panel(host, batch, mouse, w, h, accent);
        }
    }

    fn draw_accounts_panel(
        &self,
        _host: &dyn ClientHost,
        batch: &mut dyn DrawContext,
        mouse: [f32; 2],
        w: f32,
        h: f32,
        accent: u32,
    ) {
        batch.fill([0.0, 0.0, w, h], 0xa6040a14);
        let l = acct_layout(w, h);
        let hover = |r: [f32; 4]| point_in(r, mouse);
        let [px, py, pw, ph] = l.panel;

        // Glass panel.
        fill_round(batch, [px - 4.0, py + 6.0, pw + 8.0, ph], 15.0, 0x3304_0a14);
        fill_round(batch, [px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], 11.0, with_alpha(accent, 0x2e));
        fill_round(batch, l.panel, 10.0, 0xe60c1524);
        fill_round(batch, [px + 1.0, py + 1.0, pw - 2.0, ph * 0.42], 9.0, 0x0effffff);
        round_outline(batch, l.panel, 10.0, with_alpha(accent, 0x96));
        batch.fill([px + 14.0, py + 1.0, pw - 28.0, 1.0], 0x40ffffff);

        // Header.
        tracked(batch, px + 14.0, py + 12.0, "МЕНЕДЖЕР АККАУНТОВ", 0xfff4f8ff, 0.4);
        let close_hover = hover(l.close);
        if close_hover {
            fill_round(
                batch,
                [l.close[0] - 2.0, l.close[1] - 2.0, l.close[2] + 4.0, l.close[3] + 4.0],
                4.0,
                0x33ffffff,
            );
        }
        let xw = batch.text_width("x");
        batch.text(
            "x",
            [
                l.close[0] + (l.close[2] - xw) * 0.5,
                l.close[1] + (l.close[3] - 9.0) * 0.5,
            ],
            if close_hover { 0xffffffff } else { 0x99ffffff },
            false,
        );
        batch.fill([px + 14.0, py + 27.0, pw - 28.0, 1.0], 0x1cffffff);

        // Skin preview.
        let pv = l.preview;
        fill_round(batch, pv, 6.0, 0xb3060b13);
        round_outline(batch, pv, 6.0, 0x30ffffff);
        let seed = self.acct_skin.load(Relaxed).max(1);
        let pixels = skin_pixels(seed);
        let cell = 5.0;
        for (r, row) in pixels.iter().enumerate() {
            for (c, color) in row.iter().enumerate() {
                batch.fill(
                    [l.skin[0] + c as f32 * cell, l.skin[1] + r as f32 * cell, cell, cell],
                    *color,
                );
            }
        }
        batch.fill([pv[0] + 2.0, pv[1] + 2.0, pv[2] - 4.0, 1.0], 0x33ffffff);
        title_button(batch, l.skin_btn, "Новый скин", hover(l.skin_btn), accent, 0);

        // Nick field.
        let focused = self.acct_focus.load(Relaxed);
        let input_rect = l.input;
        let input_hover = hover(input_rect);
        fill_round(batch, input_rect, 5.0, 0xcc070c15);
        round_outline(
            batch,
            input_rect,
            5.0,
            if focused {
                with_alpha(accent, 0xe6)
            } else if input_hover {
                0x66ffffff
            } else {
                0x33ffffff
            },
        );
        if focused {
            round_outline(
                batch,
                [input_rect[0] - 1.0, input_rect[1] - 1.0, input_rect[2] + 2.0, input_rect[3] + 2.0],
                6.0,
                with_alpha(accent, 0x3c),
            );
        }
        let nick = self.acct_input.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let text_y = (input_rect[1] + (input_rect[3] - 9.0) * 0.5).round();
        if nick.is_empty() {
            batch.text("Введите ник", [input_rect[0] + 6.0, text_y], 0x66ffffff, false);
        } else {
            batch.text(&nick, [input_rect[0] + 6.0, text_y], 0xfff4f8ff, false);
        }
        if focused && (self.tick.load(Relaxed) / 10) % 2 == 0 {
            let nw = batch.text_width(&nick);
            batch.fill(
                [input_rect[0] + 7.0 + nw, input_rect[1] + 5.0, 1.0, 10.0],
                with_alpha(accent, 0xf0),
            );
        }
        batch.text("A-Z, a-z, 0-9 и _", [input_rect[0] + 1.0, input_rect[1] + 24.0], 0x7affffff, false);

        title_button(batch, l.random_btn, "Случайный ник", hover(l.random_btn), accent, 0);
        accent_button(batch, l.save_btn, "Сохранить", hover(l.save_btn), accent);
        title_button(batch, l.cancel_btn, "Закрыть", hover(l.cancel_btn), accent, 0);

        // Message / hint.
        let msg = self.acct_msg.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if msg.is_empty() {
            wrapped_text(
                batch,
                "Ник применится сразу, без перезапуска. Скин обновится при следующем запуске через лаунчер.",
                [px + 14.0, py + 136.0],
                pw - 28.0,
                0x66ffffff,
                2,
            );
        } else {
            let color = if self.acct_msg_good.load(Relaxed) { GOOD } else { BAD };
            wrapped_text(batch, &msg, [px + 14.0, py + 136.0], pw - 28.0, color, 3);
        }
    }

    fn draw_glass_block(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, accent: u32) {
        if !on(host, "glassblock") {
            return;
        }
        let Some(mod_api::CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else {
            return;
        };
        let base = match host.setting_choice("glass_color").unwrap_or(0) {
            1 => 0xfff2f7ff,
            2 => 0xff8fd8ff,
            3 => 0xffb79cff,
            _ => accent,
        };
        let rgb = base & 0x00ff_ffff;
        let ticks = self.tick.load(Relaxed) as f32;
        let pulse = 0.86 + 0.14 * (ticks * 0.18).sin();
        let fill_alpha = (f64_of(host, "glass_alpha", 16.0).clamp(4.0, 40.0) * 2.55 * pulse as f64).round() as u32;
        let edge_width = f64_of(host, "glass_width", 2.0).clamp(1.0, 5.0) as f32;
        let depth = if on(host, "glass_through") { WorldDepth::ThroughWalls } else { WorldDepth::Tested };
        let g = 0.006;
        let (x, y, z) = (pos.x as f64, pos.y as f64, pos.z as f64);
        let (x0, y0, z0) = (x - g, y - g, z - g);
        let (x1, y1, z1) = (x + 1.0 + g, y + 1.0 + g, z + 1.0 + g);
        let corners = [
            [x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1],
            [x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1],
        ];
        const FACES: [[usize; 4]; 6] = [
            [0, 1, 2, 3], [7, 4, 5, 6], [4, 0, 1, 5], [7, 3, 2, 6], [4, 0, 3, 7], [5, 1, 2, 6],
        ];
        let mut quads: Vec<WorldQuad> = Vec::with_capacity(9);
        for (i, face) in FACES.iter().enumerate() {
            let a = if i == 1 {
                fill_alpha
            } else {
                (fill_alpha as f32 * 0.72) as u32
            };
            quads.push(WorldQuad::new(face.map(|k| corners[k]), (a.min(255) << 24) | rgb, depth));
        }
        if on(host, "glass_shimmer") {
            let phase = (ticks / 46.0).fract() as f64;
            let band = 0.16f64;
            let u = -band + phase * (1.0 + band * 2.0);
            let xa = (x0 + u).max(x0);
            let xb = (x0 + u + band).min(x1);
            if xb > xa {
                let sh_alpha = ((fill_alpha as f32) * 2.0).clamp(28.0, 116.0) as u32;
                let sh = (sh_alpha << 24) | mix_rgb(rgb, 0xffffff, 0.72);
                // Top face band, keeping the face winding.
                quads.push(WorldQuad::new(
                    [[xa, y1, z1], [xa, y1, z0], [xb, y1, z0], [xb, y1, z1]],
                    sh,
                    depth,
                ));
                // Front (+z) face band.
                quads.push(WorldQuad::new(
                    [[xb, y1, z1], [xa, y1, z1], [xa, y0, z1], [xb, y0, z1]],
                    sh,
                    depth,
                ));
            }
        }
        let _ = draw.quads(&quads);
        if on(host, "glass_edges") {
            const EDGES: [(usize, usize); 12] = [
                (0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7),
            ];
            let glow = (((pulse * 120.0) as u32) << 24) | mix_rgb(rgb, 0xffffff, 0.25);
            let core = 0xf0u32 << 24 | mix_rgb(rgb, 0xffffff, 0.45);
            let mut lines = Vec::with_capacity(24);
            for (a, b) in EDGES {
                lines.push(WorldLine::new(corners[a], corners[b], glow, edge_width + 2.5, depth));
                lines.push(WorldLine::new(corners[a], corners[b], core, edge_width, depth));
            }
            let _ = draw.lines(&lines);
        }
    }

    fn draw_world(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
        self.draw_cosmetics(host, draw);
        self.draw_storage(host, draw);
        if on(host, "arrowdirection") { self.draw_arrows(host, draw); }
        if on(host, "automine") { self.draw_automine(host, draw); }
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

        // Custom visuals that do not depend on the ESP modules.
        self.draw_hit_and_kill_fx(host, draw, accent, now);
        if on(host, "breadcrumbs") { self.draw_breadcrumbs(host, draw, accent); }
        if on(host, "pearlprediction") { self.draw_pearl_prediction(host, draw, accent); }
        if on(host, "chams") { self.draw_chams(host, draw, accent); }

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

        // Glass block: translucent faces, glowing edges and a moving shine on
        // the block under the crosshair.
        if on(host, "glassblock") {
            self.draw_glass_block(host, draw, accent);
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

    /// Hit Color boxes, Kill Effects geometry and Kill FX bodies, all drawn in
    /// world space before the ESP early-out so they work on their own.
    fn draw_hit_and_kill_fx(
        &self,
        host: &dyn ClientHost,
        draw: &mut dyn WorldDrawContext,
        accent: u32,
        now: u32,
    ) {
        let local = LOCAL_ID.load(Relaxed);
        let yaw = host.camera().map(|camera| camera.yaw).unwrap_or(0.0);
        let tau = std::f64::consts::TAU;

        // ---- Hit Color: an entity-sized gradient box that fades out. ----
        let hits: Vec<HitFx> = self.hit_fx.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if !hits.is_empty() {
            let mut quads: Vec<WorldQuad> = Vec::new();
            let mut lines: Vec<WorldLine> = Vec::new();
            for fx in hits {
                let age = now.wrapping_sub(fx.started);
                if age >= HIT_FX_TICKS || fx.entity == local || fx.entity == 0 {
                    continue;
                }
                let t = (age as f32 / HIT_FX_TICKS as f32).clamp(0.0, 1.0);
                let fade = 1.0 - t;
                let (bottom, top, opacity) = hitcolor_palette(host, now, fx.seed);
                let grow = (0.04 + 0.06 * (t * std::f32::consts::PI).sin()) as f64;
                let cx = (fx.min[0] + fx.max[0]) * 0.5;
                let cy = (fx.min[1] + fx.max[1]) * 0.5;
                let cz = (fx.min[2] + fx.max[2]) * 0.5;
                let hx = (fx.max[0] - fx.min[0]) * 0.5 * (1.0 + grow);
                let hy = (fx.max[1] - fx.min[1]) * 0.5 * (1.0 + grow);
                let hz = (fx.max[2] - fx.min[2]) * 0.5 * (1.0 + grow);
                let min = [cx - hx, cy - hy, cz - hz];
                let max = [cx + hx, cy + hy, cz + hz];
                let alpha_top = (opacity * fade * 0.85).clamp(0.0, 1.0);
                let alpha_bottom = (opacity * fade * 0.35).clamp(0.0, 1.0);
                for (corners, color) in visuals::box_quads(
                    min, max, top, bottom, alpha_top, alpha_bottom, 3, true,
                ) {
                    quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
                }
                let edge = visuals::argb(
                    (fade * 0.95).clamp(0.0, 1.0),
                    visuals::mix_rgb(top, [1.0, 1.0, 1.0], 0.25),
                );
                let c = [
                    [min[0], min[1], min[2]],
                    [max[0], min[1], min[2]],
                    [max[0], min[1], max[2]],
                    [min[0], min[1], max[2]],
                    [min[0], max[1], min[2]],
                    [max[0], max[1], min[2]],
                    [max[0], max[1], max[2]],
                    [min[0], max[1], max[2]],
                ];
                for (a, b) in BOX_EDGES {
                    lines.push(WorldLine::new(c[a], c[b], edge, 2.2, WorldDepth::Tested));
                }
            }
            if !quads.is_empty() {
                let _ = draw.quads(&quads);
            }
            if !lines.is_empty() {
                let _ = draw.lines(&lines);
            }
        }

        // ---- Kill Effects: procedural geometry per style. ----
        let events: Vec<KillEvent> = self.kill_events.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if !events.is_empty() {
            let mut quads: Vec<WorldQuad> = Vec::new();
            let mut lines: Vec<WorldLine> = Vec::new();
            for event in events {
                let style = usize::from(event.style).min(5);
                let life = KILL_EVENT_TICKS[style];
                let age = now.wrapping_sub(event.started);
                if age >= life {
                    continue;
                }
                let u = (age as f32 / life as f32).clamp(0.0, 1.0);
                let fade = (1.0 - u).clamp(0.0, 1.0);
                let at = event.at;
                match style {
                    // МОЛНИЯ: a jagged bolt from the sky, a fork and a ground ring.
                    0 => {
                        let flash = if age % 3 == 0 { 1.0 } else { 0.65 };
                        let cool = visuals::mix_rgb(event.accent, [0.72, 0.88, 1.0], 0.6);
                        let ground = [at[0], at[1] - 1.1, at[2]];
                        let mut rng = visuals::Rng::new(event.seed ^ age.wrapping_mul(2_654_435_761));
                        let from = [
                            at[0] + rng.range(-1.2, 1.2),
                            at[1] + 11.0,
                            at[2] + rng.range(-1.2, 1.2),
                        ];
                        let path = visuals::lightning_path(
                            from,
                            ground,
                            event.seed ^ age.wrapping_mul(40_503),
                            12,
                        );
                        let main = visuals::argb((fade * flash).clamp(0.0, 1.0), [0.95, 0.98, 1.0]);
                        let glow = visuals::argb((fade * flash * 0.45).clamp(0.0, 1.0), cool);
                        for pair in path.windows(2) {
                            lines.push(WorldLine::new(pair[0], pair[1], glow, 7.0, WorldDepth::Tested));
                            lines.push(WorldLine::new(pair[0], pair[1], main, 2.6, WorldDepth::Tested));
                        }
                        let mid = path[path.len() / 2];
                        let fork = [
                            mid[0] + rng.range(-2.4, 2.4),
                            ground[1],
                            mid[2] + rng.range(-2.4, 2.4),
                        ];
                        let branch =
                            visuals::lightning_path(mid, fork, event.seed ^ 0x9e37 ^ age, 6);
                        let branch_col =
                            visuals::argb((fade * flash * 0.8).clamp(0.0, 1.0), cool);
                        for pair in branch.windows(2) {
                            lines.push(WorldLine::new(pair[0], pair[1], branch_col, 1.8, WorldDepth::Tested));
                        }
                        let ring_col = visuals::argb((fade * 0.85).clamp(0.0, 1.0), cool);
                        for (p0, p1) in visuals::circle(
                            [ground[0], ground[1] + 0.03, ground[2]],
                            0.5 + f64::from(u) * 2.6,
                            0,
                            28,
                        ) {
                            lines.push(WorldLine::new(p0, p1, ring_col, 2.4, WorldDepth::Tested));
                        }
                    }
                    // ВЗРЫВ: expanding fireball billboards and shock rings.
                    1 => {
                        let hot = visuals::mix_rgb(event.accent, [1.0, 0.52, 0.12], 0.65);
                        let core = visuals::mix_rgb(hot, [1.0, 0.95, 0.72], 0.6);
                        let pulse = (u * std::f32::consts::PI).sin().max(0.15);
                        let size = 0.8 + f64::from(u) * 4.2;
                        let center = [at[0], at[1] + 0.2, at[2]];
                        quads.push(WorldQuad::new(
                            visuals::billboard(yaw, center, size, size),
                            visuals::argb((fade * fade * 0.55).clamp(0.0, 1.0), hot),
                            WorldDepth::Tested,
                        ));
                        quads.push(WorldQuad::new(
                            visuals::billboard(yaw, center, size * 0.55, size * 0.55),
                            visuals::argb((fade * fade * 0.8).clamp(0.0, 1.0), core),
                            WorldDepth::Tested,
                        ));
                        let r = 0.5 + f64::from(u) * 3.2;
                        for axis in [0usize, 1, 2] {
                            let ring_col = visuals::argb(
                                (fade * pulse * 0.8).clamp(0.0, 1.0),
                                if axis == 0 { hot } else { core },
                            );
                            for (p0, p1) in visuals::circle(center, r, axis, 24) {
                                lines.push(WorldLine::new(p0, p1, ring_col, 2.0, WorldDepth::Tested));
                            }
                        }
                    }
                    // САЛЮТ: a burst flash and eighteen travelling firework rays.
                    2 => {
                        let gold = visuals::mix_rgb(event.accent, [1.0, 0.86, 0.42], 0.55);
                        let origin = [at[0], at[1] + 0.9, at[2]];
                        if age < 5 {
                            let t = age as f32 / 5.0;
                            let s = 1.6 + f64::from(t) * 2.6;
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, origin, s, s),
                                visuals::argb(
                                    ((1.0 - t) * 0.75).clamp(0.0, 1.0),
                                    visuals::mix_rgb(gold, [1.0, 1.0, 1.0], 0.5),
                                ),
                                WorldDepth::Tested,
                            ));
                        }
                        let burst = 0.35 + f64::from(u) * 3.6;
                        let lift = f64::from(u).powi(2) * 0.9;
                        for i in 0..18usize {
                            let theta = i as f64 * 2.399_963;
                            let elev = -0.45 + ((i % 6) as f64 / 5.0) * 1.25;
                            let dir = [elev.cos() * theta.cos(), elev.sin(), elev.cos() * theta.sin()];
                            let tip = [
                                origin[0] + dir[0] * burst,
                                origin[1] + dir[1] * burst + lift,
                                origin[2] + dir[2] * burst,
                            ];
                            let col = visuals::argb(
                                (fade * 0.95).clamp(0.0, 1.0),
                                if i % 2 == 0 { gold } else { event.accent },
                            );
                            let tail = 0.55;
                            let start = [
                                tip[0] - dir[0] * burst * tail,
                                tip[1] - (dir[1] * burst + lift) * tail,
                                tip[2] - dir[2] * burst * tail,
                            ];
                            lines.push(WorldLine::new(start, tip, col, 2.2, WorldDepth::Tested));
                            let g = 0.09;
                            lines.push(WorldLine::new(
                                [tip[0] - g, tip[1], tip[2]],
                                [tip[0] + g, tip[1], tip[2]],
                                col, 2.6, WorldDepth::Tested,
                            ));
                            lines.push(WorldLine::new(
                                [tip[0], tip[1] - g, tip[2]],
                                [tip[0], tip[1] + g, tip[2]],
                                col, 2.6, WorldDepth::Tested,
                            ));
                            lines.push(WorldLine::new(
                                [tip[0], tip[1], tip[2] - g],
                                [tip[0], tip[1], tip[2] + g],
                                col, 2.6, WorldDepth::Tested,
                            ));
                        }
                    }
                    // ОБЛАКО: drifting billboard puffs over a soft ground ring.
                    3 => {
                        let soft = visuals::mix_rgb(event.accent, [0.9, 0.94, 1.0], 0.62);
                        let age_f = f64::from(age);
                        for i in 0..12usize {
                            let angle = i as f64 * 2.399_963;
                            let radius = 0.35 + (i % 4) as f64 * 0.24;
                            let height = (i % 5) as f64 * 0.16;
                            let drift = age_f * 0.045 * (0.6 + (i % 3) as f64 * 0.2);
                            let center = [
                                at[0] + angle.cos() * (radius + drift),
                                at[1] + 0.1 + height + age_f * 0.035,
                                at[2] + angle.sin() * (radius + drift),
                            ];
                            let size = 0.55 + (i % 3) as f64 * 0.2 + f64::from(u) * 0.5;
                            let tone =
                                visuals::mix_rgb(soft, [1.0, 1.0, 1.0], (i % 4) as f32 * 0.12);
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, center, size, size * 0.82),
                                visuals::argb((fade * 0.42).clamp(0.0, 1.0), tone),
                                WorldDepth::Tested,
                            ));
                        }
                        let ring_col = visuals::argb((fade * 0.65).clamp(0.0, 1.0), soft);
                        for (p0, p1) in visuals::circle(
                            [at[0], at[1] - 0.9, at[2]],
                            0.7 + f64::from(u) * 1.6,
                            0,
                            24,
                        ) {
                            lines.push(WorldLine::new(p0, p1, ring_col, 1.8, WorldDepth::Tested));
                        }
                    }
                    // ПРЕДМЕТЫ: twenty tumbling shard billboards on ballistic arcs.
                    4 => {
                        let gold = visuals::mix_rgb(event.accent, [1.0, 0.84, 0.42], 0.5);
                        let ground = at[1] - 0.9;
                        let t = f64::from(age);
                        for i in 0..20usize {
                            let mut rng = visuals::Rng::new(
                                event.seed
                                    ^ (i as u32).wrapping_mul(0x9e37_79b9)
                                    ^ 0x51ed_270b,
                            );
                            let angle = rng.range(0.0, tau);
                            let speed = rng.range(0.55, 1.7);
                            let up = rng.range(0.35, 0.72);
                            let x = at[0] + angle.cos() * speed * t;
                            let z = at[2] + angle.sin() * speed * t;
                            let y = at[1] + 0.3 + up * t - 0.5 * 0.045 * t * t;
                            if y < ground {
                                continue;
                            }
                            let spin = t * 0.38 + i as f64 * 0.7;
                            let width = (0.32 * spin.cos().abs()).max(0.05);
                            let rgb = match i % 3 {
                                0 => event.accent,
                                1 => gold,
                                _ => [0.95, 0.96, 1.0],
                            };
                            let spin_yaw = yaw + i as f32 * 23.0 + age as f32 * 16.0
                                * if i % 2 == 0 { 1.0 } else { -1.0 };
                            quads.push(WorldQuad::new(
                                visuals::billboard(spin_yaw, [x, y, z], width, 0.24),
                                visuals::argb((fade * 0.95).clamp(0.0, 1.0), rgb),
                                WorldDepth::Tested,
                            ));
                        }
                    }
                    // РАКЕТА: a dynamite-laden rocket dives in from the sky,
                    // then detonates into a flash, fireball, shock rings and
                    // a rising smoke column.
                    _ => {
                        let ground = at[1] - 0.9;
                        if age < ROCKET_FLIGHT_TICKS {
                            let t = (age as f32 / ROCKET_FLIGHT_TICKS as f32).clamp(0.0, 1.0);
                            let ease = t * t * (1.35 - 0.35 * t);
                            let start = rocket_start(at, event.seed);
                            let target = [at[0], at[1] + 0.9, at[2]];
                            let pos = [
                                start[0] + (target[0] - start[0]) * f64::from(ease),
                                start[1] + (target[1] - start[1]) * f64::from(ease),
                                start[2] + (target[2] - start[2]) * f64::from(ease),
                            ];
                            let dir = [target[0] - start[0], target[1] - start[1], target[2] - start[2]];
                            let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt().max(1e-6);
                            let axis = [dir[0] / len, dir[1] / len, dir[2] / len];
                            let look = logic::look_vector(yaw, 0.0);
                            let right = [look[2], 0.0, -look[0]];
                            let point_at = |s: f64, side: f64| -> [f64; 3] {
                                [
                                    pos[0] + axis[0] * s + right[0] * side,
                                    pos[1] + axis[1] * s,
                                    pos[2] + axis[2] * s + right[2] * side,
                                ]
                            };
                            let nose = [0.92, 0.16, 0.12];
                            let body = [0.88, 0.9, 0.94];
                            let dark = [0.16, 0.17, 0.2];
                            let tnt = [0.85, 0.13, 0.1];
                            let flame = [1.0, 0.62, 0.18];
                            // Smoke trail left behind along the flight path.
                            for k in 0..5usize {
                                let back = (t - (k as f32) * 0.055).max(0.0);
                                let be = back * back * (1.35 - 0.35 * back);
                                let trail = [
                                    start[0] + (target[0] - start[0]) * f64::from(be),
                                    start[1] + (target[1] - start[1]) * f64::from(be),
                                    start[2] + (target[2] - start[2]) * f64::from(be),
                                ];
                                let size = 0.34 + k as f64 * 0.13;
                                let tone = visuals::mix_rgb([0.62, 0.62, 0.66], event.accent, 0.15);
                                quads.push(WorldQuad::new(
                                    visuals::billboard(yaw, trail, size, size * 0.9),
                                    visuals::argb((0.34 * (1.0 - k as f32 * 0.17)).clamp(0.0, 1.0), tone),
                                    WorldDepth::Tested,
                                ));
                            }
                            // Main body, red nose cone and dark bands.
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, point_at(0.18, 0.0), 0.48, 0.78),
                                visuals::argb(0.98, body),
                                WorldDepth::Tested,
                            ));
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, point_at(0.78, 0.0), 0.38, 0.34),
                                visuals::argb(0.98, nose),
                                WorldDepth::Tested,
                            ));
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, point_at(1.0, 0.0), 0.2, 0.2),
                                visuals::argb(0.95, visuals::mix_rgb(nose, [1.0, 0.85, 0.7], 0.35)),
                                WorldDepth::Tested,
                            ));
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, point_at(0.44, 0.0), 0.5, 0.11),
                                visuals::argb(0.95, dark),
                                WorldDepth::Tested,
                            ));
                            // Fins at the tail.
                            for side in [-1.0_f64, 1.0_f64] {
                                let tail = point_at(-0.42, side * 0.2);
                                let tip = point_at(-0.72, side * 0.56);
                                let back = point_at(-0.58, side * 0.48);
                                lines.push(WorldLine::new(tail, tip, visuals::argb(0.95, dark), 2.4, WorldDepth::Tested));
                                lines.push(WorldLine::new(tip, back, visuals::argb(0.95, dark), 2.4, WorldDepth::Tested));
                                lines.push(WorldLine::new(back, point_at(-0.32, side * 0.2), visuals::argb(0.95, dark), 2.4, WorldDepth::Tested));
                                quads.push(WorldQuad::new(
                                    visuals::billboard(yaw, point_at(-0.5, side * 0.34), 0.22, 0.3),
                                    visuals::argb(0.9, dark),
                                    WorldDepth::Tested,
                                ));
                            }
                            // Bundle of dynamite sticks strapped to the hull.
                            for (side, y_off) in [(-0.3_f64, 0.0_f64), (0.3, 0.0), (0.0, -0.34)] {
                                let center = point_at(-0.12 + y_off, side);
                                quads.push(WorldQuad::new(
                                    visuals::billboard(yaw, center, 0.19, 0.56),
                                    visuals::argb(0.98, tnt),
                                    WorldDepth::Tested,
                                ));
                                for band in [-0.12_f64, 0.12] {
                                    let c = point_at(-0.12 + y_off + band, side);
                                    lines.push(WorldLine::new(
                                        [c[0] - right[0] * 0.11, c[1], c[2] - right[2] * 0.11],
                                        [c[0] + right[0] * 0.11, c[1], c[2] + right[2] * 0.11],
                                        visuals::argb(0.95, [0.96, 0.9, 0.72]),
                                        1.8,
                                        WorldDepth::Tested,
                                    ));
                                }
                            }
                            // Exhaust plume, flickering every frame.
                            let flick = 0.8 + 0.2 * ((age % 3) as f32 / 2.0);
                            let plume = 0.5 + f64::from(t) * 0.5;
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, point_at(-0.52, 0.0), 0.34 * plume, 0.5 * plume),
                                visuals::argb((0.85 * flick).clamp(0.0, 1.0), flame),
                                WorldDepth::Tested,
                            ));
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, point_at(-0.74, 0.0), 0.2 * plume, 0.34 * plume),
                                visuals::argb((0.8 * flick).clamp(0.0, 1.0), [1.0, 0.9, 0.55]),
                                WorldDepth::Tested,
                            ));
                            // Thin centre line keeps the rocket readable at a distance.
                            lines.push(WorldLine::new(
                                point_at(-0.48, 0.0),
                                point_at(1.04, 0.0),
                                visuals::argb(0.55, [1.0, 0.96, 0.86]),
                                2.0,
                                WorldDepth::Tested,
                            ));
                        } else {
                            let e_age = age - ROCKET_FLIGHT_TICKS;
                            let e_life = (life - ROCKET_FLIGHT_TICKS).max(1);
                            let v = (e_age as f32 / e_life as f32).clamp(0.0, 1.0);
                            let efade = (1.0 - v).clamp(0.0, 1.0);
                            let hot = visuals::mix_rgb(event.accent, [1.0, 0.5, 0.1], 0.65);
                            let core = visuals::mix_rgb(hot, [1.0, 0.96, 0.75], 0.6);
                            let center = [at[0], at[1] + 0.35, at[2]];
                            if e_age < 5 {
                                let ft = e_age as f32 / 5.0;
                                let size = 1.6 + f64::from(ft) * 4.0;
                                quads.push(WorldQuad::new(
                                    visuals::billboard(yaw, center, size, size),
                                    visuals::argb(((1.0 - ft) * 0.8).clamp(0.0, 1.0), [1.0, 0.96, 0.85]),
                                    WorldDepth::Tested,
                                ));
                            }
                            let size = 0.9 + f64::from(v) * 3.8;
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, center, size, size),
                                visuals::argb((efade * efade * 0.6).clamp(0.0, 1.0), hot),
                                WorldDepth::Tested,
                            ));
                            quads.push(WorldQuad::new(
                                visuals::billboard(yaw, center, size * 0.55, size * 0.55),
                                visuals::argb((efade * efade * 0.85).clamp(0.0, 1.0), core),
                                WorldDepth::Tested,
                            ));
                            let r = 0.6 + f64::from(v) * 4.0;
                            for axis in [0usize, 1, 2] {
                                let ring_col = visuals::argb(
                                    (efade * 0.85).clamp(0.0, 1.0),
                                    if axis == 0 { core } else { hot },
                                );
                                for (p0, p1) in visuals::circle(center, r, axis, 28) {
                                    lines.push(WorldLine::new(p0, p1, ring_col, 2.4, WorldDepth::Tested));
                                }
                            }
                            // Debris and sparks thrown out on ballistic arcs.
                            let t = f64::from(e_age);
                            let drag = 0.14;
                            let travel = (1.0 - (-drag * t).exp()) / drag;
                            for i in 0..26usize {
                                let mut rng = visuals::Rng::new(
                                    event.seed
                                        ^ (i as u32).wrapping_mul(0x9e37_79b9)
                                        ^ 0xA5A5_5A5A,
                                );
                                let ang = rng.range(0.0, tau);
                                let spd = rng.range(1.2, 4.0);
                                let up = rng.range(0.6, 3.4);
                                let px = at[0] + ang.cos() * spd * travel;
                                let pz = at[2] + ang.sin() * spd * travel;
                                let py = at[1] + 0.4 + up * travel - 0.5 * 0.16 * t * t * 0.4;
                                if py < ground {
                                    continue;
                                }
                                let len = 0.16 + (i % 3) as f64 * 0.09;
                                let col = visuals::argb(
                                    (efade * 0.95).clamp(0.0, 1.0),
                                    match i % 3 {
                                        0 => [1.0, 0.86, 0.5],
                                        1 => [1.0, 0.55, 0.2],
                                        _ => [0.74, 0.72, 0.7],
                                    },
                                );
                                lines.push(WorldLine::new(
                                    [px, py, pz],
                                    [px + ang.cos() * len, py + len * 0.4, pz + ang.sin() * len],
                                    col,
                                    2.4,
                                    WorldDepth::Tested,
                                ));
                            }
                            // Rising smoke column.
                            let smoke_tone = visuals::mix_rgb([0.45, 0.45, 0.5], event.accent, 0.25);
                            for i in 0..7usize {
                                let rise = f64::from(v) * 4.2 + i as f64 * 0.55;
                                let wobble = (i as f64 * 1.7 + t * 0.15).sin() * 0.35;
                                let sz = 0.7 + i as f64 * 0.16 + f64::from(v) * 0.5;
                                quads.push(WorldQuad::new(
                                    visuals::billboard(
                                        yaw,
                                        [at[0] + wobble, at[1] + 0.5 + rise, at[2] + wobble * 0.5],
                                        sz,
                                        sz * 0.9,
                                    ),
                                    visuals::argb(
                                        (efade * 0.26 * (1.0 - i as f32 / 9.0)).clamp(0.0, 1.0),
                                        smoke_tone,
                                    ),
                                    WorldDepth::Tested,
                                ));
                            }
                            let ring_col = visuals::argb((efade * 0.6).clamp(0.0, 1.0), hot);
                            for (p0, p1) in visuals::circle(
                                [at[0], ground + 0.04, at[2]],
                                0.8 + f64::from(v) * 1.8,
                                0,
                                24,
                            ) {
                                lines.push(WorldLine::new(p0, p1, ring_col, 1.8, WorldDepth::Tested));
                            }
                        }
                    }
                }
            }
            if !quads.is_empty() {
                let _ = draw.quads(&quads);
            }
            if !lines.is_empty() {
                let _ = draw.lines(&lines);
            }
        }

        // ---- Kill FX: explosion flash, rings, then a growing ash heap. ----
        let bodies: Vec<DyingBody> = self.dying.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if !bodies.is_empty() {
            let mut quads: Vec<WorldQuad> = Vec::new();
            let mut lines: Vec<WorldLine> = Vec::new();
            let base = accent_rgb(host);
            let hot = visuals::mix_rgb(base, [1.0, 0.56, 0.14], 0.6);
            let core = visuals::mix_rgb(hot, [1.0, 0.96, 0.78], 0.65);
            let ember = visuals::mix_rgb(base, [1.0, 0.58, 0.2], 0.4);
            let smoke_tone = visuals::mix_rgb([0.5, 0.5, 0.55], base, 0.25);
            let ash_top = [0.34, 0.33, 0.36];
            let ash_bottom = [0.12, 0.11, 0.13];
            for body in bodies {
                let age = now.wrapping_sub(body.started);
                if age >= DYING_FX_TICKS {
                    continue;
                }
                let ground = body.min[1];
                let center = [body.at[0], (body.min[1] + body.max[1]) * 0.5, body.at[2]];
                if age < 16 {
                    let t = age as f32 / 16.0;
                    let fade = (1.0 - t).clamp(0.0, 1.0);
                    let size = 1.1 + f64::from(t) * 4.6;
                    quads.push(WorldQuad::new(
                        visuals::billboard(yaw, center, size, size),
                        visuals::argb((fade * fade * 0.5).clamp(0.0, 1.0), hot),
                        WorldDepth::Tested,
                    ));
                    quads.push(WorldQuad::new(
                        visuals::billboard(yaw, center, size * 0.5, size * 0.5),
                        visuals::argb((fade * fade * 0.85).clamp(0.0, 1.0), core),
                        WorldDepth::Tested,
                    ));
                    let r = 0.4 + f64::from(t) * 2.9;
                    for axis in [0usize, 1] {
                        let ring_col = visuals::argb(
                            (fade * 0.85).clamp(0.0, 1.0),
                            if axis == 0 { hot } else { core },
                        );
                        for (p0, p1) in visuals::circle(center, r, axis, 24) {
                            lines.push(WorldLine::new(p0, p1, ring_col, 2.2, WorldDepth::Tested));
                        }
                    }
                    let spoke = visuals::argb((fade * 0.7).clamp(0.0, 1.0), core);
                    for i in 0..8u32 {
                        let a = i as f64 / 8.0 * tau + f64::from(t) * 0.6;
                        let inner = [
                            center[0] + a.cos() * r * 0.55,
                            ground + 0.05,
                            center[2] + a.sin() * r * 0.55,
                        ];
                        let outer = [
                            center[0] + a.cos() * r,
                            ground + 0.05,
                            center[2] + a.sin() * r,
                        ];
                        lines.push(WorldLine::new(inner, outer, spoke, 1.8, WorldDepth::Tested));
                    }
                } else {
                    let u = ((age - 16) as f32 / (DYING_FX_TICKS - 16) as f32).clamp(0.0, 1.0);
                    let grow = (1.0 - (1.0 - (u * 2.4).min(1.0)).powi(2)) as f64;
                    let fade = if age > DYING_FX_TICKS - 10 {
                        ((DYING_FX_TICKS - age) as f32 / 10.0).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let scale = grow.min(1.0);
                    let h = (0.62 * grow).max(0.04);
                    let w = 0.44 * scale;
                    let main_min = [body.at[0] - w, ground, body.at[2] - w * 0.85];
                    let main_max = [body.at[0] + w, ground + h, body.at[2] + w * 0.85];
                    for (corners, color) in visuals::box_quads(
                        main_min, main_max, ash_top, ash_bottom,
                        (fade * 0.92).clamp(0.0, 1.0), (fade * 0.8).clamp(0.0, 1.0), 2, false,
                    ) {
                        quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
                    }
                    for (side, mound) in [(-1.0f64, 0.72f64), (1.0, 0.6)] {
                        let c = [body.at[0] + side * 0.38 * scale, ground, body.at[2] + side * 0.12];
                        let sw = 0.3 * mound * scale;
                        let sh = (h * mound * 0.8).max(0.03);
                        let smin = [c[0] - sw, ground, c[2] - sw * 0.85];
                        let smax = [c[0] + sw, ground + sh, c[2] + sw * 0.85];
                        for (corners, color) in visuals::box_quads(
                            smin, smax, ash_top, ash_bottom,
                            (fade * 0.9).clamp(0.0, 1.0), (fade * 0.78).clamp(0.0, 1.0), 2, false,
                        ) {
                            quads.push(WorldQuad::new(corners, color, WorldDepth::Tested));
                        }
                    }
                    for i in 0..4u32 {
                        let a = i as f64 * 1.7 + body.seed as f64 * 0.01;
                        let flick =
                            0.6 + 0.4 * ((now.wrapping_add(i * 13) % 7) as f32 / 6.0);
                        let ex = body.at[0] + a.cos() * w * 0.55;
                        let ez = body.at[2] + a.sin() * w * 0.55;
                        let ey = ground + h + 0.05 + ((now.wrapping_add(i * 5)) % 5) as f64 * 0.02;
                        let size = 0.07 + (i % 2) as f64 * 0.03;
                        quads.push(WorldQuad::new(
                            visuals::billboard(yaw, [ex, ey, ez], size, size),
                            visuals::argb((fade * flick * 0.95).clamp(0.0, 1.0), ember),
                            WorldDepth::Tested,
                        ));
                    }
                    let wisp = ((age - 16) % 14) as f32 / 14.0;
                    for i in 0..3u32 {
                        let wy = ground + h + 0.25 + f64::from(wisp + i as f32 * 0.33) * 1.2;
                        let off = (i as f64 - 1.0) * 0.22;
                        let size = 0.32 + f64::from(wisp + i as f32 * 0.3) * 0.4;
                        quads.push(WorldQuad::new(
                            visuals::billboard(
                                yaw,
                                [body.at[0] + off, wy, body.at[2] + off * 0.4],
                                size, size * 0.85,
                            ),
                            visuals::argb(
                                (fade * (1.0 - wisp) * 0.22).clamp(0.0, 1.0),
                                smoke_tone,
                            ),
                            WorldDepth::Tested,
                        ));
                    }
                }
            }
            if !quads.is_empty() {
                let _ = draw.quads(&quads);
            }
            if !lines.is_empty() {
                let _ = draw.lines(&lines);
            }
        }
        let _ = accent;
    }

    /// Breadcrumbs: a soft line along the trail of the local player.
    fn draw_breadcrumbs(&self, _host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, accent: u32) {
        let crumbs: Vec<[f64; 3]> = self.breadcrumbs.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if crumbs.len() < 2 {
            return;
        }
        let mut lines = Vec::with_capacity(crumbs.len() * 2);
        let glow = accent_glow(accent, 0x44);
        let core = accent_glow(accent, 0xcc);
        for pair in crumbs.windows(2) {
            if logic::distance(pair[0], pair[1]) > 12.0 {
                continue;
            }
            lines.push(WorldLine::new(pair[0], pair[1], glow, 4.0, WorldDepth::ThroughWalls));
            lines.push(WorldLine::new(pair[0], pair[1], core, 1.8, WorldDepth::ThroughWalls));
        }
        if !lines.is_empty() {
            let _ = draw.lines(&lines);
        }
    }

    /// Ender pearl prediction: the trajectory arc and its landing ring while a
    /// pearl is held in the main hand.
    fn draw_pearl_prediction(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, accent: u32) {
        let Some(camera) = host.camera() else { return };
        let holding = main_hand(host).is_some_and(|stack| {
            stack.count() > 0
                && stack_is(host, &stack, self.pearl_item.get(), "ender_pearl", "ender pearl", "pearl")
        });
        if !holding {
            return;
        }
        let look = logic::look_vector(camera.yaw, camera.pitch);
        let start = [
            camera.position[0] + look[0] * 0.35,
            camera.position[1] + look[1] * 0.35,
            camera.position[2] + look[2] * 0.35,
        ];
        let velocity = [look[0] * 1.5, look[1] * 1.5, look[2] * 1.5];
        let points = visuals::trajectory(start, velocity, 140);
        if points.len() < 2 {
            return;
        }
        let mut lines: Vec<WorldLine> = Vec::with_capacity(points.len() + 24);
        let glow = accent_glow(accent, 0x44);
        let core = accent_glow(accent, 0xd8);
        let mut i = 0;
        while i + 2 < points.len() {
            let a = points[i];
            let b = points[i + 2];
            lines.push(WorldLine::new(a, b, glow, 4.0, WorldDepth::Tested));
            lines.push(WorldLine::new(a, b, core, 1.8, WorldDepth::Tested));
            i += 2;
        }
        let landing = points[points.len() - 1];
        for (p0, p1) in visuals::circle([landing[0], landing[1] + 0.03, landing[2]], 0.4, 0, 18) {
            lines.push(WorldLine::new(p0, p1, core, 2.2, WorldDepth::Tested));
        }
        let _ = draw.lines(&lines);
    }

    /// Chams: translucent boxes around living entities, drawn through walls.
    fn draw_chams(&self, host: &dyn ClientHost, draw: &mut dyn WorldDrawContext, accent: u32) {
        let Some(camera) = host.camera() else { return };
        let Some(player) = host.local_player() else { return };
        let Some(level) = player.level(host) else { return };
        let eye = camera.position;
        let range = 48.0;
        let min = [eye[0] - range, eye[1] - range, eye[2] - range];
        let max = [eye[0] + range, eye[1] + range, eye[2] + range];
        let entities = level.entities_in(host, min, max).unwrap_or_default();
        let local = LOCAL_ID.load(Relaxed);
        let cap = if on(host, "fpsboost") { 24 } else { 48 };
        let player_rgb = accent_rgb(host);
        let mob_rgb = [1.0, 0.45, 0.62];
        let mut quads: Vec<WorldQuad> = Vec::new();
        let mut lines: Vec<WorldLine> = Vec::new();
        let mut count = 0;
        for e in entities {
            if count >= cap {
                break;
            }
            if e.id() == local || skip_kind(host, e) {
                continue;
            }
            if host.living(e).is_none() {
                continue;
            }
            let Some(aabb) = e.bounding_box(host) else { continue };
            let b = Aabb::from_corners(aabb[0], aabb[1]);
            if b.max[1] - b.min[1] < 0.1 {
                continue;
            }
            let center = b.center();
            let dist = logic::distance(eye, center);
            if dist < 0.6 || dist > range {
                continue;
            }
            let is_player = e
                .kind(host)
                .map(|kind| kind.id(host) == "minecraft:player")
                .unwrap_or(false);
            let rgb = if is_player { player_rgb } else { mob_rgb };
            let bottom = visuals::mix_rgb(rgb, [0.0, 0.0, 0.0], 0.45);
            let g = 0.02;
            let lo = [b.min[0] - g, b.min[1] - g, b.min[2] - g];
            let hi = [b.max[0] + g, b.max[1] + g, b.max[2] + g];
            let edge = visuals::argb(0.7, visuals::mix_rgb(rgb, [1.0, 1.0, 1.0], 0.25));
            let corners = [
                [lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], lo[1], hi[2]], [lo[0], lo[1], hi[2]],
                [lo[0], hi[1], lo[2]], [hi[0], hi[1], lo[2]], [hi[0], hi[1], hi[2]], [lo[0], hi[1], hi[2]],
            ];
            for (a, c) in BOX_EDGES {
                lines.push(WorldLine::new(corners[a], corners[c], edge, 1.8, WorldDepth::ThroughWalls));
            }
            for (c, color) in visuals::box_quads(lo, hi, rgb, bottom, 0.30, 0.14, 1, true) {
                quads.push(WorldQuad::new(c, color, WorldDepth::ThroughWalls));
            }
            count += 1;
        }
        let _ = accent;
        if !quads.is_empty() {
            let _ = draw.quads(&quads);
        }
        if !lines.is_empty() {
            let _ = draw.lines(&lines);
        }
    }

    fn draw_menu_legacy(&self, host: &dyn ClientHost, batch: &mut dyn DrawContext, mouse: [f32; 2]) {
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

// ---- Multi-column ClickGUI: drawing and input ---------------------------

impl Mod {
    fn key_multi(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if event.key == "key.keyboard.escape" || event.key == "key.keyboard.left.alt" {
            if self.search_focus.swap(false, Relaxed) {
                return Flow::Cancel;
            }
            if self.settings_open.swap(false, Relaxed) {
                return Flow::Cancel;
            }
            self.set_menu(false);
            return Flow::Cancel;
        }
        if self.settings_open.load(Relaxed) {
            return Flow::Cancel;
        }
        if self.search_focus.load(Relaxed) {
            if event.key == "key.keyboard.backspace" {
                let mut q = self.search.lock().unwrap_or_else(|p| p.into_inner());
                let _ = q.pop();
                return Flow::Cancel;
            }
            if event.key == "key.keyboard.enter" || event.key == "key.keyboard.tab" {
                self.search_focus.store(false, Relaxed);
                return Flow::Cancel;
            }
            if let Some(ch) = key_char(&event.key) {
                let mut q = self.search.lock().unwrap_or_else(|p| p.into_inner());
                if q.chars().count() < 24 {
                    q.push(ch);
                }
                return Flow::Cancel;
            }
            return Flow::Cancel;
        }

        let cols = columns();
        let col = (self.cat.load(Relaxed) as usize) % cols.len();
        let list = cols[col];
        let first = !event.repeat;
        match event.key {
            "key.keyboard.tab" if first => {
                let dir = if event.modifiers & 1 != 0 {
                    cols.len() - 1
                } else {
                    1
                };
                self.cat
                    .store(((col + dir) % cols.len()) as u32, Relaxed);
                self.sel.store(0, Relaxed);
                Flow::Cancel
            }
            "key.keyboard.up" => {
                let n = list.len() as i32;
                let cur = self.sel.load(Relaxed) as i32;
                self.sel
                    .store((((cur - 1) % n + n) % n) as u32, Relaxed);
                Flow::Cancel
            }
            "key.keyboard.down" => {
                let n = list.len() as u32;
                self.sel
                    .store((self.sel.load(Relaxed) + 1) % n, Relaxed);
                Flow::Cancel
            }
            "key.keyboard.enter" | "key.keyboard.space" if first => {
                let def = &list[(self.sel.load(Relaxed) as usize) % list.len()];
                self.toggle_module(host, def.key);
                Flow::Cancel
            }
            _ => Flow::Continue,
        }
    }

    fn mouse_press_multi(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if event.button > 1 {
            return Flow::Cancel;
        }
        let w = f32::from_bits(self.scr_w.load(Relaxed));
        let h = f32::from_bits(self.scr_h.load(Relaxed));
        let g = grid(w, h);
        let m = [
            event.screen.mouse[0] / MENU_SCALE,
            event.screen.mouse[1] / MENU_SCALE,
        ];

        // Settings / profiles modal gets the input first.
        if self.settings_open.load(Relaxed) {
            let mr = settings_modal(w, h);
            let mclose = [mr[0] + mr[2] - 20.0, mr[1] + 9.0, 12.0, 12.0];
            if event.button == 0 && point_in(mclose, m) {
                self.settings_open.store(false, Relaxed);
                return Flow::Cancel;
            }
            if !point_in(mr, m) {
                self.settings_open.store(false, Relaxed);
                return Flow::Cancel;
            }
            if event.button == 0 {
                for i in 0..3usize {
                    let r = [mr[0] + mr[2] - 66.0 + i as f32 * 14.0, mr[1] + 12.0, 9.0, 9.0];
                    if point_in(r, m) {
                        host.set_setting(ID, "accent", &i.to_string());
                        return Flow::Cancel;
                    }
                }
            }
            let body_h = mr[3] - 44.0;
            let content = CONFIG_MODS.len() as f32 * 28.0 + 6.0;
            let ms = (self.settings_scroll.load(Relaxed) as f32)
                .min((content - body_h).max(0.0));
            let mut my = mr[1] + 34.0 + 4.0 - ms;
            for def in CONFIG_MODS.iter() {
                let row = [mr[0] + 10.0, my, mr[2] - 20.0, 26.0];
                if point_in(row, m) {
                    if let Some(slot) = slot_number(def.key) {
                        let load_r = [row[0] + row[2] - 146.0, row[1] + 5.0, 66.0, 16.0];
                        let save_r = [row[0] + row[2] - 76.0, row[1] + 5.0, 70.0, 16.0];
                        if point_in(load_r, m) {
                            match load_slot(host, slot) {
                                Ok(()) => self.config_msg(&format!("Загружен профиль {slot}")),
                                Err(error) => self.config_msg(&format!("Ошибка загрузки: {error}")),
                            }
                            play_ui(host, "minecraft:ui.button.click");
                        } else if point_in(save_r, m) {
                            match save_slot(host, slot) {
                                Ok(()) => self.config_msg(&format!("Сохранён профиль {slot}")),
                                Err(error) => self.config_msg(&format!("Ошибка сохранения: {error}")),
                            }
                            play_ui(host, "minecraft:ui.button.click");
                        }
                    } else {
                        self.toggle_module(host, def.key);
                    }
                    return Flow::Cancel;
                }
                my += 28.0;
            }
            return Flow::Cancel;
        }

        // Bottom capsule, corner actions and the floating close button.
        let cap = capsule_rect(g, w, h);
        if event.button == 0 {
            let set_r = [cap[0] + cap[2] - 104.0, cap[1], 104.0, cap[3]];
            let search_r = [cap[0], cap[1], cap[2] - 104.0, cap[3]];
            if point_in(set_r, m) {
                self.settings_open.store(true, Relaxed);
                self.search_focus.store(false, Relaxed);
                return Flow::Cancel;
            }
            if point_in(search_r, m) {
                self.search_focus.store(true, Relaxed);
                return Flow::Cancel;
            }
            self.search_focus.store(false, Relaxed);
            if point_in(hide_all_rect(w, h), m) {
                self.hide_all(host);
                return Flow::Cancel;
            }
            if point_in(telegram_rect(h), m) {
                self.toast("Наш Телеграм: t.me/chapez");
                return Flow::Cancel;
            }
            let close = [g.x0 + g.total_w - 10.0, g.top - 16.0, 13.0, 13.0];
            if point_in(close, m) {
                self.set_menu(false);
                return Flow::Cancel;
            }
        }

        let query = self
            .search
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let expanded = *self.expanded.lock().unwrap_or_else(|p| p.into_inner());
        let scrolls = *self.col_scroll.lock().unwrap_or_else(|p| p.into_inner());
        let collapsed = *self.collapsed.lock().unwrap_or_else(|p| p.into_inner());
        let cols = columns();

        for (ci, list) in cols.iter().enumerate() {
            let rows = filtered(list, &query);
            let mut crect = column_rect(g, ci, &rows, expanded);
            if collapsed[ci] {
                crect[3] = COL_HEADER_H + 2.0;
            }
            let [x, y, cw, ch] = crect;
            if !point_in([x, y, cw, ch], m) {
                continue;
            }
            if event.button == 0 && point_in([x, y, cw, COL_HEADER_H - 2.0], m) {
                let mut c = self.collapsed.lock().unwrap_or_else(|p| p.into_inner());
                c[ci] = !c[ci];
                return Flow::Cancel;
            }
            if collapsed[ci] {
                return Flow::Cancel;
            }
            let body_y = y + COL_HEADER_H + 1.0;
            let body_h = ch - COL_HEADER_H - 2.0;
            let (base, content) = list_geometry(&rows, expanded, body_h);
            let sc = (scrolls[ci] as f32).min((content - body_h).max(0.0));
            let mut ry = body_y + 2.0 - sc;
            for def in &rows {
                let exp = expanded == Some(def.key);
                let rh = base + if exp { expanded_extra(def.key) } else { 0.0 };
                if ry + rh > body_y - 1.0 && ry < body_y + body_h {
                    let row = [x + 4.0, ry, cw - 8.0, (base - 1.0).max(10.0)];
                    let chev = [row[0] + row[2] - 10.0, row[1], 10.0, row[3]];
                    if event.button == 0 && point_in(chev, m) {
                        self.toggle_expanded(def.key);
                        return Flow::Cancel;
                    }
                    let action = is_action_module(def.key);
                    if !action {
                        let sw = [
                            row[0] + row[2] - 29.0,
                            row[1] + (row[3] - 9.0) * 0.5,
                            18.0,
                            9.0,
                        ];
                        if event.button == 1 || point_in(sw, m) {
                            self.toggle_module(host, def.key);
                            return Flow::Cancel;
                        }
                    }
                    if exp {
                        let mut cy = ry + base + 3.0;
                        for (cidx, ctl) in controls(def.key).iter().enumerate() {
                            let chh = ctl_h(ctl);
                            let crect = [row[0] + 4.0, cy, row[2] - 8.0, chh];
                            if event.button == 0 && point_in(crect, m) {
                                self.hit_inline(host, def.key, ctl, cidx, m, row, cy);
                                return Flow::Cancel;
                            }
                            cy += chh;
                        }
                    }
                    if event.button == 0 && point_in(row, m) {
                        if action && def.key != "sdk_info" && def.key != "config_info" {
                            self.toggle_module(host, def.key);
                        } else {
                            self.toggle_expanded(def.key);
                        }
                        return Flow::Cancel;
                    }
                }
                ry += rh;
            }
            return Flow::Cancel;
        }
        Flow::Cancel
    }

    fn scroll_multi(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        let _ = host;
        let steps = -event.scroll[1].signum() as i32;
        if steps == 0 {
            return Flow::Cancel;
        }
        let w = f32::from_bits(self.scr_w.load(Relaxed));
        let h = f32::from_bits(self.scr_h.load(Relaxed));
        let m = [
            event.screen.mouse[0] / MENU_SCALE,
            event.screen.mouse[1] / MENU_SCALE,
        ];

        if self.settings_open.load(Relaxed) {
            let mr = settings_modal(w, h);
            if point_in(mr, m) {
                let body_h = mr[3] - 44.0;
                let content = CONFIG_MODS.len() as f32 * 28.0 + 6.0;
                let max = (content - body_h).max(0.0) as u32;
                let cur = self.settings_scroll.load(Relaxed) as i32;
                self.settings_scroll.store(
                    (cur + steps * 28).clamp(0, max as i32) as u32,
                    Relaxed,
                );
            }
            return Flow::Cancel;
        }

        let g = grid(w, h);
        let expanded = *self.expanded.lock().unwrap_or_else(|p| p.into_inner());
        let query = self
            .search
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let collapsed = *self.collapsed.lock().unwrap_or_else(|p| p.into_inner());
        for (ci, list) in columns().iter().enumerate() {
            let rows = filtered(list, &query);
            let mut crect = column_rect(g, ci, &rows, expanded);
            if collapsed[ci] {
                crect[3] = COL_HEADER_H + 2.0;
            }
            if !point_in(crect, m) {
                continue;
            }
            if collapsed[ci] {
                return Flow::Cancel;
            }
            let body_h = crect[3] - COL_HEADER_H - 2.0;
            let (_, content) = list_geometry(&rows, expanded, body_h);
            let max = (content - body_h).max(0.0) as u32;
            let mut scrolls = self.col_scroll.lock().unwrap_or_else(|p| p.into_inner());
            scrolls[ci] = (scrolls[ci] as i32 + steps * 18).clamp(0, max as i32) as u32;
            self.drag.store(-1, Relaxed);
            return Flow::Cancel;
        }
        Flow::Cancel
    }

    fn drag_multi(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        if event.button != 0 {
            return Flow::Continue;
        }
        let ci = self.drag.load(Relaxed);
        if ci < 0 {
            return Flow::Continue;
        }
        let key = match *self.expanded.lock().unwrap_or_else(|p| p.into_inner()) {
            Some(k) => k,
            None => return Flow::Continue,
        };
        let ctls = controls(key);
        let (k, min, max, step) = match ctls.get(ci as usize) {
            Some(Ctl::Slider(k, _, min, max, step)) => (*k, *min, *max, *step),
            _ => return Flow::Continue,
        };
        let w = f32::from_bits(self.scr_w.load(Relaxed));
        let h = f32::from_bits(self.scr_h.load(Relaxed));
        let g = grid(w, h);
        let query = self
            .search
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let scrolls = *self.col_scroll.lock().unwrap_or_else(|p| p.into_inner());
        for (col, list) in columns().iter().enumerate() {
            if !list.iter().any(|d| d.key == key) {
                continue;
            }
            let rows = filtered(list, &query);
            let crect = column_rect(g, col, &rows, Some(key));
            let body_h = crect[3] - COL_HEADER_H - 2.0;
            let (base, content) = list_geometry(&rows, Some(key), body_h);
            let sc = (scrolls[col] as f32).min((content - body_h).max(0.0));
            let mut ry = g.top + COL_HEADER_H + 3.0 - sc;
            for def in &rows {
                let exp = def.key == key;
                let rh = base + if exp { expanded_extra(def.key) } else { 0.0 };
                if exp {
                    let row_x = g.x0 + col as f32 * (g.col_w + COL_GAP) + 4.0;
                    let row_w = g.col_w - 8.0;
                    let mut cy = ry + base + 3.0;
                    for (i, ctl) in controls(key).iter().enumerate() {
                        if i == ci as usize {
                            break;
                        }
                        cy += ctl_h(ctl);
                    }
                    let track = [row_x + 8.0, cy + 17.0, row_w - 16.0, 2.5];
                    let mx = event.screen.mouse[0] / MENU_SCALE;
                    let f = ((mx - track[0]) / track[2]).clamp(0.0, 1.0) as f64;
                    let value = min + (max - min) * f;
                    set_num(
                        host,
                        k,
                        visuals::quantize(value, min, max, step),
                        step,
                    );
                    return Flow::Cancel;
                }
                ry += rh;
            }
        }
        Flow::Continue
    }

    fn draw_menu(&self, host: &dyn ClientHost, raw: &mut dyn DrawContext, raw_mouse: [f32; 2]) {
        let mut view = View {
            inner: raw,
            k: MENU_SCALE,
        };
        let batch: &mut dyn DrawContext = &mut view;
        let [w, h] = batch.size();
        let mouse = [raw_mouse[0] / MENU_SCALE, raw_mouse[1] / MENU_SCALE];
        self.scr_w.store(w.to_bits(), Relaxed);
        self.scr_h.store(h.to_bits(), Relaxed);
        let accent = acc(host);
        let g = grid(w, h);
        let query = self
            .search
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let expanded = *self.expanded.lock().unwrap_or_else(|p| p.into_inner());
        let scrolls = *self.col_scroll.lock().unwrap_or_else(|p| p.into_inner());
        let collapsed = *self.collapsed.lock().unwrap_or_else(|p| p.into_inner());
        let sec = 0xaaffffffu32;
        let ter = 0x66ffffffu32;

        for (ci, list) in columns().iter().enumerate() {
            let rows = filtered(list, &query);
            let col_exp = if expanded.is_some_and(|k| list.iter().any(|d| d.key == k)) {
                expanded
            } else {
                None
            };
            let mut crect = column_rect(g, ci, &rows, col_exp);
            if collapsed[ci] {
                crect[3] = COL_HEADER_H + 2.0;
            }
            let [x, y, cw, ch] = crect;
            let hov_col = point_in([x, y, cw, ch], mouse);
            fill_round(
                batch,
                [x - 1.0, y + 2.0, cw + 2.0, ch + 2.0],
                11.0,
                0x18000000,
            );
            glass(
                batch,
                [x, y, cw, ch],
                10.0,
                if hov_col { 0x26ffffff } else { 0x1bffffff },
                if hov_col { 0x3dffffff } else { 0x29ffffff },
            );
            // Glass sheen across the top edge.
            batch.fill_gradient([x + 2.0, y + 2.0, cw - 4.0, 28.0], 0x12ffffff, 0x00ffffff);

            if hov_col {
                fill_round(batch, [x + 1.0, y + 1.0, cw - 2.0, COL_HEADER_H - 2.0], 9.0, 0x07ffffff);
            }
            fill_round(batch, [x + 9.0, y + 7.0, 3.0, 3.0], 1.5, accent_glow(accent, 0xff));
            batch.text(COL_NAMES[ci], [x + 16.0, y + 4.5], 0xf7ffffff, true);

            let shown = rows.len();
            let cnt = format!("{shown}");
            let cntw = batch.text_width(&cnt);
            batch.text(&cnt, [x + cw - cntw - 23.0, y + 4.5], ter, false);
            batch.text(
                if collapsed[ci] { ">" } else { "v" },
                [x + cw - 10.0, y + 4.5],
                0x8affffff,
                false,
            );
            batch.fill(
                [x + 8.0, y + COL_HEADER_H - 1.0, cw - 16.0, 1.0],
                0x12ffffff,
            );

            if collapsed[ci] {
                continue;
            }

            let body_y = y + COL_HEADER_H + 1.0;
            let body_h = ch - COL_HEADER_H - 2.0;
            let (base, content) = list_geometry(&rows, expanded, body_h);
            let sc = (scrolls[ci] as f32).min((content - body_h).max(0.0));

            let clipped = batch
                .push_clip([x + 1.0, body_y, cw - 2.0, body_h])
                .is_ok();
            if rows.is_empty() {
                let txt = "Ничего не найдено";
                let tw = batch.text_width(txt);
                batch.text(
                    txt,
                    [x + (cw - tw) * 0.5, body_y + 16.0],
                    ter,
                    false,
                );
            }

            let mut ry = body_y + 2.0 - sc;
            for def in &rows {
                let exp = expanded == Some(def.key);
                let extra = if exp { expanded_extra(def.key) } else { 0.0 };
                let rh = base + extra;
                if ry + rh > body_y - 1.0 && ry < body_y + body_h {
                    let row = [x + 4.0, ry, cw - 8.0, (base - 1.0).max(10.0)];
                    let enabled = self.module_on(host, def.key);
                    let action = is_action_module(def.key);
                    let hover = point_in(row, mouse);
                    if hover || enabled {
                        fill_round(
                            batch,
                            row,
                            5.0,
                            if hover { 0x15ffffff } else { 0x08ffffff },
                        );
                    }
                    let can_expand = !controls(def.key).is_empty();
                    let reserve = if action { 14.0 } else { 34.0 };
                    menu::text_fit(
                        batch,
                        def.label,
                        [row[0] + 5.0, row[1] + (row[3] - 9.0) * 0.5],
                        row[2] - reserve,
                        if enabled {
                            0xf7ffffff
                        } else if hover {
                            0xceffffff
                        } else {
                            0x8cffffff
                        },
                    );
                    if !action {
                        self.ui_switch(
                            batch,
                            [
                                row[0] + row[2] - 27.0,
                                row[1] + (row[3] - 9.0) * 0.5,
                                17.0,
                                9.0,
                            ],
                            def.key,
                            enabled,
                            accent,
                        );
                    } else if def.key == "sdk_info" {
                        let q = "?";
                        let qw = batch.text_width(q);
                        batch.text(q, [row[0] + row[2] - qw - 5.0, row[1] + 2.5], ter, false);
                    }
                    if can_expand {
                        batch.text(
                            if exp { "v" } else { ">" },
                            [row[0] + row[2] - 9.0, row[1] + (row[3] - 9.0) * 0.5],
                            if exp { accent_glow(accent, 0xdd) } else { 0x55ffffff },
                            false,
                        );
                    }

                    if exp {
                        let panel = [
                            row[0] + 2.0,
                            ry + base,
                            row[2] - 4.0,
                            (extra - 4.0).max(1.0),
                        ];
                        fill_round(batch, panel, 7.0, 0x0bffffff);
                        round_outline(batch, panel, 7.0, 0x1fffffff);
                        let mut cy = panel[1] + 3.0;
                        for ctl in controls(def.key).iter() {
                            self.inline_ctl(
                                host,
                                batch,
                                ctl,
                                panel[0] + 2.0,
                                cy,
                                panel[2] - 4.0,
                                mouse,
                                accent,
                            );
                            cy += ctl_h(ctl);
                        }
                    }
                }
                ry += rh;
            }
            if clipped {
                let _ = batch.pop_clip();
            }
            if content > body_h + 0.5 {
                menu::scrollbar(
                    batch,
                    [x + cw - 6.0, body_y + 4.0, 2.0, body_h - 8.0],
                    sc as usize,
                    content as usize,
                    body_h as usize,
                    accent,
                );
            }
        }

        // Floating close button.
        let close = [g.x0 + g.total_w - 10.0, g.top - 16.0, 13.0, 13.0];
        let hc = point_in(close, mouse);
        fill_round(
            batch,
            close,
            6.5,
            if hc { 0x3dffffff } else { 0x1bffffff },
        );
        round_outline(
            batch,
            close,
            6.5,
            if hc { 0x66ffffff } else { 0x2bffffff },
        );
        let xw = batch.text_width("x");
        batch.text(
            "x",
            [close[0] + (close[2] - xw) * 0.5, close[1] + 2.0],
            if hc { 0xf7ffffff } else { 0x9effffff },
            false,
        );

        // Search + settings capsule.
        let cap = capsule_rect(g, w, h);
        fill_round(
            batch,
            [cap[0] + 1.0, cap[1] + 2.0, cap[2] - 2.0, cap[3]],
            14.0,
            0x18000000,
        );
        glass(batch, cap, 13.5, 0x22ffffff, 0x3bffffff);
        batch.fill_gradient(
            [cap[0] + 2.0, cap[1] + 1.0, cap[2] - 4.0, cap[3] * 0.55],
            0x14ffffff,
            0x00ffffff,
        );
        let set_w = 104.0;
        let search_w = cap[2] - set_w;
        let focused = self.search_focus.load(Relaxed);
        if focused {
            round_outline(
                batch,
                [cap[0] + 1.0, cap[1] + 1.0, search_w - 1.0, cap[3] - 2.0],
                13.0,
                accent_glow(accent, 0x88),
            );
        }
        let ix = cap[0] + 12.0;
        let iy = cap[1] + 10.0;
        round_outline(batch, [ix, iy, 6.0, 6.0], 3.0, sec);
        batch.fill([ix + 5.0, iy + 5.0, 2.5, 1.0], sec);
        let label = if query.is_empty() {
            "Search".to_owned()
        } else {
            query.clone()
        };
        batch.text(
            &label,
            [ix + 12.0, cap[1] + 9.5],
            if query.is_empty() { ter } else { 0xf7ffffff },
            false,
        );
        if focused {
            let tw = batch.text_width(&label);
            batch.fill(
                [ix + 12.0 + tw + 1.0, cap[1] + 8.5, 1.0, 11.0],
                accent,
            );
        }
        batch.fill(
            [cap[0] + search_w, cap[1] + 7.0, 1.0, cap[3] - 14.0],
            0x1fffffff,
        );
        let set_r = [cap[0] + search_w, cap[1], set_w, cap[3]];
        let hset = point_in(set_r, mouse);
        if hset {
            fill_round(
                batch,
                [set_r[0] + 1.0, set_r[1] + 2.0, set_r[2] - 2.0, set_r[3] - 4.0],
                12.0,
                0x0dffffff,
            );
        }
        let sx = set_r[0] + 10.0;
        let sy = set_r[1] + 8.5;
        let icon = if hset { 0xf7ffffff } else { sec };
        for (dy, kx) in [(0.0f32, 6.0f32), (5.0, 1.5), (10.0, 4.0)] {
            batch.fill([sx + 2.5, sy + dy, 8.0, 1.0], icon);
            fill_round(batch, [sx + kx, sy + dy - 1.5, 4.0, 4.0], 2.0, icon);
        }
        batch.text(
            "Настройки",
            [set_r[0] + 26.0, set_r[1] + 9.5],
            if hset { 0xf7ffffff } else { sec },
            false,
        );

        // Hide all.
        let ha = hide_all_rect(w, h);
        let hha = point_in(ha, mouse);
        glass(
            batch,
            ha,
            12.0,
            if hha { 0x2cffffff } else { 0x16ffffff },
            if hha { 0x4dffffff } else { 0x29ffffff },
        );
        let hat = "Скрыть все";
        let haw = batch.text_width(hat);
        batch.text(
            hat,
            [ha[0] + (ha[2] - haw) * 0.5, ha[1] + 6.5],
            if hha { 0xf7ffffff } else { 0x99ffffff },
            false,
        );

        // Telegram.
        let tg = telegram_rect(h);
        let htg = point_in(tg, mouse);
        glass(
            batch,
            tg,
            11.0,
            if htg { 0x26ffffff } else { 0x16ffffff },
            if htg { 0x4dffffff } else { 0x29ffffff },
        );
        fill_round(
            batch,
            [tg[0] + 6.0, tg[1] + 4.0, 14.0, 14.0],
            7.0,
            accent_glow(accent, 0xd8),
        );
        batch.text("TG", [tg[0] + 7.5, tg[1] + 6.0], 0xff0b0d12, true);
        batch.text(
            "Наш Телеграм",
            [tg[0] + 25.0, tg[1] + 6.5],
            if htg { 0xf7ffffff } else { 0x99ffffff },
            false,
        );

        // Toast message above the capsule.
        let toast = self
            .toast
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some((msg, at)) = toast {
            if at.elapsed().as_secs_f32() < 2.5 {
                let tw = batch.text_width(&msg);
                let r = [
                    ((w - tw) * 0.5 - 14.0).round(),
                    cap[1] - 32.0,
                    tw + 28.0,
                    22.0,
                ];
                glass(batch, r, 12.0, 0x2affffff, 0x47ffffff);
                batch.text(&msg, [r[0] + 14.0, r[1] + 7.0], 0xf7ffffff, false);
            }
        }

        // Settings / profiles modal.
        if self.settings_open.load(Relaxed) {
            batch.fill([0.0, 0.0, w, h], 0x52000000);
            let mr = settings_modal(w, h);
            fill_round(
                batch,
                [mr[0] - 2.0, mr[1] + 4.0, mr[2] + 4.0, mr[3] + 4.0],
                19.0,
                0x20000000,
            );
            glass(batch, mr, 16.0, 0xdb11161d, 0x3bffffff);
            batch.fill_gradient([mr[0] + 2.0, mr[1] + 1.0, mr[2] - 4.0, 60.0], 0x12ffffff, 0x00ffffff);
            batch.text("Настройки", [mr[0] + 16.0, mr[1] + 11.0], 0xf7ffffff, true);
            batch.text(
                "Профили и оформление",
                [mr[0] + 16.0, mr[1] + 23.0],
                ter,
                false,
            );
            for i in 0..3usize {
                let c = [CYAN, VIOLET, ACID][i];
                let r = [
                    mr[0] + mr[2] - 66.0 + i as f32 * 14.0,
                    mr[1] + 12.0,
                    9.0,
                    9.0,
                ];
                fill_round(batch, r, 4.5, c);
                if host.setting_choice("accent").unwrap_or(0) as usize == i {
                    round_outline(
                        batch,
                        [r[0] - 2.5, r[1] - 2.5, r[2] + 5.0, r[3] + 5.0],
                        7.0,
                        0xd9ffffff,
                    );
                }
            }
            let mclose = [mr[0] + mr[2] - 20.0, mr[1] + 9.0, 12.0, 12.0];
            let hmc = point_in(mclose, mouse);
            fill_round(
                batch,
                mclose,
                6.0,
                if hmc { 0x3dffffff } else { 0x14ffffff },
            );
            batch.text(
                "x",
                [mclose[0] + 4.0, mclose[1] + 2.0],
                if hmc { 0xf7ffffff } else { 0x99ffffff },
                false,
            );
            batch.fill(
                [mr[0] + 14.0, mr[1] + 35.0, mr[2] - 28.0, 1.0],
                0x14ffffff,
            );

            let body = [mr[0] + 8.0, mr[1] + 40.0, mr[2] - 16.0, mr[3] - 52.0];
            let content = CONFIG_MODS.len() as f32 * 28.0 + 6.0;
            let ms = (self.settings_scroll.load(Relaxed) as f32)
                .min((content - body[3]).max(0.0));
            let clipped = batch.push_clip(body).is_ok();
            let mut my = body[1] + 4.0 - ms;
            for def in CONFIG_MODS.iter() {
                if my + 28.0 > body[1] && my < body[1] + body[3] {
                    let row = [body[0] + 2.0, my, body[2] - 4.0, 26.0];
                    let hrow = point_in(row, mouse);
                    if hrow {
                        fill_round(batch, row, 7.0, 0x10ffffff);
                    }
                    if slot_number(def.key).is_some() {
                        menu::text_fit(
                            batch,
                            def.label,
                            [row[0] + 10.0, row[1] + 9.0],
                            row[2] - 150.0,
                            0xb8ffffff,
                        );
                        let load_r = [row[0] + row[2] - 146.0, row[1] + 5.0, 66.0, 16.0];
                        let save_r = [row[0] + row[2] - 76.0, row[1] + 5.0, 70.0, 16.0];
                        let hl = point_in(load_r, mouse);
                        let hs = point_in(save_r, mouse);
                        fill_round(
                            batch,
                            load_r,
                            6.0,
                            if hl { 0x20ffffff } else { 0x0dffffff },
                        );
                        fill_round(
                            batch,
                            save_r,
                            6.0,
                            if hs { 0x20ffffff } else { 0x0dffffff },
                        );
                        round_outline(batch, load_r, 6.0, 0x2bffffff);
                        round_outline(batch, save_r, 6.0, 0x2bffffff);
                        batch.text("Загрузить", [load_r[0] + 9.0, load_r[1] + 5.0], accent, false);
                        batch.text("Сохранить", [save_r[0] + 9.0, save_r[1] + 5.0], accent, false);
                    } else {
                        menu::text_fit(
                            batch,
                            def.label,
                            [row[0] + 10.0, row[1] + 9.0],
                            row[2] - 80.0,
                            0xb8ffffff,
                        );
                        let action = if def.key.starts_with("preset_") {
                            "Применить"
                        } else {
                            ">"
                        };
                        let aw = batch.text_width(action);
                        batch.text(
                            action,
                            [row[0] + row[2] - aw - 10.0, row[1] + 9.0],
                            accent,
                            false,
                        );
                    }
                }
                my += 28.0;
            }
            if clipped {
                let _ = batch.pop_clip();
            }
            if content > body[3] + 0.5 {
                menu::scrollbar(
                    batch,
                    [mr[0] + mr[2] - 6.0, body[1] + 2.0, 2.0, body[3] - 4.0],
                    ms as usize,
                    content as usize,
                    body[3] as usize,
                    accent,
                );
            }
            let msg = self
                .config_msg
                .lock()
                .map(|m| m.clone())
                .unwrap_or_default();
            if !msg.is_empty() {
                menu::text_fit(
                    batch,
                    &msg,
                    [mr[0] + 16.0, mr[1] + mr[3] - 17.0],
                    mr[2] - 32.0,
                    accent,
                );
            }
        }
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
