//! Makes invites scarcer while many new accounts are being banned.
//!
//! A wave starts when [`BANS_TO_START`] accounts less than a day old are banned
//! within [`START_WINDOW_SECS`], and lasts until [`WAVE_SECS`] after the last ban
//! of such an account. Bans of accounts whose address was already blocked are left
//! out (see [`crate::invite_blocklist`]). It is worked out again from the room's bans on every
//! check, so it survives a restart, and lifting the bans ends it.
//!
//! Two files beside the blocklist belong to it:
//!
//! - `ban_wave_ends.txt`: when the last wave ends or ended, in Unix seconds.
//! - `ban_wave_started.txt`: written once for each wave. systemd watches it and
//!   emails Ian (see README.md), because this service may not send mail.

use log::{info, warn};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, io};

use chrono::Utc;

/// Least proof-of-work difficulty during a wave.
pub const WAVE_DIFFICULTY: u8 = 22;
/// Most invites in any hour during a wave.
pub const WAVE_INVITES_PER_HOUR: usize = 30;

const BANS_TO_START: usize = 5;
const START_WINDOW_SECS: u64 = 10 * 60;
const WAVE_SECS: u64 = 60 * 60;

/// Start and end of the last wave in `bans`, the sorted times at which new
/// accounts were banned.
fn last_wave(bans: &[u64]) -> Option<(u64, u64)> {
    let mut wave: Option<(u64, u64)> = None;
    for (i, &ban) in bans.iter().enumerate() {
        match &mut wave {
            Some((_, end)) if ban < *end => *end = ban + WAVE_SECS,
            _ => {
                let nth_last = (i + 1).checked_sub(BANS_TO_START).map(|first| bans[first]);
                if nth_last.is_some_and(|first| ban - first <= START_WINDOW_SECS) {
                    wave = Some((ban, ban + WAVE_SECS));
                }
            }
        }
    }
    wave
}

pub struct BanWave {
    ends_at: AtomicU64,
    ends_path: PathBuf,
    started_path: PathBuf,
}

impl BanWave {
    pub fn new(dir: &Path) -> Self {
        let ends_path = dir.join("ban_wave_ends.txt");
        Self {
            ends_at: AtomicU64::new(read_end(&ends_path)),
            ends_path,
            started_path: dir.join("ban_wave_started.txt"),
        }
    }

    pub fn is_active(&self) -> bool {
        (Utc::now().timestamp() as u64) < self.ends_at.load(Ordering::Relaxed)
    }

    /// Take in the times at which new accounts were banned, all that are known.
    pub fn update(&self, mut bans: Vec<u64>, now: u64) -> io::Result<()> {
        // A ban dated ahead by a fast clock counts once its time comes.
        bans.retain(|ban| *ban <= now);
        bans.sort_unstable();
        let (start, end) = last_wave(&bans).unwrap_or_default();
        // Kept in memory as well, so that a disk fault neither keeps invites open
        // nor announces the same wave on every check.
        let known_end = self.ends_at.swap(end, Ordering::Relaxed);
        if end <= now && known_end <= now {
            return Ok(());
        }
        if end <= now {
            info!("The bans were lifted: invites are back to normal");
        } else if start >= known_end {
            warn!("New accounts are being banned in quick succession: tightening invites");
            fs::write(&self.started_path, format!("{start}\n"))?;
        }
        if end != known_end {
            fs::write(&self.ends_path, format!("{end}\n"))?;
        }
        Ok(())
    }
}

/// 0 if no wave has been recorded.
fn read_end(path: &Path) -> u64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000;

    #[test]
    fn five_bans_within_ten_minutes_start_a_wave() {
        let start = T + 600;
        assert_eq!(
            last_wave(&[T, T + 1, T + 2, T + 3, start]),
            Some((start, start + 3600))
        );
        assert_eq!(last_wave(&[T, T + 1, T + 2, T + 3, T + 601]), None);
        assert_eq!(last_wave(&[T, T, T, T]), None);
        assert_eq!(last_wave(&[]), None);
    }

    #[test]
    fn each_further_ban_extends_a_wave_until_an_hour_passes_without_one() {
        let mut bans = vec![T; 5];
        bans.push(T + 3599);
        bans.push(T + 7000);
        assert_eq!(last_wave(&bans), Some((T, T + 10_600)));
        // One ban after the end starts nothing.
        bans.push(T + 10_600);
        assert_eq!(last_wave(&bans), Some((T, T + 10_600)));
        // Five do.
        bans.extend([T + 10_601; 4]);
        assert_eq!(last_wave(&bans), Some((T + 10_601, T + 14_201)));
    }

    /// Whether `update` announced a wave. Clears the announcement.
    fn announced(dir: &Path) -> bool {
        fs::remove_file(dir.join("ban_wave_started.txt")).is_ok()
    }

    #[test]
    fn a_wave_is_announced_once() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut bans = vec![T; 4];
        let wave = BanWave::new(dir);
        wave.update(bans.clone(), T).unwrap();
        assert!(!announced(dir));

        bans.push(T);
        wave.update(bans.clone(), T).unwrap();
        assert!(announced(dir));

        // Not on the next check, nor when extended, nor after a restart.
        wave.update(bans.clone(), T + 60).unwrap();
        bans.push(T + 3599);
        // This check comes after the end known so far.
        wave.update(bans.clone(), T + 3660).unwrap();
        let wave = BanWave::new(dir);
        wave.update(bans.clone(), T + 3720).unwrap();
        assert!(!announced(dir));

        // The room has dropped the first bans from its list.
        bans = vec![T + 3599; 5];
        wave.update(bans.clone(), T + 3780).unwrap();
        assert!(!announced(dir));

        bans.extend([T + 9000; 5]);
        wave.update(bans, T + 9000).unwrap();
        assert!(announced(dir));
    }

    #[test]
    fn a_wave_that_is_over_is_not_announced() {
        let dir = tempfile::tempdir().unwrap();
        let wave = BanWave::new(dir.path());
        wave.update(vec![T; 5], T + 3600).unwrap();
        assert!(!announced(dir.path()));
    }

    #[test]
    fn active_through_a_restart_and_until_the_bans_are_lifted() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc::now().timestamp() as u64;
        let wave = BanWave::new(dir.path());
        assert!(!wave.is_active());
        wave.update(vec![now + 60; 5], now).unwrap();
        assert!(!wave.is_active(), "bans dated ahead must wait");
        wave.update(vec![now; 5], now).unwrap();
        assert!(wave.is_active());
        let wave = BanWave::new(dir.path());
        assert!(wave.is_active());
        wave.update(vec![], now).unwrap();
        assert!(!wave.is_active());
    }

    #[test]
    fn a_wave_after_lifted_bans_is_announced() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc::now().timestamp() as u64;
        let wave = BanWave::new(dir.path());
        wave.update(vec![now - 60; 5], now).unwrap();
        assert!(announced(dir.path()));
        wave.update(vec![], now).unwrap();
        let wave = BanWave::new(dir.path());
        assert!(!wave.is_active(), "a restart must not bring it back");
        wave.update(vec![now; 5], now).unwrap();
        assert!(announced(dir.path()));
    }

    #[test]
    fn an_end_that_cannot_be_saved_does_not_repeat_the_announcement() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("ban_wave_ends.txt")).unwrap();
        let wave = BanWave::new(dir.path());
        wave.update(vec![T; 5], T).unwrap_err();
        assert!(announced(dir.path()));
        wave.update(vec![T; 5], T + 60).unwrap();
        assert!(!announced(dir.path()));
    }

    #[test]
    fn tightens_even_if_nothing_can_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let now = Utc::now().timestamp() as u64;
        let wave = BanWave::new(&dir.path().join("missing"));
        wave.update(vec![now; 5], now).unwrap_err();
        assert!(wave.is_active());
    }
}
