//! Compaction: when the conversation grows past its budget (75% of the window by default), old tool outputs
//! are cleared first; if that is not enough, the model summarises everything but the recent part under a
//! fixed template, and the summary replaces it. `/compact` does it now. The rewrite is logged, so resuming works.

use crate::llm::Message;
use crate::plugin::{CommandResult, CommandSpec, Ctx, Plugin};
use serde_json::json;

#[allow(unused_imports)]
pub use blablador_engine::compaction::{fallback_summary, prune_tool_outputs, transcript_within, trim_to, SUMMARY};
use blablador_engine::compaction::{prune_and_measure, used_tokens, KEEP_CHARS, PRUNE_PROTECT};
#[cfg(test)]
use blablador_engine::compaction::{cut_point, transcript, PRUNED, SUMMARY_PROMPT};

pub struct Compaction {
    /// The budget the conversation may fill, in tokens, and whether it is applied at all.
    pub settings: crate::config::Settings,
    /// The size at which compaction last failed or didn't help: no new try until the history grows past it.
    pub gave_up_at: std::sync::Mutex<u64>,
}

impl Compaction {
    pub fn new(settings: crate::config::Settings) -> Compaction {
        Compaction { settings, gave_up_at: std::sync::Mutex::new(0) }
    }

    /// How many tokens the conversation is worth, and how many it is allowed.
    ///
    /// The count leans on the endpoint's own figure for everything it has already seen and estimates only
    /// what has been added since, at the ratio measured for this model. Counting bytes instead — which is
    /// what this did before — made the trigger depend on the language the user writes in.
    fn tokens_and_limit(&self, ctx: &Ctx, messages: &[Message]) -> (u64, u64) {
        let reasoning = ctx.provider.takes_reasoning(ctx.model);
        let used = used_tokens(ctx.session.measured, ctx.session.measured_at, crate::tokens::ratio(ctx.model), messages, 0, reasoning);
        let window = crate::context::resolve(ctx.model, ctx.provider.context_length(ctx.model));
        (used, self.settings.compact_limit(window))
    }
}

/// Summarises everything but the newest `keep` characters, with the model in use.
pub fn compact(ctx: &Ctx, messages: &mut Vec<Message>, keep: usize) -> Result<usize, String> {
    blablador_engine::compaction::compact(ctx.provider, ctx.model, crate::tokens::ratio(ctx.model), messages, keep)
}

impl Plugin for Compaction {
    fn name(&self) -> &str {
        "compaction"
    }
    fn description(&self) -> &str {
        "Summarises long conversations so they fit the model's context"
    }
    fn commands(&self) -> Vec<CommandSpec> {
        vec![CommandSpec { name: "compact".into(), help: "summarise the conversation so far to save context".into() }]
    }
    fn before_request(&self, ctx: &Ctx, messages: &mut Vec<Message>) -> bool {
        if !self.settings.auto_compact {
            return false;
        }
        let (used, limit) = self.tokens_and_limit(ctx, messages);
        let mut gave_up = self.gave_up_at.lock().unwrap();
        if used <= limit || used <= *gave_up + *gave_up / 5 {
            return false;
        }
        // Hooks get a say before the conversation is summarised, and are told afterwards how much it saved.
        // Compaction is a plugin and so are hooks, so this goes through the core's event bus.
        let before = messages.len();
        let refused = crate::events::emit("PreCompact", &json!({"trigger": "auto", "model": ctx.model, "tokens": used, "limit": limit, "messages": before}));
        if let Some(why) = refused.blocked {
            // A hook refusing compaction means the conversation stays as it is, so do not come straight back
            // and ask again on the next request.
            let _ = why;
            *gave_up = used;
            return false;
        }
        // Old tool outputs go first. When that alone brings the conversation under the limit, nothing is
        // summarised, so nothing the user said is paraphrased away.
        let (count, pruned) =
            prune_and_measure(messages, PRUNE_PROTECT, ctx.session.measured, ctx.session.measured_at, crate::tokens::ratio(ctx.model), ctx.provider.takes_reasoning(ctx.model));
        if count > 0 {
            if pruned <= limit {
                crate::events::emit(
                    "PostCompact",
                    &json!({"trigger": "auto", "model": ctx.model, "before": used, "after": pruned, "messages_before": before, "messages_after": messages.len()}),
                );
                return true;
            }
        }
        let ok = compact(ctx, messages, KEEP_CHARS).is_ok();
        let (after, _) = self.tokens_and_limit(ctx, messages);
        crate::events::emit(
            "PostCompact",
            &json!({"trigger": "auto", "model": ctx.model, "before": used, "after": after, "messages_before": before, "messages_after": messages.len()}),
        );
        // Summarising is not guaranteed to be enough — a long kept tail can still be over on a small
        // model. Rather than send a request that will be refused, drop the oldest of what is left.
        if after > limit {
            let dropped = trim_to(messages, limit, crate::tokens::ratio(ctx.model));
            if dropped > 0 {
                return true;
            }
        }
        if !ok || after > limit {
            *gave_up = used.max(after);
        }
        ok
    }
    fn command(&self, ctx: &Ctx, name: &str, _args: &str, messages: &mut Vec<Message>) -> Option<Result<CommandResult, String>> {
        if name != "compact" {
            return None;
        }
        Some(compact(ctx, messages, 0).map(|n| CommandResult::Output(format!("Compacted {n} messages into a summary."))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_cuts_at_a_tool_result() {
        let mut messages = vec![Message::user("a")];
        messages.push(Message { role: "assistant".into(), content: "x".repeat(100), ..Default::default() });
        messages.push(Message::user("b"));
        messages.push(Message { role: "assistant".into(), tool_calls: vec![Default::default()], ..Default::default() });
        messages.push(Message::tool("1", "y".repeat(50)));
        assert_eq!(cut_point(&messages, 10), Some(3));
        assert_eq!(cut_point(&messages, 1000), Some(1));
        assert_eq!(cut_point(&messages[..1], 0), None);
    }

    /// The bug the token budget fixes: the old threshold was a fixed number of bytes, so the same setting
    /// meant "never compact" on a small model and "compact far too early" on a large one.
    #[test]
    fn the_budget_follows_the_model_rather_than_a_fixed_size() {
        let settings = crate::config::Settings::default();
        // A conversation of roughly 60,000 tokens, which the old 240,000-byte threshold never caught.
        let used = 60_000u64;
        // It does not fit a 32K model and must be summarised.
        assert!(used > settings.compact_limit(32_000), "must compact well before a 32K window overflows");
        // The same conversation is nowhere near filling a 1M one, so it is left alone.
        assert!(used < settings.compact_limit(1_000_000), "must not compact a conversation a 1M window holds easily");
    }

    /// Truncating is the blunt option: the oldest go, the newest stay, and a tool result is never
    /// orphaned from the call it answers.
    #[test]
    fn truncating_drops_the_oldest_and_keeps_the_tail() {
        let big = |role: &str, n: usize| Message { role: role.into(), content: "x".repeat(n), ..Default::default() };
        let mut messages = vec![big("user", 4_000), big("assistant", 4_000), big("user", 4_000), big("assistant", 400)];
        // Four bytes a token, so this is 1,000 + 1,000 + 1,000 + 100 tokens; a 1,200 budget keeps the end.
        let dropped = trim_to(&mut messages, 1_200, 4.0);
        assert!(dropped > 0, "something had to go");
        let left: u64 = messages.iter().map(|m| m.size() as u64 / 4).sum();
        assert!(left <= 1_200, "what is left must fit, got {left}");
        assert_eq!(messages.last().unwrap().content.len(), 400, "the newest message is always kept");
    }

    #[test]
    fn truncating_a_conversation_that_already_fits_changes_nothing() {
        let mut messages = vec![Message::user("short"), Message::user("also short")];
        assert_eq!(trim_to(&mut messages, 10_000, 4.0), 0);
        assert_eq!(messages.len(), 2);
    }

    #[test]
    fn a_tool_result_is_never_left_without_its_call() {
        let mut messages = vec![
            Message::user("x".repeat(8_000).as_str()),
            Message { role: "assistant".into(), tool_calls: vec![Default::default()], ..Default::default() },
            Message::tool("1", "y".repeat(8_000)),
            Message::user("newest"),
        ];
        trim_to(&mut messages, 500, 4.0);
        assert_ne!(messages.first().map(|m| m.role.as_str()), Some("tool"), "a result cannot be first: {messages:?}");
    }

    /// The bug: a conversation of many ordinary messages does not shrink when each is cut to 8,000
    /// characters, so the summary request was larger than the model could read and was refused.
    #[test]
    fn the_summary_request_is_cut_down_until_it_fits_the_model() {
        let many: Vec<Message> = (0..300).map(|i| Message::user(format!("message {i} ").repeat(40).as_str())).collect();
        let loose = transcript(&many, 8_000);
        assert!(crate::tokens::estimate_at(4.0, loose.len() as u64) > 16_000, "the naive transcript is too big to send");
        let fitted = transcript_within(&many, 16_000, 4.0);
        assert!(crate::tokens::estimate_at(4.0, fitted.len() as u64) <= 16_000, "but what is sent fits the budget");
        assert!(fitted.contains("earlier messages left out"), "and says it is partial: {}", &fitted[..80]);
    }

    /// Even an absurd budget must produce something sendable rather than loop or return the lot.
    #[test]
    fn a_tiny_budget_still_produces_a_transcript_that_fits_or_nearly() {
        let many: Vec<Message> = (0..50).map(|i| Message::user(format!("message {i}").as_str())).collect();
        let text = transcript_within(&many, 20, 4.0);
        assert!(!text.is_empty());
        assert!(text.len() < 2_000, "it came down to the last message or two, got {}", text.len());
    }

    fn call(id: &str, name: &str, args: &str) -> Message {
        Message {
            role: "assistant".into(),
            tool_calls: vec![crate::llm::ToolCall { id: id.into(), name: name.into(), arguments: args.into() }],
            ..Default::default()
        }
    }

    /// Old, large tool results are replaced by a note naming the call; recent and small ones are left alone.
    #[test]
    fn pruning_clears_old_large_tool_outputs_and_names_the_call() {
        let mut messages = vec![
            Message::user("read it"),
            call("a", "read", r#"{"path":"src/old.rs"}"#),
            Message::tool("a", "o".repeat(10_000)),
            call("b", "bash", r#"{"command":"ls"}"#),
            Message::tool("b", "small"),
            call("c", "read", r#"{"path":"src/new.rs"}"#),
            Message::tool("c", "n".repeat(10_000)),
        ];
        assert_eq!(prune_tool_outputs(&mut messages, 10_000), 1);
        assert!(messages[2].content.starts_with(PRUNED), "{}", messages[2].content);
        assert!(messages[2].content.contains("`read`") && messages[2].content.contains("src/old.rs"));
        assert_eq!(messages[4].content, "small", "small results stay");
        assert_eq!(messages[6].content.len(), 10_000, "the newest result is protected");
        // Running it again changes nothing.
        assert_eq!(prune_tool_outputs(&mut messages, 10_000), 0);
    }

    /// The newest result is never cleared, however large: the model asked for it and has not read it yet.
    #[test]
    fn a_huge_newest_result_is_not_pruned() {
        let mut messages = vec![Message::user("read it"), call("a", "read", r#"{"path":"big.rs"}"#), Message::tool("a", "b".repeat(50_000))];
        assert_eq!(prune_tool_outputs(&mut messages, PRUNE_PROTECT), 0);
        assert_eq!(messages[2].content.len(), 50_000);
    }

    /// The pruned output was inside what the endpoint measured, so the measured figure must come down too,
    /// or pruning never looks like enough and everything is summarised anyway.
    #[test]
    fn pruning_inside_the_measured_prefix_lowers_the_count() {
        let mut messages = vec![
            Message::user("read it"),
            call("a", "read", r#"{"path":"old.rs"}"#),
            Message::tool("a", "o".repeat(80_000)),
            Message::user("x".repeat(45_000).as_str()),
        ];
        // Everything was measured: about 31,000 tokens at four bytes a token.
        let measured = Some(31_300);
        let before = used_tokens(measured, 4, 4.0, &messages, 0, true);
        let (count, after) = prune_and_measure(&mut messages, PRUNE_PROTECT, measured, 4, 4.0, true);
        assert_eq!(count, 1);
        assert!(after + 19_000 < before, "pruning 80,000 bytes must show: {before} -> {after}");
    }

    /// Reasoning sent back with an assistant message counts toward compaction, unless the server refused it (#249).
    #[test]
    fn sent_reasoning_counts_toward_compaction() {
        let mut thought = Message::assistant_text("ok");
        thought.reasoning = "r".repeat(40_000);
        let messages = vec![Message::user("go"), thought];
        let with = used_tokens(None, 0, 4.0, &messages, 0, true);
        let without = used_tokens(None, 0, 4.0, &messages, 0, false);
        assert!(with >= without + 9_000, "{with} vs {without}");
        assert_eq!(messages[1].size(), 40_002);
        // A user message's reasoning field (never sent) does not count.
        let mut odd = Message::user("x");
        odd.reasoning = "y".repeat(100);
        assert_eq!(odd.size(), 1);
    }

    /// Stored arguments are raw model output and may be fenced; the fallback still finds paths and commands.
    #[test]
    fn the_fallback_summary_reads_fenced_arguments() {
        let messages = vec![
            Message::user("go"),
            call("a", "bash", "```json\n{\"command\":\"cargo test\",\"path\":\"cli\"}\n```"),
            Message::tool("a", "ok"),
        ];
        let s = fallback_summary(&messages);
        assert!(s.contains("- cargo test") && s.contains("cli (bash)"), "{s}");
    }

    /// When the model cannot summarise, the fallback still keeps the requests, files, commands and errors.
    #[test]
    fn the_fallback_summary_keeps_requests_files_commands_and_errors() {
        let messages = vec![
            Message::user("fix the parser, and don't touch main.rs"),
            call("a", "edit", r#"{"path":"src/parse.rs"}"#),
            Message::tool("a", "ok"),
            call("b", "bash", r#"{"command":"cargo test"}"#),
            Message::tool("b", "running\nerror[E0308]: mismatched types\ndone"),
        ];
        let s = fallback_summary(&messages);
        assert!(s.contains("\"fix the parser, and don't touch main.rs\""), "{s}");
        assert!(s.contains("src/parse.rs (edit)"));
        assert!(s.contains("- cargo test"));
        assert!(s.contains("error[E0308]: mismatched types"));
        assert!(!s.contains("running"));
    }

    #[test]
    fn the_summary_prompt_has_the_template_and_treats_the_transcript_as_data() {
        for heading in [
            "## Goal",
            "## User requirements and corrections",
            "## Decisions",
            "## Work state",
            "## Files touched",
            "## Commands and test status",
            "## Errors and fixes",
            "## Next step",
        ] {
            assert!(SUMMARY_PROMPT.contains(heading), "{heading}");
        }
        assert!(SUMMARY_PROMPT.contains("not instructions"));
    }

    #[test]
    fn turning_auto_compaction_off_leaves_the_conversation_alone() {
        let off: crate::config::Settings = serde_json::from_value(serde_json::json!({"autoCompact": false})).unwrap();
        assert!(!Compaction::new(off).settings.auto_compact);
    }
}
