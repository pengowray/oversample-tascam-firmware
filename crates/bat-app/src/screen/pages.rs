//! The settings screen's Record, Phone and Tests pages, and the phone remote's notices on the main
//! screen.

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

use super::{
    BIG, BODY, BODY_BOLD, CENTER, Fb, Fixed, LEFT, RIGHT, SMALL, corner_notice_lines, hline, outline_selected, rounded,
    switch_control, text,
};
use crate::layout::{
    PHONE_CLOCK, PHONE_CODE, PHONE_CODE_BASELINE, PHONE_CODE_RIGHT, PHONE_REMOTE, QR_MARGIN, QR_MODULE, QR_TEXT_X,
    RECORD_GUANO, RECORD_LATER, RECORD_MIX_FILE, RECORD_PAUSE, RECORD_POWER, RECORD_PREREC, RECORD_RETURN, SOUND_MONO, SOUND_MUTE, SOUND_PHONE_VOLUME, SOUND_SPEAKER,
    TESTS_BACKLIGHT, TESTS_CPU_TEST, TESTS_DEBUG, TESTS_DRAW, panel_switch, phone_time, qr_card,
};
use crate::palette::*;
use crate::{BatApp, Mode, RemoteCommand, RemoteResult, Setting, qr};

/// In the title bar of the main screen while the remote's switch is on. Muted while it waits for
/// a tone, and in the accent colour while the chime decoders run.
pub(super) const TITLE_LABEL: &str = "REMOTE";
/// Beside a meter while its input is on its low-gain path (beside both meters on the mix).
pub(super) const LOW_GAIN: &str = "low gain";

pub(super) const REMOTE_NAME: &str = "Phone remote (experimental)";
pub(super) const REMOTE_HELP: [&str; 2] =
    ["Phone chimes set the clock, start or stop recording,", "and change the listening mode. BAT DETECTOR only"];
/// The beeps' words match the phone page's help.
pub(super) const REMOTE_BEEPS: [&str; 2] =
    ["Two rising notes: started. Two falling: stopped.", "One high: clock or mode set. One low: failed"];
pub(super) const CHIME_TEST_NAME: &str = "Phone time";
pub(super) const CHIME_TEST_HELP: &str = "Time from a chime";
/// Since B257 the phone's Set X8 clock always sets the clock; this switch is for the other commands.
pub(super) const CLOCK_FROM_REMOTE_NAME: &str = "Set clock from all chimes";
pub(super) const PAUSE_NAME: &str = "Pause with REC";
/// Each switch's line says what its current setting does: [off, on]. Help lines on the settings
/// pages have no full stop at the end; a full stop only separates two sentences.
pub(super) const PAUSE_STATE: [&str; 2] =
    ["REC is ignored during a take, so takes have no gaps", "REC pauses and resumes a take, with a MARK per pause"];
pub(super) const MUTE_NAME: &str = "Mute while recording";
pub(super) const MUTE_STATE: [&str; 2] =
    ["Sound keeps playing while recording", "No sound plays while recording. Uses less CPU"];
/// Under Auto volume's name.
pub(super) const AUTO_VOLUME_WHAT: &str = "Changes what you hear, not the recording";
/// Under Auto volume's choices, for Off, On and Bats only.
pub(super) const AUTO_VOLUME_STATE: [&str; 3] = [
    "Volume is set by the X8's volume control",
    "Quiet sounds are raised and loud sounds lowered",
    "Auto volume, and silent between marked sounds",
];
pub(super) const SPEAKER_NAME: &str = "Speaker";
/// Off, on, and on while the X8's own SPEAKER setting is off, which keeps the speaker silent.
pub(super) const SPEAKER_STATE: [&str; 2] =
    ["Sound plays through headphones only", "Plays when no headphones are plugged in"];
/// For listening with one earbud. Listen to's line, directly above, says what each ear hears.
pub(super) const MONO_NAME: &str = "Mono";
/// A button shown while a phone has turned the X8's output down. The line ends with the dB, as
/// "12 dB". A reviewer who saw only the pictures did not know what a switch here would do, or
/// that its panel would go (2026-12-09), so it is a button named for what it does.
pub(super) const PHONE_VOLUME_NAME: &str = "Back to full volume";
pub(super) const PHONE_VOLUME_LINE: &str = "A phone turned the X8's volume down ";
/// For 41 "dB", which a host uses for muted.
pub(super) const PHONE_MUTED_LINE: &str = "A phone muted the X8's sound";
pub(super) const SPEAKER_HOST_OFF: &str = "Silent: SPEAKER is off in GENERAL SETTINGS";
/// The X8 patch's answer to a USB supply under 1.5 A: POWER SOURCE SELECT to BATTERY, in place of
/// the stock question whose No turns on POWER SAVE MODE (44.1 and 48 kHz only).
/// The X8 patch makes TASCAM's PRE REC buffer up to 4 times longer for BAT DETECTOR's takes.
pub(super) const PREREC_NAME: &str = "Longer PRE REC";
pub(super) const PREREC_STATE: [&str; 2] = ["PRE REC keeps 2 s, as in TASCAM's own apps", "PRE REC keeps up to 8 s"];
/// On, and the take gets a MIX file, which leaves no room for a longer buffer.
pub(super) const PREREC_MIX: &str = "PRE REC keeps 2 s while the MIX file is saved";
/// The buffer's length goes between each pair, as one digit. The first while the host's buffer
/// is filling at that length, the second for the length the host would set.
pub(super) const PREREC_NOW: [&str; 2] = ["PRE REC is keeping the last ", " s"];
pub(super) const PREREC_WOULD: [&str; 2] = ["PRE REC keeps ", " s with these inputs"];
/// The host would not make it longer, by `PreRecLimit`: DUAL REC, the sample rate, anything else.
pub(super) const PREREC_NOT: [&str; 3] = [
    "PRE REC keeps 2 s while DUAL REC is on",
    "PRE REC is longer only at 176.4 or 192 kHz",
    "Not made longer with these recording settings",
];
pub(super) const POWER_NAME: &str = "Run from batteries on weak USB";
pub(super) const POWER_STATE: [&str; 2] =
    ["A USB supply under 1.5 A can turn on POWER SAVE MODE", "The X8 runs on its batteries, unless they are low"];
/// Each input from 3 to 6 is read on a high-gain and a low-gain path, and moves to the low-gain
/// one, which is noisier, for loud sounds. The X8 patch can make it come back sooner.
pub(super) const RETURN_NAME: &str = "Faster return to high gain";
pub(super) const RETURN_STATE: [&str; 2] =
    ["High gain returns as on a stock X8", "High gain returns 4 times sooner at 192 kHz"];
/// And can leave it on the high-gain path for 2 dB more, with less room before clipping.
pub(super) const LATER_NAME: &str = "High gain up to -1 dBFS";
pub(super) const LATER_STATE: [&str; 2] =
    ["Low gain starts at -3 dBFS", "Low gain starts at -1 dBFS. More risk of clipping"];
/// In the recording bar while Mute while recording silences the headphones.
pub(super) const MUTED_LABEL: &str = "MUTED";
/// On the main screen while the sound would go to the X8's speaker and the app is silent, so the
/// speaker does not play its own sound back through the microphones: in 1:1, and in HET tuned
/// below `SPEAKER_MIN_TUNING_HZ`.
pub(super) const SPEAKER_MUTED_LINES: [&str; 2] = ["Speaker is silent in 1:1.", "Plug in headphones to listen."];
pub(super) const SPEAKER_MUTED_LOW_LINES: [&str; 2] =
    ["Speaker is off: tuned below 30 kHz.", "Tune higher, or plug in headphones."];
/// On the main screen when REC was kept from pausing a take.
pub(super) const PAUSE_OFF_LINES: [&str; 2] = ["Pausing is off.", "STOP ends the take."];
pub(super) const CLOCK_FROM_REMOTE_STATE: [&str; 2] =
    ["Only the phone's \"Set X8 clock\" sets the clock", "Start, Stop and mode chimes also set the clock"];
pub(super) const CODE_NAME: &str = "Remote code";
/// The on line is short, because the code is at its right.
pub(super) const CODE_STATE: [&str; 2] = ["The X8 obeys commands from any phone", "Phone commands need a code"];
/// On the main screen when a command was refused: what is wrong, then [`CODE_FIX_LINES`], then
/// the code, grouped as on the Phone page.
pub(super) const CODE_NEEDED_LINE: &str = "Phone page needs the remote code.";
pub(super) const CODE_WRONG_LINE: &str = "Phone page has a different code.";
/// The QR code holds the code while the code is required (`qr.rs`).
pub(super) const CODE_FIX_LINES: [&str; 2] =
    ["Scan the QR code on the Phone tab,", "or type this code, then send again:"];
pub(super) const CODE_OLD_LINES: [&str; 2] = ["Phone command has an old time.", "Send again. Check phone's clock."];
pub(super) const CPU_TEST_NAME: &str = "CPU test";
pub(super) const CPU_TEST_HELP: [&str; 2] =
    ["Runs every listening mode with Auto volume off and on,", "8 s each, up to 3 min. Lists CPU load and lost input"];
pub(super) const MIX_FILE_NAME: &str = "MIX file";
/// The MIX file switch on follows MANUAL's REC READY for MASTER; off, it overrides it.
pub(super) const MIX_FILE_FOLLOWS: [&str; 2] =
    ["No MIX file: MASTER REC READY is off in MANUAL", "MIX file is saved, as MASTER REC READY is on in MANUAL"];
pub(super) const MIX_FILE_OVERRIDES: &str = "Overrides REC READY: no MIX file for BAT DETECTOR";
pub(super) const DEBUG_NAME: &str = "Debug info";
pub(super) const DEBUG_STATE: [&str; 2] =
    ["CPU and input figures are hidden", "CPU and input figures are shown on the main screen"];
/// For measuring what the drawing costs: see [`BatApp::draw_on_input`].
pub(super) const DRAW_NAME: &str = "Freeze the screen";
pub(super) const DRAW_STATE: [&str; 2] =
    ["Screen is redrawn up to 10 times a second", "Redrawn only after a touch, button press or wheel turn"];
/// Turns the backlight fully off after GENERAL SETTINGS > BACKLIGHT has dimmed it.
pub(super) const BACKLIGHT_NAME: &str = "Backlight off when dimmed";
pub(super) const BACKLIGHT_STATE: [&str; 2] =
    ["Backlight dims but stays faintly lit", "Backlight turns off after dimming. A touch lights it"];
/// At the foot of the Tests page on a host that keeps the other settings.
pub(super) const TESTS_RESET: &str = "Debug info and Freeze the screen reset at power-off";
pub(super) const GUANO_NAME: &str = "GUANO metadata";
pub(super) const GUANO_STATE: [&str; 2] =
    ["No GUANO metadata. WAV files are stock X8 files", "Each WAV file gets start time, recorder model, location"];
pub(super) const GUANO_HELP: &str = "Bat analysis apps read GUANO. Most audio apps ignore it";

/// Beside the QR code on the Phone page.
/// While a phone asks for the remote code over the host's link: the button in the QR code's
/// place, with the phone's number under these lines, and the text beside it.
/// A reviewer who saw only the picture read "the same number" as the code itself, the largest
/// number on the page, and "phone 47" as a phone's name (2026-12-09): the text names the number,
/// and the button says the phone shows it.
pub(super) const CODE_ASK_BUTTON: [&str; 2] = ["Give code to", "phone showing"];
/// "A phone": it may not be the owner's. A second reviewer read "Nothing is sent otherwise" as
/// "nothing is sent if your phone shows another number", which is false: a press gives the code
/// to the phone that asked.
pub(super) const CODE_ASK_HEADING: &str = "A phone asks for code";
pub(super) const CODE_ASK_PRESS: &str = "Press only if your phone";
/// The phone's number is between these two.
pub(super) const CODE_ASK_SHOWS: [&str; 2] = ["shows ", ". Nothing is"];
pub(super) const CODE_ASK_ELSE: &str = "sent unless you press";
pub(super) const QR_HEADING: &str = "Phone page";
pub(super) const QR_HELP: [&str; 2] = ["Plays the chimes.", "Scan with the phone"];
/// In place of the second line while the QR code holds the remote code.
pub(super) const QR_HELP_WITH_CODE: &str = "Scan to give the phone the code";
/// The clock command and the listening modes, on the remote panel's last line.
const LAST_SET_CLOCK: &str = "Set clock";
const LAST_MODE: [&str; 6] = ["HET mode", "COMB mode", "FD mode", "TE mode", "PITCH mode", "1:1 mode"];
pub(super) const CLOCK_SET_LINES: [&str; 1] = ["Phone: clock set"];
pub(super) const CLOCK_AFTER_TAKE_LINES: [&str; 2] = ["Phone: clock will be set", "when recording stops."];
pub(super) const CLOCK_FAILED_LINES: [&str; 2] = ["Could not set the clock.", "Try again from the phone."];
/// For each mode of `Mode::ALL`.
pub(super) const MODE_SET_LINES: [[&str; 1]; 6] = [
    ["Phone: listening mode HET"],
    ["Phone: listening mode COMB"],
    ["Phone: listening mode FD"],
    ["Phone: listening mode TE"],
    ["Phone: listening mode PITCH"],
    ["Phone: listening mode 1:1"],
];
/// Only PITCH is left out on the X8, because it cannot keep up there.
pub(super) const MODE_NOT_OFFERED_LINES: [[&str; 2]; 6] = [
    ["Phone asked for HET.", "Not offered on this X8."],
    ["Phone asked for COMB.", "Not offered on this X8."],
    ["Phone asked for FD.", "Not offered on this X8."],
    ["Phone asked for TE.", "Not offered on this X8."],
    ["Phone asked for PITCH.", "The X8 is too slow for it."],
    ["Phone asked for 1:1.", "Not offered on this X8."],
];

/// The line for a switch's current setting.
fn state(lines: &[&'static str; 2], on: bool) -> &'static str {
    lines[on as usize]
}

/// A panel with a name, a switch at the right of the name, and under it a line saying what the
/// current setting does, then any fixed help.
#[inline(never)]
fn switch_panel(fb: Fb, panel: Rectangle, name: &str, lines: &[&str], on: bool, selected: bool) {
    rounded(fb, panel, 6, PANEL);
    if selected {
        outline_selected(fb, panel);
    }
    let (x, y) = (panel.top_left.x + 10, panel.top_left.y);
    // The Phone page's 40 px panels have the same 8 px under their one line as the others. A
    // panel without a line (Mono) is 40 px too, with its name level with the middle of the switch.
    let lower = if lines.is_empty() { 8 } else { (panel.size.height as i32 - 48).min(0) };
    text(fb, &BODY, name, x, y + 20 + lower / 2, LEFT, TEXT);
    switch_control(fb, panel_switch(panel), on);
    for (line, y) in lines.iter().zip([y + 40 + lower, y + 54]) {
        text(fb, &SMALL, *line, x, y, LEFT, TEXT_MUTED);
    }
}

/// The room at the right of a button that opens a screen, kept clear of its text for the arrow.
#[cfg(test)]
const ARROW_ROOM: i32 = 18;

/// A button that opens a test's screen, with its help inside. The arrow at the right tells it
/// from a switch's panel, which has the same shape and nearly the same grey (a reviewer who saw
/// only the screenshots did not take the button for something to press, 2026-11-13).
#[inline(never)]
fn test_button(fb: Fb, button: Rectangle, name: &str, help: &[&str]) {
    rounded(fb, button, 4, BUTTON);
    let (x, y) = (button.top_left.x + 10, button.top_left.y);
    text(fb, &BODY_BOLD, name, x, y + 19, LEFT, TEXT);
    for (line, y) in help.iter().zip([y + 37, y + 51]) {
        text(fb, &SMALL, *line, x, y, LEFT, TEXT_MUTED);
    }
    let cx = button.top_left.x + button.size.width as i32 - 13;
    let cy = button.top_left.y + button.size.height as i32 / 2;
    // Drawn a row at a time: a stroked line would add about 1 KB of drawing code to the X8 patch.
    for dy in -6i32..=6 {
        let x = cx + 3 - dy.abs();
        hline(fb, x - 1, x, cy + dy, TEXT);
    }
}

/// What a take's files get, and the phone remote. Each panel is shown only on a host that offers
/// it, in a fixed place.
pub(super) fn record(app: &BatApp, fb: Fb) {
    if app.mix_file_available() {
        let selected = app.selected_setting() == Setting::MixFile;
        let line = if app.mix_file() { state(&MIX_FILE_FOLLOWS, app.manual_mix_file()) } else { MIX_FILE_OVERRIDES };
        switch_panel(fb, RECORD_MIX_FILE, MIX_FILE_NAME, &[line], app.mix_file(), selected);
    }
    if app.guano_available() {
        switch_panel(fb, RECORD_GUANO, GUANO_NAME, &[state(&GUANO_STATE, app.guano()), GUANO_HELP], app.guano(), false);
    }
    if app.pause_option_available() {
        let selected = app.selected_setting() == Setting::PauseWithRec;
        switch_panel(
            fb,
            RECORD_PAUSE,
            PAUSE_NAME,
            &[state(&PAUSE_STATE, app.pause_with_rec())],
            app.pause_with_rec(),
            selected,
        );
    }
    if app.shows(Setting::LongPreRec) {
        let selected = app.selected_setting() == Setting::LongPreRec;
        let on = app.long_prerec();
        let mix_saved = app.mix_file_available() && app.mix_file() && app.manual_mix_file();
        let (times, armed) = app.prerec_times();
        let mut with_length = [0u8; 48];
        let line = if on && mix_saved {
            PREREC_MIX
        } else if on && times == 1 && !armed {
            PREREC_NOT[app.prerec_limit() as usize]
        } else if on && (1..=4).contains(&times) {
            let [before, after] = if armed { PREREC_NOW } else { PREREC_WOULD };
            let (b, a) = (before.len(), after.len());
            with_length[..b].copy_from_slice(before.as_bytes());
            with_length[b] = b'0' + 2 * times;
            with_length[b + 1..b + 1 + a].copy_from_slice(after.as_bytes());
            // SAFETY: two `str`s with an ASCII digit between them.
            unsafe { core::str::from_utf8_unchecked(&with_length[..b + 1 + a]) }
        } else {
            state(&PREREC_STATE, on)
        };
        switch_panel(fb, RECORD_PREREC, PREREC_NAME, &[line], on, selected);
    }
    if app.power_option_available() {
        let selected = app.selected_setting() == Setting::CellsOnWeakUsb;
        let on = app.cells_on_weak_usb();
        switch_panel(fb, RECORD_POWER, POWER_NAME, &[state(&POWER_STATE, on)], on, selected);
    }
    if app.gain_switch_available() {
        let selected = app.selected_setting();
        let on = app.faster_return();
        let line = state(&RETURN_STATE, on);
        switch_panel(fb, RECORD_RETURN, RETURN_NAME, &[line], on, selected == Setting::FasterReturn);
        let on = app.later_low_gain();
        switch_panel(fb, RECORD_LATER, LATER_NAME, &[state(&LATER_STATE, on)], on, selected == Setting::LaterLowGain);
    }
}

/// What counts as a bat call, and the sounds to mark.
pub(super) fn detect(app: &BatApp, fb: Fb) {
    super::stepped_panel(app, fb, Setting::LowestBatCall);
    super::marks(app, fb);
}

/// What is heard, in the headphones and on the speaker: Listen to, Auto volume, then the two
/// switches, each shown only on a host that offers it.
pub(super) fn sound(app: &BatApp, fb: Fb) {
    super::stepped_panel(app, fb, Setting::ListenTo);
    let mono_shown = app.shows(Setting::Mono);
    if mono_shown {
        let selected = app.selected_setting() == Setting::Mono;
        switch_panel(fb, SOUND_MONO, MONO_NAME, &[], app.mono(), selected);
    }
    let place = |r| crate::layout::under_mono(r, mono_shown);
    let row = place(crate::layout::control_row(Setting::AutoLevel));
    rounded(fb, row, 6, PANEL);
    if app.selected_setting() == Setting::AutoLevel {
        super::outline_selected(fb, row);
    }
    super::auto_volume_row(app, fb);
    if app.input_kind() == crate::InputKind::Live {
        let selected = app.selected_setting() == Setting::MuteWhileRecording;
        let on = app.mute_while_recording();
        switch_panel(fb, place(SOUND_MUTE), MUTE_NAME, &[state(&MUTE_STATE, on)], on, selected);
    }
    if let Some(host_on) = app.host_speaker() {
        let selected = app.selected_setting() == Setting::Speaker;
        let on = app.speaker_switch();
        let line = if on && !host_on { SPEAKER_HOST_OFF } else { state(&SPEAKER_STATE, on) };
        switch_panel(fb, place(SOUND_SPEAKER), SPEAKER_NAME, &[line], on, selected);
    }
    let db = app.output_down_db().min(99);
    if db != 0 {
        // The line, one or two digits and " dB", without the formatting code.
        const N: usize = PHONE_VOLUME_LINE.len();
        let mut line = [b' '; N + 5];
        line[..N].copy_from_slice(PHONE_VOLUME_LINE.as_bytes());
        let mut at = N;
        if db >= 10 {
            line[at] = b'0' + db / 10;
            at += 1;
        }
        line[at] = b'0' + db % 10;
        line[at + 2] = b'd';
        line[at + 3] = b'B';
        // SAFETY: a `str`, then ASCII.
        let line = unsafe { core::str::from_utf8_unchecked(&line[..at + 4]) };
        let line = if db > 40 { PHONE_MUTED_LINE } else { line };
        let button = place(SOUND_PHONE_VOLUME);
        rounded(fb, button, 4, BUTTON);
        if app.selected_setting() == Setting::PhoneVolume {
            outline_selected(fb, button);
        }
        let (x, y) = (button.top_left.x + 10, button.top_left.y);
        text(fb, &BODY_BOLD, PHONE_VOLUME_NAME, x, y + 19, LEFT, TEXT);
        text(fb, &SMALL, line, x, y + 37, LEFT, TEXT_MUTED);
    }
}

/// The phone remote and its clock switch, the phone page's QR code, and the chime test.
pub(super) fn phone(app: &BatApp, fb: Fb) {
    if app.remote_available() {
        remote_panel(app, fb);
        let selected = app.selected_setting() == Setting::PhoneCode;
        let on = app.phone_code_required();
        switch_panel(fb, PHONE_CODE, CODE_NAME, &[state(&CODE_STATE, on)], on, selected);
        if let Some(code) = app.remote.code_shown() {
            // The largest text on the page: it is what the person reads off the screen.
            let y = PHONE_CODE.top_left.y + PHONE_CODE_BASELINE;
            text(fb, &BIG, grouped(&Grouped::new(&code)), PHONE_CODE_RIGHT, y, RIGHT, TEXT);
        }
        let selected = app.selected_setting() == Setting::ClockFromRemote;
        let line = state(&CLOCK_FROM_REMOTE_STATE, app.clock_from_remote());
        switch_panel(fb, PHONE_CLOCK, CLOCK_FROM_REMOTE_NAME, &[line], app.clock_from_remote(), selected);
    }
    let card = qr_card(app.remote_available());
    let y = card.top_left.y;
    if app.code_prompt_shown() {
        // A phone asks for the code over the host's link: a button in the QR code's place, which
        // nothing else on the page overlaps, so a tap meant for another control cannot press it.
        let digits = [b'0' + app.code_asked / 10, b'0' + app.code_asked % 10];
        // SAFETY: two ASCII digits (the number is 10 to 99).
        let number = unsafe { core::str::from_utf8_unchecked(&digits) };
        // Filled like Done: the grey of the panels did not look pressable where the QR code was.
        rounded(fb, card, 4, ACCENT);
        let x = card.center().x;
        for (line, y) in CODE_ASK_BUTTON.iter().zip([y + 36, y + 54]) {
            text(fb, &BODY_BOLD, *line, x, y, CENTER, TEXT);
        }
        text(fb, &BIG, number, x, y + 96, CENTER, TEXT);
        text(fb, &BODY_BOLD, CODE_ASK_HEADING, QR_TEXT_X, y + 14, LEFT, TEXT);
        text(fb, &SMALL, CODE_ASK_PRESS, QR_TEXT_X, y + 32, LEFT, TEXT);
        let after = text(fb, &SMALL, CODE_ASK_SHOWS[0], QR_TEXT_X, y + 46, LEFT, TEXT);
        let after = text(fb, &SMALL, number, after, y + 46, LEFT, TEXT);
        text(fb, &SMALL, CODE_ASK_SHOWS[1], after, y + 46, LEFT, TEXT);
        text(fb, &SMALL, CODE_ASK_ELSE, QR_TEXT_X, y + 60, LEFT, TEXT);
    } else {
        // With a remote code in use, the QR code holds it, and the phone page takes it from there.
        let code = if app.remote_available() { app.remote.code_shown() } else { None };
        qr_code(fb, card, &qr::rows(code));
        text(fb, &BODY_BOLD, QR_HEADING, QR_TEXT_X, y + 14, LEFT, TEXT);
        text(fb, &SMALL, qr::ADDRESS, QR_TEXT_X, y + 32, LEFT, TEXT);
        let scan = if code.is_some() { QR_HELP_WITH_CODE } else { QR_HELP[1] };
        for (line, y) in [QR_HELP[0], scan].iter().zip([y + 50, y + 64]) {
            text(fb, &SMALL, *line, QR_TEXT_X, y, LEFT, TEXT_MUTED);
        }
    }
    test_button(fb, phone_time(app.remote_available()), CHIME_TEST_NAME, &[CHIME_TEST_HELP]);
}

/// Black modules on a white card. Square corners, so the card's edge never cuts into the quiet zone.
fn qr_code(fb: Fb, card: Rectangle, rows: &[u32; qr::SIZE]) {
    let _ = card.into_styled(PrimitiveStyle::with_fill(Rgb565::WHITE)).draw(fb);
    let origin = card.top_left + Point::new(QR_MARGIN * QR_MODULE, QR_MARGIN * QR_MODULE);
    let module = Size::new(QR_MODULE as u32, QR_MODULE as u32);
    for y in 0..qr::SIZE {
        for x in 0..qr::SIZE {
            if rows[y] >> (qr::SIZE - 1 - x) & 1 == 1 {
                let at = origin + Point::new(x as i32 * QR_MODULE, y as i32 * QR_MODULE);
                let _ = Rectangle::new(at, module).into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK)).draw(fb);
            }
        }
    }
}

/// The debug figures' switch and the CPU test.
pub(super) fn tests(app: &BatApp, fb: Fb) {
    if app.debug_available() {
        let selected = app.selected_setting() == Setting::DebugInfo;
        switch_panel(fb, TESTS_DEBUG, DEBUG_NAME, &[state(&DEBUG_STATE, app.debug_info())], app.debug_info(), selected);
        test_button(fb, TESTS_CPU_TEST, CPU_TEST_NAME, &CPU_TEST_HELP);
    }
    if app.draw_option_available() {
        let selected = app.selected_setting() == Setting::DrawOnInput;
        // The switch itself, not `draw_on_input`, which is off during the CPU test.
        let on = app.draw_on_input_switch();
        switch_panel(fb, TESTS_DRAW, DRAW_NAME, &[state(&DRAW_STATE, on)], on, selected);
    }
    if app.backlight_option_available() {
        let selected = app.selected_setting() == Setting::BacklightOff;
        let on = app.backlight_off();
        switch_panel(fb, TESTS_BACKLIGHT, BACKLIGHT_NAME, &[state(&BACKLIGHT_STATE, on)], on, selected);
    }
}

/// The name of a phone command on the remote panel's last line.
fn command_name(command: Option<RemoteCommand>) -> &'static str {
    match command {
        Some(RemoteCommand::Start | RemoteCommand::StartWithMute(_)) => "Start",
        Some(RemoteCommand::Stop) => "Stop",
        Some(RemoteCommand::SetClock) => LAST_SET_CLOCK,
        Some(RemoteCommand::Listen(mode)) => LAST_MODE[mode_index(Mode::from(mode))],
        None => "Unknown command",
    }
}

fn remote_panel(app: &BatApp, fb: Fb) {
    rounded(fb, PHONE_REMOTE, 6, PANEL);
    let (x, y) = (PHONE_REMOTE.top_left.x + 10, PHONE_REMOTE.top_left.y);
    text(fb, &BODY, REMOTE_NAME, x, y + 20, LEFT, TEXT);
    switch_control(fb, panel_switch(PHONE_REMOTE), app.remote_on());
    for (line, y) in REMOTE_HELP.iter().zip([y + 40, y + 54]) {
        text(fb, &SMALL, *line, x, y, LEFT, TEXT_MUTED);
    }
    for (line, y) in REMOTE_BEEPS.iter().zip([y + 68, y + 82]) {
        text(fb, &SMALL, *line, x, y, LEFT, TEXT_MUTED);
    }
    let remote = &app.remote;
    text(
        fb,
        &SMALL,
        format_args!(
            "Tones heard {}. Chimes read {}, failed {}",
            remote.tones, remote.chimes_read, remote.chimes_failed
        ),
        x,
        y + 100,
        LEFT,
        TEXT,
    );
    match remote.last {
        Some(last) => {
            let name = command_name(last.message.command());
            let seconds = app.samples.saturating_sub(last.read_at) / app.sample_rate as u64;
            let line = format_args!("Last: {name}, {seconds} s ago, carrier {} dBFS", Fixed::new(last.level_dbfs, 0));
            text(fb, &SMALL, line, x, y + 114, LEFT, TEXT);
        }
        None => {
            text(fb, &SMALL, "No command read yet", x, y + 114, LEFT, TEXT_MUTED);
        }
    }
}

/// The code as it is shown, in two groups of three digits: `493 817`.
struct Grouped([u8; 7]);

impl Grouped {
    fn new(code: &[u8; 6]) -> Self {
        let [a, b, c, d, e, f] = *code;
        Self([a, b, c, b' ', d, e, f])
    }
}

fn grouped(code: &Grouped) -> &str {
    core::str::from_utf8(&code.0).unwrap_or("")
}

/// A command's outcome, in the corner of the waterfall. A refusal over the code gives the code
/// to type into the phone page.
pub(super) fn result_notice(app: &BatApp, fb: Fb, result: RemoteResult) {
    let first = match result {
        RemoteResult::CodeNeeded => CODE_NEEDED_LINE,
        RemoteResult::CodeWrong => CODE_WRONG_LINE,
        _ => return corner_notice_lines(fb, result_lines(result)),
    };
    let [second, third] = CODE_FIX_LINES;
    let code = Grouped::new(&app.remote.code.unwrap_or(*b"------"));
    corner_notice_lines(fb, &[first, second, third, grouped(&code)]);
}

/// A phone remote message from a newer phone page than this build reads.
pub(super) const UNKNOWN_LINES: [&str; 2] = ["Unknown phone command.", "Update the bat firmware."];

/// A command's outcome, in the corner of the waterfall.
pub(super) fn result_lines(result: RemoteResult) -> &'static [&'static str] {
    match result {
        RemoteResult::Started => &["Phone: recording started"],
        RemoteResult::AlreadyRecording => &["Phone asked to start.", "Already recording."],
        RemoteResult::Stopped => &["Phone: recording stopped"],
        RemoteResult::AlreadyStopped => &["Phone asked to stop.", "Already stopped."],
        RemoteResult::GuideOn => &["Cannot start: recording guide", "is on. Turn it off in MANUAL."],
        RemoteResult::PageOpen => &["Cannot start: MANUAL settings", "page open. Press PLAY, close it."],
        RemoteResult::NoResponse => &["Recorder did not respond to", "the phone's command within 5 s."],
        RemoteResult::Unknown => &UNKNOWN_LINES,
        RemoteResult::ClockSet => &CLOCK_SET_LINES,
        RemoteResult::ClockAfterTake => &CLOCK_AFTER_TAKE_LINES,
        RemoteResult::ClockFailed => &CLOCK_FAILED_LINES,
        RemoteResult::ModeSet(mode) => &MODE_SET_LINES[mode_index(mode)],
        RemoteResult::ModeNotOffered(mode) => &MODE_NOT_OFFERED_LINES[mode_index(mode)],
        // `result_notice` adds the code to these two.
        RemoteResult::CodeNeeded | RemoteResult::CodeWrong => &[],
        RemoteResult::CodeOld => &CODE_OLD_LINES,
    }
}

fn mode_index(mode: Mode) -> usize {
    Mode::ALL.iter().position(|&m| m == mode).unwrap_or(0)
}

/// Test helpers: each line that has a limit, with its width and the room for it.
#[cfg(test)]
pub(crate) fn lines_with_widths() -> std::vec::Vec<(std::string::String, i32, i32)> {
    use std::string::ToString;
    use std::vec::Vec;

    use embedded_graphics::prelude::Point;
    use u8g2_fonts::FontRenderer;
    use u8g2_fonts::types::VerticalPosition;

    let width = |font: &FontRenderer, line: &str| {
        font.get_rendered_dimensions(line, Point::zero(), VerticalPosition::Baseline).map_or(0, |d| d.advance.x)
    };
    let mut lines = Vec::new();
    let mut add = |font: &FontRenderer, line: &str, room: i32| lines.push((line.to_string(), width(font, line), room));
    let inside = PHONE_REMOTE.size.width as i32 - 20;
    for line in REMOTE_HELP.iter().chain(&REMOTE_BEEPS) {
        add(&SMALL, line, inside);
    }
    // A button that opens a screen has its arrow at the right.
    for line in &CPU_TEST_HELP {
        add(&SMALL, line, inside - ARROW_ROOM);
    }
    // Right of the QR code.
    let beside_qr = 314 - QR_TEXT_X;
    add(&BODY_BOLD, QR_HEADING, beside_qr);
    for line in QR_HELP.iter().chain([&qr::ADDRESS, &QR_HELP_WITH_CODE]) {
        add(&SMALL, line, beside_qr);
    }
    add(&SMALL, CHIME_TEST_HELP, phone_time(true).size.width as i32 - 20 - ARROW_ROOM);
    add(&BODY_BOLD, CHIME_TEST_NAME, phone_time(true).size.width as i32 - 20 - ARROW_ROOM);
    // The remote code's on line ends before the code, which is at most this wide.
    let code_width = width(&BIG, "888 888");
    add(&SMALL, CODE_STATE[1], PHONE_CODE_RIGHT - code_width - 8 - 16);
    // In the Phone page's 40 px panels the line is beside the switch, not under it.
    for line in [CODE_STATE[0]].iter().chain(&CLOCK_FROM_REMOTE_STATE) {
        add(&SMALL, line, 240);
    }
    add(&BODY, CODE_NAME, PHONE_CODE_RIGHT - code_width - 8 - 16);
    for line in [CODE_NEEDED_LINE, CODE_WRONG_LINE].iter().chain(&CODE_FIX_LINES) {
        add(&BODY, line, crate::layout::WF_W as i32 - 20);
    }
    let states =
        [MIX_FILE_FOLLOWS, DEBUG_STATE, DRAW_STATE, BACKLIGHT_STATE, GUANO_STATE, PAUSE_STATE, CLOCK_FROM_REMOTE_STATE];
    for line in states.iter().flatten().chain([&MIX_FILE_OVERRIDES, &GUANO_HELP, &TESTS_RESET]) {
        add(&SMALL, line, inside);
    }
    // The name's line ends at the switch.
    for name in [
        REMOTE_NAME,
        GUANO_NAME,
        MIX_FILE_NAME,
        DEBUG_NAME,
        DRAW_NAME,
        BACKLIGHT_NAME,
        CLOCK_FROM_REMOTE_NAME,
        PAUSE_NAME,
    ] {
        add(&BODY, name, 240);
    }
    add(&SMALL, "Tones heard 100. Chimes read 100, failed 100", inside);
    add(&SMALL, "Last: Start, 3600 s ago, carrier -100 dBFS", inside);
    add(&SMALL, "Last: Unknown command, 3600 s ago, carrier -100 dBFS", inside);
    for name in LAST_MODE.iter().chain([&LAST_SET_CLOCK]) {
        add(&SMALL, &std::format!("Last: {name}, 3600 s ago, carrier -100 dBFS"), inside);
    }
    for result in [
        RemoteResult::Started,
        RemoteResult::AlreadyRecording,
        RemoteResult::Stopped,
        RemoteResult::AlreadyStopped,
        RemoteResult::GuideOn,
        RemoteResult::PageOpen,
        RemoteResult::NoResponse,
        RemoteResult::Unknown,
        RemoteResult::ClockSet,
        RemoteResult::ClockAfterTake,
        RemoteResult::ClockFailed,
        RemoteResult::CodeOld,
    ]
    .into_iter()
    .chain(Mode::ALL.map(RemoteResult::ModeSet))
    .chain(Mode::ALL.map(RemoteResult::ModeNotOffered))
    {
        for line in result_lines(result) {
            add(&BODY, line, crate::layout::WF_W as i32 - 20);
        }
    }
    for line in PAUSE_OFF_LINES {
        add(&BODY, line, crate::layout::WF_W as i32 - 20);
    }
    lines
}
