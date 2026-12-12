# Chapez Client & Launcher

Исходники нативного клиента Chapez для Horizon 26.3 и Windows-лаунчера.

## Состав

- `client/src`: модули клиента, меню, визуальные эффекты, Scaffold и House Builder.
- `client/assets`: переводы клиента.
- `client/horizon-mod.toml`: описание мода и нативного mixin.
- `launcher`: интерфейс лаунчера, переносимый runtime и скрипты сборки.

Лаунчер позволяет ввести ник и запустить игру. Переносимый runtime распаковывает
встроенный архив в `%LOCALAPPDATA%\Chapez` и хранит пользовательские миры отдельно.

## Сборка

Текущие скрипты сохраняют пути исходной среды разработки: `C:\chapez-real`,
`C:\altbuild` и установленный Horizon в `%APPDATA%`. Перед сборкой на другой
машине адаптируйте константы путей в скриптах.

Для Python-скриптов нужны Python 3.13, Pillow и PyInstaller:

```powershell
python -m pip install pillow pyinstaller
```

Нативный мод требует совпадающего Horizon SDK и Rust 1.99.1 GNU.
SDK и готовые библиотеки в репозиторий не включены. `client/Cargo.toml`
ожидает SDK в `client/.horizon/sdk/api`. `build_visuals.py` использует
prebuilt-пакет установленного Horizon; проверьте его пути перед запуском.

В исходной раскладке среды:

```powershell
python C:\altbuild\verify_visuals.py
python C:\altbuild\build_visuals.py
python C:\altbuild\build_launcher.py
python C:\altbuild\build_portable.py
```

`build_portable.py` собирает локальные клиентские библиотеки и подготовленные
ресурсы в один EXE. Такие ресурсы не являются частью этого репозитория.

## Данные и ограничения

Игровые ресурсы Minecraft, Horizon SDK, EXE/DLL, аккаунты, личные миры,
логи и конфигурации игроков исключены. Для пересборки потребуются собственная
установка Horizon и подготовленные игровые ресурсы.

Автоматическая стройка использует предметы в руке и пакеты размещения;
действуют ограничения дальности и разрешения сервера.

В Cargo manifest клиента указана лицензия MIT; авторы мода указаны в
`client/horizon-mod.toml`. Этот экспорт не меняет лицензии зависимостей.
