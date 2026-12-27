#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-$(node -p "require(process.argv[1]).version" "$ROOT/package.json")}"
TARGET="${TARGET:-universal-apple-darwin}"
ARCH="${ARCH:-universal}"
APP="${APP:-$ROOT/src-tauri/target/$TARGET/release/bundle/macos/RepoLoom.app}"
OUT_DIR="${OUT_DIR:-$ROOT/dist}"
NAME="RepoLoom_${VERSION}_macos-$ARCH"

if [[ "$(uname -s)" != Darwin ]]; then
  echo "DMG packaging requires macOS." >&2
  exit 1
fi
if [[ $# -gt 1 || ( $# -eq 1 && "$1" != --archive ) ]]; then
  echo "Usage: bash scripts/package-dmg.sh [--archive]" >&2
  exit 1
fi
if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]]; then
  echo "Invalid version." >&2
  exit 1
fi
if [[ ! -d "$APP" ]]; then
  echo "App bundle not found: $APP" >&2
  echo "Run: pnpm tauri build --target $TARGET --bundles app" >&2
  exit 1
fi
case "$ARCH" in
  arm64|x86_64) lipo "$APP/Contents/MacOS/repoloom" -verify_arch "$ARCH" ;;
  universal) lipo "$APP/Contents/MacOS/repoloom" -verify_arch arm64 x86_64 ;;
  *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
if [[ "$(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist")" != "$VERSION" ]]; then
  echo "The app version does not match $VERSION." >&2
  exit 1
fi
node "$ROOT/scripts/build-paths.mjs" "$APP/Contents/MacOS/repoloom"

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/repoloom-dmg.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
IMAGE="$STAGE/image"
mkdir -p "$OUT_DIR" "$IMAGE"
ditto "$APP" "$IMAGE/RepoLoom.app"
# Tauri signs the bundle. Never re-sign an invalid or modified app here.
codesign --verify --deep --strict "$IMAGE/RepoLoom.app"
ln -s /Applications "$IMAGE/Applications"
install -m 755 "$ROOT/packaging/macos/首次打开.command" "$IMAGE/首次打开.command"
install -m 644 "$ROOT/packaging/macos/使用说明.txt" "$IMAGE/使用说明.txt"

hdiutil create -volname "RepoLoom $VERSION" -srcfolder "$IMAGE" \
  -fs HFS+ -format UDZO "$STAGE/$NAME.dmg"
hdiutil verify "$STAGE/$NAME.dmg"

if [[ "${1:-}" == --archive ]]; then
  ARCHIVE="$NAME.app.tar.gz"
  COPYFILE_DISABLE=1 /usr/bin/tar -czf "$STAGE/$ARCHIVE" -C "$IMAGE" RepoLoom.app
  gzip -t "$STAGE/$ARCHIVE"
  mkdir "$STAGE/check"
  /usr/bin/tar -xzf "$STAGE/$ARCHIVE" -C "$STAGE/check"
  codesign --verify --deep --strict "$STAGE/check/RepoLoom.app"
  mv -f "$STAGE/$ARCHIVE" "$OUT_DIR/$ARCHIVE"
  echo "$OUT_DIR/$ARCHIVE"
fi
mv -f "$STAGE/$NAME.dmg" "$OUT_DIR/$NAME.dmg"
echo "$OUT_DIR/$NAME.dmg"
