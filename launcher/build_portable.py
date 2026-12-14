"""Create the self-contained distribution from an explicit file allowlist."""
from pathlib import Path
import hashlib
import json
import os
import subprocess
import sys
import zipfile
import uuid

BASE = Path(__file__).resolve().parent
INSTANCE = Path(os.environ['APPDATA']) / 'horizon-launcher/versions/native-0a875da-dee23d97ccbb'
ARCHIVE = BASE / 'portable-build/chapez-game.zip'


def main():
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
    stage = BASE / 'portable-build/dist'
    subprocess.run([sys.executable, '-m', 'PyInstaller', '--noconfirm', '--onedir', '--windowed',
                    '--uac-admin',
                    '--name', 'Chapez Launcher', '--icon', str(BASE / 'chapez.ico'),
                    '--add-data', str(BASE / 'chapez.ico') + ';.',
                    '--add-data', str(ARCHIVE) + ';.',
                    '--add-data', str(manifest) + ';.', '--distpath', str(stage),
                    '--workpath', str(BASE / 'portable-build/pyinstaller'),
                     '--specpath', str(BASE / 'portable-build'), str(BASE / 'chapez_launcher.py')], check=True, cwd=BASE)
    config = BASE / 'portable-build/bootstrap.json'
    config.write_text(json.dumps({'version': uuid.uuid4().hex}), encoding='ascii')
    subprocess.run([sys.executable, '-m', 'PyInstaller', '--noconfirm', '--onefile', '--windowed',
                    '--uac-admin',
                    '--name', 'Chapez All-in-One', '--icon', str(BASE / 'chapez.ico'),
                    '--add-data', str(config) + ';.', '--distpath', str(BASE),
                    '--workpath', str(BASE / 'portable-build/bootstrap'),
                    '--specpath', str(BASE / 'portable-build'), str(BASE / 'launcher_bootstrap.py')], check=True, cwd=BASE)
    executable = BASE / 'Chapez All-in-One.exe'
    root = stage / 'Chapez Launcher'
    with zipfile.ZipFile(executable, 'a', zipfile.ZIP_DEFLATED, compresslevel=6) as bundle:
        for path in root.rglob('*'):
            if path.is_file():
                bundle.write(path, path.relative_to(root).as_posix(),
                             compress_type=zipfile.ZIP_STORED if path.suffix == '.zip' else zipfile.ZIP_DEFLATED)
    print(f'Install-once EXE: {executable} ({executable.stat().st_size} bytes)', flush=True)


if __name__ == '__main__':
    main()
