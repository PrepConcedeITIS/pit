# The Pit Desktop — Current State

Working snapshot of the desktop-client build described in [`PLAN.md`](PLAN.md).
Last updated: 2026-12-28 (app-attributed audio process - first entry below). Repo HEAD:
the commit below on `master`.

**App-attributed audio process (2026-12-28, user complaint: the volume mixer
and Task Manager showed `mpv` instead of the app):** the playback subprocess
now ships under an app-specific identity. `scripts/fetch-mpv.ps1` renames the
hash-verified mpv binary to `thepit-audio.exe` and stamps its version strings
(`FileDescription`/`ProductName`/`CompanyName` = "The Pit") with the `rcedit`
npm devDependency (warns and skips the stamp when node_modules is absent; the
SHA256 pin still verifies the upstream exe before the rename).
`engine/resolve.rs` prefers `thepit-audio.exe` over `mpv.exe` inside bundle
directories (new unit test; user installs on PATH still resolve as mpv).
`engine/mpv.rs` adds `--title=The Pit`: empirically (audio-session enumeration
on this machine) the Windows session label follows mpv's window title and
overrides `--audio-client-name`, whose default is "<track> - mpv".
About-screen GPL notice (EN/RU) now states that the bundled binary's code is
unmodified and only its filename + version metadata are restyled. CI:
`npm ci` now runs before the mpv fetch step so rcedit exists, and the Windows
workflow gained a `cargo test` step. Verified: fetch-mpv.ps1 locally (hash
pin, stamp, `--version` smoke), audio-session enumeration shows the app name
(the session label follows mpv's window title — it overrides
`--audio-client-name`), tsc --noEmit, vitest 37/37; resolve.rs unit tests pass
via a standalone mini-crate — the local gnu toolchain cannot build the tauri
build.rs (no mingw binutils: windres/dlltool absent on this machine), which is
why the Windows CI now runs cargo test.

**In-app update install + startup check (2026-12-28, user request):** updates
can now be installed from the app itself. `check_for_updates` picks the
platform asset by extension (macOS `.dmg`, Windows NSIS `.exe` — the
windows-nightly release carries both, order is not guaranteed); new commands:
`install_update` (re-validates the URL against the `PrepConcedeITIS/pit`
release allowlist, downloads to a temp dir, then macOS: hdiutil-mounts the
DMG and swaps the `.app` in place — ditto to a staging name + renames with
rollback, dev checkouts refused; Windows: launches the downloaded setup
detached), `exit_app` and `restart_app` (macOS: a detached
`sh -c "sleep 1 && open <bundle>"` so the single-instance lock is not raced).
Frontend: toasts gained `sticky` mode and action buttons;
`components/update-offer.ts` drives the flow (offer → progress → restart
prompt on macOS / auto-close on Windows); startup checks once per app run,
silently, and offers an available build through a sticky toast; the Settings
updates card gained an «Установить» button next to «Открыть страницу
загрузки». The macOS/Windows install functions are deliberately not
cfg-gated (no platform-specific APIs — hdiutil/ditto are runtime strings), so
every host type-checks them; that caught two real bugs before CI could (a
`&Path` vs `&PathBuf` array, a temp-value lifetime). Verified: tsc --noEmit,
vitest 37/37, vite build, cargo test 49/49 (GNU toolchain — MSVC link.exe is
absent on this machine; a darwin cross-check is impossible here because ring
needs a macOS C toolchain).

**Listening history page (2026-12-28, parity with the web player and the
Android app — user request):** new «История» view — sidebar shortcut between
«Потом» and the playlist list; 8 tabs: today + the six days before it + an
arbitrary-date tab (system date picker). Rust: `HistoryEvent`/`HistoryReply`
serde models (null-tolerant, unit-tested) + `ApiClient::history` (GET
/api/history, from/to/limit pass-through) + `history` command. Frontend:
`lib/history.ts` pure helpers (local-day keys, UTC midnight bounds anchored
at local noon — DST-safe; day grouping keeps one row per play event, collects
like/skip badges) with 13 vitest cases; `views/history.ts` rolling-window
fetch (limit 5000), cache-backed tab switches, single-day fetch for dates
outside the window, per-source stale-response guards, retry button on errors;
EN/RU strings incl. `plays` plurals; pill-tab CSS on theme tokens. Grouping
rules mirror the web player's history block (app.js). Verified: tsc --noEmit,
vitest 37/37, vite build, cargo test (GNU toolchain — MSVC link.exe is absent
on this machine, the gnu toolchain is the local default for src-tauri).

**First Windows run: SourceForge interstitial hashed instead of the archive
(2026-12-27, run 52164606273 on 468d408):** the pinned mpv download failed
the SHA256 gate — the runner's `Invoke-WebRequest` (PowerShell-style UA)
got SourceForge's ~137 KB HTML interstitial instead of the 34.1 MB archive.
Verified locally from three angles: curl's default UA gets the real file
(34145102 bytes, hash 465FAAFB…2459), while PowerShell-style and browser
UAs get the interstitial. Fix: the workflow downloads with `curl.exe`
(built into the Windows image) with `--retry 3`, then checks the exact size
(34145102 bytes) AND the SHA256 before unpacking — a size mismatch names
the interstitial explicitly. The macos run for 468d408 (52164606253) was
still in progress when the fix landed.

**Windows build pipeline + in-app update check (2026-12-27, user request):**
(1) New `.github/workflows/windows-installer.yml` — x64 NSIS+MSI build with
bundled mpv from a PINNED SourceForge build
(mpv-x86_64-20261108-git-55d3feb45c.7z; archive SHA256
465FAAFBF90527421CCC304870F02E59F3F47D3361A6F526EF95F40F8F2C2459, verified
in-workflow before unpacking; plain 64bit over v3 — v3 needs AVX2/Haswell+),
artifact `thepit-windows-x64`, rolling `windows-nightly` release (gh CLI,
delete+recreate). `fetch-mpv.ps1` gained `-SkipHashCheck` (its exe pin
covers the local dev build; CI gates on the archive hash instead).
(2) Update check: `build.rs` stamps THEPIT_BUILD_NUMBER (CI run number;
0 locally) / THEPIT_BUILD_COMMIT / THEPIT_BUILD_EPOCH; `AboutInfo` carries
them; new commands `check_for_updates` (GitHub releases API per platform
channel — macos `nightly`, windows `windows-nightly`; compares the
"Build #N" marker in the release notes, dev builds fall back to
release-vs-compile date) and `open_release_url` (GitHub allowlist);
Settings gains an Updates card (build info + check button + open download
page). Both workflows pass THEPIT_BUILD_NUMBER and write "Build #N" into
the release notes. (3) Housekeeping: run 52145162801 (2fc82ed) was
CANCELLED by a GitHub runner-allocation incident (steps=0, 15 min, empty
logs) — not a code failure; the next run (047525a) passed with the same
code. The macos diagnostic commit 2fc82ed (minos+SDK reporting) is
verified green by it.

**Quarantine-free install path (2026-12-27, after playback worked and the
user ruled out an Apple Developer account):** without Developer ID +
notarization the browser-download path can never skip Gatekeeper (Apple
policy — a browser-downloaded .app carries com.apple.quarantine and is
blocked). But the flag is applied by the downloading app: curl downloads
carry none, and Gatekeeper only evaluates quarantined files — so a
terminal install opens without `xattr`. Added: (1) workflow step publishing
each master build as a rolling GitHub release tagged `nightly` (gh CLI,
delete+recreate, DMG asset; `permissions: contents: write` added — if the
repo's default token permissions are read-only this step 403s until
Settings → Actions → General → Workflow permissions allows read-write);
(2) `scripts/install-mac.sh` — curls the nightly DMG, mounts it, replaces
/Applications/The Pit.app (bash 3.2; `|| true` on the URL-extraction
pipeline so `set -e` shows the friendly error instead of dying silently);
(3) README: the recommended one-liner `curl … install-mac.sh | bash`, the
browser-path xattr note reworded, nightly-release mention, and the
diagnostic wording fixed (minos + newest SDK — the previous line printed
the misleading "needs macOS >= 11.0" minos floor; real constraint is the
SDK the bottles were compiled against). The CI run queued for the
diagnostic commit (52145162801) verifies the otool diagnostic; this commit
adds the release step on top.

**Playback works end-to-end (2026-12-27, user's M2, macOS 15.6.1):** after
installing the macos-15 build (run 52032378397 attempt 2 — attempt 1 was
cancelled by a GitHub runner-allocation incident, not by us; artifact
thepit-macos-arm64, 35.2 MB) and clearing the quarantine attribute, the app
plays: the SDK-15 mpv bundle loads (the SIGABRT / libplacebo-libc++
mismatch is gone — the macos-15 runner's brew bottles are compiled against
the 15 SDK), the stream comes from the server and the engine runs. The CI
diagnostic confirmed the story from the log — but printed "needs macOS >=
11.0": it reported LC_BUILD_VERSION **minos** (brew's arm64 floor, 11.0
for every bottle), while the binding constraint is the **SDK** version the
bottles were compiled against (the 26-SDK build broke 15.6.1 via missing
libc++ symbols). The diagnostic now extracts minos+sdk in one otool pass
per dylib and phrases the requirement off the newest SDK ("needs macOS >=
<newest sdk>"); synthetic-tested (oldest/newest tracking, missing
LC_BUILD_VERSION, set -e survival) and bash -n clean.

Open friction (user asked to eliminate it): the browser-downloaded DMG
still carries com.apple.quarantine and Gatekeeper blocks the unsigned /
un-notarized app on macOS 15+ (right-click → Open was removed), so the
first launch needs `xattr -dr com.apple.quarantine` (or System Settings →
Privacy & Security → Open Anyway). The only real fix is Developer ID
signing + notarization + stapling in CI — requires a paid Apple Developer
Program account ($99/yr). Awaiting the user's decision; if they have an
account, the CI wiring is: .p12 Developer ID Application cert + password,
app-specific password (or App Store Connect API key) + team id as repo
secrets, Tauri's APPLE_* env vars (or manual codesign + xcrun notarytool +
stapler) between the .app and the .dmg steps.

**macos-15 pin run died silently in the new diagnostic (2026-12-27, run
52031708803 on f7dee4e):** the SIGABRT root cause was confirmed from the
user's M2 (macOS 15.6.1) terminal: `dyld: Symbol not found:
std::__1::__from_chars_floating_point<double> … Referenced from:
libplacebo.387.dylib (built for macOS 26.0 which is newer than running OS)
Expected in: /usr/lib/libc++.1.dylib` — the macos-latest runner is on
macOS 26 and its bottles reference libc++ symbols missing on 15.x, so the
workflow is pinned to `runs-on: macos-15` (Sequoia bottles target the 15
SDK and run on 15+). But the first macos-15 run failed 83 s in — exit 1
with NO message, right after the mpv smoke test (mpv v0.42.0 /
libplacebo v7.387.0 / FFmpeg 9.0.2 printed fine; brew sequoia bottles,
staging, rewrites and signing were all green): the new "oldest build
target" diagnostic ran `vtool -show-builds` inside a plain assignment
under `set -euo pipefail`; when vtool failed on the first dylib the
command-substitution pipeline returned non-zero and the shell died
silently (its stderr was /dev/null'd). Fix: the diagnostic now uses
`otool -l` (already a script dependency) with the pipeline `|| true` —
verified against synthetic otool output (4/4 cases + set -e survival) and
`bash -n` clean. The diagnostic can no longer kill a build.

**First real playback died — brew bottles too new for the user's macOS
(2026-12-27, user's M2 on macOS 15.6.1):** starting a track showed
«Connection lost — reconnecting…» and then gave up: the app log carried
`mpv_load_failed: mpv_exited: signal: 6 (SIGABRT)` — mpv aborted at spawn
before creating its IPC socket, and the cause was invisible because the
engine ran mpv with stderr nulled. Running the bundled mpv in Terminal
revealed it: `dyld: Symbol not found:
std::__1::__from_chars_floating_point<double> … Referenced from:
libplacebo.387.dylib (built for macOS 26.0 which is newer than running OS)
Expected in: /usr/lib/libc++.1.dylib`. The macos-latest runner is on macOS
26 and its bottles reference libc++ symbols missing on 15.x. Fixes:
(1) workflow pinned to `runs-on: macos-15` (Sequoia arm64 — its bottles
target the 15 SDK and run on 15+, symbols are only added over time);
(2) `mpv.rs` now mirrors mpv's stderr into `thepit.log` (target `mpv`,
Bearer-redacted) so startup failures are self-diagnosing from Settings →
Logs; (3) `build-mac.sh` prints the oldest LC_BUILD_VERSION target among
staged dylibs (vtool) — the DMG's real minimum macOS now shows in the CI
log; (4) README: Gatekeeper note corrected for macOS 15+ (right-click →
Open no longer works; xattr / System Settings) + the mpv ≥ 15 requirement.
Diagnostics landed as d47aa5a (41/41 cargo tests green, bash -n clean);
runner pin + docs on top.

**DMG delivered; first launch hit the Gatekeeper wall (2026-12-27, run
52027890108 on 347be5d = SUCCESS in 13.8 min):** the arm64 DMG (34.7 MB,
artifact `thepit-macos-arm64`, valid to 2027-01-10) built clean — mpv
staging green end to end, `thepit-desktop` compiled (the 2 remaining
warnings are dead-code notes elsewhere in the lib, mac.rs is clean). The
user installed it on their M2 Mac and macOS refused to open the app: the
bundle is unsigned (no Apple Developer ID) and the browser-downloaded DMG
carries `com.apple.quarantine`, which Gatekeeper enforces for unverified
apps. `xattr -dr com.apple.quarantine "/Applications/The Pit.app"` (the
line build-mac.sh prints at the end of every build and README.md already
documents) removed the flag — the app then launched: the main binary
carries the arm64 linker's automatic ad-hoc signature, which is enough for
local execution once quarantine is gone. Permanent fix = Developer ID +
notarization (needs a paid Apple developer account, out of scope for now).
Note: the docs-only run for 4769fa1 was cancelled — harmless, its build
content is identical to the successful one.

**Third CI run — mpv staging fully green, mac.rs E0133 (2026-12-27, run
52025460421 on 4e63bbc):** the rpath fix worked — staging completed end to
end (smoke test printed `mpv v0.42.0`), frontend typecheck+vitest passed,
cargo got all the way to compiling `thepit-desktop` itself and then failed
with 6×`error[E0133]: use of extern static` in `src/media_keys/mac.rs`
lines 138–143: the `MPMediaItemProperty*` / `MPNowPlayingInfoProperty*`
keys (extern statics) were read in the `keys` array inside the safe `update()`
fn. Plus 2×`unused_unsafe` warnings: inner `unsafe` blocks in the seek
handler closure (mac.rs 90–91) were lexically nested under `init()`'s
`unsafe` block. Fixes in `347be5d`: the `keys` array is wrapped in
`unsafe { [...] }`; the redundant inner `unsafe` keywords in the closure are
removed (Rust's unsafe checking is lexical, the outer block covers them).
The log showed exactly 6 errors + 2 warnings and nothing else for
thepit-desktop, so the lib should now compile; the remaining steps (tauri
bundle + DMG) are standard on the runner. NOTE: one earlier "commit 497e59c
+ push" in this session reported success but never landed (reflog, ls-remote
and the GitHub API all disagreed) — every push is now verified with
`git ls-remote` + the check-runs API before being reported.

**Second CI failure — @rpath references + bash 3.2 arithmetic (2026-12-27,
run 52023588704 on 86c6178, logs read autonomously via the CI-monitor
automation's token):** the two-phase staging itself worked (no false
conflict), but phase 2 died on `unresolvable relative dylib reference:
@rpath/libbrotlicommon.1.dylib (in libbrotlidec.1.dylib)` — brew's brotli
libraries reference each other through @rpath, so libbrotlicommon was never
discovered via an absolute path and never staged. The log also exposed a
silent bug: `version_ge` broke on the runner's bash 3.2 — `for ((i <
${#a[@]} || i < ${#b[@]}))` misparsed (`((: i < 3 || i < 3]: syntax
error`), the function returned 0 and both version checks silently passed.
Fixes: (1) relative references are resolved during phase 1 — first next to
the referencing file's own directory (@loader_path/@executable_path deps),
then through its LC_RPATH entries (rpath values are directories; the
dependency basename is appended), then through the standard brew lib dirs;
hits under /usr/lib + /System are left alone (their rpaths resolve on every
Mac); truly unresolvable references are collected during the traversal and
reported together as a fatal list (one shot, not first-offender-dies).
(2) bash 3.2 hardening everywhere: `version_ge` rewritten with `[ ]`
comparisons and separate array assignments; the BFS `while (( qi <
${#queue[@]} ))`, arg parsing `(( $# > 0 ))` and the `--mpv` guard converted
to `[ ]` form. The whole script was rewritten in one pass (targeted edits
kept mismatching on invisible bytes) and is `bash -n` clean; version_ge was
unit-checked via Git-bash (1.92.0>=1.92.0, 22.5<22.12, 24.1>=22.12,
1.93>=1.92, 20.19>=20.19, 20.18<20.19 — all pass).

**CI moved to master + mpv-staging false-conflict fix (2026-12-27, user ran
the workflow):** the user made the repo public (standard macOS runner minutes
are free there), merged `init` into `master` (squash, PR #1 «Init») and ran
the workflow manually from `master` (run 52022643550) — it failed in mpv
staging with `dylib name conflict: libavcodec.63.dylib`, a false positive.
Root cause: the single-pass BFS compared each dependency against the
already-staged copy with `cmp`, but staged copies had already been rewritten
by install_name_tool while their own dependencies were being traversed, so
the bytes differed; ffmpeg libraries are referenced via both the `opt/` and
the `Cellar/` paths, so the clash was guaranteed (the install_name_tool
“invalidates the code signature” warnings in the log are expected noise —
phase 3 re-signs everything afterwards). Fix: two-phase staging — phase 1
traverses the graph without touching staged copies (queue holds staged
paths; dedupe compares the dependency against the recorded untouched brew
source in a TSV map), every install_name_tool edit is recorded (TSV,
`sort -u`-deduped, no-op `@loader_path` self-references skipped) and applied
in phase 2; the sign / leftover-scan / smoke-test phases are unchanged. The
workflow (renamed «macOS DMG») now also auto-runs on every push to `master`
besides workflow_dispatch, timeout 90 → 120 min. Per user instruction, work
continues on `master`; the stale `init` branch is left as is.

**Manual macOS DMG workflow (2026-12-27, user request «add github action with
manual start … plug and play dmg»):** new `.github/workflows/macos-dmg.yml`
in the pit repo — `workflow_dispatch` only, `macos-latest` (Apple
Silicon/arm64), `timeout-minutes: 90`: checkout → setup-node 22 (+ npm
cache) → cargo registry/git cache → `brew install mpv` (the bundling
source) → `./scripts/build-mac.sh` (npm ci, typecheck + vitest, mpv staging
with install_name_tool/ad-hoc signing/smoke test, `tauri build`) →
artifact `thepit-macos-arm64` (the DMG only, 14-day retention,
`if-no-files-found: error`) + a step-summary line with the DMG size. YAML
validated with js-yaml. The workflow lives on `init` — the default branch
`master` is a stale stub, so the Run-workflow branch dropdown must select
`init` (documented in the workflow header comment + README). Private-repo
cost note: macOS minutes bill ×10; a cold run is ~30–50 min wall time. No
`target/` cache yet (it would carry the multi-hundred-MB bundle/ output) —
only the cargo registry and npm are cached.

**mpv bundled into the macOS app (2026-12-27, user follow-up «добавь mpv в
бандл»):** `scripts/build-mac.sh` now stages mpv into
`src-tauri/resources/mpv/` (flat) before `tauri build`, so the existing
`resources/mpv/*` bundle glob ships it and the resolver's resource-dir
searches find it inside the .app — no Rust changes. Staging: source mpv
(`--mpv` flag → `$THEPIT_MPV` → `brew --prefix`/bin/mpv → PATH →
`/opt/local/bin/mpv`); BFS over `otool -L` copying every non-system dylib
(`/opt/homebrew/*`, `/usr/local/*`, `/opt/local/*`; `.framework` deps and
unresolvable @rpath/@loader_path refs abort with a pointer to
`--no-bundle-mpv`); `install_name_tool -change` rewrites every reference to
`@loader_path/<basename>` (including re-references to already-staged dylibs —
the rewrite must not be skipped on the dedupe path); `-id` + ad-hoc
`codesign -s -` on every staged file (install_name_tool invalidates brew's
signatures; arm64 requires at least ad-hoc ones); a leftover scan (any
remaining brew-path reference is fatal — it would load on the build machine
but break on a friend's Mac); and a `mpv --version` smoke test. New flags:
`--bundle-mpv` (default) / `--no-bundle-mpv` / `--mpv PATH`. Script is
bash-3.2 compatible (macOS `/bin/bash`); `bash -n` clean via Git-bash. The
target machine needs nothing installed — the DMG is self-contained for
playback (arm64-only when built on Apple Silicon; DMG grows by the ffmpeg &
co. dylib tree). First real run pending on the user's M2 Mac.

**macOS build prep (2026-12-27, user request: build for an Apple M2 Mac on
their own machine):** new `scripts/build-mac.sh` — checks Xcode CLT, rustc
>= 1.92, Node >= 20.19||>= 22.12 (Vite 8 engines), runs `npm ci`, typecheck +
vitest (skippable with `--skip-tests`), `npm run tauri build`, lists the
`.app`/`.dmg` artifacts and warns about mpv + Gatekeeper; companion
`README.md` (new, Russian) documents prerequisites and the dev loop.
Cross-compiling from Windows is impossible, and `cargo check --target
aarch64-apple-darwin` dies inside `ring` (needs a darwin C cross-compiler),
so `media_keys/mac.rs` was verified **statically** against the vendored
sources in the cargo registry (objc2 0.6.5, objc2-foundation 0.3.2,
objc2-media-player 0.3.2 — default features cover every class/constant used,
block2 0.6.2): `sharedCommandCenter`/`defaultCenter` return `Retained<_>`,
all command accessors return `Retained<MPRemoteCommand>`,
`addTargetWithHandler` takes `&DynBlock<dyn Fn(NonNull<MPRemoteCommandEvent>)
-> MPRemoteCommandHandlerStatus>` and `RcBlock` derefs to `Block`/`DynBlock`
(`DynBlock<F> = Block<F>` alias); `NonNull<T: RefEncode>: Encode` so
`EncodeArgument` holds; `MPRemoteCommandHandlerStatus::Success` and
`MPNowPlayingPlaybackState::{Playing,Paused,Stopped}` are associated consts;
`NSDictionary::from_slices` bounds hold for `NSString` keys
(`NSCopying` + `CopyingHelper<Result=NSString>` in generated/NSString.rs);
`NSNumber::new_f64` exists (number.rs) with `NSNumber` living in
generated/NSValue.rs behind the already-enabled `NSValue` feature. **One real
bug found and fixed:** `objects.iter().map(|obj| obj.as_ref())` cannot
compile — `Retained<AnyObject>: AsRef<U>` forwards to `AnyObject: AsRef<U>`
and `AnyObject` implements no `AsRef`; replaced with `&**obj` (Deref). Also
removed a no-op `unsafe` around the static keys array (`unused_unsafe`).
`tauri.conf.json` `minimumSystemVersion` 10.15 → **11.0** (Apple Silicon
floor; the M2 build is arm64-only). mpv is NOT bundled on macOS
(`resources/mpv/*` is gitignored, only `.keep` is committed; the resolver
falls back to PATH → `/opt/homebrew/bin/mpv`), so playback needs
`brew install mpv`. First real compile still pending on the Mac.

**Project rename: PceMusic → The Pit / «Яма» (2026-12-24, user request):**
the desktop client is now **The Pit** (English UI) / **«Яма»** (Russian UI).
Localized strings: i18n `app.name` + 7 sibling keys per locale (connect
title, device-token hint, remote-control description, About
title/description/mpv notice, boot line); the sidebar brand now renders
`t("app.name")` (was a hardcoded string) and `main.ts` sets `document.title`
after the locale is applied, so the window title follows the UI language.
Native chrome localizes at runtime: new `display_name(language)` helper in
`lib.rs` («Яма» when `settings.language == "ru"`, else "The Pit") feeds the
tray menu/tooltip (`setup_tray` now takes the language, captured from
settings in `bootstrap`), the track-notification fallback (`notify_track` /
`track_title` take a name parameter) and the tray tooltip built in
`state.rs`. Technical identity renamed too (clean break, user-approved):
bundle id `com.thepit.desktop`, keyring service `ThePit`, log file
`thepit.log`, crate/bin `thepit-desktop` (+ lib `thepit_desktop_lib`), mpv
pipe/socket `thepit-mpv-*`, mpv env `THEPIT_MPV` (was `PCEMUSIC_MPV`, also
in `scripts/fetch-mpv.ps1`), user agent `ThePit/<version>`, mpv
`--audio-client-name=The Pit`, default device name "The Pit", MPRIS
`org.mpris.MediaPlayer2.thepit` (identity "The Pit"). Sibling plugin project
moved `midi-mixer-pcemusic/` → `midi-mixer-thepit/` (`git mv`, staged):
plugin id/name `com.thepit.midi-remote` "The Pit Remote", assignment id
`thepit` ("The Pit"), class `ThePitClient`; the README's stale
`PCEMUSIC_CONTROL_PORT` note was fixed (the port lives in the app's
Settings → Remote control). Consequence: the next launch starts fresh — old
settings/logs/token stay under `%APPDATA%\com.pcemusic.desktop` plus the old
keyring entry; sign in again after reinstalling, and remove the old
`C:\Program Files\PceMusic` install. Gates: cargo test 41/41, typecheck +
24 vitest + vite build green, plugin tsc + 3 node:test green. Installers
rebuilt 2026-12-24 under the new name: `msi/The Pit_0.1.0_x64_en-US.msi` +
`msi/The Pit_0.1.0_x64_ru-RU.msi` (50.65 MiB each),
`nsis/The Pit_0.1.0_x64-setup.exe` (37.32 MiB), bare binary
`release/thepit-desktop.exe`; release compile 1m34s, only the benign `.rsrc
merge` linker notice. The old `PceMusic_*` artifacts from earlier builds are
still in `bundle/` (stale — use the new ones).

**Player bar: volume survives radio mode (2026-12-24, user report):** with
a station playing, the proximity chips («Ближе»/«Шире») share the right grid
column and the old rule `.player-bar.radio-on .volume-wrap { display: none; }`
hid the volume entirely. Fix (CSS only, `styles.css`): the hide rule is gone;
`.volume-wrap` is now shrinkable (`flex: 0 1 130px; min-width: 64px`) so a
tight right column squeezes the slider instead of dropping it; and
`.player-bar.radio-on` rebalances the grid to
`minmax(200px,1fr) minmax(320px,1.6fr) minmax(300px,1fr)` so the wider right
track fits chips + full volume + queue even at the 960 px window minimum.
Verified with a headless-Edge probe against the real styles.css: at
960/1100/1250 px with radio on the right column is 300/300/328 px and chips
(119) + volume (130) + queue (30) fit with zero overflow; the volume slider
was also observed shrinking gracefully (to 96 px) with wider chips and no
overflow; radio-off layout unchanged. Gates re-run: typecheck + 24 vitest +
installers rebuilt (MSI 50.65 MiB en-US/ru-RU, NSIS 37.30 MiB).

**Like hearts + scroll memory (2026-12-24, two user-reported desktop bugs):**
(1) A track like did not show until re-entering the view: every list built
`likedIds` as a one-shot `favoriteTrackIds` snapshot and nothing re-rendered
on store changes (only the library synced hearts, locally). Fixed centrally
in `components/track-list.ts`: rows read the like state live from the store,
like buttons carry a `data-like` marker, and one shared subscription (armed
on first list creation, browser only) flips every mounted row's heart in
place when `favoriteTrackIds` changes — static shelves and virtualized lists
alike. The `likedIds` option was removed from `TrackListOptions` (all call
sites dropped it) together with the library's local `syncTrackLikes` +
subscription, now redundant. (2) Scroll position was lost on back navigation
because every route change remounts the view from scratch: new
`lib/scroll-memory.ts` (`rememberScroll`/`recallScroll`, a route-keyed Map) —
each view remembers `parts.scroll.scrollTop` in `destroy()` and recalls it
after its first content render (library/search/playlist gate it to the first
load so later searches/mutations still reset; artist recalls after the
soft-fail sections; settings after the first render). Keys: `home`, `radio`,
`favorites`, `later`, `settings`, `search:<query>`, `library:<tab>`,
`mix:<kind>`, `album:<artist>|<album>`, `artist:<artist>`, `playlist:<id>`.
A headless-Edge probe confirmed the page-level `.view-scroll` is the real
scroller in the album/mix/playlist/favorites layout (the inner
`.track-scroll` stretches to full content height and never scrolls), so all
memory targets `parts.scroll`. Verified: CDP harness against the real
modules (like → store update → heart flips in both list types, zero page
errors), typecheck + 24 vitest (3 new scroll-memory tests) + vite build
green; installers rebuilt 2026-12-24: `cargo tauri build --target
x86_64-pc-windows-gnu` (release 1m18s) → MSI en-US/ru-RU 50.64 MiB + NSIS
37.30 MiB, only the benign `.rsrc merge` linker notice.

**Localhost control endpoint & MIDI Mixer plugin (2026-12-21):** new
`src/control.rs` runs a loopback TCP server speaking a line-delimited JSON
protocol; it maps `play/pause/toggle/stop/next/previous/volume/mute/status/ping`
onto the existing `AppState` methods (`set_playing`/`skip`/`previous`/
`set_volume`/`set_muted`) — the same paths the tray, media keys and UI use. The
port and enabled flag are **persisted settings** (`control_port` default 8791,
`control_enabled` default true; `settings.rs` sanitize falls back on port 0) and
are editable from a new Settings «Remote control» card. `control::spawn` watches
a `tokio::sync::watch` channel of `ControlConfig`, so `update_settings`
**rebinds / stops / starts the endpoint at runtime** — no app restart. A new
`control_status` command returns `{enabled, port, running, error}` (stored via
`AppState::set_control_runtime`); the Settings card shows «Listening on
127.0.0.1:<port>» / «off» / the bind error. Spawned from `bootstrap()` in
`lib.rs`, fail-soft (bind failure is logged, surfaced and retried). Frontend:
`Settings` gained `control_port`/`control_enabled`, plus `ControlStatusDto` +
`api.controlStatus()`, the `views/settings.ts` control card (toggle + port
input + live status line), 11 i18n keys (en+ru) and `.setting-control .input` /
`.control-status` CSS. The sibling top-level project `midi-mixer-pcemusic/` is
the client: a MIDI Mixer plugin (TypeScript) exposing a PceMusic volume/mute
Assignment plus Play-Pause / Previous / Next ButtonTypes, with a queued,
auto-reconnecting TCP client (3 node:test cases, `tsc` green). Gates: 41 lib
tests green (settings +4, control 5), `cargo check` clean; frontend typecheck +
21 vitest + build green. Installers rebuilt 2026-12-21 with the endpoint:
`cargo tauri build --target x86_64-pc-windows-gnu` (release 1m09s) → MSI
en-US/ru-RU 50.64 MiB + NSIS 37.31 MiB (bundled mpv), only the benign `.rsrc
merge` linker notice.

**Artist card albums split 2026-12-20 (§5.18):** the server's
`/api/albums?artist=` now returns the artist's own albums (artist is the album
credit — `album_artist` tag, else the album's primary artist); the new
`?kind=collections` returns the albums the artist appears on tracks of without
owning them. The artist view gained a «Сборники» shelf between «Альбомы» and
«Похожие артисты» (`kind` plumbed through `AlbumsQuery` → `api.albums`), the
header subtitle now counts «N треков · M альбомов · Q сборников»
(`formatCount` plural kind `collections`), i18n keys `artist.collections` +
`collections.*` (en+ru); cargo 34/34, typecheck + 21 vitest + build green.

**Rust core: compiles clean and all 34 unit tests pass** (`cargo
+stable-x86_64-pc-windows-gnu test`); the only remaining build warning is the
benign GNU-ld `.rsrc merge failure: multiple non-default manifests` notice.
**Album-end radio handoff fixed 2026-12-19** (§5.17): mpv's persistent `pause`
property froze the post-handoff radio stream (UI showed pause, no sound);
`MpvEngine::load` now clears pause after an autoplay load.
All dead-code warnings are gone. **Frontend: complete first pass —
`npm run typecheck && npm run test && npm run build` all green** (21 vitest
tests, 47 modules bundled). **Installers: built with bundled mpv** —
`scripts/fetch-mpv.ps1` provisions + SHA256-verifies the engine into
`src-tauri/resources/mpv`; MSI (en-US + ru-RU, 50.62 MiB) and NSIS
(37.28 MiB) in `src-tauri/target/x86_64-pc-windows-gnu/release/bundle/`
(§2). **Diagnostics log + Settings card added 2026-12-19** (§5.15):
`<config>/logs/pcemusic.log` records Rust/API/playback/webview errors;
Settings → Diagnostics & logs has View / Copy / Open folder. Installers
rebuilt after it. Next up: Rust integration tests, CI workflow,
`fetch-mpv.sh`, README (§6.1, §6.3).

Product: **The Pit** (EN) / **«Яма»** (RU) — Tauri v2 desktop client for the
musik server (`:8787`). Bundle id `com.thepit.desktop`, keyring service
`ThePit`, window 1280×800 / min 960×600. Pure API client: the webview never
calls the server directly (CORS); all HTTP goes through Rust commands.
Bearer-only auth (no cookies/CSRF). Tokens never enter the webview.

---

## 0. Maintenance rule — keep this file up to date

**This document is the live source of truth for the desktop build. Every
meaningful change to the project MUST be followed by an update to this file
in the same work session — do not leave it stale.**

Update it whenever any of these happens:

- A new file/module is added, renamed, or deleted (section 2 tree + line/test
  counts where noted).
- A module goes from "written, uncompiled" to "compiles/tests green", or a
  known risk in section 5 is resolved or newly discovered — move it between
  sections accordingly.
- A work item in section 6 is completed: tick its checkbox (or move it to a
  "Done" list) rather than deleting it, so progress stays visible.
- An architecture decision changes or a server-contract fact is re-verified
  differently (sections 3–4).
- The toolchain, env block, or pinned mpv version changes (section 1).
- Constraints or user instructions change (section 7).

Mechanics: bump the **"Last updated"** date at the top, keep the section
structure stable (tools and future sessions navigate by section number), and
prefer short factual edits over rewrites. If work stops mid-way (compile
errors pending, half-finished module), record exactly where it stopped here so
the next session can resume without re-deriving context.

---

## 1. Toolchain (this machine)

| Tool | Location / notes |
|------|------------------|
| Rust | rustup, `stable-x86_64-pc-windows-gnu` toolchain installed |
| cargo | `C:\Users\PrepConcedePC\.cargo\bin\cargo.exe` |
| GCC (linker) | `C:\Users\PrepConcedePC\tools\mingw64\bin` (WinLibs) |
| MSVC linker | **unavailable** (no elevation) — all local builds use the GNU target |
| mpv | `C:\Users\PrepConcedePC\tools\mpv\mpv.exe` v0.42.0-269-gafd386480. **Two different hashes**: the old §1 pin `F91B579E…` referred to a download archive; the locally installed exe (and the one `scripts/fetch-mpv.ps1` bundles) hashes to `96339A38…1F0` (verified 2026-12-17). `THEPIT_MPV` env for manual tests (renamed 2026-12-24, was `PCEMUSIC_MPV`). |
| Node | fnm alias dir `C:\Users\PrepConcedePC\AppData\Roaming\fnm\aliases\default` (node v26.15.0 / npm 11.21.3); not on default agent-shell PATH |
| Python | not on PATH (repo tooling only; not needed for desktop build) |

Per-session env for Rust builds (from `desktop-app/src-tauri`):

```bat
set "PATH=C:\Users\PrepConcedePC\tools\mingw64\bin;C:\Users\PrepConcedePC\.cargo\bin;%PATH%"
set "CARGO_HOME=C:\Users\PrepConcedePC\.cargo"
set "RUSTUP_HOME=C:\Users\PrepConcedePC\.rustup"
set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu"
set "CARGO_TARGET_DIR=E:\Programming\musik\desktop-app\src-tauri\target"
cargo test
```

**GNU-toolchain gotcha:** rustup's *default* toolchain on this machine is
`stable-x86_64-pc-windows-msvc` (MSVC only); the GNU toolchain is installed
but not default. Plain `cargo`/`cargo tauri` therefore fails with "Target
x86_64-pc-windows-gnu is not installed". Either pass
`+stable-x86_64-pc-windows-gnu` explicitly **or** export
`RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu` (required for
`cargo tauri build`, which shells out to plain `cargo`).

Frontend: `npm install` done (42 pkgs). `npm run typecheck|test|build` must be
run with the fnm alias dir prepended to PATH. Committed cargo config stays
clean; the GNU-target override lives only in session env.

---

## 2. Repository layout (what exists now)

```
desktop-app/
  PLAN.md                    authoritative plan (§1–§14)
  STATUS.md                  this file
  package.json, tsconfig.json, vite.config.ts, vitest.config.ts,
  index.html, .gitignore     frontend scaffolding — DONE
  src/
    main.ts                  boot, phases (boot/connect/main), router,
                             events, keyboard shortcuts — DONE
    api.ts                   typed invoke wrappers (all commands) + event
                             subscriptions + error→i18n mapping — DONE
    app-state.ts             store, route+history, status/cache refreshers — DONE
    actions.ts               shared track/album/artist actions + context menu — DONE
    styles.css               Spotify-style dark UI tokens/layout — DONE
    types.ts                 frontend DTOs + Tauri command types — DONE
    logging.ts               webview→Rust log pipe + global error/console
                             capture (`log_frontend`) — DONE
    lib/format.ts            time/count formatting, track helpers — DONE
    lib/store.ts             tiny pub/sub store — DONE
    lib/library.ts           library tab/sort options + shuffle seed — DONE
    lib/log-format.ts        error/console formatting + truncation — DONE
    lib/scroll-memory.ts     per-route scroll offset memory (2026-12-24) — DONE
    i18n/en.ts, i18n/ru.ts   translations + plural keys — DONE (all keys)
    i18n/index.ts            t() w/ params+fallback, formatCount (PluralRules) — DONE
    i18n/logic.test.ts       24 vitest tests (i18n/errors/format/store/
                             library options/log formatting/scroll memory) — DONE
    components/              dom.ts, icons.ts, artwork.ts (data-URL cache),
                             cards.ts, toast.ts, context-menu.ts, modal.ts
                             (confirm/prompt), playlist-picker.ts,
                             track-list.ts (virtualized ROW_H=56 + simple +
                             live like-button sync via store subscription),
                             sidebar.ts, topbar.ts, player-bar.ts (drag-safe
                             sliders), queue-panel.ts, banner.ts,
                             connect.ts (3 sign-in modes),
                              window-controls.ts (frameless min/max/close) — DONE
    views/                   view.ts (page/header helpers), home, search,
                             radio, library (tracks/artists/albums tabs), mix,
                             album, artist, playlist (remove/
                             reorder/add-tracks modal), favorites, later,
                             settings (incl. Diagnostics & logs card) — DONE
  src-tauri/
    Cargo.toml               `crate-type = ["rlib"]` (see §3); GNU-target build — DONE
    Cargo.lock, build.rs, tauri.conf.json,
    capabilities/default.json, icons/* (full set incl. android/ios)  — DONE
    resources/mpv/.keep      bundled-mpv location (fetch-mpv script not yet written)
    src/
      api/mod.rs (823 L)     typed Bearer-only HTTP client (logs failed
                             requests) — DONE
      api/models.rs (874 L)  DTOs + request payloads — DONE
      logging.rs (216 L)     diagnostics file log: `<config>/logs/
                             thepit.log`, 5 MB rotation, UTC timestamps,
                             panic hook, Bearer redaction, tail reader + 2 tests — DONE
      engine/mod.rs          AudioEngine trait, variant_url, EngineEvent — DONE
      engine/mpv.rs (824 L)  mpv subprocess + JSON IPC impl + watcher — DONE
      engine/mpv_ipc.rs      IPC parser/serializer + duplex-stream tests — DONE
      engine/resolve.rs      mpv binary resolver + tests — DONE
      session.rs (449 L)     SessionMeta, advance_action, queue_radio_handoff,
                             clamp_position + 6 tests — DONE
      settings.rs            Settings + device_name + tests — DONE
      auth.rs                SecretStore (keyring + file fallback) + tests — DONE
      telemetry.rs           event builder/ids, DEVICE_ID, 4 s interval + tests — DONE
      notify.rs              track notifications — DONE
      tray.rs                tray + menus + quit-before-exit fix — DONE
      window_state.rs        window position/size/maximized memory — DONE
      media_keys/mod.rs      MediaCommand/MediaInfo/MediaControl trait — DONE
      media_keys/win.rs      SMTC via windows 0.61 — COMPILES (active on Windows)
      media_keys/linux.rs    MPRIS via zbus 5 — cfg-gated, not compiled on Windows
      media_keys/mac.rs      MPRemoteCommandCenter via objc2 — cfg-gated, not compiled
      state.rs (2984 L)      AppState + full playback orchestration + 2 ladder
                             tests — DONE, compiles
      commands.rs (889 L)    ~60 #[tauri::command] wrappers (incl.
                             log_frontend/logs_info/logs_tail/open_logs_dir)
                             + 2 tests — DONE
      control.rs             localhost control endpoint (line-JSON over TCP,
                             settings-driven port/enable, watch-rebind) + 5 tests
      lib.rs (299 L)         bootstrap: config/logging/settings/secrets/engine
                             probe/tray/media keys/control endpoint/loops/
                             single-instance/close-to-tray — DONE
      main.rs                tauri entry — DONE
```

Also: `desktop-app/dist/` now holds the **real Vite build output** (the
`generate_context!` placeholder `index.html` was replaced by `npm run build`;
rebuild after frontend changes before `cargo` builds).

**Installer build (2026-12-17, first success):** `npm run tauri -- build
--target x86_64-pc-windows-gnu` with `RUSTUP_TOOLCHAIN=stable-x86_64-pc-
windows-gnu` (see §1 gotcha) → release compile 2m, WiX + NSIS toolsets
auto-downloaded by the Tauri CLI. Artifacts under
`src-tauri/target/x86_64-pc-windows-gnu/release/bundle/`:
`msi/PceMusic_0.1.0_x64_en-US.msi` (3.05 MB),
`msi/PceMusic_0.1.0_x64_ru-RU.msi` (3.06 MB),
`nsis/PceMusic_0.1.0_x64-setup.exe` (2.25 MB); bare binary
`release/pcemusic-desktop.exe` ≈ 5.9 MB. Only the benign `.rsrc merge`
linker warning.

**Rebuild with bundled mpv (2026-12-17):** `scripts/fetch-mpv.ps1` (new)
provisions `src-tauri/resources/mpv/` from a local mpv install
(`-SourceDir` → `PCEMUSIC_MPV` → `~/tools/mpv`), **verifying SHA256
`96339A3869BDBAEB4DDE87BD38BADA73DFDD7AC36A9B8B3139A27D947E5DC1F0`
(mpv v0.42.0-269-gafd386480) before copying** — mismatch is fatal. It
copies `mpv.exe` + `d3dcompiler_43.dll` + portable `mpv/` config dir;
`tauri.conf.json` already ships `resources/mpv/*`. Rebuilt installers:
`msi/…en-US.msi` and `…ru-RU.msi` **50.59 MiB** each,
`nsis/…-setup.exe` **37.25 MiB**; `mpv.exe` verified present inside the
MSI (WindowsInstaller COM file table). The installed app is now
self-sufficient for playback — no `PCEMUSIC_MPV` needed. Fetch script for
macOS/Linux (`fetch-mpv.sh`) still pending (§6.3).

Rust unit tests present: **30 total, all passing** — session 7, telemetry 4,
auth 3, mpv 2, mpv_ipc 3, resolve 3, settings 2, commands 2, state 2, logging 2,
notify 1. No compiler warnings besides the benign GNU-ld `.rsrc merge failure:
multiple non-default manifests` linker notice (test harness links fine).

Frontend checks: `npm run typecheck` clean (strict + noUnusedLocals),
`npm run test` 24/24 passing (pure logic only — node environment),
`npm run build` produces ~135 KB JS + 29 KB CSS. Run with the fnm alias dir
on PATH and `npm.cmd` (PowerShell execution policy blocks `npm.ps1`).

---

## 3. Key architecture decisions (locked)

- **Engine**: mpv subprocess behind `trait AudioEngine`; JSON IPC over Windows
  named pipe (`\\.\pipe\thepit-mpv-<pid>-<rand>`) / Unix socket in temp dir.
  Bearer token passed to mpv via
  `loadfile <url> replace -1 "start=…,http-header-fields=Authorization: Bearer <token>,pause=yes?"`
  — never logged; `sanitize_ipc_error`/`sanitize_detail` strip details;
  `EndFile` carries optional `error` → `EngineEvent::Failed(String)`.
- **Concurrency**: one `Arc<AppState>` managed by Tauri; `player:
  tokio::sync::Mutex<PlayerInner>` held for whole playback operations
  (mirrors mobile's single-threaded coroutine model); `ui: StdRwLock<PlayerState>`
  snapshot for quick reads (tray, media keys). Background loops: engine event
  poll (~100 ms), tick (500 ms), progress (4 s), state sync (5 s while
  playing && owned), server monitor (15 s).
- **Events to webview**: `player://state`, `player://position`,
  `player://track`, `server://status`, `auth://required`.
- **Auth**: 3 modes (token / password / user+pass with `device_name` and
  optional `profile_id`); token stored in OS keyring (file fallback);
  `POST /api/auth/token` returns the device token; `GET /api/auth/me`
  validates; 401 anywhere → `mark_auth_required("error.auth")`.
- **Playback semantics** mirror mobile `PlaybackController.kt` /
  `PlaybackRules.kt` / `PlaybackFailures.kt` / `PlaybackRestorer.kt`
  (generation counters, claim/sync of `/api/playback/state`, restore-on-idle,
  failure ladder: 1 compatible transcode retry → advance/stop for media
  errors; exponential backoff 1/2/4/8/15/15… capped 8 attempts for transient).
- **Errors are i18n keys** in `PlayerState.error` (`playback.claimedElsewhere`,
  `playback.unavailable`, `playback.restoreFailed`, `playback.unsupported`,
  `playback.syncFailed`, `playback.noMpv`, `playback.failed`,
  `playback.reconnecting`, `error.auth`, `error.network`, …); frontend `t()`
  falls back to the raw message for unknown keys.
- **Diagnostics log**: Rust `logging.rs` owns `<config>/logs/thepit.log`
  (UTC timestamp + level + target, 5 MB rotation to `thepit.log.1`, panic
  hook; `redact()` hides `Bearer <token>`). API failures, playback/engine
  failures, auth/server status and startup (version/OS/settings/mpv path +
  version) are logged from Rust; the webview forwards `console.error`/`warn`,
  `window.onerror` and `unhandledrejection` through the `log_frontend` command
  (`src/logging.ts`, bounded in-flight sends). Settings → Diagnostics & logs
  shows the path and offers View logs (modal tail via `logs_tail`),
  Copy to clipboard, Open folder (`open_logs_dir`). Never logs tokens.
- **Session/queue contract**: `playResponse` → `session_id,mode,kind,name,
  index,count,current,queue,tracks(fixed only),fixed`; events reply with
  `ok,next,queue,mode,next_id,ended,ignored,index,name,fixed[,tracks]`;
  radio tuning `POST /api/radio/start {session_id, proximity}`; fixed modes =
  `playlist|later|daily|listen|favorites` (session.rs `is_fixed_mode`).
- **`crate-type = ["rlib"]` only** in `src-tauri/Cargo.toml`: cdylib/staticlib
  are mobile-only leftovers, and the full dep tree as a DLL trips GNU ld
  "export ordinal too large" (65535 limit) on Windows/GNU.
- **`advance_action` matches mobile `PlaybackRules.advanceAction` exactly**:
  duplicate impression (same key + same non-empty impression, `!ended`) →
  early `KeepCurrent`; `ended || fixed || was_fixed` → `Stop` (radio handoff
  is controller-level, not in the rules).
- **Queue-exhausted handoff** (resolves old risk #4): the server sends
  `ended:true` for exhausted **fixed** lists too (`queue.go` → `NextID=0`);
  web (`app.js startQueueRadio`) and mobile (`PlaybackController`) both hand
  off to radio on `ended` with **no fixed check** → the desktop Stop branch
  hands off on `reply.ended && intended` regardless of fixed. `intended` =
  `want_playing` captured before the match (mobile `startGate.allows`
  equivalent, so a claim-lost/stopped player never starts radio); 15 s
  cooldown in `start_queue_radio_inner` breaks radio→ended→radio loops on
  tiny libraries.
- **Failure ladder lives in `state.rs` (`PlaybackFailures`)** as a 1:1 port of
  mobile `PlaybackFailures.kt` (1 compatible retry → advance/stop; transient
  backoff 1/2/4/8/15… capped 8 attempts) with dedicated unit tests. The
  earlier `session.rs` `Backoff`/`MediaRetry` duplicates were removed.
- **Pause→resume uses `engine.play()`** (fast path when mpv still has the
  track loaded); only fresh loads go through `loadfile` again, so resume never
  re-requests the stream. Claim semantics are preserved (resume goes through
  `begin_playback`'s claim PUT first).
- **Cross-device yield needs no polling**: the server rejects heartbeats from
  a device that lost ownership (`ok:false`); the desktop's 5 s sync loop
  pauses and shows `playback.claimedElsewhere`. Web's `pollPlaybackState`
  client-side check and a speculative `other_device_claimed` helper are not
  needed on desktop (mobile has neither either). Idle restore never claims
  (`want_playing=false`, no engine load, no PUT) — matches mobile
  "Idle restore never claims playback".

---

## 4. Server-contract facts verified from this repo

- `handleAuthToken` (`player/internal/api/auth.go`): single-user
  `{password}` → configured `MUSIK_API_TOKEN` (409 `no_api_token` if unset);
  multi-user `{username, password, device_name, profile_id?}` → device token;
  device name required, 1–128 chars (400 `device_name_required`).
- `/api/now` returns `session_id,mode,maturity,current,queue,name,kind,index,
  count,fixed,context_ids` (+ radio `name,anchor,next_source`; `tracks` for
  fixed modes) — `player/internal/api/session.go`.
- `GET /api/playback/state` → `{state: null}` or `{state, track}`;
  `PUT` body `{session_id,track_id,position_sec,listened_sec,playing,
  client_id,claim}` → `{ok, state}`; `claim:true` always overwrites,
  heartbeat `claim:false` applies only when `client_id` matches
  (`playback_state.go`). A loser heartbeat gets `ok:false` **with the current
  state** — the documented contract is that the losing device stops playing,
  which the desktop's 5 s sync loop implements (pause +
  `playback.claimedElsewhere`).
- Track-end path (`playback/events.go` → `Engine.Advance`): reply includes
  `next_id, ended = (next_id == 0)`.
- Session/event replies always carry `queue` as a JSON array: Go nil slices
  serialize as `null`, so `Session.Upcoming()` normalizes nil to `[]`
  (`playback/enqueue.go`); desktop DTOs additionally decode `null` collections
  as empty (`api/models.rs` `null_as_default`).
- Routing/auth scopes: one table in `player/internal/api/server.go`
  (`public/user/profile/admin`); desktop only uses profile-scope routes with
  Bearer tokens.
- `/api/albums?artist=` serves the artist card's two shelves (server-side
  split in `library.GroupAlbumsForArtistSplit`, 2026-12-20): default = the
  artist's own albums (artist is the album credit — the `album_artist` tag,
  else the album's primary artist, the `AlbumOwner` rule); `kind=collections`
  = albums the artist appears on tracks of without owning them (compilations,
  guest/collaboration credits). Web, mobile and desktop all render the same
  split; docs in `docs/API.md` + `openapi`.

---

## 5. Known risks / open items

### Resolved (kept for the record)

1. ~~**`state.rs` has never been compiled.**~~ — compiles clean; all first-
   compile risks (signatures, `EngineSnapshot` fields, `ApiClient` methods,
   leftover drafting helpers, tray wiring) are gone. `install_track_placeholder`
   and `_keep_imports` deleted.
2. ~~**`media_keys/win.rs` HWND type**~~ — compiles and links on Windows with
   windows 0.61 (`raw_hwnd` webview-only); SMTC maps Play/Pause/Stop/Next/
   Previous buttons; `TogglePlayPause`/`SeekTo` are Linux/macOS-only variants
   (cfg-gated `allow(dead_code)` on Windows).
3. ~~**STOP/radio handoff question**~~ — resolved; see §3 "Queue-exhausted
   handoff" (hand off on `ended` regardless of fixed, gated on intent, 15 s
   cooldown).
4. ~~Dead code~~ — all `dead_code`/`unused` warnings removed: session.rs
   `Backoff`/`MediaRetry`/`other_device_claimed`/`apply_queue_reply`/
   `is_current_in_tracks`/`QueueSummary`/`clear` (state.rs owns the real
   ladder and claim flow), models.rs `as_track`×3/`artwork_path`/
   `playlist_type`/`editable`/`item_count`, auth.rs `device_name`/
   `parse_health_auth`, mpv.rs `path`/`push_event`, state.rs
   `http_client`/`engine_name`/`engine_available`/`config_dir` field,
   `MediaCommand::from_name`, telemetry `send` wrapper.
5. ~~**Webview events delivered the Tauri wrapper, not the payload**~~ —
   found 2026-12-17 via WebView2 CDP debugging (pause-on-exception):
   `api.ts` `subscribe()` passed `listen()`'s `Event<T>` wrapper
   (`{event, payload, id}`) straight to callbacks, so the first
   `player://state` event stored the wrapper as `state.player`; every
   later `renderShell` threw in the queue panel (`state.player.queue`
   undefined) **before** the router's remount check — all navigation
   silently dead. Fix: unwrap `wrapped.payload`. Verified live: sidebar
   nav, mix-card → detail view, mix playback (track playing, position
   ticking, radio chips visible) — zero exceptions.
6. ~~**Transport buttons disabled after app start**~~ (user report
   2026-12-17): `renderControls` disabled play/prev/next on
   `!state.owned`, but `owns_playback` is false until a session is
   claimed — so play was dead right after launch. Fix: only `busy`
   disables the controls (prev/next also need a current track); with no
   track loaded the play button (and Space) starts the "for you" radio
   instead of toggling, mirroring the web player.
7. ~~**Volume applied only on slider release**~~ (user report
   2026-12-17): the volume slider committed on `change`/`blur` only.
   Fix: live commits during drag; final value still commits on release.
8. ~~**Volume latency during drag**~~ (user report 2026-12-17, twice) —
   two causes, both fixed:
   - Rust: `set_volume` persisted settings to disk synchronously per
     call. Now it updates in-memory settings + applies via engine IPC
     immediately; disk write is a debounced detached task
     (`schedule_settings_save`: 400 ms debounce, generation token so
     only the latest value is written, `spawn_blocking`).
   - Frontend: the first live-volume fix used a **trailing-edge**
     throttle (`clearTimeout`+`setTimeout(30)` per input). During a
     *continuous* drag inputs arrive every ~16 ms, so the timer was
     always cleared before firing — the volume effectively only
     updated on drag pauses/release. Replaced with a **leading-edge**
     throttle: first input flushes at once, subsequent flushes at most
     every 30 ms, final value commits on release.
   Lesson: verify throttles with a *burst* of input events at ~16 ms
   cadence, not single dispatches (single dispatches pass either way).
9. ~~**Saved volume not applied at app start**~~ (user report
   2026-12-17): the slider showed the saved settings value, but mpv
   always spawned at `--volume=80` and nothing pushed settings into the
   engine until the user touched the slider — real audio level didn't
   match the UI. Fix: new sync `AudioEngine::prime_audio(volume, muted)`
   (default no-op; `MpvEngine` stores the values), called from
   `bootstrap()` in lib.rs before `AppState::new`; `ensure_started`
   now also spawns with `--volume=<saved>` instead of the hardcoded 80
   (the post-spawn IPC set was already reading the engine's atomic).
   Debugging note: `window.__TAURI_INTERNALS__.invoke` cannot be
   monkey-patched from CDP (property assignment silently fails), so
   in-page measurements must not rely on patching it.
10. ~~**mpv could outlive the app**~~ (user request 2026-12-17): graceful
    quit already stopped mpv (`quit_app` → `state.shutdown` → IPC `quit` +
    child kill), but a crash or force-kill left the mpv process orphaned.
    Fix: every spawned mpv is now assigned on Windows to a job object with
    `KILL_ON_JOB_CLOSE` (`attach_child_to_kill_on_close_job` in
    `engine/mpv.rs`, `windows` features `Win32_System_JobObjects` +
    `Win32_System_Threading` + `Win32_Security`), so the OS terminates it
    with the main process no matter how the process dies. Job handle is
    stored in `MpvEngine.job` and closed in `shutdown_inner`; on non-Windows
    tokio `Child` already kills its child on drop. Note: windows 0.61 here
    is the **new-style** API (functions return `Result`, `HANDLE(pub
    *mut c_void)` newtype with `is_invalid()`, flags as newtype structs,
    `PCWSTR::null()` from `windows::core`).
11. ~~**Artist credits not split like the web player**~~ (user request
    2026-12-17): `lib/format.ts` now mirrors the web player's rules
    (`splitArtists` ← `player/internal/static/app.js` ← server
    `scanner/collaborators.py`): the API-parsed `track.artists` array wins,
    the raw `track.artist` credit is re-split only as a fallback; explicit
    separators only (`/`, `;`, space-delimited `feat.`/`ft.`), `&` and
    Russian «и» are NOT separators, case-insensitive dedupe keeps the first
    spelling. `track-list.ts` and `player-bar.ts` render one link per
    credited artist separated by a middot (`.artist-sep`); `primaryArtist`
    returns the first credit only (context menu, radio seeds). Tests:
    `splitArtists`/`trackArtists` cases in `logic.test.ts` (16 tests green).
12. **Navigation/history, weekday strip, window geometry** (user requests
    2026-12-17, implemented together):
    - **Mouse back/forward buttons** now work: `app-state.ts` mirrors the
      route stack into the browser History API (`pushState`/`replaceState`
      with `{musikIdx}`, `popstate` maps entries back), so native triggers
      (mouse XButton1/2, Alt+←/→) navigate the app. `goBack`/`goForward`
      delegate to `history.go(±1)` with a manual fallback. The old
      HISTORY_LIMIT trimming was **removed** — stored indices must stay
      valid (browser history is the cap now).
    - **Weekday mixes strip** (home): mixes with `kind` starting
      `weekday_` render in their own section "По дням недели" / "By weekday"
      as a horizontal `cardRow` (`.card-row`: flex, fixed 164 px cards,
      `overflow-x:auto` — scrolls only when they don't fit); the remaining
      mixes stay in the grid. New i18n key `home.weekdayMixes` (en+ru).
    - **Window position memory**: new module `window_state.rs` persists
      position/size/maximized to `<config>/window.json` (write-tmp+rename).
      `bootstrap()` restores it when the stored point is still on a visible
      monitor (`on_screen` checks `available_monitors`); the builder-level
      `on_window_event` saves on Moved/Resized (debounced 400 ms via
      generation-counter threads) and synchronously on CloseRequested.
      tauri 2.13 API notes: builder `on_window_event` passes `&tauri::Window`
      (not `&WebviewWindow`); there is **no** `set_maximized` — use
      `maximize()`/`unmaximize()`; `is_maximized()` returns `Result<bool>`;
      `Window` implements `Manager` so `window.app_handle()` works. Gotcha
      found live: `set_size` takes the **inner** (client) size while
      `outer_size()` reports the framed one — storing outer and re-applying
      grew the window by ~16×39 px per restart; the snapshot now stores
      `inner_size()` (position stays outer). Verified live: moved to
      (120, 90) 1100×720 via MoveWindow → saved to window.json → restart →
      restored at exactly (120, 90).
13. **Frameless window with in-app controls** (user request 2026-12-17):
    the native title bar is gone (`decorations: false` in tauri.conf.json);
    minimize / maximize-restore / close buttons live in the app now.
    New shared component `src/components/window-controls.ts` used by both
    the topbar (right end) and the connect screen (overlay top-right).
    Rust commands `window_minimize` / `window_toggle_maximize` (returns new
    state for the icon swap) / `window_close` (goes through CloseRequested,
    so hide-to-tray still works). The topbar and the connect screen carry
    `data-tauri-drag-region` (tauri's drag.js: drag to move, double-click
    toggles maximize, `<button>` children are auto-excluded); requires
    `core:window:allow-start-dragging` in capabilities/default.json (not in
    `core:window:default`). CSS: `.win-controls` / `.win-btn` (32 px,
    close hover = red). i18n keys `window.minimize/maximize/restore/close`
    (en+ru). Icons `minus`/`square`/`squares` added to icons.ts.
    Verified live via CDP+Win32: no title bar (client 1357×800 vs window
    1373×809 — only the invisible 8 px resize/shadow margin), maximize
    covers the screen and restores to the exact rect, icon swaps to
    "Restore", close hides to tray (CloseRequested flow intact).
14. **Library sections: tracks / artists / albums** (user request
    2026-12-17): new route `{view:"library"; tab:"tracks"|"artists"|"albums"}`
    with three sidebar entries (`nav.tracks/artists/albums`, icons music/user/
    disc); active matching now compares the whole route. New `lib/library.ts`
    holds the per-tab server sort keys (web parity: tracks
    `artist|title|album|plays|stale|never|random`, artists
    `name|tracks|random`, albums `album|artist|tracks|random`), defaults
    (`artist`/`name`/`album`), page size 100 and the positive shuffle seed.
    New `views/library.ts`: segmented tabs, debounced (300 ms) per-tab search,
    sort `<select>`, count line ("N of M shown" / plural total), explicit
    "Show more" button (avoids virtual-list auto-loading every page), tracks
    in the virtualized `createTrackList` (like state synced from
    `favoriteTrackIds`, context menu), artists/albums as `cardGrid` (album
    card play button), empty / "nothing found" / error+retry states,
    generation counter drops stale replies, per-tab sort+query memory across
    tab switches, `random` clears+disables search and redraws the seed per
    selection. `Route` + `main.ts` switch + `styles.css` (`.seg`, `.seg-btn`,
    `.library-*`) + i18n `library.*`/`nav.*` keys in en+ru; 5 new unit tests
    in `logic.test.ts` (19 total). Verified live via CDP on the rebuilt
    release exe: tracks 100/8679 paging (show more → 200), title sort, search
    "a" → 100/7543, no-match empty state, random disables search, artists
    100/953 (sort by tracks → BONES 897 tracks), artist card → artist view
    (`musikIdx` history entry), albums 100/1902 with 100 play buttons, album
    card → album view, tab memory restored on return. Layout follow-up (user
    report "half the empty space on top, scroll only over the list"): the
    view had been appended to `page()`'s `.view` root instead of its
    `.view-scroll`, leaving the empty flex scroller (~190 px) above the
    header and squeezing the virtualized list to 53 px with inner-only
    scrolling. Now the header/tabs/toolbar and content all live in the single
    `.view-scroll` (whole page scrolls, wheel works anywhere), tracks render
    as static rows via `simpleTrackList` + exported `trackListHead` (likes
    synced in place), sort `<select>` width overridden with
    `.library-toolbar .library-sort` (was stretched to 100% by `.select`).
    Verified live: header top 76 px (was 257), wheel over header scrolls
    `scrollTop` 600, 100 rows in DOM → 200 after "Show more" (scroll
    preserved), artists grid scrolls over header, like toggle in place, search
    "sober" → 23 tracks, album card navigation intact. Fixed-header follow-up
    (user request "everything before the results must stay pinned"): the
    header (compact title/count + tabs/search/sort in one controls row, 145 px)
    is now a non-scrolling `.library-top` above `parts.scroll`
    (`.library-results`), and a root-level non-passive `wheel` listener
    forwards wheel events landing on the fixed header into
    `results.scrollTop` — so the header stays put while the wheel still works
    anywhere in the view. Verified live: `libraryTop` top stays 68 px at
    results scrollTop 0/500/900, wheel over title scrolls results by 500,
    wheel over list scrolls by 400, "Show more" keeps scrollTop 900 (200
    rows), artists grid wheel-over-header scrolls 600 with header fixed.
    Installers rebuilt: NSIS 37.28 MiB, MSI 50.60 MiB (en-US + ru-RU).
15. **Diagnostics log & Settings card** (user question 2026-12-19: "sometimes
    errors happen, how can I view full logs to send to you?"): new
    `src-tauri/src/logging.rs` (216 L, 2 tests) appends to
    `<config>/logs/pcemusic.log` (`%APPDATA%\com.pcemusic.desktop\logs\
    pcemusic.log`): UTC timestamps `2026-12-19T14:25:00.918Z`, level
    (`INFO/WARN/ERROR`), target (`app/api/playback/auth/server/mpv/panic/
    webview`), 5 MB rotation to `.log.1` on startup, panic hook, `redact()`
    masks `Bearer <token>`, `read_tail()` for the UI. `lib.rs` initializes it
    after `config_dir` and logs startup/version/OS/settings/mpv binary+version;
    `api/mod.rs` logs failed requests/parse errors; `state.rs` logs auth-
    required, server online/offline, engine failures, retry/compatible/skip/
    stop decisions, load failures, no playable track; `commands.rs` adds
    `log_frontend`, `logs_info`, `logs_tail` (clamped 1 KiB–1 MiB),
    `open_logs_dir` (explorer/open/xdg-open). Frontend: `src/lib/log-format.ts`
    (pure `describeError`/`formatLogArgs`/`truncateLog`, circular/BigInt safe)
    + 2 vitest tests (21 total); `src/logging.ts` patches `console.error`/
    `warn`, `error` + `unhandledrejection` listeners and forwards via
    `log_frontend` (max 32 in-flight, failures swallowed); `main.ts` installs
    it before `boot()`. Settings view gets a "Diagnostics & logs" card
    (path + View logs modal with Refresh/Copy, Copy to clipboard with
    textarea fallback, Open folder); i18n keys `settings.logs*` in en+ru;
    CSS `.settings-actions`, `.log-view`, `.clipboard-fallback`. Verified
    live via CDP on the rebuilt release exe: log file created at startup with
    version/settings/mpv lines, synthetic `console.error` + unhandled
    rejection landed as `ERROR webview: ...` lines, Settings card shows the
    exact path + 3 buttons, modal lists the log and Refresh picks up a new
    `console.warn`, Copy shows "Logs copied to clipboard" (both modal and
    card), Escape closes the modal. Note: `navigator.clipboard.readText()`
    triggers a WebView2 permission prompt — UI only uses `writeText`.
    Installers rebuilt: NSIS 37.28 MiB, MSI 50.62 MiB (en-US + ru-RU).
16. **`invalid server response: invalid type: null, expected a sequence`**
    (user report 2026-12-19): Go serializes a nil slice as JSON `null`.
    `Session.Upcoming()` returned `sess.Queue` directly, which is nil in a
    fixed session with nothing left after the current track — playing a single
    track (`POST /api/play {"track_id":…}`), jumping to the last track of an
    album/playlist/mix, or `track_end` on the last track — so `/api/play`,
    `/api/session/*`, `/api/events`, `/api/now` replies had `"queue": null`,
    and the desktop's non-optional `Vec<Track>` field failed to parse the
    whole reply (serde `#[serde(default)]` handles a missing key, not `null`).
    Fixed on both sides:
    - **Go**: `Upcoming()` returns `[]queue.Item{}` instead of nil, so every
      reply serializes `"queue": []`. Regression test
      `TestFixedEdgeQueueIsEmptyArray` (`player/internal/apitest/play_test.go`)
      covers single-track `/api/play`, `track_end` on the last track, and
      jumping to the last track of a fixed list (`queue` raw JSON is `[]`).
    - **Desktop**: new `null_as_default` serde helper in `api/models.rs`
      applied to every non-optional `Vec` payload field (`queue`, `tracks`,
      `artists`, `albums`, `mixes`, `ids`, `profiles`, `context_ids`,
      `genres`, `playlists`, `LibraryPage.tracks`), so a server sending `null`
      decodes as an empty collection; 2 new Rust unit tests (`session_reply_
      accepts_null_queue`, `collections_accept_null_as_empty`, 32 total).
    - Verified: targeted Go test green, `cargo test` 32/32, typecheck + 21
      vitest green; rebuilt release exe live-checked via CDP (`play_track`
      Tauri command against the live server → player current set, `error:
      null`, no error toast, log clean); installers rebuilt (NSIS 37.28 MiB,
      MSI 50.62 MiB en-US + ru-RU).
17. **Album-end radio handoff froze the stream** (user report 2026-12-19:
     «после окончания альбома радио не стартует, но при этом вместо кнопки
     play отображается pause»): the handoff itself worked — `track_end` on
     the last fixed track → `AdvanceAction::Stop` → `start_queue_radio_inner`
     → `POST /api/radio/start` returned a playable session — but **mpv kept
     its persistent `pause` property across `loadfile`**. The Stop branch
     calls `engine.pause()` before the handoff (correct: it stops the album
     audio), and mpv's `pause` is a global property that survives the next
     `loadfile`, so the radio track loaded frozen at position 0 while the
     snapshot/UI reported `isPlaying: true` → pause icon, silence, "radio
     does not start". Reproduced live via CDP against the release exe:
     handoff completed (mode=radio, station set) but `position` stuck at
     `0.000001` indefinitely.
     - **Fix** (`engine/mpv.rs`): `MpvEngine::load` with `autoplay=true` now
       sends `set_property pause false` right after `loadfile` (mirrors the
       existing `play()` helper); on IPC failure it marks the snapshot paused
       and returns `mpv_load_failed`. Paused-mode loads (`pause=yes` option)
       are untouched. 2 new tests with a duplex-stream fake IPC
       (`load_autoplay_clears_persistent_pause`,
       `load_paused_mode_does_not_unpause`), 34 total.
     - Verified live (rebuilt release exe, CDP): play album → jump to last
       track → seek near EOF → handoff starts radio (mode=radio,
       fixed=false, anchor=album, station «радио от: …») and **position
       advances 0→6 s over 8 s of ticks** with `playing: true`, no error, no
       toast. typecheck + 21 vitest + build green; installers rebuilt
       (NSIS 37.28 MiB, MSI 50.62 MiB en-US + ru-RU, 20:01–20:02).
     - Note: the installed `C:\Program Files\PceMusic` build predates this
       fix — reinstall from the new installers.

18. **Artist card: albums vs «Сборники»** (user request 2026-12-20, all three
    clients): the artist page album shelf used to list every album the artist
    was credited on in any way (owner, collaboration segment, album credit or
    a single track credit), so compilations like «Разные артисты» cluttered
    it. The server now splits the shelf (`library.GroupAlbumsForArtistSplit`,
    `player/internal/library/catalog.go`): «Альбомы» = albums whose album
    credit is the artist (the `album_artist` tag, else the album's primary
    artist — the `AlbumOwner` rule); «Сборники» = albums the artist appears
    on tracks of without owning them (any number of tracks — a single guest
    credit counts). `GET /api/albums?artist=` keeps its `{albums, count,
    total}` shape for the owned shelf; `?kind=collections` selects the
    collections shelf. Desktop: `AlbumsQuery` + `api.albums` gained the
    `kind` parameter, `views/artist.ts` renders the collections grid between
    «Альбомы» and «Похожие артисты» (section hidden while empty; the request
    fails soft like similar-artists) and fills the previously empty header
    subtitle with «N треков · M альбомов · Q сборников» (`formatCount`
    plural kind `collections` added to `PluralKind`), i18n keys
    `artist.collections` + `collections.*` (en+ru). Web shows the same split
    as a second shelf on all three edition pages (`lib-artist-collections`
    in index/mozgolika/rainedev.html + `loadArtistCollections` in app.js,
    meta «N треков · M альбомов · Q сборников»); mobile `ArtistScreen`
    gained the «Сборники» row + `albumsPage(kind=)`.
    Verified: cargo test 34/34, typecheck + 21 vitest + vite build green;
    Go side covered by `TestGroupAlbumsForArtistSplit` +
    `TestAlbumsArtistFilter`; mobile Gradle set green the same day.

### Open

1. **`media_keys/linux.rs` / `mac.rs`** — written but never compiled
   (zbus 5 method/property Pascal-casing; objc2 0.6 + objc2-media-player 0.3 +
   block2 0.6). macOS needs at least `cargo check --target aarch64-apple-darwin`
   on a Mac; Linux via CI. `objc2-foundation` features currently
   `["NSDictionary","NSObject","NSString","NSValue"]` — confirm nothing needs
   `NSData`. *(2026-12-27 update: `mac.rs` statically verified against the
   vendored objc2 sources — one `AsRef` bug found and fixed, see top entry;
   `NSData` is not used. Still never actually compiled — `scripts/build-mac.sh`
   is the first real gate on the user's M2 Mac.)*
2. ~~**i18n**: `playback.*` error keys not in `en.ts`/`ru.ts`~~ — all keys
   added to both dicts (`playback.*`, `auth.required`, `error.offline`,
   `boot.starting`, `list.title`); `t()` falls back to the raw message for
   unknown keys.
3. `Cargo.toml` targets: tauri 2, reqwest 0.12 rustls, keyring 3.6,
   windows 0.61 (features incl. `Media_Control`, `Foundation*`, `Storage_Streams`,
   `Win32_*`), zbus 5, objc2 0.6 — deps fetched for GNU target; Apple/Linux
   dep sources fetched into the registry but no non-Windows toolchains installed.

---

## 6. Remaining work (ordered)

1. **Rust wiring & compile**
   - [x] Write `src-tauri/src/commands.rs` (camelCase DTOs; connect,
         disconnect, status, probe_server, settings_get/set, about, library,
         artists, albums, track, similar_artists, mixes*, artwork (data URL,
         cached), play_*, radio_*, session_start, playlist CRUD + play/radio +
         from_queue/from_favorites/from_later, favorites_*, later_*,
         queue_add/remove, player_play/pause/toggle/next/prev/seek/volume/mute/
         like/dislike/restore/sync_now/dismiss_error, playback_state_get).
   - [x] Replace `lib.rs`/`main.rs` placeholders: plugins
         (single-instance → focus window, notification), config dir, settings
         load, `resolve_mpv` → `MpvEngine`/`NullEngine` + async version probe,
         `AppState::new`, `app.manage`, tray setup, close-to-tray
         (`WindowEvent::CloseRequested`), media keys init with
         `state::media_callback`, `start_loops`, `startup()`,
         `invoke_handler(generate_handler![…])`.
   - [x] `cargo +stable-x86_64-pc-windows-gnu test` until green (32/32);
         dead helpers removed (§5 resolved #4).
   - [ ] Rust integration tests: serde fixtures with real server JSON shapes,
         session rules, IPC parser, startup against a mock HTTP server
         (tokio `TcpListener`).
2. **Frontend (vanilla TS, no framework)** — first pass complete, all three gates green (typecheck / 19 vitest tests / vite build)
   - [x] `src/i18n/index.ts` (`t()` with params + key fallback,
         `Intl.PluralRules`, `formatCount`); all `playback.*`/`error.*`
         keys added to `en.ts` + `ru.ts`; unknown keys fall back to raw text.
   - [x] `src/api.ts` (invoke wrappers + event subscriptions w/ cleanup),
         `src/main.ts` (phases boot/connect/main, router via store route,
         events, keyboard shortcuts).
   - [x] Components: icons, dom helper, artwork (data-URL cache), sidebar,
         topbar, player bar (drag-safe sliders), queue panel, virtualized
         track list, context menu, modals/pickers (confirm/prompt/
         playlist-picker), shelves/cards, toast, connect screen (token/
         password/userpass tabs), offline/auth/engine banners.
   - [x] Views: Home, Search, Radio, Library (Tracks / Artists / Albums
         sections with search, sort, paging), Mix (added — mixes open a
         detail view), Album, Artist, Playlist (remove/reorder/add-tracks
         modal, smart-playlist read-only), Favorites, Later, Settings/About.
   - [x] Keyboard shortcuts: Space, ←/→ 5 s, Shift+←/→ prev/next, M, `/`.
   - [x] vitest tests (`src/i18n/logic.test.ts`, 19 passing, pure logic —
         node environment); `npm run typecheck && npm run test && npm run
         build` all green.
   - [~] Manual smoke test against a running musik server — **partially
         done 2026-12-17** via WebView2 CDP on the release build: sidebar
         navigation, mix-card → mix view, mix playback (position ticking,
         radio chips) all work after the §5.5 event-wrapper fix; library
         sections (tracks/artists/albums: search, sort, paging, detail
         navigation) verified live (§5.14); Diagnostics & logs card + webview
         error capture verified live (§5.15). Still untested: connect flow
         from scratch, queue edits, playlist CRUD, locale switch,
         tray/restore.
3. **CI / packaging / docs**
   - [x] Local installer build: `npm run tauri -- build --target
         x86_64-pc-windows-gnu` (needs `RUSTUP_TOOLCHAIN=
         stable-x86_64-pc-windows-gnu`, §1 gotcha) → MSI en-US/ru-RU +
         NSIS setup.exe; artifacts and sizes recorded in §2.
   - [ ] `.github/workflows/desktop.yml` (build+test on win/mac/linux).
   - [ ] Root `Makefile` targets `desktop-dev` / `desktop-build` /
         `desktop-test`.
   - [~] `desktop-app/scripts/fetch-mpv.ps1` — DONE (pins + verifies
         SHA256 `96339A38…`, copies local mpv install into
         `src-tauri/resources/mpv`; no URL download — source is
         `-SourceDir`/`THEPIT_MPV`/`~/tools/mpv`). `fetch-mpv.sh` for
         macOS/Linux still pending.
   - [ ] `desktop-app/README.md` in Russian (incl. GPL/mpv notice).
   - [ ] Pointer from `docs/` (e.g. `docs/DESKTOP.md` or DEPLOY note).
4. **Cross-platform checks**: `cargo check` for linux/mac targets where
   toolchains allow; otherwise rely on CI.

---

## 7. Constraints & conventions (from user + AGENTS.md)

- Do **not** commit or push; `desktop-app/`, `mobile/`,
  `docs/UI-DIFF-web-vs-mobile.md` stay untracked user work.
- Docs/user-facing text in Russian; code comments in English.
- Test fixtures must use **synthetic** metadata only.
- Keep changes consistent with repo style (AGENTS.md); never reorder or
  restructure unrelated user files.
- Mobile client (`mobile/SirinMusic`) is the behavioural reference for
  playback, not something to modify.