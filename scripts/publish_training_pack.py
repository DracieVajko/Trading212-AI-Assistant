"""Publish a training pack into a private repository (author side).

Usage:
  py -3.12 scripts/publish_training_pack.py --pack training_pack/training_pack_2026-12-02.zip --repo ../portfolio-training-pack --version 2026-12-02 --yes

The private repo only stores packs and a latest.json pointer. Customers get
read access after payment; revoking access revokes the license.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", required=True)
    parser.add_argument("--repo", required=True, help="Local clone of the private pack repo.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--yes", action="store_true", help="Actually commit and push.")
    parser.add_argument("--no-push", action="store_true")
    args = parser.parse_args(argv)

    pack = Path(args.pack)
    if not pack.is_file():
        print(f"pack not found: {pack}")
        return 1
    repo = Path(args.repo)
    if not (repo / ".git").exists():
        print(f"not a git repository: {repo}")
        return 1

    packs_dir = repo / "packs"
    packs_dir.mkdir(parents=True, exist_ok=True)
    target = packs_dir / f"training_pack_{args.version}.zip"
    shutil.copy2(pack, target)

    latest = {
        "version": args.version,
        "file": f"packs/{target.name}",
        "sha256": _sha256(target),
        "published_at": datetime.now(timezone.utc).isoformat(),
    }
    (repo / "latest.json").write_text(json.dumps(latest, indent=2), encoding="utf-8")

    if not args.yes:
        print(f"dry-run: copied to {target}; re-run with --yes to commit/push")
        return 0

    subprocess.run(["git", "add", "packs", "latest.json"], cwd=repo, check=True)
    subprocess.run(
        ["git", "commit", "-m", f"pack: {args.version}"], cwd=repo, check=True
    )
    if not args.no_push:
        subprocess.run(["git", "push"], cwd=repo, check=True)
    print(f"published {args.version} to {repo}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
