# Remote messages in stock firmware 2.03 (Bluetooth and Qt)

Read from the firmware on 2026-12-03 with Ghidra (project copy `work/ghidra-bt`,
raw listings in `work/ghidra-bt-out/`). Nothing here has been run against an
AK-BT1 or the Portacapture Control app. Names marked "guess" come from the shape
of the code only. `settings` is the settings record (`FUN_80d9ff40()`), `state`
is the remote block at 0x8196D6EC (literal at 0x80D9112C).

Addresses are file offset + 0x80000000 in `work/v203-app.bin`.

## Summary

- The remote protocol is TASCAM's older "DR" protocol with five packet classes,
  chosen by byte 2. Class 0x30 ('0') carries settings and is the one
  `work/notes/phantom.md` and `launcher.md` describe. Classes 0x10, 0x20, 0x40
  and 0xF0 carry button presses, status, file commands and payloads.
- Class '0' has 146 message numbers in `FUN_80d96f68`.
- Over Bluetooth every packet is wrapped: 0x00, the packet COBS-encoded, 0x00.
  The same wrapping is expected from the phone.
- Every reply and notification goes through `FUN_80d968a4` (14-byte packets) or
  `FUN_80d9694c` (packets with a payload). Both always queue the packet for Qt
  and also send it over Bluetooth when `state + 0xB68` is not 0.
- Transport state, counter, meters, file name and status bytes are pushed by
  the X8 without being asked. The counter and meters go out at most once per
  5 ticks of the timer function at 0x80D96214.

## 1. Packet layout

All multi-byte numbers are big-endian (`FUN_80de6ec8` reads a u16,
`FUN_80de6f08` writes one, `FUN_80de6ef8` writes a u32, `FUN_80de6eb0` reads a
u32).

| Offset | Bytes | Class '0' (0x30) | Other classes |
|---|---|---|---|
| 0 | 2 | 'D' 'R' | same |
| 2 | 1 | 0x30 | class: 0x10, 0x20, 0x40, 0xF0 |
| 3 | 1 | kind | kind |
| 4 | 2 | message number, high byte first | offset 4 is a one-byte command, offset 5 is its first argument (class 0x10: offsets 4 and 5 are a u16 button number) |
| 6 | 2 | argument 1 | arguments |
| 8 | 2 | argument 2 | arguments |
| 10 | 2 | argument 3 | arguments, or a checksum in payload packets |
| 12 | 2 | argument 4 | arguments, or the payload length in payload packets |

Kinds:

| Kind byte | Meaning | Evidence |
|---|---|---|
| 0x41 'A' | set, or do | every `== 'A'` test in `FUN_80d96f68` and `FUN_80d91138` |
| 0x42 'B' | get | the same |
| 0x20 ' ' | reply or notification from the X8 | every sender writes 0x20 at offset 3 |
| 0x22 | keep-alive question from the X8: "DR" 20 22 80 | `FUN_80d91138`, internal event 0x0A |
| 0xA2 | error reply: not allowed in the current state | `FUN_80d941d0(pkt, 0xA2)` |
| 0xA5 | error reply: unknown message, kind or argument | `FUN_80d941d0(pkt, 0xA5)`, the fall-through at the end of `FUN_80d96f68` (0x80D9ACE6) |
| 0xA9, 0xAA | error reply for a payload packet: payload ring full, or payload longer than the buffer | `FUN_80d91138`, class 0xF0, after the parser wrote 0xFFA9 or 0xFFAA at offset 12 |

An error reply is the request echoed with only the kind byte replaced
(`FUN_80d941d0` at 0x80D941D0). For classes 0x40 and 0xF0 offsets 10 to 13 are
cleared in the echo.

Arguments used by class '0' handlers: argument 1 at offset 6 in nearly all;
arguments 2, 3 and 4 only where the table in section 4 says so. Unused bytes are
ignored on input and written as 0 on output. 0x700 and 0xB00 read single bytes
from offsets 6 to 12 (see the table).

### Parser `FUN_80d90d58(buffer, length, source)`

Callers: `FUN_80d6b5c0` (Qt bridge, source 0) and `FUN_80de07f8` (Bluetooth
task, source 1). `xrefs 0x80d90d58` shows no other reference.

- A buffer that starts "CC": the next 24 characters are hex digits and become
  bytes 2 to 13; bytes 0 and 1 become "DR". Then it is parsed as below.
- A buffer that starts "AT": posted whole to task 1 as internal event 5 with a
  pointer to the text. Not parsed as packets.
- Raw-receive mode (`state + 0x8AF` is 1 or 3, set by class 0xF0 commands 0x50
  and 0x51): the whole buffer is copied to 0x822F3AD8 + 0x200000 (mode 1) or
  0x822F3AD8 (mode 3) and counted down from the length given in the command.
  When the count reaches 0 the parser itself posts "DR" F0 'A' 0x53 (mode 1) or
  0x54 (mode 3) and sets mode 2 or 4.
- Otherwise it scans for 'D' 'R'. Any other byte is skipped.
  - Byte 2 = 0x30: the 14 bytes are held in a local copy and sent to
    `FUN_80d91014` only when the next '0' packet differs from it or the buffer
    ends. So identical '0' packets next to each other in one buffer are
    handled once, and a '0' packet can be dispatched after a later packet of
    another class from the same buffer.
  - Byte 2 = 0xF0 and byte 4 is not 0x50 or 0x51: offsets 12 and 13 are a
    payload length. The payload follows the 14 bytes and is copied into the
    0x800-byte ring at `state + 0xF5C` (write pointer `state + 0xB5C`). If the
    payload runs past the buffer the length field is overwritten with 0xFFAA;
    if the ring has no room, with 0xFFA9. The 14 bytes then go to
    `FUN_80d91014`, and the scan continues after the payload.
  - Byte 2 = 0xF0 and byte 4 is 0x50 ('P') or 0x51 ('Q'): no payload is read.
    Offsets 8 to 11 hold a u32 byte count for the raw-receive mode above, so
    offsets 12 and 13 are not a length here.
  - Any other byte 2: the 14 bytes go to `FUN_80d91014`.

### Dispatch `FUN_80d91014(packet, flag, source)`

- Source Bluetooth, and class '0' kind 'A' or class 0x40: the first such packet
  of a buffer also posts `FUN_80d6c4b4(0xF, 0x1501)` (meaning not traced; guess:
  it counts as user activity).
- A special case when `state + 0xB40` is not 0 and the transport state byte
  `state + 0x898` is 0x11: class 0x10 kind 'A' with buttons 0x0E to 0x11 or
  0x14 is turned into `FUN_80d9365c(0x6A)` (transport state "stop") and a
  button event, and nothing else is posted.
- Everything else: `FUN_80d6c3a0(source == 0 ? 1 : 0, packet + 2)` posts bytes
  2 to 13 to task 1 as a type 2 message. Task 1 (`FUN_80d6c9f0`) calls
  `FUN_80d91138`, which switches on the class byte.
- `FUN_80d91138` passes class '0' to `FUN_80d96f68(msg, from_bluetooth)`. The
  second argument is used in one place only (0xB00 set).
- At the end, for a packet that came from Qt, `FUN_80d91138` releases the
  bridge (`FUN_80d6b358` for classes 0x40 and 0xF0, `FUN_80d6b34c` otherwise).

### While the worker task is busy

`FUN_80dc9356()` is true while worker task 4 runs a job
(`work/notes/recording.md`). During that time:

- Class '0' (`FUN_80d96f68`, first lines): only 0xD04 set and 0xF73 set are
  remembered (`FUN_80d96716`, replayed by `FUN_80d96850`), and only 0x20C get
  and 0xE33 get (`FUN_80d966ec`). Every other class '0' packet is dropped with
  no reply.
- Class 0x20 gets 0x00, 0x11, 0x20, 0x30, 0x31, 0x32 and class 0xF0 commands
  0x32 and 0x37 are remembered as bits in `state + 0xBF8` and answered later by
  `FUN_80d96768` (called from task 1, case 0x20).
- Class 0x40: only 0x11 and 0x31 do anything (set `state + 0xAE4`).

## 2. Bluetooth transport

### Framing (contradicts link.md)

- Outgoing: `FUN_80de1bb4(packet, length, payload, payload_length, retry)`
  (0x80DE1BB4, reached through `FUN_80de1cd4` and `FUN_80de1ce6`) copies packet
  and payload to driver + 0x8A0, calls `FUN_80e026c4`, and writes the result to
  the UART with `FUN_80e0163c(driver, bytes, count)`.
- `FUN_80e026c4` (0x80E026C4) writes 0x00, then the COBS encoding of the bytes
  (`FUN_80e29f08`: code byte, run of non-zero bytes, 0xFF for a full run of
  254), then 0x00.
- Incoming: in data mode the Bluetooth task passes each chunk it read from the
  UART to `FUN_80e026e4` (0x80E026E4). That function waits for 0x00, collects
  non-zero bytes (at most 0x5E6), and at the next 0x00 decodes them with
  `FUN_80e29f4e` into driver + 0x44. The decoded bytes and their count then go
  to `FUN_80d90d58(buffer, count, 1)` (call at 0x80DE1534).
- `FUN_80de1bb4` sends only when the driver state `driver + 0x63E` is 0x12D
  (data mode with a peer; set from 0x12C when `FUN_80de1a38` returns 2),
  `driver + 0x648` is not 0 (not identified), and the task's state is not
  0x10. Before each write it reads a pin; if the pin says "not ready" it does
  not write. Ten refusals in a row set `driver + 0x860`.
- With `retry` not 0 a failed write is tried up to 3 times, 20 ms apart.
  `FUN_80d968a4` and `FUN_80d9694c` always pass 1.
- `FUN_80de1cf6` (the "BLE Tx:%s" function) is for AT text only. It is not on
  the packet path.

### Length on the wire

- `FUN_80d968a4(packet, 0x12, 1)` (0x80D968A4): for Qt it copies 14 bytes
  (bridge message type 6). For Bluetooth it passes the length it was given,
  0x12, unchanged (`mov r1,r5` at 0x80D96936). So a plain packet leaves as
  **18 bytes** before COBS: the 14 bytes and 4 more. Senders clear 18 bytes
  first (`FUN_80de23fc(buf, 0x12)`), so the 4 extra bytes are 0. In the error
  echo (`FUN_80d941d0`) they are whatever followed the request in task 1's
  message.
- `FUN_80d968a4` with another length (0x2A for device information, 0x12 +
  text length for texts): the whole buffer goes to both Qt (type 7) and
  Bluetooth.
- `FUN_80d9694c(header, 0x12, payload, n, 1)` (0x80D9694C): 14 header bytes,
  then the payload, to both.

### Which transport gets a notification

- No message is routed by type. `FUN_80d968a4` and `FUN_80d9694c` queue every
  packet for Qt (`FUN_80d68aea`) and then test `state + 0xB68`: not 0 means
  also send over Bluetooth.
- `state + 0xB68` is set to 1 by internal events 0x0F and 0x20 and cleared by
  0x1F (`FUN_80d91138`, class 0 cases). Event 0x0F is posted by `FUN_80dcf490`,
  which the Bluetooth task calls when the link enters data mode. The posters of
  0x1F and 0x20 were not traced.
- Events 0x0F and 0x20 also turn the meter feed on (`state + 0xB2C` = 1) and,
  outside system mode 8, post internal event (0x13, 0x10, 8).
- A reply to a Qt request therefore also goes to the phone, and a reply to a
  phone request also goes to Qt.
- No USB path was found in these functions.

### Bluetooth packets while `FUN_80daca02()` is 1

`FUN_80daca02` returns the byte at 0x81968664 (poll state + 0; HOLD is + 4).
When it is 1 the Bluetooth task does not call the parser. It only looks for
"DR" 10 'A' 00 and posts a wake event whose code depends on the button (8, 9
or 0x0B give 0x88, 0x89, 0x8B; anything else 0x80). What the byte means is not
settled.

## 3. How notifications are produced

- A reply to a get is built in the handler and sent with `FUN_80d968a4`.
- A set posts a 20-byte message to the system task with `FUN_80dd01ee`
  (`FUN_80dbe2bc(number, value)`, `FUN_80dbe2d8`, `FUN_80dbe2f8` are wrappers).
  The system task applies it and calls that setting's own sender, one small
  function per message in 0x80D9C86C to 0x80D9FCA8 (for example `FUN_80d9e8ba`
  for 0xFF0, `FUN_80d9da2a` for 0xD04). Most sets therefore produce a ' '
  packet with the new value, to Qt and Bluetooth alike.
- Status changes call a notifier that stores the new value in `state` and posts
  internal event 0x13 with (class, command, argument): `FUN_80d93610(0x13,
  class, command, argument)` or the small functions listed in section 6. Task 1
  then sends the packet from `FUN_80d91138`, class 0 case 0x13.
- The timer function at 0x80D96214 (pointer in the table at 0x8131E59C, next
  to the value 10; period not confirmed) counts `state + 0xB3C` down from 5.
  At 0 it posts event 0x13 for each of these whose dirty flag is set and whose
  "already posted" flag is clear:

| Dirty flag | Posted flag | Sends |
|---|---|---|
| + 0xB10 | + 0xB14 | class 0x20 command 0x11, counter |
| + 0xB18 | + 0xB1C | class 0x20 command 0x15 |
| + 0xB20 | + 0xB24 | class 0x20 command 0x14 |
| + 0xB28 | + 0xB30 | class 0xF0 command 0x30, meters |
| + 0xB34 | + 0xB38 | class 0x20 command 0x32 |

- `state + 0xB3C` is set to 5 by internal event 6 and to 0 by event 7 (posted
  by `FUN_80dcf44e` from task 1; what triggers them was not traced). With 0 the
  timer sends none of the five.
- The same timer function sends, every 20 ticks, one pending status byte from a
  round-robin table (`state + 0x820`, + 0xB6C, + 0xB74, + 0xB7C).
- Bulk sends: `FUN_80d943b4` (internal event 0x1E) sends device information,
  transport state, counter, remaining time, file name and all status bytes.
  `FUN_80d9ad00(1)` (internal event 0x15) sends every setting as class '0'
  notifications (123 sender calls). Who posts 0x15 and 0x1E was not traced; a
  phone would need them, or its own gets, after connecting.

## 4. Class '0' (0x30): settings, `FUN_80d96f68` (0x80D96F68)

146 message numbers. "A" set, "B" get. The reply to a get is "DR0 " + number +
value at offset 6 unless noted. "post" means the set is forwarded to the system
task as described above. Unknown numbers get the 0xA5 echo.

Conditions on sets, by letter:

- S: recorder state `FUN_80d6c6b2()` (0x8196A3E5) must be 0, stopped.
- I: `FUN_80ddaf40()` must be 1 (the byte at 0x81CBE77C is 0; guess: audio
  engine idle).
- P: `FUN_80d6c704()` (0x8196A3E8) must be 0. Otherwise the reply is the 0xA2
  echo plus caution 0x1F. Guess: nothing is playing.
- D: settings + 0x215 must not be 0.

When S, I or D fails the reply is the 0xA2 echo plus caution 0x1E, or only the
0xA2 echo where the table says "0xA2". A caution is `FUN_80d95d34(code)`, which
sends class 0xF0 command 0x33 with the text "CAUTION n" or the pop-up's text.

| Number | Kinds | Settings offset or function | Arguments, conditions | Name |
|---|---|---|---|---|
| 0x0000 | A B | get: 1 when settings + 0x215 is 0 (`FUN_80d9c9b8`) | set: S (0xA2), post | not settled; + 0x215 is the DUAL REC byte in HOMEBREW |
| 0x0100 | none | ignored, no reply | | sender `FUN_80d9ca10` reports settings + 0x188, file format |
| 0x0101 | A B | + 0x189 | set: P, D, S, I, then `FUN_80d96cfc(value)` | sample rate index (HOMEBREW) |
| 0x0102 | A B | + 0x18B | set: P, D, S, I, post | |
| 0x0103 | A B | + 0x18E | set: S (0xA2), post; may then post 0x201 = 0 and pop-up 0x14 | self-timer (recording.md) |
| 0x0104 | A B | + 0x215 and + 0x1D6 (`FUN_80d9cb3a`) | set: P, D, S, I, then `FUN_80d96dd8(value)` | DUAL REC |
| 0x0105 | A B | + 0x1D4 (`FUN_80d9cbb0`) | set: P, D, S, I, post | |
| 0x0106 | A B | + 0x218 | set: S (0xA2), post | MS DECODE |
| 0x0108 | A B | + 0x269 | set: D and state 0, 9, 10 or 11 (0xA2), post | stereo master (HOMEBREW: + 0x269 = 1 selects stereo) |
| 0x0200 | A B | + 0x18A through a table (`FUN_80d9cce8`) | set: P, D, S, I, post | |
| 0x0201 | A B | + 0x1BC | set: P, S, I, post; may then post 0x103 = 0 and pop-up 0x13 | |
| 0x0202 | A B | + 0x1C7 | set: P, S, I, post | |
| 0x0203 | A B | + 0x1C4 | set: P, S, I, post | guess: auto record on or off (`FUN_80dd321c` tests + 0x1C4 == 1) |
| 0x0205 | A B | + 0x240 | set: settings + 0x215 is 0 and S (0xA2), post | |
| 0x0208 | A B | + 0x244 | set: P, S, I, post | |
| 0x0209 | A B | + 0x246 | set: S (0xA2), post | |
| 0x020B | A | no reply to B | set: P, S, I, post; may post 0x103 = 0 and pop-up 0x13 | |
| 0x020C | A B | + 0x1BD | set: P, S, I, post | |
| 0x020D, 0x020E, 0x020F | A B | + 0x1BE, + 0x1BF, + 0x1C0 through a table (`FUN_80d9cfd8`, `FUN_80d9d056`, `FUN_80d9d0d4`) | set: P, S, I, post | |
| 0x0303 | A B | flag `FUN_80d964ec` / `FUN_80d964f4` | set: 0 or 1; both kinds reply with the value | |
| 0x0304 | A B | `FUN_80d94078` / `FUN_80d94080` | | |
| 0x0305 | A B | flag `FUN_80d964fc` / `FUN_80d96506` | set: 0 or 1; both kinds reply | |
| 0x03FF | any | none | echoed back with the kind byte 0x20 | echo test |
| 0x0400 | A B | + 0x19A (u16) | set: post | |
| 0x0500 | A B | `FUN_80ddb322` (0 or 1) | set: toggles with `FUN_80ddb32c` when the value differs, replies | metronome running (guess) |
| 0x0501 | A B | + 0x1A8, or + 0xAEC in apps 9 to 11 (`FUN_80d9f45a`) | set: post | metronome beats |
| 0x0502 | A B | + 0x1A4 or + 0xAE8 (`FUN_80d9f3f6`) | set: post | metronome tempo |
| 0x0503 | A B | + 0x1AC or + 0xAF0 | set: post | metronome sound |
| 0x0504 | A B | + 0x1AA or + 0xAEE | set: post | metronome level |
| 0x0505 | A B | + 0x1AE or + 0xAF2 | set: post | metronome signature |
| 0x0506 | A B | bit 0 of + 0x1AD or + 0xAF1 | set: post | metronome bar display |
| 0x0507 | A B | bit 1 of the same byte | set: post | metronome accent |
| 0x0508 | A B | bits 2 and 3 of the same byte | set: post | metronome click mode |
| 0x0509 | A | `FUN_80ddb44a()`; when above 0 posts 0x502 with it | | tap tempo (guess) |
| 0x0600, 0x0601, 0x0602, 0x0603 | A B | + 0x11, + 0x1E0, + 0x266, + 0x1E2 | set: post | |
| 0x0700 | A B | clock, worker jobs 0x4B (read) and 0x4C (write) | get reply (`FUN_80d9d152`): year at offset 6 as a full year, then five bytes at 8 to 12. Set: the same layout; P, S, I | date and time; the five bytes are month, day, hour, minute, second by position (guess) |
| 0x0800 | A B | + 0x1C8 | set: P, S, I, post | |
| 0x0802 | A B | low 16 bits of the u32 at + 0x14 | set: P, S, I, post | |
| 0x0803 | A B | + 0x1C | set: post | |
| 0x0A00 | A B | per track (`FUN_80d9d2fa`) | argument 1 = track 0 to 7, optionally + 0x40; get replies track, value. Set: track, value; state 0, 9, 10 or 11, and I | |
| 0x0A01 | A B | track block + 2 (u16), block = settings + 0x30 + track x 0x20 | as 0xA00; set has no condition | |
| 0x0A02 | A B | track block + 5 | set: track, value, argument 3; P; I or not stopped | |
| 0x0A03 | A B | track block + 6 | set: track, value 0 to 2; same conditions | |
| 0x0A04 | A B | track block + 0, the track's input pair | set: S (0xA2), post | track source |
| 0x0A80 | B | `FUN_80d9d5dc(0)` | reply is class 0xF0 command 0x31 with a 0x90-byte payload | all track input settings |
| 0x0B00 | A B | get (`FUN_80d9d1cc`): two packets, 0xB00 and 0xB01, from settings + 0x170 to + 0x184 | set: six bytes at offsets 6 to 11; P; needs I, or not stopped, or settings + 0x265 = 1 | input levels (guess; HOMEBREW has LEVEL at + 0x174 to + 0x186) |
| 0x0C02 | A B | mixer entry + 1 | argument 1 = track 0 to 5, argument 2 = value | pan |
| 0x0C03 | A B | mixer entry + 0 | same | track level |
| 0x0C04 | A B | mixer entry + 3 | same | out of the mix |
| 0x0C05 | A B | + 0x219 | | MS decode width |
| 0x0C06 | A B | + 0x21A | | stored only (HOMEBREW) |
| 0x0C08 | A B | + 0x23C (`FUN_80d9f0a8`) | | master level |
| 0x0D00, 0x0D01 | A B | + 0x1DE, + 0x1DF | set: post | |
| 0x0D02 | A B | low 16 bits of the u32 at + 0x24C | set: post | |
| 0x0D03 | A B | + 0x213 | set: post | |
| 0x0D04 | A B | + 0x214 | set: `FUN_80dbe2f8(0xD04, app, 1, 0, 0)` | open app (launcher.md) |
| 0x0E00 | A | worker job 0x24 with the value | value 1 or 2; P, S, I | |
| 0x0E01 | none | ignored | | |
| 0x0E02 | A B | text at settings + 0x1CA (`FUN_80d9dde4`) | set: up to 6 characters from offsets 6 to 11; P, S, I | guess: the file name word |
| 0x0E03 | A | worker job 0x25 | P, S, I | |
| 0x0E10 | any kind | value 0: only when `FUN_80d6c704()` is 1, calls `FUN_80dac600`. Other value: only when it is 0, calls `FUN_80daae94`, `FUN_80dac58c`, replies 0xE10 | S and I, else caution 0x1E | guess: playback stop and start |
| 0x0E11 | A B | get: byte at 0x8196876C. Set: 0 calls `FUN_80de8d6a` (needs `FUN_80d6c704()` = 2), 1 or 2 calls `FUN_80de8d42(1)` (needs 0) | S, I | |
| 0x0E20 | A B | + 0x24 through a table (`FUN_80d9db82`) | set: P, S, I, post | a backlight timer setting (backlight.md) |
| 0x0E22 | A B | + 0x21 | set: P; I or not stopped | BRIGHTNESS |
| 0x0E23 | A B | + 0x1D8 | set: P, S, I, post | |
| 0x0E25 | A | worker job 0x4A with the value | P, S, I; card present, else caution 5; settings + 0x1C = 1 | |
| 0x0E26 | A | worker job 0x16 with the app number | P, S, I | |
| 0x0E30 | A | worker job 0x1B | P, S, I; refused with caution 8 when the current file's protect bit is set | guess: delete the current file |
| 0x0E31, 0x0E32 | A B | + 0x1B2, + 0x1B3 | set: P, S (no I); posts value + 1 | |
| 0x0E33 | B | no reply (remembered while busy) | | |
| 0x0E34, 0x0EF0 | | ignored | | |
| 0x0EF2 | A | `FUN_80d70f20(value)`, then button events 0x29 | | |
| 0x0EF3 | A | `FUN_80d6b584(9, 0x11, value)` | | |
| 0x0F00 | A B | + 0x196 | set: post | guess: MANUAL's recording guide |
| 0x0F01 | A B | get `FUN_80d9dfa2(index)`: + 0x197, + 0x1FE, + 0x1FF. Set `FUN_80d96d8e(value)` | | |
| 0x0F02 | A B | get `FUN_80d9e062` (from + 0x194) | set: post | |
| 0x0F03 | A B | get `FUN_80d9de8a`: three packets (0xF03 0, 0xF03 1, 0xF01). Set `FUN_80d96cbe(value)` | | |
| 0x0F10 | A B | + 0x1DD | set: P; I or not stopped | phantom voltage |
| 0x0F11 | A B | + 0x1BB | set: post | SPEAKER |
| 0x0F12, 0x0F13 | A B | + 0x263, + 0x264 | set: post | MIC TRIM L and R |
| 0x0F20 | A B | + 0x1D9 | set: post | power source setting |
| 0x0F30, 0x0F31 | A B | + 0x252, + 0x253 | set: post | |
| 0x0F40 | A B | + 0x262 | set: no action when equal; else posts 0xF40 and worker job 0x51 with the old value | Bluetooth mode (link.md) |
| 0x0F41 | A B | + 0x267 | set: value 0 first calls `FUN_80de965c`; post | timecode driver (guess) |
| 0x0F42 | A B | + 0x268 | set: calls `FUN_80de97f0`; post | timecode driver (guess) |
| 0x0F43, 0x0F44 | A B | + 0x1C5, + 0x1C6 through tables (`FUN_80d9e42c`, `FUN_80d9e4c4`) | set: post | guess: auto record levels (`FUN_80dd321c` compares a meter with + 0x1C5) |
| 0x0F45 | none | ignored | | |
| 0x0F46 | B | `FUN_80de9996`, reply is a u32 at offsets 6 to 9 | | |
| 0x0F47 | B | `FUN_80de998e` | | |
| 0x0F48 | A | `FUN_80de9946(0 or 1)` | | |
| 0x0F60 | A B | + 0x26 through a table | set: post | backlight time |
| 0x0F61 | A B | + 0x20 | set: post | CONTRAST |
| 0x0F62 | A B | + 0x250 | set: post | |
| 0x0F63 | A B | + 0x26A | set: two arguments, `FUN_80dbe2d8(0xF63, a1, a2)` | |
| 0x0F70 | A B | get: (settings + 0x2C + 100) scaled by a constant | set: post | |
| 0x0F71 | A B | get: settings + 0x2A + 6 | set: post | |
| 0x0F72 | A B | get: settings + 0x2B + 0x32 | set: post | |
| 0x0F73 | A, others get the 0xA5 echo except B | set: screen number inside the app (`thunk_FUN_00015dec`), with several worker jobs; replies 0xF73 with the value. B: replies 0xF73 with the argument it was sent | | screen inside the app (HOMEBREW: value 3 is BROWSE) |
| 0x0F74 | A | 0 calls `FUN_80dae86e`, `FUN_80dae8bc`, `FUN_80dae83e`; 1 posts button 0x7B | in apps 9 to 11 only on screens 4 and 5 | |
| 0x0F75 | A B | none | both kinds reply 0xF75 with the argument | echo |
| 0x0F76 | A B | `FUN_80dad8ee` / `FUN_80dad8e4` | | |
| 0x0F77 | A B | byte at 0x8196876E | | |
| 0x0F80, 0x0F81, 0x0F82 | A B | + 0x274, + 0x275, + 0x276 with an index (`FUN_80d9f104` and next) | argument 1 = index, argument 2 = value | |
| 0x0F90 | A B | + 0x198 | set: post | |
| 0x0F91 | A B | + 0x19E (u16) | set: post | |
| 0x0F92 | A B | + 0x199 | set: post | |
| 0x0F93 | A B | `FUN_80dec4fa(0 or 1)` | both kinds call it and reply | |
| 0x0F94 | A B | + 0x1A0 | set: post | tuner (audio.md) |
| 0x0FE0 | A B | get echoes three arguments when they are below 3, 7, 3 | set: post with the first two | |
| 0x0FE1 | A B | get echoes three arguments when below 3, 12, 4 | set: post | launcher.md: (slot, 1) |
| 0x0FF0 | A B | + 0x254 + input | argument 1 = input 0 to 3, argument 2 = value; phantom.md has the rest | phantom power |
| 0x0FF1 | A B | + 0x258 + input, input 0 to 3 | set: post | mic or line, inputs 3 to 6 |
| 0x0FF2 | A B | + 0x25C + input, input 0 to 5 | set: post | input gain LOW or HIGH |
| 0x0FF3 | A B | track block + 4 | argument 1 = track, argument 2 = value | auto level |
| 0x0FF4, 0x0FF5 | A B | track block + 0xC, + 0xD | same | |
| 0x0FF6 | A B | track block + 6; the get reply carries the number 0xFF5 (`FUN_80d9eb6c`) | same | |
| 0x0FF7 | A B | track block + 0xE | same | |
| 0x0FF8 | A B | + 0x1E4 | set: post | MUSIC scene |
| 0x0FF9 | A B | + 0x1E5 | set: post | FIELD preset |
| 0x0FFA | A B | byte at ITCM 0x2A2D5 | set: post | |
| 0x0FFB | A B | settings + 0x40 + track x 0x20 + band x 4 + part | arguments: track 0 to 5, band 0 to 4, part 0 to 2, value | track EQ |
| 0x0FFC | A B | + 0x265 | set: post | overdub |
| 0x0FFD | A B | + 0x216 | set: post | |
| 0x0FFE | A B | + 0x23E, and the byte at ITCM 0x2A2D7 at offset 8 of the reply | set: two arguments | SOLO |
| 0x0FFF | A B | + 0xAE6 | set: I, S, worker idle, card present (caution 5), and conditions on job state 0x0D and 0x0E | |
| 0x2000 | A B | `FUN_80dc6c60` | set: post | |
| 0x2001 | A B | + 0xAE7 | set: post | |
| 0x2002 | A | post | | |
| 0x2003 | A B | + 0x242 scaled | set: post | |
| 0x2004 | A B | get `FUN_80d9fa1a` | set: two arguments | |
| 0x2005 | A B | settings + 0xAF4 + track x 0x10 + band x 4 + part | as 0xFFB | track EQ in apps 9 to 11 |
| 0x2006 | A | post | | |

The system task's side of each "post" (what the setting does) was not read
here; see `FUN_80dbe324` in the other notes.

## 5. The other classes, `FUN_80d91138` (0x80D91138)

### Class 0x10: buttons

- Only kind 'A'. Offsets 4 and 5 are a u16 button number.
- The handler builds a button event and passes it to the button translator
  (decompiled as `FUN_80d7008c`, switch at 0x80D700CC), which turns the remote
  number into the X8's own button code. Read from the switch: 8 gives 0x06
  (HOME) and 9 gives 0x05 (PLAY) on an app's main screen (0xB6 and 0xB5 on its
  other screens), 0x0B gives 0x07 (REC) except in recorder states 9 and 10 in
  app 2, 0x18 gives 0x2B (MARK),
  0x0C to 0x13 give 0x50, 0x52, 0x4E, 0x4F, 0x5C, 0x5D, 0x51, 0x53, 0x1A to
  0x23 give 0x71, 0x72, 0x73, 0x6A to 0x70, 0x30 to 0x34 give 0xA6, 0xA5,
  0x76, 0x77, 0xAF. Code names are from HOMEBREW; the rest are not named.
- So record, stop and play are driven as button presses, not as class '0'
  messages.
- Button 0x14 is different: a u32 follows at offsets 6 to 9
  (`FUN_80de6eb0`, `FUN_80d961a8`).
- While the worker is busy a press is dropped unless the job is 7 to 10 and
  the button is 8, 0x12 or 0x13, or the job is 0x58 and ends within 1 s.

### Class 0x20: status (get with kind 'B'; the X8 sends the same packets unasked)

Offset 4 is the command. Replies are "DR" 20 20, the command, then data from
offset 5.

| Command | Data | Source | Meaning |
|---|---|---|---|
| 0x00 | 1 byte | `state + 0x898`, `FUN_80d937de` | transport state, see section 6 |
| 0x11 | 9 bytes | `state + 0xC04`, `FUN_80d958cc` | counter, see section 6 |
| 0x13 | 9 bytes | `state + 0xC14`, `FUN_80d95a80`; set by `FUN_80d95a04` | byte, then two u32 limited to `state + 0x8C8`; 0xFFFFFFFF allowed. Guess: repeat or mark points |
| 0x14 | byte, u32, u32 | `FUN_80d9596a`: `state + 0x8AC`, + 0xC10, + 0xC05 | set by `FUN_80d9584e` from `FUN_80de97f0` (timecode code). Guess: timecode state |
| 0x15 | u16, u16, 4 bytes | `FUN_80d95910`: `state + 0x88C`, + 0x88E, + 0xC09 | used when bit 0 of the metronome flags byte is set; guess: bar and beat |
| 0x16 | 9 bytes | `state + 0xC20`, `FUN_80d95b42`; set by `FUN_80d95ac4` | same shape as 0x13 |
| 0x20 | sub-command at offset 5, then 1 or 2 bytes | sub-commands 0 to 6, 8, 0x0C, 0x0D, 0x0E, 0x10 to 0x19; bytes at `state + 0x899` to + 0x8AB, 0x81E9AE88, 0x819A347D, 0x81E9AE8A | status bytes. Sub-command 5 (two bytes, `FUN_80d939a0`) is set by `FUN_80dab25c`, the function that draws the battery icon, so it is the power source and battery level (guess). The others are not named |
| 0x21, 0x22 | 8 bytes each | 0x81E9AE78, 0x81E9AE80 | not named |
| 0x24 | 1 byte | toggles `state + 0x8CC` on each get and calls `FUN_80daad86` | not named |
| 0x25 | 1 byte | `state + 0x8AD` | set to 1 after class 0x40 command 0x10 when HOLD is on (`FUN_80daca30`) |
| 0x26 | u32 | 0x81E9AE94, set by `FUN_80d94154` | not named |
| 0x30 | u16, u16 | `FUN_80d93ea2`, from `FUN_80de72ec(0x43, ...)` when a card is present | card size in whole units and thousandths (guess: GB) |
| 0x31 | u32 | `FUN_80d93f62`: `FUN_80dae4ec(0)`, less the recorded seconds in states 0x81 and 0x82 | remaining recording time in seconds |
| 0x32 | 1 byte | `state + 0x8B5` | not named |
| 0x40 | 2 bytes | byte at 0x819A347F, low byte of settings + 0x24C | not named |
| 0x41 | four u16 | 0x81E9AEA0, set by `FUN_80d942ac` | not named |
| 0x42 | u16, u16, byte | 0x81E9AEA8 | not named |
| 0x80 | | ignored on input | answer to the X8's keep-alive |

Sent by the X8 only: 0x23 (two bytes, `FUN_80d93e44`), 0x33 (no data, after
transport states 0x13 and 0x83).

### Class 0x40: files (kind 'A'; other kinds get the 0xA5 echo)

Refused with the 0xA2 echo and caution 0x1E unless `FUN_80ddaf30()` is not 0
and the recorder is stopped. Offset 4 is the command, offsets 6 and 7 a u16
argument. A negative argument gets the 0xA5 echo.

| Command | What the code does | Guess at the meaning |
|---|---|---|
| 0x10 | worker job 0x38, then the 0x15 reply; pop-up 9 when no card | |
| 0x11, 0x31 | set `state + 0xAE4` = 1 | |
| 0x14 | replies "DR" 40 20 14 with a UTF-16 payload: "SOUND" or "MTR" (settings + 0x215 = 0), then "\" and up to two folder names; checksum at offset 10, length at 12 | current folder path |
| 0x15 | `FUN_80d95390`: replies "DR" 40 20 15 with a u16 at offset 6, 0xFFFF when there is none | current file's index |
| 0x20 | worker job 0x3A with the argument; replies "DR" 40 20 12 | |
| 0x21 | worker job 0x3B with the argument; replies 0x21 with the argument, then 0x15 | |
| 0x22 | worker job 0x3C | |
| 0x24 | nothing | |
| 0x25 | worker job 0x3D; argument below 8 | |
| 0x26 | worker job 0x3E on file-list entry [argument]; needs D | |
| 0x30 | worker job 0x49 on entry [argument]; needs D; pop-up 10 when `FUN_80da959a()` is not 0 | |
| 0x40 | worker job 0x43 (offset 8 is 0) or 0x44 on entry [argument]; refused when the entry's protect bit is set; needs D | |
| 0x41 | worker job 0x39 with the argument | |
| 0x50 | worker job 0x47 | |
| 0x51 | worker job 0x20 with the argument | |
| 0x52 | worker job 0x1F; argument must be negative; needs settings + 0x1C = 1 | |
| 0x60 | worker job 0x46 | |

Sent by the X8 only: "DR" 40 20 50 with a payload (`FUN_80d96600`, called from
`FUN_80dce1c0`).

### Class 0xF0: payload packets (kind 'A' unless noted)

Offset 4 is the command, offsets 12 and 13 the payload length. In payload
packets from the X8 offsets 10 and 11 are the ones' complement of the 16-bit
sum of the payload bytes where the sender computes one.

| Command | Direction | What the code does |
|---|---|---|
| 0x00 | in | offset 5 selects: 0 current file information (`FUN_80d949a4`), 1 card information (16-byte payload, `FUN_80d94564`), 2 device information (24-byte payload: 8 bytes from `FUN_80d9ff46`, four u16 from `FUN_80de7ec4`), 4 a list of six entries with names |
| 0x21 | in | stores offset 5 in `state + 0xB40`, replies "DR" F0 20 21 |
| 0x30 | out | meters, see section 6 |
| 0x31 | out | 0x90 bytes of track input settings (`FUN_80d9d5dc`) |
| 0x32 | in and out | file name: payload is `state + 0x8D0`, UTF-16, `FUN_80d95bf6`; pushed by `FUN_80d95b86` when it changes |
| 0x33 | out | caution text: "CAUTION n" or "HOLD ON" in ASCII when `state + 0x8BC` is below 5, else the pop-up's text in UTF-16 (`FUN_80d95d60`) |
| 0x34 | in and out | error text, or empty when there is none (`FUN_80d95f4e`; pushed by `FUN_80dbdb62`) |
| 0x35 | in | payload of 20 or 30 bytes: three 10-byte texts stored at `state + 0xBD4`, + 0xBE0, + 0xBEC |
| 0x36 | in | rename: argument = file-list entry, payload = new name (12 to 18 bytes); worker job 0x42 |
| 0x37 | in and out | payload `state + 0xC2C`, length `state + 0x8BA` (`FUN_80d95cba`; pushed by `FUN_80d95c54`). Not named |
| 0x38 | in | payload = list of u16 entry numbers; worker job 0x44 on each unprotected one |
| 0x39 | in and out | confirm text (`FUN_80d960ba`; pushed by `FUN_80d9601c`, `FUN_80d96084`) |
| 0x3A | in, A and B | text at settings + 0x1CA: B replies it as a payload (`FUN_80d9654c`), A stores up to 9 characters (stopped, engine idle) |
| 0x3B | in | worker job 0x1E |
| 0x3C | in | worker job 0x48 on an entry |
| 0x40 | in | replies the text "Hello!\r\n" |
| 0x41 | in | sends 1000 test blocks of 0x578 bytes |
| 0x50, 0x51 | in | start a raw upload (section 1). Needs engine idle and stopped. Replies "DR" F0 20 50 or 51 |
| 0x53, 0x54 | in | acknowledged when the matching upload has finished |
| 0x55, 0x56 | in | 0xA5 echo unless upload 1 or 2 is complete |
| 0x57 | in | when both uploads are complete: replies 0x57 and posts `FUN_80d6c4b4(0xF, 0x1801)`. Guess: starts a firmware update |

## 6. Live state for drawing a screen

| What | Packet | Pushed when | Evidence |
|---|---|---|---|
| Transport state | "DR" 20 20 00, state at offset 5 | on each change (`FUN_80d9365c` posts it, with the remaining time 0x31) | 0x80D9365C |
| Counter | "DR" 20 20 11, 9 bytes at offsets 5 to 13 | task 2 fills it every 50 ms (`FUN_80d953fc`, recording.md) and sets `state + 0xB10` when it changed; the timer function sends it | 0x80D953FC, 0x80D963E8 |
| Meters | "DR" F0 20 30, 24-byte payload | same, flag `state + 0xB28`; only while `state + 0xB2C` is 1 | 0x80D957E8, 0x80D96484 |
| File name | "DR" F0 20 32, UTF-16 payload | on change (`FUN_80d95b86`) | 0x80D95B86 |
| Remaining time | "DR" 20 20 31, u32 seconds | with each transport change; on card events (task 1 cases 0x1B, 0x1C) | 0x80D93F34 |
| Card size | "DR" 20 20 30 | on card events | 0x80D93E74 |
| Battery | "DR" 20 20 20 05, two bytes (guess) | on change (`FUN_80d939a0`) | 0x80D939A0 |
| Open app | "DR0 " 0D04 | on change (`FUN_80d9da2a`) | launcher.md |
| Any setting | "DR0 " number, value | after each set, and all of them from `FUN_80d9ad00(1)` | section 3 |
| Texts | class 0xF0 commands 0x33, 0x34, 0x39 | when a caution, error or confirm appears | section 5 |

**Transport state byte** (`FUN_80d9365c(event)`, events 0x66 to 0x70):

| Byte | From event | Meaning |
|---|---|---|
| 0x10 | 0x6A; also 0x6D and 0x6E when the previous state was 0x10 or 0x82 | stop (recording.md) |
| 0x11 | 0x66 | running: playback (recording.md says "running") |
| 0x12 | 0x69 when the previous state was not 0x82, or the recorder is in state 5 after 6 | guess: pause |
| 0x13, 0x14 | 0x6B, 0x6C | guess: search forward and back |
| 0x15, 0x16 | 0x6D, 0x6E from other states | not named |
| 0x81 | 0x67 | recording (seen on an X8, 2026-12-07; recording.md has 0x81 and 0x82 the wrong way round) |
| 0x82 | 0x68 | record standby (seen on an X8, 2026-12-07) |
| 0x88, 0x89, 0x8A | 0x68 with recorder states 9, 10, 11 | the app-specific record states |
| 0x83, 0x84 | 0x6F, 0x70 | not named; the counter is computed differently in these two |

**Counter block** (`state + 0xC04`, built in `FUN_80d953fc`): byte 0 is the
sample rate index 0 to 5. Bytes 1 to 4 and 5 to 8 are two u32 values in
seconds. One is frames / rate (`FUN_80dae464`), the other adds an offset
(`state + 0x8C4`, or `state + 0x8C8` in DUAL-byte mode while stopped). Which
of the two is in which position is not settled: the decompiler lost the first
argument at 0x80D95400 onwards.

**Meter block** (`state + 0x800`, 29 bytes; values limited to 99):

| Block bytes | In the packet | Content |
|---|---|---|
| 0 to 5 | payload 0 to 5 | six levels from `FUN_80d953fc`'s third argument; bit 7 is set from six flag words at `state + 0x840` (guess: overload) |
| 6 to 11 | payload 6 to 11 | six levels from the fourth argument |
| 12 to 23 | payload 12 to 23 | 12 bytes copied from `state + 0x858` |
| 24, 25 | offsets 6, 7 | two levels from the fifth argument (guess: the stereo master) |
| 26 | offset 8 | the larger of `state + 0x864` and + 0x865 |
| | offset 9 | always 99 |
| 27, 28 | offsets 10, 11 | `state + 0x864`, + 0x865 |

Offsets 12 and 13 are 0x0018. Which six levels are tracks and which inputs was
not traced (the callers are `FUN_80da9a24` and `FUN_80dd321c`).

## 7. What contradicts link.md

- "In data mode the received bytes go straight to `FUN_80d90d58`": they are
  first unwrapped from 0x00-delimited COBS frames (`FUN_80e026e4`), and
  outgoing packets are wrapped the same way (`FUN_80e026c4`). A phone that
  sends bare 14-byte packets would not be understood.
- "`FUN_80d90d58` is the same parser USB and the Qt screens use": its only
  callers are the Qt bridge and the Bluetooth task. No USB caller exists.
- "Byte 3 is the kind, then a 16-bit message number": true for class '0' only.
  Byte 2 is a class, and four other classes use a one-byte command.
- "0x0D04 open app, 0x0FF0 phantom, and so on" suggests settings only. Buttons
  (class 0x10), status with counter and meters (0x20, 0xF0), file commands
  (0x40) and text payloads (0xF0) are separate classes.
- Replies leave over Bluetooth as 18 bytes, not 14 (section 2).
- Still true: no message carries a screen picture.

## 8. Not settled

- Nothing was tested on hardware or against the app.
- `driver + 0x648`, the second gate in `FUN_80de1bb4`, and the pin it reads.
- Who posts internal events 0x1F and 0x20 (Bluetooth output off and on), 6 and
  7 (timer feed on and off), 0x15 (all settings) and 0x1E (all status). Whether
  the phone gets a full dump on connecting depends on these.
- The period of the timer function at 0x80D96214. The table entry beside its
  pointer holds 10; if that is milliseconds, counter and meters go out every
  50 ms at most.
- The byte at 0x81968664 (`FUN_80daca02`) that stops Bluetooth packets being
  parsed.
- `state + 0x8BC`: text packets use ASCII below 5 and UTF-16 from 5. Probably
  a protocol version from the client; where it is set was not found.
- The order of the two counter values, and the meaning of meter bytes 12 to 23
  and of `state + 0x864` and + 0x865.
- Names for the class 0x20 status bytes other than 0x00, 0x11, 0x30, 0x31, and
  whether sub-command 5 is the battery.
- Names for the worker jobs behind class 0x40 and behind 0xE00, 0xE03, 0xE25,
  0xE26, 0xE30.
- What `FUN_80d6c704()` (0x8196A3E8) and `FUN_80ddaf40()` mean exactly.
- Message 0x0000 and every row in section 4 with an empty name.
- Whether 0xF0 command 0x57 starts a firmware update.
- The 0xFF6 get reply carrying the number 0xFF5 was read from the decompiler
  only (`FUN_80d9eb6c`), not from the instructions.
- Pairing, bonding and the UART, as listed in link.md.
