#!/usr/bin/env python3
"""Iliada's app and system icons.

One family: a rounded tile of one size with one familiar picture on it (a
gear, a folder, a shopping bag), so anyone knows what it is at a glance.
Light falls from above: a bright top edge, a darker foot, a soft shadow
under the picture. Shadows are layers of thin black, not filters, so every
toolkit draws them and they stay sharp at 16 px.

Two sets: the light one, and the one for dark mode (`dark-icons/`), where
white tiles are black and the colours are deeper.

Run it alone (no packages needed) or through generate.py:

    python3 nix/branding/tools/app_icons.py
"""
import base64
import math
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]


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


R = 104
def lin(i, *stops, x2=0, y2=1):
    s = "".join(f'<stop offset="{o}" stop-color="{c}"' + (f' stop-opacity="{a}"' if a != 1 else '') + '/>' for o, c, a in [(t + (1,))[:3] for t in stops])
    return f'<linearGradient id="{i}" x1="0" y1="0" x2="{x2}" y2="{y2}">{s}</linearGradient>'
def ln(d, w, c="url(#g)", extra=""):
    return f'<path fill="none" stroke="{c}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round" d="{d}"{extra}/>'
def soft(shape, dy=5, a=.10):
    """A soft shadow under a white shape: the shape in black, a few times."""
    return "".join(f'<g transform="translate(0 {dy*k})" opacity="{a}">{shape}</g>' for k in (.5, 1, 1.6))
def lifted(shape):
    dark = shape.replace('url(#g)', '#000').replace('#fff', '#000')
    return soft(dark) + shape
WHITE = lin('g', (0, '#FFFFFF'), (1, '#DCE4F0'))
def tile(top, mid, bottom, light=False):
    edge = lin('e', (0, '#fff', .55 if not light else 1), (.35, '#fff', .08), (1, '#000', .22 if not light else .16))
    return (lin('t', (0, top), (.55, mid), (1, bottom)) + edge)
ICONS = {
 'settings': (('#6E7684','#4A515E','#2B303A'), lifted(f'<path fill="url(#g)" fill-rule="evenodd" d="{gear(128,128,12,74,61,45)}"/>')
     + lifted(f'<path fill="url(#g)" fill-rule="evenodd" d="{gear(128,128,8,36,28,12)}"/>')),
 'files': (('#4FB4FF','#1E86F0','#0B57C9'),
     soft('<path fill="#000" d="M58 92a15 15 0 0 1 15-15h32a15 15 0 0 1 11 5l11 12h56a15 15 0 0 1 15 15v60a15 15 0 0 1-15 15H73a15 15 0 0 1-15-15Z"/>')
     + '<path fill="#A9D5FF" d="M58 92a15 15 0 0 1 15-15h32a15 15 0 0 1 11 5l11 12h56a15 15 0 0 1 15 15v40H58Z"/>'
     '<rect x="68" y="102" width="120" height="50" rx="8" fill="#fff"/>'
     '<path fill="url(#g)" d="M58 125a11 11 0 0 1 11-11h118a11 11 0 0 1 11 11v44a15 15 0 0 1-15 15H73a15 15 0 0 1-15-15Z"/>'),
 'agora': (('#5B8CFF','#2F62F0','#1B3FBF'),
     ln("M101 108V92a27 27 0 0 1 54 0v16", 11, '#C9D8FF')
     + lifted('<path fill="url(#g)" d="M80 100h96a9 9 0 0 1 9 8l7 68a15 15 0 0 1-15 17H79a15 15 0 0 1-15-17l7-68a9 9 0 0 1 9-8Z"/>')
     + ln("M104 128a24 24 0 0 0 48 0", 10, '#2F62F0')),
 'homer': (('#4B3FA8','#2C2370','#15103F'),
     '<path fill="url(#h)" d="M118 60c8 44 22 58 64 66c-42 8-56 22-64 66c-8-44-22-58-64-66c42-8 56-22 64-66Z"/>'
     '<path fill="url(#h)" d="M182 62c3 16 9 22 25 25c-16 3-22 9-25 25c-3-16-9-22-25-25c16-3 22-9 25-25Z"/>'),
 'calendar': (('#FFFFFF','#F7F8FA','#E1E5EB'), None),
 'contacts': (('#FFB25A','#F58A2A','#D2600F'), lifted('<circle cx="128" cy="104" r="31" fill="url(#g)"/><path fill="url(#g)" d="M70 184c0-29 26-43 58-43s58 14 58 43a9 9 0 0 1-9 9H79a9 9 0 0 1-9-9Z"/>')),
 'setup': (('#8A7BFF','#5F4EE6','#3A2CB0'), lifted(ln("M82 132l32 32l62-70", 19))),
 'installer': (('#58D68A','#25A95B','#0F7A3C'), lifted(ln("M128 66v76M97 113l31 31l31-31", 16)+ln("M68 150v22a15 15 0 0 0 15 15h90a15 15 0 0 0 15-15v-22", 16))),
 'edit': (('#FFFFFF','#F7F8FA','#E1E5EB'),
     "".join(ln(d, 8, '#B9C2CF') for d in ("M66 92h92","M66 116h70","M66 140h48","M66 164h34"))
     + '<g transform="rotate(45 150 132)">' + soft('<path fill="#000" d="M137 70h26v96l-13 26l-13-26Z"/>', 4, .08)
     + '<path fill="#F3D3A2" d="M137 164h26l-13 28Z"/><path fill="#2B303A" d="M145.500 182.300h9l-4.500 9.700Z"/>'
     '<path fill="#FFC23D" d="M137 84h9v82h-9Z"/><path fill="#FFAE1A" d="M146 84h9v82h-9Z"/><path fill="#E8900A" d="M155 84h8v82h-8Z"/>'
     '<path fill="#C5CCD6" d="M137 74h26v11h-26Z"/><path fill="#F26D6D" d="M137 66a8 8 0 0 1 8-8h10a8 8 0 0 1 8 8v8h-26Z"/></g>'),
 'term': (('#3B404B','#1E2229','#0B0D11'), ln("M76 94l34 34l-34 34", 14, '#fff') + ln("M128 164h50", 14, '#5BE08A')),
 'player': (('#FF7A8A','#EE3E63','#B8174A'), lifted('<path fill="url(#g)" stroke="url(#g)" stroke-width="16" stroke-linejoin="round" d="M106 84l72 44l-72 44Z"/>')),
 'photos': (('#FFFFFF','#F7F8FA','#E1E5EB'),
     '<clipPath id="p"><rect x="54" y="66" width="148" height="124" rx="18"/></clipPath><g clip-path="url(#p)">'
     '<path fill="url(#sky)" d="M54 66h148v124H54Z"/><circle cx="160" cy="102" r="16" fill="#FFF2C4"/>'
     '<path fill="#3E7BD6" d="M100 190l50-62l66 62Z"/><path fill="#234E9E" d="M34 194l62-84l70 84Z"/></g>'),
 'reader': (('#FF7467','#E23C36','#A81A1F'), lifted('<path fill="url(#g)" d="M80 74a15 15 0 0 1 15-15h44l37 37v87a15 15 0 0 1-15 15H95a15 15 0 0 1-15-15Z"/>')
     + '<path fill="#F2B4AF" d="M139 59l37 37h-26a11 11 0 0 1-11-11Z"/>' + "".join(ln(d, 8, '#D9736E') for d in ("M100 122h56","M100 144h56","M100 166h34"))),
 'screenshot': (('#45C9D6','#1698AE','#0A6480'), lifted(ln("M66 98V82a16 16 0 0 1 16-16h16M158 66h16a16 16 0 0 1 16 16v16M190 158v16a16 16 0 0 1-16 16h-16M98 190H82a16 16 0 0 1-16-16v-16", 12)
     + '<circle cx="128" cy="128" r="30" fill="url(#g)"/>') + '<circle cx="128" cy="128" r="19" fill="#0F7F96"/><circle cx="122" cy="121" r="6" fill="#BDEFF5"/>'),
 'search': (('#6E7684','#4A515E','#2B303A'), lifted(ln("M150 150l34 34", 19)) + '<circle cx="116" cy="116" r="43" fill="#A8D4FF" fill-opacity=".35" stroke="url(#g)" stroke-width="14"/>' + ln("M92 110a26 26 0 0 1 18-18", 7, '#fff', ' stroke-opacity=".8"')),
 'monitor': (('#3B404B','#1E2229','#0B0D11'), "".join(f'<path stroke="#fff" stroke-opacity=".10" stroke-width="3" d="M48 {y}h160"/>' for y in (88,128,168)) + ln("M54 134h32l18-48l28 90l20-56l10 14h32", 11, '#4FE08C')),
 'updates': (('#58D68A','#25A95B','#0F7A3C'), lifted(ln("M182 112a57 57 0 0 0-103-12M74 144a57 57 0 0 0 103 12", 14)+ln("M76 68v34h34M180 188v-34h-34", 14))),
 'apps': (('#4A515E','#2F343E','#171A20'), "".join(
     f'<rect x="{60+i%3*48}" y="{60+i//3*48}" width="40" height="40" rx="11" fill="{c}"/><rect x="{60+i%3*48}" y="{60+i//3*48}" width="40" height="20" rx="10" fill="#fff" fill-opacity=".14"/>'
     for i, c in enumerate(["#F0524A","#F59A23","#33B864","#2F8CF0","#7A68EE","#EC5C93","#22ABA8","#E9762B","#8E98A8"]))),
 'workspaces': (('#8A7BFF','#5F4EE6','#3A2CB0'), '<rect x="88" y="66" width="108" height="78" rx="14" fill="#fff" fill-opacity=".4"/>' + lifted('<rect x="60" y="98" width="118" height="88" rx="14" fill="url(#g)"/>') + '<path fill="#C3BBFA" d="M60 116v-4a14 14 0 0 1 14-14h90a14 14 0 0 1 14 14v4Z"/>'),
}
ICONS['calendar'] = (ICONS['calendar'][0], '<clipPath id="k"><path d="%s"/></clipPath><path clip-path="url(#k)" fill="url(#r)" d="M20 20h216v62H20Z"/>' % squircle(128,128,R)
     + "".join(f'<rect x="{64+i%4*36}" y="{104+i//4*32}" width="20" height="20" rx="6" fill="{"#E5382F" if i==6 else "#C6CDD8"}"/>' for i in range(1,11)))
EXTRA = WHITE + lin('h', (0,'#7FE3FF'), (.45,'#B79BFF'), (1,'#FF8FC7'), x2=1) + lin('r', (0,'#FF6257'), (1,'#DD2F2A')) + lin('sky', (0,'#63B3FF'), (.7,'#FFD0A1'), (1,'#FFB27A'))
def icon(name, dark=False):
    (a, b, c), pic = ICONS[name]
    light = a == '#FFFFFF'
    if light and dark:
        (a, b, c), light = ('#2A2D34', '#15171B', '#060708'), False
        for x, y in DARK.get(name, []): pic = pic.replace(x, y)
    elif dark and name in DEEP: a, b, c = DEEP[name]
    sh = "".join(f'<path fill="#000" fill-opacity=".07" d="{squircle(128, 128+d, R+g)}"/>' for d, g in ((8, 2), (6, 1), (4, 0), (2, 1)))
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256"><defs>{tile(a,b,c,light)}{EXTRA}</defs>{sh}'
            f'<path fill="url(#t)" d="{squircle(128,128,R)}"/>{pic}<path fill="none" stroke="url(#e)" stroke-width="3" d="{squircle(128,128,R-1.500)}"/></svg>')
DEEP = {
 'files': ('#2F86DB','#125CB8','#07397F'), 'agora': ('#3F66D6','#2045B4','#102A7A'), 'contacts': ('#D07A22','#A85510','#6E3205'),
 'setup': ('#6354CF','#4133A8','#251A70'), 'workspaces': ('#6354CF','#4133A8','#251A70'), 'installer': ('#2E9C5B','#15733B','#084523'),
 'updates': ('#2E9C5B','#15733B','#084523'), 'player': ('#CF4560','#A32343','#690D2A'), 'reader': ('#C9463D','#9C2320','#620E11'),
 'screenshot': ('#2592A1','#0E6C7E','#054250'), 'settings': ('#555C69','#363C47','#1C2027'), 'search': ('#555C69','#363C47','#1C2027'),
 'homer': ('#3D338F','#221A5C','#0E0A2E')}
DARK = {'edit': [('#B9C2CF', '#6B7482')], 'calendar': [('#C6CDD8', '#565D69'), ('#E5382F', '#E0473D'), ('url(#r)', '#A82A25')]}
def on_tile(picture, dark=False):
    """`picture` in place of the Text Editor's, on the same tile."""
    base = icon("edit", dark)
    defs, rest = base.split("</defs>", 1)
    under = rest[:rest.index("/>", rest.index('fill="url(#t)"')) + 2]
    return f'{defs}</defs>{under}{picture}{rest[rest.rindex("<path fill=" + chr(34) + "none"):]}'


def chrome(dark=False):
    """Google's own logo, as large as the tile lets it be."""
    raw = (REPO / "nix/branding/google-chrome.svg").read_text()
    inner = raw[raw.index(">") + 1:raw.rindex("</svg>")]
    return on_tile(f'<g transform="translate(43 43) scale({170 / 48})">{inner}</g>', dark)


# The makers' own pictures (nix/branding/makers): the part of the 256 px
# square that is drawn on, and whether it is a tile already. Once an app is
# installed, iliada-appd (crates/iliada-appd/src/icon.rs) does the same.
MAKERS = {"vscode": (15, 15, 241, 241, False), "cursor-editor": (0, 0, 256, 256, True), "chatgpt": (25, 25, 231, 231, True), "spotify": (21, 21, 235, 235, False),
          "signal-desktop": (0, 0, 256, 256, False), "discord": (0, 0, 256, 256, False), "telegram": (0, 0, 256, 256, False),
          "brave-browser": (0, 0, 256, 256, False), "microsoft-edge": (0, 0, 256, 256, False), "opera": (11, 11, 246, 246, False),
          "vivaldi": (14, 14, 242, 242, True), "element-desktop": (0, 0, 256, 256, False), "viber": (0, 0, 256, 256, False),
          "proton-mail": (0, 0, 256, 256, True), "1password": (15, 15, 241, 241, False)}


def maker(name, dark=False):
    left, top, right, bottom, is_tile = MAKERS[name]
    data = base64.b64encode((REPO / f"nix/branding/makers/{name}.png").read_bytes()).decode()
    scale = (2 * R + 4 if is_tile else 170) / (right - left)
    x, y = 128 - scale * (left + right) / 2, 128 - scale * (top + bottom) / 2
    return on_tile(
        f'<clipPath id="m"><path d="{squircle(128, 128, R)}"/></clipPath><g clip-path="url(#m)"><image '
        f'href="data:image/png;base64,{data}" x="{x:.1f}" y="{y:.1f}" width="{256 * scale:.1f}" height="{256 * scale:.1f}"/></g>',
        dark,
    )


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


def generate(repo):
    """Write both sets. Returns [(path, icon id), ...] of the light one."""
    repo = Path(repo)
    dark = repo / "nix/branding/dark-icons"
    dark.mkdir(exist_ok=True)
    written = []
    for name, rel in TARGETS:
        out = repo / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(icon(name))
        (dark / out.name).write_text(icon(name, dark=True))
        written.append((str(out), out.stem))
    # Apps offered before they are installed: their makers' logos, on the
    # tile everything else has.
    makers = repo / "nix/branding/maker-icons"
    makers.mkdir(exist_ok=True)
    for folder, is_dark in ((makers, False), (dark, True)):
        (folder / "google-chrome.svg").write_text(chrome(is_dark))
        for name in MAKERS:
            (folder / f"{name}.svg").write_text(maker(name, is_dark))
    return written


if __name__ == "__main__":
    for path, _ in generate(REPO):
        print(path)
