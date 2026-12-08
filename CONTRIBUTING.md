# Contributing to Xinced

Thank you for your interest in improving **Xinced**! You do **not** need to own a physical TrimUI Brick Pro console to build, run, debug, or contribute features and UI fixes — the full application runs natively on Windows and Linux Desktop with an interactive hardware simulator panel.

---

## 1. Quick Start on PC (No Handheld Required)

### Prerequisites
- **Rust** (stable toolchain, 2021 edition) with `clippy`
- **Python 3.10+** with `Pillow` (`pip install pillow`) to regenerate UI vector icons & download bundled fonts
- **Linux Desktop only:** `sudo apt-get install -y libsdl2-dev libasound2-dev pkg-config`
- **Windows only:** Visual Studio C++ Build Tools / MSVC (SDL2 compiles automatically via `sdl2`'s `bundled` feature)

### Build & Run Locally

```bash
# 1. Generate 24px/32px vector PNG icons and verify font assets
python3 scripts/generate_assets.py   # or: python scripts/generate_assets.py

# 2. Verify zero clippy warnings and run all unit tests
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 3. Launch the Windows / Desktop Simulator UI (auto-spawns xincedd daemon)
mkdir -p music   # drop .flac/.mp3/.wav + .lrc/.elrc/.ttml tracks here
cargo run --release --bin xincedd -- &
cargo run --release --bin xinced-ui
```

> Tip: On Windows, `xinced-ui.exe` automatically starts `xincedd.exe` from the same directory over loopback TCP (`127.0.0.1:47391`) and opens an interactive hardware button panel alongside the `1024×768` display.

### Hardware Button → Keyboard Mapping

| TrimUI Brick Pro Control | PC Keyboard Shortcut | Action |
| :--- | :--- | :--- |
| **D-Pad (Up / Down / Left / Right)** | `Arrow Keys` | Navigate lists, adjust EQ, seek `±5s` |
| **A** (Right face button) | `Z` or `Enter` | Confirm / Play / Pause |
| **B** (Bottom face button) | `X`, `Backspace`, or `Esc` | Back / Close modal |
| **X** (Top face button) / **MENU** | `C` | Context Menu (Favorite, Album, Rescan, Quick Options) |
| **Y** (Left face button) | `V` | Cycle Now Playing viewing mode |
| **L1 / R1** | `Q` / `E` | Switch Settings tabs / Previous & Next track |
| **L2 / R2** | `1` / `2` | Fast seek (`±15s`) / Jump lyrics |
| **VOL + / VOL -** | `+` / `-` | Master volume control (`0%–100%`) |
| **F1** | `F1` | Open 5-Band EQ & Sleep Timer |
| **F2** | `F2` | Clean & Reset ALSA DAC stream |
| **Fn HOLD Switch** | `H` or `F3` | Lock / Unlock physical inputs (HOLD mode) |
| **SELECT** | `Tab` | Sort & Virtual-Keyboard Search |
| **START** | `Space` or `F10` | Open Power & Exit modal (Exit UI / Stop Daemon) |
| **SELECT + START** | `Shift + Esc` | Force-stop both UI & background audio daemon |

---

## 2. Cross-Compiling for TrimUI Brick Pro (`aarch64-unknown-linux-gnu`)

The TrimUI Brick Pro uses an Allwinner A133P (`cortex-a53`, `aarch64-unknown-linux-gnu`, glibc `2.28` compatible).

```bash
# Install Zig and cargo-zigbuild once
cargo install cargo-zigbuild
rustup target add aarch64-unknown-linux-gnu

# Prepare ARM64 libasound & libSDL2 dev headers/libraries (Ubuntu/Debian host or target/arm64-sysroot)
PKG_CONFIG_ALLOW_CROSS=1 \
PKG_CONFIG_PATH="$PWD/target/arm64-sysroot/usr/lib/aarch64-linux-gnu/pkgconfig" \
RUSTFLAGS="-C target-cpu=cortex-a53 -C target-feature=+neon,+crc -C link-arg=-Wl,--allow-shlib-undefined -L $PWD/target/arm64-sysroot/usr/lib/aarch64-linux-gnu" \
cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.28 --workspace

# Stage into dist/Xinced/
cp target/aarch64-unknown-linux-gnu/release/xincedd dist/Xinced/xincedd
cp target/aarch64-unknown-linux-gnu/release/xinced-ui dist/Xinced/xinced-ui
```

Ensure `dist/Xinced/launch.sh` uses Unix `LF` line endings and executable permissions (`chmod +x`) before copying `/dist/Xinced` to `/mnt/SDCARD/Apps/Xinced/`.

---

## 3. Architecture & The 7 Golden Rules (Mandatory for PRs)

```text
crates/
├── xinced-proto/   # IPC messages (Unix socket / TCP), TrackMeta, DaemonState, Audio enums
├── xincedd/        # Headless ALSA daemon: Symphonia decoder, Hermite resampler, 64-bit DSP, USB DAC
└── xinced-ui/      # 1024×768 SDL2 frontend: AssetWorker thread, fontdue optical cache, views, input
```

All Pull Requests are checked by GitHub Actions CI and must uphold these **7 Golden Rules**:

1. **Strict Zero-Panic & Zero-Warning Discipline:** `Cargo.toml` enforces `unwrap_used = "deny"`, `expect_used = "deny"`, and `panic = "deny"`. Handle every `Option` and `Result` gracefully, and confirm `cargo clippy --workspace --all-targets -- -D warnings` + `cargo test --workspace` pass cleanly.
2. **Never Block the 60fps UI Thread:** Keep file I/O, image decoding, blur generation, lyric parsing, and library scans off the render loop (delegate to `asset_worker.rs` or `xincedd` background tasks).
3. **Never Touch `card 0` Mixer Registers (`amixer`):** Leave internal speaker and 3.5mm jack hardware switching to StockOS/CrossMix firmware via ALSA `default`/`plug:dmix`. Open external USB-C DACs exclusively via `plughw:<card_id>,0` (`card_id >= 1`) and restore USB role cleanly on exit.
4. **Lock-Free & Glitch-Free Seek Pipeline:** Respect `seek_generation: Arc<AtomicU64>` ring-buffer coalescing, bounded decoder `send_timeout`, clamped `symphonia::seek` recovery, and Biquad EQ state resets on seek.
5. **Respect the `1024×768` (4:3) Canvas & Optical Alignment:** Always constrain labels with `truncate_to_width` / `wrap_text_to_width`, clip scrolling containers with `canvas.set_clip_rect(...)`, and center pills/buttons using `FontEngine::draw_text_centered_*` so nothing clips or collides with borders.
6. **Unicode & CJK Glyph Readiness:** Support Latin, Vietnamese diacritics, and Japanese/Korean/Chinese metadata/lyrics via `Inter`, `JetBrainsMono`, and `FallbackCJK.ttf` — avoid raw symbol codepoints missing from bundled fonts (use crisp vector primitives or ASCII fallbacks).
7. **Clean Commits & Repository Hygiene:** Never commit compiled binaries inside `dist/Xinced/`, music libraries, logs, or local AI/scratch notes such as `MASTER_PROMPT.md`. Keep `dist/Xinced/launch.sh` as LF.

---

## 4. Attribution & License (`PolyForm Noncommercial License 1.0.0`)

Xinced is released under the [**PolyForm Noncommercial License 1.0.0**](LICENSE) to protect the handheld homebrew community from unauthorized commercial bundling, paid SD-card resellers, and closed-source hardware forks.

- Everyone is free to use, study, fork, modify, and contribute improvements for personal and non-commercial use.
- **Community Recognition:** Every contributor whose Pull Request is merged into `main` is formally credited in the **Contributors / Credits** section of [README.md](README.md) as well as the in-app **About** section inside Settings.
