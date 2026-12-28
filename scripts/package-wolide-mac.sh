#!/usr/bin/env bash
set -euo pipefail

# Package the built Wolide macOS release binary into a stripped, signed
# Wolide.app bundle and compressed .dmg under dist/release/.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

VERSION="${WOLIDE_VERSION:-0.1.0}"
ARCH="${WOLIDE_ARCH:-x86_64}"
SRC_BIN="${WOLIDE_SRC_BIN:-${REPO_ROOT}/target/release/wolide}"
OUT_DIR="${REPO_ROOT}/dist/release"
APP_DIR="${OUT_DIR}/Wolide.app"
DMG_PATH="${OUT_DIR}/Wolide-${VERSION}-${ARCH}.dmg"
ICNS_SRC="${REPO_ROOT}/assets/branding/wolide/Wolide.icns"

if [[ ! -f "${SRC_BIN}" ]]; then
  echo "Source binary not found: ${SRC_BIN}" >&2
  exit 1
fi

rm -rf "${APP_DIR}" "${DMG_PATH}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

echo "Copying and stripping release binary..."
cp "${SRC_BIN}" "${APP_DIR}/Contents/MacOS/Wolide"
chmod +x "${APP_DIR}/Contents/MacOS/Wolide"
strip -x "${APP_DIR}/Contents/MacOS/Wolide"

if [[ -f "${ICNS_SRC}" ]]; then
  cp "${ICNS_SRC}" "${APP_DIR}/Contents/Resources/Wolide.icns"
fi

cat > "${APP_DIR}/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Wolide</string>
  <key>CFBundleExecutable</key>
  <string>Wolide</string>
  <key>CFBundleIconFile</key>
  <string>Wolide</string>
  <key>CFBundleIdentifier</key>
  <string>com.wolinet.wolide</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Wolide</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>com.wolinet.wolide</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>wolide</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

ENTITLEMENTS="${REPO_ROOT}/crates/wolide/resources/zed.entitlements"
SIGN_ID="${APPLE_SIGNING_IDENTITY:--}"

if [[ "${SIGN_ID}" != "-" ]]; then
  echo "Signing Wolide.app with Developer ID (${SIGN_ID}) and hardened runtime..."
  codesign --force --options runtime --timestamp --entitlements "${ENTITLEMENTS}" --sign "${SIGN_ID}" "${APP_DIR}/Contents/MacOS/Wolide"
  codesign --force --options runtime --timestamp --entitlements "${ENTITLEMENTS}" --sign "${SIGN_ID}" "${APP_DIR}"
else
  echo "Ad-hoc signing Wolide.app cleanly (supports System Settings -> Privacy & Security -> Open Anyway without Terminal)..."
  codesign --force --entitlements "${ENTITLEMENTS}" --sign - "${APP_DIR}/Contents/MacOS/Wolide"
  codesign --force --entitlements "${ENTITLEMENTS}" --sign - "${APP_DIR}"
fi
codesign --verify --strict --verbose=2 "${APP_DIR}"

echo "Building compressed DMG..."
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT
cp -R "${APP_DIR}" "${STAGE_DIR}/Wolide.app"
ln -s /Applications "${STAGE_DIR}/Applications"
cat > "${STAGE_DIR}/First Launch Guide (macOS).txt" <<'GUIDE'
Installing Wolide on macOS (No Terminal Required)
==================================================

1. Drag "Wolide.app" into the "Applications" folder.
2. Open "Wolide" from your Applications folder.
3. If macOS displays a notice because Wolide is distributed directly
   outside the Mac App Store:
     a) Click "Done" (or "OK") on the dialog.
     b) Open System Settings -> Privacy & Security.
     c) Scroll down to the Security section and click "Open Anyway"
        next to Wolide, then confirm with Touch ID / password.

You only need to do this once — Wolide will open normally every time after.
Support: https://docs.wolinet.com
GUIDE
hdiutil create -volname "Wolide" -srcfolder "${STAGE_DIR}" -ov -format UDZO "${DMG_PATH}" >/dev/null

if [[ "${SIGN_ID}" != "-" ]]; then
  echo "Signing DMG with Developer ID..."
  codesign --force --timestamp --sign "${SIGN_ID}" "${DMG_PATH}"
  if [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_SPECIFIC_PASSWORD:-}" ]]; then
    echo "Submitting DMG for Apple Notarization..."
    xcrun notarytool submit "${DMG_PATH}" \
      --apple-id "${APPLE_ID}" \
      --team-id "${APPLE_TEAM_ID}" \
      --password "${APPLE_APP_SPECIFIC_PASSWORD}" \
      --wait
    xcrun stapler staple "${DMG_PATH}"
    xcrun stapler validate "${DMG_PATH}"
  fi
fi

echo "Generating latest.json manifest..."
python3 - "${OUT_DIR}" "${VERSION}" "${ARCH}" <<'PY'
import hashlib
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

out_dir = Path(sys.argv[1])
version = sys.argv[2]
arch = sys.argv[3]
dmg = out_dir / f"Wolide-{version}-{arch}.dmg"
sha256 = hashlib.sha256(dmg.read_bytes()).hexdigest()
manifest = {
    "product": "wolide",
    "channel": "stable",
    "version": version,
    "published_at": datetime.now(timezone.utc).isoformat(),
    "assets": [
        {
            "path": dmg.name,
            "url": f"https://releases.wolinet.com/wolide/stable/{version}/{dmg.name}",
            "size": dmg.stat().st_size,
            "sha256": sha256,
        }
    ],
}
(out_dir / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
PY

echo "Packaged artifacts:"
ls -lh "${APP_DIR}/Contents/MacOS/Wolide" "${DMG_PATH}" "${OUT_DIR}/latest.json"
