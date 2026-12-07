# Class '0' remote messages by X8 menu (stock firmware 2.03)

Written 2026-12-03. This names the 146 class '0' message numbers that
`FUN_80d96f68` handles (`messages.md`, section 4), one row
for each number. Nothing here was run on the unit or against the Portacapture
Control app.

## How the names were found

- **Range tables.** Every menu page has a table of 12-byte entries in RAM
  (maximum at + 2, minimum at + 4). The system task `FUN_80dbe324` limits each
  set value to one entry before it stores it. The entries were read from
  `work/ram/sdram-81900000.bin`. The option count of an entry, compared with
  the option lists in the reference manual (`PortacaptureX8_RM_RevH.pdf`,
  section 15-13), names most settings.
  The ranges are those of the start-up image. Page code can rewrite a
  maximum while the unit runs (`FUN_80df8be6` does for the SYSTEM page).
- **Defaults.** `FUN_80da7794` writes the default of every settings byte. They
  were compared with the defaults the manual marks.
- **Value tables in the image** (`work/v203-app.bin`), where the stored byte is
  not the menu index.
- **Earlier notes**: `docs/HOMEBREW.md`, `backlight.md`, `phantom.md`,
  `launcher.md`, `audio.md`, `recording.md`.
- **The Qt side.** `FUN_80d8c488` handles packets that reach the screens. A
  message with no case there has no item on the X8's screens ("no screen case"
  in the tables). These look like leftovers from TASCAM's older recorders.

Range tables used:

| Accessor | Table | Page |
|---|---|---|
| `FUN_80dee4f8(n)` | 0x81969224 | I/O, POWER/DISPLAY, tuner, metronome, others |
| `FUN_80ded2a4(t, n)` | 0x81968F24, two tables of 9 | REC SETTINGS |
| `FUN_80dede48(t, n)` | 0x81968C60, two tables of 7 | TIME FILE INCREMENT, AUTO REC, marks |
| `FUN_80dee0c2(n)` | 0x81917B18 | AUTO REC sub-items |
| `FUN_80df839e(n)` | 0x81917BAC | AUTO TONE |
| `FUN_80df86fc(n)` | 0x81922BD8 | REVERB, MUSIC and FIELD presets |
| `FUN_80df9934(n)` | 0x81922440 | FILE NAME |
| `FUN_80df870c(t, n)` | 0x8196A20C, two tables of 12 | SYSTEM, app, mark type |
| `FUN_80df9f50(n)` | 0x819688A4 | playback |
| `FUN_80ddf6d8(track x 7 + n)` | 0x81923190 | INPUT SETTINGS, 7 entries for each of 8 tracks |
| `FUN_80dfa278(n)` | 0x81927F90 | MIXER (HOMEBREW) |

Where an accessor takes `t`, table 1 is used when settings + 0x215 is 0 and
table 0 otherwise.

## How to read the tables

- **Value** is the number on the wire in argument 1 (offset 6) unless the row
  names other arguments. A set value outside the range is limited to the
  range, not refused, unless the row says so.
- **Offset** is in the settings record.
- **Set allowed** uses the letters of `messages.md`: S recorder
  stopped, I `FUN_80ddaf40()` is 1, P `FUN_80d6c704()` is 0, D settings + 0x215
  is not 0. "Any" means the handler tests nothing. While the worker task is
  busy every set except 0xD04 and 0xF73 is dropped.
- **Confidence** is one of:
  - **confirmed**: the code ties the message to the function (a string, a
    value table, or an earlier note that read the code that uses the byte).
  - **matched**: the range, option count and default fit one manual item.
  - **guess**: the shape of the code only.
  - **none**: no name.
- Track numbers run from 0. In per-track messages the X8 adds 0x40 to the
  track number in its replies when the track is stereo linked, and accepts a
  track number with 0x40 added.

## The messages a remote page most needs

| Control | Message | Values |
|---|---|---|
| App choice | 0x0D04 | 0 LAUNCHER, 1 ASMR, 2 MANUAL, 3 MUSIC, 4 VOICE, 5 FIELD, 6 PODCAST, 7 TUNER, 8 METRONOME, 9 POCKET STUDIO |
| Input gain for each track | 0x0B00 | six bytes at offsets 6 to 11, tracks 1 to 6, in 0.5 dB steps: 0 to 72 on inputs 1-2, 0 to 70 on inputs 3 to 6, 0 to 76 on EXT IN. A get returns 0x0B01 with each track's maximum, then 0x0B00, 8 bytes each |
| GAIN LOW or HIGH | 0x0FF2 | argument 1 input 0 to 5, argument 2: 0 LOW, 1 HIGH |
| Input select | 0x0A04 | argument 1 track, argument 2: 1 INPUT 1-2, 2 INPUT 3-4, 3 INPUT 5-6, 4 EXT IN, 5 USB. Stopped only |
| MIC or LINE, inputs 3 to 6 | 0x0FF1 | argument 1 input 0 to 3, argument 2: 0 LINE, 1 MIC |
| Phantom power, inputs 3 to 6 | 0x0FF0 | argument 1 input 0 to 3, argument 2: 0 off, 1 on (`phantom.md` has the prompt) |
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
| Record, stop, play | class 0x10 buttons | not class '0' (`messages.md`, section 5) |

## REC SETTINGS

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0100 | FILE FORMAT with BIT DEPTH / BIT RATE, as one index | 0 WAV 16 bit, 1 WAV 24 bit, 2 WAV 32-bit float, 3 MP3 128 kbps, 4 MP3 192, 5 MP3 256, 6 MP3 320. Sent by the X8 only; a set or get is ignored | + 0x188 holds the code 0, 1, 2, 14, 16, 18, 19 | no set | confirmed | sender `FUN_80d9ca10` looks + 0x188 up in the 7-byte table at 0x80DED368; `FUN_80dc4174` writes + 0x188 from that table with index + 0x1FE (WAV) or + 0x1FF + 3 (MP3) |
| 0x0101 | SAMPLE | 0 44.1 kHz, 1 48 kHz, 2 88.2, 3 96 kHz, 4 176.4, 5 192 kHz. The screen lists 0, 1, 3, 5 | + 0x189 | P, D, S, I. 2 or more is refused in app 9, with DUAL REC MP3 on, and while POWER SAVE MODE is on (caution 0x1F) | confirmed | `recording.md`; REC table entry 0 (0 to 5); `FUN_80d8c488` turns 3 into list row 2 and 5 into row 3; `FUN_80d96cfc` |
| 0x0F03 | FILE FORMAT | 0 WAV, 1 MP3. A get is answered with three packets: 0xF03 twice, then 0xF01 | + 0x197 | any; 1 is refused while DUAL REC is on (pop-up 0x12) | confirmed | `FUN_80dc571a`: REC table entry 4 (0 to 1), then sets + 0x188 from the WAV or MP3 index; default 0 |
| 0x0F01 | BIT DEPTH / BIT RATE | with FILE FORMAT WAV: 0 16 bit, 1 24 bit, 2 32-bit float. With MP3: 0 128, 1 192, 2 256, 3 320 kbps | + 0x1FE (WAV), + 0x1FF (MP3) | any; 2 and 5 are refused with DUAL REC FLOAT on | confirmed | `FUN_80dc5776`: REC table entry 1 (0 to 2) or 2 (0 to 3); defaults 1 and 3 are the manual's 24 bit and 320 kbps |
| 0x0F02 | REC PAUSE | 0 OFF, 1 ON. Stored inverted: + 0x194 is 0 when ON | + 0x194 | any | confirmed | `FUN_80dc56a4` stores 1 less the value; HOMEBREW line 877 has + 0x194 = 0 as REC PAUSE on; default 1 is the manual's OFF. Turning it OFF also sets AUTO REC and PRE REC to OFF |
| 0x0201 | AUTO REC | 0 OFF, 1 ON | + 0x1BC | P, S, I. Turning it on while the self-timer is set posts 0x103 = 0 and shows pop-up 0x13 | matched | `FUN_80dc44cc`: range 0 to 1, default 0; turning it on turns REC PAUSE on; + 0x1BD to + 0x1C0 after it are the four AUTO REC sub-items |
| 0x020D | AUTO REC START LEVEL | 0 OFF, 1 -6 dB, 2 -12 dB, 3 -24 dB, 4 -48 dB. Stored as 0, 6, 12, 24, 48 | + 0x1BE | P, S, I | matched | table at 0x80DEE440 is 0, 6, 12, 24, 48; default 12 is the manual's -12 dB |
| 0x020E | AUTO REC END LEVEL | as 0x020D | + 0x1BF | P, S, I | matched | same table; default 48 is the manual's -48 dB |
| 0x020F | AUTO REC END DELAY | 0 to 4 for 1 to 5 seconds. Stored as 1 to 5 | + 0x1C0 | P, S, I | matched | table at 0x80DEE454 is 1 to 5; default 5 is the manual's 5 sec |
| 0x020C | AUTO REC END MODE | 0 SAME FILE, 1 NEW FILE | + 0x1BD | P, S, I | matched | range 0 to 1, default 0, between AUTO REC and START LEVEL |
| 0x0104 | DUAL REC | 0 OFF, 1 MP3, 2 FLOAT | + 0x215 (3 off, 1 on) and + 0x1D6 (1 for FLOAT) | P, D, S, I. 1 needs a WAV format and a rate of 48 kHz or less; 2 needs 16 or 24 bit | confirmed | `FUN_80dc42e4`, `FUN_80d96dd8`, HOMEBREW |
| 0x0102 | PRE REC | 0 OFF, 1 ON | + 0x18B | P, D, S, I | matched | `FUN_80dc4286`: REC table entry 5 (0 to 1), default 0; turning it on turns REC PAUSE on, as the manual's PRE REC needs recording standby. The other two-option items of the page are accounted for |
| 0x0200 | TIME FILE INCREMENT | 0 OFF, 1 5 min, 2 10 min, 3 15 min, 4 30 min, 5 60 min | + 0x18A | P, D, S, I | matched | range 0 to 5 (six options), default 0 |
| 0x0108 | Type of mix file (the MIXER screen's icon) | 0 MONO, 1 STEREO | + 0x269 | D, and recorder state 0, 9, 10 or 11 | matched | REC table entry 8 (0 to 1), default 1; HOMEBREW: + 0x269 = 1 selects the stereo master; `FUN_80dc4412` moves the master's track bits |
| 0x0103 | self-timer (no item in the manual) | 0 off, 1 5 s, 2 10 s | + 0x18E | S | confirmed | `recording.md` (recorder state 8); no screen case; the number was not found in `FUN_80dbe324`, so the store was not read |
| 0x0105 | Guess: the MP3 bit rate of the DUAL REC file | get replies 1 to 7 for stored codes 19, 18, 16, 14, 12, 10, 6 (320, 256, 192, 128 kbps and three lower), 0 for any other | + 0x1D4 | P, D, S, I | guess | `FUN_80d9cbb0`; the codes are the MP3 codes of + 0x188; default 19; `FUN_80dae4ec` (remaining time) reads it; no screen case |
| 0x0000 | Guess: multitrack (MTR) mode | get replies 1 when + 0x215 is 0, else 0 | + 0x215 | S | guess | `FUN_80d9c9b8`; class 0x40 command 0x14 names the folder "MTR" when + 0x215 is 0 and "SOUND" otherwise. What a set does was not read |
| 0x0205 | | 0 or 1; acts only when + 0x215 is 0 | + 0x240 | + 0x215 is 0, and S | none | no screen case; 0x2000 and 0x2006 use the same byte |
| 0x020B | | set only | not found | P, S, I | none | the number was not found in `FUN_80dbe324`; no screen case |

## I/O SETTINGS and CAMERA SETTINGS

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0F10 | PHANTOM (voltage) | 0 is 48 V, 1 is 24 V | + 0x1DD | P; I or not stopped | confirmed | HOMEBREW, `phantom.md` |
| 0x0F12 | MIC TRIM, MIC L | 0 to 6 for -3 dB to 3 dB | + 0x263 | any | confirmed | HOMEBREW; settings table entry 5; default 3. L before R is by order only |
| 0x0F13 | MIC TRIM, MIC R | as 0x0F12 | + 0x264 | any | confirmed | settings table entry 6 |
| 0x0F11 | SPEAKER | 0 OFF, 1 ON | + 0x1BB | any | confirmed | notes; settings table entry 4 |
| 0x0106 | MS DECODE | 0 OFF, 1 TRACK 1-2, 2 TRACK 3-4, 3 TRACK 5-6 | + 0x218 | S | confirmed | HOMEBREW; REC table entry 7 (0 to 3) |
| 0x0600 | REVERB | 0 OFF, 1 ON | + 0x11 | any | matched | `FUN_80df86fc` entry 0 (0 to 1), default 0 |
| 0x0601 | REVERB TYPE | 0 to 5: LARGE HALL, SMALL HALL, ROOM, STUDIO, PLATE 1, PLATE 2 (the manual's order) | + 0x1E0 | any | matched | entry 1 (0 to 5, six types), default 0 |
| 0x0602 | REVERB SOURCE | 0 TRACK 1-2, 1 TRACK 3-4, 2 TRACK 5-6, 3 MIX | + 0x266 | any | matched | entry 2 (0 to 3), default 3 is the manual's MIX |
| 0x0603 | REVERB LEVEL | 0 to 100 | + 0x1E2 | any | matched | entry 3 (0 to 100). The firmware's default is 70; the manual says 50 |
| 0x0F30 | CAMERA SETTINGS, OUTPUT | 0 LINE, 1 CAMERA | + 0x252 | any | matched | settings table entry 7 (0 to 1), default 0, next to 0xF31; sets register 8 mask 4 (`FUN_80da947e`) |
| 0x0F31 | CAMERA SETTINGS, OUTPUT LEVEL | 0 to 10 for 0 dB to -10 dB | + 0x253 | any | confirmed | `audio.md`: the output gain is 10^(-v/20) with v from + 0x253; settings table entry 8 (0 to 10) |
| 0x0208 | AUTO TONE | 0 OFF, 1 HEAD, 2 HEAD + TAIL | + 0x244 | P, S, I | matched | `FUN_80dc457e`: `FUN_80df839e` entry 3 (0 to 2), default 0 |
| 0x0209 | AUTO TONE LEVEL | 0 -12 dB, 1 -18 dB, 2 -24 dB, 3 -30 dB, 4 -36 dB | + 0x246 | S | matched | `FUN_80df839e` entry 1 (0 to 4), default 1 is the manual's -18 dB |

## OTHER SETTINGS

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0202 | PEAK MARK | 0 OFF, 1 ON | + 0x1C7 | P, S, I | matched | marks table, last entry (0 to 1), default 0 |
| 0x0203 | AUTO MARK | 0 OFF, 1 LEVEL, 2 TIME | + 0x1C4 | P, S, I | matched | `FUN_80dc452a`: range 0 to 2, default 0; `FUN_80dd321c` compares a meter with + 0x1C5 when this is 1 |
| 0x0F43 | AUTO MARK LEVEL | 0 -6 dB, 1 -12 dB, 2 -24 dB, 3 -48 dB. Stored as 6, 12, 24, 48 | + 0x1C5 | any | matched | table at 0x80DEDEF0 is 6, 12, 24, 48; default 12 |
| 0x0F44 | AUTO MARK TIME | 0 5 min, 1 10 min, 2 15 min, 3 30 min, 4 60 min. Stored as 1 to 5 | + 0x1C6 | any | matched | range 0 to 4; default 5 is the manual's 60 min |
| 0x0F40 | BLUETOOTH | 0 OFF, 1 REMOTE CONTROL, 2 TIMECODE | + 0x262 | any | matched | `link.md`; settings table entry 9 (0 to 2), default 0 |
| 0x0F41 | TIMECODE screen, CONNECT | 1 searches and pairs or connects, 0 disconnects. A 1 that cannot start is put back to 0 | + 0x267 | any | confirmed | `FUN_80de96d8` logs "startTcsFindDevice" with "Connect" or "Paring"; `FUN_80de965c` for 0 |
| 0x0F42 | Guess: TIMECODE screen, FORGET | 0 or 1 | + 0x268 | any | guess | the handler first calls `FUN_80de97f0`, which clears the timecode state |
| 0x0F46 | Guess: a timecode value | get only, u32 at offsets 6 to 9 | timecode driver + 0xC | no set | guess | `FUN_80de9996`; same driver block as 0xF41 |
| 0x0F47 | Guess: a timecode state byte | get only | timecode driver + 0x14 | no set | guess | `FUN_80de998e` |
| 0x0F48 | | set only, 0 or 1 | timecode driver + 0x834 | any | none | `FUN_80de9946`; no screen case |
| 0x0F45 | | ignored | | | none | |

SD CARD READER has no class '0' message here.

## SYSTEM

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0D01 | XRI | 0 OFF, 1 ON. The range entry allows 2 | + 0x1DF | any | matched | default 1 is the manual's ON; HOMEBREW: the XRI text is empty when + 0x1DF is 0 |
| 0x0700 | DATE / TIME | year at offset 6 as a full year, then five bytes at 8 to 12. Guess: month, day, hour, minute, second | clock | P, S, I | matched | worker jobs 0x4B and 0x4C; the manual's yyyy / mm / dd HH : MM : SS |
| 0x0800 | FILE NAME, TYPE | 0 or 1. Guess: 0 WORD, 1 DATE | + 0x1C8 | P, S, I | matched | `FUN_80df9934` entry 0 (0 to 1); the same table has an entry of 0 to 95, which fits the characters of WORD EDIT; default 1 with the manual's default DATE |
| 0x0E02 | FILE NAME, WORD EDIT | up to 6 characters at offsets 6 to 11 | + 0x1CA | P, S, I | matched | the defaults copy "TASCAM" (0x817EF1BC) there, the manual's default word. Class 0xF0 command 0x3A sets the same text with up to 9 characters |
| 0x0802 | Guess: the file number counter | low 16 bits of a u32 | + 0x14 | P, S, I | guess | default 1; a USER SETTINGS load keeps + 0x14 (HOMEBREW line 4923); no screen case |
| 0x0803 | Guess: FILE No. RESET | 0 or 1 | + 0x1C | any | guess | default 0; 0xE25 and class 0x40 command 0x52 need it to be 1 |
| 0x0D02 | LANGUAGE | 0 to 9. Which number is which language was not read | + 0x24C | any | matched | SYSTEM table entry 5 (0 to 9 in the image), default 0; a change rebuilds the screens; the Qt side reorders 6, 7 and 9. The manual lists nine languages. `FUN_80df8be6` rewrites a maximum in this table to 6 or 7 when the page opens, so the range on a running unit may differ |
| 0x0E00 | Guess: MEDIA FORMAT | 1 or 2. Guess: QUICK FORMAT and ERASE FORMAT | worker job 0x24 | P, S, I | guess | two values, as the manual's two formats; the job was not read |
| 0x0E03 | | set only | worker job 0x25 | P, S, I | none | the job was not read. INITIALIZE is one candidate |
| 0x0E25 | | set only | worker job 0x4A | P, S, I, a card, and + 0x1C = 1 | none | |
| 0x0E26 | | set only, takes an app number | worker job 0x16 | P, S, I | none | |

## POWER / DISPLAY

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0E20 | AUTO POWER SAVE | 0 OFF, 1 ON. Stored as 0 or 1800 seconds | + 0x24 | P, S, I | confirmed | `backlight.md`; table at 0x80DEF188 |
| 0x0E23 | BATTERY | 0 ALKALI, 1 Ni-MH, 2 LITHIUM | + 0x1D8 | P, S, I | matched | settings table entry 1 (0 to 2), default 0; HOMEBREW line 5075 |
| 0x0F20 | POWER SOURCE SELECT | 0 BATTERY, 1 AUTO | + 0x1D9 | any | confirmed | HOMEBREW (lines 5093 to 5149); default 1 |
| 0x0F63 | POWER SAVE MODE | 0 off, 1 on; argument 2 not 0 asks first | + 0x26A | any | confirmed | `backlight.md` |
| 0x0F60 | BACKLIGHT | 0 OFF, 1 5 sec, 2 10 sec, 3 15 sec, 4 30 sec, 5 ALWAYS | + 0x26 | any | confirmed | `backlight.md`; table at 0x80DEF18C |
| 0x0E22 | BRIGHTNESS | 1 LOW, 2 MID, 3 HIGH | + 0x21 | P; I or not stopped | confirmed | `backlight.md` |
| 0x0F62 | INDICATORS | 0 ALL ON, 1 PEAK LED OFF, 2 REC LED OFF, 3 ALL OFF (the manual's order) | + 0x250 | any | matched | settings table entry 0x12 (0 to 3), default 0; HOMEBREW line 5081 calls + 0x250 the indicators |
| 0x0F61 | CONTRAST | 0 to 20 | + 0x20 | any; refused while POWER SAVE MODE is on (caution 0x1F) | confirmed | `backlight.md` |

## INPUT SETTINGS and INPUT SELECT

Argument 1 is the track or input, argument 2 the value. A set on a linked track
is copied to the other track of the pair unless the row says otherwise.

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0A04 | INPUT SELECT | track 0 to 7; 1 INPUT 1-2, 2 INPUT 3-4, 3 INPUT 5-6, 4 EXT IN, 5 USB. The value is stored as it is, in both tracks of the pair (track and track + 1 from the even number). The handler also updates the input-to-track map at + 0x136 and removes the pair from the inputs it had. What 0 and 6 select was not read | track block + 0 | S | confirmed | 0xA04 case of `FUN_80dbe324`; HOMEBREW (line 4376) for the five codes; input table entry 0 allows 0 to 6 |
| 0x0B00 | GAIN (the input level) | set: six bytes at offsets 6 to 11, one for each of tracks 1 to 6, in 0.5 dB steps. Limit by the track's source: 72 on INPUT 1-2, 70 on INPUT 3-4 and 5-6, 76 on EXT IN. A track with AUTO GAIN on is skipped. Get: packet 0xB01 with each track's limit, then packet 0xB00 with the levels, each with 8 bytes at offsets 6 to 13 (tracks 1 to 8) | + 0x170 (inputs 1-2), + 0x174 and + 0x178 (inputs 3-4, MIC and LINE kept apart), + 0x17C and + 0x180 (inputs 5-6), + 0x184 (EXT IN), u16 for each input | P; needs I, or not stopped, or overdub on | confirmed | 0xB00 case of `FUN_80dbe324`; `FUN_80d9d1cc`; the manual's 0 to 36, 0 to 35 and 0 to 38 dB in 0.5 dB steps |
| 0x0FF2 | GAIN LOW / HIGH | input 0 to 5; 0 LOW, 1 HIGH | + 0x25C + input | any | confirmed | `FUN_80dc592c`; HOMEBREW's INPUT GAIN from the XRI text |
| 0x0A00 | STEREO LINK | track 0 to 5; 0 OFF, 1 ON | track block + 0xA | recorder state 0, 9, 10 or 11, and I | matched | `FUN_80dc45e0`: input table entry 1 (0 to 1), default 0, written to both tracks of the pair; every other per-track handler tests this byte before copying to the pair |
| 0x0FF1 | INPUT (MIC or LINE), inputs 3 to 6 | input 0 to 3; 0 LINE, 1 MIC | + 0x258 + input | any | confirmed | `phantom.md`, HOMEBREW line 5014 |
| 0x0FF0 | PHANTOM, inputs 3 to 6 | input 0 to 3; 0 off, 1 on; 0xFF starts the prompt | + 0x254 + input | see `phantom.md` | confirmed | `phantom.md` |
| 0x0FF3 | AUTO GAIN | track 0 to 7; 0 OFF, 1 ON | track block + 4 | any | confirmed | `FUN_80dc59ac`; HOMEBREW's AUTO_LEVEL |
| 0x0A02 | LOW CUT | track 0 to 7; 0 OFF, 1 40 Hz, 2 80 Hz, 3 120 Hz, 4 220 Hz; argument 3 is 0 for a normal set. Argument 3 = 1 or 2 changes only the app's saved copy; its purpose was not read | track block + 5 | P; I or not stopped | matched | `FUN_80dc4fe0`: input table entry 3 (0 to 4, five options), default 0 |
| 0x0FF5 | NOISE GATE | track 0 to 7; 0 OFF, 1 LOW, 2 MID, 3 HIGH | track block + 0xD | any | matched | `FUN_80dc5bac` limits to 3 (four options), default 0 |
| 0x0A03 | LIMITER / COMP | track 0 to 7; 0 OFF, 1 LIMITER, 2 COMPRESSOR | track block + 6 | P; I or not stopped | matched | `FUN_80dc5324`: input table entry 4 (0 to 2, three options), default 0 |
| 0x0FF6 | LIMITER / COMP, second number | as 0x0A03. The reply to a get carries the number 0xFF5 | track block + 6 | any | matched | the system task sends 0xFF6 to the same `FUN_80dc5324`; `FUN_80d9eb6c` writes 0xFF5 |
| 0x0FF7 | EQ (preset) | track 0 to 7; 0 OFF, 1 VOICE, 2 GUITAR, 3 LOUD, 4 VOCAL, 5 MANUAL | track block + 0xE | any | matched | `FUN_80dc5d20` limits to 5 (six options), default 0 |
| 0x0FFB | EQ, MANUAL bands | track 0 to 5, band 0 to 4, part 0 to 2, value (frequency index, gain 0 to 24 for -12 to 12 dB, Q index) | + 0x40 + track x 0x20 + band x 4 + part | any | confirmed | HOMEBREW (the `.bin` table) |
| 0x0FF4 | PHASE INVERT | track 0 to 7; 0 OFF, 1 ON. Not copied to the linked track | track block + 0xC | any | matched | `FUN_80dc5aec` limits to 1; the last two-option item of INPUT SETTINGS; default 0 |
| 0x0FFE | SOLO | argument 1: 0 off, 1 on; argument 2: the track. The reply has the soloed track at offset 8 | + 0x23E | any | confirmed | HOMEBREW |
| 0x0FFA | SOLO, the soloed track | 0 to 9 | ITCM 0x2A2D5 | any | confirmed | HOMEBREW (mixer range entry 0x1A) |
| 0x0FE0 | Guess: PRESET SAVE and PRESET LOAD of INPUT SETTINGS | three arguments below 3, 7 and 3. Guess: preset, track, action | several | any | guess | three presets as in the V1.30 addendum; the handler copies a track's input settings; no screen case |
| 0x0A80 | all tracks' input settings in one reply | get only; the reply is class 0xF0 command 0x31 with 0x90 bytes | | no set | confirmed | `FUN_80d9d5dc` |
| 0x0A01 | | track 0 to 7; 0 to 300 | track block + 2 (u16) | any | none | input table entry 2 (0 to 300), default 0; copied to the pair when linked; no screen case |

## MIXER

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0C03 | LEVEL | track 0 to 5; 0 to 127, 97 is the default 0 dB | mixer entry + 0 | any | confirmed | HOMEBREW |
| 0x0C02 | PAN | track 0 to 5; 0 L20, 20 C, 40 R20 | mixer entry + 1 | any | confirmed | HOMEBREW |
| 0x0C04 | out of the mix (used in PODCAST only) | track 0 to 5; 0 or 1 | mixer entry + 3 | any | confirmed | HOMEBREW |
| 0x0C05 | MS DECODE, WIDE | 0 to 100, default 50 | + 0x219 | any | confirmed | HOMEBREW |
| 0x0C08 | master level | 0 to 127 | + 0x23C | any | confirmed | HOMEBREW |
| 0x0C06 | | 0 to 100, stored only | + 0x21A | any | none | HOMEBREW: no code reads it; no screen case |

## Launcher and apps

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0D04 | open app | 0 LAUNCHER, 1 ASMR, 2 MANUAL, 3 MUSIC, 4 VOICE, 5 FIELD, 6 PODCAST, 7 TUNER, 8 METRONOME, 9 POCKET STUDIO, 10 and 11 the tuner and metronome inside POCKET STUDIO | + 0x214 | any; kept and replayed while the worker is busy | confirmed | `launcher.md`; SYSTEM table entry 11 (0 to 11) |
| 0x0F73 | screen inside the app | screen number; 3 is BROWSE | | any | confirmed | HOMEBREW line 4534 |
| 0x0FE1 | USER SETTINGS | argument 1 low byte: slot; argument 3 selects the action. Guess: 0 save (job 0x52), 1 load, 2 delete (job 0x54) | | any | confirmed | `launcher.md`, HOMEBREW line 5551; the action numbers are a guess |
| 0x0FF8 | MUSIC app preset | 0 to 9 | + 0x1E4 | any | matched | `launcher.md` (medium); `FUN_80df86fc` entry 4 |
| 0x0FF9 | FIELD app preset | 0 to 7; `launcher.md` has 0 none, 1 CITY, 2 NATURE, 3 VEHICLE, 4 BIRD | + 0x1E5 | any | matched | `launcher.md` (medium); entry 5 |
| 0x0F00 | Guess: MANUAL's recording guide | 0 off, 1 on | + 0x196 | any | guess | `recording.md`: REC from stop enters transports 9 to 11 when + 0x196 is 1; default 1; the screen item was not found |
| 0x0FFD | USB MIX MINUS (PODCAST), very likely | 0 to 8, bits; 4 sets it in PODCAST | + 0x216 | any | matched | TASCAM's app calls it `SWEB_MEETING`. HOMEBREW: bit 0 VOICE, bit 1 MUSIC, bit 2 PODCAST. With it on, REVERB SOURCE moved off MIX on an X8 (2026-12-07), as the V1.30 addendum says USB MIX MINUS does. Saved at 0x0A of the take's `.bin` |

## METRONOME

Apps 9 to 11 keep their own copy at settings + 0xAE8; the others use + 0x1A4.

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0500 | START / STOP | 0 stopped, 1 running; a set toggles when the value differs | click player | any | confirmed | `FUN_80ddb32c` starts and stops the click player |
| 0x0502 | TEMPO | 20 to 250 | + 0x1A4 | any | confirmed | HOMEBREW |
| 0x0501 | BEAT | 1 to 9 | + 0x1A8 | any | confirmed | HOMEBREW |
| 0x0503 | SOUND | 0 CLICK, 1 STICK, 2 BELL | + 0x1AC | any | confirmed | HOMEBREW |
| 0x0504 | LEVEL | 0 to 100 | + 0x1AA | any | confirmed | HOMEBREW |
| 0x0505 | signature | 0 to 47; 27 is 4/4 | + 0x1AE | any | confirmed | HOMEBREW |
| 0x0506 | bar display | 0 or 1 | + 0x1AD bit 0 | any | confirmed | HOMEBREW |
| 0x0507 | ACCENT | 0 or 1 | + 0x1AD bit 1 | any | confirmed | HOMEBREW |
| 0x0508 | CLICK | 0 OFF, 1 REC, 2 REC&PLAY | + 0x1AD bits 2 and 3 | any | confirmed | HOMEBREW |
| 0x0509 | Guess: tap tempo | set only | | any | guess | posts 0x502 with the result of `FUN_80ddb44a()` |

## TUNER

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0F90 | MODE | 0 CHROMATIC, 1 OSCILLATOR | + 0x198 | any | matched | settings table entry 0x18 (0 to 1), default 0; `FUN_80dec3e8` |
| 0x0F94 | SOURCE | 0 MIC L, 1 MIC R, 2 IN 1, 3 IN 2, 4 IN 3, 5 IN 4 | + 0x1A0 | any | matched | entry 0x1C (0 to 5, six sources), default 0; `audio.md` line 149 |
| 0x0400 | CALIB | 435 to 445 Hz | + 0x19A (u16) | any | matched | entry 0x1D is 435 to 445; default 440 |
| 0x0F91 | NOTE | 48 to 83 for C3 to B5 (MIDI note numbers) | + 0x19E (u16) | any | matched | entry 0x19 is 48 to 83; default 69 is A4 |
| 0x0F92 | oscillator LEVEL | 0 to 100 | + 0x199 | any | matched | entry 0x1A (0 to 100), default 50 |
| 0x0F93 | oscillator output on or off | 0 off, 1 on; a get also applies its argument | tuner state | any | matched | `FUN_80dec4fa` sets the tone's step to 0 or to the note's table entry; the manual's "Output on/off" |

## Playback

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0F70 | Guess: SPEED | 5 to 20. Guess: 0.5 to 2.0 times. Stored as value x 10 - 100, so -50 to 100 | + 0x2C | any | guess | playback table entry 4 (5 to 20); default 0 (wire 10); the manual gives no range for SPEED |
| 0x0F71 | Guess: KEY | 0 to 12. Guess: -6 to 6 semitones. Stored as value - 6 | + 0x2A | any | guess | entry 5 (0 to 12); the manual gives no range for KEY |
| 0x0F72 | Guess: fine tuning of KEY | 0 to 100 for -50 to 50 | + 0x2B | any | guess | entry 6 (0 to 100); stored value - 50; not in the manual |
| 0x0D00 | mark skip type (the MARK playback tab) | 0 all marks, 1 MARK (manual), 2 LEVEL, 3 TIME, 4 PEAK, 5 BOF | + 0x1DE | any | confirmed | `FUN_80df228c` compares each mark's name with "MARK", "LVL", "TIME", "PEAK", "BOF" by this byte; range 0 to 5 |
| 0x0E31 | jump back time for remote button 0x31 (no screen item; the X8 jumps 10 seconds) | get replies 1 to 6 for 1, 3, 5, 10, 20, 30 seconds. A set takes the number less 1 (0 to 5) | + 0x1B2 | P, S | confirmed | task 1 case 0xA5 multiplies the table at 0x81726D74 (0, 1, 3, 5, 10, 20, 30, 60, 300, 600) by the rate; the handler adds 1 to a set value; default 4 |
| 0x0E32 | jump forward time for remote button 0x30 | as 0x0E31 | + 0x1B3 | P, S | confirmed | task 1 case 0xA6 |
| 0x0F74 | Guess: loop IN and OUT | 0 clears the points (`FUN_80dae86e`, `FUN_80dae8bc`), 1 posts button 0x7B | | in apps 9 to 11 only on screens 4 and 5 | guess | the same clear calls are in 0x2004 |
| 0x0E10 | Guess: playback stop and start | 0 or not 0 | | S, I | guess | `messages.md` |
| 0x0E11 | | 0, 1 or 2 | byte at 0x8196876C | S, I | none | `messages.md` |
| 0x0E30 | Guess: delete the current file | set only | worker job 0x1B | P, S, I; refused for a protected file | guess | `messages.md` |
| 0x0D03 | | 0 to 9; also sets a track mask at + 0x210: 0 none, 1 to 6 one track, 7 tracks 1-2, 8 tracks 3-4, 9 tracks 5-6 | + 0x213 | any | none | end of `FUN_80dbe324`. The list is the manual's TRACK DELETE list in another order, which is one candidate |

## POCKET STUDIO (apps 9 to 11)

The reference manual (V2.00) does not cover this app.

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0FFC | overdub | 0 off, 1 on | + 0x265 | any | matched | HOMEBREW: overdub saves and restores the DUAL REC byte; the 0xB00 handler tests + 0x265 |
| 0x2005 | track EQ bands in apps 9 to 11 | as 0x0FFB | + 0xAF4 + track x 0x10 + band x 4 + part | any | confirmed | HOMEBREW |
| 0x2004 | Set the punch IN or OUT point at the current position (done on an X8, 2026-12-07) | argument 2 = 0: argument 1 = 0 sets IN, other sets OUT (pop-up 4 when the points are too close). Argument 2 not 0 with argument 1 = 0 clears both. The reply is class 0x20 command 0x16 | | any | guess | `FUN_80daeb68`, `FUN_80d9fa1a` |
| 0x0FFF | The app's name is `SFIELD_BIRD` | 0 or 1 | + 0xAE6 | I, S, worker idle, a card | none | worker job 0x55 |
| 0x2000 | AUTO PUNCH (the app's `SAUTO_PUNCH`) | 0 or 1. Reads 0 after a project is opened | + 0x240, or a held copy | any | matched | `FUN_80dc6c60` |
| 0x2001 | The app's name is `SMIXDOWN_MODE` | 0 or 1; a set stops playback and clears 0x2000 | + 0xAE7 | any | none | |
| 0x2002 | recording format in one number (WAV only) | set only; 0 44.1 kHz 16 bit, 1 44.1 kHz 24 bit, 2 44.1 kHz 32-bit float, 3 48 kHz 16 bit, 4 48 kHz 24 bit, 5 48 kHz 32-bit float. It first ends overdub and clears 0x2000 | + 0x197, + 0x189, + 0x1FE | any | confirmed | the 0x2002 branch of `FUN_80dbe324` calls the FILE FORMAT, SAMPLE and BIT DEPTH handlers (`FUN_80dc571a(0)`, `FUN_80dc4230`, `FUN_80dc5776`); no screen case. That it belongs to POCKET STUDIO is a guess from the metronome copy at + 0xAE8 it reloads |
| 0x2003 | The app's name is `SPREROLL` | 0 to 10; stored x 10 | + 0x242 | any | none | settings table entry 0x27 (0 to 10); default 2 |
| 0x2006 | | 0 or 1; moves 0x2000's value to and from the held copy | | any | none | |

## Session and test messages (no menu)

| Number | Name | Value | Offset | Set allowed | Confidence | Evidence |
|---|---|---|---|---|---|---|
| 0x0304 | the client's protocol version | u16. Text packets (class 0xF0 commands 0x33 and others) are ASCII when it is below 5 and UTF-16 from 5 | remote state + 0x8BC | any | confirmed | `FUN_80d94080` stores it; `messages.md` section 5 has the two text forms. That it is a version number is a guess |
| 0x0303 | | 0 or 1 | remote state + 0xAEC | any | none | `FUN_80d964f4` |
| 0x0305 | | 0 or 1 | word at the literal 0x80D969F0 | any | none | `FUN_80d96506` |
| 0x03FF | echo test | echoed with kind 0x20 | | any | confirmed | handler |
| 0x0F75 | echo | replies with the argument | | any | confirmed | handler |
| 0x0F76 | | byte, set and get | 0x80DAE4E4 block + 0x656 | any | none | `FUN_80dad8e4` |
| 0x0F77 | | byte, set and get | 0x8196876E | any | none | |
| 0x0EF2 | | set only; stores a byte when the old one is 0x1E or less, then posts button events 0x29 | | any | none | `FUN_80d70f20` |
| 0x0EF3 | | set only | | any | none | `FUN_80d6b584(9, 0x11, value)` |
| 0x0F80 | | argument 1 slot 0 or 1; value 0 to 5 | + 0x274 + slot x 4 | any | none | settings table entry 0x15; worker job 0x2D on a change; defaults 0 |
| 0x0F81 | | slot 0 or 1; value 0 to 6; the two slots cannot hold the same value | + 0x275 + slot x 4 | any | none | entry 0x16; defaults 1 and 2 |
| 0x0F82 | | slot 0 or 1; value 1 to 50 | + 0x276 + slot x 4 (u16) | any | none | entry 0x17; caution 0x21 on a clash |
| 0x0E01 | | ignored | | | none | |
| 0x0E33 | | get only, no reply | | | none | |
| 0x0E34 | | ignored | | | none | |
| 0x0EF0 | | ignored | | | none | |

## What messages.md has wrong or incomplete

- **0x0203** is AUTO MARK (OFF, LEVEL, TIME), not auto record on or off.
- **0x0F43 and 0x0F44** are AUTO MARK LEVEL and AUTO MARK TIME, not auto
  record levels. The AUTO REC items are 0x0201 and 0x020C to 0x020F.
- **0x0101** is listed as "sample rate index (HOMEBREW)" and 0x0100 as "file
  format". Both hold, with this detail: 0x0100 is an index into seven
  format-and-depth choices, and the file format alone is 0x0F03.
- **0x0F00** "MANUAL's recording guide" stays a guess.
- **0x0F41 and 0x0F42** are the TIMECODE screen's CONNECT and (guess) FORGET,
  not driver switches.
- **0x0B00** was a guess. It is the per-track input level, with 0x0B01 as the
  list of limits.
- **0x0E31 and 0x0E32**: "posts value + 1" is right; the meaning is the jump
  time, and a get returns the stored number, one more than the set number.
- **0x0F70 to 0x0F72**: "scaled by a constant" is a division by 10 (0x0F70),
  and plain offsets of 6 and 50.
- **0x2002** ("post" only): it sets WAV, the sample rate and the bit depth
  from one number.
- **state + 0x8BC** ("where it is set was not found"): message 0x0304 sets it.
- **0x0A03 and 0x0FF6** both at track block + 6 is right. They are two numbers
  for LIMITER / COMP.
- **Condition D** (settings + 0x215 not 0): + 0x215 is 3 with DUAL REC off and
  1 with it on, so D holds in normal use. 0 selects the second copy of three
  range tables and the "MTR" folder (class 0x40 command 0x14), so 0 is
  probably the multitrack mode of apps 9 to 11 (guess). What writes 0 was not
  found.

## Not settled

- Nothing was run on the unit or against the app.
- Every row with confidence "none", and every row marked guess.
- 0x0000, 0x0205, 0x2000, 0x2001, 0x2003, 0x2006 and 0x0FFF: all tied to settings
  + 0x215 = 0 or to apps 9 to 11.
- 0x0103, 0x0105 and 0x020B: their numbers do not appear in `FUN_80dbe324` as
  decompiled, so the range and the store were not read. The decompiler may
  have lost their branches.
- 0x0A01 (0 to 300 for each track) and 0x0F80 to 0x0F82 (two slots of three
  values).
- 0x0D03: what the track choice is for.
- 0x0A02 argument 3 values 1 and 2.
- Which value of 0x0800 is DATE, the language order of 0x0D02, and the third
  value of 0x0D01.
- 0x0102 as PRE REC rests on elimination within the REC SETTINGS table; entry
  6 of that table (0 to 1) has no message.
- 0x0603's default of 70 against the manual's 50.
- 0x0F30: LINE as 0 and CAMERA as 1 follows the manual's order only.
- The worker jobs behind 0x0E00, 0x0E03, 0x0E25, 0x0E26 and 0x0E30.
- Headphone volume: no class '0' message was found. Whether the app can
  change it at all is not known.
- The Qt side's property names. `FUN_80d8c488` maps each message to a bridge
  property number; the screens that bind those properties were not read.
