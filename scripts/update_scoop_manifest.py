#!/usr/bin/env python3
"""Update the Scoop manifest for a published GitHub release."""

import json
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) not in (4, 5):
        print(
            "usage: update_scoop_manifest.py MANIFEST VERSION SHA256 [REPO]",
            file=sys.stderr,
        )
        return 2
    manifest_path = Path(sys.argv[1])
    version = sys.argv[2]
    sha256 = sys.argv[3]
    repo = sys.argv[4] if len(sys.argv) == 5 else "leni8ec/token-trigger"
    name = f"token-trigger-v{version}-x86_64-pc-windows-msvc"
    data = json.loads(manifest_path.read_text(encoding="utf-8"))
    data["version"] = version
    architecture = data.setdefault("architecture", {})
    asset = architecture.setdefault("64bit", {})
    asset["url"] = f"https://github.com/{repo}/releases/download/v{version}/{name}.zip"
    asset["hash"] = sha256
    asset["extract_dir"] = name
    manifest_path.write_text(
        json.dumps(data, indent=4, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
