---
title: "Uninstalling Freenet"
description: "How to uninstall Freenet and remove its data on macOS, Windows and Linux, for each install method."
date: 2026-04-22
draft: false
---

Pick the install method you used. If you're not sure, the **DMG / installer** sections cover the most common case on macOS and Windows.

## macOS (DMG install)

Click the menu bar rabbit, choose **Quit Freenet**, and drag `Freenet.app` from `/Applications` to the Trash. To also remove data and configuration:

```bash
# Remove the launch-at-login agent
launchctl bootout gui/$UID/org.freenet.Freenet 2>/dev/null
rm -f ~/Library/LaunchAgents/org.freenet.Freenet.plist

# Remove data, config, cache, and logs
rm -rf ~/Library/Application\ Support/The-Freenet-Project-Inc.Freenet \
       ~/Library/Caches/The-Freenet-Project-Inc.Freenet \
       ~/Library/Caches/Freenet \
       ~/Library/Logs/freenet
```

## macOS (legacy `install.sh` install)

Older installs use the `org.freenet.node` agent and binaries under `~/.local/bin`:

```bash
# Stop and remove the legacy user agent
launchctl unload ~/Library/LaunchAgents/org.freenet.node.plist 2>/dev/null
rm -f ~/Library/LaunchAgents/org.freenet.node.plist

# Remove binaries
rm -f ~/.local/bin/freenet ~/.local/bin/fdev \
      ~/.local/bin/freenet-service-wrapper.sh

# Remove data, config, cache, and logs
rm -rf ~/Library/Application\ Support/The-Freenet-Project-Inc.Freenet \
       ~/Library/Caches/The-Freenet-Project-Inc.Freenet \
       ~/Library/Caches/The-Freenet-Project-Inc.freenet \
       ~/Library/Logs/freenet
```

## Windows

The PowerShell installer (`irm https://freenet.org/install.ps1 | iex`) places binaries under `%LOCALAPPDATA%\Freenet\bin\`. `freenet uninstall` removes the data directory but may leave the config folder behind, so do a manual pass afterward (PowerShell):

```powershell
# Binaries
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Freenet\bin" -ErrorAction SilentlyContinue

# Data and logs (Local AppData)
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\The Freenet Project Inc\Freenet" -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\freenet\logs" -ErrorAction SilentlyContinue

# Config (Roaming AppData)
Remove-Item -Recurse -Force "$env:APPDATA\The Freenet Project Inc\Freenet" -ErrorAction SilentlyContinue
```

Also check `HKCU:\Software\Microsoft\Windows\CurrentVersion\Run` in the registry for a leftover `Freenet` startup entry and remove it.

## Linux

```bash
freenet uninstall                                 # preferred
curl -fsSL https://freenet.org/uninstall.sh | sh  # fallback
```

Either command stops the service, removes the binaries, and (with confirmation) deletes your data, config, cache, and logs. Pass `--purge` to skip the confirmation, or `--keep-data` to preserve those files. The second form is useful when the installed `freenet` binary is missing, broken, or not on your PATH.

**Check which kind of service you have first.** When the installer can use `sudo`, it sets up a
system-wide service, and removing that needs `sudo`. Run `ls /etc/systemd/system/freenet.service`:

- **The file exists** (a system-wide service): run `sudo ~/.local/bin/freenet uninstall --system`.
  Give the full path, because `~/.local/bin` is not on `sudo`'s PATH, and keep `--system` so the
  data that gets deleted is yours rather than root's. Without `sudo`, the command may ask for a
  password to stop the service and then stops with `Failed to remove service file` and
  `Permission denied`. The `uninstall.sh` fallback does not remove a system-wide service either.
- **No such file** (a user service, or no service): run `freenet uninstall` without `sudo`. Under
  `sudo` it would act on root's files instead of yours.

If `freenet` isn't on your PATH, call it by full path: `~/.local/bin/freenet uninstall`.

**Installed with `cargo install freenet`?** The binary lives in `~/.cargo/bin/freenet`. Run `cargo uninstall freenet` (and `cargo uninstall fdev` if you also installed that), then remove the data directories below.

### Manual fallback

If the binary is missing or broken, remove everything by hand:

First, if `/etc/systemd/system/freenet.service` exists, stop and remove the system-wide service:

```bash
sudo systemctl disable --now freenet.service
sudo rm -f /etc/systemd/system/freenet.service /etc/systemd/system/freenet.service.hash
sudo systemctl daemon-reload
```

Then remove the rest:

```bash
# Stop and remove the user service (if installed)
systemctl --user disable --now freenet.service 2>/dev/null
rm -f ~/.config/systemd/user/freenet.service ~/.config/systemd/user/freenet.service.hash

# Remove binaries
rm -f ~/.local/bin/freenet ~/.local/bin/fdev

# Remove data, config, cache, and logs
rm -rf ~/.local/share/freenet ~/.config/freenet \
       ~/.cache/freenet ~/.local/state/freenet
```
