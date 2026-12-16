//! Key names (as written in `press ctrl+s`) to Windows virtual-key codes.

use crate::commands::canonical_key;

/// Looks up a lowercase key name. Returns `None` for names we do not support.
pub fn vk_code(name: &str) -> Option<u16> {
    // Accept any spelling a model might use (`Control`, `super_l`, `Return`, ...).
    let canonical = canonical_key(name)?;
    let name = canonical.as_str();
    // Single letters and digits: the virtual-key code equals the uppercase ASCII code.
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_lowercase() {
            return Some(u16::from(c.to_ascii_uppercase() as u8));
        }
        if c.is_ascii_digit() {
            return Some(u16::from(c as u8));
        }
    }
    // Function keys: f1 = 0x70 ... f24 = 0x87.
    if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
        && (1..=24).contains(&number)
    {
        return Some(0x6F + number);
    }
    Some(match name {
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" | "return" => 0x0D,
        "shift" => 0x10,
        "ctrl" | "control" => 0x11,
        "alt" => 0x12,
        "esc" | "escape" => 0x1B,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2D,
        "delete" | "del" => 0x2E,
        "win" | "meta" | "super" => 0x5B,
        _ => return None,
    })
}

/// True for keys that Windows expects to be flagged "extended" (navigation cluster, arrows,
/// Insert/Delete, right-hand variants), so they are not confused with the numeric keypad.
pub fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_digits_use_ascii_codes() {
        assert_eq!(vk_code("a"), Some(0x41));
        assert_eq!(vk_code("z"), Some(0x5A));
        assert_eq!(vk_code("0"), Some(0x30));
    }

    #[test]
    fn named_and_function_keys() {
        assert_eq!(vk_code("ctrl"), Some(0x11));
        assert_eq!(vk_code("enter"), Some(0x0D));
        assert_eq!(vk_code("f1"), Some(0x70));
        assert_eq!(vk_code("f12"), Some(0x7B));
        assert_eq!(vk_code("f25"), None);
    }

    #[test]
    fn model_spellings_resolve_to_the_same_keys() {
        assert_eq!(vk_code("super_l"), Some(0x5B));
        assert_eq!(vk_code("Control"), Some(0x11));
        assert_eq!(vk_code("Return"), Some(0x0D));
    }

    #[test]
    fn unknown_names_are_none() {
        assert_eq!(vk_code("hyperspace"), None);
        assert_eq!(vk_code(""), None);
    }

    #[test]
    fn arrows_and_delete_are_extended() {
        assert!(is_extended(0x25));
        assert!(is_extended(0x2E));
        assert!(!is_extended(0x41));
    }
}
