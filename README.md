# secondlook

## О проекте

`secondlook` («второй взгляд») — десктопное приложение для фотографов и видеографов.

Помогает быстро оценить кадр — экспозицию, баланс белого/тёплость и контраст — и сравнить две версии фотографии между собой, чтобы увидеть, что в обработке получилось лучше, а что хуже.

## Возможности

- Разбор кадра: подсказки по экспозиции, теплоте и контрасту.
- Сравнение двух кадров бок о бок и переключение между ними одной клавишей (`F` или кнопка `<->`).
- Мультивыбор файлов при открытии: можно выбрать сразу два кадра — они загрузятся параллельно в фоне без зависания окна.
- Анимация заставки при запуске и плавное окно состояния при декодировании изображений.

## Запуск готовой программы (Windows)

Скачай файл `secondlook.exe` со вкладки [Releases](https://github.com/implwind/secondlook/releases) и просто запусти его — архив распаковывать не нужно. Устанавливать Python, .NET или Rust не требуется.

## Сборка из исходников

Требуется Rust (stable, тулчейн `x86_64-pc-windows-msvc`) и Microsoft C++ Build Tools.

```sh
cargo run --release
```

Готовый исполняемый файл после сборки лежит в `target/release/secondlook.exe`.

## Стек

- Rust + `eframe` / `egui` — нативный интерфейс
- `image` — декодирование изображений и расчёт метрик
- `rfd` — нативный диалог выбора файлов

---

## English

`secondlook` ("second look") is a desktop app for photographers and videographers.

It helps review exposure, white balance/warmth, and contrast, and compare two versions of a shot side by side to spot what improved and what got worse.

### Features

- Frame feedback on exposure, warmth, and contrast.
- Side-by-side frame comparison with quick A/B swap (`F` key or `<->` button).
- Multi-file selection with parallel background decoding (non-blocking UI).
- Animated splash screen and smooth decoding overlay.

### Running a prebuilt binary (Windows)

Download `secondlook.exe` directly from [Releases](https://github.com/implwind/secondlook/releases) and run it — no archive extraction needed. No Python, .NET, or Rust runtime is required.

### Building from source

Requires Rust (stable, `x86_64-pc-windows-msvc` toolchain) and Microsoft C++ Build Tools.

```sh
cargo run --release
```

The resulting executable is written to `target/release/secondlook.exe`.

### Stack

- Rust + `eframe` / `egui` — native desktop UI
- `image` — image decoding and frame metrics
- `rfd` — native file dialogs
