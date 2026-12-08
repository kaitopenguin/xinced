<p align="center">
  <img src="dist/Xinced/icon.png" alt="Xinced Icon" width="120" />
</p>

<h1 align="center">Xinced</h1>

<p align="center">
  Lossless Hi-Res audio player, live word-synced lyrics engine, and background ALSA audio daemon built in Rust &amp; SDL2 for the <strong>TrimUI Brick Pro</strong> (1024×768).
</p>

<p align="center">
  <a href="https://github.com/kaitopenguin/xinced/actions/workflows/ci-release.yml"><img src="https://github.com/kaitopenguin/xinced/actions/workflows/ci-release.yml/badge.svg" alt="Build Status" /></a>
  <a href="https://github.com/kaitopenguin/xinced/releases/latest"><img src="https://img.shields.io/github/v/release/kaitopenguin/xinced?label=latest%20release&color=blueviolet" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-red.svg" alt="PolyForm Noncommercial 1.0.0" /></a>
  <img src="https://img.shields.io/badge/target-TrimUI%20Brick%20Pro%20%7C%20ARM64-blue.svg" alt="TrimUI Brick Pro | ARM64" />
  <img src="https://img.shields.io/badge/rust-2021-orange.svg" alt="Rust 2021" />
</p>

---

## Screenshots

| Liner Editorial Split View | Fullscreen Spicy Lyrics |
| :---: | :---: |
| ![Split View](docs/screenshots/split_view_liner.png) | ![Fullscreen Lyrics](docs/screenshots/fullscreen_spicy_lyrics.png) |

| Walkman Cassette (Melody Waveform) | Vinyl Turntable (33.3 RPM) |
| :---: | :---: |
| ![Walkman Cassette](docs/screenshots/walkman_cassette.png) | ![Vinyl Turntable](docs/screenshots/vinyl_classic_black.png) |

| Theatre View (Blurred Orbital Backdrop) | Audiophile Audio &amp; DAC Settings |
| :---: | :---: |
| ![Theatre Mode](docs/screenshots/theatre_view.png) | ![Audio & DAC Settings](docs/screenshots/audiophile_dsp_settings.png) |

| Minimalist Startup Library Scan | Background Daemon Power &amp; Exit Options |
| :---: | :---: |
| ![Startup Scan](docs/screenshots/startup_scan.png) | ![Power & Exit Modal](docs/screenshots/exit_confirm.png) |

---

## Key Features

- **Zero-Stutter Async Asset &amp; Lyrics Pipeline:** Cover art extraction (`340×340` / `360×360` SDF rounded art + `64×64` orbital blur) and `.ttml`/`.elrc`/`.lrc` parsing run on a dedicated background worker thread with `< 5s` look-ahead pre-warming, strict word-wrapping, and optical ink-box glyph centering (`CachedText`) + crisp pixel rendering (`SDL_RENDER_SCALE_QUALITY="0"` for `< 24px` UI text).
- **What's New in v0.2:**
  - **Minimalist Startup Scan Splash (`StartupScanView`):** Instant dark boot splash with tracked `xinced` logotype, live folder/file scan counter (`ScanProgressUpdate`), and `380×3px` progress indicator.
  - **Power &amp; Background Playback Control (`ExitConfirmModal`):** Compact rail-aligned Power button on Library screen with choices to **Exit UI &amp; Keep Music Playing** (freeing GPU/RAM for gaming), **Quit &amp; Stop Everything** (30ms smooth audio fade-out + `ShutdownDaemon`), and automatic IPC daemon reconnect in `launch.sh`.
  - **Cassette Tape Melody Oscilloscope &amp; Dual Shells:** Smoked translucent &amp; brushed silver cassette views whose center tape-window waveform reacts dynamically to `spectrum_64` real-time audio harmonics.
  - **Audiophile Vinyl Turntable &amp; Theatre View:** 380px SDF rotating vinyl/full-bleed album disc with specular sheen &amp; tonearm, plus minimalist Theatre Mode with blurred orbital backdrop and auto-hiding transport pill.
  - **Windows Hardware Emulator Panel:** Interactive side control deck (`emulator_panel.rs`) + `--screenshot-demo` headless showcase generator for local Windows previewing.
- **TrimUI Brick Pro &amp; USB-C DAC Audio Engine (`xincedd`):**
  - Routes internal Speaker &amp; 3.5mm jack cleanly through ALSA `default` / `plug:dmix` (`48 kHz`), leaving TrimUI firmware headphone switching untouched so nothing is accidentally muted.
  - Exclusive direct `hw:X,0` ALSA path + automatic USB-C host mode switching for external USB DACs (including **Conexant CX31993**), restoring charging mode cleanly on exit.
  - Unity-gain single-stage linear volume (`100% = 1.0`, `0.0 dB`), zero-dB ReplayGain default, **Output Preamp / Master Gain (`0 dB` to `+12 dB`)**, and live **Peak Output Level (`dBFS`)** telemetry right next to the volume bar.
- **8 Now Playing Viewing Modes (`Y`):** `Split View`, `Only Lyrics` (Fullscreen `1024×768` word-sweep pop), `Theatre View` (360×360 SDF art &amp; word-wrapped lyrics spotlight), `Visualizer Studio` (64-band FFT Spectrum / Oscilloscope / Radial Halo), `Dual Analog VU Meter`, `Walkman Cassette` (Smoked Translucent / Brushed Silver with melody-driven waveform), `Vinyl Turntable` (33.3 RPM Classic Black / Full-Bleed Album Disc), and `Audiophile Telemetry`.
- **Background Daemon Power &amp; Live Startup Scan:** Minimalist `StartupScanView` progress splash on cold boot, compact Library rail Power menu (`ExitConfirmModal` with background keep-alive or 30ms fade-out `ShutdownDaemon`), and automatic IPC reconnect in `launch.sh`.
- **64-bit DSP &amp; Equalizer:** 10-band Parametric EQ (`20 Hz–20 kHz`, `-12..+12 dB`, `Q`), AutoEQ `.txt` loader (`eq_profiles/`), Bauer binaural crossfeed, `TPDF` / Noise-Shaping dither, 4-point Cubic Hermite resampler, and Clean DAC / Bit-Perfect bypass with zero-fill buffer &amp; Biquad state flush.
- **51 Curated Themes &amp; Bilingual UI:** Instant **English / Tiếng Việt** toggle in *Appearance* and *Controls* (persisted to `settings.toml`), plus 51 themes across 6 categories with optical ink-box glyph centering and crisp small-UI font rendering.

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

1. Download `Xinced-v0.2-TrimUI-Brick-Pro.zip` from [Releases](../../releases).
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

---

## Contributing &amp; Credits

We warmly welcome bug reports, firmware/USB-C DAC test logs (**StockOS**, **CrossMix OS**, **NextUI**, **SpruceOS**), new UI themes, lyrics parser improvements, and Pull Requests from the handheld audio community! You can build and test everything directly on Windows or Linux PC without needing a physical console.

- Read **[CONTRIBUTING.md](CONTRIBUTING.md)** for Quick Start PC simulator setup, the TrimUI keymap, ARM64 cross-compilation instructions, and our **7 Golden Rules**.
- Found a glitch or want to suggest a feature / test a new USB DAC chip? Open a structured report on **[GitHub Issues](https://github.com/kaitopenguin/xinced/issues)**.

### Contributors &amp; Credits
Every developer whose Pull Request is merged is credited here and inside the in-app **About** screen:
- **Lâm Hải Thắng** ([@kaitopenguin](https://github.com/kaitopenguin)) — Creator, Core Audio Engine &amp; UI Architecture
- *Community contributors welcome — submit a PR via [CONTRIBUTING.md](CONTRIBUTING.md)!*
