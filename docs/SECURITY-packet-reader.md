# A Bluetooth packet that freezes the Portacapture X8 (stock firmware V2.03)

Written 2026-12-09. Severity: low. The fault was found by reading the firmware and confirmed in an emulator. The
packet has not been sent to a real X8.

## Who wrote this, and the names used

This comes from a project that patches TASCAM's V2.03 firmware for the Portacapture X8. It is not connected with
TASCAM. The faults described are in TASCAM's own firmware and were found while writing the patch.

| Name | Meaning |
|---|---|
| Stock firmware | TASCAM's own firmware, unchanged |
| Bat firmware | The project's patched V2.03, which adds a bat detector to the X8. Its builds are numbered B310, B313 and so on. Made at [x8bat.oversample.com](https://x8bat.oversample.com/). |
| Stock-only file (build 1218) | TASCAM's V2.03 with only the two Bluetooth fixes described in these documents, and no bat detector. Made at the same page. |
| Phone page | The project's web page that talks to the X8 through the adapter, from Chrome ([remote.oversample.com](https://remote.oversample.com/)) |
| AK-BT1 | TASCAM's optional Bluetooth adapter, which plugs into the X8 |

## Summary

A Portacapture X8 with the AK-BT1 Bluetooth adapter fitted reads packets from any Bluetooth LE device that connects
to it. One malformed packet makes the firmware's Bluetooth task loop without end. The task has a high priority, so
the screen and the buttons stop answering. This is a denial of service: the attacker can stop the recorder, and
gains nothing else from this fault.

| | |
|---|---|
| Affected | Portacapture X8, firmware V2.03 (build 217). The same code is in the Portacapture X6 V2.03 and the DR-10L Pro V2.14 (see "Other TASCAM products"). |
| Needs | An AK-BT1 fitted, Bluetooth on, the attacker in Bluetooth range, and no other device connected (see "Who can send it") |
| Does not need | A code, a paired device, or any press on the X8, as far as our own connections showed |
| Effect | The X8 stops answering until it is restarted. Expected from the code and from a similar freeze we saw; not tried. |
| Not shown | Memory corruption, code execution, or reading data |
| Fixed in | Bat firmware B313 and later, and the stock-only file build 1218 (`tools/x8uartfix.py pack`). Not fixed by TASCAM. |

## The fault

`FUN_80d90d58` reads the packets in one frame from the phone. Each packet is 14 bytes and starts with `DR`. A
payload packet (class 0xF0) carries more bytes after the 14, and their count is a 16-bit length at offsets 12 and 13.

1. The reader keeps its place in the frame in a 16-bit value.
2. When a payload packet's length runs past the end of the frame, the reader writes 0xFFAA into the length field
   and passes the packet to its handler. It then still moves its place forward by 14 plus the length it first read.
3. With a length of 0xFFF2, 14 plus the length is 0x10000, which is 0 in 16 bits. The place does not move.
4. The reader reads the same packet again. Its length is now 0xFFAA, so the place moves back by 0x48 (72) bytes.
5. If the packet starts 72 bytes or more into the frame, the reader is now at an earlier packet. It reads forward
   to the bad packet and goes back again, for ever. If the packet is nearer the start of the frame, the place
   wraps to a value past the end and the reader stops, so nothing happens.

So the attack frame is five or more ordinary packets followed by one payload packet with length 0xFFF2.

## What we measured

In the Unicorn emulator, on the V2.03 code, with the packet handler replaced by a stub (`tools/x8uartfix.py check`):

| Frame | Stock reader | Fixed reader |
|---|---|---|
| Six packets, then a payload packet with length 0xFFF2 | still running after 2,000,000 instructions, 59,701 packets handled | returns, 7 handled |
| A payload packet with length 0xFFF2, alone | returns, packet handled twice | returns, handled once |
| Four other frames (ordinary, a valid payload, lengths 0x0100 and 0xFFFF) | returns | returns, the same packets handled |

Not measured: what the real handler does with the repeated packets, and what the X8 does to a take that is being
recorded when the task loops. The Bluetooth task has priority 3, above the task that draws the screen and reads the
buttons. In a different freeze of the same task (the UART fault, [UART-freeze.md](UART-freeze.md)) the screen and buttons
stopped and the unit had to be restarted.

## Who can send it

- The attacker must be in Bluetooth LE range, a few tens of metres at most.
- The X8 must have an AK-BT1 fitted and Bluetooth turned on. The X8 has no Bluetooth of its own.
- Our phone and PC connected with no code and no confirmation on the X8. We did not look for a pairing setting.
- The adapter appears to take one connection at a time, so an X8 that already has a phone connected would not
  accept the attacker. This comes from our own use and was not tested on purpose.

## Why it is minor

A device that can send this packet can already do more with ordinary packets, which the stock firmware accepts from
anyone who connects:

- start and stop recording, and change settings (levels, file format, the clock);
- delete files from the card, one at a time;
- send payload commands 0x50 to 0x57, which upload data to the X8. We believe the last of them starts a firmware
  update. We have never sent them.

The freeze adds one thing: the X8 cannot be used until it is restarted, and the owner sees no cause.

## The fix

Two bytes. The instruction that cuts the place to 16 bits becomes a `nop`.

The reader's place in the frame is `r5`. The end of a payload packet's handling, and the top of the loop that every
packet returns to:

```
80d90fea  add   r5, sb                ; place += the length that was read (0xFFF2)
80d90fec  bl    0x80d91014            ; the packet's handler
80d90ff0  adds  r5, #0xe              ; place += 14
80d90ff2  b     0x80d90ed8

80d90ed8  uxth  r5, r5                ; place cut to 16 bits      <- becomes: nop
80d90eda  ldr   r0, [sp, #0x1c]       ; the frame's length less 14
80d90ee0  cmp   r0, r5
80d90ee2  blt.w 0x80d91002            ; past the end: leave the loop
80d90ee6  ldrb  r1, [r7, r5]          ; the next byte, looked at for 'D'
```

| | Stock | Fixed |
|---|---|---|
| Bytes at 0x80D90ED8 | `ad b2` (`uxth r5, r5`) | `00 bf` (`nop`) |
| Place after a packet at 84 with length 0xFFF2 | 84 + 0xFFF2 + 14 = 0x10054, cut to 0x0054: the same packet | 0x10054, past the end: the loop ends |

The place is used as an index only after the end check, so a value above 0xFFFF is never used to read memory. For a
frame without such a packet the place never reaches 0x10000, and the `uxth` did nothing.

## What the bat firmware does about the wider problem

The bat firmware adds an optional Remote code, which the owner sets on the X8 (SETTINGS, Phone tab, off by default) and a phone has to give before the X8 answers it. With it on, the X8 drops every
packet from a phone that has not given the code, including all of the above. With it off, the bat firmware behaves
like stock, with these differences:

| | Stock V2.03 | Bat firmware, Remote code off | Bat firmware, Remote code on |
|---|---|---|---|
| The freeze packet | freezes | no effect (B313) | no effect |
| Delete a file | any phone | refused (B314) | only with the code |
| Touch the screen, read pictures of it, read memory | not possible | refused, but for the CPU test's log (16 KB of timings) | only with the code |
| Record, stop, settings, upload commands | any phone | any phone | only with the code |

## Other TASCAM products

The UART fault in the second column is the other fault this project found, written up in [UART-freeze.md](UART-freeze.md).

TASCAM lists the AK-BT1 for the Portacapture X8, the Portacapture X6 and the DR-10L Pro. On 2026-12-09 we read the
current firmware update file of the other two, from TASCAM's download pages. Both files use the X8's byte scrambling
(`tools/x8fw.py`, `UNSCRAMBLE`) and both sums are right after unscrambling. Nothing was run, on hardware or in the
emulator: the code was compared with the X8's.

| | Packet reader fault | UART fault |
|---|---|---|
| Portacapture X6, V2.03 build 94 (2025-08-19) | present: the same reader, at image offset 0xD5EB78 | present: the same interrupt handler, at image offset 0xDD0060 |
| DR-10L Pro, V2.14 build 98 (2026-09-14) | present: the same reader, near image offset 0x1B4F8 | handler not found; not looked into further |

- **Packet reader.** In both files the loop is the X8's, instruction for instruction where it matters: the place is
  cut to 16 bits (`uxth r5, r5` at image offset 0xD5ECF8 in the X6 and 0x1B680 in the DR-10L Pro), a length that runs
  past the frame's end is replaced by 0xFFAA, and the place still goes forward by the length first read.
- **UART handler, X6.** 373 instructions in each, the same but for one `mov r0, r6` that sits one instruction earlier
  or later in two places.
- **UART handler, DR-10L Pro.** No part of the X8's handler is in the file. Its firmware is 1.6 MB against the X8's
  25 MB, so it is likely a different processor with a different serial driver. Whether that driver has a fault of
  the same kind is not known.

The 2-byte packet reader fix would apply to both at the offsets above. Neither was patched or tried.
