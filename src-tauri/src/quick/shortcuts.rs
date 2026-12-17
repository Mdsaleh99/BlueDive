//! Keyboard shortcuts for goals that are just one key press.
//!
//! "Scroll down" or "go back" needs no screenshot and no planning: pressing the key is the whole
//! job. [`shortcut_for`] only matches goals that are *entirely* one of these phrases, like
//! [`super::route`] does for opening programs, so a shortcut never drops part of what was asked.
//! The press is a normal [`Command`]: it still goes through the safety gate, dry-run, Drive
//! consent and the event stream.

use crate::commands::Command;

/// Words that may start a polite request and carry no meaning.
const POLITE_PREFIXES: [&str; 6] = [
    "please ",
    "can you ",
    "could you ",
    "would you ",
    "will you ",
    "hey ",
];
/// Filler words that may end the request.
const POLITE_SUFFIXES: [&str; 2] = [" please", " for me"];

/// What has keyboard focus, as far as it matters for shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForegroundKind {
    /// A web browser, where tab and navigation keys mean something.
    Browser,
    /// Anything else, or nothing known.
    Other,
}

/// Names that appear in the title bar of the common browsers.
const BROWSER_TITLE_MARKERS: [&str; 7] = [
    "google chrome",
    "microsoft edge",
    "mozilla firefox",
    "brave",
    "opera",
    "vivaldi",
    "chromium",
];

impl ForegroundKind {
    /// Guesses from the title of the window that has focus. A browser's title ends with its name.
    pub fn from_title(title: Option<&str>) -> Self {
        let Some(title) = title else {
            return Self::Other;
        };
        let lowered = title.to_lowercase();
        if BROWSER_TITLE_MARKERS
            .iter()
            .any(|marker| lowered.contains(marker))
        {
            Self::Browser
        } else {
            Self::Other
        }
    }
}

/// One phrase, the keys it presses, and whether it only makes sense in a browser.
struct Shortcut {
    phrases: &'static [&'static str],
    keys: &'static [&'static str],
    needs_browser: bool,
}

const SHORTCUTS: [Shortcut; 8] = [
    Shortcut {
        phrases: &["scroll down", "page down"],
        keys: &["pagedown"],
        needs_browser: false,
    },
    Shortcut {
        phrases: &["scroll up", "page up"],
        keys: &["pageup"],
        needs_browser: false,
    },
    Shortcut {
        phrases: &["go back", "back"],
        keys: &["alt", "left"],
        needs_browser: true,
    },
    Shortcut {
        phrases: &["go forward", "forward"],
        keys: &["alt", "right"],
        needs_browser: true,
    },
    Shortcut {
        phrases: &["reload", "refresh", "reload the page", "refresh the page"],
        keys: &["f5"],
        needs_browser: true,
    },
    Shortcut {
        phrases: &["new tab", "open a new tab"],
        keys: &["ctrl", "t"],
        needs_browser: true,
    },
    Shortcut {
        phrases: &["find"],
        keys: &["ctrl", "f"],
        needs_browser: false,
    },
    Shortcut {
        phrases: &["undo"],
        keys: &["ctrl", "z"],
        needs_browser: false,
    },
];

/// The key press for `goal`, or `None` if the goal is anything more than one shortcut phrase.
pub fn shortcut_for(goal: &str, foreground: ForegroundKind) -> Option<Command> {
    let mut text = goal.trim().to_lowercase();
    text.truncate(text.trim_end_matches(['.', '!', '?', ' ']).len());
    while let Some(rest) = POLITE_PREFIXES
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
    {
        text = rest.trim_start().to_string();
    }
    while let Some(rest) = POLITE_SUFFIXES
        .iter()
        .find_map(|suffix| text.strip_suffix(suffix))
    {
        text = rest.trim_end().to_string();
    }

    let shortcut = SHORTCUTS
        .iter()
        .find(|shortcut| shortcut.phrases.contains(&text.as_str()))?;
    // Browser keys do nothing useful elsewhere (or worse), so the model gets to look at the screen.
    if shortcut.needs_browser && foreground != ForegroundKind::Browser {
        return None;
    }
    Some(Command::Press {
        keys: shortcut.keys.iter().map(|key| (*key).to_string()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(goal: &str, foreground: ForegroundKind) -> Option<Vec<String>> {
        shortcut_for(goal, foreground).map(|command| match command {
            Command::Press { keys } => keys,
            other => panic!("a shortcut must be a key press, got {other:?}"),
        })
    }

    fn pressed(keys: &[&str]) -> Option<Vec<String>> {
        Some(keys.iter().map(|key| (*key).to_string()).collect())
    }

    #[test]
    fn a_matching_goal_becomes_a_key_shortcut() {
        let browser = ForegroundKind::Browser;
        assert_eq!(keys("scroll down", browser), pressed(&["pagedown"]));
        assert_eq!(keys("Scroll up.", browser), pressed(&["pageup"]));
        assert_eq!(keys("go back", browser), pressed(&["alt", "left"]));
        assert_eq!(keys("go forward", browser), pressed(&["alt", "right"]));
        assert_eq!(keys("reload", browser), pressed(&["f5"]));
        assert_eq!(keys("new tab", browser), pressed(&["ctrl", "t"]));
        assert_eq!(keys("find", browser), pressed(&["ctrl", "f"]));
        assert_eq!(keys("undo", browser), pressed(&["ctrl", "z"]));
    }

    #[test]
    fn polite_wording_still_matches() {
        let other = ForegroundKind::Other;
        assert_eq!(keys("please scroll down", other), pressed(&["pagedown"]));
        assert_eq!(
            keys("Can you scroll down for me?", other),
            pressed(&["pagedown"])
        );
        assert_eq!(
            keys("could you undo please", other),
            pressed(&["ctrl", "z"])
        );
    }

    #[test]
    fn a_goal_with_extra_words_is_not_a_shortcut() {
        let browser = ForegroundKind::Browser;
        assert_eq!(keys("scroll down and click save", browser), None);
        assert_eq!(keys("scroll down a bit", browser), None);
        assert_eq!(keys("find the save button", browser), None);
        assert_eq!(keys("", browser), None);
    }

    #[test]
    fn browser_shortcuts_need_a_browser_in_front() {
        assert_eq!(keys("go back", ForegroundKind::Other), None);
        assert_eq!(keys("reload", ForegroundKind::Other), None);
        assert_eq!(keys("new tab", ForegroundKind::Other), None);
        // Scrolling, find and undo are useful in any program.
        assert_eq!(
            keys("scroll down", ForegroundKind::Other),
            pressed(&["pagedown"])
        );
    }

    #[test]
    fn a_browser_is_recognised_by_its_window_title() {
        assert_eq!(
            ForegroundKind::from_title(Some("Inbox - Google Chrome")),
            ForegroundKind::Browser
        );
        assert_eq!(
            ForegroundKind::from_title(Some("News — Mozilla Firefox")),
            ForegroundKind::Browser
        );
        assert_eq!(
            ForegroundKind::from_title(Some("Untitled - Notepad")),
            ForegroundKind::Other
        );
        assert_eq!(ForegroundKind::from_title(None), ForegroundKind::Other);
    }
}
