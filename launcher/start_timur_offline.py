"""Launch Chapez without an account, with offline-server and LAN support."""
from pathlib import Path
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import argparse

import chapez_skin

INSTANCE = Path(os.environ["APPDATA"]) / "horizon-launcher/versions/native-0a875da-dee23d97ccbb"
RUNTIME = Path(r"C:\altbuild\offline-client")
GAME = Path(r"C:\altbuild\offline-game")
SOCKET = Path(r"C:\altbuild\timur-control.json")


def main(argv=None):
    parser = argparse.ArgumentParser(description="Launch the offline Chapez Client.")
    parser.add_argument("--name", default=os.environ.get("HORIZON_PLAYER_NAME", "timur"), help="offline player name")
    parser.add_argument("--world", help="optional world folder; omit to open the title screen")
    options = parser.parse_args(argv)
    if not re.fullmatch(r"[A-Za-z0-9_]{1,16}", options.name):
        parser.error("name must contain 1-16 English letters, digits or underscores")
    tasks = subprocess.run(["tasklist", "/FI", "IMAGENAME eq horizon-client.exe", "/FO", "CSV", "/NH"], capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW)
    if b'"horizon-client.exe"' in tasks.stdout.lower():
        raise RuntimeError("A Horizon client is already running; keep only one instance")
    pending = Path(r"C:\altbuild\pending-builders.json")
    if pending.exists():
        update = json.loads(pending.read_text(encoding="utf-8"))
        built = Path(r"C:\altbuild\out\mod_chapez_client.dll")
        if hashlib.sha256(built.read_bytes()).hexdigest() != update["sha256"]:
            raise RuntimeError("Pending builder update hash mismatch")
        import deploy_visuals
        deploy_visuals.main()
        pending.unlink()
    RUNTIME.mkdir(exist_ok=True)
    GAME.mkdir(exist_ok=True)
    # A standalone runtime uses the engine's documented direct launch mode.
    # Hard links avoid duplicating the large, immutable native dependencies.
    for source in [INSTANCE / "horizon-client.exe", INSTANCE / "horizon-ctl.exe", *INSTANCE.glob("*.dll")]:
        target = RUNTIME / source.name
        if target.exists():
            if os.path.samefile(source, target):
                continue
            if target.stat().st_size == source.stat().st_size and hashlib.sha256(target.read_bytes()).digest() == hashlib.sha256(source.read_bytes()).digest():
                continue
            target.unlink()
        try:
            os.link(source, target)
        except OSError:
            shutil.copy2(source, target)
    shutil.copy2(INSTANCE / "native-mods.json", RUNTIME / "native-mods.json")
    # Native content packages are resolved beside the executable and keep
    # their exported package checksum, independently of the rebuilt DLL.
    shutil.copytree(INSTANCE / "horizon-native-mods", RUNTIME / "horizon-native-mods", dirs_exist_ok=True)
    record = json.loads((RUNTIME / "native-mods.json").read_text(encoding="utf-8"))
    for library in record["libraries"]:
        actual = hashlib.sha256((RUNTIME / library["file"]).read_bytes()).hexdigest()
        if actual != library["sha256"]:
            raise RuntimeError("Native library hash mismatch: " + library["file"])
    sources = Path(r"C:\chapez-real")
    content = GAME / "horizon-native-mods/chapez_client"
    content.mkdir(parents=True, exist_ok=True)
    shutil.copy2(sources / "horizon-mod.toml", content / "horizon-mod.toml")
    shutil.copytree(sources / "assets", content / "assets", dirs_exist_ok=True)
    if not (GAME / "horizon-graphics.txt").exists():
        shutil.copy2(INSTANCE / "horizon-graphics.txt", GAME / "horizon-graphics.txt")
    args = [str(RUNTIME / "horizon-ctl.exe"), "--socket", str(SOCKET), "--timeout", "55", "launch",
            "--game", str(RUNTIME / "horizon-client.exe"),
            "--name", options.name, "--game-dir", str(GAME), "--home", str(GAME),
            "--resources", str(INSTANCE / ".local/horizon-client/26.3"),
            "--test-terrain", "--render-distance", "4", "--width", "1280", "--height", "720"]
    if options.world:
        if not re.fullmatch(r"[A-Za-z0-9_ -]{1,32}", options.world):
            parser.error("world name may contain only English letters, digits, spaces, hyphens and underscores")
        args.extend(["--world", options.world, "--creative", "--wait"])
    env = os.environ.copy()
    env["HORIZON_PLAYER_NAME"] = options.name
    chapez_skin.prepare_launch(GAME, env, options.name)
    log = (GAME / "launcher.log").open("ab")
    flags = subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP
    process = subprocess.Popen(args, cwd=RUNTIME, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, creationflags=flags)
    log.close()
    destination = f"world {options.world}" if options.world else "main menu"
    print(f"Started {destination} as {options.name}. Game log: {GAME / 'timur-control.log'}")
    print(f"PID: {process.pid}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
