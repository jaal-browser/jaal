//! Setup's music and sound effects, synthesized as the design's Web Audio
//! code makes them (2026-12-04-onboarding-a.html › audio): "Glass", sine
//! and triangle pads in D major, eight chords of eight seconds with a bell
//! arpeggio and a soft pulse, through a low-pass, an echo and a reverb; and
//! the effects (hover blip, select chime, step breath and bell, a bell per
//! finished import kind, the done bells and the finish arpeggio).
//!
//! No audio files: a [`Mixer`] renders samples on cpal's output thread.
//! Under --jaal-background (jaal's checks, while someone uses the laptop) or
//! --mute-audio nothing is opened or played at all.

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The design's starting volume, out of 1.
pub const START_VOLUME: f32 = 0.35;

/// The effects, named as the design's `SFX`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sfx {
    Hover,
    /// A pick: a high chime, lower when something is turned off.
    Select(bool),
    /// A step change: forward rises, back falls.
    Step(i8),
    /// The nth import kind finished: a bell a step higher each time.
    Kind(usize),
    Done,
    Finish,
    /// One of the welcome mark's four dots appearing.
    Dot(usize),
}

/// Whether this process may make sound at all.
pub fn allowed(args: &[String]) -> bool {
    !args
        .iter()
        .any(|arg| arg == "--jaal-background" || arg == "--mute-audio")
        && std::env::var("JAAL_UI_SOUND").as_deref() != Ok("off")
}

/// A handle the setup window holds. Cloning shares the same output.
#[derive(Clone, Default)]
pub struct Sound {
    shared: Option<Arc<Owner>>,
}

/// The window's hold on the output: when the last handle goes, the output
/// closes even if nobody said so, so a window that never opened or a flow
/// that ended early can't keep the device for the rest of the session.
struct Owner(Arc<Shared>);

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.closing.store(true, Ordering::SeqCst);
    }
}

struct Shared {
    mixer: Mutex<Mixer>,
    /// Set when the window is gone: the output closes once the music has
    /// faded out and the last bell rang.
    closing: AtomicBool,
    /// The device failed (unplugged, say): cpal stops asking for samples,
    /// so the music would never be heard fading out.
    failed: AtomicBool,
}

impl Sound {
    /// Silent: no device is opened.
    pub fn off() -> Self {
        Sound { shared: None }
    }

    /// Opens the default output on its own thread, or stays silent when
    /// this process may not make sound or there is no device.
    pub fn start(args: &[String]) -> Self {
        if !allowed(args) {
            crate::log("ui: setup sound is off (background or muted)");
            return Sound::off();
        }
        let shared = Arc::new(Shared {
            mixer: Mutex::new(Mixer::new(48_000.)),
            closing: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        });
        let thread_shared = shared.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("jaal-setup-sound".into())
            .spawn(move || output_thread(thread_shared, ready_tx));
        if spawned.is_err() {
            return Sound::off();
        }
        // This runs on the browser's UI thread before setup shows, so it
        // waits only briefly: a device that is slow to wake (a Bluetooth
        // headset) starts playing when it is ready.
        match ready_rx.recv_timeout(std::time::Duration::from_millis(300)) {
            Ok(false) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                crate::log("ui: setup sound has no output device");
                Sound::off()
            }
            Ok(true) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Sound {
                shared: Some(Arc::new(Owner(shared))),
            },
        }
    }

    pub fn is_on(&self) -> bool {
        self.shared.is_some()
    }

    fn with(&self, f: impl FnOnce(&mut Mixer)) {
        if let Some(owner) = &self.shared
            && let Ok(mut mixer) = owner.0.mixer.lock()
        {
            f(&mut mixer);
        }
    }

    pub fn play(&self, sfx: Sfx) {
        self.with(|mixer| mixer.sfx(sfx));
    }

    pub fn start_music(&self) {
        self.with(Mixer::start_bed);
    }

    pub fn fade_music(&self, seconds: f32) {
        self.with(|mixer| mixer.stop_bed(seconds));
    }

    pub fn set_muted(&self, muted: bool) {
        self.with(|mixer| mixer.muted = muted);
    }

    /// Lets the output close by itself once everything has rung out.
    pub fn close_when_quiet(&self) {
        if let Some(owner) = &self.shared {
            owner.0.closing.store(true, Ordering::SeqCst);
        }
    }
}

fn output_thread(shared: Arc<Shared>, ready: std::sync::mpsc::Sender<bool>) {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        let _ = ready.send(false);
        return;
    };
    let Ok(supported) = device.default_output_config() else {
        let _ = ready.send(false);
        return;
    };
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    if let Ok(mut mixer) = shared.mixer.lock() {
        *mixer = Mixer::new(config.sample_rate as f32);
    }
    let render = {
        let shared = shared.clone();
        move |out: &mut [f32]| {
            let frames = out.len() / channels.max(1);
            match shared.mixer.lock() {
                Ok(mut mixer) => mixer.render(out, channels, frames),
                Err(_) => out.fill(0.),
            }
        }
    };
    let error = {
        let shared = shared.clone();
        move |error| {
            crate::log(&format!("ui: setup sound: {error}"));
            shared.failed.store(true, Ordering::SeqCst);
        }
    };
    let stream = match format {
        cpal::SampleFormat::F32 => {
            device.build_output_stream(config, move |out: &mut [f32], _| render(out), error, None)
        }
        cpal::SampleFormat::I16 => {
            let mut buffer = Vec::new();
            device.build_output_stream(
                config,
                move |out: &mut [i16], _| {
                    buffer.resize(out.len(), 0.);
                    render(&mut buffer);
                    for (sample, value) in out.iter_mut().zip(&buffer) {
                        *sample = (value.clamp(-1., 1.) * i16::MAX as f32) as i16;
                    }
                },
                error,
                None,
            )
        }
        other => {
            crate::log(&format!("ui: setup sound: no support for {other:?} output"));
            let _ = ready.send(false);
            return;
        }
    };
    let Ok(stream) = stream else {
        let _ = ready.send(false);
        return;
    };
    if stream.play().is_err() {
        let _ = ready.send(false);
        return;
    }
    let _ = ready.send(true);
    // The longest fade and last bell ring out well within this.
    const RING_OUT: std::time::Duration = std::time::Duration::from_secs(10);
    let mut closing_since = None;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if shared.failed.load(Ordering::SeqCst) {
            break;
        }
        if !shared.closing.load(Ordering::SeqCst) {
            continue;
        }
        let since = *closing_since.get_or_insert_with(std::time::Instant::now);
        let quiet = shared
            .mixer
            .lock()
            .map(|mixer| mixer.is_quiet())
            .unwrap_or(true);
        if quiet || since.elapsed() > RING_OUT {
            break;
        }
    }
    drop(stream);
}

// ---------------------------------------------------------------- synthesis

fn mtof(note: f32) -> f32 {
    440. * 2f32.powf((note - 69.) / 12.)
}

const FLOOR: f32 = 0.0001;

#[derive(Clone, Copy, PartialEq)]
enum Wave {
    Sine,
    Triangle,
    /// Band-passed noise sweeping from one frequency to another.
    Noise {
        to: f32,
        q: f32,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Bus {
    Sfx,
    /// The pads, through the bed's low-pass.
    Pad,
    /// Straight into the bed.
    Bed,
    /// The bed's echo.
    Echo,
}

struct Voice {
    wave: Wave,
    freq: f32,
    phase: f32,
    start: u64,
    attack: f32,
    hold: f32,
    decay: f32,
    peak: f32,
    left: f32,
    right: f32,
    send: f32,
    bus: Bus,
    filter: Biquad,
}

/// What the design's `tone()` takes.
struct Tone {
    freq: f32,
    wave: Wave,
    at: f32,
    attack: f32,
    hold: f32,
    decay: f32,
    peak: f32,
    pan: f32,
    send: f32,
    detune: f32,
    bus: Bus,
}

impl Default for Tone {
    fn default() -> Self {
        Tone {
            freq: 440.,
            wave: Wave::Sine,
            at: 0.,
            attack: 0.005,
            hold: 0.,
            decay: 0.5,
            peak: 0.1,
            pan: 0.,
            send: 0.,
            detune: 0.,
            bus: Bus::Sfx,
        }
    }
}

impl Voice {
    fn envelope(&self, t: f32) -> Option<f32> {
        if t < 0. {
            return Some(0.);
        }
        if t < self.attack {
            return Some(FLOOR + (self.peak - FLOOR) * t / self.attack);
        }
        let t = t - self.attack;
        if t < self.hold {
            return Some(self.peak);
        }
        let t = t - self.hold;
        if t < self.decay {
            return Some(self.peak * (FLOOR / self.peak).powf(t / self.decay));
        }
        None
    }
}

/// RBJ's biquads.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn set(&mut self, bandpass: bool, freq: f32, q: f32, rate: f32) {
        let w = 2. * PI * (freq / rate).min(0.49);
        let alpha = w.sin() / (2. * q);
        let cos = w.cos();
        let a0 = 1. + alpha;
        let (b0, b1, b2) = if bandpass {
            (alpha, 0., -alpha)
        } else {
            ((1. - cos) / 2., 1. - cos, (1. - cos) / 2.)
        };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = -2. * cos / a0;
        self.a2 = (1. - alpha) / a0;
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Freeverb's combs and all-passes, for the design's 3.4 s convolution
/// tail.
struct Reverb {
    combs: Vec<(Vec<f32>, usize, f32)>,
    passes: Vec<(Vec<f32>, usize)>,
}

impl Reverb {
    fn new(rate: f32, spread: usize) -> Self {
        let scale = rate / 44_100.;
        let comb = |n: usize| (vec![0.; ((n + spread) as f32 * scale) as usize], 0, 0.);
        let pass = |n: usize| (vec![0.; ((n + spread) as f32 * scale) as usize], 0);
        Reverb {
            combs: [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617]
                .into_iter()
                .map(comb)
                .collect(),
            passes: [556, 441, 341, 225].into_iter().map(pass).collect(),
        }
    }

    fn run(&mut self, input: f32) -> f32 {
        const FEEDBACK: f32 = 0.86;
        const DAMP: f32 = 0.3;
        let mut out = 0.;
        for (buffer, index, store) in &mut self.combs {
            let y = buffer[*index];
            *store = y * (1. - DAMP) + *store * DAMP;
            buffer[*index] = input + *store * FEEDBACK;
            *index = (*index + 1) % buffer.len();
            out += y;
        }
        for (buffer, index) in &mut self.passes {
            let y = buffer[*index];
            buffer[*index] = out + y * 0.5;
            *index = (*index + 1) % buffer.len();
            out = y - out;
        }
        out
    }
}

/// The music's state: the design's `BED`.
struct Bed {
    next: u64,
    beat: u32,
    rand: u32,
    chord: usize,
}

const CHORDS: [[f32; 5]; 8] = [
    [50., 57., 61., 64., 66.],
    [47., 54., 57., 62., 64.],
    [43., 50., 54., 57., 61.],
    [45., 52., 59., 62., 66.],
    [42., 49., 52., 57., 61.],
    [43., 50., 54., 59., 62.],
    [40., 47., 50., 54., 59.],
    [45., 50., 52., 57., 59.],
];
const BED_LEVEL: f32 = 0.5;
const HOVER_PEAK: f32 = 0.014;
const BED_SEND: f32 = 0.55;

/// How the bed's level moves: up over 3.5 s when it starts, down with a
/// time constant when it stops.
#[derive(Clone, Copy)]
enum Level {
    Rise { from: u64, length: f32 },
    Fall { from: f32, tau: f32, since: u64 },
    Off,
}

pub struct Mixer {
    rate: f32,
    time: u64,
    voices: Vec<Voice>,
    bed: Option<Bed>,
    level: Level,
    lowpass: [Biquad; 2],
    echo: [Vec<f32>; 2],
    echo_at: usize,
    reverb: [Reverb; 2],
    pub muted: bool,
    pub volume: f32,
    gain: f32,
    noise: u32,
    last_hover: Option<u64>,
}

impl Mixer {
    pub fn new(rate: f32) -> Self {
        let mut lowpass = [Biquad::default(); 2];
        for filter in &mut lowpass {
            filter.set(false, 2400., 0.6, rate);
        }
        let echo_length = (0.75 * rate) as usize;
        Mixer {
            rate,
            time: 0,
            voices: Vec::new(),
            bed: None,
            level: Level::Off,
            lowpass,
            echo: [vec![0.; echo_length], vec![0.; echo_length]],
            echo_at: 0,
            reverb: [Reverb::new(rate, 0), Reverb::new(rate, 23)],
            muted: false,
            volume: START_VOLUME,
            gain: START_VOLUME,
            noise: 0x1234_5678,
            last_hover: None,
        }
    }

    fn at(&self, seconds: f32) -> u64 {
        self.time + (seconds.max(0.) * self.rate) as u64
    }

    fn tone(&mut self, tone: Tone) {
        let angle = (tone.pan.clamp(-1., 1.) + 1.) * PI / 4.;
        let freq = tone.freq * 2f32.powf(tone.detune / 1200.);
        let mut filter = Biquad::default();
        if let Wave::Noise { q, .. } = tone.wave {
            filter.set(true, freq, q, self.rate);
        }
        self.voices.push(Voice {
            wave: tone.wave,
            freq,
            phase: 0.,
            start: self.at(tone.at),
            attack: tone.attack.max(0.0005),
            hold: tone.hold.max(0.),
            decay: tone.decay.max(0.001),
            peak: tone.peak.max(FLOOR * 2.),
            left: angle.cos(),
            right: angle.sin(),
            send: tone.send,
            bus: tone.bus,
            filter,
        });
    }

    fn bell(&mut self, freq: f32, at: f32, peak: f32, pan: f32, send: f32, bus: Bus) {
        let partial = |freq: f32, attack: f32, decay: f32, peak: f32| Tone {
            freq,
            at,
            attack,
            decay,
            peak,
            pan,
            send,
            bus,
            ..Tone::default()
        };
        self.tone(partial(freq, 0.003, 1.6, peak));
        self.tone(partial(freq * 2.756, 0.002, 0.35, peak * 0.22));
        self.tone(partial(freq * 2., 0.003, 0.8, peak * 0.18));
    }

    fn random(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        self.noise as f32 / u32::MAX as f32
    }

    fn chord(&self) -> [f32; 5] {
        CHORDS[self.bed.as_ref().map_or(0, |bed| bed.chord)]
    }

    pub fn sfx(&mut self, sfx: Sfx) {
        if self.muted {
            return;
        }
        let chord = self.chord();
        match sfx {
            Sfx::Hover => {
                // Sweeping across a list mustn't pile blips into noise: one
                // per 60 ms at most, and never more than three ringing.
                let ringing = self
                    .voices
                    .iter()
                    .filter(|voice| voice.peak == HOVER_PEAK)
                    .count();
                let recent = self
                    .last_hover
                    .is_some_and(|at| self.time - at < (0.06 * self.rate) as u64);
                if recent || ringing >= 3 {
                    return;
                }
                self.last_hover = Some(self.time);
                let note = chord[1 + (self.random() * 4.) as usize % 4] + 24.;
                self.tone(Tone {
                    freq: mtof(note),
                    attack: 0.004,
                    decay: 0.09,
                    peak: HOVER_PEAK,
                    send: 0.2,
                    ..Tone::default()
                });
            }
            Sfx::Select(on) => {
                let freq = if on { 1318.5 } else { 987.8 };
                self.bell(freq, 0., 0.05, 0., 0.45, Bus::Sfx);
                self.bell(freq * 1.5, 0.045, 0.032, 0., 0.45, Bus::Sfx);
            }
            Sfx::Step(direction) => {
                let (from, to) = if direction > 0 {
                    (500., 2600.)
                } else {
                    (2200., 600.)
                };
                self.tone(Tone {
                    freq: from,
                    wave: Wave::Noise { to, q: 1.2 },
                    attack: 0.18,
                    decay: 0.45,
                    peak: 0.03,
                    send: 0.5,
                    ..Tone::default()
                });
                self.bell(mtof(chord[2] + 24.), 0.12, 0.035, 0., 0.45, Bus::Sfx);
            }
            Sfx::Kind(n) => {
                let step = [0., 7., 12., 16., 19.][n % 5];
                let pan = if n % 2 == 1 { 0.3 } else { -0.3 };
                self.bell(mtof(74. + step), 0., 0.03, pan, 0.55, Bus::Sfx);
            }
            Sfx::Done => {
                self.bell(1174.7, 0., 0.05, 0., 0.45, Bus::Sfx);
                self.bell(1568., 0.12, 0.045, 0., 0.45, Bus::Sfx);
            }
            Sfx::Finish => {
                let mut notes: Vec<f32> = chord[1..].to_vec();
                notes.extend(chord[1..].iter().map(|note| note + 12.));
                notes.push(chord[1] + 24.);
                for (index, note) in notes.iter().enumerate() {
                    let pan = if index % 2 == 1 { 0.3 } else { -0.3 };
                    let at = index as f32 * 0.085;
                    self.bell(
                        mtof(note + 12.),
                        at,
                        0.05 - index as f32 * 0.002,
                        pan,
                        0.45,
                        Bus::Sfx,
                    );
                }
                self.tone(Tone {
                    freq: mtof(chord[0]),
                    attack: 0.6,
                    decay: 3.5,
                    peak: 0.07,
                    send: 0.6,
                    ..Tone::default()
                });
            }
            Sfx::Dot(index) => {
                let index = index % 4;
                let freq = [1174.7, 1318.5, 1480., 1760.][index];
                let pan = [-0.3, 0.3, -0.15, 0.15][index];
                self.bell(freq, 0., 0.045, pan, 0.45, Bus::Sfx);
            }
        }
    }

    pub fn start_bed(&mut self) {
        if self.bed.is_some() {
            return;
        }
        self.bed = Some(Bed {
            next: self.at(0.12),
            beat: 0,
            rand: 7 + (std::process::id() % 1000),
            chord: 0,
        });
        self.level = Level::Rise {
            from: self.time,
            length: 3.5,
        };
    }

    pub fn stop_bed(&mut self, fade: f32) {
        if self.bed.take().is_none() {
            return;
        }
        let from = self.bed_level();
        self.level = Level::Fall {
            from,
            tau: (fade / 4.).max(0.01),
            since: self.time,
        };
    }

    fn bed_level(&self) -> f32 {
        match self.level {
            Level::Rise { from, length } => {
                let t = (self.time - from) as f32 / self.rate / length;
                if t >= 1. {
                    BED_LEVEL
                } else {
                    FLOOR * (BED_LEVEL / FLOOR).powf(t)
                }
            }
            Level::Fall { from, tau, since } => {
                let t = (self.time - since) as f32 / self.rate;
                from * (-t / tau).exp()
            }
            Level::Off => 0.,
        }
    }

    /// Schedules the bed's next beats: a pad every eight beats, the pulse
    /// every four, and the arpeggio's bell on most beats.
    fn sequence(&mut self, until: u64) {
        while let Some(bed) = &self.bed {
            if bed.next >= until {
                break;
            }
            let (start, beat) = (bed.next, bed.beat);
            let chord = CHORDS[(beat / 8) as usize % CHORDS.len()];
            let at = (start.saturating_sub(self.time)) as f32 / self.rate;
            if beat % 8 == 0 {
                self.pad(chord, at, 8.);
            }
            if beat % 4 == 0 {
                self.tone(Tone {
                    freq: mtof(chord[0]),
                    at,
                    attack: 0.06,
                    decay: 1.2,
                    peak: 0.04,
                    bus: Bus::Bed,
                    ..Tone::default()
                });
            }
            let skip = beat % 8 != 0 && self.bed_random() < 0.2;
            if !skip {
                const PATTERN: [usize; 8] = [2, 3, 4, 3, 1, 4, 2, 3];
                let octave = if self.bed_random() < 0.12 { 12. } else { 0. };
                let note = chord[PATTERN[beat as usize % 8]] + 12. + octave;
                let jitter = (self.bed_random() - 0.5) * 0.02;
                let peak = 0.022 + self.bed_random() * 0.016;
                let pan = if beat % 2 == 1 { 0.35 } else { -0.35 };
                self.bell(mtof(note), (at + jitter).max(0.), peak, pan, 0.5, Bus::Echo);
            }
            if let Some(bed) = &mut self.bed {
                bed.chord = (beat / 8) as usize % CHORDS.len();
                bed.next += self.rate as u64;
                bed.beat += 1;
            }
        }
    }

    /// The design's mulberry32, seeded per bed.
    fn bed_random(&mut self) -> f32 {
        let Some(bed) = &mut self.bed else {
            return 0.;
        };
        bed.rand = bed.rand.wrapping_add(0x6D2B_79F5);
        let mut t = bed.rand;
        t = (t ^ (t >> 15)).wrapping_mul(1 | t);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f32 / 4_294_967_296.
    }

    fn pad(&mut self, chord: [f32; 5], at: f32, length: f32) {
        for (index, note) in chord[1..].iter().enumerate() {
            let spread = (index as f32 - 1.5) * 0.25;
            self.tone(Tone {
                freq: mtof(*note),
                at,
                attack: 2.4,
                hold: length - 2.4,
                decay: 3.,
                peak: 0.016,
                pan: spread,
                detune: -4.,
                bus: Bus::Pad,
                ..Tone::default()
            });
            self.tone(Tone {
                freq: mtof(*note),
                wave: Wave::Triangle,
                at,
                attack: 2.6,
                hold: length - 2.6,
                decay: 3.,
                peak: 0.006,
                pan: -spread,
                detune: 5.,
                bus: Bus::Pad,
                ..Tone::default()
            });
        }
        self.tone(Tone {
            freq: mtof(chord[0] - 12.),
            at,
            attack: 1.6,
            hold: length - 1.6,
            decay: 2.4,
            peak: 0.045,
            bus: Bus::Pad,
            ..Tone::default()
        });
        self.tone(Tone {
            freq: mtof(chord[4] + 12.),
            at: at + length * 0.3,
            attack: 2.5,
            hold: length * 0.2,
            decay: 3.,
            peak: 0.004,
            pan: 0.4,
            bus: Bus::Pad,
            ..Tone::default()
        });
    }

    /// Nothing rings any more and the music is gone.
    pub fn is_quiet(&self) -> bool {
        self.bed.is_none() && self.voices.is_empty() && self.bed_level() < 0.001
    }

    /// Fills `out` with `frames` frames of `channels` channels.
    pub fn render(&mut self, out: &mut [f32], channels: usize, frames: usize) {
        let channels = channels.max(1);
        self.sequence(self.time + frames as u64 + (0.35 * self.rate) as u64);
        let target = if self.muted { 0. } else { self.volume };
        // The design's setTargetAtTime(…, 0.08): a quick glide, not a click.
        let glide = 1. - (-1. / (0.08 * self.rate)).exp();
        for frame in 0..frames {
            let (mut sfx, mut pad, mut bed, mut echo, mut verb) =
                ([0f32; 2], [0f32; 2], [0f32; 2], [0f32; 2], [0f32; 2]);
            let now = self.time;
            let rate = self.rate;
            let mut noise = self.noise;
            self.voices.retain_mut(|voice| {
                if now < voice.start {
                    return true;
                }
                let t = (now - voice.start) as f32 / rate;
                let Some(gain) = voice.envelope(t) else {
                    return false;
                };
                let value = match voice.wave {
                    Wave::Sine => (voice.phase * 2. * PI).sin(),
                    Wave::Triangle => 1. - 4. * (voice.phase - 0.5).abs(),
                    Wave::Noise { to, q } => {
                        let length = voice.attack + voice.decay;
                        let freq = voice.freq * (to / voice.freq).powf((t / length).min(1.));
                        if (now - voice.start).is_multiple_of(64) {
                            voice.filter.set(true, freq, q, rate);
                        }
                        noise ^= noise << 13;
                        noise ^= noise >> 17;
                        noise ^= noise << 5;
                        voice.filter.run(noise as f32 / u32::MAX as f32 * 2. - 1.)
                    }
                };
                voice.phase = (voice.phase + voice.freq / rate).fract();
                let sample = value * gain;
                let (l, r) = (sample * voice.left, sample * voice.right);
                let bus = match voice.bus {
                    Bus::Sfx => &mut sfx,
                    Bus::Pad => &mut pad,
                    Bus::Bed => &mut bed,
                    Bus::Echo => &mut echo,
                };
                bus[0] += l;
                bus[1] += r;
                verb[0] += l * voice.send;
                verb[1] += r * voice.send;
                true
            });
            self.noise = noise;
            let level = self.bed_level();
            let mut mixed = [0f32; 2];
            for side in 0..2 {
                let delayed = self.echo[side][self.echo_at];
                self.echo[side][self.echo_at] = echo[side] + delayed * 0.3;
                let music =
                    (self.lowpass[side].run(pad[side]) + bed[side] + echo[side] + delayed * 0.35)
                        * level;
                verb[side] += music * BED_SEND;
                let wet = self.reverb[side].run(verb[side] * 0.015) * 2.4;
                mixed[side] = sfx[side] + music + wet * 0.85;
            }
            self.echo_at = (self.echo_at + 1) % self.echo[0].len();
            self.gain += (target - self.gain) * glide;
            for (channel, sample) in out[frame * channels..(frame + 1) * channels]
                .iter_mut()
                .enumerate()
            {
                // A soft knee in place of the design's compressor.
                *sample = (mixed[channel.min(1)] * self.gain).tanh();
            }
            self.time += 1;
        }
        if let Level::Fall { .. } = self.level
            && self.bed_level() < 0.0005
        {
            self.level = Level::Off;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn background_and_muted_runs_make_no_sound() {
        assert!(!allowed(&args(&["jaal.exe", "--jaal-background"])));
        assert!(!allowed(&args(&["jaal.exe", "--mute-audio"])));
        let sound = Sound::start(&args(&["jaal.exe", "--jaal-background", "--mute-audio"]));
        assert!(!sound.is_on());
        // Playing on a silent handle is harmless.
        sound.play(Sfx::Finish);
        sound.start_music();
    }

    fn render(mixer: &mut Mixer, seconds: f32) -> Vec<f32> {
        let frames = (seconds * mixer.rate) as usize;
        let mut out = vec![0.; frames * 2];
        for chunk in out.chunks_mut(512 * 2) {
            let frames = chunk.len() / 2;
            mixer.render(chunk, 2, frames);
        }
        out
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0., |max, s| max.max(s.abs()))
    }

    #[test]
    fn the_music_plays_softly_without_clipping_and_fades_out() {
        let mut mixer = Mixer::new(48_000.);
        mixer.start_bed();
        let first = render(&mut mixer, 12.);
        let loud = peak(&first[(6 * 48_000 * 2)..]);
        assert!(loud > 0.002, "the bed is audible: {loud}");
        assert!(
            loud < 0.5,
            "the bed stays soft at the starting volume: {loud}"
        );
        mixer.stop_bed(1.);
        let _ = render(&mut mixer, 6.);
        // Bells may still ring in the reverb, but the bed is gone.
        let tail = render(&mut mixer, 4.);
        assert!(
            peak(&tail) < 0.001,
            "silent after the fade: {}",
            peak(&tail)
        );
        assert!(mixer.is_quiet());
    }

    #[test]
    fn every_effect_rings_and_ends() {
        for sfx in [
            Sfx::Hover,
            Sfx::Select(true),
            Sfx::Select(false),
            Sfx::Step(1),
            Sfx::Step(-1),
            Sfx::Kind(3),
            Sfx::Done,
            Sfx::Finish,
            Sfx::Dot(2),
        ] {
            let mut mixer = Mixer::new(48_000.);
            mixer.sfx(sfx);
            let ring = render(&mut mixer, 0.5);
            assert!(peak(&ring) > 0.0005, "{sfx:?} is audible");
            assert!(peak(&ring) < 0.9, "{sfx:?} doesn't clip");
            let _ = render(&mut mixer, 6.);
            assert!(mixer.voices.is_empty(), "{sfx:?} ends");
        }
    }

    #[test]
    fn hovering_fast_over_a_list_stays_a_few_soft_blips() {
        let mut mixer = Mixer::new(48_000.);
        // Twenty rows crossed in 200 ms.
        for _ in 0..20 {
            mixer.sfx(Sfx::Hover);
            let _ = render(&mut mixer, 0.01);
        }
        let hovers = mixer
            .voices
            .iter()
            .filter(|voice| voice.peak == HOVER_PEAK)
            .count();
        assert!(hovers <= 3, "{hovers} blips at once");
        let out = render(&mut mixer, 0.2);
        assert!(peak(&out) < 0.02, "still soft: {}", peak(&out));
    }

    #[test]
    fn muting_silences_and_effects_while_muted_are_dropped() {
        let mut mixer = Mixer::new(48_000.);
        mixer.muted = true;
        mixer.sfx(Sfx::Finish);
        assert!(mixer.voices.is_empty());
        mixer.start_bed();
        // The level glides down over a few tens of milliseconds, no click.
        let out = render(&mut mixer, 5.);
        assert!(peak(&out[48_000 * 2..]) < 1e-4);
    }
}
