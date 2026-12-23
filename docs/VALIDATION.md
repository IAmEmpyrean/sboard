# Validation and test checklist

## Automated checks
Run:
    cargo fmt --all -- --check
    cargo test --locked --lib
    cargo check --locked --all-targets
    cargo build --locked --release

Portable tests: one-shot/restart/overlap/toggle/loop modes, voice limit and output ceiling, streaming loop and live gain, custom chord JSON and legacy migration, reserved-key validation, legacy session backup, file import and resampling, a 95-second / 36.5 MB WAV decoded beyond both former caps, verified storage migration and conflict handling, deduplication, malicious archive path rejection, retired backup restriction, capture silence splitting, session roundtrip and safe media path.

Additional v0.3.1 portable tests: generated 440 Hz tone duration/frequency at 44.1, 48, 96 and 192 kHz; variable-size 192 kHz callback mixer and source completion; click-to-stop independent of shortcut behavior; artwork resize, compression, deduplication, path checks and preserved transparency.

## Windows 11 checks (not executed in the build environment)

| Test | Procedure / pass criteria |
|---|---|
| Launch | Standard user; no administrator prompt or new driver; no output selected on first run. |
| Dedicated Banana route | Set AUX input; sound appears only on intended Banana virtual strip; B1/B2 and A1 routing follows Banana. |
| Direct local playback | Choose physical headphones; audio and meter respond; reconnect after switching. |
| Hotkeys | Assign distinct Ctrl+Shift+F9, Alt+NumPad3, Shift+Letter, and Stop all; enable; verify foreground and minimized delivery. |
| Shortcut collisions | Attempt duplicate pad and stop chord; editor refuses; occupied OS chord reports failure. F12 rejected. |
| Bare key | Explicit confirmation required; disable global mode releases key. Editor pauses registrations while recording. |
| Playback modes | Repeat pad using restart, overlap, toggle, loop; stop single pad and stop all. |
| Background | Minimize; trigger through hotkeys while typing/testing games; no process injection. |
| Import | Drop mixed files/folders from Explorer anywhere in the window; verify automatic import, target-board navigation, unsupported/corrupt file messages, duplicate protection, no double intake. Test non-elevated app. Check large standalone audio and ZIP import. |
| Move tile | Drag from one board to sidebar destination; verify no play on drag, preserved title, gain, image, favorite, mode and shortcut; source loses tile, destination gains it. Duplicate and same-board drops preserve existing entries. Drag away or Escape cancels. Test a playing tile. |
| Storage | Copy a populated library to another drive; restart and play a clip, import another, verify originals retained. Try a destination with an unrelated conflicting file; old path should remain. |
| Theme/window | Use Windows light mode and dark mode; verify controls and labels remain legible, custom minimize/maximize/close and resize grip work at 100–200% scaling. |
| Square artwork | Import a portrait and landscape JPEG/PNG. Verify square crop, original file unchanged, persistence after restart, picture removal, long names and shortcuts not shifting adjacent cards. |
| Callback timing | Test same clip through headphones then Banana with virtual endpoint native format and supported fixed override. Compare WASAPI and MME (20 ms blocks, 40/80/120 ms queue). Verify speed/pitch, output rate, callback frames, decoder underruns and MME queue-empty counters. |
| Clip inspector | Click tile, title, Details and Add shortcut; verify selection, direct shortcut editor, volume affects only selected clip and is restored on relaunch. |
| Global toggle | Enable then disable, verify key release and persisted chord assignments. |
| Capture | Choose a microphone or isolated loopback; capture >60 seconds at 48/192 kHz, check pitch/duration and footer clock. Test split off/on, stopping from footer, input disconnect, low disk space, and no live routing. |
| Migration | Existing v0.1 board/clip/media/gain/old shortcut retained; old session backed up; output must be selected. |
| Direct callback | Start Banana, open Direct AUX, confirm reported engine rate and frame count; play a soundbite and verify A1/B1/B2 routing; verify mic and other inputs are unchanged at idle and while playing; repeat Direct VAIO. |
| Direct failure and switching | Start without Banana; with another input callback owner; switch Direct → MME → WASAPI; restart Banana engine during active playback; reconnect. Verify no route changes and pass-through until unregister. |
| MME switching | Switch WASAPI → MME → WASAPI; verify each previous device/rate/buffer is restored and no output is sent to unintended device. Repeat reconnect, stop, and close during playback; test unplug/reconnect. |
| Discord microphone test | Route the chosen VAIO or AUX strip to B1/B2 and compare the same sound with both backend profiles. Test another media player routed to that same strip. |
| Disconnect | Unplug output or stop Banana; error, no unintended default-device fallback, manual reconnect. |
| Endurance | Two hours mixed clips and loops, 600+ library and repeated imports; monitor memory, latency and buffer errors. |
| Security | Review dependency licenses and scan unsigned package before distribution. |

Additional v0.3.2 checks: rate and buffer settings persistence/defaults, 192 kHz playback with successive 120 ms callbacks, Windows PE group icon and icon resources. Windows taskbar cache and live WASAPI/Voicemeeter validation remain manual.

Additional v0.3.3 tests: independent backend profiles and legacy migration; sample-by-sample playback continuity of a nonrepeating generated signal using 48 kHz, 20 ms blocks. Linked WinMM imports confirm the alternate API is present; not proof of live device playback.

Additional v0.3.4 portable tests: Direct backend profile, channel mapping, additive mix, full-planar pass-through, same-buffer and invalid layout, C ABI size/offset. Runtime dynamic DLL loading, registry discovery, callback negotiation, stop/unregister and live audio remain untested on Windows. Test cautiously before streaming.

Additional v0.3.5 portable tests: 75-second native-rate capture, silence splitting after 60 seconds, spool recovery on no audible clips, RIFF maximum header, mixed audio/folder import with unsupported/corrupt paths, and board moves preserving serialized clip fields and rejecting duplicates. Physical Windows drag and capture tests remain manual.

