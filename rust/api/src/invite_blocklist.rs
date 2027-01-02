//! Addresses that may not request invites, and the watcher that adds to them.
//!
//! An address is added for [`ADDRESS_BLOCK_SECS`] when an account it requested an
//! invite for is banned from the room.
//! The subnet around it is added for [`SUBNET_BLOCK_SECS`] when at least
//! [`ADDRESSES_TO_BLOCK_SUBNET`] of its addresses have banned accounts, which
//! stops someone who changes address within one VPN's or host's range. Once that
//! block has ended, one more ban in the subnet blocks it again.
//!
//! Someone who changes to another range of the same VPN is stopped by blocking
//! all of that VPN for [`VPN_BLOCK_SECS`]. This takes a new ban in it and banned
//! accounts from [`SUBNETS_TO_BLOCK_VPN`] of its subnets or
//! [`ADDRESSES_TO_BLOCK_VPN`] of its addresses; after the first time, a new ban is
//! enough. [`crate::vpn`] knows which ranges belong to which VPN. Several VPNs can
//! rent addresses from one host. A ban there does not show which VPN was used, so
//! it counts for none of them.
//!
//! The ban of an account whose address was already blocked does not count, here
//! or for [`crate::ban_wave`]. River-moderator bans newcomers because their
//! address is blocked. If those bans counted, each block would renew itself, and
//! grow into one of a whole subnet or VPN. River gives no reason for a ban, so a
//! ban for spam from a blocked address does not count either.
//!
//! Three text files in one directory hold all the state. Each is read when it is
//! needed, so all three can be edited while the service runs:
//!
//! - `invite_blocklist.txt`: the addresses, CIDR ranges and VPN providers
//!   (`vpn:<name>`) refused, one per line, `#` comments. An entry may end in `until=<RFC 3339 time>`, after
//!   which it blocks nothing.
//! - `invite_members.txt`: `<member id> <address> <Unix seconds>` for every
//!   invite issued. Older lines have no time.
//! - `banned_invites.txt`: id and address of every banned account already counted.
//!   The room keeps a limited number of bans and drops the oldest, so counts
//!   come from here and never fall when a ban leaves the room's list. A line
//!   `subnet <range>` says that the bans in that subnet have been acted on, and
//!   `vpn <name>` that the VPN has been blocked before. `ignored <id>` and
//!   `counts <id>` say whether the address was already blocked when the account
//!   was banned. This is judged once, before the ban is acted on, because later
//!   the block that the ban itself caused would look like an earlier one.
//!
//! A ban is acted on once, when it is first counted. An address, subnet or
//! VPN removed from the blocklist by hand therefore stays off it until another of
//! its accounts is banned. Bans that were counted before subnets were blocked
//! have no `subnet` line, so the first pass acts on them.

use chrono::{DateTime, Local, Utc};
use ed25519_dalek::VerifyingKey;
use ipnet::{IpNet, Ipv4Net};
use log::{error, info, warn};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{fmt, fs, io};

use crate::ban_wave::BanWave;
use crate::invite::MemberId;
use crate::rate_limit::rate_limit_key;
use crate::vpn::VpnRanges;

/// How long a ban blocks the address, counted from the ban. Many people can share
/// an address, and an internet provider may soon give it to someone else.
const ADDRESS_BLOCK_SECS: u64 = 48 * 60 * 60;

/// Addresses with banned accounts that put their subnet on the blocklist. It is
/// addresses that count, not accounts: many people can share one address, and
/// then several bans there say nothing about the addresses beside it.
const ADDRESSES_TO_BLOCK_SUBNET: usize = 2;

/// How long a ban blocks the subnet, which has other users.
const SUBNET_BLOCK_SECS: u64 = 48 * 60 * 60;

/// Subnets, and addresses, with banned accounts that put the whole VPN they belong
/// to on the blocklist. Two addresses in one subnet block that subnet, so a third
/// there counts only if gkapi saw its ban before that block or it came after it.
const SUBNETS_TO_BLOCK_VPN: usize = 2;
const ADDRESSES_TO_BLOCK_VPN: usize = 3;

/// How long a ban blocks the VPN. Most of its users have done nothing wrong.
const VPN_BLOCK_SECS: u64 = 48 * 60 * 60;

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
    entries: Vec<Entry>,
}

impl Loaded {
    /// The first entry that covers all of `net` and has not expired at `time`.
    fn find(&self, net: &IpNet, time: u64, vpns: &VpnRanges) -> Option<Entry> {
        self.entries
            .iter()
            .find(|entry| {
                entry.until > time
                    && match &entry.target {
                        Target::Net(range) => range.contains(net),
                        Target::Vpn(provider) => vpns.contains(provider, net),
                    }
            })
            .cloned()
    }
}

/// What an entry blocks.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Target {
    Net(IpNet),
    /// All ranges of a VPN provider, as known when a request comes in.
    Vpn(String),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Net(net) => write!(f, "{net}"),
            Self::Vpn(provider) => write!(f, "vpn:{provider}"),
        }
    }
}

/// One line of the blocklist.
#[derive(Clone)]
pub struct Entry {
    target: Target,
    /// Unix seconds, or [`FOREVER`].
    until: u64,
}

const FOREVER: u64 = u64::MAX;

impl Entry {
    /// Parse a line, without its comment.
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_whitespace();
        let target = fields.next()?;
        let target = match target.strip_prefix("vpn:") {
            Some(provider) => Target::Vpn(provider.to_ascii_lowercase()),
            None => Target::Net(parse_net(target)?),
        };
        let until = match fields.next() {
            None => FOREVER,
            Some(field) => {
                let time = DateTime::parse_from_rfc3339(field.strip_prefix("until=")?).ok()?;
                time.timestamp().try_into().ok()?
            }
        };
        fields.next().is_none().then_some(Self { target, until })
    }
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.target)?;
        if self.until != FOREVER {
            write!(f, " until={}", format_time(self.until))?;
        }
        Ok(())
    }
}

/// The part of a blocklist line before its comment.
pub(crate) fn without_comment(line: &str) -> &str {
    line.split('#').next().unwrap_or_default().trim()
}

/// Write a time the way [`Entry::parse`] reads it, in the server's time zone.
fn format_time(secs: u64) -> String {
    DateTime::from_timestamp(secs as i64, 0)
        .expect("the time was parsed, or is near the present")
        .with_timezone(&Local)
        .to_rfc3339()
}

/// The addresses counted as one: those that share a [`rate_limit_key`], which
/// is one IPv4 address or an IPv6 /64.
pub(crate) fn address_net(ip: IpAddr) -> IpNet {
    let key: IpAddr = rate_limit_key(ip).parse().expect("keys are addresses");
    let prefix = if key.is_ipv4() { 32 } else { 64 };
    IpNet::new(key, prefix).expect("the prefix fits")
}

/// The IPv4 /24 or IPv6 /48 around an address. Each is the smallest block that
/// is normally routed on its own, so one host or VPN usually holds all of it.
pub(crate) fn subnet_of(address: &IpNet) -> IpNet {
    let prefix = if address.addr().is_ipv4() { 24 } else { 48 };
    IpNet::new(address.addr(), prefix)
        .expect("the prefix fits")
        .trunc()
}

/// Parse an address or a CIDR range, whose host bits are dropped.
pub(crate) fn parse_net(entry: &str) -> Option<IpNet> {
    if let Ok(ip) = entry.parse() {
        return Some(address_net(ip));
    }
    let net: IpNet = entry.parse().ok()?;
    // Clients are matched by their IPv4 address, never its IPv4-mapped form.
    if let (IpAddr::V4(v4), IpNet::V6(_), 96..) = (net.addr().to_canonical(), net, net.prefix_len())
    {
        let net = Ipv4Net::new(v4, net.prefix_len() - 96).ok()?;
        return Some(net.trunc().into());
    }
    Some(net.trunc())
}

pub struct InviteBlocklist {
    blocklist_path: PathBuf,
    members_path: PathBuf,
    banned_path: PathBuf,
    riverctl_dir: PathBuf,
    loaded: Mutex<Loaded>,
    vpns: Arc<VpnRanges>,
}

impl InviteBlocklist {
    pub fn new(dir: &Path) -> Self {
        Self {
            blocklist_path: dir.join("invite_blocklist.txt"),
            members_path: dir.join("invite_members.txt"),
            banned_path: dir.join("banned_invites.txt"),
            riverctl_dir: dir.join("riverctl"),
            loaded: Mutex::default(),
            vpns: Arc::new(VpnRanges::load(dir.join("vpn_ranges.txt"))),
        }
    }

    pub fn vpns(&self) -> Arc<VpnRanges> {
        Arc::clone(&self.vpns)
    }

    /// Create the blocklist if there is none, so that it belongs to this service.
    /// One first created by an editor run as root might not be readable.
    fn create_file(&self) -> io::Result<()> {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.blocklist_path);
        match file {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e),
            _ => Ok(()),
        }
    }

    /// The entry that blocks `ip`, if any. An IPv6 address on the list stands
    /// for its /64, as in the rate limiter.
    pub fn find(&self, ip: IpAddr) -> Option<Entry> {
        self.find_at(ip, Utc::now().timestamp() as u64)
    }

    fn find_at(&self, ip: IpAddr, now: u64) -> Option<Entry> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self.reload(&mut loaded);
        loaded.find(&ip.to_canonical().into(), now, &self.vpns)
    }

    /// Read the file again. If that fails, or the file is gone (some editors
    /// move it aside while saving), the last list read stays in force. Only a
    /// failure to read it is returned as an error.
    fn reload(&self, loaded: &mut Loaded) -> io::Result<()> {
        let text = match fs::read_to_string(&self.blocklist_path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound && loaded.entries.is_empty() => return Ok(()),
            Err(e) => {
                error!(
                    "Cannot read {}: {e}; still blocking the {} entries last read",
                    self.blocklist_path.display(),
                    loaded.entries.len()
                );
                return match e.kind() {
                    ErrorKind::NotFound => Ok(()),
                    _ => Err(e),
                };
            }
        };
        if text == loaded.text {
            return Ok(());
        }
        loaded.entries.clear();
        for (index, line) in text.lines().enumerate() {
            let entry = without_comment(line);
            if entry.is_empty() {
                continue;
            }
            match Entry::parse(entry) {
                Some(entry) => {
                    if let Target::Vpn(provider) = &entry.target {
                        if !self.vpns.is_known(provider) {
                            error!(
                                "{} line {} names an unknown VPN provider and blocks nothing",
                                self.blocklist_path.display(),
                                index + 1
                            );
                        }
                    }
                    loaded.entries.push(entry)
                }
                None => error!(
                    "{} line {} is not `<address, CIDR range or vpn:name> [until=<time>]` and blocks nothing",
                    self.blocklist_path.display(),
                    index + 1
                ),
            }
        }
        info!("Invite blocklist: {} entries", loaded.entries.len());
        loaded.text = text;
        Ok(())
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

    /// Drop the bans that are no evidence, because the address was already blocked
    /// at the time of the ban. Also returns the new verdicts, to be stored.
    fn judge_bans(
        &self,
        mut bans: Vec<Ban>,
        moderators: &HashSet<String>,
        now: u64,
    ) -> io::Result<(Vec<Ban>, String)> {
        let members = read_members(&self.members_path)?;
        let counted = read_members(&self.banned_path)?;
        let (judged, mut ignored) = read_verdicts(&self.banned_path)?;

        // Two moderators can ban one account: the first ban is the one judged.
        let mut new: BTreeMap<&str, u64> = BTreeMap::new();
        for ban in bans.iter().filter(|ban| ban.counts(moderators)) {
            let id = ban.banned_user_id.as_str();
            if !counted.contains_key(id) && !judged.contains(id) && !ignored.contains(id) {
                let first = new.entry(id).or_insert(u64::MAX);
                *first = ban.banned_at_secs.min(*first);
            }
        }

        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        // A verdict is final, so an old list will not do.
        self.reload(&mut loaded)?;
        let mut verdicts = String::new();
        for (id, banned_at) in new {
            let Some(address) = members.get(id) else {
                continue;
            };
            // A moderator's clock may be ahead.
            if let Some(entry) = loaded.find(address, banned_at.min(now), &self.vpns) {
                info!("The ban of {id} does not count: {entry} already blocked its address");
                verdicts.push_str(&format!("ignored {id}\n"));
                ignored.insert(id.to_string());
            } else {
                verdicts.push_str(&format!("counts {id}\n"));
            }
        }
        drop(loaded);
        bans.retain(|ban| !ignored.contains(&ban.banned_user_id));
        Ok((bans, verdicts))
    }

    /// Act on the room's bans, as read at `now`.
    fn check_bans(
        &self,
        bans: Vec<Ban>,
        moderators: &HashSet<String>,
        ban_wave: &BanWave,
        now: u64,
    ) -> io::Result<()> {
        let (bans, verdicts) = self.judge_bans(bans, moderators, now)?;
        let stored = match verdicts.as_str() {
            "" => Ok(()),
            verdicts => append(&self.banned_path, verdicts),
        };
        if let Err(e) = self
            .new_account_bans(&bans, moderators)
            .and_then(|bans| ban_wave.update(bans, now))
        {
            error!("Could not check for a wave of bans: {e}");
        }
        // Not before the verdicts are stored: the next pass would judge these bans
        // again, and take the blocks they cause for earlier ones.
        stored?;
        self.apply_bans(bans, moderators, now)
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

    /// Count the moderators' bans that were not counted before, and block their
    /// addresses for [`ADDRESS_BLOCK_SECS`] from the ban. Then block the subnets that
    /// have [`ADDRESSES_TO_BLOCK_SUBNET`], for [`SUBNET_BLOCK_SECS`]: the first time
    /// from now, and later from the latest new ban. Last, block the VPNs that
    /// have a new ban and enough earlier ones, for [`VPN_BLOCK_SECS`] from it.
    fn apply_bans(
        &self,
        mut bans: Vec<Ban>,
        moderators: &HashSet<String>,
        now: u64,
    ) -> io::Result<()> {
        bans.retain(|ban| ban.counts(moderators));

        let members = read_members(&self.members_path)?;
        let counted = read_members(&self.banned_path)?;
        let handled = read_handled(&self.banned_path)?;
        let mut banned: BTreeMap<IpNet, Vec<&str>> = BTreeMap::new();
        for (id, address) in &counted {
            banned.entry(*address).or_default().push(id);
        }

        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        self.reload(&mut loaded)?;

        // Two moderators can ban one account: the first ban is the one counted.
        bans.sort_by_key(|ban| ban.banned_at_secs);
        let mut seen = HashSet::new();
        let mut newly_counted = String::new();
        let mut latest_new_ban: HashMap<IpNet, u64> = HashMap::new();
        for ban in &bans {
            let id = ban.banned_user_id.as_str();
            let Some(address) = members.get(id) else {
                continue;
            };
            if counted.contains_key(id) || !seen.insert(id) {
                continue;
            }
            banned.entry(*address).or_default().push(id);
            newly_counted.push_str(&format!("{id} {}\n", address.addr()));
            // The bans are in order of time. A moderator's clock may be ahead.
            latest_new_ban.insert(*address, ban.banned_at_secs.min(now));
        }

        // The bans from one address, subnet or VPN, by address.
        type Group<'a> = Vec<(&'a IpNet, &'a Vec<&'a str>)>;
        let latest_new = |group: &Group| {
            group
                .iter()
                .filter_map(|(address, _)| latest_new_ban.get(*address).copied())
                .max()
        };
        let mut additions = String::new();
        let mut renewed = HashSet::new();
        let mut block = |target: Target, group: &Group, until: u64| {
            let mut ids: Vec<&str> = group.iter().flat_map(|(_, ids)| *ids).copied().collect();
            ids.sort_unstable();
            let ids = ids.join(" ");
            let until = format_time(until);
            warn!("Blocking {target} from invites until {until}: banned accounts {ids}");
            additions.push_str(&format!(
                "{target} until={until} # banned accounts: {ids}\n"
            ));
            renewed.insert(target);
        };

        for (address, ids) in &banned {
            // Bans counted before, or older than the block would last, add nothing.
            let group = vec![(address, ids)];
            let Some(banned_at) = latest_new(&group) else {
                continue;
            };
            let until = banned_at + ADDRESS_BLOCK_SECS;
            if until > now && loaded.find(address, until - 1, &self.vpns).is_none() {
                block(Target::Net(*address), &group, until);
            }
        }

        let mut subnets: BTreeMap<IpNet, Group> = BTreeMap::new();
        let mut vpns: BTreeMap<String, Group> = BTreeMap::new();
        for (address, ids) in &banned {
            let bans = (address, ids);
            subnets.entry(subnet_of(address)).or_default().push(bans);
            if let [provider] = self.vpns.providers(address).as_slice() {
                vpns.entry(provider.clone()).or_default().push(bans);
            }
        }
        for (subnet, group) in subnets {
            if group.len() < ADDRESSES_TO_BLOCK_SUBNET {
                continue;
            }
            let target = Target::Net(subnet);
            let start = if !handled.contains(&target) {
                newly_counted.push_str(&format!("subnet {subnet}\n"));
                now
            } else if let Some(banned_at) = latest_new(&group) {
                banned_at
            } else {
                continue;
            };
            let until = start + SUBNET_BLOCK_SECS;
            if until > now && loaded.find(&subnet, until - 1, &self.vpns).is_none() {
                block(target, &group, until);
            }
        }
        for (provider, group) in vpns {
            // Without a new ban nothing happens, so neither old bans nor a change
            // in the known ranges blocks a VPN that is causing no trouble now.
            let Some(banned_at) = latest_new(&group) else {
                continue;
            };
            let until = banned_at + VPN_BLOCK_SECS;
            if until <= now {
                continue;
            }
            let target = Target::Vpn(provider.clone());
            if !handled.contains(&target) {
                let in_subnets: HashSet<IpNet> = group
                    .iter()
                    .map(|(address, _)| subnet_of(address))
                    .collect();
                let enough = in_subnets.len() >= SUBNETS_TO_BLOCK_VPN
                    || group.len() >= ADDRESSES_TO_BLOCK_VPN;
                if !enough {
                    continue;
                }
                newly_counted.push_str(&format!("vpn {provider}\n"));
            }
            let blocked = loaded
                .entries
                .iter()
                .any(|entry| entry.target == target && entry.until >= until);
            if !blocked {
                block(target, &group, until);
            }
        }

        // The blocklist first: if this stops in between, the bans are still
        // uncounted and the next pass tries again.
        if !additions.is_empty() {
            self.update_file(&loaded.text, &renewed, &additions)?;
            // So that the additions stay in force if the file goes missing.
            let _ = self.reload(&mut loaded);
        }
        drop(loaded);
        if !newly_counted.is_empty() {
            append(&self.banned_path, &newly_counted)?;
        }
        Ok(())
    }

    /// Add lines to the blocklist, in place of the earlier temporary entries for
    /// the `renewed` addresses, subnets and VPNs. If the file is gone, `in_force` is put back.
    fn update_file(
        &self,
        in_force: &str,
        renewed: &HashSet<Target>,
        additions: &str,
    ) -> io::Result<()> {
        let current = match fs::read_to_string(&self.blocklist_path) {
            Err(e) if e.kind() == ErrorKind::NotFound => in_force.to_string(),
            result => result?,
        };
        let mut text = String::new();
        for line in current.lines() {
            let replaced = Entry::parse(without_comment(line))
                .is_some_and(|entry| entry.until != FOREVER && renewed.contains(&entry.target));
            if !replaced {
                text.push_str(line);
                text.push('\n');
            }
        }
        text.push_str(additions);

        // Written beside it and renamed, so that a crash cannot lose the list.
        let new_path = self.blocklist_path.with_extension("txt.new");
        let mut file = fs::File::create(&new_path)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&new_path, &self.blocklist_path)
    }
}

/// Append whole lines, first ending a last line that was left unfinished.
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

/// Read `<member id> <address>` lines, whatever follows the address. Other lines
/// are skipped.
fn read_members(path: &Path) -> io::Result<HashMap<String, IpNet>> {
    Ok(read_or_empty(path)?
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (id, ip) = (fields.next()?, fields.next()?);
            Some((id.to_string(), address_net(ip.parse().ok()?)))
        })
        .collect())
}

/// Read the `subnet <range>` and `vpn <name>` lines.
fn read_handled(path: &Path) -> io::Result<HashSet<Target>> {
    Ok(read_or_empty(path)?
        .lines()
        .filter_map(|line| match line.split_once(' ')? {
            ("subnet", range) => Some(Target::Net(range.trim().parse().ok()?)),
            ("vpn", provider) => Some(Target::Vpn(provider.trim().to_string())),
            _ => None,
        })
        .collect())
}

/// Read the accounts in the `counts <id>` and in the `ignored <id>` lines.
fn read_verdicts(path: &Path) -> io::Result<(HashSet<String>, HashSet<String>)> {
    let (mut counts, mut ignored) = (HashSet::new(), HashSet::new());
    for line in read_or_empty(path)?.lines() {
        match line.split_once(' ') {
            Some(("counts", id)) => counts.insert(id.trim().to_string()),
            Some(("ignored", id)) => ignored.insert(id.trim().to_string()),
            _ => false,
        };
    }
    Ok((counts, ignored))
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
                        blocklist.check_bans(bans, &moderators, &ban_wave, now)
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

    /// 2027-01-01 11:30 US Central.
    const NEW: u64 = 1_798_824_600;
    /// The latest ban that is too old at `NEW` to block its address.
    const OLD: u64 = NEW - ADDRESS_BLOCK_SECS;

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

    impl InviteBlocklist {
        fn is_blocked(&self, ip: IpAddr) -> bool {
            self.is_blocked_at(ip, NEW)
        }

        fn is_blocked_at(&self, ip: IpAddr, now: u64) -> bool {
            self.find_at(ip, now).is_some()
        }
    }

    fn apply(list: &InviteBlocklist, bans: Vec<Ban>) -> io::Result<()> {
        apply_at(list, bans, NEW)
    }

    fn apply_at(list: &InviteBlocklist, bans: Vec<Ban>, now: u64) -> io::Result<()> {
        let wave = BanWave::new(list.blocklist_path.parent().unwrap());
        list.check_bans(bans, &HashSet::from(["MOD".to_string()]), &wave, now)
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
    fn one_banned_account_blocks_only_its_address_for_48_hours() {
        let (dir, list) = setup();
        // The block runs from the ban, not from when it was found.
        apply_at(&list, vec![ban("A1", NEW), ban("ZZ", NEW)], NEW + 60).unwrap();
        let end = NEW + 48 * 60 * 60;
        assert_eq!(
            fs::read_to_string(dir.path().join("invite_blocklist.txt")).unwrap(),
            format!(
                "203.0.113.1/32 until={} # banned accounts: A1\n",
                format_time(end)
            )
        );
        assert!(list.is_blocked_at(ip("203.0.113.1"), end - 1));
        assert!(!list.is_blocked_at(ip("203.0.113.1"), end));
        assert!(!list.is_blocked(ip("203.0.113.2")));
    }

    #[test]
    fn blocked_address_expires_and_one_more_ban_renews_its_line() {
        let (dir, list) = setup();
        let path = dir.path().join("invite_blocklist.txt");
        for id in ["C1", "C2"] {
            list.record_invite(id, ip("2001:db8:1:1::1")).unwrap();
        }
        // The second line has ended, and a hand-written one may leave out the /32.
        let by_hand = "192.0.2.7 # for good\n";
        let ended = format_time(NEW - 1);
        fs::write(&path, format!("{by_hand}203.0.113.1 until={ended}\n")).unwrap();
        let lines = |ids: [&str; 2], until: u64| {
            let until = format_time(until);
            format!(
                "{by_hand}203.0.113.1/32 until={until} # banned accounts: {}\n\
                 2001:db8:1:1::/64 until={until} # banned accounts: {}\n",
                ids[0], ids[1]
            )
        };
        let mut bans = vec![ban("A1", NEW), ban("C1", NEW)];
        apply(&list, bans.clone()).unwrap();
        let end = NEW + ADDRESS_BLOCK_SECS;
        let first = lines(["A1", "C1"], end);
        assert_eq!(fs::read_to_string(&path).unwrap(), first);

        // Without a new ban it stays off, also after a restart.
        let list = InviteBlocklist::new(dir.path());
        apply_at(&list, bans.clone(), end).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), first);
        assert!(!list.is_blocked_at(ip("203.0.113.1"), end));

        bans.extend([ban("A2", end), ban("C2", end)]);
        apply_at(&list, bans, end + 60).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            lines(["A1 A2", "C1 C2"], end + ADDRESS_BLOCK_SECS)
        );
    }

    /// The bans were judged before the entry was written, or they would not count.
    #[test]
    fn hand_written_entry_that_lasts_longer_is_kept() {
        for until in ["", " until=2030-01-01T00:00:00Z"] {
            let (dir, list) = setup();
            let path = dir.path().join("invite_blocklist.txt");
            let text = format!("203.0.113.1{until} # by hand\n");
            fs::write(&path, &text).unwrap();
            fs::write(&list.banned_path, "counts A1\n").unwrap();
            apply(&list, vec![ban("A1", NEW)]).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn one_account_banned_twice_counts_once() {
        let (_dir, list) = setup();
        let address = ip("203.0.113.1");
        apply_at(&list, vec![ban("A1", NEW), ban("A1", NEW + 9)], NEW + 9).unwrap();
        let end = NEW + ADDRESS_BLOCK_SECS;
        assert_eq!(list.find_at(address, NEW).unwrap().until, end);
        apply_at(&list, vec![ban("A1", end)], end).unwrap();
        assert!(!list.is_blocked_at(address, end));
    }

    #[test]
    fn old_bans_block_nobody_until_a_new_one_arrives() {
        let (dir, list) = setup();
        let mut bans = vec![ban("A1", OLD), ban("A2", OLD - 5), ban("A3", OLD - 9)];
        apply(&list, bans.clone()).unwrap();
        // Not even by a line that has already ended.
        assert_eq!(
            read_or_empty(&dir.path().join("invite_blocklist.txt")).unwrap(),
            ""
        );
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
        assert!(!list.is_blocked(ip("203.0.113.1")));
        assert_eq!(read_or_empty(&list.banned_path).unwrap(), "");
    }

    /// River reports a moderator's ban this way once nobody holds the banned
    /// account's record any more.
    #[test]
    fn moderators_undetermined_bans_count() {
        let (_dir, list) = setup();
        let mut ban = ban("A1", NEW);
        ban.enforcement = "undetermined".to_string();
        apply(&list, vec![ban]).unwrap();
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
        assert!(!list.is_blocked(ip("203.0.113.9")));
        // The second address with a ban, so the subnet is blocked.
        apply(&list, vec![ban("B1", NEW)]).unwrap();
        assert!(list.is_blocked(ip("203.0.113.9")));
    }

    #[test]
    fn hand_removal_sticks_until_another_account_is_banned() {
        let (dir, list) = setup();
        let mut bans = vec![ban("A1", NEW)];
        apply(&list, bans.clone()).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
        fs::write(dir.path().join("invite_blocklist.txt"), "").unwrap();
        apply(&list, bans.clone()).unwrap();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        bans.push(ban("A2", NEW));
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

    /// Write `banned_invites.txt` as a build without subnet blocking left it.
    fn recorded_bans(text: &str) -> (TempDir, InviteBlocklist) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("banned_invites.txt"), text).unwrap();
        let list = InviteBlocklist::new(dir.path());
        (dir, list)
    }

    #[test]
    fn second_banned_address_blocks_its_subnet() {
        let dir = tempfile::tempdir().unwrap();
        let list = InviteBlocklist::new(dir.path());
        for (id, address) in [
            ("A1", "203.0.113.1"),
            ("A2", "203.0.113.2"),
            ("A3", "203.0.113.3"),
            ("B1", "2001:db8:1:1::1"),
            ("B2", "2001:db8:1:2::1"),
        ] {
            list.record_invite(id, ip(address)).unwrap();
        }
        let mut bans = ["A1", "B1"].map(|id| ban(id, NEW)).to_vec();
        apply(&list, bans.clone()).unwrap();
        assert!(!list.is_blocked_at(ip("203.0.113.9"), NEW));
        assert!(!list.is_blocked_at(ip("2001:db8:1:ffff::9"), NEW));

        bans.extend([ban("A2", NEW), ban("B2", NEW)]);
        apply(&list, bans.clone()).unwrap();
        for address in ["203.0.113.0", "203.0.113.255", "2001:db8:1:ffff::9"] {
            assert!(list.is_blocked_at(ip(address), NEW), "{address}");
        }
        for address in ["203.0.112.255", "203.0.114.0", "2001:db8:2::9"] {
            assert!(!list.is_blocked_at(ip(address), NEW), "{address}");
        }
        let blocklist = dir.path().join("invite_blocklist.txt");
        let text = fs::read_to_string(&blocklist).unwrap();
        let until = format_time(NEW + SUBNET_BLOCK_SECS);
        assert_eq!(
            text,
            format!(
                "203.0.113.1/32 until={until} # banned accounts: A1\n\
                 2001:db8:1:1::/64 until={until} # banned accounts: B1\n\
                 203.0.113.2/32 until={until} # banned accounts: A2\n\
                 2001:db8:1:2::/64 until={until} # banned accounts: B2\n\
                 203.0.113.0/24 until={until} # banned accounts: A1 A2\n\
                 2001:db8:1::/48 until={until} # banned accounts: B1 B2\n"
            )
        );

        // Another ban at the same time has nothing to extend.
        bans.push(ban("A3", NEW));
        apply(&list, bans).unwrap();
        assert_eq!(fs::read_to_string(&blocklist).unwrap(), text);
    }

    /// Many people can share one address, so bans from it say nothing about the
    /// addresses beside it.
    #[test]
    fn bans_from_one_address_do_not_block_a_subnet() {
        let (_dir, list) = setup();
        let bans = ["A1", "A2", "A3", "A4"].map(|id| ban(id, NEW));
        apply(&list, bans.to_vec()).unwrap();
        assert!(list.is_blocked_at(ip("203.0.113.1"), NEW));
        assert!(!list.is_blocked_at(ip("203.0.113.2"), NEW));
        assert!(!list.is_blocked_at(ip("203.0.113.3"), NEW));
    }

    #[test]
    fn bans_recorded_by_an_older_build_block_their_subnet_without_a_new_ban() {
        let (_dir, list) = recorded_bans(
            "A1 203.0.113.93\nA2 203.0.113.34\nA3 203.0.113.65\n\
             B1 198.51.100.7\nB2 198.51.100.7\nB3 198.51.100.7\nB4 198.51.100.7\n",
        );
        // Still in the room's list, and less than 48 hours old.
        list.record_invite("B1", ip("198.51.100.7")).unwrap();
        apply(&list, vec![ban("B1", NEW)]).unwrap();
        assert!(list.is_blocked_at(ip("203.0.113.200"), NEW));
        // One address, and its bans were counted before.
        assert!(!list.is_blocked_at(ip("198.51.100.7"), NEW));
        assert!(!list.is_blocked_at(ip("198.51.100.8"), NEW));
    }

    #[test]
    fn hand_removed_subnet_stays_off_until_another_ban_in_it() {
        let (dir, list) = recorded_bans("A1 203.0.113.1\nA2 203.0.113.2\nA3 203.0.113.3\n");
        apply(&list, vec![]).unwrap();
        assert!(list.is_blocked_at(ip("203.0.113.9"), NEW));
        fs::write(dir.path().join("invite_blocklist.txt"), "").unwrap();

        // Neither the next pass nor a restart puts it back.
        apply(&list, vec![]).unwrap();
        let list = InviteBlocklist::new(dir.path());
        list.record_invite("B1", ip("198.51.100.7")).unwrap();
        apply(&list, vec![ban("B1", NEW)]).unwrap();
        assert!(!list.is_blocked_at(ip("203.0.113.9"), NEW));

        list.record_invite("A4", ip("203.0.113.1")).unwrap();
        apply(&list, vec![ban("A4", NEW)]).unwrap();
        assert!(list.is_blocked_at(ip("203.0.113.9"), NEW));
    }

    #[test]
    fn hand_written_ranges_block_what_they_cover() {
        let (dir, list) = setup();
        let path = dir.path().join("invite_blocklist.txt");
        fs::write(
            &path,
            "198.51.100.7/24 # host bits are ignored\n192.0.2.0/33\n\
             2001:db8:1::/48\n::ffff:203.0.113.0/120\n192.0.2.1\n",
        )
        .unwrap();
        for address in [
            "198.51.100.0",
            "198.51.100.255",
            "::ffff:198.51.100.9",
            "2001:db8:1:ffff::1",
            "203.0.113.1",
            "192.0.2.1",
        ] {
            assert!(list.is_blocked_at(ip(address), NEW), "{address}");
        }
        for address in ["198.51.101.0", "192.0.2.2", "2001:db8:2::1"] {
            assert!(!list.is_blocked_at(ip(address), NEW), "{address}");
        }

        // An address inside a range on the list is not added as well. Its bans
        // were judged before the range was listed, or they would not count.
        let before = fs::read_to_string(&path).unwrap();
        fs::write(&list.banned_path, "counts A1\ncounts A2\n").unwrap();
        apply(&list, vec![ban("A1", NEW), ban("A2", NEW)]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn blocked_subnet_expires_and_one_more_ban_blocks_it_again() {
        let (dir, list) = recorded_bans("A1 203.0.113.1\nA2 203.0.113.2\nA3 203.0.113.3\n");
        let path = dir.path().join("invite_blocklist.txt");
        let by_hand = "192.0.2.7 # by hand\n198.51.100.0/24 until=2030-01-01T00:00:00Z\n";
        fs::write(&path, by_hand).unwrap();
        for id in ["A4", "A5", "A6"] {
            list.record_invite(id, ip("203.0.113.4")).unwrap();
        }
        let other = ip("203.0.113.200");
        let first_end = NEW + SUBNET_BLOCK_SECS;
        apply(&list, vec![]).unwrap();
        assert!(list.is_blocked_at(other, first_end - 1));
        assert!(!list.is_blocked_at(other, first_end));
        // Without a new ban it stays off.
        apply_at(&list, vec![], first_end).unwrap();
        assert!(!list.is_blocked_at(other, first_end));

        let again = first_end + 1000;
        apply_at(&list, vec![ban("A4", again)], again + 60).unwrap();
        let second_end = again + SUBNET_BLOCK_SECS;
        assert!(list.is_blocked_at(other, second_end - 1));
        assert!(!list.is_blocked_at(other, second_end));

        // A ban while it is blocked changes nothing.
        let before = fs::read_to_string(&path).unwrap();
        apply_at(&list, vec![ban("A5", again + 500)], again + 560).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), before);

        // One as soon as the block ends does.
        let bans = vec![ban("A5", again + 500), ban("A6", second_end)];
        apply_at(&list, bans, second_end + 60).unwrap();
        let third_end = second_end + SUBNET_BLOCK_SECS;
        assert!(list.is_blocked_at(other, third_end - 1));
        assert!(!list.is_blocked_at(other, third_end));
        assert!(!list.is_blocked_at(ip("203.0.113.4"), third_end));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!(
                "{by_hand}\
                 203.0.113.4/32 until={until} # banned accounts: A4 A6\n\
                 203.0.113.0/24 until={until} # banned accounts: A1 A2 A3 A4 A6\n",
                until = format_time(third_end)
            )
        );
        assert!(list.is_blocked_at(ip("192.0.2.7"), third_end));

        // A ban first seen more than 48 hours later is too old to block.
        for (id, address) in [
            ("B1", "203.0.113.5"),
            ("B2", "203.0.113.6"),
            ("B3", "203.0.113.7"),
            ("B4", "203.0.113.8"),
        ] {
            list.record_invite(id, ip(address)).unwrap();
        }
        let late = third_end + 2 * SUBNET_BLOCK_SECS;
        apply_at(&list, vec![ban("B1", third_end)], late).unwrap();
        assert!(!list.is_blocked_at(other, late));

        // Of several bans the latest counts, and none is later than now.
        apply_at(&list, vec![ban("B2", late - 5), ban("B3", late - 9)], late).unwrap();
        let end = late - 5 + SUBNET_BLOCK_SECS;
        assert_eq!(list.find_at(other, late).unwrap().until, end);
        apply_at(&list, vec![ban("B4", u64::MAX)], end).unwrap();
        let entry = list.find_at(other, end).unwrap();
        assert_eq!(entry.until, end + SUBNET_BLOCK_SECS);
    }

    #[test]
    fn old_ban_found_on_the_first_pass_does_not_spoil_the_block() {
        let (_dir, list) = recorded_bans("A1 203.0.113.1\nA2 203.0.113.2\nA3 203.0.113.3\n");
        list.record_invite("A4", ip("203.0.113.4")).unwrap();
        apply(&list, vec![ban("A4", NEW - 2 * SUBNET_BLOCK_SECS)]).unwrap();
        let entry = list.find_at(ip("203.0.113.9"), NEW).unwrap();
        assert_eq!(entry.until, NEW + SUBNET_BLOCK_SECS);
    }

    #[test]
    fn one_ipv6_network_counts_as_one_address() {
        let (_dir, list) =
            recorded_bans("A1 2001:db8:1:1::1\nA2 2001:db8:1:1::2\nA3 2001:db8:1:1::3\n");
        apply(&list, vec![]).unwrap();
        assert!(!list.is_blocked_at(ip("2001:db8:1:1::1"), NEW));

        list.record_invite("A5", ip("2001:db8:1:1::4")).unwrap();
        apply(&list, vec![ban("A5", NEW)]).unwrap();
        assert!(list.is_blocked(ip("2001:db8:1:1::9")));
        assert!(!list.is_blocked_at(ip("2001:db8:1:2::"), NEW));
    }

    /// As [`recorded_bans`], with two VPNs: `hopper` in 203.0.112.0/22 and
    /// 2001:db8::/32, and `quiet` in 198.51.100.0/24. Both use 192.0.2.0/24.
    fn with_vpns(recorded: &str) -> (TempDir, InviteBlocklist) {
        let (dir, _) = recorded_bans(recorded);
        fs::write(
            dir.path().join("vpn_ranges.txt"),
            "hopper 203.0.112.0/22\nhopper 2001:db8::/32\nhopper 192.0.2.0/24\n\
             quiet 198.51.100.0/24\nquiet 192.0.2.0/24\n",
        )
        .unwrap();
        let list = InviteBlocklist::new(dir.path());
        (dir, list)
    }

    /// Invite an account from `address` and ban it at `time`.
    fn invite_and_ban(list: &InviteBlocklist, id: &str, address: &str, time: u64) {
        list.record_invite(id, ip(address)).unwrap();
        apply_at(list, vec![ban(id, time)], time).unwrap();
    }

    #[test]
    fn bans_in_two_subnets_of_a_vpn_block_all_of_it() {
        let (dir, list) = with_vpns("");
        invite_and_ban(&list, "A1", "203.0.113.1", NEW);
        assert!(!list.is_blocked_at(ip("203.0.112.9"), NEW));
        invite_and_ban(&list, "A2", "203.0.114.1", NEW);
        for address in ["203.0.112.9", "203.0.115.255", "2001:db8:7::1", "192.0.2.9"] {
            assert!(list.is_blocked_at(ip(address), NEW), "{address}");
        }
        for address in ["203.0.111.255", "203.0.116.0", "198.51.100.1"] {
            assert!(!list.is_blocked_at(ip(address), NEW), "{address}");
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("invite_blocklist.txt")).unwrap(),
            format!(
                "203.0.113.1/32 until={until} # banned accounts: A1\n\
                 203.0.114.1/32 until={until} # banned accounts: A2\n\
                 vpn:hopper until={until} # banned accounts: A1 A2\n",
                until = format_time(NEW + VPN_BLOCK_SECS)
            )
        );
        // What the log calls it.
        let entry = list.find_at(ip("203.0.112.9"), NEW).unwrap().to_string();
        assert!(entry.starts_with("vpn:hopper until="), "{entry}");
    }

    #[test]
    fn three_addresses_in_one_subnet_of_a_vpn_block_all_of_it() {
        let (_dir, list) = with_vpns("A1 203.0.113.1\nA2 203.0.113.1\nA3 203.0.113.2\n");
        invite_and_ban(&list, "A4", "203.0.113.2", NEW);
        assert!(!list.is_blocked_at(ip("203.0.114.1"), NEW));
        // The second address blocked the subnet, so a third counts only after that.
        invite_and_ban(&list, "A5", "203.0.113.3", NEW);
        assert!(!list.is_blocked_at(ip("203.0.114.1"), NEW));
        let end = NEW + SUBNET_BLOCK_SECS;
        invite_and_ban(&list, "A6", "203.0.113.3", end);
        assert!(list.is_blocked_at(ip("203.0.114.1"), end));
    }

    #[test]
    fn vpn_block_expires_and_one_more_ban_blocks_it_again() {
        let (dir, list) = with_vpns("A1 203.0.113.1\n");
        let other = ip("203.0.112.9");
        invite_and_ban(&list, "A2", "203.0.114.1", NEW);
        let end = NEW + VPN_BLOCK_SECS;
        assert!(list.is_blocked_at(other, end - 1));
        assert!(!list.is_blocked_at(other, end));
        apply_at(&list, vec![ban("A2", NEW)], end).unwrap();
        assert!(!list.is_blocked_at(other, end));

        // Also after a restart, and when the provider has given up the ranges
        // that the first bans were in.
        fs::write(
            dir.path().join("vpn_ranges.txt"),
            "hopper 203.0.112.0/24\nhopper 203.0.115.0/24\n",
        )
        .unwrap();
        let list = InviteBlocklist::new(dir.path());
        let again = end + 1000;
        invite_and_ban(&list, "A3", "203.0.115.1", again);
        assert!(list.is_blocked_at(other, again + VPN_BLOCK_SECS - 1));
        assert!(!list.is_blocked_at(other, again + VPN_BLOCK_SECS));

        // A ban while it is blocked changes nothing.
        let path = dir.path().join("invite_blocklist.txt");
        let before = fs::read_to_string(&path).unwrap();
        invite_and_ban(&list, "A4", "203.0.112.7", again + 500);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);

        // One as soon as the block ends renews it, in the same line.
        let again = again + VPN_BLOCK_SECS;
        invite_and_ban(&list, "A5", "203.0.115.1", again);
        let end = again + VPN_BLOCK_SECS;
        assert_eq!(list.find_at(other, again).unwrap().until, end);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("vpn:hopper").count(), 1, "{text}");

        // A ban first seen more than 48 hours later is too old to block.
        list.record_invite("A6", ip("203.0.115.2")).unwrap();
        apply_at(&list, vec![ban("A6", end)], end + VPN_BLOCK_SECS).unwrap();
        assert!(!list.is_blocked_at(other, end + VPN_BLOCK_SECS));
    }

    #[test]
    fn hand_removed_vpn_stays_off_until_another_ban_in_it() {
        let (dir, list) = with_vpns("A1 203.0.113.1\n");
        let other = ip("203.0.112.9");
        invite_and_ban(&list, "A2", "203.0.114.1", NEW);
        assert!(list.is_blocked_at(other, NEW));
        fs::write(dir.path().join("invite_blocklist.txt"), "").unwrap();
        assert!(!list.is_blocked_at(other, NEW));

        // Neither the next pass, a restart nor a ban elsewhere puts it back.
        apply(&list, vec![ban("A2", NEW)]).unwrap();
        let list = InviteBlocklist::new(dir.path());
        invite_and_ban(&list, "B1", "8.8.8.8", NEW);
        assert!(!list.is_blocked_at(other, NEW));

        invite_and_ban(&list, "A3", "203.0.113.1", NEW);
        assert!(list.is_blocked_at(other, NEW));
    }

    #[test]
    fn old_bans_block_a_vpn_only_once_a_new_one_arrives() {
        let (_dir, list) = with_vpns("A1 203.0.113.1\nA2 203.0.114.1\nA3 203.0.115.1\n");
        apply(&list, vec![]).unwrap();
        assert!(!list.is_blocked_at(ip("203.0.112.9"), NEW));
        invite_and_ban(&list, "A4", "203.0.113.1", NEW);
        assert!(list.is_blocked_at(ip("203.0.112.9"), NEW));
    }

    #[test]
    fn bans_in_ranges_that_vpns_share_count_for_none_of_them() {
        // `quiet` has one earlier ban of its own.
        let (dir, list) = with_vpns("A1 192.0.2.1\nA2 192.0.2.2\nQ1 198.51.100.1\n");
        invite_and_ban(&list, "A3", "192.0.2.3", NEW);
        assert!(!list.is_blocked_at(ip("203.0.112.9"), NEW));
        assert!(!list.is_blocked_at(ip("198.51.100.9"), NEW));
        invite_and_ban(&list, "A4", "203.0.113.1", NEW);
        assert!(!list.is_blocked_at(ip("203.0.112.9"), NEW));
        invite_and_ban(&list, "A5", "203.0.114.1", NEW);
        assert!(list.is_blocked_at(ip("203.0.112.9"), NEW));
        assert!(!list.is_blocked_at(ip("198.51.100.9"), NEW));

        // Nor do they block again one that was blocked before.
        fs::write(dir.path().join("invite_blocklist.txt"), "").unwrap();
        invite_and_ban(&list, "A6", "192.0.2.4", NEW);
        assert!(!list.is_blocked_at(ip("203.0.112.9"), NEW));
    }

    #[test]
    fn ipv6_bans_block_a_vpn_by_network() {
        let (_dir, list) = with_vpns("A1 2001:db8:1:1::1\nA2 2001:db8:1:1::2\n");
        let other = ip("203.0.112.9");
        // A third address in one /64 is still the same one.
        invite_and_ban(&list, "A3", "2001:db8:1:1::3", NEW);
        assert!(!list.is_blocked_at(other, NEW));
        invite_and_ban(&list, "A4", "2001:db8:2:1::1", NEW);
        assert!(list.is_blocked_at(other, NEW));
    }

    #[test]
    fn hand_added_vpn_works_whatever_its_case() {
        let (dir, _) = recorded_bans("A1 203.0.113.1\n");
        let ranges = dir.path().join("vpn_ranges.txt");
        fs::write(ranges, "MyVPN 203.0.112.0/22\n").unwrap();
        let list = InviteBlocklist::new(dir.path());
        invite_and_ban(&list, "A2", "203.0.114.1", NEW);
        assert!(list.is_blocked_at(ip("203.0.112.9"), NEW));
        invite_and_ban(&list, "A3", "203.0.114.1", NEW + VPN_BLOCK_SECS);
        let text = fs::read_to_string(dir.path().join("invite_blocklist.txt")).unwrap();
        assert_eq!(text.matches("vpn:myvpn").count(), 1, "{text}");
    }

    #[test]
    fn vpn_can_be_blocked_by_hand() {
        let (dir, list) = with_vpns("A1 203.0.113.1\n");
        let path = dir.path().join("invite_blocklist.txt");
        let text = "vpn:Hopper # for good\nvpn:nobody\n";
        fs::write(&path, text).unwrap();
        assert!(list.is_blocked_at(ip("::ffff:203.0.112.9"), FOREVER - 1));
        assert!(!list.is_blocked_at(ip("198.51.100.9"), NEW));
        // It needs no temporary entry then, even for a ban that counts.
        append(&list.banned_path, "counts A2\n").unwrap();
        invite_and_ban(&list, "A2", "203.0.114.1", NEW);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        // A temporary one is replaced once it has ended.
        let soon = format_time(NEW + 9);
        fs::write(&path, format!("vpn:HOPPER until={soon} # by hand\n")).unwrap();
        invite_and_ban(&list, "A3", "203.0.114.1", NEW + 9);
        let entry = list.find_at(ip("203.0.112.9"), NEW + 9).unwrap();
        assert_eq!(entry.until, NEW + 9 + VPN_BLOCK_SECS);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("by hand"), "{text}");
    }

    /// River-moderator bans newcomers because their address is blocked. Counting
    /// those bans would renew a temporary block and turn it into a wider one.
    #[test]
    fn bans_at_blocked_addresses_are_no_evidence() {
        let until = format_time(NEW + 100);
        for entry in [
            "203.0.113.0/24".to_string(),
            format!("203.0.112.0/22 until={until}"),
            format!("vpn:hopper until={until}"),
            "203.0.113.1\n203.0.113.2\n203.0.113.3".to_string(),
            format!(
                "203.0.113.1 until={until}\n203.0.113.2 until={until}\n203.0.113.3 until={until}"
            ),
        ] {
            // One more ban in the subnet or VPN would be enough to block it.
            let (dir, list) = with_vpns("A1 203.0.113.9\nA2 203.0.114.9\nsubnet 203.0.113.0/24\n");
            let blocklist = dir.path().join("invite_blocklist.txt");
            let text = format!("{entry}\n");
            fs::write(&blocklist, &text).unwrap();
            let mut bans = Vec::new();
            for (i, id) in ["B1", "B2", "B3", "B4", "B5", "B6"].iter().enumerate() {
                let address = ip(&format!("203.0.113.{}", i / 2 + 1));
                list.record_invite_at(id, address, NEW).unwrap();
                bans.push(ban(id, NEW + 99));
            }
            apply_at(&list, bans.clone(), NEW + 99).unwrap();
            // Nor do they become evidence after a restart, once the block has
            // ended or was lifted.
            let list = InviteBlocklist::new(dir.path());
            apply_at(&list, bans.clone(), NEW + 100).unwrap();
            assert_eq!(fs::read_to_string(&blocklist).unwrap(), text, "{entry}");
            fs::write(&blocklist, "").unwrap();
            apply_at(&list, bans, NEW + 101).unwrap();
            assert_eq!(fs::read_to_string(&blocklist).unwrap(), "", "{entry}");
            assert!(!dir.path().join("ban_wave_started.txt").exists(), "{entry}");
            // This is all that a build without this rule makes of the file.
            let counted = read_members(&list.banned_path).unwrap();
            assert_eq!(counted.len(), 2, "{entry}");
        }
    }

    /// Neither may anyone else settle what a later ban by a moderator is worth.
    #[test]
    fn only_moderators_bans_are_judged() {
        let (_dir, list) = setup();
        fs::write(&list.blocklist_path, "203.0.113.1\n").unwrap();
        let mut bans = vec![ban("A1", NEW), ban("A2", NEW), ban("B1", NEW)];
        bans[0].banned_by_id = "MEMBER".to_string();
        bans[1].enforcement = "inert".to_string();
        bans[2].banned_by_id = "MEMBER".to_string();
        apply(&list, bans).unwrap();
        assert_eq!(read_or_empty(&list.banned_path).unwrap(), "");
    }

    #[test]
    fn bans_counted_before_their_address_was_blocked_still_count() {
        let (dir, list) = recorded_bans("");
        let mut bans = Vec::new();
        let mut counted = String::new();
        for id in ["A1", "A2", "A3", "A4", "A5"] {
            list.record_invite_at(id, ip("203.0.113.1"), NEW).unwrap();
            bans.push(ban(id, NEW));
            // As an older build leaves it, without a verdict.
            counted.push_str(&format!("{id} 203.0.113.1\n"));
        }
        fs::write(&list.banned_path, &counted).unwrap();
        fs::write(&list.blocklist_path, "203.0.113.1\n").unwrap();
        apply(&list, bans).unwrap();
        assert_eq!(fs::read_to_string(&list.banned_path).unwrap(), counted);
        assert!(dir.path().join("ban_wave_started.txt").exists());
    }

    /// An account is judged by its first ban, and a ban dated ahead by now.
    #[test]
    fn the_time_of_a_ban_is_the_first_and_not_ahead() {
        let (_dir, list) = setup();
        let until = format_time(NEW + 100);
        fs::write(&list.blocklist_path, format!("203.0.113.1 until={until}\n")).unwrap();
        apply_at(&list, vec![ban("A1", u64::MAX)], NEW + 99).unwrap();
        let bans = [100, 99, 100].map(|secs| ban("A2", NEW + secs)).to_vec();
        apply_at(&list, bans, NEW + 200).unwrap();
        assert_eq!(
            fs::read_to_string(&list.banned_path).unwrap(),
            "ignored A1\nignored A2\n"
        );
    }

    /// A verdict is final, so it must not come from a list that could not be read.
    #[test]
    fn no_ban_is_judged_while_the_blocklist_is_unreadable() {
        let (_dir, list) = setup();
        fs::write(&list.blocklist_path, b"203.0.113.1 # \xff\n").unwrap();
        apply(&list, vec![ban("A1", NEW)]).unwrap_err();
        assert_eq!(read_or_empty(&list.banned_path).unwrap(), "");
        fs::write(&list.blocklist_path, "203.0.113.1\n").unwrap();
        apply(&list, vec![ban("A1", NEW)]).unwrap();
        let verdicts = fs::read_to_string(&list.banned_path).unwrap();
        assert_eq!(verdicts, "ignored A1\n");
    }

    #[test]
    fn a_ban_found_late_is_judged_by_its_own_time() {
        let (dir, list) = setup();
        let blocklist = dir.path().join("invite_blocklist.txt");
        let text = format!("203.0.113.0/24 until={}\n", format_time(NEW + 100));
        fs::write(&blocklist, &text).unwrap();
        // That block has ended by now, but a ban made then would still block.
        let late = NEW + 50 + ADDRESS_BLOCK_SECS;
        apply_at(&list, vec![ban("A1", NEW + 99), ban("A2", NEW + 99)], late).unwrap();
        assert_eq!(fs::read_to_string(&blocklist).unwrap(), text);
        // A3 was banned just as the block ended.
        apply_at(&list, vec![ban("A3", NEW + 100)], late).unwrap();
        let entry = list.find_at(ip("203.0.113.1"), late).unwrap();
        assert_eq!(entry.until, NEW + 100 + ADDRESS_BLOCK_SECS);
    }

    #[test]
    fn the_bans_that_cause_a_block_count_even_if_recording_them_was_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        let list = InviteBlocklist::new(dir.path());
        let mut bans = Vec::new();
        for i in 1..=5 {
            let id = format!("A{i}");
            let address = ip(&format!("203.0.113.{i}"));
            list.record_invite_at(&id, address, NEW).unwrap();
            bans.push(ban(&id, NEW));
        }
        apply(&list, bans.clone()).unwrap();
        assert!(list.is_blocked_at(ip("203.0.113.9"), NEW));
        assert!(dir.path().join("ban_wave_started.txt").exists());

        // As if it stopped between writing the blocklist and the counted bans.
        let counted = read_members(&list.banned_path).unwrap();
        assert_eq!(counted.len(), 5);
        let text = fs::read_to_string(&list.banned_path).unwrap();
        let verdicts: String = text
            .lines()
            .filter(|line| line.starts_with("counts "))
            .map(|line| format!("{line}\n"))
            .collect();
        fs::write(&list.banned_path, verdicts).unwrap();
        let list = InviteBlocklist::new(dir.path());
        apply(&list, bans.clone()).unwrap();
        assert_eq!(read_members(&list.banned_path).unwrap(), counted);
        // The wave goes on as well.
        let moderators = HashSet::from(["MOD".to_string()]);
        let (evidence, _) = list.judge_bans(bans, &moderators, NEW).unwrap();
        assert_eq!(evidence.len(), 5);
    }

    /// Otherwise the next pass would find the block and take it for an earlier one.
    #[test]
    fn nothing_is_blocked_before_the_verdicts_are_stored() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, list) = recorded_bans("");
        let mut bans = Vec::new();
        for id in ["A1", "A2", "A3", "A4", "A5"] {
            list.record_invite_at(id, ip("203.0.113.1"), NEW).unwrap();
            bans.push(ban(id, NEW));
        }
        fs::set_permissions(&list.banned_path, fs::Permissions::from_mode(0o444)).unwrap();

        // Bans to be ignored start no wave meanwhile.
        fs::write(&list.blocklist_path, "203.0.113.1\n").unwrap();
        apply(&list, bans.clone()).unwrap_err();
        assert!(!dir.path().join("ban_wave_started.txt").exists());
        fs::write(&list.blocklist_path, "").unwrap();

        apply(&list, bans.clone()).unwrap_err();
        assert!(!list.is_blocked(ip("203.0.113.1")));
        // Invites are tightened all the same.
        assert!(dir.path().join("ban_wave_started.txt").exists());

        fs::set_permissions(&list.banned_path, fs::Permissions::from_mode(0o644)).unwrap();
        apply(&list, bans).unwrap();
        assert!(list.is_blocked(ip("203.0.113.1")));
        assert_eq!(read_members(&list.banned_path).unwrap().len(), 5);
    }

    #[test]
    fn hand_written_temporary_range_is_replaced() {
        let (dir, list) = recorded_bans("A1 203.0.113.1\nA2 203.0.113.2\nA3 203.0.113.3\n");
        let path = dir.path().join("invite_blocklist.txt");
        let until = format_time(NEW + 9);
        fs::write(
            &path,
            format!("203.0.113.7/24 until={until}\n::ffff:203.0.113.7/120 until={until}\n"),
        )
        .unwrap();
        apply(&list, vec![]).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!(
                "203.0.113.0/24 until={} # banned accounts: A1 A2 A3\n",
                format_time(NEW + SUBNET_BLOCK_SECS)
            )
        );
    }

    #[test]
    fn hand_written_entries_last_forever_or_until_their_time() {
        let (dir, list) = recorded_bans("A1 203.0.113.1\nA2 203.0.113.2\nA3 203.0.113.3\n");
        let path = dir.path().join("invite_blocklist.txt");
        let text = "203.0.113.0/24 # for good\n\
                    198.51.100.7 until=2027-01-02T00:00:00-06:00 # midnight CT\n\
                    192.0.2.1 until=tomorrow\n\
                    192.0.2.1 until=1969-12-31T23:59:59Z\n\
                    192.0.2.1 2030-01-01T00:00:00Z\n\
                    192.0.2.1 until=2030-01-01T00:00:00Z extra\n";
        fs::write(&path, text).unwrap();
        // 2027-01-02 06:00 UTC.
        let end = 1_798_869_600;
        assert!(list.is_blocked_at(ip("198.51.100.7"), end - 1));
        assert!(!list.is_blocked_at(ip("198.51.100.7"), end));
        assert!(!list.is_blocked_at(ip("192.0.2.1"), NEW));
        assert!(list.is_blocked_at(ip("203.0.113.9"), FOREVER - 1));

        // The README says to search the log for an entry as written here.
        let logged = |address| list.find_at(ip(address), NEW).unwrap().to_string();
        assert_eq!(logged("203.0.113.9"), "203.0.113.0/24");
        assert_eq!(
            logged("198.51.100.7"),
            format!("198.51.100.7/32 until={}", format_time(end))
        );

        // A subnet blocked for good gets no temporary entry.
        apply(&list, vec![]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    /// As when the list was saved by an editor run as root.
    #[test]
    fn read_only_list_is_kept_at_startup_and_can_be_added_to() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, list) = setup();
        let path = dir.path().join("invite_blocklist.txt");
        fs::write(&path, "198.51.100.7\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
        list.create_file().unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));
        apply(&list, vec![ban("A1", NEW), ban("A2", NEW)]).unwrap();
        assert!(list.is_blocked(ip("198.51.100.7")));
        assert!(list.is_blocked(ip("203.0.113.1")));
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

        // An addition is kept even if the file goes missing right after it.
        list.record_invite("D1", ip("192.0.2.3")).unwrap();
        list.record_invite("D2", ip("192.0.2.3")).unwrap();
        apply(&list, vec![ban("D1", NEW), ban("D2", NEW)]).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(list.is_blocked(ip("192.0.2.3")));
        list.update_file(&list.loaded.lock().unwrap().text, &HashSet::new(), "")
            .unwrap();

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
