# TinyASR Studio (`tinyasr-gui`)

**TinyASR Studio** is an offline desktop voice-to-text and universal dictation application built in Rust using Dioxus Desktop and `encre-css`, powered by the [`tinyasr`](https://github.com/dkaraush/tinyasr) speech recognition engine.

**استودیو TinyASR** یک نرم‌افزار دسکتاپ کاملاً آفلاین برای تبدیل گفتار به نوشتار و تایپ صوتی در تمامی برنامه‌ها است که از رابط دوزبانه **فارسی و انگلیسی** و بارگذاری مستقیم مدل‌های محلی (`.tzf` و `.tzf.gz`) پشتیبانی می‌کند.

---

## Fork Additions (`aeskiii/tinyasr-gui-obs`)

- **OBS Studio Subtitles Server**: a lightweight local HTTP + Server-Sent Events server runs in a background thread and serves an embedded transparent overlay page for an OBS Browser Source:
  - Browser Source URL: `http://127.0.0.1:8766/` (configurable in **Models & Languages → OBS Studio subtitles**).
  - `GET /` — transparent, bottom-aligned subtitle page (white text with black outline, max 2 lines, auto-hides after 5 seconds of silence).
  - `GET /events` — SSE stream of `{ "partial": "...", "final": "...", "timestamp": ... }` events.
  - `GET /health` — JSON health check.
- **Fixed recognition language selection**: `tinyasr` recognizes exactly one language per session and does not auto-detect between model languages. The old `"auto"` setting silently fell back to the model's first language (English for `en-ru-uk.tzf`); the fork defaults to `ru` when the model supports it, shows only real model languages, persists the choice, and returns an explicit error for missing/unsupported languages.

---

## Key Capabilities

- **100% On-Device Inference**: Speech recognition runs locally on CPU using quantized `int4`/`int8` Zipformer2 SIMD inference and neural Silero VAD. No audio leaves your machine.
- **Bilingual Interface (English & فارسی)**: Instant switch between English (`LTR`) and Persian (`RTL`) across the workspace and system tray menu.
- **Local & Remote Models (`.tzf` & `.tzf.gz`)**:
  - Load your own local `.tzf` or `.tzf.gz` model files (plus local `silero_vad.onnx` / `.onnx.gz` or custom model directories) directly from disk with header validation and automatic language metadata detection.
  - Or download quantized multilingual models on demand from [`dkaraush/tinyasr`](https://github.com/dkaraush/tinyasr) with live progress and cancellation.
- **Write in Active Applications**:
  - Direct layout-independent Unicode typing (X11 `XTest`, Wayland `wtype` fallback, Win32 `SendInput`) or instant clipboard paste (`Ctrl+V` / `Ctrl+Shift+V` in terminals, `Cmd+V` on macOS) with clipboard restoration.
  - Supports both **Finalized Phrases** (committed at pauses) and **Live Streaming** (incremental words refined via `BackSpace` diffing).
- **System Tray & Global Shortcut**: Keep TinyASR running quietly in the tray, switch microphones or models from the tray menu, and toggle dictation anywhere via keyboard shortcut (`Ctrl+Shift+Space` on X11/Windows/macOS, or compositor-bound `tinyasr-gui --toggle` on Wayland).

---

## Wayland Global Shortcut & CLI Control

On Wayland, compositors block X11 global key grabs (`XGrabKey`) inside Wayland-native windows by design. TinyASR Studio runs a per-user single-instance IPC socket (`$XDG_RUNTIME_DIR/tinyasr-gui.sock`, mode `0600`; named pipe on Windows) so you can bind `tinyasr-gui --toggle` directly in your compositor or desktop shortcut settings:

- **niri** (`~/.config/niri/config.kdl`):
  ```kdl
  F9 { spawn "tinyasr-gui" "--toggle"; }
  ```
- **Hyprland** (`~/.config/hypr/hyprland.conf`):
  ```ini
  bind = , F9, exec, tinyasr-gui --toggle
  ```
- **Sway** (`~/.config/sway/config`):
  ```ini
  bindsym F9 exec tinyasr-gui --toggle
  ```
- **GNOME / KDE Plasma**: Add a custom keyboard shortcut running `tinyasr-gui --toggle`.

Available CLI commands: `tinyasr-gui --toggle` (`-t`), `--start`, `--stop`, `--status` (for status bars such as Waybar), `--show`, `--quit`, `--help`, and `--version`.

---

## System Prerequisites (Linux)

- **Arch Linux / Manjaro**:
  ```bash
  sudo pacman -S webkit2gtk-4.1 gtk3 libayatana-appindicator alsa-lib openssl pkgconf
  ```
- **Ubuntu / Debian (24.04+)**:
  ```bash
  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev libasound2-dev libssl-dev pkg-config build-essential
  ```
- **Fedora**:
  ```bash
  sudo dnf install webkit2gtk4.1-devel gtk3-devel libayatana-appindicator-gtk3-devel alsa-lib-devel openssl-devel pkgconf-pkg-config
  ```
- *Optional on native Wayland*: install `wtype` for direct Wayland virtual-keyboard text injection alongside XWayland/clipboard modes.

---

## Building & Testing

```bash
git clone https://github.com/Hr-ArshA/tinyasr-gui.git
cd tinyasr-gui

# Run in development mode
cargo run

# Run unit tests & lints
cargo test
cargo clippy --all-targets -- -D warnings

# Build optimized release binary
cargo build --release
./target/release/tinyasr-gui
```

Settings are stored in `~/.config/tinyasr-gui/settings.json` and managed models default to `~/.local/share/tinyasr-gui/models/`.

---

## Continuous Integration & Releases

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml): Runs `rustfmt`, `clippy`, and `cargo test` across Linux (`xvfb`), Windows, and macOS on pushes and pull requests.
- [`.github/workflows/release.yml`](.github/workflows/release.yml): Builds release artifacts for Linux (`x86_64` & `aarch64` `.tar.gz` + `.deb`), Windows (`x86_64` `.zip`), and macOS (`aarch64` & `x86_64` `.app` / `.dmg` / `.tar.gz`) on `v*` tags or manual dispatch.

---

## Credits & License

- **GUI Application Author**: [Hr-ArshA](https://github.com/Hr-ArshA)
- **Speech Recognition Engine & Models**: [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr)

Licensed under the **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)**.
