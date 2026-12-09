# Update to R64 and keep your settings

[Project home](../README.md) · [Deutsch](UPDATING.de.md) · [Русский](UPDATING.ru.md)

[First installation of R64 from stock firmware](GETTING-STARTED.en.md) · [Return to stock](RECOVERY.en.md)

R64 is an experimental prerelease validated on a PC. The previous [stable R63 release](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63) remains available for regular use.

To try R64 from R63, export your settings and write a personalized R64 BIN. Use CPS 0.14.2 from the R64 package.

Download and extract the [complete R64 package for Windows (ZIP)](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r64/R64-RT880-UV98.zip). Open `UV98-CPS.exe` with `libunwind.dll` beside it. Have your own radio’s verified full 4 MiB NOR snapshot with `manifest.json` and compatible stock recovery BIN ready.

**Updating to a different Rust release?** The first-install wizard in CPS 0.14.2 pins only the three R64 template hashes. If Rust is already installed and the new release supports this CPS, skip the wizard. Check the chosen RU/EN/DE template’s SHA-256 against that release, then follow steps 1–4 below using its BIN instead of R64. The operator profile and full backup must belong to this radio. Never write the raw template: to keep settings, write the personal BIN with the operator profile included. Stop before writing if release or board compatibility is unconfirmed.

## Export the profile and write the new image

1. Finish any menu edits. To save the A/B positions, leave the radio on the home screen for at least one second with no scanning, incoming signal or key presses.
2. On the **Firmware** tab, select the cable’s COM port, click **Save operator settings from radio…** and choose a new `.uv98profile` file. When CPS starts waiting, turn the radio off. Hold **EXIT** and power up with PTT and side keys released. Release **EXIT** when CPS reports that the profile was saved. Capture can take up to 45 seconds.
3. Click **Select BIN…** and open `firmware/UV98-r64-en.bin` or the template for your chosen language. Click **Prepare an image with operator settings…**, then select your `.uv98profile`, the full backup’s `manifest.json` and a destination folder. Confirm CPS shows **Operator settings are included in the BIN.** Keep the entire kit with `UV98-personal.bin`, the source BIN, catalog and profile copy.
4. Write the selected personal BIN [through the bootloader](GETTING-STARTED.en.md#5-install-a-compatible-image). After **246/246 blocks and the completion message**, restart the radio normally. Check **R64**, A/B, channels, reception and a few of your transferred settings. Keep the write log.

## Where to find `manifest.json`

CPS creates it in a `UV98-read-…` folder after two matching reads. Open the full 4 MiB NOR snapshot from before first installation. For a manual backup, this is the snapshot made with **Backups → Read settings storage (4 MiB)**. Keep the manifest and its companion files together. If the radio has no verified backup or CPS rejects the old one, stop before writing. See [how to make a full snapshot](GETTING-STARTED.en.md#2-read-and-verify-the-memory) and [where to ask for help](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/issues/new).

## What the profile carries over

The profile saves committed settings from the internal journal. Channels and factory calibration are stored separately in external NOR. The voice recording is outside the profile. A full BIN write clears the journal, so use a personal BIN with the profile included to restore it. R59.2 and earlier cannot export a profile. Record your settings manually before updating and enter them again after installation.

For spectrum, digit long presses and the voice key, open **Firmware → Spectrum and long presses…** and select the exported `.uv98profile`. Use **Save a copy…** to keep a separate profile or **Prepare BIN…** with the original R64 BIN and verified snapshot to apply your edits. When returning to R60-96, use the original compatible profile or remove the CTCSS/DCS receive-tone search and VFO TX CTCSS actions first.
