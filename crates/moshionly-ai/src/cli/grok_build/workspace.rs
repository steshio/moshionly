//! The file that scopes a Grok Build run.
//!
//! Grok Build has no flag for "attach only this MCP server". It reads MCP
//! servers from `.grok/config.toml` in the folder it runs in, so before
//! every turn the provider writes that file into the app-owned working
//! directory. It names the Moshionly MCP server and nothing else. When a
//! request has no server, a file left by an earlier turn is removed, so a
//! stale address never outlives its chat.
//!
//! What the run may and may not do is on the command line, not in a file:
//! rules given there are always enforced, whereas a project's own rules only
//! count in a folder the CLI trusts.
//!
//! Nothing outside that directory is written. The user's own configuration
//! under `~/.grok` is never modified.

use std::fmt::Write as _;
use std::path::Path;

use crate::chat::{ChatRequest, McpEndpoint};
use crate::cli::files::{create_dir, remove_if_present, write_if_changed};
use crate::cli::prompt::validate_mcp_name;
use crate::error::{AiError, ErrorKind};

/// Checks that `name` is a server name Grok Build accepts: safe on a command
/// line (see [`validate_mcp_name`]), and one the CLI can build tool names
/// from. It lists a server's tools as `<server>__<tool>`, and skips a server
/// whose name starts with a digit or a dash, or ends with an underscore.
pub(super) fn validate_server_name(name: &str) -> Result<(), AiError> {
    validate_mcp_name(name)?;
    let starts_well = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if starts_well && !name.ends_with('_') {
        Ok(())
    } else {
        Err(AiError::from_kind(
            ErrorKind::InvalidRequest,
            format!(
                "Grok Build needs the MCP server name {name:?} to start with a letter and \
                 not to end with '_'"
            ),
        ))
    }
}

/// Writes the configuration for one turn into `workspace`.
pub(super) fn write_workspace_files(
    workspace: &Path,
    request: &ChatRequest,
) -> Result<(), AiError> {
    let config_dir = workspace.join(".grok");
    let config_path = config_dir.join("config.toml");
    match config_toml(request.mcp.as_ref()) {
        Some(config) => {
            create_dir(&config_dir)?;
            write_if_changed(&config_path, &config)
        }
        None => remove_if_present(&config_path),
    }
}

/// The project-level configuration: only the Moshionly server. `None` when
/// there is no server to name.
pub(super) fn config_toml(mcp: Option<&McpEndpoint>) -> Option<String> {
    let mcp = mcp?;
    let mut config = String::from(
        "# Written by Moshionly before every chat. Changes made here are overwritten.\n",
    );
    // The name is a bare key: validation lets only letters, digits, '-' and
    // '_' through.
    let _ = writeln!(config, "[mcp_servers.{}]", mcp.name);
    let _ = writeln!(config, "url = {}", toml_string(&mcp.url));
    Some(config)
}

/// `text` as a TOML basic string.
fn toml_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(quoted, "\\u{:04X}", u32::from(c));
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request_with_mcp(url: &str) -> ChatRequest {
        ChatRequest {
            mcp: Some(McpEndpoint::new("moshionly", url)),
            ..ChatRequest::from_prompt("hi")
        }
    }

    #[test]
    fn only_the_moshionly_server_is_configured() {
        let mcp = McpEndpoint::new("moshionly", "http://127.0.0.1:47821/mcp");
        let config = config_toml(Some(&mcp)).unwrap();
        assert!(config.contains("[mcp_servers.moshionly]\n"));
        assert!(config.contains("url = \"http://127.0.0.1:47821/mcp\"\n"));
        assert_eq!(config.matches("[mcp_servers.").count(), 1);
        assert_eq!(config_toml(None), None);
    }

    #[test]
    fn the_address_is_quoted_so_that_it_cannot_break_out_of_its_line() {
        let mcp = McpEndpoint::new("moshionly", "http://x/\"\nurl = \"evil\\");
        let config = config_toml(Some(&mcp)).unwrap();
        assert!(
            config.contains(r#"url = "http://x/\"\nurl = \"evil\\""#),
            "{config}"
        );
        assert_eq!(config.lines().count(), 3, "{config}");
        assert_eq!(toml_string("a\u{1}b"), "\"a\\u0001b\"");
    }

    #[test]
    fn server_names_the_cli_would_skip_are_rejected() {
        for good in ["moshionly", "_moshionly", "moshi-only", "moshi_2"] {
            assert!(validate_server_name(good).is_ok(), "{good}");
        }
        for bad in ["", "2fast", "-dash", "ends_", "a__b", "two words", "a.b"] {
            assert!(validate_server_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_file_is_written_to_the_workspace_and_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        write_workspace_files(dir.path(), &request_with_mcp("http://127.0.0.1:1/mcp")).unwrap();
        let written = std::fs::read_to_string(dir.path().join(".grok/config.toml")).unwrap();
        assert!(written.contains("http://127.0.0.1:1/mcp"));
        let entries: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, [".grok"]);
    }

    #[test]
    fn a_changed_endpoint_replaces_the_old_one_and_leaves_no_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        write_workspace_files(dir.path(), &request_with_mcp("http://127.0.0.1:1/mcp")).unwrap();
        write_workspace_files(dir.path(), &request_with_mcp("http://127.0.0.1:2/mcp")).unwrap();
        let written = std::fs::read_to_string(dir.path().join(".grok/config.toml")).unwrap();
        assert!(written.contains(":2/mcp") && !written.contains(":1/mcp"));
        let leftovers: Vec<_> = std::fs::read_dir(dir.path().join(".grok"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn a_server_from_an_earlier_turn_is_removed_when_there_is_none() {
        let dir = tempfile::tempdir().unwrap();
        write_workspace_files(dir.path(), &request_with_mcp("http://127.0.0.1:1/mcp")).unwrap();
        let path = dir.path().join(".grok/config.toml");
        assert!(path.exists());
        write_workspace_files(dir.path(), &ChatRequest::from_prompt("hi")).unwrap();
        assert!(!path.exists());
        // Removing it twice is not an error.
        write_workspace_files(dir.path(), &ChatRequest::from_prompt("hi")).unwrap();
    }

    #[test]
    fn unchanged_files_are_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let request = request_with_mcp("http://127.0.0.1:1/mcp");
        write_workspace_files(dir.path(), &request).unwrap();
        let path = dir.path().join(".grok/config.toml");
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_workspace_files(dir.path(), &request).unwrap();
        let after = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(before, after);
    }
}
