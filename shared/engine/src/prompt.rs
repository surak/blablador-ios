//! Parts of the system prompt every host adds.

/// Extra rules for the open-weight families Blablador serves. These models often answer with a plan, ask
/// before acting or stop after describing a change, so they get a short reminder; other models get nothing.
pub fn family_guidance(model: &str) -> Option<&'static str> {
    const FAMILIES: [&str; 8] = ["qwen", "glm", "deepseek", "kimi", "gpt-oss", "gpt", "minimax", "mistral"];
    let m = model.to_ascii_lowercase();
    // Also matches Mistral's own lines (codestral, devstral, magistral, ministral).
    let hit = FAMILIES.iter().any(|f| m.contains(f)) || ["stral", "magistral"].iter().any(|f| m.contains(f));
    hit.then_some(
        "Tool use:\n\
         - You MUST use your tools to act. Reading, searching, editing and running happen only through tool calls; \
         describing a command or an edit does nothing.\n\
         - Act, don't ask: when the next step is clear, take it instead of asking whether to.\n\
         - Verify: after a change, run something that proves it works and read the result before saying it is done.\n\
         - No promises: never end your reply with what you are going to do. Either do it now or report what is left.",
    )
}
