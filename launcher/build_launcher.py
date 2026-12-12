"""Package the GUI and launch helpers as one Windows executable."""
from pathlib import Path
import subprocess
import sys
from PIL import Image, ImageDraw

BASE = Path(__file__).resolve().parent
icon = Image.new("RGBA", (256, 256), "#0b101b")
draw = ImageDraw.Draw(icon)
draw.rounded_rectangle((12, 12, 244, 244), radius=52, fill="#121c2d")
draw.line([(178, 66), (88, 66), (63, 96), (63, 162), (88, 190), (178, 190)], fill="#64edc0", width=27)
draw.polygon([(150, 112), (203, 88), (203, 142), (150, 166)], fill="#64edc0")
icon.save(BASE / "chapez.ico", sizes=[(16,16), (32,32), (48,48), (64,64), (128,128), (256,256)])
subprocess.run([sys.executable, "-m", "PyInstaller", "--noconfirm", "--clean", "--onefile", "--windowed",
                "--name", "Chapez Launcher", "--icon", str(BASE / "chapez.ico"),
                "--add-data", str(BASE / "chapez.ico") + ";.",
                "--distpath", str(BASE), "--workpath", str(BASE / "launcher-build"),
                "--specpath", str(BASE / "launcher-build"), str(BASE / "chapez_launcher.py")], check=True, cwd=BASE)
