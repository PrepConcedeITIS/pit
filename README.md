# The Pit — десктопный клиент

**The Pit** («Яма») — Tauri v2-десктопный клиент для сервера **musik**:
библиотека, поиск, воспроизведение, радио, миксы, плейлисты, избранное.
Чистый API-клиент сервера (`:8787`, Bearer-токен); звук — через mpv
(отдельный процесс, JSON IPC). Токены хранятся в системном keyring и никогда
не попадают в webview.

План и история сборки: [PLAN.md](PLAN.md), [STATUS.md](STATUS.md).

## Сборка на macOS (Apple Silicon / Intel)

Требования:

- Xcode Command Line Tools — `xcode-select --install`
- Rust ≥ 1.92 — [rustup.rs](https://rustup.rs)
- Node ≥ 20.19 (лучше ≥ 22.12) — например `brew install node`
- mpv для воспроизведения — `brew install mpv`. В DMG он **не** вкладывается:
  приложение находит его в `PATH` или `/opt/homebrew/bin/mpv`.

Сборка (скрипт проверит тулчейн, поставит зависимости, прогонит typecheck +
тесты и соберёт `.app` + `.dmg`):

```sh
./scripts/build-mac.sh               # с проверками
./scripts/build-mac.sh --skip-tests  # только сборка
```

Артефакты: `src-tauri/target/release/bundle/dmg/*.dmg` и
`src-tauri/target/release/bundle/macos/*.app`.

DMG не подписан: при первом запуске macOS может не открыть приложение —
правый клик по «The Pit.app» → «Открыть», либо
`xattr -dr com.apple.quarantine "/Applications/The Pit.app"`.

## Разработка

```sh
npm install
npm run tauri dev       # окно с hot-reload
npm run typecheck && npm run test && npm run build
```

Rust-ядро — `src-tauri/` (`cargo test`), фронтенд — `src/`
(TypeScript + Vite, без фреймворка). Windows-сборка — `scripts/fetch-mpv.ps1`
(кладёт mpv в `src-tauri/resources/mpv`) + `npm run tauri build`.
