---
title: "Freenet on Nix"
description: "Run a self-updating Freenet peer with Nix or the Freenet NixOS module."
date: 2026-09-15
draft: false
---

## Run with Nix

```bash
nix run github:freenet/freenet-core/v1.0.0
```

Pass flags after `--`:

```bash
nix run github:freenet/freenet-core/v1.0.0 -- --network-port 31337
```

Pin a release tag (`v0.2.136` or newer) instead of the default branch. The default branch can carry
an unreleased version number, which stops the peer from auto-updating until a published release
catches up. The tag does not need to be the latest; the peer updates itself on first run.

## NixOS

Add the flake (`v1.0.0` or newer) and enable `services.freenet-node`:

```nix
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.freenet.url = "github:freenet/freenet-core/v1.0.0";

  outputs = { nixpkgs, freenet, ... }: {
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        freenet.nixosModules.default
        { services.freenet-node.enable = true; }
      ];
    };
  };
}
```

- Under `services.freenet-node`: `enable`, `package` (defaults to the flake's `freenet-node`), and
  `extraArgs` (passed to `freenet network`).
- The service is `freenet-node` because nixpkgs aliases `services.freenet` to `services.hyphanet`.
- State directory and service user home: `/var/lib/freenet` (`0700`).
- To write your own systemd unit, start from the complete reference unit in
  [`docs/nix.md`](https://github.com/freenet/freenet-core/blob/main/docs/nix.md#running-it-under-systemd-on-nixos)
  using `freenet.packages.${system}.freenet-node` and `StateDirectoryMode = "0700"`.

## Updates and packages

Because `/nix/store` is read-only, `freenet-node` copies the binary into
`$STATE_DIRECTORY/bin/freenet` (or `${XDG_STATE_HOME:-$HOME/.local/state}/freenet/bin/freenet`) and
updates it in place from the signed release channel. On NixOS, check the running version with
`sudo -u freenet /var/lib/freenet/bin/freenet --version`; `nix path-info` shows only the version
built by the flake.

The flake provides two packages: `packages.freenet-node` (`packages.default`) runs the supervised,
self-updating peer; `packages.freenet` is the bare binary for `nix develop`, CI, and packaging. It
never updates itself, so do not use it to run a peer.

See [`docs/nix.md`](https://github.com/freenet/freenet-core/blob/main/docs/nix.md) for supervisor
exit codes, manual updates, and source-tarball build variables.
