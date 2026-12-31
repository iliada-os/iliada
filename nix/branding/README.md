# Iliada branding

The Iliada mark is a left-facing Corinthian helmet (περικεφαλαία) in bronze,
with a red horsehair crest seated on the dome. Every file below is built from
the same hand-authored helmet and crest paths, so they always match.

## Files

| File | What it is |
| --- | --- |
| `iliada.svg` | Main color mark, transparent background, 256×256. Installed as the `iliada` icon by `nix/modules/branding.nix`. |
| `iliada-icon.svg` | App / launcher icon: the mark on a deep navy squircle (superellipse n=5, inset for a soft shadow). |
| `iliada-mono.svg` | Single-color mark using `currentColor`. Legible down to 16 px. |
| `iliada-lockup.svg` | Mark plus "Iliada" wordmark, for light backgrounds. |
| `iliada-lockup-dark.svg` | Same lockup, for dark backgrounds. |
| `wallpaper/wine-dark-sea.svg` | The default wallpaper: the wine-dark sea at dusk, Troy on its hill (left), the Achaean ships (right). Rendered to a 3840 px PNG at build time (nix/modules/desktop.nix). |
| `logo.txt` | fastfetch ASCII art. `$1` is the crest color, `$2` the helmet color. |
| `fastfetch.jsonc` | fastfetch config that uses `logo.txt`. |
| `png/` | Raster exports: icon at 16 to 1024 px, mark and mono mark at 512 px, lockups at 1600 px wide. PNG sizes for the icon theme are built at install (`rsvg-convert`). |
| `tools/generate.py` | Regenerates all SVGs, PNGs and `logo.txt` (needs `cairosvg` and `pillow`). |
| `cosmic-icons/`, `apps/*/res/` | The app icons, drawn by `tools/app_icons.py`. |
| `iliada-icons/` | The Iliada style's own icons, bronze and red after the Greeks: an icon theme (`nix/modules/branding.nix`). Each app icon above needs one here too, or the build stops. |
| `dark-icons/` | The same icons for dark mode, as the icon theme `IliadaDark`: black tiles where the others are white, deeper colours. Drawn by `tools/app_icons.py`. |
| `maker-icons/` | Logos of apps offered before they are installed (`google-chrome.svg`, `makers/`), on the tile every icon has, so all are one size. Drawn by `tools/app_icons.py`. |
| `tools/app_icons.py` | Draws every app icon (needs nothing but Python). |

The wordmark is drawn as geometric outlines, so no font is needed.

## Palette

| Role | Hex |
| --- | --- |
| Bronze light | `#F6D38E` |
| Bronze mid | `#DDA34E` |
| Bronze shadow | `#A5671F` |
| Bronze sheen | `#FFF1CC` (35% opacity) |
| Crest light | `#EE5442` |
| Crest mid | `#CF3228` |
| Crest shadow | `#9E1F18` |
| Navy glow | `#22396A` |
| Navy | `#14254A` |
| Navy deep | `#0B1630` |
| Ink (wordmark on light) | `#18213A` |
| Paper (wordmark on dark) | `#F4EFE6` |

## Usage

* Use `iliada.svg` wherever the OS logo appears on its own; use `iliada-icon.svg`
  where a launcher or agora expects a filled tile. The named `iliada` icon in
  the icon theme is the tile (About, the greeter, the launcher).
* In every style but Iliada, app icons (Files, Settings, agora, Homer and the rest) do not use the
  helmet, bronze or Greek motifs. Each is a rounded tile in one plain colour
  with one familiar picture, such as a gear or a folder, so anyone knows what
  it is. No blur, readable from 16 to 512 px on light and dark backgrounds.
  Apps installed as `.app` bundles keep their own icon; only a plain square
  picture gets a soft rounded tile when `iliada-appd` exports it.
* Use `iliada-mono.svg` for tiny sizes, the boot splash, panel / tray icons and
  anywhere only one color is allowed. Set the color with CSS `color` (or the
  `color` attribute on the `<svg>`).
* Keep clear space around the mark of at least the crest's thickness on every side.
* Don't recolor the crest and helmet independently, stretch the mark, or add
  outlines or drop shadows to `iliada.svg`.
* After editing the geometry in `tools/generate.py`, run
  `python3 nix/branding/tools/generate.py` and commit the regenerated files.
