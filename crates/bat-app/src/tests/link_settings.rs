//! The settings over a link to a phone: what the two replies hold, and changing one by its number.

use super::*;

const INPUT_3: InputName = InputName { short: "3", long: "Input 3" };
const INPUT_4: InputName = InputName { short: "4", long: "Input 4" };

/// An app as on the X8, with everything offered.
fn offer_all(app: &mut BatApp) {
    app.set_inputs([Some(INPUT_3), Some(INPUT_4)]);
    app.set_mix_available(true);
    app.set_debug_available(true);
    app.set_draw_option_available(true);
    app.set_backlight_option_available(true);
    app.set_mix_file_available(true);
    app.set_pause_option_available(true);
    app.set_power_option_available(true);
    app.set_gain_switch_available(true);
    app.set_prerec_option_available(true);
    app.set_guano_available(true);
    app.set_remote_available(true);
    app.set_host_speaker(Some(true));
}

fn switches(app: &BatApp) -> u32 {
    let [values, _] = app.link_settings();
    u32::from_be_bytes([0, values[0], values[1], values[2]])
}

/// The numbers are part of the Bluetooth format, so this test lists them apart from the code.
#[test]
fn each_switch_has_its_own_number() {
    let read: [(u8, fn(&BatApp) -> bool); 18] = [
        (0, |app| app.mix_file()),
        (1, |app| app.guano()),
        (2, |app| app.pause_with_rec()),
        (3, |app| app.mute_while_recording()),
        (4, |app| app.speaker_switch()),
        (5, |app| app.cells_on_weak_usb()),
        (6, |app| app.clock_from_remote()),
        (7, |app| app.remote_on()),
        (9, |app| app.faster_return()),
        (10, |app| app.later_low_gain()),
        (11, |app| app.backlight_off()),
        (12, |app| app.debug_info()),
        (13, |app| app.draw_on_input_switch()),
        (14, |app| app.is_marked(CallKind::Bat)),
        (15, |app| app.is_marked(CallKind::Tone)),
        (16, |app| app.is_marked(CallKind::Audible)),
        (17, |app| app.is_marked(CallKind::Broadband)),
        (19, |app| app.mono()),
    ];
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    offer_all(&mut app);
    let [_, offers] = app.link_settings();
    // Number 8 is reserved, so it is not offered.
    assert_eq!(u32::from_be_bytes([0, offers[0], offers[1], offers[2]]), ((1 << 21) - 1) & !(1 << 8));
    for (number, state) in read {
        for on in [true, false, true] {
            let others = switches(&app) & !(1 << number);
            app.set_link_setting(number, on as u16);
            assert_eq!(state(&app), on, "switch {number}");
            assert_eq!(switches(&app), others | (on as u32) << number, "switch {number} changed another");
        }
    }
}

#[test]
fn the_other_settings_are_set_by_number_and_stay_in_range() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    offer_all(&mut app);
    app.set_link_setting(32, 3);
    app.set_link_setting(33, 2);
    app.set_link_setting(35, 523);
    app.set_link_setting(37, 4);
    app.set_link_setting(38, 5);
    assert_eq!(app.lowest_bat_call_hz(), 20_000.0);
    assert_eq!(app.auto_volume(), AutoVolume::BatsOnly);
    assert_eq!(app.het_lo_hz(), 52_500.0, "HET's tuning has steps of 0.5 kHz");
    let [values, _] = app.link_settings();
    assert_eq!(values[3] & 0x1f, 3 | 2 << 3);
    assert_eq!(values[4..], [2, 13, 2, 4 | 5 << 4]);
    // Past the ends.
    for number in [32, 33, 35, 37, 38] {
        app.set_link_setting(number, u16::MAX);
    }
    assert_eq!(app.lowest_bat_call_hz(), 25_000.0);
    let [values, _] = app.link_settings();
    assert_eq!(values[7], 4 | 5 << 4);
    app.set_link_setting(35, 0);
    assert_eq!(app.het_lo_hz(), 25_000.0, "not below Lowest bat call");
    // Numbers with no setting. 8 and 36 are reserved: they were the Older COMB switch and its tuning.
    let before = app.link_settings();
    assert_eq!((before[0][1] & 1, before[1][1] & 1), (0, 0), "8 is off and not offered");
    assert!(app.long_prerec(), "on by default");
    app.set_link_setting(20, 0);
    assert!(!app.long_prerec());
    app.set_link_setting(20, 1);
    assert!(app.long_prerec());
    app.set_link_setting(39, 5);
    assert_eq!(app.link_settings()[0][6], 5, "PITCH factor");
    app.set_link_setting(39, 99);
    assert_eq!(app.link_settings()[0][6], 5, "past the range gives the last");
    app.set_link_setting(39, 0);
    let before = app.link_settings();
    for number in [8, 21, 31, 36, 40, 255] {
        app.set_link_setting(number, 1);
        app.set_link_setting(number, 31);
    }
    assert_eq!(app.link_settings(), before);
}

#[test]
fn listen_to_is_chosen_by_number_among_what_is_offered() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    offer_all(&mut app);
    assert_eq!(app.link_settings()[1][3..], [0x3f, b'3', 0, b'4', 0]);
    for number in [5, 0, 3, 1, 4, 2] {
        app.set_link_setting(34, number);
        assert_eq!(app.link_settings()[0][3] >> 5, number as u8);
    }
    assert_eq!((app.feed(), app.source()), (Feed::Mix, MonitorSource::Second));
    // One input and no mix: only that input.
    app.set_mix_available(false);
    app.set_inputs([Some(INPUT_3), None]);
    assert_eq!(app.link_settings()[1][3..], [1 << 4, b'3', 0, 0, 0]);
    let before = app.source();
    app.set_link_setting(34, 5);
    assert_eq!(app.source(), before);
}

#[test]
fn what_the_host_does_not_offer_and_the_code_stay_as_they_are() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    let before = switches(&app);
    for number in [0, 2, 4, 5, 9, 10, 11, 12, 13] {
        for on in [0, 1] {
            app.set_link_setting(number, on);
        }
    }
    assert_eq!(switches(&app), before);
    // The link's own lock can't be turned on or off over the link, and the code is not sent.
    offer_all(&mut app);
    app.set_link_setting(18, 1);
    assert!(!app.phone_code_required());
    app.set_phone_code(*b"493817");
    app.set_phone_code_required(true);
    app.set_link_setting(18, 0);
    assert!(app.phone_code_required());
    assert_ne!(switches(&app) & 1 << 18, 0);
}

#[test]
fn nothing_changes_during_the_cpu_test() {
    let mut storage = vec![0.0f32; 1024];
    let mut app = BatApp::new(FS, &mut storage, buffers());
    offer_all(&mut app);
    assert_eq!(app.link_settings()[1][3] & 0x80, 0);
    app.start_cpu_test();
    assert_eq!(app.link_settings()[1][3] & 0x80, 0x80);
    let before = app.link_settings();
    app.set_link_setting(3, 1);
    app.set_link_setting(33, 2);
    assert_eq!(app.link_settings(), before);
}
