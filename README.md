# FileForge

Локальное настольное приложение для Windows 11 x64. Версия 0.0.1 реализует фундамент проекта. В окне доступны главная, очередь текущего сеанса и переключение темы. В режиме разработки операция «Проверка контракта» проходит через Tauri IPC и Rust, проверяет сериализацию параметров и возвращает фактическое состояние. Пользовательская сборка показывает пустой реестр. Конвертация изображений и предпросмотр операции запланированы для MVP.

## Запуск на Windows

Нужны Node.js 24 с npm, стабильный Rust MSVC x64, Visual Studio Build Tools с компонентами разработки C++ и Windows SDK, Microsoft Edge WebView2 Runtime. Для веб-теста нужен Microsoft Edge. [Требования Tauri к Windows](https://v2.tauri.app/start/prerequisites/)

Запустите приложение из корня проекта в PowerShell.

```powershell
npm ci
npm run tauri dev
```

Для демонстрации нажмите «Запустить проверку». Откройте «Очередь» и проверьте статус «Завершено». Запустите вторую проверку, убедитесь, что ID различаются. Обновите окно в режиме разработки — обе записи должны вернуться из Rust. Переключите тему. Закрытие приложения завершает сеанс. Тестовая операция работает в памяти и может завершиться до следующей отрисовки интерфейса.

Для сборки отдельного приложения без установщика выполните команды ниже.

```powershell
npm run tauri build -- --no-bundle
.\src-tauri\target\release\fileforge.exe
```

Ожидается пустой список операций и пустая очередь. Веб-сервер `npm run dev` отдельно от Tauri показывает состояние недоступного ядра.

## Проверки

```powershell
npm run format:check
npm run lint
npm test
npm run build
npm run test:e2e
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo test --release --manifest-path src-tauri/Cargo.toml --locked registry_matches_build_profile
```

Vitest проверяет порядок снимков, Playwright — поведение веб-интерфейса при отсутствии ядра, навигацию и тему. Cargo проверяет регистрацию операций, формат запросов и переходы реальной задачи. GitHub Actions повторяет проверки на Windows после отправки проекта в репозиторий.

Автоматическая нативная проверка открывает собранный EXE в отдельном временном профиле WebView2. В debug она запускает две задачи, проверяет доставку события и восстановление очереди после перезагрузки окна. В release проверяет пустой реестр и ответ ядра при попытке запустить диагностическую операцию напрямую.

```powershell
npm run tauri build -- --debug --no-bundle
node tests/native/smoke.mjs debug
npm run tauri build -- --no-bundle
node tests/native/smoke.mjs release
```

## Устройство проекта

- `src-tauri/src` — доменные типы, реестр адаптеров, очередь, команды IPC и точка сборки приложения.
- `src/lib`, `src/stores` — клиент IPC, подключение и отображаемый снимок очереди. Локальные компоненты shadcn/ui находятся в `src/components/ui`, конфигурация — в `components.json`, темы и стили Tailwind — в `src/styles.css`.
- `tests/fixtures` — примеры контракта, общие для Rust и TypeScript. `tests/web` — браузерные проверки.
- Спецификация, план реализации, архитектурные решения и инструкции для агентов хранятся отдельно от Git в рабочей папке проекта.
