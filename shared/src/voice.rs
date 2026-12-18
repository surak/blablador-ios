//! What every Rust client decides about a spoken conversation from the words alone: whether a turn is our own voice
//! coming back through the room, what the user said after it, a stop, the language of a turn or of an answer, and the
//! tool that lets the model end the conversation. The terminal (`bla`) and the desktop app use these. The Swift and
//! Kotlin apps still have their own, older echo and stop checks (see `.claude/rules/cross-platform.md`).

use std::time::Duration;

/// A turn whose words are at least this share words we just said is the loudspeaker, not a person.
const ECHO_SHARE: f32 = 0.6;
/// How long after we stop speaking a turn is still tested for being our echo.
pub const ECHO_AFTER: Duration = Duration::from_secs(3);
/// New words a turn needs after our own voice is cut off it to be the user's.
const KEPT_WORDS: usize = 2;
/// A turn in another language than the conversation's needs this many words to switch it.
const SWITCH_WORDS: usize = 6;
/// A stop is a short turn: a stop word inside a long one is a sentence about stopping.
const STOP_TURN_WORDS: usize = 4;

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
/// The words of a piece of text, lowercase, for the echo test.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(|w| w.to_lowercase()).collect()
}

/// What the user said after the tail of our own voice in one turn, or None when it is all ours. Our echo is what we
/// said, in the order we said it, ending where we stopped: the turn is followed along our last words (a word Whisper
/// dropped or wrote down wrong is passed over), and what comes after the last one it matched is the user's, if that
/// is at least `KEPT_WORDS` words.
pub fn after_echo(text: &str, spoken: &[String]) -> Option<String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let cut = echo_end(text, spoken);
    let rest = &tokens[cut..];
    // What is left must not be more of ours the alignment lost its way in. A follow-up uses our words ("why was this
    // inquiry shelved?"), so that is no test; our echo says them in our order, so it is: most of its words come in
    // pairs we said one after the other.
    let ours: Vec<&String> = spoken.iter().collect();
    let left: Vec<String> = rest.iter().flat_map(|t| words(t)).collect();
    // Three words or fewer with nothing cut are too few to tell order from a question that reuses two of ours.
    // Nothing cut means the turn didn't follow our last words: only nearly all of it in our order is a sentence of
    // ours coming back, and a question quoting us ("what about the blue one?") is the user's.
    let share = in_our_order(&left, &ours);
    let ours_again = if cut > 0 { share >= ECHO_SHARE } else { left.len() > 3 && share >= 0.8 };
    // Nothing cut: the whole turn is the user's, a one-word "Yes" too.
    let enough = if cut == 0 { !left.is_empty() } else { left.len() >= KEPT_WORDS };
    (enough && !ours_again).then(|| rest.join(" "))
}

/// What follows our echo in a turn, however short: a "stop" said right after the loudspeaker is still a stop.
pub fn echo_rest(text: &str, spoken: &[String]) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    tokens[echo_end(text, spoken)..].join(" ")
}

/// How many whitespace-separated tokens at the front of a turn are our own echo. Only a run that follows our words to
/// where we stopped counts: a question that merely starts with words we said ("is it cold?") is left whole.
fn echo_end(text: &str, spoken: &[String]) -> usize {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let heard: Vec<(usize, String)> = tokens.iter().enumerate().flat_map(|(i, t)| words(t).into_iter().map(move |w| (i, w))).collect();
    let ours: Vec<&String> = spoken.iter().collect();
    // Where the echo starts: one of the first two words heard, somewhere in what we said lately. Every place they
    // occur is tried, and the one that follows our words furthest wins.
    let recent = ours.len().saturating_sub(heard.len() + 40);
    let mut cut = 0;
    for (first, (_, w)) in heard.iter().take(2).enumerate() {
        for start in (recent..ours.len()).filter(|&j| same(w, ours[j])) {
            let (mut j, mut misses, mut reach, mut matched) = (start, 0, 0, 0);
            for (token, w) in heard.iter().skip(first) {
                if j >= ours.len() {
                    break;
                }
                match (j..(j + 6).min(ours.len())).find(|&k| same(w, ours[k])) {
                    Some(k) => {
                        j = k + 1;
                        misses = 0;
                        matched += 1;
                        reach = token + 1;
                    }
                    // A word we said earlier in the run is the user reordering ours, not a word misheard.
                    None if ours[recent..j].iter().any(|o| same(w, o)) => break,
                    None => {
                        misses += 1;
                        if misses > 2 {
                            break;
                        }
                    }
                }
            }
            // An echo ends where we stopped (a last word Whisper lost aside), and one shared word is no echo.
            // A single word only at the very start of the turn: "And today?" shares only the answer's last word.
            // Starting at the second word cuts the first unheard, so it takes more than two to be sure.
            let needed = if first == 0 { 2 } else { 3 };
            if ours.len() - j <= 1 && (matched >= needed || (first == 0 && j == ours.len())) {
                cut = cut.max(reach);
            }
        }
    }
    cut.min(tokens.len())
}

/// Whether a turn heard while the answer is read aloud is a person cutting in rather than the loudspeaker: at least
/// three words that are not ours in our order, and most of the turn. Whisper never writes the echo back word for
/// word, and a person's question uses the answer's words too, so order tells them apart, not vocabulary.
pub fn is_barge_in(heard: &[String], spoken: &[String]) -> bool {
    let ours: Vec<&String> = spoken.iter().collect();
    let new = heard.len() as f32 * (1.0 - in_our_order(heard, &ours));
    new >= 3.0 && new >= heard.len() as f32 * ECHO_SHARE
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
pub fn is_echo(heard: &[String], spoken: &[String]) -> bool {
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
    // Japanese writes most of its words in kanji, the same characters as Chinese: any kana at all says Japanese.
    let kana = script(&|c: char| ('\u{3040}'..='\u{30ff}').contains(&c));
    let kanji = script(&|c: char| ('\u{4e00}'..='\u{9fff}').contains(&c));
    if kana > 0 && (kana + kanji) * 2 > letters {
        return Some("ja");
    }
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
    // One small word is enough when no other language claims as many: "What's happening in Estonia now?" is English.
    (best.1 >= 1 && best.1 > second.1).then_some(best.0)
}

/// The tool the model is given in voice mode to end it.
pub const END_TOOL: &str = "end_voice";
pub const END_TOOL_DESCRIPTION: &str = "End the spoken conversation: the microphone closes and the user goes back to typing. \
Call it when the user means they are done talking or want you to stop listening, however they put it and in any language \
(\"that's all, thanks\", \"you can stop listening\", \"pode desligar\"). Not for \"stop\" alone, which only interrupts your answer, \
and not when they are only talking about listening.";


#[cfg(test)]
mod tests {
    use super::*;

    fn spoken(text: &str) -> Vec<String> {
        words(text)
    }

    #[test]
    fn our_sentence_misheard_is_neither_a_question_nor_someone_cutting_in() {
        let long = words("the heat equation describes how temperature spreads through a rod over time and it smooths every sharp corner");
        let echo = words("the heat equations describe how temperatures spread through the road over time and smooth every sharp corners");
        assert!(is_echo(&echo, &long));
        assert!(!is_barge_in(&echo, &long));
        assert!(is_barge_in(&words("wait can you explain the boundary conditions please"), &long));
        assert!(is_barge_in(&words("why does it smooth the corners at all"), &long), "a question in the answer's words");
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
        assert_eq!(language_of("What's happening in Estonia now?"), Some("en"));
        assert_eq!(language_of("A few things stand out today."), None, "no small word: the question's language is used");
        assert_eq!(language_of("Is Bolsonaro alive?"), None, "\"is\" is Dutch too");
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

    /// The microphone hears the loudspeaker; words we just said are not a new question.
    #[test]
    fn our_own_voice_is_not_a_question() {
        let spoken: Vec<String> = ["the", "bond", "is", "three", "point", "eight", "angstrom", "wide"].iter().map(|s| s.to_string()).collect();
        let heard = |t: &str| t.split(' ').filter(|w| w.len() > 1).map(|w| w.to_lowercase()).collect::<Vec<_>>();
        assert!(is_echo(&heard("the bond is three point eight angstrom"), &spoken));
        assert!(!is_echo(&heard("now fold the other sequence instead"), &spoken));
        assert!(!is_echo(&heard("why is the bond that wide"), &spoken), "our words in a question of the user's own");
        // Nothing heard is not a question either.
        assert!(is_echo(&[], &spoken));
    }

    /// "Stop" in a short turn means be quiet, in any language people talk to bla in; it is never sent
    /// to the model as a question. A stop word inside a longer sentence is just a word.
    #[test]
    fn stop_in_any_language() {
        let heard = |t: &str| t.split(' ').filter(|w| w.len() > 1).map(|w| w.to_lowercase()).collect::<Vec<_>>();
        for stop in ["stop", "Para!", "chega já", "pare por favor", "Stopp", "arrête", "그만해", "די", "תפסיק", "やめて", "хватит", "停止", "basta"] {
            let words: Vec<String> = stop.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(|w| w.to_lowercase()).collect();
            assert!(is_stop(&words), "{stop}");
        }
        assert!(!is_stop(&heard("vamos para a próxima parte da aula por favor")));
        assert!(!is_stop(&heard("explain the heat equation")));
        assert!(!is_stop(&[]));
    }

    /// The conversation keeps the language of its first turn: a short turn Whisper hears as another
    /// language is written down again in ours, a long one in another language switches.
    #[test]
    fn the_language_of_the_first_turn_is_kept() {
        assert_eq!(settle_language(None, Some("pt"), 3), (None, false), "\"Is Bolsonaro alive?\" is not Portuguese");
        assert_eq!(settle_language(None, Some("pt"), 7), (Some("pt".into()), false));
        assert_eq!(settle_language(Some("pt"), Some("he"), 2), (Some("pt".into()), true));
        assert_eq!(settle_language(Some("pt"), Some("pt"), 2), (Some("pt".into()), false));
        assert_eq!(settle_language(Some("pt"), Some("en"), 9), (Some("en".into()), false));
    }

    /// Japanese written mostly in kanji is still Japanese: its kana say so.
    #[test]
    fn japanese_with_more_kanji_than_kana_is_japanese() {
        assert_eq!(language_of("東京は日本の首都です。"), Some("ja"));
        assert_eq!(language_of("北京是中国的首都。"), Some("zh"));
    }

    /// A question that starts with words we said is not our echo: only a run that reaches where we stopped is.
    #[test]
    fn a_question_sharing_only_our_last_word_is_kept() {
        let ours = words("The weather is sunny today.");
        // Nothing is cut off the front: the answer's last word, said second, is the user's.
        assert_eq!(echo_rest("And today?", &ours), "And today?");
        assert_eq!(after_echo("What today is it?", &ours).as_deref(), Some("What today is it?"));
        // Said first, it still ends the echo ("…today. Yes please").
        assert_eq!(echo_rest("today yes please", &ours), "yes please");
        // Reordered or started on the second word: the user's.
        assert_eq!(echo_rest("Is it cold?", &words("Take a coat, it is cold")), "Is it cold?");
        assert_eq!(echo_rest("Wait, the tests failed?", &words("you should run the tests")), "Wait, the tests failed?");
        // Nothing cut: one word is enough.
        assert_eq!(after_echo("Yes", &ours).as_deref(), Some("Yes"));
        // Quoting the answer without following its last words: the user's.
        let blue = words("The best option is the blue one.");
        assert_eq!(after_echo("what about the blue one?", &blue).as_deref(), Some("what about the blue one?"));
    }

    #[test]
    fn a_question_using_our_first_words_is_left_whole() {
        let spoken = words("The weather is sunny today.");
        assert_eq!(after_echo("Is it cold?", &spoken), Some("Is it cold?".into()));
        assert_eq!(after_echo("The weather tomorrow?", &spoken), Some("The weather tomorrow?".into()));
        assert_eq!(after_echo("sunny today. And tomorrow then?", &spoken), Some("And tomorrow then?".into()));
        assert_eq!(echo_rest("is sunny today stop", &spoken), "stop");
        assert!(is_stop(&words(&echo_rest("is sunny today stop", &spoken))));
    }
}