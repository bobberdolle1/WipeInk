//! Platform, planning and checkpoint APIs return English diagnostics as strings.
//! Translate them only at the UI boundary, retaining OS errors and measured values.
use std::borrow::Cow;

use super::Lang;

pub(in crate::studio) fn error_text(lang: Lang, error: &str) -> Cow<'_, str> {
    if !lang.is_ru() {
        return error.into();
    }
    let text = match error {
        "The calibrated window no longer exists. Capture it again." => {
            "Окно закрыто. Захватите его заново."
        }
        "Bring the calibrated window to the foreground." => "Переключитесь на захваченное окно.",
        "The calibrated window moved, resized, or changed DPI. Review the calibration." => {
            "Изменились положение, размер окна или DPI. Проверьте калибровку."
        }
        "Pointer moved by user (>12 px from stroke path). External drawing paused." => {
            "Курсор отклонился от штриха более чем на 12 пикселей. Нанесение приостановлено."
        }
        "Bring Rust, Microsoft Paint, or your target window to the foreground." => {
            "Переключитесь на Rust, Microsoft Paint или другое целевое окно."
        }
        "Select a valid target window." => "Выберите доступное окно.",
        "Cannot attach to WipeInk's own window or an invalid window." => {
            "Нельзя выбрать собственное окно WipeInk или недоступное окно."
        }
        "The cursor is outside the calibrated client area." => {
            "Курсор за пределами рабочей области окна."
        }
        "The cursor is off-screen." => "Курсор за пределами экрана.",
        "The point is outside the calibrated client area."
        | "Click point is outside the calibrated client area."
        | "UI target point is outside the calibrated client area." => {
            "Точка за пределами рабочей области окна."
        }
        "Could not sample the target's visible pixel." => {
            "Не удалось определить цвет пикселя окна."
        }
        "Bring the target to the foreground without overlapping windows to capture it." => {
            "Переключитесь на целевое окно и уберите перекрывающие окна перед захватом."
        }
        "Display or HDR settings changed. Capture the window again."
        | "The HDR display geometry changed. Capture the target again." => {
            "Изменился монитор или настройки HDR. Захватите окно заново."
        }
        "Target changed during capture. Capture the window again." => {
            "Во время захвата изменилось окно или пропал фокус. Захватите окно заново."
        }
        "Move the entire Rust window onto one display and capture again." => {
            "Перенесите окно Rust целиком на один монитор и захватите его заново."
        }
        "Move the entire capture area onto one HDR display and capture again." => {
            "Перенесите всю область захвата на один HDR-монитор и захватите окно заново."
        }
        "Cannot read the display's SDR white level. Capture the window again."
        | "Windows reported no SDR white level. Check the HDR display settings." => {
            "Windows не вернула уровень белого SDR. Проверьте настройки HDR и повторите захват."
        }
        "No live display image. Turn on or reconnect the monitor, then capture the window again." => {
            "Нет изображения с экрана. Включите или переподключите монитор и захватите окно заново."
        }
        "No new HDR desktop image. Bring the target to the foreground and capture again."
        | "DXGI did not return a desktop image. Capture again." => {
            "Нет свежего HDR-кадра. Переключитесь на целевое окно и повторите захват."
        }
        "HDR capture stopped. Reattach the window." => {
            "Захват HDR остановлен. Подключите окно заново."
        }
        "HDR capture requires an unrotated display. Use landscape orientation or turn off Windows HDR." => {
            "Захват HDR поддерживает только мониторы без поворота. Выберите альбомную ориентацию или отключите HDR."
        }
        "DXGI did not deliver FP16 HDR pixels. Use borderless windowed mode or turn off Windows HDR." => {
            "Не получен HDR-кадр FP16. Выберите оконный режим без рамки или отключите HDR в Windows."
        }
        _ if error.starts_with("HDR capture failed (") => {
            return format!("Не удалось захватить HDR-кадр. Повторите захват или отключите HDR в Windows. {error}").into();
        }
        "The target window is not responding. Wait for it before capturing."
        | "The target window is not responding." => "Окно не отвечает. Дождитесь отклика.",
        "Could not bring the target window to the foreground for capture." => {
            "Не удалось вывести окно на передний план для захвата."
        }
        "Capture region falls outside the attached window's client area." => {
            "Область захвата выходит за пределы окна."
        }
        "Stroke endpoint is outside the calibrated client area."
        | "Stroke end falls outside calibration." => {
            "Конец штриха за пределами откалиброванной области."
        }
        "Stroke start falls outside calibration." => {
            "Начало штриха за пределами откалиброванной области."
        }
        "The tattoo viewport is too small to rotate safely." => {
            "Область просмотра слишком мала для поворота."
        }
        "Release the right mouse button before rotating." => {
            "Перед поворотом отпустите правую кнопку мыши."
        }
        "UI control point must be finite." => "Некорректные координаты элемента управления.",
        "The Size slider is outside the calibrated client area. Recapture it first."
        | "The calibrated Size track is invalid. Recapture it first." => {
            "Положение ползунка размера неверно. Захватите его заново."
        }
        "Size slider: the track is unreadable. No further strokes sent; recapture the slider before resuming." => {
            "Не удалось прочитать положение ползунка размера. Штрихи не отправляются. Перед продолжением захватите ползунок заново."
        }
        "The calibrated window is hidden or minimized." => "Захваченное окно скрыто или свёрнуто.",
        "Could not read the target client geometry."
        | "Could not read physical Windows client coordinates." => {
            "Не удалось определить координаты рабочей области окна."
        }
        "Close menus and finish moving or resizing before drawing." => {
            "Перед нанесением закройте меню и завершите перемещение или изменение размера окна."
        }
        "Release the mouse buttons before using the calibrated target." => {
            "Отпустите кнопки мыши перед работой с окном."
        }
        "The virtual screen cannot be addressed precisely with Windows pointer input." => {
            "Windows не может точно установить курсор на виртуальном экране."
        }
        "The point is outside the virtual screen." => "Точка за пределами виртуального экрана.",
        "External drawing was stopped." => "Нанесение остановлено.",
        "Emergency stop requested." => "Запрошена экстренная остановка.",
        "Release mouse buttons and modifier keys before drawing." => {
            "Перед нанесением отпустите кнопки мыши и клавиши-модификаторы."
        }
        "Windows did not move the pointer to the calibrated point." => {
            "Windows не переместила курсор в заданную точку."
        }
        "Windows rejected pointer input." => "Windows отклонила ввод мыши.",
        "Windows rejected camera input." => "Windows отклонила команду камеры.",
        "Capture dimensions are empty or exceed the maximum supported size."
        | "Invalid capture image dimensions." => "Недопустимый размер кадра.",
        "Capture area exceeds the maximum pixel budget." => {
            "Область захвата содержит слишком много пикселей."
        }
        "Could not acquire screen device context." | "Could not create memory device context." => {
            "Не удалось создать контекст для захвата экрана."
        }
        "Could not allocate capture bitmap."
        | "Could not select capture bitmap into memory DC." => {
            "Не удалось подготовить буфер захвата экрана."
        }
        "BitBlt screen capture failed." => "Ошибка захвата экрана через BitBlt.",
        "PrintWindow capture failed." => "Ошибка захвата через PrintWindow.",
        "Window capture returned a blank or uniform surface." => {
            "При захвате получен пустой или однотонный кадр."
        }
        "GetDIBits failed to read captured pixels." => "Не удалось прочитать кадр через GetDIBits.",
        "Could not read the physical cursor position." => {
            "Не удалось определить положение курсора."
        }
        "Desktop shortcut setup was interrupted." => "Настройка горячих клавиш прервана.",

        "Calibrate the canvas from its top-left to its bottom-right corner." => {
            "Отметьте сначала левый верхний, затем правый нижний угол холста."
        }
        "Brush diameter must be at least one physical pixel." => {
            "Диаметр кисти должен быть не меньше одного пикселя."
        }
        "The brush does not fit inside the calibrated canvas margins." => {
            "Кисть не помещается внутри рамки. Уменьшите диаметр или увеличьте рамку."
        }
        "Record at least one palette swatch." => "Добавьте хотя бы один цвет палитры.",
        "Two colors are recorded for the same palette point." => {
            "Для одной точки палитры записаны два разных цвета."
        }
        "Record no more than 256 distinct palette colors." => {
            "Добавьте не более 256 разных цветов палитры."
        }
        "Load artwork before planning an artwork run." => "Загрузите эскиз перед расчётом плана.",
        "Artwork dimensions must both be nonzero." => {
            "Ширина и высота эскиза должны быть больше нуля."
        }
        "Canvas dimensions must both be nonzero." => {
            "Ширина и высота холста должны быть больше нуля."
        }
        "The artwork has no paintable pixels in the box. Check fit, transparency and the silhouette." => {
            "В рамке нечего наносить. Проверьте размещение, прозрачность и силуэт."
        }
        "Black & Grey needs a brush measurement and at least two neutral inks in the Tattoo Chair." => {
            "Для Black & Grey нужны замер кисти и хотя бы два оттенка серого в палитре тату-кресла."
        }
        "Only highlights remain. Turn off Skin highlights to paint the light areas." => {
            "Весь эскиз попал в блики. Отключите «Тату: блики без чернил», чтобы нанести светлые участки."
        }
        "Rust editor missing or changed. Input halted. Check the palette and Size slider before resuming." => {
            "Редактор Rust закрыт или изменился. Ввод остановлен. Перед продолжением проверьте палитру и ползунок «Размер»."
        }
        "Cannot read the Rust editor. Input halted. Uncover the game and check the editor before resuming." => {
            "Не удалось захватить редактор Rust. Ввод остановлен. Уберите перекрывающие окна и проверьте редактор перед продолжением."
        }
        "Rust editor capture is too old. Check window responsiveness before resuming." => {
            "Кадр редактора Rust устарел. Перед продолжением проверьте, что окно отвечает."
        }
        "Switch Rust to the English keyboard layout for HEX input." => {
            "Для ввода HEX переключите раскладку в окне Rust на английскую."
        }
        "The Rust HEX field is not selected. No color was typed." => {
            "Поле HEX в Rust не выделено. Ввод цвета отменён."
        }
        "Rust did not confirm the requested HEX color. Check the picker and English keyboard layout." => {
            "Цвет в Rust не совпал с нужным HEX. Проверьте палитру и английскую раскладку."
        }
        "Cannot confirm the selected color. Check for one selection frame on the requested swatch and recapture the palette if needed." => {
            "Не удалось подтвердить выбранный цвет. Проверьте, что рамкой выделена только нужная ячейка. При необходимости захватите палитру заново."
        }
        "Cannot confirm square brush #4. Check for one selection frame on slot #4 and recapture the brush row if needed." => {
            "Не удалось подтвердить квадратную кисть №4. Проверьте, что выделена только она, и обновите захват."
        }
        "Cannot confirm hard brush #3. Check for one selection frame on slot #3 and recapture the brush row if needed." => {
            "Не удалось подтвердить твёрдую кисть №3. Проверьте, что рамкой выделен только третий слот. При необходимости захватите панель кистей заново."
        }
        "Orbit detected a repeated view. Reset the camera and capture the Tattoo Chair again." => {
            "Круговое нанесение: ракурс повторился. Сбросьте камеру и заново захватите тату-кресло."
        }
        "Rust did not change the view. Check Num Lock and the Tattoo Chair." => {
            "Ракурс не изменился. Проверьте Num Lock и окно тату-кресла."
        }
        "Cannot confirm T-pose. Select it with CyclePose and capture the Tattoo Chair again." => {
            "Не удалось подтвердить Т-позу. Выберите её кнопкой CyclePose и заново захватите тату-кресло."
        }
        "Orbit could not frame the model safely. Reset the view and capture the Tattoo Chair again." => {
            "Не удалось безопасно выделить модель. Выровняйте вид и заново захватите тату-кресло."
        }
        "The camera moved. Stop and capture the new view before painting." => {
            "Ракурс изменился. Остановите нанесение и захватите новый кадр."
        }
        "A planned ink color is missing from calibration." => {
            "В калибровке нет одного из цветов плана."
        }
        "A calibrated palette swatch changed significantly. Re-capture or disable strict swatch check." => {
            "Цвет палитры сильно изменился. Повторите захват или отключите строгую проверку цвета."
        }
        "The planned brush size is not calibrated. Recapture the Size slider before resuming." => {
            "Размер кисти не откалиброван. Перед продолжением захватите ползунок размера заново."
        }

        "Incompatible checkpoint version. Start a new run." => {
            "Версия контрольной точки несовместима. Начните нанесение заново."
        }
        "Invalid checkpoint stroke count." => "Неверное число сохранённых штрихов.",
        "Missing or invalid checkpoint target identity." => {
            "Нет корректных сведений о сохранённом окне."
        }
        "Saved canvas lies outside the target window." => {
            "Сохранённый холст выходит за границы окна."
        }
        "Invalid saved brush calibration." => "Некорректная калибровка кисти.",
        "Invalid checkpoint palette size." | "Invalid saved palette calibration." => {
            "Некорректная сохранённая палитра."
        }
        "Saved strokes do not match the palette or brush." => {
            "Сохранённые штрихи не соответствуют палитре или кисти."
        }
        "Checkpoint progress belongs to a different plan." => {
            "Сохранённый прогресс относится к другому плану."
        }
        "Checkpoint progress changed. Review the saved position before resuming." => {
            "Прогресс изменился. Перед продолжением проверьте сохранённую позицию."
        }
        "Checkpoint cursor is not resumable." => "Нельзя продолжить с сохранённой позиции.",
        "Checkpoint progress cannot move backwards." => {
            "Нельзя сохранить более раннюю позицию нанесения."
        }
        "Checkpoint exceeds the size limit." => "Контрольная точка превышает допустимый размер.",
        "Invalid checkpoint path." => "Неверный путь к контрольной точке.",
        "Checkpoint directory unavailable." => "Папка контрольных точек недоступна.",
        "Checkpoint canvas does not match the prepared grid." => {
            "Сохранённый холст не соответствует рассчитанной сетке."
        }
        "Checkpoint plan is missing." => "Не найден сохранённый план нанесения.",
        "Timelapse frame has zero size." => "Получен пустой кадр таймлапса.",
        "Cannot locate a timelapse output directory." => {
            "Не найдена папка для сохранения таймлапса."
        }
        "No timelapse frames captured." => "Не удалось снять кадры таймлапса.",
        "Invalid timelapse output path." => "Неверный путь для сохранения таймлапса.",
        "GIF encoder stopped unexpectedly." => "Кодирование GIF неожиданно прервано.",
        _ => return detailed_error(error),
    };
    text.into()
}

fn detailed_error(error: &str) -> Cow<'_, str> {
    if let Some(key) = error
        .strip_prefix("Cannot register ")
        .and_then(|s| s.strip_suffix(". Release its existing assignment and retry."))
    {
        return format!(
            "Не удалось зарегистрировать {key}. Освободите сочетание клавиш и повторите попытку."
        )
        .into();
    }
    if let Some((expected, observed)) = error
        .strip_prefix("Size slider: expected ")
        .and_then(|s| s.split_once(" of the track, observed "))
        && let Some((observed, _)) = observed.split_once(". No further strokes sent;")
    {
        return format!("Ползунок размера: ожидалось {expected}, получено {observed}. Штрихи не отправляются. Перед продолжением захватите ползунок заново.").into();
    }
    if let Some(code) = error
        .strip_prefix("Windows rejected pointer input (error ")
        .and_then(|s| s.strip_suffix(")."))
    {
        return format!("Windows отклонила ввод мыши (ошибка {code}).").into();
    }
    if let Some(reason) =
        error.strip_suffix(" Bring the target window to the foreground or use focus capture.")
    {
        return format!(
            "{} Переключитесь на окно или захватите его с фокусировкой.",
            error_text(Lang::Ru, reason)
        )
        .into();
    }
    if let Some((cause, detail)) = error.split_once("Could not release the Windows mouse button: ")
    {
        let cause = error_text(Lang::Ru, cause.trim_end());
        let separator = if cause.is_empty() { "" } else { " " };
        return format!(
            "{cause}{separator}Не удалось отпустить кнопку мыши: {}",
            error_text(Lang::Ru, detail)
        )
        .into();
    }
    if let Some(limit) = error
        .strip_prefix("The calibrated grid exceeds ")
        .and_then(|s| s.split_once(" cells.").map(|v| v.0))
    {
        return format!(
            "Сетка превышает лимит в {limit} ячеек. Увеличьте кисть или уменьшите холст."
        )
        .into();
    }
    if let Some(limit) = error
        .strip_prefix("Design needs more than ")
        .and_then(|s| s.split_once(" strokes.").map(|v| v.0))
    {
        return format!("Нужно больше {limit} штрихов. Уменьшите разрешение или упростите эскиз.")
            .into();
    }
    let Some((stage, detail)) = error.split_once(": ") else {
        return error.into();
    };
    let stage = match stage {
        "Cannot start external painting shortcuts" => "Не удалось включить горячие клавиши",
        "Cannot start external painting worker" => "Не удалось запустить нанесение",
        "External painting command was not delivered" => "Не удалось отправить команду нанесения",
        "Cannot read checkpoint progress" => "Не удалось прочитать прогресс",
        "Invalid checkpoint progress" => "Некорректные данные о прогрессе",
        "Cannot save checkpoint" => "Не удалось сохранить контрольную точку",
        "Cannot delete checkpoint" => "Не удалось удалить контрольную точку",
        "Cannot create checkpoint directory" => "Не удалось создать папку контрольных точек",
        "Cannot read checkpoint" => "Не удалось прочитать контрольную точку",
        "Incompatible or damaged checkpoint. Older plans lack target identity" => {
            "Контрольная точка повреждена или несовместима. В старых планах нет сведений об окне"
        }
        "Invalid checkpoint plan" => "Некорректный сохранённый план",
        "Cannot start GIF encoder" => "Не удалось запустить кодирование GIF",
        "Cannot create timelapse directory" => "Не удалось создать папку таймлапса",
        "Cannot create temporary GIF file" => "Не удалось создать временный файл GIF",
        "GIF repeat configuration failed" => "Не удалось настроить повтор GIF",
        "GIF encoding failed" => "Ошибка кодирования GIF",
        "GIF sync failed" => "Ошибка записи GIF на диск",
        "GIF save failed" => "Не удалось сохранить GIF",
        _ => return error.into(),
    };
    format!("{stage}: {detail}").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_slider_error_keeps_both_readings_and_the_recovery_action() {
        let error = "Size slider: expected 25% of the track, observed 80%. No further strokes sent; recapture the slider before resuming.";
        let message = error_text(Lang::Ru, error);
        assert!(message.contains("25%"));
        assert!(message.contains("80%"));
        assert!(message.contains("захватите ползунок"));
        assert_eq!(error_text(Lang::En, error), error);
    }
}
