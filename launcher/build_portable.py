"""Create the self-contained distribution(s) from an explicit file allowlist.

Two variants are built from the same payload:
  machine - asks for administrator rights, installs into Program Files;
  user    - no elevation, installs into %LOCALAPPDATA%\\Chapez.
"""
from pathlib import Path
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import zipfile
import uuid

BASE = Path(__file__).resolve().parent
INSTANCE = Path(os.environ['APPDATA']) / 'horizon-launcher/versions/native-0a875da-dee23d97ccbb'
ARCHIVE = BASE / 'portable-build/chapez-game.zip'
VARIANTS = {
    'machine': ('Chapez All-in-One', True),
    'user': ('Chapez All-in-One User', False),
}


def build_archive():
    ARCHIVE.parent.mkdir(exist_ok=True)
    record = json.loads((INSTANCE / 'native-mods.json').read_text(encoding='utf-8'))
    replacement = BASE / 'out/mod_chapez_client.dll'
    for library in record['libraries']:
        if library['file'] == replacement.name:
            library['sha256'] = hashlib.sha256(replacement.read_bytes()).hexdigest()
    files = []
    for path in [INSTANCE / 'horizon-client.exe', INSTANCE / 'horizon-ctl.exe', *INSTANCE.glob('*.dll')]:
        source = replacement if path.name == replacement.name else path
        files.append((source, 'client/' + path.name))
    for source, target in [(INSTANCE / 'horizon-native-mods', 'client/horizon-native-mods'),
                            (INSTANCE / '.local/horizon-client/26.3', 'resources'),
                            (Path(r'C:\chapez-real\assets'), 'content/assets')]:
        for path in source.rglob('*'):
            if path.is_file():
                files.append((path, target + '/' + path.relative_to(source).as_posix()))
    files.append((Path(r'C:\chapez-real\horizon-mod.toml'), 'content/horizon-mod.toml'))
    total = sum(p.stat().st_size for p, _ in files)
    print(f'Packing {len(files)} files, {total / 1024**2:.1f} MiB', flush=True)
    with zipfile.ZipFile(ARCHIVE, 'w', zipfile.ZIP_DEFLATED, compresslevel=6) as packed:
        for path, name in files:
            packed.write(path, name)
        packed.writestr('client/native-mods.json', json.dumps(record, ensure_ascii=False))
    print(f'Game archive: {ARCHIVE.stat().st_size / 1024**2:.1f} MiB', flush=True)
    manifest = ARCHIVE.with_name('game-manifest.json')
    with ARCHIVE.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    manifest.write_text(json.dumps({'sha256': digest}), encoding='utf-8')
    return manifest


def build_variant(scope, manifest):
    name, admin = VARIANTS[scope]
    meta = BASE / 'portable-build' / ('meta-' + scope)
    if meta.exists():
        shutil.rmtree(meta)
    meta.mkdir(parents=True)
    scope_file = meta / 'scope.json'
    scope_file.write_text(json.dumps({'scope': scope}), encoding='ascii')
    config = meta / 'bootstrap.json'
    config.write_text(json.dumps({'version': uuid.uuid4().hex, 'scope': scope}), encoding='ascii')
    stage = BASE / 'portable-build' / ('dist-' + scope)
    if stage.exists():
        shutil.rmtree(stage)
    spec = BASE / 'portable-build' / ('spec-' + scope)
    if spec.exists():
        shutil.rmtree(spec)
    spec.mkdir(parents=True)
    launcher_args = [sys.executable, '-m', 'PyInstaller', '--noconfirm', '--onedir', '--windowed']
    if admin:
        launcher_args.append('--uac-admin')
    launcher_args += [
        '--name', 'Chapez Launcher', '--icon', str(BASE / 'chapez.ico'),
        '--add-data', str(BASE / 'chapez.ico') + ';.',
        '--add-data', str(ARCHIVE) + ';.',
        '--add-data', str(manifest) + ';.',
        '--add-data', str(scope_file) + ';.',
        '--distpath', str(stage),
        '--workpath', str(BASE / 'portable-build' / ('pyinstaller-' + scope)),
        '--specpath', str(spec),
        str(BASE / 'chapez_launcher.py'),
    ]
    subprocess.run(launcher_args, check=True, cwd=BASE)
    bootstrap_args = [sys.executable, '-m', 'PyInstaller', '--noconfirm', '--onefile', '--windowed']
    if admin:
        bootstrap_args.append('--uac-admin')
    bootstrap_args += [
        '--name', name, '--icon', str(BASE / 'chapez.ico'),
        '--add-data', str(config) + ';.',
        '--distpath', str(meta),
        '--workpath', str(meta / 'work'),
        '--specpath', str(meta),
        str(BASE / 'launcher_bootstrap.py'),
    ]
    subprocess.run(bootstrap_args, check=True, cwd=BASE)
    executable = meta / (name + '.exe')
    root = stage / 'Chapez Launcher'
    with zipfile.ZipFile(executable, 'a', zipfile.ZIP_DEFLATED, compresslevel=6) as bundle:
        for path in root.rglob('*'):
            if path.is_file():
                bundle.write(path, path.relative_to(root).as_posix(),
                             compress_type=zipfile.ZIP_STORED if path.suffix == '.zip' else zipfile.ZIP_DEFLATED)
    output = BASE / (name + '.exe')
    shutil.copy2(executable, output)
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    print(f'{scope}: {output} ({output.stat().st_size} bytes) sha256={digest}', flush=True)
    return output, digest


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--scope', choices=['machine', 'user', 'both'], default='both')
    options = parser.parse_args()
    manifest = build_archive()
    scopes = ['machine', 'user'] if options.scope == 'both' else [options.scope]
    for scope in scopes:
        build_variant(scope, manifest)


if __name__ == '__main__':
    main()
