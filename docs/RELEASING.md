# Release and installer plan

## Source-only releases

The repository is source-only. GitHub Actions compiles a release for validation but does not upload or publish the executable. Users can compile it using [BUILD.md](BUILD.md).

Suggested maintainer process:

1. Update the crate version in Cargo.toml and Cargo.lock together, and update the changelog and README version.
2. Run formatting, the locked portable tests, Windows CI and the device/manual tests relevant to the changes.
3. Review dependency licenses and vulnerabilities, confirm that no personal media or compiled artifacts are staged, and ensure the project's license attribution is correct.
4. Merge the changes, tag the reviewed commit (for example, `git tag -a v0.3.6 -m "S&Board 0.3.6"`) and push the tag when ready. GitHub supplies source archives for tags.

## Future installer (optional)

No installer framework or packaged executable is included. This intentionally avoids additional installer maintenance for source changes.

A future tagged-release workflow could:
- Build one optimized x64 MSVC executable from the tagged commit using Cargo.lock.
- Build an optional per-user installer (e.g. WiX or Inno Setup) from that output, generate checksums and include the required third-party notices.
- Sign the executable and installer if a suitable signing identity is available.
- Keep existing soundboards and media during upgrades; make data deletion a separate explicit choice.
- Publish an installer only to GitHub Releases after validation, not to the source tree.

Installer builds would run for each release tag, not for every source commit. No vendor DLLs, audio drivers, user soundboards or credentials should be bundled. For now, users simply build and run sboard.exe.
