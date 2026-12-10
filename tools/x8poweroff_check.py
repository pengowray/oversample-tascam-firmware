"""Check the power-off message (Bluetooth message 0x4250) and the gain path bits of the status
reply (0x4240, offset 13) in an emulator.

Loads a patched flash image and calls the patch's hooks as the stock firmware does: the gate hook
with a frame from a phone and the settings hook with the message. The stock functions they call
(the packet reader, the Bluetooth sender, the refusal, the message block allocator, the mailbox
send and task 4's busy getter) are replaced by returns that record their arguments.

It does not run task 1, so it shows that button code 0x54 is posted to mailbox 1, not that the X8
then powers off.

Usage: x8poweroff_check.py <patched .203> <patch ELF>
"""
import struct
import subprocess
import sys

from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_SP

import x8fw

READ, REFUSE, SEND = 0x80D90D58, 0x80D941D0, 0x80DE1CD4
NEW_MESSAGE, SND_MBX, TASK_4_BUSY = 0x80D70026, 0x0002DB04, 0x80DC9356
RETURN, STACK, FRAME, BLOCK = 0x20050000, 0x20060000, 0x20040000, 0x20041000
CODE_DIGITS = b"493817"
POWER_KEY = 0x54


def symbols(elf):
    wanted = ("bluetooth::CODE", "bluetooth::UNLOCKED", "bluetooth::bluetooth_hook", "bluetooth::bluetooth_gate_hook",
              "bluetooth::REPORT", "remote::GOAL", "clock::STEP", "gain_switch::LOW_SEEN", "state::BLOCKS", "state::BAT_ACTIVE", "buttons::POWER_OFF_POSTED")
    out = {}
    for line in subprocess.run(["nm", "-C", elf], capture_output=True, text=True, check=True).stdout.splitlines():
        address, _, name = line.split(" ", 2)
        for key in wanted:
            if name.endswith(key):
                out.setdefault(key.split("::")[1], []).append(int(address, 16))
    return {key: sorted(found) for key, found in out.items()}


class X8:
    def __init__(self, image, names):
        self.n = names
        uc = self.uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.mem_map(0, 0x40000)
        uc.mem_map(0x20000000, 0x80000)
        uc.mem_map(0x80000000, 0x8000000)
        uc.mem_write(0x80000000, bytes(image[x8fw.APP_OFFSET:]))
        self.stubs = (READ, REFUSE, SEND, NEW_MESSAGE, SND_MBX, TASK_4_BUSY)
        for at in self.stubs:
            uc.mem_write(at, struct.pack("<H", 0x4770))          # bx lr
        uc.mem_write(RETURN, struct.pack("<2H", 0xBE00, 0xBE00))
        uc.hook_add(UC_HOOK_CODE, self.on_stock)
        uc.hook_add(UC_HOOK_MEM_UNMAPPED, lambda u, access, address, size, value, d: u.mem_map(address & ~0xFFF, 0x1000) or True)
        self.calls = []
        self.task_4_busy = 0

    def on_stock(self, uc, address, size, data):
        if address not in self.stubs:
            return
        r0, r1 = uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)
        if address == SEND:
            self.calls.append(("send", bytes(uc.mem_read(r0, r1))))
        elif address == REFUSE:
            self.calls.append(("refuse", None))
        elif address == READ:
            self.calls.append(("read", bytes(uc.mem_read(r0, r1))))
        elif address == NEW_MESSAGE:
            uc.mem_write(r0, struct.pack("<I", BLOCK))
            uc.reg_write(UC_ARM_REG_R0, 0)
        elif address == SND_MBX:
            block = bytes(uc.mem_read(r1, 8 + 0x14))
            category, kind, code = struct.unpack_from("<HxxHxxi", block, 8)
            self.calls.append(("post", r0, category, kind, code))
        elif address == TASK_4_BUSY:
            uc.reg_write(UC_ARM_REG_R0, self.task_4_busy)

    def put(self, name, value, size=4, which=0):
        self.uc.mem_write(self.n[name][which], value.to_bytes(size, "little"))

    def get(self, name, size=4):
        return int.from_bytes(self.uc.mem_read(self.n[name][0], size), "little")

    def code(self, on):
        digits = CODE_DIGITS if on else bytes(6)
        self.uc.mem_write(self.n["CODE"][0], digits[:4])
        self.uc.mem_write(self.n["CODE"][1], digits[4:] + bytes([on, 0]))

    def call(self, name, r0=0, r1=0, r2=0):
        uc = self.uc
        self.calls = []
        uc.reg_write(UC_ARM_REG_SP, STACK)
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        for register, value in ((UC_ARM_REG_R0, r0), (UC_ARM_REG_R1, r1), (UC_ARM_REG_R2, r2)):
            uc.reg_write(register, value)
        uc.emu_start(self.n[name][0] | 1, RETURN, count=2_000_000)
        return self.calls

    def message(self, number, value, kind=b"A"):
        """The settings hook with a bat message: it starts at the packet's class byte."""
        self.uc.mem_write(FRAME, bytes([0x30]) + kind + bytes([0x42, number, value]) + bytes(7) + bytes(8))
        return self.call("bluetooth_hook", FRAME, 0x21)

    def power_off(self, value=1, kind=b"A"):
        calls = self.message(0x50, value, kind)
        posts = [call[1:] for call in calls if call[0] == "post"]
        sent = [packet for what, *rest in calls if what == "send" for packet in rest]
        if len(sent) == 1 and sent[0][:6] == b"DR\x30\x20\x42\x50":
            return sent[0][6], posts
        return calls


def main(update_file, elf):
    info, image = x8fw.parse(open(update_file, "rb").read())
    x8 = X8(image, symbols(elf))
    ok = True

    def check(name, got, want):
        nonlocal ok
        good = got == want
        ok &= good
        print(f"{'ok  ' if good else 'FAIL'} {name}" + ("" if good else f"\n       got {got!r}, wanted {want!r}"))

    press = [(1, 0, 0, POWER_KEY)]
    x8.put("BLOCKS", 480_000)
    x8.code(False)
    check("Remote code off: refused, nothing posted", x8.power_off(), [("refuse", None)])
    x8.code(True)
    x8.put("UNLOCKED", 0, 1)
    check("code on, link locked: refused, nothing posted", x8.power_off(), [("refuse", None)])
    x8.put("UNLOCKED", 1, 1)
    check("unlocked: result 1, and button code 0x54 posted to mailbox 1 as a press", x8.power_off(), (1, press))
    check("a value other than 1 is refused", x8.power_off(2), [("refuse", None)])
    check("a get of the message is refused", x8.power_off(1, b"B"), [("refuse", None)])
    x8.task_4_busy = 1
    check("task 4 running a command: result 0, nothing posted", x8.power_off(), (0, []))
    x8.task_4_busy = 0
    x8.put("BAT_ACTIVE", 1, 1)
    x8.put("GOAL", 1)
    check("a phone command under way: result 0, nothing posted", x8.power_off(), (0, []))
    x8.put("GOAL", 0)
    x8.put("STEP", 1)
    check("a clock set under way: result 0, nothing posted", x8.power_off(), (0, []))
    x8.put("BAT_ACTIVE", 0, 1)
    x8.put("GOAL", 1)
    check("flags left set with no bat screen open do not stop it", x8.power_off(), (1, press))
    check("the posted power-off is noted", x8.get("POWER_OFF_POSTED", 1), 1)
    x8.put("STEP", 0)
    x8.put("GOAL", 0)

    # The gate, with the link locked: the packet is dropped.
    x8.put("UNLOCKED", 0, 1)
    request = b"DR\x30A\x42\x50\x01" + bytes(7)
    x8.uc.mem_write(FRAME, request)
    check("locked: the gate drops the packet", x8.call("bluetooth_gate_hook", FRAME, 14, 1), [])

    # The status reply's last byte: inputs seen on the low-gain path, cleared by the read. With the
    # merge state all zero no input has two paths, so the high four bits are 0.
    x8.put("UNLOCKED", 1, 1)
    x8.put("REPORT", 0x0C_05_03_00)
    x8.put("LOW_SEEN", 0b101000, 1)

    def status():
        sent = [packet for what, *rest in x8.message(0x40, 0, b"B") if what == "send" for packet in rest]
        return sent[0][10:14] if len(sent) == 1 else sent

    check("status: inputs 4 and 6 were on low gain, after the report's three bytes", status(), bytes([0x0C, 0x05, 0x03, 0b1010]))
    check("status again: the bits were cleared by the read", status(), bytes([0x0C, 0x05, 0x03, 0]))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:3]))
