# R61 · RT-880 / UV-98 Plus · 150 MHz · CPS 0.13.0

[**Полный комплект / Full kit / Komplettpaket**](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/R61-RT880-UV98.zip) · [Windows CPS 0.13.0](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/UV98-CPS-0.13.0.zip) · [SHA-256](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/SHA256SUMS.txt)

## Русский

R61 сохраняет 150 МГц. Водопад и график обновляют изменившиеся строки, кэш шрифта меню занимает на 198 байт меньше. Оптимизированы короткое копирование и перемещение данных в памяти.

В CPS 0.13.0 откройте **Прошивка → Спектр и долгие нажатия…** и выберите сохранённый файл `.uv98profile`. Можно настроить спектр, назначить действия на цифры 0–9, включая поиск CTCSS/DCS и выбор тона TX CTCSS в VFO, и сменить голосовую клавишу.

**Сохранить копию…** создаёт отдельный файл. Чтобы применить изменения, выберите исходный BIN R61, откройте профиль в редакторе и нажмите **Подготовить BIN…**. Укажите `manifest.json` полного снимка этой рации. Подготовленный образ прошивается отдельным действием. Перед обновлением сохраните исходный профиль. [Установка и резервная копия](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r61/docs/GETTING-STARTED.ru.md)

## English

R61 keeps the 150 MHz clock. The waterfall and graph refresh changed rows, the menu font cache saves 198 bytes, and short copies and overlapping memory moves are optimized.

In CPS 0.13.0, open **Firmware → Spectrum and long presses…** and select your exported `.uv98profile`. Edit spectrum settings, assign actions to digits 0–9 including CTCSS/DCS search and VFO TX CTCSS selection, and change the voice key.

**Save a copy…** creates a separate file. To apply edits, select the original R61 BIN, open the profile in the editor and click **Prepare BIN…**. Use the full backup’s `manifest.json` from the same radio. Flash the prepared image separately. Back up the original profile before updating. [Installation and backup](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r61/docs/GETTING-STARTED.en.md)

## Deutsch

R61 läuft weiterhin mit 150 MHz. Wasserfall und Diagramm aktualisieren geänderte Zeilen. Der Schriftcache des Menüs spart 198 Byte. Kurze Kopiervorgänge und überlappende Speicherzugriffe wurden optimiert.

In CPS 0.13.0 unter **Firmware → Spektrum und Langdruck…** die exportierte `.uv98profile`-Datei öffnen. Hier lassen sich das Spektrum, die Zifferntasten 0–9 mit CTCSS/DCS-Suche und CTCSS-Sendetonwahl im VFO sowie die Sprachtaste einstellen.

**Kopie speichern…** erstellt eine separate Datei. Zum Anwenden die ursprüngliche R61-BIN wählen, das Profil im Editor öffnen und **BIN erstellen…** anklicken. Die `manifest.json` der vollständigen Sicherung desselben Geräts verwenden. Die erstellte BIN separat flashen. Vor dem Update das Originalprofil sichern. [Installation und Sicherung](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r61/docs/GETTING-STARTED.de.md)
