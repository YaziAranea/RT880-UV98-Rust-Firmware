# R62 Performance · RT-880 / UV-98 Plus · 150 MHz · CPS 0.13.0

[**Полный комплект / Full kit / Komplettpaket**](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r62/R62-RT880-UV98.zip) · [Windows CPS 0.13.0](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r62/UV98-CPS-0.13.0.zip) · [SHA-256](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r62/SHA256SUMS.txt)

## Русский

R62 Performance сохраняет 150 МГц. Водопад пропускает одинаковые полосы, а маркер обновляет только узкую область экрана. На тестовом повторном проходе объём данных для дисплея уменьшился с 38 074 до 5177 байт. Для маркера при устойчивом сигнале потребовалось 129 байт вместо 7713.

Для шрифтов и водопада добавлены две процедуры на ассемблере Thumb. В русской версии до журнала настроек свободно 5140 байт, на 832 больше, чем в R61. Цифры выше описывают трафик SPI в модели дисплея. Частота кадров на устройстве не измерялась. DMA и счётчики времени в сборках выпуска выключены.

В подсказке CPS 0.13.0 для клавиш тона ещё указана R61. R62 также поддерживает эти назначения.

В CPS 0.13.0 откройте **Прошивка → Спектр и долгие нажатия…** и выберите сохранённый файл `.uv98profile`. Можно настроить спектр, назначить действия на цифры 0–9, включая поиск CTCSS/DCS и выбор тона TX CTCSS в VFO, и сменить голосовую клавишу.

**Сохранить копию…** создаёт отдельный файл. Чтобы применить изменения, выберите исходный BIN R62, откройте профиль в редакторе и нажмите **Подготовить BIN…**. Укажите `manifest.json` полного снимка этой рации. Подготовленный образ прошивается отдельным действием. Перед обновлением сохраните исходный профиль. [Установка и резервная копия](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r62/docs/GETTING-STARTED.ru.md)

## English

R62 Performance keeps the 150 MHz clock. The waterfall skips identical bands and redraws the marker in a narrow strip. In a repeated sweep test, display traffic fell from 38,074 to 5,177 bytes. A steady-signal marker update took 129 bytes instead of 7,713.

Two Thumb assembly routines draw glyphs and waterfall rows. The English image has 5,736 bytes free before the settings journal, up 824 bytes from R61. The figures above describe SPI traffic in the display model. Device frame rates have not been measured. DMA and timing probes are disabled in the release images.

The CPS 0.13.0 tone shortcut hint still lists R61. R62 supports these assignments too.

In CPS 0.13.0, open **Firmware → Spectrum and long presses…** and select your exported `.uv98profile`. Edit spectrum settings, assign actions to digits 0–9 including CTCSS/DCS search and VFO TX CTCSS selection, and change the voice key.

**Save a copy…** creates a separate file. To apply edits, select the original R62 BIN, open the profile in the editor and click **Prepare BIN…**. Use the full backup’s `manifest.json` from the same radio. Flash the prepared image separately. Back up the original profile before updating. [Installation and backup](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r62/docs/GETTING-STARTED.en.md)

## Deutsch

R62 Performance behält den Takt von 150 MHz bei. Der Wasserfall überspringt unveränderte Streifen. Für die Markierung wird nur ein schmaler Bereich aktualisiert. Beim wiederholten Testdurchlauf sank die Datenmenge zum Display von 38.074 auf 5.177 Byte. Bei gleichbleibendem Signal benötigte die Markierung 129 statt 7.713 Byte.

Zwei Thumb-Assembler-Routinen zeichnen Schrift und Wasserfallzeilen. Im deutschen Image bleiben 5600 Byte vor dem Einstellungsjournal frei, 840 Byte mehr als bei R61. Die Angaben oben beziehen sich auf den SPI-Datenverkehr im Displaymodell. Die Bildrate am Gerät wurde nicht gemessen. DMA und Zeitmessung sind in den veröffentlichten Images deaktiviert.

The CPS 0.13.0 tone shortcut hint still lists R61. R62 supports these assignments too.

Der Hinweis zu den Ton-Kurzbefehlen in CPS 0.13.0 nennt noch R61. R62 unterstützt diese Belegungen ebenfalls.

In CPS 0.13.0 unter **Firmware → Spektrum und Langdruck…** die exportierte `.uv98profile`-Datei öffnen. Hier lassen sich das Spektrum, die Zifferntasten 0–9 mit CTCSS/DCS-Suche und CTCSS-Sendetonwahl im VFO sowie die Sprachtaste einstellen.

**Kopie speichern…** erstellt eine separate Datei. Zum Anwenden die ursprüngliche R62-BIN wählen, das Profil im Editor öffnen und **BIN erstellen…** anklicken. Die `manifest.json` der vollständigen Sicherung desselben Geräts verwenden. Die erstellte BIN separat flashen. Vor dem Update das Originalprofil sichern. [Installation und Sicherung](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r62/docs/GETTING-STARTED.de.md)
