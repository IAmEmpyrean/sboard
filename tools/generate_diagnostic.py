"""Generate an original, low-level PCM reference for rate/continuity tests."""
import argparse
import math
import struct
import wave
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("output", type=Path)
args = p.parse_args()
rate = 48_000
seconds = 10
data = bytearray()
amplitude = 10 ** (-18 / 20) * 32767
for n in range(rate * seconds):
    s, phase = divmod(n, rate)
    t = phase / rate
    f = 997 if s % 2 == 0 else 503
    # A 0.8 second tone and 0.2 second silence per marker, ramped edges.
    envelope = max(0.0, min(t / 0.015, 1.0, (0.8 - t) / 0.015))
    sample = round(amplitude * envelope * math.sin(2 * math.pi * f * t))
    data.extend(struct.pack("<h", sample))
args.output.parent.mkdir(parents=True, exist_ok=True)
with wave.open(str(args.output), "wb") as w:
    w.setparams((1, 2, rate, 0, "NONE", "not compressed"))
    w.writeframes(data)
