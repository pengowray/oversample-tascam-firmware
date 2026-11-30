# Stereo USB bat mic with a wireless listening link: draft spec

Status: draft for discussion. Part choices, prices and JLCPCB stock are from memory and
have not been checked yet.

Two boards, both assembled by the board house:

- **Mic board:** two PDM ultrasonic mics, 192 kHz 16-bit stereo over USB to a phone. It
  also converts the bat calls to audible stereo and transmits that by radio.
- **Receiver board:** receives the audible stereo and plays it through wired headphones.
  It is our own receiver, so the delay can be under 20 ms. It does not work with
  Bluetooth headphones.

## Mic board

| Block | Part | Notes |
|---|---|---|
| MCU | RP2350A + 4 MB QSPI flash + 12 MHz crystal | Raspberry Pi reference circuit |
| Mics | 2 × Knowles SPH0641LU4H-1 (PDM, bottom port) | One at each end of the board, about 14 cm apart. One has SELECT tied high and one low, so both share one clock and one data line. |
| Mic clock | 3.072 MHz from the RP2350 PIO | Puts the mics in ultrasonic mode. 3.072 MHz / 16 = 192 kHz. |
| Radio | ESP32-C3-MINI-1 module | Certified module with its own antenna, so the board has no RF layout. Runs ESP-NOW. |
| USB | USB-C socket, full speed | USB audio class: 2 channels, 16-bit, 192 kHz (768 bytes per ms) |
| Mic supply | Low-noise 3.3 V regulator (LP5907 class) + ferrite and capacitors | Separate from the radio's supply |
| Radio supply | Second 3.3 V regulator + 100 µF or more next to the module | Keeps transmit bursts off the mic supply |
| Battery | LiPo connector (JST-PH 2 mm), TP4056-class charger with protection, power-path diode, slide switch | Fitted on the first order. The cell charges whenever USB is connected. With USB unplugged the board runs from the cell and transmits by radio only. |
| Controls | 1 button, 1 RGB LED, BOOTSEL button, SWD pads | |

### RP2350 pins

| GPIO | Use |
|---|---|
| GP2 | PDM clock to both mics |
| GP3 | PDM data from both mics (left on one clock edge, right on the other) |
| GP4 to GP7 | SPI to the ESP32-C3 (audio out, commands) |
| GP8 | ESP32-C3 ready / handshake |
| GP9 | ESP32-C3 enable (radio fully off when not wanted) |
| GP10, GP11 | UART to the ESP32-C3 boot pins, so the RP2350 can update its firmware |
| GP12 | Button |
| GP13 | RGB LED (WS2812 class) |
| GP26 | Battery voltage through a divider |
| others | Brought out to a header: I2C, 4 spare GPIO, 3.3 V, GND |

### Signal path

1. PIO samples the shared PDM data line on both clock edges.
2. Firmware filters each mic's bitstream down to 192 kHz 16-bit.
3. USB sends 192 kHz stereo to the phone.
4. In parallel, firmware converts to audible stereo (heterodyne, frequency division or
   time expansion) at 24 kHz, compresses it 4:1 with IMA ADPCM (about 192 kbit/s), and
   passes it to the ESP32-C3.
5. The ESP32-C3 sends it by ESP-NOW in packets of about 5 ms.

### Shape

A bar about 150 mm × 18 mm, 4-layer PCB. Mics at the two ends, USB-C in the middle of one
long edge on a short lead, radio module at the centre with its antenna overhanging the
edge. Attaches to the back of a phone with a magnetic ring, or to a strap or tripod.

## Receiver board

| Block | Part | Notes |
|---|---|---|
| MCU and radio | ESP32-C3-MINI-1 module | Same module as the mic board |
| Headphone output | ES8388 stereo codec (I2S audio, I2C control) | Has its own headphone driver. 3.5 mm jack. |
| Power | LiPo connector, TP4056-class charger with protection, USB-C for charging, slide switch | |
| Controls | Volume up, volume down, mode button, LED | Mode button also changes the mic's listening mode over the radio |

Target delay from mic to headphones: under 20 ms (5 ms packet, 10 ms receive buffer, a
few ms of processing).

The same receiver can later play a Morse sidetone from key-down and key-up messages sent
by the keyer board.

## Power

| Board | Estimate |
|---|---|
| Mic board, USB only | 30 to 45 mA from 5 V |
| Mic board with radio on | 60 to 120 mA average, short peaks to about 300 mA |
| Mic board on battery, radio on | About 8 hours or more from a 1000 mAh cell |
| Mic board charging from a phone | Adds up to the charge current, set to 100 mA so a phone is not drained quickly |
| Receiver | 80 to 120 mA, so 4 hours or more from a 500 mAh cell |

Radio transmit power will be set low. The link only needs to cover some tens of metres.

## Cost estimate

| Order | Parts per board | Five boards assembled and shipped |
|---|---|---|
| Mic board, with charger (cell bought separately) | about $10 to $13 | about $105 to $135 |
| Receiver board | about $7 to $10 | about $90 to $120 |

## Risks

- **PDM noise near 80 kHz.** The mic's noise rises toward the top of its band. Expected to
  beat AudioMoth-class devices, not Pettersson-class.
- **Radio noise.** The mics are digital, so radio pickup on signal traces is not a
  concern. Supply noise is handled by the two separate regulators.
- **CPU load.** Two PDM filters plus USB plus the audible conversion on one RP2350. It has
  two cores and should fit, but this is not measured.
- **Phone compatibility.** 192 kHz USB audio works with bat apps on Android. iPhone
  support depends on the app.

## To decide

1. Is the 150 mm bar the right shape, or should the mics be on a shorter board?
2. Are both boards ordered together, or the mic board first?

## Next steps

1. Check every part against JLCPCB stock and current prices.
2. KiCad schematics for both boards.
3. Layout, review, order.
4. Firmware: PDM capture and USB audio first, then the radio link.
