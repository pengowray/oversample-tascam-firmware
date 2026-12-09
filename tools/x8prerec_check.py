"""Check the longer PRE REC ring (crates/x8-patch/src/patch/prerec.rs) in an emulator.

For each case this loads a patched flash image and the stock ITCM code, makes up the recorder's
state, calls the patch's arming hook (which calls the stock arming function FUN_80db781c), then
runs the stock ITCM ring writer FUN_00018bdc for one ring and a little more. It checks that
every byte written is inside the stock pre-record area, that each armed track's slot is where
the descriptors say (the stock code that copies the ring to the files reads the descriptors),
and that no other slot was written.

Needs: pip install unicorn

    python3 tools/x8prerec_check.py work/patch90/#PortaX8_0315.203 target/.../release/x8-patch
"""
import os
import struct
import subprocess
import sys

from unicorn import UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import (UC_ARM_REG_C1_C0_2, UC_ARM_REG_FPEXC, UC_ARM_REG_LR, UC_ARM_REG_R0, UC_ARM_REG_R1,
                               UC_ARM_REG_SP)

import x8fw

R = 0x81913A98                      # the recorder's block
MONO, STEREO, MONO_B, STEREO_B = 0x81913D40, 0x81913D60, 0x81913D80, 0x81913DA0
AREA, AREA_END = 0x822F3AD8, 0x83517AD8
NORMAL = 396_288
MASK, ROOM, RATE = 0x81CBE698, 0x81CBE680, 0x81CBE678
TRANSPORT, APP, DUAL_REC = 0x8196A3E5, 0x81E8CA90, 0x81E8CA91
STATE, BLOCK, WRITER = 0x2A2E0, 0x2A14C, 0x18BDC
SAMPLES, STUB, STACK = 0x20040000, 0x20050000, 0x20060000
FILL = 0xEE
GUARD = 0x100000                    # bytes checked on each side of the area


def symbols(elf):
    out = {}
    for line in subprocess.run(["nm", elf], capture_output=True, text=True, check=True).stdout.splitlines():
        address, _, name = line.split(" ", 2)
        for wanted in ("prerec_arm_hook", "BAT_ACTIVE", "state8PLAYBACK", "SCREEN_APP", "LONG_FRAMES",
                       "switches8SWITCHES"):
            if wanted in name:
                out[wanted] = int(address, 16)
    return out


class X8:
    def __init__(self, image, itcm, names):
        self.names = names
        uc = self.uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.mem_map(0, 0x80000)
        uc.mem_write(0x400, itcm)
        uc.mem_map(0x20000000, 0x80000)
        uc.mem_map(0x80000000, 0x8000000)
        # The floating point unit on, for the writer's float to 24-bit.
        uc.reg_write(UC_ARM_REG_C1_C0_2, 0xF << 20)
        uc.reg_write(UC_ARM_REG_FPEXC, 0x40000000)
        uc.mem_write(0x80000000, bytes(image[x8fw.APP_OFFSET:]))
        # movs r4,#0 ... a loop that calls the writer r6 times: r0 = samples, r1 = the block.
        code = struct.pack("<8H", 0x4628,   # mov r0, r5
                           0x4639,          # mov r1, r7
                           0x47A0,          # blx r4
                           0x3E01,          # subs r6, #1
                           0xD1FA,          # bne back to the start
                           0xBE00, 0xBE00, 0xBE00)
        uc.mem_write(STUB, code)
        uc.mem_write(STUB + 0x100, struct.pack("<2H", 0xBE00, 0xBE00))

    def w(self, address, value, fmt="<I"):
        self.uc.mem_write(address, struct.pack(fmt, value))

    def r(self, address):
        return struct.unpack("<I", self.uc.mem_read(address, 4))[0]

    def set_up(self, mask, sample_bytes, bat, room_frames=1 << 30, transport=1, switch=True):
        uc = self.uc
        for at, channels in ((MONO, 1), (STEREO, 2), (MONO_B, 1), (STEREO_B, 2)):
            uc.mem_write(at, struct.pack("<3I2H", AREA, channels * NORMAL * sample_bytes, NORMAL, channels, 1))
        for field, at in ((0x6B8, MONO), (0x6C0, STEREO), (0x6C8, MONO_B), (0x6D0, STEREO_B)):
            self.w(R + field, at)
        uc.mem_write(R + 0x64D, bytes([sample_bytes, sample_bytes]))
        for field in (0x62C, 0x6E0, 0x4C8, 0x9F4, 0x6DC):
            self.w(R + field, 0)
        uc.mem_write(R + 0x4D8, b"\0")
        self.w(MASK, mask)
        self.w(ROOM, room_frames)
        self.w(RATE, 192_000)
        uc.mem_write(TRANSPORT, bytes([transport]))
        uc.mem_write(APP, bytes([2, 3]))                 # the app byte, then DUAL REC off
        uc.mem_write(0x81E8D362, b"\0")                  # the 8 s mode
        uc.mem_write(self.names["BAT_ACTIVE"], bytes([bat]))
        self.w(self.names["switches8SWITCHES"], 0x80 if switch else 0)     # Longer PRE REC
        uc.mem_write(self.names["state8PLAYBACK"], b"\0")
        self.w(self.names["SCREEN_APP"], 2)
        uc.mem_write(STATE, bytes(0x100))
        uc.mem_write(AREA - GUARD, bytes([FILL]) * (AREA_END - AREA + 2 * GUARD))

    def call(self, address, r0=0, r1=0, count=10_000_000):
        uc = self.uc
        uc.reg_write(UC_ARM_REG_SP, STACK)
        uc.reg_write(UC_ARM_REG_LR, (STUB + 0x100) | 1)
        uc.reg_write(UC_ARM_REG_R0, r0)
        uc.reg_write(UC_ARM_REG_R1, r1)
        uc.emu_start(address | 1, STUB + 0x100, count=count)
        return uc.reg_read(UC_ARM_REG_R0)

    def write_frames(self, frames, sample_bytes):
        """Run the stock writer `frames` times. For 4 bytes a sample, sample k of the input is the
        byte k + 1, 4 times, and the writer copies it whole (its format 0xB). For 3 bytes, sample
        k is the float (k + 1) / 32 and the writer makes it 24-bit (format 0xA): 0, 0, 4(k + 1)."""
        from unicorn.arm_const import UC_ARM_REG_R4, UC_ARM_REG_R5, UC_ARM_REG_R6, UC_ARM_REG_R7
        uc = self.uc
        if sample_bytes == 4:
            uc.mem_write(SAMPLES, b"".join(bytes([k + 1]) * 4 for k in range(16)))
        else:
            uc.mem_write(SAMPLES, b"".join(struct.pack("<f", (k + 1) / 32) for k in range(16)))
        self.w(STATE + 0x14, 0xB if sample_bytes == 4 else 0xA)   # copy 4 bytes, or float to 24-bit
        uc.reg_write(UC_ARM_REG_SP, STACK)
        uc.reg_write(UC_ARM_REG_R4, WRITER | 1)
        uc.reg_write(UC_ARM_REG_R5, SAMPLES)
        uc.reg_write(UC_ARM_REG_R6, frames)
        uc.reg_write(UC_ARM_REG_R7, BLOCK)
        uc.emu_start(STUB | 1, STUB + 10)


def check(x8, name, mask, sample_bytes, bat, expect_times, **state):
    x8.set_up(mask, sample_bytes, bat, **state)
    result = x8.call(x8.names["prerec_arm_hook"])
    frames, slot = x8.r(MONO + 8), x8.r(MONO + 4)
    problems = []
    if result != 0:
        problems.append(f"arming returned {result}")
    if (frames, slot) != (expect_times * NORMAL, expect_times * NORMAL * sample_bytes):
        problems.append(f"mono descriptor has {frames} frames, {slot} bytes")
    if (x8.r(STEREO + 8), x8.r(STEREO + 4)) != (frames, 2 * slot):
        problems.append("stereo descriptor does not match the mono one")
    if (x8.r(MONO), x8.r(STEREO)) != (AREA, AREA):
        problems.append("a base moved")
    if x8.r(STATE + 0x58) != slot or x8.r(STATE + 0x44) - x8.r(STATE + 0x48) != slot:
        problems.append("the writer's state does not have the descriptor's slot")
    x8.write_frames(frames + 1000, sample_bytes)
    if x8.r(STATE + 0x10) != 1:
        problems.append("the ring did not wrap")
    memory = bytes(x8.uc.mem_read(AREA - GUARD, AREA_END - AREA + 2 * GUARD))
    untouched = bytes([FILL])
    if memory[:GUARD].strip(untouched) or memory[-GUARD:].strip(untouched):
        problems.append("BYTES WRITTEN OUTSIDE THE AREA")
    area = memory[GUARD:-GUARD]
    mono, pairs = mask & 0xFF, mask >> 16 & 0xF
    written = []
    for k in range(8):
        armed = bool(mono >> k & 1) or bool(pairs >> (k // 2) & 1)
        at = k * slot
        if at + slot > len(area):
            if armed:
                problems.append(f"slot {k} of an armed track ends after the area")
            # No slot starts here; what is there belongs to lower slots.
            continue
        part = area[at:at + slot]
        if armed:
            # A stereo pair's slot is two mono slots, with the pair's samples in turn.
            pair = bool(pairs >> (k // 2) & 1)
            tracks = (k // 2 * 2 + 1, k // 2 * 2 + 2) if pair else (k + 1,)
            sample = (lambda t: bytes([t]) * 4) if sample_bytes == 4 else (lambda t: bytes([0, 0, 4 * t]))
            frame = b"".join(sample(t) for t in tracks)
            if part != frame * (slot // len(frame)):
                problems.append(f"slot {k} is not full of the samples of track {tracks}")
            written.append(k)
        elif part.strip(untouched):
            problems.append(f"slot {k} was written and its track is not armed")
    seconds = frames / 192_000
    print(f"{'ok  ' if not problems else 'FAIL'} {name}: {expect_times} x, {seconds:.3f} s, slots written {written}"
          + "".join(f"\n       {p}" for p in problems))
    return not problems


def sequence(x8):
    """Arm a long ring, then arm again in other states without resetting the descriptors."""
    def arm(what, expect, **change):
        if "bat" in change:
            x8.uc.mem_write(x8.names["BAT_ACTIVE"], bytes([change["bat"]]))
        if "transport" in change:
            x8.uc.mem_write(TRANSPORT, bytes([change["transport"]]))
        if "mask" in change:
            x8.w(MASK, change["mask"])
        x8.call(x8.names["prerec_arm_hook"])
        got = (x8.r(MONO + 8) // NORMAL, x8.r(MONO + 4), x8.r(STEREO + 4))
        good = got == (expect, expect * NORMAL * 4, 2 * expect * NORMAL * 4)
        print(f"{'ok  ' if good else 'FAIL'} then {what}: {got[0]} x")
        return good

    x8.set_up(0b1100, 4, 1)
    ok = arm("inputs 3 and 4 armed", 3)
    ok &= arm("armed again during a take (a pause): unchanged", 3, transport=4)
    x8.uc.mem_write(STATE, bytes(0x100))
    ok &= arm("armed during a take with the MIX added: unchanged", 3, mask=0b1001100)
    refused = x8.uc.reg_read(UC_ARM_REG_R0) == 1 and x8.r(STATE + 0x58) == 0
    print(f"{'ok  ' if refused else 'FAIL'}      and the ring was not armed, as its slots would not fit")
    ok &= refused
    ok &= arm("armed with the MIX added, stopped: stock length", 1, transport=1)
    ok &= arm("armed with inputs 1 and 2", 4, mask=0b0011)
    ok &= arm("armed with the bat screen closed: stock length", 1, bat=0)
    ok &= arm("armed again with the bat screen closed: still stock", 1)
    return ok


def main(update_file, elf):
    info, image = x8fw.parse(open(update_file, "rb").read())
    itcm = open(os.path.join(os.path.dirname(__file__), "..", "work", "ram", "itcm-00000400.bin"), "rb").read()
    x8 = X8(image, itcm, symbols(elf))
    ok = True
    # name, mask, bytes in a sample, BAT DETECTOR open, the multiple expected
    ok &= check(x8, "float, inputs 3 and 4", 0b1100, 4, 1, 3)
    ok &= check(x8, "float, inputs 1 and 2", 0b0011, 4, 1, 4)
    ok &= check(x8, "24-bit, inputs 3 and 4", 0b1100, 3, 1, 4)
    ok &= check(x8, "float, stereo pair 2 (inputs 3 and 4 linked)", 1 << 17, 4, 1, 3)
    ok &= check(x8, "float, inputs 5 and 6", 0b110000, 4, 1, 2)
    ok &= check(x8, "float, inputs 3 and 4 and the MIX", 0b1001100, 4, 1, 1)
    ok &= check(x8, "float, inputs 3 and 4, bat screen closed (stock)", 0b1100, 4, 0, 1)
    ok &= check(x8, "float, inputs 3 and 4, Longer PRE REC off (stock)", 0b1100, 4, 1, 1, switch=False)
    ok &= check(x8, "float, inputs 3 and 4, room for 5 s on the card", 0b1100, 4, 1, 1, room_frames=5 * 192_000)
    ok &= check(x8, "float, inputs 3 and 4, room for 8 s on the card", 0b1100, 4, 1, 2, room_frames=8 * 192_000)
    ok &= sequence(x8)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:3]))
