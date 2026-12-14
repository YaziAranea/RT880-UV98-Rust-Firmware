# Werksfirmware wiederherstellen

[Projektstartseite](../README.de.md) · [English](RECOVERY.en.md) · [Русский](RECOVERY.ru.md)

[Erstinstallation von R65 ab Werksfirmware](GETTING-STARTED.de.md) · [Update mit Einstellungen](UPDATING.de.md)

Die Werksanwendung des Mikrocontrollers wird über den Bootloader wiederhergestellt. Startet das Funkgerät nach dem Schreiben von R65 nicht, das geprüfte Image für die eigene Platine verwenden. Das vorherige Schreibprotokoll aufbewahren.

Das Projekt befindet sich weiterhin in der Pre-Alpha-Phase. **Dieser Build wurde nicht am Funkgerät getestet.** Vor dem Update das persönliche Image sichern, das auf dem eigenen Funkgerät funktioniert hat. [Vorherige Version: R64](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · Archiv: [R63](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63)

## Werks-BIN 1.16

[Werks-BIN 1.16 herunterladen](https://raw.githubusercontent.com/nicsure/RT880-FlasherX/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin) · [Archiv von nicsure](https://github.com/nicsure/RT880-FlasherX/blob/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin)

Die Datei ist **251904 Byte** groß. SHA-256

```text
eaef215cc7084dcd94281bbffb7ab6e2dd1e79ce135f01c90e3dbc691dd16bfc
```

Die Datei mit dem Namen `RT-880_Upgrade_V1_16_250915.bin` im Ordner `recovery` neben `UV98-CPS.exe` ablegen; den Ordner bei Bedarf anlegen. **Werks-BIN 1.16 speichern…** kann dann eine separate Kopie erzeugen; CPS prüft den SHA. Die Original-BIN kann auch direkt auf der Firmware-Seite ausgewählt werden. Keine andere Version nur auf diesen Dateinamen umbenennen.

## Über den Bootloader schreiben

1. Die Hardware-Revision und ihre Kompatibilität mit 1.16 bestätigen. Für eine andere Revision Verfahren und passende Datei vorher beim Hersteller erfragen. Bei Unklarheiten vor dem Schreiben anhalten und [ein GitHub-Issue öffnen](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/issues/new).
2. Die ursprünglichen Sicherungen behalten. Werks-CPS und Radio Tuning Software schließen. In UV98-CPS **Firmware → BIN auswählen…** öffnen und die geprüfte Werks-BIN 1.16 wählen. CPS prüft den SHA-256-Wert.
3. Funkgerät ausschalten, **obere PTT** halten, einschalten und die Taste nach 2–3 Sekunden loslassen. Beim untersuchten Funkgerät ist der Bildschirm im Bootloader schwarz und die LED grün.
4. Den COM-Port des Kabels auswählen, den Bootloader-Modus bestätigen und **Firmware schreiben** einmal anklicken. Auf **246/246 Blöcke und die Abschlussmeldung** warten. Während des Schreibens das Gerät eingeschaltet lassen, das Kabel nicht abziehen und CPS geöffnet lassen.
5. Für 3 Sekunden ausschalten und ohne PTT starten. Werksversion, Kanäle und Empfang prüfen. Das Schreibprotokoll aufbewahren.

Beim untersuchten Gerät überschreibt das Schreiben der MCU-Anwendung nicht die externen Kanäle und Kalibrierungen. **Eine Neuinstallation der Originalfirmware repariert keinen bereits beschädigten NOR-Speicher.** Unsere CPS schreibt derzeit weder einen rohen 4-MiB-Dump noch einen Kalibrierungsblock zurück ins Funkgerät. Dafür ist ein gesonderter Wiederherstellungsplan mit den eigenen gesicherten Dateien erforderlich; diese niemals als MCU-Firmwaredatei auswählen.

## Bei Fehlern

| Problem | Nächster Schritt |
|---|---|
| COM-Port belegt oder nicht verfügbar | Alle CPS-Programme schließen. USB-Stecker des Kabels neu verbinden, Liste aktualisieren und den tatsächlichen Port wählen. |
| Lesen fehlgeschlagen | Normalen Start der Originalfirmware prüfen. In einen neuen Ordner erneut lesen; vorherigen Mitschnitt behalten. |
| Schreiben unterbrochen | Protokoll behalten. Bootloader erneut starten und die passende vollständige BIN schreiben. Nach Beginn des Löschens kann der normale Start bis zum erfolgreichen Schreiben ausfallen. |
| Neues Image startet nicht | Bekannte passende Originalfirmware über den Loader wiederherstellen. NOR nicht löschen und Kalibrierungen nicht wahllos verändern. |
| Bootloader erscheint nicht | Anhalten und Modell, Version, Schritte und Protokoll melden. Keine beliebigen BIN-Dateien ausprobieren. |
