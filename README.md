# TinyASR Studio (`tinyasr-gui`)

**TinyASR Studio** is an offline desktop voice-to-text and universal dictation application built in Rust using Dioxus Desktop and `encre-css`, powered by the [`tinyasr`](https://github.com/dkaraush/tinyasr) speech recognition engine.

**استودیو TinyASR** یک نرم‌افزار دسکتاپ کاملاً آفلاین برای تبدیل گفتار به نوشتار و تایپ صوتی در تمامی برنامه‌ها است که از رابط دوزبانه **فارسی و انگلیسی** و بارگذاری مستقیم مدل‌های محلی (`.tzf` و `.tzf.gz`) پشتیبانی می‌کند.

---

> **Fork:** [`aeskiii/tinyasr-gui-obs`](https://github.com/aeskiii/tinyasr-gui-obs) — a fork of [`Hr-ArshA/tinyasr-gui`](https://github.com/Hr-ArshA/tinyasr-gui) with an **OBS Studio subtitles server**, **dedicated OBS Subtitles & Themes tabs** and a **fix for multilingual recognition language selection**. Prebuilt Windows builds: [Releases](https://github.com/aeskiii/tinyasr-gui-obs/releases).

---

## Fork Additions (`aeskiii/tinyasr-gui-obs`)

This fork is based on upstream `v0.3.0` and is published at **[aeskiii/tinyasr-gui-obs](https://github.com/aeskiii/tinyasr-gui-obs)**. Ready-to-run Windows x86_64 builds are attached to the **[Releases](https://github.com/aeskiii/tinyasr-gui-obs/releases)** page.

**Кратко:** форк добавляет локальный сервер субтитров для OBS Studio (HTTP + SSE на `127.0.0.1:8766`) с прозрачной страницей для Browser Source, выносит настройки OBS в отдельную вкладку, добавляет вкладку выбора темы (тёмная, светлая, Nord, Sepia) и исправляет выбор языка распознавания — по умолчанию используется `ru`, если модель его поддерживает, без тихого отката на первый язык модели (английский).

### OBS Studio subtitles server

A lightweight local HTTP + Server-Sent Events server runs in a background thread (without blocking the UI or the audio/ASR worker) and serves an embedded transparent overlay page for an OBS Studio **Browser Source**.

> The server is **disabled by default**. Enable it in the dedicated **OBS Subtitles** tab (setting `obs_enabled`) and optionally change the port (setting `obs_port`, default `8766`). The server listens on `127.0.0.1` only. When the server is running, the tab shows an `ON` badge in the sidebar.

**OBS setup:**

1. In OBS Studio, add a **Browser Source** and set **URL** to `http://127.0.0.1:8766/` (use your configured port if changed).
2. Set width/height to your canvas (for example `1920 × 1080`); the page has a transparent background and the subtitles are bottom-aligned.
3. Optional: enable **"Shutdown source when not visible"** or keep the source running; the overlay reconnects to the SSE stream automatically.
4. Start dictation in TinyASR Studio — recognized text appears as white text with a black outline, up to 2 lines, and hides automatically after 5 seconds of silence.

**HTTP endpoints:**

| Endpoint | Description |
| --- | --- |
| `GET /` (also `/index.html`, `/subtitles.html`) | Embedded transparent, bottom-aligned subtitle overlay page |
| `GET /events` | Server-Sent Events stream; each `data:` JSON payload is `{ "partial": "...", "final": "...", "timestamp": <unix-ms> }` |
| `GET /health` | JSON health probe: `{ "ok": true, "service": "tinyasr-obs-subtitles", "timestamp": <unix-ms> }` |
| `GET /favicon.ico` | `204 No Content` |

**Configuration** (`settings.json`):

- Linux/macOS: `~/.config/tinyasr-gui/settings.json`
- Windows: `%APPDATA%\tinyasr-gui\settings.json`

```json
{
  "language": "ru",
  "theme": "dark",
  "obs_enabled": true,
  "obs_port": 8766
}
```

Legacy/empty `obs_port` values and the old default `8765` are migrated to `8766`.

### Dedicated OBS & Themes tabs

- **OBS Subtitles** — the settings for the subtitles server (toggle, port, Browser Source URL) live in their own sidebar tab instead of being buried inside Models & Languages.
- **Themes** — a theme picker with live preview cards. Available palettes: **Dark** (classic zinc + teal), **Light** (clean light + teal), **Nord** (arctic blue dark palette with frost-cyan accent) and **Sepia** (warm paper palette with amber accent). The selected theme is stored in `settings.json` as `theme` (`dark` / `light` / `nord` / `sepia`); legacy configs without `theme` are migrated from `dark_mode`.

### Fixed recognition language selection

`tinyasr` recognizes exactly one language per session and does not auto-detect between model languages. The old `"auto"` setting silently fell back to the model's first language (English for `en-ru-uk.tzf`). This fork:

- removes the fake `"auto"` option from the language selector;
- defaults to `ru` when the loaded model supports it;
- shows only the real languages declared by the model and persists the choice;
- returns an explicit error when the requested language is missing or unsupported by the model.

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
git clone https://github.com/aeskiii/tinyasr-gui-obs.git
cd tinyasr-gui-obs

# Run in development mode
cargo run

# Run unit tests & lints
cargo test
cargo clippy --all-targets -- -D warnings

# Build optimized release binary
cargo build --release
./target/release/tinyasr-gui
```

Settings are stored in `~/.config/tinyasr-gui/settings.json` (`%APPDATA%\tinyasr-gui\settings.json` on Windows) and managed models default to `~/.local/share/tinyasr-gui/models/`.

### Building on Windows (GNU toolchain)

The fork's Windows release is built with the Rust GNU toolchain (`x86_64-pc-windows-gnu`) and a MinGW-w64 / WinLibs GCC toolchain:

- make sure `gcc`, `dlltool` and `windres` from WinLibs/MinGW-w64 are first in `PATH` before running `cargo build --release`;
- the resulting executable dynamically loads `WebView2Loader.dll`, so `WebView2Loader.dll` must be placed next to `tinyasr-gui.exe` (it is bundled in the release archive);
- the WebView2 Runtime must be installed on the target machine (it ships with current Windows 10/11).

---

## Continuous Integration & Releases

- [`.github/workflows/ci.yml`](.github/workflows/ci.yml): Runs `rustfmt`, `clippy`, and `cargo test` across Linux (`xvfb`), Windows, and macOS on pushes and pull requests.
- [`.github/workflows/release.yml`](.github/workflows/release.yml): Builds release artifacts for Linux (`x86_64` & `aarch64` `.tar.gz` + `.deb`), Windows (`x86_64` `.zip`), and macOS (`aarch64` & `x86_64` `.app` / `.dmg` / `.tar.gz`) on `v*` tags or manual dispatch.
- **Fork releases**: published on the [fork's Releases page](https://github.com/aeskiii/tinyasr-gui-obs/releases) with attached Windows x86_64 archive (`tinyasr-gui-<version>-obs-windows-x86_64.zip`, containing `tinyasr-gui.exe`, `WebView2Loader.dll`, `README.md`, `LICENSE`) and `SHA256SUMS.txt`.

---

## Credits & License

- **GUI Application Author**: [Hr-ArshA](https://github.com/Hr-ArshA)
- **Fork Maintainer**: [aeskiii](https://github.com/aeskiii)
- **Speech Recognition Engine & Models**: [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr)

Licensed under the **[GNU General Public License v3.0 or later (GPL-3.0-or-later)](LICENSE)**.
