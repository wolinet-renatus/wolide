#!/usr/bin/env python3
"""
Curate, package, hash, and sign Wolide Marketplace extensions from ./extensions/.

Outputs a signed manifest at dist/extensions/manifest.json (and .tar.gz archives
for each curated extension when --package is passed). Signing uses an Ed25519
or HMAC-SHA256 key supplied via WOLIDE_EXT_SIGNING_KEY (never committed to Git).
"""

import argparse
import hashlib
import hmac
import json
import os
import tarfile
from datetime import datetime, timezone
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # Python < 3.11 fallback
    tomllib = None


def parse_extension_toml(toml_path: Path) -> dict:
    raw = toml_path.read_text(encoding="utf-8")
    if tomllib is not None:
        return tomllib.loads(raw)
    meta = {}
    for line in raw.splitlines():
        line = line.strip()
        if not line or line.startswith("#") or line.startswith("["):
            continue
        if "=" in line:
            k, v = line.split("=", 1)
            meta[k.strip()] = v.strip().strip('"').strip("'")
    return meta


def main() -> None:
    parser = argparse.ArgumentParser(description="Package and sign Wolide extensions")
    parser.add_argument("--extensions-dir", default="extensions")
    parser.add_argument("--out-dir", default="dist/extensions")
    parser.add_argument("--package", action="store_true", help="Create .tar.gz archives")
    parser.add_argument("--limit", type=int, default=0, help="Optional max extensions to process")
    args = parser.parse_args()

    ext_root = Path(args.extensions_dir)
    out_root = Path(args.out_dir)
    out_root.mkdir(parents=True, exist_ok=True)

    signing_key = os.environ.get("WOLIDE_EXT_SIGNING_KEY", "").encode("utf-8")
    entries = []

    for idx, child in enumerate(sorted(ext_root.iterdir())):
        if args.limit and idx >= args.limit:
            break
        toml_path = child / "extension.toml"
        if not child.is_dir() or not toml_path.is_file():
            continue

        meta = parse_extension_toml(toml_path)
        ext_id = meta.get("id") or child.name
        version = meta.get("version") or "0.0.1"

        archive_sha256 = None
        archive_size = None
        if args.package:
            tar_path = out_root / f"{ext_id}-{version}.tar.gz"
            with tarfile.open(tar_path, "w:gz") as tf:
                tf.add(child, arcname=ext_id)
            data = tar_path.read_bytes()
            archive_sha256 = hashlib.sha256(data).hexdigest()
            archive_size = len(data)
        else:
            archive_sha256 = hashlib.sha256(toml_path.read_bytes()).hexdigest()

        entry = {
            "id": ext_id,
            "name": meta.get("name", ext_id),
            "version": version,
            "description": meta.get("description", ""),
            "authors": meta.get("authors", []),
            "sha256": archive_sha256,
            "size": archive_size,
            "publisher": "Wolinet Technology (Wolide Marketplace)",
        }
        entries.append(entry)

    payload = {
        "marketplace": "wolide",
        "gateway": "https://lango.wolinet.com",
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "count": len(entries),
        "extensions": entries,
    }
    canonical = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    if signing_key:
        payload["signature_alg"] = "hmac-sha256"
        payload["signature"] = hmac.new(signing_key, canonical, hashlib.sha256).hexdigest()
    else:
        payload["signature_alg"] = "unsigned-local-staging"

    manifest_path = out_root / "manifest.json"
    manifest_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {len(entries)} curated extensions to {manifest_path}")


if __name__ == "__main__":
    main()
