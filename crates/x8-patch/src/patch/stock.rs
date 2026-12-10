/// The system mode: 0 or 1 for a normal start, 3 in firmware update mode.
pub const SYSTEM_MODE: *const u8 = 0x8196_9dd9 as *const u8;
/// The key handler the launcher and app screens share (Thumb address).
pub const KEY_HANDLER: usize = 0x80da_c0d5;
/// Qt's two framebuffers: 320 x 480, RGB565, mapped uncached by the MPU.
pub const FRAMEBUFFERS: [usize; 2] = [0x87e0_0000, 0x87e4_b000];
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 480;

/// Literal that Qt's present function (0x80e2b574) uses as the LCDIF
/// register base for its writes, NEXT_BUF among them (base + 0x4c).
/// Nothing else reads it.
pub const PRESENT_LCDIF_LITERAL: *mut usize = 0x80e2_b71c as *mut usize;
pub const LCDIF_CTRL_SET: usize = 0x402b_8004;
/// The display controller's current and next buffer registers.
pub const LCDIF_CUR_BUF: *const usize = 0x402b_8040 as *const usize;
pub const LCDIF_NEXT_BUF: *mut usize = 0x402b_8050 as *mut usize;
/// `FUN_80e0364a(x, y, pressed)`: posts a touch to Qt's event queue;
/// the touch poll (task 9) calls it on every change (Thumb address).
pub const QT_TOUCH: usize = 0x80e0_364b;
/// `FUN_80df4e84()`: the touch poll, called every second pass of task 9's input scan, about every
/// 8 ms (Thumb address).
pub const TOUCH_POLL: usize = 0x80df_4e85;

/// Where `EDMA_SetCallback` stored the audio callback: the channel 9
/// (SAI1 receive) eDMA handle's first word.
pub const AUDIO_CALLBACK_SLOT: *mut usize = 0x2001_024c as *mut usize;
/// The stock audio callback (ITCM, Thumb address).
pub const AUDIO_CALLBACK: usize = 0x0002_adfd;
/// Ring index of the input block the callback is about to process.
pub const AUDIO_INDEX: *const u32 = 0x2001_0268 as *const u32;
/// Three input blocks of 0x180 bytes: per frame 12 signed 32-bit words.
pub const INPUT_BLOCKS: usize = 0x2000_e340;
/// The word in an input frame that carries each of inputs 1 to 6 (the
/// high gain path of its dual-gain pair). EXT IN uses the words of inputs
/// 5 and 6.
pub const INPUT_WORDS: [u32; 6] = [2, 5, 0, 6, 8, 11];
/// DSP state + 0x622: 1 when tracks hear inputs 1 and 2 swapped.
pub const SWAP_INPUTS_1_2: *const u8 = 0x0002_a2ce as *const u8;
/// Settings + 0x30, one byte every 0x20 bytes for tracks 1 to 6: the pair
/// of inputs the track hears (INPUT SELECT), 1 INPUT 1-2, 2 INPUT 3-4,
/// 3 INPUT 5-6, 4 EXT IN. An odd track hears the left of the pair.
pub const TRACK_SOURCES: *const u8 = 0x81e8_c8ac as *const u8;
pub const TRACK_SOURCE_STEP: usize = 0x20;
pub const TRACKS: usize = 6;
/// Settings + 0x200 and + 0x204: bit 0 to 5 set in either word when track
/// 1 to 6 is turned on (red on MANUAL's INPUT screen).
pub const TRACKS_ON: [*const u32; 2] = [0x81e8_ca7c as *const u32, 0x81e8_ca80 as *const u32];
/// Three output blocks of 0x40 bytes: per frame left, right.
pub const OUTPUT_BLOCKS: usize = 0x2001_04c0;
/// Rate class: 0 for 44.1/48 kHz, 1 for 88.2/96, 2 for 176.4/192.
pub const RATE_CLASS: *const u8 = 0x0002_a2cb as *const u8;
/// The output gain (f32), smoothed once per block towards -10^(-v/20)
/// for the 0 to 10 dB output level setting (settings + 0x253). It falls
/// towards 0 only while a sample rate change mutes the output.
pub const OUTPUT_GAIN: *const f32 = 0x0002_9ed8 as *const f32;
/// The value that gain moves towards (audio state 0x29cac + 0x230), written by `FUN_000168ae`:
/// 0 while muted, -1.0 in USB mode 3, otherwise -10^(-v/20) for OUTPUT LEVEL v.
pub const OUTPUT_GAIN_TARGET: *mut f32 = 0x0002_9edc as *mut f32;

/// Message fields (a copy on task 1's stack): +0 category (0 = input),
/// +4 kind (0 button, 2 wheel, 9 swallowed), +8 button code or count.
pub const KIND_BUTTON: u16 = 0;
pub const KIND_WHEEL: u16 = 2;
pub const KIND_SWALLOWED: u16 = 9;
pub const NO_KEY: i32 = 0x4d;
/// A button code that no button gives and that task 1's loop, `FUN_80d700a4`, `FUN_80d91138` and
/// the app and recording screens' handlers do nothing with; a pop-up's handler drops it. With HOLD on, task 1 answers it with
/// the HOLD pop-up, as it does any button.
pub const UNUSED_BUTTON: i32 = 0x4c;
/// The button code that the stock button events `FUN_80d6c058` post once the power switch has been
/// held for 15 repeats with HOLD off. Task 1's loop answers it with the power-off `FUN_80dcf588`,
/// which gives task 4 command 21: that ends a take, saves the settings and turns the X8 off.
pub const POWER_KEY: i32 = 0x54;
pub const PLAY: i32 = 0x05;

/// The RTOS's uITRON calls (ITCM, Thumb addresses). `cre_tsk(id, pk)`
/// accepts ids 1 to 23 (the maximum is at 0x20004148), returns -41 when
/// the id is taken, and starts the task at once with attribute TA_ACT.
/// `dly_tsk(ms)` sleeps the calling task (the kernel tick is 2 ms).
pub const CRE_TSK: usize = 0x0002_d4a3;
pub const DLY_TSK: usize = 0x0001_a7f5;
pub const HOME: i32 = 0x06;
pub const MARK: i32 = 0x2b;

/// The recording screen's key handler, installed from record standby to
/// the end of a take in place of KEY_HANDLER (Thumb address).
pub const REC_KEY_HANDLER: usize = 0x80dd_3f9d;
/// Qt's bridge setter `FUN_80d6946c(bridge, property, value, from_c)`;
/// property 6 opens an app by its Qt number (Thumb address).
pub const BRIDGE_SET: usize = 0x80d6_946d;
pub const APP_PROPERTY: usize = 6;
pub const QT_MANUAL: usize = 1;
/// `FUN_80d6a1c0(bridge, slot)`: loads a USER SETTINGS preset, slot 0 to 2
/// (Thumb address).
pub const LOAD_USER_SETTINGS: usize = 0x80d6_a1c1;
/// `FUN_80d6a0f8(bridge, slot, app, from_c)`: with from_c = 0 and app 0,
/// asks the C core to delete a preset (Thumb address).
pub const DELETE_USER_SETTINGS: usize = 0x80d6_a0f9;
/// The bridge's USER SETTINGS slots: per slot, the Qt number of the app
/// whose settings it holds (1 MANUAL, 2 PODCAST, 9 POCKET STUDIO), or 0.
pub const USER_SETTINGS_SLOTS: *const u32 = 0x81e9_da60 as *const u32;
/// The launcher's cursor, an int property at root + 0xd360: 1 MANUAL to
/// 14 POCKET STUDIO, with 11 to 13 for USER SETTINGS 1 to 3.
pub const CURSOR_PROPERTY: usize = 0xd360;
pub const CURSOR_USER_SETTINGS_1: i32 = 11;
/// `FUN_80e02a34(property)`: a pointer to a Qt property's value, noting
/// the read for the binding being evaluated (Thumb address).
pub const PROPERTY_VALUE: usize = 0x80e0_2a35;
/// `FUN_80e3ea10(to, from)` assigns a Qt for MCUs string and
/// `FUN_80e03154(string)` releases one (Thumb addresses).
pub const STRING_ASSIGN: usize = 0x80e3_ea11;
pub const STRING_RELEASE: usize = 0x80e0_3155;
/// The launcher's text bindings `(out, binding, root)`: the title,
/// description lines 1 to 6, and the label shown over the title in delete
/// mode (Thumb addresses).
pub const LAUNCHER_TEXTS: [usize; 8] =
    [0x80f2_326b, 0x80f2_393d, 0x80f2_3da9, 0x80f2_4225, 0x80f2_4695, 0x80f2_4ad9, 0x80f2_4e59, 0x80f2_9139];
/// `FUN_80f23220(binding, root)`: the title's y, (H + 1) / 2 - 100, or
/// - 25 for the USER SETTINGS tiles, which have no description (Thumb).
pub const TITLE_Y: usize = 0x80f2_3221;
pub const USER_SETTINGS_TITLE_DROP: usize = 75;
/// The USER SETTINGS 2 and 3 tiles' delete badges `(binding, root)`:
/// slot in use and delete mode on (Thumb addresses).
pub const DELETE_BADGES: [usize; 2] = [0x80f2_a7e5, 0x80f2_b2b9];
/// The USER SETTINGS 2 and 3 tiles' icon visibility `(binding, root)`:
/// slot in use and delete mode off (Thumb addresses).
pub const ICONS_SHOWN: [usize; 2] = [0x80f2_aa41, 0x80f2_b511];
/// Those tiles' icon `(out, binding, root)`, which writes an image pointer to
/// `out`, and its height and width `(binding, root)`. The icon's x and y centre
/// it from its size (Thumb addresses).
pub const ICON_IMAGES: [usize; 2] = [0x80f2_a80d, 0x80f2_b2e1];
pub const ICON_HEIGHTS: [usize; 2] = [0x80f2_a969, 0x80f2_b439];
pub const ICON_WIDTHS: [usize; 2] = [0x80f2_a9d5, 0x80f2_b4a5];
/// Settings + 0x194: 0 when REC PAUSE is on, so the firmware mutes every
/// input in the mix while the recorder is stopped (ITCM 0x161d8).
pub const MONITOR_WHEN_STOPPED: *const u8 = 0x81e8_ca10 as *const u8;
/// DSP state + 0x625: the app's page. Most pages mute the inputs (ITCM 0x161ec
/// keeps them only on 0, 7 and 0xb), and the firmware ignores REC on any but 0.
pub const DSP_PAGE: *const u8 = 0x0002_a2d1 as *const u8;
/// DSP state + 0x1b0, one word every 0x14 bytes for channels 0 to 5: 1 while
/// the firmware has that input muted in the mix, for REC PAUSE or an open
/// settings page among other reasons.
pub const CHANNEL_MUTED: *const u32 = 0x0002_9e5c as *const u32;
pub const CHANNEL_MUTED_STEP: usize = 0x14;
/// The layout word for an 8-bit alpha image: what `FUN_80e06310` returns and
/// the launcher icons' static constructors store in each tile (ITCM).
pub const ALPHA8_LAYOUT: *const u8 = 0x0001_e498 as *const u8;
/// The logo screen's pixels for "Portacapture X8" without the descender of the p (245 x 21), and
/// for that descender (6 x 7): 8-bit alpha masks in the main application, each read only through
/// its stock tile descriptor. tools/x8patch.py checks that they are the stock bytes.
pub const LOGO_PORTACAPTURE_PIXELS: *const u8 = 0x812f_4f44 as *const u8;
pub const LOGO_DESCENDER_PIXELS: *const u8 = 0x8176_6f5c as *const u8;
/// The dark grey that static constructors store in the logo screen's two images.
pub const LOGO_COLOUR: u32 = 0xff3e_3e3e;
/// The colour that those constructors store in each launcher icon: opaque white.
pub const ICON_COLOUR: u32 = 0xffff_ffff;
/// `FUN_80e05870(property, &value)`: sets a Qt property (Thumb address).
pub const SET_PROPERTY: usize = 0x80e0_5871;
/// The open app in the C core's numbering: 0 the LAUNCHER, 2 MANUAL.
pub const APP: *const u8 = 0x81e8_ca90 as *const u8;
pub const C_LAUNCHER: u8 = 0;
pub const C_MANUAL: u8 = 2;
/// The stock BACKLIGHT timer's flag: 1 once it has dimmed the backlight, 0 after a touch, button
/// or wheel turn (task 1's input state + 0x10; see work/notes/backlight.md).
pub const BACKLIGHT_DIMMED: *const u8 = 0x8196_a3f0 as *const u8;
/// GENERAL SETTINGS > BACKLIGHT in seconds, signed (settings + 0x26): 0 OFF, below 0 ALWAYS.
pub const BACKLIGHT_TIME: *const i16 = 0x81e8_c8a2 as *const i16;
/// The PWM value last written to the backlight: 1 dimmed, 5, 35 or 55 for BRIGHTNESS LOW to HIGH.
pub const BACKLIGHT_PWM: *const u8 = 0x81d0_196d as *const u8;
/// The stock dim's PWM value.
pub const PWM_DIM: u32 = 1;
/// GENERAL SETTINGS > BRIGHTNESS (settings + 0x21): 1 LOW, 2 MID, 3 HIGH.
pub const BRIGHTNESS: *const u8 = 0x81e8_c89d as *const u8;
/// `FUN_80da95b4(level)`: level 0 to 3 writes PWM 1, 5, 35 or 55, unless the level is the one it
/// remembers and its force flag is 0 (Thumb address).
pub const SET_BACKLIGHT_LEVEL: usize = 0x80da_95b5;
/// `FUN_80da95b4`'s force flag, after the level it remembers (0x819A347B): 1 writes the level
/// even if it is unchanged; the function clears it.
pub const BACKLIGHT_FORCE: *mut u8 = 0x819a_347c as *mut u8;
/// The FPGA driver's table (the literal `FUN_80da95b4` loads), and the offset of the entry that
/// writes the backlight PWM (FPGA register 0x12) with the value in r0.
pub const FPGA_DRIVER: usize = 0x8192_12b4;
pub const FPGA_BACKLIGHT_ENTRY: usize = 0x48;
/// 1 when FPGA register 2 bit 0 says there is no external power; the stock timer dims only then
/// (task 1's input state + 0xE).
pub const ON_CELLS_ONLY: *const u8 = 0x8196_a3ee as *const u8;
/// `FUN_80d7058e()`: restarts the BACKLIGHT and AUTO POWER SAVE timers and turns the backlight
/// back up, as a touch, button or wheel turn does (Thumb address).
pub const RESTART_INPUT_TIMERS: usize = 0x80d7_058f;
/// `FUN_80dc565c()`: turns phantom power off on inputs 3 to 6, writing 0 to the live phantom
/// bytes and to the open app's stored copy (Thumb address). Opening an app calls it after
/// marking the app's stored inputs with phantom power as pending, and then asks about them.
pub const PHANTOM_ALL_OFF: usize = 0x80dc_565d;
/// Settings + 0x254: phantom power for inputs 3 to 6, one byte each, 0 off. After start-up a byte
/// can be 1 with the input still off, until the phantom power question is answered: its
/// [`PHANTOM_PENDING`] flag is set until then.
pub const PHANTOM: *const [u8; 4] = 0x81e8_cad0 as *const [u8; 4];
/// Settings + 0x1DD, PHANTOM VOLTAGE: 0 is 48 V, 1 is 24 V.
pub const PHANTOM_VOLTAGE: *const u8 = 0x81e8_ca59 as *const u8;
/// Settings + 0x263, MIC TRIM for MIC L then MIC R: 0 to 6 for -3 to 3 dB. `FUN_80da5924` adds
/// it to the level of inputs 1 and 2 while they are the built-in mics.
pub const MIC_TRIM: *const [u8; 2] = 0x81e8_cadf as *const [u8; 2];
/// System state + 0x947: 1 while inputs 1 and 2 are the built-in mics, 0 or 2 with a plug in the
/// EXT MIC jack.
pub const INPUTS_1_2_KIND: *const u8 = 0x8196_9ddf as *const u8;
/// DSP state + 0x61C, MS DECODE: 0 off, or the pair of inputs decoded in the stereo mix (1 to 3).
pub const MS_DECODE: *const u8 = 0x0002_a2c8 as *const u8;
/// MANUAL's stored phantom power bytes for inputs 3 to 6 (settings + 0x33C + 0xCE).
pub const MANUAL_PHANTOM: *mut u8 = 0x81e8_cc86 as *mut u8;
/// The phantom power pending flags for inputs 3 to 6, one byte each. Any set after
/// `PHANTOM_ALL_OFF` brings up the phantom power question.
pub const PHANTOM_PENDING: *mut u32 = 0x81e8_6864 as *mut u32;
/// Settings + 0xFE0: 16 of the record's spare bytes, for the bat app's settings. The record is
/// 0x1000 bytes with a byte sum of the first 0xFFC in its last word. `FUN_80da2778` saves all of it
/// and `FUN_80da0774` loads all of it, and neither they nor the defaults touch anything between
/// + 0xB62 and the sum. The defaults leave zeros there, which the bat app does not accept.
pub const BAT_SETTINGS: *mut [u8; 16] = 0x81e8_d85c as *mut [u8; 16];
/// Settings + 0xFDE: 2 more of the spare bytes, for the UTC offset of the clock's local time
/// (`x8_patch::entry_times::saved_zone`).
pub const CLOCK_ZONE: *mut [u8; 2] = 0x81e8_d85a as *mut [u8; 2];
/// `FUN_80da2778(defaults)`: with 0, saves the settings record, the app byte
/// among them, to the next slot in flash (Thumb address). The next start
/// opens the app the saved byte names.
pub const SAVE_SETTINGS: usize = 0x80da_2779;
/// Task 1's system state: 1 app screens, 2 recording screen, 6 a pop-up
/// (which installs its own key handler).
pub const SYSTEM_STATE: *const u8 = 0x8196_a3e0 as *const u8;
pub const STATE_POPUP: u8 = 6;
/// The recorder: 0 stopped, 1 and 2 standby, 3 recording, 4 paused,
/// 5 closing the file, 6 paused by an event, 7 leaving standby, 8
/// self-timer.
pub const TRANSPORT: *const u8 = 0x8196_a3e5 as *const u8;
/// Settings + 0x1BB, GENERAL SETTINGS > SPEAKER: 0 off (the default), otherwise on.
pub const SPEAKER_SETTING: *const u8 = 0x81e8_ca37 as *const u8;
/// Non-zero while headphones are plugged in (`FUN_80daca38`).
pub const HEADPHONES_PLUGGED: *const u8 = 0x81d6_59c0 as *const u8;
/// `FUN_80da0024()`: switches the output between the headphones and the speaker (FPGA register 8
/// masks 0x08, 0x20 and 0x80, register 10 mask 0x10, and the speaker's limiter). The speaker plays
/// when SPEAKER is on, no headphones are in, and the getter below returns non-zero; in the tuner
/// and metronome, without the getter (Thumb).
pub const ROUTE_OUTPUT: usize = 0x80da_0025;
/// The thunk to ITCM 0x161b4, which returns the DSP state's playback byte (+ 0x62d): 1 while the
/// monitor plays a file (Thumb).
pub const PLAYBACK_MONITORED: usize = 0x80d9_fec9;
/// `FUN_80d9ff82()`: FPGA register 10 mask 0x01, the output stage, on when headphones or a line out
/// plug are in, or SPEAKER is on and the transport byte is 0. Sleeps 200 ms (Thumb).
pub const SET_OUTPUT_POWER: usize = 0x80d9_ff83;
/// Frames in the current take, as `FUN_80dae75c` works it out: the frozen
/// copy when the flag is set, otherwise offset + count - start.
pub const TAKE_FROZEN_FLAG: *const u8 = 0x8191_3f70 as *const u8;
pub const TAKE_FROZEN: *const u32 = 0x8191_448c as *const u32;
pub const TAKE_OFFSET: *const u32 = 0x8191_40c4 as *const u32;
pub const TAKE_COUNT: *const u32 = 0x8191_4178 as *const u32;
pub const TAKE_START: *const u32 = 0x8191_3f60 as *const u32;
/// The rate the converters run at now (Hz), and the record rate setting.
pub const CONVERTER_RATE: *const u32 = 0x8191_4120 as *const u32;
pub const RECORD_RATE: *const u32 = 0x81cb_e678 as *const u32;
/// The file mask, one bit for each file a take writes, built from the track on/off
/// words by `FUN_80db63d0`, and the byte holding its lowest slot.
pub const FILE_MASK: *mut u32 = 0x81cb_e698 as *mut u32;
pub const FIRST_FILE_SLOT: *mut u8 = 0x81cb_e6a8 as *mut u8;
/// The stock PRE REC ring (docs/HOMEBREW.md, "A longer PRE REC"). Its two descriptors for set A,
/// in the recorder's block R = 0x81913a98, for mono tracks and for stereo pairs: + 0 base, + 4
/// bytes in a slot, + 8 frames in a slot, + 0xC channels.
pub const PREREC_MONO: usize = 0x8191_3d40;
pub const PREREC_STEREO: usize = 0x8191_3d60;
/// `FUN_80db781c()`: arms the ring from those descriptors and the file mask (Thumb address). The
/// recorder's command table holds it at 0x8172E214, which tools/x8patch.py points at the patch.
pub const ARM_PREREC: usize = 0x80db_781d;
/// R + 0x62C: frames a track's file got from the ring. Added to at a take's start and at each
/// resume after a pause; cleared for the next file.
pub const PREROLL_FRAMES: usize = 0x8191_40c4;
/// R + 0x64D: bytes in a sample of set A's files (3 for 24-bit, 4 for float).
pub const BYTES_PER_SAMPLE: *const u8 = 0x8191_40e5 as *const u8;
/// What the arming function works out the room left from: a flag (R + 0x4D8) for using the kept
/// count (R + 0x9F4), else two counts of frames written (R + 0x6E0 less R + 0x4C8); the frames
/// the files may take in all, and the frames in a second.
pub const RECORDER_ROOM_KEPT: *const u8 = 0x8191_3f70 as *const u8;
pub const RECORDER_USED: usize = 0x8191_448c;
pub const RECORDER_WRITTEN: usize = 0x8191_4178;
pub const RECORDER_WRITTEN_BASE: usize = 0x8191_3f60;
pub const ROOM_FRAMES: usize = 0x81cb_e680;
pub const ROOM_RATE: usize = 0x81cb_e678;
/// Settings + 0x215: 3 with DUAL REC off. Settings + 0xAE6: the FIELD app's 8 s pre-record mode.
pub const DUAL_REC: *const u8 = 0x81e8_ca91 as *const u8;
pub const DUAL_REC_OFF: u8 = 3;
pub const EXPANDED_PRE_REC: *const u8 = 0x81e8_d362 as *const u8;
/// Non-zero while a take's files are open (block 0x81cb7a48 + 0x6c2a).
pub const FILES_OPEN: *const u8 = 0x81cb_e672 as *const u8;
/// Settings + 0x188: the file format. 6 and above are MP3.
pub const FILE_FORMAT: *const u8 = 0x81e8_ca04 as *const u8;
pub const FIRST_MP3_FORMAT: u8 = 6;
/// Settings + 0x215: 1 and 2 write a second file format beside the first.
pub const FILE_MODE: *const u8 = 0x81e8_ca91 as *const u8;
/// Recorder + 0x654: non-zero while overdub or mix down writes the master file.
pub const RENDER_KIND: *const u8 = 0x8191_40ec as *const u8;
/// `FUN_80db63d0()`: rebuilds the file mask (Thumb address).
pub const BUILD_FILE_MASK: usize = 0x80db_63d1;
/// `FUN_80db19b8(names)`: opens the files in the mask for a take (Thumb address).
pub const OPEN_TAKE_FILES: usize = 0x80db_19b9;
/// `FUN_80d70026(&block)`: takes a block from task 1's message ring, with interrupts off, and
/// returns 0 in r0 if it did. +4 is then set to 1 and the message is copied to +8 (Thumb address).
pub const NEW_MESSAGE: usize = 0x80d7_0027;
/// The RTOS's `snd_mbx(mailbox, block)` (ITCM, Thumb address). Task 1 reads mailbox 1.
pub const SND_MBX: usize = 0x0002_db05;
pub const TASK_1_MAILBOX: i32 = 1;
/// The bytes `FUN_80d6c058` copies to a block's +8.
pub const MESSAGE_BYTES: usize = 0x14;
pub const MESSAGE_CODE_OFFSET: usize = 8;
/// REC in the app screens' and the recording screen's handlers.
pub const REC: i32 = 0x07;
/// `FUN_80daca30()`: non-zero while the HOLD switch is on. Task 1 then answers most buttons
/// with the HOLD pop-up (Thumb address).
pub const HOLD_ON: usize = 0x80da_ca31;
/// Settings + 0x196: 1 when REC from stop in MANUAL opens the recording guide (transport 9).
pub const RECORDING_GUIDE: *const u8 = 0x81e8_ca12 as *const u8;
/// `FUN_80db1dc8()`: works out the remaining recording time (Thumb address).
pub const UPDATE_REMAINING_TIME: usize = 0x80db_1dc9;
/// Settings + 0x265: non-zero during overdub, which closes its files by another path.
pub const OVERDUB: *const u8 = 0x81e8_cae1 as *const u8;
/// The C library's file calls that the recorder uses (Thumb addresses). `FUN_80de77ce(file,
/// &size)` stores the file's size; `FUN_80de74cc(file, _, offset_low, offset_high, whence)`
/// seeks (whence 0 from the start) and returns a negative number on failure;
/// `FUN_80de74b6(buffer, count, file)` writes and returns the bytes written.
pub const FILE_SIZE: usize = 0x80de_77cf;
pub const FILE_SEEK: usize = 0x80de_74cd;
pub const FILE_WRITE: usize = 0x80de_74b7;
/// The buffer `FUN_80db216c` builds a WAV header in and writes it to the card from, at the end of
/// a take and when a take splits. It zeroes all of it before each header.
pub const HEADER_BUFFER: *mut u8 = 0x87b4_0190 as *mut u8;
pub const HEADER_BUFFER_BYTES: usize = 0x4_0000;
/// A take's open files, one entry for each file slot: the file handle (0 when the slot is not
/// written), then the path it was opened with, in UTF-16 ending in a 0 unit, up to 0x200 bytes
/// (block 0x81cb7a48 + 0x3264, filled by `FUN_80db19b8`).
pub const TAKE_FILES: usize = 0x81cb_acac;
pub const TAKE_FILE_STEP: usize = 0x204;
pub const TAKE_FILE_PATH_BYTES: usize = 0x200;
pub const FILE_SLOTS: usize = 24;
/// The stock firmware the patch is built on, as the X8's information screen shows it.
pub const FIRMWARE_VERSION: &str = "V2.03";
/// The RTOS's task creation table: for each task created at start-up, 7 words: id, attribute,
/// extended info, entry, priority, stack size, lowest stack address. The end of a take runs on task
/// 4 (17 KB of stack); the split's task was not found, and the recorder's tasks 5 and 6 have 6 KB.
pub const TASK_TABLE: *const [u32; 7] = 0x8131_dac4 as *const [u32; 7];
pub const TASK_TABLE_ENTRIES: usize = 18;
/// `FUN_80dc9308(command, parameter)`: gives the recorder's task 4 a command with a pointer
/// parameter and starts the task, which runs the command and ends. Commands 75 and 76 read and set
/// the clock chip (Thumb address).
pub const TASK_4_COMMAND: usize = 0x80dc_9309;
/// `FUN_80dc9356()`: non-zero while task 4 is running a command (Thumb address).
pub const TASK_4_BUSY: usize = 0x80dc_9357;
pub const COMMAND_READ_CLOCK: i32 = 75;
pub const COMMAND_SET_CLOCK: i32 = 76;
/// 1 once the start-up `FUN_80dfd67a` has found the clock chip's power-on flag set and reset the
/// chip, which then counts from its default date. 0 otherwise.
pub const CLOCK_CHIP_RESET: *const u32 = 0x81d6_5ef0 as *const u32;
/// `FUN_80dfd8a6(record)`: writes a clock record's date to the clock chip. Command 76 is its only
/// caller (Thumb address).
pub const SET_CLOCK_DATE: usize = 0x80df_d8a7;
/// `FUN_80e31074(out)`: the file system's clock read. Fills 9 words; the first 6 are seconds,
/// minutes, hours, the day, months since January and years since 1900. Takes the clock chip's
/// bus for the read (Thumb address).
pub const FILE_CLOCK: usize = 0x80e3_1075;
/// `FUN_80d6a9c4(to, bytes)`: zeroes bytes (Thumb address).
pub const ZERO_BYTES: usize = 0x80d6_a9c5;
/// In the file system's record of an open file: the time and date of its last modified stamp,
/// as an exFAT entry packs them (2 u16).
pub const FILE_MODIFIED_TIME: usize = 0x250;
/// Where command 75 leaves the clock record it read (see `clock_record`).
pub const CLOCK_RECORD: *const [u8; 10] = 0x81e9_adc8 as *const [u8; 10];
/// `FUN_80de7366(name, mode)` opens a file in the folder the recorder uses and returns its handle,
/// or 0; `FUN_80de744c(file)` closes one (Thumb addresses). The stock code opens files with the
/// modes "w+", "r+" and "r".
pub const FILE_OPEN: usize = 0x80de_7367;
pub const FILE_CLOSE: usize = 0x80de_744d;
/// The core file system's calls that BAT PLAYBACK's reader uses (Thumb addresses; see
/// docs/HOMEBREW.md, "Reading files from the card"). They take absolute paths in UTF-16 and use no
/// current folder or shared path buffer, unlike `FILE_OPEN`, which task 4 also uses.
/// `FUN_80dfee00(path, mode)` opens a file and returns its handle, or 0. `FUN_80de74c0(buffer,
/// count, file)` reads and returns the bytes read, 0 at the end or on an error.
pub const CORE_OPEN: usize = 0x80df_ee01;
pub const FILE_READ: usize = 0x80de_74c1;
/// `FUN_80e0d95c(path)` opens a folder and returns its handle, or 0; only 2 can be open in the
/// whole system. `FUN_80de7732(folder)` returns the next entry, or 0 at the end, and
/// `FUN_80de772e(folder)` closes the folder.
pub const FOLDER_OPEN: usize = 0x80e0_d95d;
pub const FOLDER_NEXT: usize = 0x80de_7733;
pub const FOLDER_CLOSE: usize = 0x80de_772f;
/// A folder entry E: E + 0 points to a 32-byte FAT directory entry, and the long name is at
/// E + 0x4e in UTF-16, ending in a 0 unit. On exFAT the entry is in one static buffer, so the
/// next call changes it.
pub const ENTRY_NAME: usize = 0x4e;
/// In the 32-byte directory entry: the attributes, then FAT's packed time and date, and the size.
pub const DIR_ATTRIBUTES: usize = 0x0b;
pub const DIR_TIME: usize = 0x0e;
pub const DIR_DATE: usize = 0x10;
pub const DIR_SIZE: usize = 0x1c;
pub const ATTR_HIDDEN: u8 = 0x02;
pub const ATTR_SYSTEM: u8 = 0x04;
pub const ATTR_VOLUME: u8 = 0x08;
pub const ATTR_FOLDER: u8 = 0x10;

// USB audio (docs/HOMEBREW.md, "192 kHz stereo over USB").
/// `FUN_80dfae66(controller, config list, handle out)`: the USB device stack's class init, called
/// once by the USB task's start-up `FUN_80dc7064` (Thumb address).
pub const USB_CLASS_INIT: usize = 0x80df_ae67;
/// The thunk to ITCM 0x152c8, interface 2's SET_INTERFACE handler `(class handle, 2, alternate
/// setting)`. Alternate setting 0 makes it do nothing.
pub const USB_SET_ALT_IF2: usize = 0x80dc_6e49;
/// The class callback field of the class config list's three audio entries, each holding
/// `USB_AUDIO_CALLBACK`. The device stack calls it for class requests and endpoint events.
pub const USB_CALLBACK_WORDS: [*mut usize; 3] =
    [0x8192_1290 as *mut usize, 0x8192_129c as *mut usize, 0x8192_12a8 as *mut usize];
/// `FUN_00014ef0(handle, event, param, ?)`, the audio class callback (ITCM, Thumb address).
pub const USB_AUDIO_CALLBACK: usize = 0x0001_4ef1;
/// Event codes of `USB_AUDIO_CALLBACK`: 1 when a packet to the host has been sent, and the two
/// that set the clock's rate. For a set, param + 4 points at the data, param + 8 is its length and
/// the byte at param + 0xc is 1 for the setup stage and 0 once the data has arrived.
pub const USB_EVENT_SENT: usize = 1;
pub const USB_EVENT_SET_RATE: [usize; 2] = [0x501, 0x10c];
/// The third sub-range of the clock's GET RANGE answer, 12 bytes in the DTCM data.
pub const USB_TOP_RANGE: *mut u8 = 0x2000_022e as *mut u8;
/// The word that holds the USB audio state's address, 0 until the USB task's start-up sets it.
pub const USB_STATE: *const usize = 0x2000_0240 as *const usize;
/// In the USB audio state: the host's rate (u32), interface 2's bytes per sample and channels, and
/// the audio routine's write offset in the ring, in bytes (u32).
pub const USB_RATE: usize = 0x34;
pub const USB_BYTES: usize = 0x46;
pub const USB_CHANNELS: usize = 0x47;
/// The configuration descriptor that `FUN_80df471c` builds, and the offsets in it of interface 2's
/// alternate settings 1 and 3's endpoint descriptors (7 bytes: wMaxPacketSize at + 4).
pub const USB_CONFIG: *mut u8 = 0x2000_f000 as *mut u8;
pub const USB_CONFIG_ALT1_ENDPOINT: usize = 164;
pub const USB_CONFIG_ALT3_ENDPOINT: usize = 256;
/// The device stack's endpoint records for interface 2's alternate settings 1 and 3 (6 bytes:
/// address, attributes, u16 packet size, interval), which bus reset updates and SET_INTERFACE
/// opens the endpoint with.
pub const USB_ALT1_RECORD: *mut u8 = 0x8196_bbf4 as *mut u8;
pub const USB_ALT3_RECORD: *mut u8 = 0x8196_bc04 as *mut u8;
/// `FUN_80df4a24(handle, speed)`, which sets the UAC2 endpoints' packet sizes at each bus reset
/// (speed 2 is high speed).
pub const USB_BUS_RESET: usize = 0x80df_4a25;
/// The literal (ITCM) holding the address of the 4 packet buffers to the host, 0x2000BE60, read
/// by the audio class callback and the SET_INTERFACE handler.
pub const USB_IN_BUFFERS_LITERAL: *mut u32 = 0x0001_5858 as *mut u32;
pub const USB_STOCK_IN_BUFFERS: u32 = 0x2000_be60;
/// In the 176.4/192 kHz audio routine (ITCM 0x12368), the call to the recorder step
/// `FUN_000177c8`, once a frame, with r0 = the DSP state 0x20010308 and the frame index (0 to 3)
/// at [sp + 4]. At that point the state holds what the 44.1 to 96 kHz routine sends to USB: the mix
/// at +0xA8 and +0xAC, and INPUT 1 to 6 at +0x50 to +0x64.
pub const RECORDER_STEP_CALL: *mut u16 = 0x0001_27ee as *mut u16;
pub const RECORDER_STEP_CALL_STOCK: [u16; 2] = [0xf004, 0xffeb];
pub const RECORDER_STEP: usize = 0x0001_77c9;
/// ITCM between the end of the stock code (0x31a92) and the patch's own ITCM code (0x31b00), which
/// nothing stock refers to: room for the capture stub.
pub const ITCM_GAP: usize = 0x0003_1a94;
pub const ITCM_GAP_END: usize = 0x0003_1b00;
/// DSP state + 0x62D: 1 while the transport plays, when the stock routine sends zeros to USB.
pub const TRANSPORT_PLAYING: *const u8 = 0x0002_a2d9 as *const u8;

pub const USB_WRITE_OFFSET: usize = 0x5c;
/// The ring of audio for the host, which the audio class callback copies packets from.
pub const USB_RING: *mut u8 = 0x2000_0254 as *mut u8;
/// `FUN_00014aa2(frames)`: counts the samples the audio routine has produced against the USB
/// microframe counter, for the rate feedback. The stock 44.1 to 96 kHz routine calls it every block,
/// and the audio class callback sends silence until its count is steady (ITCM, Thumb address).
pub const USB_COUNT_FRAMES: usize = 0x0001_4aa3;
/// USB task state 0x81918b48 + 0x2f4: the bus speed, 2 for high speed.
pub const USB_SPEED: *const u8 = 0x8191_8e3c as *const u8;
/// USB task state 0x81918b48 + 0x2f7 + interface: the alternate setting the host last chose,
/// stored by the device callback before it calls the interface's handler.
pub const USB_ALT_IF2: *const u8 = 0x8191_8e41 as *const u8;

// USB channel names and the input report (docs/HOMEBREW.md, "Channel names and an input report
// over USB").
/// `FUN_80dc6f00(handle, event, param)`, the USB device stack's device callback (Thumb address).
/// The class config list (0x81918E54, the list `USB_CLASS_INIT` is given) holds it at + 4, and the
/// stack calls it through that word on every device event. It returns 0 for done, 5 to stall, and 1
/// for every event it does not handle.
pub const USB_DEVICE_CALLBACK: usize = 0x80dc_6f01;
pub const USB_DEVICE_CALLBACK_OFFSET: usize = 4;
/// Device callback events. 13, GET_DESCRIPTOR for a string: param + 0 and + 4 are the reply's
/// pointer and length, which the callback writes; + 8 is the language (u16) and + 0xA the string
/// index. 19, a vendor request: param + 0 points at the setup packet, + 4 and + 8 are the reply's
/// pointer and length (wLength at the setup stage), and the byte at + 0xC is 1 at the setup stage.
pub const USB_EVENT_STRING: usize = 13;
pub const USB_EVENT_VENDOR: usize = 19;
/// Settings + 0x258, one byte for each of inputs 3 to 6: 0 when the input is set to LINE IN,
/// otherwise EXT MIC (`FUN_80df6ba0`).
pub const LINE_OR_MIC: *const [u8; 4] = 0x81e8_cad4 as *const [u8; 4];
/// DSP state + 0x623: 1 while inputs 5 and 6 carry EXT IN. `FUN_80dcfa78` sets it to 1 with its
/// case 7 routing and to 0 with case 6.
pub const EXT_IN_ON_5_6: *const u8 = 0x0002_a2cf as *const u8;

// Power (docs/HOMEBREW.md, "USB power and POWER SAVE MODE").
/// Settings + 0x1D8, BATTERY TYPE (0 alkaline, 1 Ni-MH, 2 lithium), and + 0x1D9, POWER SOURCE
/// SELECT (0 BATTERY, 1 AUTO).
pub const BATTERY_TYPE: *const u8 = 0x81e8_ca54 as *const u8;
pub const POWER_SOURCE: *mut u8 = 0x81e8_ca55 as *mut u8;
/// The battery task's newest reading (button poll state 0x81968664 + 0x38, stored on every pass
/// at 0x80DACAE4); its low byte is the cell level (ADC1 result; under 36 means no cells). The level
/// task 1 keeps from the battery task's messages (its state 0x8196a3e0 + 0xd) can be about 5
/// minutes old while task 1 sees external power: docs/HOMEBREW.md, "The cell level task 1 keeps
/// can be 5 minutes old".
pub const CELL_LEVEL_NOW: *const u16 = 0x8196_869c as *const u16;
/// The stock title bar battery's {empty, full} cell levels by BATTERY TYPE, halfwords in the
/// image, read by `FUN_80dab25c` (0x80DAB3D6 to 0x80DAB404).
pub const BATTERY_ICON_RANGES: *const [u16; 6] = 0x80da_b458 as *const [u16; 6];
/// Button poll state 0x81968664 + 0x54: set when the USB supply check has posted "below 1.5 A",
/// so it posts once; cleared when the supply recovers or external power goes.
pub const SUPPLY_LATCH: *mut u32 = 0x8196_86b8 as *mut u32;
/// The stock cell level thresholds by BATTERY TYPE, used when external power appears in BATTERY.
pub const SOURCE_THRESHOLDS: *const [u8; 3] = 0x8172_6d6c as *const [u8; 3];
/// `FUN_80dbe2bc(code, value)`: posts a message to the system task (Thumb address).
pub const POST_SYSTEM_MESSAGE: usize = 0x80db_e2bd;
/// The system message that sets POWER SOURCE SELECT, its menu item and the power path.
pub const MSG_POWER_SOURCE: usize = 0xf20;
/// Input event kinds: 3 the cell level, 8 the USB supply check (value 0: below 1.5 A).
pub const KIND_CELL_LEVEL: u16 = 3;
pub const KIND_USB_SUPPLY: u16 = 8;
/// `FUN_80d941d0(message, kind)`: sends a remote message back to the phone and the X8's own
/// screens with `kind` in place of its own, which refuses it (Thumb address).
pub const REMOTE_REFUSE: usize = 0x80d9_41d1;
/// `FUN_80d90d58(buffer, length, source)`: reads the remote packets in a buffer; source 1 is
/// Bluetooth (Thumb address).
pub const REMOTE_READ: usize = 0x80d9_0d59;
/// The packet reader's upload state (a byte): 1 or 3 while a frame is the raw bytes of an upload
/// and not packets (`FUN_80d90d58`, 0x8196d6ec + 0x8af).
pub const REMOTE_UPLOAD_STATE: usize = 0x8196_d6ec + 0x8af;
/// `FUN_80dcf490`: tells task 1 that a phone has connected over Bluetooth (Thumb address).
pub const BLUETOOTH_CONNECTED: usize = 0x80dc_f491;
/// `FUN_80de1cd4(packet, length, retry)`: sends a packet to the phone over Bluetooth, if one is
/// connected (Thumb address).
pub const BLUETOOTH_SEND: usize = 0x80de_1cd5;
/// `FUN_000173c8(channel, gain)` in ITCM: sets a channel's gain-path merge for a new input gain,
/// including the two switching levels, and the envelope release of all six channels (Thumb
/// address; reached through the literal at 0x80dcf844, which the patch points at its hook).
pub const SET_MERGE_GAIN: usize = 0x0001_73c9;
/// The dual-gain merge state of channel 0 (INPUT 1), then one block per channel (see
/// docs/HOMEBREW.md, "Switching between the gain paths"). Word offsets: the release r at + 0x1c
/// and 1 - r at + 0x20, the level that fades to the low-gain path at + 0x30, and the level that
/// fades back at + 0x34, each an f32 on the low-gain path's own scale.
pub const MERGE: usize = 0x0002_9cac;
pub const MERGE_STEP: usize = 0x48;
pub const MERGE_RELEASE: usize = 0x1c;
pub const MERGE_TO_LOW: usize = 0x30;
pub const MERGE_TO_HIGH: usize = 0x34;
/// The make-up gain the low-gain path is brought up by, the target the current value moves
/// towards: 10^(D/20), D being the gap between the paths in dB. The level at + 0x30 times this is
/// where the input moves to its low-gain path, on the file's scale.
pub const MERGE_MAKEUP: usize = 0x08;
/// The crossfade position k: 0 on the high-gain path, rising to 1 as the input fades to the
/// low-gain path (10 ms at 192 kHz), back to 0 as it fades back.
pub const MERGE_FADE: usize = 0x38;
/// DSP state + 0x623: 1 when INPUT 5 and 6 carry EXT IN, which turns their merge off.
pub const MERGE_OFF_5_6: *const u8 = 0x0002_a2cf as *const u8;
/// The sample rate in Hz (DSP state + 0x614).
pub const DSP_RATE: *const u32 = 0x0002_a2c0 as *const u32;
/// DSP state + 0x630: 0 while the levels of inputs 3 to 6 follow their gain setting (MANUAL among
/// others), 1 when the stock code uses a fixed gap between the paths (`FUN_00017330`).
pub const MERGE_FIXED_GAP: *const u8 = 0x0002_a2dc as *const u8;
