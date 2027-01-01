#!/usr/bin/env bash
# Tests for scripts/check-gateway-list.sh: break a copy of the real list in each
# way that matters and require the check to refuse it.
# Usage: scripts/test-check-gateway-list.sh <freenet-core checkout>
set -euo pipefail

core="${1:?usage: $0 <freenet-core checkout>}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0

fresh() {
  rm -rf "$work/keys"
  cp -r "$here/../hugo-site/static/keys" "$work/keys"
}

# expect <pass|text the failure must print> <description>
expect() {
  local status=0
  bash "$here/check-gateway-list.sh" "$core" "$work/keys" >"$work/out" 2>&1 || status=$?
  if [ "$1" = pass ]; then
    [ "$status" -eq 0 ] && return
  elif [ "$status" -ne 0 ] && grep -qF "$1" "$work/out"; then
    return
  fi
  echo "FAIL: $2 (exit $status)"
  cat "$work/out"
  failures=$((failures + 1))
}

fresh
expect pass "the committed list"

fresh
echo "# a comment" >>"$work/keys/gateways.toml"
expect "not validly signed" "a comment added without signing again"

fresh
sed -i 's/$/\r/' "$work/keys/gateways.toml"
expect "not validly signed" "line endings changed"

fresh
rm "$work/keys/gateways.toml.sigset"
expect "not validly signed" "no signature file"

fresh
cp "$work/keys/public.gw2.pem" "$work/keys/public.gw3.pem"
expect "Gateway key mismatch" "a key file that holds another gateway's key"

fresh
rm "$work/keys/public.gw3.pem"
expect "Gateway key mismatch" "a key file that is missing"

[ "$failures" -eq 0 ] || exit 1
echo "OK: check-gateway-list.sh tests passed"
