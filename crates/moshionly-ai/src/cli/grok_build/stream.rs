//! Reads the event stream of `grok -p --output-format
//! streaming-messages-json --include-partial-messages`.
//!
//! This is the CLI's stream in the Messages API wire format, which is also
//! what Claude Code writes, so most of it reads the same way. Each line is
//! one JSON object. The ones that matter here:
//!
//! - `system` / `init`: the session id. The CLI lists its MCP servers as
//!   `pending` here and never updates that, so it says nothing about
//!   whether the tools came up.
//! - `stream_event`: raw model stream events (text and thinking deltas),
//!   present because the CLI runs with `--include-partial-messages`.
//! - `assistant`: a finished message of the model. Tool calls are taken from
//!   here because the input is complete.
//! - `user`: tool results going back to the model.
//! - `result`: the end of the turn, with usage and any error.
//!
//! What is particular to Grok Build:
//!
//! - MCP tools are reached through two tools of the CLI's own. `search_tool`
//!   looks tools up by name, and is hidden here: it is the CLI finding its
//!   way, not the design changing. `use_tool` calls one, with the tool's
//!   name as `<server>__<tool>` and its arguments in `tool_input`. It is
//!   reported as the tool that was called.
//! - A `use_tool` result is a string of JSON that wraps what the tool
//!   returned.
//! - Cost is `0` whenever the CLI does not know it, as it does not for a
//!   subscription, so a zero is not reported as a price.
//! - A run that fails may end without a `result` line, with the reason on
//!   stderr.
//!
//! Lines are read as loose JSON rather than strict structs: the CLI adds
//! fields and event types often, and unknown ones must be ignored.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::cli::process::{LineAction, ProcessExit};
use crate::cli::{exit_failure, summarize_tool_content};
use crate::error::{AiError, ErrorKind};
use crate::event::{ChatEvent, EventSender, StopReason};
use crate::tool::summarize_text;

use super::SIGN_IN_HINT;

/// The tool the CLI uses to look up MCP tools. Not shown.
const SEARCH_TOOL: &str = "search_tool";

/// The tool the CLI uses to call an MCP tool.
const CALL_TOOL: &str = "use_tool";

/// Turns stream lines into [`ChatEvent`]s.
pub(crate) struct GrokStream {
    /// The MCP server whose tools are ours. The CLI puts `<server>__` in
    /// front of their names.
    server: Option<String>,
    /// Model messages whose text arrived as deltas, so the finished message
    /// must not be emitted a second time.
    streamed_messages: HashSet<String>,
    /// Tool calls already reported.
    started_tools: HashSet<String>,
    /// Calls that are not shown, so that their results are not either.
    hidden_tools: HashSet<String>,
    session_reported: bool,
    /// Set once the `result` line has been read.
    outcome: Option<Result<StopReason, AiError>>,
    /// Output that was not JSON, kept to explain a failure.
    noise: Vec<String>,
}

impl GrokStream {
    /// A parser for a run with the given MCP server attached, if any.
    pub fn new(mcp_server: Option<&str>) -> Self {
        Self {
            server: mcp_server.map(str::to_owned),
            streamed_messages: HashSet::new(),
            started_tools: HashSet::new(),
            hidden_tools: HashSet::new(),
            session_reported: false,
            outcome: None,
            noise: Vec::new(),
        }
    }

    /// Handles one line of output.
    pub fn push_line(&mut self, line: &str, events: &EventSender) -> LineAction {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            if self.noise.len() < 20 {
                self.noise.push(line.to_owned());
            }
            return LineAction::Continue;
        };
        match value.get("type").and_then(Value::as_str) {
            Some("system") => self.on_system(&value, events),
            Some("stream_event") => self.on_stream_event(&value, events),
            Some("assistant") => self.on_assistant(&value, events),
            Some("user") => self.on_user(&value, events),
            Some("result") => return self.on_result(&value, events),
            _ => {}
        }
        LineAction::Continue
    }

    /// The outcome of the run, once the process has ended.
    pub fn finish(self, exit: ProcessExit) -> Result<StopReason, AiError> {
        if let Some(outcome) = self.outcome {
            return outcome;
        }
        match exit {
            ProcessExit::Stopped => Ok(StopReason::Cancelled),
            ProcessExit::Exited { code, stderr } => {
                // The CLI ended without a result line: it failed before or
                // outside the conversation. Explain with what it printed.
                let detail = if stderr.is_empty() {
                    self.noise.join("\n")
                } else {
                    stderr
                };
                Err(exit_failure("Grok Build", SIGN_IN_HINT, code, &detail))
            }
        }
    }

    fn on_system(&mut self, value: &Value, events: &EventSender) {
        if value.get("subtype").and_then(Value::as_str) != Some("init") || self.session_reported {
            return;
        }
        if let Some(session_id) = value.get("session_id").and_then(Value::as_str) {
            self.session_reported = true;
            events.emit(ChatEvent::SessionStarted {
                session_id: session_id.to_owned(),
            });
        }
    }

    fn on_stream_event(&mut self, value: &Value, events: &EventSender) {
        if is_from_subagent(value) {
            return;
        }
        let Some(event) = value.get("event") else {
            return;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                if let Some(id) = event.pointer("/message/id").and_then(Value::as_str) {
                    self.streamed_messages.insert(id.to_owned());
                }
            }
            Some("content_block_delta") => {
                let delta = event.get("delta");
                let field = |name: &str| {
                    delta
                        .and_then(|delta| delta.get(name))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                };
                match delta.and_then(|d| d.get("type")).and_then(Value::as_str) {
                    Some("text_delta") => events.text(field("text")),
                    Some("thinking_delta") => events.thinking(field("thinking")),
                    // Tool input is taken whole from the `assistant` line.
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn on_assistant(&mut self, value: &Value, events: &EventSender) {
        if is_from_subagent(value) {
            return;
        }
        let message = value.get("message");
        let blocks = message
            .and_then(|message| message.get("content"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let already_streamed = message
            .and_then(|message| message.get("id"))
            .and_then(Value::as_str)
            .is_some_and(|id| self.streamed_messages.contains(id));
        for block in blocks {
            match block.get("type").and_then(Value::as_str) {
                Some("text") if !already_streamed => {
                    events.text(block.get("text").and_then(Value::as_str).unwrap_or(""));
                }
                Some("thinking") if !already_streamed => {
                    events.thinking(block.get("thinking").and_then(Value::as_str).unwrap_or(""));
                }
                Some("tool_use") => {
                    let id = block.get("id").and_then(Value::as_str).unwrap_or("");
                    if !self.started_tools.insert(id.to_owned()) {
                        continue;
                    }
                    let name = block.get("name").and_then(Value::as_str).unwrap_or("");
                    let input = block.get("input").cloned().unwrap_or(Value::Null);
                    match self.called_tool(name, input) {
                        Some((name, input)) => {
                            events.emit(ChatEvent::ToolCallStarted {
                                id: id.to_owned(),
                                name,
                                input,
                            });
                        }
                        None => {
                            self.hidden_tools.insert(id.to_owned());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn on_user(&mut self, value: &Value, events: &EventSender) {
        if is_from_subagent(value) {
            return;
        }
        let blocks = value
            .pointer("/message/content")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let id = block
                .get("tool_use_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            if self.hidden_tools.contains(id) {
                continue;
            }
            let flagged = block
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (content, failed) = unwrap_tool_result(block.get("content"), flagged);
            events.emit(ChatEvent::ToolCallFinished {
                id: id.to_owned(),
                ok: !failed,
                summary: summarize_tool_content(content.as_ref(), failed),
            });
        }
    }

    fn on_result(&mut self, value: &Value, events: &EventSender) -> LineAction {
        if let Some(usage) = value.get("usage") {
            let count = |name: &str| usage.get(name).and_then(Value::as_u64).unwrap_or(0);
            let input_tokens = count("input_tokens")
                + count("cache_creation_input_tokens")
                + count("cache_read_input_tokens");
            let output_tokens = count("output_tokens");
            // All zeros means the CLI did not know, not that it was free.
            if input_tokens > 0 || output_tokens > 0 {
                events.emit(ChatEvent::Usage {
                    input_tokens,
                    output_tokens,
                    cost_usd: value
                        .get("total_cost_usd")
                        .and_then(Value::as_f64)
                        .filter(|cost| *cost > 0.0),
                });
            }
        }

        let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
        let failed = value
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let stop_reason = value.get("stop_reason").and_then(Value::as_str);
        let outcome = if subtype == "error_max_turns" {
            Ok(StopReason::ToolLoopLimit)
        } else if stop_reason == Some("cancelled") {
            // Stopped from outside, by a signal that did not come from here.
            Ok(StopReason::Cancelled)
        } else if failed || subtype.starts_with("error") {
            Err(error_from_result(value, subtype))
        } else {
            Ok(match stop_reason {
                Some("max_tokens" | "model_context_window_exceeded") => StopReason::MaxTokens,
                Some("refusal") => StopReason::Refusal,
                _ => StopReason::EndTurn,
            })
        };
        self.outcome = Some(outcome);
        LineAction::Finish
    }

    /// The tool to report for a call of `name`, and its arguments. `None`
    /// for a call that is not shown.
    fn called_tool(&self, name: &str, input: Value) -> Option<(String, Value)> {
        match name {
            SEARCH_TOOL => None,
            CALL_TOOL => {
                let called = input
                    .get("tool_name")
                    .and_then(Value::as_str)
                    .unwrap_or(CALL_TOOL)
                    .to_owned();
                let arguments = input
                    .get("tool_input")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                Some((self.plain_tool_name(&called).to_owned(), arguments))
            }
            other => Some((self.plain_tool_name(other).to_owned(), input)),
        }
    }

    /// Removes the `<server>__` prefix the CLI adds to our tool names.
    fn plain_tool_name<'a>(&self, name: &'a str) -> &'a str {
        self.server
            .as_deref()
            .and_then(|server| name.strip_prefix(server)?.strip_prefix("__"))
            .unwrap_or(name)
    }
}

/// True for lines produced inside a sub-agent. They are not part of the
/// conversation the user sees.
fn is_from_subagent(value: &Value) -> bool {
    value
        .get("parent_tool_use_id")
        .is_some_and(|parent| !parent.is_null())
}

/// What a tool result holds, and whether the call failed.
///
/// The result of a `use_tool` call is a string of JSON that wraps what the
/// MCP tool returned:
/// `{"type":"MCP","tool_name":"echo","server_name":"moshionly","output":{"OkayOutput":"echo: hello"}}`.
/// The output is a single-entry object named after the outcome. Only the
/// success name has been seen. Any other is taken to be a failure, which is
/// a guess, and the result's own `is_error` flag counts either way.
fn unwrap_tool_result(content: Option<&Value>, flagged: bool) -> (Option<Value>, bool) {
    let wrapped = content
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(|wrapper| wrapper.get("type").and_then(Value::as_str) == Some("MCP"));
    let Some(output) = wrapped
        .as_ref()
        .and_then(|wrapper| wrapper.get("output"))
        .and_then(Value::as_object)
    else {
        return (content.cloned(), flagged);
    };
    match output.iter().next() {
        Some((outcome, payload)) => (
            Some(payload.clone()),
            flagged || !outcome.to_ascii_lowercase().starts_with("ok"),
        ),
        None => (None, flagged),
    }
}

/// The error for a `result` line that reports a failure.
///
/// Error subtypes (`error_during_execution` and the like) carry a list of
/// `errors` in place of the `result` text.
fn error_from_result(value: &Value, subtype: &str) -> AiError {
    let message = result_message(value, subtype);
    let kind = crate::cli::classify_failure_text(&message);
    match kind {
        ErrorKind::NotSignedIn => AiError::NotSignedIn(SIGN_IN_HINT.to_owned()),
        kind => AiError::from_kind(kind, summarize_text(message.trim())),
    }
}

/// The message of a failed `result` line.
fn result_message(value: &Value, subtype: &str) -> String {
    let errors: Vec<&str> = value
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !errors.is_empty() {
        return errors.join("; ");
    }
    match value.get("result").and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() => text.to_owned(),
        _ => format!("Grok Build stopped ({subtype})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::event_channel;

    /// A real turn, recorded from Grok Build 2.0.13 with an MCP server that
    /// has one `echo` tool, and cleaned of ids and of the user's skills.
    const TOOL_CALL: &str = include_str!("../../../tests/fixtures/grok-build/tool_call.jsonl");

    /// Feeds output through the parser, as the provider does, and returns
    /// every event of the turn. `exit` is how the process ended when the
    /// output has no `result` line.
    fn replay(stream: &str, mcp: Option<&str>, exit: ProcessExit) -> Vec<ChatEvent> {
        let (sender, mut receiver) = event_channel();
        let mut parser = GrokStream::new(mcp);
        for line in stream.lines() {
            if parser.push_line(line, &sender) != LineAction::Continue {
                break;
            }
        }
        sender.finish(parser.finish(exit));
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        events
    }

    fn exited(code: i32, stderr: &str) -> ProcessExit {
        ProcessExit::Exited {
            code: Some(code),
            stderr: stderr.to_owned(),
        }
    }

    /// The text of every `TextDelta`, joined.
    fn text_of(events: &[ChatEvent]) -> String {
        events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn error_of(events: &[ChatEvent]) -> (ErrorKind, String) {
        events
            .iter()
            .find_map(|event| match event {
                ChatEvent::Error { kind, message } => Some((*kind, message.clone())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no error in {events:?}"))
    }

    #[test]
    fn a_recorded_turn_with_a_tool_call_comes_through_in_order() {
        let events = replay(TOOL_CALL, Some("moshionly"), exited(0, ""));
        let kinds: Vec<&str> = events
            .iter()
            .map(|event| match event {
                ChatEvent::SessionStarted { .. } => "session",
                ChatEvent::TextDelta { .. } => "text",
                ChatEvent::ThinkingDelta { .. } => "thinking",
                ChatEvent::ToolCallStarted { .. } => "tool_started",
                ChatEvent::ToolCallFinished { .. } => "tool_finished",
                ChatEvent::Usage { .. } => "usage",
                ChatEvent::Error { .. } => "error",
                ChatEvent::Finished { .. } => "finished",
            })
            .collect();
        // Thinking and text come in pieces; the order of the kinds is what
        // counts. The lookup of the tool is hidden, so there is exactly one
        // call.
        let mut collapsed = kinds.clone();
        collapsed.dedup();
        assert_eq!(
            collapsed,
            [
                "session",
                "thinking",
                "text",
                "thinking",
                "tool_started",
                "tool_finished",
                "thinking",
                "text",
                "usage",
                "finished"
            ]
        );
        assert_eq!(
            kinds.iter().filter(|kind| **kind == "tool_started").count(),
            1
        );
        assert_eq!(
            kinds
                .iter()
                .filter(|kind| **kind == "tool_finished")
                .count(),
            1
        );
        assert_eq!(
            events.first(),
            Some(&ChatEvent::SessionStarted {
                session_id: "00000000-0000-4000-8000-000000000001".to_owned()
            })
        );
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Finished {
                stop_reason: StopReason::EndTurn
            })
        );
    }

    #[test]
    fn the_call_is_reported_as_the_tool_that_was_called_with_its_own_arguments() {
        let events = replay(TOOL_CALL, Some("moshionly"), exited(0, ""));
        let started: Vec<(&str, &Value)> = events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::ToolCallStarted { name, input, .. } => Some((name.as_str(), input)),
                _ => None,
            })
            .collect();
        assert_eq!(started, [("echo", &json!({ "text": "hello" }))]);
        let finished: Vec<(bool, &str)> = events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::ToolCallFinished { ok, summary, .. } => Some((*ok, summary.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(finished, [(true, "echo: hello")]);
        // The id ties the two together.
        let ids: Vec<&String> = events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::ToolCallStarted { id, .. } | ChatEvent::ToolCallFinished { id, .. } => {
                    Some(id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(ids[0], ids[1]);
    }

    #[test]
    fn text_that_arrived_in_pieces_is_not_repeated_by_the_finished_message() {
        let events = replay(TOOL_CALL, Some("moshionly"), exited(0, ""));
        let answer = text_of(&events);
        assert!(answer.ends_with("ok"), "{answer:?}");
        assert_eq!(
            answer.matches("I'll look up the echo tool").count(),
            1,
            "{answer:?}"
        );
        let thinking: String = events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::ThinkingDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            thinking.matches("have the schema").count(),
            1,
            "{thinking:?}"
        );
    }

    #[test]
    fn the_usage_counts_the_cached_input_and_leaves_out_a_cost_of_zero() {
        let events = replay(TOOL_CALL, Some("moshionly"), exited(0, ""));
        let usage = events
            .iter()
            .find(|event| matches!(event, ChatEvent::Usage { .. }))
            .unwrap();
        assert_eq!(
            usage,
            &ChatEvent::Usage {
                input_tokens: 26604 + 60288,
                output_tokens: 152,
                cost_usd: None,
            }
        );
    }

    #[test]
    fn a_stated_cost_is_passed_on_and_a_turn_without_counts_reports_no_usage() {
        let priced = r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"end_turn","total_cost_usd":0.25,"usage":{"input_tokens":10,"output_tokens":2,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}"#;
        let events = replay(priced, None, exited(0, ""));
        assert!(events.contains(&ChatEvent::Usage {
            input_tokens: 10,
            output_tokens: 2,
            cost_usd: Some(0.25)
        }));
        let unknown = r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"end_turn","usage":{"input_tokens":0,"output_tokens":0}}"#;
        let events = replay(unknown, None, exited(0, ""));
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, ChatEvent::Usage { .. }))
        );
    }

    #[test]
    fn a_name_that_carries_the_server_prefix_loses_it() {
        let stream = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"c1","name":"moshionly__echo","input":{"text":"x"}}]}}"#;
        let events = replay(stream, Some("moshionly"), exited(0, ""));
        assert!(matches!(
            &events[0],
            ChatEvent::ToolCallStarted { name, input, .. }
                if name == "echo" && input == &json!({ "text": "x" })
        ));
        // Another server's tool keeps its full name.
        let stream = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"c1","name":"use_tool","input":{"tool_name":"other__echo","tool_input":{}}}]}}"#;
        let events = replay(stream, Some("moshionly"), exited(0, ""));
        assert!(matches!(
            &events[0],
            ChatEvent::ToolCallStarted { name, .. } if name == "other__echo"
        ));
    }

    #[test]
    fn a_failed_tool_result_is_reported_as_failed() {
        let started = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"c1","name":"use_tool","input":{"tool_name":"moshionly__echo","tool_input":{}}}]}}"#;
        // The CLI's own flag.
        let flagged = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":"permission denied","is_error":true}]}}"#;
        let events = replay(
            &format!("{started}\n{flagged}"),
            Some("moshionly"),
            exited(0, ""),
        );
        assert!(matches!(
            &events[1],
            ChatEvent::ToolCallFinished { ok: false, summary, .. } if summary == "permission denied"
        ));
        // An outcome in the wrapper that is not the one seen for success.
        // That name is a guess; the flag above is the documented signal.
        let wrapped = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":"{\"type\":\"MCP\",\"tool_name\":\"echo\",\"server_name\":\"moshionly\",\"output\":{\"ErrorOutput\":\"no such layer\"}}","is_error":false}]}}"#;
        let events = replay(
            &format!("{started}\n{wrapped}"),
            Some("moshionly"),
            exited(0, ""),
        );
        assert!(matches!(
            &events[1],
            ChatEvent::ToolCallFinished { ok: false, summary, .. } if summary == "no such layer"
        ));
    }

    #[test]
    fn a_tool_result_made_of_blocks_is_summarised_with_its_images() {
        let started = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"c1","name":"use_tool","input":{"tool_name":"moshionly__render","tool_input":{}}}]}}"#;
        let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":[{"type":"text","text":"frame at 500 ms"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}}]}]}}"#;
        let events = replay(
            &format!("{started}\n{result}"),
            Some("moshionly"),
            exited(0, ""),
        );
        assert!(matches!(
            &events[1],
            ChatEvent::ToolCallFinished { ok: true, summary, .. } if summary == "frame at 500 ms, 1 image"
        ));
        // The same inside the wrapper.
        let wrapped = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":"{\"type\":\"MCP\",\"output\":{\"OkayOutput\":[{\"type\":\"text\",\"text\":\"done\"}]}}"}]}}"#;
        let events = replay(
            &format!("{started}\n{wrapped}"),
            Some("moshionly"),
            exited(0, ""),
        );
        assert!(matches!(
            &events[1],
            ChatEvent::ToolCallFinished { ok: true, summary, .. } if summary == "done"
        ));
    }

    #[test]
    fn what_a_sub_agent_does_is_not_part_of_the_chat() {
        let stream = [
            r#"{"type":"stream_event","parent_tool_use_id":"p","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hidden"}}}"#,
            r#"{"type":"assistant","parent_tool_use_id":"p","message":{"id":"m","content":[{"type":"text","text":"hidden"},{"type":"tool_use","id":"c","name":"x","input":{}}]}}"#,
            r#"{"type":"user","parent_tool_use_id":"p","message":{"content":[{"type":"tool_result","tool_use_id":"c","content":"x"}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false}"#,
        ]
        .join("\n");
        let events = replay(&stream, None, exited(0, ""));
        assert_eq!(
            events,
            [ChatEvent::Finished {
                stop_reason: StopReason::EndTurn
            }]
        );
    }

    // The failure shapes below are built from the CLI's documentation, not
    // recorded: the documented `result` line for an error, and a run that
    // fails and ends with no `result` line.

    #[test]
    fn a_failed_result_ends_with_an_error_and_one_finished() {
        let stream = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Error: Authentication failed. Please sign in."],"stop_reason":"end_turn"}"#;
        let events = replay(stream, None, exited(1, ""));
        let (kind, message) = error_of(&events);
        assert_eq!(kind, ErrorKind::NotSignedIn);
        assert_eq!(message, format!("not signed in: {SIGN_IN_HINT}"));
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, ChatEvent::Finished { .. }))
                .count(),
            1
        );
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Finished {
                stop_reason: StopReason::Error
            })
        );
    }

    #[test]
    fn other_failures_are_told_apart_by_what_they_say() {
        let failing = |errors: &str| {
            format!(
                r#"{{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["{errors}"]}}"#
            )
        };
        let cases = [
            ("You have reached your usage limit", ErrorKind::RateLimited),
            (
                "The model grok-9 does not exist",
                ErrorKind::ModelUnavailable,
            ),
            ("getaddrinfo ENOTFOUND api.x.ai", ErrorKind::Network),
            ("something unexpected", ErrorKind::Other),
        ];
        for (text, expected) in cases {
            let events = replay(&failing(text), None, exited(1, ""));
            assert_eq!(error_of(&events).0, expected, "{text}");
        }
        // No message at all still says something.
        let events = replay(
            r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#,
            None,
            exited(1, ""),
        );
        assert_eq!(
            error_of(&events).1,
            "Grok Build stopped (error_during_execution)"
        );
    }

    #[test]
    fn a_secret_in_an_error_message_is_not_passed_on() {
        let stream = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["bad key sk-proj-Abc123def456ghi789jkl012"]}"#;
        let events = replay(stream, None, exited(1, ""));
        assert!(!error_of(&events).1.contains("sk-proj"));
    }

    #[test]
    fn the_turn_limit_and_the_ways_an_answer_is_cut_short_are_not_errors() {
        let ends = |line: &str| {
            let events = replay(line, None, exited(0, ""));
            events.last().cloned().unwrap()
        };
        let finished = |stop_reason| ChatEvent::Finished { stop_reason };
        assert_eq!(
            ends(r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#),
            finished(StopReason::ToolLoopLimit)
        );
        assert_eq!(
            ends(
                r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"max_tokens"}"#
            ),
            finished(StopReason::MaxTokens)
        );
        assert_eq!(
            ends(
                r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"refusal"}"#
            ),
            finished(StopReason::Refusal)
        );
        assert_eq!(
            ends(
                r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["cancelled"],"stop_reason":"cancelled"}"#
            ),
            finished(StopReason::Cancelled)
        );
    }

    #[test]
    fn a_run_that_ends_without_a_result_is_explained_by_what_it_printed() {
        let events = replay("", None, exited(1, "Not logged in. Run `grok login`."));
        assert_eq!(error_of(&events).0, ErrorKind::NotSignedIn);

        let events = replay("", None, exited(1, "Error: unexpected status 500"));
        assert_eq!(
            error_of(&events),
            (ErrorKind::Other, "unexpected status 500".to_owned())
        );

        // With nothing on stderr, what stdout held that was not JSON helps.
        let events = replay("panic: out of cheese\n", None, exited(101, ""));
        assert_eq!(error_of(&events).1, "panic: out of cheese");

        let events = replay("", None, exited(2, ""));
        assert_eq!(error_of(&events).1, "Grok Build exited with code 2");
    }

    #[test]
    fn a_stopped_run_is_a_cancelled_turn_and_noise_between_lines_is_ignored() {
        let events = replay("not json at all\n", None, ProcessExit::Stopped);
        assert_eq!(
            events,
            [ChatEvent::Finished {
                stop_reason: StopReason::Cancelled
            }]
        );
    }
}
