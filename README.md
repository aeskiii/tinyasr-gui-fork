# tinyasr-gui-fork

A fork of [Hr-ArshA/tinyasr-gui](https://github.com/Hr-ArshA/tinyasr-gui) for fully offline speech recognition with system-wide voice dictation and live subtitles for OBS Studio.

## Operation Modes

- **Dictation** — types recognized text directly into the active window using native Unicode input (`SendInput` on Windows, XTest on X11, `wtype` on Wayland) or clipboard paste as a fallback. Supports finalized-phrase and live-streaming dictation.
- **OBS** — runs a local HTTP + SSE subtitles server for an OBS Studio Browser Source, without typing into other applications.
- **Both** — simultaneous system dictation and live OBS subtitles.

## Controls

- **Global hotkey:** `Ctrl+Shift+Space` by default (configurable in Settings).
- **System tray:** start/stop dictation, switch microphone or speech model, and open the app.
- **CLI:** `tinyasr-gui-fork --toggle` (also `--start`, `--stop`, `--status`, `--show`, `--quit`, `--help`, `--version`).

On Wayland, bind `tinyasr-gui-fork --toggle` in your compositor's shortcut settings.

## Download

Prebuilt Windows (x86_64) binaries are available on the [Releases](https://github.com/aeskiii/tinyasr-gui-fork/releases) page.

## Build from Source

Requires a Rust toolchain (edition 2024).

```sh
cargo build --release
```

The binary is written to `target/release/tinyasr-gui-fork` (or `tinyasr-gui-fork.exe` on Windows). On Windows, WebView2Loader is statically linked, so the release is a single portable executable.
