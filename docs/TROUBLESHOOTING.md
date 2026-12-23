# Troubleshooting

## Distortion when routing through Voicemeeter

First test the same original clip through a physical headphone endpoint, then through the selected virtual playback input at a supported rate. If only the virtual path distorts, verify Voicemeeter's output buffer, driver type, actual A1 clock, internal virtual input latency and routing. Application diagnostics do not measure every downstream audio loss.

A reported working MME configuration at a 192 kHz A1 hardware clock used 2048-sample **MME buffering** in Voicemeeter System Settings, rather than 1024. This is a buffer size, not sample rate. Use settings appropriate to your equipment; it is not a universal latency recommendation. Keep any already-working configuration. Do not force an unsupported sample rate on the selected virtual playback endpoint.

1. Try WASAPI with Device mix format or MME with automatic rate and a larger output queue on the same selected endpoint. Use Voicemeeter's documented configuration options.
2. Check A1/B1/B2 switches, the virtual input meters and whether the issue also occurs in an independent media player routed to the same endpoint. Keep system audio out of B1/B2 if it should not reach chat/stream.
3. For an isolated diagnostic file, generate an original 10-second 48 kHz WAV using Python 3 (optional):

   ```powershell
   python tools/generate_diagnostic.py diagnostics/reference-48k-10s.wav
   ```

   Import the generated file using Add sounds; its alternating tones should play at normal speed and duration. The file is not included or tracked by Git.
4. Copy S&Board diagnostics after about 10 seconds: actual negotiated rate, buffer size, frames/callback, underruns, queue-empty events and fault count. The approximate callback clock is not a hardware-clock measurement.
5. If MME/WASAPI cannot provide clean playback, optionally try Voicemeeter Direct (experimental) with a running compatible Banana installation. Direct uses the installed Remote API and adds to the selected VAIO or AUX input callback. Leave unrelated inputs unchanged; do not enable all insert patches. If a competing insert callback or microphone/system-audio disruption appears, switch back to MME/WASAPI, disconnect or exit.

WASAPI capture is separate from the playback backend. Loopback may include the entire endpoint mix. Capture records delivered audio frames, so idle loopback endpoints may not advance the elapsed recording display.

## Missing drag-and-drop

Run S&Board as a normal user, not elevated, and drop actual local files or folders from Explorer. Windows may restrict dragging from non-elevated Explorer into elevated programs. A supported drop displays a target-board overlay; if another import or capture is busy, finish it before trying again.

## No chat microphone signal

Select the Voicemeeter virtual **playback** input in S&Board and the corresponding virtual **recording** output (B1/B2) as the chat application's microphone. Enable the applicable bus on the selected input strip and on the microphone strip. See [Routing](ROUTING.md).

## Protect your sound library

Close any other S&Board version before running. Back up the configuration directory and the configured media directory. If capture or import fails and the app reports a retained PCM path, keep the file for recovery. See [Usage](USAGE.md).
