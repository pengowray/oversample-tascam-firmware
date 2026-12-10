# Checks to run on the X8 with B317

These checks have not been run on an X8. Most are for B315, B316 and B317. B315 was installed on 2026-12-09 and used in
the field, but these checks were not run on it. Two sections cover older changes: Delete (B314) and the phone page's
own features. B317 includes everything before it. The reasons for each check are in [HOMEBREW.md](HOMEBREW.md),
Steps 83, 84 and 85.

Each check says what to do, then **Pass:** with the result to expect. Write anything else under the check.

"The phone page" is https://remote.oversample.com, on its **X8 Bluetooth** tab. Paths on the X8 are written with >,
for example BAT DETECTOR > SETTINGS > Phone, where SETTINGS is the three-line button at the top left of BAT DETECTOR.

## Before you start

1. Make B317 at https://x8bat.oversample.com and install it as the page says.
2. Fit the AK-BT1. Open the phone page and press **Connect to X8**.
   **Pass:** the **Bat commands** heading has `bat firmware B317` at its right.
3. On the X8, turn on BAT DETECTOR > SETTINGS > Phone > `Remote code`. On the phone page, press **Edit** beside the
   X8's name and type the code into **Remote code**, or press **Get the code from the X8**. Connect again.
   **Pass:** the page says `Remote code in use`.

Keep `Remote code` on for the checks, except where a check says to turn it off.

## Power off from the phone (B317)

**Power off the X8** is a button at the end of the phone page. If the X8 stays on its logo screen and does not turn
off, that is a fail: take out the batteries and unplug the USB cable.

1. Do this three times: with BAT DETECTOR, then MANUAL, then the LAUNCHER on the X8's screen, and the X8 not
   recording or playing. Before each one, change a setting you can see (for example HET tuning). Press
   **Power off the X8**, then **Power off**.
   **Pass:** the X8 shows its logo screen and turns off. It turns on again at its power switch, and the changed setting
   is still set.
2. Start a take. Note how long it has run, then press **Power off the X8**, then **Power off**. Turn the X8 on.
   **Pass:** the take's file is on the card, its length matches the time recorded, and it plays to the end.
3. Turn HOLD on, then press **Power off the X8**, then **Power off**.
   **Pass:** the X8 turns off.
4. If the page ever says "The X8 did not power off", note what was on the X8's screen. A pop-up on the screen takes
   the first press.
   **Pass:** pressing **Power off the X8** again turns it off.

## Low gain on the phone (B317)

`low gain` means the input has switched to its second, low-gain converter because of a loud sound.

1. With inputs 3 and 4 on, clap close to their mics.
   **Pass:** each time the X8's meter shows `low gain` for an input, the phone page shows `low gain` beside that
   input's meter, in the bar at the top of the page and under **Levels**.
2. Set inputs 5 and 6 to EXT IN and play something loud into it.
   **Pass:** neither the X8 nor the phone page shows `low gain` for inputs 5 and 6.

## PITCH factor and muting from the phone (B316)

1. On the phone page, press **PITCH** under **Listening mode**, then change **PITCH: divide frequency by**.
   **Pass:** the pitch in the headphones changes, and the X8's screen shows the new factor.
2. Move the phone page's **X8 volume** slider to its lowest step, where it says `Muted`. Then open BAT DETECTOR,
   MANUAL and playback in turn, listening in the headphones.
   **Pass:** no sound on each screen, and no click when the slider reaches `Muted`. BAT DETECTOR > SETTINGS > Sound
   says "A phone muted the X8's sound".
3. Move the slider up from `Muted`.
   **Pass:** the sound comes back as loud as before muting, with no click.
4. With the sound on, unplug the headphones and plug them back in.
   **Pass:** the sound comes back at the slider's level.

## Longer PRE REC (B315)

Turn on PRE REC: the box beside **Record** on the phone page, or PRE REC in REC SETTINGS. Use BAT DETECTOR unless a
check says MANUAL. BAT DETECTOR > SETTINGS > Record says how long PRE REC keeps ("PRE REC keeps 6 s with these
inputs", for example). Below, "the length on the X8" means that number.

Oversample shows a file's `X8Bat|Preroll`: the seconds recorded before REC was pressed.

1. Turn on REC PAUSE, inputs 3 and 4, and 32-bit float. Press REC for standby, wait 10 s, then clap and press REC
   at once. Record 10 s and stop.
   **Pass:** the clap is about 6 s into the file, `X8Bat|Preroll` is about 6, and there is no gap or repeated sound
   at that point.
2. The same with REC PAUSE off: from stopped, wait 10 s, clap and press REC.
   **Pass:** the clap is as far into the file as the length on the X8. A 2 s start is expected when the X8 says
   "PRE REC keeps 2 s while the MIX file is saved".
3. Record five short takes in a row, with the most tracks you use.
   **Pass:** no write error on the X8's screen.
4. With PRE REC on, pause a take for a few seconds and resume it.
   **Pass:** the file has no repeated sound where the take resumed.
5. Set the smallest file size in REC SETTINGS, and record until the take splits into a second file.
   **Pass:** the two files join with no gap or repeated sound.
6. In MANUAL with PRE REC on, clap and press REC at once.
   **Pass:** the clap is about 2 s into the file, as on TASCAM's own firmware.
7. In standby with PRE REC on, turn on a track that was off, then clap and press REC.
   **Pass:** that track's file has the clap at the same place as the other tracks' files.

## Volume, Remote code and screen (B315)

1. Set the phone page's **X8 volume** low. Then, in turn: move it from `Muted` up, open an app on the X8 from the
   LAUNCHER, and play sound from a computer through the X8 as a USB audio device.
   **Pass:** each time, the sound stays at the slider's level, with no loud burst.
2. On the phone page, press **Edit** and clear **Remote code**, then connect again. On the X8, open
   BAT DETECTOR > SETTINGS > Phone. On the phone page, press **Get the code from the X8**.
   **Pass:** within 2 s, a button "Give code to phone showing" with the phone's number appears on the X8.
   Touch it. **Pass:** the page gets the code and connects.
   Clear the code again, press **Get the code from the X8**, then press **Cancel** on the phone page.
   **Pass:** the button on the X8 goes away.
3. With the X8 on USB power, press **Turn X8 screen off** (under **X8 screen** on the phone page) and watch the X8
   for 5 minutes.
   **Pass:** the screen stays dark.

## Remote code off (B314 and B317)

Turn off BAT DETECTOR > SETTINGS > Phone > `Remote code`, and connect the phone again.

1. Open **BROWSE** on the phone page.
   **Pass:** there is no Delete button, and the page says where to turn the code on.
2. Look at **Power off the X8**.
   **Pass:** it is greyed out, with "To use this, turn on Remote code on the X8: BAT DETECTOR, SETTINGS, Phone tab."
3. Turn `Remote code` on again and connect with the code. In **BROWSE**, delete a take you don't need.
   **Pass:** the file is gone from BROWSE and from the X8's own file list.

## The phone page's own features

These check the phone page only. They work with any build from B303 on.

1. Under **Bat settings**, press **Save as favourite** and type a name. Change one setting. Press the favourite, then
   **Apply**.
   **Pass:** the X8 shows the value saved in the favourite.
   Press **Undo**. **Pass:** the X8 shows the value from before Apply.
2. Close the phone page and open it again.
   **Pass:** the favourites are still listed.
3. Tick **PRE REC** beside **Record**.
   **Pass:** a **Standby** button appears at the end of the row, and Stop, Record and PRE REC stay where they were.

## If the X8 freezes or will not start

1. Put TASCAM's `#PortaX8_0217.203` in the card's `UTILITY` folder, if it is not there.
2. Turn the X8 off. If it will not turn off, take out the batteries and unplug the USB cable.
3. Hold HOME and REC while turning it on, and install the file.
