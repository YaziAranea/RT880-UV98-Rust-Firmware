# Erstinstallation von R65 ab Werksfirmware

[Projektstartseite](../README.de.md) · [English](GETTING-STARTED.en.md) · [Русский](GETTING-STARTED.ru.md)

[Update mit Einstellungen](UPDATING.de.md) · [Zurück zur Werksfirmware](RECOVERY.de.md)

R65 ist die aktuelle stabile Version (Latest). Das Projekt befindet sich weiterhin in der Pre-Alpha-Phase. **Dieser Build wurde nicht am Funkgerät getestet.**

Bei Spektrumdurchläufen wartet die Software mindestens 10 µs pro Phase des BK4819-Busses. [Vorherige Version: R64](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · Archiv: [R63](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63)

Das [**R65-Komplettpaket für Windows (ZIP)**](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/R65-RT880-UV98.zip) herunterladen. Es enthält CPS 0.15.0 und die Firmware in allen drei Sprachen. Das gesamte Archiv entpacken. `UV98-CPS.exe` starten und `libunwind.dll` im selben Ordner belassen. Oben **Deutsch** und dann **Erstinstallation** wählen.

Die Assistentenbilder zeigen Beispieldaten aus CPS 0.14.0 und können noch R62 anzeigen. Für die Installation gelten die R65-Dateinamen in dieser Anleitung.

> Die Firmware ist für die untersuchte **AT32F423**-Platinenrevision vorgesehen. Ein Fehler beim Flashen kann das Funkgerät unbrauchbar machen. Nutzung auf eigenes Risiko und ohne Gewähr. Siehe [Lizenz](../LICENSE).

## 1. Platine prüfen und Wiederherstellung vorbereiten

Platinenrevision und Mikrocontroller-Aufdruck mit bestätigten Angaben für diese Revision abgleichen. Wenn die Dokumentation die Platine nicht eindeutig nennt, beim Händler oder Hersteller nachfragen. Modellname RT-880 / UV-98 Plus, Werksversion und erfolgreiches Auslesen über das Kabel reichen für die Freigabe nicht aus. Bei Unklarheiten vor dem Schreiben anhalten und [ein GitHub-Issue öffnen](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/issues/new). Modell, Werksversion und Platinenaufdruck angeben oder ein bereits vorhandenes Foto der Platine beifügen. Persönliche Speicherabbilder und Kanaldateien privat halten.

Akku laden, Kabel anschließen und das Funkgerät ohne PTT normal einschalten. Mit der **Werks-CPS** des Herstellers Kanäle und Einstellungen in einer ursprünglichen `.880dmf`- oder `.98pdmf`-Datei sichern. Die gespeicherte Datei zur Kontrolle öffnen. Danach Werks-CPS und Radio Tuning Software schließen. Für Speicherabbild, Vorbereitung und Schreiben von R65 dient **UV98-CPS** aus dem ZIP.

Die Kompatibilität der Werksversion 1.16 mit der eigenen Revision prüfen. [Werks-BIN 1.16 nach der Wiederherstellungsanleitung beziehen und prüfen](RECOVERY.de.md#werks-bin-116). Im Assistenten **Werks-BIN prüfen…** anklicken und die Datei auswählen. Kompatibilität und Kanalsicherung bestätigen, dann **Weiter** anklicken.

![Prüfung der Kompatibilität, der Werks-BIN und der Kanalsicherung](images/setup-de-1.png)

*Beispielansicht des Assistenten mit Demonstrationsdaten. Prüfung der Kompatibilität, der Werks-BIN und der Kanalsicherung.*

## 2. Speicher lesen und prüfen

Das Funkgerät muss die normale Frequenz- oder Kanalanzeige zeigen. Nach der Werks-CPS das Gerät für 3 Sekunden ausschalten und ohne PTT wieder einschalten. Im Assistenten **Ports suchen** anklicken, den COM-Port des Kabels auswählen und über **Sicherungsordner…** einen Ordner angeben. Bestätigen, dass das Funkgerät ohne PTT gestartet und die Werks-CPS geschlossen ist. **Lesen und prüfen** anklicken und zwei übereinstimmende Lesedurchläufe von jeweils 4 MiB abwarten. Währenddessen das Kabel angeschlossen lassen und das Gerät nicht bedienen.

Bei Erfolg erstellt CPS einen Ordner `UV98-read-…` mit der Datei `manifest.json` und übernimmt dieses Manifest automatisch in den nächsten Schritt. Den gesamten Ordner aufbewahren. Für manuelle Vorbereitung oder Updates die `manifest.json` aus dem vollständigen Abbild desselben Funkgeräts auswählen. Bei Lesefehlern oder Abweichungen zuerst die Ursache beheben und in einem separaten Ordner neu lesen.

![Kabel und Sicherungsordner auswählen, danach zwei übereinstimmende Lesedurchläufe](images/setup-de-2.png)

*Beispielansicht des Assistenten mit Demonstrationsdaten. Kabel und Sicherungsordner auswählen, danach zwei übereinstimmende Lesedurchläufe.*

## 3. Persönliches Image vorbereiten

Die Sprache für das Menü des Funkgeräts auswählen. Der Assistent bietet die passende Vorlage aus dem Komplettpaket an. Fehlt sie, unter **BIN wählen…** die ursprüngliche R65-BIN für diese Sprache öffnen. Die CPS-Sprache lässt sich separat einstellen.

Den kompletten Sicherungsordner, die Datei aus der Werks-CPS und die geprüfte Werks-BIN auf ein anderes Laufwerk oder in ein geschütztes Archiv kopieren. Die zweite Kopie bestätigen. **Image erstellen** anklicken. CPS erzeugt im gewählten Ordner neben dem Abbild einen Satz mit `UV98-personal.bin` und öffnet den Schreibschritt. Den ganzen Satz aufbewahren. CPS bindet das Image anhand der Werkskalibrierung aus dem Abbild an das Funkgerät.

![Sprache wählen und ein persönliches Image aus dem eigenen Abbild erstellen](images/setup-de-3.png)

*Beispielansicht des Assistenten mit Demonstrationsdaten. Sprache wählen und ein persönliches Image aus dem eigenen Abbild erstellen.*

## 4. Image schreiben und Start prüfen

**Dasselbe Funkgerät am selben Kabel lassen. Der Bootloader kann das Gerät vor dem Löschen nicht identifizieren.**

1. Das Funkgerät am Drehknopf ausschalten. Die **obere PTT** gedrückt halten, das Gerät einschalten und die Taste nach 2–3 Sekunden loslassen. Beim geprüften Funkgerät zeigt der Bootloader einen schwarzen Bildschirm und eine grüne LED.
2. Denselben COM-Port beibehalten. Den Bootloader-Modus bestätigen und **Firmware schreiben** einmal anklicken.
3. Auf **246/246 Blöcke und die Abschlussmeldung** warten. Das Funkgerät eingeschaltet lassen, das Kabel nicht abziehen und CPS geöffnet lassen.
4. Für 3 Sekunden ausschalten und ohne PTT wieder einschalten. Anzeige, Tasten, Kanäle und Empfang prüfen. Unter **SYSTEM / GPS → ÜBER FIRMWARE** sollte **R65** stehen. Das Schreibprotokoll aufbewahren. Bei einem Fehler siehe [Wiederherstellung](RECOVERY.de.md).

![Bootloader bestätigen und das persönliche Image schreiben](images/setup-de-4.png)

*Beispielansicht des Assistenten mit Demonstrationsdaten. Bootloader bestätigen und das persönliche Image schreiben.*

## Manuelle Vorgänge und Hinweise zu R65

Die folgenden Abschnitte beschreiben einzelne Arbeitsschritte in den CPS-Reitern. Für die Personalisierung im Assistenten genügt das vollständige NOR-Abbild mit zwei übereinstimmenden Lesedurchläufen. Die zusätzlichen Vorgänge sichern Kalibrierung und Einzelsektionen für die Diagnose.

### 1. Funkgerät und Ordner vorbereiten

1. Akku laden. Das Programmierkabel mit Computer und Funkgerät verbinden.
2. Das Gerät **normal, ohne gedrückte PTT** einschalten. Die originale Kanal-/Frequenzanzeige muss erscheinen. Ein schwarzer Bildschirm mit grüner LED bedeutet Bootloader; dieser Modus eignet sich nicht zum Auslesen der Sicherung.
3. Mit der originalen CPS für das eigene Modell das Gerät auslesen und die ursprüngliche `.880dmf`- oder `.98pdmf`-Datei speichern. Eine vorhandene Originaldatei wie `999.880dmf` unverändert aufbewahren.
4. Original-CPS, Radio Tuning Software und andere Programme schließen, die das Kabel verwenden. Vor dem ersten Auslesen mit unserer CPS das Gerät für 3 Sekunden ausschalten und wieder normal starten.
5. Einen Ordner anlegen, etwa `Dokumente/UV98-backup-2026-11-16`. Sinnvolle Unterordner: `01-original`, `02-calibration`, `03-nor`, `04-settings`, `05-recovery`. Die ursprüngliche CPS-Datei in `01-original` ablegen.
6. [CPS 0.15.0 für Windows](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/UV98-CPS-0.15.0.zip) oder das [R65-Komplettpaket](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/R65-RT880-UV98.zip) entpacken. `libunwind.dll` neben `UV98-CPS.exe` belassen. CPS starten, unter **Язык / Language / Sprache** die Option **Deutsch** wählen und **Sicherungen** öffnen. Den tatsächlichen COM-Port über **Liste aktualisieren → Verfügbare Ports** wählen. Portnummern in älteren Screenshots und Protokollen können abweichen.

Die Sprachwahl ist stets in der Symbolleiste sichtbar. Alle acht Reiter und bereits angezeigte Statusmeldungen wechseln sofort die Sprache. Ungespeicherte Änderungen bleiben erhalten. CPS speichert die Sprachwahl im Windows-Benutzerprofil. Titel und Filter der Dateidialoge folgen der CPS-Sprache. Die Standardschaltflächen folgen der Windows-Sprache.

Modell, originale Firmwareversion und bekannte Platinenrevision in einer kurzen Textdatei bei den Sicherungen notieren.

### 2. Drei Lesevorgänge ausführen

Vor jedem Vorgang mit **Ordner für Abbilder…** den passenden Unterordner wählen. CPS legt darin ein neues Verzeichnis `UV98-read-…` an. Das gesamte Verzeichnis aufbewahren.

| Reihenfolge | CPS-Schaltfläche | Erwartete Dateien |
|---|---|---|
| 1 | **Kalibrierung lesen (4 KiB)** | `calibration.bin`, genau **4096 Byte**: die individuellen Werksdaten dieses Geräts. |
| 2 | **Einstellungsspeicher lesen (4 MiB)** | `storage-address-space.bin`, genau **4194304 Byte**, zusätzlich `calibration.bin`: der über das Protokoll lesbare externe NOR-Adressraum. |
| 3 | **Kanäle, Einstellungen und Kalibrierung lesen** | `calibration.bin`, `cfg.bin`, `channels.bin`, `zones.bin`, `fm.bin`: getrennte Datenbereiche. |

Der zweite Vorgang dauert am längsten. **Beide Durchläufe** abwarten. Während des Lesens das Funkgerät nicht bedienen und keine Einstellungen ändern.

Nach **jedem** Vorgang muss folgende Meldung erscheinen:

> Beide Lesedurchläufe stimmen überein. Abbild und Protokoll wurden gespeichert. Der Port ist geschlossen.

`manifest.json`, `started.json` und `pass-*.bin` zusammen mit den Datendateien aufbewahren. Eine erfolgreiche `manifest.json` enthält:

```json
"status": "verified_two_reads",
"two_reads_byte_identical": true
```

Eine vorhandene `.bin`-Datei allein beweist keine erfolgreiche Sicherung. Bei Fehler, Abbruch oder unterschiedlichen Durchläufen nicht zum Flashen übergehen. Den fehlgeschlagenen Mitschnitt behalten, die Verbindungsursache beheben und in einem neuen Ordner erneut lesen.

### 3. Sicherungen prüfen und aufbewahren

- Die Größen von `calibration.bin` und `storage-address-space.bin` mit der Tabelle vergleichen.
- Die SHA256-Werte von `calibration.bin` in den Manifesten des ersten und zweiten Vorgangs vergleichen. Der Werksblock muss übereinstimmen. Unterschiede zuerst untersuchen.
- Eine **passende originale Firmwaredatei** in `05-recovery` ablegen. Das öffentliche Rust-Paket enthält keine Herstellerfirmware. Für die untersuchte Platine die unten geprüfte Quelle für 1.16 verwenden; vor Verwendung mit einer anderen Revision die Kompatibilität klären.
- Den gesamten Sicherungsordner an einen zweiten Ort kopieren: anderes Laufwerk, USB-Speicher oder eigenes geschütztes Archiv. Persönliche Dumps nicht in öffentliche GitHub-Issues hochladen.

Folgendes aufbewahren:

| Gesicherter Bestandteil | Zweck |
|---|---|
| Ursprüngliche `.880dmf` / `.98pdmf` | Kanäle und Einstellungen im Format der Original-CPS. |
| Geprüfte `calibration.bin` | Individuelle Werkskalibrierung. |
| Geprüfte `storage-address-space.bin` | Externer NOR-Speicher innerhalb des lesbaren Adressraums. |
| Ordner mit Einzelsektionen und Protokollen | Vergleich, Diagnose und Vorbereitung einer bearbeiteten Einstellungskopie. |
| Passende Werks-BIN | Wiederherstellung der originalen MCU-Anwendung über den Bootloader. |

**Die 4 MiB NOR sind weder ein MCU-Dump noch eine Bootloader-Kopie.** Das bekannte Originalprotokoll bietet keinen Befehl zum Lesen dieser Bereiche. Das Speichern der Werks-BIN kopiert eine vorhandene Wiederherstellungsdatei; es liest nicht die Firmware aus Ihrem Gerät. Dieser Sicherungssatz ist daher kein vollständiger Byte-für-Byte-Klon aller Speicherchips.

Das Lesen der Sektionen **erstellt nicht automatisch eine neue `.880dmf`**. Dafür die eigene Originaldatei in CPS öffnen, die gelesenen Sektionen übernehmen und eine separate Kopie speichern. Die Sektion `Time` bleibt aus der Originaldatei erhalten; Kalibrierungen werden separat gespeichert. Zum reinen Sichern der Rohdaten ist dieser zusätzliche Schritt nicht nötig.

#### Woher kommt die Wiederherstellungsdatei?

Quelle, SHA-256 und Schreibvorgang stehen in der [Wiederherstellungsanleitung](RECOVERY.de.md#werks-bin-116).

### 4. Kompatibilität vor dem Flashen prüfen

R65 ist für das untersuchte AT32F423-Platinenprofil vorgesehen. Vor dem Flashen die Platinenrevision prüfen. Die öffentlichen R65-BINs enthalten einen Nullwert für den Kalibrierungs-Hash. CPS setzt den Hash des eigenen Geräts ein, wenn es das persönliche Image aus der Sicherung vorbereitet.

Für eine bestätigte kompatible Platine eine persönliche BIN vorbereiten. **Ein Rust-Compiler wird dafür nicht benötigt.**

1. Die ursprüngliche R65-BIN für die gewünschte Sprache aus dem Ordner `firmware` des Komplettpakets wählen oder separat herunterladen. [RU](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/UV98-r65-ru.bin) · [EN](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/UV98-r65-en.bin) · [DE](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/UV98-r65-de.bin) Die Datei in CPS unter **Firmware → BIN auswählen…** öffnen. Für eine kompatible ursprüngliche Anwendungs-BIN mit Kalibrierprofil ist der Versionskatalog optional.
2. **Image für mein Funkgerät vorbereiten…** anklicken.
3. **`manifest.json` der vollständigen 4-MiB-NOR-Sicherung** auswählen, die mit „Einstellungsspeicher lesen (4 MiB)“ erstellt wurde. Das Manifest auswählen, nicht `storage-address-space.bin` selbst. Eine reine Kalibrierungssicherung reicht nicht aus.
4. Einen übergeordneten Ordner für neue Images wählen, etwa `Dokumente/UV98-personal`. CPS erstellt darin ein neues Verzeichnis `UV98-personal-…`.
5. Die erfolgreiche Vorbereitung abwarten. CPS schreibt `firmware/UV98-personal.bin`, `firmware/UV98-source.bin` und `firmware/catalog.json` in den neuen Ordner und wählt die persönliche BIN aus.
6. Den gesamten Ordner aufbewahren. Beim erneuten Öffnen von `UV98-personal.bin` müssen Quell-BIN und Katalog daneben liegen.

CPS prüft den Status der zwei Lesevorgänge, Größen und SHA256-Werte der Sicherungsdateien und gleicht den Kalibrierungsblock mit dem NOR-Anfang ab. Vor der Personalisierung prüft CPS Größe, Vektoren und Kalibrierprofil der Quell-BIN. Die neue BIN enthält den erwarteten **SHA256-Wert der eigenen Kalibrierung**. Beim Start vergleicht die Firmware diesen Hash mit der Kalibrierung im Gerät. CPS bewahrt Quell-BIN und Sicherung unverändert auf.

Der Katalog enthält den SHA256-Wert der persönlichen BIN sowie Personalisierungsdaten im Schema 2 mit den Hashes von Quelle und Sicherung. CPS prüft Aufbau und Integrität der Datei. Quelle der Version, Herausgeber und Platinenrevision separat bestätigen.

Wird die Vorbereitung abgelehnt, die Auswahl prüfen. Erforderlich sind die vollständige NOR-Sicherung des eigenen Geräts mit zwei übereinstimmenden Lesevorgängen und die ursprüngliche R65-BIN. Das Originalmanifest bei den Dateien der Sicherung aufbewahren.

Erst nach erfolgreicher Vorbereitung, bestätigter Platinenkompatibilität und Sicherung der geprüften Daten sowie der richtigen Werks-BIN an zwei Orten fortfahren.

### 5. Ein kompatibles Image installieren

1. In CPS 0.15.0 **Firmware → BIN auswählen…** öffnen.
2. Die vorbereitete `UV98-personal.bin` wählen. Namen und SHA256 auf dem Bildschirm prüfen. CPS prüft das Image anhand der mitgespeicherten Quell-BIN und des Katalogs.
3. Das Gerät ausschalten. Die **obere PTT** gedrückt halten, einschalten und PTT nach 2–3 Sekunden loslassen. Beim untersuchten Gerät zeigt der originale Bootloader einen schwarzen Bildschirm und eine grüne LED.
4. Den COM-Port des Kabels wählen. Die Bestätigung zur Bootloader-Bereitschaft markieren und **Firmware schreiben** einmal anklicken.
5. Auf die ausdrückliche Abschlussmeldung warten. Während des Schreibens weder ausschalten noch das Kabel abziehen oder CPS schließen.
6. Nach Abschluss für 3 Sekunden ausschalten und **ohne PTT** starten. Anzeige, Tasten und Empfang prüfen. Das Vorgangsprotokoll aufbewahren.

**Anzeigesprache.** Vor dem Flashen die BIN für die gewünschte Sprache wählen. Jede R65-BIN enthält eine Anzeigesprache. Die CPS-Sprache wird getrennt in der Symbolleiste gewählt.

In der Standardbelegung fordert die obere PTT eine Sendung über A an, die untere über B. Der grüne Rahmen markiert den Empfang, der rote TX-Rahmen hat Vorrang. Ein großes rotes **L**, gelbes **M** oder grünes **H** zeigt die eingestellte Leistung des sendenden VFOs, auch wenn B sendet und A ausgewählt ist. Das Gerät speichert die Leistung getrennt für A und B. Bei leerem Journal steht sie auf beiden VFOs auf LOW. Das Akkusymbol zeigt den ungefähren Stand mit bis zu vier Balken und die Spannung in Schritten von 0,1 V (`--.-V`, wenn kein Messwert verfügbar ist). [Nachweise zur unteren PTT](../research/r37/ptt.md)

Bootloader-Bestätigungen belegen die Dateiübertragung. Start, Empfang, beide PTT-Tasten bei kurzem Druck, Relaisantwort und Zonenscan am Funkgerät prüfen.

Unter **SYSTEM / GPS → ÜBER FIRMWARE** und in der Kopfzeile des Menüs steht **R65**.

#### Einstellungen speichern

Das interne Journal speichert die A/B-Positionen (VFO oder Kanal und Zone), den gewählten VFO sowie Schrittweite, Ablage, TX-Ton, Leistung, FM/AM-Wahl und MDC1200-Zeitpunkt und -ID je VFO. Es speichert auch Sendezeitlimit, Display- und Tastenbeleuchtung, GPS-Schalter und Baudrate, Seiten- und Zusatztasten, Belegungen für langes Drücken der Zifferntasten, DTMF und alle drei DTMF-Speicher samt Auswahl. Hinzu kommen Spektrumeinstellungen, Roger-Name und -Schalter, Mikrofonverstärkung und die lokale Belegung der Sprachtaste.

Unter **TASTEN → SENDEZEITLIMIT** stehen 10, 20 und 30 Sekunden zur Wahl. Bei leerem Journal gelten 30 Sekunden.

Die Änderung im Menü bestätigen und auf **EINSTELLUNGEN GESPEICHERT** warten. Nach einer Änderung im Spektrum zuerst den Durchlauf oder das Abhören beenden. Das Gerät wartet mit dem Schreiben, bis der Funkbetrieb den Vorgang zulässt. Auf der Hauptanzeige gewählte A/B-Frequenzen und Kanäle speichert es nach einer kurzen Pause bei freiem Empfang automatisch. Gespeicherte Werte bleiben beim normalen Aus- und Einschalten erhalten. Ein vollständiges Firmware-Update löscht das interne Journal. Beim Umstieg von R59.2 die gewünschten Einstellungen vor dem Flashen von Hand notieren. Ab R60 kann CPS das Bedienerprofil vor dem nächsten Update sichern und in ein neues persönliches Image für dasselbe Funkgerät übernehmen.

Nach dem Einschalten Spektrumdurchlauf oder Suchlauf bei Bedarf erneut starten. Speicherung und Wiederherstellung wurden softwareseitig geprüft. Aus- und Einschalten am Gerät und Signalisierung über Funk müssen noch geprüft werden.

#### VFO-Suchlaufbereich und Protokoll

1. Auf der Hauptanzeige A oder B wählen. **MENU** gedrückt halten, um zwischen Kanal- und VFO-Modus zu wechseln. Im VFO **SCAN/SPEKTRUM → SCANBEREICH** öffnen.
2. Unter **MODUS** mit **MENU** die Einstellung **MANUELL** wählen. Mit den Pfeiltasten **VON, MHZ** und **BIS, MHZ** auswählen. 6–8 Ziffern eingeben und jede Grenze mit **MENU** bestätigen. `145475` ergibt zum Beispiel 145,475 MHz, `145525` ergibt 145,525 MHz. Mit `*` lässt sich die letzte Ziffer löschen.
3. Unter **SCHRITT, KHZ** mit **MENU** die Schrittweite wählen. **SPEICHERN** auswählen und mit **MENU** bestätigen. Beide Grenzen sind enthalten. Die Spanne muss zur Schrittweite passen und innerhalb eines Empfangsbandes liegen. Es sind bis zu 1024 Punkte möglich. **AUTO** speichern, um wieder um die aktuelle VFO-Frequenz herum zu suchen.
4. **SCAN/SPEKTRUM → SUCHLAUF → STARTEN** wählen. Zur Signalerkennung Squelch auf 1–10 stellen und Monitor ausschalten. Ein kurzer Druck auf **EXIT** auf der Hauptanzeige beendet den Suchlauf.

Unter **SCAN/SPEKTRUM → SCANPROTOKOLL** lassen sich mit den Pfeiltasten bis zu 16 Frequenzen durchblättern. Ein durchgehendes Signal zählt als eine Öffnung. Nach dem Anhalten des Suchlaufs **MENU** drücken, mit **↑** A oder mit **↓** B wählen und mit **MENU** abstimmen. **EXIT** bricht die Auswahl ab. Mit einem kurzen Druck auf **#** wird die Frequenz beim VFO-Suchlauf übersprungen. Ein weiterer Druck hebt die Markierung auf. Grenzen, Protokoll und Markierungen bleiben bis zum Ausschalten erhalten.

#### AM/FM und Wasserfall im Spektrum

1. Im VFO **126400** eingeben und mit **MENU** bestätigen. Bei Standardbelegung **0** gedrückt halten oder **SCAN/SPEKTRUM → SPEKTRUM** öffnen. In der Spektrumanzeige steuern die Zifferntasten den Durchlauf.
2. In **AUTO** zeigt der Cursor bei 126,400 MHz und im Bereich ab 118,000 MHz bis unter 137,000 MHz **AM** an. Außerhalb dieses Bereichs zeigt er **FM** an. Während eines Durchlaufs **MENU → ↑** drücken und unter **AM/FM** mit **MENU** den Modus wählen. Ein kurzer Druck auf **EXIT** schließt das Menü.
3. Mit **6** die Cursorfrequenz manuell abhören. Mit **0** kurz zum Durchlauf zurückkehren. Ein kurzer Druck auf **#** wechselt zwischen **AUTO AUDIO → AUTO SCAN → RX+SCAN**. Voreingestellt ist **AUTO AUDIO**. In **RX+SCAN** misst das Gerät nach einer Sekunde automatischen Abhörens den gesamten Bereich. Die benachbarten Spalten werden aktualisiert. Während des Durchlaufs setzt der Ton aus. Liegt das bisherige Signal noch über der Schwelle, kehrt das Gerät dorthin zurück. Der Cursor bleibt auf der manuell gewählten Frequenz. Die große **RX**-Anzeige zeigt die Empfangsfrequenz.

#### CB-Kanalraster

1. **MENU → FREQ / SPEICH. → CB-RASTER** öffnen. Beim ersten Öffnen nach dem Einschalten ist **Kanal 15 AM auf 27,135 MHz** im CEPT-Raster mit 40 Kanälen ausgewählt.
2. Mit ↑/↓ einen Kanal wählen oder die Nummer **1–40** eingeben. Mit MENU VFO A abstimmen. Mit `#` zwischen 5er- und 0er-Raster wechseln. Kanal 15 im 0er-Raster liegt auf **27,130 MHz**. Mit `*` zwischen AM und FM wechseln.
3. Für einen Direktaufruf **MENU → TASTEN → LANGDRUCK** öffnen, die gewünschte Ziffer drücken, **CB-RASTER** wählen und mit MENU bestätigen. Auf der Hauptanzeige die zugewiesene Ziffer gedrückt halten.
4. Im Raster EXIT gedrückt halten, um CB zu verlassen und die vorherige Einstellung von VFO A wiederherzustellen. VFO B arbeitet unabhängig. Die letzte bestätigte CB-Auswahl bleibt bis zum Ausschalten verfügbar.

**Experimentelles CB-AM.** Im CB-Raster von VFO A empfängt AM auf der nominellen Kanalfrequenz. Beim Drücken der PTT sendet das Gerät in Schmalband-FM 2 kHz höher. Auf Kanal 15 gilt im CEPT-Raster **RX 27,135 → TX 27,137 MHz** und im 0er-Raster **RX 27,130 → TX 27,132 MHz**. Bei CB-FM liegen Empfang und Sendung auf der nominellen Kanalfrequenz. VFO B arbeitet mit seinen eigenen Einstellungen. Die übrigen AM-Modi sind auf Empfang beschränkt. Für beide CB-Sendemodi gelten die vorhandenen TX-Prüfungen.

Ein AM-Empfänger kann das versetzte FM-Signal an der Flanke seines Filters demodulieren. Der Empfang hängt von der Filtercharakteristik und dem FM-Hub ab. Die Kompatibilität muss noch an Funkgeräten geprüft werden.

#### Kurzwellen-AM

Mit langem Druck auf `1` zwischen den Filtern mit 6, 3 und 1 kHz wechseln. Mit langem Druck auf `2` Soft Mute umschalten. Ab R54 schaltet langes Drücken von `3` in AM den 100-Hz-Hochpass unabhängig davon. Beim normalen Hören bleibt dabei die aktuelle Si4732-Frequenz erhalten.

#### DTMF-Empfang

Beim normalen BK4819-FM-Empfang mit geöffnetem Audioweg öffnet sich das Fenster auf der Hauptanzeige automatisch. Es zeigt die letzten 16 Zeichen bis drei Sekunden nach dem letzten Zeichen an. Beim Wechsel des Empfangsmodus oder beim Sendebeginn schließt sich das Fenster. In AM, Spektrum, Kurzwelle und Crossband bleibt der Decoder aus. Select V, ZVEI und CCIR wurden entfernt.

#### Numerisches MDC1200

1. Auf der Hauptanzeige A oder B wählen. Zum Umschalten zwischen den VFOs `*` gedrückt halten. **MENU → SENDEN → MDC1200** öffnen und den VFO-Buchstaben in der Kopfzeile prüfen.
2. Unter **MDC ZEITPUNKT** **AUS**, **TX-ANFANG**, **TX-ENDE** oder **TX-ANFANG UND -ENDE** wählen. Die Voreinstellung ist **AUS**. Mit MENU bestätigen.
3. Unter **UNIT ID** vier Hexadezimalzeichen von `0001` bis `DEEE` eingeben. Für Ziffern 0–9 kurz drücken und für A–F die Tasten 1–6 gedrückt halten. Mit `*` löschen, mit MENU übernehmen und mit EXIT abbrechen. Zum Löschen der ID ein leeres Feld bestätigen.

Für die Übertragung braucht der sendende VFO eine gültige UNIT ID und der gewünschte Sendezeitpunkt muss aktiv sein. Ein leeres ID-Feld schaltet das numerische Signal ab. Bestätigte Zeitpunkte und IDs werden getrennt für A und B gespeichert.

#### Funkgerätename nach PTT

1. **MENU → SENDEN → FUNKGERÄTENAME** öffnen. Bis zu 16 lateinische Großbuchstaben, Ziffern oder Leerzeichen eingeben. Eine Ziffer wiederholt kurz drücken, um die Zeichen zu wechseln. Mit `2` beispielsweise A, B, C und 2 durchgehen. Kurz `0` für ein Leerzeichen drücken. Gedrückt halten, um die Ziffer selbst einzugeben.
2. Mit ↑ das aktuelle Zeichen übernehmen oder rund 650 ms warten, bevor dieselbe Taste ein weiteres Zeichen eingibt. `*` löscht das letzte Zeichen. Mit **MENU/OK** speichern oder mit EXIT abbrechen.
3. Unter **SENDEN → NAME NACH PTT** **EIN** oder **AUS** wählen und mit **MENU/OK** bestätigen. Bleibt die Speicherbestätigung aus, den angezeigten Wert prüfen und erneut speichern.

Das interne Flash speichert Roger-Namen und Schalter. Bei leerem Journal lädt die Firmware gültige Einstellungen für Name und Roger aus dem originalen NOR. [Simulierte Namenseingabe in R42](images/r42/de-radio-name.png)

Das Gerät sendet den Namen beim Loslassen der PTT im alphanumerischen Roger-Format der Originalfirmware RT880 1.16. Ein eingetragener und aktivierter Name hat am Sendeende Vorrang. Numerisches MDC1200 kann weiterhin am Sendeanfang gesendet werden, wenn dieser Zeitpunkt gewählt ist und der sendende VFO eine gültige UNIT ID hat.

#### Separater PA5-Audiotest

Die RX-only-Diagnosefirmware zeichnet während des Empfangs einen kurzen Block von PA5-ADC-Abtastwerten zur Auswertung am PC auf. [PA5-Testanleitung (Russisch)](../research/r54/PA5-TEST-RU.txt)

### 6. Bei Bedarf zur Originalfirmware zurückkehren

Siehe [Werksfirmware wiederherstellen und Fehler beheben](RECOVERY.de.md).
