# RT‑880 Diagnostics 1.0.0

## Русский

Офлайн-разбор **уже сохранённого сырого UART-журнала** в формате UV98D1. Это утилита для ПК, **не прошивка** и не обновление CPS. Нужен Python 3.10 или новее. Сеть, сторонние модули и подключённая рация не нужны. Программа не захватывает UART, не открывает COM-порт, не меняет исходный файл и не копирует его.

Windows: распакуй ZIP и перетащи файл журнала на `Last-RX.cmd` или открой командную строку в этой папке:

    py -3 rt880_diagnostics.py rx "C:\путь\rx.bin"
    py -3 rt880_diagnostics.py rx "C:\путь\rx.bin" --json
    py -3 rt880_diagnostics.py abba "C:\путь\rx.bin"

На Linux и macOS используй `python3` вместо `py -3`. Попробовать без рации: `python3 rt880_diagnostics.py rx example-uart.log`. Это синтетический пример, не чья-либо запись эфира. Вывод без `--json` на русском. Лимит: 128 КиБ на файл, как в штатном сборщике. Сохранять вывод можно перенаправлением `>`; сама утилита ничего не пишет.

- **rx** показывает последний корректный отчёт `0x19C` после последней отметки запуска, если он есть. Восемь счётчиков: решения по DTMF, отдельный флаг декодера и результаты приёма **имени станции**. Это не декодирование числовых ID MDC1200. Значение 255 означает «не меньше 255». Счётчики флага и решений пересекаются: их нельзя складывать. Несущая относится к периоду до сброса счётчиков, не к конкретному пакету. Отклонение при наличии несущей не доказывает неправильный тон. После CRC возможны несколько причин отказа, утилита не угадывает какую.
- Если отчёта нет, это **не ноль принятых сигналов** и не доказательство отказа. Трассировка должна быть уже включена в записывавшей прошивке. Счётчики появляются после тихого интервала не менее 350 мс (со свежим RX); возможно, журнал закончился раньше. Повреждённый хвост тоже не гарантия, что последний показанный отчёт был последним реально переданным.
- **abba** проверяет одну серию A–B–B–A: строго проходы 1–12 без пропусков, 11 чтений и 7 записей на точку. Показывает разницу медиан по серии и медиану разниц внутри блоков. Если знаки расходятся, направление сдвига RSSI не подтверждено. Ни одна из оценок не измеряет чувствительность в дБ.

Коды выхода: `0` — отчёт RX найден или ABBA прошла; `1` — ошибка файла/провал ABBA; `2` — у RX нет пригодного отчёта либо ошибка аргументов. Самопроверка: `python3 -B -m unittest -v`.

## English

Offline reader for **saved raw UV98D1 UART files**, not a firmware/CPS update or a serial capture utility. Needs Python 3.10+. No packages, network access or radio required. The original file is read only. On Windows drag the file onto `Last-RX.cmd`, or use `py -3 rt880_diagnostics.py rx "path\to\rx.bin"`. On Linux/macOS use `python3`. Try `rx example-uart.log` without hardware; it is synthetic. Add `--json` for machine-readable output. Human output is in Russian. File limit: 128 KiB.

- `rx` reports the last `0x19C` after the last boot marker. It exposes eight counters plus the latched carrier flag. The DTMF hardware-valid count can overlap accepted and rejected counts. 255 is a lower bound. These counters refer to DTMF and the station-name frame, **not numeric MDC1200 IDs**. They cannot prove how many symbols were sent or why a rejection happened. No report can mean tracing was disabled or the capture ended before the quiet flush.
- `abba` strictly requires completed sweeps 1–12 with 11 reads/7 writes per bin and reports pooled versus paired-block RSSI deltas separately. Opposite signs do not establish a direction of change. RAW units do not establish sensitivity in dB.

Exit codes: 0 report found/check passed, 1 file error/failed ABBA, 2 no applicable RX report or invalid CLI arguments. Self-test: `python3 -B -m unittest -v`.

## Deutsch

Liest **gespeicherte UV98D1-UART-Protokolle** offline, kein Firmware-/CPS-Update und keine Aufzeichnung über die serielle Schnittstelle. Benötigt Python 3.10+. Keine Zusatzpakete, kein Netzwerk und kein Funkgerät nötig. Die Datei wird nicht verändert. Unter Windows die Datei auf `Last-RX.cmd` ziehen oder `py -3 rt880_diagnostics.py rx "Pfad\rx.bin"` ausführen, unter Linux/macOS mit `python3`. `rx example-uart.log` zeigt ein synthetisches Beispiel. `--json` erzeugt maschinenlesbare Ausgabe. Die Textausgabe ist russisch. Dateilimit: 128 KiB.

- `rx` zeigt den letzten `0x19C`-Bericht seit der letzten Startmarke. Der DTMF-Statuszähler kann sich mit angenommenen oder abgelehnten Ereignissen überschneiden. 255 ist eine Untergrenze. Die Daten enthalten DTMF- und Stationsnamenszähler, **keine numerischen MDC1200-IDs**. Anzahl der gesendeten Symbole und genaue Fehlerursache sind nicht nachweisbar. Ohne Bericht war eventuell die Aufzeichnung deaktiviert oder die nötige Pause wurde nicht erfasst.
- `abba` verlangt Durchläufe 1–12 mit 11 Lese- und 7 Schreibvorgängen pro Messpunkt und zeigt getrennte gemeinsame und blockweise RSSI-Schätzungen. Bei unterschiedlichen Vorzeichen ist die Richtung nicht bestätigt. RAW-Werte belegen keine Empfindlichkeit in dB.

Rückgabewerte: 0 Bericht gefunden/Prüfung bestanden, 1 Dateifehler/ABBA nicht bestanden, 2 kein geeigneter RX-Bericht oder ungültige Argumente. Selbsttest: `python3 -B -m unittest -v`.

## Provenance

Firmware counter layout and original frame parser: [R64 Field Menu 87db5e7](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/tree/87db5e7627f3c7f5d354ad42a877e8f61e381320), `crates/radio-runtime/src/lib.rs`, `crates/radio-runtime/src/radio_name.rs`, `firmware-diagnostic/src/main.rs` and `tools/boot-log/`. Source changes here are host-only. See MIT license. No measurements or hardware qualification are claimed.
