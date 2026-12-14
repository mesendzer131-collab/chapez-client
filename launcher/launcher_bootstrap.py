"""Install the attached launcher into Program Files, then start it."""
from pathlib import Path
import ctypes
import json
import os
import subprocess
import sys
import zipfile


def home():
    program_files = os.environ.get('ProgramW6432') or os.environ.get('ProgramFiles')
    if program_files:
        return Path(program_files) / 'Chapez'
    return Path(os.environ['LOCALAPPDATA']) / 'Chapez'


def shortcut(target, link, description):
    target = str(target)
    link = str(link)
    script = (
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:CHAPEZ_LINK);"
        "$s.TargetPath=$env:CHAPEZ_TARGET;"
        "$s.WorkingDirectory=Split-Path $env:CHAPEZ_TARGET;"
        "$s.IconLocation=$env:CHAPEZ_TARGET + ',0';"
        "$s.Description=$env:CHAPEZ_DESC;"
        "$s.Save()"
    )
    env = os.environ.copy()
    env.update(CHAPEZ_LINK=link, CHAPEZ_TARGET=target, CHAPEZ_DESC=description)
    try:
        link_path = Path(link)
        link_path.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(['powershell', '-NoProfile', '-NonInteractive', '-Command', script],
                       env=env, capture_output=True, creationflags=subprocess.CREATE_NO_WINDOW,
                       timeout=30)
    except (OSError, subprocess.SubprocessError):
        pass


def main():
    if not getattr(sys, 'frozen', False) or not hasattr(sys, '_MEIPASS'):
        raise RuntimeError('Запустите Chapez All-in-One.exe')
    config = json.loads((Path(sys._MEIPASS) / 'bootstrap.json').read_text())
    root = home() / 'launcher' / config['version']
    marker = root / '.complete'
    if not marker.exists():
        root.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(sys.executable) as archive:
            for entry in archive.infolist():
                relative = Path(entry.filename)
                if relative.is_absolute() or '..' in relative.parts or relative.drive:
                    raise RuntimeError('Invalid installation path')
                archive.extract(entry, root)
        marker.write_text(config['version'], encoding='ascii')
    launcher = root / 'Chapez Launcher.exe'
    desktop = Path(os.environ.get('PUBLIC', r'C:\Users\Public')) / 'Desktop'
    start_menu = Path(os.environ.get('ProgramData', r'C:\ProgramData')) / 'Microsoft/Windows/Start Menu/Programs'
    shortcut(launcher, desktop / 'Chapez.lnk', 'Chapez Client')
    shortcut(launcher, start_menu / 'Chapez.lnk', 'Chapez Client')
    subprocess.Popen([str(launcher), '--autoplay', *sys.argv[1:]], cwd=root)


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        ctypes.windll.user32.MessageBoxW(None, str(error), 'Chapez — ошибка установки', 16)
        raise
