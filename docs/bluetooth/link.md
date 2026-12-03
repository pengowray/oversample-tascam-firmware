# Bluetooth (AK-BT1) in stock firmware 2.03

Read from the firmware on 2026-12-03. Nothing here has been run against an
AK-BT1: the owner did not have one at the time.

## What the adapter is

The AK-BT1 holds a u-blox Bluetooth LE module that the X8 drives with AT
commands over a UART. The firmware has two separate drivers for it, and the
setting at settings + 0x262 picks one:

| settings + 0x262 | Driver | X8's role | Strings at |
|---|---|---|---|
| 1 (app remote) | task `FUN_80de07f8` | peripheral, named "Portacapture X8" (`AT+UBTLN=`) | 0x80de1608 to 0x80de17d0 |
| 2 (timecode) | `FUN_80deaf88` and the "TCS" code (`TCSHost_*`) | central: scans (`AT+UBTD`), connects (`AT+UBTACLC`), reads GATT (`AT+UBTGDPU`, `AT+UBTGR`) | 0x80dea000 to 0x80dec400, 0x813be3e4 |

"TCS" is the timecode driver (AtomX SYNC / UltraSync BLUE), not the app remote.

## App remote link

- Set-up commands sent by `FUN_80de07f8`: `ATE0`, `AT+UBTLE?`, `AT+UBTLECFG=1…`,
  `AT+UBTLECFG=26,2`, `AT+UBTCFG=2,2`, `AT+UDCFG=3,4`, `AT&S2`, `AT&W`,
  `AT+CPWROFF`, then `ATO1` (data mode). `AT+UBTACLD=0` disconnects.
- Replies it looks for (`FUN_80de1a38`): `OK`, `ERROR`, `+STARTUP`,
  `+UUBTACLC`, `+UUDPC` (peer connected), `+UUDPD` (peer disconnected).
- `ATO1` and `+UUDPC` mean the phone talks to the module's serial port
  service: a plain byte stream in both directions. The service's UUIDs are not
  in the firmware (the module owns them); take them from u-blox's documents or
  the stock app, not from memory.
- In data mode each direction carries frames: 0x00, the COBS encoding of the
  packet bytes, 0x00 (`FUN_80e026e4` in, `FUN_80e026c4` out). The decoded
  bytes go to `FUN_80d90d58(buffer, count, 1)` (call at 0x80DE1534); the 1
  names Bluetooth as the source.
- The GPIO1_IO24 interrupt (0x8172a2e0) is this adapter's line.

## Serial port service (from u-blox, not from the firmware)

Source: <https://github.com/u-blox/sps> (SPS_PROTOCOL.md), read 2026-12-03.
Not checked against an AK-BT1.

| | UUID | Properties |
|---|---|---|
| Service | 2456e1b9-26e2-8f83-e744-f34f01e9d701 | |
| FIFO (data both ways) | 2456e1b9-26e2-8f83-e744-f34f01e9d703 | write, write without response, notify |
| Credits (flow control) | 2456e1b9-26e2-8f83-e744-f34f01e9d704 | write, write without response, notify |

- Without flow control the phone turns on FIFO notifications only and must
  not touch Credits. With flow control it turns on Credits notifications
  first, then FIFO, and waits for the module's first credits. Both ends must
  use the same choice; which one the AK-BT1 expects is not known yet.
- One credit byte counts packets the receiver can take.
- Up to 244 bytes per write at MTU 247.

The stock Android app is `org.qtproject.example.PortacaptureControl` (a Qt
app, TEAC Corporation).

## Packets

`FUN_80d90d58` is the parser the Qt screens use too (no USB caller). The full
layout, the five packet classes and the message tables are in
[messages.md](messages.md); where the summary below
differs, that file is right.

- A packet is 14 bytes and starts `D` `R` `0`. Byte 3 is the kind (`A` set,
  `B` get, space for a notification), then a 16-bit message number (0x0D04
  open app, 0x0FF0 phantom, and so on).
- A second form starts `D` `R` 0xF0 and carries a payload whose length is the
  16-bit value at offset 12; payloads go into a 0x800-byte ring.
- A text form starts `CC` followed by 24 hex digits; the parser converts it to
  the 14-byte form.
- Bytes that do not start a packet are skipped one at a time.
- Each packet goes to `FUN_80d91014`, then task 1, `FUN_80d91138`, and
  `FUN_80d96f68`, the handler the phantom and launcher notes describe.
- 14-byte packets cannot carry a screen picture, so the stock app must draw
  its own screens from these messages. A bat screen would not appear in the
  stock app.

## Not yet known

- Pairing and bonding: what `AT+UBTCFG=2,2` and `AT+UBTLECFG=26,2` require of
  the phone.
- Which UART the module is on.
