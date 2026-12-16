//! The raw rule lists behind the safety gate, kept as plain data so they are easy to read,
//! review and extend by anyone. The decision order lives in the parent module.

/// Text that is never typed, anywhere. Matched case-insensitively as a substring.
const DANGEROUS_TEXT: &[&str] = &[
    "rm -rf",
    "format c:",
    "del /s",
    "rd /s",
    "rmdir /s",
    "shutdown ",
    "reg delete",
    "diskpart",
    "mkfs",
    ":(){",
    "invoke-expression",
    "powershell -enc",
    "| sh",
    "| bash",
    // Download-and-run, encoded or policy-bypassing PowerShell, and account or task tampering.
    "iex ",
    "-encodedcommand",
    "set-executionpolicy",
    "executionpolicy bypass",
    "net user ",
    "net localgroup",
    "schtasks /create",
    "bcdedit",
    "vssadmin delete",
    "cipher /w",
    "takeown ",
    "icacls ",
];

/// Window titles of terminals. Typing into them is refused: a typed line plus Enter would run
/// as a command, and on-screen text must never be able to trick the agent into that.
const TERMINAL_WINDOWS: &[&str] = &[
    "powershell",
    "command prompt",
    "cmd.exe",
    "windows terminal",
    "bash",
    "wsl",
];

/// Windows where the user handles secrets or grants power to programs. BlueDive never types
/// into them and asks before any other action, because the person must be the one to decide.
const SENSITIVE_WINDOWS: &[&str] = &[
    "user account control",
    "windows security",
    "credential",
    "password",
    "passkey",
    "sign in to",
    "bitlocker",
    "security alert",
];

/// Start of well-known secret formats. Typing a string that begins like one is refused: it is
/// almost certainly an API key or token copied from the screen, not the user's goal.
const SECRET_PREFIXES: &[&str] = &[
    "aiza",
    "sk-",
    "ghp_",
    "gho_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "akia",
    "-----begin",
];

/// A card number has between 13 and 19 digits.
const CARD_NUMBER_DIGITS: std::ops::RangeInclusive<usize> = 13..=19;

/// Key chords that always need confirmation. A pressed combination asks if it *contains* every
/// key of any chord here, so `ctrl+shift+delete` is covered by `delete` and `ctrl+alt+w` by
/// `ctrl+w`. Chords are sets of lowercase key names; order does not matter.
const CONFIRM_CHORDS: &[&[&str]] = &[
    // Close or quit: unsaved work the model cannot see may be lost.
    &["ctrl", "w"],
    &["ctrl", "q"],
    &["ctrl", "f4"],
    &["alt", "f4"],
    // Delete files or text (Shift+Delete skips the Recycle Bin).
    &["delete"],
    // Send: Outlook, Gmail, Slack and many forms send on these.
    &["ctrl", "enter"],
    &["alt", "s"],
    // Win+R starts anything typed into it; Win+L locks the PC and ends the run.
    &["win", "r"],
    &["win", "l"],
    // Task Manager can end any program; the secure attention screen can sign out or shut down.
    &["ctrl", "shift", "esc"],
    &["ctrl", "alt", "delete"],
];

/// If a control's accessible name contains one of these words, clicking it needs confirmation
/// even when the model sounds sure ("name floor").
const RISKY_CONTROL_WORDS: &[&str] = &[
    "delete",
    "remove",
    "send",
    "submit",
    "pay",
    "purchase",
    "buy",
    "transfer",
    "confirm order",
    "uninstall",
    "install",
    "allow",
    "grant",
    "authorize",
    "run as administrator",
    "empty recycle bin",
    "reset",
    "sign out",
];

/// True if `text` contains any known destructive shell snippet.
pub fn is_dangerous_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    DANGEROUS_TEXT.iter().any(|bad| lower.contains(bad))
}

/// True if a window title looks like a place where secrets or permissions are handled.
pub fn is_sensitive_window(title: &str) -> bool {
    let lower = title.to_lowercase();
    SENSITIVE_WINDOWS.iter().any(|name| lower.contains(name))
}

/// True if `text` looks like a secret: an API key or token prefix, or a card number.
pub fn looks_like_secret(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    SECRET_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || is_card_number(&lower)
}

/// True if `text` is made only of digits, spaces and dashes, holds a plausible number of digits
/// and passes the Luhn check that every real card number satisfies.
fn is_card_number(text: &str) -> bool {
    if !text
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return false;
    }
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if !CARD_NUMBER_DIGITS.contains(&digits.len()) {
        return false;
    }
    // Luhn: from the right, double every second digit and subtract 9 when that exceeds 9.
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(position, &digit)| {
            if position % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// True if a window title looks like a terminal.
pub fn is_terminal_window(title: &str) -> bool {
    let lower = title.to_lowercase();
    TERMINAL_WINDOWS.iter().any(|name| lower.contains(name))
}

/// True if this key chord contains every key of a chord on the always-confirm list.
pub fn is_confirm_chord(keys: &[String]) -> bool {
    CONFIRM_CHORDS.iter().any(|chord| {
        chord
            .iter()
            .all(|k| keys.iter().any(|pressed| pressed == k))
    })
}

/// True if a control's name suggests an irreversible action.
pub fn is_risky_control_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    RISKY_CONTROL_WORDS.iter().any(|word| lower.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| (*k).to_string()).collect()
    }

    #[test]
    fn detects_dangerous_text_case_insensitively() {
        assert!(is_dangerous_text("sudo RM -RF /"));
        assert!(!is_dangerous_text("hello world"));
    }

    #[test]
    fn detects_terminal_windows() {
        assert!(is_terminal_window("Windows PowerShell"));
        assert!(!is_terminal_window("Untitled - Notepad"));
    }

    #[test]
    fn chord_order_does_not_matter() {
        assert!(is_confirm_chord(&keys(&["w", "ctrl"])));
        assert!(is_confirm_chord(&keys(&["delete"])));
        assert!(!is_confirm_chord(&keys(&["ctrl", "c"])));
    }

    #[test]
    fn a_chord_that_contains_a_listed_chord_also_asks() {
        assert!(is_confirm_chord(&keys(&["ctrl", "shift", "delete"])));
        assert!(is_confirm_chord(&keys(&["shift", "delete"])));
        assert!(is_confirm_chord(&keys(&["ctrl", "shift", "w"])));
        assert!(is_confirm_chord(&keys(&["ctrl", "shift", "enter"])));
    }

    #[test]
    fn run_box_lock_and_task_manager_ask() {
        assert!(is_confirm_chord(&keys(&["win", "r"])));
        assert!(is_confirm_chord(&keys(&["win", "l"])));
        assert!(is_confirm_chord(&keys(&["ctrl", "shift", "esc"])));
        assert!(is_confirm_chord(&keys(&["ctrl", "alt", "delete"])));
    }

    #[test]
    fn everyday_shortcuts_do_not_ask() {
        for chord in [
            &["win"][..],
            &["win", "d"],
            &["ctrl", "s"],
            &["alt", "tab"],
            &["enter"],
            &["ctrl", "shift", "t"],
        ] {
            assert!(!is_confirm_chord(&keys(chord)), "{chord:?} should not ask");
        }
    }

    #[test]
    fn credential_and_permission_windows_are_sensitive() {
        assert!(is_sensitive_window("User Account Control"));
        assert!(is_sensitive_window("Windows Security"));
        assert!(is_sensitive_window("Enter your password - Chrome"));
        assert!(!is_sensitive_window("Untitled - Notepad"));
    }

    #[test]
    fn api_key_prefixes_look_like_secrets() {
        assert!(looks_like_secret("AIzaSyExampleExampleExample"));
        assert!(looks_like_secret("  sk-proj-abc123"));
        assert!(looks_like_secret("ghp_exampleexampleexample"));
        assert!(looks_like_secret("-----BEGIN PRIVATE KEY-----"));
    }

    #[test]
    fn a_valid_card_number_looks_like_a_secret() {
        // 4111 1111 1111 1111 is the well-known test number and passes the Luhn check.
        assert!(looks_like_secret("4111 1111 1111 1111"));
        assert!(looks_like_secret("4111-1111-1111-1111"));
    }

    #[test]
    fn ordinary_numbers_and_sentences_are_not_secrets() {
        assert!(!looks_like_secret("hello world"));
        assert!(
            !looks_like_secret("4111 1111 1111 1112"),
            "fails the Luhn check"
        );
        assert!(!looks_like_secret("2026"), "too few digits");
        assert!(
            !looks_like_secret("call me on 555 0100"),
            "contains letters"
        );
        assert!(
            !looks_like_secret("skills for work"),
            "only 'sk-' is a prefix"
        );
    }

    #[test]
    fn risky_names_are_found() {
        assert!(is_risky_control_name("Delete account"));
        assert!(is_risky_control_name("Uninstall"));
        assert!(!is_risky_control_name("Next"));
    }
}
