//! Runs the real `grok` CLI (xAI's Grok Build). Ignored by default.
//!
//! ```text
//! cargo test -p moshionly-ai --test grok_build_live -- --ignored --nocapture
//! ```
//!
//! `the_installed_cli_reports_its_state` costs nothing and passes whether or
//! not anyone is signed in: it only reads the version, the sign-in state and
//! the model list. `grok_build_calls_the_attached_tool` needs a signed-in CLI
//! and spends a little of the subscription. Both start the CLI from an empty
//! folder, so it finds no project to read.

#[path = "support/echo_mcp.rs"]
mod echo_mcp;

use echo_mcp::EchoMcpServer;
use moshionly_ai::{
    CancellationToken, ChatEvent, ChatProvider, ChatRequest, ErrorKind, GrokBuild, McpEndpoint,
    ReadyState, StopReason, event_channel,
};

async fn run(provider: &GrokBuild, request: ChatRequest) -> Vec<ChatEvent> {
    let (events, mut receiver) = event_channel();
    provider
        .send(request, events, CancellationToken::new())
        .await;
    let mut collected = Vec::new();
    while let Some(event) = receiver.recv().await {
        println!("{event:?}");
        collected.push(event);
    }
    collected
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the grok CLI to be installed"]
async fn the_installed_cli_reports_its_state() {
    let provider = GrokBuild::new();
    let readiness = provider.check_ready().await;
    println!("readiness: {:?} {}", readiness.state, readiness.message);
    assert_ne!(readiness.state, ReadyState::NotInstalled);
    assert!(readiness.version.is_some(), "the version should be read");

    let models = provider.list_models().await.unwrap();
    println!("models: {models:?}");
    assert_eq!(models[0].id, "default");

    if readiness.state == ReadyState::NotSignedIn {
        // Nobody is signed in, so a turn costs nothing and must say why it
        // failed.
        let workspace = tempfile::tempdir().unwrap();
        let request = ChatRequest {
            working_dir: Some(workspace.path().to_path_buf()),
            ..ChatRequest::from_prompt("Reply with the single word ready")
        };
        let events = run(&provider, request).await;
        assert!(events.iter().any(|event| matches!(
            event,
            ChatEvent::Error {
                kind: ErrorKind::NotSignedIn,
                ..
            }
        )));
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Finished {
                stop_reason: StopReason::Error
            })
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs the real grok CLI and spends subscription usage"]
async fn grok_build_calls_the_attached_tool() {
    let provider = GrokBuild::new();
    let readiness = provider.check_ready().await;
    println!("readiness: {:?} {}", readiness.state, readiness.message);
    assert_eq!(
        readiness.state,
        ReadyState::Ready,
        "Grok Build must be installed and signed in for this test"
    );

    let server = EchoMcpServer::start().await.unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let request = ChatRequest {
        system_prompt: Some("You are a test assistant inside a design app.".to_owned()),
        mcp: Some(McpEndpoint::new("moshionly", server.url())),
        working_dir: Some(workspace.path().to_path_buf()),
        ..ChatRequest::from_prompt(
            "Call the echo tool with the text ping, then reply with only the word done.",
        )
    };
    let collected = run(&provider, request).await;

    assert!(matches!(collected[0], ChatEvent::SessionStarted { .. }));
    let started = collected
        .iter()
        .find_map(|event| match event {
            ChatEvent::ToolCallStarted { name, input, .. } => Some((name.clone(), input.clone())),
            _ => None,
        })
        .expect("the model should call the tool");
    assert_eq!(
        started.0, "echo",
        "the server prefix and the CLI's own wrapper should be removed"
    );
    assert_eq!(started.1["text"], "ping");
    assert!(collected.iter().any(|event| matches!(
        event,
        ChatEvent::ToolCallFinished { ok: true, summary, .. } if summary.contains("echo: ping")
    )));
    // The CLI's own search and use-tool steps never show as calls of their own.
    assert!(!collected.iter().any(|event| matches!(
        event,
        ChatEvent::ToolCallStarted { name, .. } if name == "search_tool" || name == "use_tool"
    )));
    let answer: String = collected
        .iter()
        .filter_map(|event| match event {
            ChatEvent::TextDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        answer.to_lowercase().contains("done"),
        "answer was {answer:?}"
    );
    assert_eq!(
        collected.last(),
        Some(&ChatEvent::Finished {
            stop_reason: StopReason::EndTurn
        })
    );

    // The server's own record: the CLI listed the tools and called ours.
    assert!(server.methods().iter().any(|method| method == "tools/list"));
    assert_eq!(server.calls().len(), 1);
}
