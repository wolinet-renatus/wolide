#!/usr/bin/env bash
set -euo pipefail

# Publish Wolide release binaries and manifest to Cloudflare R2 using pure
# Python 3 stdlib SigV4 (no awscli dependency required).
#
# Reads credentials from environment variables or .r2.local.env (never committed).
# Supported env vars:
#   R2_ENDPOINT or R2_ENDPOINT_URL (or derived from R2_ACCOUNT_ID)
#   R2_ACCESS_KEY_ID
#   R2_SECRET_ACCESS_KEY
#   R2_BUCKET            (default: wolinetai)
#   WOLIDE_RELEASE_BASE  (default: https://releases.wolinet.com/wolide)
#   WOLIDE_CHANNEL       (default: stable)
#   WOLIDE_VERSION       (default: 0.1.0)
#   ARTIFACTS_DIR        (default: dist/release)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ -f "${REPO_ROOT}/.r2.local.env" ]]; then
  set -a
  # shellcheck disable=SC1091
  source "${REPO_ROOT}/.r2.local.env"
  set +a
fi

R2_ENDPOINT_RESOLVED="${R2_ENDPOINT_URL:-${R2_ENDPOINT:-}}"
if [[ -z "${R2_ENDPOINT_RESOLVED}" && -n "${R2_ACCOUNT_ID:-}" ]]; then
  R2_ENDPOINT_RESOLVED="https://${R2_ACCOUNT_ID}.r2.cloudflarestorage.com"
fi

: "${R2_ENDPOINT_RESOLVED:?R2_ENDPOINT, R2_ENDPOINT_URL, or R2_ACCOUNT_ID is required}"
: "${R2_ACCESS_KEY_ID:?R2_ACCESS_KEY_ID is required}"
: "${R2_SECRET_ACCESS_KEY:?R2_SECRET_ACCESS_KEY is required}"

R2_BUCKET="${R2_BUCKET:-wolinetai}"
WOLIDE_RELEASE_BASE="${WOLIDE_RELEASE_BASE:-https://releases.wolinet.com/wolide}"
WOLIDE_CHANNEL="${WOLIDE_CHANNEL:-stable}"
WOLIDE_VERSION="${WOLIDE_VERSION:-1.0.1}"
ARTIFACTS_DIR="${ARTIFACTS_DIR:-${REPO_ROOT}/dist/release}"

if [[ ! -d "${ARTIFACTS_DIR}" ]]; then
  echo "Artifacts directory not found: ${ARTIFACTS_DIR}" >&2
  exit 1
fi

export R2_ENDPOINT_RESOLVED R2_ACCESS_KEY_ID R2_SECRET_ACCESS_KEY R2_BUCKET WOLIDE_RELEASE_BASE WOLIDE_CHANNEL WOLIDE_VERSION ARTIFACTS_DIR

python3 - <<'PY'
import datetime
import hashlib
import hmac
import http.client
import json
import os
import pathlib
import urllib.parse

endpoint = os.environ["R2_ENDPOINT_RESOLVED"].rstrip("/")
ak = os.environ["R2_ACCESS_KEY_ID"]
sk = os.environ["R2_SECRET_ACCESS_KEY"]
bucket = os.environ["R2_BUCKET"]
base_url = os.environ["WOLIDE_RELEASE_BASE"].rstrip("/")
channel = os.environ["WOLIDE_CHANNEL"]
version = os.environ["WOLIDE_VERSION"]
artifacts_dir = pathlib.Path(os.environ["ARTIFACTS_DIR"])

parsed = urllib.parse.urlparse(endpoint)
host = parsed.netloc


def sign(k: bytes, m: str) -> bytes:
    return hmac.new(k, m.encode("utf-8"), hashlib.sha256).digest()


def signing_key(secret: str, ds: str) -> bytes:
    return sign(
        sign(sign(sign(("AWS4" + secret).encode("utf-8"), ds), "auto"), "s3"),
        "aws4_request",
    )


def upload(local_path: pathlib.Path, key: str, content_type: str = "application/octet-stream", cache_control: str | None = None) -> tuple[int, str]:
    uri = f"/{bucket}/{urllib.parse.quote(key, safe='/-_.~')}"
    h = hashlib.sha256()
    size = local_path.stat().st_size
    with local_path.open("rb") as fh:
        while chunk := fh.read(4 * 1024 * 1024):
            h.update(chunk)
    payload_hash = h.hexdigest()

    now = datetime.datetime.now(datetime.timezone.utc)
    amz, ds = now.strftime("%Y%m%dT%H%M%SZ"), now.strftime("%Y%m%d")
    ch = f"host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz}\n"
    sh = "host;x-amz-content-sha256;x-amz-date"
    cr = "\n".join(["PUT", uri, "", ch, sh, payload_hash])
    scope = f"{ds}/auto/s3/aws4_request"
    sts = "\n".join(["AWS4-HMAC-SHA256", amz, scope, hashlib.sha256(cr.encode("utf-8")).hexdigest()])
    sig = hmac.new(signing_key(sk, ds), sts.encode("utf-8"), hashlib.sha256).hexdigest()
    auth = f"AWS4-HMAC-SHA256 Credential={ak}/{scope}, SignedHeaders={sh}, Signature={sig}"

    conn = http.client.HTTPSConnection(host, timeout=600)
    conn.putrequest("PUT", uri)
    conn.putheader("Host", host)
    conn.putheader("Content-Length", str(size))
    conn.putheader("Content-Type", content_type)
    if cache_control:
        conn.putheader("Cache-Control", cache_control)
    conn.putheader("x-amz-date", amz)
    conn.putheader("x-amz-content-sha256", payload_hash)
    conn.putheader("Authorization", auth)
    conn.endheaders()

    with local_path.open("rb") as fh:
        while chunk := fh.read(4 * 1024 * 1024):
            conn.send(chunk)

    resp = conn.getresponse()
    body = resp.read()
    conn.close()
    if resp.status not in (200, 201, 204):
        raise RuntimeError(f"Upload failed for {key}: http={resp.status} {body.decode('utf-8', 'ignore')}")
    print(f"  uploaded s3://{bucket}/{key} ({size / (1024 * 1024):.2f} MiB)")
    return size, payload_hash


# Upload release packages (.dmg, .exe, .tar.gz, .zip) — skip unpacked .app folders and latest.json.
allowed_exts = {".dmg", ".exe", ".msi", ".tar.gz", ".gz", ".zip", ".deb", ".AppImage"}
assets = []
for file_path in sorted(artifacts_dir.iterdir()):
    if not file_path.is_file() or file_path.name == "latest.json":
        continue
    if not any(file_path.name.endswith(ext) for ext in allowed_exts):
        continue
    key = f"wolide/{channel}/{version}/{file_path.name}"
    size, sha256 = upload(file_path, key)
    assets.append({
        "path": file_path.name,
        "url": f"{base_url}/{channel}/{version}/{file_path.name}",
        "size": size,
        "sha256": sha256,
    })

if not assets:
    raise RuntimeError(f"No release installer archives found in {artifacts_dir}")

# Merge with existing assets in latest.json when publishing additional platforms
# for the same version (e.g. a Linux-only follow-up build) so earlier platforms stay listed.
merged_by_path: dict[str, dict] = {}
try:
    import urllib.request
    existing_url = f"{base_url}/{channel}/latest.json"
    req = urllib.request.Request(existing_url, headers={"User-Agent": "Wolide-R2-Publisher/1.0"})
    with urllib.request.urlopen(req, timeout=15) as resp:
        if resp.status == 200:
            prev = json.loads(resp.read().decode("utf-8"))
            if prev.get("version") == version and isinstance(prev.get("assets"), list):
                for item in prev["assets"]:
                    if isinstance(item, dict) and item.get("path"):
                        merged_by_path[item["path"]] = item
except Exception as exc:
    print(f"  note: could not read previous manifest for merge ({exc}); writing fresh manifest")

for asset in assets:
    merged_by_path[asset["path"]] = asset

final_assets = [merged_by_path[k] for k in sorted(merged_by_path.keys())]

manifest_path = artifacts_dir / "latest.json"
manifest = {
    "product": "wolide",
    "channel": channel,
    "version": version,
    "published_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
    "assets": final_assets,
}
manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
upload(manifest_path, f"wolide/{channel}/latest.json", content_type="application/json", cache_control="no-cache")
if channel == "stable":
    upload(manifest_path, "wolide/latest.json", content_type="application/json", cache_control="no-cache")
print(f"Published Wolide {version} ({channel}) to s3://{bucket}/wolide/{channel}/")
PY
