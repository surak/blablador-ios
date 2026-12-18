//! Talking with bla: the microphone, Whisper, Drama 3, and the guards that keep the agent from
//! answering its own voice.
//!
//! The same shape as the apps' `VoiceConversation`: one thread listens and decides where a turn
//! ends from loudness alone, another speaks the reply sentence by sentence while it still streams.
//! The terminal has no echo cancellation, so the microphone hears the loudspeaker, and Whisper
//! writes our own voice back a little wrong every time, in whatever language it guesses: any rule
//! about "new words" let bla answer itself. So while bla speaks (and `AFTER_SPEAKING` after), a
//! turn is only listened to for a stop word, in any language (`is_stop`); everything else heard
//! then is the loudspeaker. A stop word at any moment stops the answer and the voice, like Esc.
//!
//! One language for the conversation: the one given to /voice, else the one Whisper hears in the
//! first turn. Later turns are written down in it; a long turn clearly in another language switches
//! (the user changed language), a short one is the room and is written down again in ours. The
//! answer is read in that language by the computer's own voice (`say` on the Mac, espeak-ng on
//! Linux, System.Speech on Windows), which starts at once and never changes accent between
//! sentences; `/voice drama` uses Drama 3 instead, with the first sentence it says as the reference
//! for the rest, so its speaker doesn't change either.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What Whisper wants, and what we resample the microphone to.
const WHISPER_RATE: u32 = 16_000;
/// Silence that ends a turn.
const SILENCE: Duration = Duration::from_millis(800);
/// Anything shorter is a cough, a key press or a door.
const MIN_SPEECH: Duration = Duration::from_millis(300);
/// A turn is sent at this length even if the speaker hasn't paused.
const MAX_SPEECH: Duration = Duration::from_secs(30);
/// Kept before the moment speech was noticed, so a turn doesn't lose its first syllable.
const PREROLL: Duration = Duration::from_millis(300);
/// After we stop speaking the room still rings; ignore what the microphone hears until then.
const AFTER_SPEAKING: Duration = Duration::from_millis(1200);
/// A turn whose words are at least this share words we just said is the loudspeaker, not a person.
const ECHO_SHARE: f32 = 0.6;
/// How long after we stop speaking a turn is still tested for being our echo.
const ECHO_AFTER: Duration = Duration::from_secs(3);
/// New words a turn needs after our own voice is cut off it to be the user's.
const KEPT_WORDS: usize = 2;
/// A turn in another language than the conversation's needs this many words to switch it.
const SWITCH_WORDS: usize = 6;
/// A stop is a short turn: a stop word inside a long one is a sentence about stopping.
const STOP_TURN_WORDS: usize = 4;
/// How much of what we said is kept for the echo test.
const SPOKEN_MEMORY: usize = 400;
/// One frame of sound for the loudness test.
const FRAME: usize = (WHISPER_RATE as usize) / 50;
/// Never ask Drama 3 for more than this at once.
const MAX_SPOKEN: usize = 1000;

/// In a short turn, these stop the reply and nothing else, in the languages people talk to bla in.
const STOP_WORDS: &[&str] = &[
    // English
    "stop", "halt", "quiet", "shush", "enough", "cancel", "silence", "shut",
    // Portuguese, Spanish, Italian
    "para", "pare", "parar", "chega", "basta", "cala", "calado", "silêncio", "silencio", "alto", "detente", "callate", "cállate", "fermati", "ferma", "zitto", "smettila",
    // German, Dutch, Scandinavian, Polish, Turkish
    "stopp", "ruhe", "schluss", "aufhören", "genug", "hör", "genoeg", "ophouden", "sluta", "nok", "przestań", "dość", "dur", "yeter", "sus",
    // French
    "arrête", "arrete", "arrêtez", "assez", "tais", "silence",
    // Russian, Ukrainian
    "стоп", "хватит", "стой", "замолчи", "досить",
    // Hebrew, Arabic
    "די", "תפסיק", "עצור", "מספיק", "توقف", "كفى",
    // Korean, Japanese, Chinese
    "그만", "멈춰", "정지", "그만해", "止めて", "やめて", "ストップ", "停", "停止", "别说了", "够了", "停下",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Waiting for the user to start.
    Listening,
    /// They are talking now.
    Hearing,
    /// Whisper has the turn.
    Transcribing,
    /// Drama 3 is talking.
    Speaking,
    /// A request is running: the microphone hears only a stop word until the answer is done.
    Waiting,
    /// The user turned the microphone off (Ctrl-T); nothing it hears is used.
    Muted,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Listening => "listening",
            Mode::Hearing => "hearing you",
            Mode::Transcribing => "writing it down",
            Mode::Speaking => "speaking",
            Mode::Waiting => "waiting",
            Mode::Muted => "muted",
        }
    }
}

#[derive(Clone)]
pub struct Status {
    pub mode: Mode,
    /// 0 to 1, for the meter.
    pub level: f32,
}

struct Shared {
    mode: Mode,
    level: f32,
    trouble: Option<String>,
    /// The microphone is ignored until then: the tail of our own speech.
    quiet_until: Instant,
    /// Lowercase words we said lately, for the echo test.
    spoken: VecDeque<String>,
    /// Drama 3 is playing right now.
    speaking: bool,
    /// Stop speaking and throw away what is queued.
    hush: bool,
    /// The user cut this reply off, so the rest of it is not said either.
    silenced: bool,
    /// Voice mode is over.
    stop: bool,
    /// An answer is streaming in (between its first piece and `end_reply`).
    streaming: bool,
    /// Ctrl-T: the microphone is off until turned on again.
    muted: bool,
    /// A request is running. A turn heard now is never a new question, only a possible stop.
    busy: bool,
    /// Esc: what the user is saying right now (heard or being written down) is thrown away, never sent.
    discard: bool,
    /// The conversation's language (ISO 639-1), from /voice or the first turn Whisper heard.
    language: Option<String>,
    /// What reads the answer.
    engine: Engine,
    /// The local voice picked for `language`, looked up once per language.
    local_voice: Option<(Option<String>, Option<String>)>,
    /// The language of the answer being read, from its own words: the voice follows what it reads, not what Whisper
    /// guessed the user spoke. None until the answer's first sentence says.
    reply_language: Option<String>,
    /// Drama 3's first sentence, as the reference for the rest: (WAV as base64, its text).
    reference: Option<(String, String)>,
}

/// What reads the answers aloud.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    /// The computer's own voice: immediate, one voice per language.
    Local,
    /// Blablador's Drama 3: slower, a voice of its own.
    Drama,
}

impl Shared {
    fn new(language: Option<String>, engine: Engine) -> Shared {
        Shared {
            mode: Mode::Listening,
            level: 0.0,
            trouble: None,
            quiet_until: Instant::now(),
            spoken: VecDeque::new(),
            speaking: false,
            hush: false,
            silenced: false,
            stop: false,
            streaming: false,
            discard: false,
            muted: false,
            busy: false,
            language: language.filter(|l| !l.is_empty()),
            engine,
            local_voice: None,
            reply_language: None,
            reference: None,
        }
    }

    fn set(&mut self, mode: Mode) {
        // Nothing overrides speaking but the end of it.
        if self.speaking && mode != Mode::Speaking && mode != Mode::Listening {
            return;
        }
        self.mode = mode;
    }

    fn remember(&mut self, text: &str) {
        for w in words(text) {
            self.spoken.push_back(w);
        }
        while self.spoken.len() > SPOKEN_MEMORY {
            self.spoken.pop_front();
        }
    }
}

/// Voice mode: two threads, one listening and one speaking, and the handle the chat holds.
pub struct Voice {
    shared: Arc<Mutex<Shared>>,
    sentences: Option<Sender<String>>,
    cutter: Cutter,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Voice {
    /// Opens the microphone and the loudspeaker. `sink` is where a heard turn goes: the same
    /// channel the keyboard writes to, so a spoken question is a typed one by the time the chat
    /// sees it. `cancel` is the agent's stop flag, set when the user talks over the answer.
    pub fn start(
        endpoint: &str,
        key: String,
        language: Option<String>,
        engine: Engine,
        voice: Option<String>,
        sink: Sender<Option<String>>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Voice, String> {
        if key.is_empty() {
            return Err("No API key. Run `bla login`.".into());
        }
        // Ask for the microphone here, where the answer can be given back to the user: once the
        // listening thread is running, all a missing device does is make voice mode never hear
        // anything.
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or("No microphone.")?;
        device.default_input_config().map_err(|e| format!("microphone: {e}"))?;
        let api = Api::new(endpoint, key);
        let shared = Arc::new(Mutex::new(Shared::new(language, engine)));
        let (sentences, queue) = channel();
        let mut threads = Vec::new();
        {
            let shared = shared.clone();
            let api = api.clone();
            threads.push(
                std::thread::Builder::new()
                    .name("bla-listen".into())
                    .spawn(move || listen(shared, api, sink, cancel))
                    .map_err(|e| format!("voice: {e}"))?,
            );
        }
        {
            let shared = shared.clone();
            threads.push(
                std::thread::Builder::new()
                    .name("bla-speak".into())
                    .spawn(move || speak(shared, api, voice, queue))
                    .map_err(|e| format!("voice: {e}"))?,
            );
        }
        Ok(Voice { shared, sentences: Some(sentences), cutter: Cutter::default(), threads })
    }

    /// A handle the drawing and keyboard threads can hold: what to show, and Esc.
    pub fn watch(&self) -> Watch {
        Watch(self.shared.clone())
    }

    /// A piece of the answer as it streams; whole sentences are handed to Drama 3 at once.
    pub fn feed(&mut self, text: &str) {
        {
            // Once the user stopped this answer (Esc or a stop word), the rest of it stays unsaid.
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if !s.streaming {
                // A new answer: its own language is found again.
                s.reply_language = None;
            }
            s.streaming = true;
            if s.silenced {
                drop(s);
                self.cutter.clear();
                return;
            }
        }
        for sentence in self.cutter.feed(text) {
            self.send(sentence);
        }
    }

    /// The answer ended: say what is left over, unless the user cut it off.
    pub fn end_reply(&mut self) {
        {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.streaming = false;
            if s.silenced {
                // The next answer is spoken again.
                s.silenced = false;
                drop(s);
                self.cutter.clear();
                return;
            }
        }
        if let Some(rest) = self.cutter.flush() {
            self.send(rest);
        }
    }

    fn send(&mut self, sentence: String) {
        if let Some(tx) = &self.sentences {
            let _ = tx.send(sentence);
        }
    }

    /// Closes the microphone now and the loudspeaker once it has said what it was given: a goodbye is heard.
    pub fn finish(mut self) {
        self.shared.lock().unwrap_or_else(|e| e.into_inner()).muted = true;
        self.sentences = None;
        if let Some(speaker) = self.threads.pop() {
            let _ = speaker.join();
        }
        self.shut();
    }

    /// Closes the microphone and the loudspeaker.
    pub fn stop(mut self) {
        self.shut();
    }

    fn shut(&mut self) {
        {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.stop = true;
            s.hush = true;
        }
        self.sentences = None;
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            self.shut();
        }
    }
}

/// The threads that draw the screen and read the keyboard hold this: it shows what voice mode is
/// doing and lets Esc stop it, without either of them owning the microphone.
#[derive(Clone)]
pub struct Watch(Arc<Mutex<Shared>>);

impl Watch {
    pub fn status(&self) -> Status {
        let s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        Status { mode: shown(&s), level: if s.muted { 0.0 } else { s.level } }
    }

    /// The chat started or finished a request. While one runs the microphone waits: only a stop word counts.
    pub fn set_busy(&self, busy: bool) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).busy = busy;
    }

    /// Ctrl-T: turns the microphone off or back on, and says which it is now (true: muted). Whatever was
    /// being heard when it goes off is dropped.
    pub fn toggle_mute(&self) -> bool {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.muted = !s.muted;
        if s.muted {
            s.discard = true;
        }
        s.muted
    }

    /// Esc while the user is talking or Whisper has the turn: that turn is dropped and nothing else is
    /// stopped. False when there was no turn to drop, so Esc goes on to the request or the voice.
    pub fn drop_turn(&self) -> bool {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !s.speaking && matches!(s.mode, Mode::Hearing | Mode::Transcribing) {
            s.discard = true;
            s.mode = Mode::Listening;
            return true;
        }
        false
    }

    pub fn hush(&self) {
        hush(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// What went wrong, once: the chat shows it and it is forgotten.
    pub fn take_trouble(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).trouble.take()
    }

    /// Whether the microphone thread gave up (no microphone, or it stopped working).
    pub fn ended(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).stop
    }
}

/// What the status line shows: speaking, hearing and writing down are what is happening; otherwise
/// the microphone is off, waiting for an answer, or listening for the next question.
fn shown(s: &Shared) -> Mode {
    match s.mode {
        Mode::Speaking | Mode::Hearing | Mode::Transcribing => s.mode,
        _ if s.muted => Mode::Muted,
        _ if s.busy => Mode::Waiting,
        _ => Mode::Listening,
    }
}

/// Stop talking now: what is playing and queued goes, and the rest of a streaming answer is not said.
fn hush(s: &mut Shared) {
    s.hush = true;
    s.discard = true;
    if s.streaming {
        s.silenced = true;
    }
}

/// Cuts a streaming answer into things worth saying out loud.
#[derive(Default)]
pub struct Cutter {
    buf: String,
    /// Inside a ``` fence, which is not read aloud.
    fenced: bool,
}

impl Cutter {
    pub fn feed(&mut self, text: &str) -> Vec<String> {
        self.buf.push_str(text);
        let mut out = Vec::new();
        while let Some(end) = self.cut() {
            let piece: String = self.buf.drain(..end).collect();
            if let Some(s) = self.speakable(&piece) {
                out.push(s);
            }
        }
        out
    }

    /// What is left when the answer ends.
    pub fn flush(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.buf);
        self.fenced = false;
        self.speakable(&rest)
    }

    pub fn clear(&mut self) {
        self.buf.clear();
        self.fenced = false;
    }

    /// Where the first complete sentence in the buffer ends, if there is one.
    fn cut(&self) -> Option<usize> {
        let bytes: Vec<char> = self.buf.chars().collect();
        let mut at = 0;
        for (i, c) in bytes.iter().enumerate() {
            at += c.len_utf8();
            let ends = match c {
                '\n' => true,
                // A full stop only counts with a space after it: not 3.8 Å, not alias-fast.
                '.' | '!' | '?' | ':' | ';' => bytes.get(i + 1).map_or(true, |n| n.is_whitespace()),
                _ => false,
            };
            if ends && at >= 2 {
                return Some(at);
            }
        }
        // A very long line with no punctuation is said anyway rather than waiting for the end.
        if self.buf.len() > MAX_SPOKEN {
            return Some(self.buf.len());
        }
        None
    }

    /// Markdown as speech: no fences, no bullets, no decoration. None when there is nothing to say.
    fn speakable(&mut self, piece: &str) -> Option<String> {
        let trimmed = piece.trim();
        if trimmed.starts_with("```") {
            self.fenced = !self.fenced;
            return Some("Code, on the screen.".into()).filter(|_| self.fenced);
        }
        if self.fenced {
            return None;
        }
        let mut text = String::new();
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '*' | '_' | '`' | '#' | '>' | '|' => {}
                '\\' => {
                    chars.next();
                }
                _ => text.push(c),
            }
        }
        let text = text.trim().trim_start_matches(['-', '+']).trim().to_string();
        if text.chars().all(|c| !c.is_alphanumeric()) {
            return None;
        }
        Some(crate::util::clip(&text, MAX_SPOKEN).to_string())
    }
}

/// The words of a piece of text, lowercase, for the echo test.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(|w| w.to_lowercase()).collect()
}

/// What the user said after the tail of our own voice in one turn, or None when it is all ours. Our echo is what we
/// said, in the order we said it, ending where we stopped: the turn is followed along our last words (a word Whisper
/// dropped or wrote down wrong is passed over), and what comes after the last one it matched is the user's, if that
/// is at least `KEPT_WORDS` words.
pub fn after_echo(text: &str, spoken: &VecDeque<String>) -> Option<String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let heard: Vec<(usize, String)> = tokens.iter().enumerate().flat_map(|(i, t)| words(t).into_iter().map(move |w| (i, w))).collect();
    let ours: Vec<&String> = spoken.iter().collect();
    // Where the echo starts: one of the first two words heard, somewhere in what we said lately. Every place they
    // occur is tried, and the one that follows our words furthest wins.
    let recent = ours.len().saturating_sub(heard.len() + 40);
    let mut cut = 0;
    for (first, (_, w)) in heard.iter().take(2).enumerate() {
        for start in (recent..ours.len()).filter(|&j| same(w, ours[j])) {
            let (mut j, mut misses, mut reach) = (start, 0, 0);
            for (token, w) in heard.iter().skip(first) {
                if j >= ours.len() {
                    break;
                }
                match (j..(j + 6).min(ours.len())).find(|&k| same(w, ours[k])) {
                    Some(k) => {
                        j = k + 1;
                        misses = 0;
                        reach = token + 1;
                    }
                    None => {
                        misses += 1;
                        if misses > 2 {
                            break;
                        }
                    }
                }
            }
            cut = cut.max(reach);
        }
    }
    let rest = &tokens[cut.min(tokens.len())..];
    // What is left must not be more of ours the alignment lost its way in. A follow-up uses our words ("why was this
    // inquiry shelved?"), so that is no test; our echo says them in our order, so it is: most of its words come in
    // pairs we said one after the other.
    let left: Vec<String> = rest.iter().flat_map(|t| words(t)).collect();
    (left.len() >= KEPT_WORDS && in_our_order(&left, &ours) < ECHO_SHARE).then(|| rest.join(" "))
}

/// The share of these words that stand next to a neighbour the way they stood in what we said.
fn in_our_order(heard: &[String], ours: &[&String]) -> f32 {
    if heard.is_empty() {
        return 0.0;
    }
    let pair = |a: &str, b: &str| ours.windows(2).any(|w| same(a, w[0]) && same(b, w[1]));
    let ordered = (0..heard.len())
        .filter(|&i| (i + 1 < heard.len() && pair(&heard[i], &heard[i + 1])) || (i > 0 && pair(&heard[i - 1], &heard[i])))
        .count();
    ordered as f32 / heard.len() as f32
}

/// The same word, or one Whisper could have written down for it: the same start ("angstrom"/"angstroms").
fn same(a: &str, b: &str) -> bool {
    let stem = |w: &str| w.chars().take(5).collect::<String>();
    a == b || (a.chars().count() >= 4 && b.chars().count() >= 4 && stem(a) == stem(b))
}

/// Whether what was heard is the loudspeaker: most of its words are words we just said.
pub fn is_echo(heard: &[String], spoken: &VecDeque<String>) -> bool {
    if heard.is_empty() {
        return true;
    }
    // "Beleza!" after bla said "Belezinha" is the user answering: a turn of a word or two is never
    // taken for the room (the echo of our own speech is ignored while we speak anyway).
    if heard.len() < 3 {
        return false;
    }
    // In our order, not merely our words: a follow-up question is made of the answer's words too.
    in_our_order(heard, &spoken.iter().collect::<Vec<_>>()) >= ECHO_SHARE
}

/// A short turn with a stop word in it, in any language bla knows: "stop", "para!", "chega já",
/// "그만해", "די". It stops the answer and is never sent as a question.
pub fn is_stop(heard: &[String]) -> bool {
    !heard.is_empty() && heard.len() <= STOP_TURN_WORDS && heard.iter().any(|w| STOP_WORDS.contains(&w.as_str()))
}

/// Which language to write a turn down in, given the conversation's and the one Whisper heard:
/// (the conversation's language from now on, whether to transcribe again in it).
pub fn settle_language(ours: Option<&str>, heard_in: Option<&str>, words: usize) -> (Option<String>, bool) {
    match (ours, heard_in) {
        // A short first turn doesn't settle it: "Is Bolsonaro alive?" is heard as Portuguese for the name in it.
        (None, Some(l)) if words >= SWITCH_WORDS => (Some(l.to_string()), false),
        (None, _) => (None, false),
        (Some(o), Some(l)) if o != l && words >= SWITCH_WORDS => (Some(l.to_string()), false),
        (Some(o), Some(l)) if o != l => (Some(o.to_string()), true),
        (o, _) => (o.map(str::to_string), false),
    }
}

/// The language a piece of text is written in, from its script or its most common small words; None when it doesn't
/// say clearly (a name, a number, a word or two).
pub fn language_of(text: &str) -> Option<&'static str> {
    let script = |range: &dyn Fn(char) -> bool| text.chars().filter(|&c| range(c)).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count().max(1);
    for (lang, range) in [
        ("ru", &(|c: char| ('\u{400}'..='\u{4ff}').contains(&c)) as &dyn Fn(char) -> bool),
        ("he", &|c: char| ('\u{590}'..='\u{5ff}').contains(&c)),
        ("ar", &|c: char| ('\u{600}'..='\u{6ff}').contains(&c)),
        ("ko", &|c: char| ('\u{ac00}'..='\u{d7af}').contains(&c)),
        ("ja", &|c: char| ('\u{3040}'..='\u{30ff}').contains(&c)),
        ("zh", &|c: char| ('\u{4e00}'..='\u{9fff}').contains(&c)),
    ] {
        if script(range) * 2 > letters {
            return Some(lang);
        }
    }
    const SMALL: &[(&str, &[&str])] = &[
        ("en", &["the", "and", "is", "of", "to", "in", "it", "that", "for", "was", "his", "with", "this", "are", "you", "on", "not", "but", "be", "has", "have", "what", "after"]),
        ("pt", &["o", "os", "as", "de", "do", "da", "dos", "das", "que", "não", "é", "em", "um", "uma", "com", "para", "por", "ele", "ela", "mas", "foi", "está", "isso", "no", "na", "você"]),
        ("es", &["el", "los", "las", "de", "del", "que", "no", "es", "en", "un", "una", "con", "para", "por", "pero", "fue", "está", "y", "lo", "se", "usted"]),
        ("fr", &["le", "la", "les", "de", "des", "du", "que", "ne", "pas", "est", "en", "un", "une", "et", "pour", "avec", "il", "elle", "vous", "nous", "mais", "dans", "sur"]),
        ("de", &["der", "die", "das", "und", "ist", "nicht", "ein", "eine", "mit", "zu", "den", "dem", "von", "für", "sie", "er", "es", "auf", "ich", "auch", "aber"]),
        ("it", &["il", "lo", "gli", "di", "che", "non", "è", "un", "una", "con", "per", "ma", "del", "della", "sono", "anche", "questo", "ha"]),
        ("nl", &["de", "het", "een", "en", "van", "dat", "niet", "is", "met", "voor", "op", "ook", "maar", "zijn", "je", "wat"]),
    ];
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    let mut scores: Vec<(&str, usize)> = SMALL.iter().map(|(l, small)| (*l, words.iter().filter(|w| small.contains(&w.as_str())).count())).collect();
    scores.sort_by(|a, b| b.1.cmp(&a.1));
    let (best, second) = (scores[0], scores[1]);
    (best.1 >= 2 && best.1 > second.1).then_some(best.0)
}

// ── the microphone ───────────────────────────────────────────────────────────

fn listen(shared: Arc<Mutex<Shared>>, api: Api, sink: Sender<Option<String>>, cancel: Arc<AtomicBool>) {
    let heard: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let stream = match input_stream(heard.clone()) {
        Ok(s) => s,
        Err(e) => {
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            s.trouble = Some(e);
            s.stop = true;
            return;
        }
    };
    if let Err(e) = stream.play() {
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        s.trouble = Some(format!("microphone: {e}"));
        s.stop = true;
        return;
    }

    let mut pending: Vec<f32> = Vec::new();
    let mut speech: Vec<f32> = Vec::new();
    let mut preroll: VecDeque<f32> = VecDeque::new();
    let preroll_max = (PREROLL.as_secs_f32() * WHISPER_RATE as f32) as usize;
    let mut floor = 0.01f32;
    let mut last_voiced = Instant::now();
    let mut started: Option<Instant> = None;
    // bla spoke at some moment of the turn being heard (it may have stopped by the time it ends).
    let mut over_speech = false;

    loop {
        if shared.lock().unwrap_or_else(|e| e.into_inner()).stop {
            break;
        }
        {
            let mut buf = heard.lock().unwrap_or_else(|e| e.into_inner());
            pending.append(&mut buf);
        }
        {
            // Esc while the user talks: drop what was heard so far.
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            if s.discard {
                s.discard = false;
                if started.is_some() {
                    started = None;
                    speech.clear();
                    preroll.clear();
                    over_speech = false;
                    s.set(Mode::Listening);
                    drop(s);
                    log("-> dropped (Esc while talking)");
                }
            }
        }
        if shared.lock().unwrap_or_else(|e| e.into_inner()).muted {
            // Off: the sound is thrown away as it comes, and a turn cut by the mute was dropped above.
            pending.clear();
            preroll.clear();
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        // Sound waits here while Whisper has the turn before; each frame is judged by when it was heard, not by when
        // it is looked at, or the tail of a long answer read meanwhile counts as heard after bla stopped speaking.
        let read_at = Instant::now();
        while pending.len() >= FRAME {
            let frame: Vec<f32> = pending.drain(..FRAME).collect();
            let heard_at = read_at.checked_sub(Duration::from_secs_f32(pending.len() as f32 / WHISPER_RATE as f32)).unwrap_or(read_at);
            let rms = (frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32).sqrt();
            // The floor follows the quiet of the room, never the talking.
            if started.is_none() && rms < floor * 2.0 {
                floor = floor * 0.95 + rms * 0.05;
            }
            let threshold = (floor * 4.0).max(0.008);
            {
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                s.level = (rms / threshold.max(1e-6) / 3.0).clamp(0.0, 1.0);
            }
            if started.is_some() || rms > threshold {
                let s = shared.lock().unwrap_or_else(|e| e.into_inner());
                over_speech |= s.speaking || s.busy || heard_at < s.quiet_until;
            }
            if rms > threshold {
                if started.is_none() {
                    started = Some(Instant::now());
                    speech.extend(preroll.iter().copied());
                    shared.lock().unwrap_or_else(|e| e.into_inner()).set(Mode::Hearing);
                }
                last_voiced = Instant::now();
            }
            match started {
                Some(begin) => {
                    speech.extend_from_slice(&frame);
                    let long = begin.elapsed() > MAX_SPEECH;
                    if long || last_voiced.elapsed() > SILENCE {
                        let turn = std::mem::take(&mut speech);
                        started = None;
                        preroll.clear();
                        let heard_over_speech = over_speech;
                        over_speech = false;
                        let over_speech = heard_over_speech;
                        let seconds = turn.len() as f32 / WHISPER_RATE as f32;
                        if Duration::from_secs_f32(seconds) >= MIN_SPEECH {
                            turn_heard(&shared, &api, &sink, &cancel, turn, over_speech);
                        } else {
                            shared.lock().unwrap_or_else(|e| e.into_inner()).set(Mode::Listening);
                        }
                    }
                }
                None => {
                    preroll.extend(frame.iter().copied());
                    while preroll.len() > preroll_max {
                        preroll.pop_front();
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = stream.pause();
}

/// The most voice.log grows to before it starts again, the previous one kept as voice.log.1.
const VOICE_LOG_LIMIT: u64 = 1024 * 1024;

/// With BLA_VOICE_LOG=1, one line in ~/.bla/voice.log for every turn heard and every sentence said, so a turn that
/// went wrong can be looked at afterwards (what Whisper wrote, whether bla was speaking, what was done). Off by
/// default: it is a transcript of what was said in the room.
fn log(line: &str) {
    if std::env::var_os("BLA_VOICE_LOG").is_none_or(|v| v != "1") {
        return;
    }
    write_log(&crate::util::bla_home().join("voice.log"), line);
}

fn write_log(path: &std::path::Path, line: &str) {
    use std::io::Write;
    // The listening and the speaking thread both write: one at a time, so a log is rolled over once.
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(path).is_ok_and(|m| m.len() > VOICE_LOG_LIMIT) {
        let old = path.with_extension("log.1");
        if std::fs::rename(path, &old).is_ok() {
            narrow(&old);
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // A log from before keeps its old mode through open, so it is narrowed too.
    narrow(path);
    if let Ok(mut f) = options.open(path) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let _ = writeln!(f, "{now} {line}");
    }
}

/// Makes a file readable by its user only (on Unix; Windows keeps a user's files to them).
fn narrow(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// A short sound after a stop word, so the user knows bla stopped on purpose and not by accident. Shorter than `MIN_SPEECH`, so the microphone never takes it for a turn. Played by the system's own player
/// and sounds; silent where there are none.
#[derive(Clone, Copy)]
enum Chime {
    Stopped,
}

fn chime(kind: Chime) {
    #[cfg(target_os = "macos")]
    let (program, args): (&str, Vec<String>) = (
        "afplay",
        vec!["-v".into(), "0.5".into(), match kind {
            Chime::Stopped => "/System/Library/Sounds/Pop.aiff".into(),
        }],
    );
    #[cfg(target_os = "linux")]
    let (program, args): (&str, Vec<String>) = (
        "paplay",
        vec![match kind {
            Chime::Stopped => "/usr/share/sounds/freedesktop/stereo/dialog-information.oga".into(),
        }],
    );
    #[cfg(target_os = "windows")]
    let (program, args): (&str, Vec<String>) = (
        "powershell",
        vec!["-NoProfile".into(), "-Command".into(), match kind {
            Chime::Stopped => "[System.Media.SystemSounds]::Exclamation.Play()".into(),
        }],
    );
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let (program, args): (&str, Vec<String>) = {
        let _ = kind;
        return;
    };
    let _ = std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// One turn: Whisper, then the guards, then the chat.
fn turn_heard(shared: &Arc<Mutex<Shared>>, api: &Api, sink: &Sender<Option<String>>, cancel: &AtomicBool, turn: Vec<f32>, over_speech: bool) {
    let (busy, overlapped, ours, detail) = {
        let s = shared.lock().unwrap_or_else(|e| e.into_inner());
        let quiet = Instant::now() < s.quiet_until;
        // A request running: what is said now can stop it, never become another question. A turn that overlapped
        // our own voice is the loudspeaker first, and maybe the user after it.
        (s.busy || s.speaking, over_speech || quiet, s.language.clone(),
         format!("speaking_now={} busy={} over_speech={over_speech} in_quiet={quiet}", s.speaking, s.busy))
    };
    let seconds = turn.len() as f32 / WHISPER_RATE as f32;
    shared.lock().unwrap_or_else(|e| e.into_inner()).set(Mode::Transcribing);
    let wav = wav16(&turn, WHISPER_RATE);
    // Whisper says which language it heard; while we speak only a stop word matters, so it
    // listens in every language.
    let (mut text, heard_in) = match api.transcribe_detect(&wav, None) {
        Ok(t) => t,
        Err(e) => {
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            s.trouble = Some(e);
            s.set(Mode::Listening);
            return;
        }
    };
    {
        // Esc while Whisper had it.
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        if s.discard {
            s.discard = false;
            s.set(Mode::Listening);
            drop(s);
            log(&format!("-> dropped (Esc while writing it down) text={text:?}"));
            return;
        }
    }
    let mut heard = words(&text);
    log(&format!("heard {seconds:.1}s {detail} lang={heard_in:?} ours={ours:?} text={text:?}"));
    if is_stop(&heard) {
        log("-> stop");
        chime(Chime::Stopped);
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        s.set(Mode::Listening);
        hush(&mut s);
        drop(s);
        cancel.store(true, Ordering::Relaxed);
        return;
    }
    if busy {
        log("-> ignored (bla was speaking or working)");
        shared.lock().unwrap_or_else(|e| e.into_inner()).set(Mode::Listening);
        return;
    }
    let (language, again) = settle_language(ours.as_deref(), heard_in.as_deref(), heard.len());
    if again {
        if let Ok((t, _)) = api.transcribe_detect(&wav, language.as_deref()) {
            text = t;
            heard = words(&text);
        }
    }
    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
    s.language = language;
    s.set(Mode::Listening);
    if overlapped {
        // The tail of our own voice and the user answering it, heard as one turn: what we said is cut off the
        // front, and what is left is the user's, if it is enough new words to be theirs.
        match after_echo(&text, &s.spoken) {
            Some(rest) => {
                log(&format!("-> echo cut off, kept {rest:?}"));
                text = rest;
            }
            None => {
                log(&format!("-> ignored (only our own voice) text={text:?}"));
                return;
            }
        }
    } else if text.trim().is_empty() || (Instant::now() < s.quiet_until + ECHO_AFTER && is_echo(&heard, &s.spoken)) {
        // Long after we spoke the room no longer rings: a turn sharing our words then is the user quoting us.
        log(&format!("-> ignored (echo or empty) again={again} text={text:?}"));
        return;
    }
    drop(s);
    log(&format!("-> sent again={again} text={text:?}"));
    // No sound: the question appears in the chat at once, and a chime on every turn was heard as constant beeping.
    let _ = sink.send(Some(text));
}

/// The default microphone, downmixed to mono and resampled to what Whisper wants.
fn input_stream(into: Arc<Mutex<Vec<f32>>>) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("No microphone.")?;
    let config = device.default_input_config().map_err(|e| format!("microphone: {e}"))?;
    let rate = config.sample_rate();
    let channels = config.channels() as usize;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    // Never printed: stderr lands on top of the drawn screen (in the input box), and what the audio system reports
    // here — a buffer underrun as a sentence starts — is a blip it recovers from by itself.
    let trouble = |e: cpal::Error| log(&format!("microphone: {e}"));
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
        let mut buf = into.lock().unwrap_or_else(|e| e.into_inner());
        buf.extend(out);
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
        other => return Err(format!("The microphone speaks {other}, which bla can't read.")),
    };
    stream.map_err(|e| format!("microphone: {e}"))
}

// ── the loudspeaker ──────────────────────────────────────────────────────────

fn speak(shared: Arc<Mutex<Shared>>, api: Api, voice: Option<String>, queue: Receiver<String>) {
    let play: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let (stream, rate, channels) = match output_stream(play.clone()) {
        Ok(s) => s,
        Err(e) => {
            // Without a loudspeaker bla still listens; it just can't answer out loud.
            shared.lock().unwrap_or_else(|e| e.into_inner()).trouble = Some(e);
            return;
        }
    };
    let _ = stream.play();
    // The next sentence is made while the one before it plays, so there is no silence between them: the
    // loudspeaker buffer is fed as sentences come, and bla stops "speaking" only once it has run dry with
    // nothing more queued.
    loop {
        if shared.lock().unwrap_or_else(|e| e.into_inner()).stop {
            break;
        }
        match queue.recv_timeout(Duration::from_millis(30)) {
            Ok(sentence) => {
                if drain(&shared, &queue, &play) {
                    continue;
                }
                let audio = match synthesize(&shared, &api, voice.as_deref(), &sentence) {
                    Ok(a) => a,
                    Err(e) => {
                        shared.lock().unwrap_or_else(|e| e.into_inner()).trouble = Some(e);
                        continue;
                    }
                };
                if drain(&shared, &queue, &play) {
                    continue;
                }
                {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    s.speaking = true;
                    s.mode = Mode::Speaking;
                    s.remember(&sentence);
                }
                log(&format!("say start {:.1}s {sentence:?}", audio.0.len() as f32 / audio.1 as f32));
                play.lock().unwrap_or_else(|e| e.into_inner()).extend(resample(&audio.0, audio.1, rate, channels));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // Esc or a stop word between sentences; otherwise, the end of what there was to say.
                if drain(&shared, &queue, &play) {
                    continue;
                }
                let empty = play.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                if s.speaking && empty {
                    s.speaking = false;
                    s.quiet_until = Instant::now() + AFTER_SPEAKING;
                    s.mode = Mode::Listening;
                    drop(s);
                    log("say end");
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // Nothing more will come: what is already in the loudspeaker is said to the end, unless hushed.
                while !play.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                    let s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    if s.hush || s.stop {
                        break;
                    }
                    drop(s);
                    std::thread::sleep(Duration::from_millis(30));
                }
                break;
            }
        }
    }
    let _ = stream.pause();
}

/// One sentence as sound, by the engine chosen: the local voice in the conversation's language
/// (Drama 3 when the computer has none), or Drama 3 with its first sentence as the reference.
fn synthesize(shared: &Arc<Mutex<Shared>>, api: &Api, voice: Option<&str>, sentence: &str) -> Result<(Vec<f32>, u32), String> {
    let (engine, language, cached, reference) = {
        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
        // One voice for the whole answer: the language of its first sentence that says which it is.
        if s.reply_language.is_none() {
            s.reply_language = language_of(sentence).map(str::to_string);
        }
        let language = s.reply_language.clone().or_else(|| s.language.clone());
        (s.engine, language, s.local_voice.clone(), s.reference.clone())
    };
    if engine == Engine::Local {
        let picked = match cached {
            Some((for_language, picked)) if for_language == language => picked,
            _ => {
                let picked = language.as_deref().and_then(local::voice_for);
                shared.lock().unwrap_or_else(|e| e.into_inner()).local_voice = Some((language.clone(), picked.clone()));
                picked
            }
        };
        match local::speak(sentence, picked.as_deref(), language.as_deref()) {
            Ok(wav) => return decode(&wav),
            // No speech on this computer: Drama 3 reads it, and keeps reading.
            Err(e) => {
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                s.engine = Engine::Drama;
                s.trouble = Some(format!("{e}; Drama 3 reads the answers instead."));
            }
        }
    }
    let bytes = api.speech_with(sentence, voice, if voice.is_some() { None } else { reference.as_ref() })?;
    let audio = decode(&bytes)?;
    if voice.is_none() && reference.is_none() && bytes.starts_with(b"RIFF") {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        shared.lock().unwrap_or_else(|e| e.into_inner()).reference = Some((encoded, sentence.to_string()));
    }
    Ok(audio)
}

/// The computer's own speech, to a WAV file.
mod local {
    use std::process::Command;

    /// A temporary file of our own.
    fn temp(ext: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("bla-say-{}.{ext}", crate::util::random_hex(8)))
    }

    /// The best installed voice for a language: on the Mac an Enhanced or Premium one, else one of
    /// the ordinary voices, never the novelty ones; Brazilian for pt, American for en.
    #[cfg(target_os = "macos")]
    pub fn voice_for(language: &str) -> Option<String> {
        let out = Command::new("say").args(["-v", "?"]).output().ok()?;
        pick_voice(&String::from_utf8_lossy(&out.stdout), language)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn voice_for(_language: &str) -> Option<String> {
        None
    }

    /// From `say -v ?` lines ("Luciana   pt_BR   # Olá…").
    pub fn pick_voice(listing: &str, language: &str) -> Option<String> {
        const NOVELTY: &[&str] = &[
            "Albert", "Bad News", "Bahh", "Bells", "Boing", "Bubbles", "Cellos", "Good News", "Jester", "Organ", "Superstar", "Trinoids", "Whisper", "Wobble",
            "Zarvox", "Junior", "Ralph", "Fred", "Kathy", "Eddy", "Flo", "Grandma", "Grandpa", "Reed", "Rocko", "Sandy", "Shelley",
        ];
        let preferred = match language {
            "pt" => "pt_BR",
            "en" => "en_US",
            "zh" => "zh_CN",
            "es" => "es_ES",
            "fr" => "fr_FR",
            "de" => "de_DE",
            _ => "",
        };
        let mut best: Option<(i32, String)> = None;
        for line in listing.lines() {
            let Some((left, _)) = line.split_once('#') else { continue };
            let mut parts: Vec<&str> = left.split_whitespace().collect();
            let Some(locale) = parts.pop() else { continue };
            if !locale.contains('_') || !locale.to_lowercase().starts_with(&format!("{language}_")) {
                continue;
            }
            let name = parts.join(" ");
            let base = name.split(" (").next().unwrap_or(&name);
            if NOVELTY.contains(&base) {
                continue;
            }
            let mut score = if name.contains("Premium") { 4 } else if name.contains("Enhanced") { 3 } else { 2 };
            if locale == preferred {
                score += 10;
            }
            if best.as_ref().map_or(true, |(s, _)| score > *s) {
                best = Some((score, name));
            }
        }
        best.map(|(_, n)| n)
    }

    pub fn speak(text: &str, voice: Option<&str>, language: Option<&str>) -> Result<Vec<u8>, String> {
        let out = temp("wav");
        let result = run(text, voice, language, &out);
        let bytes = result.and_then(|_| std::fs::read(&out).map_err(|e| format!("local voice: {e}")));
        let _ = std::fs::remove_file(&out);
        bytes
    }

    #[cfg(target_os = "macos")]
    fn run(text: &str, voice: Option<&str>, _language: Option<&str>, out: &std::path::Path) -> Result<(), String> {
        let mut cmd = Command::new("say");
        if let Some(v) = voice {
            cmd.args(["-v", v]);
        }
        cmd.arg("-o").arg(out).arg("--data-format=LEI16@22050").arg("--").arg(text);
        check(cmd.output())
    }

    #[cfg(target_os = "linux")]
    fn run(text: &str, _voice: Option<&str>, language: Option<&str>, out: &std::path::Path) -> Result<(), String> {
        let voice = match language {
            Some("pt") => "pt-br".to_string(),
            Some(l) => l.to_string(),
            None => "en".to_string(),
        };
        for program in ["espeak-ng", "espeak"] {
            if let Ok(o) = Command::new(program).args(["-v", &voice, "-w"]).arg(out).arg("--").arg(text).output() {
                return check(Ok(o));
            }
        }
        Err("No local voice (install espeak-ng)".into())
    }

    #[cfg(target_os = "windows")]
    fn run(text: &str, _voice: Option<&str>, language: Option<&str>, out: &std::path::Path) -> Result<(), String> {
        let input = temp("txt");
        std::fs::write(&input, text).map_err(|e| format!("local voice: {e}"))?;
        let culture = match language {
            Some("pt") => "pt-BR".to_string(),
            Some("en") => "en-US".to_string(),
            Some(l) => l.to_string(),
            None => String::new(),
        };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             if ('{culture}') {{ try {{ $s.SelectVoiceByHints('NotSet', 'NotSet', 0, [Globalization.CultureInfo]'{culture}') }} catch {{}} }}; \
             $s.SetOutputToWaveFile('{}'); $s.Speak([IO.File]::ReadAllText('{}')); $s.Dispose()",
            out.display(),
            input.display()
        );
        let result = check(Command::new("powershell").args(["-NoProfile", "-Command", &script]).output());
        let _ = std::fs::remove_file(&input);
        result
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    fn run(_text: &str, _voice: Option<&str>, _language: Option<&str>, _out: &std::path::Path) -> Result<(), String> {
        Err("No local voice on this system".into())
    }

    #[allow(dead_code)]
    fn check(output: std::io::Result<std::process::Output>) -> Result<(), String> {
        match output {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(format!("local voice: {}", String::from_utf8_lossy(&o.stderr).trim())),
            Err(e) => Err(format!("local voice: {e}")),
        }
    }
}

#[cfg(test)]
pub use local::pick_voice;

/// True when we were told to be quiet: what is queued and what is playing both go.
fn drain(shared: &Arc<Mutex<Shared>>, queue: &Receiver<String>, play: &Arc<Mutex<VecDeque<f32>>>) -> bool {
    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
    if !s.hush {
        return false;
    }
    s.hush = false;
    s.speaking = false;
    s.quiet_until = Instant::now() + AFTER_SPEAKING;
    s.mode = Mode::Listening;
    drop(s);
    play.lock().unwrap_or_else(|e| e.into_inner()).clear();
    while queue.try_recv().is_ok() {}
    true
}

fn output_stream(from: Arc<Mutex<VecDeque<f32>>>) -> Result<(cpal::Stream, u32, usize), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("No loudspeaker.")?;
    let config = device.default_output_config().map_err(|e| format!("loudspeaker: {e}"))?;
    let rate = config.sample_rate();
    let channels = config.channels() as usize;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    // Never printed: stderr lands on top of the drawn screen (in the input box), and what the audio system reports
    // here — a buffer underrun as a sentence starts — is a blip it recovers from by itself.
    let trouble = |e: cpal::Error| log(&format!("loudspeaker: {e}"));
    let next = move |n: usize| -> Vec<f32> {
        let mut buf = from.lock().unwrap_or_else(|e| e.into_inner());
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
        other => return Err(format!("The loudspeaker speaks {other}, which bla can't write.")),
    };
    stream.map(|s| (s, rate, channels)).map_err(|e| format!("loudspeaker: {e}"))
}

/// Mono at one rate to interleaved frames at another, straight lines between the samples.
fn resample(samples: &[f32], from: u32, to: u32, channels: usize) -> Vec<f32> {
    if samples.is_empty() {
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

// ── sound files ──────────────────────────────────────────────────────────────

/// Mono 16-bit PCM in a WAV wrapper, which is what /audio/transcriptions takes.
pub fn wav16(samples: &[f32], rate: u32) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend(b"RIFF");
    out.extend(((36 + data.len()) as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes()); // the size of this block
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes()); // bytes a second
    out.extend(2u16.to_le_bytes()); // bytes a frame
    out.extend(16u16.to_le_bytes()); // bits a sample
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// Whatever Drama 3 sent back, as mono samples and their rate. WAV when the service honours
/// `response_format`, MP3 when it doesn't.
pub fn decode(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.starts_with(b"RIFF") {
        return decode_wav(bytes);
    }
    decode_mp3(bytes)
}

fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let u16at = |at: usize| -> u16 { u16::from_le_bytes([bytes[at], bytes[at + 1]]) };
    let u32at = |at: usize| -> u32 { u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) };
    if bytes.len() < 44 || &bytes[8..12] != b"WAVE" {
        return Err("The speech came back in a sound file bla can't read.".into());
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
            let end = (body + size).min(bytes.len());
            let raw = &bytes[body..end];
            let samples: Vec<f32> = match (bits, float) {
                (16, false) => raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / i16::MAX as f32).collect(),
                (32, true) => raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
                (32, false) => raw.chunks_exact(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / i32::MAX as f32).collect(),
                (8, false) => raw.iter().map(|b| (*b as f32 - 128.0) / 128.0).collect(),
                _ => return Err(format!("The speech came back as {bits}-bit sound, which bla can't read.")),
            };
            let mono = samples.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();
            return Ok((mono, rate.max(1)));
        }
        at = body + size + (size & 1);
    }
    Err("The speech came back empty.".into())
}

fn decode_mp3(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let unreadable = |e: &dyn std::fmt::Display| format!("The speech came back in a sound file bla can't read: {e}");
    let source = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let mut format = symphonia::default::get_probe()
        .probe(&hint, source, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| unreadable(&e))?;
    let track = format.default_track(TrackType::Audio).ok_or("The speech came back empty.")?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("The speech came back empty.")?;
    let mut rate = params.sample_rate.unwrap_or(24_000);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| unreadable(&e))?;
    let mut out: Vec<f32> = Vec::new();
    let mut frame: Vec<f32> = Vec::new();
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        rate = decoded.spec().rate();
        let channels = decoded.spec().channels().count().max(1);
        frame.resize(decoded.samples_interleaved(), 0.0);
        decoded.copy_to_slice_interleaved(&mut frame);
        out.extend(frame.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
    }
    if out.is_empty() {
        return Err("The speech came back empty.".into());
    }
    Ok((out, rate))
}

// ── the service ──────────────────────────────────────────────────────────────

#[derive(Clone)]
struct Api {
    endpoint: String,
    key: String,
    agent: ureq::Agent,
}

impl Api {
    fn new(endpoint: &str, key: String) -> Api {
        let agent = crate::http::agent(Duration::from_secs(20), Some(Duration::from_secs(120)));
        Api { endpoint: endpoint.trim_end_matches('/').to_string(), key, agent }
    }

    /// A turn from the microphone: its text and the language Whisper heard it in.
    fn transcribe_detect(&self, wav: &[u8], language: Option<&str>) -> Result<(String, Option<String>), String> {
        let value = self.transcription(wav, "turn.wav", "audio/wav", language, true)?;
        let text = value.get("text").and_then(|t| t.as_str()).unwrap_or_default().trim().to_string();
        let heard_in = value.get("language").and_then(|l| l.as_str()).map(|l| iso639_1(l)).filter(|l| !l.is_empty());
        Ok((text, heard_in))
    }

    /// Whisper, for any sound file: a turn from the microphone, or a voice note from somewhere else.
    fn transcribe_file(&self, audio: &[u8], filename: &str, content_type: &str, language: Option<&str>) -> Result<String, String> {
        let value = self.transcription(audio, filename, content_type, language, false)?;
        Ok(value.get("text").and_then(|t| t.as_str()).unwrap_or_default().trim().to_string())
    }

    fn transcription(&self, audio: &[u8], filename: &str, content_type: &str, language: Option<&str>, verbose: bool) -> Result<serde_json::Value, String> {
        let boundary = format!("bla-{}", crate::util::random_hex(16));
        let mut body = Vec::new();
        let field = |name: &str, value: &str, body: &mut Vec<u8>| {
            body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
        };
        field("model", blablador_models::TRANSCRIPTION_MODEL, &mut body);
        if let Some(l) = language.filter(|l| !l.is_empty()) {
            field("language", l, &mut body);
        }
        if verbose {
            field("response_format", "verbose_json", &mut body);
        }
        body.extend(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n").as_bytes(),
        );
        body.extend(audio);
        body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
        let answer = self
            .agent
            .post(&format!("{}/audio/transcriptions", self.endpoint))
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .send(&body[..]);
        let answer = crate::http::check(answer).map_err(|e| format!("Whisper: {e}"))?;
        crate::http::json(answer).map_err(|e| format!("Whisper: {e}"))
    }

    /// Drama 3 as WAV, cloned from `reference` (an earlier sentence of ours) when there is one.
    fn speech_with(&self, text: &str, voice: Option<&str>, reference: Option<&(String, String)>) -> Result<Vec<u8>, String> {
        let mut body = json!({"model": blablador_models::SPEECH_MODEL, "input": text, "response_format": "wav"});
        if let Some(v) = voice.filter(|v| !v.is_empty()) {
            body["voice"] = json!(v);
        } else if let Some((audio, said)) = reference {
            body["references"] = json!([{"audio_path": format!("data:audio/wav;base64,{audio}"), "text": said}]);
        }
        let answer = self
            .agent
            .post(&format!("{}/audio/speech", self.endpoint))
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(body.to_string());
        let answer = crate::http::check(answer).map_err(|e| format!("Drama 3: {e}"))?;
        let bytes = crate::http::bytes(answer).map_err(|e| format!("Drama 3: {e}"))?;
        if bytes.is_empty() {
            return Err("Drama 3 sent nothing back.".into());
        }
        Ok(bytes)
    }

    /// Drama 3. The microphone path asks for WAV (the service may still answer MP3, which `decode`
    /// reads too); somewhere that wants a file to send asks for MP3 instead.
    fn speech_as(&self, text: &str, voice: Option<&str>, format: &str) -> Result<Vec<u8>, String> {
        let mut body = json!({"model": blablador_models::SPEECH_MODEL, "input": text, "response_format": format});
        if let Some(v) = voice.filter(|v| !v.is_empty()) {
            body["voice"] = json!(v);
        }
        let answer = self
            .agent
            .post(&format!("{}/audio/speech", self.endpoint))
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(body.to_string());
        let answer = crate::http::check(answer).map_err(|e| format!("Drama 3: {e}"))?;
        let bytes = crate::http::bytes(answer).map_err(|e| format!("Drama 3: {e}"))?;
        if bytes.is_empty() {
            return Err("Drama 3 sent nothing back.".into());
        }
        Ok(bytes)
    }
}

/// What the model is told while the user is talking rather than typing.
pub const SYSTEM_PROMPT: &str = "The user is talking to you out loud and your answer is read back to them, so write it to be heard: \
short sentences, no lists, no tables, no code blocks, no markdown decoration, no URLs read out character by character. \
Say the one thing that answers them, in at most a few sentences, and offer the detail instead of giving it. \
When you have to show code or a long file, say so in one sentence and put it on the screen rather than reading it out.";

/// The tool the model is given in voice mode to end it.
pub const END_TOOL: &str = "end_voice";
pub const END_TOOL_DESCRIPTION: &str = "End the spoken conversation: the microphone closes and the user goes back to typing. \
Call it when the user means they are done talking or want you to stop listening, however they put it and in any language \
(\"that's all, thanks\", \"you can stop listening\", \"pode desligar\"). Not for \"stop\" alone, which only interrupts your answer, \
and not when they are only talking about listening.";

/// Whisper for a sound file somebody sent, rather than a turn at the microphone.
pub fn transcribe_file(endpoint: &str, key: &str, audio: &[u8], filename: &str, content_type: &str, language: Option<&str>) -> Result<String, String> {
    Api::new(endpoint, key.to_string()).transcribe_file(audio, filename, content_type, language)
}

/// Drama 3 as an MP3 file, for sending somewhere rather than playing here.
pub fn speech_mp3(endpoint: &str, key: &str, text: &str, voice: Option<&str>) -> Result<Vec<u8>, String> {
    Api::new(endpoint, key.to_string()).speech_as(text, voice, "mp3")
}

/// Whisper names languages ("portuguese") in its verbose answer on some servers and codes ("pt")
/// on others; the conversation keeps codes.
pub fn iso639_1(language: &str) -> String {
    let l = language.trim().to_lowercase();
    let code = match l.as_str() {
        "english" => "en", "portuguese" => "pt", "german" => "de", "french" => "fr", "spanish" => "es", "italian" => "it",
        "dutch" => "nl", "hebrew" => "he", "korean" => "ko", "japanese" => "ja", "chinese" => "zh", "russian" => "ru",
        "ukrainian" => "uk", "polish" => "pl", "turkish" => "tr", "arabic" => "ar", "swedish" => "sv", "danish" => "da",
        "norwegian" => "no", "finnish" => "fi", "greek" => "el", "czech" => "cs", "hindi" => "hi",
        other => other,
    };
    code.chars().take(3).collect()
}

#[cfg(test)]
mod tests {

    fn spoken(text: &str) -> VecDeque<String> {
        words(text).into_iter().collect()
    }

    #[test]
    fn a_follow_up_in_our_words_is_the_users_but_our_sentence_is_not() {
        let said = spoken("He's serving 27 years for the coup plot. Today Moraes also shelved the old inquiry into his alleged interference in the Federal Police.");
        assert_eq!(after_echo("Why was this inquiry shelved?", &said).as_deref(), Some("Why was this inquiry shelved?"));
        assert_eq!(after_echo("police. Why was this inquiry shelved?", &said).as_deref(), Some("Why was this inquiry shelved?"));
        assert_eq!(after_echo("Moraes also shelved the old inquiry", &said), None);
    }

    #[test]
    fn the_voice_follows_the_language_of_the_answer() {
        assert_eq!(language_of("Jair Bolsonaro is serving his sentence in closed regime in Brazil for the attempted coup."), Some("en"));
        assert_eq!(language_of("Jair Bolsonaro está cumprindo pena em regime fechado no Brasil, e não deve sair tão cedo."), Some("pt"));
        assert_eq!(language_of("Der Zug fährt heute nicht, aber morgen ist es wieder möglich."), Some("de"));
        assert_eq!(language_of("Жаир Болсонару отбывает наказание."), Some("ru"));
        assert_eq!(language_of("Jair Bolsonaro."), None, "a name says nothing");
    }

    #[test]
    fn the_user_after_our_echo_is_kept_and_our_echo_alone_is_not() {
        let said = spoken("Not much on my side, just ready when you are. What do you want to get into?");
        assert_eq!(
            after_echo("Not much on my side just ready when you are what do you want to get into I want to know what happened to the build", &said).as_deref(),
            Some("I want to know what happened to the build")
        );
        assert_eq!(after_echo("Not much on my side just ready when you're what do you want to get into", &said), None);
        let said = spoken("Because the first message was just a greeting, and the memory tool is for facts worth keeping.");
        assert_eq!(after_echo("Because the first message was just a greeting and the memory tool is for fax worth keeping", &said), None, "one word written down wrong is still ours");
        assert_eq!(after_echo("keeping yes please", &said).as_deref(), Some("yes please"));
        let said = spoken("Notably, this comes weeks after November strikes, and Zelensky is pushing to extend the holiday ceasefire beyond January 8.");
        assert_eq!(after_echo("beyond January 8th.", &said), None, "the tail of a long answer, cut from the turn before");
        let said = spoken("Then the bridge is gone as a link, and Russia would need the ferry; it would take two years to repair it.");
        assert_eq!(after_echo("to repair it.", &said), None);
        let said = spoken("Russia says it's rebuilding: Khusnullin says plans are finalized and crews are working at full speed, but they won't give a timeline.");
        assert_eq!(after_echo("Russia says it's rebuilding, Kuznulin says plans are finalized and crews are working at full speed, but they won't give a timeline.", &said), None);
    }
    #[test]
    fn the_microphone_waits_while_a_request_runs_and_esc_drops_only_a_turn() {
        let watch = Watch(Arc::new(Mutex::new(Shared::new(None, Engine::Local))));
        assert_eq!(watch.status().mode, Mode::Listening);
        watch.set_busy(true);
        assert_eq!(watch.status().mode, Mode::Waiting, "no new question while one is being answered");
        assert!(!watch.drop_turn(), "nothing being heard: Esc goes on to stop the request");
        watch.0.lock().unwrap().mode = Mode::Hearing;
        assert_eq!(watch.status().mode, Mode::Hearing, "a possible stop word is still shown as heard");
        assert!(watch.drop_turn());
        assert!(watch.0.lock().unwrap().discard);
        watch.set_busy(false);
        assert_eq!(watch.status().mode, Mode::Listening);
    }

    #[test]
    fn ctrl_t_mutes_and_drops_what_was_being_heard() {
        let watch = Watch(Arc::new(Mutex::new(Shared::new(None, Engine::Local))));
        watch.0.lock().unwrap().level = 0.7;
        assert!(watch.toggle_mute());
        let status = watch.status();
        assert_eq!(status.mode, Mode::Muted);
        assert_eq!(status.level, 0.0);
        assert!(watch.0.lock().unwrap().discard);
        watch.set_busy(true);
        assert_eq!(watch.status().mode, Mode::Muted, "off beats waiting");
        assert!(!watch.toggle_mute());
        assert_eq!(watch.status().mode, Mode::Waiting);
        watch.0.lock().unwrap().speaking = true;
        watch.0.lock().unwrap().mode = Mode::Speaking;
        assert!(!watch.drop_turn(), "Esc while speaking hushes, it doesn't drop a turn");
    }

    use super::*;

    #[test]
    fn the_voice_log_starts_again_past_its_limit() {
        let dir = std::env::temp_dir().join(format!("bla-voice-{}", crate::util::random_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("voice.log");
        std::fs::write(&path, vec![b'x'; VOICE_LOG_LIMIT as usize + 1]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // As an older bla left it.
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        write_log(&path, "heard: hello");
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(kept.ends_with(" heard: hello\n") && kept.len() < 100, "{kept}");
        assert_eq!(std::fs::metadata(dir.join("voice.log.1")).unwrap().len(), VOICE_LOG_LIMIT + 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(dir.join("voice.log.1")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_old_voice_log_is_narrowed_when_written_to() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bla-voice-{}", crate::util::random_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("voice.log");
        std::fs::write(&path, "1 said: hi\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_log(&path, "heard: again");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("1 said: hi\n"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Both threads write at once: the log rolls over once, and no line is lost.
    #[test]
    fn writers_at_once_roll_the_log_over_once() {
        let dir = std::env::temp_dir().join(format!("bla-voice-{}", crate::util::random_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("voice.log");
        std::fs::write(&path, vec![b'x'; VOICE_LOG_LIMIT as usize + 1]).unwrap();
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || write_log(&path, &format!("line {i}")))
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        assert_eq!(std::fs::metadata(dir.join("voice.log.1")).unwrap().len(), VOICE_LOG_LIMIT + 1, "the full log is kept");
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 8);
        let _ = std::fs::remove_dir_all(dir);
    }
}
