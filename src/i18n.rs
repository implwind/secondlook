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
            "Отклонение средней яркости от эталонного серого (18%). EV — ступень яркости: +1 EV = вдвое светлее, −1 EV = вдвое темнее.",
            "Deviation of mean brightness from reference middle gray (18%). EV is a brightness stop: +1 EV = twice as bright, −1 EV = half as bright.",
        ),
        "tip_shadows" => pick(
            lang,
            "Доля пикселей, где все каналы почти в чистом чёрном (≤5 из 255) — детали теней потеряны. На кадре подсвечиваются синим (чекбокс справа или клавиша J).",
            "Share of pixels where all channels are near pure black (≤5 of 255) — shadow detail is lost. Highlighted blue on the image (right checkbox or J).",
        ),
        "tip_highlights" => pick(
            lang,
            "Доля пикселей, где все три канала выжжены почти в чистый белый (≥250 из 255) — детали светов потеряны. На кадре подсвечиваются красным (клавиша J).",
            "Share of pixels where all three channels are blown to near pure white (≥250 of 255) — highlight detail is lost. Highlighted red on the image (J).",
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
        "dock_blink" => pick(lang, "Моргание", "Blink"),
        "dock_autowipe" => pick(lang, "Автошторка", "Auto-wipe"),
        "dock_loupe" => pick(lang, "Лупа", "Loupe"),
        "dock_ev_b" => pick(lang, "EV B", "EV B"),
        "dock_blink_tip" => pick(
            lang,
            "Моргание кадрами A и B на одном месте — лучший способ заметить мелкие отличия (клавиша B). Нужны оба кадра A и B.",
            "Alternate frames A and B in the same spot to spot tiny differences (B key). Needs both A and B loaded.",
        ),
        "dock_autowipe_tip" => pick(
            lang,
            "Шторка плавно ездит туда-обратно сама. Перетаскивание мышью сразу возвращает шторку под ручной контроль.",
            "The wipe divider glides back and forth by itself. Dragging it with the mouse returns to manual control.",
        ),
        "dock_loupe_tip" => pick(
            lang,
            "Стеклянная лупа под курсором (клавиша M). Колесо мыши меняет увеличение лупы, клик по чипу под ней — пресеты масштаба.",
            "Glass loupe under the cursor (M key). Mouse wheel changes lens magnification, clicking its chip cycles presets.",
        ),
        "dock_ev_b_tip" => pick(
            lang,
            "Предпросмотр экспозиции кадра B без изменения исходного файла: слайдер в EV, подгонка под яркость A и сброс.",
            "Preview exposure compensation on frame B without touching the file: EV slider, match-to-A and reset.",
        ),
        "blink_title" => pick(lang, "Моргание A / B", "Blink compare"),
        "blink_hint" => pick(lang, "Секунд на кадр · B — стоп", "Seconds per frame · B to stop"),
        "blink_badge" => pick(lang, "Моргание", "Blink"),
        "chip_blink_hint" => pick(lang, "B — стоп · клик по чипу — темп", "B to stop · click badge for tempo"),
        "ev_title" => pick(lang, "Экспозиция B (превью)", "Frame B EV preview"),
        "ev_match_a" => pick(lang, "Подогнать под A", "Match A"),
        "ev_reset" => pick(lang, "Сбросить в 0", "Reset to 0"),
        "ev_badge_fmt" => pick(lang, "EV {ev}", "EV {ev}"),
        "loupe_chip_tip" => pick(
            lang,
            "Клик — следующий масштаб. Колесо мыши — плавный зум лупы. M — выключить лупу.",
            "Click for next magnification. Mouse wheel for smooth lens zoom. M to toggle loupe.",
        ),
        "loupe_no_pos" => pick(lang, "Наведите курсор на кадр", "Hover over a photo"),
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
        "diff_how_body" => pick(
            lang,
            "Показывает, какие именно пиксели поменялись между кадром A и кадром B. Берётся разница по каждому каналу |B − A|: где кадры совпадают — чистый чёрный, где изменилась яркость или цвет — светлое или цветное пятно (чем сильнее правка, тем оно ярче). Перед сравнением оба кадра уменьшаются до ~1024 пикселей. Колесом мыши можно приблизить карту и рассмотреть мелкие участки (двойной клик возвращает 100%).",
            "Shows exactly which pixels changed between images A and B. We take the per-channel difference |B − A|: matching pixels turn pure black, and any tone or color change turns into a bright or colored spot (stronger change = brighter). Both images are scaled to ~1024 px first. Use the mouse wheel to zoom in on fine details and double-click to reset to 100%.",
        ),
        "diff_gain_label" => pick(lang, "Усиление яркости разницы", "Difference gain"),
        "diff_gain_tip" => pick(
            lang,
            "Multiply the brightness of difference spots so subtle grading or retouching becomes easy to see",
            "Amplify difference spots for inspection — reveals subtle color or tone tweaks",
        ),
        "diff_note" => pick(
            lang,
            "Как этим пользоваться: открой в A исходник, а в B отредактированную версию того же кадра и подними усиление (1×–16×) — пятна покажут места ретуши, цветокоррекции и потери текстур. Если это два разных снимка, светлой будет почти вся сцена — это нормально. Карта разницы показывает «где изменилось», а «лучше или хуже» оценивай глазами в режимах «Рядом» и «Шторка».",
            "How to use it: put the original in A and its edited version in B, then raise the gain (1×–16×) — bright spots reveal retouching, color tweaks, and texture loss. If A and B are two different shots, the whole scene lights up — that is expected. Difference shows WHERE pixels changed; judge whether it looks better with your eyes in Side by side or Wipe.",
        ),
        "help_compare" => pick(
            lang,
            "F — поменять A и B местами.\nКолесо мыши — зум, перетаскивание — сдвиг кадра.\nДвойной клик — вернуть масштаб 100%.\nПеретаскивание 2 файлов в окно — сразу в A и B.\n1 файл с зажатым Shift — сразу в слот B.\n← / → — листать кадры в папке (с Shift — в B).\nF11 — полный экран, Esc — выйти из него.",
            "F — swap A and B.\nMouse wheel — zoom, drag — pan.\nDouble-click — reset to 100%.\nDrop 2 files into the window to load A and B.\nDrop 1 file with Shift held to load slot B.\n← / → — browse folder (with Shift into B).\nF11 — fullscreen, Esc — exit fullscreen.",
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
            "F — A/B местами · колесо — зум · двойной клик — сброс",
            "F — swap A/B · wheel — zoom · double-click — reset",
        ),
        "chip_wipe_hint" => pick(
            lang,
            "Тяни разделитель, чтобы сравнить кадры · зум колесом отключён",
            "Drag the divider to compare · wheel zoom disabled",
        ),
        "chip_diff_fmt" => pick(
            lang,
            "Разница B − A · усиление {g}×",
            "Difference B − A · gain {g}×",
        ),
        "chip_diff_bottom" => pick(
            lang,
            "Светлые пятна — отличия · колесо — зум · двойной клик — 100% · усиление справа",
            "Bright spots — differences · wheel zoom · double-click 100% · gain on the right",
        ),
        "peek_b_fmt" => pick(
            lang,
            "B · {name} (отпусти Space для A)",
            "B · {name} (release Space for A)",
        ),
        "empty_center" => pick(
            lang,
            "Нажми «Открыть», дважды кликни в пустом окне или перетащи 1–2 файла\nJPG · PNG · WEBP · TIFF · BMP · RAW (CR2 · CR3 · NEF · ARW · DNG и др.)",
            "Click Open, double-click anywhere here, or drop 1–2 images into the window\nJPG · PNG · WEBP · TIFF · BMP · RAW (CR2 · CR3 · NEF · ARW · DNG and more)",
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
            "Перетащи JPG, PNG, WEBP, TIFF, BMP или RAW (CR2, CR3, NEF, ARW, DNG и др.)",
            "Drop JPG, PNG, WEBP, TIFF, BMP or RAW (CR2, CR3, NEF, ARW, DNG, etc.)",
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
        "st_ctx_menu_label" => pick(lang, "Открыть с помощью secondlook", "Open with secondlook"),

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
        "mode_perf" => pick(
            lang,
            "Максимальное быстродействие",
            "Maximum performance",
        ),
        "mode_beautiful_desc" => pick(
            lang,
            "Заставка при запуске, кольцо-прогрессбар и плавное проявление кадра из размытия.",
            "Startup splash, progress-ring card, and a smooth blur-to-sharp reveal of the frame.",
        ),
        "mode_perf_desc" => pick(
            lang,
            "Без заставки и блюр-переходов. Простая модалка secondlook с названием операции и полоской прогресса — пропадает сразу по готовности, а Esc или крестик скрывают её мгновенно.",
            "No splash or blur transitions. A simple secondlook card with the current operation and a thin progress bar — disappears immediately when done, and Esc or the close button hides it instantly.",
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
        "ctx_tip" => pick(
            lang,
            "Добавляет пункт «Открыть с помощью secondlook» для JPG, PNG, WEBP, TIFF, BMP и RAW-файлов (CR2, CR3, NEF, ARW, DNG и др.) с иконкой secondlook.\nТолько для твоего пользователя (HKCU), права администратора не нужны.\nЕсли выделить 2 кадра — откроются в A и B.\nНа Windows 11 пункт находится в «Показать дополнительные параметры» (или Shift+F10).\nЕсли перенесёшь secondlook.exe в другое место — нажми ещё раз, чтобы обновить путь.",
            "Adds an \"Open with secondlook\" item (with icon) for JPG, PNG, WEBP, TIFF, BMP and RAW files (CR2, CR3, NEF, ARW, DNG, etc.).\nPer-user registry only (HKCU), no admin rights required.\nSelecting 2 files opens them into A and B.\nOn Windows 11 find it under \"Show more options\" (or Shift+F10).\nIf you move secondlook.exe, click once more to update the path.",
        ),
        "ctx_state_on" => pick(
            lang,
            "Сейчас: пункт добавлен для картинок и RAW.",
            "Currently enabled for images and RAW.",
        ),
        "ctx_state_off" => pick(
            lang,
            "Сейчас: пункт в контекстное меню не добавлен.",
            "Currently not added to the context menu.",
        ),
        "ctx_note_added" => pick(
            lang,
            "Добавлено в контекстное меню картинок и RAW.",
            "Added to context menu for images and RAW.",
        ),
        "ctx_note_removed" => pick(lang, "Убрано из контекстного меню.", "Removed from context menu."),
        "ctx_note_err" => pick(lang, "Не вышло: {err}", "Failed: {err}"),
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
        "reset_tip" => pick(
            lang,
            "Возвращает настройки к стандартным (русский язык, плавные анимации, пипетка и синхронный зум включены) и записывает их в файл конфигурации. Пункт контекстного меню остаётся в текущем состоянии.",
            "Restores default settings (Russian language, enhanced animations, color picker and sync zoom on) and saves them to the config file. The context menu item stays as currently configured.",
        ),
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

        "pixel_zoom_cb" => pick(lang, "Без сглаживания при зуме", "Pixelated zoom (no smoothing)"),
        "pixel_zoom_tip" => pick(
            lang,
            "При приближении колесом (зум больше 100%) показывает фотографию без сглаживания пикселей: видны чёткие квадратики пикселей вместо размытия. При обычном масштабе кадр остаётся сглаженным. Работает и в режиме «Разница».",
            "When zooming in with the mouse wheel (above 100%), shows the image without pixel smoothing: crisp square pixels instead of bilinear blur. At normal fit scale the image stays smoothed. Also works in Difference view.",
        ),

        "glass_section" => pick(lang, "Стекло (Liquid Glass)", "Liquid Glass"),
        "glass_enable_cb" => pick(lang, "Стекло и подсветка краёв", "Glass and rim lighting"),
        "glass_cb_tip" => pick(
            lang,
            "Включает эффект Liquid Glass (преломление фона, дисперсия и подсветка кромок) на чипах, ручке шторки, пробнике и модальных окнах. По умолчанию выключено — используется классический вид.",
            "Enables the Liquid Glass effect (backdrop refraction, dispersion and rim lighting) on chips, the wipe handle, color probe and modal dialogs. Off by default — the classic look is used.",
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
        "glass_grp_tint" => pick(lang, "Тонировка и цвет стекла", "Glass tint and color"),
        "glass_grp_light" => pick(lang, "Подсветка кромок и блики", "Rim lighting and highlights"),
        "glass_grp_shadow" => pick(lang, "Тень под стеклом", "Drop shadow"),
        "glass_grp_seg" => pick(lang, "Селектор и морфинг", "Selector motion"),
        "g_seg_spring" => pick(lang, "Упругость селектора", "Selector spring stiffness"),
        "g_seg_spring_tip" => pick(
            lang,
            "Насколько быстро и резко капсула селектора летит к выбранному сегменту.",
            "How fast and snappy the selector capsule travels to the chosen segment.",
        ),
        "g_seg_damping" => pick(lang, "Затухание колебаний", "Spring damping"),
        "g_seg_damping_tip" => pick(
            lang,
            "Меньше значение — больше перелёта и колебаний капсулы при прилипании. Больше — движение без перелёта.",
            "Lower values add overshoot and jiggle when the capsule lands. Higher values settle without overshooting.",
        ),
        "g_seg_stretch" => pick(lang, "Вытягивание капли", "Capsule stretch"),
        "g_seg_stretch_tip" => pick(
            lang,
            "Насколько сильно капсула растягивается по ходу движения и тянет хвост за собой.",
            "How strongly the capsule stretches with velocity and pulls a trailing tail.",
        ),
        "accent_section" => pick(lang, "Акцентный цвет", "Accent color"),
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
        "dd_mode" => pick(lang, "Режим", "Mode"),
        "dd_glass" => pick(lang, "Стекло и акцент", "Glass & accent"),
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
        "g_bevel" => pick(lang, "Ширина линзового ободка", "Lens rim width"),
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
            "Радиус сэмплирования точек размытия вокруг преломлённой точки (в пикселях экрана). Больше — мягче и мутнее фон за стеклом.",
            "Screen-space sampling radius around the refracted point, in pixels. Larger makes the backdrop softer and more frosted.",
        ),
        "g_blur_samples" => pick(lang, "Итерации блюра (число сэмплов)", "Blur iterations (samples)"),
        "g_blur_samples_tip" => pick(
            lang,
            "Сколько точек опрашивается в цикле размытия на каждый пиксель стекла. Больше — глаже и без зерна, но больше нагрузка на видеокарту.",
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

        _ => "",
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
        "Выжженные света в RAW почти не восстановить, а тени обычно можно вытянуть с меньшими потерями — при сомнениях лучше недодержать, чем пересветить.",
        "Blown highlights in RAW are rarely recoverable, while shadows usually lift with far less damage — when in doubt, underexpose slightly rather than clip.",
    ),
    (
        "Приём ETTR (Expose To The Right): если пересветов нет, держи гистограмму ближе к правому краю — после проявки в тенях будет заметно меньше шума.",
        "Try ETTR (Expose To The Right): keep the histogram near the right edge without clipping — you'll get noticeably cleaner shadows after processing.",
    ),
    (
        "Один стоп (EV) — это удвоение или половина света: f/2.8 против f/4 пропускает ровно вдвое больше света, как и выдержка 1/100 против 1/200.",
        "One stop (EV) means twice or half the light: f/2.8 lets in exactly twice as much light as f/4, just like 1/100 s vs 1/200 s shutter speed.",
    ),
    (
        "Резкость проверяй только на 100%: на вписанном в окно кадре ресайз сглаживает микроконтраст и легко маскирует лёгкий промах по фокусу.",
        "Judge sharpness only at 100% zoom: fit-to-screen resampling smooths out micro-contrast and easily hides slight misfocus.",
    ),
    (
        "Баланс белого в RAW не запечён в пиксели — это только настройка проявки. В JPEG сдвиг температуры уже часть данных и правится с потерями.",
        "In RAW, white balance isn't baked into pixels — it's just a processing tag. In JPEG, color temperature is already baked in and edits cost quality.",
    ),
    (
        "Камера рисует гистограмму и «мигалки» пересветов по JPEG-превью. В RAW часто спрятано ещё 0.5–1 EV светов сверх того, что обещает экран камеры.",
        "Your camera draws histograms and highlight warnings from a JPEG preview. RAW files often hide an extra 0.5–1 EV of highlight headroom.",
    ),
    (
        "Глаз быстро привыкает к яркости одного кадра. Поставь две версии рядом или открой шторкой — сдвиг экспозиции и теплоты сразу бросается в глаза.",
        "Your eyes quickly adapt to a single frame's brightness. Put two versions side by side or use a wipe — exposure and warmth shifts jump right out.",
    ),
    (
        "Провалы теней — не всегда брак: глубокий чёрный без деталей часто даёт кадру глубину. Важно, чтобы в них не терялся смысловой объект.",
        "Shadow clipping isn't always a flaw: deep, detail-free blacks often give an image depth. What matters is that your subject doesn't get lost in them.",
    ),
    (
        "Контраст и цвет связаны: поднятие контраста визуально делает цвета плотнее и насыщеннее, даже если ползунок насыщенности остался на месте.",
        "Contrast and color are linked: raising contrast makes colors look richer and denser even when the saturation slider never moves.",
    ),
    (
        "Сравнивай версии при одинаковом масштабе и кропе: разница в яркости на 0.1 EV или лёгкий сдвиг тона сразу видны, когда глазу не нужно перестраиваться.",
        "Compare versions at the same zoom and crop: tiny 0.1 EV brightness shifts or subtle color changes stand out when your eye doesn't have to refocus.",
    ),
    (
        "При съёмке светлого по светлому не ориентируйся только на среднюю яркость: снег и белая ткань в норме, когда на них ещё читается фактура.",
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
