#!/usr/bin/env bash
set -euo pipefail

# Package the built Wolide Linux x86_64 release binary into:
#   1. dist/release/Wolide-${VERSION}-linux-x86_64.tar.gz (portable archive + install.sh)
#   2. dist/release/Wolide-${VERSION}-linux-x86_64.deb    (Debian/Ubuntu package)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

VERSION="${WOLIDE_VERSION:-1.0.1}"
SRC_BIN="${WOLIDE_SRC_BIN:-${REPO_ROOT}/target/x86_64-unknown-linux-gnu/release/wolide}"
ICON_SRC="${REPO_ROOT}/assets/branding/wolide/icon-512.png"
OUT_DIR="${REPO_ROOT}/dist/release"

if [[ ! -f "${SRC_BIN}" ]]; then
  echo "Source binary not found: ${SRC_BIN}" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

# 1. Build portable .tar.gz bundle
TAR_ROOT="${WORK_DIR}/wolide-${VERSION}-linux-x86_64"
mkdir -p "${TAR_ROOT}/bin" "${TAR_ROOT}/share/applications" "${TAR_ROOT}/share/icons/hicolor/512x512/apps"
cp "${SRC_BIN}" "${TAR_ROOT}/bin/wolide"
chmod +x "${TAR_ROOT}/bin/wolide"
strip --strip-unneeded "${TAR_ROOT}/bin/wolide" || true

if [[ -f "${ICON_SRC}" ]]; then
  cp "${ICON_SRC}" "${TAR_ROOT}/share/icons/hicolor/512x512/apps/wolide.png"
fi

cat > "${TAR_ROOT}/share/applications/wolide.desktop" <<'DESKTOP'
[Desktop Entry]
Name=Wolide
Comment=Sovereign AI Code Editor by Wolinet Technology
Exec=wolide %U
Icon=wolide
Terminal=false
Type=Application
Categories=Development;IDE;TextEditor;
MimeType=text/plain;x-scheme-handler/wolide;
StartupWMClass=wolide
DESKTOP

cat > "${TAR_ROOT}/install.sh" <<'INSTALLER'
#!/usr/bin/env bash
set -euo pipefail
PREFIX="${HOME}/.local"
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "${PREFIX}/bin" "${PREFIX}/share/applications" "${PREFIX}/share/icons/hicolor/512x512/apps"
install -m 755 "${DIR}/bin/wolide" "${PREFIX}/bin/wolide"
install -m 644 "${DIR}/share/applications/wolide.desktop" "${PREFIX}/share/applications/wolide.desktop"
if [[ -f "${DIR}/share/icons/hicolor/512x512/apps/wolide.png" ]]; then
  install -m 644 "${DIR}/share/icons/hicolor/512x512/apps/wolide.png" "${PREFIX}/share/icons/hicolor/512x512/apps/wolide.png"
fi
echo "Wolide installed to ${PREFIX}/bin/wolide"
INSTALLER
chmod +x "${TAR_ROOT}/install.sh"

TAR_OUT="${OUT_DIR}/Wolide-${VERSION}-linux-x86_64.tar.gz"
tar -C "${WORK_DIR}" -czf "${TAR_OUT}" "wolide-${VERSION}-linux-x86_64"

# 2. Build Debian/Ubuntu .deb package
if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_ROOT="${WORK_DIR}/deb"
  mkdir -p "${DEB_ROOT}/DEBIAN" "${DEB_ROOT}/usr/bin" "${DEB_ROOT}/usr/share/applications" "${DEB_ROOT}/usr/share/icons/hicolor/512x512/apps"
  install -m 755 "${TAR_ROOT}/bin/wolide" "${DEB_ROOT}/usr/bin/wolide"
  install -m 644 "${TAR_ROOT}/share/applications/wolide.desktop" "${DEB_ROOT}/usr/share/applications/wolide.desktop"
  if [[ -f "${ICON_SRC}" ]]; then
    install -m 644 "${ICON_SRC}" "${DEB_ROOT}/usr/share/icons/hicolor/512x512/apps/wolide.png"
  fi
  cat > "${DEB_ROOT}/DEBIAN/control" <<CONTROL
Package: wolide
Version: ${VERSION}
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Wolinet Technology <dev@wolinet.ai>
Homepage: https://wolide.wolinet.com
Description: Wolide Sovereign AI Code Editor by Wolinet Technology
 Native high-performance autonomous AI IDE powered by WolID and Lango.
CONTROL
  DEB_OUT="${OUT_DIR}/Wolide-${VERSION}-linux-x86_64.deb"
  dpkg-deb --build --root-owner-group "${DEB_ROOT}" "${DEB_OUT}"
fi

ls -lh "${OUT_DIR}"/Wolide-"${VERSION}"-linux-x86_64.*
