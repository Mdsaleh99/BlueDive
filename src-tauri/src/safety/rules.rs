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

/// Key chords that close, quit or delete things, or send something. Always need confirmation.
/// Each chord is a set of lowercase key names; order does not matter.
const CONFIRM_CHORDS: &[&[&str]] = &[
    &["ctrl", "w"],
    &["ctrl", "q"],
    &["alt", "f4"],
    &["delete"],
    &["ctrl", "shift", "delete"],
    &["ctrl", "enter"],
    &["ctrl", "shift", "enter"],
    // Task Manager can end any program, and the secure attention screen can sign out or shut down.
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
];

/// True if `text` contains any known destructive shell snippet.
pub fn is_dangerous_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    DANGEROUS_TEXT.iter().any(|bad| lower.contains(bad))
}

/// True if a window title looks like a terminal.
pub fn is_terminal_window(title: &str) -> bool {
    let lower = title.to_lowercase();
    TERMINAL_WINDOWS.iter().any(|name| lower.contains(name))
}

/// True if this key chord is on the always-confirm list.
pub fn is_confirm_chord(keys: &[String]) -> bool {
    CONFIRM_CHORDS.iter().any(|chord| {
        chord.len() == keys.len()
            && chord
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
    fn risky_names_are_found() {
        assert!(is_risky_control_name("Delete account"));
        assert!(!is_risky_control_name("Next"));
    }
}
