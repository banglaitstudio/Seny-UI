"""Draws the badges and icons in README.md from the app's own font and icons.
Text becomes outlines, so they look the same everywhere and load without another website.
Usage: python3 tools/readme_badges.py        needs: pip install fonttools"""
import pathlib, re, tomllib
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs/images"
FONT = TTFont(ROOT / "assets/fonts/Geist_600SemiBold.ttf")
SRC = (ROOT / "core/src/icons.rs").read_text()
ICONS = dict(re.findall(r'\("([\w-]+)", "([^"]+)"\)', SRC))
STAR = re.search(r'pub const STAR: &str = "([^"]+)"', SRC).group(1)
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]

INK, ICE = "#1B2430", "#E6F4FF"
GREEN, RED, BLUE, AMBER, VIOLET, TEAL = "#1E7F46", "#CF2F3F", "#2F6FCB", "#A65F0A", "#5F66CC", "#16808A"


def text(s, x, base, size):
    """Outline of a line of text and its width."""
    glyphs, cmap = FONT.getGlyphSet(), FONT.getBestCmap()
    k, pen, at = size / FONT["head"].unitsPerEm, SVGPathPen(glyphs, ntos=lambda v: f"{v:.2f}".rstrip("0").rstrip(".")), x
    for c in s:
        g = glyphs[cmap[ord(c)]]
        g.draw(TransformPen(pen, (k, 0, 0, -k, at, base)))
        at += g.width * k
    return pen.getCommands(), at - x


def icon(name, x, y, size, color, width=2.0):
    if name == "star":
        return f'<path d="{STAR}" fill="{color}" transform="translate({x} {y + size * 0.12:.2f}) scale({size / 100})"/>'
    return f'<g transform="translate({x} {y}) scale({size / 24})" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"><path d="{ICONS[name]}"/></g>'


def save(name, w, h, body, title):
    (OUT / name).write_text(f'<svg xmlns="http://www.w3.org/2000/svg" width="{w:g}" height="{h:g}" viewBox="0 0 {w:g} {h:g}" role="img" aria-label="{title}"><title>{title}</title>{body}</svg>\n')


def badge(name, ic, label, value, color, left=INK, h=28):
    size, pad = h * 0.45, h * 0.36
    base = h / 2 + size * 0.355
    i = h * 0.5
    a, aw = text(label, pad + i + h * 0.22, base, size)
    lw = round(pad + i + h * 0.22 + aw + pad)
    b, bw = text(value, lw + pad, base, size)
    w = round(lw + bw + 2 * pad)
    r = h * 0.25
    body = (f'<clipPath id="r"><rect width="{w}" height="{h}" rx="{r:g}"/></clipPath><g clip-path="url(#r)"><rect width="{lw}" height="{h}" fill="{left}"/>'
            f'<rect x="{lw}" width="{w - lw}" height="{h}" fill="{color}"/></g>{icon(ic, pad, (h - i) / 2, i, ICE, 2.2)}<path d="{a}" fill="{ICE}"/><path d="{b}" fill="#fff"/>')
    save(f"badges/{name}.svg", w, h, body, f"{label} {value}")


def button(name, ic, label, color, ink="#fff", edge=None, h=44):
    size = 16
    a, aw = text(label, 20 + 18 + 10, h / 2 + size * 0.355, size)
    w = round(48 + aw + 22)
    line = f' stroke="{edge}"' if edge else ""
    save(f"badges/{name}.svg", w, h, f'<rect x=".5" y=".5" width="{w - 1}" height="{h - 1}" rx="12" fill="{color}"{line}/>{icon(ic, 20, 13, 18, ink)}<path d="{a}" fill="{ink}"/>', label)


def tag(name, ic, label, color, h=26):
    """A one-colour pill."""
    size, i = 12, 13
    a, aw = text(label, 11 + i + 6, h / 2 + size * 0.355, size)
    w = round(11 + i + 6 + aw + 12)
    save(f"badges/tag-{name}.svg", w, h, f'<rect width="{w}" height="{h}" rx="{h / 2:g}" fill="{color}"/>{icon(ic, 11, (h - i) / 2, i, "#fff", 2.4)}<path d="{a}" fill="#fff"/>', label)


def tile(name, ic, color):
    save(f"icons/{name}.svg", 48, 48, f'<rect width="48" height="48" rx="13" fill="{color}"/>{icon(ic, 12, 12, 24, "#fff", 1.9)}', name)


badge("version", "star", "Version", VERSION, GREEN)
badge("windows", "layout-grid", "Windows", "10 and 11", BLUE)
badge("mac", "app-window", "macOS", "12 or newer", TEAL)
badge("rust", "settings", "Written in", "Rust", AMBER)
badge("license", "check", "License", "MIT", VIOLET)
badge("studio", "heart", "Made by", "BanglaIT Studio", "#D3202F", "#006A4E")
badge("studio-large", "heart", "Made by", "BanglaIT Studio", "#D3202F", "#006A4E", 44)
for n, i, l, c in [("open-source", "lock-open", "Fully open source", GREEN), ("free", "heart", "Free", RED), ("no-ads", "check", "No ads", BLUE), ("no-tracking", "eye-off", "No tracking", VIOLET),
                   ("no-account", "check", "No account", TEAL), ("native", "cpu", "No browser engine", AMBER), ("skins", "palette", "Custom skins", BLUE), ("prs", "plus", "PRs welcome", GREEN)]:
    tag(n, i, l, c)
button("download", "download", "Download for Windows", GREEN)
button("download-mac", "download", "Download for Mac", BLUE)
button("skins", "palette", "Make a skin", INK, ICE, "#3D4D61")
for n, i, c in [("wallpaper", "image", BLUE), ("widgets", "layers", GREEN), ("taskbar", "panel-bottom", AMBER), ("music", "music-2", RED), ("quick", "sliders-horizontal", VIOLET), ("skins", "palette", TEAL),
                ("install", "download", GREEN), ("use", "mouse-pointer-2", BLUE), ("support", "monitor", AMBER), ("privacy", "lock", RED), ("build", "cpu", VIOLET), ("credits", "heart", RED), ("settings", "settings-2", TEAL), ("help", "info", BLUE)]:
    tile(n, i, c)
print("version", VERSION)
