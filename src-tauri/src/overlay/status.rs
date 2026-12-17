//! What the status overlay ("the Dock") shows, and how agent events become that.
//!
//! The interface log in the main window shows every technical detail. The Dock is the opposite:
//! one state, one short line of plain words. This module is the single place that decides which
//! agent event means which state, so the mapping is easy to read, review and test.

use crate::agent::limits::CONFIRM_TIMEOUT;
use crate::agent::{Event, StopReason};
use serde::Serialize;

/// The longest detail line the Dock shows, in characters. Longer text is cut with an ellipsis.
const MAX_DETAIL_CHARACTERS: usize = 40;
/// A problem is the one line the user must be able to read to fix something (for example "Windows
/// is blocking the microphone"), so it may be longer than an ordinary status.
const MAX_PROBLEM_CHARACTERS: usize = 120;

/// The state the Dock's logo and status pill are in.
///
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OverlayState {
    /// BlueDive is idle and waiting for the user to type a goal.
    Ready,
    /// The microphone is open and BlueDive is listening to the user.
    Listening,
    /// The model is working out the next step.
    Thinking,
    /// BlueDive is performing (or, in dry-run mode, pretending to perform) an action.
    Working,
    /// BlueDive is waiting for the user to answer a question or approve an action.
    NeedsYou,
    /// One step at a time: the step is shown, and BlueDive waits for the user to press Next.
    NeedsNext,
    /// The run is on hold or over because the user stopped it or took control.
    Paused,
    /// Something went wrong. The detail says what, in plain words.
    Error,
    /// The goal was reached.
    Done,
}

/// One update for the Dock: the state, a short line of plain words, and an optional countdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStatus {
    pub state: OverlayState,
    /// A short line for the pill, for example "Clicking" or "Stopped". May be empty.
    pub detail: String,
    /// Seconds the user has left to answer, when the state is [`OverlayState::NeedsYou`] or [`OverlayState::NeedsNext`] and the
    /// question times out. `None` means the question waits without a time limit.
    pub countdown_seconds: Option<u64>,
}

impl OverlayStatus {
    fn new(state: OverlayState, detail: impl Into<String>) -> Self {
        Self {
            state,
            detail: shorten(&detail.into()),
            countdown_seconds: None,
        }
    }

    /// The status shown while the Dock waits for a goal.
    pub fn ready() -> Self {
        Self::new(OverlayState::Ready, "")
    }

    /// The status shown while the microphone is open.
    pub fn listening() -> Self {
        Self::new(OverlayState::Listening, "Listening")
    }

    /// The status shown while the last spoken phrase is being turned into words.
    pub fn transcribing() -> Self {
        Self::new(OverlayState::Thinking, "Transcribing")
    }

    /// The status shown when the user spoke but nothing usable was heard.
    pub fn heard_nothing() -> Self {
        Self::new(OverlayState::Ready, "Didn't catch that")
    }

    /// The status shown when voice could not work. `message` is a full sentence that says what to
    /// do, so it is cut later than an ordinary status line.
    pub fn voice_problem(message: &str) -> Self {
        Self {
            state: OverlayState::Error,
            detail: shorten_to(message, MAX_PROBLEM_CHARACTERS),
            countdown_seconds: None,
        }
    }

    /// The status shown the moment a run starts, before the agent has said anything.
    pub fn starting() -> Self {
        Self::new(OverlayState::Thinking, "Starting")
    }

    /// Translates an agent event into a Dock update. Returns `None` for events that do not
    /// change what the Dock shows (timings, notes, refused actions), so it keeps its last state.
    pub fn from_event(event: &Event) -> Option<Self> {
        match event {
            Event::Step { .. } | Event::Planned { .. } => {
                Some(Self::new(OverlayState::Thinking, "Thinking"))
            }
            Event::Executed { command } => {
                Some(Self::new(OverlayState::Working, describe_command(command)))
            }
            Event::Simulated { command } => Some(Self::new(
                OverlayState::Working,
                format!("Preview: {}", describe_command(command)),
            )),
            Event::WouldAsk { .. } => Some(Self::new(
                OverlayState::Working,
                "Preview: would ask you first",
            )),
            Event::NeedsConfirm { reason, .. } => Some(Self {
                countdown_seconds: Some(CONFIRM_TIMEOUT.as_secs()),
                ..Self::new(OverlayState::NeedsYou, reason.as_str())
            }),
            Event::NeedsStep { .. } => Some(Self {
                countdown_seconds: Some(CONFIRM_TIMEOUT.as_secs()),
                ..Self::new(OverlayState::NeedsNext, "Press Next to continue")
            }),
            Event::Finished { reason } => Some(Self::from_stop_reason(reason)),
            Event::Denied { .. } | Event::Say { .. } | Event::Timing { .. } | Event::Summary(_) => {
                None
            }
        }
    }

    /// The final status of a run. Technical error text stays in the main window's log; the Dock
    /// only gets a plain sentence.
    fn from_stop_reason(reason: &StopReason) -> Self {
        match reason {
            StopReason::Done(summary) if summary.trim().is_empty() => {
                Self::new(OverlayState::Done, "Done")
            }
            StopReason::Done(summary) => Self::new(OverlayState::Done, summary.as_str()),
            StopReason::DryRunComplete => Self::new(OverlayState::Done, "Preview complete"),
            StopReason::Stopped => Self::new(OverlayState::Paused, "Stopped"),
            StopReason::UserTookOver => Self::new(OverlayState::Paused, "You have control"),
            StopReason::Declined => Self::new(OverlayState::Paused, "Not approved, so I stopped"),
            StopReason::NeedsInput(question) => {
                Self::new(OverlayState::NeedsYou, question.as_str())
            }
            StopReason::Blocked(_) => {
                Self::new(OverlayState::Error, "Blocked by the model's safety system")
            }
            StopReason::MaxSteps => Self::new(OverlayState::Error, "Reached the step limit"),
            StopReason::Stuck => {
                Self::new(OverlayState::Error, "Stuck: the screen stopped changing")
            }
            StopReason::RateLimited(retry_after_seconds) => Self::new(
                OverlayState::Error,
                match retry_after_seconds {
                    Some(seconds) => {
                        format!("Rate limit. Try again in {}", describe_wait(*seconds))
                    }
                    None => "Rate limit reached".to_string(),
                },
            ),
            StopReason::ModelError(_) => {
                Self::new(OverlayState::Error, "The AI model could not answer")
            }
            StopReason::CaptureError(_) => {
                Self::new(OverlayState::Error, "Could not see the screen")
            }
            StopReason::InputError(_) => {
                Self::new(OverlayState::Error, "Could not use the mouse or keyboard")
            }
        }
    }
}

/// Turns a command line such as `click 512 340` into plain words such as "Clicking".
///
/// Typed text is deliberately never shown: the Dock sits on top of every other window, so a
/// screen share or a photo of the screen would otherwise reveal what BlueDive typed.
fn describe_command(command: &str) -> String {
    let mut parts = command.split_whitespace();
    let verb = parts.next().unwrap_or_default();
    match verb {
        "click" => "Clicking".to_string(),
        "type" => "Typing".to_string(),
        "press" => match parts.next() {
            Some(keys) => format!("Pressing {keys}"),
            None => "Pressing a key".to_string(),
        },
        "scroll" => "Scrolling".to_string(),
        "drag" => "Dragging".to_string(),
        "wait" => "Waiting".to_string(),
        other => other.to_string(),
    }
}

/// A wait in the plainest words: "40 s", "12 min" or "3 h".
fn describe_wait(seconds: u64) -> String {
    match seconds {
        0..=90 => format!("{seconds} s"),
        91..=5_400 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h", seconds.div_ceil(3_600)),
    }
}

/// Cuts `text` to [`MAX_DETAIL_CHARACTERS`] characters, adding an ellipsis when it was longer.
fn shorten(text: &str) -> String {
    shorten_to(text, MAX_DETAIL_CHARACTERS)
}

/// Cuts `text` to `limit` characters, adding an ellipsis when it was longer.
fn shorten_to(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit - 1).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finished(reason: StopReason) -> Event {
        Event::Finished { reason }
    }

    fn status_of(event: &Event) -> OverlayStatus {
        OverlayStatus::from_event(event).expect("this event changes the Dock")
    }

    #[test]
    fn the_listening_state_serializes_as_listening() {
        let json = serde_json::to_string(&OverlayStatus::listening()).unwrap();
        assert!(json.contains("\"state\":\"listening\""), "{json}");
    }

    #[test]
    fn transcribing_shows_as_thinking_with_its_own_words() {
        let status = OverlayStatus::transcribing();
        assert_eq!(status.state, OverlayState::Thinking);
        assert_eq!(status.detail, "Transcribing");
        assert_eq!(status.countdown_seconds, None);
    }

    #[test]
    fn a_voice_problem_keeps_a_sentence_that_an_ordinary_status_would_cut() {
        let sentence = "Windows is blocking the microphone. Open Settings > Privacy > Microphone and allow it.";
        let status = OverlayStatus::voice_problem(sentence);
        assert_eq!(status.state, OverlayState::Error);
        assert_eq!(status.detail, sentence);
    }

    #[test]
    fn an_extremely_long_voice_problem_is_still_cut() {
        let status = OverlayStatus::voice_problem(&"word ".repeat(100));
        assert!(status.detail.chars().count() <= MAX_PROBLEM_CHARACTERS);
        assert!(status.detail.ends_with('…'));
    }

    #[test]
    fn a_new_turn_means_thinking() {
        assert_eq!(
            status_of(&Event::Step { n: 1 }).state,
            OverlayState::Thinking
        );
    }

    #[test]
    fn a_performed_click_is_described_in_plain_words() {
        let status = status_of(&Event::Executed {
            command: "click 512 340".into(),
        });
        assert_eq!(status.state, OverlayState::Working);
        assert_eq!(status.detail, "Clicking");
    }

    #[test]
    fn typed_text_is_never_shown_on_the_dock() {
        let status = status_of(&Event::Executed {
            command: "type \"my secret plan\"".into(),
        });
        assert_eq!(status.detail, "Typing");
        assert!(!status.detail.contains("secret"));
    }

    #[test]
    fn a_key_press_names_the_keys() {
        let status = status_of(&Event::Executed {
            command: "press ctrl+s".into(),
        });
        assert_eq!(status.detail, "Pressing ctrl+s");
    }

    #[test]
    fn a_dry_run_action_says_it_is_a_dry_run() {
        let status = status_of(&Event::Simulated {
            command: "click 1 1".into(),
        });
        assert_eq!(status.state, OverlayState::Working);
        assert_eq!(status.detail, "Preview: Clicking");
    }

    #[test]
    fn a_confirmation_needs_the_user_and_starts_a_countdown() {
        let status = status_of(&Event::NeedsConfirm {
            command: "press delete".into(),
            reason: "this key can delete files".into(),
        });
        assert_eq!(status.state, OverlayState::NeedsYou);
        assert_eq!(status.countdown_seconds, Some(CONFIRM_TIMEOUT.as_secs()));
    }

    #[test]
    fn a_step_waiting_for_next_needs_the_user_and_starts_a_countdown() {
        let status = status_of(&Event::NeedsStep {
            command: "click 500 400".into(),
        });
        assert_eq!(status.state, OverlayState::NeedsNext);
        assert_eq!(status.detail, "Press Next to continue");
        assert_eq!(status.countdown_seconds, Some(CONFIRM_TIMEOUT.as_secs()));
    }

    #[test]
    fn a_question_from_the_model_waits_without_a_countdown() {
        let status = status_of(&finished(StopReason::NeedsInput("Which file?".into())));
        assert_eq!(status.state, OverlayState::NeedsYou);
        assert_eq!(status.detail, "Which file?");
        assert_eq!(status.countdown_seconds, None);
    }

    #[test]
    fn events_that_change_nothing_keep_the_last_state() {
        let timing = Event::Timing {
            step: 1,
            see_ms: 1,
            first_action_ms: None,
            plan_ms: 1,
            act_ms: 1,
            settle_ms: 1,
        };
        let events = [
            timing,
            Event::Say {
                text: "note".into(),
            },
            Event::Denied {
                command: "type x".into(),
                reason: "no".into(),
            },
        ];
        for event in &events {
            assert_eq!(OverlayStatus::from_event(event), None, "{event:?}");
        }
    }

    #[test]
    fn finishing_maps_every_stop_reason_to_a_calm_state() {
        let cases = [
            (StopReason::Done("Typed hello".into()), OverlayState::Done),
            (StopReason::DryRunComplete, OverlayState::Done),
            (StopReason::Stopped, OverlayState::Paused),
            (StopReason::UserTookOver, OverlayState::Paused),
            (StopReason::Declined, OverlayState::Paused),
            (StopReason::Blocked("x".into()), OverlayState::Error),
            (StopReason::MaxSteps, OverlayState::Error),
            (StopReason::Stuck, OverlayState::Error),
            (StopReason::ModelError("x".into()), OverlayState::Error),
            (StopReason::RateLimited(None), OverlayState::Error),
            (StopReason::CaptureError("x".into()), OverlayState::Error),
            (StopReason::InputError("x".into()), OverlayState::Error),
        ];
        for (reason, expected) in cases {
            assert_eq!(
                status_of(&finished(reason.clone())).state,
                expected,
                "{reason:?}"
            );
        }
    }

    #[test]
    fn error_details_are_plain_words_without_technical_text() {
        let status = status_of(&finished(StopReason::ModelError(
            "HTTP 503 {\"error\":{\"code\":\"service_unavailable\"}}".into(),
        )));
        assert_eq!(status.detail, "The AI model could not answer");
    }

    #[test]
    fn an_empty_summary_still_says_done() {
        assert_eq!(
            status_of(&finished(StopReason::Done("  ".into()))).detail,
            "Done"
        );
    }

    #[test]
    fn long_details_are_cut_with_an_ellipsis() {
        let long = "a".repeat(200);
        let status = status_of(&finished(StopReason::Done(long)));
        assert_eq!(status.detail.chars().count(), MAX_DETAIL_CHARACTERS);
        assert!(status.detail.ends_with('…'));
    }

    #[test]
    fn the_status_is_sent_to_the_interface_in_camel_case() {
        let json = serde_json::to_value(status_of(&Event::NeedsConfirm {
            command: "x".into(),
            reason: "why".into(),
        }))
        .unwrap();
        assert_eq!(json["state"], "needsYou");
        assert_eq!(json["countdownSeconds"], 30);
    }

    #[test]
    fn a_rate_limit_says_how_long_to_wait_in_plain_units() {
        for (seconds, expected) in [
            (40, "40 s"),
            (150, "3 min"),
            (3_600, "60 min"),
            (10_000, "3 h"),
        ] {
            let status = status_of(&finished(StopReason::RateLimited(Some(seconds))));
            assert_eq!(
                status.detail,
                format!("Rate limit. Try again in {expected}")
            );
        }
        let unknown = status_of(&finished(StopReason::RateLimited(None)));
        assert_eq!(unknown.detail, "Rate limit reached");
    }
}
