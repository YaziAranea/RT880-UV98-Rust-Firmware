![UV98 Rust-Firmware — Deutsch, English, Русский](docs/images/project-banner.svg)

[English](README.md) · **Deutsch** · [Русский](README.ru.md)

<table>
<tr>
<td width="33%" valign="top"><a href="docs/GETTING-STARTED.de.md"><strong>🟩 Erstinstallation</strong></a><br>Werksfirmware → R63. Ein ZIP mit CPS und Firmware, dazu eine bebilderte Anleitung.</td>
<td width="33%" valign="top"><a href="docs/UPDATING.de.md"><strong>🟦 Update mit Einstellungen</strong></a><br>Rust-Firmware schon installiert? Bedienprofil sichern und in das neue Image übernehmen.</td>
<td width="33%" valign="top"><a href="docs/RECOVERY.de.md"><strong>🟥 Zurück zur Werksfirmware</strong></a><br>Passende Werks-BIN auswählen und die Originalanwendung wiederherstellen.</td>
</tr>
</table>

# Alternative Firmware für Radtel RT-880 und iRadio UV-98 Plus

Die quelloffene Rust-Firmware für Radtel RT-880 (RT880) und iRadio UV-98 Plus (UV98 Plus) bietet unabhängige A/B-Einstellungen, einen Kanalsuchlauf mit Prioritätskanal, eine farbige Spektrumanzeige und Werkzeuge für den Kurzwellenempfang. Mit der Windows-CPS lassen sich die Funkgerätdaten sichern und ein Firmware-Abbild mit der werkseitigen Kalibrierung erstellen.

> Vor dem Schreiben die Kompatibilität der AT32F423-Platine bestätigen. Ein Fehler beim Flashen kann das Gerät unbrauchbar machen. Nutzung auf eigenes Risiko und ohne Gewähr. Siehe [Lizenz](LICENSE).


[R64 · aktuelle Version · Windows-CPS 0.14.2](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · [R64 UI und DSB · experimentelle Vorabversion](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64-ui-dsb)

[R63 mit Windows-CPS 0.14.1](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63) · [Versionshinweise](RELEASE-NOTES-R63.md#deutsch)

## Neuer Startbildschirm

In der Vorabversion markiert Bernstein das ausgewählte A/B-Feld. Grün (RX) und Rot (TX) zeigen unabhängig davon, welches Feld empfängt oder sendet. Empfangene DTMF-Zeichen und Funkgerätenamen stehen in der Kopfzeile, ohne Frequenzen oder Pegelanzeigen zu verdecken. Der experimentelle DSB-Modus ist nur für den Empfang vorgesehen.

<table>
<tr>
<td align="center"><img src="docs/images/r64-ui/ru-sim-dtmf.png" width="216" alt="A ausgewählt, Empfang auf B und DTMF in der Kopfzeile"><br><b>A ausgewählt, Empfang auf B</b></td>
<td align="center"><img src="docs/images/r64-ui/ru-sim-tx-b.png" width="216" alt="Rote TX-Markierung auf B bei weiterhin ausgewähltem A"><br><b>Senden auf B (simuliert)</b></td>
<td align="center"><img src="docs/images/r64-ui/ru-sim-battery.png" width="216" alt="Empfang und beide Frequenzen bleiben neben der Akkuwarnung sichtbar"><br><b>Niedriger Akkustand und Eingabewarnung</b></td>
</tr>
</table>

*Russischsprachige Ansichten aus dem PC-Simulator mit Beispieldaten, keine Fotos des Funkgeräts oder Messergebnisse.* [Alle sechs simulierten Ansichten](docs/images/r64-ui/README.md)

Auf einem RT-880 sank die mediane Zeichenzeit für denselben Spektrumgraphen mit 81 Messpunkten von 28,91 ms in R62 auf 25,17 ms in R63 (−12,95 %). Die Messung erfasste nur die Darstellung eines festen Datensatzes.

R62 Performance behält den Takt von 150 MHz bei. Der Wasserfall überspringt unveränderte Streifen. Für die Markierung wird nur ein schmaler Bereich aktualisiert. Beim wiederholten Testdurchlauf sank die Datenmenge zum Display von 38.074 auf 5.177 Byte. Bei gleichbleibendem Signal benötigte die Markierung 129 statt 7.713 Byte. [Versionshinweise](RELEASE-NOTES-R62.md#deutsch)

## Windows-CPS 0.14.1

In CPS 0.14.1 unter **Firmware → Spektrum und Langdruck…** die exportierte `.uv98profile`-Datei öffnen. Hier lassen sich das Spektrum, die Zifferntasten 0–9 mit CTCSS/DCS-Suche und CTCSS-Sendetonwahl im VFO sowie die Sprachtaste einstellen.

Wählen Sie in der Symbolleiste unter **Язык / Language / Sprache** zwischen **Русский**, **English** und **Deutsch**. Alle acht Reiter und bereits angezeigte Statusmeldungen wechseln sofort die Sprache. Ungespeicherte Änderungen bleiben erhalten. CPS speichert die Sprachwahl im Windows-Benutzerprofil. Titel und Filter der Dateidialoge folgen der CPS-Sprache. Die Standardschaltflächen folgen der Windows-Sprache.

ZIP entpacken und `libunwind.dll` neben `UV98-CPS.exe` belassen. Unter **Firmware → BIN auswählen…** lässt sich eine kompatible Anwendungs-BIN mit Kalibrierprofil direkt öffnen. CPS prüft Struktur und Dateiintegrität. Herkunft der Version und Platinenrevision separat prüfen. Die Personalisierung speichert die persönliche BIN, eine Kopie der Quell-BIN und einen Katalog mit Herkunftsdaten. [CPS-Quellcode](apps/cps/)

![Kanaleditor der CPS 0.7.0 auf Deutsch](docs/images/cps-0.7.0/de-channels.png)

*Historische Ansicht der CPS 0.7.0, mit egui und simulierten Daten gerendert.*

## Weitere Ansichten aus R42

<table>
<tr>
<td align="center"><img src="docs/images/r42/de-home.png" width="240" alt="Deutsche A/B-Frequenzanzeige mit Signalpegeln"><br><b>Kanäle und VFOs A/B</b></td>
<td align="center"><img src="docs/images/r42/de-spectrum.png" width="240" alt="Farbiges Frequenzspektrum mit Wasserfall"><br><b>Spektrum und Wasserfall</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/de-hf.png" width="240" alt="Kurzwellenempfänger mit RSSI-Wasserfall"><br><b>Kurzwellenfunktionen</b></td>
<td align="center"><img src="docs/images/r42/de-menu.png" width="240" alt="Deutsches Funkgerätemenü"><br><b>Deutsches Menü in R42</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/de-tx-b.png" width="240" alt="Roter TX-Rahmen auf VFO B bei ausgewähltem VFO A"><br><b>PTT B bei Auswahl von A</b></td>
<td align="center"><img src="docs/images/r42/de-battery-low.png" width="240" alt="Anzeige für einen niedrigen Akkustand"><br><b>Niedriger Akkustand</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/de-cb-grid.png" width="240" alt="CB-Raster mit 40 Kanälen und ausgewähltem Kanal 15 AM"><br><b>CB-Kanalraster</b></td>
<td align="center"><img src="docs/images/r42/de-mdc.png" width="240" alt="Numerische MDC1200-Einstellungen für VFO B"><br><b>MDC1200</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/de-dtmf-rx.png" width="240" alt="DTMF-Empfang"><br><b>DTMF-Empfang</b></td>
<td align="center"><img src="docs/images/r42/de-radio-name.png" width="240" alt="Namenseingabe in R42"><br><b>Funkgerätename eingeben</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/de-radio-name-rx.png" width="240" alt="Nach PTT empfangener Funkgerätename"><br><b>Empfangener Name</b></td>
<td align="center"><img src="docs/images/r42/de-cb-tx-a.png" width="240" alt="CB-Sendeanzeige für VFO A"><br><b>CB TX über A</b></td>
</tr>
</table>

*R42-Bildschirmansichten aus dem Rust-Renderer. Signale und Messwerte sind simuliert.*

## Funktionen in R42

- **Funkgerätename nach PTT.** Unter **SYSTEM / TX** den **FUNKGERÄTENAMEN** eingeben und **NAME NACH PTT** einschalten. Das Gerät kann bis zu 16 lateinische Großbuchstaben, Ziffern und Leerzeichen im Roger-Format der Originalfirmware RT880 1.16 senden. [Name eingeben und speichern](docs/GETTING-STARTED.de.md#funkgerätename-nach-ptt)
- **Leistungsanzeige.** Ein großes rotes **L**, gelbes **M** oder grünes **H** zeigt die gewählte Leistungsstufe des sendenden VFOs, auch wenn B sendet und A ausgewählt ist.

- **CB-Kanalraster.** Für VFO A stehen 40 Kanäle zur Wahl. Beim ersten Öffnen ist Kanal 15 AM auf 27,135 MHz im CEPT-Raster ausgewählt. Mit `#` zum 0er-Raster wechseln. Eine lange Zifferntaste kann das Raster öffnen. Dort EXIT gedrückt halten, um die vorherige Einstellung von A wiederherzustellen. Im CB-Raster von VFO A empfängt AM auf der Kanalfrequenz. Beim Drücken der PTT sendet das Gerät experimentell in Schmalband-FM 2 kHz höher. Auf CEPT-Kanal 15 liegt RX bei 27,135 MHz und TX bei 27,137 MHz. [CB-Bedienung](docs/GETTING-STARTED.de.md#cb-kanalraster)
- **Menü und A/B-Anzeige.** Der ausgewählte Menüpunkt ist flächig hinterlegt. Ein grüner Rahmen markiert das empfangende A/B-Feld. Beim Senden hat der rote Rahmen Vorrang. Der obere RX-Streifen entfällt.
- **DTMF-Empfang.** Beim normalen FM-Empfang mit geöffnetem Audioweg zeigt der Startbildschirm bis zu 16 BK4819-DTMF-Zeichen an. Das Fenster schließt drei Sekunden nach dem letzten Zeichen. In AM, Spektrum, Kurzwelle und Crossband bleibt der Decoder aus. DTMF über die Tastatur bei gedrückter PTT bleibt verfügbar. Select V, ZVEI und CCIR wurden entfernt.
- **Numerisches MDC1200.** Für A und B lassen sich UNIT ID und Sendezeitpunkt getrennt einstellen. Der sendende VFO braucht eine gültige ID. Ein eingetragener und aktivierter Roger-Name belegt das Sendeende. Die numerische ID am Sendeanfang folgt ihrer eigenen Einstellung. [Numerisches MDC1200 einstellen](docs/GETTING-STARTED.de.md#numerisches-mdc1200)
- **Kurzwellen-AM.** Beim Hören über Si4732 bleibt die Frequenz beim Wechsel des 6-, 3- oder 1-kHz-Filters und von Soft Mute erhalten. Der Wasserfall durchläuft 8, 16 oder 32 Frequenzen (Standard: 8; kurze #-Taste im Überblick) und zeichnet geänderte Zeilen neu.
- **Empfang nach PTT.** Nach dem Loslassen der PTT hat das Einrichten des Empfangs Vorrang. Ob dadurch eine kurze Relaisantwort vollständig zu hören ist, muss am Funkgerät geprüft werden.

[R42-Hinweise (Russisch)](R42-NOTES-RU.txt) · [PA5-Test mit separater RX-only-Firmware (Russisch)](research/r42/PA5-TEST-RU.txt)

## Funktionen

| Bereich | Enthaltene Funktionen |
|---|---|
| Funkbetrieb | Unabhängige Kanal-/VFO-Einstellungen für A/B, Zonen, Relaisablage, CTCSS/DCS-Anzeigen, segmentierte S-Meter und belegbare Tasten. |
| Signalsuche | Frequenzsuche, Zonenscan mit Prioritätskanal, vorübergehendes Überspringen, CTCSS/DCS-Empfangstonsuche und farbiger Spektrum-Wasserfall. |
| Kurzwelle | Si4732 mit AM/USB/LSB/CW-Bedienung, Band- und Schrittwahl, sequenziellem RSSI-Wasserfall, AM-Filtern und Soft Mute. |
| Signalisierung | Funkgerätename nach PTT, numerische MDC1200-PTT-ID, DTMF-Empfang in FM, drei DTMF-Speicher und 1750-Hz-Ton. |
| Navigation | GPS, APRS-Empfangsverlauf, manuelle und zuschaltbare automatische GPS-Baken auf Platinen mit C-BUS/CMX868. |
| Windows-CPS | Kanal- und Zonenbearbeitung, Kalibrierungs-/NOR-Sicherungen, GPS/APRS-Dateieinstellungen, BIN-Prüfung und Flashen über den originalen Bootloader. |
| Sprachen | Separate Firmware-BINs für RU, EN und DE. Die Sprache wird vor dem Flashen gewählt. CPS besitzt eine eigene Sprachauswahl. |

Der originale Modus „800 MHz“ beginnt bei **840 MHz**. Die Vorgabe wählt 850,000 MHz.

## Downloads für die manuelle Vorbereitung

Die ursprünglichen R63-BINs sind Vorlagen zur Personalisierung aus dem Abbild des eigenen Funkgeräts. Für die Erstinstallation steht das komplette ZIP in der Schritt-für-Schritt-Anleitung.

[Русский](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-r63-ru.bin) · [English](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-r63-en.bin) · [Deutsch](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-r63-de.bin)

[R63-Komplettpaket für Windows (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/R63-RT880-UV98.zip) · [Nur Windows-CPS 0.14.1 (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-CPS-0.14.1.zip) · [PA5-Empfangsdiagnose (ZIP, Russisch)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r54/R54-PA5-RX-only.zip) · [Vorherige R62-Version](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r62)

Die [Erstinstallation](docs/GETTING-STARTED.de.md) erklärt die Platinenprüfung, die zwei NOR-Lesedurchläufe und die Erstellung eines persönlichen Images. Für die Übernahme des internen Journals siehe [Update mit Einstellungen](docs/UPDATING.de.md).

## Aktuelle Grenzen

Die Prüfungen am Rechner und im Cortex-M4-Modell decken LCD-Ausgabe, Suchlaufsteuerung und die Modulationswahl im Spektrum ab. Reaktionszeit, Empfang und Relaisverzögerung am Funkgerät prüfen. [Versionshistorie R53](RELEASE-NOTES-R53.md) · [Prüfergebnisse R54 (Russisch)](AUDIT-R54.ru.md)

- Dual Watch hört A/B abwechselnd ab. Gleichzeitige Audiowiedergabe beider BK4819-Empfänger ist nicht implementiert.
- Der KW-Wasserfall stimmt den einzigen Si4732 nacheinander ab und unterbricht dabei die Audiowiedergabe. Er ist keine FFT.
- APRS-Empfang, die manuelle und die zuschaltbare automatische Bake nutzen das unterstützte C-BUS/CMX868-Modem.
- AM-Filter und Soft Mute sind vorhanden; allgemeine Sprachrauschunterdrückung NR/NB für den Haupt-BK4819 ist nicht implementiert.
- Das interne Journal speichert A/B-Positionen und -Einstellungen, Leistung, MDC1200, Sendezeitlimit, Beleuchtung, GPS, Tastenbelegungen und die weiteren im Leitfaden aufgeführten Einstellungen. Gespeicherte Werte bleiben beim normalen Aus- und Einschalten erhalten. Ein vollständiges Firmware-Update löscht das Journal. [Einstellungen speichern](docs/GETTING-STARTED.de.md#einstellungen-speichern) Beim Umstieg von R59.2 die gewünschten Einstellungen vor dem Flashen von Hand notieren. Ab R60 kann CPS das Bedienerprofil vor dem nächsten Update sichern und in ein neues persönliches Image für dasselbe Funkgerät übernehmen.

## Quellcode und Entwicklung

[Thumb-2-Assembler im Überblick](docs/ASSEMBLY.md) · Register, Stack, Statusflags und Prüfungen (Englisch).

| Verzeichnis | Inhalt |
|---|---|
| [`firmware-diagnostic/`](firmware-diagnostic/) | Ausführbare Firmware und Hauptschleife. |
| [`crates/`](crates/) | Treiber, Kalibrierungsauswertung, HF-Laufzeit, UI und Signalisierung. |
| [`apps/cps/`](apps/cps/) | Quellcode der Windows-CPS. |
| [`apps/handheld-image-sim/`](apps/handheld-image-sim/) | Bildschirmsimulator mit gemeinsamem Renderer. |
| [`research/`](research/) | Hardwarebelege und Protokollanalysen. |

[Build-Anleitung](BUILDING.md) · [Mitmachen](CONTRIBUTING.md) · [Projektübergabe nach R37](HANDOFF-R37.md) · [Anforderungen und Beobachtungen](FEATURES-NEXT-RU.txt) · [Firmware-Module (Russisch)](docs/FIRMWARE-MODULES.ru.md) · [Private Eingabedaten](PRIVATE-INPUTS.md)

Persönliche Kalibrierungsblöcke, NOR-Dumps und Codeplugs gehören nicht ins Repository. Einige Prüfungen benötigen originale private Testdaten; Einzelheiten stehen in der Build-Anleitung. Eigener Projektcode und Dokumentation stehen unter der [MIT-Lizenz](LICENSE); fremde Dateien behalten ihre [eigenen Lizenzen und Herkunftsangaben](THIRD-PARTY-NOTICES.md).

Für einen nachvollziehbaren Fehlerbericht bitte Version und BIN-Hash, Geräte-/Platineninformationen, genaue Schritte sowie erwartetes und tatsächliches Verhalten angeben. Ein Foto des betroffenen Bildschirms hilft. Keine vollständigen NOR-Dumps, privaten Codeplugs oder Standortprotokolle in öffentliche Issues hochladen.
