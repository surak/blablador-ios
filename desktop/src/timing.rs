//! How long a reply took: time to the first word, tokens per second, and how congested each model is right now.

use std::collections::{HashMap, VecDeque};

/// First-token times kept per model.
pub const SAMPLES: usize = 20;

/// Output tokens per second of streaming after the first token; None when nothing can be measured.
pub fn tokens_per_sec(tokens: u64, streaming_secs: f64) -> Option<f64> {
    (tokens > 0 && streaming_secs > 0.05).then(|| tokens as f64 / streaming_secs)
}

/// The usual estimate when the server sends no usage: about four characters a token.
pub fn estimate_tokens(chars: usize) -> u64 {
    (chars as u64).div_ceil(4)
}

/// 1234 → "1,234".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `12.4 s · 0.8 s to first word · 52 tok/s · 1,234 tokens`, leaving out what wasn't measured.
pub fn line(total_secs: Option<f64>, first_token_secs: Option<f64>, tokens_per_sec: Option<f64>, tokens: Option<u64>) -> String {
    let mut parts = Vec::new();
    if let Some(s) = total_secs {
        parts.push(format!("{s:.1} s"));
    }
    if let Some(s) = first_token_secs {
        parts.push(format!("{s:.1} s to first word"));
    }
    if let Some(r) = tokens_per_sec {
        parts.push(format!("{r:.0} tok/s"));
    }
    if let Some(t) = tokens.filter(|t| *t > 0) {
        parts.push(format!("{} tokens", thousands(t)));
    }
    parts.join(" · ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Green,
    Amber,
    Red,
}

pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

/// Green when the latest is within 1.5× the median, amber within 3×, red above; None under three samples.
pub fn classify(samples: &[f64]) -> Option<(Level, f64, f64)> {
    if samples.len() < 3 {
        return None;
    }
    let usual = median(samples)?;
    let now = *samples.last()?;
    let level = if now <= usual * 1.5 {
        Level::Green
    } else if now <= usual * 3.0 {
        Level::Amber
    } else {
        Level::Red
    };
    Some((level, usual, now))
}

/// The last first-token times of each model, in memory.
#[derive(Default)]
pub struct Congestion {
    samples: HashMap<String, VecDeque<f64>>,
}

impl Congestion {
    pub fn record(&mut self, model: &str, first_token_secs: f64) {
        let list = self.samples.entry(model.to_string()).or_default();
        list.push_back(first_token_secs);
        while list.len() > SAMPLES {
            list.pop_front();
        }
    }

    /// The dot's level and its hover text, e.g. "usually 0.6 s, now 4.1 s to first word".
    pub fn status(&self, model: &str) -> Option<(Level, String)> {
        let list: Vec<f64> = self.samples.get(model)?.iter().copied().collect();
        let (level, usual, now) = classify(&list)?;
        Some((level, format!("usually {usual:.1} s, now {now:.1} s to first word")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throughput_and_estimates() {
        assert_eq!(tokens_per_sec(100, 2.0), Some(50.0));
        assert_eq!(tokens_per_sec(0, 2.0), None);
        assert_eq!(tokens_per_sec(10, 0.0), None);
        assert_eq!(estimate_tokens(0), 0);
        assert_eq!(estimate_tokens(9), 3);
    }

    #[test]
    fn the_line_hides_what_was_not_measured() {
        assert_eq!(line(Some(12.44), Some(0.8), Some(52.3), Some(1234)), "12.4 s · 0.8 s to first word · 52 tok/s · 1,234 tokens");
        assert_eq!(line(Some(3.0), None, None, None), "3.0 s");
        assert_eq!(line(None, None, None, Some(0)), "");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn classification() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), Some(2.5));
        assert!(classify(&[1.0, 1.0]).is_none());
        assert_eq!(classify(&[1.0, 1.0, 1.5]).unwrap().0, Level::Green);
        assert_eq!(classify(&[1.0, 1.0, 1.0, 3.0]).unwrap().0, Level::Amber);
        assert_eq!(classify(&[1.0, 1.0, 1.0, 3.1]).unwrap().0, Level::Red);
    }

    #[test]
    fn congestion_keeps_the_last_twenty() {
        let mut c = Congestion::default();
        for _ in 0..30 {
            c.record("m", 0.6);
        }
        c.record("m", 4.1);
        assert_eq!(c.samples["m"].len(), SAMPLES);
        let (level, text) = c.status("m").unwrap();
        assert_eq!(level, Level::Red);
        assert_eq!(text, "usually 0.6 s, now 4.1 s to first word");
        assert!(c.status("other").is_none());
    }
}
