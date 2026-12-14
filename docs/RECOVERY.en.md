# Return to stock firmware

[Project home](../README.md) · [Deutsch](RECOVERY.de.md) · [Русский](RECOVERY.ru.md)

[First installation of R65 from stock firmware](GETTING-STARTED.en.md) · [Update and keep settings](UPDATING.en.md)

This procedure reinstalls the stock MCU application through the bootloader. If the radio fails to start after writing R65, use the verified image for your board. Keep the previous write log.

The project is still in pre-alpha. **This build has not been tested on a radio.** Before updating, keep a copy of the personalized image that worked on your radio. [Previous release: R64](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64) · Archive: [R63](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r63)

## Stock 1.16 BIN

[Download the stock 1.16 BIN](https://raw.githubusercontent.com/nicsure/RT880-FlasherX/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin) · [nicsure’s archive](https://github.com/nicsure/RT880-FlasherX/blob/915545ae89f4a7547f6cea37408a5ba1d48e21f6/RT-880_Upgrade_V1_16_250915.bin)

Expected file size is **251904 bytes**. SHA-256

```text
eaef215cc7084dcd94281bbffb7ab6e2dd1e79ce135f01c90e3dbc691dd16bfc
```

Place the file named `RT-880_Upgrade_V1_16_250915.bin` in a `recovery` folder beside `UV98-CPS.exe` (create the folder if needed). **Save stock BIN 1.16…** can then make a separate copy; CPS checks its SHA. You can also select this original BIN directly on the Firmware tab. Do not rename another version to this filename.

## Write through the bootloader

1. Confirm your hardware revision and its compatibility with 1.16. For another revision, obtain the correct procedure and file from the manufacturer. If compatibility is unclear, stop before writing and [open a GitHub issue](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/issues/new).
2. Keep your original backups. Close the stock CPS and Radio Tuning Software. In UV98-CPS, open **Firmware → Select BIN…** and select the verified stock 1.16 file. CPS checks the SHA-256.
3. Turn off the radio, hold the **upper PTT**, switch on and release PTT after 2–3 seconds. The investigated board shows a black screen and green LED in bootloader mode.
4. Choose the cable’s COM port, confirm bootloader readiness and click **Write firmware** once. Wait for **246/246 blocks and the completion message**. Keep the radio powered, cable connected and CPS open while writing.
5. Switch off for 3 seconds and restart with PTT released. Check the stock version, channels and reception. Keep the write log.

On the investigated device, writing the MCU application does not overwrite the external channels and calibration. **Reinstalling stock does not repair an already damaged NOR.** Our CPS does not yet write a raw 4 MiB dump or calibration block back to the radio. Damage to those areas needs a separate recovery plan using your saved files; never select them as an MCU firmware image.

## If something goes wrong

| Problem | Next action |
|---|---|
| COM port busy or unavailable | Close all CPS programs. Reconnect the cable's USB end, refresh the list and select the actual port. |
| Read failed | Check normal stock boot. Retry into a new folder and retain the previous capture. |
| Writing interrupted | Keep the log. Re-enter the loader and write the correct complete BIN again. Once erasure has started, normal boot may fail until a write succeeds. |
| New image does not boot | Restore known matching stock through the loader. Do not erase NOR or alter calibration at random. |
| Loader does not appear | Stop and report the model, version, steps and log. Do not try unrelated BIN files. |
