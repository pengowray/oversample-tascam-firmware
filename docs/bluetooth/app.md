# Portacapture Control 2.0.0 (Android): how TASCAM's app talks to the AK-BT1

Read on 2026-12-03 from `work/apk/arm64/lib/arm64-v8a/libPortacaptureControl_arm64-v8a.so`
with Ghidra 10.4 (project `work/ghidra-apk`, scripts and raw listings in
`work/apk-tools/`). Static reading only: nothing from the app was run, and
nothing here was tried against an X8.

- Addresses are Ghidra's: the address `readelf` prints plus 0x100000.
- The Bluetooth code is the C++ class `Qt_Control`. It uses Qt 5's
  `QLowEnergyController` and `QLowEnergyService`.
- "The app does X" is read from the app. "The X8 needs X" is not something the
  app can show; those statements cite the firmware notes
  (`messages.md`).

## 1. Finding and connecting

| Step | What the app does | Evidence |
|---|---|---|
| Scan | Bluetooth LE scan only (`start(2)`, `LowEnergyMethod`), 30 000 ms limit | `bleConnect` 0x227574; `mov w1,#0x7530` at 0x2275FC; `mov w1,#0x2` at 0x227804 |
| Pick the device | The device must be Bluetooth LE (`coreConfigurations() & 1`) and its name must equal `Portacapture X8` or `Portacapture X6` exactly. The advertised services are not looked at | `slt_addDevice` 0x227860 |
| Retry | A scan that ends with no match starts again, 5 times at most | `slt_deviceScanFinished` 0x227E08, `retryCounter` set to 5 in `setConnect(1, …)` 0x1E38FC |
| Connect | `createCentral`, `setRemoteAddressType(0)` (public address), `connectToDevice()` | `connectToTargetDongle` 0x2283BC; `mov w1,wzr` at 0x228664 |
| Services | `discoverServices()` on connect. It keeps service `…d701`, calls `discoverDetails()`, and when the details arrive and it meets characteristic `…d704` it calls `openSerialPort()` | `slt_deviceConnected` 0x2286A0, `slt_addLowEnergyService` 0x2288C0, `slt_serviceDetailsDiscovered` 0x229734 |

Pairing, bonding and MTU:

- The app's own code makes no pairing or bonding call. The library does not
  import `QBluetoothLocalDevice` at all (checked in the dynamic symbol table).
- Qt 5's C++ API has no MTU call, and the app's code has none. Qt's Java class
  `QtBluetoothLE` in `classes.dex` contains the names `requestMtu`, `MAX_MTU`
  and `handleOnMtuChanged`, so Qt may ask for a larger MTU by itself. Whether
  and when it does was not read.

## 2. Opening the serial port: `openSerialPort` (0x22A140)

All of this is queued in one function, with no waiting between the steps (Qt
sends the queued operations one after another):

1. Write `01 00` to the client configuration descriptor (0x2902) of **Credits**
   (`…d704`). Call at 0x22A3A0, value bytes at 0x7F55C8.
2. Write `01 00` to the client configuration descriptor of **FIFO** (`…d703`).
   Call at 0x22A4B4, value bytes at 0x7F55E8.
3. Set `txCredits` (object + 0x61) to 0 and `rxCredits` (+ 0x62) to the
   maximum, 0xFE (+ 0x60, set in the constructor at 0x1E3710).
4. Write the single byte `FE` to the Credits characteristic, **with response**
   (`mov w3,wzr` at 0x22A698; mode 0 is `WriteWithResponse`). Log text:
   "CREDITS Write Characterristic : 0xFE".
5. Connect the notification handler `slt_characteristicChange`.

Then it waits. It sends nothing until the X8's adapter sends credits.

### Credits (`slt_characteristicChange` 0x22ADDC, `slt_writeWaitTimeout` 0x22C05C)

| Event | What the app does |
|---|---|
| Notification on Credits | `txCredits += first byte`. Then `setConnect(2, 0)`, which sends the start-up packets the first time (section 4) |
| Notification on FIFO | `rxCredits -= 1`, then the bytes go to the frame reader. After that, if `rxCredits <= 0x7F`: `rxCredits += 0x7F` and the single byte `7F` is written to Credits, with response (`mov w3,wzr` at 0x22B4B8) |
| The app wants to send a packet | If `txCredits` is 0 the packet is **dropped**, not queued (`bleCommandWithCOBS`, test of + 0x61 at the top). Otherwise the frame is added to a send buffer and a 50 ms timer is started if it is not running (`mov w1,#0x32` at 0x227F78) |
| The 50 ms timer fires | The timer is stopped. If `txCredits` is not 0, the whole send buffer goes out in **one write to FIFO, with response** (`mov w3,wzr` at 0x22C1DC), `txCredits -= 1`, and the buffer is emptied |

- One credit is used for each write, however many frames the write holds.
- One credit is counted for each FIFO notification received, however many
  frames it holds.
- Every write (FIFO and Credits) is write with response. The app never uses
  write without response.

## 3. Frames

- A frame is `00`, the packet encoded with COBS, `00`
  (`bleCommandWithCOBS` 0x227F3C and 0x2282DC, `cobs_encode` 0x228010).
- COBS is the standard one: a code byte, then the run of non-zero bytes; code
  0xFF for a full run of 254, with no implied zero after it.
- **A plain packet is 14 bytes when the app sends it** (`mov w2,#0xe` at
  0x227F8C). On the air that is 17 bytes: `00`, 15 COBS bytes, `00`.
- Packets with a payload use the second form, `bleCommandWithCOBS(bytes,
  length)`, reached through `sendEventBle(7, bytes, length)` (0x1E4384;
  7 is `EVENT_BULK`, 6 is `EVENT_CDB`, the plain packet).
- There is no chunking. Frames queued within the 50 ms are joined end to end
  (`00 … 00 00 … 00`) and written in one write. The buffer holds up to 0xFFFF
  bytes. The 13 start-up packets leave as one write of 221 bytes.
- Receiving (`slt_characteristicChange`): wait for `00`; collect non-zero
  bytes (up to 0xFFFD); at the next `00` decode with `cobs_decode` (0x22B6F4)
  and pass the bytes to `receiveCommand` (0x22B878), which calls
  `receiveBleCommand` (0x2206F8). A frame can span notifications.
- The app reads packets by offset and never checks the length, so the X8's
  18-byte plain packets are read as 14-byte ones.

## 4. First packets

`setConnect(2, 0)` (0x1E38FC) runs on every Credits notification. The first
time after the user pressed CONNECT (`init_flag` is 0) it queues these 13
packets, in this order. They are constants at 0x238900 to 0x2389B5. All 13 go
out in one write, 50 ms later.

| # | Bytes (then zeros to 14) | Meaning |
|---|---|---|
| 1 | `44 52 20 42 00` | get transport state |
| 2 | `44 52 20 42 11` | get counter |
| 3 | `44 52 20 42 31` | get remaining time |
| 4 | `44 52 F0 41 32` | get file name |
| 5 | `44 52 20 42 20 10` | get status 0x20, sub-command 0x10 (app name `SMIC12_MODE`) |
| 6 | `44 52 20 42 20 05` | get status 0x20, sub-command 0x05 (battery) |
| 7 | `44 52 20 42 21` | get status 0x21 (`TRACK_PLAY_TR1` to 6) |
| 8 | `44 52 20 42 22` | get status 0x22 (`TRACK_REC_TR1` to 6 and `TRACK_REC_MIX`) |
| 9 | `44 52 20 42 26` | get status 0x26 (play bitmap) |
| 10 | `44 52 20 42 20 13` | get status 0x20, sub-command 0x13 (metronome) |
| 11 | `44 52 00 41 1E` | **class 0x00**, command 0x1E |
| 12 | `44 52 00 41 15` | **class 0x00**, command 0x15 |
| 13 | `44 52 F0 41 00 02` | get device information |

- Packets 11 and 12 use a class byte of 0x00, which the earlier notes did not
  list as a wire class. In the firmware, class 0 case 0x1E sends device
  information and every status, and case 0x15 sends every setting
  (`messages.md`, section 3, "Bulk sends"). So the app asks for both
  dumps this way. That the wire packet reaches those cases is read from the
  two sides separately; it was not traced in the firmware.
- A 14th packet follows from the replies. Each time the X8 reports the open
  app (settings 0x0D04, which the 0x15 dump includes), the app answers with
  `44 52 30 41 0F 73 00 00` (`sendEventBle` call at 0x225B88, constant at
  0x241EC8): settings 0x0F73, value 0, "the app is on a home screen".
- The app sends no protocol or version message. No packet with settings number
  0x0303, 0x0304, 0x0305 or 0x03FF, and no class 0xF0 command 0x21, was found
  in the constants or in the functions read (list in section 9).
- Device information reply (`44 52 F0 20 00 02`, `receiveBleCommand` case at
  about 0x224A00): payload bytes 0 to 15 are the model name as 8-bit text. The
  app compares it with `X6` and `DR-TURBO`; `DR-TURBO` selects the X8
  (`setDevice(0)`). Payload bytes 16 to 19 are two big-endian u16 for the
  firmware version, bytes 20 to 23 two for the CPLD version.

### App to background and back (`onApplicationStateChanged` 0x1E4138)

Only when the firmware version number is above 0x83, or above 0x6D on an X6:

| When | Packets |
|---|---|
| App is suspended | `44 52 00 41 1F` |
| App is active again | `44 52 00 41 20`, then `44 52 00 41 1E`, then `44 52 00 41 15` |

In the firmware, class 0 case 0x1F turns Bluetooth output off and 0x20 turns it
on (`messages.md`, section 2). This answers that note's open question
about who posts 0x1F, 0x20, 0x15 and 0x1E: the phone does.

## 5. Keep-alive

- The app does not answer `44 52 20 22 80`. `receiveBleCommand` handles a
  packet only when its kind byte is 0x20, in all five classes (tests at the top
  of each class branch: 0x10, 0x20, 0x40, 0xF0, 0x30). A kind of 0x22, and the
  refusal kinds 0xA2, 0xA5, 0xA9 and 0xAA, fall through and are ignored.
- The app has no class 0x20 packet with kind 0x41 anywhere. The only class 0x20
  packets it sends are the kind 0x42 gets above.
- `Qt_Control` has one timer, the 50 ms send timer, and no keep-alive timer.
  A kind 0x22 packet raises no signal to the QML, so the QML cannot answer it
  either. The compiled QML was not read for timers of its own.

## 6. Packets from the X8, as the app reads them

### Transport state: `44 52 20 20 00`, byte 5

The app stores the byte as `SHOME_STATUS` and a group as `SHOME_STATUS2`:

| Byte 5 | Group | Meaning (from the app's demo mode in `app_key`) |
|---|---|---|
| 0x10 | 0, stopped | stopped |
| 0x11 | 2, playing | playing |
| 0x12 | 2 | paused (PLAY toggles 0x11 and 0x12) |
| 0x13 | 2 | forward search (`KEY_FFSEARCH` while playing) |
| 0x14 | 2 | backward search (`KEY_REWSEARCH` while playing) |
| 0x15, 0x16 | 2 | not named |
| 0x81 | 1, recording | recording (seen on an X8, 2026-12-07: the counter runs) |
| 0x82 | 1 | record standby (seen on an X8 after the first press of REC with REC PAUSE on) |
| 0x88, 0x89, 0x8A | 1 | the app shows the recording guide's page 1, 2, 3 (`setRecGuide`). Whether the X8 is writing a take in these states is not shown by the app |
| anything else | 0 | |

### Counter: `44 52 20 20 11`

| Offset | Bytes | App name | Meaning |
|---|---|---|---|
| 5 | 1 | not read | |
| 6 | 4 | `COUNT_HOUR`, `_MINUTE`, `_SECOND` | the counter on the home screen, in seconds (`receiveCounterTime` 0x1EC028) |
| 10 | 4 | `FILE_HOUR`, `_MINUTE`, `_SECOND` | the file's length in seconds (`receiveCounterFileTime` 0x1EC6EC) |

The app also shows `REMAIN_FILE…` = the second value less the first, never
below 0. Both are big-endian u32.

### Remaining time: `44 52 20 20 31`

Big-endian u32 seconds at offsets 5 to 8 (`receiveCounterRemainTime` 0x1ECEDC),
shown as `REMAIN_HOUR`, `_MINUTE`, `_SECOND`.

### Meters: `44 52 F0 20 30`

| Packet offset | Payload byte | App name | Content |
|---|---|---|---|
| 6, 7 | | `METER_MIXL`, `METER_MIXR` | level, low 7 bits |
| 10, 11 | | dB label index for MIX L, R | low 7 bits |
| 14 to 19 | 0 to 5 | `METER_IN1` to `METER_IN6` | level in the low 7 bits; bit 7 is overload (`METER_IN1_OL` to `_IN6_OL`) |
| 20 to 25 | 6 to 11 | `METER_TRACK1` to `METER_TRACK6` | level, low 7 bits |
| 26 to 31 | 12 to 17 | dB label index for IN1 to IN6 | low 7 bits |
| 32 to 37 | 18 to 23 | dB label index for TRACK1 to TRACK6 | low 7 bits |

- The overload bits are used only when the firmware version number is 0x6E or
  more, or the device is an X6.
- A track's overload light is copied from the input assigned to it
  (`setMeter` 0x1E4FB8).
- The dB label index (0 to 99) picks a text from `meterdB_list`
  (`getMeterdB` 0x1E7854; table filled at 0x152CC0). For a linked pair the app
  shows the larger index of the two.

| Index | Text | Index | Text | Index | Text |
|---|---|---|---|---|---|
| 0 | `--` | 37, 38 | -18 | 58 to 62 | -9 |
| 1 to 18 | -47 to -30, one step each | 39, 40 | -17 | 63 to 67 | -8 |
| 19 | -30 | 41, 42 | -16 | 68 to 72 | -7 |
| 20 to 26 | -29 to -23, one step each | 43, 44 | -15 | 73 to 77 | -6 |
| 27 | -23 | 45, 46 | -14 | 78 to 82 | -5 |
| 28, 29 | -22 | 47, 48 | -13 | 83 to 87 | -4 |
| 30, 31 | -21 | 49, 50 | -12 | 88 to 92 | -3 |
| 32 to 34 | -20 | 51, 52 | -11 | 93 to 95 | -2 |
| 35, 36 | -19 | 53 to 57 | -10 | 96, 97 | -1 |
| | | | | 98 | -0 |
| | | | | 99 | 0 |

How the level bytes (0 to 99) map to bar length is in the QML, which was not
read.

### Battery: `44 52 20 20 20 05`

Byte 7 is stored as `SHOME_BATTERY`. From a QML fragment in `main.strings`
(line 2814): 0 to 8 is the battery bar in eighths, 9 shows the USB power icon,
10 or more hides the icon. Byte 6 is not read by the app.

### Other status packets (class 0x20, kind 0x20)

| Command | What the app does with it |
|---|---|
| 0x13 | two u32 at 6 and 10: `receiveIOpoint` (IN and OUT points) |
| 0x15 | u16 at 6 and u16 at 8: `receiveBarBeat` (metronome bar and beat) |
| 0x16 | two u32 at 6 and 10: `receivePunchIOpoint` |
| 0x20 sub 0x10 | byte 6: 2 gives `SMIC12_MODE` 0, 1 gives 1, else 2 |
| 0x20 sub 0x11 | byte 6: `SOVERDUB_REDO_UNDO` |
| 0x20 sub 0x12 | bytes 6, 7 signed: `STUNER_DISP_NOTE`, `STUNER_DISP_CENT` |
| 0x20 sub 0x13 | byte 6: `SMETRO_GO`; byte 7 + 1: `SCLICK_LED` |
| 0x20 sub 0x14 | bytes 6, 7: `SPAD_STATUS_IN1`, `SPAD_STATUS_IN2` |
| 0x20 sub 0x19 | byte 6: `SCLICK_LED` |
| 0x21 | bytes 5 to 10: `TRACK_PLAY_TR1` to 6 (a value of 2 is stored as 1) |
| 0x22 | bytes 5 to 11: `TRACK_REC_TR1` to 6 and `TRACK_REC_MIX` (2 stored as 1) |
| 0x23 | bytes 5, 6: `setMark` (the mark pop-up) |
| 0x26 | u32 at 5: `receivePlayBitmapStatus` |
| 0x41 | four u16 from 5: `receiveUpdateFirmVersion` |
| 0x42 | three u16 from 5: `receiveProgress` (update progress) |

Sub-commands of 0x20 other than these are ignored by the app.

### Text

- File name, `44 52 F0 20 32`: payload length is the big-endian u16 at 12. The
  payload is passed to `QString::fromUtf16` as it is, so it is **UTF-16 with
  the low byte first** (the phone's processor is little-endian).
- Caution, `44 52 F0 20 33`: the payload is read as 8-bit text
  (`fromLocal8Bit`).
- Device information model name: 8-bit text.

## 7. Buttons: `Qt_Control::app_key(int key, int value)` (0x1E6758)

The packet is the constant `44 52 10 41 00 00 …` (0x2389B6) with byte 5 set to
the number below. Byte 4 stays 0, so offsets 4 and 5 are a big-endian u16.
Names are the app's `QT_KEY` enum (read from `Qt_Enum::staticMetaObject` at
0x7F3148). App key numbers 5, 6, 7 and 43 equal the X8's own button codes for
PLAY, HOME, REC and MARK in `messages.md`.

| Wire number | App key | App key number |
|---|---|---|
| 0x08 | `KEY_HOME` (also stop) | 6 |
| 0x09 | `KEY_PLAY` | 5 |
| 0x0B | `KEY_REC` | 7 |
| 0x0C | `KEY_FFSEARCH` | 204 |
| 0x0D | `KEY_REWSEARCH` | 206 |
| 0x0E | `KEY_FF` | 4 |
| 0x0F | `KEY_REW` | 3 |
| 0x10 | `KEY_MARK_FWD` | 211 |
| 0x11 | `KEY_MARK_BACK` | 212 |
| 0x12 | `KEY_FFSEARCH_OFF` | 205 |
| 0x13 | `KEY_REWSEARCH_OFF` | 207 |
| 0x14 | `KEY_SEEK`, with the position in seconds as a big-endian u32 at offsets 6 to 9 | 208 |
| 0x18 | `KEY_MARK` | 43 |
| 0x30 | `KEY_JUMP_FWD` | 209 |
| 0x31 | `KEY_JUMP_BACK` | 210 |
| 0x32 | `KEY_PON1` | 200 |
| 0x33 | `KEY_PON2` | 201 |
| 0x34 | `KEY_NORMALIZE` | 214 |
| 0x35 | `KEY_MIXDOWN` | 215 |
| 0x36 | `KEY_REDO_UNDO` | 213 |
| 0x37 | `KEY_PON1_HOLD` | 202 |
| 0x38 | `KEY_PON2_HOLD` | 203 |

Other `QT_KEY` values (`KEY_MENU`, `KEY_UP`, `KEY_DOWN`, `KEY_HOLD`,
`KEY_HEADPHONE`, `KEY_POWER`, `KEY_MICL`, and so on) send nothing.

From the X8, the app reads one class 0x10 packet: `44 52 10 20 08`. If the
transport state is 0x10 it goes to its home screen.

## 8. Settings numbers with the app's names

Read two ways and joined: `sendBleCommandMenu` (0x218B6C),
`sendBleCommandSetting` (0x219474), `sendBleCommandStatusTrack` (0x21B0E4) and
`sendBleCommandStatusCh` (0x21B9A8) map an app enum value to a number when
sending; the class 0x30 branch of `receiveBleCommand` maps a number to an enum
value when receiving. The generated lists are `work/apk-tools/out/sendtab.txt`
and `rxtab.txt` (a few rows of `rxtab.txt` run two cases together; the table
below has them apart). The value is the byte at offset 7 unless noted.

| Number | App name | Note |
|---|---|---|
| 0x0101 | `MREC_RECFORMAT` | app index 2 is sent as 3, 3 as 5 |
| 0x0102 | `MREC_PREREC` | |
| 0x0104 | `MREC_DUALREC` | |
| 0x0106 | `MIO_MSDECODE` | |
| 0x0108 | `SMONO_ST` | |
| 0x0200 | `MREC_INCREMENT` | |
| 0x0201 | `MREC_AUTOREC` | |
| 0x0202 | `MTOOL_PEAKMARK` | |
| 0x0203 | `MTOOL_AUTOMARK` | |
| 0x0208 | `MCAMERA_AUTOTONE` | |
| 0x0209 | `MCAMERA_TONELEVEL` | |
| 0x020C | `MREC_AUTOREC_MODE` | |
| 0x020D, 0x020E, 0x020F | `MREC_AUTOREC_START`, `_END`, `_DELAY` | |
| 0x0400 | `STUNER_CALIB` | u16 at 6 |
| 0x0500 | `SMETRO_OUT` | |
| 0x0501 | `SMETRO_BEAT` | wire value is the app's + 1 |
| 0x0502 | `SMETRO_TEMPO` | |
| 0x0503 | `SMETRO_SOUND` | |
| 0x0504 | `SMETRO_LEVEL` | |
| 0x0505 | `SMETRO_SIGNATURE` | |
| 0x0506 | `SMETRO_DISPLAY` | |
| 0x0507 | `SMETRO_ACCENT` | |
| 0x0508 | `SMETRO_MODE` | |
| 0x0509 | `SMETRO_TAP` | sent only |
| 0x0600 to 0x0603 | `MIO_REVERB`, `_TYPE`, `_SOURCE`, `_LEVEL` | |
| 0x0700 | date and time | u16 year at 6, then bytes 8 to 12 (`setDateTime`) |
| 0x0800 | `MSYS_FILETYPE` | wire value is 1 less the app's |
| 0x0802 | `MSYS_NORESET` | sent only |
| 0x0803 | `MSYS_NORESETSW` | sent only |
| 0x0A00 | `CH_LINK_IN…` | |
| 0x0A02 | `CH_LCF_IN…`, `SFIELD_LOWCUT` | |
| 0x0A04 | `CH_INPUT_IN…` | |
| 0x0B00 | `CH_GAIN_IN1` to `_IN6` | six bytes at 6 to 11 |
| 0x0C02 | `TRACK_PAN_TR…` | track at 7, value at 9, less 20 |
| 0x0C03 | `TRACK_FADER_TR…` | track at 7, value at 9 |
| 0x0C04 | `TRACK_MUTE_TR…` | track at 7, value at 9 |
| 0x0C05 | `SMSDECODE_WIDE` | |
| 0x0C08 | `TRACK_FADER_MIX` | |
| 0x0D00 | `MTOOL_MARKSKIP` | |
| 0x0D01 | `MSYS_XRI` | |
| 0x0D04 | `SHOME_LAUNCHER` (the open app) | |
| 0x0E03 | `SBROWSE_DIVIDE` | sent only |
| 0x0E10 | `MTOOL_STORAGE` | |
| 0x0E20 | `MDISP_AUTOPOWER` | |
| 0x0E22 | `MDISP_BRIGHTNESS` | wire value is the app's + 1 |
| 0x0E23 | `MDISP_BATTERY` | |
| 0x0E25 | `MSYS_FORMAT` | sent only |
| 0x0E26 | `MSYS_INITIALIZE` | sent only |
| 0x0F00 | `MREC_RECGUIDE` | |
| 0x0F01 | `MREC_BITRATE` | |
| 0x0F02 | `MREC_RECPAUSE` | |
| 0x0F03 | `MREC_FILEFORMAT` | |
| 0x0F10 | `MIO_PHANTOM` | wire value is 1 less the app's |
| 0x0F11 | `MIO_SPEAKER` | |
| 0x0F12, 0x0F13 | `MIO_TRIM_MICL`, `MIO_TRIM_MICR` | |
| 0x0F14 | `MIO_PLUGIN` | |
| 0x0F20 | `MDISP_BATTSOURCE` | |
| 0x0F30 | `MCAMERA_OUTPUT` | |
| 0x0F31 | `MCAMERA_OUTLEVEL` | wire value is 10 less the app's |
| 0x0F40 | `MTOOL_BLUETOOTH` | |
| 0x0F43, 0x0F44 | `MTOOL_AUTOMARK_LEVEL`, `_TIME` | |
| 0x0F60 | `MDISP_BACKLIGHT` | |
| 0x0F61 | `MDISP_CONTRAST` | |
| 0x0F62 | `MDISP_INDICATOR` | received only |
| 0x0F63 | `MDISP_POWERSAVE` | |
| 0x0F70, 0x0F71, 0x0F72 | `SPLAY_SPEED`, `SPLAY_KEY`, `SPLAY_KEY_FINE` | |
| 0x0F73 | the app's current screen, sent by `setScreen` (0x1E5660) as `44 52 30 41 0F 73 00 nn`: 0 one of the app's home screens (`SCREEN_LAUNCHER` to `SCREEN_METRONOME_SUB`), 1 `SCREEN_MENU`, 2 `SCREEN_SUBMENU`, 3 `SCREEN_BROWSE`, 4 `SCREEN_PLAY`, 5 `SCREEN_DIVIDE`, 6 `SCREEN_USBSTORAGE`, 7 `SCREEN_INPUT`, 8 `SCREEN_SDCARDREADER`, 9 `SCREEN_PAD`, 10 `SCREEN_TRACK`, 11 `SCREEN_TRACK_EQ`. Received: `receiveBusyMode` | constants at 0x23883C; agrees with `settings.md` ("screen inside the app; 3 is BROWSE") |
| 0x0F76 | `SBROWSE_PLAY` | |
| 0x0F80 | `SPAD_METHOD_IN1`, `_IN2` | input at 7, value at 9 |
| 0x0F81 | `SPAD_ASSIGN_IN1`, `_IN2` | input at 7, value at 9 |
| 0x0F83 | `SPAD_USB_SEL` | |
| 0x0F90 | `STUNER_MODE` | |
| 0x0F91 | `STUNER_NOTE` | wire value is the app's + 0x30 |
| 0x0F92, 0x0F93, 0x0F94 | `STUNER_LEVEL`, `STUNER_OUT`, `STUNER_SOURCE` | |
| 0x0FE0 | `SINPUT_PRESET`, `SINPUT_PRESET_SAVE` | sent only |
| 0x0FE1 | app presets (`setAppPreset`) | received only |
| 0x0FF0 | `CH_PHANTOM_IN3` and up | input at 7, value at 9 |
| 0x0FF1 | `CH_INPUT_IN3` and up (MIC or LINE) | value at 9, inverted |
| 0x0FF2 | `CH_AMP_IN…` (gain LOW or HIGH) | value at 9 |
| 0x0FF3 | `CH_AUTOLEVEL_IN…` | |
| 0x0FF4 | `CH_PHASE_IN…` | |
| 0x0FF5 | `CH_NOISEGATE_IN…` | |
| 0x0FF6 | `CH_LIMITER_IN…` | |
| 0x0FF7 | `CH_EQ_IN…` (EQ on or off) | |
| 0x0FF8 | `SMUSIC_PRESET` | |
| 0x0FF9 | `SFIELD_PRESET` | |
| 0x0FFA | `SSOLO` | |
| 0x0FFB | `CH_EQ_IN…_GAIN…`, `_FREQ…`, `_Q…` | value at 13 |
| 0x0FFC | `SHOME_MODE` | |
| 0x0FFD | `SWEB_MEETING` | |
| 0x0FFE | `SMONITOR_SOLO_SW` at 7, `SMONITOR_SOLO_TRACK` at 9 | |
| 0x0FFF | `SFIELD_BIRD` | |
| 0x2000 | `SAUTO_PUNCH` | |
| 0x2001 | `SMIXDOWN_MODE` | |
| 0x2003 | `SPREROLL` | |
| 0x2005 | `TRACK_EQ_…_TR…` | value at 13 |

Other constant packets in the library (found by scanning for `DR` templates,
`work/apk-tools/out/drscan.txt`): class 0x40 commands 0x10, 0x15, 0x20 (also
with 0x80 at offset 6), 0x21, 0x25, 0x26, 0x40, 0x41, 0x50, 0x51, 0x52, 0x60;
class 0xF0 kind 0x41 commands 0x00 (sub 0, 2, 4), 0x32, 0x37, 0x3B; class 0xF0
kind 0x42 command 0x3A; settings 0x0E30, 0x0F75, 0x0F77 (value 1) and gets of
0x0F82 with values 0 and 1.

## 9. What was read, and what was not

Decompiled and read: `bleConnect`, `slt_addDevice`, `slt_deviceScanFinished`,
`connectToTargetDongle`, `slt_deviceConnected`, `slt_deviceDisconnected`,
`slt_addLowEnergyService`, `getCharacteristicsInfo`,
`slt_serviceDetailsDiscovered`, `openSerialPort`, `slt_characteristicWritten`,
`slt_characteristicChange`, `slt_writeWaitTimeout`, `slt_serviceDescriptorWrite`,
both `bleCommandWithCOBS`, `cobs_encode`, `cobs_decode`, `receiveCommand`,
`sendEventBle`, the constructor, `setConnect`, `onApplicationStateChanged`,
`app_key`, `setMeter`, `getMeterdB`, `receiveCounterTime`,
`receiveCounterFileTime`, `sendBleCommandMenu`. Read in part or by searching
the output: `receiveBleCommand`, `sendBleCommandSetting`,
`sendBleCommandStatus`, `sendBleCommandStatusTrack`, `sendBleCommandStatusCh`,
`requestDateTime`, `setAppVersion`.

`setScreen` was read for its packets only. Not read: `setDemoMode`, the browse and rename functions, the
update functions, and the QML (most of it is compiled; only fragments are in
`main.strings`).

## 10. What this changes in our own code and notes

Against `batchi-chime/x8_bt.js`:

| In `x8_bt.js` | The app |
|---|---|
| Flow control is an option, off unless asked for | Always on. The app cannot send anything until the adapter has given it credits |
| With credits on: grant `0x20`, and again every 16 notifications | First grant `0xFE`; then `0x7F` each time the count of credits left falls to 0x7F or lower |
| It does not count the adapter's credits | One credit is spent for each FIFO write; with none left the app does not write |
| `writeValueWithoutResponse` for FIFO and Credits | Write with response for both |
| One frame for each write | Frames queued within 50 ms go in one write |
| Sends `44 52 20 41 80` when the keep-alive question arrives | Sends nothing |
| Asks for nothing after connecting | Sends the 13 packets of section 4, including the two class 0x00 dump requests |
| `CLASS` has no 0x00 | Class 0x00 commands 0x15, 0x1E, 0x1F, 0x20 are sent by the app |
| Counter: "which of the two is the take's elapsed time is not settled" | Offset 6 is the counter, offset 10 the file's length |
| Meters: levels 6 to 11 and the master bytes are not masked; "which six are inputs and which tracks is not known" | Payload 0 to 5 are inputs 1 to 6 (bit 7 overload), 6 to 11 tracks 1 to 6; every level is masked with 0x7F; payload 12 to 23 and offsets 10, 11 are dB label indexes |
| `TRANSPORT` calls 0x88, 0x89, 0x8A "recording" | The app shows the recording guide's pages 1, 2, 3 for them, in the same group as 0x81 and 0x82. Not settled whether a take is being written. 0x13 and 0x14 (searching) are missing from the table |
| Device filter also accepts a name starting `TASCAM` | Only the exact names `Portacapture X8` and `Portacapture X6` |

Confirmed in `x8_bt.js`: the UUIDs; `00` + COBS + `00`; 14-byte packets;
`BUTTON` (HOME 0x08, PLAY 0x09, REC 0x0B, MARK 0x18); the file name request
`44 52 F0 41 32`; UTF-16 low byte first; remaining time as a u32 at offset 5;
credits descriptor before the FIFO descriptor.

Against `docs/BLUETOOTH.md`:

- "Which one the AK-BT1 expects is not known": the app uses flow control, and
  nothing else.
- "Whether it sends them all when a phone connects is not known, so a phone
  should ask": the app asks, with `44 52 00 41 1E` and `44 52 00 41 15`.
- The class table has no class 0x00.
- "Any class 0x20 packet from the phone restarts its timer" may be true of the
  firmware, but the app sends no class 0x20 packet after its start-up gets and
  never answers the question.
- "Not known yet: … which of the counter's two values is the take's elapsed
  time, and which status packet is the battery": offset 6 is the counter;
  the battery is status 0x20 sub-command 0x05, byte 7.
- "0x12 paused (a guess)": the app's demo mode agrees.
- "The remote code is not used: the Bluetooth link has its own pairing": the
  app makes no pairing or bonding call and picks the X8 by name alone. Nothing
  read here shows that the link is paired. If it is not, any phone in range
  that connects first can send the bat messages.
- The settings table can take the app's names from section 8. No row of the
  docs' table disagrees with the app. For 0x0FF0 the app adds the wire byte to
  `CH_PHANTOM_IN3`, which fits "input 0 to 3" meaning inputs 3 to 6.

## Not settled

- Whether Qt's Java layer asks for a larger MTU, and what the adapter's
  security settings make Android do about pairing. The app's own code does
  neither.
- What the X8 does when its keep-alive question gets no answer. The app gives
  none, so either the X8 does not drop the link or something else from the app
  counts as an answer.
- That a wire packet with class 0x00 reaches the firmware's class 0 cases
  (0x15, 0x1E, 0x1F, 0x20). The app's behaviour says so; the firmware path was
  not re-read.
- Whether the adapter counts a credit for each write, each notification or
  each frame. The app counts one for each write and each notification.
- The firmware version number's scale (`fw_ver` is compared with 0x6D, 0x6E
  and 0x83; 110 and 131 would be versions 1.10 and 1.31).
- `connect_mode` values: `setConnect(1, …)` starts a scan, `(2, 0)` is "serial
  port open", `(0, 0)` is called when device information arrives, `(0, 1)` on
  disconnect, 3 is demo mode. The exact meanings were not traced into the QML.
- The meaning of counter byte 5, of status 0x24, and of the status 0x20
  sub-commands the app ignores.
- How level bytes map to bar lengths, and the battery scale beyond what the
  one QML fragment shows.
- Caution text is read as 8-bit text by the app, while the firmware sends
  UTF-16 when its `state + 0x8BC` is 5 or more. What sets that value is still
  unknown; the app sends nothing that looks like it.
- Everything in section 8 comes from the app's enum names. The value
  transforms (+ 1, 1 less, and so on) were read for the menu items only.
