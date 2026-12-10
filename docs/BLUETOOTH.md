# Bluetooth remote: the AK-BT1 adapter

How a phone controls the X8 through TASCAM's optional AK-BT1 Bluetooth adapter, and the
messages the bat firmware adds (from B298).

**Status, 3 December 2026.** Everything here was read from firmware V2.03 and from u-blox's
documents, and checked against TASCAM's Portacapture Control app for Android (version 2.0.0),
whose code was read but not run.

**Tried, 7 December 2026**, with an AK-BT1 and B298 on the X8, from the phone page in Chrome on
Linux (and Chrome on Android): connecting, the lock, the status, settings both ways, opening apps,
REC and HOME, the file list, making a file the current one, and the X8's pop-up texts. With B302, the
same day: PLAY, deleting a file, the clock, and five listening modes. With B304, the same day: the bat
settings, the CPU test and its log, and memory reads. Not tried: TASCAM's own app. The evidence for each statement,
with function addresses, is in the working notes in [bluetooth/](bluetooth/):
[link.md](bluetooth/link.md), [messages.md](bluetooth/messages.md),
[settings.md](bluetooth/settings.md) and, for what the app does, [app.md](bluetooth/app.md).
The notes were written in that order, and a later one corrects an earlier one in places.

## The link

- The AK-BT1 holds a u-blox Bluetooth LE module. The X8 drives it with AT commands over a UART,
  names it "Portacapture X8", and switches it to data mode.
- In data mode the phone and the X8 exchange bytes through the module's serial port service
  ([u-blox/sps](https://github.com/u-blox/sps)):

| | UUID | Properties |
|---|---|---|
| Service | `2456e1b9-26e2-8f83-e744-f34f01e9d701` | |
| FIFO, data both ways | `2456e1b9-26e2-8f83-e744-f34f01e9d703` | write, write without response, notify |
| Credits, flow control | `2456e1b9-26e2-8f83-e744-f34f01e9d704` | write, write without response, notify |

- TASCAM's app always uses flow control. It turns on Credits notifications, then FIFO
  notifications, then writes the byte 0xFE to Credits: the number of packets it can take. It sends
  nothing until the X8's first Credits notification arrives. Each packet sent uses one of the
  credits the other end gave. When the app has 0x7F or fewer of its own left, it writes 0x7F to
  Credits.
- The app writes with response, and joins the packets it has queued in 50 ms into one write.
- The app finds the X8 by its exact name, "Portacapture X8" (or "Portacapture X6"), and makes no
  pairing call. So any phone in range can probably connect and control the X8 while its
  Bluetooth is on. This has not been tried.
- The adapter has a second use, timecode from an AtomX SYNC or UltraSync BLUE (the firmware's
  "TCS" code). In that mode the X8 connects out to the timecode box, and no phone can control it.

## Frames

Each direction carries frames: a zero byte, the packet encoded with COBS (Consistent Overhead
Byte Stuffing, which removes zero bytes), and another zero byte. A phone that sends bare packets
is not understood.

## Packets

A packet is 14 bytes. Numbers are big-endian. The X8 sends 18 bytes for a plain packet: the 14
and 4 more to ignore.

| Offset | Bytes | Content |
|---|---|---|
| 0 | 2 | `D` `R` |
| 2 | 1 | Class |
| 3 | 1 | Kind: `A` (0x41) set or do, `B` (0x42) get, 0x20 from the X8 |
| 4 | 10 | Depends on the class |

| Class | For | Layout from offset 4 |
|---|---|---|
| 0x00 | Requests for everything | A command byte: 0x1E send all status, 0x15 send all settings, 0x1F stop sending, 0x20 start sending again |
| 0x10 | Button presses | A 16-bit button number: 0x08 HOME, 0x09 PLAY, 0x0B REC, 0x18 MARK |
| 0x20 | Status | A command byte, then data. 0x00 transport state, 0x11 counter, 0x31 remaining time in seconds |
| 0x30 | Settings | A 16-bit message number, then four 16-bit values. 146 numbers are known |
| 0x40 | Files | A command byte, a 16-bit argument at offset 6 |
| 0xF0 | Packets with a payload | A command byte; the payload's length at offset 12; the payload after the 14 bytes. 0x30 meters, 0x32 file name |

- **Refusals.** The X8 refuses a packet by sending it back with the kind replaced: 0xA2 not
  allowed now, 0xA5 unknown, 0xA9 and 0xAA payload errors.
- **Keep-alive.** The X8 sends `D` `R` 0x20 0x22 0x80 as a question. Any class 0x20 packet from
  the phone restarts its timer. TASCAM's app never answers it.
- **Live state.** The X8 sends transport state, counter, meters, file name and remaining time
  when they change, without being asked. On connecting, TASCAM's app asks for each of them and
  then for all status and all settings (class 0x00 commands 0x1E and 0x15), in one write.
- **Counter.** Status 0x11: the counter in seconds at offset 6, the file's length at offset 10.
- **Meters.** Payload bytes 0 to 5 are inputs 1 to 6, with bit 7 set for an overload; bytes 6 to
  11 are tracks 1 to 6. Offsets 6 and 7 of the packet are the stereo output's left and right.
  Levels are 0 to 99 after masking with 0x7F.
- **Battery.** Status 0x20, sub-command 0x05: the byte at offset 7 is 0 to 8, in eighths of full,
  or 9 on USB power.
- **Text.** UTF-16, low byte first.
- **Transport state byte.** 0x10 stopped, 0x11 playing, 0x12 paused (a guess), 0x13 and 0x14
  searching forward and back, 0x81 recording, 0x82 record standby, 0x88 to 0x8A the recording
  guide's pages.
- **Current folder.** File command 0x14 gives its path as text, with `\` between the folders, from 4
  bytes into the payload. The X8 sends zeros in place of the first two letters of the top folder, `SOUND`
  (or `MTR` in multitrack mode). The file commands can't reach the folders above it or other folders of the card.
- **No screen picture.** No stock packet carries one (B305 adds 0x424C). TASCAM's app draws its own screens from these
  packets, so it cannot show a bat screen.
- **File delete on bat firmware B314 and later** (class 0x40, command 0x40): the X8 carries it out only with
  `Remote code` on and the link unlocked. With the code off the packet is dropped without a reply.
- **Do not send** class 0xF0 commands 0x50 to 0x57. They upload data and the last one probably
  starts a firmware update.

## Stock settings messages

The stock handler knows 146 settings numbers. They were matched to the X8's menus from the range
and default of each setting and the reference manual's option lists: 55 are confirmed from code,
43 fit one menu item by range and default, 18 are guesses and 30 have no name (mostly POCKET
STUDIO and internal jobs). The full table is in [bluetooth/settings.md](bluetooth/settings.md).
The ones a remote needs most:

- A value is the first 16-bit argument (offset 6) unless the row says otherwise. Arguments 2 and 3
  follow at offsets 8 and 10.
- Tracks and inputs count from 0.
- A value outside a setting's range is limited to the range, not refused.
- While the recorder's worker task is busy, a set is dropped without a reply.

| Control | Message | Values |
|---|---|---|
| App choice | 0x0D04 | 0 LAUNCHER, 1 ASMR, 2 MANUAL, 3 MUSIC, 4 VOICE, 5 FIELD, 6 PODCAST, 7 TUNER, 8 METRONOME, 9 POCKET STUDIO |
| Input gain for each track | 0x0B00 | six bytes at offsets 6 to 11, tracks 1 to 6, in 0.5 dB steps: 0 to 72 on inputs 1-2, 0 to 70 on inputs 3 to 6, 0 to 76 on EXT IN. A get returns 0x0B01 with each track's maximum, then 0x0B00, 8 bytes each |
| GAIN LOW or HIGH | 0x0FF2 | argument 1 input 0 to 5, argument 2: 0 LOW, 1 HIGH |
| Input select | 0x0A04 | argument 1 track, argument 2: 1 INPUT 1-2, 2 INPUT 3-4, 3 INPUT 5-6, 4 EXT IN, 5 USB. Stopped only |
| MIC or LINE, inputs 3 to 6 | 0x0FF1 | argument 1 input 0 to 3, argument 2: 0 LINE, 1 MIC |
| Phantom power, inputs 3 to 6 | 0x0FF0 | argument 1 input 0 to 3, argument 2: 0 off, 1 on |
| Phantom voltage | 0x0F10 | 0 is 48 V, 1 is 24 V |
| Low cut | 0x0A02 | argument 1 track, argument 2: 0 OFF, 1 40 Hz, 2 80 Hz, 3 120 Hz, 4 220 Hz, argument 3: 0 |
| Limiter | 0x0A03 (or 0x0FF6) | argument 1 track, argument 2: 0 OFF, 1 LIMITER, 2 COMPRESSOR |
| Auto gain | 0x0FF3 | argument 1 track, argument 2: 0 OFF, 1 ON |
| Stereo link | 0x0A00 | argument 1 track 0 to 5, argument 2: 0 OFF, 1 ON |
| Sample rate | 0x0101 | 0 44.1 kHz, 1 48 kHz, 3 96 kHz, 5 192 kHz (2 is 88.2 and 4 is 176.4, not on the menu) |
| File format | 0x0F03 | 0 WAV, 1 MP3 |
| Bit depth or bit rate | 0x0F01 | WAV: 0 16 bit, 1 24 bit, 2 32-bit float. MP3: 0 128, 1 192, 2 256, 3 320 kbps |
| File format as one number | 0x0100 | sent by the X8 only: 0 WAV 16, 1 WAV 24, 2 WAV 32-bit float, 3 MP3 128, 4 MP3 192, 5 MP3 256, 6 MP3 320 |
| REC PAUSE | 0x0F02 | 0 OFF, 1 ON |
| Monitor mix | 0x0C03 level, 0x0C02 pan, 0x0C08 master level | argument 1 track 0 to 5, argument 2: level 0 to 127 (97 is 0 dB), pan 0 to 40 (20 is centre). 0x0C08 takes the level in argument 1 |
| Speaker | 0x0F11 | 0 OFF, 1 ON |
| Headphone volume | none found | no class '0' message stores or reports the volume control |
| Record, stop, play | class 0x10 buttons | not class '0' |

## The bat messages (from B298)

Seven settings-class messages with numbers the stock firmware does not use, and one payload
packet. Three carry the phone remote's commands ([PHONE_REMOTE.md](PHONE_REMOTE.md)) without
sound, one unlocks the link with the remote code, one opens BAT DETECTOR or MANUAL (from B301), and the
rest send detections and the waterfall to the phone. The `Phone remote` switch does not need to be on. BAT DETECTOR must be open
for a command to be carried out.

On stock firmware and on bat firmware before B298, the X8 refuses the ones a phone sends as
unknown (kind 0xA5).

### The lock

The link seems to have no pairing of its own (see "The link"), so the remote code guards it. While
`Remote code` is on (SETTINGS, Phone tab):

- Each connection starts locked. A locked X8 drops every packet from the phone, TASCAM's own
  packets included, so TASCAM's app cannot control it.
- Three packets get through a locked link, each only as the first packet of a write: a status get
  (0x4240), an unlock (0x4243) and, from B315, a request for the code (0x424F), which the X8
  answers with the code only after a press on its own screen. Anything after them in the same
  write is not read.
- An unlock with the right check opens the link until the phone disconnects.
- The X8 still sends its state (meters, file name and the rest) over a locked link.
- The lock works whether or not a bat screen has been opened since power-on: until then the patch
  uses the code saved at the last power-off.

With `Remote code` off nothing is locked, as on stock firmware.

Limits: the check has 16 bits, and someone who records a few unlocks can find the code by trying
all 1,000,000 codes, as with the sound remote. The time of the last unlock is forgotten at
power-off, so a recorded unlock works once more after the X8 has been off. One stock path skips
the lock: in a state the stock code tests with `FUN_80daca02` (not identified, probably a
power-saving state), the Bluetooth task itself turns a button packet into a wake-up event.

### 0x4243, set: unlock

| Offset | Bytes | Content |
|---|---|---|
| 6 | 4 | The phone's time now: seconds since 1970-01-01 00:00 UTC |
| 10 | 2 | The phone's offset from UTC in minutes, signed |
| 12 | 2 | The check: the phone remote's check ([PHONE_REMOTE.md](PHONE_REMOTE.md#the-check-in-version-2)) made with version byte 2 and command byte 0xB7, which no chime has |

The reply has kind 0x20 and a result at offset 6: 1 unlocked, 0 wrong code, 2 the time is not
later than the last unlock's, 3 this X8 needs no code. Code 493817, time 1793000000 and offset
660 give the packet `44 52 30 41 42 43 6a df 02 40 02 94 9d 3f`.

### 0x4240, get: status

The reply has kind 0x20 and:

| Offset | Bytes | Content |
|---|---|---|
| 6 | 2 | Bat firmware build number, such as 298 |
| 8 | 1 | Bit 0: BAT DETECTOR is open. Bit 1: the link is locked. Bit 2: this X8 needs the remote code. Bit 3 (from B301): BAT PLAYBACK is open. Bit 4 (from B315): the backlight is fully off |
| 9 | 1 | Listening mode now: 1 HET, 2 COMB, 3 FD, 4 TE, 5 PITCH, 6 1:1. 0 before BAT DETECTOR has been opened |
| 10 | 1 | The latest command's result (table below), 0 when there has been none |
| 11 | 1 | A count of results, which goes up by 1 with each and wraps at 256 |
| 12 | 1 | The listening mode that result 12 or 13 is about, else 0 |
| 13 | 1 | From B317, the gain paths of inputs 3 to 6. Bits 0 to 3: input 3, 4, 5, 6 has been on its low-gain path since the last status reply. Bits 4 to 7: input 3, 4, 5, 6 has two gain paths now (not an input that carries EXT IN, and none while the paths' gap is fixed). 0 before B317 |

### 0x4241, set: command

| Offset | Bytes | Content |
|---|---|---|
| 6 | 4 | The phone's time now: seconds since 1970-01-01 00:00 UTC |
| 10 | 2 | The phone's offset from UTC in minutes, signed |
| 12 | 1 | Command: 1 start recording, 2 stop recording, 3 set clock, 4 listening mode |
| 13 | 1 | Argument, 0 to 15. Start: 0 uses the `Mute while recording` switch, 1 mutes the headphones for this take, 2 plays them for this take (B273 to B305: 1 turns the switch on, 2 turns it off). Listening mode: the mode's number |

The reply has kind 0x20 and 1 at offset 6 when the command was taken, or 0 when BAT DETECTOR is
not open. A taken command's result comes later: the phone gets the status until the count of
results changes. Starting a take can need 5 s.

The time is used as a chime's time is: it sets the clock for a set-clock command, or for any
command while `Set clock from all chimes` is on, and goes into the take's metadata.

From B298 to B301, listening mode and set-clock commands have no result while MANUAL's mix is muted (stopped, with REC
PAUSE on and `Listen to` on the mix). They are carried out when the app next processes input, and the clock is
then set wrong. B302 fixes both.

### 0x4242, set: location

| Offset | Bytes | Content |
|---|---|---|
| 6 | 7 | The location as an AudioMoth chime packs it: 28 bits of latitude in millionths of a degree, then 28 bits of longitude in 2 millionths of a degree |
| 13 | 1 | Accuracy step, 1 to 15 as in [PHONE_REMOTE.md](PHONE_REMOTE.md#location-accuracy), or 0 for none |

The reply is the same packet with kind 0x20. The X8 keeps the location for the next command
only, so the phone sends it before each command. A command refused because BAT DETECTOR is not
open drops the location too.

### 0x4244, set: what to send

Offset 6 is a set of bits: 1 send each detection, 2 send the waterfall. The reply is the same
packet with kind 0x20. Each connection starts with both off, so an X8 sends neither to a phone
that has not asked. Both stop while BAT DETECTOR is closed.

### 0x4245, from the X8: a detection

Sent once for each detection that BAT DETECTOR marks, with kind 0x20:

| Offset | Bytes | Content |
|---|---|---|
| 6 | 2 | Peak frequency in units of 100 Hz |
| 8 | 1 | Lowest frequency of the call's range, in kHz |
| 9 | 1 | Highest frequency of the call's range, in kHz |
| 10 | 1 | How far the peak rose above the floor, in dB |
| 11 | 1 | Kind: 0 tone, 1 broadband, 2 too low, 3 audible, 4 single, 5 bat call |
| 12 | 2 | Length in samples divided by 16 (at 192 kHz, 12 for each ms) |

### 0x4246, set: BAT DETECTOR or MANUAL (from B301)

Offset 6 is 1 for BAT DETECTOR, or 0 for MANUAL's own screen. The reply is the same packet with
kind 0x20. BAT DETECTOR runs over MANUAL, so when another app is open the phone sends the stock
message that opens MANUAL (0x0D04 with 2) after this one, in the same write. With 1, the bat screen
opens once MANUAL is open, as after a tap on the BAT DETECTOR tile, or half a second later when
MANUAL was open already. B298 to B300 refuse this message as unknown.

### 0x4247, get and set: the settings (from B303)

A get has no content. A set changes one setting: its number at offset 6 and the new value at offsets 8
and 9. Both are answered, once the app has carried them out, with two packets of kind 0x20: 0x4247 with
every setting's value, then 0x4248 with what this X8 offers. Send one set at a time and wait for its
answer, because a second one replaces a first that has not been carried out. While no bat screen is open,
both are refused as unknown.

| Number | Setting | Value |
|---|---|---|
| 0 | MIX file | 0 off, 1 on, as for every number below 32 |
| 1 | GUANO | |
| 2 | Pause with REC | |
| 3 | Mute while recording | |
| 4 | Speaker | |
| 5 | Run from batteries on weak USB | |
| 6 | Set the clock from all chimes | |
| 7 | Phone remote (commands by sound) | |
| 8 | Older COMB (3 frequencies), up to B311. From B312: reserved, not offered, reads as off | |
| 9 | Faster return to high gain | |
| 10 | High gain up to -1 dBFS | |
| 11 | Backlight off when dimmed | |
| 12 | Debug info | |
| 13 | Freeze the screen | |
| 14 to 17 | Which sounds are marked: bat, tone, audible, broadband | |
| 18 | Remote code | Reported only. A set does nothing |
| 19 | Mono (from B315) | On: both ears hear the two inputs averaged |
| 20 | Longer PRE REC (from B315) | On, the default: PRE REC keeps up to 8 s for BAT DETECTOR's takes. Off: TASCAM's 2 s |
| 32 | Lowest bat call | 0 to 4: 14, 16, 18, 20, 25 kHz |
| 33 | Auto volume | 0 Off, 1 On, 2 Bats only |
| 34 | Listen to | 0 mix in stereo, 1 mix left, 2 mix right, 3 both inputs, 4 the first, 5 the second |
| 35 | HET tuning | Units of 100 Hz |
| 36 | COMB tuning for Older COMB, up to B311. From B312: reserved, reads as 0 | kHz |
| 37 | FD division | 0 to 4: 4, 8, 10, 16, 20 |
| 38 | TE factor | 0 to 5: 5, 8, 10, 16, 20, 32 |
| 39 | PITCH factor (from B316) | 0 to 5: 4, 8, 10, 16, 20, 32 |

A value past the end of a setting's range gives the last one. A setting the X8 does not offer keeps its
value, and so does every setting while the CPU test runs. `crates/bat-app/src/link_settings.rs` has the
numbers, and a test that lists them separately.

The 0x4247 packet:

| Offset | Bytes | Content |
|---|---|---|
| 6 | 3 | The switches, as a 24-bit number: bit n is switch n |
| 9 | 1 | Bits 0 to 2 Lowest bat call, 3 and 4 Auto volume, 5 to 7 Listen to |
| 10 | 2 | HET tuning, in units of 100 Hz |
| 12 | 1 | PITCH factor, from B316. 0 from B312 to B315. Before B312, the Older COMB's tuning in kHz |
| 13 | 1 | Low 4 bits FD division, high 4 bits TE factor |

The 0x4248 packet:

| Offset | Bytes | Content |
|---|---|---|
| 6 | 3 | The switches this X8 offers, with the same bits |
| 9 | 1 | Bits 0 to 5: the values of Listen to that are offered now. Bit 7: the CPU test is running |
| 10 | 2 | The first input's name, such as `3` or `EL`, padded with 0 |
| 12 | 2 | The second input's name, or 0 when one input is on |

The remote code's digits are not in either packet.

### 0x4249, get and set: the CPU test (from B303)

A set starts the CPU test with 1 at offset 6, or stops it with 0. Offset 7 has options for a start: bit 0
leaves out the synthetic bat calls, and bit 1 leaves out the second pass, which records a take. It needs
BAT DETECTOR open. The answer to both a get and a set has kind 0x20 and the state before a set is carried
out, so follow a set with a get:

| Offset | Bytes | Content |
|---|---|---|
| 6 | 1 | Bit 0: the test is running. Bit 1: BAT DETECTOR is open |
| 7 | 1 | Rows that have finished |
| 8 | 1 | Rows in all. Each row takes 8 s |
| 9 | 1 | Test logs since power-on, which goes up by 1 when a test ends |
| 10 | 2 | Where the latest log starts, in bytes after 0x87EFB000 |
| 12 | 2 | The latest log's length, 0 when there has been none |

The log is the text that the X8 also adds to `CPU_TEST.TXT` on the card. Read it with 0x424A.

The link itself uses CPU time. Turn the waterfall and the detections off (0x4244 with 0) before a test,
and ask for the state seldom.

### 0x424A, get: memory (from B303)

The address at offset 6 (4 bytes) and the number of bytes at offset 10 (2 bytes). The address must be a
multiple of 4. The answer is a class 0xF0 packet with kind 0x20 and command 0xB1 at offset 4, the address
at offset 6, and the payload's length at offset 12: at most 200 bytes, in whole words of 4. A length of 0
means the read was refused.

Any connected phone can read the CPU test's log (16 KB from 0x87EFB000). The rest of ITCM, DTCM and SDRAM
can be read only with `Remote code` on and the link unlocked with the code, because that memory includes
the code. `x8_patch::link_read` has the ranges and their tests. Nothing can be written.

Measured on 2026-12-07 (B304, recorder stopped, reads of 200 bytes): 1,800 bytes a second with one read at
a time, and 2,000 to 2,100 with 2, 4 or 8 waiting for an answer.

**A picture of the screen.** The bat screens' display buffer is 320 × 480 pixels of RGB565 at 0x87EB0000,
307,200 bytes. The whole buffer was read with no read lost in 149 s, with `Freeze the screen` on so that
the picture did not change during the reads. It showed the CPU TEST screen correctly. That picture had 9
colours and 18,640 runs of equal pixels.
The stock screens' two buffers are at 0x87E00000 and 0x87E4B000. The first one was read in 129 s, with 8
reads in each write, and showed MANUAL's HOME screen behind the bat screen.

**What limits the speed.** The X8 answers 10 to 12 requests a second, whether the answers have 4 bytes or
200, and also with 8 requests in one write. One request with many answers is faster: after `ALL_SETTINGS`
it sent 325 packets in about 2 s. So the picture message below sends several packets for each request.

### 0x424B, set: a touch (from B305)

Offset 6 is 1 while the finger is down and 0 when it lifts, offset 8 is x (2 bytes, 0 to 319) and offset 10
is y (2 bytes, 0 to 479). The X8 sends the same packet back. A tap is one packet with 1 and one with 0,
which can go in one write, and a drag is several with 1. The touch goes where a finger's does: to the bat
screen, or to a stock screen. The X8 lifts the finger itself when 10 s pass without another touch packet.

Needs `Remote code` on and the link unlocked; otherwise it is refused as unknown. HOLD does not lock these
touches on the bat screens, as it does not lock the phone remote. On the stock screens HOLD works as it does
for a finger.

### 0x424C, get: a picture of the screen (from B305)

Offset 6 is the first pixel (4 bytes), counted in rows from the top left, and offset 10 the number of packets
wanted (2 bytes, 1 to 8). The answer is that many class 0xF0 packets with kind 0x20 and command 0xB2, or
fewer at the end of the screen, or once they cover 32,768 pixels. It shows what the display shows, on every screen.
Needs `Remote code` on and the link unlocked, as a touch does.

| Offset | Bytes | Content |
|---|---|---|
| 5 | 1 | 1 if another packet follows, 0 in the last one |
| 6 | 4 | The packet's first pixel |
| 10 | 2 | Pixels in the packet: 0 past the end |
| 12 | 2 | The payload's length: at most 200 |

The payload is runs of pixels of one colour. The first byte of a run has its length in the low 5 bits, or 0
when the length is in 2 bytes of its own, and its colour in the high 3 bits. A colour of 0 to 6 is a place in a table of
the latest colours, with the latest first. 7 is a new colour, given in 2 bytes as RGB565. After the first
byte come the new colour and the long length, where there are any, each with its low byte first. The run's
colour then moves to the front of the table, and the table keeps 7. It is empty at the start of each
packet. `x8_patch::link_picture` has the code and its tests.

The pictures read on 2026-12-07 would be 20,344 bytes in 102 packets (CPU TEST) and 17,199 bytes in 87 packets
(MANUAL). A noisy waterfall takes up to about 80,000 bytes.

### 0x424D, get and set: headphone volume (from B315)

Offset 6 is the number of dB the X8's output is turned down, 0 to 40. From B316, 41 is muted, and a set with a
larger number gives 41. On B315 a set with a number over 40 gives 40.
The reply to a get or a set has kind 0x20 and the value now in use at offset 6.

The value applies in every app, on top of the stock OUTPUT LEVEL, and to everything the X8 plays: the
headphones, the speaker and the line output. Recorded files are not changed. The X8 keeps it across
power-off, in the bat settings, so the X8 does not start at full level with the volume dial left high. It
needs no code, as the stock OUTPUT LEVEL message (0x0F31) needs none.

How it is done: the stock firmware keeps one target for the output gain (0x29EDC in ITCM), which it writes
as 0 while muted, -1.0 in USB mode 3 and -10^(-v/20) for OUTPUT LEVEL v. The patch's audio hook multiplies that target by
10^(-dB/20) whenever the target is not the value the patch last wrote (`patch/volume.rs`), once a block,
before the stock routine uses it. No stock setting
is changed.

### 0x424E, set: the screen's backlight (from B315)

Offset 6 is 0 to turn the backlight fully off and 1 to turn it back on. The X8 sends the same packet back.
Status bit 4 says whether the backlight is fully off.

Off does what the stock BACKLIGHT timer does when its time runs out, then writes PWM 0 in place of the stock
dim (PWM 1). A touch or a button on the X8 turns the light back on, as after the stock dim. A wheel turn on a bat
screen and a button while HOLD is on do not, as they do not after the stock dim either. It works on every
screen and with every BACKLIGHT setting (`patch/backlight.rs`): with BACKLIGHT at OFF the stock wake clears
the dimmed flag without writing the light, and the patch then writes the BRIGHTNESS level.

### 0x424F, set: ask the X8 for the Remote code (from B315)

For a phone that does not have the code yet. The phone picks a number from 10 to 99 and shows it. While the phone
asks, the X8's SETTINGS > Phone page shows a button with the same number in place of the QR code. A touch on that
button gives the code to the phone's next request. The phone then unlocks with 0x4243 as if the code had been
typed: this message never unlocks the link itself.

The request has the number at offset 6. A number outside 10 to 99, and a get, are refused. The answer:

| Offset | Bytes | Value |
|---|---|---|
| 6 | 1 | State, below |
| 7 | 1 | The request's number. The phone ignores an answer with another number |
| 8 | 6 | With state 4, the code's six ASCII digits. Otherwise 0 |

| State | Meaning |
|---|---|
| 0 | The Remote code switch is off: there is no code to give, and none is needed |
| 1 | No bat screen is open on the X8 |
| 2 | A bat screen is open, but it is not SETTINGS > Phone |
| 3 | The button is on the X8's screen |
| 4 | The button was pressed: the code follows |

Rules:

- The phone repeats the request once a second with the same number. The X8 forgets a request that is not repeated
  for 3 s, and the button goes.
- The X8 sends nothing by itself. The code is sent once, to the first request with the pressed number in the 5 s
  after the press.
- Only a touch presses the button; the wheel and the buttons do not, and HOLD locks the touch screen. A touch in
  the first half second after the button appears is not taken.
- A new connection clears the request and the press, so a press never serves a phone that connects afterwards.
- The X8 does not change screens, beep or show a notice when a phone asks. On any other screen the phone gets state
  1 or 2 and the X8 shows nothing.
- The 1 s wait after an unlock with a wrong check is not changed.

**The code crosses the link unencrypted** after the press. A receiver in range at that moment could record it. An
unlock does not carry the code, only a 16-bit check, but two recorded unlocks are enough to work a 6-digit code out
(docs/HOMEBREW.md, "How strong the Remote code is"), so this is the same limit: Bluetooth range.

`patch/bluetooth.rs` (`code_request`, the `ASK` arm of `bluetooth_hook`), `link_lock::gate`, and in the app
`BatApp::set_code_asked`, `code_prompt_shown`, `take_code_given`. Checked in the emulator by `tools/x8ask_check.py`.

### PLAY from the phone (button 0x09)

On the X8, PLAY in BAT DETECTOR switches between the bat screen and MANUAL's. B298 to B300 do the
same for a PLAY press from the phone. From B301 a press from the phone plays MANUAL's current file:
the bat screen closes, and MANUAL is then an ordinary MANUAL, where the X8's own PLAY button pauses
the file. During a take or in record standby, PLAY from the phone does nothing. In BAT PLAYBACK it
plays and pauses, as the X8's button does.

### 0x4250, set: power off (from B317)

Turns the X8 off as a hold of its power switch does: the patch posts the button code that TASCAM's switch
handling posts (0x54) to task 1, which ends a take, saves the settings and powers off. The X8 can then be
turned on only at its switch. HOLD does not stop it, as it does not stop the phone's Record and Stop.

Needs `Remote code` on and the link unlocked, as a touch does; otherwise it is refused as unknown. The request
has 1 at offset 6; any other value, and a get, are refused. The answer has kind 0x20 and a result at offset 6:

| Result | Meaning |
|---|---|
| 1 | The X8 was told to power off. The link drops within a few seconds |
| 0 | Not now: the recorder's task 4 is running a command (a take is starting or ending, for example), or a bat screen is open and a phone command or a clock set is being carried out. Ask again |

A result of 1 means the button code was posted. If the X8 is still connected 10 s later, it did not power off:
while a pop-up is on the X8's screen, task 1 uses a button press to close the pop-up, as it does for the switch.
Ask again.

### Class 0xF0, command 0xB0, from the X8: the waterfall

A payload packet with kind 0x20, sent about 6 times a second: about 1.3 kB a second.

| Offset | Bytes | Content |
|---|---|---|
| 5 | 1 | Columns in the payload: 4 |
| 6 | 2 | The number of the last column, which goes up by 1 for each column and wraps |
| 8 | 1 | Rows in a column: 53 |
| 9 | 1 | Milliseconds for each column: 40 |
| 10 | 2 | The top row's frequency in units of 100 Hz: 960 |
| 12 | 2 | The payload's length: 212 |

The payload is the columns, oldest first, each from the top row down to 0 Hz. A level is 0 to
254 on the scale of the X8's own waterfall, where 0 is the background. Each level is the loudest
of a block of 4 of the X8's 10 ms columns by 4 of its rows, so a short call still shows.

Nothing is sent again: a detection or a stretch of waterfall that cannot go out is lost, and
the column number shows the gap. Task 1 sends them between its own messages, about 15 times a
second when idle, so the X8's screen, sound and recording are not held up. Whether the adapter
keeps up with 1.3 kB a second has not been tried.

### Results

| Code | Meaning |
|---|---|
| 1 | Recording started |
| 2 | It was already recording |
| 3 | Recording stopped |
| 4 | It was already stopped |
| 5 | MANUAL's recording guide is on, so REC would open the guide |
| 6 | A settings page is open in MANUAL, so the X8 ignores REC |
| 7 | The recorder did not get there in 5 s |
| 8 | The command or its argument is not known to this build |
| 9 | Clock set |
| 10 | A take is under way; the clock is set when it ends |
| 11 | The clock could not be set |
| 12 | Listening mode set |
| 13 | This X8 does not offer that listening mode |

The X8 also plays the phone remote's notes in the headphones and shows its notice, as for a
command by sound. Codes 14 to 16 are the remote code's refusals, which only a command by sound
can get.

### How the firmware does it

- The stock settings handler `FUN_80d96f68` ends with a call that refuses a message
  (`FUN_80d941d0`, `bl` at 0x80D9ACEA). `bluetooth_hook` replaces that call. It answers the bat
  numbers and passes every other refusal on.
- `bluetooth_gate_hook` replaces the Bluetooth task's call to the packet reader (`bl` at
  0x80DE1534) and drops frames while the link is locked. `x8_patch::link_lock` decides, and has
  the tests. `bluetooth_connect_hook` replaces the same task's call that reports a new connection
  (`bl` at 0x80DE0B2C) and locks the link again.
- The context that runs the app queues a detection and joins the waterfall's columns
  (`x8_patch::phone_stream`, with tests); task 1 sends them at its next message (`pump`).
- The hook runs in task 1. It leaves a command in a few atomic words, and `run_bluetooth` hands
  it to the app from the context that runs the app, where a chime's command is handled too
  (`Remote::use_message`).
- A settings message and a start or stop of the CPU test also wait in atomic words for
  `run_requests`. The settings' two packets go out from `pump`.
- Replies go out through the stock Bluetooth sender `FUN_80de1cd4`, so the X8's own screens do
  not see them.
- The stock handler drops settings messages while the recorder's worker task is busy, such as
  while a take's files close. A status get can go unanswered for that time.
- Cost: 2,592 bytes of the patch region and three hook sites. The detections and the
  waterfall are 912 of those bytes, and 228 bytes of DTCM.

## The phone page

`x8_bt.js` in the [batchi-chime](https://github.com/pengowray/batchi-chime) repository frames and
reads these packets and connects with Web Bluetooth, which Chrome and Edge have on Android and
on computers. iPhones have no Web Bluetooth, so they keep using sound.

## Not known yet

- Whether the adapter itself asks for pairing. TASCAM's app makes no pairing call, and the phone
  page connects without one of its own.
- What the X8 does when its keep-alive goes unanswered, and the largest write the adapter takes.
- Names for some of the 146 settings (the app's code names about 110), and a message for the
  headphone volume.

## Pop-ups

When a pop-up opens on the X8's screen, the X8 sends its number as ASCII text in a class 0xF0 packet:
command 0x33 for a caution, 0x34 for an error and 0x39 for a question. An error or a question is
sent again with an empty text when it closes. The words are only on the X8's screen:

| Text | On the screen | Seen |
|---|---|---|
| `ERROR 7` | non supported | Opening a 192 kHz float take in POCKET STUDIO |
| `ERROR 33` | no master track | REC in ASMR, MUSIC, VOICE or FIELD with the master track off |
| `CAUTION 12` | No Armed Track | REC in a new POCKET STUDIO project |
| `CONFIRM 1` | The phantom power question | Opening MANUAL with phantom power stored |

## Checks still to do

1. REC PAUSE off, and the recording guide: which states does one press of REC give?
2. Does MARK from the page mark the take?
3. With BAT DETECTOR open: does each bat command give its result?
4. With BAT DETECTOR closed: is a command answered with 0, and does TASCAM's own app still work
   as before?
5. With the page showing the waterfall: does it keep up, do bat calls show, and do the X8's
   screen, sound and CPU figures (Tests tab) stay as they were? Is each detection reported?
6. With `Remote code` on: does TASCAM's app stop controlling the X8, does the page unlock with the
   code, and is the link locked again after a disconnect? Also straight after power-on, before a
   bat screen has been opened.
7. The page's BROWSE: does Delete remove the right file in a folder with many files? On 2026-12-07
   it removed the second of two takes, then the one that was left, on an X8 with B302.
8. Does the page follow a setting changed on the X8, and is the CPU test's log the same as in
   `CPU_TEST.TXT`? The settings and the test from the page worked with B304 on 2026-12-07.
9. B305: does a picture being read affect the sound or a take? Do drags and long presses work? Pictures
   (4 to 9 s with 8 packets for each request) and taps worked on BAT DETECTOR and MANUAL on 2026-12-07.
