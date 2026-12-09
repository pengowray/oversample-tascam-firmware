# A freeze of the Portacapture X8 while the Bluetooth adapter is in use (stock firmware V2.03)

Written 2026-12-09. This is a reliability fault, not a security one: nobody has to send anything unusual for it to
happen. A second fault, which does need an unusual packet, is in
[SECURITY-packet-reader.md](SECURITY-packet-reader.md). The full notes, with every address and test, are in docs/HOMEBREW.md, "The UART transmit interrupt that
never stops".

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

With an AK-BT1 fitted and a phone exchanging data with the X8, the X8 can stop answering: no screen updates, no
buttons, no power switch. The cause is a race in the serial (UART) driver between the Bluetooth task and the
driver's own interrupt handler. After the race, one interrupt is requested again the moment its handler returns, so
the processor runs nothing but that handler.

| | |
|---|---|
| Affected | Portacapture X8 V2.03 (build 217). V2.01 has the same driver code. The Portacapture X6 V2.03 has the same handler (compared, not run). |
| Needs | An AK-BT1 fitted and a phone connected that sends and receives data |
| How often | 6 times in about 6.9 hours of recording, with a phone reading a picture of the screen every few seconds. Rarer with a lighter load. |
| Effect | The X8 has to be restarted. What happens to the take being recorded was not checked. |
| Fixed in | Bat firmware B310 and later, and the stock-only file build 1218. Not fixed by TASCAM. |

## The driver

The adapter is on LPUART4, driven by NXP's `fsl_lpuart` driver. Two interrupt enable bits in the UART's control
register (CTRL, at base + 0x18) matter:

| Bit | Name | The UART asks for an interrupt when |
|---|---|---|
| 23 | TIE | its transmit register has room |
| 22 | TCIE | the last byte has gone out |

A send works like this:

1. A task starts a send. The driver stores the bytes and their count in its handle and turns TIE on.
2. The interrupt handler (`FUN_80e021cc`) writes bytes into the UART while the count is not 0. When the count
   reaches 0 it turns TIE off and TCIE on.

## The race

The Bluetooth task changes other bits of CTRL while it reads from the adapter. It does so by loading CTRL, changing
the value and storing it back, with interrupts left on. One of five such places:

```
80e02048  ldr  r1, [r7, #0x18]        ; load CTRL
80e0204a  mov  r0, r7
80e0204c  bic  r1, r1, #0x200000      ; clear bit 21
80e02050  str  r1, [r7, #0x18]        ; store CTRL
```

If the send's last interrupt (step 2) comes between the `ldr` and the `str`, the task then stores the value it loaded
before the interrupt. That puts TIE back on and TCIE back off, with nothing left to send.

## Why the X8 then stops

The handler turns TIE off only inside its loop `while (count != 0 && room != 0)`. With a count of 0 it skips the
loop and returns with TIE still on. The transmit register is empty, so the UART asks for the interrupt again at
once. No task ever runs again.

The audio interrupt has a higher priority and goes on running. The adapter is a separate module, so a phone can
still connect to it, but gets no answers.

The window is a few instructions wide, so the fault needs many sends and many of these load-and-store pairs to come
up. A rough estimate for a phone reading pictures of the screen (200 packets sent and 50 pairs run each second,
20 ns for a pair) is once in 1.4 hours. The X8 measured about once in 1.15 hours under that load.

NXP's later versions of this driver turn interrupts off around these pairs.

## The fix

The handler's first instruction becomes a branch to a short routine placed in unused bytes at the end of the
firmware image. The routine runs before the handler each time, and undoes the fault's state if it finds it:

```
        ldr   r2, [r0, #0x18]         ; CTRL
        lsls  r3, r2, #8              ; is TIE on?
        bpl   done
        ldr   r3, [r1, #4]            ; bytes left to send
        cbnz  r3, done                ; some left: TIE is right
        bic   r2, r2, #0x800000       ; nothing left: TIE off
        ldrb  r3, [r1, #0x2c]         ; is a send still waiting to finish?
        cbz   r3, store
        orr   r2, r2, #0x400000       ; then TCIE on, so the handler finishes it
store:  str   r2, [r0, #0x18]
done:   push  {r4-r11, lr}            ; the instruction that was replaced
        b     handler + 4
```

This is 34 bytes, with no change to the handler itself. In every state but the faulty one the routine changes
nothing. The bat firmware's copy also counts each repair, so the count can be read from a phone.

## Evidence

| What | Result |
|---|---|
| Emulator, stock handler, the fault's state | still taken after 1,000 interrupts, the send never finishes |
| Emulator, fixed handler, the same state | 1 interrupt, the send finishes |
| Emulator, the ordinary states (sending, the last byte sent, a byte received, nothing to do) | the fixed handler does the same as stock |
| X8 without the fix (bat firmware builds B306 and B308) | froze twice with the phone page in use |
| X8 with the fix (B310), about 6.9 hours of recording under load | no freeze; the repair count went from 0 to 6 |

The repair count shows that the fault's state does occur on the unit, and that the X8 keeps running when the routine
undoes it. It does not prove that the two earlier freezes were this fault: there was no run without the fix under the
same load to compare. The rows that B308's crash screen drew fit it.

The emulator check is `tools/x8uartfix.py check <official file>`. The routine is `uart_fix_stub` in
`tools/x8patch.py`.
