//! Shared HTTP client and retry helpers.

use core::time::Duration;
use std::time::UNIX_EPOCH;

use backon::{ExponentialBuilder, Retryable as _};
use chrono::{DateTime, TimeDelta, Utc};
use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{Client, Response, header};

use crate::error::{Error, Result};

/// Build the shared HTTP client with the given user agent.
pub fn build_client(user_agent: &str) -> Client {
    Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| Client::new())
}

/// Conditional-request headers derived from stored caching info.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConditionalHeaders {
    /// `If-None-Match` value.
    pub if_none_match: Option<String>,
    /// `If-Modified-Since` value.
    pub if_modified_since: Option<String>,
}

impl ConditionalHeaders {
    fn apply(&self, mut req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(etag) = &self.if_none_match {
            req = req.header(header::IF_NONE_MATCH, etag);
        }
        if let Some(lm) = &self.if_modified_since {
            req = req.header(header::IF_MODIFIED_SINCE, lm);
        }
        req
    }
}

fn backoff() -> ExponentialBuilder {
    ExponentialBuilder::default()
        // Two retries after the initial request: three attempts in total.
        .with_max_times(2)
        .with_min_delay(Duration::from_secs(1))
        .with_max_delay(Duration::from_secs(10))
}

/// GET `url` with exponential-backoff retry (3 attempts in total).
pub async fn get_with_retry(
    client: &Client,
    url: &str,
    conditional: &ConditionalHeaders,
    timeout: Duration,
) -> Result<Response> {
    (|| async {
        conditional
            .apply(client.get(url).timeout(timeout))
            .send()
            .await
    })
    .retry(backoff())
    .await
    .map_err(Error::Http)
}

/// Parse a usable `Retry-After` deadline from response headers.
///
/// Supports delay seconds and HTTP dates. Missing, malformed, past or
/// unrepresentable values return `None`.
pub fn retry_after_until(headers: &HeaderMap, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let raw = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = raw.parse::<u64>() {
        let seconds = i64::try_from(seconds).ok()?;
        return now.checked_add_signed(TimeDelta::try_seconds(seconds)?);
    }
    let date = httpdate::parse_http_date(raw).ok()?;
    let since_epoch = date.duration_since(UNIX_EPOCH).ok()?;
    let seconds = i64::try_from(since_epoch.as_secs()).ok()?;
    let deadline = DateTime::from_timestamp(seconds, since_epoch.subsec_nanos())?;
    (deadline > now).then_some(deadline)
}

/// Extract `(etag, last_modified)` from a response, if present.
pub fn caching_from_response(resp: &Response) -> (Option<String>, Option<String>) {
    let etag = resp
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let last_modified = resp
        .headers()
        .get(header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    (etag, last_modified)
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    fn headers(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_str(value).unwrap());
        headers
    }

    fn at(raw: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(raw)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn parses_retry_after_delay_seconds() {
        let now = at("2026-12-19T10:00:00Z");
        assert_eq!(
            retry_after_until(&headers("3600"), now),
            Some(at("2026-12-19T11:00:00Z"))
        );
        assert_eq!(retry_after_until(&headers("0"), now), Some(now));
    }

    #[test]
    fn parses_retry_after_http_date() {
        let now = at("2015-10-21T06:00:00Z");
        assert_eq!(
            retry_after_until(&headers("Wed, 21 Oct 2015 07:28:00 GMT"), now),
            Some(at("2015-10-21T07:28:00Z"))
        );
        assert_eq!(
            retry_after_until(&headers("Wed, 21 Oct 2015 05:00:00 GMT"), now),
            None
        );
    }

    #[test]
    fn ignores_missing_invalid_and_unrepresentable_values() {
        let now = at("2026-12-19T10:00:00Z");
        assert_eq!(retry_after_until(&HeaderMap::new(), now), None);
        assert_eq!(retry_after_until(&headers("soon"), now), None);
        assert_eq!(
            retry_after_until(&headers(&u64::MAX.to_string()), now),
            None
        );
    }
}
