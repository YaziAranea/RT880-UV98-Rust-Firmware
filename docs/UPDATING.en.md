# Update to R65 and keep your settings

[Project home](../README.md) · [Deutsch](UPDATING.de.md) · [Русский](UPDATING.ru.md)

[First installation of R65 from stock firmware](GETTING-STARTED.en.md) · [Return to stock](RECOVERY.en.md)

R65 is the current stable release (Latest). The project is still in pre-alpha. **This build has not been tested on a radio.**

[Previous release: R64](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · Archive: [R63](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63)

To update from R64 to R65, export your settings and write a personalized R65 BIN. Use CPS 0.15.0 from the R65 package.

Download and extract the [complete R65 package for Windows (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r65/R65-RT880-UV98.zip). Open `UV98-CPS.exe` with `libunwind.dll` beside it. Have your own radio’s verified full 4 MiB NOR snapshot with `manifest.json` and compatible stock recovery BIN ready.

**Updating to a different Rust release?** The first-install wizard in CPS 0.15.0 pins only the three R65 template hashes. If Rust is already installed and the new release supports this CPS, skip the wizard. Check the chosen RU/EN/DE template’s SHA-256 against that release, then follow steps 1–4 below using its BIN instead of R65. The operator profile and full backup must belong to this radio. Never write the raw template: to keep settings, write the personal BIN with the operator profile included. Stop before writing if release or board compatibility is unconfirmed.

## Export the profile and write the new image

1. Finish any menu edits. To save the A/B positions, leave the radio on the home screen for at least one second with no scanning, incoming signal or key presses.
2. On the **Firmware** tab, select the cable’s COM port, click **Save operator settings from radio…** and choose a new `.uv98profile` file. When CPS starts waiting, turn the radio off. Hold **EXIT** and power up with PTT and side keys released. Release **EXIT** when CPS reports that the profile was saved. Capture can take up to 45 seconds.
3. Click **Select BIN…** and open `firmware/UV98-r65-en.bin` or the template for your chosen language. Click **Prepare an image with operator settings…**, then select your `.uv98profile`, the full backup’s `manifest.json` and a destination folder. Confirm CPS shows **Operator settings are included in the BIN.** Keep the entire kit with `UV98-personal.bin`, the source BIN, catalog and profile copy.
4. Write the selected personal BIN [through the bootloader](GETTING-STARTED.en.md#5-install-a-compatible-image). After **246/246 blocks and the completion message**, restart the radio normally. Check **R65**, A/B, channels, reception and a few of your transferred settings. Keep the write log.

## Where to find `manifest.json`

CPS creates it in a `UV98-read-…` folder after two matching reads. Open the full 4 MiB NOR snapshot from before first installation. For a manual backup, this is the snapshot made with **Backups → Read settings storage (4 MiB)**. Keep the manifest and its companion files together. If the radio has no verified backup or CPS rejects the old one, stop before writing. See [how to make a full snapshot](GETTING-STARTED.en.md#2-read-and-verify-the-memory) and [where to ask for help](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/issues/new).

## What the profile carries over

The profile saves committed settings from the internal journal. Channels and factory calibration are stored separately in external NOR. The voice recording is outside the profile. A full BIN write clears the journal, so use a personal BIN with the profile included to restore it. R59.2 and earlier cannot export a profile. Record your settings manually before updating and enter them again after installation.

For spectrum settings, long presses, the voice key and backlighting, open **Firmware → Spectrum, keys, backlight…** and select the exported `.uv98profile`. Use **Save a copy…** to keep a separate profile or **Prepare BIN…** with the original R65 BIN and verified snapshot to apply your edits. When returning to R60-96, use the original compatible profile or remove the CTCSS/DCS receive-tone search and VFO TX CTCSS actions first.
