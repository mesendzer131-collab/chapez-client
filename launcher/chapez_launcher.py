"""Chapez desktop launcher. Build with build_portable.py.

Full-screen winter launcher: nickname editor, built-in deterministic skin
generator (preview + skin.png), profile written to account.json, and game
launch. Layout scales to any screen resolution.
"""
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
import struct
import sys
import threading
import tkinter as tk
import tkinter.font as tkfont
import traceback
import zlib

from PIL import Image, ImageDraw, ImageFilter, ImageTk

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

BG = "#050a15"
TEXT = "#f2f7ff"
MUTED = "#93a9c8"
ACCENT = "#b4f272"
ICE = "#8fe9ff"
MINT = "#9ef0cf"
DANGER = "#ff9aa8"
NICK_RE = re.compile(r"[A-Za-z0-9_]{1,16}")

# Base design canvas; everything is scaled uniformly to the window.
BW, BH = 1280.0, 800.0
CX, CY, CW, CH = 748.0, 116.0, 472.0, 588.0


# ---------------------------------------------------------------------------
# Profile storage
# ---------------------------------------------------------------------------

def game_dir():
    return BASE / "game" if PORTABLE else Path(start_timur_offline.GAME)


def mod_dir():
    return game_dir() / "horizon-mod-data" / "chapez_client"


def account_path():
    return mod_dir() / "account.json"


def skin_path():
    return mod_dir() / "skin.png"


def load_account():
    """Return (name, seed, custom) from account.json, or (None, None, False)."""
    try:
        data = json.loads(account_path().read_text(encoding="utf-8"))
        name = data.get("name")
        skin = data.get("skin")
        if isinstance(name, str) and NICK_RE.fullmatch(name):
            derived = skin_from_name(name)
            if isinstance(skin, int) and not isinstance(skin, bool) and skin & 0xFFFFFFFF:
                seed = skin & 0xFFFFFFFF
                return name, seed, seed != derived
            return name, derived, False
    except (OSError, ValueError, AttributeError, TypeError):
        pass
    return None, None, False


def saved_prefs_name():
    try:
        name = json.loads(PREFS.read_text(encoding="utf-8")).get("name")
        if isinstance(name, str) and NICK_RE.fullmatch(name):
            return name
    except (OSError, ValueError, AttributeError):
        pass
    return None


def write_account(name, seed):
    payload = {}
    try:
        existing = json.loads(account_path().read_text(encoding="utf-8"))
        if isinstance(existing, dict):
            payload.update(existing)
    except (OSError, ValueError):
        pass
    payload["name"] = name
    payload["skin"] = int(seed) & 0xFFFFFFFF
    path = account_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


# ---------------------------------------------------------------------------
# Built-in deterministic skin generator (previously the in-game manager)
# ---------------------------------------------------------------------------

SKINS = [0xF2CDA6, 0xE4B183, 0xC88D61, 0xA06D47, 0x775135]
HAIRS = [0x2B1D14, 0x5A3A22, 0xB07A3A, 0xE6C56A, 0x8A2F2F, 0x3A4A6B]
EYES = [0x3B6FD9, 0x3F9A6B, 0x7A4A2A, 0x35B9CF, 0x8A4FD0]
SHIRTS = [0x51607A, 0x9B3B4A, 0x2F7A63, 0x7A5AA8, 0x3A6E9A]
PANTS = [0x2E3A52, 0x3B3F4A, 0x2F4858, 0x4A3B5C, 0x334A3A]


def skin_from_name(name):
    h = 0x811C9DC5
    for byte in name.encode("utf-8"):
        h ^= byte
        h = (h * 0x01000193) & 0xFFFFFFFF
    return h or 1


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


def scale_rgb(color, k):
    def channel(shift):
        return max(0, min(255, int(round(((color >> shift) & 0xFF) * k))))
    return (channel(16) << 16) | (channel(8) << 8) | channel(0)


def _palette(seed):
    h = hash32(seed ^ 0x51F15EED)

    def nxt():
        nonlocal h
        h = hash32((h + 0x9E3779B9) & 0xFFFFFFFF)
        return h

    skin = SKINS[nxt() % len(SKINS)]
    hair = HAIRS[nxt() % len(HAIRS)]
    eye = EYES[nxt() % len(EYES)]
    shirt = SHIRTS[nxt() % len(SHIRTS)]
    style = nxt()
    pants = PANTS[nxt() % len(PANTS)]
    return skin, hair, eye, shirt, style, pants


def skin_pixels(seed):
    """Deterministic 8x8 face for `seed` (same hash chain as the 64x64 skin)."""
    skin, hair, eye, shirt, style, _ = _palette(seed)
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


def _rgb(hex_color):
    return int(hex_color[1:], 16)


class _Skin:
    def __init__(self):
        self.px = bytearray(64 * 64 * 4)

    def set(self, x, y, color):
        if not (0 <= x < 64 and 0 <= y < 64):
            return
        i = (y * 64 + x) * 4
        self.px[i] = (color >> 16) & 0xFF
        self.px[i + 1] = (color >> 8) & 0xFF
        self.px[i + 2] = color & 0xFF
        self.px[i + 3] = 255

    def rect(self, x, y, w, h, color):
        for yy in range(y, y + h):
            for xx in range(x, x + w):
                self.set(xx, yy, color)

    def face(self, ox, oy, w, h, top, bottom, left, right, front=None, back=None, shade=1.0):
        """Fill a cuboid's six faces in the standard 64x64 unfold layout."""
        def paint(fx, fy, fw, fh, color, k):
            for yy in range(fh):
                for xx in range(fw):
                    c = color(xx, yy, fw, fh) if callable(color) else color
                    self.set(fx + xx, fy + yy, scale_rgb(c, k * shade))

        d = w if w == h else 4
        paint(ox + d, oy, w, d, top, 1.12)
        paint(ox + d + w, oy, w, d, bottom, 0.72)
        paint(ox, oy + d, d, h, right, 1.04)
        paint(ox + d, oy + d, w, h, front if front is not None else top, 1.0)
        paint(ox + d + w, oy + d, d, h, left, 0.84)
        paint(ox + 2 * d + w, oy + d, w, h, back if back is not None else top, 0.9)


def build_skin(seed):
    """Return the 64x64 RGBA bytes of the deterministic skin for `seed`."""
    skin, hair, eye, shirt, style, pants = _palette(seed)
    face_colors = [[_rgb(c) for c in row] for row in skin_pixels(seed)]
    hair_dark = mix_rgb(hair, 0x000000, 0.25)
    hair_hi = mix_rgb(hair, 0xFFFFFF, 0.18)
    shirt_hi = mix_rgb(shirt, 0xFFFFFF, 0.24)
    shirt_lo = mix_rgb(shirt, 0x000000, 0.22)
    shirt_dark = mix_rgb(shirt, 0x000000, 0.38)
    pants_hi = mix_rgb(pants, 0xFFFFFF, 0.18)
    pants_lo = mix_rgb(pants, 0x000000, 0.22)
    skin_shade = mix_rgb(skin, 0x000000, 0.2)
    skin_lo = mix_rgb(skin, 0x000000, 0.32)
    shoes = mix_rgb(hair, 0x16181d, 0.62)
    shoes_hi = mix_rgb(shoes, 0xFFFFFF, 0.16)
    accent = eye
    img = _Skin()

    # ---- Head (base at 0,0) ----
    for y in range(8):
        for x in range(8):
            img.set(8 + x, 8 + y, face_colors[y][x])
    for y in range(8):
        for x in range(8):
            if y >= 6:
                c = mix_rgb(skin_shade, hair, 0.15 if y == 6 else 0.45)
            else:
                c = hair_dark if (x + y) % 3 == 0 else hair
                if y == 0 and x in (2, 3, 4, 5):
                    c = hair_hi
            img.set(24 + x, 8 + y, c)
    for side, ox in (("right", 0), ("left", 16)):
        for y in range(8):
            for x in range(8):
                if y <= 1:
                    c = hair if y == 1 else mix_rgb(hair, hair_hi, 0.4)
                elif y == 2 and x >= 5:
                    c = hair
                elif y == 3 and x >= 6:
                    c = hair_dark
                elif x >= 6 and y <= 5:
                    c = hair_dark
                else:
                    c = skin_shade if (x == 0 and y >= 5) else skin
                if side == "left":
                    c = scale_rgb(c, 0.88)
                img.set(ox + x, 8 + y, c)
    for y in range(8):
        for x in range(8):
            c = hair
            if (x in (2, 3, 4, 5)) and (y in (1, 2, 3)):
                c = hair_hi
            elif (x + y) % 4 == 0:
                c = hair_dark
            img.set(8 + x, y, c)
    for y in range(8):
        for x in range(8):
            img.set(16 + x, y, skin_lo if (x + y) % 2 == 0 else skin_shade)

    # ---- Hat layer (32,0): transparent except a subtle fringe ----
    if style & 1:
        for x in range(1, 7):
            img.set(40 + x, 8, mix_rgb(hair, hair_hi, 0.3))

    # ---- Body (16,16), 8 wide x 12 high x 4 deep ----
    def body_front(x, y, fw, fh):
        if y == 0 and x in (3, 4):
            return skin
        if y == 1 and x in (3, 4):
            return skin_shade
        if y == 0 and x in (2, 5):
            return shirt_hi
        if y == 11:
            return shirt_dark
        if 3 <= y <= 8 and x in (3, 4):
            return accent if (y % 2 == 0) else shirt_hi
        if y in (2, 9) and x in (1, 6):
            return shirt_hi
        if y >= 9 and x in (0, 7):
            return shirt_lo
        return shirt

    def body_back(x, y, fw, fh):
        if y == 0:
            return shirt_hi if x in (2, 3, 4, 5) else shirt_lo
        if y == 11:
            return shirt_dark
        if 3 <= y <= 9 and x in (1, 6):
            return shirt_lo
        if y == 5 and 2 <= x <= 5:
            return shirt_hi
        return shirt

    def body_side(x, y, fw, fh):
        if y == 0:
            return shirt_hi
        if y == 11:
            return shirt_dark
        if 4 <= y <= 7 and x == 1:
            return shirt_lo
        return shirt

    img.face(16, 16, 8, 12, top=shirt_hi, bottom=shirt_dark, left=shirt_lo, right=body_side,
             front=body_front, back=body_back)

    # ---- Arms: 4 wide x 12 high x 4 deep ----
    def arm_front(x, y, fw, fh):
        if y <= 3:
            return shirt_hi if y == 0 else shirt
        if y == 4:
            return shirt_lo
        if y == 11:
            return skin_shade
        if x == 0 and y >= 7:
            return skin_shade
        return skin

    def arm_back(x, y, fw, fh):
        if y <= 3:
            return shirt
        if y == 4:
            return shirt_lo
        return skin_shade if y >= 9 else skin

    def arm_side(x, y, fw, fh):
        if y <= 3:
            return shirt_lo if y == 3 else shirt
        if y == 4:
            return shirt_dark
        return skin_shade

    for ox, oy, mirrored in ((40, 16, False), (32, 48, True)):
        def arm_front_fn(x, y, fw, fh, m=mirrored):
            return arm_front(fw - 1 - x if m else x, y, fw, fh)
        img.face(ox, oy, 4, 12, top=shirt_hi, bottom=skin_shade,
                 left=shirt_lo, right=arm_side, front=arm_front_fn, back=arm_back)

    # ---- Legs: 4 wide x 12 high x 4 deep ----
    def leg_front(x, y, fw, fh):
        if y >= 9:
            return shoes_hi if y == 9 else shoes
        if y == 0:
            return pants_hi
        if x == 0:
            return pants_lo
        if y == 8:
            return pants_lo
        return pants

    def leg_back(x, y, fw, fh):
        if y >= 9:
            return shoes
        if y == 0:
            return pants_hi
        if x in (1, 2) and y in (8,):
            return pants_lo
        return pants

    def leg_side(x, y, fw, fh):
        if y >= 9:
            return shoes_hi if y == 9 else shoes
        return pants_lo if x == 3 else pants

    for ox, oy, mirrored in ((0, 16, False), (16, 48, True)):
        def leg_front_fn(x, y, fw, fh, m=mirrored):
            return leg_front(fw - 1 - x if m else x, y, fw, fh)
        img.face(ox, oy, 4, 12, top=pants_hi, bottom=shoes,
                 left=pants_lo, right=leg_side, front=leg_front_fn, back=leg_back)
    return bytes(img.px)


def _png_chunk(kind, data):
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    )


def encode_png(width, height, rgba):
    """Encode raw RGBA bytes as a non-interlaced 8-bit RGBA PNG."""
    stride = width * 4
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        raw.extend(rgba[y * stride:(y + 1) * stride])
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + _png_chunk(b"IHDR", header)
        + _png_chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + _png_chunk(b"IEND", b"")
    )


def write_skin_png(path, seed):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(encode_png(64, 64, build_skin(int(seed) & 0xFFFFFFFF)))
    return path


# ---------------------------------------------------------------------------
# Small drawing helpers
# ---------------------------------------------------------------------------

def _hex_rgb(color):
    return int(color[1:3], 16), int(color[3:5], 16), int(color[5:7], 16)


def _rgb_hex(r, g, b):
    return "#%02x%02x%02x" % (max(0, min(255, r)), max(0, min(255, g)), max(0, min(255, b)))


def _ramp(stops, t):
    t = max(0.0, min(1.0, t))
    for i in range(len(stops) - 1):
        t0, c0 = stops[i]
        t1, c1 = stops[i + 1]
        if t <= t1 or i == len(stops) - 2:
            f = 0.0 if t1 <= t0 else (t - t0) / (t1 - t0)
            f = max(0.0, min(1.0, f))
            r0, g0, b0 = _hex_rgb(c0)
            r1, g1, b1 = _hex_rgb(c1)
            return _rgb_hex(round(r0 + (r1 - r0) * f), round(g0 + (g1 - g0) * f), round(b0 + (b1 - b0) * f))
    return stops[-1][1]


def _ramp_tuple(stops, t):
    t = max(0.0, min(1.0, t))
    for i in range(len(stops) - 1):
        t0, c0 = stops[i]
        t1, c1 = stops[i + 1]
        if t <= t1 or i == len(stops) - 2:
            f = 0.0 if t1 <= t0 else (t - t0) / (t1 - t0)
            f = max(0.0, min(1.0, f))
            r0, g0, b0 = _hex_rgb(c0)
            r1, g1, b1 = _hex_rgb(c1)
            return (round(r0 + (r1 - r0) * f), round(g0 + (g1 - g0) * f), round(b0 + (b1 - b0) * f))
    return _hex_rgb(stops[-1][1])


def rounded(canvas, x1, y1, x2, y2, r, **options):
    if x2 < x1:
        x1, x2 = x2, x1
    if y2 < y1:
        y1, y2 = y2, y1
    r = max(0.0, min(r, (x2 - x1) / 2.0, (y2 - y1) / 2.0))
    if r <= 0.5:
        return canvas.create_rectangle(x1, y1, x2, y2, **options)
    pts = []
    steps = 8
    for cx, cy, start in ((x2 - r, y1 + r, -90), (x2 - r, y2 - r, 0),
                          (x1 + r, y2 - r, 90), (x1 + r, y1 + r, 180)):
        for i in range(steps + 1):
            ang = math.radians(start + 90.0 * i / steps)
            pts.extend((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    return canvas.create_polygon(pts, **options)


def flat(points):
    out = []
    for x, y in points:
        out.extend((x, y))
    return out


def _paint_pine(d, x, base_y, th, k):
    """Stylised snowy pine tree on a PIL drawing surface (screen pixels * k)."""
    trunk_w = max(2.0, th * 0.055)
    d.rectangle([(x - trunk_w / 2) * k, (base_y - th * 0.2) * k,
                 (x + trunk_w / 2) * k, (base_y + th * 0.015) * k], fill="#132a33")
    for i in range(4):
        bottom = base_y - th * (0.10 + i * 0.165)
        top = bottom - th * 0.40
        half = th * (0.27 - i * 0.052)
        d.polygon([(x * k, top * k), ((x - half) * k, bottom * k), ((x + half) * k, bottom * k)],
                  fill="#12454a" if i % 2 == 0 else "#0f3b40")
        drop = bottom - top
        snow = [
            (x, top),
            (x - half * 0.44, top + drop * 0.50),
            (x - half * 0.20, top + drop * 0.40),
            (x - half * 0.04, top + drop * 0.56),
            (x + half * 0.16, top + drop * 0.42),
            (x + half * 0.36, top + drop * 0.50),
            (x + half * 0.12, top + drop * 0.30),
        ]
        d.polygon([(px * k, py * k) for px, py in snow], fill="#e4f1fc")


def _paint_ridge(d, peaks, base_y, color, snow_color, W, H, k):
    """Layered mountain range with snow caps on a PIL drawing surface."""
    pts = [(0.0, base_y), (0.0, base_y - peaks[0][1] * H * 0.45)]
    for i, (xf, hf) in enumerate(peaks):
        px, py = xf * W, base_y - hf * H
        pts.append((px, py))
        if i < len(peaks) - 1:
            nxf, nhf = peaks[i + 1]
            pts.append(((px + nxf * W) / 2.0, base_y - min(hf, nhf) * H * 0.42))
    pts += [(W, pts[-1][1]), (W, H), (0.0, H)]
    d.polygon([(x * k, y * k) for x, y in pts], fill=color)
    for i, (xf, hf) in enumerate(peaks):
        px, py = xf * W, base_y - hf * H
        h = hf * H
        left_x = peaks[i - 1][0] * W if i > 0 else px - 0.085 * W
        right_x = peaks[i + 1][0] * W if i + 1 < len(peaks) else px + 0.085 * W
        lx = px - min(px - left_x, 0.085 * W) * 0.56
        rx = px + min(right_x - px, 0.085 * W) * 0.56
        drop = h * 0.46
        cap = [
            (px, py), (lx, py + drop),
            (lx + (px - lx) * 0.34, py + drop * 0.74),
            (lx + (px - lx) * 0.60, py + drop * 0.92),
            (lx + (px - lx) * 0.84, py + drop * 0.62),
            (px, py + drop * 0.86),
            (px + (rx - px) * 0.18, py + drop * 0.68),
            (px + (rx - px) * 0.42, py + drop * 0.93),
            (px + (rx - px) * 0.68, py + drop * 0.72),
            (rx, py + drop),
        ]
        d.polygon([(x * k, y * k) for x, y in cap], fill=snow_color)


class Launcher(tk.Tk):
    def __init__(self):
        super().__init__()
        self.tk.call("tk", "scaling", 96 / 72)
        self.title("Chapez • Launcher")
        self.configure(bg=BG)
        self.minsize(900, 560)
        self.resizable(True, True)
        try:
            self.update_idletasks()
            self.state("zoomed")
        except tk.TclError:
            self.geometry(f"{self.winfo_screenwidth()}x{self.winfo_screenheight()}+0+0")

        self.messages = queue.Queue()
        self.busy = False
        self.tick = 0
        self.W, self.H = 1280, 800
        self.s, self.ox, self.oy = 1.0, 0.0, 0.0
        self.hover = None
        self.entry_focus = False
        self.ready = False
        self._layout_job = None
        self.snow = []
        self._snow_ids = set()
        self._ids = {}
        self._bg_item = None
        self._bg_photo = None
        self.status_text = "Готов к запуску"
        self.status_color = MUTED

        icon = getattr(sys, "_MEIPASS", str(BASE))
        try:
            self.iconbitmap(str(Path(icon) / "chapez.ico"))
        except tk.TclError:
            pass

        acc_name, acc_seed, acc_custom = load_account()
        prefs_name = saved_prefs_name()
        if acc_name:
            self.name_value = acc_name
            self.skin_seed = acc_seed
            self.skin_custom = acc_custom
        elif prefs_name:
            self.name_value = prefs_name
            self.skin_seed = skin_from_name(prefs_name)
            self.skin_custom = False
        else:
            self.name_value = "player"
            self.skin_seed = skin_from_name("player")
            self.skin_custom = False
        self.saved_snapshot = (self.name_value, self.skin_seed)
        self.name_var = tk.StringVar(value=self.name_value)

        self.canvas = tk.Canvas(self, bg=BG, highlightthickness=0, bd=0)
        self.canvas.pack(fill="both", expand=True)

        self.skin_canvas = tk.Canvas(self, bg="#0a1525", highlightthickness=0, bd=0)
        self.skin_canvas.place(x=0, y=0, width=10, height=10)
        self.entry = tk.Entry(self, textvariable=self.name_var, font=("Segoe UI", -22, "bold"),
                              bg="#0a1424", fg=TEXT, insertbackground=ACCENT, relief="flat", bd=0,
                              highlightthickness=0, disabledbackground="#0a1424",
                              disabledforeground=MUTED, selectbackground="#2c5c4b",
                              selectforeground="#ffffff", takefocus=True)
        self.entry.place(x=0, y=0, width=10, height=10)

        self.name_var.trace_add("write", self._on_name_change)
        self.entry.bind("<FocusIn>", lambda _e: self._entry_focus(True))
        self.entry.bind("<FocusOut>", lambda _e: self._entry_focus(False))
        self.entry.bind("<Return>", lambda _e: (self.launch(), "break")[1])
        self.bind("<Return>", lambda _e: self.launch())
        self.protocol("WM_DELETE_WINDOW", self.close)

        for tag, start, end, leave in (
            ("btn_play", lambda: self.launch(), lambda: self.set_hover("play"), lambda: self.set_hover(None)),
            ("btn_skin", lambda: self.new_skin(), lambda: self.set_hover("skin"), lambda: self.set_hover(None)),
            ("btn_reset", lambda: self.reset_skin(), lambda: self.set_hover("reset"), lambda: self.set_hover(None)),
            ("folder", lambda: self.open_folder(), lambda: self.set_hover("folder"), lambda: self.set_hover(None)),
        ):
            self.canvas.tag_bind(tag, "<Button-1>", lambda _e, fn=start: fn())
            self.canvas.tag_bind(tag, "<Enter>", lambda _e, fn=end: fn())
            self.canvas.tag_bind(tag, "<Leave>", lambda _e, fn=leave: fn())

        self.canvas.bind("<Configure>", self._on_configure)
        self.ready = True
        self.after(20, self._apply_layout)
        self.after(60, self._focus_entry)
        self.after(40, self.animate_snow)
        self.after(100, self.drain)

    # ---- coordinates ----

    def X(self, x):
        return self.ox + x * self.s

    def Y(self, y):
        return self.oy + y * self.s

    def S(self, v):
        return v * self.s

    def font(self, size, weight="normal", family="Segoe UI"):
        px = max(7, int(round(size * self.s)))
        return (family, -px, weight)

    def _text(self, x, y, text, size=12, weight="normal", fill=TEXT, anchor="nw",
              width=None, family="Segoe UI", tags=()):
        kw = {"anchor": anchor, "fill": fill, "font": self.font(size, weight, family),
              "tags": ("ui",) + tuple(tags)}
        if width is not None:
            kw["width"] = self.S(width)
        return self.canvas.create_text(self.X(x), self.Y(y), text=text, **kw)

    # ---- state ----

    def set_status(self, text, color):
        self.status_text = text
        self.status_color = color
        self._refresh_controls()

    def _name_valid(self):
        return bool(NICK_RE.fullmatch(self.name_var.get()))

    def _focus_entry(self):
        try:
            if not self.busy:
                self.entry.focus_set()
                self.entry.icursor("end")
        except tk.TclError:
            pass

    def set_hover(self, name):
        if name in ("play", "skin", "reset") and self.busy:
            return
        if self.hover == name:
            return
        self.hover = name
        try:
            self.canvas.configure(cursor="hand2" if name else "")
        except tk.TclError:
            pass
        self._refresh_controls()

    def _on_configure(self, _event=None):
        if self._layout_job is not None:
            try:
                self.after_cancel(self._layout_job)
            except tk.TclError:
                pass
        self._layout_job = self.after(30, self._apply_layout)

    def _apply_layout(self):
        self._layout_job = None
        w = self.canvas.winfo_width()
        h = self.canvas.winfo_height()
        if w < 200 or h < 150:
            return
        self.W, self.H = int(w), int(h)
        self.s = min(self.W / BW, self.H / BH)
        self.ox = (self.W - BW * self.s) / 2.0
        self.oy = (self.H - BH * self.s) / 2.0
        self._build_scene()
        self._layout_widgets()
        self._render_skin()
        self._ensure_snow()
        self.canvas.tag_raise("snow", self._bg_item)
        self._refresh_controls()

    def _layout_widgets(self):
        self.entry.configure(font=("Segoe UI", -max(10, int(round(21 * self.s))), "bold"))
        self.entry.place(x=round(self.X(CX + 46)), y=round(self.Y(CY + 141)),
                         width=round(self.S(382)), height=round(self.S(38)))
        self.skin_canvas.place(x=round(self.X(CX + 34)), y=round(self.Y(CY + 234)),
                               width=round(self.S(148)), height=round(self.S(218)))
        self.entry.lift()

    # ---- background artwork (PIL) and scene assembly ----

    def _render_background(self):
        """Render the static winter scene and all panels into one RGB image."""
        W, H, s, ox, oy = self.W, self.H, self.s, self.ox, self.oy
        horizon = H * 0.71

        # 1. Sky and snow-ground vertical gradients.
        strip = Image.new("RGB", (1, H))
        sp = strip.load()
        sky = [(0.0, "#040812"), (0.40, "#081830"), (0.76, "#143356"), (1.0, "#39628b")]
        ground = [(0.0, "#bfd8ef"), (0.30, "#d9e9f8"), (0.65, "#eef6fd"), (1.0, "#ffffff")]
        hz = max(1, min(H - 1, int(round(horizon))))
        for y in range(H):
            if y < hz:
                sp[0, y] = _ramp_tuple(sky, y / hz)
            else:
                sp[0, y] = _ramp_tuple(ground, (y - hz) / max(1, H - hz))
        base = strip.resize((W, H), Image.Resampling.BILINEAR)
        d = ImageDraw.Draw(base)

        # 2. Stars.
        rng = random.Random(104729)
        base_scale = max(0.8, H / 900.0)
        for i in range(140):
            x = rng.uniform(0, W)
            y = rng.uniform(0, horizon * 0.82)
            r = rng.choice([0.6, 0.8, 1.0, 1.2, 1.6, 2.0]) * base_scale
            col = rng.choice([(255, 255, 255), (219, 233, 255), (184, 212, 246),
                              (143, 179, 220), (230, 240, 255)])
            if i % 11 == 0:
                hr = r * 5.2
                d.line([(x - hr, y), (x + hr, y)], fill=(175, 202, 236), width=1)
                d.line([(x, y - hr), (x, y + hr)], fill=(175, 202, 236), width=1)
                d.ellipse([x - r * 1.8, y - r * 1.8, x + r * 1.8, y + r * 1.8], fill=(158, 194, 238))
            d.ellipse([x - r, y - r, x + r, y + r], fill=col)

        # 3. Aurora ribbons with a soft glow and a crisp bright core.
        def aurora_layer(bands, steps=44):
            layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
            ld = ImageDraw.Draw(layer)
            for start, width, cy, amp, band, phase, rgb, alpha in bands:
                top, bot = [], []
                for i in range(steps + 1):
                    fx = start + width * i / steps
                    x = fx * W
                    wave = (math.sin(i * 0.36 + phase) * H * amp
                            + math.sin(i * 0.13 + phase * 1.7) * H * amp * 0.7)
                    yc = cy * H + wave
                    thick = H * band * (0.72 + 0.28 * math.sin(i * 0.27 + phase * 0.8))
                    top.append((x, yc))
                    bot.append((x, yc + thick))
                ld.polygon(top + bot[::-1], fill=(rgb[0], rgb[1], rgb[2], alpha))
            return layer

        soft_bands = [
            (0.00, 0.46, 0.20, 0.075, 0.060, 0.6, (70, 180, 255), 68),
            (0.24, 0.48, 0.26, 0.085, 0.070, 2.4, (80, 240, 190), 72),
            (0.50, 0.44, 0.19, 0.070, 0.055, 4.3, (120, 245, 205), 62),
            (0.68, 0.34, 0.16, 0.060, 0.050, 3.2, (165, 150, 255), 46),
        ]
        soft = aurora_layer(soft_bands).filter(ImageFilter.GaussianBlur(max(3, round(H * 0.018))))
        base = Image.alpha_composite(base.convert("RGBA"), soft).convert("RGB")
        crisp_bands = [
            (0.20, 0.26, 0.235, 0.050, 0.028, 2.2, (170, 255, 225), 84),
            (0.55, 0.24, 0.185, 0.040, 0.024, 4.1, (190, 255, 235), 76),
            (0.08, 0.18, 0.175, 0.040, 0.020, 0.7, (140, 210, 255), 62),
        ]
        crisp = aurora_layer(crisp_bands, 56).filter(ImageFilter.GaussianBlur(max(1, round(H * 0.0035))))
        base = Image.alpha_composite(base.convert("RGBA"), crisp).convert("RGB")

        # 4. Soft horizon ice-glow.
        glow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        gd = ImageDraw.Draw(glow)
        gd.ellipse([-W * 0.1, H * 0.52, W * 1.1, H * 0.88], fill=(150, 200, 250, 44))
        glow = glow.filter(ImageFilter.GaussianBlur(max(4, round(H * 0.03))))
        base = Image.alpha_composite(base.convert("RGBA"), glow).convert("RGB")

        # 5. Moon halo.
        mx, my = W * 0.845, H * 0.155
        R = max(16.0, H * 0.045)
        halo = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        hd = ImageDraw.Draw(halo)
        hd.ellipse([mx - R * 4.4, my - R * 4.4, mx + R * 4.4, my + R * 4.4], fill=(120, 170, 230, 62))
        hd.ellipse([mx - R * 2.4, my - R * 2.4, mx + R * 2.4, my + R * 2.4], fill=(180, 215, 250, 88))
        halo = halo.filter(ImageFilter.GaussianBlur(max(3, round(R * 0.55))))
        base = Image.alpha_composite(base.convert("RGBA"), halo).convert("RGB")

        # 6. Soft drop shadow under the glass profile card.
        shadow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        sd = ImageDraw.Draw(shadow)
        sd.rounded_rectangle([(ox + (CX + 6) * s), (oy + (CY + 14) * s),
                              (ox + (CX + CW + 6) * s), (oy + (CY + CH + 14) * s)],
                             radius=28 * s, fill=(2, 6, 14, 180))
        shadow = shadow.filter(ImageFilter.GaussianBlur(max(2, round(16 * s))))
        base = Image.alpha_composite(base.convert("RGBA"), shadow).convert("RGB")

        # 7. Supersampled crisp layer: mountains, pines, moon, all rounded panels.
        SS = 2
        ov = Image.new("RGBA", (W * SS, H * SS), (0, 0, 0, 0))
        od = ImageDraw.Draw(ov)

        def o_rect(x1, y1, x2, y2, r, fill=None, outline=None, width=1.0):
            od.rounded_rectangle(
                [(ox + x1 * s) * SS, (oy + y1 * s) * SS, (ox + x2 * s) * SS, (oy + y2 * s) * SS],
                radius=max(0.0, r * s * SS), fill=fill, outline=outline,
                width=max(1, int(round(width * s * SS))) if outline else 0)

        def o_ellipse(x1, y1, x2, y2, fill=None):
            od.ellipse([(ox + x1 * s) * SS, (oy + y1 * s) * SS, (ox + x2 * s) * SS, (oy + y2 * s) * SS], fill=fill)

        def o_line(x1, y1, x2, y2, fill, width=1.0):
            od.line([(ox + x1 * s) * SS, (oy + y1 * s) * SS, (ox + x2 * s) * SS, (oy + y2 * s) * SS],
                    fill=fill, width=max(1, int(round(width * s * SS))))

        # Distant + near mountain ridges.
        far = [(0.03, 0.10), (0.10, 0.17), (0.18, 0.11), (0.27, 0.20), (0.37, 0.13),
               (0.47, 0.19), (0.57, 0.12), (0.67, 0.18), (0.77, 0.10), (0.86, 0.17), (0.95, 0.12)]
        _paint_ridge(od, far, horizon + H * 0.015, "#2b4f77", "#dbe9f9", W, H, SS)
        near = [(0.0, 0.07), (0.12, 0.12), (0.24, 0.08), (0.40, 0.10), (0.58, 0.07),
                (0.72, 0.12), (0.88, 0.09), (1.0, 0.11)]
        _paint_ridge(od, near, horizon + H * 0.06, "#17304e", "#c9def2", W, H, SS)

        # Snow hills.
        hills = [
            (-0.18, horizon + H * 0.015, 0.78, horizon + H * 0.20, "#d3e5f7"),
            (0.40, horizon + H * 0.035, 1.22, horizon + H * 0.22, "#e2eefb"),
            (-0.12, horizon + H * 0.12, 0.60, H + H * 0.12, "#f1f8ff"),
            (0.50, horizon + H * 0.13, 1.15, H + H * 0.16, "#f8fcff"),
        ]
        for x1, y1, x2, y2, color in hills:
            od.ellipse([x1 * W * SS, y1 * SS, x2 * W * SS, y2 * SS], fill=color)

        # Pine forest along the horizon.
        prng = random.Random(4242)
        xs = [0.02, 0.065, 0.11, 0.16, 0.22, 0.29, 0.36, 0.43, 0.50,
              0.57, 0.64, 0.71, 0.78, 0.84, 0.90, 0.95, 0.99]
        for i, xf in enumerate(xs):
            x = xf * W + prng.uniform(-0.012, 0.012) * W
            th = H * prng.uniform(0.085, 0.160) * (1.28 if i % 3 == 0 else 1.0)
            base_y = horizon + prng.uniform(0.065, 0.135) * H
            _paint_pine(od, x, base_y, th, SS)

        # Foreground snow drifts.
        od.ellipse([-0.25 * W * SS, H * 0.89 * SS, 0.62 * W * SS, H * 1.30 * SS], fill="#f4f9ff")
        od.ellipse([0.48 * W * SS, H * 0.90 * SS, 1.30 * W * SS, H * 1.32 * SS], fill="#fbfdff")

        # Moon disc and craters.
        od.ellipse([(mx - R) * SS, (my - R) * SS, (mx + R) * SS, (my + R) * SS], fill="#f8fbff")
        od.ellipse([(mx - R * 0.55) * SS, (my - R * 0.55) * SS, (mx + R * 0.28) * SS, (my - R * 0.12) * SS],
                   fill="#dce9f8")
        od.ellipse([(mx + R * 0.25) * SS, (my + R * 0.12) * SS, (mx + R * 0.60) * SS, (my + R * 0.47) * SS],
                   fill="#dce9f8")
        od.ellipse([(mx - R * 0.55) * SS, (my + R * 0.25) * SS, (mx - R * 0.32) * SS, (my + R * 0.48) * SS],
                   fill="#e3eefb")

        # ---- Top bar shapes ----
        o_rect(60, 24, 104, 68, 13, fill=ACCENT)
        o_rect(1004, 29, 1220, 63, 17, fill="#0b1a2f", outline="#274463")
        o_ellipse(1024, 42, 1031, 49, fill=ACCENT)
        o_line(60, 86, 1220, 86, "#223a58")

        # ---- Hero shapes ----
        o_rect(60, 156, 352, 194, 19, fill="#10292b", outline="#2d5c57")
        o_ellipse(80, 172, 87, 179, fill=ACCENT)
        for i in range(3):
            x = 60 + i * 212
            y = 516
            o_rect(x, y, x + 196, y + 100, 16, fill="#0c1a2d", outline="#294463")
            o_ellipse(x + 174, y + 18, x + 180, y + 24, fill=MINT)

        # ---- Footer bar ----
        o_rect(48, 734, 1232, 788, 16, fill="#081326", outline="#20395a")

        # ---- Profile glass card ----
        o_rect(CX - 2, CY - 2, CX + CW + 2, CY + CH + 2, 27, fill="#274866")
        o_rect(CX, CY, CX + CW, CY + CH, 25, fill="#0f1d31", outline="#365a80", width=1.0)
        o_rect(CX + 18, CY + 14, CX + CW - 18, CY + 74, 17, fill="#132941")
        o_rect(CX + 34, CY + 1, CX + 148, CY + 5, 2, fill=ACCENT)
        o_ellipse(CX + 30, CY + 29, CX + 37, CY + 36, fill=ACCENT)
        o_line(CX + 30, CY + 212, CX + 442, CY + 212, "#22385a")
        o_rect(CX + 28, CY + 130, CX + 444, CY + 190, 15, fill="#0a1424", outline="#2f4c70", width=1.0)
        o_rect(CX + 28, CY + 228, CX + 188, CY + 458, 17, fill="#0a1525", outline="#2b4568")

        ov1 = ov.resize((W, H), Image.Resampling.LANCZOS)
        base = Image.alpha_composite(base.convert("RGBA"), ov1).convert("RGB")
        return base

    def _build_scene(self):
        img = self._render_background()
        self._bg_photo = ImageTk.PhotoImage(img)
        c = self.canvas
        if self._bg_item is None:
            self._bg_item = c.create_image(0, 0, anchor="nw", image=self._bg_photo, tags=("bg",))
        else:
            c.itemconfigure(self._bg_item, image=self._bg_photo)
            c.coords(self._bg_item, 0, 0)
        for item in c.find_withtag("ui"):
            c.delete(item)
        self._ids = {}
        self._draw_ui()

    # ---- foreground UI ----

    def _draw_ui(self):
        c = self.canvas
        # ---- Top bar texts ----
        c.create_text(self.X(82), self.Y(46), text="C", fill="#13220d", font=self.font(24, "bold"), tags=("ui",))
        self._text(118, 37, "CHAPEZ", 20, "bold", TEXT, "w")
        self._text(119, 60, "AURORA CLIENT", 8.5, "bold", ICE, "w")
        self._text(1040, 46, "HORIZON 26.3  ·  v1.0.10", 9.5, "normal", "#c4d6ee", "w")

        # ---- Hero copy ----
        self._text(96, 175, "ТВОЁ НОВОЕ ПРИКЛЮЧЕНИЕ", 9.5, "bold", MINT, "w")
        self._text(58, 214, "Твой мир.", 58, "bold", "#f6faff")
        line2_x = 58
        self._text(line2_x, 286, "Твой", 58, "bold", "#f6faff")
        measure = tkfont.Font(family="Segoe UI", size=-int(round(58 * self.s)), weight="bold")
        w_tvoy = measure.measure("Твой ")
        self._text(line2_x + (w_tvoy / self.s), 286, "Chapez.", 58, "bold", ACCENT)
        self._text(62, 386, "Зимняя сказка, алмазы под ногами и новые возможности.\nНажми «Играть» — и отправляйся в мир.",
                   14.5, "normal", "#b9cbe4")

        cards = [
            ("X-Ray", "Клавиша J · алмазы и незерит"),
            ("Меню модулей", "Left Alt · визуал и читы"),
            ("Выход из игры", "Возвращает в лаунчер"),
        ]
        for i, (title, sub) in enumerate(cards):
            x = 60 + i * 212
            y = 516
            self._text(x + 18, y + 20, title, 14, "bold", TEXT)
            self._text(x + 18, y + 44, sub, 10.5, "normal", MUTED, width=160)

        # ---- Footer bar texts ----
        self._text(70, 761, "CHAPEZ  /  HORIZON  ·  v1.0.10", 9.5, "normal", "#8ea6c6", "w")
        self._text(1210, 761, "Папка игры  ↗", 11, "bold", ACCENT, "e", tags=("folder",))

        # ---- Profile card texts ----
        self._text(CX + 44, CY + 32, "ПРОФИЛЬ ИГРОКА", 9.5, "bold", "#9db5d4", "w")
        self._text(CX + CW - 30, CY + 32, "HORIZON 26.3", 9, "bold", "#6f8eb3", "e")
        self._text(CX + 30, CY + 52, "Готов к игре?", 28, "bold", TEXT)

        self._text(CX + 30, CY + 101, "НИКНЕЙМ", 9.5, "bold", MUTED)
        self._ids["hint"] = self._text(CX + 442, CY + 101, "", 9, "normal", MUTED, "ne")
        self._ids["entry_ring"] = rounded(c, self.X(CX + 28), self.Y(CY + 130), self.X(CX + 444), self.Y(CY + 190),
                                          self.S(15), fill="", outline=ACCENT,
                                          width=max(2, int(round(self.S(2.5)))), tags=("ui",))

        self._text(CX + 208, CY + 234, "ТВОЙ СКИН", 9.5, "bold", MUTED)
        self._ids["skin_label"] = self._text(CX + 208, CY + 254, "", 20, "bold", TEXT)
        self._ids["skin_meta"] = self._text(CX + 208, CY + 286, "", 10.5, "normal", MUTED, width=236)
        self._button("skin", CX + 208, CY + 350, CX + 444, CY + 400, 16, "Другой скин", 12.5)
        self._button("reset", CX + 208, CY + 410, CX + 444, CY + 460, 16, "По нику", 12.5)
        self._ids["skin_seed"] = self._text(CX + 208, CY + 474, "", 9.5, "normal", "#647c9c", family="Consolas")

        self._button("play", CX + 28, CY + 496, CX + 444, CY + 558, 18, "ИГРАТЬ   →", 18)
        self._ids["status"] = self._text(CX + 30, CY + 568, "", 10.5, "normal", MUTED, width=412)

    def _button(self, key, x1, y1, x2, y2, radius, text, size):
        shape = rounded(self.canvas, self.X(x1), self.Y(y1), self.X(x2), self.Y(y2), self.S(radius),
                        fill="#000000", outline="", width=1, tags=("ui", "btn_" + key))
        label = self.canvas.create_text(self.X((x1 + x2) / 2.0), self.Y((y1 + y2) / 2.0), text=text,
                                        fill="#000000", font=self.font(size, "bold"),
                                        tags=("ui", "btn_" + key))
        self._ids["btn_" + key] = (shape, label)

    # ---- controls state ----

    def _refresh_controls(self):
        if not self.ready or not self._ids:
            return
        c = self.canvas
        name = self.name_var.get()
        valid = bool(NICK_RE.fullmatch(name))
        busy = self.busy

        if "entry_ring" in self._ids:
            ring = self._ids["entry_ring"]
            if not valid:
                c.itemconfigure(ring, state="normal", outline="#e0606f", width=max(2, int(round(self.S(2.5)))))
            elif self.entry_focus and not busy:
                c.itemconfigure(ring, state="normal", outline=ACCENT, width=max(2, int(round(self.S(2.5)))))
            else:
                c.itemconfigure(ring, state="hidden")

        if "hint" in self._ids:
            if not valid:
                hint, hcolor = "1–16: латиница, цифры, _", DANGER
            else:
                hint, hcolor = f"латиница, цифры, _ · {len(name)}/16", "#7f97b8"
            c.itemconfigure(self._ids["hint"], text=hint, fill=hcolor)

        if "skin_label" in self._ids:
            if self.skin_custom:
                label = "Свой скин"
                meta = "Случайный образ из генератора лаунчера. Нажми «Другой скин», чтобы сменить его."
            else:
                label = "Скин по нику"
                meta = "Подбирается автоматически по нику. Нажми «Другой скин», чтобы выбрать случайный образ."
            c.itemconfigure(self._ids["skin_label"], text=label)
            c.itemconfigure(self._ids["skin_meta"], text=meta)
            c.itemconfigure(self._ids["skin_seed"], text=f"seed  0x{self.skin_seed & 0xFFFFFFFF:08X}")

        if "status" in self._ids:
            c.itemconfigure(self._ids["status"], text=self.status_text, fill=self.status_color)

        if "btn_play" in self._ids:
            shape, label = self._ids["btn_play"]
            if busy:
                fill, fg = "#567a44", "#1f2c17"
            elif self.hover == "play":
                fill, fg = "#cbff96", "#13220c"
            else:
                fill, fg = ACCENT, "#13220c"
            c.itemconfigure(shape, fill=fill)
            c.itemconfigure(label, fill=fg, text="ЗАПУСК…" if busy else "ИГРАТЬ   →")
        if "btn_skin" in self._ids:
            shape, label = self._ids["btn_skin"]
            if busy:
                fill, fg = "#12241f", "#5b7d70"
            elif self.hover == "skin":
                fill, fg = "#245248", "#e8fff4"
            else:
                fill, fg = "#183a33", "#c9ffe6"
            c.itemconfigure(shape, fill=fill)
            c.itemconfigure(label, fill=fg, text="Другой скин")
        if "btn_reset" in self._ids:
            shape, label = self._ids["btn_reset"]
            if busy:
                fill, fg = "#11203a", "#566a86"
            elif self.hover == "reset":
                fill, fg = "#1d3457", "#eef5ff"
            else:
                fill, fg = "#162945", "#dbe8fa"
            c.itemconfigure(shape, fill=fill)
            c.itemconfigure(label, fill=fg, text="По нику")
        for item in c.find_withtag("folder"):
            c.itemconfigure(item, fill="#d7ffad" if self.hover == "folder" else ACCENT)

    # ---- skin preview ----

    def _render_skin(self):
        c = self.skin_canvas
        c.delete("all")
        w = max(40, int(round(self.S(148))))
        h = max(60, int(round(self.S(218))))
        rng = random.Random(77)
        for _ in range(10):
            sx = rng.uniform(6, w - 6)
            sy = rng.uniform(6, h * 0.55)
            rr = max(1.0, self.S(1.0))
            c.create_oval(sx - rr, sy - rr, sx + rr, sy + rr, fill="#2a4a70", outline="")
        cell = max(1, int(min(w / 18.0, h / 35.0)))
        char_w, char_h = 14 * cell, 32 * cell
        left = (w - char_w) // 2
        top = (h - char_h) // 2
        c.create_oval(left + cell * 0.4, top + char_h - cell * 1.1,
                      left + char_w - cell * 0.4, top + char_h + cell * 1.0,
                      fill="#152a44", outline="")

        seed = self.skin_seed & 0xFFFFFFFF
        face = [[_rgb(v) for v in row] for row in skin_pixels(seed)]
        skin, hair, eye, shirt, _style, pants = _palette(seed)
        shirt_hi = mix_rgb(shirt, 0xFFFFFF, 0.30)
        shirt_lo = mix_rgb(shirt, 0x000000, 0.22)
        shirt_dark = mix_rgb(shirt, 0x000000, 0.40)
        pants_hi = mix_rgb(pants, 0xFFFFFF, 0.20)
        pants_lo = mix_rgb(pants, 0x000000, 0.28)
        skin_shade = mix_rgb(skin, 0x000000, 0.20)
        shoes = mix_rgb(hair, 0x16181d, 0.62)
        shoes_hi = mix_rgb(shoes, 0xFFFFFF, 0.18)

        def dot(cx, cy, color):
            x0 = left + cx * cell
            y0 = top + cy * cell
            c.create_rectangle(x0, y0, x0 + cell, y0 + cell, fill="#%06x" % color, outline="")

        # Head: deterministic 8x8 face.
        for y in range(8):
            for x in range(8):
                dot(3 + x, y, face[y][x])
        # Torso.
        for y in range(12):
            for x in range(8):
                if y == 0 and x in (3, 4):
                    col = skin
                elif y == 0 and x in (2, 5):
                    col = shirt_hi
                elif y == 11:
                    col = shirt_dark
                elif 3 <= y <= 8 and x in (3, 4):
                    col = eye if y % 2 == 0 else shirt_hi
                elif y in (2, 9) and x in (1, 6):
                    col = shirt_hi
                elif y >= 9 and x in (0, 7):
                    col = shirt_lo
                else:
                    col = shirt
                dot(3 + x, 8 + y, col)
        # Arms.
        for y in range(12):
            for o in range(3):
                if y == 0 and o == 2:
                    continue
                if y <= 3:
                    col = shirt_hi if y == 0 else shirt
                elif y == 4:
                    col = shirt_lo
                else:
                    col = skin_shade if (y == 11 or o == 2) else skin
                dot(2 - o, 8 + y, col)
                dot(11 + o, 8 + y, col)
        # Legs.
        for y in range(12):
            for lx in range(8):
                if y >= 9:
                    col = shoes_hi if y == 9 else shoes
                elif y == 0:
                    col = pants_hi
                elif lx in (0, 3, 4, 7):
                    col = pants_lo
                elif y == 8:
                    col = pants_lo
                else:
                    col = pants
                dot(3 + lx, 20 + y, col)

    # ---- profile actions ----

    def save_profile(self):
        name = self.name_var.get()
        if not NICK_RE.fullmatch(name):
            return False
        seed = (self.skin_seed if self.skin_custom else skin_from_name(name)) & 0xFFFFFFFF
        try:
            write_account(name, seed)
            write_skin_png(skin_path(), seed)
            PREFS.write_text(json.dumps({"name": name}, ensure_ascii=False), encoding="utf-8")
        except OSError:
            return False
        self.skin_seed = seed
        self.saved_snapshot = (name, seed)
        return True

    def _on_name_change(self, *_args):
        if not self.ready:
            return
        name = self.name_var.get()
        if NICK_RE.fullmatch(name):
            if not self.skin_custom:
                seed = skin_from_name(name)
                if seed != self.skin_seed:
                    self.skin_seed = seed
                    self._render_skin()
            if not self.busy and self.status_color == DANGER:
                self.set_status("Готов к запуску", MUTED)
        self._refresh_controls()

    def _entry_focus(self, focused):
        self.entry_focus = focused
        if not self.ready:
            return
        if not focused and not self.busy:
            name = self.name_var.get()
            if NICK_RE.fullmatch(name):
                if self.saved_snapshot != (name, self.skin_seed):
                    if self.save_profile():
                        self.set_status("Профиль сохранён", ACCENT)
                    else:
                        self.set_status("Не удалось сохранить профиль в папку игры", DANGER)
            else:
                self.set_status("Ник: 1–16 латинских букв, цифр или _", DANGER)
        self._refresh_controls()

    def new_skin(self):
        if self.busy:
            return
        rng = random.SystemRandom()
        seed = self.skin_seed
        while seed == self.skin_seed:
            seed = rng.randrange(1, 0xFFFFFFFF)
        self.skin_seed = seed
        self.skin_custom = True
        self._render_skin()
        if self.save_profile():
            self.set_status("Новый скин сохранён", ACCENT)
        else:
            self.set_status("Не удалось сохранить скин в папку игры", DANGER)
        self._refresh_controls()

    def reset_skin(self):
        if self.busy:
            return
        name = self.name_var.get()
        if not NICK_RE.fullmatch(name):
            self.set_status("Сначала введи корректный ник", DANGER)
            self.entry.focus_set()
            self._refresh_controls()
            return
        self.skin_custom = False
        self.skin_seed = skin_from_name(name)
        self._render_skin()
        if self.save_profile():
            self.set_status("Скин по нику сохранён", ACCENT)
        else:
            self.set_status("Не удалось сохранить профиль в папку игры", DANGER)
        self._refresh_controls()

    def open_folder(self):
        game = game_dir()
        game.mkdir(parents=True, exist_ok=True)
        os.startfile(game)

    # ---- launch ----

    def launch(self):
        if self.busy:
            return
        name = self.name_var.get()
        if not NICK_RE.fullmatch(name):
            self.set_status("Ник: 1–16 латинских букв, цифр или _", DANGER)
            self.entry.focus_set()
            self._refresh_controls()
            return
        if not self.save_profile():
            self.set_status("Не удалось сохранить профиль в папку игры", DANGER)
            self._refresh_controls()
            return
        self.busy = True
        self.entry.configure(state="disabled")
        self.status_text = "Открываем твой мир…"
        self.status_color = ACCENT
        self._refresh_controls()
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
            try:
                (BASE / "launcher-error.log").write_text(output.getvalue() + detail, encoding="utf-8")
            except OSError:
                pass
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
                if self.busy:
                    self.status_text = message
                    self.status_color = ACCENT
                    self._refresh_controls()
                self.after(100, self.drain)
                return
            self.busy = False
            try:
                self.entry.configure(state="normal")
            except tk.TclError:
                pass
            self.status_text = message
            self.status_color = ACCENT if success else DANGER
            self._refresh_controls()
        except queue.Empty:
            pass
        self.after(100, self.drain)

    def close(self):
        if self.busy:
            self.status_text = "Дождись завершения подготовки клиента…"
            self.status_color = ACCENT
            self._refresh_controls()
            return
        self.destroy()

    # ---- snow ----

    def _ensure_snow(self):
        if self.snow:
            return
        rng = random.Random(20261218)
        c = self.canvas
        for _ in range(84):
            r = rng.choice([0.9, 1.1, 1.3, 1.6, 2.0, 2.5])
            color = rng.choice(["#ffffff", "#e9f2ff", "#d3e4ff", "#b9d4f6", "#f4f9ff"])
            fx = rng.uniform(0.0, 1.0)
            fy = rng.uniform(0.0, 1.0)
            speed = rng.uniform(0.0011, 0.0028)
            drift = rng.uniform(0.006, 0.03)
            phase = rng.uniform(0.0, math.tau)
            x = fx * self.W
            y = fy * self.H
            rr = max(1.0, r * self.s)
            item = c.create_oval(x - rr, y - rr, x + rr, y + rr, fill=color, outline="",
                                 tags=("snow",))
            self._snow_ids.add(item)
            self.snow.append([fx, fy, r, speed, drift, phase, item])
        if self._bg_item is not None:
            c.tag_raise("snow", self._bg_item)

    def animate_snow(self):
        self.tick += 1
        if self.W > 0 and self.snow:
            W, H = self.W, self.H
            for flake in self.snow:
                fx, fy, r, speed, drift, phase, item = flake
                fy += speed
                if fy > 1.04:
                    fy -= 1.08
                flake[1] = fy
                disp = (fx + math.sin(self.tick * 0.018 + phase) * drift) % 1.0
                x = disp * W
                y = fy * H
                rr = max(1.0, r * self.s)
                self.canvas.coords(item, x - rr, y - rr, x + rr, y + rr)
        self.after(33, self.animate_snow)


def _enable_dpi_awareness():
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
        return
    except Exception:
        pass
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


def _smoke_test(app):
    import time
    from PIL import ImageGrab

    acc = account_path()
    sk = skin_path()
    saved = {p: (p.read_bytes() if p.exists() else None) for p in (acc, sk, PREFS)}
    shots = []

    def grab(tag):
        app.lift()
        app.attributes("-topmost", True)
        app.update_idletasks()
        app.update()
        time.sleep(0.12)
        app.update_idletasks()
        app.update()
        x = app.winfo_rootx()
        y = app.winfo_rooty()
        w = app.canvas.winfo_width()
        h = app.canvas.winfo_height()
        path = BASE / f"launcher-preview{tag}.png"
        ImageGrab.grab((x, y, x + w, y + h)).save(path)
        shots.append((path.name, w, h))
        app.attributes("-topmost", False)

    orig_name = "SmokeTester_01"
    try:
        # 1. Invalid nick is rejected.
        app.name_var.set("bad name!")
        app.launch()
        assert not app.busy
        assert app.status_color == DANGER, app.status_color
        # 2. Valid nick drives the deterministic skin after "По нику".
        app.name_var.set(orig_name)
        app.reset_skin()
        app.update_idletasks()
        assert app.skin_seed == skin_from_name(orig_name)
        assert not app.skin_custom
        # 3. Random skin generator updates preview, account.json and skin.png.
        before = app.skin_seed
        app.new_skin()
        assert app.skin_custom and app.skin_seed != before
        data = json.loads(acc.read_text(encoding="utf-8"))
        assert data["name"] == orig_name and data["skin"] == app.skin_seed, data
        assert sk.read_bytes() == encode_png(64, 64, build_skin(app.skin_seed))
        # 4. Reset returns to nickname-derived skin.
        app.reset_skin()
        assert not app.skin_custom and app.skin_seed == skin_from_name(orig_name)
        app.set_status("Готов к запуску", MUTED)
        app.entry_focus = False
        app.update_idletasks()
        grab("")
        # 5. Responsive full-window layout at several window sizes.
        sw, sh = app.winfo_screenwidth(), app.winfo_screenheight()
        for w, h, tag in [(1280, 720, "-1280x720"), (1440, 900, "-1440x900"),
                          (1920, 1080, "-1920x1080")]:
            if w > sw or h > sh:
                continue
            app.state("normal")
            app.geometry(f"{w}x{h}+0+0")
            app.update_idletasks()
            deadline = time.time() + 1.2
            while time.time() < deadline:
                app.update()
                time.sleep(0.04)
            grab(tag)
    finally:
        for p, data in saved.items():
            try:
                if data is None:
                    if p.exists():
                        p.unlink()
                else:
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_bytes(data)
            except OSError:
                pass
        try:
            app.destroy()
        except tk.TclError:
            pass
    print("SMOKE OK", shots, flush=True)


if __name__ == "__main__":
    _enable_dpi_awareness()
    app = Launcher()
    if "--autoplay" in sys.argv:
        def autoplay():
            if NICK_RE.fullmatch(app.name_var.get()) and (load_account()[0] or saved_prefs_name()):
                app.launch()
        app.after(900, autoplay)
    if "--smoke-test" in sys.argv:
        app.after(1600, lambda: _smoke_test(app))
    app.mainloop()
