<div align="center">
  <img src="assets/sboard.png" alt="S&amp;Board logo" width="80" height="80">
  <h1>S&amp;Board</h1>
  <p>A lightweight, native Windows soundboard built in Rust.</p>
</div>

![Version](https://img.shields.io/badge/version-0.3.6-287e72)
![Platform](https://img.shields.io/badge/platform-Windows%2011%20x64-0078D4)
![License](https://img.shields.io/badge/license-MIT-blue)

S&Board is an offline-first soundboard for games, voice chat and streaming. It plays through existing Windows audio endpoints, including the virtual inputs provided by Voicemeeter Banana. No separate driver, account, browser engine or subscription is required.

**This repository distributes source code, not precompiled executables.** Build the application yourself using the instructions below.

## Features

- Compact, searchable soundboards with favorites, square artwork and individual volume controls.
- Drag and drop local audio files and folders into the application. Move sounds between boards by dragging a tile to a named board.
- Custom per-sound global keyboard shortcuts, a global enable/disable switch and configurable stop-all shortcut.
- Click to play/stop, plus restart, overlap, toggle and loop shortcut behaviors.
- Streaming decoding and disk-backed capture: no fixed clip or recording duration maximum. Optional silence splitting; disk space and media-container limits still apply.
- WAV, MP3, FLAC, OGG/Vorbis, M4A/AAC and compatible AIFF files; standard ZIP audio archives. Proprietary backup formats are not supported.
- Configurable media storage, content deduplication and non-destructive storage relocation.
- WASAPI shared-mode and MME/WinMM playback with independently saved endpoint, rate and buffering settings.
- Optional **experimental** Voicemeeter Direct input-strip playback using the vendor's installed Remote API, not a bundled DLL.
- Minimal custom window chrome and an always-on-top option for second-monitor use.

Voicemeeter is optional for local playback and capture. To mix sounds with a microphone for Discord or another application, configure the virtual audio devices and routing in Voicemeeter (or another compatible virtual-audio solution). S&Board does not install or modify drivers, implement a virtual microphone, or perform live microphone effects.

## Build from source (Windows 11 x64)

### Prerequisites

1. Install [Git](https://git-scm.com/download/win) and [Rust via rustup](https://rustup.rs/).
2. Install [Microsoft Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio). Select **Desktop development with C++**, including the MSVC x64/x86 tools and a Windows 10 or 11 SDK. The SDK supplies the resource compiler used for the taskbar icon.
3. Open a new **PowerShell** window. Install the stable MSVC x64 Rust toolchain:

   ```powershell
   rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt
   ```

The manifest declares Rust 1.88 or newer. Use current stable; the minimum-version build has not been separately validated. No Python is required for compilation.

### Compile and run

Clone the repository (or extract a source archive), then open PowerShell in the directory containing `Cargo.toml`.

```powershell
cargo +stable-x86_64-pc-windows-msvc test --locked --target x86_64-pc-windows-msvc --lib
cargo +stable-x86_64-pc-windows-msvc build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\sboard.exe
```

Alternatively run the supplied script from the repository root:

```powershell
.\build.ps1
```

The resulting executable is in `target\x86_64-pc-windows-msvc\release\sboard.exe`. The first build downloads the locked dependencies and may take several minutes. Subsequent builds reuse Cargo's cache. If PowerShell prevents script execution, use the explicit Cargo commands instead of changing your security policy.

For an optional debug build, replace `--release` with no profile flag and use `target\x86_64-pc-windows-msvc\debug\sboard.exe`. Other Windows architectures are not currently supported or validated. Linux can run the core tests, but cannot run the desktop application.

If `link.exe` or `rc.exe` is missing, verify the C++ workload and SDK, then retry in Developer PowerShell for Visual Studio. See [BUILD.md](docs/BUILD.md).

## Getting started

1. Run the locally built executable as a normal Windows user.
2. Select a playback endpoint in **Settings**. Choose a physical output for local playback, or an unused Voicemeeter virtual playback input such as **VoiceMeeter AUX Input**.
3. Drop audio files or folders into the window, or use **Add sounds**.
4. Click a sound tile to play or stop; right-click it or click its title to customize its picture, volume, playback mode and shortcuts.
5. Set the global shortcut switch when you want chords to work in the background.
6. In **Import → Capture audio**, choose a local input or playback loopback and start capturing. Choose **Finish & import** to stop.

See [Usage](docs/USAGE.md) and the [Voicemeeter routing guide](docs/ROUTING.md). For audio issues, see [Troubleshooting](docs/TROUBLESHOOTING.md).

### Local data

Settings are stored in `%LOCALAPPDATA%\SBoard\session.json`. Default media is kept under `%LOCALAPPDATA%\SBoard\media`, and artwork under `%LOCALAPPDATA%\SBoard\artwork`. Older `Resonant` data is not migrated automatically; see [upgrade instructions](docs/USAGE.md#upgrade-and-storage) to keep an existing library. The soundbite storage directory is adjustable in Settings. Back up your configuration and all referenced media before upgrading. Do not commit recordings, soundboards, session files or other personal data to this repository.

## Development

- [Build and development](docs/BUILD.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Validation and manual test checklist](docs/VALIDATION.md)
- [Contributing](CONTRIBUTING.md) and [Security](SECURITY.md)
- [Technical references](docs/REFERENCES.md)
- [Changelog](CHANGELOG.md) and [Release process / future installer](docs/RELEASING.md)
- [Publish this repository](docs/PUBLISHING.md)

GitHub Actions tests the portable Rust core on Linux and checks, tests and compiles a Windows x64 release on Windows. CI does not upload binaries or publish releases. Live device behavior, global hotkeys and drag/drop need manual Windows testing; hosted CI cannot prove hardware compatibility.

## License

Project source and original project artwork are offered under the [MIT license](LICENSE). Third-party dependencies retain their own licenses; see [Third-party notices](THIRD_PARTY_NOTICES.md). Voicemeeter and its drivers are separate vendor software; this project is not affiliated with or endorsed by VB-Audio or Voicemod. No vendor driver, SDK binary or sample library is included.
