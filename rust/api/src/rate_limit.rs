//! IP-based rate limiting for invite generation
//!
//! Stores rate limit data in a JSON file, allowing persistence across restarts.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Write;
use std::net::{IpAddr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};
use thiserror::Error;

use crate::ban_wave::{BanWave, WAVE_INVITES_PER_HOUR};

/// Default number of invites allowed per IP within the time window.
///
/// This is only the default: `INVITES_PER_IP_PER_DAY` overrides it at startup,
/// so a launch can raise it and put it back without a new binary. The startup
/// log line `Per-IP invite limit: ...` is the authority on the deployed value.
///
/// The default is kept deliberately low as an anti-spam measure for the freenet.org/quickstart
/// flow, which mints invites into the shared "Freenet Official" room. A few
/// invites per day covers legitimate re-invites while still slowing bulk
/// account creation. Raising it, here or through the environment, without a
/// matching anti-abuse story re-opens the vector this limit exists to slow. See
/// `test_rate_limiter_enforces_four_per_window`, which pins the default.
///
/// NOTE: this limit is per-IP and therefore cannot bound an actor who rotates
/// IPs. The global emergency ceiling and proof of work provide that bound.
pub const MAX_INVITES_PER_WINDOW: usize = 4;

/// Emergency ceiling across all invitation issuance. Normal traffic has been
/// observed at 30-60 users/hour; 200 leaves substantial headroom while bounding
/// the 200+/hour automated waves that overloaded the room and Freenet network.
/// Runtime-configurable via `GLOBAL_INVITES_PER_HOUR`; 0 disables it.
pub const DEFAULT_GLOBAL_INVITES_PER_HOUR: usize = 200;

pub const GLOBAL_WINDOW_MINUTES: i64 = 60;

/// The key a client is counted under in the per-IP limiter and in the
/// persisted file. The invite blocklist uses the same key.
///
/// IPv4 addresses are keyed by the address itself. IPv6 addresses are keyed by
/// their /64 prefix (the host bits are zeroed), so all addresses on one network
/// are counted once. An IPv4-mapped IPv6 address is first converted to the
/// IPv4 address it carries, so it is keyed the same as that address.
///
/// A /64 is the usual size of one network, so a larger delegation (for example
/// a /56) counts as several networks. Other embedded-IPv4 forms (6to4, Teredo,
/// NAT64 and IPv4-compatible addresses) are keyed as ordinary IPv6 prefixes.
///
/// Every read and write of the per-IP store goes through this function. The
/// result always parses as an [`IpAddr`], which [`RateLimiter::recent_events`]
/// relies on.
pub(crate) fn rate_limit_key(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let prefix = u128::from(v6) & (u128::MAX << 64);
            Ipv6Addr::from(prefix).to_string()
        }
    }
}

#[derive(Error, Debug)]
pub enum RateLimitError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Lock error")]
    Lock,
}

/// Stored rate limit data
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct RateLimitData {
    /// Map of rate-limit key (see `rate_limit_key`) to list of invite timestamps
    /// (RFC 3339)
    pub invites: HashMap<String, Vec<String>>,
}

/// Rate limiter with file-based persistence
pub struct RateLimiter {
    data_path: PathBuf,
    window_hours: i64,
    max_per_window: usize,
    /// Mutex for thread-safe access to the file
    lock: Mutex<()>,
}

impl RateLimiter {
    /// Create a new rate limiter
    ///
    /// # Arguments
    /// * `data_path` - Path to the JSON file for persistence
    /// * `window_hours` - Time window in hours (e.g., 24 for once per day)
    pub fn new(data_path: PathBuf, window_hours: i64) -> Self {
        Self {
            data_path,
            window_hours,
            max_per_window: MAX_INVITES_PER_WINDOW,
            lock: Mutex::new(()),
        }
    }

    /// Replace the default per-IP allowance. At least 1: a limit of 0 could
    /// refuse every request with no time at which asking again would work.
    pub fn with_max_per_window(mut self, max_per_window: usize) -> Self {
        self.max_per_window = max_per_window.max(1);
        self
    }

    pub fn max_per_window(&self) -> usize {
        self.max_per_window
    }

    /// Check if a client is rate limited, and record the access if allowed.
    /// IPv6 clients are counted per /64 prefix.
    ///
    /// Returns Ok(true) if the request is allowed, Ok(false) if rate limited
    pub fn check_and_record(&self, ip: IpAddr) -> Result<bool, RateLimitError> {
        let _guard = self.lock.lock().map_err(|_| RateLimitError::Lock)?;

        let mut data = self.load()?;
        let ip_str = rate_limit_key(ip);
        let now = Utc::now();
        let window = Duration::hours(self.window_hours);

        // Clean up old entries for all IPs
        for timestamps in data.invites.values_mut() {
            timestamps.retain(|ts| {
                if let Ok(t) = DateTime::parse_from_rfc3339(ts) {
                    let t_utc: DateTime<Utc> = t.into();
                    now - t_utc < window
                } else {
                    false
                }
            });
        }
        // Remove IPs with no remaining timestamps
        data.invites.retain(|_, v| !v.is_empty());

        // Check if IP has reached the limit
        let timestamps = data.invites.entry(ip_str).or_default();
        if timestamps.len() >= self.max_per_window {
            return Ok(false); // Rate limited
        }

        // Record new invite
        timestamps.push(now.to_rfc3339());
        self.save(&data)?;

        Ok(true)
    }

    /// Get the remaining time until a client can request again
    ///
    /// Returns None if the IP is not rate limited, Some(seconds) otherwise
    pub fn get_retry_after(&self, ip: IpAddr) -> Result<Option<i64>, RateLimitError> {
        let _guard = self.lock.lock().map_err(|_| RateLimitError::Lock)?;

        let data = self.load()?;
        let ip_str = rate_limit_key(ip);
        let now = Utc::now();
        let window = Duration::hours(self.window_hours);

        if let Some(timestamps) = data.invites.get(&ip_str) {
            // Filter to only valid timestamps within window
            let mut valid_timestamps: Vec<_> = timestamps
                .iter()
                .filter_map(|ts| DateTime::parse_from_rfc3339(ts).ok())
                .map(|t| -> DateTime<Utc> { t.into() })
                .filter(|t| now - *t < window)
                .collect();

            // If at limit, return the time until the count drops below it.
            // That is not always the oldest entry: an IP can hold more than
            // the limit after the limit is lowered, which is how a temporary
            // raise is rolled back.
            if valid_timestamps.len() >= self.max_per_window {
                valid_timestamps.sort_unstable();
                let index = valid_timestamps.len() - self.max_per_window;
                if let Some(frees_a_slot) = valid_timestamps.get(index) {
                    let expires_at = *frees_a_slot + window;
                    let remaining = expires_at - now;
                    return Ok(Some(remaining.num_seconds()));
                }
            }
        }

        Ok(None)
    }

    /// IPs and ages of recorded invitations still inside `window_minutes`.
    ///
    /// IPv6 keys are /64 prefixes, so the address returned for a new event is
    /// the network address; entries stored before prefix keying are returned
    /// under their full address.
    ///
    /// Used once at startup to seed the in-memory global ceiling from the
    /// persistent per-IP store. A deploy therefore cannot reset the emergency
    /// allowance and grant an attacker a fresh burst.
    pub fn recent_events(
        &self,
        window_minutes: i64,
    ) -> Result<Vec<(IpAddr, StdDuration)>, RateLimitError> {
        let _guard = self.lock.lock().map_err(|_| RateLimitError::Lock)?;
        let data = self.load()?;
        let now = Utc::now();
        let window = Duration::minutes(window_minutes);
        Ok(data
            .invites
            .iter()
            .filter_map(|(ip, timestamps)| ip.parse::<IpAddr>().ok().map(|ip| (ip, timestamps)))
            .flat_map(|(ip, timestamps)| {
                timestamps.iter().filter_map(move |ts| {
                    let t: DateTime<Utc> = DateTime::parse_from_rfc3339(ts).ok()?.into();
                    let age = now.signed_duration_since(t);
                    if age >= Duration::zero() && age < window {
                        age.to_std().ok().map(|age| (ip, age))
                    } else {
                        None
                    }
                })
            })
            .collect())
    }

    fn load(&self) -> Result<RateLimitData, RateLimitError> {
        if self.data_path.exists() {
            let content = fs::read_to_string(&self.data_path)?;
            Ok(serde_json::from_str(&content)?)
        } else {
            Ok(RateLimitData::default())
        }
    }

    fn save(&self, data: &RateLimitData) -> Result<(), RateLimitError> {
        // Ensure parent directory exists
        if let Some(parent) = self.data_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(data)?;

        // Write to a temporary file and rename it into place, so a process
        // stopped mid-write leaves the previous file whole. A truncated file
        // fails to parse, which refuses every invite until it is repaired.
        // `self.lock` is held by every caller, so one temporary path is enough.
        let mut temp_path = self.data_path.clone().into_os_string();
        temp_path.push(".tmp");
        let mut temp_file = fs::File::create(&temp_path)?;
        temp_file.write_all(content.as_bytes())?;
        temp_file.sync_all()?;
        fs::rename(&temp_path, &self.data_path)?;
        Ok(())
    }
}

/// A single sliding-window counter shared by all invitation requests.
///
/// This is an emergency safety valve rather than the primary anti-abuse
/// mechanism. Proof of work adds per-request cost; the bucket places an absolute
/// upper bound on room/network churn if that cost is bypassed. At startup it is
/// seeded from [`RateLimiter`]'s persistent timestamps so a deploy does not
/// reset the allowance.
///
/// Uses a MONOTONIC clock ([`Instant`]) rather than wall time: an NTP step
/// backwards would otherwise stall pruning and pin the bucket at full, denying
/// every Tor user until the clock caught up. [`RateLimiter`] genuinely needs
/// wall time because it persists; this does not.
pub struct AggregateBucket {
    configured_limit: usize,
    /// Lowers the limit while it is active.
    ban_wave: Option<Arc<BanWave>>,
    window: StdDuration,
    hits: Mutex<VecDeque<Instant>>,
}

impl AggregateBucket {
    #[cfg(test)]
    pub fn new(limit: usize, window_minutes: i64) -> Self {
        Self {
            configured_limit: limit,
            ban_wave: None,
            window: StdDuration::from_secs((window_minutes.max(0) as u64) * 60),
            hits: Mutex::new(VecDeque::new()),
        }
    }

    pub fn new_seeded(
        limit: usize,
        window_minutes: i64,
        ages: impl IntoIterator<Item = StdDuration>,
    ) -> Self {
        let window = StdDuration::from_secs((window_minutes.max(0) as u64) * 60);
        let now = Instant::now();
        let mut hits: Vec<_> = ages
            .into_iter()
            .filter(|age| *age < window)
            .map(|age| now.checked_sub(age).unwrap_or(now))
            .collect();
        hits.sort_unstable();
        Self {
            configured_limit: limit,
            ban_wave: None,
            window,
            hits: Mutex::new(hits.into()),
        }
    }

    pub fn with_ban_wave(mut self, ban_wave: Arc<BanWave>) -> Self {
        self.ban_wave = Some(ban_wave);
        self
    }

    /// A limit of 0 disables the ceiling entirely (runtime off-switch), except
    /// during a ban wave.
    pub fn is_disabled(&self) -> bool {
        self.limit() == 0
    }

    /// The limit in force now.
    pub fn limit(&self) -> usize {
        if !self.ban_wave.as_ref().is_some_and(|wave| wave.is_active()) {
            self.configured_limit
        } else if self.configured_limit == 0 {
            WAVE_INVITES_PER_HOUR
        } else {
            self.configured_limit.min(WAVE_INVITES_PER_HOUR)
        }
    }

    /// Drop hits that have aged out of the window.
    ///
    /// `hits` is append-only with the clock sampled UNDER the lock, so it is
    /// sorted ascending and the front is always the oldest.
    fn prune(&self, hits: &mut VecDeque<Instant>, now: Instant) {
        while let Some(front) = hits.front() {
            if now.duration_since(*front) >= self.window {
                hits.pop_front();
            } else {
                break;
            }
        }
    }

    /// Atomically take a slot if one is free.
    ///
    /// This is the ADMISSION AUTHORITY -- check and record happen under a
    /// single lock acquisition, so the ceiling holds no matter how many
    /// requests race, and stays correct if an `.await` is ever introduced
    /// between the pre-check and here. Returns false when the window is full.
    pub fn try_acquire(&self) -> bool {
        let limit = self.limit();
        if limit == 0 {
            return true;
        }
        let now = Instant::now();
        match self.hits.lock() {
            Ok(mut hits) => {
                self.prune(&mut hits, now);
                if hits.len() < limit {
                    hits.push_back(now);
                    true
                } else {
                    false
                }
            }
            // This is the final safety valve; fail closed if its state becomes
            // unreliable rather than silently allowing unlimited issuance.
            Err(_) => false,
        }
    }

    /// Give back a slot taken by [`Self::try_acquire`] for a request that was
    /// not ultimately served.
    ///
    /// Removes the newest entry rather than the specific one acquired. Since
    /// every entry in flight is within microseconds of the others and only the
    /// COUNT is meaningful, that is equivalent, and it avoids handing out
    /// tokens just to identify which entry to drop.
    pub fn release(&self) {
        if self.is_disabled() {
            return;
        }
        if let Ok(mut hits) = self.hits.lock() {
            hits.pop_back();
        }
    }

    /// Cheap non-consuming pre-check.
    ///
    /// Used only to reject early WITHOUT spending the requester's per-IP
    /// allowance. It is advisory: [`Self::try_acquire`] is what actually
    /// enforces the ceiling.
    pub fn has_capacity(&self) -> bool {
        let limit = self.limit();
        if limit == 0 {
            return true;
        }
        let now = Instant::now();
        match self.hits.lock() {
            Ok(mut hits) => {
                self.prune(&mut hits, now);
                hits.len() < limit
            }
            Err(_) => false,
        }
    }

    /// Seconds until the window has room again, or `None` if it has room now.
    pub fn retry_after_seconds(&self) -> Option<i64> {
        let limit = self.limit();
        if limit == 0 {
            return None;
        }
        let now = Instant::now();
        let mut hits = self.hits.lock().ok()?;
        self.prune(&mut hits, now);
        // Not always the oldest hit: a ban wave can lower the limit below the
        // number of invites already issued.
        let frees_a_slot = hits.len().checked_sub(limit)?;
        hits.get(frees_a_slot).map(|hit| {
            let elapsed = now.duration_since(*hit);
            self.window.saturating_sub(elapsed).as_secs() as i64
        })
    }

    /// Current occupancy (for logging / diagnostics).
    pub fn current(&self) -> usize {
        let now = Instant::now();
        match self.hits.lock() {
            Ok(mut hits) => {
                self.prune(&mut hits, now);
                hits.len()
            }
            Err(_) => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tempfile::tempdir;

    #[test]
    fn aggregate_bucket_admits_up_to_limit_then_refuses() {
        let bucket = AggregateBucket::new(3, 60);
        for i in 1..=3 {
            assert!(bucket.try_acquire(), "hit {i} should be admitted");
        }
        assert!(!bucket.try_acquire(), "4th hit must be refused");
        assert_eq!(bucket.current(), 3);
        assert!(bucket.retry_after_seconds().is_some());
    }

    /// The whole point: many distinct identities share ONE budget, so rotating
    /// between them gains nothing. (Identity-blindness is what makes this true;
    /// the end-to-end proof across real rotating IPs lives in the handler tests
    /// in `routes.rs`, since the bucket itself has no concept of an IP.)
    #[test]
    fn aggregate_bucket_is_not_per_identity() {
        let bucket = AggregateBucket::new(2, 60);
        assert!(bucket.try_acquire()); // exit A
        assert!(bucket.try_acquire()); // exit B
        assert!(
            !bucket.try_acquire(),
            "a third distinct exit must NOT get its own allowance"
        );
    }

    /// `try_acquire` must be the atomic admission authority: N threads racing
    /// must never admit more than `limit` in total.
    #[test]
    fn aggregate_bucket_try_acquire_is_atomic_under_contention() {
        use std::sync::Arc;
        const LIMIT: usize = 25;
        const THREADS: usize = 16;
        const PER_THREAD: usize = 20;

        let bucket = Arc::new(AggregateBucket::new(LIMIT, 60));
        let mut handles = Vec::new();
        for _ in 0..THREADS {
            let b = Arc::clone(&bucket);
            handles.push(std::thread::spawn(move || {
                (0..PER_THREAD).filter(|_| b.try_acquire()).count()
            }));
        }
        let admitted: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();
        assert_eq!(
            admitted,
            LIMIT,
            "exactly {LIMIT} of {} racing attempts may be admitted",
            THREADS * PER_THREAD
        );
        assert_eq!(bucket.current(), LIMIT);
    }

    #[test]
    fn aggregate_bucket_release_returns_a_slot() {
        let bucket = AggregateBucket::new(1, 60);
        assert!(bucket.try_acquire());
        assert!(!bucket.try_acquire(), "bucket is full");
        bucket.release();
        assert_eq!(bucket.current(), 0);
        assert!(bucket.try_acquire(), "released slot must be reusable");
    }

    #[test]
    fn a_ban_wave_lowers_the_limit_and_tells_when_a_slot_frees_up() {
        let dir = tempfile::tempdir().unwrap();
        let wave = Arc::new(BanWave::new(dir.path()));
        // 40 invites in the last hour, one a minute.
        let ages = (1..=40).map(|minute| StdDuration::from_secs(minute * 60));
        let bucket = AggregateBucket::new_seeded(1000, 60, ages).with_ban_wave(Arc::clone(&wave));
        assert!(bucket.has_capacity());
        assert_eq!(bucket.retry_after_seconds(), None);

        let now = Utc::now().timestamp() as u64;
        wave.update(vec![now; 5], now).unwrap();
        assert_eq!(bucket.limit(), 30);
        assert!(!bucket.has_capacity());
        assert!(!bucket.try_acquire());
        // There are 29 left once the invite from 30 minutes ago is an hour old.
        let retry_after = bucket.retry_after_seconds().unwrap();
        assert!((1790..=1800).contains(&retry_after), "{retry_after}");

        let low = AggregateBucket::new(3, 60).with_ban_wave(wave);
        assert_eq!(low.limit(), 3);
    }

    /// A limit of 0 is the runtime off-switch: nothing is ever refused.
    #[test]
    fn aggregate_bucket_zero_limit_disables_the_ceiling() {
        let bucket = AggregateBucket::new(0, 60);
        assert!(bucket.is_disabled());
        for _ in 0..1000 {
            assert!(bucket.try_acquire(), "a disabled ceiling never refuses");
        }
        assert!(bucket.has_capacity());
        assert!(bucket.retry_after_seconds().is_none());
    }

    /// Sizing pin: the user-reported organic rate is 30-60/hour. The emergency
    /// ceiling must leave several times that much headroom while still placing
    /// a finite bound on a bypass of the primary controls.
    #[test]
    #[allow(clippy::assertions_on_constants)] // deliberate: this pins the constants
    fn global_ceiling_leaves_headroom_for_organic_traffic() {
        const REPORTED_ORGANIC_HIGH: usize = 60;
        assert!(
            DEFAULT_GLOBAL_INVITES_PER_HOUR >= 3 * REPORTED_ORGANIC_HIGH,
            "ceiling {DEFAULT_GLOBAL_INVITES_PER_HOUR} needs at least 3x headroom over \
             the reported organic high of {REPORTED_ORGANIC_HIGH}/h"
        );
        assert!(
            DEFAULT_GLOBAL_INVITES_PER_HOUR <= 250,
            "ceiling {DEFAULT_GLOBAL_INVITES_PER_HOUR} is too high to be a useful safety valve"
        );
    }

    #[test]
    fn seeded_bucket_preserves_recent_usage() {
        let bucket = AggregateBucket::new_seeded(
            3,
            60,
            [StdDuration::from_secs(60), StdDuration::from_secs(61 * 60)],
        );
        assert_eq!(bucket.current(), 1, "expired seed must be discarded");
        assert!(bucket.try_acquire());
        assert!(bucket.try_acquire());
        assert!(!bucket.try_acquire());
    }

    #[test]
    fn aggregate_bucket_expires_old_hits_individually() {
        let bucket = AggregateBucket::new(2, 60);
        {
            let mut hits = bucket.hits.lock().unwrap();
            // One aged out, one still inside the window.
            hits.push_back(Instant::now() - StdDuration::from_secs(61 * 60));
            hits.push_back(Instant::now() - StdDuration::from_secs(30 * 60));
        }
        assert_eq!(bucket.current(), 1, "only the expired hit is pruned");
        assert!(bucket.try_acquire(), "the freed slot is reusable");
        assert!(!bucket.try_acquire(), "and only one slot freed");
    }

    /// `retry_after_seconds` must reflect the OLDEST hit's expiry, not the
    /// newest. Reading `back()` instead of `front()` passes a naive test.
    #[test]
    fn retry_after_reflects_oldest_hit() {
        let bucket = AggregateBucket::new(2, 60);
        {
            let mut hits = bucket.hits.lock().unwrap();
            hits.push_back(Instant::now() - StdDuration::from_secs(59 * 60)); // frees in ~60s
            hits.push_back(Instant::now() - StdDuration::from_secs(60)); // frees in ~59min
        }
        let retry = bucket.retry_after_seconds().expect("bucket is full");
        assert!(
            (30..=120).contains(&retry),
            "expected ~60s from the OLDEST hit, got {retry}s (reading back() not front()?)"
        );
    }

    #[test]
    fn test_rate_limiter_allows_first_request() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let limiter = RateLimiter::new(path, 24);

        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1));
        assert!(limiter.check_and_record(ip).unwrap());
    }

    /// Pins the DEFAULT anti-spam limit at exactly 4 invites / IP / window. The
    /// deployed value can differ: see `INVITES_PER_IP_PER_DAY` and the startup
    /// log.
    ///
    /// The other tests are parameterized on `MAX_INVITES_PER_WINDOW`, so they
    /// pass at any value and would NOT catch an accidental bump of the
    /// constant. This one hardcodes the intended value: the 5th invite from the
    /// same IP inside the window must be rejected.
    #[test]
    fn test_rate_limiter_enforces_four_per_window() {
        assert_eq!(
            MAX_INVITES_PER_WINDOW, 4,
            "default invite anti-spam limit must stay at 4/IP/window; raising it re-opens bulk account creation"
        );

        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let limiter = RateLimiter::new(path, 24);

        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
        for i in 1..=4 {
            assert!(
                limiter.check_and_record(ip).unwrap(),
                "invite {i} of 4 should be allowed"
            );
        }
        assert!(
            !limiter.check_and_record(ip).unwrap(),
            "5th invite in window must be rejected"
        );
    }

    #[test]
    fn configured_limit_replaces_the_default_allowance() {
        let dir = tempdir().unwrap();
        let limiter =
            RateLimiter::new(dir.path().join("rate_limits.json"), 24).with_max_per_window(6);
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8));

        for i in 1..=6 {
            assert!(
                limiter.check_and_record(ip).unwrap(),
                "invite {i} of 6 should be allowed"
            );
        }
        assert!(
            !limiter.check_and_record(ip).unwrap(),
            "7th invite in window must be rejected"
        );
    }

    /// Store one IP's invites, given as hours before now.
    fn write_invites(path: &std::path::Path, ip: IpAddr, hours_ago: &[i64]) {
        let now = Utc::now();
        let timestamps = hours_ago
            .iter()
            .map(|h| (now - Duration::hours(*h)).to_rfc3339())
            .collect();
        let data = RateLimitData {
            invites: HashMap::from([(rate_limit_key(ip), timestamps)]),
        };
        fs::write(path, serde_json::to_string(&data).unwrap()).unwrap();
    }

    /// Lowering the limit after a raise leaves IPs holding more than the new
    /// limit. They can ask again once enough entries have expired, not when
    /// the oldest one does.
    #[test]
    fn retry_after_counts_down_to_below_the_limit_when_over_it() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9));
        write_invites(&path, ip, &[23, 20, 10, 5, 1, 0]);

        let retry = RateLimiter::new(path, 24)
            .with_max_per_window(4)
            .get_retry_after(ip)
            .unwrap()
            .expect("an IP over the limit must have a retry time");

        // Six held and a limit of 4: the third oldest (10h ago) has to expire,
        // which is 14h away. The oldest alone would say 1h.
        let hour = Duration::hours(1).num_seconds();
        assert!(
            retry > 13 * hour && retry <= 14 * hour,
            "expected about 14h, got {retry}s"
        );
    }

    /// The retry time above is only honest if admission agrees: the request
    /// is refused until the third oldest entry has aged out, and not after.
    #[test]
    fn admission_reopens_when_the_retry_time_says_it_does() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10));
        let limiter = RateLimiter::new(path.clone(), 24).with_max_per_window(4);

        write_invites(&path, ip, &[23, 20, 10, 5, 1, 0]);
        assert!(!limiter.check_and_record(ip).unwrap(), "six held");

        write_invites(&path, ip, &[25, 25, 10, 5, 1, 0]);
        assert!(
            !limiter.check_and_record(ip).unwrap(),
            "four still held after the two oldest aged out"
        );

        write_invites(&path, ip, &[25, 25, 25, 5, 1, 0]);
        assert!(
            limiter.check_and_record(ip).unwrap(),
            "three held after the three oldest aged out"
        );
    }

    #[test]
    fn zero_limit_is_treated_as_one() {
        let dir = tempdir().unwrap();
        let limiter =
            RateLimiter::new(dir.path().join("rate_limits.json"), 24).with_max_per_window(0);
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 11));

        assert_eq!(limiter.max_per_window(), 1);
        assert!(limiter.check_and_record(ip).unwrap());
        assert!(!limiter.check_and_record(ip).unwrap());
        assert!(limiter.get_retry_after(ip).unwrap().is_some());
    }

    #[test]
    fn save_leaves_no_temporary_file_behind() {
        let dir = tempdir().unwrap();
        let limiter = RateLimiter::new(dir.path().join("rate_limits.json"), 24);

        limiter
            .check_and_record(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 12)))
            .unwrap();

        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["rate_limits.json"]);
    }

    /// A write that fails part way must not touch the live file. The directory
    /// in the temporary file's place makes the write fail; writing the live
    /// file directly would succeed and this would not see an error.
    #[test]
    fn failed_save_leaves_the_existing_file_whole() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 13));
        let limiter = RateLimiter::new(path.clone(), 24);
        assert!(limiter.check_and_record(ip).unwrap());
        let before = fs::read_to_string(&path).unwrap();

        fs::create_dir(dir.path().join("rate_limits.json.tmp")).unwrap();

        assert!(limiter.check_and_record(ip).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn test_rate_limiter_allows_up_to_max_requests() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let limiter = RateLimiter::new(path, 24);

        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1));

        // Should allow MAX_INVITES_PER_WINDOW requests
        for i in 0..MAX_INVITES_PER_WINDOW {
            assert!(
                limiter.check_and_record(ip).unwrap(),
                "Request {} should be allowed",
                i + 1
            );
        }

        // Next request should be blocked
        assert!(
            !limiter.check_and_record(ip).unwrap(),
            "Request {} should be blocked",
            MAX_INVITES_PER_WINDOW + 1
        );
    }

    #[test]
    fn test_rate_limiter_different_ips() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let limiter = RateLimiter::new(path, 24);

        let ip1 = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1));
        let ip2 = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2));

        // Both IPs should be able to use their full quota
        for _ in 0..MAX_INVITES_PER_WINDOW {
            assert!(limiter.check_and_record(ip1).unwrap());
            assert!(limiter.check_and_record(ip2).unwrap());
        }

        // Both should now be blocked
        assert!(!limiter.check_and_record(ip1).unwrap());
        assert!(!limiter.check_and_record(ip2).unwrap());
    }

    #[test]
    fn test_get_retry_after() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let limiter = RateLimiter::new(path, 24);

        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1));

        // Before any request, no retry needed
        assert!(limiter.get_retry_after(ip).unwrap().is_none());

        // After using quota, no retry yet (still have remaining)
        limiter.check_and_record(ip).unwrap();
        assert!(limiter.get_retry_after(ip).unwrap().is_none());

        // Use up remaining quota
        for _ in 1..MAX_INVITES_PER_WINDOW {
            limiter.check_and_record(ip).unwrap();
        }

        // Now should have retry time
        let retry = limiter.get_retry_after(ip).unwrap();
        assert!(retry.is_some());
        assert!(retry.unwrap() > 0);
    }

    fn v6(s: &str) -> IpAddr {
        IpAddr::V6(s.parse::<Ipv6Addr>().unwrap())
    }

    #[test]
    fn ipv6_addresses_in_one_slash_64_share_a_limit() {
        let dir = tempdir().unwrap();
        let limiter = RateLimiter::new(dir.path().join("rate_limits.json"), 24);

        for i in 0..MAX_INVITES_PER_WINDOW {
            let ip = v6(&format!("2001:db8:1:2::{:x}", i + 1));
            assert!(limiter.check_and_record(ip).unwrap(), "request {i}");
        }
        // A new address on the same /64, never seen before, is over the limit.
        let sibling = v6("2001:db8:1:2:aaaa:bbbb:cccc:dddd");
        assert!(!limiter.check_and_record(sibling).unwrap());
        assert!(limiter.get_retry_after(sibling).unwrap().is_some());
    }

    #[test]
    fn ipv6_addresses_in_different_slash_64s_have_separate_limits() {
        let dir = tempdir().unwrap();
        let limiter = RateLimiter::new(dir.path().join("rate_limits.json"), 24);

        for _ in 0..MAX_INVITES_PER_WINDOW {
            assert!(limiter.check_and_record(v6("2001:db8:1:2::1")).unwrap());
        }
        assert!(!limiter.check_and_record(v6("2001:db8:1:2::1")).unwrap());

        // Adjacent /64 (differs in the last bit of the prefix) and a different
        // /32 are both untouched.
        assert!(limiter.check_and_record(v6("2001:db8:1:3::1")).unwrap());
        assert!(limiter.check_and_record(v6("2001:db9:1:2::1")).unwrap());
    }

    #[test]
    fn ipv4_key_is_the_plain_address_string() {
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));
        assert_eq!(rate_limit_key(ip), "203.0.113.7");
        // An IPv4-mapped IPv6 address (dual-stack listener) is keyed as the
        // IPv4 address, not folded into one shared /64 with every other
        // mapped address.
        assert_eq!(rate_limit_key(v6("::ffff:203.0.113.7")), "203.0.113.7");
        assert_ne!(
            rate_limit_key(v6("::ffff:203.0.113.7")),
            rate_limit_key(v6("::ffff:203.0.113.8"))
        );
    }

    #[test]
    fn ipv6_key_is_the_slash_64_network_address() {
        assert_eq!(
            rate_limit_key(v6("2001:db8:1:2:aaaa:bbbb:cccc:dddd")),
            "2001:db8:1:2::"
        );
        // The key stays parseable as an address for `recent_events`.
        assert!(rate_limit_key(v6("2001:db8:1:2::9"))
            .parse::<IpAddr>()
            .is_ok());
    }

    #[test]
    fn persisted_file_round_trips_with_ipv4_and_ipv6_keys() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let v4 = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 20));
        let v6_ip = v6("2001:db8:5:6::77");

        let first = RateLimiter::new(path.clone(), 24);
        assert!(first.check_and_record(v4).unwrap());
        assert!(first.check_and_record(v6_ip).unwrap());

        let stored: RateLimitData =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let mut keys: Vec<_> = stored.invites.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["2001:db8:5:6::", "203.0.113.20"]);

        // A fresh limiter (a restart) reads the same file and keeps counting.
        let second = RateLimiter::new(path, 24).with_max_per_window(2);
        assert!(second.check_and_record(v4).unwrap());
        assert!(!second.check_and_record(v4).unwrap());
        assert!(second.check_and_record(v6("2001:db8:5:6::78")).unwrap());
        assert!(!second.check_and_record(v6("2001:db8:5:6::79")).unwrap());

        let events = second.recent_events(60).unwrap();
        assert_eq!(events.len(), 4);
        assert!(events.iter().any(|(ip, _)| *ip == v6("2001:db8:5:6::")));
    }

    #[test]
    fn legacy_ipv6_keys_are_not_merged_and_expire_in_their_window() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let legacy = "2001:db8:7:8::10";
        let prefix = "2001:db8:7:8::";
        let now = Utc::now();
        let stamps = |hours_ago: i64| -> Vec<String> {
            (0..MAX_INVITES_PER_WINDOW)
                .map(|_| (now - Duration::hours(hours_ago)).to_rfc3339())
                .collect()
        };
        let write = |legacy_hours_ago: i64, extra: Option<(String, Vec<String>)>| {
            let mut invites = HashMap::from([(legacy.to_string(), stamps(legacy_hours_ago))]);
            invites.extend(extra);
            let data = RateLimitData { invites };
            fs::write(&path, serde_json::to_string(&data).unwrap()).unwrap();
        };
        let read = || -> RateLimitData {
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap()
        };

        // A file written before prefix keying: a full-address key at the
        // limit, still inside its window.
        write(1, None);
        let limiter = RateLimiter::new(path.clone(), 24);

        // A different address in the same /64 starts with a fresh allowance.
        assert!(limiter
            .get_retry_after(v6("2001:db8:7:8::1"))
            .unwrap()
            .is_none());
        assert!(limiter.check_and_record(v6("2001:db8:7:8::1")).unwrap());
        let stored = read();
        assert_eq!(stored.invites[prefix].len(), 1);
        // The legacy key is untouched while it is inside its window.
        assert_eq!(stored.invites[legacy].len(), MAX_INVITES_PER_WINDOW);

        // Once the legacy entries are older than the window, the next write
        // removes that key and keeps the prefix key.
        write(25, Some((prefix.to_string(), stamps(0)[..1].to_vec())));
        assert!(limiter.check_and_record(v6("2001:db8:7:8::2")).unwrap());
        let stored = read();
        assert!(!stored.invites.contains_key(legacy));
        assert_eq!(stored.invites[prefix].len(), 2);
    }

    #[test]
    fn recent_events_returns_legacy_and_prefix_keys_once_each() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rate_limits.json");
        let legacy = "2001:db8:7:8::10";
        let now = Utc::now();
        let data = RateLimitData {
            invites: HashMap::from([(
                legacy.to_string(),
                vec![(now - Duration::minutes(5)).to_rfc3339()],
            )]),
        };
        fs::write(&path, serde_json::to_string(&data).unwrap()).unwrap();

        let limiter = RateLimiter::new(path, 24);
        assert!(limiter.check_and_record(v6("2001:db8:7:8::1")).unwrap());

        let events = limiter.recent_events(60).unwrap();
        assert_eq!(events.len(), 2, "one event per stored entry: {events:?}");
        let count = |addr: &str| events.iter().filter(|(ip, _)| *ip == v6(addr)).count();
        assert_eq!(count(legacy), 1);
        assert_eq!(count("2001:db8:7:8::"), 1);
    }

    #[test]
    fn ipv4_mapped_ipv6_and_plain_ipv4_share_one_limit() {
        let dir = tempdir().unwrap();
        let limiter = RateLimiter::new(dir.path().join("rate_limits.json"), 24);
        let plain = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 30));
        let mapped = v6("::ffff:203.0.113.30");

        for i in 0..MAX_INVITES_PER_WINDOW {
            let ip = if i % 2 == 0 { plain } else { mapped };
            assert!(limiter.check_and_record(ip).unwrap(), "request {i}");
        }
        assert!(!limiter.check_and_record(plain).unwrap());
        assert!(!limiter.check_and_record(mapped).unwrap());
    }
}
