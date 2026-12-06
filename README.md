# Fusion Import для SolidCraft

Прямой импорт **Fusion `.f3d` / `.f3z`**, без запуска Fusion.

Плагин сохраняет доступную геометрию, имена, компоненты и размещения.
Экспериментальная история эскизов и выдавливаний принимается после проверки
по сохранённым телам. При неподдерживаемой истории готовые тела остаются,
а прочитанные пользовательские параметры сохраняются как справочные.
Все известные потери перечислены в отчёте.

## Установка

1. Скачайте `fusion-import-0.1.1.zip` из [релиза](https://github.com/3Detalki/solidcraft-fusion-import/releases/latest) или возьмите его из `dist` после сборки.
2. SolidCraft **Preferences → Plugins → Install plugin…** → выберите ZIP.
3. **File → Open** → выберите F3D или F3Z, настройте импорт и откройте файл.
4. Проверьте Import report; сохраните отчёт в JSON и модель в `.sc`.

Нужен SolidCraft **0.56.0 или новее**. Плагин не запрашивает доступ
к соседним файлам и не использует сеть. Интерфейс рисует SolidCraft:
русские поля, общая тема приложения, собственная SVG-иконка.

История всех операций, ограничения эскизов, материалы и текстуры полностью
не восстановлены. Справочные параметры не управляют готовыми телами.
Режим принудительного сохранения истории может дать отличающуюся форму;
по умолчанию он выключен. Подробности — [руководство](docs/FUSION-IMPORT-RU.md).

## Сборка и проверка

```text
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
cargo test -p fusion-core -p autodesk-plugin --lib
python build.py
solidcraft-cli plugin check dist/fusion-import-0.1.1.zip --json
```

Основа: [Autodesk Import](https://github.com/patrickiel/solidcraft-autodesk-import),
экспериментальная ветка `fusion-history-extrude`, `e2689ee`.
Сохранены MIT/Apache-2.0, авторство и уведомления: [NOTICE-FORK.md](NOTICE-FORK.md).
Исходное описание — [README upstream](docs/README-UPSTREAM.md).

Пользовательские модели и отчёты не входят в репозиторий.

Проверки версии 0.1.0: [VALIDATION.md](docs/VALIDATION.md).

Работа над историей: [что восстановлено и что пока не редактируется](docs/HISTORY-TRANSFER-RU.md).
Исходные записи параметров и порядка операций сохраняются внутри `.sc` отдельно
от живых операций. Полная редактируемость сложной сборки пока не достигнута.
