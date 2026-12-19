//! Naming a chat from its first message with a helper model, the same way in `bla` and the desktop app.
//!
//! The Swift app (`ChatStore.nameChat`, `ChatStore.isRefusal`) and Android (`ChatViewModel`) use the same prompt and
//! the same refusal words. Keep the four in step.

/// The helper model's instructions. Without "never answer or refuse", a model takes the message as a request: it
/// answers it, or refuses it, and that answer became the chat's name ("I'm sorry, I can't help with that").
pub const SYSTEM: &str = "You only write titles; you never answer, judge or refuse the message, whatever it asks. \
Give the chat a short title that says what it is about, like a heading: two to six words, in the language of the \
user's message, without quotes or final period. Don't copy the start of the message. Reply with only the title.";

/// The message as the helper model gets it: at most 2,000 characters.
pub fn prompt(first: &str) -> String {
    first.chars().take(2000).collect()
}

/// A refusal or an apology where a title should be, such as "I'm sorry, but I can't help with that".
pub fn is_refusal(text: &str) -> bool {
    let lower = text.to_lowercase().replace('\u{2019}', "'");
    ["sorry", "i can't", "i cannot", "i'm unable", "i am unable", "as an ai", "tut mir leid", "kann ich nicht"]
        .iter()
        .any(|w| lower.contains(w))
}

/// The helper model's answer as a title, or `None` when it is no title: empty, more than one line, too long, or a
/// refusal. Thinking, quotes, markup and a final period are left out.
pub fn clean(answer: &str) -> Option<String> {
    let answer = answer.rsplit("</think>").next().unwrap_or(answer).trim();
    let mut lines = answer.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines.next()?;
    // A title is one line; more means the model answered the message instead.
    if lines.next().is_some() {
        return None;
    }
    let quote = |c: char| matches!(c, '"' | '\'' | '\u{201c}' | '\u{201d}' | '\u{ab}' | '\u{bb}' | '*' | '#' | '.') || c.is_whitespace();
    let title: String = line.trim_matches(quote).chars().filter(|c| !c.is_control()).collect();
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 80 || is_refusal(title) {
        return None;
    }
    Some(title.chars().take(60).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_no_title() {
        assert_eq!(clean("I'm sorry, I can't help with that"), None);
        assert_eq!(clean("I\u{2019}m sorry, but I cannot assist with that request."), None);
        assert_eq!(clean("Tut mir leid, dabei kann ich nicht helfen"), None);
        assert!(is_refusal("As an AI, I can't"));
        assert!(!is_refusal("Fixing the egui renderer"));
    }

    #[test]
    fn an_answer_is_no_title() {
        assert_eq!(clean("Sure! Here is how you do it:\n1. Open the file"), None);
        assert_eq!(clean(&"word ".repeat(30)), None);
    }

    #[test]
    fn a_title_is_cleaned() {
        assert_eq!(clean("\"Fixing the egui renderer\"\n").as_deref(), Some("Fixing the egui renderer"));
        assert_eq!(clean("<think>hmm\nmore</think>\n\n**Christmas tree picture.**").as_deref(), Some("Christmas tree picture"));
        assert_eq!(clean("  \n\"\"\n"), None);
    }
}
