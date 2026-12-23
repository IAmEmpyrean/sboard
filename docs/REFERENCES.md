# Technical documentation

- [Voicemeeter Banana official user manual, virtual I/O pp.17–18](https://vb-audio.com/Voicemeeter/VoicemeeterBanana_UserManual.pdf#page=17) — physical and virtual playback/recording endpoint directions and B1/B2 names.
- [VB-Audio Voicemeeter Banana](https://vb-audio.com/Voicemeeter/banana.htm) — obtain legitimate drivers from the vendor.
- [Microsoft WASAPI](https://learn.microsoft.com/en-us/windows/win32/coreaudio/wasapi)
- [Microsoft loopback recording](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording)
- [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey) — native keyboard chord registration, reserved keys and modifier behavior.
- [Win32 virtual-key codes](https://learn.microsoft.com/en-us/windows/win32/inputdev/virtual-key-codes)
- [CPAL 0.15.3 WASAPI source](https://docs.rs/crate/cpal/0.15.3/source/src/host/wasapi/mod.rs)
- [Symphonia](https://docs.rs/symphonia/0.5.5/symphonia/)
- [rtrb](https://docs.rs/rtrb/0.3.6/rtrb/)
- [eframe](https://docs.rs/eframe/0.31.1/eframe/)

- [Microsoft IAudioClient::GetMixFormat](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getmixformat) — shared-mode endpoint mix format.
- [Microsoft IAudioClient::GetCurrentPadding](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getcurrentpadding) — render endpoint buffer accounting.

- [Microsoft waveOutOpen](https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/nf-mmeapi-waveoutopen) — format query, event notifications, selected device.
- [Microsoft Audio Data Blocks](https://learn.microsoft.com/en-us/windows/win32/multimedia/audio-data-blocks) — prepared buffers and completion.
- [Microsoft waveOutWrite](https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/nf-mmeapi-waveoutwrite) — queued PCM.
- [Microsoft waveOutReset](https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/nf-mmeapi-waveoutreset) and [waveOutUnprepareHeader](https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/nf-mmeapi-waveoutunprepareheader) — shutdown order.
- [Microsoft endpoint ID strings](https://learn.microsoft.com/en-us/windows/win32/coreaudio/endpoint-id-strings) — legacy waveform endpoint identity.
- [Microsoft event callbacks](https://learn.microsoft.com/en-us/windows/win32/multimedia/using-an-callback-to-process-driver-messages) — event-driven waveform completion.
- [Voicemeeter Banana user manual, system settings pp. 78–79](https://vb-audio.com/Voicemeeter/VoicemeeterBanana_UserManual.pdf#page=78) — A1 determines mixer clock; internal sample rate conversion; recommend compatible drivers/buffers.

- [VB-Audio Voicemeeter Remote API manual](https://download.vb-audio.com/Download_CABLE/VoicemeeterRemoteAPI.pdf) — DLL loading, input-insert callbacks, Banana input channel layout, registration and lifecycle.
- [VB-Audio official SDK](https://github.com/vburel2018/Voicemeeter-SDK) — SDK interface and stereo playback example (vmr_play). Direct implementation in Rust uses documented ABI; no vendor DLL or sample audio is bundled.
- [VB-Audio Banana manual, virtual internal latency](https://vb-audio.com/Voicemeeter/VoicemeeterBanana_UserManual.pdf#page=37) — virtual-input control panel and pull/push loss stats.
