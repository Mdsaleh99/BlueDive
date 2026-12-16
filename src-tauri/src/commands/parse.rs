//! Parser for the one-line-per-command text form (see the parent module for the grammar).
//!
//! The parser is deliberately strict and never panics: any input it does not understand
//! becomes a [`ParseError`]. Callers turn errors into a visible `say` line instead of
//! silently dropping the command.

use super::{
    Button, Command, Direction, MAX_CHORD_KEYS, MAX_SCROLL_AMOUNT, MAX_TEXT_LEN, MAX_WAIT_MS, Point,
};

/// Why a line could not be turned into a [`Command`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("empty line")]
    Empty,
    #[error("unknown command `{0}`")]
    UnknownVerb(String),
    #[error("wrong number of arguments for `{0}`")]
    WrongArgumentCount(&'static str),
    #[error("`{0}` is not a valid whole number")]
    BadNumber(String),
    #[error("coordinates must be between 0 and 999")]
    OutOfRange,
    #[error("`{0}` is not a direction (use up, down, left or right)")]
    BadDirection(String),
    #[error("expected text in double quotes")]
    ExpectedQuotedText,
    #[error("unknown escape sequence in quoted text")]
    BadEscape,
    #[error("a double quote inside text must be written as \\\"")]
    UnescapedQuote,
    #[error("value is larger than the allowed maximum")]
    TooLarge,
    #[error("invalid key name `{0}`")]
    BadKey(String),
}

/// Parses one command line.
pub fn parse_line(line: &str) -> Result<Command, ParseError> {
    let line = line.trim();
    if line.is_empty() {
        return Err(ParseError::Empty);
    }
    let (verb, rest) = match line.split_once(char::is_whitespace) {
        Some((verb, rest)) => (verb, rest.trim()),
        None => (line, ""),
    };

    match verb {
        "click" => parse_click(rest, "click", Button::Left, 1),
        "double_click" => parse_click(rest, "double_click", Button::Left, 2),
        "triple_click" => parse_click(rest, "triple_click", Button::Left, 3),
        "right_click" => parse_click(rest, "right_click", Button::Right, 1),
        "middle_click" => parse_click(rest, "middle_click", Button::Middle, 1),
        "type" => Ok(Command::Type {
            text: unquote(rest)?,
        }),
        "say" => Ok(Command::Say {
            text: unquote(rest)?,
        }),
        "done" => Ok(Command::Done {
            summary: unquote(rest)?,
        }),
        "press" => parse_press(rest),
        "drag" => parse_drag(rest),
        "scroll" => parse_scroll(rest),
        "wait" => parse_wait(rest),
        other => Err(ParseError::UnknownVerb(other.to_string())),
    }
}

fn parse_click(
    rest: &str,
    name: &'static str,
    button: Button,
    count: u8,
) -> Result<Command, ParseError> {
    let [x, y] = numbers::<2>(rest, name)?;
    Ok(Command::Click {
        at: point(x, y)?,
        button,
        count,
    })
}

fn parse_drag(rest: &str) -> Result<Command, ParseError> {
    let [x1, y1, x2, y2] = numbers::<4>(rest, "drag")?;
    Ok(Command::Drag {
        from: point(x1, y1)?,
        to: point(x2, y2)?,
    })
}

fn parse_wait(rest: &str) -> Result<Command, ParseError> {
    let [ms] = numbers::<1>(rest, "wait")?;
    if ms > MAX_WAIT_MS {
        return Err(ParseError::TooLarge);
    }
    Ok(Command::Wait { ms })
}

fn parse_scroll(rest: &str) -> Result<Command, ParseError> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let [x, y, direction, amount] = tokens[..] else {
        return Err(ParseError::WrongArgumentCount("scroll"));
    };
    let direction = match direction {
        "up" => Direction::Up,
        "down" => Direction::Down,
        "left" => Direction::Left,
        "right" => Direction::Right,
        other => return Err(ParseError::BadDirection(other.to_string())),
    };
    let amount = number(amount)?;
    if amount > MAX_SCROLL_AMOUNT {
        return Err(ParseError::TooLarge);
    }
    Ok(Command::Scroll {
        at: point(number(x)?, number(y)?)?,
        direction,
        amount,
    })
}

fn parse_press(rest: &str) -> Result<Command, ParseError> {
    let keys: Vec<String> = rest.split('+').map(|k| k.trim().to_lowercase()).collect();
    if keys.len() > MAX_CHORD_KEYS {
        return Err(ParseError::TooLarge);
    }
    for key in &keys {
        let valid = !key.is_empty()
            && key.len() <= 16
            && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return Err(ParseError::BadKey(key.clone()));
        }
    }
    Ok(Command::Press { keys })
}

/// Parses exactly `N` whitespace-separated unsigned numbers.
fn numbers<const N: usize>(rest: &str, name: &'static str) -> Result<[u32; N], ParseError> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.len() != N {
        return Err(ParseError::WrongArgumentCount(name));
    }
    let mut out = [0u32; N];
    for (slot, token) in out.iter_mut().zip(tokens) {
        *slot = number(token)?;
    }
    Ok(out)
}

fn number(token: &str) -> Result<u32, ParseError> {
    token
        .parse::<u32>()
        .map_err(|_| ParseError::BadNumber(token.to_string()))
}

fn point(x: u32, y: u32) -> Result<Point, ParseError> {
    let x = u16::try_from(x).map_err(|_| ParseError::OutOfRange)?;
    let y = u16::try_from(y).map_err(|_| ParseError::OutOfRange)?;
    Point::new(x, y).ok_or(ParseError::OutOfRange)
}

/// Reads `"text"` with `\\`, `\"`, `\n`, `\r` and `\t` escapes.
fn unquote(text: &str) -> Result<String, ParseError> {
    let inner = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .ok_or(ParseError::ExpectedQuotedText)?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                _ => return Err(ParseError::BadEscape),
            },
            '"' => return Err(ParseError::UnescapedQuote),
            other => out.push(other),
        }
    }
    if out.len() > MAX_TEXT_LEN {
        return Err(ParseError::TooLarge);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn p(x: u16, y: u16) -> Point {
        Point::new(x, y).unwrap()
    }

    #[test]
    fn parses_click() {
        assert_eq!(
            parse_line("click 500 300").unwrap(),
            Command::Click {
                at: p(500, 300),
                button: Button::Left,
                count: 1
            }
        );
    }

    #[test]
    fn parses_double_and_right_click() {
        assert!(matches!(
            parse_line("double_click 1 2").unwrap(),
            Command::Click {
                count: 2,
                button: Button::Left,
                ..
            }
        ));
        assert!(matches!(
            parse_line("right_click 1 2").unwrap(),
            Command::Click {
                button: Button::Right,
                ..
            }
        ));
    }

    #[test]
    fn rejects_point_over_999() {
        assert_eq!(parse_line("click 1000 5"), Err(ParseError::OutOfRange));
        assert_eq!(parse_line("click 70000 5"), Err(ParseError::OutOfRange));
    }

    #[test]
    fn rejects_negative_and_non_numbers() {
        assert!(matches!(
            parse_line("click -1 5"),
            Err(ParseError::BadNumber(_))
        ));
        assert!(matches!(
            parse_line("click a b"),
            Err(ParseError::BadNumber(_))
        ));
    }

    #[test]
    fn type_text_keeps_quotes_unicode_and_newlines() {
        let cmd = parse_line(r#"type "say \"héllo\" 🌍\nbye""#).unwrap();
        assert_eq!(
            cmd,
            Command::Type {
                text: "say \"héllo\" 🌍\nbye".into()
            }
        );
    }

    #[test]
    fn rejects_unquoted_or_badly_escaped_text() {
        assert_eq!(
            parse_line("type hello"),
            Err(ParseError::ExpectedQuotedText)
        );
        assert_eq!(parse_line(r#"type "a"b""#), Err(ParseError::UnescapedQuote));
        assert_eq!(parse_line(r#"type "a\q""#), Err(ParseError::BadEscape));
        assert_eq!(parse_line(r#"type "abc\""#), Err(ParseError::BadEscape));
    }

    #[test]
    fn parses_press_chord_in_lowercase() {
        assert_eq!(
            parse_line("press Ctrl+S").unwrap(),
            Command::Press {
                keys: vec!["ctrl".into(), "s".into()]
            }
        );
        assert!(matches!(
            parse_line("press ctrl++"),
            Err(ParseError::BadKey(_))
        ));
    }

    #[test]
    fn parses_scroll_drag_wait_done() {
        assert!(matches!(
            parse_line("scroll 500 500 down 300").unwrap(),
            Command::Scroll {
                direction: Direction::Down,
                amount: 300,
                ..
            }
        ));
        assert!(matches!(
            parse_line("drag 1 2 3 4").unwrap(),
            Command::Drag { .. }
        ));
        assert_eq!(parse_line("wait 250").unwrap(), Command::Wait { ms: 250 });
        assert_eq!(
            parse_line(r#"done "all set""#).unwrap(),
            Command::Done {
                summary: "all set".into()
            }
        );
    }

    #[test]
    fn enforces_size_limits() {
        assert_eq!(parse_line("wait 10001"), Err(ParseError::TooLarge));
        assert_eq!(parse_line("scroll 1 1 up 10001"), Err(ParseError::TooLarge));
        let long = format!("type \"{}\"", "a".repeat(MAX_TEXT_LEN + 1));
        assert_eq!(parse_line(&long), Err(ParseError::TooLarge));
    }

    #[test]
    fn unknown_verb_and_empty_are_errors_not_panics() {
        assert_eq!(parse_line("   "), Err(ParseError::Empty));
        assert!(matches!(
            parse_line("explode 1 2"),
            Err(ParseError::UnknownVerb(_))
        ));
        assert_eq!(
            parse_line("click 1"),
            Err(ParseError::WrongArgumentCount("click"))
        );
    }

    proptest! {
        /// The parser must return a value for every possible input, never panic.
        #[test]
        fn parse_never_panics(line in ".*") {
            let _ = parse_line(&line);
        }

        /// Printing a `type` command and parsing it back gives the same command.
        #[test]
        fn type_text_roundtrips(text in "[a-zA-Z0-9 \"\\\\\n\t\u{e9}\u{1f30d}]{0,80}") {
            let cmd = Command::Type { text };
            prop_assert_eq!(parse_line(&cmd.to_string()).unwrap(), cmd);
        }

        /// Every valid click prints and parses back to itself.
        #[test]
        fn click_roundtrips(x in 0u16..=999, y in 0u16..=999) {
            let cmd = Command::Click { at: Point::new(x, y).unwrap(), button: Button::Left, count: 1 };
            prop_assert_eq!(parse_line(&cmd.to_string()).unwrap(), cmd);
        }
    }
}
