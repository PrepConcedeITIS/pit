#!/usr/bin/env bash
#
# Build The Pit for macOS — .app + .dmg under
# src-tauri/target/release/bundle/. Safe to run from any directory.
#
# Usage:
#   ./scripts/build-mac.sh                # checks + tests + build, mpv bundled
#   ./scripts/build-mac.sh --skip-tests   # skip the frontend checks
#   ./scripts/build-mac.sh --no-bundle-mpv
#   ./scripts/build-mac.sh --mpv /path/to/mpv
#
# Prerequisites (verified below): Xcode Command Line Tools, Rust >= 1.92,
# Node >= 20.19 (ideally >= 22.12), npm.
#
# mpv bundling (default ON): the script takes a local mpv (Homebrew /
# MacPorts / PATH / $THEPIT_MPV / --mpv), copies it plus every non-system
# dylib dependency into src-tauri/resources/mpv/ (flat), rewrites all
# references to @loader_path/<name> via install_name_tool, re-signs every
# file ad-hoc (codesign -s -) and smoke-tests it. Staging runs in two
# phases: the dependency traversal never touches the staged copies, all
# rewrites are recorded and applied afterwards (see stage_mpv). Relative
# (@rpath/@loader_path) references are resolved during the traversal.
# Tauri then bundles the directory via the existing `resources/mpv/*` glob
# and the app's resolver finds it inside the .app — the DMG plays out of
# the box, no mpv needed on the target Mac. Files land in a gitignored
# directory; nothing is committed.
#
# Bash 3.2 compatible (macOS /bin/bash): no associative arrays and no
# ${#a[@]} expansions inside (( )) arithmetic contexts.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

say()  { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
warn() { printf '\033[33mwarning:\033[0m %s\n' "$*"; }
die()  { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

# version_ge A B — true when dotted version A >= B.
# Deliberately avoids `(( ... ${#a[@]} ... ))`: the macOS runner's bash 3.2
# misparses array-length expansions inside an arithmetic for-header (CI run
# 52023588704: `((: i < 3 || i < 3]: syntax error`), after which the
# function returned 0 and both version checks silently passed. Plain [ ]
# tests are bulletproof on bash 3.2.
version_ge() {
  local IFS='.'
  local -a a b
  a=($1)
  b=($2)
  local i=0 x y
  while [ "$i" -lt "${#a[@]}" ] || [ "$i" -lt "${#b[@]}" ]; do
    x=${a[i]:-0}
    y=${b[i]:-0}
    if [ "$x" -gt "$y" ]; then
      return 0
    fi
    if [ "$x" -lt "$y" ]; then
      return 1
    fi
    i=$((i + 1))
  done
  return 0
}

# ---------------------------------------------------------------- args ----
SKIP_TESTS=0
BUNDLE_MPV=1
MPV_SRC=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --skip-tests) SKIP_TESTS=1 ;;
    --bundle-mpv) BUNDLE_MPV=1 ;;
    --no-bundle-mpv) BUNDLE_MPV=0 ;;
    --mpv)
      shift
      [ "$#" -gt 0 ] || die "--mpv requires a path argument"
      MPV_SRC="$1"
      BUNDLE_MPV=1
      ;;
    -h | --help)
      cat <<'HELP'
Build The Pit for macOS (.app + .dmg).

Usage: ./scripts/build-mac.sh [options]

Options:
  --skip-tests     skip `npm run typecheck` + `npm run test`
  --bundle-mpv     bundle mpv into the .app (default; needs a local mpv)
  --no-bundle-mpv  build without bundling mpv (target Mac needs its own mpv)
  --mpv PATH       mpv executable to bundle from (default search order:
                   $THEPIT_MPV, Homebrew prefix, PATH, /opt/local/bin/mpv)
  -h, --help       this help
HELP
      exit 0
      ;;
    *)
      echo "Unknown option: $1 (try --help)" >&2
      exit 2
      ;;
  esac
  shift
done

# ---------------------------------------------------- prerequisites ----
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

# ------------------------------------------------- frontend deps/tests ----
say "Installing frontend dependencies (npm ci)"
[[ -f package-lock.json ]] || die "package-lock.json is missing — run npm install once and commit it"
npm ci --no-audit --no-fund

if [[ "$SKIP_TESTS" -eq 0 ]]; then
  say "Frontend typecheck + tests"
  npm run typecheck
  npm run test
fi

# ------------------------------------------------------- mpv bundling ----
MPV_BUNDLED=0
stage_mpv() {
  local src="$1"
  local stage="$ROOT/src-tauri/resources/mpv"
  local workdir="$ROOT/src-tauri/target"
  local rewrites="$workdir/mpv-rewrites.tsv"
  local map="$workdir/mpv-staged.tsv"
  local unresolved="$workdir/mpv-unresolved.tsv"

  mkdir -p "$stage" "$workdir"

  # Clean anything staged by a previous run (keep the committed .keep).
  find "$stage" -mindepth 1 ! -name '.keep' -exec rm -rf {} + 2>/dev/null || true
  : > "$rewrites"
  : > "$map"
  : > "$unresolved"

  say "Staging mpv from: $src"
  cp -f "$src" "$stage/mpv"
  chmod +x "$stage/mpv"

  # Phase 1 — traverse the dependency graph. Queue entries are STAGED
  # paths; nothing is modified during this phase, so the staged copies are
  # still byte-identical to their brew sources and `otool -L` sees the
  # original dependency lists. Every install_name_tool edit is recorded
  # (tab-separated "staged dependent \t old reference \t basename") and
  # applied in phase 2. (An earlier single-pass version rewrote staged
  # copies mid-traversal; the dedupe check then compared a dependency
  # against its rewritten copy and reported a false "dylib name conflict"
  # whenever the same dylib was referenced via both the opt/ and the
  # Cellar/ path — e.g. libavcodec.)
  local -a queue=("$stage/mpv")
  local qi=0
  local file dep src base line staged_src orig rp cand resolved d
  while [ "$qi" -lt "${#queue[@]}" ]; do
    file="${queue[$qi]}"
    qi=$((qi + 1))

    # otool -L prints the file itself on line 1, then one indented
    # "path (compatibility version ...)" per dependency.
    while IFS= read -r line; do
      dep="${line%% *}"
      [[ -n "$dep" ]] || continue
      base="${dep##*/}"
      src=""

      case "$dep" in
        @rpath/* | @loader_path/* | @executable_path/*)
          # Relative reference. If the dylib is already staged, just record
          # the rewrite (phase 2 applies it against the finished flat
          # bundle). Otherwise brew libraries sometimes reference each
          # other through @rpath instead of absolute paths (CI run
          # 52023588704: libbrotlidec -> @rpath/libbrotlicommon.1.dylib),
          # so locate the real file: first next to the referencing file's
          # own directory (@loader_path/@executable_path deps), then via
          # its LC_RPATH entries, then via the standard brew lib dirs.
          if [[ -e "$stage/$base" ]]; then
            printf '%s\t%s\t%s\n' "$file" "$dep" "$base" >> "$rewrites"
            continue
          fi
          if [[ "$file" == "$stage/mpv" ]]; then
            orig="$MPV_SRC"
          else
            orig="$(awk -F'\t' -v b="${file##*/}" '$1 == b { print $2; exit }' "$map")"
          fi
          resolved=""
          if [[ -n "$orig" && -f "$orig" ]]; then
            case "$dep" in
              @loader_path/* | @executable_path/*)
                cand="$(dirname "$orig")/${dep#*/}"
                if [[ -f "$cand" ]]; then
                  resolved="$cand"
                fi
                ;;
            esac
            if [[ -z "$resolved" ]]; then
              # LC_RPATH entries are directories; the dependency basename
              # is appended to them.
              while IFS= read -r rp; do
                [[ -n "$rp" ]] || continue
                case "$rp" in
                  @loader_path | @executable_path) cand="$(dirname "$orig")/$base" ;;
                  @loader_path/* | @executable_path/*) cand="$(dirname "$orig")/${rp#*/}/$base" ;;
                  /*) cand="$rp/$base" ;;
                  *) continue ;;
                esac
                if [[ -f "$cand" ]]; then
                  resolved="$cand"
                  break
                fi
              done < <(otool -l "$orig" 2>/dev/null | awk '/cmd LC_RPATH/{f=1;next} f && /path/{print $2; f=0}')
            fi
          fi
          if [[ -z "$resolved" ]]; then
            for d in /opt/homebrew/opt/*/lib /usr/local/opt/*/lib /opt/homebrew/lib /usr/local/lib /opt/local/lib; do
              if [[ -f "$d/$base" ]]; then
                resolved="$d/$base"
                break
              fi
            done
          fi
          if [[ -z "$resolved" ]]; then
            printf '%s\t%s\n' "$file" "$dep" >> "$unresolved"
            continue
          fi
          case "$resolved" in
            /usr/lib/* | /System/*) continue ;; # system library via rpath — present on every Mac
          esac
          src="$resolved"
          ;;
        /opt/homebrew/* | /usr/local/* | /opt/local/*)
          # Only Homebrew/MacPorts paths get bundled; /usr/lib + /System
          # are present on every Mac (deployment target handles availability).
          src="$dep"
          ;;
        *)
          continue
          ;;
      esac

      case "$src" in
        *.framework/*)
          die "mpv dependency is a framework bundle: $src — flat bundling cannot handle it; rebuild with --no-bundle-mpv"
          ;;
      esac

      if [[ -e "$stage/$base" ]]; then
        # Already staged: the recorded brew source must be the same file
        # (compare against the untouched source, never the rewritten copy).
        staged_src="$(awk -F'\t' -v b="$base" '$1 == b { print $2; exit }' "$map")"
        [[ -n "$staged_src" ]] || die "internal error: $base staged without a recorded source"
        cmp -s "$src" "$staged_src" ||
          die "dylib name conflict in bundle: $base ($src vs $staged_src)"
      else
        cp "$src" "$stage/$base"
        printf '%s\t%s\n' "$base" "$src" >> "$map"
        queue+=("$stage/$base")
      fi
      # Record the rewrite for this file (deduped with sort -u in phase 2 —
      # the same dylib can be referenced via several paths).
      printf '%s\t%s\t%s\n' "$file" "$dep" "$base" >> "$rewrites"
    done < <(otool -L "$file" | tail -n +2 | sed -e 's/^[[:space:]]*//' -e 's/ (compatibility version.*$//')
  done

  # Nothing may remain unresolvable: a leftover relative reference would
  # load on the build machine (its LC_RPATH entries still point into brew)
  # but break on a friend's Mac — the same reason phase 4 scans for
  # leftover absolute paths. Report every offender at once.
  if [[ -s "$unresolved" ]]; then
    {
      printf 'unresolvable relative dylib references:\n'
      cat "$unresolved"
    } >&2
    die "flat bundling cannot handle the references listed above; rebuild with --no-bundle-mpv"
  fi

  # Phase 2 — apply every recorded rewrite exactly once (sort -u drops
  # duplicates). Relative references were already resolved to staged
  # dylibs in phase 1; the guard below is a safety net.
  say "Rewriting dylib references"
  local rf rd rb
  while IFS=$'\t' read -r rf rd rb; do
    [[ -n "$rf" ]] || continue
    [[ -e "$stage/$rb" ]] ||
      die "internal error: rewrite target $stage/$rb missing (reference $rd in $rf)"
    [[ "$rd" == "@loader_path/$rb" ]] && continue
    install_name_tool -change "$rd" "@loader_path/$rb" "$rf"
  done < <(sort -u "$rewrites")

  # Phase 3 — set install IDs + ad-hoc sign every staged file
  # (install_name_tool invalidates existing signatures; arm64 needs at
  # least ad-hoc ones).
  local f b
  for f in "$stage"/*; do
    b="${f##*/}"
    [[ "$b" == ".keep" || "$b" == "mpv" ]] && continue
    install_name_tool -id "@loader_path/$b" "$f"
    codesign --force --sign - "$f"
  done
  codesign --force --sign - "$stage/mpv"

  # Phase 4 — nothing may still point at Homebrew/MacPorts paths: those
  # would load on the build machine but break on a friend's Mac.
  local deps
  for f in "$stage"/*; do
    b="${f##*/}"
    [[ "$b" == ".keep" ]] && continue
    deps="$(otool -L "$f" | tail -n +2 | sed -e 's/^[[:space:]]*//' -e 's/ (compatibility version.*$//')"
    if grep -qE '^(/opt/homebrew|/usr/local|/opt/local)/' <<< "$deps"; then
      die "staged $b still references a Homebrew/MacPorts path — bundling incomplete"
    fi
  done

  # Phase 5 — smoke test: the staged tree must actually run.
  local version_out
  if ! version_out="$("$stage/mpv" --version 2>&1)"; then
    printf '%s\n' "$version_out"
    die "staged mpv failed to start — bundling is broken"
  fi
  printf '%s\n' "$version_out"

  # Diagnostic: LC_BUILD_VERSION numbers of the staged dylibs. Homebrew
  # bottles are compiled against the build machine's SDK, and dyld aborts
  # libraries whose symbols are missing on the running system (2026-12-27:
  # a macOS-26 runner produced a DMG whose libplacebo referenced a libc++
  # symbol absent on macOS 15 — mpv died with SIGABRT at spawn). The
  # binding constraint is the NEWEST SDK (the symbols it exposed at
  # compile time), not the per-dylib minos floor (brew's arm64 bottles all
  # report minos 11.0 — run 52032378397 printed "needs macOS >= 11.0",
  # which was misleading). Print both; phrase the requirement off the SDK.
  #
  # Hardening (run 52031708803): the first version used `vtool -show-builds`
  # in a plain assignment under `set -euo pipefail`; when vtool failed on the
  # first dylib the command-substitution pipeline returned non-zero and the
  # shell died with exit 1 and NO message (stderr was /dev/null'd). Now it
  # uses otool (already a script dependency) and the pipeline is `|| true`,
  # so a dylib without LC_BUILD_VERSION can never kill the build.
  local oldest_minos newest_sdk minos sdk pair
  oldest_minos=""
  newest_sdk=""
  for f in "$stage"/*; do
    b="${f##*/}"
    [[ "$b" == ".keep" || "$b" == "mpv" ]] && continue
    # One otool pass per file: minos and sdk of the first LC_BUILD_VERSION.
    pair="$(otool -l "$f" 2>/dev/null | awk '/cmd LC_BUILD_VERSION/{s=1; next} s && /minos/{m=$2} s && /sdk/{print m" "$2; exit}' || true)"
    [[ -n "$pair" ]] || continue
    minos="${pair%% *}"
    sdk="${pair##* }"
    if [[ -z "$oldest_minos" ]] || ! version_ge "$minos" "$oldest_minos"; then
      oldest_minos="$minos"
    fi
    if [[ -z "$newest_sdk" ]] || version_ge "$sdk" "$newest_sdk"; then
      newest_sdk="$sdk"
    fi
  done
  if [[ -n "$newest_sdk" ]]; then
    say "Bundled dylibs: oldest minos macOS $oldest_minos, newest SDK macOS $newest_sdk"
    echo "The DMG needs macOS >= $newest_sdk: brew bottles are compiled against the"
    echo "build machine's SDK, and the symbols it exposes are missing on older"
    echo "systems (minos is only the loader floor; brew's arm64 bottles report 11.0)."
  fi

  MPV_BUNDLED=1
}

if [[ "$BUNDLE_MPV" -eq 1 ]]; then
  if [[ -z "$MPV_SRC" ]]; then
    if [[ -n "${THEPIT_MPV:-}" ]]; then
      MPV_SRC="$THEPIT_MPV"
    elif command -v brew >/dev/null 2>&1; then
      MPV_SRC="$(brew --prefix 2>/dev/null)/bin/mpv"
    fi
    if [[ -z "$MPV_SRC" || ! -f "$MPV_SRC" ]]; then
      MPV_SRC="$(command -v mpv 2>/dev/null || true)"
    fi
    if [[ -z "$MPV_SRC" || ! -f "$MPV_SRC" ]]; then
      if [[ -x /opt/local/bin/mpv ]]; then
        MPV_SRC="/opt/local/bin/mpv"
      fi
    fi
  fi
  if [[ -z "$MPV_SRC" || ! -f "$MPV_SRC" ]]; then
    warn "no mpv found on this machine — the DMG will NOT contain mpv; the target Mac will need: brew install mpv"
  else
    stage_mpv "$MPV_SRC"
  fi
else
  say "mpv bundling skipped (--no-bundle-mpv)"
fi

# ---------------------------------------------------------- tauri build ----
say "Building The Pit (release; the first run compiles ~450 crates — be patient)"
npm run tauri -- build

# ---------------------------------------------------------- artifacts ----
say "Artifacts"
found=0
while IFS= read -r artifact; do
  ls -lh "$artifact"
  found=1
done < <(find src-tauri/target/release/bundle -maxdepth 2 \( -name '*.dmg' -o -name '*.app' \) 2>/dev/null)
if [[ "$found" -eq 0 ]]; then
  warn "no bundle artifacts found under src-tauri/target/release/bundle"
fi

if [[ "$MPV_BUNDLED" -eq 1 ]]; then
  say "Playback engine"
  echo "mpv is bundled inside the .app — the DMG plays out of the box on the"
  echo "build machine's architecture (arm64 on Apple Silicon). No mpv needed"
  echo "on the target Mac."
  du -sh src-tauri/resources/mpv 2>/dev/null || true
else
  say "Playback engine"
  if command -v mpv >/dev/null 2>&1 || [[ -x /opt/homebrew/bin/mpv ]] || [[ -x /usr/local/bin/mpv ]]; then
    echo "System mpv found — playback works on this machine."
  else
    warn "mpv was not found and was not bundled. The app will browse but NOT play"
    warn "until the target machine installs it: brew install mpv"
  fi
fi

cat <<'EOF'

The DMG is unsigned (no Apple Developer ID / notarization), so on first
launch macOS may refuse to open the app. Either:
  - right-click "The Pit.app" -> Open (confirm the dialog), or
  - run:  xattr -dr com.apple.quarantine "/Applications/The Pit.app"

Note: the DMG carries the build machine's architecture only (arm64 DMG from
an Apple Silicon Mac will not run on Intel Macs).

Done.
EOF
