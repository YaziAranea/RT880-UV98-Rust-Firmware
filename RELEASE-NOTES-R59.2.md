# R59.2 PRE-ALPHA · RT-880 / UV-98 Plus · CPS 0.11.1

[Полный комплект / Complete kit / Komplettpaket](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59.2/R59.2-RT880-UV98.zip) · [Windows CPS 0.11.1](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r59.2/UV98-CPS-0.11.1.zip)

## Русский

- **Скан зоны.** Временный пропуск частоты в VFO раньше мог заставить скан пройти мимо разговора на приоритетном канале. Теперь разговор удерживается. Пропуск по `*` сохранён. Импортированные каналы с неподдерживаемыми параметрами приёма остаются в списке для ручного выбора и больше не останавливают скан всей зоны.
- **Приём.** Исправлено удвоение второй цифры при близких DTMF-сигналах. GPS сохраняет число спутников из последнего актуального сообщения GGA после получения RMC.
- **Передача.** Исправлены преждевременное завершение FSK-посылки и обработка задержанного подтверждения начального ID или восстановления микрофона. Проверены программные сценарии MDC1200 и штатного режима «Имя после PTT». Стабильность конечной посылки R59.2 через эхо-репитер ещё предстоит подтвердить.
- **CPS 0.11.1.** При закрытии редактор предупреждает о несохранённой голосовой записи, назначении кнопки или задержке. Публичный диагностический ZIP исключает предпросмотр каналов из личной резервной копии.

Прошивка записана на одну RT‑880. Загрузчик подтвердил все 246 блоков, журнал после запуска показал готовность и переход в приём.

**Установка.** Выберите шаблон своего языка и подготовьте в CPS персональный BIN из проверенной полной NOR-копии своей станции. Полная перепрошивка очищает внутренний журнал настроек. После установки заново задайте нужные имя, ID и параметры. [Инструкция](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59.2/docs/GETTING-STARTED.ru.md) · [Отчёт ревизии](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59.2/AUDIT-R59.2.ru.md)

## English

- **Zone scan.** Skipping a VFO frequency could cause zone scan to pass over an active priority channel. The scanner now holds the conversation and still supports `*` to skip it. Imported channels with unsupported receive settings remain available for manual selection and no longer stop the entire scan.
- **Receive.** Fixed a case where two closely spaced DTMF digits such as `12` appeared as `22`. The GPS display retains the satellite count from the latest fresh GGA sentence when RMC arrives.
- **Transmit.** Fixed premature FSK packet completion and two cases where a late foreground poll could cut off TX after the opening ID or microphone restoration. Software tests cover MDC1200 and the stock-format end-of-transmission name. Consistent end signalling through an echo repeater still needs on-air confirmation for R59.2.
- **CPS 0.11.1.** Closing the editor now prompts about unsaved voice recordings, key assignments and delays. The public diagnostic ZIP excludes channel previews generated from the owner's backup.

The build was installed on one RT‑880. The bootloader acknowledged all 246 blocks, and the startup log confirmed readiness and receive mode.

**Installation.** Choose a language template and use CPS to prepare a personal BIN from your radio's verified full NOR backup. A full firmware write clears the internal settings journal. Re-enter the desired name, ID and settings after installation. [Installation guide](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59.2/docs/GETTING-STARTED.en.md)

## Deutsch

- **Zonensuchlauf.** Wurde eine Frequenz im VFO vorübergehend übersprungen, konnte der Zonensuchlauf ein Gespräch auf dem Prioritätskanal übergehen. Der Suchlauf hält nun beim Gespräch an. Mit `*` lässt sich der Kanal weiterhin überspringen. Importierte Kanäle mit nicht unterstützten Empfangseinstellungen bleiben manuell wählbar und halten den Zonensuchlauf nicht mehr auf.
- **Empfang.** Zwei kurz aufeinanderfolgende DTMF-Ziffern wie `12` konnten als `22` erscheinen. Das ist behoben. Beim Eingang eines RMC-Datensatzes zeigt das GPS weiterhin die Satellitenzahl aus dem letzten gültigen und noch aktuellen GGA-Datensatz an.
- **Senden.** Korrigiert wurden ein vorzeitiges FSK-Paketende und zwei Fälle, in denen eine verzögerte Abfrage nach der Startkennung oder nach dem Wiedereinschalten des Mikrofons die Sendung abbrechen konnte. Softwaretests decken MDC1200 und den Gerätenamen am Sendeende im Originalformat ab. Die zuverlässige Übertragung der Endkennung über einen Echorepeater ist für R59.2 noch im Funkbetrieb zu bestätigen.
- **CPS 0.11.1.** Beim Schließen warnt der Editor vor ungespeicherten Sprachaufnahmen, Tastenbelegungen und Verzögerungen. Das öffentliche Diagnose-ZIP enthält keine Kanalvorschau aus der persönlichen Sicherung.

Auf einer RT‑880 installiert. Der Bootloader bestätigte alle 246 Blöcke. Das Startprotokoll bestätigte die Betriebsbereitschaft und den Wechsel in den Empfangsmodus.

**Installation.** Sprachvorlage auswählen und in CPS eine persönliche BIN aus der geprüften vollständigen NOR-Sicherung des eigenen Geräts erstellen. Ein vollständiges Firmware-Update löscht das interne Einstellungsjournal. Namen, ID und gewünschte Einstellungen anschließend erneut eingeben. [Installationsanleitung](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r59.2/docs/GETTING-STARTED.de.md)
