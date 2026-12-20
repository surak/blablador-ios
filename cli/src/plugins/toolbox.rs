//! The optional tool groups: only the core tools go out with every request, and the rest (images, Lean, timers,
//! messages…) are turned on when someone asks for them. The model asks with `enable_tools`, the user with `/tools`.

use crate::plugin::{Kind, Plugin, Tool, ToolCtx, ToolGroups, ToolOutput, TOOL_GROUPS};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Toolbox {
    groups: ToolGroups,
}

impl Toolbox {
    /// Starts with the groups the settings ask for, and those the agent that started this one had on.
    pub fn new(from_settings: &[String]) -> Toolbox {
        let inherited = std::env::var(crate::plugin::GROUPS_ENV).unwrap_or_default();
        let names = from_settings.iter().cloned().chain(inherited.split(',').map(str::to_string));
        Toolbox { groups: ToolGroups::new(names) }
    }

    /// Every group off, whatever the environment says: tests elsewhere turn groups on, and that is process-wide.
    #[cfg(test)]
    pub fn all_off() -> Toolbox {
        Toolbox { groups: ToolGroups::default() }
    }
}

impl Plugin for Toolbox {
    fn name(&self) -> &str {
        "tools"
    }
    fn description(&self) -> &str {
        "Sends the core tools only; enable_tools and /tools turn on the other groups when asked for"
    }
    fn tools(&self) -> Vec<Arc<dyn Tool>> {
        vec![Arc::new(EnableTools::new(self.groups.clone()))]
    }
    fn tool_groups(&self) -> Option<ToolGroups> {
        Some(self.groups.clone())
    }
}

struct EnableTools {
    groups: ToolGroups,
    description: String,
}

impl EnableTools {
    fn new(groups: ToolGroups) -> EnableTools {
        let list = TOOL_GROUPS.iter().map(|(g, what, _)| format!("- {g}: {what}")).collect::<Vec<_>>().join("\n");
        let description = format!(
            "Turn on more tools. Only the core tools are loaded; call this with the groups a task needs, and their tools \
             are there from your next step. Call it with no groups to see which are on.\nGroups:\n{list}"
        );
        EnableTools { groups, description }
    }
}

/// Turns groups on, and says what came on with the guide that goes with it.
pub fn enable(groups: &ToolGroups, names: &[String]) -> Result<String, String> {
    let changed = groups.set(names, true)?;
    if changed.is_empty() {
        return Ok(format!("Already on: {}.", names.join(", ")));
    }
    let tools: Vec<&str> = TOOL_GROUPS.iter().filter(|(g, ..)| changed.iter().any(|c| c == g)).flat_map(|(_, _, t)| t.iter().copied()).collect();
    let guide = groups.guides_for(&changed);
    let mut out = format!("Turned on: {}. New tools: {}.", changed.join(", "), tools.join(", "));
    if !guide.is_empty() {
        out.push_str("\n\n");
        out.push_str(&guide);
    }
    Ok(out)
}

/// `/tools`, `/tools on NAME…`, `/tools off NAME…`.
pub fn command(groups: &ToolGroups, args: &str) -> Result<String, String> {
    let mut words = args.split_whitespace();
    let verb = words.next().unwrap_or_default();
    let names: Vec<String> = words.map(str::to_string).collect();
    match verb {
        "" => Ok(groups.listing()),
        "on" | "off" if names.is_empty() => Err(format!("/tools {verb} NAME…: one or more of the groups, or all.")),
        "on" => enable(groups, &names),
        "off" => {
            let changed = groups.set(&names, false)?;
            Ok(if changed.is_empty() { "Already off.".into() } else { format!("Turned off: {}.", changed.join(", ")) })
        }
        _ => Err("/tools lists the tool groups; /tools on NAME… and /tools off NAME… turn them on and off.".into()),
    }
}

impl Tool for EnableTools {
    fn name(&self) -> &str {
        "enable_tools"
    }
    fn description(&self) -> &str {
        &self.description
    }
    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "groups": {"type": "array", "items": {"type": "string", "enum": TOOL_GROUPS.iter().map(|(g, ..)| *g).collect::<Vec<_>>()},
                    "description": "The groups to turn on."}
            }
        })
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Internal
    }
    fn summary(&self, args: &Value) -> String {
        names(args).join(", ")
    }
    fn run(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
        let names = names(args);
        if names.is_empty() {
            return ToolOutput::ok(self.groups.listing());
        }
        match enable(&self.groups, &names) {
            Ok(text) => ToolOutput::ok(text),
            Err(e) => ToolOutput::err(e),
        }
    }
}

/// The group names, given as a list or, as some models do, as one string.
fn names(args: &Value) -> Vec<String> {
    match &args["groups"] {
        Value::Array(a) => a.iter().filter_map(|v| v.as_str()).map(str::to_string).collect(),
        Value::String(s) => s.split([',', ' ']).filter(|s| !s.is_empty()).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{Host, Session};
    use std::sync::atomic::AtomicBool;

    struct Fake(&'static str, Vec<&'static str>, &'static str);
    struct FakeTool(&'static str);
    impl Tool for FakeTool {
        fn name(&self) -> &str {
            self.0
        }
        fn description(&self) -> &str {
            "x"
        }
        fn parameters(&self) -> Value {
            json!({"type": "object"})
        }
        fn kind(&self, _: &Value) -> Kind {
            Kind::Read
        }
        fn run(&self, _: &Value, _: &ToolCtx) -> ToolOutput {
            ToolOutput::ok("")
        }
    }
    impl Plugin for Fake {
        fn name(&self) -> &str {
            self.0
        }
        fn description(&self) -> &str {
            ""
        }
        fn tools(&self) -> Vec<Arc<dyn Tool>> {
            self.1.iter().map(|n| Arc::new(FakeTool(n)) as Arc<dyn Tool>).collect()
        }
        fn system_prompt(&self, _: &Session, sections: &mut Vec<String>) {
            sections.push(self.2.to_string());
        }
    }

    fn sent(host: &Host) -> Vec<String> {
        host.schemas().iter().map(|s| s["function"]["name"].as_str().unwrap().to_string()).collect()
    }

    fn host(groups: ToolGroups) -> Host {
        let toolbox = Toolbox { groups };
        Host::filtered(
            vec![
                Arc::new(Fake("core-tools", vec!["read", "bash"], "")),
                Arc::new(Fake("lean", vec!["lean_run_code", "lean_verify"], "LEAN GUIDE")),
                Arc::new(Fake("timer", vec!["timer_set"], "TIMER GUIDE")),
                Arc::new(toolbox),
            ],
            None,
        )
    }

    #[test]
    fn only_core_tools_go_out_until_a_group_is_turned_on() {
        let groups = ToolGroups::default();
        let host = host(groups.clone());
        let session = Session { id: "s", cwd: std::path::Path::new("/tmp"), interactive: false, measured: None, measured_at: 0 };
        let prompt = host.system_prompt(&session, "BASE".into());
        assert_eq!(sent(&host), ["read", "bash", "enable_tools"]);
        assert!(!prompt.contains("LEAN GUIDE") && !prompt.contains("TIMER GUIDE"), "{prompt}");

        // The model asks for Lean: its tools are sent from then on, and the guide left out comes with the answer.
        let tool = host.tool("enable_tools").unwrap();
        let cancel = AtomicBool::new(false);
        let ctx = ToolCtx { cwd: std::path::Path::new("/tmp"), cancel: &cancel };
        let out = tool.run(&json!({"groups": ["lean"]}), &ctx);
        assert!(!out.is_error && out.content.contains("lean_run_code") && out.content.contains("LEAN GUIDE"), "{}", out.content);
        assert!(!out.content.contains("TIMER GUIDE"));
        assert_eq!(sent(&host), ["read", "bash", "lean_run_code", "lean_verify", "enable_tools"]);
        assert!(host.system_prompt(&session, "BASE".into()).contains("LEAN GUIDE"), "a prompt built again has it");
        // A hidden tool is still found by name, so a model that calls one anyway is not refused.
        assert!(host.tool("timer_set").is_some());

        let bad = tool.run(&json!({"groups": ["nope"]}), &ctx);
        assert!(bad.is_error && bad.content.contains("no such tool group"));
    }

    #[test]
    fn the_user_turns_groups_on_and_off_and_all_means_all() {
        let groups = ToolGroups::default();
        assert!(command(&groups, "").unwrap().contains("off timers"));
        command(&groups, "on timers chats").unwrap();
        assert!(groups.is_on("timers") && groups.is_on("chats"));
        command(&groups, "off timers").unwrap();
        assert!(!groups.is_on("timers"));
        assert!(command(&groups, "on").is_err() && command(&groups, "on bogus").is_err());
        let all = ToolGroups::new(["all"]);
        assert!(TOOL_GROUPS.iter().all(|(g, ..)| all.is_on(g)));
    }

    #[test]
    fn without_the_plugin_every_tool_is_sent() {
        let host = Host::filtered(vec![Arc::new(Fake("lean", vec!["lean_run_code"], "LEAN GUIDE"))], None);
        assert_eq!(sent(&host), ["lean_run_code"]);
    }

    #[test]
    fn every_core_tool_the_issue_names_is_in_no_group() {
        for t in ["read", "write", "edit", "bash", "bash_output", "bash_kill", "glob", "grep", "update_plan", "web_search", "read_page", "agent", "ask_user", "skill", "memory"] {
            assert_eq!(crate::plugin::group_of(t), None, "{t}");
        }
    }
}
