---
title: "Uninstalling Freenet"
description: "How to uninstall Freenet and remove its data on macOS, Windows and Linux, for each install method."
date: 2026-04-22
draft: false
---

{{< alert type="warning" >}} **Updating or reinstalling? Don't uninstall first.** Install the new
version over the old one, and your rooms and keys stay in place. {{< /alert >}}

The steps for each system remove the program and leave your data, so your rooms and keys are still
there if you install Freenet again. To erase those too, finish with
[Delete your Freenet data](#delete-your-data).

Pick the install method you used. If you're not sure, the **DMG / installer** sections cover the most common case on macOS and Windows.

## macOS (DMG install)

Click the menu bar rabbit, choose **Quit**, and drag `Freenet.app` from `/Applications` to the Trash. Then stop macOS from trying to start it at login:

```bash
launchctl bootout gui/$UID/org.freenet.Freenet 2>/dev/null
rm -f ~/Library/LaunchAgents/org.freenet.Freenet.plist
```

Freenet.app may also have put links to its `freenet` and `fdev` command-line programs in
`/usr/local/bin`. See where they point:

```bash
ls -l /usr/local/bin/freenet /usr/local/bin/fdev
```

If both point into `Freenet.app` (for example
`/usr/local/bin/freenet -> /Applications/Freenet.app/Contents/MacOS/freenet-bin`), remove them. This
needs an administrator password:

```bash
sudo rm -f /usr/local/bin/freenet /usr/local/bin/fdev
```

If only one of them does, leave the other out of that command, because Freenet.app did not make it.
`No such file or directory` means there is no link to remove.

<!-- Older pages and cached copies link here from the macOS install tab. Do not rename this anchor. -->

## macOS (legacy `install.sh` install) {#macos-legacy-installsh-install}

**Moving to the Freenet app? Skip these steps.**
[Download the app](https://github.com/freenet/freenet-core/releases/latest/download/Freenet.dmg),
drag it into **Applications** and open it. The first time it runs, it removes the old background
service and the old programs, and it uses the same data folder, so your rooms and keys carry over.

To remove Freenet from your Mac instead, run these commands. Older installs use the
`org.freenet.node` agent and binaries under `~/.local/bin`:

```bash
# Stop and remove the legacy user agent
launchctl unload ~/Library/LaunchAgents/org.freenet.node.plist 2>/dev/null
rm -f ~/Library/LaunchAgents/org.freenet.node.plist

# Remove binaries
rm -f ~/.local/bin/freenet ~/.local/bin/fdev \
      ~/.local/bin/freenet-service-wrapper.sh
```

## Windows

The PowerShell installer (`irm https://freenet.org/install.ps1 | iex`) places binaries under `%LOCALAPPDATA%\Freenet\bin\`. Run `freenet uninstall --keep-data`, then remove any programs it left behind (PowerShell):

```powershell
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Freenet\bin" -ErrorAction SilentlyContinue
```

Also check `HKCU:\Software\Microsoft\Windows\CurrentVersion\Run` in the registry for a leftover `Freenet` startup entry and remove it.

## Linux

```bash
freenet uninstall                                 # preferred
curl -fsSL https://freenet.org/uninstall.sh | sh  # fallback
```

Either command stops the service and removes the binaries. `freenet uninstall` then asks whether to delete your data, config, cache, and logs too. Press Enter to keep them, or pass `--keep-data` to skip the question. Answering `y` [erases your keys and rooms for good](#delete-your-data), and `--purge` does the same without asking. The second form keeps your data without asking, and is useful when the installed `freenet` binary is missing, broken, or not on your PATH.

**Check which kind of service you have first.** When the installer can use `sudo`, it sets up a
system-wide service, and removing that needs `sudo`. A runit or OpenRC service is always
system-wide. This command looks for all of them:

```bash
ls -d /etc/systemd/system/freenet.service /etc/sv/freenet /etc/runit/sv/freenet /etc/init.d/freenet 2>/dev/null
```

- **It prints a path** (a system-wide service): run `sudo ~/.local/bin/freenet uninstall --system`,
  with `doas` if you have no `sudo`. Give the full path, because `~/.local/bin` is not on `sudo`'s
  PATH, and keep `--system` so that any data you choose to delete is yours rather than root's.
  Without `sudo` the command cannot remove the service, and stops with an error. The `uninstall.sh`
  fallback does not remove a system-wide service either, but it prints the commands that do.
- **It prints a runit or OpenRC path, but you wrote that service yourself:** on runit,
  `uninstall --system` stops your service and deletes its whole folder anyway, so copy the folder
  somewhere else first if you want to keep it. On OpenRC, it neither stops your service nor deletes
  your `/etc/init.d/freenet` script, so stop the service yourself before you uninstall, and delete
  the script if you no longer want it.
- **It prints nothing** (a user service, or no service): run `freenet uninstall` without `sudo`.
  Under `sudo` it would look for root's Freenet instead of yours. If you started Freenet by hand or with
  the installer's loop, press Ctrl+C in that terminal first, because uninstalling does not stop it.

If `freenet` isn't on your PATH, call it by full path: `~/.local/bin/freenet uninstall`.

**Installed with `cargo install freenet`?** The binary lives in `~/.cargo/bin/freenet`. Run `cargo uninstall freenet` (and `cargo uninstall fdev` if you also installed that), which leaves your data in place.

### Manual fallback

If the binary is missing or broken, remove Freenet by hand:

First, if the `ls` command above printed a path, stop and remove the system-wide service. Skip this
step for a runit or OpenRC service you wrote yourself.

For `/etc/systemd/system/freenet.service` (systemd):

```bash
sudo systemctl disable --now freenet.service
sudo rm -f /etc/systemd/system/freenet.service /etc/systemd/system/freenet.service.hash
sudo systemctl daemon-reload
```

For `/etc/sv/freenet` (runit). If your path is `/etc/runit/sv/freenet`, as on Artix, use that in
both places. The first command waits for the peer to stop, and the pause gives runit time to let go
of the service:

```bash
sudo sv -w 40 down /etc/sv/freenet
sudo rm -f /var/service/freenet /run/runit/service/freenet /etc/service/freenet /service/freenet
sleep 6 && sudo rm -rf /etc/sv/freenet
```

For `/etc/init.d/freenet` (OpenRC), with `doas` if you have no `sudo`:

```bash
sudo rc-service freenet stop
sudo rc-update del freenet default
sudo rm -f /etc/init.d/freenet /etc/freenet/openrc-supervisor
```

Then remove the rest:

```bash
# Stop and remove the user service (if installed)
systemctl --user disable --now freenet.service 2>/dev/null
rm -f ~/.config/systemd/user/freenet.service ~/.config/systemd/user/freenet.service.hash

# Remove binaries
rm -f ~/.local/bin/freenet ~/.local/bin/fdev
```

## Delete your Freenet data {#delete-your-data}

{{< alert type="warning" >}} **This permanently destroys your keys and River rooms.** You lose your
identity in every room and everything your other Freenet apps saved. Nobody can recover it, and
installing Freenet again does not bring it back. If you might want any of it later,
[make a backup](/configuration/#back-up-and-restore) first. {{< /alert >}}

Remove Freenet first, using the steps above. Then run the commands for your system to delete its
data, configuration, cache and logs. If you moved your data to another drive or folder, delete the
Freenet data there too.

**macOS** (Terminal):

```bash
rm -rf ~/Library/Application\ Support/The-Freenet-Project-Inc.Freenet \
       ~/Library/Caches/The-Freenet-Project-Inc.Freenet \
       ~/Library/Caches/The-Freenet-Project-Inc.freenet \
       ~/Library/Caches/Freenet \
       ~/Library/Logs/freenet
```

**Windows** (PowerShell):

```powershell
# Data, config and logs (Local AppData)
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\The Freenet Project Inc\Freenet" -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\freenet\logs" -ErrorAction SilentlyContinue

# Config left by older versions (Roaming AppData)
Remove-Item -Recurse -Force "$env:APPDATA\The Freenet Project Inc\Freenet" -ErrorAction SilentlyContinue
```

**Linux**:

```bash
rm -rf ~/.local/share/freenet ~/.config/freenet \
       ~/.cache/freenet ~/.local/state/freenet
```

A runit or OpenRC service also keeps logs in `/var/log/freenet`. Delete them with
`sudo rm -rf /var/log/freenet` (or `doas`).
