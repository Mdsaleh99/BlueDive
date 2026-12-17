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
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use url::Url;

/// Longest wait to open the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest silence between two chunks of the stream before we give up on it.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How many characters of an error response body are kept in error messages.
/// How long an unused secure connection is kept. reqwest's default is 90 s, so a goal typed after
/// a short pause would pay for a new handshake; five minutes covers a normal working rhythm.
const IDLE_CONNECTION_LIFETIME: Duration = Duration::from_secs(300);
/// How often a quiet connection is poked so routers and Google do not drop it as idle.
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(30);
const ERROR_BODY_LIMIT: usize = 300;

/// HTTP status Google answers with when a model is overloaded ("high demand").
const STATUS_OVERLOADED: u16 = 503;

/// HTTP status Google answers with when the API key has used up its allowance.
const STATUS_RATE_LIMITED: u16 = 429;

/// The longest wait for a rate limit that is worth sitting through. Google usually asks for a few
/// seconds when a per-minute limit is hit; a per-day limit asks for hours, and that is shown to
/// the user at once instead.
const MAX_RATE_LIMIT_WAIT: Duration = Duration::from_secs(20);

/// How long to wait before each new attempt after an overload answer. After these retries the
/// error is shown to the user, so a long outage never hangs the run.
const OVERLOAD_RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

/// Keeps one connection for every run, so the secure handshake is paid once and not at the start
/// of each run. The key is still read from the secret store for each run: a new key builds a
/// new connection, and nothing here stores the key anywhere but inside the connection.
#[derive(Default)]
pub struct SharedConnection {
    current: Mutex<Option<Arc<GeminiConnection>>>,
}

impl SharedConnection {
    /// The connection for `key`, reused if it already exists for this key and address.
    pub fn get_or_build(
        &self,
        key: SecretString,
        base_url: Url,
    ) -> Result<Arc<GeminiConnection>, ModelError> {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = current
            .as_ref()
            .filter(|existing| existing.is_built_for(&key, &base_url))
        {
            return Ok(Arc::clone(existing));
        }
        let fresh = Arc::new(GeminiConnection::new(key, base_url)?);
        *current = Some(Arc::clone(&fresh));
        Ok(fresh)
    }
}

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
            .pool_idle_timeout(IDLE_CONNECTION_LIFETIME)
            .tcp_keepalive(KEEP_ALIVE_INTERVAL)
            .http2_keep_alive_interval(KEEP_ALIVE_INTERVAL)
            .http2_keep_alive_while_idle(true)
            .build()
            .map_err(|error| ModelError::Network(error.to_string()))?;
        Ok(Self {
            client,
            base_url,
            key,
        })
    }

    /// Opens the secure connection ahead of time, so the first real request does not pay for
    /// the handshake. Best effort: the request carries no key and no content, only a look at the
    /// server's front door, and any answer at all means the connection is open.
    pub async fn warm_up(&self) -> Result<(), ModelError> {
        self.client
            .head(self.base_url.clone())
            .send()
            .await
            .map(|_| ())
            .map_err(describe_network_error)
    }

    /// True if this connection was built with `key` and talks to `base_url`.
    fn is_built_for(&self, key: &SecretString, base_url: &Url) -> bool {
        self.base_url == *base_url && self.key.expose_secret() == key.expose_secret()
    }

    /// Sends `body` and returns the stream of events of the answer, once the service has
    /// accepted the request (HTTP 2xx).
    pub async fn open_events(
        &self,
        body: &Value,
        cancel: &CancellationToken,
    ) -> Result<EventReader, ModelError> {
        let mut overload_delays = OVERLOAD_RETRY_DELAYS.iter();
        let mut has_waited_for_rate_limit = false;
        loop {
            // In both cases below the service has done nothing yet, so asking again is safe.
            let delay = match self.open_events_once(body, cancel).await {
                Err(ModelError::Status { status, .. }) if status == STATUS_OVERLOADED => {
                    let Some(delay) = overload_delays.next() else {
                        return self.open_events_once(body, cancel).await;
                    };
                    *delay
                }
                // Only one wait per request: asking again straight away would be limited again.
                Err(ModelError::RateLimited {
                    retry_after: Some(wait),
                }) if !has_waited_for_rate_limit && wait <= MAX_RATE_LIMIT_WAIT => {
                    has_waited_for_rate_limit = true;
                    wait
                }
                other => return other,
            };
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ModelError::Cancelled),
                () = tokio::time::sleep(delay) => {}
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
            .map_err(|error| ModelError::Network(error.to_string()))?;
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
            let retry_after_header = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let text = response.text().await.unwrap_or_default();
            if status.as_u16() == STATUS_RATE_LIMITED {
                return Err(ModelError::RateLimited {
                    retry_after: retry_delay(retry_after_header.as_deref(), &text),
                });
            }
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

/// How long Google asks the caller to wait after a rate limit, if it says. It can say so in the
/// standard `Retry-After` header (whole seconds) or in the error body, as a `RetryInfo` detail
/// with a `retryDelay` such as `"12.5s"`.
fn retry_delay(retry_after_header: Option<&str>, body: &str) -> Option<Duration> {
    let from_header = retry_after_header
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    from_header.or_else(|| {
        let body: Value = serde_json::from_str(body).ok()?;
        let seconds = body["error"]["details"]
            .as_array()?
            .iter()
            .find_map(|detail| detail["retryDelay"].as_str())?
            .strip_suffix('s')?
            .parse::<f64>()
            .ok()?;
        Duration::try_from_secs_f64(seconds).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_retry_delay_is_read_from_the_header() {
        assert_eq!(retry_delay(Some("7"), ""), Some(Duration::from_secs(7)));
    }

    #[test]
    fn the_retry_delay_is_read_from_the_error_body() {
        let body = r#"{"error":{"code":429,"details":[
            {"@type":"type.googleapis.com/google.rpc.QuotaFailure"},
            {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"12.5s"}]}}"#;
        assert_eq!(retry_delay(None, body), Some(Duration::from_millis(12_500)));
    }

    #[test]
    fn a_missing_or_garbled_retry_delay_is_none() {
        assert_eq!(retry_delay(None, "not json"), None);
        assert_eq!(retry_delay(Some("soon"), "{}"), None);
        assert_eq!(
            retry_delay(None, r#"{"error":{"details":[{"retryDelay":"-3s"}]}}"#),
            None
        );
    }

    #[tokio::test]
    async fn a_short_rate_limit_is_waited_out_once_and_then_succeeds() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/interactions"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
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
        assert!(
            opened.is_ok(),
            "the request after the wait should have worked"
        );
    }

    #[tokio::test]
    async fn a_long_rate_limit_is_reported_at_once_without_waiting() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600"))
            .expect(1)
            .mount(&server)
            .await;

        let opened = connection_to(&server)
            .open_events(&serde_json::json!({}), &CancellationToken::new())
            .await;
        assert!(matches!(
            opened,
            Err(ModelError::RateLimited { retry_after: Some(wait) }) if wait == Duration::from_secs(3600)
        ));
    }

    #[test]
    fn debug_output_never_contains_the_key() {
        let connection = GeminiConnection::new(
            SecretString::from("super-secret-key".to_string()),
            Url::parse(GeminiConnection::DEFAULT_BASE_URL).unwrap(),
        )
        .unwrap();
        assert!(!format!("{connection:?}").contains("super-secret-key"));
    }

    fn key(text: &str) -> SecretString {
        SecretString::from(text.to_string())
    }

    fn address() -> Url {
        Url::parse(GeminiConnection::DEFAULT_BASE_URL).unwrap()
    }

    #[test]
    fn the_connection_is_reused_across_runs_until_the_key_changes() {
        let shared = SharedConnection::default();
        let first = shared.get_or_build(key("key-one"), address()).unwrap();
        let second = shared.get_or_build(key("key-one"), address()).unwrap();
        assert!(Arc::ptr_eq(&first, &second), "same key, same connection");

        let third = shared.get_or_build(key("key-two"), address()).unwrap();
        assert!(
            !Arc::ptr_eq(&first, &third),
            "a new key builds a new connection"
        );
    }

    #[tokio::test]
    async fn warming_up_does_not_log_or_store_the_key() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("HEAD"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let connection = connection_to(&server);
        assert!(
            connection.warm_up().await.is_ok(),
            "any answer means the connection is open"
        );

        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            !requests[0].headers.contains_key("x-goog-api-key"),
            "the warm-up request carries no key"
        );
        assert!(!format!("{connection:?}").contains("test-key"));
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
