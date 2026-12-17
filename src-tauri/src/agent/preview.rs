//! A way to show the user what BlueDive is about to do, before and while it does it.
//!
//! The agent reports every action here at the same moment it decides to simulate or perform it,
//! from the same [`Command`]. A preview can therefore never disagree with what really happens:
//! there is no second description of the action to keep in step.

use crate::commands::{Button, Command, Direction};
use crate::geometry::ScreenMetrics;
use crate::safety::Mode;
use serde::Serialize;

/// The longest piece of typed text a label shows. A secret that slipped past the safety gate is
/// then never displayed in full, and a long paragraph does not cover the screen.
const MAX_TYPED_TEXT_IN_LABEL: usize = 40;

/// A position in pixels, counted from the top-left corner of the captured monitor, which is also
/// where the companion window starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelPoint {
    pub x: i32,
    pub y: i32,
}

/// What kind of action this is, so the companion can draw the right thing (a ripple for clicks,
/// no cursor movement for key presses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewKind {
    Click,
    DoubleClick,
    RightClick,
    Type,
    Press,
    Scroll,
    Drag,
    Say,
    OpenApp,
}

/// How an action is worded: as something that would happen, something to do, or something
/// happening now. The same label ("Click") reads differently in each, so the user can tell a
/// preview from an instruction from the real thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewFraming {
    /// Nothing will be touched: "Would click".
    WouldDo,
    /// The user is asked to do it: "Click here".
    Instruction,
    /// BlueDive is doing it now: "Click".
    Doing,
}

impl PreviewFraming {
    /// The framing for a step shown in `mode` without being performed yet.
    pub fn shown_in(mode: Mode) -> Self {
        if mode == Mode::Guide {
            Self::Instruction
        } else {
            Self::WouldDo
        }
    }
}

/// One action, described for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewAction {
    pub kind: PreviewKind,
    /// Where the cursor should go. `None` for actions that have no place on screen.
    pub at: Option<PixelPoint>,
    /// A short phrase in plain words, such as "Click" or "Press ctrl+t". How it is worded for the
    /// user is carried by `framing`, so the wording can differ without changing the label.
    pub label: String,
    pub framing: PreviewFraming,
}

impl PreviewAction {
    /// Describes `command` as it would land on the monitor described by `metrics`. Returns
    /// `None` for commands that are not an action the user could watch (`Wait`, `Done`, `Ask`).
    pub fn from_command(
        command: &Command,
        metrics: &ScreenMetrics,
        framing: PreviewFraming,
    ) -> Option<Self> {
        let place = |point| {
            let (x, y) = metrics.to_pixels(point);
            Some(PixelPoint {
                x: x - metrics.origin_x,
                y: y - metrics.origin_y,
            })
        };
        let (kind, at, label) = match command {
            Command::Click { at, button, count } => {
                let (kind, label) = match (button, count) {
                    (Button::Right, _) => (PreviewKind::RightClick, "Right-click"),
                    (_, 2) => (PreviewKind::DoubleClick, "Double-click"),
                    (_, 3) => (PreviewKind::DoubleClick, "Triple-click"),
                    (Button::Middle, _) => (PreviewKind::Click, "Middle-click"),
                    _ => (PreviewKind::Click, "Click"),
                };
                (kind, place(*at), label.to_string())
            }
            Command::Type { text } => (
                PreviewKind::Type,
                None,
                format!("Type \"{}\"", shortened(text)),
            ),
            Command::Press { keys } => (
                PreviewKind::Press,
                None,
                format!("Press {}", keys.join("+")),
            ),
            Command::Scroll { at, direction, .. } => (
                PreviewKind::Scroll,
                place(*at),
                format!("Scroll {}", direction_word(*direction)),
            ),
            Command::Drag { from, .. } => (PreviewKind::Drag, place(*from), "Drag".to_string()),
            Command::Say { text } => (PreviewKind::Say, None, shortened(text)),
            Command::Wait { .. } | Command::Done { .. } | Command::Ask { .. } => return None,
        };
        Some(Self {
            kind,
            at,
            label,
            framing,
        })
    }

    /// Describes opening a program directly (a quick action).
    pub fn opening(program_name: &str, framing: PreviewFraming) -> Self {
        Self {
            kind: PreviewKind::OpenApp,
            at: None,
            label: format!("Open {program_name}"),
            framing,
        }
    }
}

fn direction_word(direction: Direction) -> &'static str {
    match direction {
        Direction::Up => "up",
        Direction::Down => "down",
        Direction::Left => "left",
        Direction::Right => "right",
    }
}

/// Cuts `text` to [`MAX_TYPED_TEXT_IN_LABEL`] characters, ending with an ellipsis if it was longer.
fn shortened(text: &str) -> String {
    if text.chars().count() <= MAX_TYPED_TEXT_IN_LABEL {
        return text.to_string();
    }
    let kept: String = text.chars().take(MAX_TYPED_TEXT_IN_LABEL).collect();
    format!("{kept}…")
}

/// Where previews go. The real one draws on screen; tests record them.
pub trait ActionPreview: Send + Sync {
    /// An action is about to be simulated or performed.
    fn show(&self, action: &PreviewAction);
    /// The run is over, however it ended: the preview should disappear.
    fn finish(&self);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Point;

    fn full_hd_screen() -> ScreenMetrics {
        ScreenMetrics {
            origin_x: 0,
            origin_y: 0,
            width: 1920,
            height: 1080,
        }
    }

    fn click_at(x: u16, y: u16) -> Command {
        Command::Click {
            at: Point::new(x, y).unwrap(),
            button: Button::Left,
            count: 1,
        }
    }

    #[test]
    fn a_click_command_becomes_a_preview_at_its_pixel() {
        let action = PreviewAction::from_command(
            &click_at(500, 500),
            &full_hd_screen(),
            PreviewFraming::WouldDo,
        )
        .unwrap();
        assert_eq!(action.kind, PreviewKind::Click);
        assert_eq!(action.at, Some(PixelPoint { x: 960, y: 540 }));
        assert_eq!(action.label, "Click");
        assert_eq!(action.framing, PreviewFraming::WouldDo);
    }

    #[test]
    fn a_grid_edge_click_stays_inside_the_screen() {
        let action = PreviewAction::from_command(
            &click_at(999, 999),
            &full_hd_screen(),
            PreviewFraming::Doing,
        )
        .unwrap();
        let at = action.at.unwrap();
        assert!(
            (0..1920).contains(&at.x) && (0..1080).contains(&at.y),
            "{at:?}"
        );
    }

    #[test]
    fn a_second_monitor_is_counted_from_its_own_corner() {
        let right_hand_monitor = ScreenMetrics {
            origin_x: 1920,
            ..full_hd_screen()
        };
        let action = PreviewAction::from_command(
            &click_at(0, 0),
            &right_hand_monitor,
            PreviewFraming::WouldDo,
        )
        .unwrap();
        assert_eq!(action.at, Some(PixelPoint { x: 0, y: 0 }));
    }

    #[test]
    fn typing_and_key_presses_have_labels_but_no_position() {
        let typed = PreviewAction::from_command(
            &Command::Type {
                text: "hello".into(),
            },
            &full_hd_screen(),
            PreviewFraming::WouldDo,
        )
        .unwrap();
        assert_eq!((typed.kind, typed.at), (PreviewKind::Type, None));
        assert_eq!(typed.label, "Type \"hello\"");

        let pressed = PreviewAction::from_command(
            &Command::Press {
                keys: vec!["ctrl".into(), "t".into()],
            },
            &full_hd_screen(),
            PreviewFraming::WouldDo,
        )
        .unwrap();
        assert_eq!((pressed.kind, pressed.at), (PreviewKind::Press, None));
        assert_eq!(pressed.label, "Press ctrl+t");
    }

    #[test]
    fn a_drag_previews_its_start_point() {
        let drag = Command::Drag {
            from: Point::new(100, 100).unwrap(),
            to: Point::new(900, 900).unwrap(),
        };
        let action =
            PreviewAction::from_command(&drag, &full_hd_screen(), PreviewFraming::WouldDo).unwrap();
        assert_eq!(action.kind, PreviewKind::Drag);
        assert_eq!(action.at, Some(PixelPoint { x: 192, y: 108 }));
    }

    #[test]
    fn the_label_never_contains_more_than_forty_characters_of_typed_text() {
        let long_text = "x".repeat(200);
        let action = PreviewAction::from_command(
            &Command::Type { text: long_text },
            &full_hd_screen(),
            PreviewFraming::WouldDo,
        )
        .unwrap();
        assert!(action.label.contains(&"x".repeat(40)));
        assert!(!action.label.contains(&"x".repeat(41)));
        assert!(action.label.contains('…'));
    }

    #[test]
    fn commands_that_are_not_actions_have_no_preview() {
        let screen = full_hd_screen();
        assert!(
            PreviewAction::from_command(
                &Command::Wait { ms: 10 },
                &screen,
                PreviewFraming::WouldDo
            )
            .is_none()
        );
        assert!(
            PreviewAction::from_command(
                &Command::Done {
                    summary: "x".into()
                },
                &screen,
                PreviewFraming::WouldDo
            )
            .is_none()
        );
        assert!(
            PreviewAction::from_command(
                &Command::Ask {
                    question: "x".into()
                },
                &screen,
                PreviewFraming::WouldDo
            )
            .is_none()
        );
    }

    #[test]
    fn click_kinds_are_told_apart() {
        let screen = full_hd_screen();
        let kind_of = |button, count| {
            PreviewAction::from_command(
                &Command::Click {
                    at: Point::new(1, 1).unwrap(),
                    button,
                    count,
                },
                &screen,
                PreviewFraming::WouldDo,
            )
            .unwrap()
            .kind
        };
        assert_eq!(kind_of(Button::Left, 1), PreviewKind::Click);
        assert_eq!(kind_of(Button::Left, 2), PreviewKind::DoubleClick);
        assert_eq!(kind_of(Button::Right, 1), PreviewKind::RightClick);
    }
}

#[cfg(test)]
mod framing_tests {
    use super::*;

    #[test]
    fn only_show_me_how_words_a_step_as_an_instruction() {
        assert_eq!(
            PreviewFraming::shown_in(Mode::Guide),
            PreviewFraming::Instruction
        );
        for mode in [Mode::DryRun, Mode::Step, Mode::Drive] {
            assert_eq!(PreviewFraming::shown_in(mode), PreviewFraming::WouldDo);
        }
    }
}
