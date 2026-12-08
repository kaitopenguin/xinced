#!/usr/bin/env python3
"""
Xinced Asset Generator
Generates Minimalist Industrial icons (4x supersampled anti-aliased RGBA PNGs)
at 24x24px and 32x32px, plus 128x128px app icon.png, and downloads
Inter & JetBrains Mono fonts for Vietnamese Unicode support.
"""

from __future__ import annotations

import math
import os
import urllib.request
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS_DIR = ROOT / "dist" / "Xinced" / "assets"
ICONS_24_DIR = ASSETS_DIR / "icons" / "24"
ICONS_32_DIR = ASSETS_DIR / "icons" / "32"
FONTS_DIR = ASSETS_DIR / "fonts"

WHITE = (255, 255, 255, 255)
SCALE = 4  # 4x supersampling


def make_canvas(size: int, scale: int = SCALE) -> tuple[Image.Image, ImageDraw.ImageDraw, int]:
    s = size * scale
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    return img, draw, s


def finish_icon(img: Image.Image, size: int, out_path: Path) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    resized = img.resize((size, size), Image.Resampling.LANCZOS)
    resized.save(out_path, "PNG")


def stroke_width(size: int, scale: int = SCALE) -> int:
    # 1.75px at 24px base -> scaled by SSAA factor
    return max(2, round(1.75 * (size / 24.0) * scale))


def draw_rounded_line(
    draw: ImageDraw.ImageDraw,
    p1: tuple[float, float],
    p2: tuple[float, float],
    width: int,
    color: tuple[int, int, int, int] = WHITE,
) -> None:
    draw.line([p1, p2], fill=color, width=width)
    r = width / 2.0
    for x, y in (p1, p2):
        draw.ellipse([x - r, y - r, x + r, y + r], fill=color)


def draw_polyline_rounded(
    draw: ImageDraw.ImageDraw,
    pts: list[tuple[float, float]],
    width: int,
    color: tuple[int, int, int, int] = WHITE,
) -> None:
    for i in range(len(pts) - 1):
        draw_rounded_line(draw, pts[i], pts[i + 1], width, color)


def u(val: float, s: int) -> float:
    """Map 0..24 Lucide grid coordinate to 4x supersampled pixel space."""
    return (val / 24.0) * s


def draw_play(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    pts = [(u(7, s), u(4.5, s)), (u(19, s), u(12, s)), (u(7, s), u(19.5, s))]
    draw.polygon(pts, fill=WHITE)


def draw_pause(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.rounded_rectangle([u(6, s), u(5, s), u(10, s), u(19, s)], radius=u(1, s), fill=WHITE)
    draw.rounded_rectangle([u(14, s), u(5, s), u(18, s), u(19, s)], radius=u(1, s), fill=WHITE)


def draw_next(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.polygon([(u(5, s), u(5.5, s)), (u(15, s), u(12, s)), (u(5, s), u(18.5, s))], fill=WHITE)
    draw_rounded_line(draw, (u(18.5, s), u(5.5, s)), (u(18.5, s), u(18.5, s)), sw)


def draw_prev(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.polygon([(u(19, s), u(5.5, s)), (u(9, s), u(12, s)), (u(19, s), u(18.5, s))], fill=WHITE)
    draw_rounded_line(draw, (u(5.5, s), u(5.5, s)), (u(5.5, s), u(18.5, s)), sw)


def draw_shuffle(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw_polyline_rounded(draw, [(u(3, s), u(17, s)), (u(8, s), u(17, s)), (u(15, s), u(7, s)), (u(20, s), u(7, s))], sw)
    draw_polyline_rounded(draw, [(u(3, s), u(7, s)), (u(8, s), u(7, s)), (u(10.2, s), u(10.1, s))], sw)
    draw_polyline_rounded(draw, [(u(13.2, s), u(14.4, s)), (u(15, s), u(17, s)), (u(20, s), u(17, s))], sw)
    # Arrowheads
    draw_polyline_rounded(draw, [(u(17.5, s), u(4.5, s)), (u(20.5, s), u(7, s)), (u(17.5, s), u(9.5, s))], sw)
    draw_polyline_rounded(draw, [(u(17.5, s), u(14.5, s)), (u(20.5, s), u(17, s)), (u(17.5, s), u(19.5, s))], sw)


def draw_repeat_all(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw_polyline_rounded(draw, [(u(4, s), u(11, s)), (u(4, s), u(7, s)), (u(19, s), u(7, s))], sw)
    draw_polyline_rounded(draw, [(u(16.5, s), u(4.5, s)), (u(19.5, s), u(7, s)), (u(16.5, s), u(9.5, s))], sw)
    draw_polyline_rounded(draw, [(u(20, s), u(13, s)), (u(20, s), u(17, s)), (u(5, s), u(17, s))], sw)
    draw_polyline_rounded(draw, [(u(7.5, s), u(14.5, s)), (u(4.5, s), u(17, s)), (u(7.5, s), u(19.5, s))], sw)


def draw_repeat_one(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw_repeat_all(draw, s, sw)
    # Small '1' in center
    draw_rounded_line(draw, (u(12, s), u(9.5, s)), (u(12, s), u(14.5, s)), sw)
    draw_rounded_line(draw, (u(10.8, s), u(10.5, s)), (u(12, s), u(9.5, s)), sw)


def heart_points(s: int) -> list[tuple[float, float]]:
    pts = []
    for i in range(65):
        t = (i / 64.0) * 2.0 * math.pi
        x = 16 * (math.sin(t) ** 3)
        y = -(13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t))
        px = u(12 + x * 0.52, s)
        py = u(11.6 + y * 0.50, s)
        pts.append((px, py))
    return pts


def draw_heart_outline(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    pts = heart_points(s)
    draw_polyline_rounded(draw, pts, sw)


def draw_heart_filled(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    pts = heart_points(s)
    draw.polygon(pts, fill=WHITE)


def draw_lyrics(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw_rounded_line(draw, (u(4, s), u(6, s)), (u(20, s), u(6, s)), sw)
    draw_rounded_line(draw, (u(4, s), u(10.5, s)), (u(16, s), u(10.5, s)), sw)
    draw_rounded_line(draw, (u(4, s), u(15, s)), (u(12, s), u(15, s)), sw)
    # Small music note on bottom right
    draw.ellipse([u(14.5, s), u(16.5, s), u(18.5, s), u(20, s)], fill=WHITE)
    draw_rounded_line(draw, (u(18, s), u(18, s)), (u(18, s), u(12, s)), sw)
    draw_rounded_line(draw, (u(18, s), u(12, s)), (u(21, s), u(13, s)), sw)


def draw_cassette(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.rounded_rectangle([u(2.5, s), u(5.5, s), u(21.5, s), u(18.5, s)], radius=u(2, s), outline=WHITE, width=sw)
    draw.ellipse([u(6, s), u(9, s), u(10, s), u(13, s)], outline=WHITE, width=sw)
    draw.ellipse([u(14, s), u(9, s), u(18, s), u(13, s)], outline=WHITE, width=sw)
    draw_rounded_line(draw, (u(8, s), u(13, s)), (u(16, s), u(13, s)), sw)
    draw_polyline_rounded(draw, [(u(6, s), u(18.5, s)), (u(7.5, s), u(15.5, s)), (u(16.5, s), u(15.5, s)), (u(18, s), u(18.5, s))], sw)


def draw_split_view(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.rounded_rectangle([u(3, s), u(4, s), u(21, s), u(20, s)], radius=u(2, s), outline=WHITE, width=sw)
    draw_rounded_line(draw, (u(11, s), u(4, s)), (u(11, s), u(20, s)), sw)


def draw_folder(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    pts = [
        (u(3, s), u(6, s)),
        (u(3, s), u(18.5, s)),
        (u(21, s), u(18.5, s)),
        (u(21, s), u(8.5, s)),
        (u(11.5, s), u(8.5, s)),
        (u(9.5, s), u(6, s)),
        (u(3, s), u(6, s)),
    ]
    draw_polyline_rounded(draw, pts, sw)


def draw_album(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.ellipse([u(3, s), u(3, s), u(21, s), u(21, s)], outline=WHITE, width=sw)
    draw.ellipse([u(9.5, s), u(9.5, s), u(14.5, s), u(14.5, s)], outline=WHITE, width=sw)


def draw_artist(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.ellipse([u(8.5, s), u(4, s), u(15.5, s), u(11, s)], outline=WHITE, width=sw)
    draw.arc([u(4.5, s), u(13.5, s), u(19.5, s), u(24, s)], start=195, end=345, fill=WHITE, width=sw)


def draw_music_note(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.ellipse([u(5, s), u(15, s), u(10, s), u(19.5, s)], outline=WHITE, width=sw)
    draw.ellipse([u(14, s), u(13.5, s), u(19, s), u(18, s)], outline=WHITE, width=sw)
    draw_polyline_rounded(draw, [(u(10, s), u(17, s)), (u(10, s), u(6, s)), (u(19, s), u(4.5, s)), (u(19, s), u(15.5, s))], sw)


def draw_playlist(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw_rounded_line(draw, (u(3.5, s), u(6.5, s)), (u(14.5, s), u(6.5, s)), sw)
    draw_rounded_line(draw, (u(3.5, s), u(11.5, s)), (u(14.5, s), u(11.5, s)), sw)
    draw_rounded_line(draw, (u(3.5, s), u(16.5, s)), (u(10.5, s), u(16.5, s)), sw)
    draw.ellipse([u(14, s), u(15, s), u(18.5, s), u(19, s)], fill=WHITE)
    draw_polyline_rounded(draw, [(u(18, s), u(17, s)), (u(18, s), u(10, s)), (u(21, s), u(11, s))], sw)


def draw_eq(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    for x, ky in ((6, 9), (12, 15), (18, 8)):
        draw_rounded_line(draw, (u(x, s), u(4, s)), (u(x, s), u(20, s)), sw)
        draw.ellipse([u(x - 2, s), u(ky - 2, s), u(x + 2, s), u(ky + 2, s)], fill=WHITE)


def draw_search(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.ellipse([u(4, s), u(4, s), u(16.5, s), u(16.5, s)], outline=WHITE, width=sw)
    draw_rounded_line(draw, (u(15, s), u(15, s)), (u(20, s), u(20, s)), sw)


def draw_settings(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.ellipse([u(8.5, s), u(8.5, s), u(15.5, s), u(15.5, s)], outline=WHITE, width=sw)
    for i in range(8):
        ang = i * (math.pi / 4.0)
        p1 = (u(12 + 5.2 * math.cos(ang), s), u(12 + 5.2 * math.sin(ang), s))
        p2 = (u(12 + 8.2 * math.cos(ang), s), u(12 + 8.2 * math.sin(ang), s))
        draw_rounded_line(draw, p1, p2, sw)


def draw_lock_hold(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.rounded_rectangle([u(5, s), u(11, s), u(19, s), u(20.5, s)], radius=u(2, s), outline=WHITE, width=sw)
    draw.arc([u(7.5, s), u(3.5, s), u(16.5, s), u(14, s)], start=180, end=360, fill=WHITE, width=sw)
    draw_rounded_line(draw, (u(7.5, s), u(8.5, s)), (u(7.5, s), u(11, s)), sw)
    draw_rounded_line(draw, (u(16.5, s), u(8.5, s)), (u(16.5, s), u(11, s)), sw)
    draw.ellipse([u(11, s), u(14.5, s), u(13, s), u(16.5, s)], fill=WHITE)


def draw_hires_badge(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    draw.rounded_rectangle([u(2.5, s), u(5.5, s), u(21.5, s), u(18.5, s)], radius=u(3, s), outline=WHITE, width=sw)
    # Stylized waveform inside
    bars = [(7, 10, 14), (10, 8, 16), (13, 9, 15), (16, 10.5, 13.5)]
    for x, y1, y2 in bars:
        draw_rounded_line(draw, (u(x, s), u(y1, s)), (u(x, s), u(y2, s)), sw)


def draw_power(draw: ImageDraw.ImageDraw, s: int, sw: int) -> None:
    # IEC 60417-5009 Power symbol: open ring with top gap + vertical center stem, rounded caps
    cx, cy, r = 12.0, 12.5, 7.2
    arc_pts = []
    steps = 72
    start_deg = -48.0
    end_deg = 228.0
    for i in range(steps + 1):
        ang = math.radians(start_deg + (end_deg - start_deg) * (i / steps))
        arc_pts.append((u(cx + r * math.cos(ang), s), u(cy + r * math.sin(ang), s)))
    draw_polyline_rounded(draw, arc_pts, sw)
    draw_rounded_line(draw, (u(12.0, s), u(3.5, s)), (u(12.0, s), u(11.5, s)), sw)


ICONS = {
    "play": draw_play,
    "pause": draw_pause,
    "next": draw_next,
    "prev": draw_prev,
    "shuffle": draw_shuffle,
    "repeat_all": draw_repeat_all,
    "repeat_one": draw_repeat_one,
    "heart_outline": draw_heart_outline,
    "heart_filled": draw_heart_filled,
    "lyrics": draw_lyrics,
    "cassette": draw_cassette,
    "split_view": draw_split_view,
    "folder": draw_folder,
    "album": draw_album,
    "artist": draw_artist,
    "music_note": draw_music_note,
    "playlist": draw_playlist,
    "eq": draw_eq,
    "search": draw_search,
    "settings": draw_settings,
    "lock_hold": draw_lock_hold,
    "hires_badge": draw_hires_badge,
    "power": draw_power,
}


def generate_app_icon() -> None:
    size = 192
    s = size * SCALE
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))

    # Build smooth gradient squircle background + ambient violet/cyan glow
    pad_px = 6 * SCALE
    rad = 42 * SCALE
    half = s * 0.5
    bx = half - pad_px - rad
    by = half - pad_px - rad

    px_data = bytearray(s * s * 4)
    for y in range(s):
        ny = y / s
        py = abs(y + 0.5 - half)
        for x in range(s):
            nx = x / s
            px_abs = abs(x + 0.5 - half)
            qx = max(px_abs - bx, 0.0)
            qy = max(py - by, 0.0)
            dist = math.hypot(qx, qy) + min(max(px_abs - bx, qy - by if False else py - by), 0.0) - rad
            cov = max(0.0, min(1.0, 0.5 - dist))
            if cov <= 0.0:
                continue

            # Rich deep Liner gradient (#1A1535 top-left -> #0B0D14 bottom-right)
            d_v = math.hypot(nx - 0.22, ny - 0.22)
            glow_v = max(0.0, 1.0 - d_v * 1.45) ** 2
            d_c = math.hypot(nx - 0.80, ny - 0.80)
            glow_c = max(0.0, 1.0 - d_c * 1.55) ** 2

            r = 12.0 + glow_v * 58.0 + glow_c * 10.0
            g = 13.0 + glow_v * 34.0 + glow_c * 58.0
            b = 20.0 + glow_v * 112.0 + glow_c * 94.0

            # Subtle inner glass rim highlight
            if -2.2 * SCALE <= dist <= 0.0:
                rim = 1.0 - abs(dist + 1.0 * SCALE) / (1.5 * SCALE)
                rim = max(0.0, rim) * (0.28 if ny < 0.5 else 0.10)
                r += rim * 255.0
                g += rim * 255.0
                b += rim * 255.0

            idx = (y * s + x) * 4
            px_data[idx] = max(0, min(255, int(r)))
            px_data[idx + 1] = max(0, min(255, int(g)))
            px_data[idx + 2] = max(0, min(255, int(b)))
            px_data[idx + 3] = int(round(cov * 255.0))

    img = Image.frombytes("RGBA", (s, s), bytes(px_data))
    draw = ImageDraw.Draw(img)

    # Outer precision ring (lossless disc motif)
    ring_pad = 30 * SCALE
    draw.ellipse(
        [ring_pad, ring_pad, s - ring_pad, s - ring_pad],
        outline=(255, 255, 255, 28),
        width=2 * SCALE,
    )
    inner_ring = 42 * SCALE
    draw.ellipse(
        [inner_ring, inner_ring, s - inner_ring, s - inner_ring],
        outline=(140, 122, 245, 58),
        width=2 * SCALE,
    )

    # Center vibrant equalizer / X prism emblem
    cx = s / 2.0
    cy = s / 2.0
    violet = (156, 138, 255, 255)
    cyan = (56, 210, 255, 255)
    white_soft = (248, 250, 252, 245)

    # Flanking hi-res equalizer bars
    bar_specs = [
        (-52, 20, (140, 122, 245, 165)),
        (-38, 34, (140, 122, 245, 220)),
        (38, 34, (56, 210, 255, 220)),
        (52, 20, (56, 210, 255, 165)),
    ]
    for dx, half_h, col in bar_specs:
        bx_pos = cx + dx * SCALE
        draw_rounded_line(
            draw,
            (bx_pos, cy - half_h * SCALE),
            (bx_pos, cy + half_h * SCALE),
            7 * SCALE,
            col,
        )

    # Crisp central 'X' strokes (glow + bright core)
    arm = 24 * SCALE
    draw_rounded_line(draw, (cx - arm, cy - arm), (cx + arm, cy + arm), 12 * SCALE, violet)
    draw_rounded_line(draw, (cx + arm, cy - arm), (cx - arm, cy + arm), 12 * SCALE, cyan)
    draw_rounded_line(draw, (cx - arm, cy - arm), (cx + arm, cy + arm), 6 * SCALE, white_soft)
    draw_rounded_line(draw, (cx + arm, cy - arm), (cx - arm, cy + arm), 6 * SCALE, white_soft)

    finish_icon(img, size, ASSETS_DIR / "icon.png")
    finish_icon(img, size, ROOT / "dist" / "Xinced" / "icon.png")
    finish_icon(img, size, ROOT / "Xinced_Windows_Test" / "assets" / "icon.png")


def download_fonts() -> None:
    import io
    import zipfile

    FONTS_DIR.mkdir(parents=True, exist_ok=True)

    jb_dest = FONTS_DIR / "JetBrainsMono-Medium.ttf"
    if not (jb_dest.exists() and jb_dest.stat().st_size > 10_000):
        jb_url = "https://github.com/JetBrains/JetBrainsMono/raw/master/fonts/ttf/JetBrainsMono-Medium.ttf"
        print("[font] downloading JetBrainsMono-Medium.ttf...")
        req = urllib.request.Request(jb_url, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(req, timeout=30) as resp:
            jb_dest.write_bytes(resp.read())
        print(f"[font] saved JetBrainsMono-Medium.ttf ({jb_dest.stat().st_size} bytes)")
    else:
        print("[font] exists: JetBrainsMono-Medium.ttf")

    wanted = ["Inter-Regular.ttf", "Inter-SemiBold.ttf", "Inter-Bold.ttf"]
    missing = [k for k in wanted if not ((FONTS_DIR / k).exists() and (FONTS_DIR / k).stat().st_size > 10_000)]
    if missing:
        zip_url = "https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip"
        print(f"[font] downloading Inter-4.1.zip for {missing}...")
        req = urllib.request.Request(zip_url, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(req, timeout=60) as resp:
            data = resp.read()
        with zipfile.ZipFile(io.BytesIO(data)) as zf:
            names = zf.namelist()
            for target_name in missing:
                match = next((n for n in names if n.endswith(f"/{target_name}") or n == target_name), None)
                if match:
                    out = FONTS_DIR / target_name
                    out.write_bytes(zf.read(match))
                    print(f"[font] extracted {target_name} ({out.stat().st_size} bytes)")
                else:
                    print(f"[font] WARNING: {target_name} not found in Inter-4.1.zip")
    else:
        print("[font] all Inter fonts exist")

    cjk_dest = FONTS_DIR / "FallbackCJK.ttf"
    if not (cjk_dest.exists() and cjk_dest.stat().st_size > 100_000):
        cjk_url = "https://github.com/aosp-mirror/platform_frameworks_base/raw/master/data/fonts/DroidSansFallback.ttf"
        print("[font] downloading FallbackCJK.ttf (DroidSansFallback.ttf) for CJK lyrics...")
        req = urllib.request.Request(cjk_url, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(req, timeout=60) as resp:
            cjk_dest.write_bytes(resp.read())
        print(f"[font] saved FallbackCJK.ttf ({cjk_dest.stat().st_size} bytes)")
    else:
        print("[font] exists: FallbackCJK.ttf")

    win_fonts_dir = ROOT / "Xinced_Windows_Test" / "assets" / "fonts"
    if win_fonts_dir.exists():
        import shutil
        shutil.copy2(cjk_dest, win_fonts_dir / "FallbackCJK.ttf")


def main() -> None:
    import shutil

    win_icons_dir = ROOT / "Xinced_Windows_Test" / "assets" / "icons"
    for size, out_dir in ((24, ICONS_24_DIR), (32, ICONS_32_DIR)):
        for name, fn in ICONS.items():
            ssaa = 8 if name == "power" else SCALE
            img, draw, s = make_canvas(size, ssaa)
            fn(draw, s, stroke_width(size, ssaa))
            dest = out_dir / f"{name}.png"
            finish_icon(img, size, dest)
            if win_icons_dir.exists():
                win_sub = win_icons_dir / str(size)
                win_sub.mkdir(parents=True, exist_ok=True)
                shutil.copy2(dest, win_sub / f"{name}.png")
    print(f"[icons] generated {len(ICONS)} icons at 24x24 and 32x32")
    generate_app_icon()
    print("[icons] generated 128x128 icon.png")
    download_fonts()


if __name__ == "__main__":
    main()
