# Changelog

## Unreleased
- No unreleased changes.

## 0.3.6
- Renamed the local application data folder from Resonant to SBoard. No automatic migration; prior data is untouched.
- Updated storage documentation and added a regression test for the new default path.

## 0.3.5
- Device-neutral audio capture with no fixed duration limit, bounded disk spooling, optional silence splitting and WAV rollover.
- Drag-and-drop import of audio files and folders, plus tile drag-and-drop between boards.
- Preserved soundbite properties during moves; rejected destination duplicates.
- Retired unverified proprietary backup import; retained standard ZIP audio import.
- Preserved existing playback transports and saved configuration.

## Earlier development
- WASAPI, MME/WinMM and experimental Voicemeeter Direct playback.
- Configurable output rates and buffering, native-rate streaming, diagnostics, local sound storage and legacy migration.
- Square artwork tiles, per-sound gain, favorites, boards, global shortcuts and custom window chrome.
