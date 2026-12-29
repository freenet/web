---
title: "Remote Access to a Node"
date: 2026-04-14
draft: false
---

By default a Freenet node's local HTTP/WebSocket API (port `7509`) listens only
on loopback, so nothing but the **same machine** can connect to it. Anything that
can reach that port can use your node's full client API (read and write contract
state, call delegates, and issue requests on your behalf), so the default is
intentionally restrictive.

This page explains how to access your node from another device (for example, from
your phone while you're out) without giving up that security posture.

> ⚠️ **The 7509 API is fully privileged.** Treat it like SSH: only expose it
> over channels you fully control. Never open it to the public internet, and
> never extend the allowlist to shared address space (CGNAT ranges such as
> `100.64.0.0/10` are shared between subscribers of some ISPs and are only
> safe on a private overlay you control).

## Option 1 (safest): SSH tunnel

No configuration changes required. On the remote device:

```bash
ssh -L 7509:127.0.0.1:7509 you@your-node-host
```

Then point your browser or client at `http://127.0.0.1:7509/`. The traffic is
authenticated and encrypted by SSH, and the node itself never exposes 7509 to
anything other than loopback.

> 💡 **This is the right option for browser apps like River.** Because your
> browser loads the page from `http://127.0.0.1:7509/`, it sees a **localhost
> origin**, which browsers treat as a
> [secure context](https://developer.mozilla.org/en-US/docs/Web/Security/Secure_Contexts).
> Features that browsers permit only in a secure context, most visibly
> **desktop notifications**, then work just as they do for a local node, with
> no TLS certificate and no browser security warning. Reaching the same node
> directly over plain HTTP at a non-loopback address (its LAN or overlay IP)
> is *not* a secure context, so those features are silently disabled there.

## Option 2: Tailscale (or another private overlay)

If you use [Tailscale](https://tailscale.com/), [WireGuard](https://www.wireguard.com/),
Nebula, or a similar overlay, your devices get private IPs on a network only
you control. Two settings together let those devices use the node's API:

- **`ws-api-address`** is the address the API listens on. While it is loopback,
  no other device can connect, whatever the allowlist says.
- **`allowed-source-cidrs`** lists the address ranges allowed to connect, on top of
  the private ranges that are always allowed. Tailscale gives devices IPv4
  addresses in `100.64.0.0/10`, which is not one of those, so you have to add it.
  An overlay that uses ordinary private addresses, such as `10.x.x.x`, needs no entry.

There are two ways to set them. The examples use `100.64.1.5` as the node's own
overlay address; replace it with yours (`tailscale ip -4` prints it).

| | Listen on the overlay address | Listen on every interface |
| --- | --- | --- |
| Where you set it | `config.toml` | A flag or environment variable, on every start |
| Works with | Any install outside Docker | The systemd service on Linux, or a node you start yourself |
| Who can connect | Devices on the overlay, but it is not a firewall (see below) | Devices on the overlay and on your LAN |
| `http://127.0.0.1:7509/` on the node's own machine | Stops working | Keeps working |

### Listen on the overlay address

Add these lines to the `config.toml` that Freenet generated, or change them if they
are already there, then restart the node.
[Changing other settings](/configuration/#changing-other-settings) says where the
file is and how to restart.

```toml
ws-api-address = "100.64.1.5"
allowed-source-cidrs = ["100.64.0.0/10"]
```

Put them above any `[section]` heading in the file. Under a heading such as
`[ws-api]`, the node ignores them without an error and removes them from the file.

Before you choose this method, know that:

- **It is not a firewall.** Other devices on your LAN do not normally reach the
  overlay address, but someone on the same network can route traffic to it, and the
  node accepts LAN addresses. On a network you do not trust, add a firewall rule that
  allows port 7509 only from the overlay interface.
- **The API no longer listens on `127.0.0.1`.** On the node's own machine, browsers and
  tools have to use `http://100.64.1.5:7509/` too. The SSH tunnel in Option 1,
  `freenet://` links, and the dashboard item in the macOS and Windows menus stop
  working.
- **The overlay has to be up before Freenet starts.** If the address does not exist
  yet, the node exits with an error. The Linux service retries a few times and may
  then stay stopped. Once the overlay is up, run
  `systemctl --user reset-failed freenet` and `systemctl --user start freenet` (with
  `sudo systemctl` instead of `systemctl --user` for a system-wide install). For a
  runit or OpenRC service, run `sudo ~/.local/bin/freenet service restart` (with `doas`
  if you have no `sudo`).

### Listen on every interface

`0.0.0.0` and `::` do not work in `config.toml`. Older versions wrote those values
there themselves, so the node treats them as an old default and goes back to
loopback at the next start. Pass the settings each time the node starts instead.

If you start the node yourself, use flags:

```bash
freenet network --ws-api-address :: --allowed-source-cidrs 100.64.0.0/10
```

or environment variables:

```bash
FREENET_WS_API_ADDRESS=:: FREENET_ALLOWED_SOURCE_CIDRS=100.64.0.0/10 freenet network
```

`::` covers IPv4 as well as IPv6. The older variable names without the `FREENET_`
prefix are no longer read.

For a systemd service on Linux, run `systemctl --user edit freenet` (or
`sudo systemctl edit freenet` for a system-wide install) and add:

```ini
[Service]
Environment=FREENET_WS_API_ADDRESS=::
Environment=FREENET_ALLOWED_SOURCE_CIDRS=100.64.0.0/10
```

Then restart it with `systemctl --user restart freenet` (or
`sudo systemctl restart freenet`). Use `systemctl edit` rather than changing
`freenet.service` itself: an edited unit file no longer gets Freenet's updates to it.

These service steps are for systemd only. With a runit or OpenRC service,
[listen on the overlay address](#listen-on-the-overlay-address) instead.

To allow several ranges, separate them with commas or repeat the flag. IPv6 ranges
work too, but Tailscale's own (`fd7a:115c:a1e0::/48`) is private address space and
is already allowed.

The node saves the allowed ranges in `config.toml`. To undo this setup, delete the
`allowed-source-cidrs` line there as well as the settings above.

### Check that it works

Open `http://100.64.1.5:7509/` on the other device.

- **The page does not load at all:** the node is probably still listening only on
  loopback. Check `ws-api-address`, then any firewall on the node's machine.
- **"Only local network connections are allowed":** the node is reachable, but the
  device's address is not in `allowed-source-cidrs`.
- **"Host header not allowed for this node":** you opened the node by name, such as a
  Tailscale `ts.net` name. Use its IP address instead.

> ℹ️ **Browser apps still need a localhost origin.** With this option you open
> the node at its overlay IP (for example `http://100.64.1.5:7509/`), which is
> a non-localhost origin and therefore *not* a secure context. Secure-context
> browser features such as desktop notifications will not work there. If you
> need them, use the SSH tunnel (Option 1) with the node on its default address, so
> the browser sees a `127.0.0.1` origin, or terminate HTTPS in front of the node
> with a real certificate.

### What the allowlist does *not* do

Once the API listens beyond loopback, it accepts every private address: RFC 1918,
link-local, and IPv6 ULA. `allowed-source-cidrs` only **extends** that check and
never narrows it, so it cannot keep your LAN out. Used as a flag or environment
variable without `ws-api-address`, it also makes the API listen on every interface.

Do not rely on it to pick out particular devices on the overlay either. On
Tailscale, a device you left off the list can still connect over IPv6 when the API
listens on every interface, because Tailscale's IPv6 addresses are private. To let
in only some devices, use Tailscale's access controls or a firewall on the node's
machine.

The allowlist is never a substitute for one of:

- binding the API to a private interface you control, or
- running the API behind a VPN, SSH tunnel, or authenticated reverse proxy.

In particular, **do not add a public CIDR to this list**. Doing so publishes
your node's full client API to anyone who can route packets to that address.

## Why the default is strict

Running a peer does not mean you want other machines to control it, so the API
stays on loopback until you say otherwise. Versions before 0.2.121 listened on every
interface and refused only non-private addresses, which left the API open to the
whole LAN. If a device on your LAN stopped connecting after an update, this is
why. To let it back in, use either method above, with the node's LAN address in
place of the overlay address. You can leave out `allowed-source-cidrs`, because LAN
addresses are already allowed.
