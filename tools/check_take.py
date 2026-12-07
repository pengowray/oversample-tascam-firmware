#!/usr/bin/env python3
"""Look for lost audio in a take's WAV files.

  python3 tools/check_take.py TAKE_1.wav TAKE_2.wav TAKE_MIX.wav
  python3 tools/check_take.py --tones 1013 7919 TAKE*.wav

Give it every file of one take. It checks:

- that the files have the same number of frames;
- that no stretch is the same as the audio 1,585,152 frames later, which is what the recorder's ring
  leaves in a file when it is overwritten before it has been written (docs/HOMEBREW.md, "Lost audio in
  takes with many tracks"). The length is for 192 kHz;
- with a file whose name ends in MIX and the tracks' files, all 32-bit float, that the MIX is the tracks
  added up, in every half second. The X8 makes it from the same frames, so audio that one file has lost
  shows here. It can't show a loss at the same moment in every file. Faders and pans must not move during
  the take;
- with --tones, that the phase of each steady tone played near the mics has no jump. Lost or repeated
  frames move the phase of both tones at the same moment. Use two tones that are not multiples of each
  other, loud enough to stand well above the rest. Keep the speaker and the mics still.

It exits with 1 when it finds a fault, or when a tone is too weak to check. `--self-test` runs it on
made-up audio with and without faults. Needs numpy.
"""

import argparse
import struct
import sys

import numpy as np

RING_FRAMES = 1_585_152
# Frames in a row that must be equal to count as a repeat.
REPEAT_FRAMES = 256
CHUNK_FRAMES = 1 << 20
# Each phase is measured over this long, and compared with its neighbours.
WINDOW_S = 0.01
JUMP_RADIANS = 0.35
# A tone must be this far above the level beside it in frequency.
TONE_DB = 20
MIX_WINDOW_FRAMES = 96_000
# The MIX can be this many frames earlier or later than the tracks. B305 takes: 1 later.
MIX_DELAY_FRAMES = 64
# How far below the MIX the part of it that the tracks don't explain must be. B305 takes: -147 dB.
MIX_DB = -100


def open_wav(path):
    """The file's samples as a memory map of [frames, channels], and its sample rate."""
    with open(path, "rb") as f:
        riff, _, wave = struct.unpack("<4sI4s", f.read(12))
        if riff not in (b"RIFF", b"RF64") or wave != b"WAVE":
            raise ValueError(f"{path}: not a WAV file")
        f.seek(0, 2)
        size = f.tell()
        f.seek(12)
        fmt = None
        while True:
            head = f.read(8)
            if len(head) < 8:
                raise ValueError(f"{path}: no audio")
            name, length = struct.unpack("<4sI", head)
            at = f.tell()
            if name == b"fmt ":
                kind, channels, rate, _, _, bits = struct.unpack("<HHIIHH", f.read(16))
                if kind == 0xFFFE:
                    f.seek(at + 24)
                    kind = struct.unpack("<H", f.read(2))[0]
                fmt = kind, channels, rate, bits
            elif name == b"data":
                break
            f.seek(at + length + length % 2)
    kind, channels, rate, bits = fmt
    length = min(length, size - at)
    if (kind, bits) == (3, 32):
        dtype, width = "<f4", 1
    elif (kind, bits) == (1, 16):
        dtype, width = "<i2", 1
    elif (kind, bits) == (1, 24):
        dtype, width = "u1", 3
    else:
        raise ValueError(f"{path}: {bits}-bit format {kind} is not read here")
    per_frame = channels * bits // 8
    frames = length // per_frame
    data = np.memmap(path, dtype=dtype, mode="r", offset=at, shape=(frames, channels * width))
    return data, rate, channels, width


def samples(data, width, start, end):
    """Frames start to end as numbers; 24-bit bytes are joined."""
    part = np.asarray(data[start:end])
    if width == 1:
        return part
    b = part.reshape(len(part), -1, 3).astype(np.int32)
    return (b[..., 0] << 8 | b[..., 1] << 16 | b[..., 2] << 24) >> 8


def repeats(data, width):
    """Stretches equal to the audio one ring later, as [(first frame, frames)]."""
    found, run = [], 0
    last = len(data) - RING_FRAMES
    for start in range(0, max(last, 0), CHUNK_FRAMES):
        end = min(start + CHUNK_FRAMES, last)
        a = samples(data, width, start, end)
        b = samples(data, width, start + RING_FRAMES, end + RING_FRAMES)
        # Digital silence repeats without a fault.
        same = np.all(a == b, axis=1) & np.any(a != 0, axis=1)
        edges = np.flatnonzero(np.diff(np.concatenate(([0], same.astype(np.int8), [0]))))
        for first, stop in zip(edges[::2], edges[1::2]):
            joined = first == 0 and run
            begin = start + first - (run if joined else 0)
            length = start + stop - begin
            if stop == len(same) and end < last:
                run = length
                break
            if length >= REPEAT_FRAMES:
                found.append((int(begin), int(length)))
        else:
            run = 0
    return found


def tone_blocks(data, width, rate, channel, freq):
    """The tone's complex amplitude in each window, and the same beside it in frequency."""
    n = int(rate * WINDOW_S)
    window = np.hanning(n) / n * 2
    tone, beside = [], []
    side = freq + 5 / WINDOW_S
    count = len(data) // n
    per_read = 2000
    for first in range(0, count, per_read):
        blocks = min(per_read, count - first)
        x = samples(data, width, first * n, (first + blocks) * n)[:, channel].astype(np.float64).reshape(blocks, n)
        starts = (np.arange(first, first + blocks) * n)[:, None]
        t = starts + np.arange(n)
        for f, out in ((freq, tone), (side, beside)):
            out.append((x * window * np.exp(-2j * np.pi * ((t * f / rate) % 1.0))).sum(axis=1))
    return np.concatenate(tone), np.concatenate(beside)


def jumps(data, width, rate, channel, freq):
    """Times in seconds where the tone's phase jumps, or None when the tone is too weak."""
    tone, beside = tone_blocks(data, width, rate, channel, freq)
    if len(tone) < 10:
        return None
    level = np.median(np.abs(tone))
    if level == 0 or 20 * np.log10(level / (np.median(np.abs(beside)) + 1e-30)) < TONE_DB:
        return None
    # The player's clock and the recorder's differ, so the phase turns at a steady rate.
    turn = np.angle(tone[1:] * np.conj(tone[:-1]))
    steady = np.angle(np.median(np.cos(turn)) + 1j * np.median(np.sin(turn)))
    # A jump inside a window is split between two steps, so it is measured across two.
    across = np.angle(tone[2:] * np.conj(tone[:-2]) * np.exp(-2j * steady))
    bad = np.flatnonzero(np.abs(across) > JUMP_RADIANS) + 1
    times = []
    for i in bad:
        t = i * WINDOW_S
        if not times or t - times[-1][1] > 3 * WINDOW_S:
            times.append([t, t])
        times[-1][1] = t
    return [first for first, _ in times]


def mix_fit(tracks, mix, start, delay, gains=None):
    """The gains that fit the MIX best, and how far below the MIX the rest is, in dB (None: MIX is silent)."""
    x = np.hstack([np.asarray(t[start : start + MIX_WINDOW_FRAMES], np.float64) for t in tracks])
    y = np.asarray(mix[start + delay : start + delay + MIX_WINDOW_FRAMES], np.float64)
    power = (y**2).sum()
    if power == 0:
        return gains, None
    if gains is None:
        gains = np.linalg.lstsq(x, y, rcond=None)[0]
    return gains, 10 * np.log10(((y - x @ gains) ** 2).sum() / power + 1e-30)


def check_mix(paths):
    """Compare the MIX with the tracks. None when the files are not such a set."""
    mixes = [p for p in paths if p.upper().endswith("_MIX.WAV")]
    if len(mixes) != 1 or len(paths) < 2:
        return None
    opened = {p: open_wav(p) for p in paths}
    if any(data.dtype != np.dtype("<f4") for data, *_ in opened.values()):
        print("MIX: not compared with the tracks, which needs 32-bit float files")
        return False
    mix, rate = opened[mixes[0]][:2]
    tracks = [opened[p][0] for p in paths if p != mixes[0]]
    frames = min(map(len, [mix] + tracks))
    starts = range(MIX_DELAY_FRAMES, frames - MIX_WINDOW_FRAMES - MIX_DELAY_FRAMES, MIX_WINDOW_FRAMES)
    if len(starts) < 2:
        print("MIX: not compared with the tracks, the take is too short")
        return False
    # The delay and gains come from one place and are then used for the whole take, so a file that is
    # shifted from some moment on does not fit.
    fits = []
    for delay in range(-MIX_DELAY_FRAMES, MIX_DELAY_FRAMES + 1):
        gains, db = mix_fit(tracks, mix, starts[0], delay)
        if db is not None:
            fits.append((db, delay, gains))
    if not fits:
        print("MIX: not compared with the tracks, its start is silent")
        return False
    _, delay, gains = min(fits, key=lambda fit: fit[0])
    worst, bad = -np.inf, []
    for start in starts:
        db = mix_fit(tracks, mix, start, delay, gains)[1]
        if db is not None:
            worst = max(worst, db)
            if db > MIX_DB:
                bad.append(start / rate)
    if bad:
        print(f"MIX DIFFERS from the tracks in {len(bad)} of {len(starts)} half seconds, first at {bad[0]:.1f} s")
        return False
    print(f"MIX: the same as the tracks added up, all through (the difference is at most {worst:.0f} dB)")
    return True


def check(paths, tones):
    """Print what was found, and return whether every check ran and found nothing."""
    good = True
    lengths = {}
    for path in paths:
        data, rate, channels, width = open_wav(path)
        lengths[path] = len(data)
        print(f"{path}: {len(data):,} frames, {len(data) / rate:.3f} s, {channels} channels, {rate} Hz")
        if rate != 192_000:
            print("  repeats: not checked, the ring length is known only at 192 kHz")
            good = False
        elif len(data) <= RING_FRAMES:
            print("  repeats: not checked, the take is shorter than the recorder's ring (8.3 s)")
            good = False
        else:
            found = repeats(data, width)
            good &= not found
            for first, frames in found[:10]:
                print(f"  REPEAT at {first / rate:.3f} s: {frames:,} frames are the same as 8.256 s later")
            if not found:
                print("  repeats: none")
        for freq in tones:
            for channel in range(channels):
                at = jumps(data, width, rate, channel, freq)
                name = f"  {freq:g} Hz, channel {channel + 1}"
                if at is None:
                    print(f"{name}: not checked, the tone is too weak")
                    good = False
                elif at:
                    print(f"{name}: {len(at)} PHASE JUMPS, at " + ", ".join(f"{t:.2f} s" for t in at[:10]))
                    good = False
                else:
                    print(f"{name}: no phase jumps")
    if len(set(lengths.values())) > 1:
        print("DIFFERENT LENGTHS: the files of the take do not have the same number of frames")
        good = False
    elif len(lengths) > 1:
        print("All files have the same number of frames.")
    if check_mix(paths) is False:
        good = False
    return good


def self_test():
    import contextlib
    import io
    import os
    import tempfile

    rate, seconds, tones = 192_000, 20, (1013.0, 7919.0)
    n = rate * seconds
    # The player's clock is 20 parts in a million fast.
    t = np.arange(n + 1000) / rate * (1 + 20e-6)
    rng = np.random.default_rng(1)
    clean = sum(0.05 * np.sin(2 * np.pi * f * t) for f in tones) + rng.normal(0, 0.003, len(t))
    clean = clean.astype("<f4")
    overrun = clean[:n].copy()
    overrun[5 * rate : 5 * rate + 48_000] = clean[5 * rate + RING_FRAMES : 5 * rate + RING_FRAMES + 48_000]
    cases = {
        "clean": (clean[:n], True, None),
        "overrun": (overrun, False, "REPEAT at 5.000 s: 48,000 frames"),
        "4 frames lost": (np.delete(clean, np.s_[9 * rate : 9 * rate + 4])[:n], False, "PHASE JUMPS"),
        "one block lost": (np.delete(clean, np.s_[9 * rate : 9 * rate + 960])[:n], False, "PHASE JUMPS"),
        "no tones": (rng.normal(0, 0.003, n).astype("<f4"), False, "too weak"),
    }
    with tempfile.TemporaryDirectory() as folder:
        for name, (audio, expected, text) in cases.items():
            path = os.path.join(folder, "take.wav")
            stereo = np.stack([audio, audio], axis=1).tobytes()
            with open(path, "wb") as f:
                f.write(struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + len(stereo), b"WAVE", b"fmt ", 16, 3, 2, rate,
                                    rate * 8, 8, 32, b"data", len(stereo)))
                f.write(stereo)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                result = check([path], tones)
            assert result == expected and (text is None or text in out.getvalue()), f"{name}:\n{out.getvalue()}"
            print(f"{name}: ok")

        def write(name, audio):
            path = os.path.join(folder, name)
            body = audio.astype("<f4").tobytes()
            with open(path, "wb") as f:
                f.write(struct.pack("<4sI4s4sIHHIIHH4sI", b"RIFF", 36 + len(body), b"WAVE", b"fmt ", 16, 3, 2, rate,
                                    rate * 8, 8, 32, b"data", len(body)))
                f.write(body)
            return path

        a, b = rng.normal(0, 0.01, (n, 2)).astype("<f4"), rng.normal(0, 0.01, (n, 2)).astype("<f4")
        mix = np.roll(0.3 * a + 1.7 * b, 1, axis=0)
        lost = np.concatenate([b[: 9 * rate], b[9 * rate + 4 :], b[:4]])
        for name, second, expected, text in (("MIX, clean", b, True, "MIX: the same"),
                                             ("MIX, 4 frames lost in one file", lost, False, "MIX DIFFERS")):
            paths = [write("t_1-2.wav", a), write("t_3-4.wav", second), write("t_MIX.wav", mix)]
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                result = check(paths, ())
            assert result == expected and text in out.getvalue(), f"{name}:\n{out.getvalue()}"
            print(f"{name}: ok")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("files", nargs="*")
    parser.add_argument("--tones", nargs="+", type=float, default=[], metavar="HZ")
    parser.add_argument("--self-test", action="store_true")
    # Files may come before or after the tones, so a name after --tones must not be read as a number.
    args = sys.argv[1:]
    if "--tones" in args:
        at = args.index("--tones") + 1
        end = at
        while end < len(args) and args[end].replace(".", "", 1).isdigit():
            end += 1
        args = args[:at - 1] + args[end:] + args[at - 1:end]
    options = parser.parse_args(args)
    if options.self_test:
        self_test()
        return 0
    if not options.files:
        parser.error("give the files of a take")
    return 0 if check(options.files, options.tones) else 1


if __name__ == "__main__":
    sys.exit(main())
