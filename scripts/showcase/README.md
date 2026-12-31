# Скрипты для съёмки и глубоких проверок secondlook

Всё работает на Windows, нужен только Python 3 с установленным `Pillow` (`pip install pillow`). Никаких сторонних пакетов для управления мышью/окнами не нужно (используется `ctypes` + Win32).

Тестовые запуски по умолчанию используют **изолированные папки `APPDATA`/`LOCALAPPDATA` в `C:\Temp`** и `SECONDLOOK_NO_SINGLE_INSTANCE=1` — твой настоящий конфиг и уже открытое окно `secondlook` не трогаются. NVIDIA GeForce Overlay на время скриншотов прячется автоматически.

## 1. Съёмка красивых прогонов под видео (`record_showcase.py`)

Скрипт плавно двигает курсор по дугам с easing-анимацией, открывает панели и крутит ползунки. Ставишь OBS захватывать окно и запускаешь:

```bash
# Полёт по стеклу и настройкам со своим реальным конфигом (свой акцент и параметры стекла):
python scripts/showcase/record_showcase.py --preset glass --real-profile --files "C:/путь/фото.jpg" --keep-open

# Прогон правок тулбара (EV / ББ / насыщенность) на паре кадров в A и B:
python scripts/showcase/record_showcase.py --preset compare --real-profile --files "C:/a.jpg" "C:/b.jpg" --keep-open

# Полёт магнифера по кадру с плавными дугами:
python scripts/showcase/record_showcase.py --preset loupe --real-profile --files "C:/путь/фото.jpg" --keep-open
```

Полезные флаги:
- `--exe путь/к/secondlook-pro.exe` — снять конкретную сборку (по умолчанию `target/release/secondlook.exe`).
- `--loops N` — повторить сцену N раз подряд без перезапуска.
- `--out-shots C:/Temp/shots` — сохранить PNG-скриншот после каждого цикла.
- `--keep-open` — оставить окно открытым после сценария (чтобы доснять вручную или продолжить под музыку).
- Без `--real-profile` используется чистый временный профиль с настройками по умолчанию.

Для своих маршрутов под музыку используй `sl_capture.Driver(hwnd)` из соседнего файла (`click`, `drag`, `move(cx, cy, dur=..., arc=...)`, `key`, `scroll`) — все координаты в **клиентских** пикселях окна.

## 2. Глубокие проверки (`audit_deep.py`)

Проверяет 4 вещи (мышь и фокус окна реальные — на время прогона не трогать мышь и не переключать окна):
1. `tiff` — реальный экспорт через диалог сохранения на диск, битность/альфа/пиксели TIFF, отмена экспорта, `В TIFF` на HEIC с альфой 10 бит и сетке тайлов со сверкой против эталонов `libheif`.
2. `conflict` — одновременный запуск Full и Pro на общий профиль: общий лог и перезапись настроек друг друга.
3. `stress` — быстрое листание папки (120 и 60 нажатий `→`) с магнифером и замером RAM / commit / видеопамяти (GPU Dedicated Usage).
4. `heic` — открытие 4 HEIC-фикстур (сетка тайлов + поворот `irot`, 10 бит с альфой, чистый красный, 1024×1024) в Full и Pro.

Запуск:

```bash
# Против релизных ассетов (по умолчанию target/release-assets):
python scripts/showcase/audit_deep.py --mode all --workdir C:/Temp/sl_deep_results

# Против свежесобранных бинарей (положи их папку через --exe-dir или укажи --full/--pro):
python scripts/showcase/audit_deep.py --full target/release/secondlook.exe --pro target/pro/secondlook.exe --mode all --workdir C:/Temp/sl_deep_after
```

Результаты сохраняются в `<workdir>/results_<mode>.json`, скриншоты — в `<workdir>/shots/`.
