# R60 PRE-ALPHA · RT-880 / UV-98 Plus · CPS 0.12.0

[Полный комплект / Complete kit / Komplettpaket](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r60/R60-RT880-UV98.zip) · [Windows CPS 0.12.0](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r60/UV98-CPS-0.12.0.zip)

## Русский

- У границы диапазона автоскан VFO сохраняет выбранную частоту в сетке. Например, при 840,00625 МГц и шаге 12,5 кГц скан посещает 840,00625 и 840,01875 МГц.
- В редакторе зон CPS видно число уникальных заполненных каналов, номера повторов и ссылки на пустые каналы. Состав импортированной зоны меняется при явной правке.
- Запись настроек ждёт паузы в приёме. Экран показывает ожидание, затем результат записи.
- В диагностике конечного ID после PTT есть номер передачи и счётчик потерь. Очередь хранит восемь отчётов. Обычная прошивка выдаёт до 32 таких кадров за одно включение. Слышимость и декодирование имени через эхо-репитер ещё требуют проверки в эфире.
- CPS сохраняет профиль оператора из R60 по кабелю и включает его в персональный BIN для той же станции. Сохраняются настройки A/B, имя, MDC ID и назначения клавиш. Перед переходом **с R59.2 или более раннего выпуска** запишите нужные значения вручную. Экспорт по кабелю доступен начиная с R60. [Перенос профиля](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60/docs/OPERATOR-PROFILE.ru.md)

Выберите язык и подготовьте персональный BIN по собственной проверенной резервной копии NOR. Для повторяемой сборки используйте профиль `voice-keyer` и сверьте SHA-256 шаблона с манифестом. R60 проверена на ПК. Проверка на физической станции остаётся открытой. [Установка](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60/docs/GETTING-STARTED.ru.md) · [Сборка](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60/BUILDING.md)

## English

Automatic VFO scan stays on the selected frequency grid at band edges. CPS counts usable zone channels and identifies duplicates and empty references. Settings writes wait for idle reception. PTT ID diagnostics queue eight reports and identify each transmission and dropped reports, up to 32 frames per boot.

With R60 running, select **Firmware → Save operator settings from radio…** in CPS and follow the power-on instructions. Select a supported language template and choose **Prepare an image with operator settings…**. Use the profile and the verified NOR backup from the same radio. When upgrading from R59.2 or earlier, record your settings manually before flashing. R60 has been checked on a computer. Physical operation and end-of-transmission signalling still require radio tests. [Installation](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60/docs/GETTING-STARTED.en.md)

## Deutsch

Der VFO-Suchlauf behält am Bandrand das gewählte Frequenzraster bei. CPS zählt nutzbare Zonenkanäle und zeigt doppelte Einträge und leere Kanalplätze an. Einstellungen werden bei freiem Empfang gespeichert. Die PTT-ID-Diagnose puffert acht Berichte und protokolliert die Sendefolge und verlorene Berichte, bis zu 32 Diagnoseframes pro Einschalten.

Ab R60 lässt sich das Bedienprofil über das Kabel in CPS sichern. Zum Wiederherstellen eine unterstützte Sprachvorlage wählen und mit dem Profil und der geprüften NOR-Sicherung desselben Geräts ein persönliches Image vorbereiten. Vor dem ersten Update von R59.2 oder älter die Einstellungen von Hand notieren. R60 wurde am Rechner geprüft. Die Prüfung am Funkgerät und die Messung der Endkennung über einen Repeater stehen aus. [Installation](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r60/docs/GETTING-STARTED.de.md)
