# Copyright (C) 2026 Alperen Çetin (xacnio)
# SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0
"""Checks the store texts in docs/store/*.md against their limits.

A field is a bold label with its limit in brackets, followed by a ```text block:
`**Name** [30]` (characters), `**Features** [20 lines, 200 each]`, `**Search terms** [7 terms, 30 each]`.
"""

import re
import sys
from pathlib import Path

DOCS = Path(__file__).resolve().parents[2] / "docs" / "store"
FIELD = re.compile(r"^\*\*([^*\n]+)\*\* \[(\d+)(?: (?:lines|terms), (\d+) each)?\]\s*\n+```text\n(.*?)\n```", re.M | re.S)


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    problems = 0
    for doc in sorted(DOCS.glob("*.md")):
        section = ""
        text = doc.read_text(encoding="utf-8")
        headings = [(match.start(), match.group(1)) for match in re.finditer(r"^## (.+)$", text, re.M)]
        for match in FIELD.finditer(text):
            section = next((name for start, name in reversed(headings) if start < match.start()), "")
            label, limit, each, body = match.group(1), int(match.group(2)), match.group(3), match.group(4)
            where = f"{doc.name} · {section} · {label}"
            if each:
                lines = [line for line in body.split("\n") if line.strip()]
                long = [line for line in lines if len(line) > int(each)]
                ok = len(lines) <= limit and not long
                print(f"{'ok ' if ok else 'BAD'} {where}: {len(lines)}/{limit} lines, longest {max(map(len, lines))}/{each}")
            else:
                ok = len(body) <= limit
                print(f"{'ok ' if ok else 'BAD'} {where}: {len(body)}/{limit}")
            problems += not ok
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
