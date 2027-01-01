//! Addresses that may not request invites, and the watcher that adds to them.
//!
//! An address is added when an account it requested an invite for is banned from
//! the room and that makes at least [`BANS_TO_BLOCK`] banned accounts for it.
//! Three text files in one directory hold all the state. Each is read when it
//! is needed, so all three can be edited while the service runs:
//!
//! - `invite_blocklist.txt`: the addresses refused, one per line, `#` comments.
//! - `invite_members.txt`: `<member id> <address> <Unix seconds>` for every
//!   invite issued. Older lines have no time.
//! - `banned_invites.txt`: id and address of every banned account already counted.
//!   The room keeps a limited number of bans and drops the oldest, so counts
//!   come from here and never fall when a ban leaves the room's list.
//!
//! A ban is acted on once, when it is first counted. An address removed from
//! the blocklist by hand therefore stays off it until another of its accounts
//! is banned.

use chrono::Utc;
use ed25519_dalek::VerifyingKey;
use log::{error, info, warn};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{fs, io};

use crate::ban_wave::BanWave;
use crate::invite::MemberId;
use crate::rate_limit::rate_limit_key;

/// Banned accounts that put an address on the blocklist.
const BANS_TO_BLOCK: usize = 2;

/// 2027-01-01 11:30 US Central, when this rule was adopted. Bans up to then are
/// counted, but only a later one can add an address.
const RULE_START_SECS: u64 = 1_798_824_600;

/// An account banned within this time of its invite is a new one.
const NEW_ACCOUNT_SECS: u64 = 24 * 60 * 60;

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const RIVERCTL_TIMEOUT: Duration = Duration::from_secs(30);

/// One entry of `riverctl -f json debug bans`.
#[derive(Deserialize, Debug, Clone)]
pub struct Ban {
    banned_user_id: String,
    banned_by_id: String,
    banned_at_secs: u64,
    enforcement: String,
}

impl Ban {
    /// Whether a moderator made this ban. `inert` covers one whose signature is
    /// not the moderator's.
    fn counts(&self, moderators: &HashSet<String>) -> bool {
        self.enforcement != "inert" && moderators.contains(&self.banned_by_id)
    }
}

/// One entry of `riverctl -f json member list`.
#[derive(Deserialize)]
struct Member {
    member_id: String,
    deputies: Vec<String>,
}

/// Who may ban the accounts gkapi invites: the room owner, the account that
/// gkapi invites as, and the moderators either has appointed (their deputies).
///
/// River's own verdict is not enough. Any member can store a ban of anyone, and
/// can make it `enforcing` for an account that has left the member list, by
/// signing a record that names them as its inviter. Counting such bans would
/// let a member get other people's addresses blocked.
fn moderators(members: Vec<Member>, owner: &str, inviter: &str) -> Result<HashSet<String>, String> {
    if !members.iter().any(|member| member.member_id == inviter) {
        return Err(format!("the inviting account {inviter} is not in the room"));
    }
    let mut ids = HashSet::from([owner.to_string(), inviter.to_string()]);
    for member in members {
        if member.member_id == owner || member.member_id == inviter {
            ids.extend(member.deputies);
        }
    }
    Ok(ids)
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

    /// Create the blocklist if there is none, so that it belongs to this service.
    /// One first created by an editor run as root could not be added to.
    fn create_file(&self) -> io::Result<()> {
        append(&self.blocklist_path, "")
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
        self.record_invite_at(member_id, ip, Utc::now().timestamp() as u64)
    }

    fn record_invite_at(&self, member_id: &str, ip: IpAddr, now: u64) -> io::Result<()> {
        append(
            &self.members_path,
            &format!("{member_id} {} {now}\n", rate_limit_key(ip)),
        )
    }

    /// When each account was banned that was banned within a day of its invite.
    /// Only invites from here are known, so accounts invited by other members do
    /// not count; tightening invites here would not slow those down either.
    fn new_account_bans(&self, bans: &[Ban], moderators: &HashSet<String>) -> io::Result<Vec<u64>> {
        let invited = read_invite_times(&self.members_path)?;
        // Two moderators can ban one account: the first ban is the one counted.
        let mut banned: HashMap<&str, u64> = HashMap::new();
        for ban in bans.iter().filter(|ban| ban.counts(moderators)) {
            let first = banned.entry(&ban.banned_user_id).or_insert(u64::MAX);
            *first = ban.banned_at_secs.min(*first);
        }
        Ok(banned
            .into_iter()
            .filter(|(id, at)| {
                invited
                    .get(*id)
                    .is_some_and(|invited| at.saturating_sub(*invited) < NEW_ACCOUNT_SECS)
            })
            .map(|(_, at)| at)
            .collect())
    }

    /// Count the moderators' bans that were not counted before, and block the
    /// addresses they bring to [`BANS_TO_BLOCK`].
    fn apply_bans(&self, mut bans: Vec<Ban>, moderators: &HashSet<String>) -> io::Result<()> {
        bans.retain(|ban| ban.counts(moderators));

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
        for ban in &bans {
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
            if !self.blocklist_path.exists() {
                // Put back the list still in force, or this would replace it.
                append(&self.blocklist_path, &loaded.text)?;
            }
            let text: String = additions.into_values().collect();
            append(&self.blocklist_path, &text)?;
        }
        if !newly_counted.is_empty() {
            append(&self.banned_path, &newly_counted)?;
        }
        Ok(())
    }
}

/// Append whole lines, first ending a last line that was left unfinished. An
/// empty `text` only creates the file.
fn append(path: &Path, text: &str) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    let mut last = *b"\n";
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
    }
    let newline = if last == *b"\n" { "" } else { "\n" };
    file.write_all(format!("{newline}{text}").as_bytes())?;
    file.sync_all()
}

/// Read `<member id> <address>` lines as member id to rate-limit key, whatever
/// follows the address. Other lines are skipped.
fn read_members(path: &Path) -> io::Result<HashMap<String, String>> {
    Ok(read_or_empty(path)?
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (id, ip) = (fields.next()?, fields.next()?);
            Some((id.to_string(), rate_limit_key(ip.parse().ok()?)))
        })
        .collect())
}

/// Read when each account was invited, from the lines that say so.
fn read_invite_times(path: &Path) -> io::Result<HashMap<String, u64>> {
    Ok(read_or_empty(path)?
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.to_string(), fields.nth(1)?.parse().ok()?))
        })
        .collect())
}

fn read_or_empty(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

async fn run_riverctl<T: DeserializeOwned>(
    riverctl: &Path,
    config_dir: &Path,
    args: [&str; 3],
) -> Result<T, String> {
    let output = tokio::process::Command::new(riverctl)
        .args(["-f", "json", "--config-dir"])
        .arg(config_dir)
        .args(args)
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
pub fn spawn_ban_watcher(
    blocklist: Arc<InviteBlocklist>,
    ban_wave: Arc<BanWave>,
    riverctl: PathBuf,
    room_owner: VerifyingKey,
    inviter: VerifyingKey,
) {
    if let Err(e) = blocklist.create_file() {
        error!(
            "Cannot write {}: {e}; no address can be added",
            blocklist.blocklist_path.display()
        );
    }
    let room = bs58::encode(room_owner.as_bytes()).into_string();
    let owner_id = MemberId::from(room_owner).short();
    let inviter_id = MemberId::from(inviter).short();
    tokio::spawn(async move {
        loop {
            let fetched = async {
                let dir = &blocklist.riverctl_dir;
                let members = run_riverctl(&riverctl, dir, ["member", "list", &room]).await?;
                let bans: Vec<Ban> = run_riverctl(&riverctl, dir, ["debug", "bans", &room]).await?;
                Ok::<_, String>((bans, moderators(members, &owner_id, &inviter_id)?))
            };
            match fetched.await {
                Ok((bans, moderators)) => {
                    let blocklist = Arc::clone(&blocklist);
                    let ban_wave = Arc::clone(&ban_wave);
                    let applied = tokio::task::spawn_blocking(move || {
                        let now = Utc::now().timestamp() as u64;
                        if let Err(e) = blocklist
                            .new_account_bans(&bans, &moderators)
                            .and_then(|bans| ban_wave.update(bans, now))
                        {
                            error!("Could not check for a wave of bans: {e}");
                        }
                        blocklist.apply_bans(bans, &moderators)
                    })
                    .await;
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
            banned_by_id: "MOD".to_string(),
            banned_at_secs,
            enforcement: "enforcing".to_string(),
        }
    }

    fn ip(ip: &str) -> IpAddr {
        ip.parse().unwrap()
    }

    fn apply(list: &InviteBlocklist, bans: Vec<Ban>) -> io::Result<()> {
        list.apply_bans(bans, &HashSet::from(["MOD".to_string()]))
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
        apply(&list, vec![ban("A1", NEW), ban("B1", NEW), ban("ZZ", NEW)]).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        apply(&list, vec![ban("A2", NEW)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
        assert!(!list.is_blocked(ip("203.0.113.2")));
    }

    #[test]
    fn one_account_banned_twice_counts_once() {
        let (_dir, list) = setup();
        apply(&list, vec![ban("A1", NEW), ban("A1", NEW + 9)]).unwrap();
        apply(&list, vec![ban("A1", NEW + 99)]).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn old_bans_block_nobody_until_a_new_one_arrives() {
        let (_dir, list) = setup();
        let mut bans = vec![ban("A1", OLD), ban("A2", OLD - 5), ban("A3", OLD - 9)];
        apply(&list, bans.clone()).unwrap();
        // Another moderator bans an account that was already banned.
        bans.push(ban("A1", NEW));
        apply(&list, bans.clone()).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        bans.push(ban("A4", NEW));
        apply(&list, bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn a_new_ban_found_together_with_old_ones_blocks() {
        let (_dir, list) = setup();
        apply(&list, vec![ban("A2", NEW), ban("A1", OLD)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn only_moderators_bans_count() {
        let (_dir, list) = setup();
        let mut bans = vec![
            ban("A1", NEW),
            ban("A2", NEW),
            ban("A3", NEW),
            ban("A4", NEW),
        ];
        // Reported as enforcing, but made by an ordinary member.
        bans[0].banned_by_id = "MEMBER".to_string();
        bans[1].banned_by_id = "MEMBER".to_string();
        // In a moderator's name, but not signed by them.
        bans[2].enforcement = "inert".to_string();
        bans[3].enforcement = "inert".to_string();
        apply(&list, bans).unwrap();
        apply(&list, vec![ban("A1", NEW)]).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
    }

    /// River reports a moderator's ban this way once nobody holds the banned
    /// account's record any more.
    #[test]
    fn moderators_undetermined_bans_count() {
        let (_dir, list) = setup();
        let mut bans = vec![ban("A1", NEW), ban("A2", NEW)];
        for ban in &mut bans {
            ban.enforcement = "undetermined".to_string();
        }
        apply(&list, bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn new_account_bans_are_those_within_a_day_of_the_invite() {
        const DAY: u64 = 24 * 60 * 60;
        let dir = tempfile::tempdir().unwrap();
        let list = InviteBlocklist::new(dir.path());
        fs::write(dir.path().join("invite_members.txt"), "X1 203.0.113.9\n").unwrap();
        for id in ["A1", "A2", "A3", "A4"] {
            list.record_invite_at(id, ip("203.0.113.1"), NEW).unwrap();
        }
        let mut bans = vec![
            ban("A1", NEW + 9),
            ban("A1", NEW + 5),
            ban("A2", NEW + DAY - 1),
            ban("A3", NEW + DAY),
            ban("A4", NEW + 1),
            // Invited before times were recorded, and never invited from here.
            ban("X1", NEW + 1),
            ban("ZZ", NEW + 1),
        ];
        bans[4].banned_by_id = "MEMBER".to_string();
        let moderators = HashSet::from(["MOD".to_string()]);
        let mut times = list.new_account_bans(&bans, &moderators).unwrap();
        times.sort_unstable();
        assert_eq!(times, [NEW + 5, NEW + DAY - 1]);
    }

    #[test]
    fn moderators_are_the_owner_the_inviter_and_their_deputies() {
        let member = |id: &str, deputies: &[&str]| Member {
            member_id: id.to_string(),
            deputies: deputies.iter().map(|id| id.to_string()).collect(),
        };
        let room = vec![
            member("OWNER", &["M1"]),
            member("INVITER", &["M2", "M3"]),
            member("M2", &["X1"]),
            member("X2", &["X3"]),
        ];
        let expected = ["OWNER", "INVITER", "M1", "M2", "M3"].map(String::from);
        assert_eq!(
            moderators(room, "OWNER", "INVITER"),
            Ok(HashSet::from(expected))
        );
        // Without the inviter's record its moderators are unknown.
        assert!(moderators(vec![member("OWNER", &[])], "OWNER", "INVITER").is_err());
    }

    #[test]
    fn counts_outlive_a_restart_and_the_rooms_ban_list() {
        let (dir, list) = setup();
        apply(&list, vec![ban("A1", NEW)]).unwrap();
        let list = InviteBlocklist::new(dir.path());
        apply(&list, vec![]).unwrap();
        apply(&list, vec![ban("A2", NEW)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }

    #[test]
    fn hand_removal_sticks_until_another_account_is_banned() {
        let (dir, list) = setup();
        let mut bans = vec![ban("A1", NEW), ban("A2", NEW)];
        apply(&list, bans.clone()).unwrap();
        fs::write(dir.path().join("invite_blocklist.txt"), "").unwrap();
        apply(&list, bans.clone()).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        bans.push(ban("A3", NEW));
        apply(&list, bans).unwrap();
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
        apply(&list, vec![ban("A1", NEW), ban("A2", NEW)]).unwrap();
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

        // An addition keeps the entries of a file that went missing.
        list.record_invite("C1", ip("203.0.113.3")).unwrap();
        list.record_invite("C2", ip("203.0.113.3")).unwrap();
        apply(&list, vec![ban("C1", NEW), ban("C2", NEW)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.3")));
        assert!(list.is_blocked(ip("198.51.100.7")));

        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));

        // An addition that cannot be written is retried, not lost.
        let bans = vec![ban("A1", NEW), ban("A2", NEW)];
        apply(&list, bans.clone()).unwrap_err();
        fs::remove_dir(&path).unwrap();
        apply(&list, bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
    }
}
