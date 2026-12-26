# musik Desktop — Development Plan

Status: v1.1 — decisions recorded (2026-12-16) · Scope folder: `desktop-app/`
Goal: a native-feeling desktop client (Windows / macOS / Linux) for an existing
musik server, with a Spotify-desktop-style UI.

## 1. Fixed decisions (from requirements Q&A)

| Topic | Decision |
|---|---|
| Stack | **Tauri v2** — Rust core + system webview (WebView2 / WKWebView / WebKitGTK) |
| Frontend | **TypeScript + Vite, no UI framework** (small reactive store, plain DOM) — matches repo's vanilla-JS culture |
| Server model | **Pure client** of the existing Go player API (`:8787`). No embedded server, no Python worker involvement |
| UI | **Spotify-style, built fresh** (sidebar, bottom player bar, queue panel), dark-first, EN + RU |
| Audio | **Native audio engine from day 1** — **mpv subprocess + JSON IPC**; rodio+symphonia+lofty only as fallback if the Phase 0 bundling spike fails |
| Product name | **The Pit** (EN) / **«Яма»** (RU UI; window title, installers; bundle id `com.thepit.desktop`, keyring service `ThePit` — renamed from PceMusic 2026-12-24) |
| Close button | Minimize to tray, playback continues (setting: switch to quit) |
| MVP scope | Library+search, playback+queue, radio & mixes, playlists & favorites, tray + media keys + background, auth & server settings |
| Distribution | **GitHub Actions** per-OS installers on release tags (NSIS/MSI, DMG, AppImage+deb) |

## 2. Non-goals for MVP

- Offline downloads / local cache.
- Embedded local server (bundling Go player / Python worker).
- OIDC login (we support password→token and pasted device tokens; OIDC stays in the browser).
- Admin screens, smart-playlist rule **builder** (viewing/playing smart playlists is in; editing rules is later).
- Lyrics view (web UI has it; desktop later).
- Light theme / `themes/` pack support (later; CSS-token architecture keeps the door open).
- Full-screen "now playing" view (stretch goal, Phase 5).

## 3. Verified protocol facts (from this repo — do not re-derive)

1. **Auth**: Bearer token only for the desktop app. CSRF (`X-CSRF-Token` + Origin check)
   applies **only to cookie sessions** (`player/internal/api/multiuser.go:160`), so a
   Bearer client never needs it. Sending cookie **and** Bearer together → `400
   credential_conflict` (`multiuser.go:106`). Single-password server:
   `POST /api/auth/token {password}` → `MUSIK_API_TOKEN`. Multi-user:
   `POST /api/auth/token {username, password, device_name, profile_id?}` → device token
   (180-day expiry → re-auth UX required).
2. **Token validation**: `GET /api/health` then `GET /api/auth/me` with Bearer; an invalid
   token answers `200 {"ok":false}` there, and `401` on protected endpoints (`docs/MOBILE.md` A2).
3. **No server push**: there is no SSE/WebSocket endpoint. Playback is client-driven
   (mirrors `player/internal/static/app.js`): `progress` event every **4 s** while playing;
   on track end `POST /api/events {type:"track_end", …}` → response contains
   `{ok, next, queue, maturity, …}` → play `next`. Fixed lists answer `ended: true` at the
   end — **do not** fall into radio (`docs/MOBILE.md`).
4. **Cross-device sync**: `PUT /api/playback/state` records position (claim on play,
   periodic writes, save-as-paused on quit); `GET /api/playback/state` on focus/startup —
   if another device claimed playback, pause locally (web UI's `syncOwner` semantics).
5. **Streams**: `GET /api/stream/{id}` serves the original file **with `Range` support**,
   requires auth. Artwork: `GET /api/artwork/{id}?w=…`.
6. **Sessions**: `session_id` from radio/play/mix start; restore via `GET /api/now?session_id=…`
   (404 = expired or belongs to another profile → start fresh). `POST /api/session/jump`,
   `POST /api/session/back`, `POST/DELETE /api/session/queue` (fixed sessions reject queue
   edits with 409).
7. **Radio**: `POST /api/radio/start` with seeds (`seed_track_id|seed_artist|seed_album`,
   `station:"forgotten"`, `proximity:"closer"|"wider"` + `session_id` for adjusting an open
   radio). `next_source`/`source` keys map to UI labels (table in `docs/API.md` §Сессия).
8. **Library**: `GET /api/library` flat list, hard cap **2000** rows, `?offset=` pagination,
   `X-Total-Count` header, `?q=` search, sorts incl. `random&seed=`; `?fav=1` favorites.
   `GET /api/artists`, `GET /api/albums` paginate similarly.
9. **CORS**: server reflects only same-origin or configured origins
   (`player/internal/api/http.go:21`). Tauri webview origins (`http://tauri.localhost`,
   `tauri://localhost`) are not in the default allowlist → **the webview must not call the
   server directly**; all HTTP goes through Rust. (Images via `<img src>` need no CORS.)

## 4. Architecture

```
┌────────────────────────── Tauri window ──────────────────────────┐
│  WebView (TS + Vite, no framework)                               │
│  views/ components/ store.ts api.ts i18n/                        │
│        │ invoke(commands)                ▲ emit(events)          │
├────────┼─────────────────────────────────┼───────────────────────┤
│  Rust core (src-tauri)                                         │
│  commands ── api/ (reqwest typed client) ── auth.rs (keyring)   │
│  session.rs · telemetry.rs (4s progress, playback/state sync)   │
│  engine/ trait AudioEngine ── mpv (subprocess, JSON IPC)        │
│  tray.rs · media_keys/{win,mac,linux} · notify · settings       │
└──────────────────────────────┬───────────────────────────────────┘
                               │ HTTPS/HTTP + Bearer
                     musik server :8787 (Go player)
```

**Why Rust proxies all HTTP**: CORS (fact 9), token secrecy (tokens never enter webview
JS/DOM), and one place for retry/reconnect logic. The frontend only sees Tauri commands
and events.

**Rust modules** (`src-tauri/src/`):

- `api/` — typed client; models mirror `docs/openapi.yaml` (hand-written serde structs +
  fixture tests; no codegen dependency).
- `auth.rs` — token storage via `keyring` crate (Windows Credential Manager, macOS
  Keychain, Linux Secret Service; file fallback), health/me validation.
- `session.rs` — persisted `session_id`, playback-state sync (claim/poll/push).
- `telemetry.rs` — `POST /api/events` (track_start / progress@4s / track_end / skip /
  like / dislike) with `impression_id` echo per API contract.
- `engine/` — `trait AudioEngine { load(url, meta, resume_pos), play, pause, seek, stop,
  position, duration, set_volume, events(…)} ` + chosen implementation (see §5).
- `tray.rs`, `media_keys/` (cfg-gated per OS), `notify.rs`, `settings.rs`, `state.rs`.

**Frontend** (`src/`): `main.ts`, `store.ts` (tiny pub/sub state), `api.ts` (invoke
wrapper), `i18n/{en,ru}.ts` (`t()` + plurals, mirrors mobile strings.xml discipline),
`views/` (home, search, album, artist, playlist, favorites, later, settings/connect),
`components/` (sidebar, player-bar, queue-panel, track-list (virtualized), context-menu,
shelves).

**Tauri commands** (~25): `connect`, `disconnect`, `status`, `health`, `library`,
`artists`, `albums`, `track`, `play_tracks` (album/artist/list), `radio_start`,
`radio_adjust`, `session_start`, `mixes`, `mixes_play`, `playlist_list/create/rename/
delete/add/remove/reorder/duplicate/from_favorites/from_later/play/radio`,
`favorites_*`, `later_*`, `queue_add/remove/jump/back`, `player_play/pause/next/prev/
seek/volume`, `like/dislike`, `settings_get/set`.

**Tauri events**: `player://state`, `player://position` (~1 Hz; UI interpolates),
`player://track`, `server://status`, `auth://required`.

## 5. Audio engine decision (Phase 0 gate)

Requirements: MP3 + FLAC (library formats), HTTP streaming with Range + reconnect,
seek, accurate position, volume, gapless-ish transitions, ReplayGain from file tags,
background playback independent of the window.

**Default: Option A (mpv).** Phase 0 is a bundling/IPC *feasibility* gate, not a
preference debate — Option B is adopted only if the spike shows A cannot work on all
three OSes.

| | **A. mpv subprocess + JSON IPC (recommended)** | **B. rodio + symphonia + lofty (pure Rust)** |
|---|---|---|
| Streaming robustness | excellent (buffering, reconnect, Range) | we implement it (reqwest range reader + pre-buffer) |
| Formats | everything mpv supports | MP3/FLAC/OGG/WAV via symphonia |
| Gapless | playlist mode, best-effort for streams | sample-accurate if we pre-decode next track |
| ReplayGain | reads file tags out of the box | via lofty tags + custom gain Source (our code) |
| Binary size | +40–90 MB bundled mpv | stays ~10 MB |
| Licensing | mpv is GPL — bundle **unmodified binary, separate process, IPC**; include license + source offer in About | permissive crates only |
| Risk | per-OS bundling in CI (spike item) | audio plumbing bugs are ours, ongoing |

- Engine sits behind `trait AudioEngine`, so the choice is contained and swappable.
- **Option A bundling plan**: Windows — pinned prebuilt mpv (e.g. shinchplok/mpv-builds
  release) downloaded by `scripts/fetch-mpv.*` with sha256 verification; macOS — build
  mpv from source in CI with caching (or extract a Homebrew bottle; spike decides);
  Linux — prefer system `libmpv`, bundle inside AppImage.
- Phase 0 produces a working PoC on Windows against a local server (stream with Bearer,
  seek, position, reconnect-after-server-restart) and a bundling feasibility check for
  mac/Linux. **Decision gate: A vs B, with evidence.**

## 6. UI / UX (Spotify-style)

- **Window**: 1280×800 default, 960×600 min, native frame (custom titlebar later),
  dark-first theme via CSS tokens (`--bg #121212`, `--surface #181818`, own accent —
  not Spotify's green).
- **Layout**: left sidebar (nav: Home / Search / Radio; "Your Library": playlists,
  Favorites, Later) · main content (view stack) · right queue panel (toggleable) ·
  bottom player bar (~90 px).
- **Player bar**: artwork, title/artist, like/dislike, prev / play / next, progress +
  seek + time, volume, queue toggle; radio mode adds «ближе / шире» (closer/wider)
  controls. No local shuffle — queue order is the server's model.
- **Views**: Connect/Settings · Home (greeting + shelves: mixes, favorites,
  recommend/favorites, later) · Search (debounced `?q=`) · Album (header + tracklist) ·
  Artist (albums shelf, similar artists) · Playlist · Favorites · Later.
- **Track context menu**: play next, add to queue, add to playlist, favorite, add to
  Later, radio from track/artist/album.
- **Queue panel**: current + upcoming with `source` labels (mapping table from
  `docs/API.md`), remove from queue, jump, "save queue to playlist"
  (`/api/playlists/{id}/from-queue`).
- **Keyboard**: Space play/pause · ←/→ seek 5 s · Shift+←/→ prev/next · M mute ·
  `/` focus search.
- **Tray**: menu (play/pause, next, prev, like/dislike, show/quit), now-playing tooltip.
- **Media keys**: Windows SMTC via `windows-rs` (bonus: lock-screen/action-center cover
  + controls), Linux MPRIS via `zbus` (D-Bus), macOS `NSRemoteCommandCenter` via `objc2`.
  All three are Phase 0 spike items.
- **Notifications**: track change (text MVP; artwork later) via `tauri-plugin-notification`.
- **Behavior**: close button → minimize to tray (setting: ask/quit); `tauri-plugin-
  single-instance`; server-unreachable banner with retry; token expiry (401 / `ok:false`)
  → guided re-login keeping the URL.
- **i18n**: EN + RU from day 1, every string through `t()`; plural helpers.
- **Large libraries**: incremental list loading (cap 2000 + `X-Total-Count`) with a
  virtualized track list.

## 7. Auth & settings flows

1. First launch → Connect screen: server URL (default `http://127.0.0.1:8787`) + mode:
   **paste token** (API or device token) · **password** (single-user) ·
   **username+password** (multi-user, issues a device token named "Desktop").
2. Validate (`/api/health`, `/api/auth/me`), store secret in OS keyring, never in the
   webview.
3. Startup: restore token → restore `session_id` via `/api/now` → `GET
   /api/playback/state` for cross-device position/claim sync → idle or resume.
4. Settings: server URL, profile switch (re-issue token), device-token expiry notice
   (180 days), close behavior, (later) TLS exceptions for self-signed deployments.

## 8. Playback loop (Rust, mirrors web UI + MOBILE.md)

```
start (radio | play | mixes/{kind}/play | playlists/{id}/play | session/start)
  → current track → engine.load(/api/stream/{id} + Bearer, resume pos if same track)
  → every 4 s: POST /api/events progress{position_sec, duration_sec, listened_sec}
  → periodic PUT /api/playback/state; on pause/seek/quit save paused position
  → track finished → POST track_end{impression_id, reason} → resp.next → load next
      (fixed list ended:true → stop; radio → server refills queue)
  → skip → POST skip(reason:"skipped") → next
  → like/dislike → POST like/dislike (feeds taste EMA) + optimistic UI
  → window focus / app start → GET /api/playback/state → pause if another device claimed
```

## 9. Repository layout

```
desktop-app/
  PLAN.md                  ← this file
  README.md                ← dev setup (Russian, per repo docs convention)
  package.json  vite.config.ts  tsconfig.json
  src/                     ← frontend TS (views/, components/, store.ts, api.ts, i18n/)
  src-tauri/
    Cargo.toml  tauri.conf.json  build.rs  capabilities/  icons/
    src/ (main.rs, commands.rs, api/, auth.rs, session.rs, telemetry.rs,
          engine/, tray.rs, media_keys/, notify.rs, settings.rs, state.rs)
    tests/                 ← unit + serde-fixture tests
  scripts/fetch-mpv.ps1 / fetch-mpv.sh   ← pinned mpv + sha256 (Option A only)
```

Root integration: `Makefile` targets `desktop-dev`, `desktop-build`, `desktop-test`
(Windows PATH caveats per AGENTS.md); a pointer from `docs/` to `desktop-app/README.md`.

**Dev prerequisites (Windows)**: rustup (stable), Node via fnm (v26 present),
WebView2 (preinstalled on Win10/11), mpv via fetch script (Option A).
Run: `npm install` → `npm run tauri dev`.

## 10. Milestones

| Phase | Content | Size | Exit criteria |
|---|---|---|---|
| **0. Spike & gate** | Tauri v2 hello-world on Windows; mpv IPC PoC (Bearer stream, seek, position, reconnect); SMTC media-keys PoC; mac/Linux bundling feasibility; **engine decision A vs B** | S | PoC plays a local server's tracks; engine choice locked |
| **1. Skeleton + connect** | App shell (sidebar/player-bar/content), dark tokens, i18n scaffold; Connect screen (3 auth modes), keyring storage, validation, error states; Settings; minimal typed API client | M | Connects to a real server; credentials survive restart |
| **2. Playback core** | Engine integration, session/queue state, telemetry (4 s progress, playback/state sync), full track loop, like/dislike, seek/volume, position UI; session restore + cross-device sync; tray + single-instance + minimize-to-tray | L | Full listening loop; events land in server DB (taste/statistics work) |
| **3. Library & search UI** | Home shelves, Search, album/artist/playlist/favorites/later pages, virtualized track lists, context menus, playlist management, pagination | L | Browsing/management parity with web UI |
| **4. Radio & mixes & queue** | Radio seeds + forgotten station + closer/wider, mixes shelf & play, queue panel with source labels, jump/back/remove, queue→playlist | M | Radio experience parity with web |
| **5. OS integration** | Media keys ×3 (SMTC/MPRIS/RemoteCommandCenter), notifications, tray polish, (stretch) full-screen now-playing | M | Spotify-like OS integration |
| **6. Packaging & CI** | `desktop.yml` (PR checks + release-tag matrix), icons, NSIS/MSI + DMG + AppImage/deb, mpv fetch step, versioning, README + Makefile targets | M | Tagged release produces installers for all 3 OSes |

## 11. Testing & QA

- **Rust**: serde round-trip tests for API models (fixtures from `docs/openapi.yaml`
  examples), session/queue logic, mpv IPC parser against a fake socket; `cargo test` in CI.
- **Frontend**: vitest for store, time/plural formatting, i18n coverage; `tsc --noEmit`
  in CI.
- **Manual**: QA checklist per phase against a real server (single-password **and**
  multi-user modes); Win tested locally, macOS/Linux via CI artifacts.
- CI job runs on PRs touching `desktop-app/` (windows + ubuntu runners).

## 12. Distribution (Phase 6)

- `.github/workflows/desktop.yml`: PR → clippy + tests + frontend build (win/ubuntu);
  tag `desktop-v*` → matrix build via `tauri-apps/tauri-action` (or manual tauri CLI
  steps) → artifacts: Windows NSIS/MSI, macOS DMG (unsigned initially — Gatekeeper
  note; signing later via secrets), Linux AppImage + deb.
- Single version source: `src-tauri/tauri.conf.json` (+ `Cargo.toml` sync check).
- mpv (Option A): fetched by pinned script with checksums in CI; bundled as Tauri
  resource; GPL notice + source offer in the About screen.

## 13. Risks & mitigations

| Risk | Mitigation |
|---|---|
| mpv bundling per-OS (size, CI, GPL) | Phase 0 feasibility gate; rodio fallback (Option B); pin + checksum; license notice in About |
| macOS media keys via objc2 | Spike in Phase 0; acceptable degradation: ship without mac media keys if blocked (keyboard shortcuts still work) |
| No macOS/Linux dev machines | CI artifacts for user testing; engine + media-keys modules isolated behind traits/cfg |
| Device token expiry (180 d) | Detect 401/`ok:false` → guided re-login, URL preserved |
| Self-signed HTTPS (self-hosted) | Later setting: TLS exception toggle (verify reqwest behavior in Phase 5+) |
| Library > 2000 tracks | Incremental loading + virtualized lists (API supports offset + X-Total-Count) |
| Server restart mid-playback | Engine reconnect with backoff; offline banner; resume via playback/state |
| credential_conflict (cookie+Bearer) | Strictly Bearer-only client; no cookie jar |

## 14. Resolved decisions & remaining open items

Resolved (2026-12-16):

1. **Engine**: mpv (Option A) is the default; Phase 0 spike is the feasibility gate,
   rodio fallback only on spike failure.
2. **Name**: **The Pit** (EN) / **«Яма»** (RU UI) — window title, installers;
   bundle id `com.thepit.desktop`, keyring service `ThePit` (renamed from
   PceMusic 2026-12-24).
3. **Close button**: minimize to tray, playback continues; setting to switch to quit.
4. Lyrics view and light theme: deferred past MVP.

Remaining open items (do not block Phase 0–1):

- Exact macOS bundle id / signing identity when release signing is set up.
- mpv build source per OS (pinned prebuilt vs CI source build) — settled by the
  Phase 0 feasibility check.
- Self-signed TLS exception setting (Phase 5+, after real self-hosted feedback).