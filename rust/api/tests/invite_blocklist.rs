//! The running service has to read the room's bans through riverctl and block an
//! address from them. The unit tests in `invite_blocklist.rs` pass bans in
//! directly, so they stay green if the watcher is never started or runs the
//! wrong command.

use ed25519_dalek::SigningKey;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn bans_reported_by_riverctl_block_an_address() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let notary = dir.join("notary");
    std::fs::create_dir(&notary).unwrap();
    let signing_key = dir.join("room_signing_key.bin");
    std::fs::write(&signing_key, [7u8; 32]).unwrap();
    let owner = SigningKey::from_bytes(&[9; 32]).verifying_key();
    let owner = bs58::encode(owner.as_bytes()).into_string();
    // The member id of the signing key above, as gkapi derives it.
    let inviter = "EIX22NYC";

    let mut members =
        "AAAAAAAA 203.0.113.1\nBBBBBBBB 203.0.113.1\nCCCCCCCC 203.0.114.2\nEEEEEEEE 203.0.114.2\n"
            .to_string();
    // Five accounts invited and banned just now, which also starts a ban wave.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut new_bans = String::new();
    for i in 1..=5 {
        members.push_str(&format!("NEW{i} 198.51.100.{i} {now}\n"));
        new_bans.push_str(&format!(
            r#"{{"banned_user_id":"NEW{i}","banned_by_id":"DDDDDDDD","banned_at_secs":{now},"enforcement":"enforcing"}},"#
        ));
    }
    // Two more in different subnets of one VPN.
    members.push_str("VPN1 100.64.1.1\nVPN2 100.64.2.1\n");
    std::fs::write(
        dir.join("vpn_ranges.txt"),
        "testvpn 100.64.0.0/16\nquietvpn 100.65.0.0/16\n",
    )
    .unwrap();
    for id in ["VPN1", "VPN2"] {
        new_bans.push_str(&format!(
            r#"{{"banned_user_id":"{id}","banned_by_id":"DDDDDDDD","banned_at_secs":{now},"enforcement":"enforcing"}},"#
        ));
    }
    std::fs::write(dir.join("invite_members.txt"), members).unwrap();
    // Bans counted by a build that did not block subnets.
    std::fs::write(
        dir.join("banned_invites.txt"),
        "OLD1 192.0.2.1\nOLD2 192.0.2.2\n",
    )
    .unwrap();
    let riverctl = dir.join("riverctl.sh");
    std::fs::write(
        &riverctl,
        format!(
            r#"#!/bin/sh
# gkapi must have created the blocklist by now, so that root does not.
[ -e "${{0%/*}}/invite_blocklist.txt" ] || exit 1
case "$1 $2 $3 $5 $6 $7" in
"-f json --config-dir member list {owner}")
    echo '[{{"member_id":"{inviter}","nickname":"Invite Bot","deputies":["DDDDDDDD"]}}]'
    exit ;;
"-f json --config-dir debug bans {owner}") ;;
*) exit 1 ;;
esac
cat <<'END'
[{new_bans}
 {{"banned_user_id":"AAAAAAAA","banned_by_id":"DDDDDDDD","banned_at_secs":1784562936,"enforcement":"enforcing"}},
 {{"banned_user_id":"BBBBBBBB","banned_by_id":"DDDDDDDD","banned_at_secs":{now},"enforcement":"enforcing"}},
 {{"banned_user_id":"EEEEEEEE","banned_by_id":"FFFFFFFF","banned_at_secs":{now},"enforcement":"enforcing"}},
 {{"banned_user_id":"CCCCCCCC","banned_by_id":"DDDDDDDD","banned_at_secs":{now},"enforcement":"enforcing"}}]
END
"#
        ),
    )
    .unwrap();
    std::fs::set_permissions(&riverctl, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_ghostkey-api"))
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .args(["--port", "0", "--notary-dir", notary.to_str().unwrap()])
        .env("ROOM_SIGNING_KEY_FILE", signing_key)
        .env("ROOM_OWNER_VK", owner)
        .env("RATE_LIMIT_FILE", dir.join("rate_limits.json"))
        .env("TOR_EXIT_CACHE", dir.join("tor_exits.txt"))
        .env("RIVERCTL", riverctl)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("failed to spawn ghostkey-api");

    // The counted bans are written last.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !std::fs::read_to_string(dir.join("banned_invites.txt"))
        .unwrap()
        .contains("AAAAAAAA 203.0.113.1")
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    child.wait().unwrap();

    let blocklist = std::fs::read_to_string(dir.join("invite_blocklist.txt")).unwrap_or_default();
    let mut lines = blocklist.lines();
    for (blocked, accounts) in [
        ("100.64.1.1/32", "VPN1"),
        ("100.64.2.1/32", "VPN2"),
        ("198.51.100.1/32", "NEW1"),
        ("198.51.100.2/32", "NEW2"),
        ("198.51.100.3/32", "NEW3"),
        ("198.51.100.4/32", "NEW4"),
        ("198.51.100.5/32", "NEW5"),
        ("203.0.113.1/32", "AAAAAAAA BBBBBBBB"),
        ("203.0.114.2/32", "CCCCCCCC"),
        ("192.0.2.0/24", "OLD1 OLD2"),
        ("198.51.100.0/24", "NEW1 NEW2 NEW3 NEW4 NEW5"),
        ("vpn:testvpn", "VPN1 VPN2"),
    ] {
        let (entry, comment) = lines.next().unwrap().split_once(" # ").unwrap();
        assert_eq!(comment, format!("banned accounts: {accounts}"));
        let until = entry.strip_prefix(&format!("{blocked} until=")).unwrap();
        let until = chrono::DateTime::parse_from_rfc3339(until).unwrap();
        let hours = (until.timestamp() - now as i64) as f64 / 3600.0;
        assert!((48.0..48.1).contains(&hours), "{entry}");
    }
    assert_eq!(lines.next(), None);
    assert!(dir.join("ban_wave_started.txt").exists());
}
