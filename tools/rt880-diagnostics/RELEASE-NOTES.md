## Русский

Отдельная офлайн-утилита для уже сохранённых UART-журналов RT‑880. **Не прошивка:** BIN, CPS и стабильный R64 не менялись. Подключать рацию не нужно.

- «Последний приём»: восемь счётчиков DTMF и имени станции, пометка о несущей. Без отчёта не делает вывод о приёме. Числовые ID MDC1200 не декодирует.
- ABBA: принимает только проходы 1–12 без пропусков и 11 чтений / 7 записей на точку; общую и поблочную разницу RSSI показывает отдельно. Это не измерение чувствительности в дБ.
- Распакуйте ZIP. На Windows перетащите сохранённый журнал на `Last-RX.cmd`, либо запустите `py -3 rt880_diagnostics.py rx rx.bin`. Нужен Python 3.10+; сеть и дополнительные пакеты не нужны. В комплекте синтетический пример и инструкция на трёх языках.
- 17/17 тестов из распакованного ZIP прошли на Linux. Windows-ярлык и физическая рация не проверялись.

## English

Separate offline reader for saved RT‑880 UART logs. **Not firmware:** no BIN, CPS or stable R64 changes. The radio need not be connected. It reports eight DTMF/station-name counters without guessing what was received when a report is missing. Numeric MDC1200 IDs are outside its scope. Strict ABBA requires sweeps 1–12 and 11 reads/7 writes per bin; pooled and paired-block RSSI are separate and do not establish sensitivity in dB. Extract the ZIP, then run `python3 rt880_diagnostics.py rx rx.bin` (Python 3.10+). On Windows you can drop the log onto `Last-RX.cmd`. All 17 tests passed on Linux from the extracted ZIP. The Windows launcher and radio hardware were not tested.

## Deutsch

Separates Offline-Werkzeug für gespeicherte RT‑880-UART-Protokolle. **Keine Firmware:** BIN, CPS und das stabile R64 bleiben unverändert. Es braucht kein angeschlossenes Funkgerät. Acht DTMF-/Stationsnamenszähler zeigen vorhandene Daten an; fehlende Berichte erlauben keine Aussage zum Empfang. Numerische MDC1200-IDs sind nicht enthalten. Die ABBA-Prüfung verlangt Durchläufe 1–12 mit 11 Lese- und 7 Schreibvorgängen pro Messpunkt; die beiden RSSI-Auswertungen belegen keine Empfindlichkeit in dB. ZIP entpacken und `python3 rt880_diagnostics.py rx rx.bin` ausführen (Python 3.10+); unter Windows alternativ das Protokoll auf `Last-RX.cmd` ziehen. Alle 17 Tests im entpackten ZIP liefen unter Linux erfolgreich. Windows-Starter und Funkgerät wurden nicht getestet.

**ZIP SHA-256:** `b96ade940089c1a816ba92b5888b23529d4b768438425742d47ebf043a2e9f6f`.
