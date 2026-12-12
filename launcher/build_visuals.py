"""Build against Horizon's matching Rust toolchain; leave the installed DLL alone."""
from pathlib import Path
import hashlib
import os
import re
import shutil
import subprocess
import sys

ROOT = Path(r"C:\chapez-real")
STAGE = Path(r"C:\altbuild\chapez_client")
PACKAGE = Path(r"C:\ProgramData\horizon-launcher-491cde19\native\prebuilt-package")
TOOLCHAIN = Path(r"C:\ProgramData\horizon-launcher-491cde19\rust\1.99.1-x86_64-pc-windows-gnu")
OUTPUT = Path(r"C:\altbuild\out")


def main():
    OUTPUT.mkdir(exist_ok=True)
    # --stage builds the edited altbuild sources without replacing them with
    # the separate development checkout.
    if "--stage" not in sys.argv:
        for source in (ROOT / "src").rglob("*.rs"):
            target = STAGE / source.relative_to(ROOT)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, target)
        for name in ("Cargo.toml", "horizon-mod.toml"):
            shutil.copy2(ROOT / name, STAGE / name)
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join((str(TOOLCHAIN / "bin"), str(TOOLCHAIN / "mingw64/bin"), env["PATH"]))
    args = [str(TOOLCHAIN / "bin/rustc.exe"), "--edition", "2024",
            "-C", "prefer-dynamic", "-C", "opt-level=3"]
    for folder in ("deps", "host", "native"):
        args += ["-L", str(PACKAGE / folder)]
    args += ["-C", "link-arg=-Wl,--stack,142606336",
             "-C", "link-arg=-L" + str(PACKAGE / "native"),
             "--crate-type", "dylib", "--crate-name", "mod_chapez_client",
             "-C", "metadata=chapez_client"]
    for name in ("mod_api", "mod_vocab", "mod_points"):
        args += ["--extern", f"{name}={PACKAGE / 'deps' / (name + '.dll')}"]
    args += ["--out-dir", str(OUTPUT), str(STAGE / "src/lib.rs")]
    result = subprocess.run(args, cwd=STAGE, env=env, capture_output=True)
    log = result.stdout + result.stderr
    Path(r"C:\altbuild\build.log").write_bytes(log)
    sys.stdout.write(log.decode("utf-8", errors="replace"))
    if result.returncode:
        return result.returncode
    dll = OUTPUT / "mod_chapez_client.dll"
    objdump = TOOLCHAIN / "mingw64/bin/objdump.exe"
    instance = Path(os.environ["APPDATA"]) / "horizon-launcher/versions/native-0a875da-dee23d97ccbb"
    patch_imports = subprocess.check_output([str(objdump), "-p", str(instance / "horizon_patch.dll")], text=True)
    imported = patch_imports.split("DLL Name: mod_chapez_client.dll", 1)[1].split("DLL Name:", 1)[0]
    required = re.findall(r"\b_R\w+", imported)
    exports = subprocess.check_output([str(objdump), "-p", str(dll)], text=True)
    if not required or any(symbol not in exports for symbol in required):
        raise RuntimeError("Built DLL is missing a symbol imported by Horizon's camera patch")
    print("Native camera patch ABI: OK")
    print(f"Built: {dll} ({dll.stat().st_size} bytes)")
    print("SHA256: " + hashlib.sha256(dll.read_bytes()).hexdigest())
    return 0


if __name__ == "__main__":
    sys.exit(main())
