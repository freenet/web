#!/bin/sh
# Guard the docs against telling people to delete their Freenet data by accident.
#
# The macOS install tab used to send anyone upgrading from install.sh to
# uninstall steps that also deleted the data folder, which holds their keys and
# River rooms. The first two rules keep that from coming back; the third covers
# the root-owned links that Freenet.app leaves in /usr/local/bin:
#
# * the macOS install tab does not link to the uninstall page,
# * on the uninstall page, commands that delete data appear only in the
#   "Delete your Freenet data" section, after its warning, and
# * the macOS app section removes both links, after a command that shows where
#   they point: another program may own a file with the same name.
#
# Usage: sh scripts/test-uninstall-docs.sh [repo-root]

set -eu

root="${1:-$(dirname "$0")/..}"
tabs="$root/hugo-site/layouts/shortcodes/os-install.html"
page="$root/hugo-site/content/uninstall/_index.md"
status=0

fail() {
    echo "FAIL: $1" >&2
    status=1
}

mac_pane="$(sed -n '/id="os-pane-mac"/,/id="os-pane-linux"/p' "$tabs")"
case "$mac_pane" in
    *Freenet.dmg*) ;;
    *) fail "could not find the macOS tab in $tabs" ;;
esac
case "$mac_pane" in
    */uninstall*) fail "the macOS install tab links to the uninstall page; the app migrates old installs itself" ;;
esac

# Old links and cached pages still send people upgrading a Mac to this anchor.
grep -q '^## .*{#macos-legacy-installsh-install}$' "$page" ||
    fail "the uninstall page lost its #macos-legacy-installsh-install anchor"

# Code lines naming a folder that holds data or settings, or asking for a purge.
awk '
    /^[ \t]*```/ { code = !code; next }
    !code && /^##? / { in_data = /\{#delete-your-data\}$/; if (in_data) found = 1 }
    !code && in_data && /alert type="warning"/ { warned = 1 }
    code && /Application.* Support|The.Freenet.Project.Inc|\.local\/share\/freenet|\.config\/freenet|--purge/ {
        if (!in_data) { printf "line %d deletes data outside the data section: %s\n", NR, $0; bad = 1 }
        else if (!warned) { printf "line %d deletes data before the warning: %s\n", NR, $0; bad = 1 }
        else deletes = 1
    }
    END {
        if (!found) { print "no {#delete-your-data} section"; bad = 1 }
        else if (!deletes) { print "the data section has no delete commands; is this check still matching?"; bad = 1 }
        exit bad
    }
' "$page" >&2 || fail "unsafe data deletion steps in $page"

awk '
    /^[ \t]*```/ { code = !code; next }
    !code && /^##? / { in_app = /^## macOS \(DMG install\)/ }
    in_app && code && /^ls -l \/usr\/local\/bin\/freenet \/usr\/local\/bin\/fdev$/ { checked = 1 }
    in_app && code && /^sudo rm -f \/usr\/local\/bin\/freenet \/usr\/local\/bin\/fdev$/ {
        removed = 1
        if (!checked) { printf "line %d removes the links before checking them\n", NR; bad = 1 }
    }
    END {
        if (!removed) { print "the macOS app section does not remove the /usr/local/bin links"; bad = 1 }
        exit bad
    }
' "$page" >&2 || fail "missing or unsafe /usr/local/bin link steps in $page"

[ "$status" -eq 0 ] && echo "uninstall docs: ok"
exit "$status"
