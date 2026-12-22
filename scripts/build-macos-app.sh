#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="FrostGauge"
BIN_NAME="frostgauge"
BUNDLE_ID="com.jqbuilds.FrostGauge"
DIST_DIR="${ROOT_DIR}/dist"
APP_BUNDLE="${DIST_DIR}/${APP_NAME}.app"
BIN_PATH="${ROOT_DIR}/src-tauri/target/release/${BIN_NAME}"
APP_VERSION="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["version"])' "${ROOT_DIR}/src-tauri/tauri.conf.json")"
ARCH="$(uname -m)"
if [ "${ARCH}" = "arm64" ]; then
  ARCH_TAG="arm64"
else
  ARCH_TAG="${ARCH}"
fi

# Prefer project-local Rust toolchain if present; fall back to PATH.
if [ -x "${ROOT_DIR}/.toolchain/cargo/bin/cargo" ]; then
  export RUSTUP_HOME="${ROOT_DIR}/.toolchain/rustup"
  export CARGO_HOME="${ROOT_DIR}/.toolchain/cargo"
  CARGO_BIN="${ROOT_DIR}/.toolchain/cargo/bin/cargo"
else
  CARGO_BIN="cargo"
fi

# Always run cargo build --release so Rust/UI edits are never skipped with a stale binary.
(cd "${ROOT_DIR}/src-tauri" && "${CARGO_BIN}" build --release --locked)

mkdir -p "${DIST_DIR}"
rm -rf "${APP_BUNDLE}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources"

cp "${BIN_PATH}" "${APP_BUNDLE}/Contents/MacOS/${BIN_NAME}"
chmod +x "${APP_BUNDLE}/Contents/MacOS/${BIN_NAME}"
cp "${ROOT_DIR}/src-tauri/icons/icon.icns" "${APP_BUNDLE}/Contents/Resources/icon.icns"

cat > "${APP_BUNDLE}/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleExecutable</key>
  <string>${BIN_NAME}</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>${BUNDLE_ID}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${APP_VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${APP_VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>LSUIElement</key>
  <false/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST

# Local ad-hoc signing only (no paid Apple Developer ID required; never bypasses Gatekeeper).
codesign --force --deep --sign - "${APP_BUNDLE}" 2>/dev/null || true

ZIP_PATH="${DIST_DIR}/${APP_NAME}-${APP_VERSION}-macos-${ARCH_TAG}.zip"
DMG_PATH="${DIST_DIR}/${APP_NAME}-${APP_VERSION}-macos-${ARCH_TAG}.dmg"
SHA_PATH="${DIST_DIR}/${APP_NAME}-${APP_VERSION}-macos-${ARCH_TAG}.sha256"

rm -f "${ZIP_PATH}" "${DMG_PATH}" "${SHA_PATH}"
ditto -c -k --sequesterRsrc --keepParent "${APP_BUNDLE}" "${ZIP_PATH}"

# Also create a clean drag-to-Applications DMG when hdiutil is available.
if command -v hdiutil >/dev/null 2>&1; then
  DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/frostgauge-dmg.XXXXXX")"
  cp -R "${APP_BUNDLE}" "${DMG_STAGE}/${APP_NAME}.app"
  ln -s /Applications "${DMG_STAGE}/Applications"
  if hdiutil create -volname "${APP_NAME} ${APP_VERSION}" -srcfolder "${DMG_STAGE}" -ov -format UDZO "${DMG_PATH}" >/dev/null 2>&1; then
    echo "Built DMG: ${DMG_PATH}"
  else
    rm -f "${DMG_PATH}"
    echo "Note: DMG creation skipped (hdiutil unavailable in this environment); ZIP artifact is ready."
  fi
  rm -rf "${DMG_STAGE}"
fi

(
  cd "${DIST_DIR}"
  ARTIFACTS=("$(basename "${ZIP_PATH}")")
  if [ -f "${DMG_PATH}" ]; then
    ARTIFACTS+=("$(basename "${DMG_PATH}")")
  fi
  shasum -a 256 "${ARTIFACTS[@]}" > "$(basename "${SHA_PATH}")"
)

echo "Built App: ${APP_BUNDLE}"
echo "Built ZIP: ${ZIP_PATH}"
echo "Checksums: ${SHA_PATH}"
cat "${SHA_PATH}"
du -sh "${APP_BUNDLE}" "${ZIP_PATH}"
