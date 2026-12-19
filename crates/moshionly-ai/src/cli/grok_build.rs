//! The Grok Build provider: chat through xAI's `grok` CLI and the user's own
//! SuperGrok or X Premium+ subscription.
//!
//! The CLI is run once per turn in headless mode (`-p`), in an app-owned
//! workspace that holds its configuration (see [`workspace`]): exactly one
//! MCP server (Moshionly's). The command line allows that server's tools and
//! nothing else, removes the CLI's own file, shell, web and image tools, and
//! turns off its memory, planning and sub-agents, so a chat in a design app
//! cannot touch the user's disk or spend credits on anything but the answer.
//! Moshionly never reads the CLI's credentials: signing in is done by the
//! user, in the CLI.
//!
//! The reply is read from `--output-format streaming-messages-json`, the
//! CLI's stream in the Messages API wire format, with
//! `--include-partial-messages` for text as it arrives (see [`stream`]).
//!
//! Verified against Grok Build 2.0.13: finding the binary, its version,
//! sign-in state and model list, and a whole turn that calls an MCP tool.
//! Resuming a session and the thinking level follow the CLI's documentation.
//!
//! Three things come from the CLI itself:
//!
//! - The CLI also loads the user's own hooks and `~/.agents` skills, and
//!   sends them with every chat. Settings imported from other tools (Claude
//!   Code and Cursor: MCP servers, skills, hooks, rules, agents) are turned
//!   off for the run, unless the user asked for them to be left on.
//! - A project's MCP server is only started in a folder the CLI trusts. The
//!   run sets `GROK_FOLDER_TRUST=0` for itself, instead of having the CLI
//!   write the app's folder into the user's trusted-folder list. Nothing is
//!   stored.
//! - The CLI reaches MCP tools through two tools of its own, `search_tool`
//!   and `use_tool`. The parser hides the first and reports the second as the
//!   tool it called.

mod stream;
mod workspace;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use async_trait::async_trait;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use self::stream::GrokStream;
use self::workspace::write_workspace_files;
use super::discover::{PROBE_TIMEOUT, command_for, find_binary, read_version};
use super::process::{CliCommand, run_streaming, run_to_string};
use super::prompt::{cli_prompt, prepare_working_dir};
use super::stopped;
use crate::api::anthropic::Effort;
use crate::chat::ChatRequest;
use crate::error::{AiError, ErrorKind};
use crate::event::{EventSender, StopReason};
use crate::provider::{
    Capabilities, ChatProvider, ModelInfo, ProviderInfo, ProviderKind, Readiness, ReadyState,
    ToolTransport,
};

/// The provider id used in settings and on the command line.
pub const GROK_BUILD_ID: &str = "grok-build";

/// The model entry that leaves the choice to the CLI's own configuration.
const DEFAULT_MODEL: &str = "default";

/// Where xAI says to get the CLI.
const INSTALL_URL: &str = "https://x.ai/cli";

/// The names the CLI is looked for under. Only `grok`: `grok-build` is not a
/// name xAI's installer uses, and on a machine with Cursor it is that
/// editor's launcher, which must never be run.
const BINARY_NAMES: &[&str] = &["grok"];

/// The words that appear in the first line of the CLI's `--help`, and that
/// no other program called `grok` is likely to print.
const HELP_MARK: &str = "Grok Build";

/// The CLI's own tools, which a design chat has no use for and must not be
/// able to reach: shell, files, search, notes, questions, feedback and the
/// image and video generators, which spend credits. As listed by Grok Build
/// 2.0.13 in the first line of a run; a name the CLI does not know is
/// ignored with a warning. Web search and sub-agents have switches of their
/// own, and the two tools that reach MCP servers stay.
const OWN_TOOLS: &[&str] = &[
    "run_terminal_command",
    "read_file",
    "search_replace",
    "list_dir",
    "grep",
    "glob",
    "write",
    "Delete",
    "todo_write",
    "exit_plan_mode",
    "ask_user_question",
    "send_feedback",
    "image_gen",
    "image_edit",
    "image_to_video",
    "reference_to_video",
];

/// What the CLI may not do, as permission rules, in case a tool it adds in a
/// later version is not on [`OWN_TOOLS`]. A deny rule wins over every allow
/// rule.
const DENIED: &[&str] = &[
    "Bash",
    "Read",
    "Edit",
    "Write",
    "Grep",
    "WebFetch",
    "WebSearch",
];

/// The settings other tools' configuration reaches the CLI through. Each
/// is one environment variable, `GROK_<tool>_<kind>_ENABLED`.
const IMPORTED: [(&str, &str); 10] = [
    ("CLAUDE", "MCPS"),
    ("CLAUDE", "SKILLS"),
    ("CLAUDE", "HOOKS"),
    ("CLAUDE", "RULES"),
    ("CLAUDE", "AGENTS"),
    ("CURSOR", "MCPS"),
    ("CURSOR", "SKILLS"),
    ("CURSOR", "HOOKS"),
    ("CURSOR", "RULES"),
    ("CURSOR", "AGENTS"),
];

/// What to tell someone who is not signed in.
const SIGN_IN_HINT: &str = "open a terminal, run `grok login` and sign in, then try again";

/// Settings for the Grok Build provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrokBuildOptions {
    /// Where the `grok` executable is, when the user chose one. Otherwise it
    /// is looked up on `PATH` and in the usual install locations.
    pub binary: Option<PathBuf>,
    /// Run without what the CLI imports from the user's other tools (Claude
    /// Code and Cursor: MCP servers, skills, hooks, rules and agents), so
    /// that only Moshionly's prompt and tools are in play. On by default.
    ///
    /// The CLI's own configuration under `~/.grok` is always used: it holds
    /// the sign-in.
    pub isolate_settings: bool,
    /// How much thinking to ask for, as `--reasoning-effort <level>`. `None`
    /// leaves it to the CLI. It is only passed to a CLI whose help lists the
    /// flag.
    pub effort: Option<Effort>,
}

impl Default for GrokBuildOptions {
    fn default() -> Self {
        Self {
            binary: None,
            isolate_settings: true,
            effort: None,
        }
    }
}

/// Chat through the user's Grok Build installation.
#[derive(Debug, Clone, Default)]
pub struct GrokBuild {
    options: GrokBuildOptions,
}

impl GrokBuild {
    /// A provider with default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// A provider with the given options.
    pub fn with_options(options: GrokBuildOptions) -> Self {
        Self { options }
    }

    /// Finds the CLI, by the names in [`BINARY_NAMES`].
    fn binary(&self) -> Result<PathBuf, AiError> {
        find_binary(BINARY_NAMES, self.options.binary.as_deref()).ok_or_else(|| {
            AiError::NotInstalled {
                program: "grok".to_owned(),
            }
        })
    }

    async fn run(
        &self,
        request: &ChatRequest,
        events: &EventSender,
        cancel: &CancellationToken,
    ) -> Result<StopReason, AiError> {
        let binary = self.binary()?;
        if let Some(mcp) = &request.mcp {
            workspace::validate_server_name(&mcp.name)?;
        }
        let working_dir = prepare_working_dir(request)?;
        // The help says whether this is xAI's CLI and whether it knows the
        // thinking level. Reading it can take a while when the CLI is slow
        // to answer, so a Stop pressed meanwhile ends the turn at once.
        let probed = tokio::select! {
            probed = probe(&binary) => probed,
            () = stopped(cancel, events) => return Ok(StopReason::Cancelled),
        };
        let mut options = self.options.clone();
        match probed {
            Some(probed) if !probed.is_grok_build => {
                return Err(AiError::other(format!(
                    "the `grok` at {} is not xAI's Grok Build; install it from {INSTALL_URL} \
                     or choose its location in the settings",
                    binary.display()
                )));
            }
            Some(probed) if !probed.lists_effort => options.effort = None,
            // Not known: the flag is left out of this command, and the next
            // turn asks again.
            None => options.effort = None,
            Some(_) => {}
        }
        let command = build_command(&binary, request, &options, &working_dir)?;
        write_workspace_files(&working_dir, request)?;
        let mut stream = GrokStream::new(request.mcp.as_ref().map(|mcp| mcp.name.as_str()));
        let exit = run_streaming(command, stopped(cancel, events), |line| {
            stream.push_line(line, events)
        })
        .await?;
        stream.finish(exit)
    }
}

#[async_trait]
impl ChatProvider for GrokBuild {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: GROK_BUILD_ID.to_owned(),
            name: "Grok Build".to_owned(),
            kind: ProviderKind::Subscription,
        }
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            tools: ToolTransport::Mcp,
            // The CLI documents no way to attach an image to a headless
            // prompt, and reading files is denied here.
            images: false,
            resume: true,
            thinking: true,
            live_model_list: true,
            needs_api_key: false,
            verified: true,
        }
    }

    /// Asks the CLI which models the signed-in account can use. When it
    /// cannot say (not installed, not signed in, or output this crate does
    /// not recognise) the list is the one entry that always works.
    async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError> {
        let mut listed = Listing::default();
        if let Ok(binary) = self.binary() {
            let command = command_for(&binary).arg("models");
            if let Ok((_, stdout, _)) = run_to_string(command, PROBE_TIMEOUT).await {
                listed = parse_models(&stdout);
            }
        }
        let default_name = match listed.default_model.as_deref() {
            Some(model) if model != DEFAULT_MODEL => format!("Default ({model})"),
            _ => "Default (as set in Grok Build)".to_owned(),
        };
        let mut models = vec![ModelInfo::new(DEFAULT_MODEL, default_name)];
        models.extend(listed.models);
        Ok(models)
    }

    async fn check_ready(&self) -> Readiness {
        let not_installed =
            |message: String| Readiness::not_ready(ReadyState::NotInstalled, message);
        let binary = match self.binary() {
            Ok(binary) => binary,
            Err(_) => {
                return not_installed(format!(
                    "Grok Build is not installed. Install it from {INSTALL_URL}, \
                     then run `grok login` in a terminal."
                ));
            }
        };
        let Some(probed) = probe(&binary).await else {
            return Readiness::not_ready(
                ReadyState::Unknown,
                format!(
                    "`{}` did not answer. Try running `grok --help` in a terminal.",
                    binary.display()
                ),
            );
        };
        if !probed.is_grok_build {
            return not_installed(format!(
                "The `grok` at {} is not xAI's Grok Build. Install Grok Build from {INSTALL_URL}, \
                 or choose its location in the settings.",
                binary.display()
            ));
        }
        let version = read_version(&binary).await;
        let label = match &version {
            Some(version) => format!("Grok Build {version}"),
            None => "Grok Build".to_owned(),
        };
        let readiness = match signed_in(&binary).await {
            Some(true) => Readiness::ready(format!("{label} is installed and signed in.")),
            Some(false) => Readiness::not_ready(
                ReadyState::NotSignedIn,
                format!("{label} is installed but not signed in. Run `grok login` in a terminal."),
            ),
            None => Readiness::ready(format!(
                "{label} is installed. Its sign-in state could not be checked."
            )),
        };
        let readiness = match version {
            Some(version) => readiness.with_version(version),
            None => readiness,
        };
        if readiness.is_ready() {
            readiness.with_effort(probed.lists_effort)
        } else {
            readiness
        }
    }

    async fn send(&self, request: ChatRequest, events: EventSender, cancel: CancellationToken) {
        let outcome = self.run(&request, &events, &cancel).await;
        events.finish(outcome);
    }
}

/// What the CLI's `--help` says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Probed {
    /// The help is that of xAI's Grok Build, not of another program that
    /// happens to be called `grok`.
    is_grok_build: bool,
    /// The help lists the thinking level flag.
    lists_effort: bool,
}

/// One installed copy of the CLI: where it is and when it last changed.
type CliBuild = (PathBuf, Option<SystemTime>);

/// What was learned from each CLI's help. Keyed by the file and when it
/// last changed, so that an update is looked at again and nothing else is.
static PROBED: LazyLock<Mutex<HashMap<CliBuild, Probed>>> = LazyLock::new(Mutex::default);

/// Reads the CLI's help, once for each installed version. Reading it sends
/// nothing and costs nothing.
///
/// Only a help that was read is kept. When the CLI does not answer (it timed
/// out, could not start, or was cut short) nothing is known, `None` is
/// returned and the next call asks again.
async fn probe(binary: &Path) -> Option<Probed> {
    let modified = std::fs::metadata(binary)
        .and_then(|meta| meta.modified())
        .ok();
    let key = (binary.to_path_buf(), modified);
    if let Some(&known) = PROBED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return Some(known);
    }
    let command = command_for(binary).arg("--help");
    // Only a help that ended well is an answer: a CLI that crashed may still
    // print something, and that says nothing about the flag.
    let (Some(0), stdout, stderr) = run_to_string(command, PROBE_TIMEOUT).await.ok()? else {
        return None;
    };
    let help = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    let probed = Probed {
        is_grok_build: help_is_grok_build(&help),
        lists_effort: help_lists_effort(&help),
    };
    PROBED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, probed);
    Some(probed)
}

/// Whether the help is that of xAI's CLI: its first line names the product
/// (`Grok Build TUI`).
fn help_is_grok_build(help: &str) -> bool {
    help.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.contains(HELP_MARK))
}

/// Whether the text of `--help` lists the thinking level flag, as a line
/// that starts with it. The CLI names it `--reasoning-effort` and accepts
/// `--effort` as another name for it.
fn help_lists_effort(help: &str) -> bool {
    help.lines().any(|line| {
        let flag = line.trim_start();
        ["--reasoning-effort", "--effort"].iter().any(|name| {
            flag.strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', ',', '=']))
        })
    })
}

/// Asks the CLI whether it is signed in. Only the yes-or-no answer is read;
/// the account details in the same output are ignored.
async fn signed_in(binary: &Path) -> Option<bool> {
    let command = command_for(binary).args(["whoami", "--format", "json"]);
    let (_, stdout, stderr) = run_to_string(command, PROBE_TIMEOUT).await.ok()?;
    parse_signed_in(&stdout, &stderr)
}

/// Reads the answer of `whoami --format json`. Signed in or out, it is JSON
/// with an `isAuthenticated` flag. A CLI that cannot sign in may instead say
/// so in words on either stream, as `Not logged in: <reason>` or
/// `Error: Not signed in. ...` with a failing exit code; that counts as signed
/// out. Anything else says nothing.
fn parse_signed_in(stdout: &str, stderr: &str) -> Option<bool> {
    let flag = serde_json::from_str::<Value>(stdout.trim())
        .ok()
        .and_then(|value| value.get("isAuthenticated").and_then(Value::as_bool));
    flag.or_else(|| {
        let said = format!("{stdout}\n{stderr}").to_lowercase();
        ["not signed in", "not logged in"]
            .iter()
            .any(|words| said.contains(words))
            .then_some(false)
    })
}

/// What `grok models` printed.
#[derive(Debug, Default, PartialEq, Eq)]
struct Listing {
    /// The model the CLI uses when none is chosen.
    default_model: Option<String>,
    /// The models the account can use, without the `default` entry.
    models: Vec<ModelInfo>,
}

/// Reads the output of `grok models`: a line that says who is signed in, the
/// default model, then `Available models:` and one `- id` per line (`* id
/// (default)` for the one in use). Anything that does not look like that is
/// skipped.
fn parse_models(output: &str) -> Listing {
    let mut listing = Listing::default();
    let mut in_list = false;
    for line in output.lines().map(str::trim) {
        if let Some(model) = line.strip_prefix("Default model:") {
            let model = model.trim();
            if !model.is_empty() {
                listing.default_model = Some(model.to_owned());
            }
        } else if line.starts_with("Available models") {
            in_list = true;
        } else if in_list && let Some(entry) = line.strip_prefix(['-', '*']) {
            let id = entry.split_whitespace().next().unwrap_or("");
            let plausible = !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/'));
            if plausible
                && id != DEFAULT_MODEL
                && !listing.models.iter().any(|model| model.id == id)
            {
                listing.models.push(ModelInfo::from_id(id));
            }
        }
    }
    listing
}

/// The environment of one run, on top of the inherited one.
fn child_env(options: &GrokBuildOptions) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    // The project's MCP server is only started in a folder the CLI trusts.
    // This asks for no trust to be stored anywhere; it is for this run only,
    // in a folder that holds nothing but the file the app wrote.
    let mut env = vec![("GROK_FOLDER_TRUST".into(), "0".into())];
    if options.isolate_settings {
        for (tool, kind) in IMPORTED {
            env.push((format!("GROK_{tool}_{kind}_ENABLED").into(), "0".into()));
        }
    }
    env
}

/// The command line for one turn.
fn build_command(
    binary: &Path,
    request: &ChatRequest,
    options: &GrokBuildOptions,
    working_dir: &Path,
) -> Result<CliCommand, AiError> {
    let prompt = cli_prompt(request)?;
    if prompt.trim().is_empty() {
        return Err(AiError::from_kind(
            ErrorKind::InvalidRequest,
            "the message has no text, and Grok Build cannot be sent images",
        ));
    }
    let mut command = command_for(binary).args([
        // One prompt, read from standard input, so that it does not show up
        // in the list of running programs.
        "-p",
        "-",
        "--output-format",
        "streaming-messages-json",
        "--include-partial-messages",
        // Anything that is not allowed below is refused without a prompt
        // that nobody could answer.
        "--permission-mode",
        "dontAsk",
        // The CLI's own memory, planning, web and sub-agents stay out of a
        // design chat.
        "--no-memory",
        "--no-plan",
        "--no-subagents",
        "--disable-web-search",
        "--disallowed-tools",
    ]);
    command = command.arg(OWN_TOOLS.join(","));
    for rule in DENIED {
        command = command.args(["--deny", rule]);
    }
    if let Some(mcp) = &request.mcp {
        workspace::validate_server_name(&mcp.name)?;
        // Every tool of our server, and nothing else, runs without asking.
        command = command.args(["--allow".to_owned(), format!("MCPTool({}__*)", mcp.name)]);
    }

    if let Some(system_prompt) = request.system_prompt.as_deref()
        && !system_prompt.trim().is_empty()
    {
        // Joined with `=`, so that a prompt that starts with a dash is still
        // read as the value.
        command = command.arg(format!("--rules={system_prompt}"));
    }
    if let Some(model) = request.model.as_deref()
        && !model.is_empty()
        && model != DEFAULT_MODEL
    {
        command = command.args(["--model", model]);
    }
    if let Some(effort) = options.effort {
        command = command.args(["--reasoning-effort", effort.as_str()]);
    }
    if let Some(session_id) = request.session_id.as_deref() {
        command = command.args(["--resume", session_id]);
    }

    command.cwd = Some(working_dir.to_path_buf());
    command.env = child_env(options);
    command.stdin = Some(prompt);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatMessage, McpEndpoint};
    use serde_json::json;

    fn command(request: &ChatRequest) -> CliCommand {
        build_command(
            Path::new("/usr/local/bin/grok"),
            request,
            &GrokBuildOptions::default(),
            Path::new("/tmp/workspace"),
        )
        .unwrap()
    }

    fn with_mcp() -> ChatRequest {
        ChatRequest {
            mcp: Some(McpEndpoint::new("moshionly", "http://127.0.0.1:47821/mcp")),
            ..ChatRequest::from_prompt("hi")
        }
    }

    /// The value following `flag` on the command line.
    fn value_of(args: &[String], flag: &str) -> Option<String> {
        let index = args.iter().position(|arg| arg == flag)?;
        args.get(index + 1).cloned()
    }

    /// Every value following `flag`, for a flag that is given more than once.
    fn values_of(args: &[String], flag: &str) -> Vec<String> {
        args.iter()
            .enumerate()
            .filter(|(_, arg)| *arg == flag)
            .filter_map(|(index, _)| args.get(index + 1).cloned())
            .collect()
    }

    /// The help of Grok Build 2.0.13, cut down to the lines that matter here.
    const HELP: &str = "Grok Build TUI\n\nUsage: grok [OPTIONS] [PROMPT]... [COMMAND]\n\n\
         Options:\n      --permission-mode <MODE>\n          Permission mode\n\
         \x20     --reasoning-effort <EFFORT>\n          Reasoning effort for reasoning models [aliases: --effort]\n";

    /// The output of `grok models` for a signed-in account, shortened.
    const MODELS: &str = "You are logged in with example.com.\n\nDefault model: grok-4.7\n\n\
         Available models:\n  - default\n  * grok-4.7 (default)\n  - grok-4.6\n  - claude-sonnet-5-5\n  - gpt-5.3-codex\n";

    #[test]
    fn it_is_looked_for_as_grok_and_never_as_grok_build() {
        assert_eq!(BINARY_NAMES, ["grok"]);
        // On a machine with Cursor, `grok-build` is the editor's launcher.
        let dir = tempfile::tempdir().unwrap();
        let launcher = dir.path().join("grok-build");
        std::fs::write(&launcher, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(
            crate::cli::discover::find_in(BINARY_NAMES, &[dir.path().to_path_buf()]),
            None
        );
    }

    #[test]
    fn runs_headless_with_the_messages_stream_and_partial_text() {
        let args = command(&ChatRequest::from_prompt("hi")).args_lossy();
        assert_eq!(&args[..2], ["-p", "-"]);
        assert_eq!(
            value_of(&args, "--output-format").unwrap(),
            "streaming-messages-json"
        );
        assert!(args.contains(&"--include-partial-messages".to_owned()));
    }

    #[test]
    fn the_prompt_goes_to_stdin_and_the_run_uses_the_working_dir() {
        let built = command(&ChatRequest::from_prompt("Fade the card in"));
        assert_eq!(built.cwd.as_deref(), Some(Path::new("/tmp/workspace")));
        assert_eq!(built.stdin.as_deref(), Some("Fade the card in"));
        // The prompt never appears on the command line, where other
        // processes could read it.
        assert!(!built.args_lossy().iter().any(|arg| arg.contains("Fade")));
    }

    #[test]
    fn the_cli_own_tools_are_off_and_nothing_can_prompt() {
        let args = command(&with_mcp()).args_lossy();
        assert_eq!(value_of(&args, "--permission-mode").unwrap(), "dontAsk");
        for flag in [
            "--no-memory",
            "--no-plan",
            "--no-subagents",
            "--disable-web-search",
        ] {
            assert!(args.contains(&flag.to_owned()), "{flag}");
        }
        let removed = value_of(&args, "--disallowed-tools").unwrap();
        let removed: Vec<&str> = removed.split(',').collect();
        for tool in [
            "run_terminal_command",
            "read_file",
            "search_replace",
            "write",
            "image_gen",
            "image_to_video",
            "send_feedback",
        ] {
            assert!(removed.contains(&tool), "{tool} should be removed");
        }
        // The two tools that reach MCP servers stay.
        assert!(!removed.contains(&"use_tool") && !removed.contains(&"search_tool"));
        let denied = values_of(&args, "--deny");
        for rule in [
            "Bash",
            "Read",
            "Edit",
            "Write",
            "Grep",
            "WebFetch",
            "WebSearch",
        ] {
            assert!(denied.contains(&rule.to_owned()), "{rule}");
        }
        assert!(
            !args.iter().any(|arg| {
                arg.contains("always-approve") || arg.contains("yolo") || arg.contains("bypass")
            }),
            "{args:?}"
        );
    }

    #[test]
    fn only_the_moshionly_tools_are_allowed() {
        let args = command(&with_mcp()).args_lossy();
        assert_eq!(values_of(&args, "--allow"), ["MCPTool(moshionly__*)"]);
    }

    #[test]
    fn without_an_endpoint_nothing_is_allowed() {
        let args = command(&ChatRequest::from_prompt("hi")).args_lossy();
        assert!(!args.contains(&"--allow".to_owned()));
    }

    #[test]
    fn an_unsafe_server_name_is_rejected() {
        for name in ["bad name", "2fast", "ends_", "a__b", "semi;colon"] {
            let request = ChatRequest {
                mcp: Some(McpEndpoint::new(name, "http://127.0.0.1:1/mcp")),
                ..ChatRequest::from_prompt("hi")
            };
            let result = build_command(
                Path::new("grok"),
                &request,
                &GrokBuildOptions::default(),
                Path::new("/tmp"),
            );
            assert!(result.is_err(), "{name:?}");
        }
    }

    #[test]
    fn a_run_asks_for_no_trust_to_be_stored_and_leaves_out_what_is_imported() {
        let env = command(&with_mcp()).env;
        let get = |name: &str| {
            env.iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_string_lossy().into_owned())
        };
        assert_eq!(get("GROK_FOLDER_TRUST").as_deref(), Some("0"));
        for tool in ["CLAUDE", "CURSOR"] {
            for kind in ["MCPS", "SKILLS", "HOOKS", "RULES", "AGENTS"] {
                assert_eq!(
                    get(&format!("GROK_{tool}_{kind}_ENABLED")).as_deref(),
                    Some("0"),
                    "{tool} {kind}"
                );
            }
        }

        // Turned off in the settings, the user's other tools are used, but a
        // project server still needs its trust.
        let options = GrokBuildOptions {
            isolate_settings: false,
            ..GrokBuildOptions::default()
        };
        let env = build_command(Path::new("grok"), &with_mcp(), &options, Path::new("/tmp"))
            .unwrap()
            .env;
        assert_eq!(env.len(), 1);
        assert_eq!(env[0].0, "GROK_FOLDER_TRUST");
    }

    #[test]
    fn system_prompt_model_and_session_are_passed_when_present() {
        let request = ChatRequest {
            system_prompt: Some("You edit motion designs.".to_owned()),
            model: Some("grok-4.6".to_owned()),
            session_id: Some("0f0f".to_owned()),
            ..ChatRequest::from_prompt("hi")
        };
        let args = command(&request).args_lossy();
        assert!(args.contains(&"--rules=You edit motion designs.".to_owned()));
        assert_eq!(value_of(&args, "--model").unwrap(), "grok-4.6");
        assert_eq!(value_of(&args, "--resume").unwrap(), "0f0f");
    }

    #[test]
    fn a_system_prompt_that_starts_with_a_dash_is_still_its_flags_value() {
        let request = ChatRequest {
            system_prompt: Some("--yolo is not a flag here".to_owned()),
            ..ChatRequest::from_prompt("hi")
        };
        let args = command(&request).args_lossy();
        assert!(args.contains(&"--rules=--yolo is not a flag here".to_owned()));
        assert!(!args.contains(&"--yolo is not a flag here".to_owned()));
    }

    #[test]
    fn the_default_model_and_empty_prompt_add_no_flags() {
        let request = ChatRequest {
            system_prompt: Some("  ".to_owned()),
            model: Some("default".to_owned()),
            ..ChatRequest::from_prompt("hi")
        };
        let args = command(&request).args_lossy();
        assert!(!args.iter().any(|arg| arg.starts_with("--rules")));
        assert!(!args.contains(&"--model".to_owned()));
        assert!(!args.contains(&"--resume".to_owned()));
    }

    #[test]
    fn a_conversation_that_began_elsewhere_is_written_out_in_the_prompt() {
        let request = ChatRequest {
            messages: vec![
                ChatMessage::user("Fade the card in"),
                ChatMessage::assistant("Done."),
                ChatMessage::user("Make it slower"),
            ],
            ..ChatRequest::default()
        };
        let stdin = command(&request).stdin.unwrap();
        assert!(stdin.contains("[Assistant]\nDone."));
        assert!(stdin.ends_with("Make it slower"));
    }

    #[test]
    fn a_message_with_no_text_is_refused_before_anything_runs() {
        let request = ChatRequest::from_prompt("   ");
        let error = build_command(
            Path::new("grok"),
            &request,
            &GrokBuildOptions::default(),
            Path::new("/tmp"),
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidRequest);
    }

    #[test]
    fn a_thinking_level_is_passed_as_effort_and_default_passes_nothing() {
        let request = ChatRequest::from_prompt("hi");
        let with = |effort: Option<Effort>| {
            let options = GrokBuildOptions {
                effort,
                ..GrokBuildOptions::default()
            };
            build_command(Path::new("grok"), &request, &options, Path::new("/tmp"))
                .unwrap()
                .args_lossy()
        };
        for (level, spelled) in [
            (Effort::Low, "low"),
            (Effort::Medium, "medium"),
            (Effort::High, "high"),
            (Effort::XHigh, "xhigh"),
            (Effort::Max, "max"),
        ] {
            assert_eq!(
                value_of(&with(Some(level)), "--reasoning-effort").unwrap(),
                spelled
            );
        }
        // The AI's own default: no flag at all.
        assert!(!with(None).contains(&"--reasoning-effort".to_owned()));
    }

    #[test]
    fn the_effort_flag_is_found_only_when_help_lists_it() {
        assert!(help_lists_effort(HELP));
        assert!(help_lists_effort("  --effort <level>  Effort"));
        assert!(help_lists_effort("--effort=<level>"));
        assert!(help_lists_effort("--reasoning-effort"));
        // Not listed: other flags that start the same way, or a mention.
        let older = "Options:\n  --effort-mode <m>   Something else\n  --model <model>\n  \
                     Use --effort in a settings file\n";
        assert!(!help_lists_effort(older));
        assert!(!help_lists_effort(""));
    }

    #[test]
    fn the_help_of_xais_cli_is_told_from_another_programs() {
        assert!(help_is_grok_build(HELP));
        assert!(help_is_grok_build("\n\n  Grok Build TUI\nUsage: grok\n"));
        assert!(!help_is_grok_build(
            "grok - extract patterns from log lines\n"
        ));
        assert!(!help_is_grok_build(
            "Usage: grok-build [FOLDER]\nOpens the folder in Cursor.\n"
        ));
        assert!(!help_is_grok_build(""));
        // A mention further down does not count.
        assert!(!help_is_grok_build(
            "Some other tool\n\nSee also: Grok Build\n"
        ));
    }

    #[test]
    fn sign_in_state_is_read_from_whoami_and_nothing_else() {
        let signed_in = r#"{ "status": "authenticated", "isAuthenticated": true,
            "hasAccessToken": true, "userInfo": { "email": "x@example.com" } }"#;
        assert_eq!(parse_signed_in(signed_in, ""), Some(true));
        let signed_out =
            r#"{"status":"unauthenticated","isAuthenticated":false,"message":"Not logged in"}"#;
        assert_eq!(parse_signed_in(signed_out, ""), Some(false));
        // The flag wins over any words around it.
        assert_eq!(
            parse_signed_in(signed_in, "Not logged in: an old token"),
            Some(true)
        );
        assert_eq!(parse_signed_in("{}", ""), None);
    }

    #[test]
    fn a_not_signed_in_message_on_either_stream_means_signed_out() {
        // Nothing on stdout, the message on stderr (and the exit code failing).
        let error = "Error: Not signed in. To authenticate without a browser, run: \
                     grok login --device-code";
        assert_eq!(parse_signed_in("", error), Some(false));
        // The plain-text form, and the form that names a reason.
        assert_eq!(parse_signed_in("Not logged in\n", ""), Some(false));
        assert_eq!(
            parse_signed_in("", "Not logged in: the token has expired"),
            Some(false)
        );
        // Anything else says nothing about it.
        assert_eq!(parse_signed_in("", ""), None);
        assert_eq!(
            parse_signed_in("", "error: unrecognized subcommand 'whoami'"),
            None
        );
        assert_eq!(parse_signed_in("Something went wrong", "timed out"), None);
    }

    #[test]
    fn models_are_read_from_the_listing_with_the_default_named() {
        let listing = parse_models(MODELS);
        assert_eq!(listing.default_model.as_deref(), Some("grok-4.7"));
        let ids: Vec<&str> = listing
            .models
            .iter()
            .map(|model| model.id.as_str())
            .collect();
        // The CLI's own `default` entry is left out: the provider has its own.
        assert_eq!(
            ids,
            ["grok-4.7", "grok-4.6", "claude-sonnet-5-5", "gpt-5.3-codex"]
        );

        // Not signed in: the CLI offers only `default`.
        let signed_out = "You are not authenticated.\n\nDefault model: default\n\n\
                          Available models:\n  * default (default)\n";
        let listing = parse_models(signed_out);
        assert_eq!(listing.default_model.as_deref(), Some("default"));
        assert!(listing.models.is_empty());

        // Output that is not a listing gives nothing.
        assert_eq!(
            parse_models("error: unrecognized subcommand"),
            Listing::default()
        );
        assert_eq!(parse_models(""), Listing::default());
    }

    #[test]
    fn a_name_that_is_not_an_id_is_not_taken_for_a_model() {
        let listing = parse_models(
            "Available models:\n  - grok-4.7\n  - grok-4.7\n  - two words\n  -\n  - $(rm)\n",
        );
        let ids: Vec<&str> = listing
            .models
            .iter()
            .map(|model| model.id.as_str())
            .collect();
        // Repeats are dropped; the first word of an entry is its id; an entry
        // with characters no id has is skipped.
        assert_eq!(ids, ["grok-4.7", "two"]);
    }

    #[cfg(unix)]
    mod with_a_stand_in_cli {
        use super::*;
        use crate::cli::test_support::{collect_events, fake_agent, fixture_path};
        use crate::event::{ChatEvent, event_channel};

        /// A stand-in `grok` that answers `--help` with `help`, counts how
        /// often it is asked, answers `whoami` with `whoami` and `models`
        /// with the listing, and for a turn records what it was given, one
        /// argument to a line, and plays back the recorded stream.
        fn stand_in_with(dir: &Path, help: &str, whoami: &str) -> PathBuf {
            stand_in_running(dir, help, &format!("cat <<'WHOAMI'\n{whoami}\nWHOAMI\n"))
        }

        /// The same stand-in with the shell commands `whoami_script` for
        /// `whoami`, for answers that are not plain output and exit 0.
        fn stand_in_running(dir: &Path, help: &str, whoami_script: &str) -> PathBuf {
            let script = format!(
                "case \"$1\" in\n\
                 --version) echo 'grok 2.0.13 (c886b8920efa, public 1.0.104) [unified]';;\n\
                 whoami) {whoami_script};;\n\
                 models) cat <<'MODELS'\n{MODELS}\nMODELS\n;;\n\
                 --help) echo x >> \"$0.helps\"; cat <<'HELP'\n{help}\nHELP\n;;\n\
                 *) cat > \"$0.stdin\"; printf '%s\\n' \"$@\" > \"$0.args\"; pwd > \"$0.cwd\"; \
                 env | grep '^GROK_' | sort > \"$0.env\"; cat {};;\n\
                 esac",
                fixture_path("grok-build/tool_call.jsonl")
            );
            fake_agent(dir, "grok", &script)
        }

        const SIGNED_IN: &str = r#"{"status":"authenticated","isAuthenticated":true}"#;
        const SIGNED_OUT: &str =
            r#"{"status":"unauthenticated","isAuthenticated":false,"message":"Not logged in"}"#;

        fn stand_in(dir: &Path) -> PathBuf {
            stand_in_with(dir, HELP, SIGNED_IN)
        }

        fn provider(binary: &Path) -> GrokBuild {
            GrokBuild::with_options(GrokBuildOptions {
                binary: Some(binary.to_path_buf()),
                ..GrokBuildOptions::default()
            })
        }

        fn request(workspace: &Path) -> ChatRequest {
            ChatRequest {
                mcp: Some(McpEndpoint::new("moshionly", "http://127.0.0.1:47821/mcp")),
                working_dir: Some(workspace.join("workspace")),
                ..ChatRequest::from_prompt("Call the echo tool")
            }
        }

        fn recorded(binary: &Path, extension: &str) -> String {
            std::fs::read_to_string(format!("{}.{extension}", binary.display())).unwrap()
        }

        #[tokio::test]
        async fn an_installed_and_signed_in_cli_is_ready_and_offers_a_thinking_level() {
            let dir = tempfile::tempdir().unwrap();
            let readiness = provider(&stand_in(dir.path())).check_ready().await;
            assert!(readiness.is_ready(), "{readiness:?}");
            assert_eq!(readiness.version.as_deref(), Some("2.0.13"));
            assert!(readiness.message.contains("Grok Build 2.0.13"));
            assert!(readiness.message.contains("signed in"));
            assert!(readiness.effort);
        }

        #[tokio::test]
        async fn a_cli_that_is_not_signed_in_says_what_to_run() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in_with(dir.path(), HELP, SIGNED_OUT);
            let readiness = provider(&binary).check_ready().await;
            assert_eq!(readiness.state, ReadyState::NotSignedIn);
            assert!(
                readiness.message.contains("`grok login`"),
                "{}",
                readiness.message
            );
            assert!(!readiness.effort);
        }

        #[tokio::test]
        async fn a_cli_that_fails_with_a_not_signed_in_error_is_not_signed_in() {
            let dir = tempfile::tempdir().unwrap();
            // Nothing on stdout, the error on stderr, and a failing exit.
            let binary = stand_in_running(
                dir.path(),
                HELP,
                "echo 'Error: Not signed in. To authenticate without a browser, run: \
                 grok login --device-code' >&2; exit 1",
            );
            let readiness = provider(&binary).check_ready().await;
            assert_eq!(readiness.state, ReadyState::NotSignedIn, "{readiness:?}");
            assert!(
                readiness.message.contains("`grok login`"),
                "{}",
                readiness.message
            );
            assert!(!readiness.is_ready());
        }

        #[tokio::test]
        async fn a_cli_whose_sign_in_cannot_be_checked_is_still_used() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in_with(dir.path(), HELP, "error: unrecognized subcommand");
            let readiness = provider(&binary).check_ready().await;
            assert!(readiness.is_ready());
            assert!(readiness.message.contains("could not be checked"));
        }

        #[tokio::test]
        async fn another_program_called_grok_is_not_taken_for_the_cli() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in_with(
                dir.path(),
                "grok - extract patterns from log lines",
                SIGNED_IN,
            );
            let grok = provider(&binary);
            let readiness = grok.check_ready().await;
            assert_eq!(readiness.state, ReadyState::NotInstalled);
            assert!(readiness.message.contains("not xAI's Grok Build"));
            assert!(readiness.message.contains("https://x.ai/cli"));

            // And it is never handed a prompt.
            let events = collect_events(&grok, ChatRequest::from_prompt("a secret plan")).await;
            assert!(
                matches!(&events[0], ChatEvent::Error { message, .. } if message.contains("not xAI's Grok Build")),
                "{events:?}"
            );
            assert!(!Path::new(&format!("{}.stdin", binary.display())).exists());
        }

        #[tokio::test]
        async fn a_cli_that_does_not_answer_its_help_is_reported_as_unknown() {
            let dir = tempfile::tempdir().unwrap();
            let binary = fake_agent(dir.path(), "grok", "exit 1");
            let readiness = provider(&binary).check_ready().await;
            assert_eq!(readiness.state, ReadyState::Unknown);
        }

        #[tokio::test]
        async fn the_models_come_from_the_cli_with_its_default_first() {
            let dir = tempfile::tempdir().unwrap();
            let models = provider(&stand_in(dir.path())).list_models().await.unwrap();
            assert_eq!(models[0], ModelInfo::new("default", "Default (grok-4.7)"));
            let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
            assert_eq!(
                ids,
                [
                    "default",
                    "grok-4.7",
                    "grok-4.6",
                    "claude-sonnet-5-5",
                    "gpt-5.3-codex"
                ]
            );
        }

        #[tokio::test]
        async fn without_a_listing_the_default_is_offered() {
            let models = missing().list_models().await.unwrap();
            assert_eq!(
                models,
                [ModelInfo::new("default", "Default (as set in Grok Build)")]
            );
        }

        #[tokio::test]
        async fn a_whole_turn_with_a_tool_call_comes_through_and_runs_as_intended() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in(dir.path());
            let events = collect_events(&provider(&binary), request(dir.path())).await;

            assert!(matches!(events[0], ChatEvent::SessionStarted { .. }));
            assert!(events.iter().any(|event| matches!(
                event,
                ChatEvent::ToolCallStarted { name, input, .. }
                    if name == "echo" && input == &json!({ "text": "hello" })
            )));
            assert!(events.iter().any(|event| matches!(
                event,
                ChatEvent::ToolCallFinished { ok: true, summary, .. } if summary == "echo: hello"
            )));
            assert!(text_of(&events).ends_with("ok"));
            assert_eq!(
                events.last(),
                Some(&ChatEvent::Finished {
                    stop_reason: StopReason::EndTurn
                })
            );

            // The stand-in saw the prompt on stdin, ran in the workspace, and
            // got the arguments and environment that keep the run contained.
            assert_eq!(recorded(&binary, "stdin"), "Call the echo tool");
            assert!(recorded(&binary, "cwd").trim().ends_with("workspace"));
            let args = recorded(&binary, "args");
            let args: Vec<String> = args.lines().map(str::to_owned).collect();
            assert_eq!(values_of(&args, "--allow"), ["MCPTool(moshionly__*)"]);
            assert_eq!(value_of(&args, "--permission-mode").unwrap(), "dontAsk");
            let env = recorded(&binary, "env");
            assert!(env.contains("GROK_FOLDER_TRUST=0"), "{env}");
            assert!(env.contains("GROK_CLAUDE_MCPS_ENABLED=0"), "{env}");
            // The one MCP server it was told about is in the workspace.
            let config =
                std::fs::read_to_string(dir.path().join("workspace/.grok/config.toml")).unwrap();
            assert!(config.contains("[mcp_servers.moshionly]"));
            assert!(config.contains("http://127.0.0.1:47821/mcp"));
        }

        fn text_of(events: &[ChatEvent]) -> String {
            events
                .iter()
                .filter_map(|event| match event {
                    ChatEvent::TextDelta { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        }

        #[tokio::test]
        async fn a_turn_without_an_endpoint_leaves_no_server_behind() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in(dir.path());
            let grok = provider(&binary);
            let first = request(dir.path());
            collect_events(&grok, first.clone()).await;
            let config = dir.path().join("workspace/.grok/config.toml");
            assert!(config.exists());

            let second = ChatRequest { mcp: None, ..first };
            collect_events(&grok, second).await;
            assert!(!config.exists());
            let args = recorded(&binary, "args");
            assert!(!args.contains("--allow"), "{args}");
        }

        #[tokio::test]
        async fn a_recorded_session_id_is_passed_back_to_resume() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in(dir.path());
            let request = ChatRequest {
                session_id: Some("00000000-0000-4000-8000-000000000001".to_owned()),
                ..request(dir.path())
            };
            collect_events(&provider(&binary), request).await;
            let args = recorded(&binary, "args");
            let args: Vec<String> = args.lines().map(str::to_owned).collect();
            assert_eq!(
                value_of(&args, "--resume").unwrap(),
                "00000000-0000-4000-8000-000000000001"
            );
        }

        #[tokio::test]
        async fn a_failure_with_only_stderr_ends_with_an_error_and_one_finished() {
            let dir = tempfile::tempdir().unwrap();
            let script = "case \"$1\" in\n\
                 --version) echo 'grok 2.0.13 (x) [unified]';;\n\
                 --help) echo 'Grok Build TUI';;\n\
                 *) cat > /dev/null; echo 'Error: Not logged in. Run `grok login`.' >&2; exit 1;;\n\
                 esac";
            let binary = fake_agent(dir.path(), "grok", script);
            let events = collect_events(&provider(&binary), request(dir.path())).await;
            let finished = events
                .iter()
                .filter(|event| matches!(event, ChatEvent::Finished { .. }))
                .count();
            assert_eq!(finished, 1);
            assert!(matches!(
                events[events.len() - 2],
                ChatEvent::Error {
                    kind: ErrorKind::NotSignedIn,
                    ..
                }
            ));
        }

        #[tokio::test]
        async fn a_cli_that_dies_early_is_explained_with_its_stderr() {
            let dir = tempfile::tempdir().unwrap();
            let script = "case \"$1\" in\n\
                 --help) echo 'Grok Build TUI';;\n\
                 *) echo \"error: unexpected argument '--frobnicate' found\" >&2; exit 2;;\n\
                 esac";
            let binary = fake_agent(dir.path(), "grok", script);
            let events = collect_events(&provider(&binary), request(dir.path())).await;
            match &events[0] {
                ChatEvent::Error { message, kind } => {
                    assert_eq!(*kind, ErrorKind::Other);
                    assert!(message.contains("unexpected argument"), "{message}");
                }
                other => panic!("expected an error, got {other:?}"),
            }
        }

        #[tokio::test]
        async fn cancelling_stops_the_cli_and_reports_cancelled() {
            let dir = tempfile::tempdir().unwrap();
            // Announces the session, then hangs like a slow model call.
            let script = "case \"$1\" in\n\
                 --help) echo 'Grok Build TUI';;\n\
                 *) echo $$ > \"$0.pid\"; echo '{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s1\"}'; sleep 300;;\n\
                 esac";
            let binary = fake_agent(dir.path(), "grok", script);
            let provider = provider(&binary);
            let cancel = CancellationToken::new();
            let (events, mut receiver) = event_channel();
            let task = tokio::spawn({
                let cancel = cancel.clone();
                let request = request(dir.path());
                async move { provider.send(request, events, cancel).await }
            });

            assert_eq!(
                receiver.recv().await,
                Some(ChatEvent::SessionStarted {
                    session_id: "s1".to_owned()
                })
            );
            let started = std::time::Instant::now();
            cancel.cancel();
            assert_eq!(
                receiver.recv().await,
                Some(ChatEvent::Finished {
                    stop_reason: StopReason::Cancelled
                })
            );
            task.await.unwrap();
            assert!(started.elapsed() < std::time::Duration::from_secs(10));

            let pid: i32 = recorded(&binary, "pid").trim().parse().unwrap();
            let alive = nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok();
            assert!(!alive, "the CLI process survived cancellation");
        }

        #[tokio::test]
        async fn dropping_the_receiver_stops_the_cli() {
            let dir = tempfile::tempdir().unwrap();
            let script = "case \"$1\" in\n--help) echo 'Grok Build TUI';;\n*) sleep 300;;\nesac";
            let binary = fake_agent(dir.path(), "grok", script);
            let provider = provider(&binary);
            let (events, receiver) = event_channel();
            drop(receiver);
            let started = std::time::Instant::now();
            provider
                .send(request(dir.path()), events, CancellationToken::new())
                .await;
            assert!(started.elapsed() < std::time::Duration::from_secs(10));
        }

        #[tokio::test]
        async fn a_stop_during_a_slow_help_ends_the_turn_at_once() {
            let dir = tempfile::tempdir().unwrap();
            let script = "case \"$1\" in\n--help) sleep 30;;\n*) cat > /dev/null; echo \"$@\" > \"$0.args\";;\nesac";
            let binary = fake_agent(dir.path(), "grok", script);
            let grok = provider(&binary);
            let (events, mut receiver) = event_channel();
            let cancel = CancellationToken::new();
            let started = std::time::Instant::now();
            let task = {
                let cancel = cancel.clone();
                tokio::spawn(async move {
                    grok.send(ChatRequest::from_prompt("hi"), events, cancel)
                        .await;
                })
            };
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            cancel.cancel();
            let mut finished = None;
            while let Some(event) = receiver.recv().await {
                if let ChatEvent::Finished { stop_reason } = event {
                    finished = Some(stop_reason);
                }
            }
            task.await.unwrap();
            assert_eq!(finished, Some(StopReason::Cancelled));
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
            assert!(
                !Path::new(&format!("{}.args", binary.display())).exists(),
                "nothing was sent to the AI"
            );
        }

        #[tokio::test]
        async fn the_help_is_read_once_and_the_level_is_passed_only_when_it_is_listed() {
            let dir = tempfile::tempdir().unwrap();
            let binary = stand_in(dir.path());
            let leveled = GrokBuild::with_options(GrokBuildOptions {
                binary: Some(binary.clone()),
                effort: Some(Effort::XHigh),
                ..GrokBuildOptions::default()
            });
            for _ in 0..3 {
                assert!(leveled.check_ready().await.effort);
            }
            collect_events(&leveled, ChatRequest::from_prompt("hi")).await;
            let asked = recorded(&binary, "helps");
            assert_eq!(asked.lines().count(), 1, "the help was read again");
            let args = recorded(&binary, "args");
            assert!(args.contains("--reasoning-effort\nxhigh"), "{args}");

            // A CLI whose help does not list the flag is not sent it: it
            // would refuse the whole command.
            let dir = tempfile::tempdir().unwrap();
            let older = "Grok Build TUI\n\nOptions:\n      --model <MODEL>\n";
            let binary = stand_in_with(dir.path(), older, SIGNED_IN);
            let leveled = GrokBuild::with_options(GrokBuildOptions {
                binary: Some(binary.clone()),
                effort: Some(Effort::High),
                ..GrokBuildOptions::default()
            });
            assert!(!leveled.check_ready().await.effort);
            collect_events(&leveled, ChatRequest::from_prompt("hi")).await;
            let args = recorded(&binary, "args");
            assert!(!args.contains("--reasoning-effort"), "{args}");
        }

        #[tokio::test]
        async fn a_help_that_failed_is_not_remembered_as_no_flag() {
            let dir = tempfile::tempdir().unwrap();
            // The first help fails without a word, like a start that was cut
            // short, and the next one answers.
            let script = format!(
                "case \"$1\" in\n\
                 --version) echo 'grok 2.0.13 (x) [unified]';;\n\
                 whoami) echo '{SIGNED_IN}';;\n\
                 --help) if [ -f \"$0.failed\" ]; then cat <<'HELP'\n{HELP}\nHELP\n\
                 else touch \"$0.failed\"; exit 1; fi;;\n\
                 *) cat > /dev/null; printf '%s\\n' \"$@\" > \"$0.args\"; cat {};;\n\
                 esac",
                fixture_path("grok-build/tool_call.jsonl")
            );
            let binary = fake_agent(dir.path(), "grok", &script);
            let grok = provider(&binary);
            assert_eq!(grok.check_ready().await.state, ReadyState::Unknown);
            let readiness = grok.check_ready().await;
            assert!(readiness.is_ready() && readiness.effort, "{readiness:?}");
        }
    }

    fn missing() -> GrokBuild {
        GrokBuild::with_options(GrokBuildOptions {
            binary: Some(PathBuf::from("/nonexistent/grok")),
            ..GrokBuildOptions::default()
        })
    }

    #[tokio::test]
    async fn a_missing_binary_is_not_installed_and_says_where_to_get_it() {
        let readiness = missing().check_ready().await;
        assert_eq!(readiness.state, ReadyState::NotInstalled);
        assert!(readiness.message.contains("not installed"));
        assert!(readiness.message.contains("https://x.ai/cli"));
        assert!(readiness.message.contains("`grok login`"));
    }

    #[tokio::test]
    async fn sending_without_the_binary_fails_cleanly() {
        use crate::event::{ChatEvent, event_channel};

        let (events, mut receiver) = event_channel();
        missing()
            .send(
                ChatRequest::from_prompt("hi"),
                events,
                CancellationToken::new(),
            )
            .await;
        assert_eq!(
            receiver.recv().await,
            Some(ChatEvent::Error {
                message: "grok is not installed".to_owned(),
                kind: ErrorKind::NotInstalled,
            })
        );
        assert_eq!(
            receiver.recv().await,
            Some(ChatEvent::Finished {
                stop_reason: StopReason::Error
            })
        );
        assert_eq!(receiver.recv().await, None);
    }

    #[test]
    fn it_is_listed_as_a_subscription_without_a_key_and_verified() {
        let info = GrokBuild::new().info();
        assert_eq!(info.id, "grok-build");
        assert_eq!(info.name, "Grok Build");
        assert_eq!(info.kind, ProviderKind::Subscription);
        let capabilities = GrokBuild::new().capabilities();
        assert_eq!(capabilities.tools, ToolTransport::Mcp);
        assert!(capabilities.resume && capabilities.thinking && capabilities.live_model_list);
        assert!(!capabilities.needs_api_key);
        // The CLI documents no way to send an image in a headless prompt.
        assert!(!capabilities.images);
    }
}
