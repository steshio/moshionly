//! The way forward after a failure: what to tell the person and which
//! buttons to offer, by kind of failure and provider.

use moshionly_ai::ErrorKind;

/// A button offered under an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// Open the AI settings.
    OpenSettings,
    /// Send the same message again.
    TryAgain,
    /// Open the list of models, to pick another.
    ChooseModel,
    /// Open the AI's details in the settings, to sign in again.
    Reconnect,
    /// Open the window that turns the agent connection on.
    TurnOn,
}

/// What the panel says about a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Help {
    /// A short headline.
    pub title: String,
    /// One or two sentences saying what to do. Text in backticks is a
    /// command to type.
    pub advice: String,
    /// The buttons to offer, most useful first.
    pub remedies: Vec<Remedy>,
}

/// The help for a failure of `kind` from the provider `provider_id`, called
/// `provider_name` in the interface.
pub fn help(kind: ErrorKind, provider_id: &str, provider_name: &str) -> Help {
    use Remedy::{ChooseModel, OpenSettings, Reconnect, TryAgain};
    let name = provider_name;
    let (title, advice, remedies) = match kind {
        ErrorKind::NotInstalled => (
            format!("{name} is not installed"),
            match sign_in_command(provider_id) {
                Some(command) => format!(
                    "Install {name}, then open Terminal and run `{command}` once to sign in. \
                     Or choose another AI in the settings."
                ),
                None => format!("Install {name}, or choose another AI in the settings."),
            },
            vec![OpenSettings, TryAgain],
        ),
        ErrorKind::NotSignedIn => (
            format!("{name} is not signed in"),
            match sign_in_command(provider_id) {
                Some(command) => {
                    format!("Open Terminal and run `{command}` once to sign in, then try again.")
                }
                None => format!("Sign in to {name}, then try again."),
            },
            vec![Reconnect, TryAgain],
        ),
        ErrorKind::MissingKey => (
            format!("{name} needs an API key"),
            "Add your key in the AI settings. It is kept in your system's keychain.".to_owned(),
            vec![OpenSettings],
        ),
        ErrorKind::InvalidKey => (
            format!("{name} did not accept the key"),
            "Check the key in the AI settings, or create a new one with the AI company.".to_owned(),
            vec![OpenSettings],
        ),
        ErrorKind::RateLimited => (
            "Usage limit reached".to_owned(),
            format!(
                "{name} asked to slow down. Wait a little and try again, or pick another model."
            ),
            vec![TryAgain, ChooseModel],
        ),
        ErrorKind::Overloaded => (
            format!("{name} is busy right now"),
            "The AI company's servers are overloaded. This is not a problem with your file. \
             Wait a moment and try again, or pick another model."
                .to_owned(),
            vec![TryAgain, ChooseModel],
        ),
        ErrorKind::ModelUnavailable => (
            "That model is not available".to_owned(),
            "Pick another model with the model button under the box.".to_owned(),
            vec![ChooseModel, OpenSettings],
        ),
        ErrorKind::InvalidRequest => (
            "The request was refused".to_owned(),
            "Try a shorter message, or start a new chat.".to_owned(),
            vec![TryAgain],
        ),
        ErrorKind::Network if is_local(provider_id) => (
            format!("Could not reach {name}"),
            format!("Make sure {name} is running on this computer, then try again."),
            vec![TryAgain, OpenSettings],
        ),
        ErrorKind::Network => (
            format!("Could not reach {name}"),
            "Check your internet connection, then try again.".to_owned(),
            vec![TryAgain, OpenSettings],
        ),
        ErrorKind::Protocol => (
            format!("Unexpected answer from {name}"),
            "Try again. If it keeps happening, try another AI.".to_owned(),
            vec![TryAgain, OpenSettings],
        ),
        ErrorKind::Other => (
            "Something went wrong".to_owned(),
            "Try again, or check the AI settings.".to_owned(),
            vec![TryAgain, OpenSettings],
        ),
    };
    Help {
        title,
        advice,
        remedies,
    }
}

/// The buttons under an error card, at most two: the remedies for the
/// failure, most useful first.
///
/// When the AI in use edits only through the agent connection and that is
/// off (`needs_connection`), a failure of no known kind is the one that can
/// come from it, because a connection that did not come up is reported as
/// that. Then turning it on leads, ahead of the first remedy. Every other
/// failure keeps its own remedies: the banner above the box already offers
/// the connection, and it is no way out of a busy server or a sign-in.
pub fn card_remedies(help: &Help, kind: ErrorKind, needs_connection: bool) -> Vec<Remedy> {
    let mut remedies = help.remedies.clone();
    if needs_connection && kind == ErrorKind::Other {
        remedies.insert(0, Remedy::TurnOn);
    }
    remedies.truncate(2);
    remedies
}

/// The button text for a remedy.
pub fn remedy_label(remedy: Remedy) -> &'static str {
    match remedy {
        Remedy::OpenSettings => "Open AI settings",
        Remedy::TryAgain => "Try again",
        Remedy::ChooseModel => "Choose another model",
        Remedy::Reconnect => "Reconnect",
        Remedy::TurnOn => "Turn on…",
    }
}

/// The command that signs a person in to an agent CLI.
fn sign_in_command(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        "claude-code" => Some("claude"),
        "cursor-agent" => Some("cursor-agent login"),
        "codex" => Some("codex login"),
        "gemini-cli" => Some("gemini"),
        "grok-build" => Some("grok login"),
        _ => None,
    }
}

/// True for providers that run on the person's own computer.
fn is_local(provider_id: &str) -> bool {
    moshionly_ai::openai_preset(provider_id).is_some_and(|preset| preset.local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cli_that_is_not_signed_in_says_what_to_run() {
        let help = help(ErrorKind::NotSignedIn, "claude-code", "Claude Code");
        assert_eq!(help.title, "Claude Code is not signed in");
        assert!(help.advice.contains("run `claude` once"), "{}", help.advice);
        assert_eq!(help.remedies, vec![Remedy::Reconnect, Remedy::TryAgain]);
        let help = super::help(ErrorKind::NotInstalled, "cursor-agent", "Cursor Agent");
        assert!(
            help.advice.contains("`cursor-agent login`"),
            "{}",
            help.advice
        );
    }

    #[test]
    fn grok_build_says_to_run_grok_login() {
        let signed_out = help(ErrorKind::NotSignedIn, "grok-build", "Grok Build");
        assert_eq!(signed_out.title, "Grok Build is not signed in");
        assert!(
            signed_out.advice.contains("`grok login`"),
            "{}",
            signed_out.advice
        );
        let missing = help(ErrorKind::NotInstalled, "grok-build", "Grok Build");
        assert!(
            missing.advice.contains("`grok login`"),
            "{}",
            missing.advice
        );
    }

    #[test]
    fn turning_on_the_connection_never_pushes_out_the_remedy_for_the_failure() {
        use Remedy::{ChooseModel, OpenSettings, Reconnect, TryAgain, TurnOn};
        let remedies = |kind: ErrorKind, needs_connection: bool| {
            card_remedies(
                &help(kind, "claude-code", "Claude Code"),
                kind,
                needs_connection,
            )
        };
        // A busy server, a limit, a sign-in or the network: the connection is
        // not the way out, so the buttons are the ones for the failure.
        assert_eq!(
            remedies(ErrorKind::Overloaded, true),
            [TryAgain, ChooseModel]
        );
        assert_eq!(
            remedies(ErrorKind::RateLimited, true),
            [TryAgain, ChooseModel]
        );
        assert_eq!(
            remedies(ErrorKind::NotSignedIn, true),
            [Reconnect, TryAgain]
        );
        assert_eq!(remedies(ErrorKind::Network, true), [TryAgain, OpenSettings]);
        assert_eq!(
            remedies(ErrorKind::ModelUnavailable, true),
            [ChooseModel, OpenSettings]
        );
        for kind in [
            ErrorKind::Overloaded,
            ErrorKind::NotSignedIn,
            ErrorKind::Network,
        ] {
            assert_eq!(remedies(kind, true), remedies(kind, false));
        }
        // A failure of no known kind can be the connection that did not
        // come up: turning it on leads, and the first remedy follows.
        assert_eq!(remedies(ErrorKind::Other, true), [TurnOn, TryAgain]);
        assert_eq!(remedies(ErrorKind::Other, false), [TryAgain, OpenSettings]);
    }

    #[test]
    fn key_problems_lead_to_the_settings() {
        for kind in [ErrorKind::MissingKey, ErrorKind::InvalidKey] {
            assert_eq!(
                help(kind, "anthropic", "Anthropic").remedies[0],
                Remedy::OpenSettings
            );
        }
    }

    #[test]
    fn local_servers_are_asked_to_be_started() {
        let help = help(ErrorKind::Network, "ollama", "Ollama");
        assert!(help.advice.contains("running on this computer"));
        let help = super::help(ErrorKind::Network, "openai", "OpenAI");
        assert!(help.advice.contains("internet connection"));
    }

    #[test]
    fn busy_and_missing_models_point_at_the_model_button() {
        let help = help(ErrorKind::Overloaded, "anthropic", "Anthropic");
        assert_eq!(help.title, "Anthropic is busy right now");
        assert!(help.advice.contains("not a problem with your file"));
        assert!(help.remedies.contains(&Remedy::ChooseModel));
        let help = super::help(ErrorKind::ModelUnavailable, "codex", "Codex");
        assert!(
            help.advice.contains("model button under the box"),
            "{}",
            help.advice
        );
        assert_eq!(help.remedies[0], Remedy::ChooseModel);
        assert_eq!(remedy_label(Remedy::ChooseModel), "Choose another model");
        assert_eq!(remedy_label(Remedy::Reconnect), "Reconnect");
    }

    #[test]
    fn the_main_words_are_plain() {
        // Words that stay in the settings and under Details.
        let kinds = [
            ErrorKind::NotInstalled,
            ErrorKind::NotSignedIn,
            ErrorKind::MissingKey,
            ErrorKind::InvalidKey,
            ErrorKind::RateLimited,
            ErrorKind::Overloaded,
            ErrorKind::ModelUnavailable,
            ErrorKind::InvalidRequest,
            ErrorKind::Network,
            ErrorKind::Protocol,
            ErrorKind::Other,
        ];
        for kind in kinds {
            let help = help(kind, "claude-code", "Claude Code");
            let text = format!("{} {}", help.title, help.advice).to_lowercase();
            for word in ["provider", "endpoint", "token", "mcp"] {
                assert!(!text.contains(word), "{kind:?}: {text}");
            }
        }
    }

    #[test]
    fn every_kind_offers_a_way_forward() {
        let kinds = [
            ErrorKind::NotInstalled,
            ErrorKind::NotSignedIn,
            ErrorKind::MissingKey,
            ErrorKind::InvalidKey,
            ErrorKind::RateLimited,
            ErrorKind::Overloaded,
            ErrorKind::ModelUnavailable,
            ErrorKind::InvalidRequest,
            ErrorKind::Network,
            ErrorKind::Protocol,
            ErrorKind::Other,
        ];
        for kind in kinds {
            let help = help(kind, "custom", "Custom");
            assert!(!help.title.is_empty() && !help.advice.is_empty());
            assert!(!help.remedies.is_empty(), "{kind:?}");
        }
    }
}
