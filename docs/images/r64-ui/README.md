# Home screen simulator gallery

These are six 240 × 320 frames from the Russian Windows host renderer for the [R64 UI and DSB experimental prerelease](https://github.com/YaziAranea/RT880-UV98-Rust-Firmware/releases/tag/r64-ui-dsb). Channels, names, signals, battery readings and the TX state are synthetic, not observations from a radio.

Render source: `3236dd8ab00fcf0390cb8cc2114677cc8bed2034`. To reproduce the frames, check out that firmware revision and run the renderer test with the output directory enabled:

```powershell
$env:RT880_HOME_GALLERY = Join-Path (Get-Location) 'home-gallery'
cargo test -p uv98-handheld-ui --lib --features locale-all russian_home_gallery_and_nonoverlap
```

The test writes PPM frames. These PNGs preserve the same pixels at the original resolution.

### Idle with a long channel name

![Idle with a long channel name](ru-sim-idle.png)

### A selected; B receiving

![A selected; B receiving](ru-sim-rx-b.png)

### Incoming DTMF shown in the header

![Incoming DTMF shown in the header](ru-sim-dtmf.png)

### Received radio name shown in the header

![Received radio name shown in the header](ru-sim-name.png)

### Simulated transmission on B

![Simulated transmission on B](ru-sim-tx-b.png)

### Low battery and an input warning

![Low battery and an input warning](ru-sim-battery.png)
