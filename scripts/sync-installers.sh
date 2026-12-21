#!/bin/sh
# Copy the installers that freenet.org serves (install.sh, install.ps1,
# uninstall.sh) from the LATEST freenet-core RELEASE TAG into a directory,
# normally hugo-site/static.
#
# Usage: sh scripts/sync-installers.sh <dest-dir>
#
# Why a release tag and never main: the installers download the latest
# release binary, and an installer change on main can rely on a binary
# feature that is not released yet.
#
# The latest release is the highest vX.Y.Z (compared as numbers, so v0.2.10
# beats v0.2.9) among published releases that are neither drafts nor
# prereleases. That is normally the release GitHub marks "latest", which
# is what the installers download; the two would differ only if an older
# version line got a backport release. Files come from refs/tags/<tag>, so
# a branch that happens to share the tag's name is never used.
#
# The copy is all or nothing: every file is downloaded and checked first
# (non-empty; a .sh must start with #! and pass `sh -n`; install.ps1 must
# not be an HTML page), and on any failure no file in <dest-dir> changes and
# the script exits non-zero. Existing files keep their mode (install.sh
# stays executable).
#
# Environment (for tests):
#   SYNC_INSTALLERS_TAGS      newline-separated tag list to use instead of
#                             asking the GitHub API
#   SYNC_INSTALLERS_BASE_URL  base URL instead of
#                             https://raw.githubusercontent.com/freenet/freenet-core
#   SYNC_INSTALLERS_LIB=1     only define the functions (for sourcing)
set -eu

SYNC_FILES="install.sh install.ps1 uninstall.sh"

# Read tag names on stdin; print the highest exact vX.Y.Z by version order.
# Fails if there is none.
pick_latest_tag() {
    tag=$(grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' |
        LC_ALL=C sort -t. -k1.2,1n -k2,2n -k3,3n | tail -n 1) || true
    if [ -z "$tag" ]; then
        echo "sync-installers: no vX.Y.Z release of freenet-core found" >&2
        return 1
    fi
    echo "$tag"
}

# Print the tag names of published, non-draft, non-prerelease releases.
list_release_tags() {
    if [ -n "${SYNC_INSTALLERS_TAGS:-}" ]; then
        printf '%s\n' "$SYNC_INSTALLERS_TAGS"
        return 0
    fi
    gh api --paginate 'repos/freenet/freenet-core/releases?per_page=100' \
        --jq '.[] | select((.draft or .prerelease) | not) | .tag_name'
}

# Download every file at $1 into $2 and check it; fail on the first problem.
fetch_all() {
    base=${SYNC_INSTALLERS_BASE_URL:-https://raw.githubusercontent.com/freenet/freenet-core}
    for f in $SYNC_FILES; do
        if ! curl -fsSL --retry 3 --retry-max-time 60 --connect-timeout 15 --max-time 60 \
            -o "$2/$f" "$base/refs/tags/$1/scripts/$f"; then
            echo "sync-installers: could not download scripts/$f at $1" >&2
            return 1
        fi
        if [ ! -s "$2/$f" ]; then
            echo "sync-installers: scripts/$f at $1 is empty" >&2
            return 1
        fi
        case $f in
            *.sh)
                if [ "$(head -c 2 "$2/$f")" != '#!' ]; then
                    echo "sync-installers: scripts/$f at $1 is not a shell script" >&2
                    return 1
                fi
                if ! sh -n "$2/$f"; then
                    echo "sync-installers: scripts/$f at $1 has a shell syntax error" >&2
                    return 1
                fi
                ;;
            *.ps1)
                # Match the HTML start only: a PowerShell script may begin
                # with a <# ... #> help block.
                if head -c 64 "$2/$f" | grep -qiE '^[[:space:]]*<(!doctype|html)'; then
                    echo "sync-installers: scripts/$f at $1 looks like an HTML page" >&2
                    return 1
                fi
                ;;
        esac
    done
}

main() {
    if [ $# -ne 1 ] || [ ! -d "$1" ]; then
        echo "usage: sh scripts/sync-installers.sh <dest-dir>" >&2
        return 2
    fi
    dest=$1
    tags=$(list_release_tags)
    tag=$(printf '%s\n' "$tags" | pick_latest_tag)
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    fetch_all "$tag" "$tmp"
    for f in $SYNC_FILES; do
        if [ -e "$dest/$f" ]; then
            # cat into the existing file keeps its mode.
            cat "$tmp/$f" >"$dest/$f"
        else
            cp "$tmp/$f" "$dest/$f"
        fi
    done
    echo "Synced $SYNC_FILES from freenet-core $tag"
}

if [ "${SYNC_INSTALLERS_LIB:-}" != 1 ]; then
    main "$@"
fi
