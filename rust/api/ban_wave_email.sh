#!/bin/sh
# Tell Ian that gkapi has tightened River invites. gkapi-ban-wave-email.path runs
# this when gkapi writes ban_wave_started.txt; see "Ban waves" in README.md.
# Takes nothing from gkapi: the text is fixed. `ban-wave-email test` marks the
# subject as a test.
set -eu

subject='River invites tightened: new accounts are being banned'
[ "${1:-}" != test ] || subject="(test) $subject"

# Not a subject that starts with "[nova] ": those go to an agent, not to Ian.
"${SENDMAIL:-/usr/sbin/sendmail}" root <<END
To: root
Subject: $subject

At least 5 accounts less than a day old were banned from the official River room
within 10 minutes.

Until an hour has passed without another such ban, the invite server makes the
puzzle much harder (22 bits) and issues at most 30 invites an hour. It then goes
back to normal by itself. You get no further email about this wave.

Log: journalctl -u gkapi
END
