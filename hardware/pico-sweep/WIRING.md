# Pico sweep generator: breadboard wiring

A battery-powered test signal source for the X8 inputs, built from a Raspberry Pi Pico
and modules. It makes three kinds of signal:

- **DDS (AD9833):** clean sine from 0.1 Hz to over 1 MHz. Use it for sweeps above
  96 kHz to see where the X8 at 192 kHz lets tones fold back (an input at f shows up at
  192 − f kHz).
- **DAC (PCM5102A):** 192 kHz I2S audio for clean sweeps up to about 90 kHz, and audible
  exponential sweeps for impulse response (IR) capture through a powered speaker.
- **PWM / square (Pico pin GP14):** exact-frequency square waves from the PIO, and rough
  PWM sines and bat-like chirps. Needs no module.

![Wiring diagram](wiring.svg)

## Parts

| Part | Notes |
|---|---|
| Raspberry Pi Pico | USB-C version. Check that its pin labels match the original Pico. |
| AD9833 module | Has its own 25 MHz oscillator. |
| PCM5102A module | The common purple board with a 3.5 mm jack. |
| TP4056 charger module | Version with protection (pads OUT+, OUT−, B+, B−). |
| LiPo cell, 3.7 V 2500 mAh | Check plug polarity before connecting: these cells vary. |
| Schottky diode, SS14 or 1N5817 | Stops the Pico's USB 5 V from reaching the cell. |
| Slide switch | Power on/off. |
| 2 push buttons | MODE and START / STOP. |
| Piezo disc | Optional, for an acoustic test of the X8 mics. |
| 3.5 mm female jack or pigtail | Output to the X8. |
| 10 µF capacitor, 63 V or more | Non-polar (film or bipolar electrolytic). Blocks DC both ways. |
| Resistors | 100 Ω ×3, 1 kΩ ×2, 10 kΩ ×1 |
| 1 nF capacitor | PWM filter. |
| Two 3-pin headers and jumpers | SOURCE and LEVEL selection. |

## Pico pins

| Pico pin | GPIO | Connects to |
|---|---|---|
| 3 | GND | Ground for the buttons and PWM filter |
| 4 | GP2 | MODE button to GND (internal pull-up) |
| 5 | GP3 | START / STOP button to GND (internal pull-up) |
| 16 | GP12 | Piezo disc, through 100 Ω |
| 17 | GP13 | Other side of the piezo disc, through 100 Ω |
| 19 | GP14 | PWM / square out, through the 1 kΩ + 1 nF filter |
| 22 | GP17 | AD9833 FSYNC (SPI0 chip select) |
| 23 | GND | AD9833 AGND |
| 24 | GP18 | AD9833 SCLK (SPI0 SCK) |
| 25 | GP19 | AD9833 SDATA (SPI0 TX) |
| 31 | GP26 | PCM5102A BCK |
| 32 | GP27 | PCM5102A LCK |
| 34 | GP28 | PCM5102A DIN |
| 36 | 3V3 OUT | PCM5102A VIN, AD9833 VCC |
| 38 | GND | TP4056 OUT−, PCM5102A GND and SCK, AD9833 DGND |
| 39 | VSYS | Diode cathode. Diode anode goes through the switch to TP4056 OUT+. |

GP12 and GP13 are the two outputs of the same PWM slice, so the firmware can drive them in
antiphase. That puts 6.6 V peak to peak across the piezo instead of 3.3 V.

GP26 to GP28 match the default pins of the pico-extras `audio_i2s` library.

The Pico board already divides VSYS by 3 into GP29 (ADC3), so the firmware can read the
battery voltage with no extra wiring. GP25 is the on-board LED.

## Module settings

**PCM5102A.** Solder pads on the back: FLT to L, DEMP to L, XSMT to H, FMT to L. On the
front, bridge the SCK pad to GND, or wire the SCK pin to GND. With SCK grounded, the chip
makes its own system clock from BCK. If XSMT is left open the DAC stays muted.

**AD9833.** SPI mode 2 (clock idles high, data read on the falling edge). Its output is
about 0.6 V peak to peak, sitting on about 0.3 V of DC. The 10 µF capacitor removes the DC.

## Output to the X8

1. The SOURCE jumper picks which signal reaches the output: PWM, DDS, or DAC L.
2. The LEVEL jumper picks the level:
   - Middle to L: line level, through 1 kΩ.
   - Middle to M: mic level. The 10 kΩ and 100 Ω divider cuts the signal by about 40 dB.
3. The 10 µF capacitor blocks DC in both directions.
4. Use a 3.5 mm to 6.35 mm mono (TS) cable into an X8 combo input. A mono plug in a
   balanced input connects the cold side to ground, which is correct for an unbalanced
   source.

**Turn phantom power off on the X8 input before connecting.** The capacitor is rated for
it, but 48 V reaching a GPIO pin would destroy the Pico.

Start on mic level (LEVEL on M) and raise the X8 gain, rather than starting on line level.

The PCM5102A's own 3.5 mm jack is a separate line output for a powered speaker, used for
IR sweeps.

## Power

LiPo → TP4056 B+ and B− → TP4056 OUT+ → switch → Schottky diode → Pico VSYS.

- Charge the cell through the TP4056's USB port.
- Plugging USB into the Pico while the battery is connected is safe: the Pico takes power
  from USB, and the diode stops that 5 V from reaching the cell. The cell does not charge
  through the Pico's USB port.
- On battery, the Pico has no ground connection to the laptop or mains. That keeps hum from
  ground loops out of the X8 recording.
- The Pico's regulator works from 1.8 V to 5.5 V on VSYS, so it runs until the TP4056's
  protection cuts off the cell at about 2.5 V.

## Signal limits

| Source | Range | Quality |
|---|---|---|
| AD9833 | 0.1 Hz to over 1 MHz | Clean sine, 0.1 Hz steps. Best for the foldover test. |
| PCM5102A at 192 kHz | 20 Hz to about 90 kHz | Clean. Best for frequency response and IR. |
| PWM sine on GP14 | up to about 96 kHz | About 8 bits (noise floor near −48 dB). Fine for response checks. |
| PIO square on GP14 | any frequency | Exact frequency, but has odd harmonics (3f, 5f and so on). |
| Piezo disc | rough, a few kHz up to its resonances | Uneven. Use it to check that a mic hears ultrasound. |
