#!/usr/bin/env python3
"""Checks the workflow comparison of release-plan.py against PyYAML. A developer tool, NOT run by CI.

release-plan.py reads release.yml with a line scanner (the ARC runner image ships a bare Python, and
check-guard-imports-are-stdlib.py forbids a CI script from importing PyYAML). A scanner can cut data a parser
would keep, so this probe holds it to a parser's answer:

  * the structural lines of every workflow of this repository, and of a seeded sample of hostile quoting
    (escaped quotes, quoted lines that continue, `''`, block scalars with `#` and trailing spaces), must load to
    the SAME DATA as the original text; so must the canonical (re-indented) lines of the same documents;
  * a backslash-space at the end of a quoted line is a different string from a backslash-newline;
  * an indentation indicator (`run: |2`) makes a shift of the content alone a different string.

Run it after touching `_scan_line`, `_structural` or `canonical_lines` in release-plan.py:

    python3 infra/scripts/release_plan_pyyaml_probe.py        (needs PyYAML; exits 2 without it)

Not a `test_*.py` and not wired to a workflow on purpose: a CI step would import PyYAML and fail on the runner.
The stdlib-only tests in test_release_plan.py are what CI runs.
"""
from __future__ import annotations

import importlib.util
import random
import sys
from pathlib import Path

try:
    import yaml
except ModuleNotFoundError:
    print("PyYAML is not installed: this probe needs it (pip install pyyaml)", file=sys.stderr)
    raise SystemExit(2)

ROOT = Path(__file__).resolve().parents[2]
_spec = importlib.util.spec_from_file_location("release_plan", ROOT / "infra" / "scripts" / "release-plan.py")
rp = importlib.util.module_from_spec(_spec)
sys.modules["release_plan"] = rp
_spec.loader.exec_module(rp)  # type: ignore[union-attr]

WORDS = ["a", "b # c", "x#y", "sed -i s/65/30/ f", "# lead", "it's", 'say "hi"', "tail #", "p \\ q", "\\", " # "]


def dq(t: str) -> str:
    return '"' + t.replace("\\", "\\\\").replace('"', '\\"') + '"'


def sq(t: str) -> str:
    return "'" + t.replace("'", "''") + "'"


def generated_documents(rng: random.Random, count: int) -> list[str]:
    def scalar(indent: int) -> str:
        kind, w, w2 = rng.choice(["dq", "sq", "plain", "dqml", "sqml", "block", "flow"]), rng.choice(WORDS), rng.choice(WORDS)
        pad = " " * (indent + 2)
        return {
            "dq": lambda: dq(w + " " + w2),
            "sq": lambda: sq(w + " " + w2),
            "plain": lambda: rng.choice(["plain", "50%", "a:b"]),
            "dqml": lambda: dq(w + " " + w2)[:-1] + "\n" + pad + dq(w2 + " # z")[1:],
            "sqml": lambda: sq(w + " " + w2)[:-1] + "\n" + pad + sq(w2 + " # z")[1:],
            "block": lambda: "|\n" + pad + "line # one " + w + "  \n\n" + pad + "  indented # two\n" + pad + "end",
            "flow": lambda: "[" + dq(w) + ", " + sq(w2) + ", x]",
        }[kind]()

    def build(depth: int = 0, indent: int = 0) -> list[str]:
        lines: list[str] = []
        for k in range(rng.randint(1, 4)):
            key = rng.choice(["a", "run", "with", "if", "needs"]) + str(k)
            if depth < 2 and rng.random() < 0.35:
                lines += [" " * indent + key + ":" + rng.choice(["", "  # note"])] + build(depth + 1, indent + 2)
            else:
                sc = scalar(indent)
                tail = "" if sc.startswith("|") else rng.choice(["", "  # note", " # it's \"x\""])
                lines.append(" " * indent + key + ": " + sc + tail)
            if rng.random() < 0.2:
                lines.append(rng.choice(["", "  # whole line", "# top"]))
        return lines

    return ["\n".join(build()) + "\n" for _ in range(count)]


FIXED = [
    'a: "echo \\"x # y\\"; n 30"  # c\nb: 1\n',
    'a: "one\n  # two 30"  # c\nb: 1\n',
    "a: 'it''s # x 30'  # c\nb: 1\n",
    'a: "back \\\\"  # a real comment\nb: "q # r"\n',
    'a: "line \\\n  # still the value"\nb: 1\n',
    "a: |\n  keep # this  \n\n    and this\nb: 1 # but not this\n",
    'a: ["x # y", \'p # q\', z]  # c\n',
]


def main() -> int:
    problems: list[str] = []
    texts = [p.read_text(encoding="utf-8") for p in sorted((ROOT / ".github" / "workflows").glob("*.yml"))]
    texts += FIXED + generated_documents(random.Random(20261216), 2000)
    checked = 0
    for text in texts:
        try:
            original = yaml.safe_load(text)
        except yaml.YAMLError:
            continue
        for name, lines in (("structural", rp.structural_lines(text)), ("canonical", rp.canonical_lines(text))):
            if lines is None:
                problems.append(f"{name}: the scanner gave up on a valid document:\n{text}")
            elif yaml.safe_load("\n".join(lines) + "\n") != original:
                problems.append(f"{name}: the data changed:\n--- original\n{text}--- lines\n" + "\n".join(lines))
        checked += 1

    # what the fingerprint must tell apart, and the strings YAML really reads
    def value(doc: str) -> str:
        return yaml.safe_load(doc)["run"]

    joined, spaced = 'run: "some\\\n  dir"\n', 'run: "some\\ \n  dir"\n'
    if (value(joined), value(spaced)) != ("somedir", "some  dir"):
        problems.append(f"escaped space: YAML reads {value(joined)!r} and {value(spaced)!r}")
    if rp.canonical_lines(joined) == rp.canonical_lines(spaced):
        problems.append("escaped space: the two documents have the same canonical lines")
    base, shifted = "run: |2\n    cat <<EOF\n    EOF\n", "run: |2\n      cat <<EOF\n      EOF\n"
    if value(base) == value(shifted) or rp.canonical_lines(base) == rp.canonical_lines(shifted):
        problems.append("explicit indentation: a shift of the content alone is not seen")
    whole = "".join("  " + ln + "\n" for ln in base.splitlines())
    if rp.canonical_lines(base) != rp.canonical_lines(whole):
        problems.append("explicit indentation: a shift of the whole document changed the lines")

    for p in problems[:5]:
        print("FAIL:", p)
    print(f"{checked} documents checked, {len(problems)} problem(s)")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
