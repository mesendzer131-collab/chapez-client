"""Install the successfully built DLL and update only its library SHA256."""
from datetime import datetime
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess

INSTANCE = Path(os.environ["APPDATA"]) / "horizon-launcher/versions/native-0a875da-dee23d97ccbb"
BUILT = Path(r"C:\altbuild\out\mod_chapez_client.dll")


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    processes = subprocess.run(["tasklist", "/FI", "IMAGENAME eq horizon-client.exe", "/FO", "CSV", "/NH"], capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW)
    if b'"horizon-client.exe"' in processes.stdout.lower():
        raise RuntimeError("Close the running Horizon client before installing the DLL")
    dll = INSTANCE / BUILT.name
    manifest = INSTANCE / "native-mods.json"
    original = manifest.read_bytes()
    config = json.loads(original)
    old_mods = json.dumps(config.get("mods"), sort_keys=True)
    libraries = [library for library in config["libraries"] if library["file"] == BUILT.name]
    if len(libraries) != 1:
        raise RuntimeError("Expected exactly one Chapez library entry")
    digest = sha256(BUILT)
    libraries[0]["sha256"] = digest
    assert json.dumps(config.get("mods"), sort_keys=True) == old_mods
    backup = Path(r"C:\altbuild\backups") / ("deploy-" + datetime.now().strftime("%Y%m%d-%H%M%S"))
    backup.mkdir(parents=True)
    shutil.copy2(dll, backup / dll.name)
    (backup / manifest.name).write_bytes(original)
    staged_dll = dll.with_suffix(".dll.new")
    staged_json = manifest.with_suffix(".json.new")
    shutil.copy2(BUILT, staged_dll)
    if sha256(staged_dll) != digest:
        raise RuntimeError("Staged DLL hash mismatch")
    staged_json.write_text(json.dumps(config, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    try:
        os.replace(staged_dll, dll)
        os.replace(staged_json, manifest)
        installed = json.loads(manifest.read_text(encoding="utf-8"))
        assert sha256(dll) == next(library["sha256"] for library in installed["libraries"] if library["file"] == BUILT.name)
    except Exception:
        shutil.copy2(backup / dll.name, dll)
        manifest.write_bytes(original)
        raise
    print(f"Installed DLL: {dll.stat().st_size} bytes")
    print("SHA256: " + digest)
    print("Backup: " + str(backup))


if __name__ == "__main__":
    main()
