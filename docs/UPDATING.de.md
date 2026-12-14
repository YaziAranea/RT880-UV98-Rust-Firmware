# Update auf R65 mit Einstellungen

[Projektstartseite](../README.de.md) · [English](UPDATING.en.md) · [Русский](UPDATING.ru.md)

[Erstinstallation von R65 ab Werksfirmware](GETTING-STARTED.de.md) · [Zurück zur Werksfirmware](RECOVERY.de.md)

R65 ist die aktuelle stabile Version (Latest). Das Projekt befindet sich weiterhin in der Pre-Alpha-Phase. **Dieser Build wurde nicht am Funkgerät getestet.**

[Vorherige Version: R64](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · Archiv: [R63](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63)

Für den Wechsel von R64 auf R65 das Bedienprofil exportieren und die personalisierte R65-BIN schreiben. CPS 0.15.0 aus dem R65-Paket verwenden.

Das [R65-Komplettpaket für Windows (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/R65-RT880-UV98.zip) herunterladen und entpacken. `UV98-CPS.exe` starten und `libunwind.dll` im selben Ordner belassen. Das geprüfte vollständige 4-MiB-NOR-Abbild desselben Funkgeräts mit `manifest.json` und die passende Werks-BIN zur Wiederherstellung bereithalten.

**Update auf eine andere Rust-Version?** Der Erstinstallationsassistent in CPS 0.15.0 prüft nur die drei R65-Vorlagen anhand ihrer SHA-256-Werte. Ist Rust bereits installiert und unterstützt die neue Version diese CPS, den Assistenten überspringen. SHA-256 der gewählten RU/EN/DE-Vorlage mit der Prüfsumme des neuen Releases vergleichen und in den Schritten 1–4 dessen BIN statt R65 verwenden. Bedienprofil und vollständige Sicherung müssen von diesem Funkgerät stammen. Die Vorlage nie direkt schreiben: Um Einstellungen zu behalten, die persönliche BIN mit eingebettetem Bedienprofil verwenden. Bei unbestätigter Versions- oder Platinenkompatibilität nicht schreiben.

## Bedienprofil exportieren und neues Image schreiben

1. Änderungen im Menü abschließen. Zum Speichern der A/B-Positionen das Funkgerät mindestens eine Sekunde auf der Hauptanzeige lassen, ohne Suchlauf, Signalempfang oder Tastendruck.
2. Im Reiter **Firmware** den COM-Port des Kabels auswählen, **Bedienprofil vom Funkgerät speichern…** anklicken und eine neue `.uv98profile`-Datei wählen. Sobald CPS wartet, das Funkgerät ausschalten. **EXIT** halten und ohne PTT oder Seitentasten wieder einschalten. **EXIT** loslassen, wenn CPS die Speicherung meldet. Das Einlesen kann bis zu 45 Sekunden dauern.
3. **BIN auswählen…** anklicken und `firmware/UV98-r65-de.bin` oder die Vorlage für die gewünschte Sprache öffnen. **Image mit Bedienprofil vorbereiten…** anklicken, die `.uv98profile`, die `manifest.json` des vollständigen Abbilds und einen Zielordner auswählen. Auf die Meldung **Das Bedienprofil ist in der BIN enthalten.** achten. Den gesamten Satz mit `UV98-personal.bin`, Quell-BIN, Katalog und Profilkopie aufbewahren.
4. Die ausgewählte persönliche BIN [über den Bootloader schreiben](GETTING-STARTED.de.md#5-ein-kompatibles-image-installieren). Nach **246/246 Blöcken und der Abschlussmeldung** das Funkgerät normal starten. **R65**, A/B, Kanäle, Empfang und einige übernommene Einstellungen prüfen. Das Schreibprotokoll aufbewahren.

## Wo liegt `manifest.json`?

CPS erstellt die Datei nach zwei übereinstimmenden Lesedurchläufen in einem Ordner `UV98-read-…`. Das vollständige 4-MiB-NOR-Abbild von vor der Erstinstallation öffnen. Bei manueller Sicherung stammt es aus **Sicherungen → Einstellungsspeicher lesen (4 MiB)**. Das Manifest und die zugehörigen Dateien zusammen behalten. Falls kein geprüftes Abbild des eigenen Geräts vorliegt oder CPS das alte ablehnt, vor dem Schreiben anhalten. Siehe [vollständiges Abbild erstellen](GETTING-STARTED.de.md#2-speicher-lesen-und-prüfen) und [Hilfe bei Unklarheiten](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/issues/new).

## Was das Profil übernimmt

Das Profil enthält die gespeicherten Einstellungen des internen Journals. Kanäle und Werkskalibrierung liegen getrennt im externen NOR-Speicher. Die Sprachaufnahme gehört nicht zum Profil. Beim vollständigen Schreiben der BIN wird das Journal gelöscht. Zum Wiederherstellen eine persönliche BIN mit integriertem Profil verwenden. R59.2 und ältere Versionen bieten keinen Export. Gewünschte Werte vor dem Update von Hand notieren und nach der Installation erneut eingeben.

Für Spektrum, Langdruck, Sprachtaste und Beleuchtung unter **Firmware → Spektrum, Tasten, Beleuchtung…** die exportierte `.uv98profile` öffnen. Über **Kopie speichern…** ein separates Profil sichern oder Änderungen mit **BIN erstellen…**, der ursprünglichen R65-BIN und dem geprüften Abbild anwenden. Für R60-96 das ursprüngliche kompatible Profil verwenden oder zuvor die Belegungen für die CTCSS/DCS-Empfangstonsuche und die CTCSS-Sendetonwahl im VFO entfernen.
