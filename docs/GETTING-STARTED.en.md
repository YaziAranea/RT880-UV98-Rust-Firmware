# Back up first, then install

> Check the board revision and back up the radio before installing. Flashing can leave the radio unusable. Use at your own risk, without warranty. See the [license](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/blob/r61/LICENSE).

[Project home](../README.md) · [Deutsch](GETTING-STARTED.de.md) · [Русский](GETTING-STARTED.ru.md)

This guide covers first-time preparation of a UV-98 Plus / the investigated RT-880 platform. **Read the original data while stock firmware is installed. Choose firmware only after checking compatibility.** You can complete the backup without installing Rust firmware.

R61 offers separate RU, EN and DE BINs. Without an imported profile, a full firmware write clears the settings journal, including the saved A/B position. [Release page](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r61) · [R61 release notes](../RELEASE-NOTES-R61.md#english) · [Set up the voice key](../RELEASE-NOTES-R57.md#english)

When upgrading from R59.2, record your settings manually before flashing. Starting with R60, CPS can save an operator profile before the next update and include it in a new personalized image for the same radio.

> Save the operator profile before updating. To return to R60-96, use that original profile or remove both new key assignments before exporting. R60-96 rejects the entire menu block if either assignment is present.

In CPS 0.13.0, open **Firmware → Spectrum and long presses…** and select your exported `.uv98profile`. Edit spectrum settings, assign actions to digits 0–9 including CTCSS/DCS search and VFO TX CTCSS selection, and change the voice key.

**Save a copy…** creates a separate file. To apply edits, select the original R61 BIN, open the profile in the editor and click **Prepare BIN…**. Use the full backup’s `manifest.json` from the same radio. Flash the prepared image separately. Back up the original profile before updating.


## 1. Prepare the radio and a folder

1. Charge the battery. Connect the programming cable to the computer and radio.
2. Turn the radio on **normally, without holding PTT**. The stock channel/frequency screen should appear. A black screen with a green LED is the bootloader and is not the mode for reading backups.
3. Use the stock CPS for your model to read the radio and save its original `.880dmf` or `.98pdmf` file. Keep an existing original such as `999.880dmf` unchanged.
4. Close the stock CPS, Radio Tuning Software and other programs using the cable. Before the first read in our CPS, power the radio off for 3 seconds, then start it normally again.
5. Create a folder such as `Documents/UV98-backup-2026-11-16`. Suggested subfolders: `01-original`, `02-calibration`, `03-nor`, `04-settings`, `05-recovery`. Put the original CPS file in `01-original`.
6. Extract [CPS 0.13.0 for Windows](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/UV98-CPS-0.13.0.zip) or the [complete R61 package](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/R61-RT880-UV98.zip). Keep `libunwind.dll` beside `UV98-CPS.exe`. Run CPS, choose **English** in **Язык / Language / Sprache**, then open **Backups**. Select the actual cable COM port using **Refresh list → Available ports**. Old port numbers in screenshots and logs may differ.

The toolbar language selector is always visible. All eight tabs and existing status messages switch immediately and unsaved edits stay in place. CPS remembers the selection in your Windows user profile. File dialog titles and filters follow CPS. Standard dialog buttons follow Windows.

Keep a short text note beside the backups with the radio model, stock version and board revision if known.

## 2. Perform three reads

Before each operation, select its subfolder with **Snapshot folder…**. CPS creates a new `UV98-read-…` directory inside it. Keep the complete directory.

| Order | CPS button | Expected output |
|---|---|---|
| 1 | **Read calibration (4 KiB)** | `calibration.bin`, exactly **4096 bytes**: this radio's individual factory data. |
| 2 | **Read settings storage (4 MiB)** | `storage-address-space.bin`, exactly **4194304 bytes**, plus a separate `calibration.bin`: the external NOR address space available to the protocol. |
| 3 | **Read channels, settings, and calibration** | `calibration.bin`, `cfg.bin`, `channels.bin`, `zones.bin`, `fm.bin`: separate usable sections. |

The second operation takes the longest. Wait for **both passes**. Do not operate the radio or change its settings during a read.

After **each** operation, look for:

> Both reads matched. The snapshot and log were saved. The port is closed.

Keep `manifest.json`, `started.json` and `pass-*.bin` along with the data files. A successful `manifest.json` contains:

```json
"status": "verified_two_reads",
"two_reads_byte_identical": true
```

A `.bin` file existing on disk does not by itself mean the backup succeeded. If reading fails, is cancelled or produces mismatched passes, do not proceed to flashing. Keep the failed snapshot, resolve the connection problem and start a new read in a new folder.

## 3. Check and store the backups

- Check the sizes of `calibration.bin` and `storage-address-space.bin` against the table.
- Compare the `calibration.bin` SHA256 values in the first and second read manifests. The factory block must match. Investigate a difference before proceeding.
- Store a **matching factory firmware file** in `05-recovery`. The public Rust package does not contain manufacturer firmware. For the investigated board, use the verified 1.16 source below; confirm compatibility before using it with another revision.
- Copy the entire backup folder to a second location: another drive, USB storage or your own protected storage. Do not post personal dumps in public GitHub issues.

Keep all of the following:

| Saved item | Purpose |
|---|---|
| Original `.880dmf` / `.98pdmf` | Channels and settings in the stock CPS format. |
| Verified `calibration.bin` | Individual factory calibration. |
| Verified `storage-address-space.bin` | External NOR memory within the readable address space. |
| Section snapshot folders and logs | Comparison, diagnosis and preparation of an edited settings copy. |
| Matching factory BIN | Restore the stock MCU application through the loader. |

**The 4 MiB NOR is not an MCU dump or bootloader copy.** The known stock protocol has no command to read those regions. Saving the factory BIN copies an existing recovery file; it does not extract the firmware from your radio. This backup set is therefore not a byte-for-byte clone of every chip in the radio.

Reading sections **does not automatically create a new `.880dmf`**. To make an updated file, open your original file in CPS, apply the read sections and save a separate copy. The `Time` section stays from that original file; calibration is stored separately. This additional step is not required merely to preserve the raw backups.

### Where to get the stock recovery file

The investigated profile uses stock 1.16: [file page in nicsure's archive](https://github.com/nicsure/RT880-FlasherX/blob/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin) · [download BIN](https://raw.githubusercontent.com/nicsure/RT880-FlasherX/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin). Expected size: **251904 bytes**. SHA256:

```text
eaef215cc7084dcd94281bbffb7ab6e2dd1e79ce135f01c90e3dbc691dd16bfc
```

Place the file named `RT-880_Upgrade_V1_16_250915.bin` in a `recovery` folder beside `UV98-CPS.exe` (create the folder if needed). **Save stock BIN 1.16…** can then make a separate copy; CPS checks its SHA. You can also select this original BIN directly on the Firmware tab. Do not rename another version to this filename.

## 4. Check compatibility before flashing

R61 targets the investigated AT32F423 board profile. Verify the board revision before flashing. The public R61 BINs have a zero calibration digest. CPS fills in your radio's calibration digest when it prepares the personal image from your backup.

For a confirmed compatible board, prepare a personal BIN. **No Rust compiler is needed.**

1. Choose the original R61 BIN for your language from the complete package's `firmware` folder or download it separately. [RU](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/UV98-r61-ru.bin) · [EN](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/UV98-r61-en.bin) · [DE](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/download/r61/UV98-r61-de.bin) In CPS open **Firmware → Select BIN…** and choose that file. A release catalog is optional for a compatible original application BIN with a calibration profile.
2. Click **Prepare an image for my radio…**.
3. Select **`manifest.json` from the full 4 MiB NOR snapshot** created by “Read settings storage (4 MiB)”. Select the manifest, not `storage-address-space.bin` itself. A calibration-only snapshot is not sufficient.
4. Choose a parent folder for new images, for example `Documents/UV98-personal`. CPS creates a new `UV98-personal-…` directory inside it.
5. Wait for successful preparation. In the output folder, CPS writes `firmware/UV98-personal.bin`, `firmware/UV98-source.bin` and `firmware/catalog.json`. CPS selects the new personal BIN.
6. Keep the entire folder. When reopening `UV98-personal.bin`, keep its source BIN and catalog beside it.

CPS checks the two-read status, file sizes and SHA256 values, and verifies that the calibration block matches the beginning of NOR. It checks the original BIN's size, vectors and calibration profile before personalization. The new BIN contains the expected **SHA256 of your calibration**. At boot the firmware compares it with the radio's actual calibration. CPS preserves the input BIN and backup.

The catalog records the personal BIN's SHA256 and schema 2 personalization provenance, including the source and snapshot hashes. CPS structural checks establish file layout and integrity. Verify the release source, publisher and board revision independently.

If preparation is rejected, check that you selected your own complete two-read NOR snapshot and the original R61 BIN. Keep the original manifest and snapshot files together.

Proceed only after successful preparation, confirmation of board compatibility, and saving verified backups and the correct factory BIN in two places.

## 5. Install a compatible image

1. Open **Firmware → Select BIN…** in CPS 0.13.0.
2. Select the prepared `UV98-personal.bin` and check its name and SHA256 on screen. CPS verifies it using the accompanying source BIN and personal catalog.
3. Switch the radio off. Hold the **upper PTT**, turn it on, then release PTT after 2–3 seconds. On the investigated radio, the stock loader shows a black screen and green LED.
4. Select the cable's COM port. Tick the loader readiness confirmation, then click **Write firmware** once.
5. Wait for explicit completion. Do not switch off the radio, unplug the cable or close CPS during writing.
6. After completion, switch off for 3 seconds and start **without PTT**. Check the display, keys and reception. Keep the operation log.

**Firmware language.** Flash the BIN for your chosen language. Each R61 BIN has one interface language. Set the CPS language separately in its toolbar.

With the default bindings, the upper PTT requests A and the lower PTT requests B. A green border marks the receiving slot. The red TX border takes priority. A large red **L**, yellow **M** or green **H** shows the configured power of the transmitting slot, including B while A is selected. The radio saves power separately for A and B. With an empty journal, both start at LOW. The battery icon shows up to four approximate level bars and the voltage in 0.1 V steps (`--.-V` when unavailable). [Lower PTT hardware evidence](../research/r37/ptt.md)

Loader acknowledgements confirm file transfer. Check startup, reception, short presses of both PTT buttons, repeater reply, and zone scan on the radio.

Check **R61** under **SYSTEM / TX → ABOUT FIRMWARE** and in the menu header.

### Saving settings

The internal journal keeps A/B positions (VFO or channel and zone), the selected slot, and each slot's tuning step, offset, TX tone, power, FM/AM override and MDC1200 timing and ID. It also keeps the TX timeout, display and keypad lighting, GPS enable and baud rate, side and auxiliary keys, long-press digit assignments, DTMF and all three DTMF memories with the selected memory. Spectrum settings, the Roger name and toggle, microphone gain and the local voice key assignment are also stored.

Choose 10, 20 or 30 seconds in **KEYS → TX TIMEOUT**. An empty journal uses 30 seconds.

Confirm the menu change and wait for **SETTINGS SAVED**. For spectrum changes, first exit the sweep or listening session. A write waits for an active radio session to finish. The radio saves A/B frequencies and channels selected on the home screen automatically after a short pause with the receiver idle. Committed values survive a normal power cycle. A full firmware write clears the internal journal. When upgrading from R59.2, record your settings manually before flashing. Starting with R60, CPS can save an operator profile before the next update and include it in a new personalized image for the same radio.

Start a new sweep or scan manually after power-on. Software checks cover saving and restoring. On-radio power-cycle and on-air signalling checks are still pending.

### VFO scan range and log

1. Select A or B on the home screen. Hold **MENU** to switch between channel and VFO mode. In VFO mode, open **SCAN/SPECTRUM → SCAN RANGE**.
2. Press **MENU** on **MODE** to select **CUSTOM**. Use the arrows to select **LOW, MHZ** and **HIGH, MHZ**. Enter 6–8 digits and press **MENU** to confirm each limit. For example, `145475` sets 145.475 MHz and `145525` sets 145.525 MHz. Press `*` to delete the last digit.
3. Press **MENU** on **STEP, KHZ** to choose the step. Select **SAVE** and press **MENU**. Both limits are included. The span must be a multiple of the step and fit within a single receive band. The limit is 1024 points. Save **AUTO** to return to scanning around the current VFO frequency.
4. Choose **SCAN/SPECTRUM → SCANNING → START**. To detect signals, set squelch to 1–10 and turn off monitor. Tap **EXIT** on the home screen to stop scanning.

In **SCAN/SPECTRUM → SCAN LOG**, use the arrows to browse up to 16 frequencies. A continuous signal counts as one opening. After stopping the scan, press **MENU**, select **↑** for A or **↓** for B, and press **MENU** to tune. **EXIT** cancels the selection. Tap **#** to mark a frequency for the VFO scan to skip. Tap it again to restore the frequency. The radio keeps the limits, log and marks until power-off.

### Spectrum AM/FM and waterfall

1. Enter **126400** in VFO mode and press **MENU**. Hold **0** with the default shortcut, or open **SCAN/SPECTRUM → SPECTRUM**. In the spectrum view, the digit keys control the sweep.
2. In **AUTO**, the cursor shows **AM** at 126.400 MHz and throughout the band from 118.000 MHz up to but excluding 137.000 MHz. It shows **FM** outside that band. During a sweep, press **MENU → ↑**, then press **MENU** in **AM/FM** to choose a mode. Tap **EXIT** to close the menu.
3. Press **6** to listen manually at the cursor. Tap **0** to resume sweeping. Tap **#** to cycle through **AUTO AUDIO → AUTO SWEEP → RX+SWEEP**. The default is **AUTO AUDIO**. In **RX+SWEEP**, after one second of automatic listening the radio measures the whole band. The adjacent columns update and audio pauses during the sweep. If the previous signal is still above threshold, the radio returns to it. The cursor stays where you placed it and the large **RX** readout shows the received frequency.

### CB grid

1. Open **MENU → CHANNELS / VFO → CB GRID**. The first opening after power-on selects channel **15 AM, 27.135 MHz** in the 40-channel CEPT grid.
2. Use ↑/↓ or enter channel **1–40**, then press MENU to tune VFO A. Use `#` to switch between the five- and zero-ending grids. Channel 15 on the zero-ending grid is **27.130 MHz**. Use `*` to choose AM or FM.
3. For a shortcut, open **MENU → KEYS → LONG-PRESS KEYS**, press the digit you want to assign, choose **CB GRID**, then confirm with MENU. Hold that digit on the home screen to open the grid.
4. Hold EXIT on the grid to leave CB and restore the previous VFO A context. VFO B is independent. The last confirmed CB selection stays available until power-off.

**Experimental CB AM.** AM in the CB grid on VFO A receives on the nominal channel frequency. PTT transmits narrow FM 2 kHz higher. On channel 15, the CEPT grid uses **RX 27.135 → TX 27.137 MHz**, and the zero-ending grid uses **RX 27.130 → TX 27.132 MHz**. In CB FM, both use the nominal channel frequency. VFO B keeps its own settings. Ordinary AM modes still support reception only. Both CB transmit modes use the existing TX checks.

An AM receiver may detect the offset FM signal on the slope of its filter. Reception depends on the receiver's filter and FM deviation. Compatibility on the radio remains to be tested.

### Shortwave AM

Hold `1` to cycle the 6, 3 and 1 kHz filters. Hold `2` to toggle soft mute. In R54 AM, hold `3` to toggle the 100 Hz high-pass filter independently. In ordinary listening these changes keep the current Si4732 frequency.

### Incoming DTMF

In ordinary BK4819 FM reception with audio open, the home-screen popup appears automatically. It retains the most recent 16 symbols for three seconds after the last symbol. It closes when reception mode changes or TX starts. AM, spectrum, shortwave and crossband use no DTMF decode window. Select V, ZVEI and CCIR are removed.

### Numeric MDC1200

1. On the home screen, select A or B. Hold `*` to switch slots. Open **MENU → GPS / SIGNALS → MDC1200** and check the slot in the header.
2. In **MDC TIMING**, choose **OFF**, **START OF TX**, **END OF TX** or **START AND END OF TX**. The initial mode is **OFF**. Confirm with MENU.
3. In **UNIT ID**, enter four hex digits from `0001` through `DEEE`. Tap 0–9 for digits and hold 1–6 for A–F. Use `*` to delete, MENU to accept, and EXIT to cancel. Confirm an empty field to clear the ID.

To send a numeric ID, set a valid UNIT ID for the transmitting slot and enable the desired TX timing. Clearing the ID disables numeric transmission. Confirmed timing and ID are stored separately for A and B.

### Radio name after PTT

1. Open **MENU → SYSTEM / TX → RADIO NAME**. Enter up to 16 uppercase Latin letters, digits or spaces. Tap a digit repeatedly to cycle its characters. For example, `2` cycles A, B, C and 2. Tap `0` for a space or hold a digit to enter the digit itself.
2. Press ↑ to finish the current character, or wait about 650 ms before using the same key for another letter. Use `*` to delete the last character. Press **MENU/OK** to save or EXIT to cancel.
3. Set **SYSTEM / TX → NAME AFTER PTT** to **ON** or **OFF** and confirm with **MENU/OK**. If saving is unconfirmed, check the shown value and retry.

The Roger name and toggle are stored in internal Flash. With an empty journal, the firmware loads usable name and Roger settings from the stock NOR. [Simulated R42 name editor](images/r42/en-radio-name.png)

The radio sends the name on PTT release in the stock RT880 1.16 alphanumeric Roger format. An enabled and configured name takes priority at the end of TX. Numeric MDC1200 can still send at the start when its timing includes that point and the transmitting slot has a valid UNIT ID.

### Separate PA5 audio test

The RX-only PA5 image records a short block of PA5 ADC samples during reception for inspection on a PC. [PA5 test procedure (Russian)](../research/r54/PA5-TEST-RU.txt)

## 6. Return to stock if needed

Rollback through this CPS requires the compatible **stock 1.16 BIN with the SHA256 listed above**. For a different stock version or hardware revision, verify the manufacturer's procedure and matching image in advance. If your radio is compatible with the verified 1.16 image, close other programs, enter the loader with the upper PTT, select that BIN and write it using the same procedure. Start the radio normally after completion.

On the investigated device, writing the MCU application does not overwrite the external channels and calibration. **Reinstalling stock does not repair an already damaged NOR.** Our CPS does not yet write a raw 4 MiB dump or calibration block back to the radio. Damage to those areas needs a separate recovery plan using your saved files; never select them as an MCU firmware image.

| Problem | Next action |
|---|---|
| COM port busy or unavailable | Close all CPS programs. Reconnect the cable's USB end, refresh the list and select the actual port. |
| Read failed | Check normal stock boot. Retry into a new folder and retain the previous capture. |
| Writing interrupted | Keep the log. Re-enter the loader and write the correct complete BIN again. Once erasure has started, normal boot may fail until a write succeeds. |
| New image does not boot | Restore known matching stock through the loader. Do not erase NOR or alter calibration at random. |
| Loader does not appear | Stop and report the model, version, steps and log. Do not try unrelated BIN files. |
