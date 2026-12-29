---
title: "Install Freenet: Join River"
description: "Install Freenet and join the live River chat room where the project's developers and users talk. No company hosts it and no account is needed."
date: 2025-01-01
draft: false
hide_child_pages: true
---

Install Freenet and you'll join the live chat room where the project's developers and users talk.
It's the best way to see the network for real.

The room runs as a Freenet contract: code that lives across the peer-to-peer network instead of on
a central server. No company hosts it, no account to make, no admin who can shut it down.

Want to look before installing? [Try River in your browser](/try/), the same room on the same
network with no download. It runs on a peer we host instead of one on your machine, so your keys
live with us until you install.

{{< alert type="warning" >}} **Good to know:** Freenet is under active development.

- **Auto-updates:** your peer updates as the network evolves; older versions stop working over
  time.
- **Telemetry:** off by default. You can opt in during installation, in your peer's dashboard, or
  in `config.toml` to share diagnostic data with the public dashboard at
  [telemetry.freenet.org](https://telemetry.freenet.org/). See
  [telemetry settings](/configuration/#telemetry). {{< /alert >}}

## Step 1: Install Freenet to enter the room

First install the app. It runs a local peer in the background, then opens apps like River in your
browser.

{{< os-install >}}

Using Nix or NixOS? See the [Nix install guide](/nix/). You get the same self-updating peer.

## Step 2: Join the room

Click below to join the **Freenet Official** room. A small daily limit helps protect the room from spam.

{{< river-invite-button room="Freenet Official" >}}

Clicking the link opens River in your browser and automatically joins you to the room using the
invite code.

Prefer the terminal? River has a command-line client, `riverctl`, which is a separate download.
[Install riverctl](/river/#riverctl), then click **Join the Freenet chat room** above and copy the
code under **Using riverctl?**.

## Troubleshooting

If you run into problems, join our [Matrix chat](https://matrix.to/#/#freenet-locutus:matrix.org)
for help, or see [Report a Bug or Get Help](/bug/) for where to file a report.

**Invite didn't work?** If River opened but you're not in the room, try restarting Freenet
(`freenet service restart`, or `sudo ~/.local/bin/freenet service restart` for a runit or OpenRC
service, with `doas` if you have no `sudo`), then come back to this page and click the invite button
again for a fresh invite code. If you see the room but can't send messages, click the **"i"** icon
next to the room name, click **"Leave Room"**, then get a new invite.

**Containers & headless servers:** There is an official container image, and it is the easier
route on a server: see [run Freenet in Docker](/quickstart/docker/). If you are instead running
the installer inside an existing container or LXC and service installation fails, use the
system-wide service: `sudo ~/.local/bin/freenet service install --system`

**Linux with runit or OpenRC:** On systems that use runit (such as Void) or OpenRC (such as Alpine
and Gentoo), the installer installs Freenet and then prints one more command for you to run:
`sudo ~/.local/bin/freenet service install --system` (with `doas` if you have no `sudo`). It sets up
a service that starts your peer at boot, restarts it if it stops, and keeps it updated. Run both the
installer and this command from your normal account, not as root. If you already started a peer by
hand or with a loop, press Ctrl+C in its terminal first, because the service cannot run beside it.

If you ever run `freenet update` yourself, run `sudo ~/.local/bin/freenet service restart`
afterwards. The peer keeps running the old version until then.

**Linux with another init system:** On systems that use sysvinit (Devuan's default), s6 or dinit,
the installer installs Freenet but cannot set up a background service yet. It says which init
system it found and prints a short loop instead. Run that loop in a terminal that stays open, such
as a tmux or screen session. It restarts your peer after each update, which a plain
`freenet network` does not do: a peer started by hand exits when a new release is out and stays
stopped. Start the loop again after a reboot. Do not run it as an init script, because stopping
that would stop the loop but leave the peer running. Service support for these systems is
tracked in [freenet-core issue 5125](https://github.com/freenet/freenet-core/issues/5125).

**Network requirements:** Freenet uses UDP hole punching for peer-to-peer connections. Most home
routers support this without configuration. Strict corporate firewalls may block connections. If
yours does, the [browser version](/try/) usually still works, since it reaches the network over HTTPS
through a peer we host.

**Using too much disk or bandwidth?** See [data locations and resource limits](/configuration/) for
where Freenet stores things and how to cap what the peer uses.

Need to remove Freenet? See the [uninstall guide](/uninstall/).

## What's Next?

- [Live Network Dashboard](https://telemetry.freenet.org/) - Watch real-time activity on the network
- [User Manual](/build/manual/) - Learn how Freenet works
- [Video Talks](/about/video-talks/) - Watch presentations about Freenet
- [FAQ](/about/faq/) - Common questions and answers
- [Report a Bug or Get Help](/bug/) - Where to send a bug report or feature idea
