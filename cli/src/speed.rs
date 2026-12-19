//! How fast the model answered: time to the first streamed word and tokens per second after it, plus a sense of
//! congestion from how the latest first-word time compares with that model's recent ones.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

/// How many first-token times are kept per model.
const SAMPLES: usize = 20;

/// One turn's latency and throughput.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    /// From sending the turn's first request to its first streamed text or reasoning.
    pub first_token: f64,
    /// Output tokens per second of streaming after the first token; None when there was nothing to time.
    pub tokens_per_sec: Option<f64>,
    /// The whole turn, tools included, as the apps show under each reply.
    pub total: Option<f64>,
}

impl Speed {
    pub fn line(&self) -> String {
        let mut s = self.total.map(|t| format!("{} · ", duration(t))).unwrap_or_default();
        s.push_str(&format!("{:.1} s to first word", self.first_token));
        if let Some(t) = self.tokens_per_sec {
            s.push_str(&format!(" · {t:.0} tok/s"));
        }
        s
    }
}

/// Like the apps: 4.2 s, 37 s, 2 min 5 s.
pub fn duration(secs: f64) -> String {
    if secs < 10.0 {
        format!("{secs:.1} s")
    } else if secs < 120.0 {
        format!("{} s", secs.round() as u64)
    } else {
        format!("{} min {} s", secs as u64 / 60, secs as u64 % 60)
    }
}

/// Times gathered over one turn's model requests.
#[derive(Default)]
pub struct Meter {
    first_token: Option<Duration>,
    streaming: Duration,
    tokens: u64,
}

impl Meter {
    /// One request: when its first delta came after sending (None if nothing streamed), how long it streamed
    /// after that, and its output tokens (server usage, else characters / 4).
    pub fn request(&mut self, first: Option<Duration>, after_first: Duration, usage_tokens: Option<u64>, chars: usize) {
        let Some(first) = first else { return };
        if self.first_token.is_none() {
            self.first_token = Some(first);
        }
        self.streaming += after_first;
        self.tokens += usage_tokens.filter(|t| *t > 0).unwrap_or((chars as u64).div_ceil(4));
    }

    pub fn speed(&self) -> Option<Speed> {
        let first = self.first_token?;
        Some(Speed { first_token: first.as_secs_f64(), tokens_per_sec: throughput(self.tokens, self.streaming), total: None })
    }
}

/// Tokens per second, None when the time is too short to mean anything.
pub fn throughput(tokens: u64, streaming: Duration) -> Option<f64> {
    let secs = streaming.as_secs_f64();
    (secs >= 0.05 && tokens > 0).then(|| tokens as f64 / secs)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Congestion {
    Clear,
    Busy,
    Congested,
}

pub fn median(samples: &[f64]) -> f64 {
    let mut v = samples.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Green up to 1.5× the median, yellow up to 3×, red above; nothing with fewer than 3 samples.
pub fn classify(samples: &[f64]) -> Option<Congestion> {
    if samples.len() < 3 {
        return None;
    }
    let latest = *samples.last()?;
    let m = median(samples);
    Some(if latest <= 1.5 * m {
        Congestion::Clear
    } else if latest <= 3.0 * m {
        Congestion::Busy
    } else {
        Congestion::Congested
    })
}

static HISTORY: Mutex<Option<HashMap<String, VecDeque<f64>>>> = Mutex::new(None);

/// Records a model's first-token time and says how congested it looks now.
pub fn record(model: &str, first_token: f64) -> Option<Congestion> {
    let mut h = HISTORY.lock().ok()?;
    let q = h.get_or_insert_with(HashMap::new).entry(model.to_string()).or_default();
    q.push_back(first_token);
    while q.len() > SAMPLES {
        q.pop_front();
    }
    classify(q.make_contiguous())
}

/// How congested a model looked at its last answer.
pub fn congestion(model: &str) -> Option<Congestion> {
    let mut h = HISTORY.lock().ok()?;
    let q = h.as_mut()?.get_mut(model)?;
    classify(q.make_contiguous())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throughput_counts_streaming_after_the_first_token() {
        let mut m = Meter::default();
        m.request(Some(Duration::from_millis(800)), Duration::from_secs(2), Some(100), 0);
        m.request(None, Duration::from_secs(5), Some(999), 0); // nothing streamed: ignored
        m.request(Some(Duration::from_millis(300)), Duration::from_secs(1), None, 200); // 50 tokens from chars
        let s = m.speed().unwrap();
        assert_eq!(s.first_token, 0.8, "the turn's first request");
        assert_eq!(s.tokens_per_sec, Some(50.0));
        assert_eq!(s.line(), "0.8 s to first word · 50 tok/s");
        assert!(Meter::default().speed().is_none());
        assert_eq!(throughput(10, Duration::ZERO), None);
    }

    #[test]
    fn congestion_compares_the_latest_with_the_median() {
        assert_eq!(classify(&[1.0, 1.0]), None);
        assert_eq!(median(&[3.0, 1.0, 2.0, 10.0]), 2.5);
        assert_eq!(classify(&[1.0, 1.0, 1.5]), Some(Congestion::Clear));
        assert_eq!(classify(&[1.0, 1.0, 1.0, 2.5]), Some(Congestion::Busy));
        assert_eq!(classify(&[1.0, 1.0, 1.0, 3.5]), Some(Congestion::Congested));
        for _ in 0..30 {
            record("test-model-x", 1.0);
        }
        assert_eq!(record("test-model-x", 5.0), Some(Congestion::Congested));
        assert_eq!(congestion("test-model-x"), Some(Congestion::Congested));
        assert_eq!(HISTORY.lock().unwrap().as_ref().unwrap()["test-model-x"].len(), SAMPLES);
    }

    #[test]
    fn the_whole_turn_comes_first() {
        let speed = Speed { first_token: 0.8, tokens_per_sec: Some(52.0), total: Some(12.4) };
        assert_eq!(Speed { total: Some(4.2), ..speed }.line(), "4.2 s · 0.8 s to first word · 52 tok/s");
        assert_eq!(speed.line(), "12 s · 0.8 s to first word · 52 tok/s");
        assert_eq!(duration(37.4), "37 s");
        assert_eq!(duration(125.0), "2 min 5 s");
    }
}
