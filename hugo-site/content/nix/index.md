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
nix run github:freenet/freenet-core/v1.0.0 -- --config-dir /srv/freenet
```

Pin a release tag (`v0.2.136` or newer). The default branch can carry an unreleased version number,
which prevents auto-updates until a published release catches up. Any supported tag works; the peer
updates itself to the latest release on first run.

## NixOS

Add the flake and enable `services.freenet-node`:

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

- Options: `services.freenet-node.enable`, `services.freenet-node.package` (defaults to the flake's
  `freenet-node`), and `services.freenet-node.extraArgs` (passed to `freenet network`).
- Named `freenet-node` because nixpkgs aliases `services.freenet` to `services.hyphanet`.
- State directory and service user home: `/var/lib/freenet` (`0700`).
- Writing your own systemd unit? Copy the reference unit from
  [`docs/nix.md`](https://github.com/freenet/freenet-core/blob/main/docs/nix.md#running-it-under-systemd-on-nixos).

## Key details

- **Self-updating:** Because `/nix/store` is read-only, `freenet-node` copies the binary once into
  `$STATE_DIRECTORY/bin/freenet` (or `${XDG_STATE_HOME:-$HOME/.local/state}/freenet/bin/freenet`)
  and updates it in place from the signed release channel. Check the running version with
  `freenet --version` on that binary; `nix path-info` only shows the seed version.
- **Flake outputs:** `packages.freenet-node` (default) runs the supervised, self-updating peer.
  `packages.freenet` is the bare binary for `nix develop`, CI, and packaging.
- **More details:** Supervisor exit codes, manual updates, and source-tarball build variables are in
  [`docs/nix.md`](https://github.com/freenet/freenet-core/blob/main/docs/nix.md).
