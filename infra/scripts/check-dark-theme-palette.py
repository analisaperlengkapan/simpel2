#!/usr/bin/env python3
"""Portal, Perlengkapan and `lib/ui` have two themes (light by default, dark on request).
Classes that do not follow the theme are bugs there.

Every colour comes from the shared tokens in `lib/ui/styles/tema.css`, named by
`lib/ui/tailwind-preset.js`. Flagged:

  * the solid light shades (`bg-white`, `text-gray-700`, ...) — they ignore the theme;
  * any other family Tailwind ships (`bg-blue-100`, `text-red-600`, ...): it exists, so it
    renders, but it is neither themed nor checked for contrast. Neutral = `slate`,
    status = `success`/`warning`/`danger`/`info`;
  * translucent WHITE (`bg-white/5`, `border-white/10`, ...) — white at low alpha is the
    hairline/overlay of a DARK surface; on the light theme it is invisible. The theme token
    `tinta` is white in the dark theme and navy in the light one: write `bg-tinta/5`;
  * in the shared chart primitives (`lib/ui/src/components/charts`), SOLID white text or fill
    (`text-white`, `fill-white`): the numbers a chart prints sit on the page surface, which is
    white in the light theme. Write `text-slate-50` / `fill-slate-50`;
  * a themed status shade used as a SOLID fill under a fixed text colour (`bg-warning-400
    text-navy-900`): the light theme darkens the 200-400 shades so they work as TEXT on white,
    which leaves a dark fill under dark text (1.6:1). A fill with a label on it is a component
    class (`tombol-utama`, `lencana-*`) or a 600+ status shade.

A screen written against Tailwind's light defaults does not merely look inconsistent.
Measured on staging, 2026-08-29, when Perlengkapan was dark only:

  * `/admin/roles` drew four solid white cards on the navy page, and its `<h1>`
    was `text-gray-900` on that navy: a near-black heading no one could read.
  * `/admin/templates` did the same, and its template names had no colour class
    at all, so they inherited the app's light body colour onto a white panel
    and vanished.
  * `/pengelolaan/pemakaian/buat` and `/pengelolaan/penghapusan/buat` are white
    forms whose `<select>` elements carried NEITHER a background NOR a text
    colour — the browser default background with an inherited light text is an
    empty-looking control that in fact has a value selected.

None of that fails a build. `notifikasi/inbox.rs` recorded the same failure from
an earlier round, and its comment did not stop the next four.

Deliberate exceptions carry their reason here, not a blanket suppression:

  * `pages/bank_aset/qrcode_page.rs` — a preview of a label sheet that will be
    printed on paper. It has to be the colour of the print, so darkening it
    would make the preview lie.

Exit 0 clean, 1 on findings. Stdlib only — the ARC runner image has no PyYAML.
"""

import re
import sys
from pathlib import Path

ROOTS = ["antarmuka/perlengkapan/src", "antarmuka/portal/src", "lib/ui/src"]

# Path → why the light palette is correct there.
ALLOWED = {
    "antarmuka/perlengkapan/src/pages/bank_aset/qrcode_page.rs": "pratinjau lembar label yang dicetak di atas kertas",
}

# `bg-white` only when solid — `bg-white/10` is an alpha tint on a dark
# surface and is exactly what the converted screens use.
LIGHT = re.compile(
    r"(?<![\w:/\[-])("
    r"bg-white(?![\w/\[-])"
    r"|(?:hover:|focus:|active:)?bg-gray-\d{2,3}"
    r"|text-gray-\d{2,3}"
    r"|border-gray-\d{2,3}"
    r"|divide-gray-\d{2,3}"
    r")(?![\w/\[-])"
)

# Families Tailwind ships that the design system does not use (`gray` is in LIGHT above).
RAW_FAMILY = re.compile(
    r"(?<![\w-])((?:[a-z0-9-]+:)*"
    r"(?:bg|border(?:-[trblxy])?|divide|ring|from|via|to|text|placeholder|shadow|outline|fill|stroke|accent|caret|decoration)"
    r"-(?:zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo"
    r"|violet|purple|fuchsia|pink|rose)-\d{2,3})(?!\w)"
)

# Translucent white in any utility, with any variant prefix (`hover:`, `group-hover:`, `md:` ...).
WHITE_ALPHA = re.compile(
    r"(?<![\w-])((?:[a-z0-9-]+:)*"
    r"(?:bg|border(?:-[trblxy])?|divide|ring|from|via|to|text|placeholder|shadow|outline|fill|stroke|decoration)"
    r"-white/)"
)

# Chart primitives: drawn on the page surface.
CHART_DIRS = ["lib/ui/src/components/charts"]
CHART_SOLID_WHITE = re.compile(r"(?<![\w:/\[-])(?:text|fill|stroke)-white(?![\w/\[-])")

# A solid fill whose colour the light theme changes, on the same line as a text colour that it does
# not: `bg-warning-400 ... text-navy-900`. Decorative dots/bars carry no `text-` and are not flagged.
THEMED_SOLID_FILL = re.compile(
    r"(?<![\w:/\[-])(?:hover:|focus:|active:|group-hover:)?"
    r"bg-(?:success|warning|danger|info)-[234]00(?![\w/\[-])"
)
FIXED_TEXT = re.compile(r"(?<![\w:/\[-])text-(?:navy-\d{3}|white|black|slate-950)(?![\w/\[-])")

STRING = re.compile(r'"(?:\\.|[^"\\])*"')


def strip_comments(src: str) -> str:
    """Drop // and /* */ comments but keep string literals.

    A guard that reads its subject matter out of a comment has been three
    separate bugs in this repo; the files this one scans document their own
    history in prose that names the very classes being banned.
    """
    out, i, n = [], 0, len(src)
    while i < n:
        if src[i] == '"':
            m = STRING.match(src, i)
            if m:
                out.append(m.group(0))
                i = m.end()
                continue
            out.append(src[i])
            i += 1
        elif src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif src.startswith("/*", i):
            j = src.find("*/", i + 2)
            j = n if j < 0 else j + 2
            out.append("".join(c if c == "\n" else " " for c in src[i:j]))
            i = j
        else:
            out.append(src[i])
            i += 1
    return "".join(out)


def main() -> int:
    repo = Path(__file__).resolve().parents[2]
    scanned, total = 0, 0
    for root in ROOTS:
        base = repo / root
        if not base.is_dir():
            print(f"::error::guard scope {root} does not exist", file=sys.stderr)
            return 1
        for path in sorted(base.rglob("*.rs")):
            rel = path.relative_to(repo).as_posix()
            if rel in ALLOWED:
                continue
            scanned += 1
            src = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
            for i, line in enumerate(src.splitlines(), 1):
                for m in LIGHT.finditer(line):
                    print(f"{rel}:{i}  {m.group(1)}")
                    total += 1
                for m in RAW_FAMILY.finditer(line):
                    print(f"{rel}:{i}  {m.group(1)}  (not a SIMPEL token)")
                    total += 1
                for m in WHITE_ALPHA.finditer(line):
                    print(f"{rel}:{i}  {m.group(1)}…  (use the `tinta` token)")
                    total += 1
                if THEMED_SOLID_FILL.search(line) and FIXED_TEXT.search(line):
                    print(
                        f"{rel}:{i}  themed status shade as a solid fill under fixed text "
                        f"(use a component class or a 600+ shade)"
                    )
                    total += 1

    for rel_dir in CHART_DIRS:
        charts = repo / rel_dir
        if not charts.is_dir():
            print(f"::error::guard scope {rel_dir} does not exist", file=sys.stderr)
            return 1
        for path in sorted(charts.rglob("*.rs")):
            scanned += 1
            src = strip_comments(path.read_text(encoding="utf-8", errors="replace"))
            for i, line in enumerate(src.splitlines(), 1):
                for m in CHART_SOLID_WHITE.finditer(line):
                    print(
                        f"{path.relative_to(repo)}:{i}  {m.group(0)}  "
                        f"(chart values must follow the theme: use slate-50)"
                    )
                    total += 1

    if not scanned:
        print(
            "check-dark-theme-palette: scanned ZERO files — the scope is broken, "
            "not the repo.",
            file=sys.stderr,
        )
        return 1

    if total:
        print(
            f"\n{total} class(es) that do not follow the theme in a frontend with two themes.\n"
            f"Use the shared tokens: bg-surface-panel, border-garis, text-slate-50/300/400/500,\n"
            f"success/warning/danger/info. Translucent white (`bg-white/10`) is invisible on the\n"
            f"light theme: write `bg-tinta/10`.\n"
            f"If a screen genuinely must be light (a print preview), add it to\n"
            f"ALLOWED in this script WITH its reason.",
            file=sys.stderr,
        )
        return 1

    print(
        f"check-dark-theme-palette: {scanned} files, no light-palette class "
        f"({len(ALLOWED)} documented exception)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
