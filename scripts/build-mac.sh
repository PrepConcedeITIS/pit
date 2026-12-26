#!/usr/bin/env bash
#
# Build The Pit («Яма») for macOS — .app + .dmg under
# src-tauri/target/release/bundle/. Safe to run from any directory.
#
# Usage:
#   ./scripts/build-mac.sh               # typecheck + tests + build
#   ./scripts/build-mac.sh --skip-tests  # skip the frontend checks
#
# Prerequisites (verified below): Xcode Command Line Tools, Rust >= 1.92,
# Node >= 20.19 (ideally >= 22.12), npm. Playback also needs mpv at runtime
# (brew install mpv) — it is NOT bundled into the DMG; the app finds it on
# PATH or in /opt/homebrew/bin.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SKIP_TESTS=0
for arg in "$@"; do
  case "$arg" in
    --skip-tests) SKIP_TESTS=1 ;;
    -h | --help)
      cat <<'HELP'
Build The Pit for macOS (.app + .dmg).

Usage: ./scripts/build-mac.sh [--skip-tests]

  --skip-tests   skip `npm run typecheck` + `npm run test`
HELP
      exit 0
      ;;
    *)
      echo "Unknown option: $arg (try --help)" >&2
      exit 2
      ;;
  esac
done

say()  { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
warn() { printf '\033[33mwarning:\033[0m %s\n' "$*"; }
die()  { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

# version_ge A B — true when dotted version A >= B.
version_ge() {
  local IFS='.'
  local -a a=($1) b=($2)
  local i x y
  for ((i = 0; i < ${#a[@]} || i < ${#b[@]}; i++)); do
    x=${a[i]:-0}
    y=${b[i]:-0}
    ((10#$x > 10#$y)) && return 0
    ((10#$x < 10#$y)) && return 1
  done
  return 0
}

say "Checking prerequisites"

command -v xcode-select >/dev/null 2>&1 && xcode-select -p >/dev/null 2>&1 ||
  die "Xcode Command Line Tools are missing. Install them: xcode-select --install"

command -v cargo >/dev/null 2>&1 ||
  die "cargo not found. Install Rust from https://rustup.rs"
RUSTC_VER="$(rustc --version | awk '{print $2}')"
version_ge "$RUSTC_VER" "1.92.0" ||
  die "rustc $RUSTC_VER is too old (need >= 1.92). Run: rustup update stable"

command -v node >/dev/null 2>&1 ||
  die "node not found. Install Node (e.g. brew install node)"
NODE_VER="$(node --version | sed 's/^v//')"
NODE_MAJOR="${NODE_VER%%.*}"
if ((NODE_MAJOR >= 22)); then
  version_ge "$NODE_VER" "22.12.0" ||
    die "node $NODE_VER is too old for Vite 8 (need >= 22.12, or a 20.19+ line)"
elif ((NODE_MAJOR == 20)); then
  version_ge "$NODE_VER" "20.19.0" ||
    die "node $NODE_VER is too old for Vite 8 (need >= 20.19)"
else
  die "node $NODE_VER is too old (need >= 20.19, ideally >= 22.12)"
fi

say "Installing frontend dependencies (npm ci)"
[[ -f package-lock.json ]] || die "package-lock.json is missing — run npm install once and commit it"
npm ci --no-audit --no-fund

if [[ "$SKIP_TESTS" -eq 0 ]]; then
  say "Frontend typecheck + tests"
  npm run typecheck
  npm run test
fi

say "Building The Pit (release; the first run compiles ~450 crates — be patient)"
npm run tauri -- build

say "Artifacts"
found=0
while IFS= read -r artifact; do
  ls -lh "$artifact"
  found=1
done < <(find src-tauri/target/release/bundle -maxdepth 2 \( -name '*.dmg' -o -name '*.app' \) 2>/dev/null)
if [[ "$found" -eq 0 ]]; then
  warn "no bundle artifacts found under src-tauri/target/release/bundle"
fi

say "Playback engine (mpv)"
if command -v mpv >/dev/null 2>&1 || [[ -x /opt/homebrew/bin/mpv ]] || [[ -x /usr/local/bin/mpv ]]; then
  echo "mpv found — playback works out of the box."
else
  warn "mpv was not found. The app will browse but NOT play until you install it:"
  echo "    brew install mpv"
fi

cat <<'EOF'

The DMG is unsigned (no Apple Developer ID / notarization), so on first
launch macOS may refuse to open the app. Either:
  - right-click "The Pit.app" -> Open (confirm the dialog), or
  - run:  xattr -dr com.apple.quarantine "/Applications/The Pit.app"

Done.
EOF
