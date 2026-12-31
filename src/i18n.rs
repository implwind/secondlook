use crate::settings::Language;

#[inline]
fn pick(lang: Language, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Language::Ru => ru,
        Language::En => en,
    }
}

pub fn tr(lang: Language, key: &str) -> &'static str {
    match key {
        "m_exposure" => pick(lang, "Экспозиция", "Exposure"),
        "m_exposure_ev" => pick(lang, "Экспозиция (EV)", "Exposure (EV)"),
        "m_wb" => pick(lang, "Баланс белого", "White balance"),
        "m_contrast" => pick(lang, "Контраст", "Contrast"),
        "m_sat" => pick(lang, "Насыщенность", "Saturation"),
        "m_shadows" => pick(lang, "Провалы теней", "Shadow clipping"),
        "m_highlights" => pick(lang, "Пересветы", "Highlight clipping"),
        "tag_dark" => pick(lang, "темновато", "underexposed"),
        "tag_bright" => pick(lang, "ярковато", "overexposed"),
        "tag_ok" => pick(lang, "в норме", "well exposed"),
        "tag_warm" => pick(lang, "тёплый", "warm"),
        "tag_cool" => pick(lang, "холодный", "cool"),
        "tag_neutral" => pick(lang, "нейтральный", "neutral"),
        "tag_soft" => pick(lang, "мягкий", "low contrast"),
        "tag_hard" => pick(lang, "высокий", "high contrast"),
        "tag_norm" => pick(lang, "норма", "medium contrast"),
        "delta_warmer" => pick(lang, "теплее", "warmer"),
        "delta_cooler" => pick(lang, "холоднее", "cooler"),
        "delta_same" => pick(lang, "без сдвига", "no shift"),

        "tip_exposure" => pick(
            lang,
            "Средняя яркость кадра относительно эталонного серого (18%) в ступенях экспозиции (EV): +1 EV — вдвое светлее, −1 EV — вдвое темнее.",
            "Mean brightness relative to reference middle gray (18%) in exposure stops (EV): +1 EV is twice as bright, −1 EV is half as bright.",
        ),
        "tip_shadows" => pick(
            lang,
            "Доля пикселей, где все три канала почти в чистом чёрном (≤5 из 255) — детали теней потеряны. Подсвечиваются синим: зажатие L показывает маску, J переключает обе маски, галочка справа держит её постоянно.",
            "Share of pixels where all three channels are near pure black (≤5 of 255) — shadow detail is lost. Shown in blue: hold L to view, J toggles both masks, or keep enabled with the checkbox on the right.",
        ),
        "tip_highlights" => pick(
            lang,
            "Доля пикселей, где все три канала выжжены почти в чистый белый (≥250 из 255) — детали светов потеряны. Подсвечиваются красным: зажатие K показывает маску, J переключает обе маски, галочка справа держит её постоянно.",
            "Share of pixels where all three channels are blown to near pure white (≥250 of 255) — highlight detail is lost. Shown in red: hold K to view, J toggles both masks, or keep enabled with the checkbox on the right.",
        ),
        "tip_wb_fmt" => pick(
            lang,
            "Считается по нейтральным серым/белым участкам, а не по цветной одежде. Отношение красного к синему каналу: {w} (1.00 — нейтрально).",
            "Estimated on neutral gray/white areas rather than colored clothing. Red-to-blue channel ratio: {w} (1.00 = neutral).",
        ),
        "tip_contrast" => pick(
            lang,
            "Разброс яркости между тенями и светами: до 0.12 — мягкий кадр, выше 0.24 — высокий.",
            "Brightness spread between shadows and highlights: below 0.12 is soft, above 0.24 is punchy.",
        ),
        "tip_sat" => pick(
            lang,
            "Средняя насыщенность цвета: 0% — чёрно-белое фото, 100% — максимально чистые и плотные цвета.",
            "Mean color saturation: 0% is grayscale, 100% is maximum color purity.",
        ),

        "ct_dark_hi" => pick(
            lang,
            "Кадр тёмный, но света уже режутся ({hi}%) — поднимай тени, а не экспозицию.",
            "Underexposed, but highlights are already clipping ({hi}%) — lift shadows instead of raising exposure.",
        ),
        "ct_dark_sh" => pick(
            lang,
            "Темновато относительно эталона: можно поднять экспозицию на ~{ev} EV или приподнять тени.",
            "Underexposed relative to middle gray — try Exposure +{ev} EV or lifting Shadows.",
        ),
        "ct_dark" => pick(
            lang,
            "Темновато относительно эталона: можно поднять экспозицию на ~{ev} EV.",
            "Underexposed relative to middle gray — try Exposure +{ev} EV.",
        ),
        "ct_bright_hi" => pick(
            lang,
            "Ярковато при наличии пересветов ({hi}%): попробуй снизить экспозицию на {ev} EV.",
            "Overexposed with highlight clipping ({hi}%): try Exposure −{ev} EV and recovering highlights.",
        ),
        "ct_hi_only" => pick(
            lang,
            "Средняя яркость в норме, но пересветы занимают {hi}% кадра — проверь света.",
            "Overall exposure is fine, but blown highlights cover {hi}% of the image — check your whites.",
        ),
        "ct_sh_only" => pick(
            lang,
            "Экспозиция близка к норме, но тени провалены ({sh}% кадра).",
            "Exposure is close to normal, but shadows are crushed ({sh}% of the image) — consider lifting Shadows.",
        ),
        "ct_neutral_exp" => pick(
            lang,
            "Экспозиция близка к эталонному диапазону.",
            "Exposure is within the typical middle-gray range.",
        ),
        "ct_wb_approx" => pick(
            lang,
            "Баланс белого оценён приблизительно: мало серых или белых участков.",
            "Approximate WB — not enough neutral gray or white areas in the shot.",
        ),
        "ct_wb_warm" => pick(
            lang,
            "Баланс белого тёплый: попробуй сдвинуть температуру в холодную сторону.",
            "WB is warm — lower Temp (move Kelvin cooler).",
        ),
        "ct_wb_cool" => pick(
            lang,
            "Баланс белого холодный: можно чуть добавить тепла в цветах.",
            "WB is cool — add a touch of Temp warmth.",
        ),
        "ct_wb_neutral" => pick(
            lang,
            "Баланс белого близок к нейтральному.",
            "WB is close to neutral.",
        ),
        "ct_contrast_soft" => pick(
            lang,
            "Контраст мягкий: лёгкая S-кривая или добавление контраста дадут плотность.",
            "Low contrast — a gentle S-curve on the Tone Curve would add depth.",
        ),
        "ct_contrast_hard" => pick(
            lang,
            "Контраст высокий: следи, чтобы тени не проваливались, а света не выгорали.",
            "High contrast — make sure shadows aren’t crushed and highlights aren’t blown.",
        ),
        "ct_contrast_ok" => pick(
            lang,
            "Контраст в умеренном диапазоне, насыщенность цвета {sat}%.",
            "Contrast is in a normal range, color saturation is {sat}%."
        ),

        "delta_title" => pick(lang, "Что изменилось (B − A)", "What changed (B − A)"),
        "d_tip_ev" => pick(
            lang,
            "Изменение средней яркости в ступенях экспозиции (EV). Плюс — в B светлее, минус — темнее.",
            "Change in mean brightness in exposure stops (EV). Plus means B is brighter, minus means darker.",
        ),
        "d_tip_wb" => pick(
            lang,
            "Сдвиг цветовой температуры кадра B по сравнению с кадром A.",
            "Shift in color temperature of frame B compared to A.",
        ),
        "d_tip_contrast" => pick(
            lang,
            "Изменение разброса яркости. Больше +0.02 — кадр стал заметно контрастнее, меньше −0.02 — мягче.",
            "Change in brightness spread. Above +0.02 is noticeably punchier, below −0.02 is softer.",
        ),
        "d_tip_sat" => pick(
            lang,
            "Изменение средней насыщенности цвета: в A было {a}%, в B стало {b}%.",
            "Change in mean color saturation: {a}% in A, {b}% in B.",
        ),
        "d_tip_sh" => pick(
            lang,
            "Изменение доли чисто чёрных пикселей. Зелёный минус — проваленных теней стало меньше.",
            "Change in share of pure black pixels. Green minus means less shadow clipping.",
        ),
        "d_tip_hi" => pick(
            lang,
            "Изменение доли выжженных белых пикселей. Зелёный минус — пересветов стало меньше.",
            "Change in share of blown white pixels. Green minus means fewer clipped highlights.",
        ),

        "ph_ev_slight_pos" => pick(lang, "Кадр стал чуть светлее.", "Slightly brighter."),
        "ph_ev_pos" => pick(lang, "Кадр стал светлее.", "Brighter."),
        "ph_ev_strong_pos" => pick(lang, "Кадр стал заметно светлее.", "Noticeably brighter."),
        "ph_ev_slight_neg" => pick(lang, "Кадр стал чуть темнее.", "Slightly darker."),
        "ph_ev_neg" => pick(lang, "Кадр стал темнее.", "Darker."),
        "ph_ev_strong_neg" => pick(lang, "Кадр стал заметно темнее.", "Noticeably darker."),
        "ph_wb_slight_w" => pick(lang, "Баланс белого чуть теплее.", "Slightly warmer WB."),
        "ph_wb_w" => pick(lang, "Баланс белого теплее.", "Warmer WB."),
        "ph_wb_slight_c" => pick(lang, "Баланс белого чуть холоднее.", "Slightly cooler WB."),
        "ph_wb_c" => pick(lang, "Баланс белого холоднее.", "Cooler WB."),
        "ph_c_slight_hi" => pick(lang, "Контраст чуть выше.", "Slightly higher contrast."),
        "ph_c_hi" => pick(lang, "Контраст выше.", "Higher contrast."),
        "ph_c_slight_lo" => pick(lang, "Контраст чуть ниже.", "Slightly lower contrast."),
        "ph_c_lo" => pick(lang, "Контраст ниже.", "Lower contrast."),
        "ph_sat_slight_hi" => pick(lang, "Насыщенность чуть выше.", "Slightly higher saturation."),
        "ph_sat_hi" => pick(lang, "Насыщенность выше.", "Higher saturation."),
        "ph_sat_slight_lo" => pick(lang, "Насыщенность чуть ниже.", "Slightly lower saturation."),
        "ph_sat_lo" => pick(lang, "Насыщенность ниже.", "Lower saturation."),
        "ph_sh_less_slight" => pick(lang, "Провалы теней стали чуть меньше.", "Slightly less shadow clipping."),
        "ph_sh_less_strong" => pick(lang, "Провалы теней стали заметно меньше.", "Noticeably less shadow clipping."),
        "ph_sh_less" => pick(lang, "Провалы теней стали меньше.", "Less shadow clipping."),
        "ph_sh_more_slight" => pick(lang, "Провалы теней стали чуть больше.", "Slightly more shadow clipping."),
        "ph_sh_more_strong" => pick(lang, "Провалы теней стали заметно больше.", "Noticeably more shadow clipping."),
        "ph_sh_more" => pick(lang, "Провалы теней стали больше.", "More shadow clipping."),
        "ph_hi_less_slight" => pick(lang, "Пересветов стало чуть меньше.", "Slightly less highlight clipping."),
        "ph_hi_less" => pick(lang, "Пересветов стало меньше.", "Less highlight clipping."),
        "ph_hi_more_slight" => pick(lang, "Пересветов стало чуть больше.", "Slightly more highlight clipping."),
        "ph_hi_more" => pick(lang, "Пересветов стало больше.", "More highlight clipping."),
        "ph_none" => pick(
            lang,
            "Заметных различий по метрикам почти нет.",
            "Almost no noticeable metric differences.",
        ),

        "settings" => pick(lang, "Настройки", "Settings"),
        "back_btn" => pick(lang, "Назад", "Back"),
        "settings_btn_tip" => pick(lang, "Открыть настройки", "Open settings"),
        "back_btn_tip" => pick(lang, "Вернуться к кадрам", "Back to photos"),
        "bottom_expand_tip" => pick(lang, "Показать разбор кадров", "Show image comparison"),
        "bottom_collapse_tip" => pick(lang, "Скрыть разбор кадров", "Hide image comparison"),
        "dock_mag" => pick(lang, "Лупа", "Magnifier"),
        "dock_mag_tip" => pick(
            lang,
            "Лупа под курсором (клавиша M). Колесо мыши над кадром меняет увеличение, в окошке лупы задаются увеличение и размер.",
            "Magnifier under the cursor (M key). Mouse wheel over the frame changes zoom; the magnifier window sets zoom and size.",
        ),
        "dock_ev_b" => pick(lang, "EV", "EV"),
        "dock_wb" => pick(lang, "ББ", "WB"),
        "dock_vibr" => pick(lang, "Сочность", "Vibrance"),
        "dock_sat" => pick(lang, "Насыщенность", "Saturation"),
        "dock_con" => pick(lang, "Контраст", "Contrast"),
        "dock_ev_b_tip" => pick(
            lang,
            "Предпросмотр экспозиции кадра B без изменения файла: слайдер в EV, подгонка под яркость A, сброс. Двойной клик по слайдеру сбрасывает значение.",
            "Preview exposure compensation on frame B without touching the file: EV slider, match to A brightness, reset. Double-click resets.",
        ),
        "dock_wb_tip" => pick(
            lang,
            "Предпросмотр баланса белого на кадре B: сдвиг температуры в кельвинах. Подгонка под теплоту A и сброс.",
            "Preview white balance on frame B: temperature shift in kelvin. Match to frame A warmth and reset.",
        ),
        "dock_vibr_tip" => pick(
            lang,
            "Сочность кадра B: усиливает в первую очередь слабо насыщенные цвета, бережно обходясь с уже яркими.",
            "Vibrance preview on frame B: boosts weakly saturated colors first while protecting already vivid ones.",
        ),
        "dock_sat_tip" => pick(
            lang,
            "Насыщенность кадра B: меняет насыщенность сразу всех цветов на одинаковую долю.",
            "Saturation preview on frame B: scales saturation of all colors by the same amount.",
        ),
        "dock_con_tip" => pick(
            lang,
            "Контраст кадра B: усиливает или сглаживает разницу между тенями и светами. Можно подогнать под контраст A.",
            "Contrast preview on frame B: strengthens or softens tonal separation. Can match frame A contrast.",
        ),
        "dock_ev_one_tip" => pick(
            lang,
            "Предпросмотр экспозиции одиночного кадра без изменения файла: слайдер в EV и сброс. Двойной клик по слайдеру сбрасывает значение.",
            "Preview exposure compensation on a single photo without touching the file: EV slider and reset. Double-click the slider to reset.",
        ),
        "dock_wb_one_tip" => pick(
            lang,
            "Предпросмотр баланса белого на одиночном кадре: сдвиг температуры в кельвинах.",
            "Preview white balance on a single photo: temperature shift in kelvin.",
        ),
        "dock_vibr_one_tip" => pick(
            lang,
            "Сочность одиночного кадра: усиливает в первую очередь слабо насыщенные цвета, бережно обходясь с уже яркими.",
            "Vibrance preview on a single photo: boosts weakly saturated colors first while protecting already vivid ones.",
        ),
        "dock_sat_one_tip" => pick(
            lang,
            "Насыщенность одиночного кадра: меняет насыщенность сразу всех цветов на одинаковую долю.",
            "Saturation preview on a single photo: scales saturation of all colors by the same amount.",
        ),
        "dock_con_one_tip" => pick(
            lang,
            "Контраст одиночного кадра: усиливает или сглаживает разницу между тенями и светами.",
            "Contrast preview on a single photo: strengthens or softens tonal separation.",
        ),
        "mag_title" => pick(lang, "Лупа", "Magnifier"),
        "mag_mag_label" => pick(lang, "Увеличение", "Zoom"),
        "mag_size_label" => pick(lang, "Размер лупы", "Lens size"),
        "ev_title" => pick(lang, "Экспозиция B (предпросмотр)", "Frame B EV preview"),
        "wb_title" => pick(lang, "Баланс белого B (предпросмотр)", "Frame B white balance"),
        "vibr_title" => pick(lang, "Сочность B (предпросмотр)", "Frame B vibrance"),
        "sat_title" => pick(lang, "Насыщенность B (предпросмотр)", "Frame B saturation"),
        "con_title" => pick(lang, "Контраст B (предпросмотр)", "Frame B contrast"),
        "ev_title_one" => pick(lang, "Экспозиция (предпросмотр)", "Exposure preview"),
        "wb_title_one" => pick(lang, "Баланс белого (предпросмотр)", "White balance preview"),
        "vibr_title_one" => pick(lang, "Сочность (предпросмотр)", "Vibrance preview"),
        "sat_title_one" => pick(lang, "Насыщенность (предпросмотр)", "Saturation preview"),
        "con_title_one" => pick(lang, "Контраст (предпросмотр)", "Contrast preview"),
        "ev_slider_lbl" => pick(lang, "Экспозиция (EV)", "Exposure (EV)"),
        "wb_slider_lbl" => pick(lang, "Температура (K)", "Temp shift (K)"),
        "vibr_slider_lbl" => pick(lang, "Сочность (%)", "Vibrance (%)"),
        "sat_slider_lbl" => pick(lang, "Насыщенность (%)", "Saturation (%)"),
        "con_slider_lbl" => pick(lang, "Контраст (%)", "Contrast (%)"),
        "ev_hint" => pick(lang, "Экспозиция в ступенях (EV): +1 EV — вдвое светлее, −1 EV — вдвое темнее. Двойной клик по ползунку сбрасывает значение.", "Exposure in stops (EV): +1 EV is twice as bright, −1 EV is half as bright. Double-click the slider to reset."),
        "wb_hint" => pick(lang, "В плюс — теплее (желтее), в минус — холоднее (синее).", "Positive is warmer (yellow), negative is cooler (blue)."),
        "vibr_hint" => pick(lang, "Бледные цвета усиливает сильно, яркие и тона кожи бережёт.", "Boosts pale colors strongly, protects vivid ones and skin tones."),
        "sat_hint" => pick(lang, "Меняет силу всех цветов сразу и одинаково — бледных и ярких.", "Scales all colors equally, both pale and already vivid ones."),
        "con_hint" => pick(lang, "Разница между тенями и светами: плотность и глубина кадра.", "Separation between shadows and highlights: tonal depth."),
        "ev_match_a" => pick(lang, "Подогнать под A", "Match A"),
        "ev_reset" => pick(lang, "Сброс", "Reset"),
        "badge_vib" => pick(lang, "Соч.", "Vib"),
        "badge_sat" => pick(lang, "Нас.", "Sat"),
        "badge_con" => pick(lang, "Конт.", "Con"),
        "open_btn" => pick(lang, "Открыть (Ctrl+O)", "Open (Ctrl+O)"),
        "open_tip" => pick(
            lang,
            "Открыть кадр или выбрать сразу 2: первый в A, второй в B. Можно перетаскивать файлы в окно.",
            "Open one image or select two at once: first goes into A, second into B. You can also drag files into the window.",
        ),
        "add_b_btn" => pick(lang, "Добавить для сравнения", "Add for comparison"),
        "add_b_tip" => pick(
            lang,
            "Одиночный файл попадёт в B. Можно нажать, пока первый кадр ещё грузится",
            "Opens one image directly into slot B. Works while the first image is still loading.",
        ),
        "export_btn" => pick(lang, "Экспорт", "Export"),
        "export_tip" => pick(
            lang,
            "Сохранить кадр в исходном разрешении с текущими правками и выравниванием: PNG (сохраняет прозрачность, 8/16 бит), JPEG или TIFF (LZW без потерь, с альфой) — формат выбирается расширением файла в диалоге сохранения. Встраивается профиль sRGB.",
            "Save at original resolution with current adjustments and straightening: PNG (keeps transparency, 8/16-bit), JPEG, or LZW lossless TIFF (keeps alpha) — pick format by file extension in the save dialog. Embeds sRGB profile.",
        ),
        "tiff_btn" => pick(lang, "В TIFF", "To TIFF"),
        "tiff_tip" => pick(
            lang,
            "Конвертировать в TIFF без потерь (LZW-сжатие, сохранение альфы и битности): RAW, 16-битные TIFF/PNG и 10/12-битные HEIC дают 16-битный TIFF. Если открыты RAW, HEIC, PNG или TIFF — конвертирует их рядом с оригиналами без перезаписи, иначе предлагает выбрать файлы.",
            "Convert to lossless TIFF (LZW compression, preserving alpha and bit depth): RAW, 16-bit TIFF/PNG and 10/12-bit HEIC yield 16-bit TIFF. If RAW, HEIC, PNG or TIFF files are open, converts them next to originals without overwriting; otherwise lets you pick files.",
        ),
        "compare" => pick(lang, "Сравнение", "Compare"),
        "view_side" => pick(lang, "Рядом", "Side by side"),
        "view_side_tip" => pick(lang, "Два кадра рядом друг с другом", "Two frames side by side"),
        "view_wipe" => pick(lang, "Шторка", "Wipe"),
        "view_wipe_tip" => pick(
            lang,
            "Наложить кадры друг на друга и раздвигать перетаскиваемой шторкой",
            "Overlay both images and drag the divider (wheel zoom is disabled here)",
        ),
        "view_diff" => pick(lang, "Разница", "Difference"),
        "view_diff_tip" => pick(
            lang,
            "Показать, где именно пиксели одного кадра отличаются от другого (подробности справа)",
            "Show pixel-by-pixel difference between images A and B (explained in the right panel)",
        ),
        "swap_tip" => pick(
            lang,
            "Поменять кадры A и B местами (клавиша F)",
            "Swap images A and B (F key)",
        ),
        "close_b_tip" => pick(
            lang,
            "Убрать кадр B и закрыть сравнение",
            "Remove image B and exit comparison",
        ),
        "sync_zoom" => pick(lang, "Синхронный зум", "Sync zoom"),
        "sync_zoom_tip" => pick(
            lang,
            "Масштаб и сдвиг одинаковые сразу для обоих кадров",
            "Link zoom and pan so both images move together",
        ),
        "panel_title" => pick(lang, "Разбор", "Shot review"),
        "clip_section" => pick(
            lang,
            "Подсветка потерянных деталей на кадре",
            "Exposure clipping overlays",
        ),
        "clip_hi_tip" => pick(
            lang,
            "Выжженные пересветы (все каналы ≥250 из 255) подсвечиваются красным поверх фото.\nЗажатие K показывает их, пока клавиша нажата (или скрывает, если галочка уже стоит).",
            "Clipped highlights (all channels ≥250 of 255) are highlighted red over the photo.\nHolding K shows them while held (or hides them if the checkbox is already on).",
        ),
        "clip_sh_tip" => pick(
            lang,
            "Проваленные тени (все каналы ≤5 из 255) подсвечиваются синим поверх фото.\nЗажатие L показывает их, пока клавиша нажата (или скрывает, если галочка уже стоит).",
            "Crushed shadows (all channels ≤5 of 255) are highlighted blue over the photo.\nHolding L shows them while held (or hides them if the checkbox is already on).",
        ),
        "clip_hold_hint" => pick(
            lang,
            "Зажатие: K — пересветы, L — тени · J — переключить обе",
            "Hold: K — highlights, L — shadows · J — toggle both overlays",
        ),
        "probe_cb" => pick(lang, "Пипетка цвета под курсором", "Color picker under cursor"),
        "probe_tip" => pick(
            lang,
            "Показывает цвет точки под курсором (RGB, HEX и яркость). Если открыт второй кадр — сравнивает ту же точку в A и B. Клавиша C копирует HEX в буфер.",
            "Shows RGB, HEX and brightness of the pixel under cursor. With a second frame open, compares the same point in A and B. C copies HEX to clipboard.",
        ),
        "compare_panel_hint" => pick(
            lang,
            "Подробный разбор каждого кадра и сравнение изменений — в панели снизу",
            "Detailed per-image metrics and the A/B delta summary are in the bottom panel",
        ),
        "grid_metric" => pick(lang, "Метрика", "Metric"),
        "grid_note" => pick(
            lang,
            "Столбец «B−A» — насколько кадр B изменился относительно A. Баланс белого здесь — отношение красного канала к синему на нейтральных участках (1.00 — нейтрально).",
            "Column B−A is the change from A to B. White balance is the red-to-blue channel ratio on neutral areas (1.00 = neutral).",
        ),
        "diff_how_title" => pick(lang, "Как работает «Разница»", "How Difference view works"),
        "diff_how_body" => {
            if cfg!(feature = "pro") {
                pick(
                    lang,
                    "Показывает, какие именно пиксели поменялись между кадром A и кадром B. Берётся разница |B − A| по каждому каналу в полном разрешении кадров: где кадры совпадают — чистый чёрный, где изменилась яркость или цвет — светлое или цветное пятно (чем сильнее правка, тем ярче). Колесом мыши приближай карту до отдельных пикселей, двойной клик вписывает карту в окно.",
                    "Shows exactly which pixels changed between A and B. Per-channel |B − A| difference is computed at full frame resolution: matching pixels are pure black, tone or color changes appear as bright or colored spots (stronger change = brighter). Use the mouse wheel to zoom in to individual pixels; double-click fits the map to the window.",
                )
            } else {
                pick(
                    lang,
                    "Показывает, какие именно пиксели поменялись между кадром A и кадром B. Берётся разница по каждому каналу |B − A|: где кадры совпадают — чистый чёрный, где изменилась яркость или цвет — светлое или цветное пятно (чем сильнее правка, тем оно ярче). Перед сравнением оба кадра уменьшаются до ~1024 пикселей. Колесом мыши можно приблизить карту и рассмотреть мелкие участки (двойной клик вписывает карту в окно).",
                    "Shows exactly which pixels changed between images A and B. We take the per-channel difference |B − A|: matching pixels turn pure black, and any tone or color change turns into a bright or colored spot (stronger change = brighter). Both images are scaled to ~1024 px first. Use the mouse wheel to zoom in on fine details and double-click to fit the map to the window.",
                )
            }
        }
        "diff_gain_label" => pick(lang, "Усиление яркости разницы", "Difference gain"),
        "diff_gain_tip" => pick(
            lang,
            "Усиливает яркость пятен разницы, чтобы мелкие правки тона, цвета и ретушь были лучше видны.",
            "Amplify the brightness of difference spots so subtle tone, color and retouching changes are easier to see.",
        ),
        "diff_note" => pick(
            lang,
            "Как этим пользоваться: открой в A исходник, а в B отредактированную версию того же кадра и подними усиление (1×–16×) — пятна покажут места ретуши, цветокоррекции и потери текстур. Если это два разных снимка, светлой будет почти вся сцена — это нормально. Карта разницы показывает «где изменилось», а «лучше или хуже» оценивай глазами в режимах «Рядом» и «Шторка».",
            "How to use it: put the original in A and its edited version in B, then raise the gain (1×–16×) — bright spots reveal retouching, color tweaks, and texture loss. If A and B are two different shots, the whole scene lights up — that is expected. Difference shows WHERE pixels changed; judge whether it looks better with your eyes in Side by side or Wipe.",
        ),
        "help_compare" => pick(
            lang,
            "F — поменять A и B местами, M — лупа.\nКолесо мыши — масштаб, перетаскивание — сдвиг кадра.\nДвойной клик — вписать кадр в окно.\nПеретаскивание 2 файлов в окно — сразу в A и B.\n1 файл с зажатым Shift — сразу в слот B.\n← / → — листать кадры в папке (с Shift — в B).\nF11 — полный экран, Esc — выйти из него.",
            "F — swap A and B, M — magnifier.\nMouse wheel — zoom, drag — pan.\nDouble-click — fit frame to window.\nDrop 2 files into the window to load A and B.\nDrop 1 file with Shift held to load slot B.\n← / → — browse folder (with Shift into B).\nF11 — fullscreen, Esc — exit fullscreen.",
        ),
        "hist_caption" => pick(
            lang,
            "Гистограмма: слева тени, справа свет. Треугольники — потеря деталей в тенях или пересветах",
            "Histogram: shadows left, highlights right. Triangles mark shadow or highlight detail loss",
        ),
        "stat_median_line" => pick(
            lang,
            "Медианная яркость: {med} · средняя яркость: {mean}",
            "Median brightness: {med} · mean brightness: {mean}",
        ),
        "stat_contrast_line" => pick(
            lang,
            "Контраст: {contrast} · насыщенность цвета: {sat}%",
            "Contrast: {contrast} · color saturation: {sat}%",
        ),
        "space_hint" => pick(
            lang,
            "Зажми Space, чтобы посмотреть кадр B вместо A.",
            "Hold Space to preview frame B instead of A.",
        ),
        "space_note" => pick(
            lang,
            "F меняет A и B местами, «Сравнение» открывает оба кадра.",
            "F swaps A and B, Compare shows both frames.",
        ),
        "empty_right" => pick(
            lang,
            "Загрузи кадр или перетащи его прямо в окно.",
            "Open an image or drop a file straight into the window.",
        ),
        "bottom_tab" => pick(lang, "Разбор кадров", "Image comparison"),
        "right_collapse_tip" => pick(lang, "Свернуть панель разбора", "Collapse the review panel"),
        "right_expand_tip" => pick(lang, "Развернуть панель разбора", "Expand the review panel"),
        "chip_side_hint" => pick(
            lang,
            "F — A/B местами · колесо — масштаб · двойной клик — вписать в окно",
            "F — swap A/B · wheel — zoom · double-click — fit to window",
        ),
        "chip_wipe_hint" => pick(
            lang,
            "Тяни разделитель, чтобы сравнить кадры · масштаб колесом в этом режиме не меняется",
            "Drag the divider to compare · wheel zoom is disabled in this mode",
        ),
        "chip_diff_fmt" => pick(
            lang,
            "Разница B − A · усиление {g}×",
            "Difference B − A · gain {g}×",
        ),
        "chip_diff_bottom" => pick(
            lang,
            "Светлые пятна — отличия · колесо — масштаб · двойной клик — вписать в окно · усиление справа",
            "Bright spots — differences · wheel zoom · double-click to fit · gain on the right",
        ),
        "peek_b_fmt" => pick(
            lang,
            "B · {name} (отпусти Space для A)",
            "B · {name} (release Space for A)",
        ),
        "empty_center" => pick(
            lang,
            "Нажми «Открыть», дважды кликни в пустом окне или перетащи 1–2 файла\nJPG · PNG · WEBP · TIFF · BMP · GIF · HEIC · HDR · EXR · RAW (CR2 · CR3 · NEF · ARW · DNG и др.)",
            "Click Open, double-click anywhere here, or drop 1–2 images into the window\nJPG · PNG · WEBP · TIFF · BMP · GIF · HEIC · HDR · EXR · RAW (CR2 · CR3 · NEF · ARW · DNG and more)",
        ),
        "empty_tip_label" => pick(lang, "СОВЕТ", "TIP"),
        "empty_tip_next" => pick(
            lang,
            "Нажми, чтобы показать другой совет",
            "Click for another tip",
        ),
        "drop_overlay" => pick(
            lang,
            "Отпусти: 1 файл — в A (с Shift в B), 2 файла — сразу в A и B",
            "Drop: 1 file to A (Shift to B), 2 files straight to A and B",
        ),

        "st_initial" => pick(
            lang,
            "Открой кадр или перетащи 2 файла для сравнения",
            "Open an image or drop 2 files to compare",
        ),
        "st_load_one" => pick(lang, "Гружу кадр…", "Loading image…"),
        "st_load_b" => pick(lang, "Гружу кадр в слот B…", "Loading into B…"),
        "st_load_two" => pick(
            lang,
            "Гружу два кадра параллельно в A и B…",
            "Loading both images into A and B…",
        ),
        "st_bad_drop" => pick(
            lang,
            "Перетащи изображение (JPG, PNG, WEBP, TIFF, BMP, GIF, HEIC, HDR, EXR и др.) или RAW (CR2, CR3, NEF, ARW, DNG и др.)",
            "Drop an image (JPG, PNG, WEBP, TIFF, BMP, GIF, HEIC, HDR, EXR, etc.) or RAW (CR2, CR3, NEF, ARW, DNG, etc.)",
        ),
        "st_loaded" => pick(lang, "Загружен {name} ({w}×{h})", "Loaded {name} ({w}×{h})"),
        "st_loaded_partial" => pick(
            lang,
            "Загружен {name} ({w}×{h}) — RAW прочитан частично, часть данных повреждена",
            "Loaded {name} ({w}×{h}) — RAW partially read, some data is damaged",
        ),
        "st_color_copied" => pick(
            lang,
            "Цвет {hex} скопирован в буфер обмена",
            "Color {hex} copied to clipboard",
        ),
        "st_exporting" => pick(lang, "Сохраняю кадр…", "Saving frame…"),
        "st_converting_tiff" => pick(lang, "Конвертирую в TIFF…", "Converting to TIFF…"),
        "st_exported" => pick(
            lang,
            "Сохранено ({bits}-бит {fmt}): {name}",
            "Saved ({bits}-bit {fmt}): {name}",
        ),
        "st_export_err" => pick(
            lang,
            "Экспорт не удался: {err}",
            "Export failed: {err}",
        ),
        "st_tiff_ok" => pick(
            lang,
            "TIFF сохранено: 16-бит — {ok16}, 8-бит — {ok8}",
            "TIFF saved — 16-bit: {ok16}, 8-bit: {ok8}",
        ),
        "st_tiff_partial" => pick(
            lang,
            "TIFF: 16-бит — {ok16}, 8-бит — {ok8}, ошибок — {failed}",
            "TIFF — 16-bit: {ok16}, 8-bit: {ok8}, failed: {failed}",
        ),
        "st_tiff_failed" => pick(
            lang,
            "Не удалось конвертировать в TIFF: {err}",
            "Could not convert to TIFF: {err}",
        ),
        "chip_edit_preview" => pick(lang, "Копия с правками", "Edited copy"),
        "st_decode_failed" => pick(
            lang,
            "Не удалось открыть {name}: {err}",
            "Could not open {name}: {err}",
        ),
        "st_decode_panic" => pick(
            lang,
            "Ошибка декодера при открытии {name} (подробности в логе). Программа продолжает работу.",
            "Decoder error opening {name} (details in log). App keeps running.",
        ),
        "st_thread_err" => pick(
            lang,
            "Не удалось запустить поток загрузки: {err}",
            "Could not start loader thread: {err}",
        ),
        "st_ctx_menu_label" => {
            if cfg!(feature = "pro") {
                pick(lang, "Открыть с помощью secondlook pro", "Open with secondlook pro")
            } else {
                pick(lang, "Открыть с помощью secondlook", "Open with secondlook")
            }
        }

        "load_word" => pick(lang, "декодирую", "decoding"),
        "splash_tagline" => pick(lang, "секундочку, открываю", "just a moment, opening"),
        "splash_skip" => pick(
            lang,
            "Клик или любая клавиша — пропустить",
            "Click or press any key to skip",
        ),
        "op_raw" => pick(lang, "Декодирую RAW", "Decoding RAW"),
        "op_image" => pick(lang, "Открываю кадр", "Opening image"),
        "op_images" => pick(lang, "Открываю кадры", "Opening images"),
        "op_fast_close_tip" => pick(
            lang,
            "Скрыть карточку (Esc) — загрузка продолжится в фоне",
            "Dismiss card (Esc) — loading continues in background",
        ),

        "dlg_all" => pick(lang, "Все поддерживаемые", "All supported"),
        "dlg_raw" => pick(lang, "RAW камер", "Camera RAW"),
        "dlg_std" => pick(lang, "Обычные изображения", "Standard images"),
        "dlg_any" => pick(lang, "Все файлы", "All files"),

        "set_title" => pick(lang, "Настройки", "Settings"),
        "set_lang" => pick(lang, "Язык интерфейса", "Interface language"),
        "set_mode" => pick(lang, "Режим работы", "Mode"),
        "mode_beautiful" => pick(lang, "Плавные анимации", "Enhanced animations"),
        "mode_perf" => pick(lang, "Нет анимаций", "No animations"),
        "pop_grp_flight" => pick(lang, "Вылет окошек", "Popover flight"),
        "pop_overshoot_lbl" => pick(lang, "Упругий перелёт окошек", "Popover overshoot"),
        "pop_overshoot_tip" => pick(
            lang,
            "Упругий перелёт и добор окошек и их содержимого при появлении из верхней панели. Выключи, чтобы панельки открывались и закрывались плавно, без перелёта.",
            "Overshoot and spring settle of popover cards and their content when flying out of the top dock. Turn off so popovers open and close smoothly with no overshoot at all.",
        ),
        "pop_ts_spring_lbl" => pick(lang, "Пружина размера текста", "Text scale spring"),
        "pop_ts_spring_tip" => pick(
            lang,
            "Упругий перелёт размера шрифта при появлении окошка. Выключи, чтобы размер текста менялся плавно и без колебаний, даже если перелёт остальных элементов включён.",
            "Spring overshoot of font size during popover flight. Turn off so text scale changes smoothly and monotonically, ignoring spring bounce even when the rest of the overshoot stays on.",
        ),
        "mode_beautiful_desc" => pick(
            lang,
            "Заставка при запуске, кольцевая шкала прогресса и плавное проявление кадра из размытия.",
            "Startup splash, progress-ring card, and a smooth blur-to-sharp reveal of the frame.",
        ),
        "mode_perf_desc" => pick(
            lang,
            "Без заставки и переходов через размытие. Простое окошко загрузки с названием операции и полоской прогресса — исчезает сразу по готовности, а Esc или крестик скрывают его мгновенно.",
            "No splash or blur transitions. A simple loading card with the current operation and a thin progress bar — disappears immediately when done, and Esc or the close button hides it instantly.",
        ),
        "set_ctx_title" => pick(
            lang,
            "Контекстное меню Проводника",
            "Explorer context menu",
        ),
        "ctx_add_btn" => pick(
            lang,
            "Добавить в контекстное меню",
            "Add to context menu",
        ),
        "ctx_remove_btn" => pick(
            lang,
            "Убрать из контекстного меню",
            "Remove from context menu",
        ),
        "ctx_tip" => {
            if cfg!(feature = "pro") {
                pick(
                    lang,
                    "Добавляет отдельный пункт «Открыть с помощью secondlook pro» для всех поддерживаемых форматов (JPG, PNG, WEBP, TIFF, BMP, GIF, HEIC и др.), а также RAW-файлов (CR2, CR3, NEF, ARW, DNG и др.), с иконкой Pro. Пункт обычного secondlook не перезаписывается — в меню можно выбрать любой из двух.\nТолько для текущего пользователя (HKCU), права администратора не нужны.\nВ Windows 11 пункты находятся в «Показать дополнительные параметры» (или Shift+F10).\nЕсли переместить exe-файл — нажми ещё раз, чтобы обновить путь.",
                    "Adds a separate \"Open with secondlook pro\" item for all supported image formats (JPG, PNG, WEBP, TIFF, BMP, GIF, HEIC, etc.) and RAW files (CR2, CR3, NEF, ARW, DNG, etc.), with the Pro icon. The regular secondlook item is not overwritten — you can choose either one in the menu.\nPer-user registry only (HKCU), no admin rights required.\nOn Windows 11 items are under \"Show more options\" (or Shift+F10).\nIf you move the exe file, click once more to update the path.",
                )
            } else {
                pick(
                    lang,
                    "Добавляет пункт «Открыть с помощью secondlook» для всех поддерживаемых форматов (JPG, PNG, WEBP, TIFF, BMP, GIF, HEIC и др.), а также RAW-файлов (CR2, CR3, NEF, ARW, DNG и др.), с иконкой secondlook.\nТолько для текущего пользователя (HKCU), права администратора не нужны.\nЕсли выделить 2 файла — откроются в A и B.\nВ Windows 11 пункт находится в «Показать дополнительные параметры» (или Shift+F10).\nЕсли переместить secondlook.exe — нажми ещё раз, чтобы обновить путь.",
                    "Adds an \"Open with secondlook\" item (with icon) for all supported image formats (JPG, PNG, WEBP, TIFF, BMP, GIF, HEIC, etc.) and RAW files (CR2, CR3, NEF, ARW, DNG, etc.).\nPer-user registry only (HKCU), no admin rights required.\nSelecting 2 files opens them into A and B.\nOn Windows 11 find it under \"Show more options\" (or Shift+F10).\nIf you move secondlook.exe, click once more to update the path.",
                )
            }
        }
        "ctx_state_on" => pick(
            lang,
            "Включено: изображения и RAW.",
            "Currently enabled for images and RAW.",
        ),
        "ctx_state_off" => pick(
            lang,
            "В меню не добавлено.",
            "Currently not added to the context menu.",
        ),
        "ctx_note_added" => pick(
            lang,
            "Пункт добавлен в контекстное меню изображений и RAW.",
            "Added to context menu for images and RAW.",
        ),
        "ctx_note_removed" => pick(lang, "Пункт убран из контекстного меню.", "Removed from context menu."),
        "ctx_note_err" => pick(lang, "Ошибка: {err}", "Failed: {err}"),
        "set_tools" => pick(
            lang,
            "Обслуживание и конфигурация",
            "Maintenance and configuration",
        ),
        "open_logs_btn" => pick(lang, "Открыть папку логов", "Open logs folder"),
        "open_logs_tip" => pick(
            lang,
            "Логи хранятся в {path}\nФайл secondlook.log пишется постоянно, при переполнении (~3 МБ) старый переименовывается в secondlook.prev.log. Если программа упадёт или закроется — пришли мне secondlook.log.",
            "Logs are stored in {path}\nsecondlook.log is written continuously and rotated to secondlook.prev.log above ~3 MB. If the app crashes or closes unexpectedly, share secondlook.log.",
        ),
        "reset_btn" => pick(lang, "Сбросить настройки", "Reset settings"),
        "reset_tip" => {
            if cfg!(feature = "pro") {
                pick(
                    lang,
                    "Возвращает параметры к стандартным с сохранением текущего языка интерфейса (акцент, пипетка и синхронный зум включены, правки как кадр B включены, стекло и анимации отсутствуют). Записывает настройки в файл конфигурации. Пункт контекстного меню остаётся в текущем состоянии.",
                    "Restores default parameters while keeping the current interface language (accent, color probe and sync zoom on, edits-as-frame-B on, no glass or animations). Saves settings to the config file. The context menu item stays as currently configured.",
                )
            } else {
                pick(
                    lang,
                    "Возвращает параметры к стандартным с сохранением текущего языка интерфейса (плавные анимации, пипетка и синхронный зум включены) и записывает их в файл конфигурации. Пункт контекстного меню остаётся в текущем состоянии.",
                    "Restores default settings while keeping the current interface language (enhanced animations, color picker and sync zoom on) and saves them to the config file. The context menu item stays as currently configured.",
                )
            }
        }
        "reset_done" => pick(
            lang,
            "Настройки сброшены к стандартным.",
            "Settings reset to defaults.",
        ),
        "del_cfg_btn" => pick(
            lang,
            "Удалить все файлы конфигурации",
            "Delete all configuration files",
        ),
        "del_cfg_tip" => pick(
            lang,
            "Удаляет все файлы в папке конфигурации {path}. Сбрасывает текущие настройки в памяти на стандартные, но НЕ записывает новый файл, пока ты снова не изменишь какую-то настройку. Логи хранятся в другой папке и не затрагиваются.",
            "Deletes every file in the config folder {path}. Resets current in-memory settings to defaults without writing a new file until you change a setting again. Logs are stored in a different folder and are not touched.",
        ),
        "del_cfg_confirm" => pick(
            lang,
            "Точно удалить все файлы конфигурации? Нажми эту кнопку ещё раз в течение 4 секунд.",
            "Really delete all configuration files? Click this button again within 4 seconds.",
        ),
        "del_cfg_done" => pick(
            lang,
            "Удалено файлов конфигурации: {n}. Текущие настройки сброшены и не пересохранятся, пока ты что-то не поменяешь.",
            "Deleted {n} configuration files. Current settings were reset and will not be re-saved until you change a setting.",
        ),
        "del_cfg_err" => pick(
            lang,
            "Не удалось удалить файлы конфигурации: {err}",
            "Could not delete configuration files: {err}",
        ),
        "config_path_hint" => pick(
            lang,
            "Файл конфигурации: {path}",
            "Config file: {path}",
        ),

        "edit_pair_cb" => pick(lang, "Правки как кадр B", "Edits as frame B"),
        "edit_pair_tip" => pick(lang, "При включении изменение ползунков на одном кадре (или при выключенном сравнении) добавляет справа изменённую копию как полноценный кадр B для сравнения: с метриками A/B, карточками внизу и режимами сравнения. При выключении правки применяются прямо к одному кадру без добавления второго.", "When enabled, moving adjustment sliders on a single frame (or with comparison off) adds the edited copy on the right as a full comparison frame B: with A/B metrics, bottom cards and compare views. When off, adjustments apply directly to the single frame without adding a second one."),
        "edited_suffix" => pick(lang, "правки", "edited"),
        "pixel_zoom_cb" => pick(lang, "Без сглаживания при зуме", "Pixelated zoom (no smoothing)"),
        "loupe_pixel_cb" => pick(lang, "Без сглаживания", "No smoothing"),
        "pixel_zoom_tip" => pick(
            lang,
            "При приближении колесом мыши сверх масштаба «вписать в окно» отключает сглаживание: видны чёткие квадратики пикселей вместо размытия. В масштабе вписывания кадр остаётся сглаженным. Работает и в режиме «Разница».",
            "When zooming in with the mouse wheel beyond fit-to-window scale, turns off smoothing so individual pixels stay crisp instead of blurry. At fit scale the image stays smoothed. Also works in Difference view.",
        ),

        "glass_section" => pick(lang, "Стекло (Liquid Glass)", "Liquid Glass"),
        "glass_enable_cb" => pick(lang, "Стекло и подсветка краёв", "Glass and rim lighting"),
        "glass_cb_tip" => pick(
            lang,
            "Включает эффект Liquid Glass (преломление фона, дисперсия и подсветка кромок) на панелях, кнопках, переключателях, ползунках и подписных карточках. Выключенный режим оставляет классический плоский вид.",
            "Enables the Liquid Glass effect (backdrop refraction, dispersion and rim lighting) on panels, buttons, toggles, sliders and info chips. Turning it off uses the classic flat look.",
        ),
        "glass_reset_btn" => pick(lang, "Сбросить параметры стекла", "Reset glass parameters"),
        "glass_reset_tip" => pick(
            lang,
            "Возвращает все параметры стекла к стандартным значениям (само стекло при этом остаётся включённым).",
            "Restores all glass parameters to defaults (keeps glass enabled).",
        ),
        "glass_grp_shape" => pick(lang, "Форма и ободок", "Shape and rim"),
        "glass_grp_optics" => pick(lang, "Преломление и аберрации", "Refraction and dispersion"),
        "glass_grp_blur" => pick(lang, "Размытие фона под стеклом", "Backdrop blur"),
        "glass_grp_tint" => pick(lang, "Цвет под стеклом", "Color under glass"),
        "glass_grp_light" => pick(lang, "Подсветка кромок и блики", "Rim lighting and highlights"),
        "glass_grp_shadow" => pick(lang, "Тень под стеклом", "Drop shadow"),
        "glass_grp_seg" => pick(lang, "Движение капсулы", "Selector motion"),
        "g_seg_spring" => pick(lang, "Упругость капсулы", "Selector spring stiffness"),
        "g_seg_spring_tip" => pick(
            lang,
            "Насколько быстро и резко капсула переключателя переходит к выбранному сегменту.",
            "How fast and snappy the selector capsule travels to the chosen segment.",
        ),
        "g_seg_damping" => pick(lang, "Затухание колебаний", "Spring damping"),
        "g_seg_damping_tip" => pick(
            lang,
            "Меньше значение — больше перелёта и колебаний капсулы при остановке. Больше — движение без перелёта.",
            "Lower values add overshoot and jiggle when the capsule lands. Higher values settle without overshooting.",
        ),
        "g_seg_stretch" => pick(lang, "Вытягивание капли", "Capsule stretch"),
        "g_seg_stretch_tip" => pick(
            lang,
            "Насколько сильно капсула растягивается по ходу движения и тянет хвост за собой.",
            "How strongly the capsule stretches with velocity and pulls a trailing tail.",
        ),
        "accent_section" => pick(lang, "Акцентный цвет", "Accent color"),
        "accent_custom_lbl" => pick(lang, "Свой цвет", "Custom color"),
        "accent_pick_tip" => pick(
            lang,
            "Выбрать любой свой акцентный цвет. Цвет сразу применяется к кнопкам, слайдерам, переключателям, подсветке и индикаторам.",
            "Pick any custom accent color. Applies immediately to buttons, sliders, toggles, highlights and indicators.",
        ),
        "accent_presets_tip" => pick(
            lang,
            "Готовые акцентные цвета — нажми, чтобы применить сразу ко всему интерфейсу.",
            "Accent presets — click to apply immediately across the interface.",
        ),
        "accent_reset_btn" => pick(lang, "Сброс акцента", "Reset accent"),
        "accent_reset_tip" => pick(
            lang,
            "Вернуть лавандовый акцент по умолчанию.",
            "Restore the default lavender accent.",
        ),
        "dd_language" => pick(lang, "Язык", "Language"),
        "dd_mode" => {
            if cfg!(feature = "pro") {
                pick(lang, "Внешность", "Appearance")
            } else {
                pick(lang, "Режим", "Mode")
            }
        }
        "dd_glass" => {
            if cfg!(feature = "pro") {
                pick(lang, "Акцент", "Accent")
            } else {
                pick(lang, "Стекло и акцент", "Glass & accent")
            }
        }
        "dd_explorer" => pick(lang, "Проводник", "Explorer menu"),
        "dd_tools" => pick(lang, "Обслуживание", "Maintenance"),
        "dd_close_tip" => pick(lang, "Закрыть настройки", "Close settings"),
        "glass_off_hint" => pick(
            lang,
            "Стекло сейчас выключено. Включите его, чтобы настроить преломление, кромки, блики и тень — они работают на селекторе, кнопках, бегунках и панелях.",
            "Glass is currently off. Enable it to fine-tune refraction, rims, highlights and shadows — they apply to the selector, buttons, thumbs and panels.",
        ),

        "g_radius" => pick(lang, "Радиус скругления углов", "Corner radius"),
        "g_radius_tip" => pick(
            lang,
            "Радиус скругления стеклянных панелей и чипов в пикселях.",
            "Corner rounding of glass panels and chips, in pixels.",
        ),
        "g_bevel" => pick(lang, "Ширина линзового ободка", "Lens bevel width"),
        "g_bevel_tip" => pick(
            lang,
            "Ширина зоны у края стекла (в пикселях), где фон преломляется и изгибается. Больше — шире изогнутая кромка и меньше плоский центр.",
            "Width in pixels of the edge zone where backdrop refraction happens. Larger means a wider curved rim and a smaller flat center.",
        ),
        "g_rim_width" => pick(lang, "Толщина обводки кромки", "Outline width"),
        "g_rim_width_tip" => pick(
            lang,
            "Толщина тонкой светлой линии вдоль границы стекла.",
            "Thickness of the thin light outline along the glass border.",
        ),
        "g_refraction" => pick(lang, "Сила преломления фона", "Refraction strength"),
        "g_refraction_tip" => pick(
            lang,
            "На сколько пикселей сдвигается фон при преломлении в ободке стекла. 0 — без изгиба фона.",
            "How many pixels the backdrop shifts inside the rim lens. 0 disables bending.",
        ),
        "g_dispersion" => pick(lang, "Хроматическая аберрация у краёв", "Edge chromatic dispersion"),
        "g_dispersion_tip" => pick(
            lang,
            "Разброс сдвига красного и синего каналов относительно зелёного на кромке стекла. Больше — заметнее цветная кайма на изгибе фона.",
            "Spread between red and blue sampling shifts relative to green at the rim. Higher gives stronger color fringes.",
        ),
        "g_center_ca" => pick(lang, "Аберрация от центра", "Radial chromatic dispersion"),
        "g_center_ca_tip" => pick(
            lang,
            "Дополнительное разделение цветов по радиусу от центра стекла (в пикселях). Даёт тонкий спектральный отлив по поверхности.",
            "Extra color channel separation away from the glass center, in pixels. Adds a subtle spectral tint across the surface.",
        ),
        "g_blur_radius" => pick(lang, "Радиус размытия фона", "Blur radius"),
        "g_blur_radius_tip" => pick(
            lang,
            "Радиус опроса точек фона вокруг преломлённой точки (в пикселях экрана). Больше — мягче и мутнее фон за стеклом.",
            "Screen-space sampling radius around the refracted point, in pixels. Larger makes the backdrop softer and more frosted.",
        ),
        "g_blur_samples" => pick(lang, "Число точек размытия", "Blur sample count"),
        "g_blur_samples_tip" => pick(
            lang,
            "Сколько точек фона опрашивается при размытии для каждого пикселя стекла. Больше — глаже и без зерна, но выше нагрузка на видеокарту.",
            "Number of samples taken per glass pixel in the blur loop. Higher is smoother with less grain, at a higher GPU cost.",
        ),
        "glass_tint_color" => pick(lang, "Цвет тонировки стекла", "Glass tint color"),
        "glass_tint_tip" => pick(
            lang,
            "Цвет, которым окрашивается само стекло поверх размытого фона.",
            "Base tint color mixed over the blurred backdrop.",
        ),
        "g_tint_alpha" => pick(lang, "Плотность тонировки", "Tint opacity"),
        "g_tint_alpha_tip" => pick(
            lang,
            "Насколько сильно тонировка перекрывает фон: 0 — виден только размытый фон, 1 — только цвет тонировки. Если текст трудно читать — прибавь это значение.",
            "How strongly the tint covers the backdrop: 0 shows only blurred backdrop, 1 shows pure tint. Raise it if labels become hard to read.",
        ),
        "g_saturation" => pick(lang, "Насыщенность фона под стеклом", "Backdrop saturation"),
        "g_saturation_tip" => pick(
            lang,
            "Усиление или приглушение цветов размытого фона под стеклом (1.0 — как на фото).",
            "Boosts or mutes the colors of the blurred backdrop (1.0 = unchanged).",
        ),
        "g_brightness" => pick(lang, "Яркость фона под стеклом", "Backdrop brightness"),
        "g_brightness_tip" => pick(
            lang,
            "Умножает яркость фона под стеклом до наложения тонировки. Меньше 1 — фон темнее и текст читается лучше.",
            "Multiplies backdrop brightness before tinting. Below 1 darkens the backdrop for better text contrast.",
        ),
        "g_rim_alpha" => pick(lang, "Яркость подсветки кромки", "Rim light intensity"),
        "g_rim_alpha_tip" => pick(
            lang,
            "Яркость тонкой светлой обводки по периметру стекла. 0 — вообще без обводки.",
            "Intensity of the thin light outline around the glass. 0 removes the outline completely.",
        ),
        "g_highlight" => pick(lang, "Сила внутреннего блика", "Inner highlight strength"),
        "g_highlight_tip" => pick(
            lang,
            "Яркость мягкого блика внутри стекла вдоль верхнего и боковых краёв.",
            "Strength of the soft highlight band just inside the glass edge.",
        ),
        "g_highlight_offset" => pick(lang, "Отступ блика от края", "Highlight offset from edge"),
        "g_highlight_offset_tip" => pick(
            lang,
            "На каком расстоянии от границы стекла находится пик внутреннего блика (в пикселях).",
            "Distance from the glass border to the peak of the inner highlight, in pixels.",
        ),
        "g_highlight_width" => pick(lang, "Ширина полосы блика", "Highlight band width"),
        "g_highlight_width_tip" => pick(
            lang,
            "Насколько широкой и мягкой получается полоса внутреннего блика (в пикселях).",
            "Width of the inner highlight band, in pixels.",
        ),
        "g_inner_shade" => pick(lang, "Затемнение нижнего края", "Lower inner shading"),
        "g_inner_shade_tip" => pick(
            lang,
            "Мягкое затемнение по внутреннему нижнему краю стекла — даёт выпуклый объём (0 — плоское стекло).",
            "Soft shading along the inner bottom edge for a convex look (0 = flat glass).",
        ),
        "g_sheen" => pick(lang, "Верхний градиент света", "Top sheen gradient"),
        "g_sheen_tip" => pick(
            lang,
            "Слабое общее высветление верхней части стекла плавным градиентом к центру.",
            "Subtle overall brightening of the upper part of the glass, fading toward the center.",
        ),
        "g_light_angle" => pick(lang, "Направление света на бликах", "Highlight light angle"),
        "g_light_angle_tip" => pick(
            lang,
            "Угол, откуда падает свет на блики и обводку (в градусах: -90 — строго сверху, 0 — справа, -120 — слева сверху).",
            "Direction of the highlight light in degrees (-90 is straight from above, 0 from the right, -120 from top-left).",
        ),
        "g_shadow" => pick(lang, "Плотность внешней тени", "Shadow opacity"),
        "g_shadow_tip" => pick(
            lang,
            "Непрозрачность мягкой тени под стеклянной панелью.",
            "Opacity of the soft drop shadow under the glass panel.",
        ),
        "g_shadow_blur" => pick(lang, "Мягкость тени", "Shadow softness"),
        "g_shadow_blur_tip" => pick(
            lang,
            "Насколько мягко и широко растекается тень (в пикселях).",
            "How softly the drop shadow fades out, in pixels.",
        ),
        "g_shadow_offset" => pick(lang, "Смещение тени вниз", "Shadow vertical offset"),
        "g_shadow_offset_tip" => pick(
            lang,
            "Сдвиг тени вниз относительно стекла (в пикселях).",
            "Downward offset of the shadow relative to the glass, in pixels.",
        ),

        "g_vibrance" => pick(lang, "Вибрансия под стеклом", "Backdrop vibrance"),
        "g_vibrance_tip" => pick(
            lang,
            "Усиливает слабо насыщенные цвета фона под стеклом сильнее, чем уже яркие (1.0 — как есть).",
            "Boosts weakly saturated backdrop colors more than vivid ones (1.0 = unchanged).",
        ),
        "g_contrast" => pick(lang, "Контраст под стеклом", "Backdrop contrast"),
        "g_contrast_tip" => pick(
            lang,
            "Контраст фона под стеклом до наложения тонировки (1.0 — без изменения).",
            "Contrast of the backdrop under glass before tint is applied (1.0 = unchanged).",
        ),
        "g_adaptive_cb" => pick(lang, "Адаптивная яркость стекла", "Adaptive glass brightness"),
        "g_adaptive_tip" => pick(lang, "Равномерно затемняет всю поверхность стекла, когда средний фон под ним слишком яркий, чтобы белый текст был читаемым (без пятен). Тёмный фон не меняется.", "Evenly darkens the entire glass surface when average backdrop brightness exceeds the threshold so white text stays readable (no blotches). Dark backgrounds are left unchanged."),
        "g_adaptive_strength" => pick(lang, "Сила адаптации", "Adaptation strength"),
        "g_adaptive_strength_tip" => pick(lang, "Насколько сильно стекло темнеет на ярких участках. 0 — эффект выключен.", "How strongly glass darkens over bright areas. 0 turns the effect off."),
        "g_adaptive_target_luma" => pick(lang, "Порог яркости", "Brightness threshold"),
        "g_adaptive_target_luma_tip" => pick(lang, "Максимальная яркость фона под стеклом: выше этого порога стекло начинает затемняться для читаемости белого текста.", "Maximum backdrop luminance behind glass above which it darkens for white text readability."),
        "sec_widgets" => pick(lang, "Элементы", "Elements"),
        "sec_common" => pick(lang, "Общее стекло", "General glass"),
        "sec_physics" => pick(lang, "Физика", "Physics"),
        "widgets_sw_sec" => pick(lang, "Переключатели", "Switches"),
        "widgets_sl_sec" => pick(lang, "Ползунки", "Sliders"),
        "widgets_pk_sec" => pick(lang, "Окно палитры", "Color picker window"),
        "w_sw_w" => pick(lang, "Ширина бегунка", "Thumb width ratio"),
        "w_sw_w_tip" => pick(lang, "Во сколько раз бегунок переключателя шире своей высоты в покое.", "How many times wider than tall the switch thumb is at rest."),
        "w_sw_lens" => pick(lang, "Размер линзы", "Switch lens size"),
        "w_sw_lens_tip" => pick(lang, "Насколько стеклянная линза бегунка переключателя расширяется и выступает за дорожку при нажатии.", "How strongly the glass lens of a switch expands past its track when pressed."),
        "w_sl_w" => pick(lang, "Ширина бегунка", "Slider thumb width"),
        "w_sl_w_tip" => pick(lang, "Ширина бегунка ползунка в покое, в пикселях.", "Width of a slider thumb at rest, in pixels."),
        "w_sl_h" => pick(lang, "Высота бегунка", "Slider thumb height"),
        "w_sl_h_tip" => pick(lang, "Высота бегунка ползунка в покое, в пикселях.", "Height of a slider thumb at rest, in pixels."),
        "w_sl_scale" => pick(lang, "Рост при нажатии", "Slider thumb grow"),
        "w_sl_scale_tip" => pick(lang, "Во сколько раз стеклянный бегунок ползунка увеличивается при нажатии и перетаскивании.", "How many times a slider thumb scales up when pressed and dragged."),
        "w_sl_track" => pick(lang, "Толщина дорожки", "Track thickness"),
        "w_sl_track_tip" => pick(lang, "Толщина дорожки ползунка в пикселях.", "Thickness of the slider track in pixels."),
        "w_pk_glass" => pick(lang, "Стекло окна палитры", "Picker glass window"),
        "w_pk_glass_tip" => pick(lang, "Рисовать ли раскрытое окно палитры стеклянной панелью.", "Draw the expanded color picker window as a glass panel."),
        "w_pk_alpha" => pick(lang, "Яркость фона палитры", "Window glass brightness"),
        "w_pk_alpha_tip" => pick(lang, "Яркость стеклянного фона окна палитры: меньше — темнее и контрастнее, больше — светлее.", "Brightness of the glass background in the color picker window: lower is darker and more legible, higher is lighter."),
        "w_pk_lens" => pick(lang, "Капля на палитре", "Picker cursor size"),
        "w_pk_lens_tip" => pick(lang, "Размер указателя-капли на квадрате цвета в палитре.", "Size of the cursor pip on the saturation/value square."),
        "w_seg_pop" => pick(lang, "Увеличение капсулы", "Selector pop size"),
        "w_seg_pop_tip" => pick(lang, "Насколько капсула переключателя увеличивается относительно своего размера при нажатии (1.0 — без увеличения).", "How much the selector pill inflates beyond its track when pressed."),
        "w_btn_drag" => pick(lang, "Тянуть стеклянные кнопки", "Draggable glass buttons"),
        "w_btn_drag_tip" => pick(
            lang,
            "Стеклянные кнопки можно тянуть мышкой: они растягиваются, сопротивляются и упруго возвращаются назад. Отпускание после перетаскивания клик не вызывает.",
            "Glass buttons can be dragged with the mouse: they stretch, resist and spring back. Releasing after a drag does not trigger the click.",
        ),
        "p_resist" => pick(lang, "Сопротивление тяге", "Pull resistance"),
        "p_resist_tip" => pick(lang, "Резиновое сопротивление при оттягивании кнопки от её места: больше — труднее утащить далеко.", "Rubber-band resistance when pulling a button away from home: higher is harder to pull far."),
        "p_stretch" => pick(lang, "Растяжение капли", "Stretch factor"),
        "p_stretch_tip" => pick(lang, "Насколько сильно кнопка вытягивается вдоль перетаскивания и сжимается поперёк.", "How strongly a button stretches along the drag direction and narrows across it."),
        "p_spring" => pick(lang, "Жёсткость возврата", "Return stiffness"),
        "p_spring_tip" => pick(lang, "Скорость и жёсткость пружины, возвращающей оттянутую кнопку на место.", "Stiffness of the spring that pulls a stretched button back home."),
        "p_damping" => pick(lang, "Затухание колебаний", "Damping"),
        "p_damping_tip" => pick(lang, "Гашение колебаний при возврате: меньше 1 — кнопка перелетает место и колеблется, около 1 — возвращается мягко без перелёта.", "Oscillation damping on return: below 1 bounces past home, near 1 settles smoothly without overshoot."),
        "p_follow" => pick(lang, "Скорость за мышью", "Follow speed"),
        "p_follow_tip" => pick(lang, "Насколько быстро капсула переключателя и кнопки догоняют курсор мыши при перетаскивании.", "How fast a dragged selector pill or button follows the cursor."),
        "demo_toggle_lbl" => pick(lang, "Тестовый переключатель", "Test switch"),
        "demo_slider_lbl" => pick(lang, "Тестовый ползунок", "Test slider"),
        "demo_btns_hint" => pick(lang, "Потяните любую стеклянную кнопку мышкой в сторону — она оттянется и вернётся.", "Drag any glass button sideways — it stretches and springs back."),
        "demo_btn_a" => pick(lang, "Тяни меня", "Pull me"),
        "demo_btn_b" => pick(lang, "Капля", "Drop"),
        "demo_picker_lbl" => pick(lang, "Тест палитры", "Palette test"),
        "glass_perf_hint" => pick(lang, "В режиме «Нет анимаций» стекло и его анимации отключены.", "In No animations mode glass and its animations are disabled."),
        "pro_perf_hint" => pick(lang, "Pro: без стекла и анимаций. Полное разрешение кадра, 16-бит, ICC и все форматы.", "Pro: no glass or animations. Full-resolution frames, 16-bit, ICC and all formats."),
        "no_transparency_cb" => pick(lang, "Выключить прозрачность элементов", "Disable element transparency"),
        "no_transparency_tip" => pick(lang, "Делает фон карточек, чипов, окон палитры, подсказок и других элементов интерфейса полностью непрозрачным.", "Makes backgrounds of cards, chips, color picker windows, tooltips and other interface elements fully opaque."),
        "sw_new_view_lbl" => pick(lang, "Новый вид переключателей", "New switch look"),
        "sl_new_view_lbl" => pick(lang, "Новый вид слайдеров", "New slider look"),
        "psw_w" => pick(lang, "Ширина", "Width"),
        "psw_h" => pick(lang, "Высота", "Height"),
        "psw_r" => pick(lang, "Растяг", "Stretch"),
        "psw_g" => pick(lang, "Зазор", "Gap"),
        "psl_t" => pick(lang, "Толщина", "Thickness"),
        "psl_w" => pick(lang, "Ширина", "Width"),
        "psl_h" => pick(lang, "Высота", "Height"),
        "psl_r" => pick(lang, "Радиус", "Radius"),
        "pro_size_tip" => pick(
            lang,
            "Подберите размеры под себя. Значения сразу пишутся в config.toml (ключи pro_*) — можно скопировать их оттуда для дефолта. Двойной клик по ползунку возвращает текущий дефолт.",
            "Tune sizes as you like. Values are saved to config.toml right away (pro_* keys) so you can copy them for defaults. Double-click a slider to reset to its current default.",
        ),
        "sw_new_view_tip" => pick_sw_view_tip(lang),
        "sl_new_view_tip" => pick(lang, "Включает настройку внешнего вида и размеров ползунков ниже.", "Enables custom slider sizing and corner radius below."),
        "pro_sw_params_tip" => pick(lang, "Размеры и пропорции трека и кнопки переключателя. Двойной клик возвращает дефолт.", "Track and knob dimensions for switches. Double-click resets to default."),
        "pro_sl_params_tip" => pick(lang, "Толщина трека, размеры и скругление кнопки ползунка. Двойной клик возвращает дефолт.", "Track thickness, thumb size and corner radius for sliders. Double-click resets to default."),
        "apply_suggestions" => pick(lang, "Применить советы", "Apply suggestions"),
        "apply_suggestions_tip" => pick(lang, "Выставит ползунки в соответствии с разбором исходника (с плавной пружинистой анимацией). Дальше можно докрутить вручную.", "Sets sliders according to the frame analysis with a smooth spring animation. You can fine-tune them afterwards."),
        "sug_none" => pick(lang, "Советов по яркости/ББ/контрасту нет — параметры близки к эталону.", "No exposure/WB/contrast suggestions — values are close to reference."),
        "level_btn" => pick(lang, "Выровнять горизонт", "Straighten horizon"),
        "level_reset" => pick(lang, "Сбросить поворот", "Reset rotation"),
        "level_tip" => pick(lang, "Поворачивает кадр так, чтобы заваленная линия стала горизонтальной, с обрезкой без чёрных углов. Применяется и к экспорту.", "Rotates the frame to level the horizon, cropping out empty corners. Applied on export too."),
        "copy_frame_btn" => pick(lang, "Копировать кадр", "Copy frame"),
        "copy_frame_tip" => pick(lang, "Скопировать текущий кадр с правками в буфер обмена как изображение (Ctrl+Shift+C).", "Copy current frame with adjustments to clipboard as an image (Ctrl+Shift+C)."),
        "st_frame_copied" => pick(lang, "Кадр скопирован в буфер обмена", "Frame copied to clipboard"),
        "st_frame_copy_err" => pick(lang, "Не удалось скопировать кадр: {err}", "Could not copy frame: {err}"),
        _ => "",
    }
}

fn pick_sw_view_tip(lang: Language) -> &'static str {
    match lang {
        Language::Ru => "Включает настройку размеров и формы переключателей ниже.",
        Language::En => "Enables custom switch track and knob sizing below.",
    }
}

pub fn trf(lang: Language, key: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(lang, key).to_string();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

const EMPTY_TIPS: &[(&str, &str)] = &[
    (
        "Выжженные света в RAW часто не восстановить, а тени обычно можно вытянуть с меньшими потерями — при сомнениях лучше чуть снизить экспозицию, чем выжечь света.",
        "Blown highlights in RAW are rarely recoverable, while shadows usually lift with far less damage — when in doubt, lower exposure slightly rather than clip.",
    ),
    (
        "Приём ETTR (экспонирование вправо по гистограмме): при съёмке в RAW без пересветов держи гистограмму ближе к правому краю — после проявки в тенях будет заметно меньше шума.",
        "Try ETTR (exposing to the right): when shooting RAW without clipping, keep the histogram near the right edge — you'll get noticeably cleaner shadows after processing.",
    ),
    (
        "Одна ступень экспозиции (EV) — это удвоение или половина света: диафрагма f/2.8 пропускает вдвое больше света, чем f/4, как и выдержка 1/100 с против 1/200 с.",
        "One stop (EV) means twice or half the light: aperture f/2.8 lets in exactly twice as much light as f/4, just like 1/100 s vs 1/200 s shutter speed.",
    ),
    (
        "Мелкую резкость и шум проверяй лупой (клавиша M) или приблизив кадр: при уменьшении под размер окна сглаживание скрывает микроконтраст и лёгкий промах по фокусу.",
        "Judge fine sharpness and noise with the loupe (M key) or by zooming in: fitting the frame to the window smooths micro-contrast and hides slight misfocus.",
    ),
    (
        "В RAW баланс белого не «запечён» окончательно в сенсорных данных — это параметр проявки, и его можно менять без потери цветовых переходов. В JPEG температуры уже часть пикселей, и сдвиг идёт с потерями.",
        "In RAW, white balance isn't baked into the sensor samples — it's a development parameter you can change without losing tonal gradation. In JPEG color temperature is already baked in, and shifting it loses quality.",
    ),
    (
        "Камера рисует гистограмму и предупреждения о пересветах по служебному JPEG-кадру. В RAW часто остаётся ещё 0.5–1 EV запаса в светах сверх того, что обещает экран камеры.",
        "Your camera draws histograms and highlight warnings from a JPEG preview. RAW files often keep an extra 0.5–1 EV of highlight headroom beyond what the camera screen promises.",
    ),
    (
        "Глаз быстро привыкает к яркости одного кадра. Поставь две версии рядом или открой шторку — сдвиг экспозиции и теплоты сразу бросается в глаза.",
        "Your eyes quickly adapt to a single frame's brightness. Put two versions side by side or use the wipe — exposure and warmth shifts jump right out.",
    ),
    (
        "Провалы теней — не всегда брак: глубокий чёрный без деталей часто даёт кадру глубину. Важно, чтобы в них не терялся главный объект.",
        "Shadow clipping isn't always a flaw: deep, detail-free blacks often give an image depth. What matters is that your subject doesn't get lost in them.",
    ),
    (
        "Контраст и цвет связаны: повышение контраста зрительно делает цвета плотнее и насыщеннее, даже если ползунок насыщенности остался на месте.",
        "Contrast and color are linked: raising contrast makes colors look richer and denser even when the saturation slider never moves.",
    ),
    (
        "Сравнивай версии при одинаковом масштабе и кадрировании: разница в яркости на 0.1 EV или лёгкий сдвиг тона сразу заметнее, когда глазу не нужно перестраиваться.",
        "Compare versions at the same zoom and crop: tiny 0.1 EV brightness shifts or subtle color changes stand out when your eye doesn't have to refocus.",
    ),
    (
        "При съёмке светлого по светлому не ориентируйся только на среднюю яркость: снег и белая ткань экспонированы верно, пока на них ещё читается фактура.",
        "In bright, high-key scenes don't judge by average brightness alone: snow and white fabric are properly exposed while their texture is still visible.",
    ),
    (
        "Тёплый баланс белого не обязан быть «неправильным»: для заката, ламп и кожи чуть более тёплый кадр часто выглядит живее нейтрального.",
        "A warm white balance isn't necessarily 'wrong': for sunsets, tungsten light, and skin tones, a slightly warmer frame often feels more alive than neutral.",
    ),
];

pub const EMPTY_TIPS_COUNT: usize = EMPTY_TIPS.len();

pub fn empty_tip(lang: Language, idx: usize) -> &'static str {
    let pair = EMPTY_TIPS[idx % EMPTY_TIPS.len()];
    pick(lang, pair.0, pair.1)
}
