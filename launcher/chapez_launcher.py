"""Chapez desktop launcher. Build with build_portable.py."""
from pathlib import Path
import contextlib
import ctypes
import io
import json
import math
import os
import queue
import random
import re
import sys
import threading
import tkinter as tk
import traceback

import start_timur_offline
import portable_runtime


def install_scope():
    roots = []
    if hasattr(sys, "_MEIPASS"):
        roots.append(Path(sys._MEIPASS))
    roots.append(Path(__file__).resolve().parent)
    for root in roots:
        try:
            return json.loads((root / "scope.json").read_text(encoding="ascii")).get("scope", "machine")
        except (OSError, ValueError, AttributeError):
            continue
    return "machine"


SCOPE = install_scope()
PORTABLE = portable_runtime.payload().is_file()
BASE = portable_runtime.home(SCOPE) if PORTABLE else Path(r"C:\altbuild")
BASE.mkdir(parents=True, exist_ok=True)
PREFS = BASE / "launcher-settings.json"
BG = "#090d16"
CARD = "#121b2c"
TEXT = "#f1f5ff"
MUTED = "#91a0b9"
ACCENT = "#b4f272"
NICK_RE = re.compile(r"[A-Za-z0-9_]{1,16}")


def game_dir():
    return BASE / "game" if PORTABLE else Path(start_timur_offline.GAME)


def account_path():
    return game_dir() / "horizon-mod-data" / "chapez_client" / "account.json"


def skin_from_name(name):
    h = 0x811C9DC5
    for byte in name.encode("utf-8"):
        h ^= byte
        h = (h * 0x01000193) & 0xFFFFFFFF
    return h or 1


def load_account():
    try:
        data = json.loads(account_path().read_text(encoding="utf-8"))
        name = data.get("name")
        skin = data.get("skin")
        if isinstance(name, str) and NICK_RE.fullmatch(name):
            seed = skin & 0xFFFFFFFF if isinstance(skin, int) and skin else skin_from_name(name)
            return name, seed
    except (OSError, ValueError, AttributeError, TypeError):
        pass
    return None, None


def saved_prefs_name():
    try:
        name = json.loads(PREFS.read_text(encoding="utf-8")).get("name")
        if isinstance(name, str) and NICK_RE.fullmatch(name):
            return name
    except (OSError, ValueError, AttributeError):
        pass
    return None


def write_account(name, skin):
    path = account_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    payload = {"name": name, "skin": int(skin) & 0xFFFFFFFF}
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def hash32(value):
    x = value & 0xFFFFFFFF
    x ^= x >> 16
    x = (x * 0x7FEB352D) & 0xFFFFFFFF
    x ^= x >> 15
    x = (x * 0x846CA68B) & 0xFFFFFFFF
    return (x ^ (x >> 16)) & 0xFFFFFFFF


def mix_rgb(a, b, t):
    def channel(shift):
        av = (a >> shift) & 0xFF
        bv = (b >> shift) & 0xFF
        return int(round(av + (bv - av) * t)) & 0xFF
    return (channel(16) << 16) | (channel(8) << 8) | channel(0)


def skin_pixels(seed):
    """Deterministic 8x8 face identical to the in-game account manager."""
    skins = [0xF2CDA6, 0xE4B183, 0xC88D61, 0xA06D47, 0x775135]
    hairs = [0x2B1D14, 0x5A3A22, 0xB07A3A, 0xE6C56A, 0x8A2F2F, 0x3A4A6B]
    eyes = [0x3B6FD9, 0x3F9A6B, 0x7A4A2A, 0x35B9CF, 0x8A4FD0]
    shirts = [0x51607A, 0x9B3B4A, 0x2F7A63, 0x7A5AA8, 0x3A6E9A]
    h = hash32(seed ^ 0x51F15EED)

    def nxt():
        nonlocal h
        h = hash32((h + 0x9E3779B9) & 0xFFFFFFFF)
        return h

    skin = skins[nxt() % len(skins)]
    hair = hairs[nxt() % len(hairs)]
    eye = eyes[nxt() % len(eyes)]
    shirt = shirts[nxt() % len(shirts)]
    style = nxt()
    shade = mix_rgb(skin, 0x000000, 0.28)
    light = mix_rgb(skin, 0xFFFFFF, 0.32)
    rosy = mix_rgb(skin, 0xC4565E, 0.22)
    mouth = mix_rgb(skin, 0x5A2A2A, 0.55)
    px = [[skin] * 8 for _ in range(8)]
    for x in range(8):
        px[0][x] = hair
        px[1][x] = hair
    low = style & 3
    if low == 0:
        for x in range(2, 6):
            px[2][x] = hair
    elif low == 1:
        for x in (2, 3, 5, 6):
            px[2][x] = hair
    elif low == 2:
        for x in range(1, 4):
            px[2][x] = hair
        px[2][5] = hair
    sides = (style >> 2) & 3
    if sides >= 1:
        px[2][0] = hair
        px[2][7] = hair
    if sides >= 2:
        px[3][0] = hair
        px[3][7] = hair
    if sides >= 3:
        px[4][0] = hair
        px[4][7] = hair
    px[2][3] = light
    px[2][4] = light
    px[4][1] = 0xF4F6FB
    px[4][2] = eye
    px[4][5] = eye
    px[4][6] = 0xF4F6FB
    if (style >> 4) & 1:
        brow = mix_rgb(hair, skin, 0.15)
        for x in (1, 2, 5, 6):
            px[3][x] = brow
    px[5][1] = rosy
    px[5][6] = rosy
    px[5][3] = shade
    px[5][4] = shade
    px[6][3] = mouth
    px[6][4] = mouth
    if (style >> 5) & 3 == 3:
        for x in range(8):
            px[6][x] = mouth if x in (3, 4) else hair
        px[5][0] = hair
        px[5][7] = hair
    for x in range(8):
        px[7][x] = shirt
    shirt_hi = mix_rgb(shirt, 0xFFFFFF, 0.32)
    for x in (2, 3, 4, 5):
        px[7][x] = shirt_hi
    return [["#%06x" % color for color in row] for row in px]


def rounded(canvas, x1, y1, x2, y2, r, **options):
    points = [
        x1 + r, y1, x2 - r, y1, x2, y1, x2, y1 + r,
        x2, y2 - r, x2, y2, x2 - r, y2, x1 + r, y2,
        x1, y2, x1, y2 - r, x1, y1 + r, x1, y1,
    ]
    return canvas.create_polygon(points, smooth=True, splinesteps=24, **options)


def lerp_hex(a, b, t):
    ar, ag, ab = (int(a[i:i + 2], 16) for i in (1, 3, 5))
    br, bg, bb = (int(b[i:i + 2], 16) for i in (1, 3, 5))
    return "#%02x%02x%02x" % (
        round(ar + (br - ar) * t),
        round(ag + (bg - ag) * t),
        round(ab + (bb - ab) * t),
    )


class Launcher(tk.Tk):
    def __init__(self):
        super().__init__()
        self.tk.call("tk", "scaling", 96 / 72)
        self.title("Chapez • Launcher")
        self.geometry("960x600")
        self.resizable(False, False)
        self.configure(bg=BG)
        self.messages = queue.Queue()
        self.busy = False
        self.tick = 0
        icon = getattr(sys, "_MEIPASS", str(BASE))
        try:
            self.iconbitmap(str(Path(icon) / "chapez.ico"))
        except tk.TclError:
            pass

        canvas = tk.Canvas(self, width=960, height=600, bg=BG, highlightthickness=0)
        canvas.place(x=0, y=0)
        self.canvas = canvas

        # Vertical night-sky gradient.
        top, middle, bottom = "#070b14", "#0c1423", "#132036"
        for y in range(0, 600, 3):
            t = y / 600
            color = lerp_hex(top, middle, t * 2) if t < 0.5 else lerp_hex(middle, bottom, (t - 0.5) * 2)
            canvas.create_rectangle(0, y, 960, y + 3, fill=color, outline="")

        # Stars in the upper sky.
        rng = random.Random(20261217)
        for _ in range(64):
            sx = rng.uniform(12, 948)
            sy = rng.uniform(10, 330)
            radius = rng.choice([1, 1, 1, 2])
            color = rng.choice(["#2c3f5c", "#385274", "#4a6890", "#647fa7"])
            canvas.create_oval(sx, sy, sx + radius, sy + radius, fill=color, outline="")

        # Animated snow drifting behind the glass card.
        self.snow = []
        for _ in range(40):
            x = rng.uniform(0, 960)
            y = rng.uniform(0, 600)
            radius = rng.choice([1, 1, 1.5, 1.5, 2])
            speed = rng.uniform(0.35, 0.95)
            drift = rng.uniform(0.15, 0.55)
            phase = rng.uniform(0, math.tau)
            color = rng.choice(["#ffffff", "#dbe9ff", "#b9d2f2", "#8fa9c9"])
            item = canvas.create_oval(x, y, x + 2 * radius, y + 2 * radius, fill=color, outline="")
            self.snow.append([item, x, y, radius, speed, drift, phase])

        # Soft mint glow behind the top block and snowy drifts under the cubes.
        canvas.create_oval(70, 296, 260, 430, fill="#1f3b2e", outline="", stipple="gray12")
        canvas.create_oval(0, 486, 470, 590, fill="#14253c", outline="")
        canvas.create_oval(26, 468, 420, 530, fill="#1b314c", outline="")

        # Isometric blocks, drawn locally so the EXE needs no remote artwork.
        def cube(x, y, size, top_color, left_color, right_color):
            half = size / 2
            canvas.create_polygon(x, y, x + size, y - half, x + 2 * size, y, x + size, y + half,
                                  fill=top_color, outline=BG, width=2)
            canvas.create_polygon(x, y, x + size, y + half, x + size, y + size * 1.5, x, y + size,
                                  fill=left_color, outline=BG, width=2)
            canvas.create_polygon(x + size, y + half, x + 2 * size, y, x + 2 * size, y + size,
                                  x + size, y + size * 1.5, fill=right_color, outline=BG, width=2)

        cube(80, 435, 49, "#526343", "#28362b", "#364938")
        cube(178, 435, 49, "#83aa55", "#3c5936", "#557741")
        cube(276, 435, 49, "#40516c", "#1c2b40", "#2b3c55")
        cube(129, 362, 49, "#b4f272", "#597f42", "#83b654")
        # Snow caps on the two grass blocks.
        canvas.create_polygon(80 + 20, 435 - 15, 80 + 49, 435 - 30, 80 + 78, 435 - 15, 80 + 49, 435,
                              fill="#e8f5ff", outline="")
        canvas.create_polygon(178 + 20, 435 - 15, 178 + 49, 435 - 30, 178 + 78, 435 - 15, 178 + 49, 435,
                              fill="#e8f5ff", outline="")

        # Top bar.
        canvas.create_rectangle(0, 0, 960, 3, fill=ACCENT, outline="")
        canvas.create_text(42, 42, text="C /", fill=ACCENT, font=("Segoe UI", 24, "bold"), anchor="w")
        canvas.create_text(104, 42, text="CHAPEZ", fill=TEXT, font=("Segoe UI", 16, "bold"), anchor="w")
        canvas.create_oval(774, 38, 782, 46, fill=ACCENT, outline="")
        canvas.create_text(918, 42, text="HORIZON 26.3 · v1.0.6", fill=MUTED, font=("Segoe UI", 10), anchor="e")
        canvas.create_line(42, 80, 918, 80, fill="#202d40")

        # Hero copy.
        rounded(canvas, 42, 108, 254, 138, 12, fill="#18281c", outline="#2f4a30")
        canvas.create_oval(54, 120, 60, 126, fill=ACCENT, outline="")
        canvas.create_text(68, 123, text="ТВОЁ НОВОЕ ПРИКЛЮЧЕНИЕ", fill=ACCENT,
                           font=("Segoe UI", 9, "bold"), anchor="w")
        canvas.create_text(40, 200, text="Твой мир.\nТвой Chapez.", fill=TEXT,
                           font=("Segoe UI", 42, "bold"), anchor="w")
        canvas.create_text(44, 322, text="Знакомые блоки. Новые возможности.\nВыбери ник — и отправляйся в игру.",
                           fill=MUTED, font=("Segoe UI", 12), anchor="w", width=440)

        # Glass card with layered shadow and top sheen.
        rounded(canvas, 546, 120, 926, 530, 20, fill="#04070d", outline="")
        rounded(canvas, 536, 105, 922, 523, 19, fill="#17263c", outline="")
        rounded(canvas, 540, 110, 918, 518, 18, fill=CARD, outline="#2c3e58")
        rounded(canvas, 548, 116, 910, 176, 13, fill="#17233a", outline="")
        canvas.create_line(566, 112, 892, 112, fill="#3a5478")
        canvas.create_text(570, 154, text="Готов к игре?", fill=TEXT, font=("Segoe UI", 24, "bold"), anchor="w")
        canvas.create_oval(870, 144, 880, 154, fill=ACCENT, outline="")
        canvas.create_oval(867, 141, 883, 157, fill="", outline="#3f5a33")
        canvas.create_text(570, 190, text="Твоё приключение начинается здесь.", fill=MUTED,
                           font=("Segoe UI", 10), anchor="w")

        acc_name, acc_skin = load_account()
        prefs_name = saved_prefs_name()
        if acc_name:
            self.name_value = acc_name
            self.skin_seed = acc_skin
            self.skin_custom = True
            source_hint = "сохранён в менеджере аккаунтов"
        elif prefs_name:
            self.name_value = prefs_name
            self.skin_seed = skin_from_name(prefs_name)
            self.skin_custom = False
            source_hint = "из прошлого запуска"
        else:
            self.name_value = "player"
            self.skin_seed = skin_from_name("player")
            self.skin_custom = False
            source_hint = ""

        canvas.create_text(570, 234, text="НИКНЕЙМ", fill=MUTED, font=("Segoe UI", 9, "bold"), anchor="w")
        if source_hint:
            canvas.create_text(646, 234, text=source_hint, fill=ACCENT, font=("Segoe UI", 8), anchor="w")

        # Skin preview frame.
        rounded(canvas, 570, 250, 628, 308, 9, fill="#0a111d", outline="#2f425d")
        self.skin_canvas = tk.Canvas(self, width=48, height=48, bg="#0a111d", highlightthickness=0)
        self.skin_canvas.place(x=575, y=255)
        self.draw_skin()

        self.name = tk.StringVar(value=self.name_value)
        self.entry = tk.Entry(self, textvariable=self.name, font=("Segoe UI", 18), bg="#0c1422", fg=TEXT,
                              insertbackground=ACCENT, relief="flat", highlightthickness=1, bd=0,
                              highlightbackground="#30445f", highlightcolor=ACCENT, cursor="xterm")
        self.entry.place(x=640, y=252, width=248, height=54)
        canvas.create_text(640, 318, text="1–16 латинских букв, цифр или _", fill=MUTED,
                           font=("Segoe UI", 9), anchor="w")
        canvas.create_text(570, 318, text="твой скин", fill="#6f809a", font=("Segoe UI", 8), anchor="w")
        canvas.create_text(570, 340, text="Этот ник станет твоим профилем в игре.", fill=MUTED,
                           font=("Segoe UI", 9), anchor="w")

        self.play = tk.Button(self, text="ИГРАТЬ   →", command=self.launch, font=("Segoe UI", 14, "bold"),
                              bg=ACCENT, fg="#192512", activebackground="#cbff96", activeforeground="#192512",
                              relief="flat", bd=0, cursor="hand2", disabledforeground="#2f4a2a")
        self.play.place(x=570, y=370, width=318, height=56)
        self.play.bind("<Enter>", lambda _: self.hover_play(True))
        self.play.bind("<Leave>", lambda _: self.hover_play(False))
        canvas.create_line(570, 440, 888, 440, fill="#1f2d42")
        self.status = tk.Label(self, text="Готов к запуску", bg=CARD, fg=MUTED, font=("Segoe UI", 10),
                               anchor="nw", justify="left", wraplength=318)
        self.status.place(x=570, y=448, width=318, height=54)

        canvas.create_line(42, 546, 918, 546, fill="#202d40")
        canvas.create_text(44, 573, text="CHAPEZ  /  HORIZON", fill=MUTED, font=("Segoe UI", 9), anchor="w")
        folder = tk.Label(self, text="Папка игры  ↗", bg=BG, fg=ACCENT, cursor="hand2", font=("Segoe UI", 10))
        folder.place(x=799, y=560)
        folder.bind("<Button-1>", lambda _: self.open_folder())
        folder.bind("<Enter>", lambda _: folder.configure(fg="#d7ffad"))
        folder.bind("<Leave>", lambda _: folder.configure(fg=ACCENT))
        self.name.trace_add("write", lambda *_: self.entry.configure(highlightbackground="#30445f"))
        self.bind("<Return>", lambda _: self.launch())
        self.protocol("WM_DELETE_WINDOW", self.close)
        self.entry.focus_set()
        self.after(40, self.animate_snow)
        self.after(100, self.drain)

    def draw_skin(self):
        c = self.skin_canvas
        c.delete("all")
        pixels = skin_pixels(self.skin_seed)
        cell = 6
        for r, row in enumerate(pixels):
            for col, color in enumerate(row):
                c.create_rectangle(col * cell, r * cell, col * cell + cell, r * cell + cell,
                                   fill=color, outline="")

    def hover_play(self, hover):
        if self.busy:
            return
        self.play.configure(bg="#cbff96" if hover else ACCENT)

    def animate_snow(self):
        self.tick += 1
        t = self.tick
        for snow in self.snow:
            item, x, y, radius, speed, drift, phase = snow
            ny = y + speed
            nx = x + math.sin(t * 0.045 + phase) * drift
            if ny > 604:
                ny = -4
            if nx < -4:
                nx = 964
            elif nx > 964:
                nx = -4
            snow[1], snow[2] = nx, ny
            self.canvas.coords(item, nx, ny, nx + 2 * radius, ny + 2 * radius)
        self.after(40, self.animate_snow)

    def open_folder(self):
        game = game_dir()
        game.mkdir(parents=True, exist_ok=True)
        os.startfile(game)

    def launch(self):
        if self.busy:
            return
        name = self.name.get().strip()
        if not NICK_RE.fullmatch(name):
            self.status.configure(text="Ник: 1–16 латинских букв, цифр или _", fg="#ff9999")
            self.entry.configure(highlightbackground="#b85454", highlightcolor="#ff8a8a")
            self.entry.focus_set()
            return
        self.name.set(name)
        if not self.skin_custom:
            self.skin_seed = skin_from_name(name)
            self.draw_skin()
        try:
            write_account(name, self.skin_seed)
        except OSError:
            pass
        self.busy = True
        self.entry.configure(state="disabled")
        self.play.configure(state="disabled", text="ЗАПУСК…", bg="#7fae52", cursor="arrow")
        self.status.configure(text="Открываем твой мир…", fg=ACCENT)
        threading.Thread(target=self.worker, args=(name,), daemon=True).start()

    def worker(self, name):
        output = io.StringIO()
        try:
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
                if PORTABLE:
                    portable_runtime.launch(name, lambda text: self.messages.put((None, text)), SCOPE)
                else:
                    start_timur_offline.main(["--name", name])
            PREFS.write_text(json.dumps({"name": name}, ensure_ascii=False), encoding="utf-8")
            self.messages.put((True, "Клиент запускается. Хорошей игры!"))
        except Exception as exc:
            detail = traceback.format_exc()
            (BASE / "launcher-error.log").write_text(output.getvalue() + detail, encoding="utf-8")
            message = str(exc)
            if "already running" in message:
                message = "Игра уже запущена. Закрой её перед новым запуском."
            else:
                message = "Не удалось запустить. Подробности: launcher-error.log"
            self.messages.put((False, message))

    def drain(self):
        try:
            success, message = self.messages.get_nowait()
            if success is None:
                self.status.configure(text=message, fg=ACCENT)
                self.after(100, self.drain)
                return
            self.busy = False
            self.entry.configure(state="normal")
            self.play.configure(state="normal", text="ИГРАТЬ   →", bg=ACCENT, cursor="hand2")
            self.status.configure(text=message, fg=ACCENT if success else "#ff9999")
        except queue.Empty:
            pass
        self.after(100, self.drain)

    def close(self):
        if self.busy:
            self.status.configure(text="Дождись завершения подготовки клиента…", fg=ACCENT)
            return
        self.destroy()


if __name__ == "__main__":
    ctypes.windll.user32.SetProcessDPIAware()
    app = Launcher()
    if "--autoplay" in sys.argv:
        def autoplay():
            name = app.name.get().strip()
            if NICK_RE.fullmatch(name) and (load_account()[0] or saved_prefs_name()):
                app.launch()
        app.after(900, autoplay)
    if "--smoke-test" in sys.argv:
        def smoke():
            app.name.set("bad name!")
            app.launch()
            assert not app.busy
            app.name.set(app.name_value)
            app.status.configure(text="Готов к запуску", fg=MUTED)
            app.entry.configure(highlightbackground="#30445f", highlightcolor=ACCENT)
            app.lift()
            app.attributes('-topmost', True)
            app.update()
            from PIL import ImageGrab
            ImageGrab.grab((app.winfo_rootx(), app.winfo_rooty(),
                            app.winfo_rootx() + 960, app.winfo_rooty() + 600)).save(BASE / "launcher-preview.png")
            app.destroy()
        app.after(1200, smoke)
    app.mainloop()
