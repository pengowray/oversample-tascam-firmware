"""Run the patch's watch screen (`patch/crash.rs`) in an emulator and save what it draws.

The watch draws red rows of hex when a bat screen is open and the DSP task has not run for 8 s.
This script loads a patched flash image, makes up that state, calls `crash::watch` once for each
second and `crash::sample` once for each audio interrupt in between, and writes the display as a
PNG file. It checks the counts that `sample` keeps against what the script fed it.

Needs: pip install unicorn

    python3 tools/x8emu_watch.py work/patch84/#PortaX8_0309-image.bin work/patch84/x8-patch-0309.elf out.png

The made-up state: of the 16,384 audio interrupts, 12,000 stop the stock Bluetooth task inside its
wait loop, 3,000 stop another handler while interrupt 23 (the Bluetooth UART) is being handled, and
the rest stop some other task.
"""
import struct
import subprocess
import sys
import zlib

from unicorn import UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_MSP, UC_ARM_REG_PC, UC_ARM_REG_PSP, UC_ARM_REG_SP

APP_AT, APP_BASE = 0x20000, 0x80000000
WIDTH, HEIGHT = 320, 480
FRAMEBUFFER = 0x87E00000
LCDIF_CUR_BUF = 0x402B8040
ICSR, IABR = 0xE000ED04, 0xE000E300
CCGR1 = 0x400FC06C
UART = 0x40190000
DRIVER, HANDLE = 0x81917C34, 0x81918A6C
BLUETOOTH_STACK = 0x81D776F4
OTHER_STACK = 0x81D70000
STOP = 0x87F00000
SAMPLES = 16384
AUDIO_IRQ, UART_IRQ = 3, 23


def symbols(elf):
    out = {}
    for line in subprocess.run(["nm", "-C", elf], capture_output=True, text=True, check=True).stdout.splitlines():
        address, _, name = line.split(" ", 2)
        out.setdefault(name, int(address, 16))
    return out


def segments(elf):
    """(address the bytes run at, bytes) for each segment of the ELF file that has bytes."""
    data = open(elf, "rb").read()
    phoff, phentsize, phnum = struct.unpack_from("<I", data, 28)[0], *struct.unpack_from("<HH", data, 42)
    for i in range(phnum):
        kind, offset, vaddr, _, filesz = struct.unpack_from("<5I", data, phoff + i * phentsize)
        if kind == 1 and filesz:
            yield vaddr, data[offset : offset + filesz]


def png(path, pixels):
    rows = b"".join(
        b"\0" + b"".join(bytes(((p >> 11) * 255 // 31, (p >> 5 & 63) * 255 // 63, (p & 31) * 255 // 31)) for p in pixels[y * WIDTH : (y + 1) * WIDTH])
        for y in range(HEIGHT)
    )

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 2, 0, 0, 0)
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def main(image, elf, out):
    sym = symbols(elf)
    crash = "x8_patch::patch::crash::"
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    for start, size in ((0, 0x80000), (0x20000000, 0x40000), (0x40000000, 0x400000), (APP_BASE, 0x8000000), (0xE0000000, 0x100000)):
        uc.mem_map(start, size)
    uc.mem_write(APP_BASE, open(image, "rb").read()[APP_AT:])
    # The image has the patch as the packer left it, with its build number. Only the code that
    # the patch copies into ITCM when a bat screen first opens comes from the ELF file.
    for address, data in segments(elf):
        if address < APP_BASE:
            uc.mem_write(address, data)

    def put(address, *words):
        uc.mem_write(address, struct.pack("<%dI" % len(words), *words))

    def get(address):
        return struct.unpack("<I", uc.mem_read(address, 4))[0]

    def call(address):
        uc.reg_write(UC_ARM_REG_MSP, 0x87F80000)
        uc.reg_write(UC_ARM_REG_SP, 0x87F80000)
        uc.reg_write(UC_ARM_REG_LR, STOP | 1)
        uc.emu_start(address | 1, STOP, count=20_000_000)
        assert uc.reg_read(UC_ARM_REG_PC) == STOP, "did not return: pc %#x" % uc.reg_read(UC_ARM_REG_PC)

    def stopped_task(stack, pc):
        """A task that the audio interrupt stopped at `pc`, with its saved registers on `stack`."""
        put(stack, 1, HANDLE, 0xD, 0x31, 0, pc | 1, pc, 0x21000000)
        uc.reg_write(UC_ARM_REG_PSP, stack)

    # A bat screen is open, the DSP task exists and has stopped writing LOAD_SECOND.
    uc.mem_write(sym["x8_patch::patch::state::BAT_ACTIVE"], b"\x01")
    uc.mem_write(sym["x8_patch::patch::state::ITCM_OK"], b"\x01")
    put(sym["x8_patch::patch::state::TASK"], 5)
    put(LCDIF_CUR_BUF, FRAMEBUFFER)
    # The stock Bluetooth driver with a phone connected, its UART and the UART's clock.
    put(DRIVER, UART)
    put(DRIVER + 0x24, HANDLE)
    put(DRIVER + 0x63C, 0x012D0000)
    put(DRIVER + 0x648, 1)
    put(HANDLE + 0x20, 0x000C000D)
    put(HANDLE + 0x2C, 0x00000200)
    put(CCGR1, 3 << 24)
    put(UART + 0x14, 0x00C00000)
    put(UART + 0x18, 0x0F2C0000)

    in_task, nested = 12_000, 3_000
    loop = (0x80DE0A2C, 0x80DE0A5A)
    stopped_task(BLUETOOTH_STACK + 0xAE4, loop[0])
    put(ICSR, 1 << 11 | 16 + AUDIO_IRQ)
    for second in range(1, 11):
        call(sym[crash + "watch"])
        if second == 8:
            assert get(sym[crash + "SAMPLES_LEFT"]) == SAMPLES
            for i in range(SAMPLES):
                if i < in_task:
                    stopped_task(BLUETOOTH_STACK + 0xAE4, loop[i % 2] if i < 2 else loop[0] + 2 * (i % 20))
                    put(ICSR, 1 << 11 | 16 + AUDIO_IRQ)
                    put(IABR, 1 << AUDIO_IRQ)
                elif i < in_task + nested:
                    put(ICSR, 16 + AUDIO_IRQ)
                    put(IABR, 1 << AUDIO_IRQ | 1 << UART_IRQ)
                else:
                    stopped_task(OTHER_STACK, 0x0002C4BA)
                    put(ICSR, 1 << 11 | 16 + AUDIO_IRQ)
                    put(IABR, 1 << AUDIO_IRQ)
                call(sym[crash + "sample"])
            stopped_task(BLUETOOTH_STACK + 0xAE4, 0x80DE0A40)
            put(BLUETOOTH_STACK + 0xAE4 + 0xFC, 0x0002C4BB, 0, 0, 0x00030E75)

    seen = [get(sym[crash + "ACTIVE_SEEN"] + 4 * i) for i in range(5)]
    counts = {
        "samples left": (get(sym[crash + "SAMPLES_LEFT"]), 0),
        "stopped another handler": (get(sym[crash + "NESTED"]), nested),
        "Bluetooth task underneath": (get(sym[crash + "BLUETOOTH_RUNNING"]), in_task + nested),
        "lowest address": (get(sym[crash + "PC_LOW"]), loop[0]),
        "highest address": (get(sym[crash + "PC_HIGH"]), loop[1]),
        "interrupts seen, IABR0": (seen[0], 1 << AUDIO_IRQ | 1 << UART_IRQ),
    }
    ok = True
    for name, (found, expected) in counts.items():
        ok &= found == expected
        print("%-28s %#10x  expected %#10x  %s" % (name, found, expected, "ok" if found == expected else "WRONG"))
    pixels = struct.unpack("<%dH" % (WIDTH * HEIGHT), uc.mem_read(FRAMEBUFFER, WIDTH * HEIGHT * 2))
    png(out, pixels)
    print("wrote", out)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:4]))
