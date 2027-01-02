# Notes on API setup

WARNING: This file is publicly readable, do NOT put anything secret in here.

## Where it runs

gkapi runs on **nova** as `gkapi.service` (unit: `/etc/systemd/system/gkapi.service`,
binary: `/home/gkapi/bin/ghostkey-api`, user `gkapi`). It was migrated from vega on
2026-08-28. Caddy terminates TLS for `gkapi.freenet.org` and owns ACME (see
`/etc/caddy/gkapi.caddy`), and proxies to the API on `:8081`. The unit starts the binary
with `--port 8081`, so it binds an unprivileged port and needs no file capability. The
per-IP invite limit state is kept in `/var/lib/gkapi/invite_rate_limits.json`. The unit file's comments explain why the
TLS flags and `setcap` are gone and why the ufw `deny 8081` rule must stay.

## Deploying gkapi

There is **no CI deployment for this crate**. `deploy.yml` builds the Hugo site and
publishes it to GitHub Pages; it never touches the API. `rust-api-tests.yml` only runs
fmt, build and test. Merging a change to `rust/api` therefore ships nothing: the binary
has to be replaced by hand, and has in the past sat months behind main.

```bash
# 1. build on nova from a checkout of the merge commit (not the main/ worktree), and
#    prove the build contains what you expect
git -C ~/code/freenet/web/main fetch origin
git -C ~/code/freenet/web/main worktree add --detach ~/code/scratch/gkapi-deploy <merge-sha>
cd ~/code/scratch/gkapi-deploy/rust && cargo build --release -p ghostkey-api
strings target/release/ghostkey-api | grep -c payment_claim   # sanity: expect non-zero

# 2. stage it next to the live binary, then swap with two adjacent renames
sudo install -o gkapi -g gkapi -m 755 target/release/ghostkey-api /home/gkapi/bin/ghostkey-api.staged
STAMP=$(date +%Y%m%d-%H%M%S)
sudo mv /home/gkapi/bin/ghostkey-api        /home/gkapi/bin/ghostkey-api.rollback-$STAMP
sudo mv /home/gkapi/bin/ghostkey-api.staged /home/gkapi/bin/ghostkey-api
echo "rollback binary: /home/gkapi/bin/ghostkey-api.rollback-$STAMP"
sudo systemctl restart gkapi
```

Do not `mv` the old binary away in one command and copy the new one in with a later one.
Between those two the path does not exist, and anything that restarts the unit in that
window fails with `status=203/EXEC` and stays down.

### Verifying a deploy

```bash
systemctl is-active gkapi
sudo journalctl -u gkapi _SYSTEMD_INVOCATION_ID=$(systemctl show -p InvocationID --value gkapi)
curl -s http://127.0.0.1:8081/                           # {"message":"Hello, world!"}
curl -s https://gkapi.freenet.org/                       # {"message":"Hello, world!"}
```

The journal for the new run should show `Per-IP invite limit: ...`, `Seeding global invite
ceiling ...` and `Listening on 0.0.0.0:8081`. The deploy needs no capability or `setcap`
step.

Then confirm every donation tier still resolves its notary keypair, which is a separate
failure mode from the binary (see the tier comment in
`hugo-site/themes/freenet/layouts/shortcodes/stripe-donation-form.html`).

Note that `/create-donation` has no dry-run mode: each call creates a real PaymentIntent in
the live Stripe account. Nothing is charged and no card is attached, so these are harmless
abandoned intents, exactly what a visitor clicking between the amount radios produces. Run
the loop once after a deploy; do not wrap it in a retry-until-success script.

```bash
for a in 1 5 20 50 100 500 2500 10000; do
  curl -s -X POST https://gkapi.freenet.org/create-donation \
    -H 'Content-Type: application/json' -d "{\"amount\":$((a*100)),\"currency\":\"usd\"}" \
  | grep -q notary_certificate_base64 && echo "\$$a ok" || echo "\$$a FAIL"
done
```

### Rollback

Substitute `<stamp>` with the timestamp the deploy printed. Moving the rollback binary back
and restarting is the whole procedure, and the same startup lines and `GET /` checks above
apply afterwards.

```bash
sudo mv /home/gkapi/bin/ghostkey-api.rollback-<stamp> /home/gkapi/bin/ghostkey-api
sudo systemctl restart gkapi
```

**Once a notary schedule month is live, do not roll back to a binary that predates the
schedule** (anything before freenet/web#192). That binary ignores `notary_period` and signs
with the flat files, so every donation quoted from a month directory and not yet signed is
charged and gets a signature that does not unblind. The signing call succeeds, so the
PaymentIntent stays marked `certificate_signed` and the donor cannot retry. If it happens
anyway, roll forward, then clear `certificate_signed` only on the PaymentIntents of donors
who report that key generation failed (the success page shows the error; the PaymentIntent
id is in its URL), then tell each of them to reload that success page. Do not clear it in bulk on every PaymentIntent
with `notary_period`: the server cannot tell which signatures failed to unblind, and a
donor whose key worked would be able to mint a second one.

## Invite limits

These are set as `Environment=` lines in `/etc/systemd/system/gkapi.service`. Changing one
needs `sudo systemctl daemon-reload && sudo systemctl restart gkapi`, and no new binary. The
restart drops any unexpired proof-of-work challenges, and the hourly count is rebuilt from
`invite_rate_limits.json`. They must go in the unit file: `.env` is read after the arguments
are parsed, so a value there has no effect.

| Variable | Default | Meaning |
|---|---|---|
| `GLOBAL_INVITES_PER_HOUR` | 200 | Ceiling across everyone over a sliding hour. 0 disables it. |
| `INVITES_PER_IP_PER_DAY` | 4 | Allowance for one IP over a sliding 24 hours, 1 to 100. Phones behind a carrier NAT share one. The global ceiling still applies to every invite. |
| `INVITE_POW_DIFFICULTY` | 16 | Base proof-of-work bits. Adds 2 at 90 invites in the hour and 4 at 150. Those thresholds do not move with the ceiling. |

During a [ban wave](#ban-waves) the server is stricter than these say.

`INVITES_PER_IP_PER_DAY` needs a build containing freenet/web#227. An older binary ignores the
variable without complaint, and rolling back to one means the limit is 4 whatever the unit
says.

**Verify after every restart:**

```bash
systemctl is-active gkapi
sudo journalctl -u gkapi _SYSTEMD_INVOCATION_ID=$(systemctl show -p InvocationID --value gkapi) \
  | grep 'Per-IP invite limit'
```

The log line is the authority on the limit in force. This command reads only the current run,
so no line means the binary is too old, or the invite endpoint is not configured.

**A bad or blank value stops the whole service, donations included.** Each variable is parsed
at startup, so gkapi exits on an invalid value. Under `Restart=always` it then loops every few
seconds without any alert, so don't rely on the restart command to report it.

**Leave a dated comment beside any raise in the unit file**, saying why and when it should come
back down, and update the existing comment there that explains the ceiling. A changed
`INVITES_PER_IP_PER_DAY` is logged as a warning at each start, and nothing else will remind
anyone.

To undo a temporary raise, delete or restore the line, do the same two commands and verify
again.

## Invite blocklist

An address is refused invites for 48 hours after an account it requested an invite for is banned
from the room, by the moderation bot or by hand. Once the 48 hours are over, a ban of another of
its accounts refuses it for 48 hours more. gkapi reads the room's bans with `riverctl`
(`RIVERCTL`, default `/usr/local/bin/riverctl`) from the local Freenet node once a minute.
It counts only bans made by the room owner, by the account gkapi invites as, or by a
moderator either has deputized, because any member can store a ban of someone else. A ban
that an earlier build has counted, or that gkapi first sees more than 48 hours later, does not block
its address.

The whole subnet (an IPv4 /24 or an IPv6 /48) is refused for 48 hours once 2 different
addresses in it have banned accounts, because one person can move between the addresses of a
VPN or a hosting company. Several bans from one address count as one, and an
IPv6 /64 is one address here. The bans can be any time apart and are never forgotten, so once the
48 hours are over, one more ban in the subnet refuses it until 48 hours after that ban. Bans
counted by an earlier build count too: the first check after an upgrade from one that wanted 3 addresses,
or did not block subnets, refuses every subnet that now has enough for 48 hours.

A whole VPN provider is refused for 48 hours when an account invited from one of its
addresses is banned and its addresses with banned accounts then are at least 3, or lie in at
least 2 subnets. This stops someone who moves to another range of the same VPN. The bans can be
any time apart. Once such a block has ended, one more ban in the provider refuses it until 48
hours after that ban. A provider without a new ban is never blocked. A ban in a range that
several VPNs use counts for none of them, because it does not show which one it was; the subnet
rule still applies there. See [VPN ranges](#vpn-ranges).

**A ban of an account whose address was already blocked when it was banned does not count**,
neither here nor for [ban waves](#ban-waves). River-moderator can ban newcomers because their
address is blocked, and if those bans counted, every block would renew itself and grow. River does
not say why an account was banned, so this also holds for real spam from a blocked address or range:
it does not renew the block, count towards blocking its VPN, or start or
prolong a ban wave. The journal says `The ban of ... does not count`.

gkapi decides this once, when it first sees the ban, by the entries then on the list whose `until`
is later than the ban. The list does not say when an entry was added. So if an address is
blocked, by you or by gkapi, after a ban there but before gkapi has seen that ban (normally within a
minute), the ban does not count. If you remove an entry in that time, it does. While the list cannot
be read, gkapi waits and decides nothing.

A blocked subnet or VPN also refuses everyone else who uses it. To see whom an entry has
refused, search the journal for `blocked by 192.0.2.0/24` or `blocked by vpn:mozilla`. Lifting a ban in the room does not lift the
block it caused, so take the entry off the list as well.

River-moderator reads this list too. While an address is on it, river-moderator removes newcomers
invited from that address in the last 48 hours, or who join on an older invite from it. So one ban
can also remove newcomers who share the address, for example behind a carrier NAT.

Entries that gkapi adds always end after 48 hours. One without `until=` never does: it was written by
hand, or for a single address by an earlier build, which blocked an address for good after two bans.

**To block or unblock an address or a range, edit `/var/lib/gkapi/invite_blocklist.txt`** (for
example with `sudo nano`). The next request uses the new list, with no restart. It holds one
entry per line, and `#` starts a comment:

```
198.51.100.7                                     # one address, for good
203.0.113.0/24                                   # a range, for good
192.0.2.7 until=2027-01-03T18:00:00-06:00        # one address, until that time
192.0.2.0/24 until=2027-01-03T18:00:00-06:00     # a range, until that time
vpn:mozilla until=2027-01-03T18:00:00-06:00      # a VPN provider, until that time
```

An IPv6 address without a prefix length covers its whole /64. An address cannot be let through
while a range or VPN that covers it is listed. An expired line does nothing and can be deleted; gkapi
replaces it if it blocks that address, subnet or VPN again. An address, subnet or VPN you remove stays
off until another of its accounts is banned. To clear the list, empty the file rather than deleting it:
while the file is missing, the list last read stays in force.

Two more files there feed the list. `invite_members.txt` records the address each invite went
to and when, and `banned_invites.txt` the banned accounts already counted, with a `subnet` line
for each subnet already acted on, a `vpn` line for each VPN blocked before, and a `counts` or
`ignored` line for each account whose ban was judged as above. Keep both: the
room drops old bans and the journal drops old invites, so neither can be rebuilt. All three hold
IP addresses, so keep their contents out of this repository, issues and the room.

Invites issued by a build without the blocklist are not in `invite_members.txt`, so bans of
those accounts are not counted.

While the check fails, the journal repeats `Could not read the room's bans` or `Could not update
the invite blocklist` every minute.

A build that counts every ban skips the `counts` and `ignored` lines. After a rollback to one, it
counts the ignored bans that are still in the room, so first turn off the removal of newcomers from
blocked addresses in river-moderator.

A build without subnet blocking logs each range and each entry with a time as `not an IP
address` and does not block it, so rolling back to one lifts every subnet block and every block that
ends by itself. In the same
way, rolling back to a build without VPN blocking lifts every `vpn:` entry.

### VPN ranges

`/var/lib/gkapi/vpn_ranges.txt` lists the address ranges of each VPN provider, one
`<provider> <range>` per line. Being listed blocks nobody by itself. gkapi refreshes the file at
start and once a day, or every hour while a source fails. The sources are in `src/vpn.rs`:

- **Mozilla** (the VPN built into Firefox): the networks registered to it at ARIN. The separate
  Mozilla VPN app uses Mullvad's servers.
- **Proton**: the networks it announces, from RIPEstat, and its servers.
- **Mullvad, NordVPN, Surfshark and the others**: their servers, from
  [gluetun-servers](https://github.com/qdm12/gluetun-servers). A server stands for its whole /24
  only if [X4BNet](https://github.com/X4BNet/lists_vpn) lists it as a hosting or VPN network, and
  otherwise for its own address, so that customers of an ordinary internet provider are not
  taken for VPN users.

iCloud Private Relay is left out on purpose, because many ordinary iPhone users have it on.

Servers in networks X4BNet does not know cover little, so a user of such a provider can go
unrecognised.

If a source fails or is empty, or a provider would lose more than half of its ranges, the
provider keeps those last known and the journal says `Keeping the ... known ranges of VPN
provider`. If a provider really has shrunk that much, delete its lines. Lines for names that
gkapi does not know are kept, so a provider can be added by hand. The file is only read at start
and is rewritten, without comments, at a refresh: stop gkapi, edit, then start it.

To check that all sources still work: `cargo test -p ghostkey-api -- --ignored live_sources`.

## Ban waves

When 5 accounts invited less than a day before are banned within 10 minutes, gkapi raises the
proof of work to at least 22 bits and issues at most 30 invites an hour, counting those of the
past hour (with a ceiling of 0, those since the wave began). This ends an hour after the last
ban of such an account, or within a minute if the bans are lifted. Only bans that count for the
blocklist count here, so of several accounts from one address often only the first does. And only
accounts that gkapi invited count, since tightening its invites does
not slow down accounts invited by members.

The journal shows `tightening invites` when a wave starts. gkapi then writes
`/var/lib/gkapi/ban_wave_started.txt`, and a systemd path unit sees that and emails Ian, because
gkapi's own unit may not send mail. Install it once:

```bash
sudo install -m 755 rust/api/ban_wave_email.sh /usr/local/sbin/ban-wave-email
```

`/etc/systemd/system/gkapi-ban-wave-email.path`:

```ini
[Unit]
Description=Watch for gkapi tightening River invites

[Path]
PathChanged=/var/lib/gkapi/ban_wave_started.txt

[Install]
WantedBy=multi-user.target
```

`/etc/systemd/system/gkapi-ban-wave-email.service`:

```ini
[Unit]
Description=Email Ian that gkapi has tightened River invites

[Service]
Type=oneshot
ExecStart=/usr/local/sbin/ban-wave-email
Restart=on-failure
RestartSec=60
```

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now gkapi-ban-wave-email.path
sudo /usr/local/sbin/ban-wave-email test   # sends Ian a mail marked as a test
```

A build without ban waves skips the lines of `invite_members.txt` that have a time, so after a
rollback to one, bans of accounts invited since are not counted for the blocklist until a newer
build runs again.

## Notary keys and the monthly schedule

The notary directory (`--notary-dir`, `/home/gkapi/delegate-keys` on nova) holds one
keypair per donation tier: `notary_certificate_<amount>.pem` and
`notary_signing_key_<amount>.pem` (older deployments use `delegate_*` names, which are
still read). The certificate's info string carries the amount and a date,
`delegate-key-created`, which every ghost key issued from it shows publicly.

To keep that date current without taking the master key out of storage every month, the
directory can also hold a schedule: one subdirectory per month, `YYYY-MM/`, each a complete
set of tiers.

### How the API uses it

- **Quoting** (`/create-donation`, `/update-donation`) uses the newest `YYYY-MM/` that is not
  in the future, or the flat files if there is none, and records which on the PaymentIntent
  as `notary_period` metadata. If the current month is missing it logs an error and keeps
  issuing from the newest earlier month, so a schedule that runs out degrades to a stale
  date, not an outage. If the chosen month lacks a tier, quoting that tier fails, before
  any charge.
- **Blinding** happens on the success page after the charge, possibly in a later month.
  The page fetches the certificate its PaymentIntent was quoted
  (`GET /notary-certificate/{payment_intent_id}`) rather than trusting localStorage, which
  every tab shares.
- **Signing** (`/sign-certificate`) uses exactly the pair the PaymentIntent was quoted
  from, never whatever is current by then, and refuses (409, before marking the payment
  spent) if the client says it blinded against a different certificate. A PaymentIntent
  with no `notary_period` (quoted from the flat files, including everything before the
  schedule existed) signs with the flat files.
- **Signing again**: the `certificate_signed` metadata is the SHA-256 of the blinded key the
  donation was spent on, and that key alone is signed again on request, so a donor whose
  connection dropped can reload the success page in the same tab. Any other key gets a 409, as
  does every key when the value is `true` (payments signed before the hash was recorded).

So a month directory, and the flat files, must never be **deleted or replaced** while a
donation quoted from it could still be in checkout: that breaks the donation after the
charge. Keep past months; they are small. Never regenerate into a live directory.

### Generating (master key mounted, one session)

```bash
rust/cli/generate_notary_keys.sh --master-key <master_signing_key.pem> \
  --notary-dir <drive>/notary-schedule --start-month 2026-10 --months 120
```

By default $1 and $5 are dated monthly, and $20 and up are dated quarterly (1 January,
April, July or October).
- **Why not monthly for everything:** the date partitions each tier's anonymity set, and the
  higher tiers see too few donors a month for a monthly date to be safe (see the script
  header).
- **Why not yearly:** an application that wants a *recent* ghost key can still use the date.
  While the schedule covers the current month, a key is never shown more than three months
  older than it is.

The script verifies every pair against the compiled-in Freenet master key. It builds each
month in a hidden directory before renaming it into place, and refuses to touch an existing
month. When extending a schedule mid-quarter, it reuses that quarter's pairs, after
checking them. `rust/cli/test_notary_schedule.sh` tests it (CI runs it).
To extend later, run it again with `--start-month` just after the last month.

Keep the output on the encrypted master-key drive. It is the backup.

### Installing on nova: a rolling window

Do not copy the whole schedule into the API's directory. If the API process were
compromised, every future month's notary key would leak with it, and forged ghost keys
dated years ahead would be indistinguishable from real ones. Instead keep the schedule
root-only and let a daily timer publish the current and next month:

```bash
# once, from the mounted drive
sudo install -d -m 700 -o root -g root /var/lib/gkapi-notary-schedule
sudo cp -a <drive>/notary-schedule/20??-?? /var/lib/gkapi-notary-schedule/
sudo chown -R root:root /var/lib/gkapi-notary-schedule
sudo install -m 755 rust/api/publish_notary_window.sh /usr/local/sbin/publish-notary-window
```

`/etc/systemd/system/gkapi-notary-window.service`:

```ini
[Unit]
Description=Publish the next months of the ghost key notary schedule to gkapi

[Service]
Type=oneshot
ExecStart=/usr/local/sbin/publish-notary-window /var/lib/gkapi-notary-schedule /home/gkapi/delegate-keys gkapi:gkapi 1
```

`/etc/systemd/system/gkapi-notary-window.timer`:

```ini
[Unit]
Description=Daily ghost key notary schedule publish

[Timer]
OnCalendar=daily
Persistent=true

[Install]
WantedBy=timers.target
```

```bash
sudo systemctl daemon-reload
sudo systemctl start gkapi-notary-window.service   # publish now; check its output
sudo systemctl enable --now gkapi-notary-window.timer
```

The publisher never replaces a published month, and it stages each month in a hidden
directory, so the API never sees a partial one. It exits non-zero if the schedule has no
directory for the current month, and warns when 12 or fewer months remain; both show in
`systemctl status gkapi-notary-window` and the journal. No gkapi restart is needed; the
files are read per request.

**Order matters on first rollout:** deploy the binary from #192 first and let it run on the
flat files, and only then enable the timer. A binary that predates the schedule never reads
the month directories, and rolling back to one after a month is live breaks in-flight
donations (see Rollback).
