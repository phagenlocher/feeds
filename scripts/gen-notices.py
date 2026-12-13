#!/usr/bin/env python3
"""Generate the third-party notices for the Rust dependency graph.

``python3 scripts/gen-notices.py``
    Writes ``THIRD-PARTY-NOTICES``: every Rust crate (via cargo-about), one
    ``name version — license`` line each, deduplicated and sorted.

Run through the ``notices`` just recipe.
"""

from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

COMPACT_HEADER = """\
Third-Party Notices
===================

This project is built with the third-party software listed below. This file is
generated — do not edit it by hand.

Regenerate it with:

    just notices

"""


def run(cmd: list[str], cwd: Path) -> str:
    return subprocess.run(
        cmd, cwd=cwd, check=True, capture_output=True, text=True
    ).stdout


def main() -> None:
    raw = run(["cargo", "about", "generate", "templates/about.hbs"], ROOT)
    crates: dict[tuple[str, str], str] = {}
    for line in raw.splitlines():
        if not line.startswith("- "):
            continue
        name_version, _, license = line[2:].partition(" — ")
        name, _, version = name_version.rpartition(" ")
        if name:
            crates[(name, version)] = license

    rust = ["Rust crates", "-----------", ""]
    rust += [
        f"- {name} {version} — {crates[(name, version)]}"
        for name, version in sorted(crates, key=lambda k: (k[0].lower(), k[1]))
    ]

    fonts = [
        "Bundled fonts",
        "-------------",
        "",
        "- Noto Sans Regular, Noto Sans Bold — SIL Open Font License 1.1",
        "  (license text: crates/feeds-app/assets/fonts/OFL.txt)",
    ]

    output = COMPACT_HEADER + "\n" + "\n".join(rust) + "\n\n" + "\n".join(fonts) + "\n"
    (ROOT / "THIRD-PARTY-NOTICES").write_text(output)
    print("wrote THIRD-PARTY-NOTICES")


if __name__ == "__main__":
    main()
