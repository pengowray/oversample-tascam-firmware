#!/usr/bin/env python3
"""The two fixes for the stock Bluetooth code on their own, and their checks in an emulator.

    x8uartfix.py check OFFICIAL.203
        Runs the stock UART interrupt handler and the fixed one in Unicorn, on made-up states of
        the UART and of the driver, then the stock packet reader and the fixed one on made-up
        frames, and prints what each does. Needs unicorn and capstone.

    x8uartfix.py pack OFFICIAL.203 OUT.203 --build N
        Writes an update file that is the official firmware with the two fixes and nothing else.

The fixes are in tools/x8patch.py (uart_fix_stub, apply_reader_fix), which also puts them into
the bat firmware. docs/HOMEBREW.md has the faults and the tests: "The UART transmit interrupt that
never stops" and "The packet reader that goes back".
"""

import argparse
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import x8fw
import x8patch

UART = 0x40190000                 # LPUART4, the Bluetooth adapter's
STAT, CTRL, DATA, FIFO, WATER = 0x14, 0x18, 0x1C, 0x28, 0x2C
TDRE, TC, RDRF = 1 << 23, 1 << 22, 1 << 21          # STAT: transmit register empty, transmit complete, byte received
TIE, TCIE, RIE, TE, RE = 1 << 23, 1 << 22, 1 << 21, 1 << 19, 1 << 18   # CTRL
# The driver's handle (lpuart_handle_t).
TX_DATA, TX_LEFT, RX_LEFT, RING, RING_BYTES, HEAD, TAIL, CALLBACK, TX_STATE = 0, 4, 0x10, 0x18, 0x1C, 0x20, 0x22, 0x24, 0x2C
TX_IDLE_EVENT = 0x516             # kStatus_LPUART_TxIdle, which the driver's callback turns into "send finished"

HANDLE, BYTES, RING_AT, STACK, RETURN, ON_EVENT = 0x81F00000, 0x81F01000, 0x81F02000, 0x81F10000, 0x81F20000, 0x81F20010
COUNTER = x8patch.UART_REPAIRS
ASSERT = 0x80D9055C               # the stock assert function


class Unit:
    """One copy of the firmware in an emulator, with the UART's registers as plain memory."""

    def __init__(self, image, key, fixed, counting=True):
        from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_WRITE, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
        image = bytearray(image)
        if fixed:
            error = x8patch.apply_uart_fix(image, key, COUNTER if counting else None)
            if error:
                raise ValueError(error)
        self.handler, self.repairs = x8patch.UART_HANDLER[key], int(fixed and counting)
        self.uc = uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.mem_map(0x80000000, 0x2000000)
        uc.mem_write(0x80000000, bytes(image[x8fw.APP_OFFSET:]))
        uc.mem_map(UART, 0x1000)
        uc.mem_write(RETURN, struct.pack("<2H", 0xBE00, 0xBE00))     # bkpt: the handler's return
        uc.mem_write(ON_EVENT, struct.pack("<H", 0x4770))            # bx lr: the driver's callback
        self.events, self.sent, self.asserted = [], [], False
        uc.hook_add(UC_HOOK_CODE, self.on_code, begin=ON_EVENT, end=ON_EVENT)
        uc.hook_add(UC_HOOK_CODE, self.on_assert, begin=ASSERT, end=ASSERT)
        uc.hook_add(UC_HOOK_MEM_WRITE, self.on_data, begin=UART + DATA, end=UART + DATA + 3)

    def on_code(self, uc, address, size, data):
        from unicorn.arm_const import UC_ARM_REG_R2
        self.events.append(uc.reg_read(UC_ARM_REG_R2))

    def on_assert(self, uc, address, size, data):
        self.asserted = True
        uc.emu_stop()

    def on_data(self, uc, access, address, size, value, data):
        self.sent.append(value & 0xFF)

    def word(self, address):
        return struct.unpack("<I", self.uc.mem_read(address, 4))[0]

    def put(self, address, value):
        self.uc.mem_write(address, struct.pack("<I", value))

    def start(self, ctrl, stat, to_send, sending):
        """Set the UART and the driver: `to_send` bytes left of a send, `sending` whether one is in progress."""
        uc = self.uc
        uc.mem_write(UART, bytes(0x1000))
        uc.mem_write(HANDLE, bytes(0x40))
        uc.mem_write(BYTES, bytes(range(0x41, 0x61)))
        self.put(UART + CTRL, ctrl)
        self.put(UART + STAT, stat)
        self.put(HANDLE + TX_DATA, BYTES)
        self.put(HANDLE + TX_LEFT, to_send)
        self.put(HANDLE + RING, RING_AT)
        self.put(HANDLE + RING_BYTES, 0x400)
        self.put(HANDLE + CALLBACK, ON_EVENT | 1)
        uc.mem_write(HANDLE + TX_STATE, bytes([1 if sending else 0]))
        self.put(COUNTER, 0)
        self.events.clear()
        self.sent.clear()

    def interrupt(self):
        """Run the handler once, as the UART's interrupt does."""
        from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_SP
        uc = self.uc
        uc.reg_write(UC_ARM_REG_R0, UART)
        uc.reg_write(UC_ARM_REG_R1, HANDLE)
        uc.reg_write(UC_ARM_REG_SP, STACK)
        uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
        uc.emu_start(self.handler | 1, RETURN, count=100_000)
        if self.asserted or uc.reg_read(UC_ARM_REG_SP) != STACK:
            raise RuntimeError("the handler did not return")

    def state(self):
        """Everything the handler can change, apart from the counter."""
        return (bytes(self.uc.mem_read(UART, 0x40)), bytes(self.uc.mem_read(HANDLE, 0x40)),
                bytes(self.uc.mem_read(RING_AT, 0x400)), tuple(self.events), tuple(self.sent))

    def interrupts_on(self):
        ctrl = self.word(UART + CTRL)
        return "+".join(name for name, bit in (("TIE", TIE), ("TCIE", TCIE)) if ctrl & bit) or "neither"


def disassembly(image, key):
    import capstone
    md = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB | capstone.CS_MODE_MCLASS)
    stub = x8patch.uart_fix_stub(x8patch.UART_HANDLER[key], COUNTER)
    code = stub[:-4]
    lines = [f"  {i.address:08x}  {i.bytes.hex():<8}  {i.mnemonic} {i.op_str}" for i in md.disasm(code, x8patch.UART_FIX_AT)]
    lines.append(f"  {x8patch.UART_FIX_AT + len(code):08x}  {stub[-4:].hex():<8}  .word 0x{struct.unpack('<I', stub[-4:])[0]:08x}")
    return lines


def check(image, key):
    for line in disassembly(image, key):
        print(line)
    stock, fixed, plain = Unit(image, key, False), Unit(image, key, True), Unit(image, key, True, counting=False)
    results = []

    def report(name, ok, detail):
        results.append(ok)
        print(f"{'ok  ' if ok else 'FAIL'}  {name}: {detail}")

    # States where the stock handler is right: the fixed one must do the same, and count nothing.
    idle = TE | RE | RIE
    same = [
        ("3 bytes left to send", idle | TIE, TDRE, 3, True),
        ("9 bytes left to send", idle | TIE, TDRE, 9, True),
        ("last byte sent, waiting for transmit complete", idle | TCIE, TDRE | TC, 0, True),
        ("a byte received", idle, TDRE | TC | RDRF, 0, False),
        ("a byte received during a send", idle | TIE, TDRE | RDRF, 2, True),
        ("nothing to do", idle, TDRE | TC, 0, False),
    ]
    for name, ctrl, stat, to_send, sending in same:
        for unit in (stock, fixed, plain):
            unit.start(ctrl, stat, to_send, sending)
            unit.put(UART + WATER, 1 << 24 if stat & RDRF else 0)     # one byte in the receive FIFO
            unit.interrupt()
        ok = stock.state() == fixed.state() == plain.state() and fixed.word(COUNTER) == 0
        report(name, ok, f"both fixed handlers do the same as stock, sent {len(fixed.sent)} bytes, events "
                         f"{[hex(e) for e in fixed.events]}, then on: {fixed.interrupts_on()}")

    # The fault. A send's last byte goes out: the handler turns TIE off and TCIE on. A task then writes
    # the control register's value from before that, the byte finishes, and the interrupt is taken.
    for unit, name in ((stock, "stock handler (expected to go on for ever)"), (fixed, "fixed handler, as in the bat firmware"),
                       (plain, "fixed handler, as in the stock firmware with the fix (counts nothing)")):
        unit.start(idle | TIE, TDRE, 1, True)
        unit.interrupt()
        after_last_byte = unit.interrupts_on()
        unit.put(UART + CTRL, idle | TIE)              # the task's old value
        unit.put(UART + STAT, TDRE | TC)
        taken = 0
        while taken < 1000 and unit.word(UART + CTRL) & (TIE | TCIE):
            unit.interrupt()
            taken += 1
        finished = TX_IDLE_EVENT in unit.events and unit.uc.mem_read(HANDLE + TX_STATE, 1)[0] == 0
        detail = (f"after the last byte on: {after_last_byte}; after the old value is written back, "
                  f"{'still being taken after 1000 interrupts' if taken == 1000 else f'{taken} interrupts and then none'}, "
                  f"send finished: {finished}, repairs counted: {unit.word(COUNTER)}")
        ok = taken == 1000 and not finished if unit is stock else taken == 1 and finished
        report(f"fault, {name}", ok and unit.word(COUNTER) == unit.repairs, detail)

    # TIE on with no send in progress at all: off again, and no "send finished" that nobody waits for.
    for unit in (fixed, plain):
        unit.start(idle | TIE, TDRE | TC, 0, False)
        unit.interrupt()
        report("TIE on while no send is in progress", unit.interrupts_on() == "neither" and not unit.events,
               f"then on: {unit.interrupts_on()}, events {[hex(e) for e in unit.events]}")
    return 0 if all(results) else 1


READER, READER_HANDLER, READER_SEND, COPY = 0x80D90D58, 0x80D91014, 0x80D6C3A0, 0x80D4FCEC
FRAME = 0x81F00000


def read_frame(image, key, frame, fixed):
    """Run the packet reader on `frame`. Returns (whether it returned, the frame offsets of the
    packets it handled)."""
    from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_UNMAPPED, UC_MODE_MCLASS, UC_MODE_THUMB, Uc, UcError
    from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_SP
    image = bytearray(image)
    if fixed:
        error = x8patch.apply_reader_fix(image, key)
        if error:
            raise ValueError(error)
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.mem_map(0x80000000, 0x2000000)
    uc.mem_write(0x80000000, bytes(image[x8fw.APP_OFFSET:]))
    # The packet handler, the sender and memcpy (which runs from ITCM) return at once.
    for address in (READER_HANDLER, READER_SEND, COPY):
        uc.mem_write(address, struct.pack("<H", 0x4770))
    uc.mem_write(RETURN, struct.pack("<2H", 0xBE00, 0xBE00))
    handled = []
    uc.hook_add(UC_HOOK_CODE, lambda u, a, s, d: handled.append(u.reg_read(UC_ARM_REG_R0) - FRAME),
                begin=READER_HANDLER, end=READER_HANDLER)

    def copy(u, a, s, d):
        to, source, count = (u.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
        u.mem_write(to, bytes(u.mem_read(source, count)))
    uc.hook_add(UC_HOOK_CODE, copy, begin=COPY, end=COPY)

    def unmapped(u, access, address, size, value, d):
        u.mem_map(address & ~0xFFF, 0x1000)
        return True
    uc.hook_add(UC_HOOK_MEM_UNMAPPED, unmapped)
    # The payload ring: 0x800 bytes that end at the literal the reader compares with.
    word = lambda at: struct.unpack("<I", uc.mem_read(at, 4))[0]
    state, ring_end = word((0x80D90E16 + 4 & ~3) + 0x314), word((0x80D90EBC + 4 & ~3) + 0x274)
    for field in (0xB5C, 0xB60):
        uc.mem_write(state + field, struct.pack("<I", ring_end - 0x800))
    uc.mem_write(FRAME, bytes(frame) + bytes(64))
    uc.reg_write(UC_ARM_REG_R0, FRAME)
    uc.reg_write(UC_ARM_REG_R1, len(frame))
    uc.reg_write(UC_ARM_REG_R2, 1)
    uc.reg_write(UC_ARM_REG_SP, STACK)
    uc.reg_write(UC_ARM_REG_LR, RETURN | 1)
    try:
        uc.emu_start(READER | 1, RETURN, count=2_000_000)
    except UcError:
        return False, handled
    return uc.reg_read(UC_ARM_REG_PC) == RETURN, handled


def check_reader(image, key):
    """The stock packet reader and the fixed one on the same frames."""
    def packet(kind, length=0, payload=b""):
        return bytes([0x44, 0x52, kind, 0x41, 0x39, 0, 0, 0, 0, 0, 0, 0, length >> 8, length & 0xFF]) + payload
    plain = packet(0x10)
    results = []
    # (name, frame, whether the stock reader returns)
    frames = [("six packets", plain * 6, True),
              ("a payload packet of 4 bytes between two packets", plain + packet(0xF0, 4, b"abcd") + plain, True),
              ("a payload packet too long by 242 bytes, after six packets", plain * 6 + packet(0xF0, 0x100), True),
              ("a payload packet with length 0xFFF2, alone", packet(0xF0, 0xFFF2), True),
              ("a payload packet with length 0xFFF2, after six packets", plain * 6 + packet(0xF0, 0xFFF2), False),
              ("a payload packet with length 0xFFFF, after six packets", plain * 6 + packet(0xF0, 0xFFFF), True)]
    for name, frame, stock_returns in frames:
        (stock_done, stock), (fixed_done, fixed) = read_frame(image, key, frame, False), read_frame(image, key, frame, True)
        # The fixed reader returns, and handles each packet once and in order. Where the stock
        # reader is right, the fixed one handles the same packets.
        ok = fixed_done and fixed == sorted(set(fixed)) and stock_done == stock_returns and (not stock_done or set(stock) == set(fixed))
        results.append(ok)
        print(f"{'ok  ' if ok else 'FAIL'} reader, {name}: stock {'returns' if stock_done else 'does not return'} "
              f"({len(stock)} packets handled), fixed {'returns' if fixed_done else 'does not return'} ({len(fixed)})")
    return 0 if all(results) else 1


def main(argv):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("check")
    a.add_argument("official")
    a = sub.add_parser("pack")
    a.add_argument("official")
    a.add_argument("update")
    a.add_argument("--build", type=int, required=True)
    args = p.parse_args(argv)

    info, image = x8fw.parse(open(args.official, "rb").read())
    key = (info["version"], info["build"])
    if x8fw.check(info) or key not in x8patch.UART_HANDLER:
        print("the base file is not an unmodified official update that the fix is known for")
        return 1
    if args.cmd == "check":
        return check(image, key) | check_reader(image, key)
    image = bytearray(image)
    error = x8patch.apply_uart_fix(image, key) or x8patch.apply_reader_fix(image, key)
    if error:
        print(f"refused: {error}")
        return 1
    work = os.path.splitext(args.update)[0] + "-image.bin"
    os.makedirs(os.path.dirname(os.path.abspath(args.update)), exist_ok=True)
    open(work, "wb").write(image)
    return x8fw.main(["pack", work, args.update, "--base", args.official, "--build", str(args.build)])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
