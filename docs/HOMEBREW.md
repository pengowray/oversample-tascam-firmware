# Homebrew firmware: findings and plan

Notes from reading the V2.01 and V2.03 update files (`#PortaX8_0215.201`,
`#PortaX8_0217.203`), started 2 November 2026. The notes are in the order the
work was done, so earlier sections can describe plans and figures that later
steps changed.

**Status, 9 November 2026.** Test builds from B218 to B254 were installed and run
on the owner's X8. Not every build in that range was installed: a step's heading
says "installed" if its build ran on the unit, and "never installed" if a later
build replaced it first. B250 hung as soon as a bat screen opened (Step 28 says
why). The last build installed is B254 (Step 31), whose BAT PLAYBACK plays files
from the card. GUANO metadata, setting the clock from phone chimes and the location
log have not been checked on a unit yet. The current build is B258 (Step 35, file information in
BAT PLAYBACK), which has not been installed, nor have B255 to B257.

**Hardware tested.** One X8. Its Information screen (GENERAL SETTINGS > SYSTEM >
Information) shows `F/W: Version 2.03 Build 217` and `H/W: Version 1.00 Build 010`.
Units with other hardware versions have not been tested. See "Hardware version" in
the [firmware map](#firmware-map-v203-in-progress).

**Bluetooth.** The owner does not have TASCAM's optional AK-BT1 Bluetooth adapter,
and nothing has been tested with it (one was on order on 3 December 2026). The stock
firmware's Bluetooth remote protocol has been read, and B298 (Step 66) adds the phone
remote's commands to it: see [BLUETOOTH.md](BLUETOOTH.md).

**Files in `work/`.** Paths that start with `work/`, such as the update files
built for each step and `work/notes/`, are in the author's local `work/` folder,
which git ignores. These update files are not published. To make an update file,
use the patcher page (see the [README](../README.md)) or `tools/x8patch.py`.

Two names are used throughout:

- **Update file:** the file Tascam publishes, which the X8 reads from the SD card.
- **Flash image:** the update file without its 32-byte header, descrambled. It is
  the data the updater writes to the 32 MiB flash, starting at the first byte. It is
  the output of `tools/x8fw.py unpack`.

In the layout tables, addresses and flash image offsets are hexadecimal, and the
offset into the flash image equals the offset from the start of flash. Offsets and
sizes in the header table are decimal bytes. Terms are explained at the end.

For the hardware, see [HARDWARE.md](HARDWARE.md). For an overview of the firmware
and how the patch fits into it, see [FIRMWARE.md](FIRMWARE.md). The original
feasibility study is [FEASIBILITY.md](FEASIBILITY.md).

## Summary

- **The update file format is understood.** `tools/x8fw.py` unpacks both releases
  and repacks them byte for byte.
- **No signature was found.** The boot header has no HAB signature, and the
  updater's error messages cover the product, the version, the checksum and flash
  writing, with no signature error. This comes from strings and headers, not from
  reading the updater code, so it is strong evidence but not proof.
- **Firmware update mode is in the main application, but it is chosen early.** The
  bootloader has no SD card driver. The main application's `main()` checks the boot
  button combinations and chooses update mode before the RTOS, the user interface or
  audio start. So a bug in audio or screen code cannot stop update mode from
  starting, provided the patch leaves the start-up and update code alone. See
  [Keeping the bricking risk low](#keeping-the-bricking-risk-low).
- **An interrupted update still bricks the unit.** The updater erases and rewrites
  the flash from the first sector, which holds the bootloader. That is equally true
  of official updates. The recovery for that case is SWD or the processor's USB
  serial download mode, which needs the unit opened.
- **The stock firmware uses NXP MCUXpresso SDK drivers, a μITRON-style RTOS, and a
  Qt for MCUs user interface.** Patching the audio code looks practical. Adding a
  screen inside the Qt UI is the hardest part, so the plan draws the bat app's
  screen directly into the framebuffer.

## Update file format

| Offset in update file | Size | Field | V2.03 value |
|---|---|---|---|
| 0 | 8 | Magic: Tascam's internal project name | `DR-TURBO` |
| 8 | 2 | Version | 203 (V2.03) |
| 10 | 2 | Build | 217 |
| 12 | 2 | Year | 2025 |
| 14 | 1 | Month | 8 |
| 15 | 1 | Day | 19 |
| 16 | 4 | sum32: the sum of the flash image bytes, except the last 4, modulo 2^32 | 0x7B86741B |
| 20 | 4 | Total length of the update file, header included | 25,493,536 |
| 24 | 8 | Zero | |
| 32 | 25,493,504 | The flash image, scrambled | |

All header fields are big-endian. The last 4 bytes of the flash image repeat sum32,
big-endian.

The scrambling replaces each byte with another through a fixed 256-entry table,
with no key. The DR-05 homebrew project worked the table out in 2016 for an older
TASCAM recorder (<https://github.com/dr05-homebrew/dr05-homebrew>,
`fwupdate/lut_decode.bin`). Analysis in the qubero hex editor project
(`crates/core/src/codec/tascam.rs` in its repository) found that the X8 uses the
same table. The header sum and the trailer sum both match the descrambled flash
image for both releases.

The updater's error messages, from the main application's strings:

| Code | Message |
|---|---|
| ERROR 93 | Product Error |
| ERROR 94 | Old Version |
| ERROR 95 | Checksum Error |
| ERROR 96 | Flash Erase Error |
| ERROR 97 | Flash Blank Error |
| ERROR 98 | Flash Write Error |
| ERROR 99 | Flash Verify Error |
| ERROR 100 | Update File Error |

**The version check (found in V2.03).** The function at 0x80e23dd0 checks an
update file's 32-byte header. It accepts two names: `DR-TURBO`, the main
firmware, and `TURBOCPL`, another part not yet identified. It checks that the
total length field matches the file's size. For `DR-TURBO` it then compares the
header's version (bytes 8 and 9, big-endian) with the version compiled into the
running firmware (a RAM structure returned by 0x80de7ec4; all 15 uses of it only
read it), and refuses the file if its version is lower (code at 0x80e23e60). The
three refusals return -9 (unknown name), -7 (wrong length) and -8 (lower
version); -8 is almost certainly ERROR 94 Old Version. **The build number is never
compared;** it is only shown on the update screen (`B%03d`, code at
0x80dfc4f8). The checksum is checked elsewhere.

What this means:

- An update file with the same version as the installed firmware is always
  accepted, whatever its build. The official V2.03 file can be installed again
  over any patched V2.03.
- A patched file that keeps the image's own version (203) leaves the official file
  installable afterwards, because the version check reads the running image, not
  the last file's header.
- An older release, such as V2.01 over V2.03, is refused, unless it is repacked
  with a header version of 203 or more. After that, the unit reports V2.01 and
  takes V2.03 again normally. This has not been tried.
- If Tascam releases V2.04 and a unit has it, a patch built on V2.03 needs a header
  version of 204 or more to install. The image would still report V2.03, so V2.04
  would install over it again.

### Tool

```bash
python3 tools/x8fw.py selftest "Tascam_X8_official/extracted/#PortaX8_0217.203"
```

```bash
python3 tools/x8fw.py unpack "Tascam_X8_official/extracted/#PortaX8_0217.203" work/v203.bin
```

```bash
python3 tools/x8fw.py diff "Tascam_X8_official/extracted/#PortaX8_0217.203" work/v203-patched.bin
```

```bash
python3 tools/x8fw.py pack work/v203-patched.bin "work/#PortaX8_0218.203" --base "Tascam_X8_official/extracted/#PortaX8_0217.203" --build 218
```

`replace` changes text at given offsets of a flash image, keeping its length, and
refuses if the old text is not there:

```bash
python3 tools/x8fw.py replace work/v203.bin work/v203-patched.bin --at 0x13814f4:TUNER:SONAR
```

`pack` recomputes sum32 in the header and in the flash image's last 4 bytes. With
`--base`, it lists every changed byte range, refuses changes to the boot header and
bootloader, and refuses changes to the start-up and update-mode code listed in
[Keeping the bricking risk low](#keeping-the-bricking-risk-low) unless
`--allow-boot-path` is given. Files in `work/` are ignored by git.

## Step 2 test files (installed 2026-11-02: the X8 accepts a repacked file)

**Result.** On 2026-11-02 the build 218 test file installed on the test unit
through the normal update procedure (the update screen showed B218), the unit
started normally, and SONAR showed both as the app's name on the LAUNCHER screen
and as the tuner app's title, in the stock font. So the updater accepts a
repacked file with recomputed sums, and no signature or other check stopped it.
Still to do: install the official `#PortaX8_0217.203` again, to prove going back
to stock from the SD card.

Two update files for step 2 of the [plan](#plan): one to test that the X8 accepts
a repacked update file, and one to put the stock firmware back.

| File | What it is | SHA-256 |
|---|---|---|
| `work/test-update/#PortaX8_0218.203` | V2.03 with "TUNER" changed to "SONAR" in two places, build 218 | `2f8c67fa…ed96ae25` |
| `work/recovery/#PortaX8_0219.203` | V2.03 unchanged, build 219. Not needed: the official file `#PortaX8_0217.203` does the same job, since only the version is compared | `af92b2f9…a65826ba` |

The two changed strings, 5 bytes each, no code:

| Flash image offset | Where the string is | Expected on screen |
|---|---|---|
| 0x13814f4 | The launcher's list of app names, beside MANUAL, FIELD, PODCAST, METRONOME and LAUNCHER | The TUNER app's name on the LAUNCHER screen |
| 0x149bc0c | The tuner app's own strings, beside CALIBRATOR and OSCILLATOR | The tuner app's title |

Either change showing on the unit proves the patched image is running. A label
drawn as an image would not change, which is why there are two. The letters S, O,
N, A and R all appear in other text on both screens, so the fonts probably have
them even if they hold only the characters the stock text uses; a name drawn
blank or partly is still a visible change. A third "TUNER", in the POCKET STUDIO
tuner screen (offset 0x13d259c), is left as it is.

**The INFORMATION screen should still show V2.03.** The image holds its own
version and build as numbers (203 and 217, big-endian, at offset 0x20400), and
the test file leaves them alone; only the update file's header says 218. So
SONAR, not the version shown, is the sign that the test worked. Because the
updater compares only versions, the official V2.03 file installs over the test
firmware afterwards.

Checked before installing: unpacking the test file gives the official flash image
with only those letters and the last byte of the trailer sum changed, and the
header differs only in the build number and sum32. The recovery file's flash image
is the official one byte for byte. `pack --base` found no change to the
bootloader or the known start-up and update-mode code.

To build them again:

```bash
python3 tools/x8fw.py replace work/v203.bin work/v203-sonar.bin --at 0x13814f4:TUNER:SONAR --at 0x149bc0c:TUNER:SONAR
```

```bash
python3 tools/x8fw.py pack work/v203-sonar.bin "work/test-update/#PortaX8_0218.203" --base "Tascam_X8_official/extracted/#PortaX8_0217.203" --build 218
```

```bash
python3 tools/x8fw.py pack work/v203.bin "work/recovery/#PortaX8_0219.203" --base "Tascam_X8_official/extracted/#PortaX8_0217.203" --build 219
```

To install one, following Tascam's update procedure:

1. Power the unit from USB or the AC adapter, not batteries.
2. Turn on SD CARD READER (GENERAL SETTINGS, OTHER SETTINGS) and copy one update
   file into the `UTILITY` folder on the card. Only one update file at a time.
3. Eject the card on the computer, press DISCONNECT, and turn the unit off.
4. Hold HOME and REC while turning the unit on, until UPDATE MODE shows.
5. Press MARK. The screen shows the installed version and build and the file's
   version and build. Check that it shows build 0218 (or 0219 for the recovery
   file) before going on.
   If it shows ERROR 94 (Old Version), ERROR 95 (Checksum Error) or ERROR 100
   (Update File Error) instead, turn the unit off: nothing has been written yet.
   ERROR 94 would mean the version check found in the code is not the whole
   rule; ERROR 95 or 100 would mean the updater checks more than sum32 and the
   length. Either is worth reporting here before trying anything else.
6. Press MARK again to install. Don't touch the power or the card until the unit
   turns itself off. Errors 96 to 99 (flash erase, blank, write and verify) come
   during writing; after one of those the unit may need hardware recovery.
7. Delete the file from the `UTILITY` folder afterwards.

Then install the official file, `#PortaX8_0217.203`, the same way. If the tuner's
name goes back to TUNER, going back to stock from the SD card is proven on that
unit.



| Flash image offset | Address when running | Contents |
|---|---|---|
| 0x0000000 | 0x60000000 | FlexSPI NOR configuration block (tag `FCFB`) |
| 0x0001000 | 0x60001000 | Image vector table (IVT). Entry point 0x60002000. Boot data at 0x60001020: image start 0x60000000, size 32 MiB. No DCD. CSF pointer 0, so no HAB signature. |
| 0x0002000 to 0x000A83D | 0x60002000 | Bootloader ("BOOT" in Tascam's source paths), about 34 KB. Runs directly from flash (XIP). Initial stack pointer 0x20080000, reset handler 0x6000A0D5. |
| 0x000A83E to 0x000FFFF | | Unused (0xFF) |
| 0x0010000 to 0x001FFFF | | Erased (0xFF) |
| 0x0020000 to 0x184FFFB | 0x80000000 to 0x8182FFFB (SDRAM) | Main application, about 25.4 MB. Flash image offset 0x20000 is address 0x80000000. |
| 0x184FFFC to 0x184FFFF | | sum32 trailer |
| 0x1850000 to 0x1F9FFFF | 0x81830000 onwards | Outside the stock flash image, about 7.3 MiB. The bootloader copies it into SDRAM anyway (it copies 0x1fc0000 bytes, flash 0x20000 to 0x1fdffff). No stock code refers to SDRAM 0x81830000 to 0x818fffff (IAR's init table starts filling at 0x81900000), so patch code goes at flash 0x1850000 to 0x191ffff. |
| 0x1FA0000 to 0x1FFFFFF | | Saved settings: records tagged `DR-TURBO` and `X8USET`, each with a checksum, in 64 KiB sectors 0x1FA, 0x1FB, 0x1FE and 0x1FF. A patch must not write here. |

**Bootloader.** It uses SDK drivers for clocks, SEMC (the SDRAM controller), LPSPI,
LPUART, GPIO and eLCDIF. Its only messages are display errors ("Display
initialization failed", "Error: LCD INIT ERR SPI ERR"). It sets up the SDRAM and the
display, then starts the main application. It has no SD card driver. It copies
everything from flash image offset 0x20000 onwards into SDRAM at 0x80000000 and
jumps to it without checking anything (found by the qubero hex editor project,
`crates/core/src/formats/tascamfw.rs` in its repository).

**Main application.** Its vector table is at flash image offset 0x20000: initial
stack pointer 0x20011CC8 (DTCM), reset handler 0x8173206D (flash image offset
0x175206C, which starts with `cpsid i` and sets the stack pointer). Most interrupt
vectors point to two-instruction stubs that jump to low addresses such as
0x0002834F. Those addresses are in ITCM, so the startup code copies time-critical
code into ITCM. The audio interrupt handlers are probably among them.

**SDRAM is large.** The updater loads the whole 25.5 MB update file into SDRAM at
0x822F3AD8, so at least about 60 MB of SDRAM is real. A teardown video shows two
SDRAM chips, so the total is probably 64 MB or 128 MB. The reset handler sets its
first stack pointer to 0x86600000, which suggests 128 MB, but it is not proof: if
the SDRAM controller's address window is larger than the chips, a high address
also works. A 10 s stereo 32-bit float look-back buffer (15.4 MB) should fit if the
stock firmware leaves that much free, which is likely even at 64 MB.

## Start-up and update mode (V2.03)

From disassembly of the main application. Addresses are the running addresses.

1. The reset handler (0x8173206C) sets up the stack, the FlexRAM split between ITCM
   and DTCM, and the vector table, then runs the C library start-up, which calls
   `main()` at 0x80DF0F78. Both programs were built with IAR Embedded Workbench for
   Arm. The application's start-up follows IAR's init table: it zeroes seven
   ranges, unpacks three LZ77-packed runs into SDRAM, the ITCM and the DTCM, then
   runs the C++ constructors. (The init table and both of IAR's packing formats
   were worked out by the qubero project; see `crates/core/src/codec/iar.rs` in
   its repository.)
2. `main()` initialises the hardware, turns the unit off if the battery is too low,
   and sets up DMA. Then it checks four boot button combinations with the function
   at 0x80DAD730 and stores the result as the **system mode** (a byte at
   0x81969DD9):

   | Button combination (table index) | System mode | Meaning |
   |---|---|---|
   | 1 (HOME and REC, per the update instructions) | 3 | Firmware update from the SD card |
   | 2 | 6 | Probably the FPGA update (see below) |
   | 0 (MARK and HOME) | 8 | Factory test mode, with a "Debug Key Scan" screen |
   | 3 | 5 | Not yet identified |
   | none, and the function at 0x80DA9582 returns true (probably external power) | 1 | Normal start |
   | none | 0 | Normal start |

3. `main()` then starts the RTOS. A system task runs a state machine (0x80DC7A3C)
   that calls the update code in mode 3.
4. **The update procedure** (0x80DFC57E, flash writer at 0x80E23ED4) reads the whole
   update file into SDRAM at 0x822f3ad8 (refusing files over 32 MiB),
   descrambles it, checks sum32, turns off the data cache, then erases and writes
   64 KiB sectors in order from sector 0 (the boot header and bootloader): (file
   length >> 16) + 1 sectors, so a longer file is written in full. `x8fw.py pack`
   refuses an image that would reach the settings sectors. It retries a sector up
   to 4 times.
5. **The FPGA is not touched by a normal firmware update.** In mode 3 the update
   procedure calls only the main flash writer. In other modes it descrambles the
   file, checks it, and calls the FPGA programming routine (0x80E24334) up to 3
   times. That path is probably what boot combination 2 (mode 6) is for, with a
   separate FPGA update file that Tascam has not published.

The version check ("Old Version") is described under [Update file
format](#update-file-format).

**Changes from V2.01 to V2.03**, compared in 64 KiB blocks:

| Flash image offset | Contents | Status |
|---|---|---|
| 0x000000 to 0x01FFFF | Boot header, bootloader, erased block | identical |
| 0x020000 to 0x02FFFF | Start of the main application | changed |
| 0x030000 to 0xD2FFFF | Main application | identical |
| 0xD30000 to the end | Main application | changed |

The boot header and bootloader are the same in both releases. A patch must keep
those bytes identical to the official release, because the updater probably
rewrites them.

## Software in the image

| Component | Evidence |
|---|---|
| NXP MCUXpresso SDK drivers | `fsl_*.c` source paths: SAI, eDMA and DMAMUX, LPI2C, LPSPI, LPUART, USDHC and SD, USB, eLCDIF, PXP, FlexSPI, GPT, QTMR, TRNG, ADC. ENET and FlexCAN also appear, probably unused SDK code. |
| RTOS | μITRON-style kernel. The USB stack's OS adapter is `usb_osa_uitron.c`. Which kernel is unknown. |
| UI | Qt for MCUs (Qt Quick Ultralite): about 11,000 assertion strings with `qul/` header paths |
| MP3 | Fraunhofer-licensed MP3 encoder and decoder (Tascam's "CDK" library, from the DR-20 project) |
| Bluetooth | "TCS" control stack for the AK-BT1: `TCSBleManager.c`, `TCSBlePeripheral.c`, `TCSDataTransfer.c` and others |
| FPGA programming | Lattice's MachXO3 configuration flash routines (`MachXO3CFMAccessEnable`, `MachXO3CFMErase`, `MachXO3CFMInitializeAddress`, `MachXO3CFMProgramDone`, `MachXO3CFMBypass`) and the message `Write PLD : 0x%08lX`, at flash image offset 0xE44754. Just before them is a table of programming opcodes (0x26, 0x0E, 0xF0, 0x3C, 0x46, 0x70, 0x5E, 0xFF) and a page count of 2,164. The chip itself is a MachXO2 (LCMXO2-1200ZE, from a teardown video); MachXO2 and MachXO3 use the same programming commands, and 2,164 pages fits the MachXO2-1200. |
| Debug log | `fsl_debug_console.c` and the log format `[%s (%d)] ...`, so a debug UART probably exists |
| Source tree | `C:\Perforce\projects\SSR\DR-TURBO\firmware\work\BOOT\...` and `...\work\main\...` |

The FPGA configuration data has not been located. The standard Lattice bitstream
preamble (0xFFFFBDB3) does not appear in the flash image, so the data is probably
stored as raw configuration flash pages.

## Step 3 test file: patch code runs on a key press (installed 2026-11-02: works)

**Result.** Installed on the test unit on 2026-11-02. The bar appeared and
flickered from the end of the boot screen onwards, over the main menu and in
the apps, with no key pressed; everything kept working (apps open, buttons
work) and nothing crashed. Opening the HOLD dialog paused it. So the stock
"key handler" is called by task 1 for every message it handles, not only key
presses, many times a second, and it is the launcher's handler as well as the
apps'; the HOLD dialog installs its own handler while it is up. Patch code at
0x81830000 runs, and the hook is a regular call in task 1 that a patch can use
for its own screen updates.

The first file with patch code in it: `work/patch/#PortaX8_0219.203`, built by
`tools/x8patch.py` from the `crates/x8-patch` crate (SHA-256 `3efd237c…ede5ffec`).

- The patch (716 bytes of Rust, `no_std`) is linked at SDRAM 0x81830000 and
  stored at flash 0x1850000, after the stock image. The file is 720 bytes
  longer than the official one, and the updater writes the same sectors as for
  the official file (0 to 0x185), so installing it is no riskier than step 2.
- The MPU maps the patch region as executable, cached memory (region 5), so
  the code can run there. The framebuffers are uncached (only region 4 covers
  them), so the patch writes pixels without any cache maintenance.
- One stock word changes: 0x80da9a20, which held the app screens' key handler
  (0x80dac0d5), now holds the patch's `key_hook` (0x81830011). That address
  occurs nowhere else in the firmware, and only 0x80da98e0 reads the word.
  Update mode installs its own key handler, so the patch never runs there.
- `key_hook` checks the system mode, then, in a normal start, draws a 16-pixel
  bar across the middle of both framebuffers in the next of six colours, and
  jumps to the stock handler with the original arguments. Its press counter is
  a plain load and store: exclusive access (`ldrex`/`strex`) is avoided because
  the hook runs on one task only.
- Checked before installing: the packed file passes all checks and the safety
  checks of `pack --base`; the patch was disassembled from the packed file (mode
  check, framebuffer addresses 0x87e24400 and 0x87e6f400, no exclusive access,
  tail call to 0x80dac0d5 with r0 to r3 untouched and r4 to r8 restored).

To build it again:

```bash
cargo build -p x8-patch --release --target thumbv7em-none-eabihf
```

```bash
python3 tools/x8patch.py "Tascam_X8_official/extracted/#PortaX8_0217.203" target/thumbv7em-none-eabihf/release/x8-patch "work/patch/#PortaX8_0219.203" --build 219
```

See the README for current build instructions.

**What to expect.** Install it like the step 2 file (the update screen shows
B219). In a recording app such as MANUAL, each press of MARK, PLAY or REC, or
each wheel turn, should draw a coloured bar across the middle of the screen, a
new colour each time, until the app redraws that part of the screen. The
buttons should still do what they always did. Turning the wheel is the best
test, since it sends many events. No bar at all is not a failure in itself: the
app may redraw that strip at once. Only a freeze or a restart means the hook
misbehaved.

**If it goes wrong.** If the unit freezes or restarts when a button is pressed
in an app, turn it off, hold HOME and REC while turning it on, and install the
official `#PortaX8_0217.203` from the `UTILITY` folder. Update mode does not run
the patch. The power button is read by the same task as the other buttons, so
if that task hangs the unit may not turn off: then remove the batteries and USB
power, and do the HOME and REC recovery.

## Step 4 test file: live heterodyne (built 2026-11-02, never installed: superseded by B221)

`work/patch2/#PortaX8_0220.203` (B220, SHA-256 `7e06ff40…c2b00b0b`), built the
same way from `crates/x8-patch` (header version 2, 43.7 KB including fonts). The
updater writes the same sectors as for the official file.

- `key_hook` (still the key handler word) checks the system mode, then on its
  first call after the stock audio setup replaces the audio DMA callback (the
  word at 0x2001024c, checked to hold 0x2adfd first) with `audio_hook`.
- `audio_hook` reads the ring index, calls the stock callback, then, at 192 kHz
  with the heterodyne on, mixes inputs 3 and 4 (words 12k and 12k + 6) for the
  4 frames, heterodynes them (45 kHz to start, bat-dsp's `Heterodyne`), gains
  them by 8 with a ceiling of -6 dBFS, multiplies by the stock headphone gain
  (0x29ed8, so the volume setting and mute still apply) and writes both output
  words of each frame.
- Three MARK presses within 1.5 s toggle the heterodyne. While it is on, the
  wheel tunes it in 1 kHz steps (15 to 95 kHz) and those turns are swallowed.
- A 13-pixel status strip across the top shows: heterodyne state and
  frequency, whether the audio callback was replaced, the rate class (2 is
  176.4/192 kHz), how many times a second the key hook runs, and the last
  input event (kind and code: kind 0 code 2b is MARK, kind 2 is the wheel).

**What to expect.** The status strip from the end of the boot screen on,
flickering, saying "audio hooked". In MANUAL set to 192 kHz with microphones on
inputs 3 and 4: "rate 2"; three quick MARK presses turn "HET ON" and the
headphones play the heterodyned inputs; the wheel changes the kHz shown and the
pitch; three more MARK presses turn it off and the stock monitoring returns.
Start with the headphone volume low.

**If it goes wrong.** As for step 3. The audio callback runs about 48,000 times
a second, so a fault there would show as a freeze as soon as the patch installs
it (about when the launcher appears).

## Step 5 test file: the bat app on the X8 (installed 2026-11-02: runs, too slow)

**Result.** Installed on the test unit on 2026-11-02, without microphones on
inputs 3 and 4. The bat screen opened with the three MARK presses and drew the
app (title, status bar, meters, waterfall, last-call panel, mode buttons);
PLAY changed mode and the wheel worked, both with a noticeable lag; HOME went
back; nothing crashed. The key hook ran about 15 times a second when idle and
up to 46 while touching the launcher. The strip showed "lost 1,236,056"
(input frames dropped because the ring was full) and "dry 63" (output
underruns), so processing in task 1 did not keep up, and a band of the screen
blanked for a frame about once a second (the app draws straight into the
buffer being shown). Step 6 moves the work into a task of its own.

`work/patch3/#PortaX8_0221.203` (B221, SHA-256 `18d396c4…ddc791b2`): the whole
bat app (`crates/bat-app`) inside the patch, 410 KB in all (128 KB of code, the
app's 179 KB of state and a 64 KB stack, in the patch region). The updater
writes flash sectors up to 0x18b, past the stock image but far below the
settings. It replaces test 2.

How it fits in the stock firmware:

- **Opening and closing.** Three MARK presses within 1.5 s open the bat screen;
  HOME or three more MARK presses close it. MARK and REC still reach the stock
  app as well (a mark, or start and stop recording); PLAY steps through the
  listening modes (HET, COMB, FD, TE, PITCH) and the wheel adjusts the current
  mode, both swallowed while the bat screen is up.
- **Audio.** While the bat screen is up at 192 kHz, `audio_hook` copies inputs
  3 and 4 of every block into a ring buffer, and plays the app's output from a
  second ring buffer at the stock headphone gain, once 16,384 samples (85 ms)
  are buffered. Below 192 kHz it leaves the audio alone.
- **Processing.** `key_hook` runs the app on each call from task 1 (the patch
  does not create a task), on the patch's own 64 KB stack because task 1's is
  6 KB (from the RTOS task table at 0x8131dac4: entries of id, attributes, 0,
  entry, priority, stack size, stack base). The RTOS task switch only saves and
  restores the stack pointer, so this is safe. Each call processes up to
  24,576 frames and redraws about 20 times a second.
- **Display.** Qt's present function (0x80e2b574) writes the display
  controller's next-buffer register through one literal, 0x80e2b71c, read by
  nothing else. While the bat screen is up the patch points that literal at a
  dummy block of RAM, so Qt keeps drawing and presenting unseen, and sets the
  next-buffer register to its own buffer. Closing restores the literal and
  Qt's last buffer. Touch polling is stopped meanwhile (the word at
  0x8198edbc), so touches cannot reach Qt's hidden buttons, and restored after.
- **Memory outside the patch region:** the display buffer, the time
  expander's 0.5 s of storage and both ring buffers are in SDRAM after Qt's
  framebuffers (0x87eb0000 to 0x88000000), which no stock code refers to and
  the MPU maps uncached.
- **Status line.** With the bat screen closed, the strip across the top of
  Qt's screens shows whether the audio is hooked, the rate class and the key
  hook rate. With it open, a strip across the top of the bat screen shows the
  rate class, the key hook rate, the frames waiting in each ring, and counts
  of output underruns and dropped input.

**What to expect.** In MANUAL at 192 kHz with microphones on inputs 3 and 4:
three MARK presses show the bat screen with a moving waterfall; the
headphones play the heterodyne after a short delay; PLAY changes mode; the
wheel retunes; HOME returns to MANUAL. Recording in MANUAL carries on as normal
underneath.

**Not known until tried:** how often task 1 calls the hook (it sets the
latency and whether processing keeps up: watch "dry" and "lost" in the top
strip); whether the display switch shows tearing; and how the stock app copes
with running unseen.

**If it goes wrong.** As for the earlier tests: a freeze when the bat screen
opens should still allow HOME and REC at power-on and the official file. If
the screen stays on the bat display after closing it, turning the unit off and
on clears everything (nothing is saved).

## Step 6 test file: the bat app in its own RTOS task (installed 2026-11-03: smoother, PITCH freezes)

**Result** (test unit, 2026-11-03). Much smoother and more responsive. The
task was created. In HET the strip read "dsp 73% draw 20%" (wall time), so the
app used most of the time even in its cheapest mode. Choosing PITCH froze the
screen and the unit would not power off; STOP brought it back. In PITCH the
headphones gave a short buzz about once a second, and the other modes gave no
audible output. The DSP task processed everything waiting before it slept, so
in a mode slower than real time it never slept and starved Qt (priority 17),
which also handles powering off. Pressing MARK three times in MANUAL without a
file only showed the stock "no file to mark" pop-up, which then took the next
presses; it worked from the launcher. With one microphone on input 3 (phantom
on 3 only), meters 3 and 4 both moved, 4 more than 3, so the input word
mapping is in doubt. A dog repeller showed on the waterfall up to about 40 kHz.

`work/patch4/#PortaX8_0222.203` (B222, SHA-256 `45998666…7a200ac`). Changes
from step 5:

- **A DSP task.** The first time the bat screen opens, the patch creates an
  RTOS task with the kernel's `cre_tsk` (0x2d4a2: ids 1 to 23 allowed, -41
  when taken), trying the ids unused at start-up (23, 14, 13, 8, 3), at
  priority 16: below task 1 (15) and every audio and recording task, above
  task 21 (17, a 1 MB stack, probably Qt). It has a 48 KB stack. It processes
  the input ring, redraws about 15 times a second, and sleeps 4 ms (2 or 3
  kernel ticks of 2 ms, `dly_tsk` at 0x1a7f4) after every pass so Qt still runs
  the hidden app. If `cre_tsk` fails, processing falls back to task 1 as in
  step 5, and the strip shows the error.
- **Task 1 only queues.** The key hook queues PLAY, the wheel, MARK and REC as
  actions for the DSP task and no longer runs the app, so buttons get through
  at once.
- **Off-screen drawing.** The app draws into a cached frame in the patch
  region and the frame is copied to the display buffer in one pass, so a
  half-drawn frame is no longer shown.
- **Figures.** The strip on the bat screen shows "task" or "no task", the key
  hook rate, the share of time in processing and drawing (as a percentage of
  wall time, measured with the audio block count), frames waiting in each
  ring, underruns and dropped input.
- **Memory.** The app, the off-screen frame and the stacks (563 KB) are in a
  `.noinit` section that the update file leaves out (the patch writes them
  before reading them), so the file is 170 KB longer than the official one.

**What to expect.** As step 5, but with no "lost" input once processing keeps
up, quick response to PLAY and the wheel, and no blanking. The "dsp" and
"draw" figures say how much of the processor the app needs at 192 kHz.

## Step 7 test file: capped passes, gain, input word levels (installed 2026-11-03: stutters)

**Result.** No crashes, but the audio stuttered in every mode: an 8 ms pass,
then about 13 ms of drawing and a 4 ms sleep, made less audio than the
headphones used. Retesting B222 showed inputs 3 and 4 the right way round and
audible output in COMB (keys, a dog repeller) at higher volume; the waterfall
showed nothing above about 40 kHz.

`work/patch5/#PortaX8_0223.203` (B223, SHA-256 `36f9b8ef…09800f2481`). Changes
from step 6:

- **No more starving.** Each DSP pass stops after 8 ms of wall time, then
  draws (if due) and sleeps 4 ms, so a mode that cannot keep up drops input
  ("lost" rises) instead of freezing the unit.
- **Output gain.** The app's output gets +18 dB, with a -6 dBFS ceiling,
  before the stock headphone gain: bat calls and microphone noise are often
  40 to 60 dB below full scale.
- **MARK.** With the bat screen closed, MARK presses are held back; three
  within 1.5 s, each within 0.5 s of the last, open the bat screen, and
  otherwise the held presses go on to the stock app 0.5 s after the last, by
  calling the stock key handler from task 1 with a MARK message. So the
  trigger works in MANUAL, and a single mark lands half a second late. With
  the bat screen up, MARK goes only to the bat app (a stock pop-up there would
  be hidden, and would take the keys while touch is off).
- **Figures.** Three lines across the top of the bat screen: task, key hook
  rate, DSP and drawing shares, and the core clock (from the Cortex-M7 cycle
  counter, which the audio hook turns on); the share of all cycles spent in
  the stock audio callback and in the patch's part of the audio hook, the
  ring levels, underruns and dropped input; and the peak level of each of the
  12 input words, in dB below full scale, to settle which word is which input.
- **Faster.** Both rings are now in cached memory (the input ring in the patch
  region, the output ring at 0x865e2000 in a cached gap no stock code refers
  to), the app redraws 10 times a second, and the frame goes to the display
  buffer in one block copy.

**What to read off.** With a microphone on input 3 only, which word's figure
rises when you rub or tap the microphone; and in each mode the "dsp", "draw",
"core" and "stock" figures, and whether "lost" keeps rising.

## Step 8 test file: hot code in ITCM, hot state in DTCM (installed 2026-11-03: HET keeps up)

**Result.** HET kept up: "dsp 53% draw 15%", "dry 2 lost 0" (from 73% in
step 6). PITCH did not ("dsp 78%", input lost, stuttering noise). The core
runs at 600 MHz, and the stock audio callback alone takes 32% of the cycles at
192 kHz, the patch's part of the audio hook 4%. Input word peaks with
microphones connected: word 0 (input 3) -68 dBFS, word 6 (input 4) -61 dBFS,
the low-gain words about -78, inputs 5 and 6 about -78, inputs 1 and 2 zero.
The waterfall showed steady lines near 37 kHz and 72 kHz, probably the X8's
known ultrasonic hum. HET and COMB are the priority from here; PITCH is set
aside.

`work/patch6/#PortaX8_0224.203` (B224, SHA-256 `e9e3e7fc…bee7b16c`). The FlexRAM is
288 KB of ITCM and 224 KB of DTCM (IOMUXC_GPR17 = 0xffffeaaa, set by
0x80e3f958). The stock ITCM code ends at 0x31a92 and the stock DTCM data,
zeroed ranges and main stack end at 0x20011cd8, leaving about 90 KB and 152 KB
that no stock code refers to (Ghidra finds no references, and the raw words
that look like addresses there are instruction bytes or image data). Both are
single-cycle memories, with no cache to miss.

- **Hot code in ITCM.** The linker script places the app's processing (36 KB,
  most of the DSP inlined into it), the DSP library, the FFT, libm, the
  snapshot builder and the input loop, 55.8 KB in all, to run at 0x31b00; the
  patch stores it after its header and copies it into ITCM on the first
  opening, before anything calls it. The linker adds 21 long-branch veneers
  between SDRAM and ITCM. A checksum of the ITCM code is checked once a
  second; if anything has changed it, the DSP task stops and the screen freezes
  with no message.
- **Hot state in DTCM.** `bat-app` now takes its large buffers (waterfall,
  snapshot history, snapshot: 136 KB, in SDRAM) from the caller, so the app's
  own state (43 KB), the input ring (64 KB) and the DSP task's stack (32 KB)
  fit in DTCM from 0x20011d00.
- **Processing.** Passes process until they catch up again, for at most 30
  ms; input waiting beyond 4,096 frames (21 ms) is then dropped, so a mode
  that cannot keep up plays current sound with gaps. The task sleeps 2 ms
  after each pass.

**What to read off.** The same figures as step 7, in each mode: whether
"dsp" has dropped from about 73% in HET, whether PITCH now keeps up, and
whether "lost" stays still.

## Step 9 test file: the BATS tile, recording, pop-ups (installed 2026-11-03: works)

**Result.** Tapping BATS opens the bat screen over MANUAL. MANUAL's phantom
power question shows first (the pop-up handling gives it the display) and the
bat screen follows once it is answered. REC works as in MANUAL: the REC LED
blinks in standby and lights while recording. Holding HOME returns to the
LAUNCHER. Debug strip: app 2, st 1, dsp 55%, draw 14%. Audio, headphones and
the wrong-rate notice were not tried. The owner asked for PLAY instead of MARK
x3 to switch screens (MARK x3 left marks in takes), touch for the mode buttons
and HET tuning, the waterfall from 0 Hz, and a 1:1 mode: step 10.


`work/patch7/#PortaX8_0225.203` (B225, SHA-256 `384bfbf2…7d114cfe`). The bat
screen now opens like an app and works over MANUAL's recorder.

- **BATS tile.** The TUNER tile's handler ends with a tail call
  `b.w 0x80d6946c` (the Qt bridge setter, property 6, Qt app 7) at 0x81732c10;
  the patch retargets it to `launch_hook`, which asks for Qt app 1 (MANUAL, C
  app 2) instead and notes the tap. Task 1 opens the bat screen once the app
  byte 0x81e8ca90 changes (or after 0.5 s if it already said MANUAL; it gives
  up after 5 s). The tile's title and description are the patch's strings: the
  tool repoints the English literal and all 10 language pointers of each, and
  changes the English length in `mov.w r1,#length<<8` (launcher.md section 6).
  The tile keeps the tuner icon, and the TUNER app can no longer be opened
  from the LAUNCHER.
- **Closing.** The bat screen closes when the app byte changes from the app it
  was opened in, so holding HOME returns to the LAUNCHER as in the stock apps.
  A short HOME press goes on to the app (it stops a take or playback). MARK
  three times still shows or hides the bat screen in any app; on the LAUNCHER,
  HOME also closes it.
- **Recording.** REC goes to MANUAL as before. A second key hook replaces the
  recording screen's handler (literal 0x80dd3a24, 0x80dd3f9d), which the
  firmware installs from record standby to the end of a take, so the wheel,
  PLAY and MARK x3 keep working during a take. During a take MARK also goes on
  to the recorder at once, so the file gets a mark where it was pressed (a
  triple leaves two). The status bar shows the recorder's real state from
  0x8196a3e5 (stopped, standby with a blinking dot, recording, paused) and the
  take's length from the recorder block, read directly rather than through
  `FUN_80dae75c`, which writes.
- **Pop-ups.** Pop-ups (No Card, No Armed Track and so on) install their own key
  handler, so they used to sit hidden under the bat screen and take the next
  presses. While task 1's state byte 0x8196a3e0 is 6, the DSP task gives the
  display and touch back; the bat screen returns when the pop-up closes.
- **Sample rate.** Below or above 192 kHz the app gets no input, so a notice
  over the waterfall gives the current rate and how to change it (record rate
  0x81cbe678).
- **Modes.** PLAY cycles HET, COMB, FD and TE; PITCH is hidden on the X8.
- **Debug strips.** Both strips now show `app` (the app byte), `st` (task 1's
  state) and `rec` (the recorder byte).

**What to check.** Tap BATS: does the bat screen open by itself, and what does
MARK x3 show underneath (MANUAL, the tuner, or something half-drawn)? Press REC
twice (standby, then recording) with the bat screen up: the status bar should
blink, then turn red and count; after stopping, is there a 192 kHz file on the
card, with marks where MARK was pressed? Do the wheel and PLAY work during the
take? Does a pop-up (REC without a card) show and then give the bat screen back?
Does holding HOME return to the LAUNCHER? At 48 kHz, does the notice show?

## Step 10 test file: PLAY switches screens, touch, 0 Hz, 1:1 (installed 2026-11-05: works)

**Result.** Works: touch, PLAY swapping screens and the 1:1 mode behaved as
expected. HET, and maybe 1:1, seem slightly stuttery during a take; not yet
checked again. The owner asked for the bat app to have its own launcher tile,
so that TUNER keeps working, and for a second tile to play existing recordings
through the bat app: step 11. Still to do: listen to inputs other than 3 and 4,
ideally the ones MANUAL has selected.

`work/patch8/#PortaX8_0226.203` (B226, SHA-256 `006146be…0c17955e`).

- **PLAY** swaps between the bat screen and MANUAL's own screen, in the app
  BATS opened (MANUAL's own playback is not used there; a short HOME press
  stops playback if it starts some other way). MARK x3 is gone, so the bat
  screen opens only from the BATS tile. MARK with the bat screen up marks the
  bat app (in TE, captures a call), and during a take also marks the file;
  with the bat screen hidden, MARK goes to MANUAL unchanged.
- **Touch.** Touch polling now stays on. The patch retargets the touch poll's
  only call to Qt (`bl 0x80e0364a` at 0x80df501a, task 9) to `touch_hook`:
  while the bat screen is up, touches go to the bat app (the release of a touch
  Qt saw start still goes to Qt). A touch down is a tap (mode buttons, the
  menu button, the settings screen, tuning on the waterfall); moving the
  finger on the waterfall keeps tuning HET or COMB. Whether the poll's x and y
  are screen pixels (320 x 480, portrait) is not known: the second debug line
  shows the last touch ("touch down x,y").
- **Waterfall** from 0 to 96 kHz (was 15 to 96 kHz).
- **1:1 mode** plays the input unshifted, for audible sound and to check that
  the input works. PLAY no longer cycles modes; tap the buttons.

**What to check.** Do taps land where the finger is (mode buttons, the menu
button at the top left), and does dragging on the waterfall in HET move the
tuning line? Does PLAY swap screens both ways, also during a take? With mics
and headphones: is there sound in 1:1 and HET, and does the 0 to 20 kHz part of
the waterfall show audible sound?

## Step 11 test file: BAT DETECTOR and BAT PLAYBACK tiles, TUNER back (built 2026-11-05, never installed: superseded by B229)

`work/patch10/#PortaX8_0228.203` (B228, SHA-256 `6e24482a…c3b6f402`). B227
(`work/patch9`) was the first build of this step; a review found that a tap
in delete mode could delete a preset hidden behind a bat tile, so it was
never installed.

- **Tiles.** The bat app moves from the TUNER tile to the launcher's USER
  SETTINGS 2 and 3 tiles, now BAT DETECTOR and BAT PLAYBACK. TUNER is stock
  again. A ninth app tile would need new compiled Qt code, but the three USER
  SETTINGS tiles are shown only while their slot holds a saved preset. The
  patch replaces the bridge's slot getter (0x80d6a238, the only source of the
  launcher's slot properties) so that slots 2 and 3 always report a MANUAL
  preset, and wraps the launcher's title, six description lines and title
  position so that those two tiles look like app tiles with the patch's texts.
  Both tiles show MANUAL's icon (the icon binding's default). USER SETTINGS 1
  is unchanged.
- **Opening.** The two tiles' handlers end with `b.w 0x80d6a1c0` (load preset
  slot r1); the patch retargets both to `tile_hook`, which opens MANUAL as the
  MANUAL tile does (bridge property 6 = 1), and the bat screen follows as in
  step 9. No preset is loaded. The tap also sets bridge property 4 to 0 (from
  the slot's MANUAL value), as the MANUAL tile does.
- **Presets.** The first free slot (0x80d6a252, read by the apps' save
  screens) now offers only slot 1, so a save cannot go to a slot hidden behind
  a bat tile; with slot 1 in use the save screens see no free slot, as with
  all three in use on a stock unit. A preset already saved in slot 2 or 3 is
  hidden. The bat tiles are never deleted: in delete mode they keep their
  icon and show no delete badge or delete label, a tap ends delete mode (as a
  tap on an app tile does) and opens the tile, and the delete listener ignores
  slots 2 and 3. Since the launcher now always sees a slot in use, delete mode
  can be entered with no real preset, and deleting the last real preset no
  longer ends it by itself.
- **BAT DETECTOR** is the step 10 bat screen, now titled BAT DETECTOR, with
  the tile's name in the wrong-rate notice.
- **BAT PLAYBACK** (experimental). The bat screen is titled BAT PLAYBACK. The
  app hears the X8's own output instead of inputs 3 and 4: the audio hook reads
  the output block after the stock callback and divides by the output gain
  (frame 0 by the gain before the stock routine's once-per-block update), then
  replaces it with the app's output as before. Until a file plays (DSP byte
  0x2a2d9 is 1), MANUAL's output is the live input mix, so the app hears
  silence then. PLAY goes on to MANUAL's player (play or pause the current
  file) and, from MANUAL's screen, brings the bat screen back. A short HOME
  press goes on (it stops playback) and shows MANUAL's screen, to choose
  another file. The output level setting does not change what the app hears.
  While a file plays or is paused, the wrong-rate notice checks the converter
  rate, which follows the file, and says to choose a 192 kHz recording. The third debug
  line shows the engine state (0x81cbe780: 1 playing, 2 recording, 0 idle or
  paused), the DSP play byte, the converter rate and the level the app hears. The status bar
  still shows the recorder, not the player.

**What to check.** Are both tiles on the LAUNCHER, with the right titles and
descriptions placed like an app tile's? Does tapping each open MANUAL and
then the bat screen? Does TUNER work again? In delete mode (press and hold
the LAUNCHER), do the bat tiles keep their icon with no badge, and does a tap
end delete mode and open them? In BAT PLAYBACK with a 192 kHz file: before
PLAY the level on the debug line should be -99; does PLAY start playback
(engine 1, play 1, a level other than -99; a paused file shows engine 0,
play 1)
with bat sound in the headphones, does PLAY pause it, and does a short HOME
press show MANUAL's screen? If playback has its own key handler (as recording
does), the wheel and HOME may not reach the patch while a file plays. With a
48 kHz file, does the notice ask for a 192 kHz recording? With a preset in
USER SETTINGS 1, what does SAVE USER SETTINGS do?

## Step 12 test file: the bat app hears the inputs turned on in MANUAL (built 2026-11-06, never installed: superseded by B231)

`work/patch11/#PortaX8_0229.203` (B229, SHA-256 `40435549…105dd302`). Includes step 11,
which has not been installed either.

- **Which inputs.** BAT DETECTOR now hears two of the inputs turned on in
  MANUAL (the red tracks on its INPUT screen), through MANUAL's INPUT SELECT
  assignment, read about 10 times a second, so a change takes effect when you go
  back with PLAY. All six tracks are on by default. If more than two different
  inputs are on, it takes inputs 3 to 6 and EXT IN first, in track order, then
  inputs 1 and 2 (the included mics' jacks), so the default is inputs 3 and 4 and
  mics on other inputs need the unused tracks turned off. With one input on, the
  app hears that input alone. With none on, the X8 powers its inputs down, so the
  app hears silence and a notice covers the waterfall.
- **On screen.** The meters are labelled with the inputs heard (1 to 6, EL and
  ER for EXT IN, L and R in BAT PLAYBACK); with one input there is one meter.
  Listen to shows Both inputs, or the input's name (Left and right, Left or
  Right in BAT PLAYBACK), and has no buttons with one input.
- **Debug line.** The third debug line starts with the on-track bits and the two
  input frame words heard, then gives the level of words 0 to 11 in order, for
  example `on 3f w0,6 dB 40 99 ...`, so all twelve now fit on the screen.
- **Polarity.** INPUT 3-4 and INPUT 5-6 are inverted in the raw words; inputs 1
  and 2 and EXT IN are not. The patch reads the raw words, so this matters only
  for Both inputs with one input from each group.
- **ITCM.** `process_input` was inlined into code in SDRAM, so the linker script's
  pattern for it matched nothing. It now runs from ITCM as intended, which may
  help the stutter noted in step 10.

**What to check.** With mics on inputs 3 and 4 and every track on, are the meters
labelled 3 and 4, with sound? Turn off tracks 3 and 4 on MANUAL's INPUT screen
with mics on 5 and 6: do the meters say 5 and 6, and is the sound from them?
With one track on: is there one meter, and sound from that input? Use INPUT
SELECT to put INPUT 5-6 on tracks 1-2: do the labels still say 5 and 6? With a
mic on input 1 or 2 alone, does it work at 192 kHz, and how far up does it reach?
With every track off: does the notice show, and what do words 0 and 6 read on the
debug line? Is the stutter during a take better?

## Step 13 test file: MANUAL's mix, debug figures on a switch, auto level, bat glyph (built 2026-11-06, installed: field report under Step 14)

`work/patch13/#PortaX8_0231.203` (B231, SHA-256 `ee5d9a37…cd05d248`). Includes steps 11
and 12.

- **Listen to** now chooses between MANUAL's mix and the raw inputs: MANUAL's
  mix (the default), Mix, left side, Mix, right side, then the two inputs from step
  12 (both, or either). The mix is the headphone signal, after MANUAL's faders, pans and
  dual-gain merge; the audio hook reads it from the output block as BAT PLAYBACK
  does. The meters say L and R for the mix. The raw inputs are read before the
  mixer, so faders do nothing to them. Which is better, and whether ultrasound
  survives the mix path, is what this build is for.
- **Formats.** Both reach the app as a 32-bit integer and then a 32-bit float.
  A raw input is the word of the path that follows the input gain, and clips at
  its full scale. The mix comes from the merged 32-bit float tracks, which can go
  above 1.0 as the recorded files do, through the faders and pans, and is then
  clamped to full scale before the output. For inputs 3 to 6 the merged value is
  on the raw word's scale and peaks D dB above it, D being the gain set (at most
  35 dB). So at a fader of 0 dB the mix clips at the same level as the raw word,
  and pulling a fader down gains headroom only up to D dB, so none at a gain of 0.
  For inputs 1 and 2 the mix is (gain - 20) dB relative to the raw word, gain being
  the value set, 0 to 36 dB. Tracks on one side add up, so several together clip
  sooner. By default tracks 1, 3 and 5 are hard left and 2, 4 and 6 hard right at 0
  dB, so a single mic on input 3 is at the raw word's level on the left and silent
  on the right. The default Listen to averages the two sides, -6 dB, which is the
  same as both raw inputs with one active.
- **Silent mix.** When the firmware has the input of every track that is on muted,
  and the reason is one of these two, a notice covers the waterfall. One of MANUAL's
  settings pages left open under the bat screen comes first: the firmware mutes the
  inputs on most of them (ITCM 0x161ec, page byte 0x2a2d1), and ignores REC until it
  closes. Otherwise, with REC PAUSE on (settings+0x194 is 0) and the recorder stopped,
  the fix is REC. The brief mute while an app opens has no notice. The patch reads
  the mute words at 0x29e5c + 0x14 per channel. Whether the raw inputs carry sound with REC PAUSE on
  is not known; no reader of settings+0x194 that the review checked turns input power
  off directly, but the return to the app screen skips `FUN_80da5e94` in that state.
  In MANUAL's default, REC from stop enters the recording guide (transport 9, or
  standby without the guide); the status bar shows it as standby.
- **Debug figures** are off by default, with a switch on the settings screen, and
  replace the last-call panel, so the menu button stays visible. The strip on
  MANUAL's and the LAUNCHER's screens follows the same switch. While they are off
  the interrupt does not measure the input words. Line 1: mode, what is heard, the
  recorder's state, the converter rate, and `auto` if Auto volume is on. Line 2: CPU
  % for the stock callback, the rest of the hook, the DSP task (and its highest
  since the settings changed) and drawing. Line 3: output underruns and lost input
  frames since those settings changed, with the seconds, and the ring levels. Line
  4: on-track bits, the mix's level or the two words heard, then words 0 to 11 in
  dB. Changing the mode, what is heard, Auto volume, the recorder's state or the
  tile restarts the counts, and so does each opening of the bat screen, including
  coming back with PLAY.
- **Auto volume** (off by default, settings screen) changes the headphones only: a
  gain at the end of the app's processing, +24 to -24 dB, aiming for -12 dBFS. The
  level of a call fades with a 1.5 s time constant, so calls in a pass keep the gain
  steady and it rises about 6 dB per second after a sound stops. The gain falls with
  a 1 ms time constant, so the first call after a quiet spell can reach the output
  ceiling for a few ms.
- **Tile icon.** Both bat tiles show a bat from the Oversample logo. The launcher's
  icons are alpha masks drawn in white, so it is one colour, 38 x 34 px
  (`tools/make_glyph.py` writes `bat_glyph.rs`). The patch replaces the two tiles'
  image, height and width bindings. **This is the riskiest part of the build.** If
  the launcher hangs when a bat tile comes into view, recover as in "If it goes
  wrong" in step 3: remove the batteries and USB power, then start update mode.
  B229 has no glyph.
- **Settings screen.** The two stepped panels are 10 px shorter to fit the row of
  two switches.

**What to check.** Both tiles show the bat, centred. In BAT DETECTOR with mics on
inputs 3 and 4 and MIC off: step Listen to through the mix and the inputs and
compare the waterfall above 20 kHz, the noise and the sound. Does ultrasound
survive the mix? Pull a fader down and pan a track: does the mix follow? With REC
PAUSE on and stopped: does the notice show, and is there level on the raw inputs?
Leave a settings page open and press PLAY: does the page notice show? Turn on Debug
info: do the lines update and fit? Record in each mode and note CPU,
dry and lost. Turn on Auto volume: are quiet calls lifted without too much hiss
between them?

## Step 14 test file: headphones keep playing during a take, cheaper analysis, Auto volume with a noise limit, Bats only (built 2026-11-06, never installed: superseded by B233)

`work/patch14/#PortaX8_0232.203` (B232, SHA-256 `47cc597a…d010bdb2`). Includes steps 11
to 13. No hook, table word or header field changed, so `BUILDS` in `tools/x8patch.py` is
the same as for B231. Nothing in this step has run on a unit. Every figure below is
from a host build, a model or the firmware listing, and estimates are marked.

**Field report on B231** (a real unit, debug strip on, tracks 3 and 4 on). Headphones
were choppy while recording and fine on standby. While recording, the waterfall showed
bright vertical full-band lines, and the detector put tick marks under them. Standby
had neither.

| State, mode | irq | hook | dsp (max) | draw | dry | lost | seconds | ring in | ring out |
|---|---|---|---|---|---|---|---|---|---|
| Standby, 1:1 | 31 | 6 | 55 (57) | 17 | 0 | 0 | 12 | 1,912 | 6,080 |
| Standby, HET | 31 | 6 | 57 (60) | 17 | 0 | 0 | 11 | 1,900 | 7,300 |
| Recording, 1:1 | 43 | 7 | 71 (74) | 21 | 27 | 224,864 | 16 | 5,624 | 6,792 |
| Recording, HET | 43 | 7 | 72 (74) | 18 | 53 | 458,564 | 19 | 3,704 | 4,560 |

**Diagnosis.** Confirmed from the code and tests, not on a unit:

- dsp and draw are shares of wall time in a task at priority 16, so they include time
  taken by the interrupt and the recording tasks. The app's real work on standby was
  about (55 + 17)% x (100 - 37)% = 45% of the CPU. While recording the interrupt and hook
  take 50%, and the SD card writes take more, so the app got about 42% (an estimate).
  It fell behind by 7 to 12%, which matches lost / 192,000 per second (14,000 and 24,000
  a second).
- `drop_backlog` threw away input after each pass, so the app heard a jump in the signal:
  a click in the headphones and a wide-band line on the waterfall. A test confirms that
  such a jump, with no restart of the analysis, gives a false call.
- The listening mode was not the load: analysis was about 92% of `BatApp::process` on
  the host, which is why HET and 1:1 differed by 2% of wall time.

Corrected or added:

- Dropping input never helped the headphones. The frames in the two rings stay constant
  while they run, and that total is the longest hold-up of the task that the headphones
  survive. Each drop lowered it, and only an underrun raised it again. So B231's drops
  probably caused some of its underruns, as well as the jumps (from a model, not measured).
  At SD 16 to 20% of wall time, that model of B231 gives 2.4 to 2.8 dry a second, against
  2.8 in the field for HET.
- B231's `lost` added two different things, drops by the task and frames that did not
  fit in the ring. The strip now shows them separately.

**What changed: less work while recording.**

- `FFT_HOP` goes from 128 to 192, 1,000 FFT columns a second. Hop 256 loses calls and hop
  192 does not. Bat calls in 238 library recordings: 5,399 at hop 128, 5,387 with the
  same hop started 64 samples later (the size of the change from column timing alone),
  5,486 at 192, 4,495 at 256. False bat calls in 91 minutes with no bats: 474, 491, 489,
  319. Length readouts now step in 1 ms, and snapshots have 10 columns per 10 ms.
  `HISTORY` goes from 256 to 192 columns, and `Buffers` from 136 to about 120 KB.
- `to_pixels` runs once per waterfall column on a per-bin maximum, not on every FFT
  column. A bin-to-row table replaces per-bin float maths. The waterfall draw loop has no
  modulo and no per-pixel bounds check. The analysis closures and `Meter::update` are now
  in ITCM (they had landed in SDRAM).
- Host cost in ms per second of audio, with auto-vectorisation off, since the M7 has no
  SIMD. These are proportions, not X8 figures.

| Mode | B231 | B232 | Share | Estimated need on the unit | Margin against 42% |
|---|---|---|---|---|---|
| HET | 12.27 | 5.30 | 43% | 20.5% | 2.0 times |
| COMB | 13.33 | 6.61 | 50% | 24.6% | 1.7 times |
| FD | 15.76 | 8.91 | 57% | 31.4% | 1.3 times |
| TE, waiting | 11.66 | 4.75 | 41% | 19.3% | 2.2 times |
| 1:1 | 11.61 | 4.75 | 41% | 19.3% | 2.2 times |

  The estimates assume Auto volume is off; On or Bats only adds about 3 to 4% of CPU (an
  estimate). A busy pass adds about the same for its snapshots.
- 5 redraws a second while the transport is recording, 10 otherwise. A redraw waits while
  more than 5,120 frames are waiting, for at most 0.5 s.
- The frame is drawn, then a catch-up pass of at most 10 ms (`CATCH_UP_BLOCKS`) runs,
  then the frame is copied to the display, so input does not wait for the whole frame.
  The longest time before the task sleeps goes up by about 10 ms, which only Qt and the
  settings save task can notice.

**What changed: when the task falls behind anyway.**

- **Analysis skip.** Above 5,120 frames waiting (26.7 ms) the app stops analysing, and
  below 2,048 it starts again. HET, COMB, FD, PITCH and 1:1 are bit-identical with or
  without the skip (tested, including with Auto volume on). TE is too, except that it
  does not auto-trigger on a call during a skip; MARK still works. Skipped time shows
  as dark grey columns (`WF_NO_DATA`) with no ticks, each about 3 ms longer than the skip,
  because a restart needs one 512-sample window.
- **Drops.** Input is dropped only when more than 6,144 frames are waiting (`BACKLOG_FRAMES`)
  and the two rings together hold more than 14,336 (`MOST_HELD_FRAMES`, 75 ms), and only
  down to that total. The rings hold 8,192 until an underrun, so a hold-up by a recording
  task no longer drops anything. In the model, 32 ms hold-ups every 250 ms for 10 s gave
  the earlier rule of dropping on input level alone 2,828 frames dropped in 17 jumps and 2
  underruns, and this rule nothing lost and no underruns. With random hold-ups, this rule
  matched never dropping within 1 underrun a minute, and the earlier rule gave 10% more to 3
  times as many.
- **Joins.** After lost input (`input_lost`, from a drop or from frames that did not fit
  in the ring) the sound passed to the listening modes and the TE recording fades
  from where it stopped, over 64 samples. It has to come before the modes, because a step
  in the input passes through their mixers and filters. Biggest step after a 2,048-frame
  jump, against the biggest in the 0.1 s before, median and worst, on 261105_0086: HET
  +5.8 / +22.1 dB on B231, -5.6 / +7.9 dB now; COMB -2.7 / +16.1, -5.9 / +8.0; 1:1
  +26.7 / +40.4, -1.4 / +6.4. A jump in a TE recording no longer raises the biggest step
  in its playback.
- **Underruns.** If the output ring still runs dry, the output falls away from its last
  sample (60 dB in 0.5 ms) instead of stepping to zero, and fades in over 64 samples when
  it starts again. This adds about 12 instructions per block to the hook on its usual path
  (read from the disassembly), about 0.1% of the CPU (an estimate). The silence itself
  still lasts at least 43 ms, while the ring refills.
- **Analysis after a gap.** `SpectrumAnalyzer::skip` restarts the window and keeps the
  sample count, so no column spans a gap and times stay true. `CallDetector::gap` keeps the
  floor. A call still loud when the gap began waits for the first column after the gap.
  If that column is quiet, the call is reported at the length it had reached. If it is
  loud, the sound is taken to have continued, so a steady sound reaches the 100 ms limit
  and becomes background however often it is cut. With 16 ms skipped every 100 ms, a
  steady 6 kHz wide sound gave 253 false bat calls and a gate open 84% of the time before
  this rule, and now none, 0.7%. The cost is that two calls either side of a gap can be
  reported as one. Bat calls missed on 0066 at the same skip pattern did not change (19).
- **Regular pulses.** A run of 8 or more detections with the same spacing within 1 ms, peak
  within 1.5 kHz and up to 3 in a row missing now counts as a steady tone (`CallKind::Tone`),
  because these are not bats. In 286 recordings, runs in recordings of bats stopped at 5.
  12 recordings had runs of 7 to 445, spaced about 10, 17, 33 or 400 ms, at one frequency
  each. Some of those spacings fit the mains, so they may be electrical interference; that
  has not been checked. 261105_0082 goes from 3,572 bat calls to 0, and its Bats only gate
  from open 95% of the time to 0.5%. 261105_0081 goes from 1,134 to 4. Bat calls changed in
  10 of the 286 recordings, none of them the bat walk or the roosts:

| Recording | Bat calls without the rule | With it |
|---|---|---|
| 261105_0082_3-4 | 3,572 | 0 |
| 261105_0081_3-4 | 1,134 | 4 |
| 260225_0051_2 | 1,015 | 855 |
| 20260130_233618 | 462 | 277 |
| 260225_0051_5-6 | 314 | 272 |
| 20260131_205322 | 107 | 67 |
| 20260130_222228 | 94 | 55 |
| 260225_0052_5-6 | 69 | 64 |
| 261105_0083_3-4 | 62 | 26 |
| 261105_0084_3 | 36 | 12 |

  What made these sounds has not been identified. Please check them against what you know of
  those nights. A constant-frequency bat calling at perfectly regular spacing for 8 or more
  calls would now count as a tone. The survey found none, but a test of exactly that case
  (`narrow_calls_with_gaps_between_them_are_bat_calls`) had to be shortened from 10 calls to 7 to
  keep passing. The first 7 pulses still count as bat calls, so such a sound opens Bats only for
  about a second when it starts. A pulsed sound with changing spacing, such as a cricket, is still
  taken for bat calls. The Steady tones row still describes only tones.

**Debug strip.** Line 3 is now `dry 0 lost 0 skip 0 in 12 s | ring in 1900 out 7300`.
`lost` counts frames that did not fit in the input ring, in steps of 4. `drop N` appears after
it only once the task has dropped input, because this should almost never happen. `skip`
counts chunks of 256 samples (1.33 ms each, 750 a second) not analysed. `dsp` now includes
the catch-up pass, `draw` covers drawing and the copy, and `ring in` is read before the
catch-up pass. Line 1 says `auto on` or `auto bats only`. All counts restart when the
settings change. Line 3 fits the 320 px screen at realistic counts, 317 px with `drop` showing. At
every count's old maximum it is 329 px wide without `drop` and 365 px with it, and the end of the
line is cut off.

**Auto volume** is now a row of three choices on the settings screen, Off, On and Bats only.

- **On** runs a gain stage that aims for -12 dBFS at the headphones, as in step 13, and
  also limits the gain so the background noise comes out at most 36 dB below that
  (`NOISE_BELOW_TARGET_DB`), about -46 to -48 dBFS. That can take the gain below 0 dB. The
  floor follows the 10 ms level of the output (`FLOOR_WINDOW_S`), in dB, rising with a 2 s time
  constant and falling with 0.5 s, so a 5 ms call 40 dB above it raises it about 0.2 dB. Windows
  below -120 dBFS (`SILENCE_DB`) leave it alone, so sound after a digital mute is not lifted.
  Changing the mode or Listen to sets the floor again from the next window, so the old mode's
  level does not apply for seconds. After HET to 1:1, the output reaches -40 dBFS in about 2 s. A
  new steady sound takes about 6 s to settle. FD and TE have no floor, so On matches step 13
  there: most of what TE plays is low frequencies slowed below hearing, and the floor
  would take the median above 300 Hz down by 9 to 21 dB.
- **Bats only** is On plus a gate that is silent between calls. It opens on any kind marked
  on the settings screen, and on a `Single` at least 18 dB above the floor if Bat calls is
  marked. It opens in 5 ms (`GATE_OPEN_S`, square law, no step), stays open 0.6 s after an
  unconfirmed call and 1.0 s after a confirmed bat call (`GATE_HOLD_S`, `GATE_HOLD_BAT_S`), and
  closes in 200 ms. The hold counts only analysed sound, so a skip does not close it. The
  event arrives after a call ends, so typically the first 2 calls of a pass are not heard.
  TE ignores the gate.
- Levels at the headphone stage at the stock headphone gain, B231 to On. HET is tuned to the
  median bat peak, or 45 kHz. Quiet gain and noise are the median of quiet 10 ms windows. Call
  peak is the median peak of each detected call. These are judged from figures, not by ear.

| Recording | Mode | Quiet gain, dB | Noise, dBFS | Call peak, dBFS |
|---|---|---|---|---|
| 261105_0086, night, no bats | HET | +24 to +18.4 | -40.6 to -46.4 | -26.3 to -33.0 |
| | COMB | +12.5 to -6.0 | -28.0 to -45.8 | -20.1 to -34.1 |
| | 1:1 | -0.4 to -22.1 | -24.8 to -45.4 | -20.3 to -36.5 |
| 260315_0067, bat walk, low input gain | HET | +24 to +24 | -56.2 to -56.2 | -38.9 to -39.1 |
| | COMB | +24 to +12.0 | -34.6 to -46.3 | -22.9 to -34.4 |
| | 1:1 | +18.1 to -3.3 | -24.6 to -45.9 | -16.8 to -37.8 |
| web/samples/0066 | HET | +24 to +24 | -55.8 to -55.8 | -37.3 to -37.3 |
| | COMB | +23.8 to +8.6 | -32.2 to -46.4 | -22.1 to -35.1 |
| | 1:1 | +13.3 to -6.8 | -25.6 to -46.1 | -17.2 to -38.7 |
| web/samples/roost-54khz | HET | +1.7 to -7.7 | -38.7 to -48.2 | -17.3 to -28.0 |
| | COMB | -8.0 to -23.9 | -30.4 to -46.3 | -17.7 to -32.5 |
| | 1:1 | -18.7 to -24.0 | -25.6 to -31.3 | -18.5 to -22.8 |
| 260319_0069, 392 s, no detections | HET, COMB, 1:1 | +24 to +24 | -59.4, -51.3, -51.7, unchanged | |

  Calls get quieter along with the noise, because a call must be 36 dB above the background
  to reach -12 dBFS. "Auto volume got quiet" is the likely first reaction. On the loud roost
  file, 1:1 sits at the -24 dB limit.

| Bats only, HET | Open | Openings a minute | Bat calls heard whole | Missed per pass, before / after the first heard |
|---|---|---|---|---|
| 260319_0069, nothing | 0% | 0 | none in file | |
| 261105_0086, night, no bats | 1% | 0.8 | none in file | |
| 261105_0082, regular pulses | 0% | 0 | none in file | |
| 260225_0053, daytime, no bats | 3% | 1.6 | 38 of 70 false ones | |
| 260225_0054, daytime, no bats | 8% | 3.3 | 260 of 415 false ones | |
| 260315_0067, bat walk | 43% | 6.2 | 1,020 of 1,076 | 2.00 / 0.43 |
| web/samples/0066 | 37% | 4.3 | 95 of 98 | 1.50 / 0.00 |
| web/samples/roost-54khz | 49% | 5.0 | 54 of 56 | 2.00 / 0.00 |
| web/samples/roost-echolocation | 100% | 4.0 | 273 of 274 | 1.00 / 0.00 |

**Silent mix notice.** It is now a small solid box in the waterfall's top left corner, and the
waterfall stays in view. With REC PAUSE on and stopped: `Press REC once to listen`. With a page
open in MANUAL: `Press PLAY and close the page open in MANUAL to listen`, on two lines, which also
covers the INPUT screen. With REC PAUSE off, stopped, on MANUAL's main page, after the mix has
been muted for 4 s (`MUTE_NOTICE_AFTER_S`): `Press REC to record and listen`. The firmware
analysis says this last case should not happen. The 4 s is longer than the mute while an app
opens: the firmware mutes every track while it powers up an input rail (`FUN_80da6f98`, 900 ms a
rail, adding the time left from the rail before, up to about 2.9 s), which it does when the last
app left that rail off.

The help line above the switches now reads `If on: marked on the waterfall, played in TE, heard in
Bats only.`

**Tools.** New `bat-app` examples: `hop_compare` (hops against each other, with the null
test) and `auto_volume` (the tables above). `calls.rs` takes `HOP=`, and `screenshot.rs` takes
`SKIP=`, `AUTO=` and `MIX=stopped`. ITCM is 61.3 of 89.2 KB and DTCM 138.4 of 152.8 KB.

**What to check.**

- With Debug info on and mics on inputs 3 and 4, record for about a minute in each mode. Are the
  headphones continuous? Note `dry`, `lost`, `drop` and `skip`. Predicted while recording (an
  estimate): HET dsp about 33, 1:1 about 31, COMB about 42, FD about 57, draw about 10, `lost` and
  `dry` near 0. On standby, dsp about 23 to 25 and draw about 16.
- Record a take on B231 and note the times of the bright lines on the waterfall. On a computer,
  look at the WAV at those times. The clicks should be absent from the file, which means the
  lines came from the patch and the recording was not affected. A click in the file would mean
  the recording is affected too, so stop using these builds for takes and report it. Check a B232
  take the same way at any grey columns.
- While recording, are there grey columns, and how many? `skip` above 0 with `lost` at 0 means
  analysis stopped and the sound carried on. FD is the mode most likely to skip.
- Does the screen feel too slow at 5 redraws a second, and do REC, MARK and touch still respond?
- Does the unit power off normally during a take? Qt waits up to about 10 ms longer in the worst case.
- Auto volume On, in quiet, in HET, COMB and 1:1: is the hiss acceptable, are calls loud enough, and
  is 36 dB right? With REC PAUSE on, does debug line 4 read `mix -99 dB`? If it does not, the floor
  falls during the mute and hiss is loud for up to about 6 s after REC.
- Bats only on a real pass: how many calls go by before the sound starts, and does it stay open
  through the pass? Does walking or handling open it? No recording made while walking with no bats
  has been checked. Does the gate sound clean?
- Does `Press REC to record and listen` ever appear? If it does, note what was on screen before it.
- Open BAT DETECTOR from the LAUNCHER after VOICE with REC PAUSE off: no notice should flash.

## Step 15 test file: stereo headphones in HET, COMB and 1:1 (built 2026-11-07, never installed: superseded by B234)

Install B234 (Step 16) in place of this file. B234 changes MANUAL's mix with one input on or none, and
Step 16 lists those changes. The sizes below are B233's. The rest of this step applies to B234 as well.

`work/patch15/#PortaX8_0233.203` (B233, SHA-256 `659bdb02…eb9a410b`). Includes steps 11
to 14. The last build installed on a unit is B231, so the "What to check" lists of steps 11 to
14 apply to this build as well as the list below. No hook address, table word or header field
changed, so `BUILDS` in `tools/x8patch.py` is the same as for B232. Nothing in this step has run on a
unit, and nobody has heard the stereo. Every figure below is from a host build, a model or the
firmware listing, and estimates are marked.

**What changed.** With both sides chosen in Listen to, HET, COMB and 1:1 play the first input
buffer passed to `BatApp::process` in the left ear and the second input buffer in the right ear.
This covers a pair of inputs, MANUAL's mix, and BAT PLAYBACK's left and right. There is no new setting, and
these three modes no longer have a way to play the average of two inputs. So the Step 13 line
"The default Listen to averages the two sides" now holds only for the analysis and for FD and TE. In
B234, these three modes also play the average on MANUAL's mix with one input on or none (Step 16).

| What | Heard or analysed as | Why |
|---|---|---|
| HET, COMB, 1:1 with both sides chosen | Stereo | The request for this step |
| HET, COMB, 1:1 with one side chosen, or one input on | One chain, copied to both ears | Costs the same as B232 and runs no second filter |
| FD | Mono: the average, or the chosen side | Stereo would need about 46% of the CPU while recording (an estimate), against a budget of about 42%. Figures from the unit decide this: see "What to check". |
| TE | Mono | The recording has one channel of storage |
| PITCH | Mono | Hidden on the X8 |
| Waterfall, detector, classifier, TE recording | Mono: the average, or the chosen side | One analysis runs, on the same signal as B232 |

- **HET and COMB.** Each heterodyne voice has one oscillator shared by both channels and one
  low-pass filter per channel. A shared oscillator keeps the left and right phase relationship
  of the input, so a sound equally loud and in phase at both mics stays centred. Retuning moves
  both channels. The mono path is unchanged.
- **The mix.** MANUAL's mix with both sides chosen is always stereo, even with one input on,
  because the two buffers are the mix's left and right. At the default pans (see Step 13), one mic
  on the mix is heard in one ear only. This is a question for the owner, below.
- **Auto volume.** One gain and one gate for both ears, because separate gains would bring left
  and right to the same level and flatten the stereo image. The envelope follows the larger of
  the two absolute values. The noise floor uses each ear's sum of squares over the 10 ms window
  and takes the larger at the end of the window. A mean of the two squares was tried first and
  rejected: it reads 3 dB low with one ear silent, which put the other ear's noise 3 dB above the
  limit. The limit is 36 dB below the Auto volume target, which is -48.0 dBFS at the headphones.
  The table below has the figures. With the same signal in both ears, each ear is bit-identical to
  B233's one-chain path. With one ear silent, the other ear is. Tests check both, with Auto volume
  set to On and to Bats only.
- **Joins.** After lost input, each ear's input fades from that ear's last sample over 64 samples,
  as the mono signal does in B232. `last_ears` keeps the last sample of each chain up to date, so a
  change between mono and stereo starts from what was heard. If a join and a change from stereo
  to one chain happen in the same chunk, the HET or COMB filter starts from the left ear's last
  sample, because that is what the filter last received, and the TE recording still starts from
  the average, as in B232.
- **A change between one chain and two.** Going to stereo, the second filter takes a copy of the
  first filter's state. Each ear's output then fades from where it was over 64 samples
  (`switch_step`), because the right ear otherwise steps from one filter's output to another's.

| Median RMS of 10 ms windows from 3 s on, louder ear, Auto volume On, dBFS at the headphones (limit -48.0) | B232 | Mean of squares | B233 |
|---|---|---|---|
| 261105_0086 HET, right input silent | -47.9 | -44.7 | -47.7 |
| 261105_0086 COMB, right input silent | -47.0 | -44.1 | -47.0 |
| 261105_0083 HET, right input silent | -47.7 | -45.2 | -47.7 |
| 261105_0083 COMB, right input silent | -47.2 | -44.5 | -47.2 |
| 0066 COMB, right input silent | -47.0 | -44.0 | -47.0 |
| 261105_0086 HET, as recorded | -46.9 | -47.1 | -47.9 |
| 261105_0083 HET, as recorded | -47.3 | -47.9 | -48.7 |
| 0066 COMB, as recorded, channels 5.5 dB apart | -45.9 | -45.0 | -46.3 |

**Compared with a build of B232 (8e7b23b), on six recordings.** Each recording ran in each of the
6 modes, with Listen to on both sides (Both), the first side (First) and the second side (Second),
and with Auto volume Off, On and Bats only. Each combination ran twice: once plain, and once with
wheel turns, MARK, analysis skips, and jumps in the input that the app was or was not told about.

| Check | Result |
|---|---|
| Waterfall, snapshots, detections, last call, TE recording and screen | Bit-identical in all 648 comparisons |
| Output with First or Second in all modes, and with Both in FD, TE and PITCH | Bit-identical (part of the 648) |
| One input on, with Listen to set to Both before the other input went off | Bit-identical in 108 of 108, and one chain |
| Identical inputs: Both against First and against B232 | Bit-identical in 108 of 108 |
| Each ear with Auto volume off, against B232's chain on that input alone, with joins and retunes | Bit-identical in 72 of 72 |
| The ear that has a silent input, in HET, COMB and 1:1 | Exactly zero in 108 of 108, so isolation has no figure: it is infinite |
| Tone pairs, phase differences 0 to 170 degrees, levels 0 to -20 dB, after retunes and mode changes | Worst phase error 0.0058 degrees, worst level error 0.0008 dB |
| Stereo output with analysis skips against without | Bit-identical in 45 of 54. The other 9 are Auto volume Bats only, which waits for the detector. B232's own runs with and without skips differ at the same samples on the same recordings |

Size of the click at each event, in dB: the largest change between neighbouring samples in the 400
samples after the event, against the largest in the 0.1 s before it. Each cell gives the median and
then the worst across the test runs. A negative figure means the largest change after the event is
smaller than the largest before it.

| Event | HET | COMB | 1:1 |
|---|---|---|---|
| 2,048-frame jump, B232 | -6.9 / +5.0 | -6.9 / +5.2 | -4.2 / +7.9 |
| 2,048-frame jump, B233 left ear | -6.8 / +7.8 | -6.7 / +9.2 | -3.7 / +7.2 |
| 2,048-frame jump, B233 right ear | -6.9 / +5.1 | -6.7 / +6.9 | -4.5 / +6.2 |
| Both to First with a join in the same chunk, B232, left ear | -5.6 / +6.7 | -4.7 / +7.4 | |
| Both to First with a join in the same chunk, B233, left ear | -5.6 / +2.3 | -5.8 / +2.9 | |
| Listen to between Both and First, B232 | -3.8 / +14.9 | -6.4 / +9.1 | +7.4 / +32.4 |
| Listen to between Both and First, B233 left ear | -7.4 / +4.5 | -7.2 / +2.2 | -4.3 / +9.2 |
| Listen to between Both and First, B233 right ear | -5.1 / +20.7 | -6.0 / +14.7 | -4.4 / +11.4 |

The +20 dB worst figures are in the ear whose sound changes to the other mic. B232's own change
between First and Second gives +20.8 dB. When the sound going into a filter changes at a switch,
the filter's output still moves quickly for a moment: 0.21 of the input's peak in one sample in HET
and 0.30 in COMB. A small tick is possible when Listen to changes during a loud sound.

**Output ring.** The ring now holds frames of `[f32; 2]`, left then right, at 0x865e2000.
`OUT_FRAMES` is 15,360 frames, which is 122,880 bytes and ends at exactly 0x86600000, and a
compile-time assertion requires it. `PRIME_FRAMES` stays 8,192. Evidence that the whole range is
unused by stock code:

- The init table (`work/ram/map.txt`) has a zero run ending at 0x865e1d88 and the next one starting
  at 0x86600000. The highest code literal below the gap is 0x865e1b84.
- MPU region 9 (set up from 0x80e01404 to 0x80e0144c) has RBAR 0x86400019 and RASR 0x03030029: base
  0x86400000, 2 MiB, TEX 0, C 1, B 1, S 0, no subregions disabled. So the ring is cached,
  write-back with no write allocate, and ends at the end of the region.
- `refsin` over 0x865e1d88 to 0x86600004, in `work/ghidra` and `work/ghidra-rec`, finds one
  reference, the reset handler's 0x86600000. `work/notes` does not mention the range.
- A raw scan of the app, ITCM, DTCM and SDRAM runs finds no `movt` with an upper half from 0x8640
  to 0x8660. Five aligned words in the image fall in the range (at 0x801a92c0, 0x8038911c,
  0x803aa74c, 0x803adc34, 0x812337b0). Their neighbours read as data, and the two queried in Ghidra
  have no references.
- The reset handler points the stack at 0x86600000 for one call to 0x80e3f958, which uses no stack,
  then moves it to DTCM. Those are the only two `msr msp` in the image, so nothing is stored there.

This evidence is static. An address computed at run time cannot be ruled out, IAR no-init data
is not listed in the init table, and `work/ram` holds the flash contents and not a RAM dump.
B231 used the range only up to 0x865f1fff, so 0x865f2000 to 0x865fffff (56 KB) has never been used
on a unit.

15,360 is not a power of two, so the ring position comes from `%`. `OUT_WRITE` and `OUT_READ` count
frames in 32 bits, so each wraps at 2^32, after 6.2 hours of sound on the bat screen. When a count
wraps, the ring position it gives moves back 4,096 frames, because 2^32 is not a multiple of 15,360.
The write count wraps first, and the read count follows about 8,192 frames later, which is the usual
fill of the ring. So about 21 ms of sound (the 4,096 frames) plays early and then plays again in its
right place, with a click at each of the two jumps. The `%` keeps the position inside the ring, so
nothing else happens. This is stated at `OUT_WRITE` in `state.rs`.

The input ring, the chunk being processed and the output ring can together hold up to 17,407 frames:
8,191 in the output ring before it starts playing, 1,024 in the chunk and 8,192 in the input ring.
The output ring holds 15,360, so not all of those would fit. Two rules cover this:

- `process_input` leaves input in the input ring while the output ring has no room. It used to
  throw away processed output, with no fade.
- `drop_backlog` has a second rule. As well as its Step 14 rule, it drops whatever is above 15,360
  frames across both rings, even when fewer than `BACKLOG_FRAMES` (6,144) are waiting in the input
  ring, and it tells the app, which fades the jump.

| Block-by-block model of both rings: 264 cases, 792 simulated minutes, task speeds 1.05 to 5 times real time. Hold-ups and speeds are model inputs, not unit figures. | B232 | New ring, B232's rules | B233 |
|---|---|---|---|
| Frames thrown away after processing | 252, in 8 events | 82,940, in 2,796 events | 0 |
| Underruns | 88,926 | 88,933 | 88,936 |
| Frames dropped, with a fade | 90.64 M | 90.61 M | 90.89 M |

This model reproduces Step 14's figure (32 ms hold-ups every 250 ms: no drops, no underruns). The
largest rise in drops it shows from B232 to B233 is from 22,773 to 26,775 frames a minute, at a task
speed of 1.33 times real time with 20% of the time in 32 ms hold-ups. That case already has 109
underruns a minute. A simpler model, written first for this step, showed a larger rise at the same
speed: from 35,243 to 177,824 frames a minute with 32 ms hold-ups, and about 224 underruns a minute.
It shows no drops at 1.5 and 2 times real time.
`MOST_HELD_FRAMES` stays 14,336, which is still below the size of the ring.

**Interrupt hook.** The ring's left sample goes to `output.add(2 * k)` and its right sample to
`output.add(2 * k + 1)`. The two float reads, the fade-in, the dry decay and the clamp and scale are per channel, and `OUT_LAST`
is two values. `read % OUT_FRAMES` runs once per hook call and compiles to one `umull` and shifts,
with no division. `OUT_READ` is always a multiple of 4, and so is `OUT_FRAMES`, so the 4 frames of a
hook call never cross the end of the ring and the hook needs no compare. Instructions executed per
hook call, counted from `rustc`'s assembly of the LTO builds of both commits, with `it` as one instruction (no objdump is installed):

| Path through `audio_hook` | B232 | B233 |
|---|---|---|
| Inputs, primed, no fade (the usual path) | 269 | 312 |
| MANUAL's mix or BAT PLAYBACK, primed, no fade | 385 | 428 |
| Dry | 244 | 288 |
| Bat screen closed | 57 | 57 |
| Worst: per-second block, debug peaks, playback, just primed, fade on all 4 frames | 689 | 736 |
| Whole function, static | 712 | 811 |

The stack frame is 64 bytes in both. The only call is the stock callback, with no allocation and no
panic path. The hook still runs from SDRAM, as in B232. Both samples of a frame are written before
the Release store of `OUT_WRITE`.

**Fixed along the way, both present in B232.**

- `PRIMED` was never reset on opening, so frames from the last opening could play at full level for
  up to 20 ms, until the DSP task woke and emptied the ring, and that counted as one `dry`.
  `enter_work` now empties the ring and clears `PRIMED` while `BAT_ACTIVE` is false, when the
  interrupt leaves them alone.
- `new_session` could leave `OUT_WRITE` 4 frames behind `OUT_READ` if the interrupt fell between its
  load and its store. It now repeats until the read count has not moved. `process_input` depends on
  this, because a write count behind the read count would read as a full ring.

**Cost.** Host figures in ms per second of 192 kHz audio, with auto-vectorisation off, best of 4
runs of `bench`, which plays its noise with calls 15 times in each run. The unit figures are
estimates: Step 14's estimated need for that mode, plus 2.93 points of CPU per host ms of difference
from the B232 column here. The 2.93 comes from B231's HET on standby, which read dsp 57 with the
interrupt and hook taking 37%, so it used 57% x 63% of the CPU for 12.27 host ms.

| Mode | B232, Both | B233, one side | B233, Both | B233, Both, Auto volume on | Estimated need on the unit, Auto volume off / on | Margin against 42%, off / on |
|---|---|---|---|---|---|---|
| HET | 5.50 | 5.39 | 5.82 | 6.81 | 21.4% / 24.3% | 2.0 / 1.7 times |
| COMB | 6.79 | 6.73 | 7.97 | 8.93 | 28.1% / 30.9% | 1.5 / 1.4 times |
| 1:1 | 4.94 | 4.82 | 4.85 | 5.89 | 19.3% / 22.1% | 2.2 / 1.9 times |

- With the analysis skipped, the host cost of B232 and then B233 with Both, in ms a second, is:
  HET 1.09 and 1.43, COMB 2.35 and 3.61, 1:1 0.49 and 0.49. So if the task falls behind, the skip should still keep the headphones going in
  all three modes. That has not been tested on a unit.
- The host figures leave out the larger hook and the doubled ring traffic. Estimates: the hook's 43
  extra instructions a block are 0.35 to 1% of the CPU, at 1 to 3 cycles an instruction (B231's strip
  gives about 2.8). 24,000 more cache line fills a second are about 0.3 to 0.4%, at an assumed 80 to
  100 cycles a fill. Twice as many ring writes are at most about 1.1%. Together that is 1 to 2.5
  points of CPU, so COMB with Auto volume on needs about 32 to 33% against about 42%, or about 1.3
  times. That is the margin FD has in B232.
- The one tight case is COMB with Auto volume on during a busy bat pass. On roost-echolocation the
  host figure is 9.59 in B232 and 10.85 in B233. Scaled two ways (Step 14's figure plus 2.93% per ms, and in
  proportion to COMB's row in Step 14's table) that is an estimated 37 to 40% of the unit, or 1.05 to
  1.15 times against 42%, before the 1 to 2.5 points above. B232 in the same case is an estimated
  33 to 36%. Step 14 said a busy pass adds 3 to 4%. On this file it adds about 2 ms a second, which
  is 6 to 7 points, with or without stereo. COMB is the mode most likely to show grey columns.

**Levels on recordings.** Auto volume off, at the headphone stage, median over detected bat calls,
from the `stereo_levels` example. "Ear - mono" compares the louder ear with B232's mono output, and
correlation is between the two ears. The last three columns are medians per call, so they are not
differences between the level columns.

| File and mode | Left, dBFS | Right, dBFS | Mono, dBFS | Left against right, median / 90th percentile, dB | Ear - mono, dB | Correlation, calls / quiet |
|---|---|---|---|---|---|---|
| x8-3-4, HET 47.0 kHz | -67.7 | -65.8 | -71.9 | 4.5 / 8.9 | +4.5 | 0.07 / 0.18 |
| x8-3-4, COMB | -63.2 | -62.2 | -63.6 | 1.0 / 6.0 | +1.7 | 0.37 / 0.75 |
| roost-54khz, HET 53.5 kHz | -25.7 | -28.2 | -30.3 | 2.8 / 8.8 | +3.9 | 0.00 / 0.01 |
| roost-54khz, COMB | -16.9 | -18.0 | -18.9 | 2.1 / 9.1 | +3.6 | 0.09 / 0.15 |
| roost-echolocation, HET 32.0 kHz | -25.9 | -24.9 | -27.7 | 3.2 / 8.5 | +4.0 | 0.00 / 0.21 |
| roost-echolocation, COMB | -22.2 | -23.3 | -24.3 | 3.5 / 9.6 | +3.9 | 0.02 / 0.24 |
| 0066, HET 47.5 kHz | -70.7 | -64.9 | -69.1 | 6.8 / 12.3 | +5.2 | 0.02 / 0.12 |
| 0066, COMB | -57.6 | -53.0 | -56.1 | 4.4 / 14.3 | +3.7 | 0.37 / 0.58 |

- The ears differ by a median of 3 to 7 dB in HET, and 9 to 12 dB at the 90th percentile.
- Correlation is near 0 in HET during calls. That is expected even for one call reaching two mics
  a few wavelengths apart, so it does not prove that the mics heard different sounds. Expect a wide
  image, and not a clean pan.
- In quiet parts of the files, with Auto volume off, the louder ear is 2.6 to 4.1 dB above mono in HET.
  With Auto volume on the difference is 0.2 dB or less on the two roost files, and 2.3 to 2.9 dB on
  x8-3-4 and 0066, where the gain sits at its +24 dB limit. With a channel so noisy that the gain
  sits at its -24 dB limit, that ear is about 6 dB louder than B232's average.
- Share of samples at the output ceiling with Auto volume off, as B232, then B233 left and right:
  roost-54khz COMB 0.59%, then 2.39% and 1.94%; roost-echolocation COMB 0.64%, then 1.36% and 1.25%;
  roost-echolocation HET 0.60%, then 0.65% and 1.22%. There is none on x8-3-4 or 0066, which peak at -24 dBFS or lower. With Auto
  volume on it is 0.002% or less. `OUTPUT_GAIN` and the ceiling are unchanged, because lowering
  the gain would cost every quiet recording and the mono modes.

**What you will notice.**

- Each ear hears its own input in HET, COMB and 1:1. With Auto volume off, the louder ear is about
  4 dB above B232's mono during calls. FD and TE play the average in both ears. With numbered inputs
  chosen and only one of them on, that input sounds the same in both ears. MANUAL's mix is different:
  see the first question below.
- Bats only opens and closes both ears at the same sample.
- With one mic unplugged and both tracks on, one ear has only what the dead input carries, and the
  other ear has the live mic 6 dB louder than B232 with Auto volume off (261105_0083 with the right
  input zeroed, HET: -46.4 dBFS against -52.4). Choosing the live input in Listen to plays it in both
  ears. With both inputs chosen, the waterfall and the detector use the average, so the live mic
  shows 6 dB lower there, as on B232.
- Stepping Listen to while one input is on replaces a stored Both, even if you step straight back.
  `Input 3` then stays chosen when the second input returns, and the Listen to value shows that.
  B232 worked the same way, but the choice now also decides between stereo and one chain.

**Sizes.**

| Item | B232 | B233 | Limit |
|---|---|---|---|
| ITCM | 61.3 KB | 68.9 KB | 89.2 KB |
| DTCM | 138.4 KB | 138.6 KB | 152.8 KB |
| `APP` | 43,368 bytes | 43,640 bytes | |
| `BatApp::process`, inlining the stereo code, in ITCM | 31,508 bytes | 38,676 bytes | |
| `process_input`, in ITCM | 1,124 bytes | 1,316 bytes | |
| Worst DSP task stack, following direct calls | 20,416 bytes | 20,624 bytes | 32,768 bytes |

The DSP task's priority is still 16, and the app still allocates nothing.

**On screen.** Exact text:

| Where | Text | Width |
|---|---|---|
| Under Listen to, a pair of numbered inputs | `Left ear: input 3. Right ear: input 4. Mono in FD and TE.` | 259 px of 298 |
| Under Listen to, MANUAL's mix, Left and right, Both inputs | `Stereo in HET, COMB and 1:1. Mono in FD and TE.` | 240 px |
| Under Listen to, any single choice, or one input on | `Heard in both ears and shown on the waterfall.` | 218 px |
| Under Listen to, No input | (empty) | |
| Under Sounds to mark | `Marked on waterfall, played in TE and Auto volume Bats only.` | 281 px of 298 |
| Silent mix notice with a page open in MANUAL | `Headphones muted. Press PLAY` / `then close the page in MANUAL` | 205 and 202 px, in a box 220 px wide |

The silent mix notice has a 1 px border, because the waterfall's grey columns are the same grey as
its box. The Auto volume label now lines up with the other labels on the screen.

**Tools.** New `bat-app` example `stereo_levels` (the table above). `bench` has a table of one chain
against two. `screenshot` takes `LISTEN=first` and `LISTEN=second`. `auto_volume` plays the average,
so its figures stay comparable with Step 14. `web/README.md` says how to hear stereo in the emulator.

**Questions for the owner.**

- Answered in Step 16. In this build, one mic panned hard left or right on MANUAL's mix, which is the
  default feed, is heard in one ear only. B232 played it in both ears at -6 dB. The owner chose both
  ears. Step 16 also says why the default pans are not settled.
- Inputs 3 to 6 are inverted in the raw words and inputs 1, 2 and EXT IN are not (Step 12). A stereo
  pair with one input from each group, such as inputs 3 and 1 or inputs 3 and EXT IN, has opposite
  polarity in the two ears. It is heard out of phase, most of all at low frequencies and in 1:1. B232
  partly cancelled the same pair in its average, and the analysis still does. Should the polarity of
  one group be corrected? That would change the waterfall and the detector for that pair, which this
  step has kept bit-identical to B232.

**What to check.** Everything in the "What to check" lists of steps 11 to 14 first, because of those
builds only B231 has been installed (see its field report in Step 14). Then:

- **Which ear.** With Listen to on `Inputs 3 and 4`, tap the mic on input 3. Is it in the left ear?
  The first sample of each output frame (word 0) is probably the left channel: the firmware shows
  I2S with word 0 in the left slot, but what the FPGA does with the signal after that is unknown. If
  the ears are swapped, MANUAL's mix and BAT PLAYBACK still come out as stock, because the hook reads
  and writes the same word positions. Only `Left ear: input 3` and the match between the on-screen
  meters and the ears are then wrong.
- **HET and COMB in stereo**, on standby and while recording, with mics on inputs 3 and 4 and Debug
  info on, for about a minute each. Is the image useful? Are the headphones continuous? Note `dry`,
  `lost`, `drop` and `skip`, in each mode. These are the corrected dropout checks in Step 14's list.
  `dsp` and `draw` are shares of wall time that include the interrupt and the recording tasks (see
  Step 14), so they read higher than the CPU percentages above.
  Predicted while recording with Both (an estimate): HET dsp about 35, 1:1 about 31, COMB about 50,
  FD about 57, draw about 10, `lost` and `dry` near 0, with up to about 5 points more on each dsp for
  the larger hook and ring traffic. On standby, HET about 2 points and COMB about 6 points above Step
  14's prediction. The strip's `hook` should go from 6 or 7 to about 7 or 8.
- **Auto volume** On and Bats only, in stereo, with a call on one mic only. The two ears should keep
  their level difference, and open and close together. Is the hiss acceptable, and has it moved
  compared with one input chosen?
- **One mic unplugged**, with both tracks on. On the host, a silent input gives an ear with exactly
  zero output, but a real unplugged input carries preamp noise and maybe hum. What does that ear
  sound like, and does Auto volume stay at the level of the live ear?
- **BAT PLAYBACK** in stereo: a two-channel file in HET, COMB and 1:1. Is each channel in its own ear?
  What does a one-channel file do? That was not checked.
- **The top of the ring.** Anything odd in the first minutes that could come from the stock code
  using 0x865f2000 to 0x865fffff: stock features failing, or wrong sound after a long run. `ring out`
  can now read up to 15,360.
- **Changing Listen to** during sound: is the tick acceptable?
- **Whether FD can go stereo.** These figures decide it. Stereo adds FD's stage again, 4.22 host ms a
  second, which is 3.4 times what stereo adds to COMB (1.24). So, with Auto volume off, while
  recording, read `dsp` in COMB with Inputs 3 and 4 and with Input 3 chosen. Call the difference C.
  Then read `dsp`, `draw`, `skip` and `dry` in FD. FD should fit in stereo if FD's dsp + draw + 3.4 x C
  stays below about 85 and `skip` stays near 0. On the estimates here, C is 8 (COMB's predicted 50 here
  against 42 in Step 14), so that is 57 + 10 + 3.4 x 8 = 94, which is why FD stays mono for now.

## Step 16 test file: one input turned on with MANUAL's mix plays in both ears, play button on BAT PLAYBACK (built 2026-11-07, never installed: superseded by B235)

`work/patch16/#PortaX8_0234.203` (B234, SHA-256 `a2f2ecfc…c08b89e4`). Includes steps 11 to 15. Install
this file in place of B233. No stock hook site or header field changed, so `BUILDS` in `tools/x8patch.py`
needs no change, and all the checks in that tool pass on this file. None of this step's changes has run
on a real recorder.

**What changed.** The app now runs one chain per ear only with two or more inputs turned on in MANUAL
(`wants_stereo`). This now also applies with Listen to on `MANUAL's mix`. With one input turned on and
Listen to on `MANUAL's mix`, HET, COMB and 1:1 average the mix's left and right sides, run that average
through one chain, and send the chain's output to both ears, as B232 did. The owner asked for this in
answer to the first question in Step 15.

**An input turned on is a track turned on in MANUAL, not a mic plugged in.** The patch has no plug
detection. All six tracks are on by default, so with one mic plugged in and the default tracks, the app
takes inputs 3 and 4, and the mix stays stereo. A stereo-linked pair counts as two inputs. For one chain,
turn off every track except the one with the mic.

| Inputs turned on in MANUAL | Listen to on `MANUAL's mix`, in HET, COMB and 1:1, B233 | The same, B234 |
|---|---|---|
| Two or more | Left side in the left ear, right side in the right ear | No change |
| One | Left side in the left ear, right side in the right ear | The average of the two sides in both ears |
| None | Left side in the left ear, right side in the right ear | The average of the two sides in both ears |

In both builds, the notice `No inputs turned on in MANUAL` covers the waterfall when no input is on. Apart
from the line under Listen to (see "On screen"), `Mix, left side`, `Mix, right side`, the numbered inputs,
BAT PLAYBACK, FD, TE, the waterfall, the detector and the TE recording work as in Step 15.

- **Level.** Take one mic on input 3, with only that track on, panned hard left. The right side of the mix
  is silent. With Listen to on `MANUAL's mix`, the mic plays in both ears, 6 dB below its level on the left
  side of the mix. With Listen to on `Mix, left side`, it plays in both ears at its level on that side.
- **Two tracks panned to one side.** The app does not read the pans. With only tracks 1 and 3 on, both
  panned hard left, and Listen to on `MANUAL's mix`, both mics play in the left ear and the right ear is
  silent. With Listen to on `Mix, left side`, both mics play in the left ear and in the right ear.
- **Turning a track on or off.** A track can only change with the bat screen closed, so the number of chains
  changes when PLAY brings the bat screen back. The output fade from that opening already starts from
  silence. `input_lost(0)` now also sets the last output sample to 0, because the fade between one chain
  and two otherwise started from the last sample of the previous opening, which adds a bump of about a
  quarter of that sample for 0.33 ms.
- **CPU cost.** With Listen to on `MANUAL's mix` and one input on or none, one chain runs, so no second
  filter uses CPU time. Step 15's cost column `B233, Both` now applies to the mix only when two or more
  inputs are on. The audio hook's code and the size of the output ring are the same as in B233.

**The default pans are not settled.** Step 13 says that tracks 1, 3 and 5 are hard left and tracks 2, 4
and 6 are hard right by default, whether or not they are stereo-linked. That comes from reading the
firmware, it assumes that MANUAL is DSP app 2, and it has not been checked on a unit. The owner
remembers tracks with STEREO LINK off as panned to the centre, and linked pairs as L20 and R20. If
tracks with STEREO LINK off are at the centre, the two sides of the mix are equal, and:

- One mic sounds the same in B233 and B234, whichever tracks are on. `MANUAL's mix` and `Mix, left side`
  play it at the same level. With one track on, B234 runs one chain where B233 runs two.
- Two mics with STEREO LINK off, with Listen to on `MANUAL's mix`, are both heard in both ears, so there
  is no stereo, although the line under Listen to says `Stereo in HET, COMB and 1:1`. This is the same in
  B233 and B234. Turning on STEREO LINK, or choosing `Inputs 3 and 4`, puts each mic in its own ear.

**Tile icon.** BAT PLAYBACK now shows a play button, and BAT DETECTOR keeps the bat. Both are alpha masks
drawn in the same white (`ICON_COLOUR`), on a canvas of 38 x 34 px. The height and width hooks did not
change, and a compile-time assertion requires the two sizes to match. The triangle is 26 x 30 px before its corners are
rounded to a 1.5 px radius, and about 25 x 28 px as drawn. `tools/make_glyph.py play` writes `play_glyph.rs`. `tools/make_glyph.py` now takes
`bat` as its first argument to write the bat, and writes the same bat pixels as before.

Read back from the built ELF: `TILE_IMAGES` has one 20-byte descriptor per tile, each with colour
0xffffffff, 38 x 34 px, one tile, stride 38, layout 0x1e498, and flags, offset, trim and cache fields of 0.
Each descriptor's pixels match the generator's output. In `rustc`'s assembly, the USER SETTINGS 2 hook writes
the address of `TILE_IMAGES`, and the USER SETTINGS 3 hook writes that address + 20. The descriptor layout and
draw path are the same as for the bat glyph, which B231 showed working on a unit, but this image has not
been drawn on a unit.

**On screen.** One changed string: the line under Listen to with no input on now uses the heading of the
main screen's notice. The other lines already existed, and they now appear in different situations.

| The line under Listen to, for this choice | B233 | B234 |
|---|---|---|
| `MANUAL's mix`, two or more inputs on | `Stereo in HET, COMB and 1:1. Mono in FD and TE.` | No change |
| `MANUAL's mix`, one input on | `Stereo in HET, COMB and 1:1. Mono in FD and TE.` | `Heard in both ears and shown on the waterfall.` |
| `MANUAL's mix`, no input on | `Stereo in HET, COMB and 1:1. Mono in FD and TE.` | `No inputs turned on in MANUAL` |
| `Mix, left side` or `Mix, right side`, no input on | `Heard in both ears and shown on the waterfall.` | `No inputs turned on in MANUAL` |
| `No input` | (empty) | `No inputs turned on in MANUAL` |

**B234 compared with a build of B232 (8e7b23b).** Both builds ran with `MANUAL's mix` offered and chosen in
Listen to, on up to 8 s of each of four recordings: 0066, roost-54khz, roost-echolocation and x8-3-4. The
two sides of the recording went to the two sides of the mix. Each recording ran in each of the 6 modes, with
Listen to on `MANUAL's mix`, `Mix, left side` and `Mix, right side`, and with Auto volume Off, On and Bats
only. On 0066, roost-54khz and roost-echolocation, each run also had an analysis skip of 20 blocks, two
jumps of 517 samples in the input, and 3 detents of the wheel. x8-3-4 lasts 1.25 s, so its 162 runs ended
before any of those events. The main screen was compared every 200 blocks. The line under Listen to is on the
settings screen, so this comparison does not cover it.

| Inputs turned on, and Listen to | Runs | Result |
|---|---|---|
| One, any choice | 216 | Output, main screen, detections and TE recording bit-identical in all 216 |
| None, any choice | 216 | Output, main screen, detections and TE recording bit-identical in all 216 |
| Two, a side of the mix in any mode, or `MANUAL's mix` in FD, TE or PITCH | 180 | Output, main screen, detections and TE recording bit-identical in all 180 |
| Two, `MANUAL's mix` in HET, COMB or 1:1 | 36 | Output differs in all 36, because B234 plays these runs in stereo and B232 in mono. So the comparison can detect a change in the output. Main screen, detections and TE recording bit-identical in all 36 |

**Tests.** New tests in `crates/bat-app/src/tests/stereo.rs` check the following:

- With Listen to on `MANUAL's mix` and one input on or none, each ear's output is bit-identical to one chain
  fed the average of the two sides, in HET, COMB and 1:1, with Auto volume Off, On and Bats only.
- With Listen to on `MANUAL's mix`, one input on and Auto volume off, a tone on one side of the mix is heard in
  both ears, 6.02 dB (within 0.01 dB) below the same tone with that side chosen.
- With the number of tracks on changing between one and two every 1,000 samples, the largest change between
  neighbouring samples in either ear stays under 0.35 of the peak of the louder input. This is the limit
  Step 15 uses for a change of Listen to.
- After `input_lost(0)` and a change between one chain and two, silent input gives exactly zero output.
- An EXT IN pair is stereo, and with one input on the mix, Listen to reaches all three mix choices.

The emulator page has no MANUAL's mix, so none of this has been played there.

**What to check.** Everything in the "What to check" lists of steps 11 to 15 first. Then:

- **The LAUNCHER.** Does BAT PLAYBACK show the play button, centred on its tile and the same colour as
  BAT DETECTOR's bat? If the launcher hangs when a bat tile comes into view, recover as in "If it goes
  wrong" in step 3.
- **The pans.** What pan does MIXER show for tracks 3 and 4 with STEREO LINK off, and with it on? With two
  mics, STEREO LINK off and Listen to on `MANUAL's mix`, is each mic in its own ear?
- **One mic on input 3, with every other track turned off in MANUAL**, Listen to on `MANUAL's mix`, in HET,
  COMB and 1:1. Does it sound the same in both ears? Then choose `Mix, left side`. With the track panned hard
  left, the mic should be about 6 dB louder than with `MANUAL's mix`, in both ears. With the track at the
  centre, it should be at the same level.
- **Input 4's track.** With input 3's track on and Listen to on `MANUAL's mix`, press PLAY, turn input 4's
  track on or off in MANUAL, close the INPUT screen, and press PLAY. With both tracks on and panned apart,
  the left ear and the right ear should play different sound. With one track on, both ears should play the
  same sound. Is the return to the bat screen free of clicks?

## Step 17 test file: the chime test screen (installed 2026-11-07: keeps up with Auto volume off, TE and COMB lose input with Bats only, chime test reads the time)

`work/patch17/#PortaX8_0235.203` (B235, SHA-256 `8649341c…8a744013`). Includes steps 11 to 16. Install this file in
place of B234. No stock hook site or header field changed, so `BUILDS` in `tools/x8patch.py` needs no
change, and all the checks in that tool pass on this file. None of this step's changes has run on a real
recorder.

**What changed.** The X8 can now read the AudioMoth chime from its inputs and show the time straight away,
so testing a chime no longer needs a recording and `decode_wav`. SETTINGS has a new `Chime test` button
beside `Done`, because Debug info fills the half row beside Auto volume on the X8. The button opens a screen
titled `CHIME TEST`. The screen does not change the X8's clock, because we have not found where the firmware
keeps the time.

Step 25 renamed this screen `PHONE TIME` (SETTINGS, Tests tab, `Phone time`), and added `Set X8 clock`, which sets
the X8's clock from the chime.

`decode_wav` is an example in the `chime/` folder of the Oversample repository (github.com/pengowray/oversample). In
a checkout of Oversample, run `cargo run --release -p chime --example decode_wav -- FILE.wav`.

Below, a channel is one of the two signals the host passes to `BatApp::process`: an input, a side of
MANUAL's mix, or a side of BAT PLAYBACK.

- **The clock.** Large digits show the time from the latest chime read, plus the time since that chime's
  first start symbol began, measured by counting samples, so the digits keep ticking. Below them are the
  date and UTC offset, and how long ago the decoder finished reading that chime. Before any chime is read, the
  digits show `--:--:--`.
- **The table.** One column per channel. The rows show the number of chimes read, the number of chimes that
  failed, the carrier level and SNR of the latest chime read on that channel, and the level in the 17 to 19 kHz
  band now, with a grey bar whose scale runs from -100 to 0 dBFS.
- **The failure line.** In yellow, the reason the latest chime failed. When a chime is read on either channel,
  the line clears, and the `Chimes failed` counts stay.
- **A new test.** Opening the screen starts a new test. Pressing PLAY to come back to the screen also starts
  a new test, because no samples are counted while the bat screen is closed, so the time from the earlier chime
  would be wrong.
- **Lost input.** Frames lost outside a chime are added to the sample count, so the digits stay right. Frames
  lost during a chime can leave a chime that still passes its CRC, with a time wrong by the length of the loss.
  The app counts such a chime as failed, with the line `Input 3: input frames lost during the chime`.
- **The bat analysis stops while the screen is open.** It is the same stop as when the DSP task falls behind,
  but it is not added to `skip`. So the waterfall has grey columns for that period, and no calls are detected. A
  call in progress ends when the screen opens, and is reported then. `Bats only` stays in the state it was in: an
  open gate stays open, and a closed gate stays closed. With Auto volume On, the gain does not change.
- **The headphones keep playing.** With Auto volume off, the output in HET, COMB, 1:1 and FD is bit-identical with
  the screen open and closed. A recording in progress is stock code and carries on.
- **Debug info.** With it on, the debug strip now also shows on this screen, on top of the second help line and the
  lines about the analysis, so the cost can be read on a real recorder. Its figures restart when the screen opens.

**What the decoders listen to.** The `Listen to` setting chooses the feed, as it does for the headphones. Each channel
of that feed gets its own decoder, and the decoders do not use the average, because two mics whose distances to the
phone differ by about 10 mm can cancel at 18 kHz.

| Feed and inputs on | Decoders running | Columns on the screen |
|---|---|---|
| Numbered inputs, EXT IN or BAT PLAYBACK, with two channels | 2 | The two names, such as `Input 3` and `Input 4` |
| Numbered inputs or EXT IN, one on | 1 | One name, such as `Input 3` |
| `MANUAL's mix`, `Mix, left side` or `Mix, right side`, one or more inputs on | 2 | `Mix, left side` and `Mix, right side` |
| No input on | 0 | The notice `No inputs turned on in MANUAL`, and nothing else |

If the mix is muted, `Press REC once to listen` or the other words of the main screen's corner notice replace the
help lines. If the sample rate is not 192 kHz, the main screen's `Wrong sample rate` notice shows, and nothing else.

**Cost.** Figures from this PC, in ms of processing per second of 192 kHz audio, from the new table in `bench`, with
auto-vectorisation off and no chime in the input. On this PC, one decoder costs about 1.9 ms a second with no chime in
the input, and about 2.4 ms a second while chimes play with no gap between them.

| Mode | Main screen, Listen to on two channels | Chime test, two channels | Chime test, one channel |
|---|---|---|---|
| HET | 5.97 | 5.10 | 2.92 |
| COMB | 8.14 | 7.22 | 4.18 |
| 1:1 | 4.88 | 4.09 | 2.31 |
| FD | 9.04 | 8.31 | 6.53 |

So on the PC, stopping the bat analysis saves more time than the two decoders use. The X8's figures may differ, because
the app's processing runs from ITCM and DTCM, and only `FrontEnd::push`, 644 bytes that run for every input sample, was
moved to ITCM. `ChimeTest::listen`, 19,848 bytes, is larger than the 17,632 bytes free in ITCM, so it runs from
SDRAM. The data of the two decoders, about 19 KB each, is in `Buffers`, also in SDRAM. Drawing the screen takes about
0.1 ms per display frame on the PC. If the DSP task falls behind while the decoders are reading a chime, `drop_backlog`
discards input, and that chime fails.

| Item | B234 | B235 | Limit |
|---|---|---|---|
| ITCM | 70.8 KB | 73.8 KB | 89.2 KB |
| DTCM | 141.9 KB | 142.1 KB | 152.8 KB |
| Patch stored in the update file | 206.4 KB | 243.2 KB | |
| `.noinit`, the end of the patch's memory | ends at 0x818d4d88 | ends at 0x818e6f40 | 0x81900000 |

**On screen.** A fresh subagent that had not seen the code drafted this text, and it was then checked against the code.

| Where | Text |
|---|---|
| SETTINGS button | `Chime test` |
| Title | `CHIME TEST` |
| Above the digits | `No chime read yet`, or `Time from the chime. X8 clock not changed.` |
| Under the date | `Last chime read 12 s ago`, `Last chime read 4 min 12 s ago`, `Last chime read 1 h 12 min ago` |
| Table rows | `Chimes read`, `Chimes failed`, `Last carrier dBFS`, `Last SNR dB`, `17-19 kHz now` |
| SNR with no noise measured | `not measured` |
| Failure line | `Input 3: carrier stopped after 6 complete bytes`, `Input 3: CRC check failed`, `Input 3: chime was too long`, `Input 3: two different readings passed CRC`, `Input 3: message refused after CRC passed`, `Input 3: input frames lost during the chime` |
| Help | `On the phone, press "Play chimes for 1 minute".`, `Hold the phone steady near a mic, with the volume up.` |
| About the analysis | `Bat analysis is stopped while this screen is open.`, `The waterfall gets grey columns for this time.`, `A recording in progress continues.` |
| Button | `Back` |

**Tests.** `crates/bat-app/src/tests/chime_test.rs` plays chimes from the Rust port of the encoder through the app. It
checks:

- The time, that it ticks, how long ago the chime was read, and the clock over 200 s.
- That the screen's pixels change as they should: the digits, each channel's column, and a failure on each channel.
- The levels and the SNR with noise under the chime.
- A time zone on each channel, and lost frames before a chime and during one.
- Each row of the "What the decoders listen to" table, with the chime on the channel that would miss it if the wrong
  number of decoders ran.
- A chime cut off and then a chime read, a new test on opening and on `input_lost(0)`, and nothing listening with the
  screen closed.
- The headphones with Auto volume off, the grey columns, `Bats only` staying open and staying closed, a call in
  progress when the screen opens, and that the text fits.

**Emulator.** I played a 12 s two-channel file at 192 kHz through the emulator page. It has chimes starting at 1 s, 3.5 s
and 6 s, and a chime starting at 8.5 s that is cut off before it ends. The screen showed the right time, the digits
ticked, and each channel had its own counts. The emulator does not have MANUAL's mix, so the mix rows have not been run
there. `screenshot` takes `chime` as its mode.

**What to check.** Everything in the "What to check" lists of steps 11 to 16 first. Then, on the phone, open `Bat recorder
setup by sound`, and press `Play chimes for 1 minute` on the `Tascam X8` tab.

- **Reading a chime.** In SETTINGS, tap `Chime test`, and hold the phone near a mic. How close does the phone need to
  be? Do the digits match `Phone's clock` on the page, within about 1 s? The phone's audio delay can add to any difference.
- **The 17 to 19 kHz bar.** Does it rise when the phone plays? What level does it show when a chime is read, and when
  one fails?
- **MANUAL's mix and the numbered inputs.** Do the decoders read a chime on each feed? With Listen to on the mix and REC
  PAUSE on, does `Press REC once to listen` show, and do the decoders read chimes after you press REC?
- **The cost.** Turn Debug info on, use two mics, set Listen to on `Inputs 3 and 4`, and choose COMB. While chimes play,
  note `dsp`, `dry`, `lost` and `drop`, on standby and while recording. Do the headphones play without gaps? Do any
  chimes that read on standby fail while recording?
- **Going back.** Tap `Back` and `Done`. Does the waterfall show grey columns for the period on the test screen, and does
  detection restart? Does a recording made during the test sound the same as one made with the screen closed?

**Results on a unit (2026-11-07).** Read from photos of the debug strip. All are at 192 kHz, with Listen to on `MANUAL's
mix`, both sides, two inputs on (`on 0c`) and Auto volume off, so HET, COMB and 1:1 ran in stereo. These are the first
figures from a unit since Step 13.

| Mode, state | irq | hook | dsp (max) | draw | dry | lost | skip | ring in / out | Predicted dsp (Step 15) |
|---|---|---|---|---|---|---|---|---|---|
| HET, recording | 43 | 9 | 41 (43) | 13 | 0 | 0 | 16 in 10 s | 2,592 / 5,680 | about 35, up to 40 |
| COMB, recording | 43 | 9 | 55 (56) | 12 | 0 | 0 | 120 in 8 s | 2,364 / 5,308 | about 50, up to 55 |
| 1:1, recording | 43 | 9 | 35 (39) | 13 | 0 | 0 | 24 in 15 s | 2,544 / 5,728 | about 31, up to 36 |
| 1:1, recording, 5 s later | 43 | 9 | 37 (40) | 12 | 0 | 0 | 24 in 20 s | 2,964 / 5,308 | about 31, up to 36 |
| HET, standby | 31 | 8 | 29 (30) | 18 | 0 | 0 | 0 in 22 s | 2,012 / 6,260 | |
| COMB, standby | 31 | 8 | 39 (40) | 18 | 0 | 0 | 0 in 9 s | 2,032 / 6,240 | |

- `drop` did not appear in any photo. The strip shows it only when it is above 0, so no input was dropped.
- B231's HET while recording, in Step 14's table, read dsp 72, draw 18, dry 53 and lost 458,564. So Step 14's analysis cuts
  and its skip work on the unit, and the estimates in Steps 14 and 15 were about right. `dsp` is at or just above the top of each predicted
  range. `hook` is 9, against a predicted 7 or 8.
- `skip` counts chunks of at most 256 frames, so COMB, the highest here, skipped at most about 2% of the time. Skips come in
  bursts: 1:1 added none in the 5 s between its two photos. The waterfall showed them as thin grey columns.
- These runs say the patch kept up. They do not explain clicks, if any were heard during them. CPU overload shows in these
  counts, so a click with all of them at 0 has another cause.

**Results with Auto volume on `Bats only` (2026-11-07).** The same setup, read from a second set of photos. The sound was a
dog repeller, pressed on and off, not bat calls. The owner reports that the audio seemed fine. Pairs of rows are the same
take, except standby.

| Mode, state, take time | irq | hook | dsp (max) | draw | dry | lost | skip | ring in / out |
|---|---|---|---|---|---|---|---|---|
| TE playing, recording, 1:07 | 43 | 9 | 77 (82) | 13 | 3 | 13,220 | 2,772 in 13 s | 4,268 / 8,860 |
| TE playing, recording, 1:25 | 43 | 9 | 80 (82) | 11 | 5 | 25,516 | 5,888 in 30 s | 3,264 / 6,312 |
| COMB, recording, 0:14 | 43 | 9 | 71 (71) | 9 | 1 | 0 | 444 in 14 s | 2,760 / 8,332 |
| COMB, recording, 0:23 | 43 | 9 | 71 (71) | 12 | 1 | 1,072 | 808 in 23 s | 3,216 / 6,804 |
| FD, recording, 0:46 | 43 | 9 | 66 (70) | 12 | 0 | 0 | 464 in 17 s | about 2,626 / 7,298 |
| FD, recording, 0:50 | 43 | 9 | 67 (70) | 12 | 0 | 0 | 576 in 21 s | 2,628 / 7,392 |
| COMB, standby | 31 | 8 | 48 (50) | 18 | 0 | 0 | 0 in 29 s | 2,036 / 6,252 |

- `drop` did not appear in any photo. `lost` is input that did not fit in the ring.
- TE analysed about 72 to 76% of the time: `skip` is about 200 chunks a second, at most 256 frames each. It also lost about
  0.5% of its input and ran the headphones dry 5 times in 30 s, and this was not heard as a problem. TE does not auto-trigger
  during a skip, so it can miss calls.
- COMB skipped about 4 to 5% of the time. Between the two photos it lost 1,072 frames, and it had one underrun in the take.
- FD skipped about 3.5% of the time and lost nothing.

Bats only costs more than Step 14's estimate of 3 to 4% of CPU. COMB's `dsp` goes from 39 to 48 on standby and from 55 to 71
while recording. Taking out the interrupt and hook's share, that is about 5.5 and 7.7 points of CPU. The recording figure
includes the dog repeller, and the Auto volume off runs had almost no loud sound, so it is a high estimate.

Host cost, in ms per second of audio with auto-vectorisation off, best of 5 runs on `260223_0048_3-4 -- small selection`
(1.3 s, X8 inputs 3 and 4), at 256 frames a call, both sides:

| Mode | Off | On | Bats only |
|---|---|---|---|
| HET | 8.05 | 9.01 | 8.38 |
| COMB | 10.23 | 11.97 | 11.72 |
| FD | 11.21 | 12.89 | 13.44 |
| TE | 6.98 | 8.83 | 9.85 |
| 1:1 | 6.41 | 7.80 | 7.41 |

**TE costs far more on the unit than on the host.** TE is cheaper than FD on the host, but reads 10 to 13 `dsp` points higher
on the unit. The likely reason, from the code and the memory map and not measured: `TE_STORAGE` is at 0x87f00000, which
the MPU leaves uncached, and playback reads 4 samples per output sample. That is 768,000 uncached SDRAM reads a second
while playing, which the host cannot show. The same ring takes 192,000 uncached writes a second in every mode, because the
TE recording always runs.

Not tested yet: TE with Auto volume off, HET with Bats only, Auto volume On, one input on, runs longer than about 90 s.
Takes have not been checked for clicks in the WAV (Step 14's list).

**Chime test on the unit.** With Listen to on the mix, the screen showed a date, a time zone and a time that ticked. It
read 10 chimes and failed 22 on the left side, and read 16 and failed 15 on the right. The last chime read had a carrier at
-77.9 and -73.9 dBFS and an SNR of +18 and +21 dB. The last failure was `carrier stopped after 1 complete byte` on the
right side. It was not lost frames, so that failure does not point to the CPU. Why about half of the chimes failed is not
known: the carrier was quiet, and the phone's distance and volume were not noted. The other questions in this step's list
are still open.

## Step 18 test file: start on the LAUNCHER after using a bat tile (built 2026-11-07, never installed: superseded by B237)

`work/patch18/#PortaX8_0236.203` (B236, SHA-256 `fbf2ba14…900f18ee`). Includes steps 11 to 17. Install this file in
place of B235. All the checks in `tools/x8patch.py` pass on this file. This step's change has not run on a real recorder.

**The problem.** The bat tiles open MANUAL with the bat screen over it, so the settings record is saved with MANUAL as the
open app. The next start then showed MANUAL's own screen, and leaving it took a long HOME press.

**What changed.** If a bat tile opened the current app when the unit powers off, the settings are saved with the LAUNCHER
as the open app (settings + 0x214 = 0). The next start opens the LAUNCHER, one tap from BAT DETECTOR. MANUAL opened from its
own tile still comes back as MANUAL. No other stored setting changes: the stock firmware saves this same value when it is
powered off on the LAUNCHER, and factory settings also use 0.

- **The hook.** `power_off_save_hook` replaces the `bl 0x80da2778` at 0x80dca996 in the power-off sequence `FUN_80dca8b8`,
  which runs with interrupts off. It writes 0 to the live app byte, calls the stock save and puts the byte back. No task
  can see the 0, and the save writes to flash the same way as before.
- **MANUAL's settings are kept.** MANUAL's per-app copies in the record are written when each setting changes, and the
  app change handler (case 0xd04 in `FUN_80dbe324`) has no step that stores MANUAL's settings on the way to app 0. So
  skipping that handler at power-off loses nothing.
- **The periodic save is left alone.** The settings save task `FUN_80dd0254` runs alongside task 1, which would read the 0,
  close the bat screen and ignore REC for the length of the flash write. A start after the battery was pulled, with no
  normal power-off, therefore still opens MANUAL.
- **Why not reopen the bat screen at start-up.** That needs a flag that survives power-off, stored in the flash settings
  record or as a file on the SD card. Bat settings are not stored in the recorder's flash, and the patch cannot write files
  to the SD card yet.

**What to check.**

- From BAT DETECTOR, power off and on. Does the LAUNCHER open? Does the same happen with the bat screen swapped to
  MANUAL's screen with PLAY, and from BAT PLAYBACK?
- Open MANUAL from its own tile, power off and on. Does MANUAL open?
- Go to the LAUNCHER with a long HOME press from the bat screen, open MANUAL from its tile, power off and on. Does MANUAL open?
- Change a MANUAL setting from the bat screen's MANUAL (turn on a track, for example), power off from there and on, then open
  MANUAL. Is the change still there?
- Does the unit power off normally with the bat screen up? This change only works if that path runs.

**If it goes wrong.** A hang at power-off needs the battery taken out. The next start then opens MANUAL, from the last
periodic save. Recover as in "If it goes wrong" in the earlier steps.

## Step 19 test file: TE reads its buffer less often, COMB uses one filter per ear (built 2026-11-07, never installed: superseded by B238)

`work/patch19/#PortaX8_0237.203` (B237, SHA-256 `5e97cb7d…8a174d69`). Includes steps 11 to 18. Install this file in place of
B236. All the checks in `tools/x8patch.py` pass on this file. Nothing in this step has run on a real recorder.

**TE.** Playback kept reading 4 samples from the ring for every output sample, and the ring is in uncached SDRAM (Step 17).
It now keeps the 4 samples in `TimeExpander`, which is in DTCM, and reads one new sample when the position moves on. At 10x
that is 19,200 ring reads a second in place of 768,000. A test compares the output bit for bit with reading the ring for
every sample, at factors from 1 to 20, across the end of the ring, and with the factor changed during playback. The 192,000
uncached writes a second in every mode are unchanged.

**COMB.** All three voices use the same low-pass, and a filter is linear, so the comb now adds its oscillators and runs one
filter per ear. This sounds the same apart from rounding: a test finds the difference from one filter per voice more than
100 dB below the sound.

Host cost, ms per second of audio, auto-vectorisation off, `bench` run from the commit before this one and from this one:

| COMB, both sides | Before | B237 |
|---|---|---|
| Auto volume off | 8.30 | 6.75 |
| Auto volume on | 9.29 | 7.93 |
| Analysis skipped, Auto volume off | 3.67 | 2.17 |

HET and 1:1 do not use this code. The saving is about 1.5 ms, or about 4.5 points of CPU at Step 15's 2.93 points per ms (an
estimate). While recording that is about 9 points of `dsp`: predicted COMB about 46 with Auto volume off, against 55 in
Step 17, and about 62 with `Bats only`, against 71. The host cannot show what the TE change saves, because its memory has no
uncached region.

| Item | B235 | B237 | Limit |
|---|---|---|---|
| ITCM | 73.8 KB | 74.9 KB | 89.2 KB |
| DTCM | 142.1 KB | 141.8 KB | 152.8 KB |

**What to check.** With Auto volume on `Bats only`, Listen to on `MANUAL's mix` and two inputs on, record in COMB and in TE
while calls or the dog repeller play, about a minute each, and note `dsp`, `dry`, `lost` and `skip`. Does TE's `dsp` fall from
about 80, and its `skip` from about 200 a second? Does TE sound the same, and does COMB, after a change of tuning?

## Step 20 test file: a MIX file switch for takes from BAT DETECTOR (built 2026-11-07, never installed: superseded by B239)

`work/patch20/#PortaX8_0238.203` (B238, SHA-256 `877da5fc…8879f414`). Includes steps 11 to 19. Install this file in place of
B237. All the checks in `tools/x8patch.py` pass on this file. Nothing in this step has run on a real recorder.

**What changed.** SETTINGS on BAT DETECTOR has a new switch, MIX file, on by default. With it off, takes started from BAT
DETECTOR write only the track files. This should save 6 to 9 points of CPU while recording (an estimate, see "Turning off the MIX
file while recording"). MANUAL opened from its own tile, and BAT PLAYBACK, always write the MIX file as stock. Like the other
settings, the switch goes back to on when the recorder is turned off. A change applies from the next press of REC from stop.

**Without a MIX file, some stock functions stop working for that take**, as the manual says for stock REC READY off:

- PLAY in BROWSE and in ASMR, MUSIC, VOICE and FIELD cannot play the project (manual, page 93).
- NORMALIZE shows "NO MASTER TRACK".
- PLAY in MANUAL, the BAT PLAYBACK tile and MIX DOWN should still work. MIX DOWN should write a new stereo master file.

**The hooks.** Both are `bl` calls retargeted in `tools/x8patch.py`, and the code is in `crates/x8-patch/src/patch/mix_file.rs`.
MANUAL's on/off words (settings+0x200 and +0x204) are not touched, so nothing new is saved to flash.

| Hook | Site | What it does |
|---|---|---|
| `open_take_hook` | `bl 0x80db19b8` at 0x80DC9AFE, in `FUN_80dc99dc`, the only call that opens a take's files for recording | If a bat tile opened the app and the switch is off, rebuilds the mask with the stock `FUN_80db63d0`, removes bits 6 and 19, and notes that this take has no master |
| `file_mask_hook` | `bl 0x80db1dc8` at 0x80DB6532, at the end of `FUN_80db63d0` | Removes the same bits each time the stock code rebuilds the mask during that take: the stock open function rebuilds it right after opening the files. Clears the note once the take's files are closed |

Points that need care:

- **The first slot byte.** The mask has a companion byte at 0x81CBE6A8 that names its lowest slot, and `FUN_80db2102` stops closing
  the take early if that slot has no open file. A mono MIX (slot 6) comes before stereo tracks (slots 16 to 18), so that byte has
  to move when the MIX is removed. `without_master` in `crates/x8-patch/src/file_mask.rs` does this and has host tests.
- **A mask must stay the same while files are open.** A mask that names an unopened file would give the writers a null file handle.
  The decision is made once, before the files open, and only when the byte at 0x81CBE672 says no files are open.
- **Takes left unchanged.** A master on its own, MP3 (settings+0x188 is 6 or more), DUAL REC on (settings+0x215 is 1; the code also tests for 2), and overdub
  and mix down (recorder+0x654 is non-zero), which write the master on purpose.
- **Update mode.** Both hooks check the system mode byte first and call the stock function otherwise. The recording functions are not
  known to run in update mode, but this is the same rule as the other hooks.

**Layout.** SETTINGS had no spare height. The gaps between the top panels went from 8 to 4 px, and the rows with a name and help line
went from 38 to 33 px high, so that the new row fits above the "Sounds to mark" heading. Those rows still meet the 24 px target size. BAT
PLAYBACK and the web emulator do not write takes, so they leave the row empty.

**Sizes.** ITCM 74.9 KB of 89.2 KB and DTCM 141.8 KB of 152.8 KB, the same as B237. Header version 16.

**What to check.**

1. With Debug info on and mics on inputs 3 and 4, record for about a minute in HET and in COMB with MIX file on, then off. Note
   `irq`, `dsp`, `draw`, `dry` and `lost`. The figures start again when the switch changes.
2. Look at the card. Is the `_MIX.wav` missing from the second take only? Do `_3-4.wav` and the `.bin` file open normally on a computer?
   Is the WAV length right, including after a take long enough to split into a second file?
3. Turn MIX file off and record a take. Press and hold HOME, open MANUAL from its own tile and record. Does this take have a `_MIX.wav`?
   Does MANUAL's REC READY still show on?
4. Play the take without a MIX file in MANUAL and on BAT PLAYBACK. Try PLAY in BROWSE, NORMALIZE and MIX DOWN, and note what each one does.
5. Stop a take straight after REC, and press STOP from record standby. Do the next takes open and close normally, with MIX file off?

## Step 21 test file: CPU test, phone remote, Tools screen (built 2026-11-07, installed 2026-11-08)

`work/patch21/#PortaX8_0239.203` (B239, SHA-256 `81b7554f…52bd14aaa`). Includes steps 11 to 20. Install this file in place of
B238. All the checks in `tools/x8patch.py` pass on this file. No stock hook site or header field changed (header version 16).
Nothing in this step has run on a real recorder.

**Tools screen.** SETTINGS' `Chime test` button is now `Tools`, in the same place. The Tools screen has the Phone remote switch,
then `Chime test` and `CPU test`, each with a line of help, and `Back`. `Back` on the chime test now returns to Tools.
Step 24 replaced the Tools screen with three tabs on SETTINGS: `Listen`, `Record` and `Tests`.

### CPU test

Runs each listening mode with each Auto volume choice for 8 s, on the main screen, so the figures include drawing the waterfall
and the debug strip. The title bar shows `CPU TEST row 7/26`, the value line shows the row and the seconds left, and a tap anywhere
stops the test. The first 2 s of a row are left out. The test then shows a table: per row, the average `dsp`, its highest
one-second value (`max`), `draw`, `irq` and `hook`, and the `dry`, `lost` and `drop` counts, `ring` (the most input frames waiting at
the start of a chunk, of 8,192) and `skip%` (the share of the measured time the analysis skipped, at most). Counts above 0 are yellow.
The line above the table says what the recorder did, for example `Recorder was recording for every row.` Rows in another state
than row 1 get a `*`.

| Rows with two inputs on | With one input on |
|---|---|
| HET, COMB and 1:1 stereo and mono, FD and TE, for Auto volume off, on and Bats only, then COMB stereo and TE with the chime decoders running: 26 rows, 3.5 min | 17 rows, 2.3 min |

- **Synthetic calls** (switch on the CPU test screen, on by default): ten 5 ms sweeps from 60 to 40 kHz a second at -40 dBFS are
  added to what the app hears. They are classed as bat calls, so Bats only opens and TE keeps triggering, and every run hears the same
  sound. They are heard in the headphones and show on the waterfall. They do not reach the recording.
- **Decoder rows.** No chime plays in them, so they measure the decoders listening, not reading a message.
- **What it puts back.** Mode, Auto volume and Listen to return to what they were. A pause in the input (PLAY to MANUAL's screen, a
  pop-up) also stops the test.
- The patch passes the debug strip's figures at each redraw (`host_figures` in `screen.rs`). `IN_WAITING_MOST` in `process_input` is
  the only new measurement.

### Phone remote (experimental, off by default)

B249 replaced the command format described here: see [PHONE_REMOTE.md](PHONE_REMOTE.md).

The phone page plays a 0.5 s tone, waits 0.8 s, and plays a chime whose deployment ID is `BATXREC` and a command byte (1 start, 2
stop), and then does it all once more. The X8 starts or stops recording and beeps in the headphones: two rising notes for started, two
falling for stopped, one low note when it could not. A notice shows for 5 s in the corner of the waterfall. While the switch is on,
`REMOTE` shows in the title bar, blue while the decoders run.

- **CPU.** The decoders cost too much to run all the time while recording, so the app looks for the tone in the spectrum its analysis
  already makes: the 18 kHz bin 10 dB above the bins 1.5 kHz either side, scored over about 120 ms. On the PC that check made no
  difference that `bench` could measure (within 0.5 ms a second either way). The tone wakes the decoders for 6 s, and a later tone
  keeps them awake, so the page's second play still works if its first chime fails. While awake they cost what the chime test's
  decoders cost (about 1.9 ms a second each on the PC, that is about 5 to 6 `dsp` points each on the unit by the usual scaling, not
  measured). The CPU test's two decoder rows measure it on the unit.
- **Reading a chime (2026-11-11).** The CPU test's decoder rows have no chime in them, so they measure the decoders listening.
  `bench`'s last table times the two decoders on their own during a 1.7 s Stop recording chime. On the PC without
  auto-vectorisation they cost 3.1 ms a second while reading, against 1.2 ms listening: 2.5 times as much. The slowest 8,192 frames
  (the X8's input ring) cost 3.4 ms a second, so the reading comes in no burst that the ring can't absorb. On B251 the decoders
  added up to 15 `dsp` points to FD while recording (66 against 51, with Auto volume on in the decoder row only), so reading may
  add up to about 2.5 times that for the 2 s of the chime. Not measured on the unit.
- **Range.** In the tests, with noise of -94 dBFS in the chime's 2 kHz band (what the unit showed in Step 17), the tone woke the
  decoders and the command was read every time down to a carrier of -88 dBFS, and half the time at -91 dBFS. So the tone check is no
  less sensitive than the decoder. In 17 minutes of recordings from 6 and 7 November and the owner's other bat recordings, nothing woke the
  decoders. Example `remote_check` runs this on any 192 kHz files.
- **End to end.** WAVs made with a copy of the phone page's encoder (a script that is no longer in this repository, with the
  deployment ID reversed as the connector does it), after the tone, with gaps of 0.2 to 2 s, gave the command in the app every
  time. To make phone remote test files now, use the `chime_wavs` example in the Oversample repository's `chime/` folder.
- **Pressing the buttons.** `remote.rs` in the patch posts REC (0x07) and HOME (0x06, which stops a take on the recording screen)
  as a button message to task 1's mailbox, with the stock block allocator `FUN_80d70026` and `snd_mbx`. These take a lock and are
  called from other tasks by the stock code. It does not call `FUN_80d6c058`, whose key translation keeps state that task 9 also
  changes, and which calls `FUN_80ddaf60` for HOME. From stop it presses REC, waits for standby, and presses REC again. Each press is
  decided from the transport byte at that moment, at most once every 2 s, and the command gives up after 5 s.
- **What it refuses.** HOLD on (`FUN_80daca30`): the X8 would show its HOLD pop-up. MANUAL's recording guide on (settings+0x196 =
  1): REC from stop would open the guide. A page open in MANUAL: the X8 ignores REC. A start while recording, and a stop while
  stopped, beep as done and do nothing.
- **REC PAUSE.** With Listen to on MANUAL's mix and REC PAUSE on, the X8 hears nothing while stopped. So after a stop by phone,
  the patch presses REC once, 1 s later, to go back to standby. The first start still needs REC pressed once by hand.
- **The data in the take.** The stop chime is in the recording, and so is the start command's second play. `decode_wav` now prints
  the location and the deployment ID, and names the remote's commands, for example `Location -33.870000, 151.210000. Phone remote:
  stop recording (deployment ID 4241545852454302).`
- **Phone page.** The phone page is a separate project, not yet published. Its Tascam X8 tab has `Start recording` and
  `Stop recording`, and `Add my location to the chime`.

| Item | B238 | B239 | Limit |
|---|---|---|---|
| ITCM | 74.9 KB | 75.7 KB | 89.2 KB |
| DTCM | 141.8 KB | 140.2 KB | 152.8 KB |
| Patch stored in the update file | | 260.8 KB | |
| `.noinit`, the end of the patch's memory | | ends at 0x818eb630 | 0x81900000 |

**What to check.**

- **CPU test.** Press REC twice, then SETTINGS, Tools, CPU test, Start test. Photograph the table when it ends. Is `dsp` close to
  what the strip showed for the same mode in Step 17? Does anything look wrong while it runs?
- **Remote, standby.** Turn Phone remote on, press REC once, and press `Start recording` on the phone 10 to 20 cm from a mic. Does
  `REMOTE` turn blue during the tone? Does recording start, with two rising beeps? Note `Tones heard` and `Chimes read` on Tools.
- **Remote, distance.** Repeat at 1 m and 3 m, with the X8 in its bag. Note the carrier level on Tools.
- **Stop.** Does `Stop recording` stop the take and return to standby? Does `decode_wav` read the stop chime from the take?
- **Refusals.** With HOLD on, is there one low beep and `Cannot start: HOLD is on.`?

**CPU test on the unit (2026-11-08).** Read from a photo of B239's table. Two inputs on, synthetic calls on, and the recorder
stopped for every row (the check above asked for recording). `dsp (max)`:

| Mode | Auto volume off | On | Bats only |
|---|---|---|---|
| HET stereo | 32 (33) | 40 (41) | 41 (41) |
| HET mono | 30 (30) | 36 (36) | 36 (36) |
| COMB stereo | 34 (35) | 43 (43) | 44 (44) |
| COMB mono | 33 (33) | 39 (40) | 39 (40) |
| FD | 39 (39) | 46 (46) | 46 (47) |
| TE | 28 (28) | 35 (35) | 34 (35) |
| 1:1 stereo | 28 (28) | 36 (36) | 36 (37) |
| 1:1 mono | 27 (28) | 34 (35) | 34 (35) |
| COMB stereo, chime decoders running | 61 (62) | | |
| TE, chime decoders running | 54 (54) | | |

- Every row read `draw` 18, `irq` 31 and `hook` 7, and 0 for `dry`, `lost`, `drop` and `skip%`. `ring` was 2,528 to 2,832
  frames of 8,192, and 3,620 and 3,356 in the decoder rows.
- Stereo costs 1 to 4 points more than mono. Auto volume costs 6 to 9 points, the same for On and Bats only.
- The two decoders cost 26 to 27 points. The estimate above, from the PC, was 5 to 6 points each.
- `dsp` and `draw` are shares of wall time, so they include the time the interrupts took from the DSP task (`irq` 31 plus
  `hook` 7). `dsp` plus `draw` is the share of each second that the task was busy: 45 to 64% in these rows, and 79% with COMB
  stereo and the decoders.
- Step 17's standby figures, in stereo with Auto volume off and no synthetic calls, were HET 29 and COMB 39, against 32 and 34 here.
- **FD in stereo**, by the same sums: FD costs 12 points more than 1:1 mono, so stereo FD would read about 51 with Auto volume
  off and 58 with it on, with the recorder stopped. It fits without the decoders, and not with them.

**CPU test while recording (2026-11-08).** B239 again, read from a second photo. The recorder was recording for every row, and
the synthetic calls were off. `dsp (max)`:

| Mode | Auto volume off | On | Bats only |
|---|---|---|---|
| HET stereo | 42 (44) | 52 (53) | 52 (52) |
| HET mono | 37 (38) | 46 (47) | 46 (48) |
| COMB stereo | 44 (45) | 56 (57) | 56 (58) |
| COMB mono | 42 (42) | 52 (53) | 50 (51) |
| FD | 52 (52) | 61 (62) | 61 (63) |
| TE | 38 (41) | 49 (49) | 49 (51) |
| 1:1 stereo | 37 (38) | 46 (47) | 47 (50) |
| 1:1 mono | 36 (37) | 45 (46) | 44 (45) |
| COMB stereo, chime decoders running | 77 (79) | | |
| TE, chime decoders running | 74 (75) | | |

- Every row read `irq` 42 and `draw` 12 or 13. `hook` was 9, and 8 in the decoder rows. `dry` and `drop` were 0 in every row.
- Recording adds 9 to 13 `dsp` points, as in Step 17.
- **The decoders do not fit while recording.** They added 33 points to COMB stereo and 36 to TE. COMB stereo with the decoders
  lost 80 frames and filled the ring (8,192 frames), and the analysis skipped up to 12% of the time (10% for TE). FD with Auto
  volume on, at 61, would need about 95 with them. So a phone stop command can cost the headphones and the detector a gap, and
  the chime may not be read.
- **`ring` came close to full without the decoders.** It reached 4,272 to 7,688 frames, against 2,528 to 2,832 with the
  recorder stopped. The highest were in rows with low `dsp`: HET mono 7,436 at 37, TE 7,468 at 38, FD 7,688 at 52. So while
  recording something holds up the DSP task for up to about 40 ms at a time (8,192 frames is 42.7 ms at 192 kHz), whatever the
  mode costs. `skip%` was 0 to 3.
- The ring is 64 KB in DTCM, which has 12.6 KB free. Moved to `.noinit` (cached SDRAM, 84 KB free below 0x81900000 on B240)
  it could hold about 10,500 frames (55 ms), not twice as many. Or moving the DSP task's 32 KB stack out of DTCM would let the
  ring grow where it is to about 13,500 frames (70 ms). Not tried.

## Step 22 test file: build number on the CPU test, decoder rows, column spacing (built 2026-11-08, never installed: superseded by B241)

`work/patch22/#PortaX8_0240.203` (B240, SHA-256 `5f367997…c98b4e9a`). Includes steps 11 to 21. Install this file in place of
B239. All the checks in `tools/x8patch.py` pass on this file. No stock hook site changed.

- **Build number.** The CPU test shows `Firmware B240` above the row names, so a photo of the results says which build measured
  them. The patch header has a new last word, `build`, and is now version 17. The ELF has 0 there, and `tools/x8patch.py` writes
  its `--build` number into it before packing. The patch reads it with a volatile load (`patch_build`), since the compiler only
  sees the 0. The packer refuses a patch whose header is not version 17.
- **Decoder rows.** The CPU test's two rows with the chime decoders running are now FD and COMB stereo with Auto volume on, the
  two heaviest rows in B239's runs. They were COMB stereo and TE with Auto volume off. Their heading reads `Auto volume on, chime
  decoders running`. With two inputs on the test still has 26 rows.
- **Columns.** In B239's photo the `max` heading ran into `draw`, and `drop`'s 0 ran into `ring`'s 2644. Each column is now as wide
  as its heading or its widest value, with at least 3 px between columns, and a test measures this. Counts that should be 0 use
  at most 3 characters: `999`, `99k`, `.5M`, `3M`.

| Item | B239 | B240 | Limit |
|---|---|---|---|
| ITCM | 75.7 KB | 75.0 KB | 89.2 KB |
| DTCM | 140.2 KB | 140.2 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818eb630 | ends at 0x818eb710 | 0x81900000 |

**What to check.**

- Does the CPU test show `Firmware B240`?
- **CPU test while recording**, synthetic calls on. Press REC twice so that the X8 records, then SETTINGS, Tools, CPU test, Start
  test. Photograph the table when it ends. The FD decoder row is the heaviest case for the phone remote.
- Do all the columns read apart?

## Step 23 test file: audio hook in ITCM, Auto volume per block, CPU test Stages table (built 2026-11-08, never installed: superseded by B246)

`work/patch23/#PortaX8_0241.203` (B241, SHA-256 `16a6affd…56589e9257`). Includes steps 11 to 22. Install this file in place of
B240 or B239. All the checks in `tools/x8patch.py` pass on this file. No stock hook site changed (header version 17).

The aim is headroom for the phone remote's decoders while recording: on B239 they needed about 11 `dsp` points more than FD
with Auto volume on had left. While recording, the interrupts take about half the CPU, so one point of real CPU saved in the
DSP task shows as about 2 `dsp` points.

- **Audio hook in ITCM.** The patch's part of the audio interrupt ran from SDRAM, 48,000 times a second. `hook` read 7% stopped
  and 9% recording, which is about 900 to 1,100 cycles a call for some 100 instructions: that fits refilling the instruction
  cache on each call (an estimate, not measured). `hook` is real CPU, measured in cycles, so every point saved there also
  shortens the DSP task's wall time. The hook is now also built as `audio_hook_itcm`, which x8patch.ld puts in ITCM. Start-up
  still installs the SDRAM hook, because ITCM is loaded only when a bat tile first opens. Entering the bat screen switches the
  callback to the ITCM copy, and leaving it, or a failed ITCM check, switches back. The two copies store which one ran, which
  keeps the compiler from merging them, and the debug strip shows `hook N itcm` while the ITCM copy runs. `memcpy` and `memset`,
  which the app calls for every chunk, moved to ITCM too.
- **Auto volume per block.** The gain is worked out once per 8 samples, from the block's loudest sample, and moves in a straight
  line across the block. It was worked out for every sample, with a division that takes the M7 14 cycles and that it cannot
  overlap with other work. On the PC without auto-vectorisation, Auto volume went from 0.99 to 0.69 ms per second of audio.
  Against the old code on 8 s test signals (calls over noise that steps up 20 dB, a tone stepping between -60 and -6 dBFS, one
  chain and two, On and Bats only), the output's level in each 10 ms window differs by at most 0.06 dB, and its loudest sample
  by at most 0.15 dB.
- **Stages table.** The CPU test has a `Stages` button between `Back` and `Test again`, which shows a second table with the same
  rows. `Totals` switches back. All its figures are % of CPU, like `dsp`:

  | Column | What it times |
  |---|---|
  | `dsp` | as in the Totals table |
  | `in` | meters, the mix of the two inputs, the fade after lost input |
  | `dec` | the chime decoders |
  | `ana` | spectrum, detector, waterfall and snapshots |
  | `te` | time expansion's recording, which runs in every mode, and its playback |
  | `mode` | the listening mode |
  | `vol` | Auto volume and its gate |
  | `out` | fades after a change between one chain and two, the remote's beeps, copies to the output |
  | `rest` | `dsp` minus the stages: the DSP task reading the input ring and queueing the output |
  | `frame`, `copy` | `draw`, split into drawing the frame and copying it to the uncached display |

  The app times the stages with the audio block counter, one step every 21 us. One stage of one chunk is shorter than a step,
  but the steps fall at random points in the stages, so over a row's thousands of chunks the sums come out right. Like `dsp`,
  they include the time the interrupts take while a stage runs. The patch lends the app the counter with `set_stage_clock`.

| Item | B240 | B241 | Limit |
|---|---|---|---|
| ITCM | 75.0 KB | 82.5 KB | 89.2 KB |
| DTCM | 140.2 KB | 141.5 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818eb710 | ends at 0x818ed558 | 0x81900000 |

**What to check.**

- **The hook.** With Debug info on and the bat screen up, does the CPU line read `hook N itcm`? Is N below B239's 7 when stopped
  and 9 when recording? Do the headphones and the recording still sound right? This is the only change to the audio interrupt.
- **CPU test while recording**, synthetic calls on: press REC twice, then SETTINGS, Tools, CPU test, Start test. Photograph the
  Totals table, then press `Stages` and photograph that. B239's recording run is the baseline, for example FD 52 and 61 (Auto
  volume off and on), COMB stereo 44 and 56.
- **Auto volume.** Does On and Bats only sound as before?

## Step 24 test file: GUANO metadata in takes from BAT DETECTOR, settings in three tabs, cheaper chime decoders (built 2026-11-08, never installed: superseded by B248)

`work/patch24/#PortaX8_0246.203` (B246, SHA-256 `d678c87b…3830dcf1f693`). Includes steps 11 to 23. Install this file in place of
B241 or an earlier build. All the checks in `tools/x8patch.py` pass on this file. It has one new stock hook site, so the patch
header is now version 18. B242 to B245 were built earlier the same day and never installed; their files have been deleted.

- **Cheaper chime decoders.** The phone remote's and the chime test's decoders now mix and decimate 192 kHz to 24 kHz in a
  3rd-order CIC stage before the 1 kHz Butterworth, which was 98% of a listening decoder's cost. On the PC, one decoder went
  from 1.76 to 0.62 ms of CPU a second while listening, and from 2.76 to 1.6 during a chime. The decoding tables match the
  old decoder within one trial at the threshold. Details are in the `chime` commits merged on 2026-11-08 (`b60e708` and
  after); `cargo run --release -p chime --example cost --features profile`, run in the Oversample repository, times the stages.

- **Settings in three tabs.** SETTINGS has tabs under the title bar, and the TOOLS screen is gone. `Listen` has Lowest bat
  call, Listen to, Auto volume (full width, with wider choices) and the sounds to mark. `Record` has MIX file, GUANO metadata
  and the phone remote. `Tests` has Debug info, Chime test and CPU test. Every page ends with the power-off note and a
  full-width Done. The screen opens on the page it last showed. The wheel changes the selected setting only while its page
  shows, and a tab selects its page's first setting. Back on the chime test and the CPU test returns to `Tests`. BAT PLAYBACK,
  which offers nothing on `Record`, has two tabs.

- **GUANO metadata.** Each WAV file of a take recorded with the bat screen open gets a GUANO chunk (`guan`) after its audio. The
  patch adds it when the stock recorder closes the file, at the end of the take and when a long take splits at about 4 GB, so each
  file of a split take has its own. How and why is in [GUANO metadata](#guano-metadata-2026-11-08).
- **Switch.** SETTINGS, `Record` has a `GUANO metadata` switch, on by default. Like the other bat settings it goes back to on
  when the recorder is turned off. The patch reads it when a take starts, so a change applies from the next take.
- **Fields.** This is the text the patch's code wrote to a PC copy of `261106_0095_3-4.wav` (a take with 2 marks). Oversample's
  GUANO reader and its reader for chunks after the audio both read it, and ffprobe still reads 5.904 s of audio:

  ```
  GUANO|Version: 1.0
  Timestamp: 2026-11-06T21:30:49
  Length: 5.904000
  Samplerate: 192000
  Make: TASCAM
  Model: Portacapture X8
  Firmware Version: V2.03 with bat patch B246
  Original Filename: 261106_0095_3-4.wav
  ```

  `Timestamp` is the X8's clock with no time zone: the `bext` chunk's date and time, which the stock recorder writes when it
  closes the file, less the length, to the nearest second. `Original Filename` is the name the file was opened with. The record
  command stores the bare name (such as `261106_0095_3-4.wav`), read from the code; the patch leaves the field out if the name is
  not printable ASCII.
- **MIX file switch and REC READY.** With REC READY off for MASTER in MANUAL, no take has a MIX file, but SETTINGS still showed
  the MIX file switch on. The patch now reads MANUAL's track on/off words (bits 6 and 7 are the master). The switch is then
  drawn as an outline, the name greyed, with `REC READY is off for MASTER in MANUAL.` Taps and the wheel do nothing there; the
  app keeps its own setting for when REC READY is back on.
- **CPU test.** While recording, the summary line says whether the take has a MIX file (`MIX file on.` or `MIX file off.`), from
  the stock file mask, since the MIX file costs CPU. A row whose MIX status differs from row 1 gets the `*` that a change of
  recorder state gets. The state lines are shorter, for example `Recording for every row.`, so `Ended at 25 of 26.` still fits.
- **Stack check.** Before it adds the chunk, the hook finds its task's stack in the RTOS task table and adds nothing with under
  2 KB free (it uses about 0.7 KB), or on a stack the table does not list. A file left without GUANO this way looks like a
  stock file.

| Item | B241 | B246 | Limit |
|---|---|---|---|
| ITCM | 82.5 KB | 84.0 KB | 89.2 KB |
| DTCM | 141.5 KB | 141.5 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818ed558 | ends at 0x818f0568 | 0x81900000 |

**What to check.**

1. Record a take of about 30 s from BAT DETECTOR and press MARK twice during it. On a computer, open the WAV file in Oversample.
   Does it list the GUANO fields? Is `Timestamp` within 2 s of when the recording started (the second REC press)? Is
   `Original Filename` the file's name? Without Oversample, `tail -c 600 FILE.wav | strings` prints the text.
2. On the X8, play the take with PLAY in MANUAL and on BAT PLAYBACK. Do both marks show? Add a mark during playback, then check
   on the computer that the file has 3 marks and still has its GUANO text.
3. Turn `GUANO metadata` off on SETTINGS' `Record` tab and record a take. Its files should end with the audio, as stock files do.
4. Record a take in MANUAL opened from its own tile. It should have no GUANO text.
5. In MANUAL, tap MASTER and turn REC READY off, then open BAT DETECTOR. On SETTINGS' `Record` tab, is the MIX file switch an
   outline, with the REC READY line? Turn REC READY back on: does the switch show its earlier setting again?
6. CPU test while recording: does the summary line say `MIX file on.`, or `MIX file off.` with the MIX file switch off?
7. The tabs: does each open its page, and does the wheel change only the outlined setting on the page shown? Does Back on the
   chime test and the CPU test return to `Tests`? Does SETTINGS reopen on the tab last used?
8. CPU test while recording, synthetic calls on, then `Stages`: photograph both tables. The two rows with the chime decoders
   running, and the `dec` column, show what the cheaper decoders save against B239's run. Does the phone remote start and stop
   a take while recording now, with no lost input?
9. If there is time: a take longer than about 46 min at 192 kHz with inputs 3 and 4 splits at about 4 GB. Does each file have its
   own GUANO text, with a `Timestamp` about 46 min apart? A split file without GUANO would mean the stack check stopped it: the
   split runs on a task that has not been identified.

## Step 25 test file: phone chimes set the clock, location log, no pauses in bat takes (built 2026-11-08, never installed: superseded by B249)

`work/patch24/#PortaX8_0248.203` (B248, SHA-256 `7841ee60…73927e5e`). Includes steps 11 to 24. Install this file in place of
B241 or an earlier build: B246 and B247 were never installed, and their files have been deleted. All the checks in `tools/x8patch.py` pass on
this file. No new stock hook site (header version 18).

How the parts work is in [Setting the clock, locations and pauses](#setting-the-clock-locations-and-pauses-2026-11-08).

- **PHONE TIME screen.** The Chime test screen is now `PHONE TIME` (Tests tab, `Phone time`). Under the phone's time it says how
  the X8's clock compares (`X8 clock 12 s behind phone. Chime read 3 s ago.`) and the chime's location. `Set X8 clock` sets the
  X8's clock to the phone's local time. The line above the buttons says what happened.
- **Set X8 clock from chimes.** A new switch on the Record tab, on by default: a chime the phone remote hears on the main screen
  also sets the clock. During a take the set waits until the take ends, and that take's GUANO `Timestamp` comes from the phone's
  time. Once the clock is set from a chime, `Timestamp` carries the phone's UTC offset, for example `2026-11-08T21:30:49+11:00`.
- **Locations.** A chime with a location gives a take's GUANO `Loc Position` when it was read during the take or up to 1 h
  before it started. Locations are also added to `BAT_LOCATIONS.CSV`, beside the takes (`time,latitude,longitude`), once a take,
  as the take's files close. A location read with no take after it is lost at power-off.
- **Lines that say what each switch does now.** On the Record and Tests tabs, the line under each switch follows its
  setting, for example `REC is ignored during a take, so takes have no gaps`. The MIX file switch can be changed whatever
  MANUAL's REC READY for MASTER says: on, it follows REC READY (`MIX file is saved, as MASTER REC READY is on in MANUAL`, or
  `No MIX file: MASTER REC READY is off in MANUAL`); off, `Overrides REC READY: no MIX file for BAT DETECTOR`.
- **Pause with REC.** A new switch on the Record tab, off by default. With it off, REC does nothing while a take from a bat
  tile records, and the main screen says `Pausing is off. STOP ends the take.` Pauses that do happen get a mark where they end
  and GUANO fields `X8Bat|Pauses` and `X8Bat|Paused` (seconds). Takes with no pauses say `X8Bat|Pauses: 0`.

| Item | B241 | B248 | Limit |
|---|---|---|---|
| ITCM | 82.5 KB | 84.3 KB | 89.2 KB |
| DTCM | 141.5 KB | 141.7 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818ed558 | ends at 0x818f39e0 | 0x81900000 |

**What to check.** Do these first, in this order: setting the clock writes to the clock chip, and the log writes a new file.

1. **Set the clock by hand.** Stopped, open SETTINGS, Tests, `Phone time`, and play chimes on the phone. Does the screen show how
   the X8's clock compares? Press `Set X8 clock`. Does it say `X8 clock set to hh:mm:ss.`, and does the X8's own clock (the
   status bar, or the date and time in MANUAL's settings) now show the phone's time? Does the date stay right?
2. **Set from the remote.** Stopped, with the phone remote on, play a Start chime. Does the take start, and is the clock set
   first? Then change the X8's clock by a minute in its menu, record, and play a Stop chime during the take. Is the clock left
   alone until the take ends, then set? Does that take's GUANO `Timestamp` match the phone's time, with `+hh:mm`?
3. **Location.** With location on in the phone page, does `Phone time` show it? After a take, is `Loc Position` in its GUANO,
   and is there a `BAT_LOCATIONS.CSV` beside the takes, with a header line and one line for each chime with a location?
4. **No pauses.** During a take from BAT DETECTOR, press REC. Does the take carry on, with the notice? Its GUANO should say
   `X8Bat|Pauses: 0`.
5. **Pauses.** Turn `Pause with REC` on, then pause and resume a take twice, once for about 10 s. Is there a mark at each
   resume, and do `X8Bat|Pauses: 2` and `X8Bat|Paused` match? Does MARK still make TE captures when pressed by hand?

## Step 26 test file: version 1 of the phone remote format (built 2026-11-08, never installed: superseded by B250)

`work/patch25/#PortaX8_0249.203` (B249, SHA-256 `8ba7b5a3…dcae50a1`). Includes steps 11 to 25. Install this file in place of
B241 or an earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

- **New command format.** A remote chime's deployment ID is now `BATX`, a format version (1), a command (1 start, 2 stop) and
  a 16-bit argument (0). [PHONE_REMOTE.md](PHONE_REMOTE.md) is the format, with the rules for adding commands. B249 does not
  read the old `BATXREC` commands, and B239 to B248 ignore the new ones, so update the phone page (`setup.js?v=3`) with this
  build.
- **Unknown commands.** A chime whose deployment ID starts with `BATX` but has a version, command or argument that B249 does not
  know plays one low note and shows `Unknown phone command.` and `Update the bat firmware.` The Record tab's phone remote panel
  shows `Last: Unknown command`. The chime's time and location are still used.
- **Repeatable builds.** Built with `tools/build.sh`, Rust 1.99.1 (now set in `rust-toolchain.toml`) and chime from the
  pinned Oversample commit, not the local checkout. A clean clone in another folder makes the same file, byte for byte.

| Item | B248 | B249 | Limit |
|---|---|---|---|
| ITCM | 84.3 KB | 84.2 KB | 89.2 KB |
| DTCM | 141.7 KB | 141.7 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818f39e0 | ends at 0x818f3cb0 | 0x81900000 |

**What to check.** Everything in Step 25's list, then:

1. **Start and stop.** With Phone remote on and the phone page reloaded, do `Start recording` and `Stop recording` work as before?
2. **Old phone page.** If a phone still has the old page cached, its commands should do nothing at all. Reload the page.

## Step 85 test file: power off from the phone, and the gain paths in the status reply (B317, not installed)

`work/patch91/#PortaX8_0317.203`, SHA-256 `fe5430a00b06badee98c2d45c2f9a32042957d9dff3f26ebc8bf9c664aa58659`, with its ELF
beside it. B316 plus two things for the phone page, both from the field notes of 2026-12-09.

- **Power off (message 0x4250).** Needs `Remote code` on and the link unlocked, as a touch does. The patch posts button
  code 0x54 to task 1, the code that the stock button events `FUN_80d6c058` post once the power switch has been held
  for 15 repeats with HOLD off. Task 1's loop (`FUN_80d6c9f0`, case 0x54) then calls the power-off `FUN_80dcf588`, which
  shows the logo screen and gives task 4 command 21 (`FUN_80dca8b8`: ends a take, saves the settings, powers off). So
  the phone's power-off takes the same path as the switch from task 1 on. It acts with HOLD on, as the phone's Record
  and Stop do. It answers 0 and posts nothing while task 4 runs a command, or with a bat screen open while a phone command or a
  clock set is under way, because `FUN_80dcf588` gives task 4 its command without checking that it is idle. Task 1's loop lets code
  0x54 through the state that drops most presses (`FUN_80ddb322`), but with a pop-up showing it uses the press to
  close the pop-up, so the phone may have to ask twice. For 2 s after the press is posted the patch gives task 4 no
  clock command and posts no REC.
- **Gain paths (status 0x4240, offset 13).** Bits 0 to 3: input 3, 4, 5, 6 has been on its low-gain path since the last
  status reply. Bits 4 to 7: it has two gain paths now. The DSP task notes the paths on every pass (every 20 ms with no
  bat screen open) and before and after each run of input, so a stay on the low-gain path shorter than a pass can be
  missed with no bat screen open.

The packer's checks, the host tests and three emulator checks pass: `tools/x8prerec_check.py`, `tools/x8ask_check.py`
and the new `tools/x8poweroff_check.py` (13 checks: refused with the code off or the link locked, the press posted
when unlocked, nothing posted while busy, flags left set with no bat screen open do not block it, the gate drops it when locked, the status bits are cleared by a read). The
emulator does not run task 1, so it shows the press being posted, not the X8 powering off. Nothing here has run on a
unit. Patch region free: 3,344 bytes. The patcher page makes it by default from 2026-12-11, and B315 with `?earlier`
in its address.

**To try on the unit:**

1. Power off from the phone page with the X8 stopped on BAT DETECTOR, on MANUAL and on the LAUNCHER. Does it show the
   logo screen and turn off each time? Does it turn on again normally, with the settings kept?
2. Power off from the phone during a take. Does the take's file close and play back whole?
3. With HOLD on, does the phone's power-off still work?
4. With `Remote code` off, the phone page should not offer it.
5. Clap near inputs 3 and 4 with the phone page open: does the bar say `low gain` when the X8's own meter does?

**If it goes wrong.** A power-off that hangs on the logo screen needs the batteries and USB power taken out.

## Step 84 test file: the phone's lowest volume mutes, and PITCH's factor over Bluetooth (B316, not installed)

`work/patch91/#PortaX8_0316.203`, SHA-256 `20699b3a4e41d0d31c238cc9cd9d160503c8a8a7777d8a03c24806f1759a60b3`, with its ELF
beside it. B315 plus two changes, both asked for after the field test of 2026-12-09. Bat setting 39 is PITCH's factor
(4, 8, 10, 16, 20, 32), reported in the settings packet's byte at offset 12, which was 0 from B312. And message 0x424D
takes 41 to mean muted (docs/BLUETOOTH.md). The output gain target is
then -0.0, which the stock firmware never writes (its own mute is 0.0), so a stock write is still told apart from the
patch's. SETTINGS > Sound says "A phone muted the X8's sound" above Back to full volume. The packer's checks, the host
tests and the two emulator checks pass. Nothing here has run on a unit. Patch region free: 4,096 bytes. The patcher page made it by default from 2026-12-10
until B317.

**To try on the unit:** PITCH's factor from the phone page: does the pitch change, and does the X8's own screen show
the new factor? Mute from the phone page; is the output silent in BAT DETECTOR, MANUAL and playback, with no
click? Does the sound come back at the slider's level, and after the X8's own mute (headphones unplugged and back)?

## Step 83 test file: volume, screen and Mono from the phone, and a longer PRE REC (B315, installed 2026-12-09)

Installed and used in the field on 2026-12-09 with the phone page over Bluetooth: "Working well". PRE REC was on; the
takes had not been listened to when this was written, so the numbered checks below are still open.


`work/patch90/#PortaX8_0315.203`, SHA-256 `49d729f9a0bd832c6270bb8bebe7eb3e604cfab3a4195f11c446c0a18886712f`, with its ELF
beside it. B314 plus the five requests in "Requests from use in the field". The packer's checks pass, the host
tests pass, and `tools/x8prerec_check.py` and `tools/x8ask_check.py` pass. Nothing here has run on a unit. Header version 32. Patch region free:
4,208 bytes. DTCM free: 1,044. ITCM free: 12,376.

| Request | What B315 does |
|---|---|
| Headphone volume from the phone | Message 0x424D: the output turned down by 0 to 40 dB, in every app, kept across power-off (docs/BLUETOOTH.md) |
| Turn the X8's screen off and on from the phone | Message 0x424E, and status bit 4 |
| A mono listening option, for one earbud | SETTINGS > Sound > Mono, setting 19 over Bluetooth |
| Record from 8 s ago | A longer PRE REC on bat takes: see below. 6.2 s for inputs 3 and 4 in float, 8.3 s for some other choices |
| The Remote code given to the phone with a confirmation on the X8 | Message 0x424F and a button on SETTINGS > Phone: see below |

### Headphone volume

The stock firmware has one target for the output gain (0x29EDC), and the audio routine moves the gain it uses towards
it. `volume::follow` runs in the patch's audio hook, before the stock routine, and multiplies the target by 10^(-dB/20)
whenever the target is not the value the patch last wrote. The first version ran in task 1 for each message; the output
could then move towards full level for up to a message's wait after the stock firmware wrote a new target, such as at
the end of a mute, so it was moved into the interrupt.

The dB are saved in byte 7 of the bat settings with bit 7 set. That byte held the Older COMB's tuning in kHz up to B311,
which is under 128, so an old value reads as 0 dB. **Limit:** the bat settings are saved only once a bat screen has
been opened on that X8 at least once (their version byte is 0 until then), so on a new install the volume is not kept
until then.

**On the X8.** While the volume is turned down, SETTINGS > Sound shows a button "Back to full volume" with the line
"A phone turned the X8's volume down 12 dB". A press, or a wheel step on it, sets the volume back to 0 dB down, and the
button goes. It was first a switch; a reviewer who saw only the pictures could not tell what turning it off would do.
The task copies the dB to the app on each pass and takes the app's request to undo (`BatApp::set_output_down_db`,
`take_output_down_undone`). With the Remote code off any phone in range can set this volume, as it can set OUTPUT
LEVEL. Outside the bat screens nothing shows it.

**Space.** `sort_unstable_by_key` in `build_snapshot` was 6.5 KB of code (quicksort, heapsort and the pivot code, for
one sort of 160 history slots at each marked call), all of it in ITCM, whose load image is in the patch region. An
insertion sort in its place gave 6,448 bytes back in both. The slots are a ring written in time order, so it moves at
most 6,400 entries.

### The Remote code from the X8

The phone asks with message 0x424F and a number from 10 to 99 that it shows (docs/BLUETOOTH.md has the message and
its rules). While it asks, SETTINGS > Phone shows a filled button "Give code to phone showing 47" where the QR code
is, with "A phone asks for code. Press only if your phone shows 47. Nothing is sent unless you press" beside it. A touch
gives that phone the code, and the phone unlocks in the usual way.

Decisions, with the advisor's review:

- **Only on SETTINGS > Phone.** A locked phone may be a stranger's and can ask at any time, a take included. On any
  other screen the X8 shows nothing, and the phone is told which screen to open.
- **Only a touch.** The button is not a setting, so the wheel cannot press it. Its rectangle is the QR code's,
  which no other control overlaps, and a touch in its first half second is not taken.
- **The code is only handed over.** The message cannot unlock the link, and the wait after a wrong unlock is as
  before.
- **Tied to the connection and the number.** A connect clears a request and a press. The code goes once, to the
  pressed number, within 5 s of the press.
- **In clear.** The digits cross Bluetooth unencrypted after the press.

A reviewer who saw only the first picture read "the same number" as the code and "phone 47" as a phone's name, and
did not take the grey button for one; the wording and the fill come from that. A second reviewer read "Nothing is
sent otherwise" as "nothing is sent if your phone shows another number", which is false, and "Phone asks" as the
owner's phone. The second reviewer also wanted Done drawn grey while the button shows, which it now is.

SETTINGS > Record > Longer PRE REC (setting 20 over Bluetooth, on by default) turns the longer PRE REC off:
the buffer is then TASCAM's 2 s. The switch's line gives the length. While the ring is armed for a bat take it is the armed length ("PRE REC is keeping the last 6 s"). Otherwise it is what the patch would set for the file mask and sample size as they are, without the room on the card ("PRE REC keeps 6 s with these inputs"), or the setting that keeps it at the stock length: "PRE REC is longer only at 176.4 or 192 kHz", "PRE REC keeps 2 s while DUAL REC is on", and "Not made longer with these recording settings" for anything else (the stock 8 s mode byte, or descriptors that are not the stock layout). Not checked on the unit: whether the file mask is up to date before the first arming. The patcher page makes B315 by default, and B312 with `?earlier` in its address.

**Checked:** host tests of the gate (first packet only, not as a get, does not unlock) and of the app (the button
only on the Phone page with a code in use, a touch gives the number once, the wheel gives nothing); in the emulator
(`tools/x8ask_check.py`, 16 cases) each state, the code sent once and only to the pressed number, a press older than
5 s, a connect clearing both, and the gate hook reading the request alone on a locked link. **Not checked:** on the
unit, and with the phone page against a real X8.

### Screen off and on

Off sets the stock dimmed flag and level 0, as the stock BACKLIGHT timer does, then writes PWM 0. `backlight::follow`
keeps it at 0 while the flag is set, on any screen. The stock wake (`FUN_80d7058e`, a touch or a button) clears the
flag; it relights only when BACKLIGHT is not OFF, and with OFF the patch writes the BRIGHTNESS level itself. A wheel turn
on a bat screen and a button under HOLD do not wake, as with Backlight off when dimmed.

### Mono

The switch is directly under Listen to on the Sound page, without a line of its own: Listen to's line says what each
ear hears. The panels under it move up 46 px while Mono is not shown (`layout::under_mono`), which one input heard
gives. Auto volume's note "Changes what you hear, not the recording" has its own line under the name; as a tag beside
the name it read on from it.

With Mono on, `wants_stereo` is false, so HET, COMB, PITCH and 1:1 run one chain on the average of the two inputs, as FD
and TE always do. Saved in bit 4 of byte 14.

### A longer PRE REC

Research: "Record from 8 s ago" under "Requests from use in the field", and these corrections from a second reading.

- **The ring's layout is two descriptors in RAM**, 0x81913D40 (mono tracks) and 0x81913D60 (stereo pairs): base, bytes
  in a slot, frames in a slot, channels. Track N's ring is slot N. Three stock functions read them: the arming function
  `FUN_80db781c` (which copies them into the audio interrupt's writer state at 0x2A2E0 and builds the writer's track
  masks from the file mask), the ITCM writers, and `FUN_80dbc458`, which copies the ring into the take's files.
- **`FUN_80db781c` is reached only through the word at 0x8172E214** in the recorder's command table. It calls nothing.
- **The stock 8 s mode (settings + 0xAE6) is a whole capture mode** with about 40 read sites: REC, STOP and pause all
  behave differently with it on. The patch leaves it alone.
- At 176.4 and 192 kHz the second set of descriptors (DUAL REC) has the same base as the first.

**What B315 does.** `prerec_arm_hook` replaces that table word. With interrupts off it sets the two descriptors' lengths
for the file mask as it is at that moment, then calls the stock function. The length is the stock 396,288 frames times
the largest whole number, up to 4, for which the slots up to the highest armed track fit in the stock area of
19,021,824 bytes (`x8_patch::prerec::multiple`). The bases are not moved.

| Tracks recorded at 192 kHz | Float | 24-bit |
|---|---|---|
| Inputs 1 and 2 | 8.256 s | 8.256 s |
| Inputs 3 and 4 | 6.192 s | 8.256 s |
| Inputs 5 and 6 | 4.128 s | 4.128 s |
| Any, with the MIX file | 2.064 s (stock) | 2.064 s (stock) |

Rules:

- Only on a take from BAT DETECTOR, with the stock PRE REC setting on, DUAL REC off and the 8 s mode off. There is no
  switch for it on the X8: the Record page has no room for one.
- Only from the stock 176.4 and 192 kHz layout, or from the patch's own. At other rates, and when the stock firmware
  has rewritten the descriptors, they are left alone.
- The length is taken down until the card has room for the ring and 3 s more: the stock code takes the ring's frames
  off the room left without a check.
- During a take (a pause arms the ring again) nothing is changed. If the mask then has a track whose slot would end
  after the area, the ring is not armed and the hook returns 1, as the stock function does when it does not arm.
- The next arming outside BAT DETECTOR writes the stock lengths back.

**8.256 s for inputs 3 and 4 in float** needs the base moved down by two slots, to 0x816DBAD8, which is inside the
firmware image; only the writer's mask would keep the audio interrupt from writing there. Not built.

**`X8Bat|Preroll`.** The stock count of frames taken from the ring (recorder + 0x62C) goes up again at each resume
and is cleared at a split. The DSP task copies it once, when it first becomes non-zero in a bat take, with the number
of files (`prerec::track`); each file's GUANO then gets it once (`prerec::for_file`).

**Checked in the emulator** (`tools/x8prerec_check.py <update file> <ELF>`): the patch's hook and the stock arming
function, then the stock ITCM writer `FUN_00018bdc` for one ring and 1,000 frames more. For the six track choices above,
a closed bat screen and two cards with little room: every byte written is inside the area, each armed track's slot is
full of that track's samples at base + N x slot bytes, and no other slot is written. Then a sequence without resetting
the descriptors: a pause leaves the length, a pause with the MIX added to the mask does not arm, and arming outside
BAT DETECTOR gives the stock length.

**Not checked, and to try on the unit:**

1. Does a take from standby start with about 6 s (inputs 3 and 4, float) from before REC? Does `X8Bat|Preroll` say so,
   and does the sound run on without a gap or a repeat where the ring ends?
2. The same with REC PAUSE off, where the stock firmware arms the ring while stopped: the mask may still have the MIX
   then, which gives the stock 2 s.
3. Does the card keep up at the start of a take (the ring is up to 12.7 MB for two tracks)? Any write error?
4. A pause and resume with PRE REC on, a take that splits, and MANUAL's own takes afterwards (stock 2 s).
5. Arming another track during standby: if the ring is not armed again, that track's file starts with sound from the
   wrong place. Read from the code only that the copy uses the mask of the moment.
6. Volume: is there any loud moment at an unmute, on opening an app, or with USB audio?
7. The Remote code from the X8: with the phone page, does the button appear on SETTINGS > Phone within a second or
   two, does a touch give the code, and does the page then connect? Does it go when the phone cancels?
8. Screen off from the phone on USB power, where the stock firmware writes the brightness again from time to time: does
   it flash?

## Step 82 test file: a phone deletes files only with the Remote code (B314, not installed)

The owner asked (2026-12-09) that the bat firmware add no risk over stock, and that file deletion need the Remote code.
This is the one place where the bat firmware refuses something the stock firmware allows.

| What a phone asks for | Remote code off | Remote code on |
|---|---|---|
| Touch the screen, pictures of the screen | refused (since B305) | after the code |
| Memory, other than the CPU test's log | refused (since B303) | after the code |
| Delete a file | refused (new in B314) | after the code |
| Everything else in TASCAM's protocol | allowed, as on stock | after the code |

**How.** `bluetooth_gate_hook` sees each decoded frame before the stock reader. With the code off it calls
`link_lock::strip_deletes`, which walks the frame as the reader does and zeroes the `DR` of each file delete packet (class
0x40, command 0x40); the reader then steps over those 14 bytes. A frame whose first packet is in the reader's text form
(`CC` and 24 hex digits, which `FUN_80d90d58` turns into bytes) is dropped whole when it is a delete. Frames of an upload
(state byte 0x8196D6EC + 0x8AF is 1 or 3) are raw bytes and are left alone.

**Checked:** the unit tests in `link_lock`; in the emulator, the stock reader handles packets 0 and 28 of a three-packet
frame whose middle `DR` is zeroed, and handles a `CC` frame as one packet. **Not checked:** on the unit.

`work/patch89/#PortaX8_0314.203`, SHA-256 `755977f210d56d2cb68c24c1f2a637eb5b98154454ec89bb8a419e049aefc768`. The packer's
checks pass, `tools/x8emu_watch.py` gives the same counts as before. The phone page (batchi-chime deb2bea, not pushed)
shows no Delete in BROWSE on B314 or later while the code is off, and says where to turn it on.

Still open to any phone with the code off, as on stock: record and stop, settings, and the upload commands 0x50 to 0x57.
The write-up of the packet fault as a security matter is `docs/SECURITY-packet-reader.md`.

## Step 81 test file: the packet reader that goes back (B313, not installed)

B313 is B312 with one more change to TASCAM's code: 2 bytes in the packet reader. The same Rust build as B312
(`work/patch88/x8-patch-0313.elf` is a copy of B312's). `work/patch88/#PortaX8_0313.203`, SHA-256
`4e7cb04965ecfefc8aa9a87cc3bd8a914abc86377266889751cf4750b91851de`. The packer's checks pass and `tools/x8emu_watch.py` gives the
same counts as for B310. Not run on the unit.

### The packet reader that goes back

`FUN_80d90d58(buffer, length, source)` walks the packets of one decoded frame from the phone. Its place in the frame is `r5`.

1. After each packet the place goes forward by 14, or by 14 plus the length field for a payload packet (class 0xF0, kinds other
   than 0x50 and 0x51), and is then cut to 16 bits (`uxth r5, r5` at 0x80D90ED8).
2. A payload packet whose length runs past the end of the frame gets 0xFFAA written into its length field (0x80D90F5E) and is
   passed to the handler. The place still goes forward by the length that was read.
3. With a length of 0xFFF2 the sum is 0x10000 more, which in 16 bits is the same place. The reader reads the packet again, now
   with the length 0xFFAA, and the place goes back by 0x48.
4. From there the reader finds the earlier packets again, handles them again, reaches the same packet and goes back again,
   without end. The Bluetooth task has priority 3, so the screen and the buttons would stop as in the UART freeze. A packet
   in the first 0x48 bytes of a frame does not do it: the place wraps to a value past the end and the loop ends.

Any phone that can connect can send that frame; the stock firmware asks for no code.

**The fix** is a `nop` in place of the `uxth` (`apply_reader_fix` in `tools/x8patch.py`). The place stays 32 bits wide, so after
such a packet it is past the end of the frame and the loop ends at its own check (`cmp r0, r5; blt` at 0x80D90EE0, with the
frame's length less 14 in `r0`). The place is used as an index only after that check. For a frame without such a packet the
place never reaches 0x10000, and the code does the same as before.

**In the emulator** (`tools/x8uartfix.py check`, stock reader and fixed reader on the same frames, with the packet handler
and memcpy replaced by stubs):

| Frame | Stock | Fixed |
|---|---|---|
| Six packets | returns, 6 handled | the same |
| A payload packet of 4 bytes between two packets | returns, 3 handled | the same |
| A payload packet too long by 242 bytes, after six packets | returns, 7 handled | the same |
| A payload packet with length 0xFFF2, alone | returns, handled twice | returns, handled once |
| A payload packet with length 0xFFF2, after six packets | does not return: 59,701 packets handled in 2,000,000 instructions | returns, 7 handled |
| A payload packet with length 0xFFFF, after six packets | returns, 7 handled | the same |

Not tried on an X8: sending the frame to a unit without the fix would freeze it.

**The stock firmware with both fixes.** `tools/x8uartfix.py pack <official file> <out> --build 1218` now writes V2.03 with the
UART fix and this one, and nothing else: 2 more bytes differ than in build 1217. `work/stock-bluetooth-fixes/#PortaX8_1218.203`,
SHA-256 `9b80cd57bdd7f841bd9dbe3f04ba91d7bee4e0b8981525fa447409fc187dca18`. Not installed on any unit. The patcher page's
second choice makes this file (it made build 1217 for a few hours on 2026-12-09, never published).

## Step 80 test file: Older COMB removed (installed 2026-12-09)

B312 is B311 without `Older COMB (3 frequencies)`, which the owner asked to drop (2026-12-09). `work/patch87/#PortaX8_0312.203`,
SHA-256 `af79b097e1ce83345f2a10adc0b3f1631fe8e4c0c2e1759d1fa6dc16cd9e729b`. All the checks in `tools/x8patch.py` pass,
bat-app's 237 tests and x8-patch's 110 pass, and `tools/x8emu_watch.py` gives the same counts as for B310. Installed by the owner 2026-12-09 and running; the phone page shows B312.

- **Gone:** the switch on SETTINGS > Sound, the 3-frequency comb and its tuning with the wheel and on the waterfall, and COMB's
  `Tuned to ... kHz` line. COMB is the one that covers all frequencies from Lowest bat call up.
- **Kept as reserved, so nothing else moves:** in the saved settings, bit 2 of byte 14 (the switch) and byte 7 (its tuning) are
  written as 0 and not read. Over Bluetooth, bat setting 8 (the switch) is not offered and reads as off, and 36 (COMB tuning)
  reads as 0; a set of either changes nothing.
- **The phone page needs no change:** it hides a switch that the X8 does not offer, and shows the COMB tuning slider only while
  setting 8 is on.
- **Space:** 4,520 bytes of the patch region are free (88 in B311), ITCM code is 85,192 bytes (86,024) and DTCM 155,364
  (155,580).
- `HetComb` stays in bat-dsp: two tests of COMB compare with it, and it takes no room in the patch.

## Step 79 test file: unlocks wait 1 s after a wrong Remote code (not installed)

B311 is B310 plus a wait in the Bluetooth lock. `work/patch86/#PortaX8_0311.203`, SHA-256
`a423d9b14c2fb205ca3194f98d5d8251e4dac761e297c53bad9630fab3903682`. All the checks in `tools/x8patch.py` pass, the crate's 110
tests pass, and `tools/x8emu_watch.py` gives the same counts as for B310. Not run on the unit.

**The wait.** An unlock packet whose check is wrong starts a wait of 1 second. An unlock that arrives during the wait is dropped
without an answer, whether its check is right or wrong. The check is 16 bits, so a phone that tries every value needs 65,536
tries at most, 32,768 on average: about 9 hours at one a second, where it was about 55 minutes at 10 packets a second.
`link_lock::in_wait` holds the rule and has a test; `bluetooth_gate_hook` keeps the time of the last wrong unlock in `WRONG_AT`.

**How the second is measured.** In audio blocks (`BLOCKS`, which the audio hook advances 48,000 times a second at 192 kHz). The
count stands still while the audio interrupt is not running, and a count that stopped during a wait would stay inside it. So
an unlock is dropped only if the count has moved since the wrong unlock and since the last unlock dropped (`DROPPED_AT`): with
a stopped count, the second try gets through. A packet takes about 1.5 ms to arrive, far longer than a block, so while audio
runs the count always moves between two packets.

**What the phone page shows.** A dropped unlock gets no answer. What the page says then was not checked. Typing a corrected
code takes longer than a second, so the page was not changed.

**Room for it.** The patch region was full: B310's last buffer ended at 0x81900000 exactly. The four location log rings, the
action queue and the touch queue (448 bytes) moved from the patch region to DTCM. DTCM is not zeroed at start-up. That is
safe for these six because each entry is written before its write index lets the reader reach it; the indices themselves stay
in zeroed memory. After B311 the patch region has 88 bytes free and DTCM 836. `bluetooth_gate_hook` grew from 364 to 734 bytes for this (the
compiler lays the inlined `gate` out differently); keeping `is_unlock` out of line made it larger still. The next feature needs more: the 307 KB
off-screen frame (`FRAME`) is the largest thing that could move out of the region.

## Step 78 test file: a fix for a UART interrupt that never stops (installed 2026-12-09)

B310 is B309 plus a fix in the stock UART driver. The fault is the likely cause of the B308 freeze (Step 76), and it is in TASCAM's
firmware, not in the patch. It was found by reading the code, and the B308 rows fit it. On the unit the repair has since run 4
times in a 4 hour take, with no freeze (below).

**On the unit, 2026-12-09.** Installed by the owner; the phone page shows B310 and the repair count read 0 at first. A soak from
a PC (Chrome on Linux, the live phone page): a 192 kHz take from BAT DETECTOR, a screen picture read every 20 s, the count and
`BLOCKS` read each round, and 200-byte memory reads about 8 times a second.

| | |
|---|---|
| Take | 3:34:50 AM to 7:34:38 AM, 3 h 59 min 48 s, stopped by the script |
| Freeze | none |
| Repair count (0x818300CC) | 0 at 34 min into the take, 4 at the end |
| Screen pictures | 682 read, 0 failed |
| Count and `BLOCKS` reads | 682 rounds, 0 failed |
| 200-byte memory reads | 103,513 read, 1 failed (its time was not logged) |
| `BLOCKS` | 47,999.6 a second over 14,387 s, so the audio did not stall |
| Time since power-on at 7:41 AM | 4.42 h (from `BLOCKS`) |

The count goes up only on the routine's repair path: the interrupt taken with TIE on and no bytes left to send
(`uart_fix_stub` in `tools/x8patch.py`). So the state that the stock handler cannot leave did occur 4 times in about 4 hours
under this load, and each time the X8 went on. The rough figure below, once in 1.4 hours, is close to that. This is strong
support for the cause, short of proof: no run without the fix was made under the same load, and when each repair happened was
not logged. The next round samples the count every 1.5 s and logs the time, `BLOCKS` and the take's counter at each change.

**Second round, 2026-12-09.** A take from 7:50:31 AM, with the count read every 1.7 s, pictures every 20 s and about 6 memory
reads a second. The owner stopped it at 10:06:45 AM (2 h 16 min) to install B312. No freeze.

| | |
|---|---|
| Repairs | 2: at 7:56:00 AM (5:26 into the take) and 8:01:37 AM (11:03). Count 4 to 6 |
| File splits | 8:37:07 and 9:23:41 AM, at 46:31 and 46:30 of the take's counter. No repair near either |
| Screen pictures | 405 read. 3 failed in the first minute, because the page's X8 screen section was closed |
| 200-byte memory reads | 46,642 read, 2 failed (10:05:21 AM, and 10:06:44 AM at the stop) |
| `BLOCKS` | 47,999.9 a second over 8,183 s |

The first repair came between two picture reads: the last one had ended 5 to 7 s before. The second was seen 1.4 s after a
picture read ended, with the count read every 1.7 s, so it happened in the last 0.3 s of that read or just after it. Two
repairs do not show a pattern. Both rounds together: 6 repairs in about 6.9 hours with B310 running, none in the last 2 hours.

The take's counter read 0:06:55 at the end, so the take was split into files: at 192 kHz float stereo a 4 GB file lasts about
46.6 min, which gives 5 splits and 6 files. BROWSE lists `261209_0204` to `261209_0210` and the next name is `261209_0211`. The
page does not show lengths, so the files were not checked. After the script's Stop the page showed `Standby`, and BROWSE was
refused ("not allowed now") until Stop was pressed once more.

**The link that connects and gets no replies: Chrome, not the X8.** In the first try at that soak the script dropped the link
and connected again, and the page then got no answers for about 4 minutes while its button showed a connection. Repeated on
2026-12-09 with the page's own button, 10 s after a Disconnect, with `bluetoothctl scan on` running:

| Try | Result |
|---|---|
| 7:43 AM | "X8 not found" after about 30 s |
| 7:44 AM, after a page reload | connected in about 16 s, replies |
| 7:44 AM | connected after 26.5 s, **no replies** |
| 7:48 AM | "X8 not found" after 25 s |
| 7:49 AM, after a page reload | connected in 10 s, replies |

In the no-replies state the X8 was sending its status packets twice a second and BlueZ received them (the characteristic's
`Value` over D-Bus changed, `Notifying` true), but Chrome gave the page no `characteristicvaluechanged` event on either
characteristic. `readValue` worked. `startNotifications` again changed nothing. `stopNotifications` and then
`startNotifications` brought the FIFO's events back; the Credits characteristic still gave none, and a memory read still
timed out. So Chrome on Linux seems to keep a notify session from the earlier connection that no longer delivers. The X8 and
its adapter were working. What the page's sends did was not looked at: a send needs a credit and the page starts each
connection with none (`txCredits` in `x8_bt.js`), so with no Credits event nothing should have gone out, and the page had
also sent no unlock. The note in `x8_bt_tab.js` that blames the adapter for giving no credits after a drop (2026-12-08)
probably describes this state.

The first soak differed in one way: `Record` pressed in the silent 4 minutes reported "no answer from the X8", but the X8
later showed a stopped take of 4 min 9 s, which fits a take that started at that press and ended when the page was reloaded.
So that time the page's writes reached the X8, and only the replies were lost.

The page's fix (batchi-chime, `connect` and `attach` in `x8_bt.js`, written 2026-12-09, not pushed): a new connection
waits 2.5 s for its first notification. Without one, the page turns the notifications off, disconnects, waits 1 s and connects
once more. A pressed Disconnect also turns the notifications off first. Stop and start alone would not be enough, because the
credits that Chrome dropped stay lost. Tried only with the fake X8 (`FakeX8.silentConnections = 1`: connected in 4.3 s).
Pushed 2026-12-09 (batchi-chime 21dfec6) and tried on the X8 with B312, from Chrome on Linux with the scan running, each
connect 10 s after a Disconnect on the same page load:

| Try | Result |
|---|---|
| 10:28:22 AM, first connect | connected in 1 s, replies |
| 10:28:30 AM | connected in 22 s on the second `gatt.connect`, replies |
| 10:29:08 AM | "X8 not found" after 14.5 s: Chrome refused two `gatt.connect` calls in a row |

For the third try's failure the page now tries a remembered X8 up to 4 times in 40 s, up from 2 in 25 s (batchi-chime
453505a, pushed). With that, 6 more connects from one page load, 10:48 to 10:53 AM:

| Connect | Result |
|---|---|
| 1 | connected in 5 s, replies |
| 2 to 5 | connected in 35, 22, 30 and 30 s, on the second or third `gatt.connect`, replies |
| 6 | "X8 not found" after 77 s and 3 `gatt.connect` calls |

No connection was silent in the 9 tries with the new page (the old page: 1 silent in 3). That is too few to say that
turning the notifications off before a disconnect prevents the fault, and the replacement of a silent connection has still
only run against the fake X8. Chrome on Linux stays slow and sometimes fails to find the X8 on a later connect of a page
load; a reload has connected every time. Not tried on a phone.

**What makes a connect fail, timed 2026-12-09.** 14 `gatt.connect` calls on the remembered X8 from Chrome on Linux, with no
`bluetoothctl` scan running:

| Error | When | The next try |
|---|---|---|
| "Connection attempt failed" (4 times) | after 1.6 to 7.3 s | made at once, connected in under 1 ms every time |
| "Bluetooth Device is no longer in range" (two runs of 6) | in under 3 ms | the same error: BlueZ had dropped the X8 from its list |

`watchAdvertisements` never gave an `advertisementreceived` event in 20 s. After one such wait the connect worked, after
another it was still "no longer in range", so it is not a dependable way to start a scan. The page had waited up to 5 s for
an advertisement between tries; batchi-chime 9d3a803 (not pushed, not tried on an X8) tries again at once after a slow failure,
opens the chooser after two failures at once (the chooser scans), and gives a device picked in the chooser 3 tries where it
had 1. The last one is the likely cause of "a retry or two" on a phone, where the chooser is used every time.

**A second copy of the X8 on a phone, 2026-12-09.** The owner's phone connected to the X8 as a new device, without its
Remote code, so the bat commands did not show. When the remembered id does not connect, the chooser opens on the next press,
and that press added the X8 again in place of giving the selected X8 its new id. Fixed in batchi-chime 67a3fdf (pushed,
tried with the fake X8).

**The phantom prompt.** After that, the X8 was in MANUAL showing the stock "PHANTOM: ON, Are you sure?" prompt, and `Record`
and `BAT DETECTOR` from the page did nothing until it was answered (NO, from the page's picture). What raised the prompt was
not seen; the page's `BAT DETECTOR` button had been pressed shortly before.

### The UART transmit interrupt that never stops

The Bluetooth adapter's UART (LPUART4) is driven by NXP's `fsl_lpuart` driver. Two interrupt enables in the UART's control register
(CTRL, base + 0x18) matter here: TIE (bit 23), for "the transmit register has room", and TCIE (bit 22), for "the last byte has gone".

1. Task 1 starts a send. `FUN_80e01f2a` stores the bytes and their count in the driver's handle and turns TIE on.
2. The interrupt handler `FUN_80e021cc` writes bytes into the UART while the handle's count (handle + 4) is not 0. When the count
   reaches 0 it turns TIE off and TCIE on.
3. The Bluetooth task changes other bits of CTRL while it reads: it loads CTRL, changes the value and stores it, with interrupts
   left on. The pairs are at 0x80e02048 and 0x80e02050, 0x80e0210c and 0x80e02112, 0x80e02142 and 0x80e02148 (`FUN_80e01fbe`), 0x80e01f14
   and 0x80e01f1a (`FUN_80e01ee4`), 0x80e01ed8 and 0x80e01ede (`FUN_80e01e8a`).
4. If the interrupt of step 2 comes between a load and its store, the task stores the old value: TIE on again, TCIE off.
5. The UART asks for the interrupt as soon as its transmit register is empty. The handler turns TIE off only inside
   `while (count != 0 && room != 0)`, so with a count of 0 it returns with TIE still on, and the interrupt is taken again at once.
   No task runs again: no buttons, no power switch, no screen. The audio interrupt has a higher priority and goes on, which is why
   the patch's watch could still draw its rows. The adapter is a separate module and still accepts a connection.

The UART's init (`FUN_80e01978`) turns on its 4-byte transmit FIFO with a watermark of 0, so the transmit register counts as empty
only when the FIFO is empty: up to 3 byte times after the handler's last write (about 87 µs each at 115,200 baud), and longer while
the adapter holds CTS. The interrupt without end starts then, and the task it stops is whichever is running by then. The B308 rows
show the Bluetooth task in its read loop, a loop that polls for 250 µs a byte without sleeping. That fits if the task went from
the driver to that loop without sleeping in between, which has not been traced. A send whose last write found the UART idle would
start the interrupt at once, with the task still in the driver.

For this to happen, a send's last interrupt has to come inside a few instructions of the Bluetooth task. A rough figure: with 200
packets sent and 50 of those pairs run each second (a picture being read), and 20 ns for a pair, it happens about once in 1.4 hours.
Both freezes (B306 and B308) came with the phone page in use. NXP's later versions of the driver turn interrupts off around these
pairs. TASCAM's V2.01 has the same driver code (Step 76), and the reports of freezes with the adapter fitted fit this too.

### The fix

The handler's first instruction (`push.w {r4-r11, lr}` at 0x80e021cc) becomes a branch to a routine of 48 bytes at 0x8182fc80. The
stock image ends with 898 bytes of 0xFF from 0x8182fc7a, and the bootloader copies them into SDRAM with the rest. The routine:

- If TIE is on and the handle's count is 0, it turns TIE off. If the handle's send state (handle + 0x2c) says a send is still in
  progress, it also turns TCIE on, so the handler reports the send as finished and task 1's send returns.
- It adds 1 to the word at 0x818300cc (`uart_repairs` in the patch header, header version 31).
- It runs the instruction it replaced and continues at 0x80e021d0.

`tools/x8patch.py` holds the routine (`uart_fix_stub`) and checks the stock bytes at both places. The handler serves every LPUART
that the driver has a handle for, and the routine reads only its two arguments, so it does the same for any of them.

- **Memory protection.** MPU region 5 (table at 0x80e01408) is 0x80000000 to 0x83ffffff, read and write, executable and cached. The
  regions above it start at 0x84000000. So the routine's address runs code as the rest of the stock image does, and the patch
  header's word can be written.
- **Update mode.** The handler is not in the start-up or update-mode ranges that `tools/x8fw.py` protects. The Bluetooth task sets
  up the UART itself (`FUN_80e0153c`, called only from `FUN_80de07f8`), and nothing was found that keeps the task from starting in
  update mode, so assume the routine runs there too when the adapter is fitted. Without the adapter the UART receives nothing, and
  the stock sender sends nothing because it checks the adapter's pin first, so the handler should not run at all. That is the
  first thing to try if a unit with the fix would not start. It has not been tested.

**Checked in an emulator.** `tools/x8uartfix.py check <official file>` runs the stock handler and the fixed one in Unicorn:

| State | Stock handler | Fixed handler |
|---|---|---|
| 3 or 9 bytes left to send, the last byte sent, a byte received, a byte received during a send, nothing to do | | The same registers, handle, bytes sent and events as stock; nothing counted |
| The fault: the last byte goes out, then CTRL's old value is written back | Still taken after 1,000 interrupts, send never finished | 1 interrupt, send finished, 1 repair counted |
| TIE on while no send is in progress | | TIE off, TCIE left off, no event |

**How B310 can confirm the cause.** A phone that has given the Remote code can read the count with a memory read (0x424A) of 4
bytes at 0x818300cc. It is 0 after power-on. Any other value means the fault happened and the fix caught it. If B310 freezes
anyway, the B309 rows are still there: a UART interrupt without end shows as an `n` row whose first word is near 0x4000 and whose
last two words are equal, bit 23 in the `a` row's first word, and bit 23 in the `b` row's last word.

`work/patch85/#PortaX8_0310.203`, SHA-256 `977a5bf139cba076841fa28c070688306a456c0d5762320e0b555b65105c0c27`. All the checks in
`tools/x8patch.py` pass, and `tools/x8emu_watch.py` gives the same counts as for B309.

### The stock firmware with only this fix

`tools/x8uartfix.py pack <official file> <out> --build 1217` writes V2.03 with the same routine, without the count (34 bytes), and
nothing else: 37 bytes differ from the official file. `work/stock-uart-fix/#PortaX8_1217.203`, SHA-256
`1830fe025763212c12a042e8b45af78de3e06f69c5742659da4a24c8b4cf0ac7`. The update screen shows build 1217. Not installed on any unit.

## Step 77 test file: a watch screen that shows what keeps the processor (not installed)

`work/patch84/#PortaX8_0309.203` (B309, SHA-256 `b687802b…aad7df5976`). This file is B308 (Step 76) plus the change below. All the checks
in `tools/x8patch.py` pass, and two builds give the same file, the second one from an empty target folder. It is for finding the cause
of B308's freeze (Step 76).

**Checked in an emulator, not on the unit.** `tools/x8emu_watch.py` (Unicorn) runs `crash::watch` and `crash::sample` from the packed
image with a made-up state: 12,000 audio interrupts that stop the Bluetooth task in its wait loop, 3,000 that stop the UART's handler,
and 1,384 that stop another task. The counts come out right, and the rows it draws are below. The script does not run the audio hook
that calls `sample`.

![B309's watch rows in the emulator](screens/b309-watch-screen.png)

When a bat screen is open and the DSP task has not run for 8 s, the audio interrupt looks at 16,384 of its own calls (0.34 s at
192 kHz) and then, 10 s after the DSP task's last pass, draws the rows. The first row is now `Bat screen stuck. Photograph this.`
The rows after a fault are as before.

| Row | Words |
|---|---|
| p, r | As before: pc, lr, xPSR and the stack pointer, then r0 to r3, of the task that the audio interrupt stopped when the rows were drawn. |
| n | How many of the 16,384 (0x4000) calls had interrupted another handler. In how many the task underneath was the stock Bluetooth task. The lowest and the highest address at which that task had stopped (`ffffffff` and 0 when it was never underneath). |
| a | The interrupts that were being handled in any of those calls: IABR0 to IABR3, a bit for each interrupt. |
| b | The build number with 1 in the low half, or 3 when the ITCM check has failed. IABR4. The Bluetooth UART's STAT and CTRL (0 while the UART's clock is off). |
| u | The word at `driver + 0x63C` (the Bluetooth driver's state is its high half: 0x012D with a phone connected). `driver + 0x648`. The UART ring's two positions (`handle + 0x20`: where the next byte goes in the low half, where the next read starts in the high half). The word at `handle + 0x2C` (its second byte is 3 while a read waits for bytes). |
| s | As before: likely return addresses on the stack. |

How to read them:

- **A Bluetooth task that never sleeps:** the second word of n is near 0x4000, and the two addresses are both inside the task
  (0x80DE07F8 to 0x80DE1608) or in what it calls. The first word of n is low.
- **An interrupt that comes without end:** the first word of n is near 0x4000 (the second word may be high too, because the Bluetooth
  task can be the task underneath the handler), and the a row has that interrupt's bit: bit 23 of
  IABR0 for the Bluetooth UART (interrupt 23), bit 17 of IABR2 for GPIO1 pins 16 to 31 (interrupt 81). The audio interrupt's own bit
  is always there. SysTick, PendSV and SVC have no bit, so a high first word with no other bit means one of those.
- **Another task keeps the processor:** both words of n are low. The p row and the s rows then show which task.
- **The ITCM check failed:** b's low half is 3. Nothing was looked at, because only the ITCM copy of the audio hook looks.

**Memory.** The patch region is full to within 16 bytes: the first try was 64 bytes too large. The counts are in DTCM (32 bytes).

## Step 76 test file: larger rings for takes with many tracks (installed 2026-12-08; crash screen seen 2026-12-09)

`work/patch83/#PortaX8_0308.203` (B308, SHA-256 `71aa0abe…d30c0e06`). This file is B307 (Step 75) plus the change below and the smaller
SDRAM copy of the audio hook (commit `68bff42`). All the checks in `tools/x8patch.py` pass, and two builds give the same file,
the second one from an empty target folder. The crash screen is still in it.

It is for the grey columns and headphone dropouts in takes with many tracks (Step 75). The recording tasks hold the DSP task up, and
the rings between the audio interrupt and the bat app were too small to cover that.

| | B307 | B308 |
|---|---|---|
| Input ring | 8,192 frames (43 ms), DTCM | 15,360 frames (80 ms), cached SDRAM at 0x865e2000 |
| Output ring | 15,360 frames, two `f32` each, cached SDRAM at 0x865e2000 | 16,384 frames (85 ms), two 16-bit samples each, DTCM |
| Output queued before the headphones start, which is how far they lag | 8,192 frames (43 ms) | 12,288 frames (64 ms) |
| The same after a dropout, at most | 75 to 80 ms | 85 ms |
| The analysis is skipped when | more than 5,120 frames of input wait (27 ms) | the input ring has less than 16 ms of room, or the headphones less than 16 ms of sound left |

- **With the headphones muted** (`Mute while recording`) only the input ring counts, so the analysis is skipped only after a hold-up
  of more than about 64 ms.
- **16 bits** put the rounding noise of the headphone sound about 98 dB below the loudest sound the bat app plays. The recordings
  are not affected.
- **BAT PLAYBACK** queues 75 ms instead of 64 ms, because the audio hook now waits for 64 ms before it starts.
- The code is in `x8_patch::rings`, with host tests.

**A model of the rings** (one step for each audio block; the hold-ups are made up so that B307's row is near Step 75's figures):

| | Analysis skipped | Headphone dropouts in 181 s |
|---|---|---|
| B307 | 1.9% | 3.9 |
| B308 | 0.02% | 0.1 |

The real hold-ups have not been measured, so this says only that the change can help.

**Counters, readable over Bluetooth.** `HOLD_UPS` (0x81890154, 5 words) counts the gaps of at least 20, 30, 45, 60 and 80 ms between two looks at the
input ring, and `HOLD_UP_MOST` (0x8188FF70) is the longest, in blocks of 1/48,000 s. `skipped_chunks` is still at 0x2001C700.

**Memory.** Patch region free: 552 bytes. DTCM free: 1,320 bytes. ITCM free: 5,392 bytes.

**On the unit (2026-12-08).** Takes of 3:19 to 3:21 in COMB, over Bluetooth with no pictures read. Each was measured for about 182 s, from about
19 s after its start. Step 75 has B307's takes, which were the same except for the muted one:

| Recorded (take) | Analysis skipped, B307 | Analysis skipped, B308 | Dropouts, B307 | Dropouts, B308 | DSP task's share of the time, B307 | The same, B308 |
|---|---|---|---|---|---|---|
| Tracks 3 and 4 (`261208_0194`) | 0.4% | 0 | 0 | 0 | 46 to 49% | 53 to 56% |
| Tracks 1 to 6 (`261208_0195`) | 1.8% | 0 | 3 | 0 | 53 to 56% | 59 to 61% |
| Tracks 1 to 6 plus MIX (`261208_0196`) | 2.3% | 0.12% | 5 | 0 | 55 to 59% | 63 to 65%, then 75% |
| Tracks 1 to 6 plus MIX, headphones muted (`261208_0197`) | not measured | 0 | not measured | 0 | not measured | 43 to 49% |

- No input was lost in any of them, and the recorder's error number stayed 0. `tools/check_take.py` found no faults in the WAV
  files, and both MIX files are the tracks added up.
- **Hold-ups** of at least 20, 30 and 45 ms between two looks at the input ring, in those 182 s: 44, 2 and 0 with 2 tracks, 127, 20 and 0 with 6, 248, 33
  and 0 with MIX, and 117, 39 and 0 with MIX and the headphones muted. So none reached 45 ms, and B307's rings covered
  43 ms. B307's dropouts probably came from several hold-ups close together.
- **Longer ones at the start.** Before the first take was measured there had been two gaps of 80 ms or more, the longest 225 ms, with two dropouts and 0.28 s of
  input lost. They came with opening the bat screen or starting the first take; which one was not looked at. The later takes added none.
- **The DSP task does more work than on B307:** about 6 to 8 points more of the time while playing. Reading the input ring from SDRAM and packing the output to 16 bits
  are the likely causes. In the MIX take the share rose from 64% to 75% between 1:50 and 2:20 and stayed there. The cause is not known.
- The audio hook's part is 5.3 to 7.1% of the processor. CPU tests on earlier builds read 7%.

Not checked: the headphones in each mode and BAT PLAYBACK by ear, and a long take.

**The crash screen appeared on B308 (2026-12-09). The cause is not known.** The X8 had been on for about 2 hours with a bat screen (COMB)
open, with a few takes. The last take was 39:31 long. Afterwards a phone could connect over Bluetooth but got no answers. The rows:

```
p 80de0a40 80de0a41 21000000 81d781d8
r 00000001 81918a6c 0000000d 00000031
f 00000000 00000000 00000000 00000000
b 01340001 00000000 00000000 00000000
s 0002c4bb 00030e75 00000000 00000000
```

What the rows show:

- **It was not a fault.** The `b` row ends in 1, so `crash::watch` drew the screen: the DSP task had not written `LOAD_SECOND` for 8 s.
  The `f` row is 0.
- **The task that was running was the stock Bluetooth task** (`FUN_80de07f8`, priority 3, stack 0x81D776F4 to 0x81D782F4). `watch` shows
  the task that the audio interrupt stopped, which is not always the DSP task. The Bluetooth task was at 0x80DE0A40, in the loop
  (0x80DE0A2C to 0x80DE0A5A) that waits up to 250 µs for the UART ring to hold 4 bytes. The ring held 1 byte (r0).
- **The rows say nothing about the DSP task.**

**Everything was frozen:** the buttons did nothing and the power switch did not turn the X8 off. The phone page had been in use over
Bluetooth shortly before; what was last done on it is not known. So a task with a priority above task 1 (15), or an interrupt that
came again and again, kept the processor. The Bluetooth task (priority 3) is the task the rows show, and it would be the task shown in
both cases: with an interrupt it is only the task that was running when the interrupts began. B306's freeze (Step 74) also came while the phone page was in use, and may be the
same fault.

Why the Bluetooth task did not sleep is not known. What was checked in the stock code:

- Its read loop sleeps only when the UART ring is empty: it then asks for 4 bytes and waits for them. With 1 to 3 bytes in the ring it
  reads them, and then waits without sleeping, up to 250 µs for each byte read, for the ring to hold 4 bytes.
- So it keeps the processor only while bytes keep arriving, about 4,000 a second or more, or while a fault makes the read return at
  once. Neither was found. The ring had been given 13 bytes since it was last restarted (r2), and 12 had been read.
- The phone page is an unlikely source of that many bytes: `x8_bt.js` sends one write at a time and waits for each.
- The patch sends its packets from task 1 through the stock sender, which sleeps while it waits. The patch reads nothing from the UART.
- Two tasks each asleep waiting for the other would leave the buttons working, so that kind of deadlock is ruled out. Not ruled out:
  the Bluetooth task trying again and again for something that only a lower task can finish.

**One idea, tested below and not confirmed: a send that waits for the adapter for ever.** The stock set-up of the Bluetooth UART (the
configuration at `driver + 0x28`, 0x81917C5C) has hardware flow control on in both directions: `enableRxRTS` and `enableTxCTS` are 1, at
115,200 baud. With CTS on, the UART stops sending in the middle of a packet for as long as the adapter says it is full. The stock UART
write (`FUN_80e0163c`) then waits for the end of the packet without a time limit, and the task that called it holds the sender's lock.
The patch sends from task 1, so task 1 would wait: no buttons and no power switch. The adapter fills when the phone stops taking data:
the page in the background, the phone out of range, or a poor connection. The stock sender reads a "ready" pin once before each
packet, which is enough for the stock packets of 18 bytes. A picture of the screen is up to `MOST_PACKETS` larger packets sent one after
another by task 1.

- This fits the buttons, the power switch, the phone that connects and gets no answers, and B306's freeze during picture reads.
- It does not explain why the DSP task stopped drawing. The Bluetooth task in the rows would then be only the task that was reading
  the phone's new requests when `watch` looked.
- A test on B308: read pictures on the phone page (`X8 screen`), then put the page in the background or take the phone out of range,
  and see whether the X8's buttons stop working.

**Tests from a PC on B308 (2026-12-09): a full adapter did not freeze the X8.** Chrome on the PC connected with the phone page, and a
script in the page stopped the page's grants of credits, so the adapter could pass nothing on.

| Test | Result |
|---|---|
| No credits, with only the stock status packets arriving (about 13 a second) | The packets stopped after 130 more. The page ended the connection. After a new connection the X8 answered. |
| No credits, with 90 requests for a picture of the screen (8 packets each) in 20 s | The same: the X8 answered after a new connection. |
| A loop of connections, each with picture requests and then a sudden end, some without credits | 10 rounds in 16 min, no freeze. In 6 of them the adapter gave no credits just after the earlier connection ended, so this test says little. |

So the send that waits for the adapter does not explain the freeze by itself.

**The stock firmware has the same kind of freeze with an AK-BT1 fitted.** On tascamforums.com (threads 10486 and 10893, 2024 and 2025)
owners report an X8 on V2.00 or V2.01 that stops during a take with the screen and the buttons dead, until the batteries are taken
out. One of them had no more freezes after taking the AK-BT1 out, and another had them with the adapter fitted but Bluetooth off. One
reported 18 hours without a freeze on the firmware of August 2025. TASCAM's notes for V2.00 list a fixed hang "while connected via
Bluetooth", and for V2.02 "operation stability has been improved in other ways".

**V2.03's Bluetooth code is V2.01's.** Compared byte for byte, the Bluetooth task (`FUN_80de07f8`), the AT parser, the sender and the
UART driver differ only in the offsets of their calls. The task has priority 3 and 3 KB of stack in both. So whatever TASCAM changed in
V2.02 was somewhere else, and a fault in this code would still be there. The task table (priorities and stack sizes) is the same too,
and the code in ITCM, which includes the kernel, has the same length and differs in 672 bytes, as moved addresses would.

**A fault in the stock packet reader, found while reading (not the cause of this freeze).** `FUN_80d90d58` adds a payload packet's
length to its place in the frame in 16 bits, so a payload packet (class 0xF0) with a length near 0xFFFF moves the place back and the
Bluetooth task never leaves the loop. The rows of this freeze show the task outside that function. With the Remote code on, the patch
drops such a packet from a phone that has not given the code. B313 fixes the reader itself (Step 81).

**An interrupt that comes again and again would look the same.** The adapter has a status pin on GPIO1_IO24 with an interrupt
(`FUN_80de074a`, interrupt 81), and the UART has its own (interrupt 23). If one of them came without end, no task would run, and
the rows would show whichever task was running when it began. B308's rows cannot tell this from a task that never sleeps. B309's
rows can (Step 77). A way for the UART's interrupt to do this was found afterwards, and B310 has a fix for it (Step 78).

Still to consider: give the Bluetooth task a priority below task 1's. A Bluetooth task that never sleeps would then stop Bluetooth and
the bat screen, and the buttons and the take would go on. It would not help against an interrupt.

## Step 75 test file: a crash screen (installed 2026-12-07, no crash so far)

`work/patch82/#PortaX8_0307.203` (B307, SHA-256 `7e933a96…04be5a41e`). This file is B306 (Step 74) plus the change below. All the
checks in `tools/x8patch.py` pass, and two builds give the same file, the second one from an empty target folder. It is for finding
the cause of B306's freeze (Step 74), so the Bluetooth code is the same as B306's.

- **A crash screen** (`patch/crash.rs`): red rows of hex at the top of the screen in place of a frozen picture. It appears after a processor
  fault, a stock assertion or a Rust panic in the patch. It also appears, without stopping anything, when a bat screen is open and the
  DSP task has not run for 8 s. The comment on `show` in `crash.rs` says what each row is.
- **The fault vectors are written while the X8 runs**, from the audio interrupt, and not in the update file. The packer refuses changes to
  the vector table, because start-up and update mode use it. So a crash before the audio starts still shows nothing.

**What the stock firmware does when it fails.** Its fault handlers (vectors 3 to 6, from 0x80E1744B) are each `b .`. An assertion
(`FUN_80d9055c(expression, file, line)`) is `bkpt 0xab`, which without a debugger becomes a hard fault. Both stop everything, with the
lights and the display left as they were.

**Checked in an emulator (Unicorn), not on the unit:** the vectors are written, and the rows are right for a made-up assertion.

**Memory.** Patch region free: 0 bytes. DTCM free: 1,320 bytes. ITCM free: 6,552 bytes. After B307
the SDRAM copy of the audio hook was cut to what it needs, which leaves 2,432 bytes free in the next build. That copy runs with a bat
screen open only after the ITCM check has failed, and the headphones are then silent.

**On the unit (2026-12-07).** The fault vectors are written (read back over Bluetooth). A take of about 22 min (`261207_0189`) in COMB with
`Playing`, started as in Step 74, did not crash:

| Minutes | Load |
|---|---|
| 0 to 5:40 | Pictures back to back, each request after the last answer |
| 5:40 to 10:30 | The same steps as when B306 froze: `X8 screen` opened for 27 s, then closed for 8 s, 8 times |
| 10:30 to about 22 | The waterfall stream on, and two overlapping picture requests at a time: 1,410 requests, 10,580 picture packets |

Afterwards the DSP task had used 21,212 of its 32,768 bytes of stack and task 1 had used 1,256 of 6,144. `BACKLOG_DROPPED` stayed 0, but
it does not count skipped analysis, so how many grey columns this take had is not known. The app's `skipped_chunks` counts them.

**6 tracks plus MIX (2026-12-07).** Take `261207_0190`, 20:12 long, in COMB with `Playing`, did not crash either. For the first 12 min
it alternated 30 s without pictures and 30 s with pictures back to back. After that it had two overlapping picture requests at a time.
In all there were 1,758 requests and 13,544 picture packets. The recorder's buffer held at most 400,896 of 1,585,152 frames, and its error number
stayed 0. `tools/check_take.py` found no faults in the WAV files.

**The pictures are not the main cause of the grey columns.** The rates in that take are about the same without them. The cause
is the number of tracks recorded (see the three takes below).

| Load | Analysis skipped (share of the time) | Input lost | Headphone dropouts |
|---|---|---|---|
| No pictures | 2.4% (62 s measured) | 0.14 s in 375 s | 9 in 375 s |
| Pictures back to back | 2.9% (94 s measured) | 0.12 s in 374 s | 8 in 374 s |
| Two overlapping requests | 2.8% (419 s measured) | 0.13 s in 419 s | 11 in 419 s |

- The skipped share is `skipped_chunks` times 256 frames, so it is an upper limit. It was read only from 10:05 on, which is why its
  periods are shorter. The address in B307 is 0x2001C700 (`APP` plus 0x9D00).
- The input ring was full (8,192 frames waiting) at some time before 10:05, which is the most `IN_WAITING_MOST` can show.
- The lost input and the dropouts are in the bat app: its waterfall, its call detection and the headphones.
- Not measured: the same take with the headphones muted or with Bluetooth off.

**More tracks, more grey columns (2026-12-08).** Three takes of 3:18 each in COMB with `Playing`, over Bluetooth but with no pictures read.
Each was measured for 181 s, from about 19 s after its start:

| Recorded (take) | Analysis skipped (share of the time) | Input lost | Headphone dropouts | DSP task's share of the time |
|---|---|---|---|---|
| Tracks 3 and 4 (`261208_0191`) | 0.4% | 0 | 0 | 46 to 49% |
| Tracks 1 to 6 (`261208_0192`) | 1.8% | 0.04 s | 3 | 53 to 56% |
| Tracks 1 to 6 plus MIX (`261208_0193`) | 2.3% | 0.07 s | 5 | 55 to 59% |

The recorder's error number stayed 0 in all three. The DSP task has time to spare on average, so the probable cause is short periods in
which the recording tasks, which run first, hold it up for longer than the rings cover (about 43 ms). Each row is one take, so the
difference between 6 tracks with and without MIX may be chance.

So the freeze is rare, and how to cause it is not known. B307 stays on the unit to catch it.

## Step 74 test file: the phone's headphone choice is for one take (installed 2026-12-07; froze once during a take)

`work/patch81/#PortaX8_0306.203` (B306, SHA-256 `e247ddd5…429f1d7b`). This file is B305 (Step 73) plus the change below. All the
checks in `tools/x8patch.py` pass, and two builds give the same file, the second one from an empty target folder.

- **Start recording with `Muted` or `Playing` on the phone page** applies to that take only. B273 to B305 changed the X8's
  `Mute while recording` switch instead, and the switch stayed that way after the take.
- The choice ends when the take ends or does not start, and when the switch is changed during the take. Start recording with
  `X8's setting` during a take goes back to the switch.

**Memory.** Patch region free: 1,976 bytes. DTCM free: 1,320 bytes. ITCM free: 6,624 bytes.

**What to check.** With `Mute while recording` on, start a take from the phone page with `Playing`: is there sound during the take,
is the switch still on after it, and is the next take, started with REC, silent?

**On the unit (2026-12-07).** During a take started with `Playing`, the `Mute while recording` switch stayed on. The sound and the next take
were not checked.

**The X8 froze once, and the cause is not known.** BAT DETECTOR in COMB was playing while tracks 3 and 4 were recorded, and the phone page
was reading pictures of the screen back to back. At 1:46 the counter, the waterfall, touch and Bluetooth all stopped, with the lights left
on. Taking the batteries out was the way back. Don't use `X8 screen` during takes to be kept until this is found. Measured afterwards:

The file of that take (`261207_0187`) had its first 90.8 s and was readable. The X8 stayed on for several minutes after the freeze, and the
file's length did not change again, so the recorder's tasks had probably stopped too. That fits a fault or an assertion, and not an
endless loop in task 1 or the DSP task, which the recorder's tasks would interrupt.

| Suspect | Result |
|---|---|
| Task 1's stack | At most 2,084 of 6,144 bytes used after pictures during a take, so it did not overflow in these runs. |
| Packets refused by the Bluetooth sender (driver + 0x632 and + 0x860) | 0 each time they were read, while stopped. |
| Packets lost | None in 12 s of requests for 8 packets, with the microphones live. A picture is slow then because the noise on the waterfall packs badly: 31.6 s during a take, 4.7 s with an empty waterfall. |
| The 64 messages and 8 large messages waiting for Qt (counts at 0x81E93924 and 0x81E93DA8) | At most 2 and 2 in a 45 s take. `FUN_80d968a4`, the stock reply to the phone, asserts if none is free for about 400 ms, and only Qt (priority 17, below the DSP task at 16) frees them. Not ruled out: the counts were read about every 0.7 s, and that take did not freeze. |

## Step 73 test file: the screen and touches over Bluetooth (installed 2026-12-07)

`work/patch80/#PortaX8_0305.203` (B305, SHA-256 `3e4dd974…a94b24aa6d71`). This file is B304 (Step 72) plus the changes below. All
the checks in `tools/x8patch.py` pass, and two builds give the same file, the second one from an empty target folder.

- **A picture of the screen over Bluetooth** (message 0x424C), from any screen, with runs of equal pixels packed. B304 could already
  read the screen's memory, in about 2.5 min for a picture.
- **Touches over Bluetooth** (message 0x424B), on any screen. The patch passes them on in the input scan (task 9), straight after the
  touch poll, so they take the same path as a finger's.

Both need `Remote code` on and the link unlocked with the code. The messages are in [BLUETOOTH.md](BLUETOOTH.md).

**On the unit (2026-12-07, from the phone page in Chrome on Linux).**

- A picture took 7.2 s on BAT DETECTOR, 4.0 s on MANUAL and about 9 s during a take of 6 tracks plus MIX, with 8 packets for each request.
- The pictures were right on BAT DETECTOR, on MANUAL's HOME and MIXER pages and with MASTER's panel open. A moving waterfall has
  steps in it, because the parts of a picture are read at different moments.
- Taps landed in the right place on BAT DETECTOR (FD) and on MANUAL (MIXER, MASTER, REC READY).
- The waterfall had grey columns (time not analysed) during the take with pictures. Step 75 measured them: they are
  about as common without pictures, and more common with more tracks.
- Not checked: touches by hand, drags and long presses, the launcher, and the sound. The files of the take with pictures (`261207_0186`)
  have no faults (see [Lost audio in takes with many tracks](#lost-audio-in-takes-with-many-tracks-2026-12-07)).

**New hook.** `touch_poll_hook` replaces the call at 0x80DAD1C0 to the touch poll `FUN_80df4e84`, its only caller. The scan calls
the poll every second pass, about every 8 ms.

**Memory.** Patch region free: 2,064 bytes. DTCM free: 1,320 bytes. ITCM free: 6,584 bytes.

**What to check.**

1. **Touch by hand**: do taps, drags and long presses on the bat screens and the stock screens work as before?
2. **Picture**: is it right on a bat screen, in MANUAL, on the launcher and with a pop-up open? How long does it take?
3. **Touch from the phone**: does a tap land where the picture was tapped, on the same screens?
4. **Sound and takes**: does the sound stay clean while a picture is sent? Does a take made meanwhile have every frame?

## Step 72 test file: whole CPU test logs, and Older COMB (installed 2026-12-07)

`work/patch79/#PortaX8_0304.203` (B304, SHA-256 `46cfdbbb…2986d945`). This file is B303 (Step 71) plus the changes below, and
replaces it. All the checks in `tools/x8patch.py` pass, and two builds give the same file, the second one from an empty target folder.

- **The latest CPU test log is always whole.** The logs wait in a 16 KB buffer until a take ends. In B303 a log that did not fit
  after the ones waiting was cut short, or empty. Now it replaces them when less than 11 KB is free. The longest log is shorter
  than that.
- **A test is reported to the phone as ended only once its log can be read.**
- **The packet for a memory read is in DTCM**, and not on task 1's stack.
- **`Tune COMB with the wheel` is called `Older COMB (3 frequencies)`.**

**Memory.** Patch region free: 3,400 bytes. DTCM free: 1,320 bytes. ITCM free: 6,592 bytes.

**What to check.** Everything in Step 71's list.

**On the unit (2026-12-07, over Bluetooth from the phone page in Chrome on Linux).**

- **Settings.** 21 settings were each changed, read back and put back, and no other setting changed with them. `Faster return`
  and `High gain up to -1 dBFS` stayed off, as the X8 did not offer them. `Phone remote`, `Run from batteries on weak USB`
  and the report-only `Remote code` were not changed.
- **New COMB.** It opened from the page, and the X8 went on answering status requests in about 0.1 s. How it sounds was not checked.
- **CPU test.** The page started it, followed it and read its log (7,278 characters). The figures for the recording pass match the
  X8's CPU TEST screen, which was read as a picture over the link.
- **BAT DETECTOR closed once** between the settings check and the CPU test: the X8 was on its home screen after a script had
  sent empty packets, which the page does not do. The same empty packets did not
  close it when they were sent again later, so a HOME press is more likely.

**CPU test (B304, 192 kHz, inputs 3 and 4, synthetic calls on, MIX file off, Bluetooth connected, one run).**

| Condition | `dsp` across the modes the X8 offers | PITCH stereo `dsp` | `skip%` (PITCH stereo) |
|---|---|---|---|
| Standby, Auto volume off | 33 to 45, without the HET stereo row | 59 | 0 (0) |
| Standby, Auto volume on | 36 to 51 | 64 | 0 (0) |
| Recording, Auto volume off | 41 to 58 | 73 | 0 to 5 (21) |
| Recording, Auto volume on | 46 to 64 | 76 | 2 to 8 (26) |
| Recording, Auto volume on, chime decoders running | FD 69, COMB stereo 78 | not in the test | 11 to 12 |

- Four rows lost input while recording, with `ring` at its limit of 8,192: COMB stereo (24 frames, and 1 `dry`), FD with Auto
  volume on (236), PITCH stereo with Auto volume on (1,408), and COMB stereo with the chime decoders (1,060). These are frames the
  bat app missed, for listening and detection. The test does not show whether the take's files lost anything.
- On B294 only PITCH stereo lost input, and `dsp` was a few points lower in most modes. COMB has changed since then, and B294's
  tests had no Bluetooth. A run started on the X8 with Bluetooth disconnected would show what the link costs.
- The first row, HET stereo with the recorder stopped, has `dsp` 4 and `draw` 3, while its stages add up to 37. The cause is not
  known, so that row's `dsp` should not be used.

## Step 71 test file: settings and the CPU test over Bluetooth, and the new COMB (built 2026-12-07, never installed: superseded by B304)

`work/patch78/#PortaX8_0303.203` (B303, SHA-256 `043ec242…09f97f8d`). This file is B302 (Step 70) plus the changes below. All
the checks in `tools/x8patch.py` pass, and two builds give the same file.

- **The new COMB**, which hears all frequencies from Lowest bat call up without tuning. It first ran on a unit with B304. The
  older COMB is under `Tune COMB with the wheel`, which the next build calls `Older COMB (3 frequencies)`. See
  [COMB without dead spots](#comb-without-dead-spots-2026-12-07).
- **Backlight off when dimmed is saved at power-off.** It uses bit 3 of byte 14 of the saved settings, which earlier builds
  wrote as 0, so the version of the saved settings stays 2. `Debug info` and `Freeze the screen` still reset.
- **Bat settings over Bluetooth**: every setting can be read and changed, except the remote code and its switch, which can
  be changed only on the X8.
- **The CPU test over Bluetooth**: a phone can start it, stop it, follow its progress and read its log.
- **Reading memory over Bluetooth**: the CPU test's log for any connected phone, and the rest of the RAM only with the
  remote code on and the link unlocked. Nothing can be written.

The messages (0x4247 to 0x424A) are in [BLUETOOTH.md](BLUETOOTH.md).

**Memory.** Patch region free: 3,416 bytes. DTCM free: 1,532 bytes. ITCM free: 6,592 bytes. Drawing the screen's triangles a
row at a time (commit `1843bd0`), in place of embedded-graphics' triangle code, made 7,944 bytes of room in the patch region.

**What to check.**

1. **COMB**: the checks in the COMB section. First of all, does it open and play, with the screen still responding?
2. **Backlight**: turn on `Backlight off when dimmed`, power off and on. Is it still on?
3. **Settings from the phone page**: does each change on the X8, and does the page follow a change made on the X8 within 2 s?
4. **CPU test from the phone page**: does it start, show progress and end with its results? Is the text the same as in
   `CPU_TEST.TXT`? For the link's own cost, compare with a test started on the X8 with Bluetooth disconnected.
5. **Takes with many tracks**: see [Lost audio in takes with many tracks](#lost-audio-in-takes-with-many-tracks-2026-12-07).

## Step 70 test file: phone commands while the mix is muted (installed 2026-12-07)

`work/patch77/#PortaX8_0302.203` (B302, SHA-256 `32a32aed…29b1fe7b`). This file is B301 (Step 69) plus one fix. All the
checks in `tools/x8patch.py` pass, and two builds give the same file.

**On the unit (2026-12-07, from the phone page in Chrome on Linux).** Both checks below pass, with REC PAUSE on and the mix
muted (the page's waterfall stood still between commands). COMB, FD, TE, 1:1 and HET each showed on the page 0.8 s
after the press, COMB after 40 s stopped and HET after 70 s. `Set X8 clock`, after 75 s stopped, gave `X8 clock set.` in
0.8 s, and the X8's clock matched the PC's then and 20 s later.

- **The fault.** With `Listen to` on MANUAL's mix and REC PAUSE on, the mix is muted while the recorder is stopped, and the
  app stops processing its input. Over Bluetooth, a listening mode or set-clock command then had no result until
  processing started again. The app's sample count also jumped by the length of the silence at that point, so the
  phone's time was wrong by as much: on the unit, a set-clock command left the X8's clock 4 min 16 s ahead. B298 to
  B301 have the fault. Commands heard as chimes do not, since a muted mix has no chimes to hear.
- **The fix.** `BatApp::phone_message` counts the silent frames first, then carries the command out, without waiting
  for input.

**Memory.** Patch region free: 832 bytes. DTCM free: 1,924 bytes. ITCM free: 6,592 bytes.

**What to check.** REC PAUSE on, `Listen to` on the mix, BAT DETECTOR open and stopped for a minute:

1. **Listening mode** from the phone page, each mode in turn: each changes within a second or two.
2. **Set X8 clock**, after another minute: does the page show `X8 clock set.`, and is the X8's clock right?

## Step 69 test file: lowest tuning, and PLAY from the phone (installed 2026-12-07)

`work/patch76/#PortaX8_0301.203` (B301, SHA-256 `05a19f64…af8b4efa`). This file is B300 (Step 68) plus the changes
below; the checks of Steps 50 to 68 still apply. All the checks in `tools/x8patch.py` pass, and two builds give the
same file.

**On the unit (2026-12-07, from the phone page in Chrome on Linux).** These work: opening BAT DETECTOR from the LAUNCHER
and from MANUAL, opening MANUAL from BAT DETECTOR, PLAY from BAT DETECTOR (MANUAL opens and its file plays; PLAY again
pauses it), and starting and stopping a take. Listening mode and set-clock commands fail while the mix is muted, which
B302 fixes (Step 70). Not checked: the lowest tunings, and checks 5 and 6 below.

- **Lowest tuning.** HET, and COMB's lowest tuning, go down to `Lowest bat call` (14, 16, 18, 20 or 25 kHz) in place of
  a fixed 15 kHz. Raising `Lowest bat call` moves a lower tuning up to it.
- **PLAY over Bluetooth** plays MANUAL's current file. It no longer switches between BAT DETECTOR and MANUAL, which
  the X8's own PLAY button still does.
- **BAT DETECTOR and MANUAL over Bluetooth** are a message of their own (0x4246), and the status says when BAT PLAYBACK
  is open ([BLUETOOTH.md](BLUETOOTH.md#0x4246-set-bat-detector-or-manual-from-b301)).
- **No new hook.** `bluetooth_gate_hook` notes a press of PLAY from the phone, for task 1's key hook.

**Memory.** Patch region free: 976 bytes. DTCM free: 1,924 bytes. ITCM free: 6,592 bytes.

**What to check.**

1. **Lowest tuning.** `Lowest bat call` at 16 kHz: turn the wheel down in HET and in COMB. Both stop at 16 kHz. Set
   25 kHz: both tunings move up to 25 kHz.
2. **BAT DETECTOR from the phone.** From the LAUNCHER, from PODCAST and from MANUAL: press `BAT DETECTOR` on the
   phone page. Does it open, and does it play sound? If the phantom power question comes up, does BAT DETECTOR open
   after the answer?
3. **MANUAL from the phone,** with BAT DETECTOR open, with BAT PLAYBACK open, and from the LAUNCHER. During a take in
   BAT DETECTOR, press `MANUAL` and then `BAT DETECTOR`: the take should go on.
4. **PLAY from the phone** in BAT DETECTOR, stopped: the screen changes to MANUAL and its current file plays. PLAY on
   the X8 then pauses it. During a take, PLAY from the phone does nothing.
5. **While the file plays,** press `BAT DETECTOR` on the phone page. The file stops, and BAT DETECTOR plays the mics.
6. **PLAY on the X8** in BAT DETECTOR still switches between the two screens.

## Step 68 test file: low gain on the meters (built 2026-12-05, not yet installed)

`work/patch75/#PortaX8_0300.203` (B300, SHA-256 `78f0c3eb…fad5021c`). This file is B299 (Step 67) plus one change;
the checks of Steps 50 to 67 still apply. All the checks in `tools/x8patch.py` pass, and two builds give the same
file. **Not tested on the unit.**

- **What it adds.** `low gain` beside a meter while its input is on its low-gain path, and the meter's red starting
  where that input moves there (-1 dBFS with `High gain up to -1 dBFS`). How it works:
  [Low gain on the meters](#low-gain-on-the-meters-2026-12-05).
- **No new hook.** The DSP task reads the stock merge state.

**Memory.** Patch region free: 320 bytes (992 fewer than B299). DTCM free: 1,924 bytes (16 fewer). ITCM free:
6,592 bytes. Header version 29.

**What to check.** Same set-up as Step 67: EXT MIC on input 3, LEVEL 20, 192 kHz, Listen to set to input 3 and 4.

1. **Quiet.** No `low gain`. Red only in the last two segments, which light from about -2.1 and -0.6 dBFS.
2. **One clap.** `low gain` comes up beside input 3 as the clap reaches the red. It goes 0.5 s after the noise
   above 70 kHz falls back in the waterfall, which takes 0.4 to 1.3 s on stock. Input 4's row stays clear if its mic
   is far away.
3. **Faster return on.** The same clap: `low gain` for about 0.6 s. Is it ever missed while recording?
4. **High gain up to -1 dBFS on.** A tone between -3 and -1 dBFS: yellow to the end, no red, no `low gain`. Louder:
   the last segment red, and `low gain`.
5. **The mix.** Listen to MANUAL's mix: one `low gain` between the L and R rows on a clap, and red from -3 dBFS
   whatever the switch.
6. **No mark.** BAT PLAYBACK, EXT IN, and the included mics on inputs 1 and 2 never show `low gain`.
7. **Recording.** Start a take and clap: does `low gain` still show (the screen redraws 5 times a second then)?

## Step 67 test file: two switches for the high-gain and low-gain paths (built 2026-12-05, not yet installed)

`work/patch74/#PortaX8_0299.203` (B299, SHA-256 `aed8e2fb…0091eddb`). This file is B298 (Step 66) plus one change; the checks of
Steps 50 to 66 still apply. All the checks in `tools/x8patch.py` pass, and two builds give the same file.
**Not tested on the unit.**

- **What it adds.** Two switches at the bottom of SETTINGS, Record tab, both off by default and kept over power-off:
  `Faster return to high gain` (inputs 3 to 6 return from the low-gain path 4 times sooner at 192 kHz) and
  `High gain up to -1 dBFS` (they move to the low-gain path at −1 dBFS instead of −3 dBFS, with less room before a
  sudden loud sound clips). Both act only while BAT DETECTOR is open. How they work:
  [Switching between the gain paths](#switching-between-the-gain-paths-2026-12-05).
- **Hook.** One new stock hook site, a pointer word: the literal at 0x80DCF844 that the veneer to ITCM `FUN_000173c8`
  jumps through now points at `merge_gain_hook`.
- **GUANO.** With either switch on as a take starts, the take's track files of inputs 3 to 6 get
  `X8Bat|Dual ADC Low Gain Above`, `X8Bat|Dual ADC High Gain Below` and `X8Bat|Dual ADC Release` ([GUANO.md](GUANO.md)).
  A switch is reported only if the patch wrote its values into all of inputs 3 to 6.
- **Saved settings.** Version 2 of the 16 bytes: the switches are bits 6 and 7 of byte 14. Bytes saved by B283 to B298
  (version 1) still load, with both switches off. Going back to B298 or earlier loses the saved bat app settings once.
- **Room.** The CPU test's state and the detector history's column times moved to uncached SDRAM to make room. The
  CPU test should run and show the same figures as on B298, and a marked call's snapshot should look as before.

**Memory.** Patch region free: 1,312 bytes (1,024 more than B298). DTCM free: 1,940 bytes (8 fewer). Header version 29.

**What to check.**

1. **Starts.** Does B299 install and start, and does BAT DETECTOR open and play as B298 did? Does the CPU test still
   run to the end and write its log? Does a marked bat call still give a snapshot in the right place?
2. **Both switches off.** Record a take as before. The take should be the same as on B298: switch-back times as in
   `261202_0171_3-4.wav` and no `Dual ADC` fields in GUANO.
3. **Faster return.** EXT MIC on input 3, LEVEL 20, 192 kHz, a quiet room or a bat detector's ultrasonic hiss.
   Record about 30 s with `Faster return to high gain` off, then on. In each, tap the mic or clap close to it once,
   then three times about 0.3 s apart, then once about 1 s apart. In a spectrogram (Oversample) the noise above
   70 kHz rises after each tap: it should fall back about 4 times sooner with the switch on (about 0.1 to 0.3 s
   instead of 0.4 to 1.3 s). Look for clipped peaks on the second and third taps of each group in both takes; any
   that clip only with the switch on are the cost described above.
4. **Low hum.** With the switch on, play a loud 20 to 50 Hz tone (a phone speaker held near the mic will do) at a
   level that just reaches the low-gain path. The noise above 70 kHz should stay steady, not flicker on and off with
   each cycle.
5. **High gain up to -1 dBFS.** Same set-up. Play a steady tone that peaks between −3 and −1 dBFS on input 3: off,
   the noise above 70 kHz rises; on, it should not. Then claps at about −5 dBFS that rise fast: compare the peaks of
   the two takes for clipping.
6. **Leaving BAT DETECTOR.** With both switches on, hold HOME and record a take in MANUAL from its own tile with the
   same tapping: it should behave as stock (the slow return).
8. **Right after power-on.** With `High gain up to -1 dBFS` on, power off and on, open BAT DETECTOR without touching
   any LEVEL, and record a take: does GUANO have `Low Gain Above: -1 dBFS`? If not, the stock code had not set the
   levels yet and the switch did nothing until the first LEVEL change.
7. **GUANO.** With either switch on, a take's `_3-4.wav` file should list the three `X8Bat|Dual ADC` fields, with
   `Release: 66.7 dB/s` when the faster return is on and `Low Gain Above: -1 dBFS` when the other switch is on.

## Step 66 test file: the phone remote's commands over Bluetooth (built 2026-12-03, not yet installed)

`work/patch73/#PortaX8_0298.203` (B298, SHA-256 `3d795d2a…ea40546a`). This file is B297 (Step 65) plus one
change; the checks of Steps 50 to 65 still apply. All the checks in `tools/x8patch.py` pass, and two builds give
the same file. Not run on the unit,
and not run with an AK-BT1 adapter: the owner does not have one yet.

- **What it adds.** A phone connected through the AK-BT1 can send the phone remote's commands (start, stop, set
  clock, listening mode, with the phone's time and location) as Bluetooth packets, and gets each command's result
  back. [BLUETOOTH.md](BLUETOOTH.md) has the packet formats. The `Phone remote` switch is not used for these
  commands. BAT DETECTOR must be open.
- **The lock.** TASCAM's Android app, read on 2026-12-03, makes no pairing call, so any phone in range can
  probably control an X8 whose Bluetooth is on. With `Remote code` on, B298 drops every Bluetooth packet, TASCAM's
  own included, until the phone unlocks the connection with a check made from the code. `bluetooth_gate_hook`
  replaces the Bluetooth task's call to the packet reader (`bl` at 0x80DE1534), and `bluetooth_connect_hook`
  its call that reports a new connection (`bl` at 0x80DE0B2C). Before a bat screen has been opened the patch uses
  the code saved at the last power-off. With `Remote code` off nothing changes. TASCAM's app cannot control a
  locked X8.
- **How.** The stock remote settings handler `FUN_80d96f68` refuses a message number it does not know with
  `FUN_80d941d0` (`bl` at 0x80D9ACEA). `bluetooth_hook` replaces that call, answers message numbers 0x4240 to
  0x4242, and passes every other refusal on. The hook runs in task 1 and leaves the command in atomic words;
  `run_bluetooth` hands it to the app from the context that runs the app. Replies go out through the stock
  Bluetooth sender `FUN_80de1cd4`.
- **Detections and the waterfall.** When the phone asks, the X8 sends each marked detection (peak, range, level,
  kind and length) and the waterfall, joined in blocks of 4 columns by 4 rows: 53 rows each 40 ms, about 1.3 kB a
  second. The app's context queues them and task 1 sends them at its next message, so nothing waits on Bluetooth.
  Whether the adapter keeps up is not known.
- **Remote code.** The `Phone code` switch, and the code it makes, are named `Remote code` from this build, on the
  X8 and on the phone page. Steps before this one keep the old name.
- **Shared with sound.** `Remote::use_message` in the app now handles a command from a chime and from Bluetooth,
  so the notes, the notice and the results are the same for both.
- **Not known.** Whether an unused message number reaches the refusal call (read from the decompiled handler
  only), and whether the adapter asks for pairing.
- **The phone page.** The Bluetooth tab of the phone page is in the batchi-chime repository (`x8_bt.js`). It is
  not published yet.

**Memory.** Patch region free: 288 bytes (2,592 fewer than B297). DTCM free: 1,948 bytes (228 fewer). Three new stock hook sites, all calls.
Header version 28.

**What to check.** Without an adapter, only that nothing else changed:

1. **Starts.** Does B298 install and start, and does BAT DETECTOR open and play as B297 did?
2. **Phone remote by sound.** Do Start recording, Stop recording, Set X8 clock and a listening mode still work
   from the phone page, with the same notes and notices?
3. **Remote code.** With `Remote code` on, is a command by sound without the code still refused, and does one with
   the code still work?

With an AK-BT1, the checks at the end of [BLUETOOTH.md](BLUETOOTH.md).

## Step 65 test file: a tap on a locked bat screen shows the HOLD pop-up (built 2026-12-02, not yet installed)

`work/patch72/#PortaX8_0297.203` (B297, SHA-256 `99f8252e…425b78cf`). This file is B295 (Step 64) plus one change;
the checks of Steps 50 to 64 still apply. All the checks in `tools/x8patch.py` pass, and two builds give the same
file. Not run on the unit. B296 was this change without the phone remote rule below; it was never installed. The
patcher page has data for B295 and B297 (`site/patches`) but still offers B294.

- **Pop-up.** With HOLD on, each new touch on a bat screen shows the stock HOLD pop-up, as a button press does. One
  touch shows it once, however far the finger moves.
- **How.** With HOLD on, task 1 turns every ordinary button press into the pop-up before a screen sees it
  (`FUN_80dbd8f4(6, 1)`, path at 0x80D6CCE0). `touch_hook` posts a press of code 0x4C to task 1's mailbox, as
  `post_button` does, but without telling `hold_hook`, so task 1 sees HOLD on. No button gives 0x4C. Task 1's loop,
  `FUN_80d700a4`, `FUN_80d91138` and the app and recording screens' handlers do nothing with it, and the pop-up's
  handler drops it, so if HOLD is switched off in the few ms before task 1 reads the press, nothing happens.
- **The phone remote.** While the pop-up shows, its handler `FUN_80dbdf24` drops every button press but HOME, which
  closes it. That includes the REC a phone command posts. `FUN_80dbd8f4` starts timer 2 for 1,500 ms, which is
  probably how long the pop-up shows (not confirmed). So a tap shows no pop-up while a phone command is being
  carried out, or in the 1 s after the patch posts a press. If a pop-up is already up when a command arrives, the
  first press is lost and the remote presses again 2 s later (`PRESS_AGAIN_S`), inside its 5 s limit.
- **Known gap.** The marker the patch adds at the end of a pause is a posted MARK. If a pop-up is showing at that
  moment the marker is lost, as it already was after a button press with HOLD on.

**Memory.** Patch region free: 2,880 bytes (136 fewer than B295). No new stock hook site.

**What to check.** Open BAT DETECTOR, then slide HOLD on.

1. **Pop-up.** Tap the screen. Does the HOLD pop-up show, and does the tap do nothing else?
2. **Pop-up goes.** Does the pop-up close by itself, and does the bat screen come back whole? How long does it show?
3. **Several taps.** Tap five times quickly, then drag across the waterfall. Is there one pop-up at a time, and does
   the tuning stay put?
4. **Sound and takes.** Does the bat sound carry on while the pop-up shows? During a take, does the take carry on?
5. **Phone remote.** Tap, and while the pop-up shows press `Start recording` on the phone. Does the take start within
   5 s? Do the same with `Stop recording`.
6. **HOLD off.** Slide HOLD off. Do taps work, with no pop-up?
7. **Stock screens.** Close the bat screen with HOLD off, slide HOLD on, and tap MANUAL's screen. Is that the same
   as on B294?

## Step 64 test file: HOLD locks the touch screen on the bat screens (built 2026-12-02, not yet installed)

`work/patch70/#PortaX8_0295.203` (B295, SHA-256 `c601b848…9e372790`). This file is B294 (Step 63) plus one change.
Install it in place of B294; the checks of Steps 50 to 63 still apply. All the checks in `tools/x8patch.py` pass, and
two builds give the same file. Not run on the unit.

- **The fault.** With HOLD on, taps on a bat screen still worked: the mode buttons (HET, PS and the rest), the
  waterfall, list rows and SETTINGS. Buttons and the wheel were already locked. Neither the touch poll nor its call
  to Qt tests HOLD, so the stock lock is probably inside Qt (not checked), and `touch_hook` gives a bat screen's
  touches to the bat app without passing them to Qt.
- **The fix.** While a bat screen is up and HOLD is on, `touch_hook` drops every touch and drag. It asks the stock
  HOLD getter itself, not `hold_hook`, so the screen stays locked in the second after the phone remote presses a
  button. A lift still reaches the app, so a finger that was down when HOLD was switched on does not turn into a
  long press.
- **Unchanged.** The phone remote starts and stops takes with HOLD on (Step 56). A tap still lights a dimmed
  screen, because the touch poll restarts the BACKLIGHT timer before it reaches the hook. A tap shows no HOLD
  pop-up; a button press still does.

**Memory.** Patch region free: 3,016 bytes (16 fewer than B294). No new stock hook site.

**What to check.** Open BAT DETECTOR, then slide HOLD on.

1. **Locked.** Tap a mode button, drag on the waterfall and tap SETTINGS. Does nothing change?
2. **Phone remote.** With Phone remote on, press `Start recording` on the phone, and tap the screen straight after.
   Does the take start, and does the tap do nothing?
3. **Finger down.** Slide HOLD off, put a finger on the waterfall, slide HOLD on and lift. Is nothing stuck when
   HOLD goes off again?
4. **BAT PLAYBACK.** With HOLD on, tap a file in the list and the seek bar. Does nothing change?
5. **Unlocked.** Slide HOLD off. Do taps work again?

## Step 63 test file: PHONE TIME shows the location's accuracy (built and installed 2026-11-28)

`work/patch69/#PortaX8_0294.203` (B294, SHA-256 `edb63082…ca060a46`). This file is B293 (Step 62) plus one change.
Install it in place of B293; the checks of Steps 50 to 62 still apply. All the checks in `tools/x8patch.py` pass.
**On the unit (owner, 2026-11-28):** B294 is installed and works. The Phone tab's QR code with the phone code
(Step 61) scans on a phone and seems to work. `Backlight off when dimmed` (Tests tab) works, as it did on the build
tested before. The checks listed in Steps 61 to 63 were not reported one by one.

**CPU test on the unit (B294, 2026-11-28, 192 kHz, inputs 3 and 4, synthetic calls on, MIX file off; two full runs
and one stopped at 36 of 44 rows, which agree within 2 points).**

| Condition | `dsp` across the modes the X8 offers | PITCH stereo `dsp` | `skip%` (PITCH stereo) |
|---|---|---|---|
| Standby, Auto volume off | 29 to 41 | 56 to 57 | 0 (0) |
| Standby, Auto volume on | 32 to 45 | 62 to 63 | 0 (0) |
| Recording, Auto volume off | 36 to 54 | 69 to 70 | 0 to 3 (13 to 16) |
| Recording, Auto volume on | 41 to 59 | 74 to 75 | 0 to 4 (22 to 24) |
| Recording, Auto volume on, chime decoders running | FD 66 to 67, COMB stereo 62 | not in the test | 3 to 7 |

- `dry`, `lost` and `drop` were 0 in every row but one: PITCH stereo while recording with Auto volume on lost 1,524
  frames in one of the two full runs, with `ring` at its limit of 8,192.
- Recording adds about 10 points to `dsp` in every mode; `irq` is 43 against 32 in standby.
- The chime decoders add about 9 points while they run, which is for 6 s after a wake tone.
- No earlier build's file was compared, so this does not say whether B292 to B294 changed anything.

- **PHONE TIME.** When the latest chime's phone command gave the accuracy of its location, the location line ends
  with it: `Location: -36.12346, 146.00001, accuracy 10 m`, or `accuracy over 10 km`
  ([screens/phone-time-accuracy.png](screens/phone-time-accuracy.png), from the emulator, which heard a chime made
  by the phone page's encoder). So the accuracy can be checked without reading a take's metadata. The figure is the
  largest value of the accuracy's step, as in `Loc Accuracy`.

**Memory.** Patch region free: 3,032 bytes (192 fewer than B293). DTCM free: 2,176 bytes (unchanged).

**What to check.**

1. **Accuracy shown.** Open PHONE TIME. On the phone page, press `Use this device's location`, tick
   `Send accuracy to the X8` and press `Set X8 clock`. Does the location line end with `accuracy` and a distance at
   or above half the page's `Accuracy ±` figure?
2. **No accuracy.** Untick the box and send again. Does the line end after the longitude?

## Step 62 test file: a phone command can give its location's accuracy; the code notices name the QR code (built 2026-11-28, not yet installed)

`work/patch68/#PortaX8_0293.203` (B293, SHA-256 `f7c976cd…89ee6137`). This file is B292 (Step 61) plus three changes.
Install it in place of B292; the checks of Steps 50 to 61 still apply. All the checks in `tools/x8patch.py` pass.
Nothing in this step has run on a unit.

- **Location accuracy.** A phone command can say how accurate its chime's location is, in two more layouts of the
  deployment ID ([PHONE_REMOTE.md](PHONE_REMOTE.md), "Location accuracy"). A take then has `Loc Accuracy: 10` after
  `Loc Position` in its GUANO metadata: the accuracy in metres, as the largest value of one of 14 steps from 3 m to
  10 km. For an accuracy over 10 km the take has `X8Bat|Loc Accuracy Over: 10000` in its place. The phone page sends
  these layouts only with its `Send accuracy to the X8` box ticked, which is off by default. `BAT_LOCATIONS.CSV` is
  unchanged.
- **Code notices.** When a command is refused over the phone code, the notice on the main screen is
  `Phone page needs the X8's code.` or `Phone page has a different code.`, then `Scan the QR code on the Phone tab,`
  `or type this code, then send again:` and the code
  ([screens/remote-code-needed.png](screens/remote-code-needed.png), from the emulator).
- **Last command.** The Phone tab's `Last:` line names a command sent with a code. Before, it read
  `Unknown command` for every command that was not version 1.

The chime decoder is at Oversample commit `54291d79`.

**Memory.** Patch region free: 3,224 bytes (24 fewer than B292). DTCM free: 2,176 bytes (32 fewer). ITCM code:
84,704 bytes (56 more). No new stock hook site (header version 26, as in B290).

**What to check.**

1. **Accuracy in a take.** On the phone page, press `Use this device's location`, tick `Send accuracy to the X8`,
   and send Start recording and then Stop recording. Does the take's GUANO metadata have `Loc Accuracy` after
   `Loc Position`, with a value at or above half the page's `Accuracy ±` figure?
2. **Without the box.** Untick `Send accuracy to the X8` and record again. Does the take have `Loc Position` and no
   `Loc Accuracy`?
3. **Code notice.** With `Phone code` on, send a command from a phone page with no code. Does the notice name the
   QR code and show the code?
4. **Older builds.** A build before B293 that hears a command with an accuracy should play one low note and show
   `Unknown phone command.`

## Step 61 test file: the Phone tab's QR code holds the phone code (built 2026-11-28, not yet installed)

`work/patch67/#PortaX8_0292.203` (B292, SHA-256 `f6c5c93d…35ddf9d4`). This file is B291 (Step 60) plus one change.
Install it in place of B291; the checks of Steps 50 to 60 still apply. All the checks in `tools/x8patch.py` pass.
Nothing in this step has run on a unit, and no phone camera has read the new QR code from the X8's screen.

- **QR code with the phone code.** While `Phone code` is on, the QR code on the SETTINGS, Phone tab holds
  `HTTPS://REMOTE.OVERSAMPLE.COM/#x8-493817`, where the 6 digits are the code beside the switch. The phone page takes
  the code from the address and keeps it, so the code does not have to be typed. The line beside the QR code then
  reads `Scan to give the phone the code` ([screens/settings-phone-code.png](screens/settings-phone-code.png), from
  the emulator). With `Phone code` off, the QR code and its lines are as before.
- **Same size, less error correction.** The QR code is still 25 x 25 modules. With the code it uses error correction
  level L (about 7% of the code can be misread) where the plain address uses level M (about 15%).
- **How the X8 makes it.** The patch stores the modules for the code 000 000 and changes the 104 modules that depend
  on the digits: 3 data bytes and the 10 Reed-Solomon bytes (`crates/bat-app/src/qr.rs`). Tests compare it with a QR
  encoder for 136 codes and read it back from the drawn screen with a QR reader.
- **The commands and their check are unchanged** (format version 2, [PHONE_REMOTE.md](PHONE_REMOTE.md)).

**Memory.** Patch region free: 3,248 bytes (1,328 fewer than B291). DTCM free: 2,208 bytes (unchanged). No new stock
hook site (header version 26, as in B290).

**What to check.**

1. **Scan with the code on.** Turn `Phone code` on and scan the QR code with a phone. Does the phone page open on its
   Tascam X8 tab with the X8's 6 digits in its code field, and does a command from it work?
2. **Scans easily.** Does the phone read the QR code about as quickly as with `Phone code` off? If it is slow or
   fails, the lower error correction may be the cause.
3. **Code off.** Turn `Phone code` off. Does the QR code open the page as before?

## Step 60 test file: PHONE TIME shows the X8 clock and its UTC offset; a reset clock chip has no offset (built 2026-11-28, not yet installed)

`work/patch66/#PortaX8_0291.203` (B291, SHA-256 `7c42ef32…9fdfe973`). This file is B290 (Step 59) plus two changes.
Install it in place of B290; the checks of Steps 50 to 59 still apply. All the checks in `tools/x8patch.py` pass.
Nothing in this step has run on a unit.

- **PHONE TIME.** The line above the buttons shows the X8's clock when no clock set is under way:
  `X8 clock: 2026-11-08 21:30:49 UTC+11:00`, or `X8 clock: 2026-11-08 21:30:49, UTC offset not set` when no phone has
  set the clock since it was last set by hand. It shows with no chime read, so the offset kept from before a restart
  can be checked ([screens/phone-time.png](screens/phone-time.png), from the emulator).
- **Clock chip reset.** When the clock chip lost power, the stock start-up resets it and sets a flag (the word at
  0x81D65EF0, in `FUN_80dfd67a`), and the chip counts from its default date. The patch then starts with no offset,
  whatever the last power-off saved.

**Memory.** Patch region free: 4,576 bytes (1,152 fewer than B290). DTCM free: 2,208 bytes (8 fewer). No new stock
hook site (header version 26, as in B290).

**What to check.**

1. **Kept offset.** After a chime has set the clock, turn the X8 off and on and open PHONE TIME from a bat tile's
   settings. Before any chime, does the line above the buttons show the X8's date and time with the phone's offset?
2. **Set by hand.** Set the time on the X8's date and time screen and open PHONE TIME. Does the line end in
   `UTC offset not set`?
3. **After a set.** Press `Set X8 clock` after a chime. Does the line say `X8 clock set to …`, as before?
4. **Chip reset.** If the clock ever restarts at its default date (the cells and USB both removed for long enough),
   does the line end in `UTC offset not set`, and does a take have offset bytes 0x00?

## Step 59 test file: exFAT file times with the clock's UTC offset, and to the second (built 2026-11-28, not yet installed)

`work/patch65/#PortaX8_0290.203` (B290, SHA-256 `5e4eca11…069f20fb`). This file is B289 (Step 58) plus
[Time zone in exFAT file entries](#time-zone-in-exfat-file-entries-2026-11-28). Install it in place of B289; the checks
of Steps 50 to 58 still apply. All the checks in `tools/x8patch.py` pass. Nothing in this step has run on a unit.

- **UTC offset.** On an exFAT card (48 GB and up), every file and folder the X8 writes after a phone has set its clock
  carries the phone's UTC offset with each of its three times. Linux then lists a take at the right time with no mount
  option. Before any phone has set the clock, the times have no offset, as in the stock firmware.
- **Kept over power-off.** The offset is saved with the settings at power-off and read at start-up, so takes after a
  restart keep it, and so does GUANO's `Timestamp`. Setting the clock on the X8's own date and time screen forgets the
  offset until the next chime.
- **To the second.** Created and modified times are exact to 1 s (the stock firmware writes even seconds only).
- **FAT32 cards** (32 GB and under) are unchanged: the format has no offset field, and the stock code takes a
  different path for them before it reaches anything the patch changes.
- **Risk.** The patch changes the code that writes every exFAT file entry, in every mode, update mode included. A
  fault there could hide files or stop takes from being saved. Try it first on a card with nothing to lose.

**Memory.** Patch region free: 5,728 bytes (1,496 fewer than B289). DTCM free: 2,216 bytes (unchanged). Three new
stock hook sites and seven `nop`s (header version 26).

**What to check.** Use a card of 64 GB or more that the X8 formatted.

1. **Files still save.** Record a take from a stock app and one from a bat tile. Do both play on the X8, and do BROWSE
   and a computer list them? A wrong entry checksum would hide them.
2. **Offset.** Set the clock from the phone, record a take, and on Linux run
   `sudo python3 tools/exfat_times.py /dev/sdX1`. Do the take's three offset bytes show the phone's offset (0xAC for
   UTC+11:00)? Does `ls -l --time-style=full-iso` show the time the take was made, with no `time_offset` option?
3. **Seconds.** Over a few takes, do some modified times have an odd second (`10ms=100` in the script's output)?
4. **Power-off.** Turn the X8 off and on, record a take without sending a chime. Does it still have the offset bytes,
   and does its GUANO `Timestamp` end in the offset?
5. **Clock set by hand.** Set the time on the X8's date and time screen and record a take. Are its offset bytes 0x00,
   and does `Timestamp` have no offset?
6. **Older files.** Does a take from before B290 still show offset bytes 0x00 after the X8 has been used with the card?
7. **Rename, folder and log.** Rename a take in BROWSE, make a new folder, and record a take with a location from
   the phone so `BAT_LOCATIONS.CSV` grows. Are all three still listed, each with the offset bytes?
8. **FAT32.** On a card of 32 GB or less that the X8 formatted, does a take save, list and play as before?
9. **Update mode.** Does the next update file install from the card as before?

## Step 58 test file: names for the 8 USB channels, and an input report over USB (built 2026-11-27, not yet installed)

`work/patch64/#PortaX8_0289.203` (B289, SHA-256 `b71284ee…fc5500f1`). This file is B288 (Step 57) plus the design in
[Channel names and an input report over USB](#channel-names-and-an-input-report-over-usb-2026-11-27). Install it in
place of B288; the checks of Steps 50 to 57 still apply. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Nothing in this step has run on a unit.

- **Channel names.** Over USB the X8 sends 8 channels in alternate settings 1 and 3 of interface 2. The descriptors
  of the capture terminal (input terminal ID 4) and of those two settings now have `iChannelNames` 16: string 16 is
  the first channel's name, and strings 17 to 23 are the names of the other 7. A host that reads UAC2 channel names
  shows `Mix L`, `Mix R`, then `Input 1: INT MIC` to `Input 6: EXT IN`, with each input's source as the XRI text
  names it. The X8 builds each name when the host asks for it. A host that reads the names only when
  the X8 is plugged in keeps the old names after a change on the X8. The 2-channel setting (alternate setting 2)
  keeps its left and right channel config and has no names.
- **Input report.** A vendor request (`bmRequestType` 0xC0, `bRequest` 0x58, `wValue` 1, `wIndex` 0) gets the
  28-byte report whose bytes are listed in the design. It has the patch build; whether inputs 1 and 2 are the
  built-in mics; whether PHANTOM VOLTAGE is 24 V; MS DECODE; each input's source; whether phantom power is on for
  INPUT 3 to 6 now (an input still waiting for the phantom power question counts as off); INPUT SELECT for each
  track; the tracks turned on in MANUAL; and the MIC TRIM values. A request for fewer bytes gets the first `wLength`
  bytes. Nothing on the X8 changes, and nothing in Oversample asks for the report yet.
- **How.** When the USB task starts, `usb_init_hook` replaces the device callback word in the class config list
  (0x81918E58) with the address of the patch's wrapper, `device_callback`, but only if the word holds the stock
  callback 0x80DC6F01. The wrapper answers string indices 16 to 23 and the vendor request above, and passes every
  other event, other vendor requests among them, to the stock callback unchanged. After each bus reset,
  `usb_reset_hook` writes the string index 16 into the `iChannelNames` bytes of the three descriptors (bytes 108, 157
  and 249 of the configuration descriptor at 0x2000F000). It writes each byte only if the wrapper is in place and the
  descriptor holding that byte starts with its stock bytes. The patch builds the string and the report in DTCM, for
  the USB controller's DMA. In update mode the patch makes none of these changes.
- **Risk.** The wrapper runs on every USB device event, in the USB task. A fault in the wrapper could stop USB audio
  and the card reader until the X8 is turned off and on. Recording to the card does not use the wrapper.

**Memory.** Patch region free: 7,224 bytes (1,568 fewer than B288). DTCM free: 2,216 bytes (64 fewer). No new stock
hook site (header version 25, as in B288).

**What to check.** Connect the X8 to a computer over USB as an audio interface, then:

1. **Audio as before.** Does recording from the X8 in the computer's audio software still work at 48 kHz and at
   96 kHz, in 8 channels and in 2? Does the card reader still mount?
2. **Names.** On a Mac, open Audio MIDI Setup and select the X8's input. Are the 8 channels named `Mix L`, `Mix R`,
   `Input 1: …` to `Input 6: …`? On Linux, run `lsusb -v -d 0644:8074`. Do the input terminal and alternate
   settings 1 and 3 of interface 2 each show `iChannelNames` as 16, with `Mix L` after it?
3. **Sources.** With nothing plugged into the EXT MIC jack, are inputs 1 and 2 `INT MIC`? On the X8, set
   INPUT 3 to line and INPUT 4 to mic, unplug and replug the USB cable, and look again. Is input 3 `LINE IN` and
   input 4 `EXT MIC`?
4. **Report.** On Linux, read the report with Python and pyusb:
   `usb.core.find(idVendor=0x0644, idProduct=0x8074).ctrl_transfer(0xC0, 0x58, 1, 0, 28)`. Does it
   start with the ASCII letters `X8`, then the report version 1 and the length 28, then the build 289 as two bytes
   (0x21, 0x01)? Switch on phantom power for INPUT 3 and read the report again. Does byte 14 (counting from 0) change
   from 0 to 1?

## Step 57 test file: Backlight off when dimmed (built 2026-11-26, not yet installed)

`work/patch63/#PortaX8_0288.203` (B288, SHA-256 `94c35fee…51daaff0`). This file is B287 (Step 56) plus one new switch. Install it
in place of B287; the checks of Steps 50 to 56 still apply. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Nothing in this step has run on a unit.

- **New switch: SETTINGS > Tests > Backlight off when dimmed.** Off by default, and not saved across power-off, like
  the other Tests switches. When GENERAL SETTINGS > BACKLIGHT's time runs out, the stock firmware dims the backlight
  to PWM value 1, so the screen still glows (BRIGHTNESS LOW, MID and HIGH are PWM values 5, 35 and 55). After that
  dim, if the switch is on and a bat screen is open, the patch sets the PWM value to 0. A touch, button press or wheel
  turn brings the light back to the BRIGHTNESS level, as it does after the stock dim.
- **When the switch has no effect.** On USB power, because the stock timer never dims the light then. With BACKLIGHT
  at ALWAYS, because the light never dims. With BACKLIGHT at OFF, because the light is always dim and a touch does
  not brighten it, so the patch leaves it at PWM value 1.
- **How.** Task 1 checks four things on each message it handles: a bat screen is open, the switch is on, BACKLIGHT is
  5 to 30 s, and the stock timer's dimmed flag (0x8196A3F0) is set. Then it writes 0 through the FPGA driver function
  that `FUN_80da95b4` calls (`*(0x819212B4 + 0x48)`). `FUN_80da95b4` stores the last level it was given (0 to 3, not
  a PWM value) and writes only when a new level differs from it. The stock dim stored level 0, and the patch leaves
  it, so the next stock wake asks for the BRIGHTNESS level (1 to 3) and `FUN_80da95b4` writes it. If a touch wakes the
  light after task 1's check but before its write of 0, the patch writes the BRIGHTNESS level itself, so the touch
  still lights the screen. When the bat screen closes, or a pop-up opens over it, the patch sets the PWM value back to
  1 (the stock dim), so the recorder's own screens do not stay dark.
- **Unknown:** whether the FPGA turns the backlight LEDs fully off at PWM value 0. The stock firmware never writes 0.
  If it does turn them off, the switch can move from Tests to a saved setting.

**Memory.** Patch region free: 8,792 bytes (24 fewer than B287). No new stock hook site (header version 25, as in
B287).

**What to check.** On batteries, set GENERAL SETTINGS > BACKLIGHT to 10 s. Open BAT DETECTOR, then SETTINGS > Tests,
turn on Backlight off when dimmed, and tap Done to return to BAT DETECTOR's main screen.

1. **Dark.** In a dark room, touch nothing for about 12 s. Does the screen go completely dark, with no glow?
2. **Wake.** Touch the screen. Does the light come back at the BRIGHTNESS level? Repeat with a MARK press and with a
   wheel turn. After the stock dim, the first press both lights the screen and acts (MARK marks, the wheel tunes).
   Is that still so?
3. **Switch off.** Turn the switch off and wait 12 s without touching. Does the screen dim to a faint glow, not fully
   dark, as in B287?
4. **Pop-up.** Slide HOLD on and wait until the screen is dark. Press REC. HOLD stops the press from lighting the
   screen, but the HOLD pop-up should appear at the dim level. Can you read the pop-up?
5. **BACKLIGHT OFF.** Set BACKLIGHT to OFF and wait 30 s. Does the bat screen stay at the faint glow, never fully dark?

## Step 56 test file: the phone remote works with HOLD on (built 2026-11-26, installed 2026-11-26)

`work/patch62/#PortaX8_0287.203` (B287, SHA-256 `0867dd50…c482d555`). B286 (Step 55) with one change; the checks of
Steps 50 to 55 still apply, and this file replaces B286. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Installed on the unit on 2026-11-26 (over B278); results not yet reported.

- **Start and stop with HOLD on.** Before, the phone's `Start recording` and `Stop recording` were refused while
  HOLD was on, with one low note and `Cannot start: HOLD is on.` The REC and HOME presses the patch posts now get
  past HOLD, so the phone starts and stops takes with HOLD on. Buttons pressed by hand still get the HOLD pop-up.
- **How.** Task 1's main loop asks the HOLD getter `FUN_80daca30` before it hands a button press to the screen
  (`bl` at 0x80D6CCF2); with HOLD on, the press becomes the HOLD pop-up (kind 9, code 0x4D). The new call hook
  `hold_hook` answers that HOLD is off for 1 s after the patch posts a press. Task 1 reads a posted press within a
  few ms, so a button pressed by hand in that second is the only other press that gets past HOLD. The getter's
  three other callers are on pop-up and power paths, not on a button press, and are left alone.
- **Also fixed.** The marker the patch adds at the end of a pause (MARK, posted the same way) no longer opens the
  HOLD pop-up with HOLD on. After a phone stop with the mix muted while stopped, the press that returns to standby
  is no longer skipped with HOLD on.
- **The CPU test** can now start its recording pass with HOLD on. `No recording pass: HOLD is on.` is gone.

**Memory.** Patch region free: 8,816 bytes (584 more than B286, from the removed HOLD notices). One new stock hook
site, a call (header version 25).

**What to check.** Turn Phone remote on, then slide HOLD on.

1. **Start.** From stop, and from standby, press `Start recording` on the phone. Does the take start, with two rising
   beeps, and no HOLD pop-up?
2. **Stop.** Press `Stop recording`. Does the take end, with two falling beeps?
3. **Buttons still locked.** With HOLD still on, press REC and HOME by hand. Does each show the HOLD pop-up and do
   nothing else?
4. **HOLD pop-up already up.** Press REC by hand, then press `Start recording` on the phone while the pop-up shows.
   Does the take start within 5 s, or is there one low note and `Recorder did not respond`?

## Step 55 test file: no full stop at the end of the settings pages' help lines (built 2026-11-20, never installed: superseded by B287)

`work/patch61/#PortaX8_0286.203` (B286, SHA-256 `6011d3bc…13f51032`). B285 (Step 54) with two changes; the checks of
Steps 50 to 54 still apply, and this file replaces B285. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Nothing in this step has run on a unit.

- **Help lines.** The settings pages mixed lines with and without a full stop at the end. Now none has one: a full
  stop only separates two sentences, as in `No sound plays during a take. Uses less CPU`. This covers Listen to's and
  Lowest bat call's lines, the sounds to mark, the Phone page's help and status lines, GUANO's and the CPU test's
  help, and the reset note on Tests. Notices on the main screen and the CPU test's screen keep their full stops.
- **Code only.** The Sound and Detect pages are drawn by `pages::sound` and `pages::detect`, beside Record's, Phone's
  and Tests', from `stepped_panel`, `marks` and `mark_row` in `screen.rs`. The pages were compared before and after,
  pixel for pixel.

**Memory.** Patch region free: 8,232 bytes (112 more than B285). No new stock hook site (header version 24).

## Step 54 test file: Sound and Detect settings pages (built 2026-11-20, never installed: superseded by B286)

`work/patch60/#PortaX8_0285.203` (B285, SHA-256 `09e63dbe…b884f238`). B284 (Step 53) with the settings pages
rearranged; the checks of Steps 50 to 53 still apply, and this file replaces B284. All the checks in
`tools/x8patch.py` pass, and two builds give the same file. Nothing in this step has run on a unit.

**What changes.** The tabs are Sound, Detect, Record, Phone, Tests, and SETTINGS opens on Sound.

- **Sound** (B284's Output, renamed, and now first) has everything about what is heard: `Listen to` (from Listen),
  `Auto volume`, `Mute while recording` and `Speaker`.
- **Detect** (B284's Listen) has `Lowest bat call` and `Sounds to mark`.
- **Auto volume** is a full panel: its name, the three choices, and a line for the chosen one: `Volume is set by the
  X8's volume control only`, `Quiet sounds are raised and loud sounds lowered`, or `Auto volume, and silent between
  marked sounds`. Its tag reads `recording is not changed`. Cold readers took B283's `listening only` to mean "only
  while not recording" and B284's `not recorded` to be a status.

The pictures in [screens/](screens/) are from this build: `settings.png` (Sound) and `settings-detect.png`.

**Memory.** Patch region free: 8,120 bytes (392 fewer than B284). No new stock hook site (header version 24).

**What to check.** After the checks of Steps 50 to 53: do SETTINGS open on Sound, do the five tabs open their pages,
and do taps and the wheel change `Listen to` on Sound and `Lowest bat call` on Detect?

## Step 53 test file: an Output settings page, presets leave the bat settings alone (built 2026-11-20, never installed: superseded by B285)

`work/patch59/#PortaX8_0284.203` (B284, SHA-256 `6be1c4ab…7d4160a1`). B283 (Step 52) with the changes below; the checks of
Steps 50 to 52 still apply, and this file replaces B283. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Nothing in this step has run on a unit.

**What changes.**

- **SETTINGS has an Output page**, between Listen and Record: `Auto volume` (from Listen), then `Mute while
  recording` and `Speaker` (from Record). All three are about what plays in the headphones and on the speaker.
  Listen keeps `Lowest bat call`, `Listen to` and `Sounds to mark`; Record keeps the MIX file, GUANO metadata, `Pause
  with REC` and `Run from batteries on weak USB`. The tabs are Listen, Output, Record, Phone, Tests.
  Auto volume's tag now reads `not recorded` (B283's `listening only` was read as "only while not recording").
- **A USER SETTINGS preset no longer changes the bat app's settings.** A preset is a copy of the whole stock settings
  record ([below](#the-settings-records-spare-bytes-2026-11-20)), the bat app's 16 bytes included, so loading one
  would have put back the bat settings from when the preset was saved. Task 1 now keeps the 16 bytes from start-up.
  The app is built from that copy, and power-off writes the copy back when no bat screen was opened.
- **Room.** The detector keeps 160 columns of history for call snapshots, not 192. A snapshot needs 106 (the longest
  call is 100 ms), and a test checks that. This frees 8,480 bytes of the patch region.

**Memory.** Patch region free: 8,512 bytes (8,424 more than B283). No new stock hook site (header version 24).

**What to check.** After the checks of Steps 50 to 52:

1. **The page.** Do the five tabs fit and open? Are Auto volume's three choices, `Mute while recording` and `Speaker`
   on Output, and do taps and the wheel change them?
2. **A preset.** Step 52 check 6 should now show the bat settings unchanged by loading USER SETTINGS 1.
3. **Snapshots.** Does the last-call panel still show a whole long call (a 50 ms or longer CF call) with its margins?

## Step 52 test file: the bat app's settings survive power-off, a speaker icon (built 2026-11-20, never installed: superseded by B284)

`work/patch58/#PortaX8_0283.203` (B283, SHA-256 `69892f88…f73ebb92`). B282 (Step 51) with the changes below; Steps 50
and 51's checks still apply, and this file replaces B282. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Nothing in this step has run on a unit.

**What changes.**

- **The bat app's settings are kept across power-off.** Saved: the listening mode with HET's and COMB's tuning, Lowest
  bat call, Auto volume, Sounds to mark, and every switch on the Record and Phone pages, with the phone code. Not
  saved: Listen to, which follows the inputs turned on in MANUAL, and the Tests page's two switches. The note `These
  settings reset when the recorder is turned off.` now shows only on the Tests page.
- **Where.** 16 bytes at settings + 0xFE0 (0x81E8D85C), in the unused end of the stock settings record. The patch
  writes them only in `power_off_save_hook`, with interrupts off, just before the stock save sums the record and
  writes it to flash. So they are saved by a normal power-off after a bat screen has been opened, and not when the
  batteries are pulled. The app reads them when it is built, the first time a bat screen opens; `Run from batteries
  on weak USB` is read at task 1's first message, because it acts before then. The bytes carry a
  version and a check byte; the stock defaults leave zeros there, which the app ignores. An X8 reset to its factory
  settings resets the bat app's settings too. How the record was read is in
  [The settings record's spare bytes](#the-settings-records-spare-bytes-2026-11-20).
- **A speaker icon** replaces the word `SPEAKER` in the recording bar: a cold reader could not tell what the word
  meant there.
- **Auto volume's tag** on the Listen page reads `listening only`, not `headphones`: it also sets the speaker's
  level, and the tag's point is that the recording is not changed.

**Memory.** Patch region free: 88 bytes (2,112 fewer than B282). The next feature needs room made first. No new
stock hook site (header version 24).

**What to check.** After the checks of Steps 50 and 51:

1. **Kept.** Change the mode, HET's tuning, Auto volume, a mark and two Record switches. Power off with the power
   switch, power on, open BAT DETECTOR. Are they all as left?
2. **Stock settings unharmed.** After that power cycle, are the stock settings as before (record rate, file format,
   the inputs turned on in MANUAL, BACKLIGHT)? This is the check that the spare bytes are spare.
3. **Phone code.** With Phone code on, note the code, power off and on. Is the code the same, and does the phone page
   still work with it?
4. **Never opened.** Power on and off without opening a bat screen, then power on and open one. Are the settings
   still the ones saved before?
5. **Older file.** Install B280 or earlier over B283, then B283 again. Do the stock settings and the bat settings both
   survive? The older builds do not touch the 16 bytes.
6. **A preset.** Change a bat setting, power off and on, load USER SETTINGS 1, then power off and on without opening
   a bat screen. Which bat settings does BAT DETECTOR have then?
7. **Weak USB.** With `Run from batteries on weak USB` off, power off and on, and plug in a weak USB supply before
   opening a bat screen. Does the stock question appear?

## Step 51 test file: a Speaker switch, SPEAKER in the recording bar (built 2026-11-20, never installed: superseded by B283)

`work/patch57/#PortaX8_0282.203` (B282, SHA-256 `bb7ea1bb…0a985ec2`). B281 (Step 50) with three changes to the bat
app; Step 50's checks still apply, and this file replaces B281. All the checks in `tools/x8patch.py` pass, and two
builds give the same file. Nothing in this step has run on a unit.

**What changes.**

- **SETTINGS > Record > Speaker**, under `Mute while recording`. On by default, so GENERAL SETTINGS > SPEAKER still
  decides. Off keeps the speaker silent on the bat screens while the X8's own setting stays on for the stock apps.
  Its line says `Plays when no headphones are plugged in`, or `Silent: SPEAKER is off in GENERAL SETTINGS` while the
  X8's setting is off, or `Sound plays through headphones only` when the switch is off. Like the other switches it
  resets at power-off. It is on the Record page because the Listen page has no room. `Run from batteries on weak USB`
  moved down one place.
- **`SPEAKER` in the recording bar** of BAT DETECTOR, after the time, while sound is going to the speaker: in
  standby and during a take, which records that sound. It is where `MUTED` appears.
- **`Mute while recording`'s lines** now read `Sound keeps playing during a take` and `No sound plays during a take.
  Uses less CPU`, because the switch silences the speaker as well as the headphones.

**Memory.** Patch region free: 2,200 bytes (1,424 fewer than B281). No new stock hook site (header version 24).

**What to check.** After Step 50's checks:

1. **The switch.** With SPEAKER on in GENERAL SETTINGS and no headphones, turn Record > Speaker off. Does the speaker
   stop on both bat screens, and does stock playback from BROWSE still use it? Does 1:1 show no notice then?
2. **The line.** With SPEAKER off in GENERAL SETTINGS, does the switch's line say that it is off there?
3. **The label.** Is `SPEAKER` in the recording bar exactly while the speaker plays: gone with headphones in, in 1:1,
   below 30 kHz in HET, and with the switch off?

## Step 50 test file: the built-in speaker on the bat screens (built 2026-11-20, never installed: superseded by B282)

`work/patch56/#PortaX8_0281.203` (B281, SHA-256 `9d4bb4e0…b5d76375`). B280 (Step 49) with the X8's speaker playing the
bat app's sound; Step 49's checks still apply, and this file replaces B280. All the checks in `tools/x8patch.py` pass,
and two builds give the same file. Nothing in this step has run on a unit.

**What changes.** With GENERAL SETTINGS > SPEAKER on and no headphones plugged in, BAT DETECTOR and BAT PLAYBACK play
through the built-in speaker. The stock setting is the only switch (OFF is the stock default), and plugging in
headphones turns the speaker off, as in the stock apps. The volume control probably sets the speaker's volume, as it
does for stock playback (not checked).

- **1:1 with live input is silent on the speaker.** 1:1 would play the microphones' sound back to them. The app fades
  its output out over 20 ms and the main screen says `Speaker is silent in 1:1.` / `Plug in headphones to listen.` in
  the waterfall's corner.
- **HET, and COMB's lowest line, tuned below 30 kHz are silent on the speaker too**, with `Speaker is off: tuned below
  30 kHz.` / `Tune higher, or plug in headphones.` HET plays a tone at f as tuning - f, and plays that tone as f
  again. Both are inside the 15 kHz that the low-pass filter passes when the tuning is below 30 kHz, so the speaker
  and microphones would form a loop. COMB starts at 25, 55, 85 kHz, so it is silent on the speaker until its lowest
  line is moved to 30 kHz. FD, TE and PITCH only lower a sound, so they play.
- **BAT PLAYBACK** plays files in every mode and at every tuning.
- **Takes.** The speaker keeps playing in record standby and during a take, so its sound is recorded in the audible
  range. `Mute while recording` turns it off for the take, with the headphones.
- **CPU test.** The speaker is off for the whole test, because the test plays 1:1 from the inputs.
- **MANUAL's own screen** (PLAY from BAT DETECTOR), and a pop-up over a bat screen: the speaker goes off before the
  bat screen closes, as in stock MANUAL.

How the stock firmware switches the speaker, and the two hooks, are in
[The built-in speaker](#the-built-in-speaker-2026-11-20).

**Memory.** Patch region free: 3,624 bytes (2,608 fewer than B280). Two new stock hook sites (header version 24).

**What to check.** After Step 49's checks, with no headphones and no line out plugged in:

1. **Speaker on.** With SPEAKER on, open BAT DETECTOR in HET at 40 kHz with a bat call source (or jingling keys).
   Does the speaker play? With the volume at its highest and Auto volume on, is there any howl or whistle in HET at
   30 kHz, COMB at 30, 60, 90 kHz, FD, TE and PITCH?
2. **1:1 and low tunings.** Choose 1:1. Does the speaker go silent, with the notice in the waterfall's corner? Does it
   play again in HET at 40 kHz, and go silent with the other notice when HET is tuned below 30 kHz?
3. **Headphones.** Plug headphones in. Does the speaker stop and do the headphones play, 1:1 included? Unplug them:
   does the speaker return within about half a second?
4. **SPEAKER off.** With SPEAKER off, is the speaker silent on both bat screens?
5. **A take.** Press REC twice. Does the speaker keep playing in standby and during the take? With `Mute while
   recording` on, is it silent during the take and back after it?
6. **Leaving.** Press PLAY for MANUAL's own screen, and hold HOME for the LAUNCHER. Does the speaker go silent each
   time, with no burst of the microphones' sound? Make a pop-up open over the bat screen (pull the card out, or let
   a weak USB supply ask its question with `Run from batteries on weak USB` off): is there a burst then?
7. **BAT PLAYBACK.** Does a file play through the speaker in every mode, 1:1 included?
8. **Stock playback.** In MANUAL, play a take from BROWSE. Does the speaker play it as before?
9. **Loud low sound.** The stock speaker limiter does not see the bat app's sound (below). Is the speaker's sound
   clean at the highest volume with Auto volume on?

## Step 49 test file: phantom power, mic trim and MS decode in the GUANO metadata (built 2026-11-17, not yet installed)

`work/patch55/#PortaX8_0280.203` (B280, SHA-256 `18048b98…ea9c3cc32f`). B279 (Step 48) with three more GUANO fields
and a shorter file information view; Step 47's checks still apply, and this file replaces B278 and B279. All the
checks in `tools/x8patch.py` pass, and two builds give the same file. Nothing in this step has run on a unit.

**What changes.** A take from BAT DETECTOR gets these fields after Step 48's four, each only when the setting is on:

| Field | Example | Written in | When |
|---|---|---|---|
| `X8Bat|Phantom` | `3:48V,4:OFF` | A track's file | Phantom power is on for an input the file records. One item for each track of the file; `24V` when PHANTOM VOLTAGE is 24 V |
| `X8Bat|Mic Trim` | `L:-2 dB,R:0 dB` | A track's file | The file records the built-in mics, and MIC TRIM is not 0 dB for both |
| `X8Bat|MS Decode` | `3-4` | The MIX file | MS DECODE is set to that pair of inputs |

These three are read from the X8's memory as the file closes. Step 48's four are copied from the file's own header, so
only these three depend on addresses that no test on a computer can check. How each was found is in
[Phantom power, mic trim and MS decode](#phantom-power-mic-trim-and-ms-decode-2026-11-17).

**BAT PLAYBACK's file information** leaves out a GUANO field that repeats a value shown under XRI: `X8Bat|Input
Source`, `X8Bat|Input Gain`, `X8Bat|Input Level` and `X8Bat|Auto Level`, when the value is the same. A value that
differs is still shown.

**Memory.** Patch region free: 6,232 bytes (1,240 fewer than B278, 392 fewer than B279). The three fields took 1,904 bytes
and the shorter view 1,248; `ChunkWriter::field` now keeps one copy of its code for every type of value, which gave
2,760 back. No new stock hook site (header version 23).

**What to check.** After Step 48's checks:

1. **Phantom power.** In MANUAL turn phantom power on for input 3 only, then record from BAT DETECTOR. Does the
   `_3-4.wav` file have `X8Bat|Phantom: 3:48V,4:OFF`? With phantom power off on both, is the field absent? With PHANTOM
   VOLTAGE at 24 V, does it say `24V`?
2. **Mic trim.** Set MIC TRIM to MIC L -2 dB and MIC R 1 dB, and record the built-in mics. Does the `_1-2.wav` file
   have `X8Bat|Mic Trim: L:-2 dB,R:1 dB`? Is the field absent at 0 dB and 0 dB, and with a mic in the EXT MIC jack?
3. **MS decode.** With a MIX file being written and MS DECODE set to 3-4, does the `_MIX.wav` file have `X8Bat|MS
   Decode: 3-4`, and do the track files have no such field?
4. **Phantom power not yet switched on.** With phantom power on for input 3, power the X8 off and on. While its
   phantom power question is still on screen, or after answering NO, record from BAT DETECTOR if the X8 allows it. Is
   `X8Bat|Phantom` absent?
5. **File information.** Open a B280 take in BAT PLAYBACK's file information. Are source, gain, level and auto level
   listed once, under XRI, with the other GUANO fields under GUANO?

## Step 48 test file: each input's settings in the GUANO metadata (built 2026-11-17, never installed: superseded by B280)

`work/patch54/#PortaX8_0279.203` (B279, SHA-256 `788059fd…a06588b9d7`). B278 (Step 47) with four more GUANO fields;
Step 47's checks still apply, and this file replaces it. All the checks in `tools/x8patch.py` pass, and two builds
give the same file. Nothing in this step has run on a unit.

**What changes.** A take from BAT DETECTOR now has these fields in its GUANO metadata, after the pause fields. Each
value has one item for each channel of the file, `track:setting`:

```
X8Bat|Input Source: 3:EXT MIC,4:EXT MIC
X8Bat|Input Gain: 3:HIGH,4:HIGH
X8Bat|Input Level: 3:55,4:55
X8Bat|Auto Level: 3:OFF,4:OFF
```

The values are copied from the XRI text that the stock firmware writes in the same file's header. See
[The input settings in GUANO, and the `.bin` file](#the-input-settings-in-guano-and-the-bin-file-2026-11-17). A
`_MIX.wav` file gets none of the four fields, because its XRI text has no input settings.

**Memory.** Patch region free: 6,624 bytes (848 fewer than B278). No new stock hook site (header version 23).

**What to check.**

1. **The fields.** Record a take from BAT DETECTOR and open its `_3-4.wav` (or other track file) on a computer. Are
   the four fields in its GUANO metadata, and do they match SOURCE, INPUT GAIN, LEVEL and AUTO_LEVEL in the XRI text?
   From B280, BAT PLAYBACK's file information does not list the four under GUANO when they match (Step 49).
2. **A changed setting.** Change INPUT 3's gain between LOW and HIGH in MANUAL, record again from BAT DETECTOR. Does
   `X8Bat|Input Gain` follow?
3. **The MIX file**, if one is written: it has the other GUANO fields and none of these four?

## Step 47 test file: USB at 192 kHz with the stock channels, 8 channels included (built 2026-11-16, not yet installed)

`work/patch53/#PortaX8_0278.203` (B278, SHA-256 `cc0bb09d…2424973bcb350`). B275 (Step 44) with USB at 192 kHz made
like stock; Step 44's checks still apply, and this file replaces it. All the checks in `tools/x8patch.py` pass, and
two builds give the same file. Nothing in this step has run on a unit, and neither has any 192 kHz USB (Step 39).

**What changes.** The X8 offers its stock USB settings, unchanged, at 192 kHz as well as 44.1, 48 and 96 kHz, and at
192 kHz sends the same channels in the same order as stock: 8 channels (setting 1, 24-bit; setting 3, 32-bit float) of
the mix L/R and INPUT 1 to 6, or 2 channels (setting 2) of the mix. See "What the X8 presents over USB" for the table
and how it is done. Two changes from B263 to B275: setting 2 at 192 kHz is now the mix, not INPUT 3 and 4; and the
8-channel settings now work at 192 kHz.

**For bats on INPUT 3 and 4** they are channels 5 and 6 of setting 1 or 3, or in setting 2 if MANUAL's mix carries
them (by default INPUT 3 is panned hard left and INPUT 4 hard right, at 0 dB). Oversample takes setting 2, the mix,
24-bit, until it can take channels from an 8-channel setting.

**Memory.** Patch region free: 7,472 bytes (3,056 fewer than B275). DTCM: 154,128 of 156,416 bytes (the buffers take
3,200). Header version 23.

**Risk.** The patch now rewrites stock ITCM code at start-up: 7 instructions and a literal in the USB code, before
the device stack starts, and one call in the 192 kHz audio routine, with interrupts off. Each is checked against its
stock bytes first and left alone on any mismatch. A mistake here could stop USB audio, or the 192 kHz audio routine
(and with it recording at 192 kHz), until the next update from the card.

**What to check.** In this order.

1. **Start-up, and recording at 192 kHz without USB.** Does the X8 start, open MANUAL and BAT DETECTOR, and record a
   192 kHz take that plays back cleanly? The redirected call is in the 192 kHz audio routine, so this comes first.
2. **A computer at 96 kHz.** USB audio interface and card reader as before? 2 and 8 channels, 24-bit and float?
3. **A computer at 192 kHz.** 8 channels of float (on a Mac, Audio MIDI Setup; on Linux, `arecord -D hw:X8 -c 8 -f
   FLOAT_LE -r 192000`): mix, INPUT 1 to 6 in that order, no gaps, no clicks? Then 8 channels 24-bit, then 2 channels.
4. **Matches the card.** Record the same sound on the card (32-bit float) and over USB at 192 kHz in float at once:
   do channels 5 and 6 match the take's `_3-4` track sample for sample, including a sound loud enough to go over 0
   dBFS?
5. **Oversample at 192 kHz** (POWER SOURCE SELECT at BATTERY): stereo mix, no gaps.
6. **Switching.** Change between 96 and 192 kHz, and between settings, while connected: sound each time?

## Step 46 test file: 2 and 4 channels of 32-bit float over USB, as settings of their own (built 2026-11-16, never installed: superseded by B278)

B277 (`work/patch52`, deleted) was withdrawn for B278, which keeps the stock settings and their channel order at 192 kHz instead. The rest of this section describes B277 as built. B275 (Step 44) with two USB alternate settings
added; Step 44's checks still apply, and this file replaces it. All the checks in `tools/x8patch.py` pass, and two
builds give the same file. Nothing in this step has run on a unit, and neither has the 24-bit 192 kHz USB it builds on
(Step 39, B263).

**What changes.** Interface 2 offers two more settings, at every rate: 4 is 2 channels and 5 is 4 channels of 32-bit
float. At 192 kHz they carry INPUT 3 and 4, and INPUT 3 to 6, after the dual-gain merge; at 96 kHz and below the stock
audio routine fills them with the mix, then INPUT 1 and 2. The descriptors say exactly this, so any UAC2 host can use
them. See "What the X8 presents over USB" for the table and how it is done. Oversample needs no X8 rule: its usual
choice, the deepest 2-channel setting, is setting 4 (commit `8429541` reverts the rule `c302cd4` added for B276).

**Memory.** Patch region free: 8,720 bytes (1,808 fewer than B275). Header version 22, with two new call hooks.

**Risk.** The descriptor is what every host reads at each plug-in, and configuration 0 also has the card reader. A
mistake here can stop USB audio and the USB card reader from working, at every rate, until the next update from the
card. It cannot stop the X8 starting or recording.

**What to check.** In this order. Set POWER SOURCE SELECT to BATTERY for the phone tests.

1. **A computer at 96 kHz.** Does the X8 still work as a USB audio interface and as a card reader? On a Mac, does Audio
   MIDI Setup list 2 and 8 channels as before, and now also 2 and 4 channels of 32-bit float? Do the 8-channel and
   2-channel formats record as before?
2. **24-bit at 192 kHz** (Step 39, never run): Oversample with max bit depth 24, both inputs on, 192 kHz. Stereo with no
   gaps, at the right speed?
3. **Float at 192 kHz.** Oversample, max bit depth unset. Does its log say alternate setting 4, 2 channels, float? Does
   the file match the X8's `_3-4` track sample for sample, recorded at the same time, including a sound loud enough to
   go over 0 dBFS?
4. **4 channels.** On a computer (for example `arecord -D hw:X8 -c 4 -f FLOAT_LE -r 192000` on Linux), do INPUT 3 to 6
   come through?
5. **Switching.** Change the rate between 96 and 192 kHz while connected: still sound each time?

## Step 45 test file: 32-bit float over USB at 192 kHz (built 2026-11-16, never installed: superseded by B277)

B276 (`work/patch51`, deleted) was B275 (Step 44) with float over USB added. It sent 2 channels of float on setting 3,
whose descriptor says 8, and marked this with a rate range ending at 192,001 Hz. B277 (Step 46) replaces both with
settings of their own. The rest of this section describes B276 as built.

**What changes.**

- **Float on interface 2's alternate setting 3 at 192 kHz.** A host that chooses that setting (8 channels of 4 bytes
  in its descriptor) at 192 kHz gets 2 channels of 32-bit float: INPUT 3 and INPUT 4 after the dual-gain merge, as the
  X8 records its float tracks, so a loud call nearer the mic than the input gain allows for is not clipped. The patch
  works the merge out for each frame from the high and low gain words, with the stock merge's state at the end of the
  block, which moves once a block at 192 kHz (see "Merge checked against recordings"). Alternate setting 2 still sends
  24-bit from the high gain path only, as in B263. B263 to B275 sent nothing on setting 3 at 192 kHz; a host other
  than Oversample that chooses it now gets data it reads wrongly.
- **Either order.** Setting 3 chosen at 192 kHz goes to the stock handler as setting 2, whose first packets fit the
  416-byte buffers, then the samples become 4 bytes. Chosen at 96 kHz or below it is the stock 8-channel stream, and
  a later 192 kHz switches it to 2 channels before the stock code takes the rate; back at 96 kHz it is 8 channels
  again. The stock handler uses the setting's number only for bytes, channels and a format byte (0x152C8 to 0x15342).
- **How Oversample knows.** The clock's top rate range now ends at 192,001 Hz instead of 192,000. It lists the same
  rates, 96 and 192 kHz, to any host and to the stock SET CUR check. Oversample (commit `c302cd4`, not pushed) chooses
  setting 3 at 192 kHz only when it sees that mark on a TASCAM 0x0644:0x8074, and only with its max bit depth at 32 or
  unset; with B263 to B275 it keeps to setting 2.

**Memory.** Patch region free: 9,712 bytes (816 fewer than B275). ITCM: 84,768 bytes; the audio hook grows by 16
bytes.

**What to check.** Set POWER SOURCE SELECT to BATTERY, both inputs on, record rate 192 kHz. Oversample built from
`c302cd4` or later, sample rate 192k, Stereo.

1. **24-bit first.** In Oversample, set the max bit depth to 24. Does it record stereo at 192 kHz with no gaps, at the
   right speed? This is Step 39's check, never run.
2. **Float.** Max bit depth unset (or 32). Does Oversample's log say interface 2, alternate setting 3, 2 channels,
   float? Does its file play at the right speed and pitch, with no gaps or noise bursts? Is it a 32-bit float WAV?
3. **Matches the card.** Record the same sound on the X8 (BAT DETECTOR or MANUAL, 32-bit float) and in Oversample
   at once. Line up the two files: does Oversample's file match the X8's `_3-4` track sample for sample, sign
   included, with a loud sound (a clap near the mic) that goes over 0 dBFS in both, and not clipped at 1.0?
4. **Back to 96 kHz.** Change Oversample to 96 kHz, then back to 192 kHz: still sound each time?
5. **A computer.** On a PC or Mac at 96 kHz, does the X8 still work as an 8-channel and 2-channel interface as stock?

## Step 44 test file: stereo PITCH, a CPU test while recording with a log, the real battery level (built 2026-11-15, not yet installed)

`work/patch50/#PortaX8_0275.203` (B275, SHA-256 `c45109a6…dbedf82a8fb5e96474`). Built as B273 is (`opt-level = 3`;
B274's size build is not kept). Includes Step 42 (B273), whose checks still apply. Install this file in place of any
earlier build. All the checks in `tools/x8patch.py` pass, and two builds give the same file. Nothing in this step has
run on a unit.

**What changes.**

- **PITCH is on the mode buttons**, mono and stereo, after HET, COMB, FD and TE. Earlier builds hid it on the X8.
- **PITCH costs less.** Stereo finds the peaks once, on both ears' power together, and moves both ears the same way;
  the right ear keeps only its own frames (about 10 KB, not a second 17 KB shifter). Frames come every 512 samples
  instead of 288. On a PC, shared peaks take 75 to 79% of the time of two shifters, and the longer hop about 64%. Mono
  output at the same hop is bit-identical to before. The longer hop adds a warble at 375 Hz to steady tones
  (sidebands a median of 19 dB down over tones from 20 to 90 kHz) and no clicks; on recordings and synthetic CF calls
  the owner heard no difference from 288. Two tones only 500 Hz apart, one in each ear, lose 1.6 to 4.4 dB to the
  residual. Estimated from B273's figures, not measured: PITCH stereo `dsp` about 47 on standby and 50 while
  recording (B273: 75 and 81 to 83), PITCH mono about 43 and 57 (52 and 67 to 70).
- **The CPU test runs twice.** From record standby or with the recorder stopped, it runs every row, starts a take
  (as the phone's Start recording does), runs every row again while recording, then stops the take it started. About
  6 minutes, with a 3-minute take. Tabs under the table show `Standby` or `Recording`. A tap during the test stops it,
  and the take if the test started it. If the take does not start, the test ends and says why (`No recording pass:
  HOLD is on.`, or the recording guide, a MANUAL page, or no response). Started while recording, it runs one pass, as
  before, and leaves the take alone.
- **`CPU_TEST.TXT`.** Each run's results go to this file beside the takes: both passes, the Totals and Stages columns
  side by side, every count in full, and the name of the take it was written with. Runs are added to the end. The
  patch writes to the card only as a take's files close, so the log of a test that recorded its own take is written
  seconds after it ends, and the log of a one-pass test waits for the next take. The screen says `saved when a take
  ends` or `saved on the card`. A log not yet written is lost at power-off.
- **The title bar battery shows the cell level**, as the stock title bars do: the same 9 fill widths from the same
  {empty, full} levels by BATTERY TYPE (0x80DAB458), the same smoothing every 0.6 s, blinking when the cells are
  empty, and `USB` on external power (the stock icon shows a USB logo). The terminal is now on the left and the fill
  grows from the right, as in the stock icon; earlier builds drew a full battery the other way round.
- **Fonts with ASCII only.** Characters outside ASCII, which only card file names and GUANO text can have, are left
  out when drawn: `Café` shows as `Caf`.
- **Memory moved.** The snapshot of the last call is in uncached SDRAM at 0x87f5dc00, and the CPU test's state in the
  app's buffers in SDRAM instead of DTCM.

**Memory.**

| | B273 | B275 | Limit |
|---|---|---|---|
| `.text` | 211,734 bytes | 220,622 bytes | |
| `.itcm` | 83,040 bytes | 84,744 bytes | 91,392 bytes |
| `.dtcm` | 152,920 bytes | 150,800 bytes | 156,416 bytes |
| Patch region free | 344 bytes | 10,528 bytes | |

**What to check.** Everything in Step 42's list, then:

1. **CPU test, both passes.** SETTINGS > Tests, CPU test, Synthetic calls on, in record standby with both inputs on.
   Before the start, does the screen say `Tests in record standby, then while recording a test take.`? Start: does it
   run every row, start a take, run every row again, then stop the take? Photograph the `Standby` and `Recording`
   tables, Totals and Stages. Compare PITCH with B273's photos: `dsp`, `lost`, `drop` and `skip%`, mono and stereo.
2. **The log.** Within a few seconds of the take stopping, does the screen say `saved on the card`? On a computer, is
   `CPU_TEST.TXT` in the takes' folder, with both passes and columns that line up? Run the test again: is the second
   log added after the first? Does the test's take play, with its GUANO metadata?
3. **A stopped test.** Tap during the recording pass: does the take stop, and does the log say `Stopped after N of M
   rows.`?
4. **PITCH by ear**, mono and stereo, on standby and while recording, with the Debug info strip on: any clicks or
   dropouts? Do `lost` and `drop` stay at 0? Does a take recorded with PITCH play with no gaps?
5. **Battery.** On cells, does the bat screen's battery show about the same fill as the stock title bar (HOME)? On USB
   power, does it say `USB`?
6. **BAT PLAYBACK.** Does a file whose name has a character outside ASCII show the rest of the name? Do the last
   call's snapshot and playback work as before?

**Risk.** The log is written from the GUANO hook, on the recorder's task, as the location log is, but in several
writes of up to 4 KB where the location log makes one. A failed write leaves the log for the next take. The test
starts and stops takes the way the phone remote does (from B249).

## Step 43 test file: B273's source built for size, to compare CPU (built 2026-11-15, run 2026-11-15)

`work/patch49/#PortaX8_0274.203` (B274, SHA-256 `fa001217…1c7dc62dc9b4e`). The same source as B273, built with
`tools/build.sh --config 'profile.release.opt-level="s"'` instead of `opt-level = 3`. All the checks in
`tools/x8patch.py` pass. It is for one comparison: how much processor time building for size costs. If the cost is
small, the patch region gets room for the features that do not fit now (the phone code kept on the card, the cell
level in BAT DETECTOR's title bar, CPU test results written to the card, 32-bit float over USB).

| | B273 (`opt-level = 3`) | B274 (`"s"`) |
|---|---|---|
| `.text` | 211,734 bytes | 140,140 bytes |
| `.itcm` (of 89.2 KB) | 83,040 bytes | 48,440 bytes |
| Patch region free | 456 bytes | about 106 KB |
| Update file | 25,862,068 bytes | 25,755,756 bytes |

**What to check.** Run each step on B273, then install B274 and run it again in the same state: the same inputs on,
the same rate, the recorder in the same state, Synthetic calls on.

1. **CPU test.** SETTINGS > Tests, CPU test, Start test. Photograph the table when it ends; the line above it names
   the build. Compare `dsp`, `max`, `draw` and `skip%` row by row. Any yellow count (`dry`, `lost`, `drop`) in B274
   that B273 does not have?
2. **CPU test while recording.** The same, with a take running for every row.
3. **USB and a take together.** With a phone recording the X8 over USB at 192 kHz and a take running in BAT DETECTOR,
   Debug info on: do `dsp` and `skip%` stay as without USB, and are `lost` and `drop` 0? Does the phone's file play
   with no gaps? This has not been checked on any build.
4. **By ear.** In B274, do HET, FD and TE sound as in B273, with no clicks or dropouts?

**Result** (test unit, 2026-11-15, CPU test only). Building for size costs too much processor time. Recording, with
Synthetic calls off on both builds, `dsp` rose by 5 to 11 points in every row: HET stereo 38 to 44, FD 48 to 56, FD
with the chime decoders 62 to 70. On standby, with Synthetic calls on, it rose by 3 to 11 points. Most of the rise is
in the analysis (`ana` 25 to 31 recording, 21 to 24 on standby). New problems in B274: PITCH mono loses frames while
recording (252 lost, `skip%` 12 and 21), several rows skip 1 to 3% of the analysis, and PITCH stereo loses far more
than on B273 (up to 1.1 M frames lost and 43k dropped, against 39k and 3k). On B273, PITCH stereo was already the only
row that could not keep up.

Per-package opt-levels don't give B273's ITCM code with a smaller patch. A crate built for size does get smaller
(bat-app at `"s"` saves about 23 KB of `.text`), but the hot processing is in bat-app too, so ITCM changes with it.
Measured sizes (bytes; `.text` does not include `.itcm`):

| Build | `.itcm` | `.text` |
|---|---|---|
| B273, all `3` | 83,040 | 211,734 |
| `3`, with embedded-graphics, u8g2-fonts and guano at `"s"` | 83,040 | 208,598 |
| `3`, with those and bat-app at `"s"` | 63,248 | 188,932 |
| `"s"`, with bat-app, bat-dsp, microfft, libm and chime at `3` | 59,384 | 167,588 |
| `"s"`, with bat-dsp, microfft, libm and chime at `3` | 53,912 | 146,830 |
| B274, all `"s"` | 48,440 | 140,140 |

Only the first two keep the ITCM code the same as B273's, and the second saves only about 3 KB. The others change the
code that runs in ITCM, so they would probably be slower too. B273's `opt-level = 3` stays. Moving bat-app's screens
into a crate of their own, built for size, would keep the ITCM code and save most of that 23 KB.

## Step 42 test file: a code for the phone remote (built 2026-11-15, not yet installed)

`work/patch48/#PortaX8_0273.203` (B273, SHA-256 `3e3b25bc…48647a67339a3`). Includes Step 41 (B272), whose checks
still apply. Install this file in place of any earlier build. All the checks in `tools/x8patch.py` pass, and two
builds give the same file. It builds from the `chime` crate commit that `Cargo.toml` names. Nothing in this step has
run on a unit.

**What changes.**

- **A code for the phone remote.** SETTINGS > Phone has a new `Phone code` switch, off by default: a guard against
  other people's phones, for example where several people use X8s near each other. The first time it is turned on
  after power-on, the X8 makes a 6-digit code and shows it beside the switch, as `493 817`, while the switch is on. The person types it into the
  phone page once. The phone page then sends format version 2, in which each command has a 16-bit check made from the
  code, the command, and the chime's time and UTC offset (SipHash-2-4; [PHONE_REMOTE.md](PHONE_REMOTE.md) has the
  layout and test vectors). The code lasts until power-off, as every setting does.
- **`Phone code` on.** The main screen acts only on a version 2 command whose check is right and whose
  time is later than the last one it acted on. Each refusal is one low note and a notice:
  - a command with no check (version 1, from a phone page without the code): `Phone page needs the X8's code.`
    `Type it, then send again:` `493 817`
  - a check made from another code: `Phone page has a different code.` `Type this code, then send again:` `493 817`
  - a right check with a time no later than the last command acted on, which may be a recording played again:
    `Phone command has an old time.` `Send again. Check phone's clock.`

  Off, everything is as in B272, and version 2 commands are acted on whatever their check.
- **Only an accepted command sets the clock.** With `Phone code` on, a chime that is not an accepted command gives the
  main screen no time and no location. Before, with `Set clock from all chimes` on (the default), any chime after a
  tone set the clock, including a plain AudioMoth chime with no command. PHONE TIME is unchanged: it reads every chime,
  and a Set X8 clock chime sets the clock there in version 1 or version 2, whatever its check.
- **Where the code comes from.** The X8 has no random number generator the patch can use. The app hashes 1 input sample
  in 64 while a bat screen is open, and makes the code from that hash and the sample count when `Phone code` is first
  turned on. With an input on, its noise makes the code different each time. With no input, the code depends only
  on when the switch was turned on.
- **Phone page layout.** The `Phone code` switch is under `Phone remote`, with the code in the page's largest text
  beside the switch while it is on. To make room, the `Phone code` and `Set clock from all chimes` panels
  are 40 px high (the other pages' are 48), the gaps round them are 4 px, and the QR code's modules are 4 px in place
  of 5, so the code is 100 px (about 15 mm) in place of 125. The main screen is unchanged: its title bar says
  `REMOTE` as before, and a refused command's notice gives the code.
- **Start recording can set `Mute while recording`.** The phone's Start recording has an argument, in both format
  versions: 0 leaves the X8's `Mute while recording` switch (SETTINGS > Record) as it is, 1 turns it on and 2 turns it
  off, and then recording starts as before. The switch is set when the X8 is already recording too. B249 to B272
  answer a Start with argument 1 or 2 with `Unknown phone command.` and do not start.
- **What the code does not do.** It keeps out other people's phones and commands by chance. A guessed check is right 1
  time in 65,536, and someone who records a few commands can find the code by trying all 1,000,000. The location in
  a chime is not covered by the check.

**Memory.** The check is SipHash-2-4 because HMAC-SHA1 did not fit: with the RustCrypto `hmac` and `sha1` crates it
took 6,384 bytes, and 3,072 were free at B272. The phone code takes 2,472 bytes, 496 of them the check (the
`siphasher` crate's took 1,088), and Start recording's argument 144. The patch region has 456 bytes left (`.noinit`
ends at 0x818ffe38), ITCM 81.1 of 89.2 KB used,
DTCM 149.3 of 152.8 KB.

**Not built: the code kept on the card.** Keeping the code in a file, so that it lasts over power-off, was measured and
left out.

- *Writing* would use the calls `location::write_log` makes for `BAT_LOCATIONS.CSV` (`FILE_OPEN`, `FILE_WRITE`,
  `FILE_CLOSE`, from the GUANO hook on task 4 as a take's files close), so the code would reach the card only when a
  take ends, in the takes' folder. That costs 296 bytes.
- *Reading* has no path that is known to be safe in BAT DETECTOR. The patch reads files only in BAT PLAYBACK, on the
  reader task, with `CORE_OPEN`, `FILE_READ` and `FILE_CLOSE`, and the reader keeps off the card outside BAT PLAYBACK
  because the stock recorder uses it. The three calls for a 6-byte file cost 240 bytes, before a task to make them
  from.
- Both together took 536 bytes, without keeping the switch's setting, and 456 are left.

**What to check.**

1. **The code.** SETTINGS > Phone, turn `Phone code` on: a 6-digit code beside the switch? Turn it off and on: the
   same code? Power off and on, and turn it on again: another code?
2. **QR code.** Does a phone still read the smaller QR code from 20 cm? This size has not been scanned from an X8.
3. **Right code.** With `Phone code` on, type the code into the phone page. Do Start, Stop, Set X8 clock and a listening mode work as in
   Step 41, with the same beeps?
4. **No code.** With a phone page that has no code: one low note and `Phone page needs the X8's code.`, with the code?
   Does the clock stay as it was?
5. **Wrong code.** Type another code into the phone page: one low note and `Phone page has a different code.`?
6. **Both inputs.** With two inputs on, does one command still give one pair of notes, and no `old time` notice?
7. **Mute from the phone.** With the phone page's choice for muting: does Start recording turn `Mute while recording`
   on, and off, on the Record tab, and are the headphones silent or playing during the take to match?
8. **Off.** With `Phone code` off, as it is after power-on: do commands work with any code, and with none?
9. **CPU.** With Debug info on, are `dsp` and `skip%` as in Step 41? The hash of the input runs until `Phone code`
   is first turned on.

## Step 41 test file: fewer redraws while the backlight is dimmed, and no phantom power question in BAT PLAYBACK (built 2026-11-13, not yet installed)

`work/patch47/#PortaX8_0272.203` (B272, SHA-256 `228a1ec5…35883910ec`). Includes Steps 39 and 40 (B263 and B266), whose
checks still apply. Install this file in place of any earlier build. All the checks in `tools/x8patch.py` pass, and two
builds give the same file. One new hook site (header version 21). B267 and B268 were built on 2026-11-12, and B269
(this step without the `Freeze the screen` switch) B270 (the switch under the name `Keep the screen still`, which
a cold reader took for keeping the screen on) and B271 (this step without the newest cell reading and the arrows) on
2026-11-13; none was installed. B267's screen went black as soon as the stock timer dimmed it, and the owner finds the dimmed screen readable.
B268's went black 90 s after the last input (3 minutes in a take), with a tap that only woke it. The black screen was
dropped on 2026-11-13: the display is an LCD, so black saves nothing at the panel, and the drawing it saved is an
estimated 1 to 3% of battery life, most of which the slower redraw below also saves. The owner's report on B266: quitting
BAT PLAYBACK and opening BAT DETECTOR opened BAT PLAYBACK; BAT PLAYBACK still asked about phantom power; the waterfall
seemed to run with no audio; and a way to save the batteries with the screen was wanted, since POWER SAVE MODE blocks
192 kHz.

**What changes.**

- **Each tile opens at its main screen.** The app kept the last tile's screen, so BAT DETECTOR opened on BAT PLAYBACK's
  file list when BAT PLAYBACK was left on it. This is the cause found in the code; it was not reproduced on a unit.
  Also, after a pop-up the bat screen now reopens only in the app it was opened in.
- **Nothing to hear.** While MANUAL's mix is muted (stopped with REC PAUSE on, or one of MANUAL's pages open under the
  bat screen), the app no longer analyses the silence: the waterfall stands still, the meters fall, and the screen is
  redrawn twice a second, or at once after a touch or button. When the mix comes back, the columns missed show as no
  data. Time expansion, the CPU test, a phone remote beep and a notice on screen keep the app working as before.
- **Fewer redraws while the backlight is dimmed.** GENERAL SETTINGS > BACKLIGHT (OFF, 5, 10, 15, 30 s or ALWAYS) already
  dims the backlight to its lowest level after that time with no touch, button or wheel turn, behind the bat screen too.
  The dimmed screen can still be read, so the bat screen stays on. While the light is dimmed it is redrawn twice a second
  in place of 10 times (5 while recording), which saves most of the processor time shown as `draw` on the bat screen's
  debug lines. The patch never writes the backlight and never blanks the screen.
  - Any touch, button or wheel turn brings the light and the full redraw rate back, and acts as usual. Nothing is kept
    from the app.
  - The patch now restarts the stock BACKLIGHT and AUTO POWER SAVE timers for the wheel turns it takes; before, a turn
    on the bat screen restarted neither.
  - BACKLIGHT at OFF keeps the light dim all the time, so the screen is redrawn twice a second except just after a
    touch, button or wheel turn. At ALWAYS, and during the CPU test, the redraw rate stays as it was.
  - The stock timer runs only with no external power: with a charger, a computer or a phone on USB, it never dims, so
    the redraw rate stays as it was.
  - AUTO POWER SAVE is unchanged (the owner's choice): stopped with no input, the X8 turns off after 30 minutes, also
    while listening with REC PAUSE off and in BAT PLAYBACK. Record standby is never turned off.
  - How the stock timer works, and how the patch could turn the light off itself, is in `work/notes/backlight.md`.
- **A switch for measuring what the drawing costs.** SETTINGS > Tests > `Freeze the screen`, off by default. On, the
  bat screen is redrawn only after a touch, button press or wheel turn, and when the recorder starts, pauses or stops;
  at other times the last picture stays up, so the waterfall and meters stand still. Sound, detection and recording are
  unchanged. The CPU test draws as usual. How much of the battery the backlight and the drawing take is not measured:
  with a USB power meter in line with a supply of 1.5 A or more, BRIGHTNESS LOW against HIGH gives the backlight's share,
  and this switch off against on gives the drawing's share. On USB power the stock timer never dims, so the redraw rate
  with the switch off is the full one.
- **No phantom power question in BAT PLAYBACK.** Opening MANUAL marks its stored inputs with phantom power as pending,
  writes 0 to MANUAL's stored phantom power (`FUN_80dc565c`, through the call at 0x80DC15EA in the app change, system
  message 0xD04 in `FUN_80dbe324`), and then asks. Only YES writes the stored setting back, so in the stock firmware NO
  turns phantom power off for MANUAL until it is turned on again. The patch replaces that call: within 5 s of a tap on
  BAT PLAYBACK, once, it puts MANUAL's four stored bytes back after the call and clears the pending marks. No question
  appears, phantom power stays off, and MANUAL and BAT DETECTOR ask as before. Details in `work/notes/phantom.md`.
- **Debug info.** The strip across the top of the LAUNCHER and app screens has a second line:
  `src 0S | backlight 10 s, dimmed 1 pwm 1 | cells only 1`. `src` is as in Step 40. Then BACKLIGHT, the stock timer's
  dimmed flag, the backlight's PWM value (1 dimmed; 5, 35 or 55 for BRIGHTNESS LOW, MID or HIGH), and whether the timer
  sees the X8 on its cells only (it dims only when this is 1).

- **The cells' level is read fresh.** With a phone on USB and the X8 on its cells, the patch goes back to AUTO when the
  cells run low. It now takes the battery task's newest reading and waits for 100 low readings in a row (about 7 s).
  Before, it acted on one reading of a level that could be about 5 minutes old: see [The cell level task 1 keeps can be
  5 minutes old](#the-cell-level-task-1-keeps-can-be-5-minutes-old-found-2026-11-13).
- **An arrow on the buttons that open a screen.** `CPU test` (Tests) and `Phone time` (Phone) have an arrow at the
  right, so they read as buttons beside the switch panels.

**Memory.** The patch region has 3.0 KB left (`.noinit` ends at 0x818ff400).

**What to check.** Turn on Debug info for the strip.

1. **BAT PLAYBACK.** With phantom power on for an input in MANUAL, tap BAT PLAYBACK: no phantom power question? Hold
   HOME, then tap BAT DETECTOR: the bat detector's main screen, not the file list, and the phantom power question.
2. Hold HOME and open MANUAL: the phantom power question, and YES turns phantom power on.
3. **Nothing to hear.** In BAT DETECTOR, stopped with REC PAUSE on: "Press REC once to listen", and the waterfall
   still. Press REC once: the waterfall moves within half a second.
4. **Dimmed screen.** On batteries only, set BACKLIGHT to 10 s. Open BAT DETECTOR and press REC once. Touch nothing: at
   10 s the light dims, and the waterfall moves in steps twice a second. Is the sound unchanged? Tap a mode button: the
   light comes back, the mode changes, and the waterfall is smooth again. Wait for the dim again, then turn the wheel: the
   light comes back and the tuning changes.
5. While recording with the light dimmed: the recording time still counts every second, and with Debug info on, `draw`
   is lower than before the dim. Do `lost`, `drop` and `skip%` stay at 0? A redraw at this rate no longer waits for
   waiting input to clear.
6. With BACKLIGHT at ALWAYS: the waterfall never slows.
7. **On a phone.** With a phone on USB and the X8 on its cells (`src 0S`, Step 40): what does the strip show for
   `cells only`, and does the screen dim? If it reads 1 and the screen dims, nothing more is needed. If it reads 0, the
   stock timer never dims in this case; `work/notes/backlight-usb.md` (2026-11-13) has the firmware reading and the
   smallest change that would make it dim (not built).
8. **Freeze the screen.** In SETTINGS > Tests, turn it on and tap Done: the main screen appears and the waterfall
   stands still, with the sound unchanged. Tap a mode button: the screen is redrawn once, with the new mode. Press REC:
   the recording bar appears. With Debug info on, `draw` is near 0 after the next touch. Turn the switch off: the
   waterfall moves again.
9. **Power, if a USB power meter is to hand.** On a supply of 1.5 A or more, in record standby on the bat screen, note
   the meter's reading with BRIGHTNESS at LOW and at HIGH, then with `Freeze the screen` off and on.
10. **Step 40 again.** Its checks 2 and 3 (a phone on USB, good cells) pass as before: the X8 stays on its cells with no
    question. If a set of nearly flat cells is to hand: the strip changes from `src 0S` to `src 1G` and the stock
    question appears about 7 s after the cells fall to the Battery Empty level, with no power cut.

## Step 40 test file: the cells take over from a weak USB supply (built 2026-11-11, not yet installed)

`work/patch42/#PortaX8_0266.203` (B266, SHA-256 `a0715eaf…a4070a4817`). Includes Step 39 (B263). Install this file in
place of any earlier build. All the checks in `tools/x8patch.py` pass on this file, and two builds give the same file.
No new stock hook site (header version 20). The design is in [USB power and POWER SAVE
MODE](#usb-power-and-power-save-mode-2026-11-11). B264 and B265 were built the same day and never installed: B264's way
back to AUTO could leave the X8 drawing full power from a phone with no question, and B265 had no switch.

**What changes.** With POWER SOURCE SELECT at AUTO, a USB supply that advertises less than 1.5 A (most phones) no longer
brings up "Is the AC adapter 1.5A or more?" when the cells are good: the X8 sets POWER SOURCE SELECT to BATTERY and runs
from its cells, with no POWER SAVE MODE, so 96 and 192 kHz and phantom power stay available. GENERAL SETTINGS >
POWER/DISPLAY shows BATTERY while this lasts. When the cells fall to the stock Battery Empty level, the setting goes back
to AUTO and the stock question appears; until the X8 is turned off, the patch then leaves weak supplies to the stock
question.

**The switch.** SETTINGS > Record ends with a new panel, `Run from batteries on weak USB`, on at every start, like the other
settings. Its line says what the current setting does: on, "The X8 runs on its batteries, unless they are low"; off, "A
USB supply under 1.5 A can turn on POWER SAVE MODE". Turned off while the patch has the X8 on its cells, it sets AUTO again, and the
stock question appears. The panel is on BAT DETECTOR's and BAT PLAYBACK's settings. The patch's copy of the switch
starts on, so it applies before the bat screen is first opened.

**Debug info.** The strip across the top of the LAUNCHER and app screens ends with `src` and two characters: POWER SOURCE
SELECT (0 BATTERY, 1 AUTO), then what the patch has done since the start: `-` nothing, `S` it set BATTERY for a weak
supply, `G` it went back to AUTO when the cells failed.

**Memory.** The patch region has 7.6 KB left (`.noinit` ends at 0x818fe1a8).

**What to check.** Before starting, turn POWER SAVE MODE off in GENERAL SETTINGS > POWER/DISPLAY: it is a saved setting,
and an earlier No to the question leaves it on, which still blocks 96 and 192 kHz. Turn on Debug info to see `src` on
the strip. If anything goes wrong the X8 may lose power; the stock start-up sets AUTO again.

1. **No cells first.** Take the cells out, set POWER SOURCE SELECT to AUTO, and connect a phone (or a computer port that
   gives 500 mA). The stock question must appear, as on B263. If the X8 loses power instead, the battery reading follows
   the USB rail: stop and report it.
2. **Good cells.** Put in fresh cells, AUTO, and connect the phone with the LAUNCHER or an app screen up. Does the X8 keep
   running with no question? Does the strip show `src 0S`, and POWER/DISPLAY BATTERY? Is POWER SAVE MODE still off?
3. Unplug the phone and plug it in again: still no question, still BATTERY?
4. Turn the X8 on with the phone already connected: does the question appear before the LAUNCHER (a sign the event came
   before the patch's hook was in place), or not at all?
5. Power off and on again: is POWER SOURCE SELECT back at AUTO?
6. **The switch.** With step 2's setup (`src 0S`), turn off SETTINGS > Record > Run from batteries on weak USB. Within a few
   seconds the question should appear and the strip show `src 1-` (AUTO). Answer Yes or No as you like, then power off.
7. **A strong supply.** With AUTO, connect a 1.5 A charger: the X8 should use USB power and show no question, as stock.
8. With step 2's setup, record 192 kHz over USB from a phone or computer (Step 39's checks).

## Step 39 test file: 192 kHz stereo over USB (built 2026-11-11, not yet installed)

`work/patch39/#PortaX8_0263.203` (B263, SHA-256 `98b24f1c…f0cea63897a0a1bd3`). Includes Step 38 (B261). Install this file in
place of any earlier build. All the checks in `tools/x8patch.py` pass on this file, and two builds give the same file.
Header version 20: two new call hooks, and a new kind of change, `movs` immediates with fixed values. B262 was built the
same day and never installed: it changed the packet sizes in the descriptor data, which the stock code overwrites at
each bus reset (see "Endpoint sizes at bus reset" in the design section). The design is in [192 kHz stereo over
USB](#192-khz-stereo-over-usb-2026-11-11).

**What changes.** With the X8 at 192 kHz, a computer or phone can record INPUT 3 (left) and INPUT 4 (right) over USB at
192 kHz, 24-bit, by choosing the 2-channel alternate setting. The 8-channel alternate settings still work at 44.1 to 96 kHz,
as before. In every app, at every rate, nothing else changes.

| Change | Where |
|---|---|
| The rate list gains 192 kHz | `usb_init_hook`, on the USB task's call to the class init (`bl` at 0x80DC70A0). It changes nothing unless all three class callback words hold 0x14EF1 and the third sub-range holds the stock bytes; then it replaces the three words and widens the sub-range. |
| Packet sizes for 25 frames | Three `movs r5` immediates in `FUN_80df4a24`: 78 to 150 (interface 2 alt 2 and interface 3 alt 1) and 104 to 200 (interface 3 alt 2). These apply in every mode, update mode included. |
| No 8-channel alternate setting above 96 kHz | `usb_alt_hook`, on the `bl` at 0x80DC6FD8: passes alternate setting 0 to the stock handler instead of 1 or 3 when the host's rate is above 96 kHz |
| No rate above 96 kHz with 8 channels | The class callback wrapper: a SET CUR of a rate above 96 kHz while interface 2's last alternate setting (0x81918B48 + 0x2F9) is 1 or 3 becomes 96 kHz |
| Last check | The class callback wrapper: above 96 kHz, when a packet has been sent and the next one would be more than 416 bytes, it returns without calling the stock code, so that stream stops. At 96 kHz and below the stock code runs as before. |
| Audio for the host | `usb::on_block`, inlined in the audio hook at rate class 2: calls `FUN_00014aa2(4)` for the rate feedback every block. With interface 2 at alternate setting 2 it calls `usb::feed` (SDRAM), which writes the block's 4 frames of INPUT 3 and 4 (high-gain words 0 and 6) into the ring at 0x20000254 and sets the write offset |

Notes:

- The audio is the high-gain path without the dual-gain merge, so loud sound clips sooner than in a take.
- The audio goes to USB whenever the X8 is at 192 kHz, also outside record standby. At 44.1 to 96 kHz the stock routine
  still decides, as before.
- After the host starts the stream, or after a rate change, the rate feedback can take a few seconds to settle. Until then
  the stock code sends silence.
- The Debug info strip does not show the USB state yet.
- Oversample's USB plugin needed the changes listed under [Oversample](#oversample); they are in Oversample commit `b2bf6a1`
  (not pushed, not yet run on a phone).

**Memory.** The patch region has 8.6 KB left (`.noinit` ends at 0x818fdd68). ITCM and DTCM are as in B261.

**What to check.** A Linux computer needs no new software for steps 3 to 6. In the commands, `X8` stands for the card name
that `arecord -l` shows for the Portacapture X8. The rate feedback counts over about 8 s, so expect silence for up to 8 s
after the stream starts or the rate changes, and judge each file after the first 10 s.

1. Normal use: the X8 starts, BAT DETECTOR opens, and a take records as on B261.
2. The CPU test, as on B261: is `hook` the same as on B261, with USB not connected? The audio hook now calls
   `FUN_00014aa2` every block at 192 kHz.
3. With a card in and BAT DETECTOR open (192 kHz), connect USB. Does `arecord -l` list the X8?
4. Run `arecord -D hw:CARD=X8 -c 2 -r 192000 -f S24_3LE -d 30 usb192.wav` and jingle keys near the mic on INPUT 3. Does
   the file have sound above 48 kHz in Oversample after the first 10 s? If it stays silent, press REC once (record
   standby) and try again: the manual says that with a card in, audio goes to USB only from record standby, and the code
   for that has not been found.
5. With no card in, connect USB and run the same command. Does the X8 switch itself to 192 kHz, and does the file have sound?
6. The guard: `arecord -D hw:CARD=X8 -c 8 -r 192000 -f S24_3LE -d 5 guard.wav`. Linux usually sets the rate before the
   alternate setting, so expect an I/O error, silence, or 8 channels recorded at 96 kHz; all three are a pass. The X8
   must keep running normally afterwards. Then `-c 8 -r 96000` should record as on stock firmware.
7. On a phone with an Oversample build from commit `b2bf6a1` or later: set GENERAL SETTINGS > POWER/DISPLAY > POWER SOURCE
   SELECT to BATTERY first, set Oversample's sample rate to Auto or 192k, and choose Stereo.

## Step 38 test file: PITCH cheaper again, and Mute while recording (built 2026-11-10, not yet installed)

`work/patch37/#PortaX8_0261.203` (B261, SHA-256 `f5abf66d…b39a755f6b`). Includes steps 11 to 36 (not Step 37's build
setting: B261 is built at `opt-level = 3`). Install this file in place of any earlier build. All the checks in
`tools/x8patch.py` pass on this file. No new stock hook site (header version 19).

**Mute while recording.** A new switch on the Record page, off by default: "Mute while recording". When it is on, the
headphones fade out over 20 ms when a take starts recording and fade back in when it stops or pauses. Record standby and a
paused take are heard as before. While the headphones are silent, the listening mode, TE and Auto volume do not run, which
saves their CPU (PITCH's too), and phone remote beeps are silent. The red recording bar shows MUTED. BAT DETECTOR only. The CPU
test plays every mode whatever the switch says.

**PITCH cheaper.** The pitch shifter (`bat_dsp::pitch_shift`) has its own radix-4 FFTs that read the input in the order the
transform needs, applies the Hann window in the spectrum, finds peaks without branches, takes one square root per peak instead
of calling `libm`'s software `sqrtf` and `floorf`, and analyses a frame every 288 samples instead of 256 (11% fewer frames).

| On a PC, ms per second of 192 kHz audio, no SIMD | B259 | B261 |
|---|---|---|
| Pitch shifter, white noise | 10.3 | 6.1 |
| FD, for comparison | 4.1 | 4.1 |

About 18 of the 41 points saved on the PC come from removing branches and divisions, which cost a PC much more than the X8's
in-order core, so the X8 should gain less. Estimate: PITCH mono's own cost from 34 to about 20 to 26 points in record standby,
and from 44 to about 26 to 34 while recording. The hop of 288 does not divide the 1,024-sample frame, so the level of noise
rises and falls 667 times a second, by 0.25 dB at factor 10 (0.6 dB at factor 4); tones are not affected. In
`pitch_shift::measurements`, steady tones measure the same or slightly better; the chirps' level changes by up to 0.5 dB and
their ripple by up to 2 dB, some up and some down; 200 FM calls at factor 10 come out 0.1 dB quieter on average. PITCH stays hidden on the mode buttons until the CPU test shows it keeps up.

**Memory.** The most-called drawing helpers are no longer inlined (none run in ITCM), which made room for the switch.

| Item | B259 | B261 | Limit |
|---|---|---|---|
| ITCM | 76.8 KB | 80.5 KB | 89.2 KB |
| DTCM | 149.2 KB | 149.3 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818ff8b8 | ends at 0x818fd7b0 | 0x81900000 |

The patch region has 10.3 KB left.

**What to check.**

1. Run the CPU test the same two ways as on B258 and B260 (recording with the synthetic calls off; record standby with them
   on). For PITCH mono: `dsp`, `skip%` and `lost`. If it keeps up while recording, the next build can show PITCH in mono.
2. In BAT DETECTOR, turn on SETTINGS > Record > Mute while recording. Start a take: do the headphones go silent, with MUTED in
   the recording bar? Pause, then stop: does the sound come back each time, without a click?
3. With the switch on, record a take with headphones on loud near the mics: is the headphone sound gone from the take?
4. **Phone remote reading a chime while recording.** The CPU test's decoder rows have no chime in them, and on the PC the
   decoders cost 2.5 times as much while reading one (see Phone remote, Reading a chime). With two inputs on, FD, Auto volume on,
   Phone remote on and Debug info on, start a take, then press Stop recording on the phone page. Note `dsp` and `lost` just
   before the press and while the chime plays. Does `lost` stay 0, and does the take stop?

## Step 37 test file: the patch built for size, to measure its processor cost (built 2026-11-10, installed 2026-11-10)

**Result.** Too slow to keep: while recording, `dsp` is 6 to 12 points higher than B258's and HET, COMB and FD skip 1 to
4% of their input with Auto volume on or the chime decoders running. Details in
[Processing headroom](HARDWARE.md#processing-headroom-measured). The logo screen and update mode work (Step 36).

`work/patch36/#PortaX8_0260.203` (B260, SHA-256 `028d18fa…136d5613`). The same source as B259 (steps 11 to 36, including
B259's logo screen), built with `opt-level = "s"` instead of 3:

```bash
CARGO_TARGET_DIR=work/target-s tools/build.sh --config 'profile.release.opt-level="s"'
```

`Cargo.toml` still says 3, so this is a test build: it is not on the patcher page. All the checks in `tools/x8patch.py`
pass on this file.

**Why.** The patch region had 1.8 KB left at B259. Built for size, the patch's code outside ITCM is 138.8 KB instead of
211.6 KB and its code in ITCM 46.1 KB instead of 78.7 KB (see "Ways to make more room" in
[FIRMWARE.md](FIRMWARE.md#where-the-patch-lives)). The hot code is still in ITCM: the only function that ITCM code calls in
SDRAM and B259 does not is `BatApp::playback_slowing`. What the DSP code built for size costs in processor time can only be
measured on the unit.

| Item | B259 | B260 | Limit |
|---|---|---|---|
| ITCM | 76.8 KB | 45.0 KB | 89.2 KB |
| DTCM | 149.2 KB | 149.2 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818ff8b8 | ends at 0x818e5e60 | 0x81900000 |

The patch region has 106.9 KB left.

**What to check.**

1. If B259 has not been installed yet, check the logo screen as in Step 36 first: if the unit does not reach the LAUNCHER,
   the logo change is the cause, not the build setting.
2. Run the CPU test twice, as on B258: recording with the synthetic calls off, and in record standby with them on. Photograph
   the Totals and Stages views. B258's results are in
   [Processing headroom](HARDWARE.md#processing-headroom-measured).
3. Use BAT DETECTOR and BAT PLAYBACK for a minute each: does the screen still draw smoothly?

## Step 36 test file: TASCAM's logo screen back, with a bigger bat and "Oversample Edition" below (built 2026-11-10, logo checked on the unit)

**Result.** On the unit, the logo screen shows TASCAM's logo, "Portacapture X8", the bat and "Oversample Edition", and the
X8 starts normally, and UPDATE MODE still shows when HOME and REC are held at power-on. Checked on B260, which has the
same logo screen change built for size (Step 37).

`work/patch35/#PortaX8_0259.203` (B259, SHA-256 `6162c7a6…10b4e188`). Includes steps 11 to 35. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. Header version 19: three new header fields for
the logo screen, and four new changes to stock code in the screen's constructor.

**Result of B257.** The bat and "Oversample Edition" showed on the logo screen in place of TASCAM's logo and "Portacapture
X8". The owner asked for TASCAM's logo and "Portacapture X8" to stay, with the bat 2 or 3 times bigger.

**On screen.** At start-up and power-off: TASCAM's logo, "Portacapture X8", the bat (42 pixels high, twice B257's), and
"Oversample Edition" at the same 20-pixel size as in B257. The group is centred where the stock group was.

**How it works.** The screen's lower item gets a new image from the patch, which reuses the stock pixels of "Portacapture X8"
and adds the bat and the text. TASCAM's pixels and "Portacapture X8"'s pixels are no longer overwritten. See [The logo
screen](#the-logo-screen-2026-11-10), "The change" and "Risk": unlike B257's, this change can stop the unit starting if the
new image is wrong.

| Item | B258 | B259 | Limit |
|---|---|---|---|
| ITCM | 76.8 KB | 76.8 KB | 89.2 KB |
| DTCM | 149.2 KB | 149.2 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818fe178 | ends at 0x818ff8b8 | 0x81900000 |

The patch region has 1.8 KB left.

**What to check.**

1. Start-up: TASCAM's logo, "Portacapture X8", the bat and "Oversample Edition". Does the unit reach the LAUNCHER as before?
2. Power-off: the same screen, with POWER OFF below "Oversample Edition" and clear of it.
3. Update mode (HOME and REC at power-on): does UPDATE MODE still show? Does the logo screen show first?

## Step 35 test file: file information in BAT PLAYBACK (built 2026-11-10, installed)

**Result.** Installed. The CPU test on B258 is in [Processing headroom](HARDWARE.md#processing-headroom-measured): every mode
but PITCH keeps up while recording, and PITCH mono now skips 4 to 7% of its input while recording. The logo screen showed the
bat and "Oversample Edition" (see [Step 36](#step-36-test-file-tascams-logo-screen-back-with-a-bigger-bat-and-oversample-edition-below-built-2026-11-10-logo-checked-on-the-unit)).

`work/patch34/#PortaX8_0258.203` (B258, SHA-256 `723ac97a…765f26c9`). Includes steps 11 to 34. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

The owner asked whether BAT PLAYBACK could open BROWSE's file menu on a long press, and whether FILE INFORMATION could get a
GUANO page. Both were read in V2.03 and found impractical ([BROWSE's order, its file menu and FILE
INFORMATION](#browses-order-its-file-menu-and-file-information-2026-11-10)), so the bat player has its own view.

**On screen.** Hold a row of the list for 0.6 s, or tap the circled **i** in the title bar for the file playing, to open
FILE INFORMATION:

- the name (up to 3 lines), folder, date, size, length, sample rate, channels and bit depth;
- **XRI**: the fields the X8 writes into the `bext` chunk's CodingHistory (maker, model, firmware, source, input gain, level,
  auto level), one row per input;
- **GUANO**: the fields of a `guan` chunk before or after the audio (all but `GUANO|Version`), with long values on further
  rows.

A file with neither says "No XRI in this file" and "No GUANO in this file". Drag or turn the wheel to scroll. Back (or HOME)
returns to the list or the player. From the list, **Play** (or PLAY) plays the file from the start, as a tap on its row does.
Lifting the finger after a long press does not also choose the row. Files that can't be played open too, with the reason.

![FILE INFORMATION for an X8 take, with made-up XRI and GUANO](screens/file-info.png)

**How it works.**

- The app asks with `Request::Details`. The DSP task posts it on `DETAILS_COMMANDS`; the reader opens the file (or uses the
  playing file's handle, then seeks it back to where its reads had got to), reads the header as for the list, and 16 KB from
  the sector where the audio ends. `card::details_texts` copies the CodingHistory (up to 512 bytes) and the `guan` text,
  cut at a line end to fit 4 KB, to `spare::DETAILS_FOUND`, and the reader posts `Event::Details` with the two lengths. The DSP
  task copies them into the app's own 4 KB. The view parses the texts as it draws (`player::xri_fields`, `guano::fields`).
- The long press is timed in `apply_touches`: the touch poll reports only changes, so on every pass a finger that has been
  down for `bat_app::LONG_PRESS_MS` without moving more than 8 px calls `BatApp::hold`, once.
- **Memory.** The patch region had 0.8 KB left. Every `{:.1}`-style float format on screen pulled in the core library's float
  printing (about 19 KB of code); `screen::Fixed` now writes those numbers from integers, which gave back 25 KB. The three
  new buffers (tail 16 KB, found 4 KB, the app's copy 4 KB) fill the free uncached SDRAM at 0x87f92000 to 0x87f97fff. DTCM
  grew by 32 bytes.

| Item | B257 | B258 | Limit |
|---|---|---|---|
| ITCM | 76.7 KB | 76.8 KB | 89.2 KB |
| DTCM | 149.1 KB | 149.2 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818ffcd0 | ends at 0x818fe178 | 0x81900000 |

The patch region has 7.6 KB left.

**Not known until it runs on the unit:** whether seeking the playing file's handle to its start and its tail, then back to
where the ring's reads had got to, leaves the sound playing without a gap; the cost of drawing the view, which measures every
character of the GUANO text on every frame; and whether 0.6 s feels right.

**What to check.**

1. BAT PLAYBACK: hold a row of the list. Does FILE INFORMATION open, and does lifting the finger leave the file unplayed?
2. For an X8 take, are the XRI rows right (compare with BROWSE's FILE INFORMATION, XRI page)? For a take recorded in BAT
   DETECTOR with GUANO on, are its GUANO fields listed?
3. For a file from another recorder (an AudioMoth or a Xeno-canto download), are its GUANO fields listed, or "No GUANO in
   this file"?
4. While a file plays, tap the **i**: does it keep playing without a gap, and does Back return to the player?
5. Drag the list without holding still: it scrolls and opens nothing.
6. With a file playing, open the view for a file with a long GUANO Note and note `draw` on the debug line.
7. Hold HOME on FILE INFORMATION, then open BAT PLAYBACK again: does it open on the list or the player, not on the view?

## Step 34 test file: phone commands for the clock and listening mode, a Phone tab with a QR code, BROWSE's order, the logo screen (built 2026-11-10, install not recorded)

`work/patch33/#PortaX8_0257.203` (B257, SHA-256 `79c4e79e…a0c803882`). Includes steps 11 to 33. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18). The
chime crate is pinned to Oversample commit 31dd8e3.

**Phone remote.** Two new commands, in format version 1 ([PHONE_REMOTE.md](PHONE_REMOTE.md)): 3 sets the clock to the
chime's time, and 4 picks a listening mode (argument 1 HET, 2 COMB, 3 FD, 4 TE, 5 PITCH, 6 1:1). The phone page
([remote.oversample.com](https://remote.oversample.com/#x8)) now has Set X8 clock as its main button, the five listening
modes the X8 offers, and plays each command once. The X8 sets its clock from a set clock chime whatever the switch below
the remote panel says; that switch, renamed "Set clock from all chimes", now covers only start, stop and mode chimes. A set
clock chime also works on the PHONE TIME screen, with Phone remote on or off. The app changes the mode itself, as the mode
buttons do; PITCH, hidden on the X8, gets one low note and "Phone asked for PITCH. / The X8 is too slow for it." Set clock
and mode changes beep one high note. A set clock during a take beeps when the chime is read, says "Phone: clock will be set
/ when recording stops.", and the clock is set after the take as before. The host's remote code now gets only start and
stop (`RecorderCommand`).

**Phone tab.** SETTINGS has four tabs: Listen, Record, Phone, Tests. Phone holds the phone remote panel and its clock switch
(moved from Record), the Phone time button (moved from Tests), and a QR code for `https://remote.oversample.com/#x8` with
the address beside it. In BAT PLAYBACK, where the phone remote is off, the code and Phone time start at the top of the page. The code is version 2, level M, 5 px a module on a white card with a 3-module margin; it is stored as
bits in `crates/bat-app/src/qr.rs`, and the tests rebuild it with a QR encoder and read it back from the drawn screen.

**BAT PLAYBACK's order.** The list follows BROWSE: in each folder, its folders first, then its files, each by name compared
as UTF-16 code units, so capitals come before small letters. As one list, the files of a folder's folders come before the
folder's own files. The heading says "in BROWSE order". With no file chosen, the newest file is highlighted. Read in V2.03:
BROWSE builds its list in `FUN_80dd04c4` and sorts each folder's children with `FUN_80df469c` (an unstable quicksort) and
the comparator at 0x80dd0d40: the type word (1 folder, 1000 file), then `FUN_80de2584`, a plain wcscmp. There is no sort
setting.

**Logo screen.** The bat and "Oversample Edition" in place of TASCAM's logo at start-up and power-off, from
[The logo screen](#the-logo-screen-2026-11-10). This is its first build.

| Item | B256 | B257 | Limit |
|---|---|---|---|
| ITCM | 76.4 KB | 76.7 KB | 89.2 KB |
| DTCM | 149.1 KB | 149.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818fda70 | ends at 0x818ffcd0 | 0x81900000 |

The patch's memory has 0.8 KB left before 0x81900000. The next feature that adds code or state needs room found first.

**What to check.**

1. Start-up and power-off: the logo screen shows the bat and "Oversample Edition".
2. SETTINGS, Phone tab: scan the QR code with a phone. Does it open remote.oversample.com on the Tascam X8 tab?
3. With Phone remote on and BAT DETECTOR open, press Set X8 clock on the phone: one high note, "Phone: clock set", and the
   clock right in GENERAL SETTINGS. Then during a take: "Phone: clock will be set / when recording stops.", set after STOP.
4. Press each listening mode on the phone: one high note, the mode button changes, "Phone: listening mode COMB".
5. Start recording and Stop recording still work, each pressed once.
6. On the PHONE TIME screen with Phone remote off, press Set X8 clock on the phone: is the clock set?
7. BAT PLAYBACK: is the list in the same order as BROWSE, and is the newest file highlighted?

## Step 33 test file: TE in BAT PLAYBACK slows the whole file (built 2026-11-09, not yet installed)

`work/patch32/#PortaX8_0256.203` (B256, SHA-256 `2b58eb61…e2193cee8`). Includes steps 11 to 32. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

The owner asked for a "real" TE in BAT PLAYBACK: the file played slower, for example 8 times, rather than TE's capture of
half a second after each call. With a file there is no buffer to fill, so the whole file can play slowed, with no gaps.

**On screen.** In BAT PLAYBACK, TE plays the file slowed by its factor (5, 8, 10, 16, 20 or 32, chosen with the wheel as
before; 10 at start-up). "Slower by 10x" stays; the live TE status ("Waiting for a call") is not shown. The waterfall, the
detector and the last-call panel show the file at its real speed and real frequencies, and scroll in file time, so they move
that many times slower. The time and seek bar count file time. A stereo file plays in stereo when Listen to is Both. MARK
does not start a capture. BAT DETECTOR's TE is unchanged.

**How it works.** Slowing a file N times is the same as converting it to a rate N times higher and playing that at 192 kHz,
so the DSP task sets the resampler to `sample_rate` into `192 kHz x N` (`BatApp::playback_slowing`). The app hears that input
as it is (TE then works like 1:1) and analyses every Nth sample, which is the file at its real speed at 192 kHz. Changing the
factor, or choosing TE or another mode while a file is open, opens the file again at the place reached (`Player::reopen`).
`process_chunk` is split into `take_input` (meters, decoders, analysis) and `make_output` (the modes, volume, fades); the
linker script keeps both in ITCM.

For files above 192 kHz, sound in the file above 96 kHz folds back into the waterfall in TE, since every Nth sample is
taken without a filter first; what is heard is not affected. The resampler's cost in TE is that of a 32-tap conversion for
every file (a 192 kHz file otherwise plays with no conversion).

| Item | B255 | B256 | Limit |
|---|---|---|---|
| ITCM | 81.6 KB | 76.4 KB | 89.2 KB |
| DTCM | 149.1 KB | 149.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818febf0 | ends at 0x818fda70 | 0x81900000 |

ITCM is smaller because the app's `process` was one function with much of its code in it twice; the parts are now separate.

**What to check.**

1. Play a 192 kHz take in BAT PLAYBACK and choose TE: is it heard slowed (10x at first), without gaps? Turn the wheel: does
   the factor change, and does playing carry on from the same place?
2. Do the waterfall and the last-call panel show calls at their real frequencies, scrolling slowly?
3. Note `dsp` on the debug line in TE, for a 192 kHz file and a 384 kHz one.
4. Switch from TE to HET and back while playing: does it carry on from the same place?

## Step 32 test file: BAT PLAYBACK lists any folder at the top of the card (built 2026-11-09, not yet installed)

`work/patch31/#PortaX8_0255.203` (B255, SHA-256 `de8ee0e4…31188131b`). Includes steps 11 to 31. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

**Result of B254.** The player works. But with WAV files above 192 kHz in `C:\SOUND`, the stock firmware shows a
"Non-Supported" dialog (CLOSE, OK) over the LAUNCHER each time. The owner asked for BAT PLAYBACK to play WAV files from other
folders, with SOUND as the default, so files the stock firmware can't play can be kept out of SOUND.

**On screen.** The list's Back button is narrower, and beside it a button names the folder listed ("Folder: SOUND"). It opens
a list of the folders at the top of the card: SOUND first ("Where the X8 saves its recordings"), then the rest in alphabetical
order, with the folder listed now marked by a triangle. Tap a folder, or turn the wheel to it and press PLAY, to list the WAV
files in it and two levels of its folders. HOME or Back returns to the list of recordings. Choosing another folder stops the
file playing. The choice lasts until the X8 is turned off.

**How it works.** The DSP task posts the folder's name with each request to list files (`SCAN_COMMANDS`, a mailbox of 11 words),
and the reader lists `C:\<name>` in place of `C:\SOUND`. A second request (`FOLDER_REQUESTS`) has the reader list `C:\` and
send back each folder that is not hidden, a system folder or one starting with `.` (macOS makes those), with a name of 40
characters at most. A scan in progress carries on after that listing. Folders hold up to 24 names; WAV files at the top of the
card itself are not listed.

| Item | B254 | B255 | Limit |
|---|---|---|---|
| ITCM | 81.9 KB | 81.6 KB | 89.2 KB |
| DTCM | 148.1 KB | 149.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818fd060 | ends at 0x818febf0 | 0x81900000 |

**Not known until it runs on the unit:** whether `C:\` is the path the folder functions take for the top of the card (the
firmware's file system code has the string `C:\` beside its other functions, which suggests so). If it is wrong, the folder
list says "Couldn't read the SD card" and the default SOUND list still works.

**What to check.**

1. Make a folder such as `BATS` at the top of the card and move the files above 192 kHz into it from SOUND. Does the
   "Non-Supported" dialog stop?
2. In BAT PLAYBACK, tap **Folder: SOUND**. Are the card's folders listed, SOUND first? Are system folders left out?
3. Choose `BATS`: are its files listed, and do they play? Choose SOUND again: are the X8's takes back?
4. Leave BAT PLAYBACK and come back: is the folder chosen still listed?

## Step 31 test file: BAT PLAYBACK plays files from the card itself (built 2026-11-09, installed)

`work/patch30/#PortaX8_0254.203` (B254, SHA-256 `b721bb30…ef148b028`). Includes steps 11 to 30. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

BAT PLAYBACK no longer uses MANUAL's player. It lists the recordings on the card, reads the chosen WAV file in its own task, and
plays it through the bat screen's modes. The owner chose: replace the old BAT PLAYBACK; convert other sample rates to 192 kHz so
files play at their real speed; list `C:\SOUND` and its folders; a short HOME press opens the list; REC does nothing in BAT
PLAYBACK; a file stops at its end.

**On screen.**

- **The list** (a short HOME press, PLAY with no file chosen, or a tap on the title, which ends in a small downward arrow): one
  row per WAV file, newest first, with the name and length, then the date and time, the folder, the sample rate and mono or
  stereo. Tap a row or press PLAY on the highlighted row (the wheel moves the highlight) to play it. Drag to scroll; a row is
  chosen when the finger lifts without moving. Rows that can't be played are dimmer, with "Can't play:" and a reason. Back
  returns to the player.
- **The player bar**, in the status bar's place: play or pause, the time played, a seek bar (tap or slide; the file moves when the
  finger lifts) and the length. The title is the file's name.
- **The rate warning** now asks for the X8 itself to be set to 192kHz, with the same steps as BAT DETECTOR.
- Opening BAT PLAYBACK again reads the card again, so takes recorded since appear; the chosen file keeps its place if it is
  still there.

**How it works.** `crates/x8-patch/src/patch/reader.rs` and `playback.rs`; the list and transport are in
`crates/bat-app/src/player.rs`; WAV parsing and the resampler are `bat_dsp::wav` and `bat_dsp::resample`.

- **The reader task** (priority 12, between the stock file tasks 6 and 20 at 8 and 10 and the DSP task at 16) does all card
  access, only while BAT PLAYBACK is open, with the core open and folder functions and absolute UTF-16 paths ("Reading files
  from the card"). It lists `C:\SOUND` and two levels of folders, one folder handle at a time, then reads each file's header
  (8 KB, or 32 KB if the audio starts later), then streams the chosen file into a 416 KB ring in 32 KB reads. It checks for a
  new command before every read.
- **The DSP task** drains the input ring, passes the app's requests to the reader and the reader's results to the app, and
  while playing copies bytes from the ring, decodes them, converts the rate (`Resampler`, 32 to 64 taps), and runs the app on
  the 192 kHz result. While paused it keeps the output topped up with silence.
- **Leaving** the bat screen waits up to 200 ms for the reader to close the file, so the stock firmware never uses the card
  while the reader is mid-read. A wait that runs out is counted on the debug line (`wait`).
- **Memory.** The new tables and buffers are in uncached SDRAM from 0x87f60000 (list 48 KB, the reader's file table 52 KB,
  events 24 KB, header 32 KB, read ring 416 KB); the reader's stack (10 KB) is in DTCM. To make room in the patch region, task
  1's patch stack (40 KB) moved to that uncached SDRAM too. The MPU table at 0x80e01404 maps 0x80000000 to 0x88000000 as
  Normal, non-cacheable memory (region 4: TEX 1, C 0, B 0), so unaligned accesses there are allowed; regions 5 to 9 make the
  lower parts cacheable. The resampler's kernel tables use 64 points per frame instead of 128 (10.5 KB instead of 21 KB; the
  measured worst residual stays about 74 dB down).
- The old BAT PLAYBACK code (reading the stock player's output block in the audio hook, PLAY and HOME passed to MANUAL's
  player) is removed.

| Item | B253 | B254 | Limit |
|---|---|---|---|
| ITCM | 80.8 KB | 81.9 KB | 89.2 KB |
| DTCM | 135.1 KB | 148.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818f99e8 | ends at 0x818fd060 | 0x81900000 |

**Not known until it runs on the unit:** the CPU cost of converting rates (estimated 10 to 15% of the core for 96 kHz files and
20 to 25% for 384 kHz; none for 192 kHz), whether the card keeps up (watch `dry` on the debug line), the reader's stack use
(`stack`), and whether the folder entries hold the dates and names where Ghidra says. Files with names that are not plain
ASCII are left out of the list.

**What to check.**

1. **BAT PLAYBACK opens on the list**, which fills with the card's recordings, newest first, with lengths and rates.
2. **Play a 192 kHz take** through HET: sound, waterfall, the time moving. PLAY pauses and plays; the seek bar moves to a new
   place.
3. **Play a file at another rate** if there is one (for example 384 kHz from an AudioMoth): does it sound at its real speed?
   Note `dsp` and `dry` on the debug line.
4. **Leave and come back**: hold HOME, open BAT PLAYBACK again. Is the file still chosen, at the same place? Record a take in
   BAT DETECTOR, then open BAT PLAYBACK: is the new take at the top?
5. **REC in BAT PLAYBACK** does nothing. **BAT DETECTOR** still works as on B251, including recording.
6. Steps 29 and 30 (COMB drag, PITCH in the CPU test) and the GUANO name fix, since B252 and B253 were not installed.

## Step 30 test file: PITCH about 40% cheaper (built 2026-11-09, never installed: superseded by B254)

`work/patch29/#PortaX8_0253.203` (B253, SHA-256 `43fb4e73…43db4ca76`). Includes steps 11 to 29. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

The aim is to make mono PITCH fit while recording. On B251 PITCH's own cost was 41 to 49 points (Step 27). PITCH is still hidden
on the X8's mode buttons; the CPU test runs it.

**Changes to the pitch shifter.** Frames are still 1,024 samples every 256 samples (75% overlap), so the sound below 20 kHz is
the same: the figures in `pitch_shift::measurements` for steady tones, chirps and noise match B251's.

- **Resynthesis at a quarter of the sample rate.** The factor is at least 4 (the X8 offers 4 to 32), so the shifted sound is all
  below 24 kHz. Each frame is now resynthesised from its bins below 24 kHz with a 256-point inverse FFT at 48 kHz instead of a
  1,024-point one at 192 kHz, then interpolated linearly back to 192 kHz. Each bin is boosted to undo the level the
  interpolation loses (1.3 dB at 10 kHz). The interpolation leaves images around 48 kHz, which are above hearing. The delay grows
  by 4 samples (0.02 ms). The library's smallest factor is now 4 instead of 2.
- **High-pass in the spectrum.** The 15 kHz high-pass leaves out the bins below 15 kHz instead of filtering every sample.
- **Rotations from a table.** Each moved peak's rotation comes from a 1,024-entry table, interpolated, instead of a series.
- **Smaller.** A shifter is 17 KB (was 23 KB).

**Also: file names in UTF-16.** The location log now opens `BAT_LOCATIONS.CSV` by its UTF-16 name, and GUANO's `Original
Filename` reads the take's UTF-16 name. Both used 8-bit text before; see "Reading files from the card".

| On a PC, ms per second of 192 kHz audio, no SIMD | B251 | B253 |
|---|---|---|
| Pitch shifter, noise | 16.1 | 9.6 |
| Pitch shifter, benchmark's noise and calls | 14.6 | 10.6 |
| FD, for comparison | 4.0 | 4.3 |

**Estimate.** On B251, PITCH cost 3.5 times FD's 13 points, as the PC benchmark predicted. At 2.5 times FD, PITCH's own cost would
be about 32 points: mono PITCH about 59 `dsp` with the recorder stopped (76 on B251) and 67 to 72 while recording. FD with the
chime decoders kept up at 66 while recording. Stereo PITCH would still be over 90 and will not keep up.

| Item | B252 | B253 | Limit |
|---|---|---|---|
| ITCM | 80.6 KB | 80.8 KB | 89.2 KB |
| DTCM | 141.1 KB | 135.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818f92d8 | ends at 0x818f99e8 | 0x81900000 |

**What to check.**

1. **CPU test, recorder stopped and while recording.** For PITCH mono: `dsp`, `lost` and `skip%`. If it keeps up while recording
   with `skip%` near 0, the next build can show PITCH on the mode buttons in mono.
2. **COMB drag** (Step 29), since B252 was not installed.

## Step 29 test file: dragging the comb past either end (built 2026-11-08, never installed: superseded by B253)

`work/patch28/#PortaX8_0252.203` (B252, SHA-256 `4621a0ba…eee34b57`). Includes steps 11 to 28. All the checks in
`tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

**Reported on B251.** Dragging a finger on the waterfall in COMB made the comb jump back once it reached either end of its
range (lowest LO 15 kHz, highest 96 kHz). The fault has been there since dragging was added. Each finger move chose the LO
nearest the finger again; once the comb stopped at an end and the finger kept going, another LO became the nearest and the comb
moved to put that one under the finger. For example, with the middle LO dragged upwards, the comb stopped at 36, 66 and 96 kHz,
then dropped to 21, 51 and 81 kHz when the finger reached 81 kHz.

**Change.** The LO nearest the finger at touch down is the one that follows the finger for the whole drag. Past the end of the
range the comb stays put. HET has one LO and only stops at 15 and 95 kHz, so it did not jump.

**What to check.** In COMB, drag past the top and the bottom of the waterfall: the comb stops and stays put.

## Step 27 test file: PITCH in the CPU test, in stereo too (built 2026-11-08, installed 2026-11-08: hangs when a bat screen opens, fixed in B251)

`work/patch26/#PortaX8_0250.203` (B250, SHA-256 `4b73f77e…a35eca57`). Includes steps 11 to 26. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

The aim is to measure PITCH on the unit instead of estimating it. PITCH was set aside at Step 8 ("dsp 78%", input lost); since
then the audio hook moved to ITCM and Auto volume got cheaper, but the pitch shifter itself has not changed. From B239's
figures, PITCH in mono was estimated at 52 to 69 `dsp` with the recorder stopped and Auto volume off, and 69 to 92 while
recording. The low end comes from FEASIBILITY.md's 11 to 16% of real CPU; the high end scales the PC benchmark, where PITCH's
processing takes 3.5 times as long as FD's, by FD's 12 points on the unit.

- **Stereo PITCH.** With two inputs on and Listen to set to Both, PITCH now gives each ear its own input, as HET, COMB and 1:1
  do. The second shifter (about 23 KB) is in SDRAM with the app's other buffers, because DTCM has no room for it; the first stays
  in DTCM. The change between one chain and two fades as in the other modes. PITCH is still hidden on the X8's mode buttons.
- **CPU test.** The test runs PITCH even though the X8 hides it: a stereo and a mono row with two inputs on, one row with one.
  The Auto volume Bats only rows are gone, because on B239 they measured within a point of On in every row, both stopped and
  recording. With two inputs on the test has 22 rows (it had 26) and takes about 3 minutes. The Tests tab's help for the CPU
  test now reads `Runs every listening mode with Auto volume off and on,` and `8 s each, up to 3 min. Lists CPU load and lost
  input.`
- **The DSP task guards against a mode that cannot keep up** (since Step 8): each pass stops after 30 ms, and a backlog over
  6,144 frames is dropped. So a PITCH row that does not keep up shows lost and dropped frames and stuttering sound, and the unit
  stays responsive.
- **Code size.** The shifter is now one function in ITCM that both ears call. It used to be copied into `BatApp::process`.

| Item | B249 | B250 | Limit |
|---|---|---|---|
| ITCM | 84.2 KB | 82.3 KB | 89.2 KB |
| DTCM | 141.7 KB | 141.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818f3cb0 | ends at 0x818f8f28 | 0x81900000 |

**What to check.**

1. **CPU test, recorder stopped**, two inputs on, synthetic calls on. Photograph the table. For the PITCH rows: `dsp`, `dsp max`,
   and whether `lost` and `drop` stay 0. Compare PITCH mono with 1:1 mono to get PITCH's own cost.
2. **CPU test while recording**, the same way.
3. **Listening.** Not possible from the mode buttons yet. If the PITCH rows keep up, the next build can show PITCH again. If
   stereo PITCH fits only with the recorder stopped, options are to switch to mono PITCH or turn PITCH off while recording, or a
   setting that turns off headphone listening when recording starts.


**Results on B251 (2026-11-09).** B250 itself hung on opening (Step 28), so these are from B251, which has the same DSP code.
Two inputs on, synthetic calls on, MIX file off. `lost` counts input frames thrown away in the 8 s row; `skip%` is the share of
the row with the analysis (the waterfall) switched off because input was piling up; `ring` is the most input frames waiting, of
8,192.

| Row | Stopped: `dsp` (max) | lost | skip% | Recording: `dsp` (max) | lost | skip% |
|---|---|---|---|---|---|---|
| 1:1 mono, Auto volume off | 27 (28) | 0 | 0 | 35 (36) | 0 | 0 |
| FD, Auto volume off | 40 (41) | 0 | 0 | 51 (52) | 0 | 0 |
| PITCH mono, Auto volume off | 76 (82) | 0 | 15 | 81 (84) | 2k | 71 |
| PITCH mono, Auto volume on | 75 (76) | 0 | 23 | 81 (81) | 1k | 79 |
| PITCH stereo, Auto volume off | 87 (88) | 0.3M | 93 | 87 (87) | 0.6M | 92 |
| PITCH stereo, Auto volume on | 88 (89) | 0.3M | 93 | 87 (87) | 0.7M | 91 |
| FD with the chime decoders | 50 (50) | 0 | 0 | 66 (66) | 0 | 0 |

- **Stereo PITCH does not keep up**, stopped or recording: 0.3M to 0.7M of the 1.5M input frames in each 8 s row are lost (20 to 46%).
- **Mono PITCH keeps up only with the recorder stopped**, and only because the waterfall is switched off 15 to 23% of the time.
  While recording it loses 1,000 to 2,000 frames a row and the waterfall is off for three quarters of the row.
- **PITCH's own cost** (PITCH mono less 1:1 mono) is 41 to 49 points, with the analysis partly off, so the full cost is higher.
  FD's is 13. The PC benchmark's ratio of 3.5 holds on the unit. The estimate of 52 to 69 `dsp` for mono with the recorder
  stopped was low: it measured 76.
- Every other mode keeps up with nothing lost, recording included. The highest is FD with the chime decoders, 66 while recording.
- `hook` is 8 in every row, stopped and recording, where B239 measured 7 to 9 from SDRAM. Moving the hook to ITCM (Step 23) has
  not shown a saving. The Debug info line reads `hook N itcm`, so the ITCM copy is the one running.

## Step 28 test file: B250's hang on opening a bat screen fixed (built 2026-11-08, installed 2026-11-08: the bat screens open)

`work/patch27/#PortaX8_0251.203` (B251, SHA-256 `fca5191c…f88bf6cbb`). Includes steps 11 to 27. Install this file in place of
any earlier build. All the checks in `tools/x8patch.py` pass on this file. No new stock hook site (header version 18).

**What happened on B250.** Opening BAT DETECTOR or BAT PLAYBACK left the stock loading screen (blue, with the app's icon) on
the display, and the unit stopped responding until the battery was taken out. MANUAL opened normally. B241 to B249 have the
same fault but were never installed, so B250 was the first build to show it.

**Why.** B241 (Step 23) moved `memcpy` and `memset` into ITCM along with the audio hook. ITCM holds nothing until the bat screen
first opens and `load_itcm` copies the code there, but every function in the patch that calls `memcpy` or `memset` goes to the
ITCM copy. `load_itcm` itself copied ITCM with `copy_nonoverlapping`, which the compiler turned into a call to `memcpy`, so its
first instruction jumped into empty ITCM. The same fault was waiting elsewhere: the key hooks, the GUANO writer and the location
log call `memcpy` too, and they run in MANUAL as well, before any bat screen has opened.

**Changes.**

- `memcpy`, `memset` and the related `__aeabi_` functions are back in SDRAM, as on B239. The audio hook stays in ITCM, because
  the patch switches to that copy only after loading ITCM.
- `load_itcm` copies one word at a time with volatile reads and writes, which the compiler cannot turn into a `memcpy` call.
- `tools/x8patch.py` now refuses a patch in which code outside ITCM can call into ITCM before `load_itcm` has run. It finds every
  function outside ITCM that calls into ITCM, directly or through a linker thunk, and follows its callers upward. Each chain must
  end at the bat screen's start-up (`enter_work`), the DSP task, the tick (`tick_work`, which returns until the bat screen is
  open) or code in ITCM. Calls through function pointers are not followed. On B250 the check names the key hooks, the GUANO
  writer, the location log and the bat screen's text drawing.

| Item | B250 | B251 | Limit |
|---|---|---|---|
| ITCM | 82.3 KB | 80.6 KB | 89.2 KB |
| DTCM | 141.1 KB | 141.1 KB | 152.8 KB |
| `.noinit`, the end of the patch's memory | ends at 0x818f8f28 | ends at 0x818f8f88 | 0x81900000 |

**What to check.**

1. **Opening.** BAT DETECTOR and BAT PLAYBACK open, and MANUAL still works, including recording a take and the keys.
2. **Everything from Steps 22 to 27**, none of which has run on a unit: the CPU test with PITCH (Step 27's checks), GUANO
   metadata, settings in three tabs, phone chimes setting the clock, the location log and the phone remote.

## Checking takes for cuts in the WAV (2026-11-07)

Files from B231 (`to-2026-11-06`, 13.8 minutes in 9 takes) and B235 (`to-2026-11-07`, 5.7 minutes in 6 takes). Scripts were
not kept: they are short NumPy checks.

- **Repeats, gaps and bad values:** no sample run repeated elsewhere and no NaN in the B235 takes. The longest run of equal samples
  is 223, in the loud repeller takes, and these files reach the +9 dBFS limit. Not every run was checked against the level.
- **Fake cuts:** cutting frames out of a quiet real take and scoring the join with a linear predictor, in both channels at the
  same sample, gave 1 to 5 for 4 frames, 2 to 30 for 64, 4 to 63 for 256, 2 to 174 for 1,072 and 5 to 216 for 4,096. So a short
  cut in quiet sound can pass unseen, and one take cannot prove there are none.
- **Result:** B231's strip showed 14,000 to 24,000 frames lost a second and 2.4 to 2.8 underruns a second. If those reached the
  file, each take would have hundreds of cuts, and many would score above 20. B231's takes have 0 or 1 above 20. So the
  patch's lost input did not reach the file in bulk. B235's takes have 0 to 6, except 30 in the 92 s TE take, all of those near
  loud repeller sound. Four in `261107_0099` are in quiet sound, scoring 22 to 32, and have not been looked at.
- **One clear jump:** `261106_0091_3-4.wav` at 112.392 s, in both channels at the same sample: left 0.0064 to 0.0363 and right
  -0.0126 to 0.0112, and the signal carries on from the new level. Its cause is not known.
- **No clear detector yet:** a large one-sample change in both channels also occurs in stock recordings from March, with scores
  up to 95, in bat calls and handling noise. Only the jump above scores higher, at 176. To find real clicks, we need the time of
  a click someone heard.

## Turning off the MIX file while recording (2026-11-07)

**The stock firmware already has this setting for MANUAL as a whole.** In MANUAL, tap the MASTER
button and turn REC READY off. The Reference Manual (Rev H, page 93, "A master file recording on/off
function has been added") says the project then has only track files. I read the code path in V2.03
and it matches the manual. Nothing here has run on a unit. Step 20 adds a switch for bat tile takes only.

The estimated saving is 6 to 9 percentage points of CPU while recording, so the app's budget of about
42% would become about 48 to 51%. The card also receives 1.536 MB/s less, about 5.5 GB less per hour.

**What to try first, on the firmware that is installed now.** None of these steps needs a new build:

1. Turn REC READY off in MANUAL. Open a bat tile, turn Debug info on, and record for about a minute
   in HET and in COMB. Compare the Debug info figures `irq`, `dsp`, `draw`, `dry` and `lost` with the
   same take with REC READY on. This measurement replaces the estimate below.
2. Check the card for a `_MIX.wav` file. Then change app, power off, power on, and record again. A
   `_MIX.wav` file in the second take means the setting was not kept (see "Will the setting stay off?" below).
3. Play the take with PLAY in MANUAL and on the BAT PLAYBACK tile. Then try the checks in "What
   changes without a MIX file". A project whose MIX file you deleted on a computer should behave the
   same way, as long as its `.bin` file is still there, so those checks can use old recordings.

### How the code decides which files to write

MANUAL's on/off words are settings+0x200 and settings+0x204 (see "Tracks and inputs"). Bit 6 of
settings+0x200 turns on a mono master. Bits 6 and 7 of settings+0x204 turn on a stereo master, and
settings+0x269 = 1 selects stereo. The recorder treats the master file like any other track file:

| Step | Where | What it does |
|---|---|---|
| Tap code 0x70 | `FUN_80dac0d4`, the app screens' key handler, calls `FUN_80dd4cac` | Toggles bit 0x40 of settings+0x200, or bits 0xc0 of settings+0x204 for a stereo master, through `FUN_80da70c4` |
| Build the file mask | `FUN_80db63d0` | Writes a 24-bit mask to **0x81CBE698**, with one bit for each file slot. Slots 0 to 5 are the mono track files, slot 6 is a mono `_MIX`, slots 16 to 18 are `_1-2`, `_3-4` and `_5-6`, and slot 19 is a stereo `_MIX` |
| Name the files | `FUN_80dd14e8`, called from `FUN_80dc99dc` | Builds all 25 names at the start of a take. Slots 6 and 0x13 get the `_MIX` format string at 0x80dd1bfc |
| Open the files | `FUN_80db19b8` | Opens only the slots set in the mask. The other slots get a null file handle |
| Convert the samples | ITCM `FUN_00018538`, in the audio interrupt | For each frame, converts and copies only the channels whose slot is set in the mask |
| Write to the card | `FUN_80dbc458` and `FUN_80dbcbe0`, then `FUN_80dbd188` | Writes only the slots set in the mask. `FUN_80dbd188` calls the file write function `FUN_80de74b6` |
| Split and close the files | `FUN_80dbba78`, `FUN_80db2102` | Use the same mask |

Three other cases set the master bits:

- **MP3.** `FUN_80db63d0` forces the mask to the master alone when settings+0x188 (the file format)
  is 6 or more. The manual says the same.
- **The other recording apps.** ASMR, MUSIC, VOICE and FIELD also get the master alone from
  `FUN_80db63d0`, so REC READY applies only to MANUAL and POCKET STUDIO.
- **Overdub, punch and mix down.** `FUN_80db6594` saves the on/off words, changes them for the
  operation and restores them afterwards.

### Will the setting stay off?

Probably yes. The manual says the unit does not retain the master file's STEREO/MONO setting. REC
READY is stored separately:

- Each toggle in MANUAL stores the bitwise NOT of settings+0x200 and settings+0x204 at settings+0xa90
  and settings+0xa94, so a set bit there means the track is off. The toggle skips this store during
  overdub (settings+0x265 non-zero).
- Opening an app (message 0xd04, `FUN_80dbe324`) calls `FUN_80da70c4` with first argument 3, which
  returns the default on/off words. Later in the same handler it calls `FUN_80da70c4` with first
  argument 2, which clears the bits stored at settings+0xa90 and settings+0xa94. So the
  master stays off after an app change, in either mono or stereo.
- These words are in the `DR-TURBO` settings record, which the firmware saves at power-off, so the
  setting should also survive a power cycle. Item 2 under "What to try first" checks this.

### The hook

The owner asked for a switch that applies only to bat tile takes, so MANUAL opened from its own tile
keeps its MIX file. The stock toggle cannot do that, because MANUAL saves its state. [Step
20](#step-20-test-file-a-mix-file-switch-for-takes-from-bat-detector-built-2026-11-07-never-installed-superseded-by-b239)
builds it by changing the file mask for the take and leaving MANUAL's on/off words alone.

Two other hooks are rejected:

- **Using the stock toggle when a bat tile opens.** The off state would be saved in the settings record,
  and MANUAL's own tile would inherit it after a crash or a power cut during a bat session.
- **Skipping slots in `FUN_80db19b8` or the writers.** The mask already does this. These functions
  call the SD card and FAT code, and `x8fw.py pack --base` does not protect that code yet (rule 1
  under "Keeping the bricking risk low"), so a mistake here carries more risk than a mistake in the
  recorder's mask.

### What changes without a MIX file

The manual's note on page 93: "Projects that do not have master files cannot be played back in
2-channel apps or the browser." The owner already deletes these files, so most of this table only
matters if a project stays on the card.

| Function | Result | Evidence |
|---|---|---|
| Recording in MANUAL | Track files are written. The headphone mix still runs, because the mask only controls the recorder's copy | Code. The bat app's `tracks_on` uses bits 0 to 5, so it is unaffected |
| Remaining recording time | Should go up, because `FUN_80dae4ec` counts only the slots set in the mask | Code, not fully read |
| BROWSE list | The project is listed. `FUN_80dd6960` groups files by name and accepts any set of them. A lone `_3-4.wav` counts as a project only if its `.bin` file exists. Without the `.bin` file it is treated as a plain stereo file | Code |
| PLAY in MANUAL | Plays the track files through the mixer. `FUN_80daf4d8` loads only the files that exist | Code and manual, page 53 |
| BAT PLAYBACK tile | Should work, because it plays through MANUAL's PLAY and reads the output words | Reasoned from the patch, not run |
| PLAY in BROWSE, and PLAY in ASMR, MUSIC, VOICE and FIELD | The manual says these cannot play the project. `FUN_80daf4d8` has a branch that picks the first track file when `_MIX` is missing, so the code may behave differently from the manual. Test this | Manual, code not settled |
| NORMALIZE | Refused with pop-up CAUTION 18 "NO MASTER TRACK" (code 0x16). Task 1 (`FUN_80d6c9f0`) shows it for event 0xaf when the project has no stereo `_MIX`. Event 0xaf is probably NORMALIZE: it passes argument 2, the value that selects the `NORMALIZE` file name in `FUN_80dd14e8`. The manual (page 64) says NORMALIZE applies only to master files | Manual and code, not run |
| MIX DOWN | Should work. Event 0xb0, probably MIX DOWN because only MANUAL and POCKET STUDIO accept it, does not check for a `_MIX` file. Its "NO MASTER TRACK" branch never runs, because the stub `FUN_80da959a` returns 0. With no master file open, `FUN_80db63d0` selects slot 19, so mix down should write a new stereo master file | Code, medium confidence, not run |
| Overdub and punch | The master file is not rebuilt afterwards. `FUN_80dce6a8` at 0x80dceb88 rebuilds it only when bit 6 of either word is set | Code |
| Computer | Track files are ordinary WAV files | No change |

### CPU estimate

These are estimates from the table of B231 figures in Step 14 (stereo tracks 3 and 4, 192 kHz, MIX
file on). That table has the only `irq` figures taken while recording. Points are percentage points
of CPU time:

| Part | Figure from B231 | Share that goes away | Points of CPU saved |
|---|---|---|---|
| Audio interrupt | `irq` 31 on standby, 43 while recording: 12 points for the recording | 2 of the 4 channels converted per frame. The loops over the slots stay | 3 to 5 |
| SD card write task | About 8 points left over: 100 - 50 (`irq` 43 + `hook` 7) - 42 (the app's estimated share). This also includes other tasks | Half of the bytes, and one file fewer for the file system to extend | 3 to 4 |
| Total | | | 6 to 9 |

The mixer, the meters and the hook keep running. If the card writes use DMA, the write task's share
could be smaller. Fewer files may also shorten the longest gaps, which matters for `dry` and `lost`,
but only a measurement can show that.

## GUANO metadata (2026-11-08)

How the stock recorder writes a WAV file's header, and why the patch puts GUANO metadata after the audio. Read in V2.03 with the
Ghidra project and checked against takes from 2026-11-06. Built as [Step 24](#step-24-test-file-guano-metadata-in-takes-from-bat-detector-settings-in-three-tabs-cheaper-chime-decoders-built-2026-11-08-never-installed-superseded-by-b248).

**Header layout.** Every take file has 5,548 bytes before its audio: `RIFF`, `bext` (1,116 bytes), a 4,380-byte area for marks,
`fmt ` (16 bytes), then the `data` chunk's header. With no marks, the area is one `JUNK` chunk. With marks, `cue ` and a `LIST`
`adtl` chunk (labels `MARK_01` and on) fill its start and a smaller `JUNK` the rest. Each mark takes 44 bytes, plus 24 for the
two chunk headers, so 99 marks, the most the X8 allows, fill all 4,380 bytes. `FUN_80df54d0` builds the header.

**When the header is written.** `FUN_80db19b8` writes a header as it opens each file. At the end of a take `FUN_80db2102`, and
at a split `FUN_80dbba78`, first writes out the audio still buffered, then calls `FUN_80db216c(slot)` for each WAV file.
`FUN_80db216c` builds the header again in the buffer at 0x87b40190 from the file's size (RIFF size = size - 8, data size =
size - 5,548), seeks to 0 and writes it. Then it calls the file size function `FUN_80de77ce` once more, for the free space
count (`FUN_80dd0478`) and the table of file dates (`FUN_80dbd002`). After that come the `.bin` project file and the closing of
each file. MP3 files go through `FUN_80db2106`, and overdub closes its files by another path.

**The times in `bext`.** OriginationDate and OriginationTime are read from the clock when `FUN_80db216c` rebuilds the header,
at the end of a take or at a split, so they hold the end of the file, to the second. TimeReference is set once a take by
`FUN_80df59c8(rate, recorder + 0x62c)`, which the writer's state machine `FUN_80db81c0` calls in its state 7: the clock's whole
seconds times the rate, less 2,304 samples, less the pre-record frames at recorder + 0x62c. At a split, `FUN_80df5b2a` adds the
old file's frames, so each continuation file inherits the first file's TimeReference error.

TimeReference is set before the first sample, so the end time less the length is the better start time. The evidence is the
split take 260306_0061 to 0063 (`to-2026-03-10`, about 1.6 hours). The end time less TimeReference plus the length is 4.04 s,
4.06 s and 4.46 s in the three files. A clock drift would grow over each 2,792 s file; this stays the same, so it is a fixed
offset that began when the take started. The end time less the length runs on from one file to the next to within 0.03 s and
0.4 s. Over 95 X8 takes on the archive drive, that gap is -0.58 s to 1,076 s, with a median of 0.6 s: 71 within 1 s, 91 within
5 s, and 9, 12, 24 and 1,076 s in the others. It varies from take to take, as time spent in record standby would; that cause
was not checked on a unit, and a pause during a take would add to it as well. None is below -0.6 s, which is as far as the
rounding of both fields to whole seconds can take it. The end time less the length is accurate to about 1 s: OriginationTime is
whole seconds, and the closing delay is 0 to about 0.4 s.

GUANO's `Timestamp` (`crates/x8-patch/src/take_guano.rs`) and the chime tool `decode_wav` both use the end time less the length,
so they agree. `decode_wav` used TimeReference until 2026-11-08; it now uses TimeReference only to add a note when TimeReference
is more than 1.5 s after the start (OriginationTime may then be wrong) or more than 30 s before it (a pause would make clock
readings before the pause too late).

**Why not in the header.** The mark writer `FUN_80df19c8` rewrites `cue ` and `LIST` in place. It runs at the end of a take and
when marks change during playback (`FUN_80df1d0c`, `FUN_80df187a`). It finds the chunks with `FUN_80df18de` and returns -1
without writing unless `cue `, `LIST` and `JUNK` follow each other and add up to exactly 4,380 bytes, so a `guan` chunk in that
area would stop marks being saved. Making room by shortening `bext` is no better: `FUN_80df51cc` copies 0x200 bytes from
`bext` + 0x262 when it reads a file.

**After the audio.** The GUANO spec allows the chunk anywhere in the file and says a writer may put it at the end. The stock
readers stop at `data` (`FUN_80df5386`, `FUN_80df51cc`) and take the audio's length from the data chunk's size, not the file's
size. The chunk search `FUN_80df5896` goes from chunk to chunk, rounding odd sizes up, and `FUN_80df18de` stops at the RIFF
size, so a `guan` chunk that the RIFF size counts is passed over. `FUN_80df19c8` gives up only when the file is longer than the
data offset plus the RIFF size, which a chunk of under 1 KB cannot cause. Oversample's streaming loader reads up to 64 KB after
the data chunk to find GUANO.

**The hook.** The packer retargets `bl 0x80de77ce` at 0x80db236a, the size call after the header write in `FUN_80db216c`, to
`guano_hook` (`crates/x8-patch/src/patch/guano_file.rs`). It acts only on a take that started with the bat screen open and the
switch on (decided in `open_take_hook`), and not during overdub or mix down. It:

1. reads the file's size,
2. reads the header just written from the stock buffer, and checks that the RIFF size and the data chunk both end at that size,
3. builds the chunk at buffer + 0x8000 (`crates/x8-patch/src/take_guano.rs` chooses the fields, and the `guano` crate in
   `crates/guano` reads the header and writes the chunk; both have host tests),
4. seeks to the end of the file and writes the chunk, then writes the new RIFF size at offset 4,
5. calls the stock size function, so the free space count includes the chunk.

It uses the C library calls the recorder uses (`FUN_80de74cc` to seek, `FUN_80de74b6` to write) on the recorder's own file handle,
from the recorder's own task, and writes from the stock header buffer as the stock code does. The file's name comes from the
take's file table at 0x81cbacac: 24 slots of 0x204 bytes, each a file handle then the path it was opened with. The record
command `FUN_80dc99dc` fills those paths with `sprintf("%s", name)` from the name table that `FUN_80dd14e8` builds, so a path is
the bare file name, in 8-bit characters. If any check fails, the file stays as the stock code wrote it.

**Stack.** The hook needs about 0.7 KB of stack: a 180-byte frame and saved registers, plus the text formatting it calls. The
end of a take and the close at power-off run on task 4 (entry `FUN_80dc93a0`, priority 4, a 17 KB stack): its command table at
0x8196b714 holds the record command `FUN_80dc99dc` (12), the stop command `FUN_80dc9b5c` (13) and power-off `FUN_80dca8b8` (21).
The task table at 0x8131dac4 has 18 entries of 7 words: id, attribute, extended info, entry, priority, stack size, lowest stack
address. The split `FUN_80dbba78` is entry 8 of a table of 11 recorder functions at 0x8174c51c, whose address is stored at
0x80db6d2c, but the code that reads it was not found. The recorder's other tasks, 5 and 6 (entries 0x80db5f41 and 0x80db60cd),
have 6 KB stacks. So the hook checks at run time: it reads the stack pointer, finds the task whose stack holds it, and adds
nothing with under 2 KB free or on a stack the table does not list.

**Not checked.**

- A card that fills up while the chunk is written. Up to 1 KB could be left after the RIFF size, which readers skip, and the stock
  close might then report a write error.
- Overdub and punch-in in MANUAL on a take that has GUANO. Overdub's branch of `FUN_80db2102` takes an existing file's audio
  length as its size less the header (`local_2ac = size - piVar28[1]`), so it would count the chunk's bytes as audio. Reasoned
  from the code, not run.
- Which task runs the split, and so whether split files get GUANO (see Stack).

### The input settings in GUANO, and the `.bin` file (2026-11-17)

Read in V2.03 with the `work/ghidra-rec` project, and checked against the 222 X8 WAV files and 117 `.bin` files on the
archive drive. Built as [Step 48](#step-48-test-file-each-inputs-settings-in-the-guano-metadata-built-2026-11-17-not-yet-installed).

**The XRI text has the input settings.** `FUN_80df6228` builds the `bext` chunk's CodingHistory (0x200 bytes at `bext` +
602, file offset 622) each time a header is built, so also when `FUN_80db216c` rewrites the header at the end of a take:

```
T=XRI 008c;XRI VER=0002;MAKER=TASCAM;MODEL=X8;FW VER=2.03;SOURCE=3:EXT MIC,4:EXT MIC;INPUT GAIN=3:HIGH,4:HIGH;LEVEL=3:55,4:55;AUTO_LEVEL=3:OFF,4:OFF;,
```

| XRI key | GUANO field | Values | Where the firmware reads it |
|---|---|---|---|
| `SOURCE` | `X8Bat|Input Source` | `INT MIC`, `PLUG IN`, `EXT MIC`, `LINE IN`, `EXT IN`, `USB` | `FUN_80df6ba0`: the track's source (settings + 0x30 + track × 0x20) and, for inputs 3 to 6, mic or line (settings + 0x258 to + 0x25B) |
| `INPUT GAIN` | `X8Bat|Input Gain` | `LOW`, `HIGH` | `FUN_80df6d20`: settings + 0x25C to + 0x261, one byte for each input |
| `LEVEL` | `X8Bat|Input Level` | 0 to 70 (0 to 76 for EXT IN) | `FUN_80df6e60`: 16-bit values at settings + 0x174 to + 0x186 |
| `AUTO_LEVEL` | `X8Bat|Auto Level` | `ON`, `OFF` | `FUN_80df7144`: settings + 0x34 + track × 0x20 |

The number before each `:` is the track, which is also the number in the file's name. The text is empty when settings
+ 0x1DF or settings + 0x215 (DUAL REC, 3 when off) is 0; the menu item for + 0x1DF was not traced, and the patch
writes neither. All 222 files have the text, and so do the 19 of them that the patch added GUANO to (B254 to B272). A MIX
file's text ends after `FW VER`. The settings are read when the header is built, so the values are those at the end of
the file.

**What the patch does.** `guano_hook` already has the rewritten header in the stock buffer. `take_guano::xri_in_header` gives it the 514 bytes
at offset 622 when a 1,116-byte `bext` chunk is at offset 12, and `write_chunk` copies the four values as they are. No settings are read from RAM, so the fields cannot disagree with the XRI text. The host tests
`input_settings_come_from_the_xri_text` and `the_xri_text_is_read_from_its_place_in_the_header` use the text of `260430_0071_3-4.wav`, and `append_to_a_file` was run on that
file. The longest chunk is under 600 bytes of the 1 KB buffer (`the_longest_chunk_fits`).

**The `.bin` file has the mixer, not the inputs.** Each take's `<name>.bin` is 268 bytes, little-endian. qubero2 reads it as its `x8project` format
(`crates/core/src/formats/x8project.rs` there), which labels every byte.
`FUN_80db2102` fills it at the end of a take, mostly by copying settings + 0x214 to + 0x23F, and `FUN_80db037c` reads
it when the take is opened. Ranges are from the mixer's range table at 0x81927F90 (`FUN_80dfa278`).

| Offset | Bytes | What | Values | Read from |
|---|---|---|---|---|
| 0x00 | 4 | Version | 1. A file with 0 here and at least 0x34 bytes is an older layout: the reader fills 0x40 onwards with the defaults below and sets this to 1 | `FUN_80db037c` |
| 0x04 | 4 | The take's length in whole seconds (frames / sample rate) | `260430_0070` has 157, and 157.7 s of audio | `FUN_80db2102` |
| 0x08 | 1 | The app that recorded it (settings + 0x214): 1 ASMR, 2 MANUAL, 3 MUSIC, 4 VOICE, 5 FIELD, 6 PODCAST, 9 POCKET STUDIO (`work/notes/launcher.md`) | 2 in 126 files, 5 in one (its only file is a stereo master); 9 for apps 9 to 11 | |
| 0x09 | 1 | DUAL REC (settings + 0x215): 3 OFF, 1 ON. Message 0x104 sets it, with settings + 0x1D6 = 1 for FLOAT and 0 for MP3. With 1, the writer saves the same 268 bytes again as `<name>F.bin` (FLOAT) or `<name>M.bin` (MP3), formats at 0x813BC220 and 0x813BC228. The code also tests for 0, which no setting writes. Overdub saves this byte, sets it to 3 and restores it | 3 in all files | `FUN_80dc42e4`, `FUN_80db2102` |
| 0x0A | 1 | Settings + 0x216, message 0xFFD, range 0 to 8 (entry 0x26 at 0x81969224). The DSP reads bit 0 in VOICE and bit 1 in MUSIC (send gain 0 or 1.0 for channels 3 and 4, state + 0x1B0 + 0x94), and bit 2 in PODCAST (state + 0x62C). Very likely USB MIX MINUS ([settings.md](bluetooth/settings.md), message 0xFFD) | 0 in the older files; 4 in `261207_0179`, a PODCAST take made after message 0xFFD set 4 | `FUN_00015f50`, `FUN_000161d8`, `FUN_00017578` |
| 0x0B | 1 | Settings + 0x217. No load or store uses this offset on the settings record; it is only copied with its neighbours | 0 | |
| 0x0C | 1 | MS DECODE (settings + 0x218) | 0 OFF, 1 TRACK 1-2, 2 TRACK 3-4, 3 TRACK 5-6 (the manual's names) | `FUN_00016c70` |
| 0x0D | 1 | MS decode width (settings + 0x219, message 0xC05) | 0 to 100, default 50. Indexes the mid gain table, and 100 less it the side gain table | `FUN_00016df2` |
| 0x0E | 1 | Settings + 0x21A, message 0xC06 (range entry 0x19). Stored, and returned when a query packet asks for it (`FUN_80d96f68`); no DSP code reads it, and the Qt side has no case for 0xC06 | 0 to 100, default 100 | |
| 0x0F | 1 | Settings + 0x21B. Only copied, as 0x0B | 0 | |
| 0x10 + 4 × n, n = 0 to 5 | 4 | Mixer channel for track n + 1 | | `FUN_00016a6a` |
| + 0 | 1 | Level (message 0xC03) | 0 to 127, default 97. Indexes the gain table at DSP data + 0x238 | `FUN_00016b64` |
| + 1 | 1 | Pan (message 0xC02) | 0 left, 20 centre, 40 right | `FUN_00016bac` |
| + 2 | 1 | Range 0 to 100 (range entry 4 × track). Stereo link (tap codes 0x71 to 0x76) copies it and the level from the pair's second track to its first. `FUN_00016a6a` does not apply it | 0 in all files | `FUN_80dd4bcc` |
| + 3 | 1 | Out of the mix (message 0xC04) | 0 or 1. Used only in app 6 | `FUN_00016c34` |
| 0x28, 0x2C | 4 each | Mixer entries 7 and 8 (settings + 0x234, + 0x238). The defaults loop writes all eight entries as level 97 with pans 0 and 40 alternating; nothing else stores to them, and `FUN_00016a6a` applies only entries 1 to 6. Named `unused_channels` | 97, 0, 0, 0 and 97, 40, 0, 0 in all files | `FUN_80da7794` |
| 0x30 | 1 | Master level (settings + 0x23C, message 0xC08) | 0 to 127: 97, 100 or 113 in the files | `FUN_00016a6a` |
| 0x31 | 1 | Settings + 0x23D. The defaults write 70; nothing else uses the offset on the settings record | 70 in all files | `FUN_80da7794` |
| 0x32 | 1 | SOLO (AFL) on or off: settings + 0x23E, message 0xFFE (range entry 0x1B). The handler passes it with the soloed track (range entry 0x1A, 0 to 9, not saved) to `FUN_00016d38`, which sets DSP + 0x62A and + 0x62B and builds the solo mix at state + 0x378. On screens 7 and 11 (DSP + 0x625) it solos only while the flag is 1; on other screens it solos any chosen track. `FUN_00016d1a` sends the monitor to that mix on screens 7 and 11 only in apps 2, 6 and 9. The V2.00 addendum puts SOLO on INPUT SETTINGS and MIXER SETTINGS in MANUAL and PODCAST | 0 in 86 files, 1 in 41: every take from 260204_0002 to 260218_0046, so it persists between takes | `FUN_00016d38`, `FUN_00016d1a` |
| 0x33 | 1 | Settings + 0x23F. Only copied, as 0x0B | 0 | |
| 0x34 | 3 | Not written | 0 | |
| 0x37 | 1 | Which punch points are set: bit 0 IN, bit 1 OUT. `FUN_80daeb68` sets it at 0x81CBE670, and the writer copies it from there in apps 9 to 11. In other apps this byte and the two points are kept from the project that was open, or 0 | 3 in `261207_0180` (both points set), 0 in `261207_0181` (none set) and in all the older files | `FUN_80daeb68`, `FUN_80db2102` |
| 0x38 | 4 | Punch IN, in audio frames from the start of the take (0x81CB7A48) | 48,384 in `261207_0180`, set at about 1 s of a 48 kHz take. It stays in the file after the points are cleared, so it counts only when bit 0 of 0x37 is set. `FUN_80daeb68` keeps both points at least 6,912 frames from each end of the take and more than 6,912 frames apart | `FUN_80daeb68`, `FUN_80db2102` |
| 0x3C | 4 | Punch OUT, in audio frames (0x81CB7A4C). Counts only when bit 1 of 0x37 is set | 96,768 in `261207_0180` | `FUN_80daeb68`, `FUN_80db2102` |
| 0x40 + 0x20 × n, n = 0 to 5 | 0x20 | The 4-band EQ of track n + 1: bands at + 0, + 4, + 8 and + 0xC, then 16 bytes of 0 | The defaults in all files. Saved from settings + 0xAF4 only in apps 9 to 11; a track's EQ is also at settings + 0x40 + 0x20 × track | `FUN_80da7764` (defaults), `FUN_80dbe324`, `FUN_00029998` |
| band + 0 | 1 | Frequency, an index into the table of 64 at 0x30AB8 (32 Hz to 18 kHz). Band 4 counts from the table's 33rd entry | Default 16 in bands 1 and 4, 32 in bands 2 and 3: 400 Hz, 1.7 kHz, 1.7 kHz and 5.5 kHz | `FUN_00029998`, value kind 0 |
| band + 1 | 1 | Gain, an index into the table at 0x31084: 0 to 24 for -12 to 12 dB | Default 12, 0 dB | value kind 1 |
| band + 2 | 1 | Q, an index into the table at 0x319D0: 0.25, 0.5, 1, 2, 4, 8, 16 | Default 3, a Q of 2 | value kind 2 |
| band + 3 | 1 | Not used | 0 | |
| 0x100 | 12 | The metronome's settings (messages 0x501 and 0x502, and `FUN_80dc6c80`, which applies all of them) | The defaults in all files. Saved from settings + 0xAE8 only in apps 9 to 11. Apps other than 9 and 11 keep the metronome at settings + 0x1A4, which is not saved here | `FUN_80dc6c80` |
| 0x100 | 4 | Tempo, 20 to 250 (the low 16 bits are used) | Default 120 | `FUN_80dc67e6`, range entry 0x1E at 0x81969224 |
| 0x104 | 2 | Beats, 1 to 9 | Default 4 | message 0x501, range entry 0x1F |
| 0x106 | 2 | Level, 0 to 100 | Default 50 | `FUN_80dc68a8`, range entry 0x21 |
| 0x108 | 1 | SOUND: 0 CLICK, 1 STICK, 2 BELL (message 0x503) | Default 0 | `FUN_80dc6848`, range entry 0x20, `FUN_80df0074` |
| 0x109 | 1 | Bit 0 bar display (message 0x506), bit 1 ACCENT (0x507; the click player `FUN_80df00c8` uses the accent sound on the first beat when it is set), bits 2 and 3 CLICK: 0 OFF, 1 REC, 2 REC&PLAY (0x508) | Default 2: ACCENT on | `FUN_80dc6954`, `FUN_80dc69b0`, `FUN_80dc6a18` |
| 0x10A | 1 | SIGNATURE (message 0x505), 0 to 47: by the default 27 = 4/4, beats n giving n + 23 = n/4, and the manual's range 1/1 to 12/8, the list is 1/1 to 12/1, 1/2 to 12/2, 1/4 to 12/4, 1/8 to 12/8. The list's text was not found | Default 27 | `FUN_80dc68fc`, range entry 0x22 |
| 0x10B | 1 | Not used | 0 | |

**Checked with test takes (2026-12-07).** "All files" in the table means the 127 takes compared first. Takes `261207_0175` to
`261207_0181` were then made on an X8 with B298 after setting known values over Bluetooth, and their bytes match the table: MS
DECODE, its width, the byte at 0x0E, level, pan, out of the mix, master level, SOLO, the EQ and all the metronome fields.
DUAL REC is 1 for both MP3 and FLOAT. In the two POCKET STUDIO takes, EQ bands that had not been set are 0, 0, 0, not the
defaults. ASMR, MUSIC and VOICE have no take yet. No code or take shows a use for 0x0B, 0x0F, 0x31, 0x33 or a mixer
channel's byte + 2.

**LEVEL in dB.** A track's level and the master level are steps, looked up in a table of 128 linear gains at ITCM 0x2B69C
(file offset 0x2B29C of `work/ram/itcm-00000400.bin`):

| Steps | Gain |
|---|---|
| 0 | Silent |
| 1 to 10 | -96 to -60 dB, 4 dB a step |
| 10 to 23 | -60 to -34 dB, 2 dB a step |
| 23 to 27 | -34 to -30 dB, 1 dB a step |
| 27 to 81 | -30 to -3 dB, 0.5 dB a step |
| 81 to 96 | -3 to 0 dB, 0.2 dB a step |
| 96 to 98 | 0 dB |
| 98 to 113 | 0 to +3 dB, 0.2 dB a step |
| 113 to 127 | +3 to +10 dB, 0.5 dB a step |

Checked by fitting `_MIX.wav` to the track files in eight MANUAL takes from February and April 2026. In all eight, a track's
gain in the mix is its level plus the master level from this table, within 0.05 dB: tracks at 57, 97, 98, 99 and 101,
master at 97 and 100. One track that was nearly silent (-81 dBFS RMS) could not be measured. The pan keeps the power
equal: at centre each side is 3.01 dB lower, and at L20 or R20 the other side is silent. In `261107_0102` (master at 113)
the tracks do not add up to the mix, for a reason not found, so the table is not checked above step 101.

The EQ's three tables were read from the unpacked ITCM image (`work/ram/itcm-00000400.bin`). `FUN_00029998(track,
band, kind, value)` looks the value up and `FUN_00025120` makes the band's filter from frequency, gain and Q. Which
filter shape each band has (shelf or peak) was not read. The 12 bytes at 0x100 were first taken for reverb; their
ranges (a tempo of 20 to 250, 1 to 9 beats) and the 0x5xx messages show they are the metronome's.

The mixer's range table at 0x81927F90 has 12-byte entries (maximum at + 2, minimum at + 4, current value at + 8). Entries 0 to
0x17 are four for each track: 0 to 100 (by elimination, the channel's byte + 2), pan 0 to 40, level 0 to 127, out of the mix 0 to 1. Then 0x18
MS decode width, 0x19 the byte at 0x0E, 0x1A the soloed track (0 to 9), 0x1B SOLO, 0x1C 0 to 100 (no user found) and 0x1D the
master level. The settings range table at 0x81969224 (`FUN_80dee4f8`) holds the metronome's entries 0x20 to 0x25 and entry 0x26
for the byte at 0x0A. The offsets above were found with `tools/ghidra/q.sh offs 0x215 0x23e ...`, which lists every load and store with a given
immediate offset; "only copied" means none of those hits has the settings record as its base. The mixer is also reached through the pointer at 0x81E8685C (channel bytes 0, 1 and 3, and the master
level at + 0x20), which that scan cannot see, so "only copied" means none was found.

**Other `.bin` names in the firmware.** Besides `%s.bin`, `%sF.bin` and `%sM.bin`, the image has `%s%04d.bin` and `%s%04d_2.bin`
with the folder names `Temp` and `Undo` (`FUN_80db442c`, `FUN_80db4630`, `FUN_80db6ccc`), and `Tr%d_3.bin` (`FUN_80db2102`).
`FUN_80db442c` opens `Temp0001.bin` to `Temp0024.bin` with `w+`, one for each file slot, which points to scratch files for overdub,
punch-in and undo. None is on the archive drive and their contents were not traced. `DR-44WL_SSID.bin` has no code reference.

Nothing in the file is an input's source, gain or phantom power, and the mixer settings change only the MIX file and
what is heard, not a track's own file. So GUANO takes nothing from it. The patch could not read the file in any case:
it is written after `guano_hook` runs.

**Not in the XRI text.** Phantom power, mic trim and MS decode, which B280 reads from memory (the next section). Low
cut, EQ and reverb are not written anywhere: the X8 does not offer them at 192 kHz.

### Phantom power, mic trim and MS decode (2026-11-17)

Read in V2.03 with the `work/ghidra-rec` and `work/ghidra-audio` projects. Built as
[Step 49](#step-49-test-file-phantom-power-mic-trim-and-ms-decode-in-the-guano-metadata-built-2026-11-17-not-yet-installed).
`guano_hook` reads the bytes below into `take_guano::Inputs` as a file closes, and `write_chunk` decides what to write.
The host tests cover `write_chunk`; the addresses are checked only by Step 49's list.

| Setting | Address | Values | Read from |
|---|---|---|---|
| A track's pair of inputs | settings + 0x30 + track × 0x20 (0x81E8C8AC) | 1 INPUT 1-2, 2 INPUT 3-4, 3 INPUT 5-6, 4 EXT IN, 5 USB | `FUN_80df6ba0`, and already used by the listener |
| Phantom power, inputs 3 to 6 | settings + 0x254 to + 0x257 (0x81E8CAD0) | 0 off | `FUN_80dc57fc` (`work/notes/phantom.md`) |
| PHANTOM VOLTAGE | settings + 0x1DD (0x81E8CA59) | 0 is 48 V, 1 is 24 V | message 0xF10 |
| MIC TRIM, MIC L then MIC R | settings + 0x263 and + 0x264 (0x81E8CADF) | 0 to 6, default 3 | messages 0xF12 and 0xF13, range table entries 5 and 6 at 0x81969224 |
| Inputs 1 and 2 are the built-in mics | system state + 0x947 (0x81969DDF) | 1 built-in, 0 or 2 with a plug in the EXT MIC jack | `FUN_80da6e28`, `FUN_80da5924` |
| MS DECODE | DSP state + 0x61C (0x0002A2C8) | 0 off, 1 to 3 the pair | `FUN_00016c70` |

**Phantom power as switched.** At start-up the X8 leaves phantom power off and asks about each input whose setting is
on. Until the answer, the setting byte is 1 and the input's pending flag (0x81E86864 + input, `work/notes/phantom.md`)
is set. `guano_hook` counts an input as on only when its setting is on and its pending flag is clear. The FPGA
driver's own copy of the phantom bits (0x81921308) was not used: what writes it was not read.

**Phantom power by track.** A track records the first input of its pair if its number is odd, the second if even, so track 4
with pair 3 records input 6. `X8Bat|Phantom` lists the tracks in the XRI text's `SOURCE` value, and for each one the
phantom power of the input worked out this way. The number before each `:` is the track, as in Step 48's fields.

**Mic trim.** `FUN_80da5924` sets each input's level. For a track on INPUT 1-2, while the inputs are the built-in mics,
it adds an entry of the table at 0x80DA5B38 to the input's LEVEL: -6, -4, -2, 0, 2, 4, 6 for settings 0 to 6. The
manual gives MIC TRIM as -3 dB to 3 dB in 7 steps, so the setting less 3 is taken as the trim in dB, and one step of
LEVEL as half a decibel. That + 0x263
is MIC L and + 0x264 is MIC R follows from their order (message 0xF12 before 0xF13, and the track whose block has 1 at
+ 0xB before the one with 2); it was not checked against the screen. `L` and `R` are the two mics, not the file's channels: with
the inputs swapped (DSP state + 0x622), track 1 records MIC R.

**MS decode changes the mix, not a track's file.** `FUN_00016df2` sets a track's two gains into the stereo mix (DSP
state + 0x2C0 and + 0x2C4 + track × 0x1C). With MS DECODE on for a pair, the pair's first track goes to both sides and
its second track to the left and, inverted, to the right. Nothing in it touches the samples a track's own file gets.
So the field goes in the MIX file, which is the file whose XRI text has no `SOURCE`. A file with no XRI
text at all (settings + 0x1DF or + 0x215 at 0) gets none of the seven fields. `FUN_00016c70` allows it only in
apps 2 and 9; the bat tiles run as MANUAL, app 2.

**Kept small.** The first version of these fields took 4.9 KB of the patch region, mostly from splitting and searching
text with iterators. `Phantom::tracks` is one loop over bytes, and `ChunkWriter::field` passes every value to one
out-of-line `line` function instead of being compiled again for each type of value.

## Setting the clock, locations and pauses (2026-11-08)

Read in V2.03 with the Ghidra project. Built as [Step 25](#step-25-test-file-phone-chimes-set-the-clock-location-log-no-pauses-in-bat-takes-built-2026-11-08-not-yet-installed).

**The clock chip.** The X8's clock is an I2C chip on bus 2, not the processor's own clock (no code refers to the SNVS registers).
`FUN_80dfd966` reads its date (register 0x32, 7 bytes) and `FUN_80dfd822` its time (0x33, 3 bytes), in BCD; `FUN_80dfd8a6` and
`FUN_80dfd770` set them. `FUN_80dfd608` and `FUN_80dfd65a` take and give back the bus. The stock code keeps a 10-byte record:
a two-digit year (u16), month, day, weekday (& 7), a spare byte, then a flag (bit 6 of the hours register), hours, minutes and
seconds.

**The commands.** Task 4 runs one command at a time from its table at 0x8196b714. `FUN_80dc9308(command, parameter)` stores the
command at 0x8196b2fc + 0x414 and a pointer at + 0x580, and starts the task, which runs the command and ends; `FUN_80dc9356` is
non-zero while it runs. Command 75 (`0x80dce433`) reads the clock into the record at 0x81e9adc8. Command 76 (`0x80dce469`) copies
10 bytes from the pointer and sets the clock, as the X8's own date and time menu does, then tells task 1. The patch
(`crates/x8-patch/src/patch/clock.rs`) gives these commands from the DSP task only when the recorder is stopped, task 4 is idle
and a take ended at least 1 s ago. It reads the clock first, writes the record with the chip's own weekday numbering and flag
byte (`crates/x8-patch/src/clock_record.rs`, host tests), then reads it back: a set counts only within 2 s of the phone's time.
While a command runs, task 1 ignores REC, so the phone remote holds its presses until the clock is done, and the PHONE TIME screen
reads the clock only every 5 s.

**The chip (found 2026-11-10).** The firmware's I2C traffic matches the Seiko Instruments S-35390A datasheet, so the chip is
an S-35390A or a part that takes the same commands. Its marking has not been read. The S-35390A has no register addresses:
the low 3 bits of its I2C address select what is read or written. Address 0x30 is status register 1, 0x32 is the date and
time (7 bytes) and 0x33 is the time (3 bytes), so "register 0x32" and "register 0x33" above are I2C addresses. The chip
sends the lowest bit of each byte first, and `FUN_80dfda04` reverses the bits of each byte. At start-up `FUN_80dfd67a`
reads status register 1 and resets the chip if the power-on flag (bit 0) is set. Then `FUN_80dfd726(1)` sets bit 6 of status
register 1, which selects 24-hour mode. The firmware does not reverse the bits of status register 1, so these bit numbers
are the datasheet's.

**The flag in the 10-byte record is the chip's AM/PM bit.** The AM/PM bit is bit 6 of the hour byte after the firmware
reverses that byte's bits. The flag does not select 12-hour mode. In 24-hour mode the datasheet says that the
chip accepts 0 or 1 in a written AM/PM bit, and that a read gives 0 for hours 0 to 11 and 1 for hours 12 to 23. The patch
writes 24-hour hours, and writes the flag with the value from the patch's last read of the clock.

**The phone's time during a take.** The DSP task keeps the phone's local time with the block count it was read at. For a take
with a set waiting, the GUANO hook takes the start as that time, counted on to the moment the files close, less the length. Once
the clock has been set from a chime, the bext times are the phone's local time, and `Timestamp` gets the phone's UTC offset.

**Locations.** `crates/x8-patch/src/patch/location.rs`. The GUANO hook writes the log, since the recorder's own task, closing a
take, is the only place the patch is known to use the card safely. It opens `BAT_LOCATIONS.CSV` with `FUN_80de7366` in mode
"r+", or "w+" for a new file (the stock code uses only "w+", "r+" and "r"), seeks to its size, writes, and closes it with
`FUN_80de744c`. It needs 8 KB of free stack, since what the file system uses has not been measured. The file lands in the folder
the takes are opened in: the record command opens them by bare name (`sprintf("%s", name)` from the table `FUN_80dd14e8` builds).

**Pauses.** `crates/x8-patch/src/patch/pauses.rs`. The key hook keeps REC from the recording screen's handler (`FUN_80dd4214`,
where REC in state 3 pauses) while a bat take records with the switch off. Transport 4 is a REC pause and 6 a pause by an event;
both are counted. MARK in state 3 adds a mark at the recorded position (`FUN_80df217c(0, FUN_80dae75c())`), so a MARK posted
right after a resume marks where the gap is.

## Reading files from the card (2026-11-09)

Read in V2.03 with the Ghidra project, for a bat player that reads WAV files itself. "Read" means seen in decompiled code;
"inferred" means worked out from the callers. Not yet run on a unit.

**File names are UTF-16LE, ending in a 0 unit.** Only the mode ("r", "r+", "w", "w+") is an 8-bit C string. The stock code
widens a name before opening it: `FUN_80da26b8` widens "C:\dr-1.sys" with `FUN_80de2668` and opens it with `FUN_80de7366`, and
the record command converts each take name with `FUN_80de275c`. The take file table at 0x81cbacac holds those UTF-16 names
(copied with `FUN_80de2494`). Until B253 the patch passed `BAT_LOCATIONS.CSV` as 8-bit text and read the take name as 8-bit
text, so the location log would have opened a garbled name and GUANO's `Original Filename` would have held one character.
`crates/x8-patch/src/wide.rs` converts both ways.

| Address | What it does | Arguments, result | Read or inferred |
|---|---|---|---|
| `FUN_80de7366` | Open, through a wrapper | `(path, mode)`: path relative to the current folder, or absolute ("C:\..."). Returns a FILE pointer, 0 if it fails. Builds the path in a shared buffer at 0x81900368 with no lock | Read |
| `FUN_80dfee00` | Open, the core function | `(absolute path, mode)`. No current folder and no shared buffer | Read |
| `FUN_80de74c0` | Read | `(buffer, bytes, file)`: returns the bytes read, 0 at the end or on an error | Read |
| `FUN_80de74b6` | Write | `(buffer, bytes, file)` | Read |
| `FUN_80de74cc` | Seek | `(file, unused, offset low, offset high, whence)`: whence 0 from the start, 1 from here, 2 from the end. Returns 0 or -1 | Read |
| `FUN_80de77ce` | Size | `(file, *u32)`: the low 32 bits. Returns 0 | Read |
| `FUN_80de744c` | Close | `(file)`, for files from either open | Read |
| `FUN_80de777a` | Change folder | `(path)`: the current folder, shared by every task | Read |
| `FUN_80e0d95c` | Open a folder, core | `(absolute path)` | Read |
| `FUN_80de76fc` | Open a folder, wrapper | `(path, use_path)`: with `use_path` 0 it opens the current folder | Read |
| `FUN_80de7732` | Next entry | `(folder)`: an entry, 0 at the end. On exFAT the entry is in one static buffer at 0x81d45bc4 | Read |
| `FUN_80de772e` | Close a folder | `(folder)` | Read |
| `FUN_80df51cc` | Stock RIFF parser | `(buffer, length, *data offset, flag, slot)`: returns the data size | Inferred |

**Folder entries.** An entry E has at E+0x00 a pointer to a 32-byte FAT directory entry: +0x0B attributes (0x10 folder, 0x02
hidden), +0x0E time and +0x10 date in FAT's packed form, +0x1C size. The long name is at E+0x4E in UTF-16, up to 255
characters. Only 2 folder handles exist in the whole system.

**Folders.** Takes go in `C:\SOUND` and its folders, named `FOLDER_` and a 4-digit number. Browse goes 2 folder levels deep.

**Several tasks.** The core file system has semaphores (3 s timeouts) for its file table, folder table, volume and FAT, and one
around every card transfer. The wrapper layer (open with a relative path, change folder, the shared path buffer) has none, and
the recorder, Browse and the player use it from task 4. So the bat player should open files by absolute path with the core
open, never change folder, and use only file handles after that. Reads wait for the card's interrupt, so they must run in a
task, and they can take a long time when the card retries (up to 10 tries of up to 4 s), so they should not run in the DSP task.
Reads during a take would compete with the recorder's writes.

**Reads.** One read can be any length. Runs of whole sectors go straight to the caller's buffer by DMA; a buffer that is not
4-byte aligned goes through a 512-byte bounce buffer, a sector at a time. Buffers should be 32-byte aligned. The stock player
reads 256 KB at a time on task 6.

## BROWSE's order, its file menu and FILE INFORMATION (2026-11-10)

Read in V2.03 with the Ghidra project, to answer three requests for BAT PLAYBACK: list files in BROWSE's order, open
BROWSE's menu for a file, and show GUANO on FILE INFORMATION. "Read" means seen in decompiled code; "inferred" means worked
out from callers, strings or the manual. Nothing here has been run on a unit.

**Order (read; built in B257).** `FUN_80dd04c4` builds BROWSE's list from `C:\SOUND`, 2 folder levels deep, up to 5000
entries, and sorts each folder's children with `FUN_80df469c` (introsort) at 0x80dd0832, 0x80dd0a8a and 0x80dd0c7a. The
comparator at 0x80dd0d40 compares the type word (1 folder, 1000 file), then the long names with `FUN_80de2584`, a wcscmp
on UTF-16 code units: case-sensitive, `0-9` < `A-Z` < `_` < `a-z`, no natural-number order. A new take is inserted and its
folder sorted again (`FUN_80dd1ffc`, `FUN_80dd1d78`). Hidden and volume entries are skipped; only names of 5 or more
characters ending `.wav`, `.WAV`, `.mp3` or `.MP3` are listed. `FUN_80dd6960` then groups adjacent `.wav` files that share
the stem before the last `_` with suffixes `_1` to `_6`, `_1-2`, `_3-4`, `_5-6` or `_MIX` (`FUN_80dd829c`) into a project
when `<stem>.bin` exists (table at 0x81cbf1b0, 0x2c bytes each, count at 0x81cbe7a4). Test on a unit: SOUND with `1.wav`,
`B.wav`, `Z.wav`, `_x.wav`, `a.wav` and a folder `zz` should show zz, 1, B, Z, _x, a.

**The file menu (hard).** Items: SELECT, PLAY, FILE INFORMATION, FILE DELETE, TRACK DELETE, CHANGE PROTECT, RENAME, MARK,
DIVIDE, NORMALIZE (strings, matching the manual). `FUN_811d2bd8(list, kind)` fills it: kind 0x27 all ten, 0x28 all but
TRACK DELETE, 0x29 also without RENAME, DIVIDE and NORMALIZE; 0x25 and 0x26 are folder menus. `FUN_812546f8(menu, kind,
cursor, flag)` shows it (kind at menu+0x37a0, list at menu+0x118). Its slot `FUN_817f9445` is connected at 0x812554ba to a
signal at object+0xa9c whose owner was not traced. The menu is compiled QML in BROWSE, so it cannot be drawn over the bat
screen.

The C core's list: header at 0x81911178 (+0x0a entries, +0x0e files, +0x78 current file); entries from 0x819b1a08, 0x278
bytes each (+0 type, +0x56 UTF-16 name, +0x260 parent, +0x264 first child, +0x269 FAT attributes, +0x26a date, +0x26c time,
+0x270 size). `FUN_80dd0dcc(entry)` makes an entry current and changes the shared current folder through `FUN_80dd2bd8`
(read). The `DR @` parser in `FUN_80d91138` turns an entry index into a pointer and posts it as a task-1 event with
`FUN_80dc9308(code, &ptr)`; codes 0x3e, 0x42, 0x49, 0x43 and 0x44 were seen, but which is which action is not settled.
BROWSE is opened by launcher handler 0x81733c28 (`FUN_80d68f18(bridge, 0x13)`, message 0xf73 value 3, stored as the screen
byte at 0x2a2d1) and 0x81733c60 (`DR@A` command 0x10, the list refresh), inferred.

A long press in BAT PLAYBACK could make the file current with `FUN_80dd0dcc`, open BROWSE, and come back when 0x2a2d1
leaves 3; opening the menu itself would need the +0xa9c signal emitted on the Qt task. Risks: the next take would probably be
saved in that file's folder; calling the tile handlers outside a tap may not switch the screen; the current-folder wrapper
has no lock. Unit tests first: show 0x2a2d1 and settings+0x214 on the debug line while opening BROWSE and SD CARD READER;
then call `FUN_80dd0dcc` from BAT PLAYBACK, open BROWSE, and check which row is highlighted and where the next take goes.

**FILE INFORMATION (not practical).** XRI is text in the `bext` chunk's CodingHistory (+0x264 from the chunk ID), built by
`FUN_80df6228` (`T=XRI hhhh;XRI VER=0002;MAKER=TASCAM;MODEL=X8;FW VER=...;SOURCE=...;INPUT GAIN=...`) when settings+0x1df
is on, and written by `FUN_80df68f4`. On load `FUN_80df51cc` passes it to `FUN_80df5ddc` (fields at 0x81e9b708); the Qt
bridge `FUN_80d8c488` passes the raw text to `FUN_80d4dacc`, which splits it into at most 9 lines, keeps only known keys,
and fills fixed per-track records at `DAT_80d4e878` + track x 0x48. `FUN_80d4d0e4` formats the FILE page. FILE, TRACK and
XRI are compiled QML (labels in a pool at 0x8161e95c, bound by `FUN_810fb534`, `FUN_810fb854`, `FUN_810fbc64`), with no page
table and no free-text row, so a GUANO page needs new QML. A file information view in BAT PLAYBACK (format, length, XRI from
`bext`, GUANO from `guan` with `crates/guano`) is the practical route.

## The logo screen (2026-11-10)

**Result.** The screen with TASCAM's logo above "Portacapture X8" on white can be changed. It is a Qt screen in the main
application, and its two images are 8-bit alpha masks stored in the main application's data. B257 and B258 write the Oversample bat
and "Oversample Edition" over those masks' pixels, at the same addresses and with the same sizes; the owner saw it on the
unit with B258 installed and asked for TASCAM's logo and "Portacapture X8" back, with the bat bigger. From B259 the screen shows TASCAM's logo
and "Portacapture X8" as stock, then the bat, 42 pixels high, and "Oversample Edition" below them. The lower image is a new
image in the patch, so B259 changes a literal and three `movs` instructions in the screen's constructor (see [The
change](#the-change)).

![The logo screen in B259, drawn from the patched flash image](screens/logo.png)

The same screen shows at start-up and at power-off, so both change. At power-off the screen also shows the text POWER OFF,
which is unchanged.

### Two screens at start-up

**The bootloader's screen: POWER ON, white on black. Not changed.** The bootloader draws it before the main application
starts. It is a 1-bit bitmap of the whole 320 x 480 screen (19,200 bytes), stored in the bootloader's initialised data,
which IAR's packbits format packs into 1,098 bytes at flash image offset 0xA3F4. The bootloader's start-up code unpacks that
data into DTCM at 0x20000000 with the routine at 0x60009A5C: the bitmap is at 0x20000088 and its rectangle (x0, y0, x1, y1,
16 bits each) at 0x2000513C. The function at 0x6000705E sets a 24-bit RGB frame buffer pixel to white (FF FF FF) for each set
bit, most significant bit first. The two frame buffers are in SDRAM at 0x86600000 and 0x86670800 (0x70800 bytes each, pixel
format `RG24`, set up by the function at 0x60006F3C). The packed bitmap, the unpacking routine and the drawing code are all
in flash sector 0, which every update erases and rewrites first. A mistake in sector 0 stops the unit before update mode can
start, and only SWD or the processor's USB serial download mode could recover it (see [Opening the unit and hardware
recovery](#opening-the-unit-and-hardware-recovery)). `x8fw.py pack --base` refuses any change to the first 128 KiB of flash,
which holds the boot header and the bootloader.

**The main application's logo screen: TASCAM and Portacapture X8, dark grey on white.** This is the screen that the patch
changes. Its constructor is `FUN_81259484`, which the constructor of the Qt root item, `FUN_812368a0`, calls. The root item
is a static local variable of the Qt task's entry function at 0x8172CBD8, so the Qt task builds the root item when the task
first runs, after `main()` has set the system mode. (The word at 0x8131DC58, in the RTOS task table, is the address of that
entry function.) No C++ static constructor builds the root item. The Qt task also runs in update mode, so the logo screen
probably shows at the start of update mode too (not checked).

How Qt for MCUs stores an image: the code holds a handle, a word with the address of the image descriptor. The image
descriptor has the image's colour, width, height and a list of tile descriptors. Each tile descriptor has the tile's
position in the image, its width and height, its row length in bytes, and the address of its pixels. The layout of these
descriptors is in "Launcher icons" in the [firmware map](#firmware-map-v203-in-progress).

Positions are in screen pixels from the top left corner of the 320 x 480 screen, and tile positions are in pixels from the
top left corner of their image.

| Item | Stock content | Pixels: address, and offset in the flash image | Size in pixels | Position |
|---|---|---|---|---|
| Upper image, one tile | TASCAM | 0x8132EA64, offset 0x134EA64 | 124 x 21, 1 byte per pixel | Image at x 98, y 190 (centred) |
| Lower image | Portacapture X8 | | Image 243 x 24 | Image at x 39, y 254 (centred) |
| Lower image, main tile | Portacapture X8 without the descender of the p | 0x812F4F44, offset 0x1314F44 | 245 x 21 | Tile at x -1, y -1 in the image |
| Lower image, second tile | The descender of the p | 0x81766F5C, offset 0x1786F5C | 6 x 7 | Tile at x 116, y 18 in the image |
| Text | POWER OFF (string at 0x81259BF0) | | | Centred, its bottom 90 pixels above the bottom of the screen |

- The constructor reads the two images' handles from the literals at 0x81259B80 (upper) and 0x81259B88 (lower). The
  handles are at 0x819A0448 and 0x819A040C, the image descriptors at 0x819A0434 and 0x819A03F8, and the tile descriptors at
  0x819A0410 (upper) and 0x819A03B0 and 0x819A03D4 (lower). All of these are in the SDRAM data that IAR's init table unpacks
  before `main()`.
- The static constructors 0x817E6CF8 (upper) and 0x817E0964 (lower) write each tile descriptor's layout, 0x1E498 (8-bit
  alpha), and each image descriptor's colour, 0xFF3E3E3E, the dark grey that both images are drawn in.
- The items' widths, heights and y positions are constants in the constructor: width 124, height 21 and y 190 for the upper
  image, and width 243, height 24 and y 254 for the lower one. The x bindings (0x81435249 and 0x8143532D) centre each image
  from its width.
- The POWER OFF text's visibility binding (0x815A9FDD) shows the text only while one of the screen's properties is 1, so the
  text is hidden at start-up. The constructor also sets 0xFF3E3E3E on the text item, probably as its colour.
- Each of the three pixel addresses appears once in the SDRAM data, in its own tile descriptor, so no other image uses these
  pixels. The pixels themselves are in the main application, which the bootloader copies into SDRAM unchanged.
- The other POWER OFF string, at 0x81241C48, belongs to a different screen: `FUN_81241B98` chooses "Please wait.",
  "POWER OFF" or "Please push ''MARK'' KEY" for it. Which screen that is was not traced.

### The change

**B257 and B258: pixels only.** `x8patch.py` wrote new bytes over the three stock pixel runs: the bat, 24 x 21, in place of
TASCAM's logo, and "Oversample Edition" in place of "Portacapture X8". No code or descriptor changed. B258 was installed
and showed it on the unit.

**From B259: a new lower image.** TASCAM's logo is unchanged, apart from its item's y. The lower image's item gets a new
image, `LOWER_IMAGE` in `crates/x8-patch/src/patch/logo.rs`, 243 x 120, with four tiles:

| Tile | Pixels | Size | Position in the image |
|---|---|---|---|
| The descender of the p | Stock, 0x81766F5C | 6 x 7 | x 116, y 18, flags 2, trim 0x01010101 (as stock) |
| "Portacapture X8" without the descender | Stock, 0x812F4F44 | 245 x 21 | x -1, y -1, flags 2, trim 0x01010101 (as stock) |
| The bat | Patch | 48 x 42 | x 97, y 48 |
| "Oversample Edition", Open Sans Semibold 20 px, cropped to its ink | Patch | 188 x 20 | x 27, y 100 |

The image and its tiles are static data in the patch, with the layout (0x1E498) and colour (0xFF3E3E3E) set in the data, as
the launcher glyphs do; no patch code runs for this screen. `tools/x8patch.py` makes four changes in `FUN_81259484`, each
after checking the stock value:

| Address | Stock | B259 |
|---|---|---|
| 0x81259B88, the literal holding the address of the lower image's handle | 0x819A040C | `LOWER_HANDLE` in the patch, a word holding `LOWER_IMAGE`'s address |
| 0x81259754, `movs r0, #24`: the lower item's height | 24 | 120, the new image's height |
| 0x81259784, `movs r0, #254`: the lower item's y | 254 | 206 |
| 0x8125971C, `movs r0, #190`: the upper item's y | 190 | 142 |

The widths (124 and 243) are unchanged, so the x bindings still centre both items. The y positions keep the middle of the
group where the stock group's middle was, and the bottom of the text, at y 326, is 64 pixels above the bottom of the POWER
OFF text. Before it changes the literal, `x8patch.py` checks the new image: every descriptor and tile is inside the patch or
is one of the two stock pixel runs (whose SHA-256 it checks), each tile has the 8-bit alpha layout, a stride equal to its
width and at most 5,145 pixels, and each tile is inside the image. It sets the lower item's height from the image's height.

`tools/make_splash.py` writes the bat and the text, and the layout, to `crates/x8-patch/src/patch/logo_pixels.rs` from the
Oversample logo (`about-icon.png`) and the Open Sans Semibold font. The bat is drawn from the logo's full-size image, not
scaled up from the 21-pixel bat. Each pixel's alpha is the logo's opacity multiplied by how dark the logo is at that pixel,
so the logo's black outlines and eyes are dark grey on the screen and its pale yellow ears are light grey.
`logo_pixels.rs` is committed, so a build does not depend on the Pillow or FreeType version. `make_splash.py --preview`
draws the screen from a flash image by following the constructor's literals and `movs` values to the descriptors, so it
also draws the stock screen from a stock image. Use the image from `x8fw.py unpack`, or the `-image.bin` file that
`x8patch.py` writes next to the update file:

```bash
python3 tools/make_splash.py --preview work/patch35/#PortaX8_0259-image.bin work/logo.png
```

### Risk

- B257's change was data only and could only make the logo look wrong. B259's can stop the unit: the constructor runs at
  every start, and probably in update mode too (not checked), and it reads the new descriptors. A bad descriptor would
  probably hang the Qt task, and with it the screen, at every start.
- In update mode the descriptors are in place: the bootloader copies the whole patch region into SDRAM before `main()`
  chooses the mode, and the descriptors are initialised data stored in flash. No patch code writes them. The new tiles have flags 0, which
  the launcher glyphs show the draw path leaves alone; the two copied stock tiles have flags 2, as in the stock image.
  This change is the one exception to rule 2 of [Keeping the bricking risk low](#keeping-the-bricking-risk-low): it is
  the same in every mode, because it is data and no patch code runs to check the mode.
  Even so, if the Qt task hung at a normal start, recovery would depend on update mode starting, and that has not been
  tried with this change.
- What is the same as stock: the descriptor layout, which the launcher glyphs use on the unit; the two stock tiles, copied
  field for field; and tile sizes no bigger than the stock 245 x 21 tile. What is new: an image taller than any stock
  image on this screen (120 pixels), and a constructor that reads its image from the patch region.
- Installing the official update file brings back TASCAM's screen.
- Tested on a desktop only: `x8patch.py` applies the change to the official file, the packer's checks pass, and the picture
  above is drawn from the patched image. `x8patch.py` refuses each of these: a tile's layout word set to 0, a tile moved
  outside the image, a pixel pointer outside the patch and the stock runs, a stock pixel pointer moved by one byte, the
  wrong colour, no tiles, a handle outside the patch, a wrong stock word at the literal or at a `movs`, and changed stock
  pixels.

### A bigger bat

The bat is 42 pixels high, twice the height of TASCAM's logo. A 63-pixel bat (3 times, 72 x 63) needs 2,520 bytes more,
and at B259 the patch region has 1,864 bytes left before 0x81900000. It needs something moved out of the patch region
first.

## 192 kHz stereo over USB (2026-11-11)

Whether the patch can make the X8 a 192 kHz stereo USB mic, for a phone running Oversample. Read in V2.03 with the
`work/ghidra-audio` project, the unpacked RAM runs in `work/ram`, and the reference manual. Built as [Step 39](#step-39-test-file-192-khz-stereo-over-usb-built-2026-11-11-not-yet-installed) (B263).
Confidence is marked as in `work/notes/audio.md`: high (read directly from the code), medium (one line of evidence),
low (a guess).

**Result.** It looks possible, in four parts: a run-time change to the sample rate list, three endpoint packet sizes in
the image, a guard for the 8-channel alternate settings, and code in `audio_hook` that sends INPUT 3 and 4 to USB at
192 kHz. The stock firmware refuses 192 kHz in two places (the rate list and the packet sizes), and at 192 kHz its audio
routine sends nothing to USB. The rest of the USB code works at any rate.

**Power.** Set GENERAL SETTINGS > POWER/DISPLAY > POWER SOURCE SELECT to BATTERY. The X8 then runs from its AA cells and
takes no power from the phone; the manual gives this setting for iOS devices. With AUTO, a phone that cannot supply 1.5 A
brings up the power pop-up, and answering No turns on POWER SAVE MODE, which allows only 44.1 and 48 kHz and turns phantom
power off. `FUN_80dc72dc` refuses a host rate above 48 kHz while byte +0x26A of the settings record, POWER SAVE MODE, is
set (high). How the X8 checks the USB supply is in [USB power and POWER SAVE MODE](#usb-power-and-power-save-mode-2026-11-11).

### What the stock firmware does

**USB configurations.** `FUN_80df48d0(n)` picks a configuration and `FUN_80df471c(n)` builds it at 0x2000F000. The
table lists each value of the argument n.
The device descriptor is at 0x81900060 (vendor 0x0644, product 0x8074, class 0xEF, which means it uses interface
association descriptors).

| n | Configuration | Confidence |
|---|---|---|
| 0 | 386 bytes: mass storage (interface 0) and UAC2 audio (interfaces 1 to 3). The configuration descriptor (9 bytes) and the mass storage interface (23 bytes) come from literals, then 354 bytes of audio descriptors from 0x813B69FC | high |
| 1 | Mass storage only (SD CARD READER) | high |
| 2, 3, 4 | 127 bytes built from literals. 3 sets product 0x8069 and 44.1 kHz, 4 sets product 0x806A and 48 kHz. Each packet is (rate / 1000 + 1) x 4 bytes, which fits 16-bit stereo every 1 ms, so probably UAC1. When this configuration is used is not known | medium |

`FUN_80dc72dc` chooses among them from a byte at 0x81918B48 + 0x304: 1 gives n = 1, 2 gives n = 3 or 4 by the unit's
rate, 3 and 4 give n = 0. `FUN_80dc7168` sets the byte; `FUN_80da9556` calls it with 3 for a USB mode value of 1 or 2, and
4 for 3. The sample rate plays no part.

**UAC2 audio function (n = 0).** One clock source (ID 7, internal and programmable). Interface 2 sends audio to the host
and interface 3 receives it. The endpoints are 0x84 (interface 2), 0x03 (interface 3) and 0x83, the feedback endpoint
for interface 3. The last column is the address of the wMaxPacketSize field in the descriptor bytes in the image.

| Interface, alternate setting | Format | wMaxPacketSize | Address of wMaxPacketSize |
|---|---|---|---|
| 2, alt 1 | 8 channels, 24-bit | 312 (13 frames) | 0x813B6A84 |
| 2, alt 2 | 2 channels, 24-bit | 78 (13 frames) | 0x813B6AB2 |
| 2, alt 3 | 8 channels, 32-bit | 416 (13 frames) | 0x813B6AE0 |
| 3, alt 1 | 2 channels, 24-bit | 78 | 0x813B6B17 |
| 3, alt 2 | 2 channels, 32-bit | 104 | 0x813B6B4C |

Each packet carries one 125 us microframe of audio. Thirteen sample frames per packet covers 96 kHz (12 frames, plus 1
for rate matching). 192 kHz needs 25 (24 frames, plus 1).

**Endpoint sizes at bus reset.** The table above is the descriptor data in the image, but it is not what the host
sees. At each bus reset the device callback calls `FUN_80df4a24` with the bus speed. It walks the descriptor copy at
0x2000F000 and writes each endpoint's size into both the descriptor copy and the device stack's endpoint tables at
0x8196BB9C, which the stack uses to set up the endpoints. At high speed the sizes are constants in its code: 0x138, 0x4E
and 0x1A0 for interface 2 alts 1 to 3 (`movs r5, #0x4e` at 0x80DF4B4A for alt 2), and 0x4E and 0x68 for interface 3 alts
1 and 2 (`movs r5` at 0x80DF4ACC and 0x80DF4ADE). So the packet sizes have to change in that code (high).

**Sample rate list.** The GET RANGE answer for the clock is 38 bytes at 0x20000214, in DTCM: a 2-byte count and 3
sub-ranges of {minimum, maximum, resolution}: {44100, 44100, 0}, {48000, 48000, 0} and {96000, 96000, 0}. `FUN_00014350`
handles the clock requests (its event code 0x9501 is GET RANGE, 0x501 and 0x10C are SET CUR). For SET CUR,
`FUN_00014108` checks the new rate against every rate in the list, counting from each minimum to that maximum in steps of
the resolution. If the rate is not in the list, the X8 sets 96,000 instead (literal at 0x1544C), and GET CUR then reports
96 kHz to the host. The table cannot grow where it
is: 0x20000240 holds the pointer to the USB audio state, which the USB audio code reads on every request. The table is
in the DTCM data that the start-up code unpacks from LZ77-packed flash, so it has to be changed at run time.

**Following the host's rate.** `FUN_80dc72dc` compares the host's rate (USB state + 0x34) with the unit's rate
(`FUN_80dae416`). When the two rates differ, it maps 44.1, 48, 88.2, 96, 176.4 and 192 kHz to rate indexes 0 to 5 and posts
message 0x101 with the index, which starts the stock rate change. 176.4 and 192 kHz are in that list, so following the
host's rate needs no change. When that branch does not run and the two rates have differed for 1 s, `FUN_80dc72dc` posts
message 0x1A instead, probably the pop-up asking the user to set the same rate (low). Which branch runs depends on `FUN_80da959e` and +0x26A; the manual says the unit follows
the computer's rate when no card is in, and needs the rate set by hand when a card is in.

**Feedback.** `FUN_00014182` gives the rate in frames per microframe as a 16.16 number for the feedback endpoint, and
reports an error when the whole part is 4,096 or more. 192 kHz gives 24.0 (high).

**Packet buffers.** `FUN_00014ef0` is the USB audio callback.

- Packets to the host are built in 4 buffers of 0x1A0 (416) bytes at 0x2000BE60. The copy length is channels x bytes per
  sample x (rate / 8000), plus or minus one frame (`FUN_00014cc4`), and nothing limits it to the buffer size (high).
- Packets from the host land in 4 buffers of 0x184 (388) bytes at 0x2000CB00.
- The audio routine writes the audio for the host into a ring at 0x20000254, and the callback copies packets out of it.
  The audio routine reads the ring's size in bytes from the word at 0x20004140; the callback's copy code uses the
  constant 0x3400 (13,312 bytes) for the same size. `FUN_00014b84` stores the audio routine's write offset in USB
  state + 0x5C.
- Audio from the host goes into a second ring at 0x20004180.

At 192 kHz, 2 channels of 24-bit audio need 150 bytes a packet and fit. 8 channels need 600 bytes (24-bit) or 800 bytes
(32-bit), so a host that picks interface 2 alt 1 or 3 at 192 kHz would make the callback write past the end of the
fourth buffer, at 0x2000C4E0.

**Which audio routine fills the ring.** Routine 0x11380 (DSP modes 0 and 1, 44.1 to 96 kHz) and routine 0x12A90 (DSP
mode 6) write the ring, through `FUN_00014b2c`, `FUN_00014b84` and `FUN_00014b92`. Ghidra also lists data references to
those three functions' addresses from `FUN_80fa3af0` and `FUN_80fbd8ec`, two very large functions in flash. The references
are probably constants that happen to equal the addresses (not checked). At 192 kHz a recording app runs DSP mode 2
(routine 0x12368), which never writes the ring. Routine 0x13A68 (DSP mode 3) also writes the ring and handles 4 frames a
block at 192 kHz, but DSP mode 3 is only selected when the system mode byte (`FUN_80d9ff36`) is 8, the factory test mode
(`FUN_80dc77b0`). So the stock firmware has no route that sends 192 kHz audio to USB in normal use.

### What the X8 presents over USB, and what it carries

Decoded from the 354 bytes of audio descriptors at 0x813B69FC in V2.03, and traced on 2026-11-16. One UAC2 audio
function: clock source 7 (internal, programmable), interface 1 (audio control), interface 2 (audio to the host,
endpoint 0x84) and interface 3 (audio from the host, endpoint 0x03, feedback 0x83). The host, not the X8's menus,
chooses an alternate setting: a computer's USB audio driver picks it from the format chosen there (on a Mac, in Audio
MIDI Setup), and Oversample picks it itself. In UAC2 the rate belongs to the clock, so every setting is offered at every
listed rate.

**Interface 2, audio to the host.** The descriptors are stock in every build; only the rates and what is sent change.

| Alt | Format | Packet (high speed) | Channels, in order | 44.1 to 96 kHz | 192 kHz, B263 to B275 | 192 kHz, B278 |
|---|---|---|---|---|---|---|
| 0 | No audio | | | | | |
| 1 | 8 ch, 24-bit PCM | 312 (600 from B278) | Mix L, mix R, INPUT 1 to 6 | Stock | Refused (sends nothing) | As stock |
| 2 | 2 ch, 24-bit PCM | 150 (78 stock) | Mix L, mix R | Stock | INPUT 3 and 4, high gain path only | As stock |
| 3 | 8 ch, 32-bit float | 416 (800 from B278) | Mix L, mix R, INPUT 1 to 6 | Stock | Refused | As stock |

- **The channels** are what the stock audio routine sends (0x11B94 onward, and its 192 kHz counterpart 0x12368 has the
  same values): the stereo mix (DSP state + 0xA8 and + 0xAC, 0x200103B0 and B4), then INPUT 1 to 6. Each input is the
  X8's two converters for it, high and low gain, joined by its dual-gain merge into one signal, times the input gain:
  the same signal as its 32-bit float track, so in float a sound louder than the input gain allows for goes above 1.0
  instead of clipping. Taken before the faders; INPUT 1 and 2 also pass the built-in mic's EQ. The mix follows the
  faders and pans, and lags the inputs by one frame, as stock.
- **Formats.** Float is sent as is. 24-bit is clamped to +-1, times 2,147,483,647, truncated, and the top 3 bytes,
  as stock. While the transport plays, every channel is 0, as stock.
- **Interface 3, audio from the host:** alt 1 is 2 ch 24-bit, alt 2 is 2 ch float, at 44.1 to 96 kHz. At 192 kHz
  nothing reads it.
- **Clock rates (GET RANGE):** stock 44.1, 48 and 96 kHz; from B263 also 192 kHz.

**How B278 sends the stock channels at 192 kHz** (high confidence from the code unless marked):

- **Capture.** The stock 192 kHz routine (ITCM 0x12368) never writes the USB ring, and it keeps only the last frame of
  each 4-frame block in its variables. But once a frame it calls the recorder step (`bl FUN_000177c8` at 0x127EE), with
  r0 = the DSP state and the frame index at [sp + 4], when the state holds the final mix and inputs. At start-up the
  patch copies a 68-byte stub into the ITCM after the stock code (0x31A94; the stock code ends at 0x31A92 and nothing
  refers to the rest) and points that call at it. The stub copies the 8 values into the frame's row and goes on to the
  recorder step with the registers as they came. The audio hook, which runs after the stock routine in the same
  interrupt, packs the block's 4 frames into the ring. Not settled: whether anything copies ITCM from flash again
  after start-up, which would undo the redirected call (the stream would then be silent).
- **Bigger packet buffers.** 8 channels at 192 kHz need 600 bytes a packet (24-bit) or 800 (float), more than the
  stock buffers' 416. The patch moves the 4 buffers to its own DTCM at 800 bytes each: the literal at 0x15858 with
  their address, and the stride in 7 instructions of the audio class callback and the SET_INTERFACE handler (0x14FAC,
  0x14FCE, 0x14FD8, 0x14FE2, 0x153B2, 0x153E4, 0x15416), each checked against its stock bytes first. The device stack
  opens the endpoint with the size in its endpoint record, and bus reset (`FUN_80df4a24`, called at 0x80DC6F50) sets
  those from constants, so a hook on that call then gives settings 1 and 3 600 and 800 bytes at high speed, in the
  descriptor and the records. The controller takes up to 1,024 bytes a packet without high-bandwidth mode (ITCM
  0x274CC). If any check fails, settings 1 and 3 stay refused above 96 kHz, as in B263 to B275.
- **Adding settings** (B277, withdrawn) also works: a hook on the descriptor build, a longer list for the device
  stack's lookup (0x8196BD78, count 0x8196BD7C), and sizes after bus reset. Recorded in Step 46.

### Patch plan

| Part | Change | How |
|---|---|---|
| Rate list | Third sub-range at 0x2000022E from {96000, 96000, 0} to {96000, 192000, 96000} (minimum, maximum, resolution), so it lists 96 and 192 kHz. The answer stays 38 bytes, and `FUN_00014108` accepts both rates. | Run-time write from a hook that runs before the host reads the list, for example on the call to `FUN_80df48d0` |
| Packet sizes | Interface 2 alt 2: 78 to 150. Interface 3 alt 1: 78 to 150. Interface 3 alt 2: 104 to 200. 150 bytes fits the 416-byte buffers for the host, and 150 and 200 bytes fit the 388-byte buffers for audio from the host. | The three `movs r5` immediates in `FUN_80df4a24` (SDRAM code, so a change in the image) |
| 8-channel guard | Stop interface 2 alt 1 and alt 3 from running above 96 kHz | Call hook at 0x80DC6FD8 and a wrapper for the class callback; see below |
| Audio at 192 kHz | In `audio_hook`, when the rate class (0x2A2CB) is 2: call `FUN_00014aa2(4)` every block, as routine 0x11380 does (it counts samples against the USB microframe counter for the rate feedback, and the callback sends silence until that count is steady). Then, when interface 2 is at alternate setting 2: for each of the 4 frames in the input block, write INPUT 3 as the left channel and INPUT 4 as the right into the ring at 0x20000254, 3 or 4 bytes a sample as USB state + 0x46 says, then call `FUN_00014b84` with the new write offset. An input frame is 12 words, and INPUT 3 and 4 are words 0 and 6 of each frame (high-gain path; see `work/notes/audio.md`). | Patch code, following what routine 0x11380 does |

**The 8-channel guard.** A host can choose the rate and the alternate setting in either order, so the guard has two
checks, plus a last check before each packet.

How the stock code chooses the format (high):

- SET_INTERFACE reaches the USB device callback, whose branch at 0x80DC6FB2 takes the interface number from the high
  byte of the request's value. For interface 2 it calls the handler through a `bl` at **0x80DC6FD8** (to the thunk at
  0x80DC6E48, then ITCM 0x152C8) with the alternate setting in r2. Interface 3 goes through the `bl` at 0x80DC6FEC to
  ITCM 0x15450.
- The interface 2 handler at 0x152C8 (Ghidra has no function there) sets USB state + 0x46 (bytes per sample) and + 0x47
  (channels): alt 1 gives 3 and 8, alt 2 gives 3 and 2, alt 3 gives 4 and 8. It then clears the ring at 0x20000254
  and queues the first 4 packets, each rate / 8000 x bytes x channels long.
- Class requests, SET CUR for the rate among them, and the packet-done events reach the audio class callback 0x14EF0
  through pointer words in the configuration list in `.data`, at 0x81921290, 0x8192129C and 0x819212A8 (one for each
  audio interface).

The guard:

| Check | Where | What it does |
|---|---|---|
| Alternate setting chosen after the rate | Call hook on the `bl` at 0x80DC6FD8 | If the alternate setting is 1 or 3 and the host's rate (USB state + 0x34) is above 96 kHz, call the stock handler with alternate setting 0, so no audio is sent. |
| Rate chosen after the alternate setting | Wrapper for the class callback; the patch writes its address into the three pointer words at start-up, before USB starts | For SET CUR of the rate (event codes 0x501 and 0x10C) above 96 kHz while interface 2's last alternate setting is 1 or 3, pass 96,000 to the stock code. The device callback stores that setting at 0x81918B48 + 0x2F7 + the interface number (`strb` at 0x80DC6FC8) before it calls the handler. USB state + 0x47 is no help here: alternate setting 0 leaves it as it was, so it can still say 8 after an 8-channel stream has ended. The stock code does the same for a rate that is not in the list, so GET CUR then reports 96 kHz. |
| Last check | The same wrapper, on event 1 (a packet to the host has been sent) | If channels x bytes x (rate / 8000 + 1) is more than 416, return without calling the stock code, so the stream stops before anything is written past the buffers. |

The first check is the same kind of hook as the patch's other call hooks. The rate list and the wrapper's pointer words
would add to the two run-time changes the patch already makes (see FIRMWARE.md, "Kinds of hook"). Like every hook, the
wrapper has to read the system mode byte first and call the stock code unchanged in update mode. The 4 packets that the interface 2 handler queues are read from
the buffers, not written, so they cannot overwrite memory.

Still to check before a build:

- What happens to audio from the host at 192 kHz, with nothing reading its ring at 0x20004180.
- Whether INPUT 3 and 4 need gain before they go to USB. The patch would send the high-gain samples without the
  dual-gain merge.
- Whether a host can change the rate while a take is recording, and what the stock code does then.

### Oversample

Changed in Oversample commit `b2bf6a1` (2026-11-11, not pushed). Before it, the USB plugin and stream could not use the X8:

- For a UAC2 device the plugin set the channel count to 1. It now reads bNrChannels from the AS_GENERAL descriptor.
- It took the input alternate setting with the highest rate. It now prefers 2 channels, then 1, so the X8 gets alt 2.
- With no rate given it asked for 384 kHz, which the X8 replaces with 96 kHz. It now reads the GET RANGE answer and asks
  for the requested rate or the highest listed rate below it.
- For UAC2 it set the rate only when the class-specific endpoint descriptor's bit 0 was set, which is UAC1's meaning, so it
  never set the X8's rate. It now uses the clock source's controls.
- Its clock requests named interface 0 in wIndex; the X8's audio control interface is 1 (interface 0 is mass storage).
- An output or feedback endpoint's class-specific descriptor could add an entry with the last input endpoint's address,
  and the feedback endpoint 0x83 could be taken for audio. Both are fixed.
- The stream read every sample as 16-bit. It now takes the bytes per sample from the descriptor and keeps the top 16 bits
  of 3- and 4-byte samples, since Oversample writes USB recordings at 16 bits.
- Since then (a1cf9df and 4b71a26, 2026-11-11 and 12) it records USB audio at the device's own depth, up to 32-bit
  float. From `c302cd4` (2026-11-16) it takes 32-bit float stereo from B276 and later: see Step 45.

## The settings record's spare bytes (2026-11-20)

Read from V2.03 in Ghidra; not checked on a unit (Step 52 check 2).

- The settings record is 0x1000 bytes at 0x81E8C87C. `FUN_80da2778` (save) adds up its first 0xFFC bytes one at a
  time, stores the sum as a word at + 0xFFC, and writes the whole record to the next of 16 flash slots.
  `FUN_80da0774` (load) reads a whole slot back into the same place and accepts it when the sum and the signature
  at its start match. Both keep a copy of the record at 0x81E8D87C.
- The highest offset that the save, the load and the defaults (`FUN_80da4230`, and the save's own defaults branch)
  write is + 0xB61. The defaults clear the whole record first. No literal in the firmware holds an address between
  + 0xB62 and + 0xFFB. Code that reaches the record with a computed offset would not show in that search, so
  "unused" is likely, not proven.
- **Presets (read later the same day).** The block at 0x81E8687C is a second flash record of 0x4000 bytes (flash id
  0x1FA, four slots, byte sum at + 0x3FFC, signature `X8USET` at + 0x3000): three preset slots of 0x1000 bytes at
  + 0, + 0x1000 and + 0x2000, with a "slot in use" byte each at + 0x300C. Saving a preset (`FUN_80da8ec4`) copies the
  whole live settings record into a slot. Loading one (`FUN_80da8f62`) copies the slot over the whole live record and
  then puts back only + 0x14 (4 bytes), + 0x1D8, + 0x1D9 and 8 bytes at + 0xADE. So a preset carries every byte of
  the record's tail, and loading one replaced the bat app's 16 bytes until B284, which keeps its own copy from
  start-up. This also shows that the stock code copies the tail around without reading it.
- The patch uses + 0xFE0 to + 0xFEF, the far end from the stock fields, and from B290 + 0xFDE and + 0xFDF for the
  clock's UTC offset.

## The built-in speaker (2026-11-20)

Read from V2.03 in Ghidra; nothing here has been measured on a unit. Confidence: high for the two functions' logic,
which was read from their code; medium for what each FPGA bit does in the hardware; low where marked.

- **The setting.** GENERAL SETTINGS > SPEAKER is settings + 0x1BB (0x81E8CA37); the defaults function `FUN_80da4230`
  writes 0 (off). Headphones plugged in is the byte at 0x81D659C0 (`FUN_80daca38`), line out at 0x81D659C7
  (`FUN_80daca40`).
- **The switch, `FUN_80da0024`.** It has ten callers. `FUN_80da98e0` calls it as an app screen opens; the others were
  not read, and are assumed to cover jack events and transport changes. In apps
  other than the tuner and metronome the speaker plays only when SPEAKER is on, no headphones are in, the DSP state's
  playback byte (ITCM state + 0x62D, read through the thunk at 0x80D9FEC8) is 1 and the byte at + 0x631 is 0. So the
  stock speaker plays files and never the inputs. The tuner and metronome (apps 7, 8, 10 and 11) skip the playback
  test, so they play their live output through the speaker: the speaker is fed from the same DAC output as the
  headphones.
- **Speaker on:** FPGA register 8 mask 0x80 = 1, register 8 mask 0x08 = 0, the limiter entry at 0x819216E0 on
  (`FUN_80dcfd14(1)`), then, if the flag at system block 0x81969498 + 0x942 says the amplifier is off: register 8
  mask 0x20 = 1, 100 ms, register 10 mask 0x10 = 1. **Speaker off:** the limiter entry off, register 10 mask 0x10 = 0,
  register 8 mask 0x20 = 0, register 8 mask 0x08 = 1. All through the FPGA write `(reg, mask, value)` at table
  0x819212B4 + 0x20.
- **The limiter (low confidence).** 0x819215A0 holds nine 0x28-byte entries. `FUN_80dcfdf0` sets entries 0 to 7 per
  input (and linked pairs), and the rate change `FUN_80dcf860` loads per-rate values into all nine. The ninth, at
  0x819216E0, is switched with the speaker and gets the word 0x70000000. That it is a limiter is a guess from the
  per-input entries; the code that reads the entries was not found. If it runs in the stock DSP, it comes before the
  patch's audio hook replaces the output block, and does not limit the bat app's sound. The app's own output ceiling
  applies.
- **The output stage, `FUN_80d9ff82`.** Register 10 mask 0x01 is 1 when headphones or a line out plug are in, or when
  SPEAKER is on and the transport byte (0x8196A3E5) is 0. With nothing plugged in, the stock firmware turns the output
  stage off from record standby to the end of a take. The function then sleeps 200 ms.
- **Power-off** (`FUN_80dca8b8`) clears register 8 masks 0x80 and 0x20 and register 10 masks 0x10 and 0x01.
- Register 8 mask 0x04 (settings + 0x252, message 0xF30) is not part of this and is still unidentified.

**The patch (B281, `patch/speaker.rs`).** Two `bl` sites are retargeted, so the stock functions do the switching:

| Site | Stock call | The hook returns |
|---|---|---|
| 0x80DA00C6 in `FUN_80da0024` | The playback byte's getter | 1 while the bat app's sound is the output and the app has sound for the speaker; otherwise the stock byte |
| 0x80D9FF9A in `FUN_80d9ff82` | The transport byte's getter | 0 in the same case, so the output stage stays on during a take; otherwise the stock byte |

"The bat app's sound is the output" means a bat screen is open at 176.4 or 192 kHz, the only case in which the audio
hook writes the output block. The DSP task tells the app about the speaker on each pass (`BatApp::set_speaker`: SPEAKER
on, no headphones, no CPU test) and only then sets the flag the hooks read, so the app is already silent in 1:1 before
the amplifier comes on. Task 1 runs `FUN_80da0024` (and `FUN_80d9ff82` during a take) from the key hooks whenever the
hooks' answer has changed, about 15 times a second when idle, and before it closes the bat screen. Those calls sleep
for 100 ms as the speaker comes on and 200 ms for the output stage, inside the key hook. The DSP task makes the same
calls before it closes the screen for a pop-up, because a pop-up installs its own key handler and the key hooks do
not run under it. The stock firmware also calls `FUN_80da0024` from the system task (`FUN_80dbe324`).

## Channel names and an input report over USB (2026-11-27)

A design from reading V2.03, built in B289 ([Step 58](#step-58-test-file-names-for-the-8-usb-channels-and-an-input-report-over-usb-built-2026-11-27-not-yet-installed)). Nothing here has run on a unit.

**Why.** Over USB the X8 sends 8 channels and names none of them: the capture terminal and the three stream
settings all have `iChannelNames` 0 (see [What the X8 presents over USB](#what-the-x8-presents-over-usb-and-what-it-carries)).
A host shows "channel 5" for INPUT 3. The patch can name the channels in the standard UAC2 way, and answer one
vendor request with the input settings, without a new hook site.

### What the stock firmware does

- **The device callback.** `0x80DC6F00` (Ghidra has no function there; `tools/ghidra/q.sh rawdis 0x80dc6f00 170`
  decodes it) is the NXP stack's device callback, `(handle, event, param)`. Its `tbb` table at 0x80DC6F14 has 22
  entries: event 1 bus reset, 9 SET_CONFIGURATION, 10 SET_INTERFACE, 11 device descriptor (`0x80DF49C8`), 12
  configuration descriptor (`0x80DF49D4`), 13 string descriptor (`0x80DF49EA`), 21 GET_CONFIGURATION, 22
  GET_INTERFACE. Every other event returns 1 (high).
- **Where the stack finds it.** The class config list is at 0x81918E54 in `.data`: the class list (0x81921284), the
  device callback (0x80DC6F01) and the class count (4). `FUN_80dfae1c(handle, event, param)` calls the callback
  through the word at 0x81918E58 on every event. The USB task passes the list's address as r1 to the class init call
  at 0x80DC70A0, which `usb_init_hook` already replaces. `work/ram/sdram-81900000.bin` has the three words (high).
- **String descriptors.** Event 13's param is the buffer pointer (+0), the length (+4), the language (+8, 16 bits)
  and the string index (+0xA). `0x80DF49EA` answers index 0 to 4 from the table at 0x8196BE00 and returns 5 (stall)
  for anything else. The strings are the language list, `TASCAM`, `Portacapture X8`, `0123456789ABCDEF` and
  `Mixcast 4 CONTROL` (high).
- **Vendor requests.** `FUN_80e2252a` is the stack's control request handler. A request with bit 6 of
  `bmRequestType` set goes to `FUN_80dfae1c` as event 0x13 (19), with param = the setup packet pointer (+0), the
  buffer pointer (+4), the length (+8) and a setup-stage flag (+0xC). The stock callback returns 1 for event 19, which
  the handler does not treat as a refusal: for a request to the host it then sends `wLength` bytes from address 0
  (medium; not tried). A device-to-host request reaches the callback only at the setup stage.
- **Channels 3 to 8 are inputs, not tracks.** They are the six merged inputs at 0x20010358 + 4i (DSP state + 0x50),
  which the merge writes for input i + 1. Tracks read them through pointers that INPUT SELECT sets
  (`work/notes/audio.md`), so INPUT SELECT does not change what USB carries.
- **Each input's source**, as the stock XRI text names it (`FUN_80df6ba0`):

  | Input | Source | From |
  |---|---|---|
  | 1 and 2 | `INT MIC` when system state + 0x947 (0x81969DDF) is 1, else `PLUG IN` | `FUN_80da6efa` |
  | 3 to 6 | `LINE IN` when settings + 0x258 + (input - 3) is 0, else `EXT MIC` | `FUN_80df6ba0` |
  | 5 and 6 | `EXT IN` while the byte at 0x2A2CF is 1 | `FUN_80dcfa78` sets it to 1 with its case 7 routing and 0 with case 6 |

  `USB` is a track source only (INPUT SELECT value 5): audio from the host, which is not on channels 3 to 8.

### The design

No new hook site. All of it is skipped in update mode (system mode above 1), like the rest of the USB patch.

| Part | Change | How |
|---|---|---|
| Device callback | The word at config list + 4 points at the patch's wrapper | In `usb_init_hook`, r1 is the list. Replace the word only if it holds 0x80DC6F01. The wrapper answers event 13 for its own string indices and event 19 for its own request, and passes everything else to the stock callback unchanged |
| `iChannelNames` | 16 in the capture terminal (ID 4) and in the two 8-channel stream settings | In `usb_reset_hook`, after the stock function: bytes 108, 157 and 249 of the configuration at 0x2000F000, each only if its descriptor starts with the stock bytes (`11 24 02 04`, `10 24 01 02`, `10 24 01 02`) and the wrapper is in place. Not tied to the speed or the bigger buffers. The 2-channel setting keeps its left and right channel config |
| Reply buffers | One for a string, one for the report | In `.dtcm`, as the packet buffers are, for the USB controller's DMA |

**The strings.** Index 16 to 23, in any language, one for each channel: `Mix L`, `Mix R`, then `Input 1: INT MIC` to
`Input 6: EXT IN`, with each input's source from the table above, read when the host asks. A host that reads strings
only when the X8 is plugged in keeps the old names after a change on the X8.

**The vendor request.** `bmRequestType` 0xC0 (device to host, vendor, device), `bRequest` 0x58, `wValue` 1,
`wIndex` 0. The answer is 28 bytes (fewer if `wLength` is smaller):

| Byte | Meaning |
|---|---|
| 0, 1 | `X8` (0x58, 0x38) |
| 2 | Report version, 1 |
| 3 | Length of the report, 28 |
| 4, 5 | Patch build, little-endian |
| 6 | Bit 0: inputs 1 and 2 are the built-in mics. Bit 1: PHANTOM VOLTAGE is 24 V |
| 7 | MS DECODE: 0 off, or the pair it decodes, 1 to 3 |
| 8 to 13 | Source of INPUT 1 to 6: 0 not known, 1 `INT MIC`, 2 `PLUG IN`, 3 `EXT MIC`, 4 `LINE IN`, 5 `EXT IN` |
| 14 to 17 | Phantom power for INPUT 3 to 6, as switched: 0 off, 1 on |
| 18 to 23 | INPUT SELECT for tracks 1 to 6: 1 INPUT 1-2, 2 INPUT 3-4, 3 INPUT 5-6, 4 EXT IN, 5 USB |
| 24 | Tracks turned on in MANUAL, bit 0 for track 1 |
| 25, 26 | MIC TRIM for MIC L and MIC R, 0 to 6 for -3 to 3 dB |
| 27 | 0 |

A later version may add bytes after these and raise byte 3. Input gain and level are not in the report: where the
X8 keeps them outside the XRI text is not known.

**Risk.** The wrapper runs on every USB device event, in the USB task. A fault in it could stop USB audio and the
card reader until the next start; recording to the card does not depend on it.

## USB power and POWER SAVE MODE (2026-11-11)

How the X8 decides that a USB supply is too weak, what the pop-up then changes, and how the patch runs the X8 from its
cells instead of turning on POWER SAVE MODE. Read in V2.03 with the `work/ghidra-phantom` project. Built as [Step
40](#step-40-test-file-the-cells-take-over-from-a-weak-usb-supply-built-2026-11-11-not-yet-installed) (B266).

**Result.** The X8 reads the phone's USB-C current advertisement from a USB-C port controller on I2C. Below 1.5 A, with
POWER SOURCE SELECT at AUTO, it asks "Is the AC adapter 1.5A or more?". Answering No turns on POWER SAVE MODE. Most phones
advertise USB's default current (500 or 900 mA), so a phone almost always brings up the question. POWER SOURCE SELECT =
BATTERY avoids it: the X8 then takes no power from USB and makes no check. From B266 the patch makes AUTO do the same
when the supply is weak and the cells pass the stock firmware's own check.

### The settings

In the settings record at 0x81E8C87C (`FUN_80d9ff40`, see `work/notes/phantom.md`):

| Offset | Setting | Message that sets it | Confidence |
|---|---|---|---|
| +0x1D8 | BATTERY TYPE: 0 alkaline, 1 Ni-MH, 2 lithium (indexes the threshold tables below) | not traced | medium |
| +0x1D9 | POWER SOURCE SELECT: 0 BATTERY, 1 AUTO. The factory defaults (`FUN_80da7794`) write 1, and the manual says AUTO is the default. | 0xF20, which also calls `FUN_80da9614` and updates menu item 0xD | high |
| +0x26A | POWER SAVE MODE: 0 off, 1 on | 0xF63 | high |
| +0x20 | CONTRAST, 0 to 20 | 0xF61 | high |
| +0x21 | BRIGHTNESS: 1 LOW, 2 MID, 3 HIGH (backlight PWM 5, 35 or 55) | 0xE22 | high |
| +0x26 | BACKLIGHT, signed seconds: 0 OFF (always dim), 5, 10, 15, 30, -1 ALWAYS | 0xF60 | high |
| +0x26B to +0x273 | The settings POWER SAVE MODE overrides, saved while it is on: BACKLIGHT (+0x26), BRIGHTNESS (+0x21), CONTRAST (+0x20), indicators (+0x250), phantom power for inputs 3 to 6 (+0x254 to +0x257) and +0x189 | 0xF63 | high |

Turning POWER SAVE MODE on (0xF63 with 1) saves those settings, then sets BACKLIGHT to 30 s, BRIGHTNESS 2 (MID),
CONTRAST 10 and indicators 1, and turns phantom power off. Turning it off puts them back. While it is on,
`FUN_80dc72dc` refuses a USB host's rate above 48 kHz, and messages 0xF61 (CONTRAST) and the remote's phantom command
answer with error 0x1F. BACKLIGHT is saved in one byte and put back zero-extended, so ALWAYS (-1) comes back as 255 s.
(Before 2026-11-12 this section had CONTRAST and BRIGHTNESS the other way round; `work/notes/backlight.md` has the
evidence.)

### The power path

`FUN_80da9614(auto)` writes FPGA register 3 bit 0x04 through the FPGA driver table at 0x819212B4 (+0x20 writes register,
mask and value; +0x2C reads register and mask). The bit is 1 when the argument is 0. Message 0xF20 calls it with 1 for
AUTO and 0 for BATTERY, so the bit set means "run from the cells only" (medium: the names fit, but nothing has been
measured). `FUN_80da9582` is true when FPGA register 2 bit 0 is 0; the button poll posts that, debounced, as kind 5
"external power present".

**Battery Empty.** Task 1's kind 5 handler acts when external power appears with POWER SOURCE SELECT at BATTERY. If the
cell level is above the threshold for the BATTERY TYPE ({102, 102, 112} at 0x81726D6C) it keeps the cells
(`FUN_80da9614(0)`). Otherwise it shows pop-up 0x24 ("Battery Empty / POWER SOURCE SELECT / BATTERY → AUTO") and posts
0xF20 with 1 (AUTO). The firmware's "Battery is overheated / Change to USB power supply" path is not traced.

**At start-up.** Every normal start, and a reset to factory defaults, calls `FUN_80da3de0(1)` (from `FUN_80da0164`),
which writes 1 (AUTO) to POWER SOURCE SELECT and enables the USB power path. So POWER SOURCE SELECT is BATTERY only until
the X8 is turned off, whatever was saved (medium-high: read from the code, not tried).

### The cell level

Task 10 (`FUN_80dacac0`) reads ADC1's result register R0 (0x400C4024) every 10 ticks. Three readings in a row are kept;
the low byte, with one step of hysteresis, goes to the button poll's state at 0x81968664 + 0x28 and is posted as kind 3
(input event type 6, which `work/notes/input.md` had called the volume). A reading under 36 counts as no cells. Task 1
keeps the level at 0x8196A3ED (state 0x8196A3E0 + 0xD) whatever the power source. While the X8 runs from the cells it
also keeps it at + 0xC, counts readings at or below a second table ({96, 96, 106} at 0x81726D68), and after about 100 of
them posts the battery warning, up to 6 times. A third table, {110, 110, 116} at 0x81726D70, is not traced. The units are
not known: if the ADC runs at 8 bits from 3.3 V through a divider of about 4 to 1, 102 is about 5.3 V for 4 cells, 1.32 V
each (low).

### The supply check

The button poll (task 9, `FUN_80dacd08`) checks the supply every 50 scans, when the system state is not 0, the system mode
is 0, and some other conditions hold:

1. If `FUN_80da9582` is true, it reads the supply current with `FUN_80df50d0`: two bytes from register 8 of I2C device 9
   (the device's address is in a table filled at run time). If bits 7 and 6 of the second byte show something attached,
   bits 5 and 4 of the first byte give the current: 01 is 1,500 mA, 11 is 3,000 mA, and 00 or 10 is 500 mA. This is the
   register layout of TI's TUSB320 USB-C port controller (register 8: the current the other end advertises; register 9:
   the attached state), so the chip is probably a TUSB320 or a part that copies it (medium).
2. It also reads `FUN_80dc72ce`, a flag that the USB task sets when the processor's USB PHY detects a charging port
   (BC1.2: `FUN_80dc72dc` sets USB1_CHRG_DETECT at 0x400D81B4 and waits up to 80 ms for CHRG_DETECTED in
   USB1_CHRG_DETECT_STAT at 0x400D81D0). A phone acting as host is a standard port, so this flag stays 0.
3. Three equal readings in a row, below 1,500 mA with no charging port, post input event type 11 (kind 8) with value 0,
   once. When the supply is 1.5 A or more again, or `FUN_80da9582` turns false, it posts value 1.

Task 1's message loop (`FUN_80d6c9f0`) handles kind 8: value 0 closes any open pop-up (`FUN_80dbd620`) and shows Qt's
confirm dialog 4 (`FUN_80d9601c(4)`), the "Is the AC adapter 1.5A or more?" question. Value 1 posts UI event 0x26. The
dialog's answer reaching message 0xF63 is not traced. Kind 8 was called "battery" in `work/notes/input.md`; it is this
supply check.

Also: the configuration descriptor declares the X8 self-powered with a maximum of 200 mA (bmAttributes 0xC0, bMaxPower
0x64), whatever the power source setting.

### The patch: AUTO runs from the cells when the supply is weak

Two ways were weighed:

- **Writing the power path bit directly** (`FUN_80da9614(0)`) leaves the setting at AUTO, but stock code also writes the
  bit (message 0xF20, the kind 5 handler, `FUN_80de8d6a`, `FUN_80de9138`, `FUN_80de8d98`, `FUN_80da3de0`), and could undo it
  without the patch seeing.
- **Posting message 0xF20 with 0 (BATTERY)**, as the stock firmware does in the other direction, goes through the stock
  path: the setting, the menu item and the power path agree, and the stock Battery Empty check covers the cells from then
  on. Built this way.

What B266 does, in `patch/power.rs` (decisions in `x8_patch::power_source`, with host tests), while the bat app's switch
`Run from batteries on weak USB` (SETTINGS > Record) is on, as it is at every start:

- The level is the low byte of the battery task's newest reading (0x8196869C) from B272; before, it was the byte task 1
  keeps at its state + 0xD, which can be about 5 minutes old (see the next section).
- The key hooks see kind 8 with value 0. With a known BATTERY TYPE and a cell level above the same threshold the Battery
  Empty check uses (and not 0 or 0xFF), the patch swallows the event (kind 9). In AUTO it also posts 0xF20 with 0
  (BATTERY). If the setting is already the BATTERY the patch set, as after an unplug and replug, it only swallows the
  event. Otherwise the stock question appears, as before.
- On each kind 3 event after that, it counts the events in a row whose level is not above the threshold. If the setting
  is still BATTERY and the count reaches 100 (about 7 s; before B272, one event was enough), it
  posts 0xF20 with 1 (AUTO) and clears the stock check's latch (0x819686B8, poll state + 0x54), so that the check posts
  again and the stock question appears. Without that, the check would stay quiet and the X8 would take full power from
  the phone. From then until the X8 is turned off, the patch leaves every weak supply to the stock question, so cells
  that recover once unloaded do not take over again and the setting does not flip back and forth.
- At power-off, `power_off_save_hook` saves AUTO in place of the BATTERY the patch set. The stock start-up sets AUTO
  anyway; this keeps the saved record the same as the user's choice. A setting the user changes is left alone: the patch
  only acts while the setting is still the one it set.

Turning the switch off while the patch has set BATTERY sets AUTO again and clears the latch, as when the cells fail,
but without giving up: turned on again, it answers the next weak supply.

B264, built the same day and never installed, went back to AUTO without clearing the latch or giving up.

Limits: the key hooks see kind 8 only while the LAUNCHER, an app screen or the recording screen is up. On other screens,
or with a pop-up open, the stock question appears. After unplugging the phone the X8 stays on its cells until power-off
or a change of setting, so a 1.5 A charger plugged in later in the same session is not used until then. How the
question's Yes and No reach message 0xF63 is not traced.

Not known: whether the ADC reads the cells or the supply rail while USB power is in use. If it read the rail, a unit with
no cells on a phone would pass the check and lose power when it switched. The Battery Empty check is no evidence either
way, since it runs in BATTERY, where the cells feed the rail. Task 10 treats a reading under 36 as no cells, which only
makes sense for a reading of the cells, since the rail cannot be near 0 while the firmware runs; that is the best sign so
far (low to medium). Task 1's on-cells branch also needs its state + 0xE to be 1, set by kind 4 (input event type 7, bit
0 of a switch byte the button poll reads); what that bit means is not known. Step 40's checks test this first.


### The cell level task 1 keeps can be 5 minutes old (found 2026-11-13)

Read in V2.03; nothing here is tried on a unit. Up to B271, while the patch had the X8 on its cells with a phone on USB,
it went back to AUTO when the cell level at task 1's state + 0xD (0x8196A3ED) was at or below the stock threshold. Task 1 stores
that byte from every kind 3 message, but the battery task (`FUN_80dacac0`, state at 0x81968664) does not always put a
new reading in the message:

- Task 1 handles kind 3 in one of two branches (0x80D6D8DA). With state + 0xE = 1 and state + 0xF = 0 (on cells, no
  external power) it calls `FUN_80dac9f4(0)` and runs the stock low battery count: the level at or below a second,
  lower threshold ({96, 96, 106} by BATTERY TYPE, at 0x81726D68; the patch and the Battery Empty check use {102, 102,
  112}) for about 600 messages in a row ends in the power-off sequence `FUN_80dcf588`. Otherwise it calls `FUN_80dac9f4(1)`
  and does not count.
- `FUN_80dac9f4` stores its argument in the battery task's state + 0xD. With 0 there, every message has a new reading.
  With 1, the task copies a new reading into the message only when the flag at its state + 0xB8 is set, and it sets
  that flag once in 4,168 messages (the counter at + 0xB0 against 0x1047, 0x80DACB58 to 0x80DACB84). At about 70 ms a
  message that is about 5 minutes (the 70 ms is from `work/notes/backlight.md`, not timed).
- The newest reading is always in the battery task's state + 0x38 (0x8196869C, a halfword stored on every pass at
  0x80DACAE4), whichever branch task 1 takes.

So if the Debug info strip shows `cells only 0` with a phone on USB (Step 41 check 7), a build up to B271 can be about
5 minutes late in going back to AUTO, and the stock low battery power-off does not run in that state either. Cells that
give out inside those minutes would cut the power, during a take if one is open. If the strip shows `cells only 1`,
task 1 takes the first branch and none of this applies.

From B272 the patch reads the level from 0x8196869C in place of 0x8196A3ED, for the weak supply's answer and for going
back to AUTO. That reading is not smoothed (the battery task holds a posted level that moves by 1), so the patch goes
back to AUTO only after 100 kind 3 events in a row with a level that is not above the threshold
(`x8_patch::power_source::LOW_READINGS`, about 7 s). The stock firmware counts the same 100 before each step of its own
low battery count, against its lower threshold, so the patch acts 6 levels before the stock power-off would start counting. The patch writes nothing to the stock firmware's memory for this. The stock low battery power-off
still does not run in that state: after the patch sets AUTO, the X8 takes its power from USB.

## Switching between the gain paths (2026-12-05)

Read in V2.03 with the Ghidra project; the release was checked against one recording (see
[HARDWARE.md](HARDWARE.md#32-bit-float-and-the-two-gain-paths)). The two switches below are built in B299
([Step 67](#step-67-test-file-two-switches-for-the-high-gain-and-low-gain-paths-built-2026-12-05-not-yet-installed))
and **have not been tested on the unit**.

**The problem.** A single thump puts an input on its low-gain path for 0.4 to 1.3 s at 192 kHz (longer at
high LEVEL settings). While it is there, its noise is up to D dB higher (D = LEVEL/2), mostly above 40 kHz,
which hides quiet bat calls.

**How the stock code decides.** For each channel i, the merge state block at ITCM 0x29CAC + 0x48 × i holds an
envelope of abs(B) at + 0x2C. It takes any louder sample at once and otherwise falls by
`env = r × abs(B) + (1 − r) × env`, with r at + 0x1C and 1 − r at + 0x20. The input fades to B when the envelope
rises through the level at + 0x30, and back to A when it falls through the level at + 0x34. Both levels are on B's
own scale: 10^((−3 − D)/20) and 10^((−9 − D)/20), that is −3 dBFS and −9 dBFS of A.

**Who writes these fields.** Only `FUN_000173c8(channel, gain)` (ITCM 0x173C8), found with `refsin` over the whole
state block and the disassembly:

- It writes the two levels for the one channel it is given, and r and 1 − r (and the attack, 1.0 and 0) for all six
  channels, with r = 2 / (1 + 2 fs × 0.3 / ln 10) and fs from + 0x614. The 0.3 is the float literal at 0x17780.
- For inputs 3 to 6 while the byte at + 0x630 is 0 (MANUAL among others), D comes from the gain. For inputs 1 and 2,
  and for every input while + 0x630 is 1, D is the fixed gap at + 0x00 and the formula for the levels has another term
  (not worked out). The switches below change inputs 3 to 6 only, and only while + 0x630 is 0.
- Its only caller is the veneer at 0x80DCF840 (`ldr.w pc,[pc,#0]` with the literal 0x000173C9 at 0x80DCF844), and the
  veneer's only caller is the input gain change `FUN_80dcfb90`: every input's branch goes to one `bl` at 0x80DCFCE4.
  EXT IN's branch skips it. No other word in the image holds 0x000173C9.
- A sample rate change (`FUN_00015c78`) does not call it, so r stays as it was worked out for the old rate until the
  next gain change. That is stock behaviour.

The envelope is updated once per input block (4 frames at 176.4 and 192 kHz, 2 at the lower rates), in the audio
routines at 0x11380 and 0x12368, with r worked out for one update per sample. So the stock fall is 20 dB in 1.2 s at
192 kHz and should be 20 dB in 0.6 s at 96 kHz and below (that rate not checked).

**The hook.** The literal at 0x80DCF844 points at `merge_gain_hook` (a pointer word in `x8patch.py`, stock value
0x000173C9). In a normal start the hook turns interrupts off, calls the stock function, keeps the two levels it wrote
for that channel, and, when a switch applies or applied until now, writes the patch's values for inputs 3 to 6. In any
other system mode it only calls the stock function. The stock function runs with interrupts off: a few microseconds of
float maths and `powf`, which the audio interrupt's three DMA blocks (62.5 µs at 192 kHz) cover. The DSP task
(`gain_switch::follow`, each pass, and from the tick when there is no DSP task) writes the values again when a
switch, the open app or the sample rate changes, also with interrupts off, so neither writer can put back levels kept
before the other's latest stock call. The hook runs from start-up, before ITCM holds the patch's libm, so it uses
none: the release needs one division and the levels are the stock ones times a constant.

**When they apply.** Only while BAT DETECTOR owns the open app (the same test as the MIX file switch). On leaving it,
the DSP task writes the stock release for the rate and the levels the stock code last wrote.

**Faster return to high gain.** r for a fall of 20 dB in 0.3 s of real time at every rate:
r = 2 / (1 + 2 (fs / frames per block) × 0.3 / ln 10). That is 4 times the stock speed at 176.4 and 192 kHz and twice
at the lower rates. The levels are unchanged. With 6 dB between them the envelope needs 90 ms to fall from one to the
other, so a steady 20 Hz sound (peaks of abs(B) 25 ms apart, 1.7 dB of fall between them) still keeps the input on
the low-gain path; the host tests simulate this at all six rates. A single peak at −3 dBFS now holds the input on B
for about 0.09 s at 192 kHz instead of 0.36 s, and a peak at 0 dBFS for 0.14 s instead of 0.54 s.

This switch does not move the levels, but it can still cost a clip that stock would not: a second loud sound that
comes 0.1 to 1 s after the first now finds the input back on A and goes through the 10 ms fade again, as the first
one did. Stock, it would have found the input still on B.

**High gain up to −1 dBFS.** Both levels times 10^(2/20): the input fades to B at −1 dBFS of A and back below
−7 dBFS, with the same 6 dB between them. The fade takes 10 ms, so a sound that rises by more than 1 dB within that
time clips A while A still has most of the weight (stock: 3 dB). The patch leaves a channel's levels alone unless the
stock ones are 0 < back < to B < 1, and refuses the raised level if it would reach A's full scale.

**GUANO.** As a take from BAT DETECTOR starts, the patch keeps which switches are in effect in every input 3 to 6;
the take's track files of those inputs get three `X8Bat|Dual ADC` fields when either is ([GUANO.md](GUANO.md)). A
switch counts only if its values were written: the faster release needs the sample rate, and the raised levels need
stock levels the patch expects, which the stock code writes on an input's first gain change. A switch changed during
the take changes the merge at once, but the fields describe the start of the take.

**Room.** The patch region had 288 bytes free at B298; this needs about 2.4 KB. B299 moves two things out of the
app's buffers in the patch region to uncached SDRAM between the CPU test's logs and the time expander's storage: the
CPU test's state (`bat_app::CpuTest`, 2,136 bytes, at 0x87EFF000), touched once per redraw while the test runs, and
the detector history's column times (`bat_app::HistoryCentres`, 1,280 bytes, at 0x87EFFA00), written once per
spectrum column and read once per marked call. That leaves 1,312 bytes free, so a plain `cargo build` links as
well as `tools/build.sh`, whose shorter source paths save 192 bytes.

## Low gain on the meters (2026-12-05)

From B300 the BAT DETECTOR screen's meters show when an input is on its low-gain path, and where it moves there.
**Not tested on the unit.** Pictures (before and after, rendered on a computer):
`work/low-gain-meter/compare-meters.png`, with each state at 1:1 in `work/low-gain-meter/before` and `after`.

**What shows.**

- `low gain`, in white, at the right end of a meter's row while that meter's input is on its low-gain path. The
  meters are 32 px shorter to make room (236 px, still -72 to 0 dBFS), in BAT PLAYBACK too, and `dB` now follows
  `0` on the scale. The pictures in `docs/screens` still show the old meters.
- On MANUAL's mix (the meters say L and R), one `low gain` between the two rows while any input that a track turned
  on hears is on its low-gain path. The patch does not read the mixer's pan, so it cannot say which side.
- None in BAT PLAYBACK, for EXT IN, for inputs 1 and 2 (they have two paths too, but their levels were not worked out),
  or while the gap between the paths is fixed (byte 0x2A2DC is 1).
- The meter is red from where the input moves to its low-gain path: -3 dBFS on a stock X8, -1 dBFS with
  `High gain up to -1 dBFS`. On the mix it stays at -3 dBFS, since the mix's level is not an input's level. A segment
  is red when the level that lights it is above that point; the last segment lights at -0.6 dBFS, so with the switch
  on, only that one is red.

**Where it comes from.** The firmware's own merge state for the input's channel (block at ITCM 0x29CAC + 0x48 ×
channel), read by the DSP task, so it follows whatever the switches are set to:

- On the low-gain path means the crossfade position k (+ 0x38) is above 0. k rises from 0 as the 10 ms fade to the
  low-gain path starts and is back at 0 when the fade back ends, so both fades count: the low-gain path's noise is in
  the sound for all of that time.
- Where red starts is 20 log10 of the level at + 0x30 (on the low-gain path's scale) times the make-up gain at
  + 0x08 (10^(D/20)), worked out each time the screen's status is updated. The patch uses a short series for the
  logarithm: libm's `log10f` is inlined wherever it is called, about 300 bytes each time.
- The channel of each input comes from the track's INPUT SELECT byte, as for the sound the app hears.

**Short stays.** The DSP task reads k before and after each run of input, so readings are at most about 60 ms apart
(a pass of up to 30 ms, or the drawing and the copy to the display), plus any time a recording task holds it. A stay
on the low-gain path lasts at least about 100 ms (10 ms fade, 90 ms for the envelope to fall 6 dB with the faster
return, 10 ms fade back), so none is missed. Each reading the app gets keeps `low gain` up for 0.5 s more
(`LOW_GAIN_SHOWN_S`). The screen redraws 10 times a second, 5 while recording and 2 with the light dimmed or the mix
muted, and a redraw waits at most 0.5 s while input backs up, so even the shortest stay is on at least one frame. A
stay shows for its own length plus 0.5 s: 0.9 to 1.8 s after one loud sound on stock (stays of 0.4 to 1.3 s), about
0.6 s with the faster return. The 1.5 s of the peak-hold mark would hide that difference.

**Room.** About 1 KB of the patch region: the new code is in `gain_switch::watch` and `sample`, `inputs::on_channels`
and `gain_paths::db`. 320 bytes are left (128 with a plain `cargo build`).

## COMB without dead spots (2026-12-07)

COMB hears calls at all frequencies from Lowest bat call up, without tuning. No test file has this yet. **Not tested
on the unit.**

**The problem.** The older COMB (the only one up to B302) is three heterodynes, 30 kHz apart, that hear 15 kHz either side. A call at
one of the three tunings comes out at 0 Hz, and a call halfway between two comes out at 15 kHz, which many people
cannot hear. With the tunings at 25, 55 and 85 kHz, 60 of the 249 tones at every 0.25 kHz from 17 to 79 kHz come out
more than 6 dB down, counting only output from 1 to 12 kHz.

**The new COMB.** The range from Lowest bat call up is divided into bands 8 kHz wide, as many as fit below 96 kHz: ten
bands, 16 to 96 kHz, with the default. A call at f comes out at 1.5 kHz + ((f - Lowest bat call) mod 8 kHz), so always
between 1.5 and 9.5 kHz. The computation is in `crates/bat-dsp/src/sideband_comb.rs`. It is the comb designed for the
bat mic, with the bands starting at Lowest bat call instead of 16.5 kHz. At a record rate of 176.4 kHz the bands are
7.35 kHz wide and still meet. The kHz values on the screen are then about 9% too high, as they are for the rest of
the app, which always computes with 192 kHz.

**On the screen.**

- The line under the waterfall says `Covers 16 to 96 kHz` instead of `Tuned to 25, 55, 85 kHz`, and dashed lines mark
  both ends on the waterfall, as they do for HET.
- The wheel, and a tap or a drag on the waterfall, do nothing in COMB, as in 1:1. Lowest bat call moves the start of
  the bands.
- SETTINGS > Sound > `Older COMB (3 frequencies)`, off by default, brings back the older COMB with its tuning. It is saved
  at power-off in bit 2 of byte 14 of the app's 16 bytes. Earlier builds leave the bit at 0 and ignore it, so the version of
  the bytes is still 2.
- With the built-in speaker, the new COMB is never silenced. It plays sound up to about 10 kHz, and with Lowest bat call at
  14 kHz, the lowest choice, input from 0.25 to 10 kHz comes out at least 54 dB down. Distortion in the speaker adds
  sound above 14 kHz, which COMB does hear, so check 4 is whether it howls.

**Measured on a computer**, with tones at every 0.25 kHz from 17 to 79 kHz (the tests in `sideband_comb.rs`):

| | New COMB | Older COMB at 25, 55 and 85 kHz |
|---|---|---|
| Output from 1 to 12 kHz, against the middle of a band | -3.0 to +0.1 dB | 60 of 249 tones more than 6 dB down |
| Strongest output below 1 kHz | -20.3 dB | 0.0 dB |
| White noise, against HET | +4.1 dB | +4.8 dB |

Where two bands meet, a call is heard as two notes, 8 kHz apart and equally loud. The second note is 9.5 dB down 250
Hz from the edge, 16 dB at 500 Hz, 24 dB at 1 kHz and 37 dB at 2 kHz. A sweeping call jumps from 9.5 to 1.5 kHz at
each edge, and two calls 8 kHz apart come out at the same pitch.

**CPU (estimate).** In the X8 build the new comb runs about 160 instructions per sample in stereo, against about 115
for B302's, and 105 to 110 in mono, against about 75. From those counts, `dsp` in the CPU test would be 3 to 4 points
higher while recording. From timing on a computer, scaled as in Step 19, it would be about 8 points higher. With B294,
COMB in stereo with Auto volume on and the chime decoders running was at 62 while recording, so 65 to 70 is expected.
FD was at 66 to 67 and lost nothing.

**Room.** Before the triangle change of Step 71, the patch region had 456 bytes free with `tools/build.sh` (B302: 832) and 264 with a plain `cargo build`,
DTCM 1,532 (1,924) and ITCM 6,560 (6,592). The older COMB's mono and stereo code now share one loop, with the same
output, bit for bit, which made part of the room.

**What to check.**

1. **Range.** In COMB, play a slow sweep from 17 to 80 kHz from a speaker that reaches that far, or listen to several
   species. Is every frequency audible, with no note that sinks to 0 Hz?
2. **Lowest bat call.** Set it to 20 kHz. Does the line under the waterfall say `Covers 20 to 92 kHz`, with the dashed lines
   there?
3. **The switch.** Turn on `Older COMB (3 frequencies)` (`Tune COMB with the wheel` in B303). Does COMB tune with the wheel and the waterfall as before? Turn the X8 off
   and on. Is the switch still on?
4. **Speaker.** With the built-in speaker, Lowest bat call at 14 kHz and Auto volume on, does COMB stay free of howling?
5. **CPU test.** Run it in standby and while recording. What is `dsp` for `COMB stereo`, and is any input lost?

## Time zone in exFAT file entries (2026-11-28)

Read in V2.03 with the Ghidra project. The stored bytes were checked on a 128 GB card the X8 formatted (`tools/exfat_times.py`);
the change below is built in B290 ([Step 59](#step-59-test-file-exfat-file-times-with-the-clocks-utc-offset-and-to-the-second-built-2026-11-28-not-yet-installed)) and has not run on a unit.

**What the card holds.** An exFAT file entry has three UTC offset bytes: +0x16 for the created time, +0x17 for modified and
+0x18 for accessed. The top bit means the offset is valid and the low 7 bits are a signed count of 15-minute steps, so +11:00 is
0xAC. The X8 writes the clock's local time and leaves all three bytes 0 (no offset given). Windows and macOS then show the
local time. Linux assumes UTC unless the card is mounted with `time_offset=660`, so a 17:47 take lists as 04:47 the next day.
The 10 ms bytes (+0x14, +0x15) are 0 too. FAT32 (cards of 32 GB and under) has no offset field.

| Address | What it does | Offset bytes |
|---|---|---|
| `FUN_80e0fcec` | Stamp times: `(entry, file, flags)`. Flag bit 0 created, bit 1 modified, bit 2 accessed; bit 3 reuses the time kept at file + 0x250. Reads the clock with `FUN_80e31074`. 7 call sites | Not touched |
| `FUN_80e0fef8` | Write a new entry set (create, and the new name in a rename), from a template the caller stamped with flags 7. Stamps modified and accessed again itself | Zeroes +0x14 to +0x18 at 0x80e10058 to 0x80e10070, then `bl FUN_80d6a9c4` at 0x80e10078 clears the 7 bytes from +0x19 |
| `FUN_80e0b9f8` | Rewrite an entry set (close, and other updates). Calls `FUN_80e0fcec` only when the size changed, with flags 6 or 0xE, so the created time is kept | Zeroes +0x14 to +0x18 at 0x80e0bab4 to 0x80e0babe on every call |
| `FUN_80dfdbcc` | Set the modified time to a given time | Kept as read from the card |
| `FUN_80dfda64`, `FUN_80e10310` | Set attributes; set sizes | Kept as read from the card |
| `FUN_80e0fe98` | Entry set checksum. Its 5 callers are the 5 functions above, so these are all the entry writers | |

Each writer checksums a copy of the sectors when volume + 0x4C is not 0, then stores the checksum in the real buffer. A h**The change.** Each time's 10 ms and UTC offset bytes are written when that time is written, and kept otherwise. The
offset byte is 0x80 with the offset in 15-minute steps while the clock keeps a phone's local time, and 0 when not
(`crates/x8-patch/src/entry_times.rs`, host tests; hooks in `patch/file_times.rs`; the zone is kept, loaded and saved in `patch/clock.rs`).

1. `FUN_80e0fcec` is replaced at its entry by `stamp_hook`. It stamps the same times, and for each one also writes the
   10 ms byte (100 for an odd second) and the offset byte. With flag bit 3 the time comes from the file's record, which
   has no 10 ms byte, so the patch keeps the byte of the last modified stamp and uses it when the record's time matches.
2. In `FUN_80e0b9f8`, the five stores at 0x80e0bab6 to 0x80e0babe are `nop`, so an update keeps the bytes the card had.
   No branch lands in that window, and the code after it (0x80e0bafc) reloads r0 to r3.
3. In `FUN_80e0fef8`, the stores to + 0x14 and + 0x16 (0x80e10058, 0x80e10064) are `nop`, so the created time keeps the
   two bytes the caller's template has. The `bl` at 0x80e10078 goes to `new_entry_hook`, which zeroes the 7 spare bytes
   as before and stamps the modified and accessed times again with their bytes, from one clock read.

**The zone over power-off.** The offset byte and its inverse go in 2 more spare bytes of the settings record, + 0xFDE and
+ 0xFDF, at power-off, next to the bat app's 16 ([The settings record's spare bytes](#the-settings-records-spare-bytes-2026-11-20)).
Task 1 reads them at its first message. Zeros, as the defaults leave, read as no offset. Files written before task 1's first
message get no offset. A preset loaded from USER SETTINGS replaces the two bytes in the record, but power-off writes them
again from RAM.

**A clock set on the X8.** The clock chip is set in one place: task 4's command 76 (0x80dce468) calls `FUN_80dfd8a6` for
the date and `FUN_80dfd770` for the time, and a scan of the whole image for `bl` to either finds no other caller. The `bl`
at 0x80dce48a goes to `set_clock_hook`. A set that the patch did not ask for comes from the X8's date and time screen, and
the zone of the time typed there is not known, so the patch forgets the zone. GUANO's `Timestamp` then has no offset either.

**FAT32 is not touched.** Each caller of the time stamp (`FUN_80dfee58` open, `FUN_80e0b18c`, `FUN_80e0d3d6` new
folder, `FUN_80e0df08`) is reached from a function that first checks the volume type byte (volume + 0x14 is `@` for
exFAT) and calls a different function for FAT.

**A reset clock chip (B291).** At start-up `FUN_80dfd67a` reads the chip's status and, when the power-on flag is set,
resets the chip and stores 1 in the word at 0x81D65EF0. Task 1's first message reads that word, and with it set the
patch starts with no zone.

**Not covered.** FAT32 cards have no offset field. Power-off writes the zone only in a run that read it, so update mode
and a power-off before task 1's first message leave the saved zone alone. After a clock set by hand, a loss of power with
no clean power-off leaves the old zone saved, and it comes back at the next start. `FUN_80dfdbcc`, which sets a given
modified time, leaves the 10 ms byte, so that time can read 1 s late. A zone that is not a whole number of 15-minute steps is written as no offset.

## Firmware map (V2.03, in progress)

Found with `tools/x8ram.py` (unpacks the RAM runs) and a headless Ghidra 10.4
project set up by `tools/ghidra/x8_setup.py`; `tools/ghidra/q.sh` decompiles
functions and lists references from the command line. Ghidra's auto-analysis of
the whole application takes about 20 minutes.

**RAM at start-up** (from IAR's init table at 0x817847ac): ITCM code
0x400 to 0x31a92 (202 KB, includes the RTOS's PendSV and SysTick handlers, the
eDMA interrupt handlers and the audio processing), DTCM data from 0x20000000,
initialised SDRAM data at 0x81900000, and seven zeroed ranges, including the
framebuffers at 0x87e00000.

**Display.** The LCDIF is set up by the function at 0x80e2b82c: 320 x 480,
RGB565 (the format the bat app draws), first buffer at 0x87e00000. The zeroed
range there is 681 KB, room for two 300 KB frames. The LCDIF interrupt
(0x80e2b7c8) counts finished frames at 0x81910748. The function at 0x80e2b574
waits for the PXP to finish and then writes the LCDIF's control register; how the
second buffer is switched in is not read yet. Qt for MCUs draws through the PXP.

**Audio.** All the audio runs through SAI1, set up by the ITCM function at
0x2aa48:

| What | Where |
|---|---|
| Input DMA | eDMA channel 9 (DMAMUX source 19, SAI1 receive) from RDR0 (0x403840a0), 12 bytes per request, into three 384-byte blocks at 0x2000e340 |
| Output DMA | eDMA channel 8 (DMAMUX source 20, SAI1 transmit) from three 64-byte blocks at 0x200104c0 to TDR0 (0x40384020) |
| DMA descriptors | Scatter-gather rings in OCRAM: input at 0x20204000, output at 0x20204c00 |
| eDMA handles | `s_EDMAHandle[]` at 0x20010628; the channel 8 and 9 handles at 0x20010234 and 0x2001024c (callback pointer first, then user data) |
| Audio callback | 0x2adfc (ITCM), registered on channel 9 by `EDMA_SetCallback`. Each time an input block arrives it runs one processing routine on that block and the output block after the one playing, then moves both ring indices on (they are at 0x20010264 and 0x20010268) |
| Processing routines | Chosen by a mode byte at 0x2a2ca: 2 runs 0x12368, 3 runs 0x13a68, 4 runs 0x81595d34, 5 runs 0x81337020, 6 runs 0x12a90, anything else runs 0x11380 (the largest, about 800 lines of floating-point code). A second byte at 0x2a2cb, probably the sample rate class, sets 8 or 16 descriptors per input block |
| Who sets the modes | ITCM functions at 0x158b8, 0x15c78, 0x15d7a and 0x15f50 |

**Input block layout** (from the processing routines; checked by reading all
twelve loads in 0x12368). A frame is 12 signed 32-bit words, 4 time slots on
each of 3 SAI receive lines, read RDR0, RDR1, RDR2 in turn, so word w is line
w % 3, slot w / 3. A block holds 2 frames below 176.4 kHz and 4 frames at
176.4 and 192 kHz (8 or 16 descriptors of 12 bytes); the rest of the 384 bytes
is unused. Each input has two words, one per gain path of its ADC; both words of
an input share one gain value in the code:

| Input | Word that follows the gain setting | Other gain path |
|---|---|---|
| 1 | 2 | 1 |
| 2 | 5 | 4 |
| 3 | 0 | 3 |
| 4 | 6 | 9 |
| 5 | 8 | 7 |
| 6 | 11 | 10 |

Inputs 1 and 2 swap when the byte at 0x2a2ce is 1 (probably the mic capsule
position), EXT IN shares the input 5/6 slots, and the raw words of inputs 3 and
4 are inverted. The firmware switches from the first path to the second when the
first nears -3 dBFS, so the first is the high-gain path at normal settings
(fairly sure, not certain).

**Merge checked against recordings.** On 7 November 2026 we measured about 280
channels of recorded tracks and MIX files (firmware 2.03), using the float grid
detector in Oversample (`oversample-core/src/dsp/float_grid.rs`). The firmware
reading of the merge, `out = A*(1-w) + B*10^(D/20)*w`, predicts these results:

- **Word width.** Both gain paths have a step of 2^-21 of full scale, so the low
  10 bits of each signed 32-bit word are always zero and the words carry 22 bits.
  The firmware alone could not show this. Of 144 EXT MIC channels, 96.5% have a
  step within 0.01% of 2^-21. The step is about 0.99998 x 2^-21 and differs
  slightly between takes. The firmware doesn't explain this factor; the one-pole
  smoothing of the gains stalling just short of its target is one possibility,
  not checked.
- **Gap D.** The ratio of the coarse step to the fine step equals D, and D is
  LEVEL/2 dB: 67 of 71 two-step EXT MIC channels are within 0.05 dB of the LEVEL in
  the `bext` chunk. Takes `260209_0019_3` and `260209_0020_3` disagree with their
  own LEVEL but match the LEVEL of the take before, which suggests that `bext`
  stores the LEVEL at a different moment from the start of the take (not checked).
- **Ceiling.** B clips exactly 2^21 coarse steps from zero, D dB above 1.0.
- **Fade length.** At 192 kHz the samples are on neither grid for about 1920
  samples, or 10 ms, in the two clean coarse-to-fine switches measured. So the step
  of 4/(fs/100) at +0x40 is applied once per block of 4 frames, not once per sample.
- **Thresholds.** In `260430_0073_3-4` the highest peak in any 512-sample block on
  the fine grid is 0.34, just under the -9 dBFS (0.355) switch-back point. The
  switches up in `260209_0018_3` happen around peaks of 0.90 and 1.00, above the
  -3 dBFS (0.71) point. This is 2 takes, so it is a consistency check only.
- **Inputs 1 and 2.** With the plug-in mic source, the fine step is (gain - 20) dB
  from 2^-21: -2.0 dB at LEVEL 36 and -2.5 dB at LEVEL 35. This fits c = 10^(-20/20)
  with g from the gain formula. The ceilings on these inputs are not explained.
- **Built-in mics.** All 30 INT MIC channels have no fixed step, which fits the
  2-band biquad on channels 0 and 1 being the built-in mic EQ. The biquad is what
  removes the grid, if this is right.
- **EXT IN.** The channels measured have one step and no second grid, which fits
  the merge being skipped.
- **Negative zeros.** Inputs 3 and 4 have a negative input gain, so a zero word
  becomes -0.0 and the sum stays -0.0 only when B*w is also -0.0. Across recordings,
  -0.0 is 61% of the zero samples on inputs 3 and 4 and under 8% on inputs 1 and 2,
  and it never appears in MIX files (0 of 82 channels). 120 of 130 channels on inputs
  3 and 4 have some, and 4 of 58 on inputs 1 and 2.

**Output block layout.** A frame is 2 words, left then right (left/right fairly
sure), 2 or 4 frames per block like the input. The stock code clamps to plus or
minus 1, scales by 2^31 - 1 and multiplies by a negative output gain. The
source is the monitor mix (pointers at 0x2a1ec and 0x2a1f0, normally the mix at
0x200103b0); the 1 kHz test tone and the tuner's oscillator go out the same way.
Only one stereo pair leaves the processor, so the headphones and the line output
probably carry the same signal.

**Mode bytes.** 0x2a2cb is the rate class: 0 for 44.1/48 kHz, 1 for 88.2/96,
2 for 176.4/192 (set in 0x15c78). 0x2a2ca, the processing mode, normally equals
the rate class (0 and 1 run 0x11380, 2 runs 0x12368, so a recording app at
192 kHz runs 0x12368). Some apps override it: the tuner gets mode 5,
metronome-style sample playback probably mode 4, another app mode 6, and USB
audio interface use mode 3.

**Timing.** At 192 kHz a block is 4 frames, 20.8 microseconds: the callback
runs 48,000 times a second, leaving about 12,500 cycles per block at 600 MHz
for the stock processing, the rest of the firmware and any hook. So the bat
DSP cannot run in the callback as it is: a hook there must stay small (copy
inputs 3 and 4 into a ring buffer, and copy the bat audio from another ring
buffer into the output words), while the heavier work (the FFTs for the
detector, waterfall and pitch shift, about 64 to 512 samples at a time) runs
in an RTOS task or a low-priority interrupt. The bat app's code already
accepts any block length, so only the plumbing around it changes.

**Hook idea.** The audio callback is a pointer in RAM (the channel 9 handle at
0x2001024c), not in code; `EDMA_SetCallback` (0x27fd4) is called once, from
the run-once part of 0x2aa48, so a replaced pointer should survive sample rate
changes. A replacement first reads the ring index at 0x20010268 (input block
0x2000e340 + index x 0x180, output block 0x200104c0 + ((index + 2) % 3) x
0x40), calls the stock callback, and then, for frames k = 0 to 3 at 192 kHz,
reads input 3 from word 12k and input 4 from word 12k + 6, and writes the bat
audio to output words 2k and 2k + 1. That needs no change to the packed ITCM
code. Still open: stock code that runs regularly (or when an app opens) to
install the pointer from, and a place to run the heavier DSP.

Full notes from this part of the work are in `work/notes/audio.md` (not in
git).

**Memory protection.** The MPU is set up by 0x80e011d0 (regions 0 to 9; later
regions override earlier ones, and the default map is on for privileged code):
peripherals from 0x40000000; flash 0x60000000 (512 MiB, cached, no execute);
ITCM 0x0 (512 KiB, executable); DTCM 0x20000000 (no execute); OCRAM 0x20200000;
all SDRAM 0x80000000 (128 MiB, uncached, shareable, no execute), overridden by
cached, executable regions for 0x80000000 (64 MiB), 0x84000000 (32 MiB),
0x86000000 (4 MiB) and 0x86400000 (2 MiB). So the application and the patch
region (0x81830000) run from cached SDRAM, while 0x86600000 onwards, including
the framebuffers at 0x87e00000, is uncached and cannot hold code.

**Phantom power** (checked in 0x80da8e4c and 0x81360ae4; details in
`work/notes/phantom.md`). The firmware switches it per input, inputs 3 to 6 as
index 0 to 3, not per pair: four on/off bytes in the settings, four FPGA bits,
and the same index in the UI messages. Stereo link copies the mic/line setting
to the partner input but not phantom; only the factory test mode switches it in
pairs.

- Settings: the settings record is at 0x81e8c87c (returned by 0x80d9ff40),
  phantom on/off is one byte per input at +0x254 to +0x257, and the phantom
  voltage is one byte at +0x1dd (0 = 48 V, the default; 1 = 24 V, fairly sure).
  The record is the `DR-TURBO` record in the settings sectors (16 slots of
  4 KB, byte-sum checksum at +0xffc), loaded by 0x80da0774 and saved by
  0x80da2778 at power-off and from a save task.
- Hardware: FPGA register 6, bit 1 << index, written as a 2-byte frame on
  LPSPI4 by 0x81360b70 (reached through the FPGA driver table at 0x819212b4,
  entry +0x14). The shared supply is FPGA register 3 bit 0x08; the voltage is
  register 3 bit 0x20 with register 10 bit 0x08. Not a processor GPIO pin and
  not an ADC register.
- 0x80da8e4c(index, on) turns the shared supply on first if needed and waits
  until it is ready, sets the input's bit, and turns the supply off when no input
  has phantom on. A supply task (0x80dacbde) mutes all six inputs while the
  supply comes up from off (30 ms, then polls a ready bit every 100 ms). There is
  no ramp and no battery check.
- At start-up and on changing app the firmware does not switch phantom on by
  itself: it marks the input as pending and shows a prompt (UI event 0x87).
- From a patch: post the stock message from an RTOS task with 0x80dd01ee: 20
  bytes, u16 values {0, 0, 0x0ff0, index, 1, 0, ...}, after checking that
  settings+0x26a is 0, the word at 0x8196a444 is 0, and the pending flags at
  0x81e86864 to 0x81e86867 are clear. Then wait for 0x8196866b to return to 0
  and give the microphone time to settle. Calling 0x80da8e4c directly switches
  the supply straight back off unless the settings byte is already 1. Never call
  any of this from an interrupt: the SPI bus lock is skipped there and some of
  these functions wait on the RTOS.
- Plug-in power for inputs 1 and 2 seems to follow the jack-detect inputs
  (FPGA register 8 bit 0x02 and AK5704 register 0x01 bit 0x10, on LPI2C1
  address 0x10 and LPI2C4 address 0x11); no user setting was found. Not
  confirmed against the AK5704 datasheet.

**Buttons, wheel and touch** (checked: the key-name table in 0x810e4244 and
the handler word at 0x80da9a20; details in `work/notes/input.md`). No input
control is on a processor GPIO pin or interrupt; one task (task 9, 0x80daca8e)
polls them all, every 3 RTOS ticks (tick length not confirmed).

- Buttons: one active-low byte read over LPSPI4 from device 5 (chip select is a
  3-bit address on GPIO1_IO17 to IO19), latched by a pulse on register 9 of
  device 6 first. Bit 0 is MARK (code 0x2b), bit 1 REC (0x07), bit 5 HOME
  (0x06), bit 6 PLAY (0x05). POWER (0x11) and HOLD (0x0d) are bits in device 6
  register 2. A change must be seen on two scans in a row; a held button
  repeats.
- Wheel: a signed 8-bit count in device 6 register 0x0c, read every scan and
  summed over 27 scans. Device 6 is probably the FPGA (not confirmed).
- Touch: LPI2C1, address 0x55, 400 kHz, polled every second scan (no interrupt
  pin); writes register 0x12 and reads 4 bytes, single touch, a layout like
  Sitronix's ST1232. Each change goes to 0x80e0364a(x, y, pressed) (called only
  from 0x80df501a), which posts to the Qt event queue at 0x8190faf0. Whether x
  and y need rotating for the portrait screen is not known.
- Events: 0x80d6c058(type, code) posts button and wheel events (1 press,
  2 release, 3 repeat, 5 wheel) to mailbox 1; task 1 (0x80d6c9f0) passes them
  to the current screen handler, the pointer at 0x8196a44c, called at
  0x80d6ceae. A handler swallows an event by writing 0x4d at msg+8 (for the
  wheel, by setting the kind at msg+4 to 9). Touch never goes through mailbox 1.
- Hook with a data change only: the word at 0x80da9a20 (0x80dac0d5) is what
  0x80da98e0 installs as the app screens' shared key handler, and nothing else
  reads it. Pointing it at a wrapper sees every button and wheel event while any
  app screen is open.
- Apps are Qt screens; the app number is a property at root+0xd360 (1 MANUAL,
  2 PODCAST, 3 VOICE, 4 MUSIC, 5 FIELD, 6 TUNER, 7 METRONOME, 8 ASMR). How the
  launcher tells the C side which app is open was not traced.
- Regular code: 0x80dad81c, a 10-byte idle counter called at 0x80e036c4 on
  every pass of the Qt task's loop, outside Qt's lock and its drawing: a good
  place to draw the bat screen or install the audio hook. 0x80e2b574 presents
  each frame Qt draws (buffers at 0x87e00000 + i x 0x4b000) but runs only when
  Qt redraws. Task 2 (0x80da9a24, the level meters) runs about every 50 ms.

**Every one of these input paths also runs in firmware update mode**, where
0x80dfbe94 installs the update screen's key handler in the same slot. A hook in
any of them must check the system mode byte first (rule 2 below).

**Apps and the launcher** (details in `work/notes/launcher.md`; the TUNER
tile code at 0x81732be8 checked). The launcher's tiles are compiled Qt code:
a ninth entry is not possible without code, but a tile's label is data (the
per-language pointers at 0x813b0e48) and each tile's handler ends by calling
0x80d6946c(bridge, 6, n, 0) (TUNER: n = 7, at 0x81732c08, then `b.w` at
0x81732c10). The C core keeps the current app in the byte at **0x81e8ca90**
(settings+0x214), in its own numbering: 0 launcher, 1 ASMR, 2 MANUAL, 3 MUSIC,
4 VOICE, 5 FIELD, 6 PODCAST, 7 TUNER, 8 METRONOME, 9 POCKET STUDIO, 10 and 11
its tuner and metronome (MANUAL, MUSIC, FIELD, TUNER, METRONOME and POCKET
STUDIO firm; ASMR, VOICE and PODCAST from indirect evidence). The settings load
writes it too, so a patch should poll it. Recording only works in the
recording apps (C 1 to 6 and 9); TUNER runs its own DSP mode and cannot
record. The sample rate is one global setting. Holding HOME (code 0xae) sends
the launcher's number (0); a short HOME press only stops the transport.

**Tracks and inputs.** MANUAL's on/off for tracks 1 to 6 is bits 0 to 5 of
settings+0x200 (on, not stereo linked) or settings+0x204 (on, stereo linked; MIC
on the INPUT screen is tracks 1 and 2 linked). All six are on by default.
`FUN_80dd4cac` handles a tap on a track number, `FUN_80da70c4` edits the words,
and ITCM 0x161d8, `FUN_80da5e94` (input power and routing) and REC's "No Armed
Track" check read them. An input pair with no track on is powered down. Bits 6
and 7 are the master track. The input pair
a track hears is the byte at settings+0x30 + 0x20 x track (copied from the app's
preset when the app opens): 0 none, 1 INPUT 1-2, 2 INPUT 3-4, 3 INPUT 5-6, 4 EXT
IN, 5 probably USB. Tracks 1, 3 and 5 hear the left input of the pair, and tracks
2, 4 and 6 the right.

**Launcher icons.** A tile's image binding writes a plain image pointer to its
result; pointers with flag bits clear are not reference counted. The descriptors
are in the SDRAM data (lc_manual.png at 0x819a188c). Image: +0 colour (0xAARRGGBB),
+4 width, +8 height, +0xc tile count, +0x10 tile pointer. Tile: +0 pixels, +4 layout
(0x1e498 for 8-bit alpha, format 5), +8 flags, +0xc x and y offset, +0x10 width and
height (16 bits each), +0x14 stride, +0x18 trim bytes, +0x1c cache size, +0x20 cache
entry. **Static constructors write the colour and layout at start-up (the table at
0x81382be4), so `work/ram/sdram-81900000.bin` shows both as 0; a hand-made descriptor
must set them, or the draw path's "textureLayout" assert hangs the unit.** For an area
of 50 pixels or more, the CPU copies the mask into a scratch buffer of ARGB pixels at
0x20200000 (`FUN_80e03294`) and the PXP blends that; smaller areas go to the CPU blender
`FUN_0001ca54`. Both step through the mask by the stride, which needs no alignment. Other
layouts exist: 0x1e488 (4 bytes per pixel, format 0) and 0x1e490 (2 bytes, format 4). Height
and width are separate bindings, and x and y centre the item from them: (parent + 1) / 2
- size / 2 (`FUN_813e0120`). The parent is 50 x 50.

**USER SETTINGS tiles** (cursor 11 to 13). Each is shown only while its slot
holds a preset. The slots are three words at 0x81e9da60, each the Qt number of
the saved app (1 MANUAL, 2 PODCAST, 9 POCKET STUDIO) or 0; the root's
properties at +0xd3a0, +0xd3a8 and +0xd3b0 (and +0xd3b8, any slot in use) are
computed from them through `FUN_80d6a238(bridge, slot)`, also on a change
(`FUN_813e0a58`). The title is "USER SETTINGS " plus the slot number, placed
75 px lower than an app tile's title (`FUN_80f23220`), since these tiles have
no description. The tiles' handlers (0x81733cd0, 0x81733d08, 0x81733d40) end
with `b.w 0x80d6a1c0` (bridge, slot), which sends 0xfe1 to the C core to load
the preset; separate handlers in the same tap (0x80f22d78.., 0x80f22ed0..,
0x80f23028..) set bridge property 4 to 0, 1 or 2 when the slot holds 1, 2 or
9. In delete mode (root+0xd370, entered by holding a finger on the LAUNCHER),
the tap handlers (0x8161d9dc and 0x8161d880 for slots 2 and 3) open a delete
pop-up instead, and after YES the listener at 0x81728120 calls
`FUN_80d6a0f8(bridge, slot, 0, 0)` to delete the preset; a badge binding per
tile (0x80f2a7e4, 0x80f2b2b8 for slots 2 and 3) and a label over the title
(0x80f29138, "USER SETTINGS " plus the number) show in delete mode. `FUN_80d6a252()` gives the first free slot (1
to 3, or 0), for the apps' save screens. The launcher's text bindings are each
called once: the title from 0x814a765c, description lines 1 to 6 from
0x814a7730, 0x814a7804, 0x814a78d8, 0x814a79ac, 0x814a7a80 and 0x814a7b54, all
as (out, binding, root). A literal string is 7 words: the text at +0 and
length << 8 | kind at +0x18 (kind 0 static, 2 and 6 allocated), assigned with
`FUN_80e3ea10` and released with `FUN_80e03154`.

**Recording** (details in `work/notes/recording.md`). The recorder state is
the byte at **0x8196a3e5**: 0 stopped, 2 standby, 3 recording, 4 paused, 5
closing the file, 7 leaving standby, 8 self-timer (1 and 6 medium
confidence). The frames in the current take are `[0x819140c4] + [0x81914178]
- [0x81913f60]` (or the frozen copy at 0x8191448c when the byte at 0x81913f70
is non-zero), at `[0x81914120]` Hz; the record rate setting in Hz is at
0x81cbe678. From record standby until the take ends, the stock firmware
installs a separate key handler for the recording screen, 0x80dd3f9d, from the
literal at **0x80dd3a24** (the only place it occurs), so the app key handler
hook does not see keys while recording; that literal can be redirected the same
way. MARK's pop-up codes are the CAUTION message number + 4: 7 "No File",
9 "No Card", 0x1e "File Protected", 0x1f "File Length", 0x15 "MARK FULL".

**Which files a take writes:** see [Turning off the MIX file while
recording](#turning-off-the-mix-file-while-recording-2026-11-07).

**Hardware version.** The Information screen (GENERAL SETTINGS > SYSTEM > Information) gets
both version strings, F/W and H/W, from the firmware's C core in one message. The Qt bridge
handler `FUN_80d8c488` calls the setters `FUN_80d4ebc4`, `FUN_80d4eae4` and `FUN_80d4eb50`,
which format each string as `Version x.yy Build zzz` with `FUN_80d4ec6c`. Whether the C core
reads H/W Version 1.00 Build 010 from the board or holds it as a constant has not been traced.

**Not mapped yet:** how Qt reads the recording time.

## Keeping the bricking risk low

**What can still brick a unit, even when following the rules below:**

1. Losing power or removing the SD card during any update, official or patched. The
   updater erases the bootloader sector first, and a half-written main application
   cannot start update mode. A viewer comment on a teardown video reports a unit
   bricked during an official firmware update.
2. A change to the boot header, the bootloader, or code that runs before or during
   update mode.
3. Patched code that writes to flash, including the settings sectors.
4. A change to code that runs before `main()`, such as C++ static constructors. The
   Qt for MCUs user interface has many of them.

**Rules for patches:**

1. Change only code that runs after `main()` has chosen the system mode, such as
   audio processing and the recording apps' screens. `x8fw.py pack --base` refuses
   changes to the bootloader and to the start-up and update-mode code found so far.
   That list is incomplete (it does not yet cover the SD card, FAT file system and
   text display code that update mode uses), so it is a backstop, not a proof.
2. Make patched code do nothing in update mode. Every hook first reads the system
   mode byte (0x81969DD9 in V2.03) and goes straight back to the original code
   unless the mode is 0 or 1 (normal start). This matters most for input and
   screen hooks: the button scan, the event mailbox, the key handler slot and
   the Qt task all run in update mode too. The one exception is the logo screen's
   lower image from B259, a data change that is the same in every mode (see [The
   logo screen](#the-logo-screen-2026-11-10), "Risk").
3. Turn the bat app on only when a particular file (for example `BAT.CFG`) is on the
   SD card. If the bat app crashes the unit, take the card out, delete the file on a
   computer, and the unit starts as stock.
4. Never write to flash from patched code.
5. Keep the official update file on the SD card's computer copy, ready to install
   from update mode. It installs over a patched image with the same version (see
   the version check under [Update file format](#update-file-format)).
6. Install updates on USB power, not batteries.
7. Optionally, run the hook code in an emulator (for example Unicorn) on the real
   firmware image before flashing it, to catch crashes on a desktop.

**Prove the recovery path before any code patch.** Install the string-only patch
(step 2 of the plan), then hold HOME and REC at power-on and install the repacked
official file. If both work, SD card recovery is proven on that unit.

**Estimate.** Following these rules, a bug in patched code should only ever need SD
card recovery. The remaining risk of a hard brick is about the same as for an
official update: power loss during flashing. This comes from reading the code and
has not been tested on a unit.

**Licensing.** Modifying the firmware voids the warranty. A patched update file
contains Tascam's code and licensed third-party code (Qt for MCUs, the Fraunhofer
MP3 codec), so it should not be published as a file. Publish a patch that users
apply to the official update file they download, or get Tascam's permission.

## Opening the unit and hardware recovery

Two teardown videos are public: [What Dennis Does](https://www.youtube.com/watch?v=ryWlHvm3rk4)
(English, 2022) and [iFixThis](https://www.youtube.com/watch?v=YKcWbtdZgvI)
(Polish, 2025). They show:

- **Opening.** Remove the batteries, SD card and mic capsules. Two screws under the
  rubber feet and six more free the back, which stays attached by the cable for
  inputs 1/2. The logic board has four screws (two also hold ground wires) and sits
  on a board-to-board connector that has to be pried up. The LCD and its ribbon cable
  are under the logic board.
- **Chips.** MIMXRT1062DVL6B processor, LCMXO2-1200ZE FPGA, two SDRAM chips, one
  flash chip, two AK5704 ADCs, OPA1678 op-amps, PCM1754 DAC, TPA4411 headphone amp.
- **A still photo of the logic board** (2026-11-10, thought to be a frame of the What Dennis Does video). One SDRAM chip
  is marked ESMT M52D5121632A (512 Mbit), the flash chip has a logo that looks like Macronix's, and a Seiko MS621
  rechargeable coin cell is next to a 560 Ω resistor and a diode. Two oscillators are marked 24.576 and 22.579, beside a TI
  SN74AHCU04 hex inverter. An 80-pin board-to-board connector is in the photo. [HARDWARE.md](HARDWARE.md#main-parts) has the details.
- **Test points.** The logic board has many labelled test points (TP2, TP80, TP83 and
  others are visible in the video). Neither video identifies SWD, JTAG or UART pads.
  No schematic or service manual is published.

Difficulty for someone new to this:

| Task | Difficulty | Notes |
|---|---|---|
| Opening the case and lifting the logic board | Moderate | Screwdrivers and a plastic pry tool. The risks are tearing a ribbon cable, bending the board-to-board connector, and static. Watch the teardown video first. |
| Finding the SWD pads | Hard without a schematic | The processor is a BGA chip, so its balls cannot be probed directly. The SWD signals (SWDIO on GPIO_AD_B0_06, SWCLK on GPIO_AD_B0_07) have to be traced from vias or test points with a multimeter and the chip's ball map. |
| Attaching wires | Moderate to hard | Fine wire (about 30 AWG) soldered to small pads, or a pogo-pin clip. Practise on a scrap board first. |
| Reading and writing flash over SWD | Moderate | A SEGGER J-Link, or a CMSIS-DAP probe such as a Raspberry Pi Pico running Raspberry Pi's debugprobe firmware. SEGGER's tools support the RT1062 with external flash directly; `probe-rs` may need a flash algorithm for this flash chip. If the firmware reuses the SWD pins, connect while holding the processor in reset. Only works if Tascam has not disabled the debug port with fuses. |
| USB serial download mode | Hard | Needs the BOOT_MODE pins changed at power-on, which on this board probably means a resistor or test point. Then NXP's MCUXpresso Secure Provisioning tool or SPSDK (`sdphost`, then `blhost`) over the X8's USB-C port, if that port is wired to the processor's USB OTG1. BOOT_MODE[1:0] = 01 selects serial download; check this in the RT1060 reference manual. |

**Practise on cheap hardware first.** A Teensy 4.1 or NXP's MIMXRT1060-EVKB board
has the same processor, so SWD, serial download and FlexSPI flashing can be learned
there with no risk to an X8.

**The easiest option is to ask Tascam** for a unit with SWD and UART wired out, and
for the pad locations.

Not yet confirmed: whether the boot ROM falls back to serial download mode by itself
when the flash image is invalid. If it does, a unit bricked by an interrupted update
could be recovered over USB without changing the BOOT_MODE pins. Check the boot
chapter of the RT1060 reference manual.

## Plan

This is the original plan, written before the work started, and it is kept as written. Steps
3 to 5 are done, some by other routes than planned (see the step sections above). Step 2 is
done, except that these notes do not record the official file being installed again. Step 1
continues in the [firmware map](#firmware-map-v203-in-progress). Step 0 has not been done, and
the FPGA is left as it is, as Step 6 says.

**Step 0: recovery path.** Open a unit and photograph both sides of the board. Find
SWD pads, the BOOT_MODE resistors and the debug UART. Read the chip markings for the
processor, SDRAM, flash, FPGA and headphone DAC. Prove the recovery path before
writing anything: read all 32 MiB of flash, and compare its first 25,493,504 bytes
with the flash image from `x8fw.py unpack`.

**Step 1: map the firmware in Ghidra.**

- Load the flash image from offset 0x20000 at address 0x80000000 (ARM Cortex,
  Thumb, little-endian), and the bootloader from offset 0 at 0x60000000.
- Find the ITCM copy loop in the reset handler and add the copied code at its ITCM
  address.
- Apply an i.MX RT1062 SVD file for peripheral register names (from the MCUXpresso
  SDK, or generated by `imxrt-ral`). The chip is an MIMXRT1062DVL6B.
- Name SDK driver functions from their assertion strings and by comparing with the
  SDK source (for example `fsl_sai.c`, `fsl_sai_edma.c`).
- Find: the SAI receive and transmit DMA callbacks, the monitor mix routine (the
  audio sent to the headphones), the WAV writer, the app launcher, the EXPANDED PRE
  REC buffer, the framebuffer addresses, and the code that sets the sample rate.

**Step 2: a patch with no code change.** Change one visible string, raise the build
number, pack the update file with `x8fw.py pack --base`, and install it with the
official update procedure. This confirms that the updater accepts a repacked update
file. Then install the official file again, to prove the SD card recovery path. The
files are built; see [Step 2 test
files](#step-2-test-files-installed-2026-11-02-the-x8-accepts-a-repacked-file).

**Step 3: add code.**

- Rust, `no_std`, target `thumbv7em-none-eabihf`, `panic = "abort"`, no memory
  allocator, linked at a fixed address by a custom linker script.
- Placement, option 1: after the end of the current flash image, running directly
  from flash through the FlexSPI memory map (0x60000000 + offset), with hot loops
  copied into free ITCM or DTCM at startup. This needs the updater to accept a
  longer flash image, which is unknown.
- Placement, option 2: over a built-in image, font or sound file that the bat app
  makes unnecessary, keeping the flash image the same length. Needs those files
  mapped first.
- Calling stock functions: declare them as `extern "C"` function pointers at the
  addresses found in Ghidra, with one address table per firmware version.
- Code that runs from the ITCM, probably including the audio interrupt handlers,
  is stored LZ77-packed in flash and unpacked at start-up. Patching it means
  unpacking that run, editing it and packing it again (qubero decodes the format;
  an encoder is still needed). Patching the code in SDRAM that calls it avoids
  this.

**Step 4: audio hook.** Redirect one call (a `BL` instruction) in the monitor mix
routine to a Rust function `bat_process(input, output, frames)`. The first test
passes the audio through unchanged. The second test adds a fixed 45 kHz heterodyne.

**Step 5: bat app screen.** Draw the bat app's screen directly into the framebuffer,
over one of the recording apps (FIELD or MANUAL), so that the stock recorder keeps
working. Open and close it with a button combination, and read the buttons, wheel
and touch input while it is open. For a first display test, taking over the TUNER
app is simpler, because it already has a live display, but the TUNER app does not
record.

**Step 6: FPGA.** Leave it as it is. Revisit only for experiments above 192 kHz.
The FPGA design cannot practically be recovered from its configuration data, so any
change means writing the FPGA's whole function again from scratch, with its pinout
and timing, and without a schematic. Lattice Diamond (the free licence covers
MachXO2) with Verilog is the reliable toolchain. Yosys with nextpnr and Project
Trellis supports MachXO2, but that support is still experimental. Rust-based
hardware description languages such as RustHDL generate Verilog, but they are not
mature enough to depend on here. The firmware already has an FPGA update path (see
[Start-up and update mode](#start-up-and-update-mode-v203)), which would avoid
needing a JTAG cable to load a new FPGA design.

## Requests from use in the field (2026-12-09)

From the owner after an evening with B308 and the phone page. First notes from the code are added where there are any.

| Request | Notes |
|---|---|
| "Can't pair while hold is on": connecting from the phone page made the X8 flash HOLD (the owner's best memory of it) | The flash is the stock firmware's own notice, not a refusal. `FUN_80d940e0(1)` posts the HOLD notice to the screen, and the stock remote handler `FUN_80d91138` calls it for a phone's command 0x10 when HOLD is on, as start-up does (`FUN_80da0164`). Nothing was found that refuses a connection with HOLD on. Connecting often takes about 3 tries with HOLD off too. To check on the unit: with HOLD on, does the page reach "Connected" after the flash? |
| Turn the X8's screen off and on from the phone | The patch has a backlight switch for the dimmed screen (B288). |
| A mono listening option in the bat app, for one earbud | The X8's own mix could do it, but this is wanted for listening only. |
| Record from 8 s ago, as an option with Record | The stock PRE REC keeps 2.06 s at 192 kHz, from standby only. The stock 8 s mode does not fit a 192 kHz float take on inputs 3 and 4. See "Record from 8 s ago" below. |
| "Bat record button is a mess": give three plain choices, Stop, Standby (monitor, live listening) and Record, in place of pressing record twice | Done on the phone page 2026-12-09, which is where it was wanted. No firmware change: Standby is the X8's REC button from stopped, and shows only while REC PAUSE is on. |
| "PS mode is missing a button" | Pitch shift on the phone page. Done 2026-12-09: a PITCH button (mode 5, offered from B275). |
| A status bar that stays in view while the phone page scrolls: recording or not, levels | Done on the page 2026-12-09: the state row stays at the top, with six small input levels. |
| Give the phone the Remote code from the X8 with a "pair" confirmation on its screen, in place of typing 6 digits | Keep the code step apart from Bluetooth pairing, as it is now. See the note on the code's strength below. |
| Headphone volume from the phone | The dial would stay high and the software would turn the level down, in the bat app and in MANUAL at least, so that changing between them is not a jump in level. The stock firmware already has such a level: see "Headphone volume from the phone" below. |
| Chrome drops the connection whenever the phone changes to another app | Chrome ends a page's Bluetooth connection when the page is hidden. Done on the page 2026-12-09: it connects again by itself when shown (not yet used with a real X8). |
| Another Bluetooth device showed in the chooser once | The chooser's filter is the names "Portacapture X8" and "Portacapture X6", or any device that advertises the adapter's serial service (for an adapter with another name). Another product with the same u-blox module passes that last one. Dropping it would hide such devices. |

**How strong the Remote code is.** More digits would not help much. An unlock packet carries a 16-bit check made from the code
and the time (`link_lock.rs`), so a guess is right 1 time in 65,536 whatever the code's length, and nothing limits the number of
guesses: at 10 packets a second that is about an hour on average. B311 adds a wait of 1 s after each wrong unlock (Step 79), which raises that
to about 9 hours. Someone who records two unlocks over the air can also work the code out, since 6 digits
are 1,000,000 codes; 8 digits would not change that. The link's real limit is Bluetooth range.

**Record from 8 s ago.** Read from the stock code on 2026-12-09, nothing run on the unit. Items marked "inferred" were not
seen in code.

- **The stock PRE REC is a fixed time.** Each track has its own pre-record ring of 99,072 frames at 44.1 and 48 kHz, twice
  that at 88.2 and 96 kHz and four times at 176.4 and 192 kHz (`FUN_80db5580`, `FUN_80db5da0`): 2.064 s at 192 kHz, with 2
  tracks or with 6 and the mix. At the start of a take, worker jobs 9 and 10 (`FUN_80dbc458`) write the ring to the file and
  add its frames to recorder + 0x62c.
- **It fills only in standby.** The ring is armed on entering recording standby (`FUN_80dd2cfc`) and after a pause
  (`FUN_80dd4214`). The gate is PRE REC on (settings + 0x18b), settings + 0x215 from 1 to 3 and overdub off; no check of the
  app was found. Bat and phone takes press the stock REC button, so they use this path: from standby a take gets up to 2 s,
  and from stopped it gets only what arrived between the first REC and the second.
- **So 2 s works today without a firmware change:** PRE REC on (the phone page has it in REC SETTINGS), then Standby, then
  Record.
- **The stock 8 s mode** is one settings byte, + 0xae6 (inferred: the FIELD app's EXPANDED PRE REC, Bluetooth setting 0x0FFF).
  With it, `FUN_80db5da0` multiplies the frames by 4, 8.256 s at 192 kHz, and the take gets about 7.9 s. Turning it on
  (`FUN_80dcee10`) also forces REC PAUSE and PRE REC on and AUTO REC and AUTO MARK off, and REC during a take no longer pauses.
- **Why it does not fit bat takes as it is.** The pre-record rings are at 0x822f3ad8, 19,021,824 bytes, which is 12 slots of
  2.064 s in float at 192 kHz, and the main write ring starts right after them. At 8.256 s a float slot is 6,340,608 bytes.
  A track's slot number is its track number (see below), so tracks 1 to 3 fit in float and 1 to 4 in 24-bit, and inputs 3 and 4
  are the third and fourth tracks: a float take on them would write over the main ring. No guard was seen. Six tracks and the
  mix in float need 50.7 MB.
- **No spare 12 MB of SDRAM was found.** The only large block is the main write ring (8.256 s a track). Making it shorter
  would leave less room for a slow card.
- **A track's slot is its track number** (seen in a second reading, same day). The ITCM writers `FUN_00018bdc` and
  `FUN_00018f34` step through 8 slots and write where the track mask (0x81cbe698) has a bit set; mask bit, input and slot share
  one index. So a take on inputs 3 and 4 uses slots 2 and 3 whatever else is armed. In the 8 s mode at 192 kHz float, slot 2
  is 0x82f0bad8 to 0x83517ad8 and slot 3 is the first slot of the main ring: the stock 8 s mode cannot be used for that take
  without moving a ring. The area has room for 12 normal float slots because DUAL REC has a second set of 8.
- **To find out next:** what job 0x55 (the 0x0FFF setter at 0x80dc3480) checks, and whether the patch could point slots 2
  and 3 at the unused slots 0 and 1 for a 2-track take.

**Spare SDRAM for the patch's screen frame: none that is always free.** The same reading looked for 310 KB outside the patch
region. Everything from 0x822f3ad8 to 0x865e1d88 has an owner: the pre-record rings, the main write rings (0x83517ad8 to
0x86577ad8), a delay line and two small buffers after them, then app objects; the heap ends where the pre-record area starts.
PRE REC at its normal length never writes 0x82f0bad8 to 0x83517ad8 (6.3 MB), but the stock player's rings use the same area
(a 176.4 or 192 kHz float file fills it to the end), and so do the 8 s mode, the updater and a Bluetooth upload. The top of
it, ending at 0x83517ad8, could hold a frame that is redrawn every time, as long as nothing is kept there while a file plays.
Not decided; B312 has 4,520 bytes free without it.

**Headphone volume from the phone.** The stock firmware has one digital level for everything it plays: CAMERA SETTINGS >
OUTPUT LEVEL, 0 dB to -10 dB in 1 dB steps (settings + 0x253, Bluetooth message 0x0F31). `FUN_000168d4` in ITCM turns the
value v into the output gain target -10^(-v/20) (state + 0x230), and the audio routine multiplies every output frame by the
smoothed gain at 0x29ed8. The bat app's output is multiplied by the same gain (`audio_hook`), so one value covers MANUAL, the
players and the bat screen, and changing between them is not a jump in level. USB mode 3 sets the gain to full (-1.0) whatever the level, which would be a
jump from a low level. The MCU sends one stereo pair, so the speaker
and the line output get quieter too. Recorded files are not changed.

1. **Phone page, no firmware change.** OUTPUT LEVEL and OUTPUT (LINE, CAMERA) are in the page's I/O SETTINGS list (batchi-chime
   76e0af7, tried with the fake X8 only, not pushed). 10 dB is a small range for a volume control.
2. **A wider range, in the firmware.** `FUN_000168d4` refuses values of 11 and over (`cmp r0, #0xb` at 0x168d4). Raising that
   limit to 41 gives 0 dB to -40 dB with the stock arithmetic. ITCM is RAM, so the patch would write the 2 bytes at start-up.
   (`x8patch.py` cannot change them in the update file: the packed ITCM run does not hold them as plain bytes.) The stock limit of 10 in
   the page's range table (entry 8, 12-byte entries in RAM: `work/notes/bluetooth-settings.md`) has to rise with it, or
   message 0x0F31 will refuse the new values. That table is in RAM too, so it is a second write at start-up.
3. **To check before building step 2.** What CAMERA SETTINGS draws for a value over 10, and whether its screen writes the
   value back. Whether a USER SETTINGS preset or power-on clamps the byte. How the headphone amplifier's own noise sounds with
   the dial high and the level 30 dB down.
4. **Then the page** gets one volume slider in the part that stays in view, in place of the I/O SETTINGS row.


## Tools needed

- Ghidra
- Rust target: `rustup target add thumbv7em-none-eabihf`
- `cargo-binutils` or `arm-none-eabi` binutils, for disassembling patches
- `probe-rs` and a debug probe, if SWD is reachable
- NXP SPSDK (`pip install spsdk`), for USB serial download recovery
- A Teensy 4.1, for measuring DSP cycle counts on the same chip family

## Terms

| Term | Meaning |
|---|---|
| FCFB | Tag of the FlexSPI configuration block, which tells the boot ROM how to read the flash |
| IVT | Image vector table: the i.MX RT boot header with the entry point and boot data |
| DCD | Device configuration data: register writes the boot ROM runs before starting the image |
| HAB, CSF | High Assurance Boot, NXP's signed-boot feature. The CSF (command sequence file) holds the signature; a CSF pointer of 0 means the image is not signed. |
| XIP | Execute in place: running code directly from memory-mapped flash |
| ITCM, DTCM | Tightly coupled memory: small, fast RAM inside the Cortex-M7 for code (ITCM) and data (DTCM) |
| SEMC | The i.MX RT's external memory controller, used for SDRAM |
| SAI | Synchronous audio interface: the i.MX RT's I2S/TDM audio ports |
| eDMA | The DMA controller that moves audio samples between the SAI and memory |
| USDHC | The SD card controller |
| SVD file | A description of a chip's peripheral registers, which Ghidra and debuggers use to name them |
| `BL` | The Arm Thumb instruction for a function call |
| `cpsid i` | The Arm instruction that disables interrupts, typical at the start of a reset handler |
| SWD | Serial Wire Debug, the Arm debug port |
| BOOT_MODE pins | Processor pins that select whether it boots from flash or waits for a download over USB |

## Lost audio in takes with many tracks (2026-12-07)

**Result (B305, 2026-12-07).** A take of 6 tracks plus MIX at 192 kHz float in BAT DETECTOR kept up with the card for its whole
4 min 22 s, with COMB playing in the headphones and the phone page connected. The take is `261207_0185`. The recorder's
buffer was read about twice a second: at most 410,112 of its 1,585,152 frames (26%) were waiting to be written, and the error number
stayed 0. A shorter wait for the card between two readings would not show. A 4-track take was not made, since it writes less.

The files of `261207_0185`, and of `261207_0186` (50 s, with screen pictures read over Bluetooth during the take), pass
`tools/check_take.py`: all have the same number of frames, which is also what the recorder counted for `0185`. No stretch repeats,
and the MIX is the tracks added up in every half second, to -146 dB. So no file has lost audio that another one has. The test tones were
too quiet to check the phase, so a short loss at the same moment in every file is not ruled out by the files alone.

The CPU test's `lost` and `drop` columns count the patch's own input, which is separate from the recorder's. The rest of this section
is from reading the V2.03 code.

**The recorder's buffer.** Each channel has a ring of 1,585,152 frames at 192 kHz, in 8 blocks of 198,144 frames: 8.256 s, however
many tracks record. The ring descriptor is at 0x81913D30 and the audio starts at 0x83517AD8. The steady path is task 5's tick
`FUN_80db81c0` (every 24 ms), then task 6: `FUN_80db8e22`, `FUN_80dbc838`, `FUN_80dbcbe0`, `FUN_80dbd188`, `FUN_80de74b6`.

| Files, 192 kHz float | Card rate |
|---|---|
| 2 tracks | 1.54 MB/s |
| 4 tracks | 3.07 MB/s |
| 6 tracks | 4.61 MB/s |
| Stereo MIX, added to any of these | 1.54 MB/s |

**When the card is too slow.**

- With 7 blocks or more waiting, the X8 adds a mark named BOF and shows ERROR 5, "Buffer overflow". The take goes on.
- With more than 8 blocks in the ring, new audio overwrites audio that has not been written. The audio interrupt does not check
  for this. The file should keep its normal length, and the lost part should hold audio from 1,585,152 frames later, which
  appears again in its right place (inferred).
- With 16 blocks or more waiting, capture stops with ERROR 4, "Write Timeout".
- After a short write to the card, the X8 shows ERROR 3, "File Error", and pauses the take.

**Words to read during a take** (with 0x424A, remote code on):

| Address | Size | Content |
|---|---|---|
| 0x81914178 | u32 | Frames captured |
| 0x81914224 | u32 | Frames written to every file |
| 0x819140E1 | u8 | Blocks waiting |
| 0x8191411C | u32 | Set while the buffer is nearly full |
| 0x819140F6 | s16 | 1 after a write error |
| 0x81913F70 | u8 | Not 0 while the take moves to its next file |
| 0x8196A3E5 | u8 | Transport: 3 is recording |
| 0x819689A7 | u8 | The last ERROR number, kept until the next one |
| 0x81911658 | u32 | Number of marks |

Frames captured minus frames written is how full the ring is. A healthy value rises and falls with a peak near 1.5 blocks (1.55 s)
plus the time to write a block. Above 1,585,152 the take is losing audio. One read of 176 bytes from 0x81914178 gives both
counts, in the right order. The figure rises at most as fast as time passes, so reading it twice a second misses at most 0.5 s.
Audio lost before the ring, from a late interrupt, does not show in it, so the files have to be checked too.

**Arming tracks over Bluetooth** (code path read, not tried; TASCAM's app never sends these): button numbers 0x1D to 0x22 in class
0x10 toggle tracks 1 to 6, and 0x23 toggles the master, on MANUAL's main screen while stopped. A stereo-linked pair toggles together.
The state comes from a class 0x20 get of command 0x22: tracks 1 to 6, then MIX, where 0 is off.

**The test.** For 4 tracks plus MIX and then 6 tracks plus MIX, with the heaviest listening mode and steady tones playing near the
mics:

1. Read the counts twice a second, and note the highest fill.
2. In the files, with `python3 tools/check_take.py --tones 1013 7919 <files>`: each has the same number of frames, the tones have no
   jump in phase, and no stretch repeats 1,585,152 frames later.
