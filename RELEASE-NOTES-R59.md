# R59 PRE-ALPHA · RT-880 / UV-98 Plus · CPS 0.11.0

[Полный комплект / Complete kit / Komplettpaket](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59/R59-RT880-UV98.zip) · [Windows CPS 0.11.0](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59/UV98-CPS-0.11.0.zip)

BIN [RU](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59/UV98-r59-ru.bin) · [EN](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59/UV98-r59-en.bin) · [DE](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59/UV98-r59-de.bin)

## Русский

- Во внутренней Flash сохраняются позиции A/B, шаг, разнос, TX-тон, мощность, FM/AM и настройки MDC1200 по слотам. Журнал также хранит таймер передачи, подсветку, GPS, назначения клавиш, три ячейки DTMF с выбранной ячейкой, параметры спектра, имя Roger с переключателем, усиление микрофона и локальное назначение голосовой клавиши. Активные радиосеансы временные. Запись ждёт их завершения.
- Исправлена отправка конечного сигнала при первом отпускании PTT после подтверждённой передачи. **ИМЯ ПОСЛЕ PTT** отправляет буквенно-цифровое имя в штатном формате Roger RT880 1.16. **MDC1200** отправляет числовой ID передающего слота, если для него задан действительный UNIT ID `0001`–`DEEE` и включён нужный момент TX. В конце TX приоритет у заданного и включённого имени. Числовой MDC в начале TX работает по своей настройке.
- Полная запись прошивки очищает внутренний журнал, как и раньше. После установки задайте имя, ID и другие нужные параметры снова. Дождитесь подтверждения сохранения. Записанные значения сохраняются при обычном выключении и включении. Эти сценарии проверены программно. Проверка на рации после выключения и проверка сигналов в эфире остаются открытыми.

**Установка.** Проверьте совместимость платы AT32F423. В Windows CPS 0.11.0 подготовьте персональный BIN нужного языка из полного снимка NOR своей станции с двумя совпавшими чтениями, затем запишите его. После запуска проверьте **R59** в **СИСТЕМА / TX → О ПРОШИВКЕ**. [Инструкция](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59/docs/GETTING-STARTED.ru.md)

## English

- Internal Flash stores the A/B positions, tuning step, offset, TX tone, power, FM/AM override and MDC1200 settings per slot. The journal also keeps the TX timeout, lighting, GPS, key assignments, all three DTMF memories and the selected memory, spectrum settings, the Roger name and toggle, microphone gain and the local voice key assignment. Active radio sessions are temporary. Saving waits for them to finish.
- R59 fixes sending the end signal on the first PTT release after confirmed transmission. **NAME AFTER PTT** sends the alphanumeric name in the stock RT880 1.16 Roger format. **MDC1200** sends the transmitting slot's numeric ID when it has a valid UNIT ID from `0001` through `DEEE` and the relevant TX timing is enabled. An enabled and configured name takes priority at the end of TX. Numeric MDC at the start follows its own timing setting.
- As before, a full firmware write clears the internal journal. After installation, enter the name, ID and other settings again. Wait for confirmation that the settings were saved. Committed values survive a normal power cycle. Software checks cover those paths. On-radio power-cycle and on-air signalling checks are pending.

**Installation.** Verify AT32F423 board compatibility. In Windows CPS 0.11.0, prepare a personal BIN for your language from your radio's complete NOR backup with two matching reads, then flash it. After startup, check for **R59** under **SYSTEM / TX → ABOUT FIRMWARE**. [Installation guide](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59/docs/GETTING-STARTED.en.md)

## Deutsch

- Das interne Flash speichert A/B-Positionen, Schrittweite, Ablage, TX-Ton, Leistung, FM/AM-Wahl und MDC1200-Einstellungen je VFO. Das Journal speichert auch Sendezeitlimit, Beleuchtung, GPS, Tastenbelegungen, alle drei DTMF-Speicher samt Auswahl, Spektrumeinstellungen, Roger-Name und -Schalter, Mikrofonverstärkung und die lokale Belegung der Sprachtaste. Laufende Funkvorgänge sind vorübergehend. Das Gerät wartet mit dem Schreiben auf ihr Ende.
- R59 korrigiert das Endsignal beim ersten Loslassen der PTT nach bestätigter Sendung. **NAME NACH PTT** sendet den alphanumerischen Namen im Roger-Format der Originalfirmware RT880 1.16. **MDC1200** sendet die numerische ID des sendenden VFOs, sofern eine gültige UNIT ID von `0001` bis `DEEE` und der jeweilige Sendezeitpunkt eingestellt sind. Ein eingetragener und aktivierter Name hat am Sendeende Vorrang. Für numerisches MDC am Sendeanfang gilt dessen eigene Einstellung.
- Ein vollständiges Firmware-Update löscht wie bisher das interne Journal. Danach Name, ID und weitere Einstellungen erneut eingeben. Die Speicherbestätigung abwarten. Gespeicherte Werte bleiben beim normalen Aus- und Einschalten erhalten. Diese Abläufe wurden softwareseitig geprüft. Aus- und Einschalten am Gerät und Signalisierung über Funk müssen noch geprüft werden.

**Installation.** Die Kompatibilität der AT32F423-Platine prüfen. In Windows CPS 0.11.0 eine persönliche BIN für die gewünschte Sprache aus der vollständigen NOR-Sicherung des eigenen Geräts mit zwei übereinstimmenden Lesevorgängen erstellen und flashen. Nach dem Start unter **SYSTEM / TX → ÜBER FIRMWARE** nach **R59** schauen. [Installationsanleitung](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59/docs/GETTING-STARTED.de.md)
