#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-$(node -p "JSON.parse(require('fs').readFileSync('${ROOT}/package.json','utf8')).version")}"
TARGET="${TARGET:-universal-apple-darwin}"
ARCH="${ARCH:-universal}"
APP="${APP:-${ROOT}/src-tauri/target/${TARGET}/release/bundle/macos/RepoLoom.app}"
OUT="${ROOT}/dist/RepoLoom_${VERSION}_macos-${ARCH}.dmg"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "DMG packaging requires macOS." >&2
  exit 1
fi

if [[ ! -d "${APP}" ]]; then
  echo "App bundle not found: ${APP}" >&2
  echo "Run: pnpm tauri build --target ${TARGET} --bundles app" >&2
  exit 1
fi

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/repoloom-dmg.XXXXXX")"
trap 'rm -rf "${STAGE}"' EXIT

ditto "${APP}" "${STAGE}/RepoLoom.app"
ln -s /Applications "${STAGE}/Applications"
install -m 755 "${ROOT}/packaging/macos/首次打开.command" "${STAGE}/首次打开.command"
install -m 644 "${ROOT}/packaging/macos/使用说明.txt" "${STAGE}/使用说明.txt"

mkdir -p "${ROOT}/dist"
rm -f "${OUT}"

hdiutil create \
  -volname "RepoLoom ${VERSION}" \
  -srcfolder "${STAGE}" \
  -fs HFS+ \
  -format UDZO \
  -ov "${OUT}"

hdiutil verify "${OUT}"
echo "${OUT}"
