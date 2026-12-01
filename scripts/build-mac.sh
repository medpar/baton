#!/usr/bin/env bash
# Local macOS build signed with Baton's self-signed certificate, so macOS
# keeps Accessibility / Input Monitoring permissions across builds.
# Needs ~/.baton-signing (created once; see README → Development).
# Usage: scripts/build-mac.sh [--install]
set -euo pipefail
cd "$(dirname "$0")/.."
S="${BATON_SIGNING_DIR:-$HOME/.baton-signing}"
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$S/updater.key")"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$S/updater.key.password")"
pnpm tauri build --bundles app --no-sign
APP="target/release/bundle/macos/Baton.app"

# Sign from a throwaway keychain; restore the user's keychain search list after.
KC="$(mktemp -d)/baton-sign.keychain-db"
KCPW="$(openssl rand -hex 16)"
ORIG=$(security list-keychains -d user | tr -d '"' | xargs)
cleanup() { security list-keychains -d user -s $ORIG; security delete-keychain "$KC" 2>/dev/null || true; }
trap cleanup EXIT
security create-keychain -p "$KCPW" "$KC"
security set-keychain-settings -lut 3600 "$KC"
security unlock-keychain -p "$KCPW" "$KC"
security import "$S/codesign.p12" -k "$KC" -P "$(cat "$S/codesign.p12.password")" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KCPW" "$KC" >/dev/null
security list-keychains -d user -s $ORIG "$KC"
codesign --force --deep --options runtime --timestamp=none --sign "$(cat "$S/codesign.sha1")" "$APP"
codesign --verify --strict --verbose=1 "$APP"
codesign -d -r- "$APP" 2>&1 | tail -1
if [[ "${1:-}" == "--install" ]]; then
  osascript -e 'quit app "Baton"' 2>/dev/null || true
  sleep 1
  rm -rf /Applications/Baton.app
  cp -R "$APP" /Applications/
  echo "Installed /Applications/Baton.app"
fi
