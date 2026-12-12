"""Run the mod's pure Rust unit tests with Horizon's compiler and linker."""
from pathlib import Path
import os
import subprocess
import sys

ROOT = Path(r"C:\chapez-real")
TOOLCHAIN = Path(r"C:\ProgramData\horizon-launcher-491cde19\rust\1.99.1-x86_64-pc-windows-gnu")
OUTPUT = Path(r"C:\altbuild\tests")


def main():
    OUTPUT.mkdir(exist_ok=True)
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join((str(TOOLCHAIN / "bin"), str(TOOLCHAIN / "mingw64/bin"), env["PATH"]))
    for name in ("building", "visuals", "nickname", "perspective", "freecam", "logic", "mining"):
        binary = OUTPUT / f"{name}_tests.exe"
        built = subprocess.run([str(TOOLCHAIN / "bin/rustc.exe"), "--edition", "2024",
                                "--test", str(ROOT / "src" / f"{name}.rs"),
                                "-o", str(binary)], env=env)
        if built.returncode:
            return built.returncode
        checked = subprocess.run([str(binary)], env=env)
        if checked.returncode:
            return checked.returncode
    return 0


if __name__ == "__main__":
    sys.exit(main())
