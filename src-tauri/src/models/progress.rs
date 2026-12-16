//! The "is the goal already reached?" check.
//!
//! After BlueDive acts, the model that plans the next move often just answers "done". Asking a
//! second, tiny question in parallel ("does this screenshot already show the goal?") lets the
//! run end as soon as the screen proves it, instead of waiting for the planner to say so.
//! The answer is advisory: the agent only trusts a confident "yes" and treats any failure as
//! "not done yet".

use crate::capture::Frame;
use crate::models::ModelError;
use async_trait::async_trait;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

/// What the judge needs to decide.
#[derive(Debug)]
pub struct ProgressRequest<'a> {
    /// What the user asked for.
    pub goal: &'a str,
    /// Actions BlueDive performed so far, oldest first.
    pub actions_taken: &'a [String],
    /// The screen right now.
    pub frame: &'a Frame,
}

/// The judge's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressVerdict {
    /// True if the screenshot already shows the goal as reached.
    pub goal_reached: bool,
    /// How sure the judge is, from 0.0 to 1.0.
    pub confidence: f32,
    /// One short sentence explaining the answer, shown to the user.
    pub reason: String,
}

/// A model that can tell whether the goal is already reached.
#[async_trait]
pub trait ProgressJudge: Send + Sync {
    /// Judges the current screen. Must return promptly with [`ModelError::Cancelled`] when
    /// `cancel` fires.
    async fn judge(
        &self,
        request: &ProgressRequest<'_>,
        cancel: &CancellationToken,
    ) -> Result<ProgressVerdict, ModelError>;
}

/// The JSON object the judge is asked to answer with.
#[derive(Deserialize)]
struct RawVerdict {
    done: bool,
    #[serde(default)]
    confidence: f32,
    #[serde(default)]
    reason: String,
}

impl ProgressVerdict {
    /// Reads the judge's reply. Models sometimes wrap JSON in prose or a code fence, so the
    /// first `{` to the last `}` is taken. Anything else is an error, never a guess.
    pub fn parse(reply: &str) -> Result<Self, ModelError> {
        let object = reply
            .find('{')
            .zip(reply.rfind('}'))
            .filter(|(start, end)| start < end)
            .map(|(start, end)| &reply[start..=end])
            .ok_or_else(|| {
                ModelError::BadResponse("the progress check did not answer in JSON".into())
            })?;
        let raw: RawVerdict = serde_json::from_str(object).map_err(|_| {
            ModelError::BadResponse("the progress check sent malformed JSON".into())
        })?;
        Ok(Self {
            goal_reached: raw.done,
            confidence: if raw.confidence.is_finite() {
                raw.confidence.clamp(0.0, 1.0)
            } else {
                0.0
            },
            reason: raw.reason.trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_json_reply_is_read() {
        let verdict = ProgressVerdict::parse(
            r#"{"done": true, "confidence": 0.9, "reason": "Notepad is open."}"#,
        )
        .unwrap();
        assert!(verdict.goal_reached);
        assert!((verdict.confidence - 0.9).abs() < 1e-6);
        assert_eq!(verdict.reason, "Notepad is open.");
    }

    #[test]
    fn json_inside_a_code_fence_is_read() {
        let verdict =
            ProgressVerdict::parse("```json\n{\"done\": false, \"confidence\": 0.2}\n```").unwrap();
        assert!(!verdict.goal_reached);
        assert!(verdict.reason.is_empty());
    }

    #[test]
    fn confidence_is_clamped_to_the_valid_range() {
        let verdict = ProgressVerdict::parse(r#"{"done": true, "confidence": 7.5}"#).unwrap();
        assert!((verdict.confidence - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_missing_confidence_counts_as_none() {
        let verdict = ProgressVerdict::parse(r#"{"done": true}"#).unwrap();
        assert!(verdict.confidence.abs() < f32::EPSILON);
    }

    #[test]
    fn prose_without_json_is_an_error() {
        assert!(ProgressVerdict::parse("I think it is done.").is_err());
        assert!(ProgressVerdict::parse("").is_err());
        assert!(ProgressVerdict::parse("} backwards {").is_err());
    }

    #[test]
    fn malformed_json_is_an_error() {
        assert!(ProgressVerdict::parse(r#"{"done": maybe}"#).is_err());
    }
}
