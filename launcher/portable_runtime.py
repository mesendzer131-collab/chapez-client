"""Install the embedded game into Program Files or this user's local application data."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import zipfile

import chapez_skin


def payload():
    return Path(getattr(sys, '_MEIPASS', Path(__file__).parent)) / 'chapez-game.zip'


def home(scope='machine'):
    if scope == 'machine':
        program_files = os.environ.get('ProgramW6432') or os.environ.get('ProgramFiles')
        if program_files:
            return Path(program_files) / 'Chapez'
    return Path(os.environ['LOCALAPPDATA']) / 'Chapez'


def prepare(progress=lambda text: None, scope='machine'):
    archive = payload()
    if not archive.is_file():
        raise RuntimeError('Embedded game archive is missing')
    base = home(scope)
    base.mkdir(parents=True, exist_ok=True)
    manifest = archive.with_name('game-manifest.json')
    if manifest.is_file():
        digest = json.loads(manifest.read_text(encoding='utf-8'))['sha256']
    else:
        with archive.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    destination = base / 'versions' / digest[:16]
    marker = destination / '.complete'
    if not marker.exists():
        destination.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(archive) as packed:
            files = packed.infolist()
            for index, entry in enumerate(files):
                relative = Path(entry.filename)
                if relative.is_absolute() or '..' in relative.parts:
                    raise RuntimeError('Invalid archive path')
                if index % 100 == 0:
                    progress(f'Распаковка игры: {index * 100 // max(1, len(files))}%')
                packed.extract(entry, destination)
        record = json.loads((destination / 'client/native-mods.json').read_text(encoding='utf-8'))
        for library in record['libraries']:
            path = destination / 'client' / library['file']
            with path.open('rb') as stream:
                actual = hashlib.file_digest(stream, 'sha256').hexdigest()
            if actual != library['sha256']:
                raise RuntimeError('Native library hash mismatch: ' + library['file'])
    game = base / 'game'
    game.mkdir(exist_ok=True)
    content_marker = game / '.chapez-content-version'
    if not content_marker.exists() or content_marker.read_text(encoding='ascii') != digest:
        progress('Устанавливаем ресурсы игры…')
        shutil.copytree(destination / 'content', game / 'horizon-native-mods/chapez_client', dirs_exist_ok=True)
        content_marker.write_text(digest, encoding='ascii')
    if not marker.exists():
        marker.write_text(digest, encoding='ascii')
    return destination, game


def launch(name, progress=lambda text: None, scope='machine'):
    running = subprocess.run(['tasklist', '/FI', 'IMAGENAME eq horizon-client.exe', '/FO', 'CSV', '/NH'],
                             capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW)
    if b'"horizon-client.exe"' in running.stdout.lower():
        raise RuntimeError('A Horizon client is already running')
    destination, game = prepare(progress, scope)
    client = destination / 'client'
    base = home(scope)
    args = [str(client / 'horizon-ctl.exe'), '--socket', str(base / 'control.json'),
            '--timeout', '90', 'launch', '--game', str(client / 'horizon-client.exe'),
            '--name', name, '--game-dir', str(game), '--home', str(game),
            '--resources', str(destination / 'resources'), '--render-distance', '4',
            '--width', '1280', '--height', '720']
    env = os.environ.copy()
    env['HORIZON_PLAYER_NAME'] = name
    chapez_skin.prepare_launch(game, env, name)
    with (game / 'launcher.log').open('ab') as log:
        subprocess.Popen(args, cwd=client, env=env, stdin=subprocess.DEVNULL,
                         stdout=log, stderr=subprocess.STDOUT,
                         creationflags=subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP)
