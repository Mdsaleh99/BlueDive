//! Canonical key names.
//!
//! Models spell keys many ways: Gemini says `super_l`, `Control`, `Return`, `ArrowLeft`;
//! Playwright says `Meta`; users say `ctrl`. Every planner passes names through
//! [`canonical_key`] so the rest of the app (the safety gate, the input driver) only ever sees
//! one spelling per key. This matters for safety: "Control+W" and "ctrl+w" must be recognised as
//! the same close-window chord.

/// Returns the canonical lowercase name for a key, or `None` if BlueDive does not support it.
///
/// Canonical names: `a`-`z`, `0`-`9`, `f1`-`f24`, `ctrl`, `shift`, `alt`, `win`, `enter`, `esc`,
/// `tab`, `space`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `left`,
/// `right`, `up`, `down`.
pub fn canonical_key(name: &str) -> Option<String> {
    let mut key = name.trim().to_lowercase();

    // X11-style side suffixes: `super_l`, `control_r`, ... Only modifiers have them.
    for suffix in ["_l", "_r"] {
        if let Some(base) = key.strip_suffix(suffix)
            && is_modifier_word(base)
        {
            key = base.to_string();
            break;
        }
    }

    let canonical = match key.as_str() {
        "control" | "ctrl" | "ctl" => "ctrl",
        "shift" => "shift",
        "alt" | "option" | "opt" => "alt",
        "super" | "meta" | "win" | "windows" | "cmd" | "command" => "win",
        "enter" | "return" | "kp_enter" => "enter",
        "escape" | "esc" => "esc",
        "backspace" | "bksp" => "backspace",
        "delete" | "del" => "delete",
        "tab" => "tab",
        "space" | "spacebar" => "space",
        "insert" | "ins" => "insert",
        "home" => "home",
        "end" => "end",
        "pageup" | "page_up" | "pgup" | "prior" => "pageup",
        "pagedown" | "page_down" | "pgdn" | "next" => "pagedown",
        "left" | "arrowleft" => "left",
        "right" | "arrowright" => "right",
        "up" | "arrowup" => "up",
        "down" | "arrowdown" => "down",
        other => return letter_digit_or_function_key(other),
    };
    Some(canonical.to_string())
}

fn is_modifier_word(word: &str) -> bool {
    matches!(
        word,
        "control" | "ctrl" | "shift" | "alt" | "super" | "meta" | "win" | "option"
    )
}

/// Accepts `a`-`z`, `0`-`9` and `f1`-`f24`.
fn letter_digit_or_function_key(key: &str) -> Option<String> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return (c.is_ascii_lowercase() || c.is_ascii_digit()).then(|| key.to_string());
    }
    let number = key.strip_prefix('f')?.parse::<u8>().ok()?;
    (1..=24).contains(&number).then(|| key.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canon(name: &str) -> Option<String> {
        canonical_key(name)
    }

    #[test]
    fn gemini_style_names_map_to_canonical_names() {
        assert_eq!(canon("super_l").as_deref(), Some("win"));
        assert_eq!(canon("Control_R").as_deref(), Some("ctrl"));
        assert_eq!(canon("Return").as_deref(), Some("enter"));
        assert_eq!(canon("ArrowLeft").as_deref(), Some("left"));
        assert_eq!(canon("Meta").as_deref(), Some("win"));
        assert_eq!(canon("Page_Down").as_deref(), Some("pagedown"));
    }

    #[test]
    fn different_spellings_of_the_same_key_agree() {
        for spelling in ["Control", "ctrl", "CTRL", "control_l", " Ctrl "] {
            assert_eq!(canon(spelling).as_deref(), Some("ctrl"), "{spelling}");
        }
    }

    #[test]
    fn letters_digits_and_function_keys_are_kept() {
        assert_eq!(canon("A").as_deref(), Some("a"));
        assert_eq!(canon("7").as_deref(), Some("7"));
        assert_eq!(canon("F12").as_deref(), Some("f12"));
    }

    #[test]
    fn unsupported_names_are_none() {
        for name in ["", "hyper", "f25", "f0", "ab", ";", "page_l"] {
            assert_eq!(canon(name), None, "{name}");
        }
    }
}
