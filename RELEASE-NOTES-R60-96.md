# R60-96 PRE-ALPHA · RT-880 / UV-98 Plus · 96 MHz · CPS 0.12.0

[Полный комплект / Complete kit / Komplettpaket](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r60-96/R60-96-RT880-UV98.zip) · [Windows CPS 0.12.0](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r60-96/UV98-CPS-0.12.0.zip) · [SHA-256](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r60-96/SHA256SUMS.txt)

## Русский

**R60-96 ускоряет обзор спектра и сохраняет историю водопада, пока экран занят.** Ядро AT32F423 работает по профилю 96 МГц. Частоты периферийных шин остались 24 и 48 МГц. Сохранены функции R60 и совместимость с CPS 0.12.0.

- После чтения уровня сигнала прошивка проверяет кнопки и сразу переходит к следующей частоте, если клавиши свободны. Выдержка приёмника после перестройки осталась 5 мс.
- Пока дисплей заканчивает кадр, второй буфер сохраняет последние 16 строк. Повторная отправка измерения больше не прокручивает историю. Одинаковые строки одной полосы используют уже рассчитанные пиксели.
- Копирование блоков перенесено на Thumb-2. В русской сборке свободно 4412 байт флеша до журнала настроек.

В модели с циклом 2 мс обзор 81 точки занял 486 вместо 646 мс. На одной RT-880 проверены запуск, переход в приём, открытие меню и экрана спектра. Скорость обзора в эфире, расход батареи, нагрев и стабильность при длительной работе требуют дальнейших измерений.

**Перед записью** проверьте совместимость платы. Полная прошивка очищает журнал настроек. Если переходите с R60, заранее сохраните профиль оператора в CPS. Публичные BIN — шаблоны. Подготовьте персональный образ по проверенной двумя чтениями полной резервной копии NOR своей станции. Записывайте только полученный персональный BIN.

[Инструкция](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60-96/docs/GETTING-STARTED.ru.md) · [Замеры и проверки](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60-96/AUDIT-R60-96.ru.md)

## English

**R60-96 speeds up spectrum sweeps and keeps waterfall history while the display is busy.** The AT32F423 core uses a 96 MHz profile. The peripheral buses remain at 24 and 48 MHz. R60 features and CPS 0.12.0 compatibility are retained.

- After each signal reading, firmware checks the keys and can tune the next frequency immediately. The receiver still gets 5 ms to settle after tuning.
- A second buffer retains the last 16 rows while the current frame finishes. Retrying the same reading no longer scrolls history. Identical lines in each band reuse calculated pixels.
- Block copies use Thumb-2. The English build leaves 5008 bytes of Flash before the settings journal.

With a simulated 2 ms loop, an 81-point sweep took 486 ms, down from 646 ms. One RT-880 booted, entered receive mode and opened the menu and spectrum screen. On-air sweep speed, battery life, temperature and long-term stability still need measurement.

**Before flashing**, check board compatibility. A full write clears the settings journal. When upgrading from R60, save your operator profile in CPS first. Public BINs are templates. Prepare a personal image in CPS using your own full NOR backup verified by two matching reads. Flash only the resulting personal BIN.

[Installation guide](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60-96/docs/GETTING-STARTED.en.md)

## Deutsch

**R60-96 beschleunigt den Spektrumsuchlauf und hält den Wasserfallverlauf auch während der Bildausgabe aktuell.** Der AT32F423 nutzt ein 96-MHz-Taktprofil. Die Peripheriebusse laufen weiterhin mit 24 und 48 MHz. Die Funktionen von R60 und die Kompatibilität mit CPS 0.12.0 bleiben erhalten.

- Nach jeder Messung prüft die Firmware die Tasten und kann direkt zur nächsten Frequenz wechseln. Die Einschwingzeit des Empfängers bleibt bei 5 ms.
- Ein zweiter Puffer hält die letzten 16 Zeilen vor, während das Display das aktuelle Bild fertigstellt. Eine wiederholte Übergabe derselben Messung verschiebt den Verlauf nicht. Identische Bildzeilen verwenden bereits berechnete Pixel.
- Blockkopien nutzen Thumb-2. Die deutsche Version lässt 4872 Byte Flash vor dem Einstellungsjournal frei.

Im Modell mit 2 ms Schleifenzeit dauerte ein Durchlauf über 81 Messpunkte 486 statt 646 ms. Auf einem RT-880 wurden Start, Empfangsmodus, Menü und Spektrumanzeige geprüft. Suchlaufgeschwindigkeit im Funkbetrieb, Akkulaufzeit, Erwärmung und Langzeitstabilität müssen noch gemessen werden.

**Vor dem Flashen** die Platinenrevision prüfen. Ein vollständiges Update löscht das Einstellungsjournal. Beim Wechsel von R60 zuerst das Bedienerprofil in CPS sichern. Die öffentlichen BIN-Dateien sind Vorlagen. In CPS mit der eigenen vollständigen NOR-Sicherung aus zwei übereinstimmenden Lesevorgängen ein persönliches Image erstellen. Nur diese persönliche BIN-Datei flashen.

[Installationsanleitung](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60-96/docs/GETTING-STARTED.de.md)
