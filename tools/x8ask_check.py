"""Check the request for the Remote code (Bluetooth message 0x424F) in an emulator.

Loads a patched flash image and calls the patch's hooks as the stock firmware does: the gate
hook with a frame from a phone, the settings hook with the message, and the connect hook. The
stock functions they call (the packet reader, the Bluetooth sender, the refusal) are replaced
by returns that record their arguments. The X8's side of the press (the app) is made up by
writing the patch's own state words.

Needs: pip install unicorn

    python3 tools/x8ask_check.py work/patch90/#PortaX8_0315.203 target/.../release/x8-patch
"""
import struct
import subprocess
import sys

from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_SP

import x8fw

READ, REFUSE, SEND, CONNECTED = 0x80D90D58, 0x80D941D0, 0x80DE1CD4, 0x80DCF490
RETURN, STACK, FRAME = 0x20050000, 0x20060000, 0x20040000
CODE_DIGITS = b"493817"
BLOCKS_A_SECOND = 48_000


def symbols(elf):
    wanted = ("bluetooth::ASKED_AT", "bluetooth::ASKED", "bluetooth::GIVEN_AT", "bluetooth::GIVEN",
              "bluetooth::ASK_ON_SCREEN", "bluetooth::CODE", "bluetooth::UNLOCKED", "bluetooth::bluetooth_hook",
              "bluetooth::bluetooth_gate_hook", "bluetooth::bluetooth_connect_hook", "state::BLOCKS",
              "state::BAT_ACTIVE")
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
        uc.mem_map(0x20000000, 0x80000)
        uc.mem_map(0x80000000, 0x8000000)
        uc.mem_write(0x80000000, bytes(image[x8fw.APP_OFFSET:]))
        for at in (READ, REFUSE, SEND, CONNECTED):
            uc.mem_write(at, struct.pack("<H", 0x4770))          # bx lr
        uc.mem_write(RETURN, struct.pack("<2H", 0xBE00, 0xBE00))
        uc.hook_add(UC_HOOK_CODE, self.on_stock, begin=READ, end=SEND + 2)
        uc.hook_add(UC_HOOK_MEM_UNMAPPED, lambda u, access, address, size, value, d: u.mem_map(address & ~0xFFF, 0x1000) or True)
        self.calls = []

    def on_stock(self, uc, address, size, data):
        r0, r1 = uc.reg_read(UC_ARM_REG_R0), uc.reg_read(UC_ARM_REG_R1)
        if address == SEND:
            self.calls.append(("send", bytes(uc.mem_read(r0, r1))))
        elif address == REFUSE:
            self.calls.append(("refuse", None))
        elif address == READ:
            self.calls.append(("read", bytes(uc.mem_read(r0, r1))))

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

    def ask(self, number, kind=b"A"):
        """The settings hook with a request: its message starts at the packet's class byte."""
        message = bytes([0x30]) + kind + bytes([0x42, 0x4F, number]) + bytes(7)
        self.uc.mem_write(FRAME, message + bytes(8))
        calls = self.call("bluetooth_hook", FRAME, 0x21)
        sent = [packet for what, packet in calls if what == "send"]
        if len(sent) == 1 and sent[0][:6] == b"DR\x30\x20\x42\x4f":
            return sent[0][6], sent[0][7], sent[0][8:14]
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

    none = bytes(6)
    now = 10 * BLOCKS_A_SECOND
    x8.put("BLOCKS", now)
    x8.code(False)
    check("Remote code off: state 0, no code", x8.ask(47), (0, 47, none))
    x8.code(True)
    x8.put("BAT_ACTIVE", 0, 1)
    check("no bat screen: state 1", x8.ask(47), (1, 47, none))
    check("the request is kept with its number", x8.get("ASKED"), 47)
    x8.put("BAT_ACTIVE", 1, 1)
    x8.put("ASK_ON_SCREEN", 0, 1)
    check("a bat screen, not the Phone page: state 2", x8.ask(47), (2, 47, none))
    x8.put("ASK_ON_SCREEN", 1, 1)
    check("the button is shown: state 3", x8.ask(47), (3, 47, none))
    x8.put("GIVEN", 47)
    x8.put("GIVEN_AT", now)
    check("another number after a press: state 3, no code", x8.ask(48), (3, 48, none))
    check("the pressed number: state 4 and the code", x8.ask(47), (4, 47, CODE_DIGITS))
    check("the code is sent once", x8.ask(47), (3, 47, none))
    x8.put("GIVEN", 47)
    x8.put("GIVEN_AT", now - 6 * BLOCKS_A_SECOND)
    check("a press more than 5 s ago: state 3, no code", x8.ask(47), (3, 47, none))
    x8.put("GIVEN", 0)
    check("a number under 10 is refused", x8.ask(5), [("refuse", None)])
    check("a get of the message is refused", x8.ask(47, b"B"), [("refuse", None)])
    x8.put("GIVEN", 47)
    x8.put("GIVEN_AT", now)
    x8.call("bluetooth_connect_hook")
    check("a new connection clears the request and the press", (x8.get("ASKED"), x8.get("GIVEN")), (0, 0))
    check("so a press does not serve the next phone", x8.ask(47), (3, 47, none))

    # The gate, with the link locked: the request is read alone, and does not unlock.
    x8.put("UNLOCKED", 0, 1)
    request = b"DR\x30A\x42\x4f" + bytes([47]) + bytes(7)
    button = b"DR\x10A\x00\x09" + bytes(8)
    x8.uc.mem_write(FRAME, request + button)
    check("locked: the request is read without the packet after it",
          x8.call("bluetooth_gate_hook", FRAME, 28, 1), [("read", request)])
    x8.uc.mem_write(FRAME, button + request)
    check("locked: a request after another packet is dropped", x8.call("bluetooth_gate_hook", FRAME, 28, 1), [])
    check("the link is still locked", x8.get("UNLOCKED", 1), 0)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:3]))
