//! Addresses that may not request invites, and the watcher that adds to them.
//!
//! An address is added when an account it requested an invite for is banned from
//! the room and that makes at least [`BANS_TO_BLOCK`] banned accounts for it.
//! Three text files in one directory hold all the state. Each is read when it
//! is needed, so all three can be edited while the service runs:
//!
//! - `invite_blocklist.txt`: the addresses refused, one per line, `#` comments.
//! - `invite_members.txt`: `<member id> <address>` for every invite issued.
//! - `banned_invites.txt`: the same, for every banned account already counted.
//!   The room keeps a limited number of bans and drops the oldest, so counts
//!   come from here and never fall when a ban leaves the room's list.
//!
//! A ban is acted on once, when it is first counted. An address removed from
//! the blocklist by hand therefore stays off it until another of its accounts
//! is banned.

use log::{error, info, warn};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{fs, io};

use crate::rate_limit::rate_limit_key;

/// Banned accounts that put an address on the blocklist.
const BANS_TO_BLOCK: usize = 2;

/// 2027-01-01 11:30 US Central, when this rule was adopted. Bans up to then are
/// counted, but only a later one can add an address.
const RULE_START_SECS: u64 = 1_798_824_600;

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const RIVERCTL_TIMEOUT: Duration = Duration::from_secs(30);

/// One entry of `riverctl -f json debug bans`.
#[derive(Deserialize, Debug, Clone)]
pub struct Ban {
    banned_user_id: String,
    banned_at_secs: u64,
    enforcement: String,
}

impl Ban {
    /// Any member can store a ban of any account in the room state. Only those
    /// made with authority over the account are enforced, so counting the rest
    /// would let a member get other people's addresses blocked.
    fn is_enforced(&self) -> bool {
        self.enforcement == "enforcing"
    }
}

/// The blocklist as last read.
#[derive(Default)]
struct Loaded {
    text: String,
    keys: HashSet<String>,
}

pub struct InviteBlocklist {
    blocklist_path: PathBuf,
    members_path: PathBuf,
    banned_path: PathBuf,
    riverctl_dir: PathBuf,
    loaded: Mutex<Loaded>,
}

impl InviteBlocklist {
    pub fn new(dir: &Path) -> Self {
        Self {
            blocklist_path: dir.join("invite_blocklist.txt"),
            members_path: dir.join("invite_members.txt"),
            banned_path: dir.join("banned_invites.txt"),
            riverctl_dir: dir.join("riverctl"),
            loaded: Mutex::default(),
        }
    }

    /// Whether `ip` is on the blocklist. IPv6 addresses match by /64, as in the
    /// rate limiter.
    pub fn is_blocked(&self, ip: IpAddr) -> bool {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        self.reload(&mut loaded);
        loaded.keys.contains(&rate_limit_key(ip))
    }

    /// Read the file again. If that fails, or the file is gone (some editors
    /// move it aside while saving), the last list read stays in force.
    fn reload(&self, loaded: &mut Loaded) {
        let text = match fs::read_to_string(&self.blocklist_path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound && loaded.keys.is_empty() => return,
            Err(e) => {
                error!(
                    "Cannot read {}: {e}; still blocking the {} address(es) last read",
                    self.blocklist_path.display(),
                    loaded.keys.len()
                );
                return;
            }
        };
        if text == loaded.text {
            return;
        }
        loaded.keys.clear();
        for (index, line) in text.lines().enumerate() {
            let entry = line.split('#').next().unwrap_or_default().trim();
            if entry.is_empty() {
                continue;
            }
            match entry.parse() {
                Ok(ip) => {
                    loaded.keys.insert(rate_limit_key(ip));
                }
                Err(_) => error!(
                    "{} line {} is not an IP address and blocks nothing",
                    self.blocklist_path.display(),
                    index + 1
                ),
            }
        }
        info!("Invite blocklist: {} address(es)", loaded.keys.len());
        loaded.text = text;
    }

    /// Remember which address an invite went to.
    pub fn record_invite(&self, member_id: &str, ip: IpAddr) -> io::Result<()> {
        append(
            &self.members_path,
            &format!("{member_id} {}\n", rate_limit_key(ip)),
        )
    }

    /// Count bans not counted before, and block the addresses they bring to
    /// [`BANS_TO_BLOCK`].
    fn apply_bans(&self, mut bans: Vec<Ban>) -> io::Result<()> {
        let members = read_members(&self.members_path)?;
        let counted = read_members(&self.banned_path)?;
        let mut banned: HashMap<&str, Vec<&str>> = HashMap::new();
        for (id, key) in &counted {
            banned.entry(key).or_default().push(id);
        }

        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        self.reload(&mut loaded);

        // Two moderators can ban one account: the first ban is the one counted.
        bans.sort_by_key(|ban| ban.banned_at_secs);
        let mut seen = HashSet::new();
        let mut additions: HashMap<&str, String> = HashMap::new();
        let mut newly_counted = String::new();
        for ban in bans.iter().filter(|ban| ban.is_enforced()) {
            let id = ban.banned_user_id.as_str();
            let Some(key) = members.get(id) else {
                continue;
            };
            if counted.contains_key(id) || !seen.insert(id) {
                continue;
            }
            let ids = banned.entry(key).or_default();
            ids.push(id);
            newly_counted.push_str(&format!("{id} {key}\n"));
            if ban.banned_at_secs > RULE_START_SECS
                && ids.len() >= BANS_TO_BLOCK
                && !loaded.keys.contains(key)
            {
                let ids = ids.join(" ");
                warn!("Blocking {key} from invites: banned accounts {ids}");
                additions.insert(key, format!("{key} # banned accounts: {ids}\n"));
            }
        }

        // The blocklist first: if this stops in between, the bans are still
        // uncounted and the next pass tries again.
        if !additions.is_empty() {
            let mut text: String = additions.into_values().collect();
            if !loaded.text.is_empty() && !loaded.text.ends_with('\n') {
                text.insert(0, '\n');
            }
            append(&self.blocklist_path, &text)?;
        }
        if !newly_counted.is_empty() {
            append(&self.banned_path, &newly_counted)?;
        }
        Ok(())
    }
}

fn append(path: &Path, text: &str) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Read `<member id> <address>` lines as member id to rate-limit key. Other
/// lines are skipped. A missing file is empty.
fn read_members(path: &Path) -> io::Result<HashMap<String, String>> {
    let text = match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(HashMap::new()),
        result => result?,
    };
    Ok(text
        .lines()
        .filter_map(|line| {
            let (id, ip) = line.split_once(' ')?;
            Some((id.to_string(), rate_limit_key(ip.trim().parse().ok()?)))
        })
        .collect())
}

async fn fetch_bans(riverctl: &Path, config_dir: &Path, room: &str) -> Result<Vec<Ban>, String> {
    let output = tokio::process::Command::new(riverctl)
        .args(["-f", "json", "--config-dir"])
        .arg(config_dir)
        .args(["debug", "bans", room])
        .env("RIVERCTL_NO_VERSION_CHECK", "1")
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(RIVERCTL_TIMEOUT, output)
        .await
        .map_err(|_| format!("no answer in {RIVERCTL_TIMEOUT:?}"))?
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{}: {}", output.status, stderr.trim()));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("unexpected output: {e}"))
}

/// Check the room's bans now and then every [`POLL_INTERVAL`]. A failed check is
/// logged and made up for by the next one that works.
pub fn spawn_ban_watcher(blocklist: Arc<InviteBlocklist>, riverctl: PathBuf, room: String) {
    tokio::spawn(async move {
        loop {
            match fetch_bans(&riverctl, &blocklist.riverctl_dir, &room).await {
                Ok(bans) => {
                    let blocklist = Arc::clone(&blocklist);
                    let applied =
                        tokio::task::spawn_blocking(move || blocklist.apply_bans(bans)).await;
                    match applied {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => error!("Could not update the invite blocklist: {e}"),
                        Err(e) => error!("Updating the invite blocklist panicked: {e}"),
                    }
                }
                Err(e) => warn!(
                    "Could not read the room's bans with {}: {e}",
                    riverctl.display()
                ),
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const OLD: u64 = RULE_START_SECS;
    const NEW: u64 = RULE_START_SECS + 1;

    fn ban(id: &str, banned_at_secs: u64) -> Ban {
        Ban {
            banned_user_id: id.to_string(),
            banned_at_secs,
            enforcement: "enforcing".to_string(),
        }
    }

    fn ip(ip: &str) -> IpAddr {
        ip.parse().unwrap()
    }

    /// Accounts A1 to A4 came from 203.0.113.1, and B1 from 203.0.113.2.
    fn setup() -> (TempDir, InviteBlocklist) {
        let dir = tempfile::tempdir().unwrap();
        let list = InviteBlocklist::new(dir.path());
        for id in ["A1", "A2", "A3", "A4"] {
            list.record_invite(id, ip("203.0.113.1")).unwrap();
        }
        list.record_invite("B1", ip("203.0.113.2")).unwrap();
        (dir, list)
    }

    #[test]
    fn second_banned_account_blocks_only_its_address() {
        let (_dir, list) = setup();
        list.apply_bans(vec![ban("A1", NEW), ban("B1", NEW), ban("ZZ", NEW)])
            .unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        list.apply_bans(vec![ban("A2", NEW)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
        assert!(!list.is_blocked(ip("203.0.113.2")));
    }

    #[test]
    fn one_account_banned_twice_counts_once() {
        let (_dir, list) = setup();
        list.apply_bans(vec![ban("A1", NEW), ban("A1", NEW + 9)])
            .unwrap();
        list.apply_bans(vec![ban("A1", NEW + 99)]).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn old_bans_block_nobody_until_a_new_one_arrives() {
        let (_dir, list) = setup();
        let mut bans = vec![ban("A1", OLD), ban("A2", OLD - 5), ban("A3", OLD - 9)];
        list.apply_bans(bans.clone()).unwrap();
        // Another moderator bans an account that was already banned.
        bans.push(ban("A1", NEW));
        list.apply_bans(bans.clone()).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        bans.push(ban("A4", NEW));
        list.apply_bans(bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn a_new_ban_found_together_with_old_ones_blocks() {
        let (_dir, list) = setup();
        list.apply_bans(vec![ban("A2", NEW), ban("A1", OLD)])
            .unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn bans_without_authority_do_not_count() {
        let (_dir, list) = setup();
        for enforcement in ["inert", "undetermined"] {
            let mut bans = vec![ban("A1", NEW), ban("A2", NEW), ban("A3", NEW)];
            for ban in &mut bans {
                ban.enforcement = enforcement.to_string();
            }
            list.apply_bans(bans).unwrap();
        }
        list.apply_bans(vec![ban("A1", NEW)]).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn counts_outlive_a_restart_and_the_rooms_ban_list() {
        let (dir, list) = setup();
        list.apply_bans(vec![ban("A1", NEW)]).unwrap();
        let list = InviteBlocklist::new(dir.path());
        list.apply_bans(vec![]).unwrap();
        list.apply_bans(vec![ban("A2", NEW)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn hand_removal_sticks_until_another_account_is_banned() {
        let (dir, list) = setup();
        let mut bans = vec![ban("A1", NEW), ban("A2", NEW)];
        list.apply_bans(bans.clone()).unwrap();
        fs::write(dir.path().join("invite_blocklist.txt"), "").unwrap();
        list.apply_bans(bans.clone()).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        bans.push(ban("A3", NEW));
        list.apply_bans(bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn hand_edits_apply_at_once_and_match_ipv6_by_prefix() {
        let (dir, list) = setup();
        let path = dir.path().join("invite_blocklist.txt");
        fs::write(
            &path,
            "# by hand\n\n198.51.100.7 # why\nnonsense\n2001:db8:1:2::5",
        )
        .unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));
        assert!(list.is_blocked(ip("::ffff:198.51.100.7")));
        assert!(list.is_blocked(ip("2001:db8:1:2:ffff::1")));
        assert!(!list.is_blocked(ip("2001:db8:1:3::5")));

        // The unterminated last line must survive an automatic addition.
        list.apply_bans(vec![ban("A1", NEW), ban("A2", NEW)])
            .unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
        assert!(list.is_blocked(ip("2001:db8:1:2::5")));

        fs::write(&path, "203.0.113.9\n").unwrap();
        assert!(!list.is_blocked(ip("198.51.100.7")));
        assert!(list.is_blocked(ip("203.0.113.9")));
    }

    #[test]
    fn unreadable_list_keeps_the_last_good_one() {
        let (dir, list) = setup();
        let path = dir.path().join("invite_blocklist.txt");
        fs::write(&path, "198.51.100.7\n").unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));
        fs::remove_file(&path).unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));
        fs::create_dir(&path).unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));

        // An addition that cannot be written is retried, not lost.
        let bans = vec![ban("A1", NEW), ban("A2", NEW)];
        list.apply_bans(bans.clone()).unwrap_err();
        fs::remove_dir(&path).unwrap();
        list.apply_bans(bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }
}
