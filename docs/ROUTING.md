# Voicemeeter Banana setup

## Keep virtual devices in Banana

S&Board uses a normal Windows playback device through WASAPI or MME / WinMM, or Banana Direct via its documented Remote API instead of exposing a virtual microphone. It needs no driver of its own. Voicemeeter Banana receives the soundboard through one of its installed virtual playback devices, combines it with the microphone, and supplies recording endpoints.

Suggested routing where AUX is unused:

    S&Board (WASAPI or MME) -> Voicemeeter AUX Input -> AUX strip
                                               | A1 -> headphones
                                               | B1 -> chat microphone
                                               | B2 -> OBS/stream (optional)
    Physical microphone -> Banana hardware input -> B1/B2 as needed
    Other apps -> Voicemeeter Input -> VAIO strip -> A1 only if desired

Select VoiceMeeter Aux Input / Voicemeeter AUX Input in S&Board (a PLAYBACK endpoint), not a recording endpoint. If your system has newer driver names, consult the Windows Sound settings and choose the correct playback device. Banana's virtual recording devices expose mixes from B1/B2: older names VoiceMeeter Output and VoiceMeeter Aux Output; newer names include Voicemeeter Out B1 and Out B2.

## Direct alternative (experimental)
Choose **Voicemeeter Direct** and **Voicemeeter AUX (direct strip)** in S&Board. This does not open a virtual Windows playback device. The official DLL provides the engine's pre-strip callback; S&Board adds to the AUX stereo pair, passes all other inputs through, and leaves routing to existing A1/B1/B2 strip switches. No patch settings or driver installation changes required. It requires a running Banana instance and no conflicting input callback owner; reconnect after engine restart. If other audio is disrupted, switch transports or close S&Board immediately.

## Quick setup
1. Install Banana from the official VB-Audio website; follow its installation and restart instructions. Open Banana.
2. Set Banana Hardware Out A1 to headphones. Select your microphone in a hardware input strip.
3. In S&Board choose playback backend (MME / WinMM for compatibility testing; WASAPI otherwise), select Voicemeeter AUX Input under Audio & settings and connect. Turn the S&Board level and Banana strip gain down initially.
4. Enable A1 on Banana AUX strip to monitor; enable B1 for chat. Enable B1 on microphone strip if you want both mic and sounds in chat.
5. Select Voicemeeter Output/Out B1 as the microphone in Discord/game. Keep chat output out of the B1 mix to avoid echo.
6. Enable B2 on AUX and mic strips only if you want the stream mix; select the matching Out B2/AUX Output recording endpoint in OBS or another receiving app.
7. Test with one local clip, then a microphone test. Use Banana's A/B routing, faders and EQ/noise features where available. S&Board does not edit these settings automatically.

If you already use AUX for music/chat, choose the appropriate unused VAIO input or a separately configured supported playback endpoint. A shared virtual strip means the apps on that strip share its Banana routing; S&Board can adjust only its own source level. Do not change Windows' global default output solely for S&Board. To preview locally without Banana, choose a physical playback endpoint in S&Board.

## Local import and audio capture
- Choose local authorized audio files or scan a folder; media is copied to the local library and deduplicated by bytes.
- Standard ZIP audio archives are supported. Proprietary backup formats are not supported.
- Drag files or folders from Windows File Explorer anywhere into the application to import into the target board. Drag an existing tile onto another named board in the sidebar to move it.
- In Import, select any available supported Windows recording endpoint or playback loopback. Start capture, and finish when ready. Disable automatic silence splitting for a continuous recording; if enabled, play each authorized clip with at least 350 ms of delivered silence between clips. Generated names can be edited. No fixed duration limit.
- WASAPI loopback may include the entire endpoint mix, and may not produce frames while idle. Choose an isolated source; do not capture other apps unintentionally. No hidden recording or content-protection bypass.
- Use the configured storage directory with sufficient free disk space for PCM and WAVs. If a capture fails and a raw temporary PCM path is reported, preserve it; the filename contains the native sample rate, with stereo signed 16-bit little endian PCM. A media editor supporting raw PCM can recover available complete frames. Do not delete temporary capture files until verified.
