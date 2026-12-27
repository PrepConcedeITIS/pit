#!/usr/bin/env bash
#
# Install The Pit on macOS from the rolling `nightly` release — WITHOUT the
# quarantine step. The com.apple.quarantine attribute is applied by browsers
# (and other quarantine-aware apps) to downloaded files; terminal downloads
# via curl never carry it, and Gatekeeper only evaluates quarantined apps —
# so a curl-installed app opens on first launch without
# `xattr -dr com.apple.quarantine` (which the browser-download path needs;
# see README). Replaces any existing installation.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/PrepConcedeITIS/pit/master/scripts/install-mac.sh | bash
set -euo pipefail

REPO="PrepConcedeITIS/pit"
TAG="nightly"
APP_NAME="The Pit.app"

command -v curl >/dev/null 2>&1 || { echo "curl is required" >&2; exit 1; }
command -v hdiutil >/dev/null 2>&1 || { echo "hdiutil is required (macOS only)" >&2; exit 1; }

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "==> Fetching the '$TAG' release metadata"
META="$(curl -fsSL "https://api.github.com/repos/$REPO/releases/tags/$TAG")"
# `|| true` keeps `set -euo pipefail` from killing the script when the grep
# finds no asset, so the friendly error below is what the user sees.
URL="$(printf '%s' "$META" | grep -o '"browser_download_url": *"[^"]*"' | head -1 | sed 's/.*"\(http[^"]*\)"/\1/' || true)"
[ -n "$URL" ] || { echo "no download asset found in the '$TAG' release" >&2; exit 1; }

echo "==> Downloading $URL"
curl -fsSL -o "$TMP/pit.dmg" "$URL"

echo "==> Mounting the DMG"
mkdir -p "$TMP/mnt"
hdiutil attach -nobrowse -mountpoint "$TMP/mnt" "$TMP/pit.dmg" >/dev/null

if [ ! -d "$TMP/mnt/$APP_NAME" ]; then
  echo "the DMG does not contain '$APP_NAME'" >&2
  hdiutil detach "$TMP/mnt" >/dev/null 2>&1 || true
  exit 1
fi

echo "==> Installing to /Applications"
rm -rf "/Applications/$APP_NAME"
cp -R "$TMP/mnt/$APP_NAME" "/Applications/$APP_NAME"
hdiutil detach "$TMP/mnt" >/dev/null 2>&1 || true

echo
echo "Installed /Applications/$APP_NAME — no quarantine flag was involved, so"
echo "it opens without the xattr step. Launch with:  open \"/Applications/$APP_NAME\""