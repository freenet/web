#!/usr/bin/env bash
# Check the gateway list that freenet.org serves, as a node would: nodes ignore
# gateways.toml unless gateways.toml.sigset beside it signs its exact bytes, and
# say so only in their own log.
#
# Usage: scripts/check-gateway-list.sh <freenet-core checkout> [<keys directory>]
#
# The checkout supplies the verifier (freenet-release-sign) and the public key.
# Set FREENET_RELEASE_SIGN to an already built freenet-release-sign to use that.
set -euo pipefail

core="$(realpath -e "${1:?usage: $0 <freenet-core checkout> [<keys directory>]}")"
keys="$(realpath -e "${2:-$(dirname "${BASH_SOURCE[0]}")/../hugo-site/static/keys}")"

if [ -n "${FREENET_RELEASE_SIGN:-}" ]; then
  verifier=("$FREENET_RELEASE_SIGN")
else
  # Apart from the run, so that a failed build is not reported as a bad signature.
  # In the checkout, so that rustup picks the toolchain it pins.
  cd "$core"
  cargo build --quiet --locked -p freenet-release-sign
  verifier=(cargo run --quiet --locked -p freenet-release-sign --)
fi

if ! "${verifier[@]}" verify --kind gateway-list \
  --keyset "$core/crates/core/src/config/gateway-list/keyset.bin" \
  --manifest "$keys/gateways.toml" --sigset "$keys/gateways.toml.sigset"; then
  echo "::error title=Gateway list is not validly signed::Nodes would ignore gateways.toml. After any edit of it, comments included, sign it again: see 'The gateway list' in AGENTS.md."
  exit 1
fi

# Nodes from before the list was signed read each key from the file that
# public_key names, newer ones from the list. The two must agree.
python3 -I - "$keys" <<'PY'
import pathlib, sys, tomllib

keys = pathlib.Path(sys.argv[1])
bad = 0
for gw in tomllib.loads((keys / "gateways.toml").read_text())["gateways"]:
    path, address = gw["public_key"], gw["address"]
    file = keys / pathlib.PurePosixPath(path).name
    if path != f"keys/{file.name}" or not file.is_file() or file.read_text().strip() != gw.get("key"):
        print(f"::error title=Gateway key mismatch::{path} does not hold the key that gateways.toml lists for {address}")
        bad = 1
sys.exit(bad)
PY
echo "OK: every public_key file matches the list"
