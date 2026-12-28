#!/usr/bin/env python3
"""Iliada's app and system icons.

One family: a rounded tile in one plain colour with one familiar picture on
it (a gear, a folder, a shopping bag), so anyone knows what it is at a
glance. No blur or filters, so they stay sharp at 16 px and in every
toolkit. Run it alone (no packages needed) or through generate.py:

    python3 nix/branding/tools/app_icons.py
"""
import math
from pathlib import Path


def squircle(cx, cy, r, n=5.0, seg=64):
    """A rounded square with smooth corners (a superellipse), as a path."""
    pts = []
    for i in range(seg):
        t = 2 * math.pi * i / seg
        c, s = math.cos(t), math.sin(t)
        pts.append((cx + r * math.copysign(abs(c) ** (2 / n), c), cy + r * math.copysign(abs(s) ** (2 / n), s)))
    # Catmull-Rom through the points, written as curves.
    d = f"M{pts[0][0]:.1f} {pts[0][1]:.1f}"
    for i in range(seg):
        p0, p1, p2, p3 = (pts[(i + k) % seg] for k in (-1, 0, 1, 2))
        c1 = (p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6)
        c2 = (p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6)
        d += f"C{c1[0]:.1f} {c1[1]:.1f} {c2[0]:.1f} {c2[1]:.1f} {p2[0]:.1f} {p2[1]:.1f}"
    return d + "Z"


def gear(cx, cy, teeth, outer, inner, hole):
    """A gear with a round hole, as one path."""
    pts = []
    for i in range(teeth):
        a = 2 * math.pi * i / teeth
        step = 2 * math.pi / teeth
        for r, at in ((inner, -0.29), (outer, -0.19), (outer, 0.19), (inner, 0.29)):
            pts.append((cx + r * math.cos(a + at * step), cy + r * math.sin(a + at * step)))
    d = "M" + "L".join(f"{x:.1f} {y:.1f}" for x, y in pts) + "Z"
    return d + f"M{cx - hole} {cy}a{hole} {hole} 0 1 0 {2 * hole} 0a{hole} {hole} 0 1 0 {-2 * hole} 0Z"


def line(d, width=14, colour="#fff", extra=""):
    return (
        f'<path fill="none" stroke="{colour}" stroke-width="{width}" stroke-linecap="round" '
        f'stroke-linejoin="round" d="{d}"{extra}/>'
    )


BLUE, SKY, INDIGO = ("#4AA3FF", "#0A66E0"), ("#5CC4FF", "#1585E8"), ("#8086F5", "#4B4FD6")
GREEN, TEAL, PURPLE = ("#55D27A", "#1E9E4B"), ("#3CCFC4", "#0E8F92"), ("#B07CF7", "#6B3FE0")
RED, ORANGE = ("#FF7A6E", "#E0342F"), ("#FFB54A", "#F07A12")
GREY, DARK, LIGHT = ("#9AA3AF", "#5B6472"), ("#4A4F59", "#22252B"), ("#FFFFFF", "#E3E7ED")


def grid():
    colours = ["#FF6B5E", "#FFB13D", "#4CCB72", "#3FA2FF", "#8A7BF4", "#FF6FA5", "#34C3BE", "#F58A3C", "#6C7686"]
    return "".join(
        f'<rect x="{61 + i % 3 * 49}" y="{61 + i // 3 * 49}" width="36" height="36" rx="10" fill="{c}"/>'
        for i, c in enumerate(colours)
    )


# name -> (title, tile colours, picture)
ICONS = {
    "settings": ("Settings", GREY, f'<path fill="#fff" stroke="#fff" stroke-width="7" stroke-linejoin="round" fill-rule="evenodd" d="{gear(128, 128, 8, 72, 53, 27)}"/>'),
    "files": ("Files", SKY, (
        '<path fill="#D3EAFF" d="M58 88a14 14 0 0 1 14-14h34a14 14 0 0 1 10 4l12 12h56a14 14 0 0 1 14 14v20H58Z"/>'
        '<path fill="#fff" d="M58 112h140v58a14 14 0 0 1-14 14H72a14 14 0 0 1-14-14Z"/>'
    )),
    "agora": ("agora", BLUE, (
        '<path fill="#fff" d="M72 98h112l9 78a14 14 0 0 1-14 16H77a14 14 0 0 1-14-16Z"/>'
        + line("M99 112V88a29 29 0 0 1 58 0v24", 13)
        + line("M99 104v10M157 104v10", 13, "#1B74E8")
    )),
    "homer": ("Homer", PURPLE, (
        '<path fill="#fff" d="M118 66c7 38 20 51 58 58c-38 7-51 20-58 58c-7-38-20-51-58-58c38-7 51-20 58-58Z"/>'
        '<path fill="#fff" fill-opacity=".85" d="M179 62c3 15 8 20 23 23c-15 3-20 8-23 23c-3-15-8-20-23-23c15-3 20-8 23-23Z"/>'
    )),
    "calendar": ("Calendar", RED, (
        '<rect x="64" y="72" width="128" height="120" rx="18" fill="#fff"/><path fill="#FFD9D5" d="M64 104V90a18 18 0 0 1 18-18h92a18 18 0 0 1 18 18v14Z"/>'
        + line("M98 60v24M158 60v24", 12)
        + "".join(f'<circle cx="{94 + i % 3 * 34}" cy="{130 + i // 3 * 32}" r="9" fill="{"#E0342F" if i == 4 else "#C9D0DA"}"/>' for i in range(6))
    )),
    "contacts": ("Contacts", ORANGE, (
        '<circle cx="128" cy="104" r="30" fill="#fff"/><path fill="#fff" d="M70 186c0-30 26-46 58-46s58 16 58 46a8 8 0 0 1-8 8H78a8 8 0 0 1-8-8Z"/>'
    )),
    "setup": ("Welcome", INDIGO, line("M82 132l32 32l62-70", 20)),
    "installer": ("Install Iliada", GREEN, line("M128 66v78M96 114l32 32l32-32", 17) + line("M68 150v24a14 14 0 0 0 14 14h92a14 14 0 0 0 14-14v-24", 17)),
    "edit": ("Text Editor", LIGHT, (
        line("M70 88h84M70 118h60M70 148h40M70 178h30", 11, "#AEB7C4")
        + '<path fill="#FFB02E" d="M171 96l26 26l-62 62l-26-26Z"/>'
        '<path fill="#F4D7A8" d="M109 158l26 26l-37 11Z"/><path fill="#3A3F48" d="M102 181l10 10l-14 4Z"/>'
        '<path fill="#F2685C" d="M180 87a8 8 0 0 1 11 0l15 15a8 8 0 0 1 0 11l-9 9l-26-26Z"/>'
    )),
    "term": ("Terminal", DARK, line("M76 92l36 36l-36 36", 16) + line("M130 168h50", 16)),
    "player": ("Media Player", ORANGE, '<path fill="#fff" stroke="#fff" stroke-width="16" stroke-linejoin="round" d="M103 82l74 46l-74 46Z"/>'),
    "photos": ("Photos", LIGHT, (
        '<clipPath id="p"><rect x="56" y="68" width="144" height="120" rx="16"/></clipPath>'
        '<g clip-path="url(#p)"><path fill="#8FD0FF" d="M56 68h144v120H56Z"/><circle cx="162" cy="102" r="15" fill="#FFC93C"/>'
        '<path fill="#2FA866" d="M112 188l46-52l60 60Z"/><path fill="#46C97F" d="M40 192l60-78l66 78Z"/></g>'
    )),
    "reader": ("Document Reader", RED, (
        '<path fill="#fff" d="M80 72a14 14 0 0 1 14-14h46l36 36v90a14 14 0 0 1-14 14H94a14 14 0 0 1-14-14Z"/>'
        '<path fill="#FFC2BC" d="M140 58l36 36h-26a10 10 0 0 1-10-10Z"/>'
        + line("M100 120h56M100 143h56M100 166h34", 10, "#E8605A")
    )),
    "screenshot": ("Screenshot", TEAL, (
        line("M66 98V80a14 14 0 0 1 14-14h18M158 66h18a14 14 0 0 1 14 14v18M190 158v18a14 14 0 0 1-14 14h-18M98 190H80a14 14 0 0 1-14-14v-18", 14)
        + '<circle cx="128" cy="128" r="29" fill="#fff"/>'
    )),
    "search": ("Search", GREY, '<circle cx="116" cy="116" r="42" fill="#fff" fill-opacity=".25" stroke="#fff" stroke-width="16"/>' + line("M149 149l36 36", 20)),
    "monitor": ("System Monitor", DARK, line("M56 132h32l18-46l28 88l20-54l10 12h36", 13, "#5BE08A")),
    "updates": ("Updates", GREEN, line("M182 112a57 57 0 0 0-103-12M74 144a57 57 0 0 0 103 12", 15) + line("M76 68v34h34M180 188v-34h-34", 15)),
    "apps": ("Applications", LIGHT, grid()),
    "workspaces": ("Workspaces", INDIGO, (
        '<rect x="88" y="66" width="108" height="78" rx="14" fill="#fff" fill-opacity=".45"/>'
        '<rect x="60" y="100" width="118" height="88" rx="14" fill="#fff"/>'
    )),
}

COSMIC = "nix/branding/cosmic-icons/com.system76.Cosmic"
# Where each icon goes (from the top of the repository).
TARGETS = [
    ("agora", "apps/iliada-store-gui/res/org.iliada.Agora.svg"),
    ("settings", "apps/iliada-settings/res/org.iliada.Settings.svg"),
    ("homer", "apps/iliada-settings/res/org.iliada.Assistant.svg"),
    ("calendar", "apps/iliada-people/res/org.iliada.Calendar.svg"),
    ("contacts", "apps/iliada-people/res/org.iliada.Contacts.svg"),
    ("setup", "apps/iliada-settings/res/org.iliada.Setup.svg"),
    ("installer", "apps/iliada-installer/res/org.iliada.Installer.svg"),
    ("settings", COSMIC + "Settings.svg"),
    ("files", COSMIC + "Files.svg"),
    ("edit", COSMIC + "Edit.svg"),
    ("term", COSMIC + "Term.svg"),
    ("player", COSMIC + "Player.svg"),
    ("photos", COSMIC + "Viewer.svg"),
    ("reader", COSMIC + "Reader.svg"),
    ("screenshot", COSMIC + "Screenshot.svg"),
    ("search", COSMIC + "Launcher.svg"),
    ("monitor", COSMIC + "Monitor.svg"),
    ("apps", COSMIC + "AppLibrary.svg"),
    ("workspaces", COSMIC + "Workspaces.svg"),
    ("updates", "nix/branding/cosmic-icons/software-update-available.svg"),
]


def icon(name):
    title, (top, bottom), picture = ICONS[name]
    # A light tile needs an edge to show on a light desktop, a dark one on a
    # dark dock.
    edge = {LIGHT: ' stroke="#000" stroke-opacity=".12" stroke-width="2"',
            DARK: ' stroke="#fff" stroke-opacity=".22" stroke-width="3"'}.get((top, bottom), "")
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <title>{title}</title>
  <defs><linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient></defs>
  <path fill="#000" fill-opacity=".16" d="{squircle(128, 132, 108)}"/>
  <path fill="url(#t)"{edge} d="{squircle(128, 128, 108)}"/>
  {picture}
</svg>
'''


def generate(repo):
    """Write every icon. Returns [(path, icon id), ...]."""
    written = []
    for name, rel in TARGETS:
        out = Path(repo) / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(icon(name))
        written.append((str(out), out.stem))
    return written


if __name__ == "__main__":
    for path, _ in generate(Path(__file__).resolve().parents[3]):
        print(path)
