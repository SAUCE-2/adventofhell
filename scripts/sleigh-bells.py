# /// script
# dependencies = ["lameenc==1.8.1"]
# ///
"""Synthesises assets/sleigh-bells.mp3, the jingle the "Silent night" rule rings: a few seconds of
sleigh bells shaken in rhythm, made from scratch so the repo holds no sound under anyone's licence.

    uv run scripts/sleigh-bells.py
"""

import math
import random
from pathlib import Path

import lameenc

RATE = 48_000
random.seed(25_12)  # the same file every run


def bell(out: list[float], at: int, freq: float, gain: float) -> None:
    """One small jingle bell struck at sample `at`: bright, inharmonic partials that die fast."""
    partials = [(1.0, 1.0, 0.09), (2.32, 0.6, 0.05), (4.25, 0.35, 0.03), (6.63, 0.2, 0.02)]
    for ratio, amp, decay in partials:
        f, phase = freq * ratio, random.uniform(0, math.tau)
        if f >= RATE / 2:
            continue
        for i in range(min(int(decay * 6 * RATE), len(out) - at)):
            t = i / RATE
            out[at + i] += gain * amp * math.exp(-t / decay) * math.sin(math.tau * f * t + phase)


def shake(out: list[float], at: float, gain: float) -> None:
    """One shake of the strap: a dozen bells hit within ~30 ms, plus the rattle of them."""
    start = int(at * RATE)
    for _ in range(12):
        hit = start + int(random.uniform(0, 0.03) * RATE)
        bell(out, hit, random.uniform(2_200, 4_800), gain * random.uniform(0.4, 1.0))
    for i in range(int(0.06 * RATE)):
        if start + i < len(out):
            out[start + i] += gain * 0.15 * random.uniform(-1, 1) * math.exp(-i / (0.015 * RATE))


def main() -> None:
    secs, beat = 3.2, 0.2
    out = [0.0] * int(secs * RATE)
    # "Jing-a-ling" eighths, a louder shake on each beat, fading out over the last second.
    t = 0.0
    while t < secs - 0.6:
        on_beat = round(t / beat) % 2 == 0
        fade = min(1.0, (secs - 0.6 - t) / 1.0)
        shake(out, t + random.uniform(-0.01, 0.01), (1.0 if on_beat else 0.6) * fade)
        t += beat / 2
    peak = max(abs(s) for s in out)
    pcm = b"".join(int(s / peak * 0.8 * 32_767).to_bytes(2, "little", signed=True) for s in out)
    enc = lameenc.Encoder()
    enc.set_bit_rate(96)
    enc.set_in_sample_rate(RATE)
    enc.set_channels(1)
    enc.set_quality(2)
    mp3 = enc.encode(pcm) + enc.flush()
    path = Path(__file__).resolve().parent.parent / "assets" / "sleigh-bells.mp3"
    path.write_bytes(mp3)
    print(f"wrote {path} ({len(mp3)} bytes)")


if __name__ == "__main__":
    main()
