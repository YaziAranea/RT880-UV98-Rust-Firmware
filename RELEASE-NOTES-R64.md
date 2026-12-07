# R64 Beta · RT-880 / UV-98 Plus · 150 MHz · CPS 0.14.2

[Windows ZIP · RU / EN / DE](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r64/R64-RT880-UV98.zip) · [CPS 0.14.2](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r64/UV98-CPS-0.14.2.zip) · [SHA-256](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r64/SHA256SUMS.txt) · [Stable R63](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63)

## Русский

**Предварительный выпуск.** R64 ускоряет обмен с BK4819 при обзоре спектра с помощью Thumb-2. Экран обновляется во время ожидания RSSI. Перед очередным шагом сканера прошивка уменьшает число строк для отрисовки. Минимальная выдержка перед измерением RSSI сохранена на уровне 5 мс.

В комплекте три образа с минимумом **10 мкс на фазу шины**, без телеметрии и чередования режимов. Они прошли проверки на ПК и в эмуляторе ARM. Проверки этих образов на рации ещё нет.

На одной RT-880 в отдельной диагностической сборке **8 мкс** проход 11 точек занял 139,5 мс против 220,5 мс на базовом алгоритме R63 внутри той же сборки. Медиана среднего RSSI снизилась на 4,59 деления RAW. Причина сдвига и влияние на чувствительность пока неизвестны. Эти результаты относятся только к диагностике.

**Не прошивайте исходный BIN напрямую.** Убедитесь в совместимости платы AT32F423 и заводской версии 1.16. Сохраните резервную копию, при обновлении экспортируйте профиль. Подготовьте персональный образ через CPS 0.14.2 из комплекта.

[Установка](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/GETTING-STARTED.ru.md) · [Обновление](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/UPDATING.ru.md) · [Возврат на сток](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/RECOVERY.ru.md) · [Замеры и ограничения](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/AUDIT-R64-PC.ru.md)

## English

**Pre-release.** R64 uses Thumb-2 for BK4819 spectrum sweeps, draws during the 5 ms RSSI settling interval and limits display work near scanner deadlines.

The three public templates use a **10 µs minimum per bus phase** with profiling and mode switching disabled. They passed PC and ARM emulation checks. Hardware validation of these builds is pending.

A separate **8 µs diagnostic build** on one RT-880 took 139.5 ms for 11 bins versus 220.5 ms for the R63 algorithm in the same binary. The median of the sweep means fell by 4.59 raw RSSI units. The cause and impact on sensitivity are unknown. These measurements apply only to that diagnostic build.

**Never flash the original BIN directly.** Verify AT32F423 board and stock 1.16 compatibility, create a backup and export your settings before updating. Personalize the template with the bundled CPS 0.14.2.

[Install](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/GETTING-STARTED.en.md) · [Update](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/UPDATING.en.md) · [Restore stock firmware](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/RECOVERY.en.md)

## Deutsch

**Vorabversion.** R64 nutzt Thumb-2 für den Spektrumsdurchlauf mit dem BK4819. Das Display wird während der unveränderten RSSI-Wartezeit von 5 ms aktualisiert. Kurz vor dem nächsten Scanschritt zeichnet die Firmware weniger Zeilen.

Die drei öffentlichen Vorlagen verwenden **mindestens 10 µs pro Busphase**. Messprotokoll und automatischer Moduswechsel sind deaktiviert. Die Vorlagen wurden am PC und im ARM-Emulator geprüft. Die Prüfung am Funkgerät steht noch aus.

Eine separate **Diagnoseversion mit 8 µs** benötigte auf einem RT-880 für elf Messpunkte 139,5 ms gegenüber 220,5 ms mit dem R63-Algorithmus im selben Image. Der Median der mittleren RSSI-Rohwerte sank um 4,59 Einheiten. Ursache und Auswirkung auf die Empfindlichkeit sind offen. Die Werte gelten nur für die Diagnoseversion.

**Die ursprüngliche BIN niemals direkt flashen.** Kompatibilität mit AT32F423 und Werksversion 1.16 prüfen, Sicherung erstellen und vor dem Update die Einstellungen exportieren. Mit der beiliegenden CPS 0.14.2 ein persönliches Image erstellen.

[Installation](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/GETTING-STARTED.de.md) · [Update](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/UPDATING.de.md) · [Werksfirmware wiederherstellen](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r64/docs/RECOVERY.de.md)
