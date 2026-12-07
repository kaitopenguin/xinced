<p align="center">
  <img src="dist/Xinced/icon.png" alt="Xinced Icon" width="120" />
</p>

<h1 align="center">Xinced</h1>

<p align="center">
  Lossless Hi-Res audio player & background daemon built in Rust and SDL2 for the <strong>TrimUI Brick Pro</strong> (1024×768).
</p>

<p align="center">
  <img src="https://img.shields.io/badge/rust-2021-orange.svg" alt="Rust 2021" />
  <img src="https://img.shields.io/badge/target-aarch64--linux--gnu-blue.svg" alt="ARM64 Linux" />
  <img src="https://img.shields.io/badge/device-TrimUI%20Brick%20Pro-blueviolet.svg" alt="TrimUI Brick Pro" />
  <img src="https://img.shields.io/badge/license-MIT-green.svg" alt="MIT License" />
</p>

---

## Screenshots

| Library | Now Playing (Split View) |
| :---: | :---: |
| ![Library](docs/screenshots/library.png) | ![Now Playing](docs/screenshots/now_playing.png) |

| Fullscreen Lyrics | Audio & DAC Settings |
| :---: | :---: |
| ![Fullscreen Lyrics](docs/screenshots/lyrics.png) | ![Settings](docs/screenshots/settings.png) |

---

## Features

- **Two-Process Audio Architecture:** `xincedd` runs as a lightweight background ALSA audio daemon while `xinced-ui` renders the 1024×768 SDL2 interface. Closing the UI with `START` keeps playback running in the background.
- **Lossless & Hi-Res Playback:** Decodes `FLAC`, `WAV`, `ALAC`, `M4A`, `MP3`, `OGG`, `OPUS`, `AAC`, and `AIFF` via `symphonia`, with phase-exact 4-point Cubic Hermite resampling + 2nd-order Butterworth anti-aliasing low-pass filtering.
- **TrimUI Brick Pro & USB-C DAC Optimization:**
  - Automatically switches `/sys/devices/platform/soc/usbc0/usb_host` for USB-C DACs (including **Conexant CX31993**) and restores charging mode on exit.
  - Hot-plug detection for both USB-C DACs (`/proc/asound/cards`) and 3.5mm headphones (`/sys/class/switch`, `extcon`), automatically routing Allwinner A133P ALSA mixer paths (`External Speaker Switch`, `LINEOUT Switch`, `Headphone`).
  - **Clean DAC / Bit-Perfect Mode:** Unity-gain playback with EQ/ReplayGain/limiter bypass, zero-fill ring buffer flush on stop/seek, and `F2` quick ALSA stream reset.
- **Synced Lyrics & Spicy Backdrop:** Supports word-synced `.ttml`, enhanced `.elrc`, and `.lrc` with `1.04×` word-sweep pop, `64×64` dual-layer orbital blurred cover-art motion + Adaptive Luminance Scrim (`Spicy Blurred Motion`, `Static Ambient Tint`, `Solid Theme Color`), and live timing offset `-1000..+1000 ms`.
- **8 Now Playing Viewing Modes:** `Split View`, `Only Lyrics`, `Theatre View`, `Visualizer Studio` (64-band FFT Spectrum Bars / Oscilloscope Wave / Radial Halo), `Dual Analog VU Meter` (ballistic needles + `PEAK` LEDs), `Walkman Cassette Tape`, `Vinyl Turntable` (33⅓ RPM + progress tonearm), and `Audiophile Telemetry`.
- **Thermal & Battery Friendly:** Eco/Cool 30fps frame pacing, automatic CPU governor scaling, and Linux display backlight blanking (`Auto Screen Off` / `Screen Off Now`) while keeping audio alive.
- **51 Curated Themes & Bilingual UI:** Instant zero-allocation **English / Tiếng Việt** language switching (persisted to `settings.toml`), **51 themes across 6 design categories** with a live-preview Swatch Gallery, 10-band 64-bit Parametric EQ / AutoEQ, and 6 interactive Settings tabs.

---

## Architecture

```text
crates/
├── xinced-proto/   # Shared IPC frames, TrackMeta, DaemonState, and audio/DAC enums
├── xincedd/        # Background audio daemon: Symphonia decoder, resampler, DSP, ALSA/DAC routing, library scanner
└── xinced-ui/      # 1024×768 SDL2 frontend: fontdue renderer, cover art blur, Spicy Lyrics, raw TrimUI input
```

---

## Controls

| TrimUI Brick Pro | Windows (Test) | Action |
| :--- | :--- | :--- |
| **A** (Right) | `Z` / `Enter` | Confirm / Play / Pause |
| **B** (Bottom) | `X` / `Backspace` / `Esc` | Back / Close modal |
| **X** (Top) / **MENU** | `C` | Context Menu / Rescan |
| **Y** (Left) | `V` | Cycle Now Playing layout |
| **D-Pad** | Arrow keys | Navigate / Seek (`±5s` in Now Playing) |
| **L1 / R1** | `Q` / `E` | Switch tabs / Prev & Next track |
| **L2 / R2** | `1` / `2` | Fast seek (`±15s`) |
| **F1** | `F1` | Quick 5-Band EQ |
| **F2** | `F2` | Reset / Clean Audio DAC |
| **Fn Switch** | `H` / `F3` | Toggle HOLD lock |
| **SELECT** | `Tab` | Sort & Search |
| **START** | `Space` | Exit UI (keep daemon playing) |
| **SELECT + START** | `Shift + Esc` | Quit UI and stop daemon |

---

## Installation (TrimUI Brick Pro)

1. Download the latest `Xinced-*-TrimUI-Brick-Pro.zip` from [Releases](../../releases) (or build from source below).
2. Extract the `Xinced` folder to `/mnt/SDCARD/Apps/Xinced/`.
3. Place your music albums (`.flac`, `.mp3`, `.wav`, `.m4a` + `.ttml`/`.elrc`/`.lrc`) in `/mnt/SDCARD/Music/` (also supports `/mnt/SDCARD/MUSIC` and `/mnt/SDCARD/MEDIA`).
4. Launch **Xinced** from the Apps menu.

---

## Building from Source

### Windows / Desktop Test

```bash
cargo build --release --workspace
```

### TrimUI Brick Pro (`aarch64-unknown-linux-gnu`)

Requires `cargo-zigbuild`, `zig`, and an ARM64 sysroot providing `libasound.so` and `libSDL2.so` in `target/arm64-sysroot`:

```bash
PKG_CONFIG_ALLOW_CROSS=1 \
PKG_CONFIG_PATH="$PWD/target/arm64-sysroot/usr/lib/aarch64-linux-gnu/pkgconfig" \
RUSTFLAGS="-C target-cpu=cortex-a53 -C target-feature=+neon,+crc -C link-arg=-Wl,--allow-shlib-undefined -L $PWD/target/arm64-sysroot/usr/lib/aarch64-linux-gnu" \
cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.28 --workspace
```
