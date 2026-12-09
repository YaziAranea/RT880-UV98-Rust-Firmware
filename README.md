![UV98 Rust firmware — English, Deutsch, Русский](docs/images/project-banner.svg)

**English** · [Deutsch](README.de.md) · [Прошивка и установка на русском](README.ru.md)

<table>
<tr>
<td width="33%" valign="top"><a href="docs/GETTING-STARTED.en.md"><strong>🟩 First installation</strong></a><br>Stock → R63. One ZIP with CPS and firmware, plus an illustrated walkthrough.</td>
<td width="33%" valign="top"><a href="docs/UPDATING.en.md"><strong>🟦 Update and keep settings</strong></a><br>Already running Rust firmware? Export your settings and add them to the new image.</td>
<td width="33%" valign="top"><a href="docs/RECOVERY.en.md"><strong>🟥 Return to stock</strong></a><br>Find the correct factory BIN and restore the stock application.</td>
</tr>
</table>

# Custom firmware for Radtel RT-880 and iRadio UV-98 Plus

This open-source Rust firmware gives the Radtel RT-880 (RT880) and iRadio UV-98 Plus (UV98 Plus) independent A/B operation, priority channel scanning, a colour spectrum display and shortwave receiver tools. The Windows CPS backs up the radio and prepares a firmware image with its factory calibration.

> Confirm AT32F423 board compatibility before writing. Flashing can leave the radio unusable. Use at your own risk, without warranty. See the [license](LICENSE).


[R64 · current release · Windows CPS 0.14.2](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · [R64 UI and DSB · experimental prerelease](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64-ui-dsb)

[R63 with Windows CPS 0.14.1](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63) · [Release notes](RELEASE-NOTES-R63.md#english)

## New home screen

In the experimental build, amber marks the slot you are editing. Green RX and red TX show which slot is receiving or transmitting, even when the other slot is selected. Incoming DTMF and station names appear in the header without covering either frequency or signal meter. The experimental DSB mode is receive-only.

<table>
<tr>
<td align="center"><img src="docs/images/r64-ui/ru-sim-dtmf.png" width="216" alt="A selected, B receiving, incoming DTMF in the top line"><br><b>A selected, B receiving</b></td>
<td align="center"><img src="docs/images/r64-ui/ru-sim-tx-b.png" width="216" alt="Red TX badge on B while A stays selected"><br><b>B transmitting (simulated)</b></td>
<td align="center"><img src="docs/images/r64-ui/ru-sim-battery.png" width="216" alt="Receive indicator and both frequencies visible beside the low-battery warning"><br><b>Low battery and an input warning</b></td>
</tr>
</table>

*Russian-language frames from the PC simulator with example channels and readings. These images are not photographs or RF test results.* [All six simulated views](docs/images/r64-ui/README.md)

On one RT-880, the median time to draw the same 81-bin spectrum graph fell from 28.91 ms in R62 to 25.17 ms in R63 (−12.95%). The benchmark measured display rendering with fixed samples.

R62 Performance keeps the 150 MHz clock. The waterfall skips identical bands and redraws the marker in a narrow strip. In a repeated sweep test, display traffic fell from 38,074 to 5,177 bytes. A steady-signal marker update took 129 bytes instead of 7,713. [Release notes](RELEASE-NOTES-R62.md#english)

## Windows CPS 0.14.1

In CPS 0.14.1, open **Firmware → Spectrum and long presses…** and select your exported `.uv98profile`. Edit spectrum settings, assign actions to digits 0–9 including CTCSS/DCS search and VFO TX CTCSS selection, and change the voice key.

Use **Язык / Language / Sprache** in the toolbar to select **Русский**, **English** or **Deutsch**. All eight tabs and existing status messages switch immediately. Unsaved edits stay in place, and CPS remembers the selection in your Windows user profile. File dialog titles and filters follow CPS. Standard dialog buttons follow Windows.

Extract the ZIP and keep `libunwind.dll` beside `UV98-CPS.exe`. In **Firmware → Select BIN…**, open a compatible application BIN with a calibration profile directly. CPS checks structure and file integrity. Verify the release source and your board revision separately. Personalization saves the personal BIN, a copy of the source BIN and a catalog with recorded provenance. [CPS source](apps/cps/)

![CPS 0.7.0 channel editor in English](docs/images/cps-0.7.0/en-channels.png)

*Historical CPS 0.7.0 render from egui with simulated data.*

## Other screens from R42

<table>
<tr>
<td align="center"><img src="docs/images/r42/en-home.png" width="240" alt="English dual A/B frequency screen with signal meters"><br><b>A/B channels and VFOs</b></td>
<td align="center"><img src="docs/images/r42/en-spectrum.png" width="240" alt="Colour frequency spectrum and waterfall"><br><b>Spectrum and waterfall</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/en-hf.png" width="240" alt="Shortwave receiver with an RSSI waterfall"><br><b>Shortwave tools</b></td>
<td align="center"><img src="docs/images/r42/en-menu.png" width="240" alt="English radio menu"><br><b>English menu in R42</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/en-tx-b.png" width="240" alt="Red TX outline on VFO B while VFO A is selected"><br><b>PTT B with A selected</b></td>
<td align="center"><img src="docs/images/r42/en-battery-low.png" width="240" alt="Low battery indication on the main screen"><br><b>Low battery</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/en-cb-grid.png" width="240" alt="40-channel CB grid at channel 15 AM"><br><b>CB grid</b></td>
<td align="center"><img src="docs/images/r42/en-mdc.png" width="240" alt="Numeric MDC1200 settings for slot B"><br><b>MDC1200</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/en-dtmf-rx.png" width="240" alt="Incoming DTMF"><br><b>Incoming DTMF</b></td>
<td align="center"><img src="docs/images/r42/en-radio-name.png" width="240" alt="R42 radio-name editor"><br><b>Radio-name entry</b></td>
</tr>
<tr>
<td align="center"><img src="docs/images/r42/en-radio-name-rx.png" width="240" alt="Radio name received after PTT"><br><b>Received name</b></td>
<td align="center"><img src="docs/images/r42/en-cb-tx-a.png" width="240" alt="CB transmit display for VFO A"><br><b>CB TX on A</b></td>
</tr>
</table>

*R42 screenshots from the Rust renderer. Signals and readings are simulated.*

## R42 features

- **Radio name after PTT.** Set **RADIO NAME** and enable **NAME AFTER PTT** in **SYSTEM / TX**. The radio can send up to 16 uppercase Latin letters, digits and spaces in the stock RT880 1.16 Roger format. [Name entry and saving](docs/GETTING-STARTED.en.md#radio-name-after-ptt)
- **Power indicator.** A large red **L**, yellow **M** or green **H** indicates the configured power of the transmitting slot, including B while A is selected.

- **CB grid.** The 40-channel CEPT grid for VFO A opens on channel 15 AM at 27.135 MHz on first use. Use `#` for the zero-ending frequencies. Assign a long digit to open the grid. Hold EXIT on the grid to restore the previous A context. In the CB grid on A, AM receives on the channel frequency. PTT uses experimental narrow FM 2 kHz higher. On CEPT channel 15, RX is 27.135 MHz and TX is 27.137 MHz. [CB controls](docs/GETTING-STARTED.en.md#cb-grid)
- **Menu and A/B status.** A solid fill highlights the selected menu item. A green outline marks the receiving A/B slot. The transmitting slot has a red outline, which takes priority. RX no longer uses the top status strip.
- **DTMF reception.** On ordinary BK4819 FM reception with audio open, the home-screen popup keeps up to 16 symbols for three seconds after the last detected symbol. AM, spectrum, shortwave and crossband modes do not use this decoder. Keypad DTMF during PTT is still available. Select V, ZVEI and CCIR were removed.
- **Numeric MDC1200.** A and B have separate UNIT IDs and timing settings. Sending requires a valid ID for the transmitting slot. An enabled and configured Roger name takes the end of TX. The numeric ID can still go at the start according to its timing setting. [Numeric MDC1200 controls](docs/GETTING-STARTED.en.md#numeric-mdc1200)
- **Shortwave AM.** During listening on Si4732, changing the 6, 3 or 1 kHz filter or soft mute keeps the current frequency. The waterfall steps through 8, 16 or 32 frequencies (8 by default; short # in scope changes resolution) and redraws changed rows.
- **RX after PTT.** The firmware prioritizes receiver setup after PTT release. Pickup of a short repeater reply still needs testing on the radio.

[R42 notes (Russian)](R42-NOTES-RU.txt) · [Separate RX-only PA5 audio test guide (Russian)](research/r42/PA5-TEST-RU.txt)

## What is included

| Area | Features |
|---|---|
| Everyday operation | Independent A/B channel or VFO contexts, zones, repeater shift, CTCSS/DCS indications, segmented signal meters and assignable keys. |
| Finding signals | Frequency scanning, priority zone scanning, temporary channel skip, CTCSS/DCS receive-tone search and a colour spectrum waterfall. |
| Shortwave | Si4732 receiver, AM/USB/LSB/CW controls, band and step selection, sequential RSSI waterfall, AM filters and soft mute. |
| Signalling | Radio name after PTT, numeric MDC1200 PTT ID, incoming FM DTMF, three DTMF memories and 1750 Hz tone. |
| Navigation | GPS, APRS receive history, manual and operator-enabled automatic GPS beacons on supported C-BUS/CMX868 boards. |
| Windows CPS | Channel/zone editing, calibration and NOR backups, GPS/APRS file settings, image validation and flashing through the stock loader. |
| Languages | Separate RU, EN and DE firmware BINs. Choose the desired language before flashing. CPS has its own language selector. |

The stock “800 MHz” mode starts at **840 MHz**. The preset uses 850.000 MHz.

## Downloads for manual preparation

The original R63 BINs are templates for personalization from your own radio’s snapshot. For a first installation, download the complete ZIP from the walkthrough.

[Русский](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-r63-ru.bin) · [English](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-r63-en.bin) · [Deutsch](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-r63-de.bin)

[Complete R63 package for Windows (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/R63-RT880-UV98.zip) · [Windows CPS 0.14.1 only (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r63/UV98-CPS-0.14.1.zip) · [PA5 RX-only diagnostics (ZIP, Russian)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r54/R54-PA5-RX-only.zip) · [Previous R62 release](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r62)

The [first installation guide](docs/GETTING-STARTED.en.md) covers board verification, two NOR reads and preparation of a personal image. To carry the internal journal forward, follow [Update and keep settings](docs/UPDATING.en.md).

## Current limits

Computer and linked Cortex-M4 checks cover the LCD output, scan controls and spectrum reception. Check panel response time, reception and repeater timing on the radio. [R53 release history](RELEASE-NOTES-R53.md) · [R54 test evidence (Russian)](AUDIT-R54.ru.md)

- Dual Watch alternates the receiver. Simultaneous audio from two BK4819 receivers is not implemented.
- The HF waterfall retunes one Si4732 and interrupts audio during the sweep; it is not an FFT.
- APRS reception, manual beaconing and operator-enabled automatic beaconing use the supported C-BUS/CMX868 modem.
- AM filters/soft mute are available; general-purpose voice NR/NB on the main BK4819 is not implemented.
- The internal journal stores A/B positions and settings, power, MDC1200, the TX timeout, lighting, GPS, key assignments and the other options listed in the guide. Committed values survive a normal power cycle. A full firmware write clears the journal. [Saving settings](docs/GETTING-STARTED.en.md#saving-settings) When upgrading from R59.2, record your settings manually before flashing. Starting with R60, CPS can save an operator profile before the next update and include it in a new personalized image for the same radio.

## Source and development

[Thumb-2 assembly guide](docs/ASSEMBLY.md) · Register usage, stack frames, flags and verification.

| Path | Purpose |
|---|---|
| [`firmware-diagnostic/`](firmware-diagnostic/) | Executable firmware and the main radio loop. |
| [`crates/`](crates/) | Drivers, calibration interpretation, RF runtime, UI and signalling. |
| [`apps/cps/`](apps/cps/) | Windows CPS source. |
| [`apps/handheld-image-sim/`](apps/handheld-image-sim/) | Screen simulator using the shared renderer. |
| [`research/`](research/) | Hardware evidence and protocol notes. |

[Build instructions](BUILDING.md) · [Contributing](CONTRIBUTING.md) · [R37 handoff](HANDOFF-R37.md) · [Requirements and observations](FEATURES-NEXT-RU.txt) · [Firmware modules (Russian)](docs/FIRMWARE-MODULES.ru.md) · [Private input policy](PRIVATE-INPUTS.md)

Personal calibration blocks, NOR dumps and codeplugs are excluded from the repository. Some verification uses an original private fixture; see the build instructions before attempting to reproduce it. Original project code and documentation use the [MIT licence](LICENSE); third-party files retain their [own licences and attribution](THIRD-PARTY-NOTICES.md).

For a useful issue, include the release and BIN hash, radio model/board information, exact steps, expected/actual behaviour and a photo of the relevant screen. Do not attach your full NOR, private codeplug or personal location logs to a public issue.
