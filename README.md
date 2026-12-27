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
- mpv на машине сборки — нужен, чтобы вкладывать его в бандл: `brew install mpv`
  (в сам DMG mpv кладётся автоматически — на целевом Маке он уже не нужен)

Сборка (скрипт проверит тулчейн, поставит зависимости, прогонит typecheck +
тесты, вложит mpv в бандл и соберёт `.app` + `.dmg`):

```sh
./scripts/build-mac.sh                 # проверки + сборка, mpv в бандле
./scripts/build-mac.sh --skip-tests    # без проверок фронтенда
./scripts/build-mac.sh --no-bundle-mpv # не вкладывать mpv
./scripts/build-mac.sh --mpv /путь/к/mpv
```

Как работает вкладывание mpv: скрипт берёт локальный mpv (Homebrew /
MacPorts / `PATH` / `$THEPIT_MPV` / `--mpv`), копирует его и все несистемные
dylib-зависимости в `src-tauri/resources/mpv/` (плоско), переписывает ссылки
через `install_name_tool` на `@loader_path/…`, адхок-подписывает каждый файл
(`codesign -s -`) и проверяет запуском (`mpv --version`). Tauri уже бандлит
эту папку (`resources/mpv/*`), а резолвер приложения находит mpv внутри
`.app`. Папка в `.gitignore` — в репозиторий ничего не попадает. Ценой
размера DMG (зависимости mpv, включая ffmpeg, — это сотни МБ) получаем
«поставил и играет» на любом Apple Silicon Маке без единой команды.

Артефакты: `src-tauri/target/release/bundle/dmg/*.dmg` и
`src-tauri/target/release/bundle/macos/*.app`.

DMG не подписан: при первом запуске macOS может не открыть приложение.
Самый надёжный способ — снять карантин:
`xattr -dr com.apple.quarantine "/Applications/The Pit.app"`
(на macOS 15+ правый клик → «Открыть» уже не работает; альтернатива —
Системные настройки → Конфиденциальность и безопасность → «Открыть всё равно»).

## CI: сборка macOS DMG

`.github/workflows/macos-dmg.yml` запускается **автоматически на каждый push
в `master`**, а также вручную: Actions → «macOS DMG» → «Run workflow».
Репо публичный — стандартные macOS-раннеры там бесплатны. Сборка на Apple
Silicon-раннере: ставится mpv из Homebrew, затем выполняется
`scripts/build-mac.sh` (mpv со всеми зависимостями вкладывается в бандл),
и DMG публикуется артефактом `thepit-macos-arm64` (хранится 14 дней).
Холодная сборка занимает примерно 30–50 минут.

Раннер запинен на `macos-15`: бутылки Homebrew компилируются под версию ОС
раннера, и на более старых macOS dyld роняет mpv при старте (SIGABRT,
«symbol not found»). Бандл mpv поэтому требует **macOS ≥ 15**; на новых
системах работает (символы только добавляются). `scripts/build-mac.sh` печатает
самый старый build target среди bundled-библиотек в CI-логе, а stderr mpv
зеркалится в лог приложения (`thepit.log`, target `mpv`).

## Разработка

```sh
npm install
npm run tauri dev       # окно с hot-reload
npm run typecheck && npm run test && npm run build
```

Rust-ядро — `src-tauri/` (`cargo test`), фронтенд — `src/`
(TypeScript + Vite, без фреймворка). Windows-сборка — `scripts/fetch-mpv.ps1`
(кладёт mpv в `src-tauri/resources/mpv`) + `npm run tauri build`.
