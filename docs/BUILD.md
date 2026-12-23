# Build and develop

## Windows 11 x64 (recommended)

Install [Rust](https://rustup.rs/) and [Microsoft Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio). In the VS installer, select Desktop development with C++, the MSVC x64/x86 toolchain and a Windows SDK. Git is needed to clone and contribute.

Open PowerShell in the repository directory, and run:

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt
cargo +stable-x86_64-pc-windows-msvc fmt --all -- --check
cargo +stable-x86_64-pc-windows-msvc test --locked --target x86_64-pc-windows-msvc --lib
cargo +stable-x86_64-pc-windows-msvc check --locked --target x86_64-pc-windows-msvc --all-targets
cargo +stable-x86_64-pc-windows-msvc build --locked --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\sboard.exe
```

Or use `./build.ps1` (PowerShell); it uses the same explicit compiler target, runs core tests by default and prints the generated executable path. If scripts are blocked by Windows policy, use the Cargo commands above. The default build directory is `target/`; `CARGO_TARGET_DIR` can change it.

For a development build, run `cargo +stable-x86_64-pc-windows-msvc run --locked --target x86_64-pc-windows-msvc`. The result is not an installer, does not write Program Files or create system audio devices. Run as a standard user. Existing local settings are reused; use a backup and test on non-critical soundboards.

### Build failures

- **Cargo or rustup not found:** install Rust via rustup and restart PowerShell.
- **MSVC linker missing:** select the C++ components in Visual Studio Installer; try Developer PowerShell for Visual Studio.
- **Icon resource compiler missing:** install a Windows SDK including `rc.exe`. The build script searches installed SDK versions under Program Files (x86). If necessary, set `$env:SBOARD_RC` to the full path of the SDK's x64 `rc.exe` and retry.
- **Dependency errors:** use current stable and the checked-in lockfile. First build requires network access to download crates; cached dependencies can be used with `--offline`. Do not delete Cargo.lock as a routine fix.
- **Permission issue:** run from a writable source directory, not Program Files.

The manifest's compiler floor is 1.88; the current stable toolchain is recommended. A minimum-version test matrix is not configured.

## Portable development (Linux)

The Windows engine and interface are gated by target OS. On Linux, use `cargo fmt --all -- --check`, `cargo test --locked --lib` and `cargo check --locked --lib`. These cover platform-independent data, capture processing, resampling, the mixer and storage. They do not run the Windows desktop app or exercise device drivers.

## Experimental cross-builds

An x86_64 Windows GNU/LLVM cross-build is possible with Rust's matching Windows target and a compatible MinGW/LLVM toolchain, linker and resource compiler. Set `SBOARD_WINDRES` if necessary. The supported local build instructions and hosted CI use MSVC; other toolchains are not promised to work on every host.

## Repository source layout

- `src/ui.rs`: native egui interface and board interaction
- `src/engine.rs`, `src/mme.rs`, `src/vm_direct.rs`: Windows audio output and capture
- `src/player.rs`, `src/direct_mix.rs`: shared mixer, queues and native-rate processing
- `src/media.rs`, `src/artwork.rs`, `src/model.rs`: local import, storage and session types
- `src/hotkeys.rs`: native global key registration
- `assets/`: original logo and Windows icon resource
- `tools/generate_diagnostic.py`: optional synthetic WAV fixture generator (Python 3, standard library only)

See [Architecture](ARCHITECTURE.md) and [Validation](VALIDATION.md) for more details.
