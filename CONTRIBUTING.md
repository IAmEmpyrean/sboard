# Contributing

Thanks for helping improve S&Board. Open an issue for substantial changes before spending time on implementation.

1. Fork the repository, clone your fork, and create a descriptive branch from the default branch.
2. Follow [the build guide](docs/BUILD.md). Use stable Rust and keep the application native and offline-first.
3. Keep changes focused. Preserve existing session compatibility, bounded audio buffers, explicit device routing and the user's media.
4. Add or update regression tests for changes to media parsing, persistence, resampling, mixing, capture or board operations. Do not add copyrighted or personal recordings; generate fixtures programmatically.
5. Check formatting and run tests:

   ```powershell
   cargo fmt --all -- --check
   cargo test --locked --lib
   cargo check --locked --all-targets
   ```

   See [Windows-specific commands](docs/BUILD.md) and the [manual checklist](docs/VALIDATION.md).

6. Open a pull request describing the change, test results, any platform-specific assumptions, and unresolved risks.

## Audio code expectations

- Do not block audio callbacks with file I/O, sleeps, unbounded allocation or device discovery.
- Keep the ownership of sessions, file streams, device handles and worker shutdown clear.
- Preserve user data, explicit routing, and checked endpoint formats; do not silently change system sound settings.
- Explain any new `unsafe` block's invariants and add tests where possible.
- Review dependency updates and upstream licenses. Do not vendor proprietary drivers or undocumented extraction code.
- Do not push compiled executables, DLLs, installers, local sessions, or personal media.

Be respectful and constructive in issues and reviews. By submitting a contribution, you confirm that you have permission to contribute it under the project's license.
