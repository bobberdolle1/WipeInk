<p align="center"><img src="assets/banner.svg" alt="WipeInk Tattoo Studio"></p>

# WipeInk

Design tattoos, signs, murals and clan lettering on Windows x64. The RU/EN editor works with local artwork. **Paint** can capture a window and control the mouse, including in Rust's tattoo and sign editors.

Эскизы татуировок, вывесок, муралов и клановых надписей для Windows x64. В редакторе можно работать локально. **Нанесение** умеет захватывать окно и управлять мышью, в том числе в редакторах тату и табличек Rust.

[Downloads / Скачать](#downloads) · [English](#english) · [Русский](#русский) · [Guide / Руководство](docs/USAGE.md) · [Changelog](CHANGELOG.md) · [Build](#build-from-source)

## Downloads

| Windows x64 | Features / Возможности |
| --- | --- |
| **[v0.4.1 — Latest / Стабильная](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.1)** | Checked recovery, layer selection, editable packs, solid color and automatic orbit. / Проверка чекпоинтов, выбор слоёв, редактируемые пакеты, заливка цветом и автоматический обход. |
| [v0.4.0-rc.2 — Pre-release / Предварительная](https://github.com/bobberdolle1/WipeInk/releases/tag/v0.4.0-rc.2) | Earlier preview of orbit and solid color. / Ранняя версия обхода и заливки цветом. |

[All releases / Все версии](https://github.com/bobberdolle1/WipeInk/releases)

**Before running / Перед запуском**

In **Assets**, download `WipeInk-portable-win-x64.zip` (includes notices) or `WipeInk.exe`, plus `SHA256SUMS.txt` **from the same release**. In the download folder, run the PowerShell command for your file.

В разделе **Assets** скачайте `WipeInk-portable-win-x64.zip` (с лицензиями) или `WipeInk.exe` и файл `SHA256SUMS.txt` **из того же релиза**. В папке загрузки выполните в PowerShell команду для своего файла.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\WipeInk-portable-win-x64.zip
# or / или
Get-FileHash -Algorithm SHA256 -LiteralPath .\WipeInk.exe
```

Compare all 64 hex digits with the line for that filename in `SHA256SUMS.txt` (case doesn't matter). If missing or different, **do not run it**. The release is unsigned. A match checks file integrity, not the publisher or safety. Do not bypass SmartScreen or other protections. For the ZIP, extract the entire archive before opening `WipeInk.exe`.

Сверьте все 64 символа с суммой для того же имени файла в `SHA256SUMS.txt` без учёта регистра. Если суммы нет или она отличается, **не запускайте файл**. У сборки нет цифровой подписи. Совпадение подтверждает целостность, но не личность издателя и не безопасность. Не обходите SmartScreen и другие средства защиты. Перед запуском `WipeInk.exe` из ZIP распакуйте весь архив.

## English

**Rust account risk.** [Facepunch ToS §3.1(v)](https://facepunch.com/legal/tos) prohibits creating, using, making available or distributing automation software that interacts with or affects Facepunch Services. WipeInk sends mouse input. Using it with Rust may lead to suspension or a ban, even on a private server. This unofficial project claims neither approval nor anti-cheat safety. Do not automate Rust without authorization.

1. In **Sketch**, import an image (`Ctrl+I`), paste (`Ctrl+V`), or choose a stencil, camo pattern or text.
2. Adjust the image, then save an editable `.wipeink` project (`Ctrl+S`) or export a PNG. You don't need a game to design artwork.
3. For an authorized target only, review the [Paint controls and limits](docs/USAGE.md#english). **Stop with `Ctrl+Shift+F10` or `Esc`.**

**Upgrading to 0.4.1:** Save your project separately. Older checkpoints cannot resume. The new ETA covers the current view, not an entire orbit.

## Русский

**Риск блокировки аккаунта Rust.** [Правила Facepunch, §3.1(v)](https://facepunch.com/legal/tos) запрещают создавать, использовать, предоставлять и распространять программы автоматизации, взаимодействующие с сервисами Facepunch или влияющие на них. WipeInk управляет мышью. Использование с Rust может привести к блокировке, в том числе на частном сервере. Проект неофициальный, одобрение Facepunch и безопасность для античита не подтверждены. Не автоматизируйте Rust без разрешения.

1. Во вкладке **Эскиз** откройте изображение (`Ctrl+I`), вставьте его из буфера (`Ctrl+V`) или выберите трафарет, камуфляж либо текст.
2. Настройте рисунок и сохраните редактируемый проект `.wipeink` (`Ctrl+S`) или экспортируйте PNG. Для работы над эскизом игра не нужна.
3. Только если автоматизация разрешена, изучите [управление и ограничения нанесения](docs/USAGE.md#русский). **Остановка: `Ctrl+Shift+F10` или `Esc`.**

**При переходе на 0.4.1:** сохраните проект отдельно. Продолжить работу со старого чекпоинта нельзя. Новая оценка времени относится только к текущему ракурсу, а не ко всему обходу.

## Build from source

Windows x64. The workspace declares Rust 1.95 as its minimum; Windows CI and packaging use Rust 1.98.0 MSVC. Install the Visual Studio Build Tools C++ workload and a Windows SDK.

```powershell
cargo +1.98.0-x86_64-pc-windows-msvc build --locked --release -p wipeink-app --bin WipeInk
```

For a local MinGW-w64 build with `rust-lld` instead of MSVC, use a separate PowerShell session:

```powershell
$env:RUSTFLAGS = "-C linker=$env:USERPROFILE\.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe -C linker-flavor=ld.lld"
cargo +stable-x86_64-pc-windows-gnu build --locked --release -p wipeink-app --bin WipeInk
```

Output: `target\release\WipeInk.exe`. This local build is not a published release. See [checks](docs/VERIFICATION.md), [platform and file compatibility](docs/COMPATIBILITY.md), [contributing](CONTRIBUTING.md) and [security reporting](SECURITY.md).

## License

[MIT](LICENSE). Third-party works retain their own terms. The license does not grant permission to automate other services. See [policy and evidence](docs/RESEARCH.md#policy-boundary).
