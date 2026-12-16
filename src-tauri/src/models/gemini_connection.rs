//! The shared connection to the Gemini API: the HTTP client, the API key, and reading the
//! server-sent events of an answer.
//!
//! The planner and the progress judge both talk to the same endpoint the same way, so this is
//! the one place that knows the URL, the key header, the timeouts and how to turn a byte stream
//! into events.

use super::ModelError;
use eventsource_stream::{Event, EventStreamError, Eventsource};
use futures_util::{Stream, StreamExt};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use std::pin::Pin;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use url::Url;

/// Longest wait to open the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest silence between two chunks of the stream before we give up on it.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How many characters of an error response body are kept in error messages.
const ERROR_BODY_LIMIT: usize = 300;

/// HTTP status Google answers with when a model is overloaded ("high demand").
const STATUS_OVERLOADED: u16 = 503;

/// How long to wait before each new attempt after an overload answer. After these retries the
/// error is shown to the user, so a long outage never hangs the run.
const OVERLOAD_RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

/// An authenticated connection to the Gemini Interactions API.
pub struct GeminiConnection {
    client: reqwest::Client,
    base_url: Url,
    key: SecretString,
}

impl std::fmt::Debug for GeminiConnection {
    /// Hand-written so the API key can never end up in a log by accident.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeminiConnection")
            .field("base_url", &self.base_url.as_str())
            .field("key", &"<redacted>")
            .finish()
    }
}

impl GeminiConnection {
    /// The public Gemini API address.
    pub const DEFAULT_BASE_URL: &'static str = "https://generativelanguage.googleapis.com";

    /// Creates a connection. `base_url` is a parameter so tests can point it at a mock server.
    pub fn new(key: SecretString, base_url: Url) -> Result<Self, ModelError> {
        // No overall timeout: a healthy stream may legitimately last a while. Instead we bound
        // the connection and the silence between chunks; the agent bounds the whole turn.
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .map_err(|e| ModelError::Network(e.to_string()))?;
        Ok(Self {
            client,
            base_url,
            key,
        })
    }

    /// Sends `body` and returns the stream of events of the answer, once the service has
    /// accepted the request (HTTP 2xx).
    pub async fn open_events(
        &self,
        body: &Value,
        cancel: &CancellationToken,
    ) -> Result<EventReader, ModelError> {
        let mut delays = OVERLOAD_RETRY_DELAYS.iter();
        loop {
            match self.open_events_once(body, cancel).await {
                // The service is busy and has done nothing yet, so asking again is safe.
                Err(ModelError::Status { status, .. }) if status == STATUS_OVERLOADED => {
                    let Some(delay) = delays.next() else {
                        return self.open_events_once(body, cancel).await;
                    };
                    tokio::select! {
                        biased;
                        () = cancel.cancelled() => return Err(ModelError::Cancelled),
                        () = tokio::time::sleep(*delay) => {}
                    }
                }
                other => return other,
            }
        }
    }

    /// Sends the request once.
    async fn open_events_once(
        &self,
        body: &Value,
        cancel: &CancellationToken,
    ) -> Result<EventReader, ModelError> {
        let url = self
            .base_url
            .join("v1/interactions")
            .map_err(|e| ModelError::Network(e.to_string()))?;
        let request = self
            .client
            .post(url)
            .header("x-goog-api-key", self.key.expose_secret())
            .json(body)
            .send();
        let response = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(ModelError::Cancelled),
            result = request => result.map_err(describe_network_error)?,
        };
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(ModelError::Status {
                status: status.as_u16(),
                body: text.chars().take(ERROR_BODY_LIMIT).collect(),
            });
        }
        Ok(EventReader {
            events: Box::pin(response.bytes_stream().eventsource()),
        })
    }
}

/// The server-sent events of one answer.
pub struct EventReader {
    events: Pin<Box<dyn Stream<Item = Result<Event, EventStreamError<reqwest::Error>>> + Send>>,
}

impl EventReader {
    /// Waits for the next event and returns its name and JSON data. Returns `Ok(None)` when the
    /// answer is over. Keep-alive comments and non-JSON data are skipped because they carry no
    /// information.
    pub async fn next(
        &mut self,
        cancel: &CancellationToken,
    ) -> Result<Option<(String, Value)>, ModelError> {
        loop {
            let next = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ModelError::Cancelled),
                next = self.events.next() => next,
            };
            let Some(item) = next else { return Ok(None) };
            let event = item.map_err(|error| match error {
                EventStreamError::Transport(e) => describe_network_error(e),
                other => ModelError::BadResponse(other.to_string()),
            })?;
            if event.data.trim() == "[DONE]" {
                return Ok(None);
            }
            if let Ok(data) = serde_json::from_str::<Value>(&event.data) {
                return Ok(Some((event.event, data)));
            }
        }
    }
}

/// Turns a `reqwest` error into a message that includes the *underlying* cause. The top-level
/// text is only "error sending request"; the useful part (DNS failure, TLS problem, proxy,
/// timeout) is in the chain of sources. The URL is dropped so it can never leak into logs.
fn describe_network_error(error: reqwest::Error) -> ModelError {
    let error = error.without_url();
    let mut message = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    ModelError::Network(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_contains_the_key() {
        let connection = GeminiConnection::new(
            SecretString::from("super-secret-key".to_string()),
            Url::parse(GeminiConnection::DEFAULT_BASE_URL).unwrap(),
        )
        .unwrap();
        assert!(!format!("{connection:?}").contains("super-secret-key"));
    }

    fn connection_to(server: &wiremock::MockServer) -> GeminiConnection {
        GeminiConnection::new(
            SecretString::from("test-key".to_string()),
            Url::parse(&server.uri()).unwrap(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn an_overloaded_answer_is_retried_and_then_succeeds() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/interactions"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/interactions"))
            .respond_with(
                ResponseTemplate::new(200).set_body_raw("data: [DONE]\n\n", "text/event-stream"),
            )
            .mount(&server)
            .await;

        let opened = connection_to(&server)
            .open_events(&serde_json::json!({}), &CancellationToken::new())
            .await;
        assert!(opened.is_ok(), "the second attempt should have worked");
    }

    #[tokio::test]
    async fn other_errors_are_not_retried() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(400))
            .expect(1)
            .mount(&server)
            .await;

        let opened = connection_to(&server)
            .open_events(&serde_json::json!({}), &CancellationToken::new())
            .await;
        assert!(matches!(
            opened,
            Err(ModelError::Status { status: 400, .. })
        ));
    }
}
