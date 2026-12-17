//! Quick actions: goals simple enough to finish without asking the model.
//!
//! "Open Notepad" needs no screenshot and no planning: BlueDive can ask Windows to start it
//! directly, which takes a fraction of a second instead of the 15-20 seconds of a model run.
//!
//! [`route`] only matches goals that are *entirely* a request to open one known program.
//! Anything longer ("open Notepad and type hello") goes to the model, so a quick action never
//! quietly drops part of what the user asked for.

mod apps;
pub mod launcher;
mod shortcuts;

pub use apps::KnownApp;
pub use launcher::{AppLauncher, WindowsLauncher};
pub use shortcuts::{ForegroundKind, shortcut_for};

/// What a quick goal asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    /// Open a program that ships with Windows.
    OpenApp(KnownApp),
}

/// Words that may start a polite request and carry no meaning.
const POLITE_PREFIXES: [&str; 6] = [
    "please ",
    "can you ",
    "could you ",
    "would you ",
    "will you ",
    "hey ",
];
/// Verbs that mean "start this program".
const OPEN_VERBS: [&str; 4] = ["open", "launch", "start", "run"];
/// Filler words that may follow the program name.
const SUFFIXES: [&str; 5] = [" app", " application", " program", " for me", " please"];
/// Filler words that may sit between the verb and the program name.
const ARTICLES: [&str; 3] = ["the ", "up ", "a "];

/// True if `goal` can be finished without the planning model: opening a known program, or one
/// shortcut key. The window in front is not known here, so a browser is assumed; this is an
/// estimate for the speed log, not a promise.
pub fn can_finish_without_model(goal: &str) -> bool {
    route(goal).is_some() || shortcut_for(goal, ForegroundKind::Browser).is_some()
}

/// Decides whether `goal` is a quick action.
pub fn route(goal: &str) -> Option<QuickAction> {
    let mut text = goal.trim().to_lowercase();
    text.truncate(text.trim_end_matches(['.', '!', '?', ' ']).len());

    // Strip polite openers repeatedly ("hey, please ..." is rare, but "please" twice is not).
    while let Some(rest) = POLITE_PREFIXES
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
    {
        text = rest.trim_start().to_string();
    }

    let rest = OPEN_VERBS
        .iter()
        .find_map(|verb| text.strip_prefix(verb)?.strip_prefix(' '))?;
    let mut name = rest.trim();
    while let Some(next) = ARTICLES
        .iter()
        .find_map(|article| name.strip_prefix(article))
    {
        name = next.trim_start();
    }
    while let Some(next) = SUFFIXES.iter().find_map(|suffix| name.strip_suffix(suffix)) {
        name = next.trim_end();
    }
    KnownApp::from_name(name).map(QuickAction::OpenApp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(goal: &str) -> Option<KnownApp> {
        route(goal).map(|QuickAction::OpenApp(app)| app)
    }

    #[test]
    fn plain_open_requests_are_quick() {
        assert_eq!(app("open notepad"), Some(KnownApp::Notepad));
        assert_eq!(app("Launch Calculator"), Some(KnownApp::Calculator));
        assert_eq!(app("start paint."), Some(KnownApp::Paint));
    }

    #[test]
    fn polite_and_wordy_requests_are_quick() {
        assert_eq!(app("Please open the notepad app"), Some(KnownApp::Notepad));
        assert_eq!(
            app("could you open up file explorer for me?"),
            Some(KnownApp::FileExplorer)
        );
    }

    #[test]
    fn longer_goals_go_to_the_model() {
        assert_eq!(app("open notepad and type hello"), None);
        assert_eq!(app("open notepad, then save it"), None);
    }

    #[test]
    fn the_speed_log_knows_which_goals_skip_the_model() {
        assert!(can_finish_without_model("open notepad"));
        assert!(can_finish_without_model("scroll down"));
        assert!(!can_finish_without_model("write a poem"));
    }

    #[test]
    fn unknown_programs_and_other_goals_go_to_the_model() {
        assert_eq!(app("open photoshop"), None);
        assert_eq!(app("write a poem"), None);
        assert_eq!(app("notepad"), None);
        assert_eq!(app("open"), None);
        assert_eq!(app(""), None);
    }
}
