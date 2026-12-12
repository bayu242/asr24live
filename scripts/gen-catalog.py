#!/usr/bin/env python3
"""Generate `crates/asr24live-models/catalog.json` from transcribe.cpp's
`catalog/*.json` (migration plan: "Catalog: scripts/gen-catalog.py reads
~/repoClone/transcribe.cpp/catalog/*.json → one catalog.json … regenerate
when transcribe.cpp updates — no network needed to *list*").

The generated file is deterministic (no timestamps): re-running it on an
unchanged upstream produces a byte-identical result, so diffs only appear
when transcribe.cpp actually changes.

Per variant it keeps exactly what the Model library UI needs:

- identity: variant / display_name / family / params / published_repo
- `languages` + boolean `capabilities` (drives the row meta line)
- `files` — every quant download (quants + size_bytes)
- `pick`   — the row's file: the *smallest* quant (fastest download,
  what one row per variant downloads — user decision, Phase 8)

Rows are sorted by `params` descending, which reproduces the fig's row
order (whisper-large-v3-turbo → medium → small → base).

Usage:  python3 scripts/gen-catalog.py [src_dir] [dst_file]
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
DEFAULT_SRC = Path.home() / "repoClone/transcribe.cpp/catalog"
DEFAULT_DST = REPO / "crates/asr24live-models/catalog.json"

# The capability flags the UI may mention in a row's meta line.
CAP_KEYS = (
    "transcribe",
    "translate",
    "lang_detect",
    "timestamps",
    "streaming",
    "diarize",
    "batching",
)


def load_variant(path: Path) -> dict | None:
    doc = json.loads(path.read_text())
    downloads = doc.get("downloads") or []
    repo = doc.get("published_repo")
    if not downloads or not repo:
        return None  # benchmark profiles / unpublished entries

    caps = doc.get("capabilities") or {}
    entry = {
        "variant": doc["variant"],
        "display_name": doc.get("display_name") or doc["variant"],
        "family": doc.get("family") or "",
        "params": int(doc.get("params") or 0),
        "published_repo": repo,
        "languages": doc.get("languages") or [],
        "capabilities": {
            key: bool((caps.get(key) or {}).get("supported")) for key in CAP_KEYS
        },
        "files": [
            {
                "quant": d["quant"],
                "filename": d["filename"],
                "size_bytes": int(d["size_bytes"]),
            }
            for d in downloads
        ],
    }
    # The row's file = smallest quant (ties broken by quant name so the
    # choice is stable across regenerations).
    pick = min(downloads, key=lambda d: (int(d["size_bytes"]), d["quant"]))
    entry["pick"] = {
        "quant": pick["quant"],
        "filename": pick["filename"],
        "size_bytes": int(pick["size_bytes"]),
    }
    return entry


def main(argv: list[str]) -> int:
    src = Path(argv[1]) if len(argv) > 1 else DEFAULT_SRC
    dst = Path(argv[2]) if len(argv) > 2 else DEFAULT_DST
    if not src.is_dir():
        print(f"gen-catalog: catalog dir not found: {src}", file=sys.stderr)
        return 1

    variants = []
    for path in sorted(src.glob("*.json")):
        if path.name.startswith("_"):
            continue
        entry = load_variant(path)
        if entry is not None:
            variants.append(entry)

    # Params descending (fig row order), name ascending as the tie-break.
    variants.sort(key=lambda v: (-v["params"], v["variant"]))

    doc = {
        "schema": "asr24live-catalog-v1",
        "source": "transcribe.cpp/catalog",
        "variants": variants,
    }
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_text(json.dumps(doc, indent=2, ensure_ascii=False) + "\n")
    print(f"gen-catalog: {dst} — {len(variants)} variants")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
