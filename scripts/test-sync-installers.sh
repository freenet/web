#!/bin/sh
# Tests for scripts/sync-installers.sh. Runs offline: the release list comes
# from SYNC_INSTALLERS_TAGS and the files from a file:// fake of
# raw.githubusercontent.com. Run: sh scripts/test-sync-installers.sh
set -u

here=$(cd "$(dirname "$0")" && pwd)
sync="$here/sync-installers.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failures=0

fail() {
    echo "FAIL: $*"
    failures=$((failures + 1))
}

# A fake freenet-core tree with the three installers at a given tag.
make_tag() {
    d="$work/raw/refs/tags/$1/scripts"
    mkdir -p "$d"
    printf '#!/bin/sh\necho install %s\n' "$1" >"$d/install.sh"
    printf 'Write-Host "install %s"\n' "$1" >"$d/install.ps1"
    printf '#!/bin/sh\necho uninstall %s\n' "$1" >"$d/uninstall.sh"
}

# A destination holding stale committed copies; install.sh is executable.
make_dest() {
    rm -rf "$work/dest"
    mkdir -p "$work/dest"
    for f in install.sh install.ps1 uninstall.sh; do
        echo stale >"$work/dest/$f"
    done
    chmod 755 "$work/dest/install.sh"
}

run_sync() {
    SYNC_INSTALLERS_TAGS="$1" SYNC_INSTALLERS_BASE_URL="file://$work/raw" \
        sh "$sync" "$work/dest" >"$work/out" 2>&1
}

if [ ! -f "$sync" ]; then
    echo "FAIL: $sync does not exist"
    exit 1
fi

# --- pick_latest_tag: version order, not text order ---
pick() { printf '%s\n' "$@" | SYNC_INSTALLERS_LIB=1 sh -c '. "$1"; pick_latest_tag' _ "$sync"; }
[ "$(pick v0.2.9 v0.2.10 v0.2.179)" = "v0.2.179" ] || fail "v0.2.179 should beat v0.2.9 and v0.2.10"
[ "$(pick v0.2.99 v0.2.100)" = "v0.2.100" ] || fail "v0.2.100 should beat v0.2.99 (text sort picks v0.2.99)"
[ "$(pick v0.9.0 v0.10.0)" = "v0.10.0" ] || fail "v0.10.0 should beat v0.9.0"
[ "$(pick v1.0.0 v0.2.179)" = "v1.0.0" ] || fail "v1.0.0 should beat v0.2.179"
[ "$(pick v0.2.179 v0.2.180-rc1 nightly v0.3 0.4.0 v0.2.181x)" = "v0.2.179" ] ||
    fail "only exact vX.Y.Z tags count"
if pick nightly v0.3 >/dev/null 2>&1; then
    fail "no vX.Y.Z tag should be an error"
fi

# --- happy path: copies all three from the highest tag ---
make_tag v0.2.9
make_tag v0.2.10
make_dest
if run_sync "v0.2.9
v0.2.10"; then
    grep -q 'install v0.2.10' "$work/dest/install.sh" || fail "install.sh not from v0.2.10"
    grep -q 'install v0.2.10' "$work/dest/install.ps1" || fail "install.ps1 not from v0.2.10"
    grep -q 'uninstall v0.2.10' "$work/dest/uninstall.sh" || fail "uninstall.sh not from v0.2.10"
    [ -x "$work/dest/install.sh" ] || fail "install.sh lost its executable bit"
    grep -q 'v0.2.10' "$work/out" || fail "output does not name the tag"
else
    fail "sync failed on the happy path: $(cat "$work/out")"
fi

# --- all or nothing: one missing file leaves every copy untouched ---
make_tag v0.2.11
rm "$work/raw/refs/tags/v0.2.11/scripts/uninstall.sh"
make_dest
if run_sync "v0.2.11"; then
    fail "sync should fail when a file is missing at the tag"
fi
for f in install.sh install.ps1 uninstall.sh; do
    [ "$(cat "$work/dest/$f")" = stale ] || fail "$f changed although the sync failed"
done

# --- a .sh that is not a shell script (an HTML error page) is rejected ---
make_tag v0.2.12
printf '<html>rate limited</html>\n' >"$work/raw/refs/tags/v0.2.12/scripts/install.sh"
make_dest
if run_sync "v0.2.12"; then
    fail "sync should reject a .sh without a #! line"
fi
[ "$(cat "$work/dest/install.sh")" = stale ] || fail "install.sh replaced by a bad download"

# --- an empty file is rejected ---
make_tag v0.2.13
: >"$work/raw/refs/tags/v0.2.13/scripts/install.ps1"
make_dest
if run_sync "v0.2.13"; then
    fail "sync should reject an empty file"
fi

# --- a .sh with a #! line but broken syntax (a truncated file) is rejected ---
make_tag v0.2.14
printf '#!/bin/sh\nif true; then\n  echo half\n' >"$work/raw/refs/tags/v0.2.14/scripts/uninstall.sh"
make_dest
if run_sync "v0.2.14"; then
    fail "sync should reject a .sh with a syntax error"
fi
[ "$(cat "$work/dest/uninstall.sh")" = stale ] || fail "uninstall.sh replaced by a truncated download"

# --- an install.ps1 that is an HTML page is rejected ---
make_tag v0.2.15
printf '<!DOCTYPE html>\n<html>error</html>\n' >"$work/raw/refs/tags/v0.2.15/scripts/install.ps1"
make_dest
if run_sync "v0.2.15"; then
    fail "sync should reject an HTML install.ps1"
fi
[ "$(cat "$work/dest/install.ps1")" = stale ] || fail "install.ps1 replaced by an HTML page"

# --- an install.ps1 that opens with a <# help block #> is accepted ---
make_tag v0.2.17
printf '<#\n.SYNOPSIS\nInstall Freenet\n#>\nWrite-Host hi\n' >"$work/raw/refs/tags/v0.2.17/scripts/install.ps1"
make_dest
run_sync "v0.2.17" || fail "sync rejected a PowerShell help block: $(cat "$work/out")"
grep -q SYNOPSIS "$work/dest/install.ps1" || fail "install.ps1 with a help block not copied"

# --- files come from refs/tags/<tag>, not a same-named branch ---
make_tag v0.2.16
mkdir -p "$work/raw/v0.2.16/scripts"
for f in install.sh install.ps1 uninstall.sh; do
    printf '#!/bin/sh\necho branch\n' >"$work/raw/v0.2.16/scripts/$f"
done
make_dest
run_sync "v0.2.16" || fail "sync failed for v0.2.16: $(cat "$work/out")"
grep -q branch "$work/dest/install.sh" && fail "install.sh came from a branch, not the tag"

# --- no release tag at all is an error and touches nothing ---
make_dest
if run_sync "nightly"; then
    fail "sync should fail without a vX.Y.Z release"
fi
[ "$(cat "$work/dest/install.sh")" = stale ] || fail "install.sh changed without a release"

if [ "$failures" -ne 0 ]; then
    echo "$failures failure(s)"
    exit 1
fi
echo "All sync-installers tests passed."
