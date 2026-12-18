# Chapez Visuals for Horizon 26.3

The native mod keeps version 3.0.0 to match the installed Horizon camera patch.

## Controls

- Left Alt: open or close the settings menu; Escape closes it.
- Tab / Shift+Tab: next / previous category.
- Up / Down: select a module; Enter or Space toggles it.
- Page Up / Page Down: select a setting; Left / Right adjusts it.
- Mouse wheel: scroll the module list or the settings panel under the pointer.
- Z: hold for smooth zoom when enabled.
- J: toggle the X-Ray module (shows only diamond ore, deepslate diamond ore
  and ancient debris).
- F6: hold for Freelook when enabled; release to restore the previous camera.
- Configs: select a preset or slot, then use the explicit APPLY, LOAD or SAVE button.
- R: toggle Scaffold in Movement. Hold solid building blocks; Auto Walk advances
  while confirmed blocks support the next step. Placement rate: 1–20 requests/sec.
- Misc → House Builder: builds a 5x5 shelter around the starting position, with
  three blocks of interior height, a roof and an open doorway facing your initial
  direction. It suppresses walking and sends block placement packets without
  turning the camera. Hold building blocks (up to 96 for an empty site), and
  toggle off/on to restart the plan. External forces can still move the player.
  Both builders use normal reach, inventory and server permissions; rejected
  placements retry after one second. Existing nonreplaceable blocks are preserved.

## Winter title screen and live nickname

The vanilla panorama title is replaced by a custom winter scene: night sky, aurora
ribbons, twinkling stars, moon halo, snowy mountains and pines, snow drifts and
falling snow. The lookup/layout still follows the vanilla title hitboxes, so the
glass buttons for Singleplayer, Multiplayer, Realms, the four icon buttons,
Options and Quit keep working exactly as before, including disabled states.

- The built-in Account Manager (button, panel and account chip) has been removed
  from the title screen; the title screen only draws the winter scene and the
  vanilla buttons.
- Clicking "Выйти из игры" restores the running "Chapez • Launcher" window
  (minimized or behind the game), brings it to the foreground and quits the
  game; if no launcher window is found, the installed `Chapez Launcher.exe` is
  started from Program Files or LocalAppData before the game exits.
- The mod still reads `account.json`
  (`{"name": "...", "skin": <seed>}`) from the mod data folder
  (`<game_dir>/horizon-mod-data/chapez_client/`) once per start and applies its
  nickname live as a display-name override for the local player (`player_name_format`
  and `player_tab_list_name_format` hooks — nametag, chat and Tab list).
- The launcher window has no nickname input: the nickname is read from
  `account.json` (falling back to `launcher-settings.json`, then `player`),
  shown read-only, passed to Horizon as `--name`, and the launcher builds the
  matching 64×64 skin (`skin.png`).

## X-Ray (diamond ore and ancient debris)

The `xray` module in Misc ("X-Ray: алмазы и незерит", hotkey J) hides every block
state except `minecraft:diamond_ore`, `minecraft:deepslate_diamond_ore` and
`minecraft:ancient_debris`. The block render-visibility part is attached through
vanilla block tags covering all blocks (plus an explicit entry for sugar cane),
so the chunk mesher drops all other terrain and the target ores stay visible
through the world.

- Toggle with J in game or from the module menu; the setting is saved and
  re-applied on the next world join.
- Only the three ore block states are kept; all other blocks, fluids and plants
  are hidden.

## Glass block

The `glassblock` module in Visuals ("Стекло блока", enabled by default) draws
the block under the crosshair as a glass cube: six translucent faces, glowing
edges (wide soft glow plus saturated core line) and an animated highlight band
sliding over the top and front faces.

- `glass_color`: accent / white / ice / violet.
- `glass_alpha`: face opacity 4–40% (default 16%), gently pulsing.
- `glass_width`: edge thickness 1–5 (default 2).
- `glass_edges`: glowing edges on/off.
- `glass_through`: walls and other blocks do not hide the glass cube (default on;
  switch off for normal depth testing).
- `glass_shimmer`: moving highlight band on/off.

## Changes

- Custom winter title screen with `account.json` live nickname persistence
  (Account Manager removed in v1.0.10; "Выйти из игры" returns to the launcher).
  The launcher turns the skin seed into a real 64x64 RGBA skin (`skin.png` in
  the mod data folder) and passes it to Horizon through `HORIZON_OFFLINE_SKIN`
  and `HORIZON_OFFLINE_SKIN_MODEL=classic`, so the player's body, arms and legs
  match the launcher preview.
- X-Ray module (J): keeps only diamond ore, deepslate diamond ore and ancient
  debris visible; all other block states are hidden from the chunk mesher.
- KillAura V6 with two modes: "V6: ПРЕДИКТ" aims ahead of the target — over a
  wall for a crit when the wall top is lower, or through the nearest wall end
  when the opening is closer; "V6: ФАНТАЙМ" aims with noise at the nearest
  currently visible hitbox point. V6 jumps for crits by default; the
  "Килаура V6: криты" switch turns crits off (clicks by CPS/cooldown, no jump).
- Nametags through walls: visible for players and mobs without duplicating the
  player ESP name, plus the "Имена через стены: цели" choice (all / mobs only).
- Kill Effects style "РАКЕТА": a rocket flies in, hits the target and explodes
  with a fireball, shockwave rings, debris, smoke column and ground ring.
- Glass block highlight: translucent faces, glowing edges and shimmer.
- TargetHUD: compact minimal target plate — name, distance, mini pixel hearts
  (or a thin HP bar when hearts are disabled), no numeric HP readout.
- Seven categories: Combat, Movement, Visuals, HUD, Cosmetics, Misc and Configs.
- Separate scrolling lists, readable choices, animated switches, descriptions and a live crosshair preview.
- Crosshair shape, RGB, opacity, outline, center dot, line thickness and movement spread.
- Block overlay color, line thickness and translucent fill.
- Extra hit particles: crit, enchanted hit or colored dust, with quantity and dust size controls.
- FPS, server-reported ping, coordinates and compass direction in a compact HUD card.
- CPS uses a moving one-second window for each physical mouse button.
- Equipment HUD shows item icons, remaining durability and optional held items.
- Potion timers show minutes and seconds, including infinite effects.
- GUI blur uses the game's configured menu blur radius.
- Scoreboard sidebar can be hidden.
- Clear Water removes the underwater overlay and water fog; Clear Lava removes lava fog.
- Freelook follows the player and checks camera obstruction.
- Nick Switcher changes the local player's display name in name tags, chat and the player list; it does not alter the actual offline profile or saved-world identity.
- Live nickname: the nickname saved in `account.json` replaces the launched
  profile name for the local player on the fly (nametag, chat, Tab list) via the
  name-format hooks; no restart is needed. The launcher reads the same
  `account.json` and shows the nickname without an input field.
- Trails and particle cosmetics follow the player rather than the third-person camera.
- Kill effects require a reported death; unloading a target no longer triggers a false kill effect.
- New visual settings persist in slots. Read/write errors are reported. Reset keeps saved slots.
- Broken source fragments were repaired; the native camera patch's imported symbol is checked during builds.

## Limits

Removing fog does not implement Fullbright: it does not change the lightmap.
The installed SDK does not expose the required vanilla overrides for full 1.7 animations,
Motion Blur, vanilla No Hurt Cam, item/enchantment glint, dropped-item physics,
vanilla hurt tint, a client clock/weather override or replacement sky textures.
Scoreboard styling is limited to hiding the entire sidebar.
Capes, wings and halo remain local particle cosmetics, not textured player models.
Trails apply to the local player; arrow trails are not included.
Hit effects follow health updates after a local attack; attribution cannot be guaranteed
when several players damage the same entity simultaneously.
Offline ping may be unknown and is shown as `-- ms`.
The title screen override applies only to the `title` screen; world select, options,
multiplayer and other vanilla screens remain unchanged. Custom title buttons reuse the
vanilla hitboxes, so button positions are fixed by the game's title layout.
The live nickname is read from `account.json` at start and applied as a
display-name substitution for the local player (nametag, chat, Tab list); it
does not change the saved-world player data or the UUID. The launcher passes
the saved name as `--name` on the next start.

## Build and launch

Run `python C:\altbuild\build_visuals.py` to sync sources and build with Horizon's Rust 1.99.1.
Run `python C:\altbuild\verify_visuals.py` for the pure Rust tests.
Run `python C:\altbuild\deploy_visuals.py` with Horizon closed to install the DLL and update
only its library SHA256. Deployment creates a backup under `C:\altbuild\backups`.

`C:\altbuild\chapez.cmd` opens a launch menu for the title screen, an offline nickname,
or a test world. `C:\altbuild\main-menu.cmd` starts the title screen as `timur`.
`C:\altbuild\nick-switcher.cmd` prompts for a validated offline player name.
All use the installed native libraries and prepared resources. The separate ASCII
game folder is `C:\altbuild\offline-game`; the test world is `ChapezVisualsTest`.
The runtime keeps native library hashes and starts without an account session;
offline servers and LAN are available.
