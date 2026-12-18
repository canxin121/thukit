//! Process-wide dispatch pacing for real campus requests.
//! Loopback fixtures are exempt; credentials and response bodies never enter
//! the gate. A 429 delays subsequent dispatches but never replays a request.

use chrono::{DateTime, Utc};
use reqwest::{
    StatusCode, Url,
    header::{HeaderMap, RETRY_AFTER},
};
use std::{
    net::IpAddr,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore, SemaphorePermit};

/// Normal user reads are not a load test: no unconditional multi-second gap.
/// Bound concurrent dispatches instead, and wait when the server asks us to.
const MIN_REQUEST_GAP: Duration = Duration::ZERO;
pub(crate) const MAX_READ_DISPATCHES: u32 = 4;
const DEFAULT_RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(300);

pub(crate) struct RequestGate {
    gap: Duration,
    next_dispatch: Mutex<Instant>,
    slots: Semaphore,
}

impl RequestGate {
    fn new(gap: Duration) -> Self {
        Self {
            gap,
            next_dispatch: Mutex::new(Instant::now()),
            slots: Semaphore::new(MAX_READ_DISPATCHES as usize),
        }
    }

    /// Auth submissions and consuming navigation acquire every permit. Other
    /// requests may overlap up to the bounded limit. Permits are held through
    /// response headers, not a global mutex across an entire HTTP round trip.
    /// The fair semaphore prevents queued auth from starving behind new reads.
    pub(crate) async fn acquire_for(
        &self,
        exclusive: bool,
    ) -> (SemaphorePermit<'_>, Duration, Duration) {
        let queued = Instant::now();
        let permit = self
            .slots
            .acquire_many(if exclusive { MAX_READ_DISPATCHES } else { 1 })
            .await
            .expect("request gate is never closed");
        let mut queue_wait = queued.elapsed();
        let mut rate_wait = Duration::ZERO;
        loop {
            let locking = Instant::now();
            let mut next = self.next_dispatch.lock().await;
            queue_wait += locking.elapsed();
            let now = Instant::now();
            if let Some(delay) = next
                .checked_duration_since(now)
                .filter(|delay| !delay.is_zero())
            {
                // Do not reserve a stale deadline: a concurrent 429 can extend
                // cooldown while this task sleeps. Recheck before dispatch.
                drop(next);
                tracing::trace!(target:"thukit::http",event="rate_limit_wait",wait_ms=delay.as_millis() as u64);
                let started = Instant::now();
                tokio::time::sleep(delay).await;
                rate_wait += started.elapsed();
            } else {
                *next = now + self.gap;
                break;
            }
        }
        (permit, queue_wait, rate_wait)
    }

    fn observe(&self, next: &mut Instant, status: StatusCode, headers: &HeaderMap) {
        if let Some(delay) = retry_after(status, headers, Utc::now()) {
            tracing::warn!(target:"thukit::http",event="rate_limit_cooldown",http_status=status.as_u16(),cooldown_ms=delay.as_millis().min(u64::MAX as u128) as u64);
            if let Some(deadline) = Instant::now().checked_add(delay) {
                *next = (*next).max(deadline);
            }
        }
    }

    pub(crate) async fn observe_response(&self, status: StatusCode, headers: &HeaderMap) {
        // Extend cooldown before releasing the dispatch permit. A successful
        // concurrent response must never erase a server-requested deadline.
        let mut next = self.next_dispatch.lock().await;
        self.observe(&mut next, status, headers);
    }
}

pub(crate) fn configured_request_gap(value: Option<&str>) -> Duration {
    value
        .and_then(|text| text.parse::<u64>().ok())
        .map(|ms| Duration::from_millis(ms.min(60_000)))
        .unwrap_or(MIN_REQUEST_GAP)
}

pub(crate) fn campus_request_gate() -> &'static RequestGate {
    static GATE: OnceLock<RequestGate> = OnceLock::new();
    GATE.get_or_init(|| {
        RequestGate::new(configured_request_gap(
            std::env::var("THUDO_REQUEST_INTERVAL_MS")
                .or_else(|_| std::env::var("SHUIMULI_REQUEST_INTERVAL_MS"))
                .or_else(|_| std::env::var("THYOU_REQUEST_INTERVAL_MS"))
                .ok()
                .as_deref(),
        ))
    })
}

pub(crate) fn request_gap_ms() -> u64 {
    campus_request_gate().gap.as_millis() as u64
}

pub(crate) fn is_loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

fn retry_after(status: StatusCode, headers: &HeaderMap, now: DateTime<Utc>) -> Option<Duration> {
    if !matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
    ) {
        return None;
    }
    let advertised = headers
        .get(RETRY_AFTER)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| {
            s.trim()
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    DateTime::parse_from_rfc2822(s.trim()).ok().map(|until| {
                        (until.with_timezone(&Utc) - now)
                            .to_std()
                            .unwrap_or_default()
                    })
                })
        });
    advertised
        .or_else(|| {
            (status == StatusCode::TOO_MANY_REQUESTS).then_some(DEFAULT_RATE_LIMIT_COOLDOWN)
        })
        .map(|delay| delay.min(MAX_RATE_LIMIT_COOLDOWN))
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn retry_after_caps_unbounded_server_cooldown() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("86400"));
        assert_eq!(
            retry_after(StatusCode::TOO_MANY_REQUESTS, &headers, Utc::now()),
            Some(MAX_RATE_LIMIT_COOLDOWN)
        );
        assert_eq!(
            retry_after(StatusCode::SERVICE_UNAVAILABLE, &headers, Utc::now()),
            Some(MAX_RATE_LIMIT_COOLDOWN)
        );
    }

    #[test]
    fn retry_after_preserves_default_and_zero_delay() {
        let empty = HeaderMap::new();
        assert_eq!(
            retry_after(StatusCode::TOO_MANY_REQUESTS, &empty, Utc::now()),
            Some(DEFAULT_RATE_LIMIT_COOLDOWN)
        );
        let mut zero = HeaderMap::new();
        zero.insert(RETRY_AFTER, HeaderValue::from_static("0"));
        assert_eq!(
            retry_after(StatusCode::SERVICE_UNAVAILABLE, &zero, Utc::now()),
            Some(Duration::ZERO)
        );
    }

    #[tokio::test]
    async fn acquire_for_zero_gap_does_not_sleep_on_zero_delay() {
        let gate = RequestGate::new(Duration::ZERO);
        let (_p1, _, wait1) = gate.acquire_for(false).await;
        let (_p2, _, wait2) = gate.acquire_for(false).await;
        assert_eq!(wait1, Duration::ZERO);
        assert_eq!(wait2, Duration::ZERO);
    }
}
