# secondlook

## О проекте

`secondlook` («второй взгляд») — десктопное приложение для фотографов и видеографов.

Помогает быстро оценить кадр — экспозицию, баланс белого/тёплость и контраст — и сравнить две версии фотографии между собой, чтобы увидеть, что в обработке получилось лучше, а что хуже.

## Возможности

- Подсветка потерянных деталей прямо на фотографии: пересветы красным и провалы теней синим (как в Lightroom). Отдельные чекбоксы в правой панели, клавиша `J` — переключить обе сразу. Быстрый предпросмотр зажатием: `K` (пересветы) и `L` (провалы теней) — пока клавиша нажата, подсветка временно включается, а если галочка в чекбоксе уже стоит — наоборот временно скрывается. Все бинды работают при любой раскладке.
- Разбор кадра: экспозиция по линейной яркости (EV от средне-серого 0.18), пересветы и провалы теней в процентах, баланс белого по нейтральным участкам кадра (цветная одежда не сбивает оценку), контраст и насыщенность, RGB-гистограмма с индикаторами пересветов и провалов теней.
- Сравнение двух кадров сразу: разбор A и B с гистограммами и подсказками под фотографиями + блок «Что изменилось (B − A)» — насколько кадр стал светлее, теплее, контрастнее, сочнее и как изменились пересветы/провалы. Нижняя панель плавно скрывается и возвращается кликом по маленькому ярлычку «Разбор кадров» посередине её верхней границы. Правую панель тоже можно свернуть и развернуть кликом по ярлычку «Разбор» сверху неё — в схлопнутом виде остаётся узкая полоска с треугольником и значком.
- Три режима сравнения: **«Рядом»**, **«Шторка»** (перетаскиваемый разделитель поверх одного кадра, зум колесом здесь отключён, чтобы картинка не уезжала) и **«Разница»** (карта отличий пикселей |B − A| с усилением 1×–16×, зумом колесом, перетаскиванием и сбросом масштаба двойным кликом).
- Зум колесом мыши и панорамирование с синхронизацией между кадрами (двойной клик возвращает 100%), переключение A/B клавишей `F`, просмотр кадра B с удержанием `Space` в одиночном режиме.
- Быстрый ввод: перетаскивание файлов прямо в окно (2 файла сразу в A и B, 1 файл с `Shift` — сразу в B), мультивыбор в диалоге, параллельный фоновый декод до 3 файлов с учётом EXIF-поворота, открытие файлов аргументами командной строки (`secondlook.exe a.jpg b.jpg`).
- Поддержка RAW камер без внешних программ и DLL (всё вшито в один `secondlook.exe`): Canon `CR2`/`CR3`/`CRW` (включая C-RAW), Nikon `NEF`/`NRW`, Sony `ARW`/`SR2`/`SRF` (включая сжатый ARW6), универсальный `DNG` (включая ProRAW, lossless/lossy JPEG и JPEG XL), Fujifilm `RAF` (Bayer, X-Trans, SuperCCD, сжатый и несжатый), Panasonic/Leica `RW2`/`RWL`, Olympus/OM System `ORF`/`ORI`, Pentax `PEF`, Samsung `SRW`, Hasselblad `3FR`/`FFF`, Phase One/Leaf `IIQ`/`MOS`, Minolta `MRW`/`MDC`, Kodak `DCR`/`KDC`, Epson `ERF`, Mamiya `MEF`, Sigma `X3F`, GoPro `GPR` и другие. Разработка кадра по спецификации DNG: баланс белого с камеры, цветовые профили и тон-кривая, мягкий переход светов (без жёсткого среза яркостей), коррекция виньетки и EXIF-поворот. Особенность формата: Nikon в режиме High Efficiency (`HE` / `HE*`) хранит сенсорные данные по закрытой схеме, поэтому для них открывается встроенный в файл полноразмерный JPEG с камеры.
- Поддержка `HEIC` / `HEIF` (включая iPhone: сетки тайлов, 10 бит, Display P3 → sRGB, поворот `irot`/`imir`) — чистый Rust без внешних DLL, вшито в `secondlook.exe`. Кнопка **«В TIFF»** в шапке конвертирует открытые RAW/HEIC (или выбранные через диалог файлы) в несжатый TIFF **без потерь и с сохранением битности**: 16-бит RAW (`develop16`), 16-бит TIFF/PNG и 10-бит HEIC дают 16-бит TIFF, 8-бит источники — 8-бит TIFF. Файлы пишутся рядом с оригиналами без перезаписи (`<имя>.tif`, `<имя> (1).tif`, …).
- Панель инструментов (лупа, `EV`, `ББ`, сочность, насыщенность, контраст): работает на одном кадре и на кадре B в сравнении (включая кнопку «Подогнать под A»). Когда корректируешь одиночный кадр (или при выключенном сравнении), справа добавляется изменённая копия как **полноценный кадр B для сравнения**: появляются и работают все элементы сравнения (галочка «Сравнение», режимы «Рядом»/«Шторка»/«Разница», `<-> A/B` и `F`, `×`, синхронный зум, метрики A/B в правой панели, карточки и дельта внизу, лупа и пипетка на правках). В правом сайдбаре есть тумблер **«Правки как кадр B»** — если выключить, правки применяются прямо к одному кадру без добавления второго. При сбросе правок до дефолта превью-копия убирается. Кнопка **«Экспорт»** сохраняет редактируемый кадр в исходном разрешении с правками и выравниванием: **PNG** (8/16 бит, сохраняет прозрачность), **JPEG** или **TIFF** (LZW-сжатие без потерь, 8/16 бит, сохраняет альфу `ExtraSamples` и профиль sRGB) — формат выбирается расширением в диалоге сохранения. Конвертер **«В TIFF»** тоже пишет LZW-TIFF с сохранением альфы. По умолчанию правки применяются к одному кадру без создания копии (режим **«Правки как кадр B»** включается отдельно), а листание папки стрелками не сбрасывает правки и открытые попапы. В сайдбаре доступны кнопки **«Применить советы»** (пружинная анимация ползунков под рекомендации разбора), **«Выровнять горизонт»** (автоопределение наклона линии и поворот с кадрированием без чёрных углов, применяется и при экспорте) и **«Копировать кадр»** (`Ctrl+Shift+C` — кадр с правками в буфер обмена как картинка). При зуме >100% в углу кадра появляется перетаскиваемая мини-карта-навигатор.
- **Адаптивная яркость стекла** (в настройках стекла, блок «Оттенок»): когда средняя яркость фона под стеклом выше заданного порога, равномерно затемняет **всю поверхность стекла целиком** одним коэффициентом (без пятен по пикселям), чтобы белый текст был читаемым; тёмный фон не меняется. Настраивается тумблером «Адаптивная яркость стекла», слайдером силы адаптации и порогом яркости фона.
- Листание кадров текущей папки стрелками `←` и `→` (в слот A, с зажатым `Shift` — в слот B). Защита от гонки потоков: при быстром перелистывании итоговым всегда остаётся последний запрошенный кадр.
- Пипетка цвета при наведении на фото: свотч, RGB, HEX и яркость точки (отключается чекбоксом в правой панели). В сравнении показывает цвет одной и той же точки сразу в A и B. Клавиша `C` копирует HEX в буфер обмена.
- Полноэкранный режим по `F11` (выход по `Esc` или повторному `F11`).
- Настройки по кнопке-шестерёнке «Настройки» в левом верхнем углу (вместо лого и названия в шапке):
  - **Язык интерфейса**: Русский или English — переключаются кнопки, разбор метрик, советы, сравнение изменений, карточки загрузки и подпись пункта контекстного меню.
  - **Режим работы**: «Плавные анимации» (`Enhanced animations` — заставка, кольцо-прогрессбар, плавное проявление из блюра) или «Максимальное быстродействие» (без заставки и блюр-переходов; простая модалка `secondlook` без лого с названием текущей операции и тонкой полоской прогресса — закрывается мгновенно по готовности, перебивается новой загрузкой, а по `Esc` или крестику прячется сразу, оставляя загрузку идти в фоне). Все блоки внутри модалки выровнены по центру.
  - **Контекстное меню Проводника** перенесено сюда из правой панели (кнопка «Открыть папку логов» тоже здесь).
  - **Сбросить настройки** — возвращает стандартные значения и сохраняет их в конфиг.
  - **Удалить все файлы конфигурации** — отдельная кнопка с подтверждением повторным нажатием в течение 4 секунд: удаляет все файлы в папке конфигурации и сбрасывает текущие настройки в памяти, **не пересоздавая** файл конфигурации, пока ты снова не изменишь какую-то настройку. Логи лежат в другой папке и не удаляются.
  - Настройки сохраняются в `%APPDATA%\secondlook\config.toml` и применяются при следующем запуске.
- Анимация заставки с кольцом-прогрессбаром при запуске и карточка декодирования с таким же кольцом-прогрессбаром и процентами: кольцо растёт во время декода и добирает до 100% перед плавным закрытием окошка.
- Интеграция с Проводником без прав администратора: кнопка в настройках добавляет/убирает пункт «Открыть с помощью secondlook» (с иконкой программы) в контекстном меню обычных картинок и RAW-файлов (HKCU). Одно окно на программу: повторный запуск или выбор из меню не плодит окна, а передаёт файл(ы) уже открытому окну и выводит его на передний план; 2 выбранных файла открываются сразу в A и B. На Windows 11 пункт доступен через «Показать дополнительные параметры» / Shift+F10.
- Диагностика и логи: пишутся в `%LOCALAPPDATA%\secondlook\logs\secondlook.log` (с ротацией при переполнении ~3 МБ в `secondlook.prev.log`). Перехват паники сохраняет файл, строку, сообщение и бэктрейс; паники в фоновых потоках декодирования перехватываются (`catch_unwind`) и превращаются в сообщение об ошибке без падения всей программы. Кнопка «Открыть папку логов» в настройках сразу открывает папку в Проводнике.

Горячие клавиши: `Ctrl+O` — открыть кадр, `F` — поменять A и B местами, `←`/`→` — листать папку (`Shift` — в B), `C` — скопировать HEX пипетки, `F11` — полный экран, удерживать `Space` — временно показать B, `J`/`K`/`L` — подсветка пересветов и провалов теней. Поддерживаются JPG, PNG, WEBP, TIFF, BMP, HEIC/HEIF и RAW (CR2, CR3, CRW, NEF, NRW, ARW, SR2, SRF, DNG, RAF, RW2, RWL, ORF, ORI, PEF, SRW, IIQ, MOS, 3FR, FFF, MRW, MDC, DCR, KDC, ERF, MEF, STI, X3F, ARI, GPR, LRI).

### Как считаются метрики

- **Экспозиция (EV)** — насколько средняя яркость кадра отличается от эталонного средне-серого (18% отражения света). Яркость усредняется в линейном свете (как реальный свет, а не закодированные пиксели sRGB). `0 EV` — нейтральная экспозиция, `+1 EV` — вдвое светлее, `−1 EV` — вдвое темнее.
- **Провалы теней (%)** — доля пикселей, которые уперлись в чистый чёрный и потеряли детали (слева на гистограмме). Небольшой процент в тёмных областях нормален; при высоком проценте программа подсказывает поднять тени.
- **Пересветы (%)** — доля выжженных в чистый белый пикселей, где уже не вернуть детали светов (справа на гистограмме). Треугольники по углам гистограммы загораются, когда таких пикселей много.
- **Баланс белого** — тёплый, нейтральный или холодный. Считается не по всему кадру подряд (красное платье или синее небо сбивали бы оценку), а только по почти серым и белым участкам средней яркости. Если таких участков почти нет, программа честно помечает оценку как приблизительную.
- **Контраст** — разброс яркости между тенями и светами (стандартное отклонение). Небольшие значения означают мягкую, «плоскую» картинку, большие — высокий.
- **Насыщенность (%)** — средняя чистота/плотность цвета от 0% (чёрно-белое фото) до 100% (максимально насыщенные цвета).

### Как работает режим «Разница»

Режим отвечает на вопрос: «Какие именно пиксели изменились между версией A и версией B?».

1. Оба кадра приводятся к одинаковому размеру с длинной стороной около 1024 пикселей — чтобы расчёт был быстрым.
2. Для каждого пикселя берётся модуль разницы по цветовым каналам: `|B − A|`.
3. Пиксели с одинаковым цветом дают `0` — на экране они чёрные. Чем сильнее кадр B отличается от A в этом месте, тем ярче и белее пятно.
4. Переключатель **усиления (`1×`–`16×`)** просто умножает яркость этой карты разницы, чтобы мелкие изменения тона, цвета или мягкости кожи стали заметны глазу. В режиме «Разница» работает зум колесом мыши, сдвиг перетаскиванием и сброс масштаба к 100% двойным кликом.

Как пользоваться: открывай исходный кадр и его отредактированную версию и смотри карту разницы — пятна точно покажут области ретуши, локальной коррекции или сдвига цвета. Карта разницы не говорит «лучше или хуже» сама по себе, она показывает *где* и *насколько сильно* есть отличия; «лучше/хуже» оценивай глазами в режимах «Рядом» и «Шторка» и по метрикам снизу. Для двух разных снимков сцены не совпадают, поэтому разница светится почти по всему кадру — это нормально.

## Запуск готовой программы (Windows)

Скачай нужный файл со вкладки [Releases](https://github.com/implwind/secondlook/releases) и просто запусти его — архив распаковывать не нужно, устанавливать Python, .NET или Rust не требуется:

- `secondlook.exe` — **Full** (полный интерфейс Liquid Glass и плавные анимации).
- `secondlook-pro.exe` — **Pro** (без стекла и анимаций, полное разрешение кадров, 16-битные правки, ICC→sRGB, расширенная поддержка форматов).

## Сборка из исходников

Требуется Rust (stable, тулчейн `x86_64-pc-windows-msvc`) и Microsoft C++ Build Tools.

```sh
cargo run --release
```

Готовый исполняемый файл после сборки лежит в `target/release/secondlook.exe`.

Две сборочные конфигурации для релиза:

- **Full** — `cargo build --release` → `target/release/secondlook.exe` (стекло и плавные анимации по умолчанию).
- **Pro** — `cargo build --profile pro --features pro` → `target/pro/secondlook.exe` (без стекла и анимаций изначально; полное разрешение кадров с мипмаппингом, 16-битный тракт правок, ICC→sRGB через Windows ICM, расширенный список форматов и все бэкенды/кодеки; `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "unwind"` для защиты `catch_unwind`). Окно называется `secondlook pro`, контекстное меню использует отдельный пункт «Открыть с помощью secondlook pro» — рядом с пунктом обычного `secondlook`, они не перезаписывают друг друга и открывают свой экземпляр (порты IPC разные).

## Стек

- Rust + `eframe` / `egui` — нативный интерфейс
- `image` — декодирование обычных изображений и расчёт метрик
- `fcs-raw` (MIT/Apache-2.0) — чистый Rust декодер и проявка RAW (CR2/CR3, NEF/NRW, ARW, DNG, RAF, ORF, RW2 и др.), без внешних DLL
- `rfd` — нативный диалог выбора файлов

---

## English

`secondlook` ("second look") is a desktop app for photographers and videographers.

It helps review exposure, white balance/warmth, and contrast, and compare two versions of a shot side by side to spot what improved and what got worse.

### Features

- Highlight and shadow clipping overlay on the image: red for clipped highlights and blue for crushed shadows (Lightroom-style). Separate checkboxes in the right panel, `J` toggles both. Hold-to-peek keys `K` (highlights) and `L` (shadows) temporarily invert the overlay state while held. Keys are physical-position mapped, so they work with non-English layouts.
- Frame feedback: linear-light exposure (EV from 0.18 middle gray), highlight/shadow clipping percentages, white balance estimated on neutral areas (colorful clothes do not skew it), contrast, saturation, and RGB histograms with clipping indicators.
- Compare two shots with analysis of both right below the images plus a "what changed (B − A)" delta summary (brightness, warmth, contrast, saturation, clipping). The bottom panel smoothly collapses via its tab, and the right panel also collapses/expands with a smooth animation via its own tab (leaving a slim strip with a handle when collapsed).
- Three compare views: **Side by side**, **Wipe** (draggable divider over the images; wheel zoom is disabled here so the view never drifts), and **Difference** (per-channel |B − A| difference map with 1x–16x gain, mouse-wheel zoom, drag panning and double-click 100% reset).
- Mouse-wheel zoom and panning with sync option (double-click resets to 100%), `F` to swap A/B, hold `Space` to peek at frame B in single view.
- HEIC / HEIF support (including iPhone grid tiles, 10-bit, Display P3 → sRGB and `irot`/`imir` orientation) — pure Rust, linked into `secondlook.exe` with no external DLLs. The **To TIFF** button in the top bar converts open RAW/HEIC files (or files picked in a dialog) into uncompressed, bit-depth-preserving lossless TIFF: 16-bit RAW (`develop16`), 16-bit TIFF/PNG and 10-bit HEIC become 16-bit TIFF; 8-bit sources become 8-bit TIFF. Saved next to originals without overwriting (`<name>.tif`, `<name> (1).tif`, …).
- Tool dock (Magnifier, `EV`, `WB`, Vibrance, Saturation, Contrast): works on a single frame and on frame B in comparison mode (with "Match A"). When adjusting a single frame (or with comparison off), the edited copy is added on the right as a **full comparison frame B**: all comparison UI appears and works (Compare checkbox, Side-by-side/Wipe/Difference views, `<-> A/B` / `F`, `×`, sync zoom, A/B metrics sidebar, bottom cards and delta panel, loupe and color probe on the edited preview). A right-sidebar toggle ("Edits as frame B") turns this off so sliders edit the single frame directly. Resetting adjustments to defaults removes the preview copy. The **Export** button saves the edited frame at full original resolution with the current adjustments as an uncompressed TIFF via a save dialog — 16-bit when the source is above 8-bit (adjustments computed in 16-bit with 65536-entry LUTs, never quantized to 8-bit). The magnifier also works in Difference view.
- **Adaptive glass brightness** (glass settings, Tint section): when average backdrop luminance behind a glass shape exceeds a threshold, evenly darkens the **entire glass surface** with one uniform factor (no pixel-level blotches) so white text stays readable; dark backgrounds are left untouched. Configurable via the "Adaptive glass brightness" toggle, strength slider and brightness threshold slider.
- Drag-and-drop files into the window (two files go straight to A and B, one file with `Shift` goes to B), multi-file picker, parallel background decoding of up to 3 files with EXIF orientation support, command-line file arguments (`secondlook.exe a.jpg b.jpg`).
- Camera RAW support with no external tools or DLLs (everything linked into a single `secondlook.exe`): Canon `CR2`/`CR3`/`CRW` (incl. C-RAW), Nikon `NEF`/`NRW`, Sony `ARW`/`SR2`/`SRF` (incl. compressed ARW6), `DNG` (incl. ProRAW, lossless/lossy JPEG and JPEG XL), Fujifilm `RAF` (Bayer, X-Trans, SuperCCD, compressed/uncompressed), Panasonic/Leica `RW2`/`RWL`, Olympus/OM System `ORF`/`ORI`, Pentax `PEF`, Samsung `SRW`, Hasselblad `3FR`/`FFF`, Phase One/Leaf `IIQ`/`MOS`, Minolta `MRW`/`MDC`, Kodak `DCR`/`KDC`, Epson `ERF`, Mamiya `MEF`, Sigma `X3F`, GoPro `GPR` and more. Developed per the DNG spec: as-shot white balance, color profiles and tone curve, smooth highlight roll-off, vignette correction and EXIF orientation. Format note: Nikon High Efficiency (`HE` / `HE*`) uses a closed sensor encoding, so those files open via the full-resolution embedded camera JPEG.
- Folder browsing with arrow keys: Left/Right loads previous/next image in the folder into A (with Shift into B), protected against out-of-order background decodes.
- Color picker on hover: RGB, HEX and brightness readout (toggleable in the right panel). In compare mode shows the same point in A and B side by side; `C` copies the HEX to clipboard.
- Fullscreen mode on `F11` (exit via `Esc` or `F11`).
- Settings via the gear button in the top-left corner (replacing the logo/title in the header):
  - **Interface language**: Russian or English — switches buttons, metric breakdown, tips, delta summary, loading overlays, and the Explorer context-menu label.
  - **Mode**: "Enhanced animations" (startup splash, progress-ring card, blur-to-sharp reveal) or "Maximum performance" (no splash or blur transitions; a minimal `secondlook` card with no logo showing the current operation and a thin progress bar — closes immediately on completion, is superseded by new loads, and hides instantly on `Esc` or its close button while decoding continues in the background). Content inside the settings window is center-aligned.
  - **Explorer context menu** toggle and **logs folder** button live here (moved from the right panel).
  - **Reset settings** restores defaults and saves them.
  - **Delete all configuration files** is a separate button with a 4-second second-click confirmation: it deletes every file in the config folder and resets in-memory settings without recreating a config file until you change a setting again. Logs are stored elsewhere and are not deleted.
  - Settings persist in `%APPDATA%\secondlook\config.toml`.
- Splash screen with a single progress-ring animation and a smooth decoding overlay card.
- Optional Explorer context-menu item ("Открыть с помощью secondlook", with embedded icon) for standard images and RAW via a settings toggle — per-user registry (HKCU), no admin rights required. Single-instance app: re-opening files forwards them to the existing window (2 selected files go to A and B) and brings it to front (Windows 11: under "Show more options" / Shift+F10).

Shortcuts: `Ctrl+O` open frame, `F` swap A/B, hold `Space` to peek at B. Supported formats: JPG, PNG, WEBP, TIFF, BMP, HEIC/HEIF and RAW (CR2, CR3, CRW, NEF, NRW, ARW, SR2, SRF, DNG, RAF, RW2, RWL, ORF, ORI, PEF, SRW, IIQ, MOS, 3FR, FFF, MRW, MDC, DCR, KDC, ERF, MEF, STI, X3F, ARI, GPR, LRI).

### v0.5 additions
- Export saves PNG (8/16-bit with alpha), JPEG or LZW-compressed lossless TIFF (with alpha and sRGB profile); **To TIFF** also converts open PNG/TIFF files. Right-sidebar buttons: **Apply suggestions** (spring-animated slider targets), **Straighten horizon** (auto tilt detection and crop without black corners), **Copy frame** (`Ctrl+Shift+C` image clipboard). Zoomed views show a draggable navigator minimap. Full and Pro keep separate config folders and log files; edits no longer reset when flipping folder frames.

### How the metrics work

- **Exposure (EV)** — how far the average brightness deviates from 18% middle gray, averaged in linear light (not gamma-encoded sRGB). `0 EV` is on reference, `+1 EV` is twice as bright, `−1 EV` is twice as dark.
- **Shadow clipping (%)** — percentage of pixels pushed to pure black where shadow detail is lost (left edge of the histogram).
- **Highlights (%)** — percentage of pixels clipped to pure white where highlight detail is gone (right edge of the histogram). Corner triangles light up when clipping is noticeable.
- **White balance** — warm, neutral, or cool. Estimated only from near-neutral gray/white areas (midtones to highlights with low saturation), so a red dress or blue sky does not fool it. When few neutral pixels exist, the estimate is marked approximate.
- **Contrast** — spread of brightness (standard deviation). Lower values mean a softer/flatter look, higher values a punchier one.
- **Saturation (%)** — mean color saturation from 0% (black and white) to 100% (fully saturated colors).

### How Difference mode works

1. Both images are resized to a common size with a long edge of ~1024 pixels for speed.
2. For each pixel we compute the absolute per-channel difference: `|B − A|`.
3. Identical pixels become pure black. The more pixels changed in tone or color, the brighter the spot.
4. The gain buttons (`1×`–`16×`) multiply the brightness of the difference map so subtle grading, skin retouching, or local edits become easy to see. In Difference view you can zoom with the mouse wheel, pan by dragging, and reset to 100% with a double-click.

Use it on two versions of the *same* frame (original vs edited) to locate edits and check detail retention. It highlights *where* and *how strongly* pixels differ — judge whether a change is an improvement visually in Side-by-side or Wipe mode and with the metrics panel below. Comparing two unrelated photos lights up the whole frame, which is expected.

### Running a prebuilt binary (Windows)

Download the build you need directly from [Releases](https://github.com/implwind/secondlook/releases) and run it — no archive extraction or Python, .NET, or Rust runtime required:

- `secondlook.exe` — **Full** (full Liquid Glass UI and smooth animations).
- `secondlook-pro.exe` — **Pro** (no glass or animations, full-resolution frame display, 16-bit adjustments, ICC→sRGB, extended format support).

### Building from source

Requires Rust (stable, `x86_64-pc-windows-msvc` toolchain) and Microsoft C++ Build Tools.

```sh
cargo run --release
```

The resulting executable is written to `target/release/secondlook.exe`.

Two release build configurations:

- **Full** — `cargo build --release` → `target/release/secondlook.exe` (glass and smooth animations by default).
- **Pro** — `cargo build --profile pro --features pro` → `target/pro/secondlook.exe` (no glass or animations out of the box; full-resolution mipmapped display, 16-bit adjustment pipeline, Windows ICM ICC-to-sRGB, extended format support with all GPU backends and codecs; built with `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, and `panic = "unwind"` so worker `catch_unwind` guards stay active). Window title is `secondlook pro`, and its Explorer context-menu item is a separate «Open with secondlook pro» alongside regular secondlook — they never overwrite each other and launch/forward to their own instance (distinct IPC ports).

### Stack

- Rust + `eframe` / `egui` — native desktop UI
- `image` — standard image decoding and frame metrics
- `fcs-raw` (MIT/Apache-2.0) — pure-Rust camera RAW decoder and developer (CR2/CR3, NEF/NRW, ARW, DNG, RAF, ORF, RW2, etc.), no external DLLs
- `heif-oxide` (MIT/Apache-2.0) and `rust_h265` (MIT/Apache-2.0) — pure-Rust HEIC/HEIF container and HEVC decoder, no C dependencies or external DLLs
- `rfd` — native file dialogs
