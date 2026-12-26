#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="${FROSTGAUGE_APP_NAME:-FrostGauge}"
BIN_NAME="frostgauge"
BUNDLE_ID="${FROSTGAUGE_BUNDLE_ID:-com.jqbuilds.FrostGauge}"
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

# Remap local absolute build paths (Cargo/Rustup/repo/HOME) to generic prefixes
# so release binaries do not leak developer usernames or filesystem layouts.
# Uses CARGO_ENCODED_RUSTFLAGS (0x1f-separated) to handle spaces cleanly and
# preserves any caller-supplied flags.
resolve_real_dir() {
  local dir="$1"
  if [ -n "${dir}" ] && [ -d "${dir}" ]; then
    (cd "${dir}" && pwd -P)
  else
    printf '%s' "${dir}"
  fi
}

REMAP_SEP=$'\x1f'
REMAP_ARGS=()
REMAP_C_ARGS=()
SEEN_PREFIXES=""
add_remap_prefix() {
  local from="$1"
  local to="$2"
  [ -n "${from}" ] || return 0
  # Strip trailing slash for consistent matching.
  from="${from%/}"
  [ -n "${from}" ] || return 0
  case "${REMAP_SEP}${SEEN_PREFIXES}${REMAP_SEP}" in
    *"${REMAP_SEP}${from}${REMAP_SEP}"*) return 0 ;;
  esac
  SEEN_PREFIXES="${SEEN_PREFIXES}${REMAP_SEP}${from}"
  REMAP_ARGS+=("--remap-path-prefix=${from}=${to}")
  REMAP_C_ARGS+=("-ffile-prefix-map=${from}=${to}")
}

EFFECTIVE_CARGO_HOME="${CARGO_HOME:-${HOME:+${HOME}/.cargo}}"
EFFECTIVE_RUSTUP_HOME="${RUSTUP_HOME:-${HOME:+${HOME}/.rustup}}"
REAL_ROOT_DIR="$(resolve_real_dir "${ROOT_DIR}")"
REAL_HOME="$(resolve_real_dir "${HOME:-}")"
REAL_CARGO_HOME="$(resolve_real_dir "${EFFECTIVE_CARGO_HOME}")"
REAL_RUSTUP_HOME="$(resolve_real_dir "${EFFECTIVE_RUSTUP_HOME}")"

# Rust matches --remap-path-prefix in reverse order (last matching prefix wins),
# so list broadest prefixes first and most-specific prefixes last.
add_remap_prefix "${HOME:-}" "/home"
add_remap_prefix "${REAL_HOME}" "/home"
add_remap_prefix "${ROOT_DIR}" "/src"
add_remap_prefix "${REAL_ROOT_DIR}" "/src"
add_remap_prefix "${EFFECTIVE_RUSTUP_HOME}" "/rustup"
add_remap_prefix "${REAL_RUSTUP_HOME}" "/rustup"
add_remap_prefix "${EFFECTIVE_CARGO_HOME}" "/cargo"
add_remap_prefix "${REAL_CARGO_HOME}" "/cargo"

if [ "${#REMAP_ARGS[@]}" -gt 0 ]; then
  if [ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]; then
    ENCODED_FLAGS="${CARGO_ENCODED_RUSTFLAGS}"
  elif [ -n "${RUSTFLAGS:-}" ]; then
    # Convert whitespace-separated RUSTFLAGS into 0x1f-separated form.
    read -r -a _existing_rf <<< "${RUSTFLAGS}"
    ENCODED_FLAGS="$(printf "%s${REMAP_SEP}" "${_existing_rf[@]}")"
    ENCODED_FLAGS="${ENCODED_FLAGS%${REMAP_SEP}}"
    unset RUSTFLAGS
  else
    ENCODED_FLAGS=""
  fi
  for flag in "${REMAP_ARGS[@]}"; do
    if [ -n "${ENCODED_FLAGS}" ]; then
      ENCODED_FLAGS="${ENCODED_FLAGS}${REMAP_SEP}${flag}"
    else
      ENCODED_FLAGS="${flag}"
    fi
  done
  export CARGO_ENCODED_RUSTFLAGS="${ENCODED_FLAGS}"
fi

if [ "${#REMAP_C_ARGS[@]}" -gt 0 ]; then
  export CFLAGS="${CFLAGS:+${CFLAGS} }${REMAP_C_ARGS[*]}"
  export CXXFLAGS="${CXXFLAGS:+${CXXFLAGS} }${REMAP_C_ARGS[*]}"
fi

# Always run cargo build --release with tauri/custom-protocol so Rust/UI edits
# are never stale and tauri-codegen omits the dev-only config_parent path.
(cd "${ROOT_DIR}/src-tauri" && "${CARGO_BIN}" build --release --locked --features tauri/custom-protocol)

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
