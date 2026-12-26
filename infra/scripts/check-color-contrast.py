#!/usr/bin/env python3
"""Colour tokens the frontends DECLARE must meet WCAG 2.2 contrast.

The design tokens are the one place contrast can be checked mechanically: a
utility class such as `text-slate-400` has no known background until it is
rendered, but `--text-dim` on `--surface-raised` is a fixed pair.

Portal, Perlengkapan and `lib/ui` share one token source, so it is read once:

  * `lib/ui/styles/tema.css`     — the values, one block per theme (light, dark);
  * `lib/ui/tailwind-preset.js`  — the names, plus the scales that do not follow the theme;
  * `lib/ui/styles/komponen.css` — the focus outline.

Checked pairs (WCAG 2.2 SC 1.4.3 text >= 4.5:1, SC 1.4.11 UI components >= 3:1),
in EACH of the two themes:

  * every `--text-*`, `--state-*` and `--tautan` (link) against every opaque
    `--surface-*`, >= 4.5:1;
  * every text-capable colour token (`--slate-50`..`--slate-500`, and the 200-400
    shades of the status colours) against every opaque surface, >= 4.5:1. The 500
    status shades are fills (dots, bars, chart segments), not text;
  * the primary button: `--aksi-teks` on `--aksi` and on `--aksi-hover`, >= 4.5:1;
  * the focus outline (`--fokus`) against every opaque surface, >= 3:1;
  * the brass marker (`--kuningan`) and the main chart colour (`--grafik-utama`)
    against the page and the panel, >= 3:1.

Then, once:

  * both themes declare exactly the same set of tokens (a token only the dark theme
    defines silently keeps its dark value in the light theme);
  * white on `primary-600` and on `navy-800`, >= 4.5:1;
  * the `primary` scale is an exact alias of `navy` — one brand palette, and
    `primary` cannot drift into a colour nobody reviewed;
  * each app really uses the shared source: its Tailwind config loads the preset and
    its stylesheet imports `tema.css`. An app that stops doing so would be checked
    against values it does not have.

A pair that cannot be resolved (a token was renamed, a file moved) exits 2: a
derivation that finds nothing must not read as a pass.

    python3 infra/scripts/check-color-contrast.py             # check the tree
    python3 infra/scripts/check-color-contrast.py --self-test # prove it can fail

Standard library only: the ARC runner image has no PyYAML.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
APPS = ("portal", "perlengkapan")
PRESET = "lib/ui/tailwind-preset.js"
THEME_CSS = "lib/ui/styles/tema.css"
COMPONENT_CSS = "lib/ui/styles/komponen.css"
WHITE = "#ffffff"

HEX = r"#[0-9a-fA-F]{6}\b"
STATUS = ("success", "warning", "danger", "info")


def luminance(hex_colour: str) -> float:
    h = hex_colour.lstrip("#")
    channels = []
    for i in (0, 2, 4):
        c = int(h[i : i + 2], 16) / 255
        channels.append(c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4)
    r, g, b = channels
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a: str, b: str) -> float:
    la, lb = luminance(a), luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def braces(src: str, start: int) -> str:
    """The text between the `{` at `start` and its matching brace."""
    depth, i = 0, start
    while i < len(src):
        if src[i] == "{":
            depth += 1
        elif src[i] == "}":
            depth -= 1
            if depth == 0:
                break
        i += 1
    return src[start + 1 : i]


def scale(config_src: str, token: str) -> dict[str, str]:
    """`token: { 50: '#..', .. }` from the preset, keyed by shade."""
    m = re.search(rf"\b{re.escape(token)}:\s*\{{", config_src)
    if not m:
        raise LookupError(f"{PRESET} defines no `{token}` scale")
    return dict(
        re.findall(
            rf"['\"]?(\w+)['\"]?\s*:\s*['\"]({HEX})['\"]", braces(config_src, m.end() - 1)
        )
    )


def theme_blocks(css_src: str) -> dict[str, str]:
    """The body of the `[data-theme="dark"]` and `[data-theme="light"]` rules."""
    return {
        m.group(1): braces(css_src, m.end() - 1)
        for m in re.finditer(r"\[data-theme=\"(dark|light)\"\]\s*\{", css_src)
    }


def hex_tokens(block: str) -> dict[str, str]:
    return dict(re.findall(rf"(--[\w-]+)\s*:\s*({HEX})\s*;", block))


def rgb_tokens(block: str) -> dict[str, str]:
    """`--slate-300: 203 213 225;` -> {"--slate-300": "#cbd5e1"}."""
    return {
        name: "#{:02x}{:02x}{:02x}".format(int(r), int(g), int(b))
        for name, r, g, b in re.findall(
            r"(--[\w-]+)\s*:\s*(\d+)\s+(\d+)\s+(\d+)\s*;", block
        )
    }


def is_text_token(name: str) -> bool:
    """RGB tokens written as text: the neutrals up to 500, the status shades 200-400."""
    m = re.fullmatch(r"--([a-z]+)-(\d+)", name)
    if not m:
        return False
    family, shade = m.group(1), int(m.group(2))
    if family == "slate":
        return shade <= 500
    return family in STATUS and 200 <= shade <= 400


def check(root: Path) -> tuple[list[str], int]:
    """Return (problems, pairs_checked). Raises LookupError on an unresolved pair."""
    problems: list[str] = []
    pairs = 0

    def need(min_ratio: float, fg: str, bg: str, what: str) -> None:
        nonlocal pairs
        pairs += 1
        ratio = contrast(fg, bg)
        if ratio < min_ratio:
            problems.append(f"  {what} is {ratio:.2f}:1 ({fg} on {bg}), needs {min_ratio}:1")

    def read(rel: str) -> str:
        return (root / rel).read_text(encoding="utf-8")

    for app in APPS:
        pairs += 1
        config = read(f"antarmuka/{app}/tailwind.config.js")
        if not re.search(r"require\(['\"][^'\"]*lib/ui/tailwind-preset\.js['\"]\)", config):
            raise LookupError(f"{app}: tailwind.config.js does not load {PRESET}")
        css = read(f"antarmuka/{app}/styles/tailwind.css")
        if not re.search(r"@import ['\"][^'\"]*lib/ui/styles/tema\.css['\"]", css):
            raise LookupError(f"{app}: styles/tailwind.css does not import {THEME_CSS}")

    # The focus outline is one rule, and it takes its colour from the theme.
    if not re.search(
        r"\*:focus-visible\s*\{[^}]*?outline:[^;]*var\(--fokus\)", read(COMPONENT_CSS)
    ):
        raise LookupError(f"{COMPONENT_CSS}: no `*:focus-visible {{ outline: … var(--fokus) }}`")

    preset = read(PRESET)
    navy, primary = scale(preset, "navy"), scale(preset, "primary")
    if not navy or not primary:
        raise LookupError(f"{PRESET}: `navy` or `primary` has no hex shades")
    for shade, value in navy.items():
        pairs += 1
        if primary.get(shade, "").lower() != value.lower():
            problems.append(
                f"  primary-{shade} is {primary.get(shade)!r}, navy-{shade} "
                f"is {value!r} — `primary` is an alias of navy and must match"
            )
    need(4.5, WHITE, primary["600"], "white text on primary-600")
    need(4.5, WHITE, navy["800"], "white text on navy-800")

    blocks = theme_blocks(read(THEME_CSS))
    if set(blocks) != {"dark", "light"}:
        raise LookupError(
            f'{THEME_CSS}: need both a [data-theme="dark"] and a [data-theme="light"] '
            f"block, found {sorted(blocks)}"
        )
    for theme, body in sorted(blocks.items()):
        v, rgb = hex_tokens(body), rgb_tokens(body)

        def token(name: str) -> str:
            if name not in v:
                raise LookupError(f"{THEME_CSS} {theme}: no hex value for {name}")
            return v[name]

        surfaces = {k: c for k, c in v.items() if k.startswith("--surface-")}
        for name in ("--surface-base", "--surface-panel", "--surface-raised"):
            token(name)
        texts = {
            k: c for k, c in v.items() if k.startswith(("--text-", "--state-"))
        } | {"--tautan": token("--tautan")}
        if len(texts) < 5:
            raise LookupError(f"{THEME_CSS} {theme}: no --text-*/--state-* values")
        shades = {k: c for k, c in rgb.items() if is_text_token(k)}
        for family in ("slate", *STATUS):
            if not any(k.startswith(f"--{family}-") for k in shades):
                raise LookupError(f"{THEME_CSS} {theme}: no --{family}-* triplets")
        for fk, fc in sorted((texts | shades).items()):
            for sk, sc in sorted(surfaces.items()):
                need(4.5, fc, sc, f"[{theme}] {fk} on {sk}")
        for bg in ("--aksi", "--aksi-hover"):
            need(4.5, token("--aksi-teks"), token(bg), f"[{theme}] --aksi-teks on {bg}")
        for sk, sc in sorted(surfaces.items()):
            need(3.0, token("--fokus"), sc, f"[{theme}] focus outline --fokus on {sk}")
        for mark in ("--kuningan", "--grafik-utama"):
            for sk in ("--surface-base", "--surface-panel"):
                need(3.0, token(mark), token(sk), f"[{theme}] {mark} on {sk}")

    names = {t: set(re.findall(r"(--[\w-]+)\s*:", b)) for t, b in blocks.items()}
    for only, other in (("dark", "light"), ("light", "dark")):
        for name in sorted(names[only] - names[other]):
            pairs += 1
            problems.append(
                f"  {name} is declared in the {only} theme but not in the {other} "
                f"theme — it would keep the {only} value there"
            )
    return problems, pairs


def run(root: Path) -> int:
    try:
        problems, total = check(root)
    except (LookupError, FileNotFoundError) as e:
        print(f"FAIL: cannot resolve the contrast pairs — {e}", file=sys.stderr)
        return 2
    if problems:
        print(
            "Declared colour tokens below WCAG 2.2 contrast (text 4.5:1, UI 3:1):\n",
            file=sys.stderr,
        )
        print("\n".join(problems), file=sys.stderr)
        return 1
    print(f"OK: {total} declared colour pair(s), all meet contrast.")
    return 0


def self_test() -> int:
    import shutil
    import tempfile

    failures: list[str] = []

    def expect(name: str, got: int, want: int) -> None:
        if got != want:
            failures.append(f"{name}: exit {got}, want {want}")

    # The arithmetic first: known reference values.
    assert abs(contrast("#000000", "#ffffff") - 21.0) < 0.01
    assert abs(contrast("#777777", "#ffffff") - 4.48) < 0.02

    expect("the real tree passes", run(ROOT), 0)

    files = [PRESET, THEME_CSS, COMPONENT_CSS]
    for app in APPS:
        files += [f"antarmuka/{app}/tailwind.config.js", f"antarmuka/{app}/styles/tailwind.css"]

    with tempfile.TemporaryDirectory() as tmp:
        tmp_root = Path(tmp)
        for rel in files:
            (tmp_root / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / rel, tmp_root / rel)
        expect("copy of the tree passes", run(tmp_root), 0)

        def seeded(name: str, rel: str, pattern: str, new: str, want: int, after: str = "") -> None:
            """Replace the first match of `pattern` (past `after`) and expect exit `want`."""
            path = tmp_root / rel
            src = path.read_text(encoding="utf-8")
            cut = src.index(after) if after else 0
            changed, n = re.subn(pattern, new, src[cut:], count=1)
            assert n, f"self-test fixture drifted: {pattern!r} not in {rel}"
            path.write_text(src[:cut] + changed, encoding="utf-8")
            expect(name, run(tmp_root), want)
            shutil.copy(ROOT / rel, path)

        light = '[data-theme="light"] {'
        dark = '[data-theme="dark"] {'
        for theme, start in (("dark", dark), ("light", light)):
            surface = hex_tokens(theme_blocks((ROOT / THEME_CSS).read_text(encoding="utf-8"))[theme])[
                "--surface-base"
            ]
            seeded(
                f"[{theme}] a text token equal to its surface goes red",
                THEME_CSS, rf"--text-dim:\s*{HEX}", f"--text-dim: {surface}", 1, start,
            )
            seeded(
                f"[{theme}] an unreadable primary button goes red",
                THEME_CSS, rf"--aksi-teks:\s*{HEX}", "--aksi-teks: #8a8f98", 1, start,
            )
            seeded(
                f"[{theme}] a focus outline the colour of the page goes red",
                THEME_CSS, rf"--fokus:\s*{HEX}", f"--fokus: {surface}", 1, start,
            )
        seeded(
            "a pale light-theme neutral goes red",
            THEME_CSS, r"--slate-400: [\d ]+;", "--slate-400: 203 213 225;", 1, light,
        )
        seeded(
            "a token missing from the light theme goes red",
            THEME_CSS, r"--tinta: [\d ]+;", "", 1, light,
        )
        seeded(
            "primary drifting away from navy goes red",
            PRESET, r"600: '#486581'", "600: '#a0b4c8'", 1, "primary: {",
        )
        seeded(
            "a hard-coded focus outline goes to 2, not a pass",
            COMPONENT_CSS, r"var\(--fokus\)", "#ffffff", 2, "*:focus-visible",
        )
        seeded(
            "an app that drops the shared preset goes to 2",
            "antarmuka/portal/tailwind.config.js", r"tailwind-preset\.js", "lain.js", 2, "presets",
        )
        seeded(
            "an unresolvable pair goes to 2, not a pass",
            THEME_CSS, r"(?s).+", "/* empty */", 2,
        )

    if failures:
        print("SELF-TEST FAILED:\n  " + "\n  ".join(failures), file=sys.stderr)
        return 1
    print("SELF-TEST OK: the guard passes the tree and fails on each seeded defect.")
    return 0


if __name__ == "__main__":
    if "--self-test" in sys.argv[1:]:
        sys.exit(self_test())
    sys.exit(run(ROOT))
