# Claude Guide for Freenet.org Website

## Project Overview
This repository contains the Freenet.org website, combining a Hugo static site with Rust-based WebAssembly components for Ghost Key functionality.

## Git Worktrees

This repo uses git worktrees as siblings under `~/code/freenet/web/` (e.g.
`main/` is the primary worktree). Always work in the appropriate worktree
directory, not the bare repo root.

## Build Commands

### Development
```bash
cargo make dev                    # Build all components (wasm + hugo) in dev mode
cargo make build-wasm-dev         # WebAssembly only
cargo make build-hugo-dev         # Hugo site only
cd hugo-site && hugo server -D    # Serve site locally
```

### Production
```bash
cargo make release                # Full production build
cargo make build-site             # Prepare deployment artifacts
```

### Testing
```bash
cargo make integration-test
./test_cli_commands.sh
cargo test --all
cargo make check-links       # broken internal links / dead #anchors (needs hugo-site/public)
FREENET_CONTRACT_KEY=TESTKEY cargo make build-freenet  # builds the copy published on Freenet and checks its links
sh scripts/test-uninstall-docs.sh  # uninstall docs keep data deletion behind its warning
node hugo-site/tests/try-invite-host.test.mjs  # /try/ opens River on web.freenet.org
node hugo-site/tests/ghostkey-donation-form.test.mjs  # donation form errors, tier changes, lost payment replies
node hugo-site/tests/ghostkey-success.test.mjs  # key is marked saved only when it was; failures are explained
node hugo-site/tests/freenet-copy-invite.test.mjs  # the copy on Freenet links to freenet.org for invitations
node hugo-site/tests/latest-news-release-link.test.mjs  # front-page release entry links to its announcement (needs hugo-site/public)
node hugo-site/tests/donation-success-retry.test.mjs  # a dropped connection does not cost a donor their Ghost Key
node hugo-site/tests/river-invite-errors.test.mjs  # invite button: errors can be retried, Copy has a fallback
node hugo-site/tests/page-head.test.mjs  # page heads: no unused scripts, preconnect only where the API is called (needs hugo-site/public)
```

### Content pulled in at build time
```bash
cargo make refresh-video-list   # /about/video-talks/ from the YouTube channel feed
```
Writes `hugo-site/data/youtube_videos.json`. Both `deploy.yml` and
`publish-freenet.yml` run the same script before their Hugo builds, so neither
mirror ships the checked-in copy: that copy is only the fallback used when the
fetch fails, and is expected to lag. GitHub Pages refreshes daily on the
schedule; the Freenet contract refreshes whenever it is published. Run this
locally if you want fresh videos in `cargo make dev`.

```bash
sh scripts/sync-installers.sh hugo-site/static   # install.sh, install.ps1, uninstall.sh
sh scripts/test-sync-installers.sh               # its offline tests
```
Copies the installers from the latest freenet-core release tag (highest
vX.Y.Z, never main: they download the latest release binary). Both workflows
run it before their Hugo builds; the committed copies under
`hugo-site/static/` are only the fallback and are expected to lag.
`sync-installers.yml` checks freenet.org every six hours and starts
`deploy.yml` when a new release has made the live copies stale (the Freenet
contract mirror picks up a new release at its next publish). Do not edit
the installers here: change `scripts/` in freenet-core and release.

### Linting & Formatting
```bash
cargo fmt --all
cargo fmt --all -- --check
cargo clippy --all-targets --all-features
prettier --write "hugo-site/**/*.{html,css,js,md}"
```

## Architecture Overview
- `rust/gklib/`: Ghost Key cryptographic primitives (library crate)
- `rust/gkwasm/`: WebAssembly bindings exposed to the browser via wasm-bindgen
- `rust/api/`: Axum-based REST API for Ghost Key operations (Stripe integration)
- `rust/cli/`: CLI for Ghost Key management tasks (published to crates.io as `ghostkey`)
- `rust/gkverify/`: verify-only Ghost Key chain checking for Freenet contracts (published to
  crates.io as `ghostkey-verify`). It must stay free of `rand` and `getrandom` and agree with
  `gklib`; `.github/workflows/ghostkey-verify.yml` checks both
- `hugo-site/`: Hugo source, theme, and static assets (including WASM output)

### WebAssembly workflow
1. Edit code in `rust/gkwasm/src/`
2. Run `cargo make build-wasm-dev` (or `build-wasm-release`)
3. Generated artifacts land in `hugo-site/static/wasm/`
4. Test via `hugo server` at `http://localhost:1313/ghostkey/create/`

## Environment Variables (API / Stripe)
- `STRIPE_TEST_SECRET_KEY`
- `STRIPE_LIVE_SECRET_KEY`
- `STRIPE_TEST_WEBHOOK_SECRET`
- `STRIPE_LIVE_WEBHOOK_SECRET`

## Deployment
GitHub Actions builds and deploys the site on pushes to `main`, on manual
`workflow_dispatch`, and on a daily schedule at 18:17 UTC (so build-time
content such as the video list and the whitepaper PDF refreshes without a
commit):
1. Build Rust components (with WASM caching)
2. Compile WebAssembly modules
3. Refresh build-time content (whitepaper PDF, YouTube video list, installers)
4. Build Hugo site
5. Publish to GitHub Pages

## Development Tips
- WebAssembly builds are cached in CI; keep build scripts in sync.
- Run CLI tests (`test_cli_commands.sh`) when touching Ghost Key commands.
- Prettier config enforces a 100-character line width and automatic markdown wrapping.

## Related Guides
- Ghost Key library specifics in `rust/gklib/AGENTS.md`
- See `README.md` for onboarding and dependency setup.
