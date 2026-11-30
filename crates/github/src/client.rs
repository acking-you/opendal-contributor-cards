use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const ENDPOINT: &str = "https://api.github.com/graphql";
/// The largest answer read: a page of history is well under a megabyte.
const BODY_LIMIT: u64 = 32 << 20;

/// A token for the API: `$GITHUB_TOKEN`, or a signed-in `gh`'s.
pub fn token() -> Result<String, TokenError> {
    if let Ok(t) = std::env::var("GITHUB_TOKEN") {
        let t = t.trim();
        if !t.is_empty() {
            return Ok(t.to_owned());
        }
    }
    let out = Command::new("gh")
        .args(["auth", "token"])
        .stdin(Stdio::null())
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .map_err(TokenError::NoGh)?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() || t.is_empty() {
        return Err(TokenError::SignedOut);
    }
    Ok(t)
}

#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("no $GITHUB_TOKEN, and `gh` could not be run")]
    NoGh(#[source] std::io::Error),
    #[error("no $GITHUB_TOKEN, and `gh` is not signed in (`gh auth login`)")]
    SignedOut,
}

/// How hard to try: capped, jittered exponential backoff, a server's
/// `Retry-After` honoured up to a cap, each attempt timed out on its own
/// inside one deadline for the whole call.
#[derive(Debug, Clone, Copy)]
pub struct Retry {
    pub attempts: u32,
    pub base: Duration,
    pub cap: Duration,
    pub retry_after_cap: Duration,
    pub per_attempt: Duration,
    pub overall: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            attempts: 6,
            base: Duration::from_millis(1500),
            cap: Duration::from_secs(20),
            retry_after_cap: Duration::from_secs(90),
            per_attempt: Duration::from_secs(60),
            overall: Duration::from_secs(300),
        }
    }
}

impl Retry {
    /// The wait after failed attempt `n` (from 1), given what the server
    /// asked for and a jitter in `[0, 1)`.
    pub fn delay(&self, n: u32, retry_after: Option<Duration>, jitter: f64) -> Duration {
        let exp = self
            .base
            .saturating_mul(1u32 << n.saturating_sub(1).min(16))
            .min(self.cap);
        let jittered = exp.mul_f64(0.5 + 0.5 * jitter.clamp(0.0, 1.0));
        match retry_after {
            Some(asked) => asked.min(self.retry_after_cap).max(jittered),
            None => jittered,
        }
    }
}

/// Why a request did not get through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Timeout,
    Connect,
    Io,
    Tls,
    TooLarge,
    Other,
}

/// One error GitHub reports in a GraphQL answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Problem {
    pub message: String,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("GitHub answered HTTP {status}")]
    Status {
        status: u16,
        retry_after: Option<Duration>,
    },
    #[error("GitHub reported {} error(s), first: {}", errors.len(), errors.first().map_or("none", |e| e.message.as_str()))]
    Graphql { errors: Vec<Problem> },
    #[error("GitHub's answer had no data")]
    Empty,
    #[error("could not reach GitHub ({kind:?})")]
    Transport {
        kind: TransportKind,
        source: ureq::Error,
    },
    #[error("GitHub's answer did not parse")]
    Decode { source: ureq::Error },
}

impl ApiError {
    pub fn is_retryable(&self) -> bool {
        match self {
            ApiError::Status {
                status,
                retry_after,
            } => matches!(status, 429 | 500..=599) || (*status == 403 && retry_after.is_some()),
            // GitHub's own hiccups ("Something went wrong while executing
            // your query") carry no type; a missing repository or a
            // forbidden field will not get better by asking again
            ApiError::Graphql { errors } => errors.iter().all(|e| {
                !matches!(
                    e.kind.as_deref(),
                    Some("NOT_FOUND" | "FORBIDDEN" | "INSUFFICIENT_SCOPES" | "UNPROCESSABLE")
                )
            }),
            ApiError::Empty => true,
            ApiError::Transport { kind, .. } => match kind {
                TransportKind::Timeout | TransportKind::Connect | TransportKind::Io => true,
                TransportKind::Tls | TransportKind::TooLarge | TransportKind::Other => false,
            },
            ApiError::Decode { .. } => true,
        }
    }

    fn retry_after(&self) -> Option<Duration> {
        match self {
            ApiError::Status { retry_after, .. } => *retry_after,
            ApiError::Graphql { .. }
            | ApiError::Empty
            | ApiError::Transport { .. }
            | ApiError::Decode { .. } => None,
        }
    }

    fn transport(source: ureq::Error) -> Self {
        let kind = match &source {
            ureq::Error::Timeout(_) => TransportKind::Timeout,
            ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => TransportKind::Connect,
            ureq::Error::Io(_) => TransportKind::Io,
            ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Pem(_) => {
                TransportKind::Tls
            }
            ureq::Error::BodyExceedsLimit(_) => TransportKind::TooLarge,
            ureq::Error::Json(_) => return ApiError::Decode { source },
            // ureq's error is non-exhaustive; anything new is not retried
            _ => TransportKind::Other,
        };
        ApiError::Transport { kind, source }
    }
}

#[derive(Serialize)]
struct Request<'a, V> {
    query: &'a str,
    variables: &'a V,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<Problem>,
}

type RetryNotice = Box<dyn Fn(&ApiError, Duration) + Send + Sync>;

pub struct Client {
    agent: ureq::Agent,
    token: String,
    pub owner: String,
    pub repo: String,
    retry: Retry,
    on_retry: RetryNotice,
}

impl Client {
    pub fn new(token: String, owner: &str, repo: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent("opendal-contributor-cards")
            .build()
            .new_agent();
        Self {
            agent,
            token,
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            retry: Retry::default(),
            on_retry: Box::new(|_, _| {}),
        }
    }

    /// Told about every retry, with the error and the wait before the next try.
    pub fn on_retry(mut self, f: impl Fn(&ApiError, Duration) + Send + Sync + 'static) -> Self {
        self.on_retry = Box::new(f);
        self
    }

    pub fn with_retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }

    /// Runs a query (they are all reads, so safe to repeat) until it
    /// answers, a failure is not worth retrying, or time runs out.
    pub fn graphql<V: Serialize, T: DeserializeOwned>(
        &self,
        query: &str,
        variables: &V,
    ) -> Result<T, ApiError> {
        let deadline = Instant::now() + self.retry.overall;
        let mut attempt = 0;
        loop {
            attempt += 1;
            let left = deadline.saturating_duration_since(Instant::now());
            let result = self.once(
                query,
                variables,
                self.retry.per_attempt.min(left.max(Duration::from_secs(1))),
            );
            let err = match result {
                Ok(t) => return Ok(t),
                Err(e) => e,
            };
            if !err.is_retryable() || attempt >= self.retry.attempts {
                return Err(err);
            }
            let wait = self.retry.delay(attempt, err.retry_after(), jitter());
            if Instant::now() + wait >= deadline {
                return Err(err);
            }
            (self.on_retry)(&err, wait);
            std::thread::sleep(wait);
        }
    }

    fn once<V: Serialize, T: DeserializeOwned>(
        &self,
        query: &str,
        variables: &V,
        timeout: Duration,
    ) -> Result<T, ApiError> {
        let mut resp = self
            .agent
            .post(ENDPOINT)
            .header("Authorization", &format!("bearer {}", self.token))
            .config()
            .timeout_global(Some(timeout))
            .build()
            .send_json(Request { query, variables })
            .map_err(ApiError::transport)?;
        let status = resp.status().as_u16();
        if status != 200 {
            let header = |name: &str| {
                resp.headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::trim)
            };
            let retry_after = header("retry-after")
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs)
                .or_else(|| {
                    // the primary limit: wait for its reset
                    let spent = header("x-ratelimit-remaining") == Some("0");
                    let reset: u64 = header("x-ratelimit-reset")?.parse().ok()?;
                    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
                    spent.then(|| Duration::from_secs(reset.saturating_sub(now) + 1))
                });
            return Err(ApiError::Status {
                status,
                retry_after,
            });
        }
        let envelope: Envelope<T> = resp
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_json()
            .map_err(ApiError::transport)?;
        if !envelope.errors.is_empty() {
            return Err(ApiError::Graphql {
                errors: envelope.errors,
            });
        }
        envelope.data.ok_or(ApiError::Empty)
    }
}

/// A jitter in `[0, 1)`; it need not be good randomness, only differ
/// between callers and calls.
fn jitter() -> f64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let mut x = u64::from(nanos) ^ 0x9e37_79b9_7f4a_7c15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_to_its_cap_and_honours_the_server() {
        let r = Retry::default();
        assert_eq!(r.delay(1, None, 1.0), Duration::from_millis(1500));
        assert_eq!(r.delay(2, None, 1.0), Duration::from_millis(3000));
        assert_eq!(r.delay(1, None, 0.0), Duration::from_millis(750));
        assert_eq!(r.delay(30, None, 1.0), r.cap);
        assert_eq!(
            r.delay(1, Some(Duration::from_secs(10)), 1.0),
            Duration::from_secs(10)
        );
        assert_eq!(
            r.delay(1, Some(Duration::from_secs(3600)), 1.0),
            r.retry_after_cap
        );
    }

    #[test]
    fn only_what_may_pass_is_retried() {
        let status = |status, retry_after| ApiError::Status {
            status,
            retry_after,
        };
        assert!(status(502, None).is_retryable());
        assert!(status(429, None).is_retryable());
        assert!(status(403, Some(Duration::from_secs(60))).is_retryable());
        assert!(!status(403, None).is_retryable());
        assert!(!status(401, None).is_retryable());
        let problem = |kind: Option<&str>| ApiError::Graphql {
            errors: vec![Problem {
                message: "x".into(),
                kind: kind.map(str::to_owned),
            }],
        };
        assert!(problem(None).is_retryable());
        assert!(!problem(Some("NOT_FOUND")).is_retryable());
        assert!((0.0..1.0).contains(&jitter()));
    }
}
