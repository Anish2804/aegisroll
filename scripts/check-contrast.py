#!/usr/bin/env python3
"""WCAG 2.2 contrast check for docs/design/tokens.css.

Checks every text-like token against the theme's background and surfaces. Exits non-zero if
any pair used for text falls below 4.5:1 (AA normal text) or any non-text indicator
(form-control border, focus ring) falls below 3:1 (AA non-text, SC 1.4.11).
Usage: scripts/check-contrast.py [--markdown]
"""
import re
import sys
from pathlib import Path

CSS = Path(__file__).resolve().parent.parent / "docs/design/tokens.css"
TEXT = ["text", "text-muted", "text-subtle", "accent"] + [
    f"state-{s}" for s in "submitted preconfirmed soft posted proven finalized reorged slashed".split()
]
NONTEXT = ["focus-ring", "border-input"]
BACKGROUNDS = ["bg", "surface-1", "surface-2", "surface-3"]


def themes(css: str) -> dict:
    out = {}
    for name, sel in (("dark", r'\[data-theme="dark"\]'), ("light", r'\[data-theme="light"\]')):
        block = re.search(sel + r"\s*\{(.*?)\n\}", css, re.S).group(1)
        out[name] = dict(re.findall(r"--([a-z0-9-]+):\s*(#[0-9a-fA-F]{6})\s*;", block))
    return out


def lum(hex_: str) -> float:
    def ch(c: int) -> float:
        c = c / 255
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (int(hex_[i : i + 2], 16) for i in (1, 3, 5))
    return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)


def ratio(a: str, b: str) -> float:
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def main() -> int:
    md = "--markdown" in sys.argv
    failures = 0
    for theme, t in themes(CSS.read_text()).items():
        if md:
            print(f"\n**{theme}** (min ratio across {', '.join(BACKGROUNDS)})\n")
            print("| token | min ratio | requirement | pass |\n|---|---|---|---|")
        for tok, need in [(x, 4.5) for x in TEXT] + [(x, 3.0) for x in NONTEXT]:
            r = min(ratio(t[tok], t[bg]) for bg in BACKGROUNDS)
            ok = r >= need
            failures += not ok
            if md:
                print(f"| `--{tok}` | {r:.2f}:1 | ≥{need}:1 | {'✅' if ok else '❌'} |")
            elif not ok:
                print(f"FAIL {theme} --{tok}: {r:.2f}:1 < {need}:1")
    if not md:
        print("contrast check:", "OK" if failures == 0 else f"{failures} failure(s)")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
