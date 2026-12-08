<p align="center">
  <img src="dist/Xinced/icon.png" alt="Xinced Icon" width="120" />
</p>

<h1 align="center">Xinced</h1>

<p align="center">
  Lossless Hi-Res audio player, live word-synced lyrics engine, and background ALSA audio daemon built in Rust &amp; SDL2 for the <strong>TrimUI Brick Pro</strong> (1024×768).
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.1-blueviolet.svg" alt="Version 0.1" />
  <img src="https://img.shields.io/badge/rust-2021-orange.svg" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/target-aarch64--linux--gnu-blue.svg" alt="ARM64 Linux" />
  <img src="https://img.shields.io/badge/device-TrimUI%20Brick%20Pro-blueviolet.svg" alt="TrimUI Brick Pro" />
  <img src="https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-red.svg" alt="PolyForm Noncommercial 1.0.0" />
</p>

---

## Screenshots

| Liner Editorial Split View | Fullscreen Spicy Lyrics |
| :---: | :---: |
| ![Split View](docs/screenshots/split_view_liner.png) | ![Fullscreen Lyrics](docs/screenshots/fullscreen_spicy_lyrics.png) |

| Walkman Cassette Mode | Audiophile Audio &amp; DAC Settings |
| :---: | :---: |
| ![Walkman Cassette](docs/screenshots/walkman_cassette.png) | ![Audio & DAC Settings](docs/screenshots/audiophile_dsp_settings.png) |

---

## Key Features

- **Zero-Stutter Async Asset &amp; Lyrics Pipeline:** Cover art extraction (`340×340` SDF corners + `64×64` orbital blur) and `.ttml`/`.elrc`/`.lrc` parsing run on a dedicated background worker thread with `< 5s` look-ahead pre-warming and progressive per-frame glyph caching — keeping the UI rock-solid at 30/60fps without blocking track transitions.
- **TrimUI Brick Pro &amp; USB-C DAC Audio Engine (`xincedd`):**
  - Routes internal Speaker &amp; 3.5mm jack cleanly through ALSA `default` / `plug:dmix` (`48 kHz`), leaving TrimUI firmware headphone switching untouched so nothing is accidentally muted.
  - Exclusive direct `hw:X,0` ALSA path + automatic USB-C host mode switching for external USB DACs (including **Conexant CX31993**), restoring charging mode cleanly on exit.
  - Unity-gain single-stage linear volume (`100% = 1.0`, `0.0 dB`), zero-dB ReplayGain default, **Output Preamp / Master Gain (`0 dB` to `+12 dB`)**, and live **Peak Output Level (`dBFS`)** telemetry right next to the volume bar.
- **8 Now Playing Viewing Modes (`Y`):** `Split View`, `Only Lyrics` (Fullscreen `1024×768` word-sweep pop), `Theatre View`, `Visualizer Studio` (64-band FFT Spectrum / Oscilloscope / Radial Halo), `Dual Analog VU Meter`, `Walkman Cassette`, `Vinyl Turntable` (33⅓ RPM), and `Audiophile Telemetry`.
- **64-bit DSP &amp; Equalizer:** 10-band Parametric EQ (`20 Hz–20 kHz`, `-12..+12 dB`, `Q`), AutoEQ `.txt` loader (`eq_profiles/`), Bauer binaural crossfeed, `TPDF` / Noise-Shaping dither, 4-point Cubic Hermite resampler, and Clean DAC / Bit-Perfect bypass with zero-fill buffer &amp; Biquad state flush.
- **51 Curated Themes &amp; Bilingual UI:** Instant **English / Tiếng Việt** toggle in *Appearance* and *Controls* (persisted to `settings.toml`), plus 51 themes across 6 categories with color swatch cards and live preview.

---

## Architecture

```text
crates/
├── xinced-proto/   # Shared Unix/TCP IPC frames, TrackMeta, DaemonState (with Peak dBFS), audio enums
├── xincedd/        # Background ALSA daemon: Symphonia decoder, Cubic Hermite resampler, 64-bit DSP, USB DAC routing
└── xinced-ui/      # 1024×768 SDL2 frontend: background AssetWorker, fontdue progressive cache, Spicy Lyrics, TrimUI input
```

---

## Controls

| TrimUI Brick Pro | Windows (Test) | Action |
| :--- | :--- | :--- |
| **A** (Right) | `Z` / `Enter` | Confirm / Play / Pause |
| **B** (Bottom) | `X` / `Backspace` / `Esc` | Back / Close modal |
| **X** (Top) / **MENU** | `C` | Context Menu / Quick Options |
| **Y** (Left) | `V` | Cycle Now Playing viewing mode |
| **D-Pad** | Arrow keys | Navigate / Seek (`±5s` in Now Playing) |
| **L1 / R1** | `Q` / `E` | Switch Settings tabs / Prev &amp; Next track |
| **L2 / R2** | `1` / `2` | Fast seek (`±15s`) |
| **VOL + / VOL -** | `+` / `-` | Hardware volume control (`0%–100%`) |
| **F1** | `F1` | Quick 5-Band EQ &amp; Sleep timer |
| **F2** | `F2` | Clean &amp; Reset ALSA DAC stream |
| **Fn Switch** | `H` / `F3` | Toggle Key HOLD lock |
| **SELECT** | `Tab` | Sort &amp; Search |
| **START** | `Space` | Exit UI (daemon continues playing) |
| **SELECT + START** | `Shift + Esc` | Quit UI and stop audio daemon |

---

## Installation (TrimUI Brick Pro)

1. Download `Xinced-v0.1-TrimUI-Brick-Pro.zip` from [Releases](../../releases).
2. Extract the `Xinced` folder to `/mnt/SDCARD/Apps/Xinced/`.
3. Place your music library (`.flac`, `.wav`, `.alrc`/`.m4a`, `.mp3`, `.ogg`, `.opus` + `.ttml`/`.elrc`/`.lrc`) in `/mnt/SDCARD/Music/`.
4. Launch **Xinced** from the Apps menu.

---

## Building from Source

### Windows (Local Preview &amp; Tests)

```bash
cargo test --workspace
cargo build --release --workspace
```

### TrimUI Brick Pro (`aarch64-unknown-linux-gnu`)

Requires `cargo-zigbuild`, `zig`, and an ARM64 sysroot containing `libasound.so` and `libSDL2.so` in `target/arm64-sysroot`:

```bash
PKG_CONFIG_ALLOW_CROSS=1 \
PKG_CONFIG_PATH="$PWD/target/arm64-sysroot/usr/lib/aarch64-linux-gnu/pkgconfig" \
RUSTFLAGS="-C target-cpu=cortex-a53 -C target-feature=+neon,+crc -C link-arg=-Wl,--allow-shlib-undefined -L $PWD/target/arm64-sysroot/usr/lib/aarch64-linux-gnu" \
cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.28 --workspace
```

---

## License

**Xinced** is licensed under the **PolyForm Noncommercial License 1.0.0** — Copyright (c) 2026 **Lâm Hải Thắng**. See [LICENSE](LICENSE) for the full text.

- **Personal & Non-Commercial Use:** Individual users are free to download, use, modify, and build Xinced from source for their own **TrimUI Brick Pro** or personal devices.
- **No Commercial Redistribution:** Selling this software, bundling it with paid ads, or pre-installing it on commercial SD card packs or retail handheld consoles for profit is strictly prohibited without a written commercial license from the author (**Lâm Hải Thắng**).
- **Third-Party Open-Source Libraries:** Open-source Rust dependencies and fonts are credited in [THIRD_PARTY_NOTICES.txt](dist/Xinced/THIRD_PARTY_NOTICES.txt).
