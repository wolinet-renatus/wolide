#!/usr/bin/env python3
"""Generate all Wolide brand assets, icons, stamps, and favicons.

Reuses the exact filenames expected by the codebase across:
  - assets/branding/wolide/
  - assets/images/
  - assets/icons/
  - crates/wolide/resources/
  - crates/wolide/resources/windows/

Color palette & curved ribbon W motif come directly from the official Wolinet AI logo:
  - Deep electric blue: #1163ec
  - Mid azure:          #4975f0
  - Highlight sky blue: #93b3f9
  - Dark navy surface:  #0b1220
"""

from __future__ import annotations

import json
import shutil
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

REPO_ROOT = Path(__file__).resolve().parent.parent
BRAND_DIR = REPO_ROOT / "assets" / "branding" / "wolide"
IMAGES_DIR = REPO_ROOT / "assets" / "images"
ICONS_DIR = REPO_ROOT / "assets" / "icons"
ZED_RESOURCES = REPO_ROOT / "crates" / "zed" / "resources"
WINDOWS_RESOURCES = ZED_RESOURCES / "windows"

BRAND_COLORS = {
    "deep": (0x11, 0x63, 0xEC),
    "mid": (0x49, 0x75, 0xF0),
    "light": (0x93, 0xB3, 0xF9),
    "deep_hex": "#1163ec",
    "mid_hex": "#4975f0",
    "light_hex": "#93b3f9",
    "bg_dark": "#0b1220",
    "bg_dark_edge": "#121f3a",
}

CHANNELS = {
    "stable": {
        "suffix": "",
        "start": (0x11, 0x63, 0xEC),
        "mid": (0x49, 0x75, 0xF0),
        "end": (0x93, 0xB3, 0xF9),
        "badge": None,
    },
    "preview": {
        "suffix": "-preview",
        "start": (0x08, 0x91, 0xB2),
        "mid": (0x25, 0x63, 0xEB),
        "end": (0x7D, 0xD3, 0xFC),
        "badge": ("PRV", (0x06, 0xB6, 0xD4)),
    },
    "nightly": {
        "suffix": "-nightly",
        "start": (0x37, 0x30, 0xA3),
        "mid": (0x4F, 0x46, 0xE5),
        "end": (0xA5, 0xB4, 0xFC),
        "badge": ("NGT", (0x63, 0x66, 0xF1)),
    },
    "dev": {
        "suffix": "-dev",
        "start": (0x1E, 0x3A, 0x8A),
        "mid": (0x3B, 0x82, 0xF6),
        "end": (0x93, 0xC5, 0xFD),
        "badge": ("DEV", (0x38, 0xBD, 0xF8)),
    },
}


def lerp_color(
    c1: tuple[int, int, int], c2: tuple[int, int, int], t: float
) -> tuple[int, int, int]:
    t = max(0.0, min(1.0, t))
    return (
        int(round(c1[0] + (c2[0] - c1[0]) * t)),
        int(round(c1[1] + (c2[1] - c1[1]) * t)),
        int(round(c1[2] + (c2[2] - c1[2]) * t)),
    )


def make_gradient(
    width: int,
    height: int,
    c_start: tuple[int, int, int],
    c_mid: tuple[int, int, int],
    c_end: tuple[int, int, int],
    diagonal: bool = True,
) -> Image.Image:
    grad = Image.new("RGBA", (width, height), (0, 0, 0, 255))
    px = grad.load()
    denom = float(max(1, (width + height - 2) if diagonal else (width - 1)))
    for y in range(height):
        for x in range(width):
            t = (x + (height - 1 - y)) / denom if diagonal else x / denom
            if t < 0.5:
                r, g, b = lerp_color(c_start, c_mid, t * 2.0)
            else:
                r, g, b = lerp_color(c_mid, c_end, (t - 0.5) * 2.0)
            px[x, y] = (r, g, b, 255)
    return grad


def extract_wolinet_w_mark() -> Image.Image:
    """Extract the authentic curved W ribbon from the official Wolinet AI logo."""
    ref_path = BRAND_DIR / "wolinet-ai-reference.png"
    im = Image.open(ref_path).convert("RGBA")
    w_crop = im.crop((0, 0, 520, im.height))
    px = w_crop.load()
    width, height = w_crop.size
    for y in range(height):
        for x in range(470, width):
            if y > 78 and (x - 470) * 1.0 + (y - 78) * 0.45 > 42:
                px[x, y] = (0, 0, 0, 0)
            elif x >= 482 and y >= 82:
                px[x, y] = (0, 0, 0, 0)
    bbox = w_crop.getbbox()
    if bbox:
        w_crop = w_crop.crop(bbox)
    return w_crop


def render_app_icon(size: int, channel: str = "stable") -> Image.Image:
    """Render a supersampled rounded-squircle Wolide app icon using the real W ribbon."""
    cfg = CHANNELS[channel]
    hi = size * 2 if size <= 512 else size
    canvas = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))

    pad = int(hi * 0.055)
    radius = int(hi * 0.225)
    box = [pad, pad, hi - pad, hi - pad]

    squircle_mask = Image.new("L", (hi, hi), 0)
    ImageDraw.Draw(squircle_mask).rounded_rectangle(box, radius=radius, fill=255)

    bg = make_gradient(hi, hi, (0x08, 0x0F, 0x1E), (0x0E, 0x1A, 0x34), (0x15, 0x29, 0x52))
    glow = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
    r_glow = int(hi * 0.44)
    gx, gy = int(hi * 0.72), int(hi * 0.26)
    ImageDraw.Draw(glow).ellipse(
        [gx - r_glow, gy - r_glow, gx + r_glow, gy + r_glow],
        fill=(*cfg["mid"], 95),
    )
    glow = glow.filter(ImageFilter.GaussianBlur(radius=int(hi * 0.14)))
    bg = Image.alpha_composite(bg, glow)
    canvas.paste(bg, (0, 0), squircle_mask)

    ImageDraw.Draw(canvas).rounded_rectangle(
        box,
        radius=radius,
        outline=(*cfg["end"], 105),
        width=max(2, int(hi * 0.011)),
    )

    w_mark = extract_wolinet_w_mark()
    target_w = int(hi * 0.74)
    target_h = int(round(target_w * (w_mark.height / w_mark.width)))
    w_resized = w_mark.resize((target_w, target_h), Image.Resampling.LANCZOS)

    if channel != "stable":
        w_grad = make_gradient(target_w, target_h, cfg["start"], cfg["mid"], cfg["end"])
        tinted = Image.new("RGBA", (target_w, target_h), (0, 0, 0, 0))
        tinted.paste(w_grad, (0, 0), w_resized.getchannel("A"))
        w_resized = tinted

    px_x = (hi - target_w) // 2
    px_y = (hi - target_h) // 2 + int(hi * 0.01)

    w_alpha = w_resized.getchannel("A")
    w_glow = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
    w_glow.paste(Image.new("RGBA", (target_w, target_h), (*cfg["mid"], 135)), (px_x, px_y), w_alpha)
    w_glow = w_glow.filter(ImageFilter.GaussianBlur(radius=int(hi * 0.036)))
    canvas = Image.alpha_composite(canvas, w_glow)
    canvas.paste(w_resized, (px_x, px_y), w_alpha)

    if cfg["badge"] is not None and size >= 64:
        _, badge_rgb = cfg["badge"]
        dot_r = int(hi * 0.082)
        bx = hi - pad - int(hi * 0.145)
        by = hi - pad - int(hi * 0.145)
        b_draw = ImageDraw.Draw(canvas)
        b_draw.ellipse(
            [bx - dot_r - 3, by - dot_r - 3, bx + dot_r + 3, by + dot_r + 3],
            fill=(0x08, 0x0F, 0x1E, 240),
        )
        b_draw.ellipse([bx - dot_r, by - dot_r, bx + dot_r, by + dot_r], fill=(*badge_rgb, 255))

    if hi != size:
        canvas = canvas.resize((size, size), Image.Resampling.LANCZOS)
    return canvas


def load_display_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = [
        "/System/Library/Fonts/SFNSDisplay.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/Library/Fonts/Arial Bold.ttf",
    ]
    for path in candidates:
        if Path(path).exists():
            try:
                return ImageFont.truetype(path, size=size)
            except OSError:
                continue
    return ImageFont.load_default()


def render_wordmark_png(out_path: Path) -> None:
    """Render a transparent high-res Wolide wordmark PNG matching Wolinet AI gradient."""
    w_mark = extract_wolinet_w_mark()
    mark_h = 190
    mark_w = int(round(mark_h * (w_mark.width / w_mark.height)))
    w_resized = w_mark.resize((mark_w, mark_h), Image.Resampling.LANCZOS)

    canvas_w, canvas_h = 1480, 260
    canvas = Image.new("RGBA", (canvas_w, canvas_h), (0, 0, 0, 0))
    canvas.paste(w_resized, (28, (canvas_h - mark_h) // 2), w_resized.getchannel("A"))

    text_mask = Image.new("L", (canvas_w, canvas_h), 0)
    draw = ImageDraw.Draw(text_mask)
    font = load_display_font(196)
    draw.text((mark_w + 56, 20), "Wolide", font=font, fill=255)

    grad = make_gradient(
        canvas_w,
        canvas_h,
        BRAND_COLORS["deep"],
        BRAND_COLORS["mid"],
        BRAND_COLORS["light"],
        diagonal=False,
    )
    canvas.paste(grad, (0, 0), text_mask)
    bbox = canvas.getbbox()
    if bbox:
        pad = 16
        canvas = canvas.crop(
            (
                max(0, bbox[0] - pad),
                max(0, bbox[1] - pad),
                min(canvas_w, bbox[2] + pad),
                min(canvas_h, bbox[3] + pad),
            )
        )
    canvas.save(out_path)


def wolide_stamp_svg(label: str, sublabel: str = "WOLINET AI") -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 240" fill="none">
  <defs>
    <linearGradient id="wolideStampGrad" x1="0" y1="240" x2="240" y2="0" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="{BRAND_COLORS['deep_hex']}"/>
      <stop offset="50%" stop-color="{BRAND_COLORS['mid_hex']}"/>
      <stop offset="100%" stop-color="{BRAND_COLORS['light_hex']}"/>
    </linearGradient>
  </defs>
  <circle cx="120" cy="120" r="108" stroke="url(#wolideStampGrad)" stroke-width="5" stroke-dasharray="10 6"/>
  <circle cx="120" cy="120" r="94" stroke="url(#wolideStampGrad)" stroke-width="2.5"/>
  <rect x="28" y="92" width="184" height="56" rx="12" fill="{BRAND_COLORS['bg_dark']}" stroke="url(#wolideStampGrad)" stroke-width="3"/>
  <text x="120" y="128" text-anchor="middle" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="24" font-weight="800" letter-spacing="2" fill="url(#wolideStampGrad)">{label}</text>
  <text x="120" y="68" text-anchor="middle" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="14" font-weight="700" letter-spacing="3.5" fill="{BRAND_COLORS['mid_hex']}">WOLIDE</text>
  <text x="120" y="180" text-anchor="middle" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="12" font-weight="600" letter-spacing="3" fill="{BRAND_COLORS['light_hex']}">{sublabel}</text>
</svg>
"""


def write_branding_and_image_svgs() -> None:
    d = BRAND_COLORS["deep_hex"]
    m = BRAND_COLORS["mid_hex"]
    l = BRAND_COLORS["light_hex"]
    bg = BRAND_COLORS["bg_dark"]

    mark_svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" fill="none">
  <defs>
    <linearGradient id="wolideBg" x1="0" y1="512" x2="512" y2="0" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#080f1e"/>
      <stop offset="50%" stop-color="#0e1a34"/>
      <stop offset="100%" stop-color="#152952"/>
    </linearGradient>
    <linearGradient id="wolideGrad" x1="64" y1="390" x2="444" y2="120" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="{d}"/>
      <stop offset="52%" stop-color="{m}"/>
      <stop offset="100%" stop-color="{l}"/>
    </linearGradient>
    <radialGradient id="wolideGlow" cx="72%" cy="26%" r="46%">
      <stop offset="0%" stop-color="{m}" stop-opacity="0.38"/>
      <stop offset="100%" stop-color="{m}" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect x="28" y="28" width="456" height="456" rx="115" fill="url(#wolideBg)"/>
  <rect x="28" y="28" width="456" height="456" rx="115" fill="url(#wolideGlow)"/>
  <rect x="28" y="28" width="456" height="456" rx="115" stroke="{l}" stroke-opacity="0.4" stroke-width="5"/>
  <path d="M68 134 C104 134, 128 216, 152 272 C170 314, 198 318, 224 278 L250 320 C210 382, 150 384, 120 312 C94 250, 82 184, 68 134 Z" fill="url(#wolideGrad)"/>
  <path d="M168 134 C204 134, 228 216, 254 272 C272 312, 300 318, 326 276 L354 316 C314 382, 252 384, 222 312 C196 250, 184 184, 168 134 Z" fill="url(#wolideGrad)"/>
  <path d="M276 134 H444 L356 322 C338 358, 314 358, 300 322 L276 134 Z" fill="url(#wolideGrad)"/>
</svg>
"""

    logo_svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 880 200" fill="none">
  <defs>
    <linearGradient id="wolideWordGrad" x1="0" y1="180" x2="880" y2="20" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="{d}"/>
      <stop offset="50%" stop-color="{m}"/>
      <stop offset="100%" stop-color="{l}"/>
    </linearGradient>
  </defs>
  <g transform="translate(18, 12) scale(0.34)">
    <rect x="28" y="28" width="456" height="456" rx="115" fill="{bg}"/>
    <rect x="28" y="28" width="456" height="456" rx="115" stroke="{l}" stroke-opacity="0.42" stroke-width="6"/>
    <path d="M68 134 C104 134, 128 216, 152 272 C170 314, 198 318, 224 278 L250 320 C210 382, 150 384, 120 312 C94 250, 82 184, 68 134 Z" fill="url(#wolideWordGrad)"/>
    <path d="M168 134 C204 134, 228 216, 254 272 C272 312, 300 318, 326 276 L354 316 C314 382, 252 384, 222 312 C196 250, 184 184, 168 134 Z" fill="url(#wolideWordGrad)"/>
    <path d="M276 134 H444 L356 322 C338 358, 314 358, 300 322 L276 134 Z" fill="url(#wolideWordGrad)"/>
  </g>
  <text x="212" y="138" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="126" font-weight="800" letter-spacing="-3.5" fill="url(#wolideWordGrad)">Wolide</text>
  <circle cx="662" cy="126" r="9" fill="{l}"/>
  <text x="686" y="131" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="28" font-weight="700" letter-spacing="3.5" fill="{m}">WOLINET AI</text>
</svg>
"""

    lango_pair_svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 140" fill="none">
  <defs>
    <linearGradient id="wolideLangoGrad" x1="0" y1="130" x2="720" y2="10" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="{d}"/>
      <stop offset="50%" stop-color="{m}"/>
      <stop offset="100%" stop-color="{l}"/>
    </linearGradient>
  </defs>
  <rect x="8" y="8" width="704" height="124" rx="28" fill="{bg}" stroke="{l}" stroke-opacity="0.38" stroke-width="2"/>
  <text x="52" y="88" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="60" font-weight="800" letter-spacing="-2" fill="url(#wolideLangoGrad)">Wolide</text>
  <text x="282" y="84" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="40" font-weight="600" fill="{l}">×</text>
  <text x="334" y="88" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="60" font-weight="700" letter-spacing="-1.5" fill="#e2e8f0">Lango</text>
  <text x="534" y="80" font-family="Inter, SF Pro Display, Segoe UI, system-ui, sans-serif" font-size="22" font-weight="700" letter-spacing="2.2" fill="{m}">WOLINET AI</text>
</svg>
"""

    # assets/branding/wolide/
    (BRAND_DIR / "wolide-mark.svg").write_text(mark_svg, encoding="utf-8")
    (BRAND_DIR / "favicon.svg").write_text(mark_svg, encoding="utf-8")
    (BRAND_DIR / "wolide-logo.svg").write_text(logo_svg, encoding="utf-8")

    # assets/images/ (reusing exact existing filenames)
    IMAGES_DIR.mkdir(parents=True, exist_ok=True)
    (IMAGES_DIR / "zed_logo.svg").write_text(logo_svg, encoding="utf-8")
    (IMAGES_DIR / "zed_x_copilot.svg").write_text(lango_pair_svg, encoding="utf-8")
    (IMAGES_DIR / "business_stamp.svg").write_text(
        wolide_stamp_svg("BUSINESS"), encoding="utf-8"
    )
    (IMAGES_DIR / "pro_user_stamp.svg").write_text(
        wolide_stamp_svg("PRO USER"), encoding="utf-8"
    )
    (IMAGES_DIR / "pro_trial_stamp.svg").write_text(
        wolide_stamp_svg("PRO TRIAL"), encoding="utf-8"
    )
    (IMAGES_DIR / "student_stamp.svg").write_text(
        wolide_stamp_svg("STUDENT"), encoding="utf-8"
    )
    (IMAGES_DIR / "vip_stamp.svg").write_text(
        wolide_stamp_svg("VIP"), encoding="utf-8"
    )


def write_ui_icons() -> None:
    """Replace Zed-branded icons in assets/icons/ with crisp Wolide ribbon-W SVGs."""
    # Monochrome 16x16 icons so GPUI tints them cleanly across light & dark themes.
    w_path = (
        "M1.5 4.2 C2.8 4.2, 3.6 7.4, 4.4 9.6 C5.0 11.2, 6.0 11.2, 6.8 9.6 "
        "L7.8 11.2 C6.4 13.6, 4.4 13.6, 3.2 10.6 C2.3 8.4, 1.9 6.0, 1.5 4.2 Z "
        "M5.2 4.2 C6.5 4.2, 7.3 7.4, 8.2 9.6 C8.8 11.2, 9.8 11.2, 10.6 9.6 "
        "L11.6 11.2 C10.2 13.6, 8.2 13.6, 7.0 10.6 C6.1 8.4, 5.7 6.0, 5.2 4.2 Z "
        "M9.0 4.2 H14.5 L11.7 11.2 C11.1 12.6, 10.2 12.6, 9.7 11.2 Z"
    )

    def icon_svg(extra: str = "") -> str:
        return (
            '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" '
            'viewBox="0 0 16 16" fill="none">'
            f'<path d="{w_path}" fill="currentColor"/>'
            f"{extra}</svg>\n"
        )

    replacements = {
        "ai_zed.svg": icon_svg(),
        "ai_open_ai_compat.svg": icon_svg('<circle cx="13.5" cy="12.5" r="1.6" fill="currentColor"/>'),
        "zed_agent.svg": icon_svg(),
        "zed_agent_two.svg": icon_svg('<circle cx="13.6" cy="3.2" r="1.5" fill="currentColor"/>'),
        "zed_assistant.svg": icon_svg('<circle cx="13.5" cy="12.5" r="1.4" fill="currentColor"/>'),
        "zed_predict.svg": icon_svg(),
        "zed_predict_disabled.svg": icon_svg(
            '<line x1="2" y1="14" x2="14" y2="2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>'
        ),
        "zed_predict_down.svg": icon_svg(
            '<path d="M12.5 9.5V14M12.5 14L10.8 12.2M12.5 14L14.2 12.2" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>'
        ),
        "zed_predict_up.svg": icon_svg(
            '<path d="M12.5 14V9.5M12.5 9.5L10.8 11.3M12.5 9.5L14.2 11.3" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>'
        ),
        "zed_predict_error.svg": icon_svg('<circle cx="13" cy="12.5" r="2" fill="currentColor"/>'),
        "zed_src_custom.svg": icon_svg('<rect x="11.5" y="10.5" width="3.5" height="3.5" rx="0.8" fill="currentColor"/>'),
        "zed_src_extension.svg": icon_svg('<circle cx="13.2" cy="12.2" r="1.8" stroke="currentColor" stroke-width="1.1"/>'),
    }

    for filename, svg in replacements.items():
        (ICONS_DIR / filename).write_text(svg, encoding="utf-8")


def build_icns(icon_1024: Image.Image, target: Path) -> None:
    with tempfile.TemporaryDirectory() as tmpdir:
        iconset = Path(tmpdir) / "Wolide.iconset"
        iconset.mkdir()
        sizes = [
            (16, "icon_16x16.png"),
            (32, "icon_16x16@2x.png"),
            (32, "icon_32x32.png"),
            (64, "icon_32x32@2x.png"),
            (128, "icon_128x128.png"),
            (256, "icon_128x128@2x.png"),
            (256, "icon_256x256.png"),
            (512, "icon_256x256@2x.png"),
            (512, "icon_512x512.png"),
            (1024, "icon_512x512@2x.png"),
        ]
        for px, filename in sizes:
            icon_1024.resize((px, px), Image.Resampling.LANCZOS).save(iconset / filename)
        subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(target)], check=True)


def main() -> None:
    BRAND_DIR.mkdir(parents=True, exist_ok=True)
    write_branding_and_image_svgs()
    write_ui_icons()
    render_wordmark_png(BRAND_DIR / "wolide-logo.png")

    (BRAND_DIR / "brand-colors.json").write_text(
        json.dumps(
            {
                "product": "Wolide",
                "organization": "Wolinet Technology",
                "source": "Wolinet AI official logo",
                "primary_deep": BRAND_COLORS["deep_hex"],
                "primary_mid": BRAND_COLORS["mid_hex"],
                "primary_light": BRAND_COLORS["light_hex"],
                "background_dark": BRAND_COLORS["bg_dark"],
                "background_dark_edge": BRAND_COLORS["bg_dark_edge"],
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )

    for channel, cfg in CHANNELS.items():
        suffix = cfg["suffix"]
        icon_1024 = render_app_icon(1024, channel)
        icon_512 = icon_1024.resize((512, 512), Image.Resampling.LANCZOS)

        icon_512.save(ZED_RESOURCES / f"app-icon{suffix}.png")
        icon_1024.save(ZED_RESOURCES / f"app-icon{suffix}@2x.png")
        icon_1024.save(
            WINDOWS_RESOURCES / f"app-icon{suffix}.ico",
            format="ICO",
            sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
        )

        if channel == "stable":
            icon_1024.save(BRAND_DIR / "wolide-icon-1024.png")
            icon_512.save(BRAND_DIR / "icon-512.png")
            icon_1024.resize((192, 192), Image.Resampling.LANCZOS).save(BRAND_DIR / "icon-192.png")
            icon_1024.resize((180, 180), Image.Resampling.LANCZOS).save(BRAND_DIR / "apple-touch-icon.png")
            icon_1024.resize((32, 32), Image.Resampling.LANCZOS).save(BRAND_DIR / "favicon-32x32.png")
            icon_1024.resize((16, 16), Image.Resampling.LANCZOS).save(BRAND_DIR / "favicon-16x16.png")
            icon_1024.save(BRAND_DIR / "favicon.ico", format="ICO", sizes=[(16, 16), (32, 32), (48, 48)])
            if shutil.which("iconutil"):
                build_icns(icon_1024, BRAND_DIR / "Wolide.icns")
                build_icns(icon_1024, ZED_RESOURCES / "Document.icns")

    print("Regenerated Wolide branding, wordmark, stamps, UI icons, app icons, and favicons.")


if __name__ == "__main__":
    main()
