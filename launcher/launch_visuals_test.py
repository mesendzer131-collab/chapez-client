"""Start a single isolated test world with the installed native mod."""
from pathlib import Path
import os
import subprocess

INSTANCE = Path(os.environ["APPDATA"]) / "horizon-launcher/versions/native-0a875da-dee23d97ccbb"
TEST = Path(r"C:\altbuild\visuals-smoke")
SOCKET = Path(r"C:\altbuild\visuals-control.json")


def main():
    tasks = subprocess.run(["tasklist", "/FI", "IMAGENAME eq horizon-client.exe", "/FO", "CSV", "/NH"], capture_output=True)
    if b'"horizon-client.exe"' in tasks.stdout.lower():
        raise RuntimeError("A Horizon client is already running")
    TEST.mkdir(exist_ok=True)
    launcher = Path(os.environ["USERPROFILE"]) / "Downloads/Telegram Desktop/bariton-horizon/horizon-launcher.exe"
    args = [str(launcher), "play", "--instance", "port:bariton-horizon",
            "--version", INSTANCE.name]
    for arg in ("--control", "--control-socket", str(SOCKET),
                "--game-dir", str(TEST), "--home", str(TEST),
                "--test-terrain", "--render-distance", "4", "--width", "1280", "--height", "720"):
        args.append("--arg=" + arg)
    with (TEST / "launcher.log").open("wb") as log:
        process = subprocess.Popen(args, cwd=INSTANCE, stdout=log, stderr=subprocess.STDOUT)
    print(f"Launcher PID: {process.pid}; log: {TEST / 'launcher.log'}")


if __name__ == "__main__":
    main()
