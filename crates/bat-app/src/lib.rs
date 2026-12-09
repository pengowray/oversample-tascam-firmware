//! The bat app for the TASCAM Portacapture X8: listening modes, call
//! detection, and its screen.
//!
//! [`BatApp`] takes two of the recorder's inputs in blocks, makes the audio for
//! the headphones in the chosen listening mode (each input to its own ear in HET,
//! COMB and 1:1, and mono in the others), finds bat calls, and draws a
//! 320 × 480 screen (the X8's panel, used in portrait like the stock apps)
//! into an RGB565 framebuffer. It knows nothing about the hardware: the X8
//! firmware, or the web emulator in `crates/bat-app-web`, feeds it audio and
//! button, wheel and touch events, and copies the framebuffer to a display.
//!
//! `no_std` and no allocation. The time expander's storage is passed in.

#![no_std]

#[cfg(test)]
extern crate std;

mod chime_test;
mod cpu_test;
pub mod fb;
mod layout;
mod level;
mod link_settings;
pub mod palette;
mod phone_time;
pub mod player;
mod qr;
mod remote;
mod saved;
mod screen;
mod stages;

pub use bat_dsp::classify::CallKind;
use bat_dsp::classify::{CallClassifier, DEFAULT_TRAIN_MIN_DB};
use bat_dsp::detector::{CallDetector, CallEvent, DEFAULT_AUDIBLE_BAND_HZ, DEFAULT_BAND_LO_HZ};
use bat_dsp::freq_div::FrequencyDivider;
use bat_dsp::heterodyne::{DEFAULT_CUTOFF_HZ, Heterodyne};
use bat_dsp::pitch_shift::{PitchChannel, PitchShifter};
use bat_dsp::sideband_comb::SidebandComb;
use bat_dsp::spectrum::{Column, SpectrumAnalyzer};
use bat_dsp::time_expansion::{ExpanderState, TimeExpander};

pub use cpu_test::{CpuTest, HostFigures, Row as CpuTestRow, RowResult as CpuTestResult};
pub use fb::Rgb565Buffer;
use layout::{SNAP_H, SNAP_W, WF_H, WF_W};
pub use level::AutoVolume;
pub use phone_time::{ClockState, PhoneTime};
pub use player::{FileEntry, Player};
pub use remote::{
    ListeningMode, REMOTE_ACCURATE, RecorderCommand, RemoteCommand, RemoteMessage, RemoteResult, TimeMessage,
    remote_check,
};
pub use saved::{SAVED_BYTES, saved_cells_on_weak_usb, saved_phone_code, saved_phone_volume, with_phone_volume};
pub use stages::Stage;

/// Screen size in pixels.
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 480;

/// Frequency range of the waterfall and the call snapshot.
/// From 0 Hz, so audible sound shows too and the input can be seen working.
pub const VIEW_LO_HZ: f32 = 0.0;
pub const VIEW_HI_HZ: f32 = 96_000.0;
/// Rows in a waterfall column ([`BatApp::waterfall_column`]).
pub const WATERFALL_ROWS: usize = WF_H;

/// Time covered by one waterfall pixel column.
const WF_COLUMN_MS: f32 = 10.0;
/// Waterfall contrast defaults; see [`BatApp::set_display`]. Chosen on X8
/// recordings of bats at 45-50 kHz: 3 dB above the background turns the
/// background speckle black and keeps faint calls, and 45 dB of range keeps
/// strong calls from saturating. One floor for all rows (not per row) keeps a
/// steady tone, such as RF hum, visible as a line.
pub const DEFAULT_DISPLAY_OFFSET_DB: f32 = 3.0;
pub const DEFAULT_DISPLAY_RANGE_DB: f32 = 45.0;
/// Lowest display floor. Without it, digital silence (-200 dB) pulls the
/// floor down until the silence itself shows as faint colour.
const MIN_FLOOR_DB: f32 = -140.0;
/// Spectrum for the waterfall and the call detector: 512-point FFT (375 Hz
/// bins at 192 kHz) every 192 samples (1 ms).
///
/// The analysis is most of the cost of processing, and nearly all of it is per
/// column. Hop 192 costs two thirds of hop 128 and finds as many bat calls (on
/// 238 recordings, 5486 against 5399). Moving the hop 128 columns by half a hop
/// changes which calls are found by as much as moving to hop 192 does. Above 192
/// short calls are lost: 5246 at hop 208, 4902 at hop 224, 4495 at hop 256. At
/// hop 192 two loud columns span the detector's 1 ms minimum call length; at
/// hops 128 to 191 it takes three. See the `hop_compare` example.
pub const FFT_HOP: usize = 192;
const FFT_N: usize = 512;
/// Detector columns kept for call snapshots: 160 × 1 ms = 160 ms. The longest call the
/// detector reports is 100 ms, and a snapshot needs 106 ms with its margins and the 2 ms
/// before a call is reported (a test checks this). It was 192 until B284, when the X8 patch
/// needed the room: a column is 265 bytes of the patch region.
const HISTORY: usize = 160;
/// Bins per spectrum column.
const BINS: usize = FFT_N / 2 + 1;
/// A snapshot shows the call's own frequency range plus this much either
/// side, and at least `SNAP_MIN_SPAN_HZ` in all.
const SNAP_FREQ_MARGIN_HZ: f32 = 5_000.0;
const SNAP_MIN_SPAN_HZ: f32 = 20_000.0;
/// Audio is processed in pieces of this many samples.
const CHUNK: usize = 256;
/// Waterfall value of a display column that was not analysed. The colour map
/// shows it as grey, not as a level; real levels stop one below it.
const WF_NO_DATA: u8 = 255;
/// After lost input, how many samples the step in the input at the join is faded
/// over (0.33 ms at 192 kHz).
const JOIN_FADE_SAMPLES: u32 = 64;
/// How long the headphones take to fade out when a take starts with Mute while recording on, and
/// to fade back in when it ends: 20 ms at 192 kHz.
const MUTE_FADE_SAMPLES: f32 = 3_840.0;
/// Margin shown either side of a call in its snapshot.
const SNAP_MARGIN_MS: f32 = 2.0;

/// HET's tuning plays on a speaker from here up: twice the low-pass cutoff of HET (see
/// [`BatApp::speaker_muted`]).
pub const SPEAKER_MIN_TUNING_HZ: f32 = 2.0 * DEFAULT_CUTOFF_HZ;
const HET_MAX_HZ: f32 = 95_000.0;
const HET_STEP_HZ: f32 = 500.0;
/// COMB's bands repeat every 24 samples: 8 kHz wide at 192 kHz.
const COMB_PERIOD: usize = 24;
const FD_DIVISIONS: [u32; 5] = [4, 8, 10, 16, 20];
const TE_FACTORS: [f32; 6] = [5.0, 8.0, 10.0, 16.0, 20.0, 32.0];
const PITCH_FACTORS: [f32; 6] = [4.0, 8.0, 10.0, 16.0, 20.0, 32.0];
/// Choices for the lowest bat call frequency, in kHz; 16 kHz is the default.
const MIN_BAT_KHZ: [f32; 5] = [14.0, 16.0, 18.0, 20.0, 25.0];
const MIN_BAT_DEFAULT: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Heterodyne: a call at f is heard at |f - tuned frequency|.
    Het,
    /// Three heterodynes spread across the band, mixed.
    Comb,
    /// Frequency division: zero crossings divided down.
    Fd,
    /// Time expansion: a detected call is captured and played back slower.
    Te,
    /// Pitch shift: frequencies divided, at real-time speed.
    Pitch,
    /// The input as it is, unshifted (only audible sound is heard).
    Thru,
}

impl Mode {
    /// The phone remote's number for this mode: the same as [`ListeningMode::code`].
    pub const fn code(self) -> u8 {
        self as u8 + 1
    }
}

impl From<ListeningMode> for Mode {
    fn from(mode: ListeningMode) -> Self {
        match mode {
            ListeningMode::Het => Mode::Het,
            ListeningMode::Comb => Mode::Comb,
            ListeningMode::Fd => Mode::Fd,
            ListeningMode::Te => Mode::Te,
            ListeningMode::Pitch => Mode::Pitch,
            ListeningMode::Thru => Mode::Thru,
        }
    }
}

impl Mode {
    pub const ALL: [Mode; 6] = [Mode::Het, Mode::Comb, Mode::Fd, Mode::Te, Mode::Pitch, Mode::Thru];
    /// Every mode but PITCH, for a host too slow for it (the X8 until B275).
    pub const WITHOUT_PITCH: [Mode; 5] = [Mode::Het, Mode::Comb, Mode::Fd, Mode::Te, Mode::Thru];

    /// Button label. HET, FD and TE are the usual names on bat detectors.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Het => "HET",
            Mode::Comb => "COMB",
            Mode::Fd => "FD",
            Mode::Te => "TE",
            Mode::Pitch => "PITCH",
            Mode::Thru => "1:1",
        }
    }
}

/// The X8's hardware buttons that the app uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    /// Returns to the X8's launcher. Handled outside the app.
    Home,
    /// Playback. Handled outside the app (the emulator plays its file).
    Play,
    /// Start or stop recording.
    Rec,
    /// Add a mark; in TE mode also captures a window now.
    Mark,
}

/// What the title bar's battery shows, as the X8's own title bars show it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Battery {
    /// Running on cells: the fill in eighths, 0 to 8. At 0 the cells are empty, and the icon
    /// blinks.
    Cells(u8),
    /// Running from USB power: the USB symbol in place of the battery.
    External,
}

/// What the recorder is doing, as the status bar shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Recorder {
    Stopped,
    /// Record standby: armed, waiting for a second REC press.
    Standby,
    Recording,
    Paused,
}

/// Which screen is showing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Main,
    Settings,
    /// Shows what the chime decoders read, while they listen: see [`chime_test`].
    ChimeTest,
    /// The CPU test's results: see [`cpu_test`]. The test itself runs on the main screen.
    CpuTest,
    /// BAT PLAYBACK's list of recordings on the card: see [`player`].
    Files,
    /// BAT PLAYBACK's choice of the folder listed, from the folders at the top of the card.
    Folders,
    /// BAT PLAYBACK's information about one file: its format, and the XRI and GUANO texts in it.
    FileInfo,
}

/// How long a finger stays down without moving on a row of BAT PLAYBACK's list to open that
/// file's information. The host times it and calls [`BatApp::hold`].
pub const LONG_PRESS_MS: u32 = 600;

/// A finger on the screen that may move: see `BatApp::release`.
#[derive(Clone, Copy, Debug)]
struct Gesture {
    down: Option<(i32, i32)>,
    at: (i32, i32),
    moved: bool,
    top: usize,
}

impl Gesture {
    const NONE: Self = Self { down: None, at: (0, 0), moved: false, top: 0 };
}

/// The pages of the settings screen, in the order of their tabs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsPage {
    /// What is heard, in the headphones and on the speaker: Listen to, Auto volume, Mute while
    /// recording, Speaker. First, because these are changed most.
    Sound,
    /// What counts as a bat call, and the sounds to mark.
    Detect,
    /// What a take's files get.
    Record,
    /// The phone remote, the phone page's QR code and the chime test: everything the phone page
    /// does with the X8, on one page.
    Phone,
    /// The debug figures and the CPU test.
    Tests,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 5] =
        [SettingsPage::Sound, SettingsPage::Detect, SettingsPage::Record, SettingsPage::Phone, SettingsPage::Tests];

    pub fn label(self) -> &'static str {
        match self {
            SettingsPage::Sound => "Sound",
            SettingsPage::Detect => "Detect",
            SettingsPage::Record => "Record",
            SettingsPage::Phone => "Phone",
            SettingsPage::Tests => "Tests",
        }
    }
}

/// Why a host would not make its pre-record buffer longer: see [`BatApp::set_prerec_limit`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreRecLimit {
    /// The host's DUAL REC is on.
    DualRec,
    /// The record sample rate is under 176.4 kHz.
    SampleRate,
    Other,
}

/// Settings that the wheel can change, page by page, top to bottom.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Setting {
    /// Sounds peaking below this are not counted as bat calls.
    LowestBatCall,
    /// The sound heard in the headphones and analysed: see [`MonitorSource`].
    ListenTo,
    /// Whether the headphone level follows the sound automatically, and whether the
    /// headphones are silent between calls: see [`AutoVolume`].
    AutoLevel,
    /// Whether the host shows its figures for testing.
    DebugInfo,
    /// Whether the host redraws the screen only after a touch, button or wheel turn: see
    /// [`BatApp::draw_on_input`].
    DrawOnInput,
    /// Whether the host turns the backlight fully off once its own timer has dimmed it: see
    /// [`BatApp::backlight_off`].
    BacklightOff,
    /// Whether a take also writes the stock recorder's MIX file: see
    /// [`BatApp::set_mix_file_available`].
    MixFile,
    /// Whether a phone remote chime also sets the host's clock: see [`PhoneTime`].
    ClockFromRemote,
    /// Whether the phone remote acts only on commands made with the code on the Phone page:
    /// see [`BatApp::phone_code_required`].
    PhoneCode,
    /// Whether REC pauses a take: see [`BatApp::set_pause_option_available`].
    PauseWithRec,
    /// Whether the headphones are silent while a take is being recorded: see
    /// [`BatApp::mute_while_recording`].
    MuteWhileRecording,
    /// Whether the bat screens may play through the host's speaker: see [`BatApp::speaker_switch`].
    Speaker,
    /// Whether both ears hear the same sound, for listening with one earbud: see
    /// [`BatApp::mono`].
    Mono,
    /// A button shown while a phone has turned the host's output down. Pressing it undoes that:
    /// see [`BatApp::set_output_down_db`].
    PhoneVolume,
    /// Whether the host runs from its cells when a USB supply is weak, instead of asking about
    /// the supply: see [`BatApp::set_power_option_available`].
    CellsOnWeakUsb,
    /// Whether the host's inputs return from their low-gain path to the high-gain one sooner after
    /// a loud sound: see [`BatApp::set_gain_switch_available`].
    FasterReturn,
    /// Whether the host's inputs stay on their high-gain path up to -1 dBFS, not -3: see
    /// [`BatApp::set_gain_switch_available`].
    LaterLowGain,
    /// Whether the host's pre-record buffer is made longer for the app's takes: see
    /// [`BatApp::set_prerec_option_available`].
    LongPreRec,
    /// Whether detections of this kind are marked: a tick under the
    /// waterfall, the last-call panel, and time expansion. On or off.
    Mark(CallKind),
}

impl Setting {
    pub const ALL: [Setting; 22] = [
        Setting::LowestBatCall,
        Setting::ListenTo,
        Setting::Mono,
        Setting::AutoLevel,
        Setting::DebugInfo,
        Setting::DrawOnInput,
        Setting::BacklightOff,
        Setting::MixFile,
        Setting::PauseWithRec,
        Setting::LongPreRec,
        Setting::MuteWhileRecording,
        Setting::Speaker,
        Setting::PhoneVolume,
        Setting::CellsOnWeakUsb,
        Setting::FasterReturn,
        Setting::LaterLowGain,
        Setting::PhoneCode,
        Setting::ClockFromRemote,
        Setting::Mark(CallKind::Bat),
        Setting::Mark(CallKind::Tone),
        Setting::Mark(CallKind::Audible),
        Setting::Mark(CallKind::Broadband),
    ];
    /// The sounds to mark, top to bottom.
    pub const MARKS: [CallKind; 4] = [CallKind::Bat, CallKind::Tone, CallKind::Audible, CallKind::Broadband];

    pub fn page(self) -> SettingsPage {
        match self {
            Setting::MixFile
            | Setting::PauseWithRec
            | Setting::CellsOnWeakUsb
            | Setting::FasterReturn
            | Setting::LaterLowGain
            | Setting::LongPreRec => SettingsPage::Record,
            Setting::ListenTo
            | Setting::AutoLevel
            | Setting::MuteWhileRecording
            | Setting::Speaker
            | Setting::Mono
            | Setting::PhoneVolume => {
                SettingsPage::Sound
            }
            Setting::ClockFromRemote | Setting::PhoneCode => SettingsPage::Phone,
            Setting::DebugInfo | Setting::DrawOnInput | Setting::BacklightOff => SettingsPage::Tests,
            Setting::LowestBatCall | Setting::Mark(_) => SettingsPage::Detect,
        }
    }
}

/// How long the main screen says that REC did not pause a take, in seconds.
const PAUSE_REFUSED_S: u64 = 3;

/// Kinds of detection marked when the app starts: bat calls only.
const MARKED_DEFAULT: u8 = kind_bit(CallKind::Bat);

const fn kind_bit(kind: CallKind) -> u8 {
    1 << kind as u8
}

/// Which of the two blocks passed to `process` feeds the headphones and the
/// detector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MonitorSource {
    First,
    Second,
    /// In HET, COMB and 1:1 with two inputs on, the first block in the left ear and the
    /// second in the right. Everything else hears the average of the two: the waterfall,
    /// the detector, the time expansion recording, and FD, TE and PITCH.
    Both,
}

/// Why the host's mix is silent, for the notice over the waterfall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MixSilence {
    /// The recorder is stopped with REC PAUSE on.
    RecPause,
    /// The recorder is stopped with REC PAUSE off and the mix has stayed muted.
    Stopped,
    /// One of the host's settings pages is open underneath.
    PageOpen,
}

/// What the host passes to `process`: two inputs, or the left and right of its
/// own stereo mix.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feed {
    Inputs,
    Mix,
}

/// What an input is called: `short` beside its meter, `long` on the settings
/// screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InputName {
    pub short: &'static str,
    pub long: &'static str,
}

/// What the app hears: live input, or a recording the X8 is playing. It sets
/// the screen's title and the advice in the wrong-rate notice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputKind {
    Live,
    Playback,
}

/// Time expansion state, for the screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TeStatus {
    Waiting,
    Capturing,
    Playing { progress: f32 },
}

/// A short list of recent items (call times and kinds, marks), oldest
/// overwritten.
#[derive(Clone, Copy)]
struct Recent<T: Copy> {
    items: [T; 16],
    len: usize,
    next: usize,
}

impl<T: Copy> Recent<T> {
    const fn new(empty: T) -> Self {
        Self { items: [empty; 16], len: 0, next: 0 }
    }

    fn push(&mut self, item: T) {
        self.items[self.next] = item;
        self.next = (self.next + 1) % self.items.len();
        self.len = (self.len + 1).min(self.items.len());
    }

    fn iter(&self) -> impl Iterator<Item = T> + '_ {
        self.items[..self.len].iter().copied()
    }
}

/// The level at which an input with two gain paths moves to its low-gain path, when the host
/// gives none: the X8's stock level. The meters are red from here.
pub const STOCK_LOW_GAIN_FROM_DB: f32 = -3.0;

/// How long a meter keeps showing that its input was on its low-gain path, after the last time
/// the host saw it there. The X8 redraws the screen at least twice a second (a redraw waits at
/// most 0.5 s while input backs up), so even the shortest stay (about 0.1 s) is on a frame, and
/// a stock stay (0.4 to 1.3 s after one loud sound) still shows longer than one with the faster
/// return. The peak hold's 1.5 s would hide that difference.
pub const LOW_GAIN_SHOWN_S: f32 = 0.5;

/// Input level meter for one channel, in dBFS.
#[derive(Clone, Copy)]
struct Meter {
    level_db: f32,
    hold_db: f32,
    hold_left: u32,
    /// Seconds left to show that the input is on its low-gain path.
    low_gain_left_s: f32,
    /// Where the input moves to its low-gain path, in dBFS: the meter is red from here.
    low_gain_from_db: f32,
}

impl Meter {
    const FLOOR_DB: f32 = -90.0;

    const fn new() -> Self {
        Self {
            level_db: Self::FLOOR_DB,
            hold_db: Self::FLOOR_DB,
            hold_left: 0,
            low_gain_left_s: 0.0,
            low_gain_from_db: STOCK_LOW_GAIN_FROM_DB,
        }
    }

    /// Whether to show that the input is on its low-gain path.
    fn low_gain_shown(&self) -> bool {
        self.low_gain_left_s > 0.0
    }

    /// Add a chunk's peak, and whether the input was on its low-gain path during it. The bar
    /// falls 20 dB per second; the hold mark stays 1.5 s; the low-gain mark stays
    /// [`LOW_GAIN_SHOWN_S`].
    fn update(&mut self, peak: f32, chunk_s: f32, low_gain: bool) {
        self.low_gain_left_s = if low_gain { LOW_GAIN_SHOWN_S } else { (self.low_gain_left_s - chunk_s).max(0.0) };
        let db = if peak > 0.0 { 20.0 * libm::log10f(peak) } else { Self::FLOOR_DB };
        self.level_db = db.max(self.level_db - 20.0 * chunk_s).max(Self::FLOOR_DB);
        if db >= self.hold_db {
            self.hold_db = db;
            self.hold_left = (1.5 / chunk_s) as u32;
        } else if self.hold_left > 0 {
            self.hold_left -= 1;
        } else {
            self.hold_db = self.level_db;
        }
    }
}

/// The snapshot of the last call, scaled to the snapshot's size, column-major. The app
/// writes it once per marked call and the screen reads it once per frame, so on the X8 it
/// can sit in uncached memory.
pub type Snapshot = [u8; SNAP_W * SNAP_H];

/// The centre sample time of each column in the detector history, for snapshots. Written once
/// per spectrum column and read once per marked call, so on the X8 it sits in uncached memory,
/// out of the patch region.
pub type HistoryCentres = [u64; HISTORY];

/// Everything the app keeps outside its own state: [`CachedBuffers`], the [`Snapshot`], the
/// [`CpuTest`] and the [`HistoryCentres`], together, for [`BatApp::new`]. A host that places them apart passes them
/// separately to [`BatApp::init_in_place`].
pub struct Buffers {
    cached: CachedBuffers,
    snapshot: Snapshot,
    cpu_test: CpuTest,
    history_centre: HistoryCentres,
}

impl Buffers {
    /// All zero, with the chime test's decoders not built yet, for a `static`.
    pub const fn new() -> Self {
        Self {
            cached: CachedBuffers::new(),
            snapshot: [0; SNAP_W * SNAP_H],
            cpu_test: CpuTest::new(),
            history_centre: [0; HISTORY],
        }
    }
}

impl Default for Buffers {
    fn default() -> Self {
        Self::new()
    }
}

/// The app's large buffers, apart from the snapshot. Its processing touches them only once
/// per spectrum column or display column, except for the chime test's decoders, which it
/// touches for every sample while that screen is open. They are kept outside [`BatApp`] so
/// that on the X8 the app's own state (about 44 KB, touched for every sample) can sit in
/// fast on-chip memory while these stay in cached SDRAM.
pub struct CachedBuffers {
    /// Waterfall levels (0 to 254, or `WF_NO_DATA`), one column of `WF_H` per
    /// `WF_COLUMN_MS`, column-major, as a ring: `BatApp::wf_next` is the oldest
    /// column.
    wf: [u8; WF_W * WF_H],
    /// The last `HISTORY` detector columns, every bin as a level, for
    /// snapshots. Their centre sample times are in [`HistoryCentres`].
    history: [u8; HISTORY * BINS],
    /// The chime test's decoders, one per block of input, built when the screen opens.
    chime: [core::mem::MaybeUninit<chime::Decoder>; 2],
    /// PITCH's right ear, used only in stereo: its own frames and overlap-add. The left ear's
    /// shifter, which also finds the peaks for both, is in the app's own state, which on the
    /// X8 is in DTCM and has no room for this too.
    pitch_right: PitchChannel,
}

impl CachedBuffers {
    /// All zero, with the chime test's decoders not built yet, for a `static`.
    pub const fn new() -> Self {
        Self {
            wf: [0; WF_W * WF_H],
            history: [0; HISTORY * BINS],
            chime: [const { core::mem::MaybeUninit::uninit() }; 2],
            pitch_right: PitchChannel::new(),
        }
    }
}

impl Default for CachedBuffers {
    fn default() -> Self {
        Self::new()
    }
}

pub struct BatApp<'a> {
    sample_rate: f32,
    mode: Mode,
    source: MonitorSource,
    screen: Screen,
    settings_page: SettingsPage,
    /// Selected row on the settings screen; the wheel changes it.
    setting: usize,
    min_bat_index: usize,
    /// Samples processed since start.
    samples: u64,

    het: Heterodyne,
    /// COMB, which hears everything from Lowest bat call up and is not tuned.
    comb: SidebandComb<COMB_PERIOD>,
    fd: FrequencyDivider,
    fd_index: usize,
    te: TimeExpander<'a>,
    te_index: usize,
    /// While a file plays slowed: samples of the slowed input to pass over before the next one
    /// analysed.
    slowed_phase: usize,
    /// Sample time of the last time-expansion trigger, for the screen.
    te_trigger: Option<u64>,
    pitch: PitchShifter,
    pitch_index: usize,

    analyzer: SpectrumAnalyzer<FFT_N>,
    detector: CallDetector<FFT_N>,
    classifier: CallClassifier,
    /// Kinds of detection that are marked, one bit each (`kind_bit`).
    marked: u8,
    /// A marked detection came in the chunk being processed.
    detected: bool,
    /// Start times and kinds of marked detections.
    calls: Recent<(u64, CallKind)>,
    marks: Recent<u64>,
    last_call: Option<(CallEvent, CallKind)>,
    /// Where the last call's length is measured from: its start, or for a
    /// steady tone, the start of the tone.
    last_call_since: u64,

    /// The waterfall and history (see [`CachedBuffers`]).
    bufs: &'a mut CachedBuffers,
    /// The CPU test's rows and results, for both passes. Touched once per redraw while it runs,
    /// so on the X8 it sits in uncached memory, out of the patch region.
    cpu_test: &'a mut CpuTest,
    history_centre: &'a mut HistoryCentres,
    snapshot: &'a mut Snapshot,
    /// The oldest column of the waterfall ring.
    wf_next: usize,
    /// Index of the display column being filled (sample time / column length).
    wf_column: u64,
    /// The loudest level of each bin over the display column being filled.
    bin_max: [f32; BINS],
    /// The waterfall row each bin falls in.
    bin_row: [u8; BINS],
    /// The level each bin shows as black in the snapshot history: the floor of
    /// its waterfall row. The floors change once per display column.
    bin_floor: [f32; BINS],
    /// Background level of each waterfall row, in dB, followed while no call
    /// is in progress.
    row_floor: [f32; WF_H],
    row_floor_set: bool,
    display_offset_db: f32,
    display_range_db: f32,
    /// Set each row's floor from that row's own background, instead of one
    /// floor for the whole waterfall.
    display_per_row: bool,

    history_next: usize,
    /// The frequency range the snapshot shows.
    snapshot_hz: (f32, f32),

    /// The chunks now being passed are not analysed; see
    /// [`set_skip_analysis`](Self::set_skip_analysis).
    skip_analysis: bool,
    chime: chime_test::ChimeTest,
    remote: remote::Remote,
    player: player::Player<'a>,
    /// A finger on the screen that may move: where it touched down, where it is now, whether it
    /// has moved far enough to be a drag, and the list's first row when it touched down.
    gesture: Gesture,
    /// The screen the file information view returns to: the list, or the main screen.
    info_from: Screen,
    skipped_chunks: u32,
    /// The next chunk does not follow on from the last one.
    input_gap: bool,
    /// Frames lost before the next chunk that the analyzer has not counted yet.
    lost_frames: u32,
    /// The offset added to the input of the listening modes after lost input, and
    /// how many samples of its fade are left.
    join_step: f32,
    join_left: u32,
    /// The last sample passed to the listening modes.
    last_mono: f32,
    /// The same offset for each ear's own input, for the stereo chains, and the last
    /// sample passed to the chain each ear hears. With one chain that is the mono
    /// sample in both, so a change to stereo at a join starts from what was heard.
    /// `mono` is faded apart from these because the time expansion recording uses it.
    join_step_ears: [f32; 2],
    last_ears: [f32; 2],
    /// An extra offset on the mono sound passed to HET or COMB, for a join in the same
    /// chunk as a change from stereo to one chain. That chain's filter last received the
    /// left ear's sample. `join_step` starts from `last_mono`, the average, which is what
    /// the time expansion recording last received.
    join_step_filter: f32,
    /// Whether the last chunk gave each ear its own chain.
    stereo: bool,
    /// The offset added to each ear's output after a change between one chain and two,
    /// and how many samples of its fade are left, so neither ear steps to its new
    /// sound. `last_out` is the last output sample of each ear.
    switch_step: [f32; 2],
    switch_left: u32,
    last_out: [f32; 2],

    meters: [Meter; 2],
    /// For each meter, whether the host saw its input on the low-gain path since the last chunk.
    low_gain_seen: [bool; 2],
    recording: bool,
    recorded_samples: u64,
    /// The recorder's state and take length in seconds, when a recorder
    /// outside the app (the X8's own) is running and REC belongs to it.
    external_recorder: Option<(Recorder, u64)>,
    /// The input's sample rate in Hz, when it is not one the app works at.
    rate_warning: Option<u32>,
    input_kind: InputKind,
    /// The names of the inputs passed to `process`. The second is `None` when
    /// both blocks carry the same input, and both are `None` when no input is
    /// on and the blocks are silent. On the host's mix these name the inputs turned
    /// on, and the blocks carry the mix's two sides: see [`set_inputs`](Self::set_inputs).
    inputs: [Option<InputName>; 2],
    /// Whether the host offers its stereo mix, and whether Listen to has it
    /// chosen.
    mix_available: bool,
    feed: Feed,
    /// Why the host's mix is silent, if it is.
    mix_silence: Option<MixSilence>,
    /// Frames passed to `process` while [`idle`](BatApp::idle), not yet counted as lost.
    idle_frames: u32,
    /// Listen to while the input kind is playback, apart from the choice for
    /// live input.
    playback_source: MonitorSource,
    level: level::AutoLevel,
    /// Whether the host draws figures for testing, and whether it has any.
    debug_available: bool,
    debug_info: bool,
    /// The host's build number, for the CPU test's results.
    host_build: Option<u32>,
    /// Full until the host says otherwise: the web emulator has no battery.
    battery: Battery,
    stages: stages::StageClock,
    mix_file_available: bool,
    mix_file: bool,
    /// MANUAL's MASTER has REC READY on, so a take can have a MIX file.
    manual_mix_file: bool,
    /// Whether the take being recorded writes a MIX file, or None with no take's files open.
    take_mix_file: Option<bool>,
    /// The latest chime that gave the phone's time, and one not yet passed to the host with
    /// whether to set the clock from it.
    phone: Option<phone_time::Reading>,
    phone_out: Option<(phone_time::Reading, bool)>,
    clock_from_remote: bool,
    pause_option_available: bool,
    pause_with_rec: bool,
    /// See [`mute_while_recording`](Self::mute_while_recording).
    mute_while_recording: bool,
    /// A phone's choice for the current take, or for the one it is starting, in place of
    /// `mute_while_recording`. Cleared when the take ends or does not start, and when the switch
    /// is changed.
    take_mute: Option<bool>,
    power_option_available: bool,
    /// See [`cells_on_weak_usb`](Self::cells_on_weak_usb).
    cells_on_weak_usb: bool,
    gain_switch_available: bool,
    /// See [`faster_return`](Self::faster_return).
    faster_return: bool,
    /// See [`later_low_gain`](Self::later_low_gain).
    later_low_gain: bool,
    /// See [`long_prerec`](Self::long_prerec).
    prerec_option_available: bool,
    long_prerec: bool,
    prerec_times: u8,
    prerec_armed: bool,
    prerec_limit: PreRecLimit,
    draw_option_available: bool,
    /// See [`draw_on_input`](Self::draw_on_input).
    draw_on_input: bool,
    backlight_option_available: bool,
    /// See [`backlight_off`](Self::backlight_off).
    backlight_off: bool,
    /// See [`set_speaker`](Self::set_speaker).
    speaker: bool,
    /// See [`set_host_speaker`](Self::set_host_speaker).
    host_speaker: Option<bool>,
    /// See [`set_settings_kept`](Self::set_settings_kept).
    settings_kept: bool,
    /// See [`speaker_switch`](Self::speaker_switch).
    speaker_switch: bool,
    /// See [`mono`](Self::mono).
    mono_switch: bool,
    /// See [`set_code_asked`](Self::set_code_asked).
    code_asked: u8,
    code_given: u8,
    /// See [`set_output_down_db`](Self::set_output_down_db).
    output_down_db: u8,
    output_down_undone: bool,
    /// The output's gain for Mute while recording and for 1:1 on a speaker: 1 heard, 0 silent,
    /// between while fading.
    listen_gain: f32,
    /// The listening modes were skipped while muted, so they start clean when the sound returns.
    modes_skipped: bool,
    /// Until this sample, the main screen says that REC did not pause the take.
    pause_refused_until: u64,
    /// The host's clock: local seconds since 1970 at an app sample.
    host_clock: Option<(i64, u64)>,
    host_zone: Option<i16>,
    clock_state: ClockState,
    guano_available: bool,
    guano: bool,
    /// The mode buttons, left to right.
    modes: &'static [Mode],
    clock_s: u32,

    mono: [f32; CHUNK],
    /// The listening mode's output with one chain. With two, in a chunk with a join
    /// fade, the left ear's faded input.
    out: [f32; CHUNK],
    /// The time expander's output. With two chains the modes do not use it, so in a
    /// chunk with a join fade it holds the right ear's faded input.
    te_out: [f32; CHUNK],
}

impl<'a> BatApp<'a> {
    /// `te_storage` holds the time expander's ring buffer: one second
    /// (`sample_rate` samples) is plenty for the default 300 ms window.
    ///
    /// This returns the whole app (about 250 KB) by value. On the X8, where it
    /// cannot pass through a stack, build it with
    /// [`init_in_place`](Self::init_in_place) instead.
    pub fn new(sample_rate: f32, te_storage: &'a mut [f32], buffers: &'a mut Buffers) -> Self {
        let mut app = core::mem::MaybeUninit::<Self>::uninit();
        // SAFETY: init_in_place writes every field.
        unsafe {
            let Buffers { cached, snapshot, cpu_test, history_centre } = buffers;
            Self::init_in_place(app.as_mut_ptr(), sample_rate, te_storage, cached, snapshot, cpu_test, history_centre);
            app.assume_init()
        }
    }

    /// Build the app at `this`, field by field, so that no more than its
    /// largest part (a pitch shifter, about 17 KB) passes through the stack.
    ///
    /// # Safety
    ///
    /// `this` must be valid for writes and aligned. Whatever it held is
    /// overwritten without being dropped.
    pub unsafe fn init_in_place(
        this: *mut Self,
        sample_rate: f32,
        te_storage: &'a mut [f32],
        buffers: &'a mut CachedBuffers,
        snapshot: &'a mut Snapshot,
        cpu_test: &'a mut CpuTest,
        history_centre: &'a mut HistoryCentres,
    ) {
        use core::ptr::addr_of_mut as field;
        /// Fill an array field element by element, without a temporary.
        unsafe fn fill<T: Copy, const N: usize>(array: *mut [T; N], value: T) {
            let first = array.cast::<T>();
            for i in 0..N {
                unsafe { first.add(i).write(value) };
            }
        }
        // SAFETY: every write is to a field of `this`; each field is written
        // before anything reads it, and the references below are taken only
        // once every field is written.
        unsafe {
            field!((*this).sample_rate).write(sample_rate);
            field!((*this).mode).write(Mode::Het);
            field!((*this).source).write(MonitorSource::Both);
            field!((*this).screen).write(Screen::Main);
            field!((*this).settings_page).write(SettingsPage::Sound);
            // Listen to, the first setting of Sound, the page shown first.
            field!((*this).setting).write(1);
            field!((*this).min_bat_index).write(MIN_BAT_DEFAULT);
            field!((*this).samples).write(0);
            field!((*this).het).write(Heterodyne::new(sample_rate, 45_000.0));
            field!((*this).comb).write(SidebandComb::new(sample_rate, MIN_BAT_KHZ[MIN_BAT_DEFAULT] * 1000.0));
            field!((*this).fd).write(FrequencyDivider::new(sample_rate));
            field!((*this).fd_index).write(2);
            field!((*this).te).write(TimeExpander::new(sample_rate, te_storage));
            field!((*this).te_index).write(2);
            field!((*this).slowed_phase).write(0);
            field!((*this).te_trigger).write(None);
            field!((*this).pitch).write(PitchShifter::unconfigured());
            (*field!((*this).pitch)).init(sample_rate);
            field!((*this).pitch_index).write(2);
            field!((*this).analyzer).write(SpectrumAnalyzer::unconfigured());
            (*field!((*this).analyzer)).init(sample_rate);
            (*field!((*this).analyzer)).set_hop(FFT_HOP);
            field!((*this).detector).write(CallDetector::unconfigured());
            (*field!((*this).detector)).init(sample_rate);
            field!((*this).classifier).write(CallClassifier::new(sample_rate, DEFAULT_BAND_LO_HZ));
            field!((*this).marked).write(MARKED_DEFAULT);
            field!((*this).detected).write(false);
            field!((*this).calls).write(Recent::new((0, CallKind::Bat)));
            field!((*this).marks).write(Recent::new(0));
            field!((*this).last_call).write(None);
            field!((*this).last_call_since).write(0);
            buffers.wf.fill(0);
            buffers.history.fill(0);
            history_centre.fill(0);
            snapshot.fill(0);
            buffers.pitch_right.reset();
            core::ptr::write(cpu_test, CpuTest::new());
            field!((*this).bufs).write(buffers);
            field!((*this).cpu_test).write(cpu_test);
            field!((*this).history_centre).write(history_centre);
            field!((*this).snapshot).write(snapshot);
            field!((*this).wf_next).write(0);
            field!((*this).wf_column).write(0);
            fill(field!((*this).bin_max), f32::MIN);
            fill(field!((*this).bin_floor), -110.0 + DEFAULT_DISPLAY_OFFSET_DB);
            let bin_hz = sample_rate / FFT_N as f32;
            for k in 0..BINS {
                let t = ((VIEW_HI_HZ - k as f32 * bin_hz) / (VIEW_HI_HZ - VIEW_LO_HZ)).clamp(0.0, 1.0);
                let row = ((t * WF_H as f32) as usize).min(WF_H - 1);
                field!((*this).bin_row).cast::<u8>().add(k).write(row as u8);
            }
            fill(field!((*this).row_floor), -110.0);
            field!((*this).row_floor_set).write(false);
            field!((*this).display_offset_db).write(DEFAULT_DISPLAY_OFFSET_DB);
            field!((*this).display_range_db).write(DEFAULT_DISPLAY_RANGE_DB);
            field!((*this).display_per_row).write(false);
            field!((*this).history_next).write(0);
            field!((*this).snapshot_hz).write((VIEW_LO_HZ, VIEW_HI_HZ));
            field!((*this).skip_analysis).write(false);
            field!((*this).chime).write(chime_test::ChimeTest::new());
            field!((*this).remote).write(remote::Remote::new());
            field!((*this).player).write(player::Player::new());
            field!((*this).gesture).write(Gesture::NONE);
            field!((*this).info_from).write(Screen::Files);
            field!((*this).skipped_chunks).write(0);
            field!((*this).input_gap).write(false);
            field!((*this).lost_frames).write(0);
            field!((*this).join_step).write(0.0);
            field!((*this).join_left).write(0);
            field!((*this).last_mono).write(0.0);
            field!((*this).join_step_ears).write([0.0; 2]);
            field!((*this).last_ears).write([0.0; 2]);
            field!((*this).join_step_filter).write(0.0);
            field!((*this).stereo).write(false);
            field!((*this).switch_step).write([0.0; 2]);
            field!((*this).switch_left).write(0);
            field!((*this).last_out).write([0.0; 2]);
            field!((*this).meters).write([Meter::new(); 2]);
            field!((*this).low_gain_seen).write([false; 2]);
            field!((*this).recording).write(false);
            field!((*this).recorded_samples).write(0);
            field!((*this).external_recorder).write(None);
            field!((*this).rate_warning).write(None);
            field!((*this).input_kind).write(InputKind::Live);
            field!((*this).inputs).write([
                Some(InputName { short: "3", long: "Input 3" }),
                Some(InputName { short: "4", long: "Input 4" }),
            ]);
            field!((*this).mix_available).write(false);
            field!((*this).feed).write(Feed::Inputs);
            field!((*this).mix_silence).write(None);
            field!((*this).idle_frames).write(0);
            field!((*this).playback_source).write(MonitorSource::Both);
            field!((*this).level).write(level::AutoLevel::new(sample_rate));
            field!((*this).debug_available).write(false);
            field!((*this).debug_info).write(false);
            field!((*this).host_build).write(None);
            field!((*this).battery).write(Battery::Cells(8));
            field!((*this).stages).write(stages::StageClock::new());
            field!((*this).mix_file_available).write(false);
            field!((*this).mix_file).write(true);
            field!((*this).manual_mix_file).write(true);
            field!((*this).take_mix_file).write(None);
            field!((*this).phone).write(None);
            field!((*this).phone_out).write(None);
            field!((*this).clock_from_remote).write(true);
            field!((*this).pause_option_available).write(false);
            field!((*this).pause_with_rec).write(false);
            field!((*this).mute_while_recording).write(false);
            field!((*this).take_mute).write(None);
            field!((*this).power_option_available).write(false);
            field!((*this).cells_on_weak_usb).write(true);
            field!((*this).gain_switch_available).write(false);
            field!((*this).faster_return).write(false);
            field!((*this).later_low_gain).write(false);
            field!((*this).prerec_option_available).write(false);
            field!((*this).long_prerec).write(true);
            field!((*this).prerec_times).write(0);
            field!((*this).prerec_armed).write(false);
            field!((*this).prerec_limit).write(PreRecLimit::Other);
            field!((*this).draw_option_available).write(false);
            field!((*this).draw_on_input).write(false);
            field!((*this).backlight_option_available).write(false);
            field!((*this).backlight_off).write(false);
            field!((*this).speaker).write(false);
            field!((*this).host_speaker).write(None);
            field!((*this).settings_kept).write(false);
            field!((*this).speaker_switch).write(true);
            field!((*this).mono_switch).write(false);
            field!((*this).code_asked).write(0);
            field!((*this).code_given).write(0);
            field!((*this).output_down_db).write(0);
            field!((*this).output_down_undone).write(false);
            field!((*this).listen_gain).write(1.0);
            field!((*this).modes_skipped).write(false);
            field!((*this).pause_refused_until).write(0);
            field!((*this).host_clock).write(None);
            field!((*this).host_zone).write(None);
            field!((*this).clock_state).write(ClockState::Idle);
            field!((*this).guano_available).write(false);
            field!((*this).guano).write(true);
            field!((*this).modes).write(&Mode::ALL);
            field!((*this).clock_s).write(0);
            fill(field!((*this).mono), 0.0);
            fill(field!((*this).out), 0.0);
            fill(field!((*this).te_out), 0.0);

            let app = &mut *this;
            app.remote.configure(sample_rate as u32, bin_hz);
            app.apply_settings();
            app.apply_lowest_bat_call();
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The modes offered, in button order.
    pub fn modes(&self) -> &'static [Mode] {
        self.modes
    }

    /// Offer only these modes (at least one). If the current mode is not
    /// among them, the first one is selected.
    pub fn set_modes(&mut self, modes: &'static [Mode]) {
        if modes.is_empty() {
            return;
        }
        self.modes = modes;
        if !modes.contains(&self.mode) {
            self.set_mode(modes[0]);
        }
    }

    /// The next mode in button order, after the last the first: what the
    /// X8's PLAY button selects.
    pub fn next_mode(&mut self) {
        let i = self.modes.iter().position(|&m| m == self.mode).map_or(0, |i| i + 1);
        self.set_mode(self.modes[i % self.modes.len()]);
    }

    /// Not inlined: on the X8 the patch is about 500 bytes larger with a copy at each call.
    #[inline(never)]
    pub fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.level.sound_changed();
        self.reset_mode();
    }

    /// Start the current mode clean, so no stale sound from its last use plays.
    fn reset_mode(&mut self) {
        match self.mode {
            Mode::Het => self.het.reset(),
            Mode::Comb => self.comb.reset(),
            Mode::Fd => self.fd.reset(),
            Mode::Te => {}
            Mode::Pitch => {
                self.pitch.reset();
                self.bufs.pitch_right.reset();
            }
            Mode::Thru => {}
        }
    }

    pub fn set_source(&mut self, source: MonitorSource) {
        if self.input_kind == InputKind::Playback {
            self.playback_source = source;
        } else {
            self.source = source;
        }
    }

    pub fn source(&self) -> MonitorSource {
        if self.input_kind == InputKind::Playback { self.playback_source } else { self.source }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Show the settings screen, as the menu button does, on the page it last showed.
    pub fn open_settings(&mut self) {
        self.screen = Screen::Settings;
    }

    /// Show a page of the settings screen, as its tab does. The wheel then changes the page's first
    /// setting that this host shows, if it has one.
    pub fn open_settings_page(&mut self, page: SettingsPage) {
        self.screen = Screen::Settings;
        if self.settings_page() != page {
            self.settings_page = page;
            if let Some(i) = (0..Setting::ALL.len()).find(|&i| Setting::ALL[i].page() == page && self.setting_shown(i))
            {
                self.setting = i;
            }
        }
    }

    /// The page shown: the one last picked, or Listen if this host no longer offers it.
    pub fn settings_page(&self) -> SettingsPage {
        if self.settings_pages().any(|page| page == self.settings_page) {
            self.settings_page
        } else {
            SettingsPage::Sound
        }
    }

    /// The pages this host has anything for: Record is left out when it offers none of the MIX
    /// file, GUANO metadata and pausing, and Tests when it has no debug figures. Phone always has
    /// the QR code and the chime test.
    pub fn settings_pages(&self) -> impl Iterator<Item = SettingsPage> + '_ {
        SettingsPage::ALL.into_iter().filter(|&page| match page {
            SettingsPage::Record => {
                self.mix_file_available
                    || self.guano_available
                    || self.pause_option_available
                    || self.power_option_available
            }
            SettingsPage::Tests => self.debug_available,
            SettingsPage::Sound | SettingsPage::Detect | SettingsPage::Phone => true,
        })
    }

    /// The settings on the page shown that this host shows, top to bottom.
    fn page_settings(&self) -> impl Iterator<Item = Setting> + '_ {
        (0..Setting::ALL.len())
            .filter(|&i| Setting::ALL[i].page() == self.settings_page() && self.setting_shown(i))
            .map(|i| Setting::ALL[i])
    }

    /// Show the chime test, which starts listening with nothing read.
    pub fn open_chime_test(&mut self) {
        self.screen = Screen::ChimeTest;
        self.remote.decoders_taken();
        self.chime.restart(&mut self.bufs.chime, self.sample_rate as u32);
    }

    /// Show the CPU test's screen, which offers the test and shows the latest results.
    pub fn open_cpu_test(&mut self) {
        self.screen = Screen::CpuTest;
        if self.cpu_test.count == 0 || !self.cpu_test.has_results() {
            self.cpu_test.plan(self.modes, self.inputs[1].is_some());
        }
    }

    /// Whether the CPU test is running.
    pub fn cpu_test_running(&self) -> bool {
        self.cpu_test.running
    }

    /// The CPU test's rows: each one's settings, and its figures if it has run.
    pub fn cpu_test_rows(&self) -> &[cpu_test::Row] {
        self.cpu_test.rows()
    }

    /// Whether a CPU test started now would record a take for its second pass: the recorder is
    /// stopped or in record standby, and the host can press REC.
    pub(crate) fn cpu_test_would_record(&self) -> bool {
        self.remote.available && matches!(self.recorder().0, Recorder::Stopped | Recorder::Standby)
    }

    /// Run the CPU test from its first row, on the main screen.
    pub fn start_cpu_test(&mut self) {
        self.run_cpu_test(true);
    }

    /// Start or stop the CPU test from a link to a phone: with or without the synthetic bat calls,
    /// and the take recorded for the second pass.
    pub fn cpu_test_from_link(&mut self, start: bool, test_calls: bool, record: bool) {
        match (start, self.cpu_test.running) {
            (true, false) => {
                self.cpu_test.test_calls = test_calls;
                self.run_cpu_test(record);
            }
            (false, true) => self.stop_cpu_test(),
            _ => {}
        }
    }

    /// The rows that have finished and the rows in all, while the CPU test runs.
    pub fn cpu_test_progress(&self) -> Option<(u8, u8)> {
        let (done, rows) = self.cpu_test.progress();
        self.cpu_test.running.then_some((done as u8, rows as u8))
    }

    fn run_cpu_test(&mut self, record: bool) {
        let records = record && self.cpu_test_would_record();
        let saved = cpu_test::Saved { mode: self.mode, volume: self.level.volume(), source: self.source() };
        let test = &mut self.cpu_test;
        test.plan(self.modes, self.inputs[1].is_some());
        test.saved = Some(saved);
        test.running = true;
        test.runs = [true, records];
        test.phase = cpu_test::Phase::Rows;
        test.owns_take = false;
        test.end = None;
        self.screen = Screen::Main;
        self.begin_cpu_test_row();
    }

    fn begin_cpu_test_row(&mut self) {
        let Some(row) = self.cpu_test.current().copied() else {
            let test = &mut self.cpu_test;
            if test.pass == cpu_test::FIRST_PASS && test.runs[cpu_test::RECORDING_PASS] {
                // The first pass has run: record a take for the second.
                test.phase = cpu_test::Phase::StartingTake;
                self.remote.command_from_app(RecorderCommand::Start);
            } else {
                self.end_cpu_test(None);
            }
            return;
        };
        self.set_mode(row.mode);
        self.level.set_volume(row.volume);
        self.set_source(row.source());
        self.remote.set_forced(row.decoders);
        self.cpu_test.begin_row(self.samples);
    }

    /// Stop the CPU test before its end, and show what it has measured so far.
    fn stop_cpu_test(&mut self) {
        self.end_cpu_test(Some(cpu_test::End::Stopped));
    }

    /// End the CPU test: stop the take it started, put the settings back, make its log and show
    /// its results.
    fn end_cpu_test(&mut self, end: Option<cpu_test::End>) {
        let test = &mut self.cpu_test;
        test.running = false;
        test.end = end;
        test.phase = cpu_test::Phase::Rows;
        if core::mem::take(&mut test.owns_take) {
            self.remote.command_from_app(RecorderCommand::Stop);
        }
        if test.has_results() {
            test.log = cpu_test::Log::Due;
        }
        // Show the last pass that ran.
        if !test.both_passes() {
            test.pass = cpu_test::FIRST_PASS;
        }
        self.remote.set_forced(false);
        if let Some(saved) = self.cpu_test.saved.take() {
            self.set_mode(saved.mode);
            self.level.set_volume(saved.volume);
            self.set_source(saved.source);
        }
        self.screen = Screen::CpuTest;
    }

    /// The host's figures, at each redraw while the CPU test runs.
    pub fn cpu_test_figures(&mut self, figures: HostFigures) {
        if !self.cpu_test.running || self.cpu_test.phase != cpu_test::Phase::Rows {
            return;
        }
        let recorder = self.recorder().0;
        let state = (recorder, self.take_mix_file);
        let finished = self.cpu_test.figures(
            figures,
            state,
            self.skipped_chunks,
            &self.stages,
            self.samples,
            self.sample_rate as u64,
        );
        if finished {
            self.cpu_test.at += 1;
            self.begin_cpu_test_row();
        }
    }

    /// Whether the host should pass its input through [`add_test_calls`](Self::add_test_calls).
    pub fn test_calls_on(&self) -> bool {
        self.cpu_test.running && self.cpu_test.test_calls
    }

    /// Add the CPU test's synthetic bat calls to the blocks about to be passed to
    /// [`process`](Self::process). They reach the headphones and the waterfall, and not a
    /// recorder outside the app.
    pub fn add_test_calls(&mut self, first: &mut [f32], second: &mut [f32]) {
        self.cpu_test.add_calls(self.sample_rate, first, second);
    }

    /// The host can start and stop its recorder: offer the phone remote.
    pub fn set_remote_available(&mut self, available: bool) {
        self.remote.available = available;
    }

    pub fn remote_available(&self) -> bool {
        self.remote.available
    }

    /// Whether the phone remote's switch is on, and the host offers the remote.
    pub fn remote_on(&self) -> bool {
        self.remote.enabled()
    }

    /// Turn the phone remote on or off.
    pub fn set_remote_on(&mut self, on: bool) {
        self.remote.on = on;
    }

    /// Whether the phone remote acts only on commands whose check was made from the phone
    /// code, and uses no other chime's time or location on the main screen. Off by default.
    pub fn phone_code_required(&self) -> bool {
        self.remote.code_required
    }

    /// Turn the Remote code switch on or off. The first time it is turned on, the app makes the
    /// remote code.
    pub fn set_phone_code_required(&mut self, required: bool) {
        self.remote.set_code_required(required, self.samples);
    }

    /// The remote code, as 6 ASCII digits, once the Remote code switch has been turned on.
    pub fn phone_code(&self) -> Option<[u8; 6]> {
        self.remote.code
    }

    /// Set the remote code, in place of the one the app makes: for tests and screenshots.
    pub fn set_phone_code(&mut self, code: [u8; 6]) {
        self.remote.code = Some(code);
    }

    /// Tones heard, chimes read and chimes that failed, since the host started.
    pub fn remote_counts(&self) -> (u32, u32, u32) {
        self.remote.counts()
    }

    /// A phone command that the host received over Bluetooth, with the phone's time and, if it
    /// sent one, its location. It is carried out as a command heard in a chime is, without the
    /// remote code.
    pub fn phone_message(&mut self, message: &TimeMessage) {
        // While idle, `process` neither counts samples nor carries out commands. Count the idle
        // frames first, because the message's time is the time at the current sample, and the
        // host sets its clock from it. Then carry the command out here.
        self.count_idle_frames();
        self.remote.link_message(message, self.samples);
        self.collect_phone_readings();
    }

    /// Count the frames passed while [`idle`](Self::idle) as lost input.
    fn count_idle_frames(&mut self) {
        if self.idle_frames > 0 {
            let frames = core::mem::take(&mut self.idle_frames);
            self.input_lost(frames);
        }
    }

    /// The latest command result, and a count of results that wraps at 256, for a host that
    /// reports them over Bluetooth.
    pub fn remote_report(&self) -> (Option<RemoteResult>, u8) {
        self.remote.latest_report()
    }

    /// A start or stop command from the phone that the host has not acted on yet.
    pub fn take_remote_command(&mut self) -> Option<RecorderCommand> {
        self.remote.take_command()
    }

    /// What came of a command: shows on the main screen and beeps in the headphones.
    pub fn remote_result(&mut self, result: RemoteResult) {
        self.remote.report(result, self.samples);
        // The take did not start. `Started` can come before the recorder's state says so.
        if !matches!(result, RemoteResult::Started | RemoteResult::AlreadyRecording) && !self.in_take() {
            self.take_mute = None;
        }
        let test = &mut self.cpu_test;
        if test.running && test.phase == cpu_test::Phase::StartingTake {
            match result {
                RemoteResult::Started | RemoteResult::AlreadyRecording => {
                    test.owns_take = result == RemoteResult::Started;
                    test.phase = cpu_test::Phase::Rows;
                    test.pass = cpu_test::RECORDING_PASS;
                    test.at = 0;
                    self.begin_cpu_test_row();
                }
                _ => self.end_cpu_test(Some(cpu_test::End::NoTake(result))),
            }
        }
    }

    /// The CPU test's log, as text, once a run has ended: written into `out`, returning its
    /// length. The host writes it to the card, then calls
    /// [`cpu_test_log_saved`](Self::cpu_test_log_saved). A log too long for `out` is cut short.
    pub fn take_cpu_test_log(&mut self, out: &mut [u8]) -> Option<usize> {
        if self.cpu_test.log != cpu_test::Log::Due {
            return None;
        }
        let info = cpu_test::LogInfo {
            build: self.host_build,
            rate_hz: self.sample_rate as u32,
            two_inputs: self.inputs[1].is_some(),
        };
        let mut writer = SliceWriter { out, len: 0 };
        let _ = self.cpu_test.write_log(&mut writer, &info);
        self.cpu_test.log = cpu_test::Log::Waiting;
        Some(writer.len)
    }

    /// The host has written the CPU test's log to the card.
    pub fn cpu_test_log_saved(&mut self) {
        if self.cpu_test.log == cpu_test::Log::Waiting {
            self.cpu_test.log = cpu_test::Log::Saved;
        }
    }

    /// How many blocks of input the chime test listens to: with one input on, both blocks
    /// carry it, except on the mix, where the input may be panned to either side.
    fn chime_channels(&self) -> usize {
        match (self.feed(), self.inputs) {
            (_, [None, _]) => 0,
            (Feed::Inputs, [_, None]) => 1,
            _ => 2,
        }
    }

    /// Whether the chunks passed now are analysed.
    fn analysis_runs(&self) -> bool {
        !self.skip_analysis && self.screen != Screen::ChimeTest
    }

    /// Lowest frequency counted as a bat call, in Hz. It is also the lowest that COMB hears, and
    /// the lowest that HET can be tuned to.
    pub fn lowest_bat_call_hz(&self) -> f32 {
        MIN_BAT_KHZ[self.min_bat_index] * 1000.0
    }

    /// Selected row on the settings screen.
    pub fn selected_setting(&self) -> Setting {
        Setting::ALL[self.setting]
    }

    /// Step a setting through its choices (clamped at the ends).
    pub fn change_setting(&mut self, setting: Setting, steps: i32) {
        let step = |i: usize, len: usize| (i as i32 + steps).clamp(0, len as i32 - 1) as usize;
        match setting {
            Setting::LowestBatCall => {
                self.min_bat_index = step(self.min_bat_index, MIN_BAT_KHZ.len());
                self.apply_lowest_bat_call();
                // A tuning that is now too low moves up to the limit.
                self.set_het_lo(self.het.lo());
            }
            Setting::ListenTo => {
                let (choices, n) = self.listen_choices();
                if n > 1 {
                    // With one input, every source means that input, whichever is
                    // stored. The stored one comes back with a second input, unless
                    // it has been stepped since, which stores the new choice.
                    let one_input = self.feed() == Feed::Inputs && self.inputs[1].is_none();
                    let current = (self.feed(), if one_input { MonitorSource::First } else { self.source() });
                    // A choice no longer offered counts as one past the end, so
                    // minus gives the last choice and plus changes nothing.
                    let i = choices[..n].iter().position(|&c| c == current).unwrap_or(n);
                    let new = step(i, n);
                    if new != i && (i < n || steps < 0) {
                        let (feed, source) = choices[new];
                        self.level.sound_changed();
                        if self.input_kind == InputKind::Playback {
                            self.playback_source = source;
                        } else {
                            (self.feed, self.source) = (feed, source);
                        }
                    }
                }
            }
            Setting::AutoLevel => {
                let i = AutoVolume::ALL.iter().position(|&v| v == self.level.volume()).unwrap_or(0);
                self.level.set_volume(AutoVolume::ALL[step(i, AutoVolume::ALL.len())]);
            }
            // A switch: turning the wheel up switches it on, down switches it off.
            _ if steps != 0 => self.set_switch(setting, steps > 0),
            _ => {}
        }
    }

    /// The state of an on/off setting, or None for a setting with steps or choices.
    fn switch_state(&self, setting: Setting) -> Option<bool> {
        Some(match setting {
            Setting::DebugInfo => self.debug_info,
            Setting::DrawOnInput => self.draw_on_input,
            Setting::BacklightOff => self.backlight_off,
            Setting::MixFile => self.mix_file,
            Setting::ClockFromRemote => self.clock_from_remote,
            Setting::PhoneCode => self.remote.code_required,
            Setting::PauseWithRec => self.pause_with_rec,
            Setting::MuteWhileRecording => self.mute_while_recording,
            Setting::Speaker => self.speaker_switch,
            Setting::Mono => self.mono_switch,
            Setting::PhoneVolume => self.output_down_db != 0,
            Setting::CellsOnWeakUsb => self.cells_on_weak_usb,
            Setting::FasterReturn => self.faster_return,
            Setting::LaterLowGain => self.later_low_gain,
            Setting::LongPreRec => self.long_prerec,
            Setting::Mark(kind) => self.is_marked(kind),
            Setting::LowestBatCall | Setting::ListenTo | Setting::AutoLevel => return None,
        })
    }

    /// Turn an on/off setting on or off. Does nothing for a setting with steps or choices.
    /// Inlined: on the X8 the patch is 274 bytes larger with this as its own function.
    #[inline(always)]
    fn set_switch(&mut self, setting: Setting, on: bool) {
        match setting {
            Setting::DebugInfo => self.debug_info = on,
            Setting::DrawOnInput => self.draw_on_input = on,
            Setting::BacklightOff => self.backlight_off = on,
            Setting::MixFile => self.mix_file = on,
            Setting::ClockFromRemote => self.clock_from_remote = on,
            Setting::PhoneCode => self.set_phone_code_required(on),
            Setting::PauseWithRec => self.pause_with_rec = on,
            Setting::MuteWhileRecording => self.set_mute_while_recording(on),
            Setting::Speaker => self.speaker_switch = on,
            Setting::Mono => self.mono_switch = on,
            // A button: any press or wheel step undoes the phone's volume.
            Setting::PhoneVolume => self.output_down_undone = true,
            Setting::CellsOnWeakUsb => self.cells_on_weak_usb = on,
            Setting::FasterReturn => self.faster_return = on,
            Setting::LaterLowGain => self.later_low_gain = on,
            Setting::LongPreRec => self.long_prerec = on,
            Setting::Mark(kind) => self.set_marked(kind, on),
            Setting::LowestBatCall | Setting::ListenTo | Setting::AutoLevel => {}
        }
    }

    /// Whether detections of this kind are marked.
    pub fn is_marked(&self, kind: CallKind) -> bool {
        self.marked & kind_bit(kind) != 0
    }

    pub fn set_marked(&mut self, kind: CallKind, on: bool) {
        if on {
            self.marked |= kind_bit(kind);
        } else {
            self.marked &= !kind_bit(kind);
        }
    }

    /// Set the classifier's lowest bat frequency. Below 16 kHz the detector's
    /// band starts lower too (it starts at 15 kHz), so calls there are not
    /// mistaken for broadband sounds reaching the band's bottom; the audible
    /// band then stops below it.
    fn apply_lowest_bat_call(&mut self) {
        let min = self.lowest_bat_call_hz();
        let band_lo = (min - 1_000.0).min(DEFAULT_BAND_LO_HZ);
        let (_, band_hi) = self.detector.band();
        self.detector.set_band(band_lo, band_hi);
        self.detector.set_audible_band(DEFAULT_AUDIBLE_BAND_HZ.0, DEFAULT_AUDIBLE_BAND_HZ.1.min(band_lo - 1_000.0));
        self.classifier.set_band_lo_hz(band_lo);
        self.classifier.set_min_bat_hz(min);
        self.comb.set_lowest(min);
    }

    /// Whether the current mode is tuned, with the wheel and the waterfall: only HET is.
    fn is_tuned(&self) -> bool {
        self.mode == Mode::Het
    }

    pub fn het_lo_hz(&self) -> f32 {
        self.het.lo()
    }

    pub fn is_recording(&self) -> bool {
        self.recorder().0 == Recorder::Recording
    }

    /// The recorder's state and the length of the current take in seconds.
    pub fn recorder(&self) -> (Recorder, u64) {
        match self.external_recorder {
            Some(r) => r,
            None if self.recording => (Recorder::Recording, self.recorded_seconds()),
            None => (Recorder::Stopped, self.recorded_seconds()),
        }
    }

    fn in_take(&self) -> bool {
        matches!(self.recorder().0, Recorder::Recording | Recorder::Paused)
    }

    /// Show a recorder outside the app instead of the app's own: on the X8,
    /// REC goes to the X8's recorder and this reports what it is doing.
    pub fn set_recorder(&mut self, state: Recorder, take_seconds: u64) {
        if self.in_take() && !matches!(state, Recorder::Recording | Recorder::Paused) {
            self.take_mute = None;
        }
        self.external_recorder = Some((state, take_seconds));
    }

    /// The input's sample rate in Hz, to warn when it is not the one the app
    /// was built for (the warning covers the waterfall). Rates within 1 Hz
    /// of the app's clear it.
    pub fn set_input_rate(&mut self, rate_hz: u32) {
        let ok = (rate_hz as f32 - self.sample_rate).abs() < 1.0;
        self.rate_warning = if ok { None } else { Some(rate_hz) };
    }

    pub fn rate_warning(&self) -> Option<u32> {
        self.rate_warning
    }

    /// A change of kind is a change of tile (BAT DETECTOR or BAT PLAYBACK), so the app opens at
    /// its main screen: the other tile's file list or settings page is not shown.
    pub fn set_input_kind(&mut self, kind: InputKind) {
        if kind != self.input_kind {
            self.screen = Screen::Main;
            self.gesture = Gesture::NONE;
        }
        self.input_kind = kind;
    }

    pub fn input_kind(&self) -> InputKind {
        self.input_kind
    }

    /// Name the inputs passed to [`process`](Self::process). With the second
    /// `None`, both blocks must carry the first input: one meter shows, and
    /// Listen to has nothing to choose. With both `None`, no input is on: a
    /// notice covers the waterfall. On the host's mix (see [`set_feed`](Self::set_feed))
    /// these name the inputs turned on, but the blocks carry the mix's left and right
    /// whatever they are, so both meters show and Listen to keeps its choices. A second
    /// name also gives each ear its own chain on the mix: see `wants_stereo`.
    pub fn set_inputs(&mut self, inputs: [Option<InputName>; 2]) {
        self.inputs = inputs;
    }

    pub fn inputs(&self) -> [Option<InputName>; 2] {
        self.inputs
    }

    /// For each meter, whether its input is on its low-gain path now. Call it as often as the
    /// state can change, at least every 100 ms: a meter keeps the mark for the next chunk
    /// [`process`](Self::process) takes and [`LOW_GAIN_SHOWN_S`] after. On the host's mix,
    /// pass the same for both: the screen shows one mark for the mix.
    pub fn note_low_gain(&mut self, inputs: [bool; 2]) {
        for (seen, now) in self.low_gain_seen.iter_mut().zip(inputs) {
            *seen |= now;
        }
    }

    /// For each meter, the level in dBFS at which its input moves to its low-gain path, or
    /// `None` for [`STOCK_LOW_GAIN_FROM_DB`]. The meter is red from there.
    pub fn set_low_gain_from(&mut self, inputs: [Option<f32>; 2]) {
        for (meter, from) in self.meters.iter_mut().zip(inputs) {
            meter.low_gain_from_db = from.unwrap_or(STOCK_LOW_GAIN_FROM_DB);
        }
    }

    /// Offer the host's stereo mix in Listen to. The host reads the choice with
    /// [`feed`](Self::feed) and passes the mix's left and right to `process`.
    pub fn set_mix_available(&mut self, available: bool) {
        self.mix_available = available;
    }

    pub fn set_feed(&mut self, feed: Feed) {
        self.feed = feed;
    }

    pub fn feed(&self) -> Feed {
        if self.mix_available { self.feed } else { Feed::Inputs }
    }

    /// The host's mix is silent: a small notice shows in a corner of the waterfall.
    pub fn set_mix_silence(&mut self, silence: Option<MixSilence>) {
        self.mix_silence = silence;
    }

    pub fn mix_silence(&self) -> Option<MixSilence> {
        self.mix_silence
    }

    /// The host's mix is muted (see [`set_mix_silence`](Self::set_mix_silence)) and nothing in
    /// the app needs the input or the time it counts: no time-expansion capture or playback, no
    /// CPU test, no phone remote beep, and no notice timed in samples on screen. While
    /// idle, [`process`](Self::process) only outputs silence and lets the meters fall, the
    /// waterfall stands still, and the host can redraw less often. The frames passed meanwhile
    /// count as lost input when processing starts again.
    pub fn idle(&self) -> bool {
        self.mix_silence.is_some()
            && self.input_kind == InputKind::Live
            && !self.cpu_test.running
            && matches!(self.te.state(), ExpanderState::Idle)
            && !self.remote.beeping()
            && self.remote.result_shown(self.samples).is_none()
            && !self.pause_refused_shown()
    }

    /// The level automatic headphone level aims for, in the units of
    /// `process`'s output (0.25 unless set).
    pub fn set_auto_level_target(&mut self, target: f32) {
        self.level.set_target(target);
    }

    pub fn auto_volume(&self) -> AutoVolume {
        self.level.volume()
    }

    pub fn set_auto_volume(&mut self, volume: AutoVolume) {
        self.level.set_volume(volume);
    }

    /// The gain Auto volume is using, for tuning tools.
    pub fn auto_volume_gain(&self) -> f32 {
        self.level.gain()
    }

    /// How far open the Bats only gate is, from 0 to 1, for tuning tools.
    pub fn auto_volume_gate(&self) -> f32 {
        self.level.gate_level()
    }

    /// The host has figures for testing to show: offer the switch for them.
    pub fn set_debug_available(&mut self, available: bool) {
        self.debug_available = available;
    }

    pub fn debug_available(&self) -> bool {
        self.debug_available
    }

    /// The host's build number, such as the X8 patch's B240. The CPU test shows it beside its
    /// results, so a photo of them says which build measured them. 0 means unknown.
    /// What the title bar's battery shows.
    pub fn set_battery(&mut self, battery: Battery) {
        self.battery = battery;
    }

    pub fn battery(&self) -> Battery {
        self.battery
    }

    pub fn set_host_build(&mut self, build: u32) {
        self.host_build = (build != 0).then_some(build);
    }

    pub fn host_build(&self) -> Option<u32> {
        self.host_build
    }

    /// A counter that the host's clock moves on, `ticks_per_second` times a second, for the
    /// CPU test's Stages table. See [`Stage`].
    pub fn set_stage_clock(&mut self, ticks: &'static core::sync::atomic::AtomicU32, ticks_per_second: u32) {
        self.stages.set(ticks, ticks_per_second);
    }

    pub(crate) fn stages_available(&self) -> bool {
        self.stages.running()
    }

    pub fn debug_info(&self) -> bool {
        self.debug_info
    }

    /// The host records takes with a MIX file it can leave out: offer the switch.
    pub fn set_mix_file_available(&mut self, available: bool) {
        self.mix_file_available = available;
    }

    pub fn mix_file_available(&self) -> bool {
        self.mix_file_available
    }

    /// The MIX file switch: on (the default), a take has a MIX file when MANUAL's MASTER has REC
    /// READY on ([`set_manual_mix_file`](Self::set_manual_mix_file)); off, it has none.
    pub fn mix_file(&self) -> bool {
        self.mix_file
    }

    /// Whether MANUAL's MASTER has REC READY on, so a take can have a MIX file. The MIX file
    /// panel's line says which of the two decides.
    pub fn set_manual_mix_file(&mut self, on: bool) {
        self.manual_mix_file = on;
    }

    pub fn manual_mix_file(&self) -> bool {
        self.manual_mix_file
    }

    /// Whether the take being recorded writes a MIX file, or None with no take's files open. The CPU
    /// test shows it, since the MIX file costs CPU while recording.
    pub fn set_take_mix_file(&mut self, written: Option<bool>) {
        self.take_mix_file = written;
    }

    pub fn take_mix_file(&self) -> Option<bool> {
        self.take_mix_file
    }

    /// The phone's time from the latest chime read, once for each chime: from the phone remote on
    /// the main screen, and from the clock screen. `set_clock` says whether to set the host's
    /// clock from it.
    pub fn take_phone_time(&mut self) -> Option<PhoneTime> {
        let (reading, set_clock) = self.phone_out.take()?;
        Some(PhoneTime {
            local_ms: reading.local_ms_at(self.samples, self.sample_rate as u32),
            timezone_minutes: reading.timezone_minutes,
            location: reading.location,
            location_accuracy_m: reading.accuracy_m,
            set_clock,
        })
    }

    /// The host's clock now, as local seconds since 1970, for the clock screen to compare with the
    /// phone's. None when the host has not read it.
    pub fn set_host_clock(&mut self, local_seconds: Option<i64>) {
        self.host_clock = local_seconds.map(|s| (s, self.samples));
    }

    /// The UTC offset, in minutes, of the local time the host's clock keeps, when the host knows
    /// it: the offset of the phone that last set the clock.
    pub fn set_host_zone(&mut self, minutes: Option<i16>) {
        self.host_zone = minutes;
    }

    /// The host's clock now and its UTC offset, for the clock screen.
    pub(crate) fn host_clock_now(&self) -> Option<(i64, Option<i16>)> {
        let (host, at) = self.host_clock?;
        Some((host + (self.samples.saturating_sub(at) as f32 / self.sample_rate) as i64, self.host_zone))
    }

    /// What the host's clock is doing, for the clock screen. The outcome of a phone's clock command
    /// also beeps and shows on the main screen.
    pub fn set_clock_state(&mut self, state: ClockState) {
        self.clock_state = state;
        if self.remote.clock_pending {
            let result = match state {
                ClockState::Set(_) => RemoteResult::ClockSet,
                ClockState::AfterTake => RemoteResult::ClockAfterTake,
                ClockState::Failed => RemoteResult::ClockFailed,
                ClockState::Idle | ClockState::Setting => return,
            };
            self.remote.clock_pending = false;
            self.remote.report(result, self.samples);
        }
    }

    pub fn clock_state(&self) -> ClockState {
        self.clock_state
    }

    /// The host can keep REC from pausing takes: offer the switch.
    pub fn set_pause_option_available(&mut self, available: bool) {
        self.pause_option_available = available;
    }

    pub fn pause_option_available(&self) -> bool {
        self.pause_option_available
    }

    /// Whether REC may pause a take. Off by default, so takes have no gaps.
    pub fn pause_with_rec(&self) -> bool {
        self.pause_with_rec
    }

    /// Whether the headphones and the speaker are silent while a take is being recorded (not in
    /// record standby or while paused), so their sound is not recorded. The
    /// listening mode is skipped then, which saves its CPU. Off by default. The CPU test plays
    /// every mode whatever this says.
    pub fn mute_while_recording(&self) -> bool {
        self.mute_while_recording
    }

    pub fn set_mute_while_recording(&mut self, on: bool) {
        self.mute_while_recording = on;
        self.take_mute = None;
    }

    /// The host would play the output through a speaker near the microphones now (the X8's
    /// built-in speaker, with its SPEAKER setting on and no headphones in), or would not. The host
    /// turns the speaker on only after saying so here, and only while [`speaker_playing`]
    /// (Self::speaker_playing) is true.
    pub fn set_speaker(&mut self, on: bool) {
        self.speaker = on;
    }

    /// Whether the output would go to the speaker: the host would play it and the switch is on.
    pub fn speaker(&self) -> bool {
        self.speaker && self.speaker_switch
    }

    /// The host keeps [`saved_settings`](Self::saved_settings) across power-off, so the settings
    /// pages leave out the note that the settings reset, except on the Tests page, whose switches
    /// are not saved.
    pub fn set_settings_kept(&mut self, kept: bool) {
        self.settings_kept = kept;
    }

    pub fn settings_reset_at_power_off(&self) -> bool {
        !self.settings_kept || self.settings_page() == SettingsPage::Tests
    }

    /// The host has a speaker with a setting of its own, on or off (the X8's GENERAL SETTINGS >
    /// SPEAKER): offer the Speaker switch, whose line says when the host's setting is off. `None`
    /// on a host without one.
    pub fn set_host_speaker(&mut self, setting: Option<bool>) {
        self.host_speaker = setting;
    }

    pub fn host_speaker(&self) -> Option<bool> {
        self.host_speaker
    }

    /// Whether the bat screens may use the host's speaker. On by default, so the host's own
    /// setting decides; off keeps the speaker silent on the bat screens only.
    pub fn speaker_switch(&self) -> bool {
        self.speaker_switch
    }

    /// The Mono switch: both ears hear the average of the two inputs in every mode, so that one
    /// earbud hears both. Off, HET, COMB, PITCH and 1:1 give each ear its own input.
    pub fn mono(&self) -> bool {
        self.mono_switch
    }

    /// The host says that a phone asks for the remote code over the host's link, with the number
    /// the phone shows (10 to 99), or 0 for no phone. While the settings' Phone page is open it
    /// shows a button with that number in place of the QR code.
    pub fn set_code_asked(&mut self, number: u8) {
        self.code_asked = number;
    }

    /// Whether that button is on the screen now.
    pub fn code_prompt_shown(&self) -> bool {
        self.code_asked != 0
            && self.screen == Screen::Settings
            && self.settings_page() == SettingsPage::Phone
            && self.remote.available
            && self.remote.code_shown().is_some()
    }

    /// The number on that button when it was pressed, once, or 0: the host then gives the phone
    /// with that number the code. Only a touch presses it, not the wheel or a button.
    pub fn take_code_given(&mut self) -> u8 {
        core::mem::take(&mut self.code_given)
    }

    /// The host says how many dB a phone has turned its output down, in every app (0 for none).
    /// While it is not 0 the Sound page shows it, on a button that undoes it.
    pub fn set_output_down_db(&mut self, db: u8) {
        self.output_down_db = db;
    }

    pub fn output_down_db(&self) -> u8 {
        self.output_down_db
    }

    /// Whether that button has been pressed since the last call: the host then sets its output
    /// back to full.
    pub fn take_output_down_undone(&mut self) -> bool {
        core::mem::take(&mut self.output_down_undone)
    }

    pub fn set_speaker_switch(&mut self, on: bool) {
        self.speaker_switch = on;
    }

    /// Whether sound is going to the speaker now: the host switches its speaker on while this is
    /// true, and the recording bar says SPEAKER.
    pub fn speaker_playing(&self) -> bool {
        self.speaker() && !self.speaker_muted() && !self.muted_for_take()
    }

    /// Whether the output is silent because the mode would play the speaker's own sound, picked
    /// up by the microphones, back through the speaker, which howls. 1:1 always does. HET
    /// does when tuned below [`SPEAKER_MIN_TUNING_HZ`]: a tone at f is heard at
    /// tuning - f, and that tone is heard at f again, with both inside the 15 kHz the low-pass
    /// filter lets through. COMB plays sound up to about 10 kHz, which it hears 54 dB down with its
    /// lowest band at 14 kHz, the lowest choice of Lowest bat call.
    /// FD, TE and PITCH only lower a sound. Files in BAT PLAYBACK play on the speaker in every mode.
    pub fn speaker_muted(&self) -> bool {
        self.speaker()
            && self.input_kind == InputKind::Live
            && match self.mode {
                Mode::Thru => true,
                Mode::Het => self.het_lo_hz() < SPEAKER_MIN_TUNING_HZ,
                Mode::Comb | Mode::Fd | Mode::Te | Mode::Pitch => false,
            }
    }

    /// The host can run from its cells when a USB supply is weak (the X8 patch, in place of the
    /// stock question that leads to POWER SAVE MODE): offer the switch.
    /// The host can make its pre-record buffer longer for the app's takes (the X8 patch: up to
    /// 4 times TASCAM's 2 s, when the MIX file is not recorded): offer the switch on the Record
    /// page. On by default.
    pub fn set_prerec_option_available(&mut self, available: bool) {
        self.prerec_option_available = available;
    }

    /// How many times its usual 2 s the host's pre-record buffer is, or 0 when the host cannot
    /// tell. `armed`: the buffer is filling at that length now; otherwise it is the length the
    /// host would set for the inputs and file format as they are. Shown on the switch's line.
    pub fn set_prerec_times(&mut self, times: u8, armed: bool) {
        self.prerec_times = times;
        self.prerec_armed = armed;
    }

    pub fn prerec_times(&self) -> (u8, bool) {
        (self.prerec_times, self.prerec_armed)
    }

    /// Why the host would not make its pre-record buffer longer, for the switch's line while
    /// [`set_prerec_times`](Self::set_prerec_times) gave 1 and not armed.
    pub fn set_prerec_limit(&mut self, limit: PreRecLimit) {
        self.prerec_limit = limit;
    }

    pub fn prerec_limit(&self) -> PreRecLimit {
        self.prerec_limit
    }

    /// Whether the host should make its pre-record buffer longer.
    pub fn long_prerec(&self) -> bool {
        self.long_prerec
    }

    pub fn set_power_option_available(&mut self, available: bool) {
        self.power_option_available = available;
    }

    pub fn power_option_available(&self) -> bool {
        self.power_option_available
    }

    /// Whether the host runs from its cells when a USB supply is weak. On by default.
    pub fn cells_on_weak_usb(&self) -> bool {
        self.cells_on_weak_usb
    }

    pub fn set_cells_on_weak_usb(&mut self, on: bool) {
        self.cells_on_weak_usb = on;
    }

    /// The host can change when its inputs move between their high-gain and low-gain paths (the
    /// X8 patch, in BAT DETECTOR): offer the two switches.
    pub fn set_gain_switch_available(&mut self, available: bool) {
        self.gain_switch_available = available;
    }

    pub fn gain_switch_available(&self) -> bool {
        self.gain_switch_available
    }

    /// Whether the host's inputs return to their high-gain path sooner after a loud sound. Off by
    /// default, as the host does it.
    pub fn faster_return(&self) -> bool {
        self.faster_return
    }

    /// Whether the host's inputs stay on their high-gain path up to -1 dBFS instead of -3 dBFS,
    /// which leaves less room before a sudden loud sound clips. Off by default.
    pub fn later_low_gain(&self) -> bool {
        self.later_low_gain
    }

    /// The host can stop redrawing the screen (the X8 patch): offer the switch on the Tests page,
    /// which is shown when the host has debug figures.
    pub fn set_draw_option_available(&mut self, available: bool) {
        self.draw_option_available = available;
    }

    pub fn draw_option_available(&self) -> bool {
        self.debug_available && self.draw_option_available
    }

    /// Whether the host redraws the screen only after a touch, button or wheel turn, and leaves
    /// the last frame up otherwise. For measuring what the drawing costs, in power or processor
    /// time, against a screen that is redrawn all the time. Off by default. The CPU test measures
    /// the drawing, so the host draws as usual while it runs.
    pub fn draw_on_input(&self) -> bool {
        self.draw_on_input && !self.cpu_test.running
    }

    /// The switch's own state, for the settings page.
    pub fn draw_on_input_switch(&self) -> bool {
        self.draw_on_input
    }

    pub fn set_draw_on_input(&mut self, on: bool) {
        self.draw_on_input = on;
    }

    /// The host can turn its backlight fully off (the X8 patch): offer the switch on the Tests
    /// page, which is shown when the host has debug figures.
    pub fn set_backlight_option_available(&mut self, available: bool) {
        self.backlight_option_available = available;
    }

    pub fn backlight_option_available(&self) -> bool {
        self.debug_available && self.backlight_option_available
    }

    /// Whether the host turns the backlight fully off once its own timer has dimmed it, and back
    /// on with the next touch, button press or wheel turn. The X8's timer dims the light to its
    /// lowest level and leaves it faintly lit. Off by default, and not saved: on the Tests page
    /// until a unit shows that the light really goes dark.
    pub fn backlight_off(&self) -> bool {
        self.backlight_off
    }

    pub fn set_backlight_off(&mut self, on: bool) {
        self.backlight_off = on;
    }

    /// Whether the headphones are silenced for the take now (or fading out): by Mute while
    /// recording, or by the phone's choice for this take.
    pub fn muted_for_take(&self) -> bool {
        self.take_mute.unwrap_or(self.mute_while_recording)
            && self.input_kind == InputKind::Live
            && self.is_recording()
            && !self.cpu_test.running
    }

    /// The host kept REC from pausing a take: the main screen says so for a few seconds.
    pub fn pause_refused(&mut self) {
        self.pause_refused_until = self.samples + PAUSE_REFUSED_S * self.sample_rate as u64;
    }

    pub(crate) fn pause_refused_shown(&self) -> bool {
        self.samples < self.pause_refused_until
    }

    /// Whether a phone remote chime also sets the host's clock. On by default.
    pub fn clock_from_remote(&self) -> bool {
        self.clock_from_remote
    }

    /// Ask the host to set its clock from the latest chime, as the clock screen's button does.
    /// Does nothing before a chime has been read.
    pub fn set_clock_from_phone(&mut self) {
        if let Some(reading) = self.phone {
            self.phone_out = Some((reading, true));
        }
    }

    /// The phone's time now and the host's, as local seconds since 1970, once both are known.
    pub(crate) fn clocks_now(&self) -> Option<(i64, i64)> {
        let phone = self.phone?.local_ms_at(self.samples, self.sample_rate as u32).div_euclid(1000);
        Some((phone, self.host_clock_now()?.0))
    }

    /// The readings the decoders gave this chunk, kept and queued for the host, and a listening
    /// mode or a Mute while recording setting the phone asked for. A clock command sets the clock from either screen, whatever the
    /// setting for other phone chimes. Not inlined, so it stays out of `process`, which the X8
    /// patch runs from ITCM.
    #[inline(never)]
    fn collect_phone_readings(&mut self) {
        if let Some((reading, clock_command)) = self.chime.take_reading() {
            self.phone = Some(reading);
            self.phone_out = Some((reading, clock_command));
            self.remote.clock_pending |= clock_command;
        }
        if let Some((reading, clock_command)) = self.remote.take_reading() {
            self.phone = Some(reading);
            self.phone_out = Some((reading, clock_command || self.clock_from_remote));
        }
        // A start command can choose for its take, on a host with the Mute while recording switch.
        if let Some(mute) = self.remote.take_mute()
            && self.input_kind == InputKind::Live
        {
            self.take_mute = mute;
        }
        if let Some(mode) = self.remote.take_mode() {
            let mode = Mode::from(mode);
            let result = if self.modes.contains(&mode) {
                self.set_mode(mode);
                RemoteResult::ModeSet(mode)
            } else {
                RemoteResult::ModeNotOffered(mode)
            };
            self.remote.report(result, self.samples);
        }
    }

    /// The host can add GUANO metadata to its takes' WAV files: offer the switch on the tools
    /// screen.
    pub fn set_guano_available(&mut self, available: bool) {
        self.guano_available = available;
    }

    pub fn guano_available(&self) -> bool {
        self.guano_available
    }

    /// Whether takes should get GUANO metadata. On by default.
    pub fn guano(&self) -> bool {
        self.guano
    }

    /// Turn GUANO metadata on or off, as the switch does.
    pub fn set_guano(&mut self, on: bool) {
        self.guano = on;
    }

    /// Whether switch `i` of `Setting::ALL` is shown on this host.
    fn setting_shown(&self, i: usize) -> bool {
        self.shows(Setting::ALL[i])
    }

    /// Whether this host shows the setting.
    fn shows(&self, setting: Setting) -> bool {
        match setting {
            Setting::DebugInfo => self.debug_available,
            Setting::MixFile => self.mix_file_available,
            Setting::ClockFromRemote | Setting::PhoneCode => self.remote.available,
            Setting::PauseWithRec => self.pause_option_available,
            Setting::MuteWhileRecording => self.input_kind == InputKind::Live,
            Setting::CellsOnWeakUsb => self.power_option_available,
            Setting::FasterReturn | Setting::LaterLowGain => self.gain_switch_available,
            Setting::LongPreRec => self.prerec_option_available,
            Setting::Speaker => self.host_speaker.is_some(),
            Setting::Mono => self.inputs[1].is_some(),
            Setting::PhoneVolume => self.output_down_db != 0,
            Setting::DrawOnInput => self.draw_option_available(),
            Setting::BacklightOff => self.backlight_option_available(),
            _ => true,
        }
    }

    /// The choices for Listen to, in order: the whole mix, its left and right,
    /// then the inputs.
    fn listen_choices(&self) -> ([(Feed, MonitorSource); 6], usize) {
        let mut choices = [(Feed::Inputs, MonitorSource::Both); 6];
        let mut n = 0;
        let mut add = |sources: &[MonitorSource], feed: Feed| {
            for &source in sources {
                choices[n] = (feed, source);
                n += 1;
            }
        };
        const ALL: [MonitorSource; 3] = [MonitorSource::Both, MonitorSource::First, MonitorSource::Second];
        if self.mix_available {
            add(&ALL, Feed::Mix);
        }
        match self.inputs {
            [Some(_), Some(_)] => add(&ALL, Feed::Inputs),
            [Some(_), None] => add(&ALL[1..2], Feed::Inputs),
            _ => {}
        }
        (choices, n)
    }

    /// Whether Listen to has more than one choice.
    pub fn listen_has_choices(&self) -> bool {
        self.listen_choices().1 > 1
    }

    /// The panel the last call is shown in, which the host's figures replace:
    /// its top row and height.
    pub fn last_call_area(&self) -> (i32, u32) {
        (layout::SNAP_PANEL.top_left.y, layout::SNAP_PANEL.size.height)
    }

    /// How many waterfall columns there have been: one each 10 ms.
    pub fn waterfall_count(&self) -> u64 {
        self.wf_column
    }

    /// The waterfall column `back` columns before the newest, for a host that sends the
    /// waterfall elsewhere: [`WATERFALL_ROWS`] levels from [`VIEW_HI_HZ`] down to
    /// [`VIEW_LO_HZ`], each 0 to 254, or 255 where there is no data.
    pub fn waterfall_column(&self, back: usize) -> &[u8; WATERFALL_ROWS] {
        let at = (self.wf_next + WF_W - 1 - back % WF_W) % WF_W;
        // SAFETY: `at` is below WF_W, and `wf` has WF_W columns of WF_H.
        unsafe { &*self.bufs.wf.as_ptr().add(at * WF_H).cast() }
    }

    /// The latest marked detection.
    pub fn last_call(&self) -> Option<CallEvent> {
        self.last_call.map(|(e, _)| e)
    }

    /// The kind of the latest marked detection.
    pub fn last_call_kind(&self) -> Option<CallKind> {
        self.last_call.map(|(_, k)| k)
    }

    /// Wall-clock time of day, for the status bar.
    pub fn set_clock(&mut self, seconds_since_midnight: u32) {
        self.clock_s = seconds_since_midnight % 86_400;
    }

    /// A press of a hardware button.
    pub fn button(&mut self, button: Button) {
        match button {
            // BAT PLAYBACK reads the card, which a take would compete with: REC does nothing.
            Button::Rec if self.external_recorder.is_some() || self.input_kind == InputKind::Playback => {}
            Button::Rec => {
                self.recording = !self.recording;
                if !self.recording {
                    self.take_mute = None;
                }
                if self.recording {
                    self.recorded_samples = 0;
                }
            }
            Button::Mark => {
                self.marks.push(self.samples);
                if self.live_te() {
                    self.trigger_te();
                }
            }
            // HOME closes the settings screen; on the main screen it belongs to
            // the X8's launcher, except in BAT PLAYBACK, where it opens the list.
            Button::Home => {
                if self.cpu_test.running {
                    self.stop_cpu_test();
                }
                if self.input_kind == InputKind::Playback && self.screen == Screen::Main {
                    self.open_files();
                } else if self.screen == Screen::FileInfo {
                    self.screen = self.info_from;
                } else if self.screen == Screen::Folders {
                    self.screen = Screen::Files;
                } else {
                    self.screen = Screen::Main;
                }
            }
            // In BAT PLAYBACK: plays the highlighted file on the list, or plays and pauses.
            Button::Play if self.input_kind == InputKind::Playback => match self.screen {
                Screen::Files => {
                    if self.player.choose(self.player.list.highlight) {
                        self.screen = Screen::Main;
                    }
                }
                Screen::Folders => self.choose_folder(self.player.folder_list.highlight),
                Screen::FileInfo if self.details_play_shown() => self.play_details_file(),
                Screen::FileInfo if self.info_from == Screen::Main => self.play_button(),
                Screen::Main if !self.cpu_test.running => self.play_button(),
                _ => {}
            },
            Button::Play => {}
        }
    }

    /// Turn of the wheel, in detents (positive clockwise): changes the
    /// current mode's setting.
    pub fn wheel(&mut self, steps: i32) {
        if self.screen == Screen::Settings {
            // The wheel changes the selected setting only while its page is shown.
            if self.selected_setting().page() == self.settings_page() && self.setting_shown(self.setting) {
                self.change_setting(self.selected_setting(), steps);
            }
            return;
        }
        if self.screen == Screen::Files {
            self.player.move_highlight(steps, layout::LIST_ROWS);
            return;
        }
        if self.screen == Screen::Folders {
            self.player.move_folder_highlight(steps, layout::LIST_ROWS);
            return;
        }
        if self.screen == Screen::FileInfo {
            self.scroll_details_to(self.player.details_top as i32 + steps);
            return;
        }
        if matches!(self.screen, Screen::ChimeTest | Screen::CpuTest) || self.cpu_test.running {
            return;
        }
        let step = |i: usize, len: usize| (i as i32 + steps).clamp(0, len as i32 - 1) as usize;
        match self.mode {
            Mode::Het => self.set_het_lo(self.het.lo() + steps as f32 * HET_STEP_HZ),
            Mode::Fd => self.fd_index = step(self.fd_index, FD_DIVISIONS.len()),
            Mode::Te => self.te_index = step(self.te_index, TE_FACTORS.len()),
            Mode::Pitch => self.pitch_index = step(self.pitch_index, PITCH_FACTORS.len()),
            Mode::Comb | Mode::Thru => {}
        }
        self.apply_settings();
    }

    /// A tap on the touchscreen, in screen pixels.
    pub fn touch(&mut self, x: i32, y: i32) {
        // A tap anywhere stops the CPU test, so a tap cannot change a setting under it.
        if self.cpu_test.running {
            self.stop_cpu_test();
            return;
        }
        let p = embedded_graphics::prelude::Point::new(x, y);
        match self.screen {
            Screen::ChimeTest => {
                if layout::CLOCK_BACK.contains(p) {
                    self.screen = Screen::Settings;
                } else if layout::CLOCK_SET.contains(p) {
                    self.set_clock_from_phone();
                }
                return;
            }
            Screen::CpuTest => {
                if layout::CPU_TEST_BACK.contains(p) {
                    self.screen = Screen::Settings;
                } else if layout::CPU_TEST_START.contains(p) && self.inputs[0].is_some() && self.rate_warning.is_none()
                {
                    self.start_cpu_test();
                } else if layout::CPU_TEST_CALLS.contains(p) {
                    self.cpu_test.test_calls = !self.cpu_test.test_calls;
                } else if let Some(pass) = layout::CPU_TEST_PASS_TABS.iter().position(|tab| tab.contains(p))
                    && self.cpu_test.both_passes()
                {
                    self.cpu_test.pass = pass;
                } else if layout::CPU_TEST_VIEW.contains(p) && self.stages.running() {
                    self.cpu_test.view = match self.cpu_test.view {
                        cpu_test::View::Totals => cpu_test::View::Stages,
                        cpu_test::View::Stages => cpu_test::View::Totals,
                    };
                }
                return;
            }
            Screen::Files => {
                self.gesture = Gesture { down: Some((x, y)), at: (x, y), moved: false, top: self.player.list.top };
                if layout::FILES_BACK.contains(p) {
                    self.gesture = Gesture::NONE;
                    self.screen = Screen::Main;
                } else if layout::FILES_FOLDER.contains(p) {
                    self.gesture = Gesture::NONE;
                    self.open_folders();
                }
                return;
            }
            Screen::FileInfo => {
                self.gesture = Gesture { down: Some((x, y)), at: (x, y), moved: false, top: self.player.details_top };
                let play = self.details_play_shown();
                if layout::info_back(play).contains(p) {
                    self.gesture = Gesture::NONE;
                    self.screen = self.info_from;
                } else if play && layout::INFO_PLAY.contains(p) {
                    self.gesture = Gesture::NONE;
                    self.play_details_file();
                }
                return;
            }
            Screen::Folders => {
                self.gesture =
                    Gesture { down: Some((x, y)), at: (x, y), moved: false, top: self.player.folder_list.top };
                if layout::LIST_BACK.contains(p) {
                    self.gesture = Gesture::NONE;
                    self.screen = Screen::Files;
                }
                return;
            }
            _ => {}
        }
        if self.screen == Screen::Settings {
            self.settings_touch(x, y);
            return;
        }
        if self.input_kind == InputKind::Playback {
            if layout::TITLE_INFO.contains(p) && self.player.show_current_details() {
                self.info_from = Screen::Main;
                self.screen = Screen::FileInfo;
                return;
            }
            if layout::TITLE_MIDDLE.contains(p) {
                self.open_files();
                return;
            }
            // With no file chosen, the whole bar opens the list: it says so.
            if layout::PLAY_BUTTON.contains(p)
                || (layout::STATUS.contains(p) && self.player.transport() == player::Transport::NoFile)
            {
                self.play_button();
                return;
            }
            if layout::SEEK.contains(p) {
                self.gesture = Gesture { down: Some((x, y)), at: (x, y), moved: true, top: 0 };
                return;
            }
        }
        if layout::MENU.contains(embedded_graphics::prelude::Point::new(x, y)) {
            self.screen = Screen::Settings;
        } else if let Some(mode) = layout::mode_button_at(x, y, self.modes) {
            self.set_mode(mode);
        } else if let Some(hz) = layout::waterfall_freq_at(x, y) {
            self.tune_to(hz);
        }
    }

    fn settings_touch(&mut self, x: i32, y: i32) {
        let p = embedded_graphics::prelude::Point::new(x, y);
        let pages = self.settings_pages().count();
        let tapped =
            self.settings_pages().enumerate().find_map(|(i, page)| layout::tab(i, pages).contains(p).then_some(page));
        if let Some(page) = tapped {
            self.open_settings_page(page);
            return;
        }
        match self.settings_page() {
            SettingsPage::Record
                if self.guano_available && layout::panel_switch_row(layout::RECORD_GUANO).contains(p) =>
            {
                self.guano = !self.guano;
                return;
            }
            SettingsPage::Phone
                if self.remote.available && layout::panel_switch_row(layout::PHONE_REMOTE).contains(p) =>
            {
                self.remote.on = !self.remote.on;
                return;
            }
            SettingsPage::Phone if self.code_prompt_shown() && layout::qr_card(true).contains(p) => {
                self.code_given = self.code_asked;
                return;
            }
            SettingsPage::Phone if layout::phone_time(self.remote.available).contains(p) => {
                self.open_chime_test();
                return;
            }
            SettingsPage::Tests if self.debug_available && layout::TESTS_CPU_TEST.contains(p) => {
                self.open_cpu_test();
                return;
            }
            _ => {}
        }
        let select = |app: &mut Self, setting: Setting| {
            if let Some(i) = Setting::ALL.iter().position(|&s| s == setting) {
                app.setting = i;
            }
        };
        let hit = layout::settings_hit(x, y, self.page_settings(), self.shows(Setting::Mono));
        match hit {
            Some(layout::SettingsHit::Row(setting)) => select(self, setting),
            Some(layout::SettingsHit::Control(setting)) => {
                select(self, setting);
                if setting == Setting::AutoLevel {
                    self.level.set_volume(layout::auto_volume_at(x));
                } else if let Some(on) = self.switch_state(setting) {
                    self.set_switch(setting, !on);
                }
            }
            Some(layout::SettingsHit::Minus(setting)) => {
                select(self, setting);
                self.change_setting(setting, -1);
            }
            Some(layout::SettingsHit::Plus(setting)) => {
                select(self, setting);
                self.change_setting(setting, 1);
            }
            Some(layout::SettingsHit::Done) => self.screen = Screen::Main,
            None => {}
        }
    }

    /// A finger moving after touching down at a point that was passed to
    /// [`touch`](Self::touch): on the waterfall, HET follows it.
    pub fn drag(&mut self, x: i32, y: i32) {
        if let Some((_, y0)) = self.gesture.down {
            self.gesture.at = (x, y);
            if matches!(self.screen, Screen::Files | Screen::Folders | Screen::FileInfo) {
                // A list row is chosen when the finger lifts, unless it moved: then it scrolls.
                if (y - y0).abs() > 8 {
                    self.gesture.moved = true;
                }
                if self.gesture.moved {
                    let row_h = if self.screen == Screen::FileInfo { layout::INFO_ROW_H } else { layout::LIST_ROW_H };
                    let rows = (y0 - y) as f32 / row_h as f32;
                    let top = self.gesture.top as i32 + libm::roundf(rows) as i32;
                    match self.screen {
                        Screen::Files => self.player.scroll_to(top, layout::LIST_ROWS),
                        Screen::Folders => self.player.scroll_folders_to(top, layout::LIST_ROWS),
                        _ => self.scroll_details_to(top),
                    }
                }
            }
            return;
        }
        if self.screen == Screen::Main
            && let Some(hz) = layout::waterfall_freq_at(x, y)
        {
            self.tune_to(hz);
        }
    }

    /// Whether a touch down at (x, y) starts a drag that tunes.
    pub fn is_draggable(&self, x: i32, y: i32) -> bool {
        let p = embedded_graphics::prelude::Point::new(x, y);
        if matches!(self.screen, Screen::Files | Screen::Folders) {
            return layout::LIST.contains(p);
        }
        if self.screen == Screen::FileInfo {
            return layout::INFO_ROWS_AREA.contains(p);
        }
        if self.screen == Screen::Main && self.input_kind == InputKind::Playback && layout::SEEK.contains(p) {
            return true;
        }
        self.screen == Screen::Main
            && !self.cpu_test.running
            && self.is_tuned()
            && layout::waterfall_freq_at(x, y).is_some()
    }

    /// The finger has lifted after [`touch`](Self::touch). Choosing a list row and moving to a
    /// new place in the file happen here, so a finger that moves can scroll the list or slide
    /// along the seek bar first.
    pub fn release(&mut self) {
        let gesture = core::mem::replace(&mut self.gesture, Gesture::NONE);
        let Some((_, y0)) = gesture.down else { return };
        match self.screen {
            Screen::Files if !gesture.moved => {
                if let Some(row) = layout::list_row_at(y0)
                    && self.player.choose(self.player.list.top + row)
                {
                    self.screen = Screen::Main;
                }
            }
            Screen::Folders if !gesture.moved => {
                if let Some(row) = layout::list_row_at(y0) {
                    self.choose_folder(self.player.folder_list.top + row);
                }
            }
            Screen::Main if self.input_kind == InputKind::Playback => {
                self.player.seek(layout::seek_fraction(gesture.at.0));
            }
            _ => {}
        }
    }

    /// The finger that touched down has stayed down for [`LONG_PRESS_MS`] (the host times it).
    /// On a row of the list of recordings, if it has not moved, this opens that file's
    /// information, and the finger lifting then does nothing, so the row is not also chosen.
    pub fn hold(&mut self) {
        let Some((_, y0)) = self.gesture.down else { return };
        if self.screen != Screen::Files || self.gesture.moved {
            return;
        }
        if let Some(row) = layout::list_row_at(y0)
            && self.player.show_details(self.player.list.top + row)
        {
            self.gesture = Gesture::NONE;
            self.info_from = Screen::Files;
            self.screen = Screen::FileInfo;
        }
    }

    /// The host is reading the card again, which gives the files new ids: the file information
    /// view, if it is showing, closes, back to where it was opened from.
    pub fn close_file_info(&mut self) {
        if self.screen == Screen::FileInfo {
            self.screen = self.info_from;
        }
    }

    /// Whether the file information view has a Play button: opened from the list, for a file
    /// that can be played.
    pub(crate) fn details_play_shown(&self) -> bool {
        self.info_from == Screen::Files
            && self.player.details_file().is_some_and(|e| !matches!(e.info, player::FileInfo::NotPlayable(_)))
    }

    fn play_details_file(&mut self) {
        if self.player.choose_details_file() {
            self.screen = Screen::Main;
        }
    }

    /// Scroll the file information view so row `top` is first, keeping the rows shown filled.
    fn scroll_details_to(&mut self, top: i32) {
        let last = screen::details_row_count(self).saturating_sub(layout::INFO_ROWS) as i32;
        self.player.details_top = top.clamp(0, last.max(0)) as usize;
    }

    /// Where the seek bar's knob is drawn, as a fraction of the file: under the finger while it
    /// slides along the bar, otherwise at the time played.
    pub(crate) fn seek_shown(&self) -> Option<f32> {
        if self.screen == Screen::Main && self.gesture.down.is_some() && self.gesture.moved {
            return Some(layout::seek_fraction(self.gesture.at.0));
        }
        let audio = self.player.current_audio()?;
        Some(if audio.frames == 0 { 0.0 } else { self.player.position() as f32 / audio.frames as f32 })
    }

    /// BAT PLAYBACK's player: the list of recordings and what plays. The host lists the card and
    /// feeds the chosen file's audio; see [`player::Request`].
    pub fn player(&self) -> &player::Player<'a> {
        &self.player
    }

    pub fn player_mut(&mut self) -> &mut player::Player<'a> {
        &mut self.player
    }

    /// Show the list of recordings, asking the host to read the card the first time.
    pub fn open_files(&mut self) {
        if matches!(self.player.scan(), player::Scan::NotStarted | player::Scan::Failed) {
            self.player.rescan();
        }
        if let Some(i) = self.player.current().and_then(|c| self.player.files().iter().position(|e| e.id == c.id)) {
            self.player.list.highlight = i;
            self.player.move_highlight(0, layout::LIST_ROWS);
        }
        self.screen = Screen::Files;
    }

    /// Show the folders at the top of the card, asking the host to list them again.
    fn open_folders(&mut self) {
        self.player.list_folders();
        self.screen = Screen::Folders;
    }

    /// List the folder at folder choice row `row`, and show the list of recordings.
    fn choose_folder(&mut self, row: usize) {
        if self.player.choose_folder(row) {
            self.screen = Screen::Files;
        }
    }

    /// The play button and PLAY: with no file chosen, the list.
    fn play_button(&mut self) {
        if self.player.transport() == player::Transport::NoFile {
            self.open_files();
        } else {
            self.player.play_pause();
        }
    }

    fn tune_to(&mut self, hz: f32) {
        if self.mode == Mode::Het {
            self.set_het_lo(hz);
        }
    }

    fn set_het_lo(&mut self, hz: f32) {
        let hz = libm::roundf(hz / HET_STEP_HZ) * HET_STEP_HZ;
        self.het.set_lo(hz.clamp(self.lowest_bat_call_hz(), HET_MAX_HZ));
    }

    fn apply_settings(&mut self) {
        self.fd.set_division(FD_DIVISIONS[self.fd_index]);
        self.te.set_factor(TE_FACTORS[self.te_index]);
        self.pitch.set_factor(PITCH_FACTORS[self.pitch_index]);
    }

    fn trigger_te(&mut self) {
        self.te.trigger();
        self.te_trigger = Some(self.samples);
    }

    pub fn te_status(&self) -> TeStatus {
        match self.te.state() {
            ExpanderState::Idle => TeStatus::Waiting,
            ExpanderState::Capturing => TeStatus::Capturing,
            ExpanderState::Playing { progress } => TeStatus::Playing { progress },
        }
    }

    /// Whether each ear gets its own block: HET, COMB, PITCH or 1:1, with Both chosen and two
    /// inputs on. With one input on, one chain runs, whatever is stored for Listen to.
    /// On the inputs both blocks carry that input. On the mix with Both chosen, the chain
    /// plays the average of the mix's two sides, so one mic panned to one side is heard in
    /// both ears. The app does not read the pans, so two inputs panned to one side stay in
    /// that ear.
    fn wants_stereo(&self) -> bool {
        (matches!(self.mode, Mode::Het | Mode::Comb | Mode::Pitch | Mode::Thru) || self.playback_slowing() > 1)
            && self.source() == MonitorSource::Both
            && self.inputs[1].is_some()
            && !self.mono_switch
    }

    /// Whether the last chunk gave each ear its own chain.
    pub fn is_stereo(&self) -> bool {
        self.stereo
    }

    /// Process a block of the two inputs into the headphone output. In stereo (see
    /// [`is_stereo`](Self::is_stereo)) `first` is heard in `out_l` and `second` in
    /// `out_r`; otherwise both outputs carry the same sound. All four slices must have
    /// the same length; any length works.
    ///
    /// In BAT PLAYBACK with TE chosen, the host plays the file slowed by
    /// [`playback_slowing`](Self::playback_slowing), so the input is already slowed: it is heard
    /// as it is, and every that-many-th sample (the file at its real speed) is analysed.
    pub fn process(&mut self, first: &[f32], second: &[f32], out_l: &mut [f32], out_r: &mut [f32]) {
        let n = first.len().min(second.len()).min(out_l.len()).min(out_r.len());
        if self.idle() {
            out_l[..n].fill(0.0);
            out_r[..n].fill(0.0);
            let seconds = n as f32 / self.sample_rate;
            for (meter, low_gain) in self.meters.iter_mut().zip(&mut self.low_gain_seen) {
                meter.update(0.0, seconds, core::mem::take(low_gain));
            }
            self.idle_frames = self.idle_frames.saturating_add(n as u32);
            return;
        }
        self.count_idle_frames();
        let slowing = self.playback_slowing() as usize;
        let mut start = 0;
        while start < n {
            let end = (start + CHUNK).min(n);
            let (first, second) = (&first[start..end], &second[start..end]);
            let (out_l, out_r) = (&mut out_l[start..end], &mut out_r[start..end]);
            if slowing > 1 {
                self.process_slowed_chunk(slowing, first, second, out_l, out_r);
            } else {
                self.take_input(first, second);
                self.make_output(first, second, out_l, out_r);
                self.count_samples(first.len());
            }
            start = end;
        }
    }

    /// How many times slower the host plays the file: TE's factor in BAT PLAYBACK with TE chosen,
    /// otherwise 1. See [`process`](Self::process).
    pub fn playback_slowing(&self) -> u32 {
        if self.input_kind == InputKind::Playback && self.mode == Mode::Te {
            TE_FACTORS[self.te_index] as u32
        } else {
            1
        }
    }

    /// A chunk of the file slowed `slowing` times: analyse every `slowing`-th sample, and play
    /// the chunk as it is.
    fn process_slowed_chunk(
        &mut self,
        slowing: usize,
        first: &[f32],
        second: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let mut real = [[0.0f32; CHUNK / 4 + 1]; 2];
        let mut kept = 0;
        let mut i = self.slowed_phase;
        while i < first.len() && kept < real[0].len() {
            real[0][kept] = first[i];
            real[1][kept] = second[i];
            kept += 1;
            i += slowing;
        }
        self.slowed_phase = i.saturating_sub(first.len());
        if kept > 0 {
            self.take_input(&real[0][..kept], &real[1][..kept]);
            self.count_samples(kept);
        }
        self.mix_mono(first, second);
        self.make_output(first, second, out_l, out_r);
    }

    /// Skip the analysis of the chunks passed from now on, or go back to
    /// analysing them. For a host that has fallen behind: the headphone output
    /// is unchanged and costs far less without the analysis, so the host can
    /// catch up without a gap in the sound.
    ///
    /// While skipping, no calls are detected, so time expansion does not trigger
    /// by itself (MARK still triggers it), and the waterfall shows grey columns.
    /// A call in progress when skipping starts is reported when analysis restarts,
    /// at the length it had reached, or carries on if the sound is still there.
    /// Analysis restarts with a new window, and the detector keeps the background
    /// levels it had learned.
    pub fn set_skip_analysis(&mut self, skip: bool) {
        self.skip_analysis = skip;
    }

    /// What [`set_skip_analysis`](Self::set_skip_analysis) was last given.
    pub fn skips_analysis(&self) -> bool {
        self.skip_analysis
    }

    /// Chunks of 256 samples (1.33 ms at 192 kHz) that the host has chosen not to have
    /// analysed since the start. The chime test's stop to the analysis does not count.
    pub fn skipped_chunks(&self) -> u32 {
        self.skipped_chunks
    }

    /// `frames` of input were lost before the next block passed to
    /// [`process`](Self::process), or with 0 the next block does not follow on
    /// from the last for some other reason, such as a pause. Times carry on as if
    /// the frames had been heard, and the analysis restarts, so the jump does not
    /// show as a click on the waterfall or a false call. After lost frames the
    /// sound passed to the listening modes also has no step at the join. With 0, the
    /// host's output is taken to start again from silence.
    pub fn input_lost(&mut self, frames: u32) {
        self.input_gap = true;
        self.lost_frames = self.lost_frames.saturating_add(frames);
        self.slowed_phase = 0;
        self.samples += frames as u64;
        if self.recording {
            self.recorded_samples += frames as u64;
        }
        if frames > 0 {
            self.join_left = JOIN_FADE_SAMPLES;
            self.chime.input_jumped(self.samples);
        } else {
            // The host paused, so the CPU test's row has a hole in it.
            if self.cpu_test.running {
                self.stop_cpu_test();
            }
            // If the number of chains changes next, its fade has to start from what is
            // heard, which is silence and not the last sample from before the pause.
            self.last_out = [0.0; 2];
            // The time since a chime started can no longer be counted, and the decoders'
            // input has a jump in it.
            if self.screen == Screen::ChimeTest {
                self.chime.restart(&mut self.bufs.chime, self.sample_rate as u32);
            }
        }
    }

    /// The meters, the decoders and the analysis, for a chunk of the inputs at their real speed.
    /// Leaves the chunk's mono mix in `mono`.
    fn take_input(&mut self, first: &[f32], second: &[f32]) {
        let len = first.len();
        let chunk_s = len as f32 / self.sample_rate;
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.stages.start();
        self.meters[0].update(peak(first), chunk_s, core::mem::take(&mut self.low_gain_seen[0]));
        self.meters[1].update(peak(second), chunk_s, core::mem::take(&mut self.low_gain_seen[1]));
        self.remote.add_noise(first);
        self.stages.lap(Stage::Input);

        if self.screen == Screen::ChimeTest {
            let channels = self.chime_channels();
            self.chime.listen(&mut self.bufs.chime, [first, second], channels, self.samples);
        } else if self.remote.wants_decoders(self.samples) {
            let channels = self.chime_channels();
            self.remote.listen(&mut self.bufs.chime, [first, second], channels, self.samples);
        } else {
            self.remote.sleep_if_done(self.samples);
        }
        self.collect_phone_readings();
        self.stages.lap(Stage::Decoders);

        self.mix_mono(first, second);

        self.stages.lap(Stage::Input);
        self.detected = false;
        self.analyse(len);

        // Trigger time expansion on a marked detection. For a bat call that
        // is when it is confirmed, just after the call (the second of a
        // train), within the 50 ms the expander keeps from before its trigger.
        // A file playing slowed is expanded already.
        if self.detected && self.live_te() {
            self.trigger_te();
        }
        self.stages.lap(Stage::Analysis);
    }

    /// The chunk's mono mix of the inputs, into `mono`, as Listen to chooses.
    fn mix_mono(&mut self, first: &[f32], second: &[f32]) {
        let source = self.source();
        let mono = &mut self.mono[..first.len()];
        for ((m, &a), &b) in mono.iter_mut().zip(first).zip(second) {
            *m = match source {
                MonitorSource::First => a,
                MonitorSource::Second => b,
                MonitorSource::Both => 0.5 * (a + b),
            };
        }
    }

    /// Whether TE is chosen and its expander waits for a call: not while a file plays slowed.
    fn live_te(&self) -> bool {
        self.mode == Mode::Te && self.playback_slowing() == 1 && matches!(self.te.state(), ExpanderState::Idle)
    }

    fn count_samples(&mut self, len: usize) {
        self.samples += len as u64;
        if self.recording {
            self.recorded_samples += len as u64;
        }
    }

    /// The headphone output for a chunk of the inputs, whose mono mix is in `mono`.
    fn make_output(&mut self, first: &[f32], second: &[f32], out_l: &mut [f32], out_r: &mut [f32]) {
        let len = first.len();
        let muted = self.muted_for_take() || self.speaker_muted();
        if muted && self.listen_gain == 0.0 {
            // Silent for the take: no listening mode, time expansion or Auto volume runs. A phone
            // remote beep is used up silently, so it does not play late when the take ends.
            if self.remote.beeping() {
                self.remote.add_beep(out_l, out_r);
            }
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.modes_skipped = true;
            self.last_mono = self.mono[len - 1];
            self.last_ears = [first[len - 1], second[len - 1]];
            self.last_out = [0.0; 2];
            self.stages.lap(Stage::Input);
            self.stages.lap(Stage::Output);
            return;
        }
        if self.modes_skipped {
            // The take has ended: the modes start from silence, under the fade in.
            self.modes_skipped = false;
            self.reset_mode();
            self.level.sound_changed();
        }
        let analysis_runs = self.analysis_runs();
        let stereo = self.wants_stereo();
        if stereo && !self.stereo {
            // The second filter still holds whatever it held when stereo last stopped.
            match self.mode {
                Mode::Het => self.het.copy_filter_to_second_channel(),
                Mode::Comb => self.comb.copy_filter_to_second_channel(),
                // The left shifter carries on. The right ear holds sound from when stereo
                // last stopped, so it starts from silence, under the switch fade, in step
                // with the left.
                Mode::Pitch => self.pitch.start_stereo(&mut self.bufs.pitch_right),
                _ => {}
            }
        }

        // After lost input, start the sound from where it stopped, so the join has
        // no step. The offset fades to nothing over JOIN_FADE_SAMPLES. This comes
        // before the listening modes and the time expansion recording, because a
        // step in the input would pass through their mixers and filters as a click
        // that no change to their output could remove. The analysis has already
        // restarted, so it does not need this.
        let mono = &mut self.mono[..len];
        if self.join_left == JOIN_FADE_SAMPLES {
            self.join_step = self.last_mono - mono[0];
            self.join_step_ears = [self.last_ears[0] - first[0], self.last_ears[1] - second[0]];
            let filter_heard_left = self.stereo && !stereo && matches!(self.mode, Mode::Het | Mode::Comb);
            self.join_step_filter = if filter_heard_left { self.last_ears[0] - self.last_mono } else { 0.0 };
        }
        let join_left = self.join_left;
        add_fading_step(mono, self.join_step, join_left);
        self.join_left = join_left.saturating_sub(len as u32);
        self.last_mono = mono[len - 1];
        self.stages.lap(Stage::Input);
        let mono = &self.mono[..len];
        let slowed = self.playback_slowing() > 1;
        if !slowed {
            self.te.process(mono, &mut self.te_out[..len]);
        }
        self.stages.lap(Stage::TeRecord);
        if stereo {
            // The two inputs go straight to the modes, except in a chunk with a join fade.
            let (left, right) = if join_left > 0 {
                let (left, right) = (&mut self.out[..len], &mut self.te_out[..len]);
                left.copy_from_slice(first);
                right.copy_from_slice(second);
                add_fading_step(left, self.join_step_ears[0], join_left);
                add_fading_step(right, self.join_step_ears[1], join_left);
                (&*left, &*right)
            } else {
                (first, second)
            };
            self.last_ears = [left[len - 1], right[len - 1]];
            match self.mode {
                Mode::Het => self.het.process_stereo(left, right, out_l, out_r),
                Mode::Comb => self.comb.process_stereo(left, right, out_l, out_r),
                Mode::Pitch => self.pitch.process_stereo(&mut self.bufs.pitch_right, left, right, out_l, out_r),
                _ => {
                    out_l.copy_from_slice(left);
                    out_r.copy_from_slice(right);
                }
            }
            self.stages.lap(Stage::Mode);
            self.level.apply_stereo(out_l, out_r, self.mode, analysis_runs);
            self.stages.lap(Stage::Volume);
        } else {
            // The time expansion recording has had its copy, so this does not reach it.
            if join_left > 0 && self.join_step_filter != 0.0 {
                add_fading_step(&mut self.mono[..len], self.join_step_filter, join_left);
            }
            let mono = &self.mono[..len];
            let out = &mut self.out[..len];
            match self.mode {
                Mode::Het => self.het.process(mono, out),
                Mode::Comb => self.comb.process(mono, out),
                Mode::Fd => self.fd.process(mono, out),
                Mode::Te if !slowed => out.copy_from_slice(&self.te_out[..len]),
                Mode::Te => out.copy_from_slice(mono),
                Mode::Pitch => self.pitch.process(mono, out),
                Mode::Thru => out.copy_from_slice(mono),
            }
            self.stages.lap(Stage::Mode);
            self.level.apply(out, self.mode, analysis_runs);
            self.stages.lap(Stage::Volume);
            out_l.copy_from_slice(out);
            out_r.copy_from_slice(out);
            self.last_ears = [mono[len - 1]; 2];
        }

        // After a change between one chain and two, each ear starts from where it was.
        // This has to come after the modes, because the ears may have been hearing
        // different filters. Nothing was heard before the first chunk.
        if stereo != self.stereo {
            self.stereo = stereo;
            if self.samples > 0 {
                self.switch_step = [self.last_out[0] - out_l[0], self.last_out[1] - out_r[0]];
                self.switch_left = JOIN_FADE_SAMPLES;
            }
        }
        add_fading_step(out_l, self.switch_step[0], self.switch_left);
        add_fading_step(out_r, self.switch_step[1], self.switch_left);
        self.switch_left = self.switch_left.saturating_sub(len as u32);
        if self.remote.beeping() {
            self.remote.add_beep(out_l, out_r);
        }
        let target = if muted { 0.0 } else { 1.0 };
        if self.listen_gain != target || target != 1.0 {
            let step = if muted { -1.0 / MUTE_FADE_SAMPLES } else { 1.0 / MUTE_FADE_SAMPLES };
            let mut gain = self.listen_gain;
            for (l, r) in out_l.iter_mut().zip(out_r.iter_mut()) {
                gain = (gain + step).clamp(0.0, 1.0);
                *l *= gain;
                *r *= gain;
            }
            self.listen_gain = gain;
        }
        self.last_out = [out_l[len - 1], out_r[len - 1]];
        self.stages.lap(Stage::Output);
    }

    /// Feed the mono chunk to the spectrum analyzer, and each finished column
    /// to the detector, the waterfall and the snapshot history. When the chunk
    /// is skipped or input was lost, restart the analysis instead.
    fn analyse(&mut self, len: usize) {
        let Self {
            analyzer,
            detector,
            classifier,
            marked,
            detected,
            mono,
            samples,
            calls,
            last_call,
            last_call_since,
            bufs,
            snapshot,
            wf_next,
            wf_column,
            bin_max,
            bin_row,
            bin_floor,
            row_floor,
            row_floor_set,
            display_offset_db,
            display_range_db,
            display_per_row,
            history_next,
            snapshot_hz,
            sample_rate,
            skip_analysis,
            screen,
            skipped_chunks,
            input_gap,
            lost_frames,
            level: auto_level,
            remote,
            history_centre,
            ..
        } = self;
        let CachedBuffers { wf, history, .. } = &mut **bufs;
        let column_len = ((*sample_rate * WF_COLUMN_MS * 0.001) as u64).max(1);
        let bin_hz = *sample_rate / FFT_N as f32;
        let scale = 255.0 / *display_range_db;

        // Only the kinds of detection chosen on the settings screen (bat calls
        // by default) are marked, shown and trigger time expansion; see
        // bat_dsp::classify for the kinds.
        let mut mark = |event: &CallEvent, history: &[u8; HISTORY * BINS], centres: &[u64; HISTORY]| {
            let verdict = classifier.classify(event);
            // In Bats only, a marked detection opens the headphones. So does a single
            // that is strong enough to make a train with any similar call after it,
            // which saves waiting for that call. A single has passed every other check,
            // including the lowest bat frequency. Weaker singles do not open them: see
            // the figures at `GATE_HOLD_S` in level.rs.
            let strong_single = verdict.kind == CallKind::Single
                && event.peak_db_above_floor >= DEFAULT_TRAIN_MIN_DB
                && *marked & kind_bit(CallKind::Bat) != 0;
            if strong_single || *marked & kind_bit(verdict.kind) != 0 {
                auto_level.call_detected(verdict.kind == CallKind::Bat);
            }
            if *marked & kind_bit(verdict.kind) != 0 {
                if let Some(first) = verdict.earlier {
                    calls.push((first.start_sample, CallKind::Bat));
                }
                calls.push((event.start_sample, verdict.kind));
                *last_call = Some((*event, verdict.kind));
                *last_call_since = classifier.tone_start().unwrap_or(event.start_sample);
                *snapshot_hz = build_snapshot(event, *sample_rate, history, centres, snapshot);
                *detected = true;
            }
        };

        // Move the waterfall on to display column `to`: write the column being
        // filled, then one column marked as not analysed for each display
        // column that had no spectrum at all, so times stay true on screen.
        // With `hold_floor`, the column being filled may hold a call, so the
        // background levels do not follow it.
        let mut advance = |to: u64, hold_floor: bool, bin_max: &mut [f32; BINS], bin_floor: &mut [f32; BINS]| {
            if to <= *wf_column {
                return;
            }
            let base = *wf_next * WF_H;
            let column = &mut wf[base..base + WF_H];
            if bin_max[0] > f32::MIN {
                // The loudest level per pixel over the display column. Each
                // pixel takes the loudest of its bins, so taking the pixels once
                // from the loudest level of each bin gives the same result as
                // taking them from every spectrum column.
                let mut pixels = [0.0f32; WF_H];
                let loudest = Column { centre_sample: 0, bin_hz, db: &bin_max[..] };
                loudest.to_pixels(VIEW_HI_HZ, VIEW_LO_HZ, &mut pixels);
                // Follow each row's background, only while no call is in
                // progress. Digital silence stops at MIN_FLOOR_DB.
                if !hold_floor {
                    let rate = if *row_floor_set { 0.02 } else { 1.0 };
                    for (f, &a) in row_floor.iter_mut().zip(&pixels) {
                        *f = (*f + rate * (a - *f)).max(MIN_FLOOR_DB);
                    }
                    *row_floor_set = true;
                }
                let floors = display_floors(row_floor, *display_per_row, *display_offset_db);
                for ((dst, &db), &floor) in column.iter_mut().zip(&pixels).zip(&floors) {
                    *dst = level(db, floor, scale).min(WF_NO_DATA - 1);
                }
                for (f, &row) in bin_floor.iter_mut().zip(bin_row.iter()) {
                    *f = floors[row as usize];
                }
            } else {
                column.fill(WF_NO_DATA);
            }
            *wf_next = (*wf_next + 1) % WF_W;
            // Past a whole screen of missed columns, more would change nothing.
            for _ in 1..(to - *wf_column).min(WF_W as u64) {
                let base = *wf_next * WF_H;
                wf[base..base + WF_H].fill(WF_NO_DATA);
                *wf_next = (*wf_next + 1) % WF_W;
            }
            *wf_column = to;
            bin_max.fill(f32::MIN);
        };

        let skip = *skip_analysis || *screen == Screen::ChimeTest;
        if skip || *input_gap {
            *input_gap = false;
            // The analysis stays stopped for as long as the chime test is open, so a call in
            // progress ends now, and not when the user goes back.
            let ended = if *screen == Screen::ChimeTest { detector.flush() } else { None };
            // No later column may span the jump.
            if let Some(event) = ended.or(detector.gap()) {
                mark(&event, history, history_centre);
            }
            let skipped = if skip { len as u64 } else { 0 };
            analyzer.skip(core::mem::take(lost_frames) as u64 + skipped);
        }
        if skip {
            if *skip_analysis {
                *skipped_chunks = skipped_chunks.wrapping_add(1);
            }
            // Keep the waterfall moving, so old columns do not stay at "now". A
            // column cut short by the skip may have held a call that has just
            // been ended, so it does not count as background.
            let newest = (*samples + len as u64).saturating_sub(FFT_N as u64 / 2) / column_len;
            advance(newest, true, bin_max, bin_floor);
            return;
        }

        // Also while the decoders run: the phone's second tone has to keep them running if its
        // first chime was not read.
        let looks_for_tone = remote.enabled();
        analyzer.push(&mono[..len], |col: &Column<'_>| {
            if looks_for_tone {
                remote.column(col.db);
            }
            if let Some(event) = detector.process(col) {
                mark(&event, history, history_centre);
            }
            advance(col.centre_sample / column_len, detector.is_active(), bin_max, bin_floor);
            for (m, &db) in bin_max.iter_mut().zip(col.db) {
                *m = m.max(db);
            }

            // Snapshot history: every bin, against the floor of the waterfall
            // row at that bin's frequency.
            let base = *history_next * BINS;
            for ((dst, &db), &floor) in history[base..base + BINS].iter_mut().zip(col.db).zip(bin_floor.iter()) {
                *dst = level(db, floor, scale);
            }
            history_centre[*history_next] = col.centre_sample;
            *history_next = (*history_next + 1) % HISTORY;
        });
    }

    /// Recorded length of the current or last recording, in seconds.
    pub fn recorded_seconds(&self) -> u64 {
        (self.recorded_samples as f32 / self.sample_rate) as u64
    }

    /// Draw the whole screen.
    pub fn render(&self, fb: &mut Rgb565Buffer<'_>) {
        screen::draw(self, fb);
    }

    /// Waterfall contrast. A level `offset_db` above the background shows as
    /// black, and `range_db` above that as the brightest colour. With
    /// `per_row`, each frequency row has its own background, so a band that
    /// is noisier than the rest (low frequencies, a steady hum) shows as dark
    /// as the quiet bands.
    pub fn set_display(&mut self, offset_db: f32, range_db: f32, per_row: bool) {
        self.display_offset_db = offset_db;
        self.display_range_db = range_db.max(1.0);
        self.display_per_row = per_row;
        let floors = display_floors(&self.row_floor, per_row, offset_db);
        for (f, &row) in self.bin_floor.iter_mut().zip(&self.bin_row) {
            *f = floors[row as usize];
        }
    }

    /// Whether a tap at (x, y) would do something: the menu button, a mode
    /// button, the waterfall in HET (where a tap tunes), or a
    /// control on the settings screen.
    pub fn is_tappable(&self, x: i32, y: i32) -> bool {
        if self.cpu_test.running {
            return true;
        }
        let p = embedded_graphics::prelude::Point::new(x, y);
        match self.screen {
            Screen::ChimeTest => {
                return layout::CLOCK_BACK.contains(p) || (self.phone.is_some() && layout::CLOCK_SET.contains(p));
            }
            Screen::CpuTest => {
                return layout::CPU_TEST_BACK.contains(p)
                    || layout::CPU_TEST_START.contains(p)
                    || (self.cpu_test.both_passes() && layout::CPU_TEST_PASS_TABS.iter().any(|tab| tab.contains(p)))
                    || layout::CPU_TEST_CALLS.contains(p)
                    || (self.stages.running() && layout::CPU_TEST_VIEW.contains(p));
            }
            _ => {}
        }
        if self.screen == Screen::Settings {
            let pages = self.settings_pages().count();
            if (0..pages).any(|i| layout::tab(i, pages).contains(p)) {
                return true;
            }
            let page_button = match self.settings_page() {
                SettingsPage::Sound | SettingsPage::Detect => false,
                SettingsPage::Record => {
                    self.guano_available && layout::panel_switch_row(layout::RECORD_GUANO).contains(p)
                }
                SettingsPage::Phone => {
                    (self.remote.available && layout::panel_switch_row(layout::PHONE_REMOTE).contains(p))
                        || layout::phone_time(self.remote.available).contains(p)
                        || (self.code_prompt_shown() && layout::qr_card(true).contains(p))
                }
                SettingsPage::Tests => self.debug_available && layout::TESTS_CPU_TEST.contains(p),
            };
            return page_button
                || match layout::settings_hit(x, y, self.page_settings(), self.shows(Setting::Mono)) {
                    Some(layout::SettingsHit::Minus(setting) | layout::SettingsHit::Plus(setting)) => {
                        setting != Setting::ListenTo || self.listen_has_choices()
                    }
                    hit => hit.is_some(),
                };
        }
        layout::MENU.contains(embedded_graphics::prelude::Point::new(x, y))
            || layout::mode_button_at(x, y, self.modes).is_some()
            || (self.is_tuned() && layout::waterfall_freq_at(x, y).is_some())
    }

    /// Seconds of time-expansion playback still to come, while playing.
    pub fn te_seconds_left(&self) -> f32 {
        match self.te.state() {
            ExpanderState::Playing { progress } => (1.0 - progress) * self.te.playback_len() as f32 / self.sample_rate,
            _ => 0.0,
        }
    }
}

/// Add `step` to the start of `x`, fading to nothing, with `left` samples of a fade
/// over JOIN_FADE_SAMPLES still to come. Inlined so that it stays in ITCM on the X8.
#[inline(always)]
fn add_fading_step(x: &mut [f32], step: f32, mut left: u32) {
    for v in x.iter_mut().take(left as usize) {
        *v += step * left as f32 / JOIN_FADE_SAMPLES as f32;
        left -= 1;
    }
}

/// Map a level in dB to 0..=255 for the colour map. `scale` is 255 divided by
/// the range in dB.
#[inline]
fn level(db: f32, floor_db: f32, scale: f32) -> u8 {
    ((db - floor_db) * scale).clamp(0.0, 255.0) as u8
}

/// The level shown as black for each waterfall row: the row's own background,
/// or the average background of all rows, plus the offset.
fn display_floors(row_floor: &[f32; WF_H], per_row: bool, offset_db: f32) -> [f32; WF_H] {
    if per_row {
        row_floor.map(|f| f + offset_db)
    } else {
        let mean = row_floor.iter().sum::<f32>() / WF_H as f32;
        [mean + offset_db; WF_H]
    }
}

/// Draw the call in `event` from the history into `snapshot`: the call's
/// time plus `SNAP_MARGIN_MS` either side across, its frequency range plus
/// `SNAP_FREQ_MARGIN_HZ` either side up, interpolated between columns and
/// bins. Returns the frequency range shown, low and high.
fn build_snapshot(
    event: &CallEvent,
    sample_rate: f32,
    history: &[u8; HISTORY * BINS],
    centres: &[u64; HISTORY],
    snapshot: &mut Snapshot,
) -> (f32, f32) {
    let margin = (SNAP_MARGIN_MS * 0.001 * sample_rate) as u64;
    let from = event.start_sample.saturating_sub(margin);
    let to = event.end_sample + margin;
    // History slots in time order that fall in the window.
    let mut order: [usize; HISTORY] = core::array::from_fn(|i| i);
    // An insertion sort: `sort_unstable_by_key` is 6.5 KB of code in the X8 patch. The slots are
    // a ring written in time order, so this moves at most HISTORY squared / 4 entries, once for
    // each marked call.
    for at in 1..HISTORY {
        let slot = order[at];
        let mut to = at;
        while to > 0 && centres[order[to - 1]] > centres[slot] {
            order[to] = order[to - 1];
            to -= 1;
        }
        order[to] = slot;
    }
    let mut slots = [0usize; HISTORY];
    let mut count = 0;
    for &i in &order {
        if centres[i] >= from && centres[i] <= to {
            slots[count] = i;
            count += 1;
        }
    }

    let mut lo = event.min_freq_hz - SNAP_FREQ_MARGIN_HZ;
    let mut hi = event.max_freq_hz + SNAP_FREQ_MARGIN_HZ;
    if hi - lo < SNAP_MIN_SPAN_HZ {
        let centre = 0.5 * (lo + hi);
        lo = centre - 0.5 * SNAP_MIN_SPAN_HZ;
        hi = centre + 0.5 * SNAP_MIN_SPAN_HZ;
    }
    if lo < VIEW_LO_HZ {
        hi += VIEW_LO_HZ - lo;
        lo = VIEW_LO_HZ;
    }
    if hi > VIEW_HI_HZ {
        lo = (lo - (hi - VIEW_HI_HZ)).max(VIEW_LO_HZ);
        hi = VIEW_HI_HZ;
    }
    if count == 0 {
        snapshot.fill(0);
        return (lo, hi);
    }

    let bin_hz = sample_rate / FFT_N as f32;
    let at = |slot: usize, bin: f32| -> f32 {
        let b0 = (bin as usize).min(BINS - 1);
        let b1 = (b0 + 1).min(BINS - 1);
        let t = bin - b0 as f32;
        let row = &history[slot * BINS..(slot + 1) * BINS];
        row[b0] as f32 * (1.0 - t) + row[b1] as f32 * t
    };
    for x in 0..SNAP_W {
        let pos = if count > 1 { x as f32 * (count - 1) as f32 / (SNAP_W - 1) as f32 } else { 0.0 };
        let i0 = (pos as usize).min(count - 1);
        let i1 = (i0 + 1).min(count - 1);
        let tx = pos - i0 as f32;
        for y in 0..SNAP_H {
            let hz = hi - y as f32 * (hi - lo) / (SNAP_H - 1) as f32;
            let bin = (hz / bin_hz).max(0.0);
            let v = at(slots[i0], bin) * (1.0 - tx) + at(slots[i1], bin) * tx;
            snapshot[x * SNAP_H + y] = v as u8;
        }
    }
    (lo, hi)
}

/// Writes text into a byte slice, keeping as much as fits.
struct SliceWriter<'a> {
    out: &'a mut [u8],
    len: usize,
}

impl core::fmt::Write for SliceWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.out.len() - self.len;
        let n = s.len().min(room);
        self.out[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        if n < s.len() { Err(core::fmt::Error) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests;
