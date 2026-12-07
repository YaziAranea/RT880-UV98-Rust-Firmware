# R63 · RT-880 / UV-98 Plus · 150 MHz · CPS 0.14.1

[**Полный комплект для Windows · Windows kit · Windows-Komplettpaket**](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/R63-RT880-UV98.zip) · [CPS 0.14.1](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-CPS-0.14.1.zip) · [SHA-256](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/SHA256SUMS.txt)

## Русский

На одной RT-880 отрисовка графика спектра из 81 точки заняла **25,17 мс вместо 28,91 мс** в R62. Медиана шести замеров DWT сократилась на **12,95%**. Время открытия страницы осталось около секунды. Скорость сканирования эфира не измерялась.

R63 обновляет только изменённую область графика, заранее рассчитывает столбцы и рисует строки на Thumb-2. Пока DMA передаёт одну строку на экран, процессор готовит следующую. Автотест графика и профилирование отключены в обычной прошивке.

Мастер CPS 0.14.1 проверяет исходные образы R63 на трёх языках. **Не записывайте исходный BIN напрямую.** Проверьте совместимость платы AT32F423 и заводской версии 1.16, сохраните резервную копию и подготовьте образ для своей станции. При обновлении с R62 сначала экспортируйте профиль настроек.

[Первая установка](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/GETTING-STARTED.ru.md) · [Обновление с настройками](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/UPDATING.ru.md) · [Возврат на сток](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/RECOVERY.ru.md) · [Методика и ограничения](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/AUDIT-R63.ru.md)

## English

On one RT-880, drawing an 81-bin spectrum graph took **25.17 ms, down from 28.91 ms** in R62. The median of six DWT measurements dropped by **12.95%**. Opening the page still took about a second. RF sweep speed was not measured.

R63 redraws the changed area, prepares bar geometry once per snapshot and renders rows with Thumb-2. DMA sends one row while the CPU prepares the next. The release images omit the graph benchmark and profiling.

The CPS 0.14.1 wizard verifies all three R63 language templates. **Never flash a public BIN directly.** Check AT32F423 board and stock 1.16 compatibility, make a backup and prepare an image for your own radio. Export your settings before updating from R62.

[First installation](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/GETTING-STARTED.en.md) · [Update and keep settings](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/UPDATING.en.md) · [Restore stock firmware](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/RECOVERY.en.md)

## Deutsch

Auf einem RT-880 sank die Zeichenzeit für ein Spektrum mit 81 Messpunkten von **28,91 ms auf 25,17 ms**. Der Median aus sechs DWT-Messungen lag **12,95 %** unter dem Wert von R62. Das Öffnen der Seite dauerte weiterhin etwa eine Sekunde. Die Geschwindigkeit des Frequenzdurchlaufs wurde nicht gemessen.

R63 zeichnet nur den geänderten Bereich neu, berechnet die Balken einmal pro Datensatz und zeichnet die Zeilen mit Thumb-2. Während DMA eine Zeile überträgt, bereitet die CPU die nächste vor. Die reguläre Firmware enthält weder den Grafikbenchmark noch die Zeitmessung.

Der Assistent in CPS 0.14.1 prüft alle drei Sprachvorlagen für R63. **Öffentliche BIN-Dateien niemals direkt flashen.** Prüfen Sie die Kompatibilität der AT32F423-Platine und der Werksversion 1.16. Erstellen Sie eine Sicherung und ein personalisiertes Image. Exportieren Sie vor dem Update von R62 die Einstellungen.

[Erstinstallation](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/GETTING-STARTED.de.md) · [Update mit Einstellungen](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/UPDATING.de.md) · [Werksfirmware wiederherstellen](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r63/docs/RECOVERY.de.md)
