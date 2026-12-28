# The Pit — десктопный клиент

**The Pit** («Яма») — Tauri v2-десктопный клиент для сервера **musik**:
библиотека, поиск, воспроизведение, радио, миксы, плейлисты, избранное,
история прослушивания.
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

### Установка без карантина (рекомендуется)

Атрибут `com.apple.quarantine` навешивает **браузер** на скачанный файл, и
Gatekeeper проверяет только quarantined-приложения. Загрузки из терминала
его не получают — такое приложение откроется при первом запуске **без
`xattr`**. CI публикует каждую сборку из `master` как rolling-релиз
`nightly`, а `scripts/install-mac.sh` скачивает DMG через curl, монтирует
его и заменяет «The Pit.app» в «Программах»:

```sh
curl -fsSL https://raw.githubusercontent.com/PrepConcedeITIS/pit/master/scripts/install-mac.sh | bash
```

### Если скачивали через браузер

DMG не подписан и не нотаризован, поэтому при первом запуске macOS его
не откроет. Снимите карантин:
`xattr -dr com.apple.quarantine "/Applications/The Pit.app"`
(на macOS 15+ правый клик → «Открыть» уже не работает; альтернатива —
Системные настройки → Конфиденциальность и безопасность → «Открыть всё равно»).
Без аккаунта Apple Developer ($99/год) и нотарилизации иначе не обойтись —
это политика Apple, обходится только установкой из терминала (см. выше).

## CI: сборка macOS DMG

`.github/workflows/macos-dmg.yml` запускается **автоматически на каждый push
в `master`**, а также вручную: Actions → «macOS DMG» → «Run workflow».
Репо публичный — стандартные macOS-раннеры там бесплатны. Сборка на Apple
Silicon-раннере: ставится mpv из Homebrew, затем выполняется
`scripts/build-mac.sh` (mpv со всеми зависимостями вкладывается в бандл),
и DMG публикуется артефактом `thepit-macos-arm64` (хранится 14 дней), а
затем — rolling-релизом `nightly` (тот же DMG по стабильной ссылке; его
использует установочный скрипт из README выше). Холодная сборка занимает
примерно 30–50 минут.

Раннер запинен на `macos-15`: бутылки Homebrew компилируются под версию ОС
раннера, и на более старых macOS dyld роняет mpv при старте (SIGABRT,
«symbol not found»). Бандл mpv поэтому требует **macOS ≥ 15**; на новых
системах работает (символы только добавляются). `scripts/build-mac.sh` печатает
в CI-логе `minos` и самый новый **SDK** среди bundled-библиотек (реальный
минимум macOS — это SDK, под которого скомпилированы бутылки), а stderr mpv
зеркалится в лог приложения (`thepit.log`, target `mpv`).

Сборка Windows — `.github/workflows/windows-installer.yml` (тот же триггер):
x64-инсталляторы NSIS + MSI с вложенным mpv (зафиксированная сборка
SourceForge shinchiro, x86_64 без v3 — для совместимости со старыми CPU;
workflow проверяет SHA256 архива), артефакт `thepit-windows-x64` и
rolling-релиз `windows-nightly`. Инсталляторы не подписаны: SmartScreen при
первом запуске предупредит — «Подробнее» → «Выполнить в любом случае».

## Обновления

Настройки → «Обновления»: кнопка «Проверить обновления» сверяет текущую
сборку с nightly-релизами платформы на GitHub (номер сборки — номер прогона
CI, прошивает `build.rs`; у сборок из исходников сравнение по дате). При
запуске приложение проверяет обновления само: если есть новая сборка,
появляется тост с кнопкой «Установить» — обновление ставится прямо из
приложения. macOS: DMG монтируется, бандл заменяется на месте (с откатом при
ошибке), затем кнопка «Перезапустить». Windows: NSIS-инсталлятор
скачивается и запускается, приложение закрывается само (SmartScreen
предупредит — инсталляторы не подписаны). Ручная установка по-прежнему
доступна: macOS — командой из раздела установки выше; Windows — инсталлятором
из релиза `windows-nightly`.

## Разработка

```sh
npm install
npm run tauri dev       # окно с hot-reload
npm run typecheck && npm run test && npm run build
```

Rust-ядро — `src-tauri/` (`cargo test`), фронтенд — `src/`
(TypeScript + Vite, без фреймворка). Windows-сборка — `scripts/fetch-mpv.ps1`
(кладёт mpv в `src-tauri/resources/mpv`) + `npm run tauri build`.
