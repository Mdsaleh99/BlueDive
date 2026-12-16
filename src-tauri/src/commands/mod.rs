//! The BlueDive command language.
//!
//! Every model adapter translates its own action format into these commands, so the rest of
//! the app (safety gate, input driver, UI) only ever deals with one small, well-defined type.
//!
//! The text form is one command per line, for example:
//!
//! ```text
//! click 500 300
//! type "hello world"
//! press ctrl+s
//! scroll 500 500 down 300
//! done "Saved the file"
//! ```
//!
//! Coordinates are on a 1000x1000 grid (`0..=999`), the same grid Gemini uses. They are
//! converted to real screen pixels by [`crate::geometry::ScreenMetrics`].
//!
//! The text parser ([`parse_line`]) is the shared contract for the instant-command router and
//! for planners that answer in plain text. It is fully tested but not used by the Gemini adapter
//! (which builds commands directly), so unused-code warnings are silenced for this module.
#![allow(dead_code, unused_imports)]

mod keys;
mod parse;

use std::fmt;

pub use keys::canonical_key;
pub use parse::{ParseError, parse_line};

/// Longest text a single `type`, `say`, `ask` or `done` command may carry (in bytes).
pub const MAX_TEXT_LEN: usize = 2_000;
/// Longest pause a single `wait` command may request.
pub const MAX_WAIT_MS: u32 = 10_000;
/// Largest scroll amount (in pixels) a single `scroll` command may request.
pub const MAX_SCROLL_AMOUNT: u32 = 10_000;
/// Most keys allowed in one `press` chord (for example `ctrl+shift+t` is 3).
pub const MAX_CHORD_KEYS: usize = 5;

/// A position on the 1000x1000 model grid. Construct it with [`Point::new`] so the range is
/// always valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

impl Point {
    /// Highest valid grid value on either axis.
    pub const GRID_MAX: u16 = 999;

    /// Returns `None` if either coordinate is outside `0..=999`.
    pub fn new(x: u16, y: u16) -> Option<Self> {
        (x <= Self::GRID_MAX && y <= Self::GRID_MAX).then_some(Self { x, y })
    }
}

/// Which mouse button a click uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// A scroll direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// One thing the agent can do. Parse a line with [`parse_line`]; print it back with `Display`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Click at a point. `count` is 1 (single), 2 (double) or 3 (triple).
    Click {
        at: Point,
        button: Button,
        count: u8,
    },
    /// Type text into whatever has keyboard focus.
    Type { text: String },
    /// Press a key or a chord, e.g. `["ctrl", "s"]`. Keys are lowercase names.
    Press { keys: Vec<String> },
    /// Press at `from`, move to `to`, release.
    Drag { from: Point, to: Point },
    /// Scroll at a point by `amount` pixels.
    Scroll {
        at: Point,
        direction: Direction,
        amount: u32,
    },
    /// Pause for `ms` milliseconds.
    Wait { ms: u32 },
    /// Show a message to the user. Never touches the computer.
    Say { text: String },
    /// The task is finished.
    Done { summary: String },
    /// Stop and ask the user a question: the model is unsure, blocked, or about to do something
    /// that needs the user's decision. Never touches the computer.
    Ask { question: String },
}

impl Command {
    /// True for commands that act on the computer (mouse or keyboard). `Say`, `Wait` and
    /// `Done` are not actions, so they never need the safety gate's approval.
    pub fn is_action(&self) -> bool {
        matches!(
            self,
            Command::Click { .. }
                | Command::Type { .. }
                | Command::Press { .. }
                | Command::Drag { .. }
                | Command::Scroll { .. }
        )
    }
}

impl Command {
    /// True for commands whose effect depends on *where* on the screen they happen. If the
    /// screen has changed since the model chose the position, such a command may hit the wrong
    /// thing.
    pub fn targets_screen_position(&self) -> bool {
        matches!(
            self,
            Command::Click { .. } | Command::Drag { .. } | Command::Scroll { .. }
        )
    }
}

/// Wraps text in double quotes, escaping `\`, `"` and line breaks so it fits on one line.
fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Direction::Up => "up",
            Direction::Down => "down",
            Direction::Left => "left",
            Direction::Right => "right",
        })
    }
}

impl fmt::Display for Command {
    /// Formats the command in the same text form that [`parse_line`] accepts.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Command::Click { at, button, count } => {
                let verb = match (button, count) {
                    (Button::Left, 2) => "double_click",
                    (Button::Left, 3) => "triple_click",
                    (Button::Right, _) => "right_click",
                    (Button::Middle, _) => "middle_click",
                    _ => "click",
                };
                write!(f, "{verb} {} {}", at.x, at.y)
            }
            Command::Type { text } => write!(f, "type {}", quote(text)),
            Command::Press { keys } => write!(f, "press {}", keys.join("+")),
            Command::Drag { from, to } => {
                write!(f, "drag {} {} {} {}", from.x, from.y, to.x, to.y)
            }
            Command::Scroll {
                at,
                direction,
                amount,
            } => {
                write!(f, "scroll {} {} {direction} {amount}", at.x, at.y)
            }
            Command::Wait { ms } => write!(f, "wait {ms}"),
            Command::Say { text } => write!(f, "say {}", quote(text)),
            Command::Done { summary } => write!(f, "done {}", quote(summary)),
            Command::Ask { question } => write!(f, "ask {}", quote(question)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_rejects_values_above_999() {
        assert!(Point::new(999, 999).is_some());
        assert!(Point::new(1000, 0).is_none());
        assert!(Point::new(0, 1000).is_none());
    }

    #[test]
    fn only_mouse_and_keyboard_commands_are_actions() {
        assert!(Command::Type { text: "a".into() }.is_action());
        assert!(!Command::Say { text: "hi".into() }.is_action());
        assert!(!Command::Wait { ms: 5 }.is_action());
        assert!(
            !Command::Done {
                summary: String::new()
            }
            .is_action()
        );
    }

    #[test]
    fn only_pointer_commands_depend_on_screen_position() {
        let at = Point::new(1, 1).unwrap();
        assert!(
            Command::Click {
                at,
                button: Button::Left,
                count: 1
            }
            .targets_screen_position()
        );
        assert!(Command::Drag { from: at, to: at }.targets_screen_position());
        assert!(!Command::Type { text: "a".into() }.targets_screen_position());
        assert!(
            !Command::Press {
                keys: vec!["enter".into()]
            }
            .targets_screen_position()
        );
    }

    #[test]
    fn display_escapes_quotes_and_newlines() {
        let cmd = Command::Type {
            text: "a \"b\"\nc".into(),
        };
        assert_eq!(cmd.to_string(), r#"type "a \"b\"\nc""#);
    }
}
