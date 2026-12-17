"""Deterministic Chapez skin: builds a 64x64 RGBA PNG from the account seed.

The face matches the launcher preview (same `skin_pixels` hash chain); the
rest of the body (hair, shirt, pants, arms, shoes) is derived from the same
seed. Horizon reads the offline skin from `HORIZON_OFFLINE_SKIN` (PNG path)
and `HORIZON_OFFLINE_SKIN_MODEL` (`classic`/`slim`).
"""
from pathlib import Path
import json
import re
import struct
import zlib

NICK_RE = re.compile(r"[A-Za-z0-9_]{1,16}")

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
    """Deterministic 8x8 face identical to the in-game account manager."""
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
        """Fill a cuboid's six faces in the standard 64x64 unfold layout.

        top/bottom/left/right/front/back are colors or callables (x, y, fw, fh)->color.
        `shade` multiplies every face; sides get their own lighting.
        """
        def paint(fx, fy, fw, fh, color, k):
            for yy in range(fh):
                for xx in range(fw):
                    c = color(xx, yy, fw, fh) if callable(color) else color
                    self.set(fx + xx, fy + yy, scale_rgb(c, k * shade))

        # top (w x d) at (ox+d, oy); bottom at (ox+d+w, oy)
        # right side at (ox, oy+d); front at (ox+d, oy+d);
        # left side at (ox+d+w, oy+d); back at (ox+2d+2w, oy+d)
        d = w if w == h else (4 if h > 4 else 4)
        if h == 12 and w == 4:
            d = 4
        elif h == 12 and w == 8:
            d = 4
        elif h == 8 and w == 8:
            d = 8
        elif h == 4 and w == 8:
            d = 4
        elif h == 4 and w == 4:
            d = 4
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
    # front: exact 8x8 face from the preview
    for y in range(8):
        for x in range(8):
            img.set(8 + x, 8 + y, face_colors[y][x])
    # back: mostly hair, skin neck at the bottom
    for y in range(8):
        for x in range(8):
            if y >= 6:
                c = mix_rgb(skin_shade, hair, 0.15 if y == 6 else 0.45)
            else:
                c = hair_dark if (x + y) % 3 == 0 else hair
                if y == 0 and x in (2, 3, 4, 5):
                    c = hair_hi
            img.set(24 + x, 8 + y, c)
    # right/left sides: hair top, skin lower, hair strips at the back edge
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
    # top of head: hair with a highlight
    for y in range(8):
        for x in range(8):
            c = hair
            if (x in (2, 3, 4, 5)) and (y in (1, 2, 3)):
                c = hair_hi
            elif (x + y) % 4 == 0:
                c = hair_dark
            img.set(8 + x, y, c)
    # bottom: neck
    for y in range(8):
        for x in range(8):
            img.set(16 + x, y, skin_lo if (x + y) % 2 == 0 else skin_shade)

    # ---- Hat layer (32,0): transparent except a subtle fringe ----
    hat_front = style & 1
    if hat_front:
        for x in range(1, 7):
            img.set(40 + x, 8, mix_rgb(hair, hair_hi, 0.3))

    # ---- Body (16,16), 8 wide x 12 high x 4 deep ----
    def body_front(x, y, fw, fh):
        # V-neck collar, centre stripe/emblem, shirt shading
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

    img.face(
        16, 16, 8, 12,
        top=shirt_hi, bottom=shirt_dark,
        left=shirt_lo, right=body_side,
        front=body_front, back=body_back,
    )

    # ---- Arms: 4 wide x 12 high x 4 deep, 4x4 top/bottom ----
    def arm_front(x, y, fw, fh):
        if y <= 3:
            return shirt_hi if y == 0 else shirt
        if y == 4:
            return shirt_lo  # cuff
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
        def front_fn(x, y, fw, fh, m=mirrored):
            return arm_front(fw - 1 - x if m else x, y, fw, fh)
        img.face(
            ox, oy, 4, 12,
            top=shirt_hi, bottom=skin_shade,
            left=shirt_lo, right=arm_side,
            front=front_fn, back=arm_back,
        )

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
        def front_fn(x, y, fw, fh, m=mirrored):
            return leg_front(fw - 1 - x if m else x, y, fw, fh)
        img.face(
            ox, oy, 4, 12,
            top=pants_hi, bottom=shoes,
            left=pants_lo, right=leg_side,
            front=front_fn, back=leg_back,
        )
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
        raw.append(0)  # filter: None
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


def prepare_launch(game_dir, env, name=None):
    """Write the offline skin for the account in `game_dir` and fill `env`.

    Mirrors the launcher's account priority: account.json in the game dir,
    else the supplied/player name. Returns the PNG path (or None on failure).
    """
    game_dir = Path(game_dir)
    mod_dir = game_dir / "horizon-mod-data" / "chapez_client"
    seed = None
    try:
        data = json.loads((mod_dir / "account.json").read_text(encoding="utf-8"))
        acc_name = data.get("name")
        skin = data.get("skin")
        if isinstance(acc_name, str) and NICK_RE.fullmatch(acc_name):
            seed = skin & 0xFFFFFFFF if isinstance(skin, int) and skin else skin_from_name(acc_name)
    except (OSError, ValueError, TypeError, AttributeError):
        pass
    if seed is None:
        pick = name or env.get("HORIZON_PLAYER_NAME") or "player"
        seed = skin_from_name(pick)
    try:
        out = write_skin_png(mod_dir / "skin.png", seed)
    except OSError:
        return None
    env["HORIZON_OFFLINE_SKIN"] = str(out)
    env["HORIZON_OFFLINE_SKIN_MODEL"] = "classic"
    return out
