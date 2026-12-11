//! Ideas on an empty chat: examples of what the app can do, six at a time with the featured ones always among them,
//! and "More ideas" for all of them — the same list as the Mac, iPhone and Android apps' new chat, limited to what
//! this app can do.

use crate::commands::Command;
use crate::media::Mode;

/// What clicking an idea does.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Send the text at once.
    Send(String),
    /// Put the text in the message box for the user to finish (paste a link, attach a file).
    Fill(String),
    /// Carry out a / command, as the side panel would.
    Run(Command),
    /// A chat that leaves no trace.
    Disappearing,
}

pub struct Idea {
    pub icon: &'static str,
    pub text: &'static str,
    pub action: Do,
    /// Always shown: features people otherwise don't find.
    pub featured: bool,
}

fn idea(icon: &'static str, text: &'static str, action: Do) -> Idea {
    Idea { icon, text, action, featured: false }
}

fn send(text: &str) -> Do {
    Do::Send(text.to_string())
}

pub fn all() -> Vec<Idea> {
    vec![
        Idea { icon: "🗣", text: "Talk with Blablador: just speak and listen", action: Do::Run(Command::Talk(Some(true))), featured: true },
        Idea { icon: "∑", text: "Prove that √2 is irrational, checked by Lean", action: Do::Run(Command::Proof("the square root of 2 is irrational".into())), featured: true },
        idea("📄", "Summarise a Google Doc: paste its link", Do::Fill("Summarise this Google Doc and list what needs doing: ".into())),
        idea("🚩", "/goal Compare three electric cars under €40,000 and make a table", send("/goal Compare three electric cars under €40,000 and make a table")),
        idea("📑", "Ask questions about a PDF", Do::Run(Command::Files)),
        idea("📰", "What's new in supercomputing this week?", send("What's new in supercomputing this week? Search the web.")),
        idea("🔎", "Read fz-juelich.de and tell me what's new there", send("Read fz-juelich.de and tell me what's new there")),
        idea("🧠", "What do you remember about me?", send("What do you remember about me?")),
        idea("💬", "What did we talk about last week?", send("What did we talk about last week? Search our chats.")),
        idea("📚", "Answer from your own documents: make a knowledge base", Do::Run(Command::Knowledge)),
        idea("🎨", "Draw a fox reading a book in a cosy library", Do::Run(Command::Mode(Mode::Image, "A fox reading a book in a cosy library, warm lamp light".into()))),
        idea("🎬", "Make a short video with sound", Do::Run(Command::Mode(Mode::Video, "A red panda sipping coffee in a café while rain falls outside".into()))),
        idea("🔊", "Say “Good morning, Jülich!” in a cheerful voice", Do::Run(Command::Mode(Mode::Speech, "Good morning, Jülich! Today is going to be a wonderful day.".into()))),
        idea("🛡", "Security audit of a folder by several models", Do::Run(Command::Audit(String::new()))),
        idea("🧊", "Turn photos of a room into a 3D model", Do::Run(Command::Room)),
        idea("🧬", "Fold a protein from its sequence", Do::Run(Command::Proteins)),
        idea("👁", "A disappearing chat: nothing is saved", Do::Disappearing),
        idea("💡", "Explain quantum computing in simple terms", send("Explain quantum computing in simple terms")),
    ]
}

/// `count` ideas at random, the featured ones among them, as indexes into `all()`.
pub fn pick(count: usize, rng: &mut impl rand::Rng) -> Vec<usize> {
    use rand::seq::SliceRandom;
    let ideas = all();
    let mut picked: Vec<usize> = (0..ideas.len()).filter(|&i| ideas[i].featured).collect();
    let mut rest: Vec<usize> = (0..ideas.len()).filter(|&i| !ideas[i].featured).collect();
    rest.shuffle(rng);
    picked.extend(rest.into_iter().take(count.saturating_sub(picked.len())));
    picked.shuffle(rng);
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_ideas_with_the_featured_ones() {
        let mut rng = rand::thread_rng();
        for _ in 0..20 {
            let picked = pick(6, &mut rng);
            assert_eq!(picked.len(), 6);
            let mut unique = picked.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), 6, "no idea twice");
            for (i, idea) in all().iter().enumerate() {
                if idea.featured {
                    assert!(picked.contains(&i), "{} is always shown", idea.text);
                }
            }
        }
    }

    #[test]
    fn the_proof_idea_runs_proof() {
        assert!(all().iter().any(|i| i.action == Do::Run(Command::Proof("the square root of 2 is irrational".into()))));
    }
}

/// Cheerful, short and a little potato: a greeting for each part of the day, the same lists as `Greetings` in the
/// Swift app (`ChatView.swift`) and Android's `ui/ChatScreen.kt`. No commas inside, since the name follows one.
const MORNING: &[&str] = &["Good morning", "Rise and shine", "Rise and spud", "Top of the morning", "Hash brown hour", "Fresh from the field", "Up and sprouting", "Sunshine spud morning", "Breakfast potatoes ready", "Bright and early tater"];
const AFTERNOON: &[&str] = &["Good afternoon", "Happy afternoon", "Peak potato hours", "Chips and cheers", "Lunch-powered and ready", "Golden afternoon", "Spud-tacular afternoon", "Afternoon mash-up", "Sunny side of the spud", "Midday fries and smiles"];
const EVENING: &[&str] = &["Good evening", "Lovely evening", "Roast potato o'clock", "Fry friends assemble", "Mashed and mellow", "Golden-fried evening", "Jacket potato weather", "Cozy gratin hour", "Evening spud check", "Dinner's in the oven"];
const NIGHT: &[&str] = &["Still up", "Night owl spud", "Midnight snack time", "Moonlit mash", "Late-night tater", "Stars and starches", "Couch potato hours", "Midnight fries", "Sleepy spud shift", "Warm chips for night owls"];

/// The greetings for an hour of the day (0–23).
pub fn greetings(hour: u32) -> &'static [&'static str] {
    match hour {
        5..=11 => MORNING,
        12..=17 => AFTERNOON,
        18..=21 => EVENING,
        _ => NIGHT,
    }
}

pub fn greeting(hour: u32, rng: &mut impl rand::Rng) -> &'static str {
    use rand::seq::SliceRandom;
    greetings(hour).choose(rng).copied().unwrap_or("Hello")
}

#[cfg(test)]
mod greeting_tests {
    use super::*;

    #[test]
    fn greetings_follow_the_time_of_day() {
        assert!(greetings(8).contains(&"Good morning"));
        assert!(greetings(14).contains(&"Good afternoon"));
        assert!(greetings(20).contains(&"Good evening"));
        assert!(greetings(2).contains(&"Still up"));
        assert!(greetings(23) == NIGHT && greetings(4) == NIGHT);
        for list in [MORNING, AFTERNOON, EVENING, NIGHT] {
            assert_eq!(list.len(), 10);
            assert!(list.iter().all(|g| !g.contains(',')));
        }
    }
}
