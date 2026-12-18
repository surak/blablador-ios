//! The microphone and the loudspeaker: dictation, read-aloud, Speech replies and talking with Blablador (/talk).
//! The same approach as `bla`'s voice mode (cli/src/voice.rs): cpal for both ends on every platform (WASAPI on
//! Windows, ALSA on Linux and the Raspberry Pi, CoreAudio on the Mac), the microphone downmixed and resampled to
//! the 16 kHz Whisper wants, and Drama 3's WAV or MP3 decoded here (symphonia) and resampled to the loudspeaker.
//! cpal's streams can't move between threads on every platform, so each one lives on a thread of its own.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What Whisper wants, and what the microphone is resampled to.
pub const WHISPER_RATE: u32 = 16_000;
/// Never ask Drama 3 for more than this at once.
pub const MAX_SPOKEN: usize = 1000;
/// Silence that ends a turn in a conversation.
const SILENCE: Duration = Duration::from_millis(800);
/// Anything shorter is a cough, a key press or a door.
const MIN_SPEECH: Duration = Duration::from_millis(300);
/// A turn is sent at this length even if the speaker hasn't paused.
const MAX_SPEECH: Duration = Duration::from_secs(30);
/// Kept before the moment speech was noticed, so a turn doesn't lose its first syllable.
const PREROLL: Duration = Duration::from_millis(300);
/// After we stop speaking the room still rings; what the microphone hears until then is dropped.
pub const AFTER_SPEAKING: Duration = Duration::from_millis(1200);
/// One frame of sound for the loudness test.
const FRAME: usize = (WHISPER_RATE as usize) / 50;

/// Decoded sound: mono samples and their rate.
pub type Sound = (Vec<f32>, u32);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ── recording ────────────────────────────────────────────────────────────────

/// Dictation: the microphone until `finish`.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<f32>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub started: Instant,
}

impl Recorder {
    /// Opens the default microphone; an error says why there is none.
    pub fn start() -> Result<Recorder, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::new()));
        let (ready, opened) = channel::<Result<(), String>>();
        let thread = {
            let (stop, samples) = (stop.clone(), samples.clone());
            std::thread::Builder::new()
                .name("blablador-microphone".into())
                .spawn(move || {
                    let stream = match input_stream(samples).and_then(|s| s.play().map(|_| s).map_err(|e| format!("microphone: {e}"))) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = ready.send(Err(e));
                            return;
                        }
                    };
                    let _ = ready.send(Ok(()));
                    while !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let _ = stream.pause();
                })
                .map_err(|e| format!("microphone: {e}"))?
        };
        opened.recv().unwrap_or_else(|_| Err("The microphone didn't open.".into()))?;
        Ok(Recorder { stop, samples, thread: Some(thread), started: Instant::now() })
    }

    /// Loudness of the last tenth of a second, 0 to 1, for the button.
    pub fn level(&self) -> f32 {
        let samples = lock(&self.samples);
        let tail = &samples[samples.len().saturating_sub(1600)..];
        if tail.is_empty() {
            return 0.0;
        }
        ((tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt() * 8.0).clamp(0.0, 1.0)
    }

    /// Closes the microphone and gives back what it heard, at 16 kHz.
    pub fn finish(mut self) -> Vec<f32> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        std::mem::take(&mut *lock(&self.samples))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The default microphone, downmixed to mono and resampled to what Whisper wants.
fn input_stream(into: Arc<Mutex<Vec<f32>>>) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("No microphone.")?;
    let config = device.default_input_config().map_err(|e| format!("microphone: {e}"))?;
    let rate = config.sample_rate();
    let channels = (config.channels() as usize).max(1);
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let trouble = |e: cpal::Error| eprintln!("microphone: {e}");
    let mut carry = 0.0f32;
    let step = rate as f32 / WHISPER_RATE as f32;
    let mut take = move |samples: &[f32]| {
        let mono: Vec<f32> = samples.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
        let mut out = Vec::with_capacity(mono.len());
        let mut at = carry;
        while (at as usize) < mono.len() {
            out.push(mono[at as usize]);
            at += step;
        }
        carry = at - mono.len() as f32;
        lock(&into).extend(out);
    };
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_input_stream(config.clone(), move |d: &[f32], _: &_| take(d), trouble, None),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.clone(),
            move |d: &[i16], _: &_| take(&d.iter().map(|s| *s as f32 / i16::MAX as f32).collect::<Vec<_>>()),
            trouble,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            config.clone(),
            move |d: &[u16], _: &_| take(&d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0).collect::<Vec<_>>()),
            trouble,
            None,
        ),
        other => return Err(format!("The microphone speaks {other}, which Blablador can't read.")),
    };
    stream.map_err(|e| format!("microphone: {e}"))
}

// ── playing ──────────────────────────────────────────────────────────────────

/// Sound on its way to the loudspeaker. Pieces are fed as they arrive (read-aloud fetches a long reply a few
/// sentences at a time); it ends when the feed is dropped and everything has been heard, or on `stop`.
pub struct Player {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    trouble: Arc<Mutex<Option<String>>>,
}

impl Player {
    pub fn start() -> (Player, Sender<Sound>) {
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let trouble = Arc::new(Mutex::new(None));
        let (feed, pieces) = channel::<Sound>();
        {
            let (stop, finished, problem) = (stop.clone(), done.clone(), trouble.clone());
            let spawned = std::thread::Builder::new().name("blablador-loudspeaker".into()).spawn(move || {
                if let Err(e) = play(&stop, pieces) {
                    *lock(&problem) = Some(e);
                }
                finished.store(true, Ordering::Relaxed);
            });
            if let Err(e) = spawned {
                *lock(&trouble) = Some(format!("loudspeaker: {e}"));
                done.store(true, Ordering::Relaxed);
            }
        }
        (Player { stop, done, trouble }, feed)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }

    pub fn take_trouble(&self) -> Option<String> {
        lock(&self.trouble).take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn play(stop: &AtomicBool, pieces: Receiver<Sound>) -> Result<(), String> {
    let buffer: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let (stream, rate, channels) = output_stream(buffer.clone())?;
    stream.play().map_err(|e| format!("loudspeaker: {e}"))?;
    let mut fed = true;
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if fed {
            match pieces.try_recv() {
                Ok((samples, from)) => lock(&buffer).extend(resample(&samples, from, rate, channels)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => fed = false,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if !fed && lock(&buffer).is_empty() {
            // The last samples are in the device's own buffer still.
            std::thread::sleep(Duration::from_millis(150));
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    lock(&buffer).clear();
    let _ = stream.pause();
    Ok(())
}

fn output_stream(from: Arc<Mutex<VecDeque<f32>>>) -> Result<(cpal::Stream, u32, usize), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("No loudspeaker.")?;
    let config = device.default_output_config().map_err(|e| format!("loudspeaker: {e}"))?;
    let rate = config.sample_rate();
    let channels = (config.channels() as usize).max(1);
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let trouble = |e: cpal::Error| eprintln!("loudspeaker: {e}");
    let next = move |n: usize| -> Vec<f32> {
        let mut buf = lock(&from);
        (0..n).map(|_| buf.pop_front().unwrap_or(0.0)).collect()
    };
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            config.clone(),
            move |d: &mut [f32], _: &_| {
                let got = next(d.len());
                for (slot, s) in d.iter_mut().zip(got) {
                    *slot = s;
                }
            },
            trouble,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            config.clone(),
            move |d: &mut [i16], _: &_| {
                let got = next(d.len());
                for (slot, s) in d.iter_mut().zip(got) {
                    *slot = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                }
            },
            trouble,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            config.clone(),
            move |d: &mut [u16], _: &_| {
                let got = next(d.len());
                for (slot, s) in d.iter_mut().zip(got) {
                    *slot = ((s.clamp(-1.0, 1.0) * 32767.0) + 32768.0) as u16;
                }
            },
            trouble,
            None,
        ),
        other => return Err(format!("The loudspeaker speaks {other}, which Blablador can't write.")),
    };
    stream.map(|s| (s, rate, channels)).map_err(|e| format!("loudspeaker: {e}"))
}

/// Mono at one rate to interleaved frames at another, straight lines between the samples.
pub fn resample(samples: &[f32], from: u32, to: u32, channels: usize) -> Vec<f32> {
    if samples.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    let step = from as f64 / to as f64;
    let out = ((samples.len() as f64) / step) as usize;
    let mut frames = Vec::with_capacity(out * channels);
    for i in 0..out {
        let at = i as f64 * step;
        let left = at as usize;
        let frac = (at - left as f64) as f32;
        let a = samples[left.min(samples.len() - 1)];
        let b = samples[(left + 1).min(samples.len() - 1)];
        let value = a + (b - a) * frac;
        for _ in 0..channels {
            frames.push(value);
        }
    }
    frames
}

// ── talking (/talk) ──────────────────────────────────────────────────────────

/// A conversation: the microphone stays open and every turn (speech ended by a pause) is handed over for Whisper.
/// While Blablador speaks, and for a moment after, the microphone is not listened to: there is no echo
/// cancellation, so it would hear the loudspeaker.
pub struct Talk {
    stop: Arc<AtomicBool>,
    /// Blablador is speaking: turns are dropped.
    pub muted: Arc<AtomicBool>,
    quiet_until: Arc<Mutex<Instant>>,
    level: Arc<Mutex<f32>>,
    hearing: Arc<AtomicBool>,
    /// A request is running: a turn that overlaps it at any point is only heard as a stop.
    working: Arc<AtomicBool>,
    /// Turns sent and not yet picked up.
    pub waiting: Arc<std::sync::atomic::AtomicUsize>,
    /// Each turn; whether it overlapped our own voice (the echo of its last words may open it); and whether a
    /// request ran while it was heard.
    pub turns: Receiver<(Vec<f32>, bool, bool)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Talk {
    /// `wake` is called whenever a turn is ready, so the window looks at once.
    pub fn start(wake: impl Fn() + Send + 'static) -> Result<Talk, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        let quiet_until = Arc::new(Mutex::new(Instant::now()));
        let level = Arc::new(Mutex::new(0.0));
        let hearing = Arc::new(AtomicBool::new(false));
        let working = Arc::new(AtomicBool::new(false));
        let waiting = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (sink, turns) = channel();
        let (ready, opened) = channel::<Result<(), String>>();
        let thread = {
            let (stop, muted, quiet_until, level, hearing, working) = (stop.clone(), muted.clone(), quiet_until.clone(), level.clone(), hearing.clone(), working.clone());
            let waiting = waiting.clone();
            std::thread::Builder::new()
                .name("blablador-talk".into())
                .spawn(move || {
                    let heard = Arc::new(Mutex::new(Vec::new()));
                    let stream = match input_stream(heard.clone()).and_then(|s| s.play().map(|_| s).map_err(|e| format!("microphone: {e}"))) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = ready.send(Err(e));
                            return;
                        }
                    };
                    let _ = ready.send(Ok(()));
                    let mut turns = Turns::default();
                    // A turn heard while the room still rings with our voice: kept, and the echo cut off it later
                    // (`after_echo`), or the user answering at once is lost with it.
                    let mut overlapped = false;
                    // Whether a request ran at some point while this turn was heard: one that ended during the
                    // pause that closes the turn still counts.
                    let mut during = false;
                    while !stop.load(Ordering::Relaxed) {
                        let samples = std::mem::take(&mut *lock(&heard));
                        let playing = muted.load(Ordering::Relaxed);
                        let ringing = Instant::now() < *lock(&quiet_until);
                        if (turns.started.is_some() || turns.level > 0.33) && ringing {
                            overlapped = true;
                        }
                        let busy = working.load(Ordering::Relaxed);
                        if busy && (turns.started.is_some() || turns.level > 0.33) {
                            during = true;
                        }
                        for turn in turns.feed(&samples) {
                            if !playing && turn.len() as f32 / WHISPER_RATE as f32 >= MIN_SPEECH.as_secs_f32() {
                                // Counted before it is sent, so the app never sees it neither waiting nor heard.
                                waiting.fetch_add(1, Ordering::Relaxed);
                                let _ = sink.send((turn, std::mem::take(&mut overlapped), during || busy));
                                wake();
                            }
                            overlapped = false;
                            during = false;
                        }
                        if !busy && turns.started.is_none() {
                            during = false;
                        }
                        if playing {
                            turns.reset();
                            overlapped = true;
                        } else if !ringing && turns.started.is_none() {
                            // The room is quiet again and nobody is talking: the next turn is the user's alone.
                            overlapped = false;
                        }
                        *lock(&level) = turns.level;
                        hearing.store(turns.started.is_some(), Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let _ = stream.pause();
                })
                .map_err(|e| format!("microphone: {e}"))?
        };
        opened.recv().unwrap_or_else(|_| Err("The microphone didn't open.".into()))?;
        Ok(Talk { stop, muted, quiet_until, level, hearing, working, waiting, turns, thread: Some(thread) })
    }

    /// Blablador starts or stops speaking.
    pub fn speaking(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
        if !on {
            *lock(&self.quiet_until) = Instant::now() + AFTER_SPEAKING;
        }
    }

    pub fn level(&self) -> f32 {
        *lock(&self.level)
    }

    /// Whether the room may still ring with our voice: until `ECHO_AFTER` past the quiet that follows it. Later, a
    /// turn sharing our words is the user quoting us, as in bla.
    pub fn echo_possible(&self) -> bool {
        self.muted.load(Ordering::Relaxed) || Instant::now() < *lock(&self.quiet_until) + ECHO_AFTER
    }

    /// Nobody is talking and no turn waits to be picked up.
    pub fn idle(&self) -> bool {
        !self.hearing() && self.waiting.load(Ordering::Relaxed) == 0
    }

    /// Blablador speaks, or the room still rings with it (`AFTER_SPEAKING`): a stop word then stops something.
    pub fn ringing(&self) -> bool {
        self.muted.load(Ordering::Relaxed) || Instant::now() < *lock(&self.quiet_until)
    }

    /// A request starts or ends.
    pub fn working(&self, on: bool) {
        self.working.store(on, Ordering::Relaxed);
    }

    pub fn hearing(&self) -> bool {
        self.hearing.load(Ordering::Relaxed)
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Where turns end, from loudness alone: the floor follows the quiet of the room, speech is anything well above
/// it, and a pause of `SILENCE` ends the turn.
struct Turns {
    pending: Vec<f32>,
    speech: Vec<f32>,
    preroll: VecDeque<f32>,
    floor: f32,
    level: f32,
    /// Samples since speech was last heard, and since the turn began.
    since_voice: usize,
    started: Option<usize>,
}

impl Default for Turns {
    fn default() -> Turns {
        Turns { pending: Vec::new(), speech: Vec::new(), preroll: VecDeque::new(), floor: 0.01, level: 0.0, since_voice: 0, started: None }
    }
}

impl Turns {
    fn reset(&mut self) {
        self.speech.clear();
        self.started = None;
        self.since_voice = 0;
    }

    fn feed(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        let rate = WHISPER_RATE as usize;
        let silence = (SILENCE.as_secs_f32() * rate as f32) as usize;
        let longest = (MAX_SPEECH.as_secs_f32() * rate as f32) as usize;
        let preroll_max = (PREROLL.as_secs_f32() * rate as f32) as usize;
        self.pending.extend_from_slice(samples);
        let mut out = Vec::new();
        while self.pending.len() >= FRAME {
            let frame: Vec<f32> = self.pending.drain(..FRAME).collect();
            let rms = (frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32).sqrt();
            if self.started.is_none() && rms < self.floor * 2.0 {
                self.floor = self.floor * 0.95 + rms * 0.05;
            }
            let threshold = (self.floor * 4.0).max(0.008);
            self.level = (rms / threshold.max(1e-6) / 3.0).clamp(0.0, 1.0);
            if rms > threshold {
                if self.started.is_none() {
                    self.started = Some(0);
                    self.speech.extend(self.preroll.iter().copied());
                }
                self.since_voice = 0;
            } else {
                self.since_voice += FRAME;
            }
            match self.started.as_mut() {
                Some(length) => {
                    *length += FRAME;
                    self.speech.extend_from_slice(&frame);
                    if *length > longest || self.since_voice > silence {
                        out.push(std::mem::take(&mut self.speech));
                        self.started = None;
                        self.preroll.clear();
                    }
                }
                None => {
                    self.preroll.extend(frame.iter().copied());
                    while self.preroll.len() > preroll_max {
                        self.preroll.pop_front();
                    }
                }
            }
        }
        out
    }
}

/// What the model is told while the user talks rather than types (the apps' and `bla`'s voice prompt).
pub const SPOKEN_PROMPT: &str = "The user is talking with you by voice and your answer is read aloud. Answer like in a conversation: \
short, natural spoken sentences in the user's language, no Markdown, headings, lists, tables, emoji, code or links unless they ask; \
write numbers, units and abbreviations the way they are spoken. Answer within a few sentences and offer the detail instead of giving it.";

pub use blablador_models::voice::{after_echo, ECHO_AFTER, echo_rest, is_barge_in, is_echo, is_stop, words, END_TOOL, END_TOOL_DESCRIPTION};

// ── what is said ─────────────────────────────────────────────────────────────

/// A reply as pieces to say: Markdown dropped, code blocks not read out, cut at sentence ends into pieces of at
/// most `MAX_SPOKEN` characters (Drama 3's limit for one request).
pub fn speakable(text: &str) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            if fenced {
                sentences.push("Code, on the screen.".to_string());
            }
            continue;
        }
        if fenced {
            continue;
        }
        let mut plain = String::new();
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '*' | '_' | '`' | '#' | '>' | '|' => {}
                '\\' => {
                    chars.next();
                }
                _ => plain.push(c),
            }
        }
        let plain = plain.trim().trim_start_matches(['-', '+']).trim().to_string();
        if plain.chars().any(|c| c.is_alphanumeric()) {
            sentences.push(plain);
        }
    }
    // Lines are joined up to the limit; a line longer than it is cut at sentence ends, or anywhere.
    let mut pieces: Vec<String> = Vec::new();
    for sentence in sentences.iter().flat_map(|s| split_long(s)) {
        match pieces.last_mut() {
            Some(last) if last.chars().count() + sentence.chars().count() < MAX_SPOKEN => {
                last.push(' ');
                last.push_str(&sentence);
            }
            _ => pieces.push(sentence),
        }
    }
    pieces
}

fn split_long(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        current.push(*c);
        let end = matches!(c, '.' | '!' | '?' | ';' | ':') && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        if (end && current.chars().count() > MAX_SPOKEN / 2) || current.chars().count() >= MAX_SPOKEN {
            out.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    out
}

// ── sound files ──────────────────────────────────────────────────────────────

/// Mono 16-bit PCM in a WAV wrapper, which is what /audio/transcriptions takes.
pub fn wav16(samples: &[f32], rate: u32) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend(((36 + data.len()) as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// Drama 3's answer as mono samples and their rate: WAV when the service honours `response_format`, MP3 otherwise.
pub fn decode(bytes: &[u8]) -> Result<Sound, String> {
    if bytes.starts_with(b"RIFF") {
        return decode_wav(bytes);
    }
    decode_mp3(bytes)
}

fn decode_wav(bytes: &[u8]) -> Result<Sound, String> {
    let u16at = |at: usize| -> u16 { u16::from_le_bytes([bytes[at], bytes[at + 1]]) };
    let u32at = |at: usize| -> u32 { u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) };
    if bytes.len() < 44 || &bytes[8..12] != b"WAVE" {
        return Err("The speech came back in a sound file Blablador can't read.".into());
    }
    let (mut at, mut rate, mut channels, mut bits, mut float) = (12, 0u32, 1usize, 16u16, false);
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32at(at + 4) as usize;
        let body = at + 8;
        if id == b"fmt " && body + 16 <= bytes.len() {
            float = u16at(body) == 3;
            channels = u16at(body + 2).max(1) as usize;
            rate = u32at(body + 4);
            bits = u16at(body + 14);
        } else if id == b"data" {
            let end = body.saturating_add(size).min(bytes.len());
            let raw = &bytes[body..end];
            let samples: Vec<f32> = match (bits, float) {
                (16, false) => raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / i16::MAX as f32).collect(),
                (32, true) => raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
                (32, false) => raw.chunks_exact(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / i32::MAX as f32).collect(),
                (8, false) => raw.iter().map(|b| (*b as f32 - 128.0) / 128.0).collect(),
                _ => return Err(format!("The speech came back as {bits}-bit sound, which Blablador can't read.")),
            };
            let mono = samples.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
            return Ok((mono, rate.max(1)));
        }
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    Err("The speech came back empty.".into())
}

fn decode_mp3(bytes: &[u8]) -> Result<Sound, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let source = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(&hint, source, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("The speech came back in a sound file Blablador can't read: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("The speech came back empty.")?;
    let rate = track.codec_params.sample_rate.unwrap_or(24_000);
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("The speech came back in a sound file Blablador can't read: {e}"))?;
    let mut out: Vec<f32> = Vec::new();
    let mut buffer: Option<SampleBuffer<f32>> = None;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        let buf = buffer.get_or_insert_with(|| SampleBuffer::new(decoded.capacity() as u64, spec));
        buf.copy_interleaved_ref(decoded);
        let channels = spec.channels.count().max(1);
        out.extend(buf.samples().chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
    }
    if out.is_empty() {
        return Err("The speech came back empty.".into());
    }
    Ok((out, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip() {
        let samples: Vec<f32> = (0..1600).map(|i| ((i as f32) / 20.0).sin() * 0.5).collect();
        let wav = wav16(&samples, 16_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        let (back, rate) = decode(&wav).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(back.len(), samples.len());
        assert!(back.iter().zip(&samples).all(|(a, b)| (a - b).abs() < 0.001));
        assert!(decode(b"not sound at all").is_err());
    }

    #[test]
    fn resampling_keeps_the_length_in_time() {
        let one_second = vec![0.1f32; 24_000];
        let out = resample(&one_second, 24_000, 48_000, 2);
        assert_eq!(out.len(), 48_000 * 2);
        assert!(resample(&[], 24_000, 48_000, 2).is_empty());
    }

    #[test]
    fn markdown_is_said_without_its_decoration_or_its_code() {
        let pieces = speakable("# Title\n\n- **bold** point\n\n```rust\nfn main() {}\n```\nDone.");
        assert_eq!(pieces, vec!["Title bold point Code, on the screen. Done.".to_string()]);
        let long = "This is a sentence. ".repeat(200);
        let pieces = speakable(&long);
        assert!(pieces.len() > 1);
        assert!(pieces.iter().all(|p| p.chars().count() <= MAX_SPOKEN));
    }

    #[test]
    fn a_turn_ends_on_a_pause() {
        let mut turns = Turns::default();
        let quiet = vec![0.0005f32; WHISPER_RATE as usize];
        let loud: Vec<f32> = (0..WHISPER_RATE as usize).map(|i| if i % 2 == 0 { 0.3 } else { -0.3 }).collect();
        assert!(turns.feed(&quiet).is_empty());
        assert!(turns.feed(&loud).is_empty());
        let ended = turns.feed(&quiet);
        assert_eq!(ended.len(), 1);
        assert!(ended[0].len() >= WHISPER_RATE as usize);
    }
}
